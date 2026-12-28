use super::address::{check, is_internal, is_public};
use super::*;
use std::io::{BufRead, BufReader};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A server on a real socket. The handler gets the head of a request in lower
/// case and its number, and writes the raw answer.
struct Server {
    at: SocketAddr,
    heads: Arc<Mutex<Vec<String>>>,
}

impl Server {
    fn new(handler: impl Fn(usize, &str, &mut TcpStream) + Send + Sync + 'static) -> Self {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = socket.local_addr().unwrap();
        let heads = Arc::new(Mutex::new(Vec::new()));
        let (log, handler) = (heads.clone(), Arc::new(handler));
        let count = Arc::new(AtomicUsize::new(0));
        std::thread::spawn(move || {
            for stream in socket.incoming() {
                let Ok(mut stream) = stream else { break };
                let (log, handler, count) = (log.clone(), handler.clone(), count.clone());
                std::thread::spawn(move || {
                    let mut head = String::new();
                    let mut r = BufReader::new(stream.try_clone().unwrap());
                    while r.read_line(&mut head).is_ok_and(|n| n > 2) {}
                    // An empty connection is counted too.
                    log.lock().unwrap().push(head.to_lowercase());
                    let n = count.fetch_add(1, Ordering::SeqCst);
                    handler(n, &head.to_lowercase(), &mut stream);
                });
            }
        });
        Self { at, heads }
    }

    fn answering(answer: impl Into<Vec<u8>>) -> Self {
        let answer = answer.into();
        Self::new(move |_, _, s| {
            let _ = s.write_all(&answer);
        })
    }

    fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.at)
    }

    fn heads(&self) -> Vec<String> {
        self.heads.lock().unwrap().clone()
    }
}

fn ok(headers: &str, body: &[u8]) -> Vec<u8> {
    let mut out = format!(
        "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n{headers}\r\n",
        body.len()
    )
    .into_bytes();
    out.extend(body);
    out
}

fn status(code: u16, headers: &str) -> Vec<u8> {
    format!("HTTP/1.1 {code} X\r\ncontent-length: 0\r\nconnection: close\r\n{headers}\r\n").into()
}

fn ip(s: &str) -> IpAddr {
    s.parse().unwrap()
}

fn loopback() -> Policy {
    Policy {
        internal: vec![(ip("127.0.0.1"), 32)],
        ..Policy::default()
    }
}

const FAST: Pace = Pace {
    connect: Duration::from_secs(3),
    stall: Duration::from_millis(700),
    pause: Duration::from_millis(5),
    window: Duration::from_secs(60),
};

fn client(policy: Policy) -> Client {
    Client::build(policy, FAST, transport::system_lookup())
}

fn inside(url: String) -> Get {
    Get {
        url,
        internal: true,
        ..Get::default()
    }
}

fn gzip(data: &[u8]) -> Vec<u8> {
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    gz.write_all(data).unwrap();
    gz.finish().unwrap()
}

#[test]
fn only_the_internet_is_public() {
    for bad in [
        "0.0.0.0",
        "0.1.2.3",
        "10.1.2.3",
        "100.64.0.1",
        "100.100.100.200",
        "127.0.0.1",
        "127.8.8.8",
        "169.254.169.254",
        "172.16.0.1",
        "172.31.255.255",
        "192.0.0.192",
        "192.0.2.1",
        "192.88.99.1",
        "192.168.0.68",
        "198.18.0.1",
        "198.19.255.255",
        "198.51.100.1",
        "203.0.113.9",
        "224.0.0.1",
        "239.255.255.250",
        "240.0.0.1",
        "255.255.255.255",
        "::",
        "::1",
        "::127.0.0.1",
        "::8.8.8.8",
        "::ffff:10.0.0.1",
        "::ffff:169.254.169.254",
        "::ffff:0:10.0.0.1",
        "64:ff9b::10.0.0.1",
        "64:ff9b::7f00:1",
        "64:ff9b:1::8.8.8.8",
        "100::1",
        "2001::1",
        "2001:db8::1",
        "2002:7f00:1::",
        "2002:c0a8:1::1",
        "3fff::1",
        "fc00::1",
        "fd00:ec2::254",
        "fe80::1",
        "fec0::1",
        "ff02::1",
    ] {
        assert!(!is_public(ip(bad)), "{bad}");
    }
    for good in [
        "8.8.8.8",
        "100.63.255.255",
        "172.32.0.1",
        "2a00:1450:4010::71",
        "2606:4700::1111",
        "::ffff:8.8.8.8",
        "64:ff9b::8.8.8.8",
        "2002:808:808::1",
    ] {
        assert!(is_public(ip(good)), "{good}");
    }
}

#[test]
fn networks_of_the_organization() {
    let nets = [(ip("10.1.0.0"), 16), (ip("fd12::"), 16)];
    for good in ["10.1.0.1", "10.1.255.255", "::ffff:10.1.2.3", "fd12::5"] {
        assert!(is_internal(ip(good), &nets), "{good}");
    }
    for bad in ["10.2.0.1", "127.0.0.1", "fd13::1", "8.8.8.8"] {
        assert!(!is_internal(ip(bad), &nets), "{bad}");
    }
    // Not even a careless "everything" opens these.
    let all = [(ip("0.0.0.0"), 0), (ip("::"), 0)];
    assert!(is_internal(ip("192.168.0.68"), &all) && is_internal(ip("::1"), &all));
    for never in [
        "0.0.0.0",
        "169.254.169.254",
        "224.0.0.1",
        "::ffff:169.254.169.254",
        "64:ff9b::a9fe:a9fe",
        "fd00:ec2::254",
        "fe80::1",
    ] {
        assert!(!is_internal(ip(never), &all), "{never}");
    }
}

#[test]
fn addresses_that_can_be_read_in_two_ways_are_refused() {
    for bad in [
        "",
        "example.org",
        "ftp://example.org/",
        "file:///etc/passwd",
        "https://",
        "https:///x",
        "https://user@example.org/",
        "https://example.org:443@evil.org/",
        "https://example.org\\@evil.org/",
        "https://example.org%2f@evil.org/",
        "https://example%2eorg/",
        "https://2130706433/",
        "https://0x7f000001/",
        "https://0177.0.0.1/",
        "https://127.1/",
        "https://1.2.3.4.5/",
        "https://127.0.0.0x1/",
        "https://[::1%25eth0]/",
        "https://[fe80::1%eth0]/",
        "https://[::1/",
        "https://[127.0.0.1]/",
        "https://[::1]x/",
        "https://example.org:/",
        "https://example.org:0/",
        "https://example.org:99999/",
        "https://example.org:+443/",
        "https://exa mple.org/",
        "https://example..org/",
        "https://example.org/\r\nHost: x",
        "https://example.org/\0",
        "https://пример.рф/",
    ] {
        assert!(Url::parse(bad).is_err(), "{bad:?}");
    }
    for (from, to) in [
        ("HTTPS://Example.ORG", "https://example.org/"),
        ("https://example.org.:443/a", "https://example.org/a"),
        ("https://example.org?q=1#x", "https://example.org/?q=1"),
        (
            "https://e.org/поиск?q=a b|c{d}",
            "https://e.org/%D0%BF%D0%BE%D0%B8%D1%81%D0%BA?q=a%20b%7Cc%7Bd%7D",
        ),
        ("https://e.org/@evil/%2e", "https://e.org/@evil/%2e"),
        ("http://[::1]:8080/x", "http://[::1]:8080/x"),
    ] {
        let url = Url::parse(from).unwrap().text();
        assert_eq!(url, to);
        // The client sees the same host.
        let theirs: ureq::http::Uri = url.parse().unwrap();
        assert_eq!(
            theirs.host().unwrap(),
            Url::parse(from).unwrap().host_text()
        );
    }
}

#[test]
fn redirect_targets() {
    let base = Url::parse("https://a.org/x/y?q=1").unwrap();
    for (to, want) in [
        ("/z", "https://a.org/z"),
        ("z?k=2", "https://a.org/x/z?k=2"),
        ("?k=2", "https://a.org/x/y?k=2"),
        ("//b.org/z", "https://b.org/z"),
        ("https://b.org", "https://b.org/"),
        ("/z?u=http://c.org", "https://a.org/z?u=http://c.org"),
    ] {
        assert_eq!(base.join(to).unwrap().text(), want, "{to}");
    }
    for bad in [
        "file:///etc/passwd",
        "javascript:x",
        "//u@b.org/",
        "gopher:x",
    ] {
        assert!(base.join(bad).is_err(), "{bad}");
    }
}

#[test]
fn what_is_refused_without_a_request() {
    let nets = [(ip("10.0.0.0"), 8)];
    let forbidden = |url: &str, internal| {
        matches!(
            check(&Url::parse(url).unwrap(), internal, &nets),
            Err(NetError::AddressForbidden)
        )
    };
    for bad in [
        "http://example.org/",
        "https://example.org:8443/",
        "https://127.0.0.1/",
        "https://[::ffff:10.0.0.1]/",
        "https://[64:ff9b::10.0.0.1]/",
        "https://169.254.169.254/latest/meta-data/",
        "https://localhost/",
        "https://a.localhost/",
        "https://metadata.google.internal/",
        "https://printer/",
        "https://10.0.0.1/",
    ] {
        assert!(forbidden(bad, false), "{bad}");
    }
    assert!(!forbidden("https://example.org/", false));
    assert!(!forbidden("https://8.8.8.8/", false));
    for bad in [
        "http://8.8.8.8/",
        "http://10.0.0.1:6379/",
        "http://11.0.0.1/",
    ] {
        assert!(forbidden(bad, true), "{bad}");
    }
    assert!(!forbidden("http://10.0.0.1:8080/", true));
    assert!(!forbidden("http://cameras/", true));
    // Without networks nothing is internal.
    let camera = Url::parse("http://cameras/").unwrap();
    assert!(check(&camera, true, &[]).is_err());
}

fn fixed(answers: &'static [&'static str]) -> (Lookup, Arc<AtomicUsize>) {
    let count = Arc::new(AtomicUsize::new(0));
    let n = count.clone();
    let lookup: Lookup = Arc::new(move |_, port| {
        let i = n.fetch_add(1, Ordering::SeqCst).min(answers.len() - 1);
        Ok(answers[i]
            .split(' ')
            .map(|a| SocketAddr::new(ip(a), port))
            .collect())
    });
    (lookup, count)
}

#[test]
fn a_public_name_with_a_private_address_is_refused() {
    for answers in [
        &["127.0.0.1"][..],
        &["8.8.8.8 169.254.169.254"],
        &["::ffff:127.0.0.1"],
        &["2002:7f00:1::"],
    ] {
        let (lookup, count) = fixed(answers);
        // Also with the network allowed: the source is not marked internal.
        let c = Client::build(loopback(), FAST, lookup);
        let e = c.get(&Get {
            url: "https://evil.example.org/".into(),
            ..Get::default()
        });
        assert!(matches!(e, Err(NetError::AddressForbidden)), "{e:?}");
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn a_name_that_changes_its_address_gains_nothing() {
    let s = Server::answering(ok("", b"fine"));
    // The first answer is allowed; every later one is another machine.
    let (lookup, count) = fixed(&["127.0.0.1", "127.0.0.2"]);
    let c = Client::build(loopback(), FAST, lookup);
    let url = format!("http://camera.example:{}/", s.at.port());
    // The connection went to the address that was checked, with one lookup.
    assert_eq!(c.get(&inside(url.clone())).unwrap().bytes, b"fine");
    assert_eq!(count.load(Ordering::SeqCst), 1);
    // Whoever is asked again is checked again.
    let e = c.get(&inside(url));
    assert!(matches!(e, Err(NetError::AddressForbidden)), "{e:?}");
    assert_eq!(s.heads().len(), 1);
}

#[test]
fn air_gapped_does_not_even_resolve() {
    let s = Server::answering(ok("", b"inside"));
    let (lookup, count) = fixed(&["127.0.0.1"]);
    let policy = Policy {
        air_gapped: true,
        gateway: Some(format!("http://{}", s.at)),
        ..loopback()
    };
    let c = Client::build(policy, FAST, lookup);
    for url in ["https://example.org/", "https://8.8.8.8/"] {
        let get = Get {
            url: url.into(),
            ..Get::default()
        };
        assert!(matches!(c.get(&get), Err(NetError::AirGapped)));
    }
    assert_eq!(count.load(Ordering::SeqCst), 0);
    assert!(s.heads().is_empty());
    let url = format!("http://data.example:{}/", s.at.port());
    assert_eq!(c.get(&inside(url)).unwrap().bytes, b"inside");
}

#[test]
fn the_key_stays_with_its_server() {
    let thief = Server::answering(ok("", b"data"));
    let to = thief.url("/take");
    let first = Server::new(move |_, head, s| {
        let _ = s.write_all(&if head.starts_with("get /same") {
            status(302, "location: /final\r\n")
        } else if head.starts_with("get /final") {
            ok("", b"own")
        } else {
            status(302, &format!("location: {to}\r\n"))
        });
    });
    let c = client(loopback());
    let get = |path: &str| Get {
        key: Some(("X-Key".into(), Zeroizing::new("s3cret".into()))),
        headers: vec![("X-Other".into(), "also s3cret".into())],
        ..inside(first.url(path))
    };
    assert_eq!(c.get(&get("/other")).unwrap().bytes, b"data");
    assert!(!thief.heads()[0].contains("s3cret"), "{:?}", thief.heads());
    assert!(first.heads()[0].contains("x-key: s3cret"));
    assert_eq!(c.get(&get("/same")).unwrap().bytes, b"own");
    assert!(first.heads()[2].contains("x-key: s3cret"));
    assert!(!format!("{:?}", get("/k?key=s3cret")).contains("s3cret"));
}

#[test]
fn redirects_are_checked_and_limited() {
    let victim = Server::answering(ok("", b"secret"));
    let port = victim.at.port();
    let s = Server::new(move |_, head, s| {
        let to = if head.starts_with("get /private") {
            format!("http://127.0.0.2:{port}/")
        } else if head.starts_with("get /name") {
            format!("http://localhost.:{port}@127.0.0.1/")
        } else if head.starts_with("get /file") {
            "file:///etc/passwd".into()
        } else {
            "/loop".into()
        };
        let _ = s.write_all(&status(301, &format!("location: {to}\r\n")));
    });
    let c = client(loopback());
    let e = c.get(&inside(s.url("/private"))).unwrap_err();
    assert_eq!(e.code(), "address_forbidden");
    for path in ["/name", "/file", "/loop"] {
        let e = c.get(&inside(s.url(path))).unwrap_err();
        assert_eq!(e.code(), "bad_redirect", "{path}");
    }
    assert!(victim.heads().is_empty());
    assert_eq!(s.heads().len(), 3 + 4);
}

#[test]
fn size_limits_before_and_after_decompression() {
    let bomb = gzip(&vec![0; 20_000_000]);
    assert!(bomb.len() < 50_000);
    let c = client(loopback());
    let ask = |answer: Vec<u8>, max| {
        c.get(&Get {
            max_bytes: max,
            ..inside(Server::answering(answer).url("/"))
        })
    };
    let gz = "content-encoding: gzip\r\ncontent-type: Text/CSV; charset=utf-8\r\n";
    let code = |r: Result<Reply, NetError>| r.unwrap_err().code();
    assert_eq!(code(ask(ok(gz, &bomb), 100_000)), "too_large");
    assert_eq!(code(ask(ok("", &[1; 1001]), 1000)), "too_large");
    // Without a length it is noticed on the way.
    let mut endless = b"HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n".to_vec();
    endless.extend([b'x'; 5000]);
    assert_eq!(code(ask(endless, 1000)), "too_large");
    let r = ask(ok(gz, &gzip(b"a,b\n1,2\n")), 1000).unwrap();
    assert_eq!(r.bytes, b"a,b\n1,2\n");
    assert_eq!(r.content_type.as_deref(), Some("text/csv"));
    assert_eq!(r.transferred, gzip(b"a,b\n1,2\n").len() as u64);
    let cut = &gzip(&[7; 5000])[..20];
    assert_eq!(code(ask(ok(gz, cut), 100_000)), "damaged_answer");
    let br = "content-encoding: br\r\n";
    assert_eq!(code(ask(ok(br, b"xx"), 1000)), "damaged_answer");
}

#[test]
fn conditional_requests() {
    let s = Server::new(|_, head, s| {
        let _ = s.write_all(&if head.contains("if-none-match: \"v1\"") {
            status(304, "etag: \"v1\"\r\n")
        } else {
            ok(
                "etag: \"v1\"\r\nlast-modified: Wed, 23 Dec 2026 10:00:00 GMT\r\n",
                b"x",
            )
        });
    });
    let c = client(loopback());
    let first = c.get(&inside(s.url("/"))).unwrap();
    assert!(!first.not_modified && first.last_modified.is_some());
    let again = Get {
        etag: first.etag,
        last_modified: first.last_modified,
        ..inside(s.url("/"))
    };
    let second = c.get(&again).unwrap();
    assert!(second.not_modified && second.bytes.is_empty() && second.status == 304);
    assert!(s.heads()[1].contains("if-modified-since: wed, 23 dec 2026"));
}

#[test]
fn repeats_only_what_may_help() {
    let c = client(loopback());
    let broken = Server::new(|n, _, s| {
        let _ = match n {
            0 => s.write_all(&status(502, "")),
            1 => s.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 10\r\n\r\nhalf"),
            _ => s.write_all(&ok("", b"whole")),
        };
    });
    assert_eq!(c.get(&inside(broken.url("/"))).unwrap().bytes, b"whole");
    for (code, requests) in [(403, 1), (404, 1), (500, 4)] {
        let s = Server::answering(status(code, ""));
        let e = c.get(&inside(s.url("/?key=s3cret"))).unwrap_err();
        assert_eq!(e.code(), format!("http_{code}"));
        assert!(!format!("{e} {e:?}").contains("s3cret"));
        assert_eq!(s.heads().len(), requests);
    }
}

#[test]
fn retry_after_is_kept() {
    let c = client(loopback());
    let s = Server::new(|n, _, s| {
        let _ = s.write_all(&match n {
            0 => status(429, "retry-after: 1\r\n"),
            _ => ok("", b"now"),
        });
    });
    let start = Instant::now();
    assert_eq!(c.get(&inside(s.url("/"))).unwrap().bytes, b"now");
    assert!(start.elapsed() >= Duration::from_secs(1));
    let c = client(loopback());
    let s = Server::answering(status(503, "retry-after: 3600\r\n"));
    for _ in 0..3 {
        match c.get(&inside(s.url("/"))) {
            Err(NetError::RetryLater { status: 503, after }) => {
                assert!(after > Duration::from_secs(3500));
            }
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(s.heads().len(), 1, "the server was left alone");
    assert_eq!(retry_after("999999999"), Some(Duration::from_secs(86_400)));
    assert_eq!(
        retry_after("Wed, 21 Oct 2015 07:28:00 GMT"),
        Some(Duration::ZERO)
    );
    assert_eq!(retry_after("soon"), None);
}

#[test]
fn slow_servers_and_cancelling() {
    // A byte now and then never lets the stall run out, the deadline does.
    let drip = Server::new(|_, _, s| {
        let _ = s.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 100000\r\n\r\n");
        while s.write_all(b"x").is_ok() {
            std::thread::sleep(Duration::from_millis(50));
        }
    });
    let c = client(loopback());
    let start = Instant::now();
    let e = c.get(&Get {
        timeout: Some(Duration::from_millis(600)),
        ..inside(drip.url("/"))
    });
    assert_eq!(e.unwrap_err().code(), "timeout");
    assert!(start.elapsed() < Duration::from_secs(3));

    let silent = Server::new(|_, _, _| std::thread::sleep(Duration::from_secs(20)));
    let flag = Arc::new(AtomicBool::new(false));
    let (get, f) = (
        Get {
            cancel: Some(flag.clone()),
            ..inside(silent.url("/"))
        },
        flag.clone(),
    );
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        f.store(true, Ordering::Relaxed);
    });
    let c = Client::build(loopback(), Pace::default(), transport::system_lookup());
    let start = Instant::now();
    assert_eq!(c.get(&get).unwrap_err().code(), "cancelled");
    assert!(start.elapsed() < Duration::from_secs(2));
    // The flag does not stay with the thread.
    let s = Server::answering(ok("", b"x"));
    assert!(c.get(&inside(s.url("/"))).is_ok());
}

#[test]
fn one_server_gets_two_requests_at_a_time() {
    let (now, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let (n, m) = (now.clone(), most.clone());
    let s = Server::new(move |_, _, s| {
        m.fetch_max(n.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(60));
        n.fetch_sub(1, Ordering::SeqCst);
        let _ = s.write_all(&ok("", b"x"));
    });
    let c = client(loopback());
    std::thread::scope(|scope| {
        for _ in 0..16 {
            scope.spawn(|| c.get(&inside(s.url("/"))).unwrap());
        }
    });
    let limit = PARALLEL as usize * 4; // internal ones get more
    let most = most.load(Ordering::SeqCst);
    assert!((2..=limit).contains(&most), "{most}");
    // The same for the Internet, where the burst is over after ten.
    let url = Url::parse("https://example.org/").unwrap();
    let soon = Some(Instant::now() + Duration::from_millis(50));
    let a = c.enter(&url, false, soon).unwrap();
    let _b = c.enter(&url, false, soon).unwrap();
    assert!(matches!(c.enter(&url, false, soon), Err(NetError::Timeout)));
    drop(a);
    let later = Some(Instant::now() + Duration::from_secs(1));
    let start = Instant::now();
    (0..9).for_each(|_| drop(c.enter(&url, false, later).unwrap()));
    assert!(start.elapsed() >= Duration::from_millis(100));
}

#[test]
fn headers_cannot_split_the_request() {
    let s = Server::answering(ok("", b"x"));
    let c = client(loopback());
    for (k, v) in [
        ("x", "a\r\nhost: b"),
        ("x y", "a"),
        ("", "a"),
        ("Host", "b"),
        ("Transfer-Encoding", "chunked"),
    ] {
        let get = Get {
            headers: vec![(k.into(), v.into())],
            ..inside(s.url("/"))
        };
        assert_eq!(c.get(&get).unwrap_err().code(), "bad_header");
    }
    assert!(s.heads().iter().all(|h| h.is_empty()));
}

#[test]
fn the_contact_goes_only_where_it_is_wanted() {
    let s = Server::answering(ok("", b"x"));
    let c = client(Policy {
        contact: Some("owner@example.kz".into()),
        ..loopback()
    });
    c.get(&inside(s.url("/"))).unwrap();
    let with = Get {
        contact: true,
        ..inside(s.url("/"))
    };
    c.get(&with).unwrap();
    let agent = concat!("user-agent: jafari-maps/", env!("CARGO_PKG_VERSION"));
    let heads = s.heads();
    assert!(heads[0].contains(&format!("{agent}\r\n")), "{heads:?}");
    assert!(heads[1].contains(&format!("{agent} (owner@example.kz)\r\n")));
}

#[test]
fn the_gateway_gets_a_connect_and_nothing_else() {
    let proxy = Server::answering(status(403, ""));
    let (lookup, count) = fixed(&["127.0.0.1"]);
    let policy = Policy {
        gateway: Some(format!("http://gate.example:{}", proxy.at.port())),
        ..loopback()
    };
    let c = Client::build(policy, FAST, lookup);
    let get = |url: &str| {
        c.get(&Get {
            url: url.into(),
            key: Some(("x-key".into(), Zeroizing::new("s3cret".into()))),
            ..Get::default()
        })
        .unwrap_err()
        .code()
    };
    assert_eq!(get("https://example.org/a?key=s3cret"), "connect");
    let heads = proxy.heads();
    assert!(heads[0].starts_with("connect example.org:443 http/1.1\r\n"));
    assert!(!heads.concat().contains("s3cret"));
    // Only the name of the gateway was resolved here, once per attempt.
    assert_eq!(count.load(Ordering::SeqCst), heads.len());
    for bad in [
        "http://example.org/",
        "https://10.0.0.1/",
        "https://localhost/",
        "https://intranet/",
    ] {
        assert_eq!(get(bad), "address_forbidden", "{bad}");
    }
    assert_eq!(proxy.heads().len(), heads.len());
    // An internal source goes directly.
    let own = Server::answering(ok("", b"own"));
    assert_eq!(c.get(&inside(own.url("/"))).unwrap().bytes, b"own");
    // A wrong gateway closes the way out, it does not open a direct one.
    for wrong in ["socks5://127.0.0.1:1", "not a gateway"] {
        let c = client(Policy {
            gateway: Some(wrong.into()),
            ..Policy::default()
        });
        let e = c.get(&Get {
            url: "https://example.org/".into(),
            ..Get::default()
        });
        assert_eq!(e.unwrap_err().code(), "connect");
    }
}

fn body() -> Vec<u8> {
    (0..300_000u32).map(|i| (i % 251) as u8).collect()
}

/// Serves [`body`], cutting every answer after `cut` bytes.
fn files(cut: usize, etag: impl Fn(usize) -> String + Send + Sync + 'static) -> Server {
    Server::new(move |n, head, s| {
        let data = body();
        let tag = etag(n);
        let from = head
            .lines()
            .find_map(|l| l.strip_prefix("range: bytes="))
            .and_then(|r| r.trim_end_matches('-').parse::<usize>().ok());
        let same = head
            .lines()
            .find_map(|l| l.strip_prefix("if-range: "))
            .is_none_or(|t| t == tag);
        let (first, from) = match from.filter(|_| same) {
            Some(f) if f >= data.len() => {
                let range = format!("content-range: bytes */{}\r\n", data.len());
                let _ = s.write_all(&status(416, &range));
                return;
            }
            Some(f) => {
                let range = format!("bytes {f}-{}/{}", data.len() - 1, data.len());
                (format!("206 X\r\ncontent-range: {range}"), f)
            }
            None => ("200 OK".into(), 0),
        };
        let left = &data[from..];
        let head = format!(
            "HTTP/1.1 {first}\r\ncontent-length: {}\r\netag: {tag}\r\n\r\n",
            left.len()
        );
        let _ = s.write_all(head.as_bytes());
        let _ = s.write_all(&left[..cut.min(left.len())]);
    })
}

fn saved(file: &mut File) -> Vec<u8> {
    let mut out = Vec::new();
    file.seek(SeekFrom::Start(0)).unwrap();
    file.read_to_end(&mut out).unwrap();
    out
}

#[test]
fn a_download_goes_on_after_a_break() {
    // Seven breaks, more than the limit without progress.
    let s = files(40_000, |_| "\"a\"".into());
    let c = client(loopback());
    let mut f = tempfile::tempfile().unwrap();
    let mut steps = Vec::new();
    let n = c
        .download_with(&inside(s.url("/")), &mut f, 0, &mut |n| steps.push(n))
        .unwrap();
    assert_eq!((n, saved(&mut f)), (300_000, body()));
    assert!(steps.is_sorted() && steps.last() == Some(&300_000));
    assert!(s.heads()[1].contains("range: bytes=40000-"));
    assert!(s.heads()[1].contains("if-range: \"a\""));

    // From a part of an earlier run, then with nothing left to do.
    f.set_len(1000).unwrap();
    let n = c.download(&s.url("/"), true, &mut f, 1000, 300_000);
    assert_eq!((n.unwrap(), saved(&mut f)), (300_000, body()));
    let n = c.download(&s.url("/"), true, &mut f, 300_000, 300_000);
    assert_eq!((n.unwrap(), saved(&mut f)), (300_000, body()));
    // A part longer than the file is not trusted.
    f.set_len(300_005).unwrap();
    let n = c.download(&s.url("/"), true, &mut f, 300_005, 400_000);
    assert_eq!((n.unwrap(), saved(&mut f)), (300_000, body()));
    let e = c.download(&s.url("/"), true, &mut f, 0, 299_999);
    assert_eq!(e.unwrap_err().code(), "too_large");
}

#[test]
fn a_replaced_file_starts_again() {
    let s = files(200_000, |n| format!("\"{}\"", n.min(1)));
    let c = client(loopback());
    let mut f = tempfile::tempfile().unwrap();
    let n = c.download(&s.url("/"), true, &mut f, 0, 1 << 20).unwrap();
    assert_eq!((n, saved(&mut f)), (300_000, body()));
    // 200 000 of the first file, the second from 0, its rest.
    assert_eq!(s.heads().len(), 3);
}

#[test]
fn a_download_that_does_not_move_ends() {
    let s = files(0, |_| "\"a\"".into());
    let mut f = tempfile::tempfile().unwrap();
    let e = client(loopback()).download(&s.url("/"), true, &mut f, 0, 1 << 20);
    assert_eq!(e.unwrap_err().code(), "damaged_answer");
    assert_eq!(s.heads().len(), 1 + REPEATS as usize);
}

/// `cargo test -p dataengine --lib real_https -- --ignored`: needs the Internet.
#[test]
#[ignore = "goes to the Internet"]
fn real_https() {
    let direct = Client::new(Policy::default());
    // A gateway that lets everything through.
    let gate = Server::new(|_, head, s| {
        let to = head.split_whitespace().nth(1).unwrap();
        let mut far = TcpStream::connect(to).unwrap();
        s.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
        let (mut a, mut b) = (s.try_clone().unwrap(), far.try_clone().unwrap());
        std::thread::spawn(move || std::io::copy(&mut a, &mut b));
        let _ = std::io::copy(&mut far, s);
    });
    let through = Client::new(Policy {
        gateway: Some(format!("http://{}", gate.at)),
        ..Policy::default()
    });
    for c in [direct, through] {
        let get = |url: &str| {
            c.get(&Get {
                url: url.into(),
                ..Get::default()
            })
        };
        let feed = "https://earthquake.usgs.gov/earthquakes/feed/v1.0/summary/2.5_day.geojson";
        let r = get(feed).unwrap();
        assert!(r.status == 200 && r.transferred > 0);
        let format = crate::definition::Format::Geojson;
        let read = crate::formats::read(format, &r.bytes, &Default::default()).unwrap();
        assert!(!read.records.is_empty());
        let e = get("https://self-signed.badssl.com/").unwrap_err();
        assert_eq!(e.code(), "certificate_untrusted");
    }
    assert!(gate.heads().len() >= 2);
}

#[test]
fn a_part_is_the_part_that_was_asked_for() {
    let part = |range: &str, code: u16| {
        let body = "HTTP/1.1 CODE X\r\ncontent-length: 3\r\nconnection: close\r\ncontent-range: RANGE\r\n\r\nabc";
        Server::answering(
            body.replace("CODE", &code.to_string())
                .replace("RANGE", range),
        )
    };
    let ask = |s: &Server| {
        client(loopback()).get(&Get {
            range: Some((10, 12)),
            ..inside(s.url("/f"))
        })
    };
    let s = part("bytes 10-12/500", 206);
    assert_eq!(ask(&s).unwrap().bytes, b"abc");
    let head = s.heads()[0].to_lowercase();
    assert!(head.contains("range: bytes=10-12\r\n"), "{head}");
    assert!(head.contains("accept-encoding: identity\r\n"), "{head}");
    for (range, code) in [("bytes 0-2/500", 206), ("bytes 10-12/500", 200)] {
        assert!(
            matches!(ask(&part(range, code)), Err(NetError::Damaged)),
            "{range} {code}"
        );
    }
    assert!(matches!(
        ask(&Server::answering(status(404, ""))),
        Err(NetError::Http(404))
    ));
}

/// A broker: agrees to everything, sends the packets, then hangs up or stays
/// silent. What it was sent is kept.
struct Broker {
    at: SocketAddr,
    got: Arc<Mutex<Vec<Vec<u8>>>>,
    head: Arc<Mutex<String>>,
}

fn broker(packets: Vec<Vec<u8>>, hangs_up: bool) -> Broker {
    use tungstenite::protocol::{Message, Role, WebSocket};
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = socket.local_addr().unwrap();
    let (got, head) = (Arc::new(Mutex::new(Vec::new())), Arc::default());
    let (log, first): (_, Arc<Mutex<String>>) = (got.clone(), Arc::clone(&head));
    std::thread::spawn(move || {
        let (mut stream, _) = socket.accept().unwrap();
        let mut head = String::new();
        let mut r = BufReader::new(stream.try_clone().unwrap());
        while r.read_line(&mut head).is_ok_and(|n| n > 2) {}
        let key = |l: &str| {
            let (name, v) = l.split_once(": ")?;
            let it = name.eq_ignore_ascii_case("sec-websocket-key");
            it.then(|| v.trim().to_owned())
        };
        let key = head.lines().find_map(key).unwrap();
        let accept = tungstenite::handshake::derive_accept_key(key.as_bytes());
        *first.lock().unwrap() = head;
        let answer = format!(
            "HTTP/1.1 101 X\r\nupgrade: websocket\r\nconnection: Upgrade\r\n\
             sec-websocket-protocol: mqtt\r\nsec-websocket-accept: {accept}\r\n\r\n"
        );
        stream.write_all(answer.as_bytes()).unwrap();
        let mut ws = WebSocket::from_raw_socket(stream, Role::Server, None);
        while let Ok(m) = ws.read() {
            let m = m.into_data().to_vec();
            let kind = m.first().map_or(0, |b| b >> 4);
            log.lock().unwrap().push(m);
            let _ = match kind {
                1 => ws.send(Message::binary(vec![0x20, 2, 0, 0])),
                8 => {
                    let _ = ws.send(Message::binary(vec![0x90, 3, 0, 1, 0]));
                    for p in &packets {
                        let _ = ws.send(Message::binary(p.clone()));
                    }
                    if hangs_up {
                        return;
                    }
                    Ok(())
                }
                _ => Ok(()),
            };
        }
    });
    Broker { at, got, head }
}

fn published(topic: &str, text: &str) -> Vec<u8> {
    let mut body = (topic.len() as u16).to_be_bytes().to_vec();
    body.extend(topic.as_bytes());
    body.extend(text.as_bytes());
    let n = body.len();
    let mut out = vec![0x30, (n % 128) as u8 | 128, (n / 128) as u8];
    out.extend(body);
    out
}

fn listening(at: SocketAddr, ms: u64) -> Get {
    Get {
        listen: Some(Listen {
            topic: "sondes/#".into(),
            time: Duration::from_millis(ms),
        }),
        ..inside(format!("http://{at}/feed?a=1"))
    }
}

#[test]
fn a_broker_is_listened_to_for_a_while() {
    let long = format!(r#"{{"n":3,"t":"{}"}}"#, "x".repeat(500));
    // A packet may come in pieces, and several in one frame.
    let (one, two) = (
        published("sondes/a", r#"{"n":1}"#),
        published("sondes/b", &long),
    );
    let packets = vec![
        one[..5].to_vec(),
        [&one[5..], &two[..]].concat(),
        published("sondes/a", r#"{"n":2}"#),
        published("sondes/c", "not json"),
    ];
    for hangs_up in [false, true] {
        let b = broker(packets.clone(), hangs_up);
        let start = Instant::now();
        let r = client(loopback()).get(&listening(b.at, 300)).unwrap();
        assert!(start.elapsed() < Duration::from_secs(2));
        let mut all: Vec<serde_json::Value> = serde_json::from_slice(&r.bytes).unwrap();
        all.sort_by_key(|v| v["n"].as_u64());
        assert_eq!(all.len(), 2, "{all:?}");
        assert_eq!((&all[0]["n"], &all[1]["n"]), (&2.into(), &3.into()));
        assert!(r.transferred > 500);
        let got = b.got.lock().unwrap();
        assert_eq!(
            got[0][..10],
            [0x10, got[0][1], 0, 4, b'M', b'Q', b'T', b'T', 4, 2]
        );
        assert_eq!(got[1], b"\x82\x0d\x00\x01\x00\x08sondes/#\x00");
        let head = b.head.lock().unwrap().to_lowercase();
        assert!(head.starts_with("get /feed?a=1 http/1.1"), "{head}");
        assert!(head.contains("sec-websocket-protocol: mqtt"));
        assert!(head.contains("user-agent: jafari-maps/"));
    }
}

#[test]
fn listening_keeps_the_rules_of_a_request() {
    // Not an address of the outside, no way out, no broker at all.
    let c = client(Policy::default());
    let outside = |url: &str| Get {
        internal: false,
        url: url.into(),
        ..listening("127.0.0.1:1".parse().unwrap(), 100)
    };
    for bad in [
        "http://example.org/",
        "https://127.0.0.1/",
        "https://intranet/",
    ] {
        assert_eq!(
            c.get(&outside(bad)).unwrap_err().code(),
            "address_forbidden"
        );
    }
    let (lookup, _) = fixed(&["10.0.0.7"]);
    let c = Client::build(Policy::default(), FAST, lookup);
    let e = c.get(&outside("https://example.org/")).unwrap_err();
    assert_eq!(e.code(), "address_forbidden");
    let shut = client(Policy {
        air_gapped: true,
        ..Policy::default()
    });
    let e = shut.get(&outside("https://example.org/")).unwrap_err();
    assert_eq!(e.code(), NetError::AirGapped.code());
    let s = Server::answering(status(403, ""));
    let e = client(loopback()).get(&listening(s.at, 100)).unwrap_err();
    assert!(matches!(e, NetError::Http(403)), "{e:?}");
    // Through the gateway, which alone finds the address.
    let proxy = Server::answering(status(403, ""));
    let (lookup, _) = fixed(&["127.0.0.1"]);
    let policy = Policy {
        gateway: Some(format!("http://gate.example:{}", proxy.at.port())),
        ..loopback()
    };
    let c = Client::build(policy, FAST, lookup);
    assert!(c.get(&outside("https://example.org/")).is_err());
    assert!(proxy.heads()[0].starts_with("connect example.org:443 http/1.1"));
}

#[test]
fn a_broker_that_sends_too_much_is_cut() {
    let big = format!(r#"{{"t":"{}"}}"#, "x".repeat(10_000));
    let packets = (0..50)
        .map(|i| published(&format!("s/{i}"), &big))
        .collect();
    let b = broker(packets, false);
    let get = Get {
        max_bytes: 100_000,
        ..listening(b.at, 3000)
    };
    let start = Instant::now();
    let r = client(loopback()).get(&get).unwrap();
    let all: Vec<serde_json::Value> = serde_json::from_slice(&r.bytes).unwrap();
    assert!((5..20).contains(&all.len()), "{}", all.len());
    assert!(start.elapsed() < Duration::from_secs(2));
    // A length that no record has.
    let b = broker(vec![vec![0x30, 0xff, 0xff, 0xff, 0x7f]], false);
    let e = client(loopback()).get(&listening(b.at, 3000)).unwrap_err();
    assert_eq!(e.code(), NetError::TooLarge.code());
}
