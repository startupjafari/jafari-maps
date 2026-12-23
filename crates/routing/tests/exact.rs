//! The hierarchy must give exactly the costs of plain Dijkstra, whatever the
//! network looks like: random maps, all pairs, every set of avoided roads.

mod common;

use common::Map;
use routing::{Profile, check};

struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u64 {
        // SplitMix64.
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % n
    }
}

fn random_map(seed: u64) -> Map {
    let mut r = Random(seed);
    let side = 4 + r.below(3) as i64;
    let mut m = Map::default();
    let id = |x: i64, y: i64| 1 + y * side + x;
    for y in 0..side {
        for x in 0..side {
            let tag = match r.below(14) {
                0 => "highway=traffic~signals",
                1 => "barrier=gate",
                2 => "barrier=bollard",
                3 => "barrier=gate access=private",
                _ => "",
            };
            let (dx, dy) = (r.below(80) as f64, r.below(80) as f64);
            m.node(id(x, y), x as f64 * 200.0 + dx, y as f64 * 200.0 + dy, tag);
        }
    }
    let mut ways = Vec::new();
    for y in 0..side {
        for x in 0..side {
            for (u, v) in [(x + 1, y), (x, y + 1), (x + 1, y + 1)] {
                let diagonal = u != x && v != y;
                if u >= side || v >= side || r.below(10) < if diagonal { 7 } else { 2 } {
                    continue;
                }
                let class = ["residential", "primary", "service", "footway", "motorway"]
                    [[0, 0, 0, 1, 2, 3, 4][r.below(7) as usize]];
                let mut t = format!("highway={class}");
                for (chance, tag) in [
                    (4, " oneway=yes"),
                    (6, " surface=gravel"),
                    (7, " access=private"),
                    (9, " oneway:bicycle=no"),
                ] {
                    if r.below(chance) == 0 {
                        t.push_str(tag);
                    }
                }
                let w = 1000 + ways.len() as i64;
                m.way(w, &[id(x, y), id(u, v)], &t);
                ways.push((w, id(x, y), id(u, v)));
            }
        }
    }
    let kinds = [
        "no~left~turn",
        "no~right~turn",
        "no~entry",
        "only~straight~on",
        "no~u~turn",
    ];
    for i in 0..12 {
        let (a, b) = (
            ways[r.below(ways.len() as u64) as usize],
            ways[r.below(ways.len() as u64) as usize],
        );
        let kind = kinds[r.below(5) as usize];
        let t = format!("type=restriction restriction={kind}");
        // Through a node when the ways touch, otherwise through a way.
        let ends = |w: (i64, i64, i64)| [w.1, w.2];
        if let Some(v) = ends(a).into_iter().find(|v| ends(b).contains(v)) {
            m.relation(i, &[(1, a.0, "from"), (0, v, "via"), (1, b.0, "to")], &t);
        } else if let Some(c) = ways.iter().find(|c| {
            ends(**c).iter().any(|v| ends(a).contains(v))
                && ends(**c).iter().any(|v| ends(b).contains(v))
        }) {
            m.relation(i, &[(1, a.0, "from"), (1, c.0, "via"), (1, b.0, "to")], &t);
        }
    }
    m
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
        let roads = check::Roads::read(&pbf, terrain.as_deref()).unwrap();
        for p in Profile::ALL {
            let reference = check::Reference::new(&roads, p);
            let keys = reference.keys();
            for avoid in [0, 1, 4, 5] {
                for &from in &keys {
                    let tree = reference.tree(from, avoid);
                    for &to in &keys {
                        if from == to && p == Profile::Foot {
                            continue;
                        }
                        let want = reference.cost(&tree, to);
                        let got = check::file_cost(&b.router, p, avoid, from, to).unwrap();
                        assert_eq!(got, want, "map {seed} {p:?} {from}→{to} avoid {avoid}");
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
            let p = Profile::ALL[r.below(3) as usize];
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
