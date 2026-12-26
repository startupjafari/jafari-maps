//! A camera led along a path by the host.

use mapengine::camera::{Camera, Projection, World};

mod common;
use common::Bench;

fn camera(lng: f64, lat: f64, zoom: f64, bearing: f64, pitch: f64) -> Camera {
    Camera {
        center: World::from_lnglat(lng, lat),
        zoom,
        bearing,
        pitch,
    }
}

fn settle(b: &mut Bench) {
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

#[test]
fn from_the_globe_to_a_city_and_back_without_a_jump() {
    let mut b = Bench::new([800, 600], 1.0);
    b.engine.set_projection(Projection::Globe);
    let (globe, city) = (
        camera(40.0, 30.0, 1.4, 0.0, 0.0),
        camera(76.945, 43.238, 14.0, 30.0, 60.0),
    );
    b.engine.jump(globe);
    settle(&mut b);
    for (from, to) in [(globe, city), (city, globe)] {
        let ms = b.engine.travel_time(from, to);
        assert!((5000.0..=9000.0).contains(&ms), "{ms}");
        let steps = (ms / 16.7) as usize;
        let mut last: Option<Camera> = None;
        for i in 0..=steps {
            b.engine.travel(from, to, i as f64 / steps as f64);
            assert!(b.engine.moving() && b.engine.guided() && !b.engine.idle());
            let c = b.engine.camera();
            if let Some(l) = last {
                let view = b.engine.view();
                let moved = view.project(l.center).expect("in sight");
                let far = (moved[0] - view.origin[0]).hypot(moved[1] - view.origin[1]);
                assert!(far < 60.0, "{far} pixels at {i} of {steps}");
                assert!((c.zoom - l.zoom).abs() < 0.12, "{i}");
                assert!((c.pitch - l.pitch).abs() < 1.5, "{i}");
            }
            last = Some(c);
        }
        assert_eq!(
            b.engine.camera(),
            to.sanitized(&b.engine.viewport(), Projection::Globe)
        );
        b.engine.rest();
        assert!(!b.engine.moving() && b.engine.guided());
        settle(&mut b);
        // At rest nothing asks for frames, the show goes on all the same.
        assert!(!b.engine.needs_frame() && b.engine.guided());
    }
}

#[test]
fn any_other_movement_ends_the_show() {
    let c = camera(76.9, 43.2, 12.0, 0.0, 0.0);
    let ends: [fn(&mut Bench, Camera); 7] = [
        |b, _| b.engine.stop(),
        |b, _| b.engine.drag([10.0, 10.0], [60.0, 10.0]),
        |b, _| b.engine.adjust([10.0, 10.0], 0.5, 0.0, 0.0),
        |b, c| b.engine.jump(c),
        |b, c| b.engine.ease(c, 0.0, 300.0),
        |b, c| b.engine.fly(c, 0.0),
        |b, _| b.engine.fling([1.0, 0.0], 0.0, 0.0, [0.0; 2], 0.0),
    ];
    for (i, end) in ends.iter().enumerate() {
        for resting in [false, true] {
            let mut b = Bench::new([300, 300], 1.0);
            b.engine.travel(c, camera(71.4, 51.1, 12.0, 0.0, 0.0), 0.4);
            if resting {
                b.engine.rest();
            }
            assert!(b.engine.guided());
            end(&mut b, c);
            assert!(!b.engine.guided(), "{i}");
        }
    }
    // What only changes the picture does not.
    let mut b = Bench::new([300, 300], 1.0);
    b.engine.travel(c, c, 1.0);
    b.engine.rest();
    b.engine.resize(400.0, 300.0, 1.0);
    b.engine.set_compare(Some(0.5));
    b.engine.set_language(mapengine::labels::Language::En);
    b.frame(16.0);
    assert!(b.engine.guided());
    // Nonsense is not a place to go to.
    b.engine
        .travel(c, camera(f64::NAN, 0.0, f64::INFINITY, 0.0, 0.0), f64::NAN);
    assert!(b.engine.camera().zoom.is_finite() && b.engine.camera().center.x.is_finite());
}

#[test]
fn tiles_of_the_next_place_are_there_before_the_camera() {
    let mut b = Bench::new([800, 600], 1.0);
    let (here, there) = (
        camera(71.4, 51.1, 9.0, 0.0, 0.0),
        camera(76.945, 43.238, 13.0, 30.0, 50.0),
    );
    b.engine.jump(here);
    settle(&mut b);
    b.engine.expect(&[there]);
    let soon: Vec<_> = b.engine.ahead().into_iter().filter(|t| t.z > 1).collect();
    assert!(soon.len() > 3, "{soon:?}");
    // The map is not busy with it, and what comes changes nothing on it.
    assert!(b.engine.idle() && !b.engine.needs_frame());
    for id in &soon {
        b.engine.tile_empty(*id);
    }
    assert!(!b.engine.needs_frame());
    assert!(b.engine.ahead().iter().all(|t| t.z <= 1));
    b.engine.jump(there);
    b.frame(16.0);
    assert!(b.engine.wanted().is_empty(), "{:?}", b.engine.wanted());
    // Plans change.
    b.engine.expect(&[here]);
    b.engine.expect(&[]);
    assert!(b.engine.ahead().iter().all(|t| t.z <= 1));
}
