//! Draws the effects with data of the application to PNG files, and measures
//! them. For looking at them without a browser.
//!
//! map_effects draw TILES.jgf OUT.png LNG LAT ZOOM [bearing=0] [pitch=0]
//!             [globe] [theme=dark] [size=1280x800] [ratio=1] [color=CLASS:RRGGBB]…
//!             [terrain=TERRAIN.jgf] [profile=balanced] [reduced] [after=MS]
//!             [wind=FIELD.jfl] [next=FIELD.jfl] [hexes=ANSWER.json]
//!             [high=METRES] [grid=RESOLUTION:COUNT] [arcs=N] [lines=GEOJSON]
//!             [heat=ANSWER.json]
//! map_effects bench

use geoformat::{Container, FileKind};
use hexgrid::Cell;
use mapengine::camera::{Camera, Projection, World};
use mapengine::cover::Coverage;
use mapengine::effects::Profile;
use mapengine::effects::flow::{Flow, Flows};
use mapengine::effects::heat::Points;
use mapengine::effects::hexes::Cells;
use mapengine::effects::wind::{Field, Wind};
use mapengine::relief::Relief;
use mapengine::style::{Palette, Part, Theme, rgb};
use serde_json::Value;
use std::time::Instant;

#[path = "../tests/common/mod.rs"]
mod common;
use common::Bench;

/// One hue from the middle to its light or dark end: docs/MAP_ENGINE.md.
const RAMPS: [[u32; 6]; 2] = [
    [0x1c5697, 0x2472c4, 0x3b8fe0, 0x67aff1, 0x9bcffa, 0xd6ecff],
    [0x79abe8, 0x5792dd, 0x3a7acb, 0x2560af, 0x17488d, 0x0c2f63],
];

fn bytes(v: u32, a: f32) -> [u8; 4] {
    let [r, g, b] = rgb(v);
    [r, g, b, a].map(|v| (v * 255.0) as u8)
}

fn json(path: &str) -> Value {
    serde_json::from_slice(&std::fs::read(path).expect("a file")).expect("JSON")
}

/// `JFL1`, as docs/API.md describes it.
fn field(path: &str) -> Field {
    let b = std::fs::read(path).expect("a field");
    assert_eq!(&b[..5], b"JFL1\x02");
    let bounds = [8, 16, 24, 32].map(|i| f64::from_le_bytes(b[i..i + 8].try_into().unwrap()));
    let [c, r] = [40, 42].map(|i| usize::from(u16::from_le_bytes([b[i], b[i + 1]])));
    let unit = f32::from_le_bytes(b[44..48].try_into().unwrap());
    let all: Vec<f32> = b[48..]
        .as_chunks()
        .0
        .iter()
        .map(|p| match i16::from_le_bytes(*p) {
            i16::MIN => f32::NAN,
            v => f32::from(v) * unit,
        })
        .collect();
    Field::new(bounds, c, r, &all[..c * r], &all[c * r..]).expect("a field")
}

/// By steps of equal numbers of cells.
fn shade(values: &[f64], theme: usize, alpha: f32) -> Vec<[u8; 4]> {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let step = |v: f64| sorted.partition_point(|s| *s < v) * 6 / sorted.len().max(1);
    values
        .iter()
        .map(|v| bytes(RAMPS[theme][step(*v).min(5)], alpha))
        .collect()
}

fn hexes(v: &Value, theme: usize, high: f64) -> Cells {
    let list = |k: &str| v[k].as_array().expect("a list").clone();
    let values: Vec<f64> = list("values").iter().filter_map(Value::as_f64).collect();
    let cells = list("cells");
    let cells = cells.iter().filter_map(|c| Cell::parse(c.as_str()?));
    let most = values.iter().fold(0f64, |a, v| a.max(*v));
    Cells {
        cells: cells.collect(),
        colors: shade(&values, theme, if high > 0.0 { 1.0 } else { 0.72 }),
        heights: if high > 0.0 {
            values.iter().map(|v| (v / most * high) as f32).collect()
        } else {
            vec![]
        },
        outline: None,
        order: 0,
    }
}

/// Cells around a place.
fn around(lng: f64, lat: f64, resolution: u8, n: usize, theme: usize, high: f64) -> Cells {
    let c = Cell::at(geocore::Coord::from_degrees(lng, lat), resolution).expect("a cell");
    let k = ((n as f64 / 3.0).sqrt() as u32).max(1);
    let mut cells = c.disk(k);
    cells.truncate(n);
    let value =
        |i: usize| ((i as f64 * 0.37).sin() * 0.5 + 0.5) * ((i as f64 * 0.011).cos() * 0.4 + 0.6);
    let values: Vec<f64> = (0..cells.len()).map(value).collect();
    Cells {
        colors: shade(&values, theme, if high > 0.0 { 1.0 } else { 0.72 }),
        heights: values.iter().map(|v| (v * high) as f32).collect(),
        cells,
        outline: None,
        order: 0,
    }
}

/// Between large cities, only to look at the drawing.
fn arcs(n: usize, theme: usize) -> Flows {
    let at = [
        [76.93, 43.24],
        [71.43, 51.13],
        [116.4, 39.9],
        [37.6, 55.75],
        [55.3, 25.2],
        [28.98, 41.0],
        [77.2, 28.6],
        [126.98, 37.56],
        [139.7, 35.7],
        [-0.12, 51.5],
        [2.35, 48.85],
        [-74.0, 40.7],
        [-118.2, 34.0],
        [151.2, -33.9],
        [-46.6, -23.5],
        [18.4, -33.9],
        [103.8, 1.35],
        [59.6, 42.45],
        [52.17, 47.1],
        [-149.9, 61.2],
    ];
    let pair = |i: usize| {
        let (a, b) = (i % at.len(), (i * 7 + i / at.len() + 1) % at.len());
        let b = if a == b { (b + 1) % at.len() } else { b };
        vec![at[a], at[b]]
    };
    let weight = |i: usize| 1.0 + (i * 5 % 7) as f32 * 0.6;
    Flows {
        lines: (0..n).map(pair).collect(),
        arc: true,
        height: 0.2,
        widths: (0..n).map(weight).collect(),
        colors: vec![bytes([0x4cc3ff, 0x0b62c4][theme], 1.0); n],
        speeds: (0..n).map(|i| 25.0 + 12.0 * weight(i)).collect(),
        outline: None,
        order: 0,
    }
}

fn settle(b: &mut Bench, tiles: Option<&Container>, terrain: Option<&Container>) {
    match (tiles, terrain) {
        (t, Some(h)) => b.settle_relief(t, h),
        (Some(t), None) => b.settle(t),
        (None, None) => {
            for _ in 0..100 {
                b.frame(100.0);
                for id in b.engine.wanted().to_vec() {
                    b.engine.tile_empty(id);
                }
                if b.engine.idle() {
                    return;
                }
            }
            panic!("the map never settles");
        }
    }
}

fn draw(args: &[String]) {
    let num = |s: &str| -> f64 { s.parse().expect("a number") };
    let (lng, lat) = (num(&args[2]), num(&args[3]));
    let mut camera = Camera {
        center: World::from_lnglat(lng, lat),
        zoom: num(&args[4]),
        bearing: 0.0,
        pitch: 0.0,
    };
    let options: Vec<(&str, &str)> = args[5..]
        .iter()
        .map(|a| a.split_once('=').unwrap_or((a, "")))
        .collect();
    let get = |k: &str| options.iter().find(|o| o.0 == k).map(|o| o.1);
    let value = |k: &str, d: f64| get(k).map_or(d, num);
    camera.bearing = value("bearing", 0.0);
    camera.pitch = value("pitch", 0.0);
    let size = get("size").map_or([1280, 800], |v| {
        let (w, h) = v.split_once('x').expect("WxH");
        [w, h].map(|v| v.parse().expect("a size"))
    });
    let theme = usize::from(get("theme") == Some("light"));
    let world = Coverage {
        min: World { x: 0.0, y: 0.0 },
        max: World { x: 1.0, y: 1.0 },
        min_zoom: 0,
        max_zoom: 14,
    };
    let mut b = Bench::over(size, value("ratio", 1.0), world);
    let tiles = (args[0] != "-")
        .then(|| Container::open(args[0].as_ref(), FileKind::Tiles).expect("tiles.jgf"));
    let terrain =
        get("terrain").map(|t| Container::open(t.as_ref(), FileKind::Raster).expect("terrain.jgf"));
    let e = &mut b.engine;
    e.set_theme([Theme::Dark, Theme::Light][theme]);
    let mut palette = Palette::default();
    for (_, v) in options.iter().filter(|o| o.0 == "color") {
        let (name, rgb) = v.split_once(':').expect("CLASS:RRGGBB");
        let rgb = u32::from_str_radix(rgb, 16).expect("RRGGBB");
        assert!(palette.set(name, Part::Color, rgb), "unknown class");
    }
    e.set_palette([Theme::Dark, Theme::Light][theme], palette);
    e.set_profile(match get("profile") {
        Some("performance") => Profile::Performance,
        Some("ultra") => Profile::Ultra,
        _ => Profile::Balanced,
    });
    e.set_reduced_motion(get("reduced").is_some());
    if get("globe").is_some() {
        e.set_projection(Projection::Globe);
    }
    if let Some(t) = &terrain {
        common::use_terrain(e, t);
        e.set_relief(Relief {
            shading: true,
            contours: false,
            surface: true,
        });
    }
    e.jump(camera);
    let high = value("high", 0.0);
    if let Some(f) = get("hexes") {
        e.set_hexes("hexes", Some(hexes(&json(f), theme, high)));
    }
    if let Some(v) = get("grid") {
        let (r, n) = v.split_once(':').expect("RESOLUTION:COUNT");
        let (r, n) = (
            r.parse().expect("a resolution"),
            n.parse().expect("a count"),
        );
        e.set_hexes("grid", Some(around(lng, lat, r, n, theme, high)));
    }
    if let Some(n) = get("arcs") {
        e.set_flows("arcs", Some(arcs(num(n) as usize, theme)));
    }
    if let Some(f) = get("lines") {
        let v = json(f);
        let mut lines = Vec::new();
        for f in v["features"].as_array().expect("features") {
            let at = |p: &Value| [0, 1].map(|i| p[i].as_f64().expect("a number"));
            let c = f["geometry"]["coordinates"].as_array().expect("a line");
            lines.push(c.iter().map(at).collect());
        }
        let n = lines.len();
        e.set_flows(
            "lines",
            Some(Flows {
                lines,
                widths: vec![4.0; n],
                colors: vec![bytes([0xffb454, 0xb45309][theme], 1.0); n],
                speeds: vec![60.0; n],
                ..Flows::default()
            }),
        );
    }
    if let Some(f) = get("heat") {
        let c = hexes(&json(f), theme, 1.0);
        let of = |i: usize| {
            let [r, g, b] = rgb(RAMPS[theme][i]);
            [r, g, b, 0.85]
        };
        e.set_heat(
            "heat",
            Some(Points {
                points: c
                    .cells
                    .iter()
                    .map(|c| [c.center().lon_deg(), c.center().lat_deg()])
                    .collect(),
                weights: c.heights,
                radius: value("radius", 30.0),
                ramp: (0..6).map(of).collect(),
                order: 0,
            }),
        );
    }
    if let Some(f) = get("wind") {
        e.set_wind(Some(field(f)), None, value("density", 1.0), 0.0);
    }
    settle(&mut b, tiles.as_ref(), terrain.as_ref());
    if let Some(f) = get("next") {
        b.engine.set_wind(Some(field(f)), None, 1.0, 800.0);
    }
    for _ in 0..(value("after", 1000.0) / 33.0) as u32 {
        b.frame(33.0);
    }
    common::write_png(args[1].as_ref(), b.picture(), b.pixels());
    eprintln!(
        "{:.1} MB on GPU, idle {}, ambient {}",
        b.engine.gpu_bytes() as f64 / 1e6,
        b.engine.idle(),
        b.engine.ambient()
    );
}

fn line(name: &str, mut ms: Vec<f64>) {
    ms.sort_by(f64::total_cmp);
    let q = |p: f64| ms[((ms.len() - 1) as f64 * p) as usize];
    println!(
        "{name:<44} n {:>4}  p50 {:>7.3}  p95 {:>7.3}  max {:>7.3} ms",
        ms.len(),
        q(0.5),
        q(0.95),
        q(1.0)
    );
}

/// The processor's share of whole frames without a map below, at rest and with
/// a moving camera, next to those without effects.
fn bench() {
    println!(
        "CPU side of a frame, 1440x900, no tiles; the graphics device draws in software and is waited for"
    );
    let globe = |e: &mut mapengine::engine::Engine, on: bool| {
        e.set_projection(if on {
            Projection::Globe
        } else {
            Projection::Mercator
        });
    };
    let (c, r) = (721, 361);
    let wave = |i: usize, k: f32| {
        ((i % c) as f32 * 0.03 * k).sin() * 14.0 + ((i / c) as f32 * 0.05).cos() * 8.0
    };
    let speeds = |k| -> Vec<f32> { (0..c * r).map(|i| wave(i, k)).collect() };
    let whole = Field::new(
        [-180.0, -90.0, 180.0, 90.0],
        c,
        r,
        &speeds(1.0),
        &speeds(1.7),
    )
    .unwrap();
    type Set<'a> = Box<dyn Fn(&mut mapengine::engine::Engine) + 'a>;
    let wind = |p: Profile| -> Set {
        let f = whole.clone();
        Box::new(move |e| {
            e.set_profile(p);
            e.set_wind(Some(f.clone()), None, 1.0, 0.0);
        })
    };
    let cells = |n, high| -> Set {
        Box::new(move |e| {
            e.set_profile(Profile::Ultra);
            e.set_hexes("a", Some(around(71.4, 51.1, 5, n, 0, high)));
        })
    };
    let cases: Vec<(&str, bool, f64, f64, Set)> = vec![
        ("nothing", false, 4.0, 40.0, Box::new(|_| {})),
        (
            "wind, arrows (performance)",
            false,
            4.0,
            40.0,
            wind(Profile::Performance),
        ),
        (
            "wind, 2000 (balanced)",
            false,
            4.0,
            40.0,
            wind(Profile::Balanced),
        ),
        ("wind, 6000 (ultra)", false, 4.0, 40.0, wind(Profile::Ultra)),
        (
            "wind, 6000 on the globe",
            true,
            2.5,
            0.0,
            wind(Profile::Ultra),
        ),
        ("20 000 cells, flat", false, 5.0, 0.0, cells(20_000, 0.0)),
        ("20 000 columns", false, 5.0, 50.0, cells(20_000, 60_000.0)),
        (
            "2000 flows",
            false,
            2.0,
            40.0,
            Box::new(|e| e.set_flows("a", Some(arcs(2000, 0)))),
        ),
        (
            "2000 flows on the globe",
            true,
            2.0,
            0.0,
            Box::new(|e| e.set_flows("a", Some(arcs(2000, 0)))),
        ),
    ];
    for (name, round, zoom, pitch, set) in &cases {
        // Few pixels: a software GPU would take minutes for the rest.
        let mut b = Bench::new([1440, 900], 0.25);
        globe(&mut b.engine, *round);
        let mut c = Camera {
            center: World::from_lnglat(71.4, 51.1),
            zoom: *zoom,
            bearing: 0.0,
            pitch: *pitch,
        };
        b.engine.jump(c);
        settle(&mut b, None, None);
        b.finish();
        let t = Instant::now();
        set(&mut b.engine);
        b.frame(16.6);
        let first = t.elapsed().as_secs_f64() * 1e3;
        settle(&mut b, None, None);
        b.finish();
        let (mut still, mut moving, mut find) = (vec![], vec![], vec![]);
        for i in 0..160 {
            let list = if i < 80 { &mut still } else { &mut moving };
            if i >= 80 {
                c.center.x += 1.0 / (512.0 * zoom.exp2());
                b.engine.ease(c, b.now, 1000.0);
            }
            let t = Instant::now();
            b.frame(16.6);
            list.push(t.elapsed().as_secs_f64() * 1e3);
            b.finish();
            let t = Instant::now();
            b.engine.thematic_at([720.0, 450.0], 4.0);
            find.push(t.elapsed().as_secs_f64() * 1e3);
        }
        println!(
            "{name}: set and first frame {first:.1} ms, {:.2} MB on the GPU",
            b.engine.gpu_bytes() as f64 / 1e6
        );
        line("  at rest", still);
        line("  moving", moving);
        line("  query", find);
        if b.engine.has_effect::<Wind>() {
            let w = b.engine.effect::<Wind>(|_| unreachable!());
            println!(
                "  {} particles, {:.2} MB in memory",
                w.count(),
                w.memory() as f64 / 1e6
            );
        }
        let _ = b.engine.has_effect::<Flow>();
    }
    for n in [1_000usize, 100_000] {
        for radius in [30.0, 200.0] {
            let mut b = Bench::new([1440, 900], 0.25);
            b.engine.jump(Camera {
                center: World::from_lnglat(71.4, 51.1),
                zoom: 5.0,
                bearing: 0.0,
                pitch: 0.0,
            });
            settle(&mut b, None, None);
            b.finish();
            let at = |i: usize| {
                [
                    71.4 + (i as f64 * 1.7).sin() * 12.0,
                    51.1 + (i as f64 * 0.77).cos() * 7.0,
                ]
            };
            b.engine.set_heat(
                "a",
                Some(Points {
                    points: (0..n).map(at).collect(),
                    radius,
                    ramp: vec![[0.1, 0.2, 0.5, 1.0], [0.9, 0.95, 1.0, 1.0]],
                    ..Points::default()
                }),
            );
            let t = Instant::now();
            b.frame(16.6);
            println!(
                "heat of {n} points, radius {radius}: {:.1} ms once",
                t.elapsed().as_secs_f64() * 1e3
            );
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("draw") if args.len() > 5 => draw(&args[1..]),
        Some("bench") => bench(),
        _ => {
            eprintln!(
                "usage: map_effects draw TILES.jgf OUT.png LNG LAT ZOOM [key=value…] | bench"
            );
            std::process::exit(2);
        }
    }
}
