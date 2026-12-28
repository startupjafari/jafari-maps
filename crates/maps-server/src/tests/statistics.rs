//! Official statistics over HTTP: a real table on made-up squares.

use super::mapdata::{activate, write_feature_file, write_manifest};
use super::sources::{Site, add, definition, server, sync};
use super::*;
use dataengine::statistics::regions::ALL;
use geocore::{Class, Coord, Feature, FeatureId, Geometry, Polygon, SourceKind};

const ASTANA: &str = "710000000";
const ALMATY: &str = "750000000";

fn city(code: &str, lon: f64, lat: f64) -> Feature {
    let r = ALL.iter().find(|r| r.code == code).unwrap();
    let at = |x: f64, y: f64| Coord::from_degrees(lon + x, lat + y);
    Feature {
        id: FeatureId::new(SourceKind::Relation, r.osm),
        class: Class::SCHOOL,
        geometry: Geometry::Polygons(vec![Polygon {
            outer: vec![at(0.0, 0.0), at(0.1, 0.0), at(0.1, 0.1), at(0.0, 0.1)],
            holes: vec![],
        }]),
        attrs: [("name", r.names["ru"].as_str())].into_iter().collect(),
    }
}

fn doctors(url: &str) -> Value {
    let mut d = definition("stat", url);
    let names = json!({ "ru": "Врачи" });
    d["kind"] = json!("reference");
    d["theme"] = json!("statistics");
    d["shape"] = json!("area");
    d["request"]["format"] = json!("xlsx");
    d["mapping"] =
        json!({ "props": [{"id": "doctors", "path": "", "unit": "people", "names": names}] });
    d["statistics"] = json!({
        "tables": [{"id": "doctors", "page": "https://example.org/t", "sheet": "Показатель",
            "layout": "years", "from": 2003, "period": "end", "decimals": 0, "total": true}],
        "derived": [{"id": "per_area", "of": "doctors", "per": "area", "times": 1.0,
            "decimals": 2, "unit": "per_km2", "names": names, "about": names}],
    });
    d
}

#[tokio::test(flavor = "multi_thread")]
async fn values_and_borders() {
    let site = Site::new().await;
    let table = include_bytes!("../../../dataengine/tests/data/stat_doctors.xlsx");
    site.put("/doctors", &table[..]);
    site.put("/list", super::sources::records(3, 1, json!({})));
    let s = server(|d, _| {
        let set = d.join("data/datasets/kz/1");
        std::fs::create_dir_all(&set).unwrap();
        let mut all = vec![city(ASTANA, 71.4, 51.1), city(ALMATY, 76.9, 43.2)];
        all.sort_by_key(|f| f.id);
        write_feature_file(&set.join("features.jgf"), all);
        write_manifest(&set, "kz", "1");
        activate(&d.join("data"), "kz", "1");
    })
    .await;
    let mut c = s.org("owner").await;
    let path = "/api/v1/statistics/stat?dataset=kz";
    assert_eq!(c.get(path).await.status, 404);
    add(&mut c, &doctors(&site.url("/doctors"))).await;
    // Nothing has come yet.
    assert_eq!(c.get(path).await.status, 404);
    let run = sync(&mut c, "stat").await;
    assert_eq!(run["state"], "done", "{run}");

    let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let r = loop {
        let r = c.get(path).await;
        // The index of the dataset is being built.
        if r.status == 503 {
            assert_eq!(r.code(), "preparing");
            assert!(std::time::Instant::now() < end);
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            continue;
        }
        break r;
    };
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(r.header("cache-control"), "private, no-cache");
    let tag = r.header("etag").to_owned();
    let v = r.json();
    assert_eq!(v["map"]["dataset"], "kz");
    assert_eq!(v["source"]["id"], "stat");
    let of = |id: &str| {
        let mut all = v["indicators"].as_array().unwrap().iter();
        all.find(|i| i["id"] == id).unwrap().clone()
    };
    let (own, counted) = (of("doctors"), of("per_area"));
    assert_eq!(
        (&own["period"], &own["derived"]),
        (&json!("end"), &Value::Null)
    );
    assert_eq!(counted["derived"]["of"], "doctors");
    let unit = |code: &str| {
        let mut all = v["units"].as_array().unwrap().iter();
        all.find(|u| u["code"] == code).unwrap().clone()
    };
    let last = |i: &Value| i["years"].as_array().unwrap().len() - 1;
    let u = unit(ALMATY);
    // 0.1 by 0.1 degrees at 43 degrees north.
    let area = u["area"].as_f64().unwrap();
    assert!((85.0..95.0).contains(&area), "{area}");
    let value = u["values"]["doctors"][last(&own)].as_f64().unwrap();
    let density = u["values"]["per_area"][last(&counted)].as_f64().unwrap();
    assert!((density / (value / area) - 1.0).abs() < 1e-3, "{density}");
    // The table has other regions, the map does not: a value but no area and
    // nothing counted from it.
    let akmola = unit("110000000");
    assert_eq!(akmola["area"], Value::Null);
    assert!(akmola["values"]["doctors"].is_array() && akmola["values"]["per_area"].is_null());

    let r = c.get("/api/v1/statistics/stat/borders?dataset=kz").await;
    assert_eq!(r.status, 200);
    let b = r.json();
    let shapes = b["features"].as_array().unwrap();
    let mut codes: Vec<_> = shapes.iter().map(|f| f["id"].as_str().unwrap()).collect();
    codes.sort_unstable();
    assert_eq!(codes, [ASTANA, ALMATY]);
    let ring = shapes[0]["geometry"]["coordinates"][0][0]
        .as_array()
        .unwrap();
    assert_eq!(ring.first(), ring.last());

    // The catalogue says that this layer is asked for here.
    let all = c.get("/api/v1/catalog?dataset=kz").await.json();
    let mut list = all["layers"].as_array().unwrap().iter();
    let l = list.find(|l| l["id"] == "stat").unwrap();
    assert_eq!(l["statistics"], true);

    // Packed the answer is the same one.
    let known = s.user(&mut c, "known", "viewer").await;
    let r = known.header("if-none-match", &tag).get(path).await;
    assert_eq!(r.status, 304);
    let packed = s.user(&mut c, "packed", "viewer").await;
    let r = packed.header("accept-encoding", "gzip").get(path).await;
    assert_eq!((r.status, r.header("content-encoding")), (200, "gzip"));
    let r = c.get("/api/v1/statistics/stat?dataset=nothing").await;
    assert_eq!(r.code(), "unknown_dataset");
    // A source without statistics has no such answer.
    add(&mut c, &definition("points", &site.url("/list"))).await;
    sync(&mut c, "points").await;
    assert_eq!(c.get("/api/v1/statistics/points").await.status, 404);
    // Whoever may not see the layer does not learn that it is there.
    let closed = json!({ "access": { "role": "admin", "users": null } });
    let r = c.json("PATCH", "/api/v1/sources/stat", closed).await;
    assert_eq!(r.status, 200, "{r:?}");
    let mut viewer = s.user(&mut c, "viewer", "viewer").await;
    for path in [path, "/api/v1/statistics/stat/borders?dataset=kz"] {
        assert_eq!(viewer.get(path).await.status, 404);
        assert_eq!(c.get(path).await.status, 200);
    }
}

/// Two datasets by turns are both remembered, and whoever waits for a third
/// holds none of the threads others need.
#[tokio::test(flavor = "multi_thread")]
async fn datasets_by_turns_hold_nobody() {
    let site = Site::new().await;
    let table = include_bytes!("../../../dataengine/tests/data/stat_doctors.xlsx");
    site.put("/doctors", &table[..]);
    let s = server(|d, c| {
        (c.limits.search_threads, c.limits.search_queue) = (1, 64);
        for (id, lon) in [("one", 71.4), ("two", 71.5), ("three", 71.6)] {
            let set = d.join("data/datasets").join(id).join("1");
            std::fs::create_dir_all(&set).unwrap();
            write_feature_file(&set.join("features.jgf"), vec![city(ASTANA, lon, 51.1)]);
            write_manifest(&set, id, "1");
            activate(&d.join("data"), id, "1");
        }
    })
    .await;
    let mut c = s.org("owner").await;
    add(&mut c, &doctors(&site.url("/doctors"))).await;
    assert_eq!(sync(&mut c, "stat").await["state"], "done");
    let values = |id: &str| format!("/api/v1/statistics/stat?dataset={id}");
    let borders = |id: &str| format!("/api/v1/statistics/stat/borders?dataset={id}");
    let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
    for id in ["one", "two"] {
        while c.get(&values(id)).await.status != 200 {
            assert!(std::time::Instant::now() < end);
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    }
    let app = s.handle.app.clone();
    app.statistics.hold();
    for id in ["one", "two", "one", "two"] {
        let v = c.get(&values(id)).await;
        assert_eq!((v.status, &v.json()["map"]["dataset"]), (200, &json!(id)));
        assert_eq!(c.get(&borders(id)).await.status, 200);
    }
    // More of them than there are threads.
    // They come at once: making a user takes long, and nobody waits for ever.
    let mut others = Vec::new();
    for i in 0..12 {
        others.push(s.user(&mut c, &format!("user{i}"), "viewer").await);
    }
    let mut waiting = Vec::new();
    for mut other in others {
        let path = borders("three");
        waiting.push(tokio::spawn(async move { other.get(&path).await }));
    }
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let ask = async {
        for path in ["/api/v1/catalog?dataset=one", &values("one")] {
            assert_eq!(c.get(path).await.status, 200, "{path}");
        }
    };
    let soon = std::time::Duration::from_secs(2);
    tokio::time::timeout(soon, ask).await.unwrap();
    assert!(waiting.iter().all(|w| !w.is_finished()));
    for w in waiting {
        let r = w.await.unwrap();
        assert_eq!((r.status, r.code().as_str()), (503, "preparing"));
    }
}

/// Values of countries: their outlines are those of the overview, and only
/// the map of the world has it.
#[tokio::test(flavor = "multi_thread")]
async fn countries_of_the_world() {
    let site = Site::new().await;
    let table = include_bytes!("../../../dataengine/tests/data/wb_population.zip");
    site.put("/people", &table[..]);
    let s = server(|d, _| {
        let data = d.join("data");
        for side in super::world::sides() {
            super::world::publish_side(&data, &side, "1", false);
        }
        super::world::publish_base(&data);
    })
    .await;
    let mut c = s.org("owner").await;
    let mut d = doctors(&site.url("/people"));
    d["id"] = json!("lands");
    d["request"]["format"] = json!("csv");
    let names = json!({ "ru": "Население" });
    d["mapping"] =
        json!({ "props": [{"id": "population", "path": "", "unit": "people", "names": names}] });
    d["statistics"] = json!({ "territories": "countries",
        "tables": [{"id": "population", "page": "", "sheet": "SP.POP.TOTL",
            "layout": "years", "from": 2020, "period": "year", "decimals": 0, "total": true}] });
    add(&mut c, &d).await;
    let run = sync(&mut c, "lands").await;
    assert_eq!(run["state"], "done", "{run}");

    let r = c.get("/api/v1/statistics/lands?dataset=world").await;
    assert_eq!(r.status, 200, "{r:?}");
    let v = r.json();
    assert_eq!(v["map"]["sources"][0]["id"], "naturalearth");
    assert_eq!(v["indicators"][0]["years"].as_array().unwrap().len(), 6);
    let all = v["units"].as_array().unwrap();
    let unit = |code: &str| all.iter().find(|u| u["code"] == code).unwrap();
    assert_eq!((&unit("WLD")["level"], all.len()), (&json!("world"), 232));
    let kz = unit("KAZ");
    assert_eq!(kz["values"]["population"][5], 20_843_754.0);
    assert_eq!(
        (&kz["parent"], &kz["area"], &kz["object"]),
        (&json!("WLD"), &Value::Null, &Value::Null)
    );
    // The Bank has no row for it: it is there without a value.
    assert_eq!(unit("TWN")["values"], json!({}));

    let r = c
        .get("/api/v1/statistics/lands/borders?dataset=world")
        .await;
    let b = r.json();
    let ids: Vec<_> = b["features"].as_array().unwrap().iter().collect();
    assert_eq!((ids.len(), &ids[0]["id"]), (1, &json!("FRA")));
    // A map of one country: values, but no outlines.
    let r = c.get("/api/v1/statistics/lands/borders?dataset=west").await;
    assert_eq!((r.status, &r.json()["features"]), (200, &json!([])));
    let r = c.get("/api/v1/statistics/lands?dataset=west").await.json();
    assert_eq!(r["map"], Value::Null);

    let all = c.get("/api/v1/catalog?dataset=world").await.json();
    let l = all["layers"].as_array().unwrap().iter();
    let l = l.clone().find(|l| l["id"] == "lands").unwrap();
    assert_eq!(l["territories"], "countries");
}

struct NoKeys;

impl dataengine::Secrets for NoKeys {
    fn seal(&self, _: &[u8]) -> anyhow::Result<Vec<u8>> {
        anyhow::bail!("no keys here")
    }
    fn open(&self, _: &[u8]) -> anyhow::Result<zeroize::Zeroizing<Vec<u8>>> {
        anyhow::bail!("no keys here")
    }
}

/// Regions of all countries come as a file, and one country is asked for.
#[tokio::test(flavor = "multi_thread")]
async fn regions_of_one_country() {
    let square = |x: f64| json!([[[[x, 50.0], [x + 1.0, 50.0], [x + 1.0, 51.0], [x, 50.0]]]]);
    let border = |x: f64| json!({ "type": "MultiPolygon", "coordinates": square(x) });
    let point = json!({ "type": "Point", "coordinates": [10.0, 50.0] });
    let one = |geometry: &Value, props: Value| json!({ "type": "Feature", "geometry": geometry, "properties": props });
    let mut all = Vec::new();
    for (land, x) in [("DE", 10.0), ("FR", 2.0)] {
        let whole = |id: &str, more: Value| {
            let mut p = json!({ "id": id, "iso": land, "country": "country" });
            p.as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            one(&point, p)
        };
        all.push(whole(
            land,
            json!({ "area": 20.0, "lon": x, "lat": 50.0, "name_en": land }),
        ));
        all.push(whole(
            &format!("{land}-2026"),
            json!({ "year": 2026, "population": 300 }),
        ));
        for (n, name) in ["A", "B"].iter().enumerate() {
            let iso = format!("{land}-{name}");
            all.push(one(
                &border(x + n as f64),
                json!({ "id": iso, "iso": iso, "country": land, "area": 10.0,
                "lon": x, "lat": 50.5, "name_en": name, "object": format!("r{n}1") }),
            ));
            all.push(one(
                &point,
                json!({ "id": format!("{iso}-2026"), "iso": iso, "country": land, "year": 2026,
                "population": 100 * (n + 1) }),
            ));
        }
    }
    let json = json!({ "type": "FeatureCollection", "features": all });
    let s = server(|d, c| {
        c.sources = true;
        c.mode = crate::Mode::AirGapped;
        let file = d.join("regions.geojson");
        std::fs::write(&file, json.to_string()).unwrap();
        let engine = dataengine::Engine::open(dataengine::Options {
            dir: c.engine_dir(),
            mode: dataengine::Mode::AirGapped,
            net: dataengine::net::Policy {
                air_gapped: true,
                ..Default::default()
            },
            secrets: std::sync::Arc::new(NoKeys),
            geocoder: None,
            keep: 3,
        })
        .unwrap();
        let format = dataengine::definition::Format::Geojson;
        let run = engine
            .import_file("region-statistics", format, &file)
            .unwrap();
        assert_eq!((run.error, run.added), (None, 12));
    })
    .await;
    let mut c = s.org("owner").await;
    let r = c
        .get("/api/v1/statistics/region-statistics?country=DE")
        .await;
    assert_eq!(r.status, 200, "{r:?}");
    let v = r.json();
    let units = v["units"].as_array().unwrap();
    let codes: Vec<_> = units.iter().map(|u| u["code"].as_str().unwrap()).collect();
    assert_eq!(codes, ["DE", "DE-A", "DE-B"]);
    assert_eq!(
        (&units[0]["level"], &units[1]["level"]),
        (&json!("country"), &json!("region"))
    );
    assert_eq!(units[2]["values"]["population"], json!([200.0]));
    assert_eq!(
        (&units[2]["parent"], &units[2]["area"]),
        (&json!("DE"), &json!(10.0))
    );
    assert_eq!(v["indicators"].as_array().unwrap().len(), 1);
    let b = c
        .get("/api/v1/statistics/region-statistics/borders?country=FR")
        .await
        .json();
    let ids: Vec<_> = b["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["FR-A", "FR-B"]);

    // Without a country: which ones there are.
    let v = c.get("/api/v1/statistics/region-statistics").await.json();
    assert_eq!(v["units"].as_array().unwrap().len(), 2);
    for (q, status) in [
        ("country=XX", 404),
        ("country=de", 400),
        ("country=DEU", 400),
    ] {
        let r = c
            .get(&format!("/api/v1/statistics/region-statistics?{q}"))
            .await;
        assert_eq!(r.status, status, "{q}");
    }
}
