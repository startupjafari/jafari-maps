//! Map packages (`.jmp`): one signed file with a version of a dataset, or
//! with its differences from another version. The format and its guarantees
//! are described in `docs/PACKAGES.md`.
//!
//! A package is untrusted until its signature is checked against the
//! [`TrustStore`]; nothing is written to the disk before that.

mod chunk;
mod create;
mod format;
mod install;
mod key;
mod layers;
mod patch;
mod preview;
#[cfg(test)]
mod tests;

pub use create::{About, create, create_with, time};
pub use format::{PackageInfo, PackageKind, PackedFile, inspect, is_time, supported};
pub use install::{
    InstallOptions, Installed, RECEIPT, Receipt, discard, free, install, install_with,
};
pub use key::{PublicKey, SigningKey, TrustStore, check_key_name, verify_text};
pub use layers::{
    Changes, LayerRecord, LayersMeta, UnpackedLayers, create_layers, secret, unpack_layers,
};
pub use preview::{FileChange, FileState, InstalledMap, MapPreview, preview};

use std::path::PathBuf;

/// Extension of package files.
pub const EXTENSION: &str = "jmp";

/// What a long operation should do now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Run {
    Go,
    /// Stop, keeping what is done. Only [`install`] can continue later;
    /// a stopped [`create`] starts again.
    Pause,
    /// Stop and remove what is done.
    Cancel,
}

pub trait Control: Sync {
    /// Bytes processed so far. After a resume it starts from what is ready.
    fn progress(&self, done: u64, total: u64);
    fn state(&self) -> Run;
}

/// Runs to the end and reports nothing.
impl Control for () {
    fn progress(&self, _: u64, _: u64) {}
    fn state(&self) -> Run {
        Run::Go
    }
}

#[derive(Clone, Debug, Default)]
pub struct PackOptions {
    /// Only these files of the dataset; all of them by default.
    pub files: Option<Vec<String>>,
    /// Directory of another version of the same dataset. The package then
    /// has only what that version lacks and installs only next to it.
    pub base: Option<PathBuf>,
    /// Make an update of format 1: larger, but it is read by programs of 0.2
    /// and does not depend on the version of the compressor.
    pub plain: bool,
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("not a map package")]
    NotPackage,
    #[error("package format {0} is newer than this program supports")]
    Format(u32),
    #[error("the package is damaged: {0}")]
    Damaged(String),
    #[error("the signature does not match: the package was altered")]
    BadSignature,
    #[error("signed with an unknown key {0}")]
    Untrusted(String),
    #[error("the package needs Jafari Maps {0} or newer")]
    Platform(String),
    #[error("this is an update for version {0}, which is not installed")]
    NeedsBase(String),
    #[error("the installed base version differs from the one this update was made for: {0}")]
    WrongBase(String),
    #[error("{0} is already there with other contents")]
    Exists(String),
    #[error(
        "this program compresses data differently than the one that made the update (zstd {}): \
         use a complete package, or an update made with --plain",
        zstd::zstd_safe::version_string()
    )]
    Rebuild,
    #[error("not enough disk space: {need} bytes needed, {free} free")]
    NoSpace { need: u64, free: u64 },
    #[error("the package is older than what is in use: {package} against {installed}")]
    Older { package: String, installed: String },
    #[error("the package carries {0}")]
    Kind(&'static str),
    #[error("another installation is running")]
    Busy,
    #[error("paused")]
    Paused,
    #[error("cancelled")]
    Cancelled,
    #[error("dataset: {0}")]
    Dataset(String),
    #[error("key: {0}")]
    Key(String),
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
}

impl Error {
    /// A stable name for programs.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::NotPackage => "not_package",
            Self::Format(_) => "package_format",
            Self::Damaged(_) => "package_damaged",
            Self::BadSignature => "bad_signature",
            Self::Untrusted(_) => "untrusted",
            Self::Platform(_) => "platform_too_old",
            Self::NeedsBase(_) => "needs_base",
            Self::WrongBase(_) => "wrong_base",
            Self::Rebuild => "cannot_rebuild",
            Self::Exists(_) => "version_exists",
            Self::NoSpace { .. } => "no_space",
            Self::Older { .. } => "older",
            Self::Kind(_) => "wrong_kind",
            Self::Busy => "busy",
            Self::Paused => "paused",
            Self::Cancelled => "cancelled",
            Self::Dataset(_) => "bad_dataset",
            Self::Key(_) => "bad_key",
            Self::Io { .. } => "io",
        }
    }
}

/// Names the path in errors of the file system.
trait At<T> {
    fn at(self, path: &std::path::Path) -> Result<T>;
}

impl<T> At<T> for std::io::Result<T> {
    fn at(self, path: &std::path::Path) -> Result<T> {
        self.map_err(|source| Error::Io {
            path: path.to_owned(),
            source,
        })
    }
}

fn go(c: &dyn Control) -> Result<()> {
    match c.state() {
        Run::Go => Ok(()),
        Run::Pause => Err(Error::Paused),
        Run::Cancel => Err(Error::Cancelled),
    }
}
