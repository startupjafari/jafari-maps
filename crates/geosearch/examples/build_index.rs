//! Builds an index: `cargo run --release -p geosearch --example build_index FEATURES OUT`.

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
    let stats = geosearch::build(features.as_ref(), out.as_ref(), &meta, &|stage, _| {
        eprintln!("{:7.2} s  {stage}", start.elapsed().as_secs_f32());
    })?;
    println!("{}", serde_json::to_string_pretty(&stats)?);
    println!("{:.2} s", start.elapsed().as_secs_f32());
    let index = geoformat::Container::open(out.as_ref(), geoformat::FileKind::Search)?;
    for (tag, bytes) in index.sections() {
        println!("{} {bytes}", String::from_utf8_lossy(&tag));
    }
    Ok(())
}
