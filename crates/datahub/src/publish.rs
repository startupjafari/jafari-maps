//! Writes and checks the files of a repository.

use crate::repo::{self, CATALOG, Catalog, Entry, PACKAGES, SCHEMA, SIGNATURE, Signed};
use anyhow::{Context, Result, bail, ensure};
use clitext::tr;
use mappackage::{PackageInfo, SigningKey, TrustStore};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

pub fn hash(path: &Path) -> Result<String> {
    let mut h = blake3::Hasher::new();
    std::io::copy(&mut File::open(path)?, &mut h)?;
    Ok(h.finalize().to_hex().to_string())
}

/// The packages of a directory: name, description, path. Other files are
/// skipped, a broken package is an error.
pub fn packages(dir: &Path) -> Result<Vec<(String, PackageInfo, PathBuf)>> {
    let mut out = Vec::new();
    if !dir.exists() {
        return Ok(out);
    }
    for e in fs::read_dir(dir).with_context(|| dir.display().to_string())? {
        let path = e?.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with('.') || path.extension().is_none_or(|x| x != "jmp") {
            continue;
        }
        let i = mappackage::inspect(&path, &TrustStore::default())
            .with_context(|| path.display().to_string())?;
        out.push((name.to_owned(), i, path));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

fn packed(i: &PackageInfo) -> &str {
    i.packed.as_deref().unwrap_or(&i.created)
}

/// The versions to keep: the `keep` newest of every series.
fn newest(list: &[(String, PackageInfo, PathBuf)], keep: usize) -> BTreeSet<String> {
    let mut series: BTreeMap<(bool, &str), BTreeMap<&str, &str>> = BTreeMap::new();
    for (_, i, _) in list {
        let layers = i.kind == mappackage::PackageKind::Layers;
        let versions = series.entry((layers, &i.dataset)).or_default();
        let t = versions.entry(&i.version).or_default();
        *t = (*t).max(packed(i));
    }
    let mut kept = BTreeSet::new();
    for ((layers, id), versions) in &series {
        let mut v: Vec<(&str, &str)> = versions.iter().map(|(v, t)| (*t, *v)).collect();
        v.sort_unstable();
        for (_, version) in v.iter().rev().take(keep) {
            kept.insert(format!("{layers}/{id}/{version}"));
        }
    }
    let key = |i: &PackageInfo| {
        let layers = i.kind == mappackage::PackageKind::Layers;
        format!("{layers}/{}/{}", i.dataset, i.version)
    };
    list.iter()
        .filter(|(_, i, _)| kept.contains(&key(i)))
        .map(|(n, _, _)| n.clone())
        .collect()
}

fn replace(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path.parent().context("no parent directory")?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(bytes)?;
    tmp.as_file()
        .set_permissions(fs::Permissions::from_mode(0o644))?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(())
}

/// Puts the packages of `from` into the repository `to` and signs a new
/// catalogue. Of every map and series the `keep` newest versions stay; older
/// ones disappear from the catalogue now, their files with the next issue, so
/// that a download that has begun can end. `from` is cleaned the same way.
pub fn publish(from: &Path, to: &Path, key: &SigningKey, keep: usize) -> Result<Catalog> {
    ensure!(
        keep >= 1,
        tr!(kk: "кемінде бір нұсқа сақталуы керек", ru: "нужно хранить хотя бы одну версию",
            en: "at least one version has to be kept")
    );
    let store = to.join(PACKAGES);
    fs::create_dir_all(&store).with_context(|| store.display().to_string())?;
    let ours = key.public().fingerprint();
    let old = fs::read(to.join(CATALOG))
        .ok()
        .and_then(|t| serde_json::from_slice::<Catalog>(&t).ok());
    let issued = geobuild::manifest::now();
    if let Some(old) = &old {
        let last = &old.issued;
        ensure!(
            *last <= issued,
            tr!(
                kk: "сағат қате: соңғы каталог {last} уақытында шыққан, ал қазір {issued}",
                ru: "часы идут неверно: прошлый каталог выпущен {last}, а сейчас {issued}",
                en: "the clock is wrong: the last catalogue was issued at {last}, now it is {issued}")
        );
    }

    let mut list = packages(&store)?;
    for (name, i, path) in packages(from)? {
        let signer = &i.signer;
        ensure!(
            *signer == ours,
            tr!(kk: "{name} басқа кілтпен қол қойылған: {signer}", ru: "{name} подписан другим ключом: {signer}",
                en: "{name} is signed with another key: {signer}")
        );
        match list.iter().find(|(n, _, _)| *n == name) {
            Some((_, have, _)) if have.id == i.id => {}
            Some(_) => bail!(tr!(
                kk: "басқа {name} жарияланып қойған", ru: "уже опубликован другой {name}",
                en: "another {name} is published already")),
            None => list.push((name, i, path)),
        }
    }
    // Before the key was changed; servers would refuse them one by one.
    list.retain(|(name, i, _)| {
        let ok = i.signer == ours;
        if !ok {
            tracing::warn!(name, "signed with another key: it is left out");
        }
        ok
    });
    let kept = newest(&list, keep);
    let mut entries = Vec::new();
    for (name, i, path) in &list {
        if !kept.contains(name) {
            continue;
        }
        let place = store.join(name);
        if *path != place {
            let tmp = store.join(format!(".{name}.new"));
            let _ = fs::remove_file(&tmp);
            // Packages never change, so both directories may share them.
            if fs::hard_link(path, &tmp).is_err() {
                fs::copy(path, &tmp).with_context(|| tmp.display().to_string())?;
                File::open(&tmp)?.sync_all()?;
            }
            fs::rename(&tmp, &place)?;
        }
        entries.push(Entry::new(name, hash(&place)?, i.clone()));
    }
    let catalog = Catalog {
        schema: SCHEMA,
        issued,
        packages: entries,
    };
    let mut text = serde_json::to_vec_pretty(&catalog)?;
    text.push(b'\n');
    let signature = key.sign_text(&text)?;
    // As a server will do it.
    let tmp = tempfile::tempdir()?;
    let mut trust = TrustStore::open(tmp.path())?;
    trust.add("hub", key.public())?;
    repo::check(&text, &signature, &trust, None)?;
    replace(&to.join(CATALOG), &text)?;
    replace(&to.join(SIGNATURE), &signature)?;

    let before: BTreeSet<&str> = old
        .iter()
        .flat_map(|c| &c.packages)
        .map(|e| e.file.as_str())
        .collect();
    for (name, i, _) in &list {
        if kept.contains(name) || i.signer != ours {
            continue;
        }
        if !before.contains(name.as_str()) {
            let _ = fs::remove_file(store.join(name));
        }
        let _ = fs::remove_file(from.join(name));
    }
    Ok(catalog)
}

/// Checks a whole repository on the disk: the catalogue, the hash of every
/// package, and that each says the same as the catalogue does.
pub fn verify(dir: &Path, trust: &TrustStore) -> Result<Signed> {
    let read = |n: &str| fs::read(dir.join(n)).with_context(|| dir.join(n).display().to_string());
    let signed = repo::check(&read(CATALOG)?, &read(SIGNATURE)?, trust, None)?;
    for e in &signed.catalog.packages {
        let path = dir.join(PACKAGES).join(&e.file);
        let i = mappackage::inspect(&path, trust).with_context(|| e.file.clone())?;
        let (file, signer) = (&e.file, &i.signer);
        ensure!(
            i.trusted_by.is_some(),
            tr!(kk: "{file} белгісіз кілтпен қол қойылған: {signer}", ru: "{file} подписан неизвестным ключом {signer}",
                en: "{file} is signed with an unknown key {signer}")
        );
        ensure!(
            *e == Entry::new(&e.file, hash(&path)?, i),
            tr!(kk: "{file} каталогтағы файл емес", ru: "{file} — не тот файл, что в каталоге",
                en: "{file} is not the file of the catalogue")
        );
    }
    Ok(signed)
}
