//! Copies of a map side by side, to measure how a build grows; the result is
//! ARTIFICIAL and is not map data.
//!
//! `cargo run --release -p geosearch --example crowd -- features.jgf OUT COPIES`
//!
//! Each copy lies 40 degrees further east or a band further north and has a
//! word of its own in the names of its streets and places.
use geocore::{Coord, Feature, FeatureId, Geometry};
use geoformat::features::{FeatureFile, FeatureWriter, TAG_META, write_boxes};
use geoformat::{ContainerWriter, FileKind};
use rayon::prelude::*;

/// Where copy `k` stands: whole turns of 40 degrees, then bands of 20.
fn shift(c: &mut Coord, k: i64) {
    let lon = i64::from(c.lon) + k % 9 * 400_000_000 + 1_800_000_000;
    c.lon = (lon.rem_euclid(3_600_000_000) - 1_800_000_000) as i32;
    c.lat -= (k / 9 * 200_000_000) as i32;
}

fn copy(mut f: Feature, k: i64) -> Feature {
    f.id = FeatureId::new(f.id.kind(), f.id.source_id() + ((k as u64) << 40));
    let mut all = |l: &mut Vec<Coord>| l.iter_mut().for_each(|c| shift(c, k));
    match &mut f.geometry {
        Geometry::Points(p) => all(p),
        Geometry::Lines(l) => l.iter_mut().for_each(all),
        Geometry::Polygons(ps) => ps.iter_mut().for_each(|p| {
            all(&mut p.outer);
            p.holes.iter_mut().for_each(&mut all);
        }),
    }
    if k > 0 {
        let word = ["ka", "ko", "ku", "ta", "to", "tu"];
        let own = format!("{}{}", word[k as usize % 6], word[k as usize / 6 % 6]);
        // Where codes are in use every house has one.
        if f.attrs.get("addr:housenumber").is_some() {
            let c = f.geometry.bbox().center();
            let part = |v: i32| v.div_euclid(1_000_000).rem_euclid(100);
            let code = format!("{:02}{:02}{}", part(c.lat), part(c.lon), k % 10);
            f.attrs.set("addr:postcode", code);
        }
        for key in ["name", "addr:street", "addr:place"] {
            if let Some(v) = f.attrs.get(key).map(|v| format!("{v} {own}")) {
                f.attrs.set(key, v);
            }
        }
    }
    f
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [from, to, copies] = &args[..] else {
        anyhow::bail!("usage: crowd features.jgf OUT COPIES");
    };
    let copies: i64 = copies.parse()?;
    anyhow::ensure!((1..=27).contains(&copies), "from 1 to 27 copies");
    let file = FeatureFile::open(from.as_ref())?;
    let mut out = ContainerWriter::create(to.as_ref(), FileKind::Features)?;
    out.section(TAG_META, br#"{"artificial":true}"#)?;
    let mut w = FeatureWriter::new(&mut out)?;
    let blocks: Vec<(i64, usize)> = (0..copies)
        .flat_map(|k| (0..file.block_count().unwrap_or(0)).map(move |b| (k, b)))
        .collect();
    for part in blocks.chunks(64) {
        let done: Vec<_> = part
            .par_iter()
            .map(|&(k, b)| {
                let list: Vec<Feature> = file.block(b)?.into_iter().map(|f| copy(f, k)).collect();
                w.pack(&list)
            })
            .collect::<Result<_, _>>()?;
        for b in done {
            w.push(b)?;
        }
    }
    let boxes = w.finish()?;
    write_boxes(&mut out, &boxes)?;
    out.finish()?;
    Ok(())
}
