//! Objects and people by hexagons, as they are asked for.

use super::catalog::{KZ, quakes, server, url};
use super::world;
use super::*;
use crate::store::{AuditEvent, LayerAccess, Role};
use dataengine::definition::{Definition, Format};
use geocore::Coord;
use hexgrid::Cell;
use std::collections::BTreeMap;

const PATH: &str = "/api/v1/analytics/hexes";
const ALL: [f64; 4] = [46.0, 40.0, 88.0, 56.0];

fn layers(ids: &[&str]) -> Value {
    ids.iter().map(|id| json!({ "id": id })).collect()
}

async fn hexes(c: &mut Client, body: Value) -> Value {
    for _ in 0..200 {
        let r = c.post(PATH, body.clone()).await;
        if r.status != 503 {
            assert_eq!(r.status, 200, "{body}: {r:?}");
            return r.json();
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("never ready: {body}");
}

fn values(v: &Value) -> BTreeMap<String, f64> {
    let (cells, values) = (
        v["cells"].as_array().unwrap(),
        v["values"].as_array().unwrap(),
    );
    assert_eq!(cells.len(), values.len());
    let all = cells.iter().zip(values);
    all.map(|(c, v)| (c.as_str().unwrap().to_owned(), v.as_f64().unwrap()))
        .collect()
}

fn sum(v: &Value) -> f64 {
    values(v).values().sum()
}

async fn total(c: &mut Client, layers: &str, more: &str) -> Value {
    let r = c.get(&url(layers, KZ, 5.0, more)).await;
    assert_eq!(r.status, 200, "{r:?}");
    let id = layers.split(':').next().unwrap();
    r.json()["layers"][id]["total"].clone()
}

/// The catalogue and the hexagons count the same objects, at any resolution.
#[tokio::test(flavor = "multi_thread")]
async fn as_many_as_in_the_catalogue() {
    let s = server(false).await;
    let mut c = s.client();
    for (layer, categories, q) in [
        ("education", vec![], ""),
        ("education", vec!["school"], ""),
        ("education", vec!["college"], ""),
        ("education", vec![], "мектеп 1"),
        ("health", vec![], ""),
        ("parks", vec![], ""),
        ("education", vec![], "nothing at all"),
    ] {
        let mut asked = layer.to_owned();
        for (i, c) in categories.iter().enumerate() {
            asked += if i == 0 { ":" } else { "+" };
            asked += c;
        }
        let words = format!(
            "&q={}",
            q.bytes().map(|b| format!("%{b:02X}")).collect::<String>()
        );
        let want = total(&mut c, &asked, if q.is_empty() { "" } else { &words }).await;
        assert!(
            q == "nothing at all" || want.as_u64() > Some(0),
            "{asked} {q}"
        );
        for r in [0, 3, 7, 11, 15] {
            let body = json!({"bbox": ALL, "resolution": r,
                "layers": [{"id": layer, "categories": categories, "q": q}]});
            let v = hexes(&mut c, body).await;
            assert_eq!(
                (&v["total"], &v["resolution"]),
                (&want, &json!(r)),
                "{layer} {q}"
            );
            assert_eq!(json!(sum(&v) as u64), want, "{layer} {q} {r}");
            assert_eq!(v["layers"], json!([{"id": layer, "total": want}]));
        }
    }
    // Every object is in the cell it is in, and the density is by its area.
    let body = |m: &str| json!({"bbox": ALL, "resolution": 6, "measure": m, "layers": layers(&["education"])});
    let v = hexes(&mut c, body("count")).await;
    let mut want: BTreeMap<String, f64> = BTreeMap::new();
    let schools = (0..400).map(|i| {
        (
            76.8 + f64::from(i % 20) * 0.013,
            43.1 + f64::from(i / 20) * 0.011,
        )
    });
    for (lon, lat) in schools.chain([(71.4, 51.1), (71.5, 51.2)]) {
        let cell = Cell::at(Coord::from_degrees(lon, lat), 6).unwrap();
        *want.entry(cell.to_string()).or_default() += 1.0;
    }
    assert_eq!(values(&v), want);
    let most = want.values().copied().fold(0.0, f64::max);
    assert_eq!(
        (v["max"].as_f64(), &v["unit"]),
        (Some(most), &json!("count"))
    );
    assert_eq!(
        v["sources"],
        json!([{"id": "osm", "observed": "2026-12-21T21:22:51Z"}])
    );
    let d = hexes(&mut c, body("density")).await;
    assert_eq!((&d["unit"], &d["total"]), (&json!("per_km2"), &v["total"]));
    for (id, n) in values(&d) {
        let by_area = want[&id] / Cell::parse(&id).unwrap().area_km2();
        assert!((n / by_area - 1.0).abs() < 1e-4, "{id}: {n} {by_area}");
    }
}

/// A cell does not change when the map is dragged, and the resolution of the
/// zoom is the finest that can be seen.
#[tokio::test(flavor = "multi_thread")]
async fn windows_and_zooms() {
    let s = server(false).await;
    let mut c = s.client();
    let ask =
        |bbox: Value| json!({"bbox": bbox, "resolution": 7, "layers": layers(&["education"])});
    let all = values(&hexes(&mut c, ask(json!(ALL))).await);
    let window = [76.85, 43.15, 76.95, 43.25];
    let part = values(&hexes(&mut c, ask(json!(window))).await);
    assert!(part.len() > 5 && part.len() < all.len());
    for (id, n) in &all {
        let inside = Cell::parse(id).unwrap().touches(window);
        assert_eq!(part.get(id), inside.then_some(n), "{id}");
    }
    // A larger set of layers has each object once.
    let both = json!({"bbox": ALL, "zoom": 9.4, "layers": layers(&["education", "health"])});
    let v = hexes(&mut c, both.clone()).await;
    assert_eq!(v["resolution"], 7);
    let sums: u64 = v["layers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["total"].as_u64().unwrap())
        .sum();
    assert!(v["total"].as_u64().unwrap() <= sums && sum(&v) as u64 == v["total"]);
    let mut named = both;
    named["resolution"] = json!("auto");
    assert_eq!(hexes(&mut c, named).await, v);
}

/// An object both countries have is counted once, also by cells.
#[tokio::test(flavor = "multi_thread")]
async fn countries_together() {
    let s = world::server(false).await;
    let mut c = s.client();
    for r in [1, 8] {
        let body = json!({"dataset": "world", "bbox": [60, 42, 89, 44], "resolution": r, "layers": layers(&["food"])});
        let mut v = hexes(&mut c, body.clone()).await;
        while v["partial"] == true {
            tokio::time::sleep(Duration::from_millis(50)).await;
            v = hexes(&mut c, body.clone()).await;
        }
        assert_eq!((&v["total"], sum(&v)), (&json!(3), 3.0), "{v}");
    }
}

fn source(mut d: Definition, id: &str, theme: &str) -> Definition {
    d.id = id.into();
    d.theme = theme.into();
    d
}

fn people() -> Definition {
    let mut v = serde_json::to_value(source(quakes(), "people", "population")).unwrap();
    v["categories"] = json!([]);
    v["mapping"] = json!({"id": "id", "props": [
        {"id": "population", "path": "properties.population", "names": {"en": "Population"}}]});
    serde_json::from_value(v).unwrap()
}

/// Adds a source with this file and opens it to `access`.
async fn install(s: &TestServer, d: Definition, features: Value, access: Option<LayerAccess>) {
    let file = s.dir.path().join(format!("{}.geojson", d.id));
    let all = json!({"type": "FeatureCollection", "features": features});
    std::fs::write(&file, all.to_string()).unwrap();
    let app = s.handle.app.clone();
    tokio::task::spawn_blocking(move || {
        let e = app.engine.clone().unwrap();
        let id = d.id.clone();
        e.add(d).unwrap();
        e.import_file(&id, Format::Geojson, &file).unwrap();
        let org = app.store.first_org().unwrap().unwrap();
        let event = AuditEvent::system("test");
        app.store
            .source_access_set(&org, &id, access.as_ref(), event)
            .unwrap();
        app.layers_changed();
    })
    .await
    .unwrap();
}

fn point(id: &str, at: Coord, more: Value) -> Value {
    json!({"type": "Feature", "id": id, "properties": more,
        "geometry": {"type": "Point", "coordinates": [at.lon_deg(), at.lat_deg()]}})
}

#[tokio::test(flavor = "multi_thread")]
async fn people_and_objects_for_them() {
    let s = server(true).await;
    let mut owner = s.org("owner").await;
    let mut anybody = s.client();
    let ask = |m: &str, r: u8| json!({"bbox": ALL, "resolution": r, "measure": m, "layers": layers(&["education"])});
    for m in ["population", "population_density", "per_thousand"] {
        let r = owner.post(PATH, ask(m, 4)).await;
        assert_eq!(
            (r.status, r.code()),
            (409, "no_population_data".into()),
            "{m}"
        );
    }
    // The schools of Almaty live in cells with people, those of Astana do not.
    let almaty = Cell::at(Coord::from_degrees(76.9, 43.2), 4).unwrap();
    let around: Vec<Cell> = almaty.disk(1);
    let mut all: Vec<Value> = around
        .iter()
        .map(|c| point(&c.to_string(), c.center(), json!({"population": 7000})))
        .collect();
    all.push(point(
        "not a cell",
        almaty.center(),
        json!({"population": 5}),
    ));
    let closed = LayerAccess {
        role: Role::Admin,
        users: None,
    };
    install(&s, people(), json!(all), Some(closed)).await;
    // Who may not see the source does not learn that there is one.
    let r = anybody.post(PATH, ask("population", 4)).await;
    assert_eq!((r.status, r.code()), (409, "no_population_data".into()));

    let v = hexes(&mut owner, ask("population", 4)).await;
    assert_eq!(
        (&v["total"], &v["estimated"]),
        (&json!(49_000), &json!(false))
    );
    assert_eq!(
        (v["cells"].as_array().unwrap().len(), &v["max"]),
        (7, &json!(7000.0))
    );
    assert_eq!(v["layers"], json!([]));
    assert_eq!(v["sources"][0]["id"], "people");
    let v = hexes(&mut owner, ask("population", 6)).await;
    assert_eq!(
        (&v["total"], &v["estimated"]),
        (&json!(49_000), &json!(true))
    );
    assert_eq!(v["cells"].as_array().unwrap().len(), 7 * 49);
    let v = hexes(&mut owner, ask("population_density", 4)).await;
    let density = 7000.0 / almaty.area_km2();
    let got = values(&v)[&almaty.to_string()];
    assert!((got / density - 1.0).abs() < 1e-4, "{got} {density}");

    let count = values(&hexes(&mut owner, ask("count", 4)).await);
    let v = hexes(&mut owner, ask("per_thousand", 4)).await;
    assert_eq!(
        (&v["total"], &v["without_people"]),
        (&json!(402), &json!(2))
    );
    let of_all = values(&v);
    assert!(!of_all.is_empty() && of_all.len() < count.len());
    for (id, n) in of_all {
        assert!((n / (count[&id] / 7.0) - 1.0).abs() < 1e-4, "{id}: {n}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn hidden_layers_and_the_180th_meridian() {
    let s = server(true).await;
    let mut owner = s.org("owner").await;
    let mut anybody = s.client();
    let mut wide = source(quakes(), "wide", "earthquakes");
    wide.bbox = [-180.0, -90.0, 180.0, 90.0];
    let at = |i: u32| {
        let lon = 179.0 + f64::from(i) * 0.02;
        Coord::from_degrees(if lon > 180.0 { lon - 360.0 } else { lon }, -17.0)
    };
    let all = |c: &str| -> Value {
        (0..100)
            .map(|i| point(&format!("q{i}"), at(i), json!({"place": "x", "c": c})))
            .collect()
    };
    let closed = LayerAccess {
        role: Role::Admin,
        users: None,
    };
    install(&s, wide, all("weak"), Some(closed)).await;
    let ask =
        |id: &str, bbox: [f64; 4]| json!({"bbox": bbox, "resolution": 5, "layers": layers(&[id])});
    let over = [178.0, -18.0, -178.0, -16.0];
    let v = hexes(&mut owner, ask("wide", over)).await;
    assert_eq!((&v["total"], sum(&v)), (&json!(100), 100.0));
    let one_side = hexes(&mut owner, ask("wide", [178.0, -18.0, 180.0, -16.0])).await;
    let (all, some) = (values(&v), values(&one_side));
    assert!(some.len() < all.len() && some.iter().all(|(c, n)| all[c] == *n));
    // Hidden and missing are the same.
    let hidden = hexes(&mut anybody, ask("wide", over)).await;
    assert_eq!(hidden, hexes(&mut anybody, ask("nobody", over)).await);
    assert_eq!(
        (&hidden["layers"], &hidden["sources"]),
        (&json!([]), &json!([]))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn too_many_cells_get_coarser() {
    let s = server(true).await;
    let mut owner = s.org("owner").await;
    let all: Value = (0..30_000u32)
        .map(|i| {
            let (x, y) = (f64::from(i % 200), f64::from(i / 200));
            let at = Coord::from_degrees(50.0 + x * 0.1, 41.0 + y * 0.09);
            point(&format!("o{i}"), at, json!({"place": "x", "c": "weak"}))
        })
        .collect();
    install(&s, source(quakes(), "many", "earthquakes"), all, None).await;
    let v = hexes(
        &mut owner,
        json!({"bbox": ALL, "resolution": 12, "layers": layers(&["many"])}),
    )
    .await;
    let n = v["cells"].as_array().unwrap().len();
    assert!(
        n <= 20_000 && v["resolution"].as_u64() < Some(12),
        "{n} {}",
        v["resolution"]
    );
    assert_eq!((&v["total"], sum(&v)), (&json!(30_000), 30_000.0));
    assert_eq!(v["truncated"], false);
    // It is the finest that fits.
    let next = v["resolution"].as_u64().unwrap() + 1;
    let v2 = hexes(
        &mut owner,
        json!({"bbox": ALL, "resolution": next, "layers": layers(&["many"])}),
    )
    .await;
    assert_eq!(v2["resolution"], v["resolution"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn kept_and_not_changed() {
    let s = server(true).await;
    let mut c = s.org("owner").await;
    let body = json!({"bbox": ALL, "resolution": 5, "layers": layers(&["education"])});
    hexes(&mut c, body.clone()).await;
    let r = c.post(PATH, body.clone()).await;
    let tag = r.header("etag").to_owned();
    assert!(tag.len() > 30);
    assert_eq!(r.header("cache-control"), "private, no-cache");
    let mut knows = c.clone().header("if-none-match", &tag);
    let again = knows.post(PATH, body.clone()).await;
    assert_eq!(
        (again.status, again.body.len(), again.header("etag")),
        (304, 0, &*tag)
    );
    let mut other = body.clone();
    other["layers"][0]["categories"] = json!(["school"]);
    assert_eq!(knows.post(PATH, other).await.status, 200);
    // New data of a source is a new answer.
    let one = |n: u32| -> Value {
        (0..n)
            .map(|i| {
                point(
                    &format!("o{i}"),
                    Coord::from_degrees(70.0, 45.0),
                    json!({"place": "x", "c": "weak"}),
                )
            })
            .collect()
    };
    install(&s, source(quakes(), "live", "earthquakes"), one(1), None).await;
    let live = json!({"bbox": ALL, "resolution": 5, "layers": layers(&["live"])});
    let first = c.post(PATH, live.clone()).await;
    assert_eq!(first.json()["total"], 1);
    let file = s.dir.path().join("live.geojson");
    std::fs::write(
        &file,
        json!({"type": "FeatureCollection", "features": one(3)}).to_string(),
    )
    .unwrap();
    let app = s.handle.app.clone();
    tokio::task::spawn_blocking(move || {
        app.engine
            .clone()
            .unwrap()
            .import_file("live", Format::Geojson, &file)
            .unwrap();
        app.layers_changed();
    })
    .await
    .unwrap();
    let r = c
        .clone()
        .header("if-none-match", first.header("etag"))
        .post(PATH, live)
        .await;
    assert_eq!((r.status, &r.json()["total"]), (200, &json!(3)));
}

#[tokio::test(flavor = "multi_thread")]
async fn hostile_requests() {
    let s = server(false).await;
    let mut c = s.client();
    let good = json!({"bbox": ALL, "resolution": 5, "layers": layers(&["education"])});
    let many: Vec<String> = (0..13).map(|i| format!("l{i}")).collect();
    let many: Vec<&str> = many.iter().map(|s| &**s).collect();
    for (key, bad) in [
        ("bbox", json!([1, 2, 3])),
        ("bbox", json!([1, 50, 2, 40])),
        ("bbox", json!([-181, 1, 2, 3])),
        ("bbox", json!([1, 1, 2, 91])),
        ("bbox", json!([null, 1, 2, 3])),
        ("resolution", json!(16)),
        ("resolution", json!(-1)),
        ("resolution", json!(1.5)),
        ("resolution", json!("fine")),
        ("resolution", json!("auto")),
        ("measure", json!("sum")),
        ("layers", json!([])),
        ("layers", layers(&many)),
        ("layers", layers(&["education", "education"])),
        ("layers", layers(&["../etc"])),
        ("layers", json!([{"id": "education", "q": "x".repeat(201)}])),
        (
            "layers",
            json!([{"id": "education", "categories": vec!["a"; 65]}]),
        ),
        ("layers", json!([{"id": "education", "with": 1}])),
        ("more", json!(1)),
    ] {
        let mut body = good.clone();
        body[key] = bad;
        let r = c.post(PATH, body.clone()).await;
        assert_eq!((r.status, r.code()), (400, "bad_request".into()), "{body}");
    }
    let mut zoom = json!({"bbox": ALL, "zoom": 25, "layers": layers(&["education"])});
    assert_eq!(c.post(PATH, zoom.clone()).await.status, 400);
    zoom["zoom"] = json!(24);
    // The whole globe as fine as it gets.
    zoom["bbox"] = json!([-180, -90, 180, 90]);
    let v = hexes(&mut c, zoom).await;
    assert_eq!((&v["total"], &v["resolution"]), (&json!(402), &json!(15)));
    let mut unknown = good.clone();
    unknown["dataset"] = json!("nowhere");
    assert_eq!(c.post(PATH, unknown).await.status, 404);
    // Windows without a size, at a pole and at the edge of the map.
    for b in [
        [76.8, 43.1, 76.8, 43.1],
        [0.0, 90.0, 0.0, 90.0],
        [180.0, 0.0, -180.0, 0.0],
    ] {
        let mut body = good.clone();
        body["bbox"] = json!(b);
        let v = hexes(&mut c, body).await;
        assert_eq!(v["total"].as_u64() > Some(0), b[1] == 43.1, "{b:?}: {v}");
    }
}

/// A key needs the right to search, and every request is a heavy one.
#[tokio::test(flavor = "multi_thread")]
async fn access_and_limits() {
    let s = super::sources::server(|_, c| c.limits.user_heavy_per_min = 6).await;
    let mut owner = s.org("owner").await;
    let mut key = s.key(&mut owner, json!({"scopes": ["tiles"]})).await;
    let body = json!({"bbox": ALL, "resolution": 5, "layers": layers(&["education"])});
    let r = key.post(PATH, body.clone()).await;
    assert_eq!(r.status, 403, "{r:?}");
    let mut last = 0;
    for _ in 0..20 {
        last = owner.post(PATH, body.clone()).await.status;
        if last == 429 {
            break;
        }
    }
    assert_eq!(last, 429);
}

const WORLD: &str = "kontur-population-world-400m";

/// Uploads the sample of the world and installs it by a job.
async fn install_world(owner: &mut Client) -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../dataengine/tests/data/kontur_cells.gpkg.gz"
    );
    let data = std::fs::read(path).unwrap();
    let body = json!({ "file": "world.gpkg.gz", "bytes": data.len() });
    let r = owner.post("/api/v1/data/uploads", body).await;
    assert_eq!(r.status, 201, "{r:?}");
    let id = r.json()["id"].as_str().unwrap().to_owned();
    let to = format!("/api/v1/data/uploads/{id}?offset=0");
    let r = owner
        .send("PUT", &to, "application/octet-stream", data)
        .await;
    assert_eq!(r.status, 200, "{r:?}");
    let body = json!({ "kind": "cells", "file": "world.gpkg.gz", "source": WORLD });
    let r = owner.post("/api/v1/data/jobs", body).await;
    assert_eq!(r.status, 202, "{r:?}");
    let id = r.json()["id"].clone();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let all = owner.get("/api/v1/data/jobs").await.json();
        let j = all.as_array().unwrap().iter().find(|j| j["id"] == id);
        let j = j.unwrap().clone();
        if !["queued", "running"].contains(&j["state"].as_str().unwrap()) {
            return j;
        }
        assert!(std::time::Instant::now() < end, "{j}");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

/// Packed cells of the whole world together with a national set.
#[tokio::test(flavor = "multi_thread")]
async fn people_of_packed_cells() {
    let s = TestServer::with(|_, c| {
        c.sources = true;
        c.manage_data = true;
        c.limits.ip_per_min = 0;
    })
    .await;
    let mut owner = s.org("owner").await;
    let j = install_world(&mut owner).await;
    assert_eq!((&j["state"], &j["error"]), (&json!("done"), &json!(null)));

    let ask = |measure: &str, bbox: Value, zoom: f64| json!({ "bbox": bbox, "zoom": zoom, "measure": measure });
    let globe = json!([-180.0, -90.0, 180.0, 90.0]);
    let v = hexes(&mut owner, ask("population", globe.clone(), 1.0)).await;
    assert_eq!(
        (&v["total"], &v["estimated"]),
        (&json!(485_859), &json!(false))
    );
    assert_eq!(v["sources"][0]["id"], WORLD);
    let city = json!([76.85, 43.18, 77.0, 43.29]);
    let v = hexes(&mut owner, ask("population", city.clone(), 12.0)).await;
    assert_eq!((sum(&v), &v["estimated"]), (346_575.0, &json!(false)));
    let v = hexes(&mut owner, ask("population", city.clone(), 15.0)).await;
    assert_eq!(v["estimated"], true, "finer than the source");
    let over = json!([179.0, -19.0, -179.0, -15.5]);
    let v = hexes(&mut owner, ask("population", over, 7.0)).await;
    assert!(sum(&v) > 90_000.0, "{}", sum(&v));

    // A source that knows more people of a cell wins there, and both are named.
    let home = values(&hexes(&mut owner, ask("population", city.clone(), 12.0)).await);
    let least = home.iter().min_by(|a, b| a.1.total_cmp(b.1)).unwrap();
    let c = Cell::parse(least.0).unwrap();
    let c = if c.resolution() < 8 {
        c.children(8).next().unwrap()
    } else {
        c
    };
    let own = point(&c.to_string(), c.center(), json!({"population": 7000}));
    install(&s, people(), json!([own]), None).await;
    let v = hexes(&mut owner, ask("population", city.clone(), 12.0)).await;
    assert!(sum(&v) > 346_575.0 && sum(&v) <= 353_575.0);
    assert_eq!(v["sources"].as_array().unwrap().len(), 2);

    // People are not objects, and millions of them are no GeoJSON.
    let v = hexes(
        &mut owner,
        json!({ "bbox": city, "zoom": 12, "measure": "count", "layers": layers(&[WORLD]) }),
    )
    .await;
    assert_eq!(v["total"], 0);
    let r = owner.get(&format!("/api/v1/sources/{WORLD}/export")).await;
    assert_eq!(r.status, 400, "{r:?}");
}

/// People and schools around every inhabited cell are those that a plain count
/// over all of them finds.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_around_a_place() {
    const SITES: &str = "/api/v1/analytics/sites";
    let s = server(true).await;
    let mut c = s.org("owner").await;
    // Where the schools are, to a metre.
    let fine = json!({"bbox": ALL, "resolution": 15, "layers": [{"id": "education", "categories": ["school"]}]});
    let schools: Vec<(Coord, f64)> = values(&hexes(&mut c, fine).await)
        .into_iter()
        .map(|(cell, n)| (Cell::parse(&cell).unwrap().center(), n))
        .collect();
    let far = |a: Coord, b: Coord| {
        let squeeze = a.lat_deg().to_radians().cos();
        let (x, y) = (a.lon_deg() - b.lon_deg(), a.lat_deg() - b.lat_deg());
        (x * squeeze).hypot(y) * 111_195.0
    };
    let around = |at: Coord| schools.iter().filter(|o| far(at, o.0) < 3000.0).count();
    let middle = schools
        .iter()
        .map(|o| o.0)
        .max_by_key(|at| around(*at))
        .unwrap();
    let (x, y) = (middle.lon_deg(), middle.lat_deg());
    let window = [x - 0.03, y - 0.02, x + 0.03, y + 0.02];
    let ask =
        |radius: f64, groups: Value| json!({"bbox": window, "radius": radius, "groups": groups});
    let one = json!([{"id": "rivals", "layers": [{"id": "education", "categories": ["school"]}]}]);
    let r = c.post(SITES, ask(900.0, one.clone())).await;
    assert_eq!((r.status, r.code()), (409, "no_population_data".into()));

    let homes: Vec<Cell> = Cell::at(middle, 9).unwrap().disk(12);
    let live =
        |(i, c): (usize, &Cell)| point(&c.to_string(), c.center(), json!({"population": 10 + i}));
    let features = homes.iter().enumerate().map(live).collect();
    install(&s, people(), features, None).await;
    // The same schools twice, as a layer and as its part, are still one each.
    let groups = json!([one[0], {"id": "all", "layers": [{"id": "education"}, {"id": "education", "categories": ["school"]}]}]);
    let r = c.post(SITES, ask(900.0, groups)).await;
    assert_eq!(r.status, 200, "{r:?}");
    let v = r.json();
    let list = |v: &Value| v.as_array().unwrap().clone();
    let cells = list(&v["cells"]);
    assert!(cells.len() > 100, "{}", cells.len());
    assert!(v["totals"]["rivals"].as_u64().unwrap() > 0, "{v}");
    let mut most = 0;
    for (i, cell) in cells.iter().enumerate() {
        let at = Cell::parse(cell.as_str().unwrap()).unwrap().center();
        // A school just at the edge may be told either way: metres of rounding.
        let count = |r: f64| {
            let near = schools.iter().filter(|o| far(at, o.0) <= r);
            near.map(|o| o.1).sum::<f64>()
        };
        let n = v["counts"]["rivals"][i].as_f64().unwrap();
        assert!((count(890.0)..=count(910.0)).contains(&n), "{cell}: {n}");
        most = most.max(n as u32);
        let near = v["nearest"][i].as_f64();
        assert_eq!(near.is_some(), n > 0.0);
        let lived = |r: f64| -> f64 {
            let near = homes
                .iter()
                .enumerate()
                .filter(|(_, h)| far(at, h.center()) <= r);
            near.map(|(i, _)| 10.0 + i as f64).sum()
        };
        let n = v["people"][i].as_f64().unwrap();
        assert!((lived(890.0)..=lived(910.0)).contains(&n), "{cell}: {n}");
        let own = homes
            .iter()
            .position(|h| h.to_string() == cell.as_str().unwrap());
        assert_eq!(v["own"][i], json!(10 + own.unwrap()));
    }
    assert!(most > 0);
    assert_eq!(v["counts"]["all"].as_array().unwrap().len(), cells.len());

    for (key, bad) in [
        ("bbox", json!([46, 40, 88, 56])),
        ("bbox", json!([1, 50, 1, 40])),
        ("radius", json!(100)),
        ("radius", json!(5000)),
        ("groups", json!([])),
        ("groups", json!([one[0], one[0]])),
        ("groups", json!([{"id": "a", "layers": []}])),
        ("groups", json!([{"id": "a", "layers": [{"id": "people"}]}])),
        (
            "groups",
            json!([{"id": "a", "layers": [{"id": "education", "q": "x"}]}]),
        ),
        ("more", json!(1)),
    ] {
        let mut body = ask(900.0, one.clone());
        body[key] = bad;
        let r = c.post(SITES, body.clone()).await;
        assert_eq!((r.status, r.code()), (400, "bad_request".into()), "{body}");
    }
    let mut key = s.key(&mut c, json!({"scopes": ["tiles"]})).await;
    assert_eq!(key.post(SITES, ask(900.0, one)).await.status, 403);
}
