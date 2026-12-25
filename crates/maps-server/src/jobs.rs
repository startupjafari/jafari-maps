//! Long work on map data: installing, checking and exporting datasets.
//!
//! One job at a time in one thread. The database has every change of a state,
//! so after a restart unfinished jobs are there and wait, paused. Progress is
//! in memory only.

use crate::App;
use crate::api::data_center::Refusal;
use crate::crypto;
use crate::error::ApiError;
use crate::store::{AuditEvent, Change, Job, JobState, Store, now};
use dataengine::RunState;
use datahub::repo::RepoError;
use mappackage::{Control, Error, InstallOptions, PackOptions, PackageInfo, PackageKind, Run};
use mappackage::{SigningKey, TrustStore};
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, Weak};

/// What to do; also the body of the request and the column in the database.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Spec {
    Install {
        file: String,
        /// Also what is older than the version in use.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        allow_older: bool,
        /// Switch to the new version of a map. Layers always switch at once.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        activate: bool,
        /// Waits for the unfinished job of this package, on which it is based.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<String>,
    },
    /// A database of tiles by days as versions of a source.
    Pictures {
        file: String,
        source: String,
    },
    /// A GeoPackage of packed cells as a version of a source.
    Cells {
        file: String,
        source: String,
    },
    /// A file of the repository of updates.
    Download {
        package: String,
    },
    Verify {
        dataset: String,
        version: String,
    },
    Export {
        dataset: String,
        version: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        files: Option<Vec<String>>,
        /// Another version: the package has only the differences from it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base: Option<String>,
    },
}

impl Spec {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Install { .. } => "install",
            Self::Pictures { .. } => "pictures",
            Self::Cells { .. } => "cells",
            Self::Download { .. } => "download",
            Self::Verify { .. } => "verify",
            Self::Export { .. } => "export",
        }
    }

    pub fn target(&self) -> String {
        match self {
            Self::Install { file, .. }
            | Self::Pictures { file, .. }
            | Self::Cells { file, .. }
            | Self::Download { package: file } => file.clone(),
            Self::Verify { dataset, version }
            | Self::Export {
                dataset, version, ..
            } => {
                format!("{dataset}/{version}")
            }
        }
    }

    pub fn uses_file(&self, name: &str) -> bool {
        matches!(self, Self::Install { file, .. } | Self::Pictures { file, .. }
            | Self::Cells { file, .. } | Self::Download { package: file } if file == name)
    }

    pub fn uses_version(&self, id: &str, v: &str) -> bool {
        match self {
            Self::Install { .. }
            | Self::Pictures { .. }
            | Self::Cells { .. }
            | Self::Download { .. } => false,
            Self::Verify { dataset, version } => dataset == id && version == v,
            Self::Export {
                dataset,
                version,
                base,
                ..
            } => dataset == id && (version == v || base.as_deref() == Some(v)),
        }
    }
}

/// Is an installation to wait for this earlier job, even a paused one?
fn comes_before(before: &Spec, s: &Spec) -> bool {
    let Spec::Install { file, after, .. } = s else {
        return false;
    };
    let brings = matches!(before, Spec::Download { package } if package == file);
    brings || after.as_ref().is_some_and(|a| before.uses_file(a))
}

/// The file an export makes.
pub fn package_name(dataset: &str, version: &str, base: Option<&str>) -> String {
    let from = base.map_or(String::new(), |b| format!("-from-{b}"));
    format!("{dataset}-{version}{from}.{}", mappackage::EXTENSION)
}

/// Orders to the running job and its progress.
#[derive(Default)]
struct Steer {
    order: AtomicU8,
    done: AtomicU64,
    total: AtomicU64,
}

const PAUSE: u8 = 1;
const CANCEL: u8 = 2;

impl Steer {
    /// Cancelling is stronger than a pause.
    fn order(&self, o: u8) {
        self.order.fetch_max(o, Relaxed);
    }
}

impl Control for Steer {
    fn progress(&self, done: u64, total: u64) {
        self.total.store(total, Relaxed);
        self.done.store(done, Relaxed);
    }

    fn state(&self) -> Run {
        match self.order.load(Relaxed) {
            0 => Run::Go,
            PAUSE => Run::Pause,
            _ => Run::Cancel,
        }
    }
}

struct State {
    jobs: Vec<Job>,
    running: Option<(String, Arc<Steer>)>,
    stopping: bool,
}

pub struct Jobs {
    store: Arc<dyn Store>,
    data: PathBuf,
    trust: PathBuf,
    key: PathBuf,
    state: Mutex<State>,
    wake: Condvar,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
    /// Installing and switching need the rest of the server.
    app: OnceLock<Weak<App>>,
}

/// Why a job ended before its time.
enum Stop {
    Package(Error),
    /// An error code of the API; the reason is in the log.
    Code(String),
}

impl From<Error> for Stop {
    fn from(e: Error) -> Self {
        Self::Package(e)
    }
}

impl From<ApiError> for Stop {
    fn from(e: ApiError) -> Self {
        Self::Code(e.code.to_owned())
    }
}

impl Stop {
    fn code(&self) -> String {
        match self {
            Self::Package(e) => error_code(e).to_owned(),
            Self::Code(c) => c.clone(),
        }
    }
}

const MAX_WAITING: usize = 32;
/// Finished jobs kept in the list.
const KEPT: usize = 50;
/// Left free for everybody else on the disk.
pub const RESERVE: u64 = 64 << 20;

fn unfinished(jobs: &[Job]) -> impl Iterator<Item = &Spec> + Clone {
    jobs.iter().filter(|j| !j.state.finished()).map(|j| &j.spec)
}

#[derive(Clone, Copy, Debug)]
pub enum Order {
    Pause,
    Resume,
    Cancel,
}

fn error_code(e: &Error) -> &'static str {
    match e {
        Error::Io { source, .. } if source.kind() == std::io::ErrorKind::StorageFull => "no_space",
        e => e.code(),
    }
}

impl Jobs {
    /// Reads the jobs of the last run. Those that were not finished are
    /// paused: whoever restarted the server decides when the load comes back.
    pub fn open(config: &crate::Config, store: Arc<dyn Store>) -> anyhow::Result<Self> {
        let mut jobs = store.jobs()?;
        for j in &mut jobs {
            if matches!(j.state, JobState::Queued | JobState::Running) {
                j.state = JobState::Paused;
                store.job_put(j, Some(event("data.job.pause", j)))?;
            }
        }
        Ok(Self {
            store,
            data: config.data_dir.clone(),
            trust: config.trust_dir(),
            key: config.package_key(),
            state: Mutex::new(State {
                jobs,
                running: None,
                stopping: false,
            }),
            wake: Condvar::new(),
            thread: Mutex::default(),
            app: OnceLock::new(),
        })
    }

    /// Before [`Self::start`].
    pub fn attach(&self, app: &Arc<App>) {
        let _ = self.app.set(Arc::downgrade(app));
    }

    pub fn start(self: &Arc<Self>) -> std::io::Result<()> {
        let me = self.clone();
        let t = std::thread::Builder::new()
            .name("map-data".into())
            .spawn(move || me.work())?;
        *self.thread.lock().unwrap_or_else(|e| e.into_inner()) = Some(t);
        Ok(())
    }

    /// Pauses the running job and waits until it has let go; blocking.
    pub fn stop(&self) {
        {
            let mut s = self.lock();
            s.stopping = true;
            if let Some((_, steer)) = &s.running {
                steer.order(PAUSE);
            }
        }
        self.wake.notify_all();
        let t = self.thread.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(t) = t {
            let _ = t.join();
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn trust(&self) -> Result<TrustStore, Error> {
        TrustStore::open(&self.trust)
    }

    pub fn packages(&self) -> PathBuf {
        self.data.join("packages")
    }

    fn version_dir(&self, dataset: &str, version: &str) -> PathBuf {
        self.data.join("datasets").join(dataset).join(version)
    }

    /// Newest first, with the progress of now.
    pub fn list(&self) -> Vec<Job> {
        let s = self.lock();
        let mut v: Vec<Job> = s.jobs.iter().rev().cloned().collect();
        if let Some((id, steer)) = &s.running
            && let Some(j) = v.iter_mut().find(|j| j.id == *id)
        {
            j.total = steer.total.load(Relaxed);
            j.done = steer.done.load(Relaxed).min(j.total);
        }
        v
    }

    /// Does an unfinished job need what `f` describes?
    pub fn uses(&self, f: impl Fn(&Spec) -> bool) -> bool {
        unfinished(&self.lock().jobs).any(f)
    }

    /// Runs `f` unless an unfinished job needs what `uses` describes; no job
    /// starts meanwhile.
    pub fn unless_used<T>(
        &self,
        uses: impl Fn(&Spec) -> bool,
        f: impl FnOnce() -> Result<T, Refusal>,
    ) -> Result<T, Refusal> {
        let s = self.lock();
        if s.jobs.iter().any(|j| !j.state.finished() && uses(&j.spec)) {
            return Err(Refusal::InUse);
        }
        f()
    }

    /// The names in `spec` are already checked to be plain.
    pub fn add(
        &self,
        org: String,
        actor: Option<String>,
        spec: Spec,
        e: AuditEvent,
    ) -> Result<Job, Refusal> {
        let mut s = self.lock();
        let live: Vec<&Spec> = unfinished(&s.jobs).collect();
        let same = |j: &&Spec| **j == spec || j.uses_file(&spec.target());
        if live.iter().any(same) {
            return Err(Refusal::InUse);
        }
        if live.len() >= MAX_WAITING {
            return Err(Refusal::Quota);
        }
        self.can_do(&spec)?;
        let job = self.enter(&mut s, org, actor, spec, e)?;
        drop(s);
        self.wake.notify_all();
        Ok(job)
    }

    /// All of these or none. Unlike [`Jobs::add`] it takes installations of
    /// packages that an earlier job is going to bring.
    pub fn add_all(
        &self,
        org: &str,
        actor: Option<&str>,
        specs: Vec<Spec>,
        e: &AuditEvent,
    ) -> Result<Vec<Job>, Refusal> {
        let mut s = self.lock();
        let live: Vec<&Spec> = unfinished(&s.jobs).collect();
        if live.len() + specs.len() > MAX_WAITING {
            return Err(Refusal::Quota);
        }
        for (n, spec) in specs.iter().enumerate() {
            let brings = |b: &&Spec| matches!(b, Spec::Download { .. }) && comes_before(b, spec);
            let mut before = live.iter().copied().chain(&specs[..n]);
            let uses = |b: &&Spec| b.uses_file(&spec.target()) && !brings(b);
            if before.clone().any(|b| uses(&b)) {
                return Err(Refusal::InUse);
            }
            if !before.any(|b| brings(&b)) {
                self.can_do(spec)?;
            }
        }
        let mut jobs = Vec::new();
        for spec in specs {
            let actor = actor.map(str::to_owned);
            jobs.push(self.enter(&mut s, org.to_owned(), actor, spec, e.clone())?);
        }
        drop(s);
        self.wake.notify_all();
        Ok(jobs)
    }

    /// Is everything here that the job needs? Under the lock, so that nothing
    /// named here is deleted meanwhile.
    fn can_do(&self, spec: &Spec) -> Result<(), Refusal> {
        match spec {
            Spec::Install { file, .. } | Spec::Pictures { file, .. } | Spec::Cells { file, .. } => {
                if !self.packages().join(file).is_file() {
                    return Err(Refusal::NotFound);
                }
            }
            Spec::Download { package } => {
                if self.packages().join(package).exists() {
                    return Err(Refusal::FileExists);
                }
            }
            Spec::Verify { dataset, version } => self.needs(dataset, version)?,
            Spec::Export {
                dataset,
                version,
                base,
                ..
            } => {
                self.needs(dataset, version)?;
                if let Some(b) = base {
                    self.needs(dataset, b)?;
                }
                if !self.key.exists() {
                    return Err(Refusal::NoSigningKey);
                }
                let out = package_name(dataset, version, base.as_deref());
                if self.packages().join(out).exists() {
                    return Err(Refusal::FileExists);
                }
            }
        }
        Ok(())
    }

    fn enter(
        &self,
        s: &mut State,
        org: String,
        actor: Option<String>,
        spec: Spec,
        e: AuditEvent,
    ) -> Result<Job, Refusal> {
        let job = Job {
            id: crypto::new_id(),
            org,
            actor,
            spec,
            state: JobState::Queued,
            done: 0,
            total: 0,
            error: None,
            created: now(),
        };
        let e = AuditEvent {
            target: Some(job.id.clone()),
            details: details(&job),
            ..e
        };
        self.store.job_put(&job, Some(e))?;
        s.jobs.push(job.clone());
        let extra = s.jobs.len().saturating_sub(KEPT);
        let mut dropped = 0;
        s.jobs.retain(|j| {
            let drop = dropped < extra && j.state.finished();
            dropped += usize::from(drop);
            !drop
        });
        Ok(job)
    }

    fn needs(&self, dataset: &str, version: &str) -> Result<(), Refusal> {
        let dir = self.version_dir(dataset, version);
        if dir.join("manifest.json").is_file() {
            Ok(())
        } else {
            Err(Refusal::NotFound)
        }
    }

    pub fn steer(&self, id: &str, order: Order, e: AuditEvent) -> Result<Job, Refusal> {
        let mut s = self.lock();
        let State { jobs, running, .. } = &mut *s;
        let job = jobs
            .iter_mut()
            .find(|j| j.id == id)
            .ok_or(Refusal::NotFound)?;
        let e = AuditEvent {
            target: Some(job.id.clone()),
            details: details(job),
            ..e
        };
        if let Some((_, steer)) = running.as_ref().filter(|(r, _)| r == id) {
            let o = match order {
                Order::Pause => PAUSE,
                Order::Cancel => CANCEL,
                Order::Resume => return Err(Refusal::JobState),
            };
            self.store.audit(e)?;
            // The thread changes the state when the job has really stopped.
            steer.order(o);
            return Ok(job.clone());
        }
        let next = match (order, job.state) {
            (Order::Pause, JobState::Queued) => JobState::Paused,
            (Order::Resume, JobState::Paused) => JobState::Queued,
            (Order::Cancel, JobState::Queued | JobState::Paused) => JobState::Cancelled,
            _ => return Err(Refusal::JobState),
        };
        let changed = Job {
            state: next,
            ..job.clone()
        };
        self.store.job_put(&changed, Some(e))?;
        *job = changed.clone();
        if next == JobState::Cancelled {
            // Under the lock: no installation runs now, so nothing is torn
            // away from one.
            self.clean(&changed.spec);
        }
        drop(s);
        self.wake.notify_all();
        Ok(changed)
    }

    /// Removes what an installation or a download left.
    fn clean(&self, spec: &Spec) {
        let file = match spec {
            Spec::Install { file, .. } => file,
            Spec::Download { package } => {
                let _ = std::fs::remove_file(self.packages().join(format!("{package}.part")));
                return;
            }
            _ => return,
        };
        // It may have waited for a download that never came.
        if !self.packages().join(file).is_file() {
            return;
        }
        let done = mappackage::inspect(&self.packages().join(file), &TrustStore::default())
            .and_then(|i| mappackage::discard(&self.data, &i.id));
        if let Err(e) = done {
            tracing::warn!(error = %e, "an unfinished installation is not cleaned up");
        }
    }

    fn work(&self) {
        loop {
            let (mut job, steer) = {
                let mut s = self.lock();
                loop {
                    if s.stopping {
                        return;
                    }
                    let ready = |(n, j): &(usize, &Job)| {
                        let waits = |b| comes_before(b, &j.spec);
                        j.state == JobState::Queued && !unfinished(&s.jobs[..*n]).any(waits)
                    };
                    let next = s.jobs.iter().enumerate().find(ready).map(|(n, _)| n);
                    if let Some(j) = next.and_then(|n| s.jobs.get_mut(n)) {
                        j.state = JobState::Running;
                        let j = j.clone();
                        let steer = Arc::new(Steer::default());
                        s.running = Some((j.id.clone(), steer.clone()));
                        break (j, steer);
                    }
                    s = self.wake.wait(s).unwrap_or_else(|e| e.into_inner());
                }
            };
            self.save(&job, None);
            let r = catch_unwind(AssertUnwindSafe(|| self.run(&job, &steer)));
            (job.state, job.error) = match r {
                Ok(Ok(())) => (JobState::Done, None),
                Ok(Err(Stop::Package(Error::Paused))) => (JobState::Paused, None),
                Ok(Err(Stop::Package(Error::Cancelled))) => (JobState::Cancelled, None),
                Ok(Err(e)) => {
                    let code = e.code();
                    if let Stop::Package(e) = e {
                        tracing::error!(job = job.id, error = %e, "a job on map data failed");
                    }
                    (JobState::Failed, Some(code))
                }
                // The panic itself is already in the log.
                Err(_) => (JobState::Failed, Some("internal".to_owned())),
            };
            // A download goes on where it stopped when it is asked for again.
            if job.state == JobState::Failed && !matches!(job.spec, Spec::Download { .. }) {
                // There is no way to continue it, so it must not hold space.
                self.clean(&job.spec);
            }
            job.total = steer.total.load(Relaxed);
            job.done = match job.state {
                JobState::Done => job.total,
                _ => steer.done.load(Relaxed).min(job.total),
            };
            let action = match job.state {
                JobState::Done => Some("data.job.done"),
                JobState::Failed => Some("data.job.fail"),
                _ => None, // the order is in the log
            };
            let mut s = self.lock();
            self.save(&job, action.map(|a| event(a, &job)));
            if let Some(j) = s.jobs.iter_mut().find(|j| j.id == job.id) {
                *j = job;
            }
            s.running = None;
        }
    }

    fn install(
        &self,
        app: &App,
        job: &Job,
        file: &str,
        allow_older: bool,
        activate: bool,
        c: &Steer,
    ) -> Result<(), Stop> {
        let path = self.packages().join(file);
        let trust = self.trust()?;
        let info = mappackage::inspect(&path, &trust)?;
        let kind = match info.kind {
            PackageKind::Map => "map",
            PackageKind::Layers => "layers",
        };
        let change = Change {
            actor: job.actor.clone(),
            kind: kind.into(),
            action: "install".into(),
            target: info.dataset.clone(),
            version: Some(info.version.clone()),
            package: Some(file.to_owned()),
            ..Change::default()
        };
        let from = (path.as_path(), &trust);
        let r = match info.kind {
            PackageKind::Map => self.install_map(app, from, &info, allow_older, &change, c),
            PackageKind::Layers => self.install_layers(app, from, allow_older, &change, c),
        };
        if let Err(e) = r {
            if !matches!(e, Stop::Package(Error::Paused | Error::Cancelled)) {
                app.remember(Change {
                    time: now(),
                    error: Some(e.code()),
                    ..change
                });
            }
            return Err(e);
        }
        if activate && info.kind == PackageKind::Map {
            let e = AuditEvent {
                org: Some(job.org.clone()),
                ..AuditEvent::system("data.version.activate")
                    .target(&info.dataset)
                    .details(serde_json::json!({ "version": info.version, "job": job.id }))
            };
            app.activate(&info.dataset, &info.version, job.actor.clone(), e)
                .map_err(ApiError::from)?;
        }
        Ok(())
    }

    fn install_map(
        &self,
        app: &App,
        (path, trust): (&Path, &TrustStore),
        info: &PackageInfo,
        allow_older: bool,
        change: &Change,
        c: &Steer,
    ) -> Result<(), Stop> {
        let previous = app.serving(&info.dataset);
        let older = allow_older && mappackage::preview(path, &self.data, trust)?.older;
        let o = InstallOptions { allow_older };
        let done = mappackage::install_with(path, &self.data, trust, &o, c)?;
        if !done.already {
            app.remember(Change {
                time: now(),
                previous,
                older,
                ..change.clone()
            });
        }
        Ok(())
    }

    fn install_layers(
        &self,
        app: &App,
        (path, trust): (&Path, &TrustStore),
        allow_older: bool,
        change: &Change,
        c: &Steer,
    ) -> Result<(), Stop> {
        let engine = app.engine()?;
        let u = mappackage::unpack_layers(path, &self.data.join("staging"), trust, c)?;
        // From here on it is one change that takes a moment.
        let now_in_use = |source: &str| engine.source(source).ok().and_then(|s| s.current);
        let layers = u.info.layers.clone();
        let before: Vec<_> = layers.iter().map(|l| now_in_use(&l.source)).collect();
        let r = engine.import_layers(&u.files, allow_older);
        app.layers_changed();
        if let Err(e) = u.remove() {
            tracing::warn!(error = %e, "unpacked layers are still on the disk");
        }
        if let Err(e) = r {
            tracing::error!(error = %e, "layers are not installed");
            return Err(ApiError::from(e).into());
        }
        for (l, before) in layers.iter().zip(before) {
            let version = now_in_use(&l.source).map_or(l.version, |v| v.version);
            app.remember(Change {
                time: now(),
                target: l.source.clone(),
                version: Some(version.to_string()),
                previous: before.as_ref().map(|v| v.version.to_string()),
                older: before.is_some_and(|v| l.fetched < v.fetched),
                ..change.clone()
            });
        }
        Ok(())
    }

    /// A file with pictures or cells becomes a version of a source.
    fn source_from_file(
        &self,
        app: &App,
        job: &Job,
        (file, source): (&str, &str),
        c: &Steer,
    ) -> Result<(), Stop> {
        let engine = app.engine()?;
        let path = self.packages().join(file);
        let io = |source| Error::Io {
            path: path.clone(),
            source,
        };
        let bytes = std::fs::metadata(&path).map_err(io)?.len();
        let cells = matches!(job.spec, Spec::Cells { .. });
        // The file stays, and its pictures become as much again. A packed
        // table of cells is about three times as large while it is read.
        let more = if cells && file.ends_with(".gz") { 4 } else { 1 };
        let need = bytes.saturating_mul(more).saturating_add(RESERVE);
        let free = disk(&self.data).map_err(io)?.1;
        if need > free {
            return Err(Error::NoSpace { need, free }.into());
        }
        let now_in_use = || Some(engine.source(source).ok()?.current?.version.to_string());
        let previous = now_in_use();
        // Tiles are counted there and bytes here.
        let mut go = |done: u64, all: u64| {
            let part = u128::from(bytes) * u128::from(done) / u128::from(all.max(1));
            c.progress(part as u64, bytes);
            c.state() == Run::Go
        };
        let run = match cells {
            true => engine.import_cells(source, &path, &mut || go(0, 1)),
            false => engine.import_pictures(source, &path, &mut go),
        };
        app.layers_changed();
        let error = match run.map_err(|e| Stop::from(ApiError::from(e)))? {
            r if matches!(r.state, RunState::Done | RunState::Unchanged) => None,
            // Nothing is there of the beginning: it starts again.
            r if r.state == RunState::Cancelled => {
                return Err(Stop::Package(match c.state() {
                    Run::Pause => Error::Paused,
                    _ => Error::Cancelled,
                }));
            }
            r => Some(r.error.unwrap_or_else(|| "rejected".into())),
        };
        app.remember(Change {
            time: now(),
            actor: job.actor.clone(),
            kind: "layers".into(),
            action: "install".into(),
            target: source.to_owned(),
            version: now_in_use(),
            previous,
            package: Some(file.to_owned()),
            error: error.clone(),
            ..Change::default()
        });
        error.map_or(Ok(()), |e| Err(Stop::Code(e)))
    }

    fn save(&self, job: &Job, e: Option<AuditEvent>) {
        if let Err(e) = self.store.job_put(job, e) {
            tracing::error!(error = %e, "cannot record the state of a job");
        }
    }

    fn run(&self, job: &Job, c: &Steer) -> Result<(), Stop> {
        let app = || {
            let a = self.app.get().and_then(Weak::upgrade);
            a.ok_or(Stop::Package(Error::Paused)) // the server is stopping
        };
        match &job.spec {
            Spec::Install {
                file,
                allow_older,
                activate,
                ..
            } => self.install(&*app()?, job, file, *allow_older, *activate, c),
            Spec::Pictures { file, source } | Spec::Cells { file, source } => {
                self.source_from_file(&*app()?, job, (file, source), c)
            }
            Spec::Download { package } => app()?.download(package, c).map_err(|e| match e {
                RepoError::Package(e) => Stop::Package(e),
                e => {
                    tracing::error!(job = job.id, error = %e, "a download failed");
                    Stop::Code(e.code().into_owned())
                }
            }),
            Spec::Verify { dataset, version } => {
                Ok(verify(&self.version_dir(dataset, version), c)?)
            }
            Spec::Export {
                dataset,
                version,
                files,
                base,
            } => {
                let key = SigningKey::load(&self.key)?;
                let dir = self.version_dir(dataset, version);
                let m = read_manifest(&dir)?;
                let wanted = |n: &String| files.as_ref().is_none_or(|f| f.contains(n));
                // Without a base the package is hardly smaller than the data.
                let need = match base {
                    Some(_) => 0,
                    None => m
                        .files
                        .iter()
                        .filter(|(n, _)| wanted(n))
                        .map(|(_, f)| f.bytes)
                        .sum::<u64>(),
                } + RESERVE;
                let packages = self.packages();
                let io = |source| Error::Io {
                    path: packages.clone(),
                    source,
                };
                std::fs::create_dir_all(&packages).map_err(io)?;
                let free = disk(&packages).map_err(io)?.1;
                if need > free {
                    return Err(Error::NoSpace { need, free }.into());
                }
                let o = PackOptions {
                    files: files.clone(),
                    base: base.as_ref().map(|b| self.version_dir(dataset, b)),
                    plain: false,
                };
                let out = packages.join(package_name(dataset, version, base.as_deref()));
                mappackage::create(&dir, &out, &key, &o, c)?;
                Ok(())
            }
        }
    }
}

fn details(j: &Job) -> serde_json::Value {
    let mut d = serde_json::json!({ "kind": j.spec.kind(), "target": j.spec.target() });
    if let Spec::Install {
        allow_older,
        activate,
        ..
    } = &j.spec
    {
        d["allow_older"] = (*allow_older).into();
        d["activate"] = (*activate).into();
    }
    if let Spec::Pictures { source, .. } | Spec::Cells { source, .. } = &j.spec {
        d["source"] = source.as_str().into();
    }
    d
}

/// The server did it; the administrators who may ask for jobs should see it.
fn event(action: &'static str, j: &Job) -> AuditEvent {
    let mut d = details(j);
    if let Some(e) = &j.error {
        d["error"] = e.as_str().into();
    }
    AuditEvent {
        org: Some(j.org.clone()),
        ..AuditEvent::system(action).target(&j.id).details(d)
    }
}

/// Bytes on the disk of `dir`: all and free for us.
pub fn disk(dir: &std::path::Path) -> std::io::Result<(u64, u64)> {
    let s = rustix::fs::statvfs(dir)?;
    Ok((
        s.f_blocks.saturating_mul(s.f_frsize),
        s.f_bavail.saturating_mul(s.f_frsize),
    ))
}

fn read_manifest(dir: &std::path::Path) -> Result<geobuild::manifest::Manifest, Error> {
    geobuild::manifest::read(dir).map_err(|e| Error::Dataset(format!("{e:#}")))
}

fn verify(dir: &std::path::Path, c: &Steer) -> Result<(), Error> {
    let m = read_manifest(dir)?;
    let total = m.files.values().map(|f| f.bytes).sum();
    let mut done = 0;
    let mut buf = vec![0; 1 << 20];
    for (name, want) in &m.files {
        let path = dir.join(name);
        let io = |source| Error::Io {
            path: path.clone(),
            source,
        };
        let mut f = match std::fs::File::open(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(Error::Dataset(format!("{name} is missing")));
            }
            f => f.map_err(io)?,
        };
        let mut h = blake3::Hasher::new();
        loop {
            match c.state() {
                Run::Go => {}
                Run::Pause => return Err(Error::Paused),
                Run::Cancel => return Err(Error::Cancelled),
            }
            let n = f.read(&mut buf).map_err(io)?;
            if n == 0 {
                break;
            }
            h.update(&buf[..n]);
            done += n as u64;
            c.progress(done, total);
        }
        if h.finalize().to_hex().as_str() != want.blake3 {
            return Err(Error::Dataset(format!("{name} differs from the manifest")));
        }
    }
    Ok(())
}
