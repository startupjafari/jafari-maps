//! Heights: tiles, points and route profiles.

use super::mapdata::{activate, build, publish, write_manifest};
use super::osm::Map;
use super::*;
use geocore::mercator::WorldPoint;
use geocore::{Coord, TileId};
use geoformat::raster::{BLOBS, CELLS, HeightTile, SAMPLES};
use geoformat::{ContainerWriter, FileKind};

const ZOOM: u8 = 11;
/// What META claims.
const BOX: [f64; 4] = [76.0, 43.0, 78.0, 44.0];
/// Where there are tiles.
const TILES: [f64; 4] = [76.85, 43.2, 77.0, 43.4];

/// Metres north of the origin of [`Map::position`].
fn north(lat: f64) -> f64 {
    (lat - 43.25) * 111_097.6
}

fn tile_at(lon: f64, lat: f64) -> TileId {
    TileId::containing(WorldPoint::from_coord(Coord::from_degrees(lon, lat)), ZOOM)
}

fn write_terrain(path: &Path, height: impl Fn(f64, f64) -> f64) {
    let (a, b) = (tile_at(TILES[0], TILES[3]), tile_at(TILES[2], TILES[1]));
    let mut tiles = Vec::new();
    for y in a.y..=b.y {
        for x in a.x..=b.x {
            let tile = TileId::new(ZOOM, x, y).unwrap();
            let (left, top, side) = tile.origin();
            let cell = side / CELLS as u64;
            let heights = (0..SAMPLES * SAMPLES).map(|i| {
                let p = WorldPoint {
                    x: (left + (i % SAMPLES) as u64 * cell) as u32,
                    y: (top + (i / SAMPLES) as u64 * cell) as u32,
                }
                .to_coord();
                height(p.lon_deg(), p.lat_deg()) as f32
            });
            let blob = HeightTile::new(heights.collect())
                .unwrap()
                .encode(10, 3)
                .unwrap();
            tiles.push((tile.key(), blob));
        }
    }
    // A coarse tile that knows a height everywhere: it must never be asked.
    let coarse = HeightTile::new(vec![9000.0; SAMPLES * SAMPLES]).unwrap();
    let whole = TileId::new(0, 0, 0).unwrap();
    tiles.push((whole.key(), coarse.encode(100, 3).unwrap()));
    tiles.sort();
    let mut w = ContainerWriter::create(path, FileKind::Raster).unwrap();
    let meta = json!({"max_zoom": ZOOM, "bbox": BOX, "source": "test"});
    w.section(*b"META", meta.to_string().as_bytes()).unwrap();
    let mut b = w.blobs(BLOBS).unwrap();
    for (key, blob) in &tiles {
        b.push(*key, blob).unwrap();
    }
    b.finish().unwrap();
    w.finish().unwrap();
}

/// A dataset with terrain and a road graph that knows about it.
fn publish_hills(data: &Path, id: &str, map: &Map, height: impl Fn(f64, f64) -> f64) {
    let dir = build(data, id, "1");
    write_terrain(&dir.join("terrain.jgf"), height);
    std::fs::write(dir.join("roads.pbf"), map.pbf()).unwrap();
    routing::build(
        &dir.join("roads.pbf"),
        Some(&dir.join("terrain.jgf")),
        &dir.join("graph.jgf"),
        "{}",
        &|_, _| (),
    )
    .unwrap();
    write_manifest(&dir, id, "1");
    activate(data, id, "1");
}

/// 6 km to the north.
fn road() -> Map {
    let mut map = Map::default();
    map.node(1, 0.0, 0.0, "").node(2, 0.0, 6000.0, "").way(
        1,
        &[1, 2],
        "highway=residential name=Long_street",
    );
    map
}

fn ask(map: &Map, profile: &str, to: f64) -> Value {
    let points = [map.position(0.0, 0.0), map.position(0.0, to)];
    json!({"profile": profile, "points": points, "lang": "en"})
}

fn number(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("{v} is not a number"))
}

#[tokio::test(flavor = "multi_thread")]
async fn terrain_tiles_are_served_like_map_tiles() {
    let s = TestServer::with(|d, _| {
        publish(&d.join("data"), "flat", "1");
        publish_hills(&d.join("data"), "kz", &road(), |_, lat| {
            800.0 + north(lat) / 10.0
        });
    })
    .await;
    let mut c = s.client();
    let list = c.get("/api/v1/datasets").await.json();
    let of = |id: &str| {
        let all = list.as_array().unwrap();
        all.iter().find(|d| d["id"] == id).unwrap().clone()
    };
    assert_eq!(
        of("kz")["terrain"],
        json!({"max_zoom": ZOOM, "bbox": BOX}),
        "nothing else from META"
    );
    assert_eq!(
        of("kz")["capabilities"],
        json!(["tiles", "routing", "terrain", "features"])
    );
    assert_eq!(of("flat")["terrain"], Value::Null);
    assert_eq!(of("flat")["capabilities"], json!(["tiles", "features"]));

    let t = tile_at(76.9, 43.25);
    let url = |z: u8, x: u32, y: u32| format!("/api/v1/terrain/kz/1/{z}/{x}/{y}");
    let r = c.get(&url(t.z, t.x, t.y)).await;
    assert_eq!(r.status, 200);
    assert_eq!(r.header("content-type"), "application/x-jafari-terrain");
    assert_eq!(
        r.header("cache-control"),
        "public, max-age=31536000, immutable"
    );
    assert!(HeightTile::decode(&r.body).unwrap().has_data());
    let tag = r.header("etag").to_owned();
    let mut again = s.client().header("if-none-match", &tag);
    let r = again.get(&url(t.z, t.x, t.y)).await;
    assert_eq!((r.status, r.body.len()), (304, 0));
    let r = again.get(&url(t.z, t.x + 1, t.y)).await;
    assert_ne!(r.status, 304, "the tag is of one tile");
    let r = c.get(&url(ZOOM, 0, 0)).await;
    assert_eq!((r.status, r.body.len()), (204, 0));
    assert!(r.header("cache-control").contains("immutable"));
    for (path, status, code) in [
        (url(ZOOM + 1, 0, 0), 404, "not_found"),
        (url(1, 2, 0), 400, "bad_request"),
        ("/api/v1/terrain/kz/2/0/0/0".into(), 404, "unknown_version"),
        ("/api/v1/terrain/xx/1/0/0/0".into(), 404, "unknown_dataset"),
        ("/api/v1/terrain/flat/1/0/0/0".into(), 404, "not_found"),
    ] {
        let r = c.get(&path).await;
        assert_eq!((r.status, r.code().as_str()), (status, code), "{path}");
        assert_eq!(r.header("cache-control"), "no-store", "{path}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_closed_server_gives_heights_only_with_the_right_scope() {
    let s = TestServer::with(|d, c| {
        c.public_access = false;
        publish_hills(&d.join("data"), "kz", &road(), |_, _| 800.0);
    })
    .await;
    let mut owner = s.org("owner").await;
    let mut tiles = s.key(&mut owner, json!({"scopes": ["tiles"]})).await;
    let mut other = s.key(&mut owner, json!({"scopes": ["routing"]})).await;
    let t = tile_at(76.9, 43.25);
    let url = format!("/api/v1/terrain/kz/1/{}/{}/{}", t.z, t.x, t.y);
    let points = json!({"points": [[76.9, 43.25]]});
    for (c, status) in [
        (&mut s.client(), 401),
        (&mut other, 403),
        (&mut tiles, 200),
        (&mut owner, 200),
    ] {
        let r = c.get(&url).await;
        assert_eq!(r.status, status);
        if status == 200 {
            assert!(r.header("cache-control").starts_with("private"));
        }
        let r = c.post("/api/v1/elevation", points.clone()).await;
        assert_eq!(r.status, status);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn heights_of_points() {
    let s = TestServer::with(|d, c| {
        publish(&d.join("data"), "flat", "1");
        publish_hills(&d.join("data"), "kz", &road(), |_, lat| {
            800.0 + 0.05 * north(lat)
        });
        // Room for one tile only: the answers must not depend on the cache.
        c.limits.height_cache_bytes = 300_000;
        c.limits.ip_heavy_per_min = 100;
    })
    .await;
    let mut c = s.client();
    let ask = |points: Value| json!({"points": points});
    let mut many = vec![json!([10.0, 10.0]), json!([76.1, 43.9])];
    many.extend((0..510).map(|i| {
        let lon = if i % 2 == 0 { 76.86 } else { 76.99 };
        json!([lon, 43.21 + 0.18 * f64::from(i) / 510.0])
    }));
    let r = c.post("/api/v1/elevation", ask(json!(many))).await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(r.header("cache-control"), "no-store");
    let r = r.json();
    let heights = r["heights"].as_array().unwrap();
    assert_eq!(heights.len(), 512);
    assert_eq!(heights[..2], [Value::Null, Value::Null], "unknown, never 0");
    for (h, p) in heights.iter().zip(&many).skip(2) {
        let want = 800.0 + 0.05 * north(number(&p[1]));
        assert!((number(h) - want).abs() < 0.2, "{h} instead of {want}");
    }
    many.push(json!([76.9, 43.25]));
    for bad in [
        ask(json!([])),
        ask(json!(many)),
        ask(json!([[76.9, 91.0]])),
        ask(json!([[181.0, 43.0]])),
        ask(json!([[76.9]])),
        ask(json!([[76.9, null]])),
        ask(json!([["76.9", "43.25"]])),
        json!({}),
        json!([[76.9, 43.25]]),
    ] {
        let r = c.post("/api/v1/elevation", bad).await;
        assert_eq!((r.status, r.code().as_str()), (400, "bad_request"));
    }
    let one = ask(json!([[76.9, 43.25]]));
    for (dataset, code) in [("flat", "no_terrain_data"), ("xx", "unknown_dataset")] {
        let path = format!("/api/v1/elevation?dataset={dataset}");
        let r = c.post(&path, one.clone()).await;
        assert_eq!((r.status, r.code().as_str()), (404, code));
    }
    let r = c.post("/api/v1/elevation?dataset=kz", one.clone()).await;
    assert_eq!(r.json(), json!({"heights": [800.0]}));
    // Counted as an expensive request.
    let mut last = 200;
    for _ in 0..100 {
        last = c.post("/api/v1/elevation", one.clone()).await.status;
    }
    assert_eq!(last, 429);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_route_knows_its_climb() {
    // A steady 5 % with 3 m of noise at every sample of the model.
    let bumpy = |lon: f64, lat: f64| {
        let seed = [lon.to_le_bytes(), lat.to_le_bytes()].concat();
        let noise = f64::from(blake3::hash(&seed).as_bytes()[0]) / 127.5 - 1.0;
        800.0 + 0.05 * north(lat) + 3.0 * noise
    };
    let map = road();
    let s = TestServer::with(|d, _| {
        super::mapdata::publish_full(&d.join("data"), "flat", "1");
        publish_hills(&d.join("data"), "kz", &map, bumpy);
    })
    .await;
    let mut c = s.client();
    let path = "/api/v1/route?dataset=kz";
    for profile in ["car", "foot", "bicycle"] {
        let r = c.post(path, ask(&map, profile, 6000.0)).await.json();
        let route = &r["routes"][0];
        assert_eq!(route["relief"], json!(profile != "car"), "{profile}");
        // What older clients read is where it was.
        assert!((number(&route["distance"]) - 6000.0).abs() < 10.0);
        assert!(route["geometry"].is_array() && route["legs"].is_array());
        assert!(route.get("structures").is_none());
        let e = &route["elevation"];
        let (d, h) = (
            e["distance"].as_array().unwrap(),
            e["height"].as_array().unwrap(),
        );
        assert!((2..=200).contains(&d.len()) && d.len() == h.len());
        assert_eq!(d[0], json!(0.0));
        assert!((number(&d[d.len() - 1]) - 6000.0).abs() < 10.0);
        assert!((number(&e["ascent"]) - 300.0).abs() <= 8.0, "{e}");
        assert_eq!(e["descent"], 0, "{e}");
        assert!((number(&e["min"]) - 800.0).abs() <= 4.0);
        assert!((number(&e["max"]) - 1100.0).abs() <= 4.0);
    }
    let mut back = ask(&map, "foot", 6000.0);
    back["points"].as_array_mut().unwrap().reverse();
    let e = c.post(path, back).await.json()["routes"][0]["elevation"].clone();
    assert_eq!(e["ascent"], 0);
    assert!((number(&e["descent"]) - 300.0).abs() <= 8.0, "{e}");

    let full = Map::default();
    let body = json!({"profile": "foot", "points":
        [full.position(0.0, 0.0), full.position(500.0, 500.0)]});
    let r = c.post("/api/v1/route?dataset=flat", body).await.json();
    assert_eq!(r["routes"][0]["elevation"], Value::Null);
    assert_eq!(r["routes"][0]["relief"], false);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bridge_does_not_dive_into_the_gorge() {
    // A level road over a gorge 60 m deep between 2 and 3 km.
    let mut map = Map::default();
    map.node(1, 0.0, 0.0, "")
        .node(2, 0.0, 1900.0, "")
        .node(3, 0.0, 2500.0, "")
        .node(4, 0.0, 3100.0, "")
        .node(5, 0.0, 6000.0, "")
        .way(1, &[1, 2], "highway=residential")
        .way(2, &[2, 3], "highway=residential bridge=yes layer=1")
        .way(3, &[3, 4], "highway=residential bridge=yes layer=1")
        .way(4, &[4, 5], "highway=residential");
    let gorge = |_: f64, lat: f64| {
        if (2000.0..3000.0).contains(&north(lat)) {
            740.0
        } else {
            800.0
        }
    };
    let s = TestServer::with(|d, _| publish_hills(&d.join("data"), "kz", &map, gorge)).await;
    let mut c = s.client();
    let r = c
        .post("/api/v1/route", ask(&map, "foot", 6000.0))
        .await
        .json();
    let e = &r["routes"][0]["elevation"];
    let numbers = [&e["ascent"], &e["descent"], &e["min"], &e["max"]].map(number);
    assert_eq!(numbers, [0.0, 0.0, 800.0, 800.0], "{e}");
    // The heights of the ground itself are not touched.
    let points = json!({"points": [map.position(0.0, 2500.0)]});
    let r = c.post("/api/v1/elevation", points).await.json();
    assert_eq!(r, json!({"heights": [740.0]}));
}

#[tokio::test(flavor = "multi_thread")]
async fn damaged_terrain_leaves_the_map_and_routes() {
    let map = road();
    let spoil = |data: &Path| {
        publish_hills(data, "kz", &map, |_, _| 800.0);
        let p = data.join("datasets/kz/1/terrain.jgf");
        let mut b = std::fs::read(&p).unwrap();
        let whole = geoformat::Container::from_bytes(&b, FileKind::Raster).unwrap();
        let key = tile_at(76.9, 43.25).key();
        let blob = whole.blobs(BLOBS).unwrap().get(key).unwrap().unwrap();
        // Tiles of a flat land are all the same: the first one is not enough.
        let same: Vec<usize> = (0..b.len() - blob.len())
            .filter(|i| b[*i..].starts_with(blob))
            .collect();
        for at in same {
            b[at + 9] ^= 1;
        }
        std::fs::write(&p, b).unwrap();
    };
    // The sum in the manifest shows it: there is no terrain at all.
    let s = TestServer::with(|d, _| spoil(&d.join("data"))).await;
    let mut c = s.client();
    let list = c.get("/api/v1/datasets").await.json();
    assert_eq!(
        list[0]["capabilities"],
        json!(["tiles", "routing", "features"])
    );
    assert_eq!(list[0]["terrain"], Value::Null);
    let one = json!({"points": [[76.9, 43.25]]});
    let r = c.post("/api/v1/elevation", one.clone()).await;
    assert_eq!(r.code(), "no_terrain_data");
    let r = c.post("/api/v1/route", ask(&map, "car", 6000.0)).await;
    assert_eq!(r.status, 200);
    assert_eq!(r.json()["routes"][0]["elevation"], Value::Null);
    s.handle.shutdown().await;

    // Not compared with the sum: the damage shows when the tile is read.
    let s = TestServer::with(|d, c| {
        c.verify_data = false;
        spoil(&d.join("data"));
    })
    .await;
    let mut c = s.client();
    let t = tile_at(76.9, 43.25);
    let r = c
        .get(&format!("/api/v1/terrain/kz/1/{}/{}/{}", t.z, t.x, t.y))
        .await;
    assert_eq!((r.status, r.code().as_str()), (500, "data_corrupted"));
    let r = c.post("/api/v1/elevation", one).await;
    assert_eq!((r.status, r.code().as_str()), (500, "data_corrupted"));
    let r = c.post("/api/v1/route", ask(&map, "car", 6000.0)).await;
    assert_eq!(r.status, 200, "a route is worth more than its profile");
    assert_eq!(r.json()["routes"][0]["elevation"], Value::Null);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_ground_of_a_window_is_told_cell_by_cell() {
    let s = TestServer::with(|d, _| {
        publish(&d.join("data"), "flat", "1");
        publish_hills(&d.join("data"), "kz", &road(), |_, lat| {
            800.0 + north(lat) / 10.0
        });
    })
    .await;
    let mut c = s.client();
    let ask = |bbox: Value, n: usize| json!({"bbox": bbox, "columns": n, "rows": n, "cover": true});
    let small = json!([76.88, 43.24, 76.92, 43.26]);
    let r = c
        .post("/api/v1/ground?dataset=kz", ask(small.clone(), 20))
        .await;
    assert_eq!(r.status, 200, "{:?}", r.json());
    let v = r.json();
    let heights = v["heights"].as_array().unwrap();
    assert_eq!(heights.len(), 400);
    assert_eq!(v["terrain_zoom"], ZOOM);
    // From the north, in tenths of a metre.
    for row in [0usize, 9, 19] {
        let lat = 43.26 - 0.02 * (row as f64 + 0.5) / 20.0;
        let want = 8000.0 + north(lat);
        assert!((number(&heights[row * 20 + 7]) - want).abs() < 5.0, "{row}");
    }
    // These tiles are too coarse to tell what lies in a cell: nothing is made up.
    assert_eq!(
        (&v["cover"], &v["cover_zoom"]),
        (&Value::Null, &Value::Null)
    );

    // Not known is not zero.
    let r = c
        .post(
            "/api/v1/ground?dataset=kz",
            ask(json!([60.0, 50.0, 60.1, 50.1]), 4),
        )
        .await;
    assert_eq!(r.json()["heights"], Value::Null);
    let r = c
        .post("/api/v1/ground?dataset=flat", ask(small.clone(), 4))
        .await;
    assert_eq!(r.status, 404);
    for bad in [
        ask(small.clone(), 1),
        ask(small.clone(), 600),
        ask(json!([70, 40, 78, 44]), 9),
        ask(json!([77, 43, 76, 44]), 9),
    ] {
        let r = c.post("/api/v1/ground", bad).await;
        assert_eq!(r.status, 400);
    }
}
