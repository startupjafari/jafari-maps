//! Pictures by days: from files of a stranger and from the network.

use super::*;
use crate::formats::wms;
use rusqlite::Connection;
use std::path::PathBuf;

const HOME: [f64; 2] = [71.45, 51.17];
const DAY: i64 = 86_400;

fn day(s: &str) -> i64 {
    time::day(s).unwrap()
}

/// Two instruments, places in the zooms 4 and 5.
fn places(id: &str) -> Definition {
    let mut d = raster(id);
    d.request.as_mut().unwrap().urls = vec!["https://example.org/{day}/{z}/{x}/{y}.png".into()];
    d.request.as_mut().unwrap().window = Some("1d".into());
    let r = d.raster.as_mut().unwrap();
    (r.min_zoom, r.max_zoom) = (4, 4);
    r.detail = Some(definition::Detail {
        bbox: d.bbox,
        max_zoom: 5,
    });
    r.also = vec!["m".into()];
    r.since = Some("2015-11-28".into());
    r.places = true;
    r.keep = Some(4);
    d
}

/// The tile of a point and its neighbour in the east, still in the box.
fn tile(z: u8) -> (u8, u32, u32) {
    let p = geocore::WorldPoint::from_coord(geocore::Coord::from_degrees(HOME[0], HOME[1]));
    let t = geocore::TileId::containing(p, z);
    (t.z, t.x, t.y)
}

type Row<'a> = (&'a str, &'a str, (u8, u32, u32), Vec<u8>);

fn file(b: &Bench, name: &str, rows: &[Row]) -> PathBuf {
    let path = b.dir.path().join(name);
    let c = Connection::open(&path).unwrap();
    c.execute_batch(
        "CREATE TABLE tiles(layer TEXT, date TEXT, z INT, x INT, y INT, data BLOB,
             PRIMARY KEY(layer, date, z, x, y)) WITHOUT ROWID;
         CREATE TABLE picks(place TEXT, year INT, layer TEXT, date TEXT, covered REAL, cloud REAL,
             PRIMARY KEY(place, year));",
    )
    .unwrap();
    for (layer, date, (z, x, y), data) in rows {
        c.execute(
            "INSERT INTO tiles VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            rusqlite::params![layer, date, z, x, y, data],
        )
        .unwrap();
    }
    path
}

fn color(n: u8) -> Vec<u8> {
    picture([n, n, n, 255])
}

fn add(e: &Engine, d: Definition) {
    e.add(d).unwrap();
}

fn import(e: &Engine, f: &std::path::Path) -> Run {
    e.import_pictures("a", f, &mut |_, _| true).unwrap()
}

#[test]
fn days_of_a_file_become_versions() {
    let b = Bench::new(Mode::AirGapped);
    let e = b.open();
    add(&e, places("a"));
    let (t, u) = (tile(4), tile(5));
    let east = (5, u.1 + 1, u.2);
    let f = file(
        &b,
        "f",
        &[
            ("l", "2021-06-28", t, color(1)),
            ("l", "2021-06-28", u, color(2)),
            // The first instrument counts.
            ("m", "2021-06-28", t, color(9)),
            ("m", "2024-07-01", t, color(3)),
            ("l", "2022-05-01", east, color(4)),
            ("l", "2022-05-01", u, picture([0; 4])),
            ("l", "2022-05-01", (5, 0, 0), color(5)),
            ("another", "2020-01-01", t, color(6)),
        ],
    );
    let c = Connection::open(&f).unwrap();
    for (place, cloud) in [("one", 0.1), ("two", 0.3)] {
        c.execute(
            "INSERT INTO picks VALUES (?1, 2021, 'l', '2021-06-28', 0.9, ?2)",
            rusqlite::params![place, cloud],
        )
        .unwrap();
    }
    drop(c);
    let mut told = Vec::new();
    let r = e
        .import_pictures("a", &f, &mut |n, of| {
            told.push((n, of));
            true
        })
        .unwrap();
    assert_eq!((r.state, r.error.as_deref()), (RunState::Done, None));
    assert_eq!((r.added, r.version), (4, Some(3)));
    assert_eq!(told.last(), Some(&(7, 7)));
    let why = ["another_layer", "duplicate", "empty", "outside"];
    assert_eq!(why.map(|w| r.dropped[w]), [1, 1, 1, 1]);
    assert_eq!(b.requests(), 0);

    let days = e.days("a", None).unwrap();
    let dates: Vec<_> = days.iter().map(|d| (d.version, time::date(d.at))).collect();
    let all = [(3, "2024-07-01"), (2, "2022-05-01"), (1, "2021-06-28")];
    assert_eq!(dates, all.map(|(v, d)| (v, d.to_owned())));
    assert!(days[0].current && !days[1].current);
    let view = View {
        cloud: 0.3,
        covered: 0.9,
    };
    assert_eq!((days[2].view, days[1].view), (Some(view), None));

    // Of a place: its own days and how close one can look.
    let here = e.days("a", Some(HOME)).unwrap();
    let here: Vec<_> = here.iter().map(|d| (d.version, d.zoom)).collect();
    assert_eq!(here, [(3, Some(4)), (1, Some(5))]);
    assert_eq!(e.days("a", Some([50.0, 41.0])).unwrap(), []);

    // As of a day: nothing newer than it, and the day of the picture itself.
    let get = |v, t| {
        e.picture("a", v, t)
            .unwrap()
            .map(|p| (p.bytes, p.at.unwrap()))
    };
    let first = day("2021-06-28");
    assert_eq!(get(1, t), Some((color(1), first)));
    assert_eq!(get(2, t), Some((color(1), first)));
    assert_eq!(get(3, t), Some((color(3), day("2024-07-01"))));
    assert_eq!(get(3, u), Some((color(2), first)));
    assert_eq!(get(1, east), None);

    // Again: nothing new. With one more day in the middle: it is added, and
    // the last day stays on the map.
    let r = import(&e, &f);
    assert_eq!((r.state, r.version), (RunState::Unchanged, Some(3)));
    let g = file(&b, "g", &[("l", "2023-06-01", t, color(7))]);
    assert_eq!(import(&e, &g).state, RunState::Done);
    let now = e.source("a").unwrap();
    assert_eq!(now.current.unwrap().version, 3);
    assert_eq!(get(3, t).unwrap().0, color(3));
    assert_eq!(get(4, u), Some((color(2), first)));
    assert_eq!(e.days("a", None).unwrap()[1].version, 4);
}

#[test]
fn nothing_of_a_bad_file_is_left() {
    let b = Bench::new(Mode::AirGapped);
    let e = b.open();
    add(&e, places("a"));
    let t = tile(4);
    import(&e, &file(&b, "good", &[("l", "2021-06-28", t, color(1))]));
    let mut cut = color(2);
    cut.truncate(cut.len() - 20);
    let mut flipped = color(2);
    flipped[60] ^= 1;
    let long = [color(2), b"<script>".to_vec()].concat();
    let bad: [(&str, Vec<u8>, &str); 9] = [
        ("2022-01-01", b"<svg/>".to_vec(), "bad_format"),
        ("2022-01-01", cut, "bad_picture"),
        ("2022-01-01", flipped, "bad_picture"),
        ("2022-01-01", long, "bad_picture"),
        // Only the head of a picture.
        ("2022-01-01", PNG.to_vec(), "bad_picture"),
        ("2022-1-1", color(2), "bad_mapping"),
        ("2022-02-30", color(2), "bad_mapping"),
        ("2999-01-01", color(2), "bad_mapping"),
        // The source has no day of its own.
        ("", color(2), "bad_mapping"),
    ];
    for (n, (date, data, why)) in bad.into_iter().enumerate() {
        let f = file(
            &b,
            &format!("bad{n}"),
            &[("l", "2021-12-01", t, color(3)), ("l", date, t, data)],
        );
        let r = import(&e, &f);
        assert_eq!(r.state, RunState::Failed);
        let told = r.error.unwrap();
        assert!(
            told == why || why == "bad_format" && told == "bad_picture",
            "{n} {date} {told}"
        );
        assert_eq!(e.versions("a").unwrap().len(), 1);
        assert_eq!(e.days("a", Some(HOME)).unwrap().len(), 1);
    }
    // More days than are kept would lose the first ones at once.
    let many: Vec<String> = (1..=5).map(|n| format!("2022-01-0{n}")).collect();
    let rows: Vec<Row> = many
        .iter()
        .map(|d| ("l", d.as_str(), t, color(5)))
        .collect();
    let r = import(&e, &file(&b, "many", &rows));
    assert_eq!(r.error.as_deref(), Some("too_many_days"));
    // Stopped in the middle.
    let f = file(&b, "stop", &rows[..3]);
    let r = e.import_pictures("a", &f, &mut |n, _| n < 3).unwrap();
    assert_eq!(r.state, RunState::Cancelled);
    assert_eq!(e.versions("a").unwrap().len(), 1);
    // And the next one is whole.
    assert_eq!(import(&e, &f).state, RunState::Done);
    assert_eq!(e.versions("a").unwrap().len(), 4);
}

#[test]
fn a_file_that_is_a_program() {
    let b = Bench::new(Mode::AirGapped);
    let e = b.open();
    add(&e, places("a"));
    let make = |name: &str, sql: &str| {
        let f = b.dir.path().join(name);
        Connection::open(&f).unwrap().execute_batch(sql).unwrap();
        f
    };
    let endless = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i FROM n)
        SELECT 'l' AS layer, '2021-01-01' AS date, 4 AS z, 1 AS x, 1 AS y, x'00' AS data FROM n";
    let bad = [
        make("view", &format!("CREATE VIEW tiles AS {endless}")),
        make(
            "computed",
            "CREATE TABLE tiles(layer TEXT, date TEXT, z INT, x INT, y INT,
                 data BLOB AS (zeroblob(1000000000)) VIRTUAL);
             INSERT INTO tiles VALUES ('l', '2021-01-01', 4, 1, 1)",
        ),
        make(
            "columns",
            "CREATE TABLE tiles(layer, date, z); INSERT INTO tiles VALUES (1, 2, 3)",
        ),
        make("none", "CREATE TABLE other(a)"),
        make(
            "types",
            "CREATE TABLE tiles(layer, date, z, x, y, data);
             INSERT INTO tiles VALUES ('l', '2021-01-01', -4, 1e9, 'a', x'00')",
        ),
        make(
            "large",
            "CREATE TABLE tiles(layer, date, z, x, y, data);
             INSERT INTO tiles VALUES ('l', '2021-01-01', 4, 1, 1, zeroblob(4000000))",
        ),
    ];
    let text = b.dir.path().join("text");
    std::fs::write(&text, "SQLite format 3\0").unwrap();
    let whole = file(&b, "whole", &[("l", "2021-06-28", tile(4), color(1))]);
    let cut = b.dir.path().join("cut");
    let bytes = std::fs::read(&whole).unwrap();
    std::fs::write(&cut, &bytes[..bytes.len() - 4096]).unwrap();
    for f in bad
        .iter()
        .chain([&text, &cut, &b.dir.path().join("missing")])
    {
        let r = import(&e, f);
        assert_eq!(r.state, RunState::Failed, "{f:?}");
        assert_ne!(r.error.as_deref(), Some("internal"), "{f:?}");
    }
    assert!(e.versions("a").unwrap().is_empty());
    // Any byte may be wrong. Nothing panics and nothing is written beside.
    for n in (0..bytes.len()).step_by(37) {
        let mut c = bytes.clone();
        c[n] ^= 0xff;
        std::fs::write(&cut, &c).unwrap();
        let _ = inspect_pictures(&cut);
    }
    // A name is not an address with options.
    let odd = b.dir.path().join("a?mode=rwc&b#%41");
    std::fs::write(&odd, &bytes).unwrap();
    let c = inspect_pictures(&odd).unwrap();
    assert_eq!((c.len(), c[0].tiles, c[0].layer.as_str()), (1, 1, "l"));
    assert_eq!(std::fs::read(&odd).unwrap(), bytes);
    // Not a source of pictures.
    e.add(definition("b")).unwrap();
    assert!(matches!(
        e.import_pictures("b", &whole, &mut |_, _| true),
        Err(Error::Invalid(_))
    ));
}

/// The same pictures without a day, and a layer file with both kinds.
#[test]
fn pictures_that_never_change() {
    let b = Bench::new(Mode::AirGapped);
    let e = b.open();
    let mut d = raster("a");
    let r = d.raster.as_mut().unwrap();
    (r.day, r.dated) = (Some("2004-08-01".into()), definition::Dated::Month);
    add(&e, d);
    let t = tile(4);
    let r = import(&e, &file(&b, "f", &[("l", "", t, color(1))]));
    assert_eq!((r.state, r.added), (RunState::Done, 1));
    let p = e.picture("a", 1, t).unwrap().unwrap();
    assert_eq!(p.at, Some(day("2004-08-01")));

    let out = b.dir.path().join("a.jsonl");
    e.export_layer("a", None, None, &out).unwrap();
    assert!(
        std::fs::read_to_string(&out)
            .unwrap()
            .starts_with("{\"schema\":3,")
    );
    let o = Bench::new(Mode::AirGapped);
    let o = o.open();
    o.import_layers(&[out], false).unwrap();
    assert_eq!(o.days("a", None).unwrap()[0].at, day("2004-08-01"));
}

#[test]
fn a_day_can_be_asked_for() {
    let b = Bench::new(Mode::Online);
    let e = b.open();
    add(&e, places("a"));
    e.update(
        "a",
        Patch {
            enabled: Some(true),
            ..Patch::default()
        },
    )
    .unwrap();
    // The number of the day is the color, and one tile has nothing.
    b.answers(|g| {
        let date = g.url.split('/').nth(3).unwrap().to_owned();
        let n = date[8..].parse().unwrap();
        let blank = g.url.contains("/4/10/");
        Ok(reply(if blank { picture([0; 4]) } else { color(n) }))
    });
    let r = e.sync("a", "manual").unwrap();
    assert_eq!((r.state, &r.error), (RunState::Done, &None));
    assert!(r.dropped["empty"] > 0);
    // NOW is 2027-01-15.
    let yesterday = day("2027-01-14");
    assert_eq!(
        e.source("a").unwrap().current.unwrap().observed,
        Some(yesterday)
    );

    let ask = |d: &str| e.sync_day("a", "manual", d);
    assert!(matches!(ask("2026-08-01"), Err(Error::Blocked("too_soon"))));
    b.pass(60);
    for wrong in ["2015-11-27", "2027-01-16", "2026-8-1", "today", ""] {
        assert!(matches!(ask(wrong), Err(Error::Invalid(_))), "{wrong}");
    }
    let r = ask("2026-08-01").unwrap();
    assert_eq!((r.state, r.version), (RunState::Done, Some(2)));
    let s = e.source("a").unwrap();
    assert_eq!(s.current.unwrap().version, 1);
    assert_eq!(s.days.len(), 2);
    // The same day again, and one without the past in it.
    b.pass(60);
    assert_eq!(ask("2026-08-01").unwrap().state, RunState::Unchanged);
    let t = (4, 11, 5);
    let p = e.picture("a", 2, t).unwrap().unwrap();
    assert_eq!((p.at, p.bytes), (Some(day("2026-08-01")), color(1)));
    // The usual run goes on from the current day.
    b.pass(DAY);
    assert_eq!(e.sync("a", "manual").unwrap().state, RunState::Done);
    let v = e.source("a").unwrap().current.unwrap();
    assert_eq!((v.version, v.observed), (3, Some(yesterday + DAY)));
    assert_eq!(e.picture("a", 3, t).unwrap().unwrap().bytes, color(15));

    // Only of pictures with days.
    e.add(definition("b")).unwrap();
    assert!(matches!(
        e.sync_day("b", "manual", "2026-08-01"),
        Err(Error::Invalid(_))
    ));
}

#[test]
fn a_picture_is_read_to_its_end() {
    assert_eq!(wms::check_whole(&color(1)).unwrap(), ("image/png", false));
    assert_eq!(
        wms::check_whole(&picture([0; 4])).unwrap(),
        ("image/png", true)
    );
    let whole = color(3);
    for n in 0..whole.len() {
        let _ = wms::check_whole(&whole[..n]).unwrap_err();
        let mut c = whole.clone();
        c[n] ^= 0x55;
        assert!(wms::check_whole(&c).is_err(), "{n}");
    }
}

/// The administrator moves the closer pictures; the world stays, and a file
/// brings places from anywhere.
#[test]
fn an_area_moves_the_detail_only() {
    let b = Bench::new(Mode::AirGapped);
    let e = b.open();
    let mut d = places("a");
    d.bbox = [-180.0, -90.0, 180.0, 90.0];
    (
        d.raster.as_mut().unwrap().min_zoom,
        d.raster.as_mut().unwrap().max_zoom,
    ) = (0, 3);
    add(&e, d);
    let paris = [2.0, 48.0, 3.0, 49.0];
    let p = Patch {
        area: Some(Some(paris)),
        ..Patch::default()
    };
    e.update("a", p).unwrap();
    let s = e.source("a").unwrap();
    let raster = s.definition.raster.unwrap();
    assert_eq!(s.definition.bbox, [-180.0, -90.0, 180.0, 90.0]);
    assert_eq!(raster.detail.as_ref().unwrap().bbox, paris);
    let all = crate::formats::wms::tiles(&raster, s.definition.bbox).unwrap();
    assert_eq!(all.iter().filter(|t| t.0 < 4).count(), 85);
    assert!(
        all[85..]
            .iter()
            .all(|t| t.0 == 4 && t.1 == 8 || t.0 == 5 && t.1 == 16)
    );
    // The map may look for pictures of files closer everywhere.
    let shown = crate::formats::wms::detail(&raster, s.definition.bbox).unwrap();
    assert_eq!(
        (shown.bbox[0], shown.bbox[2], shown.max_zoom),
        (-180.0, 180.0, 5)
    );
    let home = tile(5);
    let f = file(&b, "f", &[("l", "2021-06-28", home, color(1))]);
    let r = import(&e, &f);
    assert_eq!((r.added, r.dropped.len()), (1, 0));
}
