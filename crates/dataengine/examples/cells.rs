//! Measures the packed cells of a population: taking a file in, the sums of
//! boxes, a file of a package and back.
//!
//! `cargo run --release -p dataengine --example cells -- <directory> <source> <file.gpkg[.gz]>`

use dataengine::{Engine, Mode, Options, Query, Secrets, net::Policy};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

struct NoKeys;

impl Secrets for NoKeys {
    fn seal(&self, _: &[u8]) -> anyhow::Result<Vec<u8>> {
        anyhow::bail!("no keys in this example")
    }
    fn open(&self, _: &[u8]) -> anyhow::Result<zeroize::Zeroizing<Vec<u8>>> {
        anyhow::bail!("no keys in this example")
    }
}

/// MB now and at most; Linux only.
fn memory() -> String {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let of = |name: &str| {
        let line = s.lines().find_map(|l| l.strip_prefix(name));
        let kb = line.and_then(|l| l.split_whitespace().next()?.parse::<u64>().ok());
        kb.unwrap_or(0) / 1024
    };
    format!("{} MB now, {} at most", of("VmRSS:"), of("VmHWM:"))
}

fn open(dir: &Path) -> anyhow::Result<Engine> {
    Ok(Engine::open(Options {
        dir: dir.into(),
        mode: Mode::AirGapped,
        net: Policy::default(),
        secrets: Arc::new(NoKeys),
        geocoder: None,
        keep: 3,
    })?)
}

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let mut next = || {
        let usage = "usage: <directory> <source> <file.gpkg[.gz]>";
        args.next().ok_or_else(|| anyhow::anyhow!(usage))
    };
    let (dir, id, file) = (next()?, next()?, next()?);
    let dir = Path::new(&dir);
    let engine = open(&dir.join("engine"))?;
    let start = Instant::now();
    let r = engine.import_cells(&id, file.as_ref(), &mut || true)?;
    println!(
        "{:?} {:?}: {} read, dropped {:?}, {} blocks, {:.1} s, {}",
        r.state,
        r.error,
        r.read,
        r.dropped,
        r.added,
        start.elapsed().as_secs_f64(),
        memory()
    );
    drop(engine);

    let engine = open(&dir.join("engine"))?;
    let start = Instant::now();
    let all = engine
        .cells(&id)?
        .ok_or_else(|| anyhow::anyhow!("nothing"))?;
    let o = &all.overview;
    println!(
        "sums in {:.0} ms, {}",
        start.elapsed().as_secs_f64() * 1e3,
        memory()
    );
    for r in 0..=dataengine::cells::TOP {
        let people: f64 = o.level(r).iter().map(|s| s.people).sum();
        println!(
            "resolution {r}: {} cells, {people} people",
            o.level(r).len()
        );
    }
    let s = engine.source(&id)?;
    println!(
        "{} cells, {:?}, {} bytes on disk",
        o.cells, o.by, s.bytes_on_disk
    );
    let start = Instant::now();
    let (mut n, mut people) = (0, 0.0);
    for b in o.level(dataengine::cells::BLOCK) {
        let cells = all.block(b.cell)?;
        n += cells.len();
        people += cells.iter().map(|c| c.1).sum::<f64>();
    }
    println!(
        "all blocks: {n} cells, {people} people, {:.0} ms",
        start.elapsed().as_secs_f64() * 1e3
    );

    for (name, bbox) in [
        ("world", [-180.0, -85.0, 180.0, 85.0]),
        ("country", [46.0, 40.0, 88.0, 56.0]),
        ("city", [76.6, 43.0, 77.2, 43.5]),
        ("Fiji", [176.0, -19.0, 180.0, -16.0]),
    ] {
        let q = Query {
            bbox: Some(bbox),
            limit: 1000,
            ..Query::default()
        };
        let start = Instant::now();
        let (objects, _) = engine.query(&id, &q)?;
        let ms = start.elapsed().as_secs_f64() * 1e3;
        let first = objects.first().map(|o| (&o.id, &o.props, &o.category));
        println!(
            "{name}: {} outlines in {ms:.0} ms, {first:?}",
            objects.len()
        );
    }

    let layer = dir.join("layer.ndjson");
    let start = Instant::now();
    engine.export_layer(&id, None, None, &layer)?;
    let bytes = std::fs::metadata(&layer)?.len();
    println!(
        "layer file: {bytes} bytes, {:.1} s",
        start.elapsed().as_secs_f64()
    );
    let other = open(&dir.join("other"))?;
    let start = Instant::now();
    let runs = other.import_layers(&[layer], false)?;
    println!(
        "installed: {:?}, {:.1} s, {}",
        runs[0].state,
        start.elapsed().as_secs_f64(),
        memory()
    );
    let same = other.versions(&id)?[0].objects == engine.versions(&id)?[0].objects;
    println!("as many cells: {same}");
    Ok(())
}
