//! Differences between two files, for packages of format 3.
//!
//! Most of a map file is zstd frames, and one object added to a frame changes
//! all of its bytes. So the new bytes are compared with the base *unpacked*:
//! what the package has is the difference between the contents, and the
//! installer compresses the result again. That gives the same bytes only from
//! the same compressor, so every frame is tried when the package is made, and
//! every result is checked against its hash when it is installed. A frame that
//! does not come out the same is stored by its bytes.

use crate::chunk::GEAR;
use crate::format::damaged;
use crate::{At, Error, Result};
use geocore::varint::{self, Cursor};
use rayon::prelude::*;
use std::fs::File;
use std::os::unix::fs::FileExt;
use std::path::PathBuf;
use zstd::zstd_safe::{CParameter, DCtx};

/// Of one frame, packed or unpacked. Larger ones are plain bytes.
pub const MAX_FRAME: usize = 8 << 20;
/// Smaller ones are not worth a record of their own.
pub const MIN_FRAME: usize = 4 << 10;
/// Neighbouring new parts are gathered up to this much content.
pub const GATHER: usize = 256 << 10;
/// Of one patch: what it makes, and its size in the package.
pub const MAX_OUT: usize = MAX_FRAME + (1 << 20);
/// The most content of the base that one patch refers to.
const MAX_BASE: usize = 16 << 20;
/// Content of the base is offered in pieces of about this size.
const EXTENT: usize = 64 << 10;
/// Of the difference itself. Against 9 the packages are 14 % smaller and take
/// twice as long to make; 15 and 19 win little more.
const LEVEL: i32 = 12;
/// What the writers of the map use, see `geoformat`.
const FRAME_LEVELS: [i32; 2] = [geoformat::codec::LEVEL, 19];

const MAGIC: [u8; 4] = [0x28, 0xB5, 0x2F, 0xFD];

/// A frame that starts at `data`, with the end of the file or [`MAX_FRAME`]
/// bytes visible: its size and the size of its content.
fn frame(data: &[u8]) -> Option<(usize, usize)> {
    use zstd::zstd_safe::{find_frame_compressed_size, get_frame_content_size};
    if !data.starts_with(&MAGIC) {
        return None;
    }
    let data = &data[..data.len().min(MAX_FRAME)];
    let raw = usize::try_from(get_frame_content_size(data).ok()??).ok()?;
    let len = find_frame_compressed_size(data).ok()?;
    (len >= MIN_FRAME && (1..=MAX_FRAME).contains(&raw)).then_some((len, raw))
}

/// The first frame that starts within `data[..limit]`: its place and sizes.
pub fn find_frame(data: &[u8], limit: usize) -> Option<(usize, usize, usize)> {
    let mut from = 0;
    while let Some(i) = data[from..limit.min(data.len())]
        .iter()
        .position(|&b| b == MAGIC[0])
    {
        let at = from + i;
        if let Some((len, raw)) = frame(&data[at..]) {
            return Some((at, len, raw));
        }
        from = at + 1;
    }
    None
}

/// Plain bytes, then a frame unless `raw` is 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    pub plain: u32,
    pub frame: u32,
    /// Size of the content of the frame.
    pub raw: u32,
}

/// A piece of a file of the base: plain bytes, or one frame if `raw` is not 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Extent {
    file: u32,
    offset: u64,
    bytes: u32,
    raw: u32,
}

impl Extent {
    fn content(&self) -> usize {
        if self.raw > 0 { self.raw } else { self.bytes }
            .try_into()
            .expect("32 bits")
    }
}

fn unpack(frame: &[u8], raw: usize) -> Option<Vec<u8>> {
    // The capacity is the limit: a frame cannot grow over it.
    let mut out = Vec::with_capacity(raw);
    let n = DCtx::default().decompress(&mut out, frame).ok()?;
    (n == raw).then_some(out)
}

/// Marks of the content of the base: numbers that depend on 64 bytes in a row
/// and are kept rarely, so that similar places share many of them.
#[derive(Default)]
pub struct Similar {
    /// How rare the marks are: one in 2^bits places.
    bits: u32,
    /// 40 bits of a mark, 24 bits of the number of an extent.
    marks: Vec<u64>,
    extents: Vec<Extent>,
    /// Plain bytes that are not an extent yet.
    open: Option<(Extent, Vec<u8>)>,
}

/// 16 MB of memory; with more content the marks become rarer.
const MAX_MARKS: usize = 1 << 21;
const FIRST_BITS: u32 = 8;

fn marks(content: &[u8], bits: u32, mut f: impl FnMut(u64)) {
    let mut h = 0u64;
    for (i, &b) in content.iter().enumerate() {
        h = (h << 1).wrapping_add(GEAR[b as usize]);
        let k = h.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        if k >> (64 - bits) == 0 && i >= 63 {
            // The upper 8 bits are always zero.
            f(k >> 16 << 24);
        }
    }
}

impl Similar {
    fn push(&mut self, e: Extent, content: &[u8]) {
        let n = self.extents.len() as u64;
        if n >> 24 != 0 {
            return; // a terabyte
        }
        self.bits = self.bits.max(FIRST_BITS);
        self.extents.push(e);
        let list = &mut self.marks;
        marks(content, self.bits, |m| list.push(m | n));
        while self.marks.len() > MAX_MARKS {
            self.bits += 1;
            let shift = 64 - (self.bits - FIRST_BITS);
            self.marks.retain(|m| m >> shift == 0);
        }
    }

    /// Offers a part of a file of the base.
    pub fn add(&mut self, file: u32, offset: u64, p: Part, bytes: &[u8]) {
        let (plain, frame) = bytes.split_at(p.plain as usize);
        if p.raw > 0 {
            self.close();
            let e = Extent {
                file,
                offset: offset + u64::from(p.plain),
                bytes: p.frame,
                raw: p.raw,
            };
            if let Some(content) = unpack(frame, p.raw as usize) {
                self.push(e, &content);
            }
            return;
        }
        if self
            .open
            .as_ref()
            .is_some_and(|(e, _)| (e.file, e.offset + u64::from(e.bytes)) != (file, offset))
        {
            self.close();
        }
        let (e, content) = self.open.get_or_insert_with(|| {
            let e = Extent {
                file,
                offset,
                bytes: 0,
                raw: 0,
            };
            (e, Vec::new())
        });
        e.bytes += p.plain;
        content.extend_from_slice(plain);
        if content.len() >= EXTENT {
            self.close();
        }
    }

    fn close(&mut self) {
        if let Some((e, content)) = self.open.take() {
            self.push(e, &content);
        }
    }

    /// After the last [`Similar::add`].
    pub fn seal(&mut self) {
        self.close();
        self.marks.sort_unstable();
        self.marks.dedup();
    }

    /// Pieces of the base that have the most in common with this content.
    fn find(&self, content: &[u8]) -> Vec<Extent> {
        if self.marks.is_empty() {
            return Vec::new();
        }
        let mut votes = std::collections::HashMap::<u32, f32>::new();
        marks(content, self.bits, |m| {
            let from = self.marks.partition_point(|&x| x < m);
            let run = self.marks[from..]
                .iter()
                .take(9)
                .take_while(|&&x| x >> 24 == m >> 24);
            let n = run.clone().count();
            // What is everywhere says nothing.
            if n < 9 {
                for x in run {
                    *votes.entry((x & 0xFF_FFFF) as u32).or_default() += 1.0 / n as f32;
                }
            }
        });
        let mut list: Vec<(u32, f32)> = votes.into_iter().filter(|v| v.1 >= 1.5).collect();
        list.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        let enough = 2 * content.len() + 2 * EXTENT;
        let (mut stored, mut total) = (0, 0);
        let mut out = Vec::new();
        for (i, _) in list {
            let e = self.extents[i as usize];
            if total >= enough {
                break;
            }
            let bytes = e.bytes as usize;
            if (total + e.content()).max(stored + bytes) <= MAX_BASE {
                stored += bytes;
                total += e.content();
                out.push(e);
            }
        }
        // Neighbours in the file stay neighbours.
        out.sort_unstable();
        out
    }
}

/// Files of the base in the order of its description.
pub type Files<'a> = &'a [(PathBuf, File)];

/// Content of these pieces of the base, and the hash of their bytes. `want`
/// is that hash if it is known: then nothing else reaches the decompressor.
fn read_base(
    extents: &[Extent],
    files: Files,
    want: Option<&[u8; 32]>,
) -> Result<([u8; 32], Vec<u8>)> {
    let mut stored = vec![0; extents.iter().map(|e| e.bytes as usize).sum()];
    let (mut at, mut h) = (0, blake3::Hasher::new());
    for e in extents {
        let (path, f) = &files[e.file as usize];
        let to = &mut stored[at..at + e.bytes as usize];
        f.read_exact_at(to, e.offset).at(path)?;
        h.update(to);
        at += e.bytes as usize;
    }
    let hash = *h.finalize().as_bytes();
    let wrong = || match extents.first() {
        Some(e) => Error::WrongBase(format!("{} is damaged", files[e.file as usize].0.display())),
        None => damaged("description of a difference"),
    };
    if want.is_some_and(|w| *w != hash) {
        return Err(wrong());
    }
    let mut out = Vec::with_capacity(extents.iter().map(Extent::content).sum());
    let mut rest = &stored[..];
    for e in extents {
        let (own, others) = rest.split_at(e.bytes as usize);
        if e.raw > 0 {
            out.extend(unpack(own, e.raw as usize).ok_or_else(wrong)?);
        } else {
            out.extend_from_slice(own);
        }
        rest = others;
    }
    Ok((hash, out))
}

/// Memory for differences made or applied at once, roughly.
const BUDGET: usize = 64 << 20;

/// How many of the next pieces of work, by the memory they need, to do at
/// once. One that needs more than its share of [`BUDGET`] is alone.
pub fn together(weights: impl Iterator<Item = usize>) -> usize {
    let mut sum = 0;
    let fits = |w: &usize| {
        sum += w;
        sum <= BUDGET && *w <= BUDGET / 4
    };
    weights.take_while(fits).count().max(1)
}

/// Does the work on several threads; one piece on this one, so that only one
/// thread ever takes much memory.
pub fn each<T: Send, R: Send>(batch: Vec<T>, f: impl Fn(T) -> R + Sync + Send) -> Vec<R> {
    if batch.len() == 1 {
        return batch.into_iter().map(f).collect();
    }
    batch.into_par_iter().map(f).collect()
}

/// Memory for compressing this much, roughly: tables follow the window.
fn tables(bytes: usize) -> usize {
    12 * bytes.next_power_of_two().min(4 << 20)
}

/// Memory for [`make`], roughly.
pub fn weight(parts: &[Part]) -> usize {
    if parts.is_empty() {
        return 0; // a plain block
    }
    let content: usize = parts.iter().map(|p| (p.plain + p.raw) as usize).sum();
    let base = (2 * content + 2 * EXTENT).min(MAX_BASE);
    3 * content + 2 * base + tables(content + base)
}

/// The difference that turns pieces of the base into `out`:
///
/// ```text
/// BLAKE3 of `out` | BLAKE3 of the pieces as they are stored
/// number of pieces; for each: file, offset, bytes, size of the content or 0
/// number of parts; for each: plain bytes, size of the content or 0, level
/// zstd frame, with the content of the pieces before it as a prefix
/// ```
///
/// All numbers are varints.
pub fn make(out: &[u8], parts: &[Part], base: &Similar, files: Files) -> Result<Vec<u8>> {
    // Unpack what can be packed again.
    let mut content = Vec::with_capacity(parts.iter().map(|p| (p.plain + p.raw) as usize).sum());
    let mut list: Vec<(usize, usize, i32)> = Vec::with_capacity(parts.len());
    let mut rest = out;
    for p in parts {
        let (plain, others) = rest.split_at(p.plain as usize);
        let (frame, others) = others.split_at(p.frame as usize);
        rest = others;
        content.extend_from_slice(plain);
        let again = (p.raw > 0)
            .then(|| unpack(frame, p.raw as usize))
            .flatten()
            .and_then(|raw| {
                let same = |l: &i32| zstd::bulk::compress(&raw, *l).is_ok_and(|z| z == frame);
                let level = FRAME_LEVELS.into_iter().find(same)?;
                Some((raw, level))
            });
        match again {
            Some((raw, level)) => {
                content.extend_from_slice(&raw);
                list.push((plain.len(), raw.len(), level));
            }
            None => {
                content.extend_from_slice(frame);
                list.push((plain.len() + frame.len(), 0, 0));
            }
        }
    }
    debug_assert!(rest.is_empty());
    let pieces = base.find(&content);
    if pieces.is_empty() {
        // Nothing to win, so nothing to depend on.
        content = out.to_vec();
        list = vec![(out.len(), 0, 0)];
    }
    let (hash, prefix) = read_base(&pieces, files, None)?;

    let io = |code| std::io::Error::other(zstd::zstd_safe::get_error_name(code));
    let mut c = zstd::bulk::Compressor::new(LEVEL).at("zstd".as_ref())?;
    // Everything stays in sight.
    let window = (prefix.len() + content.len()).next_power_of_two();
    c.set_parameter(CParameter::WindowLog(window.trailing_zeros().max(10)))
        .at("zstd".as_ref())?;
    c.context_mut()
        .ref_prefix(&prefix)
        .map_err(io)
        .at("zstd".as_ref())?;
    let z = c.compress(&content).at("zstd".as_ref())?;

    let mut o = Vec::with_capacity(z.len() + 128);
    o.extend_from_slice(blake3::hash(out).as_bytes());
    o.extend_from_slice(&hash);
    varint::put(&mut o, pieces.len() as u64);
    for e in &pieces {
        varint::put(&mut o, e.file.into());
        varint::put(&mut o, e.offset);
        varint::put(&mut o, e.bytes.into());
        varint::put(&mut o, e.raw.into());
    }
    varint::put(&mut o, list.len() as u64);
    for (plain, raw, level) in list {
        varint::put(&mut o, plain as u64);
        varint::put(&mut o, raw as u64);
        if raw > 0 {
            varint::put(&mut o, level as u64);
        }
    }
    o.extend_from_slice(&z);
    Ok(o)
}

/// A patch from a package, its limits checked.
pub struct Patch<'a> {
    hash: [u8; 32],
    base: [u8; 32],
    pieces: Vec<Extent>,
    parts: Vec<(usize, usize, i32)>,
    content: usize,
    frame: &'a [u8],
}

impl<'a> Patch<'a> {
    /// `sizes` are the sizes of the files of the base.
    pub fn parse(b: &'a [u8], sizes: &[u64]) -> Result<Self> {
        Self::read(b, sizes)
            .ok()
            .flatten()
            .ok_or_else(|| damaged("description of a difference"))
    }

    /// `None` if a limit is broken.
    fn read(b: &'a [u8], sizes: &[u64]) -> Result<Option<Self>, varint::Corrupt> {
        let mut c = Cursor::new(b);
        let hash = |c: &mut Cursor| -> Result<[u8; 32], varint::Corrupt> {
            let mut h = [0; 32];
            h.copy_from_slice(c.take(32)?);
            Ok(h)
        };
        let (own, base) = (hash(&mut c)?, hash(&mut c)?);
        let size = |c: &mut Cursor, max: usize| -> Result<Option<usize>, varint::Corrupt> {
            Ok(usize::try_from(c.varint()?).ok().filter(|&n| n <= max))
        };
        let mut pieces = Vec::new();
        let (mut stored, mut total) = (0, 0);
        for _ in 0..c.count()? {
            let (file, offset) = (c.varint()?, c.varint()?);
            let (Some(bytes), Some(raw)) = (size(&mut c, MAX_BASE)?, size(&mut c, MAX_FRAME)?)
            else {
                return Ok(None);
            };
            let end = offset.checked_add(bytes as u64);
            let known = usize::try_from(file).ok().and_then(|f| sizes.get(f));
            if bytes == 0 || end.zip(known).is_none_or(|(e, s)| e > *s) {
                return Ok(None);
            }
            let e = Extent {
                file: file as u32,
                offset,
                bytes: bytes as u32,
                raw: raw as u32,
            };
            stored += bytes;
            total += e.content();
            if stored.max(total) > MAX_BASE {
                return Ok(None);
            }
            pieces.push(e);
        }
        let mut parts = Vec::new();
        let mut content = 0;
        for _ in 0..c.count()? {
            let (Some(plain), Some(raw)) = (size(&mut c, MAX_OUT)?, size(&mut c, MAX_FRAME)?)
            else {
                return Ok(None);
            };
            let level = if raw > 0 { c.varint()? } else { 0 };
            content += plain + raw;
            if level > 22 || content > MAX_OUT {
                return Ok(None);
            }
            parts.push((plain, raw, level as i32));
        }
        let frame = c.take(c.remaining())?;
        Ok(Some(Self {
            hash: own,
            base,
            pieces,
            parts,
            content,
            frame,
        }))
    }

    /// Memory for [`Patch::apply`], roughly.
    pub fn weight(&self) -> usize {
        let base: usize = self.pieces.iter().map(Extent::content).sum();
        let largest = self.parts.iter().map(|p| p.1).max().unwrap_or(0);
        2 * base + 3 * self.content + tables(largest)
    }

    /// The bytes of the new file; there must be `len` of them.
    pub fn apply(&self, len: usize, files: Files) -> Result<Vec<u8>> {
        let (_, prefix) = read_base(&self.pieces, files, Some(&self.base))?;
        let mut d = DCtx::default();
        let mut content = Vec::with_capacity(self.content);
        let n = d
            .ref_prefix(&prefix)
            .and_then(|_| d.decompress(&mut content, self.frame));
        if n != Ok(self.content) {
            return Err(damaged("compression of a difference"));
        }
        let mut out = Vec::with_capacity(len);
        let mut rest = &content[..];
        for &(plain, raw, level) in &self.parts {
            let (a, others) = rest.split_at(plain);
            let (b, others) = others.split_at(raw);
            rest = others;
            out.extend_from_slice(a);
            if raw > 0 {
                out.extend(zstd::bulk::compress(b, level).at("zstd".as_ref())?);
            }
        }
        if out.len() != len || *blake3::hash(&out).as_bytes() != self.hash {
            return Err(Error::Rebuild);
        }
        Ok(out)
    }
}
