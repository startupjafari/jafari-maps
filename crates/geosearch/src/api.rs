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

/// Reads "43.2389, 76.8897", "43,2389 76,8897", "43°14'20\"N 76°53'22\"E",
/// "N43.2389 E76.8897", "geo:43.2,76.8". Without letters latitude is first,
/// unless only the other order is possible.
pub fn parse_coordinates(s: &str) -> Option<Coord> {
    let s = s.trim().to_lowercase();
    let s = s.strip_prefix("geo:").unwrap_or(&s);
    if s.len() > 80 || !s.contains(|c: char| c.is_ascii_digit()) {
        return None;
    }
    // Numbers with the marks around them.
    let mut nums: Vec<(f64, char)> = Vec::new(); // value, mark after
    let mut sides: Vec<(usize, char)> = Vec::new(); // letter, numbers before
    let mut dms = false;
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
        values.extend(nums.iter().map(|n| n.0));
        // Two plain integers are rather a house number or an index.
        if sides.is_empty() && nums.iter().all(|n| n.0.fract() == 0.0) {
            return None;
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
    (lat.abs() <= 90.0 && lon.abs() <= 180.0).then(|| Coord::from_degrees(lon, lat))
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
        ] {
            let c = parse_coordinates(s).unwrap_or_else(|| panic!("{s}"));
            assert!(
                (c.lon - want.lon).abs() < 20 && (c.lat - want.lat).abs() < 20,
                "{s} {c:?}"
            );
        }
        assert_eq!(
            parse_coordinates("103.5, 45.25"),
            Some(Coord::from_degrees(103.5, 45.25))
        );
        assert_eq!(
            parse_coordinates("-33.5 -70.25"),
            Some(Coord::from_degrees(-70.25, -33.5))
        );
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
