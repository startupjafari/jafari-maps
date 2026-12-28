//! Writes PBF: the way to cut a part out of a larger file.
//!
//! Blobs are compressed with Zstandard, which the format allows since 2020 and
//! which is read several times faster than zlib. Authors, versions and times
//! of objects are not written: nothing here needs them. The blob header says
//! in `indexdata` which ids are inside, so parts can be joined without
//! unpacking them.

use super::{Broken, Field, MemberKind, Proto, Result};
use geocore::Coord;
use std::collections::HashMap;
use std::ops::Range;

/// Objects in a block; the format asks for no more than about this many.
pub(crate) const MAX_OBJECTS: usize = 8000;
/// Tags, references and members in a block, so that it stays far below the
/// limit of 32 MiB.
pub(crate) const MAX_WEIGHT: usize = 400_000;
/// Bytes of texts in a block, for the same reason.
const MAX_TEXTS: usize = 8 << 20;
const LEVEL: i32 = 5;

fn put(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn zig(out: &mut Vec<u8>, v: i64) {
    put(out, ((v << 1) ^ (v >> 63)) as u64);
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

fn framed(kind: &str, index: Option<(i64, i64)>, raw: &[u8]) -> Result<Vec<u8>> {
    let mut zip = zstd::bulk::Compressor::new(LEVEL)?;
    // A file may lie for months before it is read again.
    zip.set_parameter(zstd::zstd_safe::CParameter::ChecksumFlag(true))?;
    let packed = zip.compress(raw)?;
    let mut body = Vec::with_capacity(packed.len() + 16);
    int(&mut body, 2, raw.len() as u64);
    bytes(&mut body, 7, &packed);
    let mut head = Vec::new();
    bytes(&mut head, 1, kind.as_bytes());
    if let Some((first, last)) = index {
        let mut ids = Vec::new();
        zig(&mut ids, first);
        zig(&mut ids, last);
        bytes(&mut head, 2, &ids);
    }
    int(&mut head, 3, body.len() as u64);
    let mut out = Vec::with_capacity(4 + head.len() + body.len());
    out.extend_from_slice(&(head.len() as u32).to_be_bytes());
    out.extend_from_slice(&head);
    out.extend_from_slice(&body);
    Ok(out)
}

/// The first blob of a file. Time, number and address of the source tell from
/// where updates go on.
pub fn header(from: &super::Header) -> Result<Vec<u8>> {
    let mut h = Vec::new();
    bytes(&mut h, 4, b"OsmSchema-V0.6");
    bytes(&mut h, 4, b"DenseNodes");
    bytes(&mut h, 5, b"Sort.Type_then_ID");
    bytes(&mut h, 16, b"jafari-maps");
    if let Some(v) = from.replication_timestamp {
        int(&mut h, 32, v as u64);
    }
    if let Some(v) = from.replication_sequence {
        int(&mut h, 33, v as u64);
    }
    if let Some(v) = &from.replication_url {
        bytes(&mut h, 34, v.as_bytes());
    }
    framed("OSMHeader", None, &h)
}

/// Collects objects of one kind, in the order of their ids.
#[derive(Default)]
pub struct BlockWriter {
    strings: HashMap<Box<str>, u32>,
    table: Vec<u8>,
    ids: Vec<u8>,
    lats: Vec<u8>,
    lons: Vec<u8>,
    tags: Vec<u8>,
    tagged: bool,
    /// Ways and relations, each a field of the group.
    objects: Vec<u8>,
    last: (i64, Coord),
    range: Option<(i64, i64)>,
    count: usize,
    weight: usize,
}

impl BlockWriter {
    pub fn is_full(&self) -> bool {
        self.count >= MAX_OBJECTS || self.weight >= MAX_WEIGHT || self.table.len() >= MAX_TEXTS
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    fn string(&mut self, s: &str) -> u64 {
        if let Some(&n) = self.strings.get(s) {
            return u64::from(n);
        }
        // Index 0 is empty: it ends the tags of a node.
        let n = self.strings.len() as u32 + 1;
        bytes(&mut self.table, 1, s.as_bytes());
        self.strings.insert(s.into(), n);
        u64::from(n)
    }

    fn note(&mut self, id: i64, weight: usize) {
        let first = self.range.map_or(id, |r| r.0);
        self.range = Some((first, id));
        self.count += 1;
        self.weight += weight;
    }

    pub fn node<'a>(&mut self, id: i64, c: Coord, tags: impl Iterator<Item = (&'a str, &'a str)>) {
        let (last, at) = self.last;
        zig(&mut self.ids, id.wrapping_sub(last));
        zig(&mut self.lats, i64::from(c.lat) - i64::from(at.lat));
        zig(&mut self.lons, i64::from(c.lon) - i64::from(at.lon));
        self.last = (id, c);
        let mut n = 0;
        for (k, v) in tags {
            let (k, v) = (self.string(k), self.string(v));
            put(&mut self.tags, k);
            put(&mut self.tags, v);
            n += 1;
        }
        self.tagged |= n > 0;
        put(&mut self.tags, 0);
        self.note(id, n);
    }

    fn head<'a>(
        &mut self,
        id: i64,
        tags: impl Iterator<Item = (&'a str, &'a str)>,
    ) -> (Vec<u8>, usize) {
        let (mut keys, mut vals, mut n) = (Vec::new(), Vec::new(), 0);
        for (k, v) in tags {
            let (k, v) = (self.string(k), self.string(v));
            put(&mut keys, k);
            put(&mut vals, v);
            n += 1;
        }
        let mut out = Vec::new();
        int(&mut out, 1, id as u64);
        if n > 0 {
            bytes(&mut out, 2, &keys);
            bytes(&mut out, 3, &vals);
        }
        (out, n)
    }

    pub fn way<'a>(
        &mut self,
        id: i64,
        refs: &[i64],
        tags: impl Iterator<Item = (&'a str, &'a str)>,
    ) {
        let (mut w, n) = self.head(id, tags);
        let (mut packed, mut last) = (Vec::with_capacity(refs.len() * 2), 0i64);
        for &r in refs {
            zig(&mut packed, r.wrapping_sub(last));
            last = r;
        }
        bytes(&mut w, 8, &packed);
        bytes(&mut self.objects, 3, &w);
        self.note(id, n + refs.len());
    }

    pub fn relation<'a>(
        &mut self,
        id: i64,
        members: impl Iterator<Item = (MemberKind, i64, &'a str)>,
        tags: impl Iterator<Item = (&'a str, &'a str)>,
    ) {
        let (mut r, mut n) = self.head(id, tags);
        let (mut roles, mut ids, mut kinds, mut last) = (Vec::new(), Vec::new(), Vec::new(), 0i64);
        for (kind, id, role) in members {
            let role = if role.is_empty() {
                0
            } else {
                self.string(role)
            };
            put(&mut roles, role);
            zig(&mut ids, id.wrapping_sub(last));
            last = id;
            kinds.push(match kind {
                MemberKind::Node => 0,
                MemberKind::Way => 1,
                MemberKind::Relation => 2,
            });
            n += 1;
        }
        bytes(&mut r, 8, &roles);
        bytes(&mut r, 9, &ids);
        bytes(&mut r, 10, &kinds);
        bytes(&mut self.objects, 4, &r);
        self.note(id, n);
    }

    /// The finished blob with its header.
    pub fn finish(self) -> Result<Vec<u8>> {
        let mut table = Vec::with_capacity(self.table.len() + 2);
        bytes(&mut table, 1, b"");
        table.extend_from_slice(&self.table);
        let mut group = Vec::new();
        if !self.ids.is_empty() {
            let mut dense = Vec::new();
            bytes(&mut dense, 1, &self.ids);
            bytes(&mut dense, 8, &self.lats);
            bytes(&mut dense, 9, &self.lons);
            if self.tagged {
                bytes(&mut dense, 10, &self.tags);
            }
            bytes(&mut group, 2, &dense);
        }
        group.extend_from_slice(&self.objects);
        let mut block = Vec::with_capacity(table.len() + group.len() + 16);
        bytes(&mut block, 1, &table);
        bytes(&mut block, 2, &group);
        framed("OSMData", self.range, &block)
    }
}

/// One blob in a stream of bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub data: bool,
    /// The blob without its header.
    pub blob: Range<usize>,
    /// First and last id, if the file was written here.
    pub ids: Option<(i64, i64)>,
}

/// Reads the header of a blob at the start of `raw`. `None`: more bytes are
/// needed, at least those of the header; the blob itself may still be missing.
pub fn frame(raw: &[u8]) -> Result<Option<Frame>> {
    let Some((len, rest)) = raw.split_first_chunk::<4>() else {
        return Ok(None);
    };
    let len = u32::from_be_bytes(*len) as usize;
    if len > super::MAX_HEADER {
        return Err(Broken("blob header size"));
    }
    let Some(head) = rest.get(..len) else {
        return Ok(None);
    };
    let mut h = Proto(head);
    let (mut data, mut size, mut ids) = (false, None, None);
    while let Some((n, f)) = h.next()? {
        match (n, f) {
            (1, Field::Bytes(v)) => data = v == b"OSMData",
            (2, Field::Bytes(v)) => {
                let mut p = Proto(v);
                if let (Ok(a), Ok(b), true) = (p.varint(), p.varint(), p.0.is_empty()) {
                    ids = Some((super::zz(a), super::zz(b)));
                }
            }
            (3, Field::Int(v)) => size = Some(v as usize),
            _ => {}
        }
    }
    let size = size.filter(|s| *s <= super::MAX_BLOB);
    let size = size.ok_or(Broken("blob size"))?;
    let start = 4 + len;
    Ok(Some(Frame {
        data,
        blob: start..start + size,
        ids,
    }))
}

#[cfg(test)]
mod tests {
    use super::super::{Block, Header, PbfFile, Want, parse_blob};
    use super::*;

    fn read(framed: &[u8]) -> Block {
        let f = frame(framed).unwrap().unwrap();
        assert!(f.data && f.blob.end == framed.len());
        parse_blob(&framed[f.blob], Want::ALL).unwrap()
    }

    #[test]
    fn what_is_written_is_read() {
        let at = |i: i64| Coord::new((i * 7 - 1_800_000_000) as i32, (900_000_000 - i * 3) as i32);
        let mut w = BlockWriter::default();
        let tags = [("name", "Алматы"), ("place", "")];
        w.node(5, at(5), std::iter::empty());
        w.node(9_000_000_000, at(6), tags.into_iter());
        w.node(9_000_000_001, at(7), std::iter::empty());
        let raw = w.finish().unwrap();
        assert_eq!(frame(&raw).unwrap().unwrap().ids, Some((5, 9_000_000_001)));
        let b = read(&raw);
        assert_eq!(b.nodes.len(), 3);
        assert_eq!((b.nodes[1].id, b.nodes[1].coord), (9_000_000_000, at(6)));
        assert_eq!(b.node_tags(&b.nodes[1]).iter().collect::<Vec<_>>(), tags);
        assert!(b.node_tags(&b.nodes[2]).is_empty());

        let mut w = BlockWriter::default();
        w.way(3, &[9, 1, 9], [("a", "b")].into_iter());
        w.way(4, &[], std::iter::empty());
        let b = read(&w.finish().unwrap());
        assert_eq!(b.way_refs(&b.ways[0]), [9, 1, 9]);
        assert_eq!(b.way_tags(&b.ways[0]).get("a"), Some("b"));
        assert!(b.way_refs(&b.ways[1]).is_empty());

        let mut w = BlockWriter::default();
        let members = [
            (MemberKind::Way, 77, "outer"),
            (MemberKind::Node, 5, ""),
            (MemberKind::Relation, 6, "name"),
        ];
        w.relation(8, members.into_iter(), tags.into_iter());
        let b = read(&w.finish().unwrap());
        let r = &b.relations[0];
        let back: Vec<_> = b
            .members(r)
            .iter()
            .map(|m| (m.kind, m.id, b.role(m)))
            .collect();
        assert_eq!(back, members);
        assert_eq!(b.relation_tags(r).get("name"), Some("Алматы"));
    }

    #[test]
    fn a_file_opens_and_damage_is_an_error() {
        let from = Header {
            replication_timestamp: Some(1_797_206_400),
            replication_sequence: Some(4711),
            ..Header::default()
        };
        let mut w = BlockWriter::default();
        (0..3000).for_each(|i| w.node(i * 3, Coord::new(i as i32, 0), std::iter::empty()));
        let mut data = header(&from).unwrap();
        data.extend(w.finish().unwrap());
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), &data).unwrap();
        let f = PbfFile::open(file.path()).unwrap();
        assert_eq!(f.header.replication_timestamp, Some(1_797_206_400));
        assert_eq!(f.header.writing_program.as_deref(), Some("jafari-maps"));
        assert_eq!(f.block(0, Want::NODES).unwrap().nodes.len(), 3000);

        let n = frame(&data).unwrap().unwrap().blob.end;
        for i in (0..data.len()).step_by(3) {
            let mut bad = data.clone();
            bad[i] ^= 0x41;
            if let Ok(Some(f)) = frame(&bad[n..])
                && let Some(b) = bad[n..].get(f.blob)
            {
                let got = parse_blob(b, Want::ALL);
                // The sum of the content finds what the structure does not.
                assert!(i < n + 40 || got.is_err(), "{i}");
            }
        }
        assert_eq!(frame(&data[..3]).unwrap(), None);
        assert!(frame(&[0xff; 9]).is_err());
    }
}
