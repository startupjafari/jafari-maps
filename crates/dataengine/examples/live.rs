//! Asks every source that needs no key once, over the real network, then takes
//! the result to an air-gapped engine as layer files.
//!
//! `cargo run --release -p dataengine --example live -- <empty directory> [id…] [west,south,east,north]`
//!
//! With names only those sources, also the large ones that are off at first;
//! with a box one source for a part of the world.

use dataengine::{Engine, Mode, Options, RunState, Secrets, net::Policy};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

/// There are no keys here.
struct NoKeys;

impl Secrets for NoKeys {
    fn seal(&self, _: &[u8]) -> anyhow::Result<Vec<u8>> {
        anyhow::bail!("no keys in this example")
    }
    fn open(&self, _: &[u8]) -> anyhow::Result<zeroize::Zeroizing<Vec<u8>>> {
        anyhow::bail!("no keys in this example")
    }
}

fn open(dir: &Path, mode: Mode) -> anyhow::Result<Engine> {
    Ok(Engine::open(Options {
        dir: dir.into(),
        mode,
        net: Policy::default(),
        secrets: Arc::new(NoKeys),
        geocoder: None,
        keep: 10,
    })?)
}

/// The most memory this process ever had, kB; Linux only.
fn peak() -> u64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = s.lines().find_map(|l| l.strip_prefix("VmHWM:"));
    line.and_then(|l| l.split_whitespace().next()?.parse().ok())
        .unwrap_or(0)
}

fn main() -> anyhow::Result<()> {
    let dir = PathBuf::from(
        std::env::args()
            .nth(1)
            .ok_or(anyhow::anyhow!("directory?"))?,
    );
    std::fs::create_dir_all(&dir)?;
    let engine = open(&dir.join("online"), Mode::Online)?;
    let mut files = Vec::new();
    let mut names: Vec<String> = std::env::args().skip(2).collect();
    // The same source for a part of the world.
    if let [id, b] = &names[..]
        && b.contains(',')
    {
        let b: Vec<f64> = b.split(',').map(str::parse).collect::<Result<_, _>>()?;
        let mut d = engine.source(id)?.definition;
        d.id = format!("{id}-part");
        d.bbox = b.try_into().map_err(|_| anyhow::anyhow!("a box?"))?;
        names = vec![d.id.clone()];
        engine.add(d)?;
    }
    let wanted = |s: &dataengine::SourceState| match &names[..] {
        [] => s.enabled,
        names => names.contains(&s.definition.id),
    };
    for s in engine.sources()?.into_iter().filter(wanted) {
        let id = s.definition.id;
        let start = Instant::now();
        let r = match engine.sync(&id, "manual") {
            Ok(r) => r,
            Err(e) => {
                println!("{id}: {e}");
                continue;
            }
        };
        let after = engine.source(&id)?;
        println!(
            "{id}: {:?} {} in {:.1} s, {} bytes, {} read, dropped {:?}, {} objects {:?}, observed {:?}, {} on disk, {:?}, memory at most {} MB",
            r.state,
            r.error.unwrap_or_default(),
            start.elapsed().as_secs_f64(),
            r.bytes,
            r.read,
            r.dropped,
            after.current.as_ref().map_or(0, |v| v.objects),
            after.by_category,
            after.current.and_then(|v| v.observed),
            after.bytes_on_disk,
            after.status,
            peak() / 1024,
        );
        if r.state == RunState::Done {
            let file = dir.join(format!("{id}.jsonl"));
            engine.export_layer(&id, None, None, &file)?;
            files.push(file);
        }
    }
    let closed = open(&dir.join("closed"), Mode::AirGapped)?;
    let start = Instant::now();
    let runs = closed.import_layers(&files, false)?;
    let objects: u64 = runs.iter().map(|r| r.added).sum();
    println!(
        "air-gapped: {} layers, {objects} objects in {:.2} s",
        runs.len(),
        start.elapsed().as_secs_f64()
    );
    Ok(())
}
