//! `POST /api/v1/reach`: everything that can be reached from a place in time.

use super::geo::{DatasetParam, point, route_error};
use super::world;
use crate::App;
use crate::auth::{Ip, Principal};
use crate::error::{ApiError, ApiResult, Body, Query};
use crate::world::route::Trouble;
use axum::extract::State;
use axum::http::StatusCode;
use axum::{Extension, Json};
use geocore::Coord;
use routing::{Cancel, Field, MAX_STATES, Start, Waypoint, Zone, ZoneRequest};
use serde::Serialize;
use std::sync::Arc;

/// States looked at that cost as much as one heavy request.
const STATES: f64 = 200_000.0;

#[derive(Serialize)]
pub struct ReachAnswer {
    /// Where on a road the start is.
    waypoint: Option<Waypoint>,
    zones: Vec<Zone>,
    /// Metres between places that the outlines tell apart.
    resolution: f64,
    /// Whose roads were used, the first is that of the start.
    datasets: Vec<String>,
}

pub async fn reach(
    State(app): State<Arc<App>>,
    Extension(who): Extension<Principal>,
    Extension(ip): Extension<Ip>,
    Query(q): Query<DatasetParam>,
    Body(r): Body<ZoneRequest>,
) -> ApiResult<Json<ReachAnswer>> {
    r.check().map_err(|e| {
        let status = StatusCode::from_u16(e.status()).unwrap_or(StatusCode::BAD_REQUEST);
        ApiError::new(status, e.code(), e.message(r.lang))
    })?;
    point(Some(r.point[1]), Some(r.point[0]))?;
    let toll = app.toll(&who, ip.0);
    toll.open(&app)?;
    let whole = world::whole(&app, q.dataset.as_deref())?;
    let mut list = Vec::new();
    if whole.is_none() {
        list = match &q.dataset {
            Some(id) => vec![
                app.catalog
                    .get(id)
                    .ok_or_else(super::geo::unknown_dataset)?,
            ],
            None => app.catalog.all(),
        };
        let at = Coord::from_degrees(r.point[0], r.point[1]);
        list.retain(|d| d.router.is_some() && d.bbox.contains(at));
        if list.is_empty() {
            return Err(ApiError::new(
                StatusCode::NOT_FOUND,
                "outside_coverage",
                "no dataset with roads covers this place",
            ));
        }
    }
    let shared = app.clone();
    let work = move |cancel: &Cancel| {
        let answer = |field: &Field, waypoint, datasets| {
            toll.pay(&shared, (MAX_STATES - field.left) as f64 / STATES);
            Ok(Json(ReachAnswer {
                waypoint,
                zones: field.zones(&r.minutes),
                resolution: field.resolution(),
                datasets,
            }))
        };
        if let Some(w) = &whole {
            let found = w.zone_at(&r, cancel).map_err(|t| match t {
                Trouble::NoRoads(n) => world::no_roads(r.lang, n),
                Trouble::NoWay => world::no_way(r.lang),
                Trouble::Route(n, e) => {
                    route_error(n.map_or(&w.base, |n| &w.members[n]), e, r.lang)
                }
            })?;
            let name = |n: &usize| w.members[*n].manifest.id.clone();
            let sets = found.sets.iter().map(name).collect();
            return answer(&found.field, found.waypoint, sets);
        }
        let mut first_error = None;
        for d in &list {
            let Some(router) = &d.router else { continue };
            let mut field = Field::new(&r);
            match router.flood(&r, &Start::Point, &[], &mut field, cancel) {
                Ok((_, on)) => return answer(&field, on, vec![d.manifest.id.clone()]),
                Err(e) => {
                    let e = route_error(d, e, r.lang);
                    if e.status != StatusCode::NOT_FOUND {
                        return Err(e);
                    }
                    first_error.get_or_insert(e);
                }
            }
        }
        Err(first_error.unwrap_or_else(ApiError::not_found))
    };
    app.route_pool.run_with(work).await?
}
