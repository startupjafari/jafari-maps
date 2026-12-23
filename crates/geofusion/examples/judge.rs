//! Lists matched and added places for judging the rules by eye:
//! `judge <data> <region> <osm.jgf>` prints tab-separated lines.

use geosource::registry;
use std::collections::HashMap;
use std::path::Path;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [data, region, osm] = args.as_slice() else {
        anyhow::bail!("usage: judge <data> <region> <osm.jgf>");
    };
    let region = registry::region(region).expect("a known region");
    let quiet = |_: &str, _: f32| {};
    let data = Path::new(data);
    let mut inputs = Vec::new();
    for source in [&registry::OVERTURE, &registry::OPENADDRESSES] {
        if let Some((v, dir)) = geosource::fetch::downloaded(data, source, region.id) {
            inputs.push(geofusion::sources::normalise(
                data, source, region, &v, &dir, &quiet,
            )?);
        }
    }
    let tmp = tempfile::tempdir()?;
    let out = tmp.path().join("out.jgf");
    let mut pairs = Vec::new();
    let report = geofusion::fuse_with(
        Path::new(osm),
        &inputs,
        &out,
        "{}",
        &quiet,
        Some(&mut pairs),
    )?;
    eprintln!("{}", serde_json::to_string_pretty(&report)?);
    let file = geoformat::features::FeatureFile::open(&out)?;
    let mut names = HashMap::new();
    let wanted: std::collections::HashSet<_> = pairs.iter().map(|p| (p.osm, p.osm_class)).collect();
    let class = |c: geocore::Class| c.info().map_or("?", |i| i.name);
    for i in 0..file.block_count()? {
        for f in file.block(i)? {
            if wanted.contains(&(f.id, f.class)) {
                names.insert(
                    (f.id, f.class),
                    f.attrs.get("name").unwrap_or("").to_owned(),
                );
            }
            let place = f.class.layer() == Some(geocore::Layer::Poi);
            if let (true, None, Some(n)) = (place, f.attrs.get("source"), f.attrs.get("name")) {
                let c = f.geometry.bbox().center();
                println!(
                    "osm\t{}\t{n}\t{:.5},{:.5}",
                    class(f.class),
                    c.lat_deg(),
                    c.lon_deg()
                );
            }
            if f.attrs.get("source").is_some() {
                let g = |k| f.attrs.get(k).unwrap_or("");
                let c = f.geometry.bbox().center();
                println!(
                    "added\t{}\t{}\t{}\t{}\t{}\t{:.5},{:.5}",
                    class(f.class),
                    g("name"),
                    g("source:category"),
                    g("source:confidence"),
                    g("source:dataset"),
                    c.lat_deg(),
                    c.lon_deg()
                );
            }
        }
    }
    for p in pairs {
        println!(
            "pair\t{}\t{}\t{}\t{}\t{:.0}\t{:.2}\t{:.5},{:.5}",
            class(p.osm_class),
            names.get(&(p.osm, p.osm_class)).map_or("", String::as_str),
            class(p.other_class),
            p.other_name,
            p.distance,
            p.similarity,
            p.at.lat_deg(),
            p.at.lon_deg()
        );
    }
    Ok(())
}
