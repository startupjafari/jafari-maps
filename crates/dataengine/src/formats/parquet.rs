//! GeoParquet 1.x, and plain Parquet with columns of coordinates.

mod pages;

use super::geometry::{self, Geo};
use super::{Each, FormatError, Limits};
use bytes::Bytes;
use parquet::column::reader::{ColumnReader, ColumnReaderImpl};
use parquet::data_type::DataType;
use parquet::file::reader::{FileReader, RowGroupReader, SerializedFileReader};
use parquet::record::{Field, Row};
use serde_json::{Map, Number, Value};

const BAD: FormatError = FormatError::Syntax {
    format: "Parquet",
    at: 0,
};

/// The decoder is not ours and may panic on damaged pages; for us that is one
/// more broken file.
fn guarded<T>(f: impl FnOnce() -> Result<T, FormatError>) -> Result<T, FormatError> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or(Err(BAD))
}

fn open(data: &[u8]) -> Result<SerializedFileReader<Bytes>, FormatError> {
    SerializedFileReader::new(Bytes::copy_from_slice(data)).map_err(|_| BAD)
}

pub fn columns(data: &[u8]) -> Result<Vec<String>, FormatError> {
    guarded(|| {
        let file = open(data)?;
        let schema = file.metadata().file_metadata().schema();
        Ok(schema
            .get_fields()
            .iter()
            .map(|f| f.name().into())
            .collect())
    })
}

/// The column with the geometry, if the file says so and it is WGS 84.
fn geometry_column(meta: Option<&str>) -> Result<Option<String>, FormatError> {
    let Some(meta) = meta else {
        return Ok(None);
    };
    let meta: Value = serde_json::from_str(meta).map_err(|_| BAD)?;
    let name = meta["primary_column"].as_str().ok_or(BAD)?;
    let column = &meta["columns"][name];
    if !column["encoding"]
        .as_str()
        .is_some_and(|e| e.eq_ignore_ascii_case("WKB"))
    {
        return Err(FormatError::Mapping("only the WKB encoding is read".into()));
    }
    // Absent means OGC:CRS84; an explicit null is an unknown system.
    if let Some(crs) = column.get("crs") {
        let code = match &crs["id"]["code"] {
            Value::String(s) => s.clone(),
            v => v.to_string(),
        };
        let known = match crs["id"]["authority"].as_str() {
            Some("OGC") => code == "CRS84",
            // GeoParquet orders the axes longitude first whatever EPSG says.
            Some("EPSG") => code == "4326",
            _ => false,
        };
        if !known {
            return Err(FormatError::Crs);
        }
    }
    Ok(Some(name.to_owned()))
}

pub fn records(
    data: &[u8],
    column: Option<&str>,
    limits: &Limits,
    each: Each,
) -> Result<(), FormatError> {
    let (file, own) = guarded(|| {
        let file = open(data)?;
        let meta = file.metadata();
        let rows = meta.file_metadata().num_rows();
        if u64::try_from(rows).map_err(|_| BAD)? > limits.records {
            return Err(FormatError::TooManyRecords);
        }
        pages::check(data, meta, limits)?;
        let geo = meta.file_metadata().key_value_metadata();
        let geo = geo.and_then(|m| m.iter().find(|kv| kv.key == "geo"));
        let own = geometry_column(geo.and_then(|kv| kv.value.as_deref()))?;
        Ok((file, own))
    })?;
    let own = own.as_deref().or(column);
    // A text of a dictionary is stored once and copied into every row.
    let mut left = limits.bytes.saturating_mul(5);
    for i in 0..file.num_row_groups() {
        // Row by row under the guard: `each` is ours and must not be inside.
        let group = guarded(|| file.get_row_group(i).map_err(|_| BAD))?;
        guarded(|| lists(&*group, limits.bytes.saturating_mul(5)))?;
        let mut rows = guarded(|| group.get_row_iter(None).map_err(|_| BAD))?;
        while let Some(row) = guarded(|| rows.next().transpose().map_err(|_| BAD))? {
            let texts = row.get_column_iter().map(|(_, f)| texts(f)).sum();
            left = left.checked_sub(texts).ok_or(FormatError::TooLarge)?;
            let (record, shape) = record(&row, own);
            if !each(record, shape)? {
                return Ok(());
            }
        }
    }
    Ok(())
}

/// A row is copied whole before it can be measured, and a list in one row may
/// repeat a text of the dictionary a million times. So the texts of lists are
/// counted first, where they still share the memory of the dictionary.
fn lists(group: &dyn RowGroupReader, mut left: u64) -> Result<(), FormatError> {
    /// Rows, not values: a list is always read to its end.
    const ROWS: usize = 256;
    fn count<T: DataType>(
        mut c: ColumnReaderImpl<T>,
        left: &mut u64,
        len: impl Fn(&T::T) -> usize,
    ) -> Result<(), FormatError> {
        let (mut values, mut def, mut rep) = (Vec::new(), Vec::new(), Vec::new());
        loop {
            values.clear();
            def.clear();
            rep.clear();
            let (rows, _, levels) = c
                .read_records(ROWS, Some(&mut def), Some(&mut rep), &mut values)
                .map_err(|_| BAD)?;
            let bytes = values.iter().map(|v| len(v) as u64).sum();
            *left = left.checked_sub(bytes).ok_or(FormatError::TooLarge)?;
            if rows == 0 && levels == 0 {
                return Ok(());
            }
        }
    }
    for i in 0..group.num_columns() {
        if group.metadata().column(i).column_descr().max_rep_level() == 0 {
            continue;
        }
        match group.get_column_reader(i).map_err(|_| BAD)? {
            ColumnReader::ByteArrayColumnReader(c) => count(c, &mut left, |v| v.len())?,
            ColumnReader::FixedLenByteArrayColumnReader(c) => count(c, &mut left, |v| v.len())?,
            _ => {}
        }
    }
    Ok(())
}

/// Bytes of all texts in a value.
fn texts(f: &Field) -> u64 {
    match f {
        Field::Str(s) => s.len() as u64,
        Field::Bytes(b) => b.len() as u64,
        Field::Group(r) => r.get_column_iter().map(|(_, v)| texts(v)).sum(),
        Field::ListInternal(l) => l.elements().iter().map(texts).sum(),
        Field::MapInternal(m) => (m.entries().iter()).map(|(k, v)| texts(k) + texts(v)).sum(),
        _ => 0,
    }
}

fn record(row: &Row, own: Option<&str>) -> (Value, Geo) {
    let (mut map, mut shape) = (Map::new(), Geo::None);
    for (name, field) in row.get_column_iter() {
        if let (true, Field::Bytes(b)) = (own == Some(name.as_str()), field) {
            // In the record too, as text, for a mapping that names it.
            let hex: String = b.data().iter().map(|b| format!("{b:02x}")).collect();
            map.insert(name.clone(), Value::String(hex));
            shape = geometry::wkb(b.data()).map(Some).into();
        } else {
            map.insert(name.clone(), value(field));
        }
    }
    (Value::Object(map), shape)
}

fn time(seconds: i64, nanos: u32) -> Value {
    let digits = match nanos {
        0 => 0,
        n if n % 1_000_000 == 0 => 3,
        n if n % 1_000 == 0 => 6,
        _ => 9,
    };
    let t = jiff::Timestamp::new(seconds, nanos as i32);
    t.map_or(Value::Null, |t| Value::String(format!("{t:.digits$}")))
}

fn value(f: &Field) -> Value {
    let float = |v: f64| Number::from_f64(v).map_or(Value::Null, Value::Number);
    match f {
        Field::Bool(b) => Value::Bool(*b),
        Field::Byte(v) => (*v).into(),
        Field::Short(v) => (*v).into(),
        Field::Int(v) => (*v).into(),
        Field::Long(v) => (*v).into(),
        Field::UByte(v) => (*v).into(),
        Field::UShort(v) => (*v).into(),
        Field::UInt(v) => (*v).into(),
        Field::ULong(v) => (*v).into(),
        // The shortest text of the single number, not its double expansion.
        Field::Float(v) => float(v.to_string().parse().unwrap_or(f64::NAN)),
        Field::Double(v) => float(*v),
        Field::Str(s) => Value::String(s.clone()),
        Field::Date(d) => time(i64::from(*d) * 86_400, 0),
        Field::TimestampMillis(t) => {
            time(t.div_euclid(1000), t.rem_euclid(1000) as u32 * 1_000_000)
        }
        Field::TimestampMicros(t) => time(
            t.div_euclid(1_000_000),
            t.rem_euclid(1_000_000) as u32 * 1000,
        ),
        Field::Decimal(_) => Value::String(f.to_string()),
        Field::Group(r) => Value::Object(
            r.get_column_iter()
                .map(|(k, v)| (k.clone(), value(v)))
                .collect(),
        ),
        Field::ListInternal(l) => Value::Array(l.elements().iter().map(value).collect()),
        Field::MapInternal(m) => Value::Object(
            m.entries()
                .iter()
                .map(|(k, v)| (super::record::text(&value(k)).unwrap_or_default(), value(v)))
                .collect(),
        ),
        _ => Value::Null,
    }
}
