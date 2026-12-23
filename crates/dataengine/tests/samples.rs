//! Built-in descriptions read real answers, see `data/README.md`.

use dataengine::definition::Definition;
use dataengine::formats::{Read, read};
use dataengine::model::Object;
use std::path::Path;

fn definition(id: &str) -> Definition {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("sources");
    toml::from_str(&std::fs::read_to_string(dir.join(format!("{id}.toml"))).unwrap()).unwrap()
}

fn answer(id: &str, data: &[u8]) -> Read {
    let d = definition(id);
    read(d.request.unwrap().format, data, &d.mapping).unwrap()
}

fn sample(id: &str, file: &str) -> Vec<Object> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let read = answer(id, &std::fs::read(dir.join(file)).unwrap());
    let objects: Vec<_> = read.records.into_iter().map(|r| r.object).collect();
    assert!(objects.iter().all(|o| o.observed.is_some()), "{file}: time");
    objects
}

fn find<'a>(objects: &'a [Object], id: &str) -> &'a Object {
    objects.iter().find(|o| o.id == id).unwrap()
}

#[test]
fn usgs() {
    let all = sample("usgs-earthquakes", "usgs_earthquakes.geojson");
    assert_eq!(all.len(), 5);
    let o = find(&all, "us7000u7in");
    assert_eq!(o.category.as_deref(), Some("m4"));
    assert_eq!(o.observed, Some(1_797_815_979));
    assert_eq!(o.props["magnitude"], 4.4);
    assert_eq!(o.props["depth"].as_f64(), Some(10.0));
}

#[test]
fn emsc() {
    let all = sample("emsc-earthquakes", "emsc_earthquakes.geojson");
    assert_eq!(all.len(), 30);
    let o = find(&all, "20261222_0000165");
    assert_eq!(o.category.as_deref(), Some("m3"));
    assert_eq!(o.props["depth"].as_f64(), Some(1.0));
}

#[test]
fn firms() {
    for file in ["firms_noaa20.csv", "firms_noaa21.csv"] {
        for id in ["firms-viirs", "firms-viirs-area"] {
            let all = sample(id, file);
            assert!(all.len() > 20, "{file}: {}", all.len());
            for o in &all {
                let c = o.category.as_deref().unwrap();
                assert!(["low", "nominal", "high"].contains(&c), "{c}");
                assert!(o.props["frp"].is_number());
            }
        }
    }
    // A satellite without data sends only the header.
    assert!(sample("firms-viirs", "firms_snpp_empty.csv").is_empty());
}

#[test]
fn metar() {
    let all = sample("metar-weather", "metar.geojson");
    assert_eq!(all.len(), 48);
    let o = find(&all, "UNEE");
    assert_eq!(o.category.as_deref(), Some("t-25"));
    // `15002MPS`: not by way of 4 knots, and `9999` not as 6 miles.
    assert_eq!(o.props["wind_speed"], 2.0);
    assert_eq!(o.props["wind_direction"], 150);
    assert_eq!(o.props["visibility_metres"], "10000+");
    // The service made knots and miles out of the same reports.
    let data: serde_json::Value = serde_json::from_slice(
        &std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/metar.geojson"))
            .unwrap(),
    )
    .unwrap();
    let mut seen = 0;
    for f in data["features"].as_array().unwrap() {
        let p = &f["properties"];
        let o = find(&all, p["id"].as_str().unwrap());
        if let Some(knots) = p["wspd"].as_f64() {
            let ours = o.props["wind_speed"].as_f64().unwrap() * 3600.0 / 1852.0;
            assert!((ours - knots).abs() <= 1.01, "{}: {ours} {knots}", o.id);
            seen += 1;
        }
        if let Some(miles) = p["visib"].as_f64() {
            let ours = o.props["visibility_metres"].as_f64().unwrap() / 1609.344;
            assert!((ours - miles).abs() < 0.15, "{}: {ours} {miles}", o.id);
            seen += 1;
        }
    }
    assert!(seen > 45, "{seen}");
}

#[test]
fn sensor_community() {
    let all = sample("sensor-community-air", "sensor_community.json");
    assert!((1..=14).contains(&all.len()), "{}", all.len());
    // P0 stands before P1 and P2 in this record.
    let o = find(&all, "89403");
    assert_eq!(o.props["pm25"].as_f64(), Some(16.8));
    assert_eq!(o.props["pm10"].as_f64(), Some(21.4));
    assert_eq!(o.category.as_deref(), Some("pm15"));
}

/// The answer from the documentation of OpenAQ, not from the service.
#[test]
fn openaq() {
    let data = br#"{"meta":{"page":1,"limit":100,"found":1},"results":[{"datetime":
        {"utc":"2024-09-25T22:00:00Z","local":"2024-09-25T16:00:00-06:00"},"value":4.4,
        "coordinates":{"latitude":35.1353,"longitude":-106.584702},"sensorsId":3920,"locationsId":2178}]}"#;
    let read = answer("openaq-air", data);
    let o = &read.records[0].object;
    assert_eq!(o.id, "3920");
    assert_eq!(o.observed, Some(1_727_301_600));
    assert_eq!(o.category.as_deref(), Some("pm0"));
}

/// Made by hand from the published list of fields: no key, no real answer.
#[test]
fn service_centres() {
    let data = br#"[
        {"id":1,"NameKaz":"A","NameRus":"B","geoposition":"51.117469,71.428171","IsMarkedToDelete":false},
        {"id":2,"NameKaz":"C","NameRus":"D","geoposition":"51.1,71.4","IsMarkedToDelete":true}]"#;
    let read = answer("egov-service-centres", data);
    assert_eq!(read.records.len(), 1);
    let o = &read.records[0].object;
    assert_eq!(
        o.geometry,
        dataengine::model::Shape::Point([71.428171, 51.117469])
    );
    assert_eq!(o.names["kk"], "A");
}
