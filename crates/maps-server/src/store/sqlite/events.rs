//! Rules, alerts and the settings of tracks.

use super::{SqliteStore, brief_context, changed, watch_context};
use crate::crypto::new_id;
use crate::events::store::{
    Alert, AlertState, Allowed, Applied, Brief, BriefPlan, EventStore, Found, Rule, TrackSettings,
    Watch,
};
use crate::store::{AuditEvent, Result, StoreError};
use anyhow::Context;
use dataengine::definition::Level;
use rusqlite::{Connection, OptionalExtension, Row, params};
use std::collections::{HashMap, HashSet};

const WATCH: &str = "id, author, enabled, created, updated, sealed, org";
pub(super) const ALERT: &str =
    "seq, id, watch, source, object, level, observed, event, opened, raised,
    ended, acked, acked_by";

type WatchRow = (Watch, Vec<u8>, String);

fn watch_row(r: &Row) -> rusqlite::Result<WatchRow> {
    let w = Watch {
        id: r.get(0)?,
        author: r.get(1)?,
        enabled: r.get(2)?,
        created: r.get(3)?,
        updated: r.get(4)?,
        // Put in when it is decrypted.
        rule: Rule {
            name: String::new(),
            kinds: Vec::new(),
            severity: Level::Critical,
            area: None,
        },
    };
    Ok((w, r.get(5)?, r.get(6)?))
}

fn level(n: i64) -> Level {
    let known = usize::try_from(n).ok().and_then(|n| Level::ALL.get(n));
    known.copied().unwrap_or(Level::Critical)
}

pub(super) fn json<T: serde::Serialize>(v: &T) -> Result<String> {
    Ok(serde_json::to_string(v).map_err(anyhow::Error::from)?)
}

pub(super) fn alert_row(r: &Row) -> rusqlite::Result<(Alert, String)> {
    let acked: Option<i64> = r.get(11)?;
    let by: Option<String> = r.get(12)?;
    let a = Alert {
        seq: r.get(0)?,
        id: r.get(1)?,
        watch: r.get(2)?,
        source: r.get(3)?,
        object: r.get(4)?,
        level: level(r.get(5)?),
        observed: r.get(6)?,
        event: crate::events::store::Told {
            kind: dataengine::definition::EventKind::Internal,
            at: 0,
            names: Default::default(),
            position: [0.0, 0.0],
            value: None,
        },
        opened: r.get(8)?,
        raised: r.get(9)?,
        ended: r.get(10)?,
        acked: acked.map(|t| (t, by.unwrap_or_default())),
    };
    Ok((a, r.get(7)?))
}

pub(super) fn alert((mut a, event): (Alert, String)) -> Result<Alert> {
    a.event = serde_json::from_str(&event).context("damaged alert")?;
    Ok(a)
}

/// What is known about one object under one rule.
struct Known {
    seq: i64,
    level: Level,
    observed: Option<i64>,
    ended: bool,
}

impl SqliteStore {
    fn watch_list(&self, filter: &str, org: &str) -> Result<Vec<(String, Watch)>> {
        let c = self.read();
        let sql = format!("SELECT {WATCH} FROM watches WHERE {filter} ORDER BY created, id");
        let mut s = c.prepare_cached(&sql)?;
        let rows = s.query_map([org], watch_row)?;
        rows.map(|r| {
            let (mut w, sealed, org) = r?;
            let raw = self.ring.open(&watch_context(&org, &w.id), &sealed)?;
            w.rule = serde_json::from_slice(&raw).context("damaged watch")?;
            Ok((org, w))
        })
        .collect()
    }

    fn open_plan(&self, org: &str, user: &str, sealed: &[u8]) -> Result<BriefPlan> {
        let raw = self.ring.open(&brief_context(org, user, ""), sealed)?;
        Ok(serde_json::from_slice(&raw).context("damaged plan of briefs")?)
    }

    fn seal_rule(&self, org: &str, w: &Watch) -> Result<Vec<u8>> {
        let raw = zeroize::Zeroizing::new(json(&w.rule)?);
        Ok(self.ring.seal(&watch_context(org, &w.id), raw.as_bytes())?)
    }
}

/// The latest alert of every object of a source under a rule.
fn known(tx: &Connection, watch: &str, source: &str) -> Result<HashMap<String, Known>> {
    let mut s = tx.prepare_cached(
        "SELECT object, seq, level, observed, ended IS NOT NULL FROM alerts
         WHERE watch = ?1 AND source = ?2 ORDER BY seq",
    )?;
    let rows = s.query_map([watch, source], |r| {
        let k = Known {
            seq: r.get(1)?,
            level: level(r.get(2)?),
            observed: r.get(3)?,
            ended: r.get(4)?,
        };
        Ok((r.get(0)?, k))
    })?;
    let mut out: HashMap<String, Known> = HashMap::new();
    for r in rows {
        let (object, k) = r?;
        // One that is active goes before those that are over.
        if out.get(&object).is_none_or(|old| old.ended) {
            out.insert(object, k);
        }
    }
    Ok(out)
}

impl EventStore for SqliteStore {
    fn watches(&self, org: &str) -> Result<Vec<Watch>> {
        let list = self.watch_list("org = ?1", org)?;
        Ok(list.into_iter().map(|(_, w)| w).collect())
    }

    fn watches_on(&self) -> Result<Vec<(String, Watch)>> {
        self.watch_list("enabled = 1 AND ?1 = ''", "")
    }

    fn watch_create(&self, org: &str, w: &Watch, quota: u32, e: AuditEvent) -> Result<()> {
        let sealed = self.seal_rule(org, w)?;
        self.write(|tx| {
            let n: u32 =
                tx.query_row("SELECT count(*) FROM watches WHERE org = ?1", [org], |r| {
                    r.get(0)
                })?;
            if n >= quota {
                return Err(StoreError::Quota);
            }
            tx.execute(
                "INSERT INTO watches (id, author, enabled, created, updated, sealed, org)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![w.id, w.author, w.enabled, w.created, w.updated, sealed, org],
            )?;
            self.append(tx, &e)
        })
    }

    fn watch_update(&self, org: &str, w: &Watch, e: AuditEvent) -> Result<()> {
        let sealed = self.seal_rule(org, w)?;
        self.write(|tx| {
            changed(tx.execute(
                "UPDATE watches SET enabled = ?3, updated = ?4, sealed = ?5
                 WHERE org = ?1 AND id = ?2",
                params![org, w.id, w.enabled, w.updated, sealed],
            )?)?;
            self.append(tx, &e)
        })
    }

    fn watch_delete(&self, org: &str, id: &str, e: AuditEvent) -> Result<()> {
        self.write(|tx| {
            changed(tx.execute("DELETE FROM watches WHERE org = ?1 AND id = ?2", [org, id])?)?;
            self.append(tx, &e)
        })
    }

    fn alerts(
        &self,
        org: &str,
        from: &Allowed,
        state: AlertState,
        before: Option<i64>,
        limit: u32,
    ) -> Result<Vec<Alert>> {
        let state = match state {
            AlertState::Open => "AND acked IS NULL",
            AlertState::Acknowledged => "AND acked IS NOT NULL",
            AlertState::All => "",
        };
        let c = self.read();
        let mut s = c.prepare_cached(&format!(
            "SELECT {ALERT} FROM alerts WHERE org = ?1 AND seq < ?2 {state}
             AND source IN (SELECT value FROM json_each(?3))
             AND watch NOT IN (SELECT value FROM json_each(?5)) ORDER BY seq DESC LIMIT ?4"
        ))?;
        let before = before.unwrap_or(i64::MAX);
        let rows = s.query_map(
            params![
                org,
                before,
                json(&from.sources)?,
                limit,
                json(&from.hidden)?
            ],
            alert_row,
        )?;
        rows.map(|r| alert(r?)).collect()
    }

    fn alerts_open(&self, org: &str, from: &Allowed) -> Result<u64> {
        let n: i64 = self.read().query_row(
            "SELECT count(*) FROM alerts WHERE org = ?1 AND acked IS NULL
             AND source IN (SELECT value FROM json_each(?2))
             AND watch NOT IN (SELECT value FROM json_each(?3))",
            params![org, json(&from.sources)?, json(&from.hidden)?],
            |r| r.get(0),
        )?;
        Ok(n as u64)
    }

    fn alert_ack(
        &self,
        org: &str,
        from: &Allowed,
        id: &str,
        by: &str,
        e: AuditEvent,
    ) -> Result<Alert> {
        let now = crate::store::now();
        self.write(|tx| {
            let get = || -> Result<Alert> {
                let sql = format!("SELECT {ALERT} FROM alerts WHERE org = ?1 AND id = ?2");
                let row = tx.query_row(&sql, [org, id], alert_row).optional()?;
                let a = alert(row.ok_or(StoreError::NotFound)?)?;
                (from.sources.contains(&a.source) && !from.hidden.contains(&a.watch))
                    .then_some(a)
                    .ok_or(StoreError::NotFound)
            };
            let a = get()?;
            if a.acked.is_some() {
                return Ok(a);
            }
            tx.execute(
                "UPDATE alerts SET acked = ?2, acked_by = ?3 WHERE seq = ?1",
                params![a.seq, now, by],
            )?;
            self.write_taken(tx, org, &a, by, now)?;
            self.append(tx, &e)?;
            get()
        })
    }

    fn alerts_apply(
        &self,
        org: &str,
        watch: &Watch,
        source: &str,
        found: &[Found],
        most: u64,
        now: i64,
    ) -> Result<Applied> {
        let mut out = Applied::default();
        self.write(|tx| {
            // The rule may have been changed or removed since it was read.
            let same: Option<bool> = tx
                .query_row(
                    "SELECT updated = ?3 AND enabled FROM watches WHERE org = ?1 AND id = ?2",
                    params![org, watch.id, watch.updated],
                    |r| r.get(0),
                )
                .optional()?;
            if same != Some(true) {
                return Err(StoreError::NotFound);
            }
            let known = known(tx, &watch.id, source)?;
            let mut active: u64 = tx.query_row(
                "SELECT count(*) FROM alerts WHERE watch = ?1 AND ended IS NULL",
                [&watch.id],
                |r| r.get::<_, i64>(0).map(|n| n as u64),
            )?;
            let mut over = tx.prepare_cached("UPDATE alerts SET ended = ?2 WHERE seq = ?1")?;
            let still: HashSet<&str> = found.iter().map(|f| &f.object[..]).collect();
            for (object, k) in &known {
                if !k.ended && !still.contains(&object[..]) {
                    over.execute(params![k.seq, now])?;
                    out.ended += 1;
                    active -= 1;
                }
            }
            // Never more than `most`, while there may be 100 000 found.
            let told: HashSet<(String, String)> = tx
                .prepare_cached(
                    "SELECT source, object FROM alerts
                     WHERE watch = ?1 AND source <> ?2 AND ended IS NULL",
                )?
                .query_map([&watch.id[..], source], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<_, _>>()?;
            // Nobody is told of anything until a channel is switched on.
            let tells: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM channels WHERE org = ?1 AND enabled)",
                [org],
                |r| r.get(0),
            )?;
            let mut news =
                tx.prepare_cached("INSERT INTO news (alert, raised) SELECT ?1, ?2 WHERE ?3")?;
            let mut again = tx.prepare_cached("UPDATE alerts SET ended = NULL WHERE seq = ?1")?;
            let mut raise = tx.prepare_cached(
                "UPDATE alerts SET level = ?2, observed = ?3, event = ?4, raised = ?5,
                 acked = NULL, acked_by = NULL WHERE seq = ?1",
            )?;
            let mut open = tx.prepare_cached(
                "INSERT INTO alerts (id, org, watch, source, object, level, observed, event,
                 opened) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            )?;
            for f in found {
                let k = known.get(&f.object);
                // The same report came back; another one of a station that
                // was quiet in between is a new event.
                let returns = |k: &&Known| k.ended && k.observed == f.observed;
                if let Some(k) = k.filter(|k| !k.ended || returns(k)) {
                    if k.ended {
                        if active >= most {
                            out.skipped += 1;
                            continue;
                        }
                        again.execute([k.seq])?;
                        active += 1;
                    }
                    if f.level > k.level {
                        raise.execute(params![
                            k.seq,
                            f.level as i64,
                            f.observed,
                            json(&f.event)?,
                            now
                        ])?;
                        news.execute(params![k.seq, true, tells])?;
                        out.raised += 1;
                    }
                    continue;
                }
                if !f.fresh {
                    continue;
                }
                if f.same.iter().any(|s| told.contains(s)) {
                    continue;
                }
                if active >= most {
                    out.skipped += 1;
                    continue;
                }
                open.execute(params![
                    new_id(),
                    org,
                    watch.id,
                    source,
                    f.object,
                    f.level as i64,
                    f.observed,
                    json(&f.event)?,
                    now
                ])?;
                news.execute(params![tx.last_insert_rowid(), false, tells])?;
                active += 1;
                out.opened += 1;
            }
            Ok(())
        })?;
        Ok(out)
    }

    fn alerts_forget(&self, before: i64) -> Result<u64> {
        let any: bool = self.read().query_row(
            "SELECT EXISTS (SELECT 1 FROM alerts WHERE ended < ?1)",
            [before],
            |r| r.get(0),
        )?;
        if !any {
            return Ok(0);
        }
        self.write(|tx| Ok(tx.execute("DELETE FROM alerts WHERE ended < ?1", [before])? as u64))
    }

    fn track_settings(&self, org: &str) -> Result<TrackSettings> {
        let found = self
            .read()
            .prepare_cached("SELECT enabled, days FROM track_settings WHERE org = ?1")?
            .query_row([org], |r| {
                Ok(TrackSettings {
                    enabled: r.get(0)?,
                    days: r.get(1)?,
                })
            })
            .optional()?;
        Ok(found.unwrap_or_default())
    }

    fn track_settings_all(&self) -> Result<Vec<(String, TrackSettings)>> {
        let c = self.read();
        let mut s = c.prepare_cached("SELECT org, enabled, days FROM track_settings")?;
        let rows = s.query_map([], |r| {
            let s = TrackSettings {
                enabled: r.get(1)?,
                days: r.get(2)?,
            };
            Ok((r.get(0)?, s))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn track_settings_set(&self, org: &str, s: TrackSettings, e: AuditEvent) -> Result<()> {
        self.write(|tx| {
            tx.execute(
                "INSERT OR REPLACE INTO track_settings (org, enabled, days) VALUES (?1, ?2, ?3)",
                params![org, s.enabled, s.days],
            )?;
            self.append(tx, &e)
        })
    }

    fn brief_plan(&self, org: &str, user: &str) -> Result<Option<BriefPlan>> {
        let c = self.read();
        let sql = "SELECT sealed FROM brief_plans WHERE org = ?1 AND user = ?2";
        let sealed: Option<Vec<u8>> = c.query_row(sql, [org, user], |r| r.get(0)).optional()?;
        sealed.map(|s| self.open_plan(org, user, &s)).transpose()
    }

    fn brief_plan_set(
        &self,
        org: &str,
        user: &str,
        plan: &BriefPlan,
        next: i64,
        e: AuditEvent,
    ) -> Result<()> {
        let raw = zeroize::Zeroizing::new(json(plan)?);
        let sealed = self
            .ring
            .seal(&brief_context(org, user, ""), raw.as_bytes())?;
        self.write(|tx| {
            // Not "replace": the briefs would go with the row.
            tx.execute(
                "INSERT INTO brief_plans (user, org, next, sealed) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (user) DO UPDATE SET next = ?3, sealed = ?4",
                params![user, org, next, sealed],
            )?;
            self.append(tx, &e)
        })
    }

    fn brief_plan_delete(&self, org: &str, user: &str, e: AuditEvent) -> Result<()> {
        self.write(|tx| {
            let sql = "DELETE FROM brief_plans WHERE org = ?1 AND user = ?2";
            changed(tx.execute(sql, [org, user])?)?;
            self.append(tx, &e)
        })
    }

    fn brief_plans_due(&self, now: i64) -> Result<Vec<(String, String, BriefPlan)>> {
        let c = self.read();
        let sql = "SELECT org, user, sealed FROM brief_plans WHERE next <= ?1 ORDER BY next";
        let mut s = c.prepare_cached(sql)?;
        let rows = s.query_map([now], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get(2)?))
        })?;
        rows.map(|r| {
            let (org, user, sealed): (String, String, Vec<u8>) = r?;
            let plan = self.open_plan(&org, &user, &sealed)?;
            Ok((org, user, plan))
        })
        .collect()
    }

    fn brief_done(&self, org: &str, user: &str, next: i64, b: Option<&Brief>) -> Result<()> {
        let sealed = b
            .map(|b| {
                let raw = zeroize::Zeroizing::new(json(&b.body)?);
                let context = brief_context(org, user, &b.day);
                Ok::<_, StoreError>((b, self.ring.seal(&context, raw.as_bytes())?))
            })
            .transpose()?;
        self.write(|tx| {
            let sql = "UPDATE brief_plans SET next = ?3 WHERE org = ?1 AND user = ?2";
            let there = tx.execute(sql, params![org, user, next])? > 0;
            if let Some((b, sealed)) = sealed.filter(|_| there) {
                tx.execute(
                    "INSERT OR REPLACE INTO briefs (user, org, day, created, sealed)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![user, org, b.day, b.created, sealed],
                )?;
            }
            Ok(())
        })
    }

    fn briefs(&self, org: &str, user: &str) -> Result<Vec<(String, i64)>> {
        let c = self.read();
        let sql = "SELECT day, created FROM briefs WHERE org = ?1 AND user = ?2 ORDER BY day DESC";
        let mut s = c.prepare_cached(sql)?;
        let rows = s.query_map([org, user], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    fn brief(&self, org: &str, user: &str, day: &str) -> Result<Brief> {
        let c = self.read();
        let sql = "SELECT created, sealed FROM briefs WHERE org = ?1 AND user = ?2 AND day = ?3";
        let found: Option<(i64, Vec<u8>)> = c
            .query_row(sql, [org, user, day], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let (created, sealed) = found.ok_or(StoreError::NotFound)?;
        let raw = self.ring.open(&brief_context(org, user, day), &sealed)?;
        Ok(Brief {
            day: day.to_owned(),
            created,
            body: serde_json::from_slice(&raw).context("damaged brief")?,
        })
    }

    fn briefs_forget(&self, before: i64) -> Result<()> {
        let any: bool = self.read().query_row(
            "SELECT EXISTS (SELECT 1 FROM briefs WHERE created < ?1)",
            [before],
            |r| r.get(0),
        )?;
        if !any {
            return Ok(());
        }
        self.write(|tx| {
            tx.execute("DELETE FROM briefs WHERE created < ?1", [before])?;
            Ok(())
        })
    }
}
