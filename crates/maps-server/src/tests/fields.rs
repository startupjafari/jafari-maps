//! Pictures by days and numbers of a forecast over HTTP.

use super::*;
use crate::store::{AuditEvent, LayerAccess, Role};
use base64::Engine as _;
use dataengine::grid;
use std::time::Instant;

const HLS: &str = "/api/v1/sources/gibs-hls";
const S30: &str = "HLS_S30_Nadir_BRDF_Adjusted_Reflectance";
/// The tile of Astana in the zoom 8.
const HOME: (u8, u32, u32) = (8, 178, 85);

/// A picture of one color; the engine wants whole ones.
fn picture(n: u8) -> Vec<u8> {
    use std::io::Write;
    let row = [&[0][..], &[n, n, n, 255].repeat(256)].concat();
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    z.write_all(&row.repeat(256)).unwrap();
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    for (name, body) in [
        (b"IHDR", vec![0, 0, 1, 0, 0, 0, 1, 0, 8, 6, 0, 0, 0]),
        (b"IDAT", z.finish().unwrap()),
        (b"IEND", vec![]),
    ] {
        out.extend((body.len() as u32).to_be_bytes());
        let body = [&name[..], &body].concat();
        let mut c = flate2::Crc::new();
        c.update(&body);
        out.extend(body);
        out.extend(c.sum().to_be_bytes());
    }
    out
}

type Tile<'a> = (&'a str, (u8, u32, u32), Vec<u8>);

fn database(days: &[Tile]) -> Vec<u8> {
    let f = tempfile::NamedTempFile::new().unwrap();
    let c = rusqlite::Connection::open(f.path()).unwrap();
    c.execute_batch(
        "CREATE TABLE tiles(layer TEXT, date TEXT, z INT, x INT, y INT, data BLOB,
             PRIMARY KEY(layer, date, z, x, y)) WITHOUT ROWID",
    )
    .unwrap();
    for (date, (z, x, y), data) in days {
        c.execute(
            "INSERT INTO tiles VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            rusqlite::params![S30, date, z, x, y, data],
        )
        .unwrap();
    }
    drop(c);
    std::fs::read(f.path()).unwrap()
}

async fn upload(c: &mut Client, file: &str, data: Vec<u8>) {
    let body = json!({ "file": file, "bytes": data.len() });
    let r = c.post("/api/v1/data/uploads", body).await;
    assert_eq!(r.status, 201, "{r:?}");
    let path = format!(
        "/api/v1/data/uploads/{}?offset=0",
        r.json()["id"].as_str().unwrap()
    );
    let r = c.send("PUT", &path, "application/octet-stream", data).await;
    assert_eq!(r.status, 200, "{r:?}");
}

/// Installs the file and gives the finished job.
async fn install(c: &mut Client, file: &str) -> Value {
    let body = json!({ "kind": "pictures", "file": file, "source": "gibs-hls" });
    let r = c.post("/api/v1/data/jobs", body).await;
    assert_eq!(r.status, 202, "{r:?}");
    let id = r.json()["id"].clone();
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        let all = c.get("/api/v1/data/jobs").await.json();
        let list = all.as_array().unwrap();
        let j = list.iter().find(|j| j["id"] == id).unwrap();
        if !["queued", "running"].contains(&j["state"].as_str().unwrap()) {
            return j.clone();
        }
        assert!(Instant::now() < end, "{j}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

fn tile(version: u64, (z, x, y): (u8, u32, u32)) -> String {
    format!("{HLS}/images/{version}/{z}/{x}/{y}")
}

#[tokio::test(flavor = "multi_thread")]
async fn pictures_of_a_file_by_days() {
    let s = TestServer::with(|_, c| {
        c.sources = true;
        c.mode = crate::Mode::AirGapped;
        c.limits.ip_per_min = 0;
        c.public_access = true;
        c.manage_data = true;
    })
    .await;
    let mut owner = s.org("owner").await;
    let mut anybody = s.client();
    let near = (8, HOME.1 + 1, HOME.2);
    let days = database(&[
        ("2021-06-28", HOME, picture(1)),
        ("2024-07-01", near, picture(2)),
    ]);
    upload(&mut owner, "hls.sqlite", days).await;
    upload(&mut owner, "bad.sqlite", b"<html>".repeat(100)).await;

    let l = owner.get("/api/v1/data/pictures").await.json();
    assert_eq!(
        (&l[0]["file"], &l[0]["error"]),
        (&json!("bad.sqlite"), &json!("bad_format"))
    );
    assert_eq!(l[1]["sources"], json!(["gibs-hls"]));
    let part = &l[1]["layers"][0];
    assert_eq!(
        (&part["days"], &part["tiles"], &part["first"], &part["last"]),
        (
            &json!(2),
            &json!(2),
            &json!("2021-06-28"),
            &json!("2024-07-01")
        )
    );
    // Databases are not packages.
    assert_eq!(owner.get("/api/v1/data/packages").await.json(), json!([]));
    assert_eq!(anybody.get("/api/v1/data/pictures").await.status, 401);

    let j = install(&mut owner, "bad.sqlite").await;
    assert_eq!(
        (&j["state"], &j["error"]),
        (&json!("failed"), &json!("bad_format"))
    );
    let j = install(&mut owner, "hls.sqlite").await;
    assert_eq!(
        (&j["state"], &j["done"]),
        (&json!("done"), &j["total"]),
        "{j}"
    );
    let h = owner.get("/api/v1/data/history").await.json();
    assert_eq!(
        (&h[0]["target"], &h[0]["package"]),
        (&json!("gibs-hls"), &json!("hls.sqlite"))
    );

    // It is in the catalogue with its days, without a word about the network.
    let c = anybody.get("/api/v1/catalog").await.json();
    let layers = c["layers"].as_array().unwrap();
    let l = layers.iter().find(|l| l["id"] == "gibs-hls").unwrap();
    assert_eq!(l["raster"]["dated"], "day");
    assert_eq!(l["raster"]["places"], true);
    assert_eq!(l["raster"]["detail"]["max_zoom"], 12);
    assert_eq!(
        l["raster"]["versions"],
        json!([{"version": 2, "at": "2024-07-01", "current": true},
               {"version": 1, "at": "2021-06-28", "current": false}])
    );
    let at = |lon, lat| format!("{HLS}/dates?lon={lon}&lat={lat}");
    let d = anybody.get(&at(71.45, 51.17)).await.json();
    assert_eq!(d["days"].as_array().unwrap().len(), 1);
    assert_eq!(
        (&d["days"][0]["at"], &d["days"][0]["zoom"]),
        (&json!("2021-06-28"), &json!(8))
    );
    let d = anybody.get(&format!("{HLS}/dates")).await.json();
    assert_eq!(d["days"].as_array().unwrap().len(), 2);
    for q in ["?lon=1", "?lon=200&lat=1", "?lon=a&lat=1"] {
        assert_eq!(anybody.get(&format!("{HLS}/dates{q}")).await.status, 400);
    }
    let other = "/api/v1/sources/ecmwf-forecast/dates";
    assert_eq!(anybody.get(other).await.status, 404);

    // The picture says its own day.
    let r = anybody.get(&tile(2, HOME)).await;
    assert_eq!((r.status, r.header("x-picture-day")), (200, "2021-06-28"));
    assert_eq!(r.header("cache-control"), "public, max-age=86400");
    assert_eq!(r.body, picture(1));
    assert_eq!(anybody.get(&tile(1, near)).await.status, 204);
    assert_eq!(anybody.get(&tile(9, HOME)).await.status, 404);

    // Only for some: days and pictures are closed together.
    let app = s.handle.app.clone();
    tokio::task::spawn_blocking(move || {
        let org = app.store.first_org().unwrap().unwrap();
        let some = LayerAccess {
            role: Role::Viewer,
            users: None,
        };
        let e = AuditEvent::system("test");
        app.store
            .source_access_set(&org, "gibs-hls", Some(&some), e)
            .unwrap();
        app.layers_changed();
    })
    .await
    .unwrap();
    assert_eq!(anybody.get(&tile(1, HOME)).await.status, 404);
    assert_eq!(anybody.get(&format!("{HLS}/dates")).await.status, 404);
    let r = owner.get(&tile(1, HOME)).await;
    assert_eq!(
        (r.status, r.header("cache-control")),
        (200, "private, max-age=600")
    );

    // Without a network no day can be asked for; a wrong one is an error.
    let sync = format!("{HLS}/sync");
    let r = owner.post(&sync, json!({"day": "<b>"})).await;
    assert_eq!(r.status, 400);
    let r = owner.post(&sync, json!({"day": "2024-07-01"})).await;
    assert_eq!(r.status, 409, "{r:?}");
    let r = owner
        .send("DELETE", "/api/v1/data/packages/hls.sqlite", "", vec![])
        .await;
    assert_eq!(r.status, 204);
}

/// One time of the part of the world with Kazakhstan, as a package brings it.
pub(super) fn forecast_file(d: &dataengine::definition::Definition, run: i64) -> String {
    let g = d.grid.as_ref().unwrap();
    let at = run + 6 * 3600;
    let mut out = vec![
        json!({"schema": 3, "version": 5, "base": null, "observed": run,
        "fetched": run, "definition": d}),
    ];
    // Not the tiers of clouds: nobody has asked for them.
    for f in g.fields.iter().filter(|f| !f.extra) {
        let row = |j: i16| (0..10).map(move |i| i * 7 - j * 11);
        let plane: Vec<i16> = (0..7).flat_map(row).collect();
        let body = grid::Body {
            run,
            at,
            from: if f.lasts() { at - 3600 } else { at },
            west: 45.0,
            north: 60.0,
            step: [5.0, 5.0],
            columns: 10,
            rows: 7,
            precision: f.precision,
            planes: vec![plane; f.planes()],
        };
        let data = base64::engine::general_purpose::STANDARD.encode(body.encode());
        out.push(json!({"grid": {"id": grid::item_id(&f.id, at, 13), "data": data}}));
    }
    out.push(json!({"end": {"put": out.len() - 1, "del": 0}}));
    out.iter().map(|l| format!("{l}\n")).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn numbers_of_a_field_are_those_of_the_forecast() {
    let s = TestServer::with(|_, c| {
        c.sources = true;
        c.mode = crate::Mode::AirGapped;
        c.limits.ip_per_min = 0;
        c.public_access = true;
        c.manage_data = true;
    })
    .await;
    let mut owner = s.org("owner").await;
    let mut anybody = s.client();
    let now = crate::store::now();
    let run = now - now % 86_400;
    let app = s.handle.app.clone();
    let file = s.dir.path().join("f");
    let id = "ecmwf-forecast";
    tokio::task::spawn_blocking(move || {
        let engine = app.engine.clone().unwrap();
        let d = engine.source(id).unwrap().definition;
        std::fs::write(&file, forecast_file(&d, run)).unwrap();
        engine.import_layers(&[file], false).unwrap();
        let org = app.store.first_org().unwrap().unwrap();
        let e = AuditEvent::system("test");
        app.store.source_access_set(&org, id, None, e).unwrap();
        app.layers_changed();
    })
    .await
    .unwrap();

    let c = anybody.get("/api/v1/catalog").await.json();
    let layers = c["layers"].as_array().unwrap();
    let find = |x: &str| layers.iter().find(|l| l["id"] == format!("{id}_{x}"));
    let gusts = &find("gusts").unwrap()["raster"];
    let time = crate::api::time(run + 6 * 3600);
    let since = crate::api::time(run + 5 * 3600);
    assert_eq!(gusts["times"], json!([{"at": time, "since": since}]));
    assert_eq!(gusts["field"], "gusts");
    assert!(find("humidity").is_some() && find("clouds-low").is_none());

    let url = |f: &str, q: &str| format!("/api/v1/sources/{id}/fields/5/{f}?time={time}&{q}");
    let r = anybody.get(&url("wind", "bbox=50,41,85,55&size=16")).await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(r.header("content-type"), "application/x-jafari-field");
    let etag = r.header("etag").to_owned();
    let b = &r.body;
    assert_eq!((&b[..4], b[4]), (&b"JFL1"[..], 2));
    let int = |i: usize| i16::from_le_bytes([b[i], b[i + 1]]);
    let (columns, rows) = (int(40) as usize, int(42) as usize);
    assert_eq!((columns, rows), (16, 6));
    assert_eq!(b.len(), 48 + 2 * 2 * columns * rows);
    let scale = f64::from(f32::from_le_bytes(b[44..48].try_into().unwrap()));
    for (i, j) in [(0, 0), (15, 0), (7, 3), (15, 5)] {
        let lon = 50.0 + 35.0 * i as f64 / 15.0;
        let lat = 55.0 - 14.0 * j as f64 / 5.0;
        let q = format!("/api/v1/sources/{id}/forecast?lon={lon}&lat={lat}");
        let f = anybody.get(&q).await.json();
        let told = f["times"][0]["values"]["wind"]["value"].as_f64().unwrap();
        let at = |plane: usize| {
            let n = (plane * rows + j) * columns + i;
            f64::from(int(48 + 2 * n)) * scale
        };
        assert!((at(0).hypot(at(1)) - told).abs() < 0.11, "{i} {j}: {told}");
        let fields = f["fields"].as_array().unwrap();
        let humidity = fields.iter().find(|f| f["id"] == "humidity").unwrap();
        assert_eq!(humidity["calculated"], true);
        assert!(fields.iter().all(|f| f["id"] != "clouds-low"));
    }

    let mut again = s.client().header("if-none-match", &etag);
    let r = again.get(&url("wind", "bbox=50,41,85,55&size=16")).await;
    assert_eq!(r.status, 304);
    // Another part of the world is not here.
    let r = anybody.get(&url("wind", "bbox=-50,41,-40,55")).await;
    assert_eq!(r.status, 204);
    let field = |f: &str, q: &str| url(f, q);
    for (u, status) in [
        (field("nothing", "bbox=50,41,85,55"), 404),
        (field("wind", "bbox=50,41,85"), 400),
        (field("wind", "bbox=85,41,50,55"), 400),
        (field("wind", "bbox=50,41,85,NaN"), 400),
        (field("wind", "bbox=50,41,85,55&size=5000"), 400),
        (field("wind", ""), 400),
    ] {
        assert_eq!(anybody.get(&u).await.status, status, "{u}");
    }

    // How deep the next ones are.
    let me = format!("/api/v1/sources/{id}");
    let set = |m: Value| json!({ "model": m });
    let r = owner
        .json("PATCH", &me, set(json!({"hours": 144, "extra": true})))
        .await;
    assert_eq!(r.status, 200, "{r:?}");
    let m = &r.json()["model"];
    assert_eq!(
        (&m["hours"], &m["most"], &m["extra"]),
        (&json!(144), &json!(360), &json!(true))
    );
    let r = owner.json("PATCH", &me, set(json!({"hours": 145}))).await;
    assert_eq!((r.status, r.code().as_str()), (400, "invalid_source"));
    let r = owner.json("PATCH", &me, set(Value::Null)).await;
    assert_eq!(r.json()["model"]["hours"], 96);
}
