//! Territories the tables are about, and how the tables name them.

use crate::definition::Names;
use std::collections::HashMap;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Country,
    Region,
    /// Of the republican significance: beside the regions.
    City,
    /// A district or a city with the villages around it.
    District,
}

impl Level {
    pub fn id(self) -> &'static str {
        match self {
            Self::Country => "country",
            Self::Region => "region",
            Self::City => "city",
            Self::District => "district",
        }
    }
}

#[derive(Debug)]
pub struct Region {
    /// KATO, nine digits; `0` is the country.
    pub code: &'static str,
    pub level: Level,
    /// The relation of OpenStreetMap with the border.
    pub osm: u64,
    /// Inside of it.
    pub at: [f64; 2],
    /// This one became smaller when those appeared; the year since when it
    /// does not matter whether a table has them.
    pub with: Vec<(usize, Option<u16>)>,
    pub names: Names,
    /// Other spellings in the tables.
    also: Vec<&'static str>,
}

impl Region {
    /// The region or city a district is in; the country for these.
    pub fn parent(&self) -> Option<&'static Region> {
        match self.level {
            Level::Country => None,
            Level::District => by_code(&format!("{}0000000", &self.code[..2])).map(|i| &ALL[i]),
            _ => Some(&ALL[0]),
        }
    }
}

/// The country is the first; a region goes before its districts.
pub static ALL: LazyLock<Vec<Region>> =
    LazyLock::new(|| parse(include_str!("regions.tsv")).expect("checked by a test"));

fn parse(tsv: &'static str) -> Option<Vec<Region>> {
    let lines = tsv.lines().filter(|l| !l.starts_with('#'));
    let rows: Vec<Vec<&str>> = lines.map(|l| l.split('\t').collect()).collect();
    rows.iter()
        .map(|r| {
            let &[code, level, osm, lon, lat, with, ru, kk, en, also] = r.as_slice() else {
                return None;
            };
            let place = |c: &str| rows.iter().position(|r| r[0] == c);
            let with = with.split(',').filter(|c| !c.is_empty()).map(|w| {
                let (code, year) = w.split_once('@').unzip();
                let year = year.map(str::parse).transpose().ok()?;
                Some((place(code.unwrap_or(w))?, year))
            });
            Some(Region {
                code,
                level: match level {
                    "country" => Level::Country,
                    "region" => Level::Region,
                    "city" => Level::City,
                    "district" => Level::District,
                    _ => return None,
                },
                osm: osm.parse().ok()?,
                at: [lon.parse().ok()?, lat.parse().ok()?],
                with: with.collect::<Option<_>>()?,
                names: [("kk", kk), ("ru", ru), ("en", en)]
                    .map(|(l, n)| (l.into(), n.into()))
                    .into(),
                also: also.split(',').filter(|c| !c.is_empty()).collect(),
            })
        })
        .collect()
}

fn by_code(code: &str) -> Option<usize> {
    static CODES: LazyLock<HashMap<&str, usize>> =
        LazyLock::new(|| ALL.iter().enumerate().map(|(i, r)| (r.code, i)).collect());
    CODES.get(code).copied()
}

/// What a cell with a code says: the tables write the same one as
/// `110000000`, `0110000` and `11`.
#[derive(Debug, PartialEq)]
pub enum Code {
    /// The country, a region or a city beside the regions.
    Known(usize),
    /// Of a district in this region.
    Inside(usize),
    /// Of a region that is no more, or a wrong one.
    Unknown,
    /// Not a code at all.
    None,
}

pub fn code(cell: &str) -> Code {
    let c = cell.trim();
    if c.is_empty() || c.len() > 9 || !c.bytes().all(|b| b.is_ascii_digit()) {
        return Code::None;
    }
    let full = match c.len() {
        _ if c.bytes().all(|b| b == b'0') => "0".to_owned(),
        9 => c.to_owned(),
        7 if c.starts_with('0') => format!("{}000", &c[1..]),
        2 => format!("{c}0000000"),
        _ => return Code::None,
    };
    if let Some(i) = by_code(&full).filter(|i| ALL[*i].level != Level::District) {
        return Code::Known(i);
    }
    match by_code(&format!("{}0000000", &full[..2])) {
        Some(i) if !full.ends_with("0000000") => Code::Inside(i),
        _ => Code::Unknown,
    }
}

/// Of a name: what kind of a territory its words mean.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Word {
    /// `область`, `г.`, or nothing.
    Region,
    /// `район`.
    District,
    /// `г.а.`, a city with its villages.
    Town,
}

/// The same name is written with letters of three alphabets.
fn letter(c: char) -> Option<char> {
    Some(match c {
        'ё' => 'е',
        'a' => 'а',
        'c' => 'с',
        'e' => 'е',
        'o' | 'ө' => 'о',
        'p' => 'р',
        'x' | 'һ' => 'х',
        'y' | 'ү' | 'ұ' => 'у',
        'i' | 'і' => 'ы',
        'k' | 'қ' => 'к',
        'm' => 'м',
        't' => 'т',
        'h' | 'ң' => 'н',
        'b' => 'в',
        'ғ' => 'г',
        'ә' => 'а',
        c if c.is_alphabetic() => c,
        _ => return None,
    })
}

fn fold(name: &str) -> (Word, String) {
    let lower = name.to_lowercase();
    let mut words: Vec<String> = Vec::new();
    for w in lower.split(|c: char| !c.is_alphabetic()) {
        let w: String = w.chars().filter_map(letter).collect();
        if !w.is_empty() {
            words.push(w);
        }
    }
    let mut kind = Word::Region;
    if let Some(i) = words.windows(2).position(|w| w[0] == "г" && w[1] == "а") {
        kind = Word::Town;
        words.drain(i..i + 2);
    } else if words.iter().any(|w| w == "район") {
        kind = Word::District;
    }
    let extra = ["район", "область", "г", "город", "имени", "им"];
    words.retain(|w| !extra.contains(&w.as_str()));
    (kind, words.concat())
}

/// By the first two digits of the code and the folded name; the country and
/// what is beside the regions have no digits.
type ByName = HashMap<(&'static str, Word, String), usize>;

static NAMES: LazyLock<ByName> = LazyLock::new(|| {
    let mut out = HashMap::new();
    for (i, r) in ALL.iter().enumerate() {
        let place = match r.level {
            Level::District => &r.code[..2],
            _ => "",
        };
        for n in r.names.get("ru").map(|n| &**n).iter().chain(&r.also) {
            let (kind, name) = fold(n);
            out.insert((place, kind, name), i);
        }
    }
    out
});

/// The territory with this name; a district is looked for in the region `near`.
pub fn named(name: &str, near: Option<usize>) -> Option<usize> {
    let (kind, name) = fold(name);
    if name.is_empty() {
        return None;
    }
    let place = match kind {
        Word::Region => "",
        _ => ALL[near?].code.get(..2)?,
    };
    NAMES.get(&(place, kind, name)).copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn the_table_is_whole() {
        let count = |l| ALL.iter().filter(|r| r.level == l).count();
        assert_eq!((count(Level::Region), count(Level::City)), (17, 3));
        assert_eq!((ALL[0].code, count(Level::Country)), ("0", 1));
        assert_eq!(count(Level::District), 228);
        for f in [
            |r: &Region| r.code.to_owned(),
            |r: &Region| r.osm.to_string(),
        ] {
            let all: BTreeSet<_> = ALL.iter().map(f).collect();
            assert_eq!(all.len(), ALL.len());
        }
        for (i, r) in ALL.iter().enumerate() {
            assert!(r.names.values().all(|n| !n.is_empty()), "{}", r.code);
            assert!((46.0..88.0).contains(&r.at[0]) && (40.0..56.0).contains(&r.at[1]));
            // Every name leads back to its own territory only.
            let parent = r.parent().and_then(|p| by_code(p.code));
            let expected = match r.level {
                Level::District => Code::Inside(parent.unwrap()),
                _ => Code::Known(i),
            };
            assert_eq!(code(r.code), expected);
            assert_eq!(named(&r.names["ru"], parent), Some(i), "{}", r.code);
            for w in &r.with {
                assert!((r.level == Level::District) == (ALL[w.0].level == Level::District));
            }
        }
        assert_eq!(
            NAMES.len(),
            ALL.len() + ALL.iter().map(|r| r.also.len()).sum::<usize>()
        );
    }

    /// Against ISO 3166-2:KZ, whose numbers are the first digits of KATO, as
    /// the relations of OpenStreetMap have them (extract 2026-12-21).
    #[test]
    fn regions_have_their_own_borders() {
        let osm = [
            (10, 14243026),
            (11, 215743),
            (15, 215683),
            (19, 215718),
            (23, 214834),
            (27, 215441),
            (31, 215722),
            (33, 14312169),
            (35, 215776),
            (39, 1288730),
            (43, 215727),
            (47, 215686),
            (55, 215772),
            (59, 215760),
            (61, 215739),
            (62, 14312737),
            (63, 215699),
            (71, 3087155),
            (75, 2465058),
            (79, 3389772),
        ];
        let ours: Vec<_> = ALL
            .iter()
            .filter(|r| matches!(r.level, Level::Region | Level::City))
            .map(|r| (r.code[..2].parse::<u32>().unwrap(), r.osm))
            .collect();
        assert_eq!(ours, osm);
    }

    #[test]
    fn the_regions_of_2022_and_what_they_were_cut_from() {
        let cut: Vec<_> = ALL
            .iter()
            .filter(|r| matches!(r.level, Level::Region | Level::City) && !r.with.is_empty())
            .map(|r| (&*r.names["en"], &*ALL[r.with[0].0].names["en"]))
            .collect();
        let expected = [
            ("Almaty Region", "Zhetisu Region"),
            ("Karaganda Region", "Ulytau Region"),
            ("Turkistan Region", "Shymkent"),
            ("East Kazakhstan Region", "Abai Region"),
        ];
        assert_eq!(cut, expected);
    }

    #[test]
    fn spellings() {
        let of = |c: &str| by_code(c);
        for (name, near, want) in [
            ("Республика Казахстан3)", None, "0"),
            ("Область Абай3)", None, "100000000"),
            ("Абай ", None, "100000000"),
            ("г.Шымкент2)", None, "790000000"),
            ("г. Алматы", None, "750000000"),
            ("Алматинская", None, "190000000"),
            ("область Жетісу", None, "330000000"),
            ("Ұлытау", None, "620000000"),
            ("Улытау", None, "620000000"),
            // The first letter is of another alphabet.
            ("Aршалынский район", Some("110000000"), "113400000"),
            ("Семей Г.А.", Some("100000000"), "101000000"),
            ("Абайский район", Some("100000000"), "103200000"),
            ("Абайский район", Some("350000000"), "353200000"),
            ("Абайский район", Some("790000000"), "791110000"),
            ("район Алматы", Some("710000000"), "711110000"),
            ("Аксу г.а.", Some("550000000"), "551600000"),
        ] {
            assert_eq!(named(name, near.and_then(of)), of(want), "{name}");
        }
        for (name, near) in [
            ("Южно-Казахстанская", None),
            ("Абайский район", None),
            ("Аксу г.а.", Some("330000000")),
            ("", None),
            ("1)", None),
            ("Всего", None),
        ] {
            assert_eq!(named(name, near.and_then(of)), None, "{name}");
        }
    }

    #[test]
    fn codes() {
        let vko = Code::Known(by_code("630000000").unwrap());
        for c in ["630000000", "0630000", " 63 "] {
            assert_eq!(code(c), vko);
        }
        assert_eq!(code("0"), Code::Known(0));
        assert_eq!(code("0000000"), Code::Known(0));
        // Of a district that has another code now.
        let vko = Code::Inside(by_code("630000000").unwrap());
        assert_eq!(code("636400000"), vko);
        // The old code of the South Kazakhstan region and of its city.
        for c in ["51", "510000000", "511000000"] {
            assert_eq!(code(c), Code::Unknown);
        }
        for c in ["", "2015", "15.5", "1100000000", "Абай", "код КАТО"] {
            assert_eq!(code(c), Code::None, "{c}");
        }
    }
}
