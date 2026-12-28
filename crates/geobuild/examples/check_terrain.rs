//! `check_terrain <terrain.jgf> <dir with .tif> [features.jgf] [LON,LAT …]`
//! (`ALL=1` lists every object with a height)
//!
//! Compares the file with its source at random places and with the heights
//! (`ele`) that mappers wrote on peaks, and checks shared edges.
use anyhow::{Context, Result};
use geobuild::terrain;
use geocore::mercator::TileId;
use geocore::{Class, Coord, Geometry};
use geoformat::features::FeatureFile;
use geoformat::raster::{BLOBS, CELLS, HeightTile, locate};
use geoformat::{Container, FileKind};
use std::collections::HashMap;
use std::path::Path;

fn report(name: &str, mut errors: Vec<f64>) {
    if errors.is_empty() {
        println!("{name}: nothing to compare");
        return;
    }
    let n = errors.len();
    let mean = errors.iter().sum::<f64>() / n as f64;
    let rms = (errors.iter().map(|e| e * e).sum::<f64>() / n as f64).sqrt();
    errors.iter_mut().for_each(|e| *e = e.abs());
    errors.sort_by(f64::total_cmp);
    let at = |p: f64| errors[((n - 1) as f64 * p) as usize];
    println!(
        "{name}: n {n}, mean {mean:+.2}, rms {rms:.2}, median {:.2}, 95 % {:.2}, max {:.2} m",
        at(0.5),
        at(0.95),
        at(1.0)
    );
}

/// Only the deepest zoom: coarser ones reach beyond the edge of the data.
fn height(tiles: &HashMap<TileId, HeightTile>, zoom: u8, at: Coord) -> Option<f32> {
    let (tile, u, v) = locate(at, zoom);
    tiles.get(&tile)?.sample(u, v)
}

fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().collect();
    anyhow::ensure!(a.len() > 2, "arguments: TERRAIN DIR [FEATURES]");
    let file = Container::open(Path::new(&a[1]), FileKind::Raster)?;
    let meta: serde_json::Value =
        serde_json::from_slice(&file.section(geoformat::features::TAG_META)?)?;
    let zoom = meta["max_zoom"].as_u64().context("max_zoom")? as u8;
    let set = file.blobs(BLOBS)?;
    println!(
        "max_zoom {zoom}, bbox {}, {} tiles",
        meta["bbox"],
        set.len()
    );

    let mut tiles: HashMap<TileId, HeightTile> = HashMap::new();
    set.for_each(|key, blob| {
        if let Some(t) = TileId::from_key(key).filter(|t| t.z + 1 >= zoom) {
            tiles.insert(t, HeightTile::decode(blob)?);
        }
        Ok(())
    })?;
    for point in a.iter().skip(4) {
        let (lon, lat) = point.split_once(',').context("LON,LAT")?;
        let at = Coord::from_degrees(lon.parse()?, lat.parse()?);
        println!("{point}: {:?}", height(&tiles, zoom, at));
    }
    let (mut shared, mut differ) = (0u64, 0u64);
    for (t, h) in &tiles {
        let east = tiles.get(&TileId { x: t.x + 1, ..*t });
        let south = tiles.get(&TileId { y: t.y + 1, ..*t });
        for i in 0..=CELLS {
            for (a, b) in [
                (h.at(CELLS, i), east.map(|e| e.at(0, i))),
                (h.at(i, CELLS), south.map(|s| s.at(i, 0))),
            ] {
                // A missing neighbour has no data, this edge included.
                shared += 1;
                differ += u64::from(a != b.flatten());
            }
        }
    }
    println!("edge samples: {shared}, different: {differ}");

    let mut errors = Vec::new();
    let mut by_slope = [Vec::new(), Vec::new(), Vec::new()];
    terrain::for_each_source_sample(Path::new(&a[2]), 997, |at, h, slope| {
        if let Some(got) = height(&tiles, zoom, at) {
            let e = f64::from(got - h);
            errors.push(e);
            by_slope[usize::from(slope > 0.1) + usize::from(slope > 0.4)].push(e);
        }
        Ok(())
    })?;
    report("against the source", errors);
    let [flat, hills, steep] = by_slope;
    report("  slope under 10 %", flat);
    report("  slope 10 to 40 %", hills);
    report("  slope over 40 %", steep);

    if let Some(features) = a.get(3) {
        let f = FeatureFile::open(Path::new(features))?;
        let mut errors = Vec::new();
        for i in 0..f.block_count()? {
            for x in f.block(i)? {
                let (Geometry::Points(p), Some(ele)) = (&x.geometry, x.attrs.get("ele")) else {
                    continue;
                };
                let Ok(ele) = ele.trim_end_matches([' ', 'm']).parse::<f64>() else {
                    continue;
                };
                let Some(got) = height(&tiles, zoom, p[0]) else {
                    continue;
                };
                let e = f64::from(got) - ele;
                let name = x.attrs.get("name").unwrap_or("");
                if x.class == Class::PEAK {
                    errors.push(e);
                }
                if std::env::var_os("ALL").is_some() {
                    let c: Coord = p[0];
                    println!(
                        "{:?} {name}: {ele} {got:.1} at {:.5} {:.5}",
                        x.class,
                        c.lon_deg(),
                        c.lat_deg()
                    );
                }
            }
        }
        report("against ele of peaks", errors);
    }
    Ok(())
}
