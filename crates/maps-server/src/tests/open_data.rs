//! Open data from end to end: every format of a file, pictures of a service,
//! addresses, updates over a bad line, and sources that do not answer.

use super::mapdata::{build, publish_full};
use super::osm::Map;
use super::sources::{Site, add, definition, records, server, state, sync};
use super::updates::{DATA, blocking, job};
use super::*;
use dataengine::definition::Format;
use dataengine::{Definition, net::Policy};
use datahub::hub::{Hub, Pack};
use datahub::{publish, serve};
use mappackage::SigningKey;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const TERMS: &str = "license=CC-BY-4.0&attribution=Office";

fn coded(s: &str) -> String {
    s.bytes().map(|b| format!("%{b:02X}")).collect()
}

async fn import(c: &mut Client, query: &str, file: impl Into<Vec<u8>>) -> Value {
    let path = format!("/api/v1/sources/import?name=File&{TERMS}&{query}");
    let r = c
        .send("POST", &path, "application/octet-stream", file.into())
        .await;
    assert_eq!(r.status, 201, "{query}: {r:?}");
    r.json()
}

async fn marks(c: &mut Client, id: &str, bbox: &str, zoom: u8) -> Value {
    let path = format!("/api/v1/catalog/objects?layers={id}&bbox={bbox}&zoom={zoom}");
    let r = c.get(&path).await;
    assert_eq!(r.status, 200, "{r:?}");
    r.json()["layers"][id].clone()
}

async fn listed(c: &mut Client, id: &str) -> Value {
    let all = c.get("/api/v1/catalog").await.json();
    let mut layers = all["layers"].as_array().unwrap().iter();
    let l = layers.find(|l| l["id"] == id);
    l.unwrap_or_else(|| panic!("no {id} in {all}")).clone()
}

/// Two points in WKB with their names.
fn geoparquet() -> Vec<u8> {
    use parquet::data_type::{ByteArray, ByteArrayType};
    use parquet::file::metadata::KeyValue;
    use parquet::file::{properties::WriterProperties, writer::SerializedFileWriter};
    let schema = "message s { REQUIRED BYTE_ARRAY name (STRING); REQUIRED BYTE_ARRAY geometry; }";
    let schema = parquet::schema::parser::parse_message_type(schema).unwrap();
    let geo = r#"{"version":"1.1.0","primary_column":"geometry","columns":{"geometry":{"encoding":"WKB","geometry_types":["Point"]}}}"#;
    let meta = vec![KeyValue::new("geo".into(), geo.to_owned())];
    let props = WriterProperties::builder()
        .set_key_value_metadata(Some(meta))
        .build();
    let mut out = Vec::new();
    let mut w = SerializedFileWriter::new(&mut out, schema.into(), props.into()).unwrap();
    let mut g = w.next_row_group().unwrap();
    let point = |x: f64, y: f64| {
        let mut p = vec![1, 1, 0, 0, 0];
        p.extend(x.to_le_bytes());
        p.extend(y.to_le_bytes());
        ByteArray::from(p)
    };
    let names = vec![ByteArray::from("A"), ByteArray::from("B")];
    for column in [names, vec![point(76.9, 43.2), point(71.4, 51.1)]] {
        let mut c = g.next_column().unwrap().unwrap();
        let typed = c.typed::<ByteArrayType>();
        typed.write_batch(&column, None, None).unwrap();
        c.close().unwrap();
    }
    g.close().unwrap();
    w.close().unwrap();
    out
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_of_every_format_gets_on_the_map() {
    let s = server(|_, _| ()).await;
    let mut c = s.org("owner").await;
    let mapping = |m: Value| format!("&mapping={}", coded(&m.to_string()));
    let xml = r#"<?xml version="1.0"?><stations><station code="s1"><title>A</title>
        <pos lat="43.2" lon="76.9"/></station><station code="s2"><title>B</title>
        <pos lat="51.1" lon="71.4"/></station></stations>"#;
    let xml_map = json!({"records": "station", "id": "@code", "lon": "pos.@lon",
        "lat": "pos.@lat", "name": {"ru": "title"}});
    let json_file = json!({"data": {"items": [
        {"title": "A", "at": {"x": "76,9", "y": "43,2"}},
        {"title": "B", "at": {"x": 71.4, "y": 51.1}}]}});
    let json_map = json!({"records": "data.items", "lon": "at.x", "lat": "at.y",
        "name": {"ru": "title"}});
    let plain = json!([{"name": "A", "lon": 76.9, "lat": 43.2},
        {"name": "B", "lon": 71.4, "lat": 51.1}]);
    let kml = r#"<kml xmlns="http://www.opengis.net/kml/2.2"><Document>
        <Placemark><name>A</name><Point><coordinates>76.9,43.2,0</coordinates></Point></Placemark>
        <Placemark><name>B</name><Point><coordinates>71.4,51.1</coordinates></Point></Placemark>
        </Document></kml>"#;
    let gpx = r#"<gpx version="1.1" xmlns="http://www.topografix.com/GPX/1/1">
        <wpt lat="43.2" lon="76.9"><name>A</name><time>2026-12-20T10:00:00Z</time></wpt>
        <wpt lat="51.1" lon="71.4"><name>B</name></wpt></gpx>"#;
    let files: [(String, Vec<u8>); 6] = [
        (format!("format=xml{}", mapping(xml_map)), xml.into()),
        (
            format!("format=json{}", mapping(json_map)),
            json_file.to_string().into(),
        ),
        ("format=json".into(), plain.to_string().into()),
        ("format=kml".into(), kml.into()),
        ("format=gpx".into(), gpx.into()),
        ("format=geoparquet".into(), geoparquet()),
    ];
    for (query, file) in files {
        let v = import(&mut c, &query, file).await;
        assert_eq!(v["current"]["objects"], 2, "{query}: {v}");
        assert_eq!(v["definition"]["shape"], "point", "{query}");
        let id = v["definition"]["id"].as_str().unwrap();
        let l = listed(&mut c, id).await;
        assert_eq!((&l["count"], &l["status"]), (&json!(2), &json!("local")));
        let m = marks(&mut c, id, "76,43,77,44", 9).await;
        assert_eq!(m["total"], 1, "{query}: {m}");
        let one = &m["marks"][0];
        assert_eq!((&one["n"], &one["name"]), (&json!(1), &json!("A")), "{m}");
        assert!((one["at"][0].as_f64().unwrap() - 76.9).abs() < 1e-6, "{m}");
        assert!((one["at"][1].as_f64().unwrap() - 43.2).abs() < 1e-6, "{m}");
        let card = format!(
            "/api/v1/sources/{id}/objects/{}",
            coded(one["id"].as_str().unwrap())
        );
        assert_eq!(c.get(&card).await.status, 200, "{query}: {card}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn lines_and_areas_of_a_source_are_drawn() {
    let s = server(|_, _| ()).await;
    let mut c = s.org("owner").await;
    let track = r#"<gpx><trk><name>Track</name>
        <trkseg><trkpt lat="43" lon="76"/><trkpt lat="43.5" lon="77"/></trkseg>
        <trkseg><trkpt lat="44" lon="77"/><trkpt lat="44.5" lon="78"/></trkseg></trk></gpx>"#;
    let v = import(&mut c, "format=gpx", track).await;
    assert_eq!(v["definition"]["shape"], "line", "{v}");
    let id = v["definition"]["id"].as_str().unwrap();
    assert_eq!(listed(&mut c, id).await["geometry"], "line");
    let m = marks(&mut c, id, "75,42,79,45", 8).await;
    let shape = &m["shapes"][0];
    assert_eq!((&m["total"], &m["marks"]), (&json!(1), &json!([])), "{m}");
    assert_eq!(
        (&shape["type"], &shape["coordinates"], &shape["name"]),
        (
            &json!("line"),
            &json!([[[76.0, 43.0], [77.0, 43.5]], [[77.0, 44.0], [78.0, 44.5]]]),
            &json!("Track")
        ),
        "{m}"
    );
    // From far away it is a mark; elsewhere there is nothing.
    let far = marks(&mut c, id, "40,30,100,60", 1).await;
    assert_eq!(
        (&far["shapes"], &far["marks"][0]["n"]),
        (&json!([]), &json!(1))
    );
    assert_eq!(marks(&mut c, id, "50,50,51,51", 8).await["total"], 0);

    let ring =
        |x: f64, y: f64, d: f64| json!([[x, y], [x + d, y], [x + d, y + d], [x, y + d], [x, y]]);
    let areas = json!({"type": "FeatureCollection", "features": [
        {"type": "Feature", "id": "one", "properties": {"name": "Hole"}, "geometry":
            {"type": "Polygon", "coordinates": [ring(70.0, 50.0, 1.0), ring(70.2, 50.2, 0.5)]}},
        {"type": "Feature", "id": "two", "properties": {"name": "Pair"}, "geometry":
            {"type": "MultiPolygon", "coordinates": [[ring(72.0, 50.0, 0.4)], [ring(73.0, 50.0, 0.4)]]}},
    ]});
    let v = import(&mut c, "format=geojson", areas.to_string()).await;
    assert_eq!(v["definition"]["shape"], "area", "{v}");
    let id = v["definition"]["id"].as_str().unwrap();
    let m = marks(&mut c, id, "69,49,74,52", 8).await;
    let shape = |name: &str| {
        let mut all = m["shapes"].as_array().unwrap().iter();
        all.find(|s| s["name"] == name).unwrap().clone()
    };
    assert_eq!(m["total"], 2, "{m}");
    let (one, two) = (shape("Hole"), shape("Pair"));
    assert_eq!(one["type"], "area");
    assert_eq!(one["coordinates"][0].as_array().unwrap().len(), 2, "{one}");
    assert_eq!(two["coordinates"].as_array().unwrap().len(), 2, "{two}");
    for polygon in one["coordinates"].as_array().unwrap() {
        for r in polygon.as_array().unwrap() {
            let r = r.as_array().unwrap();
            assert_eq!((r.len(), r.first()), (5, r.last()), "closed: {one}");
        }
    }
    // Inside an area without a corner in sight it is still there.
    let m = marks(&mut c, id, "70.05,50.05,70.06,50.06", 14).await;
    assert_eq!(m["shapes"].as_array().unwrap().len(), 1, "{m}");
    let card = c
        .get(&format!(
            "/api/v1/sources/{id}/objects/{}",
            one["id"].as_str().unwrap()
        ))
        .await;
    assert_eq!(card.json()["bbox"], json!([70.0, 50.0, 71.0, 51.0]));
}

/// A whole PNG of 256×256 in one bit; the first pixels are `mark`.
fn png(mark: &[u8]) -> Vec<u8> {
    let crc = |b: &[u8]| {
        !b.iter().fold(!0u32, |mut c, b| {
            c ^= u32::from(*b);
            for _ in 0..8 {
                c = c >> 1 ^ if c & 1 == 1 { 0xedb8_8320 } else { 0 };
            }
            c
        })
    };
    let mut rows = vec![0; 33 * 256];
    rows[1..=mark.len()].copy_from_slice(mark);
    let (a, b) = rows.iter().fold((1u32, 0u32), |(a, b), x| {
        let a = (a + u32::from(*x)) % 65521;
        (a, (b + a) % 65521)
    });
    // Not compressed: one stored block.
    let n = rows.len() as u16;
    let mut data = vec![0x78, 1, 1];
    data.extend(n.to_le_bytes());
    data.extend((!n).to_le_bytes());
    data.extend(rows);
    data.extend((b << 16 | a).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let head = [0, 0, 1, 0, 0, 0, 1, 0, 1, 0, 0, 0, 0];
    for (kind, body) in [(b"IHDR", &head[..]), (b"IDAT", &data), (b"IEND", &[])] {
        out.extend((body.len() as u32).to_be_bytes());
        let chunk = [&kind[..], body].concat();
        out.extend(&chunk);
        out.extend(crc(&chunk).to_be_bytes());
    }
    out
}

/// A map service that draws the box it is asked for.
async fn wms(broken: Arc<AtomicUsize>) -> u16 {
    use axum::extract::Query;
    use axum::response::IntoResponse;
    type Asked = std::collections::HashMap<String, String>;
    let answer = move |Query(q): Query<Asked>| async move {
        let error = |s: &str| {
            let text = format!(
                "<ServiceExceptionReport><ServiceException>{s}</ServiceException></ServiceExceptionReport>"
            );
            ([("content-type", "text/xml")], text).into_response()
        };
        let want = [
            ("request", "GetMap"),
            ("layers", "snow"),
            ("crs", "EPSG:3857"),
            ("width", "256"),
            ("height", "256"),
        ];
        if want.iter().any(|(k, v)| q.get(*k).is_none_or(|x| x != v)) {
            return error("wrong parameters");
        }
        if broken.load(Relaxed) > 0 {
            return error("the layer is being updated");
        }
        ([("content-type", "image/png")], png(q["bbox"].as_bytes())).into_response()
    };
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let app = axum::Router::new().route("/wms", axum::routing::get(answer));
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    port
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pyramid_of_pictures_comes_from_a_service() {
    let broken = Arc::new(AtomicUsize::new(0));
    let port = wms(broken.clone()).await;
    let s = server(|_, _| ()).await;
    let mut c = s.org("owner").await;
    let mut d = definition("snow", &format!("http://127.0.0.1:{port}/wms"));
    d["shape"] = json!("raster");
    d["request"]["format"] = json!("wms");
    d["raster"] = json!({"layer": "snow", "min_zoom": 3, "max_zoom": 4});
    d["mapping"] = json!({});
    d["legend"] = json!([{"color": "#ffffff", "names": {"ru": "Снег"}}]);
    add(&mut c, &d).await;
    let run = sync(&mut c, "snow").await;
    assert_eq!(run["state"], "done", "{run}");

    let l = listed(&mut c, "snow").await;
    assert_eq!(
        (&l["geometry"], &l["raster"]),
        (
            &json!("raster"),
            &json!({"version": 1, "min_zoom": 3, "max_zoom": 4, "bbox": [46.0, 40.0, 88.0, 56.0]})
        ),
        "{l}"
    );
    assert_eq!(l["legend"][0]["color"], "#ffffff");
    assert_eq!(l["source"]["names"], json!({"ru": "Датчики"}));
    let m = marks(&mut c, "snow", "46,40,88,56", 4).await;
    assert_eq!((&m["marks"], &m["shapes"]), (&json!([]), &json!([])));

    // Every tile of the pyramid is there and is of its place.
    let size = 2.0 * 20_037_508.342_789_244 / 16.0;
    let mut seen = 0;
    for (x, y) in (10..=11).flat_map(|x| (5..=6).map(move |y| (x, y))) {
        let r = c
            .get(&format!("/api/v1/sources/snow/images/1/4/{x}/{y}"))
            .await;
        assert_eq!((r.status, r.header("content-type")), (200, "image/png"));
        let west = f64::from(x) * size - size * 8.0;
        let north = size * 8.0 - f64::from(y) * size;
        let bbox = format!(
            "{west:.4},{:.4},{:.4},{north:.4}",
            north - size,
            west + size
        );
        assert_eq!(r.body, png(bbox.as_bytes()), "4/{x}/{y}");
        seen += 1;
    }
    assert_eq!(seen, 4);
    // Outside the pyramid nothing, and no picture of another version.
    let r = c.get("/api/v1/sources/snow/images/1/4/0/0").await;
    assert_eq!((r.status, r.body.len()), (204, 0));
    let r = c.get("/api/v1/sources/snow/images/7/4/11/5").await;
    assert_eq!(r.status, 404);
    assert_eq!(c.get("/api/v1/sources/snow/export").await.status, 400);

    // An error of the service, which comes with the status 200, is not a picture.
    broken.store(1, Relaxed);
    let run = sync(&mut c, "snow").await;
    assert_eq!(
        (&run["state"], &run["error"]),
        (&json!("failed"), &json!("service_error")),
        "{run}"
    );
    let r = c.get("/api/v1/sources/snow/images/1/4/11/5").await;
    assert_eq!(r.status, 200, "what was there stays");
}

/// Almaty with houses 17 and 19 on Abay street, and a far village where the
/// same street has a house 17 too.
fn town(data: &Path) {
    use geocore::{Class, Coord, Feature, FeatureId, Geometry, Polygon, SourceKind};
    let at = Coord::from_degrees;
    let square = |lon: f64, lat: f64, half: f64| {
        let (w, e, s, n) = (lon - half, lon + half, lat - half, lat + half);
        let outer = vec![at(w, s), at(e, s), at(e, n), at(w, n)];
        let holes = vec![];
        Geometry::Polygons(vec![Polygon { outer, holes }])
    };
    let mut all = Vec::new();
    let mut add = |class, geometry, attrs: &[(&str, &str)]| {
        all.push(Feature {
            id: FeatureId::new(SourceKind::Way, all.len() as u64 + 1),
            class,
            geometry,
            attrs: attrs.iter().copied().collect(),
        });
    };
    for (name, class, lon, lat, half) in [
        ("Алматы", Class::CITY, 76.9, 43.2, 0.15),
        ("Каскелен", Class::VILLAGE, 76.6, 43.3, 0.05),
    ] {
        let border = [("name", name), ("name:ru", name), ("admin_level", "6")];
        add(Class::DISTRICT_BORDER, square(lon, lat, half), &border);
        let people = [("name", name), ("name:ru", name), ("population", "90000")];
        add(class, Geometry::Points(vec![at(lon, lat)]), &people);
        let line = vec![at(lon - 0.01, lat), at(lon + 0.01, lat)];
        let street = [("name", "Абай көшесі"), ("name:ru", "улица Абая")];
        add(Class::PRIMARY, Geometry::Lines(vec![line]), &street);
        let numbers = if class == Class::CITY {
            &["17", "19"][..]
        } else {
            &["17"]
        };
        for (i, n) in numbers.iter().enumerate() {
            let house = square(lon + 0.003 * i as f64, lat + 0.0003, 0.0001);
            let a = [("addr:street", "улица Абая"), ("addr:housenumber", *n)];
            add(Class::BUILDING, house, &a);
        }
    }
    let dir = data.join("datasets/kz/1");
    std::fs::create_dir_all(&dir).unwrap();
    super::mapdata::write_feature_file(&dir.join("features.jgf"), all);
    let (from, to) = (dir.join("features.jgf"), dir.join("search.jgf"));
    geosearch::build(&from, &to, "{}", &|_, _| ()).unwrap();
    super::mapdata::write_manifest(&dir, "kz", "1");
    super::mapdata::activate(data, "kz", "1");
}

/// Addresses are looked up in the installed map.
#[tokio::test(flavor = "multi_thread")]
async fn addresses_become_places() {
    let s = server(|d, _| town(&d.join("data"))).await;
    let mut c = s.org("owner").await;
    let csv = "name;адрес\nDepot;г. Алматы, ул. Абая, 17\nShop;Каскелен, улица Абая, д. 17\n\
        Alone;ул. Абая, 19\nTwo;ул. Абая, 17\nNowhere;Алматы, ул. Неизвестная, 5\n\
        Street;Алматы, ул. Абая\nNo house;Алматы, ул. Абая, 999\n";
    let v = import(&mut c, "format=csv", csv).await;
    assert_eq!(v["last_run"]["dropped"], json!({"not_geocoded": 4}), "{v}");
    let id = v["definition"]["id"].as_str().unwrap();
    let m = marks(&mut c, id, "75,42,78,45", 17).await;
    let mut got: Vec<_> = m["marks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            let at = |i: usize| (m["at"][i].as_f64().unwrap() * 1000.0).round() / 1000.0;
            (m["name"].as_str().unwrap(), at(0), at(1))
        })
        .collect();
    got.sort_by(|a, b| a.0.cmp(b.0));
    let want = [
        ("Alone", 76.903, 43.2),
        ("Depot", 76.9, 43.2),
        ("Shop", 76.6, 43.3),
    ];
    assert_eq!(got, want, "{m}");
}

/// The office with the hub: layers and maps are packed and published.
struct Office {
    dir: tempfile::TempDir,
    hub: Hub,
    key: SigningKey,
}

impl Office {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let key = SigningKey::generate(&dir.path().join("office.key")).unwrap();
        let policy = Policy::default();
        let hub = Hub::open(&dir.path().join("hub"), dataengine::Mode::AirGapped, policy).unwrap();
        let mut d = definition("wells", "https://example.org/list");
        for name in ["request", "internal"] {
            d.as_object_mut().unwrap().remove(name);
        }
        d["schedule"]["at_least"] = json!("1m");
        d["mapping"] = json!({"id": "id", "name": {"ru": "properties.name"}});
        let d: Definition = serde_json::from_value(d).unwrap();
        hub.engine.add(d).unwrap();
        Self { dir, hub, key }
    }

    /// New data of the layer: `n` points, the first of them named `mark`.
    fn collect(&self, n: usize, mark: &str) {
        self.collect_of("wells", n, mark);
    }

    fn collect_of(&self, id: &str, n: usize, mark: &str) {
        let features: Vec<_> = (0..n)
            .map(|i| {
                let noise = blake3::hash(format!("{i}").as_bytes()).to_hex();
                let name = if i == 0 { mark } else { &noise[..] };
                json!({"type": "Feature", "id": format!("w{i}"), "properties": {"name": name},
                    "geometry": {"type": "Point", "coordinates":
                        [50.0 + (i % 300) as f64 / 10.0, 41.0 + (i / 300) as f64 / 10.0]}})
            })
            .collect();
        let file = self.dir.path().join("wells.geojson");
        let all = json!({"type": "FeatureCollection", "features": features});
        std::fs::write(&file, all.to_string()).unwrap();
        let r = self.hub.engine.import_file(id, Format::Geojson, &file);
        assert_eq!(r.unwrap().state, dataengine::RunState::Done);
    }

    fn pack(&self, version: &str, base: Option<&str>) -> PathBuf {
        self.pack_of(&["wells"], version, base)
    }

    fn pack_of(&self, layers: &[&str], version: &str, base: Option<&str>) -> PathBuf {
        let p = Pack {
            layers: layers.iter().map(|l| (*l).into()).collect(),
            themes: vec![],
            id: "live".into(),
            version: Some(version.into()),
            base: base.map(Into::into),
            region: None,
            bbox: None,
            out: None,
        };
        self.hub.pack(&p, &self.key, &()).unwrap().0
    }

    fn trusted_by(&self, c: &Config) {
        std::fs::create_dir_all(c.trust_dir()).unwrap();
        let line = self.key.public().line("office");
        std::fs::write(c.trust_dir().join("office.pub"), line).unwrap();
    }
}

fn carry(package: &Path, to: &TestServer) -> String {
    let dir = to.config.data_dir.join("packages");
    std::fs::create_dir_all(&dir).unwrap();
    let name = package.file_name().unwrap().to_str().unwrap().to_owned();
    std::fs::copy(package, dir.join(&name)).unwrap();
    name
}

async fn preview(c: &mut Client, file: &str) -> Value {
    let r = c.get(&format!("{DATA}/packages/{file}/preview")).await;
    assert_eq!(r.status, 200, "{r:?}");
    r.json()
}

async fn install(c: &mut Client, file: &str) -> (String, Option<String>) {
    let j = job(
        c,
        json!({"kind": "install", "file": file, "activate": true}),
    )
    .await;
    let text = |v: &Value| v.as_str().map(str::to_owned);
    (text(&j["state"]).unwrap(), text(&j["error"]))
}

fn done() -> (String, Option<String>) {
    ("done".into(), None)
}

fn failed(code: &str) -> (String, Option<String>) {
    ("failed".into(), Some(code.into()))
}

#[tokio::test(flavor = "multi_thread")]
async fn an_update_of_layers_needs_its_base() {
    let (office, one, two, three) = blocking(|| {
        let o = Office::new();
        o.collect(900, "first");
        let one = o.pack("1", None);
        std::thread::sleep(Duration::from_millis(1100));
        o.collect(899, "second");
        let two = o.pack("2", Some("1"));
        std::thread::sleep(Duration::from_millis(1100));
        o.collect(899, "third");
        let three = o.pack("3", Some("2"));
        (o, one, two, three)
    })
    .await;
    let s = server(|_, c| office.trusted_by(c)).await;
    let mut c = s.org("owner").await;
    let files = [&one, &two, &three].map(|p| carry(p, &s));

    // Nothing is there: neither update can be installed.
    let p = preview(&mut c, &files[1]).await;
    assert_eq!(
        (&p["installable"], &p["error"]),
        (&json!(false), &json!("wrong_base")),
        "{p}"
    );
    assert_eq!(install(&mut c, &files[1]).await, failed("wrong_base"));
    assert_eq!(install(&mut c, &files[0]).await, done());
    // Not the update after the next either.
    assert_eq!(install(&mut c, &files[2]).await, failed("wrong_base"));
    let name = async |c: &mut Client| {
        let r = c.get("/api/v1/sources/wells/objects/w0?lang=ru").await;
        let n = r.json()["names"].as_object().unwrap().clone();
        n.values().next().unwrap().as_str().unwrap().to_owned()
    };
    assert_eq!(name(&mut c).await, "first");

    let p = preview(&mut c, &files[1]).await;
    let l = &p["layers"][0];
    assert_eq!(
        (&p["installable"], &l["added"], &l["changed"], &l["removed"]),
        (&json!(true), &json!(0), &json!(1), &json!(1)),
        "{p}"
    );
    assert_eq!(install(&mut c, &files[1]).await, done());
    assert_eq!(install(&mut c, &files[2]).await, done());
    assert_eq!(name(&mut c).await, "third");
    let v = state(&mut c, "wells").await;
    assert_eq!(v["current"]["objects"], 899);
    // The time is when the office got the data, not when it was installed.
    let l = listed(&mut c, "wells").await;
    let e = office.hub.engine.clone();
    let there = blocking(move || e.source("wells").unwrap().current.unwrap()).await;
    assert_eq!(
        (&l["status"], &v["current"]["fetched"]),
        (&json!("local"), &json!(crate::api::time(there.fetched))),
        "{l}"
    );
}

/// One of three sources goes back, and the same package is installed again.
#[tokio::test(flavor = "multi_thread")]
async fn an_update_of_layers_after_a_rollback_of_one() {
    const ALL: [&str; 3] = ["wells", "mines", "wards"];
    let (office, one, two, repo) = blocking(|| {
        let o = Office::new();
        for id in &ALL[1..] {
            let mut d = o.hub.engine.source("wells").unwrap().definition;
            d.id = (*id).into();
            o.hub.engine.add(d).unwrap();
        }
        for id in ALL {
            o.collect_of(id, 50, "first");
        }
        let one = o.pack_of(&ALL, "1", None);
        std::thread::sleep(Duration::from_millis(1100));
        // Nothing new of the wards.
        o.collect_of("wells", 49, "second");
        o.collect_of("mines", 48, "second");
        let two = o.pack_of(&ALL, "2", Some("1"));
        let repo = o.dir.path().join("repo");
        publish::publish(&o.hub.packages(), &repo, &o.key, 5).unwrap();
        (o, one, two, repo)
    })
    .await;
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move { axum::serve(l, serve::router(repo)).await.unwrap() });
    let s = server(|_, c| {
        office.trusted_by(c);
        c.updates_url = Some(format!("http://127.0.0.1:{port}"));
    })
    .await;
    let mut c = s.org("owner").await;
    let (one, two) = (carry(&one, &s), carry(&two, &s));
    let offered = async |c: &mut Client| {
        let u = c.get(&format!("{DATA}/updates")).await.json();
        let all = u["packages"].as_array().unwrap();
        let e = all.iter().find(|e| e["version"] == "2");
        e.unwrap_or_else(|| panic!("{u}"))["state"].clone()
    };
    assert_eq!(offered(&mut c).await, "needs_base");
    assert_eq!(install(&mut c, &one).await, done());
    assert_eq!(offered(&mut c).await, "downloaded");
    assert_eq!(install(&mut c, &two).await, done());
    assert_eq!(offered(&mut c).await, "installed");
    let r = c
        .post("/api/v1/sources/wells/rollback", json!({"version": 1}))
        .await;
    assert_eq!(r.status, 200, "{r:?}");

    assert_eq!(offered(&mut c).await, "downloaded");
    let p = preview(&mut c, &two).await;
    assert_eq!(
        (&p["installable"], &p["error"], &p["older"]),
        (&json!(true), &Value::Null, &json!(false)),
        "{p}"
    );
    let line = |l: &Value| {
        let of = [
            "source",
            "installed",
            "added",
            "changed",
            "removed",
            "error",
        ];
        of.map(|k| l[k].clone())
    };
    let layers: Vec<_> = p["layers"].as_array().unwrap().iter().map(line).collect();
    let mut want = [
        [
            json!("wells"),
            json!(1),
            json!(0),
            json!(1),
            json!(1),
            Value::Null,
        ],
        [
            json!("mines"),
            json!(2),
            json!(0),
            json!(0),
            json!(0),
            Value::Null,
        ],
        [
            json!("wards"),
            json!(1),
            json!(0),
            json!(0),
            json!(0),
            Value::Null,
        ],
    ];
    want.sort_by_key(|w| layers.iter().position(|l| l[0] == w[0]));
    assert_eq!(layers, want);
    // To look is not to install.
    assert_eq!(state(&mut c, "wells").await["current"]["version"], 1);

    assert_eq!(install(&mut c, &two).await, done());
    for (id, version, objects) in [("wells", 2, 49), ("mines", 2, 48), ("wards", 1, 50)] {
        let v = state(&mut c, id).await;
        assert_eq!(
            (&v["current"]["version"], &v["current"]["objects"]),
            (&json!(version), &json!(objects)),
            "{v}"
        );
    }
    let h = c.get(&format!("{DATA}/history")).await.json();
    let last = |id: &str| {
        let mut all = h.as_array().unwrap().iter();
        let l = all.find(|l| l["target"] == id).unwrap();
        ["action", "previous", "version", "ok"].map(|k| l[k].clone())
    };
    let did = |a: &str, b: &str| [json!("install"), json!(a), json!(b), json!(true)];
    assert_eq!(last("wells"), did("1", "2"));
    assert_eq!(last("mines"), did("2", "2"));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_update_of_a_map_needs_its_base() {
    let office = tempfile::tempdir().unwrap();
    let key = SigningKey::generate(&office.path().join("key")).unwrap();
    let made = office.path().join("made");
    let one = build(&made, "kz", "1");
    let two = build(&made, "kz", "2");
    let options = mappackage::PackOptions {
        base: Some(one.clone()),
        ..Default::default()
    };
    let (full, update) = (office.path().join("full.jmp"), office.path().join("up.jmp"));
    mappackage::create(&one, &full, &key, &Default::default(), &()).unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    mappackage::create(&two, &update, &key, &options, &()).unwrap();
    let s = server(|_, c| {
        std::fs::create_dir_all(c.trust_dir()).unwrap();
        std::fs::write(c.trust_dir().join("o.pub"), key.public().line("o")).unwrap();
    })
    .await;
    let mut c = s.org("owner").await;
    let (full, update) = (carry(&full, &s), carry(&update, &s));
    assert_eq!(preview(&mut c, &update).await["error"], "needs_base");
    let (state, error) = install(&mut c, &update).await;
    assert_eq!(state, "failed");
    assert!(error.is_some());
    assert_eq!(c.get("/api/v1/datasets").await.json(), json!([]));
    assert_eq!(install(&mut c, &full).await, done());
    let serving = async |c: &mut Client| c.get("/api/v1/datasets").await.json()[0].clone();
    assert_eq!(serving(&mut c).await["version"], "1");
    assert_eq!(preview(&mut c, &update).await["error"], Value::Null);
    assert_eq!(install(&mut c, &update).await, done());
    assert_eq!(serving(&mut c).await["version"], "2");
    let r = c.get("/api/v1/tiles/kz/2/5/23/11").await;
    let t = geocore::TileId::new(5, 23, 11).unwrap();
    assert_eq!(r.body, super::mapdata::tile_body("2", t));
    // Old over new.
    assert_eq!(preview(&mut c, &full).await["older"], true);
}

/// Passes connections on; breaks each of the first `breaks` answers with a
/// package after `after` bytes. Remembers the ranges asked for.
async fn bad_line(to: std::net::SocketAddr, after: usize, breaks: usize) -> (u16, Site) {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let (log, broken) = (Site::default(), Arc::new(AtomicUsize::new(0)));
    let site = log.clone();
    tokio::spawn(async move {
        while let Ok((mut c, _)) = l.accept().await {
            let (log, broken) = (log.clone(), broken.clone());
            tokio::spawn(async move {
                let (mut head, mut b) = (Vec::new(), [0; 1024]);
                while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                    match c.read(&mut b).await {
                        Ok(n) if n > 0 => head.extend(&b[..n]),
                        _ => return,
                    }
                }
                let head = String::from_utf8(head).unwrap();
                log.note(&head);
                let head = head.replacen("\r\n", "\r\nConnection: close\r\n", 1);
                let mut s = tokio::net::TcpStream::connect(to).await.unwrap();
                s.write_all(head.as_bytes()).await.unwrap();
                let mut answer = Vec::new();
                s.read_to_end(&mut answer).await.unwrap();
                if head.contains("/packages/") && broken.fetch_add(1, Relaxed) < breaks {
                    answer.truncate(after);
                }
                let _ = c.write_all(&answer).await;
            });
        }
    });
    (port, site)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_download_goes_on_where_it_was_broken() {
    let (office, repo) = blocking(|| {
        let o = Office::new();
        o.collect(9000, "first");
        o.pack("1", None);
        let repo = o.dir.path().join("repo");
        publish::publish(&o.hub.packages(), &repo, &o.key, 5).unwrap();
        (o, repo)
    })
    .await;
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let to = l.local_addr().unwrap();
    let app = serve::router(repo);
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    // More breaks than one job repeats by itself.
    let (port, log) = bad_line(to, 20_000, 2).await;
    let s = server(|_, c| {
        office.trusted_by(c);
        c.updates_url = Some(format!("http://127.0.0.1:{port}"));
    })
    .await;
    let mut c = s.org("owner").await;
    let u = c.get(&format!("{DATA}/updates")).await.json();
    assert_eq!(u["packages"][0]["state"], "new", "{u}");
    let file = u["packages"][0]["file"].as_str().unwrap().to_owned();
    let mut last = Value::Null;
    for _ in 0..4 {
        last = job(&mut c, json!({"kind": "download", "package": file})).await;
        if last["state"] == "done" {
            break;
        }
        assert_eq!(last["state"], "failed", "{last}");
        // A part is not a package yet.
        let all = c.get(&format!("{DATA}/packages")).await.json();
        assert_eq!(all, json!([]), "{all}");
    }
    assert_eq!(last["state"], "done", "{last}");
    let asked = log.asked();
    let ranges: Vec<u64> = asked
        .iter()
        .filter(|h| h.contains("/packages/"))
        .filter_map(|h| {
            let h = h.to_lowercase();
            let r = h.split_once("range: bytes=")?.1;
            r.split('-').next()?.parse().ok()
        })
        .collect();
    assert_eq!(ranges.len(), 2, "continued twice: {asked:?}");
    assert!(ranges[0] > 0 && ranges[0] < ranges[1], "{ranges:?}");
    assert_eq!(install(&mut c, &file).await, done());
    assert_eq!(state(&mut c, "wells").await["current"]["objects"], 9000);
}

/// The hub has a certificate of the authority of the organization, which the
/// system does not know.
#[tokio::test(flavor = "multi_thread")]
async fn updates_over_https_with_an_authority_of_ones_own() {
    let (office, repo) = blocking(|| {
        let o = Office::new();
        o.collect(300, "first");
        o.pack("1", None);
        let repo = o.dir.path().join("repo");
        publish::publish(&o.hub.packages(), &repo, &o.key, 5).unwrap();
        (o, repo)
    })
    .await;
    let own = rcgen::generate_simple_self_signed(vec!["127.0.0.1".into()]).unwrap();
    let tls = datahub::listen::Tls {
        cert: office.dir.path().join("tls.crt"),
        key: office.dir.path().join("tls.key"),
    };
    std::fs::write(&tls.cert, own.cert.pem()).unwrap();
    std::fs::write(&tls.key, own.signing_key.serialize_pem()).unwrap();
    let certs = datahub::listen::CertStore::open(tls.clone()).unwrap();
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("https://{}", l.local_addr().unwrap());
    tokio::spawn(datahub::listen::run(
        l,
        Some(certs),
        serve::router(repo),
        Default::default(),
        std::future::pending(),
    ));
    for trusted in [false, true] {
        let s = server(|_, c| {
            office.trusted_by(c);
            c.updates_url = Some(url.clone());
            c.internal_ca = trusted.then(|| dataengine::net::Ca::read(&tls.cert).unwrap());
        })
        .await;
        let mut c = s.org("owner").await;
        let u = c.get(&format!("{DATA}/updates")).await.json();
        if !trusted {
            assert_eq!(u["error"], "certificate_untrusted", "{u}");
            assert_eq!(u["packages"], json!([]));
            continue;
        }
        assert_eq!(u["packages"][0]["state"], "new", "{u}");
        let file = u["packages"][0]["file"].as_str().unwrap().to_owned();
        let last = job(&mut c, json!({"kind": "download", "package": file})).await;
        assert_eq!(last["state"], "done", "{last}");
        assert_eq!(install(&mut c, &file).await, done());
        assert_eq!(state(&mut c, "wells").await["current"]["objects"], 300);
    }
}

/// The hub wants a token. The server keeps it encrypted, for that address.
#[tokio::test(flavor = "multi_thread")]
async fn a_token_for_the_repository_is_kept_like_the_keys_of_sources() {
    use datahub::access::{self, Gate};
    let (office, repo) = blocking(|| {
        let o = Office::new();
        o.collect(300, "first");
        o.pack("1", None);
        let repo = o.dir.path().join("repo");
        publish::publish(&o.hub.packages(), &repo, &o.key, 5).unwrap();
        (o, repo)
    })
    .await;
    let tokens = office.dir.path().join("tokens");
    let token = access::create(&tokens, "server").unwrap();
    let gate = Gate::open(tokens, true).unwrap();
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let app = serve::guarded(repo, gate);
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    let s = server(|_, c| {
        office.trusted_by(c);
        c.updates_url = Some(url.clone());
    })
    .await;
    let mut c = s.org("owner").await;
    let (updates, place) = (format!("{DATA}/updates"), format!("{DATA}/updates/token"));
    let u = c.get(&updates).await.json();
    assert_eq!(
        (&u["error"], &u["token"]),
        (&json!("token_needed"), &json!(false))
    );
    for bad in ["", "two words", "жетон"] {
        let r = c.json("PUT", &place, json!({ "token": bad })).await;
        assert_eq!(r.status, 400, "{r:?}");
    }
    let body = json!({ "token": "jmh_wrong" });
    assert_eq!(c.json("PUT", &place, body).await.status, 204);
    let u = c.get(&updates).await.json();
    assert_eq!(
        (&u["error"], &u["token"]),
        (&json!("token_refused"), &json!(true))
    );
    let body = json!({ "token": token.as_str() });
    assert_eq!(
        s.client().json("PUT", &place, body.clone()).await.status,
        401
    );
    assert_eq!(c.json("PUT", &place, body).await.status, 204);
    let r = c.get(&updates).await;
    assert!(!format!("{r:?}").contains(token.as_str()));
    let u = r.json();
    assert_eq!(
        (&u["error"], &u["token"]),
        (&Value::Null, &json!(true)),
        "{u}"
    );
    let file = u["packages"][0]["file"].as_str().unwrap().to_owned();
    let last = job(&mut c, json!({"kind": "download", "package": file})).await;
    assert_eq!(last["state"], "done", "{last}");
    let log = format!("{:?}", c.get("/api/v1/audit").await);
    assert!(
        log.contains("updates.token") && !log.contains("jmh_"),
        "{log}"
    );

    // Neither the files nor another address have it; a new key reads it.
    let state = s.config.state_dir.clone();
    s.handle.shutdown().await;
    for f in std::fs::read_dir(&state).unwrap() {
        let f = f.unwrap().path();
        if f.is_file() {
            let bytes = std::fs::read(&f).unwrap();
            let found = bytes.windows(token.len()).any(|w| w == token.as_bytes());
            assert!(!found, "{}", f.display());
        }
    }
    crate::backup::rotate_keys(&s.config, true).unwrap();
    let ring = || crate::crypto::Keyring::load(&s.config.key_source(), false).unwrap();
    let open = || crate::store::SqliteStore::open(&s.config.database(), ring()).unwrap();
    let db = open();
    use crate::store::Store;
    db.verify().unwrap();
    assert_eq!(db.updates_token(&url).unwrap(), Some(token));
    assert!(db.updates_token("https://other.example").unwrap().is_none());
    drop(db);
    crate::backup::updates_token(&s.config, "https://other.example", Some("abc")).unwrap();
    assert!(crate::backup::updates_token(&s.config, &url, Some("a b")).is_err());
    let db = open();
    assert!(
        db.updates_token(&url).unwrap().is_none(),
        "one address at a time"
    );
    drop(db);
    crate::backup::updates_token(&s.config, &url, None).unwrap();
    assert!(
        open()
            .updates_token("https://other.example")
            .unwrap()
            .is_none()
    );
}

/// A source is read, packages are installed and people look, all at once.
#[tokio::test(flavor = "multi_thread")]
async fn reading_while_everything_changes() {
    const ROUNDS: usize = 3;
    let site = Site::new().await;
    site.put("/list", records(40, 1, json!({})));
    let (office, packages) = blocking(|| {
        let o = Office::new();
        let mut all = Vec::new();
        for i in 1..=ROUNDS {
            // The number of objects tells the version.
            o.collect(100 * i, &format!("m{i}"));
            all.push(o.pack(&i.to_string(), None));
            std::thread::sleep(Duration::from_millis(1100));
        }
        (o, all)
    })
    .await;
    let s = server(|d, c| {
        publish_full(&d.join("data"), "kz", "1");
        office.trusted_by(c);
        (c.limits.user_per_min, c.limits.user_heavy_per_min) = (1_000_000, 1_000_000);
        (c.limits.ip_per_min, c.limits.ip_heavy_per_min) = (1_000_000, 1_000_000);
    })
    .await;
    let mut c = s.org("owner").await;
    add(&mut c, &definition("office", &site.url("/list"))).await;
    sync(&mut c, "office").await;
    let files: Vec<_> = packages.iter().map(|p| carry(p, &s)).collect();
    assert_eq!(install(&mut c, &files[0]).await, done());

    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut readers = tokio::task::JoinSet::new();
    for _ in 0..4 {
        let (mut c, stop) = (c.clone(), stop.clone());
        readers.spawn(async move {
            let (mut n, mut last) = (0, 0);
            while !stop.load(Relaxed) {
                let wells = listed(&mut c, "wells").await["count"].as_u64().unwrap();
                assert!(
                    wells.is_multiple_of(100) && wells >= last,
                    "{wells} after {last}"
                );
                last = wells;
                let path =
                    "/api/v1/catalog/objects?layers=wells,office,cafes&bbox=46,40,88,56&zoom=4";
                let r = c.get(path).await;
                assert_eq!(r.status, 200, "{r:?}");
                let l = &r.json()["layers"];
                let total = l["wells"]["total"].as_u64().unwrap();
                assert!(total.is_multiple_of(100), "a mixture of versions: {total}");
                assert_eq!(l["office"]["total"], 40);
                n += 1;
            }
            n
        });
    }
    for (i, file) in files.iter().enumerate().skip(1) {
        site.put("/list", records(40, i as i64 + 1, json!({})));
        let mut other = c.clone();
        let (run, installed) = tokio::join!(sync(&mut other, "office"), install(&mut c, file));
        assert_eq!(run["state"], "done", "{run}");
        assert_eq!(installed, done());
    }
    stop.store(true, Relaxed);
    while let Some(n) = readers.join_next().await {
        assert!(n.unwrap() > 0);
    }
    assert_eq!(listed(&mut c, "wells").await["count"], 100 * ROUNDS);
}

/// What a source does with a request.
const GOOD: usize = 0;
const ERROR: usize = 1;
const SILENT: usize = 2;
const CUT: usize = 3;

async fn moody(mood: Arc<AtomicUsize>) -> u16 {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut c, _)) = l.accept().await {
            let mood = mood.clone();
            tokio::spawn(async move {
                let mut b = [0; 4096];
                let _ = c.read(&mut b).await;
                let body = records(12, 1, json!({}));
                let ok = format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n", body.len());
                let answer = match mood.load(Relaxed) {
                    GOOD => ok + &body,
                    ERROR => "HTTP/1.1 500 X\r\ncontent-length: 0\r\n\r\n".into(),
                    CUT => ok + &body[..body.len() / 2],
                    _ => {
                        tokio::time::sleep(Duration::from_secs(60)).await;
                        String::new()
                    }
                };
                let _ = c.write_all(answer.as_bytes()).await;
            });
        }
    });
    port
}

/// Whatever happens to a source, the map, the search, the routes and the data
/// that is here work, and its state says what it is.
#[tokio::test(flavor = "multi_thread")]
async fn a_source_that_fails_takes_nothing_with_it() {
    let mood = Arc::new(AtomicUsize::new(GOOD));
    let port = moody(mood.clone()).await;
    let s = server(|d, _| publish_full(&d.join("data"), "kz", "1")).await;
    let mut c = s.org("owner").await;
    let mut d = definition("office", &format!("http://127.0.0.1:{port}/list"));
    d["schedule"]["fresh_for"] = json!("12s");
    add(&mut c, &d).await;
    assert_eq!(sync(&mut c, "office").await["state"], "done");
    let mut map = Map::default();
    map.node(1, 0.0, 0.0, "");
    let points = [map.position(0.0, 0.0), map.position(500.0, 400.0)];
    let route = json!({"profile": "car", "points": points, "lang": "ru"});
    let works = async |c: &mut Client, when: &str| {
        let start = Instant::now();
        assert_eq!(c.get("/api/v1/tiles/kz/1/5/23/11").await.status, 200);
        let q = format!("/api/v1/search?q={}", coded("Кафе 7"));
        let found = c.get(&q).await.json();
        assert!(!found["hits"].as_array().unwrap().is_empty(), "{found}");
        let r = c.post("/api/v1/route", route.clone()).await;
        assert_eq!(r.status, 200, "{r:?}");
        let m = marks(c, "office", "75,42,77,44", 17).await;
        assert_eq!(m["total"], 12, "{when}");
        let card = c.get("/api/v1/sources/office/objects/o3").await;
        assert_eq!(card.status, 200, "{when}");
        assert!(start.elapsed() < Duration::from_secs(5), "{when}");
        listed(c, "office").await
    };
    let l = works(&mut c, "good").await;
    assert_eq!(l["status"], "local", "nobody has switched it on: {l}");
    let on = json!({"enabled": true});
    let r = c.json("PATCH", "/api/v1/sources/office", on).await;
    assert_eq!(r.status, 200);
    let fetched = l["time"]["fetched"].clone();
    for (how, code) in [(ERROR, "http_500"), (CUT, "damaged_answer")] {
        mood.store(how, Relaxed);
        let run = sync(&mut c, "office").await;
        assert_eq!(
            (&run["state"], &run["error"]),
            (&json!("failed"), &json!(code)),
            "{run}"
        );
        let l = works(&mut c, code).await;
        assert_eq!(l["time"]["fetched"], fetched, "nothing new came: {l}");
    }
    tokio::time::sleep(Duration::from_secs(8)).await;
    let l = works(&mut c, "old").await;
    assert_eq!(l["status"], "unavailable", "{l}");
    assert_eq!((&l["count"], &l["time"]["fetched"]), (&json!(12), &fetched));

    // It says nothing at all: others do not wait for it.
    mood.store(SILENT, Relaxed);
    let end = Instant::now() + Duration::from_secs(20);
    while c
        .post("/api/v1/sources/office/sync", json!({}))
        .await
        .status
        != 202
    {
        assert!(Instant::now() < end);
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    works(&mut c, "silent").await;
    assert_eq!(
        state(&mut c, "office").await["last_run"]["state"],
        "running"
    );
    let r = c.post("/api/v1/sources/office/cancel", json!({})).await;
    assert_eq!(r.status, 202, "{r:?}");
    let end = Instant::now() + Duration::from_secs(10);
    while state(&mut c, "office").await["last_run"]["finished"].is_null() {
        assert!(Instant::now() < end, "the request is not given up");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    // And it is back.
    mood.store(GOOD, Relaxed);
    assert_eq!(sync(&mut c, "office").await["state"], "unchanged");
    let l = works(&mut c, "again").await;
    assert_eq!(l["status"], "current", "{l}");
    assert_ne!(l["time"]["fetched"], fetched);
}
