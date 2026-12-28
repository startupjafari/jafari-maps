//! From a PBF written here to feature and tile files.

use geobuild::{TileOptions, build_features, build_tiles};
use geocore::{BBox, Class, Coord, Feature, Geometry, Polygon, SourceKind};
use geoformat::features::FeatureFile;
use std::path::Path;

fn put(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}
fn int(out: &mut Vec<u8>, n: u64, v: u64) {
    put(out, n << 3);
    put(out, v);
}
fn bytes(out: &mut Vec<u8>, n: u64, v: &[u8]) {
    put(out, n << 3 | 2);
    put(out, v.len() as u64);
    out.extend_from_slice(v);
}
fn plain(v: impl IntoIterator<Item = u64>) -> Vec<u8> {
    let mut out = Vec::new();
    v.into_iter().for_each(|v| put(&mut out, v));
    out
}
/// Differences in zigzag form.
fn deltas(v: impl IntoIterator<Item = i64>) -> Vec<u8> {
    let mut last = 0;
    plain(v.into_iter().map(|v| {
        let d = v - last;
        last = v;
        ((d << 1) ^ (d >> 63)) as u64
    }))
}
fn blob(kind: &str, raw: &[u8]) -> Vec<u8> {
    let mut body = Vec::new();
    bytes(&mut body, 1, raw);
    let mut head = Vec::new();
    bytes(&mut head, 1, kind.as_bytes());
    int(&mut head, 3, body.len() as u64);
    [&(head.len() as u32).to_be_bytes()[..], &head, &body].concat()
}

type Tags<'a> = &'a [(&'a str, &'a str)];

#[derive(Default)]
struct Osm {
    strings: Vec<String>,
    nodes: Vec<(i64, f64, f64, Vec<u64>)>,
    ways: Vec<u8>,
    relations: Vec<u8>,
}

impl Osm {
    fn text(&mut self, s: &str) -> u64 {
        if self.strings.is_empty() {
            self.strings.push(String::new());
        }
        let i = self.strings.iter().position(|x| x == s);
        i.unwrap_or_else(|| {
            self.strings.push(s.into());
            self.strings.len() - 1
        }) as u64
    }
    fn node(&mut self, id: i64, lon: f64, lat: f64, tags: Tags) {
        let t = tags.iter().flat_map(|(k, v)| [*k, *v]).collect::<Vec<_>>();
        let t = t.into_iter().map(|s| self.text(s)).collect();
        self.nodes.push((id, lon, lat, t));
    }
    fn head(&mut self, id: i64, tags: Tags) -> Vec<u8> {
        let mut out = Vec::new();
        int(&mut out, 1, id as u64);
        let keys: Vec<u64> = tags.iter().map(|t| self.text(t.0)).collect();
        let values: Vec<u64> = tags.iter().map(|t| self.text(t.1)).collect();
        bytes(&mut out, 2, &plain(keys));
        bytes(&mut out, 3, &plain(values));
        out
    }
    fn way(&mut self, id: i64, nodes: &[i64], tags: Tags) {
        let mut w = self.head(id, tags);
        bytes(&mut w, 8, &deltas(nodes.iter().copied()));
        bytes(&mut self.ways, 3, &w);
    }
    fn relation(&mut self, id: i64, ways: &[i64], tags: Tags) {
        let mut r = self.head(id, tags);
        let role = self.text("outer");
        bytes(&mut r, 8, &plain(ways.iter().map(|_| role)));
        bytes(&mut r, 9, &deltas(ways.iter().copied()));
        bytes(&mut r, 10, &plain(ways.iter().map(|_| 1)));
        bytes(&mut self.relations, 4, &r);
    }
    fn write(mut self, path: &Path) {
        self.text("");
        let mut dense = Vec::new();
        let e7 = |v: f64| (v * 1e7).round() as i64;
        bytes(&mut dense, 1, &deltas(self.nodes.iter().map(|n| n.0)));
        bytes(&mut dense, 8, &deltas(self.nodes.iter().map(|n| e7(n.2))));
        bytes(&mut dense, 9, &deltas(self.nodes.iter().map(|n| e7(n.1))));
        let tags = self
            .nodes
            .iter()
            .flat_map(|n| n.3.iter().copied().chain([0]));
        bytes(&mut dense, 10, &plain(tags));
        let mut nodes = Vec::new();
        bytes(&mut nodes, 2, &dense);
        let mut table = Vec::new();
        for s in &self.strings {
            bytes(&mut table, 1, s.as_bytes());
        }
        let mut header = Vec::new();
        bytes(&mut header, 4, b"OsmSchema-V0.6");
        bytes(&mut header, 4, b"DenseNodes");
        let mut file = blob("OSMHeader", &header);
        for group in [&nodes, &self.ways, &self.relations] {
            let mut block = Vec::new();
            bytes(&mut block, 1, &table);
            bytes(&mut block, 2, group);
            file.extend(blob("OSMData", &block));
        }
        std::fs::write(path, file).unwrap();
    }
}

fn sample() -> Osm {
    let mut o = Osm::default();
    o.node(
        1,
        76.90,
        43.20,
        &[
            ("place", "town"),
            ("name", "Қала"),
            ("population", "12 000"),
        ],
    );
    // The shore of a lake in two halves, with an island.
    for (i, (x, y)) in [(0.0, 0.0), (0.1, 0.0), (0.1, 0.1), (0.0, 0.1)]
        .into_iter()
        .enumerate()
    {
        o.node(10 + i as i64, 77.0 + x, 43.0 + y, &[]);
        o.node(20 + i as i64, 77.04 + x / 5.0, 43.04 + y / 5.0, &[]);
        o.node(30 + i as i64, 76.9 + x / 200.0, 43.2 + y / 200.0, &[]);
    }
    o.nodes.sort_by_key(|n| n.0);
    o.way(1, &[10, 11, 12], &[]);
    o.way(2, &[10, 13, 12], &[]);
    o.way(3, &[20, 21, 22, 23, 20], &[]);
    let shop = [
        ("building", "yes"),
        ("shop", "supermarket"),
        ("name", "Дүкен"),
        ("building:levels", "3"),
    ];
    o.way(4, &[30, 31, 32, 33, 30], &shop);
    o.way(5, &[30, 11], &[("highway", "primary"), ("name", "Жол")]);
    o.relation(
        1,
        &[1, 2, 3],
        &[
            ("type", "multipolygon"),
            ("natural", "water"),
            ("name", "Көл"),
        ],
    );
    // Its second half is outside of the extract.
    o.relation(
        2,
        &[1, 99],
        &[("type", "multipolygon"), ("natural", "wood")],
    );
    o
}

fn read(path: &Path) -> Vec<Feature> {
    let f = FeatureFile::open(path).unwrap();
    (0..f.block_count().unwrap())
        .flat_map(|i| f.block(i).unwrap())
        .collect()
}

#[test]
fn a_small_file_becomes_the_expected_features_twice_the_same() {
    let dir = tempfile::tempdir().unwrap();
    let path = |n: &str| dir.path().join(n);
    sample().write(&path("in.pbf"));
    let quiet = |_: &str, _: f32| {};
    for n in ["a", "b"] {
        let f = path(&format!("{n}.features"));
        build_features(&path("in.pbf"), &f, "{}", &quiet).unwrap();
        build_tiles(
            &f,
            &path(&format!("{n}.tiles")),
            &TileOptions::default(),
            &quiet,
        )
        .unwrap();
    }
    for kind in ["features", "tiles"] {
        let [a, b] = ["a", "b"].map(|n| std::fs::read(path(&format!("{n}.{kind}"))).unwrap());
        assert!(a == b, "{kind} differ between two builds");
    }

    let all = read(&path("a.features"));
    let of = |c: Class| all.iter().filter(|f| f.class == c).collect::<Vec<_>>();
    let water: Vec<_> = all
        .iter()
        .filter(|f| f.id.kind() == SourceKind::Relation)
        .collect();
    assert_eq!(water.len(), 1, "the broken forest must not appear");
    assert_eq!(water[0].attrs.get("name"), Some("Көл"));
    let Geometry::Polygons(p) = &water[0].geometry else {
        panic!("a lake is an area");
    };
    assert_eq!((p.len(), p[0].holes.len()), (1, 1));
    let shop = of(Class::SUPERMARKET);
    assert_eq!(shop.len(), 1);
    let Geometry::Points(at) = &shop[0].geometry else {
        panic!("a shop is a point");
    };
    let house = of(Class::BUILDING);
    let Geometry::Polygons(walls) = &house[0].geometry else {
        panic!("a building is an area");
    };
    assert!(geobuild::rings::contains(&walls[0], at[0]));
    assert_eq!(of(Class::PRIMARY).len(), 1);
}

#[test]
fn damaged_input_is_an_error_and_leaves_the_old_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = |n: &str| dir.path().join(n);
    sample().write(&path("in.pbf"));
    let good = std::fs::read(path("in.pbf")).unwrap();
    let out = path("out.features");
    let quiet = |_: &str, _: f32| {};
    build_features(&path("in.pbf"), &out, "{}", &quiet).unwrap();
    let before = std::fs::read(&out).unwrap();

    std::fs::write(path("cut.pbf"), &good[..good.len() - 7]).unwrap();
    assert!(build_features(&path("cut.pbf"), &out, "{}", &quiet).is_err());
    assert!(std::fs::read(&out).unwrap() == before);

    // Whatever byte is wrong, the answer is a file or an error, not a crash.
    for i in (0..good.len()).step_by(11) {
        let mut bad = good.clone();
        bad[i] ^= 0x55;
        std::fs::write(path("bad.pbf"), &bad).unwrap();
        let _ = build_features(&path("bad.pbf"), &path("x.features"), "{}", &quiet);
    }
    let mut bad = before.clone();
    let middle = bad.len() / 3;
    bad[middle] ^= 0xff;
    std::fs::write(path("bad.features"), &bad).unwrap();
    let r = build_tiles(
        &path("bad.features"),
        &path("t"),
        &TileOptions::default(),
        &quiet,
    );
    assert!(r.is_err());
    assert!(!path("t").exists());
}

/// An island in the middle of the limits of a region: sea around it, whole
/// tiles of sea left out of the file.
#[test]
fn a_region_gets_the_sea_around_its_coast() {
    use geobuild::coast::{Area, Prior};
    let dir = tempfile::tempdir().unwrap();
    let path = |n: &str| dir.path().join(n);
    let square = |x: f64, y: f64, side: f64| -> Vec<Coord> {
        [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]
            .map(|(a, b)| Coord::from_degrees(x + a * side, y + b * side))
            .to_vec()
    };
    let mut o = Osm::default();
    // Counterclockwise: the water is on the right.
    for (i, c) in square(50.4, 10.4, 0.2).into_iter().enumerate() {
        o.node(1 + i as i64, c.lon_deg(), c.lat_deg(), &[]);
    }
    // A bay in the north, which is an area of water with a line for its mouth.
    let bay = [(50.55, 10.6), (50.55, 10.5), (50.45, 10.5), (50.45, 10.6)];
    // A lake with a coast around it, the water on the right.
    let lake = [
        (50.42, 10.42),
        (50.42, 10.44),
        (50.44, 10.44),
        (50.44, 10.42),
    ];
    for (i, (x, y)) in bay.into_iter().chain(lake).enumerate() {
        o.node(5 + i as i64, x, y, &[]);
    }
    let coast = [("natural", "coastline")];
    let water = [("natural", "water"), ("type", "multipolygon")];
    o.way(1, &[1, 2, 3, 5], &coast);
    o.way(2, &[5, 6, 7, 8], &coast);
    o.way(3, &[8, 5], &[]);
    o.way(4, &[8, 4, 1], &coast);
    o.way(5, &[9, 10, 11, 12, 9], &coast);
    o.relation(1, &[2, 3], &water);
    o.relation(2, &[5], &water);
    o.write(&path("in.pbf"));
    let limits = vec![Polygon {
        outer: square(50.0, 10.0, 1.0),
        holes: vec![],
    }];
    let own = geobuild::Own {
        area: Area {
            limits,
            without: vec![],
        },
        prior: Prior::new(&[vec![square(40.0, 0.0, 20.0)]]),
    };
    let quiet = |_: &str, _: f32| {};
    let features = path("f");
    geobuild::build_own_features(&path("in.pbf"), &features, "{}", &own, &quiet).unwrap();
    let sea: Vec<_> = read(&features)
        .into_iter()
        .filter(|f| f.class == Class::OCEAN)
        .collect();
    let in_sea = |x: f64, y: f64| {
        let p = Coord::from_degrees(x, y);
        let hits = sea.iter().filter(|f| match &f.geometry {
            Geometry::Polygons(l) => l.iter().any(|q| geobuild::rings::contains(q, p)),
            _ => false,
        });
        hits.count()
    };
    for (x, y) in [
        (50.5, 10.45),
        (50.5, 10.499),
        (50.43, 10.43),
        (50.41, 10.59),
    ] {
        assert_eq!(in_sea(x, y), 0, "{x} {y}");
    }
    for (x, y) in [(50.5, 10.501), (50.46, 10.55), (50.5, 10.599)] {
        assert_eq!(in_sea(x, y), 1, "{x} {y}");
    }
    for (x, y) in [(50.05, 10.05), (50.39, 10.5), (50.61, 10.5), (50.95, 10.95)] {
        assert_eq!(in_sea(x, y), 1, "{x} {y}");
    }

    let tiles = |name: &str, sparse_sea| {
        let opts = TileOptions {
            sparse_sea,
            ..Default::default()
        };
        build_tiles(&features, &path(name), &opts, &quiet).unwrap();
        let c = geoformat::Container::open(&path(name), geoformat::FileKind::Tiles).unwrap();
        let mut out = std::collections::BTreeMap::new();
        c.blobs(geoformat::tile::BLOBS)
            .unwrap()
            .for_each(|k, b| {
                out.insert(k, geoformat::tile::Tile::from_blob(b)?.is_open_sea());
                Ok(())
            })
            .unwrap();
        out
    };
    let (all, sparse) = (tiles("all", false), tiles("sparse", true));
    let seas = |t: &std::collections::BTreeMap<u64, bool>| t.values().filter(|s| **s).count();
    let (n, left) = (seas(&all), seas(&sparse));
    assert!(
        n > 1000 && left * 5 < n,
        "{left} of {n}, {} tiles",
        all.len()
    );
    // Nothing else is missing, and what is has open sea above it.
    for (key, open) in &all {
        if sparse.contains_key(key) {
            continue;
        }
        assert!(open);
        let mut t = geocore::TileId::from_key(*key).unwrap();
        while !sparse.contains_key(&t.key()) {
            t = t.parent().unwrap();
        }
        assert!(sparse[&t.key()]);
    }

    // What lies in the outline of a neighbour is left to it, but not its sea.
    let limits = |size: f64| {
        vec![Polygon {
            outer: square(50.0, 10.0, size),
            holes: vec![],
        }]
    };
    let shared = geobuild::Own {
        area: Area {
            limits: limits(3.0),
            without: vec![Polygon {
                outer: square(51.0, 9.0, 5.0),
                holes: vec![],
            }],
        },
        prior: Prior::new(&[vec![square(40.0, 0.0, 20.0)]]),
    };
    geobuild::build_own_features(&path("in.pbf"), &features, "{}", &shared, &quiet).unwrap();
    tiles("shared", true);
    let built = BBox::of(square(50.0, 10.0, 3.0));
    let check = |name: &str, size: f64, prior: &Prior| {
        geobuild::seas::check(&path(name), &built, &limits(size), prior).unwrap()
    };
    let good = check("shared", 3.0, &shared.prior);
    assert!(good.points > 500 && good.cells.is_empty(), "{good:?}");
    // The island itself, which the overview does not know.
    assert!(good.land_in_sea < 10 && good.sea_on_land == 0);
    // The first map ends at 51, and all the rest of three degrees is missing.
    let holes = check("sparse", 3.0, &shared.prior);
    assert!(holes.land_in_sea * 10 > holes.points * 7, "{holes:?}");
    assert!(holes.cells.iter().all(|c| c[0] > 50.8 || c[1] > 10.8));
    let flood = check("shared", 3.0, &Prior::new(&[]));
    assert!(flood.sea_on_land * 10 > flood.points * 9 && flood.land_in_sea == 0);
}

/// Antarctica: the overview has the shore of the rock, and the ice shelf in
/// front of it is land in OSM. Land without ice is still a hole in the sea.
#[test]
fn an_ice_shelf_is_no_hole_in_the_sea() {
    use geobuild::coast::{Area, Prior};
    let tmp = tempfile::tempdir().unwrap();
    let path = |n: &str| tmp.path().join(n);
    let square = |x: f64, y: f64, d: f64| -> Vec<Coord> {
        let corners = [(x, y), (x + d, y), (x + d, y + d), (x, y + d)];
        corners.map(|(x, y)| Coord::from_degrees(x, y)).to_vec()
    };
    let own = geobuild::Own {
        area: Area {
            limits: vec![Polygon {
                outer: square(50.0, 10.0, 3.0),
                holes: vec![],
            }],
            without: vec![],
        },
        prior: Prior::new(&[vec![square(40.0, 0.0, 20.0)]]),
    };
    let quiet = |_: &str, _: f32| {};
    let coast = [(50.5, 10.5), (52.5, 10.5), (52.5, 12.5), (50.5, 12.5)];
    let check = |ice: &[&[(f64, f64)]]| {
        let mut o = Osm::default();
        // Two degrees of land in the open sea, with ice on a part of it.
        let points = coast.iter().chain(ice.iter().copied().flatten());
        for (i, &(x, y)) in points.enumerate() {
            o.node(1 + i as i64, x, y, &[]);
        }
        o.way(1, &[1, 2, 3, 4, 1], &[("natural", "coastline")]);
        let shelf = [("natural", "glacier"), ("glacier:type", "shelf")];
        let mut first = 5;
        for (i, ring) in ice.iter().enumerate() {
            let end = first + ring.len() as i64;
            let refs: Vec<i64> = (first..end).chain([first]).collect();
            o.way(2 + i as i64, &refs, &shelf);
            first = end;
        }
        o.write(&path("in.pbf"));
        let (features, tiles) = (path("f"), path("t"));
        geobuild::build_own_features(&path("in.pbf"), &features, "{}", &own, &quiet).unwrap();
        let opts = TileOptions {
            sparse_sea: true,
            ..Default::default()
        };
        build_tiles(&features, &tiles, &opts, &quiet).unwrap();
        let built = BBox::of(square(50.0, 10.0, 3.0));
        geobuild::seas::check(&tiles, &built, &own.area.limits, &own.prior).unwrap()
    };
    let bare = check(&[]);
    assert!(bare.land_in_sea > 200 && bare.ice == 0, "{bare:?}");
    let shelf = check(&[&coast]);
    assert!(shelf.ice > 200 && shelf.land_in_sea == 0, "{shelf:?}");
    assert!(shelf.cells.is_empty(), "{shelf:?}");
    // Only the west of it has ice.
    let half = check(&[&[(50.5, 10.5), (51.5, 10.5), (51.5, 12.5), (50.5, 12.5)]]);
    assert!(half.ice > 100 && half.land_in_sea > 100, "{half:?}");
    assert!(half.cells.iter().all(|c| c[0] > 51.3), "{half:?}");
    // Rock in the middle of the ice, which lies around it in two halves.
    let west = [
        (50.5, 10.5),
        (51.5, 10.5),
        (51.5, 11.2),
        (51.2, 11.2),
        (51.2, 11.8),
        (51.5, 11.8),
        (51.5, 12.5),
        (50.5, 12.5),
    ];
    let mut east = west.map(|(x, y)| (103.0 - x, y));
    east.reverse();
    let rock = check(&[&west, &east]);
    assert!(rock.ice == shelf.ice && rock.cells.is_empty(), "{rock:?}");
}

/// Monaco is smaller than the cells that are compared with the overview, and
/// its harbour was land up to the edge of one that is much smaller.
#[test]
fn a_small_country_is_checked_closely() {
    use geobuild::coast::{Area, Prior};
    let tmp = tempfile::tempdir().unwrap();
    let path = |n: &str| tmp.path().join(n);
    let id = geocore::TileId::containing(
        geocore::WorldPoint::from_coord(Coord::from_degrees(50.01, 10.01)),
        14,
    );
    let b = id.bbox();
    // A little inside of this cell and the next one to the east.
    let (west, wide) = (b.min.lon_deg(), b.max.lon_deg() - b.min.lon_deg());
    let (x, y) = ([west + 0.1 * wide, west + 1.9 * wide], b.min.lat_deg());
    let check = |slope: f64| {
        let mut o = Osm::default();
        // Land in the north, the shore along the edge of the cells or across.
        o.node(1, x[0] - 0.01, y - slope, &[]);
        o.node(2, x[1] + 0.01, y + slope, &[]);
        o.way(1, &[1, 2], &[("natural", "coastline")]);
        o.write(&path("in.pbf"));
        let ring = [
            (x[0], y - 0.01),
            (x[1], y - 0.01),
            (x[1], y + 0.01),
            (x[0], y + 0.01),
        ];
        let own = geobuild::Own {
            area: Area {
                limits: vec![Polygon {
                    outer: ring.map(|(x, y)| Coord::from_degrees(x, y)).to_vec(),
                    holes: vec![],
                }],
                without: vec![],
            },
            prior: Prior::new(&[]),
        };
        let (features, tiles) = (path("f"), path("t"));
        let quiet = |_: &str, _: f32| {};
        geobuild::build_own_features(&path("in.pbf"), &features, "{}", &own, &quiet).unwrap();
        let opts = TileOptions {
            sparse_sea: true,
            ..Default::default()
        };
        build_tiles(&features, &tiles, &opts, &quiet).unwrap();
        let limits = &own.area.limits;
        let b = BBox::of(limits[0].outer.iter().copied());
        geobuild::seas::check(&tiles, &b, limits, &own.prior).unwrap()
    };
    let cut = check(0.0);
    assert!(cut.straight > 2.0 && cut.cells.len() >= 2, "{cut:?}");
    let shore = check(0.004);
    assert!(shore.straight == 0.0 && shore.cells.is_empty(), "{shore:?}");
}

/// The extract of the Philippines had one reef of all of China, and so its name.
#[test]
fn a_reef_of_a_far_country_does_not_get_its_name() {
    let tmp = tempfile::tempdir().unwrap();
    let mut o = Osm::default();
    for i in 0..3i64 {
        let x = 70.0 + i as f64;
        for (k, (dx, dy)) in [(0.0, 0.0), (0.5, 0.0), (0.5, 0.5)].into_iter().enumerate() {
            o.node(10 * i + 1 + k as i64, x + dx, 40.0 + dy, &[]);
        }
        let n = 10 * i;
        o.way(1 + i, &[n + 1, n + 2, n + 3, n + 1], &[]);
    }
    let tags = |name| {
        [
            ("type", "boundary"),
            ("boundary", "administrative"),
            ("admin_level", "2"),
            ("place", "country"),
            ("name", name),
        ]
    };
    o.relation(1, &[1, 50, 51, 52], &tags("Алыс ел"));
    // Of this one only an island overseas is missing.
    o.relation(2, &[2, 3, 60], &tags("Ел"));
    o.write(&tmp.path().join("a.pbf"));
    let corners = [(60.0, 30.0), (80.0, 30.0), (80.0, 50.0), (60.0, 50.0)];
    let own = geobuild::Own {
        area: geobuild::coast::Area {
            limits: vec![Polygon {
                outer: corners.map(|(x, y)| Coord::from_degrees(x, y)).to_vec(),
                holes: vec![],
            }],
            without: vec![],
        },
        prior: geobuild::coast::Prior::new(&[]),
    };
    let out = tmp.path().join("features.jgf");
    geobuild::build_own_features(&tmp.path().join("a.pbf"), &out, "{}", &own, &|_, _| {}).unwrap();
    let list = read(&out);
    let of = |class: Class| -> Vec<u64> {
        let all = list.iter().filter(|f| f.class == class);
        let mut ids: Vec<_> = all.map(|f| f.id.source_id()).collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    };
    assert_eq!(of(Class::COUNTRY), [2]);
    // The reef itself is on the map.
    assert_eq!(of(Class::COUNTRY_BORDER), [1, 2]);
}

/// The extract of Kyrgyzstan of 22.12.2026 lacked one way of its border, and
/// what remained was the box of two exclaves.
#[test]
fn a_border_without_one_of_its_ways_is_still_the_border() {
    let tmp = tempfile::tempdir().unwrap();
    let mut o = Osm::default();
    let corners = [(70.0, 40.0), (74.0, 40.0), (74.0, 42.0), (70.0, 42.0)];
    for (i, (x, y)) in corners.into_iter().enumerate() {
        o.node(1 + i as i64, x, y, &[]);
        o.node(
            11 + i as i64,
            69.0 + (x - 70.0) / 40.0,
            39.0 + (y - 40.0) / 40.0,
            &[],
        );
    }
    for i in 0..60 {
        let name = format!("Ауыл {i}");
        let tags = [("place", "village"), ("name", name.as_str())];
        o.node(100 + i, 70.5 + 0.05 * i as f64, 41.0, &tags);
    }
    o.nodes.sort_by_key(|n| n.0);
    for i in 1..=3 {
        o.way(i, &[i, i + 1], &[]);
    }
    o.way(9, &[11, 12, 13, 14, 11], &[]);
    let border = |name| {
        [
            ("type", "boundary"),
            ("boundary", "administrative"),
            ("admin_level", "2"),
            ("name", name),
        ]
    };
    // Its fourth way is not here, and of the neighbour there is one of five.
    o.relation(1, &[1, 2, 3, 4], &border("Ел"));
    o.relation(2, &[9], &border("Анклав"));
    o.relation(3, &[1, 50, 51, 52, 53], &border("Көрші"));
    o.write(&tmp.path().join("a.pbf"));
    let features = tmp.path().join("features.jgf");
    build_features(&tmp.path().join("a.pbf"), &features, "{}", &|_, _| {}).unwrap();
    let list = read(&features);
    let mut borders: Vec<_> = list
        .iter()
        .filter(|f| f.class == Class::COUNTRY_BORDER)
        .map(|f| (f.id.source_id(), matches!(f.geometry, Geometry::Lines(_))))
        .collect();
    borders.sort_unstable();
    assert_eq!(borders, [(1, true), (2, false)]);

    // On the world map the piece of the neighbour's border is drawn too, but
    // it is not a country with a name.
    let own = geobuild::Own {
        area: geobuild::coast::Area {
            limits: vec![Polygon {
                outer: [(60.0, 30.0), (80.0, 30.0), (80.0, 50.0), (60.0, 50.0)]
                    .map(|(x, y)| Coord::from_degrees(x, y))
                    .to_vec(),
                holes: vec![],
            }],
            without: vec![],
        },
        prior: geobuild::coast::Prior::new(&[]),
    };
    let world = tmp.path().join("world.jgf");
    geobuild::build_own_features(&tmp.path().join("a.pbf"), &world, "{}", &own, &|_, _| {})
        .unwrap();
    let list_world = read(&world);
    let piece = list_world
        .iter()
        .find(|f| f.class == Class::COUNTRY_BORDER && f.id.source_id() == 3);
    let piece = piece.expect("the border of the neighbour");
    assert!(matches!(&piece.geometry, Geometry::Lines(l) if l.len() == 1));
    assert_eq!(piece.attrs.get("name"), None);
    let b = geobuild::manifest::data_bbox(&features).unwrap();
    assert_eq!(b, [69.0, 39.0, 74.0, 42.0]);

    // Tiles are made of all of the country, with the lines that are known.
    let tiles = tmp.path().join("tiles.jgf");
    let opts = TileOptions {
        max_zoom: 12,
        world: None,
        meta: "{}".into(),
        ..Default::default()
    };
    build_tiles(&features, &tiles, &opts, &|_, _| {}).unwrap();
    let file = geoformat::Container::open(&tiles, geoformat::FileKind::Tiles).unwrap();
    let set = file.blobs(geoformat::tile::BLOBS).unwrap();
    let at = |lon, lat| {
        let p = geocore::WorldPoint::from_coord(geocore::Coord::from_degrees(lon, lat));
        geocore::TileId::containing(p, 12)
    };
    assert!(set.get(at(72.0, 41.0).key()).unwrap().is_some());
    assert!(set.get(at(74.0, 41.0).key()).unwrap().is_some());

    // All that is complete is an exclave: then the box is of everything.
    let mut o = Osm::default();
    for (i, (x, y)) in corners.into_iter().enumerate() {
        o.node(
            11 + i as i64,
            69.0 + (x - 70.0) / 40.0,
            39.0 + (y - 40.0) / 40.0,
            &[],
        );
    }
    for i in 0..60 {
        o.node(
            100 + i,
            70.5 + 0.05 * i as f64,
            41.0,
            &[("place", "village"), ("name", "Ауыл")],
        );
    }
    o.way(9, &[11, 12, 13, 14, 11], &[]);
    o.relation(2, &[9], &border("Анклав"));
    o.write(&tmp.path().join("b.pbf"));
    build_features(&tmp.path().join("b.pbf"), &features, "{}", &|_, _| {}).unwrap();
    let b = geobuild::manifest::data_bbox(&features).unwrap();
    assert!(b[2] > 73.0, "{b:?}");
}
