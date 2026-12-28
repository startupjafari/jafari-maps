//! Places, layers, web files, headers, privacy of the logs.

use super::*;
use std::io::Write;
use std::sync::{Arc, Mutex, OnceLock};

fn state_bytes(s: &TestServer) -> Vec<u8> {
    let mut all = Vec::new();
    for e in std::fs::read_dir(&s.config.state_dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_file() {
            all.extend(std::fs::read(p).unwrap());
        }
    }
    all
}

fn contains(hay: &[u8], needle: &str) -> bool {
    hay.windows(needle.len()).any(|w| w == needle.as_bytes())
}

#[tokio::test(flavor = "multi_thread")]
async fn places_live_encrypted() {
    let s = TestServer::with(|_, c| c.limits.places_per_user = 2).await;
    let mut c = s.org("owner").await;
    let body = json!({"name": "Тайное место", "note": "ключ под ковриком",
                      "position": [76.945465, 43.238949], "color": "blue"});
    let r = c.post("/api/v1/places", body).await;
    assert_eq!(r.status, 201);
    let path = format!("/api/v1/places/{}", r.json()["id"].as_str().unwrap());
    let r = c
        .json("PATCH", &path, json!({"note": "", "color": null}))
        .await
        .json();
    assert_eq!(
        (r["name"].as_str(), r["note"].as_str()),
        (Some("Тайное место"), Some(""))
    );
    assert_eq!(r["color"], Value::Null);
    assert_eq!(r["position"], json!([76.945465, 43.238949]));
    for bad in [
        json!({"name": "", "position": [1, 2]}),
        json!({"name": "x", "position": [1, 200]}),
        json!({"name": "x", "position": [1]}),
        json!({"name": "x", "position": [1, 2], "color": "url(x)"}),
        json!({"name": "x".repeat(121), "position": [1, 2]}),
    ] {
        assert_eq!(
            c.post("/api/v1/places", bad.clone()).await.status,
            400,
            "{bad}"
        );
    }
    let raw = state_bytes(&s);
    assert!(contains(&raw, "owner"), "the test looks at the right files");
    for secret in ["Тайное", "ковриком", "76.945465", PASSWORD] {
        assert!(!contains(&raw, secret), "{secret} is stored in the clear");
    }
    let small = json!({"name": "x", "position": [1, 2]});
    assert_eq!(c.post("/api/v1/places", small.clone()).await.status, 201);
    assert_eq!(
        c.post("/api/v1/places", small).await.code(),
        "quota_exceeded"
    );
    assert_eq!(c.delete(&path).await.status, 204);
    assert_eq!(c.delete(&path).await.status, 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn layers_are_checked_stored_and_encrypted() {
    let s = TestServer::with(|_, c| {
        c.limits.layer_bytes = 200_000;
        c.limits.layers_per_org = 2;
    })
    .await;
    let mut c = s.org("owner").await;
    let r = c.post("/api/v1/layers", point_layer("Склады")).await;
    assert_eq!((r.status, r.json()["features"].as_u64()), (201, Some(1)));
    let path = format!("/api/v1/layers/{}", r.json()["id"].as_str().unwrap());
    let got = c.get(&path).await;
    assert_eq!(got.header("content-type"), "application/geo+json");
    assert_eq!(got.header("cache-control"), "no-store");
    assert_eq!(got.json(), point_layer("Склады"));
    let raw = state_bytes(&s);
    for secret in ["Склады", "Secret depot", "43.238949"] {
        assert!(!contains(&raw, secret), "{secret} is stored in the clear");
    }
    let r = c.json("PUT", &path, point_layer("Другое")).await;
    assert_eq!((r.status, r.json()["name"].as_str()), (200, Some("Другое")));
    assert_eq!(c.get(&path).await.json()["name"], "Другое");

    let r = c
        .post("/api/v1/layers", json!({"type": "FeatureCollection"}))
        .await;
    assert_eq!((r.status, r.code().as_str()), (400, "invalid_layer"));
    let r = c
        .send("POST", "/api/v1/layers", "text/plain", b"{}".to_vec())
        .await;
    assert_eq!(r.code(), "unsupported_media_type");
    let r = c
        .send(
            "POST",
            "/api/v1/layers",
            "application/geo+json",
            vec![b' '; 200_001],
        )
        .await;
    assert_eq!((r.status, r.code().as_str()), (413, "too_large"));
    assert_eq!(c.post("/api/v1/layers", point_layer("2")).await.status, 201);
    assert_eq!(
        c.post("/api/v1/layers", point_layer("3")).await.code(),
        "quota_exceeded"
    );
    assert_eq!(c.delete(&path).await.status, 204);
    assert_eq!(c.get(&path).await.status, 404);

    // Ordinary requests have a much smaller limit, and errors do not quote.
    let r = c
        .post(
            "/api/v1/places",
            json!({"name": "x".repeat(70_000), "position": [1, 2]}),
        )
        .await;
    assert_eq!((r.status, r.code().as_str()), (413, "too_large"));
    let r = c
        .post(
            "/api/v1/places",
            json!({"name": "x", "position": "76.945465"}),
        )
        .await;
    assert_eq!(r.status, 400);
    assert!(!contains(&r.body, "76.9"));
}

#[tokio::test(flavor = "multi_thread")]
async fn web_application_is_served_from_a_directory() {
    let s = TestServer::with(|dir, c| {
        let web = dir.join("web");
        std::fs::create_dir_all(web.join("assets")).unwrap();
        let put = |name: &str, data: &[u8]| std::fs::write(web.join(name), data).unwrap();
        put("index.html", b"<!doctype html>app");
        put("assets/e.wasm", b"\0asm");
        put("assets/a.js", b"plain js");
        put("assets/a.js.br", b"brotli js");
        put("assets/a.js.gz", b"gzip js");
        put(".env", b"SECRET");
        std::fs::write(dir.join("outside.txt"), "SECRET").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.join("outside.txt"), web.join("link.txt")).unwrap();
        c.web_dir = Some(web);
    })
    .await;
    let mut c = s.client();
    for page in ["/", "/index.html", "/route/to/somewhere"] {
        let r = c.get(page).await;
        assert_eq!(
            (r.status, &r.body[..]),
            (200, &b"<!doctype html>app"[..]),
            "{page}"
        );
        assert_eq!(r.header("content-type"), "text/html; charset=utf-8");
        assert_eq!(r.header("cache-control"), "no-cache");
        let csp = r.header("content-security-policy");
        assert!(
            csp.contains("script-src 'self' 'wasm-unsafe-eval';"),
            "{csp}"
        );
        assert!(csp.contains("frame-ancestors 'none'"));
        assert_eq!(r.header("x-content-type-options"), "nosniff");
        assert!(
            r.header("strict-transport-security").is_empty(),
            "no TLS here"
        );
        let tag = r.header("etag").to_owned();
        let r = s.client().header("if-none-match", &tag).get(page).await;
        assert_eq!((r.status, r.body.len()), (304, 0));
    }
    let r = c.get("/assets/e.wasm").await;
    assert_eq!(r.header("content-type"), "application/wasm");
    assert!(r.header("cache-control").contains("immutable"));
    for (accept, body, coding) in [
        ("br, gzip", "brotli js", "br"),
        ("gzip", "gzip js", "gzip"),
        ("identity", "plain js", ""),
    ] {
        let r = s
            .client()
            .header("accept-encoding", accept)
            .get("/assets/a.js")
            .await;
        assert_eq!(
            (&r.body[..], r.header("content-encoding")),
            (body.as_bytes(), coding)
        );
        assert_eq!(r.header("content-type"), "text/javascript; charset=utf-8");
        assert!(
            r.headers
                .get_all("vary")
                .iter()
                .any(|v| v == "Accept-Encoding")
        );
    }
    for bad in [
        "/assets/no.js",
        "/../outside.txt",
        "/%2e%2e/outside.txt",
        "/.env",
        "/link.txt",
    ] {
        let r = c.get(bad).await;
        assert_eq!(r.status, 404, "{bad}");
        assert!(!contains(&r.body, "SECRET"));
    }
    // The API never answers with the page.
    let r = c.get("/api/v1/nothing").await;
    assert_eq!((r.status, r.code().as_str()), (404, "not_found"));
    let r = c.json("PATCH", "/api/v1/datasets", json!({})).await;
    assert_eq!((r.status, r.code().as_str()), (405, "method_not_allowed"));
    let r = c.send("HEAD", "/", "", vec![]).await;
    assert_eq!((r.status, r.body.len()), (200, 0));
}

#[derive(Clone, Default)]
pub struct Capture(pub Arc<Mutex<Vec<u8>>>);

impl Write for Capture {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Everything logged at the most talkative level by this process.
pub fn captured_logs() -> &'static Capture {
    static LOGS: OnceLock<Capture> = OnceLock::new();
    LOGS.get_or_init(|| {
        let logs = Capture::default();
        let writer = logs.clone();
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_writer(move || writer.clone())
            .init();
        logs
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn positions_and_queries_stay_out_of_logs_audit_and_metrics() {
    let logs = captured_logs();
    let s =
        TestServer::with(|dir, _| super::mapdata::publish_full(&dir.join("data"), "kz", "1")).await;
    let mut c = s.org("owner").await;
    let lat = "43.7654321";
    let lon = "76.1234567";
    let word = "Zhuldyzaeva";
    for path in [
        format!("/api/v1/search?q={word}&lat={lat}&lon={lon}"),
        format!("/api/v1/search?q={word}&lat={lat}"),
        format!("/api/v1/search?q={word}&bbox={lon},{lat},{lon}"),
        format!("/api/v1/reverse?lat={lat}&lon={lon}"),
        format!("/api/v1/reverse?lat={lat}&lon={lon}x"),
        "/api/v1/tiles/kz/1/4/11/7654321".to_owned(),
        "/api/v1/tiles/kz/1/14/11111/7777".to_owned(),
        "/api/v1/terrain/kz/1/14/11111/7777".to_owned(),
        format!("/{word}/{lat}"),
    ] {
        let r = c.get(&path).await;
        assert!(r.status < 500, "{path}: {r:?}");
        assert!(
            !contains(&r.body, word) && !contains(&r.body, lat),
            "{path}"
        );
    }
    let at: Value = serde_json::from_str(&format!("[{lon},{lat}]")).unwrap();
    for body in [
        json!({"profile": "car", "points": [at, at]}),
        json!({"profile": word, "points": [at, at]}),
        json!({"profile": "car", "points": [at, at, word]}),
    ] {
        let r = c.post("/api/v1/route", body).await;
        assert!(!contains(&r.body, word) && !contains(&r.body, "7654321"));
    }
    for body in [json!({"points": [at]}), json!({"points": [at, word]})] {
        let r = c.post("/api/v1/elevation", body).await;
        assert!(!contains(&r.body, word) && !contains(&r.body, "7654321"));
    }
    let r = c
        .post("/api/v1/places", json!({"name": word, "position": at}))
        .await;
    assert_eq!(r.status, 201);
    let mut layer = point_layer(word);
    layer["features"][0]["geometry"]["coordinates"] = at.clone();
    assert_eq!(c.post("/api/v1/layers", layer).await.status, 201);
    // People type passwords into the login field.
    c.post(
        "/api/v1/auth/login",
        json!({"login": word, "password": "wrong password"}),
    )
    .await;

    let metrics = c.get("/metrics").await;
    assert_eq!(metrics.status, 200);
    let audit = c.get("/api/v1/audit?limit=500").await;
    let logged = logs.0.lock().unwrap().clone();
    assert!(
        contains(&logged, "/api/v1/search"),
        "the access log is captured"
    );
    assert!(contains(&metrics.body, "route=\"/api/v1/search\""));
    assert!(contains(&audit.body, "layer.create"));
    let database = state_bytes(&s);
    for (name, text) in [
        ("log", &logged[..]),
        ("audit", &audit.body[..]),
        ("metrics", &metrics.body[..]),
        ("database", &database[..]),
    ] {
        for secret in [word, "43.76543", "76.12345", "7654321", "/11111/", PASSWORD] {
            assert!(!contains(text, secret), "{secret} is in the {name}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn metrics_are_not_public() {
    let s = TestServer::new().await;
    let mut proxied = s.client().header("x-forwarded-for", "198.51.100.1");
    assert_eq!(proxied.get("/metrics").await.status, 401);
    // The name of another site that was pointed at this machine.
    for (host, status) in [
        ("rebound.example", 401),
        ("rebound.example:8080", 401),
        ("127.0.0.1", 200),
        ("localhost:8080", 200),
        ("[::1]:8080", 200),
    ] {
        let mut r = s.client().request("GET", "/metrics", "", vec![]);
        r.headers_mut().insert("host", host.parse().unwrap());
        let io = tokio::net::TcpStream::connect(s.handle.addr())
            .await
            .unwrap();
        let r = super::client::exchange(io, r).await;
        assert_eq!(r.status, status, "{host}");
    }
    let s = TestServer::with(|_, c| c.metrics_token = Some("m3tr1cs".into())).await;
    assert_eq!(s.client().get("/metrics").await.status, 401);
    assert_eq!(s.client().bearer("wrong").get("/metrics").await.status, 401);
    let r = s.client().bearer("m3tr1cs").get("/metrics").await;
    assert_eq!(r.status, 200);
    assert!(contains(&r.body, "\njmaps_connections "));
}
