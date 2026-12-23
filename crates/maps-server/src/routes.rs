//! The table of routes: what exists, who may call it, what answers.

use crate::App;
use crate::api::{account, geo, manage, personal, system};
use crate::auth::{Access, guard};
use crate::store::{Role, Scope};
use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::handler::Handler;
use axum::http::Method;
use axum::routing::{MethodFilter, MethodRouter, on};
use std::sync::Arc;

pub struct Route {
    #[cfg_attr(not(test), allow(dead_code, reason = "tests walk the table"))]
    pub method: Method,
    pub path: &'static str,
    pub access: Access,
    handler: MethodRouter<Arc<App>>,
}

fn route<H: Handler<T, Arc<App>>, T: 'static>(
    method: Method,
    path: &'static str,
    access: Access,
    handler: H,
) -> Route {
    let filter = MethodFilter::try_from(method.clone()).unwrap_or(MethodFilter::GET);
    Route {
        method,
        path,
        access,
        handler: on(filter, handler),
    }
}

pub fn routes() -> Vec<Route> {
    const GET: Method = Method::GET;
    const POST: Method = Method::POST;
    const PUT: Method = Method::PUT;
    const PATCH: Method = Method::PATCH;
    const DELETE: Method = Method::DELETE;
    use Access::{Open, User};
    let map = |scope, heavy| Access::Map { scope, heavy };
    let tiles = map(Some(Scope::Tiles), false);
    let heights = map(Some(Scope::Tiles), true);
    let search = map(Some(Scope::Search), true);
    let card = map(Some(Scope::Search), false);
    let routing = map(Some(Scope::Routing), true);
    let read = Access::Org {
        role: Role::Viewer,
        scope: Scope::LayersRead,
    };
    let write = Access::Org {
        role: Role::Editor,
        scope: Scope::LayersWrite,
    };
    let (viewer, admin) = (User(Role::Viewer), User(Role::Admin));
    vec![
        route(GET, "/healthz", Open, system::healthz),
        route(GET, "/readyz", Open, system::readyz),
        route(GET, "/metrics", Open, system::metrics),
        route(GET, "/api/v1/auth/status", Open, account::status),
        route(POST, "/api/v1/auth/setup", Open, account::setup),
        route(POST, "/api/v1/auth/login", Open, account::sign_in),
        route(POST, "/api/v1/auth/logout", viewer, account::sign_out),
        route(GET, "/api/v1/auth/me", viewer, account::me),
        route(POST, "/api/v1/auth/password", viewer, account::password),
        route(GET, "/api/v1/datasets", map(None, false), geo::datasets),
        route(
            GET,
            "/api/v1/tiles/{dataset}/{version}/{z}/{x}/{y}",
            tiles,
            geo::tile,
        ),
        route(
            GET,
            "/api/v1/terrain/{dataset}/{version}/{z}/{x}/{y}",
            tiles,
            geo::terrain_tile,
        ),
        route(POST, "/api/v1/elevation", heights, geo::elevation),
        route(GET, "/api/v1/search", search, geo::search),
        route(GET, "/api/v1/reverse", search, geo::reverse),
        route(GET, "/api/v1/features/{dataset}/{id}", card, geo::feature),
        route(POST, "/api/v1/route", routing, geo::route),
        route(GET, "/api/v1/users", admin, manage::users),
        route(POST, "/api/v1/users", admin, manage::user_create),
        route(PATCH, "/api/v1/users/{id}", admin, manage::user_update),
        route(DELETE, "/api/v1/users/{id}", admin, manage::user_delete),
        route(GET, "/api/v1/keys", admin, manage::keys),
        route(POST, "/api/v1/keys", admin, manage::key_create),
        route(DELETE, "/api/v1/keys/{id}", admin, manage::key_delete),
        route(GET, "/api/v1/audit", admin, manage::audit),
        route(GET, "/api/v1/places", viewer, personal::places),
        route(POST, "/api/v1/places", viewer, personal::place_create),
        route(PATCH, "/api/v1/places/{id}", viewer, personal::place_update),
        route(
            DELETE,
            "/api/v1/places/{id}",
            viewer,
            personal::place_delete,
        ),
        route(GET, "/api/v1/layers", read, personal::layers),
        route(POST, "/api/v1/layers", write, personal::layer_create),
        route(GET, "/api/v1/layers/{id}", read, personal::layer_get),
        route(PUT, "/api/v1/layers/{id}", write, personal::layer_replace),
        route(DELETE, "/api/v1/layers/{id}", write, personal::layer_delete),
    ]
}

pub fn router(app: &Arc<App>) -> Router<Arc<App>> {
    let limits = &app.config.limits;
    let mut out = Router::new();
    for r in routes() {
        let layers = matches!(r.access, Access::Org { .. });
        let body = if layers {
            limits.layer_bytes
        } else {
            limits.body_bytes
        };
        let handler = r.handler.layer(DefaultBodyLimit::max(body)).layer(
            axum::middleware::from_fn_with_state((app.clone(), r.access), guard),
        );
        out = out.route(r.path, handler);
    }
    out.method_not_allowed_fallback(crate::web::method_not_allowed)
        .fallback(crate::web::fallback)
}
