//! An overview of the whole world from Natural Earth (public domain): what
//! surrounds the detailed data at small scales.

use crate::extsort::Sorter;
use crate::terrain::Water;
use crate::{Progress, Stats, add, cities, features, rings, territory};
use anyhow::{Context, Result, ensure};
use geocore::{Attrs, BBox, Class, Coord, Feature, FeatureId, Geometry, Polygon, SourceKind};
use geoformat::features::{self as format, FeatureWriter};
use geoformat::tile::keys;
use geoformat::{ContainerWriter, FileKind};
use geosource::registry;
use geosource::shapefile::{Shape, Table, shapes, unzip};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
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

/// Stretches that Natural Earth itself does not call an international
/// boundary, by the start of `featurecla`.
const DISPUTED: [&str; 4] = ["Disputed", "Indefinite", "Indeterminant", "Line of control"];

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
        // Borders on land end at 141° E: New Zealand and Hawaii are beyond.
        everywhere: true,
        sparse_sea: true,
    };
    lands(dir)?.write(&out.join(Lands::FILE))?;
    crate::build_tiles(&features, &out.join("tiles.jgf"), &opts, progress)
}

/// Outlines of countries, to say whose land a place is where no country is
/// installed. Coarse: about a kilometre.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Lands {
    lands: Vec<Land>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Land {
    names: BTreeMap<String, String>,
    polygons: territory::Rings,
    #[serde(skip)]
    parts: Vec<(BBox, Polygon)>,
}

impl Lands {
    pub const FILE: &str = "countries.json";
    const MAX_BYTES: u64 = 32 << 20;
    /// Metres.
    const TOLERANCE: f64 = 1000.0;

    fn write(&self, path: &Path) -> Result<()> {
        Ok(std::fs::write(path, serde_json::to_vec(self)?)?)
    }

    pub fn read(path: &Path) -> Result<Self> {
        let len = std::fs::metadata(path)?.len();
        ensure!(len <= Self::MAX_BYTES, "{} is too large", Self::FILE);
        let mut out: Self = serde_json::from_slice(&std::fs::read(path)?)?;
        let mut points = 0;
        for l in &mut out.lands {
            let polygons = territory::from_rings(std::mem::take(&mut l.polygons), &mut points)?;
            l.parts = polygons
                .into_iter()
                .map(|p| (BBox::of(p.outer.iter().copied()), p))
                .collect();
        }
        Ok(out)
    }

    /// Names of the country at a place; `None` at sea.
    pub fn at(&self, c: Coord) -> Option<&BTreeMap<String, String>> {
        Some(&self.land(c)?.names)
    }

    /// The outline of the country at a place.
    pub fn outline(&self, c: Coord) -> impl Iterator<Item = &Polygon> {
        let land = self.land(c).into_iter();
        land.flat_map(|l| l.parts.iter().map(|(_, p)| p))
    }

    fn land(&self, c: Coord) -> Option<&Land> {
        let here = |(b, p): &(BBox, Polygon)| b.contains(c) && rings::contains(p, c);
        self.lands.iter().find(|l| l.parts.iter().any(here))
    }
}

fn lands(dir: &Path) -> Result<Lands> {
    let (list, table) = open(dir, FILES[3])?;
    let mut out = Lands::default();
    for (row, shape) in list.into_iter().enumerate() {
        let Shape::Rings(r) = shape else { continue };
        let parts = rings::nest(r).into_iter().map(|p| {
            let small = |r: &Vec<Coord>| territory::simplify(r, Lands::TOLERANCE);
            Polygon {
                outer: small(&p.outer).unwrap_or(p.outer),
                holes: p.holes.iter().filter_map(small).collect(),
            }
        });
        let names: BTreeMap<_, _> = names(&table, row, true).into_iter().collect();
        out.lands.push(Land {
            names,
            polygons: territory::to_rings(&parts.collect::<Vec<_>>()),
            parts: Vec::new(),
        });
    }
    Ok(out)
}

/// `(language, name)` of a country: as the regions are called here if it is
/// one of them. Natural Earth has no Kazakh names.
fn names(table: &Table, row: usize, kazakh: bool) -> Vec<(String, String)> {
    let get = |f: &str| table.get(row, f);
    let known = |r: &&registry::Region| r.country == get("adm0_a3").as_deref();
    let known = registry::regions().find(known).filter(|_| kazakh);
    [
        ("en", get("name_en").or_else(|| get("name"))),
        (
            "ru",
            known
                .map(|r| r.names[1].to_owned())
                .or_else(|| get("name_ru")),
        ),
        (
            "kk",
            known.map(|r| r.names[0].to_owned()).or_else(|| {
                let code = get("iso_a2_eh").filter(|_| kazakh)?;
                Some(geosource::cldr::country(&code)?[0].to_owned())
            }),
        ),
    ]
    .into_iter()
    .filter_map(|(l, n)| Some((l.to_owned(), n?)))
    .collect()
}

/// Surface of the Caspian Sea, metres: it falls by some centimetres a year, and
/// the heights are rounded to more.
const CASPIAN: f32 = -28.0;

/// The ocean and the one sea that is not level with it, for heights that have
/// the bottom of both.
pub fn waters(dir: &Path) -> Result<Vec<Water>> {
    let rings = |shapes: Vec<Shape>| {
        let of = |s| match s {
            Shape::Rings(r) => r,
            _ => Vec::new(),
        };
        shapes.into_iter().flat_map(of).collect()
    };
    let ocean = open(dir, FILES[0])?.0;
    let (lakes, table) = open(dir, FILES[1])?;
    let caspian = (lakes.into_iter().enumerate())
        .filter(|(row, _)| table.get(*row, "name_en").as_deref() == Some("Caspian Sea"))
        .map(|(_, s)| s)
        .collect();
    let water = |shapes, level| Water {
        rings: rings(shapes),
        level,
    };
    Ok(vec![water(ocean, 0.0), water(caspian, CASPIAN)])
}

fn open(dir: &Path, name: &str) -> Result<(Vec<Shape>, Table)> {
    let path = dir.join(name);
    let zip = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
    let list = shapes(&unzip(&zip, ".shp")?)?;
    let table = Table::parse(&unzip(&zip, ".dbf")?)?;
    ensure!(list.len() == table.len(), "{name}: shapes without rows");
    Ok((list, table))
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
    for (n, name) in FILES.into_iter().enumerate() {
        progress(name, n as f32 / FILES.len() as f32);
        if name == cities::FILE && !dir.join(name).exists() {
            add(&mut stats.dropped, "no file of cities", 1);
            continue;
        }
        let (list, table) = open(dir, name)?;
        let kazakh = match n {
            3 => cities::countries_in_kazakh(&table),
            _ => Default::default(),
        };
        sorter.with(|w| {
            for (row, shape) in list.into_iter().enumerate() {
                let Some((class, geometry, mut attrs)) =
                    feature(n, &table, row, shape, &codes, alone)
                else {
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
            // Drawn like the rest; an application may choose dashes.
            if DISPUTED.iter().any(|s| kind.starts_with(s)) {
                set("disputed", Some("yes".into()));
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
            for (lang, name) in names(table, row, alone) {
                let key = if lang == "en" {
                    "name".into()
                } else {
                    format!("name:{lang}")
                };
                set(&key, Some(name));
            }
            if alone {
                set("alt_name", get("name_ru"));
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
        (4, shape) => return cities::city(table, row, shape),
        _ => return None,
    };
    Some((class, geometry, attrs))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lands_are_found_by_a_place() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(Lands::FILE);
        let read = |text: &str| {
            std::fs::write(&path, text).unwrap();
            Lands::read(&path)
        };
        // With a lake or another country inside.
        let good = r#"{"lands":[{"names":{"en":"A"},"polygons":[
            [[[0,0],[10,0],[10,10],[0,10]],[[4,4],[6,4],[6,6],[4,6]]],
            [[[20,0],[21,0],[21,1]]]]}]}"#;
        let lands = read(good).unwrap();
        let at = |lon: f64, lat: f64| lands.at(Coord::from_degrees(lon, lat)).map(|n| &n["en"]);
        assert_eq!(at(1.0, 1.0).unwrap(), "A");
        assert_eq!(at(20.9, 0.5).unwrap(), "A");
        assert!(at(5.0, 5.0).is_none() && at(15.0, 5.0).is_none());
        for bad in [
            "",
            "{",
            r#"{"lands":[{"names":{},"polygons":[[]]}]}"#,
            r#"{"lands":[{"names":{},"polygons":[[[[0,0],[1,1]]]]}]}"#,
            r#"{"lands":[{"names":{},"polygons":[[[[0,0],[999,1],[2,2]]]]}]}"#,
        ] {
            assert!(read(bad).is_err(), "{bad}");
        }
        std::fs::File::create(&path)
            .unwrap()
            .set_len(Lands::MAX_BYTES + 1)
            .unwrap();
        assert!(Lands::read(&path).is_err());
    }
}
