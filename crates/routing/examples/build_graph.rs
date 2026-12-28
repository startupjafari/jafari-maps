//! `cargo run --release -p routing --example build_graph -- FILE.osm.pbf graph.jgf [META.json|-] [terrain.jgf]`
use std::sync::Mutex;

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let (Some(pbf), Some(out)) = (args.next(), args.next()) else {
        anyhow::bail!("usage: build_graph FILE.osm.pbf graph.jgf [META.json|-] [terrain.jgf]");
    };
    let meta = match args.next() {
        Some(p) if p != "-" => std::fs::read_to_string(p)?,
        _ => serde_json::json!({ "pbf": pbf, "license": "ODbL-1.0",
            "attribution": "© OpenStreetMap contributors" })
        .to_string(),
    };
    let terrain = args.next().map(std::path::PathBuf::from);
    // Memory of the program itself; pages of the mapped source do not count.
    let peak = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let seen = peak.clone();
    std::thread::spawn(move || {
        loop {
            let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
            let line = status.lines().find(|l| l.starts_with("RssAnon:"));
            let kb = line.and_then(|l| l.split_whitespace().nth(1)?.parse().ok());
            seen.fetch_max(kb.unwrap_or(0), std::sync::atomic::Ordering::Relaxed);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    });
    let start = std::time::Instant::now();
    let last = Mutex::new((String::new(), 0));
    let stats = routing::build(
        pbf.as_ref(),
        terrain.as_deref(),
        out.as_ref(),
        &meta,
        &|stage, f| {
            let mut l = last.lock().unwrap_or_else(|e| e.into_inner());
            let percent = (f * 100.0) as i32;
            if l.0 != stage || percent >= l.1 + 5 {
                eprintln!(
                    "{:7.1} s  {percent:3} %  {:6} MB  {stage}",
                    start.elapsed().as_secs_f64(),
                    peak.swap(0, std::sync::atomic::Ordering::Relaxed) / 1024
                );
                *l = (stage.to_owned(), percent);
            }
        },
    )?;
    println!("{}", serde_json::to_string_pretty(&stats)?);
    for (tag, bytes) in routing::Router::open(out.as_ref())?.sections() {
        println!("{tag} {bytes}");
    }
    Ok(())
}
