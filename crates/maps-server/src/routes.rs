//! The table of routes: what exists, who may call it, what answers.

use crate::App;
use crate::api::{
    account, analytics, catalog, data_center, fields, geo, manage, personal, sources, statistics,
    system, updates, world,
};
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

const UPLOAD: &str = "/api/v1/data/uploads/{id}";
const IMPORT: &str = "/api/v1/sources/import";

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
    let data = Access::Data {
        role: Role::Admin,
        change: true,
    };
    let look = Access::Data {
        role: Role::Admin,
        change: false,
    };
    let trust = Access::Data {
        role: Role::Owner,
        change: true,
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
        route(POST, "/api/v1/auth/totp/begin", viewer, account::totp_begin),
        route(
            POST,
            "/api/v1/auth/totp/confirm",
            viewer,
            account::totp_confirm,
        ),
        route(
            POST,
            "/api/v1/auth/totp/disable",
            viewer,
            account::totp_disable,
        ),
        route(GET, "/api/v1/datasets", map(None, false), geo::datasets),
        route(GET, "/api/v1/world", map(None, false), world::world),
        route(GET, "/api/v1/world/at", map(None, false), world::at),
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
        route(GET, "/api/v1/catalog", card, catalog::catalog),
        route(GET, "/api/v1/catalog/objects", card, catalog::objects),
        route(POST, "/api/v1/analytics/hexes", search, analytics::hexes),
        route(GET, "/api/v1/statistics/{source}", card, statistics::values),
        route(
            GET,
            "/api/v1/statistics/{source}/borders",
            card,
            statistics::borders,
        ),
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
        route(PATCH, "/api/v1/layers/{id}", write, personal::layer_update),
        route(DELETE, "/api/v1/layers/{id}", write, personal::layer_delete),
        route(GET, "/api/v1/data/status", look, data_center::status),
        route(GET, "/api/v1/data/packages", data, data_center::packages),
        route(
            DELETE,
            "/api/v1/data/packages/{file}",
            data,
            data_center::package_delete,
        ),
        route(GET, "/api/v1/data/pictures", data, fields::pictures),
        route(GET, "/api/v1/data/uploads", data, data_center::uploads),
        route(
            POST,
            "/api/v1/data/uploads",
            data,
            data_center::upload_create,
        ),
        route(PUT, UPLOAD, data, data_center::upload_put),
        route(DELETE, UPLOAD, data, data_center::upload_delete),
        route(GET, "/api/v1/data/jobs", data, data_center::jobs),
        route(POST, "/api/v1/data/jobs", data, data_center::job_create),
        route(
            POST,
            "/api/v1/data/jobs/{id}/{order}",
            data,
            data_center::job_steer,
        ),
        route(
            POST,
            "/api/v1/data/datasets/{id}/{version}/activate",
            data,
            data_center::dataset_activate,
        ),
        route(
            DELETE,
            "/api/v1/data/datasets/{id}/{version}",
            data,
            data_center::dataset_delete,
        ),
        route(
            GET,
            "/api/v1/data/packages/{file}/preview",
            data,
            updates::preview,
        ),
        route(GET, "/api/v1/data/updates", data, updates::updates),
        route(PUT, "/api/v1/data/updates/token", data, updates::token_set),
        route(
            DELETE,
            "/api/v1/data/updates/token",
            data,
            updates::token_delete,
        ),
        route(GET, "/api/v1/data/history", look, updates::history),
        route(POST, "/api/v1/data/trust", trust, updates::trust_add),
        route(
            DELETE,
            "/api/v1/data/trust/{fingerprint}",
            trust,
            updates::trust_delete,
        ),
        route(GET, "/api/v1/sources", look, sources::list),
        route(POST, "/api/v1/sources", data, sources::create),
        route(PATCH, "/api/v1/sources/{id}", data, sources::update),
        route(DELETE, "/api/v1/sources/{id}", data, sources::delete),
        route(PUT, "/api/v1/sources/{id}/key", data, sources::key_set),
        route(
            DELETE,
            "/api/v1/sources/{id}/key",
            data,
            sources::key_delete,
        ),
        route(POST, "/api/v1/sources/test", data, sources::test),
        route(POST, IMPORT, data, sources::import),
        route(POST, "/api/v1/sources/{id}/sync", data, sources::sync),
        route(POST, "/api/v1/sources/{id}/cancel", data, sources::cancel),
        route(GET, "/api/v1/sources/{id}/runs", look, sources::runs),
        route(
            GET,
            "/api/v1/sources/{id}/versions",
            look,
            sources::versions,
        ),
        route(
            POST,
            "/api/v1/sources/{id}/rollback",
            data,
            sources::rollback,
        ),
        route(GET, "/api/v1/sources/{id}/export", look, sources::export),
        route(
            GET,
            "/api/v1/sources/{id}/objects/{object}",
            card,
            sources::object,
        ),
        route(
            GET,
            "/api/v1/sources/{id}/objects/{object}/snapshot",
            search,
            sources::snapshot,
        ),
        route(
            GET,
            "/api/v1/sources/{id}/images/{version}/{z}/{x}/{y}",
            tiles,
            sources::image,
        ),
        route(
            GET,
            "/api/v1/sources/{id}/fields/{version}/{field}",
            tiles,
            fields::field,
        ),
        route(GET, "/api/v1/sources/{id}/dates", tiles, fields::dates),
        route(
            GET,
            "/api/v1/sources/{id}/forecast",
            card,
            sources::forecast,
        ),
        route(GET, "/api/v1/themes", look, sources::themes),
        route(POST, "/api/v1/themes", data, sources::theme_create),
        route(PATCH, "/api/v1/themes/{id}", data, sources::theme_update),
        route(DELETE, "/api/v1/themes/{id}", data, sources::theme_delete),
    ]
}

pub fn router(app: &Arc<App>) -> Router<Arc<App>> {
    let limits = &app.config.limits;
    let mut out = Router::new();
    for r in routes() {
        let body = match r.access {
            Access::Org { .. } => limits.layer_bytes,
            Access::Data { .. } if r.path == UPLOAD => limits.chunk_bytes,
            Access::Data { .. } if r.path == IMPORT => limits.import_bytes,
            // Definitions with their legends and names in three languages.
            Access::Data { .. } => limits.body_bytes.max(256 << 10),
            _ => limits.body_bytes,
        };
        let handler = r.handler.layer(DefaultBodyLimit::max(body)).layer(
            axum::middleware::from_fn_with_state((app.clone(), r.access), guard),
        );
        out = out.route(r.path, handler);
    }
    out.method_not_allowed_fallback(crate::web::method_not_allowed)
        .fallback(crate::web::fallback)
}
