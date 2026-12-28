//! Following a route by satellite.

mod common;

use common::{Built, Map};
use routing::{Fix, Profile, Progress, Route, Status, Tracker};

/// East, north, back west above and south across the first street:
/// the route crosses itself at (500, 0).
fn knot() -> (Built, Route) {
    let mut m = Map::default();
    m.node(1, 0.0, 0.0, "")
        .node(2, 500.0, 0.0, "")
        .node(3, 1000.0, 0.0, "")
        .node(4, 1000.0, 500.0, "")
        .node(5, 500.0, 500.0, "")
        .node(6, 500.0, -500.0, "");
    m.way(1, &[1, 2, 3, 4, 5, 2, 6], "highway=residential");
    let b = m.build();
    let points = [(0.0, 0.0), (1000.0, 250.0), (500.0, 250.0), (500.0, -500.0)];
    let r = b.route(Profile::Car, &points);
    assert!((r.distance - 3000.0).abs() < 5.0, "{}", r.distance);
    (b, r)
}

fn fix(b: &Built, x: f64, y: f64, bearing: f64) -> Fix {
    Fix {
        position: b.request(Profile::Car, &[(x, y)]).points[0],
        bearing: Some(bearing),
        speed: Some(10.0),
        accuracy: Some(5.0),
    }
}

#[test]
fn a_whole_trip() {
    let (b, r) = knot();
    let t = Tracker::new(&r).unwrap();
    let corners: [(f64, f64); 5] = [
        (0.0, 0.0),
        (1000.0, 0.0),
        (1000.0, 500.0),
        (500.0, 500.0),
        (500.0, -500.0),
    ];
    let mut last: Option<Progress> = None;
    let mut done = 0.0;
    for w in corners.windows(2) {
        let (dx, dy) = (w[1].0 - w[0].0, w[1].1 - w[0].1);
        let (len, bearing) = (dx.hypot(dy), dx.atan2(dy).to_degrees().rem_euclid(360.0));
        for i in 0..(len / 20.0) as usize {
            let s = i as f64 * 20.0;
            // Eight metres aside, as receivers do.
            let (x, y) = (w[0].0 + dx / len * s, w[0].1 + dy / len * s);
            let p = t.follow(&fix(&b, x + 6.0, y + 5.0, bearing), last.as_ref());
            assert!(
                matches!(p.status, Status::OnRoute | Status::Arrived),
                "{x} {y}: {p:?}"
            );
            let left = r.distance - done - s;
            assert!((p.distance_left - left).abs() < 12.0, "{x} {y}: {p:?}");
            if let Some(l) = last {
                assert!(p.duration_left <= l.duration_left + 1.0);
            }
            last = Some(p);
        }
        done += len;
    }
    let end = t.follow(&fix(&b, 500.0, -495.0, 180.0), last.as_ref());
    assert_eq!(end.status, Status::Arrived);
    assert!(end.duration_left < 2.0 && end.leg == r.legs.len() - 1);
}

#[test]
fn the_crossing_is_told_by_direction() {
    let (b, r) = knot();
    let t = Tracker::new(&r).unwrap();
    let east = t.follow(&fix(&b, 500.0, 0.0, 90.0), None);
    let south = t.follow(&fix(&b, 500.0, 0.0, 180.0), None);
    assert!((east.distance_left - 2500.0).abs() < 10.0, "{east:?}");
    assert!((south.distance_left - 500.0).abs() < 10.0, "{south:?}");
    // Without a direction the previous place decides.
    let mut q = fix(&b, 500.0, 0.0, 0.0);
    q.bearing = None;
    let p = t.follow(&fix(&b, 500.0, 100.0, 180.0), None);
    let p = t.follow(&q, Some(&p));
    assert!((p.distance_left - 500.0).abs() < 10.0, "{p:?}");
}

#[test]
fn leaving_the_route_is_noticed_and_noise_is_not() {
    let (b, r) = knot();
    let t = Tracker::new(&r).unwrap();
    let start = t.follow(&fix(&b, 200.0, 0.0, 90.0), None);
    assert_eq!((start.status, start.doubts), (Status::OnRoute, 0));
    // One stray reading.
    let stray = t.follow(&fix(&b, 220.0, 60.0, 90.0), Some(&start));
    assert_eq!(stray.status, Status::Doubtful);
    let back = t.follow(&fix(&b, 240.0, 3.0, 90.0), Some(&stray));
    assert_eq!((back.status, back.doubts), (Status::OnRoute, 0));
    // A turn into another street.
    let mut last = back;
    let mut seen = Vec::new();
    for y in [40.0, 55.0, 70.0] {
        last = t.follow(&fix(&b, 245.0, -y, 180.0), Some(&last));
        seen.push(last.status);
    }
    assert_eq!(seen, [Status::Doubtful, Status::Doubtful, Status::OffRoute]);
    // Far away there is nothing to wait for.
    let far = t.follow(&fix(&b, 200.0, -300.0, 180.0), Some(&back));
    assert_eq!(far.status, Status::OffRoute);
    // A poor receiver gets more room.
    let mut poor = fix(&b, 220.0, 60.0, 90.0);
    poor.accuracy = Some(80.0);
    assert_eq!(t.follow(&poor, Some(&start)).status, Status::OnRoute);
}

#[test]
fn driving_against_the_route_is_leaving_it() {
    let (b, r) = knot();
    let t = Tracker::new(&r).unwrap();
    let mut last = t.follow(&fix(&b, 300.0, 0.0, 90.0), None);
    for x in [290.0, 270.0, 250.0] {
        last = t.follow(&fix(&b, x, 0.0, 270.0), Some(&last));
    }
    assert_eq!(last.status, Status::OffRoute);
    // Standing still the bearing means nothing.
    let mut still = fix(&b, 300.0, 0.0, 270.0);
    still.speed = Some(0.3);
    assert_eq!(t.follow(&still, None).status, Status::OnRoute);
}

#[test]
fn a_new_route_continues_in_the_direction_of_movement() {
    let (b, r) = knot();
    let t = Tracker::new(&r).unwrap();
    let at = fix(&b, 300.0, 0.0, 270.0);
    let p = t.follow(&at, None);
    assert_ne!(p.status, Status::OnRoute);
    let mut q = b.request(Profile::Car, &[(300.0, 0.0), (500.0, -500.0)]);
    q.depart_bearing = at.bearing;
    let again = b.router.route(&q).unwrap().routes.remove(0);
    let p = Tracker::new(&again).unwrap().follow(&at, None);
    assert_eq!(p.status, Status::OnRoute);
}

#[test]
fn strange_input_is_survived() {
    let (b, mut r) = knot();
    let t = Tracker::new(&r).unwrap();
    for v in [f64::NAN, f64::INFINITY, 1e300, -500.0] {
        let f = Fix {
            position: [v, v],
            bearing: Some(v),
            speed: Some(v),
            accuracy: Some(v),
        };
        let p = t.follow(&f, None);
        // Not a reason to look for another route.
        assert_eq!(p.status, Status::Doubtful, "{v}");
        assert!(p.distance_left.is_finite() && p.duration_left.is_finite());
        let good = t.follow(&fix(&b, 200.0, 0.0, 90.0), None);
        assert_eq!(t.follow(&f, Some(&good)), good);
    }
    r.geometry.truncate(1);
    assert!(Tracker::new(&r).is_none());
}
