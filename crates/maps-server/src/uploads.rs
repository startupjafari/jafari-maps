//! Map packages sent in parts. The part file and a small record of how much
//! of it is certainly on the disk are in `packages/.uploads/`, so an upload
//! continues after a break of the connection or a restart.

use crate::api::data_center::Refusal;
use crate::crypto;
use crate::jobs::{RESERVE, disk};
use crate::store::now;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::{FileExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Upload {
    pub id: String,
    /// The name the package will have.
    pub file: String,
    pub bytes: u64,
    /// So much is stored; the next part starts here.
    pub offset: u64,
    #[serde(skip_serializing, default)]
    created: i64,
}

/// What is in the record. [`Upload`] itself goes to clients.
#[derive(Serialize)]
struct Record<'a> {
    id: &'a str,
    file: &'a str,
    bytes: u64,
    offset: u64,
    created: i64,
}

pub struct Uploads {
    packages: PathBuf,
    dir: PathBuf,
    max: usize,
    list: Mutex<Vec<Upload>>,
}

fn sync_dir(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}

/// Our own temporary files of a program that was killed.
fn sweep(dir: &Path) {
    let old = std::time::Duration::from_secs(24 * 3600);
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let ours = e
            .file_name()
            .to_str()
            .is_some_and(|n| n.starts_with(".tmp"));
        let stale = e
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|a| a > old));
        if ours && stale {
            let _ = fs::remove_file(e.path());
        }
    }
}

impl Uploads {
    /// For a server that does not manage data: touches nothing on the disk.
    pub fn none(data: &Path) -> Self {
        let packages = data.join("packages");
        Self {
            dir: packages.join(".uploads"),
            packages,
            max: 0,
            list: Mutex::default(),
        }
    }

    /// Finds the uploads of the last run; writes nothing new.
    pub fn open(data: &Path, max: usize) -> Self {
        let packages = data.join("packages");
        let dir = packages.join(".uploads");
        sweep(&packages);
        sweep(&dir);
        let mut list: Vec<Upload> = Vec::new();
        for e in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = e.path();
            if path.extension().is_none_or(|x| x != "json") {
                continue;
            }
            let read = || -> Option<Upload> {
                let u: Upload = serde_json::from_slice(&fs::read(&path).ok()?).ok()?;
                let whole = path.file_stem()?.to_str()? == u.id
                    && fs::metadata(path.with_extension("part")).ok()?.len() >= u.offset
                    && u.offset < u.bytes;
                whole.then_some(u)
            };
            match read() {
                Some(u) => list.push(u),
                None => {
                    tracing::warn!("an unfinished upload is damaged and removed");
                    let _ = fs::remove_file(path.with_extension("part"));
                    let _ = fs::remove_file(&path);
                }
            }
        }
        list.sort_by(|a, b| (a.created, &a.id).cmp(&(b.created, &b.id)));
        Self {
            packages,
            dir,
            max,
            list: Mutex::new(list),
        }
    }

    /// One change at a time: the bytes of a part are in memory already, so
    /// only writing them waits.
    fn lock(&self) -> MutexGuard<'_, Vec<Upload>> {
        self.list.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn part(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.part"))
    }

    fn record(&self, u: &Upload) -> io::Result<()> {
        let r = Record {
            id: &u.id,
            file: &u.file,
            bytes: u.bytes,
            offset: u.offset,
            created: u.created,
        };
        let mut tmp = tempfile::NamedTempFile::new_in(&self.dir)?;
        serde_json::to_writer(&mut tmp, &r)?;
        tmp.as_file().sync_all()?;
        tmp.persist(self.dir.join(format!("{}.json", u.id)))?;
        Ok(())
    }

    pub fn list(&self) -> Vec<Upload> {
        self.lock().clone()
    }

    /// `file` is checked to be a plain name.
    pub fn create(&self, file: String, bytes: u64) -> Result<Upload, Refusal> {
        let mut list = self.lock();
        if list.len() >= self.max {
            return Err(Refusal::Quota);
        }
        if self.packages.join(&file).exists() || list.iter().any(|u| u.file == file) {
            return Err(Refusal::FileExists);
        }
        fs::create_dir_all(&self.dir)?;
        // The other uploads have been promised their space.
        let promised: u64 = list.iter().map(|u| u.bytes - u.offset).sum();
        let need = bytes.saturating_add(promised).saturating_add(RESERVE);
        if need > disk(&self.dir)?.1 {
            return Err(Refusal::NoSpace);
        }
        let u = Upload {
            id: crypto::new_id(),
            file,
            bytes,
            offset: 0,
            created: now(),
        };
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(self.part(&u.id))?;
        self.record(&u)?;
        sync_dir(&self.dir)?;
        list.push(u.clone());
        Ok(u)
    }

    /// Stores a part and returns the upload; `offset == bytes` in it says
    /// that the package is published. A part that starts elsewhere changes
    /// nothing.
    pub fn put(&self, id: &str, offset: u64, part: &[u8]) -> Result<Upload, Refusal> {
        let mut list = self.lock();
        let i = list
            .iter()
            .position(|u| u.id == id)
            .ok_or(Refusal::NotFound)?;
        let mut u = list[i].clone();
        if offset != u.offset {
            return Err(Refusal::Offset(u.offset));
        }
        if part.is_empty() || part.len() as u64 > u.bytes - u.offset {
            return Err(Refusal::PartSize);
        }
        let path = self.part(id);
        let f = OpenOptions::new().write(true).open(&path)?;
        // What an interrupted write left behind the offset is overwritten.
        f.write_all_at(part, offset)?;
        f.sync_data()?;
        u.offset += part.len() as u64;
        if u.offset < u.bytes {
            self.record(&u)?;
            list[i] = u.clone();
            return Ok(u);
        }
        let target = self.packages.join(&u.file);
        if target.exists() {
            return Err(Refusal::FileExists);
        }
        f.set_len(u.bytes)?;
        f.set_permissions(fs::Permissions::from_mode(0o644))?;
        f.sync_all()?;
        fs::rename(&path, &target)?;
        sync_dir(&self.packages)?;
        let _ = fs::remove_file(self.dir.join(format!("{id}.json")));
        list.remove(i);
        Ok(u)
    }

    pub fn delete(&self, id: &str) -> Result<(), Refusal> {
        let mut list = self.lock();
        let i = list
            .iter()
            .position(|u| u.id == id)
            .ok_or(Refusal::NotFound)?;
        match fs::remove_file(self.part(id)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
        let _ = fs::remove_file(self.dir.join(format!("{id}.json")));
        list.remove(i);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continues_after_a_restart_and_repairs_nothing_silently() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        let u = Uploads::open(data, 2);
        let a = u.create("a.jmp".into(), 10).unwrap();
        assert!(matches!(
            u.create("a.jmp".into(), 5),
            Err(Refusal::FileExists)
        ));
        assert_eq!(u.put(&a.id, 0, b"01234").unwrap().offset, 5);
        assert!(matches!(u.put(&a.id, 0, b"01234"), Err(Refusal::Offset(5))));
        assert!(matches!(u.put(&a.id, 5, b"567890"), Err(Refusal::PartSize)));
        assert!(matches!(u.put(&a.id, 5, b""), Err(Refusal::PartSize)));
        // A crash in the middle of a write: bytes behind the record.
        let part = u.part(&a.id);
        let mut bytes = fs::read(&part).unwrap();
        bytes.extend(b"xxxxxxxxxxxxxxxx");
        fs::write(&part, bytes).unwrap();
        // A record without its bytes.
        let b = u.create("b.jmp".into(), 10).unwrap();
        assert!(matches!(u.create("c.jmp".into(), 1), Err(Refusal::Quota)));
        u.put(&b.id, 0, b"0123").unwrap();
        fs::write(u.part(&b.id), b"0").unwrap();
        drop(u);

        let u = Uploads::open(data, 2);
        assert_eq!(u.list().len(), 1);
        assert_eq!((u.list()[0].offset, &u.list()[0].file[..]), (5, "a.jmp"));
        assert_eq!(u.put(&a.id, 5, b"56789").unwrap().offset, 10);
        assert!(u.list().is_empty());
        let packages = data.join("packages");
        assert_eq!(fs::read(packages.join("a.jmp")).unwrap(), b"0123456789");
        assert_eq!(fs::read_dir(packages.join(".uploads")).unwrap().count(), 0);
        // Somebody has cleaned the directory: the upload can still be given up.
        let e = u.create("e.jmp".into(), 10).unwrap();
        fs::remove_file(u.part(&e.id)).unwrap();
        u.delete(&e.id).unwrap();
        assert!(u.list().is_empty());
        assert!(matches!(
            u.create("d.jmp".into(), u64::MAX),
            Err(Refusal::NoSpace)
        ));
    }
}
