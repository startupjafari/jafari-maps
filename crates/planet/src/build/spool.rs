//! Tiles that are ready, in a file that only grows: after a break the work
//! goes on from the last whole one.

use anyhow::{Context, Result, ensure};
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

const MAGIC: &[u8; 8] = b"JMSPOOL1";
const HEAD: u64 = 40;
/// Key, length, checksum.
const RECORD: usize = 16;
/// Larger ones are not written, so a file with one is damaged.
const MAX: u32 = 64 << 20;

pub struct Spool {
    path: PathBuf,
    file: File,
    end: u64,
    /// Place and length; length 0: there is nothing in this tile.
    index: HashMap<u64, (u64, u32)>,
}

impl Spool {
    /// `plan` stands for everything that the tiles depend on: a file of other
    /// work is begun anew.
    pub fn open(path: &Path, plan: &[u8; 32]) -> Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .with_context(|| path.display().to_string())?;
        file.try_lock()
            .with_context(|| format!("another run is writing {}", path.display()))?;
        let mut me = Self {
            path: path.to_owned(),
            file,
            end: HEAD,
            index: HashMap::new(),
        };
        if !me.recover(plan)? {
            me.file.set_len(0)?;
            let mut head = MAGIC.to_vec();
            head.extend(plan);
            write_at(&me.file, &head, 0)?;
        }
        Ok(me)
    }

    /// Reads what the last run left; `false`: it is of other work.
    fn recover(&mut self, plan: &[u8; 32]) -> Result<bool> {
        let len = self.file.metadata()?.len();
        let mut r = BufReader::with_capacity(1 << 20, &self.file);
        let mut head = [0; HEAD as usize];
        if len < HEAD || r.read_exact(&mut head).is_err() {
            return Ok(false);
        }
        if head[..8] != *MAGIC || head[8..] != *plan {
            return Ok(false);
        }
        let mut data = Vec::new();
        loop {
            let mut head = [0; RECORD];
            if r.read_exact(&mut head).is_err() {
                break;
            }
            let [key, rest] = [&head[..8], &head[8..]];
            let key = u64::from_le_bytes(key.try_into()?);
            let len = u32::from_le_bytes(rest[..4].try_into()?);
            let sum = u32::from_le_bytes(rest[4..].try_into()?);
            if len > MAX {
                break;
            }
            data.resize(len as usize, 0);
            if r.read_exact(&mut data).is_err() || check(key, &data) != sum {
                break;
            }
            let at = self.end + RECORD as u64;
            self.index.insert(key, (at, len));
            self.end = at + u64::from(len);
        }
        drop(r);
        self.file.set_len(self.end)?;
        Ok(true)
    }

    pub fn has(&self, key: u64) -> bool {
        self.index.contains_key(&key)
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.index.len()
    }

    /// Adds tiles; `None`: there is nothing in this one.
    pub fn push(&mut self, tiles: &[(u64, Option<Vec<u8>>)]) -> Result<()> {
        let mut all = Vec::new();
        for (key, blob) in tiles {
            let blob = blob.as_deref().unwrap_or(&[]);
            ensure!(blob.len() <= MAX as usize, "a tile is too large");
            let at = self.end + (all.len() + RECORD) as u64;
            all.extend(key.to_le_bytes());
            all.extend((blob.len() as u32).to_le_bytes());
            all.extend(check(*key, blob).to_le_bytes());
            all.extend(blob);
            self.index.insert(*key, (at, blob.len() as u32));
        }
        write_at(&self.file, &all, self.end)?;
        self.end += all.len() as u64;
        Ok(())
    }

    /// From any thread. `None`: nothing in this tile, or it is not here.
    pub fn get(&self, key: u64) -> Result<Option<Vec<u8>>> {
        let Some(&(at, len)) = self.index.get(&key).filter(|i| i.1 > 0) else {
            return Ok(None);
        };
        let mut d = vec![0; len as usize];
        crate::read::read_at(&self.file, &mut d, at)?;
        Ok(Some(d))
    }

    /// Tiles with something in them, in the order of keys.
    pub fn keys(&self) -> Vec<u64> {
        let full = self.index.iter().filter(|i| i.1.1 > 0);
        let mut keys: Vec<u64> = full.map(|i| *i.0).collect();
        keys.sort_unstable();
        keys
    }

    pub fn remove(self) -> Result<()> {
        drop(self.file);
        Ok(std::fs::remove_file(&self.path)?)
    }
}

fn check(key: u64, data: &[u8]) -> u32 {
    let mut h = crc32fast::Hasher::new();
    h.update(&key.to_le_bytes());
    h.update(data);
    h.finalize()
}

fn write_at(file: &File, data: &[u8], at: u64) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::FileExt::write_all_at(file, data, at)
    }
    #[cfg(not(unix))]
    {
        use std::io::{Seek, SeekFrom};
        let mut f = file;
        f.seek(SeekFrom::Start(at))?;
        f.write_all(data)
    }
}

/// What is done of a whole build: names of files with the plan they were made
/// after, one line each.
pub struct Done {
    path: PathBuf,
    all: Mutex<HashMap<String, String>>,
}

impl Done {
    pub fn open(path: &Path) -> Result<Self> {
        let mut all = HashMap::new();
        if let Ok(text) = std::fs::read_to_string(path) {
            // A torn last line has no known plan and does no harm.
            let lines = text.lines().filter_map(|l| l.split_once(' '));
            all.extend(lines.map(|(p, n)| (n.to_owned(), p.to_owned())));
        }
        Ok(Self {
            path: path.to_owned(),
            all: Mutex::new(all),
        })
    }

    pub fn is(&self, name: &str, plan: &str) -> bool {
        let all = self.all.lock().unwrap_or_else(PoisonError::into_inner);
        all.get(name).is_some_and(|p| p == plan)
    }

    pub fn add(&self, name: &str, plan: &str) -> Result<()> {
        let mut all = self.all.lock().unwrap_or_else(PoisonError::into_inner);
        all.insert(name.to_owned(), plan.to_owned());
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        let mut w = BufWriter::new(file);
        writeln!(w, "{plan} {name}")?;
        w.flush()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goes_on_after_a_break() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.spool");
        let plan = [7; 32];
        let mut s = Spool::open(&path, &plan).unwrap();
        s.push(&[(1, Some(b"one".to_vec())), (2, None)]).unwrap();
        assert!(Spool::open(&path, &plan).is_err(), "two runs at once");
        s.push(&[(3, Some(b"three".to_vec()))]).unwrap();
        drop(s);
        // The last record is torn.
        let len = std::fs::metadata(&path).unwrap().len();
        let f = OpenOptions::new().write(true).open(&path).unwrap();
        f.set_len(len - 2).unwrap();
        drop(f);
        let mut s = Spool::open(&path, &plan).unwrap();
        assert_eq!((s.len(), s.has(2), s.has(3)), (2, true, false));
        assert_eq!(s.get(1).unwrap().unwrap(), b"one");
        assert_eq!(s.get(2).unwrap(), None);
        s.push(&[(3, Some(b"again".to_vec()))]).unwrap();
        assert_eq!(s.keys(), [1, 3]);
        assert_eq!(s.get(3).unwrap().unwrap(), b"again");
        drop(s);
        assert_eq!(Spool::open(&path, &[8; 32]).unwrap().len(), 0);
    }
}
