//! What the heights take and what other ways to write them would take:
//! `terrain_size <terrain.jgf> [every nth tile]`.

use geocore::TileId;
use geoformat::raster::{BLOBS, HeightTile, SAMPLES};
use geoformat::{Container, FileKind};
use std::collections::BTreeMap;
use std::time::Instant;

/// Mean of the absolute second differences, metres: how rough it is.
fn rough(t: &HeightTile) -> f32 {
    let h = t.heights();
    let (mut s, mut n) = (0.0f64, 0);
    for r in 1..SAMPLES - 1 {
        for c in 1..SAMPLES - 1 {
            let i = r * SAMPLES + c;
            let d = (h[i - 1] + h[i + 1] - 2.0 * h[i]).abs()
                + (h[i - SAMPLES] + h[i + SAMPLES] - 2.0 * h[i]).abs();
            if !d.is_nan() {
                s += f64::from(d) / 2.0;
                n += 1;
            }
        }
    }
    if n == 0 {
        0.0
    } else {
        (s / f64::from(n)) as f32
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let every: u64 = a.get(2).map_or(500, |v| v.parse().unwrap());
    let file = Container::open(a[1].as_ref(), FileKind::Raster).unwrap();
    let blobs = file.blobs(BLOBS).unwrap();
    println!(
        "{}",
        String::from_utf8_lossy(&file.section(*b"META").unwrap())
    );
    let mut zooms: BTreeMap<u8, [u64; 2]> = BTreeMap::new();
    let mut keys = Vec::new();
    blobs
        .sizes(|k, n| {
            let z = zooms.entry(TileId::from_key(k).unwrap().z).or_default();
            *z = [z[0] + 1, z[1] + n as u64];
            keys.push(k);
        })
        .unwrap();
    for (z, [n, b]) in &zooms {
        println!("zoom {z:>2} {n:>8} tiles {b:>12} bytes {:>6} each", b / n);
    }
    // Skips evenly, so that any latitude is there.
    let mut old = 0;
    let mut new = [0usize; 5];
    let mut ms = [0.0f64; 3];
    let mut worst = [0.0f32; 5];
    let mut square = [0.0f64; 5];
    let mut count = 0u64;
    let mut n = 0;
    for k in keys.iter().step_by(every as usize) {
        let b = blobs.get(*k).unwrap().unwrap();
        let start = Instant::now();
        let t = HeightTile::decode(b).unwrap();
        ms[0] += start.elapsed().as_secs_f64();
        let step = HeightTile::step_cm(b).unwrap();
        n += 1;
        old += b.len();
        count += (SAMPLES * SAMPLES) as u64;
        let r = rough(&t);
        // The last one: as coarse as cannot be seen on this ground.
        let own = (r * 100.0 / 4.0 / f32::from(step)).clamp(1.0, 7.0) as u8;
        for (i, coarse) in [1, 2, 3, 7, own].into_iter().enumerate() {
            let start = Instant::now();
            let z = t.encode_dense(step, coarse).unwrap();
            if i == 0 {
                ms[1] += start.elapsed().as_secs_f64();
            }
            new[i] += z.len();
            let start = Instant::now();
            let back = HeightTile::decode(&z).unwrap();
            if i == 0 {
                ms[2] += start.elapsed().as_secs_f64();
            }
            for (a, b) in t.heights().iter().zip(back.heights()) {
                assert_eq!(a.is_nan(), b.is_nan());
                if !a.is_nan() {
                    worst[i] = worst[i].max((a - b).abs());
                    square[i] += f64::from(a - b).powi(2);
                }
            }
        }
        assert_eq!(worst[0], 0.0, "{k}");
    }
    println!(
        "{n} tiles, {old} bytes; ms a tile: read {:.2}, write new {:.2}, read new {:.2}",
        ms[0] * 1e3 / n as f64,
        ms[1] * 1e3 / n as f64,
        ms[2] * 1e3 / n as f64
    );
    for (i, name) in ["same", "2 steps", "3 steps", "7 steps", "by ground"]
        .iter()
        .enumerate()
    {
        println!(
            "{name:<10} {:>10} bytes {:.3}  largest error {:.2} m, rms {:.3} m",
            new[i],
            new[i] as f64 / old as f64,
            worst[i],
            (square[i] / count as f64).sqrt()
        );
    }
}
