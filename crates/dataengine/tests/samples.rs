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

fn all(id: &str, file: &str) -> Vec<Object> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let read = answer(id, &std::fs::read(dir.join(file)).unwrap());
    let objects: Vec<_> = read.records.into_iter().map(|r| r.object).collect();
    let known: Vec<_> = definition(id).categories;
    for o in &objects {
        // Nothing falls into "other" or out of the legend unseen.
        let c = o.category.as_deref();
        let there = c.is_none_or(|c| {
            (c != "other" || id == "gem-active-faults") && known.iter().any(|k| k.id == c)
        });
        assert!(there && !o.id.is_empty(), "{id}: {o:?}");
    }
    objects
}

/// How many there are, and what one of them is.
#[test]
fn reference_sources() {
    let named = |o: &[Object], name: &str| {
        let found = o
            .iter()
            .find(|o| o.names.get("en").is_some_and(|n| n == name));
        found.unwrap_or_else(|| panic!("{name}")).clone()
    };
    let o = all("ourairports-airports", "ourairports_airports.csv");
    assert_eq!(o.len(), 23);
    let a = named(&o, "Almaty International Airport");
    assert_eq!(
        (a.id.as_str(), a.category.as_deref()),
        ("UAAA", Some("large"))
    );
    assert_eq!(a.props["iata"], "ALA");
    // Feet in the source.
    assert!((a.props["elevation"].as_f64().unwrap() - 681.0).abs() < 5.0);
    let o = all("ourairports-runways", "ourairports_runways.csv");
    assert!(o.iter().any(|o| o.category.as_deref() == Some("l3000")));
    assert!(all("ourairports-navaids", "ourairports_navaids.csv").len() > 20);
    let o = all("wri-power-plants", "wri_power_plants.csv");
    assert_eq!(o.len(), 33);
    let coal = o.iter().filter(|o| o.category.as_deref() == Some("coal"));
    assert_eq!(coal.count(), 22);
    assert_eq!(all("climate-trace-industry", "climate_trace.json").len(), 8);
    assert_eq!(all("gem-active-faults", "gem_faults.geojson").len(), 10);
    assert_eq!(
        all("tectonic-plate-boundaries", "pb2002_steps.json").len(),
        6
    );
    let o = all("gcat-launch-sites", "gcat_lp.tsv");
    let gagarin = o.iter().find(|o| o.props["code"] == "LC1").unwrap();
    assert_eq!(gagarin.props["site"], "GIK-5");
    let o = all("unesco-world-heritage", "unesco_whc.json");
    assert_eq!(o.len(), 7);
    // One has no Russian name at the source.
    assert_eq!(o.iter().filter(|o| o.names.contains_key("ru")).count(), 6);
    assert_eq!(
        all("unesco-biosphere-reserves", "unesco_mab.json").len(),
        15
    );
    let o = all("ncei-significant-earthquakes", "ncei_earthquakes.json");
    assert_eq!(o.len(), 9);
    assert!(o.iter().all(|o| o.props["year"].is_number()));
    assert_eq!(all("ncei-volcanoes", "ncei_volcanoes.json").len(), 5);
    // The fifth has no place.
    assert_eq!(all("ncei-tsunamis", "ncei_tsunamis.json").len(), 4);
    let o = all("global-dam-watch", "gdw_barriers.zip");
    assert_eq!(o.len(), 6);
    assert!(o.iter().all(|o| o.props["country"] == "Kazakhstan"));
    assert_eq!(all("rgi-glaciers-central-asia", "rgi_altai.zip").len(), 32);
    assert_eq!(all("global-mining-areas", "mining_polygons.gpkg").len(), 12);
    let o = all("kontur-population-world", "kontur_population.gpkg");
    assert!(o.iter().all(|o| o.category.as_deref() == Some("p1000000")));
}

/// The file for the world says the same as the service for a box.
#[test]
fn metar_of_the_world() {
    let o = sample("metar-world", "metar_world.xml");
    assert_eq!(o.len(), 10);
    let o = find(&o, "UADD");
    assert_eq!(o.category.as_deref(), Some("t-25"));
    assert_eq!(o.observed, Some(1_798_057_800));
    let near = |p: &str, v: f64| (o.props[p].as_f64().unwrap() - v).abs() < 0.1;
    assert!(
        near("pressure", 1037.9) && near("wind_speed", 1.03),
        "{o:?}"
    );
    assert_eq!(o.props["visibility_metres"], 3000);
    // Codes are kept; the server puts them in words for the reader.
    assert_eq!(o.props["phenomena"], "BR");
    assert_eq!(o.props["wind_direction"], "VRB");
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

#[test]
fn launches() {
    use dataengine::definition::Precision;
    let all = sample("launch-library", "launches.json");
    assert_eq!(all.len(), 6);
    let named = |name: &str| {
        let mut found = all.iter().filter(|o| o.names["en"].contains(name));
        found.next().unwrap()
    };
    let planned = definition("launch-library").planned.unwrap();
    let past = named("LF-04");
    assert_eq!(past.category.as_deref(), Some("success"));
    assert!(planned.is_over(past));
    let next = named("Long March 4B");
    assert_eq!(next.category.as_deref(), Some("go"));
    assert_eq!(
        planned.of(next),
        Some((1_798_285_200, Some(Precision::Hour)))
    );
    // Neither the payload nor its purpose is known: nothing is said of them.
    assert!(!next.props.contains_key("payload") && !next.props.contains_key("purpose"));
    let crew = named("Crew-14");
    assert_eq!(planned.of(crew).unwrap().1, Some(Precision::Month));
    let all_of_them = crew.props["customer"].as_str().unwrap();
    assert!(all_of_them.contains("Japan") && all_of_them.contains("National Aeronautics"));
    assert_eq!(crew.geometry, named("LF-05").geometry, "one pad");
}
