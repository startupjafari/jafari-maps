//! CPU time of preparing tiles and frames on real data.
//! map_bench TILES.jgf [TERRAIN.jgf]

use geocore::{Coord, TileId, WorldPoint};
use geoformat::{Container, FileKind, tile};
use mapengine::camera::{Camera, World};
use mapengine::contour::prepare_contours;
use mapengine::prepare::{Prepared, prepare};
use mapengine::relief::Relief;
use mapengine::terrain::{Terrain, prepare_terrain};
use std::time::Instant;

#[path = "../tests/common/mod.rs"]
mod common;

fn line(name: &str, mut ms: Vec<f64>) {
    ms.sort_by(f64::total_cmp);
    let q = |p: f64| ms[((ms.len() - 1) as f64 * p) as usize];
    println!(
        "{name:<34} n {:>5}  p50 {:>7.3}  p95 {:>7.3}  max {:>7.3} ms",
        ms.len(),
        q(0.5),
        q(0.95),
        q(1.0)
    );
}

fn relief(tiles: &Container, terrain: &Container) {
    let heights = terrain.blobs(geoformat::raster::BLOBS).expect("terrain");
    let at = Coord::from_degrees(77.05, 43.12);
    let (mut slopes, mut lines, mut load) = (vec![], vec![], vec![]);
    for (z, source) in [(9u8, 9u8), (11, 11), (13, 11), (14, 11)] {
        let c = TileId::containing(WorldPoint::from_coord(at), z);
        for (dx, dy) in (-2..=2).flat_map(|y| (-2..=2).map(move |x| (x, y))) {
            let x = c.x.wrapping_add_signed(dx);
            let y = c.y.wrapping_add_signed(dy);
            let id = TileId::new(z, x, y).expect("a tile");
            let d = z - source;
            let from = TileId::new(source, x >> d, y >> d).expect("a tile");
            let Some(b) = heights.get(from.key()).expect("read") else {
                continue;
            };
            let t = Instant::now();
            prepare_contours(id, source, b).expect("contours");
            lines.push(t.elapsed().as_secs_f64() * 1e3);
            if d > 0 {
                continue;
            }
            let t = Instant::now();
            let raw = prepare_terrain(id, b).expect("slopes").to_bytes();
            slopes.push(t.elapsed().as_secs_f64() * 1e3);
            let t = Instant::now();
            Terrain::from_bytes(&raw).expect("round trip");
            load.push(t.elapsed().as_secs_f64() * 1e3);
        }
    }
    println!("terrain tiles");
    line("  slopes", slopes);
    line("  contour lines", lines);
    line("  receive on the main thread", load);
    println!("frame with relief, CPU side, 1440x900");
    let off = Relief::default();
    let shading = Relief {
        shading: true,
        ..off
    };
    let all = Relief {
        shading: true,
        contours: true,
        surface: true,
    };
    for (name, r, zoom, pitch) in [
        ("shading", shading, 11.0, 0.0),
        ("off", off, 11.0, 60.0),
        ("everything", all, 11.0, 60.0),
        ("off", off, 14.5, 60.0),
        ("everything", all, 14.5, 60.0),
    ] {
        let mut b = common::Bench::new([1440, 900], 1.0);
        common::use_terrain(&mut b.engine, terrain);
        b.engine.set_relief(r);
        let mut c = Camera {
            center: World::from_lnglat(77.05, 43.12),
            zoom,
            bearing: 10.0,
            pitch,
        };
        b.engine.jump(c);
        b.settle_relief(Some(tiles), terrain);
        b.finish();
        let mut ms = Vec::new();
        for _ in 0..60 {
            c.center.x += 0.5 / (512.0 * zoom.exp2());
            b.engine.ease(c, b.now, 1000.0);
            let t = Instant::now();
            b.frame(16.6);
            ms.push(t.elapsed().as_secs_f64() * 1e3);
            b.finish();
        }
        line(&format!("  {name}, z{zoom} pitch {pitch}"), ms);
        println!(
            "    GPU: {:.1} MB, terrain tiles {:.1} MB",
            b.engine.gpu_bytes() as f64 / 1e6,
            b.engine.terrain_bytes() as f64 / 1e6
        );
    }
}

fn main() {
    let path = std::env::args().nth(1).expect("TILES.jgf");
    let file = Container::open(path.as_ref(), FileKind::Tiles).expect("tiles.jgf");
    if let Some(t) = std::env::args().nth(2) {
        let t = Container::open(t.as_ref(), FileKind::Raster).expect("terrain.jgf");
        return relief(&file, &t);
    }
    let blobs = file.blobs(tile::BLOBS).expect("tiles");
    let cities = [("Алматы", 76.945, 43.24), ("Астана", 71.43, 51.13)];
    for z in [5u8, 8, 11, 14] {
        let (mut decode, mut prep, mut load, mut bytes) = (vec![], vec![], vec![], 0);
        for (_, lng, lat) in cities {
            let c = TileId::containing(WorldPoint::from_coord(Coord::from_degrees(lng, lat)), z);
            for dy in -3..=3 {
                for dx in -3..=3 {
                    let Some(id) =
                        TileId::new(z, c.x.wrapping_add_signed(dx), c.y.wrapping_add_signed(dy))
                    else {
                        continue;
                    };
                    let Some(b) = blobs.get(id.key()).expect("read") else {
                        continue;
                    };
                    let t0 = Instant::now();
                    let t = tile::Tile::from_blob(b).expect("decode");
                    let t1 = Instant::now();
                    let p = prepare(z, &t);
                    let t2 = Instant::now();
                    let raw = p.to_bytes();
                    let t3 = Instant::now();
                    Prepared::from_bytes(&raw).expect("round trip");
                    decode.push((t1 - t0).as_secs_f64() * 1e3);
                    prep.push((t2 - t1).as_secs_f64() * 1e3);
                    load.push(t3.elapsed().as_secs_f64() * 1e3);
                    bytes += p.gpu_bytes();
                }
            }
        }
        println!(
            "z{z}: {:.0} KB per tile on the GPU",
            bytes as f64 / prep.len() as f64 / 1e3
        );
        line("  decode", decode);
        line("  prepare", prep);
        line("  receive on the main thread", load);
    }
    println!("frame, CPU side, 1440x900 (moving; every 11th frame places labels)");
    for (name, lng, lat) in cities {
        for (zoom, pitch) in [
            (5.0, 0.0),
            (11.0, 0.0),
            (14.5, 0.0),
            (16.0, 60.0),
            (18.0, 0.0),
        ] {
            let mut b = common::Bench::new([1440, 900], 1.0);
            let mut c = Camera {
                center: World::from_lnglat(lng, lat),
                zoom,
                bearing: 10.0,
                pitch,
            };
            b.engine.jump(c);
            b.settle(&file);
            // The software GPU must not still be busy with the frames above.
            b.finish();
            let mut ms = Vec::new();
            for i in 0..110 {
                c.center.x += 0.5 / (512.0 * zoom.exp2());
                c.bearing += if i % 2 == 0 { 0.1 } else { 0.0 };
                b.engine.ease(c, b.now, 1000.0);
                let t = Instant::now();
                b.frame(16.6);
                ms.push(t.elapsed().as_secs_f64() * 1e3);
                b.finish();
            }
            line(&format!("  {name} z{zoom} pitch {pitch}"), ms);
        }
    }
}
