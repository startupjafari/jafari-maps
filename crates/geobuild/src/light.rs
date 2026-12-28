//! A light map of a country out of its detailed one: what is seen up to a
//! zoom of a region, all settlements, and the places the world knows. Streets,
//! houses and shops are not in it.

use crate::Progress;
use anyhow::{Context, Result};
use geocore::{Attrs, Class, Coord, Feature, Geometry, Layer, SourceKind};
use geoformat::features::{BLOBS, FeatureFile, TAG_META, encode_blob_in, write_boxes};
use geoformat::{ContainerWriter, FileKind};
use rayon::prelude::*;
use std::path::Path;

/// Coordinates are rounded to 1e-6 degrees, 11 cm.
const UNIT: u16 = 10;
/// Metres a line may leave its place: a tenth of a pixel of zoom 11.
const ASIDE: f64 = 5.0;
const METRES: f64 = 0.011_119_5;
const BLOCK: usize = 2048;

/// Whether the light map has it, and with what.
fn keep(f: &Feature, zoom: u8) -> bool {
    let Some(info) = f.class.info() else {
        return false;
    };
    match info.layer {
        // Every place with people can be found, whenever it is drawn.
        Layer::Place if matches!(f.class, Class::HAMLET | Class::SUBURB) => true,
        Layer::Poi => info.min_zoom <= zoom || f.attrs.get("wikidata").is_some(),
        Layer::Land | Layer::Water => {
            let whole = f.class == Class::OCEAN && f.id.kind() == SourceKind::Other;
            info.min_zoom <= zoom && (whole || large(f, zoom))
        }
        _ => info.min_zoom <= zoom,
    }
}

/// Large enough to be seen at the last zoom, as the detailed map has it.
fn large(f: &Feature, zoom: u8) -> bool {
    let Geometry::Polygons(p) = &f.geometry else {
        return true;
    };
    let b = f.geometry.bbox();
    let k = b.center().lat_deg().to_radians().cos().max(0.01);
    // Both sides of the equation in units of a tile at the equator.
    let unit = 40_075_016.7 / f64::from(1u32 << zoom) / 4096.0 * k;
    let least = crate::tiles::min_area(f.class, zoom, zoom + 1) as f64 * unit * unit;
    p.iter().any(|p| {
        let o = p.outer.first().copied().unwrap_or_default();
        let at = |c: Coord| {
            let d = |a: i32, b: i32| (f64::from(a) - f64::from(b)) * METRES;
            [d(c.lon, o.lon) * k, d(c.lat, o.lat)]
        };
        let n = p.outer.len();
        let twice: f64 = (0..n)
            .map(|i| (at(p.outer[i]), at(p.outer[(i + 1) % n])))
            .map(|(a, b)| a[0] * b[1] - a[1] * b[0])
            .sum();
        twice.abs() >= least
    })
}

/// Douglas and Peucker: what is left out lies within [`ASIDE`] of the rest.
fn thin(line: &[Coord]) -> Vec<Coord> {
    let n = line.len();
    if n < 3 {
        return line.to_vec();
    }
    let k = line[0].lat_deg().to_radians().cos().max(0.01);
    let at = |c: Coord| {
        let d = |a: i32, b: i32| (f64::from(a) - f64::from(b)) * METRES;
        [d(c.lon, line[0].lon) * k, d(c.lat, line[0].lat)]
    };
    let mut kept = vec![false; n];
    (kept[0], kept[n - 1]) = (true, true);
    let mut open = vec![(0, n - 1)];
    while let Some((a, b)) = open.pop() {
        let (p, q) = (at(line[a]), at(line[b]));
        let d = [q[0] - p[0], q[1] - p[1]];
        let len = d[0] * d[0] + d[1] * d[1];
        let mut far = (ASIDE * ASIDE, None);
        for (i, c) in line.iter().enumerate().take(b).skip(a + 1) {
            let c = at(*c);
            let v = [c[0] - p[0], c[1] - p[1]];
            let t = if len > 0.0 {
                ((v[0] * d[0] + v[1] * d[1]) / len).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let off = (v[0] - t * d[0]).powi(2) + (v[1] - t * d[1]).powi(2);
            if off > far.0 {
                far = (off, Some(i));
            }
        }
        if let Some(i) = far.1 {
            kept[i] = true;
            open.extend([(a, i), (i, b)]);
        }
    }
    let kept = line.iter().zip(kept).filter(|(_, k)| *k);
    kept.map(|(c, _)| *c).collect()
}

fn thin_ring(ring: &[Coord]) -> Vec<Coord> {
    // From the same point whoever has the ring, and closed for the way.
    let start = (0..ring.len()).min_by_key(|i| (ring[*i].lon, ring[*i].lat));
    let mut line = ring.to_vec();
    line.rotate_left(start.unwrap_or(0));
    line.extend(line.first().copied());
    let mut out = thin(&line);
    out.pop();
    if out.len() < 3 { ring.to_vec() } else { out }
}

fn lighter(mut f: Feature) -> Feature {
    // Borders are shared by both sides and joined by their points.
    if f.class.layer() != Some(Layer::Boundary) && f.class != Class::OCEAN {
        match &mut f.geometry {
            Geometry::Points(_) => {}
            Geometry::Lines(l) => l.iter_mut().for_each(|l| *l = thin(l)),
            Geometry::Polygons(p) => {
                for p in p {
                    p.outer = thin_ring(&p.outer);
                    p.holes.iter_mut().for_each(|h| *h = thin_ring(h));
                }
            }
        }
    }
    let place = matches!(f.class.layer(), Some(Layer::Place | Layer::Boundary));
    let needed = |k: &str| {
        let name = k == "name" || matches!(k, "name:kk" | "name:ru" | "name:en");
        name || place
            || matches!(
                k,
                "ref"
                    | "wikidata"
                    | "iata"
                    | "kind"
                    | "layer"
                    | "bridge"
                    | "tunnel"
                    | "ele"
                    | "source"
                    | "source:id"
                    | "intermittent"
                    | "website"
            )
    };
    let attrs = f.attrs.iter().filter(|(k, _)| needed(k));
    f.attrs = attrs
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect::<Attrs>();
    f
}

/// Writes the light objects of `old`; tiles and search are built of them as of
/// any other.
pub fn features(old: &Path, out: &Path, zoom: u8, progress: Progress) -> Result<u64> {
    rewrite(old, out, progress, |f| keep(&f, zoom).then(|| lighter(f)))
}

/// Of the light objects those that can be opened or found. The others, fields
/// and ponds without a name, are only seen, so the tiles are enough for them.
pub fn known(old: &Path, out: &Path, progress: Progress) -> Result<u64> {
    rewrite(old, out, progress, |f| has_card(&f).then_some(f))
}

fn has_card(f: &Feature) -> bool {
    let named = |(k, _): (&str, &str)| k == "ref" || k == "name" || k.starts_with("name:");
    matches!(
        f.class.layer(),
        Some(Layer::Place | Layer::Poi | Layer::Aeroway | Layer::Boundary)
    ) || f.attrs.iter().any(named)
}

fn rewrite(
    old: &Path,
    out: &Path,
    progress: Progress,
    pick: impl Fn(Feature) -> Option<Feature> + Sync,
) -> Result<u64> {
    let file = FeatureFile::open(old).with_context(|| old.display().to_string())?;
    let mut target = ContainerWriter::create(out, FileKind::Features)?;
    target.needs_version(3);
    let c = file.container();
    if c.has(TAG_META) {
        target.section(TAG_META, &c.section(TAG_META)?)?;
    }
    let (mut w, mut boxes) = (target.blobs(BLOBS)?, Vec::new());
    let (mut waiting, mut all) = (Vec::<Feature>::new(), 0);
    let numbers: Vec<usize> = (0..file.block_count()?).collect();
    let last = numbers.len().saturating_sub(1);
    for part in numbers.chunks(256) {
        progress(
            "light",
            part.first()
                .map_or(0.0, |n| *n as f32 / numbers.len() as f32),
        );
        let read = |n: &usize| -> Result<Vec<Feature>> {
            Ok(file.block(*n)?.into_iter().filter_map(&pick).collect())
        };
        let lists: Vec<Vec<Feature>> = part.par_iter().map(read).collect::<Result<_>>()?;
        waiting.extend(lists.into_iter().flatten());
        let end = part.last() == Some(&last);
        let whole = if end {
            waiting.len()
        } else {
            waiting.len() / BLOCK * BLOCK
        };
        let ready: Vec<Feature> = waiting.drain(..whole).collect();
        all += ready.len() as u64;
        let blocks: Vec<Vec<u8>> = (ready.par_chunks(BLOCK))
            .map(|b| encode_blob_in(b, UNIT))
            .collect::<geoformat::Result<_>>()?;
        for blob in blocks {
            // As they are after rounding.
            let mut b = geocore::BBox::EMPTY;
            let list = geoformat::features::decode_blob(&blob)?;
            list.iter().for_each(|f| b.union(&f.geometry.bbox()));
            w.push(boxes.len() as u64, &blob)?;
            boxes.push([b.min.lon, b.min.lat, b.max.lon, b.max.lat]);
        }
    }
    w.finish()?;
    write_boxes(&mut target, &boxes)?;
    target.finish()?;
    progress("done", 1.0);
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use geocore::{FeatureId, Polygon};

    fn feature(class: Class, geometry: Geometry, attrs: &[(&str, &str)]) -> Feature {
        let attrs = attrs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()));
        Feature {
            id: FeatureId::new(SourceKind::Way, 1),
            class,
            geometry,
            attrs: attrs.collect(),
        }
    }

    #[test]
    fn what_is_seen_from_afar_and_what_is_known_stay() {
        let point = || Geometry::Points(vec![Coord::from_degrees(5.0, 52.0)]);
        let line = || Geometry::Lines(vec![vec![Coord::new(0, 0), Coord::new(9, 9)]]);
        let square = |side: i32| {
            let c = |x, y| Coord::new(50_000_000 + x * side, 520_000_000 + y * side);
            Geometry::Polygons(vec![Polygon {
                outer: vec![c(0, 0), c(1, 0), c(1, 1), c(0, 1)],
                holes: vec![],
            }])
        };
        let is = |f: Feature| keep(&f, 11);
        assert!(is(feature(Class::VILLAGE, point(), &[])));
        assert!(is(feature(Class::HAMLET, point(), &[])));
        assert!(!is(feature(Class::MUSEUM, point(), &[])));
        assert!(is(feature(Class::MUSEUM, point(), &[("wikidata", "Q1")])));
        assert!(is(feature(Class::SECONDARY, line(), &[])));
        assert!(!is(feature(Class::RESIDENTIAL_ROAD, line(), &[])));
        assert!(!is(feature(Class::BUILDING, square(90_000), &[])));
        assert!(is(feature(Class::LAKE, square(90_000), &[])));
        assert!(!is(feature(Class::LAKE, square(300), &[])));
        assert!(!has_card(&feature(Class::LAKE, square(90_000), &[])));
        assert!(has_card(&feature(
            Class::LAKE,
            square(90_000),
            &[("name", "A")]
        )));
        assert!(has_card(&feature(Class::VILLAGE, point(), &[])));
    }

    #[test]
    fn thin_lines_stay_near() {
        let line: Vec<Coord> = (0..500)
            .map(|i| {
                Coord::new(
                    i * 900,
                    520_000_000 + (f64::from(i) / 9.0).sin().mul_add(2500.0, 0.0) as i32,
                )
            })
            .collect();
        let less = thin(&line);
        assert!(less.len() < 250 && less.len() > 40, "{}", less.len());
        assert_eq!((less[0], less.last()), (line[0], line.last()));
        // A ring does not depend on where it begins.
        let ring: Vec<Coord> = (0..90)
            .map(|i| f64::from(i) / 90.0 * std::f64::consts::TAU)
            .map(|a| Coord::new((a.cos() * 9e4) as i32, (a.sin() * 9e4) as i32))
            .collect();
        let mut other = ring.clone();
        other.rotate_left(31);
        assert_eq!(thin_ring(&ring), thin_ring(&other));
        assert_eq!(thin(&line[..2]), line[..2]);
    }
}
