//! Datasets, tiles, feature cards, search and routes.

use super::{planets, world};
use crate::App;
use crate::auth::{Ip, Principal};
use crate::data::{Dataset, DatasetInfo, TileSet};
use crate::error::{ApiError, ApiResult, Body, Path, Query};
use crate::features;
use crate::terrain::{self, Elevation, Sampler};
use crate::web::none_match;
use crate::world::World;
use crate::world::route::{Crossing, Trouble};
use crate::world::search::Found;
use crate::world::tiles::{Damage, Kind, Source};
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use bytes::Bytes;
use geobuild::territory::WORLD;
use geocore::{Coord, Frame, TileId};
use geosearch::{Hit, SearchQuery};
use routing::{Cancel, Lang, Matrix, MatrixRequest, Route, RouteError, RouteRequest, Waypoint};
use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;
use std::sync::Arc;
use std::time::Duration;

pub async fn datasets(State(app): State<Arc<App>>) -> Response {
    let all = app.catalog.all();
    let world = app.catalog.world();
    let mut list: Vec<DatasetInfo> = all.iter().map(|d| d.info()).collect();
    // Last: older clients take the first one.
    list.extend(world.as_ref().map(|w| w.info()));
    let planets = app.catalog.planets();
    list.extend(planets.iter().map(|d| d.info()));
    Json(list).into_response()
}

pub fn unknown_dataset() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "unknown_dataset", "no such dataset")
}

/// Damage found while serving: the file changed after it was checked.
pub fn corrupted(d: &Dataset, file: &str, e: impl std::fmt::Display) -> ApiError {
    tracing::error!(dataset = d.manifest.id, file, error = %e, "data file is damaged");
    ApiError::new(
        StatusCode::INTERNAL_SERVER_ERROR,
        "data_corrupted",
        "the map data on the server is damaged",
    )
}

type TilePath = (String, String, u8, u32, u32);
/// Tiles, their zooms and content type.
type Served<'a> = (&'a Arc<TileSet>, RangeInclusive<u8>, &'static str);

#[derive(Deserialize)]
pub struct FrameQuery {
    /// How the map of another body is turned: `main`, `north`, `south`.
    frame: Option<String>,
}

pub fn bad_frame() -> ApiError {
    ApiError::bad_request("frame must be main, north or south")
}

pub fn no_such_tile() -> ApiError {
    ApiError::bad_request("there is no tile with this address")
}

impl FrameQuery {
    fn get(&self) -> ApiResult<Frame> {
        let named = self.frame.as_deref().map(Frame::by_id);
        named.unwrap_or(Some(Frame::Main)).ok_or_else(bad_frame)
    }
}

/// The set of a polar frame; the main one is asked for elsewhere.
fn polar<T>(sets: &[(Frame, T)], frame: Frame) -> Option<&T> {
    sets.iter().find(|s| s.0 == frame).map(|s| &s.1)
}

pub async fn tile(
    State(app): State<Arc<App>>,
    Path(path): Path<TilePath>,
    Query(q): Query<FrameQuery>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let frame = q.get()?;
    if path.0 == WORLD && frame == Frame::Main {
        return world_tile(&app, path, &headers, Kind::Map).await;
    }
    serve_tile(&app, path, &headers, "tiles.jgf", |d| {
        let m = &d.manifest;
        let tiles = match frame {
            Frame::Main => d.tiles.as_ref()?,
            f => polar(&d.planet.as_ref()?.tiles, f)?,
        };
        Some((tiles, m.min_zoom..=m.max_zoom, "application/x-jafari-tile"))
    })
    .await
}

pub async fn terrain_tile(
    State(app): State<Arc<App>>,
    Path(path): Path<TilePath>,
    Query(q): Query<FrameQuery>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let frame = q.get()?;
    if path.0 == WORLD && frame == Frame::Main {
        return world_tile(&app, path, &headers, Kind::Terrain).await;
    }
    serve_tile(&app, path, &headers, "terrain.jgf", |d| {
        let t = match frame {
            Frame::Main => d.terrain.as_ref()?,
            f => polar(&d.planet.as_ref()?.terrain, f)?,
        };
        let zooms = 0..=t.info.max_zoom;
        Some((&t.tiles, zooms, "application/x-jafari-terrain"))
    })
    .await
}

pub fn unknown_version() -> ApiError {
    ApiError::new(
        StatusCode::NOT_FOUND,
        "unknown_version",
        "this version is not served any more",
    )
}

/// The same answers as [`serve_tile`], from several datasets.
async fn world_tile(
    app: &Arc<App>,
    (_, version, z, x, y): TilePath,
    headers: &HeaderMap,
    kind: Kind,
) -> ApiResult<Response> {
    let world = app.catalog.world().ok_or_else(unknown_dataset)?;
    let today = world.version == version;
    if !today && !World::is_version(&version) {
        return Err(unknown_version());
    }
    let tile = TileId::new(z, x, y).ok_or_else(no_such_tile)?;
    let deepest = match kind {
        Kind::Map => Some(world.max_zoom()),
        Kind::Terrain => world.terrain().map(|t| t.max_zoom),
    };
    if deepest.is_none_or(|d| z > d) {
        return Err(ApiError::not_found());
    }
    let (file, content_type) = match kind {
        Kind::Map => ("tiles.jgf", "application/x-jafari-tile"),
        Kind::Terrain => ("terrain.jgf", "application/x-jafari-terrain"),
    };
    let damaged = |d: Damage| corrupted(&d.dataset, file, d.error);
    let source = match world.known_source(tile, kind) {
        Some(s) => s,
        // Not in this thread: it answers everybody.
        None if World::is_slow(tile) || kind == Kind::Map && world.makes(tile) => {
            let w = world.clone();
            let found = app.tile_pool.run(move || w.source(tile, kind)).await?;
            found.map_err(damaged)?
        }
        None => world.source(tile, kind).map_err(damaged)?,
    };
    let (etag, bytes) = match source {
        Source::Nothing => (format!("\"{version}-{:x}\"", tile.key()), None),
        Source::Own(d) => {
            let tiles = match kind {
                Kind::Map => d.tiles.as_ref(),
                Kind::Terrain => d.terrain.as_ref().map(|t| &t.tiles),
            };
            let tiles = tiles.ok_or_else(ApiError::not_found)?;
            let etag = tiles.etag(tile);
            if none_match(headers, &etag) {
                (etag, None)
            } else {
                (etag, read(app, &d, tiles, tile, file).await?)
            }
        }
        Source::Made(m) => {
            let etag = m.etag();
            if none_match(headers, &etag) {
                (etag, None)
            } else if let Some(b) = app.world_tiles.known(&m) {
                (etag, b)
            } else {
                let cache = app.world_tiles.clone();
                let made = app.tile_pool.run(move || cache.get(&world, &m)).await?;
                (etag, made.map_err(damaged)?)
            }
        }
    };
    let mut r = answer(app, headers, &etag, bytes, content_type);
    if !today {
        r.headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    }
    Ok(r)
}

pub fn answer(
    app: &App,
    headers: &HeaderMap,
    etag: &str,
    bytes: Option<Bytes>,
    content_type: &'static str,
) -> Response {
    let mut r = if none_match(headers, etag) {
        StatusCode::NOT_MODIFIED.into_response()
    } else if let Some(bytes) = bytes {
        let mut r = axum::body::Body::from(bytes).into_response();
        r.headers_mut()
            .insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
        r
    } else {
        StatusCode::NO_CONTENT.into_response()
    };
    let h = r.headers_mut();
    if let Ok(v) = HeaderValue::from_str(etag) {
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
    r
}

/// Mapped tiles are a lookup in memory and no copy; one that has to be made
/// of its objects must not hold the thread that answers everybody.
async fn read(
    app: &App,
    d: &Arc<Dataset>,
    tiles: &Arc<TileSet>,
    tile: TileId,
    file: &str,
) -> ApiResult<Option<Bytes>> {
    tiles.ahead(tile);
    let found = if tiles.is_slow(tile) {
        let t = tiles.clone();
        app.tile_pool.run(move || t.get(tile)).await?
    } else {
        tiles.get(tile)
    };
    found.map_err(|e| corrupted(d, file, e))
}

async fn serve_tile(
    app: &App,
    (id, version, z, x, y): TilePath,
    headers: &HeaderMap,
    file: &str,
    pick: impl Fn(&Dataset) -> Option<Served>,
) -> ApiResult<Response> {
    let d = app
        .catalog
        .version(&id, &version)
        .ok_or_else(unknown_dataset)?
        .map_err(|()| unknown_version())?;
    let tile = TileId::new(z, x, y).ok_or_else(no_such_tile)?;
    let (tiles, _, content_type) = pick(&d)
        .filter(|(_, zooms, _)| zooms.contains(&z))
        .ok_or_else(ApiError::not_found)?;
    let mut etag = tiles.etag(tile);
    let mut bytes = if none_match(headers, &etag) {
        // Known to the browser: nothing has to be read or made.
        return Ok(answer(app, headers, &etag, None, content_type));
    } else {
        read(app, &d, tiles, tile, file).await?
    };
    if bytes.is_none() && file == "tiles.jgf" && d.on_earth() {
        // Damage above is told to who asks for that tile.
        if let Ok(Some(b)) = crate::world::tiles::missing(&d, tile) {
            etag = format!("\"{}\"", &blake3::hash(&b).to_hex()[..32]);
            bytes = Some(b.into());
        }
    }
    if none_match(headers, &etag) {
        bytes = None;
    }
    Ok(answer(app, headers, &etag, bytes, content_type))
}

#[derive(Deserialize)]
pub struct LangQuery {
    lang: Option<String>,
    /// Where the object was seen: tells its country in the world.
    lat: Option<f64>,
    lon: Option<f64>,
}

pub fn lang(l: Option<String>) -> ApiResult<String> {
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
) -> ApiResult<Response> {
    if dataset == WORLD {
        return world::feature(&app, &id, point(q.lat, q.lon)?, lang(q.lang)?).await;
    }
    let d = app.catalog.get(&dataset).ok_or_else(unknown_dataset)?;
    let id = features::parse_id(&id)
        .ok_or_else(|| ApiError::bad_request("an id is n, w, r or o and a number"))?;
    let lang = lang(q.lang)?;
    if d.features.is_none() {
        return Err(ApiError::not_found());
    }
    if !indexed(&app, &d).await {
        return Err(preparing(&app, &d));
    }
    app.search_pool
        .run(move || {
            let card = card(&d, id, &lang)?;
            let card = card.ok_or_else(ApiError::not_found)?;
            Ok(Json(card).into_response())
        })
        .await?
}

/// Longer than an index that is on the disk takes to open.
const MOMENT: Duration = Duration::from_millis(2500);

/// Asks for the index of a dataset and waits for it a little: whoever has
/// pressed an object should not be told to come again for that.
pub async fn indexed(app: &App, d: &Arc<Dataset>) -> bool {
    let ready = || d.features.as_ref().is_none_or(|f| f.index().is_some());
    if ready() {
        return true;
    }
    app.catalog.want(d);
    let end = tokio::time::Instant::now() + MOMENT;
    while tokio::time::Instant::now() < end {
        tokio::time::sleep(Duration::from_millis(20)).await;
        if ready() {
            return true;
        }
    }
    false
}

/// Asks for the index and tells the client to come again.
pub fn preparing(app: &App, d: &Arc<Dataset>) -> ApiError {
    app.catalog.want(d);
    ApiError::new(
        StatusCode::SERVICE_UNAVAILABLE,
        "preparing",
        "the feature index is not ready",
    )
    .retry(2)
}

/// The card of an object from one dataset; blocking.
pub fn card(d: &Dataset, id: geocore::FeatureId, lang: &str) -> ApiResult<Option<features::Card>> {
    let own = d.features.iter().map(|set| ("features.jgf", set));
    let layers = d.extras.iter().map(|(name, set)| (&name[..], set));
    for (name, set) in own.chain(layers) {
        // A layer without an index is logged where it was built.
        let Some(index) = set.index() else { continue };
        let found = index
            .find(&set.file, id)
            .map_err(|e| corrupted(d, name, e))?;
        if let Some(mut card) = features::card(&found, lang) {
            if !d.on_earth() {
                card.measure(d.manifest.body(), &found);
            }
            if let Some(index) = &d.search
                && let Some(line) = index
                    .address(&card.located(), lang)
                    .map_err(|e| corrupted(d, "search.jgf", e))?
            {
                card.address = Some(line);
            }
            return Ok(Some(card));
        }
    }
    Ok(None)
}

pub fn point(lat: Option<f64>, lon: Option<f64>) -> ApiResult<Option<Coord>> {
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

pub fn parse_bbox(s: &str) -> Option<[f64; 4]> {
    let v: Vec<f64> = s
        .split(',')
        .map(|p| p.trim().parse().ok())
        .collect::<Option<_>>()?;
    let b @ [w, s, e, n]: [f64; 4] = v.try_into().ok()?;
    let ok = w >= -180.0 && e <= 180.0 && s >= -90.0 && n <= 90.0 && w <= e && s <= n;
    ok.then_some(b)
}

/// The datasets to ask, best first, and how many of them contain the point.
pub(super) fn candidates(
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

/// The index measures on the Earth: on another body the distances are others.
fn measured(d: &Dataset, near: Option<Coord>, hits: &mut [Hit]) {
    if d.on_earth() {
        return;
    }
    let Some(at) = near else { return };
    let body = d.manifest.body();
    for h in hits.iter_mut().filter(|h| h.distance.is_some()) {
        let to = (h.position[0], h.position[1]);
        h.distance = Some(body.distance((at.lon_deg(), at.lat_deg()), to));
    }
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
) -> ApiResult<Json<Found>> {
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
    let limit = p.limit.unwrap_or(10).clamp(1, geosearch::MAX_HITS);
    let query = SearchQuery {
        q,
        lang: lang(p.lang)?,
        lat: p.lat,
        lon: p.lon,
        bbox,
        limit: Some(limit),
    };
    if let Some(w) = world::whole(&app, p.dataset.as_deref())? {
        return world::search(&app, w, query).await;
    }
    let (list, inside) = candidates(
        &app,
        p.dataset.as_deref(),
        near,
        searchable,
        "no_search_data",
    )?;
    if query.q.is_empty() {
        return Ok(Json(Found::default()));
    }
    app.search_pool
        .run(move || {
            // First where the user looks, elsewhere only when nothing is there.
            let (first, rest) = list.split_at(inside);
            for group in [first, rest] {
                let mut hits = Vec::new();
                for d in group {
                    let Some(index) = &d.search else { continue };
                    let mut found = index
                        .search(&query)
                        .map_err(|e| corrupted(d, "search.jgf", e))?;
                    measured(d, near, &mut found);
                    hits.extend(found);
                }
                if !hits.is_empty() {
                    return Ok(Json(merge(hits, limit).into()));
                }
            }
            Ok(Json(Found::default()))
        })
        .await?
}

/// [`search`] over the whole map for the server itself.
pub async fn find(app: &Arc<App>, q: &str, lang: &str, limit: usize) -> ApiResult<Vec<Hit>> {
    let params = SearchParams {
        q: q.to_owned(),
        lang: Some(lang.to_owned()),
        lat: None,
        lon: None,
        limit: Some(limit),
        bbox: None,
        dataset: whole_map(app),
    };
    let Json(found) = search(State(app.clone()), Query(params)).await?;
    Ok(found.hits.into_iter().map(|h| h.hit).collect())
}

/// The world when there is one, else every dataset.
fn whole_map(app: &App) -> Option<String> {
    app.catalog.world().map(|_| WORLD.to_owned())
}

/// Metres and seconds by car between two points.
pub async fn way(app: &Arc<App>, points: [[f64; 2]; 2], lang: &str) -> ApiResult<(f64, f64)> {
    let r = serde_json::json!({"profile": "car", "points": points, "lang": lang});
    let r = serde_json::from_value(r).map_err(ApiError::internal)?;
    let q = DatasetParam {
        dataset: whole_map(app),
    };
    let Json(a) = route(State(app.clone()), Query(q), Body(r)).await?;
    let first = a.routes.first().ok_or_else(ApiError::not_found)?;
    Ok((first.route.distance, first.route.duration))
}

/// Metres above the sea; `None`: not known.
pub async fn height(app: &Arc<App>, at: [f64; 2]) -> ApiResult<Option<f64>> {
    let q = DatasetParam {
        dataset: whole_map(app),
    };
    let r = ElevationRequest { points: vec![at] };
    match elevation(State(app.clone()), Query(q), Body(r)).await {
        Ok(Json(h)) => Ok(h.heights.first().copied().flatten()),
        Err(e) if e.status == StatusCode::NOT_FOUND => Ok(None),
        Err(e) => Err(e),
    }
}

#[derive(Deserialize)]
pub struct ReverseParams {
    lat: f64,
    lon: f64,
    lang: Option<String>,
    limit: Option<usize>,
    dataset: Option<String>,
    /// `settlement`: only the nearest city, town or village, however far.
    kind: Option<String>,
}

pub async fn reverse(
    State(app): State<Arc<App>>,
    Query(p): Query<ReverseParams>,
) -> ApiResult<Json<Found>> {
    let at = point(Some(p.lat), Some(p.lon))?.ok_or_else(ApiError::not_found)?;
    let lang = lang(p.lang)?;
    let limit = p.limit.unwrap_or(1).clamp(1, 20);
    let settlement = match p.kind.as_deref() {
        None => false,
        Some("settlement") => true,
        Some(_) => return Err(ApiError::bad_request("kind is settlement or absent")),
    };
    if let Some(w) = world::whole(&app, p.dataset.as_deref())? {
        return world::reverse(&app, w, at, lang, limit, settlement).await;
    }
    let (mut list, inside) = candidates(
        &app,
        p.dataset.as_deref(),
        Some(at),
        searchable,
        "no_search_data",
    )?;
    // Unlike a search, what is near a point cannot be in another dataset. A
    // point beyond the border still has a nearest town of the dataset.
    if !settlement {
        list.truncate(inside);
    }
    app.reverse_pool
        .run(move || {
            if settlement {
                let mut best: Option<geosearch::Hit> = None;
                for d in &list {
                    let Some(index) = &d.search else { continue };
                    let mut hit = index
                        .nearest_settlement(at, &lang)
                        .map_err(|e| corrupted(d, "search.jgf", e))?;
                    measured(d, Some(at), hit.as_mut_slice());
                    if let Some(h) = hit
                        && best.as_ref().is_none_or(|b| h.distance < b.distance)
                    {
                        best = Some(h);
                    }
                }
                let hits: Vec<_> = best.into_iter().collect();
                return Ok(Json(hits.into()));
            }
            for d in &list {
                let Some(index) = &d.search else { continue };
                let mut hits = index
                    .reverse(at, &lang, limit)
                    .map_err(|e| corrupted(d, "search.jgf", e))?;
                measured(d, Some(at), &mut hits);
                if !hits.is_empty() {
                    return Ok(Json(hits.into()));
                }
            }
            Ok(Json(Found::default()))
        })
        .await?
}

#[derive(Deserialize)]
pub struct DatasetParam {
    pub dataset: Option<String>,
}

const MAX_HEIGHTS: usize = 512;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ElevationRequest {
    points: Vec<[f64; 2]>,
}

#[derive(Serialize)]
pub struct Heights {
    /// In the order of the points; `null`: unknown.
    heights: Vec<Option<f64>>,
}

pub async fn elevation(
    State(app): State<Arc<App>>,
    Query(q): Query<DatasetParam>,
    Body(r): Body<ElevationRequest>,
) -> ApiResult<Json<Heights>> {
    if !(1..=MAX_HEIGHTS).contains(&r.points.len()) {
        return Err(ApiError::bad_request("send 1 to 512 points"));
    }
    for p in &r.points {
        point(Some(p[1]), Some(p[0]))?;
    }
    let list = match world::whole(&app, q.dataset.as_deref())? {
        Some(w) => w.grounds(&r.points),
        None => {
            candidates(
                &app,
                q.dataset.as_deref(),
                None,
                |d| d.terrain.is_some(),
                "no_terrain_data",
            )?
            .0
        }
    };
    let shared = app.clone();
    app.route_pool
        .run(move || {
            let mut heights = vec![None; r.points.len()];
            // The most specific dataset first, the others fill the gaps.
            for d in &list {
                if !d.on_earth() {
                    heights = planets::heights(&shared, d, &r.points)?;
                    continue;
                }
                let Some(t) = &d.terrain else { continue };
                let mut sampler = Sampler::new(t, &shared.heights);
                for (h, p) in heights.iter_mut().zip(&r.points) {
                    if h.is_none() {
                        *h = sampler
                            .height(*p)
                            .map_err(|e| corrupted(d, "terrain.jgf", e))?
                            .map(|h| (h * 10.0).round() / 10.0);
                    }
                }
            }
            Ok(Json(Heights { heights }))
        })
        .await?
}

/// What the routing engine found, with what only the server knows.
#[derive(Serialize)]
pub struct RouteAnswer {
    pub routes: Vec<RouteWithHeights>,
    pub waypoints: Vec<Waypoint>,
    /// Borders on the way of a route through several countries.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub crossings: Vec<Crossing>,
}

#[derive(Serialize)]
pub struct RouteWithHeights {
    #[serde(flatten)]
    pub route: Route,
    /// Whether the slopes changed the duration.
    pub relief: bool,
    pub elevation: Option<Elevation>,
}

/// Damaged heights cost the profile and not the route.
fn elevation_of(
    app: &App,
    d: &Dataset,
    base: Option<&Arc<Dataset>>,
    r: &Route,
) -> Option<Elevation> {
    let sets = [Some(d), base.map(|b| &**b)].into_iter().flatten();
    let sets = sets.filter_map(|d| d.terrain.as_ref());
    let mut samplers: Vec<Sampler> = sets.map(|t| Sampler::new(t, &app.heights)).collect();
    if samplers.is_empty() {
        return None;
    }
    terrain::profile(&mut samplers, &r.geometry, &r.structures).unwrap_or_else(|e| {
        corrupted(d, "terrain.jgf", e);
        None
    })
}

pub async fn route(
    State(app): State<Arc<App>>,
    Query(q): Query<DatasetParam>,
    Body(r): Body<RouteRequest>,
) -> ApiResult<Json<RouteAnswer>> {
    if !(2..=25).contains(&r.points.len()) {
        return Err(ApiError::bad_request("a route needs 2 to 25 points"));
    }
    let points = r
        .points
        .iter()
        .map(|p| point(Some(p[1]), Some(p[0])))
        .collect::<ApiResult<Vec<_>>>()?;
    if let Some(w) = world::whole(&app, q.dataset.as_deref())? {
        let points = points.into_iter().flatten().collect();
        return world::route(&app, w, r, points).await;
    }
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
    let shared = app.clone();
    app.route_pool
        .run_with(move |cancel| {
            let mut first_error = None;
            // Bounding boxes of neighbours overlap: when the smaller dataset
            // has no road there, the next one may.
            for d in &list {
                let Some(router) = &d.router else { continue };
                match router.route_with(&r, cancel) {
                    Ok(found) => return Ok(Json(own_answer(&shared, d, None, &r, found))),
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

/// Pairs of points that cost as much as one heavy request.
const PAIRS: f64 = 100.0;

/// Times between many places, for the order to visit them in.
pub async fn matrix(
    State(app): State<Arc<App>>,
    Extension(who): Extension<Principal>,
    Extension(ip): Extension<Ip>,
    Query(q): Query<DatasetParam>,
    Body(r): Body<MatrixRequest>,
) -> ApiResult<Json<Matrix>> {
    let refused = |e: &RouteError| {
        let status = StatusCode::from_u16(e.status()).unwrap_or(StatusCode::BAD_REQUEST);
        ApiError::new(status, e.code(), e.message(r.lang))
    };
    let most = routing::MAX_PLACES;
    if !(2..=most).contains(&r.points.len()) || r.rows().len() > most {
        return Err(ApiError::bad_request("a matrix needs 2 to 30 points"));
    }
    r.check().map_err(|e| refused(&e))?;
    let toll = app.toll(&who, ip.0);
    toll.open(&app)?;
    let shared = app.clone();
    let whole = world::whole(&app, q.dataset.as_deref())?;
    let mut list = Vec::new();
    if whole.is_none() {
        let routing = |d: &Dataset| d.router.is_some();
        let named = q.dataset.as_deref();
        list = candidates(&app, named, None, routing, "no_routing_data")?.0;
        let points = r.points.iter().map(|p| Coord::from_degrees(p[0], p[1]));
        let points: Vec<_> = points.collect();
        let inside = |d: &Arc<Dataset>| points.iter().filter(|p| d.bbox.contains(**p)).count();
        // Stable: of those that cover as many the smaller stays first.
        list.sort_by_key(|d| std::cmp::Reverse(inside(d)));
        list.retain(|d| inside(d) > 0);
        if list.is_empty() {
            return Err(ApiError::new(
                StatusCode::NOT_FOUND,
                "outside_coverage",
                "no dataset covers any of the points",
            ));
        }
    }
    let work = move |cancel: &Cancel| {
        let pairs = r.rows().len() * r.points.len();
        let found = match (&whole, list.first()) {
            (Some(w), _) => w.matrix(&r, cancel).map_err(|t| match t {
                Trouble::Route(n, e) => {
                    route_error(n.map_or(&w.base, |n| &w.members[n]), e, r.lang)
                }
                Trouble::NoRoads(_) | Trouble::NoWay => ApiError::not_found(),
            }),
            (None, Some(d)) => {
                let router = d.router.as_ref().ok_or_else(ApiError::not_found)?;
                let found = router.matrix(&r, cancel);
                found.map_err(|e| route_error(d, e, r.lang))
            }
            (None, None) => Err(ApiError::not_found()),
        }?;
        toll.pay(&shared, pairs as f64 / PAIRS);
        Ok(Json(found))
    };
    app.route_pool.run_with(work).await?
}

/// The answer of one dataset. `base` has the heights where it has none.
pub fn own_answer(
    app: &App,
    d: &Dataset,
    base: Option<&Arc<Dataset>>,
    r: &RouteRequest,
    found: routing::RouteResponse,
) -> RouteAnswer {
    let relief = d.router.as_ref().is_some_and(|x| x.uses_relief(r.profile));
    let heights = |route: &Route| elevation_of(app, d, base, route);
    let routes = found.routes.into_iter().map(|route| RouteWithHeights {
        elevation: heights(&route),
        relief,
        route,
    });
    RouteAnswer {
        routes: routes.collect(),
        waypoints: found.waypoints,
        crossings: Vec::new(),
    }
}

pub fn route_error(d: &Dataset, e: RouteError, lang: Lang) -> ApiError {
    match StatusCode::from_u16(e.status()) {
        Ok(s) if matches!(e, RouteError::Timeout) => {
            ApiError::new(s, e.code(), e.message(lang)).retry(5)
        }
        Ok(s) if s.is_client_error() => ApiError::new(s, e.code(), e.message(lang)),
        _ => corrupted(d, "graph.jgf", e),
    }
}
