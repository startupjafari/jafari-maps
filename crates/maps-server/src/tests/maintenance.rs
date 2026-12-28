//! Backup, restore, key rotation, tamper detection, TLS, shutdown.

use super::client::exchange;
use super::*;
use rusqlite::Connection;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(f).await.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn backup_restore_and_key_rotation() {
    let s = TestServer::new().await;
    let mut c = s.org("owner").await;
    let place = json!({"name": "Before", "position": [76.9, 43.2]});
    assert_eq!(c.post("/api/v1/places", place).await.status, 201);
    assert_eq!(
        c.post("/api/v1/layers", point_layer("Layer")).await.status,
        201
    );
    let plan = briefs::plan(true, &[]);
    assert_eq!(c.json("PUT", briefs::PLAN, plan.clone()).await.status, 200);
    briefs::hour_comes(&s);
    assert_eq!(briefs::make(&s.handle.app).await, 1);

    let (cfg, out) = (s.config.clone(), s.dir.path().join("backups/one"));
    let (c1, o1) = (cfg.clone(), out.clone());
    let info = blocking(move || backup::backup(&c1, &o1)).await.unwrap();
    assert_eq!(info.key_ids, [1]);
    let mut names: Vec<_> = std::fs::read_dir(&out)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["backup.json", "maps.db"], "no key and no leftovers");
    let (c1, o1) = (cfg.clone(), out.clone());
    assert!(
        blocking(move || backup::backup(&c1, &o1)).await.is_err(),
        "never overwrites"
    );

    // Changes after the backup.
    let after = json!({"name": "After", "position": [1, 2]});
    assert_eq!(c.post("/api/v1/places", after).await.status, 201);
    let (c1, o1) = (cfg.clone(), out.clone());
    let e = blocking(move || backup::restore(&c1, &o1))
        .await
        .unwrap_err();
    assert!(format!("{e:#}").contains("in use"), "{e:#}");
    let c1 = cfg.clone();
    assert!(
        blocking(move || backup::rotate_keys(&c1, true))
            .await
            .is_err()
    );
    s.handle.shutdown().await;

    // A new key; the old one stays because the backup needs it.
    let c1 = cfg.clone();
    // Two secrets, two places, name and body of one layer, a plan and a brief.
    assert_eq!(
        blocking(move || backup::rotate_keys(&c1, false))
            .await
            .unwrap(),
        8
    );
    let handle = start(cfg.clone()).await.unwrap();
    let mut c = Client {
        addr: handle.addr(),
        origin: Some(format!("http://{}", handle.addr())),
        ..c
    };
    let list = c.get("/api/v1/places").await.json();
    assert_eq!(
        list.as_array().unwrap().len(),
        2,
        "sessions and data survive: {list}"
    );
    let mut kept = plan.clone();
    kept["mail"] = json!(false);
    kept["lang"] = json!("ru");
    assert_eq!(c.get(briefs::PLAN).await.json()["plan"], kept);
    let days = c.get("/api/v1/briefs").await.json();
    let brief = format!("/api/v1/briefs/{}", days[0]["day"].as_str().unwrap());
    assert_eq!(c.get(&brief).await.json()["objects"], 1);
    handle.shutdown().await;

    let (c1, o1) = (cfg.clone(), out.clone());
    let kept = blocking(move || backup::restore(&c1, &o1))
        .await
        .unwrap()
        .unwrap();
    assert!(kept.exists());
    let handle = start(cfg.clone()).await.unwrap();
    let mut c = Client::new(handle.addr());
    c.cookies.clear();
    assert!(handle.setup_token().is_none());
    let r = c
        .post(
            "/api/v1/auth/login",
            json!({"login": "owner", "password": PASSWORD}),
        )
        .await;
    assert_eq!(r.status, 200);
    let list = c.get("/api/v1/places").await.json();
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["name"], "Before");
    let layers = c.get("/api/v1/layers").await.json();
    assert_eq!(layers[0]["name"], "Layer");
    handle.shutdown().await;
    let c1 = cfg.clone();
    assert!(blocking(move || backup::verify_audit(&c1)).await.unwrap() > 3);

    // Without the old key the old backup is unreadable, and says so.
    let c1 = cfg.clone();
    blocking(move || backup::rotate_keys(&c1, true))
        .await
        .unwrap();
    let db = std::fs::read(cfg.database()).unwrap();
    let (c1, o1) = (cfg.clone(), out.clone());
    let e = blocking(move || backup::restore(&c1, &o1))
        .await
        .unwrap_err();
    assert!(format!("{e:#}").contains("key"), "{e:#}");
    assert_eq!(
        std::fs::read(cfg.database()).unwrap(),
        db,
        "nothing was replaced"
    );

    // A damaged backup is refused.
    let mut b = std::fs::read(out.join("maps.db")).unwrap();
    let middle = b.len() / 2;
    b[middle] ^= 1;
    std::fs::write(out.join("maps.db"), b).unwrap();
    let e = blocking(move || backup::restore(&cfg, &out))
        .await
        .unwrap_err();
    assert!(format!("{e:#}").contains("damaged"), "{e:#}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_key_is_noticed_at_start() {
    let s = TestServer::new().await;
    s.org("owner").await;
    s.handle.shutdown().await;
    let key = s.config.state_dir.join("master.key");
    let saved = std::fs::read(&key).unwrap();
    std::fs::remove_file(&key).unwrap();
    let e = start(s.config.clone()).await.err().unwrap();
    assert!(format!("{e:#}").contains("key file"), "{e:#}");
    assert!(!key.exists(), "no new key may hide the loss");
    std::fs::write(&key, format!("1:{}=", "A".repeat(43))).unwrap();
    let e = start(s.config.clone()).await.err().unwrap();
    assert!(format!("{e:#}").contains("does not fit"), "{e:#}");
    std::fs::write(&key, saved).unwrap();
    start(s.config.clone()).await.unwrap().shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn altering_the_audit_log_is_detected() {
    type Attack = &'static [&'static str];
    let attacks: [Attack; 4] = [
        &[
            "DROP TRIGGER audit_no_update",
            "UPDATE audit SET ip = '1.1.1.1' WHERE seq = 2",
        ],
        &[
            "DROP TRIGGER audit_no_delete",
            "DELETE FROM audit WHERE seq = 2",
        ],
        &[
            "DROP TRIGGER audit_no_delete",
            "DELETE FROM audit WHERE seq = (SELECT max(seq) FROM audit)",
        ],
        &[
            "DROP TRIGGER audit_no_delete",
            "DELETE FROM audit",
            "DELETE FROM meta WHERE key = 'audit_head'",
            "INSERT INTO audit VALUES (1, 0, NULL, 'system', NULL, NULL, 'x', NULL, NULL, '{}', x'00')",
        ],
    ];
    for sql in attacks {
        let s = TestServer::new().await;
        let mut c = s.org("owner").await;
        c.post("/api/v1/auth/logout", json!({})).await;
        s.handle.shutdown().await;
        let cfg = s.config.clone();
        blocking(move || {
            assert!(backup::verify_audit(&cfg).unwrap() >= 3);
            let db = Connection::open(cfg.database()).unwrap();
            for q in ["UPDATE audit SET ip = ''", "DELETE FROM audit"] {
                let e = db.execute(q, []).unwrap_err().to_string();
                assert!(e.contains("append-only"), "{e}");
            }
            for q in sql {
                db.execute(q, []).unwrap();
            }
            drop(db);
            let e = backup::verify_audit(&cfg).unwrap_err();
            assert!(e.to_string().contains("altered"), "{sql:?}: {e}");
        })
        .await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn tls_sessions_and_certificate_renewal() {
    let make = |dir: &Path| {
        let ck = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
        std::fs::write(dir.join("cert.pem"), ck.cert.pem()).unwrap();
        std::fs::write(dir.join("key.pem"), ck.signing_key.serialize_pem()).unwrap();
        ck.cert.der().clone()
    };
    let mut der = None;
    let s = TestServer::with(|dir, c| {
        der = Some(make(dir));
        c.tls = Some(crate::Tls {
            cert: dir.join("cert.pem"),
            key: dir.join("key.pem"),
        });
        c.reload_interval = Duration::from_millis(100);
    })
    .await;
    let addr = s.handle.addr();
    let request = async |der: &rustls::pki_types::CertificateDer<'static>| {
        let mut roots = rustls::RootCertStore::empty();
        roots.add(der.clone()).unwrap();
        #[allow(deprecated, reason = "the same provider as in the server")]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let tcp = tokio::net::TcpStream::connect(addr).await.unwrap();
        let tls = tokio_rustls::TlsConnector::from(Arc::new(config))
            .connect("localhost".try_into().unwrap(), tcp)
            .await
            .ok()?;
        let mut c = Client::new(addr);
        c.origin = Some(format!("https://{addr}"));
        let token = s.handle.setup_token().unwrap();
        let body = json!({"token": token, "organization": "O", "login": "owner", "name": "N",
                          "password": PASSWORD});
        let req = c.request(
            "POST",
            "/api/v1/auth/setup",
            "application/json",
            body.to_string().into(),
        );
        Some(exchange(tls, req).await)
    };
    let old = der.unwrap();
    let r = request(&old).await.unwrap();
    assert_eq!(r.status, 201, "{r:?}");
    let cookie = r.header("set-cookie");
    assert!(
        cookie.starts_with("__Host-jmaps_session=") && cookie.ends_with("; Secure"),
        "{cookie}"
    );
    assert_eq!(r.header("strict-transport-security"), "max-age=31536000");

    let new = make(s.dir.path());
    let mut renewed = None;
    for _ in 0..50 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        renewed = request(&new).await;
        if renewed.is_some() {
            break;
        }
    }
    assert_eq!(renewed.expect("the new certificate is used").status, 409);
    assert!(request(&old).await.is_none(), "the old one is not");
}

#[tokio::test(flavor = "multi_thread")]
async fn shutdown_waits_for_running_requests() {
    let s = TestServer::new().await;
    let addr = s.handle.addr();
    let mut io = tokio::net::TcpStream::connect(addr).await.unwrap();
    let body = r#"{"login": "nobody", "password": "x"}"#;
    let head = format!(
        "POST /api/v1/auth/login HTTP/1.1\r\nhost: {addr}\r\ncontent-type: application/json\r\n\
         content-length: {}\r\n\r\n",
        body.len()
    );
    io.write_all(head.as_bytes()).await.unwrap();
    io.write_all(&body.as_bytes()[..10]).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let done = tokio::spawn(s.handle.shutdown());
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!done.is_finished());
    assert!(
        tokio::net::TcpStream::connect(addr).await.is_err(),
        "no new connections"
    );
    io.write_all(&body.as_bytes()[10..]).await.unwrap();
    let mut reply = String::new();
    io.read_to_string(&mut reply).await.unwrap();
    assert!(reply.starts_with("HTTP/1.1 401"), "{reply}");
    done.await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn slow_clients_and_too_many_connections_are_dropped() {
    let s = TestServer::with(|_, c| {
        c.limits.max_connections = 2;
        c.limits.header_timeout = Duration::from_millis(300);
        c.limits.request_timeout = Duration::from_millis(600);
    })
    .await;
    let addr = s.handle.addr();
    let mut slow = tokio::net::TcpStream::connect(addr).await.unwrap();
    slow.write_all(b"GET / HT").await.unwrap();
    let mut stuck = tokio::net::TcpStream::connect(addr).await.unwrap();
    stuck
        .write_all(b"POST /api/v1/auth/login HTTP/1.1\r\nhost: x\r\ncontent-type: application/json\r\ncontent-length: 50\r\n\r\n{")
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let mut third = tokio::net::TcpStream::connect(addr).await.unwrap();
    let mut buf = Vec::new();
    let refused =
        tokio::time::timeout(Duration::from_millis(150), third.read_to_end(&mut buf)).await;
    assert!(refused.is_ok() && buf.is_empty());
    let mut buf = Vec::new();
    tokio::time::timeout(Duration::from_secs(3), slow.read_to_end(&mut buf))
        .await
        .expect("a header that never ends closes the connection")
        .unwrap();
    let mut buf = [0; 12];
    tokio::time::timeout(Duration::from_secs(3), stuck.read_exact(&mut buf))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(&buf, b"HTTP/1.1 503");
}

/// A client of HTTP/2 that only answers pings used to stay for ever.
#[tokio::test(flavor = "multi_thread")]
async fn an_idle_http2_connection_is_closed() {
    const PING: [u8; 9] = [0, 0, 8, 6, 0, 0, 0, 0, 0];
    let s = TestServer::with(|_, c| {
        c.limits.idle_timeout = Duration::from_millis(400);
    })
    .await;
    let mut c = tokio::net::TcpStream::connect(s.handle.addr())
        .await
        .unwrap();
    c.write_all(b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n\0\0\0\x04\0\0\0\0\0")
        .await
        .unwrap();
    let end = tokio::time::Instant::now() + Duration::from_secs(5);
    let mut buf = [0; 256];
    loop {
        // Busy with pings all the time.
        let _ = c.write_all(&[&PING[..], &[7; 8]].concat()).await;
        match tokio::time::timeout(Duration::from_millis(50), c.read(&mut buf)).await {
            Ok(Ok(0) | Err(_)) => break,
            _ => assert!(tokio::time::Instant::now() < end, "still open"),
        }
    }
}

/// An answer that takes longer than a connection may idle is not cut.
#[tokio::test(flavor = "multi_thread")]
async fn a_long_answer_is_not_idleness() {
    struct Slow(usize, std::pin::Pin<Box<tokio::time::Sleep>>);
    let pause = || Box::pin(tokio::time::sleep(Duration::from_millis(150)));
    impl axum::body::HttpBody for Slow {
        type Data = hyper::body::Bytes;
        type Error = std::convert::Infallible;
        fn poll_frame(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<Option<Result<hyper::body::Frame<Self::Data>, Self::Error>>> {
            if self.0 == 0 {
                return std::task::Poll::Ready(None);
            }
            std::task::ready!(self.1.as_mut().poll(cx));
            self.0 -= 1;
            let next = tokio::time::Instant::now() + Duration::from_millis(150);
            self.1.as_mut().reset(next);
            std::task::Poll::Ready(Some(Ok(hyper::body::Frame::data("part ".into()))))
        }
    }
    let handler = move || async move { axum::body::Body::new(Slow(8, pause())) };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::watch::channel(false);
    let server = tokio::spawn(crate::serve::run(
        listener,
        None,
        axum::Router::new().route("/", axum::routing::get(handler)),
        crate::serve::Gate {
            limits: crate::Limits {
                idle_timeout: Duration::from_millis(200),
                ..crate::Limits::default()
            },
            proxies: Vec::new(),
            permits: Arc::new(tokio::sync::Semaphore::new(8)),
            metrics: Arc::default(),
        },
        stopped,
    ));
    let r = Client::new(addr).request("GET", "/", "", vec![]);
    let io = tokio::net::TcpStream::connect(addr).await.unwrap();
    let r = exchange(io, r).await;
    assert_eq!(&r.body[..], "part ".repeat(8).as_bytes());
    stop.send(true).unwrap();
    server.await.unwrap();
}

/// One address cannot take every connection; the others are still served.
#[tokio::test(flavor = "multi_thread")]
async fn one_address_does_not_take_all_connections() {
    let s = TestServer::with(|_, c| c.limits.ip_connections = 2).await;
    let addr = s.handle.addr();
    let mut held = Vec::new();
    for _ in 0..2 {
        held.push(tokio::net::TcpStream::connect(addr).await.unwrap());
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    let mut third = tokio::net::TcpStream::connect(addr).await.unwrap();
    let mut buf = [0; 8];
    let got = tokio::time::timeout(Duration::from_secs(5), third.read(&mut buf)).await;
    assert!(matches!(got, Ok(Ok(0) | Err(_))), "{got:?}");
    held.clear();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(s.client().get("/healthz").await.status, 200);
}

/// What stops expensive work when its client leaves, see [`crate::pool`].
#[tokio::test(flavor = "multi_thread")]
async fn a_request_is_dropped_with_its_connection() {
    struct Told(Option<tokio::sync::oneshot::Sender<()>>);
    impl Drop for Told {
        fn drop(&mut self) {
            let _ = self.0.take().unwrap().send(());
        }
    }
    let (began, wait_begin) = tokio::sync::oneshot::channel();
    let (dropped, wait_drop) = tokio::sync::oneshot::channel();
    let both = Arc::new(std::sync::Mutex::new(Some((began, Told(Some(dropped))))));
    let handler = move || async move {
        let (began, _told) = both.lock().unwrap().take().unwrap();
        began.send(()).unwrap();
        std::future::pending::<()>().await;
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::watch::channel(false);
    let server = tokio::spawn(crate::serve::run(
        listener,
        None,
        axum::Router::new().route("/", axum::routing::get(handler)),
        crate::serve::Gate {
            limits: crate::Limits::default(),
            proxies: Vec::new(),
            permits: Arc::new(tokio::sync::Semaphore::new(8)),
            metrics: Arc::default(),
        },
        stopped,
    ));
    let mut io = tokio::net::TcpStream::connect(addr).await.unwrap();
    io.write_all(b"GET / HTTP/1.1\r\nhost: x\r\n\r\n")
        .await
        .unwrap();
    wait_begin.await.unwrap();
    drop(io);
    tokio::time::timeout(Duration::from_secs(5), wait_drop)
        .await
        .expect("the handler goes with the connection")
        .unwrap();
    stop.send(true).unwrap();
    server.await.unwrap();
}

/// A database of the first schema, made by the version that had it.
fn first_schema() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/tests/fixtures/schema1")
}

async fn check_first_schema(cfg: &Config) {
    let handle = start(cfg.clone()).await.unwrap();
    assert!(handle.setup_token().is_none());
    let mut c = Client::new(handle.addr());
    let sign_in = json!({"login": "owner", "password": PASSWORD});
    let r = c.post("/api/v1/auth/login", sign_in).await;
    assert_eq!(r.status, 200, "{r:?}");
    let user = &r.json()["user"];
    assert_eq!(
        (&user["totp"], &user["origin"]),
        (&json!(false), &json!("local"))
    );
    let places = c.get("/api/v1/places").await.json();
    assert_eq!(places[0]["name"], "Before");
    let layers = c.get("/api/v1/layers").await.json();
    assert_eq!(layers[0]["name"], "Layer");
    assert_eq!(
        layers[0]["access"],
        json!({"role": "viewer", "users": null})
    );
    let mut aida = Client::new(handle.addr());
    let sign_in = json!({"login": "aida", "password": PASSWORD});
    assert_eq!(aida.post("/api/v1/auth/login", sign_in).await.status, 200);
    let path = format!("/api/v1/layers/{}", layers[0]["id"].as_str().unwrap());
    let body = aida.get(&path).await.json();
    assert_eq!(body["features"][0]["properties"]["title"], "Secret depot");
    let mut key =
        Client::new(handle.addr()).bearer("jmk_Lss1YOLp91kkfTBYNHbzL3qTvhX291nM7Q-I9rVwD9k");
    assert_eq!(key.get(&path).await.status, 200);
    let access = json!({"access": {"role": "editor", "users": null}});
    assert_eq!(c.json("PATCH", &path, access).await.status, 200);
    assert_eq!(key.get(&path).await.status, 404);
    handle.shutdown().await;
    let c1 = cfg.clone();
    assert!(blocking(move || backup::verify_audit(&c1)).await.unwrap() > 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_database_of_the_first_schema_is_upgraded() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = config(dir.path());
    std::fs::create_dir_all(&cfg.state_dir).unwrap();
    for f in ["maps.db", "master.key"] {
        std::fs::copy(first_schema().join(f), cfg.state_dir.join(f)).unwrap();
        let mode = std::os::unix::fs::PermissionsExt::from_mode(0o600);
        std::fs::set_permissions(cfg.state_dir.join(f), mode).unwrap();
    }
    check_first_schema(&cfg).await;
    // The second opening changes nothing more.
    let c1 = cfg.clone();
    let entries = blocking(move || backup::verify_audit(&c1)).await.unwrap();
    let c1 = cfg.clone();
    assert_eq!(
        blocking(move || backup::verify_audit(&c1)).await.unwrap(),
        entries
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_backup_of_the_first_schema_is_restored() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = config(dir.path());
    std::fs::create_dir_all(&cfg.state_dir).unwrap();
    let key = cfg.state_dir.join("master.key");
    std::fs::copy(first_schema().join("master.key"), &key).unwrap();
    let mode = std::os::unix::fs::PermissionsExt::from_mode(0o600);
    std::fs::set_permissions(&key, mode).unwrap();
    let c1 = cfg.clone();
    blocking(move || backup::restore(&c1, &first_schema()))
        .await
        .unwrap();
    check_first_schema(&cfg).await;
}

/// State directories and backups that the released 0.2.0 and 0.3.0 have made:
/// invented people, real structures. `made.json` has what is needed to use
/// them: a key of the API and recovery codes of the second factor.
fn made_by_release(schema: u32) -> (std::path::PathBuf, Value) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/tests/fixtures")
        .join(format!("schema{schema}"));
    let made = std::fs::read(dir.join("made.json")).unwrap();
    (dir, serde_json::from_slice(&made).unwrap())
}

fn put(from: &Path, to: &Path) {
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    std::fs::copy(from, to).unwrap();
    let mode = std::os::unix::fs::PermissionsExt::from_mode(0o600);
    std::fs::set_permissions(to, mode).unwrap();
}

/// `code`: which of the recovery codes, each is good once.
async fn check_release(cfg: &Config, made: &Value, code: usize) {
    let handle = start(cfg.clone()).await.unwrap();
    let addr = handle.addr();
    let mut owner = Client::new(addr);
    let mut sign_in = json!({"login": "owner", "password": PASSWORD});
    let r = owner.post("/api/v1/auth/login", sign_in.clone()).await;
    assert_eq!(r.code(), "totp_required", "the factor is still on");
    sign_in["totp"] = made["recovery_codes"][code].clone();
    let r = owner.post("/api/v1/auth/login", sign_in.clone()).await;
    assert_eq!(r.status, 200, "{r:?}");
    let again = Client::new(addr).post("/api/v1/auth/login", sign_in).await;
    assert_eq!(again.code(), "totp_invalid", "a code is good once");

    assert_eq!(
        owner.get("/api/v1/places").await.json()[0]["name"],
        "Before"
    );
    let layers = owner.get("/api/v1/layers").await.json();
    let named = |n: &str| {
        let all = layers.as_array().unwrap();
        all.iter().find(|l| l["name"] == n).unwrap().clone()
    };
    assert_eq!(named("Hidden")["access"]["role"], "admin");
    let path = format!("/api/v1/layers/{}", named("Layer")["id"].as_str().unwrap());
    let mut key = Client::new(addr).bearer(made["key"].as_str().unwrap());
    let body = key.get(&path).await.json();
    assert_eq!(body["features"][0]["properties"]["title"], "Secret depot");
    let mut aida = Client::new(addr);
    let sign_in = json!({"login": "aida", "password": PASSWORD});
    assert_eq!(aida.post("/api/v1/auth/login", sign_in).await.status, 200);
    let seen = aida.get("/api/v1/layers").await.json();
    assert_eq!(seen.as_array().unwrap().len(), 1, "{seen}");

    // What came after 1.0: empty, off, and working.
    assert_eq!(owner.get("/api/v1/alerts").await.json()["open"], 0);
    let tracks = owner.get("/api/v1/tracks/settings").await.json();
    assert_eq!(tracks["enabled"], false, "{tracks}");
    let rules = owner.get("/api/v1/watches").await.json();
    let rule = json!({"name": "Rule", "severity": "warning"});
    let r = owner.post("/api/v1/watches", rule).await;
    assert_eq!(r.status, 201, "{r:?}");
    let now = owner.get("/api/v1/watches").await.json();
    let count = |v: &Value| v.as_array().unwrap().len();
    assert_eq!(count(&now), count(&rules) + 1);

    if let Some(id) = made["source"].as_str() {
        let sources = owner.get("/api/v1/sources").await.json();
        let all = sources.as_array().unwrap();
        let s = all.iter().find(|s| s["definition"]["id"] == id).unwrap();
        assert_eq!(s["current"]["objects"], 3, "{s}");
        assert_eq!(s["access"]["role"], "editor");
        let object = format!("/api/v1/sources/{id}/objects/ef815170388405d424aa5ec9");
        let card = owner.get(&object).await.json();
        assert!(card["names"].to_string().contains("Pump 1"), "{card}");
        assert_eq!(aida.get(&object).await.status, 404);
        let themes = owner.get("/api/v1/themes").await.json();
        assert_eq!(themes[0]["id"], made["theme"]);
        let history = owner.get("/api/v1/data/history").await.json();
        assert_eq!(history[0]["target"], id);
    }
    handle.shutdown().await;
    let c1 = cfg.clone();
    assert!(blocking(move || backup::verify_audit(&c1)).await.unwrap() > 8);
}

#[tokio::test(flavor = "multi_thread")]
async fn states_of_released_versions_are_upgraded_and_restored() {
    for schema in [2, 3] {
        let (from, made) = made_by_release(schema);
        // The program is replaced, the directory stays.
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = config(dir.path());
        cfg.manage_data = true;
        cfg.sources = true;
        cfg.mode = crate::Mode::AirGapped;
        let info: Value =
            serde_json::from_slice(&std::fs::read(from.join("backup.json")).unwrap()).unwrap();
        assert_eq!(info["schema"], schema);
        for f in ["maps.db", "master.key"] {
            put(&from.join(f), &cfg.state_dir.join(f));
        }
        for f in info["engine"].as_array().into_iter().flatten() {
            let f = Path::new("engine").join(f["file"].as_str().unwrap());
            put(&from.join(&f), &cfg.state_dir.join(&f));
        }
        check_release(&cfg, &made, 0).await;
        check_release(&cfg, &made, 1).await;

        // A copy made by the old program, on a new machine.
        let dir = tempfile::tempdir().unwrap();
        let new = Config {
            data_dir: dir.path().join("data"),
            state_dir: dir.path().join("state"),
            ..cfg
        };
        std::fs::create_dir_all(&new.data_dir).unwrap();
        put(&from.join("master.key"), &new.state_dir.join("master.key"));
        let c1 = new.clone();
        blocking(move || backup::restore(&c1, &from)).await.unwrap();
        check_release(&new, &made, 0).await;
    }
}

/// An older program must not touch what a newer one has written.
#[tokio::test(flavor = "multi_thread")]
async fn a_state_of_a_newer_version_is_refused() {
    let (from, _) = made_by_release(2);
    let dir = tempfile::tempdir().unwrap();
    let cfg = config(dir.path());
    for f in ["maps.db", "master.key"] {
        put(&from.join(f), &cfg.state_dir.join(f));
    }
    let db = cfg.state_dir.join("maps.db");
    let c = Connection::open(&db).unwrap();
    c.pragma_update(None, "user_version", 999).unwrap();
    drop(c);
    let before = std::fs::read(&db).unwrap();
    let e = start(cfg.clone()).await.err().unwrap();
    assert!(format!("{e:#}").contains("newer"), "{e:#}");
    assert!(std::fs::read(&db).unwrap() == before);
}
