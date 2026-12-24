//! Several indexes behind one search.

use geocore::{Class, Coord, Feature, FeatureId, Geometry, SourceKind};
use geoformat::features::{FeatureWriter, TAG_META, write_boxes};
use geoformat::{ContainerWriter, FileKind};
use geosearch::{Federated, Hit, SearchIndex, SearchQuery};

/// Metres east and north of a point in the town.
fn at(x: f64, y: f64) -> Coord {
    Coord::from_degrees(76.9 + x / 81_000.0, 43.2 + y / 111_000.0)
}

fn node(kind: SourceKind, id: u64, class: Class, x: f64, y: f64, a: &[(&str, &str)]) -> Feature {
    Feature {
        id: FeatureId::new(kind, id),
        class,
        geometry: Geometry::Points(vec![at(x, y)]),
        attrs: a.iter().copied().collect(),
    }
}

fn index(list: &[Feature]) -> SearchIndex {
    let dir = tempfile::tempdir().unwrap();
    let features = dir.path().join("features.jgf");
    let mut file = ContainerWriter::create(&features, FileKind::Features).unwrap();
    file.section(TAG_META, b"{}").unwrap();
    let mut w = FeatureWriter::new(&mut file).unwrap();
    w.push(FeatureWriter::prepare(list).unwrap()).unwrap();
    let boxes = w.finish().unwrap();
    write_boxes(&mut file, &boxes).unwrap();
    file.finish().unwrap();
    let out = dir.path().join("search.jgf");
    geosearch::build(&features, &out, "{}", &|_, _| {}).unwrap();
    SearchIndex::from_bytes(&std::fs::read(out).unwrap()).unwrap()
}

fn main_index() -> SearchIndex {
    use SourceKind::{Node, Way};
    let mut street = node(Way, 5, Class::PRIMARY, 0.0, 0.0, &[("name", "улица Абая")]);
    street.geometry = Geometry::Lines(vec![vec![at(-400.0, 0.0), at(400.0, 0.0)]]);
    let house = [
        ("addr:street", "улица Абая"),
        ("addr:housenumber", "10"),
        ("addr:postcode", "050063"),
    ];
    index(&[
        node(
            Node,
            1,
            Class::CITY,
            0.0,
            0.0,
            &[("name", "Алматы"), ("population", "2000000")],
        ),
        node(
            Node,
            2,
            Class::VILLAGE,
            60_000.0,
            0.0,
            &[("name", "Ақбұлақ"), ("name:ru", "Акбулак")],
        ),
        street,
        node(Node, 6, Class::HOUSE_NUMBER, 100.0, 20.0, &house),
        node(
            Node,
            7,
            Class::PHARMACY,
            110.0,
            25.0,
            &[("name", "Садыхан")],
        ),
    ])
}

fn layer() -> SearchIndex {
    use SourceKind::Other;
    let house = |id, x, n| {
        let a = [
            ("addr:street", "Абая"),
            ("addr:housenumber", n),
            ("addr:postcode", if n == "10" { "050063" } else { "050099" }),
            ("source", "addresses"),
        ];
        node(Other, id, Class::HOUSE_NUMBER, x, 30.0, &a)
    };
    index(&[
        // The same city, three kilometres off, with a name of its own.
        node(
            Other,
            1,
            Class::CITY,
            3000.0,
            0.0,
            &[
                ("name", "Almaty"),
                ("alt_name", "Zailiysk"),
                ("source", "names"),
            ],
        ),
        node(
            Other,
            2,
            Class::HAMLET,
            61_000.0,
            500.0,
            &[("name", "Aqbulaq"), ("source", "names")],
        ),
        node(
            Other,
            3,
            Class::HAMLET,
            90_000.0,
            0.0,
            &[("name", "Кызылтау"), ("source", "names")],
        ),
        node(
            Other,
            4,
            Class::PHARMACY,
            130.0,
            30.0,
            &[("name", "Аптека Садыхан")],
        ),
        node(
            Other,
            5,
            Class::PHARMACY,
            200.0,
            60.0,
            &[("name", "Биосфера")],
        ),
        house(6, 110.0, "10"),
        house(7, 300.0, "12"),
    ])
}

fn both() -> Federated {
    Federated::new(vec![
        ("names".into(), layer()),
        (String::new(), main_index()),
    ])
}

fn ask(f: &Federated, q: &str) -> Vec<Hit> {
    f.search(&SearchQuery {
        q: q.into(),
        lang: "ru".into(),
        ..Default::default()
    })
    .unwrap()
}

fn ids(hits: &[Hit]) -> Vec<&str> {
    hits.iter().map(|h| h.id.as_str()).collect()
}

#[test]
fn a_place_known_to_both_is_answered_from_the_main_index() {
    let f = both();
    assert_eq!(f.indexes().map(|i| i.0).collect::<Vec<_>>(), ["", "names"]);
    let hits = ask(&f, "Алматы");
    assert_eq!(ids(&hits), ["n1"]);
    assert_eq!(hits[0].source, None);
    let json = serde_json::to_string(&hits[0]).unwrap();
    assert!(!json.contains("source"), "{json}");
    // A village a kilometre away under the same name is the same village.
    assert_eq!(ids(&ask(&f, "акбулак")), ["n2"]);
    // Only the layer has this name, the place itself is known to both.
    let hits = ask(&f, "Zailiysk");
    assert_eq!((hits[0].id.as_str(), &hits[0].source), ("n1", &None));
}

#[test]
fn a_layer_adds_what_the_main_index_lacks() {
    let f = both();
    let hits = ask(&f, "Кызылтау");
    assert_eq!(hits[0].id, "o3");
    assert_eq!(hits[0].source.as_deref(), Some("names"));
    assert!(
        serde_json::to_string(&hits[0])
            .unwrap()
            .contains(r#""source":"names""#)
    );
    // Houses: one known to both, one only to the layer.
    assert_eq!(ask(&f, "абая 10")[0].id, "n6");
    assert!(!ids(&ask(&f, "абая 10")).contains(&"o6"));
    let hits = ask(&f, "абая 12");
    assert_eq!(
        (hits[0].id.as_str(), hits[0].class.as_str()),
        ("o7", "house_number")
    );
    // One pharmacy under two spellings, and another one next to it.
    let hits = ask(&f, "аптека");
    assert_eq!(ids(&hits), ["n7", "o5"]);
}

#[test]
fn a_postcode_is_one_line() {
    let f = both();
    let codes = |q: &str| {
        let hits = ask(&f, q).into_iter().filter(|h| h.class == "postcode");
        hits.map(|h| (h.name, h.source)).collect::<Vec<_>>()
    };
    assert_eq!(codes("050063"), [("050063".to_owned(), None)]);
    assert_eq!(
        codes("050099"),
        [("050099".to_owned(), Some("names".to_owned()))]
    );
}

#[test]
fn the_main_order_stays_and_the_limit_holds() {
    let f = both();
    let main = main_index();
    for q in [
        "абая",
        "алматы",
        "аптека",
        "садыхан",
        "акбулак",
        "43.2, 76.9",
    ] {
        let q = SearchQuery {
            q: q.into(),
            lang: "ru".into(),
            ..Default::default()
        };
        let own: Vec<Hit> = f
            .search(&q)
            .unwrap()
            .into_iter()
            .filter(|h| h.source.is_none())
            .collect();
        let want = main.search(&q).unwrap();
        assert_eq!(ids(&own), ids(&want), "{}", q.q);
        for limit in 1..4 {
            let q = SearchQuery {
                limit: Some(limit),
                ..q.clone()
            };
            let hits = f.search(&q).unwrap();
            assert!(hits.len() <= limit);
            assert_eq!(hits[0].id, want[0].id, "{}", q.q);
        }
    }
}

#[test]
fn reverse_joins_both() {
    let f = both();
    let hits = f.reverse(at(305.0, 30.0), "ru", 5).unwrap();
    assert_eq!(hits[0].id, "o7", "{hits:?}");
    assert_eq!(hits.last().unwrap().id, "n1");
    let near = f.reverse(at(105.0, 25.0), "ru", 6).unwrap();
    assert_eq!(near[0].id, "n6", "{near:?}");
    assert!(!ids(&near).contains(&"o6") && !ids(&near).contains(&"o4"));
    assert!(ids(&near).contains(&"w5"));
    // The hamlet is only in the layer.
    let hits = f.reverse(at(90_100.0, 0.0), "ru", 3).unwrap();
    assert_eq!(ids(&hits), ["o3"]);
    assert_eq!(f.reverse(at(300.0, 30.0), "ru", 1).unwrap().len(), 1);
    let hamlet = f.nearest_settlement(at(80_000.0, 0.0), "ru").unwrap();
    assert_eq!(hamlet.unwrap().id, "o3");
    let town = f.nearest_settlement(at(300.0, 30.0), "ru").unwrap();
    assert_eq!(town.unwrap().source, None);
}

#[test]
fn a_hamlet_only_the_gazetteer_knows_is_not_the_nearest_settlement() {
    use SourceKind::Other;
    let layer = || {
        index(&[
            node(
                Other,
                1,
                Class::HAMLET,
                80_000.0,
                0.0,
                &[("name", "Talgarsky")],
            ),
            node(Other, 2, Class::VILLAGE, 90_000.0, 0.0, &[("name", "Село")]),
        ])
    };
    let nearest = |source: &str| {
        let f = Federated::new(vec![
            (String::new(), main_index()),
            (source.into(), layer()),
        ]);
        f.nearest_settlement(at(80_000.0, 0.0), "ru")
            .unwrap()
            .unwrap()
            .name
    };
    assert_eq!(nearest("geonames"), "Село");
    // A layer of the organisation is taken at its word.
    assert_eq!(nearest("villages"), "Talgarsky");
}

#[test]
fn one_index_behaves_as_before_and_none_is_empty() {
    let one = Federated::new(vec![(String::new(), main_index())]);
    let main = main_index();
    for q in ["абая 10", "аптека", "43.2, 76.9", "алм"] {
        let q = SearchQuery {
            q: q.into(),
            ..Default::default()
        };
        assert_eq!(one.search(&q).unwrap(), main.search(&q).unwrap());
    }
    assert_eq!(
        one.reverse(at(0.0, 0.0), "kk", 5).unwrap(),
        main.reverse(at(0.0, 0.0), "kk", 5).unwrap()
    );
    let none = Federated::new(Vec::new());
    assert!(ask(&none, "абая").is_empty());
    assert!(none.reverse(at(0.0, 0.0), "ru", 5).unwrap().is_empty());
}
