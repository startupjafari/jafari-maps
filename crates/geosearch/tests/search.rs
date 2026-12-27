//! Behaviour on a small invented town, through the public interface only.

use geocore::{Attrs, Class, Coord, Feature, FeatureId, Geometry, Polygon, SourceKind};
use geoformat::features::{FeatureWriter, TAG_META, write_boxes};
use geoformat::{ContainerWriter, FileKind};
use geosearch::{Federated, Hit, Located, SearchIndex, SearchQuery};
use std::path::PathBuf;
use std::sync::OnceLock;

const LON: f64 = 76.9;
const LAT: f64 = 43.2;

/// Metres east and north of the middle of the town.
fn at(x: f64, y: f64) -> Coord {
    Coord::from_degrees(LON + x / 81_000.0, LAT + y / 111_000.0)
}

fn attrs(a: &[(&str, &str)]) -> Attrs {
    a.iter().copied().collect()
}

fn square(x: f64, y: f64, half: f64) -> Geometry {
    Geometry::Polygons(vec![Polygon {
        outer: vec![
            at(x - half, y - half),
            at(x + half, y - half),
            at(x + half, y + half),
            at(x - half, y + half),
        ],
        holes: vec![],
    }])
}

struct World {
    list: Vec<Feature>,
}

impl World {
    fn add(&mut self, kind: SourceKind, id: u64, class: Class, g: Geometry, a: &[(&str, &str)]) {
        self.list.push(Feature {
            id: FeatureId::new(kind, id),
            class,
            geometry: g,
            attrs: attrs(a),
        });
    }
    fn node(&mut self, id: u64, class: Class, x: f64, y: f64, a: &[(&str, &str)]) {
        self.add(
            SourceKind::Node,
            id,
            class,
            Geometry::Points(vec![at(x, y)]),
            a,
        );
    }
    fn road(&mut self, id: u64, class: Class, line: &[(f64, f64)], a: &[(&str, &str)]) {
        let l = line.iter().map(|p| at(p.0, p.1)).collect();
        self.add(SourceKind::Way, id, class, Geometry::Lines(vec![l]), a);
    }
    fn house(&mut self, id: u64, x: f64, y: f64, street: &str, number: &str) {
        let a = [("addr:street", street), ("addr:housenumber", number)];
        self.add(SourceKind::Way, id, Class::BUILDING, square(x, y, 10.0), &a);
    }
}

fn world() -> World {
    use SourceKind::Relation;
    let mut w = World { list: Vec::new() };
    let border = |n: &'static str, kk: &'static str, en: &'static str, level: &'static str| {
        [
            ("name", kk),
            ("name:kk", kk),
            ("name:ru", n),
            ("name:en", en),
            ("admin_level", level),
        ]
    };
    w.add(
        Relation,
        1,
        Class::COUNTRY_BORDER,
        square(0.0, 0.0, 400_000.0),
        &border("Казахстан", "Қазақстан", "Kazakhstan", "2"),
    );
    w.add(
        Relation,
        2,
        Class::REGION_BORDER,
        square(0.0, 0.0, 200_000.0),
        &border("Алматинская область", "Алматы облысы", "Almaty Region", "4"),
    );
    w.add(
        Relation,
        3,
        Class::REGION_BORDER,
        square(0.0, 0.0, 12_000.0),
        &border("Алматы", "Алматы", "Almaty", "4"),
    );
    w.add(
        Relation,
        4,
        Class::DISTRICT_BORDER,
        square(-3000.0, 0.0, 3000.0),
        &border("Западный район", "Батыс ауданы", "West District", "6"),
    );
    w.node(
        10,
        Class::CITY,
        0.0,
        0.0,
        &[
            ("name", "Алматы"),
            ("name:kk", "Алматы"),
            ("name:ru", "Алматы"),
            ("name:en", "Almaty"),
            ("old_name", "Алма-Ата"),
            ("population", "2000000"),
        ],
    );
    w.node(
        11,
        Class::VILLAGE,
        60_000.0,
        0.0,
        &[
            ("name", "Ақбұлақ"),
            ("name:ru", "Акбулак"),
            ("population", "900"),
        ],
    );

    // A village inside the border of the city, known in other languages too.
    w.node(
        12,
        Class::VILLAGE,
        9000.0,
        -9000.0,
        &[
            ("name", "Қараөзек"),
            ("name:ru", "Караозек"),
            ("name:tr", "Siyahdere"),
            ("name:zh", "黑溪"),
            ("name:ar", "كرأوزك"),
            ("name:prefix", "Prefixword"),
            ("source", "Sourceword"),
            ("source:id", "Sourceword"),
        ],
    );
    // The station has the name of its village.
    w.node(
        13,
        Class::TRAIN_STATION,
        9100.0,
        -9000.0,
        &[("name", "Қараөзек"), ("wikidata", "Q1")],
    );
    // Address points of another source, with postcodes.
    for (i, code) in ["050063", "050063", "A05E6K3"].iter().enumerate() {
        w.add(
            SourceKind::Other,
            900 + i as u64,
            Class::HOUSE_NUMBER,
            Geometry::Points(vec![at(-500.0 + 40.0 * i as f64, -30.0)]),
            &[
                ("addr:street", "проспект Абая"),
                ("addr:housenumber", ["21", "23", "25"][i]),
                ("addr:postcode", code),
                ("source", "addresses"),
            ],
        );
    }

    // One avenue out of pieces with different sets of names.
    let abay = [
        ("name", "Абай даңғылы"),
        ("name:ru", "проспект Абая"),
        ("name:en", "Abay Avenue"),
    ];
    w.road(100, Class::PRIMARY, &[(-1000.0, 0.0), (0.0, 0.0)], &abay);
    w.road(
        101,
        Class::PRIMARY,
        &[(0.0, 0.0), (900.0, 0.0)],
        &[("name", "Абай даңғылы")],
    );
    w.road(
        102,
        Class::PRIMARY,
        &[(1000.0, 0.0), (2000.0, 0.0)],
        &[("name", "проспект Абая")],
    );
    // The same name, another street of the same town, far away.
    w.road(
        103,
        Class::RESIDENTIAL_ROAD,
        &[(-8000.0, 8000.0), (-7800.0, 8000.0)],
        &[("name", "улица Абая")],
    );
    // ... and in the village.
    w.road(
        104,
        Class::RESIDENTIAL_ROAD,
        &[(59_800.0, 0.0), (60_200.0, 0.0)],
        &[("name", "улица Абая")],
    );
    let bi = [
        ("name", "Қазыбек би көшесі"),
        ("name:kk", "Қазыбек би көшесі"),
        ("name:ru", "улица Казыбек би"),
    ];
    w.road(
        105,
        Class::SECONDARY,
        &[(0.0, 700.0), (0.0, 0.0), (0.0, -700.0)],
        &bi,
    );

    for (i, n) in ["8", "10", "10/2", "10А", "12"].iter().enumerate() {
        w.house(
            200 + i as u64,
            -300.0 + 60.0 * i as f64,
            30.0,
            "проспект Абая",
            n,
        );
    }
    w.house(210, 60_000.0, 40.0, "Абая улица", "10");
    w.house(211, 30.0, 300.0, "улица Казыбек би", "50 к3");
    w.house(212, 5000.0, 5000.0, "улица Незнакомая", "7");
    // A block of houses that is a place, not a street.
    w.node(
        20,
        Class::NEIGHBOURHOOD,
        3000.0,
        3000.0,
        &[("name", "8 микрорайон")],
    );
    w.house(213, 3050.0, 3050.0, "8-й микрорайон", "10");

    let pharmacy = [("name", "Садыхан"), ("kind", "amenity=pharmacy")];
    w.node(300, Class::PHARMACY, -240.0, 30.0, &pharmacy); // inside house 10
    w.node(
        301,
        Class::PHARMACY,
        4000.0,
        -4000.0,
        &[("kind", "amenity=pharmacy")],
    );
    w.node(
        302,
        Class::CAFE,
        500.0,
        40.0,
        &[
            ("name", "Coffee Boom"),
            ("kind", "amenity=cafe"),
            ("addr:street", "Абай даңғылы"),
            ("addr:housenumber", "44"),
        ],
    );
    w.node(303, Class::BUS_STOP, 100.0, 5.0, &[("name", "Театр")]);
    w.node(304, Class::BUS_STOP, 160.0, -5.0, &[("name", "Театр")]);
    w.add(
        SourceKind::Way,
        310,
        Class::LAKE,
        square(30_000.0, 30_000.0, 2000.0),
        &[("name", "Қайыңды көлі"), ("name:ru", "озеро Каинды")],
    );
    w
}

/// The index of these objects.
fn build(list: &[Feature]) -> (geosearch::Stats, Vec<u8>) {
    let dir = tempfile::tempdir().unwrap();
    let features: PathBuf = dir.path().join("features.jgf");
    let mut file = ContainerWriter::create(&features, FileKind::Features).unwrap();
    file.section(TAG_META, b"{}").unwrap();
    let mut w = FeatureWriter::new(&mut file).unwrap();
    for block in list.chunks(7) {
        w.push(FeatureWriter::prepare(block).unwrap()).unwrap();
    }
    let boxes = w.finish().unwrap();
    write_boxes(&mut file, &boxes).unwrap();
    file.finish().unwrap();
    let out = dir.path().join("search.jgf");
    let stats = geosearch::build(&features, &out, r#"{"id":"test"}"#, &|_, _| {}).unwrap();
    // Nothing is left beside the result.
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    let bytes = std::fs::read(out).unwrap();
    (stats, bytes)
}

fn index_bytes() -> &'static [u8] {
    static BYTES: OnceLock<Vec<u8>> = OnceLock::new();
    BYTES.get_or_init(|| {
        let (stats, bytes) = build(&world().list);
        assert_eq!(stats.houses, 12);
        assert_eq!(stats.postcodes, 2);
        assert_eq!(stats.houses_without_road, 1);
        bytes
    })
}

fn index() -> SearchIndex {
    SearchIndex::from_bytes(index_bytes()).unwrap()
}

fn ask(q: &str, lang: &str) -> Vec<Hit> {
    index()
        .search(&SearchQuery {
            q: q.into(),
            lang: lang.into(),
            ..Default::default()
        })
        .unwrap()
}

fn first(q: &str) -> String {
    ask(q, "ru").first().map_or(String::new(), |h| h.id.clone())
}

#[test]
fn a_town_in_every_spelling() {
    for q in [
        "Алматы",
        "алматы қаласы",
        "г. Алматы",
        "Almaty",
        "алма",
        "алмтаы",
        "Алма-Ата",
        "алмаата",
        "fkvfns",
        "фдьфен",
        "Алматы ",
    ] {
        assert_eq!(first(q), "n10", "{q}");
    }
    assert_eq!(first("Алматинская область"), "r2");
    assert_eq!(first("алматы облысы"), "r2");
    let h = &ask("almaty", "en")[0];
    assert_eq!(
        (h.name.as_str(), h.address.as_str(), h.class.as_str()),
        ("Almaty", "Kazakhstan", "city")
    );
    assert!(h.bbox.is_some());
}

#[test]
fn pieces_of_a_street_are_one_hit() {
    let hits = ask("абая", "ru");
    let names: Vec<_> = hits
        .iter()
        .map(|h| (h.name.as_str(), h.address.as_str()))
        .collect();
    assert_eq!(
        names
            .iter()
            .filter(|n| **n == ("проспект Абая", "Алматы"))
            .count(),
        1,
        "{names:?}"
    );
    assert_eq!(hits.iter().filter(|h| h.name == "проспект Абая").count(), 1);
    // Different streets stay different.
    assert!(names.contains(&("улица Абая", "Алматы")), "{names:?}");
    assert!(
        names.contains(&("улица Абая", "Акбулак, Алматинская область")),
        "{names:?}"
    );
    // In the other language, with the local name where there is none.
    assert_eq!(ask("Abay avenue", "kk")[0].name, "Абай даңғылы");
    for q in [
        "Қазыбек би",
        "Казыбек би",
        "Kazybek bi",
        "qazybek bi",
        "казыбекби",
        "казибек би",
    ] {
        assert_eq!(first(q), "w105", "{q}");
    }
}

#[test]
fn addresses_in_any_order_and_form() {
    for q in [
        "абая 10 алматы",
        "Алматы, Абая 10",
        "Абай даңғылы 10, Алматы",
        "Almaty Abay avenue 10",
        "алматы пр-т Абая, д. 10",
    ] {
        assert_eq!(first(q), "w201", "{q}");
    }
    for q in [
        "абая 10/2 алматы",
        "Абая 10к2 Алматы",
        "абая 10 корпус 2 алматы",
    ] {
        assert_eq!(first(q), "w202", "{q}");
    }
    assert_eq!(first("абая 10а алматы"), "w203");
    assert_eq!(first("Абая 10 Акбулак"), "w210");
    assert_eq!(first("казыбек би 50к3"), "w211");
    assert_eq!(first("незнакомая 7"), "w212");
    assert_eq!(first("8 мкр 10"), "w213");
    assert_eq!(first("алматы, 8-й мкр., 10"), "w213");
    let h = &ask("абая 10 алматы", "ru")[0];
    assert_eq!(h.name, "проспект Абая 10");
    assert_eq!(h.address, "Западный район, Алматы");
    // A number that is not mapped gives the street, never an invented house.
    let h = &ask("абая 99 алматы", "ru")[0];
    assert_eq!(
        (h.name.as_str(), h.class.as_str()),
        ("проспект Абая", "primary")
    );
}

#[test]
fn what_people_add_to_an_address_does_not_spoil_it() {
    for q in [
        "г. Алматы, пр. Абая, д. 10, кв. 25",
        "Алматы абая 10 офис 12",
        "Алматы, Абай даңғылы 10 үй, 25 пәтер, 3 қабат",
        "Abay ave 10 apt 25, Almaty",
        "абая 10, 2 подъезд",
        "Алматы Абая 10, 2 подъезд, 3 этаж, кв 25",
        "Алматы Абая 10, подъезд 2, этаж 3",
        "050000, Алматы, Абая 10",
        "Абая 10, Алматы 050063",
    ] {
        assert_eq!(first(q), "w201", "{q}");
    }
    // Without another number it is the house itself.
    assert_eq!(first("незнакомая кв 7"), "w212");
}

#[test]
fn postcodes() {
    for (q, name) in [
        ("050063", "050063"),
        ("индекс 050063", "050063"),
        ("Алматы 050063", "050063"),
        ("a05e6k3", "A05E6K3"),
        ("А05Е6К3", "A05E6K3"), // Cyrillic letters
        ("A05 E6K3", ""),
    ] {
        let hits = ask(q, "ru");
        let code = hits.first().filter(|h| h.class == "postcode");
        assert_eq!(code.map_or("", |h| h.name.as_str()), name, "{q}");
        if let Some(h) = code {
            assert_eq!(h.address, "Алматы, Казахстан");
            assert!(h.id.starts_with('o'), "{h:?}");
        }
    }
    // Nobody mapped this one: nothing is invented.
    assert!(ask("999999", "ru").iter().all(|h| h.class != "postcode"));
}

#[test]
fn points_of_other_sources_are_houses() {
    let h = &ask("абая 23 алматы", "ru")[0];
    assert_eq!((h.id.as_str(), h.class.as_str()), ("o901", "house_number"));
    let near = index().reverse(at(-460.0, -30.0), "ru", 3).unwrap();
    assert_eq!(near[0].id, "o901");
    // Where the data came from is no name.
    assert!(ask("sourceword", "ru").is_empty());
    assert!(
        ask("addresses", "ru")
            .iter()
            .all(|h| h.class != "house_number")
    );
}

#[test]
fn names_in_other_languages_are_found_but_not_shown() {
    for q in ["Siyahdere", "siyahder", "黑溪", "کرأوزك", "كراوزك"] {
        let h = &ask(q, "ru")[0];
        assert_eq!((h.id.as_str(), h.name.as_str()), ("n12", "Караозек"), "{q}");
    }
    assert!(ask("prefixword", "ru").is_empty());
}

/// Whole names, their beginnings and what is typed without marks.
#[test]
fn names_of_other_countries() {
    let names: [(&str, &[&str]); 14] = [
        ("Győr", &["Győr", "gyor", "győ"]),
        ("Şişli", &["Şişli", "Sisli", "sisl", "şiş"]),
        ("Čačak", &["Čačak", "Cacak", "caca"]),
        ("Łódź", &["Łódź", "lodz", "łód"]),
        ("Þingvellir", &["Þingvellir", "thingvellir", "þing"]),
        ("Thành phố Đà Nẵng", &["Đà Nẵng", "da nang"]),
        ("東京都", &["東京都", "東京", "東"]),
        ("新宿区", &["新宿区", "新宿"]),
        ("เชียงใหม่", &["เชียงใหม่", "เชียงให", "เชียง"]),
        ("الإسكندرية", &["الإسكندرية", "الاسكندرية", "الاسكن"]),
        ("ירושלים", &["ירושלים", "ירוש"]),
        ("दिल्ली", &["दिल्ली", "दिल"]),
        ("Θεσσαλονίκη", &["Θεσσαλονίκη", "θεσσαλονικη", "ΘΕΣΣΑ"]),
        ("ქუთაისი", &["ქუთაისი", "ქუთა"]),
    ];
    let mut w = World { list: Vec::new() };
    for (i, (name, _)) in names.iter().enumerate() {
        let i = i as u64;
        let x = i as f64 * 30_000.0;
        w.node(i + 1, Class::TOWN, x, 0.0, &[("name", name)]);
    }
    let index = SearchIndex::from_bytes(&build(&w.list).1).unwrap();
    for (i, (_, queries)) in names.iter().enumerate() {
        for q in *queries {
            let q = SearchQuery {
                q: (*q).into(),
                ..Default::default()
            };
            let hits = index.search(&q).unwrap();
            let id = hits.first().map(|h| h.id.clone());
            assert_eq!(id, Some(format!("n{}", i + 1)), "{}", q.q);
        }
    }
}

/// A country with islands beyond the 180th meridian stands on its mainland,
/// not in the middle of a box around the globe.
#[test]
fn a_country_on_both_sides_of_the_date_line() {
    let square = |lon: f64, lat: f64, half: f64| Polygon {
        outer: [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .map(|(x, y)| Coord::from_degrees(lon + x * half, lat + y * half))
            .to_vec(),
        holes: vec![],
    };
    let mut w = World { list: Vec::new() };
    w.add(
        SourceKind::Relation,
        1,
        Class::COUNTRY_BORDER,
        Geometry::Polygons(vec![square(-179.0, -16.0, 1.0), square(177.0, -18.0, 3.0)]),
        &[("name", "Fiji"), ("admin_level", "2")],
    );
    let index = SearchIndex::from_bytes(&build(&w.list).1).unwrap();
    let q = SearchQuery {
        q: "Fiji".into(),
        ..Default::default()
    };
    let [lon, lat] = index.search(&q).unwrap()[0].position;
    assert!((lon - 177.0).abs() < 1.0 && (lat + 18.0).abs() < 1.0);
}

#[test]
fn a_kazakh_keyboard_on_the_digit_row() {
    // «қараөзек» with the Russian and with the English layout on.
    for q in ["0ара-зек", "0fhf-ptr"] {
        assert_eq!(first(q), "n12", "{q}");
    }
    // «абая 25» typed with the Kazakh layout on.
    assert_eq!(first("алматы абая әғ"), "o902");
}

#[test]
fn a_village_inside_the_border_of_a_city() {
    let i = index();
    let hits = i.reverse(at(9050.0, -9300.0), "ru", 5).unwrap();
    assert_eq!(hits.last().unwrap().id, "n12", "{hits:?}");
    // Farther out it is the city again.
    let hits = i.reverse(at(6000.0, -6000.0), "ru", 5).unwrap();
    assert_eq!(hits.last().unwrap().id, "n10", "{hits:?}");
    // The bare name is the village and not its station.
    assert_eq!(first("караозек"), "n12");
}

#[test]
fn the_border_of_a_hit() {
    let (index, r) = (index(), SourceKind::Relation);
    let west = index.border(FeatureId::new(r, 4)).unwrap().unwrap();
    assert!(west.contains(at(-3000.0, 100.0)));
    assert!(west.bbox().contains(at(-5900.0, 0.0)));
    assert!(!west.contains(at(200.0, 100.0)));
    assert!(index.border(FeatureId::new(r, 1)).unwrap().is_some());
    // A hotel, a street: nothing to be inside of.
    assert!(index.border(FeatureId::new(r, 999)).unwrap().is_none());
}

#[test]
fn coordinates_in_the_order_that_is_on_the_map() {
    for q in [
        "43.2, 76.9",
        "76.9, 43.2",
        "76.9 43.2",
        "(43.2; 76.9)",
        "43°12'00\"N 76°54'00\"E",
    ] {
        let h = &ask(q, "ru")[0];
        assert_eq!((h.id.as_str(), h.position), ("o0", [LON, LAT]), "{q}");
    }
    // Neither order is mapped: latitude first.
    assert_eq!(ask("10.5, 20.5", "ru")[0].position, [20.5, 10.5]);
}

#[test]
fn crossings_and_organisations() {
    let h = &ask("угол Абая и Казыбек би", "ru")[0];
    assert_eq!(h.position, [LON, LAT]);
    assert!(h.name.contains(" / "), "{h:?}");

    for q in ["Абая уг. Казыбек би", "corner of Abay and Kazybek bi"] {
        assert_eq!(ask(q, "ru")[0].position, [LON, LAT], "{q}");
    }

    let near = |q: &str| {
        let q = SearchQuery {
            q: q.into(),
            lang: "ru".into(),
            lat: Some(LAT - 0.03),
            lon: Some(LON + 0.045),
            ..Default::default()
        };
        index().search(&q).unwrap()
    };
    for q in ["аптека рядом", "дәріхана", "pharmacy near me"] {
        let hits = near(q);
        assert_eq!(
            (hits[0].id.as_str(), hits[1].id.as_str()),
            ("n301", "n300"),
            "{q}"
        );
        assert_eq!(hits[0].name, "Аптека"); // it has no name in the data
        assert!(hits[0].distance.unwrap() < 1000.0);
    }
    // The address comes from the building around the point.
    let h = &ask("садыхан", "ru")[0];
    assert_eq!(
        (h.id.as_str(), h.address.as_str()),
        ("n300", "проспект Абая 10, Западный район, Алматы")
    );
    assert_eq!(first("coffee boom абая"), "n302");
    assert_eq!(first("кофе бум"), "n302");
    assert_eq!(first("озеро каинды"), "w310");
    // Two platforms of one stop.
    assert_eq!(
        ask("театр", "ru")
            .iter()
            .filter(|h| h.name == "Театр")
            .count(),
        1
    );
}

#[test]
fn box_and_limit() {
    let q = |bbox| SearchQuery {
        q: "абая".into(),
        lang: "ru".into(),
        bbox: Some(bbox),
        limit: Some(2),
        ..Default::default()
    };
    let hits = index().search(&q([77.5, 43.0, 77.8, 43.4])).unwrap();
    assert!(!hits.is_empty());
    assert!(
        hits.iter().all(|h| h.address.contains("Акбулак")),
        "{hits:?}"
    );
    assert!(
        index()
            .search(&q([10.0, 10.0, 11.0, 11.0]))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn reverse_gives_house_street_and_town() {
    let i = index();
    let hits = i.reverse(at(-238.0, 32.0), "ru", 5).unwrap();
    assert_eq!(hits[0].id, "w201");
    assert_eq!(hits[0].distance, Some(0.0));
    assert!(hits.iter().any(|h| h.id == "n300"));
    assert!(hits.iter().any(|h| h.name == "проспект Абая"));
    assert_eq!(hits.last().unwrap().id, "n10");
    // Open country: only the region.
    let hits = i.reverse(at(100_000.0, 100_000.0), "kk", 5).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].name, "Алматы облысы");
    assert!(
        i.reverse(Coord::from_degrees(-180.0, -90.0), "en", 5)
            .unwrap()
            .is_empty()
    );
    assert!(
        i.reverse(Coord::from_degrees(180.0, 90.0), "en", 5)
            .unwrap()
            .is_empty()
    );
    let h = i
        .search(&SearchQuery {
            q: format!("{LAT}, {LON}"),
            lang: "ru".into(),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        (h[0].class.as_str(), h[0].position),
        ("coordinate", [LON, LAT])
    );
    assert!(h.len() > 1);
}

fn address_of(id: FeatureId, x: f64, y: f64, half: f64, tags: [Option<&str>; 2]) -> [String; 3] {
    let f = Federated::new(vec![(String::new(), index())]);
    let of = Located {
        id,
        at: at(x, y),
        bbox: square(x, y, half).bbox(),
        name: tags[0],
        street: tags[1],
    };
    ["ru", "kk", "en"].map(|l| f.address(&of, l).unwrap().unwrap_or_default())
}

#[test]
fn a_known_object_has_the_address_of_reverse() {
    use SourceKind::{Node, Way};
    let of = |kind, id| FeatureId::new(kind, id);
    assert_eq!(
        address_of(of(Way, 201), -240.0, 30.0, 10.0, [None; 2]),
        [
            "проспект Абая 10, Западный район, Алматы",
            "Абай даңғылы 10, Батыс ауданы, Алматы",
            "Abay Avenue 10, West District, Almaty"
        ]
    );
    // Without tags of its own, from the building around it.
    let pharmacy = address_of(of(Node, 300), -240.0, 30.0, 0.0, [Some("Садыхан"), None]);
    assert_eq!(pharmacy[2], "Abay Avenue 10, West District, Almaty");
    let hits = index().reverse(at(-240.0, 30.0), "en", 5).unwrap();
    assert!(
        hits.iter()
            .any(|h| h.id == "n300" && h.address == pharmacy[2])
    );
    // The street of its tags is not on the map: said as it is written there.
    assert_eq!(
        address_of(
            of(Way, 212),
            5000.0,
            5000.0,
            10.0,
            [None, Some("улица Незнакомая 7")]
        )[2],
        "улица Незнакомая 7, Almaty"
    );
}

#[test]
fn an_object_without_an_address_has_its_place() {
    use SourceKind::{Node, Relation, Way};
    let of = |kind, id| FeatureId::new(kind, id);
    let shed = address_of(of(Way, 999), -3000.0, 100.0, 10.0, [None; 2]);
    assert_eq!(shed[2], "West District, Almaty");
    // It crosses the border of the district, then that of the city.
    let line = address_of(of(Way, 998), 0.0, 100.0, 2000.0, [None; 2]);
    assert_eq!(line[2], "Almaty");
    let line = address_of(of(Way, 997), 60_000.0, 100.0, 40_000.0, [None; 2]);
    assert_eq!(line[2], "Almaty Region");
    let line = address_of(of(Way, 996), 0.0, 100.0, 300_000.0, [None; 2]);
    assert_eq!(line[2], "");
    // A town is not in itself, also when its outline was asked for.
    let village = address_of(of(Node, 11), 60_000.0, 0.0, 0.0, [None; 2]);
    assert_eq!(village[0], "Алматинская область");
    let village = address_of(
        of(Relation, 77),
        60_000.0,
        0.0,
        900.0,
        [Some("Акбулак"), None],
    );
    assert_eq!(village[0], "Алматинская область");
}

#[test]
fn the_nearest_settlement_is_found_at_any_distance() {
    let i = index();
    let h = i
        .nearest_settlement(at(300_000.0, 250_000.0), "ru")
        .unwrap();
    let h = h.unwrap();
    assert!(["city", "town", "village", "hamlet"].contains(&h.class.as_str()));
    assert!(h.distance.unwrap() > 300_000.0, "{h:?}");
    // In the middle of the town: the town itself, not a house of it.
    let h = i.nearest_settlement(at(0.0, 0.0), "ru").unwrap().unwrap();
    assert_eq!(h.id, "n10");
    // The far side of the world does not overflow.
    let far = Coord::from_degrees(-180.0, -90.0);
    assert!(i.nearest_settlement(far, "en").unwrap().is_some());
}

#[test]
fn nonsense_is_answered_quickly() {
    let i = index();
    for q in [
        String::new(),
        " ,.-/ ".into(),
        "a".repeat(100_000),
        "абая ".repeat(10_000),
        "1/2/3/4/5/6/7/8/9".into(),
        "10 к к к к 10 / / а".into(),
        "\u{0}\u{306}\u{1F600} 名前 ١٢٣ ß İ".into(),
        "99999999999999999999999 абая".into(),
        "ул ул ул ул ул".into(),
        "рядом".into(),
        "№".into(),
    ] {
        let t = std::time::Instant::now();
        for lang in ["ru", "", "xx", "é"] {
            let q = SearchQuery {
                q: q.clone(),
                lang: lang.into(),
                limit: Some(usize::MAX),
                ..Default::default()
            };
            i.search(&q).unwrap();
        }
        assert!(t.elapsed().as_millis() < 2000, "{}", q.len());
    }
}

#[test]
fn works_from_many_threads() {
    fn shared<T: Send + Sync>(_: &T) {}
    let i = index();
    shared(&i);
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                assert_eq!(
                    i.search(&SearchQuery {
                        q: "алматы".into(),
                        ..Default::default()
                    })
                    .unwrap()[0]
                        .id,
                    "n10"
                )
            });
        }
    });
}

#[test]
fn damaged_files_do_not_panic() {
    let good = index_bytes();
    SearchIndex::from_bytes(good).unwrap().verify().unwrap();
    assert_eq!(index().meta().unwrap(), r#"{"id":"test"}"#);
    let mut x = 1u64;
    let mut caught = 0;
    for round in 0..4000 {
        let mut bad = good.to_vec();
        for _ in 0..1 + round % 3 {
            x = x
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let i = (x >> 20) as usize % bad.len();
            bad[i] = if round % 2 == 0 {
                bad[i] ^ 1 << (x >> 60 & 7)
            } else {
                (x >> 8) as u8
            };
        }
        let Ok(i) = SearchIndex::from_bytes(&bad) else {
            caught += 1;
            continue;
        };
        for q in [
            "абая 10 алматы",
            "аптека",
            "угол абая и казыбек би",
            "ал",
            "алмтаы 8 мкр",
        ] {
            let _ = i.search(&SearchQuery {
                q: q.into(),
                lang: "ru".into(),
                lat: Some(LAT),
                lon: Some(LON),
                ..Default::default()
            });
        }
        let _ = i.reverse(at(-238.0, 32.0), "ru", 5);
        caught += u32::from(i.verify().is_err());
    }
    assert!(caught > 2000, "{caught}");
    for n in (0..good.len()).step_by(97) {
        assert!(SearchIndex::from_bytes(&good[..n]).is_err());
    }
}

fn of(list: World) -> impl Fn(&str, &str) -> Vec<Hit> {
    asking(&build(&list.list).1)
}

fn asking(index: &[u8]) -> impl Fn(&str, &str) -> Vec<Hit> + use<> {
    let index = SearchIndex::from_bytes(index).unwrap();
    move |q, lang| {
        let q = SearchQuery {
            q: q.into(),
            lang: lang.into(),
            ..Default::default()
        };
        index.search(&q).unwrap()
    }
}

/// The border of a state is not the one of a hamlet "Illinois City" in it, but
/// files made before December 2026 say so: `old_illinois.search` is this very
/// world, built then.
#[test]
fn a_region_under_the_name_of_a_village() {
    let mut w = World { list: Vec::new() };
    w.add(
        SourceKind::Relation,
        1,
        Class::REGION_BORDER,
        square(0.0, 0.0, 200_000.0),
        &[
            ("name", "Illinois"),
            ("name:ru", "Иллинойс"),
            ("name:en", "Illinois"),
            ("short_name", "Ill."),
            ("admin_level", "4"),
        ],
    );
    w.node(
        2,
        Class::HAMLET,
        -90_000.0,
        0.0,
        &[("name", "Illinois City")],
    );
    let elgin = [("name", "Elgin"), ("population", "100000")];
    w.node(3, Class::TOWN, 80_000.0, 0.0, &elgin);
    w.node(4, Class::CAFE, 80_100.0, 0.0, &[("name", "Lunch")]);
    w.node(5, Class::CAFE, -90_100.0, 0.0, &[("name", "Supper")]);
    for i in 0..5 {
        let y = 1000.0 * f64::from(i);
        let line = [(79_000.0, y), (81_000.0, y)];
        let name = format!("Illinois {}", ["Street", "Road", "Lane"][i as usize % 3]);
        w.road(
            10 + i as u64,
            Class::PRIMARY,
            &line,
            &[("name", name.as_str())],
        );
    }
    let old = include_bytes!("data/old_illinois.search");
    let old = &old[..];
    let new = build(&w.list).1;
    for (file, id) in [(&new[..], "r1"), (old, "n2")] {
        let index = SearchIndex::from_bytes(file).unwrap();
        let ask = asking(file);
        let state = &ask("Illinois", "en")[0];
        // The number of the state is lost in the old one.
        assert_eq!(state.id, id);
        assert_eq!(
            (state.class.as_str(), state.name.as_str()),
            ("region", "Illinois")
        );
        let middle = at(0.0, 0.0);
        assert!((state.position[0] - middle.lon_deg()).abs() < 0.01);
        assert_eq!(ask("Иллинойс", "ru")[0].name, "Иллинойс");
        let hits = ask("Illinois City", "en");
        let village = hits.iter().find(|h| h.id == "n2").unwrap();
        assert_eq!(
            (village.class.as_str(), village.name.as_str()),
            ("hamlet", "Illinois City")
        );
        assert_eq!(ask("Elgin", "en")[0].address, "Illinois");
        assert_eq!(ask("Elgin", "ru")[0].address, "Иллинойс");
        assert_eq!(ask("Lunch", "en")[0].address, "Elgin, Illinois");
        // In the village itself.
        let supper = &ask("Supper", "en")[0];
        // An old file does not know which state it is in.
        let above = ["Illinois City", "Illinois City, Illinois"][usize::from(id == "r1")];
        assert_eq!(supper.address, above);
        let far = index.reverse(at(0.0, 90_000.0), "en", 5).unwrap();
        let last = far.last().unwrap();
        assert_eq!(
            (last.class.as_str(), last.name.as_str()),
            ("region", "Illinois")
        );
        let near = index.reverse(at(-90_000.0, 300.0), "en", 5).unwrap();
        assert_eq!(near.last().unwrap().name, "Illinois City");
    }
}

#[test]
fn a_remark_in_the_name_is_not_missed_in_the_query() {
    let mut w = World { list: Vec::new() };
    let peak = [("name", "Table Mountain (Maclear's beacon)")];
    w.node(1, Class::PEAK, 0.0, 0.0, &peak);
    let hut = [("name", "Table Mountain Upper Cable Hut")];
    w.node(2, Class::PEAK, 5000.0, 0.0, &hut);
    let ask = of(w);
    let hits = ask("Table Mountain", "en");
    assert_eq!(hits[0].id, "n1");
    assert!(hits[0].score > hits[1].score + 0.03, "{hits:?}");
    assert_eq!(ask("maclears beacon", "en")[0].id, "n1");
}

#[test]
fn known_in_many_languages_is_known_to_many() {
    let mut w = World { list: Vec::new() };
    let names: Vec<(String, String)> = (0..40)
        .map(|i| {
            let word = ["eifel", "torre", "wieza", "tower"][i % 4];
            (
                format!(
                    "name:{}{}",
                    char::from(b'a' + (i / 26) as u8 + 3),
                    char::from(b'a' + (i % 26) as u8)
                ),
                format!(
                    "{word} {}",
                    char::from(b'a' + i as u8 % 26).to_string().repeat(4)
                ),
            )
        })
        .collect();
    let mut all = vec![("name", "Tour Eiffel")];
    all.extend(names.iter().map(|(k, v)| (k.as_str(), v.as_str())));
    w.node(1, Class::MONUMENT, 0.0, 0.0, &[("name", "Tour Eiffel")]);
    w.node(2, Class::MONUMENT, 9000.0, 0.0, &all);
    let hits = of(w)("Tour Eiffel", "en");
    assert_eq!(hits[0].id, "n2");
    assert!(hits[0].score > hits[1].score, "{hits:?}");
}

/// "東京駅" is asked for, "東京" is what the station is called.
#[test]
fn a_station_with_the_word_for_it() {
    let mut w = World { list: Vec::new() };
    w.node(1, Class::TRAIN_STATION, 0.0, 0.0, &[("name", "東京")]);
    w.node(2, Class::TOWN, 9000.0, 0.0, &[("name", "東京")]);
    w.node(3, Class::MALL, 500.0, 0.0, &[("name", "東京駅一番街")]);
    w.node(4, Class::TRAIN_STATION, 20_000.0, 0.0, &[("name", "서울")]);
    let ask = of(w);
    assert_eq!(ask("東京駅", "ja")[0].id, "n1");
    assert_eq!(ask("東京", "ja")[0].id, "n2");
    assert_eq!(ask("東京駅一", "ja")[0].id, "n3");
    assert_eq!(ask("서울역", "ko")[0].id, "n4");
}

#[test]
fn a_promise_tells_who_knows_the_words() {
    let index = index();
    let promise = |q: &str| {
        let q = SearchQuery {
            q: q.into(),
            ..Default::default()
        };
        index.promise(&q).unwrap()
    };
    let town = promise("Алматы");
    assert!(town.complete && town.score > 0.9, "{town:?}");
    let house = promise("проспект Абая 10, Алматы");
    assert!(house.complete && house.score < town.score, "{house:?}");
    let half = promise("Абая Караганда");
    assert!(!half.complete && half.score < house.score, "{half:?}");
    assert!(!promise("алмтаы").complete);
    assert_eq!(promise("qwxzv").score, 0.0);
    assert_eq!(promise(""), Default::default());
}

/// The names of the region when the settlement has another one, or the same.
#[test]
fn which_name_belongs_to_the_region() {
    let border = |own: &'static str, ru: &'static str| {
        [
            ("name", own),
            ("name:ru", ru),
            ("admin_level", "4"),
            ("alt_name", "Kuban"),
        ]
    };
    for (village, own, ru, local, old) in [
        (
            "Кубань",
            "Краснодарский край",
            "Краснодарский край",
            "Краснодарский край",
            &include_bytes!("data/old_kuban.search")[..],
        ),
        (
            "Morelos",
            "Morelos",
            "Морелос",
            "Morelos",
            &include_bytes!("data/old_morelos.search")[..],
        ),
    ] {
        let mut w = World { list: Vec::new() };
        let g = square(0.0, 0.0, 100_000.0);
        w.add(
            SourceKind::Relation,
            1,
            Class::REGION_BORDER,
            g,
            &border(own, ru),
        );
        let names = [("name", village), ("name:en", "Kuban")];
        w.node(2, Class::VILLAGE, 50_000.0, 0.0, &names);
        w.node(3, Class::TOWN, -50_000.0, 0.0, &[("name", "Ейск")]);
        for file in [&build(&w.list).1[..], old] {
            let ask = asking(file);
            assert_eq!(ask("Ейск", "")[0].address, local, "{village}");
            assert_eq!(ask("Ейск", "ru")[0].address, ru, "{village}");
        }
    }
}

/// Which settlements are what a border of the fourth level says.
#[test]
fn a_city_keeps_its_own_border() {
    for (class, name, border, half, same) in [
        (Class::CITY, "Москва", "Москва", 100_000.0, true),
        (Class::CITY, "Алматы", "город Алматы", 100_000.0, true),
        (Class::CITY, "Kansas City", "Kansas", 200_000.0, false),
        (
            Class::VILLAGE,
            "Minnesota Lake",
            "Minnesota",
            200_000.0,
            false,
        ),
        (Class::HAMLET, "Indian Village", "Indiana", 200_000.0, false),
        (Class::HAMLET, "Bayern", "Bayern", 200_000.0, false),
        // The commune of a small country.
        (Class::VILLAGE, "Triesen", "Triesen", 3000.0, true),
        (Class::TOWN, "Foo City", "Foo", 3000.0, true),
    ] {
        let mut w = World { list: Vec::new() };
        let g = square(0.0, 0.0, half);
        let names = [("name", border), ("admin_level", "4")];
        w.add(SourceKind::Relation, 1, Class::REGION_BORDER, g, &names);
        w.node(2, class, 500.0, 0.0, &[("name", name)]);
        let hits = of(w)(border, "");
        let region = hits.iter().any(|h| h.id == "r1" && h.class == "region");
        assert_eq!(region, !same, "{name}: {hits:?}");
    }
}
