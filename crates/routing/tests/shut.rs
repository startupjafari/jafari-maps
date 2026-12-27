//! Ways that go round an area or a toll booth.

mod common;

use common::{Map, Random, random_map};
use routing::{Avoid, Profile, RouteError};

/// A straight road and a longer one beside it.
fn two_roads(on_the_way: &str) -> Map {
    let mut map = Map::default();
    map.node(1, 0.0, 0.0, "")
        .node(2, 1000.0, 0.0, on_the_way)
        .node(3, 2000.0, 0.0, "")
        .node(4, 0.0, 700.0, "")
        .node(5, 2000.0, 700.0, "")
        .way(1, &[1, 2, 3], "highway=primary")
        .way(2, &[1, 4, 5, 3], "highway=primary");
    map
}

#[test]
fn an_area_is_gone_round() {
    let b = two_roads("").build();
    let mut q = b.request(Profile::Car, &[(0.0, 0.0), (2000.0, 0.0)]);
    let whole = b.router.route(&q).unwrap();
    assert!((whole.routes[0].distance - 2000.0).abs() < 5.0);
    let square = |x: f64, y: f64, side: f64| {
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .map(|(dx, dy)| b.position(x + dx * side, y + dy * side))
            .to_vec()
    };
    q.avoid_areas = vec![square(800.0, 0.0, 100.0)];
    let round = b.router.route(&q).unwrap();
    assert!((round.routes[0].distance - 3400.0).abs() < 5.0);
    // Smaller than the space between two bends of the road.
    q.avoid_areas = vec![square(1500.0, 5.0, 10.0)];
    let round = b.router.route(&q).unwrap();
    assert!((round.routes[0].distance - 3400.0).abs() < 5.0);
    q.avoid_areas = vec![square(1000.0, 300.0, 100.0)];
    let free = b.router.route(&q).unwrap();
    assert_eq!(free.routes[0].distance, whole.routes[0].distance);
    q.avoid_areas = vec![square(800.0, 0.0, 100.0), square(800.0, 700.0, 100.0)];
    // Both roads are shut up to their next crossings, and there is no other.
    let none = b.router.route(&q);
    assert!(matches!(none, Err(RouteError::PointTooFar(0))), "{none:?}");
    for bad in [
        vec![vec![[76.9, 43.2]; 2]],
        vec![vec![[200.0, 0.0]; 3]],
        vec![square(0.0, 0.0, 9.0); 21],
    ] {
        q.avoid_areas = bad;
        let e = b.router.route(&q).unwrap_err();
        assert_eq!((e.code(), e.status()), ("bad_area", 400));
    }
}

#[test]
fn a_toll_booth_is_told_of_and_gone_round() {
    let b = two_roads("barrier=toll~booth").build();
    let mut q = b.request(Profile::Car, &[(0.0, 0.0), (2000.0, 0.0)]);
    let paid = b.router.route(&q).unwrap();
    let at = b.position(1000.0, 0.0);
    assert_eq!(paid.routes[0].tolls.len(), 1);
    assert!((paid.routes[0].tolls[0][0] - at[0]).abs() < 1e-6);
    q.avoid = vec![Avoid::Toll];
    let free = b.router.route(&q).unwrap();
    assert!(free.routes[0].tolls.is_empty());
    assert!((free.routes[0].distance - 3400.0).abs() < 5.0);
    // Nobody pays on foot.
    q.profile = Profile::Foot;
    let foot = b.router.route(&q).unwrap();
    assert!(foot.routes[0].tolls.is_empty() && foot.routes[0].distance < 2010.0);

    // The only way is paid for: it is given, and tells so.
    let mut map = Map::default();
    map.node(1, 0.0, 0.0, "")
        .node(2, 1000.0, 0.0, "barrier=toll~booth")
        .node(3, 2000.0, 0.0, "")
        .way(1, &[1, 2, 3], "highway=primary");
    let b = map.build();
    let mut q = b.request(Profile::Car, &[(0.0, 0.0), (2000.0, 0.0)]);
    q.avoid = vec![Avoid::Toll];
    let only = b.router.route(&q).unwrap();
    assert_eq!(only.routes[0].tolls.len(), 1);
}

#[test]
fn no_way_enters_a_shut_area() {
    let mut r = Random(11);
    let (mut round, mut same) = (0, 0);
    for seed in 500..560 {
        // Beyond private gates a longer way may last less.
        let mut map = random_map(seed);
        let b = map.open_gates().build();
        let corners: Vec<[f64; 2]> = map.corners().iter().map(|c| b.position(c.0, c.1)).collect();
        // At a junction several roads are equally near: another one of them
        // may begin without a turn.
        let junction = |p: [f64; 2]| {
            corners
                .iter()
                .any(|c| (c[0] - p[0]).hypot(c[1] - p[1]) < 1e-5)
        };
        for p in Profile::ALL {
            let mut place = || (r.below(1300) as f64, r.below(1300) as f64);
            let (from, to) = (place(), place());
            let mut q = b.request(p, &[from, to]);
            let Ok(open) = b.router.route(&q) else {
                continue;
            };
            // A crossing in the middle of the way, or a place it does not pass.
            let line = &open.routes[0].geometry;
            let [x, y] = if line.len() > 2 && seed % 2 == 0 {
                line[line.len() / 2]
            } else {
                let (x, y) = place();
                b.position(x, y)
            };
            let [west, south, east, north] = [x - 4e-4, y - 4e-4, x + 4e-4, y + 4e-4];
            q.avoid_areas = vec![vec![
                [west, south],
                [east, south],
                [east, north],
                [west, north],
            ]];
            let Ok(found) = b.router.route(&q) else {
                continue;
            };
            let (a, b) = (&open.routes[0], &found.routes[0]);
            let hair = 1e-6;
            let within = |g: &[f64; 2]| {
                g[0] > west + hair
                    && g[0] < east - hair
                    && g[1] > south + hair
                    && g[1] < north - hair
            };
            assert!(!b.geometry.iter().any(within), "{seed} {p:?}");
            if a.geometry.iter().any(within) {
                // From another road, when that of the start is shut, it may be nearer.
                let ends = |r: &routing::RouteResponse| {
                    r.waypoints.iter().map(|w| w.position).collect::<Vec<_>>()
                };
                if ends(&open) == ends(&found) && !ends(&open).into_iter().any(junction) {
                    // The others are not led by time alone.
                    if p == Profile::Car {
                        // Every road and turn is weighed to a tenth of a second.
                        let exact = 0.15 * a.geometry.len() as f64;
                        assert!(
                            b.duration > a.duration - exact,
                            "{seed} {} {} {exact} {:?} {:?} {:?}",
                            a.duration,
                            b.duration,
                            open.waypoints,
                            a.geometry,
                            b.geometry
                        );
                    }
                    round += 1;
                }
            } else if a.duration == b.duration {
                same += 1;
            }
        }
    }
    assert!(round > 5 && same > 20, "{round} {same}");
}
