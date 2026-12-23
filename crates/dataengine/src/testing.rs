//! A source, a network and a clock for the tests.

use crate::definition::{Definition, Names};
use crate::net::{Get, NetError, Reply};
use crate::sync::Fetch;
use crate::*;
use std::sync::atomic::{AtomicI64, Ordering::SeqCst};

pub const NOW: i64 = 1_800_000_000;

/// GeoJSON of `https://example.org/<id>` within Kazakhstan.
pub fn definition(id: &str) -> Definition {
    toml::from_str(&format!(
        r##"
        id = "{id}"
        readiness = "ready"
        group = "live"
        theme = "tests"
        color = "#112233"
        icon = "dot"
        shape = "point"
        kind = "observation"
        bbox = [46.0, 40.0, 88.0, 56.0]
        names = {{ ru = "Проверка" }}
        license = {{ id = "CC0-1.0", attribution = "Test", url = "https://example.org/l", store = true, redistribute = true }}
        schedule = {{ every = "1h", fresh_for = "2h", at_least = "1m" }}
        request = {{ format = "json", urls = ["https://example.org/{id}"] }}
        mapping = {{ records = "list", id = "id", lon = "lon", lat = "lat", category = "c", name = {{ ru = "name" }}, observed = ["t"], observed_format = "unix", until = "until", props = [{{ id = "v", path = "v", names = {{ ru = "v" }} }}, {{ id = "snapshot", path = "snapshot", names = {{ ru = "s" }} }}] }}
        "##
    ))
    .unwrap()
}

pub fn point(id: &str, lon: f64, lat: f64) -> Object {
    Object {
        id: id.into(),
        geometry: Shape::Point([lon, lat]),
        names: Names::new(),
        category: None,
        observed: None,
        until: None,
        props: Default::default(),
    }
}

type Answer = Arc<dyn Fn(&Get) -> Result<Reply, NetError> + Send + Sync>;

/// Answers with a function and remembers the requests.
pub struct FakeNet {
    pub answer: Mutex<Answer>,
    pub log: Mutex<Vec<Get>>,
}

impl Fetch for Arc<FakeNet> {
    fn get(&self, get: &Get) -> Result<Reply, NetError> {
        store::lock(&self.log).push(get.clone());
        // Not under the lock: several sources ask at the same time.
        let answer = store::lock(&self.answer).clone();
        answer(get)
    }
}

pub fn reply(bytes: impl Into<Vec<u8>>) -> Reply {
    let bytes = bytes.into();
    Reply {
        status: 200,
        transferred: bytes.len() as u64,
        bytes,
        ..Reply::default()
    }
}

/// Records as the source of [`definition`] gives them.
pub fn list(records: &[serde_json::Value]) -> String {
    serde_json::json!({ "list": records }).to_string()
}

/// `n` points in a row, all with the value `v`.
pub fn row(n: usize, v: i64) -> Vec<serde_json::Value> {
    (0..n)
        .map(|i| {
            serde_json::json!({ "id": format!("o{i}"), "lon": 60.0 + i as f64 * 0.01, "lat": 45.0,
                "name": format!("Объект {i}"), "c": if i % 2 == 0 { "even" } else { "odd" }, "v": v })
        })
        .collect()
}

/// Turns bytes around: a test sees whether the key was sealed.
pub struct Turned;

impl Secrets for Turned {
    fn seal(&self, plain: &[u8]) -> anyhow::Result<Vec<u8>> {
        Ok(plain.iter().map(|b| !b).collect())
    }
    fn open(&self, sealed: &[u8]) -> anyhow::Result<zeroize::Zeroizing<Vec<u8>>> {
        Ok(zeroize::Zeroizing::new(sealed.iter().map(|b| !b).collect()))
    }
}

pub struct Bench {
    pub dir: tempfile::TempDir,
    pub net: Arc<FakeNet>,
    pub time: Arc<AtomicI64>,
    pub mode: Mode,
    pub keep: u32,
}

impl Bench {
    pub fn new(mode: Mode) -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
            net: Arc::new(FakeNet {
                answer: Mutex::new(Arc::new(|_| Err(NetError::Connect))),
                log: Mutex::default(),
            }),
            time: Arc::new(AtomicI64::new(NOW)),
            mode,
            keep: 10,
        }
    }

    pub fn open(&self) -> Arc<Engine> {
        self.try_open().unwrap()
    }

    pub fn try_open(&self) -> Result<Arc<Engine>> {
        struct Nobody;
        impl Geocoder for Nobody {
            fn locate(&self, a: &str) -> Option<[f64; 2]> {
                (a == "Абая 10").then_some([76.9, 43.2])
            }
        }
        let time = self.time.clone();
        let options = Options {
            dir: self.dir.path().join("engine"),
            mode: self.mode,
            net: net::Policy::default(),
            secrets: Arc::new(Turned),
            geocoder: Some(Arc::new(Nobody)),
            keep: self.keep,
        };
        let clock = Box::new(move || time.load(SeqCst));
        Ok(Arc::new(Engine::with(
            options,
            Arc::new(self.net.clone()),
            clock,
        )?))
    }

    /// An engine with the source `a`, disabled like any new one.
    pub fn with_source(&self) -> Arc<Engine> {
        let e = self.open();
        e.add(definition("a")).unwrap();
        e
    }

    pub fn answers(&self, f: impl Fn(&Get) -> Result<Reply, NetError> + Send + Sync + 'static) {
        *store::lock(&self.net.answer) = Arc::new(f);
    }

    pub fn serves(&self, records: &[serde_json::Value]) {
        let body = list(records);
        self.answers(move |_| Ok(reply(body.clone())));
    }

    pub fn pass(&self, seconds: i64) {
        self.time.fetch_add(seconds, SeqCst);
    }

    /// Serves these records, waits long enough and syncs `a`.
    pub fn sync(&self, e: &Engine, records: &[serde_json::Value]) -> Run {
        self.serves(records);
        self.pass(100);
        e.sync("a", "manual").unwrap()
    }

    pub fn requests(&self) -> usize {
        store::lock(&self.net.log).len()
    }
}

pub const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\x01\0\0\0\x01\0\x08\x06\0\0\0\0\0\0\0\0\0\0\0IEND\xae\x42\x60\x82";

/// Pictures in two zooms instead of objects.
pub fn raster(id: &str) -> Definition {
    let mut d = definition(id);
    d.shape = definition::Shape::Raster;
    d.mapping = Default::default();
    d.raster = Some(definition::Raster {
        layer: "l".into(),
        style: String::new(),
        min_zoom: 3,
        max_zoom: 4,
        detail: None,
    });
    d.request.as_mut().unwrap().format = definition::Format::Wms;
    d
}
