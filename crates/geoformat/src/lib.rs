//! Jafari GeoFormat (`.jgf`): one container for every kind of map data.
//! The byte layout is specified in `docs/GEOFORMAT.md`.

pub mod codec;
mod compact;
pub mod container;
mod entropy;
pub mod features;
mod points;
pub mod raster;
mod relief;
pub mod tile;

#[cfg(feature = "native")]
pub use compact::Census;
pub use container::{BlobReader, Container, FileKind};
#[cfg(feature = "native")]
pub use container::{BlobWriter, ContainerWriter};

use geocore::varint::Corrupt;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("not a Jafari GeoFormat file")]
    NotGeoFormat,
    #[error("format version {0} is newer than this program supports")]
    Version(u16),
    #[error("expected a {expected:?} file, found {found:?}")]
    Kind { expected: FileKind, found: [u8; 4] },
    #[error("section {0:?} is missing")]
    MissingSection(String),
    #[error("checksum mismatch in {0}")]
    Checksum(String),
    #[error(transparent)]
    Corrupt(#[from] Corrupt),
    #[error("{0}")]
    Invalid(&'static str),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
