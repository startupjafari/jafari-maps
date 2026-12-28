//! Shadows of buildings against geometry, and buildings that stand out.

use geocore::{Class, FeatureId, Layer, SourceKind, TileId};
use geoformat::raster::{CELLS, HeightTile, SAMPLES};
use geoformat::tile::{Tile, TileFeature, TileGeom, TileLayer, Value, keys};
use mapengine::camera::{Camera, World};
use mapengine::effects::Profile;
use mapengine::engine::HeightColors;
use mapengine::prepare::prepare;
use mapengine::relief::Relief;
use mapengine::style::{SCENE, SELECTED, Theme};
use mapengine::sun;

mod common;
use common::Bench;

const SIDE: usize = 600;
/// In Almaty.
const ID: TileId = TileId {
    z: 14,
    x: 11692,
    y: 6011,
};
/// A tower of 60 m on a square of 30 tile units, in the middle of the view.
const HEIGHT: f64 = 60.0;
const HALF: i32 = 15;
const TERRAIN_ZOOM: u8 = 11;

/// Moments of 25 December 2026 and 21 June 2026, UTC.
const WINTER_NOON: f64 = 1_798_182_000.0; // 07:00
const SUMMER_MORNING: f64 = 1_782_010_800.0; // 03:00
const SUMMER_AFTERNOON: f64 = 1_782_039_600.0; // 11:00
const SUMMER_NIGHT: f64 = 1_781_985_600.0; // 20:00 the day before

fn way(i: u64) -> FeatureId {
    FeatureId::new(SourceKind::Way, i)
}

fn world(x: f64, y: f64) -> World {
    let n = f64::from(1u32 << 14) * 4096.0;
    World {
        x: (f64::from(ID.x) * 4096.0 + x) / n,
        y: (f64::from(ID.y) * 4096.0 + y) / n,
    }
}

fn block(i: u64, class: Class, at: [i32; 2], half: i32, height: Option<i64>) -> TileFeature {
    let [x, y] = at;
    TileFeature {
        id: way(i),
        class,
        geom: TileGeom::Polygon,
        parts: vec![vec![
            [x - half, y - half],
            [x + half, y - half],
            [x + half, y + half],
            [x - half, y + half],
        ]],
        attrs: height
            .iter()
            .map(|h| (keys::HEIGHT.to_owned(), Value::Int(*h)))
            .collect(),
    }
}

type City = fn() -> Vec<TileFeature>;

fn tower() -> Vec<TileFeature> {
    let h = (HEIGHT * 10.0) as i64;
    vec![block(1, Class::BUILDING, [2048, 2048], HALF, Some(h))]
}

/// An outline with a part inside, and a neighbour of unknown height.
fn house() -> Vec<TileFeature> {
    vec![
        block(1, Class::BUILDING, [2048, 2048], 60, Some(100)),
        block(2, Class::BUILDING_PART, [2048, 2048], 40, Some(300)),
        block(3, Class::BUILDING, [2248, 2048], 60, None),
    ]
}

fn camera() -> Camera {
    Camera {
        center: world(2048.0, 2048.0),
        zoom: 16.4,
        bearing: 0.0,
        pitch: 30.0,
    }
}

/// Metres above the sea.
type Land = fn(World) -> f64;

/// 12 % down to the north-west.
fn slope(w: World) -> f64 {
    let c = world(2048.0, 2048.0);
    let metres = 40_075_016.0 * 0.728;
    900.0 + (((w.x - c.x) + (w.y - c.y)) * metres * 0.12).clamp(-500.0, 500.0)
}

fn settle(b: &mut Bench, city: City, land: Option<Land>) {
    for _ in 0..100 {
        b.frame(100.0);
        for id in b.engine.wanted().to_vec() {
            if id == ID {
                let t = Tile {
                    layers: vec![TileLayer {
                        layer: Layer::Building,
                        features: city(),
                    }],
                };
                let blob = t.to_blob().unwrap();
                b.engine.tile_ready(id, prepare(14, &t), blob);
            } else {
                b.engine.tile_empty(id);
            }
        }
        for id in b.engine.terrain_wanted().to_vec() {
            let n = f64::from(1u32 << id.z);
            let at = |i: usize, from: u32| (f64::from(from) + i as f64 / CELLS as f64) / n;
            let h = (0..SAMPLES * SAMPLES).map(|i| World {
                x: at(i % SAMPLES, id.x),
                y: at(i / SAMPLES, id.y),
            });
            let h = h.map(|w| land.unwrap()(w) as f32).collect();
            let blob = HeightTile::new(h).unwrap().encode(10, 1).unwrap();
            b.engine.terrain_blob(id, &blob).unwrap();
        }
        if b.engine.idle() {
            assert!(!b.engine.needs_frame(), "nothing moves by itself");
            return;
        }
    }
    panic!("the map never settles");
}

fn bench(city: City, land: Option<Land>) -> Bench {
    let mut b = Bench::new([SIDE as u32; 2], 1.0);
    b.engine.set_theme(Theme::Light);
    if land.is_some() {
        let c = world(2048.0, 2048.0);
        let off = |d: f64| World {
            x: c.x + d,
            y: c.y + d,
        };
        b.engine.set_terrain(off(-0.01), off(0.01), TERRAIN_ZOOM);
        b.engine.set_relief(Relief {
            shading: false,
            contours: false,
            surface: true,
        });
    }
    b.engine.jump(camera());
    settle(&mut b, city, land);
    b
}

fn light(px: &[u8], at: [f64; 2]) -> f64 {
    let [x, y] = at.map(|v| (v as usize).min(SIDE - 1));
    let i = (y * SIDE + x) * 4;
    px[i..i + 3].iter().map(|v| f64::from(*v)).sum()
}

/// Length of the shadow in metres along a line that starts `aside` metres
/// from the middle of the tower, and what geometry says.
fn shadow(land: Option<Land>, time: f64, profile: Profile, aside: f64) -> (f64, f64) {
    let mut b = bench(tower, land);
    b.engine.set_profile(profile);
    b.engine.set_moment(time, true);
    // Towards the Sun: the tower does not hide its shadow.
    let to = sun::position(time).local(camera().center);
    b.engine.jump(Camera {
        zoom: 15.8,
        bearing: to[0].atan2(-to[1]).to_degrees(),
        ..camera()
    });
    settle(&mut b, tower, land);
    let plain = b.picture();
    b.engine.set_shadows(true);
    settle(&mut b, tower, land);
    let dark = b.picture();

    let view = b.engine.view();
    let flat = to[0].hypot(to[1]);
    // Away from the Sun.
    let d = [-to[0] / flat, -to[1] / flat];
    let k = 1.0 / view.meters_per_pixel();
    let place = |m: f64| [(d[0] * m - d[1] * aside) * k, (d[1] * m + d[0] * aside) * k];
    let in_shadow = |m: f64| {
        let p = place(m);
        let s = view.project_local(p).unwrap();
        let s = [s[0], s[1]];
        light(&dark, s) < light(&plain, s) * 0.9
    };
    let half = f64::from(HALF) / 4096.0 / f64::from(1u32 << 14) * view.world_size / k;
    // From the middle of the roof to its edge.
    let edge = half / d[0].abs().max(d[1].abs());
    let from = edge + 6.0;
    let mut measured = from;
    while measured < 400.0 && in_shadow(measured) {
        measured += 0.1;
    }
    let mut expected = from;
    // The ray over the edge of the roof falls by the tangent of the height.
    while view.height(place(expected)) / k < HEIGHT - (expected - edge) * to[2] / flat {
        expected += 0.1;
    }
    (if measured == from { 0.0 } else { measured }, expected)
}

#[test]
fn shadows_have_the_direction_and_length_of_the_sun() {
    for land in [None, Some(slope as Land)] {
        for time in [WINTER_NOON, SUMMER_MORNING, SUMMER_AFTERNOON] {
            for profile in [Profile::Balanced, Profile::Ultra] {
                let (measured, expected) = shadow(land, time, profile, 0.0);
                let what = format!(
                    "{} {time} {profile:?}: {measured:.1} m, expected {expected:.1} m",
                    if land.is_some() { "slope" } else { "plain" }
                );
                println!("{what}");
                assert!((measured - expected).abs() < 2.0, "{what}");
            }
            // The tower is 13 m wide: nothing on either side of its shadow.
            for aside in [-14.0, 14.0] {
                assert_eq!(shadow(land, time, Profile::Ultra, aside).0, 0.0, "{time}");
            }
        }
    }
}

#[test]
fn shadows_leave_no_trace() {
    for land in [None, Some(slope as Land)] {
        let mut b = bench(tower, land);
        let (before, bytes) = (b.picture(), b.engine.gpu_bytes());
        // Without a Sun there is nothing to throw them.
        b.engine.set_shadows(true);
        settle(&mut b, tower, land);
        assert!(b.picture() == before);
        assert!(b.engine.gpu_bytes() < bytes + 4096);
        b.engine.set_moment(WINTER_NOON, true);
        settle(&mut b, tower, land);
        assert!(b.picture() != before);
        let map = 1024 * 2048 * 4;
        let more = b.engine.gpu_bytes() - bytes;
        assert!((map..map + 65_536).contains(&more), "{more}");
        b.engine.set_profile(Profile::Ultra);
        settle(&mut b, tower, land);
        assert!(b.engine.gpu_bytes() - bytes >= 4 * map);
        let ultra = b.picture();
        // The weakest devices keep the usual light.
        b.engine.set_profile(Profile::Performance);
        settle(&mut b, tower, land);
        assert!(b.picture() == before && b.engine.gpu_bytes() < bytes + 65_536);
        b.engine.set_profile(Profile::Ultra);
        settle(&mut b, tower, land);
        assert!(b.picture() == ultra);

        b.engine.set_shadows(false);
        b.engine.set_moment(0.0, false);
        settle(&mut b, tower, land);
        assert!(b.picture() == before);
        assert!(b.engine.gpu_bytes() < bytes + 65_536);
    }
}

#[test]
fn a_low_sun_throws_none() {
    let mut b = bench(tower, None);
    b.engine.set_shadows(true);
    let bytes = b.engine.gpu_bytes();
    let elevation = |t: f64| {
        let up = sun::position(t).local(camera().center)[2];
        up.asin().to_degrees()
    };
    // The evening of the shortest day, minute by minute.
    let mut t = WINTER_NOON;
    while elevation(t) > 2.9 {
        t += 60.0;
    }
    for t in [t, SUMMER_NIGHT] {
        b.engine.set_moment(t, true);
        settle(&mut b, tower, None);
        let px = b.picture();
        // On the side away from the Sun it is as light as on the other one.
        let (a, c) = (light(&px, [330.0, 240.0]), light(&px, [200.0, 400.0]));
        assert_eq!(a, c);
        assert!(b.engine.gpu_bytes() < bytes + 4096);
    }
}

#[test]
fn a_tower_out_of_sight_throws_its_shadow_into_the_picture() {
    // The view lies in the tile to the north of the tower.
    fn low() -> Vec<TileFeature> {
        vec![block(1, Class::BUILDING, [2048, 40], HALF, Some(1500))]
    }
    let mut b = Bench::new([SIDE as u32; 2], 1.0);
    b.engine.set_theme(Theme::Light);
    b.engine.jump(Camera {
        center: world(2048.0, -330.0),
        zoom: 17.0,
        bearing: 0.0,
        pitch: 26.0,
    });
    settle(&mut b, low, None);
    let plain = b.picture();
    b.engine.set_moment(WINTER_NOON, true);
    b.engine.set_shadows(true);
    settle(&mut b, low, None);
    let dark = b.picture();
    let darker = (0..SIDE * SIDE)
        .filter(|i| dark[i * 4] < plain[i * 4])
        .count();
    assert!(darker > 2000, "{darker} pixels");
}

/// Colour of the roof over a place of the tile.
fn roof(b: &Bench, x: f64, h: f64) -> [i32; 3] {
    let v = b.engine.view();
    let at = v.local(world(x, 2048.0));
    let s = v.project_raised(at, h / v.meters_per_pixel()).unwrap();
    let i = (s[1] as usize * SIDE + s[0] as usize) * 4;
    let px = b.picture();
    [0, 1, 2].map(|k| i32::from(px[i + k]))
}

fn apart(a: [i32; 3], b: [i32; 3]) -> i32 {
    (0..3).map(|k| (a[k] - b[k]).abs()).max().unwrap()
}

#[test]
fn a_building_is_selected_with_all_its_parts() {
    for land in [None, Some(slope as Land)] {
        for lit in [false, true] {
            let mut b = bench(house, land);
            if lit {
                b.engine.set_moment(SUMMER_AFTERNOON, true);
                b.engine.set_shadows(true);
                settle(&mut b, house, land);
            }
            let (before, bytes) = (b.picture(), b.engine.gpu_bytes());
            let (own, other) = (roof(&b, 2048.0, 30.0), roof(&b, 2248.0, 6.5));
            // By the outline, and by the part.
            let pictures = [1, 2].map(|i| {
                b.engine.set_selected(vec![way(i)]);
                settle(&mut b, house, land);
                assert!(apart(roof(&b, 2048.0, 30.0), own) > 60);
                assert_eq!(roof(&b, 2248.0, 6.5), other);
                b.picture()
            });
            assert!(pictures[0] == pictures[1]);
            assert!(b.engine.gpu_bytes() > bytes);
            b.engine.set_selected(vec![way(77)]);
            settle(&mut b, house, land);
            assert!(b.picture() == before, "there is no such building");
            b.engine.set_selected(vec![]);
            settle(&mut b, house, land);
            assert!(b.picture() == before);
            assert_eq!(b.engine.gpu_bytes(), bytes);
        }
    }
}

#[test]
fn buildings_have_the_colours_of_their_heights() {
    let mut b = bench(house, None);
    let before = b.picture();
    let red = 0xff_0000;
    b.engine.set_height_colors(Some(HeightColors {
        steps: vec![(0, 0x00_ff00), (200, red)],
        unknown: 0x80_8080,
    }));
    settle(&mut b, house, None);
    let [r, g, _] = roof(&b, 2048.0, 30.0);
    assert!(r > 180 && g < 80, "{r} {g}");
    // What is not known is not guessed.
    let [r, g, blue] = roof(&b, 2248.0, 6.5);
    assert!(
        (r - g).abs() < 12 && (g - blue).abs() < 16,
        "{r} {g} {blue}"
    );
    // A selected one stands out from them, from above as well.
    b.engine.set_selected(vec![way(3)]);
    b.engine.jump(Camera {
        pitch: 0.0,
        ..camera()
    });
    settle(&mut b, house, None);
    let accent = mapengine::style::rgb(SELECTED[1]).map(|v| (v * 255.0) as i32);
    assert!(apart(roof(&b, 2248.0, 0.0), accent) < 45);
    assert_ne!(SCENE.land[1], SELECTED[1]);
    b.engine.set_height_colors(None);
    b.engine.set_selected(vec![]);
    b.engine.jump(camera());
    settle(&mut b, house, None);
    assert!(b.picture() == before);
}

#[test]
fn shadows_do_not_swim_when_the_camera_moves() {
    let mut b = bench(tower, None);
    let mut moved = |at: f64, turn: f64| {
        let px = 0.13 * at / (512.0 * camera().zoom.exp2());
        let c = camera().center;
        b.engine.jump(Camera {
            center: World {
                x: c.x + px,
                y: c.y + px * 0.7,
            },
            bearing: 200.0 + turn,
            ..camera()
        });
        let mut sum = |on: bool| {
            b.engine.set_moment(WINTER_NOON, true);
            b.engine.set_shadows(on);
            settle(&mut b, tower, None);
            b.picture().iter().map(|v| f64::from(*v)).sum::<f64>()
        };
        sum(false) - sum(true)
    };
    // The darkness of the whole picture, which is what an edge that jumps
    // between texels would change.
    for turns in [0.0, 0.31] {
        let all: Vec<f64> = (0..10)
            .map(|i| moved(f64::from(i), f64::from(i) * turns))
            .collect();
        let (lo, hi) = all
            .iter()
            .fold((f64::MAX, f64::MIN), |a, v| (a.0.min(*v), a.1.max(*v)));
        println!("{:.3} % of {lo}", (hi / lo - 1.0) * 100.0);
        assert!(lo > 0.0 && hi / lo < 1.01, "{all:?}");
    }
}
