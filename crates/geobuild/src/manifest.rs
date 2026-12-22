//! `manifest.json`: what a dataset directory contains and where it is from.
//! The layout is a contract, see `docs/ARCHITECTURE.md`.

use anyhow::{Context, Result, bail, ensure};
use geocore::{BBox, Class};
use geoformat::features::FeatureFile;
use geosource::pbf::Header;
use geosource::registry::{self, Source};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

pub const FILE: &str = "manifest.json";
pub const SCHEMA: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub schema: u32,
    pub id: String,
    pub version: String,
    /// By language: `kk`, `ru`, `en`.
    pub names: BTreeMap<String, String>,
    /// West, south, east, north in degrees.
    pub bbox: [f64; 4],
    pub min_zoom: u8,
    pub max_zoom: u8,
    /// UTC, RFC 3339.
    pub created: String,
    pub sources: Vec<SourceRecord>,
    /// Only files that exist; see [`add_files`].
    #[serde(default)]
    pub files: BTreeMap<String, FileRecord>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceRecord {
    pub id: String,
    pub version: String,
    /// State of the data, seconds since 1970, and its number in the update
    /// stream, when the source has them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sequence: Option<i64>,
    pub license: String,
    pub attribution: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRecord {
    pub bytes: u64,
    pub blake3: String,
}

impl SourceRecord {
    /// `header` is the header of the PBF file for OSM, else `None`.
    pub fn new(source: &Source, version: &str, header: Option<&Header>) -> Self {
        Self {
            id: source.id.into(),
            version: version.into(),
            timestamp: header.and_then(|h| h.replication_timestamp),
            sequence: header.and_then(|h| h.replication_sequence),
            license: source.license.into(),
            attribution: source.attribution.into(),
            url: source.url.into(),
        }
    }
}

impl Manifest {
    /// The part that goes into the `META` section of the data files, so that
    /// a file on its own still tells its origin and license.
    pub fn meta(&self) -> String {
        serde_json::json!({
            "id": self.id, "version": self.version, "sources": self.sources,
        })
        .to_string()
    }

    fn check(&self) -> Result<()> {
        ensure!(self.schema == SCHEMA, "manifest schema {}", self.schema);
        ensure!(!self.sources.is_empty(), "a dataset without sources");
        for s in &self.sources {
            let known = registry::source(&s.id)
                .with_context(|| format!("source {:?} has no license record", s.id))?;
            ensure!(
                known.license == s.license && !s.attribution.is_empty(),
                "wrong license for source {:?}",
                s.id
            );
        }
        for name in self.files.keys() {
            // Names are joined to a path and served: plain ones only.
            ensure!(
                !name.starts_with('.')
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)),
                "file name {name:?}"
            );
        }
        let b = self.bbox;
        ensure!(b[0] < b[2] && b[1] < b[3], "bounding box {b:?}");
        ensure!(self.min_zoom <= self.max_zoom, "zoom range");
        Ok(())
    }
}

/// Records size and hash of `names` in `dir`, keeping the other records.
/// Call it after each file is built.
pub fn add_files(manifest: &mut Manifest, dir: &Path, names: &[&str]) -> Result<()> {
    for name in names {
        manifest
            .files
            .insert((*name).to_owned(), record(&dir.join(name))?);
    }
    Ok(())
}

fn record(path: &Path) -> Result<FileRecord> {
    let mut h = blake3::Hasher::new();
    let file = std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let bytes = std::io::copy(
        &mut std::io::BufReader::with_capacity(1 << 20, file),
        &mut h,
    )?;
    Ok(FileRecord {
        bytes,
        blake3: h.finalize().to_hex().to_string(),
    })
}

/// Writes `manifest.json` atomically.
pub fn write(dir: &Path, manifest: &Manifest) -> Result<()> {
    manifest.check()?;
    replace(
        &dir.join(FILE),
        &format!("{}\n", serde_json::to_string_pretty(manifest)?),
    )
}

pub fn read(dir: &Path) -> Result<Manifest> {
    let path = dir.join(FILE);
    let text =
        std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    let m: Manifest =
        serde_json::from_str(&text).with_context(|| format!("reading {}", path.display()))?;
    m.check()?;
    Ok(m)
}

/// Reads the manifest and checks size and hash of every file it lists.
pub fn verify(dir: &Path) -> Result<Manifest> {
    let m = read(dir)?;
    for (name, want) in &m.files {
        let have = record(&dir.join(name))?;
        if have != *want {
            bail!("{name} differs from the manifest: it is damaged or belongs to another build");
        }
    }
    Ok(m)
}

/// Makes `version` the current one of `<datasets>/<region>`.
pub fn set_current(region_dir: &Path, version: &str) -> Result<()> {
    read(&region_dir.join(version))?;
    replace(&region_dir.join("current"), &format!("{version}\n"))
}

fn replace(path: &Path, text: &str) -> Result<()> {
    use std::io::Write;
    let dir = path.parent().context("no parent directory")?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(text.as_bytes())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        tmp.as_file()
            .set_permissions(std::fs::Permissions::from_mode(0o644))?;
    }
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(())
}

/// Box of the dataset: of its complete country borders, or of everything.
pub fn data_bbox(features: &Path) -> Result<[f64; 4]> {
    let f = FeatureFile::open(features)?;
    let (all, country) = (0..f.block_count()?)
        .into_par_iter()
        .map(|i| -> Result<(BBox, BBox)> {
            let mut r = (BBox::EMPTY, BBox::EMPTY);
            for x in f.block(i)? {
                let b = x.geometry.bbox();
                r.0.union(&b);
                if x.class == Class::COUNTRY_BORDER {
                    r.1.union(&b);
                }
            }
            Ok(r)
        })
        .try_reduce(
            || (BBox::EMPTY, BBox::EMPTY),
            |mut a, b| {
                a.0.union(&b.0);
                a.1.union(&b.1);
                Ok(a)
            },
        )?;
    let b = if country.is_empty() { all } else { country };
    ensure!(!b.is_empty(), "the feature file is empty");
    Ok([
        b.min.lon_deg(),
        b.min.lat_deg(),
        b.max.lon_deg(),
        b.max.lat_deg(),
    ])
}

/// The current time as RFC 3339, UTC.
pub fn now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    rfc3339(secs)
}

fn rfc3339(secs: u64) -> String {
    // Days to a civil date, counted from 1 March 0000 so that the leap day
    // comes last (Hinnant, "chrono-compatible low-level date algorithms").
    let z = secs / 86_400 + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    format!(
        "{:04}-{month:02}-{:02}T{:02}:{:02}:{:02}Z",
        yoe + era * 400 + u64::from(month <= 2),
        doy - (153 * mp + 2) / 5 + 1,
        secs / 3600 % 24,
        secs / 60 % 60,
        secs % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Manifest {
        Manifest {
            schema: SCHEMA,
            id: "kazakhstan".into(),
            version: "261221".into(),
            names: [("kk".into(), "Қазақстан".into())].into(),
            bbox: [46.4, 40.5, 87.3, 55.5],
            min_zoom: 0,
            max_zoom: 14,
            created: rfc3339(1_797_888_171),
            sources: vec![SourceRecord::new(&registry::OSM, "261221", None)],
            files: BTreeMap::new(),
        }
    }

    #[test]
    fn dates() {
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339(951_827_696), "2000-02-29T12:34:56Z");
        assert_eq!(rfc3339(1_798_761_599), "2026-12-31T23:59:59Z");
    }

    #[test]
    fn detects_changed_files_and_refuses_unlicensed_sources() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path().join("261221");
        std::fs::create_dir(&d).unwrap();
        std::fs::write(d.join("tiles.jgf"), b"data").unwrap();
        let mut m = sample();
        add_files(&mut m, &d, &["tiles.jgf"]).unwrap();
        write(&d, &m).unwrap();
        assert_eq!(verify(&d).unwrap(), m);
        set_current(dir.path(), "261221").unwrap();
        assert!(set_current(dir.path(), "missing").is_err());
        std::fs::write(d.join("tiles.jgf"), b"dada").unwrap();
        assert!(verify(&d).is_err());
        assert!(add_files(&mut m, &d, &["none.jgf"]).is_err());

        let mut bad = sample();
        bad.sources[0].license = "MIT".into();
        assert!(write(&d, &bad).is_err());
        bad.sources[0].id = "unknown".into();
        assert!(write(&d, &bad).is_err());
        bad = sample();
        bad.files.insert(
            "../x".into(),
            FileRecord {
                bytes: 0,
                blake3: String::new(),
            },
        );
        assert!(write(&d, &bad).is_err());
    }
}
