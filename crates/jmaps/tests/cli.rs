//! The program as people run it.

use std::io::Read;
use std::net::TcpListener;
use std::path::Path;
use std::process::{Command, Output};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

/// In English and without the settings of who runs the tests.
fn command(dir: &Path, args: &[&str]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_jmaps"));
    for (k, _) in std::env::vars() {
        if k.starts_with("JMAPS_") || k.starts_with("LC_") || k == "LANG" {
            c.env_remove(k);
        }
    }
    c.current_dir(dir).args(args);
    c
}

fn jmaps(dir: &Path, args: &[&str]) -> Output {
    command(dir, args).output().unwrap()
}

fn ok(dir: &Path, args: &[&str]) -> String {
    let o = jmaps(dir, args);
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "{args:?}: {err}");
    String::from_utf8(o.stdout).unwrap()
}

fn fails(dir: &Path, args: &[&str]) -> String {
    let o = jmaps(dir, args);
    assert!(!o.status.success(), "{args:?} succeeded");
    String::from_utf8(o.stderr).unwrap()
}

/// Compose files and unit files have variables without a value.
#[test]
fn an_empty_variable_is_one_that_is_not_set() {
    use std::io::{BufRead, BufReader};
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("data/datasets")).unwrap();
    let args = [
        "--data",
        "data",
        "serve",
        "--state-dir",
        "state",
        "--listen",
        "127.0.0.1:0",
    ];
    let mut c = command(dir.path(), &args);
    for v in [
        "TLS_CERT",
        "TLS_KEY",
        "LDAP_CONFIG",
        "PRIVATE",
        "MANAGE_DATA",
        "MODE",
        "WEB",
        "PUBLIC_URL",
        "TRUSTED_PROXIES",
        "INTERNAL_NET",
        "INTERNAL_CA",
        "GATEWAY",
        "CONTACT",
        "UPDATES_URL",
        "NO_SOURCES",
        "METRICS_TOKEN",
        "LOG",
        "LOG_JSON",
        "LANG",
    ] {
        c.env(format!("JMAPS_{v}"), "");
    }
    let mut child = c.stderr(std::process::Stdio::piped()).spawn().unwrap();
    let lines = BufReader::new(child.stderr.take().unwrap()).lines();
    let mut seen = Vec::new();
    let started = lines.map_while(Result::ok).any(|l| {
        seen.push(l);
        seen.last().unwrap().contains("listening")
    });
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(started, "{seen:#?}");
}

#[test]
fn three_languages_and_the_same_codes() {
    let dir = tempfile::tempdir().unwrap();
    let run = |env: &[(&str, &str)], args: &[&str]| {
        let o = command(dir.path(), args)
            .envs(env.iter().copied())
            .output()
            .unwrap();
        let text = |b| String::from_utf8(b).unwrap();
        (text(o.stdout), text(o.stderr))
    };
    std::fs::write(dir.path().join("x.jmp"), b"not a package").unwrap();
    let inspect = ["package", "inspect", "x.jmp"];
    let mut codes = Vec::new();
    for (env, word) in [
        (&[("LANG", "kk_KZ.UTF-8")][..], "Қате: "),
        (&[("LANG", "ru_RU.UTF-8")], "Ошибка: "),
        (&[("LANG", "de_DE.UTF-8")], "Error: "),
        (&[], "Error: "),
        // The nearer to the program, the stronger.
        (
            &[("LANG", "ru_RU.UTF-8"), ("LC_ALL", "kk_KZ.UTF-8")],
            "Қате: ",
        ),
        (&[("LANG", "ru_RU.UTF-8"), ("JMAPS_LANG", "en")], "Error: "),
    ] {
        let (out, err) = run(env, &inspect);
        assert!(out.is_empty() && err.starts_with(word), "{env:?}: {err}");
        let code = err.trim().rsplit_once('[').expect("a code").1.to_owned();
        codes.push(code);
    }
    assert!(codes.iter().all(|c| *c == codes[0]), "{codes:?}");
    let (_, err) = run(
        &[("JMAPS_LANG", "kk")],
        &["--lang", "ru", "package", "inspect", "x.jmp"],
    );
    assert!(err.starts_with("Ошибка: "), "{err}");

    let (help, _) = run(&[("JMAPS_LANG", "ru")], &["package", "install", "--help"]);
    assert!(
        help.contains("Использование: jmaps package install"),
        "{help}"
    );
    let (help, _) = run(&[("JMAPS_LANG", "kk")], &["help", "package"]);
    assert!(
        help.contains("Командалар:") && !help.contains("Commands"),
        "{help}"
    );
    let (_, err) = run(&[("JMAPS_LANG", "ru")], &["pakage"]);
    assert!(err.starts_with("ошибка: нет команды «pakage»"), "{err}");

    let path = dir.path();
    dataset(path, "1", b"tiles");
    ok(path, &["package", "keygen", "--name", "Отдел карт", "k"]);
    ok(
        path,
        &[
            "package",
            "create",
            "kazakhstan",
            "--version",
            "1",
            "--key",
            "k",
            "--out",
            "a.jmp",
        ],
    );
    let json = |lang| {
        run(
            &[("JMAPS_LANG", lang)],
            &["package", "inspect", "a.jmp", "--json"],
        )
        .0
    };
    assert!(json("en").starts_with('{') && json("en") == json("ru") && json("ru") == json("kk"));
}

/// The token goes in on the standard input and is nowhere to be read.
#[test]
fn a_token_for_updates_is_kept_encrypted() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let state = |more: &[&str], input: &str| {
        let args = [&["state"], more, &["--state-dir", "state"]].concat();
        let mut c = command(dir.path(), &args);
        c.stdin(std::process::Stdio::piped());
        let pipe = std::process::Stdio::piped;
        let mut child = c.stdout(pipe()).stderr(pipe()).spawn().unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        let o = child.wait_with_output().unwrap();
        (o.status.success(), String::from_utf8(o.stderr).unwrap())
    };
    let (ok, err) = state(&["create-org", "Office", "owner"], "long enough password");
    assert!(ok, "{err}");
    let set = ["updates-token", "--updates-url", "https://hub.example"];
    let (ok, err) = state(&set, "jmh_secret-of-the-hub\n");
    assert!(ok, "{err}");
    let (ok, err) = state(&set, "two words");
    assert!(!ok && !err.contains("two words"), "{err}");
    let mut files = 0;
    for f in std::fs::read_dir(dir.path().join("state")).unwrap() {
        let f = f.unwrap().path();
        if f.is_file() {
            let bytes = std::fs::read(&f).unwrap();
            assert!(!bytes.windows(10).any(|w| w == b"jmh_secret"), "{f:?}");
            files += 1;
        }
    }
    assert!(files > 0);
    let (ok, err) = state(&[&set[..], &["--remove"]].concat(), "");
    assert!(ok, "{err}");
}

/// Every way out leads to our listener: it counts the attempts.
#[test]
fn fetch_opens_no_connection_when_air_gapped() {
    let dir = tempfile::tempdir().unwrap();
    let proxy = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", proxy.local_addr().unwrap());
    let count = Arc::new(AtomicUsize::new(0));
    let seen = count.clone();
    std::thread::spawn(move || {
        for s in proxy.incoming().flatten() {
            seen.fetch_add(1, SeqCst);
            let mut s = s;
            let _ = s.read(&mut [0; 1024]);
        }
    });
    let fetch = |mode: &str, more: &[&str]| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_jmaps"));
        for v in ["http_proxy", "https_proxy", "all_proxy"] {
            c.env(v, &address).env(v.to_uppercase(), &address);
        }
        c.env_remove("no_proxy").env_remove("NO_PROXY");
        c.current_dir(dir.path())
            .env("JMAPS_MODE", mode)
            .args(["fetch", "kazakhstan"])
            .args(more);
        c
    };
    for more in [&[][..], &["--terrain"], &["--confirm-mb", "100000"]] {
        let o = fetch("air-gapped", more).output().unwrap();
        let e = String::from_utf8(o.stderr).unwrap();
        assert!(!o.status.success() && e.contains("air-gapped"), "{e}");
    }
    assert_eq!(count.load(SeqCst), 0);
    assert!(std::fs::read_dir(dir.path()).unwrap().next().is_none());
    // The listener does notice an attempt: otherwise zero means nothing.
    let mut child = fetch("online", &[]).spawn().unwrap();
    let started = std::time::Instant::now();
    while count.load(SeqCst) == 0 && started.elapsed().as_secs() < 30 {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(count.load(SeqCst) > 0);
    assert!(fails(dir.path(), &["--mode", "offline", "list"]).contains("air-gapped"));
}

#[test]
fn a_map_is_brought_under_its_own_name() {
    let dir = tempfile::tempdir().unwrap();
    let put = |name: &str, bytes: &[u8]| {
        let p = dir.path().join(name);
        std::fs::write(&p, bytes).unwrap();
        p.to_str().unwrap().to_owned()
    };
    let map = geosource::pbf::header(&geosource::pbf::Header::default()).unwrap();
    let import = ["import", "malta", "--source", "osm", "--version", "261214"];
    let latest = put("malta-latest.osm.pbf", &map);
    let e = fails(dir.path(), &[&import[..], &[&latest]].concat());
    assert!(e.contains("malta-261214.osm.pbf"), "{e}");
    let named = put("malta-261214.osm.pbf", b"not a map");
    fails(dir.path(), &[&import[..], &[&named]].concat());
    put("malta-261214.osm.pbf", &map);
    ok(dir.path(), &[&import[..], &[&named]].concat());
    let there = "data/sources/osm/malta/261214/malta-261214.osm.pbf";
    assert!(dir.path().join(there).is_file());
}

fn dataset(dir: &Path, version: &str, tiles: &[u8]) {
    let d = dir.join("data/datasets/kazakhstan").join(version);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("tiles.jgf"), tiles).unwrap();
    let mut m: geobuild::manifest::Manifest = serde_json::from_value(serde_json::json!({
        "schema": 1, "id": "kazakhstan", "version": version, "names": {},
        "bbox": [46.4, 40.5, 87.3, 55.5], "min_zoom": 0, "max_zoom": 14,
        "created": "2026-12-22T00:00:00Z",
        "sources": [{"id": "osm", "version": "261221", "license": "ODbL-1.0",
            "attribution": "© OpenStreetMap contributors",
            "url": "https://www.openstreetmap.org/copyright"}],
    }))
    .unwrap();
    geobuild::manifest::add_files(&mut m, &d, &["tiles.jgf"]).unwrap();
    geobuild::manifest::write(&d, &m).unwrap();
}

#[test]
fn packages_travel_between_servers() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("a"), dir.path().join("b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let tiles: Vec<u8> = (0..200_000u32)
        .flat_map(|i| i.wrapping_mul(i).to_le_bytes())
        .collect();
    dataset(&a, "1", &tiles);
    dataset(&a, "2", &[&tiles[..], b"new"].concat());
    let made = ok(
        &a,
        &["package", "keygen", "--name", "Отдел карт", "office.key"],
    );
    let print = made.lines().last().unwrap().split(' ').next_back().unwrap();
    let make = |more: &[&str]| {
        ok(
            &a,
            &[
                &["package", "create", "kazakhstan", "--key", "office.key"],
                more,
            ]
            .concat(),
        )
    };
    make(&["--version", "1", "--out", "../b/1.jmp"]);
    make(&["--version", "2", "--base", "1", "--out", "../b/2.jmp"]);

    assert!(ok(&b, &["package", "inspect", "1.jmp"]).contains("UNKNOWN"));
    let e = fails(&b, &["package", "install", "1.jmp"]);
    assert!(e.contains(print) && !b.join("data").exists(), "{e}");
    assert!(ok(&b, &["package", "trust", "../a/office.key.pub"]).contains(print));
    assert!(ok(&b, &["package", "inspect", "1.jmp"]).contains("signed by Отдел карт"));

    let e = fails(&b, &["package", "install", "2.jmp"]);
    assert!(e.contains("not installed"), "{e}");
    ok(
        &b,
        &[
            "--mode",
            "air-gapped",
            "package",
            "install",
            "--activate",
            "1.jmp",
        ],
    );
    ok(&b, &["package", "install", "2.jmp"]);
    let current = || std::fs::read_to_string(b.join("data/datasets/kazakhstan/current")).unwrap();
    assert_eq!(current().trim(), "1");
    ok(&b, &["use", "kazakhstan", "2"]);
    assert_eq!(current().trim(), "2");
    ok(&b, &["verify", "kazakhstan"]);

    std::fs::write(b.join("sums"), "text").unwrap();
    ok(&b, &["package", "sign", "--key", "../a/office.key", "sums"]);
    assert!(ok(&b, &["package", "verify-signature", "sums"]).contains("Отдел карт"));
    std::fs::write(b.join("sums"), "Text").unwrap();
    fails(&b, &["package", "verify-signature", "sums"]);
    ok(&b, &["package", "trust", "--remove", "Отдел карт"]);
    fails(&b, &["package", "install", "2.jmp"]);
}

/// A day of changes as the source publishes them; `xml` goes into `modify`.
fn day_of_changes(dir: &Path, number: i64, xml: &str) {
    use std::io::Write;
    use std::process::Stdio;
    let dir = dir.join("000/005");
    std::fs::create_dir_all(&dir).unwrap();
    let mut gzip = Command::new("gzip")
        .arg("-c")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let text = format!("<osmChange version=\"0.6\"><modify>{xml}</modify></osmChange>");
    let mut to = gzip.stdin.take().unwrap();
    to.write_all(text.as_bytes()).unwrap();
    drop(to);
    let packed = gzip.wait_with_output().unwrap().stdout;
    let name = format!("{:03}", number % 1000);
    std::fs::write(dir.join(format!("{name}.osc.gz")), packed).unwrap();
    let day = 14 + number - 5206;
    let state = format!("sequenceNumber={number}\ntimestamp=2026-12-{day}T00\\:00\\:00Z\n");
    std::fs::write(dir.join(format!("{name}.state.txt")), state).unwrap();
}

#[test]
fn daily_changes_make_a_new_extract_without_a_connection() {
    use geosource::pbf::{BlockWriter, Header, PbfFile, Want, header};
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let head = Header {
        // One o'clock on 14.12.2026.
        replication_timestamp: Some(1_797_210_001),
        ..Header::default()
    };
    let mut map = header(&head).unwrap();
    let mut w = BlockWriter::default();
    for id in 1..=9 {
        let at = geocore::Coord::from_degrees(14.40 + id as f64 / 1000.0, 35.90);
        w.node(id, at, [("name", "x")].into_iter());
    }
    map.extend(w.finish().unwrap());
    std::fs::write(d.join("malta-261214.osm.pbf"), &map).unwrap();
    let import = ["import", "malta", "--source", "osm", "--version", "261214"];
    ok(d, &[&import[..], &["malta-261214.osm.pbf"]].concat());

    let update = |more: &[&str]| {
        let base = ["--mode", "air-gapped", "osm", "update", "malta"];
        jmaps(
            d,
            &[&base[..], &["--no-build", "--from", "days"], more].concat(),
        )
    };
    let failed = |word: &str| {
        let o = update(&[]);
        let e = String::from_utf8(o.stderr).unwrap();
        assert!(!o.status.success() && e.contains(word), "{e}");
    };
    let days = d.join("days");
    std::fs::create_dir(&days).unwrap();
    failed("no changes in days");
    let node =
        |id: i64, lon: f64| format!("<node id=\"{id}\" version=\"2\" lat=\"35.9\" lon=\"{lon}\"/>");
    day_of_changes(&days, 5206, &node(1, 14.5));
    // In Malta; far away; moved out of it.
    let mixed = node(20, 14.41) + &node(21, 90.0) + &node(3, 0.0);
    day_of_changes(&days, 5207, &mixed);
    day_of_changes(&days, 5209, &node(4, 14.42));
    let sources = d.join("data/sources/osm/malta");
    let versions = || {
        let list = std::fs::read_dir(&sources).unwrap();
        let name = |e: std::io::Result<std::fs::DirEntry>| e.unwrap().file_name();
        let mut v: Vec<_> = list.map(|e| name(e).into_string().unwrap()).collect();
        v.sort();
        v
    };
    failed("number 5208 (000/005/208) are missing");
    assert_eq!(versions(), [".update.lock", "261214"]);
    day_of_changes(&days, 5208, "<node id=\"5\"");
    failed("broken changes");
    // What a stopped run leaves is not taken for an extract.
    assert_eq!(versions(), [".update", ".update.lock", "261214"]);
    day_of_changes(&days, 5208, &node(4, 14.43));

    let o = update(&[]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(versions(), [".update.lock", "261214", "261217"]);
    let new = sources.join("261217/malta-261217.osm.pbf");
    let f = PbfFile::open(&new).unwrap();
    assert_eq!(f.header.replication_sequence, Some(5209));
    let mut nodes = Vec::new();
    f.for_each_ordered(Want::NODES, |b| {
        nodes.extend(b.nodes.iter().map(|n| (n.id, n.coord.lon)));
        Ok(())
    })
    .unwrap();
    let ids: Vec<i64> = nodes.iter().map(|n| n.0).collect();
    assert_eq!(ids, [1, 2, 4, 5, 6, 7, 8, 9, 20]);
    // Number 5206 was in the extract already; the last state wins.
    assert_eq!((nodes[0].1, nodes[2].1), (144_010_000, 144_200_000));

    // Once more: nothing new. The next day goes on from the number.
    let bytes = std::fs::read(&new).unwrap();
    let o = update(&[]);
    assert!(String::from_utf8_lossy(&o.stdout).contains("no new changes"));
    assert_eq!(std::fs::read(&new).unwrap(), bytes);
    day_of_changes(&days, 5210, "");
    std::fs::remove_file(days.join("000/005/207.state.txt")).unwrap();
    assert!(update(&[]).status.success());
    assert!(sources.join("261218/malta-261218.osm.pbf").is_file());

    let e = fails(d, &["--mode", "air-gapped", "osm", "update", "malta"]);
    assert!(e.contains("air-gapped"), "{e}");
}

/// Finished heights are taken by another version, and a failure leaves nothing.
#[test]
fn heights_of_another_dataset_are_connected() {
    use geobuild::manifest::{Manifest, add_files, read, write};
    let dir = tempfile::tempdir().unwrap();
    let make = |path: &str, id: &str, version: &str, heights: Option<&[u8]>| {
        let d = dir.path().join(path);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("tiles.jgf"), version).unwrap();
        let mut sources = vec![serde_json::json!({"id": "osm", "version": version,
            "license": "ODbL-1.0", "attribution": "©", "url": "https://example.org"})];
        let mut files = vec!["tiles.jgf"];
        if let Some(h) = heights {
            std::fs::write(d.join("terrain.jgf"), h).unwrap();
            files.push("terrain.jgf");
            sources.push(
                serde_json::json!({"id": "copernicus-dem", "version": "220509",
                "license": "LicenseRef-Copernicus-WorldDEM-30", "attribution": "©", "url": "https://example.org"}),
            );
        }
        let mut m: Manifest = serde_json::from_value(serde_json::json!({
            "schema": 1, "id": id, "version": version, "names": {}, "bbox": [0, 0, 1, 1],
            "min_zoom": 0, "max_zoom": 1, "created": "2026-12-14T00:00:00Z", "sources": sources,
        }))
        .unwrap();
        add_files(&mut m, &d, &files).unwrap();
        write(&d, &m).unwrap();
        d
    };
    let region = dir.path().join("data/datasets/malta");
    make("data/datasets/malta/1", "malta", "1", None);
    std::fs::write(region.join("current"), "1\n").unwrap();
    let there = || {
        let list = std::fs::read_dir(&region).unwrap();
        let mut v: Vec<_> = list.map(|e| e.unwrap().file_name()).collect();
        v.sort();
        v
    };
    let before = there();
    let bad = |from: &str, word: &str| {
        let e = fails(
            dir.path(),
            &["terrain", "malta", "--as", "2", "--from", from],
        );
        assert!(e.contains(word), "{e}");
        assert_eq!(there(), before, "{word}");
    };
    make("other", "gozo", "1", Some(b"heights"));
    bad("other", "the heights of gozo");
    make("flat", "malta", "7", None);
    bad("flat", "no terrain.jgf");
    let good = make("good", "malta", "7", Some(b"heights"));
    std::fs::write(good.join("terrain.jgf"), b"heightz").unwrap();
    bad("good", "differs from its manifest");
    let e = fails(dir.path(), &["terrain", "malta", "--as", "2"]);
    assert!(e.contains("no other version with heights"), "{e}");
    assert_eq!(there(), before);
    for name in ["../2", ".."] {
        fails(
            dir.path(),
            &["terrain", "malta", "--as", name, "--from", "good"],
        );
        assert_eq!(there(), before);
    }

    std::fs::write(good.join("terrain.jgf"), b"heights").unwrap();
    // What a break left is not in the way.
    std::fs::create_dir(region.join(".2.new")).unwrap();
    ok(
        dir.path(),
        &["terrain", "malta", "--as", "2", "--from", "good"],
    );
    let (old, new) = (region.join("1"), region.join("2"));
    assert!(!region.join(".2.new").exists());
    assert_eq!(std::fs::read(new.join("terrain.jgf")).unwrap(), b"heights");
    let (a, b) = (read(&old).unwrap(), read(&new).unwrap());
    assert!(a.heights().is_none() && b.heights().unwrap().version == "220509");
    assert_eq!((&b.version[..], b.files.len()), ("2", 2));
    assert_eq!(a.files["tiles.jgf"].blake3, b.files["tiles.jgf"].blake3);
    let e = fails(
        dir.path(),
        &["terrain", "malta", "--as", "2", "--from", "good"],
    );
    assert!(e.contains("2"), "{e}");
    // Into the version itself, from the one just made.
    ok(dir.path(), &["terrain", "malta"]);
    assert!(read(&old).unwrap().heights().is_some());
}
