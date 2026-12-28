//! The journal of those on duty, and drills.

use super::events::{ALERT, alert, alert_row, json};
use super::{SqliteStore, drill_context, journal_context};
use crate::crypto::new_id;
use crate::events::store::{Alert, Allowed};
use crate::outbox::duty::{Deed, Drill, DutyStore, Entry, Page};
use crate::store::{AuditEvent, Result, StoreError};
use anyhow::Context;
use rusqlite::{OptionalExtension, Row, Transaction, params};

fn deed(n: i64) -> Deed {
    Deed::ALL.get(n as usize).copied().unwrap_or(Deed::Note)
}

type Raw<T> = (T, Vec<u8>);

fn entry_row(r: &Row) -> rusqlite::Result<Raw<Entry>> {
    let e = Entry {
        seq: r.get(0)?,
        id: r.get(1)?,
        at: r.get(2)?,
        by: r.get(3)?,
        deed: deed(r.get(4)?),
        alert: r.get(5)?,
        drill: r.get(6)?,
        page: Page::default(),
    };
    Ok((e, r.get(7)?))
}

const DRILL: &str = "id, started, author, ended, sealed";
type RawDrill = (String, i64, String, Option<i64>, Vec<u8>);
fn drill_row(r: &Row) -> rusqlite::Result<RawDrill> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
}

impl SqliteStore {
    fn drill(&self, org: &str, (id, started, by, ended, sealed): RawDrill) -> Result<Drill> {
        let raw = self.ring.open(&drill_context(org, &id), &sealed)?;
        let scene = serde_json::from_slice(&raw).context("damaged drill")?;
        Ok(Drill {
            id,
            started,
            by,
            ended,
            scene,
        })
    }

    /// `of`: source and rule of the alert, by which it is decided who sees it.
    fn write_down(
        &self,
        tx: &Transaction,
        org: &str,
        e: &Entry,
        of: Option<(&str, &str)>,
    ) -> Result<()> {
        let sealed = self
            .ring
            .seal(&journal_context(org, &e.id), json(&e.page)?.as_bytes())?;
        tx.prepare_cached(
            "INSERT INTO journal (id, org, at, author, deed, alert, drill, source, watch, sealed)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        )?
        .execute(params![
            e.id,
            org,
            e.at,
            e.by,
            e.deed as i64,
            e.alert,
            e.drill,
            of.map(|o| o.0),
            of.map(|o| o.1),
            sealed
        ])?;
        Ok(())
    }

    /// Together with the acknowledgement itself.
    pub(super) fn write_taken(
        &self,
        tx: &Transaction,
        org: &str,
        a: &Alert,
        by: &str,
        now: i64,
    ) -> Result<()> {
        let e = Entry {
            seq: 0,
            id: new_id(),
            at: now,
            by: by.to_owned(),
            deed: Deed::Acknowledged,
            alert: Some(a.id.clone()),
            drill: None,
            page: Page {
                event: Some(a.event.clone()),
                ..Page::default()
            },
        };
        self.write_down(tx, org, &e, Some((&a.source, &a.watch)))
    }

    fn write_drill(
        &self,
        tx: &Transaction,
        org: &str,
        d: &Drill,
        (deed, at, by): (Deed, i64, &str),
    ) -> Result<()> {
        let e = Entry {
            seq: 0,
            id: new_id(),
            at,
            by: by.to_owned(),
            deed,
            alert: None,
            drill: Some(d.id.clone()),
            page: Page {
                drill: Some(d.scene.name.clone()),
                ..Page::default()
            },
        };
        self.write_down(tx, org, &e, None)
    }
}

impl DutyStore for SqliteStore {
    fn journal(
        &self,
        org: &str,
        from: &Allowed,
        about: Option<&str>,
        before: Option<i64>,
        limit: u32,
    ) -> Result<Vec<Entry>> {
        let c = self.read();
        let mut s = c.prepare_cached(
            "SELECT seq, id, at, author, deed, alert, drill, sealed FROM journal
             WHERE org = ?1 AND seq < ?2 AND (?6 IS NULL OR alert = ?6 OR drill = ?6)
             AND (alert IS NULL OR (source IN (SELECT value FROM json_each(?3))
                AND watch NOT IN (SELECT value FROM json_each(?4))))
             ORDER BY seq DESC LIMIT ?5",
        )?;
        let (sources, hidden) = (json(&from.sources)?, json(&from.hidden)?);
        let before = before.unwrap_or(i64::MAX);
        let rows = s.query_map(
            params![org, before, sources, hidden, limit, about],
            entry_row,
        )?;
        rows.map(|r| {
            let (mut e, sealed) = r?;
            let raw = self.ring.open(&journal_context(org, &e.id), &sealed)?;
            e.page = serde_json::from_slice(&raw).context("damaged journal")?;
            Ok(e)
        })
        .collect()
    }

    fn journal_add(&self, org: &str, from: &Allowed, e: &Entry, a: AuditEvent) -> Result<()> {
        self.write(|tx| {
            let mut e = e.clone();
            let mut of = None;
            if let Some(id) = &e.alert {
                let sql = format!("SELECT {ALERT} FROM alerts WHERE org = ?1 AND id = ?2");
                let row = tx.query_row(&sql, [org, id], alert_row).optional()?;
                let found = alert(row.ok_or(StoreError::NotFound)?)?;
                if !from.sources.contains(&found.source) || from.hidden.contains(&found.watch) {
                    return Err(StoreError::NotFound);
                }
                e.page.event = Some(found.event);
                of = Some((found.source, found.watch));
            }
            if let Some(id) = &e.drill {
                let sql = format!("SELECT {DRILL} FROM drills WHERE org = ?1 AND id = ?2");
                let row = tx.query_row(&sql, [org, id], drill_row).optional()?;
                let d = self.drill(org, row.ok_or(StoreError::NotFound)?)?;
                e.page.drill = Some(d.scene.name);
            }
            let of = of.as_ref().map(|(s, w)| (&s[..], &w[..]));
            self.write_down(tx, org, &e, of)?;
            self.append(tx, &a)
        })
    }

    fn drills(&self, org: &str, limit: u32) -> Result<Vec<Drill>> {
        let c = self.read();
        let mut s = c.prepare_cached(&format!(
            "SELECT {DRILL} FROM drills WHERE org = ?1
             ORDER BY ended IS NOT NULL, started DESC, id LIMIT ?2"
        ))?;
        let rows = s.query_map(params![org, limit], drill_row)?;
        rows.map(|r| self.drill(org, r?)).collect()
    }

    fn drill_start(&self, org: &str, d: &Drill, quota: u32, a: AuditEvent) -> Result<()> {
        let raw = json(&d.scene)?;
        let sealed = self.ring.seal(&drill_context(org, &d.id), raw.as_bytes())?;
        self.write(|tx| {
            let sql = "SELECT count(*) FROM drills WHERE org = ?1 AND ended IS NULL";
            let n: u32 = tx.query_row(sql, [org], |r| r.get(0))?;
            if n >= quota {
                return Err(StoreError::Quota);
            }
            tx.execute(
                "INSERT INTO drills (id, org, started, author, sealed) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![d.id, org, d.started, d.by, sealed],
            )?;
            self.write_drill(tx, org, d, (Deed::DrillStarted, d.started, &d.by))?;
            self.append(tx, &a)
        })
    }

    fn drill_end(&self, org: &str, id: &str, by: &str, now: i64, a: AuditEvent) -> Result<Drill> {
        self.write(|tx| {
            let sql = format!("SELECT {DRILL} FROM drills WHERE org = ?1 AND id = ?2");
            let row = tx.query_row(&sql, [org, id], drill_row).optional()?;
            let mut d = self.drill(org, row.ok_or(StoreError::NotFound)?)?;
            if d.ended.is_some() {
                return Ok(d);
            }
            tx.execute(
                "UPDATE drills SET ended = ?2 WHERE id = ?1",
                params![id, now],
            )?;
            d.ended = Some(now);
            self.write_drill(tx, org, &d, (Deed::DrillEnded, now, by))?;
            self.append(tx, &a)?;
            Ok(d)
        })
    }
}
