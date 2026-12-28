//! Builds the whole dataset of a downloaded region with its manifest:
//! `cargo run --release -p geobuild --example build_dataset -- DATA REGION VERSION`.
use geobuild::manifest::{self, Manifest, SourceRecord};
use geosource::{fetch, pbf::PbfFile, registry};
use std::path::PathBuf;

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let (data, region, version) = (PathBuf::from(&a[1]), &a[2], &a[3]);
    let known = registry::region(region).expect("a region from the registry");
    let pbf = data.join(format!(
        "sources/osm/{region}/{version}/{region}-{version}.osm.pbf"
    ));
    let earth = fetch::plan_natural_earth();
    let dir = data.join("datasets").join(region).join(version);
    std::fs::create_dir_all(&dir)?;

    let last = std::sync::Mutex::new(String::new());
    let progress = |step: &str, f: f32| {
        let mut l = last.lock().unwrap();
        if *l != step {
            eprintln!("{:5.1}% {step}", f * 100.0);
            *l = step.into();
        }
    };
    let header = PbfFile::open(&pbf)?.header;
    let mut m = Manifest {
        schema: manifest::SCHEMA,
        id: region.clone(),
        version: version.clone(),
        body: None,
        names: ["kk", "ru", "en"]
            .into_iter()
            .zip(known.names)
            .map(|(l, n)| (l.into(), n.into()))
            .collect(),
        bbox: [0.0; 4],
        min_zoom: 0,
        max_zoom: 14,
        created: manifest::now(),
        sources: vec![SourceRecord::new(&registry::OSM, version, Some(&header))],
        files: Default::default(),
    };
    let features = dir.join("features.jgf");
    let stats = geobuild::build_features(&pbf, &features, &m.meta(), &progress)?;
    println!("{}", serde_json::to_string_pretty(&stats)?);
    m.bbox = manifest::data_bbox(&features)?;
    m.sources
        .push(SourceRecord::new(earth.source, &earth.version, None));

    let tmp = tempfile::tempdir_in(&dir)?;
    let world = tmp.path().join("world.jgf");
    geobuild::world::build(&earth.dir(&data), &world, &m.meta(), &progress)?;
    let opts = geobuild::TileOptions {
        max_zoom: m.max_zoom,
        world: Some(world),
        meta: m.meta(),
        ..Default::default()
    };
    let stats = geobuild::build_tiles(&features, &dir.join("tiles.jgf"), &opts, &progress)?;
    println!("{}", serde_json::to_string_pretty(&stats)?);

    // Files of other builders stay listed.
    if let Ok(old) = manifest::read(&dir) {
        m.files = old.files;
    }
    manifest::add_files(&mut m, &dir, &["features.jgf", "tiles.jgf"])?;
    manifest::write(&dir, &m)?;
    if let Some(parent) = dir.parent() {
        manifest::set_current(parent, version)?;
    }
    Ok(())
}
