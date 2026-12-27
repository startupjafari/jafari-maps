//! Channels, waiting messages and addresses of people.

use super::events::{ALERT, alert, alert_row, json};
use super::{SqliteStore, address_context, changed, channel_context, parcel_context};
use crate::crypto::new_id;
use crate::outbox::store::{
    Channel, ChannelData, Fate, Health, Message, News, OutboxStore, Parcel,
};
use crate::store::{AuditEvent, Result, StoreError};
use anyhow::Context;
use rusqlite::{OptionalExtension, Transaction, params};
use zeroize::Zeroizing;

impl SqliteStore {
    fn channel_list(&self, filter: &str, org: &str) -> Result<Vec<(String, Channel)>> {
        let c = self.read();
        let mut s = c.prepare_cached(&format!(
            "SELECT org, id, enabled, created, updated, sealed FROM channels
             WHERE {filter} ORDER BY created, id"
        ))?;
        let rows = s.query_map([org], |r| {
            let head: (String, String) = (r.get(0)?, r.get(1)?);
            let rest: (bool, i64, i64, Vec<u8>) = (r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?);
            Ok((head, rest))
        })?;
        rows.map(|r| {
            let ((org, id), (enabled, created, updated, sealed)) = r?;
            let raw = self.ring.open(&channel_context(&org, &id), &sealed)?;
            let data: ChannelData = serde_json::from_slice(&raw).context("damaged channel")?;
            let c = Channel {
                id,
                enabled,
                created,
                updated,
                data,
            };
            Ok((org, c))
        })
        .collect()
    }

    fn seal_channel(&self, org: &str, c: &Channel) -> Result<Vec<u8>> {
        let raw = Zeroizing::new(json(&c.data)?);
        let context = channel_context(org, &c.id);
        Ok(self.ring.seal(&context, raw.as_bytes())?)
    }

    fn put_parcel(
        &self,
        tx: &Transaction,
        channel: &str,
        m: &Message,
        most: u32,
        now: i64,
    ) -> Result<()> {
        let waiting: u32 = tx
            .prepare_cached("SELECT count(*) FROM outbox WHERE channel = ?1 AND done IS NULL")?
            .query_row([channel], |r| r.get(0))?;
        if waiting >= most {
            tracing::error!(channel, "too many messages wait, one is left out");
            return Ok(());
        }
        let id = new_id();
        let raw = Zeroizing::new(json(m)?);
        let sealed = self.ring.seal(&parcel_context(&id), raw.as_bytes())?;
        // A channel that waits for its server is not woken by a new message.
        tx.prepare_cached(
            "INSERT INTO outbox (id, channel, created, next, tries, sealed)
             VALUES (?1, ?2, ?3, max(?3, coalesce(
                (SELECT held FROM channels WHERE id = ?2), 0)), 0, ?4)",
        )?
        .execute(params![id, channel, now, sealed])?;
        Ok(())
    }
}

impl OutboxStore for SqliteStore {
    fn channels(&self, org: &str) -> Result<Vec<Channel>> {
        let all = self.channel_list("org = ?1", org)?;
        Ok(all.into_iter().map(|(_, c)| c).collect())
    }

    fn channels_on(&self) -> Result<Vec<(String, Channel)>> {
        self.channel_list("enabled = 1 AND ?1 = ''", "")
    }

    fn channel_create(&self, org: &str, c: &Channel, quota: u32, e: AuditEvent) -> Result<()> {
        let sealed = self.seal_channel(org, c)?;
        self.write(|tx| {
            let sql = "SELECT count(*) FROM channels WHERE org = ?1";
            let n: u32 = tx.query_row(sql, [org], |r| r.get(0))?;
            if n >= quota {
                return Err(StoreError::Quota);
            }
            tx.execute(
                "INSERT INTO channels (id, org, enabled, created, updated, sealed)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![c.id, org, c.enabled, c.created, c.updated, sealed],
            )?;
            self.append(tx, &e)
        })
    }

    fn channel_update(&self, org: &str, c: &Channel, e: AuditEvent) -> Result<()> {
        let sealed = self.seal_channel(org, c)?;
        self.write(|tx| {
            changed(tx.execute(
                "UPDATE channels SET enabled = ?3, updated = ?4, sealed = ?5, held = 0
                 WHERE org = ?1 AND id = ?2",
                params![org, c.id, c.enabled, c.updated, sealed],
            )?)?;
            if c.enabled {
                // The settings are other ones: what waits is tried at once.
                let sql = "UPDATE outbox SET next = 0 WHERE channel = ?1 AND done IS NULL";
                tx.execute(sql, [&c.id])?;
            } else {
                // Switched on again in a month, it must not tell of old news.
                let sql = "DELETE FROM outbox WHERE channel = ?1 AND done IS NULL";
                tx.execute(sql, [&c.id])?;
            }
            self.append(tx, &e)
        })
    }

    fn channel_delete(&self, org: &str, id: &str, e: AuditEvent) -> Result<()> {
        self.write(|tx| {
            changed(tx.execute("DELETE FROM channels WHERE org = ?1 AND id = ?2", [org, id])?)?;
            self.append(tx, &e)
        })
    }

    fn channel_health(&self, org: &str, id: &str) -> Result<Health> {
        let c = self.read();
        let sql = "SELECT 1 FROM channels WHERE org = ?1 AND id = ?2";
        c.query_row(sql, [org, id], |_| Ok(()))
            .optional()?
            .ok_or(StoreError::NotFound)?;
        let (waiting, sent): (i64, Option<i64>) = c.query_row(
            "SELECT count(*) FILTER (WHERE done IS NULL),
                    max(done) FILTER (WHERE error IS NULL)
             FROM outbox WHERE channel = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let failed = c
            .query_row(
                "SELECT tried, error FROM outbox WHERE channel = ?1 AND error IS NOT NULL
                 AND tried >= ?2 ORDER BY tried DESC, seq DESC LIMIT 1",
                params![id, sent.unwrap_or(0)],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        Ok(Health {
            waiting: waiting as u64,
            sent,
            failed,
        })
    }

    fn outbox_add(
        &self,
        org: &str,
        channel: &str,
        all: &[Message],
        most: u32,
        now: i64,
    ) -> Result<()> {
        self.write(|tx| {
            let sql = "SELECT enabled FROM channels WHERE org = ?1 AND id = ?2";
            let on: Option<bool> = tx.query_row(sql, [org, channel], |r| r.get(0)).optional()?;
            if on != Some(true) {
                return Err(StoreError::NotFound);
            }
            all.iter()
                .try_for_each(|m| self.put_parcel(tx, channel, m, most, now))
        })
    }

    fn outbox_due(&self, now: i64, limit: u32) -> Result<Vec<Parcel>> {
        let c = self.read();
        let mut s = c.prepare_cached(
            "SELECT o.seq, o.id, o.channel, o.tries, o.sealed FROM outbox o
             JOIN channels c ON c.id = o.channel
             WHERE o.done IS NULL AND o.next <= ?1 AND c.enabled ORDER BY o.seq LIMIT ?2",
        )?;
        let rows = s.query_map(params![now, limit], |r| {
            let head: (i64, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?);
            Ok((head, r.get::<_, u32>(3)?, r.get::<_, Vec<u8>>(4)?))
        })?;
        rows.map(|r| {
            let ((seq, id, channel), tries, sealed) = r?;
            let raw = self.ring.open(&parcel_context(&id), &sealed)?;
            Ok(Parcel {
                seq,
                id,
                channel,
                tries,
                message: serde_json::from_slice(&raw).context("damaged message")?,
            })
        })
        .collect()
    }

    fn outbox_done(&self, seq: i64, fate: &Fate, now: i64) -> Result<()> {
        // What was said is not kept when it is over, only that it was.
        let over = "UPDATE outbox SET tries = tries + 1, tried = ?2, done = ?2, error = ?3,
                    sealed = x'' WHERE seq = ?1";
        self.write(|tx| {
            match fate {
                Fate::Sent => tx.execute(over, params![seq, now, None::<&str>])?,
                Fate::Failed { error } => tx.execute(over, params![seq, now, error])?,
                Fate::Again { next, error } => tx.execute(
                    "UPDATE outbox SET tries = tries + 1, tried = ?2, next = ?3, error = ?4
                     WHERE seq = ?1",
                    params![seq, now, next, error],
                )?,
            };
            Ok(())
        })
    }

    fn outbox_hold(&self, channel: &str, next: i64) -> Result<()> {
        self.write(|tx| {
            tx.execute(
                "UPDATE outbox SET next = max(next, ?2) WHERE channel = ?1 AND done IS NULL",
                params![channel, next],
            )?;
            tx.execute(
                "UPDATE channels SET held = ?2 WHERE id = ?1",
                params![channel, next],
            )?;
            Ok(())
        })
    }

    fn outbox_forget(&self, before: i64) -> Result<()> {
        let sql = "SELECT EXISTS (SELECT 1 FROM outbox WHERE done < ?1)";
        if !self.read().query_row(sql, [before], |r| r.get(0))? {
            return Ok(());
        }
        self.write(|tx| {
            tx.execute("DELETE FROM outbox WHERE done < ?1", [before])?;
            Ok(())
        })
    }

    fn news(&self) -> Result<Vec<News>> {
        // The names of the columns are in both tables.
        let of = |c: &str| format!("a.{}", c.trim());
        let columns: Vec<_> = ALERT.split(',').map(of).collect();
        let c = self.read();
        let mut s = c.prepare_cached(&format!(
            "SELECT {}, n.seq, n.raised, a.org FROM news n
             JOIN alerts a ON a.seq = n.alert ORDER BY n.seq",
            columns.join(", ")
        ))?;
        let rows = s.query_map([], |r| {
            Ok((alert_row(r)?, r.get(13)?, r.get(14)?, r.get(15)?))
        })?;
        rows.map(|r| {
            let (row, seq, raised, org) = r?;
            Ok(News {
                seq,
                org,
                raised,
                alert: alert(row)?,
            })
        })
        .collect()
    }

    fn news_told(&self, last: i64, all: &[(String, Message)], most: u32, now: i64) -> Result<()> {
        self.write(|tx| {
            tx.execute("DELETE FROM news WHERE seq <= ?1", [last])?;
            for (channel, m) in all {
                // Removed or switched off a moment ago.
                let sql = "SELECT EXISTS (SELECT 1 FROM channels WHERE id = ?1 AND enabled)";
                if tx.query_row(sql, [channel], |r| r.get(0))? {
                    self.put_parcel(tx, channel, m, most, now)?;
                }
            }
            Ok(())
        })
    }

    fn mail_address(&self, org: &str, user: &str) -> Result<Option<String>> {
        let c = self.read();
        let sql = "SELECT sealed FROM addresses WHERE org = ?1 AND user = ?2";
        let sealed: Option<Vec<u8>> = c.query_row(sql, [org, user], |r| r.get(0)).optional()?;
        let Some(sealed) = sealed else {
            return Ok(None);
        };
        let raw = self.ring.open(&address_context(org, user), &sealed)?;
        let text = String::from_utf8(raw.to_vec()).context("damaged address")?;
        Ok(Some(text))
    }

    fn mail_address_set(
        &self,
        org: &str,
        user: &str,
        address: Option<&str>,
        e: AuditEvent,
    ) -> Result<()> {
        let context = address_context(org, user);
        let sealed = address
            .map(|a| self.ring.seal(&context, a.as_bytes()))
            .transpose()?;
        self.write(|tx| {
            match &sealed {
                Some(s) => tx.execute(
                    "INSERT OR REPLACE INTO addresses (user, org, sealed) VALUES (?1, ?2, ?3)",
                    params![user, org, s],
                )?,
                None => tx.execute(
                    "DELETE FROM addresses WHERE org = ?1 AND user = ?2",
                    [org, user],
                )?,
            };
            self.append(tx, &e)
        })
    }
}
