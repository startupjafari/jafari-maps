//! Every built-in description, as it is in `sources/`.

use dataengine::definition::{Definition, Format, Live, Names, Readiness, Shape};
use std::path::Path;

fn all() -> Vec<(String, Definition)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("sources");
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "toml") {
            continue;
        }
        let name = path.file_stem().unwrap().to_str().unwrap().to_owned();
        let text = std::fs::read_to_string(&path).unwrap();
        let d = toml::from_str(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
        out.push((name, d));
    }
    assert!(!out.is_empty());
    out
}

fn color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

#[test]
fn ids_are_names_of_files() {
    for (name, d) in all() {
        assert_eq!(name, d.id);
        assert!(d.id.len() <= 48, "{name}");
        assert!(
            d.id.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
            "{name}"
        );
    }
}

#[test]
fn every_text_is_in_three_languages() {
    let whole = |n: &Names| {
        n.len() == 3
            && ["kk", "ru", "en"]
                .iter()
                .all(|l| n.get(*l).is_some_and(|t| !t.trim().is_empty()))
    };
    for (name, d) in all() {
        assert!(whole(&d.names), "{name}: names");
        assert!(d.about.is_empty() || whole(&d.about), "{name}: about");
        assert!(d.nothing.is_empty() || whole(&d.nothing), "{name}: nothing");
        if d.readiness == Readiness::Ready {
            assert!(d.reason.is_empty(), "{name}: reason");
        } else {
            assert!(whole(&d.reason), "{name}: reason");
        }
        for c in &d.categories {
            assert!(whole(&c.names), "{name}: category {}", c.id);
        }
        for p in &d.mapping.props {
            assert!(whole(&p.names), "{name}: prop {}", p.id);
        }
        for l in &d.legend {
            assert!(whole(&l.names), "{name}: legend {}", l.color);
        }
    }
}

#[test]
fn only_what_can_run_has_a_request() {
    for (name, d) in all() {
        match d.readiness {
            Readiness::Ready | Readiness::NeedsKey => {
                assert!(d.license.store, "{name}: may not be stored");
                let Some(r) = d.request.as_ref() else {
                    // Made of the map files of the installation itself.
                    if name == "region-statistics" {
                        assert!(d.optional && d.statistics.is_some());
                        continue;
                    }
                    if name == "osm-webcams" {
                        assert!(d.optional && d.shape == Shape::Point);
                        continue;
                    }
                    // Otherwise only pictures come from files alone; of what
                    // day they are is known here.
                    let day = d.raster.as_ref().and_then(|r| r.fixed_day());
                    assert!(day.is_some() && d.optional, "{name}: no request");
                    assert!(d.shape == Shape::Raster, "{name}");
                    continue;
                };
                assert!(r.urls.iter().all(|u| u.starts_with("https://")), "{name}");
                let key = r.key_header.is_some() || r.urls.iter().any(|u| u.contains("{key}"));
                // Aircraft are told of without a key too; one only raises the limit.
                let may = d.live == Some(Live::Aircraft) && d.readiness == Readiness::Ready;
                assert!(
                    may || key == (d.readiness == Readiness::NeedsKey),
                    "{name}: key"
                );
                assert_eq!(r.format == Format::Wms, d.raster.is_some(), "{name}");
                let model = d.grid.as_ref().is_some_and(|g| g.now.is_none());
                assert_eq!(r.format == Format::Grib2, model, "{name}");
                let pictures = d.raster.is_some() || d.grid.is_some();
                assert_eq!(pictures, d.shape == Shape::Raster, "{name}");
            }
            _ => assert!(d.request.is_none() && d.raster.is_none(), "{name}"),
        }
    }
}

#[test]
fn colors_and_categories_fit_together() {
    for (name, d) in all() {
        let colors = std::iter::once(&d.color)
            .chain(d.categories.iter().filter_map(|c| c.color.as_ref()))
            .chain(d.legend.iter().map(|l| &l.color));
        for c in colors {
            assert!(color(c), "{name}: {c}");
        }
        let m = &d.mapping;
        let used = m
            .category_values
            .values()
            .chain(m.classes.iter().flat_map(|c| c.steps.iter().map(|s| &s.1)));
        for id in used {
            assert!(d.categories.iter().any(|c| c.id == *id), "{name}: {id}");
        }
    }
}

/// The same check a built-in source passes when the program starts.
#[test]
fn the_program_accepts_them() {
    for (name, d) in all() {
        d.check(true).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}
