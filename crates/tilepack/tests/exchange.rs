//! COG and 3D Tiles out of a small made-up relief, and damaged ones.

use geocore::body::{EARTH, MOON};
use geocore::mercator::WorldPoint;
use geocore::{Frame, TileId};
use geoformat::raster::{BLOBS, CELLS, HeightTile, SAMPLES};
use geoformat::{ContainerWriter, FileKind};
use std::path::Path;
use tilepack::cog::{self, Block, Place, Samples};
use tilepack::grid::Grids;
use tilepack::tiles3d::{self, Set};
use tilepack::zip;

fn height(lon: f64, lat: f64) -> f64 {
    lon * 10.0 + lat * 20.0
}

fn relief(path: &Path, frame: Frame, west: f64) {
    let mut w = ContainerWriter::create(path, FileKind::Raster).unwrap();
    w.section(*b"META", br#"{"max_zoom":1,"bbox":[-180,-85,180,85]}"#)
        .unwrap();
    let mut b = w.blobs(BLOBS).unwrap();
    let mut tiles: Vec<(u64, Vec<u8>)> = Vec::new();
    for (z, x, y) in [(0, 0, 0), (1, 0, 0), (1, 1, 0), (1, 0, 1), (1, 1, 1)] {
        let tile = TileId::new(z, x, y).unwrap();
        let (left, top, side) = tile.origin();
        let cell = side / CELLS as u64;
        let one = |i: usize| {
            let at = |o: u64, n: usize| (o + n as u64 * cell).min(u32::MAX.into()) as u32;
            let p = WorldPoint {
                x: at(left, i % SAMPLES),
                y: at(top, i / SAMPLES),
            }
            .to_coord();
            let (lon, lat) = frame.inverse(p.lon_deg(), p.lat_deg());
            if lon < west {
                f32::NAN
            } else {
                height(lon, lat) as f32
            }
        };
        let t = HeightTile::new((0..SAMPLES * SAMPLES).map(one).collect()).unwrap();
        if t.has_data() {
            tiles.push((tile.key(), t.encode(10, 1).unwrap()));
        }
    }
    tiles.sort();
    for (k, t) in &tiles {
        b.push(*k, t).unwrap();
    }
    b.finish().unwrap();
    w.finish().unwrap();
}

fn grids(dir: &Path, west: f64) -> Grids {
    let path = dir.join("terrain.jgf");
    relief(&path, Frame::Main, west);
    Grids::open(&MOON, &[(Frame::Main, &path)], (1.0, 0.0)).unwrap()
}

#[test]
fn numbers_go_into_a_cog_and_back() {
    let dir = tempfile::tempdir().unwrap();
    let g = grids(dir.path(), -90.0);
    let path = dir.path().join("a.tif");
    cog::write_grid(&path, &g, [-180.0, -90.0, 180.0, 90.0], 2048).unwrap();
    cog::check(&path, &MOON).unwrap();
    for reduced in [1usize, 2, 4] {
        let t = cog::open(&path, &MOON, reduced).unwrap();
        assert_eq!((t.width, t.height), (2048 / reduced, 1024 / reduced));
        assert!(t.is_numbers());
        for (lon, lat) in [(10.0, 40.0), (-60.0, -30.0), (170.0, 5.0)] {
            let x = ((lon - t.origin.0) / t.step.0).round() as usize;
            let y = ((t.origin.1 - lat) / t.step.1).round() as usize;
            let (w, h) = t.block;
            let v = t.read_block(x / w, y / h).unwrap()[y % h * w + x % w];
            let there = (
                t.origin.0 + x as f64 * t.step.0,
                t.origin.1 - y as f64 * t.step.1,
            );
            assert!(
                (f64::from(v) - height(there.0, there.1)).abs() < 10.0,
                "{v} at {there:?}"
            );
        }
        // West of the data, and beyond the last parallel of the frame.
        let block = t.read_block(0, 0).unwrap();
        assert!(block[0].is_nan() && block[t.block.0 * (t.height / 2).min(511) + 1].is_nan());
    }
    assert!(cog::open(&path, &MOON, 8).is_err());
    // It lies about no body: neither for us nor for the reader of the Earth.
    assert!(cog::open(&path, &EARTH, 1).is_err());
    assert!(geosource::geotiff::GeoTiff::open(&path).is_err());

    // The directories come first and the full picture last.
    let d = std::fs::read(&path).unwrap();
    assert_eq!(&d[..8], b"II\x2a\0\x08\0\0\0");
    for bad in [
        [-180.0, 0.0, 190.0, 90.0],
        [0.0, 0.0, 0.0, 1.0],
        [f64::NAN, 0.0, 1.0, 1.0],
    ] {
        assert!(cog::write_grid(&path, &g, bad, 100).is_err());
    }
}

#[test]
fn colors_go_into_a_cog_and_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.tif");
    let place = Place {
        body: &MOON,
        bbox: [10.0, 10.0, 20.0, 15.0],
        width: 600,
        height: 300,
    };
    cog::write(&path, &place, Samples::Colors(4), |_, points| {
        let one = |p: &Option<(f64, f64)>| match p {
            Some((lon, lat)) => [(lon * 10.0) as u8, (lat * 10.0) as u8, 7, 255],
            None => [0; 4],
        };
        Ok(Block::Colors(points.iter().flat_map(one).collect()))
    })
    .unwrap();
    cog::check(&path, &MOON).unwrap();
    let t = cog::open(&path, &MOON, 1).unwrap();
    assert_eq!((t.channels(), t.depth(), t.grid()), (4, 8, (2, 1)));
    let b = t.read_colors(0, 0).unwrap();
    assert_eq!(b[..4], [100, 149, 7, 255]);
    assert_eq!(cog::open(&path, &MOON, 2).unwrap().width, 300);

    let good = std::fs::read(&path).unwrap();
    for cut in (0..good.len()).step_by(61) {
        std::fs::write(&path, &good[..cut]).unwrap();
        assert!(cog::check(&path, &MOON).is_err(), "{cut}");
    }
    for i in (0..good.len().min(1200)).chain((1200..good.len()).step_by(97)) {
        let mut bad = good.clone();
        bad[i] ^= 0xff;
        std::fs::write(&path, &bad).unwrap();
        let _ = cog::check(&path, &MOON);
    }
}

#[test]
fn relief_goes_into_3d_tiles() {
    let dir = tempfile::tempdir().unwrap();
    let g = grids(dir.path(), 0.0);
    let path = dir.path().join("a.zip");
    let s = tiles3d::export(&path, &g, [-10.0, -10.0, 10.0, 10.0], 3).unwrap();
    // The west is not known but for half a cell of the grid, which only the
    // tiles along the meridian see.
    assert_eq!((s.tiles, s.contents), (17, 17));
    let set = Set::open(&path).unwrap();
    assert_eq!(set.check().unwrap(), s);
    let (json, kind) = set.get("tileset.json").unwrap().unwrap();
    assert_eq!(kind, "application/json");
    let v: serde_json::Value = serde_json::from_slice(&json).unwrap();
    assert_eq!(
        v["extensions"]["3DTILES_ellipsoid"]["radii"][0],
        1_737_400.0
    );
    let error = |v: &serde_json::Value| v["geometricError"].as_f64().unwrap();
    let child = &v["root"]["children"][0];
    assert!(error(&v) > error(&v["root"]) && error(&v["root"]) > error(child));
    let (glb, kind) = set.get("0.glb").unwrap().unwrap();
    assert_eq!(kind, "model/gltf-binary");

    // Every vertex is on the sphere, at its height and not lower than a wall.
    let long = |at: usize| u32::from_le_bytes(glb[at..at + 4].try_into().unwrap()) as usize;
    let json: serde_json::Value = serde_json::from_slice(&glb[20..20 + long(12)]).unwrap();
    let bin = &glb[28 + long(12)..];
    let m = json["nodes"][0]["translation"].as_array().unwrap();
    let m: Vec<f64> = m.iter().map(|v| v.as_f64().unwrap()).collect();
    let real = |at: usize| f32::from_le_bytes(bin[at..at + 4].try_into().unwrap());
    let (from, count) = (
        json["bufferViews"][1]["byteOffset"].as_u64().unwrap() as usize,
        json["accessors"][1]["count"].as_u64().unwrap() as usize,
    );
    let point = |i: usize| {
        let p = [0, 1, 2].map(|k| f64::from(real(from + i * 12 + k * 4)) + m[k]);
        // Back to the third axis up.
        [p[0], -p[2], p[1]]
    };
    let step = MOON.circumference() / 360.0 * 20.0 / 64.0;
    for i in 0..count {
        let p = point(i);
        let r = p.iter().map(|v| v * v).sum::<f64>().sqrt();
        let (lon, lat) = (
            p[1].atan2(p[0]).to_degrees(),
            (p[2] / r).asin().to_degrees(),
        );
        assert!((-0.75..=10.01).contains(&lon) && (-10.01..=10.01).contains(&lat));
        let off = r - MOON.radius - height(lon, lat);
        assert!(off.abs() < 10.0 || (off + step).abs() < 10.0, "{off}");
    }
    // The first triangle is seen from above.
    let index = |i: usize| usize::from(u16::from_le_bytes([bin[i * 2], bin[i * 2 + 1]]));
    let [a, b, c] = [0, 1, 2].map(|i| point(index(i)));
    let d = |p: [f64; 3], q: [f64; 3]| [0, 1, 2].map(|i| p[i] - q[i]);
    let (u, v) = (d(b, a), d(c, a));
    let n = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    assert!((0..3).map(|i| n[i] * a[i]).sum::<f64>() > 0.0);

    for bad in [
        ([0.0, 0.0, 200.0, 1.0], 1),
        ([0.0, 0.0, 1.0, 1.0], 9),
        ([-90.0, 0.0, -80.0, 1.0], 1),
    ] {
        assert!(tiles3d::export(&path, &g, bad.0, bad.1).is_err());
    }
    for i in 0..glb.len().min(2000) {
        let mut bad = glb.clone();
        bad[i] ^= 0xff;
        let _ = tiles3d::check_glb(&bad);
        assert!(tiles3d::check_glb(&glb[..i]).is_err());
    }
}

#[test]
fn a_set_of_a_stranger() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.zip");
    let root = |content: &str| {
        format!(
            r#"{{"asset":{{"version":"1.1"}},"geometricError":1,"root":{{"geometricError":1,
            "boundingVolume":{{"sphere":[0,0,0,1]}},"content":{{"uri":"{content}"}}}}}}"#
        )
    };
    let check = |files: &[(&str, &[u8])]| {
        let mut w = zip::Writer::create(&path).unwrap();
        for (n, d) in files {
            w.add(n, d).unwrap();
        }
        w.finish().unwrap();
        Set::open(&path)?.check()
    };
    let empty = br#"{"asset":{"version":"2.0"}}  "#;
    let len = empty.len() / 4 * 4;
    let mut glb = b"glTF\x02\0\0\0".to_vec();
    glb.extend((20 + len as u32).to_le_bytes());
    glb.extend((len as u32).to_le_bytes());
    glb.extend(b"JSON");
    glb.extend(&empty[..len]);
    let nested = root("a.glb");
    let top = root("sub/tileset.json");
    let s = check(&[
        ("tileset.json", top.as_bytes()),
        ("sub/tileset.json", nested.as_bytes()),
        ("sub/a.glb", &glb),
    ]);
    assert_eq!((s.as_ref().unwrap().tiles, s.unwrap().contents), (2, 1));
    for uri in [
        "../a.glb",
        "https://example.org/a.glb",
        "/a.glb",
        "none.glb",
        "tileset.json",
        "a.txt",
    ] {
        let t = root(uri);
        let files: &[(&str, &[u8])] = &[("tileset.json", t.as_bytes()), ("a.txt", b"<html>")];
        assert!(check(files).is_err(), "{uri}");
    }
    assert!(Set::open(&path).unwrap().get("a.txt").is_err());
    assert!(check(&[("a.glb", &glb)]).is_err());
    let deep = "[".repeat(100_000);
    assert!(check(&[("tileset.json", deep.as_bytes())]).is_err());
}
