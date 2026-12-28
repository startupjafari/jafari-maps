//! Tile archives and exchange formats, see `docs/MOON.md`. Everything here is
//! written after the public specifications, without tile libraries.
//!
//! Files come from strangers: whatever one says ends in a value or an error,
//! never in a panic and never in memory that its size does not justify.

pub mod cog;
pub mod grid;
pub mod mbtiles;
pub mod pmtiles;
pub mod tiles3d;
pub mod zip;

use std::fs::File;
use std::io::Read;
use std::path::Path;

/// The largest tile that is read, bytes.
pub const MAX_TILE: usize = 16 << 20;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("damaged file: {0}")]
    Damaged(&'static str),
    /// Allowed by the format, but not read here.
    #[error("not supported: {0}")]
    Unsupported(&'static str),
    /// The caller asks for something impossible.
    #[error("{0}")]
    Wrong(&'static str),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

impl From<geoformat::Error> for Error {
    fn from(e: geoformat::Error) -> Self {
        match e {
            geoformat::Error::Io(e) => Self::Io(e),
            _ => Self::Damaged("a grid of numbers"),
        }
    }
}

impl From<geosource::geotiff::TiffError> for Error {
    fn from(e: geosource::geotiff::TiffError) -> Self {
        use geosource::geotiff::TiffError;
        match e {
            TiffError::Io(e) => Self::Io(e),
            TiffError::Broken(e) => Self::Damaged(e),
            TiffError::Unsupported(e) => Self::Unsupported(e),
        }
    }
}

impl From<geocore::varint::Corrupt> for Error {
    fn from(e: geocore::varint::Corrupt) -> Self {
        Self::Damaged(e.0)
    }
}

/// What the tiles are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TileType {
    Unknown,
    Mvt,
    Png,
    Jpeg,
    Webp,
    Avif,
}

impl TileType {
    /// By the first bytes of a picture.
    pub fn of(tile: &[u8]) -> Self {
        match tile {
            [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, ..] => Self::Png,
            [0xff, 0xd8, 0xff, ..] => Self::Jpeg,
            [
                b'R',
                b'I',
                b'F',
                b'F',
                _,
                _,
                _,
                _,
                b'W',
                b'E',
                b'B',
                b'P',
                ..,
            ] => Self::Webp,
            [
                _,
                _,
                _,
                _,
                b'f',
                b't',
                b'y',
                b'p',
                b'a',
                b'v',
                b'i',
                b'f',
                ..,
            ] => Self::Avif,
            _ => Self::Unknown,
        }
    }

    pub const fn mime(self) -> &'static str {
        match self {
            Self::Unknown => "application/octet-stream",
            Self::Mvt => "application/vnd.mapbox-vector-tile",
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Webp => "image/webp",
            Self::Avif => "image/avif",
        }
    }
}

/// How tiles or directories are packed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compression {
    None,
    Gzip,
    /// Only its name is known here: reading such directories is refused.
    Brotli,
    Zstd,
}

impl Compression {
    /// Unpacks no more than `limit` bytes: more is an error.
    pub fn unpack(self, data: &[u8], limit: usize) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        let most = limit as u64 + 1;
        let done = match self {
            Self::None => {
                out.extend_from_slice(&data[..data.len().min(limit + 1)]);
                Ok(0)
            }
            Self::Gzip => flate2::read::MultiGzDecoder::new(data)
                .take(most)
                .read_to_end(&mut out),
            Self::Zstd => {
                let mut d = zstd::stream::read::Decoder::with_buffer(data)?;
                // The window is memory too.
                d.window_log_max(23)?;
                d.take(most).read_to_end(&mut out)
            }
            Self::Brotli => return Err(Error::Unsupported("brotli")),
        };
        done.map_err(|_| Error::Damaged("compressed data"))?;
        if out.len() > limit {
            return Err(Error::Damaged("too much compressed data"));
        }
        Ok(out)
    }

    fn pack(self, data: &[u8]) -> Result<Vec<u8>> {
        match self {
            Self::None => Ok(data.to_vec()),
            Self::Gzip => {
                use std::io::Write;
                let level = flate2::Compression::best();
                let mut e = flate2::write::GzEncoder::new(Vec::new(), level);
                e.write_all(data)?;
                Ok(e.finish()?)
            }
            Self::Zstd => Ok(zstd::bulk::compress(data, 19)?),
            Self::Brotli => Err(Error::Unsupported("brotli")),
        }
    }
}

/// A file read here and there by many threads.
struct Pages {
    file: File,
    len: u64,
}

impl Pages {
    fn open(path: &Path) -> Result<Self> {
        let file = File::open(path)?;
        let len = file.metadata()?.len();
        Ok(Self { file, len })
    }

    /// The caller limits `len`; the range is checked before memory is taken.
    fn read(&self, offset: u64, len: usize) -> Result<Vec<u8>> {
        if offset
            .checked_add(len as u64)
            .is_none_or(|end| end > self.len)
        {
            return Err(Error::Damaged("a part is outside of the file"));
        }
        let mut buf = vec![0; len];
        self.fill(&mut buf, offset)?;
        Ok(buf)
    }

    #[cfg(unix)]
    fn fill(&self, buf: &mut [u8], offset: u64) -> std::io::Result<()> {
        std::os::unix::fs::FileExt::read_exact_at(&self.file, buf, offset)
    }

    #[cfg(windows)]
    fn fill(&self, mut buf: &mut [u8], mut offset: u64) -> std::io::Result<()> {
        while !buf.is_empty() {
            match std::os::windows::fs::FileExt::seek_read(&self.file, buf, offset)? {
                0 => return Err(std::io::ErrorKind::UnexpectedEof.into()),
                n => {
                    buf = &mut buf[n..];
                    offset += n as u64;
                }
            }
        }
        Ok(())
    }
}

/// A temporary file beside the target, which appears whole or not at all.
fn beside(target: &Path) -> Result<tempfile::NamedTempFile> {
    let dir = match target.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    Ok(tempfile::NamedTempFile::new_in(dir)?)
}

fn publish(file: tempfile::NamedTempFile, target: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::Permissions::from_mode(0o644);
        file.as_file().set_permissions(mode)?;
    }
    file.as_file().sync_all()?;
    file.persist(target).map_err(|e| e.error)?;
    Ok(())
}
