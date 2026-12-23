//! Users, API keys and the audit log of an organization.

use super::{bad_login, login, text, time};
use crate::App;
use crate::auth::{Ip, Principal};
use crate::crypto::{new_id, new_token, token_hash};
use crate::error::{ApiError, ApiResult, Body, Path, Query};
use crate::net::normalize_origin;
use crate::store::{ApiKey, Origin, Role, Scope, User, UserPatch, now};
use axum::extract::State;
use axum::http::StatusCode;
use axum::{Extension, Json};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use zeroize::Zeroizing;

fn user_json(u: &User) -> Value {
    json!({
        "id": u.id, "login": u.login, "name": u.name, "role": u.role, "disabled": u.disabled,
        "created": time(u.created), "last_login": u.last_login.map(time),
        "totp": u.totp, "origin": u.origin,
    })
}

pub async fn users(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
) -> ApiResult<Json<Vec<Value>>> {
    let org = p.org()?.to_owned();
    let list = app.db(move |s| s.users(&org)).await?;
    Ok(Json(list.iter().map(user_json).collect()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewUser {
    login: String,
    name: String,
    role: Role,
    password: Zeroizing<String>,
}

pub async fn user_create(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Body(b): Body<NewUser>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    if !p.account()?.user.role.manages(b.role) {
        return Err(ApiError::forbidden());
    }
    let user = User {
        id: new_id(),
        login: login(&b.login).ok_or_else(bad_login)?,
        name: text(&b.name, "the name", 120)?,
        role: b.role,
        disabled: false,
        created: now(),
        last_login: None,
        totp: false,
        origin: Origin::Local,
    };
    let hash = app.hash_password(&user.login, b.password).await?;
    let e = p
        .event("user.create", ip)
        .target(&user.id)
        .details(json!({ "role": user.role }));
    let body = user_json(&user);
    let org = p.org()?.to_owned();
    app.db_auth(move |s| s.user_create(&org, &user, &hash, e))
        .await?;
    Ok((StatusCode::CREATED, Json(body)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditUser {
    name: Option<String>,
    role: Option<Role>,
    password: Option<Zeroizing<String>>,
    disabled: Option<bool>,
    /// Only `false`: takes away the second factor of somebody who lost it.
    totp: Option<bool>,
}

pub async fn user_update(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
    Body(b): Body<EditUser>,
) -> ApiResult<Json<Value>> {
    let actor = p.account()?.user.role;
    let org = p.org()?.to_owned();
    let mut changed = Vec::new();
    let mut patch = UserPatch {
        role: b.role,
        disabled: b.disabled,
        reset_totp: b.totp == Some(false),
        ..UserPatch::default()
    };
    if b.totp == Some(true) {
        return Err(ApiError::bad_request(
            "only the user can turn the second factor on",
        ));
    }
    // On one's own account these would let a stolen session do without the
    // password and the code that `/auth/…` asks for.
    if p.account()?.user.id == id {
        if b.password.is_some() {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "use_password_change",
                "change your own password with /auth/password",
            ));
        }
        if patch.reset_totp {
            return Err(ApiError::forbidden());
        }
    }
    if let Some(n) = &b.name {
        patch.name = Some(text(n, "the name", 120)?);
        changed.push("name");
    }
    if let Some(password) = b.password {
        // The policy compares with the login, which only the store knows.
        let (o, i) = (org.clone(), id.clone());
        let user = app
            .db(move |s| s.users(&o))
            .await?
            .into_iter()
            .find(|u| u.id == i)
            .ok_or_else(ApiError::not_found)?;
        if !actor.manages(user.role) {
            return Err(ApiError::forbidden());
        }
        if user.origin == Origin::Ldap {
            return Err(crate::store::StoreError::Directory.into());
        }
        patch.password = Some(app.hash_password(&user.login, password).await?);
        changed.push("password");
    }
    changed.extend(b.role.map(|_| "role"));
    changed.extend(b.disabled.map(|_| "disabled"));
    changed.extend(patch.reset_totp.then_some("totp"));
    let e = p.event("user.update", ip).target(&id).details(json!({
        "fields": changed, "role": b.role, "disabled": b.disabled,
    }));
    let user = app
        .db_auth(move |s| s.user_update(&org, &id, &patch, actor, e))
        .await?;
    Ok(Json(user_json(&user)))
}

pub async fn user_delete(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let actor = p.account()?.user.role;
    let org = p.org()?.to_owned();
    let e = p.event("user.delete", ip).target(&id);
    app.db_auth(move |s| s.user_delete(&org, &id, actor, e))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

fn key_json(k: &ApiKey) -> Value {
    json!({
        "id": k.id, "name": k.name, "prefix": k.prefix, "scopes": k.scopes,
        "rate_per_min": k.rate_per_min, "allowed_origins": k.allowed_origins,
        "expires_at": k.expires_at.map(time), "created": time(k.created),
    })
}

pub async fn keys(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
) -> ApiResult<Json<Vec<Value>>> {
    let org = p.org()?.to_owned();
    let list = app.db(move |s| s.keys(&org)).await?;
    Ok(Json(list.iter().map(key_json).collect()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewKey {
    name: String,
    scopes: Vec<Scope>,
    #[serde(default)]
    rate_per_min: Option<u32>,
    #[serde(default)]
    allowed_origins: Vec<String>,
    #[serde(default)]
    expires_at: Option<chrono::DateTime<chrono::Utc>>,
}

pub async fn key_create(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Body(mut b): Body<NewKey>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let mut scopes = Vec::new();
    for s in b.scopes.drain(..) {
        if !scopes.contains(&s) {
            scopes.push(s);
        }
    }
    if scopes.is_empty() {
        return Err(ApiError::bad_request("the key needs a scope"));
    }
    if b.allowed_origins.len() > 50 {
        return Err(ApiError::bad_request("at most 50 origins"));
    }
    let allowed_origins = b
        .allowed_origins
        .iter()
        .map(|o| match o.as_str() {
            "*" => Some("*".to_owned()),
            o => normalize_origin(o),
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| ApiError::bad_request("an origin is like https://example.kz, or *"))?;
    let rate_per_min = b.rate_per_min.unwrap_or(600);
    if !(1..=100_000).contains(&rate_per_min) {
        return Err(ApiError::bad_request("rate_per_min must be 1 to 100000"));
    }
    let created = now();
    let expires_at = b.expires_at.map(|t| t.timestamp());
    if expires_at.is_some_and(|t| t <= created) {
        return Err(ApiError::bad_request("expires_at is in the past"));
    }
    let secret = format!("jmk_{}", new_token());
    let key = ApiKey {
        id: new_id(),
        org: p.org()?.to_owned(),
        name: text(&b.name, "the name", 120)?,
        prefix: secret[..10].to_owned(),
        scopes,
        rate_per_min,
        allowed_origins,
        expires_at,
        created,
    };
    let mut body = key_json(&key);
    body["key"] = json!(secret);
    let e = p.event("key.create", ip).target(&key.id).details(json!({
        "scopes": key.scopes, "expires_at": key.expires_at.map(time),
    }));
    let hash = token_hash(&secret);
    app.db_auth(move |s| s.key_create(&key, &hash, e)).await?;
    Ok((StatusCode::CREATED, Json(body)))
}

pub async fn key_delete(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let org = p.org()?.to_owned();
    let e = p.event("key.delete", ip).target(&id);
    app.db_auth(move |s| s.key_delete(&org, &id, e)).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct AuditPage {
    before: Option<i64>,
    limit: Option<u32>,
}

pub async fn audit(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
    Query(q): Query<AuditPage>,
) -> ApiResult<Json<Vec<Value>>> {
    let org = p.org()?.to_owned();
    let limit = q.limit.unwrap_or(100).clamp(1, 500);
    let list = app.db(move |s| s.audit_list(&org, q.before, limit)).await?;
    let out = list.into_iter().map(|r| {
        json!({
            "id": r.seq, "time": time(r.time), "action": r.action,
            "actor": { "type": r.actor, "id": r.actor_id, "name": r.actor_name },
            "target": r.target, "ip": r.ip, "details": r.details,
        })
    });
    Ok(Json(out.collect()))
}
