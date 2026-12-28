//! Files of the archives that came by hand: the way into a closed network.

use crate::catalog::Product;
use crate::check::{self, State};
use anyhow::{Context, Result, bail, ensure};
use std::path::{Path, PathBuf};

/// Puts files of a product where [`crate::fetch`] would have put them. They
/// are known by their names. Nothing changes unless all of them are what the
/// catalog says; the other files of the product may come later.
pub fn bring(root: &Path, product: &Product, files: &[PathBuf]) -> Result<()> {
    let known = |path: &PathBuf| {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let file = product.files.iter().find(|f| f.name == name);
        file.with_context(|| {
            let all: Vec<&str> = product.files.iter().map(|f| f.name).collect();
            format!("{name:?} is not one of {}", all.join(", "))
        })
    };
    let wanted = files.iter().map(known).collect::<Result<Vec<_>>>()?;
    std::fs::create_dir_all(root).with_context(|| root.display().to_string())?;
    let room = tempfile::Builder::new()
        .prefix(".import-")
        .tempdir_in(root)?;
    std::fs::create_dir(check::dir(room.path(), product))?;
    for (from, f) in files.iter().zip(&wanted) {
        ensure!(from.is_file(), "{}: not a file", from.display());
        std::fs::copy(from, check::path(room.path(), product, f))
            .with_context(|| from.display().to_string())?;
    }
    for (f, state) in check::product(room.path(), product)? {
        if let State::Damaged(why) = state {
            bail!("{}: {why}", f.name);
        }
    }
    let dir = check::dir(root, product);
    std::fs::create_dir_all(&dir)?;
    // The old sums are of the old files.
    check::forget_sums(&dir)?;
    for f in wanted {
        std::fs::rename(
            check::path(room.path(), product, f),
            check::path(root, product, f),
        )?;
    }
    let all = check::product(root, product)?;
    if all.iter().all(|(_, s)| matches!(s, State::Whole(_))) {
        check::write_sums(&dir, &all)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{self, File, Sum};

    #[test]
    fn only_files_of_the_catalog_come_in() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("sources");
        // One file comes, the other one never does.
        let file = |name, bytes| File {
            name,
            url: "https://example.org/",
            bytes,
            sum: Sum::Unpublished,
        };
        let p = &Product {
            files: Box::leak(Box::new([file("A.LBL", 100), file("A.IMG", 7)])),
            ..*catalog::product("lola-ldem-16").unwrap()
        };
        let label = &p.files[0];
        let (good, bad) = (dir.path().join(label.name), dir.path().join("other"));
        std::fs::write(&good, [b' '; 100]).unwrap();
        std::fs::write(&bad, "x").unwrap();
        assert!(bring(&root, p, &[bad]).is_err());
        bring(&root, p, std::slice::from_ref(&good)).unwrap();
        assert!(!check::is_whole(&root, p).unwrap());
        // A file of another length replaces nothing.
        std::fs::write(&good, "short").unwrap();
        assert!(bring(&root, p, &[good]).is_err());
        let here = check::path(&root, p, label).metadata().unwrap().len();
        assert_eq!(here, label.bytes);
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
    }
}
