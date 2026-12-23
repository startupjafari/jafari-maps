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

    // The second time it does not fit. The old one: only when it is wanted.
    assert!(matches!(install("2", false), Err(Error::WrongBase)));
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
