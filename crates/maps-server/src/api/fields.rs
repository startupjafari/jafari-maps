//! Numbers of a model for a map that draws them itself, and pictures by days.

use super::data_center::pictures_file;
use super::sources::{kept, parse_time};
use super::time;
use crate::App;
use crate::auth::Principal;
use crate::error::{ApiError, ApiResult, Path, Query};
use crate::shown::effective;
use crate::web::none_match;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use dataengine::{Contents, grid, time::date};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

#[derive(Deserialize)]
pub struct Window {
    time: String,
    bbox: String,
    #[serde(default = "usual")]
    size: u16,
}

fn usual() -> u16 {
    256
}

/// The east may be past 180°, for a window over that meridian.
fn window(s: &str) -> Option<[f64; 4]> {
    let v: Option<Vec<f64>> = s.split(',').map(|p| p.trim().parse().ok()).collect();
    let b @ [w, s, e, n]: [f64; 4] = v?.try_into().ok()?;
    let ok = (-180.0..=180.0).contains(&w) && w < e && e <= w + 360.0;
    (ok && s < n && s >= -90.0 && n <= 90.0).then_some(b)
}

/// See `dataengine::grid::field` for the bytes.
pub async fn field(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
    Path((id, version, field)): Path<(String, u64, String)>,
    Query(q): Query<Window>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let bad = |m| Err(ApiError::bad_request(m));
    let Some(at) = parse_time(&q.time) else {
        return bad("time is one of raster.times in the catalogue");
    };
    let Some(bbox) = window(&q.bbox) else {
        return bad("bbox is west,south,east,north in degrees");
    };
    if !grid::FIELD_SIZES.contains(&q.size) {
        return bad("size is 16 to 512");
    }
    let shared = app.clone();
    let work = move || {
        let app = &*shared;
        let s = app.shown_source(&id, &p)?;
        let set = &app.layer_state()?.access;
        let open = effective(&s, set).is_none() && app.config.public_access;
        let b = app
            .engine()?
            .field(&id, version, &field, at, bbox, q.size)?;
        ApiResult::Ok((b, open))
    };
    let (body, open) = app.picture_pool.run(work).await??;
    let mut r = match body {
        Some(b) => {
            let etag = format!("\"{}\"", &blake3::hash(&b).to_hex()[..32]);
            let mut r = if none_match(&headers, &etag) {
                StatusCode::NOT_MODIFIED.into_response()
            } else {
                ([(header::CONTENT_TYPE, grid::FIELD_MEDIA)], b).into_response()
            };
            if let Ok(v) = HeaderValue::from_str(&etag) {
                r.headers_mut().insert(header::ETAG, v);
            }
            r
        }
        None => StatusCode::NO_CONTENT.into_response(),
    };
    r.headers_mut().insert(header::CACHE_CONTROL, kept(open));
    Ok(r)
}

#[derive(Deserialize)]
pub struct Place {
    lon: Option<f64>,
    lat: Option<f64>,
}

/// Days of the pictures of a source; with a place, those one can see it on.
pub async fn dates(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
    Query(q): Query<Place>,
) -> ApiResult<Json<Value>> {
    let place = match (q.lon, q.lat) {
        (None, None) => None,
        (Some(x), Some(y)) if (-180.0..=180.0).contains(&x) && (-90.0..=90.0).contains(&y) => {
            Some([x, y])
        }
        _ => {
            return Err(ApiError::bad_request(
                "lon and lat are degrees, both or none",
            ));
        }
    };
    let shared = app.clone();
    let work = move || {
        let app = &*shared;
        let s = app.shown_source(&id, &p)?;
        let Some(r) = &s.definition.raster else {
            return Err(ApiError::not_found());
        };
        let days = app.engine()?.days(&id, place)?;
        let days = days.iter().map(|d| {
            json!({
                "version": d.version, "at": date(d.at), "current": d.current, "tiles": d.tiles,
                "zoom": d.zoom, "cloud": d.view.map(|v| v.cloud),
                "covered": d.view.map(|v| v.covered),
            })
        });
        Ok(Json(json!({
            "id": s.definition.id, "dated": r.dated, "places": r.places,
            "days": days.collect::<Vec<_>>(),
        })))
    };
    app.picture_pool.run(work).await?
}

type Seen = (u64, Option<SystemTime>, Result<Vec<Contents>, &'static str>);

/// What was read from databases of pictures; a large one takes a while.
#[derive(Default)]
pub struct PicturesCache(Mutex<HashMap<String, Seen>>);

/// Databases of pictures among the packages, and the sources they are for.
pub async fn pictures(State(app): State<Arc<App>>) -> ApiResult<Json<Vec<Value>>> {
    app.files(|app| {
        let list = match std::fs::read_dir(app.jobs.packages()) {
            Ok(l) => l.collect::<Result<Vec<_>, _>>()?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e.into()),
        };
        let state = app.layer_state()?;
        let mut cache = app.pictures.0.lock().unwrap_or_else(|e| e.into_inner());
        let mut seen = HashMap::new();
        let mut out = Vec::new();
        for e in list {
            let Ok(file) = e.file_name().into_string() else {
                continue;
            };
            let Ok(meta) = e.metadata() else { continue };
            if pictures_file(&file).is_err() || !meta.is_file() {
                continue;
            }
            let (bytes, changed) = (meta.len(), meta.modified().ok());
            let read = match cache.remove(&file) {
                Some((b, t, r)) if b == bytes && t == changed => r,
                _ => dataengine::inspect_pictures(&e.path()),
            };
            let layers = read.as_deref().unwrap_or_default();
            let fits = state.sources.iter().filter(|s| {
                let r = s.definition.raster.as_ref();
                r.is_some_and(|r| {
                    layers
                        .iter()
                        .any(|l| l.layer == r.layer || r.also.contains(&l.layer))
                })
            });
            out.push(json!({
                "file": file, "bytes": bytes, "changed": changed.and_then(seconds).map(time),
                "layers": summary(layers), "error": read.as_ref().err(),
                "sources": fits.map(|s| &s.definition.id).collect::<Vec<_>>(),
            }));
            seen.insert(file, (bytes, changed, read));
        }
        *cache = seen;
        out.sort_by(|a, b| a["file"].as_str().cmp(&b["file"].as_str()));
        Ok(Json(out))
    })
    .await
}

fn seconds(t: SystemTime) -> Option<i64> {
    let t = t.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    i64::try_from(t.as_secs()).ok()
}

fn summary(all: &[Contents]) -> Vec<Value> {
    let mut layers: BTreeMap<&str, Vec<&Contents>> = BTreeMap::new();
    for c in all {
        layers.entry(&c.layer).or_default().push(c);
    }
    let one = |(layer, days): (&str, Vec<&Contents>)| {
        let dates = || {
            days.iter()
                .map(|d| d.date.as_str())
                .filter(|d| !d.is_empty())
        };
        json!({
            "layer": layer, "days": days.len(), "first": dates().min(), "last": dates().max(),
            "tiles": days.iter().map(|d| d.tiles).sum::<u64>(),
            "bytes": days.iter().map(|d| d.bytes).sum::<u64>(),
        })
    };
    layers.into_iter().map(one).collect()
}
