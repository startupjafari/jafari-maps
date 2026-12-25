//! Against the published test files of H3 and against itself.

use geocore::Coord;
use hexgrid::{Cell, count, cover, side, widest};
use std::collections::HashSet;

fn lines(s: &str) -> impl Iterator<Item = Vec<&str>> {
    s.lines().map(|l| l.split(' ').collect())
}

fn number(s: &str) -> f64 {
    s.parse().unwrap()
}

/// Whether two places are the same to the last digits of the files.
fn same(c: Coord, lat: f64, lon: f64) -> bool {
    let turn = (c.lon_deg() - lon).rem_euclid(360.0);
    let away = turn.min(360.0 - turn) * lat.to_radians().cos();
    away < 2e-7 && (c.lat_deg() - lat).abs() < 2e-7
}

/// All cells of a resolution.
fn all(resolution: u8) -> impl Iterator<Item = Cell> {
    let base = (0..122u64).map(|n| Cell::new(0x8001fffffffffff | n << 45).unwrap());
    base.flat_map(move |c| c.children(resolution))
}

/// Index, latitude and longitude up to 360 degrees.
fn places(s: &str) -> impl Iterator<Item = (Cell, f64, f64)> {
    lines(s).map(|l| (Cell::parse(l[0]).unwrap(), number(l[1]), number(l[2])))
}

#[test]
fn centers_and_points() {
    let centers = include_str!("data/centers.txt");
    for (c, lat, lon) in places(centers) {
        assert!(same(c.center(), lat, lon), "{c}: {:?}", c.center());
    }
    let mut seen = [0; 16];
    for (c, lat, lon) in places(centers).chain(places(include_str!("data/points.txt"))) {
        let lon = if lon > 180.0 { lon - 360.0 } else { lon };
        let p = Coord::from_degrees(lon, lat);
        assert_eq!(Cell::at(p, c.resolution()), Some(c));
        seen[usize::from(c.resolution())] += 1;
    }
    assert!((5..=15).chain([0, 1]).all(|r| seen[r] >= 20), "{seen:?}");
}

#[test]
fn outlines() {
    let (mut five, mut bent) = (0, 0);
    for l in lines(include_str!("data/outlines.txt")) {
        let c = Cell::parse(l[0]).unwrap();
        let b = c.boundary();
        assert_eq!(b.len(), l.len() - 1, "{c}");
        for (p, want) in b.iter().zip(&l[1..]) {
            let (lat, lon) = want.split_once(',').unwrap();
            assert!(same(*p, number(lat), number(lon)), "{c}: {p:?}, {want}");
        }
        five += u32::from(c.is_pentagon());
        bent += u32::from(b.len() > if c.is_pentagon() { 5 } else { 6 });
    }
    assert!(five >= 24 && bent > 30, "{five}, {bent}");
}

#[test]
fn indexes() {
    for l in lines(include_str!("data/indexes.txt")) {
        let c = Cell::parse(l[0]);
        assert_eq!(c.is_some(), l[3] == "1", "{}", l[0]);
        if let Some(c) = c {
            assert_eq!(c.resolution().to_string(), l[1]);
            assert_eq!(c.is_pentagon(), l[2] == "1");
            assert_eq!(c.to_string(), l[0]);
        }
    }
    for bad in [
        "",
        " ",
        "+8001fffffffffff",
        "0x8001fffffffffff",
        "8001ffffffffffg",
        "ж",
    ] {
        assert_eq!(Cell::parse(bad), None, "{bad}");
    }
    assert_eq!(Cell::parse(&"8".repeat(17)), None);
}

#[test]
fn every_cell_of_the_globe() {
    for r in 0..=3 {
        let cells: Vec<Cell> = all(r).collect();
        assert!(cells.is_sorted() && cells.len() as u64 == count(r));
        assert_eq!(cells.iter().filter(|c| c.is_pentagon()).count(), 12);
        // Together they are the globe.
        let area: f64 = cells.iter().map(|c| c.area_km2()).sum();
        assert!((area / 510_065_621.724 - 1.0).abs() < 1e-9, "{area}");
        let index: HashSet<Cell> = cells.iter().copied().collect();
        for c in &cells {
            assert_eq!(Cell::at(c.center(), r), Some(*c));
            let next: HashSet<Cell> = c.neighbors().collect();
            assert_eq!(next.len(), if c.is_pentagon() { 5 } else { 6 });
            assert!(!next.contains(c) && next.is_subset(&index));
            assert!(next.iter().all(|n| n.neighbors().any(|b| b == *c)));
        }
    }
}

#[test]
fn the_widest() {
    // The published mean sides in kilometres: not by area, a little less.
    for (r, km) in [(0, 1281.256011), (5, 9.854090990), (8, 0.531414010)] {
        assert!((side(r) * 6371.007 / km - 1.0).abs() < 0.13, "{r}");
    }
    for r in 0..=4 {
        for c in all(r) {
            let b = c.boundary();
            let v = |p: &Coord| {
                let (sin, cos) = p.lat_deg().to_radians().sin_cos();
                let (y, x) = p.lon_deg().to_radians().sin_cos();
                [cos * x, cos * y, sin]
            };
            for p in b.iter().map(v) {
                for q in b.iter().map(v) {
                    let d = (0..3).map(|i| (p[i] - q[i]).powi(2)).sum::<f64>().sqrt();
                    let angle = 2.0 * (d / 2.0).asin();
                    assert!(angle < widest(r), "{c} {}", angle / side(r));
                }
            }
        }
    }
}

#[test]
fn families() {
    for text in ["8009fffffffffff", "811c3ffffffffff", "85283473fffffff"] {
        let c = Cell::parse(text).unwrap();
        let r = c.resolution();
        for finer in r..=r + 3 {
            let children: Vec<Cell> = c.children(finer).collect();
            assert!(children.is_sorted());
            assert_eq!(children.len() as u64, c.children_count(finer));
            assert!(children.iter().all(|x| x.parent(r) == Some(c)));
            let new = |x: &Cell| Cell::new(x.index()) == Some(*x);
            assert!(children.iter().all(new));
        }
        assert_eq!(c.parent(r + 1), None);
        assert_eq!(
            c.children(16).count() + c.children(r.wrapping_sub(1)).count(),
            0
        );
        assert_eq!(c.children(15).take(3).count(), 3);
    }
    assert_eq!(Cell::at(Coord::default(), 16), None);
}

#[test]
fn disks() {
    let c = Cell::parse("85283473fffffff").unwrap();
    for k in 0..5 {
        assert_eq!(c.disk(k).len() as u32, 1 + 3 * k * (k + 1));
    }
    let five = Cell::parse("8009fffffffffff").unwrap();
    for r in 0..=15 {
        let p = five.children(r).next().unwrap();
        assert!(p.is_pentagon());
        assert_eq!((p.disk(1).len(), p.disk(2).len()), (6, 16), "{r}");
    }
    // Not further than the globe goes.
    assert_eq!(five.disk(99).len(), 122);
}

#[test]
fn over_the_180th_meridian_and_the_poles() {
    let box_of = |c: Cell| {
        let r = c.boundary().ring();
        let by = |n: usize| r.iter().map(move |p| p[n]);
        let low = |n| by(n).fold(f64::MAX, f64::min);
        let high = |n| by(n).fold(f64::MIN, f64::max);
        [low(0), low(1), high(0), high(1)]
    };
    let at = |lon, lat, r| Cell::at(Coord::from_degrees(lon, lat), r).unwrap();
    for r in 1..=9 {
        let c = at(180.0, 51.0, r);
        let [w, _, e, _] = box_of(c);
        assert!(w < e && e - w < 60.0 && (e > 180.0) != (w < -180.0), "{c}");
        assert!(c.touches([179.999, 50.0, 180.0, 52.0]));
        assert!(c.touches([-180.0, 50.0, -179.999, 52.0]));
        assert!(c.touches([179.0, 50.0, -179.0, 52.0]));
        assert!(!c.touches([-100.0, 50.0, 100.0, 52.0]));
        for lat in [90.0, -90.0] {
            let c = at(0.0, lat, r);
            let [w, s, e, n] = box_of(c);
            assert!((e - w - 360.0).abs() < 1e-6, "{c}");
            assert!(s == -90.0 || n == 90.0, "{c}");
        }
    }
}

#[test]
fn boxes_are_covered() {
    for (b, r) in [
        ([76.7, 43.1, 77.1, 43.4], 8),
        ([170.0, 50.0, -170.0, 60.0], 3),
        ([-180.0, 80.0, 180.0, 90.0], 3),
        ([20.0, -90.0, 90.0, -80.0], 3),
        ([10.0, 10.0, 10.0, 10.0], 9),
    ] {
        let cells = cover(b, r, 100_000).unwrap();
        let [w, s, mut e, n] = b;
        if e < w {
            e += 360.0;
        }
        for i in 0..=40 {
            for j in 0..=40 {
                let lon = w + (e - w) * f64::from(i) / 40.0;
                let lon = if lon > 180.0 { lon - 360.0 } else { lon };
                let lat = s + (n - s) * f64::from(j) / 40.0;
                let c = Cell::at(Coord::from_degrees(lon, lat), r).unwrap();
                assert!(cells.binary_search(&c).is_ok(), "{b:?} {c}");
            }
        }
        // Nothing far away.
        assert!(cells.iter().all(|c| c.touches(b)));
        assert_eq!(cover(b, r, cells.len()).as_ref(), Some(&cells));
        assert_eq!(cover(b, r, cells.len() - 1), None);
    }
    let whole = [-180.0, -90.0, 180.0, 90.0];
    for r in 0..=2 {
        assert!(cover(whole, r, 1 << 20).unwrap().into_iter().eq(all(r)));
    }
    for bad in [[f64::NAN; 4], [0.0, 9.0, 1.0, 8.0], [0.0, 0.0, 181.0, 1.0]] {
        assert_eq!(cover(bad, 3, 9), Some(Vec::new()));
    }
}

/// Every place there is belongs to one part, those between them to none.
#[test]
fn places_of_parts() {
    let of = |lon, lat, r| Cell::at(Coord::from_degrees(lon, lat), r).unwrap();
    let five = all(3).find(|c| c.is_pentagon()).unwrap();
    for parent in [
        of(76.9, 43.2, 3),
        of(179.99, -17.0, 3),
        of(0.0, 90.0, 3),
        five,
    ] {
        for r in 3..=6 {
            let parts: Vec<Cell> = parent.children(r).collect();
            let found = (0..1 << (3 * (r - 3))).filter_map(|n| parent.part_at(r, n));
            assert!(found.eq(parts.iter().copied()), "{parent} {r}");
            for c in &parts {
                assert_eq!(parent.part_at(r, c.place_in(3)), Some(*c));
            }
        }
        assert_eq!(parent.part_at(4, 8), None);
        assert_eq!(parent.part_at(2, 0), None);
        assert_eq!(parent.part_at(16, 0), None);
    }
}
