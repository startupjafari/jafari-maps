//! Offline and online maintenance of the server's own data: backup, restore,
//! key rotation, new organizations, checking the audit log.
//!
//! Map data is not part of a backup: it is built from its sources again or
//! installed from packages. The data engine is: its settings and sealed keys,
//! and the layers, because imported files and old versions cannot be
//! downloaded again. The
//! positions of devices are not, on purpose: what was deleted, or is too old to
//! be kept, must not live on in copies. The
//! encryption keys are not either, on purpose: a stolen backup must stay
//! unreadable. Keep the key file separately; without it a backup is useless.

use crate::config::{Config, KeySource};
use crate::crypto::{self, Keyring};
use crate::sources::Sealer;
use crate::store::{ActorKind, AuditCheck, AuditEvent, SqliteStore, Store};
use anyhow::{Context, bail, ensure};
use dataengine::Secrets;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::path::{Path, PathBuf};

const DB: &str = "maps.db";
const INFO: &str = "backup.json";
const ENGINE: &str = "engine";

/// Written next to the copy of the database.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct BackupInfo {
    pub format: u32,
    pub created: String,
    pub schema: i64,
    pub bytes: u64,
    pub blake3: String,
    /// Ids of the keys present when the copy was made; not the keys.
    pub key_ids: Vec<u32>,
    /// Files of the data engine; none in backups of format 1.
    #[serde(default)]
    pub engine: Vec<EngineFile>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct EngineFile {
    /// `engine.db` or `sources/<id>.db`.
    pub file: String,
    pub bytes: u64,
    pub blake3: String,
}

/// Every file of a copied engine, in a fixed order.
fn engine_files(dir: &Path) -> anyhow::Result<Vec<EngineFile>> {
    let mut names = Vec::new();
    for sub in ["", "sources"] {
        let at = dir.join(sub);
        if !at.exists() {
            continue;
        }
        for e in std::fs::read_dir(&at)? {
            let e = e?;
            let name = e.file_name();
            let name = name.to_str().context("a file name is not UTF-8")?;
            if e.metadata()?.is_file() && name.ends_with(".db") {
                names.push(Path::new(sub).join(name));
            }
        }
    }
    names.sort();
    let file = |n: &PathBuf| {
        let p = dir.join(n);
        Ok(EngineFile {
            file: n.to_str().context("a file name is not UTF-8")?.to_owned(),
            bytes: std::fs::metadata(&p)?.len(),
            blake3: hash_file(&p)?,
        })
    };
    names.iter().map(file).collect()
}

/// Proves that the keys of sources in a copy can be read.
fn verify_engine(dir: &Path, ring: Keyring) -> anyhow::Result<()> {
    let old = Sealer(ring);
    dataengine::reseal(dir, &|sealed| {
        old.open(sealed)?;
        Ok(sealed.to_vec())
    })
    .context("the keys of the data sources")?;
    Ok(())
}

/// One process at a time may serve or replace a state directory.
pub(crate) struct StateLock(#[allow(dead_code, reason = "held for its lock")] File);

pub(crate) fn lock_state(dir: &Path) -> anyhow::Result<StateLock> {
    create_private_dir(dir)?;
    let path = dir.join("server.lock");
    let f = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .with_context(|| format!("cannot open {}", path.display()))?;
    f.try_lock().with_context(|| {
        format!(
            "{} is in use by a running server or another command",
            dir.display()
        )
    })?;
    Ok(StateLock(f))
}

pub(crate) fn create_private_dir(dir: &Path) -> anyhow::Result<()> {
    if dir.is_dir() {
        return Ok(());
    }
    let mut b = std::fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b.create(dir)
        .with_context(|| format!("cannot create {}", dir.display()))
}

pub(crate) fn open_store(config: &Config) -> anyhow::Result<SqliteStore> {
    let db = config.database();
    // A new key next to an old database would hide that the real one is lost.
    let ring = Keyring::load(&config.key_source(), !db.exists())?;
    SqliteStore::open(&db, ring)
}

fn open_existing(config: &Config) -> anyhow::Result<SqliteStore> {
    ensure!(
        config.database().exists(),
        "there is no database in {}",
        config.state_dir.display()
    );
    open_store(config)
}

fn hash_file(p: &Path) -> anyhow::Result<String> {
    let mut h = blake3::Hasher::new();
    h.update_reader(File::open(p)?)?;
    Ok(h.finalize().to_hex().to_string())
}

/// Copies the database and the data engine into the new directory `out`. The server may keep
/// running: each copy is one consistent moment, and the engine drops what its
/// main file does not know of. The copy is opened, decrypted
/// and checked before it is published under its name.
pub fn backup(config: &Config, out: &Path) -> anyhow::Result<BackupInfo> {
    ensure!(!out.exists(), "{} already exists", out.display());
    let store = open_existing(config)?;
    let parent = match out.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    std::fs::create_dir_all(parent)?;
    let tmp = tempfile::Builder::new()
        .prefix(".backup-")
        .tempdir_in(parent)?;
    let copy = tmp.path().join(DB);
    store.snapshot(&copy)?;
    drop(store);

    let ring = Keyring::load(&config.key_source(), false)?;
    let key_ids = ring.ids();
    verify_copy(&copy, ring)?;
    make_private(&copy)?;
    let engine = tmp.path().join(ENGINE);
    if config.engine_dir().join("engine.db").exists() {
        dataengine::snapshot(&config.engine_dir(), &engine)?;
        verify_engine(&engine, Keyring::load(&config.key_source(), false)?)?;
    }
    let info = BackupInfo {
        format: 2,
        created: crate::api::time(crate::store::now()),
        schema: SqliteStore::schema_version(),
        bytes: std::fs::metadata(&copy)?.len(),
        blake3: hash_file(&copy)?,
        key_ids,
        engine: engine_files(&engine)?,
    };
    std::fs::write(tmp.path().join(INFO), serde_json::to_vec_pretty(&info)?)?;
    for f in [DB, INFO] {
        File::open(tmp.path().join(f))?.sync_all()?;
    }
    for f in &info.engine {
        File::open(engine.join(&f.file))?.sync_all()?;
    }
    std::fs::rename(tmp.keep(), out)?;
    Ok(info)
}

fn make_private(p: &Path) -> anyhow::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o600))?;
    }
    let _ = p;
    Ok(())
}

/// Opens the file, checks everything in it and leaves it as a single file.
fn verify_copy(db: &Path, ring: Keyring) -> anyhow::Result<()> {
    SqliteStore::open(db, ring)?.verify()?;
    // Closing the last connection folds the write-ahead log back.
    for ext in ["-wal", "-shm"] {
        let mut p = db.as_os_str().to_owned();
        p.push(ext);
        ensure!(!Path::new(&p).exists(), "the copy is still in use");
    }
    Ok(())
}

/// Replaces the database and the data engine with a backup. The server must
/// be stopped. What was there is kept next to them; the path of the old
/// database is returned.
///
/// All sessions end. API keys and users deleted after the backup was made
/// exist again: review them.
pub fn restore(config: &Config, from: &Path) -> anyhow::Result<Option<PathBuf>> {
    let info: BackupInfo = serde_json::from_slice(
        &std::fs::read(from.join(INFO)).with_context(|| format!("{}", from.display()))?,
    )
    .context(INFO)?;
    ensure!(
        (1..=2).contains(&info.format),
        "unknown backup format {}",
        info.format
    );
    ensure!(
        info.schema <= SqliteStore::schema_version(),
        "the backup is from a newer server"
    );
    let _lock = lock_state(&config.state_dir)?;
    let tmp = tempfile::Builder::new()
        .prefix(".restore-")
        .tempdir_in(&config.state_dir)?;
    let copy = tmp.path().join(DB);
    std::fs::copy(from.join(DB), &copy)?;
    ensure!(
        hash_file(&copy)? == info.blake3,
        "the backup is damaged: its checksum differs"
    );
    make_private(&copy)?;
    // Never create a key here: without the old one nothing can be read.
    verify_copy(&copy, Keyring::load(&config.key_source(), false)?)?;
    {
        let s = SqliteStore::open(&copy, Keyring::load(&config.key_source(), false)?)?;
        let e = AuditEvent::system("backup.restore")
            .details(serde_json::json!({ "backup": info.created }));
        s.after_restore(e)?;
    }
    File::open(&copy)?.sync_all()?;
    let engine = tmp.path().join(ENGINE);
    for f in &info.engine {
        let plain = f.file.strip_prefix("sources/").unwrap_or(&f.file);
        ensure!(
            crate::data::plain(plain, 100),
            "a bad file name in the backup"
        );
        let to = engine.join(&f.file);
        create_private_dir(to.parent().unwrap_or(&engine))?;
        std::fs::copy(from.join(ENGINE).join(&f.file), &to)?;
        make_private(&to)?;
        ensure!(
            hash_file(&to)? == f.blake3,
            "the backup is damaged: the checksum of {} differs",
            f.file
        );
        File::open(&to)?.sync_all()?;
    }
    if !info.engine.is_empty() {
        verify_engine(&engine, Keyring::load(&config.key_source(), false)?)?;
    }

    // The engine first: if this stops half-way, the old database with its
    // sessions and rights is still there and the command can be repeated.
    let current = config.engine_dir();
    if current.exists() {
        let aside = format!("engine-before-restore-{}", crate::store::now());
        std::fs::rename(&current, config.state_dir.join(aside))?;
    }
    if engine.exists() {
        std::fs::rename(&engine, &current)?;
    }
    let db = config.database();
    let mut kept = None;
    if db.exists() {
        // Folds the write-ahead log into the file, which then moves alone.
        // An unreadable database is moved as it is.
        if let Ok(ring) = Keyring::load(&config.key_source(), false) {
            let _ = SqliteStore::open(&db, ring);
        }
        let aside = config
            .state_dir
            .join(format!("maps-before-restore-{}.db", crate::store::now()));
        for ext in ["", "-wal", "-shm"] {
            let with = |p: &Path| {
                let mut s = p.as_os_str().to_owned();
                s.push(ext);
                PathBuf::from(s)
            };
            if with(&db).exists() {
                std::fs::rename(with(&db), with(&aside))?;
            }
        }
        kept = Some(aside);
    }
    std::fs::rename(&copy, &db)?;
    File::open(&config.state_dir)?.sync_all()?;
    Ok(kept)
}

/// Encrypts all stored data with a new key; the server must be stopped.
/// Returns the number of values encrypted again.
///
/// With a key file, a key is generated and added first, so an interruption
/// at any point leaves everything readable. With `drop_old` the earlier keys
/// are then removed: earlier backups can no longer be read without them.
/// With keys given inline, append the new one to the list before the call.
pub fn rotate_keys(config: &Config, drop_old: bool) -> anyhow::Result<u64> {
    let _lock = lock_state(&config.state_dir)?;
    ensure!(config.database().exists(), "there is no database yet");
    let source = config.key_source();
    if let KeySource::File(path) = &source {
        let mut ring = Keyring::load(&source, false)?;
        // Prove that the current keys work before adding to them.
        drop(open_existing(config)?);
        ring.add_key();
        ring.save(path)?;
    }
    let store = open_existing(config)?;
    let mut n = store.reseal()?;
    store.verify()?;
    drop(store);
    // Before any old key is dropped.
    let sealer = Sealer(Keyring::load(&source, false)?);
    n += dataengine::reseal(&config.engine_dir(), &|old| sealer.seal(&sealer.open(old)?))?;
    n += crate::tracks::store::reseal(&config.tracks(), Keyring::load(&source, false)?)?;
    if let KeySource::File(path) = &source
        && drop_old
    {
        let mut ring = Keyring::load(&source, false)?;
        ring.retire_old();
        ring.save(path)?;
    }
    Ok(n)
}

/// Creates another organization with its owner; works beside a running
/// server. There is no HTTP request for it: organizations do not know of
/// each other.
pub fn create_org(
    config: &Config,
    organization: &str,
    login: &str,
    name: &str,
    password: &str,
) -> anyhow::Result<String> {
    let a = crate::api::account::new_account(organization, login, name)
        .map_err(|e| anyhow::anyhow!(e.message))?;
    crypto::check_password(&a.user.login, password).map_err(anyhow::Error::msg)?;
    let hash = crypto::hash_password(password)?;
    create_private_dir(&config.state_dir)?;
    let e = crate::api::account::setup_event(&a, ActorKind::System, None);
    open_store(config)?.create_org(&a.org, &a.user, &hash, false, e)?;
    Ok(a.org.id)
}

/// Keeps, or with `None` forgets, the token for the repository of updates at
/// `url`; works beside a running server.
pub fn updates_token(config: &Config, url: &str, token: Option<&str>) -> anyhow::Result<()> {
    ensure!(
        token.is_none_or(crate::api::updates::token_ok),
        "a token is 1 to 2048 printable latin characters without spaces"
    );
    let action = match token {
        Some(_) => "updates.token",
        None => "updates.token.delete",
    };
    let e = AuditEvent::system(action).target(url);
    Ok(open_existing(config)?.updates_token_set(url, token, e)?)
}

/// Checks the whole audit log; returns the number of entries.
pub fn verify_audit(config: &Config) -> anyhow::Result<u64> {
    match open_existing(config)?.audit_verify()? {
        AuditCheck::Intact { entries } => Ok(entries),
        AuditCheck::Broken { seq } => bail!("the audit log was altered at entry {seq}"),
    }
}
