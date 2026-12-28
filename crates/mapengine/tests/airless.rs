//! A body without air under its Sun: where the night begins, where a mountain
//! throws its shadow, where another body stands on the sky, flights. The ground
//! is synthetic, the sphere is that of the Moon.

use geocore::{Frame, TileId};
use geoformat::raster::{CELLS, HeightTile, SAMPLES};
use mapengine::axes::Turn;
use mapengine::camera::{Place, Projection, World};
use mapengine::cover::Coverage;
use mapengine::effects::Profile;
use mapengine::effects::orb::Distant;
use mapengine::effects::sky::{SkyLook, Star};
use mapengine::engine::Waypoint;
use mapengine::relief::Relief;
use mapengine::style::Theme;
use mapengine::sun::Sun;

mod common;
use common::Bench;

const RADIUS: f64 = 1_737_400.0;
const SIZE: usize = 400;
const MAX_ZOOM: u8 = 7;
const SURFACE: Relief = Relief {
    shading: true,
    contours: false,
    surface: true,
};
type Land = fn(f64, f64) -> f64;

fn unit(lng: f64, lat: f64) -> [f64; 3] {
    let ((sl, cl), (sp, cp)) = (lng.to_radians().sin_cos(), lat.to_radians().sin_cos());
    [cp * cl, cp * sl, sp]
}

/// Between two places, degrees.
fn angle(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (a, b) = (unit(a.0, a.1), unit(b.0, b.1));
    let dot: f64 = (0..3).map(|i| a[i] * b[i]).sum();
    dot.clamp(-1.0, 1.0).acos().to_degrees()
}

fn flat(_: f64, _: f64) -> f64 {
    0.0
}

const PEAK: f64 = 4000.0;

/// A cone in 0, 0 with a foot of 10 km around it.
fn cone(lng: f64, lat: f64) -> f64 {
    let far = angle((lng, lat), (0.0, 0.0)).to_radians() * RADIUS;
    PEAK * (1.0 - far / 10_000.0).max(0.0)
}

fn rolling(lng: f64, lat: f64) -> f64 {
    let v = unit(lng, lat).map(|v| v * 300.0);
    1200.0 * (v[0].sin() * v[1].cos() + v[2].sin() * v[0].cos())
}

fn place(lng: f64, lat: f64, zoom: f64, bearing: f64, pitch: f64) -> Place {
    Place {
        lng,
        lat,
        zoom,
        bearing,
        pitch,
    }
}

fn bench(at: Place) -> Bench {
    let data = Coverage {
        min: World { x: 0.0, y: 0.0 },
        max: World { x: 1.0, y: 1.0 },
        min_zoom: 0,
        max_zoom: MAX_ZOOM,
    };
    let mut b = Bench::over([SIZE as u32; 2], 1.0, data);
    let e = &mut b.engine;
    e.set_body(RADIUS);
    e.set_projection(Projection::Globe);
    e.set_theme(Theme::Dark);
    e.set_reduced_motion(true);
    for f in [Frame::North, Frame::South] {
        e.add_frame(f, MAX_ZOOM);
    }
    e.set_terrain(data.min, data.max, MAX_ZOOM);
    for f in [Frame::North, Frame::South] {
        e.add_terrain_frame(f, MAX_ZOOM);
    }
    e.set_relief(SURFACE);
    e.jump_to(at);
    b
}

fn heights(f: Frame, id: TileId, land: Land) -> Vec<u8> {
    let n = f64::from(1u32 << id.z);
    let mut h = Vec::with_capacity(SAMPLES * SAMPLES);
    for j in 0..SAMPLES {
        for i in 0..SAMPLES {
            let k = |t: u32, i: usize| (f64::from(t) + i as f64 / CELLS as f64) / n;
            let w = World {
                x: k(id.x, i),
                y: k(id.y, j),
            };
            let (lng, lat) = w.from_frame(f);
            h.push(land(lng, lat) as f32);
        }
    }
    HeightTile::new(h).unwrap().encode(20, 1).unwrap()
}

fn feed(b: &mut Bench, land: Land) {
    let frames: Vec<Frame> = b.engine.frames().collect();
    for f in frames {
        b.engine.within(f, |e| {
            for id in e.wanted().to_vec() {
                e.tile_empty(id);
            }
            for id in e.terrain_wanted().to_vec() {
                e.terrain_blob(id, &heights(f, id, land)).unwrap();
            }
        });
    }
}

fn settle(b: &mut Bench, land: Land) {
    for _ in 0..300 {
        b.frame(100.0);
        feed(b, land);
        if b.engine.idle() {
            return;
        }
    }
    panic!("the map never settles");
}

/// Mean light of a pixel.
fn light(px: &[u8], s: [f64; 2]) -> f64 {
    let k = (s[1] as usize * SIZE + s[0] as usize) * 4;
    px[k..k + 3].iter().map(|v| f64::from(*v)).sum::<f64>() / 3.0
}

fn on_screen(b: &Bench, lng: f64, lat: f64) -> Option<[f64; 2]> {
    let s = b.engine.view().project(b.engine.at(lng, lat))?;
    let inside = s.iter().all(|v| (2.0..SIZE as f64 - 2.0).contains(v));
    inside.then_some(s)
}

#[test]
fn the_night_begins_where_the_sun_sets() {
    for (sun, at) in [
        ((60.0, 10.0), (-30.0, 0.0)),
        ((-100.0, -1.5), (170.0, 20.0)),
        ((20.0, 1.5), (40.0, -88.0)),
    ] {
        let mut b = bench(place(at.0, at.1, 1.5, 25.0, 0.0));
        b.engine.set_sun(Some(Sun {
            lng: sun.0,
            lat: sun.1,
        }));
        b.engine.set_relief_shadows(true);
        settle(&mut b, flat);
        let px = b.picture();
        let (mut day, mut night) = (0, 0);
        for i in 0..72 {
            for j in 0..36 {
                let p = (f64::from(i) * 5.0 - 180.0, f64::from(j) * 5.0 - 87.5);
                // At the edge of the globe a pixel is half sky.
                if angle(p, at) > 65.0 {
                    continue;
                }
                let Some(s) = on_screen(&b, p.0, p.1) else {
                    continue;
                };
                let (far, l) = (angle(p, sun), light(&px, s));
                if far > 91.5 {
                    assert!(l < 24.0, "{sun:?} {p:?} {far}: {l}");
                    night += 1;
                } else if far < 87.0 {
                    assert!(l > 30.0, "{sun:?} {p:?} {far}: {l}");
                    day += 1;
                }
            }
        }
        assert!(day > 60 && night > 60, "{day} {night}");
    }
}

/// How far from the top of the cone its shadow ends on the sphere, metres:
/// the ray over the top is followed down to the ground.
fn shadow(elevation: f64) -> f64 {
    let (sin, cos) = elevation.to_radians().sin_cos();
    let top = RADIUS + PEAK;
    let half = top * sin;
    let t = half - (half * half - (top * top - RADIUS * RADIUS)).sqrt();
    (t * cos).atan2(top - t * sin) * RADIUS
}

#[test]
fn a_mountain_throws_its_shadow_away_from_the_sun_and_so_far() {
    // The Sun is in the east, then in the south.
    for (sun, side) in [((1.0, 0.0), (-1.0, 0.0)), ((0.0, -1.0), (0.0, 1.0))] {
        for elevation in [10.0, 15.0] {
            for pitch in [0.0, 40.0] {
                let mut b = bench(place(0.0, 0.0, 6.6, 0.0, pitch));
                let far = 90.0 - elevation;
                b.engine.set_sun(Some(Sun {
                    lng: sun.0 * far,
                    lat: sun.1 * far,
                }));
                let track = |b: &Bench, side: (f64, f64)| -> Vec<(f64, f64)> {
                    let px = b.picture();
                    (11..45)
                        .filter_map(|km| {
                            let d = (f64::from(km) * 1000.0 / RADIUS).to_degrees();
                            let s = on_screen(b, side.0 * d, side.1 * d)?;
                            Some((f64::from(km) * 1000.0, light(&px, s)))
                        })
                        .collect()
                };
                settle(&mut b, cone);
                // Without shadows only the slopes are dark.
                let bare = track(&b, side);
                assert!(bare.iter().all(|p| p.1 > 28.0), "{bare:?}");
                b.engine.set_relief_shadows(true);
                settle(&mut b, cone);
                let dark = track(&b, side);
                let want = shadow(elevation);
                let end = dark.iter().find(|p| p.1 > 26.0).map_or(f64::MAX, |p| p.0);
                assert!(
                    (end - want).abs() < want * 0.08 + 700.0,
                    "{side:?} {elevation} {pitch}: ends at {end}, not at {want}: {dark:?}"
                );
                let lit = track(&b, (-side.0, -side.1));
                assert!(lit.iter().all(|p| p.1 > 28.0), "{side:?}: {lit:?}");
            }
        }
    }
}

#[test]
fn the_performance_profile_has_no_shadows() {
    let mut b = bench(place(0.0, 0.0, 6.6, 0.0, 0.0));
    b.engine.set_sun(Some(Sun {
        lng: 80.0,
        lat: 0.0,
    }));
    b.engine.set_profile(Profile::Performance);
    settle(&mut b, cone);
    let bare = b.picture();
    b.engine.set_relief_shadows(true);
    settle(&mut b, cone);
    assert!(bare == b.picture());
}

/// Bluish pixels: the ground and the stars are grey. Centre, number, and the
/// light on both halves.
fn orb(px: &[u8]) -> ([f64; 2], usize) {
    let (mut at, mut n) = ([0.0; 2], 0usize);
    for (i, p) in px.chunks(4).enumerate() {
        if i32::from(p[2]) - i32::from(p[0]) > 12 {
            at = [at[0] + (i % SIZE) as f64, at[1] + (i / SIZE) as f64];
            n += 1;
        }
    }
    (at.map(|v| v / n.max(1) as f64 + 0.5), n)
}

#[test]
fn another_body_stands_in_its_place_and_phase() {
    // The camera looks to the north, and there the Earth stands so high.
    let high: f64 = 4.0;
    let pitch: f64 = 84.0;
    let mut b = bench(place(0.0, 0.0, 9.0, 0.0, pitch));
    b.engine.set_sun(Some(Sun {
        lng: 60.0,
        lat: 0.0,
    }));
    let mut earth = Distant {
        lng: 0.0,
        lat: 90.0 - high,
        size: 6.0,
        phase: 1.0,
        distance: None,
    };
    let d = b.engine.view().distance;
    let centre = SIZE as f64 / 2.0;
    let y = |up: f64| centre - d * (up + 90.0 - pitch).to_radians().tan();
    let mut seen = Vec::new();
    for phase in [1.0, 0.5, 0.25] {
        earth.phase = phase;
        b.engine.set_body_in_sky("earth", Some(earth));
        settle(&mut b, flat);
        seen.push(orb(&b.picture()));
    }
    let (at, whole) = seen[0];
    let want = [centre, (y(high - 3.0) + y(high + 3.0)) / 2.0];
    let off = (at[0] - want[0]).hypot(at[1] - want[1]);
    assert!(off < 2.0, "{at:?}, not {want:?}");
    let disc = std::f64::consts::PI / 4.0 * (y(high - 3.0) - y(high + 3.0)).powi(2);
    assert!((whole as f64 / disc - 1.0).abs() < 0.15, "{whole} {disc}");
    // The Sun is on the right.
    for (i, phase) in [(1, 0.5), (2, 0.25)] {
        let (p, n) = seen[i];
        let share = n as f64 / whole as f64;
        assert!((share - phase).abs() < 0.08, "{phase}: {share}");
        assert!(p[0] > at[0] + 3.0, "{phase}: {p:?}");
    }
    // Under the horizon there is nothing.
    earth.lat = 100.0 - 180.0;
    b.engine.set_body_in_sky("earth", Some(earth));
    settle(&mut b, flat);
    assert_eq!(orb(&b.picture()).1, 0);
}

#[test]
fn what_is_switched_off_leaves_nothing() {
    for at in [
        place(3.0, 10.0, 2.0, 0.0, 30.0),
        place(0.0, 0.3, 9.0, 0.0, 80.0),
    ] {
        let mut b = bench(at);
        settle(&mut b, cone);
        let before = b.picture();
        let e = &mut b.engine;
        e.set_sun(Some(Sun {
            lng: 70.0,
            lat: 1.0,
        }));
        e.set_relief_shadows(true);
        e.set_sky(Some(SkyLook {
            haze: false,
            stars: true,
        }));
        e.set_stars(vec![Star {
            ascension: 1.0,
            declination: 0.2,
            magnitude: 0.0,
            tint: 0.0,
        }]);
        e.set_turn(Turn::of("moon", 1_577_793_600.0));
        let earth = Distant {
            lng: 0.0,
            lat: 78.0,
            size: 2.0,
            phase: 0.7,
            distance: Some(3.8e8),
        };
        e.set_body_in_sky("earth", Some(earth));
        settle(&mut b, cone);
        assert!(before != b.picture());
        let e = &mut b.engine;
        e.set_sun(None);
        e.set_relief_shadows(false);
        e.set_sky(None);
        e.set_turn(None);
        e.set_body_in_sky("earth", None);
        settle(&mut b, cone);
        assert!(before == b.picture(), "{at:?}");
    }
}

#[test]
fn the_earth_has_none_of_it() {
    let mut b = Bench::new([200; 2], 1.0);
    let draw = |b: &mut Bench| {
        for _ in 0..200 {
            b.frame(100.0);
            for id in b.engine.wanted().to_vec() {
                b.engine.tile_empty(id);
            }
            if b.engine.idle() {
                return b.picture();
            }
        }
        panic!("the map never settles");
    };
    let before = draw(&mut b);
    let earth = Distant {
        lng: 0.0,
        lat: 0.0,
        size: 60.0,
        phase: 1.0,
        distance: None,
    };
    let e = &mut b.engine;
    e.set_relief_shadows(true);
    e.set_body_in_sky("earth", Some(earth));
    e.set_turn(Turn::of("moon", 0.0));
    let way = [0.0, 5.0].map(|lng| Waypoint {
        lng,
        lat: 45.0,
        altitude: 1000.0,
    });
    e.fly_over(&way, 0.5);
    assert!(e.flight_start(&way).is_none() && !e.guided());
    assert!(before == draw(&mut b));
}

#[test]
fn a_camera_on_the_ground_is_never_in_it() {
    let mut b = bench(place(3.0, 12.0, 11.0, 0.0, 86.0));
    settle(&mut b, rolling);
    for i in 0..40 {
        // A hand pulls the map, and every frame counts.
        b.engine.drag([200.0, 300.0], [215.0, 330.0]);
        b.frame(16.0);
        feed(&mut b, rolling);
        let up = b.engine.eye_over_ground();
        assert!(up > 0.0, "step {i}: {up} m");
    }
    settle(&mut b, rolling);
    assert!(b.engine.eye_over_ground() > 0.0);
    assert!(b.engine.place().pitch > 80.0);
}

#[test]
fn a_flight_keeps_its_height_over_the_ground() {
    let way: Vec<Waypoint> = (0..=20)
        .map(|i| Waypoint {
            lng: f64::from(i) * 0.4,
            lat: 20.0 + f64::from(i) * 0.1,
            altitude: 12_000.0,
        })
        .collect();
    let mut b = bench(place(0.0, 20.0, 7.0, 0.0, 0.0));
    let e = &b.engine;
    let ms = e.flight_time(&way);
    // 250 km with 7.2 km a second.
    assert!((25_000.0..45_000.0).contains(&ms), "{ms}");
    let start = e.flight_start(&way).unwrap();
    assert!(
        start.pitch > 70.0 && (start.bearing - 75.0).abs() < 10.0,
        "{start:?}"
    );
    let mut last: Option<[f64; 3]> = None;
    for i in 0..=60 {
        let k = f64::from(i) / 60.0;
        b.engine.fly_over(&way, k);
        b.frame(16.0);
        feed(&mut b, rolling);
        // What it sees is here before the next step.
        b.engine.rest();
        settle(&mut b, rolling);
        assert!(b.engine.guided());
        let up = b.engine.eye_over_ground();
        // The ground is smoothed, hills of 1200 m stay under it.
        assert!((up - 12_000.0).abs() < 2_500.0, "{k}: {up}");
        let p = b.engine.place();
        let now = unit(p.lng, p.lat);
        if let Some(l) = last {
            let step = (0..3).map(|i| (now[i] - l[i]).powi(2)).sum::<f64>().sqrt();
            assert!(step < 0.01, "{k}: {step}");
        }
        last = Some(now);
    }
    // Somebody takes the camera: it stays where it is.
    b.engine.stop();
    assert!(!b.engine.guided());
    let p = b.engine.place();
    settle(&mut b, rolling);
    assert_eq!(b.engine.place(), p);
}

#[test]
fn the_ground_in_motion_is_that_of_a_still_map() {
    for (zoom, pitch) in [(8.0, 60.0), (10.0, 84.0)] {
        let mut b = bench(place(3.0, 12.0, zoom, 20.0, pitch));
        b.engine.set_sun(Some(Sun {
            lng: 70.0,
            lat: 5.0,
        }));
        b.engine.set_relief_shadows(true);
        settle(&mut b, rolling);
        let mut moving = Vec::new();
        for _ in 0..12 {
            b.engine.drag([200.0, 300.0], [206.0, 304.0]);
            b.frame(16.0);
            feed(&mut b, rolling);
            b.engine.adjust([200.0, 250.0], 0.01, 0.5, 0.0);
            b.frame(16.0);
            feed(&mut b, rolling);
            moving = b.picture();
        }
        let base = b.engine.eye_over_ground();
        settle(&mut b, rolling);
        // The camera also comes to the height of the ground meanwhile.
        let still = b.picture();
        let far = |a: &[u8], b: &[u8]| {
            let sum: f64 = a
                .iter()
                .zip(b)
                .map(|(a, b)| f64::from(a.abs_diff(*b)))
                .sum();
            sum / a.len() as f64
        };
        let off = far(&moving, &still);
        assert!(off < 2.5, "{zoom} {pitch}: {off}, {base}");
        // Nothing of the way here is left.
        let (at, over) = (b.engine.place(), b.engine.eye_over_ground());
        b.engine.jump_to(place(60.0, -20.0, 3.0, 0.0, 0.0));
        settle(&mut b, rolling);
        b.engine.jump_to(at);
        settle(&mut b, rolling);
        let off = far(&b.picture(), &still);
        let now = b.engine.eye_over_ground();
        assert!(off < 1.0, "{zoom} {pitch}: {off}, {over} {now}");
    }
}
