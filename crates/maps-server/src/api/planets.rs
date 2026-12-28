//! Maps of other bodies: `/api/v1/planets/{body}/…`, see `docs/MOON.md`.
//!
//! No body is special here: a dataset says whose map it is, and a body without
//! one is "not installed".

use super::geo::{self, corrupted, indexed, preparing, unknown_dataset, unknown_version};
use super::sources::kept;
use crate::App;
use crate::auth::{Ip, Principal};
use crate::data::Dataset;
use crate::error::{ApiError, ApiResult, Body, Path};
use crate::features;
use crate::planet::measure::{self, Point};
use crate::planet::{Grids, Planet, Whole, photo_file, picture};
use crate::web::{accepts, none_match};
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use geocore::{Frame, TileId};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;

type Shared = State<Arc<App>>;

const MAX_POINTS: usize = 512;
const MAX_LAYERS: usize = 16;
/// Corners of a line or an area.
const MAX_CORNERS: usize = 1000;
/// Numbers that cost as much as one heavy request.
const NUMBERS: f64 = 1024.0;
/// A photograph, bytes.
const MAX_PHOTO: u64 = 16 << 20;

fn installed(app: &App, body: &str) -> ApiResult<Arc<Dataset>> {
    app.catalog.planet(body).ok_or_else(unknown_dataset)
}

/// The current version or the one before.
fn version_of(app: &App, body: &str, version: &str) -> ApiResult<Arc<Dataset>> {
    let d = installed(app, body)?;
    app.catalog
        .version(&d.manifest.id, version)
        .and_then(Result::ok)
        .filter(|v| v.manifest.body() == d.manifest.body())
        .ok_or_else(unknown_version)
}

fn of(d: &Dataset) -> ApiResult<&Planet> {
    d.planet.as_ref().ok_or_else(ApiError::not_found)
}

pub async fn planet(State(app): Shared, Path(body): Path<String>) -> ApiResult<Json<Value>> {
    let d = installed(&app, &body)?;
    let p = of(&d)?;
    let b = d.manifest.body();
    let term = p.term.as_ref();
    Ok(Json(json!({
        "body": { "id": b.id, "radius": b.radius, "crs": b.crs },
        "dataset": d.info(),
        "layers": p.described,
        "models": p.models.keys().collect::<Vec<_>>(),
        "missions": p.missions.is_some(),
        "ephemeris": term.map(|(from, to)| json!({ "from": from, "to": to })),
    })))
}

type LayerPath = (String, String, String, String, u8, u32, u32);

pub async fn layer_tile(
    State(app): Shared,
    Path((body, id, frame, version, z, x, y)): Path<LayerPath>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let frame = Frame::by_id(&frame).ok_or_else(geo::bad_frame)?;
    let d = version_of(&app, &body, &version)?;
    let tile = TileId::new(z, x, y).ok_or_else(geo::no_such_tile)?;
    let layer = of(&d)?.layer(&id).ok_or_else(ApiError::not_found)?;
    let pictures = layer.pictures(frame).filter(|p| p.has_zoom(z));
    let etag = pictures.ok_or_else(ApiError::not_found)?.etag(tile);
    if none_match(&headers, &etag) {
        return Ok(geo::answer(&app, &headers, &etag, None, ""));
    }
    // The file may be on a slow disk.
    let set = d.clone();
    let work = move || {
        let layer = set.planet.as_ref()?.layer(&id)?;
        Some(layer.pictures(frame)?.get(tile))
    };
    let found = app.tile_pool.run(work).await?;
    let found = found.ok_or_else(ApiError::not_found)?;
    let found = found.map_err(|e| corrupted(&d, "pictures of a layer", e))?;
    let (bytes, kind) = found.map_or((None, ""), |(b, k)| (Some(b), k));
    Ok(geo::answer(&app, &headers, &etag, bytes, kind))
}

/// A file of a set of 3D Tiles; its `tileset.json` names the others.
pub async fn model(
    State(app): Shared,
    Path((body, id, version, file)): Path<(String, String, String, String)>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let d = version_of(&app, &body, &version)?;
    let set = of(&d)?.models.get(&id).ok_or_else(ApiError::not_found)?;
    let sum = set.etag(&file).ok_or_else(ApiError::not_found)?;
    let etag = format!("\"{sum:x}\"");
    if none_match(&headers, &etag) {
        return Ok(geo::answer(&app, &headers, &etag, None, ""));
    }
    let shared = d.clone();
    let work = move || {
        shared
            .planet
            .as_ref()?
            .models
            .get(&id)
            .map(|s| s.get(&file))
    };
    let found = app.tile_pool.run(work).await?;
    let found = found.ok_or_else(ApiError::not_found)?;
    let found = found.map_err(|e| corrupted(&d, "3D Tiles", e))?;
    let (bytes, kind) = found.ok_or_else(ApiError::not_found)?;
    Ok(geo::answer(&app, &headers, &etag, Some(bytes.into()), kind))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ValuesRequest {
    points: Vec<Point>,
    layers: Vec<String>,
}

fn check(points: &[Point], least: usize, most: usize) -> ApiResult<()> {
    if !(least..=most).contains(&points.len()) {
        return Err(ApiError::bad_request(format!(
            "send {least} to {most} points"
        )));
    }
    for p in points {
        geo::point(Some(p[1]), Some(p[0]))?;
    }
    Ok(())
}

pub async fn values(
    State(app): Shared,
    Extension(who): Extension<Principal>,
    Extension(ip): Extension<Ip>,
    Path(body): Path<String>,
    Body(r): Body<ValuesRequest>,
) -> ApiResult<Json<Value>> {
    check(&r.points, 1, MAX_POINTS)?;
    if !(1..=MAX_LAYERS).contains(&r.layers.len()) {
        return Err(ApiError::bad_request("name 1 to 16 layers"));
    }
    let d = installed(&app, &body)?;
    let p = of(&d)?;
    // A layer without numbers is told apart from one without numbers here.
    let known = |id: &String| p.layer(id).is_some_and(|l| l.has_values());
    if !r.layers.iter().all(known) {
        return Err(ApiError::bad_request("a layer has no values"));
    }
    let toll = app.toll(&who, ip.0);
    toll.open(&app)?;
    toll.pay(&app, (r.points.len() * r.layers.len()) as f64 / NUMBERS);
    let shared = app.clone();
    let work = move |cancel: &routing::Cancel| {
        let mut out = BTreeMap::new();
        for id in r.layers {
            let Some(layer) = d.planet.as_ref().and_then(|p| p.layer(&id)) else {
                continue;
            };
            let mut list = Vec::with_capacity(r.points.len());
            for at in &r.points {
                if cancel.is_cancelled() {
                    return Err(ApiError::not_found());
                }
                let v = layer.value(d.manifest.body(), &shared.heights, *at);
                list.push(v.map_err(|e| corrupted(&d, "values of a layer", e))?);
            }
            out.insert(id, list);
        }
        Ok(Json(json!({ "values": out })))
    };
    app.route_pool.run_with(work).await?
}

/// Heights of a dataset of another body, for `/api/v1/elevation`.
pub fn heights(app: &App, d: &Dataset, points: &[Point]) -> ApiResult<Vec<Option<f64>>> {
    let grids = Grids::heights(d, &app.heights);
    let one = |p: &Point| {
        let h = grids.at(*p, 0.0, false);
        let h = h.map_err(|e| corrupted(d, "terrain.jgf", e))?;
        Ok(h.map(|(h, _)| (h * 10.0).round() / 10.0))
    };
    points.iter().map(one).collect()
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Line,
    Area,
    Profile,
    Crater,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeasureRequest {
    kind: Kind,
    points: Vec<Point>,
}

pub async fn measure(
    State(app): Shared,
    Path(body): Path<String>,
    Body(r): Body<MeasureRequest>,
) -> ApiResult<Json<Value>> {
    let (least, most) = match r.kind {
        Kind::Line | Kind::Profile => (2, MAX_CORNERS),
        Kind::Area => (3, MAX_CORNERS),
        Kind::Crater => (2, 2),
    };
    check(&r.points, least, most)?;
    let d = installed(&app, &body)?;
    let b = d.manifest.body();
    match r.kind {
        Kind::Line => {
            return Ok(Json(json!({ "length_m": measure::length(b, &r.points) })));
        }
        Kind::Area => {
            let mut ring = r.points;
            let corners: Vec<_> = ring.iter().map(|p| (p[0], p[1])).collect();
            ring.push(ring[0]);
            return Ok(Json(json!({
                "area_m2": b.area(&corners),
                "perimeter_m": measure::length(b, &ring),
            })));
        }
        Kind::Profile | Kind::Crater => {}
    }
    if Grids::heights(&d, &app.heights).is_empty() {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "no_terrain_data",
            "no dataset with this capability is loaded",
        ));
    }
    if r.kind == Kind::Crater {
        let across = 2.0 * measure::length(b, &r.points);
        // Beyond a quarter of the way round there is no rim to look for.
        if !(across > 0.0 && across < std::f64::consts::PI * b.radius) {
            return Err(ApiError::bad_request(
                "a crater is its middle and a point on its rim",
            ));
        }
    }
    let shared = app.clone();
    let work = move |cancel: &routing::Cancel| {
        let grids = Grids::heights(&d, &shared.heights);
        let damaged = |e| corrupted(&d, "terrain.jgf", e);
        if r.kind == Kind::Crater {
            let c = measure::crater(&grids, b, r.points[0], r.points[1], cancel);
            return Ok(Json(c.map_err(damaged)?.answer()));
        }
        let p = measure::profile(&grids, b, &r.points, cancel).map_err(damaged)?;
        let nothing = || {
            json!({
                "distance": [0.0, p.length], "height": [null, null],
                "ascent": null, "descent": null, "min": null, "max": null,
            })
        };
        Ok(Json(json!({
            "length_m": p.length,
            "profile": p.heights.map_or_else(nothing, |h| json!(h)),
            "resolution_m": p.resolution.map(f64::round),
        })))
    };
    app.route_pool.run_with(work).await?
}

/// Facts of the gazetteer among the attributes of an object.
fn facts(card: &Value, source: &Value) -> Map<String, Value> {
    let attrs = &card["attrs"];
    let text = |key: &str| attrs[key].as_str().map(str::to_owned);
    let mut out = Map::new();
    let mut put = |name: &str, value: Option<Value>, unit: Value| {
        if let Some(value) = value {
            let fact = json!({
                "value": value, "unit": unit, "source": source, "confidence": "catalogue",
            });
            out.insert(name.to_owned(), fact);
        }
    };
    let number = text("diameter_m").and_then(|v| v.parse::<f64>().ok());
    put(
        "diameter_m",
        number.filter(|n| *n > 0.0).map(Value::from),
        json!("m"),
    );
    let code = text("kind").and_then(|k| k.strip_prefix("iau=").map(str::to_owned));
    put("iau_type", code.map(Value::from), Value::Null);
    for (name, key) in [
        ("iau_id", "iau:id"),
        ("origin", "origin"),
        ("approved", "approved"),
        ("quad", "quad"),
    ] {
        put(name, text(key).map(Value::from), Value::Null);
    }
    out
}

/// The card: what the map knows of the object, and over it what
/// `objects.json` adds.
pub async fn object(
    State(app): Shared,
    Path((body, id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let d = installed(&app, &body)?;
    let of_map = features::parse_id(&id).filter(|_| d.features.is_some());
    if of_map.is_some() && !indexed(&app, &d).await {
        return Err(preparing(&app, &d));
    }
    let work = move || {
        let card = match of_map {
            Some(n) => geo::card(&d, n, "en")?,
            None => None,
        };
        let more = of(&d)?.object(&id);
        if card.is_none() && more.is_none() {
            return Err(ApiError::not_found());
        }
        let mut out = Map::new();
        out.insert("id".into(), id.as_str().into());
        if let Some(card) = card {
            let mut card = json!(card);
            // The one of the gazetteer, from which the names are.
            let named = |s: &&crate::data::Source| s.id.contains("nomenclature");
            let source = d.manifest.sources.iter().find(named).map(|s| json!(s));
            let facts = facts(&card, &source.unwrap_or_default());
            for key in ["class", "names", "position", "bbox"] {
                out.insert(key.into(), card[key].take());
            }
            out.insert("facts".into(), facts.into());
        }
        if let Some(more) = more {
            let more: Map<String, Value> =
                serde_json::from_str(more.get()).map_err(|e| corrupted(&d, "objects.json", e))?;
            for (key, v) in more {
                match (key.as_str(), v) {
                    ("id", _) => {}
                    ("facts" | "names", Value::Object(v)) => {
                        let old = out.entry(key).or_insert_with(|| json!({}));
                        if let Some(old) = old.as_object_mut() {
                            old.extend(v);
                        }
                    }
                    (_, v) => {
                        out.insert(key, v);
                    }
                }
            }
        }
        for (key, empty) in [
            ("facts", json!({})),
            ("names", json!({})),
            ("photos", json!([])),
            ("missions", json!([])),
        ] {
            out.entry(key).or_insert(empty);
        }
        Ok(Json(out.into()))
    };
    app.search_pool.run(work).await?
}

fn whole(app: &App, headers: &HeaderMap, w: Option<&Whole>) -> ApiResult<Response> {
    let w = w.ok_or_else(ApiError::not_found)?;
    let mut r = if none_match(headers, &w.etag) {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        let packed = accepts(headers, "gzip");
        let body = if packed { &w.gzip } else { &w.json };
        let kind = [(header::CONTENT_TYPE, "application/json")];
        let mut r = (kind, body.clone()).into_response();
        if packed {
            r.headers_mut()
                .insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
        }
        r
    };
    let h = r.headers_mut();
    if let Ok(v) = HeaderValue::from_str(&w.etag) {
        h.insert(header::ETAG, v);
    }
    h.insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
    // The address has no version: it is asked for again, and costs nothing.
    let public = app.config.public_access;
    let kept = if public {
        "no-cache"
    } else {
        "private, no-cache"
    };
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(kept));
    Ok(r)
}

pub async fn missions(
    State(app): Shared,
    Path(body): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let d = installed(&app, &body)?;
    whole(&app, &headers, of(&d)?.missions.as_ref())
}

pub async fn ephemeris(
    State(app): Shared,
    Path(body): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let d = installed(&app, &body)?;
    whole(&app, &headers, of(&d)?.ephemeris.as_ref())
}

/// A photograph of an object. Only what the manifest lists is ever opened.
pub async fn photo(
    State(app): Shared,
    Path((body, name)): Path<(String, String)>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let d = installed(&app, &body)?;
    let file = photo_file(&name).ok_or_else(ApiError::not_found)?;
    let (bytes, sum) = d.manifest.file(&file).ok_or_else(ApiError::not_found)?;
    if bytes > MAX_PHOTO {
        return Err(ApiError::not_found());
    }
    let etag = format!("\"{}\"", sum.get(..32).unwrap_or(sum));
    let mut r = if none_match(&headers, &etag) {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        let path = app.catalog.path(&d).join(&file);
        let read = move || {
            std::fs::read(path)
                .map_err(tilepack::Error::from)
                .and_then(picture)
        };
        let found = app.tile_pool.run(read).await?;
        let (body, kind) = found.map_err(|e| corrupted(&d, "a photograph", e))?;
        ([(header::CONTENT_TYPE, kind)], body).into_response()
    };
    let h = r.headers_mut();
    if let Ok(v) = HeaderValue::from_str(&etag) {
        h.insert(header::ETAG, v);
    }
    h.insert(header::CACHE_CONTROL, kept(app.config.public_access));
    Ok(r)
}
