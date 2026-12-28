//! From a record of any format to an object: paths, texts, numbers, times.

use super::geometry::{self, Geo};
use super::{FormatError, Limits, Read, Record, metar};
use crate::definition::check::seconds;
use crate::definition::{Code, Mapping};
use crate::model::{Object, Shape};
use crate::time;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

/// How a path is looked up, by the origin of the record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Json,
    /// A GeoJSON feature: a path that is not there is tried in `properties`.
    Feature,
    /// Columns; upper and lower case are the same.
    Table,
    /// Prefixes of names may be left out, a repeated element is its first one.
    Xml,
}

#[derive(Debug, PartialEq)]
enum Step {
    /// A key, or an index in a list.
    Key(String),
    /// `[key=value]`: the first item of a list with that value.
    Where(Path, String),
}

#[derive(Debug, PartialEq)]
pub struct Path {
    raw: String,
    steps: Vec<Step>,
}

impl Path {
    pub fn parse(raw: &str) -> Result<Self, FormatError> {
        let bad = || FormatError::Mapping(format!("path {raw:?}"));
        let (mut steps, mut rest) = (Vec::new(), raw.trim());
        if rest.is_empty() || rest.len() > 512 {
            return Err(bad());
        }
        while !rest.is_empty() {
            if let Some(r) = rest.strip_prefix('[') {
                let (inner, after) = r.split_once(']').ok_or_else(bad)?;
                match inner.split_once('=') {
                    Some((k, v)) => {
                        let value = v.trim().trim_matches(['"', '\'']);
                        steps.push(Step::Where(Self::parse(k)?, value.into()));
                    }
                    None if !inner.is_empty() => steps.push(Step::Key(inner.into())),
                    None => return Err(bad()),
                }
                rest = after.strip_prefix('.').unwrap_or(after);
            } else {
                let end = rest.find(['.', '[']).unwrap_or(rest.len());
                let (key, after) = rest.split_at(end);
                if key.is_empty() {
                    return Err(bad());
                }
                steps.push(Step::Key(key.into()));
                rest = after.strip_prefix('.').unwrap_or(after);
            }
        }
        Ok(Self {
            raw: raw.trim().into(),
            steps,
        })
    }

    fn last(&self) -> &str {
        match self.steps.last() {
            Some(Step::Key(k)) => local(k),
            _ => "",
        }
    }

    pub fn find<'v>(&self, record: &'v Value, kind: Kind) -> Option<&'v Value> {
        // Names of columns and flat keys may contain anything.
        if let Some(v) = record.as_object().and_then(|o| o.get(&self.raw)) {
            // Every feature has a `type`, but it is never the wanted one.
            if !(kind == Kind::Feature && self.raw == "type") {
                return Some(v);
            }
        }
        match kind {
            Kind::Table => record.as_object()?.iter().find_map(|(k, v)| {
                (k.trim().to_lowercase() == self.raw.to_lowercase()).then_some(v)
            }),
            Kind::Feature => {
                let own = (self.raw != "type").then(|| walk(record, &self.steps, kind));
                own.flatten().or_else(|| {
                    let p = record.get("properties")?;
                    p.get(&self.raw).or_else(|| walk(p, &self.steps, kind))
                })
            }
            _ => walk(record, &self.steps, kind),
        }
    }

    pub fn text(&self, record: &Value, kind: Kind) -> Option<String> {
        self.find(record, kind).and_then(text)
    }

    pub fn number(&self, record: &Value, kind: Kind) -> Option<f64> {
        self.find(record, kind).and_then(number)
    }
}

/// A name without the prefix of its namespace; `@` of an attribute stays.
pub fn local(name: &str) -> &str {
    match name.strip_prefix('@') {
        Some(a) if a.contains(':') => a.rsplit(':').next().unwrap_or(a),
        Some(_) => name,
        None => name.rsplit(':').next().unwrap_or(name),
    }
}

fn walk<'v>(v: &'v Value, steps: &[Step], kind: Kind) -> Option<&'v Value> {
    let Some((step, rest)) = steps.split_first() else {
        return Some(v);
    };
    match (step, v) {
        (Step::Key(k), Value::Object(o)) => {
            if let Some(v) = o.get(k) {
                return walk(v, rest, kind);
            }
            if kind == Kind::Xml && !k.contains(':') {
                let same = |name: &str| {
                    name.starts_with('@') == k.starts_with('@')
                        && local(name).trim_start_matches('@') == k.trim_start_matches('@')
                };
                let (_, v) = o.iter().find(|(name, _)| same(name))?;
                return walk(v, rest, kind);
            }
            // A key with a dot inside.
            let mut key = k.clone();
            for (i, s) in rest.iter().take(3).enumerate() {
                let Step::Key(s) = s else { break };
                key = format!("{key}.{s}");
                if let Some(v) = o.get(&key) {
                    return walk(v, &rest[i + 1..], kind);
                }
            }
            None
        }
        (Step::Key(k), Value::Array(list)) => match k.parse::<usize>() {
            Ok(i) => walk(list.get(i)?, rest, kind),
            Err(_) if kind == Kind::Xml => walk(list.first()?, steps, kind),
            Err(_) => None,
        },
        (Step::Where(path, value), Value::Array(list)) => {
            let item = list
                .iter()
                .find(|i| path.text(i, kind).is_some_and(|t| t == *value))?;
            walk(item, rest, kind)
        }
        // One element of XML is not a list.
        (Step::Where(path, value), one @ Value::Object(_)) if kind == Kind::Xml => {
            (path.text(one, kind).as_ref() == Some(value)).then(|| walk(one, rest, kind))?
        }
        _ => None,
    }
}

/// A single value as text; nothing for null, empty and compound ones.
pub fn text(v: &Value) -> Option<String> {
    let s = match v {
        Value::String(s) => s.trim(),
        Value::Number(n) => return Some(n.to_string()),
        Value::Bool(b) => return Some(b.to_string()),
        Value::Object(o) => o.get("#text")?.as_str()?.trim(),
        _ => return None,
    };
    (!s.is_empty()).then(|| s.to_owned())
}

pub fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64().filter(|n| n.is_finite()),
        Value::Bool(_) => None,
        _ => parse_number(&text(v)?),
    }
}

/// Also with a decimal comma and spaces between thousands.
pub fn parse_number(s: &str) -> Option<f64> {
    if let Ok(n) = s.trim().parse::<f64>() {
        return n.is_finite().then_some(n);
    }
    let mut out = String::with_capacity(s.len());
    for c in s.trim().chars() {
        match c {
            ' ' | '\u{a0}' | '\u{202f}' | '\u{2009}' => {}
            '\u{2212}' => out.push('-'),
            '0'..='9' | '.' | ',' | '+' | '-' | 'e' | 'E' => out.push(c),
            _ => return None,
        }
    }
    if out.matches(',').count() == 1 && !out.contains('.') {
        out = out.replace(',', ".");
    }
    out.parse().ok().filter(|n: &f64| n.is_finite())
}

/// 1900 to 2200, everything else is damage.
fn sane(t: i64) -> Option<i64> {
    (-2_208_988_800..7_258_118_400).contains(&t).then_some(t)
}

/// A moment in the given format; without a zone it is UTC.
pub fn parse_time(s: &str, format: Option<&str>) -> Option<i64> {
    let s = s.trim();
    let unix = |scale: f64| Some((parse_number(s)? / scale).floor() as i64);
    let t = match format {
        Some("unix") => unix(1.0),
        Some("unix_ms") => unix(1000.0),
        Some("rfc3339") => time::iso(s),
        Some("rfc2822") => time::rfc2822(s),
        Some(p) => time::pattern(s, p),
        None => time::iso(s)
            .or_else(|| time::rfc2822(s))
            .or_else(|| match parse_number(s)? {
                n if n.abs() > 1e11 => unix(1000.0),
                n if n.abs() > 1e8 => unix(1.0),
                _ => None,
            }),
    };
    t.and_then(sane)
}

/// Where a point comes from, in the order they are tried.
struct Place {
    geometry: Option<Path>,
    lat_lon: Option<Path>,
    lon: Option<Path>,
    lat: Option<Path>,
}

struct Prop {
    id: String,
    path: Path,
    /// Of every item of the list `path` leads to.
    each: Option<Path>,
    scale: Option<f64>,
    code: Option<Code>,
    /// Texts with a number become numbers.
    numeric: bool,
}

/// Turns records into objects and counts what it leaves out.
pub struct Mapper<'a> {
    mapping: &'a Mapping,
    kind: Kind,
    limits: &'a Limits,
    /// Without a mapping the usual names are tried.
    guess: bool,
    place: Place,
    id: Option<Path>,
    address: Vec<Path>,
    names: Vec<(String, Path)>,
    category: Option<Path>,
    observed: Vec<Path>,
    until: Option<Path>,
    props: Vec<Prop>,
    only: Vec<(Path, &'a [String])>,
    latest_by: Option<Path>,
    notable: Option<(Path, f64)>,
    classes: Option<Path>,
    newest: HashMap<String, usize>,
    pub out: Read,
}

const LON: [&str; 6] = ["lon", "lng", "long", "longitude", "@lon", "долгота"];
const LAT: [&str; 4] = ["lat", "latitude", "@lat", "широта"];
const GEOMETRY: [&str; 5] = ["geometry", "geom", "the_geom", "wkt", "wkb_geometry"];
const NAME: [&str; 5] = ["name", "title", "name_ru", "наименование", "название"];

impl<'a> Mapper<'a> {
    pub fn new(mapping: &'a Mapping, kind: Kind, limits: &'a Limits) -> Result<Self, FormatError> {
        let opt = |p: &Option<String>| p.as_deref().map(Path::parse).transpose();
        let all = |p: &[String]| {
            p.iter()
                .map(|p| Path::parse(p))
                .collect::<Result<Vec<_>, _>>()
        };
        let props = mapping.props.iter().map(|p| {
            let (path, each) = match p.path.split_once(".*.") {
                Some((list, item)) => (list, Some(Path::parse(item)?)),
                None => (p.path.as_str(), None),
            };
            Ok(Prop {
                id: p.id.clone(),
                path: Path::parse(path)?,
                each,
                scale: p.scale,
                code: p.code,
                numeric: p.scale.is_some() || p.unit.is_some(),
            })
        });
        let names = mapping
            .name
            .iter()
            .map(|(lang, p)| Ok((lang.clone(), Path::parse(p)?)));
        let only = mapping
            .only
            .iter()
            .map(|(p, v)| Ok((Path::parse(p)?, v.as_slice())));
        Ok(Self {
            mapping,
            kind,
            limits,
            guess: *mapping
                == Mapping {
                    records: mapping.records.clone(),
                    ..Mapping::default()
                },
            place: Place {
                geometry: opt(&mapping.geometry)?,
                lat_lon: opt(&mapping.lat_lon)?,
                lon: opt(&mapping.lon)?,
                lat: opt(&mapping.lat)?,
            },
            id: opt(&mapping.id)?,
            address: all(&mapping.address)?,
            names: names.collect::<Result<_, FormatError>>()?,
            category: opt(&mapping.category)?,
            observed: all(&mapping.observed)?,
            until: opt(&mapping.until)?,
            props: props.collect::<Result<_, FormatError>>()?,
            only: only.collect::<Result<_, FormatError>>()?,
            latest_by: opt(&mapping.latest_by)?,
            notable: match &mapping.notable {
                Some(n) => Some((Path::parse(&n.path)?, n.from)),
                None => None,
            },
            classes: match &mapping.classes {
                Some(c) => Some(Path::parse(&c.path)?),
                None => None,
            },
            newest: HashMap::new(),
            out: Read::default(),
        })
    }

    /// Columns the position needs, for formats that name them in advance.
    pub fn needed(&self) -> impl Iterator<Item = &str> {
        let p = &self.place;
        [&p.geometry, &p.lat_lon, &p.lon, &p.lat]
            .into_iter()
            .flatten()
            .map(|p| p.raw.as_str())
    }

    pub fn drop(&mut self, reason: &str) {
        *self.out.dropped.entry(reason.into()).or_default() += 1;
    }

    /// `own` is the geometry the format itself gives.
    pub fn push(&mut self, record: &Value, own: Geo) -> Result<(), FormatError> {
        self.out.read += 1;
        if self.out.read > self.limits.records {
            return Err(FormatError::TooManyRecords);
        }
        let r = match self.map(record, own) {
            Ok(r) => r,
            Err(reason) => {
                self.drop(reason);
                return Ok(());
            }
        };
        if let Some(key) = &r.latest {
            if let Some(&i) = self.newest.get(key) {
                if r.object.observed > self.out.records[i].object.observed {
                    self.out.records[i] = r;
                }
                self.drop("superseded");
                return Ok(());
            }
            self.newest.insert(key.clone(), self.out.records.len());
        }
        self.out.records.push(r);
        Ok(())
    }

    fn map(&self, r: &Value, own: Geo) -> Result<Record, &'static str> {
        let kind = self.kind;
        for (path, allowed) in &self.only {
            if !passes(path.find(r, kind), allowed) {
                return Err("filtered");
            }
        }
        if let Some((path, from)) = &self.notable
            && !self.names.iter().any(|(_, p)| p.text(r, kind).is_some())
            && path
                .find(r, kind)
                .and_then(number)
                .is_none_or(|n| n < *from)
        {
            return Err("filtered");
        }
        let address: Vec<String> = self
            .address
            .iter()
            .filter_map(|p| p.text(r, kind))
            .collect();
        let (mut geometry, address) = match self.locate(r, own)? {
            Some(g) => (g, None),
            None if !address.is_empty() => (Shape::Point([f64::NAN; 2]), Some(address.join(", "))),
            None => return Err("no_geometry"),
        };
        if let Some(area) = &self.limits.area
            && address.is_none()
            && !crate::quality::touches(&crate::quality::bounds(&geometry), area)
        {
            return Err("outside");
        }
        if let Some(m) = self.mapping.simplify {
            super::simplify::simplify(&mut geometry, m);
        }
        if geometry::vertices(&geometry) > self.limits.vertices {
            return Err("too_many_vertices");
        }
        let mut names: BTreeMap<_, _> = self
            .names
            .iter()
            .filter_map(|(lang, p)| Some((lang.clone(), p.text(r, kind)?)))
            .collect();
        if self.guess && names.is_empty() {
            // The language is not known: BCP 47 `und`.
            names.extend(
                usual(&NAME, r, kind)
                    .and_then(text)
                    .map(|n| ("und".into(), n)),
            );
        }
        let observed = self.time(r)?;
        let until = match self.until.as_ref().and_then(|p| p.text(r, kind)) {
            Some(t) => {
                let format = self.mapping.observed_format.as_deref();
                // Its format may differ when `observed` has two parts.
                let t = parse_time(&t, format).or_else(|| parse_time(&t, None));
                Some(t.ok_or("bad_time")?)
            }
            None => None,
        };
        let gone = self.mapping.gone_after.as_deref().and_then(seconds);
        let gone = observed.zip(gone).map(|(t, s)| t.saturating_add(s as i64));
        let until = until.into_iter().chain(gone).min();
        let mut props = BTreeMap::new();
        for p in &self.props {
            // -99 of a table may come as -99.0.
            let known = |v: &&Value| {
                !self.mapping.missing.iter().any(|m| {
                    let n = m.parse::<f64>().ok();
                    text(v).is_some_and(|t| t == *m) || n.is_some_and(|n| number(v) == Some(n))
                })
            };
            let found = p.path.find(r, kind).filter(known);
            let value = match (&p.each, found) {
                (Some(of), Some(Value::Array(list))) => {
                    let items = list.iter().filter_map(|i| of.find(i, kind).filter(known));
                    p.value(&items.cloned().collect())
                }
                (Some(_), _) => None,
                (None, v) => v.and_then(|v| p.value(v)),
            };
            if let Some(v) = value {
                props.insert(p.id.clone(), v);
            }
        }
        let id = self.id.as_ref().and_then(|p| p.text(r, kind));
        let id = id.unwrap_or_else(|| hash(&geometry, address.as_deref(), observed, &names));
        Ok(Record {
            latest: self.latest_by.as_ref().and_then(|p| p.text(r, kind)),
            address,
            object: Object {
                id,
                geometry,
                names,
                category: self.category(r),
                observed,
                until,
                props,
            },
        })
    }

    fn locate(&self, r: &Value, own: Geo) -> Result<Option<Shape>, &'static str> {
        let (kind, max) = (self.kind, self.limits.vertices);
        let p = &self.place;
        if let Some(path) = &p.geometry {
            return match path.find(r, kind) {
                Some(v) => geometry::from_value(v, path.last(), max),
                None => Ok(None),
            };
        }
        if let Some(path) = &p.lat_lon {
            let Some(t) = path.text(r, kind) else {
                return Ok(None);
            };
            let t = t.trim_matches(['(', ')', '[', ']']);
            let (lat, lon) = t
                .split_once([',', ';'])
                .or_else(|| t.split_once(char::is_whitespace))
                .ok_or("bad_coordinates")?;
            let at = parse_number(lon).zip(parse_number(lat));
            return point(at.ok_or("bad_coordinates")?).map(Some);
        }
        if let (Some(lon), Some(lat)) = (&p.lon, &p.lat) {
            return pair(lon.find(r, kind), lat.find(r, kind));
        }
        match own {
            Geo::Shape(s) => Ok(Some(s)),
            Geo::Bad(reason) => Err(reason),
            Geo::None if kind == Kind::Feature => Ok(None),
            Geo::None => {
                if let Some(v) = usual(&GEOMETRY, r, kind) {
                    return geometry::from_value(v, "", max);
                }
                pair(usual(&LON, r, kind), usual(&LAT, r, kind))
            }
        }
    }

    fn time(&self, r: &Value) -> Result<Option<i64>, &'static str> {
        let format = self.mapping.observed_format.as_deref();
        let mut parts: Vec<String> = Vec::new();
        for p in &self.observed {
            parts.extend(p.text(r, self.kind));
        }
        // No time at all is not known; a half of it is damage.
        if parts.is_empty() {
            return Ok(None);
        }
        if parts.len() != self.observed.len() {
            return Err("bad_time");
        }
        if format.is_some_and(|f| f.contains("%H%M")) {
            // 00:13 as a number is 13.
            for p in parts.iter_mut().filter(|p| p.len() < 4) {
                if p.bytes().all(|b| b.is_ascii_digit()) {
                    *p = format!("{p:0>4}");
                }
            }
        }
        parse_time(&parts.join(" "), format)
            .map(Some)
            .ok_or("bad_time")
    }

    fn category(&self, r: &Value) -> Option<String> {
        if let (Some(path), Some(c)) = (&self.classes, &self.mapping.classes)
            && let Some(n) = path.number(r, self.kind)
        {
            let class = c.steps.iter().take_while(|(from, _)| *from <= n).last();
            return class.map(|(_, id)| id.clone());
        }
        let value = self.category.as_ref()?.text(r, self.kind)?;
        let known = &self.mapping.category_values;
        if known.is_empty() {
            return Some(value);
        }
        let found = known.get(&value).or_else(|| {
            let lower = value.to_lowercase();
            let same = |(k, _): &(&String, _)| k.to_lowercase() == lower;
            known.iter().find(same).map(|(_, id)| id)
        });
        Some(found.map_or_else(|| "other".into(), Clone::clone))
    }

    pub fn finish(self) -> Result<Read, FormatError> {
        let foreign = self.out.dropped.get("bad_crs").copied().unwrap_or(0);
        if foreign > 0 && foreign == self.out.read {
            return Err(FormatError::Crs);
        }
        Ok(self.out)
    }
}

impl Prop {
    fn value(&self, v: &Value) -> Option<Value> {
        if let Some(c) = self.code {
            return metar::value(c, &text(v)?);
        }
        if self.numeric
            && let Some(n) = number(v)
        {
            let n = n * self.scale.unwrap_or(1.0);
            // 0.1 × 3 is not 0.30000000000000004.
            let n: f64 = format!("{n:.11e}").parse().ok()?;
            return serde_json::Number::from_f64(n).map(Value::Number);
        }
        match v {
            Value::Number(_) | Value::Bool(_) => Some(v.clone()),
            Value::Array(list) => {
                let texts: Vec<_> = list.iter().filter_map(text).collect();
                (!texts.is_empty()).then(|| texts.join(", ").into())
            }
            _ => text(v).map(Value::String),
        }
    }
}

/// The first of the usual names, in any case.
fn usual<'v>(names: &[&str], r: &'v Value, kind: Kind) -> Option<&'v Value> {
    let r = match kind {
        Kind::Feature => r.get("properties")?,
        _ => r,
    };
    let o = r.as_object()?;
    names.iter().find_map(|n| {
        o.iter()
            .find(|(k, _)| k.trim().to_lowercase() == *n || (kind == Kind::Xml && local(k) == *n))
            .map(|(_, v)| v)
    })
}

fn passes(v: Option<&Value>, allowed: &[String]) -> bool {
    let one = |t: &str| {
        allowed
            .iter()
            .any(|a| a == t || (parse_number(a).is_some() && parse_number(a) == parse_number(t)))
    };
    match v {
        Some(Value::Array(list)) => list.iter().filter_map(text).any(|t| one(&t)),
        // An empty text among the allowed ones means that nothing is there.
        v => one(&v.and_then(text).unwrap_or_default()),
    }
}

pub fn point((lon, lat): (f64, f64)) -> Result<Shape, &'static str> {
    geometry::position(lon, lat).map(Shape::Point)
}

fn pair(lon: Option<&Value>, lat: Option<&Value>) -> Result<Option<Shape>, &'static str> {
    let there = |v: &Option<&Value>| v.is_some_and(|v| text(v).is_some());
    match (there(&lon), there(&lat)) {
        (false, false) => Ok(None),
        (true, true) => {
            let at = lon.and_then(number).zip(lat.and_then(number));
            point(at.ok_or("bad_coordinates")?).map(Some)
        }
        _ => Err("bad_coordinates"),
    }
}

/// The id of a record without one: the same record gets the same id again.
fn hash(
    g: &Shape,
    address: Option<&str>,
    observed: Option<i64>,
    names: &BTreeMap<String, String>,
) -> String {
    let mut h = blake3::Hasher::new();
    match address {
        Some(a) => _ = h.update(a.as_bytes()),
        None => geometry::each(g, &mut |[x, y]| {
            // About a centimetre.
            h.update(&((x * 1e7).round() as i64).to_le_bytes());
            h.update(&((y * 1e7).round() as i64).to_le_bytes());
        }),
    }
    h.update(&observed.unwrap_or(i64::MIN).to_le_bytes());
    for (k, v) in names {
        for s in [k, v] {
            h.update(&(s.len() as u64).to_le_bytes());
            h.update(s.as_bytes());
        }
    }
    h.finalize().to_hex()[..24].to_owned()
}
