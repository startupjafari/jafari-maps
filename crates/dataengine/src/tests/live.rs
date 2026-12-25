//! Satellites and aircraft: who is asked, how often, and what is kept.

use super::*;
use crate::live::{Kind, Missing};

const SATELLITES: &str = "celestrak-satellites";
const AIRCRAFT: &str = "adsb-lol-aircraft";

fn orbits(n: usize) -> String {
    let mut t = String::from(
        "OBJECT_NAME,OBJECT_ID,EPOCH,MEAN_MOTION,ECCENTRICITY,INCLINATION,RA_OF_ASC_NODE,ARG_OF_PERICENTER,MEAN_ANOMALY,EPHEMERIS_TYPE,CLASSIFICATION_TYPE,NORAD_CAT_ID,ELEMENT_SET_NO,REV_AT_EPOCH,BSTAR,MEAN_MOTION_DOT,MEAN_MOTION_DDOT\n",
    );
    for i in 0..n {
        let name = if i == 0 { "ISS (ZARYA)" } else { "KAZSAT-3" };
        t += &format!(
            "{name},1998-067A,2027-01-15T04:28:58.967040,15.49,.0005,51.63,247.4,130.5,325.0,0,U,{},999,1,.15E-3,.1E-3,0\n",
            100_000 + i
        );
    }
    t
}

fn catalogue(n: usize) -> String {
    let mut t = String::from(
        "OBJECT_NAME,OBJECT_ID,NORAD_CAT_ID,OBJECT_TYPE,OPS_STATUS_CODE,OWNER,LAUNCH_DATE,LAUNCH_SITE,DECAY_DATE,PERIOD,INCLINATION,APOGEE,PERIGEE,RCS,DATA_STATUS_CODE,ORBIT_CENTER,ORBIT_TYPE\n",
    );
    for i in 0..n {
        t += &format!(
            "X,1998-067A,{},PAY,+,KAZ,1998-11-20,TYMSC,,92.9,51.63,421,413,,,EA,ORB\n",
            100_000 + i
        );
    }
    t
}

fn sky(b: &Bench) {
    b.answers(|g| {
        assert!(g.once);
        Ok(reply(if g.url.contains("satcat") {
            catalogue(150)
        } else {
            orbits(150)
        }))
    });
}

#[test]
fn satellites_are_asked_for_seldom_and_kept() {
    let b = Bench::new(Mode::Online);
    sky(&b);
    let e = b.open();
    let s = e.source(SATELLITES).unwrap();
    assert!(s.enabled && s.next_run.is_none(), "nobody looks");
    let s = e.satellites(SATELLITES).unwrap();
    assert_eq!((s.all.len(), b.requests()), (150, 2));
    assert_eq!((s.all[0].id, s.all[0].kind), (100_000, Kind::Station));
    assert_eq!(s.all[1].kind, Kind::Kazakhstan);
    assert!(
        (s.all[0].epoch - 1_799_987_338.967).abs() < 0.01,
        "{}",
        s.all[0].epoch
    );
    let card = e.satellite(SATELLITES, 100_001).unwrap();
    assert_eq!(card.record.site.as_deref(), Some("TYMSC"));
    assert_eq!((card.record.apogee, card.record.radar), (Some(421.0), None));
    assert!((92.0..94.0).contains(&card.period));
    assert!(matches!(e.satellite(SATELLITES, 5), Err(Error::NotFound)));
    assert_eq!(e.source(SATELLITES).unwrap().status, Status::Current);
    drop(e);
    // Over a restart as well.
    let e = b.open();
    b.pass(6 * 3600 - 10);
    e.satellites(SATELLITES).unwrap();
    assert_eq!(b.requests(), 2);
    b.pass(20);
    e.satellites(SATELLITES).unwrap();
    assert_eq!(b.requests(), 3, "the orbits alone");
    assert!(matches!(
        e.sync(SATELLITES, "manual"),
        Err(Error::Blocked("no_request"))
    ));
}

#[test]
fn after_a_refusal_the_source_is_left_alone() {
    let b = Bench::new(Mode::Online);
    sky(&b);
    let e = b.open();
    e.satellites(SATELLITES).unwrap();
    b.answers(|_| Err(NetError::Http(403)));
    b.pass(90_000);
    // What there is stays.
    assert_eq!(e.satellites(SATELLITES).unwrap().all.len(), 150);
    assert_eq!(b.requests(), 4);
    b.pass(10_000);
    e.satellites(SATELLITES).unwrap();
    assert_eq!(b.requests(), 4);
    b.answers(|_| Ok(reply("Invalid query")));
    b.pass(10_000);
    assert_eq!(e.satellites(SATELLITES).unwrap().all.len(), 150);
    assert_eq!(b.requests(), 6);
}

#[test]
fn an_air_gapped_server_shows_the_file_it_was_given() {
    let b = Bench::new(Mode::AirGapped);
    let e = b.open();
    let err = e.satellites(SATELLITES).unwrap_err();
    assert_eq!(code(err), "air_gapped");
    assert_eq!(
        code(e.aircraft(AIRCRAFT, Some(([8.0, 50.0], 1e5))).unwrap_err()),
        "air_gapped"
    );
    std::fs::write(b.dir.path().join("engine/live/satellites.csv"), orbits(120)).unwrap();
    assert_eq!(e.satellites(SATELLITES).unwrap().all.len(), 120);
    assert_eq!(b.requests(), 0);
}

#[test]
fn switched_off_is_off() {
    let b = Bench::new(Mode::OnPremise);
    sky(&b);
    let e = b.open();
    assert_eq!(code(e.satellites(SATELLITES).unwrap_err()), "disabled");
    assert_eq!(
        code(e.aircraft(AIRCRAFT, Some(([8.0, 50.0], 1e5))).unwrap_err()),
        "disabled"
    );
    e.update(SATELLITES, on()).unwrap();
    assert_eq!(e.satellites(SATELLITES).unwrap().all.len(), 150);
}

fn plane(now: i64) -> String {
    json!({ "now": now * 1000, "ac": [
        { "hex": "485a82", "flight": "TFL6MV  ", "r": "PH-TFO", "t": "B38M", "alt_baro": 40000, "alt_geom": 41000,
          "gs": 445.2, "track": 36.69, "baro_rate": -600, "squawk": "2367", "category": "A3", "lat": 50.0, "lon": 8.0, "seen_pos": 1.5 },
        { "hex": "~2a0001", "alt_baro": "ground", "lat": 50.1, "lon": 8.1 },
        { "hex": "nothing", "lat": 50.1, "lon": 8.1 },
        { "hex": "485a83", "flight": "NOPLACE" },
    ] })
    .to_string()
}

#[test]
fn aircraft_are_shared_and_the_day_is_not_overspent() {
    let b = Bench::new(Mode::Online);
    let time = b.time.clone();
    b.answers(move |g| {
        assert!(g.once && g.key.is_none() && g.url.contains("/dist/250"));
        Ok(reply(plane(time.load(SeqCst))))
    });
    let e = b.open();
    let s = e.aircraft(AIRCRAFT, Some(([8.0, 50.0], 1000.0))).unwrap();
    assert_eq!(s.aircraft.len(), 2);
    let a = s.aircraft.iter().find(|a| a.id == "485a82").unwrap();
    assert_eq!((a.key, a.flight.as_deref()), (0x48_5a82, Some("TFL6MV")));
    assert_eq!(
        (a.altitude, a.speed, a.climb),
        (Some(12497.0), Some(229.0), Some(-3.0))
    );
    assert!((a.time - (NOW as f64 - 1.5)).abs() < 0.01);
    let g = s.aircraft.iter().find(|a| a.id == "~2a0001").unwrap();
    assert!(g.ground && g.altitude.is_none() && g.key == 0x12a_0001);
    let asked = b.requests();
    assert!((1..=2).contains(&asked));
    // Another who looks at the same place.
    e.aircraft(AIRCRAFT, Some(([8.1, 50.1], 1000.0))).unwrap();
    assert!(b.requests() <= 2);

    // Somebody who looks at Europe all day long.
    let before = b.requests();
    let mut seen = 0;
    for _ in 0..24 * 60 {
        b.pass(60);
        let s = e
            .aircraft(AIRCRAFT, Some(([10.0, 50.0], 1_500_000.0)))
            .unwrap();
        seen += usize::from(!s.aircraft.is_empty());
    }
    let day = b.requests() - before;
    assert!((400..=490).contains(&day), "{day}");
    assert!(seen > 1000, "{seen}");
    let s = e
        .aircraft(AIRCRAFT, Some(([10.0, 50.0], 1_500_000.0)))
        .unwrap();
    assert!(s.next >= 60);
}

#[test]
fn an_empty_sky_and_a_refusal_cost_little() {
    let b = Bench::new(Mode::Online);
    b.answers(|_| Ok(reply(r#"{"ac":[],"now":0}"#)));
    let e = b.open();
    for _ in 0..25 {
        let s = e.aircraft(AIRCRAFT, Some(([71.4, 51.1], 1000.0))).unwrap();
        assert!(s.aircraft.is_empty());
        b.pass(60);
    }
    assert!(b.requests() <= 4, "{}", b.requests());
    let before = b.requests();
    b.answers(|_| {
        Err(NetError::RetryLater {
            status: 429,
            after: Duration::from_secs(7200),
        })
    });
    for _ in 0..100 {
        let s = e.aircraft(AIRCRAFT, Some(([8.0, 50.0], 1000.0))).unwrap();
        assert!(s.spent && s.unknown > 0);
        b.pass(60);
    }
    assert_eq!(b.requests(), before + 1);
}

#[test]
fn a_key_goes_into_its_header() {
    let b = Bench::new(Mode::Online);
    b.answers(|g| {
        let (name, key) = g.key.clone().unwrap();
        assert_eq!((name.as_str(), key.as_str()), ("x-api-key", "secret"));
        Ok(reply(plane(NOW)))
    });
    let e = b.open();
    e.set_key(AIRCRAFT, Some("secret")).unwrap();
    assert_eq!(
        e.aircraft(AIRCRAFT, Some(([8.0, 50.0], 1.0)))
            .unwrap()
            .aircraft
            .len(),
        2
    );
}

#[test]
fn the_whole_world_is_asked_by_models() {
    let b = Bench::new(Mode::Online);
    let time = b.time.clone();
    b.answers(move |g| {
        let now = time.load(SeqCst);
        if g.url.ends_with("/type/B738") {
            return Ok(reply(plane(now)));
        }
        assert!(g.url.contains("/type/") || g.url.contains("/dist/"));
        Ok(reply(&*json!({ "ac": [], "now": now * 1000 }).to_string()))
    });
    let e = b.open();
    let s = e.aircraft(AIRCRAFT, None).unwrap();
    assert_eq!((s.aircraft.len(), s.next), (2, 2));
    assert_eq!(s.cells - s.unknown, b.requests());
    for _ in 0..30 {
        b.pass(2);
        e.aircraft(AIRCRAFT, None).unwrap();
    }
    let s = e.aircraft(AIRCRAFT, None).unwrap();
    assert_eq!((s.unknown, b.requests()), (0, s.cells));
    assert!(s.next > 600);
    // Near by they are there at once, until the place itself has answered.
    let far = e
        .aircraft(AIRCRAFT, Some(([-100.0, 40.0], 1000.0)))
        .unwrap();
    assert!(far.aircraft.is_empty());
    b.answers(|_| Err(NetError::Connect));
    let near = e.aircraft(AIRCRAFT, Some(([8.0, 50.0], 50_000.0))).unwrap();
    assert_eq!(near.aircraft.len(), 2);
    // The world all day long stays below the limit as well.
    let time = b.time.clone();
    b.answers(move |_| Ok(reply(plane(time.load(SeqCst)))));
    let before = b.requests();
    for _ in 0..24 * 60 {
        b.pass(60);
        e.aircraft(AIRCRAFT, None).unwrap();
    }
    assert!((b.requests() - before) <= 490, "{}", b.requests() - before);
}

#[test]
fn too_fast_is_a_short_pause() {
    let b = Bench::new(Mode::Online);
    b.answers(|_| {
        Err(NetError::RetryLater {
            status: 429,
            after: Duration::from_secs(1),
        })
    });
    let e = b.open();
    let s = e.aircraft(AIRCRAFT, None).unwrap();
    assert_eq!((s.spent, s.next, b.requests()), (false, 30, 1));
    b.pass(31);
    // Again: now it is taken seriously.
    let s = e.aircraft(AIRCRAFT, None).unwrap();
    assert_eq!((s.spent, s.next, b.requests()), (true, 900, 2));
}

const WORLD: &str = "aishub-ships";
const BALTIC: &str = "digitraffic-ships";
const BOTH: [&str; 2] = [WORLD, BALTIC];

fn stamp(t: i64) -> String {
    let t = jiff::Timestamp::from_second(t).unwrap();
    t.strftime("%Y-%m-%d %H:%M:%S GMT").to_string()
}

/// As in the examples of <https://www.aishub.net/api>.
fn hub(now: i64) -> Vec<u8> {
    let one = |mmsi: u32, time: i64, lon: f64| {
        json!({ "MMSI": mmsi, "TIME": stamp(time), "LONGITUDE": lon, "LATITUDE": 51.90663, "COG": 312.6, "SOG": 10.0,
          "HEADING": 511, "ROT": 0, "PAC": 0, "NAVSTAT": 0, "IMO": 9468231, "NAME": "PLOUGHER", "CALLSIGN": "PD2366", "TYPE": 52,
          "A": 7, "B": 23, "C": 4, "D": 6, "DRAUGHT": 4.2, "DEST": "ROTTERDAM", "ETA": "10-27 09:00" })
    };
    let mut empty = one(538_000_001, now - 5, 5.0);
    for (k, v) in [
        ("COG", json!(360.0)),
        ("SOG", json!(102.4)),
        ("NAVSTAT", json!(15)),
        ("IMO", json!(0)),
        ("NAME", json!("@@@@")),
        ("DEST", json!("")),
        ("DRAUGHT", json!(0)),
        ("ETA", json!("00-00 24:60")),
        ("TYPE", json!(0)),
    ] {
        empty[k] = v;
    }
    let list = [
        one(244_700_312, now - 20, 4.20272),
        empty,
        one(244_700_313, now - 3000, 4.3),
        // A station on the coast, a buoy, no place.
        one(2_442_000, now, 4.3),
        one(992_442_000, now, 4.3),
        one(244_700_314, now, 200.0),
        json!({ "MMSI": 244_700_315 }),
    ];
    json!([{ "ERROR": false, "USERNAME": "x", "FORMAT": "HUMAN", "RECORDS": list.len() }, list])
        .to_string()
        .into_bytes()
}

fn hub_says(message: &str) -> String {
    json!([{ "ERROR": true, "USERNAME": "x", "FORMAT": "HUMAN", "ERROR_MESSAGE": message }])
        .to_string()
}

fn finland(url: &str, now: i64) -> String {
    if url.ends_with("/vessels") {
        return json!([{ "callSign": "CQUQ", "destination": "NLRTM VIA NOK", "draught": 60, "eta": 844_608, "imo": 9_968_231,
            "mmsi": 255_812_000, "name": "JSP HALMOE", "posType": 1, "referencePointA": 80, "referencePointB": 9,
            "referencePointC": 11, "referencePointD": 4, "shipType": 70, "timestamp": 1 }])
        .to_string();
    }
    let at = |mmsi: u32, t: i64, lon: f64| {
        json!({ "mmsi": mmsi, "type": "Feature", "geometry": { "type": "Point", "coordinates": [lon, 60.0] },
            "properties": { "mmsi": mmsi, "sog": 0.1, "cog": 246.6, "navStat": 1, "rot": 0, "posAcc": true, "raim": false,
                "heading": 79, "timestamp": 59, "timestampExternal": t * 1000 } })
    };
    json!({ "type": "FeatureCollection", "features": [
        at(255_812_000, now - 60, 25.0), at(244_700_312, now - 10, 4.25), at(230_000_001, now - 80_000, 21.0) ] })
    .to_string()
}

fn sea(b: &Bench) {
    let time = b.time.clone();
    b.answers(move |g| {
        let now = time.load(SeqCst);
        assert!(g.once && g.key.is_none());
        if g.url.contains("digitraffic") {
            assert_eq!(
                g.headers,
                [("Digitraffic-User".into(), "jafari-maps/1.0".into())]
            );
            return Ok(reply(finland(&g.url, now)));
        }
        assert!(g.url.contains("username=AH%261%2F2&") && g.url.contains("compress=2"));
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        std::io::Write::write_all(&mut gz, &hub(now)).unwrap();
        Ok(reply(gz.finish().unwrap()))
    });
}

#[test]
fn ships_of_the_whole_world_come_with_a_key() {
    let b = Bench::new(Mode::Online);
    sea(&b);
    let e = b.open();
    assert_eq!(code(e.ships(&[WORLD], None).unwrap_err()), "needs_key");
    // Without it there is what is open.
    e.update(BALTIC, on()).unwrap();
    let s = e.ships(&BOTH, None).unwrap();
    assert_eq!((s.total, b.requests()), (2, 2));
    assert_eq!(s.missing, [(WORLD.to_owned(), Missing::NeedsKey)]);
    let h = s.ships.iter().find(|s| s.mmsi == 255_812_000).unwrap();
    let d = &h.details;
    assert_eq!(
        (d.name.as_deref(), d.kind, d.draught, d.eta.as_deref()),
        (Some("JSP HALMOE"), Some(70), Some(6.0), Some("12-28 13:00"))
    );
    assert_eq!((d.length, d.width), (Some(89.0), Some(15.0)));
    assert_eq!(
        (h.status, h.heading, h.speed),
        (Some(1), Some(79.0), Some(0.1))
    );

    e.set_key(WORLD, Some("AH&1/2")).unwrap();
    e.update(WORLD, on()).unwrap();
    let s = e.ships(&BOTH, None).unwrap();
    assert_eq!((s.total, s.missing.len(), b.requests()), (3, 0, 3));
    // The newest place, with what the other source knows of the ship.
    let p = s.ships.iter().find(|s| s.mmsi == 244_700_312).unwrap();
    assert_eq!((p.lon, p.time), (4.25, (NOW - 10) as f64));
    assert_eq!(p.details.name.as_deref(), Some("PLOUGHER"));
    let p = s.ships.iter().find(|s| s.mmsi == 538_000_001).unwrap();
    assert_eq!(
        (p.speed, p.course, p.heading, p.status),
        (None, None, None, None)
    );
    assert_eq!((&p.details.name, &p.details.eta), (&None, &None));
    assert_eq!((p.details.imo, p.details.kind), (None, None));
    let near = e.ships(&BOTH, Some(([25.0, 60.0], 10_000.0))).unwrap();
    assert_eq!((near.total, b.requests()), (1, 3));
    assert_eq!(e.source(WORLD).unwrap().status, Status::Current);
}

#[test]
fn ships_are_asked_for_only_while_somebody_looks() {
    let b = Bench::new(Mode::Online);
    sea(&b);
    let e = b.open();
    e.update(BALTIC, on()).unwrap();
    e.set_key(WORLD, Some("AH&1/2")).unwrap();
    e.update(WORLD, on()).unwrap();
    e.ships(&[WORLD], None).unwrap();
    assert_eq!(b.requests(), 1);
    for _ in 0..60 {
        b.pass(10);
        e.ships(&[WORLD], None).unwrap();
    }
    assert!((5..=6).contains(&b.requests()), "{}", b.requests());
    // A restart does not make it ask again.
    let before = b.requests();
    drop(e);
    let e = b.open();
    let s = e.ships(&[WORLD], None).unwrap();
    assert!(s.ships.is_empty() && s.waiting && s.next <= 121);
    assert_eq!(b.requests(), before);
    b.pass(130);
    assert_eq!(e.ships(&[WORLD], None).unwrap().total, 2);
    // Nobody looked for a day, and now the source is silent: no old places.
    b.pass(86_400);
    assert_eq!(b.requests(), before + 1);
    b.answers(|_| Err(NetError::Connect));
    let s = e.ships(&[WORLD], None).unwrap();
    assert_eq!((s.total, s.waiting), (0, false));
    assert_eq!(s.missing, [(WORLD.to_owned(), Missing::Silent)]);
}

#[test]
fn a_refused_key_is_not_tried_again() {
    let b = Bench::new(Mode::Online);
    b.answers(|_| Ok(reply(hub_says("Invalid username or password!"))));
    let e = b.open();
    e.set_key(WORLD, Some("wrong")).unwrap();
    e.update(WORLD, on()).unwrap();
    for _ in 0..60 {
        let s = e.ships(&[WORLD], None).unwrap();
        assert_eq!(s.missing, [(WORLD.to_owned(), Missing::KeyRefused)]);
        b.pass(60);
    }
    assert_eq!(b.requests(), 1);
    sea(&b);
    e.set_key(WORLD, Some("AH&1/2")).unwrap();
    e.ships(&[WORLD], None).unwrap();
    b.pass(66);
    assert_eq!(e.ships(&[WORLD], None).unwrap().total, 2);
    let before = b.requests();
    b.answers(|_| Ok(reply(hub_says("Too frequent requests!"))));
    b.pass(130);
    let s = e.ships(&[WORLD], None).unwrap();
    assert_eq!(
        (s.total, b.requests()),
        (2, before + 1),
        "what there is stays"
    );
    assert!(s.next >= 120);
}

#[test]
fn ships_need_a_way_out() {
    let b = Bench::new(Mode::AirGapped);
    let e = b.open();
    e.set_key(WORLD, Some("k")).unwrap();
    assert_eq!(code(e.ships(&BOTH, None).unwrap_err()), "air_gapped");
    assert_eq!(b.requests(), 0);
}

#[test]
fn balloons_that_fell_silent_are_gone() {
    let b = Bench::new(Mode::Online);
    // 2026-12-25 20:11:20
    b.time.store(1_798_229_480, SeqCst);
    let e = b.open();
    b.answers(|g| {
        let l = g.listen.as_ref().unwrap();
        assert_eq!((l.topic.as_str(), l.time.as_secs()), ("sondes/#", 20));
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
        Ok(reply(std::fs::read(dir.join("sondehub.json")).unwrap()))
    });
    e.update("sondehub-balloons", on()).unwrap();
    let r = e.sync("sondehub-balloons", "manual").unwrap();
    assert_eq!((r.state, r.added), (RunState::Done, 3), "{r:?}");
    let o = &all(&e, "sondehub-balloons")["Y2062029"];
    assert_eq!(o.category.as_deref(), Some("falling"));
    assert_eq!(o.until, o.observed.map(|t| t + 1200));
    assert_eq!(o.props["altitude"], json!(2461.36612));
    // The other eight had been silent for twenty minutes already.
    assert_eq!(all(&e, "sondehub-balloons").len(), 3);
    b.pass(1300);
    assert!(all(&e, "sondehub-balloons").is_empty());
}

const STORMS: &str = "noaa-magnetic-storms";

#[test]
fn storms_now_and_ahead() {
    use crate::live::Field;
    let b = Bench::new(Mode::Online);
    b.answers(|_| {
        Ok(reply(
            include_bytes!("../../tests/data/storms.json").to_vec(),
        ))
    });
    let e = b.open();
    // 2026-12-25 20:00 UTC.
    b.pass(1_798_228_800 - NOW);
    let s = e.storms(STORMS).unwrap();
    let now = s.now.unwrap();
    assert_eq!((now.kp, now.field, now.storm), (2.33, Field::Calm, None));
    assert!(!now.predicted && s.ahead[1].predicted);
    // Kp 5- is a storm for NOAA already.
    let next = &s.ahead[0];
    assert_eq!(
        (next.kp, next.field, next.storm),
        (4.67, Field::Storm, Some(1))
    );
    assert_eq!(s.ahead.len(), 18);
    e.storms(STORMS).unwrap();
    assert_eq!(b.requests(), 1, "one answer for everybody");
    // Damage does not take away what there is; what is over is not now.
    b.answers(|_| Ok(reply("[]")));
    b.pass(4 * 86400);
    let s = e.storms(STORMS).unwrap();
    assert!(s.now.is_none() && s.ahead.is_empty());
    assert_eq!(e.source(STORMS).unwrap().status, Status::Unavailable);

    let shut = Bench::new(Mode::AirGapped);
    let e = shut.open();
    assert_eq!(code(e.storms(STORMS).unwrap_err()), "air_gapped");
}
