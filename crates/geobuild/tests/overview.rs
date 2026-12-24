//! Tiles from a small invented country and an invented world around it.

use geobuild::{TileOptions, build_tiles};
use geocore::{
    Attrs, Class, Coord, Feature, FeatureId, Geometry, Layer, Polygon, SourceKind, TileId,
    WorldPoint,
};
use geoformat::features::{FeatureWriter, write_boxes};
use geoformat::tile::{self, EXTENT, Tile, TileGeom, keys, signed_area};
use geoformat::{Container, ContainerWriter, FileKind};
use std::path::Path;

fn at(lon: f64, lat: f64) -> Coord {
    Coord::from_degrees(lon, lat)
}
fn ring(p: &[(f64, f64)]) -> Vec<Coord> {
    p.iter().map(|&(x, y)| at(x, y)).collect()
}
fn area(p: &[(f64, f64)]) -> Geometry {
    Geometry::Polygons(vec![Polygon {
        outer: ring(p),
        holes: vec![],
    }])
}
fn feature(
    kind: SourceKind,
    id: u64,
    class: Class,
    geometry: Geometry,
    a: &[(&str, &str)],
) -> Feature {
    let attrs: Attrs = a.iter().copied().collect();
    Feature {
        id: FeatureId::new(kind, id),
        class,
        geometry,
        attrs,
    }
}
fn write(path: &Path, list: &[Feature]) {
    let mut w = ContainerWriter::create(path, FileKind::Features).unwrap();
    let mut fw = FeatureWriter::new(&mut w).unwrap();
    fw.push(FeatureWriter::prepare(list).unwrap()).unwrap();
    let boxes = fw.finish().unwrap();
    write_boxes(&mut w, &boxes).unwrap();
    w.finish().unwrap();
}

fn tile(path: &Path, z: u8, c: Coord) -> (Tile, [i32; 2]) {
    let p = WorldPoint::from_coord(c);
    let id = TileId::containing(p, z);
    let file = Container::open(path, FileKind::Tiles).unwrap();
    let blob = file.blobs(tile::BLOBS).unwrap().get(id.key()).unwrap();
    let t = blob
        .map(|b| Tile::from_blob(b).unwrap())
        .unwrap_or_default();
    let (x, y, side) = id.origin();
    let local = [u64::from(p.x) - x, u64::from(p.y) - y];
    (t, local.map(|v| (v * EXTENT as u64 / side) as i32))
}

fn covered(t: &Tile, class: Class, p: [i32; 2]) -> i32 {
    let hit = |r: &Vec<[i32; 2]>| {
        let mut odd = false;
        for i in 0..r.len() {
            let (a, b) = (r[i], r[(i + 1) % r.len()]);
            if (a[1] <= p[1]) != (b[1] <= p[1]) {
                let t = f64::from(p[1] - a[1]) / f64::from(b[1] - a[1]);
                odd ^= f64::from(p[0]) < f64::from(a[0]) + t * f64::from(b[0] - a[0]);
            }
        }
        odd
    };
    t.layers
        .iter()
        .flat_map(|l| &l.features)
        .filter(|f| f.class == class && f.geom == TileGeom::Polygon)
        .flat_map(|f| &f.parts)
        .filter(|r| hit(r))
        .map(|r| if signed_area(r) > 0 { 1 } else { -1 })
        .sum()
}

#[test]
fn the_overview_neither_floods_nor_repeats_the_data() {
    let dir = tempfile::tempdir().unwrap();
    let path = |n: &str| dir.path().join(n);
    let border = [(50.0, 40.0), (70.0, 40.0), (70.0, 55.0), (50.0, 55.0)];
    let lake = [(55.0, 45.0), (57.0, 45.0), (57.0, 47.0), (55.0, 47.0)];
    write(
        &path("features.jgf"),
        &[
            feature(
                SourceKind::Relation,
                1,
                Class::COUNTRY_BORDER,
                area(&border),
                &[("admin_level", "2"), ("name:en", "Here")],
            ),
            feature(
                SourceKind::Way,
                2,
                Class::LAKE,
                area(&lake),
                &[("name", "Көл")],
            ),
            feature(
                SourceKind::Node,
                4,
                Class::CITY,
                Geometry::Points(vec![at(52.5, 50.0)]),
                &[("name", "Capital"), ("capital", "yes")],
            ),
            // Just outside the border, as extracts have it.
            feature(
                SourceKind::Node,
                3,
                Class::TOWN,
                Geometry::Points(vec![at(48.0, 50.0)]),
                &[("name", "Ours"), ("wikidata", "Q1")],
            ),
        ],
    );
    // An ocean that winds around the country and leaves the land open to the
    // north, as one ring: cut into tiles it walks around empty windows.
    let ocean = [
        (-179.0, -80.0),
        (179.0, -80.0),
        (179.0, 84.0),
        (100.0, 84.0),
        (100.0, 10.0),
        (-10.0, 10.0),
        (-10.0, 84.0),
        (-179.0, 84.0),
    ];
    // The same border and lake, drawn less exactly.
    let other = [
        (50.1, 40.1),
        (69.9, 40.1),
        (69.9, 54.9),
        (50.1, 54.9),
        (50.1, 40.1),
    ];
    let far = [(70.0, 40.0), (90.0, 40.0)];
    let old_lake = [(54.0, 44.0), (58.0, 44.0), (58.0, 48.0), (54.0, 48.0)];
    let lines = |p: &[(f64, f64)]| Geometry::Lines(vec![ring(p)]);
    let o = SourceKind::Other;
    let city = |id, p: (f64, f64), wikidata| {
        let place = Geometry::Points(vec![at(p.0, p.1)]);
        let a = [
            ("name", wikidata),
            ("wikidata", wikidata),
            ("min_zoom", "4"),
        ];
        feature(o, id, Class::CITY, place, &a)
    };
    write(
        &path("world.jgf"),
        &[
            feature(o, 1, Class::OCEAN, area(&ocean), &[]),
            feature(
                o,
                2,
                Class::COUNTRY_BORDER,
                lines(&other),
                &[("left", "Here"), ("right", "There")],
            ),
            feature(
                o,
                3,
                Class::COUNTRY_BORDER,
                lines(&far),
                &[("left", "There"), ("right", "Beyond"), ("disputed", "yes")],
            ),
            feature(o, 4, Class::LAKE, area(&old_lake), &[("name", "Lake")]),
            // Known to the data by its id; inside the country; elsewhere.
            city(5, (48.1, 50.0), "Q1"),
            city(6, (60.0, 50.0), "Q2"),
            city(7, (72.0, 50.0), "Q3"),
        ],
    );
    let opts = TileOptions {
        max_zoom: 10,
        world: Some(path("world.jgf")),
        ..TileOptions::default()
    };
    let out = path("tiles.jgf");
    build_tiles(&path("features.jgf"), &out, &opts, &|_, _| {}).unwrap();

    for z in 0..=8 {
        for lon in 51..70 {
            for lat in 41..55 {
                let (t, p) = tile(&out, z, at(f64::from(lon) + 0.3, f64::from(lat) + 0.3));
                assert_eq!(covered(&t, Class::OCEAN, p), 0, "flooded: {z} {lon} {lat}");
            }
        }
        if z >= 2 {
            let (t, p) = tile(&out, z, at(56.0, 46.0));
            assert_eq!(covered(&t, Class::LAKE, p), 1, "zoom {z}");
        }
        // Between the shores of the two lakes there is only land.
        if z >= 3 {
            let (t, p) = tile(&out, z, at(54.4, 46.0));
            assert_eq!(covered(&t, Class::LAKE, p), 0, "zoom {z}");
        }
        if z <= 5 {
            let (t, p) = tile(&out, z, at(-40.0, 0.0));
            assert_eq!(covered(&t, Class::OCEAN, p), 1, "zoom {z}");
        }
    }
    let cities = |z, lon, lat| {
        let (t, _) = tile(&out, z, at(lon, lat));
        let all = t.layers.iter().flat_map(|l| &l.features);
        all.filter(|f| f.class == Class::CITY).count()
    };
    for z in 0..=10 {
        // The capital of the data is on the map before them, in the same tile.
        let seen = usize::from((3..=9).contains(&z));
        assert_eq!(cities(z, 72.0, 50.0), seen, "{z}");
    }
    assert_eq!((cities(8, 48.1, 50.0), cities(8, 60.0, 50.0)), (0, 0));
    // One line across the western border, and the far border is there.
    let crossings = |c: Coord, vertical: bool| {
        let (t, p) = tile(&out, 5, c);
        let k = usize::from(vertical);
        t.layer(Layer::Boundary)
            .iter()
            .flat_map(|l| &l.features)
            .flat_map(|f| &f.parts)
            .flat_map(|l| l.windows(2))
            .filter(|s| (s[0][1 - k] <= p[1 - k]) != (s[1][1 - k] <= p[1 - k]))
            .filter(|s| (s[0][k] - p[k]).abs() < 400)
            .count()
    };
    assert_eq!(crossings(at(50.0, 47.0), false), 1);
    assert_eq!(crossings(at(80.0, 40.0), true), 1);
    // A disputed stretch is told from the rest.
    for (lon, lat, disputed) in [(80.0, 40.0, 1), (50.0, 47.0, 0)] {
        let (t, _) = tile(&out, 5, at(lon, lat));
        let near = t.layer(Layer::Boundary).unwrap();
        assert!(
            near.features
                .iter()
                .any(|f| f.int(keys::DISPUTED).unwrap_or(0) == disputed)
        );
    }
}

/// Borders do not say how far a map of the world goes: far islands have
/// tiles of their own at every zoom.
#[test]
fn a_map_of_the_world_is_made_everywhere() {
    let dir = tempfile::tempdir().unwrap();
    let path = |n: &str| dir.path().join(n);
    let other = SourceKind::Other;
    let mut list = vec![feature(
        other,
        1,
        Class::LAKE,
        area(&[
            (174.0, -39.0),
            (175.0, -39.0),
            (175.0, -38.0),
            (174.0, -38.0),
        ]),
        &[],
    )];
    list.extend((2..60).map(|i| {
        let line = Geometry::Lines(vec![ring(&[(50.0, 40.0), (60.0, 45.0)])]);
        feature(other, i, Class::COUNTRY_BORDER, line, &[])
    }));
    let mut w = ContainerWriter::create(&path("f"), FileKind::Features).unwrap();
    let mut fw = FeatureWriter::new(&mut w).unwrap();
    // The lake is in a block of its own, as things far apart are.
    for part in [&list[..1], &list[1..]] {
        fw.push(FeatureWriter::prepare(part).unwrap()).unwrap();
    }
    let boxes = fw.finish().unwrap();
    write_boxes(&mut w, &boxes).unwrap();
    w.finish().unwrap();
    for everywhere in [false, true] {
        let opts = TileOptions {
            max_zoom: 9,
            everywhere,
            ..TileOptions::default()
        };
        build_tiles(&path("f"), &path("t"), &opts, &|_, _| {}).unwrap();
        let (t, _) = tile(&path("t"), 9, at(174.5, -38.5));
        assert_eq!(t.layer(Layer::Water).is_some(), everywhere);
    }
}
