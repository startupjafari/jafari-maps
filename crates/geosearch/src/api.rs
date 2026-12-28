//! Request and answer types; their serde form is the HTTP contract.

use geocore::{BBox, Coord, FeatureId, SourceKind};
use serde::{Deserialize, Deserializer, Serialize};

/// `GET /api/v1/search`. Reads both JSON and URL query strings, where all
/// values are text and `bbox` is `w,s,e,n`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SearchQuery {
    #[serde(default)]
    pub q: String,
    /// `kk`, `ru` or `en`; anything else means the local names.
    #[serde(default)]
    pub lang: String,
    #[serde(default, deserialize_with = "number")]
    pub lat: Option<f64>,
    #[serde(default, deserialize_with = "number")]
    pub lon: Option<f64>,
    #[serde(default, deserialize_with = "count")]
    pub limit: Option<usize>,
    /// West, south, east, north: only hits inside.
    #[serde(default, deserialize_with = "bbox")]
    pub bbox: Option<[f64; 4]>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hit {
    /// `n|w|r|o` and the number; a typed coordinate is `o0`.
    pub id: String,
    pub class: String,
    pub name: String,
    pub address: String,
    /// Longitude, latitude.
    pub position: [f64; 2],
    pub bbox: Option<[f64; 4]>,
    /// Metres from the given point.
    pub distance: Option<f64>,
    pub score: f64,
    /// The layer the hit comes from; absent for the main index.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

impl SearchQuery {
    /// The point the user looks at, when both numbers make sense.
    pub(crate) fn from(&self) -> Option<Coord> {
        match (self.lat, self.lon) {
            (Some(lat), Some(lon)) if lat.abs() <= 90.0 && lon.abs() <= 180.0 => {
                Some(Coord::from_degrees(lon, lat))
            }
            _ => None,
        }
    }
}

/// `{"hits": [...]}`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SearchResponse {
    pub hits: Vec<Hit>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Loose {
    Number(f64),
    Text(String),
    List(Vec<f64>),
}

fn number<'de, D: Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
    let bad = || serde::de::Error::custom("expected a number");
    let v = match Option::<Loose>::deserialize(d)? {
        None => return Ok(None),
        Some(Loose::Text(s)) if s.trim().is_empty() => return Ok(None),
        Some(Loose::Text(s)) => s.trim().parse().map_err(|_| bad())?,
        Some(Loose::Number(n)) => n,
        Some(Loose::List(_)) => return Err(bad()),
    };
    if v.is_finite() {
        Ok(Some(v))
    } else {
        Err(bad())
    }
}

fn count<'de, D: Deserializer<'de>>(d: D) -> Result<Option<usize>, D::Error> {
    Ok(number(d)?.map(|v| v.clamp(0.0, 1e6) as usize))
}

fn bbox<'de, D: Deserializer<'de>>(d: D) -> Result<Option<[f64; 4]>, D::Error> {
    let bad = || serde::de::Error::custom("expected west,south,east,north");
    let list: Vec<f64> = match Option::<Loose>::deserialize(d)? {
        None => return Ok(None),
        Some(Loose::Text(s)) if s.trim().is_empty() => return Ok(None),
        Some(Loose::Text(s)) => s
            .split(',')
            .map(|v| v.trim().parse().map_err(|_| bad()))
            .collect::<Result<_, _>>()?,
        Some(Loose::List(l)) => l,
        Some(Loose::Number(_)) => return Err(bad()),
    };
    let b: [f64; 4] = list.try_into().map_err(|_| bad())?;
    let ok = b.iter().all(|v| v.is_finite()) && b[0] <= b[2] && b[1] <= b[3];
    if ok { Ok(Some(b)) } else { Err(bad()) }
}

pub fn id_text(id: FeatureId) -> String {
    let k = match id.kind() {
        SourceKind::Node => 'n',
        SourceKind::Way => 'w',
        SourceKind::Relation => 'r',
        SourceKind::Other => 'o',
    };
    format!("{k}{}", id.source_id())
}

pub fn degrees(c: Coord) -> [f64; 2] {
    [c.lon_deg(), c.lat_deg()]
}

pub fn box_degrees(b: BBox) -> [f64; 4] {
    let (a, b) = (degrees(b.min), degrees(b.max));
    [a[0], a[1], b[0], b[1]]
}

/// A point written as text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Written {
    pub at: Coord,
    /// The same numbers in the other order, when nothing in the text says
    /// which is the latitude and both are possible.
    pub swapped: Option<Coord>,
}

/// Words that say which number follows or stands before.
const SIDES: &[(&str, &str)] = &[
    ("северной широты", "n"),
    ("южной широты", "s"),
    ("восточной долготы", "e"),
    ("западной долготы", "w"),
    ("солтүстік ендік", "n"),
    ("шығыс бойлық", "e"),
    ("latitude", "n"),
    ("longitude", "e"),
    ("широта", "n"),
    ("долгота", "e"),
    ("ендік", "n"),
    ("бойлық", "e"),
    ("north", "n"),
    ("south", "s"),
    ("east", "e"),
    ("west", "w"),
    ("lat", "n"),
    ("long", "e"),
    ("lng", "e"),
    ("lon", "e"),
];

/// Brings the many ways to write a point to digits, marks and n, s, e, w.
fn plain(s: &str) -> String {
    let mut s = s.trim().to_lowercase();
    if let Some(rest) = s.strip_prefix("geo:") {
        // RFC 5870: parameters follow the numbers.
        s = rest.split(['?', ';']).next().unwrap_or("").to_owned();
    }
    for (word, side) in SIDES {
        s = s.replace(word, side);
    }
    s = s
        .replace("''", "\"")
        .replace("’’", "\"")
        .replace("′′", "\"");
    let c: Vec<char> = s.chars().collect();
    let digit = |i: usize| c.get(i).is_some_and(char::is_ascii_digit);
    // "45d01m47.5s": here "s" are seconds and not the south.
    let units = c.windows(2).any(|w| w[0].is_ascii_digit() && w[1] == 'm');
    let mut out = String::with_capacity(s.len());
    for (i, &ch) in c.iter().enumerate() {
        let after = i > 0 && digit(i - 1);
        out.push(match ch {
            'd' if after => '°',
            'm' if after => '\'',
            's' if after && units => '"',
            '(' | ')' | '[' | ']' | '{' | '}' | '/' | '|' | '@' | ':' | '=' => ' ',
            _ => ch,
        });
    }
    // The zoom at the end of a map link: "43.2,76.9,15z".
    if let Some(cut) = out.trim_end().strip_suffix('z')
        && let Some((point, zoom)) = cut.rsplit_once(',')
        && zoom.trim().parse::<f32>().is_ok()
    {
        out = point.to_owned();
    }
    out
}

/// Reads "43.2389, 76.8897", "43,2389 76,8897", "43°14'20\"N 76°53'22\"E",
/// "N43.2389 E76.8897", "geo:43.2,76.8", "43 14 20.0 76 53 22.9" and more.
/// Without letters latitude is first, unless only the other order is
/// possible.
pub fn parse_coordinates(s: &str) -> Option<Written> {
    if s.len() > 200 {
        return None;
    }
    // These two always put latitude first.
    let link = s.trim_start().starts_with("geo:") || s.trim_start().starts_with('@');
    let s = plain(s);
    if s.len() > 100 || !s.contains(|c: char| c.is_ascii_digit()) {
        return None;
    }
    // Numbers with the marks around them.
    let mut nums: Vec<(f64, char)> = Vec::new(); // value, mark after
    let mut sides: Vec<(usize, char)> = Vec::new(); // letter, numbers before
    let mut dms = false;
    let mut cyrillic = false;
    let c: Vec<char> = s.chars().collect();
    // A comma is a decimal mark when dots are absent and two commas or a
    // space separate the values: "43,2389 76,8897".
    let decimal_comma = !s.contains('.')
        && s.matches(',').count() >= 2
        && c.windows(3)
            .filter(|w| w[1] == ',' && w[0].is_ascii_digit() && w[2].is_ascii_digit())
            .count()
            == 2;
    let mut i = 0;
    while i < c.len() {
        cyrillic |= ('а'..='я').contains(&c[i]);
        match c[i] {
            '0'..='9' | '-' | '+' | '−' => {
                let mut t = String::new();
                if matches!(c[i], '-' | '−') {
                    t.push('-');
                }
                if !c[i].is_ascii_digit() {
                    i += 1;
                }
                let from = i;
                while i < c.len()
                    && (c[i].is_ascii_digit()
                        || (c[i] == '.' || decimal_comma && c[i] == ',')
                            && c.get(i + 1).is_some_and(char::is_ascii_digit))
                {
                    t.push(if c[i] == ',' { '.' } else { c[i] });
                    i += 1;
                }
                if i == from {
                    return None;
                }
                let mark = c.get(i).copied().unwrap_or(' ');
                nums.push((t.parse().ok()?, mark));
                continue;
            }
            '°' | 'º' | '\'' | '′' | '’' | '"' | '″' | '”' => dms = true,
            ' ' | ',' | ';' | '\t' => {}
            'n' | 's' | 'e' | 'w' => sides.push((nums.len(), c[i])),
            // Russian north and east; "ш" and "д" of "с.ш." and "в.д.".
            'с' => sides.push((nums.len(), 'n')),
            'в' => sides.push((nums.len(), 'e')),
            'ю' => sides.push((nums.len(), 's')),
            'з' => sides.push((nums.len(), 'w')),
            'ш' | 'д' | '.' => {}
            _ => return None,
        }
        i += 1;
    }
    let mut values: Vec<f64> = Vec::new();
    if dms {
        for (v, mark) in &nums {
            match mark {
                '\'' | '′' | '’' if !values.is_empty() => add_part(&mut values, *v / 60.0),
                '"' | '″' | '”' if !values.is_empty() => add_part(&mut values, *v / 3600.0),
                _ => values.push(*v),
            }
        }
    } else {
        // Two plain integers are rather a house number or an index, and
        // Cyrillic letters between them are prepositions: «с 10 в 12».
        if (sides.is_empty() || cyrillic) && nums.iter().all(|n| n.0.fract() == 0.0) {
            return None;
        }
        // "47 43 0.4 49 05 19.7", "47 43.01 49 05.33".
        let part = nums.len() / 2;
        let bare = |n: &[(f64, char)]| {
            n[..part - 1].iter().all(|v| v.0.fract() == 0.0)
                && n[1..].iter().all(|v| (0.0..60.0).contains(&v.0))
        };
        if matches!(nums.len(), 4 | 6) {
            if !nums.chunks(part).all(bare) {
                return None;
            }
            // Letters stand before or after a whole group.
            sides.iter_mut().for_each(|s| s.0 = s.0.div_ceil(part));
            for n in nums.chunks(part) {
                values.push(n[0].0);
                add_part(&mut values, n[1].0 / 60.0);
                add_part(&mut values, n.get(2).map_or(0.0, |n| n.0) / 3600.0);
            }
        } else {
            values.extend(nums.iter().map(|n| n.0));
        }
    }
    let [mut a, mut b] = <[f64; 2]>::try_from(values).ok()?;
    let mut swap = a.abs() > 90.0 && b.abs() <= 90.0;
    if let [(_, x), (_, y)] = sides[..] {
        let lat = |c| c == 'n' || c == 's';
        if lat(x) == lat(y) {
            return None;
        }
        swap = !lat(x);
        a *= if matches!(x, 's' | 'w') { -1.0 } else { 1.0 };
        b *= if matches!(y, 's' | 'w') { -1.0 } else { 1.0 };
    } else if !sides.is_empty() {
        return None;
    }
    let (lat, lon) = if swap { (b, a) } else { (a, b) };
    let possible = |lat: f64, lon: f64| {
        (lat.abs() <= 90.0 && lon.abs() <= 180.0).then(|| Coord::from_degrees(lon, lat))
    };
    Some(Written {
        at: possible(lat, lon)?,
        swapped: match sides.is_empty() && !swap && !link {
            true => possible(lon, lat),
            false => None,
        },
    })
}

fn add_part(values: &mut [f64], part: f64) {
    if let Some(v) = values.last_mut() {
        *v += if *v < 0.0 { -part } else { part };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coordinates_in_many_forms() {
        let want = Coord::from_degrees(76.8897, 43.2389);
        for s in [
            "43.2389, 76.8897",
            "43.2389 76.8897",
            "43.2389,76.8897",
            "43,2389 76,8897",
            "43,2389, 76,8897",
            "N43.2389 E76.8897",
            "43.2389N, 76.8897E",
            "76.8897E 43.2389N",
            "geo:43.2389,76.8897",
            "43.2389° с.ш. 76.8897° в.д.",
            "43°14'20.04\"N 76°53'22.92\"E",
            "43° 14′ 20.04″ 76° 53′ 22.92″",
            "43°14’20.04’’N 76°53’22.92’’E",
            "43 14 20.04 76 53 22.92",
            "N 43 14 20.04 E 76 53 22.92",
            "43 14.334 76 53.382",
            "43°14.334'N 76°53.382'E",
            "43d14m20.04s 76d53m22.92s",
            "(43.2389, 76.8897)",
            "[43.2389; 76.8897]",
            "43.2389/76.8897",
            "@43.2389,76.8897,15z",
            "geo:43.2389,76.8897?z=15",
            "geo:43.2389,76.8897;u=35",
            "lat: 43.2389, lng: 76.8897",
            "lon=76.8897 lat=43.2389",
            "широта 43.2389 долгота 76.8897",
            "43,2389 северной широты, 76,8897 восточной долготы",
            "ендік 43.2389 бойлық 76.8897",
            "СШ 43.2389 ВД 76.8897",
            "+43.2389 +76.8897",
        ] {
            let c = parse_coordinates(s).unwrap_or_else(|| panic!("{s}")).at;
            assert!(
                (c.lon - want.lon).abs() < 20 && (c.lat - want.lat).abs() < 20,
                "{s} {c:?}"
            );
        }
        assert_eq!(
            parse_coordinates("103.5, 45.25").map(|w| w.at),
            Some(Coord::from_degrees(103.5, 45.25))
        );
        assert_eq!(
            parse_coordinates("-33.5 -70.25").map(|w| w.at),
            Some(Coord::from_degrees(-70.25, -33.5))
        );
        let w = parse_coordinates("76.8897, 43.2389").unwrap();
        assert_eq!(w.swapped, Some(want));
        assert_eq!(parse_coordinates("76.8N 43.2E").unwrap().swapped, None);
        for s in [
            "10/2",
            "абая 10",
            "10 12",
            "43.2",
            "43.2 76.8 5.5",
            "95.5 99.5",
            "",
            "-",
            "1.5.2",
            "с 10 в 12",
            "10 12 5 7",
            "43 75 20.5 76 53 22.9",
            "8 мкр 10.5",
            "10-5 12",
        ] {
            assert_eq!(parse_coordinates(s), None, "{s}");
        }
    }

    #[test]
    fn query_reads_json_and_text_values() {
        let q: SearchQuery = serde_json::from_str(
            r#"{"q":"кафе","lat":"43.2","lon":76.9,"limit":"5","bbox":"76,43,77,44"}"#,
        )
        .unwrap();
        assert_eq!((q.lat, q.lon, q.limit), (Some(43.2), Some(76.9), Some(5)));
        assert_eq!(q.bbox, Some([76.0, 43.0, 77.0, 44.0]));
        let q: SearchQuery =
            serde_json::from_str(r#"{"q":"a","lat":"","bbox":[1,2,3,4]}"#).unwrap();
        assert_eq!((q.lat, q.bbox), (None, Some([1.0, 2.0, 3.0, 4.0])));
        for bad in [
            r#"{"lat":"x"}"#,
            r#"{"bbox":"1,2,3"}"#,
            r#"{"bbox":"3,2,1,4"}"#,
            r#"{"lat":"NaN"}"#,
        ] {
            assert!(serde_json::from_str::<SearchQuery>(bad).is_err(), "{bad}");
        }
    }
}
