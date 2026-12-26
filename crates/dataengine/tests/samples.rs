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

fn unix(s: &str) -> i64 {
    s.parse::<jiff::Timestamp>().unwrap().as_second()
}

#[test]
fn cyclones() {
    use dataengine::Shape;
    let all = sample("tropical-cyclones", "cyclones.txt");
    // A storm is there once, whoever tells of it.
    let storms = all.iter().map(|o| &*o.id).filter(|i| !i.contains('-'));
    assert_eq!(
        storms.collect::<Vec<_>>(),
        [
            "sh082027", "io062026", "wp312026", "ep152026", "al082026", "sh072027", "sh082026"
        ]
    );

    // A warning of the JTWC and its way from EONET.
    let o = find(&all, "io062026");
    assert_eq!(o.names["en"], "Kaani");
    assert_eq!(o.category.as_deref(), Some("h1"));
    assert_eq!(o.geometry, Shape::Point([76.5, 1.5]));
    assert_eq!(o.observed, Some(unix("2026-12-10T00:00:00Z")));
    assert_eq!(o.until, Some(unix("2026-12-11T00:00:00Z")));
    assert_eq!(
        (&o.props["wind"], &o.props["gust"]),
        (&33.0.into(), &41.0.into())
    );
    assert_eq!(o.props["pressure"], 985.0);
    assert_eq!(o.props["wind_72"], 15.0);
    // Of 34 knots and of now, neither of a stronger wind nor of tomorrow.
    assert_eq!(o.props["gale"], "111/93/111/130");
    // The way ends and the forecast begins where the storm is.
    let line = |id: &str| match &find(&all, id).geometry {
        Shape::LineString(l) => l.clone(),
        g => panic!("{id}: {g:?}"),
    };
    assert_eq!(line("io062026-behind").last(), Some(&[76.5, 1.5]));
    let ahead = line("io062026-ahead");
    assert_eq!((ahead[0], ahead.last()), ([76.5, 1.5], Some(&[67.0, 3.2])));
    // Nothing here is told as a hurricane but the storm itself.
    assert!(!find(&all, "io062026-ahead").props.contains_key("wind"));

    // The last warning: the storm is soon gone from the map.
    let o = find(&all, "sh082027");
    assert_eq!(o.names["en"], "Zita");
    assert_eq!(o.until, Some(o.observed.unwrap() + 6 * 3600));

    // Of the NHC, with the cone, over the 180th meridian.
    let o = find(&all, "ep152026");
    assert_eq!(o.category.as_deref(), Some("h3"));
    assert_eq!(o.observed, Some(unix("2026-10-04T21:00:00Z")));
    assert_eq!(
        (&o.props["wind"], &o.props["wind_24"]),
        (&51.0.into(), &57.0.into())
    );
    assert_eq!(o.props["gale"], "241/204/148/241");
    assert!(!find(&all, "sh072027").props.contains_key("gale"));
    let end = Some(&[149.7, 29.4]);
    assert_eq!(line("ep152026-ahead").last(), end);
    assert_eq!(line("ep152026-ahead")[0], [180.0, 24.2]);
    let Shape::MultiPolygon(cone) = &find(&all, "ep152026-cone").geometry else {
        panic!("two parts of the cone");
    };
    assert_eq!(cone.len(), 2);

    // No warning is there any more, but the way is; a storm of another
    // season with the same number stays by itself.
    assert_eq!(find(&all, "sh072027").props["center"], "NASA EONET");
    assert_eq!(find(&all, "sh082026").names["en"], "08P");
    assert!(all.iter().all(|o| o.id != "sh072027-ahead"));
}

#[test]
fn volcanic_ash() {
    use dataengine::Shape;
    let read = {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
        let data = std::fs::read(dir.join("volcanic_ash.txt")).unwrap();
        answer("erupting-volcanoes", &data)
    };
    // Two exercises, and one that only names another center.
    assert_eq!(read.dropped["filtered"], 3);
    assert_eq!(read.dropped.len(), 1, "{:?}", read.dropped);
    let all: Vec<_> = read.records.into_iter().map(|r| r.object).collect();
    let volcanoes = all.iter().map(|o| &*o.id).filter(|i| !i.contains('-'));
    assert_eq!(
        volcanoes.collect::<Vec<_>>(),
        [
            "311120",
            "352090",
            "300270",
            "dukono",
            "semeru",
            "268030",
            "reventador",
            "purace",
            "fuego",
            "261140",
            "357070"
        ]
    );
    let kind = |id: &str| find(&all, id).category.clone().unwrap();

    // In an advisory of Tokyo and in SIGMETs of Magadan and Anchorage.
    let o = find(&all, "300270");
    assert_eq!(
        (&*o.names["en"], &*kind("300270")),
        ("Sheveluch", "ash_high")
    );
    assert_eq!(o.geometry, Shape::Point([161.36667, 56.65]));
    assert_eq!(o.observed, Some(unix("2026-12-25T18:00:00Z")));
    assert_eq!(
        (&o.props["ash_top"], &o.props["hazard"]),
        (&10100.0.into(), &3.into())
    );
    assert!(matches!(
        find(&all, "300270-cloud").geometry,
        Shape::Polygon(_)
    ));

    // Only a SIGMET tells of it.
    let o = find(&all, "dukono");
    assert_eq!(kind("dukono"), "ash");
    assert_eq!(o.observed, Some(unix("2026-12-25T17:00:00Z")));
    assert_eq!(o.props["ash_top"], 2100.0);

    // Lava without ash is known only from the USGS; ADVISORY is no eruption.
    assert_eq!(kind("311120"), "alert");
    assert!(all.iter().all(|o| o.id != "332010"));

    // Over: a week on the map, and no event.
    let o = find(&all, "261140");
    assert_eq!(kind("261140"), "ended");
    assert_eq!(o.until, Some(o.observed.unwrap() + 7 * 86400));
    let event = definition("erupting-volcanoes").event.unwrap();
    assert_eq!(event.level(o), None);
    assert_eq!(event.level(find(&all, "300270-cloud")), None);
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

#[test]
fn cameras_of_five_services() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let data = std::fs::read(dir.join("cameras.txt")).unwrap();
    let read = answer("public-cameras", &data);
    let all: Vec<_> = read.records.into_iter().map(|r| r.object).collect();
    // Three of each; off in London, hidden and silent for years in the USA.
    assert_eq!(all.len(), 15);
    let of = |id: &str| {
        let r = all.iter().find(|o| o.id.starts_with(id));
        r.unwrap_or_else(|| panic!("no {id}"))
    };
    for (id, kind, picture, owner) in [
        (
            "fi-C",
            "road",
            "https://weathercam.digitraffic.fi/C",
            "Fintraffic",
        ),
        (
            "london-",
            "road",
            "https://s3-eu-west-1.amazonaws.com/jamcams",
            "TfL",
        ),
        ("hk-", "road", "https://tdcctv.data.one.gov.hk/", "HKSAR"),
        ("sg-", "road", "https://images.data.gov.sg/", "Singapore"),
        (
            "usgs-",
            "river",
            "https://usgs-nims-images.s3.amazonaws.com/720/",
            "Geological",
        ),
    ] {
        let o = of(id);
        let text = |p: &str| o.props[p].as_str().unwrap().to_owned();
        assert_eq!(o.category.as_deref(), Some(kind), "{id}");
        assert!(
            text("snapshot").starts_with(picture),
            "{id}: {}",
            text("snapshot")
        );
        assert!(text("owner").contains(owner), "{id}");
        assert!(text("terms").starts_with("https://"), "{id}");
        assert!(
            !o.names["en"].is_empty() && !o.names["en"].contains(['_', '[']),
            "{id}: {:?}",
            o.names
        );
    }
}
