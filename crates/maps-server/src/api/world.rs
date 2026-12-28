//! The world as one map: what it is made of, and the answers for
//! `dataset=world`.

use super::geo::{
    RouteAnswer, RouteWithHeights, card, corrupted, own_answer, preparing, route_error,
    unknown_dataset,
};
use crate::App;
use crate::error::{ApiError, ApiResult, Query};
use crate::features;
use crate::terrain::{self, Sampler};
use crate::world::World;
use crate::world::route::Trouble;
use crate::world::search::Found;
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use geobuild::territory::WORLD;
use geocore::Coord;
use geosearch::SearchQuery;
use geosource::registry::COUNTRIES;
use routing::{Lang, RouteError, RouteRequest};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;

/// The world, if it is meant: by its name, or because no dataset is named and
/// every one is a part of it.
pub fn whole(app: &App, dataset: Option<&str>) -> ApiResult<Option<Arc<World>>> {
    match dataset {
        Some(WORLD) => app.catalog.world().ok_or_else(unknown_dataset).map(Some),
        Some(_) => Ok(None),
        None => {
            let part = |d: &Arc<crate::data::Dataset>| d.territory.is_some();
            let world = app.catalog.world().filter(|w| !w.members.is_empty());
            Ok(world.filter(|_| app.catalog.all().iter().all(part)))
        }
    }
}

/// `GET /api/v1/world`: what is installed and what is not.
pub async fn world(State(app): State<Arc<App>>) -> ApiResult<Response> {
    let w = app.catalog.world().ok_or_else(unknown_dataset)?;
    let one = |d: &Arc<crate::data::Dataset>| {
        let mut v = json!(d.info());
        let m = &d.manifest;
        v["created"] = json!(m.created);
        v["bytes"] = json!(m.files().map(|f| f.1).sum::<u64>());
        v["countries"] = json!(d.territory.as_ref().map(|t| &t.countries));
        v["sources"] = json!(m.sources);
        v["ready"] = json!(d.features.as_ref().is_none_or(|f| f.index().is_some()));
        v
    };
    let mut members: Vec<&Arc<_>> = w.members.iter().collect();
    members.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
    let installed = |id: &str| app.catalog.get(id).is_some();
    let missing: Vec<Value> = COUNTRIES
        .iter()
        .filter(|r| !installed(r.id))
        .map(|r| json!({"id": r.id, "names": {"kk": r.names[0], "ru": r.names[1], "en": r.names[2]}}))
        .collect();
    Ok(Json(json!({
        "id": WORLD,
        "version": w.version,
        "base": one(&w.base),
        "members": members.into_iter().map(one).collect::<Vec<_>>(),
        // Installed, but without a territory: only maps of their own.
        "apart": app.catalog.all().iter()
            .filter(|d| d.territory.is_none())
            .map(|d| d.manifest.id.clone())
            .collect::<Vec<_>>(),
        "missing": missing,
    }))
    .into_response())
}

#[derive(Deserialize)]
pub struct Place {
    lat: f64,
    lon: f64,
}

/// `GET /api/v1/world/at`: whose data are shown at a place.
pub async fn at(State(app): State<Arc<App>>, Query(p): Query<Place>) -> ApiResult<Json<Value>> {
    let w = app.catalog.world().ok_or_else(unknown_dataset)?;
    let c = super::geo::point(Some(p.lat), Some(p.lon))?.ok_or_else(ApiError::not_found)?;
    let owner = w.owner(c);
    let country = match owner {
        Some(_) => None,
        None => w.country(c),
    };
    Ok(Json(json!({
        "dataset": owner.map(|d| &d.manifest.id),
        "names": owner.map(|d| &d.manifest.names),
        "country": country,
        "routing": w.roads_at(c).is_some(),
    })))
}

pub async fn search(app: &App, w: Arc<World>, q: SearchQuery) -> ApiResult<Json<Found>> {
    if q.q.is_empty() {
        return Ok(Json(Found::default()));
    }
    let work = move || {
        w.find(&q)
            .map_err(|e| corrupted(&e.dataset, "search.jgf", e.error))
    };
    app.search_pool.run(work).await?.map(Json)
}

pub async fn reverse(
    app: &App,
    w: Arc<World>,
    at: Coord,
    lang: String,
    limit: usize,
    settlement: bool,
) -> ApiResult<Json<Found>> {
    let work = move || {
        let found = if settlement {
            w.nearest_settlement(at, &lang)
        } else {
            w.reverse(at, &lang, limit)
        };
        found.map_err(|e| corrupted(&e.dataset, "search.jgf", e.error))
    };
    app.reverse_pool.run(work).await?.map(Json)
}

#[derive(Serialize)]
pub struct PlacedCard {
    #[serde(flatten)]
    card: features::Card,
    dataset: String,
}

/// An object of any country. `at` tells where to look first; without it only
/// those countries are asked that are ready.
pub async fn feature(
    app: &Arc<App>,
    id: &str,
    at: Option<Coord>,
    lang: String,
) -> ApiResult<Response> {
    let w = app.catalog.world().ok_or_else(unknown_dataset)?;
    let id = features::parse_id(id)
        .ok_or_else(|| ApiError::bad_request("an id is n, w, r or o and a number"))?;
    let mut list = at.map_or_else(Vec::new, |c| w.at(c));
    let near = list.len();
    let others = w.members.iter().chain([&w.base]);
    for d in others {
        if !list.iter().any(|x| Arc::ptr_eq(x, d)) {
            list.push(d.clone());
        }
    }
    list.retain(|d| d.features.is_some());
    for d in &list[..near.min(list.len())] {
        super::geo::indexed(app, d).await;
    }
    let app2 = app.clone();
    let found = app
        .search_pool
        .run(move || {
            let mut soon = None;
            for (n, d) in list.iter().enumerate() {
                let ready = d.features.as_ref().is_some_and(|f| f.index().is_some());
                if !ready {
                    // The country the object is in, or a server that has
                    // just been started.
                    if n < near || !d.on_demand() {
                        soon.get_or_insert(d);
                    }
                    continue;
                }
                if let Some(card) = card(d, id, &lang)? {
                    let dataset = d.manifest.id.clone();
                    return Ok(PlacedCard { card, dataset });
                }
            }
            Err(match soon {
                Some(d) => preparing(&app2, d),
                None => ApiError::not_found(),
            })
        })
        .await??;
    Ok(Json(found).into_response())
}

pub fn no_roads(lang: Lang, n: usize) -> ApiError {
    let n = n + 1;
    let text = match lang {
        Lang::Kk => format!(
            "{n}-нүктенің жанында жол деректері жоқ: ол теңізде тұр немесе оның елі орнатылмаған"
        ),
        Lang::Ru => format!(
            "Для места, где стоит точка {n}, нет данных о дорогах: это море или страна, которая не установлена"
        ),
        Lang::En => format!(
            "There is no road data for the place of point {n}: it is at sea, or its country is not installed"
        ),
    };
    ApiError::new(StatusCode::NOT_FOUND, "no_routing_data", text)
}

pub fn no_way(lang: Lang) -> ApiError {
    let text = match lang {
        Lang::Kk => {
            "Шекара арқылы өтетін маршрут табылмады: орнатылған елдердің жолдары бұл нүктелерді қоспайды"
        }
        Lang::Ru => {
            "Маршрут через границу не найден: дороги установленных стран не соединяют эти точки"
        }
        Lang::En => {
            "No route across the border was found: the roads of the installed countries do not join these points"
        }
    };
    ApiError::new(StatusCode::NOT_FOUND, "no_border_route", text)
}

pub async fn route(
    app: &Arc<App>,
    w: Arc<World>,
    r: RouteRequest,
    points: Vec<Coord>,
) -> ApiResult<Json<RouteAnswer>> {
    let shared = app.clone();
    app.route_pool
        .run_with(move |cancel| {
            let trouble = |t: Trouble| match t {
                Trouble::NoRoads(n) => no_roads(r.lang, n),
                Trouble::NoWay => no_way(r.lang),
                Trouble::Route(n, e) => {
                    let d = n.map_or(&w.base, |n| &w.members[n]);
                    route_error(d, e, r.lang)
                }
            };
            let sets = points
                .iter()
                .enumerate()
                .map(|(i, c)| w.roads_at(*c).ok_or(Trouble::NoRoads(i)))
                .collect::<Result<Vec<_>, _>>()
                .map_err(trouble)?;
            // Within one country nothing is different.
            let one = sets.iter().all(|n| *n == sets[0]);
            let mut alone = None;
            if one {
                let d = &w.members[sets[0]];
                let Some(router) = &d.router else {
                    return Err(no_roads(r.lang, 0));
                };
                match router.route_with(&r, cancel) {
                    Ok(found) => return Ok(Json(own_answer(&shared, d, w.fine_base(), &r, found))),
                    // Perhaps there is a way around through a neighbour.
                    Err(e @ RouteError::NoRoute) => alone = Some(route_error(d, e, r.lang)),
                    Err(e) => return Err(route_error(d, e, r.lang)),
                }
            }
            let found = match (w.route(&r, &sets, cancel), alone) {
                (Ok(f), _) => f,
                (Err(Trouble::NoWay), Some(e)) => return Err(e),
                (Err(t), _) => return Err(trouble(t)),
            };
            let relief = found.sets.iter().all(|n| {
                let router = w.members[*n].router.as_ref();
                router.is_some_and(|x| x.uses_relief(r.profile))
            });
            let used: Vec<_> = found.sets.iter().map(|n| &w.members[*n]).collect();
            let base = w.fine_base().into_iter();
            let mut heights: Vec<Sampler> = used
                .iter()
                .copied()
                .chain(base)
                .filter_map(|d| d.terrain.as_ref())
                .map(|t| Sampler::new(t, &shared.heights))
                .collect();
            let elevation =
                terrain::profile(&mut heights, &found.route.geometry, &found.route.structures)
                    // Damaged heights cost the profile and not the route.
                    .unwrap_or_else(|e| {
                        corrupted(used[0], "terrain.jgf", e);
                        None
                    });
            Ok(Json(RouteAnswer {
                routes: vec![RouteWithHeights {
                    elevation,
                    relief,
                    route: found.route,
                }],
                waypoints: found.waypoints,
                crossings: found.crossings,
            }))
        })
        .await?
}
