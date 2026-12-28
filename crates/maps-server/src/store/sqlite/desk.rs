//! Commands of organizations and the journal of Jafari Nano.

use super::{SqliteStore, changed};
use crate::desk::store::{Command, Count, DeskStore, Note, Said};
use crate::store::{AuditEvent, Result, StoreError};
use anyhow::Context;
use rusqlite::{Connection, params};

pub(super) fn command_context(org: &str, id: &str) -> String {
    format!("nano/commands/{org}/{id}")
}
pub(super) fn journal_context(org: &str) -> String {
    format!("nano/journal/{org}")
}

/// Enough for a year of ratings of a large organization.
const ENTRIES: i64 = 100_000;

impl SqliteStore {
    fn seal_said(&self, org: &str, id: &str, said: &Said) -> Result<Vec<u8>> {
        let raw = zeroize::Zeroizing::new(serde_json::to_vec(said).map_err(anyhow::Error::from)?);
        Ok(self.ring.seal(&command_context(org, id), &raw)?)
    }

    fn commands_in(&self, c: &Connection, org: &str) -> Result<Vec<Command>> {
        let mut s = c.prepare_cached(
            "SELECT c.id, c.sealed, u.name FROM nano_commands c LEFT JOIN users u ON u.id = c.author
             WHERE c.org = ?1 ORDER BY c.created, c.id",
        )?;
        let rows = s.query_map([org], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?, r.get(2)?))
        })?;
        rows.map(|r| {
            let (id, sealed, author) = r?;
            let raw = self.ring.open(&command_context(org, &id), &sealed)?;
            let said = serde_json::from_slice(&raw).context("damaged command")?;
            Ok(Command { id, said, author })
        })
        .collect()
    }

    /// Names are encrypted, so the database can not compare them.
    fn name_free(&self, c: &Connection, org: &str, id: &str, name: &str) -> Result<usize> {
        let all = self.commands_in(c, org)?;
        let name = name.to_lowercase();
        let taken = |c: &Command| c.id != id && c.said.name.to_lowercase() == name;
        if all.iter().any(taken) {
            return Err(StoreError::Forbidden);
        }
        Ok(all.len())
    }
}

impl DeskStore for SqliteStore {
    fn commands(&self, org: &str) -> Result<Vec<Command>> {
        self.commands_in(&self.read(), org)
    }

    fn command_create(
        &self,
        org: &str,
        id: &str,
        user: &str,
        said: &Said,
        quota: usize,
        e: AuditEvent,
    ) -> Result<()> {
        let sealed = self.seal_said(org, id, said)?;
        self.write(|tx| {
            if self.name_free(tx, org, id, &said.name)? >= quota {
                return Err(StoreError::Quota);
            }
            tx.execute(
                "INSERT INTO nano_commands (id, org, author, created, sealed) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![id, org, user, crate::store::now(), sealed],
            )?;
            self.append(tx, &e)
        })
    }

    fn command_replace(&self, org: &str, id: &str, said: &Said, e: AuditEvent) -> Result<()> {
        let sealed = self.seal_said(org, id, said)?;
        self.write(|tx| {
            self.name_free(tx, org, id, &said.name)?;
            let sql = "UPDATE nano_commands SET sealed = ?3 WHERE org = ?1 AND id = ?2";
            changed(tx.execute(sql, params![org, id, sealed])?)?;
            self.append(tx, &e)
        })
    }

    fn command_delete(&self, org: &str, id: &str, e: AuditEvent) -> Result<()> {
        self.write(|tx| {
            let sql = "DELETE FROM nano_commands WHERE org = ?1 AND id = ?2";
            changed(tx.execute(sql, [org, id])?)?;
            self.append(tx, &e)
        })
    }

    fn desk_journal_add(
        &self,
        org: &str,
        time: i64,
        kind: &str,
        good: Option<bool>,
        text: Option<&str>,
    ) -> Result<()> {
        let sealed = text
            .map(|t| self.ring.seal(&journal_context(org), t.as_bytes()))
            .transpose()?;
        self.write(|tx| {
            tx.execute(
                "INSERT INTO nano_journal (org, time, kind, good, sealed) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![org, time, kind, good, sealed],
            )?;
            let last = tx.last_insert_rowid();
            tx.execute(
                "DELETE FROM nano_journal WHERE org = ?1 AND seq <= ?2",
                params![org, last - ENTRIES],
            )?;
            Ok(())
        })
    }

    fn desk_journal(&self, org: &str, before: Option<i64>, limit: u32) -> Result<Vec<Note>> {
        let c = self.read();
        let mut s = c.prepare_cached(
            "SELECT seq, time, kind, good, sealed FROM nano_journal
             WHERE org = ?1 AND seq < ?2 AND sealed IS NOT NULL ORDER BY seq DESC LIMIT ?3",
        )?;
        let rows = s.query_map(params![org, before.unwrap_or(i64::MAX), limit], |r| {
            let n = Note {
                seq: r.get(0)?,
                time: r.get(1)?,
                kind: r.get(2)?,
                good: r.get(3)?,
                text: None,
            };
            Ok((n, r.get::<_, Vec<u8>>(4)?))
        })?;
        rows.map(|r| {
            let (mut n, sealed) = r?;
            let raw = self.ring.open(&journal_context(org), &sealed)?;
            n.text = Some(String::from_utf8_lossy(&raw).into_owned());
            Ok(n)
        })
        .collect()
    }

    fn desk_journal_counts(&self, org: &str) -> Result<Vec<Count>> {
        let c = self.read();
        let mut s = c.prepare_cached(
            "SELECT kind, sum(good IS 1), sum(good IS 0), sum(good IS NULL) FROM nano_journal
             WHERE org = ?1 GROUP BY kind ORDER BY kind",
        )?;
        let rows = s.query_map([org], |r| {
            Ok(Count {
                kind: r.get(0)?,
                good: r.get(1)?,
                bad: r.get(2)?,
                unread: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    fn desk_journal_clear(&self, org: &str, e: AuditEvent) -> Result<()> {
        self.write(|tx| {
            tx.execute(
                "UPDATE nano_journal SET sealed = NULL WHERE org = ?1",
                [org],
            )?;
            self.append(tx, &e)
        })
    }

    fn desk_journal_forget(&self, before: i64) -> Result<()> {
        self.write(|tx| {
            tx.execute("DELETE FROM nano_journal WHERE time < ?1", [before])?;
            Ok(())
        })
    }
}
