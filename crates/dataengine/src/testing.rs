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

    fn download(&self, get: &Get, file: &mut std::fs::File) -> Result<u64, NetError> {
        let r = self.get(get)?;
        std::io::Write::write_all(file, &r.bytes).map_err(NetError::File)?;
        Ok(r.bytes.len() as u64)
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

/// A whole picture of one color.
pub fn picture(rgba: [u8; 4]) -> Vec<u8> {
    picture_of(|_, _| rgba)
}

/// A whole picture of these colors; its rows take the five filters in turn.
pub fn picture_of(color: impl Fn(usize, usize) -> [u8; 4]) -> Vec<u8> {
    let mut raw = Vec::new();
    let mut above = vec![0_u8; 1024];
    for y in 0..256 {
        let line: Vec<u8> = (0..256).flat_map(|x| color(x, y)).collect();
        raw.push((y % 5) as u8);
        for i in 0..line.len() {
            let (a, c) = if i < 4 {
                (0, 0)
            } else {
                (i32::from(line[i - 4]), i32::from(above[i - 4]))
            };
            let b = i32::from(above[i]);
            let paeth = [a, b, c].into_iter().min_by_key(|v| (a + b - c - v).abs());
            let guess = [0, a, b, (a + b) / 2, paeth.unwrap()][y % 5];
            raw.push(line[i].wrapping_sub(guess as u8));
        }
        above = line;
    }
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    std::io::Write::write_all(&mut z, &raw).unwrap();
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |name: &[u8], body: &[u8]| {
        let body = [name, body].concat();
        out.extend((body.len() as u32 - 4).to_be_bytes());
        let mut c = flate2::Crc::new();
        c.update(&body);
        out.extend(body);
        out.extend(c.sum().to_be_bytes());
    };
    chunk(b"IHDR", &[0, 0, 1, 0, 0, 0, 1, 0, 8, 6, 0, 0, 0]);
    chunk(b"IDAT", &z.finish().unwrap());
    chunk(b"IEND", b"");
    out
}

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
        also: Vec::new(),
        day: None,
        dated: Default::default(),
        since: None,
        places: false,
        keep: None,
    });
    d.request.as_mut().unwrap().format = definition::Format::Wms;
    d
}

/// A GRIB2 message as a model would send it: the whole world by 10°, from
/// 180° E like the files of ECMWF, 16 bits, thousandths.
pub fn grib(code: [u8; 3], run: i64, hours: u8, sum: bool, f: impl Fn(f64, f64) -> f64) -> Vec<u8> {
    message(code, run, (hours, sum.then_some((hours, 1))), f)
}

/// The same with a number of the last hours: how many, and what it is of
/// them by the table 4.10.
pub fn message(
    code: [u8; 3],
    run: i64,
    (hours, stat): (u8, Option<(u8, u8)>),
    f: impl Fn(f64, f64) -> f64,
) -> Vec<u8> {
    let time = |t: i64| {
        let t = crate::time::utc(t).unwrap();
        let mut b = (t.year() as u16).to_be_bytes().to_vec();
        b.extend([t.month(), t.day(), t.hour(), t.minute(), t.second()].map(|v| v as u8));
        b
    };
    let angle = |v: f64| {
        let n = (v.abs() * 1e6) as u32;
        (if v < 0.0 { n | 1 << 31 } else { n }).to_be_bytes()
    };
    let mut out = Vec::new();
    let mut section = |n: u8, data: &[u8]| {
        out.extend((data.len() as u32 + 5).to_be_bytes());
        out.push(n);
        out.extend(data);
    };
    let mut s = vec![0, 98, 0, 0, 34, 0, 1];
    s.extend(time(run));
    s.extend([0, 1]);
    section(1, &s);
    let mut s = vec![0, 0, 0, 2, 172, 0, 0, 0, 0, 6];
    s.extend([255; 15]);
    for n in [36u32, 19, 0, u32::MAX] {
        s.extend(n.to_be_bytes());
    }
    s.extend(angle(90.0));
    s.extend(angle(180.0));
    s.push(48);
    for v in [-90.0, 170.0, 10.0, 10.0] {
        s.extend(angle(v));
    }
    s.push(0);
    section(3, &s);
    let mut s = vec![
        0,
        0,
        0,
        if stat.is_some() { 8 } else { 0 },
        code[1],
        code[2],
        2,
        0,
        159,
        0,
        0,
        0,
        1,
    ];
    s.extend(u32::from(hours - stat.map_or(0, |s| s.0)).to_be_bytes());
    s.extend([1, 0, 0, 0, 0, 0, 255, 0, 0, 0, 0, 0]);
    if let Some((last, what)) = stat {
        s.extend(time(run + i64::from(hours) * 3600));
        s.extend([1, 0, 0, 0, 0, what, 2, 1, 0, 0, 0, last, 255, 0, 0, 0, 0]);
    }
    section(4, &s);
    let mut s = 684u32.to_be_bytes().to_vec();
    s.extend([0, 0]);
    s.extend((-30_000f32).to_be_bytes());
    s.extend([0, 0, 0, 3, 16, 0]);
    section(5, &s);
    section(6, &[255]);
    let mut s = Vec::new();
    for j in 0..19 {
        for i in 0..36 {
            let lon = (f64::from(i) * 10.0 + 360.0) % 360.0 - 180.0;
            let v = f(lon, 90.0 - f64::from(j) * 10.0);
            s.extend(
                ((v * 1000.0).round() as i32 + 30_000)
                    .to_be_bytes()
                    .split_at(2)
                    .1,
            );
        }
    }
    section(7, &s);
    out.extend(b"7777");
    let mut whole = b"GRIB\0\0".to_vec();
    whole.extend([code[0], 2]);
    whole.extend((out.len() as u64 + 16).to_be_bytes());
    whole.extend(out);
    whole
}

/// Temperature, rain and wind 6 and 12 hours after 00 and 12 UTC.
pub fn model(id: &str) -> Definition {
    let mut d = definition(id);
    d.shape = definition::Shape::Raster;
    d.kind = definition::Kind::Forecast;
    d.bbox = [-180.0, -90.0, 180.0, 90.0];
    d.mapping = Default::default();
    d.schedule.fresh_for = "36h".into();
    let r = d.request.as_mut().unwrap();
    r.format = definition::Format::Grib2;
    r.urls = vec!["https://example.org/{date}/{hour}/{step}.grib2".into()];
    d.grid = Some(
        toml::from_str(
            r##"
            index = "https://example.org/{date}/{hour}/{step}.index"
            runs = [0, 12]
            ready_after = "7h"
            steps = [6, 12]
            min_zoom = 0
            max_zoom = 7
            fields = [
              { id = "t", unit = "°C", params = ["2t"], codes = [[0, 0, 0]], precision = 0.1, names = { ru = "Т" } },
              { id = "p", unit = "mm", params = ["tp"], codes = [[0, 1, 193]], scale = 1000.0, precision = 0.1, sum = true, names = { ru = "О" } },
              { id = "w", unit = "m/s", params = ["10u", "10v"], codes = [[0, 2, 2], [0, 2, 3]], precision = 0.1, names = { ru = "В" } },
            ]
            layers = [
              { id = "warm", field = "t", color = "#112233", icon = "dot", names = { ru = "Т" }, open = true, bands = [[-10.0, "#0000ff"], [0.0, "#ff0000"]] },
              { id = "rain", field = "p", color = "#112233", icon = "dot", names = { ru = "О" }, bands = [[0.2, "#00ff00"]] },
            ]
            "##,
        )
        .unwrap(),
    );
    d
}

/// Files of [`model`] of one run: `t` = latitude / 10 + step, rain grows in
/// the east only, the wind is 3 to the east and 4 to the north.
pub fn model_files(run: i64) -> std::collections::HashMap<String, Vec<u8>> {
    let start = crate::time::utc(run).unwrap();
    let mut out = std::collections::HashMap::new();
    for step in [6u8, 12] {
        let h = f64::from(step);
        let all = [
            (
                "2t",
                grib([0, 0, 0], run, step, false, |_, lat| lat / 10.0 + h),
            ),
            (
                "tp",
                grib([0, 1, 193], run, step, true, |lon, _| {
                    if lon >= 0.0 { h * h / 1000.0 } else { 0.0 }
                }),
            ),
            ("10u", grib([0, 2, 2], run, step, false, |_, _| 3.0)),
            ("10v", grib([0, 2, 3], run, step, false, |_, _| 4.0)),
        ];
        let (mut index, mut file) = (String::new(), Vec::new());
        for (name, m) in all {
            let (date, time) = (start.strftime("%Y%m%d"), start.strftime("%H%M"));
            index += &format!(
                "{{\"domain\": \"g\", \"date\": \"{date}\", \"time\": \"{time}\", \"step\": \"{step}\", \"levtype\": \"sfc\", \"param\": \"{name}\", \"_offset\": {}, \"_length\": {}}}\n",
                file.len(),
                m.len()
            );
            file.extend(m);
        }
        let at = start.strftime("https://example.org/%Y%m%d/%H/");
        out.insert(format!("{at}{step}.index"), index.into_bytes());
        out.insert(format!("{at}{step}.grib2"), file);
    }
    out
}

impl Bench {
    /// Serves files with parts of them, 404 for others.
    pub fn files(&self, files: std::collections::HashMap<String, Vec<u8>>) {
        self.answers(move |g| {
            let all = files.get(&g.url).ok_or(NetError::Http(404))?;
            Ok(match g.range {
                Some((a, b)) => reply(all.get(a as usize..=b as usize).ok_or(NetError::Damaged)?),
                None => reply(all.clone()),
            })
        });
    }
}
