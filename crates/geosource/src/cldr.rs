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
    static ALL: OnceLock<HashMap<String, [String; 3]>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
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
    });
    Some(all.get(iso2)?.each_ref().map(String::as_str))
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
