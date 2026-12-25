//! Names of countries in Kazakh, Russian and English, and of cities in
//! Kazakh, from the Unicode CLDR: speakers of the language vote for them,
//! nothing is transliterated here. The files in `data/cldr` are those of
//! <https://github.com/unicode-org/cldr-json>, tag 49.0.0, unchanged; they are
//! part of the program, so any country can be built without a network.

use crate::registry::Source;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::OnceLock;

pub const VERSION: &str = "49.0.0";
pub const SOURCE: Source = Source {
    id: "cldr",
    name: "Unicode CLDR",
    license: "Unicode-3.0",
    attribution: "© Unicode, Inc. (CLDR)",
    url: "https://www.unicode.org/license.txt",
    share_alike: false,
    mergeable: true,
    namespace: 0,
    notice: "Kazakh names of countries and cities: Unicode CLDR 49, Copyright © 2015-2024 Unicode, \
             Inc., Unicode License v3",
};

const COUNTRIES: [&str; 3] = [
    include_str!("../data/cldr/territories-kk.json"),
    include_str!("../data/cldr/territories-ru.json"),
    include_str!("../data/cldr/territories-en.json"),
];
const ZONES: &str = include_str!("../data/cldr/timeZoneNames-kk.json");

fn language(file: &'static str) -> Value {
    let v: Value = serde_json::from_str(file).expect("a file of the program");
    let main = v["main"].as_object().and_then(|m| m.values().next());
    main.cloned().unwrap_or_default()
}

/// Names of a country in Kazakh, Russian and English by its code of two
/// letters (ISO 3166-1), in the form CLDR prefers.
pub fn country(iso2: &str) -> Option<[&'static str; 3]> {
    Some(countries().get(iso2)?.each_ref().map(String::as_str))
}

/// Code of a country by its name in one of these languages. Disputed ones that
/// have no code are not found.
pub fn country_called(name: &str) -> Option<&'static str> {
    /// Usual names of OpenStreetMap that CLDR has in another form.
    const OTHERS: [(&str, &str); 8] = [
        ("Republic of the Congo", "CG"),
        ("Democratic Republic of the Congo", "CD"),
        ("Myanmar", "MM"),
        ("Pitcairn", "PN"),
        ("South Georgia and South Sandwich Islands", "GS"),
        ("Saint Helena, Ascension and Tristan da Cunha", "SH"),
        ("Turks and Caicos Islands", "TC"),
        ("Острова Тёркс и Кайкос", "TC"),
    ];
    fn plain(s: &str) -> String {
        let s = s.trim().to_lowercase();
        s.strip_prefix("the ").map_or(s.clone(), str::to_owned)
    }
    static ALL: OnceLock<HashMap<String, &'static str>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let known = countries().iter();
        let known = known.flat_map(|(code, l)| l.iter().map(|n| (plain(n), code.as_str())));
        known
            .chain(OTHERS.iter().map(|(n, code)| (plain(n), *code)))
            .collect()
    });
    all.get(&plain(name)).copied()
}

fn countries() -> &'static HashMap<String, [String; 3]> {
    static ALL: OnceLock<HashMap<String, [String; 3]>> = OnceLock::new();
    ALL.get_or_init(|| {
        let [kk, ru, en] = COUNTRIES.map(|f| {
            let v = language(f);
            v["localeDisplayNames"]["territories"].clone()
        });
        let text = |v: &Value| v.as_str().map(str::to_owned);
        kk.as_object()
            .into_iter()
            .flatten()
            // Continents have digits, other forms of a name a suffix.
            .filter(|(code, _)| code.len() == 2)
            .filter_map(|(code, k)| {
                Some((code.clone(), [text(k)?, text(&ru[code])?, text(&en[code])?]))
            })
            .collect()
    })
}

/// Kazakh name of a city after which a time zone (`Europe/London`) is called.
/// `ascii` is its plain English name: another city of the zone gets nothing.
pub fn city_in_kazakh(zone: &str, ascii: &str) -> Option<&'static str> {
    static ALL: OnceLock<HashMap<String, String>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        fn walk(v: &Value, zone: &str, out: &mut HashMap<String, String>) {
            if let Some(city) = v["exemplarCity"].as_str() {
                out.insert(zone.to_owned(), city.to_owned());
            }
            // `America/Argentina/Salta` is a step deeper than most.
            for (k, v) in v.as_object().into_iter().flatten() {
                if v.is_object() {
                    let deeper = [zone, "/", k];
                    walk(v, &deeper[2 * usize::from(zone.is_empty())..].concat(), out);
                }
            }
        }
        let mut out = HashMap::new();
        walk(
            &language(ZONES)["dates"]["timeZoneNames"]["zone"],
            "",
            &mut out,
        );
        out
    });
    let own = zone.rsplit('/').next()?.replace('_', " ");
    let same = own.eq_ignore_ascii_case(ascii.trim());
    all.get(zone).filter(|_| same).map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn countries_by_code() {
        let kz = ["Қазақстан", "Казахстан", "Kazakhstan"];
        assert_eq!(country("KZ"), Some(kz));
        assert_eq!(country("US").unwrap()[0], "Америка Құрама Штаттары");
        for none in ["", "-99", "001", "kz", "US-alt-short"] {
            assert_eq!(country(none), None, "{none:?}");
        }
        // Every member state of the UN has one, and then some.
        let codes = |a: u8| (b'A'..=b'Z').map(move |b| [a, b]);
        let all = (b'A'..=b'Z').flat_map(codes);
        let n = all.filter(|c| country(std::str::from_utf8(c).unwrap()).is_some());
        assert!(n.count() >= 249);
    }

    #[test]
    fn countries_by_name() {
        for name in ["China", "Китай", "Қытай", " CHINA"] {
            assert_eq!(country_called(name), Some("CN"), "{name}");
        }
        assert_eq!(country_called("The Bahamas"), Some("BS"));
        assert_eq!(country_called("Myanmar"), Some("MM"));
        for none in ["", "Somaliland", "中国", "Shanghai"] {
            assert_eq!(country_called(none), None, "{none:?}");
        }
        // No name stands for two of them, and other names lead somewhere.
        for (code, names) in countries() {
            for n in names {
                assert_eq!(country_called(n), Some(code.as_str()), "{n}");
            }
        }
    }

    #[test]
    fn cities_only_by_their_own_zone() {
        assert_eq!(city_in_kazakh("Asia/Omsk", "Omsk"), Some("Омбы"));
        let salta = city_in_kazakh("America/Argentina/Salta", "Salta");
        assert_eq!(salta, Some("Сальта"));
        let york = city_in_kazakh("America/New_York", "New York");
        assert_eq!(york, Some("Нью-Йорк"));
        // Boston keeps the time of New York, not its name.
        assert_eq!(city_in_kazakh("America/New_York", "Boston"), None);
        assert_eq!(city_in_kazakh("", ""), None);
    }
}
