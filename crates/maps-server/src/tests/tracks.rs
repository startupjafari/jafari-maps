//! Positions of invented devices.

use super::content::captured_logs;
use super::*;
use crate::store::now;

fn at(ago: i64) -> String {
    crate::api::time(now() - ago)
}

fn point(ago: i64, lon: f64) -> Value {
    json!({"at": at(ago), "position": [lon, 43.0], "speed": 10.5, "heading": 90, "battery": 80})
}

async fn on(c: &mut Client) {
    let r = c
        .json("PATCH", "/api/v1/tracks/settings", json!({"enabled": true}))
        .await;
    assert_eq!(r.status, 200, "{r:?}");
}

async fn send(c: &mut Client, device: &str, points: Vec<Value>) -> Reply {
    let body = json!({"device": device, "points": points});
    c.post("/api/v1/tracks/points", body).await
}

/// An administrator lets everybody in the organization see the device.
async fn open(c: &mut Client, device: &str) {
    let path = format!("/api/v1/tracks/devices/{device}");
    let access = json!({"access": {"role": "viewer", "users": null}});
    assert_eq!(c.json("PATCH", &path, access).await.status, 200);
}

fn devices(r: &Reply) -> Vec<String> {
    let v = r.json();
    let list = v.get("devices").unwrap_or(&v).as_array().unwrap().clone();
    let id = |d: &Value| d["id"].as_str().unwrap().to_owned();
    list.iter().map(id).collect()
}

const LATEST: &str = "/api/v1/tracks/latest";

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_collected_until_it_is_turned_on() {
    let s = TestServer::new().await;
    let mut owner = s.org("owner").await;
    let mut key = s.key(&mut owner, json!({"scopes": ["tracks:write"]})).await;
    let set = owner.get("/api/v1/tracks/settings").await.json();
    assert_eq!(set, json!({"enabled": false, "days": 30, "most_days": 365}));
    let r = send(&mut key, "test-1", vec![point(1, 76.0)]).await;
    assert_eq!((r.status, r.code().as_str()), (409, "disabled"));
    assert_eq!(owner.get(LATEST).await.code(), "disabled");
    assert_eq!(
        owner
            .get("/api/v1/tracks/test-1?from=2026-01-01T00:00:00Z")
            .await
            .status,
        409
    );
    assert!(!s.config.tracks().exists(), "not even a file");
    assert_eq!(owner.get("/api/v1/tracks/devices").await.json(), json!([]));

    let mut editor = s.user(&mut owner, "editor", "editor").await;
    let body = json!({"enabled": true});
    let r = editor.json("PATCH", "/api/v1/tracks/settings", body).await;
    assert_eq!(r.status, 403, "an administrator decides");
    for days in [0, 366] {
        let r = owner
            .json("PATCH", "/api/v1/tracks/settings", json!({"days": days}))
            .await;
        assert_eq!(r.status, 400);
    }
    on(&mut owner).await;
    assert_eq!(
        send(&mut key, "test-1", vec![point(1, 76.0)]).await.status,
        200
    );
    let mode = std::fs::metadata(s.config.tracks()).unwrap().permissions();
    assert_eq!(
        std::os::unix::fs::PermissionsExt::mode(&mode) & 0o777,
        0o600
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn points_become_a_track() {
    let s = TestServer::new().await;
    let mut owner = s.org("owner").await;
    on(&mut owner).await;
    let mut write = s.key(&mut owner, json!({"scopes": ["tracks:write"]})).await;
    let mut read = s.key(&mut owner, json!({"scopes": ["tracks:read"]})).await;
    // In a wrong order, with a repeat and with what cannot be.
    let sent = vec![
        point(100, 76.001),
        point(3000, 76.0),
        point(2990, 76.0005),
        point(100, 76.5),
        point(-400, 76.0),
        point(31 * 86_400, 76.0),
        point(99, 78.0),
        json!({"at": "yesterday", "position": [1, 2]}),
        json!({"at": at(50), "position": [181, 2]}),
    ];
    let r = send(&mut write, "test-1", sent.clone()).await;
    let expected = json!({"accepted": 3, "rejected":
        {"invalid": 2, "future": 1, "too_old": 1, "repeated": 1, "too_fast": 1}});
    assert_eq!(r.json(), expected);
    // Sent again after a lost answer: nothing changes.
    let r = send(&mut write, "test-1", sent).await.json();
    assert_eq!(
        (&r["accepted"], &r["rejected"]["repeated"]),
        (&json!(0), &json!(4))
    );

    let track = format!("/api/v1/tracks/test-1?from={}", at(4000));
    assert_eq!(read.get(&track).await.status, 404, "not opened yet");
    open(&mut owner, "test-1").await;
    let v = read.get(&track).await.json();
    let parts = v["segments"].as_array().unwrap();
    assert_eq!(
        (parts.len(), &v["points"]),
        (2, &json!(3)),
        "a gap parts them: {v}"
    );
    let p = &parts[0][0];
    assert_eq!(p["position"], json!([76.0, 43.0]));
    assert_eq!((&p["speed"], &p["heading"]), (&json!(10.5), &json!(90.0)));
    // Page by page, and thinned out: only points that are there.
    let first = read.get(&format!("{track}&limit=2")).await.json();
    let next = first["next"].as_str().unwrap();
    let rest = read
        .get(&format!("/api/v1/tracks/test-1?from={next}"))
        .await
        .json();
    assert_eq!((&rest["points"], &rest["next"]), (&json!(1), &Value::Null));
    let thin = read.get(&format!("{track}&step=1200")).await.json();
    assert!(thin["points"] == 2 || thin["points"] == 3, "{thin}");
    for bad in [
        "from=x",
        "from=2026-01-02T00:00:00Z&to=2026-01-01T00:00:00Z",
        "from=2026-01-01T00:00:00Z&limit=0",
        "from=2026-01-01T00:00:00Z&gap=0",
    ] {
        let r = read.get(&format!("/api/v1/tracks/test-1?{bad}")).await;
        assert_eq!(r.status, 400, "{bad}");
    }

    let r = read.get(LATEST).await;
    let v = r.json();
    assert_eq!(
        (devices(&r), &v["devices"][0]["stale"]),
        (vec!["test-1".into()], &json!(false))
    );
    assert_eq!(v["devices"][0]["position"], json!([76.001, 43.0]));
    assert_eq!(
        devices(&read.get(&format!("{LATEST}?bbox=1,1,2,2")).await).len(),
        0
    );
    send(&mut write, "test-2", vec![point(700, 70.0)]).await;
    open(&mut owner, "test-2").await;
    let v = read.get(LATEST).await.json();
    assert_eq!(v["devices"][1]["stale"], true);

    for bad in ["", "latest", "a b", "../x", &"a".repeat(65)] {
        assert_eq!(
            send(&mut write, bad, vec![point(1, 1.0)]).await.status,
            400,
            "{bad}"
        );
    }
    assert_eq!(send(&mut write, "t", vec![]).await.status, 400);
    assert_eq!(
        send(&mut write, "t", vec![point(1, 1.0); 1001])
            .await
            .status,
        400
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn only_those_who_may_see_a_device_see_it() {
    let s = TestServer::new().await;
    assert!(s.config.public_access);
    let mut a = s.org("anna").await;
    let mut b = s.org("boris").await;
    let mut viewer = s.user(&mut a, "viewer", "viewer").await;
    on(&mut a).await;
    on(&mut b).await;
    let write = json!({"scopes": ["tracks:write"]});
    let read = json!({"scopes": ["tracks:read"]});
    let (mut wa, mut wb) = (
        s.key(&mut a, write.clone()).await,
        s.key(&mut b, write).await,
    );
    let (mut ra, mut rb) = (s.key(&mut a, read.clone()).await, s.key(&mut b, read).await);
    send(&mut wa, "same", vec![point(5, 76.0)]).await;
    let track = format!("/api/v1/tracks/same?from={}", at(1000));
    for c in [&mut b, &mut rb] {
        assert_eq!(devices(&c.get(LATEST).await).len(), 0);
        assert_eq!(c.get(&track).await.status, 404);
    }
    let path = "/api/v1/tracks/devices/same";
    let gpx = format!(
        "<gpx><trk><trkseg><trkpt lat='1' lon='1'><time>{}</time></trkpt></trkseg></trk></gpx>",
        at(9)
    );
    assert_eq!(
        b.json("PATCH", path, json!({"name": "x"})).await.status,
        404
    );
    assert_eq!(b.delete(path).await.status, 404);
    // The same id elsewhere is another device.
    send(&mut wb, "same", vec![point(5, 60.0)]).await;
    // A new device is for administrators until one of them opens it.
    let mut max = s.user(&mut a, "max", "editor").await;
    let mut chief = s.user(&mut a, "chief", "admin").await;
    assert_eq!(devices(&chief.get(LATEST).await), ["same"]);
    for c in [&mut viewer, &mut max, &mut ra] {
        assert_eq!(devices(&c.get(LATEST).await).len(), 0);
        assert_eq!(c.get(&track).await.status, 404);
    }
    for device in ["same", "never-seen"] {
        let r = send(&mut max, device, vec![point(4, 76.0)]).await;
        assert_eq!(r.status, 404, "{device}: {r:?}");
    }
    open(&mut a, "same").await;
    open(&mut b, "same").await;
    assert_eq!(devices(&viewer.get(LATEST).await), ["same"]);
    let r = send(&mut max, "same", vec![point(4, 76.0)]).await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(
        rb.get(LATEST).await.json()["devices"][0]["position"][0],
        60.0
    );
    assert_eq!(
        ra.get(LATEST).await.json()["devices"][0]["position"][0],
        76.0
    );
    // Open maps do not open tracks; a key for one thing is not for another.
    for path in [LATEST, &track[..]] {
        assert_eq!(s.client().get(path).await.status, 401);
        assert_eq!(wa.get(path).await.code(), "scope_missing");
    }
    assert_eq!(
        send(&mut ra, "same", vec![point(4, 76.0)]).await.code(),
        "scope_missing"
    );
    assert_eq!(
        send(&mut viewer, "same", vec![point(4, 76.0)]).await.status,
        403
    );

    // Only for one person.
    let users = a.get("/api/v1/users").await.json();
    let id = |login: &str| {
        let all = users.as_array().unwrap();
        all.iter().find(|u| u["login"] == login).unwrap()["id"].clone()
    };
    let access = json!({"access": {"role": "viewer", "users": [id("viewer"), "stranger"]}});
    let r = a.json("PATCH", path, access).await;
    assert_eq!(r.status, 400, "unknown people: {r:?}");
    let access = json!({"name": "Тест", "access": {"role": "viewer", "users": [id("viewer")]}});
    assert_eq!(a.json("PATCH", path, access).await.json()["name"], "Тест");
    assert_eq!(devices(&viewer.get(LATEST).await), ["same"]);
    for c in [&mut max, &mut ra] {
        assert_eq!(devices(&c.get(LATEST).await).len(), 0);
        assert_eq!(c.get(&track).await.status, 404);
    }
    assert_eq!(max.delete(path).await.status, 404);
    let r = send(&mut max, "same", vec![point(3, 76.0)]).await;
    assert_eq!(r.status, 404, "{r:?}");
    let r = send(&mut wa, "same", vec![point(3, 76.0)]).await;
    assert_eq!(r.json()["accepted"], 1, "keys of devices write blindly");
    let import = "/api/v1/tracks/import?device=same&format=gpx";
    let r = max
        .send("POST", import, "application/gpx+xml", gpx.clone().into())
        .await;
    assert_eq!(r.status, 404, "{r:?}");
    let import = "/api/v1/tracks/import?device=mine&format=gpx";
    let r = max
        .send("POST", import, "application/gpx+xml", gpx.clone().into())
        .await;
    assert_eq!(r.status, 404, "an editor adds no devices");
    let r = a
        .send("POST", import, "application/gpx+xml", gpx.into())
        .await;
    assert_eq!(r.json()["accepted"], 1);
    let r = a
        .send("POST", import, "application/gpx+xml", b"<a/>".to_vec())
        .await;
    assert_eq!(r.code(), "invalid_file");
}

#[tokio::test(flavor = "multi_thread")]
async fn time_and_people_erase_tracks() {
    let s = TestServer::new().await;
    let mut owner = s.org("owner").await;
    on(&mut owner).await;
    let mut key = s.key(&mut owner, json!({"scopes": ["tracks:write"]})).await;
    let days = |n: i64| point(n * 86_400 + 60, 76.0);
    send(&mut key, "test-1", vec![days(0), days(3), days(8)]).await;
    send(&mut key, "test-2", vec![days(8)]).await;
    let track = format!("/api/v1/tracks/test-1?from={}", at(20 * 86_400));
    assert_eq!(owner.get(&track).await.json()["points"], 3);
    let r = owner
        .json("PATCH", "/api/v1/tracks/settings", json!({"days": 5}))
        .await;
    assert_eq!(r.json()["days"], 5);
    let count = || {
        let c = rusqlite::Connection::open(s.config.tracks()).unwrap();
        c.query_row("SELECT count(*) FROM points", [], |r| r.get::<_, i64>(0))
            .unwrap()
    };
    assert_eq!(count(), 2, "really deleted");
    assert_eq!(owner.get(&track).await.json()["points"], 2);
    assert_eq!(devices(&owner.get(LATEST).await), ["test-1"]);
    assert_eq!(
        send(&mut key, "test-1", vec![days(6)]).await.json()["rejected"]["too_old"],
        1
    );

    // Also after it was turned off.
    let off = json!({"enabled": false});
    owner.json("PATCH", "/api/v1/tracks/settings", off).await;
    assert_eq!(owner.get(LATEST).await.status, 409);
    assert_eq!(devices(&owner.get("/api/v1/tracks/devices").await).len(), 2);
    let path = "/api/v1/tracks/devices/test-1";
    assert_eq!(owner.delete(path).await.status, 204);
    assert_eq!(owner.delete(path).await.status, 404);
    assert_eq!(count(), 0);
    on(&mut owner).await;
    assert_eq!(owner.get(&track).await.status, 404);
    // The same id begins anew.
    send(&mut key, "test-1", vec![days(1)]).await;
    assert_eq!(owner.get(&track).await.json()["points"], 1);
}

/// Grouping again for every point took 17 seconds for 8000 of them.
#[tokio::test(flavor = "multi_thread")]
async fn a_long_track_with_a_step_is_quick() {
    let s = TestServer::new().await;
    let mut owner = s.org("owner").await;
    on(&mut owner).await;
    let mut key = s.key(&mut owner, json!({"scopes": ["tracks:write"]})).await;
    let (base, mut sent) = (now() - 10, 0);
    for part in 0..20 {
        let points = (0..1000).map(|i| {
            let t = crate::api::time(base - part * 1000 - i);
            json!({"at": t, "position": [76.0, 43.0]})
        });
        let r = send(&mut key, "test-1", points.collect()).await;
        assert_eq!(r.status, 200, "{r:?}");
        sent += r.json()["accepted"].as_u64().unwrap();
    }
    assert_eq!(sent, 20_000);
    let path = format!("/api/v1/tracks/test-1?from={}&step=60", at(30_000));
    let start = std::time::Instant::now();
    let r = owner.get(&path).await;
    assert_eq!(r.status, 200, "{r:?}");
    let n = r.json()["points"].as_u64().unwrap();
    assert!((333..=335).contains(&n), "{n}");
    let took = start.elapsed();
    assert!(took.as_secs() < 3, "{took:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn looks_are_recorded_and_positions_are_nowhere() {
    let logs = captured_logs();
    let s = TestServer::new().await;
    let mut owner = s.org("owner").await;
    on(&mut owner).await;
    let mut key = s
        .key(
            &mut owner,
            json!({"scopes": ["tracks:write", "tracks:read"]}),
        )
        .await;
    let secret = json!({"at": at(5), "position": [76.7654321, 43.1234567]});
    let r = send(&mut key, "test-1", vec![secret.clone()]).await;
    assert_eq!(r.status, 200);
    for bad in [
        json!({"device": "test-1", "points": [secret, {"position": [76.7654321]}]}),
        json!({"device": "test-1 76.7654321", "points": [secret]}),
        json!({"device": "test-1", "points": [secret], "more": 76.7654321}),
    ] {
        let r = key.post("/api/v1/tracks/points", bad).await;
        assert_eq!(r.status, 400);
        assert!(!String::from_utf8_lossy(&r.body).contains("7654321"));
    }
    let window = format!("{LATEST}?bbox=76.7654321,43.1234567,77,44");
    for _ in 0..3 {
        key.get(&window).await;
        owner.get(LATEST).await;
        owner
            .get(&format!("/api/v1/tracks/test-1?from={}", at(60)))
            .await;
    }
    let audit = owner.get("/api/v1/audit?limit=500").await;
    let entries = audit.json();
    let seen = |action: &str| {
        let all = entries
            .get("entries")
            .unwrap_or(&entries)
            .as_array()
            .unwrap();
        all.iter().filter(|e| e["action"] == action).count()
    };
    assert_eq!(
        (seen("track.latest"), seen("track.read")),
        (2, 1),
        "{entries}"
    );
    assert_eq!((seen("device.create"), seen("track.settings")), (1, 1));
    // A longer time is another look.
    for ago in [6 * 3600, 6 * 3600, 60] {
        let path = format!("/api/v1/tracks/test-1?from={}", at(ago));
        owner.get(&path).await;
    }
    let more = owner.get("/api/v1/audit?limit=500").await;
    let text = String::from_utf8_lossy(&more.body).into_owned();
    let reads = text.matches("\"track.read\"").count();
    assert!((2..=3).contains(&reads), "{reads}: {text}");
    let metrics = owner.get("/metrics").await;
    let mut stored = Vec::new();
    for ext in ["", "-wal"] {
        let p = format!("{}{ext}", s.config.tracks().display());
        stored.extend(std::fs::read(p).unwrap_or_default());
    }
    let degrees: Vec<u8> = 767_654_321i32.to_le_bytes().into();
    assert!(!stored.windows(4).any(|w| w == degrees), "not encrypted");
    let logged = logs.0.lock().unwrap().clone();
    for (name, text) in [
        ("log", &logged[..]),
        ("audit", &audit.body),
        ("metrics", &metrics.body),
    ] {
        let text = String::from_utf8_lossy(text);
        assert!(
            !text.contains("7654321") && !text.contains("1234567"),
            "{name}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_flood_of_points_is_refused() {
    let s = TestServer::with(|_, c| {
        c.limits.track_points_per_min = 600;
        c.limits.devices_per_org = 2;
    })
    .await;
    let mut owner = s.org("owner").await;
    on(&mut owner).await;
    let mut key = s.key(&mut owner, json!({"scopes": ["tracks:write"]})).await;
    for (device, status) in [("a", 200), ("b", 200), ("c", 409)] {
        assert_eq!(
            send(&mut key, device, vec![point(1, 76.0)]).await.status,
            status
        );
    }
    // A hundred at once are the burst; what is over is paid for by waiting.
    let many: Vec<Value> = (0..500).map(|i| point(i + 10, 76.0)).collect();
    assert_eq!(send(&mut key, "a", many).await.status, 200);
    let r = send(&mut key, "a", vec![point(0, 76.0)]).await;
    assert_eq!((r.status, r.code().as_str()), (429, "rate_limited"));
    assert!(r.header("retry-after").parse::<u64>().unwrap() > 10);

    // The queue of the writer is full: at once, and only for the points.
    let s = TestServer::with(|_, c| c.limits.track_queue = 1).await;
    let mut owner = s.org("owner").await;
    on(&mut owner).await;
    let key = s.key(&mut owner, json!({"scopes": ["tracks:write"]})).await;
    let (free, gate) = std::sync::mpsc::channel::<()>();
    let (started, waits) = tokio::sync::oneshot::channel();
    let app = s.handle.app.clone();
    let busy = tokio::spawn(async move {
        let work = move || {
            let _ = started.send(());
            let _ = gate.recv();
        };
        app.tracks.writer.run(work).await
    });
    waits.await.unwrap();
    let all = (0..4).map(|i| {
        let mut c = key.clone();
        tokio::spawn(async move { send(&mut c, &format!("d{i}"), vec![point(1, 76.0)]).await })
    });
    let all: Vec<_> = all.collect();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(owner.get(LATEST).await.status, 200);
    free.send(()).unwrap();
    busy.await.unwrap().unwrap();
    let mut full = 0;
    for r in all {
        let r = r.await.unwrap();
        if r.status == 503 {
            assert_eq!(r.code(), "overloaded");
            full += 1;
        } else {
            assert_eq!(r.status, 200);
        }
    }
    assert_eq!(full, 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn new_keys_and_backups() {
    let s = TestServer::new().await;
    let mut owner = s.org("owner").await;
    on(&mut owner).await;
    send(&mut owner, "test-1", vec![point(5, 76.0)]).await;
    let TestServer {
        dir,
        config,
        handle,
    } = s;
    handle.shutdown().await;
    let (cfg, out) = (config.clone(), dir.path().join("copy"));
    tokio::task::spawn_blocking(move || {
        backup::backup(&cfg, &out).unwrap();
        let files: Vec<_> = std::fs::read_dir(&out).unwrap().collect();
        assert!(
            files
                .iter()
                .all(|f| f.as_ref().unwrap().file_name() != "tracks.db")
        );
        backup::rotate_keys(&cfg, true).unwrap();
    })
    .await
    .unwrap();
    let handle = start(config.clone()).await.unwrap();
    let mut owner = Client::new(handle.addr());
    let body = json!({"login": "owner", "password": PASSWORD});
    assert_eq!(owner.post("/api/v1/auth/login", body).await.status, 200);
    assert_eq!(devices(&owner.get(LATEST).await), ["test-1"]);
    handle.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_customer_learns_only_when_it_comes() {
    let s = TestServer::new().await;
    let mut owner = s.org("owner").await;
    on(&mut owner).await;
    let mut key = s.key(&mut owner, json!({"scopes": ["tracks:write"]})).await;
    let there = |ago, lon: f64| json!({"at": at(ago), "position": [lon, 43.0]});
    send(&mut key, "van-7", vec![there(3000, 76.0)]).await;
    let ask = |hours: u32| json!({"device": "van-7", "to": [76.5, 43.0], "name": "Склад", "hours": hours});
    const LINKS: &str = "/api/v1/arrivals";
    const LINK: &str = "/api/v1/arrival";
    // Only for those who see the device.
    let mut editor = s.user(&mut owner, "editor", "editor").await;
    let mut other = s.org("other").await;
    assert_eq!(editor.post(LINKS, ask(5)).await.status, 404);
    assert_eq!(other.post(LINKS, ask(5)).await.code(), "disabled");
    for hours in [0, 73] {
        assert_eq!(owner.post(LINKS, ask(hours)).await.status, 400);
    }
    let made = owner.post(LINKS, ask(5)).await;
    assert_eq!(made.status, 201, "{made:?}");
    let (made, mut guest) = (made.json(), s.client());
    let secret = json!({"token": made["token"]});
    assert!(made["token"].as_str().unwrap().len() >= 43);
    // Where it was before the link is not of this trip.
    let v = guest.post(LINK, secret.clone()).await;
    assert_eq!(v.status, 200, "{v:?}");
    let v = v.json();
    assert_eq!(
        (&v["name"], &v["at"], &v["arrived"]),
        (&json!("Склад"), &Value::Null, &Value::Null)
    );
    assert_eq!(editor.get(LINKS).await.json(), json!([]));
    let list = owner.get(LINKS).await;
    assert_eq!(list.json()[0]["id"], made["id"]);
    let text = String::from_utf8_lossy(&list.body).into_owned();
    assert!(!text.contains(made["token"].as_str().unwrap()));

    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    send(&mut key, "van-7", vec![there(0, 76.1)]).await;
    let r = guest.post(LINK, secret.clone()).await;
    let v = r.json();
    assert!(v["at"].is_string() && v["stale"] == false, "{v}");
    let text = String::from_utf8_lossy(&r.body).into_owned();
    assert!(!text.contains("76.1") && !text.contains("van-7"), "{text}");

    // Another time out of sight is not told: taken back is as never made.
    let path = format!("{LINKS}/{}", made["id"].as_str().unwrap());
    assert_eq!(editor.delete(&path).await.status, 404);
    assert_eq!(other.delete(&path).await.status, 404);
    assert_eq!(owner.delete(&path).await.status, 204);
    assert_eq!(guest.post(LINK, secret).await.status, 404);
    let wrong = json!({"token": "x".repeat(43)});
    assert_eq!(guest.post(LINK, wrong).await.status, 404);
    let audit = owner.get("/api/v1/audit?limit=500").await;
    let text = String::from_utf8_lossy(&audit.body).into_owned();
    assert!(text.contains("arrival.create") && text.contains("arrival.revoke"));
    assert!(!text.contains(made["token"].as_str().unwrap()));
}

#[test]
fn a_link_ends_with_the_arrival() {
    use crate::tracks::filter::Fix;
    use crate::tracks::store::{Db, EVERYTHING, links::Goal};
    let dir = tempfile::tempdir().unwrap();
    let ring = crate::crypto::Keyring::parse(&format!("1:{}=", "A".repeat(43))).unwrap();
    let db = Db::open(&dir.path().join("tracks.db"), ring).unwrap();
    let t = now();
    let go = |ago: i64, lon: f64| Fix {
        at: (t - ago) * 1000,
        position: [lon, 43.0],
        speed: None,
        heading: None,
    };
    let put = |points| db.put("o", "van", points, t * 1000, 0, 9).unwrap();
    put(vec![go(5000, 76.0)]);
    let goal = Goal {
        position: [76.1, 43.0],
        name: "A".into(),
        profile: routing::Profile::Car,
        dataset: None,
    };
    let span = (t - 4000, t + 9000);
    let (id, token) = db
        .link_add("o", &EVERYTHING, "van", None, &goal, span)
        .unwrap();
    assert!(db.link_open(&token, t).unwrap().last.is_none());
    put(vec![go(3000, 76.05)]);
    let trip = db.link_open(&token, t).unwrap();
    assert_eq!(trip.last.unwrap().position[0], 76.05);
    // It came and went on while nobody looked: what is after is another trip.
    put(vec![go(2000, 76.1001), go(1000, 76.2)]);
    for _ in 0..2 {
        let trip = db.link_open(&token, t).unwrap();
        assert_eq!(
            (trip.arrived, trip.expires),
            (Some((t - 2000) * 1000), t + 3600)
        );
        assert!(trip.last.is_none());
    }
    assert_eq!(db.links("o", &EVERYTHING, t).unwrap()[0].id, id);
    assert!(db.link_open(&token, t + 3600).is_err(), "over");
    let (_, token) = db
        .link_add("o", &EVERYTHING, "van", None, &goal, span)
        .unwrap();
    db.erase("o", &EVERYTHING, "van").unwrap();
    assert!(db.link_open(&token, t).is_err(), "gone with its device");
}
