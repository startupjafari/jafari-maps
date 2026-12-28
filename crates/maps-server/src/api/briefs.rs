//! The brief of the morning: the plan of a person and what was made by it.
//! Everything here is of whoever asks, and of nobody else.

use super::{sources, time};
use crate::App;
use crate::auth::{Ip, Principal};
use crate::error::{ApiError, ApiResult, Body, Path};
use crate::events::brief::{KEEP_DAYS, next};
use crate::events::store::{BriefPlan, russian};
use crate::store::{StoreError, now};
use axum::extract::State;
use axum::http::StatusCode;
use axum::{Extension, Json};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

/// Layers of one plan.
const LAYERS: usize = 50;

fn plan_json(p: Option<&BriefPlan>, next: Option<i64>) -> Value {
    json!({
        "plan": p, "next": next.map(time), "keep_days": KEEP_DAYS,
    })
}

pub async fn plan(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
) -> ApiResult<Json<Value>> {
    let a = p.account()?;
    let (org, user) = (a.org.id.clone(), a.user.id.clone());
    let plan = app.db(move |s| s.brief_plan(&org, &user)).await?;
    let at = plan.as_ref().map(|p| next(now(), p.hour, p.offset_minutes));
    Ok(Json(plan_json(plan.as_ref(), at)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewPlan {
    hour: u8,
    offset_minutes: i32,
    zone: String,
    places: bool,
    #[serde(default)]
    layers: Vec<String>,
    #[serde(default)]
    mail: bool,
    #[serde(default = "russian")]
    lang: String,
}

pub async fn plan_set(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Body(b): Body<NewPlan>,
) -> ApiResult<Json<Value>> {
    if b.hour > 23 {
        return Err(ApiError::bad_request("the hour is 0 to 23"));
    }
    if !(-12 * 60..=14 * 60).contains(&b.offset_minutes) {
        return Err(ApiError::bad_request("the offset is -720 to 840 minutes"));
    }
    let named = |c: u8| c.is_ascii_alphanumeric() || b"/_+-".contains(&c);
    if b.zone.is_empty() || b.zone.len() > 64 || !b.zone.bytes().all(named) {
        return Err(ApiError::bad_request("the zone is like Asia/Almaty"));
    }
    if !["kk", "ru", "en"].contains(&&b.lang[..]) {
        return Err(ApiError::bad_request("the language is kk, ru or en"));
    }
    let mut layers = b.layers;
    layers.sort();
    layers.dedup();
    if layers.len() > LAYERS || (!b.places && layers.is_empty()) {
        return Err(ApiError::bad_request("choose the places or 1 to 50 layers"));
    }
    let plan = BriefPlan {
        hour: b.hour,
        offset_minutes: b.offset_minutes,
        zone: b.zone,
        places: b.places,
        layers,
        mail: b.mail,
        lang: b.lang,
    };
    // Neither the hour nor the zone: they tell of the life of a person.
    let e = p
        .event("brief.plan", ip)
        .details(json!({ "places": plan.places, "layers": plan.layers.len(), "mail": plan.mail }));
    sources::blocking(&app, move |app| {
        let a = p.account()?;
        // One that may not be seen is as if it did not exist.
        let seen = app.store.layers(&a.org.id, &p.reader())?;
        if plan.layers.iter().any(|l| !seen.iter().any(|s| s.id == *l)) {
            return Err(StoreError::NotFound.into());
        }
        let at = next(now(), plan.hour, plan.offset_minutes);
        app.store
            .brief_plan_set(&a.org.id, &a.user.id, &plan, at, e)?;
        Ok(Json(plan_json(Some(&plan), Some(at))))
    })
    .await
}

pub async fn plan_delete(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
) -> ApiResult<StatusCode> {
    let a = p.account()?;
    let (org, user) = (a.org.id.clone(), a.user.id.clone());
    let e = p.event("brief.stop", ip);
    app.db(move |s| s.brief_plan_delete(&org, &user, e)).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn list(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
) -> ApiResult<Json<Vec<Value>>> {
    let a = p.account()?;
    let (org, user) = (a.org.id.clone(), a.user.id.clone());
    let all = app.db(move |s| s.briefs(&org, &user)).await?;
    let one = |(day, t): &(String, i64)| json!({ "day": day, "created": time(*t) });
    Ok(Json(all.iter().map(one).collect()))
}

pub async fn one(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
    Path(day): Path<String>,
) -> ApiResult<Json<Value>> {
    let a = p.account()?;
    let (org, user) = (a.org.id.clone(), a.user.id.clone());
    let b = app.db(move |s| s.brief(&org, &user, &day)).await?;
    let mut out = b.body;
    out["day"] = json!(b.day);
    out["created"] = json!(time(b.created));
    Ok(Json(out))
}
