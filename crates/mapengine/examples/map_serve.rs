//! A tiny tile server for checking the SDK in a browser without Jafari Maps
//! Server. For local development only.
//!
//! map_serve TILES.jgf ROOT PORT [TERRAIN.jgf]

use geocore::TileId;
use geoformat::{Container, FileKind, tile};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn reply(s: &mut TcpStream, status: &str, kind: &str, body: &[u8]) -> std::io::Result<()> {
    write!(
        s,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: max-age=600\r\nConnection: keep-alive\r\n\r\n",
        body.len()
    )?;
    s.write_all(body)
}

fn file(root: &Path, path: &str) -> Option<(Vec<u8>, &'static str)> {
    let full = root
        .join(path.trim_start_matches('/'))
        .canonicalize()
        .ok()?;
    // Nothing outside the served directory.
    if !full.starts_with(root) {
        return None;
    }
    let kind = match full.extension()?.to_str()? {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    };
    Some((std::fs::read(full).ok()?, kind))
}

fn serve(
    s: TcpStream,
    tiles: &Container,
    terrain: Option<&Container>,
    root: &Path,
) -> std::io::Result<()> {
    let blobs = tiles.blobs(tile::BLOBS).map_err(std::io::Error::other)?;
    let heights = terrain
        .map(|t| t.blobs(geoformat::raster::BLOBS))
        .transpose()
        .map_err(std::io::Error::other)?;
    let mut out = s.try_clone()?;
    let mut input = BufReader::new(s);
    loop {
        let mut line = String::new();
        if input.by_ref().take(8192).read_line(&mut line)? == 0 {
            return Ok(());
        }
        loop {
            let mut h = String::new();
            if input.by_ref().take(8192).read_line(&mut h)? <= 2 {
                break;
            }
        }
        let path = line
            .split(' ')
            .nth(1)
            .unwrap_or("/")
            .split('?')
            .next()
            .unwrap_or("/");
        let api = path.strip_prefix("/api/v1/").and_then(|p| {
            let (kind, rest) = p.split_once('/')?;
            match kind {
                "tiles" => Some((&blobs, rest)),
                "terrain" => Some((heights.as_ref()?, rest)),
                _ => None,
            }
        });
        if let Some((blobs, rest)) = api {
            let n: Vec<u32> = rest
                .split('/')
                .skip(2)
                .filter_map(|v| v.parse().ok())
                .collect();
            let id = match n[..] {
                [z, x, y] => u8::try_from(z).ok().and_then(|z| TileId::new(z, x, y)),
                _ => None,
            };
            match id.map(|id| blobs.get(id.key())) {
                Some(Ok(Some(b))) => reply(&mut out, "200 OK", "application/x-jafari-tile", b)?,
                Some(Ok(None)) => reply(&mut out, "204 No Content", "text/plain", b"")?,
                _ => reply(&mut out, "400 Bad Request", "text/plain", b"")?,
            }
        } else if let Some((data, kind)) = file(root, path) {
            reply(&mut out, "200 OK", kind, &data)?;
        } else {
            reply(&mut out, "404 Not Found", "text/plain", b"")?;
        }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let tiles = Arc::new(Container::open(a[0].as_ref(), FileKind::Tiles).expect("tiles.jgf"));
    let terrain = a
        .get(3)
        .map(|p| Arc::new(Container::open(p.as_ref(), FileKind::Raster).expect("terrain.jgf")));
    let root: PathBuf = Path::new(&a[1]).canonicalize().expect("a directory");
    let port: u16 = a[2].parse().expect("a port");
    let listener = TcpListener::bind(("127.0.0.1", port)).expect("a free port");
    println!("http://127.0.0.1:{port}/");
    for s in listener.incoming().flatten() {
        let (tiles, terrain, root) = (tiles.clone(), terrain.clone(), root.clone());
        std::thread::spawn(move || {
            let _ = serve(s, &tiles, terrain.as_deref(), &root);
        });
    }
}
