//! Makes a lean copy of a tile file and compares what it gives with the old
//! one: `lean <dataset directory> <out.jgf> [from zoom] [every nth tile]`.

use geobuild::lean::{Blocks, Lean, pack};
use geocore::TileId;
use geoformat::{Container, FileKind, tile};
use std::path::Path;
use std::time::Instant;

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let dir = Path::new(&a[1]);
    let out = Path::new(&a[2]);
    let from: u8 = a.get(3).map_or(13, |v| v.parse().unwrap());
    let every: usize = a.get(4).map_or(50, |v| v.parse().unwrap());
    let (features, tiles) = (dir.join("features.jgf"), dir.join("tiles.jgf"));
    if !out.exists() {
        let start = Instant::now();
        let quiet = |_: &str, _: f32| {};
        let p = pack(&features, &tiles, None, out, from, 512 << 20, &quiet)?;
        println!("{p:?} in {:.0?}", start.elapsed());
    }
    let old = Container::open(&tiles, FileKind::Tiles)?;
    let new = Container::open(out, FileKind::Tiles)?;
    for (t, n) in new.sections() {
        println!("  {} {n}", String::from_utf8_lossy(&t));
    }
    let lean = Lean::open(&new, &features)?.expect("a lean file");
    let (old, kept) = (old.blobs(tile::BLOBS)?, new.blobs(tile::BLOBS)?);
    // By size: people look at places where there is something.
    let mut keys = Vec::new();
    old.sizes(|k, n| keys.push((k, n)))?;
    for z in lean.head().from..=lean.head().max_zoom {
        let of: Vec<_> = keys
            .iter()
            .filter(|k| TileId::from_key(k.0).unwrap().z == z)
            .collect();
        let total: usize = of.iter().map(|k| k.1).sum();
        for warm in [false, true] {
            let cache = Blocks::new(128 << 20);
            let (mut at, mut next, mut ms, mut same) = (0, 0, Vec::new(), 0);
            for (k, n) in &of {
                at += n;
                if at < next {
                    continue;
                }
                next += total / every;
                let t = TileId::from_key(*k).unwrap();
                if warm {
                    // The neighbour was just looked at.
                    let _ = lean.tile(&new, &cache, TileId { x: t.x ^ 1, ..t })?;
                }
                let start = Instant::now();
                let own = Blocks::new(128 << 20);
                let cache = if warm { &cache } else { &own };
                let blob = match kept.get(*k)? {
                    Some(b) => b.to_vec(),
                    None => lean.tile(&new, cache, t)?.unwrap_or_default(),
                };
                ms.push(start.elapsed().as_secs_f64() * 1e3);
                assert_eq!(old.get(*k)?.unwrap(), blob, "{t:?}");
                same += 1;
            }
            ms.sort_by(f64::total_cmp);
            println!(
                "zoom {z} {}: {same} tiles the same, p50 {:.1} ms, p95 {:.1} ms",
                if warm { "after a neighbour" } else { "cold" },
                ms[ms.len() / 2],
                ms[ms.len() * 95 / 100]
            );
        }
    }
    Ok(())
}
