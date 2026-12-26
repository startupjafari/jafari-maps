//! Which data files were compared with the sums in their manifests, so that
//! a start does not read hundreds of gigabytes again.
//!
//! A file counts as checked while it is the same file: device, inode, length
//! and both times, of which the time of change cannot be set by a program.
//! What rots on the disk without a write is found by checking again: every
//! file once in [`AGAIN`].

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Seconds between two checks of one file: 30 days.
pub const AGAIN: i64 = 30 * 86_400;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Stamp {
    device: u64,
    inode: u64,
    bytes: u64,
    /// Nanoseconds.
    modified: i64,
    changed: i64,
    blake3: String,
    /// Seconds since 1970.
    at: i64,
}

impl Stamp {
    fn of(path: &Path, blake3: &str) -> std::io::Result<Self> {
        let m = std::fs::metadata(path)?;
        let ns = |s: i64, n: i64| s.saturating_mul(1_000_000_000).saturating_add(n);
        Ok(Self {
            device: lasting(m.dev()),
            inode: m.ino(),
            bytes: m.len(),
            modified: ns(m.mtime(), m.mtime_nsec()),
            changed: ns(m.ctime(), m.ctime_nsec()),
            blake3: blake3.to_ascii_lowercase(),
            at: crate::store::now(),
        })
    }
}

/// Disks of a network or of the Windows host have no device of their own: the
/// system gives them the next free number, another one after a restart. Major
/// number 0 tells them (Linux, `Documentation/admin-guide/devices.txt`).
const fn lasting(device: u64) -> u64 {
    let major = (device >> 8) & 0xfff | (device >> 32) & !0xfff;
    if cfg!(target_os = "linux") && major == 0 {
        0
    } else {
        device
    }
}

type Stamps = BTreeMap<String, Stamp>;

pub struct Checked {
    file: PathBuf,
    /// Relative path of a data file → its stamp, and whether it is saved.
    known: Mutex<(Stamps, bool)>,
}

fn key(path: &Path) -> String {
    // `<dataset>/<version>/<file>`
    let mut parts: Vec<_> = path.iter().rev().take(3).collect();
    parts.reverse();
    parts
        .iter()
        .map(|p| p.to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

impl Checked {
    /// An unreadable list only costs time: everything is checked again.
    pub fn open(file: PathBuf) -> Self {
        let known = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self {
            file,
            known: Mutex::new((known, true)),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, (Stamps, bool)> {
        self.known.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Was this very file found to have this sum?
    pub fn has(&self, path: &Path, blake3: &str) -> bool {
        let Ok(now) = Stamp::of(path, blake3) else {
            return false;
        };
        let known = self.lock();
        let Some(k) = known.0.get(&key(path)) else {
            return false;
        };
        Stamp { at: k.at, ..now } == *k
    }

    /// [`Self::has`], and not so long ago that it is time to look again.
    pub fn lately(&self, path: &Path, blake3: &str) -> bool {
        let at = self.lock().0.get(&key(path)).map(|k| k.at);
        at.is_some_and(|at| at >= crate::store::now() - AGAIN) && self.has(path, blake3)
    }

    /// `path` was read and has this sum. `before` is what [`Checked::look`]
    /// said before the reading: a file replaced meanwhile is not checked.
    pub fn add(&self, path: &Path, blake3: &str, before: &Look) {
        if let Ok(s) = Stamp::of(path, blake3)
            && Look::of(&s) == *before
        {
            let mut known = self.lock();
            known.0.insert(key(path), s);
            known.1 = false;
        }
    }

    pub fn look(path: &Path) -> std::io::Result<Look> {
        Ok(Look::of(&Stamp::of(path, "")?))
    }

    pub fn forget(&self, path: &Path) {
        let mut known = self.lock();
        if known.0.remove(&key(path)).is_some() {
            known.1 = false;
        }
    }

    /// The file whose check is the oldest, if it is time.
    pub fn due(&self, files: impl Iterator<Item = PathBuf>) -> Option<PathBuf> {
        let known = self.lock();
        let limit = crate::store::now() - AGAIN;
        files
            .filter_map(|f| Some((known.0.get(&key(&f))?.at, f)))
            .filter(|(at, _)| *at < limit)
            .min()
            .map(|(_, f)| f)
    }

    /// Keeps only `files` and saves the list if it has changed.
    pub fn save(&self, files: impl Iterator<Item = PathBuf>) {
        let mut known = self.lock();
        let all: std::collections::HashSet<String> = files.map(|f| key(&f)).collect();
        let before = known.0.len();
        known.0.retain(|k, _| all.contains(k));
        if known.1 && known.0.len() == before {
            return;
        }
        let saved = (|| {
            let dir = self.file.parent().unwrap_or(Path::new("."));
            std::fs::create_dir_all(dir)?;
            let mut f = tempfile::NamedTempFile::new_in(dir)?;
            serde_json::to_writer(&mut f, &known.0)?;
            f.persist(&self.file).map_err(|e| e.error)?;
            std::io::Result::Ok(())
        })();
        match saved {
            Ok(()) => known.1 = true,
            Err(e) => tracing::warn!(error = %e, "the list of checked files cannot be saved"),
        }
    }

    #[cfg(test)]
    pub fn age(&self, seconds: i64) {
        let mut known = self.lock();
        known.0.values_mut().for_each(|s| s.at -= seconds);
        known.1 = false;
    }
}

/// What tells one state of a file from another.
#[derive(Debug, PartialEq)]
pub struct Look([u64; 3], [i64; 2]);

impl Look {
    fn of(s: &Stamp) -> Self {
        Self([s.device, s.inode, s.bytes], [s.modified, s.changed])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disk_without_a_device_is_the_same_after_a_restart() {
        // 0:72 and 0:4660 of a disk of Windows, 8:48 of a real one.
        assert_eq!(lasting(72), lasting(0x0120_0034));
        assert_eq!(lasting(0x830), 0x830);
    }

    #[test]
    fn what_was_read_long_ago_is_read_again() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("a.idx");
        std::fs::write(&f, "one").unwrap();
        let c = Checked::open(dir.path().join("indexes.json"));
        assert!(!c.lately(&f, ""));
        c.add(&f, "", &Checked::look(&f).unwrap());
        assert!(c.lately(&f, ""));
        c.age(AGAIN + 1);
        assert!(!c.lately(&f, "") && c.has(&f, ""));
        c.add(&f, "", &Checked::look(&f).unwrap());
        std::fs::write(&f, "other").unwrap();
        assert!(!c.lately(&f, ""));
    }

    #[test]
    fn a_changed_file_is_not_a_checked_one() {
        let dir = tempfile::tempdir().unwrap();
        let version = dir.path().join("kz/1");
        std::fs::create_dir_all(&version).unwrap();
        let f = version.join("tiles.jgf");
        std::fs::write(&f, "one").unwrap();
        let list = dir.path().join("state/checked.json");
        let c = Checked::open(list.clone());
        assert!(!c.has(&f, "ab"));
        let look = Checked::look(&f).unwrap();
        c.add(&f, "AB", &look);
        assert!(c.has(&f, "ab") && !c.has(&f, "cd"));
        c.save([f.clone()].into_iter());
        let c = Checked::open(list.clone());
        assert!(c.has(&f, "ab"));
        assert!(c.due([f.clone()].into_iter()).is_none());
        c.age(AGAIN + 5);
        assert_eq!(c.due([f.clone()].into_iter()), Some(f.clone()));

        // The same length and even the same time of modification.
        let time = std::fs::metadata(&f).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&f, "two").unwrap();
        let file = std::fs::File::options().write(true).open(&f).unwrap();
        file.set_modified(time).unwrap();
        assert!(!c.has(&f, "ab"));
        // Changed while it was read.
        c.add(&f, "ab", &look);
        assert!(!c.has(&f, "ab"));

        c.save(std::iter::empty());
        assert_eq!(std::fs::read_to_string(&list).unwrap(), "{}");
        std::fs::write(&list, "junk").unwrap();
        assert!(!Checked::open(list).has(&f, "ab"));
    }
}
