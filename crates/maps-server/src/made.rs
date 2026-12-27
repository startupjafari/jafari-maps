//! Tiles that are not in their file and were made of its objects, see
//! [`geobuild::lean`]: what is kept of them, and what is made before anybody
//! asks for it.
//!
//! On the disk they lie in a few files of equal size, written one after
//! another; when there are too many, the oldest file goes. Losing any of it
//! costs milliseconds, so nothing here is an error to anybody.

use crate::data::TileSet;
use bytes::Bytes;
use geobuild::lean::Blocks;
use geocore::TileId;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

/// Blocks of objects ready to be cut.
const BLOCKS: usize = 192 << 20;
/// Tiles in memory.
const MEMORY: usize = 32 << 20;
/// On the disk: that many files of that size.
const FILES: usize = 16;
const FILE: u64 = 64 << 20;
/// Free space that has to stay.
const SPARE: u64 = 2 << 30;
/// Before the bytes of a tile: file, key, length, CRC-32.
const HEAD: usize = 24;
const LARGEST: usize = 16 << 20;
/// Waiting to be made ahead; older wishes are forgotten, the map has moved.
const AHEAD: usize = 96;
/// Threads for those: whoever waits for a tile comes first.
const HANDS: usize = 2;

/// The tile file, by the first half of its sum, and the tile.
pub type Key = (u64, u64);

struct Place {
    file: u64,
    at: u64,
    len: usize,
    crc: u32,
}

#[derive(Default)]
struct Disk {
    places: HashMap<Key, Place>,
    /// Numbers of the files, the oldest first.
    files: VecDeque<(u64, Arc<File>)>,
    end: u64,
}

#[derive(Default)]
struct Memory {
    map: HashMap<Key, Bytes>,
    order: VecDeque<Key>,
    bytes: usize,
}

#[derive(Default)]
struct Ahead {
    list: VecDeque<(Weak<TileSet>, TileId)>,
    busy: HashSet<Key>,
    hands: usize,
}

pub struct Made {
    pub blocks: Blocks,
    dir: PathBuf,
    memory: Mutex<Memory>,
    /// `None` until the first tile is made: most servers have no such maps.
    disk: Mutex<Option<Disk>>,
    ahead: Mutex<Ahead>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(unix)]
fn read_at(f: &File, buf: &mut [u8], at: u64) -> std::io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(f, buf, at)
}

#[cfg(windows)]
fn read_at(f: &File, mut buf: &mut [u8], mut at: u64) -> std::io::Result<()> {
    while !buf.is_empty() {
        let n = std::os::windows::fs::FileExt::seek_read(f, buf, at)?;
        if n == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        (buf, at) = (&mut buf[n..], at + n as u64);
    }
    Ok(())
}

impl Disk {
    fn open(dir: &Path) -> Self {
        let mut names: Vec<u64> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .filter_map(|e| {
                e.ok()?
                    .file_name()
                    .to_str()?
                    .strip_suffix(".made")?
                    .parse()
                    .ok()
            })
            .collect();
        names.sort_unstable();
        let mut me = Self::default();
        for n in names {
            let Ok(f) = File::open(Self::path(dir, n)) else {
                continue;
            };
            let f = Arc::new(f);
            me.scan(n, &f);
            me.files.push_back((n, f));
        }
        // What a break left at the end of the last file is not written after.
        me.end = FILE;
        me
    }

    fn path(dir: &Path, n: u64) -> PathBuf {
        dir.join(format!("{n}.made"))
    }

    /// Finds the tiles of a file by their heads.
    fn scan(&mut self, file: u64, f: &File) {
        let size = f.metadata().map_or(0, |m| m.len());
        let (mut at, mut head) = (0, [0; HEAD]);
        while at + HEAD as u64 <= size && read_at(f, &mut head, at).is_ok() {
            let int =
                |i: usize| u32::from_le_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]);
            let long = |i: usize| u64::from(int(i)) | u64::from(int(i + 4)) << 32;
            let (len, crc) = (int(16) as usize, int(20));
            at += HEAD as u64;
            if len > LARGEST || at + len as u64 > size {
                return;
            }
            let place = Place { file, at, len, crc };
            self.places.insert((long(0), long(8)), place);
            at += len as u64;
        }
    }

    fn put(&mut self, dir: &Path, key: Key, blob: &[u8]) -> std::io::Result<()> {
        if self.places.contains_key(&key) || blob.len() > LARGEST {
            return Ok(());
        }
        if self.end >= FILE {
            std::fs::create_dir_all(dir)?;
            if crate::jobs::disk(dir).is_ok_and(|(_, free)| free < SPARE) {
                return Ok(());
            }
            let n = self.files.back().map_or(0, |f| f.0 + 1);
            let f = File::options()
                .read(true)
                .append(true)
                .create_new(true)
                .open(Self::path(dir, n))?;
            self.files.push_back((n, Arc::new(f)));
            self.end = 0;
            while self.files.len() > FILES {
                let Some((old, _)) = self.files.pop_front() else {
                    break;
                };
                self.places.retain(|_, p| p.file != old);
                let _ = std::fs::remove_file(Self::path(dir, old));
            }
        }
        let Some((file, f)) = self.files.back() else {
            return Ok(());
        };
        let crc = crc32fast::hash(blob);
        let mut all = Vec::with_capacity(HEAD + blob.len());
        all.extend_from_slice(&key.0.to_le_bytes());
        all.extend_from_slice(&key.1.to_le_bytes());
        all.extend_from_slice(&(blob.len() as u32).to_le_bytes());
        all.extend_from_slice(&crc.to_le_bytes());
        all.extend_from_slice(blob);
        if let Err(e) = (&**f).write_all(&all) {
            // Where the next one would begin is not known any more.
            self.end = FILE;
            return Err(e);
        }
        let place = Place {
            file: *file,
            at: self.end + HEAD as u64,
            len: blob.len(),
            crc,
        };
        self.places.insert(key, place);
        self.end += all.len() as u64;
        Ok(())
    }
}

impl Made {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            blocks: Blocks::new(BLOCKS),
            dir,
            memory: Mutex::default(),
            disk: Mutex::default(),
            ahead: Mutex::default(),
        }
    }

    fn disk(&self) -> MutexGuard<'_, Option<Disk>> {
        let mut d = lock(&self.disk);
        d.get_or_insert_with(|| Disk::open(&self.dir));
        d
    }

    /// Whether [`Made::get`] will have it, nearly for sure.
    pub fn has(&self, key: Key) -> bool {
        lock(&self.memory).map.contains_key(&key)
            || self
                .disk()
                .as_ref()
                .is_some_and(|d| d.places.contains_key(&key))
    }

    pub fn get(&self, key: Key) -> Option<Bytes> {
        if let Some(b) = lock(&self.memory).map.get(&key) {
            return Some(b.clone());
        }
        let (f, at, len, crc) = {
            let d = self.disk();
            let d = d.as_ref()?;
            let p = d.places.get(&key)?;
            let f = d.files.iter().find(|f| f.0 == p.file)?.1.clone();
            (f, p.at, p.len, p.crc)
        };
        let mut blob = vec![0; len];
        if read_at(&f, &mut blob, at).is_err() || crc32fast::hash(&blob) != crc {
            if let Some(d) = self.disk().as_mut() {
                d.places.remove(&key);
            }
            return None;
        }
        let blob = Bytes::from(blob);
        self.remember(key, blob.clone());
        Some(blob)
    }

    fn remember(&self, key: Key, blob: Bytes) {
        let mut m = lock(&self.memory);
        m.bytes += blob.len();
        match m.map.insert(key, blob) {
            Some(old) => m.bytes -= old.len(),
            None => m.order.push_back(key),
        }
        while m.bytes > MEMORY
            && let Some(k) = m.order.pop_front()
        {
            if let Some(old) = m.map.remove(&k) {
                m.bytes -= old.len();
            }
        }
    }

    pub fn put(&self, key: Key, blob: &Bytes) {
        self.remember(key, blob.clone());
        if let Some(d) = self.disk().as_mut()
            && let Err(e) = d.put(&self.dir, key, blob)
        {
            tracing::warn!(error = %e, "a tile is not kept on the disk");
        }
    }

    /// Makes the tiles that will be asked for next: the ones around this one
    /// when the map is moved, and those in it when it comes nearer.
    pub fn ahead(self: &Arc<Self>, set: &Arc<TileSet>, t: TileId) {
        let side = 1u32 << t.z;
        let around = (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (dx, dy)));
        let around = around.filter_map(|(dx, dy)| {
            Some(TileId {
                z: t.z,
                x: t.x.checked_add_signed(dx).filter(|x| *x < side)?,
                y: t.y.checked_add_signed(dy).filter(|y| *y < side)?,
            })
        });
        let mut a = lock(&self.ahead);
        for next in t.children().into_iter().chain(around) {
            if next == t || !set.may_make(next) {
                continue;
            }
            a.list.push_front((Arc::downgrade(set), next));
        }
        a.list.truncate(AHEAD);
        while a.hands < HANDS.min(a.list.len()) {
            let me = self.clone();
            let thread = std::thread::Builder::new().name("tiles ahead".into());
            if thread.spawn(move || me.work()).is_err() {
                return;
            }
            a.hands += 1;
        }
    }

    fn work(&self) {
        loop {
            let next = {
                let mut a = lock(&self.ahead);
                let next = a.list.pop_front();
                if next.is_none() {
                    a.hands -= 1;
                }
                next
            };
            let Some((set, tile)) = next else { return };
            let Some(set) = set.upgrade() else { continue };
            let key = set.key(tile);
            if !lock(&self.ahead).busy.insert(key) {
                continue;
            }
            let make = std::panic::AssertUnwindSafe(|| set.make_ahead(tile));
            let _ = std::panic::catch_unwind(make);
            lock(&self.ahead).busy.remove(&key);
        }
    }
}

/// Reads all of a file made by [`Disk`], for the tests.
#[cfg(test)]
fn bytes(dir: &Path) -> Vec<u8> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap() {
        out.extend(std::fs::read(e.unwrap().path()).unwrap());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blob(n: u64) -> Bytes {
        (0..500 + n % 90)
            .map(|i| (i * n) as u8)
            .collect::<Vec<_>>()
            .into()
    }

    #[test]
    fn tiles_are_there_after_a_restart_and_damage_is_not_given_out() {
        let dir = tempfile::tempdir().unwrap();
        let at = dir.path().join("made");
        let m = Made::new(at.clone());
        assert!(m.get((1, 1)).is_none() && !at.exists());
        for n in 0..300 {
            m.put((7, n), &blob(n));
        }
        drop(m);
        let m = Made::new(at.clone());
        for n in 0..300 {
            assert!(m.has((7, n)));
            assert_eq!(m.get((7, n)).unwrap(), blob(n));
        }
        assert!(m.get((8, 5)).is_none());
        // A run after a break writes into a file of its own.
        m.put((8, 5), &blob(5));
        assert_eq!(std::fs::read_dir(&at).unwrap().count(), 2);
        drop(m);
        let first = at.join("0.made");
        let mut b = std::fs::read(&first).unwrap();
        assert!(bytes(&at).len() > b.len());
        let middle = b.len() / 2;
        b[middle] ^= 1;
        b.truncate(b.len() - 9);
        std::fs::write(&first, b).unwrap();
        let m = Made::new(at);
        let good = (0..300).filter(|n| m.get((7, *n)).is_some_and(|b| b == blob(*n)));
        assert!(good.count() >= 297);
        assert!((0..300).all(|n| m.get((7, n)).is_none_or(|b| b == blob(n))));
        assert_eq!(m.get((8, 5)).unwrap(), blob(5));
    }

    #[test]
    fn the_oldest_file_goes() {
        let dir = tempfile::tempdir().unwrap();
        let mut d = Disk::open(dir.path());
        for n in 0..FILES as u64 + 3 {
            d.end = FILE;
            d.put(dir.path(), (1, n), &blob(n)).unwrap();
        }
        assert_eq!(d.files.len(), FILES);
        assert!(!d.places.contains_key(&(1, 2)) && d.places.contains_key(&(1, 3)));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), FILES);
    }
}
