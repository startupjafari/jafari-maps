//! The journal of those on duty, and drills.

use super::{sources, text, time};
use crate::App;
use crate::auth::{Ip, Principal};
use crate::crypto::new_id;
use crate::error::{ApiError, ApiResult, Body, Path, Query};
use crate::outbox::duty::{Deed, Drill, Entry, Page, Scene, message};
use crate::store::now;
use axum::extract::State;
use axum::http::StatusCode;
use axum::{Extension, Json};
use dataengine::definition::{EventKind, Level};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

/// Drills of one organization at a time.
const RUNNING: u32 = 5;
const LISTED: u32 = 50;

fn bad(message: &str) -> ApiError {
    ApiError::bad_request(message)
}

fn drill_json(d: &Drill) -> Value {
    let s = &d.scene;
    json!({
        "id": d.id, "drill": true, "name": s.name, "kind": s.kind, "severity": s.level,
        "position": s.position, "radius_km": s.radius_km, "note": s.note,
        "started": time(d.started), "by": d.by, "ended": d.ended.map(time),
    })
}

fn entry_json(e: &Entry) -> Value {
    json!({
        "id": e.id, "seq": e.seq, "at": time(e.at), "by": e.by, "action": e.deed,
        "text": e.page.text, "drill": e.drill.is_some(),
        "alert_id": e.alert, "drill_id": e.drill, "drill_name": e.page.drill,
        "event": e.page.event.as_ref().map(|v| json!({
            "kind": v.kind, "at": time(v.at), "names": v.names, "position": v.position,
            "value": v.value,
        })),
    })
}

#[derive(Deserialize)]
pub struct JournalParams {
    /// An alert or a drill.
    about: Option<String>,
    limit: Option<u32>,
    before: Option<i64>,
}

pub async fn journal(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
    Query(q): Query<JournalParams>,
) -> ApiResult<Json<Value>> {
    let limit = q.limit.unwrap_or(100);
    if !(1..=500).contains(&limit) {
        return Err(bad("limit is 1 to 500"));
    }
    sources::blocking(&app, move |app| {
        let org = p.org()?;
        let from = super::events::told(app, &p, org)?;
        let list = app
            .store
            .journal(org, &from, q.about.as_deref(), q.before, limit)?;
        let next = list.last().filter(|_| list.len() as u32 == limit);
        Ok(Json(json!({
            "entries": list.iter().map(entry_json).collect::<Vec<_>>(),
            "next": next.map(|e| e.seq), "now": time(now()),
        })))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewEntry {
    text: String,
    alert_id: Option<String>,
    drill_id: Option<String>,
}

pub async fn journal_add(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Body(b): Body<NewEntry>,
) -> ApiResult<StatusCode> {
    let said = text(&b.text, "the text", 2000)?;
    if b.alert_id.is_some() && b.drill_id.is_some() {
        return Err(bad("an entry is of an alert or of a drill"));
    }
    sources::blocking(&app, move |app| {
        let org = p.org()?;
        let e = Entry {
            seq: 0,
            id: new_id(),
            at: now(),
            by: p.account()?.user.login.clone(),
            deed: Deed::Note,
            alert: b.alert_id,
            drill: b.drill_id,
            page: Page {
                text: said,
                ..Page::default()
            },
        };
        let from = super::events::told(app, &p, org)?;
        let a = p.event("journal.add", ip).target(&e.id);
        app.store.journal_add(org, &from, &e, a)?;
        Ok(StatusCode::CREATED)
    })
    .await
}

pub async fn drills(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
) -> ApiResult<Json<Vec<Value>>> {
    let org = p.org()?.to_owned();
    let list = app.db(move |s| s.drills(&org, LISTED)).await?;
    Ok(Json(list.iter().map(drill_json).collect()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewDrill {
    name: String,
    kind: EventKind,
    severity: Option<Level>,
    position: [f64; 2],
    radius_km: Option<f64>,
    note: Option<String>,
}

/// Tells the channels that want drills; the others hear nothing.
fn tell(app: &App, org: &str, d: &Drill) {
    let told = || -> crate::store::Result<()> {
        for c in app.store.channels(org)? {
            if c.enabled && c.data.drills {
                app.tell(org, &c, &message(&c.data, d))?;
            }
        }
        Ok(())
    };
    if let Err(e) = told() {
        tracing::error!("a drill was not told of: {e}");
    }
}

pub async fn drill_start(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Body(b): Body<NewDrill>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let name = text(&b.name, "the name", 120)?;
    let [lon, lat] = b.position;
    if !(-180.0..=180.0).contains(&lon) || !(-90.0..=90.0).contains(&lat) {
        return Err(bad("position is longitude and latitude"));
    }
    let radius_km = b.radius_km.unwrap_or(10.0);
    if !(0.1..=500.0).contains(&radius_km) {
        return Err(bad("radius_km is 0.1 to 500"));
    }
    let note = match b.note.as_deref().map(str::trim) {
        None | Some("") => String::new(),
        Some(n) => text(n, "the note", 2000)?,
    };
    sources::blocking(&app, move |app| {
        let org = p.org()?;
        let d = Drill {
            id: new_id(),
            started: now(),
            by: p.account()?.user.login.clone(),
            ended: None,
            scene: Scene {
                name,
                kind: b.kind,
                level: b.severity.unwrap_or(Level::Critical),
                position: b.position,
                radius_km,
                note,
            },
        };
        let a = p.event("drill.start", ip).target(&d.id);
        app.store.drill_start(org, &d, RUNNING, a)?;
        tell(app, org, &d);
        Ok((StatusCode::CREATED, Json(drill_json(&d))))
    })
    .await
}

pub async fn drill_end(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    sources::blocking(&app, move |app| {
        let org = p.org()?;
        let by = p.account()?.user.login.clone();
        let was = app.store.drills(org, u32::MAX)?;
        let ran = was.iter().any(|d| d.id == id && d.ended.is_none());
        let a = p.event("drill.end", ip).target(&id);
        let d = app.store.drill_end(org, &id, &by, now(), a)?;
        if ran {
            tell(app, org, &d);
        }
        Ok(Json(drill_json(&d)))
    })
    .await
}
