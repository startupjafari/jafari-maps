//! Versions, rollback, crashes, reading.

use super::*;

#[test]
fn versions_and_rollback() {
    let b = Bench::new(Mode::Online);
    let e = b.with_source();
    assert_eq!(e.source("a").unwrap().status, Status::Empty);
    let r = b.sync(&e, &row(10, 1));
    assert_eq!((r.state, r.version, r.added), (RunState::Done, Some(1), 10));

    // The same data is not a version, only a fresher one.
    let r = b.sync(&e, &row(10, 1));
    assert_eq!((r.state, r.version), (RunState::Unchanged, Some(1)));
    let s = e.source("a").unwrap();
    assert_eq!(s.current.unwrap().fetched, b.time.load(SeqCst));

    let mut data = row(12, 1);
    data[0]["v"] = json!(5);
    data.remove(1);
    let r = b.sync(&e, &data);
    assert_eq!((r.added, r.changed, r.removed), (2, 1, 1));
    assert_eq!(r.version, Some(2));
    let two = all(&e, "a");
    assert_eq!(two["o0"].props["v"], json!(5));

    e.rollback("a", 1).unwrap();
    let one = all(&e, "a");
    assert_eq!(one.len(), 10);
    assert_eq!(one["o0"].props["v"], json!(1));
    let last = &e.runs("a", 1).unwrap()[0];
    assert_eq!((last.cause.as_str(), last.version), ("rollback", Some(1)));

    // A version after a rollback: a new number, and the old one stays whole.
    data[0]["v"] = json!(6);
    let r = b.sync(&e, &data);
    assert_eq!(r.version, Some(3));
    assert_eq!((r.added, r.changed, r.removed), (2, 1, 1));
    e.rollback("a", 2).unwrap();
    assert_eq!(all(&e, "a"), two);
    e.rollback("a", 1).unwrap();
    assert_eq!(all(&e, "a"), one);
    assert!(matches!(e.rollback("a", 9), Err(Error::NotFound)));
    assert_eq!(numbers(&e), [3, 2, 1]);
}

#[test]
fn keeps_some_versions_and_always_the_current_one() {
    let mut b = Bench::new(Mode::Online);
    b.keep = 3;
    let e = b.with_source();
    for i in 1..7 {
        b.sync(&e, &row(5, i));
    }
    assert_eq!(numbers(&e), [6, 5, 4]);
    e.rollback("a", 4).unwrap();
    assert_eq!(all(&e, "a")["o1"].props["v"], json!(4));
    assert!(matches!(e.rollback("a", 3), Err(Error::NotFound)));
    // Rows of forgotten versions are gone from the file.
    let rows: i64 = e
        .core
        .items("a")
        .read(|c| Ok(c.query_row("SELECT count(*) FROM items", [], |r| r.get(0))?))
        .unwrap();
    assert_eq!(rows, 15);
}

#[test]
fn a_crash_in_the_middle_is_not_seen() {
    let b = Bench::new(Mode::Online);
    let e = b.with_source();
    b.sync(&e, &row(20, 1));
    let before = all(&e, "a");
    // Everything written, the pointer not moved: the power went off here.
    let items = e.core.items("a");
    let mut s = items.stage(Some(1), 1, 2, None).unwrap();
    let o = point("new", 70.0, 45.0);
    s.put(&store::items::Item::object(&o)).unwrap();
    s.finish().unwrap();
    s.commit().unwrap();
    let run = e
        .core
        .db
        .write(|c| store::central::add_run(c, "a", "schedule", RunState::Running, NOW));
    assert_eq!(all(&e, "a"), before);
    drop((items, e));

    let e = b.open();
    assert_eq!(all(&e, "a"), before);
    let last = &e.runs("a", 1).unwrap()[0];
    assert_eq!((last.id, last.state), (run.unwrap(), RunState::Failed));
    assert_eq!(last.error.as_deref(), Some("interrupted"));
    let rows = |sql: &str| -> i64 {
        let read = |c: &rusqlite::Connection| Ok(c.query_row(sql, [], |r| r.get(0))?);
        e.core.items("a").read(read).unwrap()
    };
    assert_eq!(rows("SELECT count(*) FROM items"), 20);
    assert_eq!(rows("SELECT count(*) FROM boxes"), 20);
    // A run cut short is made again after ten minutes.
    b.pass(600);
    let r = b.sync(&e, &row(21, 1));
    assert_eq!((r.version, r.added, r.removed), (Some(2), 1, 0));
}

#[test]
fn one_engine_in_a_directory() {
    let b = Bench::new(Mode::Online);
    let e = b.open();
    assert!(matches!(b.try_open(), Err(Error::Busy)));
    drop(e);
    b.open();
}

#[cfg(unix)]
#[test]
fn nobody_else_reads_the_files() {
    use std::os::unix::fs::PermissionsExt;
    let b = Bench::new(Mode::Online);
    let e = b.with_source();
    b.sync(&e, &row(3, 1));
    let dir = b.dir.path().join("engine");
    let mode = |p: &Path| p.metadata().unwrap().permissions().mode() & 0o777;
    let mut seen = 0;
    for d in [dir.clone(), dir.join("sources")] {
        assert_eq!(mode(&d), 0o700);
        for f in std::fs::read_dir(d).unwrap() {
            let f = f.unwrap().path();
            if f.is_file() {
                assert_eq!(mode(&f), 0o600, "{f:?}");
                seen += 1;
            }
        }
    }
    assert!(seen >= 3);
}

#[test]
fn search_and_boxes() {
    let b = Bench::new(Mode::Online);
    let e = b.with_source();
    let mut data = row(100, 1);
    data[7]["name"] = json!("ҚАЗАҚСТАН Республикасы, Әуежай");
    data[8]["name"] = json!("Тёплый стан");
    b.sync(&e, &data);
    let find = |q: Query| {
        let (o, n) = e.query("a", &q).unwrap();
        (o.into_iter().map(|o| o.id).collect::<Vec<_>>(), n)
    };
    let text = |t: &str| Query {
        text: Some(t.into()),
        limit: 10,
        ..Query::default()
    };
    assert_eq!(find(text("әуежай қазақ")), (vec!["o7".into()], 1));
    assert_eq!(find(text("ТЕПЛЫЙ")), (vec!["o8".into()], 1));
    assert_eq!(find(text("нет такого")).1, 0);
    assert_eq!(find(text("%")).1, 0);
    let boxed = Query {
        bbox: Some([60.105, 44.0, 60.205, 46.0]),
        categories: vec!["even".into()],
        limit: 3,
        ..Query::default()
    };
    let (ids, n) = find(boxed.clone());
    assert_eq!((ids.len(), n), (3, 5)); // 12, 14, 16, 18, 20
    let (ids, n) = find(Query { limit: 0, ..boxed });
    assert_eq!((ids.len(), n), (0, 5));
    // A small box is found and a wide one is read through: the same objects,
    // and none of them has to be parsed to know where it is.
    for bbox in [[60.105, 44.0, 60.205, 46.0], [-170.0, 44.0, 60.205, 46.0]] {
        for text in [None, Some("объект 1".to_owned())] {
            let q = Query {
                bbox: Some(bbox),
                text,
                limit: 100,
                ..Query::default()
            };
            let (mut objects, n) = e.query("a", &q).unwrap();
            objects.sort_by(|a, b| a.id.cmp(&b.id));
            let mut places = e.places("a", &q).unwrap();
            places.sort_by(|a, b| a.id.cmp(&b.id));
            assert!(n >= 9 && places.len() as u64 == n);
            let read = e.objects_at("a", &places.iter().collect::<Vec<_>>());
            let read: Vec<_> = read.unwrap().into_iter().flatten().collect();
            assert_eq!(read, objects);
            for (p, o) in places.iter().zip(&objects) {
                let Shape::Point([x, y]) = o.geometry else {
                    panic!()
                };
                assert_eq!((&*p.id, p.bounds), (&*o.id, [x, y, x, y]));
            }
        }
    }
    let s = e.source("a").unwrap();
    assert_eq!(s.by_category["odd"], 50);
    assert!(s.bytes_on_disk > 0);
}

#[test]
fn what_is_over_disappears_without_a_download() {
    let b = Bench::new(Mode::Online);
    let e = b.with_source();
    let mut data = row(3, 1);
    data[0]["until"] = json!(NOW + 1000);
    data[1]["until"] = json!(NOW - 1000);
    let r = b.sync(&e, &data);
    assert_eq!((r.added, r.dropped["expired"]), (2, 1));
    assert_eq!(e.source("a").unwrap().current.unwrap().objects, 2);
    b.pass(1000);
    assert_eq!(all(&e, "a").len(), 1);
    assert!(matches!(e.object("a", "o0"), Err(Error::NotFound)));
    let s = e.source("a").unwrap();
    assert_eq!(s.current.unwrap().objects, 1);
    assert_eq!(s.by_category.get("even"), Some(&1));
}

#[test]
fn reading_goes_on_while_a_version_is_written() {
    let b = Bench::new(Mode::Online);
    let e = b.with_source();
    b.sync(&e, &row(2000, 0));
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let readers: Vec<_> = (0..3)
        .map(|_| {
            let (e, stop) = (e.clone(), stop.clone());
            std::thread::spawn(move || {
                let mut n = 0;
                while !stop.load(SeqCst) {
                    let o = all(&e, "a");
                    // A version is seen whole or not at all.
                    let v = o["o0"].props["v"].clone();
                    assert!(o.len() == 2000 && o.values().all(|o| o.props["v"] == v));
                    n += 1;
                }
                n
            })
        })
        .collect();
    for i in 1..15 {
        assert_eq!(b.sync(&e, &row(2000, i)).changed, 2000);
    }
    // While somebody holds the write transaction.
    let items = e.core.items("a");
    let s = items.stage(Some(15), 15, 16, None).unwrap();
    assert_eq!(all(&e, "a").len(), 2000);
    drop(s);
    stop.store(true, SeqCst);
    for r in readers {
        assert!(r.join().unwrap() > 0);
    }
}

#[test]
fn a_copy_and_a_new_key() {
    let b = Bench::new(Mode::Online);
    let e = b.open();
    let mut d = definition("a");
    d.request.as_mut().unwrap().key_header = Some("X-Key".into());
    e.add(d).unwrap();
    e.set_key("a", Some("secret")).unwrap();
    b.sync(&e, &row(5, 1));
    let dir = b.dir.path().join("engine");
    let to = b.dir.path().join("copy");
    snapshot(&dir, &to).unwrap();
    let same = |k: &[u8]| Ok(k.to_vec());
    assert!(matches!(reseal(&dir, &same), Err(Error::Busy)));
    b.sync(&e, &row(9, 1));
    drop(e);
    std::fs::rename(&dir, b.dir.path().join("old")).unwrap();
    std::fs::rename(&to, &dir).unwrap();
    let e = b.open();
    assert_eq!(all(&e, "a").len(), 5);
    drop(e);

    assert!(reseal(&dir, &|_| anyhow::bail!("no")).is_err());
    assert_eq!(reseal(&dir, &same).unwrap(), 1);
    assert_eq!(reseal(b.dir.path(), &same).unwrap(), 0);
    let e = b.open();
    b.sync(&e, &row(5, 1));
    let log = lock(&b.net.log);
    let (name, key) = log.last().unwrap().key.clone().unwrap();
    assert_eq!((name.as_str(), key.as_str()), ("X-Key", "secret"));
}

#[test]
fn sightings_say_the_same_as_the_objects() {
    let b = Bench::new(Mode::Online);
    let e = b.with_source();
    b.sync(&e, &row(10, 7));
    let q = Query {
        limit: usize::MAX,
        ..Query::default()
    };
    let (objects, _) = e.query("a", &q).unwrap();
    let mut seen = Vec::new();
    e.sightings("a", &q, &["nothing", "v"], |o| seen.push(o))
        .unwrap();
    assert_eq!(seen.len(), 10);
    for (o, s) in objects.iter().zip(&seen) {
        assert_eq!(
            (&o.id, &o.geometry, &o.names),
            (&s.id, &s.geometry, &s.names)
        );
        assert_eq!((o.observed, o.until), (s.observed, s.until));
        assert_eq!(s.numbers, [None, o.props["v"].as_f64()]);
    }
}
