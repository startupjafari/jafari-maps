//! Whether files are what the catalog says.
//!
//! Size and sum come from the catalog. Many archives publish no sums, so the
//! SHA-256 of what was loaded is kept beside the files in [`SUMS`]: a file that
//! changes later on the disk is found by it.

use crate::catalog::{File, Product, Sum};
use anyhow::{Context, Result};
use geosource::fetch::{self, Checksum, Remote};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

/// Sums of the files of a product, in its directory.
pub const SUMS: &str = "sums.json";

/// What was loaded.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Loaded {
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Whole(Loaded),
    Missing,
    /// It is here, but it is not the file of the catalog.
    Damaged(&'static str),
}

/// Directory of a product under the directory of all sources of a body.
pub fn dir(root: &Path, p: &Product) -> PathBuf {
    root.join(p.id)
}

pub fn path(root: &Path, p: &Product, f: &File) -> PathBuf {
    dir(root, p).join(f.name)
}

/// Every file of a product, read from the first to the last byte.
pub fn product(root: &Path, p: &Product) -> Result<Vec<(&'static File, State)>> {
    let sums = read_sums(&dir(root, p))?;
    let one = |f: &'static File| Ok((f, state(&path(root, p, f), f, sums.get(f.name))?));
    p.files.iter().map(one).collect()
}

pub fn is_whole(root: &Path, p: &Product) -> Result<bool> {
    let all = product(root, p)?;
    Ok(all.iter().all(|(_, s)| matches!(s, State::Whole(_))))
}

pub(crate) fn remote(f: &File, bytes: u64) -> Remote {
    Remote {
        name: f.name.into(),
        url: f.url.into(),
        bytes,
        checksum: match f.sum {
            Sum::Md5(s) => Checksum::Md5(s.into()),
            Sum::Sha256(s) => Checksum::Sha256(s.into()),
            Sum::Unpublished | Sum::Changing => Checksum::Unpublished,
        },
    }
}

fn state(path: &Path, f: &File, known: Option<&Loaded>) -> Result<State> {
    let bytes = match path.metadata() {
        Ok(m) => m.len(),
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(State::Missing),
        Err(e) => return Err(e).with_context(|| path.display().to_string()),
    };
    // A changing file has the size of the day it was loaded.
    let want = match (f.sum, known) {
        (Sum::Changing, Some(k)) => k.bytes,
        (Sum::Changing, None) => bytes,
        _ => f.bytes,
    };
    if bytes != want {
        return Ok(State::Damaged("its size is wrong"));
    }
    if !looks_right(path)? {
        return Ok(State::Damaged("it is not of its kind"));
    }
    let sha256 = fetch::sha256_of(path)?;
    let sum_fits = match f.sum {
        Sum::Sha256(s) => s == sha256,
        Sum::Md5(_) => fetch::is_whole(path, &remote(f, bytes))?,
        Sum::Unpublished | Sum::Changing => true,
    };
    if !sum_fits || known.is_some_and(|k| k.sha256 != sha256) {
        return Ok(State::Damaged("its checksum does not match"));
    }
    Ok(State::Whole(Loaded { bytes, sha256 }))
}

/// Servers answer with a page of HTML where a file was: a length alone would
/// not show it for files without a sum.
fn looks_right(path: &Path) -> Result<bool> {
    let mut head = Vec::new();
    std::fs::File::open(path)?.take(64).read_to_end(&mut head)?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let kind = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    let begins = |any: &[&[u8]]| any.iter().any(|b| head.starts_with(b));
    Ok(match kind.as_str() {
        "tif" | "tiff" => begins(&[b"II*\0", b"MM\0*", b"II+\0", b"MM\0+"]),
        "zip" => begins(&[b"PK\x03\x04"]),
        "bsp" | "bpc" => begins(&[b"DAF/"]),
        _ => {
            let text = String::from_utf8_lossy(&head).to_ascii_lowercase();
            let text = text.trim_start();
            !text.starts_with("<!doctype html") && !text.starts_with("<html")
        }
    })
}

fn read_sums(dir: &Path) -> Result<BTreeMap<String, Loaded>> {
    let path = dir.join(SUMS);
    match std::fs::read(&path) {
        Ok(t) => serde_json::from_slice(&t).with_context(|| path.display().to_string()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(e).with_context(|| path.display().to_string()),
    }
}

/// Keeps the sums of files that have just been loaded and found good.
pub(crate) fn write_sums(dir: &Path, all: &[(&File, State)]) -> Result<()> {
    let whole = all.iter().filter_map(|(f, s)| match s {
        State::Whole(l) => Some((f.name, l)),
        _ => None,
    });
    let text = serde_json::to_string_pretty(&whole.collect::<BTreeMap<_, _>>())?;
    let part = dir.join(format!(".{SUMS}.part"));
    std::fs::write(&part, text + "\n")?;
    std::fs::rename(part, dir.join(SUMS))?;
    Ok(())
}

/// Forgets what was loaded, so that a newer version may take its place.
pub(crate) fn forget_sums(dir: &Path) -> Result<()> {
    match std::fs::remove_file(dir.join(SUMS)) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// Table (Markdown) of the files that are here and whole.
pub fn ready(root: &Path, products: &[&'static Product]) -> Result<String> {
    let mut out = String::from(
        "| product | file | bytes | sha-256 | format | projection |\n|---|---|---:|---|---|---|\n",
    );
    for p in products {
        for (f, s) in product(root, p)? {
            if let State::Whole(l) = s {
                let (format, projection) = (word(&p.format)?, word(&p.projection)?);
                writeln!(
                    out,
                    "| {} | {} | {} | `{}` | {format} | {projection} |",
                    p.id, f.name, l.bytes, l.sha256
                )?;
            }
        }
    }
    Ok(out)
}

fn word(v: &impl Serialize) -> Result<String> {
    let text = serde_json::to_string(v)?;
    Ok(text.replace(['"', '{', '}'], "").replace(':', " "))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::catalog::{Format, Layer, Projection, Tier};

    pub(crate) const fn made_up(files: &'static [File]) -> Product {
        Product {
            id: "test",
            body: "moon",
            layer: Layer::Relief,
            tier: Tier::Small,
            source: "lola",
            version: "1",
            files,
            format: Format::Table,
            projection: Projection::Cylindrical { center: 180.0 },
            resolution_m: None,
            acquired: [None, None],
            published: None,
            coverage: "",
            citation: "",
            note: "",
        }
    }

    const fn file(name: &'static str, bytes: u64, sum: Sum) -> File {
        File {
            name,
            url: "https://example.org/a",
            bytes,
            sum,
        }
    }

    /// Sums of `abc`.
    const MD5: &str = "900150983cd24fb0d6963f7d28e17f72";
    const SHA: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    static FILES: &[File] = &[
        file("a.tab", 3, Sum::Md5(MD5)),
        file("b.tab", 3, Sum::Sha256(SHA)),
        file("c.tab", 3, Sum::Unpublished),
        file("d.tab", 999, Sum::Changing),
    ];

    fn states(root: &Path) -> Vec<State> {
        let all = product(root, &made_up(FILES)).unwrap();
        all.into_iter().map(|(_, s)| s).collect()
    }

    #[test]
    fn damage_is_found_by_size_and_by_sum() {
        let tmp = tempfile::tempdir().unwrap();
        let here = tmp.path().join("test");
        assert_eq!(states(tmp.path()), vec![State::Missing; 4]);
        std::fs::create_dir(&here).unwrap();
        let put = |text: &str| {
            for f in FILES {
                std::fs::write(here.join(f.name), text).unwrap();
            }
        };
        put("abc");
        let good = Loaded {
            bytes: 3,
            sha256: SHA.into(),
        };
        assert_eq!(states(tmp.path()), vec![State::Whole(good); 4]);

        // The same length: only a sum tells, and two files have none yet.
        put("abd");
        let sum = State::Damaged("its checksum does not match");
        let s = states(tmp.path());
        assert_eq!(s[..2], [sum.clone(), sum.clone()]);
        assert!(matches!(s[2..], [State::Whole(_), State::Whole(_)]));

        // With the sums of the first time they do.
        put("abc");
        let all = product(tmp.path(), &made_up(FILES)).unwrap();
        write_sums(&here, &all).unwrap();
        put("abd");
        assert_eq!(states(tmp.path()), vec![sum; 4]);

        put("abcd");
        let size = State::Damaged("its size is wrong");
        assert_eq!(states(tmp.path()), vec![size; 4]);
        assert!(!is_whole(tmp.path(), &made_up(FILES)).unwrap());
    }

    #[test]
    fn a_page_instead_of_a_file_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let ok = |name: &str, text: &[u8]| {
            let p = tmp.path().join(name);
            std::fs::write(&p, text).unwrap();
            looks_right(&p).unwrap()
        };
        assert!(ok("a.IMG", &[0, 1, 2]) && ok("a.tif", b"II*\0....") && ok("a.ZIP", b"PK\x03\x04"));
        assert!(!ok("a.IMG", b"\n<!DOCTYPE HTML><html>") && !ok("a.tab", b"<html>"));
        assert!(!ok("a.tif", b"\x89PNG") && !ok("a.bsp", b"KPL/LSK") && !ok("a.zip", b""));
    }

    #[test]
    fn broken_sums_are_an_error_and_not_a_blessing() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir(tmp.path().join("test")).unwrap();
        std::fs::write(tmp.path().join("test").join(SUMS), "{").unwrap();
        assert!(product(tmp.path(), &made_up(FILES)).is_err());
    }
}
