//! Behaviour on small hand-made maps.

mod common;

use common::{Built, Map};
use routing::{Avoid, Lang, Maneuver, Modifier, Profile, RouteError, Router};

const CAR: Profile = Profile::Car;
const FOOT: Profile = Profile::Foot;
const BIKE: Profile = Profile::Bicycle;

/// Two parallel east-west streets 200 m apart joined every 500 m:
///
/// ```text
/// 11 --- 12 --- 13 --- 14     y = 200
///  |      |      |      |
///  1 ---- 2 ---- 3 ---- 4     y = 0
/// ```
fn ladder(main: &str, cross: &str) -> Map {
    let mut m = Map::default();
    for i in 0..4 {
        m.node(1 + i, 500.0 * i as f64, 0.0, "");
        m.node(11 + i, 500.0 * i as f64, 200.0, "");
    }
    for i in 0..3 {
        m.way(100 + i, &[1 + i, 2 + i], main);
        m.way(110 + i, &[11 + i, 12 + i], "highway=residential name=North");
    }
    for i in 0..4 {
        m.way(120 + i, &[1 + i, 11 + i], cross);
    }
    m
}

fn near(a: f64, b: f64, tolerance: f64) -> bool {
    (a - b).abs() <= tolerance
}

#[test]
fn straight_way_and_exact_geometry() {
    let mut m = Map::default();
    m.node(1, 0.0, 0.0, "")
        .node(2, 300.0, 40.0, "")
        .node(3, 700.0, 0.0, "")
        .way(1, &[1, 2, 3], "highway=residential name=Main");
    let b = m.build();
    for p in Profile::ALL {
        let r = b.route(p, &[(0.0, 0.0), (700.0, 0.0)]);
        assert!(b.passes(&r, 300.0, 40.0));
        assert_eq!(r.geometry.len(), 3);
        assert!(near(r.distance, 302.7 + 402.0, 1.0), "{}", r.distance);
        // Inner vertices are kept to 1e-6 of a degree, 11 cm.
        let v = m.position(300.0, 40.0).map(|x| (x * 1e6).round() / 1e6);
        assert!((0..2).all(|k| near(r.geometry[1][k], v[k], 1e-9)));
        let sum: f64 = r.legs[0].steps.iter().map(|s| s.distance).sum();
        assert!(near(sum, r.distance, 0.05));
    }
}

#[test]
fn oneway_binds_cars_but_not_pedestrians() {
    for (tag, forward) in [("yes", true), ("-1", false)] {
        let b = ladder(
            &format!("highway=residential name=South oneway={tag}"),
            "highway=residential",
        )
        .build();
        let east = b.route(CAR, &[(100.0, 0.0), (1400.0, 0.0)]);
        let west = b.route(CAR, &[(1400.0, 0.0), (100.0, 0.0)]);
        let (easy, hard) = if forward { (east, west) } else { (west, east) };
        assert!(near(easy.distance, 1300.0, 2.0), "{}", easy.distance);
        assert!(hard.distance > 1500.0, "{}", hard.distance);
        let on_foot = b.route(FOOT, &[(1400.0, 0.0), (100.0, 0.0)]);
        assert!(near(on_foot.distance, 1300.0, 2.0));
    }
}

#[test]
fn bicycles_may_ride_against_when_signed() {
    let b = ladder(
        "highway=residential oneway=yes oneway:bicycle=no",
        "highway=residential",
    )
    .build();
    let bike = b.route(BIKE, &[(1400.0, 0.0), (100.0, 0.0)]);
    assert!(near(bike.distance, 1300.0, 2.0));
    let car = b.route(CAR, &[(1400.0, 0.0), (100.0, 0.0)]);
    assert!(car.distance > 1500.0);
}

/// Cars coming from the west want to turn left (north) at node 2.
fn restricted(value: &str, more: &str) -> Built {
    let mut m = ladder("highway=residential", "highway=residential");
    m.relation(
        1,
        &[(1, 100, "from"), (0, 2, "via"), (1, 121, "to")],
        &format!("type=restriction restriction={value} {more}"),
    );
    m.build()
}

#[test]
fn turn_restrictions() {
    let trip = [(100.0, 0.0), (500.0, 150.0)];
    let free = ladder("highway=residential", "highway=residential")
        .build()
        .route(CAR, &trip);
    assert!(near(free.distance, 550.0, 2.0));

    let b = restricted("no~left~turn", "");
    assert!(b.route(CAR, &trip).distance > 600.0);
    assert!(b.route(BIKE, &trip).distance > 600.0);
    assert!(near(b.route(FOOT, &trip).distance, 550.0, 2.0));
    // The opposite direction and other turns stay free.
    let back = [(500.0, 150.0), (100.0, 0.0)];
    assert!(near(b.route(CAR, &back).distance, 550.0, 2.0));

    let b = restricted("no~left~turn", "except=bicycle");
    assert!(b.route(CAR, &trip).distance > 600.0);
    assert!(near(b.route(BIKE, &trip).distance, 550.0, 2.0));
}

#[test]
fn only_restriction_closes_everything_else() {
    // From the west only the turn to the north is allowed.
    let b = restricted("only~left~turn", "");
    assert!(near(
        b.route(CAR, &[(100.0, 0.0), (500.0, 150.0)]).distance,
        550.0,
        2.0
    ));
    let on = b.route(CAR, &[(100.0, 0.0), (900.0, 0.0)]);
    assert!(on.distance > 1000.0, "{}", on.distance);
}

#[test]
fn restriction_through_a_way() {
    // 1→2, then 2→3, then north at 3 is forbidden; starting at 2 it is not.
    let mut m = ladder("highway=residential", "highway=residential");
    m.relation(
        1,
        &[(1, 100, "from"), (1, 101, "via"), (1, 122, "to")],
        "type=restriction restriction=no~left~turn",
    );
    let b = m.build();
    let whole = b.route(CAR, &[(400.0, 0.0), (1000.0, 60.0)]);
    assert!(whole.distance > 700.0, "{}", whole.distance);
    let part = b.route(CAR, &[(600.0, 0.0), (1000.0, 60.0)]);
    assert!(near(part.distance, 460.0, 2.0), "{}", part.distance);
    // Straight on along the same roads is fine.
    let on = b.route(CAR, &[(400.0, 0.0), (1200.0, 0.0)]);
    assert!(near(on.distance, 800.0, 2.0));
}

#[test]
fn private_streets_are_only_for_their_ends() {
    // The short cut in the middle is private.
    let mut m = Map::default();
    m.node(1, 0.0, 0.0, "")
        .node(2, 1000.0, 0.0, "")
        .node(3, 0.0, 800.0, "")
        .node(4, 1000.0, 800.0, "")
        .way(1, &[1, 2], "highway=residential access=private")
        .way(2, &[1, 3, 4, 2], "highway=residential")
        .node(5, -300.0, 0.0, "")
        .node(6, 1300.0, 0.0, "")
        .way(3, &[5, 1], "highway=residential")
        .way(4, &[2, 6], "highway=residential");
    let b = m.build();
    for p in Profile::ALL {
        let through = b.route(p, &[(-200.0, 0.0), (1200.0, 0.0)]);
        assert!(near(through.distance, 3000.0, 5.0), "{p:?}");
        let into = b.route(p, &[(-200.0, 0.0), (900.0, 0.0)]);
        assert!(near(into.distance, 1100.0, 2.0), "{p:?}");
        let out = b.route(p, &[(100.0, 0.0), (1200.0, 0.0)]);
        assert!(near(out.distance, 1100.0, 2.0), "{p:?}");
        let inside = b.route(p, &[(100.0, 0.0), (900.0, 0.0)]);
        assert!(near(inside.distance, 800.0, 2.0), "{p:?}");
    }
}

#[test]
fn streets_behind_private_ones_can_be_reached() {
    // 2 — private — 20 — untagged — 21, a yard in a closed compound.
    let mut m = ladder("highway=residential", "highway=residential");
    m.node(20, 500.0, -200.0, "")
        .node(21, 900.0, -200.0, "")
        .way(200, &[2, 20], "highway=service access=private")
        .way(201, &[20, 21], "highway=service");
    let b = m.build();
    for p in Profile::ALL {
        let r = b.route(p, &[(100.0, 0.0), (800.0, -200.0)]);
        assert!(near(r.distance, 900.0, 2.0), "{p:?}");
        let r = b.route(p, &[(800.0, -200.0), (100.0, 0.0)]);
        assert!(near(r.distance, 900.0, 2.0), "{p:?}");
    }
}

#[test]
fn barriers() {
    let mut m = Map::default();
    for i in 0..4 {
        m.node(1 + i, 500.0 * i as f64, 0.0, "");
        m.node(11 + i, 500.0 * i as f64, 200.0, "");
        m.way(120 + i, &[1 + i, 11 + i], "highway=residential");
    }
    m.node(50, 750.0, 0.0, "barrier=bollard")
        .way(100, &[1, 2, 50, 3, 4], "highway=residential")
        .way(110, &[11, 12, 13, 14], "highway=residential");
    let b = m.build();
    let trip = [(600.0, 0.0), (900.0, 0.0)];
    assert!(b.route(CAR, &trip).distance > 600.0);
    assert!(near(b.route(BIKE, &trip).distance, 300.0, 1.0));
    assert!(near(b.route(FOOT, &trip).distance, 300.0, 1.0));
}

#[test]
fn start_and_finish_on_one_segment() {
    let b = ladder("highway=residential", "highway=residential").build();
    for p in Profile::ALL {
        for trip in [[(600.0, 0.0), (900.0, 0.0)], [(900.0, 0.0), (600.0, 0.0)]] {
            let r = b.route(p, &trip);
            assert!(near(r.distance, 300.0, 1.0), "{p:?} {}", r.distance);
            assert_eq!(r.geometry.len(), 2);
            assert_eq!(r.legs[0].steps.len(), 2);
        }
        let r = b.route(p, &[(600.0, 0.0), (600.0, 0.0)]);
        assert!(r.distance < 0.1 && r.geometry.len() >= 2);
        let mut same = b.request(p, &[(600.0, 0.0), (600.0, 0.0)]);
        same.alternatives = 2;
        assert_eq!(b.router.route(&same).expect("route").routes.len(), 1);
    }
    // On a one-way street the finish behind needs a trip around the block.
    let b = ladder("highway=residential oneway=yes", "highway=residential").build();
    let r = b.route(CAR, &[(900.0, 0.0), (600.0, 0.0)]);
    assert!(near(r.distance, 1100.0, 2.0), "{}", r.distance);
    let r = b.route(CAR, &[(600.0, 0.0), (900.0, 0.0)]);
    assert!(near(r.distance, 300.0, 1.0));
}

#[test]
fn starting_direction() {
    let b = ladder("highway=residential", "highway=residential").build();
    let mut q = b.request(CAR, &[(700.0, 0.0), (520.0, 0.0)]);
    q.depart_bearing = Some(270.0);
    let straight = b.router.route(&q).unwrap().routes.remove(0);
    assert!(near(straight.distance, 180.0, 1.0));
    q.depart_bearing = Some(80.0);
    let away = b.router.route(&q).unwrap().routes.remove(0);
    assert!(away.distance > 700.0);
    assert_eq!(away.legs[0].steps[0].bearing_after, 90);
}

#[test]
fn avoiding() {
    let mut m = ladder("highway=residential surface=gravel", "highway=residential");
    m.node(20, 1500.0, 2000.0, "")
        .way(200, &[14, 20], "highway=unclassified surface=gravel");
    let b = m.build();
    let mut q = b.request(CAR, &[(0.0, 100.0), (1500.0, 100.0)]);
    let south = b.router.route(&q).unwrap().routes.remove(0);
    q.avoid = vec![Avoid::Unpaved];
    let north = b.router.route(&q).unwrap().routes.remove(0);
    assert!(b.passes(&north, 500.0, 200.0) && !b.passes(&north, 500.0, 0.0));
    assert!(near(south.distance, north.distance, 5.0));
    // Standing on an unpaved street, one still leaves it, but at once.
    let mut q = b.request(CAR, &[(700.0, 0.0), (1500.0, 1000.0)]);
    q.avoid = vec![Avoid::Unpaved];
    let r = b.router.route(&q).unwrap().routes.remove(0);
    assert!(b.passes(&r, 1000.0, 200.0) || b.passes(&r, 500.0, 200.0));
    let steps = &r.legs[0].steps;
    assert_eq!(
        steps
            .iter()
            .filter(|s| s.maneuver == Maneuver::Depart)
            .count(),
        1
    );
    assert_eq!(
        steps
            .iter()
            .filter(|s| s.maneuver == Maneuver::Arrive)
            .count(),
        1
    );
}

#[test]
fn ferries_and_their_duration() {
    let mut m = Map::default();
    m.node(1, 0.0, 0.0, "")
        .node(2, 500.0, 0.0, "")
        .node(3, 3500.0, 0.0, "")
        .node(4, 4000.0, 0.0, "")
        .way(1, &[1, 2], "highway=residential")
        .way(2, &[2, 3], "route=ferry motor_vehicle=yes duration=00:30")
        .way(3, &[3, 4], "highway=residential");
    let b = m.build();
    let r = b.route(CAR, &[(0.0, 0.0), (4000.0, 0.0)]);
    // Half an hour on the way, five minutes to board, the streets.
    assert!((2100.0..2400.0).contains(&r.duration), "{}", r.duration);
    let mut q = b.request(CAR, &[(0.0, 0.0), (4000.0, 0.0)]);
    q.avoid = vec![Avoid::Ferry];
    assert!(matches!(b.router.route(&q), Err(RouteError::NoRoute)));
}

fn roundabout() -> Built {
    // Four roads meet at a circle of radius 30 m, traffic anticlockwise.
    let mut m = Map::default();
    m.node(1, 30.0, 0.0, "")
        .node(2, 21.0, 21.0, "")
        .node(3, 0.0, 30.0, "")
        .node(4, -21.0, 21.0, "")
        .node(5, -30.0, 0.0, "")
        .node(6, -21.0, -21.0, "")
        .node(7, 0.0, -30.0, "")
        .node(8, 21.0, -21.0, "")
        .way(
            1,
            &[1, 2, 3, 4, 5, 6, 7, 8, 1],
            "highway=secondary junction=roundabout",
        );
    for (i, (x, y, at, name)) in [
        (500.0, 0.0, 1, "East"),
        (0.0, 500.0, 3, "North"),
        (-500.0, 0.0, 5, "West"),
        (0.0, -500.0, 7, "South"),
    ]
    .into_iter()
    .enumerate()
    {
        let id = 20 + i as i64;
        m.node(id, x, y, "")
            .way(id, &[at, id], &format!("highway=secondary name={name}"));
    }
    m.build()
}

#[test]
fn roundabout_exits_are_counted() {
    let b = roundabout();
    // From the south, anticlockwise: east, north, west, south again.
    for (to, exit, name, modifier) in [
        ((400.0, 0.0), 1, "East", Modifier::Right),
        ((0.0, 400.0), 2, "North", Modifier::Straight),
        ((-400.0, 0.0), 3, "West", Modifier::Left),
    ] {
        let r = b.route(CAR, &[(0.0, -400.0), to]);
        let s = &r.legs[0].steps;
        assert_eq!(s.len(), 3, "{s:#?}");
        assert_eq!(s[1].maneuver, Maneuver::Roundabout);
        assert_eq!(s[1].exit, Some(exit));
        assert_eq!(s[1].name, name);
        assert_eq!(s[1].modifier, Some(modifier));
    }
    let r = b.route(CAR, &[(0.0, -400.0), (0.0, 400.0)]);
    assert_eq!(
        r.legs[0].steps[1].instruction,
        "At the roundabout, take the 2nd exit onto North"
    );
}

#[test]
fn manoeuvres_only_at_forks() {
    let mut m = Map::default();
    // A street bends by 90 degrees (no choice), then a real junction.
    m.node(1, 0.0, 0.0, "")
        .node(2, 500.0, 0.0, "")
        .node(3, 500.0, 500.0, "")
        .node(4, 1000.0, 500.0, "")
        .node(5, 0.0, 500.0, "")
        .node(6, 500.0, 250.0, "")
        .node(7, 600.0, 250.0, "")
        .way(1, &[1, 2, 6, 3], "highway=residential name=Abay_Street")
        .way(
            2,
            &[5, 3, 4],
            "highway=residential name=улица_Сатпаева name:en=Satpayev_Street",
        )
        .way(3, &[6, 7], "highway=service");
    let b = m.build();
    let r = b.route(CAR, &[(0.0, 0.0), (900.0, 490.0)]);
    let s = &r.legs[0].steps;
    assert_eq!(
        s.iter().map(|s| s.maneuver).collect::<Vec<_>>(),
        [Maneuver::Depart, Maneuver::Turn, Maneuver::Arrive]
    );
    assert_eq!(s[1].modifier, Some(Modifier::Right));
    assert_eq!(s[1].instruction, "Turn right onto Satpayev Street");
    assert_eq!(s[1].bearing_after, 90);
    assert_eq!(s[2].modifier, Some(Modifier::Right));
    assert_eq!(r.geometry[s[1].geometry_index], s[1].position);
    let mut q = b.request(CAR, &[(0.0, 0.0), (100.0, 500.0)]);
    q.lang = Lang::Ru;
    let r = b.router.route(&q).unwrap().routes.remove(0);
    assert_eq!(
        r.legs[0].steps[1].instruction,
        "Поверните налево на улицу Сатпаева"
    );
}

#[test]
fn several_points_make_several_legs() {
    let b = ladder("highway=residential", "highway=residential").build();
    let r = b.route(CAR, &[(100.0, 0.0), (700.0, 0.0), (1400.0, 0.0)]);
    assert_eq!(r.legs.len(), 2);
    assert!(near(r.distance, 1300.0, 2.0));
    let first = &r.legs[0].steps;
    let second = &r.legs[1].steps;
    assert_eq!(
        first[first.len() - 1].geometry_index,
        second[0].geometry_index
    );
    assert_eq!(
        first[first.len() - 1].instruction,
        "You have arrived at your stop"
    );
    let many: Vec<_> = (0..25).map(|i| (60.0 * f64::from(i), 0.0)).collect();
    assert_eq!(b.route(CAR, &many).legs.len(), 24);
}

#[test]
fn wrong_requests() {
    let b = ladder("highway=residential", "highway=residential").build();
    let code = |p: &[(f64, f64)]| b.answer(CAR, p).unwrap_err().code();
    assert_eq!(code(&[]), "too_few_points");
    assert_eq!(code(&[(0.0, 0.0)]), "too_few_points");
    assert_eq!(code(&[(0.0, 0.0); 26]), "too_many_points");
    assert_eq!(code(&[(0.0, 0.0), (0.0, 20_000.0)]), "point_too_far");
    for bad in [[f64::NAN, 0.0], [0.0, f64::INFINITY], [181.0, 0.0]] {
        let mut q = b.request(CAR, &[(0.0, 0.0), (1.0, 1.0)]);
        q.points[1] = bad;
        assert_eq!(b.router.route(&q).unwrap_err().code(), "bad_point");
    }
    let mut q = b.request(CAR, &[(0.0, 0.0), (1.0, 1.0)]);
    q.depart_bearing = Some(f64::NAN);
    assert_eq!(b.router.route(&q).unwrap_err().code(), "bad_bearing");
}

#[test]
fn separate_networks_have_no_route() {
    let mut m = ladder("highway=residential", "highway=residential");
    m.node(30, 0.0, 3000.0, "").node(31, 500.0, 3000.0, "").way(
        300,
        &[30, 31],
        "highway=residential",
    );
    let b = m.build();
    // The lone street is not part of the network: a point next to it moves to
    // the network, but both ends on it are served by it.
    let r = b.route(CAR, &[(100.0, 3010.0), (400.0, 3010.0)]);
    assert!(near(r.distance, 300.0, 1.0));
    let a = b.answer(CAR, &[(100.0, 3010.0), (0.0, 0.0)]).unwrap();
    assert!(a.waypoints[0].distance > 2500.0);
}

#[test]
fn the_contract_in_json() {
    let q: routing::RouteRequest = serde_json::from_str(
        r#"{"profile":"car","points":[[76.9,43.25],[76.901,43.25]],"alternatives":2,"lang":"ru",
            "avoid":["motorway","unpaved","ferry"],"depart_bearing":null}"#,
    )
    .unwrap();
    assert_eq!(q.avoid.len(), 3);
    let b = ladder("highway=residential", "highway=residential").build();
    let v = serde_json::to_value(b.router.route(&q).unwrap()).unwrap();
    let step = &v["routes"][0]["legs"][0]["steps"][0];
    assert_eq!(step["maneuver"], "depart");
    for key in [
        "modifier",
        "exit",
        "name",
        "ref",
        "distance",
        "duration",
        "position",
        "geometry_index",
        "bearing_after",
        "instruction",
    ] {
        assert!(step.get(key).is_some(), "{key}");
    }
    assert!(v["waypoints"][0]["position"][0].is_f64());
    assert_eq!(v["routes"][0]["bbox"].as_array().map(Vec::len), Some(4));
}

#[test]
fn router_is_shared_between_threads() {
    fn shared<T: Send + Sync>(_: &T) {}
    let b = ladder("highway=residential", "highway=residential").build();
    shared(&b.router);
    let want = b.route(CAR, &[(100.0, 0.0), (1400.0, 200.0)]);
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                for _ in 0..50 {
                    assert_eq!(b.route(CAR, &[(100.0, 0.0), (1400.0, 200.0)]), want);
                }
            });
        }
    });
}

#[test]
fn damaged_files_never_panic() {
    let b = ladder("highway=residential", "highway=residential").build();
    let bytes = std::fs::read(b.dir.path().join("graph.jgf")).unwrap();
    for cut in [0, 63, 64, bytes.len() / 2, bytes.len() - 1] {
        assert!(Router::from_bytes(&bytes[..cut]).is_err());
    }
    let mut noticed = 0;
    for i in 64..bytes.len() {
        for mask in [0xff, 0x01, 0x80] {
            let mut bad = bytes.clone();
            bad[i] ^= mask;
            let Ok(r) = Router::from_bytes(&bad) else {
                continue;
            };
            noticed += usize::from(r.verify().is_err());
            for p in Profile::ALL {
                let mut q = b.request(p, &[(100.0, 0.0), (1400.0, 200.0), (700.0, 10.0)]);
                let _ = r.route(&q);
                q.points.pop();
                q.alternatives = 2;
                q.avoid = vec![Avoid::Unpaved];
                let _ = r.route(&q);
            }
        }
    }
    assert!(noticed > 1000);
}

#[test]
fn alternatives_are_different_and_reasonable() {
    // Three roads between two towns; the third is far too long.
    let mut m = Map::default();
    m.node(1, 0.0, 0.0, "").node(2, 10_000.0, 0.0, "");
    for (i, y) in [(0, 500.0), (1, -1500.0), (2, 9000.0)] {
        // Side streets cut the roads into many segments.
        let mut line = vec![1];
        for k in 0..13 {
            let (id, x) = (100 * (i + 1) + k, 2000.0 + 500.0 * k as f64);
            m.node(id, x, y, "").node(id + 50, x, y + 100.0, "").way(
                1000 + id,
                &[id, id + 50],
                "highway=residential",
            );
            line.push(id);
        }
        line.push(2);
        m.way(100 + i, &line, "highway=secondary");
    }
    m.node(3, -500.0, 0.0, "")
        .node(4, 10_500.0, 0.0, "")
        .way(200, &[3, 1], "highway=secondary")
        .way(201, &[2, 4], "highway=secondary");
    let b = m.build();
    for p in Profile::ALL {
        let mut q = b.request(p, &[(-400.0, 0.0), (10_400.0, 0.0)]);
        q.alternatives = 3;
        let r = b.router.route(&q).unwrap().routes;
        assert!(b.passes(&r[0], 2000.0, 500.0));
        // The hierarchy may have dropped every trace of a second road, which
        // happens here on foot; what it does offer must be sound.
        assert!(r.len() == 2 || p != CAR && r.len() == 1, "{p:?}");
        for other in &r[1..] {
            assert!(b.passes(other, 2000.0, -1500.0));
            assert!(r[0].duration <= other.duration);
            assert!(other.duration < r[0].duration * 1.35);
        }
        q.alternatives = 0;
        assert_eq!(b.router.route(&q).unwrap().routes.len(), 1);
    }
}

#[test]
fn the_fastest_route_comes_first() {
    // The search prefers a quiet street although the main road is faster.
    let mut m = Map::default();
    m.node(1, 0.0, 0.0, "")
        .node(2, 2000.0, 0.0, "")
        .node(3, 1000.0, 400.0, "")
        .node(4, -300.0, 0.0, "")
        .node(5, 2300.0, 0.0, "")
        // Side streets keep both roads in the index.
        .node(6, 1000.0, 0.0, "")
        .node(7, 1000.0, -200.0, "")
        .node(8, 1000.0, 600.0, "")
        .way(5, &[6, 7], "highway=residential")
        .way(6, &[3, 8], "highway=residential")
        .way(1, &[1, 6, 2], "highway=primary name=Main")
        .way(2, &[1, 3, 2], "highway=residential name=Quiet")
        .way(3, &[4, 1], "highway=residential")
        .way(4, &[2, 5], "highway=residential");
    let b = m.build();
    let mut q = b.request(BIKE, &[(-200.0, 0.0), (2200.0, 0.0)]);
    let alone = b.router.route(&q).unwrap().routes.remove(0);
    assert!(b.passes(&alone, 1000.0, 400.0));
    q.alternatives = 2;
    let both = b.router.route(&q).unwrap().routes;
    assert_eq!(both.len(), 2);
    assert!(!b.passes(&both[0], 1000.0, 400.0));
    assert!(both[0].duration < both[1].duration);
    assert_eq!(both[1], alone);
}

#[test]
fn a_private_gate_is_not_offered_as_faster() {
    let mut m = Map::default();
    m.node(1, 0.0, 0.0, "")
        .node(2, 2000.0, 0.0, "")
        .node(3, 1000.0, 400.0, "")
        .node(6, 1000.0, 0.0, "barrier=gate access=private")
        .node(4, -300.0, 0.0, "")
        .node(5, 2300.0, 0.0, "")
        .way(1, &[1, 6, 2], "highway=residential name=Main")
        .way(2, &[1, 3, 2], "highway=residential name=Quiet")
        .way(3, &[4, 1], "highway=residential")
        .way(4, &[2, 5], "highway=residential");
    let b = m.build();
    for p in Profile::ALL {
        let mut q = b.request(p, &[(-200.0, 0.0), (2200.0, 0.0)]);
        q.alternatives = 2;
        let routes = b.router.route(&q).unwrap().routes;
        assert!(routes.iter().all(|r| b.passes(r, 1000.0, 400.0)), "{p:?}");
    }
}

/// Two neighbours are cut out of one world; both find the same gate, though
/// the point before the border is no junction by itself.
#[test]
fn roads_over_a_border_are_found_in_both_countries() {
    let half = |west: bool| {
        let mut m = common::Map::default();
        for (id, x, y) in [
            (1, 0.0, 0.0),
            (2, 400.0, 0.0),
            (3, 600.0, 50.0),
            (4, 1000.0, 0.0),
            (11, 500.0, -500.0),
            (12, 500.0, 300.0),
            (13, 450.0, 900.0),
        ] {
            m.node(id, x, y, "");
        }
        m.way(100, &[1, 2, 3, 4], "highway=primary");
        // A path that meets the border in a point of it, and one along it.
        m.node(21, 300.0, 300.0, "").node(22, 700.0, 300.0, "");
        m.way(101, &[21, 12, 22], "highway=path");
        m.way(102, &[12, 13], "highway=path");
        m.way(200, &[11, 12, 13], "");
        m.relation(
            1,
            &[(1, 200, "outer")],
            "type=boundary boundary=administrative admin_level=2",
        );
        // What only one of them has.
        let x = if west { -300.0 } else { 1300.0 };
        m.node(31, x, 0.0, "");
        m.way(103, &[31, if west { 1 } else { 4 }], "highway=primary");
        m.build()
    };
    let (west, east) = (half(true), half(false));
    let gates = west.router.gates().unwrap();
    let nodes: Vec<_> = gates.iter().map(|g| g.nodes).collect();
    assert_eq!(nodes, [[2, 3], [12, 22], [21, 12]]);
    let other = east.router.gates().unwrap();
    for (a, b) in gates.iter().zip(&other) {
        assert_eq!((a.nodes, a.open, a.class), (b.nodes, b.open, b.class));
        assert_eq!(a.positions, b.positions);
    }
    assert!(gates[0].is_open(CAR, false) && gates[0].is_open(CAR, true));
    assert!(!gates[1].is_open(CAR, false) && gates[1].is_open(Profile::Foot, false));
    // The first half of the way in one graph, the second in the other.
    let p = gates[0].positions;
    let mid = [
        f64::midpoint(p[0][0], p[1][0]),
        f64::midpoint(p[0][1], p[1][1]),
    ];
    for (b, end) in [(&west, -300.0), (&east, 1300.0)] {
        let mut q = b.request(CAR, &[(end, 0.0), (0.0, 0.0)]);
        q.points[1] = mid;
        let r = b.router.route(&q).unwrap();
        assert!(r.waypoints[1].distance < 0.2);
    }
}

#[test]
fn a_ferry_is_announced() {
    let mut m = common::Map::default();
    for (id, x) in [(1, 0.0), (2, 500.0), (3, 2500.0), (4, 3000.0)] {
        m.node(id, x, 0.0, "");
    }
    m.way(1, &[1, 2], "highway=primary name=West");
    m.way(
        2,
        &[2, 3],
        "route=ferry motor_vehicle=yes foot=yes bicycle=yes",
    );
    m.way(3, &[3, 4], "highway=primary name=East");
    let b = m.build();
    for p in Profile::ALL {
        let r = b.route(p, &[(50.0, 0.0), (2950.0, 0.0)]);
        let steps = &r.legs[0].steps;
        let said: Vec<_> = steps.iter().map(|s| &s.instruction[..]).collect();
        assert_eq!(said[1], "Take the ferry", "{p:?}");
        assert!(
            p == Profile::Foot || said[2] == "Continue on East",
            "{said:?}"
        );
    }
}
