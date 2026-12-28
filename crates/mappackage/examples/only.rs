//! A dataset of one file, to measure how well that file is updated:
//! `cargo run --release -p mappackage --example only -- <dataset for the manifest> <file> <new directory> <version>`

use std::path::Path;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [set, file, dir, version] = &args[..] else {
        anyhow::bail!("four arguments are needed");
    };
    let (file, dir) = (Path::new(file), Path::new(dir));
    let name = "graph.jgf";
    let mut m = geobuild::manifest::read(Path::new(set))?;
    m.version.clone_from(version);
    m.files.clear();
    std::fs::create_dir_all(dir)?;
    if std::fs::hard_link(file, dir.join(name)).is_err() {
        std::fs::copy(file, dir.join(name))?;
    }
    geobuild::manifest::add_files(&mut m, dir, &[name])?;
    geobuild::manifest::write(dir, &m)
}
