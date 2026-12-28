//! Regions of all countries with their numbers: borders and areas out of the
//! installed maps, people out of the layer of cells, the rest out of open
//! tables. `regions.tsv` says which regions these are and what they are called
//! in the tables; it is made by `tools/regions/units.py`.

use anyhow::{Context, Result, ensure};
use clitext::{say, tr};
use dataengine::definition::Format;
use geocore::{Coord, Polygon};
use maps_server::regions::{Region, make};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// Source in the Data Engine that shows them.
const SOURCE: &str = "region-statistics";
/// Of the people of the cells.
const CELLS_YEAR: i64 = 2026;
const FIRST_YEAR: i64 = 2005;

#[derive(clap::Args)]
pub struct Regions {
    /// File to write, GeoJSON.
    pub to: PathBuf,
    /// Directory with the tables: `gdp.csv`, `life.csv`, `une.csv` and
    /// `care.csv` of the OECD, `dose.csv`.
    #[arg(long, value_name = "DIR")]
    pub tables: PathBuf,
    /// The files of a server that is stopped now: the indexes of its maps and
    /// its layer of the population by cells.
    #[arg(long, value_name = "DIR")]
    pub state_dir: PathBuf,
    /// Borders of regions that lie in several maps, made by the example
    /// `whole_borders` of `geobuild`.
    #[arg(long, value_name = "FILE")]
    pub borders: Option<PathBuf>,
    /// The file is there already: only put it into the server.
    #[arg(long)]
    pub install: bool,
    /// Only these countries, two letters each.
    #[arg(long, value_delimiter = ',')]
    pub only: Vec<String>,
}

struct Unit<'a> {
    code: &'a str,
    /// `None`: the country itself.
    relation: Option<u64>,
    names: [(&'static str, &'a str); 3],
    /// In the tables of the OECD, for a country too.
    oecd: &'a str,
    dose: &'a str,
}

/// By countries: the country first.
fn units(tsv: &str) -> Result<BTreeMap<&str, Vec<Unit<'_>>>> {
    let mut out: BTreeMap<&str, Vec<Unit>> = BTreeMap::new();
    for l in tsv.lines().filter(|l| !l.starts_with('#')) {
        let &[country, code, osm, kk, ru, en, oecd, dose] =
            l.split('\t').collect::<Vec<_>>().as_slice()
        else {
            anyhow::bail!("regions.tsv: {l}");
        };
        let relation = (!osm.is_empty()).then(|| osm.parse()).transpose()?;
        out.entry(country).or_default().push(Unit {
            code: if relation.is_some() { code } else { country },
            relation,
            names: [("kk", kk), ("ru", ru), ("en", en)],
            oecd: if relation.is_some() { oecd } else { code },
            dose,
        });
    }
    for (country, u) in &out {
        ensure!(
            u[0].relation.is_none() && u.len() > 2,
            "regions.tsv: {country}"
        );
    }
    Ok(out)
}

/// Values by indicator, code of the table and year.
type Table = BTreeMap<&'static str, HashMap<String, BTreeMap<i64, f64>>>;

/// A row counts if these columns have these values.
type Only = &'static [(&'static str, &'static str)];
const OECD: [(&str, &str, Only); 5] = [
    (
        "gdp.csv",
        "gdp_per_person",
        &[
            ("MEASURE", "GDP"),
            ("ACTIVITY", "_T"),
            ("PRICES", "V"),
            ("UNIT_MEASURE", "USD_PPP_PS"),
        ],
    ),
    (
        "life.csv",
        "life_expectancy",
        &[
            ("MEASURE", "LFEXP"),
            ("AGE", "Y0"),
            ("SEX", "_T"),
            ("UNIT_MEASURE", "Y"),
        ],
    ),
    (
        "une.csv",
        "unemployment",
        &[
            ("MEASURE", "UNE_RATE"),
            ("AGE", "Y_GT15"),
            ("SEX", "_T"),
            ("UNIT_MEASURE", "PT_LF_SUB"),
        ],
    ),
    (
        "care.csv",
        "doctors",
        &[
            ("MEASURE", "DOC"),
            ("AGE", "_T"),
            ("SEX", "_T"),
            ("UNIT_MEASURE", "10P3HB"),
        ],
    ),
    (
        "care.csv",
        "beds",
        &[("MEASURE", "HB"), ("UNIT_MEASURE", "10P3HB")],
    ),
];

fn csv(
    file: &Path,
    only: &[(&str, &str)],
    columns: [&str; 3],
    digits: usize,
) -> Result<HashMap<String, BTreeMap<i64, f64>>> {
    let bytes = std::fs::read(file).with_context(|| file.display().to_string())?;
    let mut r = csv::ReaderBuilder::new()
        .from_reader(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes));
    let head = r.headers()?.clone();
    let at = |name: &str| {
        let i = head.iter().position(|h| h == name);
        i.with_context(|| format!("{}: {name}", file.display()))
    };
    let only: Vec<(usize, &str)> = only
        .iter()
        .map(|o| Ok((at(o.0)?, o.1)))
        .collect::<Result<_>>()?;
    let [code, year, value] = [at(columns[0])?, at(columns[1])?, at(columns[2])?];
    let mut out: HashMap<String, BTreeMap<i64, f64>> = HashMap::new();
    for row in r.records() {
        let row = row?;
        if !only.iter().all(|(i, v)| row.get(*i) == Some(v)) {
            continue;
        }
        let v = row.get(value).unwrap_or_default().trim();
        if v.is_empty() || v == "NaN" {
            continue;
        }
        let v: f64 = v
            .parse()
            .with_context(|| format!("{}: {v}", file.display()))?;
        let year: i64 = row.get(year).unwrap_or_default().parse()?;
        if year < FIRST_YEAR || !v.is_finite() || v < 0.0 {
            continue;
        }
        let ten = 10f64.powi(digits as i32);
        let own = out
            .entry(row.get(code).unwrap_or_default().to_owned())
            .or_default();
        let old = own.insert(year, (v * ten).round() / ten);
        ensure!(
            old.is_none_or(|o| (o - v).abs() < 1.0 / ten),
            "{}: two values of a year: {row:?}",
            file.display()
        );
    }
    ensure!(out.len() > 100, "{}: too few regions", file.display());
    Ok(out)
}

fn tables(dir: &Path) -> Result<Table> {
    let mut out = Table::new();
    for (file, id, only) in OECD {
        let digits = if id == "gdp_per_person" { 0 } else { 2 };
        out.insert(
            id,
            csv(
                &dir.join(file),
                only,
                ["REF_AREA", "TIME_PERIOD", "OBS_VALUE"],
                digits,
            )?,
        );
    }
    let dose = csv(
        &dir.join("dose.csv"),
        &[],
        ["GID_1", "year", "grp_pc_usd"],
        0,
    )?;
    out.insert("gdp_usd", dose);
    Ok(out)
}

/// 11 m: the lines have no more after they were simplified.
fn short(v: f64) -> f64 {
    (v * 1e4).round() / 1e4
}

fn digits(v: f64) -> f64 {
    format!("{v:.3e}").parse().unwrap_or(v)
}

fn outline(r: &Region) -> Value {
    let ring = |r: &Vec<geocore::Coord>| -> Vec<Value> {
        let all = r.iter().chain(r.first());
        all.map(|c| json!([short(c.lon_deg()), short(c.lat_deg())]))
            .collect()
    };
    let polygon = |p: &geocore::Polygon| -> Vec<Vec<Value>> {
        std::iter::once(&p.outer)
            .chain(&p.holes)
            .map(ring)
            .collect()
    };
    json!({ "type": "MultiPolygon", "coordinates": r.shape.iter().map(polygon).collect::<Vec<_>>() })
}

/// The objects of a country: every region with its border, the country itself,
/// and one more for each of their years.
fn objects(country: &str, units: &[Unit<'_>], found: &[Region], t: &Table) -> Vec<Value> {
    let mut out = Vec::new();
    let mut add = |of: &Unit, id: String, geometry: Value, mut props: Map<String, Value>| {
        props.insert("id".into(), json!(id));
        // Countries are a category of their own: a list of them asks for it.
        let category = if of.relation.is_some() {
            country
        } else {
            "country"
        };
        props.insert("country".into(), json!(category));
        out.push(json!({ "type": "Feature", "geometry": geometry, "properties": props }));
    };
    let by_id: HashMap<u64, &Region> = found.iter().map(|r| (r.id, r)).collect();
    let paid = units
        .iter()
        .any(|u| u.relation.is_some() && t["gdp_per_person"].contains_key(u.oecd));
    // The people of a country of which a region is missing would be too few.
    let all = found.len() == units.len() - 1;
    let whole = Region {
        id: 0,
        // The point of the largest one: it is not drawn.
        at: found
            .iter()
            .max_by(|a, b| a.land.total_cmp(&b.land))
            .map_or(geocore::Coord::new(0, 0), |r| r.at),
        land: found.iter().map(|r| r.land).sum(),
        people: found
            .iter()
            .map(|r| r.people)
            .sum::<Option<f64>>()
            .filter(|_| all),
        shape: Vec::new(),
    };
    for u in units {
        let r = match u.relation {
            None => &whole,
            Some(id) => match by_id.get(&id) {
                Some(r) => r,
                None => continue,
            },
        };
        let point = json!({ "type": "Point", "coordinates": [short(r.at.lon_deg()), short(r.at.lat_deg())] });
        let mut own = Map::new();
        own.insert("iso".into(), json!(u.code));
        own.insert("area".into(), json!(digits(r.land)));
        own.insert("lon".into(), json!(short(r.at.lon_deg())));
        own.insert("lat".into(), json!(short(r.at.lat_deg())));
        for (l, n) in u.names {
            if !n.is_empty() {
                own.insert(format!("name_{l}"), json!(n));
            }
        }
        if u.relation.is_some() {
            own.insert("object".into(), json!(format!("r{}", r.id)));
        }
        add(
            u,
            u.code.to_owned(),
            if u.relation.is_some() {
                outline(r)
            } else {
                point.clone()
            },
            own,
        );
        let mut years: BTreeMap<i64, Map<String, Value>> = BTreeMap::new();
        if let Some(people) = r.people {
            let now = years.entry(CELLS_YEAR).or_default();
            now.insert("population".into(), json!(people.round()));
            if r.land > 0.0 {
                now.insert("density".into(), json!(digits(people / r.land)));
            }
        }
        for (id, all) in t {
            // One of the two, not both: they are counted differently.
            let code = match *id {
                "gdp_usd" if paid => continue,
                "gdp_usd" => u.dose,
                _ => u.oecd,
            };
            for (year, v) in all
                .get(code)
                .filter(|_| !code.is_empty())
                .into_iter()
                .flatten()
            {
                years
                    .entry(*year)
                    .or_default()
                    .insert((*id).to_owned(), json!(v));
            }
        }
        for (year, mut props) in years {
            props.insert("iso".into(), json!(u.code));
            props.insert("year".into(), json!(year));
            add(u, format!("{}-{year}", u.code), point.clone(), props);
        }
    }
    out
}

pub fn run(data: &Path, o: &Regions) -> Result<()> {
    if !o.install {
        write(data, o)?;
        return Ok(());
    }
    let engine = crate::package::State::at(&o.state_dir).engine()?;
    let run = engine.import_file(SOURCE, Format::Geojson, &o.to)?;
    let why = run.error.unwrap_or_default();
    ensure!(
        run.version.is_some() && why.is_empty(),
        tr!(kk: "қабат орнатылмады: {why}", ru: "слой не установлен: {why}", en: "the layer was not installed: {why}")
    );
    say!(kk: "{SOURCE} қабаты орнатылды", ru: "слой {SOURCE} установлен", en: "the layer {SOURCE} is installed");
    Ok(())
}

/// Lines of `[relation, [[outer, hole, ...], ...]]` in units of 1e-7 degree.
fn borders(from: &Path) -> Result<BTreeMap<u64, Vec<Polygon>>> {
    let text = std::fs::read_to_string(from).with_context(|| from.display().to_string())?;
    let mut out = BTreeMap::new();
    for l in text.lines() {
        type Shape = Vec<Vec<Vec<[i32; 2]>>>;
        let (id, shape): (u64, Shape) = serde_json::from_str(l)?;
        let polygon = |rings: Vec<Vec<[i32; 2]>>| {
            let ring = |r: Vec<[i32; 2]>| r.iter().map(|c| Coord::new(c[0], c[1])).collect();
            let mut rings = rings.into_iter().map(ring);
            let outer = rings.next().context("a shape without a border")?;
            anyhow::Ok(Polygon {
                outer,
                holes: rings.collect(),
            })
        };
        out.insert(id, shape.into_iter().map(polygon).collect::<Result<_>>()?);
    }
    Ok(out)
}

fn write(data: &Path, o: &Regions) -> Result<()> {
    let mut units = units(include_str!("regions.tsv"))?;
    units.retain(|c, _| o.only.is_empty() || o.only.iter().any(|x| x == c));
    let tables = tables(&o.tables)?;
    let engine = crate::package::State::at(&o.state_dir).engine()?;
    let mut cells = None;
    for id in ["kontur-population-world-400m", "kontur-population-world"] {
        cells = cells.or(engine.cells(id).ok().flatten());
    }
    let want: BTreeMap<String, Vec<u64>> = units
        .iter()
        .map(|(c, u)| {
            (
                (*c).to_owned(),
                u.iter().filter_map(|u| u.relation).collect(),
            )
        })
        .collect();
    let mut features = Vec::new();
    let mut sum = 0;
    make(
        data,
        &o.state_dir,
        &want,
        o.borders
            .as_deref()
            .map_or_else(|| Ok(BTreeMap::new()), borders)?,
        cells.as_ref(),
        |map, n| say!(kk: "{map}: {n} шекара", ru: "{map}: границ {n}", en: "{map}: {n} borders so far"),
        |country, found| {
            let own = &units[country];
            let (n, of) = (found.len(), own.len() - 1);
            // A country of which half is missing would be compared with itself.
            if n < 2 || n * 10 < of * 8 {
                say!(kk: "{country}: {of} ішінен {n}, өткізілді", ru: "{country}: границы есть у {n} из {of}, пропущена", en: "{country}: borders of {n} of {of}, left out");
                return Ok(());
            }
            sum += n;
            features.extend(objects(country, own, &found, &tables));
            say!(kk: "{country}: {n}/{of}", ru: "{country}: {n}/{of}", en: "{country}: {n}/{of}");
            Ok(())
        },
    )?;
    let part = o.to.with_extension("part");
    let json = json!({ "type": "FeatureCollection", "features": features });
    std::fs::write(&part, serde_json::to_vec(&json)?)?;
    std::fs::rename(&part, &o.to)?;
    let to = o.to.display();
    say!(kk: "{to}: {sum} облыс", ru: "{to}: областей {sum}", en: "{to}: {sum} regions");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn borders_of_several_maps() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("borders.jsonl");
        std::fs::write(&f, "[7,[[[[0,0],[9,0],[9,9]],[[1,1],[2,2],[2,1]]]]]\n").unwrap();
        let all = borders(&f).unwrap();
        assert_eq!((all[&7].len(), all[&7][0].holes.len()), (1, 1));
        assert_eq!(all[&7][0].outer[1], Coord::new(9, 0));
        std::fs::write(&f, "[7,[[]]]\n").unwrap();
        assert!(borders(&f).is_err());
    }

    #[test]
    fn the_list_is_whole() {
        let all = units(include_str!("regions.tsv")).unwrap();
        assert!(all.len() > 180, "{}", all.len());
        let mut seen = std::collections::HashSet::new();
        for u in all.values().flatten() {
            assert!(seen.insert(u.code), "{}", u.code);
            assert!(u.relation.is_none_or(|r| r > 0));
            assert!(!u.names[2].1.is_empty(), "{}", u.code);
        }
        let germany = &all["DE"];
        assert_eq!((germany.len(), germany[0].oecd), (17, "DEU"));
        assert!(germany[1..].iter().all(|u| !u.oecd.is_empty()));
    }

    #[test]
    fn a_country_and_its_years() {
        let unit = |code, relation, oecd| Unit {
            code,
            relation,
            names: [("kk", ""), ("ru", "Имя"), ("en", "Name")],
            oecd,
            dose: "X.1_1",
        };
        let own = [
            unit("XX", None, "XXX"),
            unit("XX-A", Some(1), "XX1"),
            unit("XX-B", Some(2), ""),
        ];
        let region = |id, people| Region {
            id,
            at: geocore::Coord::from_degrees(10.0, 50.0),
            land: 100.0,
            people: Some(people),
            shape: Vec::new(),
        };
        let mut t = Table::new();
        for id in ["gdp_per_person", "gdp_usd"] {
            t.insert(
                id,
                [
                    ("XX1".to_owned(), [(2020, 5.0)].into()),
                    ("X.1_1".to_owned(), [(2019, 7.0)].into()),
                ]
                .into(),
            );
        }
        let all = objects("XX", &own, &[region(1, 1000.0), region(2, 3000.0)], &t);
        let ids: Vec<&str> = all
            .iter()
            .filter_map(|o| o["properties"]["id"].as_str())
            .collect();
        assert_eq!(
            ids,
            [
                "XX",
                "XX-2026",
                "XX-A",
                "XX-A-2020",
                "XX-A-2026",
                "XX-B",
                "XX-B-2026"
            ]
        );
        assert_eq!(all[1]["properties"]["population"], 4000.0);
        assert_eq!(all[1]["properties"]["density"], 20.0);
        assert_eq!(all[2]["properties"]["object"], "r1");
        assert_eq!(all[3]["properties"]["gdp_per_person"], 5.0);
    }
}
