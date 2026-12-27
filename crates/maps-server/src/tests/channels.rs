//! What is sent to the outside, against servers of the test itself.

use super::events::{add, alerts, blocking, definition, install};
use super::*;
use crate::App;
use crate::events::check::Seen;
use crate::outbox::mail;
use crate::store::now;
use base64::Engine;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

const TOKEN: &str = "123456:SECRET-of-the-bot";

/// Requests a stub has heard: the first line with the headers, and the body.
pub(super) type Heard = Arc<Mutex<Vec<(String, String)>>>;
pub(super) type Answers = Arc<Mutex<Vec<&'static str>>>;

fn listen(mut each: impl FnMut(TcpStream) + Send + 'static) -> SocketAddr {
    let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let addr = l.local_addr().unwrap();
    std::thread::spawn(move || l.incoming().flatten().for_each(&mut each));
    addr
}

/// Answers with `answers` from the last one, and with "ok" when there are no more.
pub(super) fn http(answers: &[&'static str]) -> (SocketAddr, Heard, Answers) {
    let heard = Heard::default();
    let left: Answers = Arc::new(Mutex::new(answers.to_vec()));
    let (h, a) = (heard.clone(), left.clone());
    let addr = listen(move |mut s| {
        let mut r = BufReader::new(s.try_clone().unwrap());
        let (mut head, mut n) = (String::new(), 0);
        loop {
            let mut line = String::new();
            if r.read_line(&mut line).unwrap_or(0) == 0 {
                return;
            }
            let low = line.to_lowercase();
            if let Some(v) = low.strip_prefix("content-length:") {
                n = v.trim().parse().unwrap();
            }
            if line == "\r\n" {
                break;
            }
            head += &line;
        }
        let mut body = vec![0; n];
        r.read_exact(&mut body).unwrap();
        let body = String::from_utf8(body).unwrap();
        h.lock().unwrap().push((head, body));
        let next = a.lock().unwrap().pop();
        let (status, more) = next
            .unwrap_or("200 OK")
            .split_once('|')
            .unwrap_or((next.unwrap_or("200 OK"), ""));
        let body = r#"{"ok":true,"result":{}}"#;
        let n = body.len();
        write!(
            s,
            "HTTP/1.1 {status}\r\ncontent-length: {n}\r\n{more}connection: close\r\n\r\n{body}"
        )
        .unwrap();
    });
    (addr, heard, left)
}

/// A mail server that knows one login. `tls`: from the first byte.
fn smtp(tls: Option<Arc<rustls::ServerConfig>>) -> (SocketAddr, Heard) {
    let heard = Heard::default();
    let h = heard.clone();
    let addr = listen(move |s| {
        let (mut talk, mut letter) = (String::new(), String::new());
        let mut serve = |s: &mut dyn ReadWrite| -> std::io::Result<()> {
            let mut s = BufReader::new(s);
            write!(s.get_mut(), "220 test\r\n")?;
            loop {
                let mut line = String::new();
                if s.read_line(&mut line)? == 0 {
                    return Ok(());
                }
                talk += &line;
                let word = line.split([' ', '\r']).next().unwrap();
                let answer = match word {
                    "EHLO" => "250-test\r\n250 AUTH LOGIN PLAIN",
                    "AUTH" => "235 welcome",
                    "RCPT" if line.contains("nobody") => "550 no such person",
                    "RCPT" if line.contains("later") => "451 try again",
                    "DATA" => {
                        write!(s.get_mut(), "354 go on\r\n")?;
                        loop {
                            let mut line = String::new();
                            s.read_line(&mut line)?;
                            if line == ".\r\n" {
                                break;
                            }
                            letter += &line;
                        }
                        "250 taken"
                    }
                    "QUIT" => {
                        write!(s.get_mut(), "221 bye\r\n")?;
                        return Ok(());
                    }
                    _ => "250 ok",
                };
                write!(s.get_mut(), "{answer}\r\n")?;
            }
        };
        let _ = match &tls {
            Some(c) => {
                let c = rustls::ServerConnection::new(c.clone()).unwrap();
                serve(&mut rustls::StreamOwned::new(c, s))
            }
            None => serve(&mut { s }),
        };
        h.lock().unwrap().push((talk, letter));
    });
    (addr, heard)
}
trait ReadWrite: Read + Write {}
impl<T: Read + Write> ReadWrite for T {}

pub(super) async fn server_with(ca: Option<dataengine::net::Ca>) -> TestServer {
    TestServer::with(|_, c| {
        c.sources = true;
        c.mode = crate::Mode::AirGapped;
        c.manage_data = true;
        c.reload_interval = Duration::from_secs(3600);
        c.internal_nets = vec!["127.0.0.0/8".parse().unwrap()];
        c.internal_ca = ca;
    })
    .await
}

async fn round(app: &Arc<App>) -> usize {
    let app = app.clone();
    blocking(move || app.send_messages().unwrap()).await
}

/// Another round may be at it already: it is woken by every new message.
pub(super) async fn heard(app: &Arc<App>, h: &Heard, n: usize) -> Vec<(String, String)> {
    for _ in 0..100 {
        round(app).await;
        let all = h.lock().unwrap().clone();
        if all.len() >= n {
            assert_eq!(all.len(), n, "{all:?}");
            return all;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("not {n}: {:?}", h.lock().unwrap());
}

pub(super) fn telegram(addr: SocketAddr, chats: &[i64]) -> Value {
    json!({"kind": "telegram", "token": TOKEN, "chats": chats, "internal": true,
        "api": format!("http://{addr}")})
}

pub(super) async fn channel(c: &mut Client, name: &str, to: Value) -> String {
    let r = c
        .post("/api/v1/channels", json!({"name": name, "to": to}))
        .await;
    assert_eq!(r.status, 201, "{r:?}");
    assert_eq!(r.json()["enabled"], false, "nothing is on by itself");
    format!("/api/v1/channels/{}", r.json()["id"].as_str().unwrap())
}

pub(super) async fn on(c: &mut Client, path: &str) {
    let r = c.json("PATCH", path, json!({"enabled": true})).await;
    assert_eq!(r.status, 200, "{r:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_alert_goes_to_the_chat_and_to_the_program() {
    let s = server_with(None).await;
    let mut owner = s.org("owner").await;
    let app = s.handle.app.clone();
    let (bot, chats, _) = http(&[]);
    let (hook, hooks, _) = http(&[]);
    let t = now();
    add(&s, definition("a", "fire", 1), true).await;
    install(&s, "a", t, &[("before", 10, 76.0, 60.0)]).await;
    let rule = json!({"name": "Склад", "severity": "warning"});
    assert_eq!(owner.post("/api/v1/watches", rule).await.status, 201);
    let check = |app: Arc<App>| blocking(move || app.check_events(&mut Seen::default()).unwrap());
    check(app.clone()).await;

    let a = channel(&mut owner, "Штаб", telegram(bot, &[-100, 7])).await;
    let web = json!({"kind": "webhook", "url": format!("http://{hook}/in/KEY-in-address"),
        "secret": "s3cret", "internal": true});
    let b = channel(&mut owner, "Диспетчерская", web).await;
    // One that is off hears nothing, and later nothing of what was before.
    install(
        &s,
        "a",
        t,
        &[("before", 10, 76.0, 60.0), ("off", 5, 76.0, 60.0)],
    )
    .await;
    check(app.clone()).await;
    on(&mut owner, &a).await;
    on(&mut owner, &b).await;
    assert_eq!(round(&app).await, 0);

    let rows = [
        ("before", 10, 76.0, 60.0),
        ("off", 5, 76.0, 60.0),
        ("one", 4, 76.1, 70.0),
        ("two", 3, 76.2, 340.5),
    ];
    install(&s, "a", t, &rows).await;
    check(app.clone()).await;
    let all = heard(&app, &chats, 2).await;
    for (head, body) in &all {
        assert!(
            head.starts_with(&format!("POST /bot{TOKEN}/sendMessage ")),
            "{head}"
        );
        let v: Value = serde_json::from_str(body).unwrap();
        let text = v["text"].as_str().unwrap();
        assert!(
            text.starts_with("Склад: 2\n"),
            "two at once are one message: {text}"
        );
        let (two, one) = (text.find("Test two"), text.find("Test one"));
        assert!(two.unwrap() < one.unwrap(), "the most serious first");
        assert!(text.contains("Пожар — опасно") && text.contains("340.5 МВт"));
        assert!(text.contains("43.0000, 76.2000") && text.contains("не официальное"));
    }
    let to: Vec<i64> = all
        .iter()
        .map(|(_, b)| {
            serde_json::from_str::<Value>(b).unwrap()["chat_id"]
                .as_i64()
                .unwrap()
        })
        .collect();
    assert_eq!(to, [-100, 7]);

    let all = heard(&app, &hooks, 1).await;
    let (head, body) = &all[0];
    let v: Value = serde_json::from_str(body).unwrap();
    assert_eq!(v["data"]["alerts"].as_array().unwrap().len(), 2);
    assert_eq!((&v["kind"], &v["drill"]), (&json!("alerts"), &json!(false)));
    let of = |name: &str| {
        let line = head.lines().find(|l| l.to_lowercase().starts_with(name));
        line.unwrap().split_once(": ").unwrap().1.to_owned()
    };
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, b"s3cret");
    let signed = format!("{}.{body}", of("x-jafari-time"));
    let tag = crate::crypto::hex(ring::hmac::sign(&key, signed.as_bytes()).as_ref());
    assert_eq!(of("x-jafari-signature"), format!("sha256={tag}"));

    // The same round again has nothing to tell.
    check(app.clone()).await;
    assert_eq!(round(&app).await, 0);
    let list = owner.get("/api/v1/channels").await;
    let text = String::from_utf8_lossy(&list.body).into_owned();
    assert!(!text.contains("SECRET") && !text.contains("s3cret") && !text.contains("KEY-in"));
    assert!(list.json()[0]["sent"].is_string());
    // Keys and what was sent are not readable in the file.
    let state = &s.config.state_dir;
    for f in ["maps.db", "maps.db-wal"] {
        let raw = std::fs::read(state.join(f)).unwrap_or_default();
        for word in ["SECRET-of", "s3cret", "KEY-in"] {
            assert!(
                !raw.windows(word.len()).any(|w| w == word.as_bytes()),
                "{word}"
            );
        }
    }
    let open = alerts(&mut owner, "open").await;
    assert_eq!(
        open.as_array().unwrap().len(),
        4,
        "sending changes no alert"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_is_away_is_asked_again_and_one_that_refuses_is_not() {
    let s = server_with(None).await;
    let mut owner = s.org("owner").await;
    let app = s.handle.app.clone();
    let (addr, chats, answers) = http(&["429 Too Many Requests|retry-after: 100\r\n"]);
    let path = channel(&mut owner, "Штаб", telegram(addr, &[7])).await;
    on(&mut owner, &path).await;
    let org = app.store.first_org().unwrap().unwrap();
    let c = app.store.channels(&org).unwrap().remove(0);
    let m = crate::outbox::probe(&c);
    app.tell(&org, &c, &m).unwrap();
    app.tell(&org, &c, &m).unwrap();
    heard(&app, &chats, 1).await;
    // Both wait now, not only the one that was tried.
    round(&app).await;
    let health = |app: Arc<App>| {
        let (org, id) = (org.clone(), c.id.clone());
        blocking(move || app.store.channel_health(&org, &id).unwrap())
    };
    let h = health(app.clone()).await;
    assert_eq!((h.waiting, chats.lock().unwrap().len()), (2, 1));
    assert!(h.failed.unwrap().1.starts_with("http_429"));
    let db = rusqlite::Connection::open(s.config.state_dir.join("maps.db")).unwrap();
    let next: i64 = db
        .query_row("SELECT min(next) FROM outbox", [], |r| r.get(0))
        .unwrap();
    assert!(next >= now() + 90, "the pause it has asked for");

    // The bot is blocked: that message is given up, the other one is tried.
    // Under another name: the first server is not asked for 100 seconds.
    let (other, chats, _) = http(&["403 Forbidden"]);
    answers.lock().unwrap().clear();
    let r = owner
        .json(
            "PATCH",
            &path,
            json!({"to": {"kind": "telegram", "chats": [7],
            "internal": true, "api": format!("http://{other}")}}),
        )
        .await;
    assert_eq!(r.status, 400, "another server is not shown the token");
    let mut to = telegram(other, &[7]);
    to["api"] = json!(format!("http://localhost:{}", other.port()));
    let r = owner.json("PATCH", &path, json!({"to": to})).await;
    assert_eq!(r.status, 200, "{r:?}");
    heard(&app, &chats, 2).await;
    round(&app).await;
    let h = health(app.clone()).await;
    assert_eq!(h.waiting, 0);
    assert!(h.sent.is_some());
    let (failed, sent): (i64, i64) = db
        .query_row(
            "SELECT count(*) FILTER (WHERE error = 'http_403'), count(*) FILTER (WHERE error IS NULL)
             FROM outbox WHERE length(sealed) = 0",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!((failed, sent), (1, 1));
}

#[tokio::test(flavor = "multi_thread")]
async fn letters_are_encrypted_and_only_for_known_domains() {
    let ca = rcgen::generate_simple_self_signed(vec!["127.0.0.1".into()]).unwrap();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("ca.pem"), ca.cert.pem()).unwrap();
    let own = dataengine::net::Ca::read(&dir.path().join("ca.pem")).unwrap();
    let key = rustls::pki_types::PrivateKeyDer::try_from(ca.signing_key.serialize_der()).unwrap();
    #[allow(deprecated, reason = "the same provider as in the server of maps")]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![ca.cert.der().clone()], key)
        .unwrap();
    let (addr, letters) = smtp(Some(Arc::new(config)));
    let s = server_with(Some(own)).await;
    let mut owner = s.org("owner").await;
    let mut viewer = s.user(&mut owner, "viewer", "viewer").await;
    let app = s.handle.app.clone();
    let to = json!({"kind": "email", "host": "127.0.0.1", "port": addr.port(),
        "security": "tls", "login": "maps", "password": "pass word", "from": "maps@example.kz",
        "to": ["duty@example.kz", "nobody@example.kz", "later@example.kz"],
        "people": ["Example.kz"], "internal": true});
    let mine = "/api/v1/auth/mail";
    let set = |a: &str| json!({ "address": a });
    let r = viewer.json("PUT", mine, set("v@example.kz")).await;
    assert_eq!((r.status, r.code().as_str()), (409, "mail_not_allowed"));
    let path = channel(&mut owner, "Почта", to).await;
    let r = owner.post(&format!("{path}/test"), json!({})).await.json();
    let errors: Vec<_> = r["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| &r["error"])
        .collect();
    assert_eq!(
        errors,
        [&Value::Null, &json!("http_503"), &json!("http_422")]
    );
    let (talk, letter) = letters.lock().unwrap()[0].clone();
    let auth = talk
        .lines()
        .find_map(|l| l.strip_prefix("AUTH PLAIN "))
        .unwrap();
    let b64 = base64::engine::general_purpose::STANDARD;
    assert_eq!(b64.decode(auth).unwrap(), b"\0maps\0pass word");
    assert!(talk.contains("RCPT TO:<duty@example.kz>"));
    let (head, body) = letter.split_once("\r\n\r\n").unwrap();
    assert!(head.is_ascii() && head.contains("Subject: =?UTF-8?B?"));
    let body = b64.decode(body.replace("\r\n", "")).unwrap();
    assert!(
        String::from_utf8(body)
            .unwrap()
            .contains("Никакого события нет")
    );

    // Personal mail.
    let org = app.store.first_org().unwrap().unwrap();
    let user = |app: &Arc<App>| {
        let all = app.store.users(&org).unwrap();
        all.into_iter().find(|u| u.login == "viewer").unwrap().id
    };
    let user = user(&app);
    on(&mut owner, &path).await;
    assert!(
        !mail::enqueue(&app, &org, &user, "a", "b").unwrap(),
        "no address"
    );
    let r = viewer.json("PUT", mine, set("v@elsewhere.kz")).await;
    assert_eq!(r.status, 409);
    let r = viewer
        .json("PUT", mine, set("v@b.kz>\r\nRCPT TO:<x@y.kz"))
        .await;
    assert_eq!(r.status, 400);
    let r = viewer.json("PUT", mine, set("v@example.kz")).await.json();
    assert_eq!(
        (&r["ready"], &r["address"]),
        (&json!(true), &json!("v@example.kz"))
    );
    letters.lock().unwrap().clear();
    assert!(mail::enqueue(&app, &org, &user, "Сводка", "Текст").unwrap());
    let all = heard(&app, &letters, 1).await;
    assert!(all[0].0.contains("RCPT TO:<v@example.kz>") && !all[0].0.contains("duty"));

    // A brief comes as a letter only to whoever has asked for one.
    use super::briefs::{PLAN, hour_comes, make, plan};
    let home = json!({"name": "Вымышленный дом", "position": [76.9, 43.2]});
    assert_eq!(viewer.post("/api/v1/places", home).await.status, 201);
    letters.lock().unwrap().clear();
    let mut wish = plan(true, &[]);
    assert_eq!(viewer.json("PUT", PLAN, wish.clone()).await.status, 200);
    hour_comes(&s);
    assert_eq!(make(&app).await, 1);
    round(&app).await;
    assert!(letters.lock().unwrap().is_empty(), "nobody has asked");
    wish["mail"] = json!(true);
    wish["lang"] = json!("de");
    assert_eq!(viewer.json("PUT", PLAN, wish.clone()).await.status, 400);
    wish["lang"] = json!("en");
    let r = viewer.json("PUT", PLAN, wish).await;
    assert_eq!(r.json()["plan"]["mail"], true);
    hour_comes(&s);
    assert_eq!(make(&app).await, 1);
    let all = heard(&app, &letters, 1).await;
    assert!(all[0].0.contains("RCPT TO:<v@example.kz>"));
    assert_eq!(make(&app).await, 0, "one letter a day");

    let r = viewer.json("PUT", mine, json!({"address": null})).await;
    assert_eq!(r.json()["address"], Value::Null);
    assert!(!mail::enqueue(&app, &org, &user, "a", "b").unwrap());
}

#[tokio::test(flavor = "multi_thread")]
async fn channels_are_of_administrators_and_reach_nothing_inside() {
    // The networks of the organization are 127/8 for this server only when it
    // is said that the address is inside.
    let s = server_with(None).await;
    let mut owner = s.org("owner").await;
    let mut editor = s.user(&mut owner, "editor", "editor").await;
    let mut other = s.org("other").await;
    let (addr, heard, _) = http(&[]);
    let path = channel(&mut owner, "Штаб", telegram(addr, &[7])).await;
    assert_eq!(editor.get("/api/v1/channels").await.status, 403);
    assert_eq!(other.get("/api/v1/channels").await.json(), json!([]));
    assert_eq!(other.delete(&path).await.status, 404);
    assert_eq!(
        other.post(&format!("{path}/test"), json!({})).await.status,
        404
    );

    let url = format!("http://{addr}/x");
    for (to, status) in [
        (json!({"kind": "webhook", "url": url}), 400),
        (
            json!({"kind": "webhook", "url": "https://u:p@example.kz/"}),
            400,
        ),
        (
            json!({"kind": "webhook", "url": "file:///etc/passwd", "internal": true}),
            400,
        ),
        (json!({"kind": "telegram", "chats": [7]}), 400),
        (
            json!({"kind": "telegram", "token": "a/../b", "chats": [7]}),
            400,
        ),
        (
            json!({"kind": "telegram", "token": TOKEN, "chats": []}),
            400,
        ),
        (
            json!({"kind": "email", "host": "mail.example.kz", "port": 25, "security": "none",
            "from": "a@example.kz", "to": ["b@example.kz"]}),
            400,
        ),
        (
            json!({"kind": "email", "host": "127.0.0.1", "port": 25, "security": "none", "login": "a",
            "password": "b", "from": "a@example.kz", "to": ["b@example.kz"], "internal": true}),
            400,
        ),
    ] {
        let r = owner
            .post("/api/v1/channels", json!({"name": "x", "to": to}))
            .await;
        assert_eq!(r.status, status, "{to}");
    }
    // What is written well is still looked at when it is connected to.
    for (to, want) in [
        (
            json!({"kind": "webhook", "url": "http://169.254.169.254/latest", "internal": true}),
            "address_forbidden",
        ),
        (
            json!({"kind": "webhook", "url": "http://10.0.0.1:8080/", "internal": true}),
            "address_forbidden",
        ),
        (
            json!({"kind": "webhook", "url": "https://example.kz/"}),
            "air_gapped",
        ),
        (
            json!({"kind": "email", "host": "10.0.0.1", "port": 465, "security": "tls",
            "from": "a@example.kz", "to": ["b@example.kz"], "internal": true}),
            "address_forbidden",
        ),
        (
            json!({"kind": "email", "host": "example.kz", "port": 465, "security": "tls",
            "from": "a@example.kz", "to": ["b@example.kz"]}),
            "air_gapped",
        ),
    ] {
        let path = channel(&mut owner, "x", to.clone()).await;
        let r = owner.post(&format!("{path}/test"), json!({})).await.json();
        assert_eq!(r["results"][0]["error"], want, "{to}");
    }
    assert!(heard.lock().unwrap().is_empty());
}
