//! Official statistics by territories: the values with what is counted from
//! them, and the borders to show them in.

use super::catalog::{dataset, maps};
use super::geo::corrupted;
use crate::App;
use crate::auth::{Ip, Principal, Toll};
use crate::borders::{self, Border};
use crate::data::Dataset;
use crate::error::{ApiError, ApiResult, Path, Query};
use crate::web::{accepts, none_match};
use axum::Extension;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use dataengine::definition::{Definition, Derived, Names, Per, Territories};
use dataengine::statistics::countries;
use dataengine::statistics::regions::{ALL, Level};
use dataengine::{Object, SourceState};
use geocore::{Coord, Polygon};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::Duration;
use tokio::sync::Notify;

/// Ready to be sent.
pub(super) struct Answer {
    json: Bytes,
    gzip: Bytes,
    tag: String,
}

impl Answer {
    /// Without a `tag` for its cause it gets that of its content.
    pub fn new(v: &Value, tag: Option<String>) -> ApiResult<Arc<Self>> {
        let json = serde_json::to_vec(v).map_err(ApiError::internal)?;
        let mut z = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(&json).map_err(ApiError::internal)?;
        Ok(Arc::new(Self {
            tag: tag.unwrap_or_else(|| format!("\"{}\"", &blake3::hash(&json).to_hex()[..32])),
            gzip: z.finish().map_err(ApiError::internal)?.into(),
            json: json.into(),
        }))
    }

    pub fn bytes(&self) -> usize {
        self.json.len() + self.gzip.len()
    }

    /// What to say to somebody who has the answer with this tag.
    pub fn unchanged(headers: &HeaderMap, tag: &str) -> Option<Response> {
        none_match(headers, tag)
            .then(|| Self::tagged(StatusCode::NOT_MODIFIED.into_response(), tag))
    }

    pub fn send(&self, headers: &HeaderMap) -> Response {
        if let Some(r) = Self::unchanged(headers, &self.tag) {
            return r;
        }
        let packed = accepts(headers, "gzip");
        let body = if packed { &self.gzip } else { &self.json };
        let mut r = body.clone().into_response();
        let h = r.headers_mut();
        let json = HeaderValue::from_static("application/json");
        h.insert(header::CONTENT_TYPE, json);
        if packed {
            h.insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
        }
        Self::tagged(r, &self.tag)
    }

    /// To be asked again every time, so that the access is checked every time.
    fn tagged(mut r: Response, tag: &str) -> Response {
        let h = r.headers_mut();
        for (name, v) in [
            (header::CACHE_CONTROL, "private, no-cache"),
            (header::VARY, "Cookie, Authorization, Accept-Encoding"),
        ] {
            h.insert(name, HeaderValue::from_static(v));
        }
        if let Ok(v) = HeaderValue::from_str(tag) {
            h.insert(header::ETAG, v);
        }
        r
    }
}

/// What the values are of, as it is told to the client.
struct Place {
    code: String,
    level: &'static str,
    parent: Option<String>,
    names: Names,
    at: [f64; 2],
    /// The border on the map as an object of it.
    object: Option<String>,
}

/// In the order of the tables they are from.
fn places(of: Territories) -> &'static [Place] {
    static REGIONS: LazyLock<Vec<Place>> = LazyLock::new(|| {
        let one = |r: &'static dataengine::statistics::regions::Region| Place {
            code: r.code.into(),
            level: r.level.id(),
            parent: r.parent().map(|p| p.code.into()),
            names: r.names.clone(),
            at: r.at,
            object: Some(format!("r{}", r.osm)),
        };
        ALL.iter().map(one).collect()
    });
    static COUNTRIES: LazyLock<Vec<Place>> = LazyLock::new(|| {
        let one = |c: &'static countries::Country| {
            let world = c.code == countries::WORLD;
            Place {
                code: c.code.into(),
                level: if world { "world" } else { "country" },
                parent: (!world).then(|| countries::WORLD.into()),
                names: c.names.clone(),
                at: c.at[0],
                object: None,
            }
        };
        countries::ALL.iter().map(one).collect()
    });
    match of {
        Territories::Kato => &REGIONS,
        Territories::Countries => &COUNTRIES,
        // These come with the data: [`parts`].
        Territories::Regions => &[],
    }
}

fn territories(d: &Definition) -> Territories {
    d.statistics
        .as_ref()
        .map_or_else(Territories::default, |s| s.territories)
}

/// Territories on one dataset.
struct Land {
    /// In square kilometres, by the number in [`places`]; none of countries.
    areas: Vec<Option<f64>>,
    borders: Arc<Answer>,
}

/// The last few by their keys, the newest at the end.
struct Kept<T>(Vec<(String, T)>);

impl<T> Default for Kept<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

/// Datasets, or sources on datasets, whose answers are kept. In the world
/// only one country is asked for; more than this at once is no use of a map.
const KEPT: usize = 8;

impl<T: Clone> Kept<T> {
    fn get(&mut self, key: &str) -> Option<T> {
        let i = self.0.iter().position(|k| k.0 == key)?;
        let one = self.0.remove(i);
        let out = one.1.clone();
        self.0.push(one);
        Some(out)
    }

    fn put(&mut self, key: String, v: T) {
        self.0.retain(|k| k.0 != key);
        if self.0.len() >= KEPT {
            self.0.remove(0);
        }
        self.0.push((key, v));
    }
}

#[derive(Default)]
struct LandState {
    ready: Kept<Arc<Land>>,
    /// Signature of the dataset that is being read: one at a time.
    running: Option<String>,
    failed: Option<(String, String)>,
}

/// The last answers. The key of the values is the dataset, the source, its
/// version and its description.
#[derive(Default)]
pub struct Cache {
    land: Mutex<LandState>,
    changed: Notify,
    values: Mutex<Kept<Arc<Answer>>>,
}

#[cfg(test)]
impl Cache {
    /// As if the borders of some dataset were being read, for ever.
    pub fn hold(&self) {
        lock(&self.land).running = Some("another".into());
    }
}

/// So long a request waits for the borders before it is told to come again.
/// It holds no thread meanwhile.
const PATIENCE: Duration = Duration::from_secs(3);
/// What reading the borders of a dataset costs, in heavy requests.
const BORDERS: f64 = 5.0;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Of a region the sum of its districts: the border of a region on the shore
/// goes through the sea, those of the districts do not.
fn areas(borders: &[Border]) -> Vec<Option<f64>> {
    let own: BTreeMap<u64, f64> = borders.iter().map(|b| (b.id, b.area / 1e6)).collect();
    let mut out: Vec<Option<f64>> = ALL.iter().map(|r| own.get(&r.osm).copied()).collect();
    for level in [Level::District, Level::Region] {
        for (i, parent) in ALL.iter().enumerate() {
            let parts: Vec<usize> = ALL
                .iter()
                .enumerate()
                .filter(|(_, r)| r.parent().is_some_and(|p| p.code == parent.code))
                .map(|(n, _)| n)
                .collect();
            let of_this = parts.first().is_some_and(|n| match level {
                Level::District => ALL[*n].level == Level::District,
                _ => ALL[*n].level != Level::District,
            });
            if of_this {
                // Without one of them the sum is not the area.
                let sum: Option<f64> = parts.iter().map(|n| out[*n]).sum();
                out[i] = sum.or(out[i]);
            }
        }
    }
    out
}

fn geojson(borders: &[Border]) -> Value {
    let codes: BTreeMap<u64, usize> = ALL.iter().enumerate().map(|(i, r)| (r.osm, i)).collect();
    let features = borders.iter().filter_map(|b| {
        let r = &ALL[*codes.get(&b.id)?];
        Some(feature(r.code, r.level.id(), b.shape.iter()))
    });
    json!({ "type": "FeatureCollection", "features": features.collect::<Vec<_>>() })
}

/// The outlines the overview of the world shows the countries in.
fn outlines(d: &Dataset) -> Value {
    let mut taken = std::collections::HashSet::new();
    let features = places(Territories::Countries)
        .iter()
        .zip(countries::ALL.iter());
    let features = features.skip(1).filter_map(|(p, c)| {
        let lands = d.lands.as_ref()?;
        let at = c.at.iter().map(|a| Coord::from_degrees(a[0], a[1]));
        let shape: Vec<_> = at.flat_map(|a| lands.outline(a)).collect();
        // A state too small for the overview lies in the outline of another.
        let own = taken.insert(std::ptr::from_ref(*shape.first()?));
        own.then(|| feature(&p.code, p.level, shape.into_iter()))
    });
    json!({ "type": "FeatureCollection", "features": features.collect::<Vec<_>>() })
}

fn feature<'a>(code: &str, level: &str, shape: impl Iterator<Item = &'a Polygon>) -> Value {
    // 10 m: the lines have no more after they were simplified.
    let ring = |r: &Vec<Coord>| {
        let at = |c: &Coord| json!([short(c.lon_deg()), short(c.lat_deg())]);
        r.iter().chain(r.first()).map(at).collect::<Vec<_>>()
    };
    let polygon = |p: &Polygon| -> Vec<_> {
        std::iter::once(&p.outer)
            .chain(&p.holes)
            .map(ring)
            .collect()
    };
    json!({
        "type": "Feature",
        "id": code,
        "properties": { "level": level },
        "geometry": { "type": "MultiPolygon", "coordinates": shape.map(polygon).collect::<Vec<_>>() },
    })
}

fn short(v: f64) -> f64 {
    (v * 1e4).round() / 1e4
}

fn preparing() -> ApiError {
    ApiError::new(
        StatusCode::SERVICE_UNAVAILABLE,
        "preparing",
        "the borders of the map are not ready",
    )
    .retry(2)
}

fn measure(d: Option<&Dataset>, of: Territories) -> ApiResult<Land> {
    if of == Territories::Countries {
        let none = json!({ "type": "FeatureCollection", "features": [] });
        return Ok(Land {
            areas: Vec::new(),
            borders: Answer::new(&d.map_or(none, outlines), None)?,
        });
    }
    let borders = match d.and_then(|d| Some((d, d.features.as_ref()?))) {
        None => Vec::new(),
        Some((d, f)) => {
            let index = f.index().ok_or_else(preparing)?;
            // The country is only needed as a sum.
            let relations = ALL.iter().filter(|r| r.level != Level::Country);
            borders::read(&f.file, index, relations.map(|r| r.osm))
                .map_err(|e| corrupted(d, "features.jgf", e))?
        }
    };
    Ok(Land {
        areas: areas(&borders),
        borders: Answer::new(&geojson(&borders), None)?,
    })
}

/// The borders are read once for a version of the dataset, in a thread of
/// their own: on a slow disk it takes longer than a request may.
async fn land(
    app: &Arc<App>,
    d: Option<&Arc<Dataset>>,
    of: Territories,
    toll: &Toll,
) -> ApiResult<Arc<Land>> {
    let mut signature = d.map_or_else(String::new, |d| d.signature().to_hex().to_string());
    if of == Territories::Countries {
        signature.push_str(" countries");
    }
    let end = tokio::time::Instant::now() + PATIENCE;
    // An old failure is no answer to a new request.
    let mut started = false;
    loop {
        let changed = app.statistics.changed.notified();
        tokio::pin!(changed);
        // Before the look, or a change right after it would be missed.
        changed.as_mut().enable();
        if let Some(l) = look(app, d, of, &signature, &mut started, toll)? {
            return Ok(l);
        }
        if tokio::time::timeout_at(end, changed).await.is_err() {
            return Err(preparing());
        }
    }
}

/// The borders if they are there; else they are being read now, or those of
/// another dataset are and it is not yet the turn of these.
fn look(
    app: &Arc<App>,
    d: Option<&Arc<Dataset>>,
    of: Territories,
    signature: &str,
    started: &mut bool,
    toll: &Toll,
) -> ApiResult<Option<Arc<Land>>> {
    let mut now = lock(&app.statistics.land);
    if let Some(l) = now.ready.get(signature) {
        return Ok(Some(l));
    }
    if of == Territories::Kato
        && let Some(d) = d
        && let Some(f) = &d.features
        && f.index().is_none()
    {
        drop(now);
        app.catalog.want(d);
        return Err(preparing());
    }
    match &now.running {
        Some(r) => {
            *started |= r == signature;
            return Ok(None);
        }
        None => {
            if let Some((_, why)) = now.failed.as_ref().filter(|f| *started && f.0 == signature) {
                return Err(ApiError::internal(why));
            }
        }
    }
    toll.open(app)?;
    toll.pay(app, BORDERS);
    *started = true;
    now.running = Some(signature.to_owned());
    now.failed = None;
    let (shared, d, key) = (app.clone(), d.cloned(), signature.to_owned());
    let work = move || {
        let done = catch_unwind(AssertUnwindSafe(|| measure(d.as_deref(), of)));
        let mut now = lock(&shared.statistics.land);
        now.running = None;
        match done {
            Ok(Ok(l)) => now.ready.put(key, Arc::new(l)),
            Ok(Err(e)) => now.failed = Some((key, format!("{e:?}"))),
            Err(_) => now.failed = Some((key, "the borders were not read".into())),
        }
        drop(now);
        shared.statistics.changed.notify_waiters();
    };
    let thread = std::thread::Builder::new().name("borders".into());
    if let Err(e) = thread.spawn(work) {
        now.running = None;
        return Err(ApiError::internal(e));
    }
    Ok(None)
}

/// A value by territory and year.
type Values = BTreeMap<(usize, i64), f64>;

/// `None` where a part of the formula is missing: never a zero.
fn derive(n: &Derived, of: &Values, people: &Values, areas: &[Option<f64>]) -> Values {
    let count = |i: usize, y: i64| people.get(&(i, y)).copied();
    let per = |i: usize, y: i64| match n.per {
        Per::Area => areas.get(i).copied().flatten(),
        Per::PeopleAtEnd => count(i, y + 1),
        Per::PeopleOnAverage => Some((count(i, y)? + count(i, y + 1)?) / 2.0),
    };
    let one = |(&(i, y), v): (&(usize, i64), &f64)| {
        let d = per(i, y).filter(|d| *d > 0.0)?;
        // The rest is not in the numbers it is made of.
        let v: f64 = format!("{:.5e}", v * n.times / d).parse().ok()?;
        Some(((i, y), v))
    };
    of.iter().filter_map(one).collect()
}

fn indicator(d: &Definition, id: &str, v: &Values, all: &[Place]) -> Option<Value> {
    let s = d.statistics.as_ref()?;
    let years: BTreeSet<i64> = v.keys().map(|k| k.1).collect();
    let levels: BTreeSet<&str> = v.keys().map(|k| all[k.0].level).collect();
    let mut out = if let Some(n) = s.derived.iter().find(|n| n.id == id) {
        let of = s.tables.iter().position(|t| t.id == n.of)?;
        let t = &s.tables[of];
        json!({
            "names": n.names, "unit": n.unit, "decimals": n.decimals, "period": t.period,
            "about": n.about, "page": t.page, "total": false,
            "derived": { "of": n.of, "per": n.per, "times": n.times },
        })
    } else {
        let t = s.tables.iter().find(|t| t.id == id)?;
        let p = d.mapping.props.iter().find(|p| p.id == id)?;
        json!({
            "names": p.names, "unit": p.unit, "decimals": t.decimals, "period": t.period,
            "about": t.about, "page": t.page, "total": t.total, "derived": null,
        })
    };
    out["id"] = json!(id);
    out["years"] = json!(years);
    out["levels"] = json!(levels);
    Some(out)
}

fn collect(
    d: &Definition,
    objects: &[Object],
    places: &[Place],
    areas: &[Option<f64>],
) -> Vec<(String, Values)> {
    let Some(s) = &d.statistics else {
        return Vec::new();
    };
    let key = dataengine::statistics::key(d);
    let places = places.iter().enumerate();
    let places: BTreeMap<&str, usize> = places.map(|(i, r)| (&*r.code, i)).collect();
    let mut all: BTreeMap<&str, Values> = BTreeMap::new();
    for o in objects {
        let code = o.props.get(key).and_then(Value::as_str);
        let year = o.props.get("year").and_then(Value::as_i64);
        // A newer table of territories may have what this one has not.
        let (Some(&i), Some(year)) = (code.and_then(|c| places.get(c)), year) else {
            continue;
        };
        for t in &s.tables {
            if let Some(v) = o.props.get(&t.id).and_then(Value::as_f64) {
                all.entry(&t.id).or_default().insert((i, year), v);
            }
        }
    }
    let none = Values::new();
    let people = all.get("population").unwrap_or(&none);
    let mut out = Vec::new();
    for t in &s.tables {
        let Some(own) = all.get(&*t.id) else { continue };
        out.push((t.id.clone(), own.clone()));
        for n in s.derived.iter().filter(|n| n.of == t.id) {
            let v = derive(n, own, people, areas);
            if !v.is_empty() {
                out.push((n.id.clone(), v));
            }
        }
    }
    out
}

fn answer(
    s: &SourceState,
    objects: &[Object],
    places: &[Place],
    areas: &[Option<f64>],
    d: Option<&Dataset>,
) -> ApiResult<Value> {
    let def = &s.definition;
    let all = collect(def, objects, places, areas);
    let indicators: Vec<Value> = all
        .iter()
        .filter_map(|(id, v)| indicator(def, id, v, places))
        .collect();
    let years: Vec<Vec<i64>> = all
        .iter()
        .map(|(_, v)| {
            let y: BTreeSet<i64> = v.keys().map(|k| k.1).collect();
            y.into_iter().collect()
        })
        .collect();
    let units: Vec<Value> = places
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let mut values = serde_json::Map::new();
            for ((id, v), years) in all.iter().zip(&years) {
                let own: Vec<_> = years.iter().map(|y| v.get(&(i, *y))).collect();
                if own.iter().any(Option::is_some) {
                    values.insert(id.clone(), json!(own));
                }
            }
            json!({
                "code": r.code,
                "level": r.level,
                "parent": r.parent,
                "names": r.names,
                "at": r.at,
                "object": r.object,
                "area": areas.get(i).copied().flatten().map(|a| (a * 10.0).round() / 10.0),
                "values": values,
            })
        })
        .collect();
    let v = s.current.as_ref();
    Ok(json!({
        "source": {
            "id": def.id,
            "names": def.names,
            "about": def.about,
            "license": def.license.id,
            "attribution": def.license.attribution,
            "url": def.license.url,
            "version": v.map(|v| v.version),
            "fetched": v.map(|v| super::time(v.fetched)),
        },
        // Whose borders and areas these are.
        "map": d.map(|d| json!({
            "dataset": d.manifest.id,
            "version": d.manifest.version,
            "sources": d.manifest.sources,
        })),
        "indicators": indicators,
        "units": units,
    }))
}

#[derive(Deserialize)]
pub struct Params {
    dataset: Option<String>,
    /// Of the regions of the world: two letters. Without it the countries
    /// themselves are told of.
    country: Option<String>,
}

/// The regions of one country, or the countries that have some, with what is
/// known of them.
struct Parts {
    places: Vec<Place>,
    /// Square kilometres of land.
    areas: Vec<Option<f64>>,
    objects: Vec<Object>,
}

fn parts(app: &App, toll: &Toll, source: &str, country: Option<&str>) -> ApiResult<Parts> {
    if country.is_some_and(|c| c.len() != 2 || !c.bytes().all(|b| b.is_ascii_uppercase())) {
        return Err(ApiError::bad_request("country is two capital letters"));
    }
    const OF_ALL: &str = "country";
    let query = dataengine::Query {
        categories: std::iter::once(OF_ALL)
            .chain(country)
            .map(Into::into)
            .collect(),
        limit: usize::MAX,
        ..Default::default()
    };
    let (mut objects, _) = app.engine()?.query(source, &query).map_err(|e| match e {
        dataengine::Error::NotFound => ApiError::not_found(),
        e => ApiError::internal(e),
    })?;
    toll.pay_objects(app, objects.len() as u64);
    let text = |o: &Object, k: &str| o.props.get(k).and_then(Value::as_str).map(str::to_owned);
    let number = |o: &Object, k: &str| o.props.get(k).and_then(Value::as_f64);
    if let Some(c) = country {
        let other = |o: &Object| {
            o.category.as_deref() == Some(OF_ALL) && text(o, "iso").as_deref() != Some(c)
        };
        objects.retain(|o| !other(o));
    }
    let (mut places, mut areas) = (Vec::new(), Vec::new());
    for o in objects.iter().filter(|o| !o.props.contains_key("year")) {
        let Some(code) = text(o, "iso") else { continue };
        let whole = o.category.as_deref() == Some(OF_ALL);
        places.push(Place {
            code,
            level: if whole { "country" } else { "region" },
            parent: country.filter(|_| !whole).map(Into::into),
            names: o.names.clone(),
            at: [
                number(o, "lon").unwrap_or(0.0),
                number(o, "lat").unwrap_or(0.0),
            ],
            object: text(o, "object"),
        });
        areas.push(number(o, "area"));
    }
    if country.is_some() && places.len() < 2 {
        return Err(ApiError::not_found());
    }
    Ok(Parts {
        places,
        areas,
        objects,
    })
}

fn outlines_of(p: &Parts) -> Value {
    use dataengine::Shape;
    let features = p.objects.iter().filter_map(|o| {
        let rings = match &o.geometry {
            Shape::MultiPolygon(m) => json!(m),
            Shape::Polygon(p) => json!([p]),
            _ => return None,
        };
        Some(json!({
            "type": "Feature",
            "id": o.props.get("iso")?,
            "properties": { "level": "region" },
            "geometry": { "type": "MultiPolygon", "coordinates": rings },
        }))
    });
    json!({ "type": "FeatureCollection", "features": features.collect::<Vec<_>>() })
}

/// The answer for the regions of the world; `borders` or values.
fn of_regions(
    app: &App,
    toll: &Toll,
    s: &SourceState,
    country: Option<&str>,
    borders: bool,
) -> ApiResult<Arc<Answer>> {
    let of = (&s.definition, &s.current, country, borders);
    let text = serde_json::to_vec(&of).map_err(ApiError::internal)?;
    let key = blake3::hash(&text).to_hex().to_string();
    if let Some(a) = lock(&app.statistics.values).get(&key) {
        return Ok(a);
    }
    toll.open(app)?;
    let p = parts(app, toll, &s.definition.id, country)?;
    let v = if borders {
        outlines_of(&p)
    } else {
        answer(s, &p.objects, &p.places, &p.areas, None)?
    };
    let a = Answer::new(&v, None)?;
    lock(&app.statistics.values).put(key, a.clone());
    Ok(a)
}

/// The source, if it has statistics and may be seen, and the dataset.
fn asked(
    app: &App,
    p: &Principal,
    source: &str,
    q: &Params,
) -> ApiResult<(Arc<SourceState>, Option<Arc<Dataset>>)> {
    let s = app.shown_source(source, p)?;
    if s.definition.statistics.is_none() || s.current.is_none() {
        return Err(ApiError::not_found());
    }
    let id = q.dataset.as_deref();
    let d = match territories(&s.definition) {
        Territories::Kato => dataset(app, id, "KZ")?,
        // Of a single country there is no map of all.
        Territories::Countries => maps(app, id, None)?.world.map(|w| w.base.clone()),
        Territories::Regions => None,
    };
    Ok((s, d))
}

pub async fn values(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(source): Path<String>,
    Query(q): Query<Params>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let toll = app.toll(&p, ip.0);
    let country = q.country.clone();
    let (shared, id) = (app.clone(), source.clone());
    let look = move || asked(&shared, &p, &id, &q);
    let (s, d) = app.source_pool.run(look).await??;
    if territories(&s.definition) == Territories::Regions {
        let shared = app.clone();
        let work = move || of_regions(&shared, &toll, &s, country.as_deref(), false);
        return Ok(app.source_pool.run(work).await??.send(&headers));
    }
    let land = land(&app, d.as_ref(), territories(&s.definition), &toll).await?;
    let shared = app.clone();
    app.source_pool
        .run(move || {
            let app = shared;
            let key = {
                let map = d.as_ref().map(|d| d.signature().to_hex().to_string());
                let of = (map, &s.definition, &s.current);
                let text = serde_json::to_vec(&of).map_err(ApiError::internal)?;
                blake3::hash(&text).to_hex().to_string()
            };
            if let Some(a) = lock(&app.statistics.values).get(&key) {
                return Ok(a.send(&headers));
            }
            toll.open(&app)?;
            let all = dataengine::Query {
                limit: usize::MAX,
                ..Default::default()
            };
            let engine = app.engine()?;
            let (objects, _) = engine.query(&source, &all).map_err(|e| match e {
                dataengine::Error::NotFound => ApiError::not_found(),
                e => ApiError::internal(e),
            })?;
            toll.pay_objects(&app, objects.len() as u64);
            let a = Answer::new(
                &answer(
                    &s,
                    &objects,
                    places(territories(&s.definition)),
                    &land.areas,
                    d.as_deref(),
                )?,
                None,
            )?;
            lock(&app.statistics.values).put(key, a.clone());
            Ok(a.send(&headers))
        })
        .await?
}

pub async fn borders(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(source): Path<String>,
    Query(q): Query<Params>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let toll = app.toll(&p, ip.0);
    let country = q.country.clone();
    let shared = app.clone();
    let look = move || asked(&shared, &p, &source, &q);
    let (s, d) = app.source_pool.run(look).await??;
    if territories(&s.definition) == Territories::Regions {
        let shared = app.clone();
        let work = move || of_regions(&shared, &toll, &s, country.as_deref(), true);
        return Ok(app.source_pool.run(work).await??.send(&headers));
    }
    let land = land(&app, d.as_ref(), territories(&s.definition), &toll).await?;
    Ok(land.borders.send(&headers))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(code: &str) -> usize {
        ALL.iter().position(|r| r.code == code).unwrap()
    }

    #[test]
    fn the_oldest_is_forgotten() {
        let mut k = Kept::default();
        for i in 0..KEPT {
            k.put(i.to_string(), i);
        }
        assert_eq!(k.get("0"), Some(0));
        k.put("new".into(), 99);
        assert_eq!((k.get("0"), k.get("1")), (Some(0), None));
        k.put("0".into(), 5);
        assert_eq!(
            (k.get("0"), k.get("2"), k.0.len()),
            (Some(5), Some(2), KEPT)
        );
    }

    #[test]
    fn areas_of_regions_are_those_of_their_districts() {
        let border = |r: &dataengine::statistics::regions::Region, km2: f64| Border {
            id: r.osm,
            area: km2 * 1e6,
            shape: Vec::new(),
        };
        let mut all: Vec<Border> = ALL
            .iter()
            .filter(|r| r.level != Level::Country)
            .map(|r| {
                border(
                    r,
                    if r.level == Level::District {
                        10.0
                    } else {
                        9999.0
                    },
                )
            })
            .collect();
        let a = areas(&all);
        let (atyrau, districts) = (place("230000000"), 8.0);
        assert_eq!(a[atyrau], Some(10.0 * districts));
        assert_eq!(a[0], Some(228.0 * 10.0));
        // One district is not on the map: its region has its own border.
        let gone = &ALL[place("231000000")];
        all.retain(|b| b.id != gone.osm);
        let a = areas(&all);
        assert_eq!(a[atyrau], Some(9999.0));
        assert_eq!(a[place("231000000")], None);
        assert_eq!(areas(&[]), vec![None; ALL.len()]);
    }

    #[test]
    fn what_is_counted() {
        let n = |per, times| Derived {
            id: "x".into(),
            names: Default::default(),
            unit: String::new(),
            of: "y".into(),
            per,
            times,
            decimals: 0,
            about: Default::default(),
        };
        let of: Values = [((1, 2024), 300.0), ((1, 2025), 330.0), ((2, 2024), 5.0)].into();
        let people: Values = [((1, 2024), 1000.0), ((1, 2025), 2000.0), ((2, 2025), 0.0)].into();
        let areas = [None, Some(4.0), None];
        let of_area = derive(&n(Per::Area, 1.0), &of, &people, &areas);
        assert_eq!(of_area, [((1, 2024), 75.0), ((1, 2025), 82.5)].into());
        let end = derive(&n(Per::PeopleAtEnd, 10_000.0), &of, &people, &areas);
        // The population after 2025 is not known yet, that of the second is 0.
        assert_eq!(end, [((1, 2024), 1500.0)].into());
        let mean = derive(&n(Per::PeopleOnAverage, 1000.0), &of, &people, &areas);
        assert_eq!(mean, [((1, 2024), 200.0)].into());
    }
}
