//! Which other sites may show the map in a frame. Nobody may until an
//! administrator names them; everything but `/embed` is never framed.

use super::sources;
use crate::App;
use crate::auth::{Ip, Principal};
use crate::error::{ApiError, ApiResult, Body};
use crate::net::normalize_origin;
use axum::extract::State;
use axum::http::HeaderValue;
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::{Arc, RwLock};

/// The page of the map without its panels.
pub const PAGE: &str = "/embed";
const FACT: &str = "embed.sites";
/// All of them are in a header of every such page.
const MOST: usize = 50;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sites {
    sites: Vec<String>,
}

/// The policy of the page as it is sent; `None`: no site is allowed.
#[derive(Default)]
pub struct Frames(RwLock<Option<HeaderValue>>);

impl Frames {
    pub fn policy(&self) -> Option<HeaderValue> {
        self.0.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn set(&self, sites: &[String]) {
        let csp = crate::CSP.replace(
            "frame-ancestors 'none'",
            &format!("frame-ancestors {}", sites.join(" ")),
        );
        let v = (!sites.is_empty()).then(|| HeaderValue::from_str(&csp).ok());
        *self.0.write().unwrap_or_else(|e| e.into_inner()) = v.flatten();
    }
}

fn known(app: &App) -> ApiResult<Vec<String>> {
    let v = app.store.fact(FACT)?;
    // What cannot be read allows nobody.
    Ok(v.and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default())
}

impl App {
    pub(crate) fn load_frames(&self) {
        match known(self) {
            Ok(sites) => self.frames.set(&sites),
            Err(_) => tracing::error!("cannot read which sites may show the map"),
        }
    }
}

pub async fn sites(State(app): State<Arc<App>>) -> ApiResult<Json<Sites>> {
    sources::blocking(&app, |app| Ok(Json(Sites { sites: known(app)? }))).await
}

pub async fn sites_set(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Body(b): Body<Sites>,
) -> ApiResult<Json<Sites>> {
    if b.sites.len() > MOST {
        return Err(ApiError::bad_request(format!("at most {MOST} sites")));
    }
    let mut sites = b
        .sites
        .iter()
        .map(|s| normalize_origin(s))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| ApiError::bad_request("a site is like https://example.kz"))?;
    sites.sort();
    sites.dedup();
    let e = p
        .event("embed.sites", ip)
        .details(json!({ "sites": sites }));
    sources::blocking(&app, move |app| {
        let text = serde_json::to_string(&sites).map_err(|e| ApiError::internal(e.into()))?;
        app.store.fact_set(FACT, &text)?;
        app.store.audit(e)?;
        app.frames.set(&sites);
        Ok(Json(Sites { sites }))
    })
    .await
}
