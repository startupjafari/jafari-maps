//! Measures serving real tiles over HTTP/1.1 keep-alive connections.
//!
//! ```text
//! cargo run --release -p maps-server --example tile_load -- \
//!     .deploy/data kazakhstan [connections] [seconds] [port]
//! ```
//!
//! The server and the load run in one process and share the processor, so
//! the numbers are a lower bound for the server alone. Every body is read in
//! full and compared in length with the file.

use anyhow::{Context, bail, ensure};
use geocore::TileId;
use geoformat::{Container, FileKind, tile};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

struct Sample {
    path: String,
    len: usize,
}

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let data = PathBuf::from(args.next().context("usage: <data dir> <dataset> …")?);
    let id = args.next().context("which dataset?")?;
    let mut number = |default| args.next().map_or(Ok(default), |a| a.parse::<u64>());
    let (connections, seconds, port) = (number(32)?, number(10)?, number(9220)?);

    let dir = data.join("datasets").join(&id);
    let version = std::fs::read_to_string(dir.join("current"))?
        .trim()
        .to_owned();
    let file = Container::open(&dir.join(&version).join("tiles.jgf"), FileKind::Tiles)?;
    let blobs = file.blobs(tile::BLOBS)?;
    let step = (blobs.len() / 50_000).max(1);
    let (mut samples, mut n) = (Vec::new(), 0u64);
    blobs.for_each(|key, blob| {
        n += 1;
        if n.is_multiple_of(step)
            && let Some(t) = TileId::from_key(key)
        {
            samples.push(Sample {
                path: format!("/api/v1/tiles/{id}/{version}/{}/{}/{}", t.z, t.x, t.y),
                len: blob.len(),
            });
        }
        Ok(())
    })?;
    ensure!(!samples.is_empty(), "the dataset has no tiles");
    let mean = samples.iter().map(|s| s.len).sum::<usize>() / samples.len();
    println!(
        "{n} tiles, {} sampled, {mean} bytes on average",
        samples.len()
    );

    let state = std::env::temp_dir().join(format!("jmaps-tile-load-{}", std::process::id()));
    let mut config = maps_server::Config::new(&data, &state);
    config.listen = ([127, 0, 0, 1], u16::try_from(port)?).into();
    config.limits.ip_per_min = 0;
    let result = tokio::runtime::Runtime::new()?.block_on(run(
        config,
        samples.leak(),
        connections,
        Duration::from_secs(seconds),
    ));
    std::fs::remove_dir_all(&state)?;
    result
}

async fn run(
    config: maps_server::Config,
    samples: &'static [Sample],
    connections: u64,
    time: Duration,
) -> anyhow::Result<()> {
    let start = Instant::now();
    let server = maps_server::start(config).await?;
    // Waits for the scan that the server has begun, checksums included.
    server.reload().await;
    println!(
        "data opened, checked and indexed in {:.1?}",
        start.elapsed()
    );

    let addr = server.addr();
    let start = Instant::now();
    let mut tasks = Vec::new();
    for c in 0..connections {
        tasks.push(tokio::spawn(async move {
            let mut io = TcpStream::connect(addr).await?;
            io.set_nodelay(true)?;
            let mut buf = Vec::with_capacity(1 << 20);
            let (mut times, mut bytes) = (Vec::new(), 0u64);
            // A different stride per connection: random access to the file.
            let stride = 7919 + 2 * c as usize;
            let mut i = c as usize * 104_729;
            while start.elapsed() < time {
                i = i.wrapping_add(stride);
                let s = &samples[i % samples.len()];
                let t = Instant::now();
                let got = get(&mut io, &s.path, &mut buf).await?;
                times.push(t.elapsed());
                ensure!(got == s.len, "{}: {got} bytes instead of {}", s.path, s.len);
                bytes += got as u64;
            }
            anyhow::Ok((times, bytes))
        }));
    }
    let (mut times, mut bytes) = (Vec::new(), 0);
    for t in tasks {
        let (a, b) = t.await??;
        times.extend(a);
        bytes += b;
    }
    let secs = start.elapsed().as_secs_f64();
    times.sort_unstable();
    let at = |p: f64| times[((times.len() - 1) as f64 * p) as usize];
    println!(
        "{connections} connections, {secs:.1} s: {:.0} requests/s, {:.0} MB/s, \
         latency p50 {:.2?}, p95 {:.2?}, p99 {:.2?}, max {:.2?}",
        times.len() as f64 / secs,
        bytes as f64 / secs / 1e6,
        at(0.5),
        at(0.95),
        at(0.99),
        at(1.0),
    );
    server.shutdown().await;
    Ok(())
}

/// One request; returns the length of the body.
async fn get(io: &mut TcpStream, path: &str, buf: &mut Vec<u8>) -> anyhow::Result<usize> {
    io.write_all(format!("GET {path} HTTP/1.1\r\nhost: localhost\r\n\r\n").as_bytes())
        .await?;
    buf.clear();
    let (head, len) = loop {
        ensure!(
            io.read_buf(buf).await? > 0,
            "the server closed the connection"
        );
        if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = std::str::from_utf8(&buf[..end])?;
            if !head.starts_with("HTTP/1.1 200") {
                bail!("{path}: {}", head.lines().next().unwrap_or(""));
            }
            let len = head
                .lines()
                .find_map(|l| l.strip_prefix("content-length: "))
                .context("no length")?;
            break (end + 4, len.parse::<usize>()?);
        }
    };
    while buf.len() < head + len {
        ensure!(io.read_buf(buf).await? > 0, "the body is cut off");
    }
    Ok(buf.len() - head)
}
