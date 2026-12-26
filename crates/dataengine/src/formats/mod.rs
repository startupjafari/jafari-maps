//! Readers of the formats: bytes and a [`crate::definition::Mapping`] become objects.

mod aec;
mod ash;
mod bulletins;
mod cameras;
mod cyclones;
mod geometry;
pub mod gpkg;
pub mod grib;
mod json;
pub mod metar;
mod parquet;
mod record;
mod shapefile;
mod simplify;
mod table;
pub mod wfs;
mod wkb;
pub mod wms;
mod xml;
pub(crate) mod zip;

pub use bulletins::NEXT;

use crate::definition::{Format, Mapping, Paging};
use crate::model::{Field, Object};
use geometry::Geo;
use record::{Kind, Mapper};
use serde_json::Value;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io::Read as _;
use std::time::{Duration, Instant};

/// What one reading may take.
const TIME: Duration = Duration::from_secs(120);

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub records: u64,
    /// Of one object.
    pub vertices: usize,
    /// Nesting of XML; that of JSON is limited to 128.
    pub depth: usize,
    /// After decompression of a `.gz` or a Parquet file.
    pub bytes: u64,
    /// West, south, east, north: what is elsewhere is dropped at once, as
    /// `outside`.
    pub area: Option<[f64; 4]>,
    /// The end of the reading; of [`Limits::default`], two minutes from its
    /// call. Looked at between records, and inside of one in a Shapefile and
    /// a GeoPackage.
    pub until: Instant,
}

impl Limits {
    /// Whether the reading may go on.
    fn check(&self) -> Result<(), FormatError> {
        if crate::net::cancelled() {
            return Err(FormatError::Cancelled);
        }
        if Instant::now() > self.until {
            return Err(FormatError::TooLarge);
        }
        Ok(())
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            records: 2_000_000,
            vertices: 200_000,
            depth: 64,
            bytes: 100_000_000,
            area: None,
            until: Instant::now() + TIME,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum FormatError {
    #[error("not valid {format} (line {at})")]
    Syntax { format: &'static str, at: u64 },
    #[error("the list of records was not found")]
    NoRecords,
    #[error("too many records")]
    TooManyRecords,
    #[error("too large, nested too deep or too much work")]
    TooLarge,
    #[error("another coordinate system than WGS 84")]
    Crs,
    #[error("the service answered with an error: {0}")]
    Service(String),
    #[error("a wrong mapping: {0}")]
    Mapping(String),
    #[error("not a picture of 256×256 pixels")]
    Picture,
    #[error("cancelled")]
    Cancelled,
    #[error("the storage of the engine or the file itself failed")]
    Storage,
    #[error("no space on the disk")]
    NoSpace,
}

impl FormatError {
    pub(crate) fn from_disk(e: std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::StorageFull => Self::NoSpace,
            _ => Self::Storage,
        }
    }

    /// Stable code for the journal and the API.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Syntax { .. } => "bad_format",
            Self::NoRecords => "no_records",
            Self::TooManyRecords => "too_many_records",
            Self::TooLarge => "too_large",
            Self::Crs => "bad_crs",
            Self::Service(_) => "service_error",
            Self::Mapping(_) => "bad_mapping",
            Self::Picture => "bad_picture",
            Self::Cancelled => "cancelled",
            Self::Storage => "storage",
            Self::NoSpace => "no_space",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    /// With `address` the geometry is a point of two NaN until it is geocoded.
    pub object: Object,
    pub address: Option<String>,
    /// Value of `latest_by`, to join pages.
    pub latest: Option<String>,
}

/// What was read from one answer.
#[derive(Clone, Debug, Default)]
pub struct Read {
    /// Records in the answer, also the dropped ones. 0: the last page is over.
    pub read: u64,
    pub records: Vec<Record>,
    /// By reason: `filtered` (not in `only`), `superseded` (`latest_by`),
    /// `no_geometry`, `bad_coordinates`, `bad_geometry`, `bad_time`, …
    pub dropped: BTreeMap<String, u64>,
}

pub fn read(format: Format, data: &[u8], mapping: &Mapping) -> Result<Read, FormatError> {
    read_within(format, data, mapping, &Limits::default())
}

pub fn read_within(
    format: Format,
    data: &[u8],
    mapping: &Mapping,
    limits: &Limits,
) -> Result<Read, FormatError> {
    let finer;
    let limits = match mapping.simplify {
        // The vertices are counted once more when they are fewer.
        Some(_) => {
            finer = Limits {
                vertices: 5 * limits.vertices,
                ..*limits
            };
            &finer
        }
        None => limits,
    };
    let data = unpack(format, data, mapping.records.as_deref(), limits)?;
    let mapping = with_usual_times(format, &data, mapping);
    let mut mapper = Mapper::new(&mapping, kind(format, &data), limits)?;
    if matches!(format, Format::Csv | Format::Geoparquet) {
        let columns = match format {
            Format::Csv => table::columns(&data)?,
            _ => parquet::columns(&data)?,
        };
        for need in mapper.needed() {
            // Of a path into a column only its beginning is known here.
            let column = need.split('.').next().unwrap_or(need);
            let there = |c: &String| {
                [need, column]
                    .iter()
                    .any(|n| c.trim().to_lowercase() == n.to_lowercase())
            };
            if !columns.iter().any(there) {
                return Err(FormatError::Mapping(format!("no column {need:?}")));
            }
        }
    }
    records(format, &data, &mapping, limits, &mut |record, own| {
        limits.check()?;
        mapper.push(&record, own)?;
        Ok(true)
    })?;
    mapper.finish()
}

/// Gets a record and the geometry the format gives; `false` ends the reading.
type Each<'a> = &'a mut dyn FnMut(Value, Geo) -> Result<bool, FormatError>;

/// The records of a table or of the elements `list` of an XML document as they
/// are, for readers that need no objects. `each` says whether to go on.
pub fn rows(
    format: Format,
    data: &[u8],
    list: Option<&str>,
    limits: &Limits,
    each: &mut dyn FnMut(Value) -> bool,
) -> Result<(), FormatError> {
    let each: Each = &mut |v, _| Ok(each(v));
    match format {
        Format::Csv => table::records(data, each),
        Format::Xml | Format::Gpx => xml::records(data, list, limits, each),
        _ => Err(FormatError::NoRecords),
    }
}

fn records(
    format: Format,
    data: &[u8],
    mapping: &Mapping,
    limits: &Limits,
    each: Each,
) -> Result<(), FormatError> {
    let list = mapping.records.as_deref().filter(|r| !r.trim().is_empty());
    match format {
        Format::Json => json::records(data, list, each),
        Format::Geojson => json::features(data, list, limits, each),
        Format::Csv => table::records(data, each),
        Format::Xml => xml::records(data, list, limits, each),
        Format::Kml => xml::kml(data, limits, each),
        Format::Gpx => xml::gpx(data, limits, each),
        Format::Geoparquet => parquet::records(data, mapping.geometry.as_deref(), limits, each),
        Format::Shapefile => shapefile::records(data, list, limits, each),
        Format::Geopackage => gpkg::records(data, list, limits, each),
        Format::Wfs if is_json(data) => json::features(data, list, limits, each),
        Format::Wfs => wfs::records(data, limits, each),
        Format::Cyclones => cyclones::records(data, limits, each),
        Format::VolcanicAsh => ash::records(data, limits, each),
        Format::Cameras => cameras::records(data, limits, each),
        Format::Wms | Format::Grib2 => Err(FormatError::Mapping("pictures have no records".into())),
        Format::Xlsx => Err(FormatError::Mapping("XLSX is for statistics".into())),
    }
}

fn is_json(data: &[u8]) -> bool {
    let data = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data);
    data.trim_ascii_start().starts_with(b"{")
}

fn kind(format: Format, data: &[u8]) -> Kind {
    match format {
        Format::Json
        | Format::Geoparquet
        | Format::Cyclones
        | Format::VolcanicAsh
        | Format::Cameras => Kind::Json,
        Format::Geojson => Kind::Feature,
        Format::Csv | Format::Shapefile | Format::Geopackage => Kind::Table,
        Format::Wfs if is_json(data) => Kind::Feature,
        _ => Kind::Xml,
    }
}

/// KML and GPX say themselves where the time is.
fn with_usual_times<'m>(format: Format, data: &[u8], m: &'m Mapping) -> Cow<'m, Mapping> {
    let path = match format {
        Format::Gpx => "time",
        Format::Kml if memchr(data, b"<TimeStamp") => "TimeStamp.when",
        Format::Kml if memchr(data, b"<TimeSpan") => "TimeSpan.begin",
        _ => return Cow::Borrowed(m),
    };
    if !m.observed.is_empty() {
        return Cow::Borrowed(m);
    }
    let mut m = m.clone();
    m.observed = vec![path.into()];
    if m.name.is_empty() {
        m.name.insert("und".into(), "name".into());
    }
    Cow::Owned(m)
}

fn memchr(data: &[u8], word: &[u8]) -> bool {
    data.windows(word.len()).any(|w| w == word)
}

/// A file may come packed: `.gz`, or in a ZIP, as KML does in `.kmz`.
fn unpack<'d>(
    format: Format,
    data: &'d [u8],
    table: Option<&str>,
    limits: &Limits,
) -> Result<Cow<'d, [u8]>, FormatError> {
    let out = if data.starts_with(&[0x1f, 0x8b]) {
        let mut out = Vec::new();
        flate2::read::MultiGzDecoder::new(data)
            .take(limits.bytes + 1)
            .read_to_end(&mut out)
            .map_err(|_| FormatError::Syntax {
                format: "gzip",
                at: 0,
            })?;
        out
    } else if format != Format::Shapefile && zip::is_zip(data) {
        let endings: &[&str] = match format {
            Format::Json | Format::Geojson => &[".geojson", ".json"],
            Format::Csv => &[".csv", ".tsv", ".txt"],
            Format::Gpx => &[".gpx"],
            Format::Geoparquet => &[".parquet", ".geoparquet"],
            Format::Geopackage => &[".gpkg"],
            Format::Xml => &[".xml"],
            _ => &[".kml"],
        };
        let all = zip::members(data)?;
        let named = |stem: &str| table.is_none_or(|t| stem.rsplit('/').next() == Some(t));
        let named = |m: &&zip::Member, e: &str| {
            m.stem(e).is_some_and(|s| format != Format::Csv || named(s))
        };
        let one = endings
            .iter()
            .find_map(|e| all.iter().find(|m| named(m, e)));
        one.ok_or(FormatError::NoRecords)?.whole(limits.bytes)?
    } else {
        return Ok(Cow::Borrowed(data));
    };
    if out.len() as u64 > limits.bytes {
        return Err(FormatError::TooLarge);
    }
    Ok(Cow::Owned(out))
}

/// Text in UTF-8, UTF-16 with a mark, or windows-1251.
fn to_utf8(data: &[u8]) -> Cow<'_, str> {
    let units = |big: bool| {
        let (pairs, _) = data[2..].as_chunks::<2>();
        let units: Vec<u16> = pairs
            .iter()
            .map(|b| match big {
                true => u16::from_be_bytes(*b),
                false => u16::from_le_bytes(*b),
            })
            .collect();
        Cow::Owned(String::from_utf16_lossy(&units))
    };
    if data.starts_with(&[0xff, 0xfe]) {
        return units(false);
    }
    if data.starts_with(&[0xfe, 0xff]) {
        return units(true);
    }
    let data = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data);
    let Err(e) = std::str::from_utf8(data) else {
        return String::from_utf8_lossy(data);
    };
    // One damaged letter in a text of UTF-8 is not another encoding: there
    // the valid sequences of several bytes would hardly occur.
    let good = data[..e.valid_up_to()]
        .iter()
        .filter(|b| **b >= 0xc0)
        .count();
    let lossy = String::from_utf8_lossy(data);
    let broken = lossy.matches('\u{fffd}').count();
    let wide = lossy.chars().filter(|c| !c.is_ascii()).count() - broken;
    if good > broken || wide > broken * 4 {
        return lossy;
    }
    Cow::Owned(data.iter().map(|b| windows_1251(*b)).collect())
}

fn windows_1251(b: u8) -> char {
    const HIGH: [char; 64] = [
        'Ђ', 'Ѓ', '‚', 'ѓ', '„', '…', '†', '‡', '€', '‰', 'Љ', '‹', 'Њ', 'Ќ', 'Ћ', 'Џ', 'ђ', '‘',
        '’', '“', '”', '•', '–', '—', '\u{fffd}', '™', 'љ', '›', 'њ', 'ќ', 'ћ', 'џ', '\u{a0}', 'Ў',
        'ў', 'Ј', '¤', 'Ґ', '¦', '§', 'Ё', '©', 'Є', '«', '¬', '\u{ad}', '®', 'Ї', '°', '±', 'І',
        'і', 'ґ', 'µ', '¶', '·', 'ё', '№', 'є', '»', 'ј', 'Ѕ', 'ѕ', 'ї',
    ];
    match b {
        0..0x80 => b.into(),
        0x80..0xc0 => HIGH[usize::from(b - 0x80)],
        _ => char::from_u32(0x410 + u32::from(b - 0xc0)).unwrap_or('\u{fffd}'),
    }
}

/// What a mapping of this answer could use, see [`inspect`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inspect {
    /// Leaves of the first record, at most 80.
    pub fields: Vec<Field>,
    /// Paths of lists of records, the longest list first, at most 10. Empty
    /// where the format itself says it, and for a list that is the whole
    /// answer.
    pub records: Vec<String>,
}

const FIELDS: usize = 80;
const LISTS: usize = 10;

/// Works with an empty and a wrong mapping, only its `records` matters.
pub fn inspect(format: Format, data: &[u8], mapping: &Mapping) -> Inspect {
    let limits = Limits::default();
    let Ok(data) = unpack(format, data, None, &limits) else {
        return Inspect::default();
    };
    let mut lists = match format {
        Format::Json => json::lists(&data),
        Format::Xml => xml::lists(&data, &limits),
        Format::Shapefile => shapefile::layers(&data).unwrap_or_default(),
        Format::Geopackage => gpkg::layers(&data, &limits).unwrap_or_default(),
        _ => Vec::new(),
    };
    lists.truncate(LISTS);
    let first = |list: Option<String>| {
        let m = Mapping {
            records: list,
            ..Mapping::default()
        };
        let mut found = None;
        // An error after the first record does not matter.
        let _ = records(format, &data, &m, &limits, &mut |v, _| {
            found = Some(v);
            Ok(false)
        });
        found
    };
    let given = mapping.records.clone().filter(|r| !r.trim().is_empty());
    let record = given
        .and_then(|r| first(Some(r)))
        .or_else(|| lists.first().and_then(|r| first(Some(r.clone()))))
        .or_else(|| first(None));
    let mut fields = Vec::new();
    if let Some(r) = &record {
        leaves(r, "", kind(format, &data), &mut fields);
    }
    Inspect {
        fields,
        records: lists,
    }
}

fn leaves(v: &Value, path: &str, kind: Kind, out: &mut Vec<Field>) {
    if out.len() >= FIELDS {
        return;
    }
    let join = |key: &str| match path {
        "" => key.to_owned(),
        p => format!("{p}.{key}"),
    };
    match v {
        Value::Object(o) => {
            for (k, v) in o {
                // The geometry is read by itself, only a height is of use.
                if kind == Kind::Feature && path.is_empty() && k == "geometry" {
                    if let Some(z) = v.pointer("/coordinates/2").filter(|z| z.is_number()) {
                        leaves(z, "geometry.coordinates.2", kind, out);
                    }
                } else if k == "#text" {
                    leaves(v, path, kind, out);
                } else if kind == Kind::Table || !k.contains(['[', ']']) {
                    leaves(v, &join(k), kind, out);
                }
            }
        }
        Value::Array(l) => {
            for (i, v) in l.iter().enumerate().take(5) {
                leaves(v, &join(&i.to_string()), kind, out);
            }
        }
        v => {
            if let Some(t) = record::text(v) {
                out.push(Field {
                    path: path.into(),
                    sample: t.chars().take(80).collect(),
                });
            }
        }
    }
}

/// Address of page `n`, counted from 0.
pub fn page_url(url: &str, paging: &Paging, n: u32) -> String {
    let value = u64::from(paging.first) + u64::from(n) * u64::from(paging.step);
    with_params(url, &[(&paging.param, &value.to_string())])
}

/// Sets query parameters, replacing those of the same name in any case.
fn with_params(url: &str, set: &[(&str, &str)]) -> String {
    let (url, _) = url.split_once('#').unwrap_or((url, ""));
    let (base, query) = url.split_once('?').unwrap_or((url, ""));
    let name = |pair: &str| pair.split('=').next().unwrap_or("").to_ascii_lowercase();
    let mut parts: Vec<String> = query
        .split('&')
        .filter(|p| !p.is_empty() && !set.iter().any(|(k, _)| k.to_ascii_lowercase() == name(p)))
        .map(str::to_owned)
        .collect();
    parts.extend(set.iter().map(|(k, v)| format!("{k}={}", encode(v))));
    format!("{base}?{}", parts.join("&"))
}

fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~,:/".contains(&b) {
            out.push(b.into());
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod gis_tests;
#[cfg(test)]
mod tests;
