//! What is reached in time must agree with the routes there.

mod common;

use common::{Built, Map, Random, random_map};
use routing::{Cancel, Field, Profile, RouteError, Start, Zone, ZoneRequest};

fn ask(b: &Built, profile: Profile, at: (f64, f64), minutes: &[u32]) -> ZoneRequest {
    ZoneRequest {
        profile,
        point: b.position(at.0, at.1),
        minutes: minutes.to_vec(),
        lang: Default::default(),
        avoid: Vec::new(),
        vehicle: None,
        avoid_areas: Vec::new(),
    }
}

fn zones(b: &Built, r: &ZoneRequest) -> Result<Vec<Zone>, RouteError> {
    from(b, r).map(|z| z.0)
}

/// And the road it begins on.
fn from(b: &Built, r: &ZoneRequest) -> Result<(Vec<Zone>, [f64; 2]), RouteError> {
    let mut field = Field::new(r);
    let (doors, on) = b
        .router
        .flood(r, &Start::Point, &[], &mut field, &Cancel::default())?;
    assert!(doors.is_empty());
    Ok((field.zones(&r.minutes), on.unwrap().position))
}

fn holds(z: &Zone, p: [f64; 2]) -> bool {
    let mut odd = false;
    for w in z
        .geometry
        .coordinates
        .iter()
        .flatten()
        .flat_map(|r| r.windows(2))
    {
        let (a, b) = (w[0], w[1]);
        odd ^= (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0];
    }
    odd
}

#[test]
fn a_straight_road_is_reached_as_far_as_its_speed_allows() {
    let mut map = Map::default();
    map.node(1, -30_000.0, 0.0, "")
        .node(2, 30_000.0, 0.0, "")
        .way(1, &[1, 2], "highway=primary maxspeed=60");
    let b = map.build();
    let r = ask(&b, Profile::Car, (0.0, 0.0), &[5, 10]);
    let all = zones(&b, &r).unwrap();
    let hour = b.route(Profile::Car, &[(0.0, 0.0), (10_000.0, 0.0)]);
    let far = |minutes: f64| hour.distance / hour.duration * minutes * 60.0;
    for (z, m) in all.iter().zip([5.0, 10.0]) {
        for side in [-1.0, 1.0] {
            assert!(holds(z, b.position(side * (far(m) - 300.0), 0.0)), "{m}");
            assert!(!holds(z, b.position(side * (far(m) + 300.0), 0.0)), "{m}");
        }
        assert!(!holds(z, b.position(0.0, 600.0)));
    }
    assert!(all[1].area > all[0].area * 1.8);
}

#[test]
fn it_agrees_with_routes() {
    let mut r = Random(5);
    let (mut inside, mut outside, mut apart) = (0, 0, 0);
    for seed in 300..330 {
        // A zone goes through private gates later than a way that must.
        let b = random_map(seed).open_gates().build();
        for p in Profile::ALL {
            let mut place = || (r.below(1300) as f64, r.below(1300) as f64);
            let at = place();
            let request = ask(&b, p, at, &[1, 2, 4]);
            let Ok((all, start)) = from(&b, &request) else {
                continue;
            };
            for _ in 0..12 {
                let to = place();
                let Ok(found) = b.answer(p, &[at, to]) else {
                    continue;
                };
                let (route, end) = (&found.routes[0], &found.waypoints[1]);
                // Within a piece that is cut off a way begins on its own road.
                if found.waypoints[0].position != start {
                    apart += 1;
                    continue;
                }
                for z in &all {
                    let limit = f64::from(z.minutes) * 60.0;
                    if route.duration < limit * 0.93 - 2.0 {
                        assert!(
                            holds(z, end.position),
                            "{seed} {p:?} {} {} {:?} {:?} {:?}",
                            route.duration,
                            limit,
                            start,
                            end,
                            route.geometry
                        );
                        inside += 1;
                    } else if !holds(z, end.position) {
                        outside += 1;
                    }
                }
            }
        }
    }
    assert!(
        inside > 1000 && outside > 100 && apart * 20 < inside,
        "{inside} {outside} {apart}"
    );
}

#[test]
fn what_is_asked_is_checked() {
    let mut map = Map::default();
    map.node(1, 0.0, 0.0, "")
        .node(2, 500.0, 0.0, "")
        .way(1, &[1, 2], "highway=residential");
    let b = map.build();
    let code = |at, minutes: &[u32]| {
        zones(&b, &ask(&b, Profile::Car, at, minutes)).map_or_else(|e| e.code(), |_| "")
    };
    assert_eq!(code((0.0, 0.0), &[1, 120]), "");
    assert_eq!(code((0.0, 0.0), &[]), "bad_minutes");
    assert_eq!(code((0.0, 0.0), &[0]), "bad_minutes");
    assert_eq!(code((0.0, 0.0), &[121]), "bad_minutes");
    assert_eq!(code((0.0, 0.0), &[1; 7]), "bad_minutes");
    assert_eq!(code((0.0, 90_000.0), &[10]), "point_too_far");
    let r = ask(&b, Profile::Car, (0.0, 0.0), &[5]);
    let over = Cancel::default();
    over.cancel();
    let mut field = Field::new(&r);
    let e = b.router.flood(&r, &Start::Point, &[], &mut field, &over);
    assert!(matches!(e, Err(RouteError::Timeout)));
}
