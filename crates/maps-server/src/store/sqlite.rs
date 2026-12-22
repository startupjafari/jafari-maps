//! The store of a standalone server: one SQLite file in WAL mode.

use super::*;
use crate::crypto::{Keyring, random};
use anyhow::{Context, anyhow, bail};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, Transaction, params};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

/// Applied in order; `PRAGMA user_version` counts them. Never edit a
/// published step, add a new one.
const MIGRATIONS: &[&str] = &["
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
"];

const READERS: usize = 4;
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
            let mut s = c.prepare("SELECT org, id FROM layers")?;
            s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
                .collect::<Result<Vec<_>, _>>()?
        };
        for (org, id) in ids {
            self.layer_get(&org, &id)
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
            self.append(tx, &AuditEvent::system("keys.rotate"))
        })
        .map_err(|e| anyhow!("{e:#}"))?;
        let c = lock(&self.writer);
        // Remove pages with the old ciphertext from the file and the log.
        c.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")?;
        Ok(n)
    }

    /// Sessions do not survive a restore: some may have been closed since.
    pub fn drop_sessions(&self, e: AuditEvent) -> Result<()> {
        self.write(|tx| {
            tx.execute("DELETE FROM sessions", [])?;
            self.append(tx, &e)
        })
    }
}

fn lock(m: &Mutex<Connection>) -> MutexGuard<'_, Connection> {
    // A panic cannot leave a transaction open: dropping it rolls back.
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn create_private(path: &Path) -> anyhow::Result<()> {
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

fn layer_context(org: &str, id: &str, part: &str) -> String {
    format!("layers/{org}/{id}/{part}")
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
}

const LAYER: &str = "id, features, bytes, created, updated, name";

fn layer_row(r: &Row) -> rusqlite::Result<LayerRow> {
    Ok(LayerRow {
        id: r.get(0)?,
        features: r.get(1)?,
        bytes: r.get(2)?,
        created: r.get(3)?,
        updated: r.get(4)?,
        name: r.get(5)?,
    })
}

const USER: &str = "users.id, users.login, users.name, users.role, users.disabled, users.created, users.last_login";

fn user_row(r: &Row) -> rusqlite::Result<User> {
    let role: String = r.get(3)?;
    Ok(User {
        id: r.get(0)?,
        login: r.get(1)?,
        name: r.get(2)?,
        // An unknown role (damage, downgrade) gets the least rights.
        role: Role::ALL
            .into_iter()
            .find(|x| x.name() == role)
            .unwrap_or(Role::Viewer),
        disabled: r.get(4)?,
        created: r.get(5)?,
        last_login: r.get(6)?,
    })
}

fn account_row(r: &Row) -> rusqlite::Result<Account> {
    Ok(Account {
        user: user_row(r)?,
        org: Org {
            id: r.get(7)?,
            name: r.get(8)?,
        },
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

fn insert_user(tx: &Transaction, org: &str, u: &User, password: &str) -> Result<()> {
    let r = tx.execute(
        "INSERT INTO users (id, org, login, name, role, password, disabled, created)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            u.id,
            org,
            u.login,
            u.name,
            u.role.name(),
            password,
            u.disabled,
            u.created
        ],
    );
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
            insert_user(tx, &org.id, owner, password)?;
            self.append(tx, &e)
        })
    }

    fn account_by_login(&self, login: &str) -> Result<Option<(Account, String)>> {
        Ok(self
            .read()
            .prepare_cached(&format!(
                "SELECT {USER}, orgs.id, orgs.name, users.password
                 FROM users JOIN orgs ON orgs.id = users.org WHERE users.login = ?1"
            ))?
            .query_row([login], |r| Ok((account_row(r)?, r.get(9)?)))
            .optional()?)
    }

    fn session_create(&self, hash: &[u8; 32], user: &str, now: i64, e: AuditEvent) -> Result<()> {
        self.write(|tx| {
            tx.execute(
                "DELETE FROM sessions WHERE seen < ?1 OR created < ?2",
                [now - SESSION_IDLE, now - SESSION_MAX],
            )?;
            // The state may have changed while the password was being checked.
            changed(tx.execute(
                "UPDATE users SET last_login = ?1 WHERE id = ?2 AND disabled = 0",
                params![now, user],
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
                "SELECT {USER}, orgs.id, orgs.name, sessions.seen
                 FROM sessions JOIN users ON users.id = sessions.user
                 JOIN orgs ON orgs.id = users.org
                 WHERE sessions.hash = ?1 AND users.disabled = 0
                   AND sessions.seen >= ?2 AND sessions.created >= ?3"
            ))?
            .query_row(params![hash, now - SESSION_IDLE, now - SESSION_MAX], |r| {
                Ok((account_row(r)?, r.get::<_, i64>(9)?))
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
            insert_user(tx, org, user, password)?;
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
            if patch.role.is_some() || patch.password.is_some() || patch.disabled == Some(true) {
                tx.execute("DELETE FROM sessions WHERE user = ?1", [id])?;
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
                "UPDATE users SET password = ?3 WHERE org = ?1 AND id = ?2",
                [org, id, password],
            )?)?;
            tx.execute(
                "DELETE FROM sessions WHERE user = ?1 AND hash <> ?2",
                params![id, keep],
            )?;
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

    fn layers(&self, org: &str) -> Result<Vec<LayerInfo>> {
        let c = self.read();
        let mut s = c.prepare_cached(&format!(
            "SELECT {LAYER} FROM layers WHERE org = ?1 ORDER BY created, rowid"
        ))?;
        let rows = s.query_map([org], layer_row)?;
        rows.map(|r| Ok(self.layer_info(org, r?)?)).collect()
    }

    fn layer_get(&self, org: &str, id: &str) -> Result<(LayerInfo, Vec<u8>)> {
        let (row, sealed) = self
            .read()
            .prepare_cached(&format!(
                "SELECT {LAYER}, sealed FROM layers WHERE org = ?1 AND id = ?2"
            ))?
            .query_row([org, id], |r| Ok((layer_row(r)?, r.get::<_, Vec<u8>>(6)?)))
            .optional()?
            .ok_or(StoreError::NotFound)?;
        let info = self.layer_info(org, row)?;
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
            tx.execute(
                "INSERT INTO layers (id, org, features, bytes, created, updated, name, sealed)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    info.id,
                    org,
                    info.features as i64,
                    info.bytes as i64,
                    info.created,
                    info.updated,
                    name,
                    sealed
                ],
            )?;
            self.append(tx, &e)
        })
    }

    fn layer_replace(
        &self,
        org: &str,
        info: &LayerInfo,
        body: &[u8],
        e: AuditEvent,
    ) -> Result<LayerInfo> {
        let (name, sealed) = self.seal_layer(org, info, body)?;
        self.write(|tx| {
            changed(tx.execute(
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
            )?)?;
            self.append(tx, &e)?;
            let row = tx.query_row(
                &format!("SELECT {LAYER} FROM layers WHERE org = ?1 AND id = ?2"),
                [org, &info.id],
                layer_row,
            )?;
            Ok(self.layer_info(org, row)?)
        })
    }

    fn layer_delete(&self, org: &str, id: &str, e: AuditEvent) -> Result<()> {
        self.write(|tx| {
            changed(tx.execute("DELETE FROM layers WHERE org = ?1 AND id = ?2", [org, id])?)?;
            self.append(tx, &e)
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
