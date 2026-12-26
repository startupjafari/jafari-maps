//! Serving, replacing and refusing datasets.

use super::osm::Map;
use super::*;
use geocore::{Class, Coord, Feature, FeatureId, Geometry, SourceKind, TileId};
use geoformat::features::{FeatureWriter, write_boxes};
use geoformat::{ContainerWriter, FileKind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub fn tile_body(version: &str, t: TileId) -> Vec<u8> {
    format!("tile {version} {}/{}/{}", t.z, t.x, t.y)
        .repeat(20)
        .into_bytes()
}

fn write_tiles(path: &Path, version: &str) {
    let mut w = ContainerWriter::create(path, FileKind::Tiles).unwrap();
    let mut b = w.blobs(geoformat::tile::BLOBS).unwrap();
    for t in [(0, 0, 0), (1, 1, 0), (5, 23, 11)] {
        let t = TileId::new(t.0, t.1, t.2).unwrap();
        b.push(t.key(), &tile_body(version, t)).unwrap();
    }
    b.finish().unwrap();
    w.finish().unwrap();
}

fn write_features(path: &Path) {
    let features = (1..=5000u64)
        .map(|i| Feature {
            id: FeatureId::new(SourceKind::Node, i * 7),
            class: Class::CAFE,
            geometry: Geometry::Points(vec![Coord::new(760_000_000 + i as i32, 430_000_000)]),
            attrs: [
                ("name", format!("Кафе {i}")),
                ("name:en", format!("Cafe {i}")),
                ("addr:street", "Абая".into()),
                ("addr:housenumber", i.to_string()),
            ]
            .into_iter()
            .collect(),
        })
        .collect();
    write_feature_file(path, features);
}

pub fn write_feature_file(path: &Path, features: Vec<Feature>) {
    let mut w = ContainerWriter::create(path, FileKind::Features).unwrap();
    let mut fw = FeatureWriter::new(&mut w).unwrap();
    for block in features.chunks(FeatureWriter::BLOCK) {
        fw.push(FeatureWriter::prepare(block).unwrap()).unwrap();
    }
    let boxes = fw.finish().unwrap();
    write_boxes(&mut w, &boxes).unwrap();
    w.finish().unwrap();
}

pub fn write_manifest(dir: &Path, id: &str, version: &str) {
    let mut files = serde_json::Map::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|e| e == "jgf")
            || p.ends_with("territory.json")
            || p.ends_with("countries.json")
        {
            let data = std::fs::read(&p).unwrap();
            files.insert(
                p.file_name().unwrap().to_str().unwrap().into(),
                json!({"bytes": data.len(), "blake3": blake3::hash(&data).to_hex().as_str()}),
            );
        }
    }
    let m = json!({
        "schema": 1, "id": id, "version": version,
        "names": {"kk": "Қазақстан", "ru": "Казахстан", "en": "Kazakhstan"},
        "bbox": [46.4, 40.5, 87.3, 55.5], "min_zoom": 0, "max_zoom": 5,
        "created": "2026-12-22T00:00:00Z",
        "sources": [{"id": "osm", "version": version, "license": "ODbL-1.0",
            "attribution": "© OpenStreetMap contributors",
            "url": "https://www.openstreetmap.org/copyright"}],
        "files": files,
    });
    std::fs::write(dir.join("manifest.json"), m.to_string()).unwrap();
}

/// Writes a small dataset version without making it current.
pub fn build(data: &Path, id: &str, version: &str) -> std::path::PathBuf {
    let dir = data.join("datasets").join(id).join(version);
    std::fs::create_dir_all(&dir).unwrap();
    write_tiles(&dir.join("tiles.jgf"), version);
    write_features(&dir.join("features.jgf"));
    write_manifest(&dir, id, version);
    dir
}

pub fn activate(data: &Path, id: &str, version: &str) {
    let dir = data.join("datasets").join(id);
    std::fs::write(dir.join("next"), format!("{version}\n")).unwrap();
    std::fs::rename(dir.join("next"), dir.join("current")).unwrap();
}

pub fn publish(data: &Path, id: &str, version: &str) {
    build(data, id, version);
    activate(data, id, version);
}

/// [`publish`] with a search index and a road graph.
pub fn publish_full(data: &Path, id: &str, version: &str) {
    let mut map = Map::default();
    map.node(1, 0.0, 0.0, "")
        .node(2, 500.0, 0.0, "")
        .node(3, 500.0, 500.0, "")
        .way(1, &[1, 2], "highway=primary name=East_street")
        .way(2, &[2, 3], "highway=primary name=North_street");
    publish_roads(data, id, version, &map);
}

/// Everything a dataset may have, with these roads; returns its directory.
pub fn publish_roads(data: &Path, id: &str, version: &str, map: &Map) -> std::path::PathBuf {
    let dir = build(data, id, version);
    geosearch::build(
        &dir.join("features.jgf"),
        &dir.join("search.jgf"),
        "{}",
        &|_, _| (),
    )
    .unwrap();
    std::fs::write(dir.join("roads.pbf"), map.pbf()).unwrap();
    routing::build(
        &dir.join("roads.pbf"),
        None,
        &dir.join("graph.jgf"),
        "{}",
        &|_, _| (),
    )
    .unwrap();
    write_manifest(&dir, id, version);
    activate(data, id, version);
    dir
}

fn url(version: &str, z: u8, x: u32, y: u32) -> String {
    format!("/api/v1/tiles/kz/{version}/{z}/{x}/{y}")
}

#[tokio::test(flavor = "multi_thread")]
async fn tiles_and_cards() {
    let s = TestServer::with(|d, _| publish(&d.join("data"), "kz", "1")).await;
    let mut c = s.client();
    let list = c.get("/api/v1/datasets").await.json();
    assert_eq!(list[0]["id"], "kz");
    assert_eq!(list[0]["capabilities"], json!(["tiles", "features"]));
    assert_eq!(
        list[0]["attribution"],
        json!([{"text": "© OpenStreetMap contributors",
                "url": "https://www.openstreetmap.org/copyright"}])
    );
    let r = c.get(&url("1", 5, 23, 11)).await;
    assert_eq!(r.status, 200);
    assert_eq!(&r.body[..], tile_body("1", TileId::new(5, 23, 11).unwrap()));
    assert_eq!(r.header("content-type"), "application/x-jafari-tile");
    assert_eq!(
        r.header("cache-control"),
        "public, max-age=31536000, immutable"
    );
    let tag = r.header("etag").to_owned();
    let r = s
        .client()
        .header("if-none-match", &tag)
        .get(&url("1", 5, 23, 11))
        .await;
    assert_eq!((r.status, r.body.len()), (304, 0));
    let r = c.get(&url("1", 5, 0, 0)).await;
    assert_eq!((r.status, r.body.len()), (204, 0));
    assert!(r.header("cache-control").contains("immutable"));
    for (path, status, code) in [
        (url("1", 6, 0, 0), 404, "not_found"),
        (url("1", 5, 32, 0), 400, "bad_request"),
        (url("2", 0, 0, 0), 404, "unknown_version"),
        ("/api/v1/tiles/xx/1/0/0/0".into(), 404, "unknown_dataset"),
        ("/api/v1/tiles/kz/1/a/0/0".into(), 400, "bad_request"),
        ("/api/v1/search?q=x".into(), 404, "no_search_data"),
        (
            "/api/v1/reverse?lat=43&lon=76".into(),
            404,
            "no_search_data",
        ),
        (
            "/api/v1/search?q=x&dataset=xx".into(),
            404,
            "unknown_dataset",
        ),
        ("/api/v1/search?q=x&lat=1".into(), 400, "bad_request"),
        ("/api/v1/search?q=x&lang=de".into(), 400, "bad_request"),
        ("/api/v1/features/kz/n1".into(), 404, "not_found"),
        ("/api/v1/features/kz/zzz".into(), 400, "bad_request"),
        ("/api/v1/features/xx/n7".into(), 404, "unknown_dataset"),
    ] {
        let r = c.get(&path).await;
        assert_eq!((r.status, r.code().as_str()), (status, code), "{path}");
        assert_eq!(r.header("cache-control"), "no-store", "{path}");
    }
    let r = c.get("/api/v1/features/kz/n34993?lang=en").await.json();
    assert_eq!(
        (r["name"].as_str(), r["class"].as_str()),
        (Some("Cafe 4999"), Some("cafe"))
    );
    assert_eq!(r["names"]["local"], "Кафе 4999");
    assert_eq!(r["address"], "Абая 4999");
    assert_eq!(r["position"], json!([76.0004999, 43.0]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_version_replaces_the_old_one_under_load() {
    let s = TestServer::with(|d, c| {
        publish(&d.join("data"), "kz", "1");
        c.limits.ip_per_min = 0;
    })
    .await;
    let data = s.config.data_dir.clone();
    let stop = Arc::new(AtomicBool::new(false));
    let mut readers = Vec::new();
    for _ in 0..4 {
        let (mut c, stop) = (s.client(), stop.clone());
        readers.push(tokio::spawn(async move {
            let mut n = 0;
            while !stop.load(Ordering::Relaxed) {
                let list = c.get("/api/v1/datasets").await.json();
                let v = list[0]["version"].as_str().unwrap().to_owned();
                assert_eq!(list[0]["capabilities"], json!(["tiles", "features"]));
                let r = c.get(&url(&v, 1, 1, 0)).await;
                assert_eq!(r.status, 200, "version {v}");
                assert_eq!(&r.body[..], tile_body(&v, TileId::new(1, 1, 0).unwrap()));
                n += 1;
            }
            n
        }));
    }
    for v in ["2", "3", "4"] {
        publish(&data, "kz", v);
        s.handle.reload().await;
        // Longer than a reader needs between the list and the tile, because
        // only one earlier version stays available.
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    stop.store(true, Ordering::Relaxed);
    for r in readers {
        assert!(r.await.unwrap() > 0);
    }
    let mut c = s.client();
    assert_eq!(c.get("/api/v1/datasets").await.json()[0]["version"], "4");
    assert_eq!(
        c.get(&url("3", 0, 0, 0)).await.status,
        200,
        "the previous one stays"
    );
    assert_eq!(c.get(&url("2", 0, 0, 0)).await.code(), "unknown_version");
    let mut owner = s.org("owner").await;
    let log = owner.get("/api/v1/audit").await.json();
    let switches: Vec<&Value> = log
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["action"] == "dataset.switch")
        .map(|e| &e["details"]["version"])
        .collect();
    assert_eq!(switches, [&json!("4"), &json!("3"), &json!("2")]);
}

#[tokio::test(flavor = "multi_thread")]
async fn damaged_versions_are_refused() {
    let s = TestServer::with(|d, _| publish(&d.join("data"), "kz", "1")).await;
    let data = s.config.data_dir.clone();
    let mut c = s.client();
    let damage = |version: &str, how: &dyn Fn(&Path)| {
        let dir = build(&data, "kz", version);
        how(&dir);
        activate(&data, "kz", version);
    };
    let flip = |p: &Path| {
        let mut b = std::fs::read(p).unwrap();
        let middle = b.len() / 2;
        b[middle] ^= 1;
        std::fs::write(p, b).unwrap();
    };
    type Damage<'a> = &'a dyn Fn(&Path);
    let cases: [(&str, Damage); 6] = [
        ("flip", &|d| flip(&d.join("tiles.jgf"))),
        ("short", &|d| {
            let f = std::fs::File::options()
                .write(true)
                .open(d.join("tiles.jgf"))
                .unwrap();
            f.set_len(100).unwrap();
        }),
        ("gone", &|d| {
            std::fs::remove_file(d.join("features.jgf")).unwrap()
        }),
        ("json", &|d| {
            std::fs::write(d.join("manifest.json"), "{").unwrap()
        }),
        ("other", &|d| write_manifest(d, "ru", "other")),
        // The sums fit but the content is not a tile file.
        ("fake", &|d| {
            std::fs::write(d.join("tiles.jgf"), b"not a map").unwrap();
            write_manifest(d, "kz", "fake");
        }),
    ];
    for (version, how) in cases {
        damage(version, how);
        s.handle.reload().await;
        let list = c.get("/api/v1/datasets").await.json();
        assert_eq!(
            list[0]["version"], "1",
            "{version} must not replace a good version"
        );
        assert_eq!(c.get(&url("1", 0, 0, 0)).await.status, 200);
    }
    for bad in ["../1", "", "nothing-here"] {
        activate(&data, "kz", bad);
        s.handle.reload().await;
        assert_eq!(c.get("/api/v1/datasets").await.json()[0]["version"], "1");
    }
    publish(&data, "kz", "5");
    s.handle.reload().await;
    assert_eq!(c.get("/api/v1/datasets").await.json()[0]["version"], "5");
    assert_eq!(c.get("/readyz").await.status, 200);

    std::fs::remove_file(data.join("datasets/kz/current")).unwrap();
    s.handle.reload().await;
    assert_eq!(c.get("/api/v1/datasets").await.json(), json!([]));
    s.handle.shutdown().await;

    // Without anything to keep, the intact files are served.
    let s = TestServer::with(|d, _| {
        let dir = build(&d.join("data"), "kz", "1");
        flip(&dir.join("tiles.jgf"));
        activate(&d.join("data"), "kz", "1");
    })
    .await;
    let mut c = s.client();
    let list = c.get("/api/v1/datasets").await.json();
    assert_eq!(list[0]["capabilities"], json!(["features"]));
    assert_eq!(c.get(&url("1", 0, 0, 0)).await.status, 404);
}

/// Without checking on open, damage shows when the blob is read.
#[tokio::test(flavor = "multi_thread")]
async fn damage_after_the_check_is_an_error_not_wrong_data() {
    let s = TestServer::with(|d, c| {
        c.verify_data = false;
        let dir = build(&d.join("data"), "kz", "1");
        let p = dir.join("tiles.jgf");
        let mut b = std::fs::read(&p).unwrap();
        b[70] ^= 1; // inside the first stored tile
        std::fs::write(&p, b).unwrap();
        activate(&d.join("data"), "kz", "1");
    })
    .await;
    let mut c = s.client();
    let r = c.get(&url("1", 0, 0, 0)).await;
    assert_eq!((r.status, r.code().as_str()), (500, "data_corrupted"));
    assert_eq!(r.header("cache-control"), "no-store");
    assert_eq!(c.get(&url("1", 5, 23, 11)).await.status, 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn search_reverse_and_routes() {
    let s = TestServer::with(|d, _| {
        let data = d.join("data");
        publish_full(&data, "kz", "1");
        // The same objects in a smaller extract, as with neighbours.
        publish_full(&data, "almaty", "7");
        let m = data.join("datasets/almaty/7/manifest.json");
        let mut v: Value = serde_json::from_slice(&std::fs::read(&m).unwrap()).unwrap();
        v["bbox"] = json!([75.9, 42.9, 77.1, 43.5]);
        std::fs::write(&m, v.to_string()).unwrap();
    })
    .await;
    let mut c = s.client();
    let list = c.get("/api/v1/datasets").await.json();
    assert_eq!(list[0]["id"], "almaty", "the most specific one first");
    assert_eq!(
        list[1]["capabilities"],
        json!(["tiles", "search", "routing", "features"])
    );
    for extra in ["", "&lat=43&lon=76", "&dataset=kz", "&lat=50&lon=60"] {
        let r = c
            .get(&format!(
                "/api/v1/search?q=Cafe%204999&lang=en&limit=5{extra}"
            ))
            .await;
        assert_eq!(r.status, 200, "{r:?}");
        assert_eq!(r.header("cache-control"), "no-store");
        let hits = r.json()["hits"].as_array().unwrap().clone();
        assert_eq!(hits[0]["id"], "n34993", "{extra}: {hits:?}");
        assert_eq!(
            (&hits[0]["class"], &hits[0]["name"]),
            (&json!("cafe"), &json!("Cafe 4999"))
        );
        let mut ids: Vec<_> = hits.iter().map(|h| h["id"].to_string()).collect();
        assert!(ids.len() <= 5);
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), hits.len(), "the same object once");
    }
    assert_eq!(
        c.get("/api/v1/search?q=%20").await.json(),
        json!({"hits": []})
    );
    let r = c.get("/api/v1/search?q=Cafe&bbox=60,50,61,51").await;
    assert_eq!(r.json(), json!({"hits": []}));
    let r = c
        .get("/api/v1/reverse?lat=43&lon=76.0002&limit=2&lang=en")
        .await
        .json();
    assert!(!r["hits"].as_array().unwrap().is_empty() && r["hits"].as_array().unwrap().len() <= 2);
    let r = c.get("/api/v1/reverse?lat=10&lon=10").await;
    assert_eq!((r.status, r.json()), (200, json!({"hits": []})));
    // Out of the dataset there is still a nearest settlement of it, if any.
    let r = c.get("/api/v1/reverse?lat=39&lon=76&kind=settlement").await;
    assert_eq!(r.status, 200, "{r:?}");
    for h in r.json()["hits"].as_array().unwrap() {
        assert!(h["distance"].as_f64().unwrap() > 100_000.0, "{h}");
    }
    let r = c.get("/api/v1/reverse?lat=43&lon=76&kind=lake").await;
    assert_eq!((r.status, r.code().as_str()), (400, "bad_request"));

    let map = Map::default();
    let (a, b) = (map.position(0.0, 0.0), map.position(500.0, 500.0));
    let body = |points: Value| json!({"profile": "car", "points": points, "lang": "en"});
    for path in ["/api/v1/route", "/api/v1/route?dataset=kz"] {
        let r = c.post(path, body(json!([a, b]))).await;
        assert_eq!(r.status, 200, "{r:?}");
        let r = r.json();
        let d = r["routes"][0]["distance"].as_f64().unwrap();
        assert!((d - 1000.0).abs() < 5.0, "{d}");
        let steps = r["routes"][0]["legs"][0]["steps"].as_array().unwrap();
        assert_eq!(steps[0]["maneuver"], "depart");
        assert_eq!(steps.last().unwrap()["maneuver"], "arrive");
        assert_eq!(r["waypoints"].as_array().unwrap().len(), 2);
    }
    for (points, status, code) in [
        (json!([a]), 400, "bad_request"),
        (json!([a, [200, 0]]), 400, "bad_request"),
        (json!([a, [10, 10]]), 404, "outside_coverage"),
        (json!([a, [60, 50]]), 404, "point_too_far"),
        (json!(vec![a; 26]), 400, "bad_request"),
    ] {
        let r = c.post("/api/v1/route", body(points.clone())).await;
        assert_eq!((r.status, r.code().as_str()), (status, code), "{points}");
    }
    let r = c
        .post(
            "/api/v1/route",
            json!({"profile": "plane", "points": [a, b]}),
        )
        .await;
    assert_eq!(r.code(), "bad_request");
    let misspelt = json!({"profile": "truck", "points": [a, b], "vehicel": {"height": 4.5}});
    assert_eq!(
        c.post("/api/v1/route", misspelt).await.code(),
        "bad_request"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn times_between_many_places() {
    let s = TestServer::with(|d, _| {
        publish_full(&d.join("data"), "kz", "1");
    })
    .await;
    let mut c = s.client();
    let map = Map::default();
    let (a, b) = (map.position(0.0, 0.0), map.position(500.0, 500.0));
    let body = |points: Value| json!({"profile": "car", "points": points, "lang": "en"});
    for path in ["/api/v1/matrix", "/api/v1/matrix?dataset=kz"] {
        let r = c.post(path, body(json!([a, b, [10, 10]]))).await;
        assert_eq!(r.status, 200, "{r:?}");
        let r = r.json();
        let d = r["distances"][0][1].as_f64().unwrap();
        assert!((d - 1000.0).abs() < 5.0, "{r}");
        assert_eq!(r["durations"][0][0], 0.0);
        assert_eq!(
            (&r["durations"][2][0], &r["waypoints"][2]),
            (&Value::Null, &Value::Null)
        );
    }
    let mut one = body(json!([a, b]));
    one["sources"] = json!([1]);
    let r = c.post("/api/v1/matrix", one).await.json();
    assert_eq!(r["durations"].as_array().unwrap().len(), 1);
    for (points, status, code) in [
        (json!([a]), 400, "bad_request"),
        (json!([a, [200, 0]]), 400, "bad_point"),
        (json!([[10, 10], [11, 11]]), 404, "outside_coverage"),
        (json!(vec![a; 31]), 400, "bad_request"),
    ] {
        let r = c.post("/api/v1/matrix", body(points.clone())).await;
        assert_eq!((r.status, r.code().as_str()), (status, code), "{points}");
    }
    let odd = json!({"profile": "car", "points": [a, b], "avoid": ["ferry"]});
    assert_eq!(c.post("/api/v1/matrix", odd).await.code(), "bad_request");
    let r = c
        .post("/api/v1/matrix?dataset=moon", body(json!([a, b])))
        .await;
    assert_eq!((r.status, r.code().as_str()), (404, "unknown_dataset"));
}

/// Sources that may not be merged stay in files of their own.
#[tokio::test(flavor = "multi_thread")]
async fn separate_sources_are_searched_and_shown_together() {
    let s = TestServer::with(|d, _| {
        let data = d.join("data");
        publish_full(&data, "kz", "1");
        let dir = data.join("datasets/kz/1");
        let extra = dir.join("extra-geonames.jgf");
        let village = Feature {
            id: FeatureId::new(SourceKind::Other, 1_518_980),
            class: Class::VILLAGE,
            geometry: Geometry::Points(vec![Coord::new(761_000_000, 431_000_000)]),
            attrs: [
                ("name", "Ушқоңыр".to_owned()),
                ("source", "geonames".into()),
            ]
            .into_iter()
            .collect(),
        };
        write_feature_file(&extra, vec![village]);
        let index = dir.join("search-geonames.jgf");
        geosearch::build(&extra, &index, "{}", &|_, _| ()).unwrap();
        write_manifest(&dir, "kz", "1");
    })
    .await;
    let mut c = s.client();
    let list = c.get("/api/v1/datasets").await.json();
    assert_eq!(
        list[0]["profiles"],
        json!(["car", "foot", "bicycle", "truck"])
    );
    let q = "%D0%A3%D1%88%D2%9B%D0%BE%D2%A3%D1%8B%D1%80";
    let r = c.get(&format!("/api/v1/search?q={q}&lang=kk")).await.json();
    assert_eq!(
        (&r["hits"][0]["id"], &r["hits"][0]["source"]),
        (&json!("o1518980"), &json!("geonames")),
        "{r}"
    );
    // The nearest settlement is given at any distance, also from another
    // index and from outside the dataset.
    let r = c
        .get("/api/v1/reverse?lat=39&lon=76&lang=kk&kind=settlement")
        .await
        .json();
    let h = &r["hits"][0];
    assert_eq!(
        (&h["name"], &h["class"]),
        (&json!("Ушқоңыр"), &json!("village"))
    );
    assert!(
        (455_000.0..460_000.0).contains(&h["distance"].as_f64().unwrap()),
        "{h}"
    );
    let r = c.get("/api/v1/search?q=Cafe%204999&lang=en").await.json();
    assert_eq!(r["hits"][0]["id"], "n34993");
    assert!(r["hits"][0].get("source").is_none(), "{r}");
    let r = c
        .get("/api/v1/reverse?lat=43.1&lon=76.1&lang=kk")
        .await
        .json();
    assert_eq!(r["hits"][0]["id"], "o1518980", "{r}");
    let r = c.get("/api/v1/features/kz/o1518980").await.json();
    assert_eq!(
        (&r["class"], &r["attrs"]["source"]),
        (&json!("village"), &json!("geonames"))
    );
    assert_eq!(c.get("/api/v1/features/kz/n34993").await.status, 200);
    assert_eq!(c.get("/api/v1/features/kz/o1").await.status, 404);

    let map = Map::default();
    let points = json!([map.position(0.0, 0.0), map.position(500.0, 500.0)]);
    let body = |profile: &str, vehicle: Value| {
        let mut b = json!({"profile": profile, "points": points, "lang": "en"});
        if !vehicle.is_null() {
            b["vehicle"] = vehicle;
        }
        b
    };
    let size = json!({"height": 4.0, "width": 2.5, "length": 16.0, "weight": 40.0});
    let r = c.post("/api/v1/route", body("truck", size.clone())).await;
    assert_eq!(r.status, 200, "{r:?}");
    let r = c.post("/api/v1/route", body("car", size)).await;
    assert_eq!((r.status, r.code().as_str()), (400, "bad_vehicle"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_route_that_takes_too_long_is_given_up() {
    let s = TestServer::with(|d, c| {
        publish_full(&d.join("data"), "kz", "1");
        c.limits.route_timeout = Duration::from_nanos(1);
    })
    .await;
    let map = Map::default();
    let points = json!([map.position(0.0, 0.0), map.position(500.0, 500.0)]);
    let body = json!({"profile": "car", "points": points, "lang": "en"});
    let r = s.client().post("/api/v1/route", body).await;
    assert_eq!((r.status, r.code().as_str()), (503, "timeout"));
    assert_eq!(r.header("retry-after"), "5");
}

/// The deadline is a quarter of what the calculation needs. The only thread of
/// the pool must be free after it: were the calculation still going, the next
/// request would spend its own, same deadline in the queue — even twice.
#[tokio::test(flavor = "multi_thread")]
async fn a_long_calculation_is_stopped_and_frees_its_thread() {
    const LANES: i64 = 1000;
    let map = ladder(LANES);
    let far = (LANES - 1) as f64 * 50.0;
    let points: Vec<_> = (0..routing::MAX_POINTS)
        .map(|i| map.position(if i % 2 == 0 { 0.0 } else { far }, 0.0))
        .collect();
    let long = json!({"profile": "car", "points": points});
    let near = [map.position(0.0, 0.0), map.position(50.0, 0.0)];
    let short = json!({"profile": "car", "points": near});

    let s = TestServer::with(|d, c| {
        let dir = publish_roads(&d.join("data"), "kz", "1", &map);
        let router = routing::Router::open(&dir.join("graph.jgf")).unwrap();
        let request = serde_json::from_value(long.clone()).unwrap();
        let needs = (0..3)
            .map(|_| {
                let t = std::time::Instant::now();
                router.route(&request).unwrap();
                t.elapsed()
            })
            .min()
            .unwrap();
        c.limits.route_threads = 1;
        c.limits.route_timeout = needs / 4;
    })
    .await;
    let mut c = s.client();
    for _ in 0..2 {
        let r = c.post("/api/v1/route", long.clone()).await;
        assert_eq!((r.status, r.code().as_str()), (503, "timeout"));
        assert_eq!(r.header("retry-after"), "5");
        let mut r = c.post("/api/v1/route", short.clone()).await;
        if r.status != 200 {
            // A busy machine may take the first one's time.
            r = c.post("/api/v1/route", short.clone()).await;
        }
        assert_eq!(r.status, 200, "the thread is still busy");
    }
}

/// Two parallel streets with `n` lanes between them: quick to prepare, long
/// to search from end to end.
fn ladder(n: i64) -> Map {
    let mut map = Map::default();
    for x in 0..n {
        map.node(2 * x + 1, x as f64 * 50.0, 0.0, "")
            .node(2 * x + 2, x as f64 * 50.0, 50.0, "")
            .way(3 * x + 1, &[2 * x + 1, 2 * x + 2], "highway=residential");
        if x > 0 {
            map.way(3 * x + 2, &[2 * x - 1, 2 * x + 1], "highway=tertiary")
                .way(3 * x + 3, &[2 * x, 2 * x + 2], "highway=tertiary");
        }
    }
    map
}

/// The card tells the address by the same rule and in the same language as
/// `/reverse`: with the town and with the names of the index.
#[tokio::test(flavor = "multi_thread")]
async fn a_card_has_the_address_of_reverse() {
    let s = TestServer::with(|d, _| {
        let data = d.join("data");
        let dir = build(&data, "kz", "1");
        let line = |id, at: [(i32, i32); 2], street: &str, translated: &str| Feature {
            id: FeatureId::new(SourceKind::Way, id),
            class: Class::RESIDENTIAL_ROAD,
            geometry: Geometry::Lines(vec![at.map(|(x, y)| Coord::new(x, y)).to_vec()]),
            attrs: [
                ("name", street.to_owned()),
                ("name:en", translated.to_owned()),
            ]
            .into_iter()
            .collect(),
        };
        let point = |id, class, x, y, attrs: &[(&str, &str)]| Feature {
            id: FeatureId::new(SourceKind::Node, id),
            class,
            geometry: Geometry::Points(vec![Coord::new(x, y)]),
            attrs: attrs.iter().map(|(k, v)| (*k, (*v).to_owned())).collect(),
        };
        let town = [
            ("name", "Алматы"),
            ("name:en", "Almaty"),
            ("population", "2000000"),
        ];
        let house = [("addr:street", "улица Абая"), ("addr:housenumber", "10")];
        let (x, y) = (769_000_000, 432_000_000);
        write_feature_file(
            &dir.join("features.jgf"),
            vec![
                point(1, Class::CITY, x, y, &town),
                point(2, Class::BUILDING, x + 1000, y + 1000, &house),
                line(
                    3,
                    [(x - 9000, y), (x + 9000, y)],
                    "улица Абая",
                    "Abay Street",
                ),
            ],
        );
        geosearch::build(
            &dir.join("features.jgf"),
            &dir.join("search.jgf"),
            "{}",
            &|_, _| (),
        )
        .unwrap();
        write_manifest(&dir, "kz", "1");
        activate(&data, "kz", "1");
    })
    .await;
    let mut c = s.client();
    for (lang, address) in [
        ("ru", "улица Абая 10, Алматы"),
        ("en", "Abay Street 10, Almaty"),
    ] {
        let card = c
            .get(&format!("/api/v1/features/kz/n2?lang={lang}"))
            .await
            .json();
        assert_eq!(card["address"], address);
        let r = c
            .get(&format!(
                "/api/v1/reverse?lat=43.2001&lon=76.9001&lang={lang}"
            ))
            .await
            .json();
        let hit = &r["hits"][0];
        let (name, town) = (
            hit["name"].as_str().unwrap(),
            hit["address"].as_str().unwrap(),
        );
        assert_eq!(format!("{name}, {town}"), address, "{r}");
    }
    let street = c.get("/api/v1/features/kz/w3?lang=en").await.json();
    assert_eq!(street["address"], "Almaty");
}
