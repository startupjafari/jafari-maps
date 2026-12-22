//! Datasets, tiles, feature cards, search and routes.

use crate::App;
use crate::data::{Dataset, DatasetInfo};
use crate::error::{ApiError, ApiResult, Body, Path, Query};
use crate::features;
use crate::web::none_match;
use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use geocore::{Coord, TileId};
use geosearch::{Hit, SearchQuery, SearchResponse};
use routing::{Lang, RouteError, RouteRequest, RouteResponse};
use serde::Deserialize;
use std::sync::Arc;

pub async fn datasets(State(app): State<Arc<App>>) -> Response {
    let all = app.catalog.all();
    let list: Vec<DatasetInfo> = all.iter().map(|d| d.info()).collect();
    Json(list).into_response()
}

fn unknown_dataset() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "unknown_dataset", "no such dataset")
}

/// Damage found while serving: the file changed after it was checked.
fn corrupted(d: &Dataset, file: &str, e: impl std::fmt::Display) -> ApiError {
    tracing::error!(dataset = d.manifest.id, file, error = %e, "data file is damaged");
    ApiError::new(
        StatusCode::INTERNAL_SERVER_ERROR,
        "data_corrupted",
        "the map data on the server is damaged",
    )
}

pub async fn tile(
    State(app): State<Arc<App>>,
    Path((id, version, z, x, y)): Path<(String, String, u8, u32, u32)>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let d = app
        .catalog
        .version(&id, &version)
        .ok_or_else(unknown_dataset)?
        .map_err(|()| {
            ApiError::new(
                StatusCode::NOT_FOUND,
                "unknown_version",
                "this version is not served any more",
            )
        })?;
    let tile = TileId::new(z, x, y)
        .ok_or_else(|| ApiError::bad_request("there is no tile with this address"))?;
    let tiles = d
        .tiles
        .as_ref()
        .filter(|_| (d.manifest.min_zoom..=d.manifest.max_zoom).contains(&z))
        .ok_or_else(ApiError::not_found)?;
    let etag = tiles.etag(tile);
    let mut r = if none_match(&headers, &etag) {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        // The file is mapped: this is a lookup in memory and no copy.
        match tiles.get(tile).map_err(|e| corrupted(&d, "tiles.jgf", e))? {
            Some(bytes) => {
                let mut r = axum::body::Body::from(bytes).into_response();
                r.headers_mut().insert(
                    header::CONTENT_TYPE,
                    HeaderValue::from_static("application/x-jafari-tile"),
                );
                r
            }
            None => StatusCode::NO_CONTENT.into_response(),
        }
    };
    let h = r.headers_mut();
    if let Ok(v) = HeaderValue::from_str(&etag) {
        h.insert(header::ETAG, v);
    }
    // Shared caches may keep tiles only when everybody may read them.
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(if app.config.public_access {
            "public, max-age=31536000, immutable"
        } else {
            "private, max-age=31536000, immutable"
        }),
    );
    Ok(r)
}

#[derive(Deserialize)]
pub struct LangQuery {
    lang: Option<String>,
}

fn lang(l: Option<String>) -> ApiResult<String> {
    match l {
        None => Ok("ru".into()),
        Some(l) if ["kk", "ru", "en"].contains(&l.as_str()) => Ok(l),
        Some(_) => Err(ApiError::bad_request("lang must be kk, ru or en")),
    }
}

pub async fn feature(
    State(app): State<Arc<App>>,
    Path((dataset, id)): Path<(String, String)>,
    Query(q): Query<LangQuery>,
) -> ApiResult<Json<features::Card>> {
    let d = app.catalog.get(&dataset).ok_or_else(unknown_dataset)?;
    let id = features::parse_id(&id)
        .ok_or_else(|| ApiError::bad_request("an id is n, w, r or o and a number"))?;
    let lang = lang(q.lang)?;
    let set = d.features.as_ref().ok_or_else(ApiError::not_found)?;
    if set.index().is_none() {
        return Err(ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "preparing",
            "the feature index is not ready",
        )
        .retry(10));
    }
    app.search_pool
        .run(move || {
            let set = d.features.as_ref().ok_or_else(ApiError::not_found)?;
            let index = set.index().ok_or_else(ApiError::not_found)?;
            let found = index
                .find(&set.file, id)
                .map_err(|e| corrupted(&d, "features.jgf", e))?;
            features::card(&found, &lang)
                .map(Json)
                .ok_or_else(ApiError::not_found)
        })
        .await?
}

fn point(lat: Option<f64>, lon: Option<f64>) -> ApiResult<Option<Coord>> {
    match (lat, lon) {
        (None, None) => Ok(None),
        (Some(lat), Some(lon))
            if (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon) =>
        {
            Ok(Some(Coord::from_degrees(lon, lat)))
        }
        _ => Err(ApiError::bad_request(
            "lat and lon must be given together and in range",
        )),
    }
}

fn parse_bbox(s: &str) -> Option<[f64; 4]> {
    let v: Vec<f64> = s
        .split(',')
        .map(|p| p.trim().parse().ok())
        .collect::<Option<_>>()?;
    let b @ [w, s, e, n]: [f64; 4] = v.try_into().ok()?;
    let ok = w >= -180.0 && e <= 180.0 && s >= -90.0 && n <= 90.0 && w <= e && s <= n;
    ok.then_some(b)
}

/// The datasets to ask, best first, and how many of them contain the point.
fn candidates(
    app: &App,
    dataset: Option<&str>,
    near: Option<Coord>,
    usable: fn(&Dataset) -> bool,
    missing: &'static str,
) -> ApiResult<(Vec<Arc<Dataset>>, usize)> {
    let mut list = match dataset {
        Some(id) => vec![app.catalog.get(id).ok_or_else(unknown_dataset)?],
        None => app.catalog.all(),
    };
    list.retain(|d| usable(d));
    if list.is_empty() {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            missing,
            "no dataset with this capability is loaded",
        ));
    }
    let Some(p) = near else {
        let n = list.len();
        return Ok((list, n));
    };
    // Stable: the smaller datasets stay first.
    list.sort_by_key(|d| !d.bbox.contains(p));
    let inside = list.iter().filter(|d| d.bbox.contains(p)).count();
    Ok((list, inside))
}

fn searchable(d: &Dataset) -> bool {
    d.search.is_some()
}

#[derive(Deserialize)]
pub struct SearchParams {
    q: String,
    lang: Option<String>,
    lat: Option<f64>,
    lon: Option<f64>,
    limit: Option<usize>,
    bbox: Option<String>,
    dataset: Option<String>,
}

/// Overlapping extracts contain the same objects: the better hit stays.
fn merge(mut hits: Vec<Hit>, limit: usize) -> Vec<Hit> {
    hits.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut seen = std::collections::HashSet::new();
    hits.retain(|h| seen.insert(h.id.clone()));
    hits.truncate(limit);
    hits
}

pub async fn search(
    State(app): State<Arc<App>>,
    Query(p): Query<SearchParams>,
) -> ApiResult<Json<SearchResponse>> {
    let q = p.q.trim().to_owned();
    if q.chars().count() > 200 {
        return Err(ApiError::bad_request("q is longer than 200 characters"));
    }
    let near = point(p.lat, p.lon)?;
    let bbox = match p.bbox.as_deref() {
        Some(b) => Some(
            parse_bbox(b).ok_or_else(|| ApiError::bad_request("bbox is west,south,east,north"))?,
        ),
        None => None,
    };
    let limit = p.limit.unwrap_or(10).clamp(1, 50);
    let query = SearchQuery {
        q,
        lang: lang(p.lang)?,
        lat: p.lat,
        lon: p.lon,
        bbox,
        limit: Some(limit),
    };
    let (list, inside) = candidates(
        &app,
        p.dataset.as_deref(),
        near,
        searchable,
        "no_search_data",
    )?;
    if query.q.is_empty() {
        return Ok(Json(SearchResponse { hits: Vec::new() }));
    }
    app.search_pool
        .run(move || {
            // First where the user looks, elsewhere only when nothing is there.
            let (first, rest) = list.split_at(inside);
            for group in [first, rest] {
                let mut hits = Vec::new();
                for d in group {
                    let Some(index) = &d.search else { continue };
                    hits.extend(
                        index
                            .search(&query)
                            .map_err(|e| corrupted(d, "search.jgf", e))?,
                    );
                }
                if !hits.is_empty() {
                    return Ok(Json(SearchResponse {
                        hits: merge(hits, limit),
                    }));
                }
            }
            Ok(Json(SearchResponse { hits: Vec::new() }))
        })
        .await?
}

#[derive(Deserialize)]
pub struct ReverseParams {
    lat: f64,
    lon: f64,
    lang: Option<String>,
    limit: Option<usize>,
    dataset: Option<String>,
}

pub async fn reverse(
    State(app): State<Arc<App>>,
    Query(p): Query<ReverseParams>,
) -> ApiResult<Json<SearchResponse>> {
    let at = point(Some(p.lat), Some(p.lon))?.ok_or_else(ApiError::not_found)?;
    let lang = lang(p.lang)?;
    let limit = p.limit.unwrap_or(1).clamp(1, 20);
    let (mut list, inside) = candidates(
        &app,
        p.dataset.as_deref(),
        Some(at),
        searchable,
        "no_search_data",
    )?;
    // Unlike a search, what is near a point cannot be in another dataset.
    list.truncate(inside);
    app.search_pool
        .run(move || {
            for d in &list {
                let Some(index) = &d.search else { continue };
                let hits = index
                    .reverse(at, &lang, limit)
                    .map_err(|e| corrupted(d, "search.jgf", e))?;
                if !hits.is_empty() {
                    return Ok(Json(SearchResponse { hits }));
                }
            }
            Ok(Json(SearchResponse { hits: Vec::new() }))
        })
        .await?
}

#[derive(Deserialize)]
pub struct RouteParams {
    dataset: Option<String>,
}

pub async fn route(
    State(app): State<Arc<App>>,
    Query(q): Query<RouteParams>,
    Body(r): Body<RouteRequest>,
) -> ApiResult<Json<RouteResponse>> {
    if !(2..=25).contains(&r.points.len()) {
        return Err(ApiError::bad_request("a route needs 2 to 25 points"));
    }
    let points = r
        .points
        .iter()
        .map(|p| point(Some(p[1]), Some(p[0])))
        .collect::<ApiResult<Vec<_>>>()?;
    let (mut list, _) = candidates(
        &app,
        q.dataset.as_deref(),
        None,
        |d| d.router.is_some(),
        "no_routing_data",
    )?;
    list.retain(|d| points.iter().flatten().all(|p| d.bbox.contains(*p)));
    if list.is_empty() {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "outside_coverage",
            "no dataset covers all points",
        ));
    }
    app.route_pool
        .run(move || {
            let mut first_error = None;
            // Bounding boxes of neighbours overlap: when the smaller dataset
            // has no road there, the next one may.
            for d in &list {
                let Some(router) = &d.router else { continue };
                match router.route(&r) {
                    Ok(found) => return Ok(Json(found)),
                    Err(e) => {
                        let e = route_error(d, e, r.lang);
                        if e.status != StatusCode::NOT_FOUND {
                            return Err(e);
                        }
                        first_error.get_or_insert(e);
                    }
                }
            }
            Err(first_error.unwrap_or_else(ApiError::not_found))
        })
        .await?
}

fn route_error(d: &Dataset, e: RouteError, lang: Lang) -> ApiError {
    match StatusCode::from_u16(e.status()) {
        Ok(s) if s.is_client_error() => ApiError::new(s, e.code(), e.message(lang)),
        _ => corrupted(d, "graph.jgf", e),
    }
}
