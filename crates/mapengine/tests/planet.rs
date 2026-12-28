//! Another body than the Earth: a sphere with synthetic ground, drawn without a
//! window. The colours and heights are functions of the true place, so every
//! frame has to show the same.

use geocore::{Class, FeatureId, Frame, TileId};
use geoformat::raster::{CELLS, HeightTile, SAMPLES};
use geoformat::tile::{Tile, TileFeature, TileGeom, TileLayer, Value, keys};
use mapengine::camera::{Place, Projection, View, World};
use mapengine::cover::Coverage;
use mapengine::engine::PlanetLayer;
use mapengine::relief::Relief;

mod common;
use common::Bench;

const RADIUS: f64 = 1_737_400.0;
const SIZE: usize = 400;
const EDGE: usize = 256;
const MAX_ZOOM: u8 = 7;

fn color(lng: f64, lat: f64) -> [f64; 3] {
    let ((sl, cl), (sp, cp)) = (lng.to_radians().sin_cos(), lat.to_radians().sin_cos());
    [cp * cl, cp * sl, sp].map(|v| 128.0 + 100.0 * v)
}

fn height(lng: f64, lat: f64) -> f64 {
    let ((sl, cl), (sp, cp)) = (lng.to_radians().sin_cos(), lat.to_radians().sin_cos());
    let v = [cp * cl, cp * sl, sp].map(|v| v * 40.0);
    2000.0 * (v[0].sin() * v[1].cos() + v[2].sin() * v[0].cos())
}

/// Hills and spots of a few kilometres, for near views.
fn spotted(lng: f64, lat: f64) -> [f64; 3] {
    let ((sl, cl), (sp, cp)) = (lng.to_radians().sin_cos(), lat.to_radians().sin_cos());
    [cp * cl, cp * sl, sp].map(|v| 128.0 + 100.0 * (v * 900.0).sin())
}

fn hilly(lng: f64, lat: f64) -> f64 {
    let ((sl, cl), (sp, cp)) = (lng.to_radians().sin_cos(), lat.to_radians().sin_cos());
    let v = [cp * cl, cp * sl, sp].map(|v| v * 700.0);
    700.0 * (v[0].sin() * v[1].cos() + v[2].sin() * v[0].cos())
}

type Paint = fn(f64, f64) -> [f64; 3];
type Land = fn(f64, f64) -> f64;

/// True longitude and latitude of a part of a tile.
fn spot(f: Frame, id: TileId, u: f64, v: f64) -> (f64, f64) {
    let n = f64::from(1u32 << id.z);
    let w = World {
        x: (f64::from(id.x) + u) / n,
        y: (f64::from(id.y) + v) / n,
    };
    w.from_frame(f)
}

fn painted(f: Frame, id: TileId, paint: Paint) -> Vec<u8> {
    let mut out = Vec::with_capacity(EDGE * EDGE * 4);
    for j in 0..EDGE {
        for i in 0..EDGE {
            let k = |i: usize| (i as f64 + 0.5) / EDGE as f64;
            let (lng, lat) = spot(f, id, k(i), k(j));
            out.extend(paint(lng, lat).map(|c| c.round() as u8));
            out.push(255);
        }
    }
    out
}

fn heights(f: Frame, id: TileId, land: Land) -> Vec<u8> {
    let mut h = Vec::with_capacity(SAMPLES * SAMPLES);
    for j in 0..SAMPLES {
        for i in 0..SAMPLES {
            let k = |i: usize| i as f64 / CELLS as f64;
            let (lng, lat) = spot(f, id, k(i), k(j));
            h.push(land(lng, lat) as f32);
        }
    }
    HeightTile::new(h).unwrap().encode(10, 1).unwrap()
}

fn place(lng: f64, lat: f64, zoom: f64) -> Place {
    Place {
        lng,
        lat,
        zoom,
        bearing: 0.0,
        pitch: 0.0,
    }
}

fn bench(at: Place, painted: bool, relief: Option<Relief>) -> Bench {
    bench_of([MAX_ZOOM; 2], at, painted, relief)
}

/// `deepest`: of the heights and the picture in the main frame and at the poles.
fn bench_of([main, polar]: [u8; 2], at: Place, painted: bool, relief: Option<Relief>) -> Bench {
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
    e.set_reduced_motion(true);
    for f in [Frame::North, Frame::South] {
        e.add_frame(f, MAX_ZOOM);
    }
    if let Some(r) = relief {
        e.set_terrain(data.min, data.max, main);
        for f in [Frame::North, Frame::South] {
            e.add_terrain_frame(f, polar);
        }
        e.set_relief(r);
    }
    if painted {
        let layer = PlanetLayer {
            zooms: [main, polar, polar].map(|z| Some([0, z])),
            opacity: 1.0,
            order: 0,
        };
        e.set_planet_layer("ground", Some(layer), true);
    }
    e.jump_to(at);
    b
}

fn settle(b: &mut Bench) {
    settle_on(b, color, height);
}

fn settle_on(b: &mut Bench, paint: Paint, land: Land) {
    for _ in 0..300 {
        b.frame(100.0);
        let frames: Vec<Frame> = b.engine.frames().collect();
        for f in frames {
            b.engine.within(f, |e| {
                for id in e.wanted().to_vec() {
                    e.tile_empty(id);
                }
                for id in e.terrain_wanted().to_vec() {
                    e.terrain_blob(id, &heights(f, id, land)).unwrap();
                }
                for id in e.contours_wanted().to_vec() {
                    e.contours_ready(id, None);
                }
                for id in e.picture_wanted("ground").to_vec() {
                    assert!(e.picture_ready("ground", id, Some(painted(f, id, paint))));
                }
            });
        }
        if b.engine.idle() {
            return;
        }
    }
    panic!("the map never settles");
}

/// The same place in the main frame and in that of its pole.
fn both(at: Place, painted: bool, relief: Option<Relief>) -> [Vec<u8>; 2] {
    let mut b = bench(at, painted, relief);
    settle(&mut b);
    assert_eq!(b.engine.body_frame(), Frame::Main);
    let main = b.picture();
    b.engine.jump_to(Place {
        lat: 85.0 * at.lat.signum(),
        ..at
    });
    b.engine.jump_to(at);
    settle(&mut b);
    assert_ne!(b.engine.body_frame(), Frame::Main);
    [main, b.picture()]
}

/// Mean difference of a channel and the share of pixels that differ much.
fn apart(a: &[u8], b: &[u8]) -> (f64, f64) {
    let d = a.iter().zip(b).map(|(a, b)| f64::from(a.abs_diff(*b)));
    let sum: f64 = d.sum();
    let far = a
        .chunks(4)
        .zip(b.chunks(4))
        .filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 16))
        .count();
    (sum / a.len() as f64, far as f64 / (a.len() / 4) as f64)
}

#[test]
fn screen_and_ground_agree_at_the_poles() {
    for (lat, zoom, bearing, pitch) in [
        (89.99, 3.0, 20.0, 0.0),
        (90.0, 9.0, 0.0, 50.0),
        (-90.0, 14.0, -130.0, 60.0),
        (-88.5, 6.0, 77.0, 30.0),
        (84.0, 2.0, 0.0, 0.0),
    ] {
        let at = Place {
            bearing,
            pitch,
            ..place(33.0, lat, zoom)
        };
        let b = bench(at, false, None);
        let e = &b.engine;
        assert_ne!(e.body_frame(), Frame::Main);
        for s in [[200.0, 200.0], [150.0, 260.0], [290.0, 240.0]] {
            let (lng, lat) = e.lnglat(e.world_at(s));
            let back = e.view().project(e.at(lng, lat)).unwrap();
            let off = (back[0] - s[0]).hypot(back[1] - s[1]);
            assert!(off < 0.01, "{at:?} {s:?} -> {lng} {lat} -> {back:?}");
        }
        let now = e.place();
        assert!((now.lat - lat).abs() < 1e-3, "{now:?}");
    }
}

#[test]
fn the_frame_changes_late_and_nothing_moves() {
    let mut b = bench(place(40.0, 72.0, 5.0), true, None);
    settle(&mut b);
    let spots = [[200.0, 200.0], [20.0, 40.0], [380.0, 300.0]];
    let mut seen = Vec::new();
    let steps = (72..=88).chain((62..=87).rev());
    for lat in steps {
        b.engine.jump_to(Place {
            bearing: 25.0,
            ..place(40.0, f64::from(lat), 5.0)
        });
        let old = spots.map(|s| b.engine.lnglat(b.engine.world_at(s)));
        settle(&mut b);
        for (s, (lng, lat)) in spots.iter().zip(old) {
            let e = &b.engine;
            let now = e.view().project(e.at(lng, lat)).unwrap();
            assert!((now[0] - s[0]).hypot(now[1] - s[1]) < 0.01, "{lat} {now:?}");
        }
        seen.push((lat, b.engine.body_frame()));
    }
    let at = |i: usize, l: i32| seen[i..].iter().find(|s| s.0 == l).unwrap().1;
    assert_eq!([at(0, 74), at(0, 76)], [Frame::Main, Frame::North]);
    assert_eq!([at(17, 71), at(17, 69)], [Frame::North, Frame::Main]);
}

#[test]
fn both_frames_show_the_same_ground() {
    for (lat, zoom) in [(73.0, 1.5), (73.0, 4.0), (-73.0, 5.5), (74.0, 7.0)] {
        for pitch in [0.0, 50.0] {
            let at = Place {
                bearing: 35.0,
                pitch,
                ..place(110.0, lat, zoom)
            };
            let [a, b] = both(at, true, None);
            let (mean, far) = apart(&a, &b);
            assert!(mean < 1.0 && far < 0.005, "{at:?}: {mean} {far}");
        }
    }
}

#[test]
fn both_frames_have_the_same_light() {
    let relief = Relief {
        shading: true,
        contours: false,
        surface: false,
    };
    for zoom in [3.0, 5.0, 7.0] {
        let at = Place {
            bearing: 35.0,
            ..place(110.0, 73.0, zoom)
        };
        let [a, b] = both(at, false, Some(relief));
        let (mean, far) = apart(&a, &b);
        assert!(mean < 2.0 && far < 0.02, "{zoom}: {mean} {far}");
    }
}

#[test]
fn the_poles_have_no_hole_and_no_seam() {
    // The pole is on the screen, but the map is in the main frame.
    for (lat, zoom) in [(60.0, 1.0), (-60.0, 1.0), (74.0, 3.5), (-74.0, 3.0)] {
        let mut b = bench(place(-50.0, lat, zoom), true, None);
        settle(&mut b);
        assert_eq!(b.engine.body_frame(), Frame::Main);
        let px = b.picture();
        let (view, e) = (b.engine.view(), &b.engine);
        let mut checked = 0;
        for i in 0..72 {
            for from_pole in [0.3, 2.0, 4.5, 4.9, 4.95, 5.0, 5.2, 8.0] {
                let (lng, l) = (f64::from(i) * 5.0, (90.0 - from_pole) * lat.signum());
                let Some(s) = view.project(e.at(lng, l)) else {
                    continue;
                };
                let (x, y) = (s[0].floor(), s[1].floor());
                if !(0.0..SIZE as f64).contains(&x) || !(0.0..SIZE as f64).contains(&y) {
                    continue;
                }
                let k = (y as usize * SIZE + x as usize) * 4;
                let want = color(lng, l);
                for c in 0..3 {
                    let off = (f64::from(px[k + c]) - want[c]).abs();
                    assert!(off < 8.0, "{lat} {zoom} at {lng} {l}: {off}");
                }
                checked += 1;
            }
        }
        assert!(checked > 100, "{lat} {zoom}: {checked}");
    }
}

#[test]
fn a_flight_goes_over_the_pole() {
    let (from, to) = (place(10.0, 70.0, 4.0), place(-170.0, 70.0, 4.0));
    let mut b = bench(from, false, None);
    let mut last = b.engine.place();
    let mut top: f64 = 0.0;
    for i in 1..=200 {
        b.engine.travel_to(from, to, f64::from(i) / 200.0);
        b.frame(16.0);
        let p = b.engine.place();
        // The way over the ground, not the difference of longitudes.
        let v = |p: Place| {
            let ((sl, cl), (sp, cp)) = (p.lng.to_radians().sin_cos(), p.lat.to_radians().sin_cos());
            [cp * cl, cp * sl, sp]
        };
        let (a, c) = (v(last), v(p));
        let step = (0..3).map(|i| (a[i] - c[i]).powi(2)).sum::<f64>().sqrt();
        assert!(step < 0.02, "{i}: {last:?} -> {p:?}");
        (last, top) = (p, top.max(p.lat));
    }
    assert!(top > 89.0, "{top}");
    assert!((last.lng + 170.0).abs() < 1e-6 && (last.lat - 70.0).abs() < 1e-6);
}

#[test]
fn metres_are_those_of_the_body() {
    let b = bench(place(0.0, 60.0, 5.0), false, None);
    let want = std::f64::consts::TAU * RADIUS / (512.0 * 32.0);
    let got = b.engine.view().meters_per_pixel();
    assert!((got / want - 1.0).abs() < 1e-9, "{got} {want}");
    assert!((b.engine.radius() - RADIUS).abs() < 1e-6);
}

#[test]
fn raised_ground_is_where_the_places_are() {
    let relief = Relief {
        shading: false,
        contours: false,
        surface: true,
    };
    let mut worst = Vec::new();
    for (lat, zoom, pitch) in [
        (20.0, 8.0, 55.0),
        (89.9, 8.0, 55.0),
        (-89.97, 8.5, 60.0),
        (72.0, 8.5, 45.0),
        (20.0, 10.5, 82.0),
    ] {
        let at = Place {
            pitch,
            bearing: 30.0,
            ..place(15.0, lat, zoom)
        };
        let mut b = bench(at, true, Some(relief));
        settle_on(&mut b, spotted, hilly);
        let px = b.picture();
        let view = b.engine.view();
        assert!(view.ground().is_some(), "{at:?}");
        let even = View::new(view.camera, view.viewport, view.space);
        let (mut n, mut wrong, mut moved, mut control) = (0, 0, 0.0f64, 0);
        for i in 0..30 {
            for j in 0..30 {
                let s = [f64::from(i) * 13.0 + 10.0, f64::from(j) * 13.0 + 10.0];
                let Some(p) = view.unproject_local(s) else {
                    continue;
                };
                let (lng, lat) = b.engine.lnglat(view.world(p));
                let Some(q) = view.project(b.engine.at(lng, lat)) else {
                    continue;
                };
                // Half covered places are of two colours.
                if view.hidden(p) || (q[0] - s[0]).hypot(q[1] - s[1]) > 1.0 {
                    continue;
                }
                let k = (s[1] as usize * SIZE + s[0] as usize) * 4;
                let differs = |(lng, lat): (f64, f64)| {
                    let want = spotted(lng, lat);
                    let off = (0..3).map(|c| (f64::from(px[k + c]) - want[c]).abs());
                    usize::from(off.fold(0.0, f64::max) > 40.0)
                };
                n += 1;
                wrong += differs((lng, lat));
                // As if nothing were raised.
                let below = even.unproject_local(s).expect("ground");
                control += differs(b.engine.lnglat(even.world(below)));
                moved = moved.max(hilly(lng, lat).abs() * view.rise);
            }
        }
        worst.push(format!("{lat} {zoom}: {wrong} of {n} are wrong, {control} without heights, up to {moved:.0} px high"));
        assert!(n > 500 && moved > 5.0, "{worst:?}");
        assert!(wrong * 50 < n && control > wrong * 8 + n / 20, "{worst:?}");
    }
}

#[test]
fn every_seen_place_has_a_tile() {
    for (i, lat) in [-89.0, -60.0, 0.0, 20.0, 50.0, 74.0, 88.0]
        .into_iter()
        .enumerate()
    {
        for zoom in [0.5, 2.0, 4.3, 6.0, 8.5, 11.0, 15.0] {
            for pitch in [0.0, 30.0, 60.0, 80.0, 88.0] {
                let at = Place {
                    bearing: 50.0 * i as f64,
                    pitch,
                    ..place(15.0, lat, zoom)
                };
                let b = bench(at, false, None);
                let v = b.engine.view();
                let data = Coverage {
                    min: World { x: 0.0, y: 0.0 },
                    max: World { x: 1.0, y: 1.0 },
                    min_zoom: 0,
                    max_zoom: 12,
                };
                let tiles = mapengine::cover::cover(&v, &data);
                assert!(tiles.len() < 120, "{at:?}: {}", tiles.len());
                for k in 0..81 {
                    let s = [f64::from(k % 9) * 50.0, f64::from(k / 9) * 50.0];
                    let Some(p) = v.unproject_local(s) else {
                        continue;
                    };
                    // Over the horizon is the sky.
                    let back = v.project_local(p);
                    if pitch > 60.0 && back.is_none_or(|b| (b[0] - s[0]).hypot(b[1] - s[1]) > 1.0) {
                        continue;
                    }
                    let w = v.world(p);
                    if !(0.0..1.0).contains(&w.y) {
                        continue;
                    }
                    let x = w.x.rem_euclid(1.0);
                    let held = tiles.iter().any(|t| {
                        let n = f64::from(1u32 << t.id.z);
                        (x * n) as u32 == t.id.x && (w.y * n) as u32 == t.id.y
                    });
                    assert!(held, "{at:?}: nothing at {s:?}");
                }
            }
        }
    }
}

/// A tile with a crater on every place of the list that it holds.
fn named(f: Frame, id: TileId, craters: &[(u64, &str, f64, f64)]) -> Option<Vec<u8>> {
    let n = f64::from(1u32 << id.z);
    let features: Vec<TileFeature> = craters
        .iter()
        .filter_map(|&(key, name, lng, lat)| {
            let w = World::in_frame(f, lng, lat);
            let p = [w.x * n - f64::from(id.x), w.y * n - f64::from(id.y)];
            if !p.iter().all(|v| (0.0..1.0).contains(v)) {
                return None;
            }
            Some(TileFeature {
                id: FeatureId(key),
                class: Class::CRATER,
                geom: TileGeom::Point,
                parts: vec![vec![p.map(|v| (v * 4096.0) as i32)]],
                attrs: vec![
                    ("name".into(), Value::Str(name.into())),
                    (keys::DIAMETER.into(), Value::Int(200_000)),
                ],
            })
        })
        .collect();
    let layers = vec![TileLayer {
        layer: Class::CRATER.layer()?,
        features,
    }];
    (!layers[0].features.is_empty()).then(|| Tile { layers }.to_blob().unwrap())
}

#[test]
fn names_in_the_circle_are_seen_and_picked() {
    let craters = [
        (1, "Inside", 20.0, 87.5),
        (2, "Outside", 20.0, 78.0),
        (3, "Behind", 20.0, -88.0),
    ];
    let mut b = bench(place(20.0, 66.0, 2.5), false, None);
    for _ in 0..200 {
        b.frame(100.0);
        for f in b.engine.frames().collect::<Vec<_>>() {
            b.engine.within(f, |e| {
                for id in e.wanted().to_vec() {
                    match named(f, id, &craters) {
                        Some(t) => e.tile_blob(id, t).unwrap(),
                        None => e.tile_empty(id),
                    }
                }
            });
        }
        if b.engine.idle() {
            break;
        }
    }
    b.frame(100.0);
    let e = &mut b.engine;
    assert_eq!(e.body_frame(), Frame::Main);
    let mut seen = e.visible_labels();
    seen.sort();
    assert_eq!(seen, ["Inside", "Outside"]);
    for (key, name, lng, lat) in &craters[..2] {
        let at = e.view().project(e.at(*lng, *lat)).unwrap();
        let hits = e.query(at, 4.0);
        let hit = hits.iter().find(|h| h.id == FeatureId(*key)).expect(name);
        assert_eq!(hit.name, *name);
        let (x, y) = e.lnglat(hit.world);
        assert!((x - lng).abs() < 0.5 && (y - lat).abs() < 0.05, "{x} {y}");
    }
}

/// Answers up to `most` requests; the deepest heights and pictures that were
/// asked for, by frame.
fn answer(b: &mut Bench, mut most: usize, deepest: &mut [[u8; 2]; 3]) {
    for f in b.engine.frames().collect::<Vec<_>>() {
        b.engine.within(f, |e| {
            for id in e.wanted().to_vec() {
                e.tile_empty(id);
            }
            let (land, ground) = (e.terrain_wanted().to_vec(), e.picture_wanted("ground"));
            let ground = ground.to_vec();
            let d = &mut deepest[f as usize];
            for (d, list) in d.iter_mut().zip([&land, &ground]) {
                *d = list.iter().map(|t| t.z).fold(*d, u8::max);
            }
            for id in land.into_iter().take(most) {
                e.terrain_blob(id, &heights(f, id, height)).unwrap();
                most -= 1;
            }
            for id in ground.into_iter().take(most) {
                assert!(e.picture_ready("ground", id, Some(painted(f, id, color))));
                most -= 1;
            }
        });
    }
}

#[test]
fn deeper_files_of_the_poles_are_used() {
    let relief = Relief {
        shading: false,
        contours: false,
        surface: true,
    };
    let mut b = bench_of([5, 8], place(15.0, 72.0, 6.5), true, Some(relief));
    b.engine.set_reduced_motion(false);
    let mut deepest = [[0; 2]; 3];
    let mut last: Option<Vec<u8>> = None;
    let settled = |b: &mut Bench, deepest: &mut [[u8; 2]; 3]| {
        for _ in 0..400 {
            b.frame(100.0);
            answer(b, 100, deepest);
            if b.engine.idle() {
                return;
            }
        }
        panic!("the map never settles");
    };
    settled(&mut b, &mut deepest);
    assert_eq!(deepest[0], [5, 5], "{deepest:?}");
    // Over the change of the frame, with a slow server: no jump and no hole.
    let mut changes = 0;
    for i in 0..=300 {
        let was = b.engine.body_frame();
        b.engine
            .jump_to(place(15.0, 72.0 + f64::from(i) * 0.02, 6.5));
        b.frame(16.0);
        answer(&mut b, 1, &mut deepest);
        changes += usize::from(b.engine.body_frame() != was);
        let px = b.picture();
        if let Some(old) = &last {
            let (mean, far) = apart(old, &px);
            assert!(mean < 1.5 && far < 0.005, "step {i}: {mean} {far}");
        }
        last = Some(px);
    }
    assert_eq!((changes, b.engine.body_frame()), (1, Frame::North));
    // Shackleton.
    b.engine.jump_to(place(129.8, -89.6, 9.0));
    settled(&mut b, &mut deepest);
    assert_eq!(b.engine.body_frame(), Frame::South);
    assert_eq!([deepest[0], deepest[2]], [[5, 5], [8, 8]]);
    let h = b.engine.elevation_at(129.8, -89.6).unwrap();
    assert!((h - height(129.8, -89.6)).abs() < 1.0, "{h}");
}
