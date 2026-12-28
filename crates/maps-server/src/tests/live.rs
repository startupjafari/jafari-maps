//! Satellites from the files a server has, and what is refused.

use super::sources::{code, refusal, server};
use serde_json::json;

const LIVE: &str = "/api/v1/live";

#[tokio::test(flavor = "multi_thread")]
async fn satellites_and_their_cards() {
    let s = server(|_, c| c.mode = crate::Mode::AirGapped).await;
    let mut guest = s.client();
    let r = guest.get(&format!("{LIVE}/satellites")).await;
    assert_eq!(code(&r), refusal(409, "air_gapped"));
    let r = guest
        .get(&format!("{LIVE}/aircraft?lon=8&lat=50&radius=1000"))
        .await;
    assert_eq!(code(&r), refusal(409, "air_gapped"));

    // An administrator may bring the files by hand.
    let dir = s.config.engine_dir().join("live");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("satellites.csv"),
        "OBJECT_NAME,OBJECT_ID,EPOCH,MEAN_MOTION,ECCENTRICITY,INCLINATION,RA_OF_ASC_NODE,ARG_OF_PERICENTER,MEAN_ANOMALY,NORAD_CAT_ID,BSTAR\n\
         ISS (ZARYA),1998-067A,2026-12-25T04:28:58.967040,15.49,.0005,51.63,247.4,130.5,325.0,25544,.15E-3\n\
         BROKEN,1998-067B,yesterday,15.49,.0005,51.63,247.4,130.5,325.0,25545,0\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("satcat.csv"),
        "OBJECT_NAME,NORAD_CAT_ID,OBJECT_TYPE,OPS_STATUS_CODE,OWNER,LAUNCH_DATE,LAUNCH_SITE,APOGEE,PERIGEE,RCS\n\
         ISS (ZARYA),25544,PAY,+,ISS,1998-11-20,TYMSC,421,413,\n",
    )
    .unwrap();
    let r = guest.get(&format!("{LIVE}/satellites")).await;
    assert_eq!(r.status, 200, "{r:?}");
    let v = r.json();
    assert_eq!(v["names"], json!(["ISS (ZARYA)"]));
    assert_eq!(
        v["kinds"][v["kind"][0].as_u64().unwrap() as usize],
        "station"
    );
    assert_eq!(v["orbits"][0][0], 25544);
    assert_eq!(v["orbits"][0].as_array().unwrap().len(), 9);
    assert_eq!(v["source"]["attribution"], "CelesTrak");
    assert!(r.header("etag").len() > 10);

    let r = guest.get(&format!("{LIVE}/satellites/25544")).await.json();
    assert_eq!((&r["site"], &r["radar"]), (&json!("TYMSC"), &json!(null)));
    assert_eq!(r["epoch"], "2026-12-25T04:28:58Z");
    let r = guest.get(&format!("{LIVE}/satellites/7")).await;
    assert_eq!(r.status, 404);
    // They are not a layer among the others.
    let all = guest.get("/api/v1/catalog").await.json();
    assert!(!all.to_string().contains("celestrak-satellites"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_place_far_away_or_none_is_refused() {
    let s = server(|_, _| ()).await;
    let mut guest = s.client();
    for q in [
        "lon=200&lat=0&radius=1",
        "lon=0&lat=91&radius=1",
        "lon=0&lat=0&radius=5000000",
        "lon=0&lat=0",
        "lon=0&lat=NaN&radius=1",
    ] {
        let r = guest.get(&format!("{LIVE}/aircraft?{q}")).await;
        assert_eq!(r.status, 400, "{q}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn passes_over_a_place() {
    let s = server(|_, c| c.mode = crate::Mode::AirGapped).await;
    let mut guest = s.client();
    let r = guest.get(&format!("{LIVE}/passes?lon=71.4&lat=51.1")).await;
    assert_eq!(code(&r), refusal(409, "air_gapped"));
    let dir = s.config.engine_dir().join("live");
    std::fs::create_dir_all(&dir).unwrap();
    // Made up, of the day before.
    let epoch = jiff::Timestamp::now() - jiff::SignedDuration::from_hours(20);
    let row = |name: &str, epoch, motion, id| {
        format!("{name},1998-067A,{epoch},{motion},.0005,51.6,247.4,130.5,325.0,{id},.15E-3\n")
    };
    let old = epoch - jiff::SignedDuration::from_hours(300);
    std::fs::write(
        dir.join("satellites.csv"),
        "OBJECT_NAME,OBJECT_ID,EPOCH,MEAN_MOTION,ECCENTRICITY,INCLINATION,RA_OF_ASC_NODE,ARG_OF_PERICENTER,MEAN_ANOMALY,NORAD_CAT_ID,BSTAR\n"
            .to_owned()
            + &row("ISS (ZARYA)", epoch, 15.49, 1)
            + &row("ISS (UNITY)", epoch, 15.49, 2)
            + &row("CSS (TIANHE)", old, 15.6, 3)
            + &row("METEOR-M2 3", epoch, 14.2, 4),
    )
    .unwrap();
    let url = format!("{LIVE}/passes?lon=71.4&lat=51.1");
    let r = guest.get(&url).await;
    assert_eq!(r.status, 200, "{r:?}");
    assert!(r.header("etag").len() > 10);
    let v = r.json();
    let passes = v["passes"].as_array().unwrap();
    assert!((4..=16).contains(&passes.len()), "{v}");
    for p in passes {
        assert_eq!((&p["id"], &p["kind"]), (&json!(1), &json!("station")));
        assert_eq!(p["eye"], json!(!p["lit"].is_null()));
        assert!(p["highest"]["elevation"].as_f64().unwrap() >= 10.0);
        assert!(p["start"]["time"].as_str() < p["end"]["time"].as_str());
    }
    assert_eq!(v["outdated"][0]["id"], 3);
    assert_eq!(v["source"]["attribution"], "CelesTrak");
    // One that was asked for is told of whatever it is, and nobody says that it is seen.
    let v = guest.get(&format!("{url}&satellite=4")).await.json();
    let passes = v["passes"].as_array().unwrap();
    assert!(passes.len() > 10);
    assert!(passes.iter().all(|p| p["id"] == 4 && p["eye"] == false));
    let r = guest.get(&format!("{url}&satellite=7")).await;
    assert_eq!(r.status, 404);
    for q in [
        "",
        "lon=1",
        "lon=200&lat=0",
        "lon=0&lat=NaN",
        "lon=0&lat=0&x=1",
    ] {
        let r = guest.get(&format!("{LIVE}/passes?{q}")).await;
        assert_eq!(r.status, 400, "{q}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn ships_say_why_there_are_none() {
    let s = server(|_, c| c.mode = crate::Mode::OnPremise).await;
    let mut guest = s.client();
    let r = guest.get(&format!("{LIVE}/ships?lon=0&lat=0")).await;
    assert_eq!(r.status, 400);
    // An installation starts with everything off.
    let r = guest.get(&format!("{LIVE}/ships")).await;
    assert_eq!(code(&r), refusal(409, "needs_key"));
    let all = guest.get("/api/v1/catalog").await.json();
    assert!(!all.to_string().contains("aishub"));
    let s = server(|_, _| ()).await;
    let r = s.client().get(&format!("{LIVE}/ships")).await;
    assert_eq!(code(&r), refusal(409, "air_gapped"));
}

#[tokio::test(flavor = "multi_thread")]
async fn storms_from_a_file() {
    let s = server(|_, c| c.mode = crate::Mode::AirGapped).await;
    let mut guest = s.client();
    let r = guest.get(&format!("{LIVE}/storms")).await;
    assert_eq!(code(&r), refusal(409, "air_gapped"));
    let dir = s.config.engine_dir().join("live");
    std::fs::create_dir_all(&dir).unwrap();
    let hour = |h: i64| crate::api::time(crate::store::now() + h * 3600);
    std::fs::write(
        dir.join("storms.json"),
        json!([
            {"time_tag": hour(-1), "kp": 2.0, "observed": "estimated", "noaa_scale": null},
            {"time_tag": hour(2), "kp": 6.0, "observed": "predicted", "noaa_scale": "G2"},
        ])
        .to_string(),
    )
    .unwrap();
    let v = guest.get(&format!("{LIVE}/storms")).await.json();
    assert_eq!(v["now"]["field"], "calm");
    assert_eq!(
        (&v["ahead"][0]["field"], &v["ahead"][0]["storm"]),
        (&json!("storm"), &json!(2))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn launches_from_one_pad_are_all_at_hand() {
    use super::sources::{Site, add, definition, sync};
    let site = Site::new().await;
    let one = |id: &str, net: &str, status: &str, lon: f64| {
        json!({
            "id": id, "lon": lon, "lat": 43.0, "name": format!("Rocket {id}"),
            "net": net, "exact": "7", "status": status,
        })
    };
    site.put(
        "/launches",
        json!({"list": [
            one("late", "2031-03-31T00:00:00Z", "go", 76.0),
            one("past", "2026-12-20T10:00:00Z", "done", 76.0),
            one("soon", "2031-01-31T00:00:00Z", "go", 76.0),
            one("else", "2031-01-01T00:00:00Z", "go", 80.0),
        ]})
        .to_string(),
    );
    let s = server(|_, _| ()).await;
    let mut admin = s.org("admin").await;
    let mut d = definition("launches", &site.url("/launches"));
    let name = |s: &str| json!({ "ru": s });
    d["mapping"]["category"] = json!("status");
    d["mapping"]["props"] = json!([
        {"id": "net", "path": "net", "names": name("Время")},
        {"id": "exact", "path": "exact", "names": name("Точность")},
    ]);
    d["categories"] =
        json!([{"id": "go", "names": name("Готов")}, {"id": "done", "names": name("Успешно")}]);
    d["planned"] = json!({
        "at": "net", "precision": "exact", "precisions": {"7": "month"}, "over": ["done"],
    });
    add(&mut admin, &d).await;
    admin
        .json(
            "PATCH",
            "/api/v1/sources/launches",
            json!({"enabled": true}),
        )
        .await;
    sync(&mut admin, "launches").await;
    let r = admin
        .get("/api/v1/catalog/objects?layers=launches&bbox=70,40,85,50&zoom=5")
        .await
        .json();
    let marks = r["layers"]["launches"]["marks"].as_array().unwrap();
    let group = marks.iter().find(|m| m["n"] == 3).unwrap();
    assert_eq!(group["id"], "soon", "the next one, not one that is over");
    let card = admin
        .get("/api/v1/sources/launches/objects/soon")
        .await
        .json();
    assert_eq!(
        card["planned"],
        json!({"at": "2031-01-31T00:00:00Z", "precision": "month", "over": false})
    );
    // Told once, and not as a bare number.
    assert_eq!(card["props"], json!([]));
    let beside: Vec<_> = card["beside"].as_array().unwrap().iter().collect();
    assert_eq!(beside.len(), 2);
    assert_eq!(
        (&beside[0]["id"], &beside[1]["id"]),
        (&json!("past"), &json!("late"))
    );
}
