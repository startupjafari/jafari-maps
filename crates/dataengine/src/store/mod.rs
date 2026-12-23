//! Files of the engine: `engine.db` says what is installed, `sources/<id>.db`
//! has the objects. An object is visible in the versions `since <= v < till`.
//!
//! The pointers in `engine.db` are the truth. Objects of a new version are
//! written first and nobody sees them; then one transaction moves the pointers
//! of all sources of a package. Whatever is above the newest known version is
//! left from a crash and is removed before the next write.

pub mod central;
pub mod items;
mod maintenance;

pub use maintenance::{reseal, snapshot};

use anyhow::{Context, anyhow};
use rusqlite::{Connection, OpenFlags};
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

impl From<rusqlite::Error> for crate::Error {
    fn from(e: rusqlite::Error) -> Self {
        // The text of an SQLite error names tables, not values.
        Self::Other(anyhow::Error::new(e).context("database"))
    }
}

/// A panic elsewhere does not make our data wrong: transactions roll back.
pub fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn options() -> OpenOptions {
    let mut o = OpenOptions::new();
    o.read(true).write(true).create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o
}

pub fn create_dir(dir: &Path) -> anyhow::Result<()> {
    let mut b = std::fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b.create(dir)
        .with_context(|| format!("cannot create {}", dir.display()))
}

/// A new file nobody else can read; SQLite gives its journal the same rights.
pub fn create_private(path: &Path) -> anyhow::Result<File> {
    options()
        .truncate(false)
        .open(path)
        .with_context(|| format!("cannot create {}", path.display()))
}

/// Two processes would take each other's unfinished work for left-overs.
pub fn lock_dir(dir: &Path) -> crate::Result<File> {
    let file = create_private(&dir.join("engine.lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(std::fs::TryLockError::WouldBlock) => Err(crate::Error::Busy),
        Err(std::fs::TryLockError::Error(e)) => Err(anyhow!(e).context("engine.lock").into()),
    }
}

pub fn connect(path: &Path) -> rusqlite::Result<Connection> {
    let c = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    c.busy_timeout(Duration::from_secs(10))?;
    c.pragma_update(None, "trusted_schema", false)?;
    Ok(c)
}

/// Creates or upgrades a file; `PRAGMA application_id` counts the steps.
pub fn prepare(path: &Path, steps: &[&str]) -> anyhow::Result<Connection> {
    create_private(path)?;
    let mut c = connect(path)?;
    c.pragma_update(None, "journal_mode", "WAL")?;
    c.pragma_update(None, "synchronous", "FULL")?;
    let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let have: u16 = tx.pragma_query_value(None, "application_id", |r| r.get(0))?;
    let have = usize::from(have);
    anyhow::ensure!(
        have <= steps.len(),
        "{} was made by a newer program",
        path.display()
    );
    if have < steps.len() {
        for s in &steps[have..] {
            tx.execute_batch(s)?;
        }
        tx.pragma_update(None, "application_id", steps.len() as i64)?;
    }
    tx.commit()?;
    Ok(c)
}

pub fn sources_dir(dir: &Path) -> PathBuf {
    dir.join("sources")
}

/// Code for the journal: a full disk is the one the administrator can cure.
pub fn error_code(e: &anyhow::Error) -> &'static str {
    let full = e.chain().any(|c| {
        c.downcast_ref::<rusqlite::Error>()
            .is_some_and(|e| e.sqlite_error_code() == Some(rusqlite::ErrorCode::DiskFull))
            || c.downcast_ref::<std::io::Error>()
                .is_some_and(|e| e.kind() == std::io::ErrorKind::StorageFull)
    });
    if full { "no_space" } else { "storage" }
}
