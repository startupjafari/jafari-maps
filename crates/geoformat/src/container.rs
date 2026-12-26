//! The container: header, sections, and keyed blob sets with a paged index.

use crate::{Error, Result, codec};
use geocore::varint::Cursor;
use std::borrow::Cow;

pub const MAGIC: [u8; 8] = *b"JGEOFMT\0";
pub const VERSION: u16 = 3;
/// Written unless a file has something that older programs cannot read.
#[cfg(feature = "native")]
const PLAIN_VERSION: u16 = 1;
pub const HEADER_LEN: usize = 64;
/// Sections start on this boundary, so arrays can be used in place.
pub const ALIGN: usize = 64;
/// Entries in one page of a blob index.
#[cfg(feature = "native")]
const PAGE: usize = 1024;

/// Four-character section name.
pub type Tag = [u8; 4];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Features,
    Tiles,
    Graph,
    Search,
    Raster,
}

impl FileKind {
    pub const fn tag(self) -> Tag {
        match self {
            Self::Features => *b"FEAT",
            Self::Tiles => *b"TILE",
            Self::Graph => *b"GRPH",
            Self::Search => *b"SRCH",
            Self::Raster => *b"RAST",
        }
    }
}

const CODEC_NONE: u8 = 0;
const CODEC_ZSTD: u8 = 1;

#[derive(Clone, Debug)]
struct Section {
    tag: Tag,
    codec: u8,
    offset: usize,
    len: usize,
    crc: u32,
}

enum Data {
    Owned(AlignedBytes),
    #[cfg(feature = "native")]
    Mapped(memmap2::Mmap),
}

/// Heap bytes aligned to 8, so typed sections work without a memory map too.
struct AlignedBytes {
    words: Vec<u64>,
    len: usize,
}

impl AlignedBytes {
    fn new(bytes: &[u8]) -> Self {
        let mut words = vec![0u64; bytes.len().div_ceil(8)];
        bytemuck::cast_slice_mut::<u64, u8>(&mut words)[..bytes.len()].copy_from_slice(bytes);
        Self {
            words,
            len: bytes.len(),
        }
    }
}

/// An open file. Opening reads only the header and the directory.
pub struct Container {
    data: Data,
    sections: Vec<Section>,
}

impl Container {
    /// Maps the file into memory. Files are immutable once published (they
    /// are replaced by rename), which is what makes the mapping sound.
    #[cfg(feature = "native")]
    pub fn open(path: &std::path::Path, kind: FileKind) -> Result<Self> {
        let file = std::fs::File::open(path)?;
        // SAFETY: published files are never modified or truncated in place:
        // `ContainerWriter::finish` renames a complete temporary file.
        let map = unsafe { memmap2::Mmap::map(&file)? };
        Self::parse(Data::Mapped(map), kind)
    }

    pub fn from_bytes(bytes: &[u8], kind: FileKind) -> Result<Self> {
        Self::parse(Data::Owned(AlignedBytes::new(bytes)), kind)
    }

    fn parse(data: Data, kind: FileKind) -> Result<Self> {
        let mut this = Self {
            data,
            sections: Vec::new(),
        };
        let all = this.bytes();
        if all.len() < HEADER_LEN || all[..8] != MAGIC {
            return Err(Error::NotGeoFormat);
        }
        let mut h = Cursor::new(&all[8..HEADER_LEN]);
        let version = h.u32()? as u16;
        let found: Tag = h.u32()?.to_le_bytes();
        let dir_offset = h.u64()?;
        let dir_len = h.u32()? as usize;
        let dir_crc = h.u32()?;
        let file_len = h.u64()?;
        if version > VERSION {
            return Err(Error::Version(version));
        }
        let crc = Cursor::new(&all[HEADER_LEN - 4..]).u32()?;
        if crc32fast::hash(&all[..HEADER_LEN - 4]) != crc {
            return Err(Error::Checksum("header".into()));
        }
        if found != kind.tag() {
            return Err(Error::Kind {
                expected: kind,
                found,
            });
        }
        if file_len != all.len() as u64 {
            return Err(Error::Invalid("the file is truncated"));
        }
        let dir = usize::try_from(dir_offset)
            .ok()
            .and_then(|o| all.get(o..o.checked_add(dir_len)?))
            .ok_or(Error::Invalid("directory is out of range"))?;
        if crc32fast::hash(dir) != dir_crc {
            return Err(Error::Checksum("directory".into()));
        }
        let mut c = Cursor::new(dir);
        let mut sections = Vec::new();
        for _ in 0..c.count()? {
            let s = Section {
                tag: c.u32()?.to_le_bytes(),
                codec: c.u8()?,
                offset: c.varint()? as usize,
                len: c.varint()? as usize,
                crc: c.u32()?,
            };
            if s.offset
                .checked_add(s.len)
                .is_none_or(|end| end > all.len())
            {
                return Err(Error::Invalid("section is out of range"));
            }
            sections.push(s);
        }
        this.sections = sections;
        Ok(this)
    }

    /// From now on a page that is not in memory is read alone, without its
    /// neighbours: by default the system reads up to megabytes around it.
    /// For files read here and there; what is used in a row is asked for
    /// with [`Container::fetch`].
    pub fn read_sparsely(&self) {
        #[cfg(all(feature = "native", unix))]
        if let Data::Mapped(m) = &self.data {
            // Advice only: without it the answers are the same.
            let _ = m.advise(memmap2::Advice::Random);
        }
    }

    /// Asks the system to begin reading a part of a section into memory.
    pub fn fetch<T>(&self, part: &[T]) {
        #[cfg(all(feature = "native", unix))]
        if let Data::Mapped(m) = &self.data {
            let start = (part.as_ptr() as usize).checked_sub(m.as_ptr() as usize);
            let len = size_of_val(part);
            if let Some(at) = start.filter(|a| len > 0 && a + len <= m.len()) {
                let _ = m.advise_range(memmap2::Advice::WillNeed, at, len);
            }
        }
        #[cfg(not(all(feature = "native", unix)))]
        let _ = part;
    }

    fn bytes(&self) -> &[u8] {
        match &self.data {
            Data::Owned(a) => &bytemuck::cast_slice(&a.words)[..a.len],
            #[cfg(feature = "native")]
            Data::Mapped(m) => m,
        }
    }

    fn find(&self, tag: Tag) -> Result<&Section> {
        self.sections
            .iter()
            .find(|s| s.tag == tag)
            .ok_or_else(|| Error::MissingSection(name(tag)))
    }

    pub fn has(&self, tag: Tag) -> bool {
        self.sections.iter().any(|s| s.tag == tag)
    }

    /// `(tag, stored bytes)` of each section, for statistics.
    pub fn sections(&self) -> impl Iterator<Item = (Tag, usize)> {
        self.sections.iter().map(|s| (s.tag, s.len))
    }

    /// A whole section: checksum verified, decompressed when needed.
    pub fn section(&self, tag: Tag) -> Result<Cow<'_, [u8]>> {
        let s = self.find(tag)?;
        let stored = &self.bytes()[s.offset..s.offset + s.len];
        if crc32fast::hash(stored) != s.crc {
            return Err(Error::Checksum(name(tag)));
        }
        match s.codec {
            CODEC_NONE => Ok(Cow::Borrowed(stored)),
            CODEC_ZSTD => codec::decompress(stored).map(Cow::Owned),
            _ => Err(Error::Invalid("unknown codec")),
        }
    }

    /// An uncompressed section used in place, without reading all of it, so
    /// its checksum is NOT checked here: call [`Container::verify`] once
    /// after the file is copied or downloaded.
    pub fn raw(&self, tag: Tag) -> Result<&[u8]> {
        let s = self.find(tag)?;
        if s.codec != CODEC_NONE {
            return Err(Error::Invalid("section is compressed"));
        }
        Ok(&self.bytes()[s.offset..s.offset + s.len])
    }

    /// [`Container::raw`] as an array of plain values (little-endian hosts).
    pub fn array<T: bytemuck::Pod>(&self, tag: Tag) -> Result<&[T]> {
        const { assert!(cfg!(target_endian = "little")) }
        bytemuck::try_cast_slice(self.raw(tag)?)
            .map_err(|_| Error::Invalid("section size does not match its type"))
    }

    /// Reads everything and checks every section checksum.
    pub fn verify(&self) -> Result<()> {
        for s in &self.sections {
            if crc32fast::hash(&self.bytes()[s.offset..s.offset + s.len]) != s.crc {
                return Err(Error::Checksum(name(s.tag)));
            }
        }
        Ok(())
    }

    /// The blob set written by [`ContainerWriter::blobs`] with this prefix.
    pub fn blobs(&self, prefix: [u8; 3]) -> Result<BlobReader<'_>> {
        let root = self.section(sub(prefix, b'R'))?;
        let mut c = Cursor::new(&root);
        let count = c.varint()?;
        let pages = c.count()?;
        let mut root = Vec::with_capacity(pages);
        let (mut key, mut offset) = (0u64, 0usize);
        for _ in 0..pages {
            key = key
                .checked_add(c.varint()?)
                .ok_or(Error::Invalid("index key"))?;
            let len = c.varint()? as usize;
            root.push(Page {
                first_key: key,
                offset,
                len,
            });
            offset = offset
                .checked_add(len)
                .ok_or(Error::Invalid("index size"))?;
        }
        Ok(BlobReader {
            count,
            root,
            index: self.raw(sub(prefix, b'I'))?,
            data: self.raw(sub(prefix, b'D'))?,
        })
    }
}

fn name(tag: Tag) -> String {
    String::from_utf8_lossy(&tag).into_owned()
}

const fn sub(p: [u8; 3], part: u8) -> Tag {
    [p[0], p[1], p[2], part]
}

struct Page {
    first_key: u64,
    offset: usize,
    len: usize,
}

struct Entry {
    key: u64,
    offset: u64,
    len: usize,
    crc: u32,
}

/// Read access to a keyed blob set. Lookup decodes one index page.
pub struct BlobReader<'a> {
    count: u64,
    root: Vec<Page>,
    index: &'a [u8],
    data: &'a [u8],
}

impl<'a> BlobReader<'a> {
    /// Number of keys (identical blobs are stored once but counted each).
    pub fn len(&self) -> u64 {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    fn page(&self, p: &Page) -> Result<Vec<Entry>> {
        let raw = p
            .offset
            .checked_add(p.len)
            .and_then(|end| self.index.get(p.offset..end))
            .ok_or(Error::Invalid("index page is out of range"))?;
        let mut c = Cursor::new(raw);
        let n = c.count()?;
        let mut out = Vec::with_capacity(n);
        let (mut key, mut next) = (p.first_key, 0u64);
        for _ in 0..n {
            key = key.wrapping_add(c.varint()?);
            let offset = match c.varint()? {
                0 => next,
                v => v - 1,
            };
            let len = c.varint()? as usize;
            next = next.max(offset.saturating_add(len as u64));
            out.push(Entry {
                key,
                offset,
                len,
                crc: c.u32()?,
            });
        }
        Ok(out)
    }

    fn blob(&self, e: &Entry) -> Result<&'a [u8]> {
        let blob = usize::try_from(e.offset)
            .ok()
            .and_then(|o| self.data.get(o..o.checked_add(e.len)?))
            .ok_or(Error::Invalid("blob is out of range"))?;
        if crc32fast::hash(blob) != e.crc {
            return Err(Error::Checksum(format!("blob {}", e.key)));
        }
        Ok(blob)
    }

    /// Stored bytes of a blob, checksum verified.
    pub fn get(&self, key: u64) -> Result<Option<&'a [u8]>> {
        let i = self.root.partition_point(|p| p.first_key <= key);
        let Some(p) = i.checked_sub(1).map(|i| &self.root[i]) else {
            return Ok(None);
        };
        match self.page(p)?.iter().find(|e| e.key == key) {
            Some(e) => self.blob(e).map(Some),
            None => Ok(None),
        }
    }

    /// Keys and stored sizes of all blobs in key order, without reading them.
    pub fn sizes(&self, mut f: impl FnMut(u64, usize)) -> Result<()> {
        for p in &self.root {
            self.page(p)?.iter().for_each(|e| f(e.key, e.len));
        }
        Ok(())
    }

    /// Visits all blobs in key order.
    pub fn for_each(&self, mut f: impl FnMut(u64, &'a [u8]) -> Result<()>) -> Result<()> {
        for p in &self.root {
            for e in self.page(p)? {
                f(e.key, self.blob(&e)?)?;
            }
        }
        Ok(())
    }
}

#[cfg(feature = "native")]
pub use writer::{BlobWriter, ContainerWriter};

#[cfg(feature = "native")]
mod writer {
    use super::*;
    use geocore::varint;
    use std::collections::HashMap;
    use std::io::{BufWriter, Seek, SeekFrom, Write};
    use std::path::{Path, PathBuf};

    /// Writes a container to a temporary file next to the target; the target
    /// appears atomically, complete and synced, in [`ContainerWriter::finish`].
    pub struct ContainerWriter {
        out: BufWriter<tempfile::NamedTempFile>,
        target: PathBuf,
        kind: FileKind,
        version: u16,
        pos: usize,
        sections: Vec<Section>,
    }

    impl ContainerWriter {
        pub fn create(target: &Path, kind: FileKind) -> Result<Self> {
            let dir = match target.parent() {
                Some(p) if !p.as_os_str().is_empty() => p,
                _ => Path::new("."),
            };
            std::fs::create_dir_all(dir)?;
            let mut out = BufWriter::with_capacity(1 << 20, tempfile::NamedTempFile::new_in(dir)?);
            out.write_all(&[0; HEADER_LEN])?;
            Ok(Self {
                out,
                target: target.to_owned(),
                kind,
                version: PLAIN_VERSION,
                pos: HEADER_LEN,
                sections: Vec::new(),
            })
        }

        fn begin(&mut self, tag: Tag) -> Result<usize> {
            if self.sections.iter().any(|s| s.tag == tag) {
                return Err(Error::Invalid("duplicate section"));
            }
            let pad = self.pos.next_multiple_of(ALIGN) - self.pos;
            self.out.write_all(&[0; ALIGN][..pad])?;
            self.pos += pad;
            Ok(self.pos)
        }

        fn put(&mut self, tag: Tag, codec: u8, stored: &[u8]) -> Result<()> {
            let offset = self.begin(tag)?;
            self.out.write_all(stored)?;
            self.pos += stored.len();
            let crc = crc32fast::hash(stored);
            self.sections.push(Section {
                tag,
                codec,
                offset,
                len: stored.len(),
                crc,
            });
            Ok(())
        }

        /// A compressed section, read as a whole.
        pub fn section(&mut self, tag: Tag, raw: &[u8]) -> Result<()> {
            self.put(tag, CODEC_ZSTD, &codec::compress(raw, codec::LEVEL)?)
        }

        /// An uncompressed section, usable in place.
        pub fn raw(&mut self, tag: Tag, bytes: &[u8]) -> Result<()> {
            self.put(tag, CODEC_NONE, bytes)
        }

        pub fn array<T: bytemuck::Pod>(&mut self, tag: Tag, values: &[T]) -> Result<()> {
            const { assert!(cfg!(target_endian = "little")) }
            self.raw(tag, bytemuck::cast_slice(values))
        }

        /// Starts a keyed blob set, streamed straight to disk.
        pub fn blobs(&mut self, prefix: [u8; 3]) -> Result<BlobWriter<'_>> {
            let start = self.begin(sub(prefix, b'D'))?;
            Ok(BlobWriter {
                file: self,
                prefix,
                start,
                crc: crc32fast::Hasher::new(),
                entries: Vec::new(),
                seen: HashMap::new(),
            })
        }

        /// The file needs a program that knows this version of the format:
        /// others say so instead of finding it damaged.
        pub fn needs_version(&mut self, version: u16) {
            debug_assert!(version <= VERSION);
            self.version = self.version.max(version);
        }

        /// Writes the directory and publishes the file.
        pub fn finish(mut self) -> Result<()> {
            let mut dir = Vec::new();
            varint::put(&mut dir, self.sections.len() as u64);
            for s in &self.sections {
                dir.extend_from_slice(&s.tag);
                dir.push(s.codec);
                varint::put(&mut dir, s.offset as u64);
                varint::put(&mut dir, s.len as u64);
                dir.extend_from_slice(&s.crc.to_le_bytes());
            }
            self.out.write_all(&dir)?;
            let mut h = Vec::with_capacity(HEADER_LEN);
            h.extend_from_slice(&MAGIC);
            h.extend_from_slice(&u32::from(self.version).to_le_bytes());
            h.extend_from_slice(&self.kind.tag());
            h.extend_from_slice(&(self.pos as u64).to_le_bytes());
            h.extend_from_slice(&(dir.len() as u32).to_le_bytes());
            h.extend_from_slice(&crc32fast::hash(&dir).to_le_bytes());
            h.extend_from_slice(&((self.pos + dir.len()) as u64).to_le_bytes());
            h.resize(HEADER_LEN - 4, 0);
            let crc = crc32fast::hash(&h);
            h.extend_from_slice(&crc.to_le_bytes());

            let mut tmp = self.out.into_inner().map_err(|e| e.into_error())?;
            tmp.seek(SeekFrom::Start(0))?;
            tmp.write_all(&h)?;
            #[cfg(unix)]
            {
                // Temporary files are private; published map data is not.
                use std::os::unix::fs::PermissionsExt;
                tmp.as_file()
                    .set_permissions(std::fs::Permissions::from_mode(0o644))?;
            }
            tmp.as_file().sync_all()?;
            tmp.persist(&self.target).map_err(|e| e.error)?;
            Ok(())
        }
    }

    /// Collects blobs. Keys may arrive in any order but must be unique;
    /// identical blobs are stored once.
    pub struct BlobWriter<'w> {
        file: &'w mut ContainerWriter,
        prefix: [u8; 3],
        start: usize,
        crc: crc32fast::Hasher,
        entries: Vec<Entry>,
        /// Small blobs only: repeated tiles (sea, empty land) are tiny.
        seen: HashMap<Vec<u8>, u64>,
    }

    const DEDUP_MAX: usize = 256;
    const DEDUP_ENTRIES: usize = 1 << 16;

    impl BlobWriter<'_> {
        /// Stores `blob` as is: compress it first with [`codec::compress`].
        pub fn push(&mut self, key: u64, blob: &[u8]) -> Result<()> {
            let crc = crc32fast::hash(blob);
            let known = (blob.len() <= DEDUP_MAX)
                .then(|| self.seen.get(blob).copied())
                .flatten();
            let offset = match known {
                Some(o) => o,
                None => {
                    let o = (self.file.pos - self.start) as u64;
                    self.file.out.write_all(blob)?;
                    self.file.pos += blob.len();
                    self.crc.update(blob);
                    if blob.len() <= DEDUP_MAX && self.seen.len() < DEDUP_ENTRIES {
                        self.seen.insert(blob.to_vec(), o);
                    }
                    o
                }
            };
            self.entries.push(Entry {
                key,
                offset,
                len: blob.len(),
                crc,
            });
            Ok(())
        }

        /// Writes the index. Must be called: dropping loses the blob set.
        pub fn finish(mut self) -> Result<()> {
            self.entries.sort_unstable_by_key(|e| e.key);
            if self.entries.windows(2).any(|w| w[0].key == w[1].key) {
                return Err(Error::Invalid("duplicate blob key"));
            }
            self.file.sections.push(Section {
                tag: sub(self.prefix, b'D'),
                codec: CODEC_NONE,
                offset: self.start,
                len: self.file.pos - self.start,
                crc: self.crc.finalize(),
            });
            let (mut index, mut root) = (Vec::new(), Vec::new());
            varint::put(&mut root, self.entries.len() as u64);
            varint::put(&mut root, self.entries.len().div_ceil(PAGE) as u64);
            let mut last_first = 0;
            for page in self.entries.chunks(PAGE) {
                let begin = index.len();
                varint::put(&mut index, page.len() as u64);
                let (mut key, mut next) = (page[0].key, 0u64);
                for e in page {
                    varint::put(&mut index, e.key - key);
                    varint::put(&mut index, if e.offset == next { 0 } else { e.offset + 1 });
                    varint::put(&mut index, e.len as u64);
                    index.extend_from_slice(&e.crc.to_le_bytes());
                    key = e.key;
                    next = next.max(e.offset + e.len as u64);
                }
                varint::put(&mut root, page[0].key - last_first);
                varint::put(&mut root, (index.len() - begin) as u64);
                last_first = page[0].key;
            }
            self.file.raw(sub(self.prefix, b'I'), &index)?;
            self.file.section(sub(self.prefix, b'R'), &root)
        }
    }
}

#[cfg(all(test, feature = "native"))]
mod tests {
    use super::*;

    fn sample(dir: &std::path::Path) -> std::path::PathBuf {
        let path = dir.join("t.jgf");
        let mut w = ContainerWriter::create(&path, FileKind::Tiles).unwrap();
        w.section(*b"META", b"hello").unwrap();
        let mut b = w.blobs(*b"TIL").unwrap();
        for k in (0..5000u64).rev() {
            b.push(k * 3, format!("blob {}", k % 700).as_bytes())
                .unwrap();
        }
        b.push(1, &[7; 1000]).unwrap();
        b.finish().unwrap();
        w.array(*b"NUMS", &[1u32, 2, 3]).unwrap();
        w.finish().unwrap();
        path
    }

    #[test]
    fn advice_changes_no_answer() {
        let dir = tempfile::tempdir().unwrap();
        let path = sample(dir.path());
        let bytes = std::fs::read(&path).unwrap();
        for c in [
            Container::open(&path, FileKind::Tiles).unwrap(),
            Container::from_bytes(&bytes, FileKind::Tiles).unwrap(),
        ] {
            c.read_sparsely();
            let all = c.array::<u32>(*b"NUMS").unwrap();
            c.fetch(all);
            c.fetch(&all[1..2]);
            c.fetch(&all[3..]);
            // Not of this file at all.
            c.fetch(&[1u64, 2]);
            assert_eq!(all, [1, 2, 3]);
            c.verify().unwrap();
        }
    }

    #[test]
    fn round_trip_mapped_and_owned() {
        let dir = tempfile::tempdir().unwrap();
        let path = sample(dir.path());
        let bytes = std::fs::read(&path).unwrap();
        for c in [
            Container::open(&path, FileKind::Tiles).unwrap(),
            Container::from_bytes(&bytes, FileKind::Tiles).unwrap(),
        ] {
            c.verify().unwrap();
            assert_eq!(&*c.section(*b"META").unwrap(), b"hello");
            assert_eq!(c.array::<u32>(*b"NUMS").unwrap(), [1, 2, 3]);
            let b = c.blobs(*b"TIL").unwrap();
            assert_eq!(b.len(), 5001);
            for k in 0..5000u64 {
                let want = format!("blob {}", k % 700);
                assert_eq!(b.get(k * 3).unwrap(), Some(want.as_bytes()));
            }
            assert_eq!(b.get(1).unwrap().unwrap().len(), 1000);
            assert_eq!(b.get(2).unwrap(), None);
            assert_eq!(b.get(u64::MAX).unwrap(), None);
            let mut n = 0;
            b.for_each(|_, _| {
                n += 1;
                Ok(())
            })
            .unwrap();
            assert_eq!(n, 5001);
        }
        assert!(Container::from_bytes(&bytes, FileKind::Graph).is_err());
    }

    /// Damage anywhere must be an error or be harmless, never a panic.
    #[test]
    fn corruption_is_detected() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = std::fs::read(sample(dir.path())).unwrap();
        for cut in [0, 10, 63, 64, bytes.len() / 2, bytes.len() - 1] {
            assert!(Container::from_bytes(&bytes[..cut], FileKind::Tiles).is_err());
        }
        for i in (0..bytes.len()).step_by(37) {
            let mut bad = bytes.clone();
            bad[i] ^= 0x55;
            if let Ok(c) = Container::from_bytes(&bad, FileKind::Tiles) {
                let _ = c.section(*b"META");
                if let Ok(b) = c.blobs(*b"TIL") {
                    let _ = b.for_each(|_, _| Ok(()));
                }
                // Everything except alignment padding is covered.
                let padding = !c
                    .sections
                    .iter()
                    .any(|s| (s.offset..s.offset + s.len).contains(&i));
                assert!(padding || c.verify().is_err(), "byte {i}");
            }
        }
    }

    #[test]
    fn duplicate_keys_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = ContainerWriter::create(&dir.path().join("x"), FileKind::Tiles).unwrap();
        let mut b = w.blobs(*b"TIL").unwrap();
        b.push(1, b"a").unwrap();
        b.push(1, b"b").unwrap();
        assert!(b.finish().is_err());
        drop(w);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
