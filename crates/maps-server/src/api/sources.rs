//! Sources of the data engine and themes: settings for the administrator,
//! cards, pictures and frames for everybody who may see the layer.
//!
//! What goes to the map never has an address or an error of a source: they
//! tell about the network of the organization.

use super::personal::{access_details, check_access};
use super::{nullable, text, time};
use crate::App;
use crate::auth::{Ip, Principal};
use crate::crypto;
use crate::error::{ApiError, ApiResult, Body, Path, Query, Raw};
use crate::shown::effective;
use crate::store::{AuditEvent, Change, LayerAccess, StoreError, Theme, ThemeFilter, now};
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use dataengine::definition::{self, Definition, Format, Names, Readiness};
use dataengine::formats::metar;
use dataengine::{Engine, Error, Object, Patch, RunState, Shape, SourceState, Wish};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;
use zeroize::Zeroizing;

/// Ids of themes begin so, and ids of sources must not.
const THEME: &str = "theme-";
/// The property of a camera with the address of its frame.
const SNAPSHOT: &str = "snapshot";

impl From<Error> for ApiError {
    fn from(e: Error) -> Self {
        let conflict = |code, message| Self::new(StatusCode::CONFLICT, code, message);
        match e {
            Error::NotFound => Self::not_found(),
            Error::Blocked(code) => conflict(code, "the source cannot do this now"),
            Error::Invalid(why) => Self::new(StatusCode::BAD_REQUEST, "invalid_source", why),
            Error::LicenseForbids => conflict("license_forbids", "the license does not allow it"),
            Error::WrongBase => conflict("wrong_base", "made from another version"),
            Error::Older => conflict("older", "older than what is installed"),
            Error::Busy => conflict("busy", "the source is at work"),
            Error::Cancelled => conflict("cancelled", "the run was cancelled"),
            Error::Net(e) => {
                tracing::warn!(error = %e, "a source does not answer");
                unavailable()
            }
            Error::Other(e) => Self::internal(format!("{e:#}")),
        }
    }
}

fn unavailable() -> ApiError {
    ApiError::new(
        StatusCode::SERVICE_UNAVAILABLE,
        "source_unavailable",
        "the source does not answer",
    )
    .retry(10)
}

fn builtin() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "builtin",
        "a built-in source is only switched on and off",
    )
}

/// Off the async threads; goes on when the client leaves.
pub async fn blocking<T: Send + 'static>(
    app: &Arc<App>,
    f: impl FnOnce(&App) -> ApiResult<T> + Send + 'static,
) -> ApiResult<T> {
    let app = app.clone();
    tokio::task::spawn_blocking(move || f(&app))
        .await
        .map_err(ApiError::internal)?
}

impl App {
    pub fn engine(&self) -> ApiResult<&Arc<Engine>> {
        self.engine.as_ref().ok_or_else(|| {
            ApiError::new(
                StatusCode::CONFLICT,
                "sources_off",
                "this server runs without external sources",
            )
        })
    }

    fn source_json(&self, id: &str) -> ApiResult<Value> {
        let s = self.engine()?.source(id)?;
        source_json(&s, effective(&s, &self.store.source_access()?))
    }

    /// First the record, then the change: nothing happens unseen. A change
    /// that fails is recorded too.
    pub(super) fn recorded<T>(
        &self,
        e: AuditEvent,
        f: impl FnOnce() -> Result<T, Error>,
    ) -> ApiResult<T> {
        self.store.audit(e.clone())?;
        let r = f().map_err(ApiError::from);
        self.layers_changed();
        if let Err(x) = &r {
            self.store.audit(AuditEvent {
                details: json!({ "action": e.action, "error": x.code }),
                action: "source.fail",
                ..e
            })?;
        }
        r
    }

    /// Never fails: the change itself has happened.
    pub fn remember(&self, c: Change) {
        if let Err(e) = self.store.change_add(&c) {
            tracing::error!(error = %e, "cannot write the history of data");
        }
    }

    /// For work that takes memory or somebody else's time.
    fn source_permit(&self) -> ApiResult<tokio::sync::OwnedSemaphorePermit> {
        let p = self.source_permits.clone().try_acquire_owned();
        p.map_err(|_| Error::Busy.into())
    }
}

pub fn source_json(s: &SourceState, access: Option<LayerAccess>) -> ApiResult<Value> {
    let mut v = with_times(s)?;
    for part in ["current", "last_run"] {
        times(&mut v[part]);
    }
    v["access"] = json!(access);
    Ok(v)
}

/// The engine counts seconds; every moment of the API is RFC 3339.
pub(super) fn times(v: &mut Value) {
    const MOMENTS: [&str; 8] = [
        "created",
        "observed",
        "fetched",
        "started",
        "finished",
        "next_run",
        "until",
        "timestamp",
    ];
    let Some(v) = v.as_object_mut() else { return };
    for k in MOMENTS {
        if let Some(m) = v.get_mut(k)
            && let Some(t) = m.as_i64()
        {
            *m = json!(time(t));
        }
    }
}

fn with_times(v: impl serde::Serialize) -> ApiResult<Value> {
    let mut v = serde_json::to_value(v).map_err(ApiError::internal)?;
    times(&mut v);
    Ok(v)
}

/// Whom the requests go to; the rest of an address may have a secret.
fn hosts(d: &Definition) -> Vec<String> {
    let urls = d.request.iter().flat_map(|r| &r.urls);
    let mut v: Vec<String> = urls.filter_map(|u| host(u)).collect();
    v.sort();
    v.dedup();
    v
}

fn authority(u: &str) -> Option<&str> {
    u.split_once("://")?.1.split(['/', '?', '#']).next()
}

fn host(u: &str) -> Option<String> {
    let host = authority(u)?.rsplit('@').next()?;
    // Placeholders are filled in later; a name with one is not a host.
    (!host.contains(['{', '}'])).then(|| host.to_ascii_lowercase())
}

/// Secrets belong into the key field, where they are encrypted and never
/// shown.
fn check_definition(d: &Definition) -> ApiResult<()> {
    let bad = |m: &str| Err(Error::Invalid(m.into()).into());
    if d.id.starts_with(THEME) {
        return bad("ids that start with theme- belong to themes");
    }
    let Some(r) = &d.request else { return Ok(()) };
    let found = |m: &str| {
        Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "secret_in_source",
            m,
        ))
    };
    let secret = |name: &String| {
        let n = name.to_ascii_lowercase();
        ["auth", "cookie", "key", "token", "secret", "password"]
            .iter()
            .any(|w| n.contains(w))
    };
    if r.headers.keys().any(secret) {
        return found("a header with a secret is set with key_header and the key of the source");
    }
    let named = |u: &String| authority(u).is_some_and(|a| a.contains('@'));
    if r.urls.iter().any(named) {
        return found("an address must not have a name and a password");
    }
    // By its name only: a key in the path looks like any other word there.
    let v = serde_json::to_value(d).map_err(ApiError::internal)?;
    if let Some(what) = mappackage::secret(&v) {
        return found(&format!(
            "{what} looks like a secret: write {{key}} in its place and set the key of the source"
        ));
    }
    Ok(())
}

pub async fn list(State(app): State<Arc<App>>) -> ApiResult<Json<Vec<Value>>> {
    blocking(&app, |app| {
        let s = app.layer_state()?;
        s.sources
            .iter()
            .map(|x| source_json(x, effective(x, &s.access)))
            .collect::<ApiResult<_>>()
            .map(Json)
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewSource {
    definition: Definition,
}

pub async fn create(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Body(b): Body<NewSource>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    check_definition(&b.definition)?;
    let d = b.definition;
    let e = p
        .event("source.create", ip)
        .target(&d.id)
        .details(json!({ "hosts": hosts(&d), "internal": d.internal, "license": d.license.id }));
    blocking(&app, move |app| {
        let (engine, id) = (app.engine()?, d.id.clone());
        app.recorded(e, || engine.add(d))?;
        Ok((StatusCode::CREATED, Json(app.source_json(&id)?)))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditSource {
    enabled: Option<bool>,
    every: Option<u64>,
    /// `null` returns to the area of the description.
    #[serde(default, deserialize_with = "nullable")]
    area: Option<Option<[f64; 4]>>,
    /// Of a forecast: how deep it is; `null` returns to the usual depth.
    #[serde(default, deserialize_with = "nullable")]
    model: Option<Option<Wish>>,
    #[serde(default, deserialize_with = "nullable")]
    access: Option<Option<LayerAccess>>,
    definition: Option<Definition>,
}

pub async fn update(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
    Body(b): Body<EditSource>,
) -> ApiResult<Json<Value>> {
    if let Some(Some(a)) = &b.access {
        check_access(&p.reader(), a)?;
    }
    if let Some(d) = &b.definition {
        check_definition(d)?;
        if d.id != id {
            return Err(ApiError::bad_request("the id of a source does not change"));
        }
    }
    let org = p.org()?.to_owned();
    let changed = p.event("source.update", ip).target(&id);
    let access_event = p.event("source.access", ip).target(&id);
    blocking(&app, move |app| {
        let engine = app.engine()?;
        let before = engine.source(&id)?;
        if before.builtin && b.definition.is_some() {
            return Err(builtin());
        }
        // The access first: new data must not be seen by others for a moment.
        if let Some(a) = &b.access {
            let details = match a {
                Some(a) => access_details(a),
                None => json!({ "role": null }),
            };
            let e = access_event.details(details);
            app.store.source_access_set(&org, &id, a.as_ref(), e)?;
            app.layers_changed();
        }
        let wish = b.model.map(Option::unwrap_or_default);
        let changes = [b.enabled.is_some(), b.every.is_some(), b.area.is_some()];
        if changes.contains(&true) || b.definition.is_some() || wish.is_some() {
            let mut details = json!({ "enabled": b.enabled, "every": b.every });
            if let Some(a) = &b.area {
                details["area"] = json!(a);
            }
            if let Some(w) = &wish {
                details["model"] = json!(w);
            }
            if let Some(d) = &b.definition {
                details["hosts"] = json!(hosts(d));
                details["internal"] = json!(d.internal);
            }
            let patch = Patch {
                enabled: b.enabled,
                every: b.every,
                definition: b.definition,
                area: b.area,
                wish,
            };
            app.recorded(changed.details(details), || engine.update(&id, patch))?;
        }
        Ok(Json(app.source_json(&id)?))
    })
    .await
}

pub async fn delete(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let e = p.event("source.delete", ip).target(&id);
    let login = p.account()?.user.login.clone();
    blocking(&app, move |app| {
        let engine = app.engine()?;
        let s = engine.source(&id)?;
        if s.builtin {
            return Err(builtin());
        }
        // The access goes last: until then it still guards the data.
        engine.remove(&id)?;
        app.layers_changed();
        app.store.source_forget(&id, e)?;
        app.layers_changed();
        app.remember(Change {
            time: now(),
            actor: Some(login),
            kind: "layers".into(),
            action: "delete".into(),
            target: id,
            previous: s.current.map(|v| v.version.to_string()),
            ..Change::default()
        });
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Key {
    key: Zeroizing<String>,
}

pub async fn key_set(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
    Body(b): Body<Key>,
) -> ApiResult<StatusCode> {
    // It goes into an address or a header.
    if !(1..=2048).contains(&b.key.len()) || !b.key.bytes().all(|b| (0x20..0x7f).contains(&b)) {
        return Err(ApiError::bad_request(
            "a key is 1 to 2048 printable latin characters",
        ));
    }
    let e = p.event("source.key", ip).target(&id);
    blocking(&app, move |app| {
        let engine = app.engine()?;
        engine.source(&id)?;
        app.recorded(e, || engine.set_key(&id, Some(&b.key)))?;
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}

pub async fn key_delete(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let e = p.event("source.key.delete", ip).target(&id);
    blocking(&app, move |app| {
        let engine = app.engine()?;
        engine.source(&id)?;
        app.recorded(e, || engine.set_key(&id, None))?;
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Test {
    id: Option<String>,
    definition: Option<Definition>,
}

pub async fn test(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Body(b): Body<Test>,
) -> ApiResult<Json<Value>> {
    if b.id.is_some() == b.definition.is_some() {
        return Err(ApiError::bad_request("give either an id or a definition"));
    }
    if let Some(d) = &b.definition {
        check_definition(d)?;
    }
    let permit = app.source_permit()?;
    let e = p.event("source.test", ip);
    blocking(&app, move |app| {
        let _permit = permit;
        let engine = app.engine()?;
        let d = match (b.definition, b.id) {
            (Some(d), _) => {
                // The stored key goes with the id, and must not go elsewhere.
                let known = engine.source(&d.id).ok();
                if known.is_some_and(|s| s.has_key && hosts(&s.definition) != hosts(&d)) {
                    return Err(Error::Invalid(
                        "the key of this source belongs to other addresses: save them first".into(),
                    )
                    .into());
                }
                d
            }
            (None, id) => engine.source(&id.unwrap_or_default())?.definition,
        };
        let details = json!({ "hosts": hosts(&d) });
        app.store.audit(e.target(&d.id).details(details))?;
        let mut r = with_times(engine.test(&d)?)?;
        let sample = r["sample"].as_array_mut();
        sample.into_iter().flatten().for_each(times);
        Ok(Json(r))
    })
    .await
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sync {
    /// Pictures of this day, `2026-08-01`, instead of the newest ones.
    day: Option<String>,
}

pub async fn sync(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
    Raw(body): Raw,
) -> ApiResult<(StatusCode, Json<Value>)> {
    // There was no body before there were days.
    let b: Sync = match body.is_empty() {
        true => Sync::default(),
        false => serde_json::from_slice(&body)
            .map_err(|_| ApiError::bad_request("the JSON body is malformed or has wrong fields"))?,
    };
    let mut e = p.event("source.sync", ip).target(&id);
    if let Some(day) = b.day.as_deref() {
        // It goes into the log.
        if day.len() != 10 || !day.bytes().all(|b| b == b'-' || b.is_ascii_digit()) {
            return Err(ApiError::bad_request("day is a date like 2026-08-01"));
        }
        e = e.details(json!({ "day": day }));
    }
    blocking(&app, move |app| {
        let engine = app.engine()?;
        engine.source(&id)?;
        app.recorded(e, || match &b.day {
            Some(day) => engine.request_day(&id, day),
            None => engine.request_sync(&id),
        })?;
        Ok((StatusCode::ACCEPTED, Json(app.source_json(&id)?)))
    })
    .await
}

pub async fn cancel(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let e = p.event("source.cancel", ip).target(&id);
    blocking(&app, move |app| {
        let engine = app.engine()?;
        engine.source(&id)?;
        app.recorded(e, || engine.cancel(&id))?;
        Ok((StatusCode::ACCEPTED, Json(app.source_json(&id)?)))
    })
    .await
}

pub async fn runs(
    State(app): State<Arc<App>>,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<Value>>> {
    blocking(&app, move |app| {
        let list = app.engine()?.runs(&id, 100)?;
        list.iter()
            .map(with_times)
            .collect::<ApiResult<_>>()
            .map(Json)
    })
    .await
}

pub async fn versions(
    State(app): State<Arc<App>>,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<Value>>> {
    blocking(&app, move |app| {
        let list = app.engine()?.versions(&id)?;
        list.iter()
            .map(with_times)
            .collect::<ApiResult<_>>()
            .map(Json)
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rollback {
    version: u64,
}

pub async fn rollback(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
    Body(b): Body<Rollback>,
) -> ApiResult<Json<Value>> {
    let e = p
        .event("source.rollback", ip)
        .target(&id)
        .details(json!({ "version": b.version }));
    let login = p.account()?.user.login.clone();
    blocking(&app, move |app| {
        let engine = app.engine()?;
        let before = engine.source(&id)?.current.map(|v| v.version);
        app.recorded(e, || engine.rollback(&id, b.version))?;
        let out = app.source_json(&id)?;
        app.remember(Change {
            time: now(),
            actor: Some(login),
            kind: "layers".into(),
            action: "rollback".into(),
            target: id,
            version: Some(b.version.to_string()),
            previous: before.map(|v| v.to_string()),
            older: before.is_some_and(|v| b.version < v),
            ..Change::default()
        });
        Ok(Json(out))
    })
    .await
}

/// GeoJSON that carries its license.
pub async fn export(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    let e = p.event("source.export", ip).target(&id);
    let permit = app.source_permit()?;
    blocking(&app, move |app| {
        let _permit = permit;
        let engine = app.engine()?;
        let s = engine.source(&id)?;
        let d = &s.definition;
        if !d.license.redistribute {
            return Err(Error::LicenseForbids.into());
        }
        if d.shape == definition::Shape::Raster {
            return Err(ApiError::bad_request("pictures are not exported"));
        }
        if d.cells.is_some() {
            return Err(ApiError::bad_request(
                "packed cells are too many for GeoJSON: take the package",
            ));
        }
        app.store.audit(e)?;
        let all = dataengine::Query {
            limit: usize::MAX,
            ..Default::default()
        };
        let (objects, _) = engine.query(&id, &all)?;
        let v = s.current.as_ref();
        let head = json!({
            "source": d.id, "names": d.names, "license": s.license(now()),
            "version": v.map(|v| v.version),
            "observed": v.and_then(|v| v.observed).map(time),
            "fetched": v.map(|v| time(v.fetched)),
        });
        let mut out = br#"{"type":"FeatureCollection","metadata":"#.to_vec();
        serde_json::to_writer(&mut out, &head).map_err(ApiError::internal)?;
        out.extend(br#","features":["#);
        for (i, o) in objects.iter().enumerate() {
            if i > 0 {
                out.push(b',');
            }
            let mut props: serde_json::Map<String, Value> = shown_props(d, o)
                .map(|(p, v)| (p.id.clone(), v.clone()))
                .collect();
            for (lang, name) in &o.names {
                props.insert(format!("name:{lang}"), json!(name));
            }
            props.insert("category".into(), json!(o.category));
            props.insert("observed".into(), json!(o.observed.map(time)));
            let f = json!({
                "type": "Feature", "id": o.id, "geometry": o.geometry, "properties": props,
            });
            serde_json::to_writer(&mut out, &f).map_err(ApiError::internal)?;
        }
        out.extend(b"]}");
        // Ids of sources are `[a-z0-9-]`.
        let name = format!("attachment; filename=\"{}.geojson\"", d.id);
        let head = [
            (header::CONTENT_TYPE, "application/geo+json".to_owned()),
            (header::CONTENT_DISPOSITION, name),
        ];
        Ok((head, out).into_response())
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Import {
    /// A new version of this source instead of a new source.
    source: Option<String>,
    name: Option<String>,
    format: Format,
    license: Option<String>,
    attribution: Option<String>,
    url: Option<String>,
    /// `Mapping` in JSON, for tables and unknown JSON.
    mapping: Option<String>,
}

/// Licenses that certainly allow passing the data on.
const OPEN: &[&str] = &[
    "CC0-1.0",
    "PDDL-1.0",
    "CC-BY-3.0",
    "CC-BY-4.0",
    "CC-BY-SA-3.0",
    "CC-BY-SA-4.0",
    "ODbL-1.0",
    "ODC-By-1.0",
];

fn imported(q: &Import, file: &[u8]) -> ApiResult<Definition> {
    let need = |v: &Option<String>, what, max| text(v.as_deref().unwrap_or_default(), what, max);
    let name = need(&q.name, "the name", 120)?;
    let license = need(&q.license, "the license", 100)?;
    let mapping = match &q.mapping {
        Some(m) => serde_json::from_str(m)
            .map_err(|_| ApiError::bad_request("the mapping is not understood"))?,
        None if q.format == Format::Csv => columns(file),
        None => definition::Mapping::default(),
    };
    let names = ["kk", "ru", "en"].map(|l| (l.to_owned(), name.clone()));
    Ok(Definition {
        id: format!("file-{}", &crypto::new_id()[..12]),
        names: names.into_iter().collect(),
        about: Names::new(),
        nothing: Names::new(),
        readiness: Readiness::Ready,
        reason: Names::new(),
        license: definition::License {
            redistribute: OPEN.contains(&license.as_str()),
            commercial: OPEN.contains(&license.as_str()),
            id: license,
            attribution: need(&q.attribution, "the attribution", 300)?,
            url: q.url.clone().unwrap_or_default(),
            // Whoever sends the file has it and says under what terms.
            store: true,
            notice: String::new(),
        },
        group: "other".into(),
        theme: "imported".into(),
        color: "#5c7cfa".into(),
        icon: "map-pin".into(),
        shape: definition::Shape::Point,
        kind: definition::Kind::Reference,
        request: None,
        schedule: definition::Schedule {
            every: "30d".into(),
            fresh_for: "365d".into(),
            at_least: "1d".into(),
        },
        bbox: [-180.0, -90.0, 180.0, 90.0],
        mapping,
        raster: None,
        grid: None,
        categories: Vec::new(),
        legend: Vec::new(),
        internal: false,
        dedupe_metres: None,
        min_zoom: 0,
        optional: false,
        page: None,
        same_event: None,
        statistics: None,
        event: None,
        cells: None,
        live: None,
        planned: None,
    })
}

/// Columns of a table by the names they usually have.
fn columns(file: &[u8]) -> definition::Mapping {
    let line = file.split(|b| *b == b'\n').next().unwrap_or_default();
    let line = String::from_utf8_lossy(&line[..line.len().min(64 << 10)]);
    let split = [';', '\t', ',']
        .into_iter()
        .max_by_key(|c| line.matches(*c).count())
        .unwrap_or(',');
    let names: Vec<&str> = line
        .trim_start_matches('\u{feff}')
        .split(split)
        .map(|n| n.trim().trim_matches('"'))
        .collect();
    let find = |wanted: &[&str]| {
        wanted
            .iter()
            .find_map(|w| names.iter().find(|n| n.to_lowercase() == *w))
            .map(|n| (*n).to_owned())
    };
    let mut m = definition::Mapping {
        id: find(&["id", "код", "code"]),
        lon: find(&["lon", "lng", "long", "longitude", "x", "долгота", "бойлық"]),
        lat: find(&["lat", "latitude", "y", "широта", "ендік"]),
        geometry: find(&["wkt", "geometry", "geom"]),
        address: find(&["address", "адрес", "мекенжай"])
            .into_iter()
            .collect(),
        ..Default::default()
    };
    if m.lon.is_some() && m.lat.is_some() {
        m.geometry = None;
    }
    let ru = [
        "name_ru",
        "name:ru",
        "название",
        "наименование",
        "name",
        "title",
    ];
    for (lang, wanted) in [
        ("kk", &["name_kk", "name_kz", "name:kk", "атауы"][..]),
        ("ru", &ru),
        ("en", &["name_en", "name:en"]),
    ] {
        if let Some(n) = find(wanted) {
            m.name.insert(lang.into(), n);
        }
    }
    m
}

pub async fn import(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Query(q): Query<Import>,
    Raw(file): Raw,
) -> ApiResult<(StatusCode, Json<Value>)> {
    if matches!(q.format, Format::Wms | Format::Wfs) {
        return Err(ApiError::bad_request(
            "this format is a service, not a file",
        ));
    }
    if q.format == Format::Xlsx {
        return Err(ApiError::bad_request(
            "XLSX is only read by the source of statistics: save the table as CSV",
        ));
    }
    if file.is_empty() {
        return Err(ApiError::bad_request("the file is empty"));
    }
    let permit = app.source_permit()?;
    let new = match &q.source {
        Some(_) => None,
        None => Some(imported(&q, &file)?),
    };
    let e = p.event("source.import", ip);
    let login = p.account()?.user.login.clone();
    blocking(&app, move |app| {
        let _permit = permit;
        let engine = app.engine()?;
        let id = match (&new, q.source) {
            (Some(d), _) => d.id.clone(),
            (None, id) => id.unwrap_or_default(),
        };
        let before = match &new {
            Some(_) => None,
            None => engine.source(&id)?.current.map(|v| v.version),
        };
        let mut tmp =
            tempfile::NamedTempFile::new_in(app.config.engine_dir()).map_err(ApiError::internal)?;
        std::io::Write::write_all(&mut tmp, &file)
            .map_err(|e| ApiError::from(super::data_center::Refusal::from(e)))?;
        let details = json!({ "format": q.format, "bytes": file.len() });
        drop(file);
        app.store.audit(e.target(&id).details(details))?;
        let is_new = new.is_some();
        if let Some(d) = new.clone() {
            engine.add(d)?;
        }
        let run = engine.import_file(&id, q.format, tmp.path());
        app.layers_changed();
        let failure = match run {
            Ok(r) if matches!(r.state, RunState::Done | RunState::Unchanged) => None,
            Ok(r) => Some(ApiError::new(
                StatusCode::BAD_REQUEST,
                "invalid_file",
                format!(
                    "nothing was taken from the file: {}",
                    r.error.as_deref().unwrap_or("rejected")
                ),
            )),
            Err(e) => Some(e.into()),
        };
        if let Some(x) = failure {
            if is_new {
                engine.remove(&id)?;
                app.layers_changed();
            }
            return Err(x);
        }
        if let Some(mut d) = new
            && let Some(shape) = shape_of(engine, &id)?
            && shape != d.shape
        {
            d.shape = shape;
            let patch = Patch {
                definition: Some(d),
                ..Patch::default()
            };
            engine.update(&id, patch)?;
        }
        app.layers_changed();
        let version = engine.source(&id)?.current.map(|v| v.version);
        app.remember(Change {
            time: now(),
            actor: Some(login),
            kind: "layers".into(),
            action: "install".into(),
            target: id.clone(),
            version: version.map(|v| v.to_string()),
            previous: before.map(|v| v.to_string()),
            ..Change::default()
        });
        let status = match is_new {
            true => StatusCode::CREATED,
            false => StatusCode::OK,
        };
        Ok((status, Json(app.source_json(&id)?)))
    })
    .await
}

/// What a file has is known only after it was read.
fn shape_of(engine: &Engine, id: &str) -> Result<Option<definition::Shape>, Error> {
    let q = dataengine::Query {
        limit: 1,
        ..Default::default()
    };
    Ok(engine.query(id, &q)?.0.first().map(|o| match o.geometry {
        Shape::Point(_) => definition::Shape::Point,
        Shape::LineString(_) | Shape::MultiLineString(_) => definition::Shape::Line,
        Shape::Polygon(_) | Shape::MultiPolygon(_) => definition::Shape::Area,
    }))
}

// For the map.

/// Properties the description names, in its order. An address inside the
/// network of the organization is not for the map, and the one of a frame
/// is for nobody: a frame is got through the server.
fn shown_props<'a>(
    d: &'a Definition,
    o: &'a Object,
) -> impl Iterator<Item = (&'a definition::Prop, &'a Value)> {
    let open = |v: &Value| match v.as_str().and_then(|s| Some((s, s.split_once("://")?.0))) {
        Some((s, scheme)) => {
            let scheme = scheme.trim_start().to_ascii_lowercase();
            !d.internal && ["https", "http"].contains(&&scheme[..]) && !s.contains('@')
        }
        None => true,
    };
    d.mapping
        .props
        .iter()
        .filter(|p| p.id != SNAPSHOT)
        .filter_map(|p| Some((p, o.props.get(&p.id)?)))
        .filter(move |(_, v)| open(v))
}

fn bounds(g: &Shape) -> [f64; 4] {
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    let mut add = |p: &[f64; 2]| {
        b = [
            b[0].min(p[0]),
            b[1].min(p[1]),
            b[2].max(p[0]),
            b[3].max(p[1]),
        ];
    };
    match g {
        Shape::Point(p) => add(p),
        Shape::LineString(l) => l.iter().for_each(&mut add),
        Shape::MultiLineString(l) | Shape::Polygon(l) => l.iter().flatten().for_each(&mut add),
        Shape::MultiPolygon(l) => l.iter().flatten().flatten().for_each(&mut add),
    }
    b
}

/// A point on the line, or the middle of an area.
fn position(g: &Shape, b: [f64; 4]) -> [f64; 2] {
    let line = match g {
        Shape::Point(p) => return *p,
        Shape::LineString(l) => Some(l),
        Shape::MultiLineString(l) => l.iter().max_by_key(|l| l.len()),
        _ => None,
    };
    line.and_then(|l| l.get(l.len() / 2).copied())
        .unwrap_or([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0])
}

pub(crate) fn in_language<'a>(names: &'a Names, lang: &str) -> &'a str {
    [lang, "ru", "en", "kk"]
        .iter()
        .find_map(|l| names.get(*l))
        .or_else(|| names.values().next())
        .map_or("", String::as_str)
}

#[derive(Deserialize)]
pub struct Language {
    lang: Option<String>,
}

/// What one source says about an object.
fn record(s: &SourceState, o: &Object, lang: &str) -> Value {
    let d = &s.definition;
    let category = o.category.as_ref().map(|c| {
        let known = d.categories.iter().find(|x| x.id == *c);
        json!({
            "id": c,
            "names": known.map(|x| x.names.clone()).unwrap_or_default(),
            "color": known.and_then(|x| x.color.clone()),
        })
    });
    // Told apart, as exact as it is known.
    let when = |id: &String| {
        d.planned
            .as_ref()
            .is_some_and(|p| *id == p.at || *id == p.precision)
    };
    let props: Vec<Value> = shown_props(d, o)
        .filter(|(p, _)| !when(&p.id))
        .map(|(p, v)| {
            let mut out = json!({ "id": p.id, "names": p.names, "unit": p.unit, "value": v });
            if let Some(words) = p.code.and_then(|c| metar::describe(c, v)) {
                out["texts"] = json!(words);
            }
            out
        })
        .collect();
    let page = shown_props(d, o)
        .filter(|(p, _)| p.id == "url" || p.id == "page")
        .find_map(|(_, v)| v.as_str().filter(|v| v.starts_with("https://")))
        .map(str::to_owned)
        .or_else(|| page(d, &o.id));
    let b = bounds(&o.geometry);
    let (l, v) = (s.license(now()), s.current.as_ref());
    json!({
        "id": o.id, "layer": d.id, "names": o.names, "category": category,
        "geometry": o.geometry, "position": position(&o.geometry, b),
        "bbox": (!matches!(o.geometry, Shape::Point(_))).then_some(b),
        "observed": o.observed.map(time), "until": o.until.map(time),
        "props": props, "page": page,
        "snapshot": d.theme == "cameras" && o.props.contains_key(SNAPSHOT),
        "source": {
            "id": d.id, "name": in_language(&d.names, lang), "names": d.names, "license": l.id,
            "attribution": l.attribution, "url": l.url, "notice": l.notice,
        },
        "time": {
            "kind": d.kind, "observed": v.and_then(|v| v.observed).map(time),
            "fetched": v.map(|v| time(v.fetched)), "fresh_for": s.fresh_for,
        },
        "status": s.status,
    })
}

/// Made of the description; an address inside the organization is not told.
fn page(d: &Definition, id: &str) -> Option<String> {
    let template = d.page.as_ref().filter(|_| !d.internal)?;
    let mut safe = String::with_capacity(id.len());
    for b in id.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            safe.push(char::from(b));
        } else {
            safe.push_str(&format!("%{b:02X}"));
        }
    }
    Some(template.replacen("{id}", &safe, 1))
}

/// When something is to be: for the card and for the list of its place.
fn planned(d: &Definition, o: &Object) -> Value {
    let Some(p) = &d.planned else {
        return Value::Null;
    };
    match p.of(o) {
        Some((at, precision)) => json!({
            "at": time(at), "precision": precision, "over": p.is_over(o),
        }),
        None => Value::Null,
    }
}

/// Of one place at most: a pad has some twenty.
const AT_ONE_PLACE: usize = 50;

/// What else is planned at the place of an object, by time.
fn beside(engine: &Engine, d: &Definition, o: &Object) -> ApiResult<Vec<Value>> {
    let (Some(p), Shape::Point([x, y])) = (&d.planned, &o.geometry) else {
        return Ok(Vec::new());
    };
    let near = 1e-5;
    let (all, _) = engine.query(
        &d.id,
        &dataengine::Query {
            bbox: Some([x - near, y - near, x + near, y + near]),
            limit: AT_ONE_PLACE,
            ..dataengine::Query::default()
        },
    )?;
    let mut all: Vec<&Object> = all.iter().filter(|x| x.id != o.id).collect();
    all.sort_by_key(|o| (p.of(o).map(|t| t.0), o.id.clone()));
    let one = |o: &&Object| {
        json!({
            "id": o.id, "names": o.names, "category": o.category, "planned": planned(d, o),
        })
    };
    Ok(all.iter().map(one).collect())
}

pub async fn object(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
    Path((id, object)): Path<(String, String)>,
    Query(q): Query<Language>,
) -> ApiResult<Json<Value>> {
    let lang = super::geo::lang(q.lang)?;
    blocking(&app, move |app| {
        let s = app.shown_source(&id, &p)?;
        let engine = app.engine()?;
        let o = engine.object(&id, &object)?;
        let lang = lang.as_str();
        let mut card = record(&s, &o, lang);
        // The same event in other sources: beside, each with its license.
        let mut also = Vec::new();
        let shown = app.shown(&p)?.sources;
        if let Some(same) = app.same.get(engine, &shown, &s)? {
            for m in same.others(&id, &o.id) {
                let other = shown.iter().find(|s| *s.definition.id == *m.source);
                match (other, engine.object(&m.source, &m.id)) {
                    (Some(s), Ok(o)) => also.push(record(s, &o, lang)),
                    // Gone a moment ago.
                    (None, _) | (_, Err(Error::NotFound)) => {}
                    (_, Err(e)) => return Err(e.into()),
                }
            }
        }
        card["also"] = json!(also);
        card["planned"] = planned(&s.definition, &o);
        card["beside"] = json!(beside(engine, &s.definition, &o)?);
        Ok(Json(card))
    })
    .await
}

/// Of a model: which picture of it.
#[derive(Deserialize)]
pub struct Picture {
    layer: Option<String>,
    time: Option<String>,
}

pub async fn image(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
    Path((id, version, z, x, y)): Path<(String, u64, u8, u32, u32)>,
    Query(q): Query<Picture>,
) -> ApiResult<Response> {
    let shared = app.clone();
    let work = move || {
        let app = &*shared;
        let s = app.shown_source(&id, &p)?;
        let set = &app.layer_state()?.access;
        let open = effective(&s, set).is_none() && app.config.public_access;
        let engine = app.engine()?;
        if s.definition.grid.is_none() {
            let p = engine.picture(&id, version, (z, x, y))?;
            let day = p.as_ref().and_then(|p| p.at);
            let far = p.is_none() && s.anywhere;
            return Ok((p.map(|p| (p.bytes, p.media)), day, open, far.then_some(id)));
        }
        let at = q.time.as_deref().and_then(parse_time);
        let (Some(layer), Some(at)) = (&q.layer, at) else {
            return Err(ApiError::bad_request(
                "layer and time are needed, as raster in the catalogue has them",
            ));
        };
        let image = engine.field_image(&id, version, layer, at, (z, x, y))?;
        Ok((image, None, open, None))
    };
    // Many at a time while the map moves: those nobody waits for any more are
    // dropped in the queue.
    let (mut image, mut day, open, far) = app.picture_pool.run(work).await??;
    if let Some(id) = far {
        let shared = app.clone();
        let work = move || Ok::<_, ApiError>(shared.engine()?.near(&id, version, (z, x, y))?);
        let p = app.near_pool.run(work).await??;
        day = p.as_ref().and_then(|p| p.at);
        image = p.map(|p| (p.bytes, p.media));
    }
    let mut r = match image {
        Some((bytes, kind)) => ([(header::CONTENT_TYPE, kind)], bytes).into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    };
    // Of a source of places it may be older than the version.
    let day = day.map(dataengine::time::date);
    if let Some(day) = day.and_then(|d| HeaderValue::from_str(&d).ok()) {
        r.headers_mut().insert("x-picture-day", day);
    }
    r.headers_mut().insert(header::CACHE_CONTROL, kept(open));
    Ok(r)
}

/// Access may be taken away later, so an answer is not kept for ever.
pub(super) fn kept(open: bool) -> HeaderValue {
    HeaderValue::from_static(if open {
        "public, max-age=86400"
    } else {
        "private, max-age=600"
    })
}

pub(super) fn parse_time(s: &str) -> Option<i64> {
    Some(s.parse::<jiff::Timestamp>().ok()?.as_second())
}

#[derive(Deserialize)]
pub struct Place {
    lon: f64,
    lat: f64,
}

/// All that a model says about a place.
pub async fn forecast(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
    Query(q): Query<Place>,
) -> ApiResult<Json<Value>> {
    let fits = (-180.0..=180.0).contains(&q.lon) && (-90.0..=90.0).contains(&q.lat);
    if !fits {
        return Err(ApiError::bad_request("lon and lat are degrees"));
    }
    let toll = app.toll(&p, ip.0);
    toll.open(&app)?;
    let shared = app.clone();
    let work = move || {
        let app = &*shared;
        let s = app.shown_source(&id, &p)?;
        toll.pay(app, 1.0);
        let f = app.engine()?.forecast(&id, [q.lon, q.lat])?;
        let (d, v) = (&s.definition, s.current.as_ref());
        let Some(g) = &d.grid else {
            return Err(ApiError::not_found());
        };
        let times = f.times.iter().map(|t| {
            let values: BTreeMap<&str, Value> = g
                .fields
                .iter()
                .zip(&t.values)
                .filter_map(|(f, v)| {
                    let v = v.as_ref()?;
                    let mut out = json!({ "value": v.value });
                    if let Some(d) = v.from_degrees {
                        out["from"] = json!(d);
                    }
                    if let Some(t) = v.since {
                        out["since"] = json!(time(t));
                    }
                    Some((f.id.as_str(), out))
                })
                .collect();
            json!({ "at": time(t.at), "values": values })
        });
        let l = s.license(now());
        Ok(Json(json!({
            "id": d.id, "names": d.names, "kind": d.kind, "position": [q.lon, q.lat],
            "issued": f.run.map(time), "fetched": v.map(|v| time(v.fetched)),
            "fresh_for": s.fresh_for, "status": s.status,
            // Older runs have fewer of them.
            "fields": g.fields.iter().filter(|f| s.fields.contains_key(&f.id)).map(|f| json!({
                "id": f.id, "names": f.names, "unit": f.unit, "calculated": f.derived.is_some(),
            })).collect::<Vec<_>>(),
            "times": times.collect::<Vec<_>>(),
            "source": {
                "id": d.id, "names": d.names, "license": l.id,
                "attribution": l.attribution, "url": l.url, "notice": l.notice,
            },
        })))
    };
    app.source_pool.run(work).await?
}

/// A frame of a camera. People cause a request to the outside here, but only
/// to the address the source has given, and seldom: the engine keeps a frame.
pub async fn snapshot(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
    Path((id, object)): Path<(String, String)>,
) -> ApiResult<Response> {
    let permit = app.frame_permits.clone().try_acquire_owned();
    let permit = permit.map_err(|_| unavailable())?;
    let (bytes, kind) = blocking(&app, move |app| {
        let _permit = permit;
        let s = app.shown_source(&id, &p)?;
        if s.definition.theme != "cameras" {
            return Err(ApiError::not_found());
        }
        app.engine()?.snapshot(&id, &object).map_err(|e| match e {
            Error::NotFound => ApiError::not_found(),
            // What exactly is wrong inside is not told to the map.
            e => {
                tracing::warn!(source = id, error = %e, "no frame from a camera");
                unavailable()
            }
        })
    })
    .await?;
    if !["image/jpeg", "image/png", "image/webp"].contains(&kind) {
        return Err(unavailable());
    }
    let mut h = HeaderMap::new();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=10"),
    );
    let at = jiff::Timestamp::now().strftime("%a, %d %b %Y %H:%M:%S GMT");
    if let Ok(v) = HeaderValue::from_str(&at.to_string()) {
        h.insert(header::LAST_MODIFIED, v);
    }
    Ok((h, bytes).into_response())
}

// Themes.

pub async fn themes(State(app): State<Arc<App>>) -> ApiResult<Json<Vec<Theme>>> {
    Ok(Json(app.db(|s| s.themes()).await?))
}

/// Missing fields: the usual value for a new theme, no change for a known one.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeBody {
    names: Option<BTreeMap<String, String>>,
    group: Option<String>,
    color: Option<String>,
    icon: Option<String>,
    classes: Option<Vec<String>>,
    #[serde(default, deserialize_with = "nullable")]
    source: Option<Option<String>>,
    filter: Option<ThemeFilter>,
    min_zoom: Option<u8>,
    #[serde(default, deserialize_with = "nullable")]
    access: Option<Option<LayerAccess>>,
}

impl ThemeBody {
    fn apply(self, t: &mut Theme) {
        fn set<T>(to: &mut T, v: Option<T>) {
            if let Some(v) = v {
                *to = v;
            }
        }
        set(&mut t.names, self.names);
        set(&mut t.group, self.group);
        set(&mut t.color, self.color);
        set(&mut t.icon, self.icon);
        set(&mut t.classes, self.classes);
        set(&mut t.source, self.source);
        set(&mut t.filter, self.filter);
        set(&mut t.min_zoom, self.min_zoom);
        set(&mut t.access, self.access);
    }
}

fn check_theme(t: &mut Theme, p: &Principal, app: &App) -> ApiResult<()> {
    let bad = |m: &str| Err(ApiError::bad_request(m));
    if t.names.is_empty() || !t.names.keys().all(|l| ["kk", "ru", "en"].contains(&&l[..])) {
        return bad("names are texts by kk, ru, en");
    }
    for n in t.names.values_mut() {
        *n = text(n, "the name", 120)?;
    }
    if !["services", "transport", "nature", "live", "other"].contains(&&t.group[..]) {
        return bad("the group is services, transport, nature, live or other");
    }
    let hex = t.color.strip_prefix('#').unwrap_or_default();
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return bad("the color is #rrggbb");
    }
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
    if !(1..=40).contains(&t.icon.len()) || !t.icon.bytes().all(plain) {
        return bad("the icon is a name of a-z, 0-9 and -");
    }
    if t.min_zoom > geocore::mercator::MAX_ZOOM {
        return bad("the zoom is too large");
    }
    let one = match &t.source {
        Some(id) => {
            app.engine()?.source(id)?;
            t.classes.is_empty() && t.filter.kind.is_empty()
        }
        None => !t.classes.is_empty() && t.filter.categories.is_empty(),
    };
    if !one {
        return bad("a theme is made either from classes or from a source");
    }
    let known = |c: &String| geocore::schema::CLASSES.iter().any(|k| k.name == c);
    if t.classes.len() > 60 || !t.classes.iter().all(known) {
        return bad("there is no such class of map objects");
    }
    let short = |l: &[String]| l.len() <= 100 && l.iter().all(|s| (1..=100).contains(&s.len()));
    if !short(&t.filter.categories) || !short(&t.filter.kind) {
        return bad("the filter is too long");
    }
    if let Some(a) = &t.access {
        check_access(&p.reader(), a)?;
    }
    Ok(())
}

impl App {
    fn save_theme(&self, t: &Theme, p: &Principal, e: AuditEvent) -> ApiResult<()> {
        let e = e.target(&t.id).details(json!({
            "source": t.source, "classes": t.classes.len(),
            "access": t.access.as_ref().map(access_details),
        }));
        let quota = self.config.limits.themes;
        self.store.theme_put(p.org()?, t, quota, e)?;
        self.layers_changed();
        Ok(())
    }
}

pub async fn theme_create(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Body(b): Body<ThemeBody>,
) -> ApiResult<(StatusCode, Json<Theme>)> {
    blocking(&app, move |app| {
        let mut t = Theme {
            id: format!("{THEME}{}", &crypto::new_id()[..16]),
            names: BTreeMap::new(),
            group: "other".into(),
            color: "#5c7cfa".into(),
            icon: "map-pin".into(),
            classes: Vec::new(),
            source: None,
            filter: ThemeFilter::default(),
            min_zoom: 0,
            access: None,
        };
        b.apply(&mut t);
        check_theme(&mut t, &p, app)?;
        app.save_theme(&t, &p, p.event("theme.create", ip))?;
        Ok((StatusCode::CREATED, Json(t)))
    })
    .await
}

pub async fn theme_update(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
    Body(b): Body<ThemeBody>,
) -> ApiResult<Json<Theme>> {
    blocking(&app, move |app| {
        let known = app.store.themes()?.into_iter().find(|t| t.id == id);
        let mut t = known.ok_or(StoreError::NotFound)?;
        b.apply(&mut t);
        check_theme(&mut t, &p, app)?;
        app.save_theme(&t, &p, p.event("theme.update", ip))?;
        Ok(Json(t))
    })
    .await
}

pub async fn theme_delete(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let e = p.event("theme.delete", ip).target(&id);
    blocking(&app, move |app| {
        app.store.theme_delete(&id, e)?;
        app.layers_changed();
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_have_no_secrets() {
        assert_eq!(host("https://u:p@A.kz:8443/x?key=1").unwrap(), "a.kz:8443");
        assert_eq!(host("https://{key}.a.kz/x"), None);
        assert_eq!(host("nonsense"), None);
    }

    #[test]
    fn usual_columns() {
        let m = columns("\u{feff}\"ID\";Название;Широта;Долгота\n1;a;1;2\n".as_bytes());
        assert_eq!(m.id.as_deref(), Some("ID"));
        assert_eq!(m.lat.as_deref(), Some("Широта"));
        assert_eq!(m.lon.as_deref(), Some("Долгота"));
        assert_eq!(m.name["ru"], "Название");
    }
}
