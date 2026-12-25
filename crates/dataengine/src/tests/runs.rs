//! Runs, modes, the scheduler, keys, cameras.

use super::*;

#[test]
fn a_sharp_drop_waits_for_the_administrator() {
    let b = Bench::new(Mode::Online);
    let e = b.open();
    let mut d = definition("a");
    d.kind = definition::Kind::Reference;
    e.add(d).unwrap();
    b.sync(&e, &row(200, 1));
    let r = b.sync(&e, &row(99, 1));
    assert_eq!(r.state, RunState::Rejected);
    assert_eq!((r.version, r.removed), (Some(2), 101));
    assert_eq!(all(&e, "a").len(), 200);
    // Again the same: not one more version.
    assert_eq!(b.sync(&e, &row(99, 1)).version, Some(2));
    assert_eq!(numbers(&e), [2, 1]);
    assert_eq!(b.sync(&e, &row(100, 1)).state, RunState::Done);
    e.rollback("a", 2).unwrap();
    assert_eq!(all(&e, "a").len(), 99);
}

#[test]
fn a_changed_format_is_an_error_and_no_records_are_not() {
    let b = Bench::new(Mode::Online);
    let e = b.with_source();
    b.sync(&e, &row(5, 1));
    let bad = |i: usize| json!({ "id": i, "lon": 1e6, "lat": 1e6 });
    let r = b.sync(&e, &(0..5).map(bad).collect::<Vec<_>>());
    assert_eq!(r.state, RunState::Failed);
    assert_eq!(r.error.as_deref(), Some("nothing_readable"));
    assert_eq!(all(&e, "a").len(), 5);
    let r = b.sync(&e, &[]);
    assert_eq!((r.state, r.removed), (RunState::Done, 5));
    let s = e.source("a").unwrap();
    assert_eq!(s.current.unwrap().objects, 0);
}

#[test]
fn modes() {
    let online = Bench::new(Mode::Online);
    let e = online.open();
    let s = e.source("usgs-earthquakes").unwrap();
    assert!(s.builtin && s.enabled && s.blocked.is_none() && s.next_run.is_some());
    let s = e.source("firms-viirs-area").unwrap();
    assert!(!s.enabled);
    assert_eq!(s.blocked.as_deref(), Some("needs_key"));
    e.add(definition("a")).unwrap();
    assert!(!e.source("a").unwrap().enabled);

    let premise = Bench::new(Mode::OnPremise);
    let e = premise.open();
    assert!(e.sources().unwrap().iter().all(|s| !s.enabled));
    e.update("usgs-earthquakes", on()).unwrap();
    assert!(e.source("usgs-earthquakes").unwrap().next_run.is_some());

    let air = Bench::new(Mode::AirGapped);
    let e = air.open();
    let mut inside = definition("inside");
    inside.internal = true;
    inside.request.as_mut().unwrap().urls = vec!["http://10.0.0.5/".into()];
    e.add(inside).unwrap();
    e.update("inside", on()).unwrap();
    air.serves(&row(2, 1));
    e.start();
    for s in e.sources().unwrap() {
        let id = s.definition.id.as_str();
        if id == "inside" {
            continue;
        }
        assert!(!s.enabled && s.next_run.is_none(), "{id}");
        assert!(matches!(e.sync(id, "manual"), Err(Error::Blocked(_))));
        assert!(matches!(e.request_sync(id), Err(Error::Blocked(_))));
        assert!(matches!(e.update(id, on()), Err(Error::Blocked(_))));
        assert!(!e.test(&s.definition).unwrap().ok);
    }
    air.pass(20);
    e.core.changed();
    until("internal data", || all(&e, "inside").len() == 2);
    e.stop();
    let log = lock(&air.net.log);
    let inside = |g: &net::Get| g.internal && g.url == "http://10.0.0.5/";
    assert!(log.iter().all(inside));
}

/// Without the fake network: the policy itself has to refuse.
#[test]
fn air_gapped_client() {
    let dir = tempfile::tempdir().unwrap();
    let e = Engine::open(Options {
        dir: dir.path().into(),
        mode: Mode::AirGapped,
        net: net::Policy::default(),
        secrets: Arc::new(Turned),
        geocoder: None,
        keep: 10,
    })
    .unwrap();
    let mut d = definition("a");
    d.internal = true;
    d.request.as_mut().unwrap().urls = vec!["https://127.0.0.1:1/".into()];
    e.add(d).unwrap();
    let r = e.sync("a", "manual").unwrap();
    assert_eq!(r.state, RunState::Failed);
    let code = r.error.unwrap();
    assert!(
        ["address_forbidden", "air_gapped"].contains(&code.as_str()),
        "{code}"
    );
}

#[test]
fn at_least_and_growing_pauses() {
    let b = Bench::new(Mode::Online);
    let e = b.with_source();
    b.serves(&row(1, 1));
    e.sync("a", "manual").unwrap();
    assert_eq!(code(e.sync("a", "manual").unwrap_err()), "too_soon");
    assert_eq!(code(e.request_sync("a").unwrap_err()), "too_soon");
    b.pass(59);
    assert_eq!(code(e.sync("a", "schedule").unwrap_err()), "too_soon");
    b.pass(1);
    e.sync("a", "manual").unwrap();
    assert_eq!(b.requests(), 2);

    e.update("a", on()).unwrap();
    let wait = |e: &Engine| e.source("a").unwrap().next_run.unwrap() - b.time.load(SeqCst);
    assert!((3600..3960).contains(&wait(&e)));
    b.answers(|_| Err(NetError::Timeout));
    let mut waits = Vec::new();
    for _ in 0..12 {
        b.pass(30_000);
        let r = e.sync("a", "schedule").unwrap();
        assert_eq!(r.error.as_deref(), Some("timeout"));
        waits.push(wait(&e));
    }
    assert!((60..70).contains(&waits[0]), "{waits:?}");
    assert!(waits[3] >= 480 && waits[11] >= 6 * 3600 && waits[11] < 7 * 3600);
    let s = e.source("a").unwrap();
    assert_eq!(s.status, Status::Unavailable);
    assert_eq!(all(&e, "a").len(), 1);

    b.answers(|_| {
        Err(NetError::RetryLater {
            status: 429,
            after: Duration::from_secs(50_000),
        })
    });
    b.pass(30_000);
    e.sync("a", "manual").unwrap();
    assert!(wait(&e) >= 50_000);
    b.pass(49_000);
    assert_eq!(code(e.sync("a", "manual").unwrap_err()), "too_soon");
    b.pass(1000);
    b.serves(&row(1, 1));
    e.sync("a", "manual").unwrap();
    assert_eq!(e.source("a").unwrap().status, Status::Current);
}

#[test]
fn not_modified() {
    let b = Bench::new(Mode::Online);
    let e = b.open();
    let mut d = definition("a");
    let urls = &mut d.request.as_mut().unwrap().urls;
    urls.push("https://example.org/second".into());
    e.add(d.clone()).unwrap();
    let tag = Arc::new(Mutex::new("one"));
    let now = tag.clone();
    b.answers(move |g| {
        let second = g.url.ends_with("second");
        let tag = if second { *lock(&now) } else { "same" };
        if g.etag.as_deref() == Some(tag) {
            return Ok(net::Reply {
                status: 304,
                not_modified: true,
                ..Default::default()
            });
        }
        let mut data = row(6, if tag == "two" { 2 } else { 1 });
        let tail = data.split_off(3);
        let mut r = reply(list(if second { &tail } else { &data }));
        r.etag = Some(tag.into());
        Ok(r)
    });
    let sync = || {
        b.pass(100);
        e.sync("a", "manual").unwrap()
    };
    assert_eq!(sync().added, 6);
    let r = sync();
    assert_eq!((r.state, r.bytes), (RunState::Unchanged, 0));
    let s = e.source("a").unwrap();
    assert_eq!(s.current.unwrap().fetched, b.time.load(SeqCst));
    // One of two has changed: nothing of the other may get lost.
    *lock(&tag) = "two";
    let r = sync();
    assert_eq!((r.changed, r.removed), (3, 0));
    // After a rollback the answers no longer describe what is installed.
    e.rollback("a", 1).unwrap();
    assert_eq!(sync().state, RunState::Done);
    // Another mapping reads the same answer in another way.
    d.mapping.category = None;
    let p = Patch {
        definition: Some(d),
        ..Patch::default()
    };
    e.update("a", p).unwrap();
    assert_eq!(sync().changed, 6);
}

#[test]
fn pages() {
    let b = Bench::new(Mode::Online);
    let e = b.open();
    let mut d = definition("a");
    d.request.as_mut().unwrap().paging = Some(definition::Paging {
        param: "offset".into(),
        first: 0,
        step: 10,
        max_pages: 3,
    });
    e.add(d).unwrap();
    let serve = |n: usize| {
        b.answers(move |g| {
            let at: usize = g.url.split("offset=").nth(1).unwrap().parse().unwrap();
            let page: Vec<_> = row(n, 1).into_iter().skip(at).take(10).collect();
            Ok(reply(list(&page)))
        });
        b.pass(100);
        e.sync("a", "manual").unwrap()
    };
    assert_eq!(serve(25).added, 25);
    let r = serve(31);
    assert_eq!(r.error.as_deref(), Some("too_many_pages"));
    assert_eq!(all(&e, "a").len(), 25);
}

#[test]
fn keys_do_not_leak() {
    let b = Bench::new(Mode::Online);
    let e = b.open();
    let mut d = definition("a");
    d.readiness = definition::Readiness::NeedsKey;
    d.reason.insert("ru".into(), "нужен ключ".into());
    d.request.as_mut().unwrap().urls = vec!["https://example.org/{key}/data".into()];
    e.add(d.clone()).unwrap();
    assert_eq!(code(e.sync("a", "manual").unwrap_err()), "needs_key");
    e.set_key("a", Some("s3cr&t")).unwrap();
    b.serves(&row(1, 1));
    e.sync("a", "manual").unwrap();
    let get = lock(&b.net.log)[0].clone();
    assert_eq!(get.url, "https://example.org/s3cr%26t/data");
    b.answers(|_| Err(NetError::Http(403)));
    b.pass(100);
    let r = e.sync("a", "manual").unwrap();
    let state = e.source("a").unwrap();
    assert!(state.has_key);
    let json = serde_json::to_string(&state).unwrap();
    let texts = format!("{get:?} {r:?} {state:?} {json}");
    assert!(!texts.contains("s3cr"), "{texts}");
    for f in ["engine.db", "engine.db-wal"] {
        let raw = std::fs::read(b.dir.path().join("engine").join(f)).unwrap();
        assert!(!raw.windows(6).any(|w| w == b"s3cr&t"), "{f}");
    }

    // Another address in a trial or in the description does not get the key.
    let mut other = d.clone();
    other.request.as_mut().unwrap().urls = vec!["https://evil.example/{key}".into()];
    let n = b.requests();
    assert_eq!(e.test(&other).unwrap().error.as_deref(), Some("needs_key"));
    assert_eq!(b.requests(), n);
    let change = |d: &Definition| {
        let p = Patch {
            definition: Some(d.clone()),
            ..Patch::default()
        };
        e.update("a", p).unwrap();
        e.source("a").unwrap().has_key
    };
    d.names.insert("en".into(), "Test".into());
    assert!(change(&d));
    assert!(!change(&other));
}

#[test]
fn a_trial_stores_nothing() {
    let b = Bench::new(Mode::Online);
    let e = b.open();
    b.serves(&row(20, 1));
    let t = e.test(&definition("a")).unwrap();
    assert!(t.ok, "{t:?}");
    assert_eq!((t.read, t.sample.len()), (20, 5));
    assert!(e.source("a").is_err());
    // The first look of a person who has not filled in the mapping.
    let mut d = definition("a");
    d.mapping = Default::default();
    let t = e.test(&d).unwrap();
    assert!(!t.ok && t.error.is_some());
    assert!(t.fields.iter().any(|f| f.path == "lon"), "{t:?}");
    assert_eq!(t.records, ["list"]);
}

#[test]
fn addresses_are_found_or_refused() {
    let b = Bench::new(Mode::Online);
    let e = b.open();
    let mut d = definition("a");
    d.mapping.address = vec!["address".into()];
    e.add(d).unwrap();
    let known = json!({ "id": "1", "address": "Абая 10" });
    let r = b.sync(&e, &[known, json!({ "id": "2", "address": "где-то" })]);
    assert_eq!((r.added, r.dropped["not_geocoded"]), (1, 1));
    let o = e.object("a", "1").unwrap();
    assert_eq!(o.geometry, Shape::Point([76.9, 43.2]));
}

#[test]
fn scheduler_runs_independent_sources_together() {
    let b = Bench::new(Mode::OnPremise);
    let e = b.open();
    let id = |i: usize| format!("s{i}");
    for i in 0..4 {
        e.add(definition(&id(i))).unwrap();
        e.update(&id(i), on()).unwrap();
    }
    // Nobody gets an answer before all four have asked.
    let gate = Arc::new(Barrier::new(4));
    b.answers(move |_| {
        gate.wait();
        Ok(reply(list(&row(3, 1))))
    });
    b.pass(20);
    e.start();
    let done = |i| e.runs(&id(i), 9).unwrap().first().map(|r| r.state) == Some(RunState::Done);
    until("data", || (0..4).all(done));
    assert_eq!(b.requests(), 4);
    assert_eq!(e.runs("s0", 9).unwrap()[0].cause, "schedule");
    e.stop();
}

#[test]
fn queue_cancel_and_stop() {
    let b = Bench::new(Mode::OnPremise);
    let e = b.with_source();
    // Like the client: waits until somebody cancels.
    b.answers(|g| {
        let c = g.cancel.as_ref().unwrap();
        while !c.load(SeqCst) {
            std::thread::sleep(Duration::from_millis(1));
        }
        Err(NetError::Cancelled)
    });
    let last = |e: &Engine| e.runs("a", 1).unwrap().pop().map(|r| r.state);
    e.request_sync("a").unwrap();
    assert_eq!(last(&e), Some(RunState::Queued));
    assert!(matches!(e.request_sync("a"), Err(Error::Busy)));
    e.cancel("a").unwrap();
    assert_eq!(last(&e), Some(RunState::Cancelled));

    e.start();
    e.request_sync("a").unwrap();
    until("run", || last(&e) == Some(RunState::Running));
    b.pass(100);
    assert!(matches!(e.sync("a", "manual"), Err(Error::Busy)));
    e.cancel("a").unwrap();
    until("cancelled", || last(&e) == Some(RunState::Cancelled));
    assert_eq!(e.source("a").unwrap().status, Status::Empty);

    b.pass(100);
    until("place", || e.request_sync("a").is_ok());
    until("run", || last(&e) == Some(RunState::Running));
    let start = Instant::now();
    e.stop();
    assert!(start.elapsed() < Duration::from_secs(5));
    assert_eq!(last(&e), Some(RunState::Cancelled));
}

#[test]
fn a_run_cut_short_by_a_restart_is_made_again_soon() {
    for killed in [false, true] {
        let b = Bench::new(Mode::OnPremise);
        let e = b.with_source();
        e.update("a", on()).unwrap();
        b.sync(&e, &row(1, 1));
        b.pass(4000);
        b.answers(|g| {
            let c = g.cancel.as_ref().unwrap();
            while !c.load(SeqCst) {
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(NetError::Cancelled)
        });
        let running = |e: &Engine| e.runs("a", 1).unwrap()[0].state == RunState::Running;
        e.start();
        until("run", || running(&e));
        e.stop();
        if killed {
            // As if nothing had been written after the start.
            e.core
                .db
                .write(|c| {
                    c.execute(
                        "UPDATE runs SET state = 'running' WHERE state = 'cancelled'",
                        [],
                    )?;
                    c.execute(
                        "UPDATE sources SET attempted = ?1, not_before = NULL WHERE id = 'a'",
                        [e.core.now()],
                    )?;
                    Ok(())
                })
                .unwrap();
        }
        drop(e);
        let e = b.open();
        let next = e.source("a").unwrap().next_run.unwrap();
        assert_eq!(next - e.core.now(), 600, "killed: {killed}");
        assert_eq!(code(e.sync("a", "manual").unwrap_err()), "too_soon");
        b.pass(600);
        b.serves(&row(2, 1));
        assert_eq!(e.sync("a", "manual").unwrap().state, RunState::Done);
    }
}

#[test]
fn a_panic_ends_only_the_run() {
    let b = Bench::new(Mode::Online);
    let e = b.with_source();
    b.answers(|_| panic!("a bug"));
    let r = e.sync("a", "manual").unwrap();
    assert_eq!(r.state, RunState::Failed);
    assert_eq!(r.error.as_deref(), Some("internal"));
    assert_eq!(b.sync(&e, &row(1, 1)).state, RunState::Done);
}

#[test]
fn a_source_removed_during_its_run_does_not_come_back() {
    let b = Bench::new(Mode::Online);
    let e = b.with_source();
    b.sync(&e, &row(3, 1));
    let (started, go) = (Arc::new(Barrier::new(2)), Arc::new(Barrier::new(2)));
    let (s, g) = (started.clone(), go.clone());
    b.answers(move |_| {
        s.wait();
        g.wait();
        Ok(reply(list(&row(5, 1))))
    });
    b.pass(100);
    let other = e.clone();
    let t = std::thread::spawn(move || other.sync("a", "manual"));
    started.wait();
    e.remove("a").unwrap();
    go.wait();
    assert!(matches!(t.join().unwrap(), Err(Error::NotFound)));
    assert!(matches!(e.source("a"), Err(Error::NotFound)));
    assert!(!b.dir.path().join("engine/sources/a.db").exists());
    e.add(definition("a")).unwrap();
    assert_eq!(b.sync(&e, &row(2, 1)).version, Some(1));
    assert!(e.remove("usgs-earthquakes").is_err());
}

#[test]
fn frames_of_cameras() {
    let b = Bench::new(Mode::Online);
    let e = b.open();
    let mut d = definition("a");
    d.theme = "cameras".into();
    e.add(d).unwrap();
    e.add(definition("b")).unwrap();
    let mut data = row(2, 1);
    data[0]["snapshot"] = json!("https://cam.example/1.jpg");
    b.sync(&e, &data);
    assert_eq!(code(e.snapshot("a", "o0").unwrap_err()), "disabled");
    e.update("a", on()).unwrap();
    b.answers(|g| {
        assert_eq!(g.url, "https://cam.example/1.jpg");
        assert_eq!(g.max_bytes, 5_000_000);
        Ok(reply(PNG))
    });
    let n = b.requests();
    // Many people, one request.
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| assert_eq!(e.snapshot("a", "o0").unwrap(), (PNG.to_vec(), "image/png")));
        }
    });
    assert_eq!(b.requests(), n + 1);
    assert!(matches!(e.snapshot("a", "o1"), Err(Error::NotFound)));
    assert!(matches!(e.snapshot("b", "o0"), Err(Error::NotFound)));

    data[1]["snapshot"] = json!("https://cam.example/2.jpg");
    b.sync(&e, &data);
    b.answers(|_| Ok(reply("<html>login</html>")));
    assert!(e.snapshot("a", "o1").is_err());
    let n = b.requests();
    assert!(e.snapshot("a", "o1").is_err());
    assert_eq!(b.requests(), n);
}

#[test]
fn pictures() {
    let b = Bench::new(Mode::Online);
    let e = b.open();
    let mut d = raster("a");
    let r = d.request.as_mut().unwrap();
    r.urls = vec!["https://example.org/wms?TIME={since}".into()];
    r.window = Some("1d".into());
    e.add(d.clone()).unwrap();
    b.answers(|g| {
        // The day before 2027-01-15.
        assert!(g.url.contains("TIME=2027-01-14T"), "{}", g.url);
        Ok(reply(PNG))
    });
    let r = e.sync("a", "manual").unwrap();
    assert_eq!(r.state, RunState::Done, "{r:?}");
    let tiles = formats::wms::tiles(d.raster.as_ref().unwrap(), d.bbox).unwrap();
    assert_eq!(r.added, tiles.len() as u64);
    let day = (NOW - 86400).div_euclid(86400) * 86400;
    let observed = |e: &Engine| e.source("a").unwrap().current.unwrap().observed;
    assert_eq!(observed(&e), Some(day));
    let (z, x, y) = tiles[0];
    let image = e.image("a", 1, z, x, y).unwrap();
    assert_eq!(image, Some((PNG.to_vec(), "image/png")));
    assert_eq!(e.image("a", 1, 9, 0, 0).unwrap(), None);
    assert!(matches!(e.image("a", 2, z, x, y), Err(Error::NotFound)));
    // The last tile is an error: the old pyramid stays whole.
    b.pass(100);
    let left = std::sync::atomic::AtomicI64::new(tiles.len() as i64 - 1);
    b.answers(move |_| {
        let good = left.fetch_sub(1, SeqCst) > 0;
        Ok(reply(if good { PNG } else { b"<ServiceException/>" }))
    });
    let r = e.sync("a", "manual").unwrap();
    assert_eq!(r.state, RunState::Failed);
    assert!(e.image("a", 1, z, x, y).unwrap().is_some());
    // One bad answer is asked for again.
    let first = std::sync::atomic::AtomicBool::new(true);
    b.pass(100);
    b.answers(move |_| {
        let bad = first.swap(false, SeqCst);
        Ok(reply(if bad { b"<ServiceException/>" } else { PNG }))
    });
    let r = e.sync("a", "manual").unwrap();
    assert_eq!(r.state, RunState::Unchanged, "{r:?}");
    // The next day looks the same, and is another day.
    b.pass(86400);
    b.answers(|_| Ok(reply(PNG)));
    let r = e.sync("a", "manual").unwrap();
    assert_eq!(r.state, RunState::Unchanged);
    assert_eq!(observed(&e), Some(day + 86400));

    let f = b.dir.path().join("a.jsonl");
    e.export_layer("a", None, None, &f).unwrap();
    let other = Bench::new(Mode::AirGapped);
    let o = other.open();
    let runs = o.import_layers(&[f], false).unwrap();
    assert_eq!(runs[0].added, tiles.len() as u64);
    assert_eq!(o.image("a", 1, z, x, y).unwrap().unwrap().0, PNG);
    assert_eq!(observed(&o), Some(day + 86400));
}

/// Our own descriptions with answers the services really gave.
#[test]
fn real_answers() {
    for (name, toml) in engine::BUILTIN {
        Definition::builtin(name, toml).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
    let b = Bench::new(Mode::Online);
    // After the samples were taken.
    b.time.store(1_798_070_400, SeqCst);
    let e = b.open();
    b.answers(|g| {
        let file = [
            ("earthquake.usgs.gov", "usgs_earthquakes.geojson"),
            ("seismicportal.eu", "emsc_earthquakes.geojson"),
            ("SUOMI_VIIRS", "firms_snpp_empty.csv"),
            ("J1_VIIRS", "firms_noaa20.csv"),
            ("J2_VIIRS", "firms_noaa21.csv"),
            ("aviationweather.gov", "metar.geojson"),
            ("sensor.community", "sensor_community.json"),
        ];
        let Some((_, f)) = file.iter().find(|f| g.url.contains(f.0)) else {
            return Ok(reply(PNG));
        };
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
        Ok(reply(std::fs::read(dir.join(f)).unwrap()))
    });
    for id in [
        "usgs-earthquakes",
        "emsc-earthquakes",
        "firms-viirs",
        "metar-weather",
        "sensor-community-air",
        "glofas-floods",
        "gibs-snow-cover",
        "gibs-true-color",
    ] {
        let r = e.sync(id, "manual").unwrap();
        println!("{id}: {r:?}");
        assert_eq!(r.state, RunState::Done, "{id}: {r:?}");
        assert!(r.added > 0, "{id}: {r:?}");
        assert_eq!(e.source(id).unwrap().status, Status::Current);
        b.pass(100_000);
        let r = e.sync(id, "manual").unwrap();
        assert_eq!(r.state, RunState::Unchanged, "{id}");
    }
}

#[test]
fn another_area() {
    let b = Bench::new(Mode::Online);
    let e = b.open();
    let mut d = definition("a");
    d.kind = definition::Kind::Reference;
    d.schedule.every = "30d".into();
    e.add(d).unwrap();
    e.update("a", on()).unwrap();
    // One in ten is in the west.
    let mut records = row(300, 1);
    for r in records.iter_mut().step_by(10) {
        r["lon"] = json!(50.0);
    }
    assert_eq!(b.sync(&e, &records).version, Some(1));
    let area = |a: Option<[f64; 4]>| Patch {
        area: Some(a),
        ..Patch::default()
    };
    // Not outside of what the description allows, and not a wrong one.
    for a in [[40.0, 40.0, 55.0, 56.0], [55.0, 40.0, 50.0, 56.0]] {
        assert!(matches!(
            e.update("a", area(Some(a))),
            Err(Error::Invalid(_))
        ));
    }
    let west = [46.0, 40.0, 55.0, 56.0];
    e.update("a", area(Some(west))).unwrap();
    let s = e.source("a").unwrap();
    assert_eq!((s.area, s.definition.bbox), (Some(west), west));
    // Soon, and not in thirty days.
    assert!(s.next_run.unwrap() <= b.time.load(SeqCst) + 60);
    // Ten times fewer, but that is what was wanted: not a sharp drop.
    let r = b.sync(&e, &records);
    assert_eq!((r.state, r.version), (RunState::Done, Some(2)));
    assert_eq!((all(&e, "a").len(), r.dropped["outside"]), (30, 270));
    assert!(e.source("a").unwrap().next_run.unwrap() > b.time.load(SeqCst) + 86400);
    // From now on it is one again.
    let r = b.sync(&e, &records[..11]);
    assert_eq!(r.state, RunState::Done, "less than a hundred before");
    drop(e);
    let e = b.open();
    assert_eq!(e.source("a").unwrap().area, Some(west));
    e.update("a", area(None)).unwrap();
    let s = e.source("a").unwrap();
    assert_eq!((s.area, s.definition.bbox[2]), (None, 88.0));
    b.sync(&e, &records);
    assert_eq!(all(&e, "a").len(), 300);
    let r = b.sync(&e, &records[..11]);
    assert_eq!(r.error.as_deref(), Some("sharp_drop"));
}

/// A set of tiles has no tile where there is nothing.
#[test]
fn missing_tiles_of_a_set() {
    let b = Bench::new(Mode::Online);
    let e = b.open();
    let mut d = raster("a");
    d.request.as_mut().unwrap().urls = vec!["https://example.org/{z}/{x}/{y}.png".into()];
    e.add(d).unwrap();
    b.answers(|g| match g.url.contains("/3/") {
        true => Ok(reply(PNG)),
        false => Err(NetError::Http(404)),
    });
    b.pass(100);
    let r = e.sync("a", "manual").unwrap();
    assert_eq!(r.state, RunState::Done);
    assert!(r.dropped["no_tile"] > 0);
    // Nothing at all is not a picture of nothing.
    b.answers(|_| Err(NetError::Http(404)));
    b.pass(100);
    let r = e.sync("a", "manual").unwrap();
    assert_eq!(r.error.as_deref(), Some("nothing_readable"));
}

/// Settings and data of the version 0.3.0, before there were areas.
#[test]
fn a_directory_of_an_older_program() {
    let b = Bench::new(Mode::Online);
    let e = b.with_source();
    b.sync(&e, &row(3, 1));
    drop(e);
    let c = rusqlite::Connection::open(b.dir.path().join("engine/engine.db")).unwrap();
    c.execute_batch(
        "ALTER TABLE sources DROP COLUMN area; ALTER TABLE sources DROP COLUMN resized;
         ALTER TABLE sources DROP COLUMN wish; ALTER TABLE versions DROP COLUMN view;
         PRAGMA application_id = 1;",
    )
    .unwrap();
    drop(c);
    let e = b.open();
    assert_eq!(e.source("a").unwrap().area, None);
    assert_eq!(all(&e, "a").len(), 3);
}

/// One connection may be a hundred times slower than the next one: a large
/// file that seldom changes is asked for again.
#[test]
fn a_slow_archive_is_asked_for_again() {
    use std::sync::atomic::AtomicUsize;
    for (kind, asked, state) in [
        (definition::Kind::Reference, 3, RunState::Done),
        (definition::Kind::Observation, 1, RunState::Failed),
    ] {
        let b = Bench::new(Mode::Online);
        let e = b.open();
        let mut d = definition("a");
        d.kind = kind;
        e.add(d).unwrap();
        e.update("a", on()).unwrap();
        let n = std::sync::Arc::new(AtomicUsize::new(0));
        let count = n.clone();
        b.answers(move |_| match count.fetch_add(1, SeqCst) {
            0 | 1 => Err(NetError::Timeout),
            _ => Ok(reply(list(&row(5, 1)))),
        });
        assert_eq!(e.sync("a", "manual").unwrap().state, state);
        assert_eq!(n.load(SeqCst), asked);
    }
}
