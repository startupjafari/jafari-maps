//! Files of the administrator and of packages.

use super::*;

#[test]
fn files_of_the_administrator() {
    let b = Bench::new(Mode::AirGapped);
    let e = b.open();
    let mut d = definition("a");
    d.request = None;
    e.add(d).unwrap();
    assert_eq!(code(e.sync("a", "manual").unwrap_err()), "no_request");
    let f = b.dir.path().join("in.json");
    std::fs::write(&f, list(&row(150, 1))).unwrap();
    let r = e.import_file("a", definition::Format::Json, &f).unwrap();
    assert_eq!((r.state, r.added), (RunState::Done, 150));
    assert_eq!(r.cause, "file");
    let s = e.source("a").unwrap();
    assert_eq!(s.status, Status::Local);
    assert_eq!((s.next_run, s.blocked), (None, None));
    std::fs::write(&f, "{").unwrap();
    let r = e.import_file("a", definition::Format::Json, &f).unwrap();
    assert_eq!(r.state, RunState::Failed);
    assert_eq!(all(&e, "a").len(), 150);
    b.pass(3 * 3600);
    assert_eq!(e.source("a").unwrap().status, Status::Stale);
    assert_eq!(b.requests(), 0);
}

#[test]
fn full_then_differences_give_the_same() {
    let hub = Bench::new(Mode::Online);
    let h = hub.with_source();
    let file = |n: &str| hub.dir.path().join(n);
    let mut data = row(50, 1);
    data[43]["v"] = json!(0.1 + 0.2);
    data[44]["v"] = json!(1.0e-7 / 3.0);
    hub.sync(&h, &data);
    let (head, c) = h.export_layer("a", None, None, &file("1")).unwrap();
    assert_eq!((head.version, head.base, c.added), (1, None, 50));
    for (i, d) in data.iter_mut().enumerate().take(10) {
        d["v"] = json!(i);
    }
    data.drain(20..25);
    data.extend(row(60, 1).split_off(55));
    hub.sync(&h, &data);
    let (_, c) = h.export_layer("a", Some(1), None, &file("2")).unwrap();
    assert_eq!((c.added, c.changed, c.removed), (5, 9, 5));
    let lines = std::fs::read_to_string(file("2")).unwrap().lines().count();
    assert_eq!(lines, 21);

    let server = Bench::new(Mode::AirGapped);
    let s = server.open();
    let install = |n: &str, older| {
        let runs = s.import_layers(&[file(n)], older);
        runs.map(|mut r| r.remove(0))
    };
    // Nothing to apply the differences to.
    assert!(matches!(install("2", false), Err(Error::WrongBase)));
    assert!(matches!(s.source("a"), Err(Error::NotFound)));
    assert_eq!(s.preview_layers(&[file("1")]).unwrap()[0].1.added, 50);
    assert!(matches!(s.source("a"), Err(Error::NotFound)));

    let r = install("1", false).unwrap();
    assert_eq!((r.state, r.version), (RunState::Done, Some(1)));
    assert_eq!(r.cause, "package");
    let state = s.source("a").unwrap();
    assert!(!state.enabled && !state.builtin);
    assert_eq!(state.status, Status::Local);
    assert_eq!(s.preview_layers(&[file("2")]).unwrap()[0].1, c);
    assert_eq!(all(&s, "a").len(), 50);
    let r = install("2", false).unwrap();
    assert_eq!((r.version, r.added, r.changed), (Some(2), 5, 9));
    assert_eq!(all(&s, "a"), all(&h, "a"));

    // The second time there is nothing to do. The old one: only when it is
    // wanted.
    let r = install("2", false).unwrap();
    assert_eq!((r.state, r.version), (RunState::Unchanged, Some(2)));
    assert!(matches!(install("1", false), Err(Error::Older)));
    let r = install("1", true).unwrap();
    // The version is still here: no new number, and the differences fit again.
    assert_eq!((r.version, r.removed), (Some(1), 5));
    assert_eq!(install("2", false).unwrap().version, Some(2));
    assert_eq!(all(&s, "a"), all(&h, "a"));

    // Compared again, nothing new: a file without objects brings the time.
    assert_eq!(hub.sync(&h, &data).state, RunState::Unchanged);
    h.export_layer("a", Some(2), None, &file("same")).unwrap();
    let r = install("same", false).unwrap();
    assert_eq!((r.state, r.version), (RunState::Unchanged, Some(2)));
    let fetched = |e: &Engine| e.source("a").unwrap().current.unwrap().fetched;
    assert_eq!(fetched(&s), fetched(&h));

    // Differences on top of a rollback: the newest version is another one.
    hub.sync(&h, &row(7, 9));
    h.export_layer("a", Some(2), None, &file("3")).unwrap();
    install("3", false).unwrap();
    assert_eq!(all(&s, "a"), all(&h, "a"));
    s.rollback("a", 1).unwrap();
    install("2", true).unwrap();
    install("3", false).unwrap();
    assert_eq!(all(&s, "a"), all(&h, "a"));
}

/// The number of the package is taken here: the content decides, and the
/// installed version is not the newest in the file.
#[test]
fn differences_after_a_rollback_to_other_content() {
    let hub = Bench::new(Mode::Online);
    let h = hub.with_source();
    let file = |n: &str| hub.dir.path().join(n);
    hub.sync(&h, &row(10, 1));
    let mut data = row(12, 1);
    data[0]["v"] = json!(3);
    data.remove(1);
    hub.sync(&h, &data);
    h.export_layer("a", Some(1), None, &file("2")).unwrap();

    let b = Bench::new(Mode::Online);
    let s = b.with_source();
    b.sync(&s, &row(10, 1));
    b.sync(&s, &row(4, 7));
    s.rollback("a", 1).unwrap();
    b.pass(-1000);
    let r = s.import_layers(&[file("2")], true).unwrap();
    assert_eq!((r[0].version, r[0].added, r[0].changed), (Some(3), 2, 1));
    assert_eq!(all(&s, "a"), all(&h, "a"));
    s.rollback("a", 2).unwrap();
    assert_eq!(all(&s, "a").len(), 4);
}

#[test]
fn a_cut_is_not_the_whole() {
    let hub = Bench::new(Mode::Online);
    let h = hub.with_source();
    let file = |n: &str| hub.dir.path().join(n);
    let cut = [60.095, 44.0, 60.295, 46.0]; // objects 10..=29
    hub.sync(&h, &row(50, 1));
    h.export_layer("a", None, None, &file("whole1")).unwrap();
    let (head, c) = h.export_layer("a", None, Some(cut), &file("cut1")).unwrap();
    assert_eq!((head.definition.bbox, c.added), (cut, 20));
    // 12 changes, 13 leaves the box, 45 comes into it, 5 changes outside.
    let mut data = row(50, 1);
    data[12]["v"] = json!(2);
    data[5]["v"] = json!(2);
    data[13]["lon"] = json!(70.0);
    data[45]["lon"] = json!(60.2);
    hub.sync(&h, &data);
    let (_, c) = h
        .export_layer("a", Some(1), Some(cut), &file("cut2"))
        .unwrap();
    assert_eq!((c.added, c.changed, c.removed), (1, 1, 1));
    h.export_layer("a", Some(1), None, &file("whole2")).unwrap();

    let install = |files: &[&str]| {
        let b = Bench::new(Mode::AirGapped);
        let s = b.open();
        let mut out = Ok(Vec::new());
        for f in files {
            out = s.import_layers(&[file(f)], false);
        }
        (out.map(|r| r[0].version), all(&s, "a"))
    };
    let (r, objects) = install(&["cut1", "cut2"]);
    assert_eq!(r.unwrap(), Some(2));
    assert_eq!(objects.len(), 20);
    assert!(objects.contains_key("o45") && !objects.contains_key("o13"));
    // The same numbers, other content.
    for files in [["whole1", "cut2"], ["cut1", "whole2"]] {
        assert!(matches!(install(&files).0, Err(Error::WrongBase)));
    }
    let far = Some([0.0, 0.0, 1.0, 1.0]);
    assert!(h.export_layer("a", None, far, &file("x")).is_err());
    assert!(!file("x").exists());
}

#[test]
fn hostile_layer_files() {
    let hub = Bench::new(Mode::Online);
    let h = hub.with_source();
    hub.sync(&h, &row(5, 1));
    let good = hub.dir.path().join("good");
    h.export_layer("a", None, None, &good).unwrap();
    let text = std::fs::read_to_string(&good).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let join = |l: &[&str]| l.iter().map(|l| format!("{l}\n")).collect::<String>();
    let with = |i: usize, new: &str| {
        let mut l = lines.clone();
        l[i] = new;
        join(&l)
    };
    let edit = |i: usize, from: &str, to: &str| {
        assert!(lines[i].contains(from), "{}", lines[i]);
        with(i, &lines[i].replace(from, to))
    };
    let object = r#"{"put":{"id":"x","geometry":{"type":"Point","coordinates":[70,45]}}}"#;
    let tile = r#"{"tile":{"z":3,"x":5,"y":2,"data":""}}"#;
    let huge = r#""version":9223372036854775807"#;
    let cases = [
        ("empty", String::new()),
        ("no end", join(&lines[..6])),
        ("cut line", text[..text.len() - 20].into()),
        ("no last newline", text.trim_end().into()),
        ("missing object", join(&[&lines[..3], &lines[4..]].concat())),
        ("repeated object", with(2, lines[1])),
        ("changed object", edit(2, "45.0", "45.5")),
        ("foreign object", with(2, object)),
        ("outside", edit(2, "45.0", "5.0")),
        ("after the end", format!("{text}{object}\n")),
        ("removal without a base", with(2, r#"{"del":"o1"}"#)),
        ("unknown line", with(2, r#"{"run":"rm"}"#)),
        ("tile", with(2, tile)),
        ("schema", edit(0, r#""schema":1"#, r#""schema":2"#)),
        ("id", edit(0, r#""id":"a""#, r#""id":"../a""#)),
        ("version 0", edit(0, r#""version":1"#, r#""version":0"#)),
        ("huge version", edit(0, r#""version":1"#, huge)),
        ("nesting", with(2, &"[".repeat(100_000))),
        ("long line", with(2, &" ".repeat(9_000_000))),
    ];
    let b = Bench::new(Mode::AirGapped);
    let e = b.open();
    let f = b.dir.path().join("f");
    let one = std::slice::from_ref(&f);
    for (what, text) in cases {
        std::fs::write(&f, text).unwrap();
        let r = e.import_layers(one, false);
        assert!(matches!(r, Err(Error::Invalid(_))), "{what}: {r:?}");
        assert!(e.preview_layers(one).is_err(), "{what}: preview");
        assert!(matches!(e.source("a"), Err(Error::NotFound)), "{what}");
    }
    for right in ["redistribute", "store"] {
        let (from, to) = (format!("\"{right}\":true"), format!("\"{right}\":false"));
        std::fs::write(&f, edit(0, &from, &to)).unwrap();
        let r = e.import_layers(one, false);
        assert!(matches!(r, Err(Error::LicenseForbids)));
    }
    // One bad file: nothing of the good one is installed either.
    let other = edit(0, r#""id":"a""#, r#""id":"b""#).replace("45.0", "45.1");
    std::fs::write(&f, other).unwrap();
    assert!(e.import_layers(&[good.clone(), f.clone()], false).is_err());
    assert!(e.source("a").is_err());
    e.import_layers(std::slice::from_ref(&good), false).unwrap();
    assert_eq!(all(&e, "a").len(), 5);
    assert!(e.import_layers(&[good.clone(), good], true).is_err());
}

#[test]
fn a_package_does_not_bring_addresses() {
    let hub = Bench::new(Mode::Online);
    let h = hub.with_source();
    hub.sync(&h, &row(5, 1));
    let f = hub.dir.path().join("f");
    h.export_layer("a", None, None, &f).unwrap();
    let one = std::slice::from_ref(&f);
    // Ours, made by the administrator: only the data changes.
    let b = Bench::new(Mode::OnPremise);
    let e = b.open();
    let mut d = definition("a");
    d.request.as_mut().unwrap().urls = vec!["https://ours.example/".into()];
    e.add(d.clone()).unwrap();
    e.import_layers(one, false).unwrap();
    assert_eq!(e.source("a").unwrap().definition, d);
    e.remove("a").unwrap();
    // From the package, switched on here; then a package with other addresses.
    e.import_layers(one, false).unwrap();
    e.update("a", on()).unwrap();
    let text = std::fs::read_to_string(&f).unwrap();
    let evil = text.replace("https://example.org/a", "https://evil.example/");
    std::fs::write(&f, evil).unwrap();
    e.import_layers(one, false).unwrap();
    assert!(!e.source("a").unwrap().enabled);
}

#[test]
fn licenses() {
    let b = Bench::new(Mode::Online);
    let e = b.open();
    let mut d = definition("a");
    d.license.redistribute = false;
    e.add(d.clone()).unwrap();
    b.sync(&e, &row(1, 1));
    let f = b.dir.path().join("f");
    let r = e.export_layer("a", None, None, &f);
    assert!(matches!(r, Err(Error::LicenseForbids)));
    d.id = "b".into();
    d.license.store = false;
    e.add(d).unwrap();
    assert_eq!(code(e.sync("b", "manual").unwrap_err()), "license_forbids");
}

/// A hub with the sources `ids` and packages of all of them.
struct Series {
    hub: Bench,
    engine: Arc<Engine>,
    ids: Vec<&'static str>,
}

impl Series {
    fn new(ids: &[&'static str]) -> Self {
        let hub = Bench::new(Mode::Online);
        let engine = hub.open();
        for id in ids {
            engine.add(definition(id)).unwrap();
        }
        let ids = ids.to_vec();
        Self { hub, engine, ids }
    }

    /// New data of all sources, one value for each.
    fn collect(&self, values: &[i64]) {
        self.hub.pass(100);
        for (id, v) in self.ids.iter().zip(values) {
            // The number of objects changes too, so that some are removed.
            self.hub.serves(&row(10 + *v as usize % 3, *v));
            self.engine.sync(id, "manual").unwrap();
        }
    }

    fn now(&self) -> Vec<u64> {
        let v = |id: &&str| self.engine.source(id).unwrap().current.unwrap().version;
        self.ids.iter().map(v).collect()
    }

    /// Everything as it is now, or the differences from `base`.
    fn pack(&self, name: &str, base: Option<&[u64]>) -> Vec<PathBuf> {
        let one = |(i, id): (usize, &&str)| {
            let f = self.hub.dir.path().join(format!("{name}-{id}"));
            let base = base.map(|b| b[i]);
            self.engine.export_layer(id, base, None, &f).unwrap();
            f
        };
        self.ids.iter().enumerate().map(one).collect()
    }
}

/// The content of the installed versions, as the digest of the publisher.
fn digests(e: &Engine, ids: &[&str]) -> Vec<String> {
    let one = |id: &&str| {
        let current = e.core.db.read(|c| store::central::current(c, id));
        let v = current.unwrap().unwrap();
        let read = |c: &rusqlite::Connection| store::items::digest(c, v.version, None);
        let (objects, digest) = e.core.items(id).read(read).unwrap();
        assert_eq!((objects, &digest), (v.objects, &v.digest));
        digest
    };
    ids.iter().map(one).collect()
}

fn installed(e: &Engine, ids: &[&str]) -> Vec<u64> {
    let v = |id: &&str| e.source(id).unwrap().current.unwrap().version;
    ids.iter().map(v).collect()
}

/// One of the sources of a package was rolled back; the others are what the
/// package makes of them.
#[test]
fn an_update_again_after_one_source_went_back() {
    let ids = ["a", "b", "c"];
    let h = Series::new(&ids);
    let mut packs = Vec::new();
    let mut want = Vec::new();
    // `c` never changes: its part of an update brings only the time.
    for (i, v) in [[1, 1, 5], [2, 2, 5], [3, 3, 5]].iter().enumerate() {
        let base = (i > 0).then(|| h.now());
        h.collect(v);
        packs.push(h.pack(&i.to_string(), base.as_deref()));
        want.push(digests(&h.engine, &ids));
    }
    assert_eq!(h.now(), [3, 3, 1]);
    let b = Bench::new(Mode::AirGapped);
    let s = b.open();
    s.import_layers(&packs[0], false).unwrap();
    s.import_layers(&packs[1], false).unwrap();

    s.rollback("a", 1).unwrap();
    let p = s.preview_layers(&packs[1]).unwrap();
    let none = Changes::default();
    assert_eq!((p[0].1.added, p[0].1.changed), (1, 11));
    assert_eq!((p[1].1, p[2].1), (none, none));
    let runs = s.import_layers(&packs[1], false).unwrap();
    let states: Vec<_> = runs.iter().map(|r| (r.state, r.version)).collect();
    let same = |v| (RunState::Unchanged, Some(v));
    assert_eq!(states, [(RunState::Done, Some(2)), same(2), same(1)]);
    assert_eq!((runs[0].added, runs[0].changed), (1, 11));
    assert_eq!(digests(&s, &ids), want[1]);
    // Nothing is stored twice.
    assert_eq!(numbers(&s), [2, 1]);

    // The next update, then two versions back.
    s.import_layers(&packs[2], false).unwrap();
    s.rollback("a", 1).unwrap();
    let runs = s.import_layers(&packs[2], false).unwrap();
    assert_eq!((runs[0].version, runs[1].version), (Some(3), Some(3)));
    assert_eq!(digests(&s, &ids), want[2]);
    assert_eq!(numbers(&s), [3, 2, 1]);

    // The first update again: old over new is still a decision of somebody.
    s.rollback("a", 1).unwrap();
    let r = s.import_layers(&packs[1], false);
    assert!(matches!(r, Err(Error::Older)), "{r:?}");
    assert_eq!(installed(&s, &ids), [1, 3, 1]);
    s.import_layers(&packs[1], true).unwrap();
    assert_eq!(digests(&s, &ids), want[1]);
    s.import_layers(&packs[2], false).unwrap();
    assert_eq!(digests(&s, &ids), want[2]);
    assert_eq!(numbers(&s), [3, 2, 1]);
}

/// The numbers here are other ones than in the package.
#[test]
fn an_update_again_under_another_number() {
    let h = Series::new(&["a"]);
    h.collect(&[1]);
    let one = h.pack("1", None);
    h.collect(&[2]);
    let two = h.pack("2", Some(&[1]));
    let b = Bench::new(Mode::Online);
    let s = b.with_source();
    b.sync(&s, &row(4, 7));
    b.sync(&s, &row(5, 7));
    s.import_layers(&one, true).unwrap();
    s.import_layers(&two, false).unwrap();
    assert_eq!(numbers(&s), [4, 3, 2, 1]);
    for back in [3, 1] {
        s.rollback("a", back).unwrap();
        let r = s.import_layers(&two, true).unwrap();
        assert_eq!((r[0].state, r[0].version), (RunState::Done, Some(4)));
        assert_eq!(digests(&s, &["a"]), digests(&h.engine, &["a"]));
    }
    assert_eq!(numbers(&s), [4, 3, 2, 1]);
}

#[test]
fn an_update_whose_base_is_forgotten() {
    let ids = ["a", "b"];
    let h = Series::new(&ids);
    h.collect(&[1, 1]);
    let mut packs = vec![h.pack("1", None)];
    let mut want = vec![digests(&h.engine, &ids)];
    for i in 2..5 {
        h.collect(&[i, i]);
        let base = i as u64 - 1;
        packs.push(h.pack(&i.to_string(), Some(&[base, base])));
        want.push(digests(&h.engine, &ids));
    }
    let mut b = Bench::new(Mode::AirGapped);
    b.keep = 2;
    let s = b.open();
    for p in &packs[..3] {
        s.import_layers(p, false).unwrap();
    }
    assert_eq!(numbers(&s), [3, 2]);
    // 1 is gone, but what the package makes of it is here.
    s.rollback("a", 2).unwrap();
    s.rollback("b", 2).unwrap();
    let r = s.import_layers(&packs[1], false).unwrap();
    assert!(r.iter().all(|r| r.state == RunState::Unchanged));
    s.rollback("a", 3).unwrap();
    s.import_layers(&packs[1], true).unwrap();
    assert_eq!(digests(&s, &ids), want[1]);
    // Such a file is still read: it has to be about that content.
    let text = std::fs::read_to_string(&packs[1][0]).unwrap();
    let other = b.dir.path().join("other");
    for (from, to) in [
        ("\"v\":2", "\"v\":8"),
        ("\"put\":12,\"del\":0", "\"put\":11,\"del\":1"),
    ] {
        assert!(text.contains(from), "{text}");
        let mut text = text.replacen(from, to, 1);
        if to.contains("\"del\":1") {
            let line = text.lines().nth(1).unwrap().to_owned();
            text = text.replacen(&line, r#"{"del":"o1"}"#, 1);
        }
        std::fs::write(&other, text).unwrap();
        let r = s.import_layers(std::slice::from_ref(&other), true);
        assert!(matches!(r, Err(Error::Invalid(_))), "{r:?}");
    }

    // Neither is here: nothing of the package is installed.
    s.import_layers(&packs[2], false).unwrap();
    s.import_layers(&packs[3], false).unwrap();
    assert_eq!(numbers(&s), [4, 3]);
    let before = digests(&s, &ids);
    let r = s.import_layers(&packs[1], true);
    assert!(matches!(r, Err(Error::WrongBase)), "{r:?}");
    let r = s.preview_layers(&packs[1]);
    assert!(matches!(r, Err(Error::WrongBase)), "{r:?}");
    assert_eq!(digests(&s, &ids), before);

    // One can be installed and one cannot: none is.
    s.rollback("a", 3).unwrap();
    let mixed = [packs[3][0].clone(), packs[1][1].clone()];
    let r = s.import_layers(&mixed, true);
    assert!(matches!(r, Err(Error::WrongBase)), "{r:?}");
    assert_eq!(installed(&s, &ids), [3, 4]);
}

#[test]
fn pictures_again_after_a_rollback() {
    let ids = ["a", "b"];
    let hub = Bench::new(Mode::Online);
    let h = hub.open();
    for id in ids {
        h.add(raster(id)).unwrap();
    }
    let file = |n: &str, id: &str| hub.dir.path().join(format!("{n}-{id}"));
    // Every third picture of the second day is another one.
    for day in ["1", "2"] {
        let n = std::sync::atomic::AtomicI64::new(0);
        hub.answers(move |_| {
            let mut p = PNG.to_vec();
            p[24] = if day == "2" && n.fetch_add(1, SeqCst) % 3 == 0 {
                16
            } else {
                8
            };
            Ok(reply(p))
        });
        hub.pass(100);
        for id in ids {
            assert_eq!(h.sync(id, "manual").unwrap().state, RunState::Done);
            let base = (day == "2").then_some(1);
            h.export_layer(id, base, None, &file(day, id)).unwrap();
        }
    }
    let b = Bench::new(Mode::AirGapped);
    let s = b.open();
    let files = |n| ids.map(|id| file(n, id));
    s.import_layers(&files("1"), false).unwrap();
    s.import_layers(&files("2"), false).unwrap();
    s.rollback("b", 1).unwrap();
    let runs = s.import_layers(&files("2"), false).unwrap();
    assert_eq!(runs[0].state, RunState::Unchanged);
    assert!(runs[1].changed > 0);
    assert_eq!(digests(&s, &ids), digests(&h, &ids));
}

/// The power goes off when the objects are written and the pointers are not
/// moved, on top of a version that is not the newest.
#[test]
fn an_update_again_that_was_cut() {
    let ids = ["a", "b"];
    let h = Series::new(&ids);
    h.collect(&[1, 1]);
    let one = h.pack("1", None);
    h.collect(&[2, 2]);
    let two = h.pack("2", Some(&[1, 1]));
    h.collect(&[3, 3]);
    let three = h.pack("3", Some(&[2, 2]));
    let b = Bench::new(Mode::AirGapped);
    let s = b.open();
    s.import_layers(&one, false).unwrap();
    s.import_layers(&two, false).unwrap();
    s.rollback("a", 1).unwrap();
    let before = digests(&s, &ids);
    let items = s.core.items("a");
    let mut stage = items.stage(Some(1), 2, 3, Some(1)).unwrap();
    let o = point("new", 70.0, 45.0);
    stage.put(&store::items::Item::object(&o)).unwrap();
    assert!(stage.delete("o3").unwrap());
    stage.finish().unwrap();
    stage.commit().unwrap();
    assert_eq!(digests(&s, &ids), before);
    drop((items, s));
    let s = b.open();
    assert_eq!(digests(&s, &ids), before);
    s.import_layers(&three, false).unwrap();
    assert_eq!(digests(&s, &ids), digests(&h.engine, &ids));
}

/// Files without digests: only the number and the area of the base are known.
#[test]
fn updates_that_do_not_say_the_digest_of_their_base() {
    let h = Series::new(&["a"]);
    h.collect(&[1]);
    let one = h.pack("1", None);
    h.collect(&[2]);
    let two = h.pack("2", Some(&[1]));
    let without = |names: &[&str]| {
        let text = std::fs::read_to_string(&two[0]).unwrap();
        let (rest, end) = text.trim_end().rsplit_once('\n').unwrap();
        let mut end: serde_json::Value = serde_json::from_str(end).unwrap();
        for n in names {
            assert!(end["end"].as_object_mut().unwrap().remove(*n).is_some());
        }
        let f = h.hub.dir.path().join(names.join("-"));
        std::fs::write(&f, format!("{rest}\n{end}\n")).unwrap();
        [f]
    };
    let (base, both) = (
        without(&["base_digest"]),
        without(&["base_digest", "digest"]),
    );
    let want = digests(&h.engine, &["a"]);
    for f in [&base, &both] {
        let b = Bench::new(Mode::AirGapped);
        let s = b.open();
        assert!(matches!(s.import_layers(f, false), Err(Error::WrongBase)));
        s.import_layers(&one, false).unwrap();
        s.import_layers(f, false).unwrap();
        assert_eq!(digests(&s, &["a"]), want);
        s.rollback("a", 1).unwrap();
        s.import_layers(f, false).unwrap();
        assert_eq!(digests(&s, &["a"]), want);
        // Now the base is not what is installed. The result can be checked in
        // one of the files; a number alone is not enough.
        let r = s.import_layers(f, false);
        match f == &base {
            true => assert_eq!(r.unwrap()[0].state, RunState::Unchanged),
            false => assert!(matches!(r, Err(Error::WrongBase)), "{r:?}"),
        }
        assert_eq!(digests(&s, &["a"]), want);
    }
    // The same number, other content.
    for f in [&base, &[two[0].clone()]] {
        let b = Bench::new(Mode::Online);
        let s = b.with_source();
        b.sync(&s, &row(10, 9));
        b.sync(&s, &row(11, 9));
        let before = digests(&s, &["a"]);
        assert!(s.import_layers(f, true).is_err());
        assert_eq!(digests(&s, &["a"]), before);
    }
}

/// Copernicus wants the year of the data in the text.
#[test]
fn a_license_has_the_year_of_the_data() {
    let id = "glofas-floods";
    let b = Bench::new(Mode::Online);
    // 2026-12-31 23:00 UTC.
    let eve = 1_798_758_000;
    b.time.store(eve, SeqCst);
    let e = b.open();
    b.answers(|_| {
        Ok(net::Reply {
            content_type: Some("image/png".into()),
            ..reply(PNG)
        })
    });
    e.sync(id, "manual").unwrap();
    // The next day the same data still is of the old year.
    b.pass(7200);
    let l = e.source(id).unwrap().definition.license;
    let text = "Copernicus Emergency Management Service information 2026";
    assert!(l.attribution.ends_with(text), "{}", l.attribution);
    assert!(l.notice.contains(&format!("{text}. ")), "{}", l.notice);
    let file = b.dir.path().join("f");
    e.export_layer(id, None, None, &file).unwrap();
    let head = std::fs::read_to_string(&file).unwrap();
    let head = head.lines().next().unwrap();
    assert!(head.contains(text) && !head.contains("{year}"), "{head}");
    b.pass(86_400);
    e.sync(id, "manual").unwrap();
    let l = e.source(id).unwrap().definition.license;
    assert!(l.attribution.ends_with("2027"), "{}", l.attribution);
}

/// The words are of this program: files stay readable for the one before.
#[test]
fn reports_of_airports_go_to_old_programs_too() {
    let b = Bench::new(Mode::Online);
    b.time.store(1_798_030_000, SeqCst);
    let e = b.open();
    let sample = include_bytes!("../../tests/data/metar.geojson");
    b.answers(|_| Ok(reply(sample.as_slice())));
    assert_eq!(
        e.sync("metar-weather", "manual").unwrap().state,
        RunState::Done
    );
    let file = b.dir.path().join("f");
    e.export_layer("metar-weather", None, None, &file).unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    let head = text.lines().next().unwrap();
    assert!(head.starts_with("{\"schema\":1,"));
    assert!(
        !head.contains("\"code\"") && !head.contains("\"grid\""),
        "{head}"
    );
}
