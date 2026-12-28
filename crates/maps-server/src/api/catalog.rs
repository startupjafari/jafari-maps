//! The catalogue of layers and the marks of the layers in a window.

use super::geo::{corrupted, lang, parse_bbox, unknown_dataset};
use super::world::whole;
use crate::App;
use crate::auth::{Ip, Principal};
use crate::catalog::index::LayerIndex;
use crate::catalog::marks::Window;
use crate::catalog::overview::{self, Overview};
use crate::catalog::same::{self, Peer, Same};
use crate::catalog::table::LAYERS;
use crate::catalog::{self, Ask, Known, LANGS, Marks, View};
use crate::data::Dataset;
use crate::error::{ApiError, ApiResult, Query};
use crate::shown::Shown;
use crate::store::{Theme, now};
use crate::web::none_match;
use crate::world::World;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use dataengine::SourceState;
use geocore::mercator::WorldPoint;
use geocore::{BBox, Coord};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;

pub(super) const MAX_LAYERS: usize = 12;
pub(super) const MAX_CATEGORIES: usize = 64;

/// Changes with the form of the answer about objects: a browser must not be
/// told that its old one is still good.
pub const OBJECTS_FORMAT: &[u8] = b"objects 3";

/// Datasets asked to get ready by one request.
pub(super) const WANTED: usize = 4;

/// What the layers of the map are made of.
pub(super) struct Maps {
    pub list: Vec<Arc<Dataset>>,
    /// Datasets of the window that are not in the list: their overviews are
    /// enough.
    pub far: usize,
    pub world: Option<Arc<World>>,
}

/// The named dataset or the most specific; in the world, those in the box.
pub(super) fn maps(app: &App, id: Option<&str>, area: Option<[f64; 4]>) -> ApiResult<Maps> {
    if let Some(w) = whole(app, id)? {
        let list = match area {
            None => w.members.clone(),
            Some([west, south, east, north]) => {
                let area = BBox {
                    min: Coord::from_degrees(west, south),
                    max: Coord::from_degrees(east, north),
                };
                let mut sets = w.partition.sets_in(&area);
                let middle = w.partition.owner(area.center());
                sets.sort_by_key(|n| (Some(*n) != middle, *n));
                sets.into_iter().map(|n| w.members[n].clone()).collect()
            }
        };
        return Ok(Maps {
            list: list.into_iter().filter(|d| d.features.is_some()).collect(),
            far: 0,
            world: Some(w),
        });
    }
    let one = match id {
        Some(id) => {
            // The categories are those of the Earth.
            let d = app.catalog.get(id).filter(|d| d.on_earth());
            Some(d.ok_or_else(unknown_dataset)?)
        }
        None => {
            let all = app.catalog.all();
            all.into_iter().find(|d| d.features.is_some())
        }
    };
    Ok(Maps {
        list: one.into_iter().collect(),
        far: 0,
        world: None,
    })
}

/// The dataset with the borders of a country: the named one or the most
/// specific, in the world the member that is this country.
pub(super) fn dataset(
    app: &App,
    id: Option<&str>,
    country: &str,
) -> ApiResult<Option<Arc<Dataset>>> {
    let m = maps(app, id, None)?;
    let of = |d: &Arc<Dataset>| {
        let t = d.territory.as_ref();
        t.is_some_and(|t| t.countries.iter().any(|c| c == country))
    };
    Ok(match m.world {
        Some(_) => m.list.into_iter().find(of),
        None => m.list.into_iter().next(),
    })
}

impl Maps {
    pub fn ready(&self) -> impl Iterator<Item = (&Arc<Dataset>, &LayerIndex)> {
        self.list.iter().filter_map(|d| match ready(d) {
            Ready::Yes(i) => Some((d, i)),
            _ => None,
        })
    }

    /// How the objects of a dataset look from afar.
    fn overview(&self, d: &Dataset) -> Option<Arc<Overview>> {
        self.world.as_ref()?;
        d.features.as_ref()?.overview()
    }

    /// Takes the datasets out of the list whose overviews are enough.
    fn take_far(&mut self) -> Vec<Arc<Overview>> {
        let mut out = Vec::new();
        if self.world.is_some() && self.list.len() > 1 {
            let list = std::mem::take(&mut self.list);
            for d in list {
                match self.overview(&d) {
                    Some(o) => out.push(o),
                    None => self.list.push(d),
                }
            }
        }
        self.far = out.len();
        out
    }

    /// How many are not ready yet; they are asked to be.
    pub fn wait(&self, app: &App, most: usize) -> usize {
        let soon = self.list.iter().filter(|d| matches!(ready(d), Ready::Soon));
        let soon: Vec<_> = soon.collect();
        for d in soon.iter().filter(|d| d.on_demand()).take(most) {
            app.catalog.want(d);
        }
        soon.len()
    }

    /// A layer of the map or a theme over it in the datasets that are ready;
    /// `names` are what matches in each of them. An object near a border is
    /// taken from one dataset only.
    pub fn parts<'a>(
        &'a self,
        ready: &[(&'a Arc<Dataset>, &'a LayerIndex)],
        names: &'a [catalog::Matching],
        id: &str,
        theme: Option<&Theme>,
    ) -> Vec<catalog::Part<'a>> {
        // Even when only one of them is left: the others are seen from afar.
        let several = self.list.len() + self.far > 1;
        let builtin = LAYERS.iter().find(|l| l.id == id);
        let one = |((d, index), names): (&(&'a Arc<Dataset>, &'a LayerIndex), &'a _)| {
            let view = match (theme, builtin) {
                (Some(t), _) => View::theme(t, index.kinds()),
                (None, l) => View::builtin(l?, index.kinds()),
            };
            let own = self.world.as_deref().filter(|_| several).map(|w| {
                let id = &d.manifest.id;
                let me = w.members.iter().position(|m| m.manifest.id == *id);
                let own = move |p: WorldPoint| w.partition.owner(p.to_coord()) == me;
                Box::new(own) as Box<dyn Fn(WorldPoint) -> bool>
            });
            Some(catalog::Part {
                index,
                view,
                names,
                own,
            })
        };
        ready.iter().zip(names).filter_map(one).collect()
    }
}

/// Names of every dataset that have the words.
pub(super) fn matching(
    ready: &[(&Arc<Dataset>, &LayerIndex)],
    words: &[String],
) -> ApiResult<Vec<catalog::Matching>> {
    let one = |(d, index): &(&Arc<Dataset>, &LayerIndex)| {
        catalog::matching(index, words).map_err(|e| corrupted(d, "layer index", e))
    };
    ready.iter().map(one).collect()
}

enum Ready<'a> {
    Yes(&'a LayerIndex),
    /// It is being built.
    Soon,
    /// There are no features, or they could not be indexed.
    Never,
}

fn ready(d: &Dataset) -> Ready<'_> {
    match &d.features {
        None => Ready::Never,
        Some(f) => match f.layers() {
            None => Ready::Soon,
            Some(None) => Ready::Never,
            Some(Some(i)) => Ready::Yes(i),
        },
    }
}

#[derive(Deserialize)]
pub struct CatalogParams {
    dataset: Option<String>,
}

pub async fn catalog(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
    Query(q): Query<CatalogParams>,
) -> ApiResult<Json<Value>> {
    let maps = maps(&app, q.dataset.as_deref(), None)?;
    let shared = app.clone();
    app.search_pool
        .run(move || {
            let shown = shared.shown(&p)?;
            let mut layers = Vec::new();
            let over_map: Vec<&Theme> = shown
                .themes
                .iter()
                .filter(|t| t.source.is_none())
                .map(|t| &**t)
                .collect();
            let now = now();
            let mut counted = 0;
            for d in &maps.list {
                let far = maps.overview(d);
                let known = match (&far, ready(d)) {
                    (Some(o), _) => Known::Far(o),
                    (None, Ready::Yes(i)) => Known::Near(i),
                    _ => continue,
                };
                let own = catalog::map_layers(d, &known, &over_map, now)
                    .map_err(|e| corrupted(d, "layer index", e))?;
                catalog::add_layers(&mut layers, own);
                counted += 1;
            }
            // One is enough to know the layers.
            maps.wait(&shared, usize::from(counted == 0));
            let never =
                |d: &&Arc<Dataset>| matches!(ready(d), Ready::Never) && maps.overview(d).is_none();
            let waiting = maps.list.len() - maps.list.iter().filter(never).count() - counted;
            let some_later = maps.list.iter().any(|d| d.on_demand());
            let preparing = waiting > 0 && (counted == 0 || !some_later);
            for s in shown.sources.iter().filter(|s| catalog::listed(s)) {
                if s.definition.grid.is_some() {
                    let mut list = catalog::model_layers(s);
                    let poles = shared.engine()?.poles(&s.definition.id).unwrap_or_default();
                    for (l, p) in list.iter_mut().zip(poles) {
                        if l["raster"].is_object() {
                            l["raster"]["poles"] = json!(p);
                        }
                    }
                    layers.extend(list);
                    continue;
                }
                layers.push(catalog::source_layer(s, None));
                let over = |t: &&Arc<Theme>| t.source.as_ref() == Some(&s.definition.id);
                for t in shown.themes.iter().filter(over) {
                    layers.push(catalog::source_layer(s, Some(t)));
                }
            }
            let mut out = json!({
                "groups": catalog::groups(&layers),
                "layers": layers,
                "preparing": preparing,
            });
            if waiting > 0 && !preparing {
                // The numbers of objects are those of some countries only.
                out["counted"] = json!([counted, maps.list.len()]);
            }
            Ok(Json(out))
        })
        .await?
}

#[derive(Deserialize)]
pub struct ObjectParams {
    dataset: Option<String>,
    layers: String,
    bbox: String,
    zoom: f64,
    /// How many layers are on the map, if the others are asked for apart.
    among: Option<usize>,
    /// Layers on the map together with these, but asked for apart: a list of
    /// [`Beside`] in JSON. Events they show are not repeated here.
    with: Option<String>,
    q: Option<String>,
    lang: Option<String>,
}

/// A layer as it is on the map.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Beside {
    layer: String,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    q: String,
}

fn parse_with(s: &str) -> Option<Vec<Beside>> {
    let all: Vec<Beside> = serde_json::from_str(s).ok()?;
    let ok = |b: &Beside| {
        word(&b.layer)
            && b.categories.len() <= MAX_CATEGORIES
            && b.categories.iter().all(|c| word(c))
            && b.q.chars().count() <= 200
    };
    (all.len() <= MAX_LAYERS && all.iter().all(ok)).then_some(all)
}

pub(super) fn words(q: &str) -> Vec<String> {
    let q = geosearch::normalize(q);
    q.split_whitespace().map(str::to_owned).collect()
}

pub(super) fn word(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

/// The source of a layer and what a theme takes from it; `None` for the map
/// and for what may not be seen.
pub(super) fn source_of<'a>(shown: &'a Shown, id: &'a str) -> Option<(&'a str, &'a [String])> {
    match shown.themes.iter().find(|t| t.id == id) {
        Some(t) => Some((t.source.as_deref()?, &t.filter.categories)),
        None if LAYERS.iter().any(|l| l.id == id) => None,
        None => Some((id, &[])),
    }
}

pub(super) fn count(s: &SourceState) -> u64 {
    s.current.as_ref().map_or(0, |v| v.objects)
}

/// A layer that is asked for: its id, categories and words.
pub(super) type Asked<'a> = (&'a String, &'a Vec<String>, &'a [String]);

/// What the layers on the map show of the events their sources share.
#[derive(Default)]
pub(super) struct Together {
    pub on_map: Vec<Peer>,
    /// Layer that is asked for → its place in `on_map`.
    own: BTreeMap<String, usize>,
    /// By source; only where another one on the map may have the same events.
    pub same: BTreeMap<String, Arc<Same>>,
    /// Objects gone through for the words.
    pub read: u64,
}

impl Together {
    /// Blocking.
    pub fn of(
        app: &App,
        shown: &Shown,
        asked: &[Asked],
        with: &[Beside],
    ) -> dataengine::Result<Self> {
        let mut out = Self::default();
        let Some(engine) = &app.engine else {
            return Ok(out);
        };
        let beside: Vec<_> = with.iter().map(|b| (b, words(&b.q))).collect();
        let layers = asked.iter().map(|(id, c, q)| (*id, *c, *q, true));
        let beside = beside
            .iter()
            .filter(|(b, _)| asked.iter().all(|a| *a.0 != b.layer))
            .map(|(b, q)| (&b.layer, &b.categories, &q[..], false));
        // Layer, its source and group, what it shows, whether it is asked for.
        let layers: Vec<_> = layers
            .chain(beside)
            .filter_map(|(id, categories, words, asked)| {
                let (source, only) = source_of(shown, id)?;
                let mut all = shown.sources.iter();
                let state = all.find(|s| s.definition.id == source)?;
                let group = same::group(state)?;
                Some((id, state, group, only, categories, words, asked))
            })
            .collect();
        for (id, state, group, only, categories, words, asked) in &layers {
            let source = &state.definition.id;
            let others = |l: &&(_, &Arc<SourceState>, &str, _, _, _, _)| {
                l.2 == *group && l.1.definition.id != *source
            };
            if layers.iter().find(others).is_none() {
                continue;
            }
            let Some(categories) = catalog::chosen(only, categories) else {
                continue;
            };
            let found = match words {
                [] => None,
                words => {
                    let q = dataengine::Query {
                        text: Some(words.join(" ")),
                        limit: usize::MAX,
                        ..Default::default()
                    };
                    out.read += count(state);
                    let (objects, _) = engine.query(source, &q)?;
                    Some(objects.into_iter().map(|o| o.id).collect())
                }
            };
            if *asked {
                out.own.insert((*id).clone(), out.on_map.len());
                if let Some(s) = app.same.get(engine, &shown.sources, state)? {
                    out.same.insert(source.clone(), s);
                }
            }
            out.on_map.push(Peer {
                source: source.clone(),
                categories,
                found,
            });
        }
        Ok(out)
    }
}

/// `education:school+college,banks`: layers and their chosen categories.
fn parse_layers(s: &str) -> Option<Vec<(String, Vec<String>)>> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for part in s.split(',') {
        let (id, categories) = match part.split_once(':') {
            // In a query string `+` stands for a space.
            Some((id, c)) => (id, c.split(['+', ' ']).map(str::to_owned).collect()),
            None => (part, Vec::new()),
        };
        let ok = word(id)
            && categories.len() <= MAX_CATEGORIES
            && categories.iter().all(|c: &String| word(c))
            && out.iter().all(|l| l.0 != id)
            && out.len() < MAX_LAYERS;
        if !ok {
            return None;
        }
        out.push((id.to_owned(), categories));
    }
    Some(out)
}

pub async fn objects(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Query(q): Query<ObjectParams>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let asked = parse_layers(&q.layers).ok_or_else(|| {
        ApiError::bad_request("layers is 1 to 12 different ids, id:category+category")
    })?;
    let bbox = parse_bbox(&q.bbox)
        .ok_or_else(|| ApiError::bad_request("bbox is west,south,east,north"))?;
    if !(0.0..=24.0).contains(&q.zoom) {
        return Err(ApiError::bad_request("zoom is 0 to 24"));
    }
    let text = q.q.unwrap_or_default();
    if text.chars().count() > 200 {
        return Err(ApiError::bad_request("q is longer than 200 characters"));
    }
    let lang = lang(q.lang)?;
    let lang = LANGS.iter().position(|l| *l == lang).unwrap_or(1);
    let among = q.among.unwrap_or(asked.len());
    if !(1..=MAX_LAYERS).contains(&among) {
        return Err(ApiError::bad_request("among is 1 to 12"));
    }
    let window = Window::new(bbox, q.zoom, among);
    // Groups are of whole cells: a country that only reaches one of them counts.
    let mut maps = maps(&app, q.dataset.as_deref(), Some(window.cells_bbox()))?;
    let with = parse_with(q.with.as_deref().unwrap_or("[]")).ok_or_else(|| {
        ApiError::bad_request("with is a JSON list of up to 12 {layer, categories, q}")
    })?;
    let words = words(&text);
    // Most of the world is answered without opening the countries. What is
    // left is made ready by itself, but one that is asked for is sooner.
    let far = match words.is_empty() && overview::enough(&window) {
        true => maps.take_far(),
        false => Vec::new(),
    };

    // Built-in layers are the same for everybody who sees the map and change
    // only with the dataset. Everything else is answered anew.
    let builtin = |id: &str| LAYERS.iter().find(|l| l.id == id);
    let same_for_all = asked.iter().all(|l| builtin(&l.0).is_some());
    let waiting = match asked.iter().any(|l| builtin(&l.0).is_some()) {
        true => maps.wait(&app, WANTED),
        // Themes are not looked up yet: they may be of the map.
        false => maps.wait(&app, 1),
    };
    let etag = match maps.list.is_empty() && far.is_empty() {
        false if same_for_all && waiting == 0 => {
            let mut h = blake3::Hasher::new();
            h.update(OBJECTS_FORMAT);
            if let Some(w) = &maps.world {
                h.update(w.version.as_bytes());
            }
            for d in &maps.list {
                h.update(d.signature().as_bytes());
            }
            for o in &far {
                h.update(o.key().as_bytes());
            }
            let program = env!("CARGO_PKG_VERSION");
            let rest = (
                program,
                &asked,
                bbox.map(f64::to_bits),
                (window.zoom, among),
                &words,
                lang,
            );
            h.update(format!("{rest:?}").as_bytes());
            Some(format!("\"{}\"", &h.finalize().to_hex()[..32]))
        }
        _ => None,
    };
    if let Some(tag) = etag.as_ref().filter(|t| none_match(&headers, t)) {
        return Ok(cached(StatusCode::NOT_MODIFIED.into_response(), tag));
    }

    let shared = app.clone();
    // Sources are read apart from the map and the search, and paid for by
    // what was read.
    let toll = app.toll(&p, ip.0);
    let pool = if same_for_all {
        &app.search_pool
    } else {
        &app.source_pool
    };
    let answer = pool
        .run_with(move |cancel| {
            // Not before the queue: what waits there may be more than is left.
            if !same_for_all {
                toll.open(&shared)?;
            }
            let shown = shared.shown(&p)?;
            let ready: Vec<_> = maps.ready().collect();
            // The words are looked for once for all layers.
            let mut names: Option<Vec<catalog::Matching>> = None;
            let mut out: BTreeMap<String, Marks> = BTreeMap::new();
            let mut missing = false;
            let all: Vec<Asked> = asked.iter().map(|(id, c)| (id, c, &words[..])).collect();
            let together = match Together::of(&shared, &shown, &all, &with) {
                Ok(t) => t,
                // Removed a moment ago.
                Err(dataengine::Error::NotFound) => Together::default(),
                Err(e) => return Err(ApiError::internal(e)),
            };
            toll.pay_objects(&shared, together.read);
            for (id, categories) in &asked {
                if cancel.is_cancelled() {
                    return Err(ApiError::internal("nobody waits for the marks"));
                }
                let ask = Ask {
                    window: &window,
                    categories,
                    words: &words,
                    lang,
                };
                let theme = shown.themes.iter().find(|t| t.id == *id);
                let (source, only) = match theme {
                    Some(t) => (t.source.as_deref(), &t.filter.categories[..]),
                    None if builtin(id).is_some() => (None, &[][..]),
                    None => (Some(id.as_str()), &[][..]),
                };
                let marks = match source {
                    Some(source) => {
                        let mut all = shown.sources.iter();
                        let found = all.find(|s| s.definition.id == source);
                        let (Some(s), Some(engine)) =
                            (found.filter(|s| s.current.is_some()), &shared.engine)
                        else {
                            continue; // hidden, unknown or without data
                        };
                        let (all, now) = (&together.on_map, now());
                        let same = together.same.get(source);
                        let repeats =
                            |o: &str| same.is_some_and(|s| s.repeats(source, o, all, now));
                        match catalog::source_marks(engine, &s.definition, only, &ask, repeats) {
                            Ok(mut m) => {
                                let read = if words.is_empty() { m.read } else { count(s) };
                                toll.pay_objects(&shared, read);
                                if let (Some(s), Some(n)) = (same, together.own.get(id)) {
                                    m.repeated_all = s.repeated(&all[*n], all, now);
                                }
                                m
                            }
                            // Removed a moment ago.
                            Err(dataengine::Error::NotFound) => continue,
                            Err(e) => return Err(ApiError::internal(e)),
                        }
                    }
                    None => {
                        if ready.is_empty() && far.is_empty() {
                            missing |= waiting > 0;
                            continue;
                        }
                        if names.is_none() {
                            names = Some(matching(&ready, &words)?);
                        }
                        let names = names.as_deref().unwrap_or_default();
                        let parts = maps.parts(&ready, names, id, theme.map(|t| &**t));
                        let view = |o: &Overview| match theme {
                            Some(t) => Some(View::theme(t, o.kinds())),
                            None => builtin(id).map(|l| View::builtin(l, o.kinds())),
                        };
                        let far = far.iter().filter_map(|o| Some((&**o, view(o)?)));
                        let far: Vec<_> = far.collect();
                        if parts.is_empty() && far.is_empty() {
                            continue;
                        }
                        catalog::map_marks(&parts, &far, &ask).map_err(ApiError::internal)?
                    }
                };
                out.insert(id.clone(), marks);
            }
            if missing && out.is_empty() {
                return Err(ApiError::new(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "preparing",
                    "the layers of the map are not ready",
                )
                .retry(1));
            }
            let mut answer = json!({ "layers": out });
            if waiting > 0 && !missing {
                // Some countries in the window are not ready yet.
                answer["partial"] = json!(true);
            }
            serde_json::to_vec(&answer).map_err(ApiError::internal)
        })
        .await??;
    let json = HeaderValue::from_static("application/json");
    let r = ([(header::CONTENT_TYPE, json)], answer).into_response();
    Ok(match etag {
        Some(tag) => cached(r, &tag),
        None => r,
    })
}

/// To be asked again every time, so that the access is checked every time.
fn cached(mut r: Response, etag: &str) -> Response {
    let h = r.headers_mut();
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-cache"),
    );
    h.append(
        header::VARY,
        HeaderValue::from_static("Cookie, Authorization"),
    );
    if let Ok(v) = HeaderValue::from_str(etag) {
        h.insert(header::ETAG, v);
    }
    r
}

/// The objects of a layer of the map around something: how many there are
/// within `km` by `distance`, and the nearest. The answer also says whether
/// all countries of the box were ready. `None`: there is no such layer.
pub(super) fn near(
    app: &App,
    layer: &str,
    window: [f64; 4],
    km: f64,
    distance: &dyn Fn([f64; 2]) -> f64,
    most: usize,
    lang: usize,
) -> ApiResult<Option<(u64, Vec<catalog::near::Neighbour>, bool)>> {
    let Some(def) = LAYERS.iter().find(|l| l.id == layer) else {
        return Ok(None);
    };
    let maps = maps(app, None, Some(window))?;
    let complete = maps.wait(app, WANTED) == 0;
    let several = maps.list.len() > 1;
    let mut parts = Vec::new();
    for (d, index) in maps.ready() {
        let own = maps.world.as_deref().filter(|_| several).map(|w| {
            let me = w
                .members
                .iter()
                .position(|m| m.manifest.id == d.manifest.id);
            let own = move |p: WorldPoint| w.partition.owner(p.to_coord()) == me;
            Box::new(own) as Box<dyn Fn(WorldPoint) -> bool>
        });
        parts.push(catalog::Part {
            index,
            view: View::builtin(def, index.kinds()),
            names: &None,
            own,
        });
    }
    let (count, list) = catalog::near::near(&parts, window, km, distance, most, lang)
        .map_err(ApiError::internal)?;
    Ok(Some((count, list, complete)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layers_beside() {
        let one = r#"[{"layer":"a-b","categories":["m4"],"q":"Ал \"маты"},{"layer":"c"}]"#;
        let all = parse_with(one).unwrap();
        assert_eq!((all.len(), &all[0].q[..]), (2, "Ал \"маты"));
        assert!(parse_with("[]").unwrap().is_empty());
        for bad in ["", "{}", r#"[{"layer":"a/b"}]"#, r#"[{"layer":"a","x":1}]"#] {
            assert!(parse_with(bad).is_none(), "{bad}");
        }
        assert!(parse_with(&format!("[{}]", [r#"{"layer":"a"}"#; 13].join(","))).is_none());
    }

    #[test]
    fn layers_and_categories() {
        let one = |id: &str, c: &[&str]| (id.to_owned(), c.iter().map(|c| (*c).into()).collect());
        assert_eq!(
            parse_layers("education:school+college,banks"),
            Some(vec![
                one("education", &["school", "college"]),
                one("banks", &[])
            ])
        );
        for bad in [
            "",
            ",",
            "a,",
            "a:",
            "a:b+",
            "a,a",
            "a/b",
            "ж",
            "a:b:c",
            &"a".repeat(65),
        ] {
            assert_eq!(parse_layers(bad), None, "{bad}");
        }
        let many = |n: usize| {
            (0..n)
                .map(|i| format!("l{i}"))
                .collect::<Vec<_>>()
                .join(",")
        };
        assert_eq!(parse_layers(&many(12)).unwrap().len(), 12);
        assert_eq!(parse_layers(&many(13)), None);
    }
}
