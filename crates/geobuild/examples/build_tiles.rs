//! `cargo run --release -p geobuild --example build_tiles -- FEATURES OUT [WORLD]`
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let last = std::sync::Mutex::new(String::new());
    let opts = geobuild::TileOptions {
        world: a.get(3).map(Into::into),
        ..Default::default()
    };
    let stats = geobuild::build_tiles(a[1].as_ref(), a[2].as_ref(), &opts, &|step, f| {
        let mut l = last.lock().unwrap();
        if *l != step {
            eprintln!("{:5.1}% {step}", f * 100.0);
            *l = step.into();
        }
    })?;
    println!("zoom    tiles       bytes  average    largest  features  tile");
    for z in &stats.zooms {
        println!(
            "{:>4} {:>8} {:>11} {:>8} {:>10} {:>9}  {}",
            z.zoom,
            z.tiles,
            z.bytes,
            z.bytes / z.tiles,
            z.max_bytes,
            z.features,
            z.max_tile
        );
    }
    println!(
        "{} bytes, {:.1} s, peak {} MB",
        stats.bytes,
        stats.seconds,
        stats.peak_memory.unwrap_or(0) >> 20
    );
    Ok(())
}
