//! Links for a customer who waits for a vehicle: when it comes, and nothing
//! else. A link knows one trip of one device, ends by itself, and only the
//! hash of its secret is kept.

use super::{DEVICE, Fix};
use super::{Db, Device, Reader, Result, StoreError, fix, raw};
use crate::crypto::{new_id, new_token, token_hash};
use anyhow::Context;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

/// Metres from the goal that count as being there.
const THERE: f64 = 150.0;
/// Links of one organization that are in force.
const QUOTA: u32 = 500;
/// The link tells of the arrival for so long, seconds.
const AFTER: i64 = 3600;
/// Points looked at in one question; the rest is for the next one.
const LOOK: u32 = 20_000;

pub const MIGRATION: &str = "
CREATE TABLE arrivals (
    id TEXT PRIMARY KEY,
    hash BLOB NOT NULL UNIQUE,
    device INTEGER NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
    author TEXT,
    created INTEGER NOT NULL,
    expires INTEGER NOT NULL,
    seen INTEGER NOT NULL,
    arrived INTEGER,
    sealed BLOB NOT NULL) STRICT;
CREATE INDEX arrivals_device ON arrivals(device);
";

/// Where the vehicle is awaited; kept sealed with the key of the device.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Goal {
    pub position: [f64; 2],
    pub name: String,
    pub profile: routing::Profile,
    pub dataset: Option<String>,
}

pub struct Link {
    pub id: String,
    pub device: Device,
    pub author: Option<String>,
    pub created: i64,
    pub expires: i64,
    /// Milliseconds.
    pub arrived: Option<i64>,
    pub goal: Goal,
}

/// What a customer's question is answered from.
pub struct Trip {
    pub id: String,
    pub org: String,
    pub expires: i64,
    pub arrived: Option<i64>,
    pub goal: Goal,
    /// The last point since the link was made; none after the arrival.
    pub last: Option<Fix>,
}

fn metres(a: [f64; 2], b: [f64; 2]) -> f64 {
    let c = |p: [f64; 2]| geocore::Coord::from_degrees(p[0], p[1]);
    geocore::geodesy::distance(c(a), c(b))
}

impl Db {
    /// The id of the link and its secret, which is told once.
    pub fn link_add(
        &self,
        org: &str,
        who: &Reader,
        device: &str,
        author: Option<&str>,
        goal: &Goal,
        (now, expires): (i64, i64),
    ) -> Result<(String, String)> {
        self.write(|tx| {
            tx.execute("DELETE FROM arrivals WHERE expires <= ?1", [now])?;
            let (d, key) = self.visible(tx, org, who, device)?;
            let n: u32 = tx.query_row(
                "SELECT count(*) FROM arrivals a JOIN devices d ON d.id = a.device
                 WHERE d.org = ?1",
                [org],
                |r| r.get(0),
            )?;
            if n >= QUOTA {
                return Err(StoreError::Quota);
            }
            let (id, token) = (new_id(), new_token());
            let plain = super::json(goal)?;
            let sealed = key.seal(id.as_bytes(), plain.as_bytes())?;
            tx.execute(
                "INSERT INTO arrivals (id, hash, device, author, created, expires, seen, sealed)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    id,
                    &token_hash(&token)[..],
                    d.row,
                    author,
                    now,
                    expires,
                    now * 1000,
                    sealed
                ],
            )?;
            Ok((id, token))
        })
    }

    /// Those of devices that `who` may see, the newest first.
    pub fn links(&self, org: &str, who: &Reader, now: i64) -> Result<Vec<Link>> {
        let all = self.all(org, who)?;
        let c = self.read();
        let mut s = c.prepare_cached(
            "SELECT id, author, created, expires, arrived, sealed FROM arrivals
             WHERE device = ?1 AND expires > ?2",
        )?;
        let mut out = Vec::new();
        for (d, key) in all {
            let mut rows = s.query(params![d.row, now])?;
            while let Some(r) = rows.next()? {
                let id: String = r.get(0)?;
                let plain = key.open(id.as_bytes(), &r.get::<_, Vec<u8>>(5)?)?;
                out.push(Link {
                    goal: serde_json::from_slice(&plain).context("damaged link")?,
                    id,
                    device: d.clone(),
                    author: r.get(1)?,
                    created: r.get(2)?,
                    expires: r.get(3)?,
                    arrived: r.get(4)?,
                });
            }
        }
        out.sort_by(|a, b| b.created.cmp(&a.created).then(a.id.cmp(&b.id)));
        Ok(out)
    }

    /// Takes the link back; the device it was of.
    pub fn link_end(&self, org: &str, who: &Reader, id: &str) -> Result<String> {
        self.write(|tx| {
            let device: Option<String> = tx
                .query_row(
                    "SELECT d.device FROM arrivals a JOIN devices d ON d.id = a.device
                     WHERE a.id = ?1 AND d.org = ?2 AND d.key <> x''",
                    [id, org],
                    |r| r.get(0),
                )
                .optional()?;
            let device = device.ok_or(StoreError::NotFound)?;
            self.visible(tx, org, who, &device)?;
            tx.execute("DELETE FROM arrivals WHERE id = ?1", [id])?;
            Ok(device)
        })
    }

    /// The trip of a secret. Looks through what the device has sent since the
    /// last question: once it was there, the link tells nothing newer.
    pub fn link_open(&self, token: &str, now: i64) -> Result<Trip> {
        let hash = token_hash(token);
        self.write(|tx| {
            let sql = format!(
                "SELECT {DEVICE}, d.org, a.id, a.expires, a.seen, a.arrived, a.sealed
                 FROM arrivals a JOIN devices d ON d.id = a.device
                 WHERE a.hash = ?1 AND a.expires > ?2 AND d.key <> x''"
            );
            let found = tx
                .prepare_cached(&sql)?
                .query_row(params![&hash[..], now], |r| {
                    let rest: (String, String, i64, i64, Option<i64>, Vec<u8>) = (
                        r.get(7)?,
                        r.get(8)?,
                        r.get(9)?,
                        r.get(10)?,
                        r.get(11)?,
                        r.get(12)?,
                    );
                    Ok((raw(r)?, rest))
                })
                .optional()?;
            let (device, (org, id, mut expires, seen, mut arrived, sealed)) =
                found.ok_or(StoreError::NotFound)?;
            let (d, key) = self.unseal(&org, device)?;
            let plain = key.open(id.as_bytes(), &sealed)?;
            let goal: Goal = serde_json::from_slice(&plain).context("damaged link")?;
            let mut last = None;
            if arrived.is_none() {
                let mut s = tx.prepare_cached(
                    "SELECT at, sealed FROM points WHERE device = ?1 AND at >= ?2
                     ORDER BY at LIMIT ?3",
                )?;
                let mut rows = s.query(params![d.row, seen, LOOK])?;
                while let Some(r) = rows.next()? {
                    let at = r.get(0)?;
                    let f = fix(&key, at, r.get_ref(1)?.as_blob().unwrap_or_default())?;
                    if metres(f.position, goal.position) <= THERE {
                        arrived = Some(at);
                        expires = expires.min(now + AFTER);
                        break;
                    }
                    last = Some(f);
                }
                let looked = arrived.or(last.as_ref().map(|f| f.at)).unwrap_or(seen);
                tx.execute(
                    "UPDATE arrivals SET seen = ?2, arrived = ?3, expires = ?4 WHERE id = ?1",
                    params![id, looked, arrived, expires],
                )?;
            }
            Ok(Trip {
                id,
                org,
                expires,
                arrived,
                goal,
                last: last.filter(|_| arrived.is_none()),
            })
        })
    }
}
