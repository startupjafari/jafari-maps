//! What an organization decides about Jafari Nano, and the door for programs
//! that ask it without the map.

use super::{text, time};
use crate::App;
use crate::auth::{Ip, Principal};
use crate::desk::reply::{Asker, reply};
use crate::desk::store::{Command, Said};
use crate::desk::words::Lang;
use crate::desk::{KEEP_DAYS, Rules, Skill, day};
use crate::error::{ApiError, ApiResult, Body, Path, Query};
use crate::nano::plain;
use crate::store::{Scope, StoreError, now};
use axum::extract::State;
use axum::http::StatusCode;
use axum::{Extension, Json};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

/// Commands of an organization, requests of one, and letters of a name.
const COMMANDS: usize = 100;
const REQUESTS: usize = 12;
const NAME: usize = 60;
const KINDS: [&str; 4] = ["show", "answer", "model", "unread"];

/// What the page has to know before it asks.
pub async fn about(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
) -> ApiResult<Json<Value>> {
    let rules = app.rules_for(&p).await?;
    let role = p.account().ok().map(|a| a.user.role);
    let closed = Skill::ALL.into_iter().filter(|s| !rules.allows(*s, role));
    Ok(Json(json!({
        "journal": rules.journal, "keep_days": KEEP_DAYS, "closed": closed.collect::<Vec<_>>(),
    })))
}

pub async fn rules(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
) -> ApiResult<Json<Value>> {
    let rules = app.rules_for(&p).await?;
    Ok(Json(json!({
        "journal": rules.journal, "keep_days": KEEP_DAYS, "skills": rules.skills,
        "telegram": rules.telegram,
    })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewRules {
    journal: bool,
    skills: std::collections::BTreeMap<Skill, crate::desk::Who>,
    #[serde(default)]
    telegram: Vec<String>,
}

pub async fn rules_set(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Body(b): Body<NewRules>,
) -> ApiResult<Json<Value>> {
    let org = p.org()?.to_owned();
    let new = Rules {
        journal: b.journal,
        skills: b.skills,
        telegram: b.telegram,
    };
    if new.telegram.len() > 20 || new.telegram.iter().any(|c| c.len() > 64) {
        return Err(ApiError::bad_request(
            "telegram is up to 20 ids of channels",
        ));
    }
    let e = p.event("nano.rules", ip).details(json!(new));
    let cleared = (!new.journal).then(|| p.event("nano.journal.clear", ip));
    let saved = new.clone();
    let shared = app.clone();
    app.db(move |s| {
        shared.write_rules(&org, &saved)?;
        s.audit(e)?;
        // Texts do not outlive the consent to keep them.
        if let Some(e) = cleared {
            s.desk_journal_clear(&org, e)?;
        }
        Ok(())
    })
    .await?;
    app.rules.clear();
    Ok(Json(json!({
        "journal": new.journal, "keep_days": KEEP_DAYS, "skills": new.skills,
        "telegram": new.telegram,
    })))
}

fn command_json(c: &Command) -> Value {
    json!({ "id": c.id, "name": c.said.name, "requests": c.said.requests, "author": c.author })
}

pub async fn commands(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
) -> ApiResult<Json<Vec<Value>>> {
    let org = p.org()?.to_owned();
    let all = app.db(move |s| s.commands(&org)).await?;
    Ok(Json(all.iter().map(command_json).collect()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewCommand {
    name: String,
    requests: Vec<String>,
}

fn said(b: NewCommand) -> ApiResult<Said> {
    if !(1..=REQUESTS).contains(&b.requests.len()) {
        return Err(ApiError::bad_request("a command has 1 to 12 requests"));
    }
    let one = |r: &String| {
        plain(r).ok_or_else(|| ApiError::bad_request("a request is 1 to 300 characters"))
    };
    Ok(Said {
        name: text(&b.name, "name", NAME)?,
        requests: b.requests.iter().map(one).collect::<ApiResult<_>>()?,
    })
}

fn taken(e: ApiError) -> ApiError {
    if e.status == StatusCode::FORBIDDEN {
        let m = "there is a command with this name";
        return ApiError::new(StatusCode::CONFLICT, "name_taken", m);
    }
    e
}

pub async fn command_create(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Body(b): Body<NewCommand>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let a = p.account()?;
    let (org, user, name) = (a.org.id.clone(), a.user.id.clone(), a.user.name.clone());
    let said = said(b)?;
    let id = crate::crypto::new_id();
    let command = Command {
        id: id.clone(),
        said: said.clone(),
        author: Some(name),
    };
    let e = p.event("nano.command.create", ip).target(&id);
    app.db(move |s| s.command_create(&org, &id, &user, &said, COMMANDS, e))
        .await
        .map_err(taken)?;
    Ok((StatusCode::CREATED, Json(command_json(&command))))
}

pub async fn command_replace(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
    Body(b): Body<NewCommand>,
) -> ApiResult<Json<Value>> {
    let org = p.org()?.to_owned();
    let said = said(b)?;
    let e = p.event("nano.command.update", ip).target(&id);
    let command = app
        .db(move |s| {
            s.command_replace(&org, &id, &said, e)?;
            let all = s.commands(&org)?;
            all.into_iter()
                .find(|c| c.id == id)
                .ok_or(StoreError::NotFound)
        })
        .await
        .map_err(taken)?;
    Ok(Json(command_json(&command)))
}

pub async fn command_delete(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let org = p.org()?.to_owned();
    let e = p.event("nano.command.delete", ip).target(&id);
    app.db(move |s| s.command_delete(&org, &id, e)).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewNote {
    kind: String,
    good: Option<bool>,
    text: Option<String>,
}

/// A rating, or a request that was not understood. The text is kept only when
/// the administrator has turned the journal on; who has asked never is.
pub async fn journal_add(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
    Body(b): Body<NewNote>,
) -> ApiResult<Json<Value>> {
    if !KINDS.contains(&b.kind.as_str()) || (b.kind != "unread") != b.good.is_some() {
        return Err(ApiError::bad_request(
            "the kind is show, answer or model with good, or unread without it",
        ));
    }
    let journal = app.rules_for(&p).await?.journal;
    let text = match b.text {
        Some(t) => Some(
            plain(&t).ok_or_else(|| ApiError::bad_request("the text is 1 to 300 characters"))?,
        ),
        None => None,
    };
    let text = text.filter(|_| journal);
    // Without the journal a request that was not understood leaves nothing.
    if b.good.is_none() && text.is_none() {
        return Ok(Json(json!({ "kept": false })));
    }
    let own = match &p {
        Principal::Anonymous => None,
        _ => Some(p.org()?.to_owned()),
    };
    let kept = text.is_some();
    let stored = app
        .db(move |s| {
            let Some(org) = own.map_or_else(|| s.first_org(), |o| Ok(Some(o)))? else {
                return Ok(false);
            };
            s.desk_journal_add(&org, day(now()), &b.kind, b.good, text.as_deref())?;
            Ok(true)
        })
        .await?;
    Ok(Json(json!({ "kept": kept && stored })))
}

#[derive(Deserialize)]
pub struct Page {
    before: Option<i64>,
    limit: Option<u32>,
}

pub async fn journal(
    State(app): State<Arc<App>>,
    Extension(p): Extension<Principal>,
    Query(q): Query<Page>,
) -> ApiResult<Json<Value>> {
    let org = p.org()?.to_owned();
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let (counts, notes) = app
        .db(move |s| {
            Ok((
                s.desk_journal_counts(&org)?,
                s.desk_journal(&org, q.before, limit)?,
            ))
        })
        .await?;
    let next = (notes.len() == limit as usize).then(|| notes.last().map(|n| n.seq));
    let notes = notes.iter().map(|n| {
        json!({"id": n.seq, "day": time(n.time).get(..10), "kind": n.kind, "good": n.good,
            "text": n.text})
    });
    Ok(Json(json!({
        "keep_days": KEEP_DAYS, "counts": counts, "notes": notes.collect::<Vec<_>>(),
        "next": next.flatten(),
    })))
}

pub async fn journal_clear(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
) -> ApiResult<StatusCode> {
    let org = p.org()?.to_owned();
    let e = p.event("nano.journal.clear", ip);
    app.db(move |s| s.desk_journal_clear(&org, e)).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Question {
    text: String,
    lang: Option<String>,
}

pub async fn ask(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Body(q): Body<Question>,
) -> ApiResult<Json<Value>> {
    let text =
        plain(&q.text).ok_or_else(|| ApiError::bad_request("the text is 1 to 300 characters"))?;
    let lang = match q.lang.as_deref() {
        Some(l) => {
            Lang::from_code(l).ok_or_else(|| ApiError::bad_request("lang is kk, ru or en"))?
        }
        None => Lang::of(&text),
    };
    // One answer is several requests to the map.
    let toll = app.toll(&p, ip.0);
    toll.open(&app)?;
    toll.pay(&app, 2.0);
    let closed = match &p {
        // What a key may do is written in its scopes.
        Principal::Key(k) if k.scopes.contains(&Scope::Routing) => vec![],
        Principal::Key(_) => vec![Skill::Routes],
        _ => {
            let role = p.account().ok().map(|a| a.user.role);
            let rules = app.rules_for(&p).await?;
            let closed = Skill::ALL.into_iter().filter(|s| !rules.allows(*s, role));
            closed.collect()
        }
    };
    let who = Asker {
        org: p.org()?.to_owned(),
        reader: p.reader(),
        closed,
    };
    let r = reply(&app, &who, &text, lang).await?;
    Ok(Json(r.json(&app, &text, lang)))
}
