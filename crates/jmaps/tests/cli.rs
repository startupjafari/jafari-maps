//! The program as people run it.

use std::io::Read;
use std::net::TcpListener;
use std::path::Path;
use std::process::{Command, Output};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

fn jmaps(dir: &Path, args: &[&str]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_jmaps"));
    for (k, _) in std::env::vars() {
        if k.starts_with("JMAPS_") {
            c.env_remove(k);
        }
    }
    c.current_dir(dir).args(args).output().unwrap()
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
