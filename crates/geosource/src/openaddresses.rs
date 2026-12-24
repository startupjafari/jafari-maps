//! Files that OpenAddresses publishes: GeoJSON with a feature on each line
//! (also `.gz`), and the older CSV (also inside a `.zip`).

use crate::shapefile::{ShapeError, unzip};
use geocore::Coord;
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum AddressError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Zip(#[from] ShapeError),
    #[error("not a file of OpenAddresses: {0}")]
    Format(&'static str),
}

type Result<T> = std::result::Result<T, AddressError>;

/// Longest line or CSV record; real ones are a few hundred bytes.
const MAX_RECORD: usize = 1 << 20;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Address {
    /// Hash of the content given by OpenAddresses; may be empty.
    pub id: String,
    pub at: Coord,
    pub number: String,
    pub street: String,
    pub unit: String,
    pub city: String,
    pub district: String,
    pub region: String,
    pub postcode: String,
}

/// Calls `each` for every address with a number and valid coordinates;
/// returns how many records had none.
pub fn read(path: &Path, mut each: impl FnMut(Address)) -> Result<u64> {
    let mut file = BufReader::with_capacity(1 << 18, File::open(path)?);
    let magic = file.fill_buf()?;
    if magic.starts_with(b"PK\x03\x04") {
        let mut zip = Vec::new();
        file.read_to_end(&mut zip)?;
        let csv = unzip(&zip, ".csv").or_else(|_| unzip(&zip, ".geojson"))?;
        return records(&mut csv.as_slice(), &mut each);
    }
    if magic.starts_with(&[0x1f, 0x8b]) {
        let gz = flate2::bufread::MultiGzDecoder::new(file);
        return records(&mut BufReader::with_capacity(1 << 18, gz), &mut each);
    }
    records(&mut file, &mut each)
}

fn records(r: &mut dyn BufRead, each: &mut dyn FnMut(Address)) -> Result<u64> {
    let start = r.fill_buf()?;
    let start = start.strip_prefix(b"\xef\xbb\xbf").unwrap_or(start);
    match start.first() {
        None => Err(AddressError::Format("empty")),
        Some(b'{') => geojson(r, each),
        Some(_) => csv(r, each),
    }
}

fn geojson(r: &mut dyn BufRead, each: &mut dyn FnMut(Address)) -> Result<u64> {
    let (mut line, mut bad) = (Vec::new(), 0);
    loop {
        line.clear();
        let n = (&mut *r)
            .take(MAX_RECORD as u64 + 1)
            .read_until(b'\n', &mut line)?;
        if n == 0 {
            return Ok(bad);
        }
        if n > MAX_RECORD {
            return Err(AddressError::Format("a line is too long"));
        }
        if line.trim_ascii().is_empty() {
            continue;
        }
        let v: serde_json::Value = serde_json::from_slice(&line)
            .map_err(|_| AddressError::Format("a line is not a JSON object"))?;
        if v["type"] != "Feature" {
            return Err(AddressError::Format("a line is not a feature"));
        }
        let p = &v["properties"];
        let text = |k: &str| match &p[k] {
            serde_json::Value::String(s) => s.trim().to_owned(),
            serde_json::Value::Number(n) => n.to_string(),
            _ => String::new(),
        };
        let c = &v["geometry"]["coordinates"];
        let at = (v["geometry"]["type"] == "Point")
            .then(|| place(c[0].as_f64()?, c[1].as_f64()?))
            .flatten();
        let a = Address {
            id: text("hash"),
            at: at.unwrap_or_default(),
            number: text("number"),
            street: text("street"),
            unit: text("unit"),
            city: text("city"),
            district: text("district"),
            region: text("region"),
            postcode: text("postcode"),
        };
        if at.is_none() || a.number.is_empty() {
            bad += 1;
        } else {
            each(a);
        }
    }
}

fn place(lon: f64, lat: f64) -> Option<Coord> {
    let ok = (-180.0..=180.0).contains(&lon) && (-90.0..=90.0).contains(&lat);
    // Null Island: what broken conversions leave behind.
    (ok && (lon, lat) != (0.0, 0.0)).then(|| Coord::from_degrees(lon, lat))
}

fn csv(r: &mut dyn BufRead, each: &mut dyn FnMut(Address)) -> Result<u64> {
    let mut row = Vec::new();
    if !csv_row(r, &mut row)? {
        return Err(AddressError::Format("no header"));
    }
    let header: Vec<String> = row
        .iter()
        .map(|h| h.trim_start_matches('\u{feff}').trim().to_ascii_lowercase())
        .collect();
    let col = |n: &str| header.iter().position(|h| h == n);
    let (Some(lon), Some(lat), Some(number)) = (col("lon"), col("lat"), col("number")) else {
        return Err(AddressError::Format("no columns LON, LAT, NUMBER"));
    };
    let cols = [
        "hash", "street", "unit", "city", "district", "region", "postcode",
    ]
    .map(col);
    let mut bad = 0;
    while csv_row(r, &mut row)? {
        if row.len() == 1 && row[0].is_empty() {
            continue;
        }
        let text = |c: usize| row.get(c).map_or("", |s| s.trim());
        let at = text(lon).parse().ok().zip(text(lat).parse().ok());
        let at = at.and_then(|(x, y)| place(x, y));
        let of = |i: usize| cols[i].map_or("", text).to_owned();
        let (Some(at), false) = (at, text(number).is_empty()) else {
            bad += 1;
            continue;
        };
        each(Address {
            id: of(0),
            at,
            number: text(number).to_owned(),
            street: of(1),
            unit: of(2),
            city: of(3),
            district: of(4),
            region: of(5),
            postcode: of(6),
        });
    }
    Ok(bad)
}

/// One record by RFC 4180; `false` at the end of the file.
pub(crate) fn csv_row(r: &mut dyn BufRead, row: &mut Vec<String>) -> Result<bool> {
    row.clear();
    let mut raw = Vec::new();
    // A quoted field may contain line breaks: a record ends at a line end
    // with an even number of quotes before it.
    loop {
        let left = (MAX_RECORD - raw.len()) as u64 + 1;
        let n = (&mut *r).take(left).read_until(b'\n', &mut raw)?;
        if raw.len() > MAX_RECORD {
            return Err(AddressError::Format("a record is too long"));
        }
        let closed = raw.iter().filter(|b| **b == b'"').count() % 2 == 0;
        if n == 0 || closed {
            if raw.is_empty() {
                return Ok(false);
            }
            if !closed {
                return Err(AddressError::Format("an open quote"));
            }
            break;
        }
    }
    let line = String::from_utf8(raw).map_err(|_| AddressError::Format("not UTF-8"))?;
    let line = line.trim_end_matches(['\n', '\r']);
    let (mut field, mut quoted) = (String::new(), false);
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                field.push('"');
            }
            '"' => quoted = !quoted,
            ',' if !quoted => row.push(std::mem::take(&mut field)),
            _ => field.push(c),
        }
    }
    row.push(field);
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn all(name: &str, body: &[u8]) -> Result<(Vec<Address>, u64)> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        std::fs::write(&path, body).unwrap();
        let mut out = Vec::new();
        let bad = read(&path, |a| out.push(a))?;
        Ok((out, bad))
    }

    const LINES: &str = concat!(
        r#"{"type":"Feature","properties":{"hash":"cd4c","number":"388","street":"КОЙКЕЛЬДЫ БАТЫРА","unit":"","city":"","district":"ТАРАЗ","region":"ЖАМБЫЛСКАЯ","postcode":"","id":""},"geometry":{"type":"Point","coordinates":[71.3748753,42.8766938]}}"#,
        "\n",
        r#"{"type":"Feature","properties":{"number":"","street":"X"},"geometry":{"type":"Point","coordinates":[71.3,42.8]}}"#,
        "\n",
        r#"{"type":"Feature","properties":{"number":"1","street":"X"},"geometry":null}"#,
        "\n"
    );

    #[test]
    fn lines_of_geojson_plain_and_packed() {
        let (list, bad) = all("a.geojson", LINES.as_bytes()).unwrap();
        assert_eq!((list.len(), bad), (1, 2));
        assert_eq!(list[0].street, "КОЙКЕЛЬДЫ БАТЫРА");
        assert_eq!(list[0].district, "ТАРАЗ");
        assert_eq!(list[0].at, Coord::from_degrees(71.3748753, 42.8766938));
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(LINES.as_bytes()).unwrap();
        let gz = gz.finish().unwrap();
        assert_eq!(all("a.geojson.gz", &gz).unwrap().0, list);
        assert!(all("cut.geojson.gz", &gz[..gz.len() / 2]).is_err());
        assert!(all("cut.geojson", &LINES.as_bytes()[..100]).is_err());
    }

    #[test]
    fn csv_with_quotes() {
        let csv = "LON,LAT,NUMBER,STREET,UNIT,CITY,DISTRICT,REGION,POSTCODE,ID,HASH\r\n\
            -122.8289,45.4334,14824,\"SW \"\"OLD\"\" RD, NORTH\",# 101,,,,97007,,ba9f\r\n\
            0,0,1,NOWHERE,,,,,,,x\n\
            200,45,1,FAR,,,,,,,y\n\
            -122.8,45.4,7,\"TWO\nLINES\",,,,,,,z";
        let (list, bad) = all("a.csv", csv.as_bytes()).unwrap();
        assert_eq!((list.len(), bad), (2, 2));
        assert_eq!(list[0].street, "SW \"OLD\" RD, NORTH");
        assert_eq!(
            (list[0].postcode.as_str(), list[0].id.as_str()),
            ("97007", "ba9f")
        );
        assert_eq!(list[1].street, "TWO\nLINES");
    }

    #[test]
    fn foreign_and_damaged_files_are_refused() {
        for bad in [
            &b""[..],
            b"a,b,c\n1,2,3\n",
            b"LON,LAT,NUMBER\n1,2,\"open\n",
            b"LON,LAT,NUMBER\n1,2,\xff\xfe\n",
            b"{\"type\":\"FeatureCollection\"}\n",
            b"PK\x03\x04garbage",
        ] {
            assert!(all("x", bad).is_err(), "{bad:?}");
        }
        let long = [b"{".to_vec(), vec![b' '; MAX_RECORD + 5]].concat();
        assert!(all("x", &long).is_err());
    }
}
