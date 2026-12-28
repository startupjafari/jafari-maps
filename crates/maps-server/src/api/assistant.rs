//! Requests to the map in plain words, read by Jafari Nano.

use super::geo::unknown_dataset;
use super::sources::blocking;
use crate::App;
use crate::auth::Principal;
use crate::error::{ApiError, ApiResult, Body};
use crate::nano::{Before, TIMEOUT, WAKE, plain};
use crate::store::now;
use axum::extract::State;
use axum::http::StatusCode;
use axum::{Extension, Json};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(super) const PATIENCE: Duration = Duration::from_secs(4);

pub(super) fn unavailable() -> ApiError {
    ApiError::new(
        StatusCode::SERVICE_UNAVAILABLE,
        "assistant_unavailable",
        "Jafari Nano does not answer",
    )
}

/// Whether there is somebody to ask. The model is woken by the way: until the
/// request is written, it is there.
pub async fn about(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
) -> ApiResult<Json<Value>> {
    // For whom it is closed, there is nobody to ask.
    if app.check_skill(&p, "/api/v1/assistant/plan").await.is_err() {
        return Ok(Json(json!({ "ready": false })));
    }
    let ready = blocking(&app, |app| Ok(app.nano.as_ref().is_some_and(|n| n.ready()))).await?;
    if ready && app.nano.as_ref().is_some_and(|n| n.cold(now())) {
        let app = app.clone();
        tokio::spawn(async move {
            let _permit = app.nano_permits.acquire().await;
            blocking(&app, |app| {
                Ok(app
                    .nano
                    .as_ref()
                    .map(|n| n.plan("Лети в Астану", None, WAKE)))
            })
            .await
            .map(drop)
        });
    }
    Ok(Json(json!({ "ready": ready })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    text: String,
    before: Option<Last>,
    /// Whose map is on the screen; without it, that of the Earth.
    body: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Last {
    text: String,
    plan: Value,
}

pub async fn plan(State(app): State<Arc<App>>, Body(r): Body<Request>) -> ApiResult<Json<Value>> {
    let text =
        plain(&r.text).ok_or_else(|| ApiError::bad_request("the text is 1 to 300 characters"))?;
    let before = r
        .before
        .map(|b| Before::new(&b.text, &b.plan).ok_or(b))
        .transpose()
        .map_err(|_| ApiError::bad_request("before is an earlier text with its plan"))?;
    let nano = app.nano.as_ref().ok_or_else(unavailable)?;
    let on_body = r.body.filter(|b| b != geocore::body::EARTH.id);
    if let Some(body) = &on_body {
        app.catalog.planet(body).ok_or_else(unknown_dataset)?;
    }
    if on_body.is_none()
        && let Some(plan) = nano.known(&text, before.as_ref())
    {
        return Ok(Json(json!({ "plan": plan, "ms": 0 })));
    }
    // Somebody else is asking, or the model is being woken: not for long.
    let permit = tokio::time::timeout(PATIENCE, app.nano_permits.acquire()).await;
    let _permit = permit
        .map_err(|_| unavailable())?
        .map_err(ApiError::internal)?;
    let start = Instant::now();
    let plan = blocking(&app, move |app| {
        let nano = app.nano.as_ref().ok_or_else(unavailable)?;
        let plan = if on_body.is_some() {
            nano.plan_on_body(&text, TIMEOUT).map(|p| json!(p))
        } else {
            nano.learn(&text, before.as_ref(), TIMEOUT)
                .map(|p| json!(p))
        };
        plan.map_err(|e| {
            tracing::warn!(code = e.code(), "Jafari Nano did not answer");
            unavailable()
        })
    })
    .await?;
    Ok(Json(json!({
        "plan": plan,
        "ms": u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX),
    })))
}
