//! The update centre: what a package would change, what the repository of
//! `jmaps-hub` offers, what was installed, and whose packages are accepted.

use super::data_center::{Refusal, package_file};
use super::sources::blocking;
use super::time;
use crate::App;
use crate::auth::{Ip, Principal};
use crate::error::{ApiError, ApiResult, Body, Path};
use crate::jobs::{RESERVE, disk};
use crate::shown::effective;
use crate::store::{LayerAccess, now};
use axum::extract::State;
use axum::http::StatusCode;
use axum::{Extension, Json};
use datahub::repo::{Entry, Repo, RepoError};
use mappackage::{Control, LayerRecord, PackageKind, PublicKey, TrustStore};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

/// What the repository said last.
#[derive(Clone)]
pub(super) struct Checked {
    at: Instant,
    pub(super) time: i64,
    pub(super) answer: Result<Arc<Vec<Entry>>, String>,
}

#[derive(Default)]
pub struct Cache {
    /// With the number of changes of trust: an answer that was asked for
    /// before a change is not kept after it.
    last: Mutex<(u64, Option<Checked>)>,
    /// One request at a time; the others get the last answer.
    asking: Mutex<()>,
}

/// Open pages ask every few seconds.
const KEEP: Duration = Duration::from_secs(60);
const KEEP_ERROR: Duration = Duration::from_secs(15);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Cache {
    fn fresh(&self) -> Option<Checked> {
        let c = lock(&self.last).1.clone()?;
        let keep = if c.answer.is_ok() { KEEP } else { KEEP_ERROR };
        (c.at.elapsed() < keep).then_some(c)
    }

    fn forget(&self) {
        let mut last = lock(&self.last);
        *last = (last.0 + 1, None);
    }
}

impl App {
    fn repository(&self) -> Option<(&str, Repo)> {
        let url = self.config.updates_url.as_deref()?;
        Some((url, Repo::new(url, self.config.net_policy())))
    }

    /// The repository with the token kept for it; blocking.
    fn with_token(&self, url: &str, repo: Repo) -> Result<Repo, RepoError> {
        let token = self.store.updates_token(url).map_err(|e| {
            tracing::error!(error = %e, "the token of the repository cannot be read: set it again");
            RepoError::TokenRefused
        })?;
        Ok(repo.with_token(token))
    }

    /// The signed list, never older than one seen before; blocking.
    fn offered(&self, url: &str, repo: &Repo) -> Result<Vec<Entry>, RepoError> {
        let broken = |e: crate::store::StoreError| {
            tracing::error!(error = %e, "the database does not answer");
            RepoError::Catalog("the database does not answer".into())
        };
        let trust = TrustStore::open(&self.config.trust_dir())?;
        let fact = format!("updates.issued {url}");
        let seen = self.store.fact(&fact).map_err(broken)?;
        let c = repo.catalog(&trust, seen.as_deref())?.catalog;
        if seen.as_ref() != Some(&c.issued) {
            self.store.fact_set(&fact, &c.issued).map_err(broken)?;
        }
        Ok(c.packages)
    }

    /// `None`: there is no repository.
    pub(super) fn checked(&self) -> Option<Checked> {
        let (url, repo) = self.repository()?;
        let cache = &self.updates;
        if let Some(c) = cache.fresh() {
            return Some(c);
        }
        let _one = match cache.asking.try_lock() {
            Ok(g) => g,
            Err(_) => {
                // Not within a `match`: `last` must be free while waiting.
                let known = lock(&cache.last).1.clone();
                if known.is_some() {
                    return known;
                }
                lock(&cache.asking)
            }
        };
        if let Some(c) = cache.fresh() {
            return Some(c);
        }
        let trust = lock(&cache.last).0;
        let answer = self
            .with_token(url, repo)
            .and_then(|repo| self.offered(url, &repo))
            .map(Arc::new);
        let answer = answer.map_err(|e| {
            tracing::warn!(error = %e, "the repository of updates cannot be used");
            e.code().into_owned()
        });
        let c = Checked {
            at: Instant::now(),
            time: now(),
            answer,
        };
        let mut last = lock(&cache.last);
        if last.0 == trust {
            last.1 = Some(c.clone());
        }
        Some(c)
    }

    /// For a job. The list is read anew: a job may have waited for days.
    pub fn download(&self, package: &str, c: &dyn Control) -> Result<(), RepoError> {
        let missing = || RepoError::Catalog(format!("{package} is not offered"));
        let (url, repo) = self.repository().ok_or_else(missing)?;
        let repo = self.with_token(url, repo)?;
        let list = self.offered(url, &repo)?;
        let e = list.iter().find(|e| e.file == package);
        repo.download(e.ok_or_else(missing)?, &self.jobs.packages(), c)?;
        Ok(())
    }

    pub(super) fn entry_state(
        &self,
        e: &Entry,
        sources: &[Arc<dataengine::SourceState>],
    ) -> &'static str {
        let on_disk = |v: &str| {
            let region = self.config.data_dir.join("datasets").join(&e.id);
            region.join(v).join("manifest.json").is_file()
        };
        let current = |l: &LayerRecord| {
            let s = sources.iter().find(|s| s.definition.id == l.source)?;
            s.current.as_ref()
        };
        let newest = |l: &LayerRecord| current(l).is_some_and(|v| v.fetched >= l.fetched);
        // Not only the installed version: after a rollback of one source its
        // package can be installed again. By numbers, so it is a hint; the
        // content is compared when the package is here.
        let kept = |l: &LayerRecord| {
            let of = |e: &Arc<dataengine::Engine>| e.versions(&l.source).unwrap_or_default();
            let all = self.engine().map(of).unwrap_or_default();
            all.iter()
                .any(|v| Some(v.version) == l.base || v.version == l.version)
        };
        let fits = |l: &LayerRecord| {
            l.base.is_none() || current(l).map(|v| v.version) == l.base || kept(l)
        };
        let (installed, ready) = match e.kind {
            PackageKind::Map => (on_disk(&e.version), e.base.as_deref().is_none_or(on_disk)),
            PackageKind::Layers => (e.layers.iter().all(newest), e.layers.iter().all(fits)),
        };
        let file = self.jobs.packages().join(&e.file);
        if installed {
            "installed"
        } else if !ready {
            "needs_base"
        } else if file.metadata().is_ok_and(|m| m.len() == e.bytes) {
            "downloaded"
        } else {
            "new"
        }
    }
}

pub async fn updates(State(app): State<Arc<App>>) -> ApiResult<Json<Value>> {
    blocking(&app, |app| {
        let Some(c) = app.checked() else {
            return Ok(Json(json!({ "configured": false })));
        };
        let state = app.layer_state()?;
        let url = app.config.updates_url.as_deref().unwrap_or_default();
        // One that cannot be read is there too: it can be replaced or removed.
        let token = !matches!(app.store.updates_token(url), Ok(None));
        let (list, error) = match &c.answer {
            Ok(l) => (l.as_slice(), None),
            Err(code) => (&[][..], Some(code)),
        };
        let mut packages = Vec::new();
        for e in list {
            let mut v = package(e);
            v["state"] = app.entry_state(e, &state.sources).into();
            packages.push(v);
        }
        Ok(Json(json!({
            "configured": true, "url": url, "checked": time(c.time),
            "error": error, "packages": packages, "token": token,
        })))
    })
    .await
}

/// The description of a package; its parts carry their times in seconds.
pub(super) fn package(info: &impl serde::Serialize) -> Value {
    let mut v = json!(info);
    for part in ["layers", "sources"] {
        if let Some(list) = v[part].as_array_mut() {
            list.iter_mut().for_each(super::sources::times);
        }
    }
    v
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Token {
    token: Zeroizing<String>,
}

pub async fn token_set(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Body(b): Body<Token>,
) -> ApiResult<StatusCode> {
    // It goes into a header.
    if !token_ok(&b.token) {
        return Err(ApiError::bad_request(
            "a token is 1 to 2048 printable latin characters without spaces",
        ));
    }
    change_token(app, p.event("updates.token", ip), Some(b.token)).await
}

pub async fn token_delete(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
) -> ApiResult<StatusCode> {
    change_token(app, p.event("updates.token.delete", ip), None).await
}

pub fn token_ok(t: &str) -> bool {
    (1..=2048).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_graphic())
}

async fn change_token(
    app: Arc<App>,
    e: crate::store::AuditEvent,
    token: Option<Zeroizing<String>>,
) -> ApiResult<StatusCode> {
    blocking(&app, move |app| {
        let url = app.config.updates_url.as_deref();
        let url = url.ok_or_else(ApiError::not_found)?;
        let token = token.as_ref().map(|t| t.as_str());
        app.store.updates_token_set(url, token, e.target(url))?;
        app.updates.forget();
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}

pub async fn history(State(app): State<Arc<App>>) -> ApiResult<Json<Vec<Value>>> {
    let list = app.db(|s| s.changes(200)).await?;
    let line = |c: &crate::store::Change| {
        json!({
            "id": c.id, "time": time(c.time), "actor": c.actor, "kind": c.kind,
            "action": c.action, "target": c.target, "version": c.version,
            "previous": c.previous, "package": c.package, "older": c.older,
            "ok": c.error.is_none(), "error": c.error,
        })
    };
    Ok(Json(list.iter().map(line).collect()))
}

fn unusable(e: mappackage::Error) -> ApiError {
    if let mappackage::Error::Io { .. } = e {
        return ApiError::internal(e);
    }
    tracing::warn!(error = %e, "a package cannot be previewed");
    ApiError::new(StatusCode::CONFLICT, e.code(), "the package is not usable")
}

/// Changes nothing in what is installed.
pub async fn preview(
    State(app): State<Arc<App>>,
    Path(file): Path<String>,
) -> ApiResult<Json<Value>> {
    package_file(&file).map_err(|_| ApiError::not_found())?;
    blocking(&app, move |app| {
        let path = app.jobs.packages().join(&file);
        if !path.is_file() {
            return Err(ApiError::not_found());
        }
        let trust = app.trusted();
        let info = mappackage::inspect(&path, &trust).map_err(unusable)?;
        let untrusted = info.trusted_by.is_none().then_some("untrusted");
        let mut out = match info.kind {
            PackageKind::Map => {
                let p = mappackage::preview(&path, &app.config.data_dir, &trust);
                let p = p.map_err(unusable)?;
                let need = if p.already { 0 } else { p.need + RESERVE };
                let error = untrusted
                    .or((!p.base_ready).then_some("needs_base"))
                    .or((need > p.free).then_some("no_space"));
                json!({
                    "error": error, "older": p.older, "already": p.already,
                    "disk": { "need": need, "free": p.free }, "layers": [], "files": p.files,
                    "map": {
                        "installed": p.installed.map(|i| i.version),
                        "incoming": info.version, "older": p.older,
                    },
                })
            }
            PackageKind::Layers => {
                let free = disk(&app.config.data_dir).map_err(Refusal::from)?.1;
                // The files, and the same again in the database.
                let need = info.unpacked.saturating_mul(2).saturating_add(RESERVE);
                let early = untrusted.or((need > free).then_some("no_space"));
                let layers = match early {
                    Some(_) => info
                        .layers
                        .iter()
                        .map(|l| app.layer_line(l, l.changes))
                        .collect::<ApiResult<Vec<_>>>()?,
                    None => app.compared(&path, &trust)?,
                };
                let error = early.or_else(|| layers.iter().find_map(|l| l["error"].as_str()));
                json!({
                    "error": error, "older": layers.iter().any(|l| l["older"] == true),
                    "disk": { "need": need, "free": free }, "layers": layers, "map": null,
                })
            }
        };
        out["installable"] = out["error"].is_null().into();
        out["info"] = package(&info);
        Ok(Json(out))
    })
    .await
}

impl App {
    fn layer_line(&self, l: &LayerRecord, c: Option<mappackage::Changes>) -> ApiResult<Value> {
        let known = match self.engine()?.source(&l.source) {
            Ok(s) => Some(s),
            Err(dataengine::Error::NotFound) => None,
            Err(e) => return Err(e.into()),
        };
        // An installation does not change it.
        let access = match &known {
            Some(s) => effective(s, &self.store.source_access()?),
            None => Some(LayerAccess::default()),
        };
        let new = known.is_none();
        let current = known.and_then(|s| s.current);
        let c = c.unwrap_or_default();
        Ok(json!({
            "source": l.source, "names": l.names, "incoming": l.version, "base": l.base,
            "installed": current.as_ref().map(|v| v.version), "objects": l.objects,
            "older": current.is_some_and(|v| l.fetched < v.fetched),
            "added": c.added, "changed": c.changed, "removed": c.removed, "error": null,
            "access": access, "new": new,
        }))
    }

    /// What the layers would really change here. They have to be unpacked for
    /// it: into a place of their own, so that a paused installation of the
    /// same package stays whole.
    fn compared(&self, path: &std::path::Path, trust: &TrustStore) -> ApiResult<Vec<Value>> {
        let staging = self.config.data_dir.join("staging").join("preview");
        let u = mappackage::unpack_layers(path, &staging, trust, &()).map_err(unusable)?;
        let list = u.info.layers.iter().zip(&u.files).map(|(l, file)| {
            // One by one, so that each has its own error.
            let r = self
                .engine()?
                .preview_layers(std::slice::from_ref(file))
                .map_err(ApiError::from);
            let changes =
                r.as_ref()
                    .ok()
                    .and_then(|p| p.first())
                    .map(|(_, c)| mappackage::Changes {
                        added: c.added,
                        changed: c.changed,
                        removed: c.removed,
                    });
            let mut v = self.layer_line(l, changes)?;
            if let Err(e) = r {
                v["error"] = e.code.into();
            }
            Ok(v)
        });
        let list = list.collect();
        if let Err(e) = u.remove() {
            tracing::warn!(error = %e, "unpacked layers are still on the disk");
        }
        list
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewKey {
    /// The line of a `.pub` file, or only its key.
    key: String,
    name: Option<String>,
    password: Option<Zeroizing<String>>,
    /// Only reads the key, so that its fingerprint can be compared.
    #[serde(default)]
    dry_run: bool,
}

fn key_error(e: mappackage::Error) -> ApiError {
    match e {
        mappackage::Error::Key(m) => ApiError::new(StatusCode::BAD_REQUEST, "bad_key", m),
        e => ApiError::internal(e),
    }
}

/// The password again: a stolen session must not be enough to decide whose
/// data is installed here.
pub async fn trust_add(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Body(b): Body<NewKey>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let line = b.key.trim();
    let name = b.name.as_deref().map(str::trim).filter(|n| !n.is_empty());
    let (own, key) = if line.contains([' ', '\t']) {
        PublicKey::parse(line)
    } else {
        PublicKey::parse(&format!("{} {line}", name.unwrap_or("key")))
    }
    .map_err(key_error)?;
    let name = name.unwrap_or(&own).to_owned();
    mappackage::check_key_name(&name).map_err(key_error)?;
    let fingerprint = key.fingerprint();
    let out = Json(json!({ "name": name, "fingerprint": fingerprint }));
    if b.dry_run {
        return Ok((StatusCode::OK, out));
    }
    app.confirm(&p, b.password.unwrap_or_default()).await?;
    let e = p
        .event("data.trust.add", ip)
        .target(fingerprint)
        .details(json!({ "name": name }));
    blocking(&app, move |app| {
        let _one = lock(&app.versions);
        let mut t = TrustStore::open(&app.config.trust_dir()).map_err(ApiError::internal)?;
        if t.keys().iter().any(|(n, k)| (*k == key) != (*n == name)) {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "key_exists",
                "the key is known under another name, or the name has another key",
            ));
        }
        app.store.audit(e)?;
        t.add(&name, key).map_err(key_error)?;
        app.updates.forget();
        Ok(())
    })
    .await?;
    Ok((StatusCode::CREATED, out))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Confirm {
    password: Zeroizing<String>,
}

pub async fn trust_delete(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(fingerprint): Path<String>,
    Body(b): Body<Confirm>,
) -> ApiResult<StatusCode> {
    app.confirm(&p, b.password).await?;
    let e = p.event("data.trust.delete", ip).target(&fingerprint);
    blocking(&app, move |app| {
        let _one = lock(&app.versions);
        let mut t = TrustStore::open(&app.config.trust_dir()).map_err(ApiError::internal)?;
        let known = t
            .keys()
            .iter()
            .find(|(_, k)| k.fingerprint() == fingerprint);
        let name = known.ok_or_else(ApiError::not_found)?.0.clone();
        app.store.audit(e.details(json!({ "name": name })))?;
        t.remove(&name).map_err(ApiError::internal)?;
        app.updates.forget();
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}
