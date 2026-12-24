//! The repository over HTTPS with certificates of an authority of one's own.

use super::*;
use dataengine::net::Ca;
use datahub::listen::{self, CertStore, Limits, Tls};
use std::process::Command;
use std::time::{Duration, Instant};

struct Authority {
    issuer: rcgen::Issuer<'static, rcgen::KeyPair>,
    pem: String,
}

impl Authority {
    fn new() -> Self {
        let key = rcgen::KeyPair::generate().unwrap();
        let mut p = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
        p.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
        let pem = p.self_signed(&key).unwrap().pem();
        Self {
            issuer: rcgen::Issuer::new(p, key),
            pem,
        }
    }

    fn issue(&self, name: &str, last_year: i32, to: &Tls) {
        let key = rcgen::KeyPair::generate().unwrap();
        let mut p = rcgen::CertificateParams::new(vec![name.to_owned()]).unwrap();
        p.not_before = rcgen::date_time_ymd(2020, 1, 1);
        p.not_after = rcgen::date_time_ymd(last_year, 1, 1);
        let cert = p.signed_by(&key, &self.issuer).unwrap();
        fs::write(&to.cert, cert.pem()).unwrap();
        fs::write(&to.key, key.serialize_pem()).unwrap();
    }

    fn trusted(&self, dir: &Path) -> Policy {
        let file = dir.join("ca.pem");
        fs::write(&file, &self.pem).unwrap();
        Policy {
            ca: Some(Ca::read(&file).unwrap()),
            ..loopback()
        }
    }
}

fn files(dir: &Path) -> Tls {
    Tls {
        cert: dir.join("tls.crt"),
        key: dir.join("tls.key"),
    }
}

fn start(dir: PathBuf, tls: &Tls, limits: Limits) -> SocketAddr {
    let certs = CertStore::open(tls.clone()).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            tx.send(l.local_addr().unwrap()).unwrap();
            let never = std::future::pending();
            listen::run(l, Some(certs), serve::router(dir), limits, never)
                .await
                .unwrap();
        });
    });
    rx.recv().unwrap()
}

/// Passes bytes on without understanding them. The first connection that has
/// answered with `after` bytes is closed there. Counts the bytes of answers.
fn cutting(to: SocketAddr, after: usize) -> (SocketAddr, Arc<AtomicUsize>, Arc<AtomicUsize>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let (cuts, passed) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let counts = (cuts.clone(), passed.clone());
    std::thread::spawn(move || {
        for c in l.incoming() {
            let (mut c, mut s) = (c.unwrap(), TcpStream::connect(to).unwrap());
            let (mut c2, mut s2) = (c.try_clone().unwrap(), s.try_clone().unwrap());
            std::thread::spawn(move || {
                let _ = std::io::copy(&mut c2, &mut s2);
                let _ = s2.shutdown(std::net::Shutdown::Write);
            });
            let (cuts, passed) = (cuts.clone(), passed.clone());
            std::thread::spawn(move || {
                let (mut b, mut here) = ([0; 4096], 0);
                while let Ok(n @ 1..) = s.read(&mut b) {
                    if c.write_all(&b[..n]).is_err() {
                        break;
                    }
                    passed.fetch_add(n, Relaxed);
                    here += n;
                    if here >= after && cuts.compare_exchange(0, 1, Relaxed, Relaxed).is_ok() {
                        break;
                    }
                }
                let _ = c.shutdown(std::net::Shutdown::Both);
                let _ = s.shutdown(std::net::Shutdown::Both);
            });
        }
    });
    (addr, counts.0, counts.1)
}

#[test]
fn over_https_from_the_hub_to_an_isolated_server() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let key = SigningKey::generate(&t.join("key")).unwrap();
    let h = hub(&t.join("hub"));
    h.engine.add(definition("wells", true)).unwrap();
    h.engine
        .import_file("wells", Format::Geojson, &points(t, 9000, "first"))
        .unwrap();
    h.pack(&pack("1", None), &key, &()).unwrap();
    let repo_dir = t.join("hub/repo");
    publish::publish(&h.packages(), &repo_dir, &key, 5).unwrap();

    let (ours, foreign) = (Authority::new(), Authority::new());
    let tls = files(t);
    ours.issue("127.0.0.1", 2100, &tls);
    let limits = Limits {
        reload_interval: Duration::from_millis(50),
        ..Limits::default()
    };
    let real = start(repo_dir, &tls, limits);
    let (line, cuts, passed) = cutting(real, 150_000);
    let url = format!("https://{line}");
    let s = Server::new(&t.join("server"), &key);
    let policy = ours.trusted(t);

    // The catalogue, a download that is cut and goes on, the installation.
    let r = Repo::new(&url, policy.clone());
    let signed = r.catalog(&s.trust, None).unwrap();
    let up = repo::updates(&signed.catalog, &s.installed());
    let entry = &up[0].packages[0];
    assert!(entry.bytes > 300_000, "{}", entry.bytes);
    let file = r.download(entry, &t.join("down"), &()).unwrap();
    assert_eq!(cuts.load(Relaxed), 1, "the line did break");
    let passed = passed.load(Relaxed) as u64;
    assert!(
        passed < entry.bytes + 100_000,
        "{passed}: not from the start"
    );
    assert_eq!(publish::hash(&file).unwrap(), entry.blake3);
    s.install(&file, false).unwrap();
    assert_eq!(s.count(), 9000);

    // Always a new client: an open connection would hide a new certificate.
    let ask = |policy: &Policy| {
        let r = Repo::new(&url, policy.clone()).catalog(&s.trust, None);
        r.map(|_| ()).map_err(|e| e.code().into_owned())
    };
    let code = |c: &str| Err(c.to_owned());
    // Unknown to the system, and to those who trust another authority.
    assert_eq!(ask(&loopback()), code("certificate_untrusted"));
    let other = t.join("other");
    fs::create_dir(&other).unwrap();
    assert_eq!(ask(&foreign.trusted(&other)), code("certificate_untrusted"));

    // Replaced while it runs: every time the clients see the new one.
    let until = |want: Result<(), String>| {
        let start = Instant::now();
        while ask(&policy) != want {
            assert!(start.elapsed() < Duration::from_secs(10), "{want:?}");
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    ours.issue("127.0.0.1", 2021, &tls);
    until(code("certificate_expired"));
    ours.issue("hub.example.kz", 2100, &tls);
    until(code("certificate_name"));
    // An unusable one does not replace what works.
    fs::write(&tls.key, "no key").unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(ask(&policy), code("certificate_name"));
    ours.issue("127.0.0.1", 2100, &tls);
    until(Ok(()));

    // No way round over plain HTTP on the same port.
    let mut c = TcpStream::connect(real).unwrap();
    c.write_all(b"GET /catalog.json HTTP/1.1\r\nHost: x\r\n\r\n")
        .unwrap();
    let mut answer = Vec::new();
    let _ = c.read_to_end(&mut answer);
    assert!(!answer.starts_with(b"HTTP"), "{answer:?}");
}

/// A certificate of our own authority for a name of the Internet: whoever has
/// its key must not read what goes there.
#[test]
fn the_own_authority_does_not_vouch_for_the_internet() {
    let tmp = tempfile::tempdir().unwrap();
    let ours = Authority::new();
    let tls = files(tmp.path());
    ours.issue("example.org", 2100, &tls);
    let real = start(tmp.path().into(), &tls, Limits::default());
    // A gateway that connects everything to that server.
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let gateway = format!("http://{}", l.local_addr().unwrap());
    let asked = Arc::new(AtomicUsize::new(0));
    let count = asked.clone();
    std::thread::spawn(move || {
        for c in l.incoming() {
            let (mut c, mut head) = (c.unwrap(), Vec::new());
            while !head.ends_with(b"\r\n\r\n") {
                let mut b = [0];
                c.read_exact(&mut b).unwrap();
                head.push(b[0]);
            }
            assert!(head.starts_with(b"CONNECT example.org:443 "));
            count.fetch_add(1, Relaxed);
            c.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
            let mut s = TcpStream::connect(real).unwrap();
            let (mut c2, mut s2) = (c.try_clone().unwrap(), s.try_clone().unwrap());
            std::thread::spawn(move || std::io::copy(&mut c2, &mut s2));
            std::thread::spawn(move || std::io::copy(&mut s, &mut c));
        }
    });
    let policy = Policy {
        air_gapped: false,
        gateway: Some(gateway),
        ..ours.trusted(tmp.path())
    };
    let get = dataengine::net::Get {
        url: "https://example.org/healthz".into(),
        ..Default::default()
    };
    let e = dataengine::net::Client::new(policy).get(&get).unwrap_err();
    assert_eq!(e.code(), "certificate_untrusted");
    assert_eq!(asked.load(Relaxed), 1);
}

#[test]
fn a_wrong_file_of_the_authority_is_seen_at_once() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("ca.pem");
    assert!(Ca::read(&file).is_err());
    for text in [
        "",
        "text",
        "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n",
    ] {
        fs::write(&file, text).unwrap();
        assert!(Ca::read(&file).is_err(), "{text:?}");
    }
}

#[test]
fn silent_and_superfluous_connections_are_closed() {
    let tmp = tempfile::tempdir().unwrap();
    let tls = files(tmp.path());
    Authority::new().issue("127.0.0.1", 2100, &tls);
    let limits = Limits {
        connections: 2,
        header_timeout: Duration::from_millis(1500),
        ..Limits::default()
    };
    let at = start(tmp.path().into(), &tls, limits);
    let closed = |c: &mut TcpStream| {
        c.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let start = Instant::now();
        assert!(!matches!(c.read(&mut [0; 16]), Ok(1..)));
        start.elapsed()
    };
    let mut silent: Vec<_> = (0..2).map(|_| TcpStream::connect(at).unwrap()).collect();
    std::thread::sleep(Duration::from_millis(200));
    let mut third = TcpStream::connect(at).unwrap();
    assert!(closed(&mut third) < Duration::from_secs(1), "at once");
    for c in &mut silent {
        assert!(closed(c) < Duration::from_secs(5), "after the time");
    }
}

/// Runs `jmaps-hub serve` that has to refuse, and returns what it says.
fn refusal(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> String {
    let mut c = Command::new(env!("CARGO_BIN_EXE_jmaps-hub"));
    for (name, _) in std::env::vars_os() {
        let n = name.to_string_lossy();
        if n.starts_with("JMAPS_") || n.starts_with("LC_") || n == "LANG" {
            c.env_remove(name);
        }
    }
    c.args(["serve", "--listen"]).args(args);
    c.envs(env.iter().copied())
        .current_dir(dir)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());
    let mut child = c.spawn().unwrap();
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > Duration::from_secs(10) {
            child.kill().unwrap();
            panic!("it runs with {args:?} {env:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let out = child.wait_with_output().unwrap();
    assert!(!out.status.success(), "{args:?} {env:?}");
    String::from_utf8(out.stderr).unwrap()
}

#[test]
fn nothing_is_given_out_openly_by_mistake() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let tls = files(t);
    Authority::new().issue("127.0.0.1", 2100, &tls);
    let other = Tls {
        cert: t.join("other.crt"),
        key: t.join("other.key"),
    };
    Authority::new().issue("127.0.0.1", 2100, &other);
    let own = "127.0.0.1:0";
    for open in ["0.0.0.0:0", "[::]:0"] {
        let e = refusal(t, &[open], &[]);
        assert!(e.contains("--tls-cert") && e.contains("--insecure"), "{e}");
    }
    // Compose passes what is not set as empty.
    let e = refusal(
        t,
        &["0.0.0.0:0"],
        &[("JMAPS_HUB_INSECURE", ""), ("JMAPS_HUB_TLS_CERT", "")],
    );
    assert!(e.contains("--insecure"), "{e}");
    // Tokens need TLS whatever is said, and a file that is named has to be there.
    let open = ["0.0.0.0:0", "--insecure"];
    datahub::access::create(&t.join("tokens"), "office").unwrap();
    let e = refusal(t, &open, &[("JMAPS_HUB_TOKENS", "tokens")]);
    assert!(e.contains("tokens do not travel"), "{e}");
    let e = refusal(t, &[own, "--tokens", "lost"], &[]);
    assert!(e.contains("lost"), "{e}");
    let e = refusal(t, &["0.0.0.0:0"], &[("JMAPS_LANG", "ru")]);
    assert!(
        e.starts_with("Ошибка: ") && e.contains("открыт в сеть"),
        "{e}"
    );
    // One of the two, by an argument or a variable.
    let e = refusal(t, &[own, "--tls-cert", "tls.crt"], &[]);
    assert!(e.contains("--tls-key"), "{e}");
    let e = refusal(t, &[own], &[("JMAPS_HUB_TLS_KEY", "tls.key")]);
    assert!(e.contains("--tls-cert"), "{e}");
    // Files that are not there, not of the kind, not of one pair.
    fs::write(t.join("empty"), "").unwrap();
    for (cert, key, what) in [
        ("none", "tls.key", "certificate none"),
        ("tls.crt", "none", "private key none"),
        ("empty", "tls.key", "no certificate in empty"),
        ("tls.crt", "tls.crt", "private key tls.crt"),
        ("tls.crt", "other.key", "do not belong together"),
    ] {
        // Even where plain HTTP would be allowed.
        let args = [own, "--insecure", "--tls-cert", cert, "--tls-key", key];
        let e = refusal(t, &args, &[]);
        assert!(e.contains(what), "{cert} {key}: {e}");
    }
}
