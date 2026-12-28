//! Web Feature Service: requests, and features as GML 2 and 3 or GeoJSON.

use super::geometry;
use super::record::local;
use super::xml::{elements, service_error};
use super::{Each, FormatError, Limits, to_utf8, with_params};
use serde_json::Value;

/// `GetFeature` for a part of a layer. `start` counts features. Versions 1.0.0
/// and 1.1.0 know no paging by the standard, most servers do it anyway.
#[derive(Clone, Copy, Debug)]
pub struct GetFeature<'a> {
    /// `1.0.0`, `1.1.0` or `2.0.0`.
    pub version: &'a str,
    pub layer: &'a str,
    /// West, south, east, north.
    pub bbox: Option<[f64; 4]>,
    pub start: u64,
    pub count: u64,
    pub geojson: bool,
}

pub fn feature_url(base: &str, f: &GetFeature) -> String {
    let two = f.version.starts_with('2');
    let first = f.version.starts_with("1.0");
    // The URN makes the order of the axes certain: latitude first.
    let urn = "urn:ogc:def:crs:EPSG::4326";
    let (start, count) = (f.start.to_string(), f.count.to_string());
    let bbox = f.bbox.map(|[w, s, e, n]| {
        if first {
            format!("{w},{s},{e},{n}")
        } else {
            format!("{s},{w},{n},{e},{urn}")
        }
    });
    let mut set = vec![
        ("service", "WFS"),
        ("request", "GetFeature"),
        ("version", f.version),
        (if two { "typeNames" } else { "typeName" }, f.layer),
        (
            "srsName",
            if first || f.geojson { "EPSG:4326" } else { urn },
        ),
        ("startIndex", &start),
        (if two { "count" } else { "maxFeatures" }, &count),
    ];
    if let Some(b) = &bbox {
        set.push(("bbox", b));
    }
    if f.geojson {
        set.push(("outputFormat", "application/json"));
    }
    with_params(base, &set)
}

/// Features of a GML collection. The answer may name the reference system
/// only once, in the bounds of the whole collection.
pub(super) fn records(data: &[u8], limits: &Limits, each: Each) -> Result<(), FormatError> {
    if let Some(e) = service_error(data) {
        return Err(e);
    }
    let text = to_utf8(data);
    let member = |name: &str| {
        matches!(
            local(name),
            "member" | "members" | "featureMember" | "featureMembers"
        )
    };
    let head = ["member", "featureMember"]
        .iter()
        .filter_map(|m| text.find(&format!("{m}>")).or(text.find(&format!("{m}s>"))))
        .min();
    let srs = head.and_then(|end| {
        let (_, rest) = text[..end].split_once("srsName=")?;
        let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        rest[1..].split_once(quote).map(|(srs, _)| srs.to_owned())
    });
    let mut root = String::new();
    elements(
        &text,
        limits,
        &mut |path| {
            root.clone_from(&path[0]);
            path.len() > 2
                && member(&path[path.len() - 2])
                && !path[path.len() - 1].ends_with("FeatureCollection")
        },
        &mut |_, map| {
            let own = geometry::gml(&map, srs.as_deref(), limits.vertices).into();
            each(Value::Object(map), own)
        },
    )?;
    if local(&root).ends_with("FeatureCollection") {
        Ok(())
    } else {
        Err(FormatError::NoRecords)
    }
}
