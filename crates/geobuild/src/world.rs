//! An overview of the whole world from Natural Earth (public domain): what
//! surrounds the detailed data at small scales.

use crate::extsort::Sorter;
use crate::{Progress, Stats, add, features, rings};
use anyhow::{Context, Result};
use geocore::{Attrs, Class, Coord, Feature, FeatureId, Geometry, SourceKind};
use geoformat::features::{self as format, FeatureWriter};
use geoformat::tile::keys;
use geoformat::{ContainerWriter, FileKind};
use geosource::registry;
use geosource::shapefile::{Shape, Table, shapes, unzip};
use std::collections::HashMap;
use std::path::Path;

/// Archives that [`build`] expects in its input directory.
pub const FILES: [&str; 4] = [
    "ne_10m_ocean.zip",
    "ne_10m_lakes.zip",
    "ne_10m_admin_0_boundary_lines_land.zip",
    "ne_10m_admin_0_countries.zip",
];

/// Features of the overview have ids `Other` | table | row.
fn id(table: usize, row: usize) -> FeatureId {
    FeatureId::new(SourceKind::Other, (table as u64) << 32 | row as u64)
}

/// Highest zoom of [`build_base`]: Natural Earth is drawn for 1:10 000 000.
pub const BASE_ZOOM: u8 = 9;

/// Converts the archives in `dir` to a feature file for
/// [`crate::TileOptions::world`].
pub fn build(dir: &Path, out: &Path, meta: &str, progress: Progress) -> Result<Stats> {
    convert(dir, out, meta, false, progress)
}

/// Makes the overview a map of its own, `features.jgf` and `tiles.jgf` in
/// `out`: what is seen where no country is installed, see `docs/WORLD.md`.
pub fn build_base(dir: &Path, out: &Path, meta: &str, progress: Progress) -> Result<Stats> {
    let features = out.join("features.jgf");
    convert(dir, &features, meta, true, progress)?;
    let opts = crate::TileOptions {
        max_zoom: BASE_ZOOM,
        world: None,
        meta: meta.into(),
        ..Default::default()
    };
    crate::build_tiles(&features, &out.join("tiles.jgf"), &opts, progress)
}

/// ISO 3166-1 alpha-2 by the code of Natural Earth.
type Codes = HashMap<String, String>;

fn codes(dir: &Path) -> Result<Codes> {
    let path = dir.join(FILES[3]);
    let zip = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
    let table = Table::parse(&unzip(&zip, ".dbf")?)?;
    Ok((0..table.len())
        .filter_map(|row| Some((table.get(row, "adm0_a3")?, table.get(row, "iso_a2_eh")?)))
        .filter(|(_, iso)| iso.len() == 2 && iso.bytes().all(|b| b.is_ascii_uppercase()))
        .collect())
}

/// `alone`: a map of its own and not a backdrop for one country.
fn convert(dir: &Path, out: &Path, meta: &str, alone: bool, progress: Progress) -> Result<Stats> {
    let codes = codes(dir)?;
    let start = std::time::Instant::now();
    let tmp = out.parent().context("output directory")?;
    std::fs::create_dir_all(tmp)?;
    let sorter = Sorter::new(tmp, 48 << 20)?;
    let mut stats = Stats::default();
    for (n, name) in FILES.iter().enumerate() {
        progress(name, n as f32 / FILES.len() as f32);
        let path = dir.join(name);
        let zip = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        let list = shapes(&unzip(&zip, ".shp")?)?;
        let table = Table::parse(&unzip(&zip, ".dbf")?)?;
        anyhow::ensure!(list.len() == table.len(), "{name}: shapes without rows");
        sorter.with(|w| {
            for (row, shape) in list.into_iter().enumerate() {
                let Some((class, geometry, attrs)) = feature(n, &table, row, shape, &codes, alone)
                else {
                    add(&mut stats.dropped, "not used on the map", 1);
                    continue;
                };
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
    codes: &Codes,
    alone: bool,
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
            // They mark a border as a coarse one, whose countries may have
            // brought a better one.
            let code = |f: &str| get(f).and_then(|a3| codes.get(&a3).cloned());
            let or_unknown = |c: Option<String>| Some(c.unwrap_or_else(|| "-".into()));
            set(keys::LEFT, or_unknown(code("adm0_a3_l")));
            set(keys::RIGHT, or_unknown(code("adm0_a3_r")));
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
            if alone {
                let known = |r: &&registry::Region| r.country == get("adm0_a3").as_deref();
                let known = registry::regions().find(known);
                set("name:kk", known.map(|r| r.names[0].to_owned()));
            }
            let people = num("pop_est").filter(|v| *v > 0.0);
            set("population", people.map(|v| format!("{v:.0}")));
            // Their zooms count tiles of 256 pixels, ours 512.
            let zoom = (num("min_label")? - 1.0).max(1.0).floor();
            let last = if alone {
                BASE_ZOOM
            } else {
                crate::tiles::WORLD_ZOOMS
            };
            if zoom > f64::from(last) {
                return None;
            }
            set("min_zoom", Some(format!("{zoom:.0}")));
            (Class::COUNTRY, Geometry::Points(vec![at]))
        }
        _ => return None,
    };
    Some((class, geometry, attrs))
}
