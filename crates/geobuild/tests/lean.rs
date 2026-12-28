//! Tiles that were left out come back the same, and a damaged recipe is an
//! error and never a panic.

use geobuild::lean::{self, Blocks, Lean};
use geocore::{Attrs, Class, Coord, Feature, FeatureId, Geometry, Polygon, SourceKind, TileId};
use geoformat::features::{FeatureWriter, write_boxes};
use geoformat::{Container, ContainerWriter, FileKind, tile};
use std::path::Path;

const QUIET: geobuild::Progress = &|_, _| {};

fn ring(at: (i32, i32), r: f64, n: usize) -> Vec<Coord> {
    let point = |i: usize| {
        let a = i as f64 / n as f64 * std::f64::consts::TAU;
        let r = r * (1.0 + 0.2 * (a * 7.0).sin());
        Coord::new(at.0 + (r * a.cos()) as i32, at.1 + (r * a.sin()) as i32)
    };
    (0..n).map(point).collect()
}

/// A town by a lake with a border, more than one block of it.
fn features() -> Vec<Feature> {
    let mut out = Vec::new();
    let mut add = |class, geometry, attrs: &[(&str, &str)]| {
        out.push(Feature {
            id: FeatureId::new(SourceKind::Way, out.len() as u64 + 1),
            class,
            geometry,
            attrs: Attrs::from_iter(
                attrs
                    .iter()
                    .map(|(k, v)| ((*k).to_owned(), (*v).to_owned())),
            ),
        });
    };
    let (x, y) = (769_000_000, 432_000_000);
    let area = |r: Vec<Coord>| {
        Geometry::Polygons(vec![Polygon {
            outer: r,
            holes: vec![],
        }])
    };
    // Two waters that share a part of the shore.
    let lake = ring((x, y), 300_000.0, 900);
    let mut bay: Vec<Coord> = lake[..300].to_vec();
    bay.push(Coord::new(x + 900_000, y + 900_000));
    add(Class::LAKE, area(lake), &[("name", "Көл")]);
    add(Class::LAKE, area(bay), &[]);
    for i in 0..5000 {
        let at = (x + i % 70 * 9_000, y - 400_000 - i / 70 * 9_000);
        if i % 5 == 0 {
            let line = (0..12).map(|k| Coord::new(at.0 + k * 1500, at.1 + k * k * 90));
            add(
                Class::RESIDENTIAL,
                Geometry::Lines(vec![line.collect()]),
                &[("name", "Абай")],
            );
        } else {
            add(
                Class::BUILDING,
                area(ring(at, 1200.0, 4 + i as usize % 5)),
                &[("housenumber", "7")],
            );
        }
    }
    out
}

fn write(path: &Path, list: &[Feature]) {
    let mut f = ContainerWriter::create(path, FileKind::Features).unwrap();
    let mut w = FeatureWriter::compact(&mut f).unwrap();
    for block in list.chunks(700) {
        let block = w.pack(block).unwrap();
        w.push(block).unwrap();
    }
    let boxes = w.finish().unwrap();
    write_boxes(&mut f, &boxes).unwrap();
    f.finish().unwrap();
}

fn all(path: &Path) -> Vec<(u64, Vec<u8>)> {
    let c = Container::open(path, FileKind::Tiles).unwrap();
    let mut out = Vec::new();
    let set = c.blobs(tile::BLOBS).unwrap();
    set.for_each(|k, b| {
        out.push((k, b.to_vec()));
        Ok(())
    })
    .unwrap();
    out
}

#[test]
fn every_tile_comes_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = |n: &str| dir.path().join(n);
    write(&path("features.jgf"), &features());
    let opts = geobuild::TileOptions::default();
    geobuild::build_tiles(&path("features.jgf"), &path("tiles.jgf"), &opts, QUIET).unwrap();
    let p = lean::pack(
        &path("features.jgf"),
        &path("tiles.jgf"),
        None,
        &path("lean.jgf"),
        12,
        1 << 24,
        QUIET,
    )
    .unwrap();
    assert_eq!(p.other, 0, "{p:?}");
    assert!(p.left_out > 20 && p.bytes < p.bytes_before / 2, "{p:?}");

    let c = Container::open(&path("lean.jgf"), FileKind::Tiles).unwrap();
    let lean = Lean::open(&c, &path("features.jgf")).unwrap().unwrap();
    let kept = c.blobs(tile::BLOBS).unwrap();
    // Too small for two blocks: they are read again and again.
    let cache = Blocks::new(1);
    for (k, blob) in all(&path("tiles.jgf")) {
        let t = TileId::from_key(k).unwrap();
        let got = match kept.get(k).unwrap() {
            Some(b) => b.to_vec(),
            None => lean.tile(&c, &cache, t).unwrap().expect("a tile"),
        };
        assert_eq!(got, blob, "{t:?}");
    }
    assert!(
        lean.tile(&c, &cache, TileId { z: 14, x: 0, y: 0 })
            .unwrap()
            .is_none()
    );

    // Whole tiles are no lean ones, and a lean file is not packed again.
    let whole = Container::open(&path("tiles.jgf"), FileKind::Tiles).unwrap();
    assert!(Lean::open(&whole, &path("features.jgf")).unwrap().is_none());
    let again = lean::pack(
        &path("features.jgf"),
        &path("lean.jgf"),
        None,
        &path("x"),
        12,
        1 << 24,
        QUIET,
    );
    assert!(again.is_err());

    // Of other objects.
    write(&path("other.jgf"), &features()[..3000]);
    assert!(Lean::open(&c, &path("other.jgf")).is_err());
    assert!(Lean::open(&c, &path("none.jgf")).is_err());
}

#[test]
fn damage_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = |n: &str| dir.path().join(n);
    write(&path("features.jgf"), &features()[..900]);
    let opts = geobuild::TileOptions::default();
    geobuild::build_tiles(&path("features.jgf"), &path("tiles.jgf"), &opts, QUIET).unwrap();
    lean::pack(
        &path("features.jgf"),
        &path("tiles.jgf"),
        None,
        &path("lean.jgf"),
        13,
        1 << 24,
        QUIET,
    )
    .unwrap();
    let bytes = std::fs::read(path("lean.jgf")).unwrap();
    let tiles = all(&path("tiles.jgf"));
    let some: Vec<_> = tiles
        .iter()
        .filter(|t| TileId::from_key(t.0).unwrap().z == 14)
        .collect();
    let step = bytes.len() / 150;
    for at in (0..bytes.len()).step_by(step.max(1)) {
        let mut bad = bytes.clone();
        bad[at] ^= 0x55;
        let Ok(c) = Container::from_bytes(&bad, FileKind::Tiles) else {
            continue;
        };
        let Ok(Some(lean)) = Lean::open(&c, &path("features.jgf")) else {
            continue;
        };
        let cache = Blocks::new(1 << 24);
        for (k, blob) in some.iter().step_by(some.len() / 6 + 1) {
            // Wrong data is never given out.
            if let Ok(Some(b)) = lean.tile(&c, &cache, TileId::from_key(*k).unwrap()) {
                assert_eq!(b, *blob);
            }
        }
    }
}
