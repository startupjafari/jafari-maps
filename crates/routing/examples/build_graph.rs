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
                    "{:7.1} s  {percent:3} %  {stage}",
                    start.elapsed().as_secs_f64()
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
