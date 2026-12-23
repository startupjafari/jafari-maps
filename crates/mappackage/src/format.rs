//! Layout of a package, see `docs/PACKAGES.md`:
//!
//! ```text
//! magic, version, lengths | signature | key || description | table || blocks
//! ```

use crate::{At, Error, PublicKey, Result, SigningKey, TrustStore};
use geobuild::manifest::{FileRecord, Manifest, SourceRecord};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;

pub const MAGIC: &[u8; 8] = b"JMAPPKG\0";
pub const VERSION: u32 = 1;
/// Magic, version, two lengths; then the signature and the key.
const PREFIX: usize = 20;
pub const HEADER: usize = PREFIX + 64 + 32;
/// Read before the signature is known to be good, so not much.
const MAX_DESCRIPTION: u32 = 4 << 20;
const MAX_TABLE: u32 = 128 << 20;
/// Raise it when packages start to need a newer reader of the data files.
const PLATFORM: &str = "0.2.0";
const CONTEXT: &[u8] = b"jafari-maps package v1\0";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Description {
    /// Becomes `manifest.json`; sizes and hashes of the files are in it.
    pub manifest: Manifest,
    /// The oldest version of the program that can install the package.
    pub platform: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<Base>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Base {
    pub version: String,
    /// Files of the base that this package takes data from.
    pub files: BTreeMap<String, FileRecord>,
    /// Files that are equal to one of the base: name here, name there.
    pub same: BTreeMap<String, String>,
}

/// Where a block is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// In the package, from the start of the blocks; compressed if shorter
    /// than the content.
    Package { offset: u64, bytes: u32 },
    /// In a file of the base, by its number.
    Base { file: u32, offset: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    /// Of the bytes as they are stored, so nothing unchecked reaches the
    /// decompressor.
    pub hash: [u8; 32],
    /// Length of the content.
    pub raw: u32,
    pub place: Place,
}

/// Blocks, then the numbers of the blocks each file consists of, in the
/// order of the names in the manifest.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    pub blocks: Vec<Block>,
    pub refs: Vec<u32>,
}

const BLOCK: usize = 32 + 4 + 4 + 4 + 8;
const NO_FILE: u32 = u32::MAX;

fn damaged(what: impl Into<String>) -> Error {
    Error::Damaged(what.into())
}

/// Names become files and directories: nothing but plain words.
pub fn plain(name: &str) -> bool {
    (1..=100).contains(&name.len())
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

/// What must hold for any dataset we pack or unpack.
pub fn check_names(m: &Manifest) -> Result<(), String> {
    m.check().map_err(|e| e.to_string())?;
    // `current` is a file next to the versions. The server does not show longer names.
    if [&m.id, &m.version]
        .iter()
        .any(|n| !plain(n) || n.len() > 64)
        || m.version == "current"
    {
        return Err(format!("bad name {:?} {:?}", m.id, m.version));
    }
    if m.files.is_empty() {
        return Err("no files".into());
    }
    let mut total = 0u64;
    for (name, f) in &m.files {
        if !plain(name) || name == geobuild::manifest::FILE || name.ends_with(".part") {
            return Err(format!("bad file name {name:?}"));
        }
        total = total.checked_add(f.bytes).ok_or("sizes overflow")?;
    }
    // Offsets are signed in the interfaces of the system.
    if total > i64::MAX as u64 {
        return Err("sizes overflow".into());
    }
    Ok(())
}

impl Description {
    pub fn new(manifest: Manifest, base: Option<Base>) -> Self {
        Self {
            manifest,
            platform: PLATFORM.into(),
            base,
        }
    }

    fn check(&self) -> Result<()> {
        check_names(&self.manifest).map_err(damaged)?;
        parse_version(&self.platform).ok_or_else(|| damaged("platform version"))?;
        if let Some(b) = &self.base {
            if !plain(&b.version) || b.version == self.manifest.version || b.version == "current" {
                return Err(damaged("base version"));
            }
            if !b.files.keys().all(|n| plain(n)) {
                return Err(damaged("file name in the base"));
            }
            for (name, from) in &b.same {
                let same = self.manifest.files.get(name).zip(b.files.get(from));
                if same.is_none_or(|(a, b)| a != b) {
                    return Err(damaged(format!("{name:?} is not in the base")));
                }
            }
        }
        Ok(())
    }

    /// Whether the file is copied whole from the base.
    pub fn same(&self, name: &str) -> Option<&str> {
        self.base.as_ref()?.same.get(name).map(String::as_str)
    }

    pub fn check_platform(&self) -> Result<()> {
        if parse_version(&self.platform) > parse_version(env!("CARGO_PKG_VERSION")) {
            return Err(Error::Platform(self.platform.clone()));
        }
        Ok(())
    }
}

fn parse_version(v: &str) -> Option<[u32; 3]> {
    let mut it = v.split('.').map(|p| p.parse().ok());
    let r = [it.next()??, it.next()??, it.next()??];
    it.next().is_none().then_some(r)
}

impl Table {
    pub fn encode(&self) -> Vec<u8> {
        let mut o = Vec::with_capacity(self.encoded_len());
        o.extend((self.blocks.len() as u32).to_le_bytes());
        for b in &self.blocks {
            let (bytes, file, offset) = match b.place {
                Place::Package { offset, bytes } => (bytes, NO_FILE, offset),
                Place::Base { file, offset } => (b.raw, file, offset),
            };
            o.extend(b.hash);
            o.extend(b.raw.to_le_bytes());
            o.extend(bytes.to_le_bytes());
            o.extend(file.to_le_bytes());
            o.extend(offset.to_le_bytes());
        }
        for r in &self.refs {
            o.extend(r.to_le_bytes());
        }
        o
    }

    pub fn encoded_len(&self) -> usize {
        4 + self.blocks.len() * BLOCK + self.refs.len() * 4
    }

    /// Checks everything that can be checked without reading the blocks.
    /// `data` is the length of the blocks in the package.
    fn decode(b: &[u8], d: &Description, data: u64) -> Result<Self> {
        let u32_at = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        if b.len() < 4 {
            return Err(damaged("table of blocks"));
        }
        let n = u32_at(0) as usize;
        let refs_at = n
            .checked_mul(BLOCK)
            .and_then(|x| x.checked_add(4))
            .filter(|&x| x <= b.len() && (b.len() - x).is_multiple_of(4))
            .ok_or_else(|| damaged("table of blocks"))?;
        let base: Vec<&FileRecord> = d.base.iter().flat_map(|base| base.files.values()).collect();
        let mut next = 0u64;
        let mut blocks = Vec::with_capacity(n);
        for i in (4..refs_at).step_by(BLOCK) {
            let mut hash = [0; 32];
            hash.copy_from_slice(&b[i..i + 32]);
            let (raw, bytes, file) = (u32_at(i + 32), u32_at(i + 36), u32_at(i + 40));
            let offset = u64::from(u32_at(i + 44)) | u64::from(u32_at(i + 48)) << 32;
            let mut ok = raw > 0 && raw as usize <= crate::chunk::MAX && bytes > 0 && bytes <= raw;
            let place = if file == NO_FILE {
                // Blocks follow each other: none is hidden, none overlaps.
                ok &= offset == next;
                next = next.saturating_add(bytes.into());
                Place::Package { offset, bytes }
            } else {
                let end = offset.checked_add(raw.into());
                let f = base.get(file as usize);
                ok &= bytes == raw && end.zip(f).is_some_and(|(e, f)| e <= f.bytes);
                Place::Base { file, offset }
            };
            if !ok {
                return Err(damaged("block"));
            }
            blocks.push(Block { hash, raw, place });
        }
        if next != data {
            return Err(damaged(
                "the blocks have another length: is the file complete?",
            ));
        }
        let refs: Vec<u32> = (refs_at..b.len()).step_by(4).map(u32_at).collect();
        if refs.iter().any(|&r| r as usize >= n) {
            return Err(damaged("number of a block"));
        }
        let t = Self { blocks, refs };
        t.files(d)?;
        Ok(t)
    }

    /// The numbers of blocks by file, without the files taken whole.
    pub fn files<'a>(&'a self, d: &'a Description) -> Result<Vec<(&'a str, &'a [u32])>> {
        let mut rest = &self.refs[..];
        let mut out = Vec::new();
        for (name, f) in &d.manifest.files {
            if d.same(name).is_some() {
                continue;
            }
            let (mut n, mut bytes) = (0, 0u64);
            while bytes < f.bytes {
                let r = *rest.get(n).ok_or_else(|| damaged("too few blocks"))?;
                bytes += u64::from(self.blocks[r as usize].raw);
                n += 1;
            }
            if bytes != f.bytes {
                return Err(damaged(format!("blocks of {name}")));
            }
            let (own, others) = rest.split_at(n);
            out.push((name.as_str(), own));
            rest = others;
        }
        if !rest.is_empty() {
            return Err(damaged("too many blocks"));
        }
        Ok(out)
    }
}

fn message(prefix: &[u8], description: &[u8], table: &[u8]) -> Vec<u8> {
    let mut h = blake3::Hasher::new();
    h.update(prefix).update(description);
    h.update(table);
    [CONTEXT, h.finalize().as_bytes()].concat()
}

/// Everything before the blocks.
pub fn encode_head(d: &[u8], table: &[u8], key: &SigningKey) -> Result<Vec<u8>> {
    let len = |b: &[u8], max: u32| {
        u32::try_from(b.len())
            .ok()
            .filter(|&n| n <= max)
            .ok_or_else(|| Error::Dataset("too large for one package".into()))
    };
    let mut o = Vec::with_capacity(HEADER + d.len() + table.len());
    o.extend(MAGIC);
    o.extend(VERSION.to_le_bytes());
    o.extend(len(d, MAX_DESCRIPTION)?.to_le_bytes());
    o.extend(len(table, MAX_TABLE)?.to_le_bytes());
    let signature = key.sign(&message(&o, d, table));
    o.extend(signature);
    o.extend(key.public().0);
    o.extend(d);
    o.extend(table);
    Ok(o)
}

/// A package whose signature is right; whose key it is, is not decided here.
#[derive(Debug)]
pub struct Package {
    pub file: File,
    /// Of the signed part: the same package always has the same.
    pub id: String,
    pub bytes: u64,
    pub signer: PublicKey,
    pub description: Description,
    pub table: Table,
    /// Offset of the blocks.
    pub data: u64,
}

impl Package {
    pub fn open(path: &Path) -> Result<Self> {
        let mut file = File::open(path).at(path)?;
        let meta = file.metadata().at(path)?;
        if !meta.is_file() || meta.len() < HEADER as u64 {
            return Err(Error::NotPackage);
        }
        let mut head = [0; HEADER];
        file.read_exact(&mut head).at(path)?;
        let u32_at =
            |i: usize| u32::from_le_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]);
        if &head[..8] != MAGIC {
            return Err(Error::NotPackage);
        }
        if u32_at(8) != VERSION {
            return Err(Error::Format(u32_at(8)));
        }
        let (d_len, t_len) = (u32_at(12), u32_at(16));
        let data = HEADER as u64 + u64::from(d_len) + u64::from(t_len);
        // Before memory is taken for them.
        if d_len > MAX_DESCRIPTION || t_len > MAX_TABLE || data > meta.len() {
            return Err(damaged("the file is not complete"));
        }
        let mut d = vec![0; d_len as usize];
        let mut table = vec![0; t_len as usize];
        file.read_exact(&mut d).at(path)?;
        file.read_exact(&mut table).at(path)?;
        let mut key = [0; 32];
        key.copy_from_slice(&head[PREFIX + 64..]);
        let signer = PublicKey(key);
        let message = message(&head[..PREFIX], &d, &table);
        if !signer.verify(&message, &head[PREFIX..PREFIX + 64]) {
            return Err(Error::BadSignature);
        }
        let description: Description =
            serde_json::from_slice(&d).map_err(|e| damaged(format!("description: {e}")))?;
        description.check()?;
        let table = Table::decode(&table, &description, meta.len() - data)?;
        let mut id = blake3::Hasher::new();
        id.update(&message).update(&signer.0);
        Ok(Self {
            file,
            id: id.finalize().to_hex()[..32].to_owned(),
            bytes: meta.len(),
            signer,
            description,
            table,
            data,
        })
    }

    pub fn info(&self, trust: &TrustStore) -> PackageInfo {
        let m = &self.description.manifest;
        PackageInfo {
            id: self.id.clone(),
            dataset: m.id.clone(),
            version: m.version.clone(),
            names: m.names.clone(),
            created: m.created.clone(),
            bytes: self.bytes,
            unpacked: m.files.values().map(|f| f.bytes).sum(),
            files: m
                .files
                .iter()
                .map(|(name, f)| PackedFile {
                    name: name.clone(),
                    bytes: f.bytes,
                })
                .collect(),
            sources: m.sources.clone(),
            needs: self.description.base.as_ref().map(|b| b.version.clone()),
            platform: self.description.platform.clone(),
            signer: self.signer.fingerprint(),
            trusted_by: trust.name_of(&self.signer).map(str::to_owned),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PackedFile {
    pub name: String,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PackageInfo {
    /// Of the package itself, 32 hexadecimal digits; see [`crate::discard`].
    pub id: String,
    pub dataset: String,
    pub version: String,
    pub names: BTreeMap<String, String>,
    /// When the dataset was built, RFC 3339.
    pub created: String,
    /// Size of the package.
    pub bytes: u64,
    /// Size of the dataset after installation.
    pub unpacked: u64,
    pub files: Vec<PackedFile>,
    pub sources: Vec<SourceRecord>,
    /// The version that must be installed first: the package is an update.
    pub needs: Option<String>,
    /// The oldest version of the program that can install it.
    pub platform: String,
    /// Fingerprint of the key it is signed with.
    pub signer: String,
    /// Name of that key in the trust store; `None` — it will not be installed.
    pub trusted_by: Option<String>,
}

/// Reads and checks everything except the blocks: they are checked when they
/// are installed. A package of an unknown signer is shown as such.
pub fn inspect(package: &Path, trust: &TrustStore) -> Result<PackageInfo> {
    Ok(Package::open(package)?.info(trust))
}
