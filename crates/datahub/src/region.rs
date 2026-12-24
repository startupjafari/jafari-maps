//! The box of an administrative unit, from the borders on the map itself.

use anyhow::{Result, bail};
use clitext::tr;
use geocore::{BBox, Class};
use geoformat::features::FeatureFile;
use std::collections::BTreeMap;
use std::path::Path;

/// Names of the units that were found, to choose from.
const SHOWN: usize = 30;

/// Box of the country, region or district that is called `name` in any
/// language, in degrees: west, south, east, north. Of units with the same
/// name the highest is taken; two of the same level are an error.
pub fn find(features: &Path, name: &str) -> Result<[f64; 4]> {
    let file = FeatureFile::open(features)?;
    let wanted = name.trim().to_lowercase();
    let classes = [
        Class::COUNTRY_BORDER,
        Class::REGION_BORDER,
        Class::DISTRICT_BORDER,
    ];
    let mut found: BTreeMap<(usize, u64), BBox> = BTreeMap::new();
    let mut regions: Vec<String> = Vec::new();
    for i in 0..file.block_count()? {
        for f in file.block(i)? {
            let Some(level) = classes.iter().position(|c| *c == f.class) else {
                continue;
            };
            let mut names = (f.attrs.iter())
                .filter(|(k, _)| *k == "name" || k.starts_with("name:"))
                .map(|(_, v)| v);
            if names.any(|n| n.to_lowercase() == wanted) {
                found
                    .entry((level, f.id.0))
                    .or_insert(BBox::EMPTY)
                    .union(&f.geometry.bbox());
            } else if level == 1
                && let Some(n) = f.attrs.name("ru")
            {
                regions.push(n.to_owned());
            }
        }
    }
    let Some((&(level, _), b)) = found.first_key_value() else {
        regions.sort();
        regions.dedup();
        regions.truncate(SHOWN);
        let known = regions.join(", ");
        bail!(tr!(
            kk: "бұл картада {name:?} шекарасы жоқ; өңірлер: {known}. Немесе --bbox беріңіз",
            ru: "на этой карте нет границы {name:?}; области: {known}. Или задайте --bbox",
            en: "there is no border of {name:?} on this map; regions: {known}. Or give --bbox"));
    };
    if found.keys().filter(|k| k.0 == level).count() > 1 {
        bail!(tr!(
            kk: "{name:?} атауы бірнешеу: --bbox беріңіз", ru: "единиц {name:?} несколько: задайте --bbox",
            en: "there are several units {name:?}: give --bbox"));
    }
    Ok([
        b.min.lon_deg(),
        b.min.lat_deg(),
        b.max.lon_deg(),
        b.max.lat_deg(),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use geocore::{Coord, Feature, FeatureId, Geometry, Polygon, SourceKind};
    use geoformat::features::FeatureWriter;
    use geoformat::{ContainerWriter, FileKind};

    fn unit(id: u64, class: Class, name: &str, w: f64, s: f64) -> Feature {
        let c = |x: f64, y: f64| Coord::from_degrees(x, y);
        Feature {
            id: FeatureId::new(SourceKind::Relation, id),
            class,
            geometry: Geometry::Polygons(vec![Polygon {
                outer: vec![c(w, s), c(w + 1.0, s), c(w + 1.0, s + 1.0), c(w, s + 1.0)],
                holes: vec![],
            }]),
            attrs: [("name", "Аты"), ("name:ru", name)].into_iter().collect(),
        }
    }

    #[test]
    fn units_by_name() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("features.jgf");
        let mut file = ContainerWriter::create(&path, FileKind::Features).unwrap();
        let mut w = FeatureWriter::new(&mut file).unwrap();
        let list = [
            unit(1, Class::REGION_BORDER, "Жамбылская область", 70.0, 43.0),
            unit(2, Class::DISTRICT_BORDER, "Жамбылский район", 71.0, 43.0),
            unit(3, Class::DISTRICT_BORDER, "Жамбылский район", 75.0, 43.0),
            unit(4, Class::REGION_BORDER, "Алматы", 76.0, 43.0),
            unit(5, Class::DISTRICT_BORDER, "Алматы", 60.0, 50.0),
        ];
        w.push(FeatureWriter::prepare(&list).unwrap()).unwrap();
        let boxes = w.finish().unwrap();
        geoformat::features::write_boxes(&mut file, &boxes).unwrap();
        file.finish().unwrap();

        let near = |a: [f64; 4], b: [f64; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5);
        let b = find(&path, " жамбылская ОБЛАСТЬ ").unwrap();
        assert!(near(b, [70.0, 43.0, 71.0, 44.0]), "{b:?}");
        let b = find(&path, "Алматы").unwrap();
        assert!(near(b, [76.0, 43.0, 77.0, 44.0]), "the higher: {b:?}");
        let e = find(&path, "Жамбылский район").unwrap_err().to_string();
        assert!(e.contains("several"), "{e}");
        let e = find(&path, "Мангистау").unwrap_err().to_string();
        assert!(e.contains("Алматы") && e.contains("--bbox"), "{e}");
    }
}
