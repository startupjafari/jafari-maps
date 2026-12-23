//! Draws a map view to a PNG without a window.
//!
//! map_snapshot TILES.jgf OUT.png LNG LAT ZOOM [bearing=0] [pitch=0] [theme=dark]
//!          [lang=ru] [size=1280x800] [ratio=1] [globe] [route]
//!          [terrain=TERRAIN.jgf] [shading] [contours] [surface]

use geoformat::{Container, FileKind};
use mapengine::camera::{Camera, Projection, World};
use mapengine::engine::Engine;
use mapengine::labels::Language;
use mapengine::overlay::{Overlay, OverlayKind};
use mapengine::relief::Relief;
use mapengine::style::Theme;

#[path = "../tests/common/mod.rs"]
mod common;

type Setup = Box<dyn FnOnce(&mut Engine)>;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 5 {
        eprintln!("usage: map_snapshot TILES.jgf OUT.png LNG LAT ZOOM [key=value…]");
        std::process::exit(2);
    }
    let num = |s: &str| -> f64 { s.parse().expect("a number") };
    let mut camera = Camera {
        center: World::from_lnglat(num(&args[2]), num(&args[3])),
        zoom: num(&args[4]),
        bearing: 0.0,
        pitch: 0.0,
    };
    let (mut size, mut ratio) = ([1280u32, 800u32], 1.0);
    let mut setup: Vec<Setup> = Vec::new();
    let (mut relief, mut terrain) = (Relief::default(), None);
    for a in &args[5..] {
        match a.split_once('=').unwrap_or((a, "")) {
            ("terrain", v) => {
                terrain = Some(Container::open(v.as_ref(), FileKind::Raster).expect("terrain.jgf"));
            }
            ("shading", _) => relief.shading = true,
            ("contours", _) => relief.contours = true,
            ("surface", _) => relief.surface = true,
            ("bearing", v) => camera.bearing = num(v),
            ("pitch", v) => camera.pitch = num(v),
            ("ratio", v) => ratio = num(v),
            ("size", v) => {
                let (w, h) = v.split_once('x').expect("WxH");
                size = [w.parse().expect("width"), h.parse().expect("height")];
            }
            ("theme", v) => {
                let t = if v == "light" {
                    Theme::Light
                } else {
                    Theme::Dark
                };
                setup.push(Box::new(move |e| e.set_theme(t)));
            }
            ("lang", v) => {
                let l = match v {
                    "kk" => Language::Kk,
                    "en" => Language::En,
                    _ => Language::Ru,
                };
                setup.push(Box::new(move |e| e.set_language(l)));
            }
            ("globe", _) => setup.push(Box::new(|e| e.set_projection(Projection::Globe))),
            ("route", _) => setup.push(Box::new(move |e| {
                let c = camera.center;
                let s = 0.35 / camera.zoom.exp2();
                let line: Vec<World> = (0..200)
                    .map(|i| {
                        let t = f64::from(i) / 200.0 * 6.0 - 3.0;
                        World {
                            x: c.x + t * s,
                            y: c.y + (t * 2.0).sin() * s * 0.5,
                        }
                    })
                    .collect();
                let make = |alpha: f32, parts, kind, order| Overlay {
                    kind,
                    parts,
                    polygons: vec![1],
                    color: [0.42, 0.66, 1.0, alpha],
                    width: 8.0,
                    outline_color: [1.0, 1.0, 1.0, alpha],
                    outline: 2.0,
                    order,
                };
                let shifted: Vec<World> = line
                    .iter()
                    .map(|w| World {
                        x: w.x,
                        y: w.y + s * 0.4,
                    })
                    .collect();
                e.set_overlay(
                    "a",
                    Some(make(1.0, vec![line.clone()], OverlayKind::Line, 1)),
                );
                e.set_overlay(
                    "b",
                    Some(make(0.4, vec![shifted.clone()], OverlayKind::Line, 0)),
                );
                e.set_overlay("c", Some(make(0.2, vec![shifted], OverlayKind::Fill, -1)));
                e.set_overlay(
                    "d",
                    Some(make(
                        1.0,
                        vec![vec![line[0], line[199], c]],
                        OverlayKind::Points,
                        2,
                    )),
                );
            })),
            (k, _) => panic!("unknown option {k}"),
        }
    }
    let file = Container::open(args[0].as_ref(), FileKind::Tiles).expect("tiles.jgf");
    let mut bench = common::Bench::new(size, ratio);
    for f in setup {
        f(&mut bench.engine);
    }
    bench.engine.jump(camera);
    match &terrain {
        Some(t) => {
            common::use_terrain(&mut bench.engine, t);
            bench.engine.set_relief(relief);
            bench.settle_relief(Some(&file), t);
        }
        None => bench.settle(&file),
    }
    let px = bench.picture();
    common::write_png(args[1].as_ref(), px, bench.pixels());
    eprintln!(
        "{} tiles, {:.1} MB on GPU ({:.1} MB terrain), {} labels, {:?}",
        bench.engine.tile_count(),
        bench.engine.gpu_bytes() as f64 / 1e6,
        bench.engine.terrain_bytes() as f64 / 1e6,
        bench.engine.visible_labels().len(),
        bench.engine.camera()
    );
}
