//! Two neighbours and the overview as one map.

use super::mapdata::{activate, publish_roads, write_feature_file, write_manifest};
use super::osm::Map;
use super::*;
use geobuild::territory::{BASE, Country, Territory};
use geocore::{
    Class, Coord, Feature, FeatureId, Geometry, Layer, Polygon, SourceKind, TileId, geodesy,
};
use geoformat::tile::{BLOBS, Tile, TileFeature, TileGeom, TileLayer, Value as Attr, signed_area};
use geoformat::{ContainerWriter, FileKind};
use std::path::PathBuf;

/// Metres east of the origin of the hand-made roads.
const BORDER: f64 = 2000.0;

fn square(w: f64, s: f64, e: f64, n: f64) -> Polygon {
    let c = Coord::from_degrees;
    Polygon {
        outer: vec![c(w, s), c(e, s), c(e, n), c(w, n)],
        holes: vec![],
    }
}

fn place(id: u64, class: Class, name: &str, lon: f64, lat: f64) -> Feature {
    Feature {
        id: FeatureId::new(SourceKind::Node, id),
        class,
        geometry: Geometry::Points(vec![Coord::from_degrees(lon, lat)]),
        attrs: [("name", name), ("population", "500000")]
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .into_iter()
            .collect(),
    }
}

/// One feature that fills every tile up to zoom 6: a park, or the sea.
fn write_tiles(path: &Path, class: Class, name: &str) {
    let tile = filled(class, name);
    write_some_tiles(path, |_| Some(tile.clone()));
}

fn filled(class: Class, name: &str) -> Tile {
    let named = |n: &str| ("name".to_owned(), Attr::Str(n.into()));
    Tile {
        layers: vec![TileLayer {
            layer: class.layer().unwrap(),
            features: vec![TileFeature {
                id: FeatureId::new(SourceKind::Way, 1),
                class,
                geom: TileGeom::Polygon,
                parts: vec![vec![[-128, -128], [4224, -128], [4224, 4224], [-128, 4224]]],
                attrs: Some(name)
                    .filter(|n| !n.is_empty())
                    .map(named)
                    .into_iter()
                    .collect(),
            }],
        }],
    }
}

fn write_some_tiles(path: &Path, tile: impl Fn(TileId) -> Option<Tile>) {
    let mut w = ContainerWriter::create(path, FileKind::Tiles).unwrap();
    let mut b = w.blobs(BLOBS).unwrap();
    let mut all: Vec<TileId> = (0..=6u8)
        .flat_map(|z| (0..1u32 << z).flat_map(move |x| (0..1u32 << z).map(move |y| (z, x, y))))
        .map(|(z, x, y)| TileId { z, x, y })
        .collect();
    all.sort_by_key(|t| t.key());
    for t in all {
        if let Some(tile) = tile(t) {
            b.push(t.key(), &tile.to_blob().unwrap()).unwrap();
        }
    }
    b.finish().unwrap();
    w.finish().unwrap();
}

/// A road from west to east; every country has 1 km of its neighbour's.
fn roads(from: f64, to: f64, checkpoint: bool) -> Map {
    let mut map = Map::default();
    let mut refs = Vec::new();
    for i in 0..=((to - from) / 500.0) as i64 {
        let x = from + 500.0 * i as f64;
        let id = 100 + (x / 500.0) as i64;
        let guard = checkpoint && x == BORDER + 500.0;
        let tags = if guard { "barrier=border~control" } else { "" };
        map.node(id, x, 0.0, tags);
        refs.push(id);
    }
    map.way(7, &refs, "highway=primary name=Long_road");
    map
}

#[derive(Clone)]
pub(super) struct Side {
    id: &'static str,
    code: &'static str,
    names: Value,
    limits: Polygon,
    own: Polygon,
    from: f64,
    to: f64,
    features: Vec<Feature>,
}

pub(super) fn sides() -> [Side; 2] {
    let line = Map::default().position(BORDER, 0.0)[0];
    [
        Side {
            id: "west",
            code: "KZ",
            names: json!({"kk": "Батыс", "ru": "Запад", "en": "West"}),
            limits: square(60.0, 40.0, line + 0.05, 50.0),
            own: square(60.0, 40.0, line, 50.0),
            from: -4000.0,
            to: BORDER + 1000.0,
            features: vec![
                place(1, Class::CITY, "Алматы", 76.9, 43.25),
                place(2, Class::CAFE, "Кафе Бишкек", 76.901, 43.251),
                // Of the neighbour, in the strip both have.
                place(3, Class::CAFE, "Пограничное", line + 0.01, 43.25),
            ],
        },
        Side {
            id: "east",
            code: "KG",
            names: json!({"kk": "Шығыс", "ru": "Восток", "en": "East"}),
            limits: square(line - 0.05, 40.0, 90.0, 50.0),
            own: square(line, 40.0, 90.0, 50.0),
            from: BORDER - 1000.0,
            to: 8000.0,
            features: vec![
                place(3, Class::CAFE, "Пограничное", line + 0.01, 43.25),
                place(4, Class::CITY, "Бишкек", 85.0, 43.25),
                place(5, Class::CAFE, "Чайхана Манас", 85.1, 43.25),
            ],
        },
    ]
}

fn edit(dir: &Path, change: impl FnOnce(&mut Value)) {
    let m = dir.join("manifest.json");
    let mut v: Value = serde_json::from_slice(&std::fs::read(&m).unwrap()).unwrap();
    change(&mut v);
    std::fs::write(&m, v.to_string()).unwrap();
}

pub(super) fn publish_side(data: &Path, s: &Side, version: &str, checkpoint: bool) -> PathBuf {
    let map = roads(s.from, s.to, checkpoint);
    let dir = publish_roads(data, s.id, version, &map);
    write_feature_file(&dir.join("features.jgf"), s.features.clone());
    finish(&dir, Class::PARK, s.id, version);
    let own = Country {
        id: FeatureId::new(SourceKind::Relation, 1 + s.code.as_bytes()[1] as u64),
        area: geodesy::ring_area(&s.own.outer),
        polygons: vec![s.own.clone()],
    };
    let t = Territory {
        countries: vec![s.code.into()],
        limits: vec![s.limits.clone()],
        own: vec![own],
    };
    std::fs::write(dir.join("territory.json"), t.to_json().unwrap()).unwrap();
    write_manifest(&dir, s.id, version);
    let b = &s.limits.outer;
    let (a, c) = (b[0], b[2]);
    edit(&dir, |v| {
        v["names"] = s.names.clone();
        v["bbox"] = json!([a.lon_deg(), a.lat_deg(), c.lon_deg(), c.lat_deg()]);
        v["max_zoom"] = json!(6);
    });
    dir
}

fn finish(dir: &Path, class: Class, id: &str, version: &str) {
    let (features, search) = (dir.join("features.jgf"), dir.join("search.jgf"));
    geosearch::build(&features, &search, "{}", &|_, _| ()).unwrap();
    write_tiles(&dir.join("tiles.jgf"), class, id);
    write_manifest(dir, id, version);
}

pub(super) fn publish_base(data: &Path) {
    let dir = data.join("datasets").join(BASE).join("1");
    std::fs::create_dir_all(&dir).unwrap();
    write_feature_file(
        &dir.join("features.jgf"),
        vec![
            place(10, Class::CITY, "Бишкек", 85.01, 43.25),
            place(11, Class::CITY, "Париж", 2.35, 48.85),
        ],
    );
    let france = json!({"lands": [{"names": {"en": "France", "ru": "Франция"},
        "polygons": [[[[0, 44], [6, 44], [6, 50], [0, 50]]]]}]});
    std::fs::write(dir.join("countries.json"), france.to_string()).unwrap();
    finish(&dir, Class::OCEAN, BASE, "1");
    edit(&dir, |v| {
        v["bbox"] = json!([-180, -85, 180, 85]);
        v["max_zoom"] = json!(6);
        v["sources"] = json!([{"id": "naturalearth", "version": "5", "license": "PDDL-1.0",
            "attribution": "Natural Earth", "url": "https://www.naturalearthdata.com/"}]);
    });
    activate(data, BASE, "1");
}

pub async fn server(checkpoint: bool) -> TestServer {
    TestServer::with(|d, _| {
        let data = d.join("data");
        for s in sides() {
            publish_side(&data, &s, "1", checkpoint);
        }
        publish_base(&data);
    })
    .await
}

fn path(version: &str, t: (u8, u32, u32)) -> String {
    format!("/api/v1/tiles/world/{version}/{}/{}/{}", t.0, t.1, t.2)
}

fn names_in(blob: &[u8], layer: Layer) -> Vec<String> {
    let t = Tile::from_blob(blob).unwrap();
    let all = t.layer(layer).map_or(&[][..], |l| &l.features);
    let mut out: Vec<String> = all
        .iter()
        .filter_map(|f| f.str("name").map(str::to_owned))
        .collect();
    out.sort();
    out
}

#[tokio::test(flavor = "multi_thread")]
async fn one_map_of_several_countries() {
    let s = server(false).await;
    let mut c = s.client();
    let list = c.get("/api/v1/datasets").await.json();
    let ids: Vec<_> = list.as_array().unwrap().iter().map(|d| &d["id"]).collect();
    assert_eq!(ids.len(), 3, "the overview is not a map to choose");
    let world = &list[2];
    assert_eq!(
        (&world["id"], &world["composite"]),
        (&json!("world"), &json!(true))
    );
    assert!(list[0].get("composite").is_none());
    assert_eq!(
        world["capabilities"],
        json!(["tiles", "search", "routing", "features"])
    );
    assert_eq!(world["attribution"].as_array().unwrap().len(), 2);
    let version = world["version"].as_str().unwrap().to_owned();

    // Inside a country its own bytes, with its own tag.
    let inside = TileId::from_point_at(65.0, 45.0, 6);
    let own = c
        .get(&format!("/api/v1/tiles/west/1/6/{}/{}", inside.1, inside.2))
        .await;
    let r = c.get(&path(&version, inside)).await;
    assert_eq!((r.status, &r.body), (200, &own.body));
    assert_eq!(r.header("etag"), own.header("etag"));
    // Where they meet: both, and no sea where a country is.
    let meet = TileId::from_point_at(76.92, 43.25, 6);
    let r = c.get(&path(&version, meet)).await;
    assert_eq!(r.status, 200);
    assert_eq!(names_in(&r.body, Layer::Land), ["east", "west"]);
    let tag = r.header("etag").to_owned();
    let again = s
        .client()
        .header("if-none-match", &tag)
        .get(&path(&version, meet))
        .await;
    assert_eq!((again.status, again.body.len()), (304, 0));
    // Nobody's: the overview.
    let sea = TileId::from_point_at(-30.0, 0.0, 6);
    let r = c.get(&path(&version, sea)).await;
    assert_eq!(names_in(&r.body, Layer::Water), [BASE]);
    assert_eq!(c.get(&path(&version, (7, 0, 0))).await.status, 404);
    assert_eq!(
        c.get(&path("w1", (0, 0, 0))).await.code(),
        "unknown_version"
    );

    let w = c.get("/api/v1/world").await.json();
    assert_eq!(w["members"][0]["id"], "east");
    assert_eq!(w["members"][1]["countries"], json!(["KZ"]));
    assert!(w["members"][1]["bytes"].as_u64().unwrap() > 1000);
    assert_eq!(w["base"]["id"], BASE);
    let missing = w["missing"].as_array().unwrap();
    assert!(missing.iter().any(|m| m["id"] == "kyrgyzstan"));
    for (lon, dataset) in [(65, json!("west")), (85, json!("east")), (-30, json!(null))] {
        let r = c.get(&format!("/api/v1/world/at?lat=43&lon={lon}")).await;
        assert_eq!(r.json()["dataset"], dataset);
        assert_eq!(r.json()["country"], json!(null));
    }
    // Not installed, but the overview knows whose land it is.
    let r = c.get("/api/v1/world/at?lat=47&lon=2").await.json();
    assert_eq!(r["dataset"], json!(null));
    assert_eq!(r["country"]["ru"], "Франция");

    // A country goes: another version. Pages of the last one get the tiles
    // of today, and those it had no part in keep their tags.
    let data = s.config.data_dir.clone();
    let west = c.get(&path(&version, inside)).await;
    std::fs::remove_file(data.join("datasets/east/current")).unwrap();
    s.handle.reload().await;
    let list = c.get("/api/v1/datasets").await.json();
    let new = list[1]["version"].as_str().unwrap();
    assert_ne!(new, version);
    let old = c.get(&path(&version, meet)).await;
    assert_eq!(old.header("cache-control"), "no-cache");
    let r = c.get(&path(new, meet)).await;
    assert_eq!((old.status, &old.body), (200, &r.body));
    assert_eq!(names_in(&r.body, Layer::Land), ["west"]);
    assert_eq!(names_in(&r.body, Layer::Water), [BASE]);
    assert_ne!(r.header("etag"), tag);
    let r = c.get(&path(new, inside)).await;
    assert_eq!(r.header("etag"), west.header("etag"));

    // Without the overview there is no world.
    std::fs::remove_file(data.join("datasets").join(BASE).join("current")).unwrap();
    s.handle.reload().await;
    assert_eq!(c.get("/api/v1/world").await.code(), "unknown_dataset");
    let list = c.get("/api/v1/datasets").await.json();
    assert_eq!(list.as_array().unwrap().len(), 1);
}

trait At {
    fn from_point_at(lon: f64, lat: f64, z: u8) -> (u8, u32, u32);
}

impl At for TileId {
    fn from_point_at(lon: f64, lat: f64, z: u8) -> (u8, u32, u32) {
        let p = geocore::mercator::WorldPoint::from_coord(Coord::from_degrees(lon, lat));
        (z, p.x >> (32 - z), p.y >> (32 - z))
    }
}

/// A tile that a country does not have is what its nearest tile above says,
/// whatever the overview shows there: open sea, or empty land.
#[tokio::test(flavor = "multi_thread")]
async fn missing_tiles_are_told_by_those_above() {
    let above = |lon| TileId::from_point_at(lon, 47.0, 5);
    let (wet, coast) = (above(65.0), above(75.0));
    let s = TestServer::with(|d, _| {
        let data = d.join("data");
        let dir = publish_side(&data, &sides()[0], "1", false);
        write_some_tiles(&dir.join("tiles.jgf"), |t| match (t.z, t.x, t.y) {
            t if t == wet => Some(Tile::open_sea()),
            (0..=5, ..) => Some(filled(Class::PARK, "west")),
            _ => None,
        });
        write_manifest(&dir, "west", "1");
        edit(&dir, |v| {
            v["bbox"] = json!([60, 40, 76.9, 50]);
            v["max_zoom"] = json!(6);
        });
        // A third of the west: the rest is too far to be built.
        let far = Side {
            id: "far",
            ..sides()[1].clone()
        };
        let dir = publish_side(&data, &far, "1", false);
        let mut half = filled(Class::OCEAN, "");
        half.layers[0].features[0].parts =
            vec![vec![[-128, -128], [2048, -128], [2048, 4224], [-128, 4224]]];
        write_some_tiles(&dir.join("tiles.jgf"), |t| (t.z <= 5).then(|| half.clone()));
        write_manifest(&dir, "far", "1");
        edit(&dir, |v| {
            v["bbox"] = json!([99, 41, 99.5, 42]);
            v["max_zoom"] = json!(6);
        });
        publish_base(&data);
    })
    .await;
    let mut c = s.client();
    let w = c.get("/api/v1/world").await.json();
    let version = w["version"].as_str().unwrap().to_owned();
    let mut get = async |id: &str, v: &str, lon: f64| {
        let t = TileId::from_point_at(lon, 47.0, 6);
        c.get(&format!("/api/v1/tiles/{id}/{v}/{}/{}/{}", t.0, t.1, t.2))
            .await
    };
    for (id, v) in [("west", "1"), ("world", &version)] {
        let r = get(id, v, 65.0).await;
        assert_eq!(r.status, 200, "{id}");
        assert!(Tile::from_blob(&r.body).unwrap().is_open_sea(), "{id}");
        assert_eq!(TileId::from_point_at(70.0, 47.0, 5), coast);
        assert_eq!(get(id, v, 70.0).await.status, 204, "land without anything");
    }
    // Nobody has looked there: the coast is that of the tile above.
    let r = get("world", &version, 80.0).await;
    let t = Tile::from_blob(&r.body).unwrap();
    let sea = &t.layer(Layer::Water).unwrap().features[0];
    assert!(sea.str("name").is_none(), "not of the overview");
    let area: i64 = sea.parts.iter().map(|r| signed_area(r)).sum();
    assert!(area >= 2 * 4096 * 4096, "{area}");
}

/// Countries at the 180th meridian know each other over it.
#[tokio::test(flavor = "multi_thread")]
async fn over_the_180th_meridian() {
    let town = |id, name, lon| place(id, Class::TOWN, name, lon, -17.0);
    let side = |id: &'static str, limits: Polygon, features| Side {
        id,
        names: json!({"en": id}),
        own: limits.clone(),
        limits,
        features,
        ..sides()[0].clone()
    };
    let s = TestServer::with(|d, _| {
        let data = d.join("data");
        let fiji = side(
            "fiji",
            square(177.0, -20.0, 180.0, -15.0),
            vec![town(1, "Somosomo", 179.9)],
        );
        let tonga = side(
            "tonga",
            square(-180.0, -20.0, -173.0, -15.0),
            vec![town(2, "Nuku'alofa", -175.0)],
        );
        publish_side(&data, &fiji, "1", false);
        let dir = publish_side(&data, &tonga, "1", false);
        // As if it had an island on the other side.
        let file = dir.join("territory.json");
        let mut t = Territory::from_json(&std::fs::read_to_string(&file).unwrap()).unwrap();
        t.limits.push(square(170.0, -20.0, 171.0, -19.0));
        std::fs::write(&file, t.to_json().unwrap()).unwrap();
        write_manifest(&dir, "tonga", "1");
        edit(&dir, |v| {
            v["bbox"] = json!([-180, -20, 180, -15]);
            v["max_zoom"] = json!(6);
        });
        publish_base(&data);
    })
    .await;
    let mut c = s.client();
    let r = c
        .get("/api/v1/reverse?dataset=world&kind=settlement&lat=-17&lon=-179.9")
        .await
        .json();
    assert_eq!(r["hits"][0]["dataset"], "fiji", "{r}");
    let w = c.get("/api/v1/world").await.json();
    assert_eq!(
        w["members"][1]["frame"],
        json!([170.0, -20.0, 187.0, -15.0])
    );
    assert!(w["members"][0].get("frame").is_none());
    for lon in ["180", "-180"] {
        let r = c
            .get(&format!("/api/v1/world/at?lat=-17&lon={lon}"))
            .await
            .json();
        assert!(r["dataset"].is_string(), "{lon}: {r}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn search_in_all_countries() {
    let s = server(false).await;
    let mut c = s.client();
    let mut find = async |q: &str| {
        let q = q.replace(' ', "%20");
        let r = c
            .get(&format!(
                "/api/v1/search?dataset=world&lat=43.25&lon=76.0&q={q}"
            ))
            .await;
        assert_eq!(r.status, 200, "{r:?}");
        r.json()["hits"].as_array().unwrap().clone()
    };
    // A town far away, although a cafe here has its name.
    let hits = find("Бишкек").await;
    let city = hits.iter().find(|h| h["class"] == "city").unwrap();
    assert_eq!(
        (&city["dataset"], &city["id"]),
        (&json!("east"), &json!("n4"))
    );
    assert!(hits.iter().any(|h| h["id"] == "n2"), "{hits:?}");
    // Only the overview knows it.
    let hits = find("Париж").await;
    assert_eq!(
        (&hits[0]["dataset"], &hits[0]["id"]),
        (&json!(BASE), &json!("n11"))
    );
    // What nobody near knows is found in the others.
    let hits = find("Чайхана Манас").await;
    assert_eq!(hits[0]["dataset"], "east");
    // The strip both have.
    let hits = find("Пограничное").await;
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0]["dataset"], "east");
    let hits = find("43.25, 85.1").await;
    assert_eq!(
        (&hits[0]["id"], &hits[0]["dataset"]),
        (&json!("o0"), &json!("east"))
    );
    // The other order of the numbers is where a country is.
    let hits = find("76.95, 43.25").await;
    assert_eq!(hits[0]["position"], json!([76.95, 43.25]));

    let r = c
        .get("/api/v1/reverse?dataset=world&lat=43.25&lon=85.1")
        .await
        .json();
    assert_eq!(
        (&r["hits"][0]["id"], &r["hits"][0]["dataset"]),
        (&json!("n5"), &json!("east"))
    );

    // The nearest town is that of the country it is in, whoever is asked
    // first; where no country is, the overview knows.
    for (lon, lat, dataset, id) in [
        (85.1, 43.25, "east", "n4"),
        (70.0, 43.25, "west", "n1"),
        (82.0, 43.25, "east", "n4"),
        (91.0, 43.25, "east", "n4"),
        (3.0, 48.0, BASE, "n11"),
    ] {
        let r = c
            .get(&format!(
                "/api/v1/reverse?dataset=world&kind=settlement&lat={lat}&lon={lon}"
            ))
            .await
            .json();
        let hit = &r["hits"][0];
        assert_eq!(
            (&hit["dataset"], &hit["id"]),
            (&json!(dataset), &json!(id)),
            "{lon} {lat}: {r}"
        );
    }

    let card = c
        .get("/api/v1/features/world/n5?lat=43.25&lon=85.1")
        .await
        .json();
    assert_eq!(
        (&card["dataset"], &card["class"]),
        (&json!("east"), &json!("cafe"))
    );
    let card = c.get("/api/v1/features/world/n1").await.json();
    assert_eq!(card["dataset"], "west");
    assert_eq!(c.get("/api/v1/features/world/n999").await.status, 404);
}

/// On a new server nobody has asked for anything yet, and there is no directory for the indexes.
#[tokio::test(flavor = "multi_thread")]
async fn overviews_on_a_new_server() {
    let s = server(false).await;
    let made = || {
        let files = std::fs::read_dir(s.config.state_dir.join("index"));
        let names = files.into_iter().flatten().flatten().map(|f| f.file_name());
        names
            .filter(|n| n.to_string_lossy().ends_with(".far.idx"))
            .count()
    };
    let end = std::time::Instant::now() + Duration::from_secs(20);
    while made() < 2 {
        assert!(std::time::Instant::now() < end, "no overviews");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn layers_of_all_countries() {
    let s = server(false).await;
    let mut c = s.client();
    let marks = "/api/v1/catalog/objects?dataset=world&layers=food&bbox=60,42,89,44&zoom=17";
    let r = loop {
        let r = c.get(marks).await;
        if r.status != 503 {
            break r;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert_eq!(r.status, 200, "{r:?}");
    let food = &r.json()["layers"]["food"];
    // Three cafes; the one both countries have is counted once.
    assert_eq!(food["total"], 3, "{food}");
    assert_eq!(food["marks"].as_array().unwrap().len(), 3);
    // From afar the cafes of both countries are one group with one count.
    let far = marks.replace("zoom=17", "zoom=0&among=12");
    let r = c.get(&far).await.json();
    let far = r["layers"]["food"]["marks"].as_array().unwrap();
    assert_eq!((far.len(), &far[0]["n"]), (1, &json!(3)), "{far:?}");
    assert_eq!(far[0]["by"], json!({"cafe": 3}));
    // The same group in a window that touches only one of the countries.
    let west = marks.replace("60,42,89,44", "60,42,70,44");
    let west = west.replace("zoom=17", "zoom=0&among=12");
    let r = c.get(&west).await.json();
    assert_eq!(r["layers"]["food"]["marks"][0]["n"], 3, "{r}");
    // Both countries get an overview, and nothing changes with them.
    let made = || {
        let files = std::fs::read_dir(s.config.state_dir.join("index")).unwrap();
        files
            .filter(|f| {
                let f = f.as_ref().unwrap().path();
                f.to_string_lossy().ends_with(".far.idx")
            })
            .count()
    };
    let end = std::time::Instant::now() + Duration::from_secs(20);
    while made() < 2 {
        assert!(std::time::Instant::now() < end, "no overviews");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let far = marks.replace("zoom=17", "zoom=0&among=12");
    let r = c.get(&far).await.json();
    assert!(r.get("partial").is_none(), "{r}");
    let far = r["layers"]["food"]["marks"].as_array().unwrap();
    assert_eq!((far.len(), &far[0]["n"]), (1, &json!(3)), "{far:?}");
    assert_eq!(far[0]["by"], json!({"cafe": 3}));
    // A lone object still has its name and opens its card.
    let near = c.get(&marks.replace("zoom=17", "zoom=6&among=1")).await;
    let near = near.json();
    let near = near["layers"]["food"]["marks"].as_array().unwrap().clone();
    let all: u64 = near.iter().map(|m| m["n"].as_u64().unwrap()).sum();
    assert_eq!(all, 3, "{near:?}");
    for m in near.iter().filter(|m| m["n"] == 1) {
        assert!(m["id"].is_string() && m["name"].is_string(), "{m}");
        assert_eq!(m["category"], "cafe", "{m}");
    }
    assert!(near.iter().any(|m| m["n"] == 1), "{near:?}");
    let l = c.get("/api/v1/catalog?dataset=world").await.json();
    let layers = l["layers"].as_array().unwrap();
    let food = layers.iter().filter(|l| l["id"] == "food");
    assert_eq!(food.count(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn routes_over_a_border() {
    for checkpoint in [false, true] {
        let s = server(checkpoint).await;
        let mut c = s.client();
        let at = |x: f64| Map::default().position(x, 0.0);
        let body = |points: Value| json!({"profile": "car", "points": points, "lang": "ru"});
        let route = "/api/v1/route?dataset=world";
        let r = c.post(route, body(json!([at(0.0), at(6000.0)]))).await;
        assert_eq!(r.status, 200, "{r:?}");
        let r = r.json();
        let one = &r["routes"][0];
        let metres = one["distance"].as_f64().unwrap();
        assert!((metres - 6000.0).abs() < 10.0, "{metres}");
        let line = one["geometry"].as_array().unwrap();
        let steps = one["legs"][0]["steps"].as_array().unwrap();
        let kinds: Vec<_> = steps
            .iter()
            .map(|s| s["maneuver"].as_str().unwrap())
            .collect();
        assert_eq!(kinds, ["depart", "continue", "arrive"]);
        assert_eq!(
            steps[1]["instruction"],
            "Пересеките границу: Запад → Восток"
        );
        let border = steps[1]["geometry_index"].as_u64().unwrap() as usize;
        assert_eq!(line[border], steps[1]["position"]);
        assert_eq!(steps[2]["geometry_index"], line.len() - 1);
        let parts: f64 = steps.iter().map(|s| s["distance"].as_f64().unwrap()).sum();
        assert!((parts - metres).abs() < 1.0);
        let crossing = &r["crossings"][0];
        assert_eq!(
            (&crossing["from"], &crossing["to"]),
            (&json!("west"), &json!("east"))
        );
        assert_eq!(crossing["checkpoint"], checkpoint);
        assert_eq!(r["waypoints"].as_array().unwrap().len(), 2);

        // There and back, with a stop.
        let r = c
            .post(route, body(json!([at(0.0), at(4000.0), at(-1000.0)])))
            .await
            .json();
        assert_eq!(r["routes"][0]["legs"].as_array().unwrap().len(), 2);
        assert_eq!(r["crossings"].as_array().unwrap().len(), 2);
        assert_eq!(r["crossings"][1]["leg"], 1);
        assert_eq!(r["waypoints"].as_array().unwrap().len(), 3);

        // Inside a country nothing is different.
        let points = json!([at(-3000.0), at(500.0)]);
        let a = c.post(route, body(points.clone())).await.json();
        let b = c
            .post("/api/v1/route?dataset=west", body(points))
            .await
            .json();
        assert_eq!(a, b);

        // Times between many places over the same border; what is at sea or
        // in a country without roads has none.
        let points = json!([at(0.0), at(4000.0), at(-1000.0), [2.35, 48.85]]);
        let ask = json!({"profile": "car", "points": points});
        let r = c.post("/api/v1/matrix?dataset=world", ask).await;
        assert_eq!(r.status, 200, "{r:?}");
        let r = r.json();
        let metres = |a: usize, b: usize| r["distances"][a][b].as_f64().unwrap();
        for (a, b, d) in [(0, 1, 4000.0), (1, 2, 5000.0), (2, 0, 1000.0), (1, 1, 0.0)] {
            assert!((metres(a, b) - d).abs() < 10.0, "{a} {b} {r}");
        }
        assert_eq!(r["durations"][0][3], Value::Null);
        assert_eq!(r["waypoints"][3], Value::Null);
        assert_eq!(r["durations"][3], json!([null, null, null, null]));

        // What can be reached goes on behind the border too.
        // A checkpoint alone takes ten minutes.
        let ask = |x: f64| json!({"profile": "car", "point": at(x), "minutes": [1, 20]});
        let r = c.post("/api/v1/reach?dataset=world", ask(0.0)).await;
        assert_eq!(r.status, 200, "{r:?}");
        let r = r.json();
        assert_eq!(r["datasets"], json!(["west", "east"]));
        let east = |n: usize| {
            let all = r["zones"][n]["geometry"]["coordinates"].to_string();
            let numbers = all
                .split(|c: char| "[],".contains(c))
                .filter(|s| !s.is_empty());
            let lon = numbers.step_by(2).map(|v| v.parse::<f64>().unwrap());
            lon.fold(f64::MIN, f64::max)
        };
        assert!(east(0) < at(2000.0)[0] && east(1) > at(5000.0)[0], "{r}");
        let r = c.post("/api/v1/reach?dataset=west", ask(0.0)).await.json();
        assert_eq!(r["datasets"], json!(["west"]));
        let mut sea = ask(0.0);
        sea["point"] = json!([2.35, 48.85]);
        let r = c.post("/api/v1/reach?dataset=world", sea).await;
        assert_eq!((r.status, r.code().as_str()), (404, "no_routing_data"));
        let mut long = ask(0.0);
        long["minutes"] = json!([121]);
        let r = c.post("/api/v1/reach?dataset=world", long).await;
        assert_eq!((r.status, r.code().as_str()), (400, "bad_minutes"));

        let r = c.post(route, body(json!([at(0.0), [2.35, 48.85]]))).await;
        assert_eq!((r.status, r.code().as_str()), (404, "no_routing_data"));
        let r = c.post(route, body(json!([at(0.0), [89.0, 49.0]]))).await;
        assert_eq!((r.status, r.code().as_str()), (404, "point_too_far"));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn countries_without_a_common_road() {
    let s = TestServer::with(|d, _| {
        let data = d.join("data");
        let mut all = sides();
        // The roads end a kilometre before the border and begin one after it.
        (all[0].to, all[1].from) = (BORDER - 1000.0, BORDER + 1000.0);
        for side in &all {
            publish_side(&data, side, "1", false);
        }
        publish_base(&data);
    })
    .await;
    let at = |x: f64| Map::default().position(x, 0.0);
    let mut c = s.client();
    for (lang, word) in [("ru", "границу"), ("kk", "Шекара"), ("en", "border")] {
        let body = json!({"profile": "car", "points": [at(0.0), at(6000.0)], "lang": lang});
        let r = c.post("/api/v1/route?dataset=world", body).await;
        assert_eq!((r.status, r.code().as_str()), (404, "no_border_route"));
        let text = r.json()["error"]["message"].to_string();
        assert!(text.contains(word), "{text}");
    }
}

/// A start reads files that were checked before only when they have changed.
#[tokio::test(flavor = "multi_thread")]
async fn checked_files_are_not_read_again() {
    let s = server(false).await;
    let state = s.config.state_dir.join("checked.json");
    let read = || -> Value { serde_json::from_slice(&std::fs::read(&state).unwrap()).unwrap() };
    let before = read();
    assert_eq!(before.as_object().unwrap().len(), 4 + 2 * 5);
    let TestServer {
        dir,
        config,
        handle,
    } = s;
    handle.shutdown().await;
    // Damage that leaves the length: found because the times differ.
    let file = config.data_dir.join("datasets/east/1/tiles.jgf");
    let mut b = std::fs::read(&file).unwrap();
    let middle = b.len() / 2;
    b[middle] ^= 1;
    std::fs::write(&file, b).unwrap();
    let handle = start(config.clone()).await.unwrap();
    handle.reload().await;
    let mut c = Client::new(handle.addr());
    let list = c.get("/api/v1/datasets").await.json();
    let east = list.as_array().unwrap().iter().find(|d| d["id"] == "east");
    let capabilities = east.unwrap()["capabilities"].to_string();
    assert!(!capabilities.contains("tiles"), "{capabilities}");
    let after = read();
    assert_eq!(after["west/1/tiles.jgf"], before["west/1/tiles.jgf"]);
    assert!(after.get("east/1/tiles.jgf").is_none());
    handle.shutdown().await;
    drop(dir);
}

/// A cafe called after a city is not a reason to stop looking: the others
/// say in advance that they know something greater, from wherever one asks.
#[tokio::test(flavor = "multi_thread")]
async fn search_goes_on_where_the_words_are_known() {
    let s = TestServer::with(|d, _| {
        let data = d.join("data");
        let [mut west, mut east] = sides();
        // The first in the order of the alphabet is `east`.
        let cafe = place(21, Class::CAFE, "Самарканд", 85.2, 43.3);
        east.features.push(cafe);
        west.features
            .push(place(22, Class::CITY, "Самарканд", 66.9, 43.3));
        for s in [west, east] {
            publish_side(&data, &s, "1", false);
        }
        publish_base(&data);
    })
    .await;
    let mut c = s.client();
    let q = "%D0%A1%D0%B0%D0%BC%D0%B0%D1%80%D0%BA%D0%B0%D0%BD%D0%B4";
    for at in ["", "&lat=43.3&lon=85.2"] {
        let r = c
            .get(&format!("/api/v1/search?dataset=world&q={q}{at}"))
            .await
            .json();
        let hits = r["hits"].as_array().unwrap();
        let found = |id: &str| hits.iter().any(|h| h["id"] == id);
        assert!(found("n22"), "{at}: {r}");
        // The cafe matters to somebody beside it.
        assert!(at.is_empty() || found("n21"), "{r}");
        assert!(r.get("partial").is_none(), "{r}");
        if at.is_empty() {
            assert_eq!(hits[0]["dataset"], "west", "{r}");
        }
    }
    // One country alone answers for itself.
    let r = c
        .get(&format!("/api/v1/search?dataset=east&q={q}"))
        .await
        .json();
    assert_eq!(r["hits"][0]["id"], "n21");
    // With a mistake nobody knows the word, and everybody is asked.
    let q = q.replacen("%D0%BC", "%D0%BD", 1);
    let r = c
        .get(&format!("/api/v1/search?dataset=world&q={q}"))
        .await
        .json();
    assert!(r["hits"].to_string().contains("n22"), "{r}");
}

/// Like `publish_side`, with roads of its own.
fn publish_net(data: &Path, s: &Side, map: &Map) {
    let dir = publish_side(data, s, "1", false);
    let before = std::fs::read(dir.join("manifest.json")).unwrap();
    let old: Value = serde_json::from_slice(&before).unwrap();
    std::fs::write(dir.join("roads.pbf"), map.pbf()).unwrap();
    let (pbf, graph) = (dir.join("roads.pbf"), dir.join("graph.jgf"));
    routing::build(&pbf, None, &graph, "{}", &|_, _| ()).unwrap();
    write_manifest(&dir, s.id, "1");
    edit(&dir, |v| {
        for k in ["names", "bbox", "max_zoom"] {
            v[k] = old[k].clone();
        }
    });
}

async fn two_nets(codes: [&'static str; 2], nets: [Map; 2]) -> TestServer {
    TestServer::with(|d, _| {
        let data = d.join("data");
        for ((mut side, code), net) in sides().into_iter().zip(codes).zip(&nets) {
            side.code = code;
            publish_net(&data, &side, net);
        }
        publish_base(&data);
    })
    .await
}

async fn ask(s: &TestServer, profile: &str, points: [[f64; 2]; 2]) -> Value {
    let mut c = s.client();
    let body = json!({"profile": profile, "points": points, "lang": "en"});
    let r = c.post("/api/v1/route?dataset=world", body).await;
    assert_eq!(r.status, 200, "{r:?}");
    r.json()
}

/// A straight street over the border, and 8 km aside a road with a
/// checkpoint. Both countries have both roads for a kilometre more.
fn street_and_post() -> [Map; 2] {
    let (mut west, mut east) = (Map::default(), Map::default());
    for (map, from, to, end) in [(&mut west, 0, 6, 0), (&mut east, 2, 8, 8)] {
        for (row, y) in [(100, 0.0), (200, 8000.0)] {
            let refs: Vec<i64> = (from..=to).map(|i| row + i).collect();
            for i in from..=to {
                let post = row == 200 && i == 5;
                let tags = if post { "barrier=border~control" } else { "" };
                map.node(row + i, 500.0 * i as f64, y, tags);
            }
            map.way(row, &refs, "highway=unclassified");
        }
        map.way(300, &[100 + end, 200 + end], "highway=primary");
    }
    [west, east]
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guarded_border_is_passed_at_a_checkpoint_only() {
    let at = |x: f64| Map::default().position(x, 0.0);
    for (codes, metres, checkpoint) in [
        (["KZ", "KG"], 20_000.0, true),
        // Next to each other in the list, but not both in it.
        (["FR", "GB"], 20_000.0, true),
        // Posts of the past between France and Spain say nothing.
        (["FR", "ES"], 4000.0, false),
        (["GB", "IE"], 4000.0, false),
    ] {
        let s = two_nets(codes, street_and_post()).await;
        for profile in ["car", "truck", "bicycle", "foot"] {
            for points in [[at(0.0), at(4000.0)], [at(4000.0), at(0.0)]] {
                let r = ask(&s, profile, points).await;
                let d = r["routes"][0]["distance"].as_f64().unwrap();
                assert!((d - metres).abs() < 50.0, "{codes:?} {profile}: {d}");
                let all = r["crossings"].as_array().unwrap();
                assert_eq!(all.len(), 1, "{codes:?} {profile}");
                assert_eq!(all[0]["checkpoint"], checkpoint, "{codes:?} {profile}");
            }
        }
    }
}

/// The best road is far from the straight line, along which there are many
/// that are worse.
#[tokio::test(flavor = "multi_thread")]
async fn the_best_road_over_a_border_need_not_be_the_nearest() {
    let nets = [(-40_000.0, 3000.0), (1000.0, 44_000.0)].map(|(from, to)| {
        let mut map = Map::default();
        let west = from < 0.0;
        let end = if west { from } else { to };
        map.node(1, end, 0.0, "");
        for k in -6..=6 {
            let (a, b) = (100 + k, 200 + k);
            map.node(a, from, 700.0 * k as f64 + 1.0, "");
            map.node(b, to, 700.0 * k as f64 + 1.0, "");
            map.way(100 + k, &[a, b], "highway=unclassified");
            let own = if west { a } else { b };
            map.way(200 + k, &[1, own], "highway=unclassified");
        }
        map.node(2, from, 9000.0, "");
        map.node(3, to, 9000.0, "");
        map.way(1, &[2, 3], "highway=trunk");
        map.way(2, &[1, if west { 2 } else { 3 }], "highway=primary");
        map
    });
    let s = two_nets(["KZ", "KG"], nets).await;
    let at = |x: f64| Map::default().position(x, 0.0);
    for points in [[at(-40_000.0), at(44_000.0)], [at(44_000.0), at(-40_000.0)]] {
        let r = ask(&s, "car", points).await;
        let d = r["routes"][0]["distance"].as_f64().unwrap();
        assert!((d - 102_000.0).abs() < 200.0, "{d}");
    }
}

/// Borders are looked through once: what was found is used after a start,
/// and found again if the file is damaged.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_known_of_borders_is_kept() {
    let s = server(true).await;
    let at = |x: f64| Map::default().position(x, 0.0);
    let points = [at(0.0), at(6000.0)];
    let first = ask(&s, "car", points).await;
    let dir = s.config.state_dir.join("borders");
    let files = || -> Vec<PathBuf> {
        let all = std::fs::read_dir(&dir).into_iter().flatten().flatten();
        let mut all: Vec<_> = all.map(|f| f.path()).collect();
        all.sort();
        all
    };
    let before = files();
    assert_eq!(before.len(), 2);
    let times = || -> Vec<_> {
        let time = |f: &PathBuf| std::fs::metadata(f).unwrap().modified().unwrap();
        files().iter().map(time).collect()
    };
    let old = times();
    let TestServer {
        dir: temp,
        config,
        handle,
    } = s;
    handle.shutdown().await;
    let mut b = std::fs::read(&before[0]).unwrap();
    let middle = b.len() / 2;
    b[middle] ^= 1;
    std::fs::write(&before[0], &b).unwrap();
    let handle = start(config.clone()).await.unwrap();
    handle.reload().await;
    let s = TestServer {
        dir: temp,
        config,
        handle,
    };
    assert_eq!(ask(&s, "car", points).await, first);
    assert_eq!(files(), before);
    assert_ne!(std::fs::read(&before[0]).unwrap(), b, "written again");
    assert_eq!(times()[1], old[1], "read and not written");
}

/// Two roads over a border 8 km from each other. The post is on the first
/// one, 6.5 km behind the border.
#[tokio::test(flavor = "multi_thread")]
async fn the_post_of_a_large_road_may_be_far_from_the_border() {
    for (class, metres) in [("trunk", 12_000.0), ("unclassified", 28_000.0)] {
        let nets = [(0, 6, 0), (2, 24, 24)].map(|(from, to, end)| {
            let mut map = Map::default();
            for (row, y) in [(100, 0.0), (200, 8000.0)] {
                let refs: Vec<i64> = (from..=to).map(|i| row + i).collect();
                for i in from..=to {
                    let post = if row == 100 { i == 17 } else { i == 5 };
                    let tags = if post { "barrier=border~control" } else { "" };
                    map.node(row + i, 500.0 * i as f64, y, tags);
                }
                let own = if row == 100 { class } else { "unclassified" };
                map.way(row, &refs, &format!("highway={own}"));
            }
            map.way(300, &[100 + end, 200 + end], "highway=primary");
            map
        });
        let s = two_nets(["KZ", "KG"], nets).await;
        let at = |x: f64| Map::default().position(x, 0.0);
        for points in [[at(0.0), at(12_000.0)], [at(12_000.0), at(0.0)]] {
            let r = ask(&s, "car", points).await;
            let d = r["routes"][0]["distance"].as_f64().unwrap();
            assert!((d - metres).abs() < 50.0, "{class}: {d}");
            assert_eq!(r["crossings"][0]["checkpoint"], true);
        }
    }
}

/// Between the ends only a small road leads over the border: the large one,
/// near which it is not looked at, goes nowhere.
#[tokio::test(flavor = "multi_thread")]
async fn a_small_road_is_found_when_no_other_leads_there() {
    let nets = [(-80_000.0, 3000.0), (1000.0, 84_000.0)].map(|(from, to)| {
        let mut map = Map::default();
        for (n, x, y) in [
            (1, from, 0.0),
            (2, to, 0.0),
            (3, -3000.0, 5000.0),
            (4, 7000.0, 5000.0),
        ] {
            map.node(n, x, y, "");
        }
        map.way(1, &[1, 2], "highway=unclassified");
        map.way(2, &[3, 4], "highway=trunk");
        map
    });
    let s = two_nets(["KZ", "KG"], nets).await;
    let at = |x: f64| Map::default().position(x, 0.0);
    let r = ask(&s, "car", [at(-80_000.0), at(84_000.0)]).await;
    let d = r["routes"][0]["distance"].as_f64().unwrap();
    assert!((d - 164_000.0).abs() < 500.0, "{d}");

    let mut c = s.client();
    let points = [at(0.0), [2.35, 48.85]];
    let body = json!({"profile": "car", "points": points, "lang": "en"});
    let r = c.post("/api/v1/route?dataset=world", body).await;
    let text = r.json()["error"]["message"].to_string();
    assert!(
        text.contains("point 2") && text.contains("at sea"),
        "{text}"
    );
}

/// Long searches hold every thread of theirs, and "what is here" answers.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_here_does_not_wait_behind_searches() {
    let s = server(true).await;
    let app = s.handle.app.clone();
    let (release, gate) = std::sync::mpsc::channel::<()>();
    let gate = std::sync::Arc::new(std::sync::Mutex::new(gate));
    for _ in 0..s.config.limits.search_threads {
        let (app, gate) = (app.clone(), gate.clone());
        tokio::spawn(async move {
            let wait = move || drop(gate.lock().map(|g| g.recv()));
            let _ = app.search_pool.run(wait).await;
        });
    }
    let mut c = s.client();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(4);
    for at in ["lat=43.25&lon=70", "lat=43.25&lon=70&kind=settlement"] {
        let path = format!("/api/v1/reverse?{at}&dataset=");
        for dataset in ["world", "west"] {
            assert_eq!(c.get(&format!("{path}{dataset}")).await.status, 200);
        }
    }
    assert!(std::time::Instant::now() < end);
    drop(release);
}

/// The same height everywhere, on the zooms 0 to `max_zoom`.
fn write_level(path: &Path, height: f32, max_zoom: u8, bbox: Value) {
    use geoformat::raster::{HeightTile, SAMPLES};
    let tile = HeightTile::new(vec![height; SAMPLES * SAMPLES]).unwrap();
    let blob = tile.encode(30, 3).unwrap();
    write_heights(path, max_zoom, bbox, |_| Some(blob.clone()));
}

fn write_heights(path: &Path, max_zoom: u8, bbox: Value, f: impl Fn(TileId) -> Option<Vec<u8>>) {
    use geoformat::raster::BLOBS;
    let mut w = ContainerWriter::create(path, FileKind::Raster).unwrap();
    let meta = json!({"max_zoom": max_zoom, "bbox": bbox}).to_string();
    w.section(*b"META", meta.as_bytes()).unwrap();
    let mut keys = Vec::new();
    for z in 0..=max_zoom {
        for (x, y) in (0..1u32 << z).flat_map(|x| (0..1u32 << z).map(move |y| (x, y))) {
            let t = TileId { z, x, y };
            keys.extend(f(t).map(|blob| (t.key(), blob)));
        }
    }
    keys.sort_unstable();
    let mut b = w.blobs(BLOBS).unwrap();
    keys.iter().for_each(|(k, blob)| b.push(*k, blob).unwrap());
    b.finish().unwrap();
    w.finish().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn heights_of_the_overview_lie_under_those_of_countries() {
    use geoformat::raster::{HeightTile, SAMPLES};
    let at = |lon, lat, z| {
        let p = geocore::WorldPoint::from_coord(Coord::from_degrees(lon, lat));
        let t = TileId::containing(p, z);
        (t.z, t.x, t.y)
    };
    let s = TestServer::with(|d, _| {
        let data = d.join("data");
        for side in sides() {
            let dir = publish_side(&data, &side, "1", false);
            if side.id == "west" {
                let sources = |dir: &Path| -> Value {
                    let m = std::fs::read(dir.join("manifest.json")).unwrap();
                    serde_json::from_slice(&m).unwrap()
                };
                let before = sources(&dir);
                write_level(&dir.join("terrain.jgf"), 500.0, 4, json!([60, 40, 77, 50]));
                write_manifest(&dir, side.id, "1");
                edit(&dir, |v| {
                    for k in ["names", "bbox", "max_zoom"] {
                        v[k] = before[k].clone();
                    }
                });
            }
        }
        publish_base(&data);
        let base = data.join("datasets").join(BASE).join("1");
        let m = std::fs::read(base.join("manifest.json")).unwrap();
        let before: Value = serde_json::from_slice(&m).unwrap();
        write_level(&base.join("terrain.jgf"), 100.0, 3, json!([-180, -90, 180, 90]));
        write_manifest(&base, BASE, "1");
        edit(&base, |v| {
            for k in ["names", "bbox", "max_zoom", "sources"] {
                v[k] = before[k].clone();
            }
            let etopo = json!({"id": "etopo", "version": "2022.1", "license": "CC0-1.0",
                "attribution": "NOAA NCEI, ETOPO 2022", "url": "https://doi.org/10.25921/fd45-gt74"});
            v["sources"].as_array_mut().unwrap().push(etopo);
        });
    })
    .await;
    let mut c = s.client();
    let list = c.get("/api/v1/datasets").await.json();
    let world = list.as_array().unwrap().iter().find(|d| d["id"] == "world");
    let world = world.unwrap();
    let whole = json!({"max_zoom": 4, "bbox": [-180.0, -90.0, 180.0, 90.0]});
    assert_eq!(world["terrain"], whole);
    let credits = world["attribution"].to_string();
    assert!(credits.contains("ETOPO"), "{credits}");
    let version = world["version"].as_str().unwrap().to_owned();
    let url = |(z, x, y): (u8, u32, u32)| format!("/api/v1/terrain/world/{version}/{z}/{x}/{y}");
    let heights = |r: &[u8]| {
        let t = HeightTile::decode(r).unwrap();
        let first = t.heights()[0];
        assert!(t.heights().iter().all(|h| (h - first).abs() < 0.2));
        first.round() as i32
    };
    // Paris: only the overview, and only as deep as that goes.
    let paris = at(2.35, 48.85, 3);
    let r = c.get(&url(paris)).await;
    assert_eq!((r.status, heights(&r.body)), (200, 100));
    let deep = at(2.35, 48.85, 4);
    assert_eq!(c.get(&url(deep)).await.status, 204);
    // A tile with both countries, of which one has heights of its own.
    for z in [3, 4] {
        let r = c.get(&url(at(70.0, 45.0, z))).await;
        assert_eq!((r.status, heights(&r.body)), (200, 500), "{z}");
    }
    // The other country has the overview.
    let east = at(100.0, 45.0, 3);
    assert_eq!(heights(&c.get(&url(east)).await.body), 100);
    // Heights of a place are never those of a square of two kilometres.
    let ask = json!({"points": [[65.0, 45.0], [2.35, 48.85]]});
    let r = c.post("/api/v1/elevation?dataset=world", ask).await.json();
    assert_eq!(r["heights"][1], Value::Null);
    assert_eq!(r["heights"][0].as_f64().unwrap().round(), 500.0);
    assert_eq!(SAMPLES, 257);
}

/// Puts heights into a dataset that is there; the rest of it stays.
fn add_heights(dir: &Path, id: &str, write: impl FnOnce(&Path)) {
    let m = std::fs::read(dir.join("manifest.json")).unwrap();
    let before: Value = serde_json::from_slice(&m).unwrap();
    write(&dir.join("terrain.jgf"));
    write_manifest(dir, id, "1");
    edit(dir, |v| {
        for k in ["names", "bbox", "max_zoom", "sources"] {
            v[k] = before[k].clone();
        }
    });
}

/// Beyond the border of a country with deeper heights than the overview the
/// ground must not end.
#[tokio::test(flavor = "multi_thread")]
async fn heights_go_on_over_a_border() {
    use geoformat::raster::{HeightTile, SAMPLES};
    let t = {
        let p = geocore::WorldPoint::from_coord(Coord::from_degrees(70.0, 45.0));
        TileId::containing(p, 4)
    };
    let s = TestServer::with(|d, _| {
        let data = d.join("data");
        for side in sides() {
            let dir = publish_side(&data, &side, "1", false);
            if side.id == "west" {
                // The west half of a tile that goes over the border.
                let half = |i: usize| if i % SAMPLES <= 128 { 500.0 } else { f32::NAN };
                let half = HeightTile::new((0..SAMPLES * SAMPLES).map(half).collect());
                let half = half.unwrap().encode(30, 3).unwrap();
                add_heights(&dir, side.id, |f| {
                    write_heights(f, 4, json!([60, 40, 77, 50]), |_| Some(half.clone()));
                });
            }
        }
        publish_base(&data);
        add_heights(&data.join("datasets").join(BASE).join("1"), BASE, |f| {
            write_level(f, 100.0, 3, json!([-180, -90, 180, 90]));
        });
    })
    .await;
    let mut c = s.client();
    let list = c.get("/api/v1/datasets").await.json();
    let world = list.as_array().unwrap().iter().find(|d| d["id"] == "world");
    let version = world.unwrap()["version"].as_str().unwrap();
    let url = format!("/api/v1/terrain/world/{version}/{}/{}/{}", t.z, t.x, t.y);
    let got = HeightTile::decode(&c.get(&url).await.body).unwrap();
    for (i, h) in got.heights().iter().enumerate() {
        let want = if i % SAMPLES <= 128 { 500.0 } else { 100.0 };
        assert!((h - want).abs() < 0.2, "{i}: {h}");
    }
}

/// An overview with detailed heights answers for countries without their own.
#[tokio::test(flavor = "multi_thread")]
async fn a_detailed_overview_tells_heights() {
    use geoformat::raster::{HeightTile, SAMPLES};
    let s = TestServer::with(|d, _| {
        let data = d.join("data");
        for side in sides() {
            publish_side(&data, &side, "1", false);
        }
        publish_base(&data);
        let tile = HeightTile::new(vec![250.0; SAMPLES * SAMPLES]).unwrap();
        let blob = tile.encode(30, 3).unwrap();
        let p = geocore::WorldPoint::from_coord(Coord::from_degrees(65.0, 45.0));
        add_heights(&data.join("datasets").join(BASE).join("1"), BASE, |f| {
            write_heights(f, 10, json!([-180, -90, 180, 90]), |t| {
                (t == TileId::containing(p, t.z)).then(|| blob.clone())
            });
        });
    })
    .await;
    let mut c = s.client();
    let ask = json!({"points": [[65.0, 45.0], [2.35, 48.85]]});
    let r = c.post("/api/v1/elevation?dataset=world", ask).await.json();
    assert!((r["heights"][0].as_f64().unwrap() - 250.0).abs() < 0.2);
    assert_eq!(r["heights"][1], Value::Null);
}

/// To find what a large tile is made of takes seconds, so the next start of
/// the server must know it.
#[tokio::test]
async fn what_tiles_are_made_of_is_kept() {
    use crate::world::World;
    use crate::world::tiles::{Kind, Source, TileCache};
    let s = server(true).await;
    let world = s.handle.app.catalog.world().unwrap();
    let (again, damaged) = {
        let new = || {
            World::new(
                world.base.clone(),
                world.members.clone(),
                s.dir.path().join("b"),
            )
        };
        (new(), new())
    };
    let dir = s.dir.path().join("kept");
    let t = |z, x, y| TileId { z, x, y };
    let all = [t(0, 0, 0), t(2, 2, 1), t(4, 11, 5), t(4, 0, 0)];
    let told = |w: &World, t, kind| match w.known_source(t, kind)? {
        Source::Own(d) => Some(d.manifest.id.clone()),
        Source::Made(m) => Some(m.etag()),
        Source::Nothing => Some("nothing".into()),
    };
    let same = |w: &World| {
        for (t, kind) in all
            .iter()
            .flat_map(|t| [(*t, Kind::Map), (*t, Kind::Terrain)])
        {
            assert!(told(w, t, kind).is_some(), "{t:?} {kind:?}");
            assert_eq!(told(w, t, kind), told(&world, t, kind), "{t:?} {kind:?}");
        }
    };
    world.prepare(&TileCache::new(dir.clone()), || false);
    // Stops at once after it has read what is there.
    again.prepare(&TileCache::new(dir.clone()), || true);
    same(&again);
    let file = dir.join(format!("{}.known", world.version));
    let mut raw = std::fs::read(&file).unwrap();
    *raw.last_mut().unwrap() ^= 1;
    std::fs::write(&file, raw).unwrap();
    damaged.prepare(&TileCache::new(dir.clone()), || true);
    assert!(damaged.known_source(all[0], Kind::Map).is_none());
    damaged.prepare(&TileCache::new(dir), || false);
    same(&damaged);
}
