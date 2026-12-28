//! The Earth and the Moon beside each other, and the way between them.

use mapengine::camera::{Camera, Padding, Place, Projection, World};
use mapengine::effects::orb::Distant;
use mapengine::engine::Globe;
use mapengine::worlds;

mod common;
use common::Bench;

const SIZE: [u32; 2] = [480, 300];
const TIME: f64 = 1_798_416_000.0;

/// Red all around: nothing else on the map is.
fn red() -> Vec<u8> {
    [255, 0, 0, 255].repeat(64 * 32)
}

fn rest(b: &mut Bench) {
    for _ in 0..100 {
        b.frame(30.0);
        for id in b.engine.wanted().to_vec() {
            b.engine.tile_empty(id);
        }
        if b.engine.idle() {
            return;
        }
    }
    panic!("the map never rests");
}

fn earth(zoom: f64) -> Bench {
    let mut b = Bench::new(SIZE, 1.0);
    b.engine.set_projection(Projection::Globe);
    b.engine.jump(Camera {
        center: World::from_lnglat(67.0, 30.0),
        zoom,
        ..Camera::default()
    });
    rest(&mut b);
    b
}

fn with_moon(b: &mut Bench) {
    b.engine
        .set_neighbour(Some((worlds::World::Moon, TIME, Padding::default())));
    assert!(b.engine.set_neighbour_picture(64, &red()));
    rest(b);
}

/// Middle and number of the red pixels.
fn found(b: &Bench) -> ([f64; 2], usize) {
    let px = b.picture();
    let (mut n, mut at) = (0, [0.0; 2]);
    for (i, p) in px.as_chunks::<4>().0.iter().enumerate() {
        if p[0] > 24 && p[0] / 3 > p[1].max(p[2]) {
            n += 1;
            at[0] += (i % SIZE[0] as usize) as f64;
            at[1] += (i / SIZE[0] as usize) as f64;
        }
    }
    (at.map(|v| v / n.max(1) as f64), n)
}

#[test]
fn the_other_world_leaves_no_trace_and_costs_nothing_at_rest() {
    let mut b = earth(0.6);
    let (before, bytes) = (b.picture(), b.engine.gpu_bytes());
    assert_eq!(found(&b).1, 0);
    with_moon(&mut b);
    assert!(!b.engine.needs_frame());
    let spot = b.engine.neighbour().expect("the Moon");
    assert!(!spot.to_scale);
    let (at, n) = found(&b);
    assert!(
        (at[0] - spot.at[0]).hypot(at[1] - spot.at[1]) < 2.0,
        "{at:?}"
    );
    let whole = std::f64::consts::PI * spot.radius.powi(2);
    assert!((n as f64 / whole - 1.0).abs() < 0.1, "{n} of {whole}");
    // A broken picture changes nothing.
    assert!(!b.engine.set_neighbour_picture(64, &[0; 12]));
    b.engine.set_neighbour(None);
    rest(&mut b);
    assert!(b.picture() == before && b.engine.gpu_bytes() == bytes);
}

#[test]
fn near_the_ground_it_is_gone_and_comes_back() {
    let mut b = earth(0.6);
    with_moon(&mut b);
    for (zoom, seen) in [(5.0, false), (9.0, false), (0.6, true)] {
        let c = b.engine.camera();
        b.engine.jump(Camera { zoom, ..c });
        rest(&mut b);
        assert_eq!(b.engine.neighbour().is_some(), seen, "{zoom}");
        assert_eq!(found(&b).1 > 0, seen, "{zoom}");
    }
}

#[test]
fn the_way_there_begins_and_ends_where_it_should() {
    let mut b = earth(0.6);
    with_moon(&mut b);
    let still = b.picture();
    let (from, camera) = (b.engine.place(), b.engine.camera());
    let to = Globe {
        at: [240.0, 150.0],
        radius: 110.0,
        near: 0.2,
        lng: 10.0,
        lat: 5.0,
        bearing: 0.0,
        even: 1.0,
    };
    let spot = b.engine.neighbour().unwrap();
    b.engine.passage(from, &to, 0.0);
    b.frame(16.0);
    let (at, _) = found(&b);
    assert!((at[0] - spot.at[0]).hypot(at[1] - spot.at[1]) < 2.0);
    assert!(b.engine.neighbour().is_none());
    let mut last = at;
    for i in 1..=40 {
        b.engine.passage(from, &to, f64::from(i) / 40.0);
        b.frame(16.0);
        let (at, n) = found(&b);
        assert!(n > 0, "{i}");
        // One movement, without a jump.
        assert!(
            (at[0] - last[0]).hypot(at[1] - last[1]) < 30.0,
            "{i} {at:?}"
        );
        last = at;
    }
    let (at, n) = found(&b);
    assert!((at[0] - 240.0).hypot(at[1] - 150.0) < 2.0, "{at:?}");
    let whole = std::f64::consts::PI * to.radius.powi(2);
    assert!((n as f64 / whole - 1.0).abs() < 0.03, "{n} of {whole}");
    // The camera that waits there asks for no frames.
    b.engine.rest();
    rest(&mut b);
    assert!(!b.engine.needs_frame());
    // And nothing of it is left after the way back.
    b.engine.leave_passage(from);
    assert_eq!(b.engine.camera(), camera);
    rest(&mut b);
    assert!(b.picture() == still);
}

#[test]
fn the_way_from_the_ground_begins_there() {
    let mut b = earth(9.0);
    with_moon(&mut b);
    let from = b.engine.place();
    let to = Globe {
        at: [240.0, 150.0],
        radius: 110.0,
        near: 0.2,
        lng: 0.0,
        lat: 0.0,
        bearing: 0.0,
        even: 0.0,
    };
    assert!(b.engine.passage_depth(from) > 6.0);
    let mut last = f64::MAX;
    for i in 0..=30 {
        b.engine.passage(from, &to, f64::from(i) / 30.0);
        let v = b.engine.view();
        assert!(v.radius < last);
        last = v.radius;
        if i == 0 {
            let now = b.engine.place();
            assert!((now.zoom - from.zoom).abs() < 1e-6 && (now.lng - from.lng).abs() < 1e-6);
        }
    }
    assert!(last < 45.0, "{last}");
}

#[test]
fn the_earth_at_its_true_place_can_be_pressed() {
    let mut b = Bench::new(SIZE, 1.0);
    b.engine.set_body(1_737_400.0);
    b.engine.set_projection(Projection::Globe);
    b.engine
        .set_neighbour(Some((worlds::World::Earth, TIME, Padding::default())));
    assert!(b.engine.set_neighbour_picture(64, &red()));
    b.engine.set_body_in_sky(
        "earth",
        Some(Distant {
            lng: 0.0,
            lat: 0.0,
            size: 2.0,
            phase: 0.5,
            distance: Some(384_400_000.0),
        }),
    );
    // On the ground, the Earth low over the southern horizon.
    let there = |b: &mut Bench, bearing| {
        b.engine.jump(Camera::default());
        let p = Place {
            lng: 0.0,
            lat: 80.0,
            zoom: 14.0,
            bearing,
            pitch: 85.0,
        };
        let c = b.engine.camera_at(p);
        b.engine.jump(c);
        rest(b);
    };
    there(&mut b, 180.0);
    let spot = b.engine.neighbour().expect("the Earth");
    assert!(spot.to_scale && spot.world == worlds::World::Earth);
    assert!((spot.at[0] - 240.0).abs() < 2.0 && spot.at[1] < 150.0);
    // The ball stays away.
    assert_eq!(found(&b).1, 0);
    // A look to the other side.
    there(&mut b, 0.0);
    assert!(b.engine.neighbour().is_none());
}
