//! The store of a standalone server: one SQLite file in WAL mode.

mod desk;
mod duty;
mod events;
mod outbox;

use super::*;
use crate::crypto::{Keyring, random};
use crate::totp::{self, Code};
use anyhow::{Context, anyhow, bail};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, Transaction, params};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

/// Applied in order; `PRAGMA user_version` counts them. Never edit a
/// published step, add a new one.
const MIGRATIONS: &[&str] = &[
    "
CREATE TABLE meta (key TEXT PRIMARY KEY, value BLOB NOT NULL) STRICT, WITHOUT ROWID;
CREATE TABLE orgs (id TEXT PRIMARY KEY, name TEXT NOT NULL, created INTEGER NOT NULL) STRICT;
CREATE TABLE users (
    id TEXT PRIMARY KEY,
    org TEXT NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
    login TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    role TEXT NOT NULL,
    password TEXT NOT NULL,
    disabled INTEGER NOT NULL,
    created INTEGER NOT NULL,
    last_login INTEGER) STRICT;
CREATE INDEX users_org ON users(org);
CREATE TABLE sessions (
    hash BLOB PRIMARY KEY,
    user TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created INTEGER NOT NULL,
    seen INTEGER NOT NULL) STRICT, WITHOUT ROWID;
CREATE INDEX sessions_user ON sessions(user);
CREATE TABLE keys (
    id TEXT PRIMARY KEY,
    org TEXT NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    prefix TEXT NOT NULL,
    hash BLOB NOT NULL UNIQUE,
    scopes TEXT NOT NULL,
    rate INTEGER NOT NULL,
    origins TEXT NOT NULL,
    expires INTEGER,
    created INTEGER NOT NULL) STRICT;
CREATE INDEX keys_org ON keys(org);
CREATE TABLE places (
    id TEXT PRIMARY KEY,
    org TEXT NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
    user TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created INTEGER NOT NULL,
    sealed BLOB NOT NULL) STRICT;
CREATE INDEX places_owner ON places(org, user, created);
CREATE TABLE layers (
    id TEXT PRIMARY KEY,
    org TEXT NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
    features INTEGER NOT NULL,
    bytes INTEGER NOT NULL,
    created INTEGER NOT NULL,
    updated INTEGER NOT NULL,
    name BLOB NOT NULL,
    sealed BLOB NOT NULL) STRICT;
CREATE INDEX layers_org ON layers(org, created);
CREATE TABLE audit (
    seq INTEGER PRIMARY KEY,
    time INTEGER NOT NULL,
    org TEXT,
    actor TEXT NOT NULL,
    actor_id TEXT,
    actor_name TEXT,
    action TEXT NOT NULL,
    target TEXT,
    ip TEXT,
    details TEXT NOT NULL,
    hash BLOB NOT NULL) STRICT;
CREATE INDEX audit_org ON audit(org, seq);
CREATE TRIGGER audit_no_update BEFORE UPDATE ON audit
    BEGIN SELECT RAISE(ABORT, 'the audit log is append-only'); END;
CREATE TRIGGER audit_no_delete BEFORE DELETE ON audit
    BEGIN SELECT RAISE(ABORT, 'the audit log is append-only'); END;
",
    "
ALTER TABLE users ADD COLUMN origin TEXT NOT NULL DEFAULT 'local';
ALTER TABLE users ADD COLUMN directory_id TEXT;
ALTER TABLE users ADD COLUMN totp BLOB;
ALTER TABLE users ADD COLUMN totp_new BLOB;
ALTER TABLE users ADD COLUMN totp_step INTEGER NOT NULL DEFAULT 0;
CREATE UNIQUE INDEX users_directory ON users(org, directory_id) WHERE directory_id IS NOT NULL;
CREATE TABLE recovery (
    user TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    hash BLOB NOT NULL,
    PRIMARY KEY (user, hash)) STRICT, WITHOUT ROWID;
ALTER TABLE layers ADD COLUMN role TEXT NOT NULL DEFAULT 'viewer';
ALTER TABLE layers ADD COLUMN users TEXT;
CREATE TABLE jobs (
    seq INTEGER PRIMARY KEY,
    id TEXT NOT NULL UNIQUE,
    org TEXT NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
    spec TEXT NOT NULL,
    state TEXT NOT NULL,
    done INTEGER NOT NULL,
    total INTEGER NOT NULL,
    error TEXT,
    created INTEGER NOT NULL) STRICT;
",
    "
CREATE TABLE source_access (
    source TEXT PRIMARY KEY,
    access TEXT) STRICT, WITHOUT ROWID;
CREATE TABLE themes (
    seq INTEGER PRIMARY KEY,
    id TEXT NOT NULL UNIQUE,
    source TEXT,
    body TEXT NOT NULL) STRICT;
CREATE TABLE changes (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    time INTEGER NOT NULL,
    actor TEXT,
    kind TEXT NOT NULL,
    action TEXT NOT NULL,
    target TEXT NOT NULL,
    version TEXT,
    previous TEXT,
    package TEXT,
    older INTEGER NOT NULL,
    error TEXT) STRICT;
CREATE TABLE facts (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT, WITHOUT ROWID;
ALTER TABLE jobs ADD COLUMN actor TEXT;
",
    "
CREATE TABLE watches (
    id TEXT PRIMARY KEY,
    org TEXT NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
    author TEXT,
    enabled INTEGER NOT NULL,
    created INTEGER NOT NULL,
    updated INTEGER NOT NULL,
    sealed BLOB NOT NULL) STRICT;
CREATE INDEX watches_org ON watches(org, created);
CREATE TABLE alerts (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE,
    org TEXT NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
    watch TEXT NOT NULL REFERENCES watches(id) ON DELETE CASCADE,
    source TEXT NOT NULL,
    object TEXT NOT NULL,
    level INTEGER NOT NULL,
    observed INTEGER,
    event TEXT NOT NULL,
    opened INTEGER NOT NULL,
    raised INTEGER,
    ended INTEGER,
    acked INTEGER,
    acked_by TEXT) STRICT;
CREATE UNIQUE INDEX alerts_active ON alerts(watch, source, object) WHERE ended IS NULL;
CREATE INDEX alerts_watch ON alerts(watch, source);
CREATE INDEX alerts_org ON alerts(org, seq);
CREATE TABLE track_settings (
    org TEXT PRIMARY KEY REFERENCES orgs(id) ON DELETE CASCADE,
    enabled INTEGER NOT NULL,
    days INTEGER NOT NULL) STRICT, WITHOUT ROWID;
",
    "
CREATE TABLE brief_plans (
    user TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    org TEXT NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
    next INTEGER NOT NULL,
    sealed BLOB NOT NULL) STRICT, WITHOUT ROWID;
CREATE INDEX brief_plans_next ON brief_plans(next);
CREATE TABLE briefs (
    user TEXT NOT NULL REFERENCES brief_plans(user) ON DELETE CASCADE,
    org TEXT NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
    day TEXT NOT NULL,
    created INTEGER NOT NULL,
    sealed BLOB NOT NULL,
    PRIMARY KEY (user, day)) STRICT;
CREATE INDEX briefs_created ON briefs(created);
",
    // 2026-12-27: channels to the outside, and what waits in them.
    "
CREATE TABLE channels (
    id TEXT PRIMARY KEY,
    org TEXT NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
    enabled INTEGER NOT NULL,
    created INTEGER NOT NULL,
    updated INTEGER NOT NULL,
    held INTEGER NOT NULL DEFAULT 0,
    sealed BLOB NOT NULL) STRICT;
CREATE INDEX channels_org ON channels(org, created);
CREATE TABLE outbox (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL,
    channel TEXT NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
    created INTEGER NOT NULL,
    next INTEGER NOT NULL,
    tries INTEGER NOT NULL,
    tried INTEGER,
    done INTEGER,
    error TEXT,
    sealed BLOB NOT NULL) STRICT;
CREATE INDEX outbox_channel ON outbox(channel, done);
CREATE INDEX outbox_due ON outbox(next) WHERE done IS NULL;
CREATE INDEX outbox_done ON outbox(done);
CREATE TABLE news (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    alert INTEGER NOT NULL REFERENCES alerts(seq) ON DELETE CASCADE,
    raised INTEGER NOT NULL) STRICT;
CREATE INDEX news_alert ON news(alert);
CREATE TABLE addresses (
    user TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    org TEXT NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
    sealed BLOB NOT NULL) STRICT, WITHOUT ROWID;
",
    // 2026-12-27: what those on duty have done, and drills.
    "
CREATE TABLE journal (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE,
    org TEXT NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
    at INTEGER NOT NULL,
    author TEXT NOT NULL,
    deed INTEGER NOT NULL,
    alert TEXT,
    drill TEXT,
    source TEXT,
    watch TEXT,
    sealed BLOB NOT NULL) STRICT;
CREATE INDEX journal_org ON journal(org, seq);
CREATE TABLE drills (
    id TEXT PRIMARY KEY,
    org TEXT NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
    started INTEGER NOT NULL,
    author TEXT NOT NULL,
    ended INTEGER,
    sealed BLOB NOT NULL) STRICT;
CREATE INDEX drills_org ON drills(org, started);
",
    // 2026-12-27: commands of Jafari Nano, and ratings of its answers.
    "
CREATE TABLE nano_commands (
    id TEXT PRIMARY KEY,
    org TEXT NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
    author TEXT REFERENCES users(id) ON DELETE SET NULL,
    created INTEGER NOT NULL,
    sealed BLOB NOT NULL) STRICT;
CREATE INDEX nano_commands_org ON nano_commands(org);
CREATE INDEX nano_commands_author ON nano_commands(author);
CREATE TABLE nano_journal (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    org TEXT NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
    time INTEGER NOT NULL,
    kind TEXT NOT NULL,
    good INTEGER,
    sealed BLOB) STRICT;
CREATE INDEX nano_journal_org ON nano_journal(org, seq);
CREATE INDEX nano_journal_time ON nano_journal(time);
",
];

const READERS: usize = 4;
/// Finished jobs kept for the list.
const JOBS: i64 = 100;
/// Entries of the history of data.
const CHANGES: i64 = 1000;
/// `seen` is written at most this often, so requests stay read-only.
const TOUCH: i64 = 300;

pub struct SqliteStore {
    path: PathBuf,
    writer: Mutex<Connection>,
    readers: Vec<Mutex<Connection>>,
    next: AtomicUsize,
    ring: Keyring,
    audit_key: [u8; 32],
    secret: [u8; 32],
}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        // The text of an SQLite error names tables and constraints, not values.
        Self::Other(anyhow!("database: {e}"))
    }
}

fn connect(path: &Path) -> anyhow::Result<Connection> {
    let c = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    c.busy_timeout(Duration::from_secs(5))?;
    c.pragma_update(None, "foreign_keys", true)?;
    c.pragma_update(None, "synchronous", "FULL")?;
    // Overwrites deleted content: removed places must not linger in the file.
    c.pragma_update(None, "secure_delete", true)?;
    c.pragma_update(None, "trusted_schema", false)?;
    Ok(c)
}

impl SqliteStore {
    /// Opens the database, creating or upgrading it when needed.
    pub fn open(path: &Path, ring: Keyring) -> anyhow::Result<Self> {
        if !path.exists() {
            create_private(path)?;
        }
        let mut c = connect(path)?;
        c.pragma_update(None, "journal_mode", "WAL")?;
        migrate(&mut c)?;
        init_meta(&mut c, &ring)?;
        let secret = |name: &str| -> anyhow::Result<[u8; 32]> {
            let sealed: Vec<u8> =
                c.query_row("SELECT value FROM meta WHERE key = ?1", [name], |r| {
                    r.get(0)
                })?;
            let raw = ring
                .open(&format!("meta/{name}"), &sealed)
                .context("the encryption key does not fit this database")?;
            <[u8; 32]>::try_from(raw.as_slice()).context("damaged secret")
        };
        let (audit_key, secret) = (secret("audit_key")?, secret("server_secret")?);
        let readers = (0..READERS)
            .map(|_| {
                let c = connect(path)?;
                c.pragma_update(None, "query_only", true)?;
                Ok(Mutex::new(c))
            })
            .collect::<anyhow::Result<_>>()?;
        Ok(Self {
            path: path.to_owned(),
            writer: Mutex::new(c),
            readers,
            next: AtomicUsize::new(0),
            ring,
            audit_key,
            secret,
        })
    }

    pub fn schema_version() -> i64 {
        MIGRATIONS.len() as i64
    }

    fn read(&self) -> MutexGuard<'_, Connection> {
        let start = self.next.fetch_add(1, Ordering::Relaxed);
        for i in 0..READERS {
            if let Ok(g) = self.readers[(start + i) % READERS].try_lock() {
                return g;
            }
        }
        lock(&self.readers[start % READERS])
    }

    /// Runs `f` in a write transaction; an error rolls it back.
    fn write<T>(&self, f: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        let mut c = lock(&self.writer);
        // Immediate: the audit chain reads its head before it writes.
        let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let out = f(&tx)?;
        tx.commit()?;
        Ok(out)
    }

    fn append(&self, tx: &Transaction, e: &AuditEvent) -> Result<()> {
        let (seq, prev) = tx
            .prepare_cached("SELECT seq, hash FROM audit ORDER BY seq DESC LIMIT 1")?
            .query_row([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?)))
            .optional()?
            .unwrap_or((0, Vec::new()));
        let row = AuditRow {
            seq: seq + 1,
            time: now(),
            org: e.org.clone(),
            actor: e.actor.name().to_owned(),
            actor_id: e.actor_id.clone(),
            actor_name: e.actor_name.clone(),
            action: e.action.to_owned(),
            target: e.target.clone(),
            ip: e.ip.clone(),
            details: e.details.to_string(),
        };
        let hash = row.hash(&self.audit_key, &prev);
        tx.prepare_cached(
            "INSERT INTO audit (seq, time, org, actor, actor_id, actor_name, action, target, ip,
             details, hash) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        )?
        .execute(params![
            row.seq,
            row.time,
            row.org,
            row.actor,
            row.actor_id,
            row.actor_name,
            row.action,
            row.target,
            row.ip,
            row.details,
            hash
        ])?;
        tx.prepare_cached("INSERT OR REPLACE INTO meta (key, value) VALUES ('audit_head', ?1)")?
            .execute([head_mac(&self.audit_key, row.seq, &hash)])?;
        Ok(())
    }

    fn place(&self, org: &str, user: &str, r: (String, i64, Vec<u8>)) -> anyhow::Result<Place> {
        let raw = self.ring.open(&place_context(org, user, &r.0), &r.2)?;
        Ok(Place {
            id: r.0,
            created: r.1,
            data: serde_json::from_slice(&raw).context("damaged place")?,
        })
    }

    fn seal_place(&self, org: &str, user: &str, p: &Place) -> anyhow::Result<Vec<u8>> {
        let raw = zeroize::Zeroizing::new(serde_json::to_vec(&p.data)?);
        self.ring.seal(&place_context(org, user, &p.id), &raw)
    }

    fn layer_info(&self, org: &str, r: LayerRow) -> anyhow::Result<LayerInfo> {
        let name = self
            .ring
            .open(&layer_context(org, &r.id, "name"), &r.name)?;
        Ok(LayerInfo {
            id: r.id,
            name: String::from_utf8(name.to_vec()).context("damaged layer name")?,
            features: r.features as u64,
            bytes: r.bytes as u64,
            created: r.created,
            updated: r.updated,
            access: r.access,
        })
    }

    fn seal_layer(
        &self,
        org: &str,
        info: &LayerInfo,
        body: &[u8],
    ) -> anyhow::Result<(Vec<u8>, Vec<u8>)> {
        let packed = zstd::bulk::compress(body, 3)?;
        Ok((
            self.ring
                .seal(&layer_context(org, &info.id, "name"), info.name.as_bytes())?,
            self.ring
                .seal(&layer_context(org, &info.id, "body"), &packed)?,
        ))
    }

    /// Of a user, by the column it is in.
    fn totp_secret(&self, tx: &Connection, org: &str, id: &str, column: &str) -> Result<TotpRow> {
        let (sealed, used) = tx
            .query_row(
                &format!("SELECT {column}, totp_step FROM users WHERE org = ?1 AND id = ?2"),
                [org, id],
                |r| Ok((r.get::<_, Option<Vec<u8>>>(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or(StoreError::NotFound)?;
        let sealed = sealed.ok_or(StoreError::TotpDisabled)?;
        Ok((self.ring.open(&totp_context(org, id), &sealed)?, used))
    }

    fn recovery_hash(&self, user: &str, code: &str) -> [u8; 32] {
        let mut h = blake3::Hasher::new_keyed(&self.secret);
        h.update(b"recovery").update(user.as_bytes());
        h.update(&[0]).update(code.as_bytes());
        *h.finalize().as_bytes()
    }

    /// Uses a code up. `Some(true)`: it was a recovery code.
    fn use_code(&self, tx: &Transaction, org: &str, id: &str, code: &Code) -> Result<Option<bool>> {
        // Also makes sure that the user exists here and has a second factor.
        let (secret, used) = self.totp_secret(tx, org, id, "totp")?;
        match code {
            Code::Time(code) => {
                let Some(step) = totp::check(&secret, *code, now(), used) else {
                    return Ok(None);
                };
                tx.execute(
                    "UPDATE users SET totp_step = ?2 WHERE id = ?1",
                    params![id, step],
                )?;
                Ok(Some(false))
            }
            Code::Recovery(code) => {
                let n = tx.execute(
                    "DELETE FROM recovery WHERE user = ?1 AND hash = ?2",
                    params![id, self.recovery_hash(id, code)],
                )?;
                Ok((n > 0).then_some(true))
            }
        }
    }

    /// The layer when `who` may see it.
    fn visible(&self, tx: &Connection, org: &str, who: &Reader, id: &str) -> Result<LayerInfo> {
        let row = tx
            .prepare_cached(&format!(
                "SELECT {LAYER} FROM layers WHERE org = ?1 AND id = ?2"
            ))?
            .query_row([org, id], layer_row)
            .optional()?
            .filter(|r| r.access.allows(who))
            .ok_or(StoreError::NotFound)?;
        Ok(self.layer_info(org, row)?)
    }

    /// Reads and decrypts everything: proves that a copy is usable.
    pub fn verify(&self) -> anyhow::Result<()> {
        let ids = {
            let c = self.read();
            let state: String = c.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
            if state != "ok" {
                bail!("the database is damaged: {state}");
            }
            let broken: i64 =
                c.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| {
                    r.get(0)
                })?;
            if broken != 0 {
                bail!("the database has {broken} dangling references");
            }
            let mut s = c.prepare("SELECT org, user, id, created, sealed FROM places")?;
            let mut rows = s.query([])?;
            while let Some(r) = rows.next()? {
                let (org, user): (String, String) = (r.get(0)?, r.get(1)?);
                self.place(&org, &user, (r.get(2)?, r.get(3)?, r.get(4)?))?;
            }
            let mut s = c.prepare(
                "SELECT org, id, totp FROM users WHERE totp IS NOT NULL
                 UNION ALL SELECT org, id, totp_new FROM users WHERE totp_new IS NOT NULL",
            )?;
            let mut rows = s.query([])?;
            while let Some(r) = rows.next()? {
                let (org, id): (String, String) = (r.get(0)?, r.get(1)?);
                let sealed: Vec<u8> = r.get(2)?;
                self.ring.open(&totp_context(&org, &id), &sealed)?;
            }
            let mut s = c.prepare("SELECT key, value FROM facts")?;
            let mut rows = s.query([])?;
            while let Some(r) = rows.next()? {
                let (key, sealed): (String, String) = (r.get(0)?, r.get(1)?);
                if let Some(url) = key.strip_prefix(UPDATES_TOKEN) {
                    open_fact(&self.ring, &token_context(url), &sealed)?;
                }
            }
            let mut s = c.prepare("SELECT org, id, sealed FROM watches")?;
            let mut rows = s.query([])?;
            while let Some(r) = rows.next()? {
                let (org, id): (String, String) = (r.get(0)?, r.get(1)?);
                self.ring
                    .open(&watch_context(&org, &id), &r.get::<_, Vec<u8>>(2)?)?;
            }
            let mut s = c.prepare(
                "SELECT org, user, '', sealed FROM brief_plans
                 UNION ALL SELECT org, user, day, sealed FROM briefs",
            )?;
            let mut rows = s.query([])?;
            while let Some(r) = rows.next()? {
                let (org, user, day): (String, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?);
                self.ring
                    .open(&brief_context(&org, &user, &day), &r.get::<_, Vec<u8>>(3)?)?;
            }
            for (context, sql, _) in SEALED {
                let mut s = c.prepare(sql)?;
                let mut rows = s.query([])?;
                while let Some(r) = rows.next()? {
                    let (org, id): (String, String) = (r.get(0)?, r.get(1)?);
                    self.ring
                        .open(&context(&org, &id), &r.get::<_, Vec<u8>>(2)?)?;
                }
            }
            let mut s = c.prepare("SELECT org, id FROM layers")?;
            s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
                .collect::<Result<Vec<_>, _>>()?
        };
        for (org, id) in ids {
            self.layer_get(&org, &EVERYTHING, &id)
                .map_err(|e| anyhow!("layer {id}: {e}"))?;
        }
        match self.audit_verify().map_err(|e| anyhow!("{e}"))? {
            AuditCheck::Intact { .. } => Ok(()),
            AuditCheck::Broken { seq } => bail!("the audit log was altered at entry {seq}"),
        }
    }

    /// Encrypts everything anew with the active key.
    pub fn reseal(&self) -> anyhow::Result<u64> {
        let mut n = 0;
        let mut tokens_resealed = 0;
        let mut again = |tx: &Transaction, sql: &str, key: &str, ctx: String, old: Vec<u8>| {
            let raw = self.ring.open(&ctx, &old)?;
            let new = self.ring.seal(&ctx, &raw)?;
            tx.prepare_cached(sql)?.execute(params![new, key])?;
            n += 1;
            Ok::<_, anyhow::Error>(())
        };
        self.write(|tx| {
            for name in ["audit_key", "server_secret"] {
                let old = tx.query_row("SELECT value FROM meta WHERE key = ?1", [name], |r| {
                    r.get(0)
                })?;
                let sql = "UPDATE meta SET value = ?1 WHERE key = ?2";
                again(tx, sql, name, format!("meta/{name}"), old)?;
            }
            // Ids first: a cursor must not run over the table being changed.
            let list = |sql: &str| -> Result<Vec<(String, String, String)>> {
                Ok(tx
                    .prepare(sql)?
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                    .collect::<Result<_, _>>()?)
            };
            for (org, user, id) in list("SELECT org, user, id FROM places")? {
                let old = tx.query_row("SELECT sealed FROM places WHERE id = ?1", [&id], |r| {
                    r.get(0)
                })?;
                let sql = "UPDATE places SET sealed = ?1 WHERE id = ?2";
                again(tx, sql, &id, place_context(&org, &user, &id), old)?;
            }
            for column in ["totp", "totp_new"] {
                let sql = format!("SELECT org, id, '' FROM users WHERE {column} IS NOT NULL");
                for (org, id, _) in list(&sql)? {
                    let old = tx.query_row(
                        &format!("SELECT {column} FROM users WHERE id = ?1"),
                        [&id],
                        |r| r.get(0),
                    )?;
                    let sql = format!("UPDATE users SET {column} = ?1 WHERE id = ?2");
                    again(tx, &sql, &id, totp_context(&org, &id), old)?;
                }
            }
            for (org, id, _) in list("SELECT org, id, '' FROM layers")? {
                for (column, part) in [("name", "name"), ("sealed", "body")] {
                    let old = tx.query_row(
                        &format!("SELECT {column} FROM layers WHERE id = ?1"),
                        [&id],
                        |r| r.get(0),
                    )?;
                    let sql = format!("UPDATE layers SET {column} = ?1 WHERE id = ?2");
                    again(tx, &sql, &id, layer_context(&org, &id, part), old)?;
                }
            }
            for (org, id, _) in list("SELECT org, id, '' FROM watches")? {
                let old = tx.query_row("SELECT sealed FROM watches WHERE id = ?1", [&id], |r| {
                    r.get(0)
                })?;
                let sql = "UPDATE watches SET sealed = ?1 WHERE id = ?2";
                again(tx, sql, &id, watch_context(&org, &id), old)?;
            }
            for (org, user, _) in list("SELECT org, user, '' FROM brief_plans")? {
                let old = tx.query_row(
                    "SELECT sealed FROM brief_plans WHERE user = ?1",
                    [&user],
                    |r| r.get(0),
                )?;
                let sql = "UPDATE brief_plans SET sealed = ?1 WHERE user = ?2";
                again(tx, sql, &user, brief_context(&org, &user, ""), old)?;
            }
            for (org, user, day) in list("SELECT org, user, day FROM briefs")? {
                let old = tx.query_row(
                    "SELECT sealed FROM briefs WHERE user = ?1 AND day = ?2",
                    [&user, &day],
                    |r| r.get(0),
                )?;
                // One key for a row of two: ids and days have no slash.
                let sql = "UPDATE briefs SET sealed = ?1 WHERE user || '/' || day = ?2";
                let key = format!("{user}/{day}");
                again(tx, sql, &key, brief_context(&org, &user, &day), old)?;
            }
            for (context, sql, update) in SEALED {
                let all: Vec<(String, String, Vec<u8>)> = tx
                    .prepare(sql)?
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                    .collect::<Result<_, _>>()?;
                for (org, id, old) in all {
                    again(tx, update, &id, context(&org, &id), old)?;
                }
            }
            let tokens = "SELECT key, value FROM facts WHERE substr(key, 1, length(?1)) = ?1";
            let tokens: Vec<(String, String)> = tx
                .prepare(tokens)?
                .query_map([UPDATES_TOKEN], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<_, _>>()?;
            for (key, old) in tokens {
                let context = token_context(&key[UPDATES_TOKEN.len()..]);
                let raw = open_fact(&self.ring, &context, &old)?;
                let new = seal_fact(&self.ring, &context, &raw)?;
                let sql = "UPDATE facts SET value = ?1 WHERE key = ?2";
                tx.execute(sql, [&new, &key])?;
                tokens_resealed += 1;
            }
            self.append(tx, &AuditEvent::system("keys.rotate"))
        })
        .map_err(|e| anyhow!("{e:#}"))?;
        let c = lock(&self.writer);
        // Remove pages with the old ciphertext from the file and the log.
        c.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")?;
        Ok(n + tokens_resealed)
    }

    /// What must not come back with a backup: sessions, because some may have
    /// been closed since, and work on map data that is another one now.
    pub fn after_restore(&self, e: AuditEvent) -> Result<()> {
        self.write(|tx| {
            tx.execute("DELETE FROM sessions", [])?;
            // Most of it was sent after the copy was made.
            tx.execute("DELETE FROM outbox WHERE done IS NULL", [])?;
            tx.execute("DELETE FROM news", [])?;
            tx.execute(
                "UPDATE jobs SET state = 'cancelled' WHERE state IN ('queued', 'running', 'paused')",
                [],
            )?;
            self.append(tx, &e)
        })
    }
}

fn lock(m: &Mutex<Connection>) -> MutexGuard<'_, Connection> {
    // A panic cannot leave a transaction open: dropping it rolls back.
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn create_private(path: &Path) -> anyhow::Result<()> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o.open(path)
        .with_context(|| format!("cannot create {}", path.display()))?;
    Ok(())
}

fn migrate(c: &mut Connection) -> anyhow::Result<()> {
    let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let have: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let want = MIGRATIONS.len() as i64;
    if have > want {
        bail!("the database is from a newer server (schema {have}, this one knows {want})");
    }
    for step in &MIGRATIONS[have.max(0) as usize..] {
        tx.execute_batch(step)?;
    }
    tx.pragma_update(None, "user_version", want)?;
    tx.commit()?;
    Ok(())
}

fn init_meta(c: &mut Connection, ring: &Keyring) -> anyhow::Result<()> {
    let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    for name in ["audit_key", "server_secret"] {
        let sealed = ring.seal(&format!("meta/{name}"), &random::<32>())?;
        tx.execute(
            "INSERT OR IGNORE INTO meta (key, value) VALUES (?1, ?2)",
            params![name, sealed],
        )?;
    }
    tx.commit()?;
    Ok(())
}

fn place_context(org: &str, user: &str, id: &str) -> String {
    format!("places/{org}/{user}/{id}")
}

fn totp_context(org: &str, id: &str) -> String {
    format!("users/{org}/{id}/totp")
}

/// Facts that are not open: the token for the repository at an address.
const UPDATES_TOKEN: &str = "updates.token ";

fn token_context(url: &str) -> String {
    format!("updates/token/{url}")
}

/// Values of facts are texts.
fn seal_fact(ring: &Keyring, context: &str, plain: &[u8]) -> anyhow::Result<String> {
    Ok(STANDARD.encode(ring.seal(context, plain)?))
}

fn open_fact(ring: &Keyring, context: &str, sealed: &str) -> anyhow::Result<Zeroizing<Vec<u8>>> {
    ring.open(context, &STANDARD.decode(sealed)?)
}

/// A decrypted secret and the last step that was used.
type TotpRow = (zeroize::Zeroizing<Vec<u8>>, i64);

/// For work of the server itself.
const EVERYTHING: Reader = Reader {
    role: Role::Owner,
    user: None,
};

fn layer_context(org: &str, id: &str, part: &str) -> String {
    format!("layers/{org}/{id}/{part}")
}

/// Without a day: the plan.
fn brief_context(org: &str, user: &str, day: &str) -> String {
    format!("briefs/{org}/{user}/{day}")
}

fn channel_context(org: &str, id: &str) -> String {
    format!("channels/{org}/{id}")
}

fn parcel_context(id: &str) -> String {
    format!("outbox/{id}")
}

fn journal_context(org: &str, id: &str) -> String {
    format!("journal/{org}/{id}")
}

fn drill_context(org: &str, id: &str) -> String {
    format!("drills/{org}/{id}")
}

fn address_context(org: &str, user: &str) -> String {
    format!("addresses/{org}/{user}")
}

/// Context by organization and id, how the sealed values are listed, and how
/// one of them is replaced.
type Sealed = (fn(&str, &str) -> String, &'static str, &'static str);
const SEALED: [Sealed; 7] = [
    (
        channel_context,
        "SELECT org, id, sealed FROM channels",
        "UPDATE channels SET sealed = ?1 WHERE id = ?2",
    ),
    (
        |_, id| parcel_context(id),
        "SELECT '', id, sealed FROM outbox WHERE done IS NULL",
        "UPDATE outbox SET sealed = ?1 WHERE id = ?2",
    ),
    (
        address_context,
        "SELECT org, user, sealed FROM addresses",
        "UPDATE addresses SET sealed = ?1 WHERE user = ?2",
    ),
    (
        journal_context,
        "SELECT org, id, sealed FROM journal",
        "UPDATE journal SET sealed = ?1 WHERE id = ?2",
    ),
    (
        drill_context,
        "SELECT org, id, sealed FROM drills",
        "UPDATE drills SET sealed = ?1 WHERE id = ?2",
    ),
    (
        desk::command_context,
        "SELECT org, id, sealed FROM nano_commands",
        "UPDATE nano_commands SET sealed = ?1 WHERE id = ?2",
    ),
    (
        |org, _| desk::journal_context(org),
        "SELECT org, CAST(seq AS TEXT), sealed FROM nano_journal WHERE sealed IS NOT NULL",
        "UPDATE nano_journal SET sealed = ?1 WHERE seq = CAST(?2 AS INTEGER)",
    ),
];

fn watch_context(org: &str, id: &str) -> String {
    format!("watches/{org}/{id}")
}

#[derive(Serialize)]
struct AuditRow {
    seq: i64,
    time: i64,
    org: Option<String>,
    actor: String,
    actor_id: Option<String>,
    actor_name: Option<String>,
    action: String,
    target: Option<String>,
    ip: Option<String>,
    details: String,
}

impl AuditRow {
    fn hash(&self, key: &[u8; 32], prev: &[u8]) -> Vec<u8> {
        let mut h = blake3::Hasher::new_keyed(key);
        h.update(&(prev.len() as u64).to_le_bytes());
        h.update(prev);
        // JSON keeps the fields apart, whatever they contain.
        h.update(&serde_json::to_vec(self).unwrap_or_default());
        h.finalize().as_bytes().to_vec()
    }
}

/// Proves where the log ends, so that cutting its tail is noticed.
fn head_mac(key: &[u8; 32], seq: i64, hash: &[u8]) -> Vec<u8> {
    let mut h = blake3::Hasher::new_keyed(key);
    h.update(b"head");
    h.update(&seq.to_le_bytes());
    h.update(hash);
    h.finalize().as_bytes().to_vec()
}

struct LayerRow {
    id: String,
    features: i64,
    bytes: i64,
    created: i64,
    updated: i64,
    name: Vec<u8>,
    access: LayerAccess,
}

const LAYER: &str = "id, features, bytes, created, updated, name, role, users";

fn layer_row(r: &Row) -> rusqlite::Result<LayerRow> {
    Ok(LayerRow {
        id: r.get(0)?,
        features: r.get(1)?,
        bytes: r.get(2)?,
        created: r.get(3)?,
        updated: r.get(4)?,
        name: r.get(5)?,
        access: LayerAccess {
            // Unreadable values (damage) grant nothing but to owners.
            role: role(&r.get::<_, String>(6)?).unwrap_or(Role::Owner),
            users: r
                .get::<_, Option<String>>(7)?
                .map(|u| serde_json::from_str(&u).unwrap_or_default()),
        },
    })
}

fn role(name: &str) -> Option<Role> {
    Role::ALL.into_iter().find(|r| r.name() == name)
}

/// An unreadable access (damage) grants nothing but to owners.
pub fn access_or_owner(text: &str) -> LayerAccess {
    serde_json::from_str(text).unwrap_or(LayerAccess {
        role: Role::Owner,
        users: None,
    })
}

/// The columns of an access; its users must be of the organization.
fn access_columns(
    tx: &Connection,
    org: &str,
    a: &LayerAccess,
) -> Result<(&'static str, Option<String>)> {
    for id in a.users.iter().flatten() {
        user_in(tx, org, id).map_err(|e| match e {
            StoreError::NotFound => StoreError::UnknownUser,
            e => e,
        })?;
    }
    let users = a.users.as_ref().map(serde_json::to_string).transpose();
    Ok((a.role.name(), users.map_err(anyhow::Error::from)?))
}

fn set_access(tx: &Transaction, org: &str, id: &str, a: &LayerAccess) -> Result<()> {
    let (role, users) = access_columns(tx, org, a)?;
    tx.execute(
        "UPDATE layers SET role = ?3, users = ?4 WHERE org = ?1 AND id = ?2",
        params![org, id, role, users],
    )?;
    Ok(())
}

const USER: &str = "users.id, users.login, users.name, users.role, users.disabled, users.created, users.last_login, users.totp IS NOT NULL, users.origin";
const ACCOUNT: &str = "orgs.id, orgs.name,
    orgs.id = (SELECT id FROM orgs ORDER BY created, rowid LIMIT 1)";

const FIRST_ORG: &str = "SELECT id FROM orgs ORDER BY created, rowid LIMIT 1";

fn user_row(r: &Row) -> rusqlite::Result<User> {
    let name: String = r.get(3)?;
    Ok(User {
        id: r.get(0)?,
        login: r.get(1)?,
        name: r.get(2)?,
        // An unknown role (damage, downgrade) gets the least rights.
        role: role(&name).unwrap_or(Role::Viewer),
        disabled: r.get(4)?,
        created: r.get(5)?,
        last_login: r.get(6)?,
        totp: r.get(7)?,
        origin: match r.get::<_, String>(8)?.as_str() {
            "ldap" => Origin::Ldap,
            _ => Origin::Local,
        },
    })
}

fn account_row(r: &Row) -> rusqlite::Result<Account> {
    Ok(Account {
        user: user_row(r)?,
        org: Org {
            id: r.get(9)?,
            name: r.get(10)?,
        },
        first_org: r.get(11)?,
    })
}

const KEY: &str = "id, org, name, prefix, scopes, rate, origins, expires, created";

fn key_row(r: &Row) -> rusqlite::Result<ApiKey> {
    let json = |i: usize| r.get::<_, String>(i);
    Ok(ApiKey {
        id: r.get(0)?,
        org: r.get(1)?,
        name: r.get(2)?,
        prefix: r.get(3)?,
        // Unreadable lists grant nothing.
        scopes: serde_json::from_str(&json(4)?).unwrap_or_default(),
        rate_per_min: r.get::<_, u32>(5)?.max(1),
        allowed_origins: serde_json::from_str(&json(6)?).unwrap_or_default(),
        expires_at: r.get(7)?,
        created: r.get(8)?,
    })
}

fn insert_user(
    tx: &Transaction,
    org: &str,
    u: &User,
    password: &str,
    directory_id: Option<&str>,
) -> Result<()> {
    let r = tx.execute(
        "INSERT INTO users (id, org, login, name, role, password, disabled, created, origin,
         directory_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            u.id,
            org,
            u.login,
            u.name,
            u.role.name(),
            password,
            u.disabled,
            u.created,
            if directory_id.is_some() {
                "ldap"
            } else {
                "local"
            },
            directory_id
        ],
    );
    unique_login(r)
}

fn unique_login(r: rusqlite::Result<usize>) -> Result<()> {
    match r {
        Err(rusqlite::Error::SqliteFailure(e, _))
            if e.extended_code.get() == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE =>
        {
            Err(StoreError::LoginTaken)
        }
        r => {
            r?;
            Ok(())
        }
    }
}

fn user_in(tx: &Connection, org: &str, id: &str) -> Result<User> {
    tx.query_row(
        &format!("SELECT {USER} FROM users WHERE org = ?1 AND id = ?2"),
        [org, id],
        user_row,
    )
    .optional()?
    .ok_or(StoreError::NotFound)
}

fn account_in(tx: &Connection, id: &str) -> Result<Account> {
    Ok(tx.query_row(
        &format!(
            "SELECT {USER}, {ACCOUNT} FROM users JOIN orgs ON orgs.id = users.org
             WHERE users.id = ?1"
        ),
        [id],
        account_row,
    )?)
}

fn end_sessions(tx: &Transaction, user: &str, keep: Option<&[u8; 32]>) -> Result<()> {
    tx.execute(
        "DELETE FROM sessions WHERE user = ?1 AND (?2 IS NULL OR hash <> ?2)",
        params![user, keep],
    )?;
    Ok(())
}

const NO_TOTP: &str = "UPDATE users SET totp = NULL, totp_new = NULL, totp_step = 0 WHERE id = ?1";

/// Called after a change, before commit.
fn keep_an_owner(tx: &Transaction, org: &str) -> Result<()> {
    let owners: i64 = tx.query_row(
        "SELECT count(*) FROM users WHERE org = ?1 AND role = 'owner' AND disabled = 0",
        [org],
        |r| r.get(0),
    )?;
    if owners == 0 {
        return Err(StoreError::LastOwner);
    }
    Ok(())
}

fn changed(n: usize) -> Result<()> {
    if n == 0 {
        Err(StoreError::NotFound)
    } else {
        Ok(())
    }
}

impl Store for SqliteStore {
    fn ping(&self) -> Result<()> {
        self.read()
            .query_row("SELECT count(*) FROM meta", [], |_| Ok(()))?;
        Ok(())
    }

    fn server_secret(&self) -> [u8; 32] {
        self.secret
    }

    fn configured(&self) -> Result<bool> {
        Ok(self
            .read()
            .query_row("SELECT EXISTS (SELECT 1 FROM orgs)", [], |r| r.get(0))?)
    }

    fn create_org(
        &self,
        org: &Org,
        owner: &User,
        password: &str,
        first: bool,
        e: AuditEvent,
    ) -> Result<()> {
        self.write(|tx| {
            let any: bool = tx.query_row("SELECT EXISTS (SELECT 1 FROM orgs)", [], |r| r.get(0))?;
            if first && any {
                return Err(StoreError::AlreadyConfigured);
            }
            tx.execute(
                "INSERT INTO orgs (id, name, created) VALUES (?1, ?2, ?3)",
                params![org.id, org.name, owner.created],
            )?;
            insert_user(tx, &org.id, owner, password, None)?;
            self.append(tx, &e)
        })
    }

    fn account_by_login(&self, login: &str) -> Result<Option<(Account, String)>> {
        Ok(self
            .read()
            .prepare_cached(&format!(
                "SELECT {USER}, {ACCOUNT}, users.password
                 FROM users JOIN orgs ON orgs.id = users.org WHERE users.login = ?1"
            ))?
            .query_row([login], |r| Ok((account_row(r)?, r.get(12)?)))
            .optional()?)
    }

    fn session_create(
        &self,
        hash: &[u8; 32],
        user: &str,
        proof: &Proof,
        now: i64,
        e: AuditEvent,
    ) -> Result<()> {
        self.write(|tx| {
            tx.execute(
                "DELETE FROM sessions WHERE seen < ?1 OR created < ?2",
                [now - SESSION_IDLE, now - SESSION_MAX],
            )?;
            // The state may have changed while the password was being checked.
            changed(tx.execute(
                "UPDATE users SET last_login = ?1
                 WHERE id = ?2 AND disabled = 0 AND (totp IS NULL OR ?3)
                   AND (?4 IS NULL OR password = ?4)",
                params![now, user, proof.factor, proof.password],
            )?)?;
            tx.execute(
                "INSERT INTO sessions (hash, user, created, seen) VALUES (?1, ?2, ?3, ?3)",
                params![hash, user, now],
            )?;
            self.append(tx, &e)
        })
    }

    fn session_account(&self, hash: &[u8; 32], now: i64) -> Result<Option<Account>> {
        let found = self
            .read()
            .prepare_cached(&format!(
                "SELECT {USER}, {ACCOUNT}, sessions.seen
                 FROM sessions JOIN users ON users.id = sessions.user
                 JOIN orgs ON orgs.id = users.org
                 WHERE sessions.hash = ?1 AND users.disabled = 0
                   AND sessions.seen >= ?2 AND sessions.created >= ?3"
            ))?
            .query_row(params![hash, now - SESSION_IDLE, now - SESSION_MAX], |r| {
                Ok((account_row(r)?, r.get::<_, i64>(12)?))
            })
            .optional()?;
        let Some((account, seen)) = found else {
            return Ok(None);
        };
        if now - seen >= TOUCH {
            self.write(|tx| {
                tx.execute(
                    "UPDATE sessions SET seen = ?1 WHERE hash = ?2",
                    params![now, hash],
                )?;
                Ok(())
            })?;
        }
        Ok(Some(account))
    }

    fn session_delete(&self, hash: &[u8; 32], e: AuditEvent) -> Result<()> {
        self.write(|tx| {
            if tx.execute("DELETE FROM sessions WHERE hash = ?1", params![hash])? > 0 {
                self.append(tx, &e)?;
            }
            Ok(())
        })
    }

    fn users(&self, org: &str) -> Result<Vec<User>> {
        let c = self.read();
        let mut s = c.prepare_cached(&format!(
            "SELECT {USER} FROM users WHERE org = ?1 ORDER BY login"
        ))?;
        Ok(s.query_map([org], user_row)?.collect::<Result<_, _>>()?)
    }

    fn user_create(&self, org: &str, user: &User, password: &str, e: AuditEvent) -> Result<()> {
        self.write(|tx| {
            insert_user(tx, org, user, password, None)?;
            self.append(tx, &e)
        })
    }

    fn user_update(
        &self,
        org: &str,
        id: &str,
        patch: &UserPatch,
        actor: Role,
        e: AuditEvent,
    ) -> Result<User> {
        self.write(|tx| {
            let old = user_in(tx, org, id)?;
            if !actor.manages(old.role) || patch.role.is_some_and(|r| !actor.manages(r)) {
                return Err(StoreError::Forbidden);
            }
            // The next sign-in would undo it.
            let kept_there =
                patch.name.is_some() || patch.role.is_some() || patch.password.is_some();
            if old.origin == Origin::Ldap && kept_there {
                return Err(StoreError::Directory);
            }
            if patch.reset_totp {
                tx.execute(NO_TOTP, [id])?;
                tx.execute("DELETE FROM recovery WHERE user = ?1", [id])?;
            }
            tx.execute(
                "UPDATE users SET name = coalesce(?3, name), role = coalesce(?4, role),
                 password = coalesce(?5, password), disabled = coalesce(?6, disabled)
                 WHERE org = ?1 AND id = ?2",
                params![
                    org,
                    id,
                    patch.name,
                    patch.role.map(Role::name),
                    patch.password,
                    patch.disabled
                ],
            )?;
            keep_an_owner(tx, org)?;
            if patch.role.is_some()
                || patch.password.is_some()
                || patch.disabled == Some(true)
                || patch.reset_totp
            {
                end_sessions(tx, id, None)?;
            }
            self.append(tx, &e)?;
            user_in(tx, org, id)
        })
    }

    fn user_delete(&self, org: &str, id: &str, actor: Role, e: AuditEvent) -> Result<()> {
        self.write(|tx| {
            if !actor.manages(user_in(tx, org, id)?.role) {
                return Err(StoreError::Forbidden);
            }
            tx.execute("DELETE FROM users WHERE org = ?1 AND id = ?2", [org, id])?;
            keep_an_owner(tx, org)?;
            self.append(tx, &e)
        })
    }

    fn password_change(
        &self,
        org: &str,
        id: &str,
        password: &str,
        keep: &[u8; 32],
        e: AuditEvent,
    ) -> Result<()> {
        self.write(|tx| {
            changed(tx.execute(
                "UPDATE users SET password = ?3
                 WHERE org = ?1 AND id = ?2 AND origin = 'local'",
                [org, id, password],
            )?)?;
            end_sessions(tx, id, Some(keep))?;
            self.append(tx, &e)
        })
    }

    fn totp_begin(&self, org: &str, id: &str, secret: &[u8]) -> Result<()> {
        let sealed = self.ring.seal(&totp_context(org, id), secret)?;
        self.write(|tx| {
            if user_in(tx, org, id)?.totp {
                return Err(StoreError::TotpEnabled);
            }
            tx.execute(
                "UPDATE users SET totp_new = ?2 WHERE id = ?1",
                params![id, sealed],
            )?;
            Ok(())
        })
    }

    fn totp_confirm(
        &self,
        org: &str,
        id: &str,
        code: &Code,
        recovery: &[String],
        keep: &[u8; 32],
        e: AuditEvent,
    ) -> Result<bool> {
        self.write(|tx| {
            if user_in(tx, org, id)?.totp {
                return Err(StoreError::TotpEnabled);
            }
            let (secret, _) = self.totp_secret(tx, org, id, "totp_new")?;
            let Code::Time(code) = code else {
                return Ok(false);
            };
            let Some(step) = totp::check(&secret, *code, now(), 0) else {
                return Ok(false);
            };
            tx.execute(
                "UPDATE users SET totp = totp_new, totp_new = NULL, totp_step = ?2 WHERE id = ?1",
                params![id, step],
            )?;
            tx.execute("DELETE FROM recovery WHERE user = ?1", [id])?;
            for c in recovery {
                tx.execute(
                    "INSERT INTO recovery (user, hash) VALUES (?1, ?2)",
                    params![id, self.recovery_hash(id, &c.replace('-', ""))],
                )?;
            }
            end_sessions(tx, id, Some(keep))?;
            self.append(tx, &e)?;
            Ok(true)
        })
    }

    fn totp_use(&self, org: &str, id: &str, code: &Code, e: AuditEvent) -> Result<bool> {
        self.write(|tx| {
            let used = self.use_code(tx, org, id, code)?;
            if used == Some(true) {
                let left: i64 =
                    tx.query_row("SELECT count(*) FROM recovery WHERE user = ?1", [id], |r| {
                        r.get(0)
                    })?;
                self.append(tx, &e.details(serde_json::json!({ "left": left })))?;
            }
            Ok(used.is_some())
        })
    }

    fn totp_disable(
        &self,
        org: &str,
        id: &str,
        code: &Code,
        keep: &[u8; 32],
        e: AuditEvent,
    ) -> Result<bool> {
        self.write(|tx| {
            if self.use_code(tx, org, id, code)?.is_none() {
                return Ok(false);
            }
            tx.execute(NO_TOTP, [id])?;
            tx.execute("DELETE FROM recovery WHERE user = ?1", [id])?;
            end_sessions(tx, id, Some(keep))?;
            self.append(tx, &e)?;
            Ok(true)
        })
    }

    fn directory_sign_in(
        &self,
        org: Option<&str>,
        who: &DirectoryUser,
        ip: String,
    ) -> Result<Account> {
        self.write(|tx| {
            let org: String = tx
                .query_row(
                    "SELECT id FROM orgs WHERE ?1 IS NULL OR id = ?1 ORDER BY created, rowid LIMIT 1",
                    [org],
                    |r| r.get(0),
                )
                .optional()?
                .ok_or(StoreError::NotFound)?;
            let event = |action, id: &str, details| {
                let mut e = AuditEvent::system(action).target(id).details(details);
                e.org = Some(org.clone());
                e.ip = Some(ip.clone());
                e
            };
            let old = tx
                .query_row(
                    &format!("SELECT {USER} FROM users WHERE org = ?1 AND directory_id = ?2"),
                    [&org, &who.directory_id],
                    user_row,
                )
                .optional()?;
            let id = match old {
                Some(u) => {
                    let mut fields = Vec::new();
                    for (name, changed) in [
                        ("login", u.login != who.login),
                        ("name", u.name != who.name),
                        ("role", u.role != who.role),
                    ] {
                        fields.extend(changed.then_some(name));
                    }
                    if !fields.is_empty() {
                        unique_login(tx.execute(
                            "UPDATE users SET login = ?2, name = ?3, role = ?4 WHERE id = ?1",
                            [&u.id, &who.login, &who.name, who.role.name()],
                        ))?;
                        if u.role != who.role {
                            end_sessions(tx, &u.id, None)?;
                        }
                        let details = serde_json::json!({
                            "fields": fields, "role": who.role, "origin": "ldap",
                        });
                        self.append(tx, &event("user.update", &u.id, details))?;
                    }
                    u.id
                }
                None => {
                    let u = User {
                        id: crate::crypto::new_id(),
                        login: who.login.clone(),
                        name: who.name.clone(),
                        role: who.role,
                        disabled: false,
                        created: now(),
                        last_login: None,
                        totp: false,
                        origin: Origin::Ldap,
                    };
                    // An empty hash fits no password.
                    insert_user(tx, &org, &u, "", Some(&who.directory_id))?;
                    let details = serde_json::json!({ "role": who.role, "origin": "ldap" });
                    self.append(tx, &event("user.create", &u.id, details))?;
                    u.id
                }
            };
            account_in(tx, &id)
        })
    }

    fn directory_sessions(&self) -> Result<Vec<(String, User, String)>> {
        let c = self.read();
        let mut s = c.prepare_cached(&format!(
            "SELECT {USER}, users.org, users.directory_id FROM users
             WHERE origin = 'ldap' AND directory_id IS NOT NULL
               AND EXISTS (SELECT 1 FROM sessions WHERE sessions.user = users.id)"
        ))?;
        let rows = s.query_map([], |r| Ok((r.get(9)?, user_row(r)?, r.get(10)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn directory_change(&self, org: &str, id: &str, role: Option<Role>) -> Result<()> {
        self.write(|tx| {
            let mut e = match role {
                Some(role) => {
                    changed(tx.execute(
                        "UPDATE users SET role = ?3 WHERE org = ?1 AND id = ?2 AND origin = 'ldap'",
                        [org, id, role.name()],
                    )?)?;
                    AuditEvent::system("user.update").details(serde_json::json!({
                        "fields": ["role"], "role": role, "origin": "ldap",
                    }))
                }
                None => AuditEvent::system("directory.revoke"),
            }
            .target(id);
            e.org = Some(org.to_owned());
            end_sessions(tx, id, None)?;
            self.append(tx, &e)
        })
    }

    fn keys(&self, org: &str) -> Result<Vec<ApiKey>> {
        let c = self.read();
        let mut s = c.prepare_cached(&format!(
            "SELECT {KEY} FROM keys WHERE org = ?1 ORDER BY created, rowid"
        ))?;
        Ok(s.query_map([org], key_row)?.collect::<Result<_, _>>()?)
    }

    fn key_create(&self, k: &ApiKey, hash: &[u8; 32], e: AuditEvent) -> Result<()> {
        let json = |v: serde_json::Result<String>| v.map_err(anyhow::Error::from);
        let scopes = json(serde_json::to_string(&k.scopes))?;
        let origins = json(serde_json::to_string(&k.allowed_origins))?;
        self.write(|tx| {
            tx.execute(
                "INSERT INTO keys (id, org, name, prefix, hash, scopes, rate, origins, expires,
                 created) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    k.id,
                    k.org,
                    k.name,
                    k.prefix,
                    hash,
                    scopes,
                    k.rate_per_min,
                    origins,
                    k.expires_at,
                    k.created
                ],
            )?;
            self.append(tx, &e)
        })
    }

    fn key_delete(&self, org: &str, id: &str, e: AuditEvent) -> Result<()> {
        self.write(|tx| {
            changed(tx.execute("DELETE FROM keys WHERE org = ?1 AND id = ?2", [org, id])?)?;
            self.append(tx, &e)
        })
    }

    fn key_by_hash(&self, hash: &[u8; 32]) -> Result<Option<ApiKey>> {
        Ok(self
            .read()
            .prepare_cached(&format!("SELECT {KEY} FROM keys WHERE hash = ?1"))?
            .query_row(params![hash], key_row)
            .optional()?)
    }

    fn key_origins(&self, now: i64) -> Result<Vec<String>> {
        let c = self.read();
        let mut s =
            c.prepare_cached("SELECT origins FROM keys WHERE expires IS NULL OR expires > ?1")?;
        let mut out: Vec<String> = Vec::new();
        for list in s.query_map([now], |r| r.get::<_, String>(0))? {
            out.extend(serde_json::from_str::<Vec<String>>(&list?).unwrap_or_default());
        }
        out.sort_unstable();
        out.dedup();
        Ok(out)
    }

    fn places(&self, org: &str, user: &str) -> Result<Vec<Place>> {
        let c = self.read();
        let mut s = c.prepare_cached(
            "SELECT id, created, sealed FROM places WHERE org = ?1 AND user = ?2
             ORDER BY created, rowid",
        )?;
        let rows = s.query_map([org, user], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        rows.map(|r| Ok(self.place(org, user, r?)?)).collect()
    }

    fn place_create(&self, org: &str, user: &str, p: &Place, quota: u32) -> Result<()> {
        let sealed = self.seal_place(org, user, p)?;
        self.write(|tx| {
            let n: u32 = tx.query_row(
                "SELECT count(*) FROM places WHERE org = ?1 AND user = ?2",
                [org, user],
                |r| r.get(0),
            )?;
            if n >= quota {
                return Err(StoreError::Quota);
            }
            tx.execute(
                "INSERT INTO places (id, org, user, created, sealed) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![p.id, org, user, p.created, sealed],
            )?;
            Ok(())
        })
    }

    fn place_update(
        &self,
        org: &str,
        user: &str,
        id: &str,
        change: &dyn Fn(&mut PlaceData),
    ) -> Result<Place> {
        self.write(|tx| {
            let row = tx
                .query_row(
                    "SELECT id, created, sealed FROM places
                     WHERE org = ?1 AND user = ?2 AND id = ?3",
                    [org, user, id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?
                .ok_or(StoreError::NotFound)?;
            let mut p = self.place(org, user, row)?;
            change(&mut p.data);
            tx.execute(
                "UPDATE places SET sealed = ?4 WHERE org = ?1 AND user = ?2 AND id = ?3",
                params![org, user, id, self.seal_place(org, user, &p)?],
            )?;
            Ok(p)
        })
    }

    fn place_delete(&self, org: &str, user: &str, id: &str) -> Result<()> {
        self.write(|tx| {
            changed(tx.execute(
                "DELETE FROM places WHERE org = ?1 AND user = ?2 AND id = ?3",
                [org, user, id],
            )?)
        })
    }

    fn layers(&self, org: &str, who: &Reader) -> Result<Vec<LayerInfo>> {
        let c = self.read();
        let mut s = c.prepare_cached(&format!(
            "SELECT {LAYER} FROM layers WHERE org = ?1 ORDER BY created, rowid"
        ))?;
        let rows = s.query_map([org], layer_row)?;
        rows.filter(|r| r.as_ref().map_or(true, |r| r.access.allows(who)))
            .map(|r| Ok(self.layer_info(org, r?)?))
            .collect()
    }

    fn layer_get(&self, org: &str, who: &Reader, id: &str) -> Result<(LayerInfo, Vec<u8>)> {
        let mut c = self.read();
        // One moment for the access and the body.
        let tx = c.transaction()?;
        let info = self.visible(&tx, org, who, id)?;
        let sealed: Vec<u8> = tx
            .prepare_cached("SELECT sealed FROM layers WHERE org = ?1 AND id = ?2")?
            .query_row([org, id], |r| r.get(0))?;
        drop(tx);
        drop(c);
        let packed = self.ring.open(&layer_context(org, id, "body"), &sealed)?;
        let body = zstd::bulk::decompress(&packed, info.bytes as usize)
            .map_err(|_| anyhow!("damaged layer"))?;
        Ok((info, body))
    }

    fn layer_create(
        &self,
        org: &str,
        info: &LayerInfo,
        body: &[u8],
        quota: u32,
        e: AuditEvent,
    ) -> Result<()> {
        let (name, sealed) = self.seal_layer(org, info, body)?;
        self.write(|tx| {
            let n: u32 =
                tx.query_row("SELECT count(*) FROM layers WHERE org = ?1", [org], |r| {
                    r.get(0)
                })?;
            if n >= quota {
                return Err(StoreError::Quota);
            }
            let (role, users) = access_columns(tx, org, &info.access)?;
            tx.execute(
                "INSERT INTO layers (id, org, features, bytes, created, updated, name, sealed,
                 role, users) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    info.id,
                    org,
                    info.features as i64,
                    info.bytes as i64,
                    info.created,
                    info.updated,
                    name,
                    sealed,
                    role,
                    users
                ],
            )?;
            self.append(tx, &e)
        })
    }

    fn layer_replace(
        &self,
        org: &str,
        who: &Reader,
        info: &LayerInfo,
        body: &[u8],
        access: Option<&LayerAccess>,
        e: AuditEvent,
    ) -> Result<LayerInfo> {
        let (name, sealed) = self.seal_layer(org, info, body)?;
        self.write(|tx| {
            self.visible(tx, org, who, &info.id)?;
            if let Some(a) = access {
                set_access(tx, org, &info.id, a)?;
            }
            tx.execute(
                "UPDATE layers SET features = ?3, bytes = ?4, updated = ?5, name = ?6, sealed = ?7
                 WHERE org = ?1 AND id = ?2",
                params![
                    org,
                    info.id,
                    info.features as i64,
                    info.bytes as i64,
                    info.updated,
                    name,
                    sealed
                ],
            )?;
            self.append(tx, &e)?;
            self.visible(tx, org, &EVERYTHING, &info.id)
        })
    }

    fn layer_access(
        &self,
        org: &str,
        who: &Reader,
        id: &str,
        access: &LayerAccess,
        e: AuditEvent,
    ) -> Result<LayerInfo> {
        self.write(|tx| {
            self.visible(tx, org, who, id)?;
            set_access(tx, org, id, access)?;
            self.append(tx, &e)?;
            self.visible(tx, org, &EVERYTHING, id)
        })
    }

    fn layer_delete(&self, org: &str, who: &Reader, id: &str, e: AuditEvent) -> Result<()> {
        self.write(|tx| {
            self.visible(tx, org, who, id)?;
            tx.execute("DELETE FROM layers WHERE org = ?1 AND id = ?2", [org, id])?;
            self.append(tx, &e)
        })
    }

    fn first_org(&self) -> Result<Option<String>> {
        Ok(self
            .read()
            .query_row(FIRST_ORG, [], |r| r.get(0))
            .optional()?)
    }

    fn source_access(&self) -> Result<SourceAccess> {
        let c = self.read();
        let mut s = c.prepare_cached("SELECT source, access FROM source_access")?;
        let rows = s.query_map([], |r| {
            let access: Option<String> = r.get(1)?;
            Ok((r.get(0)?, access.map(|a| access_or_owner(&a))))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn source_access_set(
        &self,
        org: &str,
        source: &str,
        access: Option<&LayerAccess>,
        e: AuditEvent,
    ) -> Result<()> {
        self.write(|tx| {
            if let Some(a) = access {
                access_columns(tx, org, a)?;
            }
            let access = access.map(serde_json::to_string).transpose();
            tx.execute(
                "INSERT OR REPLACE INTO source_access (source, access) VALUES (?1, ?2)",
                params![source, access.map_err(anyhow::Error::from)?],
            )?;
            self.append(tx, &e)
        })
    }

    fn source_forget(&self, source: &str, e: AuditEvent) -> Result<()> {
        self.write(|tx| {
            tx.execute("DELETE FROM source_access WHERE source = ?1", [source])?;
            tx.execute("DELETE FROM themes WHERE source = ?1", [source])?;
            self.append(tx, &e)
        })
    }

    fn themes(&self) -> Result<Vec<Theme>> {
        let c = self.read();
        let mut s = c.prepare_cached("SELECT body FROM themes ORDER BY seq")?;
        let rows = s.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for body in rows {
            // One from a newer server is left out, like an unknown job.
            out.extend(serde_json::from_str(&body?).ok());
        }
        Ok(out)
    }

    fn theme_put(&self, org: &str, t: &Theme, quota: usize, e: AuditEvent) -> Result<()> {
        let body = serde_json::to_string(t).map_err(anyhow::Error::from)?;
        self.write(|tx| {
            if let Some(a) = &t.access {
                access_columns(tx, org, a)?;
            }
            tx.execute(
                "INSERT INTO themes (id, source, body) VALUES (?1, ?2, ?3)
                 ON CONFLICT (id) DO UPDATE SET source = excluded.source, body = excluded.body",
                params![t.id, t.source, body],
            )?;
            let n: i64 = tx.query_row("SELECT count(*) FROM themes", [], |r| r.get(0))?;
            if n as usize > quota {
                return Err(StoreError::Quota);
            }
            self.append(tx, &e)
        })
    }

    fn theme_delete(&self, id: &str, e: AuditEvent) -> Result<()> {
        self.write(|tx| {
            changed(tx.execute("DELETE FROM themes WHERE id = ?1", [id])?)?;
            self.append(tx, &e)
        })
    }

    fn change_add(&self, c: &Change) -> Result<()> {
        self.write(|tx| {
            tx.execute(
                "INSERT INTO changes (time, actor, kind, action, target, version, previous,
                 package, older, error) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    c.time, c.actor, c.kind, c.action, c.target, c.version, c.previous, c.package,
                    c.older, c.error
                ],
            )?;
            tx.execute(
                "DELETE FROM changes WHERE seq <= (SELECT max(seq) FROM changes) - ?1",
                [CHANGES],
            )?;
            Ok(())
        })
    }

    fn changes(&self, limit: u32) -> Result<Vec<Change>> {
        let c = self.read();
        let mut s = c.prepare_cached(
            "SELECT seq, time, actor, kind, action, target, version, previous, package, older,
             error FROM changes ORDER BY seq DESC LIMIT ?1",
        )?;
        let rows = s.query_map([limit], |r| {
            Ok(Change {
                id: r.get(0)?,
                time: r.get(1)?,
                actor: r.get(2)?,
                kind: r.get(3)?,
                action: r.get(4)?,
                target: r.get(5)?,
                version: r.get(6)?,
                previous: r.get(7)?,
                package: r.get(8)?,
                older: r.get(9)?,
                error: r.get(10)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn fact(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .read()
            .query_row("SELECT value FROM facts WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?)
    }

    fn fact_set(&self, key: &str, value: &str) -> Result<()> {
        self.write(|tx| {
            tx.execute(
                "INSERT OR REPLACE INTO facts (key, value) VALUES (?1, ?2)",
                [key, value],
            )?;
            Ok(())
        })
    }

    fn updates_token(&self, url: &str) -> Result<Option<Zeroizing<String>>> {
        let Some(sealed) = self.fact(&format!("{UPDATES_TOKEN}{url}"))? else {
            return Ok(None);
        };
        let raw = open_fact(&self.ring, &token_context(url), &sealed);
        let raw = raw.context("the token of the repository")?;
        let text = std::str::from_utf8(&raw).context("the token of the repository")?;
        Ok(Some(Zeroizing::new(text.to_owned())))
    }

    fn updates_token_set(&self, url: &str, token: Option<&str>, e: AuditEvent) -> Result<()> {
        let sealed = token
            .map(|t| seal_fact(&self.ring, &token_context(url), t.as_bytes()))
            .transpose()?;
        self.write(|tx| {
            tx.execute(
                "DELETE FROM facts WHERE substr(key, 1, length(?1)) = ?1",
                [UPDATES_TOKEN],
            )?;
            if let Some(v) = &sealed {
                tx.execute(
                    "INSERT INTO facts (key, value) VALUES (?1, ?2)",
                    [&format!("{UPDATES_TOKEN}{url}"), v],
                )?;
            }
            self.append(tx, &e)
        })
    }

    fn jobs(&self) -> Result<Vec<Job>> {
        let c = self.read();
        let mut s = c.prepare_cached(
            "SELECT id, org, spec, state, done, total, error, created, actor FROM jobs ORDER BY seq",
        )?;
        let rows = s.query_map([], |r| {
            let (spec, state): (String, String) = (r.get(2)?, r.get(3)?);
            // A job of an unknown kind (damage, downgrade) is left out.
            let Ok(spec) = serde_json::from_str(&spec) else {
                return Ok(None);
            };
            Ok(Some(Job {
                id: r.get(0)?,
                org: r.get(1)?,
                spec,
                state: JobState::ALL
                    .into_iter()
                    .find(|s| s.name() == state)
                    .unwrap_or(JobState::Failed),
                done: r.get::<_, i64>(4)? as u64,
                total: r.get::<_, i64>(5)? as u64,
                error: r.get(6)?,
                created: r.get(7)?,
                actor: r.get(8)?,
            }))
        })?;
        Ok(rows
            .filter_map(Result::transpose)
            .collect::<Result<_, _>>()?)
    }

    fn job_put(&self, j: &Job, e: Option<AuditEvent>) -> Result<()> {
        let spec = serde_json::to_string(&j.spec).map_err(anyhow::Error::from)?;
        self.write(|tx| {
            tx.execute(
                "INSERT INTO jobs (id, org, spec, state, done, total, error, created, actor)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT (id) DO UPDATE SET state = excluded.state, done = excluded.done,
                 total = excluded.total, error = excluded.error",
                params![
                    j.id,
                    j.org,
                    spec,
                    j.state.name(),
                    j.done as i64,
                    j.total as i64,
                    j.error,
                    j.created,
                    j.actor
                ],
            )?;
            tx.execute(
                "DELETE FROM jobs WHERE state IN ('done', 'failed', 'cancelled')
                 AND seq <= (SELECT max(seq) FROM jobs) - ?1",
                [JOBS],
            )?;
            match e {
                Some(e) => self.append(tx, &e),
                None => Ok(()),
            }
        })
    }

    fn audit(&self, e: AuditEvent) -> Result<()> {
        self.write(|tx| self.append(tx, &e))
    }

    fn audit_list(&self, org: &str, before: Option<i64>, limit: u32) -> Result<Vec<AuditRecord>> {
        let c = self.read();
        let mut s = c.prepare_cached(
            "SELECT seq, time, actor, actor_id, actor_name, action, target, ip, details FROM audit
             WHERE seq < ?2 AND (org = ?1 OR (org IS NULL AND action GLOB 'dataset.*'))
             ORDER BY seq DESC LIMIT ?3",
        )?;
        let rows = s.query_map(params![org, before.unwrap_or(i64::MAX), limit], |r| {
            Ok(AuditRecord {
                seq: r.get(0)?,
                time: r.get(1)?,
                actor: r.get(2)?,
                actor_id: r.get(3)?,
                actor_name: r.get(4)?,
                action: r.get(5)?,
                target: r.get(6)?,
                ip: r.get(7)?,
                details: serde_json::from_str(&r.get::<_, String>(8)?).unwrap_or_default(),
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn audit_verify(&self) -> Result<AuditCheck> {
        let mut c = self.read();
        // One snapshot for the rows and the head.
        let tx = c.transaction()?;
        let mut s = tx.prepare(
            "SELECT seq, time, org, actor, actor_id, actor_name, action, target, ip, details, hash
             FROM audit ORDER BY seq",
        )?;
        let mut rows = s.query([])?;
        let (mut last, mut prev) = (0i64, Vec::new());
        while let Some(r) = rows.next()? {
            let row = AuditRow {
                seq: r.get(0)?,
                time: r.get(1)?,
                org: r.get(2)?,
                actor: r.get(3)?,
                actor_id: r.get(4)?,
                actor_name: r.get(5)?,
                action: r.get(6)?,
                target: r.get(7)?,
                ip: r.get(8)?,
                details: r.get(9)?,
            };
            let hash: Vec<u8> = r.get(10)?;
            if row.seq != last + 1 || row.hash(&self.audit_key, &prev) != hash {
                return Ok(AuditCheck::Broken { seq: last + 1 });
            }
            (last, prev) = (row.seq, hash);
        }
        let head: Option<Vec<u8>> = tx
            .query_row("SELECT value FROM meta WHERE key = 'audit_head'", [], |r| {
                r.get(0)
            })
            .optional()?;
        let ok = match head {
            Some(h) => h == head_mac(&self.audit_key, last, &prev),
            None => last == 0,
        };
        Ok(if ok {
            AuditCheck::Intact {
                entries: last as u64,
            }
        } else {
            AuditCheck::Broken { seq: last + 1 }
        })
    }

    fn snapshot(&self, to: &Path) -> Result<()> {
        let to = to.to_str().context("the path is not UTF-8")?;
        // An own connection, so that nobody waits for the copy.
        connect(&self.path)?.execute("VACUUM INTO ?1", [to])?;
        Ok(())
    }
}
