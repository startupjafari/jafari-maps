//! Measures how positions of 1000 invented devices are taken, over HTTP.
//!
//! ```text
//! cargo run --release -p maps-server --example track_load -- [port] [seconds]
//! ```
//!
//! First the devices are made known: each is an entry of the audit log, which
//! waits for the disk. Then at the pace of life: every device sends its last 10 points, one per
//! second of its time, every 10 seconds, while the last positions are asked
//! for once a second. Then as fast as the server takes them. The state is a
//! directory of its own and is removed; the limits of requests are off, that
//! of points is not measured here. Client and server share the processor.

use anyhow::{Context, ensure};
use http_body_util::{BodyExt, Full};
use hyper::Request;
use hyper::body::Bytes;
use hyper::client::conn::http1::{SendRequest, handshake};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::TcpStream;

const DEVICES: usize = 1000;
const CONNECTIONS: usize = 16;
const PASSWORD: &str = "only for this measurement";

struct Client {
    addr: SocketAddr,
    http: SendRequest<Full<Bytes>>,
    auth: (&'static str, String),
}

impl Client {
    async fn new(addr: SocketAddr, auth: (&'static str, String)) -> anyhow::Result<Self> {
        let io = TcpStream::connect(addr).await?;
        io.set_nodelay(true)?;
        let (http, connection) = handshake(TokioIo::new(io)).await?;
        tokio::spawn(connection);
        Ok(Self { addr, http, auth })
    }

    async fn ask(&mut self, method: &str, path: &str, body: &Value) -> anyhow::Result<Answer> {
        let mut r = Request::builder().method(method).uri(path);
        r = r.header("host", self.addr.to_string());
        r = r.header("origin", format!("http://{}", self.addr));
        r = r.header(self.auth.0, &self.auth.1);
        let bytes = if body.is_null() {
            Bytes::new()
        } else {
            r = r.header("content-type", "application/json");
            body.to_string().into()
        };
        self.http.ready().await?;
        let start = Instant::now();
        let r = self.http.send_request(r.body(Full::new(bytes))?).await?;
        let cookies = r.headers().get_all("set-cookie").iter();
        let cookies = cookies.filter_map(|v| v.to_str().ok()?.split(';').next());
        let cookies = cookies.collect::<Vec<_>>().join("; ");
        let status = r.status().as_u16();
        let body = r.into_body().collect().await?.to_bytes();
        let ms = start.elapsed().as_secs_f64() * 1e3;
        ensure!(
            status < 300,
            "{method} {path}: {status} {}",
            String::from_utf8_lossy(&body)
        );
        Ok(Answer { ms, cookies, body })
    }
}

struct Answer {
    ms: f64,
    cookies: String,
    body: Bytes,
}

fn time(ms: i64) -> anyhow::Result<String> {
    Ok(jiff::Timestamp::from_millisecond(ms)?.to_string())
}

/// `n` points of a drive around a circle, the last at `end`, milliseconds.
fn points(device: usize, n: i64, end: i64) -> anyhow::Result<Vec<Value>> {
    let one = |i: i64| {
        let at = end - (n - 1 - i) * 1000;
        let a = (at / 1000) as f64 / 300.0 + device as f64;
        let place = [70.0 + a.cos() * 0.03, 48.0 + a.sin() * 0.03];
        Ok(json!({"at": time(at)?, "position": place, "speed": 7.5, "heading": 90.0}))
    };
    (0..n).map(one).collect()
}

fn print(name: &str, mut ms: Vec<f64>) {
    ms.sort_by(f64::total_cmp);
    let at = |p: f64| ms[((ms.len() - 1) as f64 * p) as usize];
    println!(
        "{name}: {} answers, median {:.1} ms, 99% {:.1} ms, worst {:.1} ms",
        ms.len(),
        at(0.5),
        at(0.99),
        at(1.0)
    );
}

fn size(state: &Path) -> u64 {
    let files = ["tracks.db", "tracks.db-wal"].map(|f| std::fs::metadata(state.join(f)));
    files.into_iter().flatten().map(|m| m.len()).sum()
}

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let port: u16 = args.next().map_or(Ok(9297), |p| p.parse())?;
    let seconds: u64 = args.next().map_or(Ok(20), |p| p.parse())?;
    let dir = std::env::temp_dir().join(format!("jmaps-track-load-{}", std::process::id()));
    let result = tokio::runtime::Runtime::new()?.block_on(measure(dir.clone(), port, seconds));
    std::fs::remove_dir_all(&dir)?;
    result
}

async fn measure(dir: PathBuf, port: u16, seconds: u64) -> anyhow::Result<()> {
    let mut config = maps_server::Config::new(dir.join("data"), dir.join("state"));
    config.listen = ([127, 0, 0, 1], port).into();
    config.sources = false;
    let l = &mut config.limits;
    (l.ip_per_min, l.user_per_min, l.track_points_per_min) = (0, 0, 0);
    let server = maps_server::start(config.clone()).await?;
    let (addr, state) = (server.addr(), config.state_dir.clone());
    tokio::task::spawn_blocking(move || {
        maps_server::backup::create_org(&config, "Measurement", "owner", "Owner", PASSWORD)
    })
    .await??;
    let mut owner = Client::new(addr, ("x-nothing", String::new())).await?;
    let sign_in = json!({"login": "owner", "password": PASSWORD});
    let r = owner.ask("POST", "/api/v1/auth/login", &sign_in).await?;
    owner.auth = ("cookie", r.cookies);
    let on = json!({"enabled": true});
    owner.ask("PATCH", "/api/v1/tracks/settings", &on).await?;
    let key = json!({"name": "devices", "scopes": ["tracks:write"], "rate_per_min": 100_000});
    let key: Value = serde_json::from_slice(&owner.ask("POST", "/api/v1/keys", &key).await?.body)?;
    let key = Arc::new(format!("Bearer {}", key["key"].as_str().context("no key")?));

    let start = Instant::now();
    let mut first = Client::new(addr, ("authorization", key.to_string())).await?;
    let mut ms = Vec::new();
    for device in 0..DEVICES {
        let end = jiff::Timestamp::now().as_millisecond() - 86_400_000;
        let body = json!({"device": format!("test-{device}"), "points": points(device, 1, end)?});
        ms.push(first.ask("POST", "/api/v1/tracks/points", &body).await?.ms);
    }
    println!(
        "{DEVICES} new devices in {:.1} s",
        start.elapsed().as_secs_f64()
    );
    print("first points", ms);
    // The server has closed the idle connection.
    let mut owner = Client::new(addr, owner.auth).await?;

    let start = Instant::now();
    let began = jiff::Timestamp::now().as_millisecond();
    let step = Duration::from_secs_f64(10.0 / DEVICES as f64);
    let rounds = (seconds / 10).max(1) as usize;
    let mut senders = Vec::new();
    for c in 0..CONNECTIONS {
        let key = key.clone();
        senders.push(tokio::spawn(async move {
            let mut client = Client::new(addr, ("authorization", key.to_string())).await?;
            let (mut ms, mut late) = (Vec::new(), Duration::ZERO);
            for n in (c..DEVICES * rounds).step_by(CONNECTIONS) {
                let due = step * n as u32;
                tokio::time::sleep_until((start + due).into()).await;
                let end = began + due.as_millis() as i64;
                let device = n % DEVICES;
                let body =
                    json!({"device": format!("test-{device}"), "points": points(device, 10, end)?});
                late = late.max(start.elapsed().saturating_sub(due));
                let r = client.ask("POST", "/api/v1/tracks/points", &body).await?;
                let v: Value = serde_json::from_slice(&r.body)?;
                ensure!(v["accepted"] == 10, "{v}");
                ms.push(r.ms);
            }
            anyhow::Ok((ms, late))
        }));
    }
    let mut looks = Vec::new();
    while start.elapsed() < Duration::from_secs(rounds as u64 * 10) {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let r = owner.ask("GET", "/api/v1/tracks/latest", &Value::Null);
        looks.push(r.await?.ms);
    }
    let (mut all, mut late) = (Vec::new(), Duration::ZERO);
    for s in senders {
        let (ms, l) = s.await??;
        all.extend(ms);
        late = late.max(l);
    }
    println!(
        "{DEVICES} devices, one point per second, sent by 10, {} s",
        rounds * 10
    );
    print("points", all);
    print("last positions of all", looks);
    println!(
        "the client was late by {:.0} ms at most",
        late.as_secs_f64() * 1e3
    );
    let before = size(&state);

    // As fast as it goes: older points, 100 at a time.
    let start = Instant::now();
    let rounds = 5i64;
    let mut senders = Vec::new();
    for c in 0..CONNECTIONS {
        let key = key.clone();
        senders.push(tokio::spawn(async move {
            let mut client = Client::new(addr, ("authorization", key.to_string())).await?;
            let mut ms = Vec::new();
            for round in 1..=rounds {
                for device in (c..DEVICES).step_by(CONNECTIONS) {
                    let end = began - round * 3_600_000;
                    let body = json!({"device": format!("test-{device}"), "points": points(device, 100, end)?});
                    let r = client.ask("POST", "/api/v1/tracks/points", &body).await?;
                    let v: Value = serde_json::from_slice(&r.body)?;
                    ensure!(v["accepted"] == 100, "{v}");
                    ms.push(r.ms);
                }
            }
            anyhow::Ok(ms)
        }));
    }
    let mut all = Vec::new();
    for s in senders {
        all.extend(s.await??);
    }
    let took = start.elapsed().as_secs_f64();
    let n = DEVICES as f64 * 100.0 * rounds as f64;
    println!(
        "at full speed by 100: {n} points in {took:.1} s, {:.0} a second",
        n / took
    );
    print("points", all);
    let from = time(began - 6 * 3_600_000)?;
    let path = format!("/api/v1/tracks/test-0?from={from}");
    let r = owner.ask("GET", &path, &Value::Null).await?;
    let v: Value = serde_json::from_slice(&r.body)?;
    println!("a track of {} points: {:.1} ms", v["points"], r.ms);
    server.shutdown().await;
    let grown = size(&state) as f64 - before as f64;
    println!(
        "on disk: {} bytes, {:.0} per point of the second part",
        size(&state),
        grown / n
    );
    Ok(())
}
