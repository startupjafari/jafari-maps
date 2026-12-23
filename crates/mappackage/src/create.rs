use crate::chunk::split;
use crate::format::{self, Base, Block, Description, Package, PackageInfo, Place, Table};
use crate::format::{check_about, check_names, encode_head};
use crate::layers::Changes;
use crate::{At, Control, Error, PackOptions, Result, SigningKey, TrustStore, go};
use geobuild::manifest::{self, Manifest};
use rayon::prelude::*;
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::os::unix::fs::{FileExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// Against level 3 the packages are 4 % smaller and take twice as long to
/// make; unpacking costs the same. See `docs/PACKAGES.md`.
const LEVEL: i32 = 9;
/// Blocks compressed at once; each is at most 64 KiB.
const BATCH: usize = 512;

pub fn dataset(e: impl std::fmt::Display) -> Error {
    Error::Dataset(e.to_string())
}

fn open(dir: &Path) -> Result<Manifest> {
    let m = manifest::read(dir).map_err(|e| dataset(format!("{e:#}")))?;
    check_names(&m).map_err(dataset)?;
    Ok(m)
}

/// What the maker tells about a package of a map; nothing of it is needed to
/// install it.
#[derive(Clone, Debug, Default)]
pub struct About {
    /// Name of the area for people.
    pub region: Option<String>,
    /// State of the data, RFC 3339 in UTC to the second; by default the newest
    /// time among the sources.
    pub obtained: Option<String>,
    /// Objects against the base, counted by the caller.
    pub changes: Option<Changes>,
}

/// [`create_with`] without anything to tell.
pub fn create(
    dataset_dir: &Path,
    out: &Path,
    key: &SigningKey,
    o: &PackOptions,
    c: &dyn Control,
) -> Result<PackageInfo> {
    create_with(dataset_dir, out, key, o, &About::default(), c)
}

/// Packs a dataset directory. `out` appears only when it is complete, and
/// must not exist.
pub fn create_with(
    dataset_dir: &Path,
    out: &Path,
    key: &SigningKey,
    o: &PackOptions,
    about: &About,
    c: &dyn Control,
) -> Result<PackageInfo> {
    if out.exists() {
        return Err(Error::Exists(out.display().to_string()));
    }
    let mut m = open(dataset_dir)?;
    if let Some(names) = &o.files {
        for n in names {
            if !m.files.contains_key(n) {
                return Err(dataset(format!("there is no file {n:?}")));
            }
        }
        m.files.retain(|n, _| names.contains(n));
        if m.files.is_empty() {
            return Err(dataset("no files are chosen"));
        }
    }

    let mut base = None;
    let mut base_blocks: HashMap<[u8; 32], (u32, u64)> = HashMap::new();
    let mut done = 0u64;
    let own = |b: &Option<Base>| -> u64 {
        let same = |n: &str| b.as_ref().is_some_and(|b| b.same.contains_key(n));
        m.files
            .iter()
            .filter(|(n, _)| !same(n))
            .map(|(_, f)| f.bytes)
            .sum()
    };
    let mut total = 0;
    if let Some(dir) = &o.base {
        let bm = open(dir)?;
        if bm.id != m.id || bm.version == m.version {
            return Err(dataset("the base must be another version of this dataset"));
        }
        let mut b = Base {
            version: bm.version.clone(),
            files: BTreeMap::new(),
            same: BTreeMap::new(),
        };
        for (name, f) in &m.files {
            if let Some((from, r)) = bm.files.iter().find(|(_, r)| *r == f) {
                b.same.insert(name.clone(), from.clone());
                b.files.insert(from.clone(), r.clone());
            } else if let Some(r) = bm.files.get(name) {
                b.files.insert(name.clone(), r.clone());
            }
        }
        // Files that are the same are compared by their hashes only.
        let search = |n: &str| m.files.contains_key(n) && !b.same.contains_key(n);
        let list: Vec<(u32, &String, &manifest::FileRecord)> = (0..)
            .zip(&b.files)
            .filter(|(_, (n, _))| search(n))
            .map(|(i, (n, r))| (i, n, r))
            .collect();
        let old: u64 = list.iter().map(|(_, _, r)| r.bytes).sum();
        base = Some(b.clone());
        total = old + 2 * own(&base);
        for (i, name, r) in list {
            split(
                &dir.join(name),
                r,
                c,
                &mut |n| {
                    done += n;
                    c.progress(done, total);
                },
                &mut |at, bytes| {
                    base_blocks
                        .entry(*blake3::hash(bytes).as_bytes())
                        .or_insert((i, at));
                },
            )?;
        }
    }
    if total == 0 {
        total = 2 * own(&base);
    }

    let mut d = Description::new(m.clone(), base);
    d.region.clone_from(&about.region);
    d.bbox = Some(m.bbox);
    d.packed = Some(manifest::now());
    d.changes = about.changes.filter(|_| d.base.is_some());
    d.obtained = about.obtained.clone().or_else(|| {
        let newest = m.sources.iter().filter_map(|s| s.timestamp).max()?;
        time(newest)
    });
    let times = [d.obtained.as_deref(), None];
    check_about(d.region.as_deref(), d.bbox, times).map_err(dataset)?;
    let list = m
        .files
        .iter()
        .filter(|(n, _)| d.base.as_ref().is_none_or(|b| !b.same.contains_key(*n)))
        .map(|(n, f)| (dataset_dir.join(n), f))
        .collect::<Vec<_>>();
    let json = serde_json::to_vec(&d).map_err(dataset)?;
    let known = Known {
        blocks: base_blocks,
        done,
        total,
    };
    write(format::MAP, &json, &list, known, out, key, c)
}

/// Seconds since 1970 as RFC 3339.
pub fn time(seconds: i64) -> Option<String> {
    let t = chrono::DateTime::from_timestamp(seconds, 0)?;
    let t = t.format("%Y-%m-%dT%H:%M:%SZ").to_string();
    format::is_time(&t).then_some(t)
}

/// What was found out before the package is written.
#[derive(Default)]
pub struct Known {
    /// Blocks of the base by their hash: the number of a file, the offset.
    pub blocks: HashMap<[u8; 32], (u32, u64)>,
    pub done: u64,
    /// `done` and twice the size of the files.
    pub total: u64,
}

/// Writes a package of these files, in the order of their names.
pub fn write(
    format: u32,
    json: &[u8],
    files: &[(PathBuf, &manifest::FileRecord)],
    base: Known,
    out: &Path,
    key: &SigningKey,
    c: &dyn Control,
) -> Result<PackageInfo> {
    let Known {
        blocks: base_blocks,
        mut done,
        total,
    } = base;
    // First pass: borders. After it the size of everything before the blocks
    // is known, so the blocks are written once, straight to their place.
    let mut table = Table::default();
    let mut known: HashMap<[u8; 32], u32> = HashMap::new();
    let mut sources = Vec::new(); // of the blocks to store: file, offset, content
    for (path, f) in files {
        let file = sources.len();
        let mut found = Vec::new();
        split(
            path,
            f,
            c,
            &mut |n| {
                done += n;
                c.progress(done, total);
            },
            &mut |at, bytes| {
                let hash = *blake3::hash(bytes).as_bytes();
                let n = *known.entry(hash).or_insert_with(|| {
                    let place = match base_blocks.get(&hash) {
                        Some(&(file, offset)) => Place::Base { file, offset },
                        None => {
                            found.push((table.blocks.len(), at));
                            // Filled in by the second pass.
                            Place::Package {
                                offset: 0,
                                bytes: 0,
                            }
                        }
                    };
                    table.blocks.push(Block {
                        hash,
                        raw: bytes.len() as u32,
                        place,
                    });
                    (table.blocks.len() - 1) as u32
                });
                table.refs.push(n);
            },
        )?;
        debug_assert_eq!(file, sources.len());
        sources.push((path, found));
    }

    // Also the check that the limits are kept, before the long part.
    let head = encode_head(format, json, &table.encode(), key)?.len() as u64;
    let dir = match out.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let tmp = tempfile::NamedTempFile::new_in(dir).at(dir)?;
    let mut w = BufWriter::with_capacity(1 << 20, tmp.as_file());
    w.seek(SeekFrom::Start(head)).at(out)?;
    let mut offset = 0u64;
    let own_bytes: u64 = files.iter().map(|(_, f)| f.bytes).sum();
    let stored: u64 = sources
        .iter()
        .flat_map(|(_, l)| l)
        .map(|(i, _)| u64::from(table.blocks[*i].raw))
        .sum();
    // What the base or another block already has needs no second pass.
    done += own_bytes - stored;
    for (path, list) in &sources {
        let file = File::open(path).at(path)?;
        for batch in list.chunks(BATCH) {
            go(c)?;
            let packed: Vec<(usize, Vec<u8>)> = batch
                .par_iter()
                .map(|&(i, at)| {
                    let b = &table.blocks[i];
                    let mut raw = vec![0; b.raw as usize];
                    file.read_exact_at(&mut raw, at).at(path)?;
                    if *blake3::hash(&raw).as_bytes() != b.hash {
                        return Err(dataset(format!("{} is being changed", path.display())));
                    }
                    let z = zstd::bulk::compress(&raw, LEVEL).at(path)?;
                    Ok((i, if z.len() < raw.len() { z } else { raw }))
                })
                .collect::<Result<_>>()?;
            for (i, bytes) in packed {
                w.write_all(&bytes).at(out)?;
                let b = &mut table.blocks[i];
                b.hash = *blake3::hash(&bytes).as_bytes();
                b.place = Place::Package {
                    offset,
                    bytes: bytes.len() as u32,
                };
                offset += bytes.len() as u64;
                done += u64::from(b.raw);
            }
            c.progress(done, total);
        }
    }
    w.seek(SeekFrom::Start(0)).at(out)?;
    w.write_all(&encode_head(format, json, &table.encode(), key)?)
        .and_then(|()| w.flush())
        .at(out)?;
    drop(w);
    tmp.as_file()
        .set_permissions(std::fs::Permissions::from_mode(0o644))
        .and_then(|()| tmp.as_file().sync_all())
        .at(out)?;
    // The reader is stricter than this function: never publish what it
    // would refuse.
    let info = Package::open(tmp.path())?.info(&TrustStore::default());
    tmp.persist_noclobber(out).map_err(|e| e.error).at(out)?;
    Ok(info)
}
