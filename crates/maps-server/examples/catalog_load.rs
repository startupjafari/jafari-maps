//! Measures the catalogue of layers on a real dataset over HTTP.
//!
//! ```text
//! cargo run --release -p maps-server --example catalog_load -- .deploy/data kazakhstan [port]
//! ```
//!
//! Prints the layers with their counts, then for each window the first
//! answer and the median and the worst of the next ones.

use anyhow::{Context, ensure};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

async fn get(addr: std::net::SocketAddr, path: &str) -> anyhow::Result<(u16, Vec<u8>)> {
    let mut c = TcpStream::connect(addr).await?;
    let q = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
    c.write_all(q.as_bytes()).await?;
    // Small reads would measure the window of TCP.
    let mut all = Vec::with_capacity(4 << 20);
    c.read_to_end(&mut all).await?;
    let head = all.windows(4).position(|w| w == b"\r\n\r\n");
    let head = head.context("no answer")? + 4;
    let status = std::str::from_utf8(&all[..head])?.split(' ').nth(1);
    let status = status.context("no status")?.parse()?;
    Ok((status, all.split_off(head)))
}

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let data = PathBuf::from(args.next().context("usage: <data dir> <dataset> [port]")?);
    let id = args.next().context("which dataset?")?;
    let port: u16 = args.next().map_or(Ok(9250), |p| p.parse())?;
    let state = std::env::temp_dir().join(format!("jmaps-catalog-load-{}", std::process::id()));
    let mut config = maps_server::Config::new(&data, &state);
    config.listen = ([127, 0, 0, 1], port).into();
    config.verify_data = false;
    config.sources = false;
    config.limits.ip_per_min = 0;
    let run = tokio::runtime::Runtime::new()?;
    let result = run.block_on(measure(config, &id));
    std::fs::remove_dir_all(&state)?;
    result
}

async fn measure(config: maps_server::Config, id: &str) -> anyhow::Result<()> {
    let state = config.state_dir.clone();
    let start = Instant::now();
    let server = maps_server::start(config).await?;
    let addr = server.addr();
    let catalog = format!("/api/v1/catalog?dataset={id}");
    let list: serde_json::Value = loop {
        let (status, body) = get(addr, &catalog).await?;
        if status == 200 {
            let v: serde_json::Value = serde_json::from_slice(&body)?;
            if v["preparing"] == false {
                break v;
            }
        }
        ensure!(start.elapsed() < Duration::from_secs(600), "never ready");
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    println!("ready after {:.1} s", start.elapsed().as_secs_f64());
    for e in std::fs::read_dir(state.join("index"))?.flatten() {
        println!("{:>12} {}", e.metadata()?.len(), e.file_name().display());
    }
    for l in list["layers"].as_array().context("no layers")? {
        let categories = l["categories"].as_array().into_iter().flatten();
        let parts: Vec<String> = categories
            .map(|c| format!("{} {}", c["id"].as_str().unwrap_or("?"), c["count"]))
            .collect();
        println!("{} {}: {}", l["id"], l["count"], parts.join(", "));
    }
    let windows = [
        ("country z5", "46.4,40.5,87.4,55.5", 5.0),
        ("region z8", "74,42,80,45", 8.0),
        ("city z11", "76.7,43.1,77.1,43.4", 11.0),
        ("city z13", "76.85,43.2,77.0,43.28", 13.0),
        ("streets z16", "76.93,43.24,76.95,43.25", 16.0),
        ("mountains z11", "76.9,42.9,77.4,43.2", 11.0),
        ("Balkhash z9", "73.5,45,79,47", 9.0),
        ("hostile z24", "-180,-90,180,90", 24.0),
    ];
    let sets = [
        "education,health,shops",
        "parks,water,forest",
        "shops,transit,parking&q=%D0%BC%D0%B0%D0%B3",
    ];
    for (name, bbox, zoom) in windows {
        for layers in sets {
            let path = format!(
                "/api/v1/catalog/objects?dataset={id}&layers={layers}&bbox={bbox}&zoom={zoom}"
            );
            let (mut times, mut size) = (Vec::new(), 0);
            for _ in 0..21 {
                let t = Instant::now();
                let (status, body) = get(addr, &path).await?;
                times.push(t.elapsed().as_secs_f64() * 1e3);
                ensure!(status == 200, "{path}: {status}");
                size = body.len();
            }
            let first = times.remove(0);
            times.sort_by(f64::total_cmp);
            println!(
                "{name:14} {layers:44} first {first:6.1} ms, median {:5.1}, worst {:5.1}, {} KB",
                times[times.len() / 2],
                times[times.len() - 1],
                size / 1024
            );
        }
    }
    let t = Instant::now();
    get(addr, &catalog).await?;
    println!("catalog {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    let status = std::fs::read_to_string("/proc/self/status")?;
    for l in status
        .lines()
        .filter(|l| l.starts_with("VmHWM") || l.starts_with("Rss"))
    {
        println!("{l}");
    }
    server.shutdown().await;
    Ok(())
}
