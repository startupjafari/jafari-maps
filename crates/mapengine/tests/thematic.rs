//! Wind, flows, cells and heat on a map without tiles.

use geocore::Coord;
use geoformat::raster::{HeightTile, SAMPLES};
use hexgrid::Cell;
use mapengine::camera::{Camera, Projection, World};
use mapengine::cover::Coverage;
use mapengine::effects::Profile;
use mapengine::effects::flow::Flows;
use mapengine::effects::heat::Points;
use mapengine::effects::hexes::Cells;
use mapengine::effects::moments::{Moment, Moments};
use mapengine::effects::solids::Body;
use mapengine::effects::wind::{Field, Wind};
use mapengine::relief::Relief;

mod common;
use common::Bench;

const SIZE: usize = 300;
const HOME: [f64; 2] = [71.4, 51.1];

fn camera(at: [f64; 2], zoom: f64, pitch: f64) -> Camera {
    Camera {
        center: World::from_lnglat(at[0], at[1]),
        zoom,
        bearing: 0.0,
        pitch,
    }
}

fn settle(b: &mut Bench) {
    for _ in 0..200 {
        b.frame(20.0);
        for id in b.engine.wanted().to_vec() {
            b.engine.tile_empty(id);
        }
        for id in b.engine.terrain_wanted().to_vec() {
            let land = HeightTile::new(vec![3000.0; SAMPLES * SAMPLES]).unwrap();
            let land = land.encode(10, 1).unwrap();
            b.engine.terrain_blob(id, &land).unwrap();
        }
        if b.engine.idle() {
            return;
        }
    }
    panic!("the map never settles");
}

fn bench(at: [f64; 2], zoom: f64, pitch: f64, globe: bool) -> Bench {
    let world = Coverage {
        min: World { x: 0.0, y: 0.0 },
        max: World { x: 1.0, y: 1.0 },
        min_zoom: 0,
        max_zoom: 14,
    };
    let mut b = Bench::over([SIZE as u32; 2], 1.0, world);
    if globe {
        b.engine.set_projection(Projection::Globe);
    }
    b.engine.jump(camera(at, zoom, pitch));
    settle(&mut b);
    b
}

/// Changed pixels: number, middle.
fn changed(a: &[u8], b: &[u8]) -> (usize, [f64; 2]) {
    let (mut n, mut sum) = (0, [0.0; 2]);
    for (i, (p, q)) in a.chunks(4).zip(b.chunks(4)).enumerate() {
        if p.iter().zip(q).any(|(p, q)| p.abs_diff(*q) > 6) {
            n += 1;
            sum[0] += (i % SIZE) as f64;
            sum[1] += (i / SIZE) as f64;
        }
    }
    (n, sum.map(|s| s / n.max(1) as f64))
}

fn cells(at: [f64; 2], resolution: u8, rings: u32, height: f32) -> Cells {
    let c = Cell::at(Coord::from_degrees(at[0], at[1]), resolution).unwrap();
    let cells = if rings == 0 { vec![c] } else { c.disk(rings) };
    Cells {
        colors: vec![[255, 60, 0, 255]; cells.len()],
        heights: if height > 0.0 {
            vec![height; cells.len()]
        } else {
            vec![]
        },
        cells,
        outline: None,
        order: 0,
    }
}

fn line(points: Vec<[f64; 2]>, arc: bool) -> Flows {
    Flows {
        lines: vec![points],
        arc,
        height: 0.2,
        widths: vec![4.0],
        colors: vec![[0, 255, 0, 255]],
        speeds: vec![40.0],
        outline: None,
        order: 0,
    }
}

fn heat(points: Vec<[f64; 2]>) -> Points {
    Points {
        points,
        radius: 40.0,
        ramp: vec![[0.0, 0.0, 1.0, 1.0], [1.0, 0.0, 0.0, 1.0]],
        ..Points::default()
    }
}

fn steady(u: f32, v: f32) -> Field {
    let n = 20 * 10;
    let world = [-180.0, -90.0, 180.0, 90.0];
    Field::new(world, 20, 10, &vec![u; n], &vec![v; n]).unwrap()
}

type Turn = fn(&mut Bench, bool);

fn events(points: Vec<[f64; 2]>, flare: f32) -> Moments {
    let n = points.len();
    Moments {
        points,
        times: (0..n).map(|i| i as f32 * 10.0).collect(),
        widths: vec![12.0; n],
        flares: vec![flare; n],
        colors: vec![[255, 60, 0, 255]; n],
        order: 0,
    }
}

/// A box around a place with sides of twice `half` degrees.
fn body(at: [f64; 2], half: f64, height: f32) -> Body {
    let c = |i: usize| {
        let [x, y] = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]][i % 4];
        [at[0] + x * half, at[1] + y * half]
    };
    let mut b = Body::default();
    let mut triangle = |t: [(usize, f32); 3]| {
        b.corners.extend(t.map(|v| c(v.0)));
        b.heights.extend(t.map(|v| v.1));
        b.colors.push([255, 60, 0, 255]);
    };
    triangle([0, 1, 2].map(|i| (i, height)));
    triangle([0, 2, 3].map(|i| (i, height)));
    for i in 0..4 {
        triangle([(i, 0.0), (i + 1, 0.0), (i + 1, height)]);
        triangle([(i, 0.0), (i + 1, height), (i, height)]);
    }
    b
}

const ALL: [(&str, Turn); 6] = [
    ("solids", |b, on| {
        b.engine
            .set_solids("a", on.then(|| body(HOME, 0.8, 50_000.0)));
    }),
    ("events", |b, on| {
        let data = on.then(|| events(vec![HOME], 20.0));
        b.engine.set_moments("a", data.as_ref());
    }),
    ("hexes", |b, on| {
        let data = on.then(|| cells(HOME, 4, 3, 50_000.0));
        b.engine.set_hexes("a", data);
    }),
    ("heat", |b, on| {
        b.engine.set_heat("a", on.then(|| heat(vec![HOME])));
    }),
    ("wind", |b, on| {
        let field = on.then(|| steady(9.0, 4.0));
        b.engine.set_wind(field, None, 1.0, 0.0);
    }),
    ("flows", |b, on| {
        let l = vec![HOME, [HOME[0] + 2.0, HOME[1] + 1.0]];
        b.engine.set_flows("a", on.then(|| line(l, false)));
    }),
];

#[test]
fn an_effect_that_is_off_leaves_no_trace() {
    for (zoom, pitch, globe) in [(5.0, 0.0, false), (5.0, 50.0, false), (2.5, 0.0, true)] {
        let mut b = bench(HOME, zoom, pitch, globe);
        let (before, bytes) = (b.picture(), b.engine.gpu_bytes());
        for (name, turn) in ALL {
            turn(&mut b, true);
            assert!(b.engine.needs_frame(), "{name}");
            settle(&mut b);
            let (n, _) = changed(&before, &b.picture());
            assert!(n > 20, "{name}: {n} pixels");
            assert!(b.engine.gpu_bytes() > bytes, "{name}");
            turn(&mut b, false);
            settle(&mut b);
            assert!(b.picture() == before, "{name}");
            assert_eq!(b.engine.gpu_bytes(), bytes, "{name}");
            assert!(!b.engine.needs_frame(), "{name}: no frames at rest");
        }
    }
}

#[test]
fn only_wind_and_flows_move_and_only_while_they_may() {
    let mut b = bench(HOME, 5.0, 0.0, false);
    for (name, turn) in ALL {
        turn(&mut b, true);
        settle(&mut b);
        let moves = matches!(name, "wind" | "flows");
        assert_eq!(b.engine.needs_frame(), moves, "{name}");
        if moves {
            let was = b.picture();
            for _ in 0..10 {
                b.frame(30.0);
            }
            assert!(changed(&was, &b.picture()).0 > 5, "{name}");
        }
        // Asked by the user, or a weak device.
        for (reduced, profile) in [(true, Profile::Balanced), (false, Profile::Performance)] {
            b.engine.set_reduced_motion(reduced);
            b.engine.set_profile(profile);
            settle(&mut b);
            assert!(!b.engine.needs_frame(), "{name}");
            let was = b.picture();
            b.frame(500.0);
            b.frame(500.0);
            assert!(b.picture() == was, "{name} stands still");
        }
        b.engine.set_profile(Profile::Balanced);
        turn(&mut b, false);
    }
}

#[test]
fn particles_go_where_the_wind_goes() {
    // East, north, and east seen from a camera that looks to the east.
    for (u, v, bearing, way) in [
        (12.0, 0.0, 0.0, [1.0, 0.0]),
        (0.0, 12.0, 0.0, [0.0, -1.0]),
        (12.0, 0.0, 90.0, [0.0, -1.0]),
    ] {
        for (globe, zoom, pitch) in [(false, 5.0, 0.0), (true, 3.0, 0.0), (false, 5.0, 40.0)] {
            let mut b = bench(HOME, zoom, pitch, globe);
            b.engine.jump(Camera {
                bearing,
                ..camera(HOME, zoom, pitch)
            });
            settle(&mut b);
            let empty = b.picture();
            // Wind at one place only: heads are the brightest and ahead.
            let around = [HOME[0] - 1.5, HOME[1] - 1.0, HOME[0] + 1.5, HOME[1] + 1.0];
            let small = Field::new(around, 2, 2, &[u; 4], &[v; 4]).unwrap();
            b.engine.set_wind(Some(small), None, 3.0, 0.0);
            let (mut head, mut weight, mut all, mut n) = ([0.0; 2], 0.0, [0.0; 2], 0.0);
            for frame in 0..90 {
                b.frame(33.0);
                if frame < 30 || frame % 6 != 0 {
                    continue;
                }
                for (i, (p, q)) in b.picture().chunks(4).zip(empty.chunks(4)).enumerate() {
                    let d = f64::from(p[1].abs_diff(q[1]));
                    if d > 6.0 {
                        let at = [(i % SIZE) as f64, (i / SIZE) as f64];
                        for i in 0..2 {
                            head[i] += at[i] * d.powi(3);
                            all[i] += at[i];
                        }
                        weight += d.powi(3);
                        n += 1.0;
                    }
                }
            }
            assert!(n > 100.0);
            let ahead = [0, 1].map(|i| head[i] / weight - all[i] / n);
            let dot = ahead[0] * way[0] + ahead[1] * way[1];
            let aside = (ahead[0] * way[1] - ahead[1] * way[0]).abs();
            assert!(
                dot > 1.0 && aside < dot,
                "{u} {v} {bearing} {globe} {pitch}: {ahead:?}"
            );
        }
    }
}

#[test]
fn wind_is_not_drawn_where_nothing_is_known() {
    let mut b = bench([0.0, 0.0], 3.0, 0.0, false);
    let empty = b.picture();
    let (c, r) = (61, 61);
    let east: Vec<f32> = (0..c * r)
        .map(|i| if i % c > 30 { f32::NAN } else { -10.0 })
        .collect();
    let field = Field::new([-60.0, -60.0, 60.0, 60.0], c, r, &east, &vec![0.0; c * r]);
    b.engine.set_wind(field, None, 2.0, 0.0);
    for profile in [Profile::Ultra, Profile::Performance] {
        b.engine.set_profile(profile);
        for _ in 0..30 {
            b.frame(33.0);
        }
        let mut sides = [0; 2];
        for (i, (p, q)) in empty.chunks(4).zip(b.picture().chunks(4)).enumerate() {
            // An arrow stands with its middle on its place.
            let x = i % SIZE;
            if p != q && x.abs_diff(SIZE / 2) > 25 {
                sides[usize::from(x > SIZE / 2)] += 1;
            }
        }
        assert!(sides[0] > 40 && sides[1] == 0, "{profile:?} {sides:?}");
    }
}

#[test]
fn another_field_comes_smoothly() {
    let mut b = bench(HOME, 5.0, 0.0, false);
    b.engine.set_wind(Some(steady(8.0, 0.0)), None, 1.0, 0.0);
    settle(&mut b);
    b.engine.set_wind(Some(steady(0.0, 8.0)), None, 1.0, 400.0);
    let memory = |b: &mut Bench| b.engine.effect::<Wind>(|_| unreachable!()).memory();
    let both = memory(&mut b);
    let mut frames = 0;
    while !b.engine.idle() {
        b.frame(20.0);
        frames += 1;
        assert!(frames < 40);
    }
    assert!((19..=23).contains(&frames), "{frames}");
    assert!(memory(&mut b) < both, "the old one is gone");
    b.engine.set_reduced_motion(true);
    b.engine.set_wind(Some(steady(8.0, 0.0)), None, 1.0, 400.0);
    b.frame(20.0);
    b.frame(20.0);
    assert!(b.engine.idle(), "at once");
}

#[test]
fn cells_are_found_where_they_are_drawn() {
    // A usual place, the 180th meridian, near the pole, a pentagon.
    let pentagon = Cell::parse("821c07fffffffff").unwrap().center();
    for (at, zoom, resolution) in [
        (HOME, 6.0, 4),
        ([180.0, 65.0], 5.0, 3),
        ([-179.99, -17.0], 5.0, 3),
        ([10.0, 84.0], 3.0, 2),
        ([pentagon.lon_deg(), pentagon.lat_deg()], 3.0, 2),
    ] {
        for (globe, pitch, height) in [
            (false, 0.0, 0.0),
            (true, 0.0, 0.0),
            (false, 40.0, 20_000.0),
            (true, 0.0, 80_000.0),
        ] {
            let mut b = bench(at, zoom, pitch, globe);
            let empty = b.picture();
            b.engine
                .set_hexes("a", Some(cells(at, resolution, 0, height)));
            settle(&mut b);
            let now = b.picture();
            let what = format!("{at:?} {globe} {pitch} {height}");
            assert!(changed(&empty, &now).0 > 100, "{what}");
            let mut wrong = 0;
            for y in (2..SIZE).step_by(7) {
                for x in (2..SIZE).step_by(7) {
                    let i = (y * SIZE + x) * 4;
                    let drawn = empty[i..i + 3] != now[i..i + 3];
                    let s = [x as f64 + 0.5, y as f64 + 0.5];
                    let found = !b.engine.thematic_at(s, 0.0).1.is_empty();
                    wrong += usize::from(drawn != found);
                }
            }
            // Smooth edges.
            assert!(wrong <= 16, "{what}: {wrong} of 1849");
        }
    }
}

#[test]
fn columns_are_flat_from_above_and_for_a_weak_device() {
    let mut b = bench(HOME, 5.0, 0.0, false);
    b.engine.set_hexes("a", Some(cells(HOME, 4, 2, 90_000.0)));
    settle(&mut b);
    let above = b.picture();
    b.engine.set_hexes("a", Some(cells(HOME, 4, 2, 0.0)));
    settle(&mut b);
    assert!(changed(&above, &b.picture()).0 < 100, "from above");
    b.engine.jump(camera(HOME, 5.0, 50.0));
    settle(&mut b);
    let flat = b.picture();
    b.engine.set_hexes("a", Some(cells(HOME, 4, 2, 90_000.0)));
    settle(&mut b);
    let (n, middle) = changed(&flat, &b.picture());
    assert!(n > 500 && middle[1] < 150.0, "they go up: {n} {middle:?}");
    b.engine.set_profile(Profile::Performance);
    settle(&mut b);
    assert!(b.picture() == flat);
}

#[test]
fn flows_are_found_by_the_pointer() {
    let mut b = bench(HOME, 5.0, 0.0, false);
    let (a, c) = ([HOME[0] - 4.0, HOME[1]], [HOME[0] + 4.0, HOME[1]]);
    let mut two = line(vec![a, c], false);
    two.lines.push(vec![HOME, [HOME[0], HOME[1] + 5.0]]);
    two.widths = vec![4.0; 2];
    two.colors = vec![[0, 255, 0, 255]; 2];
    two.speeds = vec![0.0, 20.0];
    b.engine.set_flows("a", Some(two));
    settle(&mut b);
    let mid = SIZE as f64 / 2.0;
    let of = |b: &Bench, x: f64, y: f64| -> Vec<u32> {
        let hits = b.engine.thematic_at([x, y], 3.0).0;
        hits.iter().map(|h| h.index).collect()
    };
    assert_eq!(of(&b, mid + 60.0, mid), [0]);
    assert_eq!(of(&b, mid, mid - 60.0), [1]);
    assert_eq!(of(&b, mid, mid), [1, 0], "the upper one first");
    assert!(of(&b, mid + 60.0, mid + 12.0).is_empty());
    let hit = &b.engine.thematic_at([mid + 60.0, mid], 3.0).0[0];
    let (lng, lat) = hit.at.to_lnglat();
    assert!((lat - HOME[1]).abs() < 0.05 && lng > HOME[0] && lng < c[0]);

    // An arc stands high: it is found in the air, not on the ground below.
    b.engine.jump(camera(HOME, 5.0, 60.0));
    let mut high = line(vec![a, c], true);
    high.height = 0.15;
    b.engine.set_flows("a", Some(high));
    settle(&mut b);
    let found: Vec<usize> = (0..SIZE)
        .filter(|y| !of(&b, mid, *y as f64).is_empty())
        .collect();
    let last = found.last().copied();
    assert!(last.is_some_and(|y| y < SIZE / 2 - 20), "{found:?}");

    // Behind the globe there is nothing.
    b.engine.set_projection(Projection::Globe);
    let far = vec![[-109.0, -51.0], [-108.0, -51.0]];
    b.engine.set_flows("a", Some(line(far, false)));
    b.engine.jump(camera(HOME, 1.0, 0.0));
    settle(&mut b);
    for y in (0..SIZE).step_by(3) {
        let y = y as f64;
        assert!(of(&b, mid, y).is_empty() && of(&b, y, mid).is_empty());
    }
}

#[test]
fn a_flow_over_the_end_of_the_world_is_short() {
    for globe in [false, true] {
        let mut b = bench([180.0, 60.0], 4.0, 0.0, globe);
        let empty = b.picture();
        for arc in [false, true] {
            let l = vec![[175.0, 60.0], [-175.0, 60.0]];
            b.engine.set_flows("a", Some(line(l, arc)));
            settle(&mut b);
            let (n, middle) = changed(&empty, &b.picture());
            assert!((300..6000).contains(&n), "{globe} {arc} {n}");
            assert!((middle[0] - 150.0).abs() < 25.0, "{globe} {arc} {middle:?}");
        }
    }
}

#[test]
fn heat_is_hottest_where_the_points_are() {
    for (at, globe, pitch) in [
        (HOME, false, 0.0),
        (HOME, true, 0.0),
        ([180.0, 10.0], false, 0.0),
        ([180.0, 10.0], true, 0.0),
        (HOME, false, 50.0),
    ] {
        let mut b = bench(at, 3.0, pitch, globe);
        let empty = b.picture();
        b.engine.set_heat("a", Some(heat(vec![at; 3])));
        settle(&mut b);
        let now = b.picture();
        let (n, middle) = changed(&empty, &now);
        assert!((1000..9000).contains(&n), "{at:?} {globe} {pitch}: {n}");
        assert!(middle.iter().all(|m| (m - 150.0).abs() < 8.0), "{middle:?}");
        let i = (150 * SIZE + 150) * 4;
        assert!(now[i] > 230 && now[i + 2] < 25, "{:?}", &now[i..i + 3]);
        assert!(!b.engine.needs_frame());
    }
}

#[test]
fn everything_stands_on_the_raised_ground() {
    let mut b = bench(HOME, 9.0, 60.0, false);
    let c = World::from_lnglat(HOME[0], HOME[1]);
    let corner = |d: f64| World {
        x: c.x + d / 512.0,
        y: c.y + d / 512.0,
    };
    b.engine.set_terrain(corner(-4.0), corner(4.0), 11);
    b.engine.set_relief(Relief {
        surface: true,
        ..Relief::default()
    });
    settle(&mut b);
    assert!(b.engine.view().ground().is_some());
    let (before, bytes) = (b.picture(), b.engine.gpu_bytes());
    let set: [(&str, Turn); 5] = [
        ("hexes", |b, on| {
            let data = on.then(|| cells(HOME, 7, 2, 4000.0));
            b.engine.set_hexes("a", data);
        }),
        ("solids", |b, on| {
            b.engine
                .set_solids("a", on.then(|| body(HOME, 0.05, 4000.0)));
        }),
        ALL[2],
        ALL[3],
        ("flows", |b, on| {
            let l = vec![[HOME[0] - 0.2, HOME[1]], [HOME[0] + 0.2, HOME[1]]];
            b.engine.set_flows("a", on.then(|| line(l, false)));
        }),
    ];
    for (name, turn) in set {
        turn(&mut b, true);
        settle(&mut b);
        let (n, middle) = changed(&before, &b.picture());
        assert!(n > 100, "{name}");
        if name == "flows" {
            // The camera looks at the ground, not at the sea below it.
            assert!((middle[1] - 150.0).abs() < 12.0, "{middle:?}");
        }
        turn(&mut b, false);
        settle(&mut b);
        assert!(b.picture() == before, "{name}");
        assert_eq!(b.engine.gpu_bytes(), bytes, "{name}");
    }
}

#[test]
fn several_layers_are_kept_apart() {
    let mut b = bench(HOME, 5.0, 0.0, false);
    let empty = b.engine.gpu_bytes();
    b.engine.set_hexes("a", Some(cells(HOME, 4, 2, 0.0)));
    let mut top = cells(HOME, 4, 1, 0.0);
    top.order = 1;
    top.colors.fill([0, 0, 255, 255]);
    b.engine.set_hexes("b", Some(top));
    settle(&mut b);
    let hits = |b: &Bench| -> Vec<String> {
        let all = b.engine.thematic_at([150.0; 2], 0.0).1;
        all.into_iter().map(|h| h.overlay).collect()
    };
    assert_eq!(hits(&b), ["b", "a"]);
    let i = (150 * SIZE + 150) * 4;
    assert!(b.picture()[i + 2] > 200);
    b.engine.set_thematic_opacity("b", 0.0);
    settle(&mut b);
    let p = b.picture();
    assert!(p[i] > 200 && p[i + 2] < 50);
    b.engine.set_hexes("b", None);
    assert_eq!(hits(&b), ["a"]);
    b.engine.set_hexes("a", None);
    b.engine.set_hexes("nobody", None);
    settle(&mut b);
    assert_eq!(b.engine.gpu_bytes(), empty);
}

#[test]
fn events_come_in_their_order_and_flare_up() {
    let east = [HOME[0] + 1.5, HOME[1]];
    for (zoom, globe) in [(6.0, false), (6.0, true)] {
        let mut b = bench(HOME, zoom, 0.0, globe);
        let empty = b.picture();
        b.engine
            .set_moments("a", Some(&events(vec![east, HOME], 30.0)));
        let moment = |at| Moment {
            at,
            flare: 4.0,
            rest: 0.5,
        };
        b.engine.show_moment("a", moment(-1.0));
        settle(&mut b);
        assert!(b.picture() == empty, "nothing has happened yet");
        assert!(!b.engine.needs_frame());
        // The flare of the first one, wider than what stays of it.
        b.engine.show_moment("a", moment(2.0));
        assert!(b.engine.needs_frame());
        settle(&mut b);
        let (wide, [x, y]) = changed(&empty, &b.picture());
        assert!(x > 170.0 && (y - 150.0).abs() < 6.0, "{x} {y}");
        b.engine.show_moment("a", moment(8.0));
        settle(&mut b);
        let (small, _) = changed(&empty, &b.picture());
        assert!(small > 80 && wide > small * 3, "{wide} {small}");
        // Both, and back again: the time may be turned.
        b.engine.show_moment("a", moment(60.0));
        settle(&mut b);
        let (two, [x, _]) = changed(&empty, &b.picture());
        assert!(two > small * 3 / 2 && x < 230.0, "{two} {x}");
        b.engine.show_moment("a", moment(-1.0));
        settle(&mut b);
        assert!(b.picture() == empty);
        // The same moment asks for no frame.
        b.engine.show_moment("a", moment(-1.0));
        assert!(!b.engine.needs_frame());
        // Asked by the user: no flare, the event is there at once.
        b.engine.set_reduced_motion(true);
        b.engine.show_moment("a", moment(0.5));
        settle(&mut b);
        assert!(changed(&empty, &b.picture()).0 <= small);
    }
}

#[test]
fn events_behind_the_globe_are_not_seen() {
    let mut b = bench(HOME, 2.0, 0.0, true);
    let empty = b.picture();
    let away = [HOME[0] - 180.0, -HOME[1]];
    b.engine
        .set_moments("a", Some(&events(vec![away; 50], 30.0)));
    settle(&mut b);
    assert!(b.picture() == empty);
}

#[test]
fn a_body_is_taller_from_the_side_and_lists_that_do_not_fit_are_cut() {
    let shown = |pitch, height| {
        let mut b = bench(HOME, 6.0, pitch, false);
        let empty = b.picture();
        b.engine.set_solids("a", Some(body(HOME, 0.3, height)));
        settle(&mut b);
        changed(&empty, &b.picture()).0
    };
    assert!(shown(60.0, 90_000.0) > shown(60.0, 1.0) * 3 / 2);
    let mut b = bench(HOME, 6.0, 0.0, false);
    let mut odd = body(HOME, 0.3, 10.0);
    odd.heights.truncate(4);
    b.engine.set_solids("a", Some(odd));
    b.engine.set_solids("b", Some(Body::default()));
    settle(&mut b);
}
