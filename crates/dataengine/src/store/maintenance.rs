//! Work on the files without an [`crate::Engine`]: a copy and a new key.

use super::{connect, create_dir, create_private, lock_dir, sources_dir};
use crate::Result;
use anyhow::Context;
use rusqlite::OpenFlags;
use std::path::Path;

/// A copy that a new engine can open; a working one is not disturbed.
///
/// `engine.db` goes first: what the other files have on top of it is removed
/// when the copy is opened, like after a crash.
pub fn snapshot(dir: &Path, to: &Path) -> Result<()> {
    let from = sources_dir(dir);
    create_dir(&sources_dir(to))?;
    if !dir.join("engine.db").exists() {
        return Ok(());
    }
    copy(&dir.join("engine.db"), &to.join("engine.db"))?;
    let entries = match std::fs::read_dir(&from) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(anyhow::Error::new(e).context("sources").into()),
    };
    for e in entries {
        let path = e.context("sources")?.path();
        if path.extension().is_some_and(|e| e == "db")
            && let Some(name) = path.file_name()
        {
            // A source removed meanwhile is not an error.
            if let Err(e) = copy(&path, &sources_dir(to).join(name))
                && path.exists()
            {
                return Err(e.into());
            }
        }
    }
    Ok(())
}

fn copy(from: &Path, to: &Path) -> anyhow::Result<()> {
    anyhow::ensure!(!to.exists(), "{} exists", to.display());
    let c = rusqlite::Connection::open_with_flags(
        from,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    c.busy_timeout(std::time::Duration::from_secs(10))?;
    // SQLite accepts an empty file, so it never exists with wider rights.
    create_private(to)?;
    c.execute("VACUUM INTO ?1", [to.to_str().context("path")?])
        .with_context(|| format!("cannot copy to {}", to.display()))?;
    Ok(())
}

/// Seals all keys of sources again, all or none. Nobody may use the directory.
pub fn reseal(dir: &Path, again: &dyn Fn(&[u8]) -> anyhow::Result<Vec<u8>>) -> Result<u64> {
    let path = dir.join("engine.db");
    if !path.exists() {
        return Ok(0);
    }
    let _lock = lock_dir(dir)?;
    let mut c = connect(&path)?;
    c.pragma_update(None, "secure_delete", true)?;
    let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let keys: Vec<(String, Vec<u8>)> = tx
        .prepare("SELECT id, key FROM sources WHERE key IS NOT NULL")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, key) in &keys {
        let key = again(key).with_context(|| format!("the key of {id}"))?;
        tx.execute(
            "UPDATE sources SET key = ?2 WHERE id = ?1",
            rusqlite::params![id, key],
        )?;
    }
    tx.commit()?;
    // The old text is also in the journal.
    c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
    Ok(keys.len() as u64)
}
