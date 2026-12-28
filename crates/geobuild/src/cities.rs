//! Cities of the whole world for the overview, and Kazakh names for it.
//! Natural Earth has 26 languages, but not Kazakh. CLDR has it for countries
//! and for the cities of time zones, OpenStreetMap for some hundreds more.
//! Names are joined by codes, never by their sound, and all of them are part
//! of the program: any country is built with them.

use geocore::{Attrs, Class, Geometry};
use geosource::cldr;
use geosource::shapefile::{Shape, Table};
use std::collections::HashMap;
use std::sync::OnceLock;

/// Archive of Natural Earth with the cities.
pub const FILE: &str = "ne_10m_populated_places.zip";
/// From this number of inhabitants on a city stands among the large ones.
const LARGE: f64 = 100_000.0;

/// Id of Wikidata and the name, by lines; `#` begins a comment.
const FROM_OSM: &str = include_str!("../data/cities-kk.tsv");

fn from_osm(wikidata: &str) -> Option<&'static str> {
    static ALL: OnceLock<HashMap<&str, &str>> = OnceLock::new();
    let lines = || FROM_OSM.lines().filter(|l| !l.starts_with('#'));
    let all = ALL.get_or_init(|| lines().filter_map(|l| l.split_once('\t')).collect());
    all.get(wikidata).copied()
}

fn number(t: &Table, row: usize, field: &str) -> Option<f64> {
    t.get(row, field)?.parse().ok()
}

pub fn city(t: &Table, row: usize, shape: Shape) -> Option<(Class, Geometry, Attrs)> {
    let Shape::Points(at) = shape else {
        return None;
    };
    let capital = match t.get(row, "featurecla")?.as_str() {
        "Admin-0 capital" => Some("yes"),
        "Admin-1 capital" => Some("4"),
        // Bases in Antarctica and places that are no more.
        "Scientific station" | "Meteorological Station" | "Historic place" => return None,
        _ => None,
    };
    let people = number(t, row, "pop_max").filter(|v| *v > 0.0);
    let large = capital == Some("yes") || people.is_some_and(|p| p >= LARGE);
    let english = t.get(row, "name_en").or_else(|| t.get(row, "name"))?;
    let russian = t.get(row, "name_ru");
    let wikidata = t.get(row, "wikidataid");
    let zone = t.get(row, "timezone").unwrap_or_default();
    let plain = t.get(row, "nameascii").unwrap_or_default();
    // Natural Earth counts tiles of 256 pixels, we 512.
    let least = if large { 3.0 } else { 6.0 };
    let zoom = (number(t, row, "min_zoom")? - 1.0).ceil().max(least);
    let mut a = Attrs::default();
    for (key, v) in [
        // What a reader of Kazakh gets where there is no Kazakh name: the
        // Russian one is closer than the English one.
        ("name", russian.clone().or_else(|| Some(english.clone()))),
        (
            "name:kk",
            cldr::city_in_kazakh(&zone, &plain)
                .or_else(|| from_osm(wikidata.as_deref()?))
                .map(Into::into),
        ),
        ("name:ru", russian),
        ("name:en", Some(english)),
        ("population", people.map(|v| format!("{v:.0}"))),
        ("wikidata", wikidata),
        ("capital", capital.map(Into::into)),
        ("min_zoom", Some(format!("{zoom:.0}"))),
    ] {
        if let Some(v) = v {
            a.set(key, v);
        }
    }
    let class = if large { Class::CITY } else { Class::TOWN };
    Some((class, Geometry::Points(at), a))
}

/// Kazakh names of the rows of the table of countries. Reefs, bases and a
/// rented cosmodrome carry the code of their state, but its name is not
/// theirs: the row with the most people gets it.
pub fn countries_in_kazakh(t: &Table) -> HashMap<usize, &'static str> {
    let people = |row: usize| number(t, row, "pop_est").unwrap_or(0.0);
    let mut largest: HashMap<String, usize> = HashMap::new();
    for row in 0..t.len() {
        if let Some(code) = t.get(row, "iso_a2_eh") {
            let best = largest.entry(code).or_insert(row);
            if people(row) > people(*best) {
                *best = row;
            }
        }
    }
    let name = |(code, row): (String, usize)| Some((row, cldr::country(&code)?[0]));
    largest.into_iter().filter_map(name).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use geocore::Coord;

    /// A table (dBase III) with fields of 40 bytes.
    fn table(fields: &[&str], rows: &[&[&str]]) -> Table {
        let size = 1 + 40 * fields.len();
        let mut d = vec![3, 0, 0, 0];
        d.extend((rows.len() as u32).to_le_bytes());
        d.extend((33 + 32 * fields.len() as u16).to_le_bytes());
        d.extend((size as u16).to_le_bytes());
        d.resize(32, 0);
        let pad = |s: &str, n: usize| {
            let mut b = s.as_bytes().to_vec();
            b.resize(n, 0);
            b
        };
        for f in fields {
            d.extend(pad(f, 16));
            d.push(40);
            d.extend([0; 15]);
        }
        d.push(0x0d);
        for r in rows {
            d.push(b' ');
            r.iter().for_each(|v| d.extend(pad(v, 40)));
        }
        Table::parse(&d).unwrap()
    }

    #[test]
    fn cities_keep_their_names_and_size() {
        // Rows of Natural Earth 5.1.1.
        let t = table(
            &[
                "FEATURECLA",
                "NAMEASCII",
                "NAME_EN",
                "NAME_RU",
                "POP_MAX",
                "TIMEZONE",
                "MIN_ZOOM",
                "WIKIDATAID",
            ],
            &[
                &[
                    "Admin-1 capital",
                    "Omsk",
                    "Omsk",
                    "Омск",
                    "1135000",
                    "Asia/Omsk",
                    "5.0",
                    "Q898",
                ],
                &[
                    "Populated place",
                    "Urgut",
                    "Urgut",
                    "Ургут",
                    "99675",
                    "Asia/Samarkand",
                    "7.0",
                    "",
                ],
                &[
                    "Scientific station",
                    "Vostok",
                    "Vostok",
                    "",
                    "0",
                    "",
                    "3.0",
                    "",
                ],
            ],
        );
        let at = || Shape::Points(vec![Coord::from_degrees(73.4, 55.0)]);
        let (class, _, a) = city(&t, 0, at()).unwrap();
        assert_eq!(class, Class::CITY);
        for (k, v) in [
            ("name:kk", "Омбы"),
            ("name:ru", "Омск"),
            ("name:en", "Omsk"),
            ("population", "1135000"),
            ("capital", "4"),
            ("wikidata", "Q898"),
            ("min_zoom", "4"),
        ] {
            assert_eq!(a.get(k), Some(v), "{k}");
        }
        let (class, _, a) = city(&t, 1, at()).unwrap();
        assert_eq!((class, a.get("name:kk")), (Class::TOWN, None));
        assert_eq!(a.get("name"), Some("Ургут"));
        // Every line of the table is a name in Kazakh letters.
        assert_eq!(from_osm("Q649"), Some("Мәскеу"));
        let lines = FROM_OSM.lines().filter(|l| !l.starts_with('#'));
        for l in lines {
            let (id, name) = l.split_once('\t').unwrap();
            assert!(id.starts_with('Q') && from_osm(id) == Some(name), "{l}");
            assert!(name.chars().all(|c| !c.is_ascii_alphabetic()), "{l}");
        }
        assert_eq!(city(&t, 2, at()), None);
        assert_eq!(city(&t, 0, Shape::Null), None);
    }

    #[test]
    fn a_state_shares_its_code_but_not_its_name() {
        let t = table(
            &["ISO_A2_EH", "POP_EST"],
            &[&["KZ", "0"], &["KZ", "18513930"], &["-99", "326000"]],
        );
        let names = countries_in_kazakh(&t);
        assert_eq!(names, [(1, "Қазақстан")].into());
    }
}
