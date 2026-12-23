//! An overview of the whole world from Natural Earth (public domain): what
//! surrounds the detailed data at small scales.

use crate::extsort::Sorter;
use crate::{Progress, Stats, add, cities, features, rings};
use anyhow::{Context, Result};
use geocore::{Attrs, Class, Coord, Feature, FeatureId, Geometry, SourceKind};
use geoformat::features::{self as format, FeatureWriter};
use geoformat::{ContainerWriter, FileKind};
use geosource::shapefile::{Shape, Table, shapes, unzip};
use std::path::Path;

/// Archives that [`build`] expects in its input directory. Copies made before
/// the last one was added do without cities.
pub const FILES: [&str; 5] = [
    "ne_10m_ocean.zip",
    "ne_10m_lakes.zip",
    "ne_10m_admin_0_boundary_lines_land.zip",
    "ne_10m_admin_0_countries.zip",
    cities::FILE,
];

/// Features of the overview have ids `Other` | table | row.
fn id(table: usize, row: usize) -> FeatureId {
    FeatureId::new(SourceKind::Other, (table as u64) << 32 | row as u64)
}

/// Converts the archives in `dir` to a feature file for
/// [`crate::TileOptions::world`].
pub fn build(dir: &Path, out: &Path, meta: &str, progress: Progress) -> Result<Stats> {
    let start = std::time::Instant::now();
    let tmp = out.parent().context("output directory")?;
    std::fs::create_dir_all(tmp)?;
    let sorter = Sorter::new(tmp, 48 << 20)?;
    let mut stats = Stats::default();
    for (n, name) in FILES.iter().enumerate() {
        progress(name, n as f32 / FILES.len() as f32);
        let path = dir.join(name);
        if *name == cities::FILE && !path.exists() {
            add(&mut stats.dropped, "no file of cities", 1);
            continue;
        }
        let zip = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        let list = shapes(&unzip(&zip, ".shp")?)?;
        let table = Table::parse(&unzip(&zip, ".dbf")?)?;
        anyhow::ensure!(list.len() == table.len(), "{name}: shapes without rows");
        let kazakh = match n {
            3 => cities::countries_in_kazakh(&table),
            _ => Default::default(),
        };
        sorter.with(|w| {
            for (row, shape) in list.into_iter().enumerate() {
                let Some((class, geometry, mut attrs)) = feature(n, &table, row, shape) else {
                    add(&mut stats.dropped, "not used on the map", 1);
                    continue;
                };
                if let Some(name) = kazakh.get(&row) {
                    attrs.set("name:kk", *name);
                }
                add(
                    &mut stats.classes,
                    class.info().map_or("unknown", |i| i.name),
                    1,
                );
                let f = Feature {
                    id: id(n, row),
                    class,
                    geometry,
                    attrs,
                };
                w.push(
                    features::sort_key(&f),
                    &format::encode_block(std::slice::from_ref(&f)),
                );
            }
        })?;
    }
    let mut file = ContainerWriter::create(out, FileKind::Features)?;
    file.section(format::TAG_META, meta.as_bytes())?;
    let mut writer = FeatureWriter::new(&mut file)?;
    features::write_blocks(sorter, &mut writer, |_| {})?;
    let boxes = writer.finish()?;
    format::write_boxes(&mut file, &boxes)?;
    file.finish()?;
    stats.finish(out, start)?;
    Ok(stats)
}

fn feature(
    file: usize,
    table: &Table,
    row: usize,
    shape: Shape,
) -> Option<(Class, Geometry, Attrs)> {
    let get = |f: &str| table.get(row, f);
    let mut attrs = Attrs::default();
    let mut set = |key: &str, v: Option<String>| {
        if let Some(v) = v {
            attrs.set(key, v);
        }
    };
    let (class, geometry) = match (file, shape) {
        (0, Shape::Rings(r)) => (Class::OCEAN, Geometry::Polygons(rings::nest(r))),
        (1, Shape::Rings(r)) => {
            set("name", get("name_en").or_else(|| get("name")));
            set("name:ru", get("name_ru"));
            let class = match get("featurecla").as_deref() {
                Some("Reservoir") => Class::RESERVOIR,
                _ => Class::LAKE,
            };
            (class, Geometry::Polygons(rings::nest(r)))
        }
        (2, Shape::Lines(l)) => {
            let kind = get("featurecla")?;
            if ["Lease", "Overlay", "Unrecognized"]
                .iter()
                .any(|s| kind.starts_with(s))
            {
                return None;
            }
            // Both sides, to leave out borders known from a better source.
            set("left", get("adm0_left"));
            set("right", get("adm0_right"));
            (Class::COUNTRY_BORDER, Geometry::Lines(l))
        }
        (3, _) => {
            let num = |f: &str| get(f)?.parse::<f64>().ok();
            let at = Coord::from_degrees(num("label_x")?, num("label_y")?);
            // Buffer zones, reefs and glaciers of unsettled status stand in
            // the table of countries. Inhabited territories and Antarctica
            // keep their names whatever their status is.
            if get("type").as_deref() == Some("Indeterminate")
                && num("pop_est").is_none_or(|p| p < 100_000.0)
                && get("adm0_a3").as_deref() != Some("ATA")
            {
                return None;
            }
            set("name", get("name_en").or_else(|| get("name")));
            set("name:ru", get("name_ru"));
            let people = num("pop_est").filter(|v| *v > 0.0);
            set("population", people.map(|v| format!("{v:.0}")));
            // Their zooms count tiles of 256 pixels, ours 512.
            let zoom = (num("min_label")? - 1.0).max(1.0).floor();
            if zoom > f64::from(crate::tiles::WORLD_ZOOMS) {
                return None;
            }
            set("min_zoom", Some(format!("{zoom:.0}")));
            (Class::COUNTRY, Geometry::Points(vec![at]))
        }
        (4, shape) => return cities::city(table, row, shape),
        _ => return None,
    };
    Some((class, geometry, attrs))
}
