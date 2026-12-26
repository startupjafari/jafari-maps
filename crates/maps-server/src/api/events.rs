//! The feed of events, the rules of an organization and their alerts.
//!
//! The levels are rules of this program, told together with the answer; they
//! are not official warnings.

use super::{nullable, sources, text, time};
use crate::App;
use crate::auth::{Ip, Principal, Toll};
use crate::catalog::marks::{Grouper, Window};
use crate::catalog::near::Neighbour;
use crate::catalog::{LANGS, listed};
use crate::crypto::new_id;
use crate::error::{ApiError, ApiResult, Body, Path, Query};
use crate::events::area::{bounds, distance, reach};
use crate::events::store::{Alert, AlertState, Allowed, Area, Rule, Watch};
use crate::events::{self, Ask, Part};
use crate::store::{Reader, Scope, StoreError, now};
use axum::extract::State;
use axum::http::StatusCode;
use axum::{Extension, Json};
use dataengine::definition::{EventKind, Level};
use dataengine::{Shape, SourceState};
use geocore::Coord;
use geocore::mercator::WorldPoint;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

const MOST: usize = 500;
/// Vertices of the area of a rule.
const RING: usize = 500;
const RADIUS: f64 = 500.0;
/// Layers in one question about what is near, and objects of each.
const NEAR_LAYERS: usize = 12;
const NEAR_OBJECTS: usize = 100;

fn bad(message: &str) -> ApiError {
    ApiError::bad_request(message)
}

#[derive(Deserialize)]
pub struct FeedParams {
    bbox: Option<String>,
    kinds: Option<String>,
    since: Option<String>,
    severity: Option<Level>,
    limit: Option<usize>,
    after: Option<String>,
}

fn kinds(s: &str) -> ApiResult<Vec<EventKind>> {
    let one = |s: &str| EventKind::ALL.into_iter().find(|k| k.name() == s);
    let all: Option<Vec<_>> = s.split(',').map(one).collect();
    all.filter(|k| k.len() <= EventKind::ALL.len())
        .ok_or_else(|| {
            bad("kinds is a list of earthquake, fire, flood, weather, air, infrastructure, internal, storm, volcano")
        })
}

/// A window whose west is more than its east goes over the 180th meridian.
fn boxes(s: &str) -> Option<Vec<[f64; 4]>> {
    if let Some(b) = super::geo::parse_bbox(s) {
        return Some(vec![b]);
    }
    let v: Option<Vec<f64>> = s.split(',').map(|p| p.trim().parse().ok()).collect();
    let [w, s, e, n]: [f64; 4] = v?.try_into().ok()?;
    let ok = w <= 180.0 && e >= -180.0 && w > e && s >= -90.0 && n <= 90.0 && s <= n;
    ok.then(|| vec![[w, s, 180.0, n], [-180.0, s, e, n]])
}

impl FeedParams {
    fn ask(&self) -> ApiResult<Ask> {
        let bbox = self.bbox.as_deref().map(boxes);
        let since = self.since.as_deref().map(sources::parse_time);
        Ok(Ask {
            boxes: match bbox {
                Some(None) => return Err(bad("bbox is west,south,east,north")),
                b => b.flatten().unwrap_or_default(),
            },
            kinds: match self.kinds.as_deref() {
                None | Some("") => Vec::new(),
                Some(k) => kinds(k)?,
            },
            since: match since {
                Some(None) => return Err(bad("since is a time by RFC 3339")),
                s => s.flatten(),
            },
            severity: self.severity,
        })
    }
}

/// The place in the feed: newest first, then by source and object.
type Place = (std::cmp::Reverse<i64>, String, String);

fn cursor(s: &str) -> Option<Place> {
    let mut parts = s.splitn(3, '.');
    let at = parts.next()?.parse().ok()?;
    let (source, id) = (parts.next()?, parts.next()?);
    Some((std::cmp::Reverse(at), source.into(), id.into()))
}

pub fn event_json(p: &Part, i: &events::Item, seen: &[Arc<SourceState>]) -> Value {
    let d = &p.source.definition;
    let same = p.same.iter().flat_map(|s| s.others(&d.id, &i.id));
    // Only of those the reader sees: the comparison was made among them.
    let also: Vec<Value> = same
        .filter(|m| seen.iter().any(|s| *s.definition.id == *m.source))
        .map(|m| json!({ "source": &*m.source, "object": &*m.id }))
        .collect();
    json!({
        "id": format!("{}/{}", d.id, i.id), "source": d.id, "object": i.id,
        "kind": p.kind, "severity": i.level, "value": i.value, "names": i.names(),
        "at": time(i.at), "position": i.position, "observed": i.observed.map(time),
        "status": p.source.status, "also": also,
    })
}

/// Runs a question about the events the reader may see. A version of a source
/// is read once for everybody, so nobody pays for its objects.
async fn ask<T: Send + 'static>(
    app: &Arc<App>,
    p: Principal,
    ip: Ip,
    ask: Ask,
    f: impl FnOnce(&App, Vec<Part>, &[Arc<SourceState>]) -> ApiResult<T> + Send + 'static,
) -> ApiResult<T> {
    let toll = app.toll(&p, ip.0);
    let shared = app.clone();
    let work = move || {
        let app = &*shared;
        toll.open(app)?;
        let shown = app.shown(&p)?.sources;
        let parts = match &app.engine {
            Some(engine) => events::select(app, engine, &shown, &ask, now())?,
            None => Vec::new(),
        };
        f(app, parts, &shown)
    };
    app.source_pool.run(work).await?
}

pub async fn feed(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Query(q): Query<FeedParams>,
) -> ApiResult<Json<Value>> {
    let limit = q.limit.unwrap_or(100);
    if !(1..=MOST).contains(&limit) {
        return Err(bad("limit is 1 to 500"));
    }
    let after = match q.after.as_deref().map(cursor) {
        Some(None) => return Err(bad("after is the next of an earlier answer")),
        a => a.flatten(),
    };
    ask(&app, p, ip, q.ask()?, move |_, parts, shown| {
        let all = parts.iter().flat_map(|p| {
            let source = &p.source.definition.id[..];
            p.items()
                .map(move |i| ((std::cmp::Reverse(i.at), source, &i.id[..]), p, i))
        });
        let after = after.as_ref().map(|a| (a.0, &a.1[..], &a.2[..]));
        let mut list: Vec<_> = all.filter(|e| after.is_none_or(|a| e.0 > a)).collect();
        let more = list.len() > limit;
        if more {
            list.select_nth_unstable_by_key(limit, |e| e.0);
            list.truncate(limit);
        }
        list.sort_unstable_by_key(|e| e.0);
        let last = list.last().filter(|_| more);
        let next = last.map(|((at, source, id), ..)| format!("{}.{source}.{id}", at.0));
        let events = list.iter().map(|(_, p, i)| event_json(p, i, shown));
        Ok(Json(json!({
            "events": events.collect::<Vec<_>>(), "next": next, "now": time(now()),
        })))
    })
    .await
}

pub async fn summary(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Query(q): Query<FeedParams>,
) -> ApiResult<Json<Value>> {
    let asked = q.ask()?;
    let wanted = asked.kinds.clone();
    ask(&app, p, ip, asked, move |_, parts, shown| {
        let mut counts: BTreeMap<EventKind, [u64; 3]> = BTreeMap::new();
        let mut by_source: BTreeMap<&str, [u64; 3]> = BTreeMap::new();
        for p in &parts {
            let mut n = [0; 3];
            p.items().for_each(|i| n[i.level as usize] += 1);
            let all = counts.entry(p.kind).or_default();
            all.iter_mut().zip(n).for_each(|(a, b)| *a += b);
            by_source.insert(&p.source.definition.id, n);
        }
        let levels = |n: &[u64; 3]| {
            let all = Level::ALL.iter().zip(n);
            all.map(|(l, n)| (l.name().to_owned(), json!(n)))
                .collect::<serde_json::Map<_, _>>()
        };
        let sources = shown.iter().filter(|s| listed(s)).filter_map(|s| {
            let (d, v) = (&s.definition, s.current.as_ref());
            let e = d.event.as_ref()?;
            if !wanted.is_empty() && !wanted.contains(&e.kind) {
                return None;
            }
            let of = |s: &dataengine::definition::Severity| {
                let prop = d.mapping.props.iter().find(|p| p.id == s.path);
                json!({
                    "prop": s.path, "names": prop.map(|p| &p.names),
                    "unit": prop.and_then(|p| p.unit.as_ref()), "steps": s.steps, "below": s.below,
                })
            };
            let l = s.license(now());
            Some(json!({
                "id": d.id, "names": d.names, "kind": e.kind, "data": d.kind,
                "status": s.status, "enabled": s.enabled,
                "version": v.map(|v| v.version),
                "observed": v.and_then(|v| v.observed).map(time),
                "fetched": v.map(|v| time(v.fetched)), "fresh_for": s.fresh_for,
                "rule": e.severity.as_ref().map(of),
                "counts": levels(by_source.get(&d.id[..]).unwrap_or(&[0; 3])),
                "license": l.id, "attribution": l.attribution,
            }))
        });
        let kinds = counts.iter().map(|(k, n)| (k.name().to_owned(), n));
        Ok(Json(json!({
            "kinds": kinds.map(|(k, n)| (k, json!(levels(n)))).collect::<serde_json::Map<_, _>>(),
            "sources": sources.collect::<Vec<_>>(), "now": time(now()),
        })))
    })
    .await
}

/// Larger cells for an overview, as the client asks for the other layers.
fn among(zoom: f64) -> usize {
    if zoom < 6.0 { 2 } else { 1 }
}

#[derive(Deserialize)]
pub struct MarksParams {
    zoom: f64,
    bbox: Option<String>,
    kinds: Option<String>,
    since: Option<String>,
    severity: Option<Level>,
}

/// The events of the feed on the map: tens of thousands of them are groups on
/// a grid, and only a lone one is told in full.
pub async fn marks(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Query(q): Query<MarksParams>,
) -> ApiResult<Json<Value>> {
    if !(0.0..=24.0).contains(&q.zoom) {
        return Err(bad("zoom is 0 to 24"));
    }
    let mut asked = FeedParams {
        bbox: q.bbox,
        kinds: q.kinds,
        since: q.since,
        severity: q.severity,
        limit: None,
        after: None,
    }
    .ask()?;
    if asked.boxes.is_empty() {
        asked.boxes.push([-180.0, -90.0, 180.0, 90.0]);
    }
    let among = among(q.zoom);
    let windows = asked.boxes.iter().map(|b| Window::new(*b, q.zoom, among));
    let windows: Vec<Window> = windows.collect();
    asked.boxes = windows.iter().map(Window::cells_bbox).collect();
    let zoom = windows[0].zoom;
    ask(&app, p, ip, asked, move |_, parts, shown| {
        let all = parts.iter().flat_map(|p| p.items().map(move |i| (p, i)));
        let all: Vec<_> = all.collect();
        let mut grouper = Grouper::new(&windows[0]);
        for (n, (_, i)) in all.iter().enumerate() {
            let [x, y] = i.position;
            let at = WorldPoint::from_coord(Coord::from_degrees(x, y));
            grouper.add(at, n, Some(i.level as u16));
        }
        let groups = grouper.finish();
        let marks = groups.list.iter().map(|g| {
            if g.n == 1 {
                let (p, i) = all[g.first];
                return json!({ "at": i.position, "n": 1, "event": event_json(p, i, shown) });
            }
            let by = groups.by(g).map(|(l, n)| {
                let level = Level::ALL[usize::from(l)];
                (level.name().to_owned(), json!(n))
            });
            json!({
                "at": g.at(), "n": g.n, "bounds": g.bounds(),
                "by": by.collect::<serde_json::Map<_, _>>(),
            })
        });
        Ok(Json(json!({
            "marks": marks.collect::<Vec<_>>(), "truncated": groups.more,
            "grid": { "zoom": zoom, "among": among }, "now": time(now()),
        })))
    })
    .await
}

// ------------------------------------------------------------------- rules --

fn area(a: &Area) -> ApiResult<()> {
    match a {
        Area::Polygon { polygon } => {
            let ok =
                |p: &[f64; 2]| (-180.0..=180.0).contains(&p[0]) && (-90.0..=90.0).contains(&p[1]);
            if !(3..=RING).contains(&polygon.len()) || !polygon.iter().all(ok) {
                return Err(bad("the polygon is 3 to 500 positions, longitude first"));
            }
        }
        Area::Layer { radius_km, .. } => radius(*radius_km)?,
    }
    Ok(())
}

fn radius(km: f64) -> ApiResult<()> {
    if km > 0.0 && km <= RADIUS {
        Ok(())
    } else {
        Err(bad("the radius is up to 500 km"))
    }
}

fn unique(mut kinds: Vec<EventKind>) -> Vec<EventKind> {
    kinds.sort_unstable();
    kinds.dedup();
    kinds
}

/// Whoever names a layer has to see it.
fn check_layer(app: &App, p: &Principal, a: Option<&Area>) -> ApiResult<()> {
    let Some(Area::Layer { layer, .. }) = a else {
        return Ok(());
    };
    let all = app.store.layers(p.org()?, &p.reader())?;
    if all.iter().any(|l| l.id == *layer) {
        Ok(())
    } else {
        Err(bad("the area names an unknown layer"))
    }
}

fn watch_json(app: &App, w: &Watch, layers: &[String]) -> Value {
    let missing = match &w.rule.area {
        Some(Area::Layer { layer, .. }) => !layers.contains(layer),
        _ => false,
    };
    let kinds = match &w.rule.kinds[..] {
        [] => &EventKind::ALL[..],
        k => k,
    };
    json!({
        "id": w.id, "name": w.rule.name, "kinds": kinds, "severity": w.rule.severity,
        "area": w.rule.area, "enabled": w.enabled, "author": w.author,
        "created": time(w.created), "updated": time(w.updated),
        // Nothing is compared while the layer is gone or hidden.
        "layer_missing": missing, "skipped": app.events.skipped(&w.id),
    })
}

fn layer_ids(app: &App, p: &Principal) -> ApiResult<Vec<String>> {
    let all = app.store.layers(p.org()?, &p.reader())?;
    Ok(all.into_iter().map(|l| l.id).collect())
}

pub async fn watches(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
) -> ApiResult<Json<Vec<Value>>> {
    sources::blocking(&app, move |app| {
        let layers = layer_ids(app, &p)?;
        let all = app.store.watches(p.org()?)?;
        let all = all.iter().map(|w| watch_json(app, w, &layers));
        Ok(Json(all.collect()))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewWatch {
    name: String,
    #[serde(default)]
    kinds: Vec<EventKind>,
    severity: Level,
    #[serde(default)]
    area: Option<Area>,
}

/// What the audit log says about a rule: neither its name nor its area.
fn details(w: &Watch) -> Value {
    let area = match &w.rule.area {
        None => "everywhere",
        Some(Area::Polygon { .. }) => "polygon",
        Some(Area::Layer { .. }) => "layer",
    };
    json!({
        "kinds": w.rule.kinds, "severity": w.rule.severity, "area": area, "enabled": w.enabled,
    })
}

pub async fn watch_create(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Body(b): Body<NewWatch>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    b.area.as_ref().map(area).transpose()?;
    let t = now();
    let w = Watch {
        id: new_id(),
        author: Some(p.account()?.user.login.clone()),
        enabled: true,
        created: t,
        updated: t,
        rule: Rule {
            name: text(&b.name, "the name", 120)?,
            kinds: unique(b.kinds),
            severity: b.severity,
            area: b.area,
        },
    };
    let e = p
        .event("watch.create", ip)
        .target(&w.id)
        .details(details(&w));
    sources::blocking(&app, move |app| {
        check_layer(app, &p, w.rule.area.as_ref())?;
        let quota = app.config.limits.watches_per_org;
        app.store.watch_create(p.org()?, &w, quota, e)?;
        let out = watch_json(app, &w, &layer_ids(app, &p)?);
        Ok((StatusCode::CREATED, Json(out)))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditWatch {
    name: Option<String>,
    kinds: Option<Vec<EventKind>>,
    severity: Option<Level>,
    #[serde(default, deserialize_with = "nullable")]
    area: Option<Option<Area>>,
    enabled: Option<bool>,
}

pub async fn watch_update(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
    Body(b): Body<EditWatch>,
) -> ApiResult<Json<Value>> {
    let name = b.name.map(|n| text(&n, "the name", 120)).transpose()?;
    b.area.iter().flatten().try_for_each(area)?;
    sources::blocking(&app, move |app| {
        let org = p.org()?;
        let all = app.store.watches(org)?;
        let mut w = all
            .into_iter()
            .find(|w| w.id == id)
            .ok_or(StoreError::NotFound)?;
        let before = (w.rule.clone(), w.enabled);
        if let Some(n) = name {
            w.rule.name = n;
        }
        if let Some(k) = b.kinds {
            w.rule.kinds = unique(k);
        }
        if let Some(s) = b.severity {
            w.rule.severity = s;
        }
        if let Some(a) = b.area {
            check_layer(app, &p, a.as_ref())?;
            w.rule.area = a;
        }
        if let Some(e) = b.enabled {
            w.enabled = e;
        }
        if before != (w.rule.clone(), w.enabled) {
            // Twice in one second is a change too.
            w.updated = now().max(w.updated + 1);
            let e = p
                .event("watch.update", ip)
                .target(&w.id)
                .details(details(&w));
            app.store.watch_update(org, &w, e)?;
        }
        Ok(Json(watch_json(app, &w, &layer_ids(app, &p)?)))
    })
    .await
}

pub async fn watch_delete(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let org = p.org()?.to_owned();
    let e = p.event("watch.delete", ip).target(&id);
    app.db(move |s| s.watch_delete(&org, &id, e)).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ------------------------------------------------------------------ alerts --

#[derive(Deserialize)]
pub struct AlertParams {
    state: Option<AlertState>,
    limit: Option<u32>,
    before: Option<i64>,
}

fn alert_json(a: &Alert, names: &BTreeMap<String, String>) -> Value {
    let e = &a.event;
    json!({
        "id": a.id, "seq": a.seq,
        "watch": { "id": a.watch, "name": names.get(&a.watch) },
        "source": a.source, "object": a.object, "kind": e.kind, "severity": a.level,
        "value": e.value, "names": e.names, "position": e.position, "at": time(e.at),
        "observed": a.observed.map(time), "opened": time(a.opened),
        "raised": a.raised.map(time), "ended": a.ended.map(time),
        "acknowledged": a.acked.as_ref().map(|(t, by)| json!({ "at": time(*t), "by": by })),
    })
}

/// Sources whose alerts the reader may see.
fn visible(app: &App, p: &Principal) -> ApiResult<Vec<String>> {
    let shown = app.shown(p)?.sources;
    Ok(shown.iter().map(|s| s.definition.id.clone()).collect())
}

/// A rule around a layer that somebody may not see would tell where it is.
pub(super) fn told(app: &App, p: &Principal, org: &str) -> ApiResult<Allowed> {
    let ids = |who: &Reader| -> ApiResult<HashSet<String>> {
        let list = app.store.layers(org, who)?;
        Ok(list.into_iter().map(|l| l.id).collect())
    };
    let (all, own) = (ids(&crate::events::check::SERVER)?, ids(&p.reader())?);
    let hidden = app.store.watches(org)?.into_iter().filter(|w| {
        matches!(&w.rule.area, Some(Area::Layer { layer, .. }) if all.contains(layer) && !own.contains(layer))
    });
    Ok(Allowed {
        sources: visible(app, p)?,
        hidden: hidden.map(|w| w.id).collect(),
    })
}

fn watch_names(app: &App, org: &str) -> ApiResult<BTreeMap<String, String>> {
    let all = app.store.watches(org)?;
    Ok(all.into_iter().map(|w| (w.id, w.rule.name)).collect())
}

pub async fn alerts(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
    Query(q): Query<AlertParams>,
) -> ApiResult<Json<Value>> {
    let limit = q.limit.unwrap_or(100);
    if !(1..=MOST as u32).contains(&limit) {
        return Err(bad("limit is 1 to 500"));
    }
    sources::blocking(&app, move |app| {
        let org = p.org()?;
        let from = told(app, &p, org)?;
        let state = q.state.unwrap_or(AlertState::Open);
        let list = app.store.alerts(org, &from, state, q.before, limit)?;
        let next = list.last().filter(|_| list.len() as u32 == limit);
        let names = watch_names(app, org)?;
        Ok(Json(json!({
            "open": app.store.alerts_open(org, &from)?,
            "alerts": list.iter().map(|a| alert_json(a, &names)).collect::<Vec<_>>(),
            "next": next.map(|a| a.seq), "now": time(now()),
        })))
    })
    .await
}

pub async fn alert_ack(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let e = p.event("alert.ack", ip).target(&id);
    sources::blocking(&app, move |app| {
        let org = p.org()?;
        let by = p.account()?.user.login.clone();
        let from = told(app, &p, org)?;
        let a = app.store.alert_ack(org, &from, &id, &by, e)?;
        Ok(Json(alert_json(&a, &watch_names(app, org)?)))
    })
    .await
}

// ------------------------------------------------------------- what is near --

#[derive(Deserialize)]
pub struct NearParams {
    radius_km: f64,
    layers: Option<String>,
    lang: Option<String>,
}

struct Near<'a> {
    app: &'a App,
    p: &'a Principal,
    toll: &'a Toll,
    position: [f64; 2],
    shape: Option<Shape>,
    km: f64,
    window: [f64; 4],
    lang: usize,
}

impl Near<'_> {
    fn distance(&self, p: [f64; 2]) -> f64 {
        match &self.shape {
            Some(s) => distance(p, s),
            None => crate::events::area::kilometres(p, self.position),
        }
    }

    fn own(&self, id: &str) -> ApiResult<Option<Value>> {
        let (org, who) = (self.p.org()?, self.p.reader());
        let (info, body) = match self.app.store.layer_get(org, &who, id) {
            Ok(l) => l,
            Err(StoreError::NotFound) => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        self.toll.pay_objects(self.app, info.features);
        let shapes = crate::geojson::shapes(&body).map_err(ApiError::internal)?;
        // An object of several points is one, by the nearest of them.
        let mut best: BTreeMap<usize, (f64, Neighbour)> = BTreeMap::new();
        for s in shapes {
            let d = crate::events::area::between(self.position, self.shape.as_ref(), &s.shape);
            if d > self.km || best.get(&s.index).is_some_and(|b| b.0 <= d) {
                continue;
            }
            let n = Neighbour {
                id: None,
                name: s.name,
                category: None,
                position: events::position(&s.shape),
                distance_km: d,
            };
            best.insert(s.index, (d, n));
        }
        let mut list: Vec<_> = best.into_iter().collect();
        list.sort_by(|a, b| a.1.0.total_cmp(&b.1.0));
        let count = list.len();
        list.truncate(NEAR_OBJECTS);
        let objects = list.into_iter().map(|(index, (_, n))| {
            let mut v = json!(n);
            v["index"] = json!(index);
            v
        });
        Ok(Some(json!({
            "id": id, "origin": "own", "name": info.name, "count": count,
            "objects": objects.collect::<Vec<_>>(),
        })))
    }

    fn map(&self, id: &str) -> ApiResult<Option<(Value, bool)>> {
        let at = |p| self.distance(p);
        let found = super::catalog::near(
            self.app,
            id,
            self.window,
            self.km,
            &at,
            NEAR_OBJECTS,
            self.lang,
        )?;
        Ok(found.map(|(count, objects, complete)| {
            let v = json!({
                "id": id, "origin": "map", "name": null, "count": count, "objects": objects,
            });
            (v, complete)
        }))
    }

    fn source(&self, id: &str) -> ApiResult<Option<Value>> {
        let s = match self.app.shown_source(id, self.p) {
            Ok(s) if s.current.is_some() => s,
            Ok(_) | Err(StoreError::NotFound) => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        if s.definition.shape == dataengine::definition::Shape::Raster {
            return Ok(None);
        }
        let q = dataengine::Query {
            bbox: Some(self.window),
            limit: usize::MAX,
            ..Default::default()
        };
        let (objects, _) = self.app.engine()?.query(id, &q)?;
        self.toll.pay_objects(self.app, objects.len() as u64);
        let mut list: Vec<Neighbour> = objects
            .into_iter()
            .map(|o| Neighbour {
                distance_km: crate::events::area::between(
                    self.position,
                    self.shape.as_ref(),
                    &o.geometry,
                ),
                position: events::position(&o.geometry),
                name: Some(sources::in_language(&o.names, LANGS[self.lang]))
                    .filter(|n| !n.is_empty())
                    .map(str::to_owned),
                category: o.category,
                id: Some(o.id),
            })
            .filter(|n| n.distance_km <= self.km)
            .collect();
        list.sort_by(|a, b| a.distance_km.total_cmp(&b.distance_km));
        let count = list.len();
        list.truncate(NEAR_OBJECTS);
        Ok(Some(json!({
            "id": id, "origin": "source", "name": null, "count": count, "objects": list,
        })))
    }
}

/// Layers of the organization and objects of the map around an event.
pub async fn nearby(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path((source, object)): Path<(String, String)>,
    Query(q): Query<NearParams>,
) -> ApiResult<Json<Value>> {
    radius(q.radius_km)?;
    if let Principal::Key(k) = &p
        && !k.scopes.contains(&Scope::Search)
    {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "scope_missing",
            "the key does not have the required scope",
        ));
    }
    let asked: Option<Vec<String>> = q
        .layers
        .filter(|l| !l.is_empty())
        .map(|l| l.split(',').map(str::to_owned).collect());
    let long = |l: &Vec<String>| l.len() > NEAR_LAYERS || l.iter().any(|l| l.len() > 64);
    if asked.as_ref().is_some_and(long) {
        return Err(bad("layers is up to 12 ids"));
    }
    let lang = super::geo::lang(q.lang)?;
    let lang = LANGS.iter().position(|l| *l == lang).unwrap_or(1);
    let toll = app.toll(&p, ip.0);
    let shared = app.clone();
    let work = move || {
        let app = &*shared;
        toll.open(app)?;
        let s = app.shown_source(&source, &p)?;
        let e = events::event(&s).ok_or_else(ApiError::not_found)?;
        let o = app.engine()?.object(&source, &object)?;
        let level = e.level(&o).ok_or_else(ApiError::not_found)?;
        let position = events::position(&o.geometry);
        let shape = match o.geometry {
            Shape::Point(_) => None,
            s => Some(s),
        };
        let b = shape
            .as_ref()
            .map_or([position[0], position[1], position[0], position[1]], bounds);
        let near = Near {
            app,
            p: &p,
            toll: &toll,
            position,
            shape,
            km: q.radius_km,
            window: reach(b, q.radius_km),
            lang,
        };
        let (mut layers, mut partial, mut more) = (Vec::new(), false, false);
        let ids = match asked {
            Some(ids) => ids,
            None => {
                let mut own = app.store.layers(p.org()?, &p.reader())?;
                own.sort_by_key(|l| std::cmp::Reverse(l.updated));
                more = own.len() > NEAR_LAYERS;
                own.into_iter().take(NEAR_LAYERS).map(|l| l.id).collect()
            }
        };
        for id in &ids {
            if let Some((v, complete)) = near.map(id)? {
                partial |= !complete;
                layers.push(v);
            } else if let Some(v) = near.own(id)? {
                layers.push(v);
            } else if let Some(v) = near.source(id)? {
                layers.push(v);
            }
        }
        Ok(Json(json!({
            "source": source, "object": object, "kind": e.kind, "severity": level,
            "position": position, "radius_km": q.radius_km, "layers": layers,
            // Not all countries around are ready, or there are more layers.
            "partial": partial, "more_layers": more,
        })))
    };
    app.source_pool.run(work).await?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_over_the_date_line() {
        assert_eq!(boxes("1,2,3,4"), Some(vec![[1.0, 2.0, 3.0, 4.0]]));
        assert_eq!(
            boxes("170,-5,-175,5"),
            Some(vec![[170.0, -5.0, 180.0, 5.0], [-180.0, -5.0, -175.0, 5.0]])
        );
        for bad in [
            "",
            "1,2,3",
            "190,0,-170,1",
            "170,5,-170,1",
            "NaN,0,1,1",
            "170,0,-190,1",
        ] {
            assert!(boxes(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn cursors_and_kinds() {
        let (at, source, id) = cursor("17.usgs-earthquakes.us7000.a/b").unwrap();
        assert_eq!(
            (at.0, &source[..], &id[..]),
            (17, "usgs-earthquakes", "us7000.a/b")
        );
        assert!(cursor("").is_none() && cursor("1.a").is_none() && cursor("x.a.b").is_none());
        assert_eq!(kinds("fire,air").unwrap().len(), 2);
        assert!(kinds("fire,").is_err() && kinds("war").is_err());
    }
}
