//! Events, rules and alerts over HTTP. The sources are test ones, installed
//! from files; nobody is asked for anything.

use super::*;
use crate::App;
use crate::events::check::Seen;
use crate::store::{AuditEvent, now};
use dataengine::definition::{Definition, Format};
use std::sync::Arc;

pub(super) async fn server() -> TestServer {
    TestServer::with(|_, c| {
        c.sources = true;
        c.mode = crate::Mode::AirGapped;
        c.manage_data = true;
        // The tests say when the rules are compared.
        c.reload_interval = Duration::from_secs(3600);
    })
    .await
}

pub(super) fn definition(id: &str, kind: &str, rank: u8) -> Definition {
    serde_json::from_value(json!({
        "id": id, "names": {"ru": id}, "readiness": "ready",
        "license": {"id": "CC0-1.0", "attribution": format!("Net {id}"),
            "url": "https://example.org/l", "store": true, "redistribute": true},
        "group": "live", "theme": "tests", "color": "#112233", "icon": "dot",
        "shape": "point", "kind": "observation",
        "bbox": [46.0, 40.0, 88.0, 56.0],
        "schedule": {"every": "1h", "fresh_for": "2h", "at_least": "1m"},
        "mapping": {"records": "list", "id": "id", "lon": "lon", "lat": "lat",
            "name": {"ru": "name"}, "observed": ["t"], "observed_format": "unix",
            "props": [{"id": "power", "path": "p", "unit": "MW", "names": {"ru": "Мощность"}}]},
        "same_event": {"group": "test", "rank": rank, "within_seconds": 10, "within_km": 5.0},
        "event": {"kind": kind, "severity": {"path": "power",
            "steps": [[1.0, "info"], [50.0, "warning"], [300.0, "critical"]]}},
    }))
    .unwrap()
}

/// Id, seconds ago, longitude, power.
pub(super) type Row = (&'static str, i64, f64, f64);

pub(super) async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(f).await.unwrap()
}

/// Installs the rows as the next version; `t0` is the same in all of them.
pub(super) async fn install(s: &TestServer, id: &str, t0: i64, rows: &[Row]) {
    let list: Vec<Value> = rows
        .iter()
        .map(|(id, ago, lon, p)| {
            json!({"id": id, "t": t0 - ago, "lon": lon, "lat": 43.0, "p": p,
                "name": format!("Test {id}")})
        })
        .collect();
    let (app, id) = (s.handle.app.clone(), id.to_owned());
    let raw = s.dir.path().join("raw.json");
    std::fs::write(&raw, json!({ "list": list }).to_string()).unwrap();
    blocking(move || {
        let engine = app.engine.as_ref().unwrap();
        let run = engine.import_file(&id, Format::Json, &raw).unwrap();
        assert_eq!(run.state, dataengine::RunState::Done, "{run:?}");
        app.layers_changed();
    })
    .await;
}

pub(super) async fn add(s: &TestServer, d: Definition, public: bool) {
    let app = s.handle.app.clone();
    blocking(move || {
        app.engine.as_ref().unwrap().add(d.clone()).unwrap();
        if public {
            let org = app.store.first_org().unwrap().unwrap();
            let e = AuditEvent::system("test");
            app.store.source_access_set(&org, &d.id, None, e).unwrap();
        }
        app.layers_changed();
    })
    .await;
}

/// One round of the comparison, and a second one that must change nothing.
async fn round(app: &Arc<App>) {
    let app = app.clone();
    blocking(move || {
        app.check_events(&mut Seen::default()).unwrap();
        app.check_events(&mut Seen::default()).unwrap();
    })
    .await;
}

fn ids(v: &Value) -> Vec<String> {
    let all = v.as_array().unwrap().iter();
    all.map(|e| {
        format!(
            "{}/{}",
            e["source"].as_str().unwrap(),
            e["object"].as_str().unwrap()
        )
    })
    .collect()
}

pub(super) async fn alerts(c: &mut Client, state: &str) -> Value {
    let r = c.get(&format!("/api/v1/alerts?state={state}")).await;
    assert_eq!(r.status, 200, "{r:?}");
    r.json()["alerts"].clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_feed_is_what_the_sources_say() {
    let s = server().await;
    let mut owner = s.org("owner").await;
    let mut anybody = s.client();
    let t = now();
    add(&s, definition("a", "fire", 1), true).await;
    add(&s, definition("b", "fire", 2), true).await;
    add(&s, definition("hidden", "internal", 3), false).await;
    let empty = anybody.get("/api/v1/events").await.json();
    assert_eq!(empty["events"], json!([]));
    install(
        &s,
        "a",
        t,
        &[
            ("a1", 100, 76.0, 60.0),
            ("a2", 300, 77.0, 5.0),
            ("weak", 1, 77.0, 0.5),
        ],
    )
    .await;
    // b1 is a1 once more, and stronger than there.
    install(
        &s,
        "b",
        t,
        &[("b1", 104, 76.01, 310.0), ("b2", 200, 80.0, 70.0)],
    )
    .await;
    install(&s, "hidden", t, &[("h", 50, 76.0, 400.0)]).await;

    let r = anybody.get("/api/v1/events").await.json();
    assert_eq!(ids(&r["events"]), ["a/a1", "b/b2", "a/a2"]);
    let e = &r["events"][0];
    assert_eq!(
        (&e["severity"], &e["value"]),
        (&json!("warning"), &json!(60.0))
    );
    assert_eq!(e["also"], json!([{"source": "b", "object": "b1"}]));
    assert_eq!(
        (&e["kind"], &e["position"]),
        (&json!("fire"), &json!([76.0, 43.0]))
    );
    let r = owner.get("/api/v1/events").await.json();
    assert_eq!(ids(&r["events"])[0], "hidden/h");

    // An event is not lost because the record before it does not pass.
    let get = async |c: &mut Client, q: &str| {
        let r = c.get(&format!("/api/v1/events?{q}")).await;
        assert_eq!(r.status, 200, "{q}: {r:?}");
        r.json()
    };
    let r = get(&mut anybody, "severity=critical").await;
    assert_eq!(ids(&r["events"]), ["b/b1"]);
    let r = get(&mut anybody, "bbox=79,42,81,44&kinds=fire,flood").await;
    assert_eq!(ids(&r["events"]), ["b/b2"]);
    let r = get(&mut anybody, "kinds=air").await;
    assert_eq!(r["events"], json!([]));
    let since = crate::api::time(t - 150);
    let r = get(&mut anybody, &format!("since={since}")).await;
    assert_eq!(ids(&r["events"]), ["a/a1"]);
    // Page by page.
    let (mut all, mut after) = (Vec::new(), String::new());
    loop {
        let r = get(&mut owner, &format!("limit=1{after}")).await;
        all.extend(ids(&r["events"]));
        match r["next"].as_str() {
            Some(n) => after = format!("&after={n}"),
            None => break,
        }
    }
    assert_eq!(all, ["hidden/h", "a/a1", "b/b2", "a/a2"]);
    for bad in [
        "bbox=1,2",
        "kinds=war",
        "since=now",
        "severity=x",
        "limit=0",
        "after=1",
    ] {
        let r = anybody.get(&format!("/api/v1/events?{bad}")).await;
        assert_eq!(r.status, 400, "{bad}");
    }

    let sum = anybody.get("/api/v1/events/summary").await.json();
    assert_eq!(
        sum["kinds"],
        json!({"fire": {"info": 1, "warning": 2, "critical": 0}})
    );
    let source = |id: &str| {
        let all = sum["sources"].as_array().unwrap();
        all.iter().find(|s| s["id"] == id).cloned()
    };
    assert!(source("hidden").is_none());
    let a = source("a").unwrap();
    assert_eq!(a["rule"]["steps"][1], json!([50.0, "warning"]));
    assert_eq!(
        (&a["rule"]["unit"], &a["status"]),
        (&json!("MW"), &json!("local"))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn many_events_are_groups_on_the_map() {
    let s = server().await;
    s.org("owner").await;
    let mut anybody = s.client();
    let mut d = definition("a", "fire", 1);
    d.bbox = [-180.0, -90.0, 180.0, 90.0];
    add(&s, d, true).await;
    let t = now();
    install(
        &s,
        "a",
        t,
        &[
            ("w", 10, -179.9, 60.0),
            ("e", 20, 179.9, 5.0),
            ("near1", 30, 76.0, 5.0),
            ("near2", 40, 76.01, 400.0),
        ],
    )
    .await;
    let mut get = async |path: &str| {
        let r = anybody.get(&format!("/api/v1/events{path}")).await;
        assert_eq!(r.status, 200, "{path}: {r:?}");
        r.json()
    };
    let r = get("/marks?zoom=5").await;
    let marks = r["marks"].as_array().unwrap();
    assert_eq!(
        marks.iter().map(|m| m["n"].as_u64().unwrap()).sum::<u64>(),
        4
    );
    assert_eq!(r["grid"], json!({"zoom": 5, "among": 2}));
    let group = marks.iter().find(|m| m["n"] == 2).unwrap();
    assert_eq!(group["by"], json!({"info": 1, "critical": 1}));
    assert!(group["event"].is_null() && group["bounds"].is_array());
    // A window over the 180th meridian, for the map and for the list.
    let over = "bbox=170,30,-170,50";
    let r = get(&format!("/marks?zoom=5&{over}")).await;
    let mut lone: Vec<_> = r["marks"].as_array().unwrap().iter().collect();
    lone.sort_by_key(|m| m["event"]["object"].to_string());
    assert_eq!(lone.len(), 2);
    assert_eq!(lone[0]["event"]["object"], "e");
    assert_eq!(lone[1]["event"]["severity"], "warning");
    let r = get(&format!("?{over}")).await;
    assert_eq!(ids(&r["events"]), ["a/w", "a/e"]);
    let r = get(&format!("/summary?{over}")).await;
    assert_eq!(r["kinds"]["fire"]["warning"], 1);
    let r = get("/marks?zoom=18&severity=critical").await;
    assert_eq!(r["marks"][0]["event"]["object"], "near2");
    for bad in ["zoom=99", "zoom=1&bbox=1,2", ""] {
        let r = anybody.get(&format!("/api/v1/events/marks?{bad}")).await;
        assert_eq!(r.status, 400, "{bad}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rule_tells_once() {
    let s = server().await;
    let mut owner = s.org("owner").await;
    let mut editor = s.user(&mut owner, "editor", "editor").await;
    let mut viewer = s.user(&mut owner, "viewer", "viewer").await;
    let mut other = s.org("other").await;
    let t = now();
    add(&s, definition("a", "fire", 1), true).await;
    add(&s, definition("b", "fire", 2), true).await;
    let old = ("old", 3 * 86_400, 76.0, 500.0);
    install(
        &s,
        "a",
        t,
        &[("x", 100, 76.0, 60.0), old, ("far", 1, 80.0, 60.0)],
    )
    .await;
    let square = json!([[75.5, 42.5], [76.5, 42.5], [76.5, 43.5], [75.5, 43.5]]);
    let rule = json!({"name": "Склад", "kinds": ["fire"], "severity": "warning",
        "area": {"polygon": square}});
    let r = editor.post("/api/v1/watches", rule.clone()).await;
    assert_eq!(r.status, 201, "{r:?}");
    let watch = r.json()["id"].as_str().unwrap().to_owned();
    assert_eq!(viewer.post("/api/v1/watches", rule).await.status, 403);
    let app = s.handle.app.clone();
    round(&app).await;
    let open = alerts(&mut viewer, "open").await;
    assert_eq!(ids(&open), ["a/x"], "not the old one, not the far one");
    assert_eq!(open[0]["watch"]["name"], "Склад");
    // Another organization has neither the rule nor its alerts.
    assert_eq!(alerts(&mut other, "all").await, json!([]));
    assert_eq!(other.get("/api/v1/watches").await.json(), json!([]));
    let path = format!("/api/v1/watches/{watch}");
    assert_eq!(
        other
            .json("PATCH", &path, json!({"name": "x"}))
            .await
            .status,
        404
    );
    assert_eq!(other.delete(&path).await.status, 404);
    let ack = format!("/api/v1/alerts/{}/ack", open[0]["id"].as_str().unwrap());
    assert_eq!(other.post(&ack, json!({})).await.status, 404);
    assert_eq!(viewer.post(&ack, json!({})).await.status, 403);

    // The same fire in the other source is the same alert.
    install(&s, "b", t, &[("y", 103, 76.01, 400.0)]).await;
    round(&app).await;
    assert_eq!(ids(&alerts(&mut viewer, "all").await), ["a/x"]);

    // Acknowledged once; the first one stays.
    let r = editor.post(&ack, json!({})).await.json();
    assert_eq!(r["acknowledged"]["by"], "editor");
    let again = owner.post(&ack, json!({})).await.json();
    assert_eq!(again["acknowledged"], r["acknowledged"]);
    assert_eq!(alerts(&mut viewer, "open").await, json!([]));

    // It grows: open again. Then it is over, and then it is another one.
    install(&s, "a", t, &[("x", 100, 76.0, 301.0), old]).await;
    round(&app).await;
    let open = alerts(&mut viewer, "open").await;
    assert_eq!(
        (&open[0]["severity"], ids(&open)),
        (&json!("critical"), vec!["a/x".into()])
    );
    assert!(open[0]["raised"].is_string());
    install(&s, "b", t, &[("y", 103, 76.01, 20.0)]).await;
    install(&s, "a", t, &[("x", 100, 76.0, 10.0), old]).await;
    round(&app).await;
    let all = alerts(&mut viewer, "all").await;
    assert!(all[0]["ended"].is_string(), "{all}");
    install(&s, "a", t, &[("x", 100, 76.0, 301.0)]).await;
    round(&app).await;
    let all = alerts(&mut viewer, "all").await;
    assert_eq!(
        (all.as_array().unwrap().len(), &all[0]["ended"]),
        (1, &Value::Null)
    );
    install(&s, "a", t, &[("x", 90, 76.0, 2.0)]).await;
    round(&app).await;
    install(&s, "a", t, &[("x", 80, 76.0, 70.0)]).await;
    round(&app).await;
    assert_eq!(
        alerts(&mut viewer, "all").await.as_array().unwrap().len(),
        2
    );

    // A hidden source hides its alerts as well.
    let hide = json!({"access": {"role": "admin"}});
    let r = owner.json("PATCH", "/api/v1/sources/a", hide).await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(alerts(&mut viewer, "all").await, json!([]));
    assert_eq!(viewer.get("/api/v1/alerts").await.json()["open"], 0);
    assert_eq!(editor.post(&ack, json!({})).await.status, 404);
    assert_eq!(alerts(&mut owner, "all").await.as_array().unwrap().len(), 2);

    // What was done is in the log, without the name and the area.
    assert_eq!(editor.delete(&path).await.status, 204);
    assert_eq!(alerts(&mut owner, "all").await, json!([]));
    let log = owner.get("/api/v1/audit?limit=500").await;
    let log = String::from_utf8_lossy(&log.body).into_owned();
    for action in ["watch.create", "watch.delete", "alert.ack"] {
        assert!(log.contains(action), "{action}");
    }
    assert!(!log.contains("Склад") && !log.contains("75.5"));
}

#[tokio::test(flavor = "multi_thread")]
async fn rules_around_a_layer_and_what_is_near() {
    let s = server().await;
    let mut owner = s.org("owner").await;
    let mut viewer = s.user(&mut owner, "viewer", "viewer").await;
    let mut other = s.org("other").await;
    let t = now();
    add(&s, definition("a", "fire", 1), true).await;
    // The depot is at 76.945, 43.239: 27 km from the first, 420 from the other.
    install(
        &s,
        "a",
        t,
        &[("near", 10, 76.95, 60.0), ("far", 10, 82.0, 60.0)],
    )
    .await;
    let layer = owner
        .post("/api/v1/layers", point_layer("Depots"))
        .await
        .json();
    let layer = layer["id"].as_str().unwrap().to_owned();
    let rule = |km: f64| json!({"name": "R", "severity": "info", "area": {"layer": layer, "radius_km": km}});
    let r = other.post("/api/v1/watches", rule(50.0)).await;
    assert_eq!(r.status, 400, "somebody else's layer");
    for bad in [0.0, 501.0] {
        assert_eq!(owner.post("/api/v1/watches", rule(bad)).await.status, 400);
    }
    let watch = owner.post("/api/v1/watches", rule(50.0)).await.json();
    let app = s.handle.app.clone();
    round(&app).await;
    assert_eq!(ids(&alerts(&mut owner, "open").await), ["a/near"]);
    // Who may not see the layer is not told where it is.
    let set = |role: &str| json!({"access": {"role": role, "users": null}});
    let path = format!("/api/v1/layers/{layer}");
    assert_eq!(
        alerts(&mut viewer, "open").await.as_array().unwrap().len(),
        1
    );
    assert_eq!(owner.json("PATCH", &path, set("admin")).await.status, 200);
    let r = viewer.get("/api/v1/alerts?state=open").await.json();
    assert_eq!((&r["alerts"], &r["open"]), (&json!([]), &json!(0)));
    assert_eq!(
        alerts(&mut owner, "open").await.as_array().unwrap().len(),
        1
    );
    assert_eq!(owner.json("PATCH", &path, set("viewer")).await.status, 200);

    let near = "/api/v1/events/a/near/nearby?radius_km=50";
    let r = viewer.get(near).await.json();
    assert_eq!(r["layers"][0]["name"], "Depots");
    let o = &r["layers"][0]["objects"][0];
    let km = o["distance_km"].as_f64().unwrap();
    assert!((26.0..27.5).contains(&km), "{km}");
    let r = other.get(&format!("{near}&layers={layer}")).await.json();
    assert_eq!(r["layers"], json!([]), "not even its id");
    let r = viewer
        .get(&format!("{near}&layers=a,education,nothing"))
        .await
        .json();
    assert_eq!(r["layers"].as_array().unwrap().len(), 2, "{r}");
    assert_eq!(r["layers"][0]["objects"][0]["id"], "near");
    let r = viewer.get("/api/v1/events/a/none/nearby?radius_km=5").await;
    assert_eq!(r.status, 404);
    let mut key = s.key(&mut owner, json!({"scopes": ["layers:read"]})).await;
    assert_eq!(key.get(near).await.code(), "scope_missing");
    let mut key = s
        .key(&mut owner, json!({"scopes": ["layers:read", "search"]}))
        .await;
    assert_eq!(key.get(near).await.status, 200);

    // Without the layer nothing is compared, and the list says why.
    let path = format!("/api/v1/layers/{layer}");
    assert_eq!(owner.delete(&path).await.status, 204);
    round(&app).await;
    let list = owner.get("/api/v1/watches").await.json();
    assert_eq!(
        (&list[0]["id"], &list[0]["layer_missing"]),
        (&watch["id"], &json!(true))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn too_many_alerts_and_rules() {
    let s = TestServer::with(|_, c| {
        c.sources = true;
        c.mode = crate::Mode::AirGapped;
        c.reload_interval = Duration::from_secs(3600);
        c.limits.alerts_per_watch = 2;
        c.limits.watches_per_org = 1;
    })
    .await;
    let mut owner = s.org("owner").await;
    let t = now();
    add(&s, definition("a", "fire", 1), true).await;
    let rows = [
        ("i", 1, 70.0, 2.0),
        ("w", 2, 71.0, 60.0),
        ("c", 3, 72.0, 400.0),
    ];
    install(&s, "a", t, &rows).await;
    let rule = json!({"name": "R", "severity": "info"});
    assert_eq!(
        owner.post("/api/v1/watches", rule.clone()).await.status,
        201
    );
    let r = owner.post("/api/v1/watches", rule).await;
    assert_eq!((r.status, r.code().as_str()), (409, "quota_exceeded"));
    round(&s.handle.app.clone()).await;
    // The most serious ones.
    let open = alerts(&mut owner, "open").await;
    assert_eq!(ids(&open), ["a/w", "a/c"]);
    assert_eq!(owner.get("/api/v1/watches").await.json()[0]["skipped"], 1);
}

/// The descriptions that come with the program are read as events.
#[test]
fn built_in_sources_have_events() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../dataengine/sources");
    let mut kinds = std::collections::BTreeMap::<String, usize>::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let text = std::fs::read_to_string(e.unwrap().path()).unwrap();
        let Some((_, event)) = text.split_once("\n[event]\nkind = \"") else {
            continue;
        };
        let kind = event.split('"').next().unwrap();
        *kinds.entry(kind.into()).or_default() += 1;
    }
    let kinds: Vec<_> = kinds.into_iter().collect();
    let want = [
        ("air", 2),
        ("earthquake", 2),
        ("fire", 4),
        ("storm", 1),
        ("volcano", 1),
        ("weather", 2),
    ];
    assert_eq!(kinds, want.map(|(k, n)| (k.to_owned(), n)));
}
