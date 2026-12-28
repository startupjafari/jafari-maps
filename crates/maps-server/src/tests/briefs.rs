//! The brief of the morning over HTTP. The sources are test ones; the hour is
//! made to come by hand.

use super::events::{add, blocking, definition, install, server};
use super::fields::forecast_file;
use super::*;
use crate::App;
use crate::store::{AuditEvent, now};
use std::sync::Arc;

pub(super) const PLAN: &str = "/api/v1/briefs/plan";

pub(super) async fn make(app: &Arc<App>) -> usize {
    let app = app.clone();
    blocking(move || app.make_briefs().unwrap()).await
}

/// As if the hour had come for everybody.
pub(super) fn hour_comes(s: &TestServer) {
    let c = rusqlite::Connection::open(database(s)).unwrap();
    c.execute("UPDATE brief_plans SET next = 0", []).unwrap();
}
fn database(s: &TestServer) -> std::path::PathBuf {
    s.handle.app.config.state_dir.join("maps.db")
}

pub(super) fn plan(places: bool, layers: &[&str]) -> Value {
    json!({"hour": 7, "offset_minutes": 300, "zone": "Asia/Almaty", "places": places,
        "layers": layers})
}

#[tokio::test(flavor = "multi_thread")]
async fn a_brief_is_made_at_its_hour_and_seen_by_its_owner_only() {
    let s = server().await;
    let mut owner = s.org("owner").await;
    let mut viewer = s.user(&mut owner, "viewer", "viewer").await;
    let mut other = s.org("other").await;
    let mut anybody = s.client();
    let t = now();
    add(&s, definition("a", "fire", 1), true).await;
    // Has brought nothing yet.
    add(&s, definition("b", "earthquake", 1), true).await;
    install(
        &s,
        "a",
        t,
        &[
            ("near", 100, 76.1, 60.0),
            ("nearer", 200, 76.05, 60.0),
            ("old", 2 * 86_400, 76.0, 500.0),
        ],
    )
    .await;
    for (name, at) in [("Склад", [76.0, 43.0]), ("Далеко", [60.0, 50.0])] {
        let r = viewer
            .post("/api/v1/places", json!({"name": name, "position": at}))
            .await;
        assert_eq!(r.status, 201, "{r:?}");
    }

    assert_eq!(anybody.get(PLAN).await.status, 401);
    let r = viewer.get(PLAN).await;
    assert_eq!((r.status, &r.json()["plan"]), (200, &Value::Null));
    // A layer with a copy of one of the places, as a watch makes it.
    let copy = json!({"type": "FeatureCollection", "name": "Копия", "features": [
        {"type": "Feature", "properties": {"name": "Склад"},
         "geometry": {"type": "Point", "coordinates": [76.0, 43.0]}}],
        "access": {"role": "viewer", "users": null}});
    let r = owner.post("/api/v1/layers", copy).await;
    assert_eq!(r.status, 201, "{r:?}");
    let copy = r.json()["id"].as_str().unwrap().to_owned();
    let r = viewer.json("PUT", PLAN, plan(true, &[&copy])).await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(r.json()["plan"]["hour"], 7);
    // Its hour has not come yet.
    let app = s.handle.app.clone();
    assert_eq!(make(&app).await, 0);
    assert_eq!(viewer.get("/api/v1/briefs").await.json(), json!([]));

    hour_comes(&s);
    assert_eq!(make(&app).await, 1);
    assert_eq!(make(&app).await, 0, "once a day");
    let list = viewer.get("/api/v1/briefs").await.json();
    assert_eq!(list.as_array().unwrap().len(), 1, "{list}");
    let one = format!("/api/v1/briefs/{}", list[0]["day"].as_str().unwrap());
    let b = viewer.get(&one).await.json();
    assert_eq!(b["objects"], 2, "one place is not two");
    // There is no forecast on this server, and no data of earthquakes: that
    // is said by their absence, not by "nothing happened".
    assert_eq!(b["weather"], Value::Null);
    let kinds = b["events"].as_array().unwrap();
    assert_eq!(kinds.len(), 1, "{b}");
    assert_eq!(
        (&kinds[0]["kind"], &kinds[0]["objects"]),
        (&json!("fire"), &json!(1))
    );
    let hit = &kinds[0]["hits"][0];
    assert_eq!((&hit["name"], &hit["events"]), (&json!("Склад"), &json!(2)));
    assert_eq!(hit["event"]["object"], "nearer");
    let km = hit["km"].as_f64().unwrap();
    assert!((km - 4.07).abs() < 0.1, "{km}");
    assert!(kinds[0]["sources"][0]["fetched"].is_string());
    assert!(kinds[0]["sources"][0]["status"].is_string());

    // Not even the owner of the organization sees it.
    for c in [&mut owner, &mut other] {
        assert_eq!(c.get(&one).await.status, 404);
        assert_eq!(c.get("/api/v1/briefs").await.json(), json!([]));
        assert_eq!(c.delete(PLAN).await.status, 404);
    }
    assert_eq!(anybody.get(&one).await.status, 401);

    // Neither names nor places stand open in the file, and the log is silent.
    let raw = std::fs::read(database(&s)).unwrap();
    let wal = std::fs::read(database(&s).with_extension("db-wal")).unwrap_or_default();
    for part in [&raw, &wal] {
        assert!(!part.windows(10).any(|w| w == "Склад".as_bytes()));
        assert!(!part.windows(11).any(|w| w == b"Asia/Almaty"));
    }
    let log = owner.get("/api/v1/audit").await.json().to_string();
    assert!(log.contains("brief.plan") && !log.contains("Almaty"));

    // With the plan goes everything that was made.
    assert_eq!(viewer.delete(PLAN).await.status, 204);
    assert_eq!(viewer.get(&one).await.status, 404);
    assert_eq!(viewer.delete(PLAN).await.status, 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_brief_has_the_weather_and_only_layers_that_may_be_seen() {
    let s = server().await;
    let mut owner = s.org("owner").await;
    let mut editor = s.user(&mut owner, "editor", "editor").await;
    let (app, file) = (s.handle.app.clone(), s.dir.path().join("f"));
    let t = now();
    blocking(move || {
        let id = "ecmwf-forecast";
        let engine = app.engine.clone().unwrap();
        let d = engine.source(id).unwrap().definition;
        std::fs::write(&file, forecast_file(&d, t - t % 3600)).unwrap();
        engine.import_layers(&[file], false).unwrap();
        let org = app.store.first_org().unwrap().unwrap();
        let e = AuditEvent::system("test");
        app.store.source_access_set(&org, id, None, e).unwrap();
        app.layers_changed();
    })
    .await;
    let mut layer = point_layer("Склады");
    layer["access"] = json!({"role": "editor", "users": null});
    let r = owner.post("/api/v1/layers", layer).await;
    assert_eq!(r.status, 201, "{r:?}");
    let id = r.json()["id"].as_str().unwrap().to_owned();
    let r = editor.json("PUT", PLAN, plan(false, &[&id])).await;
    assert_eq!(r.status, 200, "{r:?}");
    hour_comes(&s);
    let app = s.handle.app.clone();
    assert_eq!(make(&app).await, 1);
    let day = editor.get("/api/v1/briefs").await.json()[0]["day"]
        .as_str()
        .unwrap()
        .to_owned();
    let one = format!("/api/v1/briefs/{day}");
    let b = editor.get(&one).await.json();
    assert!(b["objects"].as_u64().unwrap() > 0, "{b}");
    let cell = &b["weather"]["cells"][0];
    let of = |k: &str| cell["outlook"][k].as_f64().unwrap();
    assert!(of("min") <= of("max"), "{b}");
    assert!(b["weather"]["fetched"].is_string());

    // The layer is closed to editors: the next brief is without it.
    let access = json!({"access": {"role": "admin", "users": null}});
    let path = format!("/api/v1/layers/{id}");
    assert_eq!(owner.json("PATCH", &path, access).await.status, 200);
    hour_comes(&s);
    assert_eq!(make(&app).await, 1);
    let b = editor.get(&one).await.json();
    assert_eq!((&b["objects"], &b["weather"]), (&json!(0), &Value::Null));
    // And it cannot be chosen any more, as if it did not exist.
    let r = editor.json("PUT", PLAN, plan(false, &[&id])).await;
    assert_eq!(r.status, 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plan_of_briefs_is_checked_and_old_ones_go() {
    let s = server().await;
    let mut owner = s.org("owner").await;
    for (key, bad) in [
        ("hour", json!(24)),
        ("offset_minutes", json!(900)),
        ("zone", json!("<b>")),
        ("zone", json!("")),
        ("places", json!(false)),
    ] {
        let mut p = plan(true, &[]);
        p[key] = bad;
        assert_eq!(owner.json("PUT", PLAN, p).await.status, 400, "{key}");
    }
    assert_eq!(owner.json("PUT", PLAN, plan(true, &[])).await.status, 200);
    hour_comes(&s);
    let app = s.handle.app.clone();
    assert_eq!(make(&app).await, 1);
    // A new hour keeps what was made.
    let mut later = plan(true, &[]);
    later["hour"] = json!(9);
    assert_eq!(owner.json("PUT", PLAN, later).await.status, 200);
    let count = |v: Value| v.as_array().unwrap().len();
    assert_eq!(count(owner.get("/api/v1/briefs").await.json()), 1);
    let c = rusqlite::Connection::open(database(&s)).unwrap();
    c.execute("UPDATE briefs SET created = created - 31 * 86400", [])
        .unwrap();
    drop(c);
    make(&app).await;
    assert_eq!(count(owner.get("/api/v1/briefs").await.json()), 0);
}
