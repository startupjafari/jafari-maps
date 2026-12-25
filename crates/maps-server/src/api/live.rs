//! What moves: satellites, aircraft and ships for whoever has them on the map. A
//! person causes a request to the outside here; the data engine counts them
//! and shares every answer.

use super::sources::blocking;
use super::statistics::Answer;
use super::time;
use crate::App;
use crate::auth::Principal;
use crate::error::{ApiError, ApiResult, Path, Query};
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::Response;
use axum::{Extension, Json};
use dataengine::SourceState;
use dataengine::live::Kind;
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex, PoisonError};

const SATELLITES: &str = "celestrak-satellites";
const AIRCRAFT: &str = "adsb-lol-aircraft";
/// The first one is the world, the other its addition near Finland.
const SHIPS: [&str; 2] = ["aishub-ships", "digitraffic-ships"];
/// In the order of the numbers in the answer.
const KINDS: [Kind; 6] = [
    Kind::Other,
    Kind::Station,
    Kind::Kazakhstan,
    Kind::Navigation,
    Kind::Weather,
    Kind::Internet,
];
const FARTHEST: f64 = 4_000_000.0;

/// The list of satellites ready to be sent, and when its data came.
#[derive(Default)]
pub struct Ready(Mutex<Option<(i64, Arc<Answer>)>>);

fn source(s: &SourceState) -> Value {
    let (d, l) = (&s.definition, &s.definition.license);
    json!({
        "id": d.id, "names": d.names, "license": l.id,
        "attribution": l.attribution, "url": l.url, "notice": l.notice,
    })
}

/// Whoever waits for a source waits here and not in a thread.
async fn work<T: Send + 'static>(
    app: &Arc<App>,
    f: impl FnOnce(&App) -> ApiResult<T> + Send + 'static,
) -> ApiResult<T> {
    let permit = app.live_permits.clone().acquire_owned().await;
    let permit = permit.map_err(ApiError::internal)?;
    blocking(app, move |app| {
        let _permit = permit;
        f(app)
    })
    .await
}

pub async fn satellites(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let answer = work(&app, move |app| {
        let s = app.shown_source(SATELLITES, &p)?;
        let list = app.engine()?.satellites(SATELLITES)?;
        let mut ready = app
            .satellites
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some((fetched, a)) = &*ready
            && *fetched == list.fetched
        {
            return Ok(a.clone());
        }
        let kind = |k: Kind| KINDS.iter().position(|x| *x == k).unwrap_or(0);
        let a = Answer::new(
            &json!({
                "fetched": time(list.fetched),
                "fresh_for": s.fresh_for,
                "source": source(&s),
                "kinds": KINDS,
                "names": list.all.iter().map(|s| &s.name).collect::<Vec<_>>(),
                "kind": list.all.iter().map(|s| kind(s.kind)).collect::<Vec<_>>(),
                "orbits": list.all.iter().map(|s| (
                    s.id, s.epoch, s.motion, s.eccentricity, s.inclination,
                    s.node, s.perigee, s.anomaly, s.drag,
                )).collect::<Vec<_>>(),
            }),
            None,
        )?;
        *ready = Some((list.fetched, a.clone()));
        Ok(a)
    })
    .await?;
    Ok(answer.send(&headers))
}

pub async fn satellite(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
    Path(number): Path<u32>,
) -> ApiResult<Json<Value>> {
    work(&app, move |app| {
        let s = app.shown_source(SATELLITES, &p)?;
        let card = app.engine()?.satellite(SATELLITES, number)?;
        let mut out = serde_json::to_value(&card).map_err(ApiError::internal)?;
        out["epoch"] = json!(time(card.satellite.epoch as i64));
        out["source"] = source(&s);
        Ok(Json(out))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Around {
    lon: Option<f64>,
    lat: Option<f64>,
    /// Metres.
    radius: Option<f64>,
}

impl Around {
    /// `None` is the whole world.
    fn checked(&self) -> ApiResult<Option<([f64; 2], f64)>> {
        match (self.lon, self.lat, self.radius) {
            (None, None, None) => Ok(None),
            (Some(lon), Some(lat), Some(radius))
                if (-180.0..=180.0).contains(&lon)
                    && (-90.0..=90.0).contains(&lat)
                    && (0.0..=FARTHEST).contains(&radius) =>
            {
                Ok(Some(([lon, lat], radius.max(1.0))))
            }
            _ => Err(ApiError::bad_request(
                "lon, lat and radius up to 4000000 metres, or none of them for the whole world",
            )),
        }
    }
}

pub async fn aircraft(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
    Query(q): Query<Around>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let around = q.checked()?;
    // The world is megabytes: packed.
    let answer = work(&app, move |app| {
        let s = app.shown_source(AIRCRAFT, &p)?;
        let sight = app.engine()?.aircraft(AIRCRAFT, around)?;
        Answer::new(
            &json!({
                "aircraft": sight.aircraft,
                "cells": sight.cells,
                "unknown": sight.unknown,
                "next": sight.next,
                "spent": sight.spent,
                "source": source(&s),
            }),
            None,
        )
    })
    .await?;
    Ok(answer.send(&headers))
}

pub async fn ships(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
    Query(q): Query<Around>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let around = q.checked()?;
    let answer = work(&app, move |app| {
        let mut sources = Vec::new();
        let mut refused = None;
        for id in SHIPS {
            match app.shown_source(id, &p) {
                // To show the places on a map is allowed, to hand them on to
                // programs of others is not.
                Ok(s) if matches!(p, Principal::Key(_)) && !s.definition.license.redistribute => {
                    refused = refused.or(Some(ApiError::forbidden()));
                }
                Ok(s) => sources.push(s),
                Err(e) => refused = refused.or(Some(e.into())),
            }
        }
        if let (true, Some(e)) = (sources.is_empty(), refused) {
            return Err(e);
        }
        let ids: Vec<&str> = sources.iter().map(|s| &*s.definition.id).collect();
        let sea = app.engine()?.ships(&ids, around)?;
        let source = |s: &Arc<SourceState>| {
            let mut v = source(s);
            let missing = sea.missing.iter().find(|m| m.0 == s.definition.id);
            v["missing"] = json!(missing.map(|m| m.1));
            v
        };
        Answer::new(
            &json!({
                "ships": sea.ships,
                "total": sea.total,
                "next": sea.next,
                "waiting": sea.waiting,
                "sources": sources.iter().map(source).collect::<Vec<_>>(),
            }),
            None,
        )
    })
    .await?;
    Ok(answer.send(&headers))
}
