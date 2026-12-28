use super::*;

/// 2026-12-26T02:00Z.
const FROM: f64 = 1_798_250_400.0;

/// Orbits made up for the tests: like that of a station, and over the poles.
fn satellite(name: &str) -> Satellite {
    let station = name == "station";
    let of = |a, b| if station { a } else { b };
    Satellite {
        id: 1,
        name: name.into(),
        kind: Kind::Station,
        epoch: FROM - 80_000.0,
        motion: of(15.5, 14.42),
        eccentricity: of(0.0006, 0.0002),
        inclination: of(51.64, 98.3),
        node: of(75.0, 60.0),
        perigee: of(165.0, 90.0),
        anomaly: of(195.0, 270.0),
        drag: of(0.00012, 0.00001),
        designator: String::new(),
        owner: String::new(),
    }
}

/// From `FROM`: when it rises over 10 degrees and where, when and where it is highest and how high, when and where it sets, and between
/// what times it is lit in the dark.
type Known = ((f64, f64), (f64, f64, f64), (f64, f64), Option<(f64, f64)>);
/// Found every half a second by other programs: SGP4 of D. Vallado (sgp4 2.27 for Python), the turn of the Earth, its shape and the
/// Sun by ERFA 2.0.1. PyEphem 4.2 has the same heights to 0.01 degrees.
#[rustfmt::skip]
const KNOWN: &[(&str, [f64; 2], &[Known])] = &[
    ("station", [71.43, 51.13], &[
        ((65654.5, 195.2), (65811.0, 144.1, 21.1), (65968.0, 93.0), None),
        ((71392.5, 246.6), (71593.5, 162.7, 70.7), (71794.0, 79.1), None),
        ((77198.0, 274.9), (77400.0, 1.9, 80.2), (77601.5, 90.7), None),
        ((83005.5, 279.9), (83202.5, 202.6, 52.8), (83398.0, 125.2), Some((83193.0, 83398.0))),
        ((88864.5, 254.2), (88974.0, 221.0, 14.0), (89082.5, 187.9), None),
        ((149202.5, 174.8), (149318.5, 139.5, 14.6), (149435.0, 104.2), None),
        ((154894.0, 235.8), (155091.5, 157.6, 54.2), (155289.0, 80.0), None),
        ((160692.0, 269.8), (160894.0, 356.7, 80.0), (161095.5, 85.4), None),
        ((166500.0, 280.9), (166700.5, 197.7, 69.4), (166900.0, 114.2), Some((166808.5, 166900.0))),
        ((172328.5, 266.2), (172481.5, 216.5, 20.3), (172634.0, 166.6), Some((172383.0, 172634.0))),
    ]),
    ("station", [-70.65, -33.45], &[
        ((51328.0, 346.5), (51506.5, 49.6, 30.1), (51688.0, 112.8), None),
        ((57149.0, 268.4), (57312.5, 214.6, 22.1), (57477.0, 161.0), None),
        ((74971.5, 159.9), (74992.0, 154.1, 10.1), (75012.0, 148.5), None),
        ((80625.5, 221.1), (80830.0, 137.8, 66.9), (81033.0, 53.8), Some((80625.5, 81033.0))),
        ((134883.5, 13.0), (135012.0, 53.0, 16.0), (135141.0, 92.8), None),
        ((140612.5, 288.5), (140801.5, 218.9, 36.8), (140993.0, 149.4), None),
        ((164131.5, 209.7), (164323.0, 141.4, 35.2), (164513.0, 73.1), None),
        ((169975.0, 264.3), (170114.5, 307.4, 17.3), (170253.0, 350.6), Some((169975.0, 170236.5))),
    ]),
    ("station", [18.95, 69.65], &[
    ]),
    ("polar", [71.43, 51.13], &[
        ((11775.0, 20.1), (12074.5, 101.6, 63.1), (12372.5, 183.5), None),
        ((17740.5, 352.7), (17975.5, 301.4, 23.4), (18210.0, 249.9), None),
        ((46605.0, 111.0), (46841.5, 58.8, 23.9), (47078.5, 6.9), None),
        ((52446.5, 177.4), (52743.5, 258.7, 61.6), (53042.5, 339.6), None),
        ((95758.5, 33.2), (96022.0, 94.0, 29.5), (96283.0, 154.6), None),
        ((101670.0, 4.4), (101956.5, 293.2, 45.3), (102241.5, 221.8), None),
        ((130706.0, 76.1), (130835.0, 50.5, 12.8), (130964.5, 24.8), None),
        ((136407.5, 150.6), (136704.0, 70.5, 63.8), (137002.5, 350.6), None),
        ((142429.5, 220.8), (142655.0, 269.8, 21.1), (142882.0, 318.8), None),
    ]),
    ("polar", [-70.65, -33.45], &[
        ((3063.0, 170.6), (3368.0, 255.5, 78.1), (3669.0, 341.4), Some((3063.0, 3366.0))),
        ((43159.5, 14.9), (43461.0, 102.0, 87.2), (43767.0, 191.7), None),
        ((87044.0, 150.3), (87328.0, 81.6, 38.8), (87608.0, 13.0), Some((87044.0, 87298.5))),
        ((93014.5, 201.7), (93231.5, 247.3, 20.1), (93447.5, 293.3), Some((93014.5, 93293.5))),
        ((127165.5, 46.5), (127433.5, 109.3, 33.0), (127704.0, 171.7), None),
        ((133120.5, 326.9), (133356.0, 275.3, 22.8), (133594.0, 223.6), None),
        ((171109.5, 120.3), (171274.0, 87.2, 14.6), (171437.5, 54.0), Some((171109.5, 171231.0))),
    ]),
    ("polar", [18.95, 69.65], &[
        ((17589.5, 39.5), (17750.5, 71.9, 14.3), (17911.5, 104.4), Some((17589.5, 17911.5))),
        ((23479.0, 26.9), (23762.0, 95.8, 38.3), (24043.5, 164.6), Some((23479.0, 23518.5))),
        ((29411.5, 24.4), (29714.5, 298.9, 80.0), (30016.0, 213.2), None),
        ((35343.0, 27.0), (35618.0, 321.9, 36.3), (35891.5, 257.0), None),
        ((41250.0, 37.1), (41486.0, 345.7, 23.6), (41721.5, 294.3), Some((41250.0, 41721.5))),
        ((47108.5, 59.8), (47339.5, 9.8, 22.7), (47571.0, 319.7), Some((47226.5, 47571.0))),
        ((52937.0, 95.4), (53203.5, 33.5, 32.5), (53470.0, 331.8), Some((53221.5, 53470.0))),
        ((58799.5, 138.2), (59099.0, 56.5, 67.8), (59399.0, 335.5), Some((59216.5, 59399.0))),
        ((64751.0, 185.8), (65041.0, 259.8, 46.5), (65333.0, 334.0), Some((65211.5, 65333.0))),
        ((70843.0, 242.2), (71041.0, 283.5, 17.3), (71239.0, 324.7), Some((71206.5, 71239.0))),
        ((107444.5, 30.0), (107695.5, 86.2, 25.5), (107945.0, 142.2), Some((107444.5, 107945.0))),
        ((113368.5, 24.8), (113671.0, 109.5, 70.2), (113972.0, 193.9), None),
        ((119303.0, 25.3), (119593.0, 312.5, 48.4), (119882.0, 239.6), None),
        ((125223.5, 31.8), (125473.5, 335.9, 26.9), (125723.5, 280.1), None),
        ((131103.0, 48.8), (131330.5, 359.8, 22.0), (131557.5, 311.0), Some((131157.0, 131557.5))),
        ((136937.5, 79.5), (137187.0, 23.8, 26.8), (137436.5, 328.1), Some((137152.0, 137436.5))),
        ((142778.5, 120.0), (143067.0, 47.4, 48.0), (143356.5, 334.7), Some((143147.0, 143356.5))),
        ((148687.5, 165.6), (148988.5, 250.0, 70.9), (149291.5, 335.2), Some((149142.5, 149291.5))),
        ((154713.0, 217.2), (154964.0, 273.7, 25.8), (155216.0, 330.1), Some((155137.5, 155216.0))),
    ]),
];

#[test]
fn passes_are_those_other_programs_find() {
    let mut lit = 0;
    for (name, place, known) in KNOWN {
        let p = compute(&[&satellite(name)], *place, FROM, AHEAD, 0, None);
        assert_eq!(p.passes.len(), known.len(), "{name} {place:?}");
        for (p, (start, highest, end, light)) in p.passes.iter().zip(*known) {
            let near = |l: Look, time: f64, azimuth: f64, within: f64| {
                let off = (l.azimuth - azimuth + 540.0).rem_euclid(360.0) - 180.0;
                assert!((l.time - FROM - time).abs() < 1.0, "{l:?} {time}");
                assert!(off.abs() < within, "{l:?} {azimuth}");
            };
            near(p.start.unwrap(), start.0, start.1, 0.3);
            near(p.end.unwrap(), end.0, end.1, 0.3);
            // Overhead a second turns it by degrees.
            near(p.highest, highest.0, highest.1, 5.0);
            assert!((p.highest.elevation - highest.2).abs() < 0.06);
            assert_eq!(p.lit.is_some(), light.is_some(), "{p:?}");
            if let (Some(l), Some((a, b))) = (p.lit, light) {
                lit += 1;
                // In the north the Sun needs seconds for the hundredth of a degree
                // its place is known to.
                assert!((l.start.time - FROM - a).abs() < 6.0, "{l:?} {a}");
                assert!((l.end.time - FROM - b).abs() < 6.0, "{l:?} {b}");
                assert!(l.highest.elevation <= p.highest.elevation + 0.01);
            }
        }
    }
    assert!(lit > 15, "{lit}");
}

#[test]
fn what_hangs_over_a_place_is_always_there() {
    let still = Satellite {
        id: 2,
        motion: 1.002_737_9,
        inclination: 0.02,
        ..satellite("station")
    };
    let mut seen = 0;
    for lon in [-150.0, -90.0, -30.0, 30.0, 90.0, 150.0] {
        let p = compute(&[&still], [lon, 40.0], FROM, AHEAD, 0, None);
        assert!(p.passes.is_empty(), "{p:?}");
        for (_, l) in &p.always {
            seen += 1;
            assert!(l.elevation >= ABOVE && (90.0..270.0).contains(&l.azimuth));
        }
    }
    assert!((1..=3).contains(&seen), "{seen}");
}

#[test]
fn a_pass_under_way_has_its_beginning() {
    let s = satellite("station");
    let all = compute(&[&s], [71.43, 51.13], FROM, AHEAD, 0, None);
    let first = &all.passes[0];
    let middle = first.highest.time.floor();
    let p = compute(&[&s], [71.43, 51.13], middle, AHEAD, 0, None);
    let (a, b) = (p.passes[0].start.unwrap(), first.start.unwrap());
    assert!((a.time - b.time).abs() < 0.2, "{a:?} {b:?}");
    assert!((p.passes[0].highest.elevation - first.highest.elevation).abs() < 0.01);
}

#[test]
fn short_passes_are_found_and_old_elements_tell_nothing() {
    let s = satellite("station");
    // Beyond the northern limit of its way: from place to place passes get as low as they can be.
    let mut shortest = f64::MAX;
    for n in 0..60 {
        let place = [71.43, 60.0 + f64::from(n) * 0.05];
        for p in compute(&[&s], place, FROM, AHEAD, 0, None).passes {
            shortest = shortest.min(p.end.unwrap().time - p.start.unwrap().time);
        }
    }
    assert!(shortest < STEP, "{shortest}");
    let p = compute(&[&s], [71.43, 51.13], FROM + 8.0 * DAY, AHEAD, 0, None);
    assert_eq!((p.passes.len(), p.outdated.as_slice()), (0, &[1][..]));
    // As far as they are good for.
    let p = compute(
        &[&s],
        [71.43, 51.13],
        FROM + 5.0 * DAY,
        AHEAD_OF_ONE,
        0,
        None,
    );
    assert_eq!(p.to, s.epoch + LOW_FOR);
}

#[test]
fn a_station_is_told_of_once() {
    let part = |id, kind, node| Satellite {
        id,
        kind,
        node,
        ..satellite("station")
    };
    let all = [
        part(1, Kind::Station, 75.0),
        part(2, Kind::Station, 75.0),
        part(3, Kind::Station, 80.0),
        part(4, Kind::Weather, 81.0),
        Satellite {
            owner: "KAZ".into(),
            ..part(5, Kind::Other, 82.0)
        },
        Satellite {
            owner: "TURK".into(),
            ..part(6, Kind::Weather, 83.0)
        },
    ];
    let ids = |owner| {
        let all = notable(&all, owner);
        all.iter().map(|s| s.id).collect::<Vec<_>>()
    };
    assert_eq!(ids(None), [1, 3]);
    assert_eq!(ids(Some("KAZ")), [1, 3, 5]);
    assert_eq!(ids(Some("TURK")), [1, 3, 6]);
    let told = compute(
        &notable(&all, Some("KAZ")),
        [71.4, 51.1],
        FROM,
        AHEAD,
        0,
        Some("KAZ"),
    );
    assert_eq!(told.satellites[2].kind, Kind::National);
}
