//! Maps of other bodies. The Moon here is made up: a smooth sphere with one
//! round crater, and only the tests ever see it.

use super::mapdata::{publish, publish_full, write_feature_file};
use super::*;
use geocore::body::MOON;
use geocore::mercator::WorldPoint;
use geocore::{Class, Coord, Feature, FeatureId, Frame, Geometry, SourceKind, TileId};
use geoformat::raster::{BLOBS, CELLS, HeightTile, SAMPLES};
use geoformat::{ContainerWriter, FileKind};
use tilepack::grid::Grids;
use tilepack::pmtiles::{Options, Writer};
use tilepack::{TileType, tiles3d};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nnot really";
/// Middle, radius and depth of the crater; its rim is 800 m above the plain.
const MIDDLE: (f64, f64) = (30.0, 78.0);
const RADIUS: f64 = 40_000.0;
const DEPTH: f64 = 3000.0;
const RIM: f64 = 800.0;

fn height(lon: f64, lat: f64) -> f64 {
    let d = MOON.distance((lon, lat), MIDDLE) / RADIUS;
    match d {
        d if d < 0.5 => RIM - DEPTH,
        d if d < 1.0 => RIM - DEPTH * (1.0 - ((d - 0.5) / 0.5).powi(2)),
        d if d < 1.5 => RIM * (1.5 - d) * 2.0,
        _ => 0.0,
    }
}

/// Every tile of a frame down to `zoom`.
fn raster(path: &Path, frame: Frame, zoom: u8, step: u16, f: impl Fn(f64, f64) -> f64) {
    let mut tiles = Vec::new();
    for z in 0..=zoom {
        for (x, y) in (0..1 << z).flat_map(|x| (0..1 << z).map(move |y| (x, y))) {
            let tile = TileId::new(z, x, y).unwrap();
            let (left, top, side) = tile.origin();
            let cell = side / CELLS as u64;
            let last = u64::from(u32::MAX);
            let one = |i: usize| {
                let p = WorldPoint {
                    x: (left + (i % SAMPLES) as u64 * cell).min(last) as u32,
                    y: (top + (i / SAMPLES) as u64 * cell).min(last) as u32,
                }
                .to_coord();
                let (lon, lat) = frame.inverse(p.lon_deg(), p.lat_deg());
                f(lon, lat) as f32
            };
            let heights = HeightTile::new((0..SAMPLES * SAMPLES).map(one).collect()).unwrap();
            if heights.has_data() {
                tiles.push((tile.key(), heights.encode(step, 1).unwrap()));
            }
        }
    }
    tiles.sort();
    let mut w = ContainerWriter::create(path, FileKind::Raster).unwrap();
    let meta = json!({"max_zoom": zoom, "bbox": [-180, -85.1, 180, 85.1]});
    w.section(*b"META", meta.to_string().as_bytes()).unwrap();
    let mut b = w.blobs(BLOBS).unwrap();
    for (key, blob) in &tiles {
        b.push(*key, blob).unwrap();
    }
    b.finish().unwrap();
    w.finish().unwrap();
}

fn pictures(path: &Path, tiles: &[(u8, u32, u32)], body: &[u8]) {
    let o = Options::pictures(TileType::Png, json!({"name": "test"}));
    let mut w = Writer::create(path, o).unwrap();
    for t in tiles {
        w.add(t.0, t.1, t.2, body).unwrap();
    }
    w.finish().unwrap();
}

fn layer(id: &str, frames: Value, more: Value) -> Value {
    let mut l = json!({
        "id": id, "group": "relief", "names": {"en": id}, "frames": frames, "legend": null,
        "values": null, "source": {"id": "test", "license": "PD", "attribution": "Nobody"},
    });
    l.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    l
}

fn seal(dir: &Path, id: &str, version: &str, body: &str) {
    let mut files = serde_json::Map::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_str().unwrap().to_owned();
        if name != "manifest.json" {
            let data = std::fs::read(&p).unwrap();
            let sum = blake3::hash(&data).to_hex().to_string();
            files.insert(name, json!({"bytes": data.len(), "blake3": sum}));
        }
    }
    let m = json!({
        "schema": 1, "id": id, "version": version, "body": body,
        "names": {"kk": "Ай", "ru": "Луна", "en": "Moon"},
        "bbox": [-180, -90, 180, 90], "min_zoom": 0, "max_zoom": 5,
        "created": "2026-12-28T00:00:00Z",
        "sources": [{"id": "iau-nomenclature", "version": version, "license": "PD",
            "attribution": "IAU", "url": "https://example.org"}],
        "files": files,
    });
    std::fs::write(dir.join("manifest.json"), m.to_string()).unwrap();
}

fn features(path: &Path) {
    let attrs = [
        ("name", "Tester"),
        ("name:ru", "Тестер"),
        ("kind", "iau=AA"),
        ("diameter_m", "80000"),
        ("iau:id", "77"),
    ];
    let ring = |r: f64| -> Vec<Coord> {
        let around = (0..72).map(|i| f64::from(i) * 5f64.to_radians());
        let c = |a: f64| Coord::from_degrees(r * a.cos(), r * a.sin());
        around.map(c).collect()
    };
    let one = |n: u64, geometry| Feature {
        id: FeatureId::new(SourceKind::Other, n),
        class: Class::CRATER,
        geometry,
        attrs: attrs.map(|(k, v)| (k, v.to_owned())).into_iter().collect(),
    };
    let area = geocore::Polygon {
        outer: ring(1.0),
        holes: Vec::new(),
    };
    write_feature_file(
        path,
        vec![
            one(1, Geometry::Points(vec![Coord::from_degrees(30.0, 78.0)])),
            one(2, Geometry::Polygons(vec![area])),
        ],
    );
}

/// Without making it current.
fn build_moon(data: &Path, id: &str, version: &str) -> std::path::PathBuf {
    let dir = data.join("datasets").join(id).join(version);
    std::fs::create_dir_all(&dir).unwrap();
    raster(&dir.join("terrain.jgf"), Frame::Main, 3, 100, height);
    // The pole and round it, as sharp as five zooms make it.
    let near = |lon, lat| {
        if lat > 70.0 {
            height(lon, lat)
        } else {
            f64::NAN
        }
    };
    raster(&dir.join("terrain-north.jgf"), Frame::North, 5, 100, near);
    raster(
        &dir.join("heat-main.values.jgf"),
        Frame::Main,
        2,
        100,
        |_, lat| 2500.0 + lat * 10.0,
    );
    raster(
        &dir.join("rocks-main.values.jgf"),
        Frame::Main,
        2,
        100,
        |lon, _| if lon < 0.0 { 3.0 } else { 8.0 },
    );
    pictures(&dir.join("heat-main.pmtiles"), &[(0, 0, 0), (1, 1, 0)], PNG);
    pictures(&dir.join("heat-north.pmtiles"), &[(0, 0, 0)], PNG);
    pictures(&dir.join("rocks-main.pmtiles"), &[(0, 0, 0)], b"<script>");
    pictures(&dir.join("relief-main.pmtiles"), &[(0, 0, 0)], PNG);
    let zooms = json!({"min_zoom": 0, "max_zoom": 1});
    let layers = json!([
        layer(
            "heat",
            json!({"main": zooms, "north": zooms}),
            json!({
                "values": {"scale": 0.1, "offset": 0.5, "unit": "K", "decimals": 1},
                "legend": {"kind": "ramp", "unit": "K", "stops": [[40, "#000000"]]},
            })
        ),
        layer(
            "rocks",
            json!({"main": zooms}),
            json!({
                "values": {"scale": 1, "offset": 0, "unit": ""},
                "legend": {"kind": "classes", "items": []},
            })
        ),
        // Its numbers are the heights of the dataset, here in kilometres.
        layer(
            "relief",
            json!({"main": zooms}),
            json!({
                "values": {"from": "terrain", "scale": 0.001, "offset": 0, "unit": "km", "decimals": 2},
            })
        ),
    ]);
    std::fs::write(dir.join("layers.json"), layers.to_string()).unwrap();
    let objects = json!([{
        "id": "o1",
        "facts": {"depth_m": {"value": 3000, "unit": "m", "source": {"id": "lola"}, "confidence": "derived"}},
        "photos": [{"file": "tester.png", "credit": "Nobody"}],
    }]);
    std::fs::write(dir.join("objects.json"), objects.to_string()).unwrap();
    std::fs::write(dir.join("photo-tester.png"), PNG).unwrap();
    std::fs::write(dir.join("photo-page.png"), "<html>").unwrap();
    std::fs::write(dir.join("missions.json"), r#"{"landings":[],"tracks":[]}"#).unwrap();
    let sky = json!({"from": "2026-01-01T00:00:00Z", "to": "2027-01-01T00:00:00Z", "sun": []});
    std::fs::write(dir.join("ephemeris.json"), sky.to_string()).unwrap();
    let relief = Grids::open(
        &MOON,
        &[(Frame::Main, &dir.join("terrain.jgf"))],
        (1.0, 0.0),
    );
    let part = [20.0, 70.0, 40.0, 80.0];
    tiles3d::export(&dir.join("models-pole.zip"), &relief.unwrap(), part, 2).unwrap();
    features(&dir.join("features.jgf"));
    let search = dir.join("search.jgf");
    geosearch::build(&dir.join("features.jgf"), &search, "{}", &|_, _| ()).unwrap();
    seal(&dir, id, version, "moon");
    dir
}

/// The files of the first version once more, without a manifest.
fn another(data: &Path, version: &str) -> std::path::PathBuf {
    let dir = data.join("datasets/moon");
    let new = dir.join(version);
    std::fs::create_dir_all(&new).unwrap();
    for e in std::fs::read_dir(dir.join("1")).unwrap() {
        let e = e.unwrap();
        if e.file_name() != "manifest.json" {
            std::fs::copy(e.path(), new.join(e.file_name())).unwrap();
        }
    }
    new
}

fn publish_moon(data: &Path) {
    build_moon(data, "moon", "1");
    super::mapdata::activate(data, "moon", "1");
}

fn close(v: &Value, want: f64, by: f64) {
    let n = v.as_f64().unwrap_or_else(|| panic!("{v} is not a number"));
    assert!((n - want).abs() <= by, "{n} instead of {want}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_body_is_described_and_apart_from_the_earth() {
    let s = TestServer::with(|d, _| {
        publish_full(&d.join("data"), "kz", "1");
        publish_moon(&d.join("data"));
    })
    .await;
    let mut c = s.client();
    let list = c.get("/api/v1/datasets").await.json();
    assert_eq!(
        (&list[0]["id"], &list[1]["id"]),
        (&json!("kz"), &json!("moon"))
    );
    assert!(list[0].get("body").is_none() && list[0].get("frames").is_none());
    let moon = &list[1];
    assert_eq!(moon["body"], "moon");
    assert_eq!(moon["terrain"]["frames"], json!(["main", "north"]));
    assert_eq!(moon["terrain"]["max_zooms"], json!({"main": 3, "north": 5}));
    assert_eq!(moon["terrain"]["max_zoom"], 3);
    assert_eq!(
        moon["capabilities"],
        json!(["search", "terrain", "features"])
    );

    let p = c.get("/api/v1/planets/moon").await.json();
    assert_eq!(
        p["body"],
        json!({"id": "moon", "radius": 1_737_400.0, "crs": "IAU_2015:30100"})
    );
    assert_eq!(
        (&p["dataset"]["version"], &p["missions"]),
        (&json!("1"), &json!(true))
    );
    assert_eq!(p["layers"][0]["source"]["attribution"], "Nobody");
    assert_eq!(p["ephemeris"]["to"], "2027-01-01T00:00:00Z");
    for body in ["earth", "mars", "cheese"] {
        let r = c.get(&format!("/api/v1/planets/{body}")).await;
        assert_eq!((r.status, r.code().as_str()), (404, "unknown_dataset"));
    }

    // Whoever names no dataset means the Earth.
    let r = c.get("/api/v1/search?q=Tester").await.json();
    assert_eq!(r["hits"], json!([]));
    let r = c
        .get("/api/v1/search?q=Tester&dataset=moon&lat=79&lon=30")
        .await
        .json();
    assert_eq!(r["hits"][0]["class"], "crater", "{r}");
    close(
        &r["hits"][0]["distance"],
        MOON.radius * 1f64.to_radians(),
        2.0,
    );
    let r = c
        .post("/api/v1/elevation", json!({"points": [[30, 78]]}))
        .await;
    assert_eq!(r.code(), "no_terrain_data");
    let road = json!({"profile": "car", "points": [[30, 78], [31, 78]]});
    let r = c.post("/api/v1/route?dataset=moon", road).await;
    assert_eq!(r.code(), "no_routing_data");
    let r = c.get("/api/v1/catalog?dataset=moon").await;
    assert_eq!(r.code(), "unknown_dataset");
    let r = c
        .post(
            "/api/v1/ground?dataset=moon",
            json!({"bbox": [30, 78, 30.1, 78.1], "columns": 4, "rows": 4}),
        )
        .await;
    assert_eq!(r.code(), "no_terrain_data");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_map_of_the_moon_does_not_change_the_world() {
    let s = TestServer::with(|d, _| publish(&d.join("data"), "kz", "1")).await;
    let mut c = s.client();
    let before = c.get("/api/v1/datasets").await.body;
    publish_moon(&s.dir.path().join("data"));
    s.handle.reload().await;
    let after = c.get("/api/v1/datasets").await.json();
    let first = json!([after[0]]);
    assert_eq!(
        first.to_string(),
        serde_json::from_slice::<Value>(&before)
            .unwrap()
            .to_string()
    );

    // The name of the overview belongs to the Earth, and what nobody knows is refused.
    for (id, body) in [("world-base", "moon"), ("other", "cheese")] {
        let data = s.dir.path().join("data");
        let dir = data.join("datasets").join(id).join("1");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("missions.json"), "{}").unwrap();
        seal(&dir, id, "1", body);
        super::mapdata::activate(&data, id, "1");
    }
    s.handle.reload().await;
    let list = c.get("/api/v1/datasets").await.json();
    assert_eq!(list.as_array().unwrap().len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn frames_and_heights_up_to_the_pole() {
    let s = TestServer::with(|d, _| {
        publish(&d.join("data"), "kz", "1");
        publish_moon(&d.join("data"));
    })
    .await;
    let mut c = s.client();
    let url = "/api/v1/terrain/moon/1/3/4/4";
    let main = c.get(url).await;
    let same = c.get(&format!("{url}?frame=main")).await;
    let north = c.get(&format!("{url}?frame=north")).await;
    assert_eq!((main.status, north.status), (200, 200));
    assert_eq!(main.body, same.body);
    assert_ne!(main.header("etag"), north.header("etag"));
    assert_ne!(main.body, north.body);
    for (path, status) in [
        (format!("{url}?frame=south"), 404),
        (format!("{url}?frame=east"), 400),
        ("/api/v1/tiles/kz/1/0/0/0?frame=north".into(), 404),
        ("/api/v1/tiles/kz/1/0/0/0?frame=main".into(), 200),
    ] {
        assert_eq!(c.get(&path).await.status, status, "{path}");
    }

    // The middle of the crater, the pole itself, the plain far south of the
    // polar file, and where only a main map beyond 85 degrees could know.
    let points = json!({"points": [[30, 78], [0, 90], [-100, -20], [0, -89]]});
    let h = c
        .post("/api/v1/elevation?dataset=moon", points)
        .await
        .json();
    close(&h["heights"][0], RIM - DEPTH, 1.0);
    close(&h["heights"][1], 0.0, 1.0);
    close(&h["heights"][2], 0.0, 1.0);
    assert_eq!(h["heights"][3], Value::Null);
}

#[tokio::test(flavor = "multi_thread")]
async fn pictures_and_numbers_of_layers() {
    let s = TestServer::with(|d, _| publish_moon(&d.join("data"))).await;
    let mut c = s.client();
    let url = "/api/v1/planets/moon/layers/heat";
    let r = c.get(&format!("{url}/main/1/1/1/0")).await;
    assert_eq!((r.status, r.header("content-type")), (200, "image/png"));
    assert_eq!(&r.body[..], PNG);
    assert!(r.header("cache-control").contains("immutable"));
    let mut again = s.client().header("if-none-match", r.header("etag"));
    assert_eq!(again.get(&format!("{url}/main/1/1/1/0")).await.status, 304);
    assert_ne!(again.get(&format!("{url}/north/1/0/0/0")).await.status, 304);
    let r = c.get(&format!("{url}/main/1/1/0/0")).await;
    assert_eq!((r.status, r.body.len()), (204, 0));
    for (path, status, code) in [
        ("heat/main/1/2/0/0", 404, "not_found"),
        ("heat/south/1/0/0/0", 404, "not_found"),
        ("none/main/1/0/0/0", 404, "not_found"),
        ("heat/main/2/0/0/0", 404, "unknown_version"),
        ("heat/up/1/0/0/0", 400, "bad_request"),
        ("heat/main/1/1/2/0", 400, "bad_request"),
        // A page in the place of a picture.
        ("rocks/main/1/0/0/0", 500, "data_corrupted"),
    ] {
        let r = c.get(&format!("/api/v1/planets/moon/layers/{path}")).await;
        assert_eq!((r.status, r.code().as_str()), (status, code), "{path}");
    }

    let url = "/api/v1/planets/moon/values";
    let ask = |points: Value, layers: Value| json!({"points": points, "layers": layers});
    let two = json!([[10, 40], [-10, -40], [0, 89]]);
    let v = c
        .post(url, ask(two.clone(), json!(["heat", "rocks"])))
        .await
        .json();
    close(&v["values"]["heat"][0], 290.5, 0.2);
    close(&v["values"]["heat"][1], 210.5, 0.2);
    assert_eq!(v["values"]["heat"][2], Value::Null);
    // The nearest class, not a number between 3 and 8.
    assert_eq!(v["values"]["rocks"], json!([8.0, 3.0, null]));
    let near = c
        .post(url, ask(json!([[-0.2, 1], [0.2, 1]]), json!(["rocks"])))
        .await
        .json();
    let near = near["values"]["rocks"].as_array().unwrap().clone();
    assert!(near.iter().all(|v| *v == 3.0 || *v == 8.0), "{near:?}");
    // The pole is only in the terrain of the polar frame.
    let places = json!([[30, 78], [0, 90], [0, -89]]);
    let relief = c
        .post(url, ask(places, json!(["relief", "heat"])))
        .await
        .json();
    close(&relief["values"]["relief"][0], (RIM - DEPTH) / 1000.0, 0.01);
    close(&relief["values"]["relief"][1], 0.0, 0.01);
    assert_eq!(relief["values"]["relief"][2], Value::Null);
    let many: Vec<_> = (0..513).map(|_| [0, 0]).collect();
    for bad in [
        ask(json!([]), json!(["heat"])),
        ask(json!(many), json!(["heat"])),
        ask(two.clone(), json!([])),
        ask(two.clone(), json!(vec!["heat"; 17])),
        ask(two, json!(["none"])),
        ask(json!([[0, 91]]), json!(["heat"])),
        json!({"points": [[0, 0]]}),
    ] {
        let r = c.post(url, bad).await;
        assert_eq!((r.status, r.code().as_str()), (400, "bad_request"));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn measures() {
    let s = TestServer::with(|d, _| publish_moon(&d.join("data"))).await;
    let mut c = s.client();
    let mut ask = async |kind: &str, points: Value| {
        let body = json!({"kind": kind, "points": points});
        c.post("/api/v1/planets/moon/measure", body).await
    };
    let quarter = MOON.radius * std::f64::consts::FRAC_PI_2;
    let r = ask("line", json!([[0, 45], [180, 45]])).await.json();
    close(&r["length_m"], quarter, 0.01);
    let r = ask("area", json!([[0, 0], [90, 0], [0, 90]])).await.json();
    let eighth = MOON.radius.powi(2) * std::f64::consts::FRAC_PI_2;
    close(&r["area_m2"], eighth, eighth * 1e-9);
    close(&r["perimeter_m"], 3.0 * quarter, 0.01);

    // Along the meridian over the crater and the pole.
    let r = ask("profile", json!([[30, 74], [30, 90], [-150, 88]]))
        .await
        .json();
    close(&r["length_m"], MOON.radius * 18f64.to_radians(), 0.01);
    let p = &r["profile"];
    close(&p["min"], RIM - DEPTH, 5.0);
    close(&p["max"], RIM, 40.0);
    assert!(p["height"].as_array().unwrap().iter().all(Value::is_number));
    let r = ask("profile", json!([[0, -89], [90, -89]])).await.json();
    assert_eq!(
        (&r["profile"]["height"][0], &r["profile"]["min"]),
        (&Value::Null, &Value::Null)
    );

    // The point on the rim is 5 km off it.
    let rim = MIDDLE.1 - (RADIUS - 5000.0) / MOON.radius.to_radians();
    let r = ask("crater", json!([[MIDDLE.0, MIDDLE.1], [MIDDLE.0, rim]]))
        .await
        .json();
    close(&r["diameter_m"], 2.0 * (RADIUS - 5000.0), 2.0);
    close(&r["rim_m"], RIM, 60.0);
    close(&r["floor_m"], RIM - DEPTH, 5.0);
    close(&r["depth_m"], DEPTH, 60.0);
    let off = r["uncertainty_m"].as_f64().unwrap();
    assert!((1.0..200.0).contains(&off), "{off}");
    assert!(r["method"]["ru"].as_str().unwrap().contains("медиана"));
    // Smaller than the grid can show, and where nothing is known.
    let r = ask("crater", json!([[30, 78], [30, 78.01]])).await.json();
    assert_eq!(
        (&r["depth_m"], r["resolution_m"].is_null()),
        (&Value::Null, false)
    );
    let r = ask("crater", json!([[0, -89], [0, -88]])).await.json();
    assert_eq!(
        (&r["depth_m"], &r["resolution_m"]),
        (&Value::Null, &Value::Null)
    );

    for (kind, points) in [
        ("line", json!([[0, 0]])),
        ("area", json!([[0, 0], [1, 1]])),
        ("crater", json!([[0, 0], [1, 1], [2, 2]])),
        ("crater", json!([[0, 0], [0, 0]])),
        ("crater", json!([[0, 0], [170, 0]])),
        ("volume", json!([[0, 0], [1, 1]])),
        ("line", json!([[0, 0], [0, 100]])),
        ("line", json!(vec![[0, 0]; 1001])),
    ] {
        assert_eq!(ask(kind, points).await.status, 400, "{kind}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn cards_photographs_and_files() {
    let s = TestServer::with(|d, _| publish_moon(&d.join("data"))).await;
    let mut c = s.client();
    let r = c.get("/api/v1/planets/moon/objects/o1").await.json();
    assert_eq!(
        (&r["class"], &r["names"]["ru"]),
        (&json!("crater"), &json!("Тестер"))
    );
    let f = &r["facts"];
    assert_eq!(
        (&f["diameter_m"]["value"], &f["diameter_m"]["unit"]),
        (&json!(80_000.0), &json!("m"))
    );
    assert_eq!(f["diameter_m"]["source"]["id"], "iau-nomenclature");
    assert_eq!(
        (&f["iau_type"]["value"], &f["iau_id"]["value"]),
        (&json!("AA"), &json!("77"))
    );
    assert_eq!(
        (&f["depth_m"]["value"], &f["depth_m"]["confidence"]),
        (&json!(3000), &json!("derived"))
    );
    // What is not known is not there.
    assert!(f.get("origin").is_none());
    let r = c.get("/api/v1/planets/moon/objects/o2").await.json();
    assert_eq!(
        (&r["photos"], r["facts"].get("depth_m")),
        (&json!([]), None)
    );
    for id in ["o3", "nothing", "n1"] {
        let r = c.get(&format!("/api/v1/planets/moon/objects/{id}")).await;
        assert_eq!((r.status, r.code().as_str()), (404, "not_found"), "{id}");
    }
    let top = "/api/v1/planets/moon/top";
    let r = c
        .get(&format!("{top}?by=depth_m&class=crater"))
        .await
        .json();
    assert_eq!((&r["count"], &r["all"]), (&json!(1), &json!(1)));
    assert_eq!(
        (&r["items"][0]["id"], &r["items"][0]["value"]),
        (&json!("o1"), &json!(3000.0))
    );
    for q in ["", "?by=age", "?by=depth_m&limit=0"] {
        assert_eq!(c.get(&format!("{top}{q}")).await.status, 400, "{q}");
    }
    // The common card measures on this sphere: a circle of one degree.
    let r = c.get("/api/v1/features/moon/o2").await.json();
    let cap = std::f64::consts::PI * (MOON.radius * 1f64.to_radians()).powi(2);
    close(&r["area"], cap, cap * 0.01);

    let r = c.get("/api/v1/planets/moon/photos/tester.png").await;
    assert_eq!((r.status, r.header("content-type")), (200, "image/png"));
    let mut again = s.client().header("if-none-match", r.header("etag"));
    assert_eq!(
        again
            .get("/api/v1/planets/moon/photos/tester.png")
            .await
            .status,
        304
    );
    for name in [
        "none.png",
        "..%2Fmanifest.json",
        "manifest.json",
        "layers.json",
        ".x",
    ] {
        let r = c.get(&format!("/api/v1/planets/moon/photos/{name}")).await;
        assert_eq!(r.status, 404, "{name}");
    }
    let r = c.get("/api/v1/planets/moon/photos/page.png").await;
    assert_eq!(r.code(), "data_corrupted");

    let url = "/api/v1/planets/moon/models/pole/1";
    let set = c.get(&format!("{url}/tileset.json")).await;
    assert_eq!(set.json()["root"]["content"]["uri"], "0.glb");
    let glb = c.get(&format!("{url}/0.glb")).await;
    assert_eq!(
        (glb.status, glb.header("content-type")),
        (200, "model/gltf-binary")
    );
    tilepack::tiles3d::check_glb(&glb.body).unwrap();
    for path in [
        "pole/1/a/b.glb",
        "pole/1/..%2F..%2Fmanifest.json",
        "pole/2/0.glb",
        "none/1/0.glb",
    ] {
        let r = c.get(&format!("/api/v1/planets/moon/models/{path}")).await;
        assert_eq!(r.status, 404, "{path}");
    }

    let r = c.get("/api/v1/planets/moon/missions").await;
    assert_eq!(r.json(), json!({"landings": [], "tracks": []}));
    let mut packed = s.client().header("accept-encoding", "gzip");
    let r = packed.get("/api/v1/planets/moon/ephemeris").await;
    assert_eq!((r.status, r.header("content-encoding")), (200, "gzip"));
    let mut again = s.client().header("if-none-match", r.header("etag"));
    assert_eq!(
        again.get("/api/v1/planets/moon/ephemeris").await.status,
        304
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_closed_server_shows_the_moon_only_to_its_own() {
    let s = TestServer::with(|d, c| {
        c.public_access = false;
        publish_moon(&d.join("data"));
    })
    .await;
    let mut owner = s.org("owner").await;
    let mut tiles = s.key(&mut owner, json!({"scopes": ["tiles"]})).await;
    let mut other = s.key(&mut owner, json!({"scopes": ["routing"]})).await;
    let all = [
        "/api/v1/planets/moon/layers/heat/main/1/0/0/0",
        "/api/v1/planets/moon/missions",
        "/api/v1/planets/moon/photos/tester.png",
    ];
    let line = json!({"kind": "line", "points": [[0, 0], [1, 1]]});
    for (c, status) in [
        (&mut s.client(), 401),
        (&mut other, 403),
        (&mut tiles, 200),
        (&mut owner, 200),
    ] {
        for path in all {
            let r = c.get(path).await;
            assert_eq!(r.status, status, "{path}");
            assert!(status != 200 || r.header("cache-control").starts_with("private"));
        }
        let r = c.post("/api/v1/planets/moon/measure", line.clone()).await;
        assert_eq!(r.status, status);
    }
    assert_eq!(s.client().get("/api/v1/planets/moon").await.status, 401);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_damaged_version_never_replaces_a_sound_one() {
    let s = TestServer::with(|d, _| publish_moon(&d.join("data"))).await;
    let data = s.dir.path().join("data");
    let mut c = s.client();
    let version = async |c: &mut Client| {
        let p = c.get("/api/v1/planets/moon").await.json();
        p["dataset"]["version"].as_str().unwrap().to_owned()
    };
    type Harm = fn(&Path);
    let harms: [Harm; 9] = [
        |d| {
            for name in ["terrain.jgf", "terrain-north.jgf"] {
                std::fs::remove_file(d.join(name)).unwrap();
            }
        },
        |d| {
            let text = std::fs::read_to_string(d.join("layers.json")).unwrap();
            let other = text.replace("\"from\":\"terrain\"", "\"from\":\"elsewhere\"");
            assert_ne!(text, other);
            std::fs::write(d.join("layers.json"), other).unwrap();
        },
        |d| std::fs::write(d.join("models-pole.zip"), "PK").unwrap(),
        |d| std::fs::write(d.join("heat-main.pmtiles"), b"PMTiles\x03 and no more").unwrap(),
        |d| std::fs::remove_file(d.join("heat-north.pmtiles")).unwrap(),
        |d| std::fs::remove_file(d.join("heat-main.values.jgf")).unwrap(),
        |d| std::fs::write(d.join("objects.json"), "[{}]").unwrap(),
        |d| std::fs::write(d.join("ephemeris.json"), "{\"from\": 1}").unwrap(),
        |d| {
            let text = std::fs::read_to_string(d.join("layers.json")).unwrap();
            std::fs::write(d.join("layers.json"), text.replace("Nobody", " ")).unwrap();
        },
    ];
    for (n, harm) in harms.into_iter().enumerate() {
        let v = format!("bad{n}");
        let dir = another(&data, &v);
        harm(&dir);
        seal(&dir, "moon", &v, "moon");
        super::mapdata::activate(&data, "moon", &v);
        s.handle.reload().await;
        assert_eq!(version(&mut c).await, "1", "{v}");
    }
    seal(&another(&data, "2"), "moon", "2", "moon");
    super::mapdata::activate(&data, "moon", "2");
    s.handle.reload().await;
    assert_eq!(version(&mut c).await, "2");
    // Pages opened before go on with the tiles of their version.
    for v in ["1", "2"] {
        let url = format!("/api/v1/planets/moon/layers/heat/main/{v}/0/0/0");
        assert_eq!(c.get(&url).await.status, 200, "{v}");
    }
}
