//! Data Center: packages, uploads, jobs and versions of datasets, for an
//! administrator of the first organization.

use super::time;
use crate::App;
use crate::auth::{Ip, Principal};
use crate::data::plain;
use crate::error::{ApiError, ApiResult, Body, Path, Query, Raw};
use crate::jobs::{self, Order, Spec};
use crate::store::{AuditEvent, Change, Job, StoreError, now};
use crate::uploads::Upload;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use mappackage::{PackageInfo, TrustStore};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

/// Why something about map data was not done.
#[derive(Debug)]
pub enum Refusal {
    NotFound,
    InUse,
    Quota,
    JobState,
    NoSigningKey,
    FileExists,
    NoSpace,
    /// The part must start here.
    Offset(u64),
    PartSize,
    Active,
    Rejected,
    NoUpdates,
    Store(StoreError),
    Io(std::io::Error),
}

impl From<StoreError> for Refusal {
    fn from(e: StoreError) -> Self {
        Self::Store(e)
    }
}

impl From<std::io::Error> for Refusal {
    fn from(e: std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded => Self::NoSpace,
            _ => Self::Io(e),
        }
    }
}

impl From<Refusal> for ApiError {
    fn from(r: Refusal) -> Self {
        let conflict = |code, message| Self::new(StatusCode::CONFLICT, code, message);
        match r {
            Refusal::NotFound => Self::not_found(),
            Refusal::InUse => conflict("in_use", "an unfinished job uses this"),
            Refusal::Quota => StoreError::Quota.into(),
            Refusal::JobState => conflict("job_state", "the job is not in a state for this"),
            Refusal::NoSigningKey => conflict(
                "no_signing_key",
                "the server has no key to sign packages with",
            ),
            Refusal::FileExists => conflict("file_exists", "there is a package with this name"),
            Refusal::NoSpace => Self::new(
                StatusCode::INSUFFICIENT_STORAGE,
                "no_space",
                "there is not enough space on the disk",
            ),
            Refusal::Offset(_) => conflict("wrong_offset", "the next part starts elsewhere"),
            Refusal::PartSize => {
                Self::bad_request("the part is empty or longer than the rest of the file")
            }
            Refusal::Active => conflict("dataset_active", "this version is in use"),
            Refusal::Rejected => conflict(
                "dataset_rejected",
                "the version is damaged; the one before it stays",
            ),
            Refusal::NoUpdates => conflict("no_updates", "no repository of updates is configured"),
            Refusal::Store(e) => e.into(),
            Refusal::Io(e) => Self::internal(e),
        }
    }
}

type Seen = (u64, Option<SystemTime>, Result<PackageInfo, &'static str>);

/// What was read from packages; reading one again takes a while.
#[derive(Default)]
pub struct PackageCache(Mutex<HashMap<String, Seen>>);

pub fn package_file(name: &str) -> ApiResult<()> {
    let ok = plain(name, 200)
        && name
            .strip_suffix(".jmp")
            .is_some_and(|stem| !stem.is_empty());
    if ok {
        Ok(())
    } else {
        Err(ApiError::bad_request(
            "a package is named with latin letters, digits, . _ - and ends in .jmp",
        ))
    }
}

/// A database of pictures for [`Spec::Pictures`].
pub fn pictures_file(name: &str) -> ApiResult<()> {
    let stem = name.strip_suffix(".sqlite");
    if plain(name, 200) && stem.is_some_and(|s| !s.is_empty()) {
        Ok(())
    } else {
        Err(ApiError::bad_request(
            "pictures are in a file named with latin letters, digits, . _ - and ending in .sqlite",
        ))
    }
}

/// A table of packed cells for [`Spec::Cells`].
pub fn cells_file(name: &str) -> ApiResult<()> {
    let stem = name.strip_suffix(".gz").unwrap_or(name);
    let stem = stem.strip_suffix(".gpkg");
    if plain(name, 200) && stem.is_some_and(|s| !s.is_empty()) {
        Ok(())
    } else {
        Err(ApiError::bad_request(
            "cells are in a file named with latin letters, digits, . _ - and ending in .gpkg or .gpkg.gz",
        ))
    }
}

/// A name that cannot be one of ours is not there; nothing is looked up.
fn version_name(dataset: &str, version: &str) -> Result<(), Refusal> {
    if plain(dataset, 100) && plain(version, 100) && version != "current" {
        Ok(())
    } else {
        Err(Refusal::NotFound)
    }
}

impl App {
    /// Work with files, off the async threads. It goes on when the client
    /// leaves.
    pub async fn files<T: Send + 'static>(
        self: &Arc<Self>,
        f: impl FnOnce(&App) -> Result<T, Refusal> + Send + 'static,
    ) -> ApiResult<T> {
        let app = self.clone();
        Ok(tokio::task::spawn_blocking(move || f(&app))
            .await
            .map_err(ApiError::internal)??)
    }

    pub fn trusted(&self) -> TrustStore {
        TrustStore::open(&self.config.trust_dir())
            .inspect_err(|e| tracing::error!(error = %e, "the trusted keys cannot be read"))
            .unwrap_or_default()
    }

    fn region_dir(&self, dataset: &str) -> PathBuf {
        self.config.data_dir.join("datasets").join(dataset)
    }

    /// The version people get now.
    pub fn serving(&self, id: &str) -> Option<String> {
        Some(self.catalog.get(id)?.manifest.version.clone())
    }

    /// Switches to a version that is on the disk. The one before stays there.
    pub fn activate(
        &self,
        id: &str,
        version: &str,
        actor: Option<String>,
        e: AuditEvent,
    ) -> Result<(), Refusal> {
        version_name(id, version)?;
        let made = |v: &str| {
            let m = geobuild::manifest::read(&self.region_dir(id).join(v)).ok()?;
            Some(m.created)
        };
        let previous = self.serving(id);
        let older = previous
            .as_deref()
            .and_then(made)
            .zip(made(version))
            .is_some_and(|(old, new)| new < old);
        let r = self.switch(id, version, e);
        let error = match r {
            Ok(false) => return Ok(()),
            Ok(true) => None,
            Err(Refusal::NotFound) => return Err(Refusal::NotFound),
            Err(Refusal::Rejected) => Some("dataset_rejected"),
            Err(_) => Some("internal"),
        };
        self.remember(Change {
            time: now(),
            actor,
            kind: "map".into(),
            action: if older { "rollback" } else { "activate" }.into(),
            target: id.to_owned(),
            version: Some(version.to_owned()),
            previous,
            older,
            error: error.map(str::to_owned),
            ..Change::default()
        });
        r.map(|_| ())
    }

    /// `false`: it was in use already.
    fn switch(&self, id: &str, version: &str, e: AuditEvent) -> Result<bool, Refusal> {
        let _one = self.versions.lock().unwrap_or_else(|e| e.into_inner());
        let region = self.region_dir(id);
        if !region.join(version).join("manifest.json").is_file() {
            return Err(Refusal::NotFound);
        }
        let file = region.join("current");
        let old = match std::fs::read(&file) {
            Ok(b) => Some(b),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        let serving = || {
            self.catalog
                .get(id)
                .is_some_and(|d| d.manifest.version == version)
        };
        if serving() && old.as_deref().map(<[u8]>::trim_ascii) == Some(version.as_bytes()) {
            return Ok(false);
        }
        // First, so that nothing happens that is not recorded.
        self.store.audit(e)?;
        self.catalog.allow_again(id);
        if let Err(e) = geobuild::manifest::set_current(&region, version) {
            tracing::error!(dataset = id, version, error = %format!("{e:#}"), "cannot switch");
            return Err(Refusal::Rejected);
        }
        self.refresh_data();
        if serving() {
            return Ok(true);
        }
        // The catalog still serves the old one; a restart must do so too.
        match old {
            Some(text) => {
                let mut tmp = tempfile::NamedTempFile::new_in(&region)?;
                std::io::Write::write_all(&mut tmp, &text)?;
                tmp.as_file()
                    .set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o644))?;
                tmp.as_file().sync_all()?;
                tmp.persist(&file).map_err(|e| e.error)?;
            }
            None => std::fs::remove_file(&file)?,
        }
        Err(Refusal::Rejected)
    }

    /// Whether an installation takes data from this version.
    fn updates(&self, s: &Spec, id: &str, version: &str) -> bool {
        let Spec::Install { file, .. } = s else {
            return false;
        };
        mappackage::inspect(&self.jobs.packages().join(file), &TrustStore::default())
            .is_ok_and(|i| i.dataset == id && i.needs.as_deref() == Some(version))
    }

    fn delete_version(&self, id: &str, version: &str, e: AuditEvent) -> Result<(), Refusal> {
        version_name(id, version)?;
        let region = self.region_dir(id);
        let trash = region.join(format!("{DELETED}{}", crate::crypto::new_id()));
        let mut far = None;
        self.jobs.unless_used(
            |s| s.uses_version(id, version) || self.updates(s, id, version),
            || {
                let _one = self.versions.lock().unwrap_or_else(|e| e.into_inner());
                let dir = region.join(version);
                // A directory without a manifest is being built by somebody.
                if !dir.is_dir() || !dir.join("manifest.json").is_file() {
                    return Err(Refusal::NotFound);
                }
                far = elsewhere(&dir, id, version);
                let named = std::fs::read(region.join("current")).unwrap_or_default();
                let served = self.catalog.get(id);
                if named.trim_ascii() == version.as_bytes()
                    || served.is_some_and(|d| d.manifest.version == version)
                {
                    return Err(Refusal::Active);
                }
                self.store.audit(e)?;
                std::fs::rename(&dir, &trash)?;
                Ok(())
            },
        )?;
        // Open files hold their space.
        self.catalog.forget_version(id, version);
        std::fs::remove_dir_all(&trash)?;
        if let Some(far) = far {
            std::fs::remove_dir_all(far)?;
        }
        // Only an empty one goes.
        let _ = std::fs::remove_dir(&region);
        Ok(())
    }
}

/// `jmaps world run --store` keeps versions on another disk, in the same
/// directories, and leaves links to them. Links to other places are only
/// links: what they lead to is not ours to delete.
fn elsewhere(dir: &std::path::Path, id: &str, version: &str) -> Option<PathBuf> {
    let to = std::fs::read_link(dir).ok()?;
    let ours = PathBuf::from("datasets").join(id).join(version);
    (to.is_absolute() && to.ends_with(ours)).then_some(to)
}

const DELETED: &str = ".deleted-";

/// Finishes deletions that a killed process has begun.
pub fn sweep(data: &std::path::Path) {
    let list = |d: PathBuf| std::fs::read_dir(d).into_iter().flatten().flatten();
    for region in list(data.join("datasets")) {
        for e in list(region.path()) {
            if e.file_name()
                .to_str()
                .is_some_and(|n| n.starts_with(DELETED))
                && let Err(e) = std::fs::remove_dir_all(e.path())
            {
                tracing::warn!(error = %e, "a deleted dataset version is still on the disk");
            }
        }
    }
}

pub async fn status(State(app): State<Arc<App>>) -> ApiResult<Json<Value>> {
    app.files(|app| {
        let (total, free) = jobs::disk(&app.config.data_dir)?;
        let datasets: Vec<Value> = app
            .catalog
            .on_disk()
            .iter()
            .map(|(m, current)| {
                let files: Vec<Value> = m
                    .files()
                    .map(|(name, bytes)| json!({ "name": name, "bytes": bytes }))
                    .collect();
                let body = m.body();
                let mut v = json!({
                    "id": m.id, "version": m.version, "names": m.names, "current": current,
                    "bytes": m.files().map(|(_, b)| b).sum::<u64>(), "created": m.created,
                    "files": files, "sources": m.sources,
                });
                if body != &geocore::body::EARTH {
                    v["body"] = body.id.into();
                }
                v
            })
            .collect();
        let used: u64 = datasets.iter().filter_map(|d| d["bytes"].as_u64()).sum();
        let packages: u64 = std::fs::read_dir(app.jobs.packages())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.metadata().ok())
            .filter(std::fs::Metadata::is_file)
            .map(|m| m.len())
            .sum();
        let state = app.layer_state()?;
        let stored: u64 = state.sources.iter().map(|s| s.bytes_on_disk).sum();
        let layers: Vec<Value> = state
            .sources
            .iter()
            .filter(|s| s.enabled || s.current.is_some())
            .map(|s| {
                let v = s.current.as_ref();
                json!({
                    "source": s.definition.id, "names": s.definition.names,
                    "kind": s.definition.kind, "status": s.status, "enabled": s.enabled,
                    "version": v.map(|v| v.version), "objects": v.map_or(0, |v| v.objects),
                    "observed": v.and_then(|v| v.observed).map(time),
                    "fetched": v.map(|v| time(v.fetched)), "fresh_for": s.fresh_for,
                    "bytes": s.bytes_on_disk,
                })
            })
            .collect();
        let trust = app.trusted();
        let keys: Vec<Value> = trust
            .keys()
            .iter()
            .map(|(name, k)| json!({ "name": name, "fingerprint": k.fingerprint() }))
            .collect();
        Ok(Json(json!({
            "mode": app.config.mode,
            "manageable": app.config.manage_data,
            "sources": app.engine.is_some(),
            "updates": app.config.updates_url.is_some(),
            "disk": {
                "total": total, "free": free,
                "used": { "datasets": used, "packages": packages, "layers": stored },
            },
            "layers": layers,
            "datasets": datasets,
            "trusted_keys": keys,
        })))
    })
    .await
}

#[derive(Serialize)]
pub struct PackageFile {
    file: String,
    bytes: u64,
    info: Option<Value>,
    error: Option<&'static str>,
}

pub async fn packages(State(app): State<Arc<App>>) -> ApiResult<Json<Vec<PackageFile>>> {
    app.files(|app| {
        let dir = app.jobs.packages();
        let list = match std::fs::read_dir(&dir) {
            Ok(l) => l.collect::<Result<Vec<_>, _>>()?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e.into()),
        };
        let trust = app.trusted();
        let mut cache = app.packages.0.lock().unwrap_or_else(|e| e.into_inner());
        let mut seen = HashMap::new();
        let mut out = Vec::new();
        for e in list {
            let Ok(file) = e.file_name().into_string() else {
                continue;
            };
            let Ok(meta) = e.metadata() else { continue };
            if package_file(&file).is_err() || !meta.is_file() {
                continue;
            }
            let (bytes, time) = (meta.len(), meta.modified().ok());
            let read = match cache.remove(&file) {
                Some((b, t, r)) if b == bytes && t == time => r,
                _ => mappackage::inspect(&e.path(), &TrustStore::default()).map_err(|e| {
                    tracing::warn!(error = %e, "a package cannot be read");
                    e.code()
                }),
            };
            seen.insert(file.clone(), (bytes, time, read.clone()));
            // Keys come and go without any change of the package.
            let info = read.clone().ok().map(|i| PackageInfo {
                trusted_by: trust
                    .keys()
                    .iter()
                    .find(|(_, k)| k.fingerprint() == i.signer)
                    .map(|(n, _)| n.clone()),
                ..i
            });
            let info = info.as_ref().map(super::updates::package);
            out.push(PackageFile {
                file,
                bytes,
                info,
                error: read.err(),
            });
        }
        *cache = seen;
        out.sort_by(|a, b| a.file.cmp(&b.file));
        Ok(Json(out))
    })
    .await
}

pub async fn package_delete(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(file): Path<String>,
) -> ApiResult<StatusCode> {
    package_file(&file)
        .or_else(|_| pictures_file(&file))
        .or_else(|_| cells_file(&file))
        .map_err(|_| ApiError::not_found())?;
    let e = p.event("data.package.delete", ip).target(&file);
    app.files(move |app| {
        app.jobs.unless_used(
            |s| s.uses_file(&file),
            || {
                let path = app.jobs.packages().join(&file);
                if !path.is_file() {
                    return Err(Refusal::NotFound);
                }
                app.store.audit(e)?;
                std::fs::remove_file(path)?;
                Ok(())
            },
        )
    })
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn uploads(State(app): State<Arc<App>>) -> ApiResult<Json<Vec<Upload>>> {
    app.files(|app| Ok(Json(app.uploads.list()))).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewUpload {
    file: String,
    bytes: u64,
}

pub async fn upload_create(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Body(b): Body<NewUpload>,
) -> ApiResult<Response> {
    if pictures_file(&b.file).is_err() && cells_file(&b.file).is_err() {
        package_file(&b.file)?;
    }
    if b.bytes == 0 {
        return Err(ApiError::bad_request("the file is empty"));
    }
    let e = p
        .event("data.upload.create", ip)
        .target(&b.file)
        .details(json!({ "bytes": b.bytes }));
    let u = app
        .files(move |app| {
            let u = app.uploads.create(b.file, b.bytes)?;
            if let Err(e) = app.store.audit(e) {
                app.uploads.delete(&u.id)?;
                return Err(e.into());
            }
            Ok(u)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(u)).into_response())
}

#[derive(Deserialize)]
pub struct At {
    offset: u64,
}

pub async fn upload_put(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
    Query(at): Query<At>,
    Raw(part): Raw,
) -> ApiResult<Response> {
    app.files(move |app| {
        let u = match app.uploads.put(&id, at.offset, &part) {
            Err(Refusal::Offset(n)) => {
                let e = ApiError::from(Refusal::Offset(n));
                let body = json!({
                    "error": { "code": e.code, "message": e.message }, "offset": n,
                });
                return Ok((e.status, Json(body)).into_response());
            }
            r => r?,
        };
        if u.offset == u.bytes {
            let e = p.event("data.upload.publish", ip).target(&u.file);
            app.store.audit(e)?;
        }
        Ok(Json(json!({ "offset": u.offset })).into_response())
    })
    .await
}

pub async fn upload_delete(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    app.files(move |app| {
        let file = app.uploads.list().into_iter().find(|u| u.id == id);
        let file = file.ok_or(Refusal::NotFound)?.file;
        let e = p.event("data.upload.delete", ip).target(file);
        app.store.audit(e)?;
        app.uploads.delete(&id)
    })
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) fn job_json(j: &Job) -> Value {
    json!({
        "id": j.id, "kind": j.spec.kind(), "target": j.spec.target(), "state": j.state,
        "done": j.done, "total": j.total, "error": j.error, "created": time(j.created),
    })
}

pub async fn jobs(State(app): State<Arc<App>>) -> ApiResult<Json<Vec<Value>>> {
    app.files(|app| Ok(Json(app.jobs.list().iter().map(job_json).collect())))
        .await
}

pub async fn job_create(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Body(spec): Body<Spec>,
) -> ApiResult<Response> {
    match &spec {
        Spec::Install { file, after, .. } => {
            package_file(file)?;
            after.as_deref().map_or(Ok(()), package_file)?;
        }
        Spec::Pictures { file, .. } => pictures_file(file)?,
        Spec::Cells { file, .. } => cells_file(file)?,
        Spec::Download { package } => {
            package_file(package)?;
            if app.config.updates_url.is_none() {
                return Err(Refusal::NoUpdates.into());
            }
        }
        Spec::Verify { dataset, version } => version_name(dataset, version)?,
        Spec::Export {
            dataset,
            version,
            files,
            base,
        } => {
            version_name(dataset, version)?;
            if let Some(b) = base {
                version_name(dataset, b)?;
                if b == version {
                    return Err(ApiError::bad_request("the base must be another version"));
                }
            }
            let named =
                |f: &Vec<String>| (1..=100).contains(&f.len()) && f.iter().all(|n| plain(n, 100));
            if !files.as_ref().is_none_or(named) {
                return Err(ApiError::bad_request("files are names of files"));
            }
        }
    }
    let org = p.org()?.to_owned();
    let actor = Some(p.account()?.user.login.clone());
    let e = p.event("data.job.create", ip);
    // An entry of its own, easy to find: somebody may go back on purpose.
    let older = matches!(
        spec,
        Spec::Install {
            allow_older: true,
            ..
        }
    )
    .then(|| p.event("data.install.older", ip).target(spec.target()));
    let job = app
        .files(move |app| {
            if let Some(e) = older {
                app.store.audit(e)?;
            }
            app.jobs.add(org, actor, spec, e)
        })
        .await?;
    Ok((StatusCode::ACCEPTED, Json(job_json(&job))).into_response())
}

pub async fn job_steer(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path((id, what)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let (order, action) = match &what[..] {
        "pause" => (Order::Pause, "data.job.pause"),
        "resume" => (Order::Resume, "data.job.resume"),
        "cancel" => (Order::Cancel, "data.job.cancel"),
        _ => return Err(ApiError::not_found()),
    };
    let e = p.event(action, ip);
    let job = app.files(move |app| app.jobs.steer(&id, order, e)).await?;
    Ok(Json(job_json(&job)))
}

pub async fn dataset_activate(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path((id, version)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    let e = p
        .event("data.version.activate", ip)
        .target(&id)
        .details(json!({ "version": version }));
    let actor = Some(p.account()?.user.login.clone());
    app.files(move |app| app.activate(&id, &version, actor, e))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn dataset_delete(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Path((id, version)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    let e = p
        .event("data.version.delete", ip)
        .target(&id)
        .details(json!({ "version": version }));
    let actor = Some(p.account()?.user.login.clone());
    app.files(move |app| {
        app.delete_version(&id, &version, e)?;
        app.remember(Change {
            time: now(),
            actor,
            kind: "map".into(),
            action: "delete".into(),
            target: id,
            version: Some(version),
            ..Change::default()
        });
        Ok(())
    })
    .await?;
    Ok(StatusCode::NO_CONTENT)
}
