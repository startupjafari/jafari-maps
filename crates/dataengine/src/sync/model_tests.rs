use crate::testing::*;
use crate::*;

type Files = std::collections::HashMap<String, Vec<u8>>;

const HOUR: i64 = 3600;
/// Midnight before [`NOW`], which is 08:00 UTC.
const RUN: i64 = NOW - NOW % 86_400;

fn bench() -> (Bench, Arc<Engine>) {
    let b = Bench::new(Mode::Online);
    let e = b.open();
    e.add(model("m")).unwrap();
    b.files(model_files(RUN));
    let on = Patch {
        enabled: Some(true),
        ..Patch::default()
    };
    e.update("m", on).unwrap();
    (b, e)
}

fn run(e: &Engine) -> (RunState, Option<String>) {
    let r = e.sync("m", "manual").unwrap();
    (r.state, r.error)
}

#[test]
fn a_run_becomes_times_values_and_pictures() {
    let (_b, e) = bench();
    assert_eq!(run(&e), (RunState::Done, None));
    let s = e.source("m").unwrap();
    assert_eq!(s.times, [RUN + 6 * HOUR, RUN + 12 * HOUR]);
    let v = s.current.unwrap();
    assert_eq!((v.observed, v.version), (Some(RUN), 1));
    assert_eq!(s.status, Status::Current);

    let f = e.forecast("m", [77.0, 43.0]).unwrap();
    assert_eq!(f.run, Some(RUN));
    let [t, p, w] = &f.times[1].values[..] else {
        panic!("{f:?}")
    };
    // Between 40° and 50°: 4.3 + 12.
    assert_eq!(t.as_ref().unwrap().value, 16.3);
    // 144 mm since the start, 36 of them before this interval.
    let p = p.as_ref().unwrap();
    assert_eq!((p.value, p.since), (108.0, Some(RUN + 6 * HOUR)));
    let first = f.times[0].values[1].as_ref().unwrap();
    assert_eq!((first.value, first.since), (36.0, Some(RUN)));
    // To the north-east is from the south-west.
    let w = w.as_ref().unwrap();
    assert_eq!((w.value, w.from_degrees), (5.0, Some(217.0)));
    // Also at the poles, on the edges and between the last and first column.
    for at in [
        [180.0, 90.0],
        [-180.0, -90.0],
        [175.0, 0.0],
        [-175.0, 0.0],
        [0.0, 30.0],
    ] {
        let f = e.forecast("m", at).unwrap();
        assert_eq!(f.times.len(), 2, "{at:?}");
        let v = f.times[0].values[0].as_ref().unwrap().value;
        assert_eq!(v, at[1] / 10.0 + 6.0, "{at:?}");
    }

    // Many places at once are told the same as one by one.
    let many = [[77.0, 43.0], [180.0, 90.0], [77.1, 43.0], [-175.0, 0.0]];
    let all = e.forecasts("m", &many, |_, _| true).unwrap();
    for (at, f) in many.iter().zip(all) {
        assert_eq!(f, Some(e.forecast("m", *at).unwrap()), "{at:?}");
    }
    let field = &e.source("m").unwrap().definition.grid.unwrap().fields[0].id;
    let need = |f: &str, at| f == field && at == RUN + 6 * HOUR;
    let f = e.forecasts("m", &many[..1], need).unwrap()[0]
        .clone()
        .unwrap();
    assert_eq!(f.times.len(), 1);
    assert_eq!(
        f.times[0].values.iter().filter(|v| v.is_some()).count(),
        1,
        "only what was asked for"
    );

    let image = |layer: &str, at, tile| e.field_image("m", 1, layer, at, tile);
    let (png, media) = image("warm", RUN + 6 * HOUR, (0, 0, 0)).unwrap().unwrap();
    assert_eq!(media, "image/png");
    assert!(png.starts_with(b"\x89PNG"));
    assert!(image("warm", RUN + 7 * HOUR, (0, 0, 0)).unwrap().is_none());
    assert!(image("warm", RUN + 6 * HOUR, (8, 0, 0)).unwrap().is_none());
    assert!(matches!(
        image("no", RUN + 6 * HOUR, (0, 0, 0)),
        Err(Error::NotFound)
    ));
}

#[test]
fn the_newest_whole_run_once() {
    let (b, e) = bench();
    assert_eq!(run(&e).0, RunState::Done);
    let one = b.requests();
    b.pass(HOUR);
    // Asks only whether there is a newer one.
    assert_eq!(run(&e).0, RunState::Unchanged);
    assert_eq!(b.requests(), one + 1);

    // 20:00: the run of 12 h is expected but late.
    b.pass(11 * HOUR);
    assert_eq!(run(&e).0, RunState::Unchanged);
    // Half of it is there.
    let mut files = model_files(RUN);
    let mut new = model_files(RUN + 12 * HOUR);
    let last: Vec<_> = new
        .keys()
        .filter(|k| k.ends_with("/12.index"))
        .cloned()
        .collect();
    let last = (last[0].clone(), new.remove(&last[0]).unwrap());
    files.extend(new);
    b.files(files.clone());
    b.pass(HOUR);
    assert_eq!(run(&e).0, RunState::Unchanged);
    files.extend([last]);
    b.files(files);
    b.pass(HOUR);
    assert_eq!(run(&e).0, RunState::Done);
    assert_eq!(
        e.source("m").unwrap().times,
        [RUN + 18 * HOUR, RUN + 24 * HOUR]
    );
}

#[test]
fn nothing_of_a_wrong_run_is_kept() {
    let (b, e) = bench();
    run(&e);
    b.pass(24 * HOUR);
    let next = RUN + 24 * HOUR;
    let day = crate::time::utc(next)
        .unwrap()
        .strftime("%Y%m%d")
        .to_string();
    let url = |f: &str| format!("https://example.org/{day}/00/{f}");
    let damaged = |change: &dyn Fn(&mut Files)| {
        let mut files = model_files(next);
        change(&mut files);
        b.files(files);
        b.pass(100);
        let r = run(&e);
        assert_eq!(r.0, RunState::Failed);
        assert_eq!(e.source("m").unwrap().times[0], RUN + 6 * HOUR);
        r.1.unwrap()
    };
    // The file of the day before at the place of the new one.
    let old = model_files(RUN)
        .into_iter()
        .find(|f| f.0.ends_with("/6.grib2"))
        .unwrap()
        .1;
    assert_eq!(
        damaged(&|f| drop(f.insert(url("6.grib2"), old.clone()))),
        "another_field"
    );
    assert_eq!(
        damaged(&|f| f.get_mut(&url("6.grib2")).unwrap()[6] = 10),
        "another_field"
    );
    assert_eq!(
        damaged(&|f| f.get_mut(&url("12.grib2")).unwrap()[0] = 0),
        "bad_format"
    );
    assert_eq!(damaged(&|f| drop(f.remove(&url("6.grib2")))), "http_404");
    assert_eq!(
        damaged(&|f| drop(f.insert(url("12.index"), b"<html>".into()))),
        "bad_format"
    );
    let index = |f: &mut Files, from: &str, to: &str| {
        let i = f.get_mut(&url("6.index")).unwrap();
        *i = String::from_utf8(i.clone())
            .unwrap()
            .replace(from, to)
            .into();
    };
    assert_eq!(damaged(&|f| index(f, "\"6\"", "\"9\"")), "another_run");
    assert_eq!(damaged(&|f| index(f, "\"10v\"", "\"xx\"")), "no_records");
    assert_eq!(
        damaged(&|f| index(f, "_length\": ", "_length\": 99999999")),
        "bad_format"
    );
}

#[test]
fn an_old_run_is_stale_even_if_it_is_the_last_one() {
    let (b, e) = bench();
    run(&e);
    b.pass(27 * HOUR);
    assert_eq!(run(&e).0, RunState::Unchanged);
    assert_eq!(e.source("m").unwrap().status, Status::Current);
    b.pass(2 * HOUR);
    assert_eq!(run(&e).0, RunState::Unchanged);
    assert_eq!(e.source("m").unwrap().status, Status::Stale);
}

#[test]
fn a_country_in_the_north_takes_the_beginning_of_a_field() {
    let b = Bench::new(Mode::Online);
    let e = b.open();
    let mut d = model("m");
    d.bbox = [46.0, 40.0, 88.0, 56.0];
    e.add(d).unwrap();
    b.files(model_files(RUN));
    assert_eq!(run(&e), (RunState::Done, None));
    for g in store::lock(&b.net.log).iter() {
        assert!(
            g.range.is_none_or(|(a, b)| b - a < 900),
            "{:?} of 1556",
            g.range
        );
    }
    let f = e.forecast("m", [77.0, 43.0]).unwrap();
    assert_eq!(f.times[1].values[0].as_ref().unwrap().value, 16.3);
    assert!(matches!(
        e.forecast("m", [30.0, 43.0]),
        Err(Error::NotFound)
    ));
    let all = e.forecasts("m", &[[30.0, 43.0], [77.0, 43.0]], |_, _| true);
    assert_eq!(all.unwrap(), [None, Some(f)]);
}

#[test]
fn few_old_runs_are_kept() {
    let (b, e) = bench();
    for day in 0..6 {
        b.files(model_files(RUN + day * 24 * HOUR));
        assert_eq!(run(&e).0, RunState::Done);
        b.pass(24 * HOUR);
    }
    let v: Vec<u64> = e.versions("m").unwrap().iter().map(|v| v.version).collect();
    assert_eq!(v, [6, 5, 4]);
}

#[test]
fn a_closed_network_gets_it_as_a_file() {
    let (b, e) = bench();
    run(&e);
    let file = b.dir.path().join("m.jsonl");
    let country = [52.0, 40.0, 88.0, 56.0];
    e.export_layer("m", None, Some(country), &file).unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    // A program before 1.0 says that it is too old for it.
    assert!(text.starts_with("{\"schema\":2,"), "{}", &text[..40]);
    // One part of the 48, three fields, two times.
    assert_eq!(text.lines().count(), 2 + 6);

    let closed = Bench::new(Mode::AirGapped);
    let c = closed.open();
    c.import_layers(std::slice::from_ref(&file), false).unwrap();
    let at = [77.0, 43.0];
    assert_eq!(c.forecast("m", at).unwrap(), e.forecast("m", at).unwrap());
    assert!(matches!(
        c.forecast("m", [10.0, 50.0]),
        Err(Error::NotFound)
    ));
    let v = c.source("m").unwrap().current.unwrap().version;
    let t = RUN + 6 * HOUR;
    assert!(
        c.field_image("m", v, "warm", t, (3, 5, 2))
            .unwrap()
            .is_some()
    );
    assert!(
        c.field_image("m", v, "warm", t, (3, 0, 0))
            .unwrap()
            .is_none()
    );
    assert_eq!(c.source("m").unwrap().status, Status::Local);
    closed.pass(30 * HOUR);
    assert_eq!(c.source("m").unwrap().status, Status::Stale);
    assert_eq!(closed.requests(), 0);

    // Damaged or of another source.
    let line = text.lines().nth(1).unwrap();
    let id = line.split('"').nth(5).unwrap();
    for (from, to) in [
        (
            id,
            id.replace("t/", "x/")
                .replace("w/", "x/")
                .replace("p/", "x/"),
        ),
        (id, format!("{id}9")),
        // The first letters of a body.
        ("Sk1HMQ", "AAAAAA".into()),
        ("\"schema\":2", "\"schema\":1".into()),
        ("\"schema\":2", "\"schema\":3".into()),
    ] {
        assert!(text.contains(from), "{from}");
        std::fs::write(&file, text.replacen(from, &to, 1)).unwrap();
        let r = Bench::new(Mode::AirGapped)
            .open()
            .import_layers(std::slice::from_ref(&file), false);
        assert!(matches!(r, Err(Error::Invalid(_))), "{from} → {to}: {r:?}");
    }
}

#[test]
fn a_wrong_description_is_refused() {
    let wrong = |change: &dyn Fn(&mut Definition)| {
        let mut d = model("m");
        d.check(false).unwrap();
        change(&mut d);
        d.check(false).unwrap_err()
    };
    let grid =
        |change: &dyn Fn(&mut definition::Grid)| wrong(&|d| change(d.grid.as_mut().unwrap()));
    // The key goes with the request.
    let e = grid(&|g| g.index = "https://other.example/{step}".into());
    assert!(e.contains("another host"), "{e}");
    grid(&|g| g.runs = vec![24]);
    grid(&|g| g.steps = vec![12, 6]);
    grid(&|g| g.steps = (1..=65).collect());
    grid(&|g| g.layers[0].field = "x".into());
    grid(&|g| g.layers[1].id = "warm".into());
    grid(&|g| g.fields[0].codes.clear());
    grid(&|g| g.fields[0].precision = 0.0);
    grid(&|g| g.fields[2].sum = true);
    grid(&|g| g.layers[0].bands.reverse());
    wrong(&|d| d.grid = None);
    wrong(&|d| d.raster = raster("r").raster);
    wrong(&|d| d.id = "m".repeat(49));
}

/// `m` with a dew point, humidity, gusts and low clouds, the last ones extra.
fn deep() -> Definition {
    let mut d = model("m");
    let more: definition::Grid = toml::from_str(
        r##"
        index = ""
        runs = [0]
        ready_after = "7h"
        steps = [6]
        min_zoom = 0
        max_zoom = 1
        fields = [
          { id = "d", unit = "°C", params = ["2d"], codes = [[0, 0, 6]], precision = 0.1, names = { ru = "Р" } },
          { id = "h", unit = "%", derived = { of = ["t", "d"], rule = "relative_humidity" }, precision = 1.0, names = { ru = "В" } },
          { id = "g", unit = "m/s", params = ["10fg"], or = ["10fg3"], codes = [[0, 2, 22]], peak = true, precision = 0.1, names = { ru = "П" } },
          { id = "c", unit = "%", params = ["lcc"], codes = [[0, 6, 193]], scale = 100.0, precision = 1.0, extra = true, names = { ru = "Н" } },
        ]
        layers = [
          { id = "damp", field = "h", color = "#112233", icon = "dot", names = { ru = "В" }, bands = [[0.0, "#00ff00"]] },
          { id = "low", field = "c", color = "#112233", icon = "dot", names = { ru = "Н" }, bands = [[0.0, "#00ff00"]] },
        ]
        "##,
    )
    .unwrap();
    let g = d.grid.as_mut().unwrap();
    g.hours = Some(6);
    g.fields.extend(more.fields);
    g.layers.extend(more.layers);
    d
}

/// Files of [`deep`]: the dew point is 10° less, gusts are of the last hour
/// at first and then of three.
fn deep_files(run: i64) -> Files {
    let mut out = model_files(run);
    let at = crate::time::utc(run).unwrap();
    for (step, name, last) in [(6u8, "10fg", 1), (12, "10fg3", 3)] {
        let h = f64::from(step);
        let dew = grib([0, 0, 6], run, step, false, |_, lat| lat / 10.0 + h - 10.0);
        let gust = message([0, 2, 22], run, (step, Some((last, 2))), |_, _| 9.0);
        let low = grib([0, 6, 193], run, step, false, |_, _| 0.5);
        let base = at.strftime("https://example.org/%Y%m%d/%H/").to_string();
        let file = out.get_mut(&format!("{base}{step}.grib2")).unwrap();
        let mut lines = String::new();
        for (name, m) in [("2d", dew), (name, gust), ("lcc", low)] {
            let (date, time) = (at.strftime("%Y%m%d"), at.strftime("%H%M"));
            lines += &format!(
                "{{\"date\": \"{date}\", \"time\": \"{time}\", \"step\": \"{step}\", \"levtype\": \"sfc\", \"param\": \"{name}\", \"_offset\": {}, \"_length\": {}}}\n",
                file.len(),
                m.len()
            );
            file.extend(m);
        }
        let index = out.get_mut(&format!("{base}{step}.index")).unwrap();
        index.extend(lines.into_bytes());
    }
    out
}

fn deep_bench() -> (Bench, Arc<Engine>) {
    let b = Bench::new(Mode::Online);
    let e = b.open();
    e.add(deep()).unwrap();
    b.files(deep_files(RUN));
    (b, e)
}

fn wish(hours: Option<u16>, extra: bool) -> Patch {
    Patch {
        wish: Some(Wish { hours, extra }),
        ..Patch::default()
    }
}

#[test]
fn humidity_is_counted_and_gusts_know_their_hours() {
    let (b, e) = deep_bench();
    assert_eq!(run(&e), (RunState::Done, None));
    // Only as deep as the description says, and nothing extra.
    let s = e.source("m").unwrap();
    assert_eq!(s.times, [RUN + 6 * HOUR]);
    assert!(!s.fields.contains_key("c") && s.fields.contains_key("h"));
    assert_eq!(s.fields["g"], [(RUN + 6 * HOUR, RUN + 5 * HOUR)]);
    let depth = s.model.unwrap();
    assert_eq!((depth.hours, depth.usual, depth.most), (6, 6, 12));
    assert!(depth.has_extra && !depth.extra);
    let one = b.requests();

    // Deeper: the same run is read again at once.
    assert!(matches!(
        e.update("m", wish(Some(7), false)),
        Err(Error::Invalid(_))
    ));
    e.update("m", wish(Some(12), true)).unwrap();
    b.pass(100);
    assert_eq!(run(&e), (RunState::Done, None));
    assert!(b.requests() > one + 2);
    let s = e.source("m").unwrap();
    assert_eq!(s.times, [RUN + 6 * HOUR, RUN + 12 * HOUR]);
    assert_eq!(s.fields["c"].len(), 2);
    let f = e.forecast("m", [77.0, 43.0]).unwrap();
    let v = |t: usize, n: usize| f.times[t].values[n].clone().unwrap();
    // 16.3 °C and 6.3 °C.
    let rh = crate::grid::relative_humidity(16.3, 6.3);
    assert!((v(1, 4).value - rh).abs() < 1.0 && v(1, 4).since.is_none());
    assert_eq!((v(0, 5).value, v(0, 5).since), (9.0, Some(RUN + 5 * HOUR)));
    assert_eq!(v(1, 5).since, Some(RUN + 9 * HOUR));
    assert_eq!(v(1, 6).value, 50.0);
    e.update("m", wish(None, false)).unwrap();
    b.pass(100);
    assert_eq!(run(&e).0, RunState::Done);
    assert_eq!(e.source("m").unwrap().times.len(), 1);
    // Not of objects.
    e.add(definition("a")).unwrap();
    assert!(e.update("a", wish(None, true)).is_err());
}

/// A sum where the most is to be, or the other way round, is another field.
#[test]
fn a_sum_is_not_a_gust() {
    let b = Bench::new(Mode::Online);
    let e = b.open();
    let mut d = deep();
    d.grid.as_mut().unwrap().fields[5].codes = vec![[0, 1, 193]];
    d.grid.as_mut().unwrap().fields[5].params = vec!["tp".into()];
    e.add(d).unwrap();
    b.files(deep_files(RUN));
    assert_eq!(run(&e).1.as_deref(), Some("another_field"));
}

#[test]
fn a_run_of_an_older_program_stays_readable() {
    let (b, e) = bench();
    run(&e);
    let file = b.dir.path().join("m.jsonl");
    e.export_layer("m", None, None, &file).unwrap();
    let old = e.forecast("m", [77.0, 43.0]).unwrap();
    // The new description over the old numbers.
    drop(e);
    let c = rusqlite::Connection::open(b.dir.path().join("engine/engine.db")).unwrap();
    let new = serde_json::to_string(&deep()).unwrap();
    c.execute("UPDATE sources SET definition = ?1", [new])
        .unwrap();
    drop(c);
    let e = b.open();
    let f = e.forecast("m", [77.0, 43.0]).unwrap();
    assert_eq!(f.times.len(), 2);
    for (a, b) in f.times.iter().zip(&old.times) {
        assert_eq!(a.values[..3], b.values[..]);
        assert!(a.values[3..].iter().all(Option::is_none));
    }
    assert_eq!(e.source("m").unwrap().fields.len(), 3);
    // A file of the old kind goes in, the new kind says it is newer.
    let other = Bench::new(Mode::AirGapped);
    let closed = other.open();
    closed
        .import_layers(std::slice::from_ref(&file), false)
        .unwrap();
    b.files(deep_files(RUN + 24 * HOUR));
    b.pass(24 * HOUR);
    assert_eq!(run(&e), (RunState::Done, None));
    e.export_layer("m", None, None, &file).unwrap();
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .starts_with("{\"schema\":3,")
    );
    let other = Bench::new(Mode::AirGapped);
    let closed = other.open();
    closed
        .import_layers(std::slice::from_ref(&file), false)
        .unwrap();
    let at = [77.0, 43.0];
    assert_eq!(
        closed.forecast("m", at).unwrap(),
        e.forecast("m", at).unwrap()
    );
}

/// Reads an answer of [`Engine::field`]: columns, rows and numbers by planes.
fn numbers(b: &[u8]) -> (usize, usize, Vec<Vec<Option<f64>>>) {
    assert_eq!(&b[..4], b"JFL1");
    let u16_at = |i: usize| usize::from(u16::from_le_bytes([b[i], b[i + 1]]));
    let (planes, columns, rows) = (usize::from(b[4]), u16_at(40), u16_at(42));
    let precision = f64::from(f32::from_le_bytes(b[44..48].try_into().unwrap()));
    let all: Vec<_> = b[48..]
        .as_chunks()
        .0
        .iter()
        .map(|c| i16::from_le_bytes(*c))
        .map(|v| (v != crate::grid::MISSING).then(|| f64::from(v) * precision))
        .collect();
    assert_eq!(all.len(), planes * columns * rows);
    (
        columns,
        rows,
        all.chunks(columns * rows).map(Into::into).collect(),
    )
}

#[test]
fn a_field_is_what_the_forecast_says() {
    let (_b, e) = deep_bench();
    e.update("m", wish(Some(12), true)).unwrap();
    run(&e);
    let t = RUN + 12 * HOUR;
    // Over the 180th meridian and over the edges of parts.
    for bbox in [
        [46.0, 40.0, 88.0, 56.0],
        [170.0, -10.0, 200.0, 35.0],
        [-180.0, -90.0, 180.0, 90.0],
    ] {
        let get = |f: &str| e.field("m", 1, f, t, bbox, 33).unwrap().unwrap();
        let f: Vec<_> = ["t", "w", "h", "g"].map(|f| numbers(&get(f))).into();
        let (columns, rows) = (f[0].0, f[0].1);
        assert_eq!(columns.max(rows), 33);
        for (i, j) in (0..columns).flat_map(|i| (0..rows).map(move |j| (i, j))) {
            let part = |i: usize, n: usize| i as f64 / (n - 1) as f64;
            let lon = bbox[0] + (bbox[2] - bbox[0]) * part(i, columns);
            let lat = bbox[3] - (bbox[3] - bbox[1]) * part(j, rows);
            let at = [if lon > 180.0 { lon - 360.0 } else { lon }, lat];
            let told = e.forecast("m", at).unwrap();
            let told = &told.times[1].values;
            let n = j * columns + i;
            for (k, field) in [(0, 0), (2, 4), (3, 5)] {
                let here = f[k].2[0][n].unwrap();
                let there = told[field].as_ref().unwrap().value;
                assert!(
                    (here - there).abs() < 1e-3,
                    "{at:?} {field}: {here} {there}"
                );
            }
            let (u, v) = (f[1].2[0][n].unwrap(), f[1].2[1][n].unwrap());
            assert!((u.hypot(v) - told[2].as_ref().unwrap().value).abs() < 0.11);
        }
    }
    let get = |f: &str, t, bbox, size| e.field("m", 1, f, t, bbox, size);
    let area = [46.0, 40.0, 88.0, 56.0];
    assert!(get("t", t + 1, area, 64).unwrap().is_none());
    assert!(matches!(get("x", t, area, 64), Err(Error::NotFound)));
    for (bbox, size) in [
        (area, 15),
        (area, 513),
        ([88.0, 40.0, 46.0, 56.0], 64),
        ([-180.0, 0.0, 190.0, 1.0], 64),
        ([0.0, 0.0, f64::NAN, 1.0], 64),
        ([0.0, -91.0, 1.0, 1.0], 64),
    ] {
        assert!(matches!(get("t", t, bbox, size), Err(Error::Invalid(_))));
    }
    // Where a source of a country has nothing.
    let c = Bench::new(Mode::Online);
    let e = c.open();
    let mut d = model("m");
    d.bbox = area;
    e.add(d).unwrap();
    c.files(model_files(RUN));
    run(&e);
    let b = e.field("m", 1, "t", t, [30.0, 40.0, 62.0, 56.0], 33);
    let (columns, _, v) = numbers(&b.unwrap().unwrap());
    let row: Vec<bool> = v[0][..columns].iter().map(Option::is_some).collect();
    assert_eq!(row, (0..33).map(|i| i >= 16).collect::<Vec<_>>());
}

const AURORA: &str = "noaa-aurora";

/// As SWPC sends it, longitudes from 0 to 359.
fn aurora(run: i64, f: impl Fn(i32, i32) -> i32) -> String {
    let t = |s: i64| crate::time::utc(s).unwrap().strftime("%Y-%m-%dT%H:%M:%SZ");
    let of = |i: i32| (0..181).map(move |k| (i, k - 90));
    let all = (0..360).flat_map(of).map(|(x, y)| vec![x, y, f(x, y)]);
    serde_json::json!({
        "Observation Time": t(run).to_string(), "Forecast Time": t(run + 2700).to_string(),
        "coordinates": all.collect::<Vec<_>>(),
    })
    .to_string()
}

#[test]
fn one_answer_is_a_whole_world() {
    let b = Bench::new(Mode::Online);
    // A row that came to the equator by mistake.
    b.answers(|_| {
        Ok(reply(aurora(NOW - 600, |x, y| match y {
            0 => 6,
            60..=70 => 40 + (x == 180) as i32 * 10,
            _ => 0,
        })))
    });
    let e = b.open();
    let r = e.sync(AURORA, "manual").unwrap();
    assert_eq!((r.state, r.error), (RunState::Done, None));
    let s = e.source(AURORA).unwrap();
    assert_eq!(s.times, [NOW + 2100]);
    assert_eq!(s.current.as_ref().unwrap().observed, Some(NOW - 600));
    assert!(s.model.is_none(), "nothing to choose");
    let at = |lon, lat| {
        let f = e.forecast(AURORA, [lon, lat]).unwrap();
        f.times.first().map(|t| t.values[0].as_ref().unwrap().value)
    };
    // Both sides of the seam are one place.
    assert_eq!(
        (at(180.0, 65.0), at(-180.0, 65.0)),
        (Some(50.0), Some(50.0))
    );
    assert_eq!(
        (at(179.0, 65.0), at(-179.0, 65.0)),
        (Some(40.0), Some(40.0))
    );
    assert_eq!((at(10.0, 0.0), at(10.0, 40.0)), (None, Some(0.0)));

    // Beyond the tiles nothing is seen, as at the poles themselves.
    let poles = ["#1fd18a00".to_owned(), "#1fd18a00".to_owned()];
    assert_eq!(e.poles(AURORA).unwrap(), [Some(poles)]);

    let png = e.field_image(AURORA, 1, "oval", NOW + 2100, (1, 0, 0));
    let png = png.unwrap().unwrap().0;
    // An opacity for every shade, and nothing for what is not there.
    let i = png.windows(4).position(|w| w == b"tRNS").unwrap();
    let n = u32::from_be_bytes(png[i - 4..i].try_into().unwrap());
    let faint = &png[i + 4..][..n as usize];
    assert_eq!((n, faint[0], faint[1]), (256, 0, 0));
    assert!(faint[1..].is_sorted() && faint[255] == 0xe6);

    b.pass(HOUR);
    // A part of the world is not taken for the whole.
    b.answers(|_| Ok(reply(aurora(NOW, |_, _| 1).replacen("[0,-90,1],", "", 1))));
    let r = e.sync(AURORA, "manual").unwrap();
    assert_eq!(r.error.as_deref(), Some("no_records"));
}
