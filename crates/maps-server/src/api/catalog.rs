//! The catalogue of layers and the marks of the layers in a window.

use super::geo::{corrupted, lang, parse_bbox, unknown_dataset};
use crate::App;
use crate::auth::Principal;
use crate::catalog::index::LayerIndex;
use crate::catalog::marks::Window;
use crate::catalog::table::LAYERS;
use crate::catalog::{self, Ask, LANGS, Marks, View};
use crate::data::{Dataset, FeatureSet};
use crate::error::{ApiError, ApiResult, Query};
use crate::store::{Theme, now};
use crate::web::none_match;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;

const MAX_LAYERS: usize = 12;
const MAX_CATEGORIES: usize = 64;

/// The dataset layers are made of: the named one or the most specific.
fn dataset(app: &App, id: Option<&str>) -> ApiResult<Option<Arc<Dataset>>> {
    match id {
        Some(id) => app.catalog.get(id).ok_or_else(unknown_dataset).map(Some),
        None => {
            let all = app.catalog.all();
            Ok(all.into_iter().find(|d| d.features.is_some()))
        }
    }
}

enum Ready<'a> {
    Yes(&'a FeatureSet, &'a LayerIndex),
    /// It is being built.
    Soon,
    /// There are no features, or they could not be indexed.
    Never,
}

fn ready(d: Option<&Dataset>) -> Ready<'_> {
    match d.and_then(|d| d.features.as_ref()) {
        None => Ready::Never,
        Some(f) => match f.layers() {
            None => Ready::Soon,
            Some(None) => Ready::Never,
            Some(Some(i)) => Ready::Yes(f, i),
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
    let d = dataset(&app, q.dataset.as_deref())?;
    let shared = app.clone();
    app.search_pool
        .run(move || {
            let shown = shared.shown(&p)?;
            let mut layers = Vec::new();
            let mut preparing = false;
            let over_map: Vec<&Theme> = shown
                .themes
                .iter()
                .filter(|t| t.source.is_none())
                .map(|t| &**t)
                .collect();
            match (ready(d.as_deref()), &d) {
                (Ready::Yes(_, index), Some(d)) => {
                    layers = catalog::map_layers(d, index, &over_map, now())
                        .map_err(|e| corrupted(d, "layer index", e))?;
                }
                (Ready::Soon, _) => preparing = true,
                _ => {}
            }
            for s in shown.sources.iter().filter(|s| catalog::listed(s)) {
                layers.push(catalog::source_layer(s, None));
                let over = |t: &&Arc<Theme>| t.source.as_ref() == Some(&s.definition.id);
                for t in shown.themes.iter().filter(over) {
                    layers.push(catalog::source_layer(s, Some(t)));
                }
            }
            Ok(Json(json!({
                "groups": catalog::groups(&layers),
                "layers": layers,
                "preparing": preparing,
            })))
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
    q: Option<String>,
    lang: Option<String>,
}

/// `education:school+college,banks`: layers and their chosen categories.
fn parse_layers(s: &str) -> Option<Vec<(String, Vec<String>)>> {
    let word = |s: &str| {
        (1..=64).contains(&s.len())
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    };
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
    let d = dataset(&app, q.dataset.as_deref())?;
    let among = q.among.unwrap_or(asked.len());
    if !(1..=MAX_LAYERS).contains(&among) {
        return Err(ApiError::bad_request("among is 1 to 12"));
    }
    let window = Window::new(bbox, q.zoom, among);
    let words: Vec<String> = geosearch::normalize(&text)
        .split_whitespace()
        .map(str::to_owned)
        .collect();

    // Built-in layers are the same for everybody who sees the map and change
    // only with the dataset. Everything else is answered anew.
    let builtin = |id: &str| LAYERS.iter().find(|l| l.id == id);
    let same_for_all = asked.iter().all(|l| builtin(&l.0).is_some());
    let etag = match (&d, ready(d.as_deref())) {
        (Some(d), Ready::Yes(..)) if same_for_all => {
            let mut h = blake3::Hasher::new();
            h.update(d.signature().as_bytes());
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
    let answer = app
        .search_pool
        .run_with(move |cancel| {
            let shown = shared.shown(&p)?;
            let state = ready(d.as_deref());
            let mut names = None;
            let mut out: BTreeMap<String, Marks> = BTreeMap::new();
            let mut waiting = false;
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
                        match catalog::source_marks(engine, &s.definition, only, &ask) {
                            Ok(m) => m,
                            // Removed a moment ago.
                            Err(dataengine::Error::NotFound) => continue,
                            Err(e) => return Err(ApiError::internal(e)),
                        }
                    }
                    None => {
                        let (set, index, d) = match (&state, &d) {
                            (Ready::Yes(set, index), Some(d)) => (set, index, d),
                            (Ready::Soon, _) => {
                                waiting = true;
                                continue;
                            }
                            _ => continue,
                        };
                        let view = match (theme, builtin(id)) {
                            (Some(t), _) => View::theme(t, index),
                            (None, Some(l)) => View::builtin(l, index),
                            (None, None) => continue,
                        };
                        let damaged = |e| corrupted(d, "features.jgf", e);
                        if names.is_none() {
                            names = Some(catalog::matching(index, &words).map_err(damaged)?);
                        }
                        let names = names.as_ref().unwrap_or(&None);
                        catalog::map_marks(set, index, &view, &ask, names).map_err(damaged)?
                    }
                };
                out.insert(id.clone(), marks);
            }
            if waiting && out.is_empty() {
                return Err(ApiError::new(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "preparing",
                    "the layers of the map are not ready",
                )
                .retry(5));
            }
            serde_json::to_vec(&json!({ "layers": out })).map_err(ApiError::internal)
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

#[cfg(test)]
mod tests {
    use super::*;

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
