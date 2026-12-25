//! `engine.db`: sources, their settings, installed versions and runs.

use super::{lock, prepare};
use crate::model::{Run, RunState, Version, View};
use crate::sync::Wish;
use crate::{Changes, Error, Result};
use anyhow::Context;
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use std::path::Path;
use std::sync::Mutex;

const STEPS: &[&str] = &[
    "
CREATE TABLE sources (
    id TEXT PRIMARY KEY,
    definition TEXT,          -- JSON; NULL for a built-in source
    origin TEXT NOT NULL,     -- builtin, admin, package
    enabled INTEGER,          -- NULL: as the mode says
    every INTEGER,
    key BLOB,                 -- sealed
    current INTEGER,
    attempted INTEGER,        -- start of the last request
    failures INTEGER NOT NULL DEFAULT 0,
    not_before INTEGER,       -- asked for by the server
    validators TEXT) STRICT, WITHOUT ROWID;
CREATE TABLE versions (
    source TEXT NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
    version INTEGER NOT NULL,
    created INTEGER NOT NULL,
    observed INTEGER,
    fetched INTEGER NOT NULL,
    objects INTEGER NOT NULL,
    digest TEXT NOT NULL,
    cause TEXT NOT NULL,      -- network, file, package
    area TEXT,                -- the box of a package
    PRIMARY KEY (source, version)) STRICT, WITHOUT ROWID;
CREATE TABLE runs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    source TEXT NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
    state TEXT NOT NULL,
    cause TEXT NOT NULL,
    started INTEGER NOT NULL,
    finished INTEGER,
    bytes INTEGER NOT NULL DEFAULT 0,
    read INTEGER NOT NULL DEFAULT 0,
    dropped TEXT NOT NULL DEFAULT '{}',
    added INTEGER NOT NULL DEFAULT 0,
    changed INTEGER NOT NULL DEFAULT 0,
    removed INTEGER NOT NULL DEFAULT 0,
    version INTEGER,
    error TEXT) STRICT;
CREATE INDEX runs_source ON runs(source, id);
",
    "
ALTER TABLE sources ADD COLUMN area TEXT; -- JSON [w, s, e, n] instead of that of the description
ALTER TABLE sources ADD COLUMN resized INTEGER NOT NULL DEFAULT 0; -- no version of this area yet
",
    "
ALTER TABLE sources ADD COLUMN wish TEXT; -- JSON, how much of a model is downloaded
ALTER TABLE versions ADD COLUMN view TEXT; -- JSON, how good the pictures of a day are
",
];

/// Runs kept of every source.
const RUNS: i64 = 100;

#[derive(Clone, Debug, Default)]
pub struct Source {
    pub definition: Option<String>,
    pub origin: String,
    pub enabled: Option<bool>,
    pub every: Option<u64>,
    pub key: Option<Vec<u8>>,
    pub current: Option<u64>,
    pub attempted: Option<i64>,
    pub failures: u32,
    pub not_before: Option<i64>,
    pub validators: Option<String>,
    pub area: Option<[f64; 4]>,
    /// The next version may be of any size: the area is another one.
    pub resized: bool,
    pub wish: Wish,
}

/// Where the data of a version came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum From {
    Network,
    File,
    Package,
}

impl From {
    fn name(self) -> &'static str {
        match self {
            Self::Network => "network",
            Self::File => "file",
            Self::Package => "package",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stored {
    pub version: u64,
    pub created: i64,
    pub observed: Option<i64>,
    pub fetched: i64,
    pub objects: u64,
    pub digest: String,
    pub local: bool,
    pub area: Option<String>,
    pub view: Option<View>,
}

impl Stored {
    pub fn public(&self, current: Option<u64>) -> Version {
        Version {
            version: self.version,
            created: self.created,
            observed: self.observed,
            fetched: self.fetched,
            objects: self.objects,
            current: current == Some(self.version),
        }
    }
}

pub struct Central(Mutex<Connection>);

fn state_name(s: RunState) -> &'static str {
    match s {
        RunState::Queued => "queued",
        RunState::Running => "running",
        RunState::Done => "done",
        RunState::Unchanged => "unchanged",
        RunState::Failed => "failed",
        RunState::Rejected => "rejected",
        RunState::Cancelled => "cancelled",
    }
}

fn state(name: &str) -> RunState {
    match name {
        "queued" => RunState::Queued,
        "running" => RunState::Running,
        "done" => RunState::Done,
        "unchanged" => RunState::Unchanged,
        "rejected" => RunState::Rejected,
        "cancelled" => RunState::Cancelled,
        _ => RunState::Failed,
    }
}

fn int(r: &Row, i: usize) -> rusqlite::Result<u64> {
    Ok(r.get::<_, i64>(i)? as u64)
}

fn opt(r: &Row, i: usize) -> rusqlite::Result<Option<u64>> {
    Ok(r.get::<_, Option<i64>>(i)?.map(|v| v as u64))
}

impl Central {
    pub fn open(path: &Path, now: i64) -> anyhow::Result<Self> {
        let c = prepare(path, STEPS)?;
        c.pragma_update(None, "foreign_keys", true)?;
        // A removed key must not linger in the file.
        c.pragma_update(None, "secure_delete", true)?;
        let cut: Vec<(String, i64)> = c
            .prepare("SELECT source, id FROM runs WHERE state = 'running'")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (source, run) in cut {
            cut_short(&c, &source, run, now)?;
        }
        c.execute(
            "UPDATE runs SET state = 'failed', error = 'interrupted', finished = ?1
             WHERE state IN ('queued', 'running')",
            [now],
        )?;
        Ok(Self(Mutex::new(c)))
    }

    pub fn write<T>(&self, f: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        let mut c = lock(&self.0);
        let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let out = f(&tx)?;
        tx.commit()?;
        Ok(out)
    }

    pub fn read<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        f(&lock(&self.0))
    }
}

/// Seconds before a run that the stop of the program cut short is made again.
/// Not at once: a program that keeps restarting must not flood the source.
const AGAIN: i64 = 600;

/// The program stopped in the middle of a run: that request does not count, or
/// the source would wait for its whole period with nothing to show.
pub fn cut_short(c: &Connection, id: &str, run: i64, now: i64) -> rusqlite::Result<()> {
    c.execute(
        "UPDATE sources SET not_before = ?3, attempted =
             (SELECT max(started) FROM runs WHERE source = ?1 AND id < ?2
              AND state NOT IN ('cancelled', 'queued', 'running') AND error IS NOT 'interrupted')
         WHERE id = ?1",
        rusqlite::params![id, run, now.saturating_add(AGAIN)],
    )?;
    Ok(())
}

pub fn ensure(c: &Connection, id: &str) -> Result<()> {
    c.prepare_cached("INSERT OR IGNORE INTO sources (id, origin) VALUES (?1, 'builtin')")?
        .execute([id])?;
    Ok(())
}

pub fn source(c: &Connection, id: &str) -> Result<Option<Source>> {
    Ok(c.prepare_cached(
        "SELECT definition, origin, enabled, every, key, current, attempted, failures, not_before,
             validators, area, resized, wish FROM sources WHERE id = ?1",
    )?
    .query_row([id], |r| {
        Ok(Source {
            definition: r.get(0)?,
            origin: r.get(1)?,
            enabled: r.get(2)?,
            every: opt(r, 3)?,
            key: r.get(4)?,
            current: opt(r, 5)?,
            attempted: r.get(6)?,
            failures: r.get(7)?,
            not_before: r.get(8)?,
            validators: r.get(9)?,
            area: r
                .get::<_, Option<String>>(10)?
                .and_then(|a| serde_json::from_str(&a).ok()),
            resized: r.get(11)?,
            wish: r
                .get::<_, Option<String>>(12)?
                .and_then(|w| serde_json::from_str(&w).ok())
                .unwrap_or_default(),
        })
    })
    .optional()?)
}

pub fn ids(c: &Connection) -> Result<Vec<String>> {
    let mut q = c.prepare_cached("SELECT id FROM sources ORDER BY id")?;
    let rows = q.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn stored(r: &Row) -> rusqlite::Result<Stored> {
    Ok(Stored {
        version: int(r, 0)?,
        created: r.get(1)?,
        observed: r.get(2)?,
        fetched: r.get(3)?,
        objects: int(r, 4)?,
        digest: r.get(5)?,
        local: r.get::<_, String>(6)? != "network",
        area: r.get(7)?,
        view: r
            .get::<_, Option<String>>(8)?
            .and_then(|v| serde_json::from_str(&v).ok()),
    })
}

/// The newest first.
pub fn versions(c: &Connection, id: &str) -> Result<Vec<Stored>> {
    let mut q = c.prepare_cached(
        "SELECT version, created, observed, fetched, objects, digest, cause, area, view FROM versions
         WHERE source = ?1 ORDER BY version DESC",
    )?;
    let rows = q.query_map([id], stored)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn version(c: &Connection, id: &str, v: u64) -> Result<Option<Stored>> {
    Ok(c.prepare_cached(
        "SELECT version, created, observed, fetched, objects, digest, cause, area, view FROM versions
         WHERE source = ?1 AND version = ?2",
    )?
    .query_row(params![id, v as i64], stored)
    .optional()?)
}

pub fn current(c: &Connection, id: &str) -> Result<Option<Stored>> {
    match source(c, id)?.and_then(|s| s.current) {
        Some(v) => version(c, id, v),
        None => Ok(None),
    }
}

pub fn add_version(c: &Connection, id: &str, v: &Stored, from: From) -> Result<()> {
    c.execute(
        "INSERT INTO versions (source, version, created, observed, fetched, objects, digest, cause,
             area, view) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            id,
            v.version as i64,
            v.created,
            v.observed,
            v.fetched,
            v.objects as i64,
            v.digest,
            from.name(),
            v.area,
            v.view
                .as_ref()
                .map(serde_json::to_string)
                .transpose()
                .context("view")?
        ],
    )?;
    Ok(())
}

/// Versions the check of quality did not let in and nobody has chosen since.
pub fn rejected(c: &Connection, id: &str) -> Result<Vec<u64>> {
    let mut q = c.prepare_cached(
        "SELECT version FROM runs r WHERE source = ?1 AND state = 'rejected' AND version IS NOT NULL
             AND NOT EXISTS (SELECT 1 FROM runs l WHERE l.source = ?1 AND l.version = r.version
                 AND l.id > r.id AND l.state = 'done')",
    )?;
    let rows = q.query_map([id], |r| int(r, 0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The data was compared with the source again and is the same. Pictures of
/// today may be equal to those of yesterday: the time still moves.
pub fn touch(
    c: &Connection,
    id: &str,
    v: u64,
    fetched: i64,
    observed: Option<i64>,
    from: From,
) -> Result<()> {
    c.execute(
        "UPDATE versions SET fetched = ?3, observed = coalesce(?4, observed), cause = ?5
         WHERE source = ?1 AND version = ?2",
        params![id, v as i64, fetched, observed, from.name()],
    )?;
    Ok(())
}

/// Moves the pointer. Answers of the source no longer describe what is
/// installed unless `validators` come with it.
pub fn switch(c: &Connection, id: &str, v: Option<u64>, validators: Option<&str>) -> Result<()> {
    c.execute(
        "UPDATE sources SET current = coalesce(?2, current), validators = ?3, resized = 0 WHERE id = ?1",
        params![id, v.map(|v| v as i64), validators],
    )?;
    Ok(())
}

/// Forgets old versions; returns the oldest one left if some were forgotten.
pub fn prune(c: &Connection, id: &str, keep: u32) -> Result<Option<u64>> {
    let all = versions(c, id)?;
    let current = source(c, id)?.and_then(|s| s.current);
    let kept = |i: usize, v: u64| i < keep as usize || Some(v) == current;
    let mut oldest = None;
    let mut pruned = false;
    for (i, v) in all.iter().enumerate() {
        if kept(i, v.version) {
            oldest = Some(v.version);
        } else {
            pruned = true;
            c.execute(
                "DELETE FROM versions WHERE source = ?1 AND version = ?2",
                params![id, v.version as i64],
            )?;
        }
    }
    Ok(oldest.filter(|_| pruned))
}

pub fn add_run(c: &Connection, id: &str, cause: &str, s: RunState, now: i64) -> Result<i64> {
    c.execute(
        "INSERT INTO runs (source, state, cause, started) VALUES (?1, ?2, ?3, ?4)",
        params![id, state_name(s), cause, now],
    )?;
    let run = c.last_insert_rowid();
    c.execute(
        "DELETE FROM runs WHERE source = ?1 AND state NOT IN ('queued', 'running') AND id <=
             (SELECT id FROM runs WHERE source = ?1 ORDER BY id DESC LIMIT 1 OFFSET ?2)",
        params![id, RUNS],
    )?;
    Ok(run)
}

pub fn start_run(c: &Connection, run: i64, now: i64) -> Result<()> {
    c.execute(
        "UPDATE runs SET state = 'running', started = ?2 WHERE id = ?1",
        [run, now],
    )?;
    Ok(())
}

pub fn finish_run(c: &Connection, r: &Run) -> Result<()> {
    c.execute(
        "UPDATE runs SET state = ?2, finished = ?3, bytes = ?4, read = ?5, dropped = ?6, added = ?7,
             changed = ?8, removed = ?9, version = ?10, error = ?11 WHERE id = ?1",
        params![
            r.id,
            state_name(r.state),
            r.finished,
            r.bytes as i64,
            r.read as i64,
            serde_json::to_string(&r.dropped).context("run")?,
            r.added as i64,
            r.changed as i64,
            r.removed as i64,
            r.version.map(|v| v as i64),
            r.error
        ],
    )?;
    Ok(())
}

pub fn runs(c: &Connection, id: &str, limit: usize) -> Result<Vec<Run>> {
    let mut q = c.prepare_cached(
        "SELECT id, state, cause, started, finished, bytes, read, dropped, added, changed, removed,
             version, error FROM runs WHERE source = ?1 ORDER BY id DESC LIMIT ?2",
    )?;
    let rows = q.query_map(params![id, limit.min(10_000) as i64], |r| {
        Ok(Run {
            id: r.get(0)?,
            state: state(&r.get::<_, String>(1)?),
            cause: r.get(2)?,
            started: r.get(3)?,
            finished: r.get(4)?,
            bytes: int(r, 5)?,
            read: int(r, 6)?,
            dropped: serde_json::from_str(&r.get::<_, String>(7)?).unwrap_or_default(),
            added: int(r, 8)?,
            changed: int(r, 9)?,
            removed: int(r, 10)?,
            version: opt(r, 11)?,
            error: r.get(12)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn put_changes(r: &mut Run, c: Changes) {
    (r.added, r.changed, r.removed) = (c.added, c.changed, c.removed);
}

pub fn delete(c: &Connection, id: &str) -> Result<()> {
    match c.execute("DELETE FROM sources WHERE id = ?1", [id])? {
        0 => Err(Error::NotFound),
        _ => Ok(()),
    }
}
