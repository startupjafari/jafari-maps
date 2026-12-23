//! Jafari Data Engine: external data sources, from the request to a versioned
//! local copy. The contract is `docs/P1_OPEN_DATA.md`.
//!
//! Everything blocks; an async caller uses its blocking pool. One [`Engine`]
//! per directory, shared between threads.

pub mod definition;
pub mod formats;
pub mod model;
pub mod net;

pub use definition::Definition;
pub use model::*;

use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Online,
    OnPremise,
    AirGapped,
}

/// Keys of sources, encrypted by whoever implements this.
pub trait Secrets: Send + Sync {
    fn seal(&self, plain: &[u8]) -> anyhow::Result<Vec<u8>>;
    fn open(&self, sealed: &[u8]) -> anyhow::Result<zeroize::Zeroizing<Vec<u8>>>;
}

/// Finds coordinates of an address; `None` unless the match is certain.
pub trait Geocoder: Send + Sync {
    fn locate(&self, address: &str) -> Option<[f64; 2]>;
}

pub struct Options {
    /// `<state>/engine`, created if missing.
    pub dir: PathBuf,
    pub mode: Mode,
    pub net: net::Policy,
    pub secrets: Arc<dyn Secrets>,
    pub geocoder: Option<Arc<dyn Geocoder>>,
    /// Versions kept of every source.
    pub keep: u32,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("no such source or object")]
    NotFound,
    #[error("the source cannot run: {0}")]
    Blocked(&'static str),
    #[error("{0}")]
    Invalid(String),
    #[error("the license does not allow it")]
    LicenseForbids,
    #[error("made from another version")]
    WrongBase,
    #[error("older than what is installed")]
    Older,
    #[error("busy")]
    Busy,
    #[error("cancelled")]
    Cancelled,
    #[error(transparent)]
    Net(#[from] net::NetError),
    #[error(transparent)]
    Other(#[from] anyhow::Error),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Changes the administrator makes; `None` leaves a setting alone.
#[derive(Clone, Debug, Default)]
pub struct Patch {
    pub enabled: Option<bool>,
    pub every: Option<u64>,
    /// Not for built-in sources.
    pub definition: Option<Definition>,
}

#[derive(Clone, Debug, Default)]
pub struct Query {
    /// West, south, east, north.
    pub bbox: Option<[f64; 4]>,
    /// Empty: all.
    pub categories: Vec<String>,
    /// Words that have to be in one of the names.
    pub text: Option<String>,
    pub limit: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Changes {
    pub added: u64,
    pub changed: u64,
    pub removed: u64,
}

/// First line of a layer file, see the contract, part 6.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct LayerHead {
    pub schema: u32,
    pub definition: Definition,
    pub version: u64,
    pub base: Option<u64>,
    pub observed: Option<i64>,
    pub fetched: i64,
}

pub struct Engine {
    _options: Options,
}

// The bodies are written by the owner of the core; the signatures are the contract.
#[allow(unused_variables)]
impl Engine {
    pub fn open(options: Options) -> Result<Self> {
        Ok(Self { _options: options })
    }
    /// Starts the threads of the scheduler. Without it only explicit runs happen.
    pub fn start(self: &Arc<Self>) {}
    /// Finishes or cancels what runs.
    pub fn stop(&self) {}
    pub fn sources(&self) -> Result<Vec<SourceState>> {
        Ok(Vec::new())
    }
    pub fn source(&self, id: &str) -> Result<SourceState> {
        Err(Error::NotFound)
    }
    pub fn add(&self, d: Definition) -> Result<()> {
        Err(Error::NotFound)
    }
    pub fn update(&self, id: &str, p: Patch) -> Result<()> {
        Err(Error::NotFound)
    }
    pub fn remove(&self, id: &str) -> Result<()> {
        Err(Error::NotFound)
    }
    pub fn set_key(&self, id: &str, key: Option<&str>) -> Result<()> {
        Err(Error::NotFound)
    }
    /// Downloads and reads, stores nothing.
    pub fn test(&self, d: &Definition) -> Result<TestReport> {
        Err(Error::NotFound)
    }
    /// Puts a run into the queue.
    pub fn request_sync(&self, id: &str) -> Result<()> {
        Err(Error::NotFound)
    }
    /// Runs now, in this thread.
    pub fn sync(&self, id: &str, cause: &str) -> Result<Run> {
        Err(Error::NotFound)
    }
    pub fn cancel(&self, id: &str) -> Result<()> {
        Err(Error::NotFound)
    }
    pub fn runs(&self, id: &str, limit: usize) -> Result<Vec<Run>> {
        Err(Error::NotFound)
    }
    pub fn versions(&self, id: &str) -> Result<Vec<Version>> {
        Err(Error::NotFound)
    }
    pub fn rollback(&self, id: &str, version: u64) -> Result<()> {
        Err(Error::NotFound)
    }
    /// Objects of the current version, and how many match without the limit.
    pub fn query(&self, id: &str, q: &Query) -> Result<(Vec<Object>, u64)> {
        Err(Error::NotFound)
    }
    pub fn object(&self, id: &str, object: &str) -> Result<Object> {
        Err(Error::NotFound)
    }
    /// Picture of a raster source and its media type.
    pub fn image(
        &self,
        id: &str,
        version: u64,
        z: u8,
        x: u32,
        y: u32,
    ) -> Result<Option<(Vec<u8>, &'static str)>> {
        Err(Error::NotFound)
    }
    /// A frame of a camera: only sources with the theme `cameras`.
    pub fn snapshot(&self, id: &str, object: &str) -> Result<(Vec<u8>, &'static str)> {
        Err(Error::NotFound)
    }
    /// A file of the administrator as a new version of a source without `request`.
    pub fn import_file(&self, id: &str, format: definition::Format, file: &Path) -> Result<Run> {
        Err(Error::NotFound)
    }
    /// Writes a layer file: whole, or the differences from `base`.
    pub fn export_layer(
        &self,
        id: &str,
        base: Option<u64>,
        bbox: Option<[f64; 4]>,
        out: &Path,
    ) -> Result<(LayerHead, Changes)> {
        Err(Error::NotFound)
    }
    /// What installing these files would change.
    pub fn preview_layers(&self, files: &[PathBuf]) -> Result<Vec<(LayerHead, Changes)>> {
        Err(Error::NotFound)
    }
    /// Installs all files or none.
    pub fn import_layers(&self, files: &[PathBuf], allow_older: bool) -> Result<Vec<Run>> {
        Err(Error::NotFound)
    }
}
