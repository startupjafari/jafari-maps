//! Indicators of countries as the World Bank gives them for download: a ZIP
//! with the table of one indicator, `API_….csv`, a row for a country and a
//! column for a year, and `Metadata_Country_….csv` beside it, which says what
//! is a country and what is a group of them.

use super::{Values, tidy, wrong};
use crate::definition::{Definition, Names, Table};
use crate::formats::{FormatError, Read, Record, zip};
use crate::model::{Object, Shape};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::LazyLock;

#[derive(Debug)]
pub struct Country {
    /// ISO 3166-1 alpha-3 as the Bank writes it; [`WORLD`] is the first one.
    pub code: &'static str,
    /// Inside of it; more than one where the map keeps its parts apart.
    pub at: Vec<[f64; 2]>,
    pub names: Names,
}

pub const WORLD: &str = "WLD";
/// Unpacked; the largest has 0.3 MB.
const MAX_FILE: u64 = 8 << 20;
/// A table of fewer countries is not of the world.
const FEWEST: usize = 50;

/// The world, then the countries by their codes.
pub static ALL: LazyLock<Vec<Country>> =
    LazyLock::new(|| parse(include_str!("countries.tsv")).expect("checked by a test"));

fn parse(tsv: &'static str) -> Option<Vec<Country>> {
    let lines = tsv.lines().filter(|l| !l.starts_with('#'));
    let point = |p: &str| {
        let (lon, lat) = p.split_once(',')?;
        Some([lon.parse().ok()?, lat.parse().ok()?])
    };
    lines
        .map(|l| {
            let &[code, at, kk, ru, en] = l.split('\t').collect::<Vec<_>>().as_slice() else {
                return None;
            };
            Some(Country {
                code,
                at: at.split(';').map(point).collect::<Option<_>>()?,
                names: [("kk", kk), ("ru", ru), ("en", en)]
                    .map(|(l, n)| (l.into(), n.into()))
                    .into(),
            })
        })
        .collect()
}

fn by_code(code: &str) -> Option<usize> {
    static CODES: LazyLock<HashMap<&str, usize>> =
        LazyLock::new(|| ALL.iter().enumerate().map(|(i, c)| (c.code, i)).collect());
    CODES.get(code).copied()
}

fn rows(file: &[u8]) -> Result<Vec<csv::StringRecord>, FormatError> {
    let mut r = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .from_reader(file.strip_prefix(b"\xef\xbb\xbf").unwrap_or(file));
    let bad = |e: csv::Error| FormatError::Syntax {
        format: "CSV",
        at: e.position().map_or(0, csv::Position::line),
    };
    r.records().map(|r| r.map_err(bad)).collect()
}

/// Codes of countries; a group of them has no region of its own.
fn economies(rows: &[csv::StringRecord]) -> HashSet<&str> {
    let (code, region) = (0, 1);
    rows.iter()
        .skip(1)
        .filter(|r| r.get(region).is_some_and(|v| !v.trim().is_empty()))
        .filter_map(|r| r.get(code))
        .collect()
}

pub(super) fn read(
    d: &Definition,
    t: &Table,
    scale: f64,
    file: &[u8],
) -> Result<Read, FormatError> {
    let members = zip::members(file)?;
    let member = |start: &str| {
        let m = members.iter().find(|m| m.name.starts_with(start));
        m.ok_or_else(|| wrong(t, format!("no {start}*.csv")))?
            .whole(MAX_FILE)
    };
    let table = rows(&member("API_")?)?;
    let about = rows(&member("Metadata_Country_")?)?;
    let economies = economies(&about);

    let is = |r: &csv::StringRecord, n: usize, s: &str| r.get(n).is_some_and(|v| v.trim() == s);
    let head = table
        .iter()
        .position(|r| is(r, 1, "Country Code") && is(r, 3, "Indicator Code"))
        .ok_or_else(|| wrong(t, "no head of the table"))?;
    let years: Vec<(usize, u16)> = table[head]
        .iter()
        .enumerate()
        .skip(4)
        .filter_map(|(i, y)| Some((i, y.trim().parse().ok()?)))
        .filter(|(_, y)| (t.from..2100).contains(y))
        .collect();
    if years.is_empty() {
        return Err(wrong(t, "no years"));
    }

    let (mut values, mut unknown, mut bad, mut cells) = (Values::new(), 0u64, 0u64, 0u64);
    for r in &table[head + 1..] {
        let code = r.get(1).unwrap_or_default().trim();
        // The address says the indicator, so another one is no slip of the pen.
        if !is(r, 3, &t.sheet) {
            return Err(wrong(t, "another indicator"));
        }
        let Some(i) = by_code(code) else {
            unknown += u64::from(economies.contains(code));
            continue;
        };
        for (column, year) in &years {
            let cell = r.get(*column).unwrap_or_default().trim();
            // An empty cell is a value the Bank does not have.
            if cell.is_empty() {
                continue;
            }
            cells += 1;
            match cell.parse::<f64>() {
                Ok(v) if v.is_finite() && v.abs() < 1e18 => {
                    values.insert((i, *year), tidy(v * scale));
                }
                _ => bad += 1,
            }
        }
    }
    check(t, &values, bad, cells)?;

    let mut dropped = BTreeMap::new();
    for (why, n) in [("bad_value", bad), ("unknown_territory", unknown)] {
        if n > 0 {
            dropped.insert(why.to_owned(), n);
        }
    }
    let key = super::key(d);
    let records = values.iter().map(|((i, y), v)| Record {
        object: object(key, *i, *y, &t.id, *v),
        address: None,
        latest: None,
    });
    Ok(Read {
        read: values.len() as u64 + bad + unknown,
        records: records.collect(),
        dropped,
    })
}

fn check(t: &Table, values: &Values, bad: u64, cells: u64) -> Result<(), FormatError> {
    if bad * 20 > cells {
        return Err(wrong(t, "too many cells are not numbers"));
    }
    let countries: HashSet<usize> = values.keys().map(|k| k.0).filter(|i| *i > 0).collect();
    if countries.len() < FEWEST {
        return Err(wrong(t, format!("only {} countries", countries.len())));
    }
    let mut years: BTreeMap<u16, Vec<f64>> = BTreeMap::new();
    for ((i, y), v) in values {
        if *i > 0 {
            years.entry(*y).or_default().push(*v);
        }
    }
    for (y, v) in years {
        let Some(&all) = values.get(&(0, y)) else {
            continue;
        };
        let (min, max) = v
            .iter()
            .fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
        // The world has an estimate for the countries without a value.
        let fits = match t.total {
            true => v.iter().sum::<f64>() <= all * 1.02,
            false => v.len() < FEWEST || (min..=max).contains(&all),
        };
        if !fits {
            return Err(wrong(
                t,
                format!("{y}: the countries do not agree with the world"),
            ));
        }
    }
    Ok(())
}

fn object(key: &str, country: usize, year: u16, prop: &str, v: f64) -> Object {
    let c = &ALL[country];
    Object {
        id: format!("{}-{year}", c.code),
        geometry: Shape::Point(c.at[0]),
        names: c.names.clone(),
        category: Some(if country == 0 { "world" } else { "country" }.into()),
        observed: None,
        until: None,
        props: [
            (key.to_owned(), c.code.into()),
            ("year".to_owned(), year.into()),
            (prop.to_owned(), v.into()),
        ]
        .into(),
    }
}
