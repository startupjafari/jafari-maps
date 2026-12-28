//! A storm and what belongs to it: one mark, one number, one event.

use super::sources::{Site, add, definition, server, sync};
use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn a_storm_is_one_with_its_way() {
    let site = Site::new().await;
    let now = crate::store::now();
    let part = |id: &str, part: &str, geometry: Value| json!({"id": id, "part": part, "name": "Nolo", "t": now - 60, "geometry": geometry});
    let line = |to: [f64; 2]| json!({"type": "LineString", "coordinates": [[70.0, 48.0], to]});
    let mut storm = part(
        "a",
        "h1",
        json!({"type": "Point", "coordinates": [70.0, 48.0]}),
    );
    storm["wind"] = json!(35);
    let all = json!({"list": [
        storm,
        part("a-behind", "behind", line([60.0, 45.0])),
        // Too short to be drawn from afar.
        part("a-ahead", "ahead", line([70.4, 48.2])),
    ]});
    site.put("/list", all.to_string());
    let mut d = definition("storms", &site.url("/list"));
    let of = |id: &str, part: bool, dashed: bool| json!({"id": id, "names": {"ru": id}, "color": "#112233", "part": part, "dashed": dashed});
    d["categories"] = json!([
        of("h1", false, false),
        of("behind", true, false),
        of("ahead", true, true)
    ]);
    d["event"] = json!({"kind": "storm", "severity": {"path": "wind",
        "steps": [[0.0, "info"], [17.0, "warning"], [33.0, "critical"]]}});
    d["mapping"] = json!({"records": "list", "id": "id", "geometry": "geometry", "category": "part",
        "name": {"ru": "name"}, "observed": ["t"], "observed_format": "unix",
        "props": [{"id": "wind", "path": "wind", "names": {"ru": "Ветер"}, "unit": "м/с"}]});
    let s = server(|_, _| ()).await;
    let mut c = s.org("owner").await;
    add(&mut c, &d).await;
    let run = sync(&mut c, "storms").await;
    assert_eq!(
        (&run["state"], &run["added"]),
        (&json!("done"), &json!(3)),
        "{run}"
    );

    let catalog = c.get("/api/v1/catalog").await.json();
    let mut layers = catalog["layers"].as_array().unwrap().iter();
    let l = layers.find(|l| l["id"] == "storms").unwrap();
    assert_eq!(l["count"], 1);
    let dashed = l["categories"].as_array().unwrap().iter();
    assert_eq!(
        dashed.map(|c| c["dashed"] == true).collect::<Vec<_>>(),
        [false, false, true]
    );

    for (zoom, shapes) in [(3, 1), (8, 2)] {
        let path = format!("/api/v1/catalog/objects?layers=storms&bbox=50,40,80,55&zoom={zoom}");
        let r = c.get(&path).await.json()["layers"]["storms"].clone();
        assert_eq!(
            (&r["total"], &r["marks"][0]["id"]),
            (&json!(1), &json!("a")),
            "{r}"
        );
        assert_eq!(r["marks"].as_array().unwrap().len(), 1, "{r}");
        assert_eq!(r["shapes"].as_array().unwrap().len(), shapes, "{r}");
    }

    let feed = c.get("/api/v1/events?kinds=storm").await.json();
    let events = feed["events"].as_array().unwrap();
    assert_eq!(events.len(), 1, "{feed}");
    assert_eq!(
        (&events[0]["object"], &events[0]["severity"]),
        (&json!("a"), &json!("critical"))
    );
}
