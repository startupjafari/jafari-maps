//! A link for a customer: when the vehicle comes, for one trip. It names
//! neither the vehicle nor where it is, only how much of the way is left.

use super::geo::{self, DatasetParam};
use super::time;
use crate::App;
use crate::auth::{Ip, Principal};
use crate::error::{ApiError, ApiResult, Body, Path, Query};
use crate::tracks::Eta;
use crate::tracks::store::links::{Goal, Link};
use axum::extract::State;
use axum::http::StatusCode;
use axum::{Extension, Json};
use routing::{Lang, Profile, RouteRequest};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

const HOURS: std::ops::RangeInclusive<u32> = 1..=72;
/// The way is not looked for again sooner, however many ask.
const AGAIN: Duration = Duration::from_secs(20);
/// A position is an old one after this, milliseconds.
const STALE: i64 = 600_000;
const NAME: usize = 120;

fn time_ms(t: i64) -> String {
    jiff::Timestamp::from_millisecond(t)
        .unwrap_or_default()
        .to_string()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewLink {
    device: String,
    /// Where it is awaited.
    to: [f64; 2],
    name: String,
    hours: u32,
    #[serde(default)]
    profile: Option<Profile>,
    #[serde(default)]
    dataset: Option<String>,
}

fn link_json(l: &Link) -> Value {
    json!({
        "id": l.id, "device": l.device.id, "device_name": l.device.name, "name": l.goal.name,
        "to": l.goal.position, "author": l.author, "created": time(l.created),
        "expires": time(l.expires), "arrived": l.arrived.map(time_ms),
    })
}

pub async fn create(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Body(b): Body<NewLink>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let name = b.name.trim().to_owned();
    if name.is_empty() || name.chars().count() > NAME || name.chars().any(char::is_control) {
        return Err(ApiError::bad_request("name is 1 to 120 characters"));
    }
    if !HOURS.contains(&b.hours) {
        return Err(ApiError::bad_request("hours is 1 to 72"));
    }
    geo::point(Some(b.to[1]), Some(b.to[0]))?;
    let goal = Goal {
        position: b.to,
        name,
        profile: b.profile.unwrap_or(Profile::Car),
        dataset: b.dataset.filter(|d| d.len() <= 64),
    };
    let shared = app.clone();
    let work = move || {
        let app = &*shared;
        let org = p.org()?;
        app.tracks_on(org)?;
        let db = app.track_db(false).map_err(ApiError::internal)?;
        let db = db.ok_or_else(ApiError::not_found)?;
        let now = crate::store::now();
        let expires = now + i64::from(b.hours) * 3600;
        let author = p.account().ok().map(|a| a.user.login.clone());
        let who = p.reader();
        let span = (now, expires);
        let (id, token) = db.link_add(org, &who, &b.device, author.as_deref(), &goal, span)?;
        let e = p.event("arrival.create", ip).target(&b.device);
        app.store
            .audit(e.details(json!({ "link": id, "hours": b.hours })))?;
        let answer = json!({ "id": id, "token": token, "expires": time(expires) });
        Ok((StatusCode::CREATED, Json(answer)))
    };
    app.source_pool.run(work).await?
}

pub async fn list(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
) -> ApiResult<Json<Vec<Value>>> {
    let shared = app.clone();
    let work = move || {
        let list = match shared.track_db(false).map_err(ApiError::internal)? {
            Some(db) => db.links(p.org()?, &p.reader(), crate::store::now())?,
            None => Vec::new(),
        };
        Ok(Json(list.iter().map(link_json).collect()))
    };
    app.source_pool.run(work).await?
}

pub async fn revoke(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let shared = app.clone();
    let work = move || {
        let db = shared.track_db(false).map_err(ApiError::internal)?;
        let db = db.ok_or_else(ApiError::not_found)?;
        let device = db.link_end(p.org()?, &p.reader(), &id)?;
        let e = p.event("arrival.revoke", ip).target(device);
        shared.store.audit(e.details(json!({ "link": id })))?;
        Ok(StatusCode::NO_CONTENT)
    };
    app.source_pool.run(work).await?
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Secret {
    /// In the body: an address is written down in many places.
    token: String,
}

/// For anybody who has the secret. Unknown, taken back and over are the same.
pub async fn open(State(app): State<Arc<App>>, Body(b): Body<Secret>) -> ApiResult<Json<Value>> {
    if !(20..=100).contains(&b.token.len()) {
        return Err(ApiError::not_found());
    }
    let shared = app.clone();
    let work = move || {
        let db = shared.track_db(false).map_err(ApiError::internal)?;
        let db = db.ok_or_else(ApiError::not_found)?;
        let trip = db.link_open(&b.token, crate::store::now())?;
        // Turned off since: nothing is told any more.
        shared
            .tracks_on(&trip.org)
            .map_err(|_| ApiError::not_found())?;
        ApiResult::Ok(trip)
    };
    let trip = app.source_pool.run(work).await??;
    let left = match &trip.last {
        Some(f) => {
            let old = {
                let mut all = app.tracks.etas.lock().unwrap_or_else(|e| e.into_inner());
                all.retain(|_, e| e.asked.elapsed() < Duration::from_secs(3600));
                all.get(&trip.id)
                    .filter(|e| e.at == f.at || e.asked.elapsed() < AGAIN)
                    .map(|e| (e.at, e.left))
            };
            match old {
                Some(known) => Some(known),
                None => {
                    let left = way(&app, f.position, &trip.goal).await?;
                    let mut all = app.tracks.etas.lock().unwrap_or_else(|e| e.into_inner());
                    let (at, asked) = (f.at, Instant::now());
                    all.insert(trip.id.clone(), Eta { asked, at, left });
                    Some((at, left))
                }
            }
        }
        None => None,
    };
    let now = jiff::Timestamp::now().as_millisecond();
    let (at, rest) = left.map_or((None, None), |(at, rest)| (Some(at), rest));
    let round = |m: f64| (m / 100.0).round() * 100.0;
    Ok(Json(json!({
        "name": trip.goal.name, "to": trip.goal.position,
        "metres": rest.map(|r| round(r.0)), "seconds": rest.map(|r| r.1.round()),
        // Counted from when the vehicle was there, not from now.
        "arrives": rest.zip(at).map(|(r, at)| time_ms(at + (r.1 * 1000.0) as i64)),
        "at": at.map(time_ms), "stale": at.is_some_and(|t| now - t > STALE),
        "arrived": trip.arrived.map(time_ms), "expires": time(trip.expires), "now": time_ms(now),
    })))
}

/// Metres and seconds of the rest; without a way there are no numbers.
async fn way(app: &Arc<App>, from: [f64; 2], goal: &Goal) -> ApiResult<Option<(f64, f64)>> {
    let r = RouteRequest {
        profile: goal.profile,
        points: vec![from, goal.position],
        alternatives: 0,
        lang: Lang::default(),
        avoid: Vec::new(),
        depart_bearing: None,
        vehicle: None,
        avoid_areas: Vec::new(),
        booths: Vec::new(),
    };
    let dataset = goal.dataset.clone();
    match geo::route(State(app.clone()), Query(DatasetParam { dataset }), Body(r)).await {
        Ok(Json(a)) => Ok(a
            .routes
            .first()
            .map(|r| (r.route.distance, r.route.duration))),
        Err(e) if e.status == StatusCode::NOT_FOUND || e.status == StatusCode::BAD_REQUEST => {
            Ok(None)
        }
        Err(e) => Err(e),
    }
}
