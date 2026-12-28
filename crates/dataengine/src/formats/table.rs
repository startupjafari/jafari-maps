//! CSV: the separator and the encoding are found out.

use super::geometry::Geo;
use super::{Each, FormatError, to_utf8};
use serde_json::{Map, Value};

/// Bytes of all names of columns.
const HEAD: usize = 100_000;

fn separator(text: &str) -> u8 {
    let (mut counts, mut quoted) = ([0; 4], false);
    const KNOWN: [u8; 4] = *b",;\t|";
    for b in text.bytes() {
        match b {
            b'"' => quoted = !quoted,
            b'\n' if !quoted => break,
            _ if !quoted => {
                if let Some(i) = KNOWN.iter().position(|k| *k == b) {
                    counts[i] += 1;
                }
            }
            _ => {}
        }
    }
    let best = (0..4).rev().max_by_key(|i| counts[*i]).unwrap_or(0);
    KNOWN[best]
}

fn reader(text: &str) -> Result<(csv::Reader<&[u8]>, csv::StringRecord), FormatError> {
    let text = text.trim_start_matches(['\r', '\n', '\u{feff}']);
    let mut r = csv::ReaderBuilder::new()
        .delimiter(separator(text))
        .has_headers(false)
        .flexible(true)
        .from_reader(text.as_bytes());
    let mut head = csv::StringRecord::new();
    match r.read_record(&mut head) {
        // The names are copied into every record.
        Ok(true) if head.as_slice().len() > HEAD => Err(FormatError::TooLarge),
        Ok(true) => Ok((r, head)),
        Ok(false) => Err(FormatError::NoRecords),
        Err(e) => Err(syntax(&e)),
    }
}

fn syntax(e: &csv::Error) -> FormatError {
    FormatError::Syntax {
        format: "CSV",
        at: e.position().map_or(0, csv::Position::line),
    }
}

pub fn columns(data: &[u8]) -> Result<Vec<String>, FormatError> {
    let text = to_utf8(data);
    let (_, head) = reader(&text)?;
    Ok(head.iter().map(|h| h.trim().to_owned()).collect())
}

/// A table with a head only has no records, which is not an error.
pub fn records(data: &[u8], each: Each) -> Result<(), FormatError> {
    let text = to_utf8(data);
    let (mut r, head) = reader(&text)?;
    let mut row = csv::StringRecord::new();
    while r.read_record(&mut row).map_err(|e| syntax(&e))? {
        if row.iter().all(|f| f.trim().is_empty()) {
            continue;
        }
        let mut record = Map::new();
        for (k, v) in head.iter().zip(&row) {
            // Of two columns with one name the first counts.
            let v = || Value::String(v.trim().to_owned());
            record.entry(k.trim()).or_insert_with(v);
        }
        if !each(Value::Object(record), Geo::None)? {
            break;
        }
    }
    Ok(())
}
