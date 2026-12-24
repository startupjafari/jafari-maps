//! The hierarchy must give exactly the costs of plain Dijkstra, whatever the
//! network looks like: random maps, all pairs, every set of avoided roads.

mod common;

use common::{Random, random_map};
use routing::{Cancel, Profile, RouteError, Router, Vehicle, check};

/// Trucks to try: each of the limits on the random maps stops some of them.
fn trucks() -> Vec<Vehicle> {
    let of = |height, length, weight, axle_load, hazmat| Vehicle {
        height: Some(height),
        length: Some(length),
        weight: Some(weight),
        axle_load: Some(axle_load),
        hazmat,
        width: None,
    };
    vec![
        Vehicle::default(),
        of(2.5, 6.0, 3.5, 2.0, false),
        of(3.7, 9.0, 7.9, 6.5, true),
        of(3.2, 14.0, 7.0, 5.0, false),
        of(4.0, 8.0, 5.0, 4.0, false),
    ]
}

#[test]
fn hierarchy_equals_dijkstra_on_random_maps() {
    let (mut compared, mut reachable) = (0, 0);
    for seed in 0..40 {
        // Every other map stands on hills: weights then depend on direction.
        let hills = |x: f64, y: f64| 900.0 + 60.0 * (x / 170.0).sin() * (y / 230.0).cos();
        let on: Option<&dyn Fn(f64, f64) -> f64> = if seed % 2 == 1 { Some(&hills) } else { None };
        let b = random_map(seed).build_on(on);
        let pbf = b.dir.path().join("m.osm.pbf");
        let terrain = on.map(|_| b.dir.path().join("terrain.jgf"));
        // Two of three have several levels of tiny cells.
        let small = seed % 3 != 0;
        let roads = check::Roads::read(&pbf, terrain.as_deref(), small).unwrap();
        let file = b.dir.path().join("small.jgf");
        let router = if small {
            check::build_small(&pbf, terrain.as_deref(), &file).unwrap();
            Router::open(&file).unwrap()
        } else {
            Router::open(&b.dir.path().join("graph.jgf")).unwrap()
        };
        for p in Profile::ALL {
            let reference = check::Reference::new(&roads, p);
            let keys = reference.keys();
            let cases: Vec<(u32, Vehicle)> = if p == Profile::Truck {
                let mut all: Vec<_> = trucks().into_iter().map(|v| (0, v)).collect();
                all.extend([(1, trucks()[2]), (5, trucks()[3])]);
                all
            } else {
                [0, 1, 4, 5].map(|a| (a, Vehicle::default())).to_vec()
            };
            for (avoid, vehicle) in cases {
                for &from in &keys {
                    let tree = reference.tree(from, avoid, vehicle);
                    for &to in &keys {
                        if from == to && p == Profile::Foot {
                            continue;
                        }
                        let want = reference.cost(&tree, to);
                        let got = check::file_cost(&router, p, (avoid, vehicle), from, to).unwrap();
                        assert_eq!(
                            got, want,
                            "map {seed} {p:?} {from}→{to} {avoid} {vehicle:?}"
                        );
                        compared += 1;
                        reachable += usize::from(want.is_some());
                    }
                }
            }
        }
    }
    assert!(compared > 100_000 && reachable * 4 > compared);
}

/// Whole requests on random maps: consistent and never worse than going
/// through an extra point.
#[test]
fn answers_are_consistent() {
    let mut r = Random(7);
    let mut found = 0;
    for seed in 100..120 {
        let b = random_map(seed).build();
        for _ in 0..60 {
            let p = Profile::ALL[r.below(4) as usize];
            let mut at = || (r.below(1100) as f64, r.below(1100) as f64);
            let (x, y) = (at(), at());
            let mut q = b.request(p, &[x, y]);
            q.alternatives = 3;
            let Ok(a) = b.router.route(&q) else { continue };
            found += 1;
            // Offered best first, by the time that people see.
            assert!(a.routes.windows(2).all(|w| w[0].duration <= w[1].duration));
            for route in &a.routes {
                assert_eq!(route.geometry[0], a.waypoints[0].position);
                assert_eq!(
                    route.geometry[route.geometry.len() - 1],
                    a.waypoints[1].position
                );
                let steps = &route.legs[0].steps;
                let sum: f64 = steps.iter().map(|s| s.distance).sum();
                assert!((sum - route.distance).abs() < 0.2);
                let line: Vec<_> = route
                    .geometry
                    .iter()
                    .map(|p| geocore::Coord::from_degrees(p[0], p[1]))
                    .collect();
                let real = geocore::geodesy::length(&line);
                assert!(
                    (real - route.distance).abs() < 0.5,
                    "{real} {}",
                    route.distance
                );
                assert!(
                    steps
                        .windows(2)
                        .all(|w| w[0].geometry_index <= w[1].geometry_index)
                );
                assert!(route.duration >= 0.0 && route.duration.is_finite());
            }
        }
    }
    assert!(found > 400, "{found}");
}

/// Files of the earlier layouts still open and answer the same. They are
/// `old_map(4)` and, on hills, `old_map(5)` and `random_map(5)`, written by
/// the old programs.
#[test]
fn old_files_are_read() {
    let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let hills = |x: f64, y: f64| 900.0 + 60.0 * (x / 170.0).sin() * (y / 230.0).cos();
    for (name, seed) in [("schema1.jgf", 4), ("schema2.jgf", 5), ("schema3.jgf", 5)] {
        let old = Router::open(&data.join(name)).unwrap();
        old.verify().unwrap();
        let trucks = name == "schema3.jgf";
        assert_eq!(old.profiles(), Profile::ALL[..if trucks { 4 } else { 3 }]);
        let on: Option<&dyn Fn(f64, f64) -> f64> = (seed == 5).then_some(&hills);
        let map = if trucks {
            random_map(seed)
        } else {
            common::old_map(seed)
        };
        let new = map.build_on(on);
        assert_eq!(new.router.profiles(), Profile::ALL);
        let mut same = 0;
        for p in old.profiles() {
            for i in 0..12 {
                for j in 0..12 {
                    let at = |k: i32| (f64::from(k % 4) * 260.0, f64::from(k / 4) * 330.0);
                    // Other ways may differ: they are only offers.
                    let q = new.request(p, &[at(i), at(j)]);
                    match (old.route(&q), new.router.route(&q)) {
                        (Ok(a), Ok(b)) => {
                            // Bearings in 1/256 of a turn change the time of
                            // a turn a little.
                            let (x, y) = (a.routes[0].duration, b.routes[0].duration);
                            assert!((x - y).abs() < 1.0, "{name} {p:?} {i}→{j}: {x} {y}");
                            for (a, b) in a.waypoints.iter().zip(&b.waypoints) {
                                assert!((a.distance - b.distance).abs() < 0.2);
                                assert_eq!(a.name, b.name);
                            }
                            same += 1;
                        }
                        (Err(a), Err(b)) => assert_eq!(a.code(), b.code()),
                        (a, b) => panic!("{p:?} {i}→{j}: {a:?}, {b:?}"),
                    }
                }
            }
        }
        assert!(same > 200, "{same}");
        if trucks {
            continue;
        }
        let q = new.request(Profile::Truck, &[(0.0, 0.0), (500.0, 500.0)]);
        assert!(matches!(
            old.route(&q),
            Err(RouteError::NoProfile(Profile::Truck))
        ));
    }
}

#[test]
fn stopped_searches_say_so() {
    let mut m = common::Map::default();
    m.node(1, 0.0, 0.0, "").node(2, 900.0, 0.0, "");
    m.way(10, &[1, 2], "highway=primary");
    let b = m.build();
    let q = b.request(Profile::Car, &[(100.0, 0.0), (800.0, 0.0)]);
    let stop = Cancel::new();
    assert!(b.router.route_with(&q, &stop).is_ok());
    stop.clone().cancel();
    let late = Cancel::after(std::time::Duration::ZERO);
    for c in [stop, late] {
        let e = b.router.route_with(&q, &c).unwrap_err();
        assert!(matches!(e, RouteError::Timeout));
        assert_eq!((e.code(), e.status()), ("timeout", 503));
    }
    // A stopped search leaves nothing behind for the next one.
    assert!(b.router.route(&q).is_ok());
}

/// Two long roads between the same places, the second a tenth longer, joined
/// only near the ends. On such trips alternatives are looked for over the top
/// of the hierarchy.
#[test]
fn the_second_corridor_is_offered() {
    const N: i64 = 700;
    let mut m = common::Map::default();
    let x = |i: i64| i as f64 * 60.0;
    for i in 0..=N {
        let bow = (i.min(N - i) as f64 * 60.0).min(5000.0);
        m.node(1 + i, x(i), 0.0, "");
        m.node(2001 + i, x(i), 300.0 + bow, "");
    }
    for i in 0..N {
        for (k, first) in [(0, 1), (1, 2001)] {
            let id = 5000 + i * 2 + k;
            m.way(id, &[first + i, first + i + 1], "highway=primary");
        }
        if i % 7 == 0 {
            // Yards make every place a real junction.
            for (k, first, up) in [(0, 1, -90.0), (1, 2001, 6000.0)] {
                let id = 9000 + i * 2 + k;
                m.node(id, x(i), up, "");
                m.way(id, &[first + i, id], "highway=service");
            }
        }
    }
    m.way(4001, &[1, 2001], "highway=primary");
    m.way(4002, &[N + 1, N + 2001], "highway=primary");
    let b = m.build();
    for p in Profile::ALL {
        let mut q = b.request(p, &[(100.0, 0.0), (x(N) - 100.0, 0.0)]);
        q.alternatives = 2;
        let a = b.router.route(&q).unwrap();
        assert_eq!(a.routes.len(), 2, "{p:?}");
        let (one, two) = (&a.routes[0], &a.routes[1]);
        assert!(b.passes(two, x(N / 2), 5300.0), "{p:?}");
        assert!(one.duration < two.duration && two.duration < 1.3 * one.duration);
        // Stopping works on long trips too.
        let late = Cancel::after(std::time::Duration::ZERO);
        assert!(b.router.route_with(&q, &late).is_err());
    }
}
