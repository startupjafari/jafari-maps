//! Slopes: times on foot and by bicycle, bridges, gaps in the data.

mod common;

use common::Map;
use routing::{Profile, Router};

const CAR: Profile = Profile::Car;
const FOOT: Profile = Profile::Foot;
const BIKE: Profile = Profile::Bicycle;

/// A road of 4 km to the east in pieces of 200 m with side streets.
fn road(tags: &str) -> Map {
    let mut m = Map::default();
    for i in 0..=20 {
        m.node(1 + i, 200.0 * i as f64, 0.0, "");
        m.node(101 + i, 200.0 * i as f64, 150.0, "");
        m.way(500 + i, &[1 + i, 101 + i], "highway=residential");
    }
    for i in 0..20 {
        m.way(200 + i, &[1 + i, 2 + i], tags);
    }
    m
}

const ROAD: &str = "highway=residential";
const EAST: [(f64, f64); 2] = [(600.0, 0.0), (3400.0, 0.0)];
const WEST: [(f64, f64); 2] = [(3400.0, 0.0), (600.0, 0.0)];

#[test]
fn level_ground_changes_nothing() {
    let plain = road(ROAD).build();
    let level = road(ROAD).build_on(Some(&|_, _| 812.37));
    for p in Profile::ALL {
        for trip in [EAST, WEST, [(350.0, 0.0), (2210.0, 140.0)]] {
            assert_eq!(plain.route(p, &trip), level.route(p, &trip));
        }
        assert!(!plain.router.uses_relief(p));
        assert_eq!(level.router.uses_relief(p), p != CAR);
    }
    assert_eq!(plain.router.meta()["schema"], 1);
    assert_eq!(level.router.meta()["schema"], 2);
    let has = |r: &Router| r.sections().iter().any(|s| s.0 == "GRAD");
    assert!(!has(&plain.router) && has(&level.router));
}

#[test]
fn climbing_takes_longer_than_descending() {
    let plain = road(ROAD).build();
    let hill = road(ROAD).build_on(Some(&|x, _| 800.0 + 0.10 * x));
    let time = |b: &common::Built, p, t: &[(f64, f64)]| b.route(p, t).duration;
    // Tobler at +10 % and -10 % relative to the level.
    let (up, down) = (time(&hill, FOOT, &EAST), time(&hill, FOOT, &WEST));
    let level = time(&plain, FOOT, &EAST);
    assert!((up / level - 0.35f64.exp()).abs() < 0.01, "{}", up / level);
    assert!((down / level - 1.0).abs() < 0.01, "{}", down / level);
    let (up, down) = (time(&hill, BIKE, &EAST), time(&hill, BIKE, &WEST));
    let level = time(&plain, BIKE, &EAST);
    assert!(up > 2.5 * level && down < level, "{up} {down} {level}");
    assert_eq!(time(&hill, CAR, &EAST), time(&plain, CAR, &EAST));
    assert_eq!(time(&hill, CAR, &WEST), time(&plain, CAR, &WEST));
}

#[test]
fn a_detour_around_a_hill_wins_only_with_heights() {
    // Straight over a hill of 200 m, or 1.3 times longer along its foot.
    let mut m = Map::default();
    for i in 0..=8 {
        m.node(1 + i, 250.0 * i as f64, 0.0, "");
    }
    m.way(1, &[1, 2, 3, 4, 5, 6, 7, 8, 9], ROAD);
    m.node(20, 1000.0, 850.0, "").way(2, &[1, 20, 9], ROAD);
    let hill = |x: f64, y: f64| {
        let r = (x - 1000.0).hypot(y);
        700.0 + 200.0 * (1.0 - r / 800.0).max(0.0)
    };
    let ends = [(0.0, 0.0), (2000.0, 0.0)];
    let (plain, real) = (m.build(), m.build_on(Some(&hill)));
    for p in [FOOT, BIKE] {
        assert!(!plain.passes(&plain.route(p, &ends), 1000.0, 850.0));
        assert!(real.passes(&real.route(p, &ends), 1000.0, 850.0), "{p:?}");
    }
    assert!(!real.passes(&real.route(CAR, &ends), 1000.0, 850.0));
}

/// A ravine 60 m deep between 1000 and 1800 m, crossed by several pieces.
fn ravine(x: f64, _: f64) -> f64 {
    let deep = ((x - 1000.0).min(1800.0 - x) / 100.0).clamp(0.0, 1.0);
    900.0 - 60.0 * deep
}

fn crossing(tags: &str) -> Map {
    let mut m = Map::default();
    for i in 0..=14 {
        m.node(1 + i, 200.0 * i as f64, 0.0, "");
    }
    for i in 0..14 {
        let over = (5..9).contains(&i);
        m.way(1 + i, &[1 + i, 2 + i], if over { tags } else { ROAD });
    }
    m
}

#[test]
fn bridges_and_tunnels_are_straight() {
    let ends = [(200.0, 0.0), (2600.0, 0.0)];
    let level = crossing(ROAD).build().route(FOOT, &ends).duration;
    let down = crossing(ROAD).build_on(Some(&ravine)).route(FOOT, &ends);
    assert!(down.duration > level * 1.1);
    assert!(down.structures.is_empty());
    for tag in ["bridge=yes", "tunnel=yes"] {
        let map = crossing(&format!("{ROAD} {tag}"));
        let b = map.build_on(Some(&ravine));
        for p in [FOOT, BIKE] {
            let r = b.route(p, &ends);
            let plain = map.build().route(p, &ends);
            assert!((r.duration / plain.duration - 1.0).abs() < 0.01);
            // Four pieces make one stretch, 1000 to 1800 m.
            let [(a, z)] = r.structures[..] else {
                panic!("{:?}", r.structures)
            };
            for (i, x) in [(a, 1000.0), (z, 1800.0)] {
                let at = map.position(x, 0.0);
                assert!((r.geometry[i as usize][0] - at[0]).abs() < 1e-6);
            }
            assert!(plain.structures.is_empty());
            assert!(!serde_json::to_string(&r).unwrap().contains("structures"));
        }
        // Beginning in the middle of the bridge.
        let r = b.route(FOOT, &[(1500.0, 0.0), (2600.0, 0.0)]);
        assert_eq!(r.structures[0].0, 0);
        // `no` is not a bridge.
        let no = crossing(&format!("{ROAD} bridge=no")).build_on(Some(&ravine));
        assert!(no.route(FOOT, &ends).structures.is_empty());
    }
}

#[test]
fn unknown_heights_mean_no_slope() {
    let plain = road(ROAD).build();
    // The data ends in the middle; the rest stands on a slope.
    let half = road(ROAD).build_on(Some(&|x, _| {
        if x > 2000.0 {
            f64::NAN
        } else {
            500.0 + 0.1 * x
        }
    }));
    let blind = [(2600.0, 0.0), (3400.0, 0.0)];
    let seen = [(200.0, 0.0), (1400.0, 0.0)];
    for p in [FOOT, BIKE] {
        assert_eq!(
            plain.route(p, &blind).duration,
            half.route(p, &blind).duration
        );
        assert!(half.route(p, &seen).duration > plain.route(p, &seen).duration * 1.2);
    }
}

#[test]
fn noise_of_the_surface_is_not_a_climb() {
    // Houses 8 m high in every other cell of 60 m.
    let town = |x: f64, y: f64| {
        let odd = (x / 60.0).floor() as i64 + (y / 60.0).floor() as i64;
        700.0 + 8.0 * odd.rem_euclid(2) as f64
    };
    let plain = road(ROAD).build();
    let noisy = road(ROAD).build_on(Some(&town));
    for p in [FOOT, BIKE] {
        let k = noisy.route(p, &EAST).duration / plain.route(p, &EAST).duration;
        assert!((1.0..1.1).contains(&k), "{p:?} {k}");
    }
}

#[test]
fn a_bad_terrain_file_is_an_error() {
    let b = road(ROAD).build_on(Some(&|x, _| 700.0 + 0.02 * x));
    let dir = b.dir.path();
    let (pbf, out) = (dir.join("m.osm.pbf"), dir.join("again.jgf"));
    let terrain = dir.join("terrain.jgf");
    let good = std::fs::read(&terrain).unwrap();
    let build = || routing::build(&pbf, Some(&terrain), &out, "{}", &|_, _| {});
    std::fs::write(&terrain, &good[..good.len() / 2]).unwrap();
    assert!(build().is_err());
    std::fs::remove_file(&terrain).unwrap();
    assert!(build().is_err());
    // A graph in place of the terrain.
    std::fs::copy(dir.join("graph.jgf"), &terrain).unwrap();
    assert!(build().is_err());
    assert!(!out.exists());
}

#[test]
#[ignore = "prints the table for docs/ROUTING.md"]
fn table() {
    for s in [-20, -10, -5, -3, 0, 3, 5, 8, 10, 15, 20] {
        let slope = f64::from(s) / 100.0;
        let b = road(ROAD).build_on(Some(&|x, _| {
            1000.0 + slope * (x.clamp(0.0, 4000.0) - 2000.0)
        }));
        let v = |p| {
            let r = b.route(p, &EAST);
            r.distance / r.duration * 3.6
        };
        println!("{s:4} % foot {:.1} bicycle {:.1}", v(FOOT), v(BIKE));
    }
}
