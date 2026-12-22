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
    // Two secrets, two places, name and body of one layer.
    assert_eq!(
        blocking(move || backup::rotate_keys(&c1, false))
            .await
            .unwrap(),
        6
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
