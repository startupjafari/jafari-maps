//! Favourite places of a user and map layers of an organization.

use super::{nullable, text, time};
use crate::App;
use crate::auth::{Ip, Principal};
use crate::crypto::new_id;
use crate::error::{ApiError, ApiResult, Body, Path};
use crate::geojson;
use crate::store::{LayerAccess, LayerInfo, Place, PlaceData, Reader, Role, now};
use axum::body::Bytes;
use axum::extract::State;
use axum::extract::rejection::BytesRejection;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

fn place_json(p: &Place) -> Value {
    json!({
        "id": p.id, "name": p.data.name, "note": p.data.note, "position": p.data.position,
        "color": p.data.color, "created": time(p.created),
    })
}

fn position(p: [f64; 2]) -> ApiResult<[f64; 2]> {
    if (-180.0..=180.0).contains(&p[0]) && (-90.0..=90.0).contains(&p[1]) {
        Ok(p)
    } else {
        Err(ApiError::bad_request("the position is out of range"))
    }
}

fn note(n: &str) -> ApiResult<String> {
    if n.chars().count() > 2000 || n.contains('\0') {
        return Err(ApiError::bad_request(
            "the note is longer than 2000 characters",
        ));
    }
    Ok(n.trim().to_owned())
}

/// A name or `#rrggbb`: the client decides what the names mean.
fn color(c: Option<String>) -> ApiResult<Option<String>> {
    match c {
        Some(c)
            if c.is_empty()
                || c.len() > 32
                || !c
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"#-_".contains(&b)) =>
        {
            Err(ApiError::bad_request("the color is a name or #rrggbb"))
        }
        c => Ok(c),
    }
}

pub async fn places(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
) -> ApiResult<Json<Vec<Value>>> {
    let a = p.account()?;
    let (org, user) = (a.org.id.clone(), a.user.id.clone());
    let list = app.db(move |s| s.places(&org, &user)).await?;
    Ok(Json(list.iter().map(place_json).collect()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewPlace {
    name: String,
    #[serde(default)]
    note: String,
    position: [f64; 2],
    #[serde(default)]
    color: Option<String>,
}

pub async fn place_create(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
    Body(b): Body<NewPlace>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let place = Place {
        id: new_id(),
        created: now(),
        data: PlaceData {
            name: text(&b.name, "the name", 120)?,
            note: note(&b.note)?,
            position: position(b.position)?,
            color: color(b.color)?,
        },
    };
    let body = place_json(&place);
    let a = p.account()?;
    let (org, user) = (a.org.id.clone(), a.user.id.clone());
    let quota = app.config.limits.places_per_user;
    app.db(move |s| s.place_create(&org, &user, &place, quota))
        .await?;
    Ok((StatusCode::CREATED, Json(body)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditPlace {
    name: Option<String>,
    note: Option<String>,
    position: Option<[f64; 2]>,
    #[serde(default, deserialize_with = "nullable")]
    color: Option<Option<String>>,
}

pub async fn place_update(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
    Body(b): Body<EditPlace>,
) -> ApiResult<Json<Value>> {
    let new_name = b.name.map(|n| text(&n, "the name", 120)).transpose()?;
    let new_note = b.note.map(|n| note(&n)).transpose()?;
    let new_position = b.position.map(position).transpose()?;
    let new_color = b.color.map(color).transpose()?;
    let a = p.account()?;
    let (org, user) = (a.org.id.clone(), a.user.id.clone());
    let place = app
        .db(move |s| {
            s.place_update(&org, &user, &id, &|d| {
                if let Some(v) = &new_name {
                    d.name.clone_from(v);
                }
                if let Some(v) = &new_note {
                    d.note.clone_from(v);
                }
                if let Some(v) = new_position {
                    d.position = v;
                }
                if let Some(v) = &new_color {
                    d.color.clone_from(v);
                }
            })
        })
        .await?;
    Ok(Json(place_json(&place)))
}

pub async fn place_delete(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let a = p.account()?;
    let (org, user) = (a.org.id.clone(), a.user.id.clone());
    app.db(move |s| s.place_delete(&org, &user, &id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

fn layer_json(l: &LayerInfo) -> Value {
    json!({
        "id": l.id, "name": l.name, "features": l.features, "bytes": l.bytes,
        "created": time(l.created), "updated": time(l.updated), "access": l.access,
    })
}

pub async fn layers(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
) -> ApiResult<Json<Vec<Value>>> {
    let org = p.org()?.to_owned();
    let who = p.reader();
    let list = app.db(move |s| s.layers(&org, &who)).await?;
    Ok(Json(list.iter().map(layer_json).collect()))
}

pub async fn layer_get(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    let org = p.org()?.to_owned();
    let who = p.reader();
    let (_, body) = app.db(move |s| s.layer_get(&org, &who, &id)).await?;
    let mut r = body.into_response();
    r.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/geo+json"),
    );
    Ok(r)
}

/// Reads and checks the body off the async threads, a few at a time: a large
/// layer takes many times its size in memory while it is being parsed.
async fn read_layer(
    app: &App,
    headers: &HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> ApiResult<geojson::Layer> {
    let json = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .is_some_and(|t| {
            let t = t.trim();
            t.eq_ignore_ascii_case("application/geo+json")
                || t.eq_ignore_ascii_case("application/json")
        });
    if !json {
        return Err(ApiError::new(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported_media_type",
            "send Content-Type: application/geo+json",
        ));
    }
    let body = body.map_err(|e| match e.status() {
        StatusCode::PAYLOAD_TOO_LARGE => ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "too_large",
            "the layer is too large",
        ),
        _ => ApiError::bad_request("the body could not be read"),
    })?;
    let permit = app
        .layer_permits
        .clone()
        .acquire_owned()
        .await
        .map_err(ApiError::internal)?;
    let limits = app.config.limits.clone();
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        geojson::check(&body, &limits)
    })
    .await
    .map_err(ApiError::internal)?
    .map_err(|m| ApiError::new(StatusCode::BAD_REQUEST, "invalid_layer", m))
}

fn info(id: String, l: &geojson::Layer) -> LayerInfo {
    let t = now();
    LayerInfo {
        id,
        name: l.name.clone(),
        features: l.features as u64,
        bytes: l.body.len() as u64,
        created: t,
        updated: t,
        access: l.access.clone().unwrap_or_default(),
    }
}

/// Nobody may shut themselves out of a layer or hide it above their role.
pub fn check_access(who: &Reader, a: &LayerAccess) -> ApiResult<()> {
    if a.users.as_ref().is_some_and(|u| u.len() > 500) {
        return Err(ApiError::bad_request("at most 500 users of a layer"));
    }
    if a.role > Role::Admin {
        return Err(ApiError::bad_request("the role is viewer, editor or admin"));
    }
    if !a.allows(who) {
        return Err(ApiError::bad_request(
            "the access must include whoever sets it",
        ));
    }
    Ok(())
}

fn layer_details(l: &LayerInfo, access: Option<&LayerAccess>) -> Value {
    let mut v = json!({ "features": l.features, "bytes": l.bytes });
    if let Some(a) = access {
        v["access"] = access_details(a);
    }
    v
}

pub fn access_details(a: &LayerAccess) -> Value {
    json!({ "role": a.role, "users": a.users.as_ref().map(Vec::len) })
}

pub async fn layer_create(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let l = read_layer(&app, &headers, body).await?;
    let info = info(new_id(), &l);
    if let Some(a) = &l.access {
        check_access(&p.reader(), a)?;
    }
    let e = p
        .event("layer.create", ip)
        .target(&info.id)
        .details(layer_details(&info, l.access.as_ref()));
    let org = p.org()?.to_owned();
    let quota = app.config.limits.layers_per_org;
    let out = layer_json(&info);
    app.db(move |s| s.layer_create(&org, &info, &l.body, quota, e))
        .await?;
    Ok((StatusCode::CREATED, Json(out)))
}

pub async fn layer_replace(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> ApiResult<Json<Value>> {
    let l = read_layer(&app, &headers, body).await?;
    let info = info(id, &l);
    let who = p.reader();
    if let Some(a) = &l.access {
        check_access(&who, a)?;
    }
    let e = p
        .event("layer.update", ip)
        .target(&info.id)
        .details(layer_details(&info, l.access.as_ref()));
    let org = p.org()?.to_owned();
    let info = app
        .db(move |s| s.layer_replace(&org, &who, &info, &l.body, l.access.as_ref(), e))
        .await?;
    Ok(Json(layer_json(&info)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditLayer {
    access: LayerAccess,
}

pub async fn layer_update(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
    Body(b): Body<EditLayer>,
) -> ApiResult<Json<Value>> {
    let who = p.reader();
    check_access(&who, &b.access)?;
    let e = p
        .event("layer.access", ip)
        .target(&id)
        .details(access_details(&b.access));
    let org = p.org()?.to_owned();
    let info = app
        .db(move |s| s.layer_access(&org, &who, &id, &b.access, e))
        .await?;
    Ok(Json(layer_json(&info)))
}

pub async fn layer_delete(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let org = p.org()?.to_owned();
    let who = p.reader();
    let e = p.event("layer.delete", ip).target(&id);
    app.db(move |s| s.layer_delete(&org, &who, &id, e)).await?;
    Ok(StatusCode::NO_CONTENT)
}
