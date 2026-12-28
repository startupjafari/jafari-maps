//! XML. An element becomes a value: `{"@attribute": …, "child": …, "#text": …}`,
//! a repeated child a list, an element with only a text that text. Entities
//! are never defined or loaded, only the five of XML itself are known.

use super::geometry::{self, Geo};
use super::record::local;
use super::{Each, FormatError, Limits, to_utf8};
use quick_xml::XmlVersion;
use quick_xml::escape::resolve_xml_entity;
use quick_xml::events::{BytesStart, Event};
use serde_json::{Map, Value};
use std::collections::HashMap;

/// Gets the name of an element and what is in it; `false` ends the reading.
pub(super) type EachElement<'a> =
    &'a mut dyn FnMut(&str, Map<String, Value>) -> Result<bool, FormatError>;

/// Of one name: names are copied for every element.
const NAME: usize = 256;
/// Of one element with all its parts: `<a/>` takes many times its four bytes.
const MEMORY: usize = 256 << 20;

struct Node {
    name: String,
    map: Map<String, Value>,
    text: String,
}

impl Node {
    fn value(mut self) -> Value {
        let text = self.text.trim();
        if self.map.is_empty() {
            return Value::String(text.to_owned());
        }
        if !text.is_empty() {
            let text = Value::String(text.to_owned());
            self.map.insert("#text".into(), text);
        }
        Value::Object(self.map)
    }
}

fn put(map: &mut Map<String, Value>, name: String, v: Value) {
    match map.get_mut(&name) {
        None => _ = map.insert(name, v),
        Some(Value::Array(l)) => l.push(v),
        Some(old) => *old = Value::Array(vec![old.take(), v]),
    }
}

/// Reads elements for which `wanted` says so by the names from the root to
/// them, and gives each as a whole. Elements inside a wanted one are its parts.
pub(super) fn elements(
    text: &str,
    limits: &Limits,
    wanted: &mut dyn FnMut(&[String]) -> bool,
    each: EachElement,
) -> Result<(), FormatError> {
    let bad = |at: usize| FormatError::Syntax {
        format: "XML",
        at: text.as_bytes()[..at.min(text.len())]
            .iter()
            .filter(|b| **b == b'\n')
            .count() as u64
            + 1,
    };
    let mut r = quick_xml::Reader::from_str(text);
    let mut path: Vec<String> = Vec::new();
    let mut open: Vec<Node> = Vec::new();
    let (mut roots, mut weight) = (0, 0);
    loop {
        let at = r.buffer_position() as usize;
        let event = r.read_event().map_err(|_| bad(at))?;
        match event {
            Event::Start(ref e) | Event::Empty(ref e) => {
                if path.len() >= limits.depth || e.name().as_ref().len() > NAME {
                    return Err(FormatError::TooLarge);
                }
                roots += usize::from(path.is_empty());
                path.push(e.name().as_ref().to_owned());
                if open.is_empty() {
                    weight = 0;
                }
                if !open.is_empty() || wanted(&path) {
                    weight += 100 + e.len();
                    open.push(start(e).ok_or_else(|| bad(at))?);
                }
                if matches!(event, Event::Empty(_)) {
                    path.pop();
                    if !close(&mut open, &mut weight, each)? {
                        return Ok(());
                    }
                }
            }
            Event::End(_) => {
                path.pop();
                if !close(&mut open, &mut weight, each)? {
                    return Ok(());
                }
            }
            Event::Text(t) => {
                if let Some(n) = open.last_mut() {
                    n.text.push_str(&t.xml_content(XmlVersion::Implicit1_0));
                } else if path.is_empty() && !t.trim().is_empty() {
                    return Err(bad(at)); // not XML at all
                }
            }
            Event::CData(t) => {
                if let Some(n) = open.last_mut() {
                    n.text.push_str(&t);
                }
            }
            Event::GeneralRef(e) => {
                let c = e.resolve_char_ref().map_err(|_| bad(at))?;
                if let Some(n) = open.last_mut() {
                    match (c, resolve_xml_entity(&e)) {
                        (Some(c), _) => n.text.push(c),
                        (_, Some(s)) => n.text.push_str(s),
                        // Of HTML or defined in the document: left as it is.
                        _ => n.text.extend(["&", &*e, ";"]),
                    }
                }
            }
            Event::DocType(d) if d.contains("<!ENTITY") => return Err(bad(at)),
            Event::Eof if !path.is_empty() || roots == 0 => return Err(bad(at)),
            Event::Eof => return Ok(()),
            _ => {}
        }
    }
}

fn start(e: &BytesStart) -> Option<Node> {
    let mut map = Map::new();
    // The check for repeated names compares each with each.
    for a in e.attributes().with_checks(false) {
        let a = a.ok()?;
        let name: &str = a.key.as_ref();
        if name == "xmlns" || name.starts_with("xmlns:") {
            continue;
        }
        // An unknown entity is not a reason to lose the document.
        let value = match a.normalized_value(XmlVersion::Implicit1_0) {
            Ok(v) => v.into_owned(),
            Err(_) => a.value.to_string(),
        };
        map.insert(format!("@{name}"), Value::String(value));
    }
    Some(Node {
        name: e.name().as_ref().to_owned(),
        map,
        text: String::new(),
    })
}

fn close(open: &mut Vec<Node>, weight: &mut usize, each: EachElement) -> Result<bool, FormatError> {
    let Some(n) = open.pop() else {
        return Ok(true);
    };
    // The smallest map takes as much.
    *weight += if n.map.is_empty() { 0 } else { 650 };
    if *weight > MEMORY {
        return Err(FormatError::TooLarge);
    }
    let name = n.name.clone();
    let v = n.value();
    if let Some(parent) = open.last_mut() {
        put(&mut parent.map, name, v);
        return Ok(true);
    }
    let map = match v {
        Value::Object(o) => o,
        v => Map::from_iter([("#text".to_owned(), v)]),
    };
    each(&name, map)
}

pub fn records(
    data: &[u8],
    list: Option<&str>,
    limits: &Limits,
    each: Each,
) -> Result<(), FormatError> {
    let text = to_utf8(data);
    let names: Vec<&str> = list.map_or_else(Vec::new, |l| l.trim().split('.').collect());
    let same =
        |name: &str, want: &str| name == want || (!want.contains(':') && local(name) == want);
    let mut found = false;
    let mut root = String::new();
    elements(
        &text,
        limits,
        &mut |path| {
            root.clone_from(&path[0]);
            if names.is_empty() {
                // RSS and Atom.
                return matches!(local(&path[path.len() - 1]), "item" | "entry");
            }
            path.len() >= names.len()
                && path[path.len() - names.len()..]
                    .iter()
                    .zip(&names)
                    .all(|(a, b)| same(a, b))
        },
        &mut |_, map| {
            found = true;
            each(Value::Object(map), Geo::None)
        },
    )?;
    if found {
        return Ok(());
    }
    if let Some(e) = service_error(data) {
        return Err(e);
    }
    // A feed may be empty; that the name of the element is right cannot be
    // known then, but its parents can be seen.
    if matches!(local(&root), "rss" | "feed" | "RDF") {
        return Ok(());
    }
    Err(FormatError::NoRecords)
}

/// Elements that are repeated and have parts, the most frequent first.
pub fn lists(data: &[u8], limits: &Limits) -> Vec<String> {
    const PATHS: usize = 2000;
    let text = to_utf8(data);
    let mut counts: HashMap<String, usize> = HashMap::new();
    // Never wanted, only counted; what was counted before damage is of use.
    let _ = elements(
        &text,
        limits,
        &mut |path| {
            if path.len() > 1 {
                // A parent with children is what has parts.
                let parent = path[..path.len() - 1].join(".");
                for (path, n) in [(format!("{parent}/"), 0), (path.join("."), 1)] {
                    if counts.len() < PATHS || counts.contains_key(&path) {
                        *counts.entry(path).or_default() += n;
                    }
                }
            }
            false
        },
        &mut |_, _| Ok(true),
    );
    let mut found: Vec<(usize, String)> = counts
        .iter()
        .filter(|(p, n)| **n > 1 && counts.contains_key(&format!("{p}/")))
        .map(|(p, n)| (*n, p.clone()))
        .collect();
    // Lists inside records of another list are not records.
    let outer: Vec<String> = found.iter().map(|(_, p)| format!("{p}.")).collect();
    found.retain(|(_, p)| !outer.iter().any(|o| p.starts_with(o)));
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    found.into_iter().map(|(_, p)| p).collect()
}

pub fn kml(data: &[u8], limits: &Limits, each: Each) -> Result<(), FormatError> {
    let text = to_utf8(data);
    let mut root = String::new();
    elements(
        &text,
        limits,
        &mut |path| {
            root.clone_from(&path[0]);
            local(&path[path.len() - 1]) == "Placemark"
        },
        &mut |_, mut map| {
            let own = geometry::kml(&map, limits.vertices).into();
            for (k, v) in extended(&map) {
                map.entry(k).or_insert(v);
            }
            each(Value::Object(map), own)
        },
    )?;
    if ["kml", "Document", "Folder", "Placemark"].contains(&local(&root)) {
        Ok(())
    } else {
        Err(FormatError::NoRecords)
    }
}

/// `ExtendedData` as plain fields: both ways to write it.
fn extended(placemark: &Map<String, Value>) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    let mut add = |o: &Map<String, Value>, v: Option<&Value>| {
        let v = v.and_then(super::record::text);
        if let (Some(Value::String(name)), Some(v)) = (o.get("@name"), v) {
            out.push((name.clone(), Value::String(v)));
        }
    };
    let ext = geometry::children(placemark, "ExtendedData").filter_map(Value::as_object);
    for ext in ext {
        for d in geometry::children(ext, "Data").filter_map(Value::as_object) {
            add(d, geometry::children(d, "value").next());
        }
        for s in geometry::children(ext, "SchemaData").filter_map(Value::as_object) {
            for d in geometry::children(s, "SimpleData") {
                if let Some(o) = d.as_object() {
                    add(o, Some(d));
                }
            }
        }
    }
    out
}

/// Waypoints, tracks and routes; `kind` tells which: `wpt`, `trk`, `rte`.
pub fn gpx(data: &[u8], limits: &Limits, each: Each) -> Result<(), FormatError> {
    let text = to_utf8(data);
    let mut root = String::new();
    elements(
        &text,
        limits,
        &mut |path| {
            root.clone_from(&path[0]);
            path.len() == 2 && matches!(local(&path[1]), "wpt" | "trk" | "rte")
        },
        &mut |name, mut map| {
            let kind = local(name).to_owned();
            let own = gpx_shape(&kind, &map, limits.vertices).into();
            // The points themselves are in the geometry.
            map.remove("trkseg");
            map.remove("rtept");
            map.insert("kind".into(), kind.into());
            each(Value::Object(map), own)
        },
    )?;
    if local(&root) == "gpx" {
        Ok(())
    } else {
        Err(FormatError::NoRecords)
    }
}

fn gpx_shape(
    kind: &str,
    o: &Map<String, Value>,
    max: usize,
) -> Result<Option<crate::model::Shape>, &'static str> {
    use crate::model::Shape;
    let at = |p: &Map<String, Value>| {
        let n = |k: &str| p.get(k).and_then(super::record::number);
        let (lon, lat) = n("@lon").zip(n("@lat")).ok_or("bad_coordinates")?;
        geometry::position(lon, lat)
    };
    let line = |o: &Map<String, Value>, name: &str| {
        let points = geometry::children(o, name).filter_map(Value::as_object);
        points.map(at).collect::<Result<Vec<_>, _>>()
    };
    let mut lines = match kind {
        "wpt" => return at(o).map(|p| Some(Shape::Point(p))),
        "rte" => vec![line(o, "rtept")?],
        _ => geometry::children(o, "trkseg")
            .filter_map(Value::as_object)
            .map(|s| line(s, "trkpt"))
            .collect::<Result<_, _>>()?,
    };
    // A device that lost the signal leaves segments of one point.
    lines.retain(|l| l.len() > 1);
    if lines.iter().map(Vec::len).sum::<usize>() > max {
        return Err("too_many_vertices");
    }
    Ok(match lines.len() {
        0 => None,
        1 => Some(Shape::LineString(lines.remove(0))),
        _ => Some(Shape::MultiLineString(lines)),
    })
}

/// Letters and digits only: a longer text could repeat the request, and the
/// key in it.
pub(super) fn plain_code(s: &str) -> String {
    let ok = |c: &char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.');
    let code: String = s.chars().take_while(ok).take(60).collect();
    if code.is_empty() {
        "unknown".into()
    } else {
        code
    }
}

/// The error report of an OGC service, if the document is one.
pub(super) fn service_error(data: &[u8]) -> Option<FormatError> {
    let data = &data[..data.len().min(100_000)];
    if !matches!(
        data.trim_ascii_start().first(),
        Some(b'<' | 0xef | 0xff | 0xfe)
    ) {
        return None;
    }
    let text = to_utf8(data);
    let (mut report, mut code) = (false, None);
    let _ = elements(
        &text,
        &Limits::default(),
        &mut |path| {
            report = matches!(
                local(&path[0]),
                "ServiceExceptionReport" | "ExceptionReport"
            );
            report && path.len() == 2
        },
        &mut |_, map| {
            let found = map
                .get("@code")
                .or(map.get("@exceptionCode"))
                .and_then(super::record::text);
            code = Some(plain_code(&found.unwrap_or_default()));
            Ok(false)
        },
    );
    report.then(|| FormatError::Service(code.unwrap_or_else(|| "unknown".into())))
}
