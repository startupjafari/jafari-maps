//! Sources and themes over HTTP, with a source of data on loopback. Nothing
//! here goes to the internet.

use super::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const KEY: &str = "very-secret-key-of-a-source";
/// The smallest PNG: one pixel.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, 0x49, 0x48, 0x44, 0x52, 0, 0, 0,
    1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 0x0d, 0x49, 0x44, 0x41, 0x54,
    0x78, 0x9c, 0x63, 0, 1, 0, 0, 5, 0, 1, 0x0d, 0x0a, 0x2d, 0xb4, 0, 0, 0, 0, 0x49, 0x45, 0x4e,
    0x44, 0xae, 0x42, 0x60, 0x82,
];

/// A web server with files that can be changed; it remembers requests.
#[derive(Clone, Default)]
pub struct Site {
    pub port: u16,
    files: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    log: Arc<Mutex<Vec<String>>>,
}

impl Site {
    pub async fn new() -> Self {
        let l = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let site = Self {
            port: l.local_addr().unwrap().port(),
            ..Self::default()
        };
        let me = site.clone();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                let me = me.clone();
                tokio::spawn(async move {
                    let (mut head, mut b) = (Vec::new(), [0; 2048]);
                    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                        match s.read(&mut b).await {
                            Ok(n) if n > 0 => head.extend(&b[..n]),
                            _ => return,
                        }
                    }
                    let head = String::from_utf8_lossy(&head).into_owned();
                    let path = head.split(' ').nth(1).unwrap().to_owned();
                    me.log.lock().unwrap().push(head);
                    let path = path.split('?').next().unwrap();
                    let file = me.files.lock().unwrap().get(path).cloned();
                    let (status, body) = match file {
                        Some(b) => ("200 OK", b),
                        None => ("404 Not Found", Vec::new()),
                    };
                    let n = body.len();
                    let head = format!(
                        "HTTP/1.1 {status}\r\ncontent-length: {n}\r\nconnection: close\r\n\r\n"
                    );
                    let _ = s.write_all(head.as_bytes()).await;
                    let _ = s.write_all(&body).await;
                });
            }
        });
        site
    }

    pub fn put(&self, path: &str, body: impl Into<Vec<u8>>) {
        self.files.lock().unwrap().insert(path.into(), body.into());
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    /// For servers of other kinds that keep the same log.
    pub fn note(&self, head: &str) {
        self.log.lock().unwrap().push(head.into());
    }

    pub fn asked(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
}

/// Records for [`definition`]: `n` points with this value.
pub fn records(n: usize, v: i64, more: Value) -> String {
    let all: Vec<Value> = (0..n)
        .map(|i| {
            let mut o = json!({"id": format!("o{i}"), "lon": 76.0 + i as f64 * 0.01, "lat": 43.0,
                "name": format!("Point {i}"), "v": v, "page": "http://10.9.8.7/inside"});
            for (k, x) in more.as_object().into_iter().flatten() {
                o[k] = x.clone();
            }
            o
        })
        .collect();
    json!({ "list": all }).to_string()
}

pub fn definition(id: &str, url: &str) -> Value {
    let name = |s: &str| json!({ "ru": s });
    json!({
        "id": id, "names": name("Датчики"), "readiness": "ready",
        "license": {"id": "CC-BY-4.0", "attribution": "Test office", "url": "https://example.org/l",
            "store": true, "redistribute": true, "commercial": true},
        "group": "live", "theme": "sensors", "color": "#112233", "icon": "dot",
        "shape": "point", "kind": "observation", "internal": true,
        "bbox": [46.0, 40.0, 88.0, 56.0],
        "request": {"format": "json", "urls": [url]},
        "schedule": {"every": "1h", "fresh_for": "2h", "at_least": "5s"},
        "mapping": {"records": "list", "id": "id", "lon": "lon", "lat": "lat",
            "name": {"ru": "name"},
            "props": [{"id": "v", "path": "v", "names": name("Значение"), "unit": "м"},
                {"id": "url", "path": "page", "names": name("Страница")},
                {"id": "snapshot", "path": "snapshot", "names": name("Кадр")}]},
    })
}

/// A server that may reach loopback, and only as an internal network.
pub async fn server(more: impl FnOnce(&Path, &mut Config)) -> TestServer {
    TestServer::with(|d, c| {
        c.manage_data = true;
        c.sources = true;
        c.mode = crate::Mode::AirGapped;
        c.internal_nets = vec!["127.0.0.0/8".parse().unwrap()];
        more(d, c);
    })
    .await
}

pub fn code(r: &Reply) -> (u16, String) {
    (r.status, r.code())
}

pub fn refusal(status: u16, code: &str) -> (u16, String) {
    (status, code.to_owned())
}

pub async fn add(c: &mut Client, d: &Value) -> Value {
    let r = c.post("/api/v1/sources", json!({ "definition": d })).await;
    assert_eq!(r.status, 201, "{r:?}");
    r.json()
}

pub async fn state(c: &mut Client, id: &str) -> Value {
    let all = c.get("/api/v1/sources").await.json();
    let mut list = all.as_array().unwrap().iter();
    let s = list.find(|s| s["definition"]["id"] == id);
    s.unwrap_or_else(|| panic!("no {id}")).clone()
}

/// Starts a run and waits for its end.
pub async fn sync(c: &mut Client, id: &str) -> Value {
    let end = Instant::now() + Duration::from_secs(30);
    let before = state(c, id).await["last_run"]["id"].clone();
    loop {
        let r = c
            .post(&format!("/api/v1/sources/{id}/sync"), json!({}))
            .await;
        // `at_least` of the source: 5 seconds.
        if r.status == 202 {
            break;
        }
        assert_eq!(code(&r), refusal(409, "too_soon"));
        assert!(Instant::now() < end);
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    loop {
        let run = state(c, id).await["last_run"].clone();
        if run["id"] != before && !run["finished"].is_null() {
            return run;
        }
        assert!(Instant::now() < end, "{run}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_source_lives_its_life() {
    let site = Site::new().await;
    site.put("/list", records(12, 1, json!({})));
    let s = server(|_, _| ()).await;
    let mut c = s.org("owner").await;
    let d = definition("office", &site.url("/list"));

    let r = c
        .post("/api/v1/sources/test", json!({ "definition": d }))
        .await;
    let t = r.json();
    assert_eq!(
        (r.status, &t["ok"], &t["read"]),
        (200, &json!(true), &json!(12)),
        "{t}"
    );
    assert!(!t["fields"].as_array().unwrap().is_empty());

    let v = add(&mut c, &d).await;
    assert_eq!(
        (&v["enabled"], &v["builtin"]),
        (&json!(false), &json!(false))
    );
    assert_eq!(v["access"], json!({"role": "viewer", "users": null}));
    let again = c.post("/api/v1/sources", json!({ "definition": d })).await;
    assert_eq!(code(&again), refusal(400, "invalid_source"));

    let run = sync(&mut c, "office").await;
    assert_eq!(
        (&run["state"], &run["added"]),
        (&json!("done"), &json!(12)),
        "{run}"
    );
    let v = state(&mut c, "office").await;
    assert_eq!(v["current"]["objects"], 12);
    let first = v["current"]["version"].as_u64().unwrap();

    site.put("/list", records(12, 2, json!({})));
    let run = sync(&mut c, "office").await;
    assert_eq!(
        (&run["state"], &run["changed"]),
        (&json!("done"), &json!(12)),
        "{run}"
    );
    let versions = c.get("/api/v1/sources/office/versions").await.json();
    assert_eq!(versions.as_array().unwrap().len(), 2);
    assert!(
        c.get("/api/v1/sources/office/runs")
            .await
            .json()
            .as_array()
            .unwrap()
            .len()
            >= 2
    );

    // Its data as a file, with the license and without the inner address.
    let r = c.get("/api/v1/sources/office/export").await;
    assert_eq!(r.status, 200, "{r:?}");
    let g = r.json();
    assert_eq!(g["metadata"]["license"]["id"], "CC-BY-4.0");
    assert_eq!(g["features"].as_array().unwrap().len(), 12);
    assert_eq!(g["features"][0]["properties"]["v"], 2.0);
    assert!(!g.to_string().contains("10.9.8.7"));

    let back = json!({ "version": first });
    let r = c.post("/api/v1/sources/office/rollback", back).await;
    assert_eq!(r.json()["current"]["version"], first);
    let r = c
        .post("/api/v1/sources/office/rollback", json!({"version": 99}))
        .await;
    assert_eq!(r.status, 404);
    let card = c
        .get("/api/v1/sources/office/objects/o3?lang=ru")
        .await
        .json();
    assert_eq!(
        card["props"],
        json!([{"id": "v", "names": {"ru": "Значение"}, "unit": "м", "value": 1.0}])
    );
    assert_eq!(card["source"]["attribution"], "Test office");
    assert_eq!(card["time"]["kind"], "observation");
    assert!(card["page"].is_null(), "an address inside: {card}");
    let h = c.get("/api/v1/data/history").await.json();
    assert_eq!(
        (
            &h[0]["action"],
            &h[0]["target"],
            &h[0]["actor"],
            &h[0]["older"]
        ),
        (
            &json!("rollback"),
            &json!("office"),
            &json!("owner"),
            &json!(true)
        )
    );

    let status = c.get("/api/v1/data/status").await.json();
    let line = &status["layers"][0];
    assert_eq!(
        (&line["source"], &line["objects"]),
        (&json!("office"), &json!(12))
    );
    assert!(line["fetched"].as_str().unwrap().ends_with('Z'));

    // The metrics count the two runs and the age.
    let m = String::from_utf8(s.client().get("/metrics").await.body.to_vec()).unwrap();
    assert!(
        m.contains("jmaps_source_runs_total{source=\"office\",state=\"done\"} "),
        "{m}"
    );
    assert!(
        m.contains("jmaps_source_age_seconds{source=\"office\"} "),
        "{m}"
    );
    assert!(
        m.contains("jmaps_source_objects{source=\"office\"} 12"),
        "{m}"
    );

    // A failed run keeps the data.
    site.files.lock().unwrap().clear();
    let run = sync(&mut c, "office").await;
    assert_eq!(
        (&run["state"], &run["error"]),
        (&json!("failed"), &json!("http_404"))
    );
    assert_eq!(state(&mut c, "office").await["current"]["version"], first);

    assert_eq!(c.delete("/api/v1/sources/office").await.status, 204);
    assert_eq!(c.get("/api/v1/sources/office/objects/o3").await.status, 404);
    let r = c.delete("/api/v1/sources/usgs-earthquakes").await;
    assert_eq!(code(&r), refusal(409, "builtin"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_key_never_comes_back() {
    let site = Site::new().await;
    site.put("/list", records(12, 1, json!({})));
    let s = server(|_, _| ()).await;
    let mut c = s.org("owner").await;
    let mut d = definition("office", &site.url("/list"));
    d["request"]["key_header"] = json!("X-Token");
    add(&mut c, &d).await;
    let r = c.post("/api/v1/sources/office/sync", json!({})).await;
    assert_eq!(code(&r), refusal(409, "needs_key"));
    let r = c
        .json("PUT", "/api/v1/sources/office/key", json!({ "key": KEY }))
        .await;
    assert_eq!(r.status, 204, "{r:?}");
    let run = sync(&mut c, "office").await;
    assert_eq!(run["state"], "done", "{run}");
    assert!(site.asked().iter().any(|h| h.contains(KEY)), "it was used");

    // A trial with other addresses would take the key there.
    let asked = site.asked().len();
    let mut other = d.clone();
    other["request"]["urls"] = json!([format!("http://localhost:{}/list", site.port)]);
    let r = c
        .post("/api/v1/sources/test", json!({ "definition": other }))
        .await;
    assert_eq!(code(&r), refusal(400, "invalid_source"));
    assert_eq!(site.asked().len(), asked);

    let mut all = String::new();
    for path in [
        "/sources",
        "/sources/office/runs",
        "/sources/office/versions",
        "/sources/office/export",
        "/sources/office/objects/o1",
        "/data/status",
        "/data/history",
        "/audit?limit=500",
        "/catalog",
        "/data/jobs",
    ] {
        let r = c.get(&format!("/api/v1{path}")).await;
        assert!(r.status < 500, "{path}");
        all += &String::from_utf8_lossy(&r.body);
    }
    let r = c
        .post("/api/v1/sources/test", json!({"id": "office"}))
        .await;
    all += &String::from_utf8_lossy(&r.body);
    all += &String::from_utf8_lossy(&s.client().get("/metrics").await.body);
    assert!(all.contains("\"has_key\":true"));
    assert!(!all.contains(KEY));
    let r = c.delete("/api/v1/sources/office/key").await;
    assert_eq!(r.status, 204, "{r:?}");
    assert_eq!(state(&mut c, "office").await["has_key"], false);
    // Not on the disk either.
    s.handle.shutdown().await;
    for f in ["engine.db", "engine.db-wal"] {
        let b = std::fs::read(s.config.engine_dir().join(f)).unwrap_or_default();
        assert!(!b.windows(KEY.len()).any(|w| w == KEY.as_bytes()), "{f}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn secrets_do_not_hide_in_a_definition() {
    let s = server(|_, _| ()).await;
    let mut c = s.org("owner").await;
    let mut named = definition("a", "http://me:pass@127.0.0.1/x");
    let r = c
        .post("/api/v1/sources", json!({ "definition": named }))
        .await;
    assert_eq!(code(&r), refusal(400, "secret_in_source"));
    named["request"]["urls"] = json!(["http://127.0.0.1/x"]);
    named["request"]["headers"] = json!({"Authorization": "Bearer abc"});
    let r = c
        .post("/api/v1/sources", json!({ "definition": named }))
        .await;
    assert_eq!(code(&r), refusal(400, "secret_in_source"));
    named["request"]["headers"] = json!({});
    named["request"]["urls"] = json!(["http://127.0.0.1/x?a=1&api_key=abc123"]);
    for path in ["/api/v1/sources", "/api/v1/sources/test"] {
        let r = c.post(path, json!({ "definition": named })).await;
        assert_eq!(code(&r), refusal(400, "secret_in_source"));
        let said = String::from_utf8_lossy(&r.body);
        assert!(said.contains("api_key") && !said.contains("abc123"));
    }
    named["request"]["urls"] = json!(["http://127.0.0.1/x?a=1&api_key={key}"]);
    add(&mut c, &named).await;
    let log = c.get("/api/v1/audit?limit=500").await;
    let log = String::from_utf8_lossy(&log.body).into_owned();
    assert!(
        !["pass@", "Bearer abc", "abc123"]
            .iter()
            .any(|k| log.contains(k))
    );
}

/// A definition must not turn the server into a door to its network.
#[tokio::test(flavor = "multi_thread")]
async fn a_definition_reaches_only_what_is_allowed() {
    let site = Site::new().await;
    site.put("/list", records(12, 1, json!({})));
    let test = async |c: &mut Client, url: &str, internal: bool| {
        let mut d = definition("probe", url);
        d["internal"] = json!(internal);
        d["schedule"]["at_least"] = json!("1m");
        let r = c
            .post("/api/v1/sources/test", json!({ "definition": d }))
            .await;
        let v = r.json();
        assert_ne!(v["ok"], true, "{url}: {v}");
        v
    };
    // On-premise, without a network of the organization.
    let s = TestServer::with(|_, c| {
        c.manage_data = true;
        c.sources = true;
        c.mode = crate::Mode::OnPremise;
    })
    .await;
    let mut c = s.org("owner").await;
    for url in [
        site.url("/list"),
        format!("http://[::ffff:127.0.0.1]:{}/list", site.port),
        "http://169.254.169.254/latest/meta-data".into(),
        "http://10.0.0.1/".into(),
        "file:///etc/passwd".into(),
    ] {
        test(&mut c, &url, false).await;
        test(&mut c, &url, true).await;
    }
    // With one: only sources that say so, and only this network.
    let s = server(|_, c| c.mode = crate::Mode::OnPremise).await;
    let mut c = s.org("owner").await;
    test(&mut c, &site.url("/list"), false).await;
    test(&mut c, "http://169.254.169.254/latest/meta-data", true).await;
    // Air-gapped: nothing outside at all.
    let s = server(|_, _| ()).await;
    let mut c = s.org("owner").await;
    test(&mut c, &site.url("/list"), false).await;
    assert!(site.asked().is_empty(), "{:?}", site.asked());

    let mut d = definition("outside", "https://example.org/x");
    d["internal"] = json!(false);
    d["schedule"]["at_least"] = json!("1m");
    add(&mut c, &d).await;
    let r = c
        .json("PATCH", "/api/v1/sources/outside", json!({"enabled": true}))
        .await;
    assert_eq!(code(&r), refusal(409, "air_gapped"));
    // A part of what the source has, never more.
    let path = "/api/v1/sources/outside";
    let area = json!([70.0, 42.0, 80.0, 45.0]);
    let r = c.json("PATCH", path, json!({ "area": area })).await;
    assert_eq!((r.status, &r.json()["area"]), (200, &area));
    let r = c.json("PATCH", path, json!({"area": [0, 0, 80, 45]})).await;
    assert_eq!(code(&r), refusal(400, "invalid_source"));
    let r = c.json("PATCH", path, json!({"enabled": false})).await;
    assert_eq!(r.json()["area"], area, "it stays");
    let r = c.json("PATCH", path, json!({ "area": null })).await;
    assert_eq!((r.status, &r.json()["area"]), (200, &Value::Null));
    let r = c
        .json(
            "PATCH",
            "/api/v1/sources/usgs-earthquakes",
            json!({"enabled": true}),
        )
        .await;
    assert_eq!(code(&r), refusal(409, "air_gapped"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_frame_comes_through_the_server_only_from_where_it_may() {
    let site = Site::new().await;
    site.put("/cam.png", PNG);
    site.put("/page", "<html>not a picture</html>");
    let frame = json!({ "snapshot": site.url("/cam.png") });
    site.put("/good", records(12, 1, frame.clone()));
    site.put(
        "/html",
        records(12, 1, json!({ "snapshot": site.url("/page") })),
    );
    site.put(
        "/meta",
        records(
            12,
            1,
            json!({ "snapshot": "http://169.254.169.254/latest" }),
        ),
    );
    let s = server(|_, _| ()).await;
    let mut c = s.org("owner").await;
    for (id, theme) in [
        ("good", "cameras"),
        ("html", "cameras"),
        ("meta", "cameras"),
    ] {
        let mut d = definition(id, &site.url(&format!("/{id}")));
        d["theme"] = json!(theme);
        add(&mut c, &d).await;
        let path = format!("/api/v1/sources/{id}");
        let on = json!({"enabled": true, "access": null});
        assert_eq!(c.json("PATCH", &path, on).await.status, 200);
        let end = Instant::now() + Duration::from_secs(30);
        while state(&mut c, id).await["current"].is_null() {
            assert!(Instant::now() < end, "it runs by itself once enabled");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
    // Open to everybody now, but the address of the camera is not.
    let mut guest = s.client();
    let card = guest.get("/api/v1/sources/good/objects/o1").await;
    assert_eq!(card.status, 200, "{card:?}");
    assert!(!String::from_utf8_lossy(&card.body).contains("127.0.0.1"));
    assert!(!card.json()["snapshot"].is_null());
    let r = guest.get("/api/v1/sources/good/objects/o1/snapshot").await;
    assert_eq!(
        (r.status, r.header("content-type"), &r.body[..]),
        (200, "image/png", PNG)
    );
    assert_eq!(r.header("x-content-type-options"), "nosniff");
    guest.get("/api/v1/sources/good/objects/o1/snapshot").await;
    let frames = site
        .asked()
        .iter()
        .filter(|h| h.contains("/cam.png"))
        .count();
    assert_eq!(frames, 1, "kept for some seconds");
    for id in ["html", "meta"] {
        let r = guest
            .get(&format!("/api/v1/sources/{id}/objects/o1/snapshot"))
            .await;
        assert_eq!(code(&r), refusal(503, "source_unavailable"), "{id}");
        assert!(!String::from_utf8_lossy(&r.body).contains("169.254"));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn who_sees_a_layer() {
    let site = Site::new().await;
    site.put("/list", records(12, 1, json!({})));
    let s = server(|_, _| ()).await;
    let mut owner = s.org("owner").await;
    let mut editor = s.user(&mut owner, "editor", "editor").await;
    let mut viewer = s.user(&mut owner, "viewer", "viewer").await;
    let mut key = s.key(&mut owner, json!({"scopes": ["search"]})).await;
    let mut stranger = s.org("stranger").await;
    let mut guest = s.client();
    add(&mut owner, &definition("office", &site.url("/list"))).await;
    sync(&mut owner, "office").await;

    let card = "/api/v1/sources/office/objects/o1";
    let patch = "/api/v1/sources/office";
    let ids = owner.get("/api/v1/users").await.json();
    let find = |l: &str| {
        let all = ids.as_array().unwrap();
        all.iter().find(|u| u["login"] == l).unwrap()["id"].clone()
    };
    // Internal: people of the first organization.
    for (access, want) in [
        (Value::Null, [200, 200, 200, 200, 404, 404]),
        (
            json!({"role": "editor", "users": null}),
            [200, 200, 404, 404, 404, 404],
        ),
        (
            json!({"role": "viewer", "users": [find("viewer"), find("owner")]}),
            [200, 404, 200, 404, 404, 404],
        ),
    ] {
        if !access.is_null() {
            let r = owner
                .json("PATCH", patch, json!({ "access": access }))
                .await;
            assert_eq!(r.status, 200, "{r:?}");
            assert_eq!(r.json()["access"], access);
        }
        let mut got = [0; 6];
        let all = [
            &mut owner,
            &mut editor,
            &mut viewer,
            &mut key,
            &mut stranger,
            &mut guest,
        ];
        for (c, got) in all.into_iter().zip(&mut got) {
            *got = c.get(card).await.status;
        }
        assert_eq!(got, want, "{access}");
    }
    let r = owner.json("PATCH", patch, json!({ "access": null })).await;
    assert_eq!((r.status, &r.json()["access"]), (200, &Value::Null));
    assert_eq!(guest.get(card).await.status, 200, "opened on purpose");

    // The settings are not for them, whatever the layer.
    assert_eq!(guest.get("/api/v1/sources").await.status, 401);
    assert_eq!(editor.get("/api/v1/sources").await.status, 403);
    assert_eq!(
        code(&stranger.get("/api/v1/sources").await),
        refusal(403, "data_locked")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn files_become_sources() {
    let s = server(|_, c| c.limits.import_bytes = 100_000).await;
    let mut c = s.org("owner").await;
    let mut import = async |query: &str, body: Vec<u8>| {
        let path = format!("/api/v1/sources/import?{query}");
        c.send("POST", &path, "application/octet-stream", body)
            .await
    };
    let terms = "license=CC-BY-4.0&attribution=Office";
    let csv = "id,name,lat,lon,floors\n1,Depot,43.2,76.9,2\n2,Garage,43.3,76.8,1\n";
    let r = import(&format!("name=Depots&format=csv&{terms}"), csv.into()).await;
    assert_eq!(r.status, 201, "{r:?}");
    let v = r.json();
    assert_eq!(
        (&v["current"]["objects"], &v["access"]),
        (&json!(2), &json!({"role": "viewer", "users": null}))
    );
    let id = v["definition"]["id"].as_str().unwrap().to_owned();

    let more = format!("{csv}3,Shop,43.4,76.7,1\n");
    let r = import(&format!("source={id}&format=csv"), more.into()).await;
    assert_eq!(
        (r.status, &r.json()["current"]["objects"]),
        (200, &json!(3)),
        "{r:?}"
    );

    let line = json!({"type": "FeatureCollection", "features": [{"type": "Feature",
        "properties": {"name": "Road"},
        "geometry": {"type": "LineString", "coordinates": [[76.0, 43.0], [77.0, 44.0]]}}]});
    let r = import(
        &format!("name=Roads&format=geojson&{terms}"),
        line.to_string().into(),
    )
    .await;
    assert_eq!(
        (r.status, &r.json()["definition"]["shape"]),
        (201, &json!("line")),
        "{r:?}"
    );
    let kml = r#"<kml><Document><Placemark><name>A</name><Point><coordinates>76.9,43.2</coordinates></Point></Placemark></Document></kml>"#;
    let r = import(&format!("name=Kml&format=kml&{terms}"), kml.into()).await;
    assert_eq!(r.status, 201, "{r:?}");
    let gpx = r#"<gpx><wpt lat="43.2" lon="76.9"><name>A</name></wpt></gpx>"#;
    let r = import(&format!("name=Gpx&format=gpx&{terms}"), gpx.into()).await;
    assert_eq!(r.status, 201, "{r:?}");

    let before = import("name=X&format=csv", csv.into()).await;
    assert_eq!(before.status, 400, "no license");
    let r = import(
        &format!("name=X&format=geojson&{terms}"),
        b"not json".to_vec(),
    )
    .await;
    assert_eq!(code(&r), refusal(400, "invalid_file"));
    let r = import(&format!("name=X&format=csv&{terms}"), vec![b'x'; 200_000]).await;
    assert_eq!(code(&r), refusal(413, "too_large"));
    let all = c.get("/api/v1/sources").await.json();
    let own = all
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["builtin"] == false);
    assert_eq!(own.count(), 4, "what failed left nothing");
    let r = c
        .post(&format!("/api/v1/sources/{id}/sync"), json!({}))
        .await;
    assert_eq!(code(&r), refusal(409, "no_request"));
}

#[tokio::test(flavor = "multi_thread")]
async fn themes_are_kept_and_checked() {
    let s = server(|_, _| ()).await;
    let mut c = s.org("owner").await;
    let t = json!({"names": {"ru": "Мои аптеки"}, "group": "services", "color": "#aa0000",
        "icon": "pill", "classes": ["pharmacy"], "source": null, "filter": {}, "min_zoom": 10,
        "access": null});
    let r = c.post("/api/v1/themes", t).await;
    assert_eq!(r.status, 201, "{r:?}");
    let id = r.json()["id"].as_str().unwrap().to_owned();
    assert!(id.starts_with("theme-"));
    let path = format!("/api/v1/themes/{id}");
    let r = c.json("PATCH", &path, json!({"min_zoom": 12})).await;
    assert_eq!(
        (&r.json()["min_zoom"], &r.json()["color"]),
        (&json!(12), &json!("#aa0000"))
    );
    let r = c.json("PATCH", &path, json!({"color": "red"})).await;
    assert_eq!(r.status, 400);
    assert_eq!(
        c.get("/api/v1/themes")
            .await
            .json()
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(c.delete(&path).await.status, 204);
    assert_eq!(c.delete(&path).await.status, 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_can_do_without_sources() {
    let s = TestServer::with(|_, c| {
        c.manage_data = true;
        c.sources = false;
    })
    .await;
    let mut c = s.org("owner").await;
    assert_eq!(c.get("/api/v1/sources").await.json(), json!([]));
    let d = definition("a", "http://127.0.0.1/");
    let r = c.post("/api/v1/sources", json!({ "definition": d })).await;
    assert_eq!(code(&r), refusal(409, "sources_off"));
    assert!(!s.config.engine_dir().exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_networks_stop_the_start() {
    let refused = async |f: fn(&mut Config)| {
        let dir = tempfile::tempdir().unwrap();
        let mut c = config(dir.path());
        c.mode = crate::Mode::AirGapped;
        c.internal_nets = vec!["10.0.0.0/8".parse().unwrap()];
        f(&mut c);
        start(c).await.is_err()
    };
    assert!(refused(|c| c.gateway = Some("http://proxy:3128".into())).await);
    assert!(refused(|c| c.updates_url = Some("https://8.8.8.8/hub".into())).await);
    assert!(refused(|c| c.internal_nets = vec!["0.0.0.0/0".parse().unwrap()]).await);
    fn ca(c: &mut Config) {
        let file = c.state_dir.with_extension("ca.pem");
        let k = rcgen::generate_simple_self_signed(vec!["ca".into()]).unwrap();
        std::fs::write(&file, k.cert.pem()).unwrap();
        c.internal_ca = Some(dataengine::net::Ca::read(&file).unwrap());
    }
    assert!(!refused(ca).await);
    // Trusted for nobody: a mistake.
    let alone = |c: &mut Config| {
        ca(c);
        c.internal_nets.clear();
        c.mode = crate::Mode::OnPremise;
    };
    assert!(refused(alone).await);
    assert!(!refused(|c| c.updates_url = Some("http://10.1.1.1/hub".into())).await);
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(f).await.unwrap()
}

/// Keys and layers survive a backup, a new encryption key and a restoration.
#[tokio::test(flavor = "multi_thread")]
async fn a_backup_has_the_sources() {
    let site = Site::new().await;
    site.put("/list", records(12, 1, json!({})));
    let s = server(|_, _| ()).await;
    let mut c = s.org("owner").await;
    let mut d = definition("office", &site.url("/list"));
    d["request"]["key_header"] = json!("X-Token");
    add(&mut c, &d).await;
    c.json("PUT", "/api/v1/sources/office/key", json!({ "key": KEY }))
        .await;
    sync(&mut c, "office").await;
    let (cfg, out) = (s.config.clone(), s.dir.path().join("copy"));
    let (c1, o1) = (cfg.clone(), out.clone());
    let info = blocking(move || backup::backup(&c1, &o1)).await.unwrap();
    let files: Vec<_> = info.engine.iter().map(|f| f.file.as_str()).collect();
    assert_eq!(files, ["engine.db", "sources/office.db"]);
    assert_eq!(c.delete("/api/v1/sources/office").await.status, 204);
    s.handle.shutdown().await;

    let (c1, o1) = (cfg.clone(), out.clone());
    blocking(move || backup::restore(&c1, &o1)).await.unwrap();
    let f = out.join("engine/sources/office.db");
    let mut b = std::fs::read(&f).unwrap();
    let middle = b.len() / 2;
    b[middle] ^= 1;
    std::fs::write(&f, b).unwrap();
    let (c1, o1) = (cfg.clone(), out.clone());
    let e = blocking(move || backup::restore(&c1, &o1))
        .await
        .unwrap_err();
    assert!(format!("{e:#}").contains("damaged"), "{e:#}");
    let c1 = cfg.clone();
    blocking(move || backup::rotate_keys(&c1, true))
        .await
        .unwrap();
    let handle = start(cfg.clone()).await.unwrap();
    let mut c = Client::new(handle.addr());
    let sign_in = json!({"login": "owner", "password": PASSWORD});
    assert_eq!(c.post("/api/v1/auth/login", sign_in).await.status, 200);
    let v = state(&mut c, "office").await;
    assert_eq!(
        (&v["has_key"], &v["current"]["objects"]),
        (&json!(true), &json!(12))
    );
    let run = sync(&mut c, "office").await;
    assert!(
        ["done", "unchanged"].contains(&run["state"].as_str().unwrap()),
        "{run}"
    );
    handle.shutdown().await;
}

/// Whatever is not built in is closed on every path until it is opened.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_becomes_public_by_itself() {
    let site = Site::new().await;
    site.put("/cam.png", PNG);
    let frame = json!({ "snapshot": site.url("/cam.png") });
    site.put("/list", records(12, 1, frame));
    let s = server(|_, c| c.mode = crate::Mode::OnPremise).await;
    let mut owner = s.org("owner").await;
    let mut viewer = s.user(&mut owner, "viewer", "viewer").await;
    let mut stranger = s.org("stranger").await;
    let mut key = s.key(&mut owner, json!({"scopes": ["search"]})).await;
    let mut guest = s.client();

    let mut d = definition("cams", &site.url("/list"));
    d["theme"] = json!("cameras");
    add(&mut owner, &d).await;
    sync(&mut owner, "cams").await;
    let on = json!({"enabled": true});
    let r = owner.json("PATCH", "/api/v1/sources/cams", on).await;
    assert_eq!(r.status, 200, "{r:?}");
    let csv = "id,name,lat,lon\n1,Depot,43.0,76.0\n";
    let path = "/api/v1/sources/import?name=Own&format=csv&license=CC0-1.0&attribution=Us";
    let kind = "application/octet-stream";
    let r = owner.send("POST", path, kind, csv.into()).await;
    let file = r.json()["definition"]["id"].as_str().unwrap().to_owned();
    let theme = json!({"names": {"ru": "Кадры"}, "group": "live", "color": "#aa0000",
        "icon": "camera", "source": "cams", "access": null});
    let theme = owner.post("/api/v1/themes", theme).await;
    assert_eq!(theme.status, 201, "{theme:?}");
    let theme = theme.json()["id"].as_str().unwrap().to_owned();

    let ids = ["cams".to_owned(), file.clone(), theme.clone()];
    let objects =
        format!("/api/v1/catalog/objects?bbox=60,40,80,50&zoom=5&layers=cams,{file},{theme}");
    let cards = [
        "/api/v1/sources/cams/objects/o1".to_owned(),
        "/api/v1/sources/cams/objects/o1/snapshot".to_owned(),
        format!("/api/v1/sources/{file}/objects/1"),
    ];
    let look = async |c: &mut Client| {
        let list = c.get("/api/v1/catalog").await;
        let list = String::from_utf8_lossy(&list.body).into_owned();
        let quoted = |id: &&String| list.contains(&format!("\"{id}\""));
        let listed = ids.iter().filter(quoted).count();
        let marks = c.get(&objects).await.json();
        let mut seen = 0;
        for card in &cards {
            seen += usize::from(c.get(card).await.status == 200);
        }
        (listed, marks["layers"].as_object().unwrap().len(), seen)
    };
    for (c, who) in [(&mut guest, "guest"), (&mut stranger, "stranger")] {
        assert_eq!(look(c).await, (0, 0, 0), "{who}");
    }
    for (c, who) in [
        (&mut owner, "owner"),
        (&mut viewer, "viewer"),
        (&mut key, "key"),
    ] {
        assert_eq!(look(c).await, (3, 3, 3), "{who}");
    }

    // Another definition does not open it, neither does a new file.
    d["names"] = json!({"ru": "Камеры"});
    let body = json!({ "definition": d });
    let r = owner.json("PATCH", "/api/v1/sources/cams", body).await;
    let closed = json!({"role": "viewer", "users": null});
    assert_eq!(r.json()["access"], closed);
    let again = format!("/api/v1/sources/import?source={file}&format=csv");
    let r = owner.send("POST", &again, kind, csv.into()).await;
    assert_eq!((r.status, &r.json()["access"]), (200, &closed), "{r:?}");
    assert_eq!(look(&mut guest).await, (0, 0, 0));

    for id in ["cams", &file] {
        let open = json!({ "access": null });
        let path = format!("/api/v1/sources/{id}");
        let r = owner.json("PATCH", &path, open).await;
        assert_eq!((r.status, &r.json()["access"]), (200, &Value::Null));
    }
    assert_eq!(look(&mut guest).await, (3, 3, 3), "opened on purpose");
    let log = owner.get("/api/v1/audit?limit=500").await.json();
    let log = log.as_array().unwrap();
    for id in ["cams", &file] {
        let e = log
            .iter()
            .find(|e| e["action"] == "source.access" && e["target"] == *id);
        assert_eq!(e.unwrap()["details"], json!({"role": null}));
    }
}

/// Pictures: the answer to who may see them comes before the picture.
#[tokio::test(flavor = "multi_thread")]
async fn pictures_of_a_source_are_closed_too() {
    let s = server(|_, _| ()).await;
    let mut owner = s.org("owner").await;
    let mut guest = s.client();
    let mut d = definition("photo", "http://127.0.0.1:9/wms");
    d["shape"] = json!("raster");
    d["request"]["format"] = json!("wms");
    d["raster"] = json!({"layer": "a", "min_zoom": 3, "max_zoom": 4});
    d["mapping"] = json!({});
    add(&mut owner, &d).await;
    let app = s.handle.app.clone();
    let p = crate::auth::Principal::Anonymous;
    let seen = tokio::task::spawn_blocking(move || app.shown_source("photo", &p).is_ok());
    assert!(!seen.await.unwrap());
    let r = guest.get("/api/v1/sources/photo/images/1/3/5/2").await;
    assert_eq!(code(&r), refusal(404, "not_found"));
}

/// What is read of sources is paid for by its size, and apart from the search.
#[tokio::test(flavor = "multi_thread")]
async fn large_sources_are_paid_for() {
    let site = Site::new().await;
    let all: Vec<Value> = (0..20_000)
        .map(|i| {
            json!({"id": format!("o{i}"), "v": 1, "name": "x",
            "lon": 50.0 + f64::from(i % 200) * 0.1, "lat": 41.0 + f64::from(i / 200) * 0.1})
        })
        .collect();
    site.put("/list", json!({ "list": all }).to_string());
    let s = server(|_, c| c.limits.user_heavy_per_min = 6).await; // a burst of 1
    let mut c = s.org("owner").await;
    add(&mut c, &definition("wells", &site.url("/list"))).await;
    assert_eq!(sync(&mut c, "wells").await["state"], "done");
    let objects = |bbox: &str| format!("/api/v1/catalog/objects?layers=wells&zoom=5&bbox={bbox}");
    let small = objects("50,41,50.5,41.3");
    // A map that is dragged: many small windows cost next to nothing.
    for _ in 0..40 {
        assert_eq!(c.get(&small).await.status, 200);
    }
    // A fifth of a request each; one comes back in ten seconds.
    let mut n = 0;
    let r = loop {
        let r = c.get(&objects("46,40,88,56")).await;
        if r.status != 200 {
            break r;
        }
        assert_eq!(r.json()["layers"]["wells"]["total"], 20_000);
        n += 1;
        assert!(n < 40);
    };
    assert!(n >= 5, "{n}");
    assert_eq!(code(&r), refusal(429, "rate_limited"));
    assert!(!r.header("retry-after").is_empty());
    // The layers of the map and the search are not concerned.
    let r = c
        .get("/api/v1/catalog/objects?layers=food&zoom=5&bbox=50,41,51,42")
        .await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_ne!(c.get("/api/v1/search?q=x").await.status, 429);
    let mut other = s.user(&mut c, "other", "editor").await;
    let words = format!("{small}&q=nothing");
    // Words are looked for in all objects, also where none is found.
    for n in 0.. {
        assert!(n < 40);
        if other.get(&words).await.status == 429 {
            assert!(n >= 5, "{n}");
            break;
        }
    }
}

/// Sources that keep their threads busy do not keep those of the search.
#[tokio::test(flavor = "multi_thread")]
async fn sources_have_threads_of_their_own() {
    let site = Site::new().await;
    site.put("/list", records(3, 1, json!({})));
    let s = server(|_, c| c.limits.search_timeout = Duration::from_secs(1)).await;
    let mut c = s.org("owner").await;
    add(&mut c, &definition("wells", &site.url("/list"))).await;
    assert_eq!(sync(&mut c, "wells").await["state"], "done");
    let app = s.handle.app.clone();
    let (release, gate) = std::sync::mpsc::channel::<()>();
    let gate = Arc::new(std::sync::Mutex::new(gate));
    for _ in 0..4 {
        let (app, gate) = (app.clone(), gate.clone());
        tokio::spawn(async move {
            let wait = move || drop(gate.lock().map(|g| g.recv()));
            app.source_pool.run(wait).await
        });
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    let path = "/api/v1/catalog/objects?zoom=5&bbox=70,41,80,45&layers=";
    let r = c.get(&format!("{path}wells")).await;
    assert_eq!(code(&r), refusal(503, "timeout"));
    assert_eq!(c.get(&format!("{path}food")).await.status, 200);
    assert_eq!(c.get("/api/v1/catalog").await.status, 200);
    drop(release);
}
