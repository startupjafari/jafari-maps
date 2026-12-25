//! The catalogue of layers and the marks in a window.

use super::mapdata::{activate, write_feature_file, write_manifest};
use super::*;
use crate::store::{AuditEvent, LayerAccess, Role, Theme, ThemeFilter};
use dataengine::definition::{Definition, Format};
use geocore::{Class, Coord, Feature, FeatureId, Geometry, Polygon, SourceKind};

fn at(lon: f64, lat: f64) -> Coord {
    Coord::from_degrees(lon, lat)
}

fn feature(
    (kind, id): (SourceKind, u64),
    class: Class,
    tag: &str,
    geometry: Geometry,
    names: &[(&str, &str)],
) -> Feature {
    let mut f = Feature {
        id: FeatureId::new(kind, id),
        class,
        geometry,
        attrs: names.iter().copied().collect(),
    };
    f.attrs.set("kind", tag);
    f
}

fn square(lon: f64, lat: f64, side: f64) -> Geometry {
    let (e, n) = (lon + side, lat + side);
    Geometry::Polygons(vec![Polygon {
        outer: vec![at(lon, lat), at(e, lat), at(e, n), at(lon, n)],
        holes: vec![],
    }])
}

fn objects() -> Vec<Feature> {
    use SourceKind::{Node, Other, Way};
    let point = |lon, lat| Geometry::Points(vec![at(lon, lat)]);
    let mut all: Vec<Feature> = (0..400u32)
        .map(|i| {
            let (x, y) = (f64::from(i % 20), f64::from(i / 20));
            feature(
                (Node, 1000 + u64::from(i)),
                Class::SCHOOL,
                "amenity=school",
                point(76.8 + x * 0.013, 43.1 + y * 0.011),
                &[
                    ("name", &format!("Мектеп {i}")),
                    ("name:en", &format!("School {i}")),
                ],
            )
        })
        .collect();
    all.extend([
        feature(
            (Node, 1),
            Class::UNIVERSITY,
            "amenity=college",
            point(71.4, 51.1),
            &[
                ("name", "Құрылыс колледжі"),
                ("name:ru", "Строительный колледж"),
            ],
        ),
        feature(
            (Node, 2),
            Class::UNIVERSITY,
            "amenity=university",
            point(71.5, 51.2),
            &[],
        ),
        // The same clinic as an area with a point, and once more as a node.
        feature(
            (Way, 3),
            Class::CLINIC,
            "amenity=clinic",
            point(71.4, 51.1),
            &[("name", "Емхана 5")],
        ),
        feature(
            (Way, 3),
            Class::HOSPITAL_AREA,
            "amenity=clinic",
            square(71.3999, 51.0999, 0.0002),
            &[],
        ),
        feature(
            (Node, 4),
            Class::CLINIC,
            "amenity=clinic",
            point(71.4003, 51.1002),
            &[("name", "Емхана 5")],
        ),
        feature(
            (Node, 5),
            Class::CLINIC,
            "amenity=dentist",
            point(71.41, 51.1),
            &[("name", "Емхана 5")],
        ),
        // A park with a name is an area and a point, one without is an area.
        feature(
            (Way, 6),
            Class::PARK,
            "leisure=park",
            square(71.40, 51.10, 0.02),
            &[],
        ),
        feature(
            (Way, 6),
            Class::PARK_POI,
            "leisure=park",
            point(71.41, 51.11),
            &[("name", "Парк")],
        ),
        feature(
            (Way, 7),
            Class::PARK,
            "leisure=park",
            square(71.45, 51.10, 0.0005),
            &[],
        ),
        feature(
            (Way, 8),
            Class::ROAD_CONSTRUCTION,
            "highway=construction",
            Geometry::Lines(vec![vec![at(71.0, 51.0), at(71.5, 51.0), at(72.0, 51.0)]]),
            &[],
        ),
        feature(
            (Node, 9),
            Class::MOSQUE,
            "amenity=place_of_worship",
            point(71.3, 51.0),
            &[],
        ),
        feature(
            (Node, 10),
            Class::VILLAGE,
            "place=village",
            point(71.2, 51.0),
            &[("name", "Ауыл")],
        ),
        feature(
            (Other, 11),
            Class::SHOP,
            "shop=clothes",
            point(71.2, 51.1),
            &[("name", "Kiim"), ("source", "overture")],
        ),
        feature(
            (Way, 12),
            Class::BUILDING,
            "building=yes",
            square(71.2, 51.1, 0.001),
            &[],
        ),
    ]);
    all
}

fn publish(data: &Path) {
    let dir = data.join("datasets/kz/1");
    std::fs::create_dir_all(&dir).unwrap();
    write_feature_file(&dir.join("features.jgf"), objects());
    write_manifest(&dir, "kz", "1");
    let m = dir.join("manifest.json");
    let mut v: Value = serde_json::from_slice(&std::fs::read(&m).unwrap()).unwrap();
    v["sources"][0]["timestamp"] = json!(1_797_888_171);
    v["sources"].as_array_mut().unwrap().push(json!({
        "id": "overture", "license": "CC0-1.0", "attribution": "Overture Maps Foundation", "url": "https://overturemaps.org"
    }));
    std::fs::write(&m, v.to_string()).unwrap();
    activate(data, "kz", "1");
}

/// Built-in sources would add layers of their own.
pub async fn server(sources: bool) -> TestServer {
    TestServer::with(|d, c| {
        publish(&d.join("data"));
        c.limits.ip_per_min = 0;
        c.sources = sources;
        // The tests must not ask anybody outside.
        c.mode = crate::Mode::AirGapped;
    })
    .await
}

pub const KZ: &str = "46,40,88,56";

pub fn url(layers: &str, bbox: &str, zoom: f64, more: &str) -> String {
    format!("/api/v1/catalog/objects?layers={layers}&bbox={bbox}&zoom={zoom}{more}")
}

fn layer<'a>(catalog: &'a Value, id: &str) -> &'a Value {
    let mut all = catalog["layers"].as_array().unwrap().iter();
    all.find(|l| l["id"] == id).unwrap_or(&Value::Null)
}

fn category(l: &Value, id: &str) -> Value {
    let mut all = l["categories"].as_array().unwrap().iter();
    all.find(|c| c["id"] == id)
        .map_or(Value::Null, |c| c["count"].clone())
}

#[tokio::test(flavor = "multi_thread")]
async fn layers_of_the_map() {
    let s = server(false).await;
    let r = s.client().get("/api/v1/catalog?dataset=kz").await;
    assert_eq!((r.status, r.header("cache-control")), (200, "no-store"));
    let c = r.json();
    assert_eq!(c["preparing"], false);
    let e = layer(&c, "education");
    assert_eq!(
        (&e["count"], &e["origin"], &e["geometry"]),
        (&json!(402), &json!("map"), &json!("point"))
    );
    assert_eq!(category(e, "school"), 400);
    assert_eq!(
        (category(e, "college"), category(e, "university")),
        (json!(1), json!(1))
    );
    assert_eq!(
        category(e, "kindergarten"),
        Value::Null,
        "nothing of it here"
    );
    assert_eq!(e["time"]["observed"], "2026-12-21T21:22:51Z");
    assert_eq!(e["time"]["kind"], "reference");
    assert_eq!(e["source"]["attribution"], "© OpenStreetMap contributors");
    assert_eq!(
        layer(&c, "shops")["source"]["attribution"],
        "© OpenStreetMap contributors, Overture Maps Foundation"
    );
    // One clinic, and a dentist of the same name.
    let h = layer(&c, "health");
    assert_eq!((&h["count"], category(h, "clinic")), (&json!(2), json!(1)));
    assert_eq!(layer(&c, "parks")["count"], 2);
    assert_eq!(layer(&c, "roadworks")["geometry"], "line");
    assert_eq!(
        *layer(&c, "forest"),
        Value::Null,
        "an empty layer is not there"
    );
    let groups: Vec<&Value> = c["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| &g["id"])
        .collect();
    assert_eq!(groups, ["services", "transport", "leisure"]);
    for l in c["layers"].as_array().unwrap() {
        assert_eq!(l["names"].as_object().unwrap().len(), 3);
    }
    assert_eq!(
        s.client().get("/api/v1/catalog?dataset=xx").await.code(),
        "unknown_dataset"
    );

    // The second start finds the index.
    let dir = s.config.state_dir.join("index");
    let files = || {
        let mut v: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap())
            .map(|e| (e.file_name(), e.metadata().unwrap().modified().unwrap()))
            .collect();
        v.sort();
        v
    };
    let before = files();
    assert_eq!(before.len(), 2);
    let config = s.config.clone();
    s.handle.shutdown().await;
    let again = start(config).await.unwrap();
    again.reload().await;
    assert_eq!(files(), before);
    assert_eq!(
        Client::new(again.addr())
            .get("/api/v1/catalog")
            .await
            .json(),
        c
    );
    again.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn marks_search_and_shapes() {
    let s = server(false).await;
    let mut c = s.client();
    let get = |v: &Value, l: &str| v["layers"][l].clone();
    let r = c
        .get(&url("education,health", KZ, 4.0, "&lang=en"))
        .await
        .json();
    let e = get(&r, "education");
    assert_eq!((&e["total"], &e["truncated"]), (&json!(402), &json!(false)));
    let n: u64 = e["marks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["n"].as_u64().unwrap())
        .sum();
    assert_eq!(n, 402);
    // The categories of the groups and of the lone objects are all of them.
    let mut by = std::collections::BTreeMap::<String, u64>::new();
    for m in e["marks"].as_array().unwrap() {
        assert_eq!(m.get("by").is_some(), m["n"] != 1, "{m}");
        for (c, n) in m["by"].as_object().into_iter().flatten() {
            *by.entry(c.clone()).or_default() += n.as_u64().unwrap();
        }
        if let Some(c) = m["category"].as_str() {
            *by.entry(c.to_owned()).or_default() += 1;
        }
    }
    assert_eq!(
        json!(by),
        json!({"school": 400, "college": 1, "university": 1})
    );
    // Only what was asked for.
    let few = c
        .get(&url("education:college+university", KZ, 0.0, ""))
        .await
        .json();
    for m in get(&few, "education")["marks"].as_array().unwrap() {
        assert_eq!(m["by"].get("school"), None, "{m}");
    }
    assert_eq!(get(&r, "health")["total"], 2);

    // One school, close.
    let one = "76.7999,43.0999,76.8001,43.1001";
    let r = c.get(&url("education", one, 18.0, "&lang=en")).await.json();
    assert_eq!(
        get(&r, "education")["marks"],
        json!([{"at": [76.8, 43.1], "n": 1, "id": "n1000", "name": "School 0", "category": "school"}])
    );
    let r = c.get(&url("education", one, 18.0, "&lang=kk")).await.json();
    assert_eq!(get(&r, "education")["marks"][0]["name"], "Мектеп 0");

    for (layers, more, total) in [
        ("education:college", "", 1),
        ("education:college+university", "", 2),
        ("education:college%2Buniversity", "", 2),
        ("education:nothing", "", 0),
        // КОЛЛЕДЖІ ҚҰРЫЛЫС: other case, other order.
        (
            "education",
            "&q=%D0%9A%D0%9E%D0%9B%D0%9B%D0%95%D0%94%D0%96%D0%86%20%D2%9A%D2%B0%D0%A0%D0%AB%D0%9B%D0%AB%D0%A1",
            1,
        ),
        // By the Russian name, whatever the language of the answer.
        (
            "education",
            "&lang=en&q=%D1%81%D1%82%D1%80%D0%BE%D0%B8%D1%82%D0%B5%D0%BB%D1%8C%D0%BD%D1%8B%D0%B9",
            1,
        ),
        // Words of two different names are not a name.
        (
            "education",
            "&q=%D2%9B%D2%B1%D1%80%D1%8B%D0%BB%D1%8B%D1%81%20%D0%BA%D0%BE%D0%BB%D0%BB%D0%B5%D0%B4%D0%B6%20%D1%81%D1%82%D1%80",
            0,
        ),
        ("education", "&q=School%20399", 1),
    ] {
        let r = c.get(&url(layers, KZ, 5.0, more)).await;
        assert_eq!(r.status, 200, "{r:?}");
        assert_eq!(
            get(&r.json(), "education")["total"],
            total,
            "{layers} {more}"
        );
    }

    let near = "71.38,51.09,71.46,51.13";
    let r = c.get(&url("parks,roadworks", near, 13.0, "")).await.json();
    let p = get(&r, "parks");
    assert_eq!(p["total"], 2);
    let shapes = p["shapes"].as_array().unwrap();
    assert_eq!(shapes.len(), 1, "{p}");
    assert_eq!(
        (
            &shapes[0]["id"],
            &shapes[0]["type"],
            &shapes[0]["name"],
            &shapes[0]["category"]
        ),
        (&json!("w6"), &json!("area"), &json!("Парк"), &json!("park"))
    );
    assert_eq!(
        shapes[0]["coordinates"][0][0].as_array().unwrap().len(),
        5,
        "closed"
    );
    assert_eq!(
        p["marks"].as_array().unwrap().len(),
        1,
        "too small for a shape"
    );
    assert_eq!(p["marks"][0]["id"], "w7");
    let road = "71.1,50.9,71.3,51.1";
    let r = c.get(&url("roadworks", road, 11.0, "")).await.json();
    let l = get(&r, "roadworks");
    assert_eq!(
        (&l["total"], l["shapes"][0]["type"].as_str()),
        (&json!(1), Some("line"))
    );
    // A straight line needs two points, and exact data gives the same.
    assert_eq!(
        l["shapes"][0]["coordinates"],
        json!([[[71.0, 51.0], [72.0, 51.0]]])
    );
    let r = c.get(&url("roadworks", road, 13.0, "")).await.json();
    assert_eq!(
        get(&r, "roadworks")["shapes"][0]["coordinates"][0][0],
        json!([71.0, 51.0])
    );
    // Small zooms have only marks.
    let r = c.get(&url("parks", KZ, 6.0, "")).await.json();
    assert_eq!(get(&r, "parks")["shapes"], json!([]));
}

/// Blocks of the feature file hold thousands of objects: reading them for the
/// shapes of a window took a quarter of a second when it was seen first.
#[tokio::test(flavor = "multi_thread")]
async fn shapes_do_not_need_the_feature_file() {
    use std::os::unix::fs::FileExt;
    let s = server(false).await;
    let mut c = s.client();
    let near = "71.38,51.09,71.46,51.13";
    // Waits for the index; there are no shapes at this zoom.
    c.get(&url("parks", KZ, 6.0, "")).await.json();
    let path = s.config.data_dir.join("datasets/kz/1/features.jgf");
    let sections = {
        let f = geoformat::Container::open(&path, geoformat::FileKind::Features).unwrap();
        f.raw(*b"FTRD").unwrap().len()
    };
    // The blocks come first. The server has the same file mapped.
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.write_all_at(&vec![0; sections], 64).unwrap();
    let blocks = geoformat::features::FeatureFile::open(&path).unwrap();
    assert!(blocks.block(0).is_err(), "the blocks are gone");
    for zoom in [11.0, 13.0, 18.0] {
        let r = c.get(&url("parks", near, zoom, "")).await;
        assert_eq!(r.status, 200, "{zoom}: {r:?}");
        let shapes = &r.json()["layers"]["parks"]["shapes"];
        assert_eq!(shapes[0]["id"], "w6", "{zoom}");
        assert_eq!(
            shapes[0]["coordinates"][0][0].as_array().unwrap().len(),
            5,
            "{zoom}"
        );
    }
}

/// Moving the map does not regroup what stays in sight.
#[tokio::test(flavor = "multi_thread")]
async fn groups_do_not_depend_on_the_window() {
    let s = server(false).await;
    let mut c = s.client();
    for (zoom, more) in [
        (5.0, ""),
        (9.0, "&among=5"),
        (10.7, ""),
        (12.0, "&among=3"),
        (14.0, "&among=12"),
    ] {
        let whole = c.get(&url("education", KZ, zoom, more)).await.json();
        let whole = whole["layers"]["education"]["marks"]
            .as_array()
            .unwrap()
            .clone();
        assert!(whole.len() < 402 || zoom >= 12.0, "{zoom}: {}", whole.len());
        for step in 0..12 {
            let w = 76.77 + f64::from(step) * 0.0173;
            let bbox = [w, 43.12, w + 0.07, 43.21];
            let text = bbox.map(|v| v.to_string()).join(",");
            let r = c.get(&url("education", &text, zoom, more)).await.json();
            let part = r["layers"]["education"]["marks"]
                .as_array()
                .unwrap()
                .clone();
            for m in &part {
                assert!(whole.contains(m), "{zoom} {text}: {m}");
            }
            for m in &whole {
                let p = [0, 1].map(|i| m["at"][i].as_f64().unwrap());
                let inside =
                    (bbox[0]..=bbox[2]).contains(&p[0]) && (bbox[1]..=bbox[3]).contains(&p[1]);
                assert!(!inside || part.contains(m), "{zoom} {text}: {m} is gone");
            }
            let total = r["layers"]["education"]["total"].as_u64().unwrap();
            let all = objects();
            let exact = all.iter().filter(|f| {
                let p = f.geometry.bbox().min;
                f.class == Class::SCHOOL
                    && (bbox[0]..=bbox[2]).contains(&p.lon_deg())
                    && (bbox[1]..=bbox[3]).contains(&p.lat_deg())
            });
            assert_eq!(total, exact.count() as u64, "{zoom} {text}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn hostile_requests() {
    let s = server(false).await;
    let mut c = s.client();
    let thirteen = (0..13)
        .map(|i| format!("l{i}"))
        .collect::<Vec<_>>()
        .join(",");
    for path in [
        url("", KZ, 5.0, ""),
        url(&thirteen, KZ, 5.0, ""),
        url("education,education", KZ, 5.0, ""),
        url("../education", KZ, 5.0, ""),
        url("education", "1,2,3", 5.0, ""),
        url("education", "NaN,40,80,50", 5.0, ""),
        url("education", "80,40,70,50", 5.0, ""),
        url("education", "-181,40,70,50", 5.0, ""),
        url("education", KZ, -1.0, ""),
        url("education", KZ, 25.0, ""),
        url("education", KZ, f64::NAN, ""),
        url("education", KZ, f64::INFINITY, ""),
        url("education", KZ, 5.0, "&among=0"),
        url("education", KZ, 5.0, "&among=13"),
        url("education", KZ, 5.0, "&among=-1"),
        url("education", KZ, 5.0, "&lang=de"),
        url("education", KZ, 5.0, &format!("&q={}", "a".repeat(201))),
        "/api/v1/catalog/objects?layers=education&zoom=5".into(),
    ] {
        let r = c.get(&path).await;
        assert_eq!(
            (r.status, r.code().as_str()),
            (400, "bad_request"),
            "{path}"
        );
        assert_eq!(r.header("cache-control"), "no-store");
    }
    let r = c
        .get(&url("nothing,theme-0123,education", KZ, 5.0, ""))
        .await;
    assert_eq!(r.status, 200);
    let keys: Vec<String> = r.json()["layers"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    assert_eq!(keys, ["education"]);
    for bbox in ["-180,-90,180,90", "76.8,43.1,76.8,43.1"] {
        for zoom in [0.0, 17.0, 24.0] {
            let r = c
                .get(&url("education,parks,roadworks", bbox, zoom, ""))
                .await;
            assert_eq!(r.status, 200, "{bbox} {zoom}");
        }
    }
    let r = c.get(&url("education", KZ, 5.0, "&dataset=xx")).await;
    assert_eq!(r.code(), "unknown_dataset");

    // Built-in layers may be kept, but are asked about every time.
    let path = url("education", KZ, 5.0, "");
    let r = c.get(&path).await;
    assert_eq!(r.header("cache-control"), "private, no-cache");
    let tag = r.header("etag").to_owned();
    let mut again = s.client().header("if-none-match", &tag);
    assert_eq!(again.get(&path).await.status, 304);
    assert_eq!(again.get(&url("education", KZ, 6.0, "")).await.status, 200);
    // The tag of the same answer before groups had `by` is not good any more.
    let data = s.handle.app.catalog.all();
    let tag_with = |format: &[u8]| {
        let mut h = blake3::Hasher::new();
        h.update(format);
        for d in &data {
            h.update(d.signature().as_bytes());
        }
        let asked = vec![("education".to_owned(), Vec::<String>::new())];
        let bbox = [46.0f64, 40.0, 88.0, 56.0].map(f64::to_bits);
        let words = Vec::<String>::new();
        let version = env!("CARGO_PKG_VERSION");
        let rest = (version, &asked, bbox, (5u32, 1usize), &words, 1usize);
        h.update(format!("{rest:?}").as_bytes());
        format!("\"{}\"", &h.finalize().to_hex()[..32])
    };
    assert_eq!(tag, tag_with(crate::api::catalog::OBJECTS_FORMAT));
    let mut stale = s.client().header("if-none-match", &tag_with(b""));
    assert_eq!(stale.get(&path).await.status, 200);
    let r = c.get(&url("education,nothing", KZ, 5.0, "")).await;
    assert_eq!(r.header("cache-control"), "no-store");
}

/// A damaged index is built again.
#[tokio::test(flavor = "multi_thread")]
async fn a_damaged_index_is_replaced() {
    let s = server(false).await;
    let config = s.config.clone();
    let want = s.client().get("/api/v1/catalog").await.json();
    s.handle.shutdown().await;
    let dir = std::fs::read_dir(config.state_dir.join("index")).unwrap();
    let path = dir
        .map(|e| e.unwrap().path())
        .find(|p| p.to_str().unwrap().ends_with(".layers.idx"))
        .unwrap();
    let mut bytes = std::fs::read(&path).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 0x55;
    std::fs::write(&path, bytes).unwrap();
    let again = start(config).await.unwrap();
    again.reload().await;
    assert_eq!(
        Client::new(again.addr())
            .get("/api/v1/catalog")
            .await
            .json(),
        want
    );
    again.shutdown().await;
}

pub fn quakes() -> Definition {
    serde_json::from_value(json!({
        "id": "quakes", "names": {"ru": "Толчки", "en": "Quakes"}, "readiness": "ready",
        "license": {"id": "CC0-1.0", "attribution": "Test net", "url": "https://example.org", "store": true},
        "group": "live", "theme": "earthquakes", "color": "#d9480f", "icon": "activity",
        "shape": "point", "kind": "observation",
        "schedule": {"every": "1h", "fresh_for": "365d", "at_least": "1h"},
        "bbox": [46, 40, 88, 56],
        "mapping": {"id": "id", "name": {"en": "properties.place"}, "category": "properties.c"},
        "categories": [
            {"id": "weak", "names": {"en": "Weak"}, "color": "#ffd43b", "size": 8},
            {"id": "strong", "names": {"en": "Strong"}, "color": "#e03131", "size": 20},
        ],
    }))
    .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn sources_themes_and_who_sees_them() {
    let s = server(true).await;
    let mut owner = s.org("owner").await;
    let mut viewer = s.user(&mut owner, "viewer", "viewer").await;
    let mut stranger = s.org("stranger").await;
    let mut anybody = s.client();
    let point = |id: &str, c: &str, lon: f64, lat: f64| {
        json!({"type": "Feature", "id": id, "properties": {"place": format!("Place {id}"), "c": c},
            "geometry": {"type": "Point", "coordinates": [lon, lat]}})
    };
    let file = s.dir.path().join("quakes.geojson");
    let features = json!([
        point("a", "weak", 77.0, 43.0),
        point("b", "strong", 77.01, 43.01),
        point("c", "strong", 60.0, 50.0),
    ]);
    std::fs::write(
        &file,
        json!({"type": "FeatureCollection", "features": features}).to_string(),
    )
    .unwrap();
    let app = s.handle.app.clone();
    let engine = app.engine.clone().unwrap();
    let themed = |id: &str, access, source: Option<&str>| Theme {
        id: id.into(),
        names: [("ru".to_owned(), "Своя".to_owned())].into(),
        group: "other".into(),
        color: "#123456".into(),
        icon: "star".into(),
        classes: if source.is_some() {
            vec![]
        } else {
            vec!["school".into(), "clinic".into(), "village".into()]
        },
        source: source.map(str::to_owned),
        filter: ThemeFilter {
            categories: if source.is_some() {
                vec!["strong".into()]
            } else {
                vec![]
            },
            kind: if source.is_some() {
                vec![]
            } else {
                vec!["amenity=dentist".into(), "place=village".into()]
            },
        },
        min_zoom: 3,
        access,
    };
    let themes = [
        themed("theme-open", None, None),
        themed("theme-strong", None, Some("quakes")),
        themed(
            "theme-secret",
            Some(LayerAccess {
                role: Role::Admin,
                users: None,
            }),
            None,
        ),
    ];
    let restrict = {
        let app = app.clone();
        move |access: Option<LayerAccess>| {
            let org = app.store.first_org().unwrap().unwrap();
            let e = AuditEvent::system("test");
            app.store
                .source_access_set(&org, "quakes", access.as_ref(), e)
                .unwrap();
            app.layers_changed();
        }
    };
    let (a, e) = (app.clone(), engine.clone());
    tokio::task::spawn_blocking(move || {
        e.add(quakes()).unwrap();
        e.import_file("quakes", Format::Geojson, &file).unwrap();
        let org = a.store.first_org().unwrap().unwrap();
        for t in &themes {
            a.store
                .theme_put(&org, t, 10, AuditEvent::system("test"))
                .unwrap();
        }
        a.layers_changed();
    })
    .await
    .unwrap();

    // Not a built-in source: closed until somebody opens it.
    let c = anybody.get("/api/v1/catalog").await.json();
    assert_eq!(*layer(&c, "quakes"), Value::Null);
    assert_eq!(*layer(&c, "theme-strong"), Value::Null);
    let r = restrict.clone();
    tokio::task::spawn_blocking(move || r(None)).await.unwrap();

    let c = anybody.get("/api/v1/catalog").await.json();
    let q = layer(&c, "quakes");
    assert_eq!(
        (&q["count"], &q["origin"], &q["group"]),
        (&json!(3), &json!("source"), &json!("live"))
    );
    assert_eq!(
        (category(q, "weak"), category(q, "strong")),
        (json!(1), json!(2))
    );
    assert_eq!(
        (&q["time"]["kind"], &q["source"]["attribution"]),
        (&json!("observation"), &json!("Test net"))
    );
    assert_eq!(
        q["legend"][1],
        json!({"color": "#e03131", "size": 20, "names": {"en": "Strong"}})
    );
    let t = layer(&c, "theme-open");
    assert_eq!(
        (&t["count"], &t["custom"], &t["min_zoom"]),
        (&json!(2), &json!(true), &json!(3))
    );
    let t = layer(&c, "theme-strong");
    assert_eq!(
        (&t["count"], &t["source"]["id"]),
        (&json!(2), &json!("quakes"))
    );
    assert_eq!(*layer(&c, "theme-secret"), Value::Null);

    let near = "76.9,42.9,77.1,43.1";
    let r = anybody
        .get(&url("quakes,theme-strong,theme-open", near, 17.0, ""))
        .await;
    assert_eq!(r.header("cache-control"), "no-store");
    let r = r.json();
    assert_eq!(r["layers"]["quakes"]["total"], 2);
    let marks = r["layers"]["quakes"]["marks"].as_array().unwrap();
    let b = marks.iter().find(|m| m["id"] == "b").unwrap();
    assert_eq!(
        *b,
        json!({"at": [77.01, 43.01], "n": 1, "id": "b", "name": "Place b", "category": "strong",
            "color": "#e03131", "size": 20})
    );
    assert_eq!(r["layers"]["theme-strong"]["total"], 1);
    let r = anybody
        .get(&url("theme-strong:weak,quakes:weak", KZ, 5.0, ""))
        .await
        .json();
    assert_eq!(
        (
            &r["layers"]["theme-strong"]["total"],
            &r["layers"]["quakes"]["total"]
        ),
        (&json!(0), &json!(1))
    );
    let r = anybody.get(&url("quakes", KZ, 3.0, "")).await.json();
    let groups = r["layers"]["quakes"]["marks"].as_array().unwrap();
    assert_eq!((groups.len(), &groups[0]["n"]), (2, &json!(2)));
    assert_eq!(groups[0]["by"], json!({"weak": 1, "strong": 1}));
    assert_eq!(groups[1].get("by"), None);
    for (layers, more, by) in [
        ("quakes", "&q=place", json!({"weak": 1, "strong": 2})),
        ("quakes:strong", "", json!({"strong": 2})),
        ("theme-strong", "", json!({"strong": 2})),
    ] {
        // All in one cell.
        let r = anybody
            .get(&url(
                layers,
                "59,42,78,51",
                0.0,
                &format!("&among=12{more}"),
            ))
            .await
            .json();
        let id = layers.split(':').next().unwrap();
        assert_eq!(r["layers"][id]["marks"][0]["by"], by, "{layers}: {r}");
    }

    // Closed to all but administrators, a layer looks like one that is not there.
    let r = restrict.clone();
    tokio::task::spawn_blocking(move || {
        r(Some(LayerAccess {
            role: Role::Admin,
            users: None,
        }))
    })
    .await
    .unwrap();
    let hidden = url("quakes,theme-strong,theme-secret", KZ, 5.0, "");
    let missing = url("nobody,theme-nobody,theme-no", KZ, 5.0, "");
    for (c, who) in [
        (&mut anybody, "anybody"),
        (&mut viewer, "viewer"),
        (&mut stranger, "stranger"),
    ] {
        let list = c.get("/api/v1/catalog").await.json();
        for id in ["quakes", "theme-strong", "theme-secret"] {
            assert_eq!(*layer(&list, id), Value::Null, "{id} for {who}");
        }
        assert_ne!(*layer(&list, "theme-open"), Value::Null);
        let (a, b) = (c.get(&hidden).await, c.get(&missing).await);
        assert_eq!(
            (a.status, &a.body, a.header("cache-control")),
            (b.status, &b.body, b.header("cache-control")),
            "{who}"
        );
    }
    let r = owner.get(&hidden).await.json();
    assert_eq!(r["layers"].as_object().unwrap().len(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_closed_map_has_a_closed_catalogue() {
    let s = TestServer::with(|d, c| {
        publish(&d.join("data"));
        c.sources = false;
        c.public_access = false;
    })
    .await;
    let mut owner = s.org("owner").await;
    let mut tiles = s.key(&mut owner, json!({"scopes": ["tiles"]})).await;
    let mut search = s.key(&mut owner, json!({"scopes": ["search"]})).await;
    let objects = url("education", KZ, 5.0, "");
    for path in ["/api/v1/catalog", &objects] {
        assert_eq!(s.client().get(path).await.status, 401);
        assert_eq!(tiles.get(path).await.code(), "scope_missing");
        assert_eq!(search.get(path).await.status, 200);
        assert_eq!(owner.get(path).await.status, 200);
    }
    // Having the tag does not help without the right.
    let tag = owner.get(&objects).await.header("etag").to_owned();
    let r = s.client().header("if-none-match", &tag).get(&objects).await;
    assert_eq!(r.status, 401);
}

/// Two catalogues of earthquakes, as they come in packages: the server has
/// never asked anybody for them.
#[tokio::test(flavor = "multi_thread")]
async fn one_event_of_two_sources_is_shown_once() {
    let s = server(true).await;
    s.org("owner").await;
    let mut anybody = s.client();
    let definition = |id: &str, rank: u8| -> Definition {
        let mut d = serde_json::to_value(quakes()).unwrap();
        d["id"] = json!(id);
        d["license"] = json!({"id": format!("LicenseRef-{id}"), "attribution": format!("Net {id}"),
            "url": "https://example.org", "store": true, "redistribute": true});
        d["mapping"]["observed"] = json!(["properties.t"]);
        d["mapping"]["observed_format"] = json!("unix");
        d["mapping"]["props"] =
            json!([{"id": "magnitude", "path": "properties.m", "names": {"en": "M"}}]);
        d["page"] = json!(format!("https://example.org/{id}?e={{id}}"));
        d["same_event"] = json!({"group": "quakes", "rank": rank, "within_seconds": 10,
            "within_km": 100, "within": {"magnitude": 1.5}});
        serde_json::from_value(d).unwrap()
    };
    let now = crate::store::now();
    let quake = |id: &str, ago: i64, lon: f64, m: f64| {
        json!({"type": "Feature", "id": id, "geometry": {"type": "Point", "coordinates": [lon, 43.0]},
            "properties": {"place": format!("Place {id}"), "t": now - ago, "m": m,
                "c": if m < 4.0 { "weak" } else { "strong" }}})
    };
    let first = json!([quake("a1", 5000, 77.0, 4.2), quake("a2", 9000, 60.0, 5.0)]);
    let second = json!([
        quake("b 1", 5004, 77.3, 3.9), // a1 once more
        quake("b2", 4000, 77.0, 3.0),  // an aftershock
        quake("b3", 90_000, 77.1, 4.0),
    ]);
    let app = s.handle.app.clone();
    let dir = s.dir.path().to_owned();
    let sources = [
        (definition("first", 1), first),
        (definition("second", 2), second),
    ];
    tokio::task::spawn_blocking(move || {
        let engine = app.engine.clone().unwrap();
        let mut files = Vec::new();
        for (d, features) in &sources {
            let raw = dir.join("raw.geojson");
            let all = json!({"type": "FeatureCollection", "features": features});
            std::fs::write(&raw, all.to_string()).unwrap();
            engine.add(d.clone()).unwrap();
            engine.import_file(&d.id, Format::Geojson, &raw).unwrap();
            let file = dir.join(format!("{}.layer", d.id));
            engine.export_layer(&d.id, None, None, &file).unwrap();
            engine.remove(&d.id).unwrap();
            files.push(file);
        }
        engine.import_layers(&files, false).unwrap();
        for (d, _) in &sources {
            let org = app.store.first_org().unwrap().unwrap();
            let e = AuditEvent::system("test");
            app.store.source_access_set(&org, &d.id, None, e).unwrap();
        }
        app.layers_changed();
    })
    .await
    .unwrap();

    let c = anybody.get("/api/v1/catalog").await.json();
    for (id, count) in [("first", 2), ("second", 3)] {
        assert_eq!(layer(&c, id)["same_event"], "quakes");
        assert_eq!(layer(&c, id)["count"], count, "each source is whole");
    }
    // Ids in a layer, and how many are left to the other one in the window.
    let ids = |r: &Value, layer: &str| {
        let l = &r["layers"][layer];
        let marks = l["marks"].as_array().unwrap().iter();
        let mut ids: Vec<String> = marks
            .filter_map(|m| Some(m["id"].as_str()?.to_owned()))
            .collect();
        ids.sort();
        assert_eq!(l["total"], ids.len(), "{l}");
        (ids.join(","), l["repeated"].as_u64().unwrap_or(0))
    };
    let both = anybody.get(&url("second,first", KZ, 17.0, "")).await.json();
    assert_eq!(ids(&both, "first"), ("a1,a2".into(), 0));
    assert_eq!(ids(&both, "second"), ("b2,b3".into(), 1));
    assert_eq!(both["layers"]["second"]["repeated_all"], 1);
    // Groups count it once as well.
    let far = anybody.get(&url("second,first", KZ, 3.0, "")).await.json();
    let n: u64 = ["first", "second"]
        .iter()
        .flat_map(|l| far["layers"][l]["marks"].as_array().unwrap())
        .map(|m| m["n"].as_u64().unwrap())
        .sum();
    assert_eq!(n, 4);
    // Alone each is whole.
    let one = anybody.get(&url("second", KZ, 17.0, "")).await.json();
    assert_eq!(ids(&one, "second"), ("b 1,b2,b3".into(), 0));

    let beside = |with: Value| {
        let bytes = with.to_string().into_bytes();
        let with: String = bytes.iter().map(|b| format!("%{b:02X}")).collect();
        format!("&with={with}")
    };
    // The window has the record of the second source, but not the one that
    // stands for it: the event is where that one is, and not here.
    let edge = "77.2,42.9,77.4,43.1";
    let with = beside(json!([{"layer": "first"}]));
    let r = anybody.get(&url("second", edge, 17.0, &with)).await.json();
    assert_eq!(ids(&r, "second"), (String::new(), 1));
    assert_eq!(r["layers"].as_object().unwrap().len(), 1);
    // What the other layer filters out is shown here.
    for (with, want) in [
        (
            json!([{"layer": "first", "categories": ["strong"]}]),
            "b2,b3",
        ),
        (
            json!([{"layer": "first", "categories": ["weak"]}]),
            "b 1,b2,b3",
        ),
        (json!([{"layer": "first", "q": "place A1"}]), "b2,b3"),
        (json!([{"layer": "first", "q": "a2"}]), "b 1,b2,b3"),
        (json!([{"layer": "nobody"}]), "b 1,b2,b3"),
    ] {
        let r = anybody
            .get(&url("second", KZ, 17.0, &beside(with.clone())))
            .await;
        assert_eq!(ids(&r.json(), "second").0, want, "{with}");
    }
    let r = anybody.get(&url("second", KZ, 17.0, "&with=first")).await;
    assert_eq!(r.status, 400);

    // Each card has its own source first and the other beside, unmixed.
    let magnitude = |c: &Value| c["props"][0]["value"].clone();
    let c = anybody.get("/api/v1/sources/first/objects/a1").await.json();
    let other = &c["also"][0];
    assert_eq!((magnitude(&c), magnitude(other)), (json!(4.2), json!(3.9)));
    assert_eq!(c["source"]["license"], "LicenseRef-first");
    assert_eq!(other["source"]["license"], "LicenseRef-second");
    assert_eq!(other["page"], "https://example.org/second?e=b%201");
    assert_ne!(c["observed"], other["observed"]);
    let c = anybody
        .get("/api/v1/sources/second/objects/b%201")
        .await
        .json();
    assert_eq!(
        (&c["id"], &c["also"][0]["id"]),
        (&json!("b 1"), &json!("a1"))
    );
    let c = anybody
        .get("/api/v1/sources/second/objects/b2")
        .await
        .json();
    assert_eq!(c["also"], json!([]));

    // Who may not see the first source does not learn of it.
    let app = s.handle.app.clone();
    tokio::task::spawn_blocking(move || {
        let org = app.store.first_org().unwrap().unwrap();
        let closed = LayerAccess {
            role: Role::Admin,
            users: None,
        };
        let e = AuditEvent::system("test");
        app.store
            .source_access_set(&org, "first", Some(&closed), e)
            .unwrap();
        app.layers_changed();
    })
    .await
    .unwrap();
    let r = anybody.get(&url("second,first", KZ, 17.0, "")).await.json();
    assert_eq!(ids(&r, "second"), ("b 1,b2,b3".into(), 0));
    let c = anybody
        .get("/api/v1/sources/second/objects/b%201")
        .await
        .json();
    assert_eq!(c["also"], json!([]));
}

/// One source, three layers with times; the numbers of a place beside.
#[tokio::test(flavor = "multi_thread")]
async fn a_forecast_has_times_pictures_and_numbers() {
    use crate::store::now;
    use base64::Engine as _;
    use dataengine::grid;
    let s = server(true).await;
    s.org("owner").await;
    let mut anybody = s.client();
    let id = "ecmwf-forecast";
    let run = now() - now() % 86_400;
    let app = s.handle.app.clone();
    let file = s.dir.path().join("forecast.layer");
    // As a package brings it: two times of the part with Kazakhstan.
    tokio::task::spawn_blocking(move || {
        use std::io::Write;
        let engine = app.engine.clone().unwrap();
        let d = engine.source(id).unwrap().definition;
        let g = d.grid.clone().unwrap();
        let mut out = Vec::new();
        let head = json!({"schema": 3, "version": 5, "base": null, "observed": run,
            "fetched": now(), "definition": d});
        writeln!(out, "{head}").unwrap();
        let mut put = 0;
        for f in &g.fields {
            for step in [6, 12] {
                let at = run + step * 3600;
                let mut from = at;
                if f.lasts() {
                    from -= if f.sum { 6 } else { 1 } * 3600;
                }
                let data = grid::Body {
                    run,
                    at,
                    from,
                    west: 45.0,
                    north: 60.0,
                    step: [5.0, 5.0],
                    columns: 10,
                    rows: 7,
                    precision: f.precision,
                    planes: vec![vec![step as i16 * 10; 70]; f.planes()],
                };
                let data = base64::engine::general_purpose::STANDARD.encode(data.encode());
                let line = json!({"grid": {"id": grid::item_id(&f.id, at, 13), "data": data}});
                writeln!(out, "{line}").unwrap();
                put += 1;
            }
        }
        writeln!(out, "{}", json!({"end": {"put": put, "del": 0}})).unwrap();
        std::fs::write(&file, out).unwrap();
        engine.import_layers(&[file], false).unwrap();
        let org = app.store.first_org().unwrap().unwrap();
        let e = AuditEvent::system("test");
        app.store.source_access_set(&org, id, None, e).unwrap();
        app.layers_changed();
    })
    .await
    .unwrap();

    let c = anybody.get("/api/v1/catalog").await.json();
    let at = |step: i64| crate::api::time(run + step * 3600);
    let t = layer(&c, "ecmwf-forecast_temperature");
    assert_eq!(
        (&t["time"]["kind"], &t["geometry"]),
        (&json!("forecast"), &json!("raster"))
    );
    assert_eq!(t["names"]["ru"], "Прогноз: температура");
    assert_eq!(t["time"]["issued"], at(0));
    assert_eq!(
        t["raster"]["times"],
        json!([{"at": at(6), "since": null}, {"at": at(12), "since": null}])
    );
    let year = &at(0)[..4];
    let owner = t["source"]["attribution"].as_str().unwrap();
    assert!(
        owner.starts_with(&format!("© {year} European Centre")),
        "{owner}"
    );
    let rain = layer(&c, "ecmwf-forecast_rain");
    assert_eq!(rain["raster"]["layer"], "rain");
    assert_eq!(
        rain["raster"]["times"][1],
        json!({"at": at(12), "since": at(6)})
    );
    assert_eq!(rain["legend"][0]["names"]["ru"], "0,2…1 мм");
    layer(&c, "ecmwf-forecast_wind");

    let image = |q: String| format!("/api/v1/sources/{id}/images/5/4/11/5{q}");
    let r = anybody
        .get(&image(format!("?layer=rain&time={}", at(12))))
        .await;
    assert_eq!((r.status, r.header("content-type")), (200, "image/png"));
    let r = anybody
        .get(&image(format!("?layer=rain&time={}", at(13))))
        .await;
    assert_eq!(r.status, 204);
    for q in ["", "?layer=rain", "?layer=rain&time=now"] {
        assert_eq!(anybody.get(&image(q.into())).await.status, 400, "{q}");
    }
    let r = anybody
        .get(&image(format!("?layer=no&time={}", at(12))))
        .await;
    assert_eq!(r.status, 404);

    let url = format!("/api/v1/sources/{id}/forecast");
    let f = anybody.get(&format!("{url}?lon=77&lat=43")).await.json();
    assert_eq!(
        (&f["issued"], &f["kind"]),
        (&json!(at(0)), &json!("forecast"))
    );
    let v = &f["times"][1];
    assert_eq!(
        (&v["at"], &v["values"]["temperature"]["value"]),
        (&json!(at(12)), &json!(12.0))
    );
    assert_eq!(
        v["values"]["precipitation"],
        json!({"value": 12.0, "since": at(6)})
    );
    assert_eq!(v["values"]["wind"], json!({"value": 17.0, "from": 225.0}));
    assert_eq!(f["fields"][2]["unit"], "m/s");
    assert_eq!(
        anybody.get(&format!("{url}?lon=10&lat=43")).await.json()["times"],
        json!([])
    );
    assert_eq!(
        anybody.get(&format!("{url}?lon=200&lat=43")).await.status,
        400
    );
    assert_eq!(anybody.get(&url).await.status, 400);
    let other = "/api/v1/sources/metar-weather/forecast?lon=77&lat=43";
    assert_eq!(anybody.get(other).await.status, 404);

    // Each is as heavy as a search, but does not take from the search; the
    // pictures of the same model are for a moving map.
    let app = &s.handle.app;
    let toll = app.toll(&crate::auth::Principal::Anonymous, [127, 0, 0, 1].into());
    toll.pay(app, 80.0);
    let r = anybody.get(&format!("{url}?lon=77&lat=43")).await;
    assert_eq!((r.status, r.code().as_str()), (429, "rate_limited"));
    let r = anybody
        .get(&image(format!("?layer=rain&time={}", at(12))))
        .await;
    assert_eq!(r.status, 200);
}
