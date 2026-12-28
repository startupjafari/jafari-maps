//! CPU time of preparing tiles and frames on real data.
//! map_bench TILES.jgf [TERRAIN.jgf | rings | marks [none|plain|icons|groups] |
//!           shadows TERRAIN.jgf]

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

/// 12 layers of 2000 marks, all of them on the screen, replaced as after every
/// move of the map.
fn marks(tiles: &Container) {
    use mapengine::icons::Icon;
    use mapengine::overlay::{Overlay, OverlayKind, Styles};
    println!("12 layers of 2000 marks, CPU side, 1440x900");
    let mut b = common::Bench::new([1440, 900], 1.0);
    let mut c = Camera {
        center: World::from_lnglat(71.43, 51.13),
        zoom: 11.0,
        bearing: 0.0,
        pitch: 0.0,
    };
    b.engine.jump(c);
    b.settle(tiles);
    b.finish();
    let unit = 1.0 / (512.0 * c.zoom.exp2());
    let middle = c.center;
    let set = |b: &mut common::Bench, layer: u32, kind: &str| {
        let at = |i: u32| {
            let k = i * 12 + layer;
            World {
                x: middle.x + (f64::from(k % 200) * 7.0 - 700.0) * unit,
                y: middle.y + (f64::from(k / 200) * 7.0 - 420.0) * unit,
            }
        };
        let points = Overlay {
            kind: OverlayKind::Points,
            parts: vec![(0..2000).map(at).collect()],
            polygons: vec![],
            color: [0.2, 0.4, 0.9, 1.0],
            width: 22.0,
            outline_color: [1.0; 4],
            outline: 1.5,
            order: 0,
        };
        let id = layer.to_string();
        b.engine.set_overlay(&id, Some(points));
        let styles = Styles {
            counts: match kind {
                "groups" => (0..2000).map(|i| 2 + i % 300).collect(),
                _ => vec![],
            },
            icons: match kind {
                "plain" => vec![],
                _ => (0..2000)
                    .map(|i| Some(Icon::ALL[i % Icon::ALL.len()]))
                    .collect(),
            },
            colors: vec![[0.2, 0.6, 0.4, 1.0]; 2000],
            widths: vec![],
            ink: [1.0; 4],
            ..Styles::default()
        };
        b.engine.style_overlay(&id, styles);
    };
    let only = std::env::args().nth(3);
    for kind in ["none", "plain", "icons", "groups"] {
        if only.as_deref().is_some_and(|o| o != kind) {
            continue;
        }
        let (mut still, mut fresh) = (vec![], vec![]);
        for i in 0..32 {
            let t = Instant::now();
            if kind != "none" && i % 2 == 0 {
                (0..12).for_each(|l| set(&mut b, l, kind));
            }
            let setting = t.elapsed().as_secs_f64() * 1e3;
            c.center.x += 0.5 * unit;
            b.engine.ease(c, b.now, 1000.0);
            let t = Instant::now();
            b.frame(16.6);
            still.push(t.elapsed().as_secs_f64() * 1e3);
            if i % 2 == 0 {
                fresh.push(setting);
            }
            b.finish();
        }
        line(&format!("  frame, {kind}"), still);
        line("    all layers replaced", fresh);
    }
}

/// 2000 rings of six parts on the screen: at rest, while they fall apart and
/// join, and on a tilted map, where many lie on each other.
fn rings(tiles: &Container) {
    use mapengine::overlay::{Overlay, OverlayKind, Styles};
    use mapengine::rings::Rings;
    const N: u32 = 2000;
    println!("2000 rings of 6 parts, CPU side, 1440x900");
    for (name, pitch, turns) in [
        ("none", 0.0, false),
        ("still", 0.0, false),
        ("all replaced every 8th frame", 0.0, true),
        ("tilted", 60.0, false),
        ("half lone, tilted", 60.0, false),
    ] {
        // Few pixels: a software GPU would take minutes for the rest.
        let mut b = common::Bench::new([1440, 900], 0.25);
        let mut c = Camera {
            center: World::from_lnglat(71.43, 51.13),
            zoom: 11.0,
            bearing: 0.0,
            pitch,
        };
        b.engine.jump(c);
        b.settle(tiles);
        b.finish();
        let unit = 1.0 / (512.0 * c.zoom.exp2());
        let middle = c.center;
        let set = |b: &mut common::Bench, odd: bool| {
            let at = |i: u32| World {
                x: middle.x + (f64::from(i % 57) * 25.0 - 700.0) * unit,
                y: middle.y + (f64::from(i / 57) * 25.0 - 437.0) * unit,
            };
            let n = if odd { N / 2 } else { N };
            let points = Overlay {
                kind: OverlayKind::Points,
                parts: vec![(0..n).map(at).collect()],
                polygons: vec![],
                color: [1.0; 4],
                width: 24.0,
                outline_color: [0.0; 4],
                outline: 0.0,
                order: 0,
            };
            b.engine.set_overlay("rings", Some(points));
            let styles = Styles {
                counts: (0..n)
                    .map(|i| match name.starts_with("half") && i % 2 == 0 {
                        true => 1,
                        false => 600 + i * 97 + u32::from(odd),
                    })
                    .collect(),
                ink: [1.0; 4],
                ..Styles::default()
            };
            b.engine.style_overlay("rings", styles);
            let rings = Rings {
                ends: (1..=n).map(|i| i * 6).collect(),
                parts: (0..n * 6).map(|i| ((i % 6) as u8, 100 + i % 700)).collect(),
                colors: vec![[0.2, 0.6, 0.4, 1.0]; 6],
                background: [0.1, 0.1, 0.1, 0.8],
                track: [0.5, 0.5, 0.5, 0.3],
            };
            b.engine.ring_overlay("rings", rings);
        };
        if name != "none" {
            set(&mut b, false);
            b.settle(tiles);
        }
        let (mut frames, mut setting) = (vec![], vec![]);
        for i in 0..48 {
            if turns && i % 8 == 0 {
                let t = Instant::now();
                set(&mut b, i % 16 == 0);
                setting.push(t.elapsed().as_secs_f64() * 1e3);
            }
            c.center.x += 0.5 * unit;
            b.engine.ease(c, b.now, 1000.0);
            let t = Instant::now();
            b.frame(16.6);
            frames.push(t.elapsed().as_secs_f64() * 1e3);
            b.finish();
        }
        line(&format!("  frame, {name}"), frames);
        if turns {
            line("    replaced", setting);
        }
    }
}

/// Whole frames with shadows. On a software GPU the second number is the time
/// of the drawing itself, which says nothing about a real one but how the
/// profiles compare.
fn shadows(tiles: &Container, terrain: &Container) {
    use mapengine::effects::Profile;
    println!("shadows, CPU side and until it is drawn, 1440x900");
    for (place, lng, lat, zoom, surface) in [
        ("Алматы, centre", 76.945, 43.24, 16.0, false),
        ("Алматы, relief", 76.97, 43.21, 15.5, true),
    ] {
        for profile in [Profile::Performance, Profile::Balanced, Profile::Ultra] {
            let mut b = common::Bench::new([1440, 900], 1.0);
            let mut c = Camera {
                center: World::from_lnglat(lng, lat),
                zoom,
                bearing: 10.0,
                pitch: 60.0,
            };
            b.engine.set_profile(profile);
            if surface {
                common::use_terrain(&mut b.engine, terrain);
                b.engine.set_relief(Relief {
                    shading: true,
                    contours: false,
                    surface: true,
                });
            }
            for on in [false, true] {
                b.engine.set_shadows(on);
                // 25 December 2026, 11:00 in Almaty.
                b.engine.set_moment(1_798_178_400.0, true);
                b.engine.jump(c);
                match surface {
                    true => b.settle_relief(Some(tiles), terrain),
                    false => b.settle(tiles),
                }
                b.finish();
                let (mut cpu, mut all) = (vec![], vec![]);
                for _ in 0..24 {
                    c.center.x += 0.5 / (512.0 * zoom.exp2());
                    b.engine.jump(c);
                    let t = Instant::now();
                    b.frame(16.6);
                    cpu.push(t.elapsed().as_secs_f64() * 1e3);
                    b.finish();
                    all.push(t.elapsed().as_secs_f64() * 1e3);
                }
                let mb = b.engine.gpu_bytes() as f64 / 1e6;
                let what = if on { "shadows" } else { "without" };
                println!("{place}, {profile:?}, {what}: {mb:.1} MB");
                line("  CPU side", cpu);
                line("  until it is drawn", all);
            }
        }
    }
}

fn main() {
    let path = std::env::args().nth(1).expect("TILES.jgf");
    let file = Container::open(path.as_ref(), FileKind::Tiles).expect("tiles.jgf");
    if std::env::args().nth(2).as_deref() == Some("marks") {
        return marks(&file);
    }
    if std::env::args().nth(2).as_deref() == Some("rings") {
        return rings(&file);
    }
    if std::env::args().nth(2).as_deref() == Some("shadows") {
        let t = std::env::args().nth(3).expect("TERRAIN.jgf");
        let t = Container::open(t.as_ref(), FileKind::Raster).expect("terrain.jgf");
        return shadows(&file, &t);
    }
    if let Some(t) = std::env::args().nth(2) {
        let t = Container::open(t.as_ref(), FileKind::Raster).expect("terrain.jgf");
        return relief(&file, &t);
    }
    marks(&file);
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
