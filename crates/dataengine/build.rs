//! Puts every `sources/*.toml` into the program: a new file needs no list.

use std::fmt::Write;
use std::path::PathBuf;

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=sources");
    let env = |name: &str| PathBuf::from(std::env::var_os(name).expect("set by cargo"));
    let mut files: Vec<PathBuf> = std::fs::read_dir(env("CARGO_MANIFEST_DIR").join("sources"))?
        .map(|e| e.map(|e| e.path()))
        .collect::<Result<_, _>>()?;
    files.retain(|p| p.extension().is_some_and(|e| e == "toml"));
    files.sort();
    let mut out = String::from("&[\n");
    for f in files {
        println!("cargo:rerun-if-changed={}", f.display());
        let name = f.file_stem().unwrap_or_default().to_string_lossy();
        let path = f.to_string_lossy();
        writeln!(out, "({name:?}, include_str!({path:?})),").expect("a string");
    }
    out.push(']');
    std::fs::write(env("OUT_DIR").join("sources.rs"), out)
}
