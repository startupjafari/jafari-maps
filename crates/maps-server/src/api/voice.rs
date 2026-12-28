//! Requests by voice and answers aloud, see [`crate::voice`].

use super::sources::blocking;
use crate::App;
use crate::auth::Principal;
use crate::error::{ApiError, ApiResult, Body, Query};
use crate::voice::{LANGS, Line, MAX_SPOKEN, samples};
use axum::extract::State;
use axum::extract::rejection::BytesRejection;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use bytes::Bytes;
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::OwnedSemaphorePermit;

const PATIENCE: Duration = Duration::from_secs(10);

fn unavailable() -> ApiError {
    ApiError::new(
        StatusCode::SERVICE_UNAVAILABLE,
        "voice_unavailable",
        "there is no voice on this server now",
    )
}

fn known(lang: &str) -> ApiResult<()> {
    if LANGS.contains(&lang) {
        return Ok(());
    }
    Err(ApiError::bad_request("the language is kk, ru or en"))
}

/// Both permits go to the work itself: it goes on also when whoever has asked
/// is gone, and the next must not start beside it.
async fn turn(line: &Line) -> ApiResult<[OwnedSemaphorePermit; 2]> {
    let busy = || {
        ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "overloaded",
            "others are speaking now",
        )
        .retry(3)
    };
    let place = line.places.clone().try_acquire_owned();
    let place = place.map_err(|_| busy())?;
    let turn = tokio::time::timeout(PATIENCE, line.turn.clone().acquire_owned()).await;
    let turn = turn.map_err(|_| busy())?.map_err(ApiError::internal)?;
    Ok([place, turn])
}

pub async fn about(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
) -> ApiResult<Json<Value>> {
    if app.check_skill(&p, "/api/v1/voice/listen").await.is_err() {
        return Ok(Json(json!({ "listen": [], "unsure": [], "speak": [] })));
    }
    let ((listen, unsure), speak) = tokio::try_join!(
        blocking(&app, |app| Ok(app.voice.hears())),
        blocking(&app, |app| Ok(app.voice.speaks())),
    )?;
    Ok(Json(
        json!({ "listen": listen, "unsure": unsure, "speak": speak }),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spoken {
    lang: String,
}

pub async fn listen(
    State(app): State<Arc<App>>,
    Query(q): Query<Spoken>,
    body: Result<Bytes, BytesRejection>,
) -> ApiResult<Json<Value>> {
    known(&q.lang)?;
    let body = body.map_err(|e| match e.status() {
        StatusCode::PAYLOAD_TOO_LARGE => ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "too_large",
            "the sound is longer than 30 seconds",
        ),
        _ => ApiError::bad_request("the body could not be read"),
    })?;
    if samples(&body).is_none() {
        return Err(ApiError::bad_request(
            "the sound is WAV: 16 kHz, 16 bits, one channel, 0.3 to 30 seconds",
        ));
    }
    let permits = turn(&app.voice.hearing).await?;
    let start = Instant::now();
    let text = blocking(&app, move |app| {
        let _permits = permits;
        let sound = samples(&body).unwrap_or_default();
        app.voice.hear(sound, &q.lang).map_err(|e| {
            tracing::warn!(code = e.code(), "speech was not heard");
            unavailable()
        })
    })
    .await?;
    Ok(Json(json!({
        "text": text,
        "ms": u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX),
    })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Saying {
    text: String,
    lang: String,
}

pub async fn speak(State(app): State<Arc<App>>, Body(r): Body<Saying>) -> ApiResult<Response> {
    known(&r.lang)?;
    let text = r.text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() || text.chars().count() > MAX_SPOKEN || text.chars().any(char::is_control) {
        return Err(ApiError::bad_request("the text is 1 to 600 characters"));
    }
    let permits = turn(&app.voice.speaking).await?;
    let sound = blocking(&app, move |app| {
        let _permits = permits;
        app.voice.say(&text, &r.lang).map_err(|e| {
            tracing::warn!(code = e.code(), "nothing was spoken");
            unavailable()
        })
    })
    .await?;
    Ok(([(header::CONTENT_TYPE, "audio/wav")], sound).into_response())
}
