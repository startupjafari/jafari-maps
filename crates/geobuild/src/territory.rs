//! `territory.json`: which part of the world a dataset answers for, so that
//! many datasets make one map. The rules are in `docs/WORLD.md`.

use crate::rings;
use anyhow::{Context, Result, bail, ensure};
use geocore::{BBox, Class, Coord, Feature, FeatureId, Geometry, Polygon, geodesy};
use geoformat::features::FeatureFile;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const FILE: &str = "territory.json";
pub const SCHEMA: u32 = 1;
/// Id of the overview of the world, and of the map made of everything.
pub const BASE: &str = "world-base";
pub const WORLD: &str = "world";

const MAX_BYTES: u64 = 16 << 20;
const MAX_POINTS: usize = 1_000_000;
/// The borders only divide a strip that both neighbours have, so they need
/// not be exact.
const TOLERANCE: f64 = 50.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Territory {
    /// ISO 3166-1 alpha-2.
    pub countries: Vec<String>,
    /// How far the extract has data.
    pub limits: Vec<Polygon>,
    /// Borders of countries that are complete in the extract.
    pub own: Vec<Country>,
}

/// One border relation. A neighbour's exclave may be complete in an extract
/// too; the id tells that both datasets speak of the same country.
#[derive(Clone, Debug, PartialEq)]
pub struct Country {
    pub id: FeatureId,
    pub area: f64,
    pub polygons: Vec<Polygon>,
}

pub(crate) type Rings = Vec<Vec<Vec<[f64; 2]>>>;

#[derive(Serialize, Deserialize)]
struct File {
    schema: u32,
    #[serde(default)]
    countries: Vec<String>,
    limits: Rings,
    #[serde(default)]
    own: Vec<Own>,
}

#[derive(Serialize, Deserialize)]
struct Own {
    /// Number of the border relation in OSM.
    relation: u64,
    polygons: Rings,
}

fn area(polys: &[Polygon]) -> f64 {
    polys
        .iter()
        .map(|p| {
            let holes: f64 = p.holes.iter().map(|h| geodesy::ring_area(h)).sum();
            (geodesy::ring_area(&p.outer) - holes).max(0.0)
        })
        .sum()
}

pub fn contains(polys: &[Polygon], p: Coord) -> bool {
    polys.iter().any(|x| rings::contains(x, p))
}

pub(crate) fn to_rings(polys: &[Polygon]) -> Rings {
    let ring = |r: &Vec<Coord>| r.iter().map(|c| [c.lon_deg(), c.lat_deg()]).collect();
    polys
        .iter()
        .map(|p| {
            std::iter::once(&p.outer)
                .chain(&p.holes)
                .map(ring)
                .collect()
        })
        .collect()
}

pub(crate) fn from_rings(list: Rings, points: &mut usize) -> Result<Vec<Polygon>> {
    let mut out = Vec::with_capacity(list.len());
    for p in list {
        let mut rings = Vec::with_capacity(p.len());
        for r in p {
            *points += r.len();
            ensure!(*points <= MAX_POINTS, "too many points");
            let mut ring = Vec::with_capacity(r.len());
            for [lon, lat] in r {
                ensure!(
                    (-180.0..=180.0).contains(&lon) && (-90.0..=90.0).contains(&lat),
                    "a point outside the world"
                );
                ring.push(Coord::from_degrees(lon, lat));
            }
            if ring.len() > 1 && ring.first() == ring.last() {
                ring.pop();
            }
            ensure!(ring.len() >= 3, "a ring of less than three points");
            rings.push(ring);
        }
        let mut rings = rings.into_iter();
        out.push(Polygon {
            outer: rings.next().context("a polygon without rings")?,
            holes: rings.collect(),
        });
    }
    Ok(out)
}

impl Territory {
    pub fn to_json(&self) -> Result<String> {
        let own = self.own.iter().map(|c| Own {
            relation: c.id.source_id(),
            polygons: to_rings(&c.polygons),
        });
        Ok(serde_json::to_string(&File {
            schema: SCHEMA,
            countries: self.countries.clone(),
            limits: to_rings(&self.limits),
            own: own.collect(),
        })?)
    }

    pub fn from_json(text: &str) -> Result<Self> {
        let f: File = serde_json::from_str(text).context(FILE)?;
        ensure!(f.schema == SCHEMA, "{FILE}: schema {}", f.schema);
        let ok = |c: &String| c.len() == 2 && c.bytes().all(|b| b.is_ascii_uppercase());
        ensure!(f.countries.iter().all(ok), "{FILE}: a bad country code");
        let mut points = 0;
        let limits = from_rings(f.limits, &mut points)?;
        ensure!(!limits.is_empty(), "{FILE}: no limits");
        let mut own = Vec::with_capacity(f.own.len());
        for o in f.own {
            let polygons = from_rings(o.polygons, &mut points)?;
            own.push(Country {
                id: FeatureId::new(geocore::SourceKind::Relation, o.relation),
                area: area(&polygons),
                polygons,
            });
        }
        Ok(Self {
            countries: f.countries,
            limits,
            own,
        })
    }

    pub fn read(path: &Path) -> Result<Self> {
        let len = std::fs::metadata(path)?.len();
        fits(len)?;
        Self::from_json(&std::fs::read_to_string(path)?)
    }

    pub fn limits_area(&self) -> f64 {
        area(&self.limits)
    }

    /// West and east of a territory on both sides of the 180th meridian, whose
    /// box is all the way round the world: east is more than 180 then. `None`:
    /// its box is good as it is.
    pub fn over_180(&self) -> Option<[f64; 2]> {
        let mut spans: Vec<[i32; 2]> = self
            .limits
            .iter()
            .map(|p| BBox::of(p.outer.iter().copied()))
            .map(|b| [b.min.lon, b.max.lon])
            .collect();
        spans.sort_unstable();
        let mut end = spans.first()?[1];
        // The widest part of the world without it: from where to where.
        let mut gap = [0; 2];
        for s in &spans[1..] {
            if i64::from(s[0]) - i64::from(end) > i64::from(gap[1]) - i64::from(gap[0]) {
                gap = [end, s[0]];
            }
            end = end.max(s[1]);
        }
        let outside = i64::from(spans[0][0]) - i64::from(end) + 3_600_000_000;
        (i64::from(gap[1]) - i64::from(gap[0]) > outside).then(|| {
            let degrees = |v: i32| f64::from(v) / geocore::coord::SCALE;
            [degrees(gap[1]), degrees(gap[0]) + 360.0]
        })
    }

    pub fn bbox(&self) -> BBox {
        let own = self.own.iter().flat_map(|c| &c.polygons);
        let mut b = BBox::EMPTY;
        for p in self.limits.iter().chain(own) {
            b.union(&BBox::of(p.outer.iter().copied()));
        }
        b
    }
}

/// Reads the polygon filter format that Geofabrik publishes next to every
/// extract (`.poly`). Outlines that go over the 180th meridian are cut there.
pub fn parse_poly(text: &str) -> Result<Vec<Polygon>> {
    ensure!(text.len() as u64 <= MAX_BYTES, "the outline is too large");
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    lines.next().context("an empty outline")?; // its name
    let (mut outer, mut holes) = (Vec::new(), Vec::new());
    loop {
        let name = lines.next().context("the outline ends too early")?;
        if name == "END" {
            break;
        }
        let mut ring: Vec<[f64; 2]> = Vec::new();
        loop {
            let l = lines.next().context("the outline ends too early")?;
            if l == "END" {
                break;
            }
            let mut n = l.split_whitespace().map(str::parse::<f64>);
            let (Some(Ok(lon)), Some(Ok(lat)), None) = (n.next(), n.next(), n.next()) else {
                bail!("not a point: {:?}", l.chars().take(40).collect::<String>());
            };
            ensure!(
                lon.abs() <= 540.0 && lat.abs() <= 90.0,
                "a point outside the world"
            );
            ring.push([lon, lat]);
        }
        let to = if name.starts_with('!') {
            &mut holes
        } else {
            &mut outer
        };
        for turn in [-360.0, 0.0, 360.0] {
            let moved: Vec<_> = ring.iter().map(|p| [p[0] + turn, p[1]]).collect();
            let r = crate::clip::cut_ring(&moved, 0, 180.0, 1.0);
            let r = crate::clip::cut_ring(&r, 0, -180.0, -1.0);
            let r: Vec<Coord> = r.iter().map(|p| Coord::from_degrees(p[0], p[1])).collect();
            let mut loops = Vec::new();
            rings::simple_loops(&r, &mut loops);
            loops.retain(|r| rings::area2(r) != 0);
            to.extend(loops);
        }
    }
    ensure!(!outer.is_empty(), "the outline has no area");
    let mut polys: Vec<Polygon> = outer
        .into_iter()
        .map(|outer| Polygon {
            outer,
            holes: Vec::new(),
        })
        .collect();
    for h in holes {
        let Some(at) = rings::interior_point(&h, &[]) else {
            continue;
        };
        for p in &mut polys {
            if rings::contains(p, at) {
                p.holes.push(h.clone());
            }
        }
    }
    Ok(polys)
}

/// Finds the borders for a dataset. `limits` come from [`parse_poly`].
pub fn build(features: &Path, limits: Vec<Polygon>, countries: Vec<String>) -> Result<Territory> {
    let file = FeatureFile::open(features)?;
    let mut found: Vec<Feature> = (0..file.block_count()?)
        .into_par_iter()
        .map(|i| -> Result<Vec<Feature>> {
            let mut l = file.block(i)?;
            l.retain(|f| f.class == Class::COUNTRY_BORDER);
            Ok(l)
        })
        .try_reduce(Vec::new, |mut a, b| {
            a.extend(b);
            Ok(a)
        })?;
    found.sort_by_key(|f| f.id);
    // Beyond the limits the extract has only what crosses them.
    let whole = |p: &Polygon| {
        let inside = p.outer.iter().filter(|c| contains(&limits, **c)).count();
        inside * 100 >= p.outer.len() * 99
    };
    let mut borders = Vec::new();
    for f in found {
        if let Geometry::Polygons(p) = f.geometry {
            let p: Vec<Polygon> = p.into_iter().filter(whole).collect();
            if has_land_of(&limits, &p) {
                borders.push((f.id, p));
            }
        }
    }
    fitting(&borders, &limits, &countries)
}

/// The borders as exact as a reader of the file accepts: a coast of fjords
/// and islands may have more points than that.
fn fitting(
    borders: &[(FeatureId, Vec<Polygon>)],
    limits: &[Polygon],
    countries: &[String],
) -> Result<Territory> {
    let mut tolerance = TOLERANCE;
    loop {
        let shorter = |p: &Polygon| {
            let short = |r: &Vec<Coord>| simplify(r, tolerance);
            Some(Polygon {
                outer: short(&p.outer)?,
                holes: p.holes.iter().filter_map(short).collect(),
            })
        };
        let own = borders.iter().map(|(id, p)| {
            let polygons: Vec<Polygon> = p.iter().filter_map(shorter).collect();
            Country {
                id: *id,
                area: area(&polygons),
                polygons,
            }
        });
        let t = Territory {
            countries: countries.to_vec(),
            limits: limits.to_vec(),
            own: own.filter(|c| !c.polygons.is_empty()).collect(),
        };
        // What is written must be readable, and equal to what was measured.
        let text = t.to_json()?;
        let read = fits(text.len() as u64).and_then(|()| Territory::from_json(&text));
        if read.is_ok() || tolerance > 50.0 * TOLERANCE {
            return read;
        }
        tolerance *= 2.0;
    }
}

/// Has an extract the greater part of a country, and not a hole there?
/// All ways of the border of an enclave are in the extract around it, and its
/// land is a hole in the limits: Lesotho in South Africa.
pub(crate) fn has_land_of(limits: &[Polygon], country: &[Polygon]) -> bool {
    /// Places looked at in each direction.
    const SIDE: i64 = 12;
    // Countries of a thousand islands are many, and so are the places.
    let boxed = |l: &[Polygon]| -> Vec<BBox> {
        let of = |p: &Polygon| BBox::of(p.outer.iter().copied());
        l.iter().map(of).collect()
    };
    let (land, data) = (boxed(country), boxed(limits));
    let near = |l: &'_ [Polygon], boxes: &[BBox], c: Coord, is: &dyn Fn(&Polygon) -> bool| {
        let mut near = l.iter().zip(boxes).filter(|(_, b)| b.contains(c));
        near.any(|(p, _)| is(p))
    };
    let b = BBox::of(country.iter().flat_map(|p| p.outer.iter().copied()));
    let part = |from: i32, to: i32, n: i64| {
        (i64::from(from) + (i64::from(to) - i64::from(from)) * (2 * n + 1) / (2 * SIDE)) as i32
    };
    let places = (0..SIDE * SIDE).map(|i| {
        let lon = part(b.min.lon, b.max.lon, i % SIDE);
        Coord::new(lon, part(b.min.lat, b.max.lat, i / SIDE))
    });
    let (mut lost, mut all) = (0, 0);
    for c in places.filter(|c| near(country, &land, *c, &|p| rings::contains(p, *c))) {
        all += 1;
        let hole = |p: &Polygon| {
            let mut holes = p.holes.iter();
            holes.any(|h| rings::locate(c, h) == rings::Side::Inside)
        };
        lost += i32::from(near(limits, &data, c, &hole));
    }
    lost * 2 <= all
}

fn fits(bytes: u64) -> Result<()> {
    ensure!(bytes <= MAX_BYTES, "{FILE} is too large: {bytes} bytes");
    Ok(())
}

/// Douglas and Peucker's method for a ring; `None` if nothing is left.
pub(crate) fn simplify(ring: &[Coord], tolerance: f64) -> Option<Vec<Coord>> {
    let first = *ring.first()?;
    // The point farthest from the first divides the ring into two lines.
    let far = (1..ring.len()).max_by_key(|&i| {
        let d = |a: i32, b: i32| i128::from(i64::from(a) - i64::from(b)).pow(2);
        d(ring[i].lon, first.lon) + d(ring[i].lat, first.lat)
    })?;
    let mut closed = ring.to_vec();
    closed.push(first);
    let mut keep = vec![false; closed.len()];
    for i in [0, far, ring.len()] {
        keep[i] = true;
    }
    let mut stack = vec![(0, far), (far, ring.len())];
    while let Some((a, b)) = stack.pop() {
        let k = closed[a].lat_deg().to_radians().cos().max(0.01);
        let xy = |c: Coord| {
            [
                f64::from(c.lon) * k * 0.011_132,
                f64::from(c.lat) * 0.011_132,
            ]
        };
        let (p, q) = (xy(closed[a]), xy(closed[b]));
        let v = [q[0] - p[0], q[1] - p[1]];
        let len = v[0] * v[0] + v[1] * v[1];
        let worst = (a + 1..b)
            .map(|i| {
                let c = xy(closed[i]);
                let w = [c[0] - p[0], c[1] - p[1]];
                let t = if len > 0.0 {
                    ((w[0] * v[0] + w[1] * v[1]) / len).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                ((w[0] - t * v[0]).hypot(w[1] - t * v[1]), i)
            })
            .max_by(|x, y| x.0.total_cmp(&y.0));
        if let Some((d, i)) = worst
            && d > tolerance
        {
            keep[i] = true;
            stack.extend([(a, i), (i, b)]);
        }
    }
    closed.pop();
    let out: Vec<Coord> = closed
        .into_iter()
        .zip(keep)
        .filter_map(|(c, k)| k.then_some(c))
        .collect();
    (out.len() >= 3).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const POLY: &str =
        "none\n1\n 0 0\n 10 0\n 10 10\n 0 10\n 0 0\nEND\n!2\n 4 4\n 6 4\n 6 6\n 4 6\nEND\nEND\n";

    fn at(lon: f64, lat: f64) -> Coord {
        Coord::from_degrees(lon, lat)
    }

    #[test]
    fn outlines_have_holes_and_pass_the_date_line() {
        let p = parse_poly(POLY).unwrap();
        assert!(contains(&p, at(1.0, 1.0)) && !contains(&p, at(5.0, 5.0)));
        let p = parse_poly("x\n1\n170 0\n190 0\n190 10\n170 10\nEND\nEND").unwrap();
        assert_eq!(p.len(), 2);
        assert!(contains(&p, at(175.0, 5.0)) && contains(&p, at(-175.0, 5.0)));
        assert!(!contains(&p, at(-165.0, 5.0)) && !contains(&p, at(0.0, 5.0)));
    }

    #[test]
    fn an_enclave_that_is_a_hole_is_not_there() {
        // The hole goes from 4 to 6; its border is a little outside of it.
        let p = parse_poly(POLY).unwrap();
        let square = |a: f64, b: f64| Polygon {
            outer: vec![at(a, a), at(b, a), at(b, b), at(a, b)],
            holes: vec![],
        };
        assert!(!has_land_of(&p, &[square(3.99, 6.01)]));
        assert!(has_land_of(&p, &[square(1.0, 2.0)]) && has_land_of(&p, &[]));
        let around = Polygon {
            holes: vec![square(3.99, 6.01).outer],
            ..square(0.0, 10.0)
        };
        assert!(has_land_of(&p, &[around]));
        // The water of a coast may lie beyond the limits.
        assert!(has_land_of(&p, &[square(9.0, 12.0)]));
    }

    #[test]
    fn damaged_outlines_are_errors() {
        for bad in [
            "",
            "x",
            "x\n1\n0 0\n1 1",
            "x\nEND",
            "x\n1\n0 zero\nEND\nEND",
            "x\n1\n0 0 0\nEND\nEND",
            "x\n1\nnan 0\n1 1\n2 0\nEND\nEND",
            "x\n1\n0 0\n1 1\nEND\nEND",
            "<!DOCTYPE HTML>\n<html>\n</html>",
        ] {
            assert!(parse_poly(bad).is_err(), "{bad:?}");
        }
        for bad in [
            "{}",
            r#"{"schema":2,"limits":[[[[0,0],[1,0],[1,1]]]]}"#,
            r#"{"schema":1,"limits":[]}"#,
            r#"{"schema":1,"limits":[[]]}"#,
            r#"{"schema":1,"limits":[[[[0,0],[1,0]]]]}"#,
            r#"{"schema":1,"limits":[[[[0,0],[1,0],[1,100]]]]}"#,
            r#"{"schema":1,"countries":["../"],"limits":[[[[0,0],[1,0],[1,1]]]]}"#,
        ] {
            assert!(Territory::from_json(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn json_round_trip() {
        let t = Territory {
            countries: vec!["KZ".into()],
            limits: parse_poly(POLY).unwrap(),
            own: vec![],
        };
        assert_eq!(Territory::from_json(&t.to_json().unwrap()).unwrap(), t);
    }

    #[test]
    fn a_border_of_too_many_points_is_made_shorter() {
        // A comb with teeth of 80 m along a circle of 5 degrees.
        let n = 1_100_000;
        let ring: Vec<Coord> = (0..n)
            .map(|i| {
                let a = f64::from(i) * std::f64::consts::TAU / f64::from(n);
                let r = 5.0 + f64::from(i % 2) * 0.000_75;
                at(20.0 + r * a.cos(), r * a.sin())
            })
            .collect();
        let id = FeatureId::new(geocore::SourceKind::Relation, 1);
        let border = Polygon {
            outer: ring,
            holes: vec![],
        };
        let limits = parse_poly("x\n1\n10 -10\n30 -10\n30 10\n10 10\nEND\nEND").unwrap();
        let t = fitting(&[(id, vec![border])], &limits, &["KZ".into()]).unwrap();
        assert!(t.to_json().unwrap().len() as u64 <= MAX_BYTES);
        assert!(contains(&t.own[0].polygons, at(20.0, 0.0)));
        assert!(t.own[0].polygons[0].outer.len() > 50);
    }

    #[test]
    fn borders_keep_their_shape() {
        // A square with a point every 100 m or so, off the line by 5 m.
        let side =
            |f: &dyn Fn(i32) -> (i32, i32)| (0..100).map(|i| f(i * 10_000)).collect::<Vec<_>>();
        let off = |i: i32| (i / 10_000 % 2) * 400;
        let mut r = side(&|i| (i, off(i)));
        r.extend(side(&|i| (1_000_000 + off(i), i)));
        r.extend(side(&|i| (1_000_000 - i, 1_000_000 + off(i))));
        r.extend(side(&|i| (off(i), 1_000_000 - i)));
        let ring: Vec<Coord> = r.into_iter().map(|(x, y)| Coord::new(x, y)).collect();
        let s = simplify(&ring, TOLERANCE).unwrap();
        assert!(s.len() < 12, "{}", s.len());
        let (a, b) = (geodesy::ring_area(&ring), geodesy::ring_area(&s));
        assert!((a - b).abs() < a * 0.01);
    }
}
