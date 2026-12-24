//! Files that only grow, and a note of how far they had grown when the work
//! before was safe: after a break they are cut back to it.

use anyhow::{Context, Result};
use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub type Lengths = BTreeMap<String, u64>;

struct Growing {
    file: File,
    /// Bytes with those still in memory.
    len: u64,
    buf: Vec<u8>,
}

pub struct Store {
    dir: PathBuf,
    files: BTreeMap<String, Growing>,
    lengths: Lengths,
    /// Bytes of a file held before they are written: few large writes suit
    /// disks behind a network protocol.
    hold: usize,
}

impl Store {
    /// Files whose name ends with `suffix` and that `lengths` does not know
    /// are left from a break and deleted.
    pub fn open(dir: &Path, lengths: Lengths, suffix: &str, hold: usize) -> Result<Self> {
        std::fs::create_dir_all(dir).with_context(|| dir.display().to_string())?;
        for e in std::fs::read_dir(dir)? {
            let e = e?;
            let name = e.file_name().into_string().unwrap_or_default();
            if name.ends_with(suffix) && !lengths.contains_key(&name) {
                std::fs::remove_file(e.path())?;
            }
        }
        for (name, len) in &lengths {
            let path = dir.join(name);
            let f = OpenOptions::new().write(true).open(&path);
            let f = f.with_context(|| path.display().to_string())?;
            anyhow::ensure!(
                f.metadata()?.len() >= *len,
                "{} is shorter than it was",
                path.display()
            );
            f.set_len(*len)?;
        }
        Ok(Self {
            dir: dir.into(),
            files: BTreeMap::new(),
            lengths,
            hold,
        })
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    pub fn len(&self, name: &str) -> u64 {
        let open = self.files.get(name).map(|f| f.len);
        open.or_else(|| self.lengths.get(name).copied())
            .unwrap_or(0)
    }

    pub fn append(&mut self, name: &str, bytes: &[u8]) -> Result<()> {
        if !self.files.contains_key(name) {
            let mut file = OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(self.dir.join(name))?;
            let len = file.seek(SeekFrom::End(0))?;
            let new = Growing {
                file,
                len,
                buf: Vec::new(),
            };
            self.files.insert(name.to_owned(), new);
        }
        let f = self.files.get_mut(name).expect("just added");
        f.buf.extend_from_slice(bytes);
        f.len += bytes.len() as u64;
        if f.buf.len() >= self.hold {
            f.file.write_all(&f.buf)?;
            f.buf = Vec::new();
        }
        Ok(())
    }

    /// Puts everything on the disk and returns how long the files are.
    pub fn safe(&mut self) -> Result<Lengths> {
        for (name, f) in &mut self.files {
            f.file.write_all(&f.buf)?;
            f.buf.clear();
            f.file.sync_all()?;
            self.lengths.insert(name.clone(), f.len);
        }
        Ok(self.lengths.clone())
    }

    /// Closes the files, for those that read them.
    pub fn close(&mut self) -> Result<()> {
        self.safe()?;
        self.files.clear();
        Ok(())
    }

    /// Deletes files or gives them away; the next [`Store::safe`] knows.
    pub fn forget(&mut self, name: &str) {
        self.files.remove(name);
        self.lengths.remove(name);
    }

    pub fn total(&self) -> u64 {
        let open = self.files.values().map(|f| f.len).sum::<u64>();
        let closed = self
            .lengths
            .iter()
            .filter(|(n, _)| !self.files.contains_key(*n));
        open + closed.map(|l| l.1).sum::<u64>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn after_a_break_files_are_as_they_were_noted() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::open(dir.path(), Lengths::new(), ".part", 4).unwrap();
        s.append("a.part", b"one").unwrap();
        let noted = s.safe().unwrap();
        s.append("a.part", b" and more").unwrap();
        s.append("b.part", b"new, not noted").unwrap();
        s.append("done", b"kept, though not noted").unwrap();
        assert_eq!(s.total(), 12 + 14 + 22);
        drop(s);
        let mut s = Store::open(dir.path(), noted.clone(), ".part", 4).unwrap();
        assert_eq!(s.len("a.part"), 3);
        assert!(!dir.path().join("b.part").exists() && dir.path().join("done").exists());
        s.append("a.part", b", two").unwrap();
        assert_eq!(s.total(), 8);
        s.close().unwrap();
        assert_eq!(std::fs::read(s.path("a.part")).unwrap(), b"one, two");
        std::fs::write(dir.path().join("a.part"), b"o").unwrap();
        assert!(Store::open(dir.path(), noted, ".part", 4).is_err());
    }
}
