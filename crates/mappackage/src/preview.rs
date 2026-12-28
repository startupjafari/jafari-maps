use crate::format::{Package, PackageInfo, Place};
use crate::install::{Receipt, current, free, older};
use crate::{Result, TrustStore};
use geobuild::manifest;
use serde::Serialize;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FileState {
    Same,
    Changed,
    Added,
    /// The version in use has it, the package does not.
    Removed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FileChange {
    pub name: String,
    pub state: FileState,
    /// Size after the installation; of a removed file, its size now.
    pub bytes: u64,
    /// How much of it comes from the package, unpacked; the rest is taken
    /// from the base. Of a difference, its size in the package.
    pub new_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct InstalledMap {
    pub version: String,
    pub created: String,
    pub packed: Option<String>,
    pub obtained: Option<String>,
}

/// What installing a package of a map would change.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MapPreview {
    pub info: PackageInfo,
    /// The version in use; `None` — there is no such map yet.
    pub installed: Option<InstalledMap>,
    /// Needs [`crate::InstallOptions::allow_older`].
    pub older: bool,
    /// This version is here already.
    pub already: bool,
    /// The base it needs is here. `true` for a package without a base.
    pub base_ready: bool,
    /// Against the version in use.
    pub files: Vec<FileChange>,
    /// Bytes to be written, and free ones.
    pub need: u64,
    pub free: u64,
}

/// Reads the package without unpacking it; changes nothing. Files are
/// compared by the hashes in the manifests. For layers use
/// [`crate::unpack_layers`] and `Engine::preview_layers`.
pub fn preview(package: &Path, data: &Path, trust: &TrustStore) -> Result<MapPreview> {
    let p = Package::open(package)?;
    let d = p.map()?;
    let m = &d.manifest;
    let region = data.join("datasets").join(&m.id);
    let now = current(&region);
    let receipt = now.as_ref().and_then(|(dir, _)| Receipt::read(dir));
    let base_ready = d.base.as_ref().is_none_or(|b| {
        manifest::read(&region.join(&b.version))
            .is_ok_and(|have| b.files.iter().all(|(n, f)| have.files.get(n) == Some(f)))
    });

    let parts = p.table.files(&p.content)?;
    let mut files: Vec<FileChange> = Vec::new();
    let had = |name: &str| now.as_ref().and_then(|(_, m)| m.files.get(name));
    for (name, f) in &m.files {
        let refs = parts
            .iter()
            .find(|(n, _)| n == name)
            .map_or(&[][..], |x| x.1);
        let new_bytes = refs
            .iter()
            .map(|&r| &p.table.blocks[r as usize])
            .map(|b| match b.place {
                Place::Package { .. } => u64::from(b.raw),
                Place::Patch { bytes, .. } => u64::from(bytes.min(b.raw)),
                Place::Base { .. } => 0,
            })
            .sum();
        files.push(FileChange {
            name: name.clone(),
            state: match had(name) {
                None => FileState::Added,
                Some(old) if old == f => FileState::Same,
                Some(_) => FileState::Changed,
            },
            bytes: f.bytes,
            new_bytes,
        });
    }
    for (name, f) in now.iter().flat_map(|(_, m)| &m.files) {
        if !m.files.contains_key(name) {
            files.push(FileChange {
                name: name.clone(),
                state: FileState::Removed,
                bytes: f.bytes,
                new_bytes: 0,
            });
        }
    }

    let already = region.join(&m.version).exists();
    let need = if already {
        0
    } else {
        parts.iter().map(|(n, _)| m.files[*n].bytes).sum()
    };
    // The data directory appears with the first installation.
    let place = data.ancestors().find(|p| p.is_dir());
    Ok(MapPreview {
        info: p.info(trust),
        older: now
            .as_ref()
            .filter(|(_, n)| n.version != m.version)
            .is_some_and(|(_, n)| older(d, n, receipt.as_ref()).is_some()),
        installed: now.map(|(_, n)| InstalledMap {
            version: n.version,
            created: n.created,
            packed: receipt.as_ref().and_then(|r| r.packed.clone()),
            obtained: receipt.and_then(|r| r.obtained),
        }),
        already,
        base_ready,
        files,
        need,
        free: free(place.unwrap_or(Path::new(".")))?,
    })
}
