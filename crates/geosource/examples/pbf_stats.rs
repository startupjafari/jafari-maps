//! Counts elements of a PBF file: `cargo run --release --example pbf_stats FILE`.
use geosource::pbf::{PbfFile, Want};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("usage: pbf_stats FILE")?;
    let t = std::time::Instant::now();
    let f = PbfFile::open(path.as_ref())?;
    let n = f.map_reduce(
        Want::ALL,
        || [0u64; 4],
        |mut a, b| {
            a[0] += b.nodes.len() as u64;
            a[1] += b.ways.len() as u64;
            a[2] += b.relations.len() as u64;
            a[3] += b
                .ways
                .iter()
                .filter(|w| b.way_tags(w).get("highway").is_some())
                .count() as u64;
            a
        },
        |a, b| std::array::from_fn(|i| a[i] + b[i]),
    )?;
    println!(
        "{:?}\nnodes {} ways {} relations {} highways {}\n{:?}",
        f.header,
        n[0],
        n[1],
        n[2],
        n[3],
        t.elapsed()
    );
    Ok(())
}
