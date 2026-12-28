//! Draws another body than the Earth to a PNG without a window.
//!
//! body_snapshot DATASET_DIR OUT.png LNG LAT ZOOM [bearing=0] [pitch=0]
//!          [size=1280x800] [ratio=1] [plane] [sun=LNG,LAT] [shadows]
//!          [surface] [contours] [bare] (no names) [profile=ultra|performance]
//!          [earth=LNG,LAT,DEGREES,PHASE,METRES] (on the sky)
//!          [stars=FILE] [time=SECONDS] [fly=METRES,K] (5 degrees to the bearing)
//!          [radius=1737400] [frames=N] (draws N more frames, tells the time)
//!          [turn=0.2] [pan=0] (degrees a frame of these)
//!
//! The directory has `terrain.jgf` and, for the poles, `terrain-north.jgf` and
//! `terrain-south.jgf`, and the same files of `tiles` for the names. Pictures
//! are not drawn here.

use geocore::Frame;
use geoformat::{Container, FileKind};
use mapengine::axes::Turn;
use mapengine::camera::{Place, Projection, World};
use mapengine::cover::Coverage;
use mapengine::effects::Profile;
use mapengine::effects::orb::Distant;
use mapengine::effects::sky::{SkyLook, stars};
use mapengine::engine::Waypoint;
use mapengine::relief::Relief;
use mapengine::sun::Sun;
use std::path::Path;

#[path = "../tests/common/mod.rs"]
mod common;
use common::Bench;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [dir, out, lng, lat, zoom, rest @ ..] = &args[..] else {
        panic!("body_snapshot DATASET_DIR OUT.png LNG LAT ZOOM …");
    };
    let word = |name: &str| rest.iter().any(|a| a == name);
    let text = |name: &str| {
        rest.iter()
            .find_map(|a| a.strip_prefix(name)?.strip_prefix('='))
    };
    let list = |name: &str, by: char| -> Option<Vec<f64>> {
        let all = text(name)?.split(by).map(|v| v.parse().expect(name));
        Some(all.collect())
    };
    let number = |name: &str, d: f64| list(name, ',').map_or(d, |v| v[0]);
    let size = list("size", 'x').unwrap_or(vec![1280.0, 800.0]);

    let open = |kind: &str, what: FileKind| {
        ["", "-north", "-south"].map(|f| {
            let path = Path::new(dir).join(format!("{kind}{f}.jgf"));
            Container::open(&path, what).unwrap_or_else(|e| panic!("{path:?}: {e}"))
        })
    };
    let files = open("terrain", FileKind::Raster);
    let named = open("tiles", FileKind::Tiles);
    let heights = files
        .each_ref()
        .map(|f| f.blobs(geoformat::raster::BLOBS).expect("heights"));
    let names = named
        .each_ref()
        .map(|f| f.blobs(geoformat::tile::BLOBS).expect("tiles"));
    let deepest = |r: &geoformat::container::BlobReader| {
        let mut z = 0;
        r.sizes(|k, _| z = z.max(geocore::TileId::from_key(k).map_or(0, |t| t.z)))
            .expect("a readable index");
        z
    };
    let last = heights.each_ref().map(deepest);
    let deep = names.each_ref().map(deepest);

    let data = Coverage {
        min: World { x: 0.0, y: 0.0 },
        max: World { x: 1.0, y: 1.0 },
        min_zoom: 0,
        max_zoom: deep[0],
    };
    let mut b = Bench::over([size[0] as u32, size[1] as u32], number("ratio", 1.0), data);
    let e = &mut b.engine;
    e.set_body(number("radius", 1_737_400.0));
    e.set_projection(if word("plane") {
        Projection::Mercator
    } else {
        Projection::Globe
    });
    e.set_reduced_motion(true);
    e.set_profile(match text("profile") {
        Some("ultra") => Profile::Ultra,
        Some("performance") => Profile::Performance,
        _ => Profile::Balanced,
    });
    e.set_terrain(data.min, data.max, last[0]);
    for (f, last) in [(Frame::North, last[1]), (Frame::South, last[2])] {
        e.add_frame(f, deep[f as usize]);
        e.add_terrain_frame(f, last);
    }
    e.set_relief(Relief {
        shading: true,
        contours: word("contours"),
        surface: word("surface"),
    });
    if let Some(s) = list("sun", ',') {
        e.set_sun(Some(Sun {
            lng: s[0],
            lat: s[1],
        }));
    }
    e.set_relief_shadows(word("shadows"));
    if let Some(v) = list("earth", ',') {
        let b = Distant {
            lng: v[0],
            lat: v[1],
            size: v[2],
            phase: v[3],
            distance: v.get(4).copied(),
        };
        e.set_body_in_sky("earth", Some(b));
    }
    if let Some(f) = text("stars") {
        e.set_sky(Some(SkyLook {
            haze: false,
            stars: true,
        }));
        let all = std::fs::read(f).expect("stars");
        e.set_stars(stars(&all).expect("a catalogue"));
        e.set_turn(Turn::of("moon", number("time", 0.0)));
    }
    let at = Place {
        lng: lng.parse().expect("longitude"),
        lat: lat.parse().expect("latitude"),
        zoom: zoom.parse().expect("zoom"),
        bearing: number("bearing", 0.0),
        pitch: number("pitch", 0.0),
    };
    let way: Vec<Waypoint> = (0..=20)
        .map(|i| {
            let (d, (s, c)) = (f64::from(i) * 0.25, at.bearing.to_radians().sin_cos());
            Waypoint {
                lng: at.lng + d * s / at.lat.to_radians().cos(),
                lat: at.lat + d * c,
                altitude: number("fly", 0.0),
            }
        })
        .collect();
    let fly = list("fly", ',').map(|v| v[1]);
    match fly {
        Some(k) => e.fly_over(&way, k),
        None => e.jump_to(at),
    }

    let load = |b: &mut Bench| {
        let all: Vec<Frame> = b.engine.frames().collect();
        for f in all {
            b.engine.within(f, |e| {
                for id in e.wanted().to_vec() {
                    match names[f as usize].get(id.key()).expect("read") {
                        Some(t) if !word("bare") => {
                            e.tile_blob(id, t.to_vec()).expect("a valid tile");
                        }
                        _ => e.tile_empty(id),
                    }
                }
                for id in e.terrain_wanted().to_vec() {
                    match heights[f as usize].get(id.key()).expect("read") {
                        Some(h) => e.terrain_blob(id, h).expect("valid heights"),
                        None => e.terrain_ready(id, None),
                    }
                }
                for id in e.contours_wanted().to_vec() {
                    e.contours_ready(id, None);
                }
            });
        }
    };
    let mut frames = 0;
    loop {
        b.frame(100.0);
        frames += 1;
        if let Some(k) = fly {
            b.engine.fly_over(&way, k);
            b.engine.rest();
        }
        assert!(frames < 400, "the map never settles");
        load(&mut b);
        if b.engine.idle() || fly.is_some() && b.engine.complete() && frames > 60 {
            break;
        }
    }
    let more = number("frames", 0.0) as u32;
    if more > 0 {
        b.finish();
        let start = std::time::Instant::now();
        for i in 0..more {
            let mut p = at;
            p.bearing += f64::from(i) * number("turn", 0.2);
            p.lng += f64::from(i) * number("pan", 0.0);
            b.engine.jump_to(p);
            b.frame(16.0);
            b.finish();
            load(&mut b);
        }
        let ms = start.elapsed().as_secs_f64() * 1000.0 / f64::from(more);
        println!("{ms:.1} ms a frame in motion");
    }
    println!(
        "{} after {frames} frames, {:.0} MiB on the GPU",
        b.engine.body_frame().id(),
        b.engine.gpu_bytes() as f64 / 1_048_576.0
    );
    common::write_png(Path::new(out), b.picture(), b.pixels());
}
