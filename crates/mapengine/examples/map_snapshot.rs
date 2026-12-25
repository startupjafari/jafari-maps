//! Draws a map view to a PNG without a window.
//!
//! map_snapshot TILES.jgf OUT.png LNG LAT ZOOM [bearing=0] [pitch=0] [theme=dark]
//!          [lang=ru] [size=1280x800] [ratio=1] [globe] [route]
//!          [terrain=TERRAIN.jgf] [shading] [contours] [surface]
//!          [color=CLASS:RRGGBB]… [buildings=OPACITY] [points]
//!          [sun=SECONDS] [haze] [stars=FILE] [profile=ultra|performance]
//!          [shadows] [select=ID,ID] (w123, r5) [heights]
//!          [day=DIR] [lights=DIR]  (world pictures: Z/X/Y.png, zooms 0..5)
//!          [marks] [rings[=MS]] [icons] [picture] [class=NAME:OPACITY]…

use geoformat::{Container, FileKind};
use mapengine::camera::{Camera, Projection, World};
use mapengine::cluster::Clustering;
use mapengine::cover::Coverage;
use mapengine::effects::{self, sky::SkyLook};
use mapengine::engine::{Engine, HeightColors};
use mapengine::icons::Icon;
use mapengine::labels::Language;
use mapengine::overlay::{Overlay, OverlayKind, Styles};
use mapengine::picture::{Picture, Side};
use mapengine::relief::Relief;
use mapengine::rings::Rings;
use mapengine::style::{Group, Palette, Part, Theme};

#[path = "../tests/common/mod.rs"]
mod common;

/// Pixels of a square picture, straight alpha.
fn read_png(path: &str) -> Option<Vec<u8>> {
    let mut d = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).ok()?));
    d.set_transformations(
        png::Transformations::normalize_to_color8() | png::Transformations::ALPHA,
    );
    let mut r = d.read_info().ok()?;
    let mut px = vec![0; r.output_buffer_size()?];
    r.next_frame(&mut px).ok()?;
    Some(px)
}

type Setup = Box<dyn FnOnce(&mut Engine)>;

/// Points around the centre, crowded in the middle.
fn crowd(e: &mut Engine, c: World) {
    let at = |i: u32| {
        let (a, r) = (f64::from(i) * 2.4, f64::from(i * i) * 2e-11);
        World {
            x: c.x + a.cos() * r,
            y: c.y + a.sin() * r,
        }
    };
    let points = Overlay {
        kind: OverlayKind::Points,
        parts: vec![(0..1500).map(at).collect()],
        polygons: vec![],
        color: [0.2, 0.39, 0.91, 1.0],
        width: 12.0,
        outline_color: [1.0; 4],
        outline: 2.0,
        order: 0,
    };
    e.set_overlay("crowd", Some(points));
    let groups = Clustering {
        radius: 48.0,
        max_zoom: 16,
        min_points: 2,
        text_color: [1.0; 4],
    };
    e.cluster_overlay("crowd", groups);
}

/// `n` points on a grid of `step` pixels around the centre.
fn grid(c: Camera, n: usize, step: f64) -> Vec<World> {
    let side = (n as f64).sqrt().ceil();
    let unit = step / (512.0 * c.zoom.exp2());
    let at = |i: usize| {
        let (x, y) = ((i as f64) % side, (i as f64 / side).floor());
        World {
            x: c.center.x + (x - side / 2.0 + 0.5) * unit,
            y: c.center.y + (y - side / 2.0 + 0.5) * unit,
        }
    };
    (0..n).map(at).collect()
}

/// Points with signs; with `all` every sign there is, otherwise a mixture.
fn marks(e: &mut Engine, c: Camera, all: bool) {
    let n = if all { Icon::ALL.len() } else { 49 };
    let hues = [0x2f6fd0, 0xc2702a, 0x2c8a62, 0xcf4650, 0x6d51c9, 0x1f8296];
    let color = |i: usize| {
        let [r, g, b] = mapengine::style::rgb(hues[i % hues.len()]);
        [r, g, b, 1.0]
    };
    let ready = |i: usize| !all && i.is_multiple_of(5);
    let points = Overlay {
        kind: OverlayKind::Points,
        parts: vec![grid(c, n, if all { 64.0 } else { 90.0 })],
        polygons: vec![],
        color: color(0),
        width: if all { 40.0 } else { 24.0 },
        outline_color: [1.0; 4],
        outline: 2.0,
        order: 0,
    };
    e.set_overlay("marks", Some(points));
    let styles = Styles {
        counts: (0..n as u32)
            .map(|i| if ready(i as usize) { i * i + 7 } else { 1 })
            .collect(),
        colors: (0..n).map(color).collect(),
        widths: vec![],
        icons: Icon::ALL
            .iter()
            .cycle()
            .take(n)
            .copied()
            .map(Some)
            .collect(),
        ink: [1.0; 4],
        ..Styles::default()
    };
    e.style_overlay("marks", styles);
}

/// `n` groups as rings, 96 pixels apart at the whole zoom.
fn rings(e: &mut Engine, c: Camera, n: usize, theme: Theme) {
    let whole = Camera {
        zoom: c.zoom.floor(),
        ..c
    };
    let counts: Vec<u32> = (0..n as u32)
        .map(|i| [7, 48, 312, 1234, 12_345, 539_323, 1_234_567, 88][i as usize % 8] + i)
        .zip(0..)
        // Lone points as well.
        .map(|(n, i)| if i % 3 == 1 { 1 } else { n })
        .collect();
    let points = Overlay {
        kind: OverlayKind::Points,
        parts: vec![grid(whole, n, 96.0)],
        polygons: vec![],
        color: [1.0; 4],
        width: 40.0,
        outline_color: [1.0; 4],
        outline: 1.5,
        order: 0,
    };
    e.set_overlay("rings", Some(points));
    let color = |v: u32, a: f32| {
        let [r, g, b] = mapengine::style::rgb(v);
        [r, g, b, a]
    };
    let dark = matches!(theme, Theme::Dark);
    let styles = Styles {
        widths: counts
            .iter()
            .map(|n| match n {
                1 => 24.0,
                _ => 32.0 + 7.0 * (*n as f32).log10(),
            })
            .collect(),
        icons: (0..n)
            .map(|i| Some(Icon::ALL[i % Icon::ALL.len()]))
            .collect(),
        colors: vec![color(0xdb2777, 1.0); n],
        inks: (counts.iter())
            .map(|n| match (*n, dark) {
                (1, _) | (_, true) => color(0xffffff, 1.0),
                _ => color(0x0f1622, 1.0),
            })
            .collect(),
        ink: color(if dark { 0xe8eefb } else { 0x0f1622 }, 1.0),
        counts: counts.clone(),
    };
    e.style_overlay("rings", styles);
    // From one part to all of them, some hardly there.
    let of = |i: usize, n: u32| (0..=i % 7).map(move |k| (k as u8, (n >> k).max(1)));
    let parts: Vec<Vec<(u8, u32)>> = counts
        .iter()
        .enumerate()
        .map(|(i, n)| match n {
            1 => vec![(3, 1)],
            _ => of(i, *n).collect(),
        })
        .collect();
    let hues = [
        0x3b82f6, 0xea580c, 0x16a34a, 0xdb2777, 0xca8a04, 0x7c3aed, 0x0891b2,
    ];
    let rings = Rings {
        ends: parts
            .iter()
            .scan(0, |n, p| {
                *n += p.len() as u32;
                Some(*n)
            })
            .collect(),
        parts: parts.concat(),
        colors: hues.iter().map(|h| color(*h, 1.0)).collect(),
        background: color(if dark { 0x0f1622 } else { 0xffffff }, 0.82),
        track: color(if dark { 0x94a3b8 } else { 0x64748b }, 0.25),
    };
    e.ring_overlay("rings", rings);
}

/// A made-up field of colours: only to look at the drawing.
fn field(t: geocore::TileId) -> Vec<u8> {
    let n = f64::from(1u32 << t.z);
    let mut out = Vec::with_capacity(256 * 256 * 4);
    for y in 0..256 {
        for x in 0..256 {
            let u = (f64::from(t.x) + f64::from(x) / 256.0) / n * 400.0;
            let v = (f64::from(t.y) + f64::from(y) / 256.0) / n * 400.0;
            let k = ((u.sin() + (v * 1.3).cos() + (u * 0.4 + v).sin()) / 3.0).max(0.0);
            out.extend([
                40,
                (200.0 * k) as u8 + 40,
                230,
                (k * 400.0).min(220.0) as u8,
            ]);
        }
    }
    out
}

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
    // Only a map with terrain listens to these.
    let mut ground: Vec<Setup> = Vec::new();
    let (mut relief, mut terrain) = (Relief::default(), None);
    let mut palette = Palette::default();
    let mut pictures = false;
    let (mut sky, mut stars, mut sun) = (SkyLook::default(), Vec::new(), None);
    let mut worlds: Vec<(bool, String)> = Vec::new();
    // The rings, and how long ago they have fallen apart.
    let (mut ringed, mut theme) = (None, Theme::Dark);
    for a in &args[5..] {
        match a.split_once('=').unwrap_or((a, "")) {
            ("terrain", v) => {
                terrain = Some(Container::open(v.as_ref(), FileKind::Raster).expect("terrain.jgf"));
            }
            ("shading", _) => relief.shading = true,
            ("contours", _) => relief.contours = true,
            ("surface", _) => relief.surface = true,
            ("slopes", _) => ground.push(Box::new(|e| e.set_slopes(true))),
            ("tall", v) => {
                let times = v.parse().expect("a number");
                ground.push(Box::new(move |e| e.set_exaggeration(times)));
            }
            ("bearing", v) => camera.bearing = num(v),
            ("pitch", v) => camera.pitch = num(v),
            ("ratio", v) => ratio = num(v),
            ("size", v) => {
                let (w, h) = v.split_once('x').expect("WxH");
                size = [w.parse().expect("width"), h.parse().expect("height")];
            }
            ("color", v) => {
                let (name, rgb) = v.split_once(':').expect("CLASS:RRGGBB");
                let rgb = u32::from_str_radix(rgb, 16).expect("RRGGBB");
                assert!(palette.set(name, Part::Color, rgb), "unknown class");
            }
            ("buildings", v) => {
                let v = num(v) as f32;
                setup.push(Box::new(move |e| e.set_opacity(Group::Buildings, v)));
            }
            ("points", _) => {
                let c = camera.center;
                setup.push(Box::new(move |e| crowd(e, c)));
            }
            ("marks", _) => setup.push(Box::new(move |e| marks(e, camera, false))),
            ("icons", _) => setup.push(Box::new(move |e| marks(e, camera, true))),
            ("class", v) => {
                let (name, v) = v.split_once(':').expect("NAME:OPACITY");
                let class = geocore::Class::by_name(name).expect("a known class");
                let v = num(v) as f32;
                setup.push(Box::new(move |e| e.set_class_opacity(class, v)));
            }
            ("rings", v) => ringed = Some(v.parse::<f64>().ok()),
            ("picture", _) => pictures = true,
            ("haze", _) => sky.haze = true,
            ("stars", v) => {
                sky.stars = true;
                stars = effects::sky::stars(&std::fs::read(v).expect("stars")).expect("stars");
            }
            ("shadows", _) => setup.push(Box::new(|e| e.set_shadows(true))),
            ("select", v) => {
                let id = |s: &str| {
                    let kind = match s.as_bytes()[0] {
                        b'n' => geocore::SourceKind::Node,
                        b'w' => geocore::SourceKind::Way,
                        b'r' => geocore::SourceKind::Relation,
                        _ => geocore::SourceKind::Other,
                    };
                    geocore::FeatureId::new(kind, s[1..].parse().expect("a number"))
                };
                let ids = v.split(',').map(id).collect();
                setup.push(Box::new(move |e| e.set_selected(ids)));
            }
            ("heights", _) => setup.push(Box::new(|e| {
                let steps = vec![
                    (0, 0x4c78a8),
                    (100, 0x59a89c),
                    (200, 0xe0b040),
                    (400, 0xd9603b),
                ];
                let unknown = 0x7f8896;
                e.set_height_colors(Some(HeightColors { steps, unknown }));
            })),
            ("sun", v) => sun = Some(num(v)),
            ("profile", v) => {
                let p = match v {
                    "ultra" => effects::Profile::Ultra,
                    "performance" => effects::Profile::Performance,
                    _ => effects::Profile::Balanced,
                };
                setup.push(Box::new(move |e| e.set_profile(p)));
            }
            (k @ ("day" | "lights"), v) => worlds.push((k == "lights", v.to_owned())),
            ("theme", v) => {
                let t = if v == "light" {
                    Theme::Light
                } else {
                    Theme::Dark
                };
                theme = t;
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
    for t in [Theme::Dark, Theme::Light] {
        bench.engine.set_palette(t, palette.clone());
    }
    bench.engine.jump(camera);
    match &terrain {
        Some(t) => {
            common::use_terrain(&mut bench.engine, t);
            bench.engine.set_relief(relief);
            for f in ground {
                f(&mut bench.engine);
            }
            bench.settle_relief(Some(&file), t);
        }
        None => bench.settle(&file),
    }
    if pictures {
        let [w, s, e, n] = common::KAZAKHSTAN;
        let p = Picture {
            data: Coverage {
                min: World::from_lnglat(w, n),
                max: World::from_lnglat(e, s),
                min_zoom: 2,
                max_zoom: 7,
            },
            detail: None,
            opacity: 0.7,
            fade: None,
            order: 0,
            night: false,
            poles: None,
            side: Side::Both,
        };
        bench.engine.set_picture("field", Some(p), true);
        while !bench.engine.idle() {
            bench.frame(100.0);
            for t in bench.engine.picture_wanted("field").to_vec() {
                bench.engine.picture_ready("field", t, Some(field(t)));
            }
        }
    }
    if sun.is_some() || sky != SkyLook::default() {
        bench.engine.set_sky(Some(sky));
        bench.engine.set_stars(stars);
        bench.engine.set_moment(sun.unwrap_or(0.0), sun.is_some());
        // Shadows ask for the tiles beside the picture.
        match &terrain {
            Some(t) => bench.settle_relief(Some(&file), t),
            None => bench.settle(&file),
        }
    }
    for (night, dir) in worlds {
        let world = Picture {
            data: Coverage {
                min: World { x: 0.0, y: 0.0 },
                max: World { x: 1.0, y: 1.0 },
                min_zoom: 0,
                max_zoom: 5,
            },
            detail: None,
            opacity: 1.0,
            fade: None,
            order: i32::from(night),
            night,
            poles: None,
            side: Side::Both,
        };
        bench.engine.set_picture(&dir, Some(world), true);
        while !bench.engine.idle() {
            bench.frame(100.0);
            for t in bench.engine.picture_wanted(&dir).to_vec() {
                let px = read_png(&format!("{dir}/{}/{}/{}.png", t.z, t.x, t.y));
                bench.engine.picture_ready(&dir, t, px);
            }
        }
    }
    if let Some(ago) = ringed {
        let before = Camera {
            zoom: camera.zoom.floor() - 1.0,
            ..camera
        };
        if ago.is_some() {
            rings(&mut bench.engine, before, 9, theme);
            bench.settle(&file);
        }
        rings(&mut bench.engine, camera, 49, theme);
        match ago {
            Some(ms) => [0.0, ms].map(|ms| bench.frame(ms)),
            None => [(); 2].map(|()| bench.settle(&file)),
        };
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
