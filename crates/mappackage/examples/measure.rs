//! Sizes, times and memory for `docs/PACKAGES.md`:
//!
//! `cargo run --release -p mappackage --example measure -- <old dataset> <new dataset> <empty directory> [files]`
//!
//! `files` as in `jmaps package create --files`: `features.jgf,search.jgf`.

use mappackage::{PackOptions, SigningKey, TrustStore, create, install};
use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

/// Every step is a process of its own, so that its memory can be seen.
fn step(args: &[&str], dir: &Path) -> Result<(), Box<dyn Error>> {
    let t = Instant::now();
    let what = match *args {
        ["create", set, base, plain, files, name] => {
            let options = PackOptions {
                files: (!files.is_empty()).then(|| files.split(',').map(str::to_owned).collect()),
                base: (!base.is_empty()).then(|| base.into()),
                plain: plain == "plain",
            };
            let key = SigningKey::load(&dir.join("key"))?;
            let i = create(set.as_ref(), &dir.join(name), &key, &options, &())?;
            format!(
                "{name}: dataset {:.1} MB, package {:.1} MB, packed",
                i.unpacked as f64 / 1e6,
                i.bytes as f64 / 1e6
            )
        }
        ["install", name, data, _] => {
            let trust = TrustStore::open(&dir.join("trust"))?;
            install(&dir.join(name), &dir.join(data), &trust, &())?;
            "  installed".into()
        }
        _ => return Err("unknown step".into()),
    };
    let seconds = t.elapsed().as_secs_f64();
    let status = std::fs::read_to_string("/proc/self/status")?;
    let peak = status.lines().find_map(|l| l.strip_prefix("VmHWM:"));
    println!(
        "{what} in {seconds:.1} s, memory {}",
        peak.unwrap_or("?").trim()
    );
    if let ["install", _, data, "check"] = *args {
        let region = std::fs::read_dir(dir.join(data).join("datasets"))?;
        let region = region.last().ok_or("no dataset")??.path();
        for v in std::fs::read_dir(region)? {
            geobuild::manifest::verify(&v?.path())?;
        }
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    if let ["step", dir, rest @ ..] = &args[..] {
        return step(rest, dir.as_ref());
    }
    let (old, new, dir, files) = match args[..] {
        [old, new, dir] => (old, new, dir, ""),
        [old, new, dir, files] => (old, new, dir, files),
        _ => return Err("three directories are needed".into()),
    };
    let at = PathBuf::from(dir);
    let key = SigningKey::generate(&at.join("key"))?;
    TrustStore::open(&at.join("trust"))?.add("measure", key.public())?;
    let run = |args: &[&str]| -> Result<(), Box<dyn Error>> {
        let mut c = Command::new(std::env::current_exe()?);
        let done = c.args(["step", dir]).args(args).status()?;
        done.success().then_some(()).ok_or("the step failed".into())
    };
    for (name, set, base, plain) in [
        ("old", old, "", ""),
        ("update", new, old, ""),
        ("plain-update", new, old, "plain"),
        ("new", new, "", ""),
    ] {
        run(&["create", set, base, plain, files, name])?;
        let data = if name == "new" { "data2" } else { "data" };
        run(&[
            "install",
            name,
            data,
            if name == "old" { "" } else { "check" },
        ])?;
        if name.ends_with("update") {
            // The next one brings the same version.
            for region in std::fs::read_dir(at.join("data/datasets"))? {
                let version = Path::new(new).file_name().ok_or("name of the version")?;
                std::fs::remove_dir_all(region?.path().join(version))?;
            }
        }
    }
    Ok(())
}
