//! Overture Maps: GeoParquet files of the themes places, addresses and
//! buildings. Schema: <https://docs.overturemaps.org/schema/>.
//!
//! [`fetch`] takes only the parts of the release that touch a country and
//! writes them as an ordinary Parquet file; [`read`] reads such files as well
//! as whole files of a release copied by hand.

pub mod fetch;

use crate::wkb;
use geocore::Geometry;
use parquet::file::reader::{FileReader, SerializedFileReader};
use parquet::record::{Field, Row};
use parquet::schema::types::Type;
use rayon::prelude::*;
use std::fs::File;
use std::path::Path;
use std::sync::Arc;

#[derive(Debug, thiserror::Error)]
pub enum OvertureError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("broken Parquet: {0}")]
    Parquet(String),
    #[error("not a file of Overture places, addresses or buildings")]
    Kind,
}

impl From<parquet::errors::ParquetError> for OvertureError {
    fn from(e: parquet::errors::ParquetError) -> Self {
        Self::Parquet(e.to_string())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Place,
    Address,
    Building,
}

impl Kind {
    pub const ALL: [Self; 3] = [Self::Place, Self::Address, Self::Building];

    /// Name of the type in the release.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Place => "place",
            Self::Address => "address",
            Self::Building => "building",
        }
    }

    pub const fn theme(self) -> &'static str {
        match self {
            Self::Place => "places",
            Self::Address => "addresses",
            Self::Building => "buildings",
        }
    }

    pub fn by_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.name() == name)
    }

    /// Top-level columns we read. `categories` was replaced by `taxonomy`
    /// in schema 2; older files still have it.
    fn columns(self) -> &'static [&'static str] {
        match self {
            Self::Place => &[
                "id",
                "geometry",
                "sources",
                "names",
                "confidence",
                "websites",
                "emails",
                "phones",
                "brand",
                "addresses",
                "operating_status",
                "basic_category",
                "taxonomy",
                "categories",
            ],
            Self::Address => &[
                "id",
                "geometry",
                "sources",
                "country",
                "postcode",
                "street",
                "number",
                "unit",
                "postal_city",
            ],
            Self::Building => &[
                "id",
                "geometry",
                "sources",
                "names",
                "height",
                "min_height",
                "num_floors",
                "class",
                "subtype",
                "is_underground",
            ],
        }
    }

    fn of(schema: &Type) -> Option<Self> {
        let has = |n: &str| schema.get_fields().iter().any(|f| f.name() == n);
        if !has("id") || !has("geometry") || !has("sources") {
            return None;
        }
        if has("number") && has("street") {
            Some(Self::Address)
        } else if has("confidence") && has("addresses") {
            Some(Self::Place)
        } else if has("num_floors") && has("height") {
            Some(Self::Building)
        } else {
            None
        }
    }
}

/// Where a record or one of its properties comes from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Origin {
    /// JSON pointer of the property; empty for the whole record.
    pub property: String,
    pub dataset: String,
    pub license: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PostalAddress {
    pub freeform: Option<String>,
    pub locality: Option<String>,
    pub postcode: Option<String>,
    pub region: Option<String>,
    pub country: Option<String>,
}

/// A record of any [`Kind`]; fields of the other kinds are empty.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: String,
    pub geometry: Geometry,
    pub sources: Vec<Origin>,
    pub name: Option<String>,
    /// Names by language.
    pub names: Vec<(String, String)>,
    pub confidence: Option<f64>,
    /// From the general to the particular; the last one is the category.
    pub categories: Vec<String>,
    pub basic_category: Option<String>,
    pub brand: Option<String>,
    pub websites: Vec<String>,
    pub phones: Vec<String>,
    pub emails: Vec<String>,
    pub address: Option<PostalAddress>,
    pub operating_status: Option<String>,
    pub street: Option<String>,
    pub number: Option<String>,
    pub unit: Option<String>,
    pub postcode: Option<String>,
    pub city: Option<String>,
    pub height: Option<f64>,
    pub min_height: Option<f64>,
    pub floors: Option<i64>,
    pub class: Option<String>,
    pub underground: bool,
}

fn get<'a>(row: &'a Row, name: &str) -> Option<&'a Field> {
    row.get_column_iter()
        .find(|(n, _)| *n == name)
        .map(|(_, f)| f)
        .filter(|f| **f != Field::Null)
}

fn text(f: &Field) -> Option<String> {
    match f {
        Field::Str(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
        _ => None,
    }
}

fn number(f: &Field) -> Option<f64> {
    match f {
        Field::Double(v) => Some(*v),
        Field::Float(v) => Some((*v).into()),
        Field::Int(v) => Some((*v).into()),
        _ => None,
    }
    .filter(|v| v.is_finite())
}

fn str_of(row: &Row, name: &str) -> Option<String> {
    get(row, name).and_then(text)
}

fn group<'a>(row: &'a Row, name: &str) -> Option<&'a Row> {
    match get(row, name)? {
        Field::Group(r) => Some(r),
        _ => None,
    }
}

fn list<'a>(row: &'a Row, name: &str) -> &'a [Field] {
    match get(row, name) {
        Some(Field::ListInternal(l)) => l.elements(),
        _ => &[],
    }
}

fn texts(row: &Row, name: &str) -> Vec<String> {
    list(row, name).iter().filter_map(text).collect()
}

fn item(row: &Row) -> Option<Item> {
    let geometry = match get(row, "geometry")? {
        Field::Bytes(b) => wkb::parse(b.data())?,
        _ => return None,
    };
    let sources = list(row, "sources")
        .iter()
        .filter_map(|f| match f {
            Field::Group(r) => Some(Origin {
                property: str_of(r, "property").unwrap_or_default(),
                dataset: str_of(r, "dataset")?,
                license: str_of(r, "license"),
            }),
            _ => None,
        })
        .collect();
    let names = group(row, "names");
    let common = match names.and_then(|n| get(n, "common")) {
        Some(Field::MapInternal(m)) => m
            .entries()
            .iter()
            .filter_map(|(k, v)| Some((text(k)?, text(v)?)))
            .collect(),
        _ => Vec::new(),
    };
    let taxonomy = group(row, "taxonomy");
    let mut categories = taxonomy.map_or_else(Vec::new, |t| texts(t, "hierarchy"));
    let primary = taxonomy
        .or_else(|| group(row, "categories"))
        .and_then(|t| str_of(t, "primary"));
    if let Some(p) = primary.filter(|p| categories.last() != Some(p)) {
        categories.push(p);
    }
    // An address of its own says the country beside it, a place inside.
    let country = str_of(row, "country").map(|c| PostalAddress {
        country: Some(c),
        ..Default::default()
    });
    let address = list(row, "addresses").iter().find_map(|f| match f {
        Field::Group(r) => Some(PostalAddress {
            freeform: str_of(r, "freeform"),
            locality: str_of(r, "locality"),
            postcode: str_of(r, "postcode"),
            region: str_of(r, "region"),
            country: str_of(r, "country"),
        }),
        _ => None,
    });
    let address = address.or(country);
    let num = |n: &str| get(row, n).and_then(number);
    Some(Item {
        id: str_of(row, "id")?,
        geometry,
        sources,
        name: names.and_then(|n| str_of(n, "primary")),
        names: common,
        confidence: num("confidence"),
        categories,
        basic_category: str_of(row, "basic_category"),
        brand: group(row, "brand")
            .and_then(|b| group(b, "names"))
            .and_then(|n| str_of(n, "primary")),
        websites: texts(row, "websites"),
        phones: texts(row, "phones"),
        emails: texts(row, "emails"),
        address,
        operating_status: str_of(row, "operating_status"),
        street: str_of(row, "street"),
        number: str_of(row, "number"),
        unit: str_of(row, "unit"),
        postcode: str_of(row, "postcode"),
        city: str_of(row, "postal_city"),
        height: num("height"),
        min_height: num("min_height"),
        floors: num("num_floors").map(|v| v as i64),
        class: str_of(row, "class").or_else(|| str_of(row, "subtype")),
        underground: get(row, "is_underground") == Some(&Field::Bool(true)),
    })
}

/// The top-level columns of `kind` that this schema has.
fn projection(schema: &Type, kind: Kind) -> Result<Type, OvertureError> {
    let fields: Vec<Arc<Type>> = schema
        .get_fields()
        .iter()
        .filter(|f| kind.columns().contains(&f.name()))
        .cloned()
        .collect();
    Ok(Type::group_type_builder(schema.name())
        .with_fields(fields)
        .build()?)
}

/// The decoder is not ours and may panic on damaged pages; for us that is
/// one more broken file.
fn guarded<T>(f: impl FnOnce() -> Result<T, OvertureError>) -> Result<T, OvertureError> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
        .unwrap_or_else(|_| Err(OvertureError::Parquet("damaged data".into())))
}

pub fn kind(path: &Path) -> Result<Kind, OvertureError> {
    guarded(|| {
        let file = SerializedFileReader::new(File::open(path)?)?;
        Kind::of(file.metadata().file_metadata().schema()).ok_or(OvertureError::Kind)
    })
}

/// Reads a file, one call of `each` per group of rows, from several threads.
/// Returns the number of records that could not be read: without an id or
/// with broken geometry.
pub fn read(path: &Path, each: &(dyn Fn(Vec<Item>) + Sync)) -> Result<(Kind, u64), OvertureError> {
    let (kind, groups) = guarded(|| {
        let file = SerializedFileReader::new(File::open(path)?)?;
        let schema = file.metadata().file_metadata().schema();
        let kind = Kind::of(schema).ok_or(OvertureError::Kind)?;
        Ok((kind, file.num_row_groups()))
    })?;
    let bad = (0..groups)
        .into_par_iter()
        .map(|i| {
            let (items, bad) = guarded(|| {
                let file = SerializedFileReader::new(File::open(path)?)?;
                let wanted = projection(file.metadata().file_metadata().schema(), kind)?;
                let group = file.get_row_group(i)?;
                let (mut items, mut bad) = (Vec::new(), 0u64);
                for row in group.get_row_iter(Some(wanted))? {
                    match item(&row?) {
                        Some(i) => items.push(i),
                        None => bad += 1,
                    }
                }
                Ok((items, bad))
            })?;
            each(items);
            Ok(bad)
        })
        .try_reduce(|| 0, |a, b| Ok::<_, OvertureError>(a + b))?;
    Ok((kind, bad))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use parquet::data_type::{ByteArray, ByteArrayType, DoubleType};
    use parquet::file::properties::WriterProperties;
    use parquet::file::writer::SerializedFileWriter;
    use parquet::schema::parser::parse_message_type;
    use std::sync::Mutex;

    /// Places in the layout of release 2026-12-16.0, reduced to a few columns;
    /// a group of rows for every item: `(id, name, lon, lat)`.
    pub fn places(path: &Path, rows: &[(&str, &str, f64, f64)]) {
        let schema = "message schema {
            OPTIONAL BYTE_ARRAY id (STRING);
            OPTIONAL BYTE_ARRAY geometry;
            OPTIONAL DOUBLE confidence;
            OPTIONAL group addresses (LIST) { REPEATED group list { OPTIONAL group element {
                OPTIONAL BYTE_ARRAY freeform (STRING); } } }
            OPTIONAL group names { OPTIONAL BYTE_ARRAY primary (STRING); }
            OPTIONAL BYTE_ARRAY unused (STRING);
            OPTIONAL group sources (LIST) { REPEATED group list { OPTIONAL group element {
                OPTIONAL BYTE_ARRAY dataset (STRING);
                OPTIONAL BYTE_ARRAY license (STRING); } } }
            OPTIONAL group bbox { OPTIONAL DOUBLE xmin; OPTIONAL DOUBLE ymin;
                OPTIONAL DOUBLE xmax; OPTIONAL DOUBLE ymax; }
        }";
        let schema = Arc::new(parse_message_type(schema).unwrap());
        let props = Arc::new(
            WriterProperties::builder()
                .set_compression(parquet::basic::Compression::ZSTD(Default::default()))
                .build(),
        );
        let mut w = SerializedFileWriter::new(File::create(path).unwrap(), schema, props).unwrap();
        for (id, name, lon, lat) in rows {
            let mut point = vec![1, 1, 0, 0, 0];
            point.extend(lon.to_le_bytes());
            point.extend(lat.to_le_bytes());
            let s = |s: &str| ByteArray::from(s.as_bytes().to_vec());
            let mut g = w.next_row_group().unwrap();
            let mut n = 0;
            while let Some(mut c) = g.next_column().unwrap() {
                let (def, bytes, double) = match n {
                    0 => (1, Some(s(id)), None),
                    1 => (1, Some(ByteArray::from(point.clone())), None),
                    2 => (1, None, Some(0.9)),
                    3 => (4, Some(s("улица Абая 10")), None),
                    4 => (2, Some(s(name)), None),
                    5 => (1, Some(s("not read")), None),
                    6 => (4, Some(s("meta")), None),
                    7 => (4, Some(s("CDLA-Permissive-2.0")), None),
                    8 | 10 => (2, None, Some(*lon)),
                    _ => (2, None, Some(*lat)),
                };
                let rep = matches!(n, 3 | 6 | 7).then_some(&[0i16][..]);
                if let Some(b) = bytes {
                    let c = c.typed::<ByteArrayType>();
                    c.write_batch(&[b], Some(&[def]), rep).unwrap();
                } else if let Some(d) = double {
                    let c = c.typed::<DoubleType>();
                    c.write_batch(&[d], Some(&[def]), rep).unwrap();
                }
                c.close().unwrap();
                n += 1;
            }
            g.close().unwrap();
        }
        w.close().unwrap();
    }

    fn all(path: &Path) -> Result<Vec<Item>, OvertureError> {
        let out = Mutex::new(Vec::new());
        read(path, &|items| out.lock().unwrap().extend(items))?;
        let mut out = out.into_inner().unwrap();
        out.sort_by(|a: &Item, b| a.id.cmp(&b.id));
        Ok(out)
    }

    #[test]
    fn reads_places() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("p.parquet");
        let rows = [("a", "Аптека", 76.9, 43.2), ("b", "Кафе", 71.4, 51.1)];
        places(&path, &rows);
        assert_eq!(kind(&path).unwrap(), Kind::Place);
        let items = all(&path).unwrap();
        assert_eq!(items.len(), 2);
        let a = &items[0];
        assert_eq!((a.id.as_str(), a.name.as_deref()), ("a", Some("Аптека")));
        assert_eq!(a.confidence, Some(0.9));
        assert_eq!(a.sources[0].dataset, "meta");
        assert_eq!(a.sources[0].license.as_deref(), Some("CDLA-Permissive-2.0"));
        let address = a.address.as_ref().unwrap();
        assert_eq!(address.freeform.as_deref(), Some("улица Абая 10"));
    }

    #[test]
    fn a_damaged_file_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("p.parquet");
        places(&path, &[("a", "Аптека", 76.9, 43.2)]);
        let good = std::fs::read(&path).unwrap();
        let bad = dir.path().join("bad.parquet");
        for cut in [0, 3, good.len() / 2, good.len() - 1] {
            std::fs::write(&bad, &good[..cut]).unwrap();
            assert!(all(&bad).is_err(), "{cut}");
        }
        // Flipped bytes may go unnoticed, but never bring the program down.
        for i in (0..good.len()).step_by(7) {
            let mut d = good.clone();
            d[i] ^= 0x55;
            std::fs::write(&bad, d).unwrap();
            let _ = all(&bad);
        }
    }
}
