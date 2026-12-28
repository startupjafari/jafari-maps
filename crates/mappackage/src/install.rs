use crate::format::{Description, Package, Place, is_time, plain};
use crate::layers::Changes;
use crate::patch::{self, Patch};
use crate::{At, Control, Error, Result, TrustStore, go};
use geobuild::manifest::{self, FileRecord, Manifest};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{FileExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// Left free for the manifest, directories and everybody else.
const RESERVE: u64 = 64 << 20;
/// Blocks unpacked at once, if they are small.
const BATCH: usize = 256;
/// Differences read ahead.
const STORED: usize = 8 << 20;

/// Written next to the manifest of an installed map.
pub const RECEIPT: &str = "installed.json";

/// Where an installed map came from. Maps built here have none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    /// [`crate::PackageInfo::id`].
    pub package: String,
    pub signer: String,
    /// RFC 3339, as are the other times.
    pub installed: String,
    #[serde(default)]
    pub packed: Option<String>,
    #[serde(default)]
    pub obtained: Option<String>,
    #[serde(default)]
    pub region: Option<String>,
    #[serde(default)]
    pub changes: Option<Changes>,
}

impl Receipt {
    /// Of a directory of a version.
    pub fn read(version_dir: &Path) -> Option<Self> {
        serde_json::from_slice(&fs::read(version_dir.join(RECEIPT)).ok()?).ok()
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct InstallOptions {
    /// Install even if the package is older than the version in use. The
    /// caller should record who asked for it.
    pub allow_older: bool,
}

/// When both were packed, that decides. A map built here or packed by 0.2
/// has only the time when it was built.
pub fn older(d: &Description, current: &Manifest, receipt: Option<&Receipt>) -> Option<Error> {
    let packed = (d.packed.as_ref()).zip(receipt.and_then(|r| r.packed.as_ref()));
    let (a, b) = packed.unwrap_or((&d.manifest.created, &current.created));
    (is_time(a) && is_time(b) && a < b).then(|| Error::Older {
        package: format!("{}, {a}", d.manifest.version),
        installed: format!("{}, {b}", current.version),
    })
}

/// The version in use, if it is readable.
pub fn current(region: &Path) -> Option<(PathBuf, Manifest)> {
    let v = fs::read_to_string(region.join("current")).ok()?;
    let v = v.trim();
    if !plain(v) {
        return None;
    }
    let dir = region.join(v);
    let m = manifest::read(&dir).ok()?;
    Some((dir, m))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Installed {
    pub dataset: String,
    pub version: String,
    pub path: PathBuf,
    pub bytes: u64,
    /// It was there before; nothing was written.
    pub already: bool,
}

/// One installation at a time in a data directory, whatever process runs it.
pub fn lock(staging: &Path) -> Result<File> {
    fs::create_dir_all(staging).at(staging)?;
    let path = staging.join("lock");
    let f = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .at(&path)?;
    match f.try_lock() {
        Ok(()) => Ok(f),
        Err(TryLockError::WouldBlock) => Err(Error::Busy),
        Err(TryLockError::Error(e)) => Err(e).at(&path),
    }
}

pub fn remove(dir: &Path) -> Result<()> {
    match fs::remove_dir_all(dir) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e).at(dir),
        _ => Ok(()),
    }
}

/// Removes what a paused or failed installation left. `id` is
/// [`crate::PackageInfo::id`].
pub fn discard(data: &Path, id: &str) -> Result<()> {
    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Error::Damaged("package id".into()));
    }
    let staging = data.join("staging");
    if !staging.exists() {
        return Ok(());
    }
    let _lock = lock(&staging)?;
    remove(&staging.join(id))
}

/// Free bytes on the disk of a directory.
pub fn free(dir: &Path) -> Result<u64> {
    let s = rustix::fs::statvfs(dir)
        .map_err(std::io::Error::from)
        .at(dir)?;
    Ok(s.f_bavail.saturating_mul(s.f_frsize))
}

pub struct Job<'a> {
    pub package: &'a Package,
    pub control: &'a dyn Control,
    pub done: u64,
    pub total: u64,
}

impl Job<'_> {
    fn advance(&mut self, bytes: u64) -> Result<()> {
        self.done += bytes;
        self.control.progress(self.done, self.total);
        go(self.control)
    }

    /// Hashes the first `bytes` of a file.
    fn hash(&mut self, file: &mut File, path: &Path, bytes: u64) -> Result<blake3::Hasher> {
        let mut h = blake3::Hasher::new();
        let mut buf = vec![0; 1 << 20];
        let mut left = bytes;
        while left > 0 {
            let n = left.min(buf.len() as u64) as usize;
            file.read_exact(&mut buf[..n]).at(path)?;
            h.update(&buf[..n]);
            left -= n as u64;
            self.advance(n as u64)?;
        }
        Ok(h)
    }

    /// Whether `path` is exactly the wanted file.
    pub fn matches(&mut self, path: &Path, want: &FileRecord) -> Result<bool> {
        let mut f = File::open(path).at(path)?;
        if f.metadata().at(path)?.len() != want.bytes {
            return Ok(false);
        }
        let before = self.done;
        let ok = self
            .hash(&mut f, path, want.bytes)?
            .finalize()
            .to_hex()
            .as_str()
            == want.blake3;
        if !ok {
            self.done = before;
        }
        Ok(ok)
    }

    /// Reads a difference; the others are read when they are needed.
    fn fetch(&self, r: u32, base: &[(PathBuf, File)]) -> Result<Work> {
        let b = &self.package.table.blocks[r as usize];
        let mut w = Work {
            block: r,
            stored: Vec::new(),
            weight: 2 * b.raw as usize,
        };
        if let Place::Patch { .. } = b.place {
            w.stored = self.package.stored(r, base)?;
            let p = Patch::parse(&w.stored, &self.package.content.base_sizes())?;
            w.weight += p.weight() + w.stored.len();
        }
        Ok(w)
    }

    /// Writes one file from its blocks, continuing `path.part` if it exists.
    pub fn unpack(
        &mut self,
        path: &Path,
        want: &FileRecord,
        refs: &[u32],
        base: &[(PathBuf, File)],
    ) -> Result<()> {
        let part = path.with_added_extension("part");
        let blocks = &self.package.table.blocks;
        let start = self.done;
        loop {
            let mut out = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .mode(0o644)
                .open(&part)
                .at(&part)?;
            // Whole blocks only: the last one may be written in part.
            let have = out.metadata().at(&part)?.len();
            let (mut ready, mut first) = (0, 0);
            for &r in refs {
                let next = ready + u64::from(blocks[r as usize].raw);
                if next > have {
                    break;
                }
                (ready, first) = (next, first + 1);
            }
            out.set_len(ready).at(&part)?;
            let mut h = self.hash(&mut out, &part, ready)?;
            out.seek(SeekFrom::Start(ready)).at(&part)?;
            let mut rest = refs[first..].iter();
            let mut next: VecDeque<Work> = VecDeque::new();
            loop {
                // What the differences need is known when they are read.
                while next.len() < BATCH
                    && next.iter().map(|w| w.stored.len()).sum::<usize>() < STORED
                    && let Some(&r) = rest.next()
                {
                    next.push_back(self.fetch(r, base)?);
                }
                if next.is_empty() {
                    break;
                }
                let n = patch::together(next.iter().map(|w| w.weight));
                let batch: Vec<Work> = next.drain(..n).collect();
                let ready = patch::each(batch, |w| self.package.content(w, base));
                for content in ready {
                    let content = content?;
                    h.update(&content);
                    out.write_all(&content).at(&part)?;
                    self.advance(content.len() as u64)?;
                }
            }
            out.sync_all().at(&part)?;
            drop(out);
            if h.finalize().to_hex().as_str() == want.blake3 {
                return fs::rename(&part, path).at(path);
            }
            fs::remove_file(&part).at(&part)?;
            if first == 0 {
                return Err(Error::Damaged(format!("{} does not match", path.display())));
            }
            // After a power failure the part may have holes. Start it again.
            self.done = start;
        }
    }
}

/// A block to be unpacked.
struct Work {
    block: u32,
    /// Checked bytes from the package, if they are read already.
    stored: Vec<u8>,
    weight: usize,
}

impl Package {
    /// The bytes of a block as they are stored, checked.
    fn stored(&self, r: u32, base: &[(PathBuf, File)]) -> Result<Vec<u8>> {
        let b = &self.table.blocks[r as usize];
        let bad = |what: &str| Error::Damaged(format!("{what}, block {r}"));
        let mut stored;
        match b.place {
            Place::Package { offset, bytes } | Place::Patch { offset, bytes } => {
                stored = vec![0; bytes as usize];
                self.file
                    .read_exact_at(&mut stored, self.data + offset)
                    .map_err(|e| bad(&e.to_string()))?;
            }
            Place::Base { file, offset } => {
                let (name, f) = &base[file as usize];
                stored = vec![0; b.raw as usize];
                f.read_exact_at(&mut stored, offset).at(name)?;
            }
        }
        if *blake3::hash(&stored).as_bytes() != b.hash {
            return Err(match b.place {
                Place::Base { file, .. } => {
                    Error::WrongBase(format!("{} is damaged", base[file as usize].0.display()))
                }
                _ => bad("wrong checksum"),
            });
        }
        Ok(stored)
    }

    /// The bytes that a block adds to its file.
    fn content(&self, w: Work, base: &[(PathBuf, File)]) -> Result<Vec<u8>> {
        let b = &self.table.blocks[w.block as usize];
        let len = b.raw as usize;
        if let Place::Patch { .. } = b.place {
            return Patch::parse(&w.stored, &self.content.base_sizes())?.apply(len, base);
        }
        let stored = self.stored(w.block, base)?;
        if stored.len() == len {
            return Ok(stored);
        }
        let bad = |what: &str| Error::Damaged(format!("{what}, block {}", w.block));
        // The capacity is the limit: a block cannot grow over it.
        let mut raw = Vec::with_capacity(len);
        let n = zstd::bulk::Decompressor::new()
            .and_then(|mut d| d.decompress_to_buffer(&stored, &mut raw))
            .map_err(|_| bad("compression"))?;
        if n != len {
            return Err(bad("wrong length"));
        }
        Ok(raw)
    }
}

/// [`install_with`] that refuses anything older than the version in use.
pub fn install(
    package: &Path,
    data: &Path,
    trust: &TrustStore,
    c: &dyn Control,
) -> Result<Installed> {
    install_with(package, data, trust, &InstallOptions::default(), c)
}

/// Installs a package next to the other versions of its dataset. It does not
/// become the current one: see [`geobuild::manifest::set_current`].
///
/// After [`Error::Paused`], a failure or a killed process the same call
/// continues; [`Error::Cancelled`] removes everything.
pub fn install_with(
    package: &Path,
    data: &Path,
    trust: &TrustStore,
    o: &InstallOptions,
    c: &dyn Control,
) -> Result<Installed> {
    let p = Package::open(package)?;
    if trust.name_of(&p.signer).is_none() {
        return Err(Error::Untrusted(p.signer.fingerprint()));
    }
    let d = p.map()?;
    p.content.check_platform()?;
    let m = &d.manifest;
    debug_assert!(plain(&m.id) && plain(&m.version));
    let region = data.join("datasets").join(&m.id);
    let target = region.join(&m.version);
    let result = |already| Installed {
        dataset: m.id.clone(),
        version: m.version.clone(),
        path: target.clone(),
        bytes: m.files.values().map(|f| f.bytes).sum(),
        already,
    };

    if let Some((_, now)) = current(&region)
        && now.body() != m.body()
    {
        let e = format!("{} is a map of another body here", m.id);
        return Err(Error::Dataset(e));
    }
    // Before anything is written, and before a version that is already here
    // may be reported as installed and switched on.
    if !o.allow_older
        && let Some((dir, now)) = current(&region)
        && now.version != m.version
        && let Some(e) = older(d, &now, Receipt::read(&dir).as_ref())
    {
        return Err(e);
    }

    let staging = data.join("staging");
    let _lock = lock(&staging)?;
    let dir = staging.join(&p.id);
    if target.exists() {
        return if manifest::read(&target).is_ok_and(|have| have == *m) {
            remove(&dir)?;
            Ok(result(true))
        } else {
            Err(Error::Exists(format!("{} {}", m.id, m.version)))
        };
    }
    let r = unpack(&p, m, &region, &dir, c);
    // What cannot be rebuilt now cannot be later either.
    if matches!(r, Err(Error::Cancelled | Error::Rebuild)) {
        remove(&dir)?;
    }
    r?;

    fs::create_dir_all(&region).at(&region)?;
    // Fails if another program has made this version meanwhile.
    fs::rename(&dir, &target).at(&target)?;
    sync_dir(&region)?;
    Ok(result(false))
}

/// Creates the directory for these files if they fit, counting what an
/// interrupted attempt has left there.
pub fn make_room<'a>(
    dir: &Path,
    files: impl Iterator<Item = (&'a String, &'a FileRecord)>,
) -> Result<()> {
    fs::create_dir_all(dir).at(dir)?;
    let present = |name: &str| -> u64 {
        let path = dir.join(name);
        [path.with_added_extension("part"), path]
            .iter()
            .filter_map(|p| fs::metadata(p).ok())
            .map(|m| m.len())
            .max()
            .unwrap_or(0)
    };
    let need = RESERVE
        + files
            .map(|(n, f)| f.bytes.saturating_sub(present(n)))
            .sum::<u64>();
    let have = free(dir)?;
    if need > have {
        // Nothing new was written, but an empty directory is of no use.
        let _ = fs::remove_dir(dir);
        return Err(Error::NoSpace { need, free: have });
    }
    Ok(())
}

pub fn sync_dir(dir: &Path) -> Result<()> {
    File::open(dir).and_then(|d| d.sync_all()).at(dir)
}

fn unpack(p: &Package, m: &Manifest, region: &Path, dir: &Path, c: &dyn Control) -> Result<()> {
    let d = p.map()?;
    let mut base = Vec::new();
    let mut base_dir = PathBuf::new();
    if let Some(b) = &d.base {
        base_dir = region.join(&b.version);
        let have = manifest::read(&base_dir).map_err(|_| Error::NeedsBase(b.version.clone()))?;
        for (name, want) in &b.files {
            if have.files.get(name) != Some(want) {
                return Err(Error::WrongBase(name.clone()));
            }
            let path = base_dir.join(name);
            let f = File::open(&path).at(&path)?;
            base.push((path, f));
        }
    }
    let files = p.table.files(&p.content)?;

    let own = |n: &String| p.content.same(n).is_none();
    make_room(dir, m.files.iter().filter(|(n, _)| own(n)))?;

    let mut job = Job {
        package: p,
        control: c,
        done: 0,
        total: m.files.values().map(|f| f.bytes).sum(),
    };
    go(c)?;
    for (name, want) in &m.files {
        let path = dir.join(name);
        // Finished before a pause; checked again, it is cheap.
        if path.exists() {
            if job.matches(&path, want)? {
                continue;
            }
            fs::remove_file(&path).at(&path)?;
        }
        if let Some(from) = p.content.same(name) {
            let from = base_dir.join(from);
            if !job.matches(&from, want)? {
                return Err(Error::WrongBase(format!("{} is damaged", from.display())));
            }
            let part = path.with_added_extension("part");
            let _ = fs::remove_file(&part);
            // Published files never change, so versions may share them.
            if fs::hard_link(&from, &path).is_err() {
                fs::copy(&from, &part).at(&part)?;
                File::open(&part).and_then(|f| f.sync_all()).at(&part)?;
                fs::rename(&part, &path).at(&path)?;
            }
        } else if let Some((_, refs)) = files.iter().find(|(n, _)| n == name) {
            job.unpack(&path, want, refs, &base)?;
        }
    }
    manifest::write(dir, m).map_err(|e| Error::Dataset(format!("{e:#}")))?;
    let receipt = Receipt {
        package: p.id.clone(),
        signer: p.signer.fingerprint(),
        installed: manifest::now(),
        packed: d.packed.clone(),
        obtained: d.obtained.clone(),
        region: d.region.clone(),
        changes: d.changes,
    };
    let path = dir.join(RECEIPT);
    let json = serde_json::to_vec_pretty(&receipt).map_err(|e| Error::Dataset(e.to_string()))?;
    fs::write(&path, json).at(&path)?;
    File::open(&path).and_then(|f| f.sync_all()).at(&path)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o755)).at(dir)?;
    sync_dir(dir)
}
