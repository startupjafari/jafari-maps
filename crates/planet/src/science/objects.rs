//! What is known of the named places: `objects.json`, see `docs/MOON.md`.
//!
//! Heights and depths are computed here out of the relief and say so. What
//! cannot be found is not written.

use super::Stock;
use crate::missions;
use crate::names::Name;
use crate::read::{Raster, Reader};
use anyhow::{Context, Result, ensure};
use geocore::Body;
use geosource::registry;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::f64::consts::TAU;

const PHOTOS: &str = include_str!("../../data/photos.json");

/// Pictures of `objects.json`: a dataset keeps them as `photo-<name>`.
pub const PICTURES: [(&str, &[u8]); 6] = [
    (
        "aristarchus-s71-44666.webp",
        include_bytes!("../../data/photos/aristarchus-s71-44666.webp"),
    ),
    (
        "copernicus-as12-47-6876.webp",
        include_bytes!("../../data/photos/copernicus-as12-47-6876.webp"),
    ),
    (
        "goclenius-as08-13-2225.webp",
        include_bytes!("../../data/photos/goclenius-as08-13-2225.webp"),
    ),
    (
        "rima-hadley-s71-44671.webp",
        include_bytes!("../../data/photos/rima-hadley-s71-44671.webp"),
    ),
    (
        "theophilus-as11-42-6237.webp",
        include_bytes!("../../data/photos/theophilus-as11-42-6237.webp"),
    ),
    (
        "tsiolkovskiy-s71-44670.webp",
        include_bytes!("../../data/photos/tsiolkovskiy-s71-44670.webp"),
    ),
];

/// A crater smaller than this many samples of the relief is not measured.
const SAMPLES: f64 = 10.0;
/// Rings of the largest basins are not one rim.
const LARGEST_M: f64 = 300_000.0;
/// What the instrument sees at once, metres. A smaller object has no number of
/// its own in the maps: its cell tells of the ground around it.
const IRON_M: f64 = 45_000.0;
const TITANIUM_M: f64 = 150_000.0;

#[derive(Debug, Deserialize)]
struct Photo {
    /// Name of the IAU.
    object: String,
    file: String,
    nasa_id: String,
    caption: Value,
}

/// A map with where it comes from.
pub struct Known {
    pub raster: Raster,
    source: Value,
    /// Metres between the samples.
    step: f64,
}

impl Known {
    pub(super) fn new(raster: Raster, stock: &Stock) -> Result<Self> {
        let p = stock.product;
        let s = p.source().context("a product without a source")?;
        let source = json!({
            "id": s.id, "product": p.files[0].name, "url": p.files[0].url,
            "license": s.license, "attribution": s.attribution,
        });
        Ok(Self {
            raster,
            source,
            step: p.resolution_m.context("a product without a step")?,
        })
    }
}

/// Maps that objects are looked up on.
#[derive(Default)]
pub struct Maps {
    /// The finest one first.
    pub heights: Vec<Known>,
    pub geology: Option<Known>,
    pub iron: Option<Known>,
    pub titanium: Option<Known>,
}

/// The rim and the floor of a crater, metres above the sphere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bowl {
    pub rim: f64,
    pub floor: f64,
}

/// The rim is the median of the highest points in 72 directions between 0.8
/// and 1.2 radii, the floor the lowest tenth within 0.6 radii. `None`: no rim
/// above a floor, or a part of the crater is unknown.
pub fn bowl(
    height: &mut dyn FnMut(f64, f64) -> Result<Option<f64>>,
    centre: (f64, f64),
    diameter_m: f64,
    body: &Body,
) -> Result<Option<Bowl>> {
    let r = diameter_m / 2.0;
    let mut at = |turn: f64, part: f64| {
        let p = missions::ahead(body, centre, turn * 360.0, r * part);
        height(p.0, p.1)
    };
    let mut rim = Vec::new();
    for a in 0..72 {
        let mut top: Option<f64> = None;
        for i in 0..=16 {
            let Some(h) = at(f64::from(a) / 72.0, 0.8 + 0.025 * f64::from(i))? else {
                return Ok(None);
            };
            top = Some(top.map_or(h, |t| t.max(h)));
        }
        rim.extend(top);
    }
    let mut floor = Vec::new();
    // Rings with samples in proportion to their length: equal shares of area.
    for ring in 1..=8 {
        for a in 0..ring * 6 {
            let turn = f64::from(a) / f64::from(ring * 6);
            let Some(h) = at(turn, 0.6 * f64::from(ring) / 8.0)? else {
                return Ok(None);
            };
            floor.push(h);
        }
    }
    rim.sort_by(f64::total_cmp);
    floor.sort_by(f64::total_cmp);
    let b = Bowl {
        rim: rim[rim.len() / 2],
        floor: floor[floor.len() / 10],
    };
    Ok((b.rim > b.floor).then_some(b))
}

/// Names of plains by the IAU: wide, and of one kind of ground.
fn plain(code: &str) -> bool {
    matches!(code, "ME" | "OC" | "LC" | "SI" | "PA" | "PL")
}

/// The mean of a map inside of a circle, every sample for an equal area.
/// `None`: more than half of it is unknown.
pub fn mean(
    value: &mut dyn FnMut(f64, f64) -> Result<f32>,
    centre: (f64, f64),
    radius_m: f64,
    body: &Body,
) -> Result<Option<f64>> {
    let (mut sum, mut known, mut all) = (0.0, 0, 0);
    for ring in 0..12 {
        let n = 3 * (2 * ring + 1);
        for a in 0..n {
            let out = (f64::from(ring) + 0.5) / 12.0;
            let turn = 360.0 * f64::from(a) / f64::from(n);
            let p = missions::ahead(body, centre, turn, radius_m * out);
            let v = value(p.0, p.1)?;
            all += 1;
            if !v.is_nan() {
                sum += f64::from(v);
                known += 1;
            }
        }
    }
    Ok((known * 2 >= all).then(|| sum / f64::from(known)))
}

/// Weight share of an element. The outline is known only of a crater; a plain
/// gets the number at its middle, and says so.
fn share(map: &Known, sees: f64, n: &Name, crater: bool, body: &Body) -> Result<Option<Value>> {
    let across = n.diameter_km * 1000.0;
    if across < sees || !(crater || plain(&n.code)) {
        return Ok(None);
    }
    let mut reader = map.raster.reader();
    let mut one = [0.0f32];
    let mut at = |lon: f64, lat: f64| {
        reader.sample(lon, lat, &mut one)?;
        Ok(one[0])
    };
    let (value, over, confidence) = if crater {
        let mean = mean(&mut at, (n.lon, n.lat), across / 2.0, body)?;
        (mean, "disc", "derived")
    } else {
        let v = Some(at(n.lon, n.lat)?).filter(|v| !v.is_nan());
        (v.map(f64::from), "centre", "measured")
    };
    Ok(value.map(|v| {
        let v = (v * 10.0).round() / 10.0;
        let mut v = fact(v, Some("wt%"), &map.source, confidence);
        v["over"] = json!(over);
        v["resolution_m"] = json!(map.step);
        v["footprint_m"] = json!(sees);
        v
    }))
}

/// The finest height of a place, with the number of its map.
fn height(
    maps: &mut [Reader<'_>],
    out: &mut [f32],
    lon: f64,
    lat: f64,
) -> Result<Option<(usize, f64)>> {
    for (n, m) in maps.iter_mut().enumerate() {
        m.sample(lon, lat, &mut out[..1])?;
        if !out[0].is_nan() {
            return Ok(Some((n, f64::from(out[0]))));
        }
    }
    Ok(None)
}

fn fact(value: impl Into<Value>, unit: Option<&str>, source: &Value, confidence: &str) -> Value {
    let mut v = json!({ "value": value.into(), "source": source, "confidence": confidence });
    if let Some(unit) = unit {
        v["unit"] = json!(unit);
    }
    v
}

/// Systems of the lunar time scale by the first letters of a unit.
fn age(unit: &str) -> Option<Value> {
    let (kk, ru, en) = match unit {
        u if u.starts_with("pN") => ("Нектарға дейінгі", "Донектарский", "Pre-Nectarian"),
        u if u.starts_with("EI") => (
            "Эратосфен–Имбрий",
            "Эратосфеновско-имбрийский",
            "Eratosthenian–Imbrian",
        ),
        u if u.starts_with("IN") => ("Имбрий–Нектар", "Имбрийско-нектарский", "Imbrian–Nectarian"),
        u if u.starts_with('C') => ("Коперник", "Коперниковский", "Copernican"),
        u if u.starts_with('E') => ("Эратосфен", "Эратосфеновский", "Eratosthenian"),
        u if u.starts_with('I') => ("Имбрий", "Имбрийский", "Imbrian"),
        u if u.starts_with('N') => ("Нектар", "Нектарский", "Nectarian"),
        _ => return None,
    };
    Some(json!({ "kk": kk, "ru": ru, "en": en }))
}

/// Everything of a list of names that the maps and the missions tell.
pub fn build(list: &[Name], maps: &Maps, sites: &Value, body: &Body) -> Result<Vec<Value>> {
    let units: HashMap<u16, Value> = super::class_names("geology")?
        .into_iter()
        .map(|(code, names)| Ok((code, serde_json::to_value(names)?)))
        .collect::<Result<_>>()?;
    let mut ground: Vec<Reader<'_>> = maps.heights.iter().map(|m| m.raster.reader()).collect();
    let bands = maps.heights.iter().map(|m| m.raster.bands);
    ensure!(bands.max().unwrap_or(1) == 1, "heights have one band");
    let mut rocks = maps.geology.as_ref().map(|m| m.raster.reader());
    let photos: Vec<Photo> = serde_json::from_str(PHOTOS).context("data/photos.json")?;
    let gazetteer = registry::source("iau-nomenclature").context("no license record of the IAU")?;
    let gazetteer = json!({
        "id": gazetteer.id, "product": "MOON_nomenclature_center_pts.zip", "url": gazetteer.url,
        "license": gazetteer.license, "attribution": gazetteer.attribution,
    });
    let sites = sites["sites"].as_array().context("no sites")?;
    let mut one = [0.0f32];

    // From north to south: neighbours read the same rows of the maps, which
    // are larger than the memory. The list keeps its order.
    let mut order: Vec<usize> = (0..list.len()).collect();
    order.sort_by(|a, b| list[*b].lat.total_cmp(&list[*a].lat));
    let mut all: Vec<(usize, Value)> = Vec::new();
    for (place, n) in order.into_iter().map(|i| (i, &list[i])) {
        let across = n.diameter_km * 1000.0;
        let crater = matches!(n.code.as_str(), "AA" | "SF") && across > 0.0;
        let mut facts = Map::new();
        if crater {
            // A piece of the sphere; the diameter is along the ground.
            let area = TAU * body.radius.powi(2) * (1.0 - (across / 2.0 / body.radius).cos());
            let area = fact(area.round(), Some("m2"), &gazetteer, "derived");
            facts.insert("area_m2".into(), area);
        }
        if let Some((map, h)) = height(&mut ground, &mut one, n.lon, n.lat)? {
            let of = &maps.heights[map];
            let v = fact(h.round(), Some("m"), &of.source, "measured");
            facts.insert("height_m".into(), v);
            let step = of.raster.grid.spacing(body.radius);
            if crater && across >= SAMPLES * step && across <= LARGEST_M {
                let mut coarsest = map;
                let found = bowl(
                    &mut |lon, lat| {
                        let h = height(&mut ground, &mut one, lon, lat)?;
                        coarsest = coarsest.max(h.map_or(0, |h| h.0));
                        Ok(h.map(|h| h.1))
                    },
                    (n.lon, n.lat),
                    across,
                    body,
                )?;
                // At the edge of a finer map a part may be on the coarser one.
                let of = &maps.heights[coarsest];
                let enough = across >= SAMPLES * of.raster.grid.spacing(body.radius);
                if let Some(b) = found.filter(|_| enough) {
                    for (key, v) in [
                        ("rim_m", b.rim),
                        ("floor_m", b.floor),
                        ("depth_m", b.rim - b.floor),
                    ] {
                        let v = fact(v.round(), Some("m"), &of.source, "derived");
                        facts.insert(key.into(), v);
                    }
                }
            }
        }
        if let (Some(map), Some(reader)) = (&maps.geology, &mut rocks) {
            reader.nearest(n.lon, n.lat, &mut one)?;
            let unit = Some(one[0]).filter(|v| !v.is_nan());
            if let Some(names) = unit.and_then(|v| units.get(&(v as u16))) {
                facts.insert(
                    "geology".into(),
                    fact(names.clone(), None, &map.source, "catalogue"),
                );
                if let Some(age) = names["en"].as_str().and_then(age) {
                    facts.insert("age".into(), fact(age, None, &map.source, "catalogue"));
                }
            }
        }
        for (key, map, sees) in [
            ("iron_feo", &maps.iron, IRON_M),
            ("titanium_ti", &maps.titanium, TITANIUM_M),
        ] {
            let Some(map) = map else { continue };
            if let Some(v) = share(map, sees, n, crater, body)? {
                facts.insert(key.into(), v);
            }
        }
        // Only a crater is round: elsewhere half of the length says nothing.
        let here: Vec<Value> = (sites.iter())
            .filter(|s| {
                let place = s["position"][0].as_f64().zip(s["position"][1].as_f64());
                let near = |p| body.distance(p, (n.lon, n.lat)) <= across / 2.0;
                crater && place.is_some_and(near)
            })
            .map(|s| json!({ "id": s["id"], "names": s["names"] }))
            .collect();
        let pictures: Vec<Value> = (photos.iter())
            .filter(|p| p.object == n.name)
            .map(|p| {
                json!({
                    "file": p.file, "caption": p.caption, "credit": "NASA/JSC", "license": "PublicDomain",
                    "source": {
                        "id": "nasa-images", "product": p.nasa_id, "attribution": "NASA/JSC", "license": "PublicDomain",
                        "url": format!("https://images.nasa.gov/details/{}", p.nasa_id),
                    },
                })
            })
            .collect();
        if facts.is_empty() && here.is_empty() && pictures.is_empty() {
            continue;
        }
        let one = json!({
            "id": format!("o{}", n.id), "facts": facts, "photos": pictures, "missions": here,
        });
        all.push((place, one));
    }
    all.sort_by_key(|o| o.0);
    Ok(all.into_iter().map(|o| o.1).collect())
}
