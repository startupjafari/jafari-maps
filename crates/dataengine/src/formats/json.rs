//! JSON and GeoJSON, a record at a time: the whole answer as values would
//! take many times its size.

use super::geometry::{self, Geo};
use super::{Each, FormatError, Limits, to_utf8};
use serde::de::{
    DeserializeSeed, Deserializer, Error as _, IgnoredAny, MapAccess, SeqAccess, Visitor,
};
use serde_json::value::RawValue;
use serde_json::{Map, Value};
use std::fmt;

/// `{"":0}` of a few bytes takes hundreds of them as a value, so a record is
/// weighed as a text first. A shape with all its vertices is under 100 MB.
const MEMORY: usize = 256 << 20;

/// About as much memory as the values of a text need.
fn weight(text: &str) -> usize {
    let of = |b| match b {
        b'{' => 650,
        b'[' => 130,
        b',' => 32,
        _ => 1,
    };
    text.bytes().map(of).sum()
}

fn parse<E: serde::de::Error>(raw: &RawValue, left: &mut usize) -> Result<Value, E> {
    let rest = left.checked_sub(weight(raw.get()));
    *left = rest.ok_or_else(|| E::custom(HEAVY))?;
    serde_json::from_str(raw.get()).map_err(E::custom)
}

/// Told from other errors of the parser by this text.
const HEAVY: &str = "a record is too large";

/// Hands records over and remembers why the reading was ended.
struct Sink<'a> {
    each: &'a mut dyn FnMut(Value) -> Result<bool, FormatError>,
    /// The list was there, even if empty.
    found: bool,
    ended: Option<Result<(), FormatError>>,
}

impl Sink<'_> {
    fn give<E: serde::de::Error>(&mut self, v: Value) -> Result<(), E> {
        self.ended = match (self.each)(v) {
            Ok(true) => return Ok(()),
            Ok(false) => Some(Ok(())),
            Err(e) => Some(Err(e)),
        };
        Err(E::custom("ended"))
    }
}

/// Goes down to the list and streams it.
struct Walk<'a, 'b> {
    path: &'a [&'a str],
    sink: &'a mut Sink<'b>,
}

impl<'de> DeserializeSeed<'de> for Walk<'_, '_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_any(self)
    }
}

macro_rules! scalars {
    ($($name:ident $type:ty),*) => {
        $(fn $name<E>(self, _: $type) -> Result<(), E> { Ok(()) })*
    };
}

impl<'de> Visitor<'de> for Walk<'_, '_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("records")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        let Some((first, rest)) = self.path.split_first() else {
            // One record that is not in a list.
            let mut record = Map::new();
            let mut left = MEMORY;
            while let Some((k, v)) = map.next_entry::<String, &RawValue>()? {
                record.insert(k, parse(v, &mut left)?);
            }
            self.sink.found = true;
            return self.sink.give(Value::Object(record));
        };
        while let Some(k) = map.next_key::<String>()? {
            if k == *first {
                map.next_value_seed(Walk {
                    path: rest,
                    sink: self.sink,
                })?;
            } else {
                map.next_value::<IgnoredAny>()?;
            }
        }
        Ok(())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        let Some((first, rest)) = self.path.split_first() else {
            self.sink.found = true;
            while let Some(v) = seq.next_element::<&RawValue>()? {
                self.sink.give(parse(v, &mut { MEMORY })?)?;
            }
            return Ok(());
        };
        let wanted: Option<usize> = first.parse().ok();
        let mut i = 0;
        loop {
            let more = if Some(i) == wanted {
                seq.next_element_seed(Walk {
                    path: rest,
                    sink: &mut *self.sink,
                })?
                .is_some()
            } else {
                seq.next_element::<IgnoredAny>()?.is_some()
            };
            if !more {
                return Ok(());
            }
            i += 1;
        }
    }

    fn visit_unit<E>(self) -> Result<(), E> {
        // `"items": null` is how some write an empty list.
        self.sink.found |= self.path.is_empty();
        Ok(())
    }

    scalars!(visit_bool bool, visit_i64 i64, visit_u64 u64, visit_f64 f64, visit_str &str);
}

fn syntax(e: &serde_json::Error) -> FormatError {
    if e.to_string().starts_with(HEAVY) {
        return FormatError::TooLarge;
    }
    FormatError::Syntax {
        format: "JSON",
        at: e.line() as u64,
    }
}

/// Runs over all values of the text: there may be one on every line.
fn stream(
    text: &str,
    sink: &mut Sink,
    mut one: impl FnMut(
        &mut serde_json::Deserializer<serde_json::de::StrRead>,
        &mut Sink,
    ) -> serde_json::Result<()>,
) -> Result<(), FormatError> {
    let mut d = serde_json::Deserializer::from_str(text);
    loop {
        if let Err(e) = one(&mut d, sink) {
            return match sink.ended.take() {
                Some(end) => end,
                None => Err(syntax(&e)),
            };
        }
        if d.end().is_ok() {
            return Ok(());
        }
    }
}

pub fn records(data: &[u8], list: Option<&str>, each: Each) -> Result<(), FormatError> {
    let path: Vec<&str> = list.map_or_else(Vec::new, |l| l.trim().split('.').collect());
    let text = to_utf8(data);
    let mut give = |v| each(v, Geo::None);
    let mut sink = Sink {
        each: &mut give,
        found: false,
        ended: None,
    };
    stream(&text, &mut sink, |d, sink| {
        Walk { path: &path, sink }.deserialize(d)
    })?;
    if sink.found {
        Ok(())
    } else {
        Err(FormatError::NoRecords)
    }
}

/// The top of a GeoJSON text; everything but `features` is small.
struct Top<'a, 'b> {
    sink: &'a mut Sink<'b>,
    rest: &'a mut Map<String, Value>,
}

impl<'de> DeserializeSeed<'de> for Top<'_, '_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Top<'_, '_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("GeoJSON")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        let mut left = MEMORY;
        while let Some(k) = map.next_key::<String>()? {
            if k == "features" {
                map.next_value_seed(Walk {
                    path: &[],
                    sink: &mut *self.sink,
                })?;
            } else {
                self.rest.insert(k, parse(map.next_value()?, &mut left)?);
            }
        }
        Ok(())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<(), A::Error> {
        Walk {
            path: &[],
            sink: self.sink,
        }
        .visit_seq(seq)
    }
}

pub fn features(
    data: &[u8],
    list: Option<&str>,
    limits: &Limits,
    each: Each,
) -> Result<(), FormatError> {
    let mut give = |v: Value| {
        let own = match (v.get("geometry"), v.get("type").and_then(Value::as_str)) {
            (Some(g), _) => geometry::geojson(g, limits.vertices).into(),
            (None, Some("Feature")) => Geo::None,
            // A geometry by itself.
            (None, Some(_)) => geometry::geojson(&v, limits.vertices).into(),
            (None, None) => Geo::Bad("bad_geometry"),
        };
        each(v, own)
    };
    if let Some(list) = list {
        return records(data, Some(list), &mut |v, _| give(v));
    }
    let text = to_utf8(data);
    let mut sink = Sink {
        each: &mut give,
        found: false,
        ended: None,
    };
    let mut service = None;
    stream(&text, &mut sink, |d, sink| {
        let (mut rest, before) = (Map::new(), sink.found);
        sink.found = false;
        Top {
            sink,
            rest: &mut rest,
        }
        .deserialize(d)?;
        let ended = |sink: &mut Sink, e| {
            sink.ended = Some(Err(e));
            Err(serde_json::Error::custom("ended"))
        };
        // From before RFC 7946; today it is always WGS 84.
        let crs = rest.get("crs").and_then(|c| c.pointer("/properties/name"));
        if let Some(name) = crs.and_then(Value::as_str)
            && !["CRS84", "4326"].iter().any(|k| name.ends_with(k))
        {
            return ended(sink, FormatError::Crs);
        }
        if !sink.found {
            match rest.get("type").and_then(Value::as_str) {
                // Without `features` it was cut or is something else.
                Some("FeatureCollection") | None => {
                    let error = rest.get("exceptions").or(rest.get("error"));
                    if let Some(e) = error {
                        service = Some(code(e.pointer("/0/code").or(e.get("code"))));
                    }
                }
                Some(_) => {
                    sink.found = true;
                    return sink.give(Value::Object(rest));
                }
            }
        }
        sink.found |= before;
        Ok(())
    })?;
    match (sink.found, service) {
        (true, _) => Ok(()),
        (_, Some(code)) => Err(FormatError::Service(code)),
        _ => Err(FormatError::NoRecords),
    }
}

fn code(v: Option<&Value>) -> String {
    super::xml::plain_code(&v.and_then(super::record::text).unwrap_or_default())
}

/// Paths of lists of objects, the longest first. A list inside records of
/// another one is not a list of records.
pub fn lists(data: &[u8]) -> Vec<String> {
    let text = to_utf8(data);
    // Of a very large answer the paths have to be written by hand.
    if weight(&text) > MEMORY {
        return Vec::new();
    }
    let Ok(v) = serde_json::from_str::<Value>(&text) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    search(&v, "", 0, &mut found);
    found.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
    found
        .into_iter()
        .map(|(_, p)| p)
        .filter(|p| !p.is_empty())
        .collect()
}

fn search(v: &Value, path: &str, depth: usize, found: &mut Vec<(usize, String)>) {
    if depth > 6 || found.len() > 100 {
        return;
    }
    match v {
        Value::Array(l) if l.iter().any(Value::is_object) => found.push((l.len(), path.into())),
        Value::Object(o) => {
            for (k, v) in o.iter().filter(|(k, _)| !k.is_empty() && !k.contains('.')) {
                let next = if path.is_empty() {
                    k.clone()
                } else {
                    format!("{path}.{k}")
                };
                search(v, &next, depth + 1, found);
            }
        }
        _ => {}
    }
}
