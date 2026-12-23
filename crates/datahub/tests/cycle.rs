//! The whole way of the data without the internet: a file, the hub, a package,
//! the repository over HTTP, another machine, an update, going back.

use dataengine::definition::Format;
use dataengine::{Definition, Engine, Mode, Query, RunState, net::Policy};
use datahub::hub::{Hub, Pack};
use datahub::repo::{self, Installed, LayerState, Repo, RepoError};
use datahub::{publish, serve};
use mappackage::{Control, Error, Run, SigningKey, TrustStore};
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

#[path = "cycle/tls.rs"]
mod tls;

const SOURCE: &str = r##"
id = "wells"
readiness = "ready"
group = "other"
theme = "wells"
color = "#0b7285"
icon = "droplet"
shape = "point"
kind = "reference"
bbox = [46.0, 40.0, 88.0, 56.0]
[names]
ru = "Скважины"
[license]
id = "CC-BY-4.0"
attribution = "Test"
url = "https://example.org/license"
store = true
redistribute = true
[schedule]
every = "1d"
fresh_for = "30d"
at_least = "1h"
[mapping]
id = "id"
name = { ru = "properties.name" }
"##;

fn definition(id: &str, redistribute: bool) -> Definition {
    let mut d: Definition = toml::from_str(SOURCE).unwrap();
    d.id = id.into();
    d.license.redistribute = redistribute;
    d
}

/// Points with names that do not compress to nothing.
fn points(dir: &Path, n: usize, mark: &str) -> PathBuf {
    let features: Vec<_> = (0..n)
        .map(|i| {
            let noise = blake3::hash(format!("{i}").as_bytes()).to_hex();
            // The first ten are the ones that change.
            let name = if i < 10 { mark } else { &noise[..] };
            serde_json::json!({ "type": "Feature", "id": format!("w{i}"),
                "properties": { "name": name },
                "geometry": { "type": "Point", "coordinates":
                    [50.0 + (i % 300) as f64 / 10.0, 41.0 + (i / 300) as f64 / 10.0] } })
        })
        .collect();
    let p = dir.join(format!("{mark}.geojson"));
    let all = serde_json::json!({ "type": "FeatureCollection", "features": features });
    fs::write(&p, all.to_string()).unwrap();
    p
}

fn loopback() -> Policy {
    Policy {
        air_gapped: true,
        internal: vec![("127.0.0.0".parse().unwrap(), 8)],
        ..Policy::default()
    }
}

fn hub(dir: &Path) -> Hub {
    Hub::open(dir, Mode::AirGapped, Policy::default()).unwrap()
}

/// The isolated server.
struct Server {
    dir: PathBuf,
    engine: Arc<Engine>,
    trust: TrustStore,
}

impl Server {
    fn new(dir: &Path, key: &SigningKey) -> Self {
        let mut trust = TrustStore::open(&dir.join("trust")).unwrap();
        trust.add("hub", key.public()).unwrap();
        Self {
            engine: hub(&dir.join("state")).engine,
            dir: dir.into(),
            trust,
        }
    }

    fn unpack(&self, p: &Path) -> Result<mappackage::UnpackedLayers, Error> {
        mappackage::unpack_layers(p, &self.dir.join("staging"), &self.trust, &())
    }

    fn install(&self, p: &Path, older: bool) -> Result<Vec<dataengine::Run>, dataengine::Error> {
        let u = self.unpack(p).unwrap();
        let r = self.engine.import_layers(&u.files, older);
        u.remove().unwrap();
        r
    }

    fn installed(&self) -> Installed {
        let mut i = Installed::default();
        for s in self.engine.sources().unwrap() {
            if let Some(v) = s.current {
                let kept = self.engine.versions(&s.definition.id).unwrap();
                let state = LayerState {
                    version: v.version,
                    fetched: v.fetched,
                    kept: kept.iter().map(|v| v.version).collect(),
                };
                i.layers.insert(s.definition.id, state);
            }
        }
        i
    }

    fn name_of(&self, id: &str) -> String {
        let o = self.engine.object("wells", id).unwrap();
        o.names["ru"].clone()
    }

    fn count(&self) -> u64 {
        let q = Query {
            limit: 1,
            ..Query::default()
        };
        self.engine.query("wells", &q).unwrap().1
    }
}

fn start(dir: PathBuf) -> SocketAddr {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            tx.send(l.local_addr().unwrap()).unwrap();
            axum::serve(l, serve::router(dir)).await.unwrap();
        });
    });
    rx.recv().unwrap()
}

/// Passes connections on, but breaks the first `breaks` answers with a
/// package after `after` bytes.
fn bad_line(to: SocketAddr, after: usize, breaks: usize) -> (SocketAddr, Arc<AtomicUsize>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let broken = Arc::new(AtomicUsize::new(0));
    let count = broken.clone();
    std::thread::spawn(move || {
        for c in l.incoming() {
            let (mut c, count) = (c.unwrap(), count.clone());
            std::thread::spawn(move || {
                let mut request = Vec::new();
                let mut b = [0; 1024];
                while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                    match c.read(&mut b) {
                        Ok(n) if n > 0 => request.extend(&b[..n]),
                        _ => return,
                    }
                }
                let text = String::from_utf8(request).unwrap();
                let text = text.replacen("\r\n", "\r\nConnection: close\r\n", 1);
                let mut s = TcpStream::connect(to).unwrap();
                s.write_all(text.as_bytes()).unwrap();
                let mut answer = Vec::new();
                s.read_to_end(&mut answer).unwrap();
                let cut = text.contains("/packages/") && count.load(Relaxed) < breaks;
                if cut {
                    count.fetch_add(1, Relaxed);
                }
                let n = if cut {
                    after.min(answer.len())
                } else {
                    answer.len()
                };
                let _ = c.write_all(&answer[..n]);
            });
        }
    });
    (addr, broken)
}

struct StopAt(u64, Run, AtomicU64);

impl Control for StopAt {
    fn progress(&self, done: u64, _: u64) {
        self.2.fetch_max(done, Relaxed);
    }
    fn state(&self) -> Run {
        if self.2.load(Relaxed) >= self.0 {
            self.1
        } else {
            Run::Go
        }
    }
}

fn pack(version: &str, base: Option<&str>) -> Pack {
    Pack {
        layers: vec!["wells".into()],
        themes: vec![],
        id: "kz".into(),
        version: Some(version.into()),
        base: base.map(Into::into),
        region: None,
        bbox: None,
        out: None,
    }
}

#[test]
fn from_a_file_to_an_isolated_server_and_back() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let key = SigningKey::generate(&t.join("key")).unwrap();
    let h = hub(&t.join("hub"));
    let (packages, repo_dir) = (h.packages(), t.join("hub/repo"));

    // Collected and packed.
    h.engine.add(definition("wells", true)).unwrap();
    let r = h
        .engine
        .import_file("wells", Format::Geojson, &points(t, 9000, "first"))
        .unwrap();
    assert_eq!((r.state, r.added), (RunState::Done, 9000), "{r:?}");
    let (_, one) = h.pack(&pack("1", None), &key, &()).unwrap();
    assert_eq!((one.layers[0].objects, one.layers[0].base), (9000, None));
    let e = h.pack(&pack("2", Some("1")), &key, &()).unwrap_err();
    assert_eq!(e.to_string(), datahub::hub::NOTHING_NEW);
    let c1 = publish::publish(&packages, &repo_dir, &key, 5).unwrap();
    assert_eq!(c1.packages.len(), 1);

    // Another machine sees the catalogue only through its own network.
    let s = Server::new(&t.join("server"), &key);
    let real = start(repo_dir.clone());
    let (line, broken) = bad_line(real, 100_000, 1);
    let url = format!("http://{line}/");
    let r = Repo::new(
        &url,
        Policy {
            internal: vec![],
            ..loopback()
        },
    );
    let e = r.catalog(&s.trust, None).unwrap_err();
    assert_eq!(e.code(), "air_gapped", "{e}");
    let r = Repo::new(&url, loopback());
    let e = r.catalog(&TrustStore::default(), None).unwrap_err();
    assert_eq!(e.code(), "bad_signature", "by no key that is trusted");
    let signed = r.catalog(&s.trust, None).unwrap();
    assert_eq!((&signed.catalog, signed.signer.as_str()), (&c1, "hub"));

    let up = repo::updates(&signed.catalog, &s.installed());
    assert_eq!((up.len(), up[0].packages.len()), (1, 1));
    let entry = &up[0].packages[0];
    assert!(entry.bytes > 300_000, "{}", entry.bytes);

    // Paused, then over a line that breaks, then complete.
    let down = t.join("server/packages");
    let c = StopAt(1, Run::Pause, AtomicU64::new(0));
    let e = r.download(entry, &down, &c).unwrap_err();
    assert!(matches!(e, RepoError::Package(Error::Paused)), "{e}");
    let part = down.join(format!("{}.part", entry.file));
    let mut last = fs::metadata(&part).unwrap().len();
    let mut tries = 0;
    let file = loop {
        match r.download(entry, &down, &()) {
            Ok(f) => break f,
            Err(RepoError::Net(_)) => {
                let now = fs::metadata(&part).unwrap().len();
                assert!(now >= last && now < entry.bytes, "{now} after {last}");
                (last, tries) = (now, tries + 1);
                assert!(tries < 3);
            }
            Err(e) => panic!("{e}"),
        }
    };
    assert_eq!(broken.load(Relaxed), 1, "the line did break");
    assert!(!part.exists());
    assert_eq!(publish::hash(&file).unwrap(), entry.blake3);

    // Installed.
    let u = s.unpack(&file).unwrap();
    let p = s.engine.preview_layers(&u.files).unwrap();
    assert_eq!((p[0].1.added, p[0].1.removed), (9000, 0));
    u.remove().unwrap();
    s.install(&file, false).unwrap();
    assert_eq!((s.count(), s.name_of("w3")), (9000, "first".into()));
    assert!(repo::updates(&c1, &s.installed()).is_empty());

    // An update: ten objects are changed, two removed.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    h.engine
        .import_file("wells", Format::Geojson, &points(t, 8998, "second"))
        .unwrap();
    let (delta_path, delta) = h.pack(&pack("2", Some("1")), &key, &()).unwrap();
    let (_, full) = h.pack(&pack("2", None), &key, &()).unwrap();
    let ch = delta.changes.unwrap();
    assert_eq!((ch.added, ch.changed, ch.removed), (0, 10, 2));
    assert_eq!(delta.layers[0].objects, 8998);
    assert!(
        delta.bytes * 50 < full.bytes,
        "{} {}",
        delta.bytes,
        full.bytes
    );
    let c2 = publish::publish(&packages, &repo_dir, &key, 5).unwrap();
    assert_eq!(c2.packages.len(), 3);
    publish::verify(&repo_dir, &s.trust).unwrap();

    // An old catalogue would hide it.
    let e = r
        .catalog(&s.trust, Some("2999-01-01T00:00:00Z"))
        .unwrap_err();
    assert_eq!(e.code(), "catalog_older");
    let new = r.catalog(&s.trust, Some(&c1.issued)).unwrap().catalog;
    let up = repo::updates(&new, &s.installed());
    assert_eq!(up[0].packages.len(), 1);
    assert_eq!(up[0].packages[0].base.as_deref(), Some("1"));
    assert_eq!(up[0].full.as_ref().unwrap().base, None);
    // Who has nothing gets the newest whole, not the first and the update.
    let up_new = repo::updates(&new, &Installed::default());
    let ways: Vec<_> = up_new[0]
        .packages
        .iter()
        .map(|e| e.version.as_str())
        .collect();
    assert_eq!(ways.last(), Some(&"2"));
    let file2 = r.download(&up[0].packages[0], &down, &()).unwrap();
    assert_eq!(
        publish::hash(&file2).unwrap(),
        publish::hash(&delta_path).unwrap()
    );
    s.install(&file2, false).unwrap();
    assert_eq!((s.count(), s.name_of("w3")), (8998, "second".into()));

    // Not old over new, unless somebody decides so.
    let e = s.install(&file, false).unwrap_err();
    assert!(matches!(e, dataengine::Error::Older), "{e}");
    assert_eq!(s.name_of("w3"), "second");

    // Back to what was, and forward again.
    let before = s.engine.versions("wells").unwrap();
    let old = before.iter().find(|v| !v.current).unwrap().version;
    s.engine.rollback("wells", old).unwrap();
    assert_eq!((s.count(), s.name_of("w3")), (9000, "first".into()));
    s.install(&file2, false).unwrap();
    assert_eq!(s.name_of("w3"), "second");

    // An update without its base leaves everything as it was.
    let s2 = Server::new(&t.join("server2"), &key);
    let e = s2.install(&file2, false).unwrap_err();
    assert!(matches!(e, dataengine::Error::WrongBase), "{e}");
    assert!(s2.installed().layers.is_empty());

    // A file replaced on the web server is not accepted, however it is signed.
    let entry = new
        .packages
        .iter()
        .find(|e| e.file == file_name(&file2))
        .unwrap();
    let place = repo_dir.join("packages").join(&entry.file);
    let mut bytes = fs::read(&place).unwrap();
    let n = bytes.len();
    bytes[n / 2] ^= 1;
    fs::remove_file(&place).unwrap();
    fs::write(&place, &bytes).unwrap();
    let other = t.join("other");
    let e = r.download(entry, &other, &()).unwrap_err();
    assert_eq!(e.code(), "package_damaged");
    assert_eq!(fs::read_dir(&other).unwrap().count(), 0);
    publish::verify(&repo_dir, &s.trust).unwrap_err();
}

fn file_name(p: &Path) -> &str {
    p.file_name().unwrap().to_str().unwrap()
}

#[test]
fn data_that_may_not_be_passed_on_stays() {
    let tmp = tempfile::tempdir().unwrap();
    let key = SigningKey::generate(&tmp.path().join("key")).unwrap();
    let h = hub(&tmp.path().join("hub"));
    h.engine.add(definition("wells", false)).unwrap();
    let file = points(tmp.path(), 20, "x");
    h.engine
        .import_file("wells", Format::Geojson, &file)
        .unwrap();
    let e = h.pack(&pack("1", None), &key, &()).unwrap_err();
    assert!(e.to_string().contains("license"), "{e}");
    let mut all = pack("1", None);
    all.layers.clear();
    assert!(h.pack(&all, &key, &()).is_err(), "nothing else is there");
    assert_eq!(fs::read_dir(h.packages()).unwrap().count(), 0);
}

#[test]
fn a_cut_has_only_its_area() {
    let tmp = tempfile::tempdir().unwrap();
    let key = SigningKey::generate(&tmp.path().join("key")).unwrap();
    let h = hub(&tmp.path().join("hub"));
    h.engine.add(definition("wells", true)).unwrap();
    let file = points(tmp.path(), 300, "x");
    h.engine
        .import_file("wells", Format::Geojson, &file)
        .unwrap();
    let mut p = pack("1", None);
    p.bbox = Some([49.0, 40.5, 54.95, 42.0]);
    let (_, i) = h.pack(&p, &key, &()).unwrap();
    assert_eq!((i.layers[0].objects, i.bbox), (50, p.bbox));
    // The whole is not a base for a cut, nor the other way round.
    let e = h.pack(&pack("2", Some("1")), &key, &()).unwrap_err();
    assert!(e.to_string().contains("another area"), "{e}");
}

#[test]
fn the_server_gives_only_what_is_published() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let key = SigningKey::generate(&t.join("hub-key")).unwrap();
    let h = hub(&t.join("hub"));
    h.engine.add(definition("wells", true)).unwrap();
    for v in ["1", "2", "3", "4"] {
        let file = points(t, 40, &format!("mark{v}"));
        h.engine
            .import_file("wells", Format::Geojson, &file)
            .unwrap();
        h.pack(&pack(v, None), &key, &()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1100));
        publish::publish(&h.packages(), &t.join("repo"), &key, 2).unwrap();
    }
    let c = publish::publish(&h.packages(), &t.join("repo"), &key, 2).unwrap();
    let files: Vec<_> = c.packages.iter().map(|e| e.file.as_str()).collect();
    assert_eq!(files, ["kz-3.jmp", "kz-4.jmp"]);
    assert_eq!(fs::read_dir(h.packages()).unwrap().count(), 2);
    assert!(!t.join("repo/packages/kz-1.jmp").exists());

    fs::write(t.join("repo/packages/secret.jmp"), b"x").unwrap();
    fs::write(t.join("repo/notes.txt"), b"x").unwrap();
    let to = start(t.join("repo"));
    let ask = |method: &str, path: &str, more: &str| {
        let mut s = TcpStream::connect(to).unwrap();
        let q = format!("{method} {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n{more}\r\n");
        s.write_all(q.as_bytes()).unwrap();
        let mut b = Vec::new();
        s.read_to_end(&mut b).unwrap();
        let at = b.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let status: u16 = String::from_utf8_lossy(&b[9..12]).parse().unwrap();
        (status, b[at + 4..].to_vec())
    };
    for bad in [
        "/",
        "/notes.txt",
        "/packages/",
        "/packages/secret.jmp",
        "/packages/..%2fnotes.txt",
        "/packages/../notes.txt",
        "/packages/..%2f..%2fhub-key",
        "/../hub-key",
        "//hub-key",
        "/packages/kz-1.jmp",
        "/packages/%2e%2e",
        "/packages/kz-4.jmp%00",
    ] {
        assert_eq!(ask("GET", bad, "").0, 404, "{bad}");
    }
    assert_eq!(ask("POST", "/catalog.json", "").0, 405);
    assert_eq!(ask("GET", "/healthz", "").0, 200);
    let whole = fs::read(t.join("repo/packages/kz-4.jmp")).unwrap();
    assert_eq!(ask("GET", "/packages/kz-4.jmp", ""), (200, whole.clone()));
    assert_eq!(ask("HEAD", "/packages/kz-4.jmp", ""), (200, vec![]));
    let r = ask("GET", "/packages/kz-4.jmp", "Range: bytes=100-\r\n");
    assert_eq!(r, (206, whole[100..].to_vec()));
    let r = ask("GET", "/packages/kz-4.jmp", "Range: bytes=100-109\r\n");
    assert_eq!(r, (206, whole[100..110].to_vec()));
    let r = ask("GET", "/packages/kz-4.jmp", "Range: bytes=9999999-\r\n");
    assert_eq!(r.0, 416);
    let more = "Range: bytes=100-\r\nIf-Range: \"other\"\r\n";
    assert_eq!(ask("GET", "/packages/kz-4.jmp", more).0, 200);
}
