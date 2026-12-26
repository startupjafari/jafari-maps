//! Channels to the outside: only administrators see and change them, and a
//! key that was given is never shown again.

use super::{sources, text, time};
use crate::App;
use crate::auth::{Ip, Principal};
use crate::crypto::new_id;
use crate::error::{ApiError, ApiResult, Body, Path};
use crate::outbox::store::{
    Channel, ChannelData, EmailTo, Health, Security, Target, TelegramTo, WebhookTo,
};
use crate::outbox::{mail, post, probe};
use crate::store::{StoreError, now};
use axum::extract::State;
use axum::http::StatusCode;
use axum::{Extension, Json};
use dataengine::definition::Level;
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

/// Channels of one organization, and receivers of one channel.
const CHANNELS: u32 = 20;
const RECEIVERS: usize = 20;

fn bad(message: &str) -> ApiError {
    ApiError::bad_request(message)
}

/// Where the messages go. A key that is left out stays as it is.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum NewTarget {
    Telegram {
        token: Option<Zeroizing<String>>,
        chats: Vec<i64>,
        api: Option<String>,
        #[serde(default)]
        internal: bool,
    },
    Email {
        host: String,
        port: u16,
        security: Security,
        login: Option<String>,
        password: Option<Zeroizing<String>>,
        from: String,
        #[serde(default)]
        to: Vec<String>,
        #[serde(default)]
        people: Vec<String>,
        #[serde(default)]
        internal: bool,
    },
    Webhook {
        url: Option<String>,
        secret: Option<Zeroizing<String>>,
        #[serde(default)]
        internal: bool,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewChannel {
    name: String,
    lang: Option<String>,
    offset_minutes: Option<i32>,
    alerts: Option<bool>,
    severity: Option<Level>,
    watches: Option<Vec<String>>,
    drills: Option<bool>,
    to: NewTarget,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditChannel {
    name: Option<String>,
    enabled: Option<bool>,
    lang: Option<String>,
    offset_minutes: Option<i32>,
    alerts: Option<bool>,
    severity: Option<Level>,
    watches: Option<Vec<String>>,
    drills: Option<bool>,
    to: Option<NewTarget>,
}

/// Scheme and host: the rest of an address may be a key.
fn origin(url: &str) -> &str {
    let from = url.find("://").map_or(0, |i| i + 3);
    let end = url[from..].find(['/', '?', '#']);
    &url[..end.map_or(url.len(), |e| from + e)]
}

fn http(url: &str, internal: bool) -> ApiResult<()> {
    let u: Option<axum::http::Uri> = url.parse().ok();
    let ok = u.is_some_and(|u| {
        u.host().is_some_and(|h| !h.is_empty())
            && u.authority().is_some_and(|a| !a.as_str().contains('@'))
            && match u.scheme_str() {
                Some("https") => true,
                Some("http") => internal,
                _ => false,
            }
    });
    (ok && url.len() <= 2000)
        .then_some(())
        .ok_or_else(|| bad("the address is https://…, inside also http://…"))
}

/// Printable and without spaces: goes into an address or a header.
fn secret(s: &Zeroizing<String>, most: usize) -> ApiResult<()> {
    ((1..=most).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_graphic()))
        .then_some(())
        .ok_or_else(|| bad("the key has characters that cannot be in a key"))
}

fn telegram(new: TelegramTo, given: bool) -> ApiResult<TelegramTo> {
    let mut t = new;
    if !given {
        return Err(bad("the token is missing"));
    }
    secret(&t.token, 100)?;
    if t.token.bytes().any(|b| b"/?#%".contains(&b)) {
        return Err(bad("the token is like 123456:ABC-DEF"));
    }
    match &t.api {
        Some(a) => http(a, t.internal)?,
        None if t.internal => return Err(bad("an internal server needs its address")),
        None => {}
    }
    t.chats.sort_unstable();
    t.chats.dedup();
    if t.chats.is_empty() || t.chats.len() > RECEIVERS {
        return Err(bad("chats is 1 to 20 numbers"));
    }
    Ok(t)
}

fn email(mut e: EmailTo) -> ApiResult<EmailTo> {
    if e.login.is_some() != e.password.is_some() {
        return Err(bad("a login goes with a password"));
    }
    let wrong = |s: &str| s.is_empty() || s.len() > 500 || s.chars().any(char::is_control);
    if e.login.as_deref().is_some_and(wrong) || e.password.as_ref().is_some_and(|p| wrong(p)) {
        return Err(bad("the login or the password cannot be right"));
    }
    if e.security == Security::None && (!e.internal || e.login.is_some()) {
        return Err(bad(
            "without encryption only inside, and never with a password",
        ));
    }
    if e.host.is_empty() || e.host.len() > 253 || e.port == 0 {
        return Err(bad("the mail server is missing"));
    }
    e.to.sort();
    e.to.dedup();
    if !post::address_ok(&e.from) || !e.to.iter().all(|a| post::address_ok(a)) {
        return Err(bad("a mail address is like name@example.com"));
    }
    e.people
        .iter_mut()
        .for_each(|d| *d = d.to_ascii_lowercase());
    e.people.sort();
    e.people.dedup();
    if !e.people.iter().all(|d| post::address_ok(&format!("a@{d}"))) {
        return Err(bad("people is a list of domains like example.com"));
    }
    if e.to.len() > RECEIVERS || e.people.len() > RECEIVERS {
        return Err(bad("up to 20 addresses and 20 domains"));
    }
    if e.to.is_empty() && e.people.is_empty() {
        return Err(bad("nobody would get the letters"));
    }
    Ok(e)
}

/// A key is kept only for the server it was given for: another one must not
/// be shown it.
fn target(new: NewTarget, old: Option<&Target>) -> ApiResult<Target> {
    Ok(match new {
        NewTarget::Telegram {
            token,
            chats,
            api,
            internal,
        } => {
            let kept = match old {
                Some(Target::Telegram(t)) if t.api == api && t.internal == internal => {
                    Some(t.token.clone())
                }
                _ => None,
            };
            let token = token.or(kept);
            let given = token.is_some();
            let t = TelegramTo {
                token: token.unwrap_or_default(),
                chats,
                api,
                internal,
            };
            Target::Telegram(telegram(t, given)?)
        }
        NewTarget::Email {
            host,
            port,
            security,
            login,
            password,
            from,
            to,
            people,
            internal,
        } => {
            let kept = match old {
                Some(Target::Email(e))
                    if e.host == host
                        && e.port == port
                        && e.security == security
                        && e.login == login =>
                {
                    e.password.clone()
                }
                _ => None,
            };
            Target::Email(email(EmailTo {
                host,
                port,
                security,
                login,
                password: password.or(kept),
                from,
                to,
                people,
                internal,
            })?)
        }
        NewTarget::Webhook {
            url,
            secret: key,
            internal,
        } => {
            let kept = match old {
                Some(Target::Webhook(w)) => Some(w),
                _ => None,
            };
            let url = url
                .or_else(|| kept.map(|w| w.url.clone()))
                .ok_or_else(|| bad("the address is missing"))?;
            http(&url, internal)?;
            let same = kept.filter(|w| origin(&w.url) == origin(&url));
            let key = key.or_else(|| same.and_then(|w| w.secret.clone()));
            key.iter().try_for_each(|k| secret(k, 200))?;
            Target::Webhook(WebhookTo {
                url,
                secret: key,
                internal,
            })
        }
    })
}

fn shown(t: &Target) -> Value {
    match t {
        Target::Telegram(t) => json!({
            "kind": "telegram", "chats": t.chats, "api": t.api, "internal": t.internal,
        }),
        Target::Email(e) => json!({
            "kind": "email", "host": e.host, "port": e.port, "security": e.security,
            "login": e.login, "from": e.from, "to": e.to, "people": e.people,
            "internal": e.internal,
        }),
        Target::Webhook(w) => json!({
            "kind": "webhook", "server": origin(&w.url), "signed": w.secret.is_some(),
            "internal": w.internal,
        }),
    }
}

fn channel_json(c: &Channel, h: &Health) -> Value {
    let d = &c.data;
    json!({
        "id": c.id, "name": d.name, "enabled": c.enabled, "lang": d.lang,
        "offset_minutes": d.offset_minutes, "alerts": d.alerts, "severity": d.severity,
        "watches": d.watches, "drills": d.drills, "to": shown(&d.to),
        "created": time(c.created), "waiting": h.waiting, "sent": h.sent.map(time),
        "failed": h.failed.as_ref().map(|(t, e)| json!({ "at": time(*t), "error": e })),
    })
}

fn check(app: &App, org: &str, d: &ChannelData) -> ApiResult<()> {
    if !["kk", "ru", "en"].contains(&&d.lang[..]) {
        return Err(bad("lang is kk, ru or en"));
    }
    if !(-12 * 60..=14 * 60).contains(&d.offset_minutes) {
        return Err(bad("the offset is -720 to 840 minutes"));
    }
    let known = app.store.watches(org)?;
    if d.watches.iter().any(|w| !known.iter().any(|k| k.id == *w)) {
        return Err(bad("one of the rules is unknown"));
    }
    Ok(())
}

/// Neither addresses nor names: the log is read by others.
fn details(c: &Channel) -> Value {
    let v = shown(&c.data.to);
    json!({ "kind": v["kind"], "enabled": c.enabled, "alerts": c.data.alerts })
}

pub async fn list(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
) -> ApiResult<Json<Vec<Value>>> {
    sources::blocking(&app, move |app| {
        let org = p.org()?;
        let all = app.store.channels(org)?;
        let one = |c: &Channel| -> ApiResult<Value> {
            Ok(channel_json(c, &app.store.channel_health(org, &c.id)?))
        };
        Ok(Json(all.iter().map(one).collect::<ApiResult<_>>()?))
    })
    .await
}

/// A new channel is always off: first it is tried.
pub async fn create(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Body(b): Body<NewChannel>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let t = now();
    let c = Channel {
        id: new_id(),
        enabled: false,
        created: t,
        updated: t,
        data: ChannelData {
            name: text(&b.name, "the name", 120)?,
            lang: b.lang.unwrap_or_else(|| "ru".into()),
            offset_minutes: b.offset_minutes.unwrap_or(300),
            alerts: b.alerts.unwrap_or(true),
            severity: b.severity.unwrap_or(Level::Warning),
            watches: b.watches.unwrap_or_default(),
            drills: b.drills.unwrap_or(false),
            to: target(b.to, None)?,
        },
    };
    let e = p.event("channel.create", ip).target(&c.id);
    let e = e.details(details(&c));
    sources::blocking(&app, move |app| {
        let org = p.org()?;
        check(app, org, &c.data)?;
        app.store.channel_create(org, &c, CHANNELS, e)?;
        let out = channel_json(&c, &Health::default());
        Ok((StatusCode::CREATED, Json(out)))
    })
    .await
}

fn find(app: &App, org: &str, id: &str) -> ApiResult<Channel> {
    let all = app.store.channels(org)?;
    let c = all.into_iter().find(|c| c.id == id);
    Ok(c.ok_or(StoreError::NotFound)?)
}

pub async fn update(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
    Body(b): Body<EditChannel>,
) -> ApiResult<Json<Value>> {
    sources::blocking(&app, move |app| {
        let org = p.org()?;
        let mut c = find(app, org, &id)?;
        let d = &mut c.data;
        if let Some(n) = b.name {
            d.name = text(&n, "the name", 120)?;
        }
        if let Some(t) = b.to {
            d.to = target(t, Some(&d.to))?;
        }
        if let Some(l) = b.lang {
            d.lang = l;
        }
        d.offset_minutes = b.offset_minutes.unwrap_or(d.offset_minutes);
        d.alerts = b.alerts.unwrap_or(d.alerts);
        d.severity = b.severity.unwrap_or(d.severity);
        if let Some(w) = b.watches {
            d.watches = w;
        } else if !d.watches.is_empty() {
            // Rules that are gone must not keep it from being changed.
            let known = app.store.watches(org)?;
            d.watches.retain(|w| known.iter().any(|k| k.id == *w));
            // An empty list would mean all of them.
            d.alerts &= !d.watches.is_empty();
        }
        d.drills = b.drills.unwrap_or(d.drills);
        c.enabled = b.enabled.unwrap_or(c.enabled);
        c.updated = now();
        check(app, org, &c.data)?;
        let e = p.event("channel.update", ip).target(&c.id);
        app.store.channel_update(org, &c, e.details(details(&c)))?;
        app.outbox.wake.notify_one();
        let health = app.store.channel_health(org, &c.id)?;
        Ok(Json(channel_json(&c, &health)))
    })
    .await
}

pub async fn delete(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let org = p.org()?.to_owned();
    let e = p.event("channel.delete", ip).target(&id);
    app.db(move |s| s.channel_delete(&org, &id, e)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Sends a test message now, also by a channel that is off, and tells what
/// came of it.
pub async fn test(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    sources::blocking(&app, move |app| {
        let c = find(app, p.org()?, &id)?;
        app.store.audit(p.event("channel.test", ip).target(&c.id))?;
        // The page waits for the answer, but not for ever.
        let end = Instant::now() + Duration::from_secs(8);
        let mut results = Vec::new();
        for m in c.data.to.fan(&probe(&c)) {
            let error = match Instant::now() < end {
                true => app.outbox.send(&c, &new_id(), &m).err().map(|e| e.code()),
                false => Some("not_tried".into()),
            };
            results.push(json!({ "to": m.to, "error": error }));
        }
        Ok(Json(json!({ "results": results })))
    })
    .await
}

// ----------------------------------------------------------- personal mail --

fn mail_json(ready: bool, address: Option<&str>) -> Value {
    json!({ "ready": ready, "address": address })
}

pub async fn address(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
) -> ApiResult<Json<Value>> {
    sources::blocking(&app, move |app| {
        let a = p.account()?;
        let address = app.store.mail_address(&a.org.id, &a.user.id)?;
        let ready = mail::ready(app, &a.org.id)?;
        Ok(Json(mail_json(ready, address.as_deref())))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewAddress {
    address: Option<String>,
}

/// `null` forgets it.
pub async fn address_set(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Body(b): Body<NewAddress>,
) -> ApiResult<Json<Value>> {
    let address = b.address.map(|a| a.trim().to_owned());
    if address.as_deref().is_some_and(|a| !post::address_ok(a)) {
        return Err(bad("a mail address is like name@example.com"));
    }
    sources::blocking(&app, move |app| {
        let a = p.account()?;
        let (org, user) = (&a.org.id, &a.user.id);
        if let Some(to) = &address
            && !mail::may(app, org, to)?
        {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "mail_not_allowed",
                "personal mail is off, or not for addresses of this domain",
            ));
        }
        let e = p.event("mail.address", ip);
        app.store
            .mail_address_set(org, user, address.as_deref(), e)?;
        Ok(Json(mail_json(mail::ready(app, org)?, address.as_deref())))
    })
    .await
}
