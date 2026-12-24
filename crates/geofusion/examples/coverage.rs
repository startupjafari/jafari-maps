//! What a dataset holds, by region, and how many of its objects have names in
//! each language: `coverage <features.jgf>` prints two Markdown tables.
//!
//! Regions are the outlines of the first administrative level that the file
//! itself has. An object belongs to the region of its label point; a road to
//! that of its middle vertex.

use geocore::{Class, Coord, Feature, Geometry, Layer, geodesy};
use geoformat::features::FeatureFile;
use geofusion::grid::Area;
use rayon::prelude::*;
use std::collections::BTreeMap;

const COLUMNS: [&str; 10] = [
    "Населённые пункты",
    "Школы",
    "Больницы и поликлиники",
    "Аптеки",
    "АЗС",
    "Банки",
    "Банкоматы",
    "Адреса",
    "Здания",
    "Дороги, км",
];

/// Name groups: settlements first, the most important ones on top.
const NAMED: [(&str, &[Class]); 9] = [
    ("Страны", &[Class::COUNTRY]),
    ("Области и районы", &[Class::REGION, Class::DISTRICT]),
    ("Города", &[Class::CITY, Class::TOWN]),
    ("Сёла", &[Class::VILLAGE]),
    ("Малые сёла", &[Class::HAMLET]),
    ("Озёра, водохранилища", &[Class::LAKE, Class::RESERVOIR]),
    ("Реки", &[Class::RIVER]),
    ("Вершины, перевалы", &[Class::PEAK, Class::MOUNTAIN_PASS]),
    (
        "Вокзалы, аэропорты",
        &[Class::TRAIN_STATION, Class::AIRPORT],
    ),
];

type Row = [f64; COLUMNS.len()];
/// All, name, kk, ru, en, wikidata, wikidata without kk, wikidata without ru.
type Names = [u64; 8];

fn position(f: &Feature) -> Option<Coord> {
    match &f.geometry {
        Geometry::Points(p) => p.first().copied(),
        Geometry::Lines(l) => l.first().and_then(|l| l.get(l.len() / 2)).copied(),
        Geometry::Polygons(p) => geobuild::rings::label_point(p),
    }
}

fn columns(f: &Feature) -> Vec<(usize, f64)> {
    let mut out = Vec::new();
    match f.class {
        Class::CITY | Class::TOWN | Class::VILLAGE | Class::HAMLET => out.push((0, 1.0)),
        Class::SCHOOL => out.push((1, 1.0)),
        Class::HOSPITAL | Class::CLINIC => out.push((2, 1.0)),
        Class::PHARMACY => out.push((3, 1.0)),
        Class::FUEL => out.push((4, 1.0)),
        Class::BANK => out.push((5, 1.0)),
        Class::ATM => out.push((6, 1.0)),
        Class::BUILDING => out.push((8, 1.0)),
        c if c.layer() == Some(Layer::Road) => {
            if let Geometry::Lines(l) = &f.geometry {
                let km: f64 = l
                    .iter()
                    .flat_map(|l| l.windows(2))
                    .map(|w| geodesy::haversine(w[0], w[1]) / 1000.0)
                    .sum();
                out.push((9, km));
            }
        }
        _ => {}
    }
    let house = matches!(f.class, Class::BUILDING | Class::HOUSE_NUMBER);
    if house && f.attrs.get("addr:housenumber").is_some() {
        out.push((7, 1.0));
    }
    out
}

fn main() -> anyhow::Result<()> {
    let path = std::env::args().nth(1).expect("a feature file");
    let file = FeatureFile::open(path.as_ref())?;
    let blocks = file.block_count()?;
    let mut regions: Vec<(String, Area)> = (0..blocks)
        .into_par_iter()
        .flat_map_iter(|i| file.block(i).expect("a readable block"))
        .filter(|f| f.class == Class::REGION_BORDER)
        .filter_map(|f| {
            let Geometry::Polygons(p) = &f.geometry else {
                return None;
            };
            let rings = p.iter().flat_map(|p| {
                std::iter::once(p.outer.as_slice()).chain(p.holes.iter().map(Vec::as_slice))
            });
            Some((f.attrs.name("ru")?.to_owned(), Area::new(rings)?))
        })
        .collect();
    regions.sort_by(|a, b| a.0.cmp(&b.0));
    let none = regions.len();
    let zero = || {
        (
            vec![Row::default(); none + 1],
            [Names::default(); NAMED.len()],
        )
    };
    let (rows, names) = (0..blocks)
        .into_par_iter()
        .map(|i| {
            let (mut rows, mut names) = zero();
            for f in file.block(i).expect("a readable block") {
                let list = columns(&f);
                let group = NAMED.iter().position(|(_, c)| c.contains(&f.class));
                if list.is_empty() && group.is_none() {
                    continue;
                }
                let Some(at) = position(&f) else { continue };
                let home = regions.iter().position(|r| r.1.contains(at));
                for (c, v) in list {
                    rows[home.unwrap_or(none)][c] += v;
                }
                if let Some(g) = group.filter(|_| home.is_some()) {
                    let has = |k: &str| f.attrs.get(k).is_some();
                    let id = has("wikidata");
                    let flags = [
                        true,
                        has("name"),
                        has("name:kk"),
                        has("name:ru"),
                        has("name:en"),
                        id,
                        id && !has("name:kk"),
                        id && !has("name:ru"),
                    ];
                    for (n, on) in names[g].iter_mut().zip(flags) {
                        *n += u64::from(on);
                    }
                }
            }
            (rows, names)
        })
        .reduce(zero, |mut a, b| {
            for (a, b) in a.0.iter_mut().flatten().zip(b.0.iter().flatten()) {
                *a += b;
            }
            for (a, b) in a.1.iter_mut().flatten().zip(b.1.iter().flatten()) {
                *a += b;
            }
            a
        });
    println!("| Область | {} |", COLUMNS.join(" | "));
    println!("|---|{}", "---|".repeat(COLUMNS.len()));
    let mut total = Row::default();
    let line = |name: &str, row: &Row| {
        let cells: Vec<String> = row.iter().map(|v| format!("{v:.0}")).collect();
        println!("| {name} | {} |", cells.join(" | "));
    };
    let labels: BTreeMap<usize, &str> = regions.iter().map(|r| r.0.as_str()).enumerate().collect();
    for (i, row) in rows.iter().enumerate() {
        line(labels.get(&i).unwrap_or(&"вне областей"), row);
        total.iter_mut().zip(row).for_each(|(t, v)| *t += v);
    }
    line("всего", &total);
    println!("\n| Объекты | Всего | name | kk | ru | en | wikidata | из них без kk | без ru |");
    println!("|---|{}", "---|".repeat(8));
    for ((name, _), n) in NAMED.iter().zip(names) {
        let cells: Vec<String> = n.iter().map(u64::to_string).collect();
        println!("| {name} | {} |", cells.join(" | "));
    }
    Ok(())
}
