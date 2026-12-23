use crate::format::{Package, Place, plain};
use crate::{At, Control, Error, Result, TrustStore, go};
use geobuild::manifest::{self, FileRecord, Manifest};
use serde::Serialize;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{FileExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// Left free for the manifest, directories and everybody else.
const RESERVE: u64 = 64 << 20;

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
fn lock(staging: &Path) -> Result<File> {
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

fn remove(dir: &Path) -> Result<()> {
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

fn free(dir: &Path) -> Result<u64> {
    let s = rustix::fs::statvfs(dir)
        .map_err(std::io::Error::from)
        .at(dir)?;
    Ok(s.f_bavail.saturating_mul(s.f_frsize))
}

struct Job<'a> {
    package: &'a Package,
    control: &'a dyn Control,
    done: u64,
    total: u64,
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
    fn matches(&mut self, path: &Path, want: &FileRecord) -> Result<bool> {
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

    /// Writes one file from its blocks, continuing `path.part` if it exists.
    fn unpack(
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
            let mut stored = Vec::new();
            let mut raw = Vec::with_capacity(crate::chunk::MAX);
            for &r in &refs[first..] {
                let b = &blocks[r as usize];
                let bad = |what: &str| Error::Damaged(format!("{what}, block {r}"));
                match b.place {
                    Place::Package { offset, bytes } => {
                        stored.resize(bytes as usize, 0);
                        self.package
                            .file
                            .read_exact_at(&mut stored, self.package.data + offset)
                            .map_err(|e| bad(&e.to_string()))?;
                    }
                    Place::Base { file, offset } => {
                        let (name, f) = &base[file as usize];
                        stored.resize(b.raw as usize, 0);
                        f.read_exact_at(&mut stored, offset).at(name)?;
                    }
                }
                if *blake3::hash(&stored).as_bytes() != b.hash {
                    return Err(match b.place {
                        Place::Package { .. } => bad("wrong checksum"),
                        Place::Base { file, .. } => Error::WrongBase(format!(
                            "{} is damaged",
                            base[file as usize].0.display()
                        )),
                    });
                }
                let content = if stored.len() == b.raw as usize {
                    &stored
                } else {
                    raw.clear();
                    // The capacity is the limit: a block cannot grow over it.
                    let n = zstd::bulk::Decompressor::new()
                        .and_then(|mut d| d.decompress_to_buffer(&stored, &mut raw))
                        .map_err(|_| bad("compression"))?;
                    if n != b.raw as usize {
                        return Err(bad("wrong length"));
                    }
                    &raw
                };
                h.update(content);
                out.write_all(content).at(&part)?;
                self.advance(content.len() as u64)?;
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

/// Installs a package next to the other versions of its dataset. It does not
/// become the current one: see [`geobuild::manifest::set_current`].
///
/// After [`Error::Paused`], a failure or a killed process the same call
/// continues; [`Error::Cancelled`] removes everything.
pub fn install(
    package: &Path,
    data: &Path,
    trust: &TrustStore,
    c: &dyn Control,
) -> Result<Installed> {
    let p = Package::open(package)?;
    if trust.name_of(&p.signer).is_none() {
        return Err(Error::Untrusted(p.signer.fingerprint()));
    }
    let d = &p.description;
    d.check_platform()?;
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
    if matches!(r, Err(Error::Cancelled)) {
        remove(&dir)?;
    }
    r?;

    fs::create_dir_all(&region).at(&region)?;
    // Fails if another program has made this version meanwhile.
    fs::rename(&dir, &target).at(&target)?;
    sync_dir(&region)?;
    Ok(result(false))
}

fn sync_dir(dir: &Path) -> Result<()> {
    File::open(dir).and_then(|d| d.sync_all()).at(dir)
}

fn unpack(p: &Package, m: &Manifest, region: &Path, dir: &Path, c: &dyn Control) -> Result<()> {
    let d = &p.description;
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
    let files = p.table.files(d)?;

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
            .iter()
            .map(|(n, _)| m.files[*n].bytes.saturating_sub(present(n)))
            .sum::<u64>();
    let have = free(dir)?;
    if need > have {
        // Nothing new was written, but an empty directory is of no use.
        let _ = fs::remove_dir(dir);
        return Err(Error::NoSpace { need, free: have });
    }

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
        if let Some(from) = d.same(name) {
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
    fs::set_permissions(dir, fs::Permissions::from_mode(0o755)).at(dir)?;
    sync_dir(dir)
}
