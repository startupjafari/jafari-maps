//! Outlines of the extracts: up to them a region has data. They come from the
//! `.poly` files next to the extracts and are written by `data/regions.py`.

use geocore::varint::{Corrupt, Cursor};
use geocore::{BBox, Coord, Polygon};
use std::io::Read;
use std::sync::OnceLock;

const FILE: &[u8] = include_bytes!("../data/outlines.bin");

type List = Vec<(String, Vec<Polygon>)>;

fn parse(raw: &[u8]) -> Result<List, Corrupt> {
    let mut c = Cursor::new(raw);
    let mut out = List::new();
    for _ in 0..c.count()? {
        let id = String::from_utf8_lossy(c.bytes()?).into_owned();
        let mut c = Cursor::new(c.bytes()?);
        let (mut polys, mut holes): (Vec<Polygon>, Vec<Vec<Coord>>) = Default::default();
        for _ in 0..c.count()? {
            let hole = c.varint()? == 1;
            let points = c.count()?;
            let mut ring = Vec::with_capacity(points);
            let (mut lon, mut lat) = (0i64, 0i64);
            for _ in 0..points {
                lon += c.signed()?;
                lat += c.signed()?;
                ring.push(Coord::new(lon as i32, lat as i32));
            }
            if ring.first() == ring.last() {
                ring.pop();
            }
            if hole {
                holes.push(ring);
            } else {
                polys.push(Polygon {
                    outer: ring,
                    holes: Vec::new(),
                });
            }
        }
        for h in holes {
            let b = BBox::of(h.iter().copied());
            // A hole lies in the one part whose box holds it.
            let around = |p: &&mut Polygon| {
                let o = BBox::of(p.outer.iter().copied());
                o.contains(b.min) && o.contains(b.max)
            };
            if let Some(p) = polys.iter_mut().find(around) {
                p.holes.push(h);
            }
        }
        out.push((id, polys));
    }
    Ok(out)
}

fn all() -> &'static List {
    static ALL: OnceLock<List> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut raw = Vec::new();
        flate2::read::ZlibDecoder::new(FILE)
            .read_to_end(&mut raw)
            .expect("the file is part of the program");
        parse(&raw).expect("the file is part of the program")
    })
}

/// Outline of the extract of a region; empty for regions that are not parts
/// of the world map.
pub fn limits(region: &str) -> &'static [Polygon] {
    let found = all().iter().find(|(id, _)| id == region);
    found.map_or(&[], |(_, p)| p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outlines_are_where_the_countries_are() {
        let of = |id: &str| {
            let mut b = BBox::EMPTY;
            for p in limits(id) {
                assert!(p.outer.len() >= 3);
                b.union(&BBox::of(p.outer.iter().copied()));
            }
            b
        };
        let has = |id: &str, lon, lat| of(id).contains(Coord::from_degrees(lon, lat));
        assert!(has("kazakhstan", 76.95, 43.25) && !has("kazakhstan", 37.6, 55.7));
        assert!(has("caribbean", -59.55, 13.18) && has("new-zealand", -176.5, -44.0));
        // Parts of countries touch, and overlap a little.
        for (north, south, lat) in [
            ("germany-north", "germany-south", 50.86),
            ("france-north", "france-south", 46.87),
            ("us-west-north", "us-west-south", 42.0),
        ] {
            let edges = [of(north).min.lat, of(south).max.lat].map(|v| f64::from(v) / 1e7 - lat);
            assert!((edges[0] + 0.02).abs() < 1e-6 && (edges[1] - 0.02).abs() < 1e-6);
        }
        assert!(has("russia-east", -170.0, 66.0) && has("russia-west", 20.5, 54.7));
        assert!(!has("russia-west", 60.6, 56.8) && has("russia-east", 60.6, 56.8));
        assert!(has("germany-north", 10.0, 53.5) && !has("germany-north", 11.5, 48.1));
        assert!(has("canada-north", -120.0, 65.0) && !has("canada-west", -120.0, 65.0));
        // Islands that Geofabrik has in no extract, by Natural Earth.
        for (id, lon, lat) in [
            ("bouvet-island", 3.42, -54.42),
            ("south-georgia", -36.5, -54.4),
            ("french-southern-territories", 69.5, -49.3),
            ("french-southern-territories", 51.77, -46.39),
            ("british-indian-ocean-territory", 72.43, -7.3),
            ("us-outlying-islands", -169.53, 16.73),
        ] {
            let box_of = |p: &Polygon| BBox::of(p.outer.iter().copied());
            let at = Coord::from_degrees(lon, lat);
            assert!(limits(id).iter().any(|p| box_of(p).contains(at)), "{id}");
        }
        // The hole is Lesotho.
        assert!(limits("south-africa").iter().any(|p| !p.holes.is_empty()));
        assert!(limits("europe").is_empty() && limits("atlantis").is_empty());
    }

    #[test]
    fn damaged_data_is_an_error() {
        assert!(parse(&[5, 1, b'a', 200]).is_err());
        assert!(parse(&[1, 1, b'a', 3, 1, 0, 9]).is_err());
    }
}
