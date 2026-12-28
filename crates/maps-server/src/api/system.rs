//! Health and metrics.

use crate::App;
use crate::auth::Peer;
use crate::crypto::token_hash;
use crate::error::ApiError;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde_json::{Value, json};
use std::sync::Arc;

pub async fn healthz() -> Json<Value> {
    Json(json!({ "status": "ok" }))
}

/// Ready when the database answers and the datasets have been looked at.
/// Having no data is not an error: the first start looks like that.
pub async fn readyz(State(app): State<Arc<App>>) -> Response {
    let database = app.db(|s| s.ping()).await.is_ok();
    let scanned = app.catalog.scanned();
    let ready = database && scanned;
    let body = json!({
        "status": if ready { "ready" } else { "not_ready" },
        "database": database,
        "datasets_scanned": scanned,
        "datasets": app.catalog.all().len() + app.catalog.planets().len(),
    });
    let status = if ready {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (status, Json(body)).into_response()
}

/// A page of another site may point its own name at 127.0.0.1 and then read
/// the answer in a browser of this machine; the name remains in `Host`.
fn host_is_here(headers: &HeaderMap) -> bool {
    let Some(host) = headers.get(header::HOST) else {
        // HTTP/2 has it in the address, and browsers do not speak it here.
        return true;
    };
    let host = host.to_str().unwrap_or("evil.example");
    let name = match host.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => host,
    };
    let ip = name.trim_start_matches('[').trim_end_matches(']');
    !name.contains('.') || ip.parse::<std::net::IpAddr>().is_ok()
}

pub async fn metrics(
    State(app): State<Arc<App>>,
    Extension(peer): Extension<Peer>,
    headers: HeaderMap,
) -> Response {
    let allowed = match &app.config.metrics_token {
        Some(want) => headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            // Hashes, so that the comparison time says nothing.
            .is_some_and(|got| token_hash(got) == token_hash(want)),
        // A request through a local proxy also comes from loopback.
        None => {
            peer.0.ip().to_canonical().is_loopback()
                && !["x-forwarded-for", "x-real-ip", "forwarded", "via"]
                    .iter()
                    .any(|h| headers.contains_key(*h))
                && host_is_here(&headers)
        }
    };
    if !allowed {
        return ApiError::unauthorized().into_response();
    }
    let datasets: Vec<_> = app
        .catalog
        .all()
        .iter()
        .map(|d| (d.manifest.id.clone(), d.manifest.version.clone()))
        .collect();
    let open = app.config.limits.max_connections - app.connections.available_permits();
    let mut text = app.metrics.render(&datasets, open);
    let state = super::sources::blocking(&app, |app| {
        let Some(engine) = &app.engine else {
            return Ok(String::new());
        };
        let s = app.layer_state()?;
        for x in &s.sources {
            if let Some(last) = &x.last_run {
                let id = &x.definition.id;
                let runs = || engine.runs(id, 1000).unwrap_or_default();
                app.metrics.count_runs(id, last, app.started, runs);
            }
        }
        Ok(app.metrics.render_sources(&s.sources))
    })
    .await;
    // The rest is worth more than an error.
    text.push_str(&state.unwrap_or_default());
    ([(header::CONTENT_TYPE, "text/plain; version=0.0.4")], text).into_response()
}
