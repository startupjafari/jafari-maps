//! OpenStreetMap PBF reader, written from the public format description.
//!
//! The file is mapped; blobs are inflated and parsed in parallel. A parsed
//! [`Block`] keeps tags as indexes into its own string table, so filtering
//! does not allocate.

use geocore::Coord;
use rayon::prelude::*;
use std::io::Read;
use std::ops::Range;
use std::path::Path;

pub mod write;
pub use write::{BlockWriter, Frame, frame, header};
pub(crate) use write::{MAX_OBJECTS, MAX_WEIGHT};

#[derive(Debug, thiserror::Error)]
pub enum PbfError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("broken PBF: {0}")]
    Broken(&'static str),
    #[error("the file needs unsupported feature {0:?}")]
    Unsupported(String),
}

type Result<T> = std::result::Result<T, PbfError>;
use PbfError::Broken;

/// Limits from the format description.
const MAX_HEADER: usize = 64 * 1024;
const MAX_BLOB: usize = 32 * 1024 * 1024;

// ---------------------------------------------------------------- protobuf --

enum Field<'a> {
    Int(u64),
    Bytes(&'a [u8]),
}

struct Proto<'a>(&'a [u8]);

impl<'a> Proto<'a> {
    #[inline]
    fn varint(&mut self) -> Result<u64> {
        let mut v = 0u64;
        for (i, &b) in self.0.iter().take(10).enumerate() {
            v |= u64::from(b & 0x7f) << (7 * i);
            if b < 0x80 {
                self.0 = &self.0[i + 1..];
                return Ok(v);
            }
        }
        Err(PbfError::Broken("varint"))
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if n > self.0.len() {
            return Err(PbfError::Broken("length"));
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }

    fn next(&mut self) -> Result<Option<(u32, Field<'a>)>> {
        if self.0.is_empty() {
            return Ok(None);
        }
        let key = self.varint()?;
        let field = match key & 7 {
            0 => Field::Int(self.varint()?),
            1 => Field::Bytes(self.take(8)?),
            2 => {
                let n = self.varint()? as usize;
                Field::Bytes(self.take(n)?)
            }
            5 => Field::Bytes(self.take(4)?),
            _ => return Err(PbfError::Broken("wire type")),
        };
        Ok(Some(((key >> 3) as u32, field)))
    }

    /// Values of a packed field.
    fn each(mut self, mut f: impl FnMut(u64) -> Result<()>) -> Result<()> {
        while !self.0.is_empty() {
            let v = self.varint()?;
            f(v)?;
        }
        Ok(())
    }
}

const fn zz(v: u64) -> i64 {
    (v >> 1) as i64 ^ -((v & 1) as i64)
}

// ------------------------------------------------------------------- model --

#[derive(Clone, Debug)]
pub struct Node {
    pub id: i64,
    pub coord: Coord,
    tags: Range<u32>,
}

#[derive(Clone, Debug)]
pub struct Way {
    pub id: i64,
    tags: Range<u32>,
    refs: Range<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberKind {
    Node,
    Way,
    Relation,
}

#[derive(Clone, Copy, Debug)]
pub struct Member {
    pub kind: MemberKind,
    pub id: i64,
    role: u32,
}

#[derive(Clone, Debug)]
pub struct Relation {
    pub id: i64,
    tags: Range<u32>,
    members: Range<u32>,
}

/// One decoded block. In practice a block holds one kind of element.
#[derive(Default)]
pub struct Block {
    strings: Vec<Box<str>>,
    tags: Vec<(u32, u32)>,
    refs: Vec<i64>,
    members: Vec<Member>,
    pub nodes: Vec<Node>,
    pub ways: Vec<Way>,
    pub relations: Vec<Relation>,
}

/// Tags of one element.
#[derive(Clone, Copy)]
pub struct Tags<'a> {
    strings: &'a [Box<str>],
    tags: &'a [(u32, u32)],
}

impl<'a> Tags<'a> {
    pub fn iter(self) -> impl Iterator<Item = (&'a str, &'a str)> {
        self.tags
            .iter()
            .map(move |&(k, v)| (&*self.strings[k as usize], &*self.strings[v as usize]))
    }

    pub fn get(self, key: &str) -> Option<&'a str> {
        self.iter().find(|(k, _)| *k == key).map(|(_, v)| v)
    }

    pub fn is_empty(self) -> bool {
        self.tags.is_empty()
    }
}

impl Block {
    fn tags_at(&self, r: &Range<u32>) -> Tags<'_> {
        Tags {
            strings: &self.strings,
            tags: &self.tags[r.start as usize..r.end as usize],
        }
    }

    pub fn node_tags(&self, n: &Node) -> Tags<'_> {
        self.tags_at(&n.tags)
    }

    pub fn way_tags(&self, w: &Way) -> Tags<'_> {
        self.tags_at(&w.tags)
    }

    pub fn relation_tags(&self, r: &Relation) -> Tags<'_> {
        self.tags_at(&r.tags)
    }

    /// Node ids of a way; a closed way repeats its first node at the end.
    pub fn way_refs(&self, w: &Way) -> &[i64] {
        &self.refs[w.refs.start as usize..w.refs.end as usize]
    }

    pub fn members(&self, r: &Relation) -> &[Member] {
        &self.members[r.members.start as usize..r.members.end as usize]
    }

    pub fn role(&self, m: &Member) -> &str {
        &self.strings[m.role as usize]
    }
}

// ----------------------------------------------------------------- parsing --

/// What to decode; skipping kinds saves most of the time of a pass.
#[derive(Clone, Copy, Debug)]
pub struct Want {
    pub nodes: bool,
    pub ways: bool,
    pub relations: bool,
}

impl Want {
    pub const ALL: Self = Self {
        nodes: true,
        ways: true,
        relations: true,
    };
    pub const NODES: Self = Self {
        nodes: true,
        ways: false,
        relations: false,
    };
    pub const WAYS: Self = Self {
        nodes: false,
        ways: true,
        relations: false,
    };
    pub const RELATIONS: Self = Self {
        nodes: false,
        ways: false,
        relations: true,
    };
}

fn string_index(v: u64, strings: usize) -> Result<u32> {
    if v < strings as u64 {
        Ok(v as u32)
    } else {
        Err(PbfError::Broken("string index"))
    }
}

fn parse_block(raw: &[u8], want: Want) -> Result<Block> {
    let mut b = Block::default();
    let (mut granularity, mut lat_off, mut lon_off) = (100i64, 0i64, 0i64);
    let mut groups = Vec::new();
    let mut p = Proto(raw);
    while let Some((n, f)) = p.next()? {
        match (n, f) {
            (1, Field::Bytes(t)) => {
                let mut t = Proto(t);
                while let Some((n, f)) = t.next()? {
                    if let (1, Field::Bytes(s)) = (n, f) {
                        b.strings.push(String::from_utf8_lossy(s).into());
                    }
                }
            }
            (2, Field::Bytes(g)) => groups.push(g),
            (17, Field::Int(v)) => granularity = v as i64,
            (19, Field::Int(v)) => lat_off = v as i64,
            (20, Field::Int(v)) => lon_off = v as i64,
            _ => {}
        }
    }
    // Source units are nanodegrees; ours are 1e-7 degrees.
    let coord = |lat: i64, lon: i64| -> Result<Coord> {
        let q = |off: i64, v: i64, max: i64| {
            let nano = v.checked_mul(granularity).and_then(|v| v.checked_add(off));
            nano.map(|v| (v + 50).div_euclid(100))
                .filter(|v| v.abs() <= max)
                .map(|v| v as i32)
                .ok_or(PbfError::Broken("coordinate"))
        };
        Ok(Coord::new(
            q(lon_off, lon, 1_800_000_000)?,
            q(lat_off, lat, 900_000_000)?,
        ))
    };
    for g in groups {
        let mut g = Proto(g);
        while let Some((n, f)) = g.next()? {
            let Field::Bytes(m) = f else { continue };
            match n {
                1 if want.nodes => parse_node(&mut b, m, &coord)?,
                2 if want.nodes => parse_dense(&mut b, m, &coord)?,
                3 if want.ways => parse_way(&mut b, m)?,
                4 if want.relations => parse_relation(&mut b, m)?,
                _ => {}
            }
        }
    }
    Ok(b)
}

/// Appends key/value pairs given as two packed arrays.
fn push_tags(b: &mut Block, keys: &[u8], vals: &[u8]) -> Result<Range<u32>> {
    let start = b.tags.len() as u32;
    let ns = b.strings.len();
    let mut vals = Proto(vals);
    Proto(keys).each(|k| {
        let v = vals.varint()?;
        b.tags.push((string_index(k, ns)?, string_index(v, ns)?));
        Ok(())
    })?;
    Ok(start..b.tags.len() as u32)
}

type ToCoord<'a> = &'a dyn Fn(i64, i64) -> Result<Coord>;

fn parse_node(b: &mut Block, m: &[u8], coord: ToCoord) -> Result<()> {
    let (mut id, mut lat, mut lon) = (0, 0, 0);
    let (mut keys, mut vals): (&[u8], &[u8]) = (&[], &[]);
    let mut p = Proto(m);
    while let Some((n, f)) = p.next()? {
        match (n, f) {
            (1, Field::Int(v)) => id = zz(v),
            (2, Field::Bytes(v)) => keys = v,
            (3, Field::Bytes(v)) => vals = v,
            (8, Field::Int(v)) => lat = zz(v),
            (9, Field::Int(v)) => lon = zz(v),
            _ => {}
        }
    }
    let tags = push_tags(b, keys, vals)?;
    b.nodes.push(Node {
        id,
        coord: coord(lat, lon)?,
        tags,
    });
    Ok(())
}

fn parse_dense(b: &mut Block, m: &[u8], coord: ToCoord) -> Result<()> {
    let [mut ids, mut lats, mut lons, mut kv]: [&[u8]; 4] = [&[]; 4];
    let mut p = Proto(m);
    while let Some((n, f)) = p.next()? {
        match (n, f) {
            (1, Field::Bytes(v)) => ids = v,
            (8, Field::Bytes(v)) => lats = v,
            (9, Field::Bytes(v)) => lons = v,
            (10, Field::Bytes(v)) => kv = v,
            _ => {}
        }
    }
    let ns = b.strings.len();
    let (mut lats, mut lons, mut kv) = (Proto(lats), Proto(lons), Proto(kv));
    let (mut id, mut lat, mut lon) = (0i64, 0i64, 0i64);
    Proto(ids).each(|d| {
        id = id.wrapping_add(zz(d));
        lat = lat.wrapping_add(zz(lats.varint()?));
        lon = lon.wrapping_add(zz(lons.varint()?));
        let start = b.tags.len() as u32;
        // An empty array means that no node in the group has tags.
        while !kv.0.is_empty() {
            let k = kv.varint()?;
            if k == 0 {
                break;
            }
            let v = kv.varint()?;
            b.tags.push((string_index(k, ns)?, string_index(v, ns)?));
        }
        let tags = start..b.tags.len() as u32;
        b.nodes.push(Node {
            id,
            coord: coord(lat, lon)?,
            tags,
        });
        Ok(())
    })
}

fn parse_way(b: &mut Block, m: &[u8]) -> Result<()> {
    let mut id = 0;
    let [mut keys, mut vals, mut refs]: [&[u8]; 3] = [&[]; 3];
    let mut p = Proto(m);
    while let Some((n, f)) = p.next()? {
        match (n, f) {
            (1, Field::Int(v)) => id = v as i64,
            (2, Field::Bytes(v)) => keys = v,
            (3, Field::Bytes(v)) => vals = v,
            (8, Field::Bytes(v)) => refs = v,
            _ => {}
        }
    }
    let tags = push_tags(b, keys, vals)?;
    let start = b.refs.len() as u32;
    let mut r = 0i64;
    Proto(refs).each(|d| {
        r = r.wrapping_add(zz(d));
        b.refs.push(r);
        Ok(())
    })?;
    b.ways.push(Way {
        id,
        tags,
        refs: start..b.refs.len() as u32,
    });
    Ok(())
}

fn parse_relation(b: &mut Block, m: &[u8]) -> Result<()> {
    let mut id = 0;
    let [mut keys, mut vals, mut roles, mut ids, mut kinds]: [&[u8]; 5] = [&[]; 5];
    let mut p = Proto(m);
    while let Some((n, f)) = p.next()? {
        match (n, f) {
            (1, Field::Int(v)) => id = v as i64,
            (2, Field::Bytes(v)) => keys = v,
            (3, Field::Bytes(v)) => vals = v,
            (8, Field::Bytes(v)) => roles = v,
            (9, Field::Bytes(v)) => ids = v,
            (10, Field::Bytes(v)) => kinds = v,
            _ => {}
        }
    }
    let tags = push_tags(b, keys, vals)?;
    let start = b.members.len() as u32;
    let ns = b.strings.len();
    let (mut roles, mut kinds, mut mid) = (Proto(roles), Proto(kinds), 0i64);
    Proto(ids).each(|d| {
        mid = mid.wrapping_add(zz(d));
        let kind = match kinds.varint()? {
            0 => MemberKind::Node,
            1 => MemberKind::Way,
            2 => MemberKind::Relation,
            _ => return Err(PbfError::Broken("member kind")),
        };
        b.members.push(Member {
            kind,
            id: mid,
            role: string_index(roles.varint()?, ns)?,
        });
        Ok(())
    })?;
    b.relations.push(Relation {
        id,
        tags,
        members: start..b.members.len() as u32,
    });
    Ok(())
}

// -------------------------------------------------------------------- file --

/// Facts from the file header.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Header {
    pub writing_program: Option<String>,
    /// Seconds since 1970 of the data state; starting point for updates.
    pub replication_timestamp: Option<i64>,
    pub replication_sequence: Option<i64>,
    pub replication_url: Option<String>,
}

pub struct PbfFile {
    map: memmap2::Mmap,
    blobs: Vec<Range<usize>>,
    pub header: Header,
}

impl PbfFile {
    /// Checks the header and indexes the blobs (fast: skips their contents).
    pub fn open(path: &Path) -> Result<Self> {
        let file = std::fs::File::open(path)?;
        // SAFETY: downloaded sources are immutable: the downloader renames a
        // complete, verified file into place and nothing writes to it later.
        let map = unsafe { memmap2::Mmap::map(&file)? };
        let (mut pos, mut blobs, mut header) = (0usize, Vec::new(), None);
        while pos < map.len() {
            let mut p = Proto(&map[pos..]);
            let mut len = [0; 4];
            len.copy_from_slice(p.take(4)?);
            let len = u32::from_be_bytes(len) as usize;
            if len > MAX_HEADER {
                return Err(PbfError::Broken("blob header size"));
            }
            let mut h = Proto(p.take(len)?);
            let (mut kind, mut size): (&[u8], _) = (&[], 0usize);
            while let Some((n, f)) = h.next()? {
                match (n, f) {
                    (1, Field::Bytes(v)) => kind = v,
                    (3, Field::Int(v)) => size = v as usize,
                    _ => {}
                }
            }
            if size > MAX_BLOB {
                return Err(PbfError::Broken("blob size"));
            }
            p.take(size)?;
            let start = pos + 4 + len;
            pos = start + size;
            match kind {
                b"OSMHeader" => header = Some(parse_header(&inflate(&map[start..pos])?)?),
                b"OSMData" => blobs.push(start..pos),
                _ => {} // The format asks readers to skip unknown kinds.
            }
        }
        let header = header.ok_or(PbfError::Broken("no header block"))?;
        Ok(Self { map, blobs, header })
    }

    pub fn block_count(&self) -> usize {
        self.blobs.len()
    }

    pub fn block(&self, i: usize, want: Want) -> Result<Block> {
        parse_block(&inflate(&self.map[self.blobs[i].clone()])?, want)
    }

    /// Runs `map` on every block in parallel and combines the results in no
    /// particular order.
    pub fn map_reduce<T: Send>(
        &self,
        want: Want,
        identity: impl Fn() -> T + Sync + Send,
        map: impl Fn(T, &Block) -> T + Sync + Send,
        reduce: impl Fn(T, T) -> T + Sync + Send,
    ) -> Result<T> {
        (0..self.blobs.len())
            .into_par_iter()
            .try_fold(&identity, |acc, i| Ok(map(acc, &self.block(i, want)?)))
            .try_reduce(&identity, |a, b| Ok(reduce(a, b)))
    }

    /// Decodes in parallel but hands blocks to `f` one by one in file order
    /// (ids ascend in planet and Geofabrik files). Memory stays bounded.
    pub fn for_each_ordered(
        &self,
        want: Want,
        mut f: impl FnMut(Block) -> Result<()>,
    ) -> Result<()> {
        let batch = rayon::current_num_threads() * 4;
        for start in (0..self.blobs.len()).step_by(batch) {
            let end = (start + batch).min(self.blobs.len());
            let blocks: Vec<Result<Block>> = (start..end)
                .into_par_iter()
                .map(|i| self.block(i, want))
                .collect();
            for b in blocks {
                f(b?)?;
            }
        }
        Ok(())
    }
}

/// Reads one blob, see [`frame`].
pub fn parse_blob(blob: &[u8], want: Want) -> Result<Block> {
    parse_block(&inflate(blob)?, want)
}

/// Reads the blob with the header of a file.
pub fn parse_header_blob(blob: &[u8]) -> Result<Header> {
    parse_header(&inflate(blob)?)
}

fn inflate(blob: &[u8]) -> Result<Vec<u8>> {
    let mut size = 0usize;
    let (mut zlib, mut zstd, mut raw) = (None, None, None);
    let mut p = Proto(blob);
    while let Some((n, f)) = p.next()? {
        match (n, f) {
            (1, Field::Bytes(v)) => raw = Some(v),
            (2, Field::Int(v)) => size = v as usize,
            (3, Field::Bytes(v)) => zlib = Some(v),
            (7, Field::Bytes(v)) => zstd = Some(v),
            (4..=7, _) => {
                return Err(PbfError::Unsupported(
                    "blob compression other than zlib and zstd".into(),
                ));
            }
            _ => {}
        }
    }
    if let Some(raw) = raw {
        return Ok(raw.to_vec());
    }
    if let Some(zstd) = zstd {
        if size > MAX_BLOB {
            return Err(PbfError::Broken("blob raw size"));
        }
        let out = zstd::bulk::decompress(zstd, size)?;
        if out.len() != size {
            return Err(PbfError::Broken("blob raw size"));
        }
        return Ok(out);
    }
    let zlib = zlib.ok_or(PbfError::Broken("blob without data"))?;
    if size > MAX_BLOB {
        return Err(PbfError::Broken("blob raw size"));
    }
    let mut out = Vec::with_capacity(size);
    flate2::read::ZlibDecoder::new(zlib)
        .take(size as u64 + 1)
        .read_to_end(&mut out)?;
    if out.len() != size {
        return Err(PbfError::Broken("blob raw size"));
    }
    Ok(out)
}

fn parse_header(raw: &[u8]) -> Result<Header> {
    let text = |v: &[u8]| Some(String::from_utf8_lossy(v).into_owned());
    let mut h = Header::default();
    let mut p = Proto(raw);
    while let Some((n, f)) = p.next()? {
        match (n, f) {
            (4, Field::Bytes(v)) if !matches!(v, b"OsmSchema-V0.6" | b"DenseNodes") => {
                return Err(PbfError::Unsupported(text(v).unwrap_or_default()));
            }
            (16, Field::Bytes(v)) => h.writing_program = text(v),
            (32, Field::Int(v)) => h.replication_timestamp = Some(v as i64),
            (33, Field::Int(v)) => h.replication_sequence = Some(v as i64),
            (34, Field::Bytes(v)) => h.replication_url = text(v),
            _ => {}
        }
    }
    Ok(h)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(out: &mut Vec<u8>, mut v: u64) {
        while v >= 0x80 {
            out.push(v as u8 | 0x80);
            v >>= 7;
        }
        out.push(v as u8);
    }
    fn int(out: &mut Vec<u8>, n: u64, v: u64) {
        put(out, n << 3);
        put(out, v);
    }
    fn bytes(out: &mut Vec<u8>, n: u64, v: &[u8]) {
        put(out, n << 3 | 2);
        put(out, v.len() as u64);
        out.extend_from_slice(v);
    }
    fn packed(vals: &[i64], zig: bool) -> Vec<u8> {
        let mut out = Vec::new();
        for &v in vals {
            put(
                &mut out,
                if zig {
                    ((v << 1) ^ (v >> 63)) as u64
                } else {
                    v as u64
                },
            );
        }
        out
    }
    fn blob(kind: &str, raw: &[u8]) -> Vec<u8> {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        std::io::Write::write_all(&mut z, raw).unwrap();
        let mut body = Vec::new();
        int(&mut body, 2, raw.len() as u64);
        bytes(&mut body, 3, &z.finish().unwrap());
        let mut head = Vec::new();
        bytes(&mut head, 1, kind.as_bytes());
        int(&mut head, 3, body.len() as u64);
        [&(head.len() as u32).to_be_bytes()[..], &head, &body].concat()
    }

    /// A small file: two dense nodes, a way and a relation.
    fn sample() -> Vec<u8> {
        let mut header = Vec::new();
        bytes(&mut header, 4, b"OsmSchema-V0.6");
        bytes(&mut header, 4, b"DenseNodes");
        int(&mut header, 33, 4242);

        let mut table = Vec::new();
        for s in ["", "name", "Алматы", "highway", "primary", "outer"] {
            bytes(&mut table, 1, s.as_bytes());
        }
        let mut dense = Vec::new();
        bytes(&mut dense, 1, &packed(&[10, 1], true));
        bytes(&mut dense, 8, &packed(&[432_567_891, 9], true));
        bytes(&mut dense, 9, &packed(&[769_286_123, -3], true));
        bytes(&mut dense, 10, &packed(&[1, 2, 0, 0], false));
        let mut way = Vec::new();
        int(&mut way, 1, 77);
        bytes(&mut way, 2, &packed(&[3], false));
        bytes(&mut way, 3, &packed(&[4], false));
        bytes(&mut way, 8, &packed(&[10, 1], true));
        let mut rel = Vec::new();
        int(&mut rel, 1, 88);
        bytes(&mut rel, 8, &packed(&[5], false));
        bytes(&mut rel, 9, &packed(&[77], true));
        bytes(&mut rel, 10, &packed(&[1], false));
        let mut block = Vec::new();
        bytes(&mut block, 1, &table);
        for (n, m) in [(2, &dense), (3, &way), (4, &rel)] {
            let mut g = Vec::new();
            bytes(&mut g, n, m);
            bytes(&mut block, 2, &g);
        }
        [blob("OSMHeader", &header), blob("OSMData", &block)].concat()
    }

    fn open(data: &[u8]) -> Result<PbfFile> {
        let f = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(f.path(), data).unwrap();
        PbfFile::open(f.path())
    }

    #[test]
    fn reads_every_element_kind() {
        let f = open(&sample()).unwrap();
        assert_eq!(f.header.replication_sequence, Some(4242));
        let b = f.block(0, Want::ALL).unwrap();
        assert_eq!(b.nodes[0].coord, Coord::new(769_286_123, 432_567_891));
        assert_eq!(b.nodes[1].coord, Coord::new(769_286_120, 432_567_900));
        assert_eq!(b.node_tags(&b.nodes[0]).get("name"), Some("Алматы"));
        assert!(b.node_tags(&b.nodes[1]).is_empty());
        assert_eq!(b.way_refs(&b.ways[0]), [10, 11]);
        assert_eq!(b.way_tags(&b.ways[0]).get("highway"), Some("primary"));
        let m = b.members(&b.relations[0])[0];
        assert_eq!((m.kind, m.id, b.role(&m)), (MemberKind::Way, 77, "outer"));
        assert!(f.block(0, Want::WAYS).unwrap().nodes.is_empty());
    }

    #[test]
    fn damage_is_an_error_not_a_panic() {
        let data = sample();
        for cut in 1..data.len() {
            if let Ok(f) = open(&data[..cut]) {
                assert_eq!(f.block_count(), 0);
            }
        }
        for i in 0..data.len() {
            let mut bad = data.clone();
            bad[i] ^= 0x11;
            if let Ok(f) = open(&bad) {
                (0..f.block_count()).for_each(|i| drop(f.block(i, Want::ALL)));
            }
        }
    }
}
