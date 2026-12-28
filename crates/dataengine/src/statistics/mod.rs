//! Tables of official statistics: a value of a territory in a year. The tables
//! are made for people, so everything that can be checked is checked, and in
//! doubt there is no new version instead of a wrong number.

pub mod countries;
pub mod regions;
pub mod xlsx;

use crate::definition::{Definition, Layout, Table, Territories};
use crate::formats::{FormatError, Read, Record};
use crate::model::{Object, Shape};
use regions::{ALL, Code, Level};
use std::collections::BTreeMap;
use xlsx::Row;

fn wrong(t: &Table, what: impl std::fmt::Display) -> FormatError {
    FormatError::Mapping(format!("table {}: {what}", t.id))
}

/// `2021`, `2021 год`, `2021 год 3)`, `20182)` with a mark of a footnote; not
/// a part of a year.
fn year(cell: &str) -> Option<u16> {
    let s = cell.trim();
    let y: u16 = s.get(..4)?.parse().ok()?;
    let mut rest = s[4..].trim_start();
    for word in ["года", "год", "г."] {
        if let Some(r) = rest.strip_prefix(word) {
            rest = r.trim_start();
            break;
        }
    }
    let mark = rest.trim_end_matches(['*', ')']);
    let note = rest.is_empty()
        || mark.is_empty()
        || rest.ends_with(')') && mark.len() <= 2 && mark.bytes().all(|b| b.is_ascii_digit());
    ((1900..2100).contains(&y) && s.as_bytes()[0].is_ascii_digit() && note).then_some(y)
}

/// `2025/2026`: the year a school year begins in.
fn school_year(cell: &str) -> Option<u16> {
    let (a, b) = cell.trim().split_once('/')?;
    let a = year(a)?;
    (year(b)? == a + 1).then_some(a)
}

#[derive(Debug, PartialEq)]
enum Value {
    Number(f64),
    /// `-` none, `х` a secret, `...` not known: the Bureau does not give a
    /// number, and neither do we.
    Nothing,
    Bad,
}

fn value(cell: &str) -> Value {
    let s: String = cell.chars().filter(|c| !c.is_whitespace()).collect();
    if ["", "-", "–", "—", "…", "...", "х", "x", "Х", "X"].contains(&s.as_str()) {
        return Value::Nothing;
    }
    let plain = s
        .bytes()
        .all(|b| b.is_ascii_digit() || b".,eE+-".contains(&b));
    match s.replace(',', ".").parse::<f64>() {
        Ok(v) if plain && v.is_finite() && (0.0..1e15).contains(&v) => Value::Number(v),
        _ => Value::Bad,
    }
}

/// Without the noise of binary fractions the files have: 4.0999999999999996.
fn tidy(v: f64) -> f64 {
    format!("{v:.9e}").parse().unwrap_or(v)
}

fn same(a: &str, b: &str) -> bool {
    let words = |s: &str| {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    words(a) == words(b)
}

/// The year of every column with values. `under` is the text over or right
/// under the year: tables have men and women beside all people.
fn years(t: &Table, rows: &[Row], at: usize) -> Vec<(u32, u16)> {
    let under = |c: u32| {
        let Some(want) = &t.under else { return true };
        let above = rows[at.saturating_sub(3)..at].iter().rev();
        above.filter_map(|r| r.over(c)).any(|s| same(s, want))
            || rows
                .get(at + 1)
                .and_then(|r| r.get(c))
                .is_some_and(|s| same(s, want))
    };
    let mut out: Vec<(u32, u16)> = Vec::new();
    for (c, text) in &rows[at].cells {
        if let Some(y) = year(text)
            && !out.iter().any(|o| o.1 == y)
            && under(*c)
        {
            out.push((*c, y));
        }
    }
    out
}

fn is_header(row: &Row) -> bool {
    row.cells.iter().filter(|c| year(&c.1).is_some()).count() >= 2
}

/// What a row is about.
#[derive(Clone, Copy, Debug, PartialEq)]
enum About {
    Territory(usize),
    /// The code and the name of a region say different things.
    Contradiction,
    /// A district that is no more or has another name now.
    Unknown,
    Nothing,
}

/// The territory of a row. `first` is the first column with values: 39 may be
/// a code as well as a number. `near` is the region above.
///
/// Codes of districts are used again: 194400000 was Eskeldi and is Kegen, and
/// one table has rows of both. So the name decides, and the code says only in
/// which region to look for it.
fn territory(row: &Row, first: u32, near: Option<usize>) -> About {
    let left = || row.cells.iter().take_while(|c| c.0 < first).map(|c| &*c.1);
    let code = left()
        .map(regions::code)
        .find(|c| *c != Code::None)
        .unwrap_or(Code::None);
    let place = match code {
        Code::Known(i) | Code::Inside(i) => Some(i),
        Code::Unknown => return About::Unknown,
        Code::None => near,
    };
    let mut names = left().filter_map(|text| regions::named(text, place));
    match code {
        // The region is named beside its districts too.
        Code::Inside(_) => names
            .find(|n| ALL[*n].level == Level::District)
            .map_or(About::Unknown, About::Territory),
        Code::Known(i) if names.any(|n| n == i) => About::Territory(i),
        Code::Known(_) => About::Contradiction,
        _ => names.next().map_or(About::Nothing, About::Territory),
    }
}

type Values = BTreeMap<(usize, u16), f64>;

struct Reading<'a> {
    t: &'a Table,
    scale: f64,
    values: Values,
    cells: u64,
    bad: u64,
    /// By what they are about.
    rows: u64,
    contradictions: u64,
    unknown: u64,
}

impl Reading<'_> {
    fn put(&mut self, region: usize, year: u16, cell: Option<&str>) {
        if year < self.t.from {
            return;
        }
        self.cells += 1;
        match value(cell.unwrap_or_default()) {
            Value::Number(v) => {
                let v = tidy(v * self.scale);
                self.values.entry((region, year)).or_insert(v);
            }
            Value::Nothing => {}
            Value::Bad => self.bad += 1,
        }
    }

    /// Territories go down, years go right.
    fn years(&mut self, rows: &[Row]) -> Result<(), FormatError> {
        let at = rows.iter().position(is_header);
        let at = at.ok_or_else(|| wrong(self.t, "no row with years"))?;
        let columns = years(self.t, rows, at);
        let first = columns.first().map(|c| c.0);
        let first = first.ok_or_else(|| wrong(self.t, "no years under the right text"))?;
        let (mut near, mut seen) = (None, vec![0; ALL.len()]);
        for row in &rows[at + 1..] {
            let i = match territory(row, first, near) {
                About::Territory(i) => i,
                About::Contradiction => {
                    // A slip of the pen: no value for this row.
                    self.contradictions += 1;
                    continue;
                }
                About::Nothing if is_header(row) => break,
                About::Unknown => {
                    self.unknown += 1;
                    continue;
                }
                About::Nothing => continue,
            };
            self.rows += 1;
            if ALL[i].level != Level::District {
                near = Some(i);
            }
            // The second country begins another table. Else of two rows with
            // one name the one that goes on counts: the city of Shymkent had
            // a row before it was a region.
            if i == 0 && seen[0] > 0 {
                break;
            }
            let has = |c: u32| matches!(row.get(c).map(value), Some(Value::Number(_)));
            let last = columns.iter().filter(|c| has(c.0)).map(|c| c.1).max();
            let last = last.unwrap_or(0);
            if last <= seen[i] {
                continue;
            }
            if std::mem::replace(&mut seen[i], last) > 0 {
                self.values.retain(|k, _| k.0 != i);
            }
            for (c, y) in &columns {
                self.put(i, *y, row.get(*c));
            }
        }
        Ok(())
    }

    /// Territories go right, each with its years; one row is taken.
    fn across(&mut self, rows: &[Row]) -> Result<(), FormatError> {
        let at = rows.iter().position(is_header);
        let at = at.filter(|a| *a > 0);
        let at = at.ok_or_else(|| wrong(self.t, "no row with years"))?;
        let want = self.t.row.as_deref().unwrap_or_default();
        let row = rows[at + 1..]
            .iter()
            .find(|r| r.cells.first().is_some_and(|c| same(&c.1, want)));
        let row = row.ok_or_else(|| wrong(self.t, format!("no row {want:?}")))?;
        for (c, text) in &rows[at].cells {
            let over = rows[at - 1].over(*c);
            if let (Some(y), Some(over)) = (year(text), over) {
                let i = regions::named(over, None)
                    .ok_or_else(|| wrong(self.t, format!("not a region: {over:.50}")))?;
                if self.values.contains_key(&(i, y)) {
                    return Err(wrong(self.t, format!("{over:.50} is there twice")));
                }
                self.put(i, y, row.get(*c));
            }
        }
        Ok(())
    }

    /// A territory and a year in every row.
    fn list(&mut self, rows: &[Row]) -> Result<(), FormatError> {
        let want = self.t.under.as_deref().unwrap_or_default();
        let head = rows.iter().enumerate().find_map(|(i, r)| {
            let c = r.cells.iter().find(|c| c.0 > 0 && same(&c.1, want))?;
            Some((i, c.0))
        });
        let (at, column) = head.ok_or_else(|| wrong(self.t, format!("no column {want:?}")))?;
        let mut near = None;
        for row in &rows[at + 1..] {
            let y = row.cells.iter().take_while(|c| c.0 < column);
            let Some(y) = y.clone().find_map(|c| school_year(&c.1)) else {
                continue;
            };
            let i = match territory(row, column, near) {
                About::Territory(i) => i,
                About::Contradiction => {
                    // A slip of the pen: no value for this row.
                    self.contradictions += 1;
                    continue;
                }
                About::Unknown => {
                    self.unknown += 1;
                    continue;
                }
                About::Nothing => continue,
            };
            self.rows += 1;
            if ALL[i].level != Level::District {
                near = Some(i);
            }
            self.put(i, y, row.get(column));
        }
        Ok(())
    }

    /// A value from before a territory was divided is of other borders than
    /// those on the map.
    fn present_borders(&mut self) -> u64 {
        let had = self.values.len();
        let there: Vec<(usize, u16)> = self.values.keys().copied().collect();
        self.values.retain(|(i, y), _| {
            ALL[*i].with.iter().all(|(w, since)| {
                since.is_some_and(|s| *y >= s) || there.binary_search(&(*w, *y)).is_ok()
            })
        });
        (had - self.values.len()) as u64
    }

    /// Whether it can be true.
    fn check(&self) -> Result<(), FormatError> {
        let Some(last) = self.values.keys().map(|k| k.1).max() else {
            return Err(wrong(self.t, "no values"));
        };
        if self.bad * 20 > self.cells {
            return Err(wrong(self.t, "too many cells are not numbers"));
        }
        // More of them mean that a column has moved: nothing can be believed.
        if self.contradictions > 3 + self.rows / 100 {
            return Err(wrong(self.t, "codes and names do not fit together"));
        }
        let mut years: Vec<u16> = self.values.keys().map(|k| k.1).collect();
        years.sort_unstable();
        years.dedup();
        for y in years {
            let regions = ALL.iter().enumerate();
            let regions = regions.filter(|(_, r)| matches!(r.level, Level::Region | Level::City));
            let v: Vec<f64> = regions
                .filter_map(|(i, _)| self.values.get(&(i, y)).copied())
                .collect();
            // Of twenty; one may be a secret.
            if y == last && v.len() < 18 {
                return Err(wrong(self.t, format!("{y}: only {} regions", v.len())));
            }
            let Some(&all) = self.values.get(&(0, y)) else {
                continue;
            };
            if v.len() < 20 {
                continue;
            }
            let sum: f64 = v.iter().sum();
            let (min, max) = v
                .iter()
                .fold((f64::MAX, 0f64), |(a, b), v| (a.min(*v), b.max(*v)));
            let fits = match self.t.total {
                true => (sum - all).abs() <= all * 0.02,
                false => (min..=max).contains(&all),
            };
            if !fits {
                return Err(wrong(
                    self.t,
                    format!("{y}: the regions do not agree with the country"),
                ));
            }
        }
        Ok(())
    }
}

fn read_table(t: &Table, scale: f64, rows: &[Row]) -> Result<Read, FormatError> {
    let mut r = Reading {
        t,
        scale,
        values: Values::new(),
        cells: 0,
        bad: 0,
        rows: 0,
        contradictions: 0,
        unknown: 0,
    };
    match t.layout {
        Layout::Years => r.years(rows)?,
        Layout::Across => r.across(rows)?,
        Layout::List => r.list(rows)?,
    }
    let old = r.present_borders();
    r.check()?;
    let mut dropped = BTreeMap::new();
    for (why, n) in [
        ("old_borders", old),
        ("bad_value", r.bad),
        ("contradiction", r.contradictions),
        ("unknown_territory", r.unknown),
    ] {
        if n > 0 {
            dropped.insert(why.to_owned(), n);
        }
    }
    let records = r.values.iter().map(|((i, y), v)| Record {
        object: object(*i, *y, &t.id, *v),
        address: None,
        latest: None,
    });
    Ok(Read {
        read: r.values.len() as u64 + old + r.bad + r.contradictions + r.unknown,
        records: records.collect(),
        dropped,
    })
}

fn object(region: usize, year: u16, prop: &str, v: f64) -> Object {
    let r = &ALL[region];
    Object {
        id: format!("{}-{year}", r.code),
        geometry: Shape::Point(r.at),
        names: r.names.clone(),
        category: Some(r.level.id().into()),
        observed: None,
        until: None,
        props: [
            ("kato".to_owned(), r.code.into()),
            ("year".to_owned(), year.into()),
            (prop.to_owned(), v.into()),
        ]
        .into(),
    }
}

/// The prop with the code of the territory of an object.
pub fn key(d: &Definition) -> &'static str {
    match d.statistics.as_ref().map(|s| s.territories) {
        Some(Territories::Countries | Territories::Regions) => "iso",
        _ => "kato",
    }
}

/// Reads the table of the request with this number: one record for a value.
pub fn read(d: &Definition, n: usize, file: &[u8]) -> Result<Read, FormatError> {
    let table = d.statistics.as_ref().and_then(|s| s.tables.get(n));
    let t = table.ok_or_else(|| FormatError::Mapping("no such table".into()))?;
    let prop = d.mapping.props.iter().find(|p| p.id == t.id);
    let scale = prop.and_then(|p| p.scale).unwrap_or(1.0);
    let done = match d.statistics.as_ref().map(|s| s.territories) {
        Some(Territories::Countries) => countries::read(d, t, scale, file),
        _ => xlsx::sheet(file, &t.sheet).and_then(|rows| read_table(t, scale, &rows)),
    };
    done.inspect_err(|e| tracing::warn!(source = d.id, table = t.id, "{e}"))
}

/// Joins the values: one object for a territory in a year.
pub fn join(records: Vec<Record>) -> Vec<Record> {
    let mut out: BTreeMap<String, Record> = BTreeMap::new();
    for r in records {
        match out.get_mut(&r.object.id) {
            Some(o) => o.object.props.extend(r.object.props),
            None => {
                out.insert(r.object.id.clone(), r);
            }
        }
    }
    out.into_values().collect()
}

#[cfg(test)]
mod tests;
