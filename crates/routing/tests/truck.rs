//! Trucks: what the map says about them and what it does not say.

mod common;

use common::{Built, Map};
use routing::{Profile, RouteError, Vehicle};

const TRUCK: Profile = Profile::Truck;
const CAR: Profile = Profile::Car;
const FROM: (f64, f64) = (-900.0, 0.0);
const TO: (f64, f64) = (1900.0, 0.0);
/// Middle points of the short way and of the way around.
const SHORT: (f64, f64) = (500.0, 0.0);
const AROUND: (f64, f64) = (500.0, 900.0);

/// A road with tags in the middle of it and a detour without any.
fn fork(middle: &str, node: &str) -> Map {
    let mut m = Map::default();
    m.node(1, -1000.0, 0.0, "")
        .node(2, 0.0, 0.0, "")
        .node(3, 500.0, 0.0, node)
        .node(4, 1000.0, 0.0, "")
        .node(5, 2000.0, 0.0, "")
        .node(6, 500.0, 900.0, "");
    m.way(1, &[1, 2], "highway=primary")
        .way(2, &[2, 3, 4], &format!("highway=primary {middle}"))
        .way(3, &[4, 5], "highway=primary")
        .way(4, &[2, 6, 4], "highway=primary");
    m
}

fn ask(b: &Built, v: Vehicle, points: &[(f64, f64)]) -> Result<routing::Route, RouteError> {
    let mut q = b.request(TRUCK, points);
    q.vehicle = Some(v);
    b.router.route(&q).map(|mut a| a.routes.remove(0))
}

fn short(b: &Built, v: Vehicle, points: &[(f64, f64)]) -> bool {
    let r = ask(b, v, points).expect("route");
    let (s, a) = (
        b.passes(&r, SHORT.0, SHORT.1),
        b.passes(&r, AROUND.0, AROUND.1),
    );
    assert_ne!(s, a);
    s
}

fn high(m: f64) -> Vehicle {
    Vehicle {
        height: Some(m),
        ..Vehicle::default()
    }
}

fn heavy(t: f64) -> Vehicle {
    Vehicle {
        weight: Some(t),
        ..Vehicle::default()
    }
}

#[test]
fn every_limit_is_kept_to_the_centimetre() {
    let long = |m| Vehicle {
        length: Some(m),
        ..Vehicle::default()
    };
    let wide = |m| Vehicle {
        width: Some(m),
        ..Vehicle::default()
    };
    let axle = |t| Vehicle {
        axle_load: Some(t),
        ..Vehicle::default()
    };
    for (tag, fits, too_much) in [
        ("maxheight=3.5", high(3.5), high(3.51)),
        ("maxheight=11'6\"", high(3.5), high(3.51)),
        ("maxheight:physical=3.5 maxheight=4", high(3.5), high(3.51)),
        ("maxheight:hgv=3.5 maxheight=3", high(3.5), high(3.51)),
        ("maxwidth=2.5", wide(2.5), wide(2.51)),
        ("maxlength=12", long(12.0), long(12.01)),
        ("maxweight=20", heavy(20.0), heavy(20.01)),
        ("maxweight=20000_kg", heavy(20.0), heavy(20.01)),
        ("maxweightrating:hgv=20", heavy(20.0), heavy(20.01)),
        ("maxaxleload=8", axle(8.0), axle(8.01)),
        ("hgv:conditional=no_@_(weight>7.5)", heavy(7.5), heavy(7.51)),
        (
            "hgv=no hgv:conditional=yes_@_(weight<=7.5)",
            heavy(7.5),
            heavy(7.51),
        ),
    ] {
        let b = fork(tag, "").build();
        assert!(short(&b, fits, &[FROM, TO]), "{tag}");
        assert!(!short(&b, too_much, &[FROM, TO]), "{tag}");
        assert!(b.stats.limits > 0);
        // A car does not care.
        let r = b.route(CAR, &[FROM, TO]);
        assert!(b.passes(&r, SHORT.0, SHORT.1), "{tag}");
    }
}

#[test]
fn limits_of_one_direction() {
    let b = fork("maxheight:forward=3.5", "").build();
    assert!(!short(&b, high(4.0), &[FROM, TO]));
    assert!(short(&b, high(4.0), &[TO, FROM]));
    let b = fork("hgv:backward=no", "").build();
    assert!(short(&b, high(4.0), &[FROM, TO]));
    assert!(!short(&b, high(4.0), &[TO, FROM]));
    let b = fork("hgv:backward=destination", "").build();
    assert!(short(&b, high(4.0), &[FROM, TO]));
    assert!(!short(&b, high(4.0), &[TO, FROM]));
    assert!(ask(&b, high(4.0), &[TO, (510.0, 0.0)]).unwrap().distance < 1400.0);
}

#[test]
fn a_height_bar_stops_who_passes_it_and_not_who_turns_back() {
    let b = fork("", "barrier=height~restrictor maxheight=3").build();
    assert!(short(&b, high(3.0), &[FROM, TO]));
    assert!(!short(&b, high(3.2), &[FROM, TO]));
    // Up to the bar from either side.
    for (x, metres) in [(480.0, 1380.0), (520.0, 1420.0)] {
        let r = ask(&b, high(3.2), &[FROM, (x, 0.0)]).unwrap();
        assert!(!b.passes(&r, SHORT.0, SHORT.1));
        assert_eq!(r.distance < metres + 5.0, x < 500.0, "{}", r.distance);
    }
}

#[test]
fn dangerous_goods() {
    let v = Vehicle {
        hazmat: true,
        ..Vehicle::default()
    };
    for tag in ["hazmat=no", "hazmat:water=no", "hazmat:E=no"] {
        let b = fork(tag, "").build();
        assert!(!short(&b, v, &[FROM, TO]), "{tag}");
        assert!(short(&b, Vehicle::default(), &[FROM, TO]), "{tag}");
    }
    let b = fork("hazmat=designated", "").build();
    assert!(short(&b, v, &[FROM, TO]));
}

#[test]
fn access_by_name() {
    for (tag, passes) in [
        ("hgv=no", false),
        ("goods=no", false),
        ("motor~vehicle=no hgv=yes", true),
        ("motorcar=no", true),
        ("vehicle=no", false),
        ("hgv=no hgv:conditional=yes_@_(22:00-06:00)", false),
        // Hours are not known, and what is not forbidden is allowed.
        ("hgv:conditional=no_@_(Mo-Fr_07:00-20:00)", true),
        ("maxheight=default", true),
        ("maxheight=none", true),
        ("", true),
    ] {
        let b = fork(tag, "").build();
        assert_eq!(short(&b, Vehicle::default(), &[FROM, TO]), passes, "{tag}");
    }
    let b = fork("hgv:conditional=no_@_(Mo-Fr_07:00-20:00)", "").build();
    assert_eq!(b.stats.conditions_skipped, 1);
}

#[test]
fn only_to_an_address() {
    let inside = (400.0, 0.0);
    for tag in [
        "hgv=destination",
        "hgv=delivery",
        "hgv:conditional=destination_@_(weight>7.5)",
        "maxweight=7.5 maxweight:conditional=none_@_destination",
        "maxweightrating:hgv=7.5 maxweightrating:hgv:conditional=none_@_delivery",
    ] {
        let b = fork(tag, "").build();
        assert!(!short(&b, heavy(20.0), &[FROM, TO]), "{tag}");
        // To the address, from it and within the street.
        for trip in [[FROM, inside], [inside, FROM], [inside, (800.0, 0.0)]] {
            let direct = (trip[0].0 - trip[1].0).abs();
            let r = ask(&b, heavy(20.0), &trip).unwrap();
            assert!((r.distance - direct).abs() < 5.0, "{tag}: {}", r.distance);
        }
        let light = short(&b, heavy(7.5), &[FROM, TO]);
        assert_eq!(light, tag.contains("7.5"), "{tag}");
    }
    // A hard limit holds for addresses too.
    let b = fork("maxweight=7.5", "").build();
    let r = ask(&b, heavy(20.0), &[FROM, inside]);
    // The point moves to the nearest road the truck may use.
    assert!(r.unwrap().geometry.last().unwrap()[1] != b.request(TRUCK, &[inside]).points[0][1]);
}

#[test]
fn turns() {
    // Left at the middle of a cross; the way around is long.
    let cross = |tags: &str| {
        let mut m = Map::default();
        m.node(1, -500.0, 0.0, "")
            .node(2, 0.0, 0.0, "")
            .node(3, 500.0, 0.0, "")
            .node(4, 0.0, 500.0, "");
        m.way(1, &[1, 2], "highway=primary")
            .way(2, &[2, 3], "highway=primary")
            .way(3, &[2, 4], "highway=primary")
            .way(4, &[3, 4], "highway=primary");
        m.relation(
            1,
            &[(1, 1, "from"), (0, 2, "via"), (1, 3, "to")],
            &format!("type=restriction {tags}"),
        );
        m.build()
    };
    let trip = [(-400.0, 0.0), (0.0, 400.0)];
    for (tags, truck, car) in [
        ("restriction=no~left~turn", false, false),
        ("restriction=no~left~turn except=hgv", true, false),
        ("restriction:hgv=no~left~turn", false, true),
        (
            "restriction:conditional=no~left~turn_@_(weight>3.5)",
            false,
            true,
        ),
        ("restriction:conditional=no~left~turn_@_(Mo-Fr)", true, true),
        ("restriction:motorcar=no~left~turn", true, false),
    ] {
        let b = cross(tags);
        for (p, direct) in [(TRUCK, truck), (CAR, car)] {
            assert_eq!(b.route(p, &trip).distance < 805.0, direct, "{tags} {p:?}");
        }
    }
}

#[test]
fn slower_than_a_car() {
    let mut m = Map::default();
    m.node(1, 0.0, 0.0, "").node(2, 9000.0, 0.0, "");
    m.way(1, &[1, 2], "highway=primary maxspeed=90");
    let b = m.build();
    let time = |p| b.route(p, &[(0.0, 0.0), (9000.0, 0.0)]).duration;
    let kmh = 9.0 / time(TRUCK) * 3600.0;
    assert!((kmh - 66.0).abs() < 0.5, "{kmh}");
    assert!(time(CAR) < time(TRUCK));
}

#[test]
fn vehicles_are_only_for_trucks_and_must_be_possible() {
    let b = fork("", "").build();
    let mut q = b.request(CAR, &[FROM, TO]);
    q.vehicle = Some(Vehicle::default());
    let e = b.router.route(&q).unwrap_err();
    assert_eq!((e.code(), e.status()), ("bad_vehicle", 400));
    for v in [high(0.0), high(-1.0), high(f64::NAN), heavy(1e9)] {
        assert!(matches!(
            ask(&b, v, &[FROM, TO]),
            Err(RouteError::BadVehicle)
        ));
    }
    let json = |v: &str| {
        serde_json::from_str::<routing::RouteRequest>(&format!(
            r#"{{"profile":"truck","points":[[1,2],[3,4]],"vehicle":{v}}}"#
        ))
    };
    assert_eq!(json("{}").unwrap().vehicle, Some(Vehicle::default()));
    assert_eq!(json(r#"{"height":3.2}"#).unwrap().vehicle, Some(high(3.2)));
    assert!(json(r#"{"heigth":3.2}"#).is_err());
}

/// Two routes across the only bridge: with a limit there is no other way.
#[test]
fn no_way_for_this_size() {
    let mut m = Map::default();
    m.node(1, 0.0, 0.0, "")
        .node(2, 500.0, 0.0, "")
        .node(3, 600.0, 0.0, "")
        .node(4, 1000.0, 0.0, "");
    m.way(1, &[1, 2], "highway=primary")
        .way(2, &[2, 3], "highway=primary bridge=yes maxweight=10")
        .way(3, &[3, 4], "highway=primary");
    let b = m.build();
    let trip = [(0.0, 0.0), (1000.0, 0.0)];
    assert!(ask(&b, heavy(10.0), &trip).is_ok());
    let e = ask(&b, heavy(10.5), &trip).unwrap_err();
    assert_eq!(e.code(), "no_route");
}
