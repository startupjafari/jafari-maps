//! Builds an index: `cargo run --release -p geosearch --example build_index FEATURES OUT`.

use std::sync::atomic::{AtomicU64, Ordering};

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let (Some(features), Some(out)) = (args.next(), args.next()) else {
        anyhow::bail!("usage: build_index FEATURES OUT");
    };
    let file = geoformat::features::FeatureFile::open(features.as_ref())?;
    let meta = file
        .container()
        .section(geoformat::features::TAG_META)
        .map(|m| String::from_utf8_lossy(&m).into_owned())?;
    let start = std::time::Instant::now();
    // The highest memory of the program itself since the line before, without
    // pages of the mapped source.
    static PEAK: AtomicU64 = AtomicU64::new(0);
    std::thread::spawn(|| {
        loop {
            let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
            let line = status.lines().find(|l| l.starts_with("RssAnon:"));
            let kb = line.and_then(|l| l.split_whitespace().nth(1)?.parse().ok());
            PEAK.fetch_max(kb.unwrap_or(0), Ordering::Relaxed);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    });
    let stats = geosearch::build(features.as_ref(), out.as_ref(), &meta, &|stage, _| {
        let mb = PEAK.swap(0, Ordering::Relaxed) / 1024;
        eprintln!(
            "{:7.2} s {mb:5} MB before  {stage}",
            start.elapsed().as_secs_f32()
        );
    })?;
    println!("{}", serde_json::to_string_pretty(&stats)?);
    println!("{:.2} s", start.elapsed().as_secs_f32());
    let index = geoformat::Container::open(out.as_ref(), geoformat::FileKind::Search)?;
    for (tag, bytes) in index.sections() {
        println!("{} {bytes}", String::from_utf8_lossy(&tag));
    }
    Ok(())
}
