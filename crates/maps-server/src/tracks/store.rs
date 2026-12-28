//! `tracks.db`: devices and their positions, apart from the database of the
//! server because it grows and shrinks by itself.
//!
//! A position is encrypted with the key of its device, which is kept sealed
//! with the keys of the server: without it the positions of a deleted device
//! are gone, whatever is left on the disk.

pub mod links;

use super::filter::{self, Fix, Rejected};
use crate::crypto::{DataKey, Keyring};
use crate::store::{
    LayerAccess, Reader, Result, Role, StoreError, access_or_owner, create_private,
};
use anyhow::{Context, bail};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, Transaction, params};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

const MIGRATIONS: &[&str] = &[
    "
CREATE TABLE devices (
    id INTEGER PRIMARY KEY,
    org TEXT NOT NULL,
    device TEXT NOT NULL,
    name BLOB,
    access TEXT NOT NULL,
    key BLOB NOT NULL,
    created INTEGER NOT NULL,
    UNIQUE (org, device)) STRICT;
CREATE TABLE points (
    device INTEGER NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
    at INTEGER NOT NULL,
    sealed BLOB NOT NULL,
    PRIMARY KEY (device, at)) STRICT, WITHOUT ROWID;
",
    links::MIGRATION,
];

const READERS: usize = 2;
/// Points deleted in one transaction: writers wait for no more than this.
const BATCH: u32 = 20_000;

#[derive(Clone, Debug)]
pub struct Device {
    row: i64,
    pub id: String,
    pub name: Option<String>,
    pub access: LayerAccess,
    pub created: i64,
    /// Time of the last point, milliseconds.
    pub last: Option<i64>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Put {
    pub accepted: u64,
    pub rejected: Rejected,
    /// The device was not known before.
    pub created: bool,
}

pub struct Db {
    writer: Mutex<Connection>,
    readers: Vec<Mutex<Connection>>,
    next: AtomicUsize,
    ring: Keyring,
}

struct Raw {
    device: Device,
    name: Option<Vec<u8>>,
    key: Vec<u8>,
}

const DEVICE: &str = "d.id, d.device, d.name, d.access, d.key, d.created,
    (SELECT max(at) FROM points p WHERE p.device = d.id)";

fn raw(r: &Row) -> rusqlite::Result<Raw> {
    Ok(Raw {
        device: Device {
            row: r.get(0)?,
            id: r.get(1)?,
            name: None,
            access: access_or_owner(&r.get::<_, String>(3)?),
            created: r.get(5)?,
            last: r.get(6)?,
        },
        name: r.get(2)?,
        key: r.get(4)?,
    })
}

fn connect(path: &Path) -> anyhow::Result<Connection> {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let c = Connection::open_with_flags(path, flags)?;
    c.busy_timeout(Duration::from_secs(5))?;
    c.pragma_update(None, "foreign_keys", true)?;
    // A power cut may take the last moments, never the file: points come by
    // the thousand, and a commit of each request must not wait for the disk.
    c.pragma_update(None, "synchronous", "NORMAL")?;
    c.pragma_update(None, "secure_delete", true)?;
    c.pragma_update(None, "trusted_schema", false)?;
    Ok(c)
}

fn lock(m: &Mutex<Connection>) -> MutexGuard<'_, Connection> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn context(org: &str, device: &str) -> String {
    format!("tracks/{org}/{device}/key")
}

const NAME: &[u8] = b"name";

/// 1e-7 of a degree is a centimetre.
fn pack(f: &Fix) -> [u8; 16] {
    let degree = |v: f64| ((v * 1e7).round() as i32).to_le_bytes();
    let small = |v: Option<f64>| v.map_or(f32::NAN, |v| v as f32).to_le_bytes();
    let mut out = [0; 16];
    out[..4].copy_from_slice(&degree(f.position[0]));
    out[4..8].copy_from_slice(&degree(f.position[1]));
    out[8..12].copy_from_slice(&small(f.speed));
    out[12..].copy_from_slice(&small(f.heading));
    out
}

fn unpack(at: i64, b: &[u8]) -> anyhow::Result<Fix> {
    let b: &[u8; 16] = b.try_into().context("damaged point")?;
    let part = |i: usize| [b[i], b[i + 1], b[i + 2], b[i + 3]];
    let degree = |i| f64::from(i32::from_le_bytes(part(i))) / 1e7;
    let small = |i| {
        let v = f32::from_le_bytes(part(i));
        // As it was sent, not with the digits of another type.
        (!v.is_nan()).then(|| (f64::from(v) * 100.0).round() / 100.0)
    };
    Ok(Fix {
        at,
        position: [degree(0), degree(4)],
        speed: small(8),
        heading: small(12),
    })
}

fn fix(key: &DataKey, at: i64, sealed: &[u8]) -> anyhow::Result<Fix> {
    unpack(at, &key.open(&at.to_le_bytes(), sealed)?)
}

fn json<T: serde::Serialize>(v: &T) -> Result<String> {
    Ok(serde_json::to_string(v).map_err(anyhow::Error::from)?)
}

impl Db {
    pub fn open(path: &Path, ring: Keyring) -> anyhow::Result<Self> {
        if !path.exists() {
            create_private(path)?;
        }
        let mut c = connect(path)?;
        c.pragma_update(None, "journal_mode", "WAL")?;
        let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let have: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        let want = MIGRATIONS.len() as i64;
        if have > want {
            bail!("the tracks are from a newer server (schema {have}, this one knows {want})");
        }
        for step in &MIGRATIONS[have.max(0) as usize..] {
            tx.execute_batch(step)?;
        }
        tx.pragma_update(None, "user_version", want)?;
        tx.commit()?;
        let readers = (0..READERS).map(|_| {
            let c = connect(path)?;
            c.pragma_update(None, "query_only", true)?;
            Ok(Mutex::new(c))
        });
        Ok(Self {
            readers: readers.collect::<anyhow::Result<_>>()?,
            writer: Mutex::new(c),
            next: AtomicUsize::new(0),
            ring,
        })
    }

    fn read(&self) -> MutexGuard<'_, Connection> {
        let start = self.next.fetch_add(1, Ordering::Relaxed);
        let free = (0..READERS).find_map(|i| self.readers[(start + i) % READERS].try_lock().ok());
        free.unwrap_or_else(|| lock(&self.readers[start % READERS]))
    }

    fn write<T>(&self, f: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        let mut c = lock(&self.writer);
        let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let out = f(&tx)?;
        tx.commit()?;
        Ok(out)
    }

    fn unseal(&self, org: &str, r: Raw) -> Result<(Device, DataKey)> {
        let mut d = r.device;
        let key = DataKey::new(&self.ring.open(&context(org, &d.id), &r.key)?)?;
        if let Some(n) = r.name {
            let n = String::from_utf8(key.open(NAME, &n)?);
            d.name = Some(n.map_err(|_| anyhow::anyhow!("damaged name of a device"))?);
        }
        Ok((d, key))
    }

    fn find(&self, c: &Connection, org: &str, id: &str) -> Result<Option<(Device, DataKey)>> {
        let sql = format!(
            "SELECT {DEVICE} FROM devices d WHERE d.org = ?1 AND d.device = ?2
             AND d.key <> x''"
        );
        let found = c.prepare_cached(&sql)?.query_row([org, id], raw);
        found.optional()?.map(|r| self.unseal(org, r)).transpose()
    }

    /// The device when `who` may see it.
    fn visible(
        &self,
        c: &Connection,
        org: &str,
        who: &Reader,
        id: &str,
    ) -> Result<(Device, DataKey)> {
        let found = self.find(c, org, id)?;
        found
            .filter(|(d, _)| d.access.allows(who))
            .ok_or(StoreError::NotFound)
    }

    /// Stores what is believed of `points`. A new device is made for the
    /// first points that are.
    pub fn put(
        &self,
        org: &str,
        device: &str,
        points: Vec<Fix>,
        now: i64,
        oldest: i64,
        quota: u32,
    ) -> Result<Put> {
        self.write(|tx| {
            let mut out = Put::default();
            let found = self.find(tx, org, device)?;
            let mut known = BTreeMap::new();
            if let (Some((d, key)), Some((from, to))) = (&found, filter::around(&points)) {
                let mut s = tx.prepare_cached(
                    "SELECT at, sealed FROM points WHERE device = ?1 AND at BETWEEN ?2 AND ?3",
                )?;
                let mut rows = s.query([d.row, from, to])?;
                while let Some(r) = rows.next()? {
                    let at = r.get(0)?;
                    known.insert(
                        at,
                        fix(key, at, r.get_ref(1)?.as_blob().unwrap_or_default())?,
                    );
                }
            }
            let points = filter::accept(points, &known, now, oldest, &mut out.rejected);
            if points.is_empty() {
                return Ok(out);
            }
            let (row, key) = match found {
                Some((d, key)) => (d.row, key),
                None => {
                    let n: u32 = tx
                        .prepare_cached("SELECT count(*) FROM devices WHERE org = ?1")?
                        .query_row([org], |r| r.get(0))?;
                    if n >= quota {
                        return Err(StoreError::Quota);
                    }
                    let raw = DataKey::random();
                    let sealed = self.ring.seal(&context(org, device), raw.as_slice())?;
                    tx.prepare_cached(
                        "INSERT INTO devices (org, device, access, key, created)
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                    )?
                    .execute(params![
                        org,
                        device,
                        json(&NEW_DEVICE)?,
                        sealed,
                        now / 1000
                    ])?;
                    out.created = true;
                    (tx.last_insert_rowid(), DataKey::new(raw.as_slice())?)
                }
            };
            let mut s =
                tx.prepare_cached("INSERT INTO points (device, at, sealed) VALUES (?1, ?2, ?3)")?;
            for p in &points {
                let sealed = key.seal(&p.at.to_le_bytes(), &pack(p))?;
                s.execute(params![row, p.at, sealed])?;
            }
            out.accepted = points.len() as u64;
            Ok(out)
        })
    }

    /// Those `who` may see, in the order of their ids.
    pub fn devices(&self, org: &str, who: &Reader) -> Result<Vec<Device>> {
        Ok(self.all(org, who)?.into_iter().map(|(d, _)| d).collect())
    }

    fn all(&self, org: &str, who: &Reader) -> Result<Vec<(Device, DataKey)>> {
        let rows = {
            let c = self.read();
            let sql = format!(
                "SELECT {DEVICE} FROM devices d WHERE d.org = ?1 AND d.key <> x''
                 ORDER BY d.device"
            );
            let mut s = c.prepare_cached(&sql)?;
            s.query_map([org], raw)?.collect::<Result<Vec<_>, _>>()?
        };
        let seen = rows.into_iter().filter(|r| r.device.access.allows(who));
        seen.map(|r| self.unseal(org, r)).collect()
    }

    /// The last point of every device that is not older than `oldest`.
    pub fn latest(&self, org: &str, who: &Reader, oldest: i64) -> Result<Vec<(Device, Fix)>> {
        let all = self.all(org, who)?;
        let c = self.read();
        let mut s = c.prepare_cached(
            "SELECT at, sealed FROM points WHERE device = ?1 AND at >= ?2 ORDER BY at DESC LIMIT 1",
        )?;
        let mut out = Vec::new();
        for (d, key) in all {
            let found = s.query_row([d.row, oldest], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?))
            });
            if let Some((at, sealed)) = found.optional()? {
                out.push((d, fix(&key, at, &sealed)?));
            }
        }
        Ok(out)
    }

    pub fn device(&self, org: &str, who: &Reader, id: &str) -> Result<Device> {
        Ok(self.visible(&self.read(), org, who, id)?.0)
    }

    /// Points from `from` up to `to`, at most `limit`, and where to go on.
    /// With `step` only the first of every so many milliseconds.
    pub fn track(
        &self,
        org: &str,
        who: &Reader,
        id: &str,
        (from, to): (i64, i64),
        step: i64,
        limit: usize,
    ) -> Result<(Device, Vec<Fix>, Option<i64>)> {
        let c = self.read();
        let (d, key) = self.visible(&c, org, who, id)?;
        // Steps are fixed to the clock, so that pages fit together. `CROSS JOIN`
        // keeps the order: the other way round every point groups them all again.
        let mut s = c.prepare_cached(match step {
            0 => {
                "SELECT at, sealed FROM points WHERE device = ?1 AND at BETWEEN ?2 AND ?3
                 ORDER BY at LIMIT ?4 + 0 * ?5"
            }
            _ => {
                "SELECT p.at, p.sealed FROM (SELECT min(at) AS first FROM points
                 WHERE device = ?1 AND at BETWEEN ?2 AND ?3 GROUP BY at / ?5 ORDER BY 1 LIMIT ?4)
                 CROSS JOIN points p ON p.device = ?1 AND p.at = first ORDER BY p.at"
            }
        })?;
        let mut rows = s.query(params![d.row, from, to, limit as i64 + 1, step])?;
        let mut out = Vec::new();
        let mut next = None;
        while let Some(r) = rows.next()? {
            let at = r.get(0)?;
            if out.len() == limit {
                next = Some(at);
                break;
            }
            out.push(fix(&key, at, r.get_ref(1)?.as_blob().unwrap_or_default())?);
        }
        Ok((d, out, next))
    }

    /// `name`: `Some(None)` takes it away.
    pub fn edit(
        &self,
        org: &str,
        who: &Reader,
        id: &str,
        name: Option<Option<&str>>,
        access: Option<&LayerAccess>,
    ) -> Result<Device> {
        self.write(|tx| {
            let (d, key) = self.visible(tx, org, who, id)?;
            if let Some(n) = name {
                let sealed = n.map(|n| key.seal(NAME, n.as_bytes())).transpose()?;
                tx.execute(
                    "UPDATE devices SET name = ?2 WHERE id = ?1",
                    params![d.row, sealed],
                )?;
            }
            if let Some(a) = access {
                tx.execute(
                    "UPDATE devices SET access = ?2 WHERE id = ?1",
                    params![d.row, json(a)?],
                )?;
            }
            let found = self.find(tx, org, id)?;
            Ok(found.ok_or(StoreError::NotFound)?.0)
        })
    }

    /// The device, its key and all it has sent.
    pub fn erase(&self, org: &str, who: &Reader, id: &str) -> Result<()> {
        let row = self.device(org, who, id)?.row;
        // Without its key nothing of it can be read, and its id is free. Then
        // the points, in parts, so that other devices do not wait.
        self.write(|tx| {
            tx.execute(
                "UPDATE devices SET key = x'', name = NULL, device = ' ' || id WHERE id = ?1",
                [row],
            )?;
            Ok(())
        })?;
        self.finish(row)?;
        self.fold()
    }

    fn finish(&self, row: i64) -> Result<()> {
        self.drop_points(row, i64::MAX)?;
        self.write(|tx| {
            tx.execute("DELETE FROM devices WHERE id = ?1", [row])?;
            Ok(())
        })
    }

    fn drop_points(&self, row: i64, before: i64) -> Result<u64> {
        let mut all = 0;
        loop {
            let n = self.write(|tx| {
                Ok(tx
                    .prepare_cached(
                        "DELETE FROM points WHERE device = ?1 AND at < ?2 AND at IN
                         (SELECT at FROM points WHERE device = ?1 AND at < ?2 ORDER BY at LIMIT ?3)",
                    )?
                    .execute(params![row, before, BATCH])?)
            })?;
            all += n as u64;
            if n < BATCH as usize {
                return Ok(all);
            }
        }
    }

    /// Puts the write-ahead log into the file: the old pages go.
    fn fold(&self) -> Result<()> {
        let c = lock(&self.writer);
        // Busy with a reader: the next one does it.
        c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        Ok(())
    }

    pub fn orgs(&self) -> Result<Vec<String>> {
        let c = self.read();
        let mut s = c.prepare_cached("SELECT DISTINCT org FROM devices")?;
        Ok(s.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?)
    }

    /// Deletes points before `oldest`; the devices stay. Also ends deletions
    /// that were interrupted.
    pub fn forget(&self, org: &str, oldest: i64) -> Result<u64> {
        let gone: Vec<i64> = {
            let c = self.read();
            let mut s = c.prepare_cached("SELECT id FROM devices WHERE org = ?1 AND key = x''")?;
            s.query_map([org], |r| r.get(0))?
                .collect::<Result<_, _>>()?
        };
        for row in gone {
            self.finish(row)?;
        }
        let rows: Vec<i64> = {
            let c = self.read();
            let mut s = c.prepare_cached(
                "SELECT id FROM devices d WHERE org = ?1 AND EXISTS
                 (SELECT 1 FROM points WHERE device = d.id AND at < ?2)",
            )?;
            s.query_map(params![org, oldest], |r| r.get(0))?
                .collect::<Result<_, _>>()?
        };
        let mut n = 0;
        for row in &rows {
            n += self.drop_points(*row, oldest)?;
        }
        if n > 0 {
            self.fold()?;
        }
        Ok(n)
    }
}

/// Seals the keys of devices with the active key of `ring`; the positions
/// stay as they are. The server must be stopped.
pub fn reseal(path: &Path, ring: Keyring) -> anyhow::Result<u64> {
    if !path.exists() {
        return Ok(0);
    }
    let db = Db::open(path, ring)?;
    let n = db.write(|tx| {
        let all: Vec<(i64, String, String, Vec<u8>)> = tx
            .prepare("SELECT id, org, device, key FROM devices")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<Result<_, _>>()?;
        for (row, org, device, old) in &all {
            // A deletion that was interrupted: there is nothing to keep.
            if old.is_empty() {
                continue;
            }
            let context = context(org, device);
            let new = db.ring.seal(&context, &db.ring.open(&context, old)?)?;
            tx.execute(
                "UPDATE devices SET key = ?2 WHERE id = ?1",
                params![row, new],
            )?;
        }
        Ok(all.len() as u64)
    })?;
    db.fold()?;
    Ok(n)
}

/// Who sees a device nobody has opened yet: where people are is personal, so
/// an administrator decides who else does.
pub const NEW_DEVICE: LayerAccess = LayerAccess {
    role: Role::Admin,
    users: None,
};

/// For the server itself.
pub const EVERYTHING: Reader = Reader {
    role: Role::Owner,
    user: None,
};
