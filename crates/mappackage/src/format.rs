//! Layout of a package, see `docs/PACKAGES.md`:
//!
//! ```text
//! magic, version, lengths | signature | key || description | table || blocks
//! ```
//!
//! Format 1 carries a map, format 2 carries layers of the data engine: only
//! the description differs. Format 3 is a map again, an update that has
//! differences between unpacked contents, see [`crate::patch`]. A program that
//! does not know a format refuses it by its number.

use crate::layers::{Changes, LayerRecord, LayersDescription};
use crate::patch::MAX_OUT;
use crate::{At, Error, PublicKey, Result, SigningKey, TrustStore};
use geobuild::manifest::{FileRecord, Manifest, SourceRecord};
use geocore::body::EARTH;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;

pub const MAGIC: &[u8; 8] = b"JMAPPKG\0";
pub const MAP: u32 = 1;
pub const LAYERS: u32 = 2;
/// A map with [`Place::Patch`].
pub const UPDATE: u32 = 3;
/// Magic, version, two lengths; then the signature and the key.
const PREFIX: usize = 20;
pub const HEADER: usize = PREFIX + 64 + 32;
/// Read before the signature is known to be good, so not much.
const MAX_DESCRIPTION: u32 = 4 << 20;
const MAX_TABLE: u32 = 128 << 20;
/// Raise it when packages start to need a newer reader of the data files.
const PLATFORM: &str = "0.2.0";
/// Of packages of format [`UPDATE`].
pub const PLATFORM_UPDATE: &str = "0.3.0";
/// Of maps of other bodies. Older programs do not look at the body: they would
/// take the Moon for the Earth and write a manifest without the word.
const PLATFORM_BODY: &str = "1.0.0";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackageKind {
    /// A version of a dataset; [`crate::install`].
    #[default]
    Map,
    /// Layers of the data engine; [`crate::unpack_layers`].
    Layers,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Description {
    /// Becomes `manifest.json`; sizes and hashes of the files are in it.
    pub manifest: Manifest,
    /// The oldest version of the program that can install the package.
    pub platform: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<Base>,
    // Programs of 0.2 do not know the rest and ignore it.
    #[serde(default)]
    pub kind: PackageKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bbox: Option<[f64; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub obtained: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub packed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes: Option<Changes>,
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
    /// In the package, as a difference from the base: [`crate::patch`].
    Patch { offset: u64, bytes: u32 },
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
const PATCH: u32 = u32::MAX - 1;

pub fn damaged(what: impl Into<String>) -> Error {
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
        if !plain(name)
            || [geobuild::manifest::FILE, crate::RECEIPT].contains(&name.as_str())
            || name.ends_with(".part")
        {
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

/// UTC to the second, always 20 characters: such texts are ordered like the
/// times they mean.
pub fn is_time(t: &str) -> bool {
    t.len() == 20
        && t.bytes().zip(b"0000-00-00T00:00:00Z").all(|(b, p)| {
            if *p == b'0' {
                b.is_ascii_digit()
            } else {
                b == *p
            }
        })
}

/// Checks of the optional fields, the same in both formats.
pub fn check_about(
    region: Option<&str>,
    bbox: Option<[f64; 4]>,
    times: [Option<&str>; 2],
) -> Result<(), String> {
    if region.is_some_and(|r| r.is_empty() || r.len() > 200 || r.chars().any(char::is_control)) {
        return Err("bad name of the region".into());
    }
    if let Some([w, s, e, n]) = bbox
        && !(-180.0 <= w && w < e && e <= 180.0 && -90.0 <= s && s < n && n <= 90.0)
    {
        return Err("bad box".into());
    }
    if times.into_iter().flatten().any(|t| !is_time(t)) {
        return Err("bad time".into());
    }
    Ok(())
}

impl Description {
    pub fn new(manifest: Manifest, base: Option<Base>) -> Self {
        let earth = manifest.body() == Some(&EARTH);
        Self {
            platform: if earth { PLATFORM } else { PLATFORM_BODY }.into(),
            manifest,
            base,
            kind: PackageKind::Map,
            region: None,
            bbox: None,
            obtained: None,
            packed: None,
            changes: None,
        }
    }

    fn check(&self) -> Result<()> {
        check_names(&self.manifest).map_err(damaged)?;
        if self.kind != PackageKind::Map {
            return Err(damaged("kind of the package"));
        }
        let times = [self.obtained.as_deref(), self.packed.as_deref()];
        check_about(self.region.as_deref(), self.bbox, times).map_err(damaged)?;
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
}

/// What the description says, by the format.
#[derive(Clone, Debug)]
pub enum Content {
    Map(Box<Description>),
    Layers(Box<LayersDescription>),
}

impl Content {
    fn parse(format: u32, json: &[u8]) -> Result<Self> {
        let bad = |e| damaged(format!("description: {e}"));
        let c = if format == LAYERS {
            let d: LayersDescription = serde_json::from_slice(json).map_err(bad)?;
            d.check().map_err(damaged)?;
            Self::Layers(Box::new(d))
        } else {
            let d: Description = serde_json::from_slice(json).map_err(bad)?;
            d.check()?;
            Self::Map(Box::new(d))
        };
        parse_version(c.platform()).ok_or_else(|| damaged("platform version"))?;
        Ok(c)
    }

    pub fn platform(&self) -> &str {
        match self {
            Self::Map(d) => &d.platform,
            Self::Layers(d) => &d.platform,
        }
    }

    pub fn files(&self) -> &BTreeMap<String, FileRecord> {
        match self {
            Self::Map(d) => &d.manifest.files,
            Self::Layers(d) => &d.files,
        }
    }

    pub fn base(&self) -> Option<&Base> {
        match self {
            Self::Map(d) => d.base.as_ref(),
            Self::Layers(_) => None,
        }
    }

    /// Whether the file is copied whole from the base.
    pub fn same(&self, name: &str) -> Option<&str> {
        self.base()?.same.get(name).map(String::as_str)
    }

    /// Of the files of the base, by their numbers.
    pub fn base_sizes(&self) -> Vec<u64> {
        let files = self.base().map(|b| b.files.values());
        files.into_iter().flatten().map(|f| f.bytes).collect()
    }

    pub fn check_platform(&self) -> Result<()> {
        if !supported(self.platform()) {
            return Err(Error::Platform(self.platform().to_owned()));
        }
        Ok(())
    }
}

/// Whether this program is new enough for a package that wants `platform`.
/// An unreadable version is not supported.
pub fn supported(platform: &str) -> bool {
    parse_version(platform)
        .is_some_and(|p| parse_version(env!("CARGO_PKG_VERSION")).is_some_and(|own| p <= own))
}

pub fn newer<'a>(a: &'a str, b: &'a str) -> &'a str {
    if parse_version(a) < parse_version(b) {
        b
    } else {
        a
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
                Place::Patch { offset, bytes } => (bytes, PATCH, offset),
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
    fn decode(b: &[u8], format: u32, d: &Content, data: u64) -> Result<Self> {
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
        let base: Vec<&FileRecord> = d
            .base()
            .iter()
            .flat_map(|base| base.files.values())
            .collect();
        let mut next = 0u64;
        let mut blocks = Vec::with_capacity(n);
        for i in (4..refs_at).step_by(BLOCK) {
            let mut hash = [0; 32];
            hash.copy_from_slice(&b[i..i + 32]);
            let (raw, bytes, file) = (u32_at(i + 32), u32_at(i + 36), u32_at(i + 40));
            let offset = u64::from(u32_at(i + 44)) | u64::from(u32_at(i + 48)) << 32;
            let mut ok = raw > 0 && bytes > 0;
            if file == PATCH {
                ok &= format == UPDATE && d.base().is_some();
                ok &= raw.max(bytes) as usize <= MAX_OUT;
            } else {
                ok &= raw as usize <= crate::chunk::MAX && bytes <= raw;
            }
            let place = if file == PATCH {
                ok &= offset == next;
                next = next.saturating_add(bytes.into());
                Place::Patch { offset, bytes }
            } else if file == NO_FILE {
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
    pub fn files<'a>(&'a self, d: &'a Content) -> Result<Vec<(&'a str, &'a [u32])>> {
        let mut rest = &self.refs[..];
        let mut out = Vec::new();
        for (name, f) in d.files() {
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
    // The formats have contexts of their own.
    let context: &[u8] = match prefix[8] {
        2 => b"jafari-maps package v2\0",
        3 => b"jafari-maps package v3\0",
        _ => b"jafari-maps package v1\0",
    };
    let mut h = blake3::Hasher::new();
    h.update(prefix).update(description);
    h.update(table);
    [context, h.finalize().as_bytes()].concat()
}

/// Everything before the blocks.
pub fn encode_head(format: u32, d: &[u8], table: &[u8], key: &SigningKey) -> Result<Vec<u8>> {
    let len = |b: &[u8], max: u32| {
        u32::try_from(b.len())
            .ok()
            .filter(|&n| n <= max)
            .ok_or_else(|| Error::Dataset("too large for one package".into()))
    };
    let mut o = Vec::with_capacity(HEADER + d.len() + table.len());
    o.extend(MAGIC);
    o.extend(format.to_le_bytes());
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
    pub content: Content,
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
        let format = u32_at(8);
        if ![MAP, LAYERS, UPDATE].contains(&format) {
            return Err(Error::Format(format));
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
        let content = Content::parse(format, &d)?;
        let table = Table::decode(&table, format, &content, meta.len() - data)?;
        let mut id = blake3::Hasher::new();
        id.update(&message).update(&signer.0);
        Ok(Self {
            file,
            id: id.finalize().to_hex()[..32].to_owned(),
            bytes: meta.len(),
            signer,
            content,
            table,
            data,
        })
    }

    /// The description of a map; a package of layers is an error.
    pub fn map(&self) -> Result<&Description> {
        match &self.content {
            Content::Map(d) => Ok(d),
            Content::Layers(_) => Err(Error::Kind("layers")),
        }
    }

    pub fn layers(&self) -> Result<&LayersDescription> {
        match &self.content {
            Content::Layers(d) => Ok(d),
            Content::Map(_) => Err(Error::Kind("a map")),
        }
    }

    pub fn info(&self, trust: &TrustStore) -> PackageInfo {
        let files = self.content.files();
        let mut i = PackageInfo {
            id: self.id.clone(),
            kind: PackageKind::Map,
            dataset: String::new(),
            version: String::new(),
            body: None,
            names: BTreeMap::new(),
            created: String::new(),
            bytes: self.bytes,
            unpacked: files.values().map(|f| f.bytes).sum(),
            files: files
                .iter()
                .map(|(name, f)| PackedFile {
                    name: name.clone(),
                    bytes: f.bytes,
                })
                .collect(),
            sources: Vec::new(),
            needs: None,
            base: None,
            region: None,
            bbox: None,
            obtained: None,
            packed: None,
            changes: None,
            layers: Vec::new(),
            platform: self.content.platform().to_owned(),
            signer: self.signer.fingerprint(),
            trusted_by: trust.name_of(&self.signer).map(str::to_owned),
        };
        match &self.content {
            Content::Map(d) => {
                let m = &d.manifest;
                i.dataset.clone_from(&m.id);
                i.version.clone_from(&m.version);
                i.body.clone_from(&m.body);
                i.names.clone_from(&m.names);
                i.created.clone_from(&m.created);
                i.sources.clone_from(&m.sources);
                i.needs = d.base.as_ref().map(|b| b.version.clone());
                i.base.clone_from(&i.needs);
                i.region.clone_from(&d.region);
                i.bbox = d.bbox.or(Some(m.bbox));
                i.obtained.clone_from(&d.obtained);
                i.packed.clone_from(&d.packed);
                i.changes = d.changes;
            }
            Content::Layers(d) => {
                i.kind = PackageKind::Layers;
                i.dataset.clone_from(&d.id);
                i.version.clone_from(&d.version);
                i.names.clone_from(&d.names);
                i.created.clone_from(&d.packed);
                i.sources = d.layers.iter().map(LayerRecord::source_record).collect();
                i.base.clone_from(&d.base);
                i.region.clone_from(&d.region);
                i.bbox = d.bbox;
                i.obtained.clone_from(&d.obtained);
                i.packed = Some(d.packed.clone());
                i.changes = d.changes();
                i.layers.clone_from(&d.layers);
            }
        }
        i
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
    pub kind: PackageKind,
    /// Id of the dataset, or the name of a package of layers.
    pub dataset: String,
    pub version: String,
    /// Which body it is a map of, if not the Earth.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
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
    /// Layers say it one by one: [`LayerRecord::base`].
    pub needs: Option<String>,
    /// For a map the same as `needs`; for layers the package this one follows.
    pub base: Option<String>,
    /// Name of the area as its maker wrote it.
    pub region: Option<String>,
    /// West, south, east, north.
    pub bbox: Option<[f64; 4]>,
    /// State of the data, RFC 3339.
    pub obtained: Option<String>,
    /// When the package was made, RFC 3339. Absent in packages of 0.2.
    pub packed: Option<String>,
    /// Objects, against `base`.
    pub changes: Option<Changes>,
    /// Of a package of layers.
    pub layers: Vec<LayerRecord>,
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
