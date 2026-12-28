use super::*;
use crate::science::objects::bowl;
use geocore::body::MOON;

/// Every set of every layer, as if its files were there.
fn sets() -> Vec<(Entry, Vec<&'static Product>)> {
    let mut all = Vec::new();
    for n in 0.. {
        let mut more = false;
        for mut e in entries().unwrap() {
            if n < e.sets.len() {
                let set = e.sets.swap_remove(n);
                let of = |id: &String| catalog::product(id).unwrap_or_else(|| panic!("no {id}"));
                let set = set.iter().map(of).collect();
                all.push((e, set));
                more = true;
            }
        }
        if !more {
            return all;
        }
    }
    unreachable!()
}

#[test]
fn every_layer_is_described_in_three_languages_with_its_source() {
    let mut ids = std::collections::BTreeSet::new();
    for e in entries().unwrap() {
        assert!(ids.insert(e.id.clone()), "{} twice", e.id);
        assert!(!e.sets.is_empty(), "{} is made of nothing", e.id);
        if let Some(v) = &e.values {
            assert!(v.range.0 < v.range.1, "{}", e.id);
        }
    }
    assert!(ids.len() >= 20);
    for (e, set) in sets() {
        let info = info(&e, &set).unwrap();
        info.check().unwrap();
        for p in &set {
            assert_eq!(p.body, "moon", "{}", p.id);
            // Everyone whose data are in the layer is named.
            let of = p.source().unwrap().attribution;
            assert!(info.source.attribution.contains(of), "{}", e.id);
        }
        if let Some(Legend::Ramp { stops, .. }) = &e.legend {
            let range = e.values.as_ref().expect("a ramp has numbers").range;
            assert!(
                range.0 <= stops[0].0 && stops[stops.len() - 1].0 <= range.1,
                "{}",
                e.id
            );
        }
    }
}

#[test]
fn signs_of_ice_are_not_called_ice() {
    for e in entries().unwrap() {
        if matches!(e.group, Group::Ice) {
            let names = serde_json::to_value(&e.names).unwrap();
            let en = names["en"].as_str().unwrap().to_lowercase();
            assert!(
                ["sign", "favo", "depth", "stab"]
                    .iter()
                    .any(|w| en.contains(w)),
                "{en}"
            );
            assert!(e.caveat.is_some());
        }
    }
}

#[test]
fn without_files_every_layer_is_named_as_missing() {
    let (made, missing) = layers(&|_| None, &MOON).unwrap();
    assert!(made.is_empty());
    assert_eq!(missing.len(), entries().unwrap().len());
}

#[test]
fn a_layer_of_a_table_gets_the_days_and_the_step_of_the_catalog() {
    let dir = tempfile::tempdir().unwrap();
    // FeO of 12.5 % everywhere.
    let data: Vec<u8> = (0..360 * 720).flat_map(|_| 125i16.to_be_bytes()).collect();
    let name = catalog::product("lp-iron-half").unwrap().files[0].name;
    let path = dir.path().join(name);
    std::fs::write(&path, data).unwrap();
    let (made, _) = layers(&|n| (n == name).then(|| path.clone()), &MOON).unwrap();
    assert_eq!(made.len(), 1);
    let l = &made[0];
    assert_eq!(l.info.id, "iron");
    assert_eq!(l.frames.len(), 3);
    assert_eq!(l.info.source.product, name);
    assert!(l.info.resolution_m > 10_000.0);
}

#[test]
fn a_bowl_is_measured_from_rim_to_floor() {
    let centre = (30.0, 40.0);
    let (d, depth) = (80_000.0, 3000.0);
    let mut ground = |lon: f64, lat: f64| {
        let r = MOON.distance((lon, lat), centre) / (d / 2.0);
        // Half of the ground lies 1000 m higher; the rim stands 500 m over it.
        let base = -2000.0;
        Ok(Some(match r {
            r if r < 0.7 => base - depth,
            r if r < 1.0 => base - depth + (r - 0.7) / 0.3 * (depth + 500.0),
            r if r < 1.3 => base + 500.0 * (1.3 - r) / 0.3,
            _ => base,
        }))
    };
    let b = bowl(&mut ground, centre, d, &MOON).unwrap().unwrap();
    assert!((b.floor - -5000.0).abs() < 1.0, "{b:?}");
    assert!((b.rim - -1500.0).abs() < 60.0, "{b:?}");
    // Flat ground is no crater, and a hole in the data is no floor.
    let flat = bowl(&mut |_, _| Ok(Some(5.0)), centre, d, &MOON).unwrap();
    assert_eq!(flat, None);
    let mut holed = |lon: f64, _: f64| Ok((lon < 30.0).then_some(5.0));
    assert_eq!(bowl(&mut holed, centre, d, &MOON).unwrap(), None);
}

#[test]
fn a_mean_is_of_the_inside_of_a_circle() {
    let centre = (170.0, -70.0);
    let mut inside = |lon: f64, lat: f64| {
        let r = MOON.distance((lon, lat), centre);
        assert!(r < 50_000.0);
        // Grows with the square of the distance: its mean is a half.
        Ok((r / 50_000.0).powi(2) as f32)
    };
    let m = objects::mean(&mut inside, centre, 50_000.0, &MOON).unwrap();
    assert!((m.unwrap() - 0.5).abs() < 0.01, "{m:?}");
    let nothing = objects::mean(&mut |_, _| Ok(f32::NAN), centre, 50_000.0, &MOON).unwrap();
    assert_eq!(nothing, None);
}

#[test]
fn iron_is_told_only_where_the_instrument_sees_the_object() {
    let dir = tempfile::tempdir().unwrap();
    let data: Vec<u8> = (0..360 * 720).flat_map(|_| 36i16.to_be_bytes()).collect();
    let name = catalog::product("lp-iron-half").unwrap().files[0].name;
    let path = dir.path().join(name);
    std::fs::write(&path, data).unwrap();
    let maps = maps(&|n| (n == name).then(|| path.clone()), &MOON).unwrap();
    let sites = crate::missions::build().unwrap();
    let of = |code: &str, diameter_km: f64| {
        let n = crate::names::Name {
            id: 1,
            name: "X".into(),
            code: code.into(),
            diameter_km,
            ..Default::default()
        };
        objects::build(&[n], &maps, &sites, &MOON).unwrap()
    };
    let tycho = of("AA", 85.3);
    let facts = &tycho[0]["facts"];
    let iron = &facts["iron_feo"];
    assert_eq!(iron["value"], 3.6);
    assert_eq!(iron["unit"], "wt%");
    assert_eq!(iron["over"], "disc");
    assert_eq!(iron["confidence"], "derived");
    assert!(iron["resolution_m"].as_f64().unwrap() > 15_000.0);
    assert!(facts.get("titanium_ti").is_none());
    for f in [iron, &facts["area_m2"]] {
        assert!(!f["source"]["attribution"].as_str().unwrap().is_empty());
        assert!(f["source"]["url"].as_str().unwrap().starts_with("https://"));
    }
    assert!(of("AA", 40.0)[0]["facts"].get("iron_feo").is_none());
    assert_eq!(of("ME", 500.0)[0]["facts"]["iron_feo"]["over"], "centre");
    // A valley is long and narrow: no number of its own.
    assert!(of("VA", 500.0).is_empty());
}

#[test]
fn every_picture_has_its_file_and_words() {
    let maps = objects::Maps::default();
    let names = |name: &str, code: &str| crate::names::Name {
        id: 1,
        name: name.into(),
        code: code.into(),
        lon: 3.63,
        lat: 26.13,
        diameter_km: 100.0,
        ..Default::default()
    };
    let sites = crate::missions::build().unwrap();
    let mut shown = std::collections::BTreeSet::new();
    for (name, code) in [
        ("Tsiolkovskiy", "AA"),
        ("Copernicus", "AA"),
        ("Reinhold", "AA"),
        ("Theophilus", "AA"),
        ("Aristarchus", "AA"),
        ("Vallis Schröteri", "VA"),
        ("Goclenius", "AA"),
        ("Rima Hadley", "RI"),
    ] {
        let list = objects::build(&[names(name, code)], &maps, &sites, &MOON).unwrap();
        let photo = &list[0]["photos"][0];
        for lang in ["kk", "ru", "en"] {
            assert!(!photo["caption"][lang].as_str().unwrap().is_empty());
        }
        shown.insert(photo["file"].as_str().unwrap().to_owned());
        // Apollo 15 stands at this place: inside of a crater, but a valley
        // has no inside that its length could tell.
        let missions = list[0]["missions"].as_array().unwrap();
        assert_eq!(
            missions.iter().any(|m| m["id"] == "apollo-15"),
            code == "AA"
        );
        assert!(list[0]["facts"].get("depth_m").is_none());
    }
    for (file, data) in objects::PICTURES {
        assert!(shown.remove(file), "{file} is shown nowhere");
        assert_eq!(&data[8..12], b"WEBP");
    }
    assert!(shown.is_empty(), "no files: {shown:?}");
}

/// `MOON_SOURCES=<dir> cargo test -p planet real_files -- --ignored --nocapture`
#[test]
#[ignore = "needs the sources"]
fn real_files() {
    let dir = std::env::var("MOON_SOURCES").unwrap();
    let shelf = Shelf::open(Path::new(&dir)).unwrap();
    let find = |n: &str| shelf.one(n).map(Path::to_owned);
    for e in entries().unwrap() {
        let Some(set) = chosen(&e, &find, &MOON).unwrap() else {
            println!("{:18} missing", e.id);
            continue;
        };
        let range = e.values.as_ref().map(|v| v.range);
        let id = e.id.clone();
        for r in set.iter().flat_map(|s| open(&id, s, &MOON).unwrap()) {
            let mut read = r.reader();
            let mut all = Vec::new();
            let (cols, rows) = ((r.width / 900).max(1), (r.height / 900).max(1));
            for row in (0..r.height).step_by(rows) {
                for col in (0..r.width).step_by(cols) {
                    all.push(read.get(col, row, 0).unwrap());
                }
            }
            let whole = all.len();
            all.retain(|v| !v.is_nan());
            all.sort_by(f32::total_cmp);
            let at = |p: f64| all[((all.len() - 1) as f64 * p) as usize];
            println!(
                "{id:18} {}x{} known {:.1}% min {} 1% {} 50% {} 99% {} max {} range {range:?}",
                r.width,
                r.height,
                100.0 * all.len() as f64 / whole as f64,
                at(0.0),
                at(0.01),
                at(0.5),
                at(0.99),
                at(1.0),
            );
        }
        layer(e, &set, &MOON).unwrap().info.check().unwrap();
    }
    let science = collect(&shelf, &MOON).unwrap();
    let list: Vec<serde_json::Value> = serde_json::from_str(&science.texts[0].1).unwrap();
    println!("objects {} bytes {}", list.len(), science.texts[0].1.len());
    for key in [
        "area_m2",
        "height_m",
        "depth_m",
        "geology",
        "iron_feo",
        "titanium_ti",
    ] {
        let n = list.iter().filter(|o| o["facts"][key].is_object()).count();
        println!("  {key} {n}");
    }
    for o in &list {
        for (key, f) in o["facts"].as_object().unwrap() {
            for part in ["attribution", "url", "license"] {
                let has = f["source"][part].as_str().is_some_and(|s| !s.is_empty());
                assert!(has, "{} {key}: no {part}", o["id"]);
            }
        }
    }
    let gazetteer = shelf.all(|n| n.starts_with("MOON_NOMENCLATURE") && n.ends_with(".ZIP"));
    for n in names::read(gazetteer[0]).unwrap() {
        if [
            "Tycho",
            "Copernicus",
            "Shackleton",
            "Tsiolkovskiy",
            "Plato",
            "Clavius",
            "Newton",
            "Mons Huygens",
        ]
        .contains(&n.name.as_str())
        {
            let o = list
                .iter()
                .find(|o| o["id"] == format!("o{}", n.id))
                .unwrap();
            let f = &o["facts"];
            println!(
                "{} {} km: rim {} floor {} depth {} height {} {} {} {}",
                n.name,
                n.diameter_km,
                f["rim_m"]["value"],
                f["floor_m"]["value"],
                f["depth_m"]["value"],
                f["height_m"]["value"],
                f["geology"]["value"]["en"],
                f["iron_feo"]["value"],
                o["missions"].as_array().unwrap().len()
            );
        }
    }
}
