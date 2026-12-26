//! Terrain on real frames, drawn without a window.

use geocore::TileId;
use geoformat::raster::{CELLS, HeightTile, SAMPLES};
use mapengine::camera::{Camera, Projection, World};
use mapengine::contour::prepare_contours;
use mapengine::cover::Coverage;
use mapengine::overlay::{Overlay, OverlayKind};
use mapengine::picture::{Picture, Side};
use mapengine::relief::Relief;
use mapengine::style::{Group, Theme};

mod common;
use common::Bench;

const MAX_ZOOM: u8 = 11;
const SIZE: usize = 400;

const SHADING: Relief = Relief {
    shading: true,
    contours: false,
    surface: false,
};
const SURFACE: Relief = Relief {
    shading: false,
    contours: false,
    surface: true,
};
const ALL: Relief = Relief {
    shading: true,
    contours: true,
    surface: true,
};

/// Near the corner of four terrain tiles, so that every view has seams.
fn center() -> World {
    let n = f64::from(1u32 << MAX_ZOOM);
    World {
        x: 1462.02 / n,
        y: 752.03 / n,
    }
}

/// Kilometres east and south of the centre.
fn km(w: World) -> [f64; 2] {
    let c = center();
    let size = 40_075.0 * (std::f64::consts::PI * (1.0 - 2.0 * c.y)).cosh().recip();
    [(w.x - c.x) * size, (w.y - c.y) * size]
}

type Land = fn([f64; 2]) -> f64;

/// A single mountain of 2 km on a plain at 500 m.
fn mountain([x, y]: [f64; 2]) -> f64 {
    500.0 + 2000.0 * (-(x * x + y * y) / 8.0).exp()
}

fn slope([x, y]: [f64; 2]) -> f64 {
    (3000.0 + 100.0 * x + 100.0 * y).clamp(-500.0, 9000.0)
}

fn jagged([x, y]: [f64; 2]) -> f64 {
    2000.0 + 900.0 * (x * 1.7).sin() * (y * 1.3).cos() + 300.0 * (x * 5.0 + y * 3.0).sin()
}

fn blob(id: TileId, land: Land) -> Vec<u8> {
    let n = f64::from(1u32 << id.z);
    let mut h = Vec::with_capacity(SAMPLES * SAMPLES);
    for j in 0..SAMPLES {
        for i in 0..SAMPLES {
            let w = World {
                x: (f64::from(id.x) + i as f64 / CELLS as f64) / n,
                y: (f64::from(id.y) + j as f64 / CELLS as f64) / n,
            };
            h.push(land(km(w)) as f32);
        }
    }
    HeightTile::new(h).unwrap().encode(10, 1).unwrap()
}

fn bench(camera: Camera, relief: Relief) -> Bench {
    let mut b = Bench::new([SIZE as u32; 2], 1.0);
    let c = center();
    b.engine.set_terrain(
        World {
            x: c.x - 0.01,
            y: c.y - 0.01,
        },
        World {
            x: c.x + 0.01,
            y: c.y + 0.01,
        },
        MAX_ZOOM,
    );
    b.engine.set_relief(relief);
    b.engine.jump(camera);
    b
}

fn settle(b: &mut Bench, land: Land) {
    for _ in 0..200 {
        b.frame(100.0);
        for id in b.engine.wanted().to_vec() {
            b.engine.tile_empty(id);
        }
        for id in b.engine.terrain_wanted().to_vec() {
            assert!(id.z <= MAX_ZOOM);
            b.engine.terrain_blob(id, &blob(id, land)).unwrap();
        }
        for id in b.engine.contours_wanted().to_vec() {
            let z = b.engine.contour_source(id.z);
            let d = id.z - z;
            let from = TileId::new(z, id.x >> d, id.y >> d).unwrap();
            let lines = prepare_contours(id, z, &blob(from, land)).unwrap();
            b.engine.contours_ready(id, Some(lines));
        }
        if b.engine.idle() {
            return;
        }
    }
    panic!("the map never settles");
}

fn camera(zoom: f64, bearing: f64, pitch: f64) -> Camera {
    Camera {
        center: center(),
        zoom,
        bearing,
        pitch,
    }
}

fn at(px: &[u8], x: f64, y: f64) -> [i32; 3] {
    let i = (y as usize * SIZE + x as usize) * 4;
    [px[i], px[i + 1], px[i + 2]].map(i32::from)
}

fn sum(c: [i32; 3]) -> i32 {
    c.iter().sum()
}

fn far(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

#[test]
fn slopes_towards_the_light_are_brighter() {
    for (theme, turn) in [
        (Theme::Dark, 0.0),
        (Theme::Light, 0.0),
        (Theme::Dark, 180.0),
    ] {
        let mut b = bench(camera(12.0, turn, 0.0), SHADING);
        b.engine.set_theme(theme);
        settle(&mut b, mountain);
        let px = b.picture();
        // The light comes from the upper left of the screen, however it turns.
        let (lit, dark) = (at(&px, 160.0, 160.0), at(&px, 240.0, 240.0));
        assert!(
            sum(lit) > sum(dark) + 20,
            "{theme:?} {turn}: {lit:?} {dark:?}"
        );
    }
}

#[test]
fn tile_borders_do_not_show() {
    // An even slope has one colour everywhere.
    for zoom in [9.3, 11.0, 13.6] {
        let mut b = bench(camera(zoom, 0.0, 0.0), SHADING);
        settle(&mut b, slope);
        let px = b.picture();
        let (mut lo, mut hi) = ([255; 3], [0; 3]);
        for y in 100..300 {
            for x in 100..300 {
                let c = at(&px, f64::from(x), f64::from(y));
                for i in 0..3 {
                    lo[i] = lo[i].min(c[i]);
                    hi[i] = hi[i].max(c[i]);
                }
            }
        }
        assert!((0..3).all(|i| hi[i] - lo[i] <= 2), "{zoom}: {lo:?} {hi:?}");
    }
}

#[test]
fn switched_off_relief_leaves_no_trace() {
    let c = camera(12.0, 20.0, 50.0);
    let mut plain = bench(c, Relief::default());
    settle(&mut plain, mountain);
    let before = plain.picture();
    assert!(plain.engine.terrain_wanted().is_empty());
    let mut b = bench(c, ALL);
    settle(&mut b, mountain);
    assert!(b.picture() != before);
    assert!(b.engine.terrain_bytes() > 0);
    b.engine.set_relief(Relief::default());
    settle(&mut b, mountain);
    assert!(b.picture() == before);
    assert_eq!(b.engine.terrain_bytes(), 0);
    assert_eq!(b.engine.elevation(center()), None);
}

#[test]
fn elevation_comes_from_the_loaded_tiles() {
    let mut b = bench(camera(12.0, 0.0, 0.0), SHADING);
    assert_eq!(b.engine.elevation(center()), None);
    settle(
        &mut b,
        |[x, y]| {
            if x > 2.0 { f64::NAN } else { mountain([x, y]) }
        },
    );
    let view = b.engine.view();
    for s in [[200.0, 200.0], [150.0, 230.0], [90.0, 120.0]] {
        let w = view.unproject(s).unwrap();
        let (h, want) = (b.engine.elevation(w).unwrap(), mountain(km(w)));
        assert!((h - want).abs() < 3.0, "{h} {want}");
    }
    let east = view.unproject([390.0, 200.0]).unwrap();
    assert!(km(east)[0] > 2.1);
    assert_eq!(b.engine.elevation(east), None);
}

#[test]
fn a_missing_or_damaged_tile_is_replaced_by_a_coarser_one() {
    let mut b = bench(camera(12.0, 0.0, 0.0), SHADING);
    for _ in 0..60 {
        b.frame(100.0);
        for id in b.engine.wanted().to_vec() {
            b.engine.tile_empty(id);
        }
        for id in b.engine.terrain_wanted().to_vec() {
            match id.z {
                11 => b.engine.terrain_ready(id, None),
                10 => assert!(b.engine.terrain_blob(id, &[1, 2, 3]).is_err()),
                _ => b.engine.terrain_blob(id, &blob(id, mountain)).unwrap(),
            }
        }
    }
    assert!(b.engine.idle(), "damaged tiles are not asked for again");
    let px = b.picture();
    assert!(sum(at(&px, 160.0, 160.0)) > sum(at(&px, 240.0, 240.0)) + 20);
    // Coarse heights may lie beyond the end of the data.
    assert_eq!(b.engine.elevation(center()), None);
}

#[test]
fn old_terrain_leaves_when_memory_is_short() {
    let mut b = bench(camera(12.0, 0.0, 0.0), ALL);
    settle(&mut b, mountain);
    let one = b.engine.terrain_bytes();
    b.engine.budget = 1;
    for i in 1..5 {
        let mut c = camera(12.0, 0.0, 0.0);
        c.center.x += 0.0015 * f64::from(i);
        b.engine.jump(c);
        settle(&mut b, mountain);
    }
    assert!(b.engine.terrain_bytes() <= one * 2);
    assert!(b.engine.elevation(center()).is_none());
}

#[test]
fn contours_are_drawn_and_labelled() {
    let mut b = bench(
        camera(12.0, 0.0, 0.0),
        Relief {
            contours: true,
            ..Relief::default()
        },
    );
    settle(&mut b, mountain);
    let labels = b.engine.visible_labels();
    let metres: Vec<i32> = labels.iter().filter_map(|l| l.parse().ok()).collect();
    assert!(!metres.is_empty(), "{labels:?}");
    assert!(metres.iter().all(|m| m % 250 == 0 && *m > 500 && *m < 2500));
    // Labels of lines are not features.
    for y in (0..400).step_by(20) {
        for x in (0..400).step_by(20) {
            assert!(b.engine.query([f64::from(x), f64::from(y)], 3.0).is_empty());
        }
    }
}

#[test]
fn overlays_and_projection_follow_the_surface() {
    let mut b = bench(camera(12.5, 30.0, 60.0), SURFACE);
    let c = center();
    b.engine.set_overlay(
        "route",
        Some(Overlay {
            kind: OverlayKind::Line,
            parts: vec![vec![
                World {
                    x: c.x - 0.0002,
                    ..c
                },
                World {
                    x: c.x + 0.0002,
                    ..c
                },
            ]],
            polygons: Vec::new(),
            color: [1.0, 0.0, 0.0, 1.0],
            width: 8.0,
            outline_color: [0.0; 4],
            outline: 0.0,
            order: 0,
        }),
    );
    settle(&mut b, mountain);
    let view = b.engine.view();
    let ground = view.ground().expect("a raised map");
    assert!((ground.lift - 1.0).abs() < 1e-9);
    // The camera stands on the summit.
    assert!((ground.base - 2500.0).abs() < 5.0, "{}", ground.base);
    let px = b.picture();
    for d in [-0.00005, -0.00002, 0.0, 0.00002, 0.00005] {
        let w = World { x: c.x + d, ..c };
        let s = view.project(w).unwrap();
        if view.hidden(view.local(w)) {
            continue;
        }
        let red = at(&px, s[0], s[1]);
        assert!(red[0] > 200 && red[1] < 60, "{d}: {s:?} {red:?}");
        let back = view.unproject(s).unwrap();
        let p = view.project(back).unwrap();
        assert!(far(p, s) < 0.05, "{s:?} {p:?}");
    }
    // The plain lies 2 km lower than the summit.
    let foot = World {
        x: c.x + 0.00008,
        y: c.y + 0.00008,
    };
    let flat = mapengine::camera::View::new(view.camera, view.viewport, Projection::Mercator);
    assert!(view.project(foot).unwrap()[1] > flat.project(foot).unwrap()[1] + 20.0);
}

#[test]
fn labels_are_placed_for_the_surface_as_it_stands() {
    let mut b = bench(
        camera(12.0, 20.0, 70.0),
        Relief {
            contours: true,
            ..Relief::default()
        },
    );
    settle(&mut b, jagged);
    // Everything is loaded, so only the rising ground moves the labels.
    b.engine.set_relief(Relief {
        contours: true,
        ..SURFACE
    });
    settle(&mut b, jagged);
    let shown = b.engine.visible_labels();
    assert!(shown.len() > 3, "{shown:?}");
    // This places them again and must find nothing to change.
    b.engine.set_visible(Group::Labels, true);
    settle(&mut b, jagged);
    assert_eq!(shown, b.engine.visible_labels());
}

#[test]
fn a_raised_map_has_no_holes() {
    // Without the shade every pixel of ground has the colour of the ground.
    for (zoom, bearing, pitch) in [(9.4, 10.0, 60.0), (11.3, 100.0, 45.0), (13.2, 200.0, 70.0)] {
        let mut b = bench(camera(zoom, bearing, pitch), SURFACE);
        let c = center();
        let r = 0.02;
        let ring = [(-r, -r), (r, -r), (r, r), (-r, r)];
        b.engine.set_overlay(
            "all",
            Some(Overlay {
                kind: OverlayKind::Fill,
                parts: vec![
                    ring.iter()
                        .map(|(x, y)| World {
                            x: c.x + x,
                            y: c.y + y,
                        })
                        .collect(),
                ],
                polygons: vec![1],
                color: [1.0, 0.0, 0.0, 1.0],
                width: 0.0,
                outline_color: [0.0; 4],
                outline: 0.0,
                order: 0,
            }),
        );
        settle(&mut b, jagged);
        let px = b.picture();
        let view = b.engine.view();
        let mut holes = 0;
        for y in 0..SIZE {
            for x in 0..SIZE {
                let s = [x as f64 + 0.5, y as f64 + 0.5];
                // Far ground fades into the haze.
                let Some((_, depth)) = view.cast(s) else {
                    continue;
                };
                if depth > view.distance * 1.5 {
                    continue;
                }
                let c = at(&px, s[0], s[1]);
                holes += usize::from(c[0] < 150 || c[1] > 100);
            }
        }
        assert_eq!(holes, 0, "zoom {zoom}");
    }
}

#[test]
fn gestures_hold_the_ground_under_the_pointer() {
    let mut b = bench(camera(12.0, 0.0, 55.0), SURFACE);
    settle(&mut b, jagged);
    for (from, to) in [
        ([200.0, 260.0], [240.0, 300.0]),
        ([120.0, 220.0], [150.0, 200.0]),
        ([300.0, 300.0], [220.0, 330.0]),
    ] {
        let w = b.engine.view().unproject(from).unwrap();
        b.engine.drag(from, to);
        let s = b.engine.view().project(w).unwrap();
        assert!(far(s, to) < 1.5, "drag: {s:?} instead of {to:?}");
        b.frame(16.0);
    }
    for (zoom, bearing, pitch) in [(0.4, 0.0, 0.0), (0.0, 25.0, 0.0), (-0.3, -10.0, 3.0)] {
        let p = [150.0, 280.0];
        let w = b.engine.view().unproject(p).unwrap();
        b.engine.adjust(p, zoom, bearing, pitch);
        let s = b.engine.view().project(w).unwrap();
        assert!(far(s, p) < 1.5, "{zoom} {bearing} {pitch}: {s:?}");
        b.frame(16.0);
    }
}

#[test]
fn the_camera_stays_above_the_ground() {
    let mut b = bench(camera(12.0, 0.0, 70.0), SURFACE);
    settle(&mut b, jagged);
    let mut deepest = f64::MAX;
    for i in 0..60 {
        let p = [200.0, 240.0];
        match i % 4 {
            0 => b.engine.adjust(p, 0.35, 0.0, 0.0),
            1 => b.engine.adjust(p, 0.0, 37.0, 5.0),
            _ => b.engine.drag(p, [200.0, 330.0]),
        }
        settle(&mut b, jagged);
        let view = b.engine.view();
        let e = view.eye();
        deepest = deepest.min((e[2] - view.height([e[0], e[1]])) / view.distance);
    }
    assert!(deepest > 0.03, "{deepest}");
}

#[test]
fn a_slow_load_does_not_move_the_eye_away() {
    let start = camera(15.5, 30.0, 55.0);
    let mut b = bench(start, SURFACE);
    let high = |_| 2500.0;
    let c = center();
    // The ground around comes long before the one in the middle.
    let middle = |id: TileId| {
        let n = f64::from(1u32 << id.z);
        (id.x, id.y) == ((c.x * n) as u32, (c.y * n) as u32)
    };
    for _ in 0..40 {
        b.frame(100.0);
        for id in b.engine.terrain_wanted().to_vec() {
            if !middle(id) {
                b.engine.terrain_blob(id, &blob(id, high)).unwrap();
            }
        }
    }
    settle(&mut b, high);
    assert_eq!(b.engine.camera().zoom, start.zoom);
}

#[test]
fn the_ground_stays_flat_from_above_far_away_and_on_the_globe() {
    for (c, p) in [
        (camera(12.0, 0.0, 0.0), Projection::Mercator),
        (camera(6.0, 0.0, 60.0), Projection::Mercator),
        (camera(3.0, 0.0, 40.0), Projection::Globe),
    ] {
        let mut b = bench(c, SURFACE);
        b.engine.set_projection(p);
        settle(&mut b, mountain);
        assert!(b.engine.view().ground().is_none());
    }
}

#[test]
fn a_still_map_draws_nothing() {
    let mut b = bench(camera(12.0, 0.0, 60.0), ALL);
    settle(&mut b, mountain);
    let before = b.engine.camera();
    assert!(!b.engine.needs_frame());
    b.frame(5000.0);
    assert!(!b.engine.needs_frame());
    assert_eq!(b.engine.camera(), before);
}

#[test]
fn data_covers_only_its_rectangle() {
    let data = Coverage {
        min: center(),
        max: center(),
        min_zoom: 0,
        max_zoom: MAX_ZOOM,
    };
    let mut b = bench(camera(12.0, 0.0, 0.0), SHADING);
    b.engine.set_terrain(data.min, data.max, MAX_ZOOM);
    b.frame(16.0);
    assert!(b.engine.terrain_wanted().iter().all(|id| data.touches(*id)));
    assert!(!b.engine.terrain_wanted().is_empty());
}

#[test]
fn slopes_are_shaded_on_the_globe() {
    let mut b = bench(camera(5.0, 0.0, 0.0), SHADING);
    b.engine.set_projection(Projection::Globe);
    settle(&mut b, |[x, y]| 6000.0 * (-(x * x + y * y) / 7200.0).exp());
    assert!(b.engine.view().globe > 0.0);
    let px = b.picture();
    let (lit, dark) = (at(&px, 175.0, 175.0), at(&px, 225.0, 225.0));
    assert!(sum(lit) > sum(dark) + 10, "{lit:?} {dark:?}");
}

#[test]
fn a_flat_map_gives_back_the_memory_of_the_raised_one() {
    let mut b = bench(camera(12.0, 0.0, 60.0), SHADING);
    settle(&mut b, mountain);
    let flat = b.engine.gpu_bytes();
    b.engine.set_relief(ALL);
    settle(&mut b, mountain);
    let raised = b.engine.gpu_bytes();
    b.engine.set_relief(SHADING);
    settle(&mut b, mountain);
    // Heights and contour lines of the tiles stay for the next time.
    let after = b.engine.gpu_bytes();
    assert!(raised > flat + 4_000_000 && after < flat + (raised - flat) / 2);
}

/// Tiles of two layers, red on the left of the divider and blue on the right.
fn compared(b: &mut Bench, land: Land) {
    let c = center();
    let layer = |side| Picture {
        data: Coverage {
            min: World {
                x: c.x - 0.02,
                y: c.y - 0.02,
            },
            max: World {
                x: c.x + 0.02,
                y: c.y + 0.02,
            },
            min_zoom: 0,
            max_zoom: 12,
        },
        detail: None,
        opacity: 1.0,
        fade: None,
        order: 0,
        night: false,
        poles: None,
        side,
    };
    for (id, side, rgba) in [
        ("old", Side::Left, [255, 0, 0, 255]),
        ("new", Side::Right, [0, 0, 255, 255]),
    ] {
        b.engine.set_picture(id, Some(layer(side)), true);
        for _ in 0..60 {
            b.frame(100.0);
            for t in b.engine.picture_wanted(id).to_vec() {
                b.engine.picture_ready(id, t, Some(rgba.repeat(256 * 256)));
            }
        }
    }
    settle(b, land);
}

#[test]
fn the_divider_is_straight_over_mountains() {
    for (bearing, pitch) in [(0.0, 60.0), (40.0, 45.0)] {
        let mut b = bench(camera(12.0, bearing, pitch), SURFACE);
        settle(&mut b, jagged);
        let bare = b.engine.gpu_bytes();
        compared(&mut b, jagged);
        assert!(b.engine.view().ground().is_some());
        let one = b.engine.gpu_bytes();
        for share in [0.2, 0.75] {
            b.engine.set_compare(Some(share));
            settle(&mut b, jagged);
            let px = b.picture();
            let border = (share * SIZE as f64).round() as usize;
            let mut rows = 0;
            for y in SIZE / 3..SIZE {
                let hue = |x: usize| {
                    let [r, _, b] = at(&px, x as f64, y as f64);
                    (r - b).signum()
                };
                // The software renderer may share the last pixel before it.
                if hue(border - 2) == 0 || hue(border) == 0 {
                    continue;
                }
                rows += 1;
                assert!((0..border - 1).all(|x| hue(x) >= 0), "{share} {y}");
                assert!((border..SIZE).all(|x| hue(x) <= 0), "{share} {y}");
            }
            assert!(rows > SIZE / 2, "{rows}");
        }
        // The second ground is there only while something is compared.
        assert!(b.engine.gpu_bytes() > one);
        b.engine.set_compare(None);
        settle(&mut b, jagged);
        assert_eq!(b.engine.gpu_bytes(), one);
        for id in ["old", "new"] {
            b.engine.set_picture(id, None, false);
        }
        settle(&mut b, jagged);
        assert_eq!(b.engine.gpu_bytes(), bare);
    }
}

#[test]
fn mountains_grow_smoothly_and_stay_true_in_numbers() {
    let mut b = bench(camera(11.0, 0.0, 60.0), SURFACE);
    settle(&mut b, mountain);
    let usual = b.picture();
    let top = |b: &Bench| b.engine.view().project(center()).unwrap();
    // The camera stands on the top: what moves is the plain below.
    let foot = World {
        x: center().x - 0.0003,
        ..center()
    };
    let step = |b: &Bench| b.engine.view().project(foot).unwrap()[1] - top(b)[1];
    let (low, height) = (step(&b), b.engine.elevation(center()).unwrap());
    b.engine.set_exaggeration(3.0);
    b.frame(16.0);
    let first = step(&b);
    assert!(first > low && first < low * 1.5, "{low} {first}");
    settle(&mut b, mountain);
    // Perspective makes near things larger still.
    let high = step(&b);
    assert!(high > low * 2.0 && high < low * 5.0, "{low} {high}");
    assert_eq!(b.engine.elevation(center()), Some(height));
    assert!(b.picture() != usual);
    // The eye is not inside of a mountain.
    let v = b.engine.view();
    let e = v.eye();
    assert!(e[2] > v.height([e[0], e[1]]));
    b.engine.set_exaggeration(f64::NAN);
    settle(&mut b, mountain);
    // `clear` may have moved the eye away from the higher ground.
    b.engine.jump(camera(11.0, 0.0, 60.0));
    settle(&mut b, mountain);
    assert!(b.picture() == usual);
}

/// Ground that rises to the east by `degrees`.
fn ramp<const TENTHS: i32>([x, _]: [f64; 2]) -> f64 {
    let rise = (f64::from(TENTHS) / 10.0).to_radians().tan();
    (2000.0 + x * 1000.0 * rise).clamp(0.0, 6000.0)
}

#[test]
fn slopes_have_the_colour_of_their_class() {
    let lands: [(Land, usize); 6] = [
        (ramp::<30>, 0),
        (ramp::<100>, 1),
        (ramp::<200>, 2),
        (ramp::<300>, 3),
        (ramp::<400>, 4),
        (ramp::<500>, 5),
    ];
    for theme in [Theme::Dark, Theme::Light] {
        let mut seen: Vec<[i32; 3]> = Vec::new();
        for (land, class) in lands {
            let mut b = bench(camera(12.0, 0.0, 0.0), Relief::default());
            b.engine.set_theme(theme);
            settle(&mut b, land);
            let (bare, before) = (b.picture(), b.engine.gpu_bytes());
            b.engine.set_slopes(true);
            settle(&mut b, land);
            assert!(b.engine.terrain_bytes() > 0);
            let px = b.picture();
            let c = at(&px, 200.0, 200.0);
            assert_eq!(at(&px, 120.0, 260.0), c, "{class}");
            if class == 0 {
                assert_eq!(c, at(&bare, 200.0, 200.0));
            } else {
                assert!(!seen.contains(&c), "{class} {c:?}");
            }
            seen.push(c);
            b.engine.set_slopes(false);
            settle(&mut b, land);
            assert!(b.picture() == bare);
            // Only the grid that all slopes share stays.
            assert_eq!(b.engine.terrain_bytes(), 0);
            assert!(b.engine.gpu_bytes() < before + 300_000);
        }
    }
}
