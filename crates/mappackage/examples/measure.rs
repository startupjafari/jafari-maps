//! Sizes and times for `docs/PACKAGES.md`:
//!
//! `cargo run --release -p mappackage --example measure -- <old dataset> <new dataset> <empty directory>`

use mappackage::{PackOptions, SigningKey, TrustStore, create, install};
use std::path::PathBuf;
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(Into::into).collect();
    let [old, new, dir] = &args[..] else {
        return Err("three directories are needed".into());
    };
    let key = SigningKey::generate(&dir.join("key"))?;
    let mut trust = TrustStore::open(&dir.join("trust"))?;
    trust.add("measure", key.public())?;
    let data = dir.join("data");
    for (name, set, base) in [
        ("old", old, None),
        ("update", new, Some(old.clone())),
        ("new", new, None),
    ] {
        let out = dir.join(format!("{name}.jmp"));
        let t = Instant::now();
        let options = PackOptions { files: None, base };
        let i = create(set, &out, &key, &options, &())?;
        println!(
            "{name}: dataset {:.1} MB, package {:.1} MB, packed in {:.1} s",
            i.unpacked as f64 / 1e6,
            i.bytes as f64 / 1e6,
            t.elapsed().as_secs_f64()
        );
        let t = Instant::now();
        let to = if name == "new" {
            dir.join("data2")
        } else {
            data.clone()
        };
        let done = install(&out, &to, &trust, &())?;
        println!("  installed in {:.1} s", t.elapsed().as_secs_f64());
        if name != "old" {
            geobuild::manifest::verify(&done.path)?;
            std::fs::remove_dir_all(&done.path)?;
        }
    }
    Ok(())
}
