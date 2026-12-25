//! Searches that go on from one graph into another must cost the same as one
//! search in one graph.

mod common;

use common::{Built, Random, random_map};
use geocore::BBox;
use routing::{Aim, Cancel, Door, Found, Profile, Reach, RouteRequest, Router, Vehicle, check};

/// Where all roads pass from west to east or back over a line.
fn doors(b: &Built, p: Profile, x: f64) -> [Vec<Door>; 2] {
    let mut out = [Vec::new(), Vec::new()];
    let line = geocore::Coord::from_degrees(b.position(x, 0.0)[0], 0.0).lon;
    let all = |_: &BBox| true;
    let show = |road: &routing::Road| {
        for w in road.line.windows(2) {
            let (from, to) = (w[0], w[1]);
            if (from.lon < line) == (to.lon < line) {
                continue;
            }
            let part = f64::from(line - from.lon) / f64::from(to.lon - from.lon);
            let lat = f64::from(from.lat) + part * f64::from(to.lat - from.lat);
            let spot = road.spot(geocore::Coord::new(line, lat as i32));
            for against in [false, true] {
                if road.passes(p, against) {
                    let east = (from.lon < line) != against;
                    out[usize::from(!east)].push((spot, against));
                }
            }
        }
    };
    b.router.roads_in(all, show).unwrap();
    out
}

/// Ends of all roads that anyone may pass, as places and directed segments.
fn ends(b: &Built, p: Profile) -> Vec<(Door, u32, f64)> {
    let mut out = Vec::new();
    let show = |road: &routing::Road| {
        for against in [false, true] {
            if road.passes(p, against) {
                let end = road.line[if against { 0 } else { road.line.len() - 1 }];
                let spot = road.spot(end);
                let key = spot.segment() * 2 + u32::from(against);
                out.push(((spot, against), key, end.lon_deg()));
            }
        }
    };
    b.router.roads_in(|_| true, show).unwrap();
    out
}

/// Searches together, as the map of the world does, from the first into the
/// second and back over `doors`.
fn together(parts: &mut [Reach; 2], doors: [&[Door]; 2], goal: usize) -> Option<u32> {
    let (mut keys, mut best) = (1, u32::MAX);
    loop {
        for i in [0, 1, 0, 1] {
            for (what, c) in parts[i].found() {
                match what {
                    Found::Door(n) if i == 1 && n == goal => best = best.min(c),
                    Found::Door(n) if n < doors[i].len() => {
                        parts[1 - i].enter(&doors[i][n], c, keys).unwrap();
                        keys += 1;
                    }
                    _ => {}
                }
            }
        }
        let fronts = parts.each_mut().map(|p| p.front().unwrap_or(u32::MAX));
        let i = usize::from(fronts[1] < fronts[0]);
        if fronts[i] >= best {
            return (best < u32::MAX).then_some(best);
        }
        parts[i].run(fronts[i], &Cancel::default()).unwrap();
    }
}

#[test]
fn costs_are_exact_in_one_graph_and_over_a_line() {
    let mut r = Random(11);
    let (mut same, mut all) = (0, 0);
    let (mut exact, mut tried) = (0, 0);
    for seed in 200..240 {
        // A turn that is forbidden after two roads is not known if the line is
        // on the second one, so every other map has no such turns.
        let rules = seed % 2 == 0;
        let map = random_map(seed);
        let map = if rules { map } else { map.without_rules() };
        let mut b = map.build();
        if seed % 3 != 0 {
            // Tiny cells on several levels.
            let pbf = b.dir.path().join("m.osm.pbf");
            let file = b.dir.path().join("small.jgf");
            check::build_small(&pbf, None, &file).unwrap();
            b.router = Router::open(&file).unwrap();
        }
        let line = b.position(555.0, 0.0)[0];
        for p in Profile::ALL {
            let [east, west] = doors(&b, p, 555.0);
            let places = ends(&b, p);
            if places.is_empty() {
                continue;
            }
            let mut q: RouteRequest = b.request(p, &[(0.0, 0.0), (0.0, 0.0)]);
            for _ in 0..40 {
                let mut any = || places[r.below(places.len() as u64) as usize];
                let (a, z) = (any(), any());
                if a.0.0.position() == z.0.0.position() {
                    continue;
                }
                let name = format!("map {seed} {p:?} {} to {}", a.1, z.1);
                let keys = if p == Profile::Foot {
                    [a.0, z.0].map(|d| b.router.junction(&d).unwrap())
                } else {
                    [a.1, z.1]
                };
                // On foot the cost of a junction is that of coming to it, so
                // the goal is the beginning of a road there.
                let goal = (z.0.0, z.0.1 != (p == Profile::Foot));
                let usual = (0, Vehicle::default());
                let want = check::file_cost(&b.router, p, usual, keys[0], keys[1]).unwrap();
                q.points[1] = z.0.0.position();
                let aim = Aim {
                    goal: q.points[1],
                    speed: 60.0,
                };
                let no = Cancel::default();
                let begin = |d: &[Door]| b.router.reach(&q, d, None, None, aim, &no).unwrap();

                let mut one = begin(&[goal]);
                one.enter(&a.0, 0, 0).unwrap();
                one.run(u32::MAX, &no).unwrap();
                let got = one.found().last().map(|f| f.1);
                // A way may end, but not pass on, behind a street for its
                // residents or where some trucks have only destinations.
                match (p, got) {
                    (Profile::Car | Profile::Bicycle, _) => assert_eq!(got, want, "{name}"),
                    (_, Some(got)) => assert!(want.is_some_and(|w| w <= got), "{name}"),
                    _ => {}
                }
                exact += usize::from(got == want);
                tried += 1;
                if got.is_some() {
                    let at = |_| a.0.0.position();
                    let (key, way) = one.way(Found::Door(0), &q, at, q.points[1], &no).unwrap();
                    assert_eq!(key, Some(0));
                    let line = &way.routes[0].geometry;
                    let near = |p: [f64; 2], q: [f64; 2]| {
                        (p[0] - q[0]).abs() < 1e-6 && (p[1] - q[1]).abs() < 1e-6
                    };
                    assert!(near(line[0], at(None)), "{name}");
                    assert!(near(line[line.len() - 1], q.points[1]), "{name}");
                }

                // Over the line, in two graphs that are the same.
                let Some(got) = got.filter(|_| a.2 < line && z.2 > line) else {
                    continue;
                };
                let last = west.len();
                let with: Vec<Door> = west.iter().copied().chain([goal]).collect();
                let mut parts = [begin(&east), begin(&with)];
                parts[0].enter(&a.0, 0, 0).unwrap();
                let over = together(&mut parts, [&east, &west], last);
                all += 1;
                // Every time over the line may round once.
                same += usize::from(over.is_some_and(|o| o.abs_diff(got) <= 6));
                assert!(
                    rules || over.is_some_and(|o| o + 6 >= got),
                    "{name}: {over:?} {got}"
                );
            }
        }
    }
    println!("{exact} of {tried}; {same} of {all} over the line");
    assert!(exact * 100 > tried * 85, "{exact} of {tried}");
    assert!(all > 300 && same * 100 >= all * 85, "{same} of {all}");
}

#[test]
fn a_search_can_be_stopped() {
    let b = random_map(3).build();
    let q = b.request(Profile::Car, &[(0.0, 0.0), (1000.0, 1000.0)]);
    let aim = Aim {
        goal: q.points[1],
        speed: 60.0,
    };
    let stop = Cancel::new();
    let mut r = b
        .router
        .reach(&q, &[], Some(q.points[0]), None, aim, &stop)
        .unwrap();
    stop.cancel();
    // It looks at the clock now and then, or is ready before.
    if let Err(e) = r.run(u32::MAX, &stop) {
        assert_eq!(e.code(), "timeout");
    }
}
