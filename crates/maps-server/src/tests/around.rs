//! What is around a place, along a way and in an area.

use super::catalog::server;
use super::*;

const PATH: &str = "/api/v1/around";

async fn around(c: &mut Client, body: Value) -> Value {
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

fn names(v: &Value) -> Vec<String> {
    let hits = v["hits"].as_array().unwrap();
    let name = |h: &Value| h["name"].as_str().unwrap_or("").to_owned();
    hits.iter().map(name).collect()
}

fn schools() -> Value {
    json!([{"id": "education", "categories": ["school"]}])
}

/// The schools of the test map stand in a grid: 0.013 degrees to the east and
/// 0.011 to the north of one another.
#[tokio::test(flavor = "multi_thread")]
async fn nearest_first() {
    let s = server(false).await;
    let mut c = s.client();
    let v = around(
        &mut c,
        json!({"at": [76.8, 43.1], "radius": 1500, "layers": schools(), "lang": "en", "limit": 2}),
    )
    .await;
    // 0, then 1 at 1055 m and 20 at 1221 m; the next is farther than 1500.
    assert_eq!(names(&v), ["School 0", "School 1"]);
    assert_eq!(v["total"], 3);
    assert_eq!(v["by"], json!({"school": 3}));
    assert_eq!(v["hits"][0]["distance"], 0.0);
    let d = v["hits"][1]["distance"].as_f64().unwrap();
    assert!((d - 1057.0).abs() < 6.0, "{d}");
    assert_eq!(v["hits"][0]["attrs"]["kind"], "amenity=school");

    // Along the bottom of the grid, in the order of the way.
    let v = around(
        &mut c,
        json!({"line": [[76.86, 43.1005], [76.79, 43.1005]], "radius": 300, "layers": schools(), "lang": "en", "limit": 10}),
    )
    .await;
    assert_eq!(
        names(&v),
        ["School 4", "School 3", "School 2", "School 1", "School 0"]
    );
    let along = |i: usize| v["hits"][i]["along"].as_f64().unwrap();
    assert!(along(0) < along(1) && (along(1) - along(0) - 1057.0).abs() < 6.0);

    // What does not fit is left out of the whole way, not of its end.
    let v = around(
        &mut c,
        json!({"line": [[76.79, 43.1], [77.06, 43.1]], "radius": 300, "layers": schools(), "lang": "en", "limit": 4}),
    )
    .await;
    assert_eq!(v["total"], 20);
    assert_eq!(
        names(&v),
        ["School 0", "School 5", "School 10", "School 15"]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn in_an_area_and_beside() {
    let s = server(false).await;
    let mut c = s.client();
    // A triangle over the corner of the grid.
    let v = around(
        &mut c,
        json!({"area": [[76.795, 43.095], [76.83, 43.095], [76.795, 43.125]], "layers": schools(), "lang": "en", "limit": 10}),
    )
    .await;
    let mut all = names(&v);
    all.sort();
    assert_eq!(all, ["School 0", "School 1", "School 20"]);
    assert_eq!(v["hits"][0]["distance"], Value::Null);

    // The clinic stands at a corner of the park, the college as well; the university is far away.
    let near = json!({"layers": [{"id": "parks", "categories": ["park"]}], "radius": 100});
    let v = around(
        &mut c,
        json!({"at": [71.45, 51.15], "radius": 50000, "layers": [{"id": "education"}], "beside": near, "lang": "ru", "limit": 10}),
    )
    .await;
    assert_eq!(names(&v), ["Строительный колледж"]);

    // The largest first, by its shape.
    let v = around(
        &mut c,
        json!({"bbox": [71.0, 51.0, 72.0, 52.0], "layers": [{"id": "parks", "categories": ["park"]}], "order": "size", "limit": 1}),
    )
    .await;
    let area = v["hits"][0]["size"]["area"].as_f64().unwrap();
    // 0.02 by 0.02 degrees at 51.1 north.
    assert!((area / 1e6 - 3.11).abs() < 0.05, "{area}");

    // The whole name, or nothing.
    let q = |q: &str| json!({"bbox": [76.0, 43.0, 78.0, 44.0], "layers": schools(), "q": q, "exact": true, "lang": "en", "limit": 5});
    assert_eq!(around(&mut c, q("School 7")).await["total"], 1);
    assert_eq!(around(&mut c, q("School")).await["total"], 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_cannot_be_asked() {
    let s = server(false).await;
    let mut c = s.client();
    let ok = json!({"at": [76.8, 43.1], "radius": 1500, "layers": schools(), "limit": 2});
    around(&mut c, ok.clone()).await;
    for (key, value) in [
        ("bbox", json!([71, 51, 72, 52])),
        ("radius", json!(200_000)),
        ("radius", Value::Null),
        ("at", json!([200, 43])),
        ("layers", json!([])),
        ("layers", json!([{"id": "nothing"}])),
        ("limit", json!(1000)),
        ("order", json!("best")),
        ("beside", json!({"layers": schools(), "radius": 90_000})),
    ] {
        let mut bad = ok.clone();
        bad[key] = value;
        let r = c.post(PATH, bad).await;
        assert_eq!(r.status, 400, "{key}: {r:?}");
    }
    // An object of the map that has no border.
    let r = c
        .post(
            PATH,
            json!({"unit": {"id": "n1000", "at": [76.8, 43.1]}, "layers": schools(), "limit": 1}),
        )
        .await;
    assert_eq!((r.status, r.code()), (409, "no_border".into()));
}
