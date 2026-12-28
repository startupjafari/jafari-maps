//! Times between many places are those of the routes between them.

mod common;

use common::{Map, Random, random_map};
use routing::{Cancel, Lang, MatrixRequest, Profile, RouteError, Vehicle};

fn ask(profile: Profile, points: Vec<[f64; 2]>) -> MatrixRequest {
    MatrixRequest {
        profile,
        points,
        sources: None,
        lang: Lang::En,
        vehicle: None,
    }
}

#[test]
fn the_same_as_the_routes() {
    let (mut same, mut none, mut other) = (0, 0, 0);
    for seed in 0..12 {
        let b = random_map(seed).build();
        let mut random = Random(seed);
        let places: Vec<(f64, f64)> = (0..7)
            .map(|_| (random.below(900) as f64, random.below(900) as f64))
            .collect();
        for p in Profile::ALL {
            let points = places.iter().map(|(x, y)| b.position(*x, *y)).collect();
            let m = b
                .router
                .matrix(&ask(p, points), &Cancel::default())
                .unwrap();
            for (i, from) in places.iter().enumerate() {
                for (k, to) in places.iter().enumerate() {
                    let (metres, seconds) = (m.distances[i][k], m.durations[i][k]);
                    if i == k {
                        assert_eq!(seconds, m.waypoints[i].as_ref().map(|_| 0.0));
                        continue;
                    }
                    if m.waypoints[i].is_none() || m.waypoints[k].is_none() {
                        assert_eq!((metres, seconds), (None, None));
                        continue;
                    }
                    // In the middle of a longer way a point is one to come to
                    // and to go on from, as in the matrix.
                    let legs = b.answer(p, &[*from, *from, *to, *to]);
                    match legs {
                        // Roads that are cut off are chosen by all the points.
                        Ok(r)
                            if [(1, i), (2, k)].iter().any(|(w, n)| {
                                let there = m.waypoints[*n].as_ref().unwrap();
                                r.waypoints[*w].position != there.position
                            }) => {}
                        Ok(r) => {
                            let leg = &r.routes[0].legs[1];
                            let (d, t) = (metres.unwrap(), seconds.unwrap());
                            assert!((d - leg.distance).abs() < 0.2, "{seed} {p:?} {d} {leg:?}");
                            if (t - leg.duration).abs() < 0.2 {
                                same += 1;
                            } else {
                                // At the end of a road that is cut off a route
                                // may stop without turning round to go on.
                                assert!(t > leg.duration, "{seed} {p:?} {t} {leg:?}");
                                other += 1;
                            }
                        }
                        Err(_) => none += usize::from(seconds.is_none()),
                    }
                }
            }
        }
    }
    assert!(same > 500, "{same} compared, {none} without a way");
    assert!(other * 50 < same, "{other} of {same} are of cut off roads");
}

#[test]
fn what_cannot_be_reached_is_named() {
    let mut map = Map::default();
    map.node(1, 0.0, 0.0, "").node(2, 2000.0, 0.0, "").way(
        1,
        &[1, 2],
        "highway=residential name=Abay",
    );
    let b = map.build();
    let points = vec![
        b.position(100.0, 5.0),
        b.position(1900.0, 0.0),
        b.position(1000.0, 90_000.0),
    ];
    let mut r = ask(Profile::Car, points);
    let m = b.router.matrix(&r, &Cancel::default()).unwrap();
    let there = m.waypoints[0].as_ref().unwrap();
    assert_eq!(there.name, "Abay");
    assert!((there.distance - 5.0).abs() < 0.5);
    assert!((m.distances[0][1].unwrap() - 1800.0).abs() < 5.0);
    assert!(m.waypoints[2].is_none());
    assert_eq!((m.durations[0][2], m.durations[2][0]), (None, None));

    r.sources = Some(vec![1]);
    let one = b.router.matrix(&r, &Cancel::default()).unwrap();
    assert_eq!(one.durations, [m.durations[1].clone()]);

    let over = Cancel::default();
    over.cancel();
    let e = b.router.matrix(&r, &over).unwrap_err();
    assert!(matches!(e, RouteError::Timeout), "{e}");
}

#[test]
fn what_is_asked_is_checked() {
    let mut map = Map::default();
    map.node(1, 0.0, 0.0, "")
        .node(2, 500.0, 0.0, "")
        .way(1, &[1, 2], "highway=residential");
    let b = map.build();
    let at = b.position(10.0, 0.0);
    let code = |r: &MatrixRequest| match b.router.matrix(r, &Cancel::default()) {
        Ok(_) => "",
        Err(e) => e.code(),
    };
    let good = ask(Profile::Car, vec![at; 30]);
    assert_eq!(code(&good), "");
    assert_eq!(code(&ask(Profile::Car, vec![at])), "too_few_points");
    assert_eq!(code(&ask(Profile::Car, vec![at; 31])), "too_many_points");
    assert_eq!(
        code(&ask(Profile::Car, vec![at, [f64::NAN, 1.0]])),
        "bad_point"
    );
    let with = |f: fn(&mut MatrixRequest)| {
        let mut r = good.clone();
        f(&mut r);
        r
    };
    assert_eq!(code(&with(|r| r.sources = Some(vec![30]))), "bad_point");
    assert_eq!(
        code(&with(|r| r.sources = Some(vec![0; 31]))),
        "too_many_points"
    );
    let truck = with(|r| r.vehicle = Some(Vehicle::default()));
    assert_eq!(code(&truck), "bad_vehicle");
}
