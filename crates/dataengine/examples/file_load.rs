//! Measures a large file of one source: taking it in, asking for a window,
//! memory.
//!
//! `cargo run --release -p dataengine --example file_load -- <empty directory> <file.geojson>`

use dataengine::{Engine, Mode, Options, Query, Secrets, definition::Format, net::Policy};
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

/// kB now and at most; Linux only.
fn memory() -> [u64; 2] {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    ["VmRSS:", "VmHWM:"].map(|name| {
        let line = s.lines().find_map(|l| l.strip_prefix(name));
        line.and_then(|l| l.split_whitespace().next()?.parse().ok())
            .unwrap_or(0)
    })
}

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let usage = || anyhow::anyhow!("usage: <empty directory> <file.geojson>");
    let dir = args.next().ok_or_else(usage)?;
    let file = args.next().ok_or_else(usage)?;
    let engine = Engine::open(Options {
        dir: dir.into(),
        mode: Mode::AirGapped,
        net: Policy::default(),
        secrets: Arc::new(NoKeys),
        geocoder: None,
        keep: 3,
    })?;
    engine.add(serde_json::from_value(serde_json::json!({
        "id": "measured", "names": {"en": "Measured"}, "readiness": "ready",
        "license": {"id": "LicenseRef-none", "attribution": "artificial",
            "url": "https://example.org/", "store": true},
        "group": "other", "theme": "measured", "color": "#336699", "icon": "dot",
        "shape": "area", "kind": "reference", "bbox": [-180.0, -90.0, 180.0, 90.0],
        "request": {"format": "geojson"},
        "schedule": {"every": "365d", "fresh_for": "365d", "at_least": "1h"},
        "mapping": {"id": "id", "name": {"en": "properties.name"},
            "props": [{"id": "value", "path": "properties.value", "names": {"en": "Value"}}]},
    }))?)?;
    for again in ["first", "same again"] {
        let start = Instant::now();
        let r = engine.import_file("measured", Format::Geojson, file.as_ref())?;
        println!(
            "{again}: {:?} {:?}, {} read, dropped {:?}, {:.1} s, memory kB {:?}",
            r.state,
            r.error,
            r.read,
            r.dropped,
            start.elapsed().as_secs_f64(),
            memory()
        );
    }
    println!("{} bytes on disk", engine.source("measured")?.bytes_on_disk);
    for (name, bbox) in [
        ("world", [-180.0, -85.0, 180.0, 85.0]),
        ("country", [46.0, 40.0, 88.0, 56.0]),
        ("city", [76.6, 43.0, 77.2, 43.5]),
    ] {
        let q = Query {
            bbox: Some(bbox),
            limit: 50_000,
            ..Query::default()
        };
        let start = Instant::now();
        let (objects, total) = engine.query("measured", &q)?;
        let read = start.elapsed().as_secs_f64() * 1000.0;
        let start = Instant::now();
        let places = engine.places("measured", &q)?;
        let found = start.elapsed().as_secs_f64() * 1000.0;
        println!(
            "{name}: {} of {total} objects in {read:.0} ms, {} places in {found:.0} ms, memory kB {:?}",
            objects.len(),
            places.len(),
            memory()
        );
    }
    Ok(())
}
