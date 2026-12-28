//! Facts and quoted sentences of an encyclopedia for the answers of Jafari
//! Nano. The file is put into the data directory by `jmaps know`.

use super::sources::blocking;
use crate::App;
use crate::error::{ApiError, ApiResult, Body};
use crate::nano::plain;
use axum::Json;
use axum::extract::State;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;

pub fn open(data: &Path) -> Option<know::Know> {
    let file = data.join("know/know.sqlite");
    if !file.exists() {
        return None;
    }
    know::Know::open(&file)
        .inspect_err(|e| tracing::warn!("the base of knowledge is not read: {e:#}"))
        .ok()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    text: String,
    /// In which it is to be answered.
    lang: String,
    /// The subject that was spoken of: "and what is its area?".
    before: Option<i64>,
}

/// `known` is `null` when there is no base or nothing in it.
pub async fn know(State(app): State<Arc<App>>, Body(r): Body<Request>) -> ApiResult<Json<Value>> {
    let text =
        plain(&r.text).ok_or_else(|| ApiError::bad_request("the text is 1 to 300 characters"))?;
    let known = blocking(&app, move |app| match &app.know {
        Some(k) => k.ask(&text, &r.lang, r.before).map_err(ApiError::internal),
        None => Ok(None),
    })
    .await?;
    Ok(Json(json!({ "known": known })))
}
