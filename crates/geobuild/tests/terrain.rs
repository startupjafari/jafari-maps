//! Terrain from made-up cells whose heights are known everywhere.

use geobuild::terrain::{TerrainOptions, build, verify};
use geocore::mercator::{TileId, unproject};
use geoformat::raster::{BLOBS, CELLS, HeightTile, SAMPLES};
use geoformat::{Container, FileKind};
use std::collections::HashMap;
use std::path::Path;

/// Rows of a cell; as many columns up to 50° of latitude, fewer beyond it.
const ROWS: usize = 90;

/// A cell as the source has it: without its east and south edge.
fn cell(dir: &Path, west: i32, south: i32, h: impl Fn(f64, f64) -> f32) {
    let width = if south >= 50 { ROWS * 2 / 3 } else { ROWS };
    let (sx, sy) = (1.0 / width as f64, 1.0 / ROWS as f64);
    let (lon, lat) = (f64::from(west), f64::from(south + 1));
    let mut data = Vec::new();
    for y in 0..96 {
        for x in 0..96 {
            let v = if x < width && y < ROWS {
                h(lon + x as f64 * sx, lat - y as f64 * sy)
            } else {
                5000.0 // Padding must never be seen.
            };
            data.extend(v.to_le_bytes());
        }
    }
    let real = |v: &[f64]| v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
    let keys: [u16; 16] = [1, 1, 0, 3, 1024, 0, 1, 2, 1025, 0, 1, 2, 2048, 0, 1, 4326];
    let tags: Vec<(u16, u16, u32, Vec<u8>)> = vec![
        (256, 3, 1, (width as u32).to_le_bytes().into()),
        (257, 3, 1, (ROWS as u32).to_le_bytes().into()),
        (258, 3, 1, 32u32.to_le_bytes().into()),
        (322, 3, 1, 96u32.to_le_bytes().into()),
        (323, 3, 1, 96u32.to_le_bytes().into()),
        (324, 4, 1, 8u32.to_le_bytes().into()),
        (325, 4, 1, (data.len() as u32).to_le_bytes().into()),
        (339, 3, 1, 3u32.to_le_bytes().into()),
        (33550, 12, 3, real(&[sx, sy, 0.0])),
        (33922, 12, 6, real(&[0.0, 0.0, 0.0, lon, lat, 0.0])),
        (
            34735,
            3,
            16,
            keys.iter().flat_map(|k| k.to_le_bytes()).collect(),
        ),
    ];
    let mut out = b"II\x2a\0".to_vec();
    out.extend((8 + data.len() as u32).to_le_bytes());
    out.extend(&data);
    out.extend((tags.len() as u16).to_le_bytes());
    let mut at = out.len() + tags.len() * 12 + 4;
    let mut tail = Vec::new();
    for (tag, kind, n, d) in tags {
        out.extend(tag.to_le_bytes());
        out.extend(kind.to_le_bytes());
        out.extend(n.to_le_bytes());
        if d.len() == 4 {
            out.extend(d);
        } else {
            out.extend((at as u32).to_le_bytes());
            at += d.len();
            tail.extend(d);
        }
    }
    out.extend([0; 4]);
    out.extend(tail);
    std::fs::write(dir.join(format!("{south}_{west}.tif")), out).unwrap();
}

fn opts(max_zoom: u8) -> TerrainOptions {
    TerrainOptions {
        max_zoom,
        step_cm: 30,
        ..TerrainOptions::default()
    }
}

type Tiles = HashMap<TileId, HeightTile>;

fn built(dir: &Path, max_zoom: u8) -> Tiles {
    let out = dir.join("out/terrain.jgf");
    build(dir, &out, &opts(max_zoom), &|_, _| {}).unwrap();
    verify(&out).unwrap();
    let file = Container::open(&out, FileKind::Raster).unwrap();
    let mut tiles = HashMap::new();
    file.blobs(BLOBS)
        .unwrap()
        .for_each(|k, b| {
            tiles.insert(TileId::from_key(k).unwrap(), HeightTile::decode(b)?);
            Ok(())
        })
        .unwrap();
    tiles
}

/// Every sample with its place, degrees.
fn samples(tiles: &Tiles) -> impl Iterator<Item = (TileId, f64, f64, Option<f32>)> {
    tiles.iter().flat_map(|(t, h)| {
        (0..SAMPLES * SAMPLES).map(move |i| {
            let n = f64::from(1u32 << t.z);
            let part = |t: u32, i: usize| (f64::from(t) + i as f64 / CELLS as f64) / n;
            let (c, r) = (i % SAMPLES, i / SAMPLES);
            let (lon, lat) = unproject(part(t.x, c), part(t.y, r));
            (*t, lon, lat, h.at(c, r))
        })
    })
}

#[test]
fn a_slope_goes_through_cells_and_resolutions() {
    let dir = tempfile::tempdir().unwrap();
    // Half a source sample aside would be 1.7 m, a seam far more.
    let plane = |lon: f64, lat: f64| 300.0 * (lon - 10.0) + 200.0 * (lat - 49.0);
    for (w, s) in [(10, 49), (11, 49), (10, 50), (11, 50)] {
        cell(dir.path(), w, s, |x, y| plane(x, y) as f32);
    }
    let tiles = built(dir.path(), 7);
    let mut seen = 0;
    for (t, lon, lat, h) in samples(&tiles) {
        let apart = 360.0 / f64::from(1u32 << t.z) / CELLS as f64;
        let inside = |v: f64, from: f64| v - from > 2.0 * apart && from + 2.0 - v > 2.0 * apart;
        if t.z >= 4 && inside(lon, 10.0) && inside(lat, 49.0) {
            let h = f64::from(h.expect("a gap inside of the data"));
            // The spacing of latitudes changes slightly within an average.
            let bound = 0.2 + 200.0 * apart * apart;
            assert!(
                (h - plane(lon, lat)).abs() < bound,
                "{t:?} {lon} {lat}: {h}"
            );
            seen += usize::from(t.z == 7);
        }
        let off = (10.0 - lon).max(lon - 12.0).max(49.0 - lat).max(lat - 51.0);
        assert!(off < 1.5 * apart || h.is_none(), "{t:?} {lon} {lat}: {h:?}");
    }
    assert!(seen > 10_000, "{seen}");
}

fn rough(lon: f64, lat: f64) -> f32 {
    (900.0 * (lon * 37.0).sin() * (lat * 53.0).cos() + 1500.0) as f32
}

#[test]
fn neighbours_agree_on_shared_edges_to_the_bit() {
    let dir = tempfile::tempdir().unwrap();
    // One corner is missing and one cell has a hole.
    for (w, s) in [(10, 49), (11, 49), (10, 50)] {
        cell(dir.path(), w, s, |x, y| {
            if (x - 10.5).hypot(y - 49.5) < 0.2 {
                f32::NAN
            } else {
                rough(x, y)
            }
        });
    }
    let tiles = built(dir.path(), 9);
    let bits = |h: Option<Option<f32>>| h.flatten().map(f32::to_bits);
    let (mut pairs, mut known) = (0, 0);
    for (t, h) in &tiles {
        assert!(t.z == 0 || tiles.contains_key(&t.parent().unwrap()));
        let east = tiles.get(&TileId { x: t.x + 1, ..*t });
        let south = tiles.get(&TileId { y: t.y + 1, ..*t });
        pairs += usize::from(east.is_some()) + usize::from(south.is_some());
        for i in 0..SAMPLES {
            // Without a neighbour the edge has no data in this tile either.
            assert_eq!(bits(Some(h.at(CELLS, i))), bits(east.map(|e| e.at(0, i))));
            assert_eq!(bits(Some(h.at(i, CELLS))), bits(south.map(|s| s.at(i, 0))));
            known += usize::from(h.at(CELLS, i).is_some());
        }
    }
    assert!(pairs > 20 && known > 2000, "{pairs} {known}");
    for (t, lon, lat, h) in samples(&tiles).filter(|s| s.0.z == 9) {
        if (lon - 10.5).hypot(lat - 49.5) < 0.17 || (lon > 11.02 && lat > 50.02) {
            assert_eq!(h, None, "{t:?} {lon} {lat}");
        }
    }
}

#[test]
fn small_scales_are_averages_and_not_picks() {
    let dir = tempfile::tempdir().unwrap();
    // Every other sample is 200 m higher: only the mean is left from afar.
    let n = ROWS as f64;
    cell(dir.path(), 10, 49, |x, y| {
        let odd = ((x * n).round() + (y * n).round()).rem_euclid(2.0);
        1000.0 + 200.0 * odd as f32
    });
    let tiles = built(dir.path(), 6);
    let mut seen = 0;
    for (_, lon, lat, h) in samples(&tiles).filter(|s| s.0.z <= 5) {
        if (10.2..10.8).contains(&lon) && (49.2..49.8).contains(&lat) {
            let h = h.unwrap();
            assert!((h - 1100.0).abs() < 12.0, "{lon} {lat}: {h}");
            seen += 1;
        }
    }
    assert!(seen > 100, "{seen}");
}

#[test]
fn builds_are_repeatable_and_bad_input_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out/t.jgf");
    let run = |zoom| build(dir.path(), &out, &opts(zoom), &|_, _| {});
    assert!(run(6).is_err(), "no files");
    cell(dir.path(), 10, 49, rough);
    cell(dir.path(), 11, 49, rough);
    run(8).unwrap();
    let first = std::fs::read(&out).unwrap();
    run(8).unwrap();
    assert_eq!(std::fs::read(&out).unwrap(), first);
    assert!(run(14).is_err());

    // A second file for the same place, a damaged one, one that is no TIFF.
    let name = |n: &str| dir.path().join(n);
    std::fs::copy(name("49_10.tif"), name("copy.tif")).unwrap();
    assert!(run(6).is_err());
    let good = std::fs::read(name("49_10.tif")).unwrap();
    for bad in [&good[..good.len() / 2], b"not a picture"] {
        std::fs::write(name("copy.tif"), bad).unwrap();
        assert!(run(6).is_err());
    }
    // The finished file stays as it was.
    assert_eq!(std::fs::read(&out).unwrap(), first);
    std::fs::write(&out, &first[..first.len() - 9]).unwrap();
    assert!(verify(&out).is_err());
}
