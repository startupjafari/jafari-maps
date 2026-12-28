//! Tropical cyclones of the world: warnings of the Joint Typhoon Warning
//! Center, forecast advisories and cones of the National Hurricane Center, and
//! the ways behind from EONET. The answers tell about the same storms, so the
//! records are made of all of them together: where a storm is, where it was,
//! where it is expected and how far that may be wrong.

use super::bulletins::{self, Point, after, day_time, title, way};
use super::geometry::{self, Geo};
use super::record::text;
use super::{Each, FormatError, Limits};
use crate::model::Shape;
use crate::time;
use serde_json::{Map, Value, json};

const HOUR: i64 = 3600;
/// Warnings come every 6 or 12 hours: after a day without one it is not known
/// where the storm is.
const KNOWN: i64 = 24 * HOUR;
/// After the last warning.
const ENDED: i64 = 6 * HOUR;
const MS: f64 = 0.514_444;

/// A position at a time, knots.
#[derive(Clone, Copy, Debug)]
struct Fix {
    at: i64,
    place: Point,
    wind: Option<f64>,
}

/// One warning.
struct Warning {
    /// `sh082027`: basin, number, season. As the centers number them.
    key: String,
    name: String,
    /// Number of the warning.
    number: Option<f64>,
    now: Fix,
    gust: Option<f64>,
    pressure: Option<f64>,
    last: bool,
    ahead: Vec<Fix>,
    /// How far winds of 34 knots reach now, nautical miles: north-east,
    /// south-east, south-west, north-west.
    gale: Option<[f64; 4]>,
    center: &'static str,
}

/// The way behind, oldest first.
struct Track {
    key: Option<String>,
    name: String,
    fixes: Vec<Fix>,
}

struct Cone {
    /// Basin and number.
    storm: String,
    number: Option<f64>,
    shape: Shape,
}

/// `15.3S 148.9W` among other words.
fn place(line: &str) -> Option<Point> {
    let side = |w: &str, plus: char, minus: char| {
        let sign = match w.chars().last()? {
            c if c == plus => 1.0,
            c if c == minus => -1.0,
            _ => return None,
        };
        w[..w.len() - 1].parse::<f64>().ok().map(|v| v * sign)
    };
    let words: Vec<&str> = line.split_whitespace().collect();
    words.windows(2).find_map(|w| {
        let lat = side(w[0], 'N', 'S')?;
        let lon = side(w[1].trim_end_matches(['.', ',']), 'E', 'W')?;
        geometry::position(lon, lat).ok()
    })
}

/// `120NE 100SE  60SW  90NW.`: a circle cut into four.
fn quadrants(l: &str) -> Option<[f64; 4]> {
    let of = |side: &str| {
        let mut words = l.split_whitespace();
        let w = words.find_map(|w| w.trim_end_matches('.').strip_suffix(side))?;
        w.trim_start_matches('.').parse::<f64>().ok()
    };
    Some([of("NE")?, of("SE")?, of("SW")?, of("NW")?])
}

/// Basin of a letter behind the number of a storm.
fn basin(letter: char) -> Option<&'static str> {
    Some(match letter {
        'W' => "wp",
        'A' | 'B' => "io",
        'S' | 'P' => "sh",
        'E' => "ep",
        'C' => "cp",
        'L' => "al",
        _ => return None,
    })
}

/// South of the equator a season begins in July.
fn season(basin: &str, at: i64) -> i64 {
    let t = time::date(at);
    let part = |r| t.get(r).and_then(|p: &str| p.parse::<i64>().ok());
    let (year, month) = (part(0..4).unwrap_or(0), part(5..7).unwrap_or(0));
    year + i64::from(basin == "sh" && month >= 7)
}

/// A warning of the JTWC.
fn jtwc(t: &str) -> Option<Warning> {
    // `10DEC26.` is the only whole date.
    let date = t.split_whitespace().find_map(|w| {
        let w = w
            .strip_suffix('.')
            .filter(|w| w.len() == 7 && w.is_ascii())?;
        time::pattern(&title(w), "%d%b%y")
    })?;
    let head = t.lines().find_map(|l| l.split_once(" WARNING NR "))?;
    // `1. SUPER TYPHOON 31W (CEMPAKA)`.
    let (kind, name) = head.0.split_once('(').unwrap_or((head.0, ""));
    let code = kind.split_whitespace().last()?;
    let digits = code.get(..2).filter(|d| d.parse::<u8>().is_ok())?;
    let basin = basin(code[2..].chars().next()?)?;
    let name = name.trim_end_matches(')').trim();
    let number = head.1.split(['/', ' ']).next()?.parse().ok();

    let mut fixes: Vec<Fix> = Vec::new();
    let mut gust = None;
    let mut gale: Vec<f64> = Vec::new();
    let mut of_gale = false;
    // Remarks have positions of other hours.
    for l in t.split("REMARKS:").next()?.lines() {
        if let Some((at, rest)) = l.split_once(" --- ") {
            let (Some(at), Some(place)) = (day_time(at.trim(), date), place(rest)) else {
                continue;
            };
            let wind = None;
            fixes.push(Fix { at, place, wind });
        } else if let Some(fix) = fixes.last_mut()
            && l.contains("MAX SUSTAINED WINDS -")
        {
            fix.wind = after(l, "WINDS -");
            if fixes.len() == 1 {
                gust = after(l, "GUSTS");
            }
        } else if fixes.len() == 1 && l.contains(" QUADRANT") {
            // The first of four lines says of which wind they are.
            if l.contains("RADIUS OF") {
                of_gale = l.contains("RADIUS OF 034 KT");
            }
            let miles = l.rsplit(" - ").next().and_then(|r| after(r, ""));
            gale.extend(miles.filter(|_| of_gale));
        }
    }
    let words = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let pressure = words
        .split_once("MINIMUM CENTRAL PRESSURE AT ")
        .and_then(|(_, r)| after(r, " IS"));
    let now = *fixes.first()?;
    Some(Warning {
        key: format!("{basin}{digits}{}", season(basin, now.at)),
        name: title(if name.is_empty() { code } else { name }),
        number,
        now,
        gust,
        pressure,
        last: words.contains("FINAL WARNING"),
        ahead: fixes.split_off(1),
        gale: gale.try_into().ok(),
        center: "JTWC",
    })
}

/// A forecast advisory of the NHC and the CPHC.
fn nhc(t: &str) -> Option<Warning> {
    let t = t.replace("...", " ... ");
    let lines: Vec<&str> = t.lines().map(str::trim).collect();
    let head = lines
        .iter()
        .find_map(|l| l.split_once(" FORECAST/ADVISORY NUMBER"))?;
    let mut name = head.0.trim_end_matches(" SPECIAL");
    for kind in [
        "POST-TROPICAL CYCLONE ",
        "POTENTIAL TROPICAL CYCLONE ",
        "TROPICAL DEPRESSION ",
        "TROPICAL STORM ",
        "SUBTROPICAL DEPRESSION ",
        "SUBTROPICAL STORM ",
        "HURRICANE ",
        "REMNANTS OF ",
    ] {
        name = name.strip_prefix(kind).unwrap_or(name);
    }
    let key = lines.iter().find_map(|l| {
        let w = l.split_whitespace().last()?;
        let ok = w.len() == 8 && w[..2].bytes().all(|b| b.is_ascii_uppercase());
        let ok = ok && w[2..].bytes().all(|b| b.is_ascii_digit());
        ok.then(|| w.to_ascii_lowercase())
    })?;
    // `2100 UTC SUN OCT 04 2026`.
    let issued = lines.iter().find_map(|l| {
        let w: Vec<&str> = l.split_whitespace().collect();
        let [at, "UTC", _, month, day, year] = w[..] else {
            return None;
        };
        let t = format!("{at:0>4} {} {day} {year}", title(month));
        time::pattern(&t, "%H%M %b %d %Y")
    })?;

    let mut now: Option<Fix> = None;
    let mut ahead: Vec<Fix> = Vec::new();
    let (mut gust, mut pressure, mut gale) = (None, None, None);
    for l in &lines {
        let when = |word: &str| {
            let w = l.split_once(word)?.1.split_whitespace().next()?;
            day_time(w, issued)
        };
        let new = |at: Option<i64>| {
            let wind = None;
            Some(Fix {
                at: at?,
                place: place(l)?,
                wind,
            })
        };
        if now.is_none() && l.contains("CENTER LOCATED NEAR") {
            now = new(when(" AT "));
        } else if l.starts_with("FORECAST VALID") || l.starts_with("OUTLOOK VALID") {
            // Without a place it has dissipated by then.
            ahead.extend(new(when(" VALID ")));
        } else if let Some(p) = after(l, "MINIMUM CENTRAL PRESSURE") {
            pressure = Some(p);
        } else if let Some(v) = after(l, "MAX SUSTAINED WINDS") {
            gust = after(l, "GUSTS TO");
            now = now.map(|f| Fix { wind: Some(v), ..f });
        } else if l.starts_with("34 KT") && ahead.is_empty() {
            gale = gale.or(quadrants(l.trim_start_matches("34 KT")));
        } else if let Some(v) = after(l, "MAX WIND")
            && let Some(f) = ahead.last_mut()
        {
            f.wind = f.wind.or(Some(v));
        }
    }
    Some(Warning {
        key,
        name: title(name),
        number: head.1.split_whitespace().next()?.parse().ok(),
        now: now?,
        gust,
        pressure,
        last: t.contains("THIS IS THE LAST FORECAST/ADVISORY"),
        ahead,
        gale,
        center: "NOAA NHC",
    })
}

/// An event of EONET. Other storms than cyclones are there too.
fn track(e: &Value) -> Option<Track> {
    let urls = e["sources"].as_array()?;
    let urls = urls.iter().filter_map(|s| {
        let known = matches!(s["id"].as_str()?, "JTWC" | "NOAA_NHC");
        s["url"].as_str().filter(|_| known)
    });
    // `…/sh0827.tcw`.
    let key = |u: &str| {
        let (file, _) = u.rsplit('/').next()?.split_once(".tcw")?;
        let ok = file.len() == 6 && file.is_char_boundary(2) && file.is_char_boundary(4);
        ok.then(|| format!("{}20{}", &file[..4], &file[4..]))
    };
    let urls: Vec<&str> = urls.collect();
    if urls.is_empty() {
        return None;
    }
    let fix = |g: &Value| {
        let c = &g["coordinates"];
        let knots = g["magnitudeUnit"] == "kts";
        Some(Fix {
            at: time::iso(g["date"].as_str()?)?,
            place: geometry::position(c[0].as_f64()?, c[1].as_f64()?).ok()?,
            wind: g["magnitudeValue"].as_f64().filter(|_| knots),
        })
    };
    let mut fixes: Vec<Fix> = e["geometry"].as_array()?.iter().filter_map(fix).collect();
    fixes.sort_by_key(|f| f.at);
    Some(Track {
        key: urls.iter().find_map(|u| key(u)),
        name: title(e["title"].as_str()?.split_whitespace().last()?),
        fixes,
    })
}

fn cone(f: &Value, max: usize) -> Option<Cone> {
    let p = f["properties"].as_object()?;
    let get = |name: &str| p.iter().find(|(k, _)| k.eq_ignore_ascii_case(name));
    let get = |name: &str| get(name).and_then(|(_, v)| text(v));
    let number: f64 = get("stormnum")?.parse().ok()?;
    let g = &f["geometry"];
    let polygons: Vec<&Value> = match g["type"].as_str()? {
        "Polygon" => vec![&g["coordinates"]],
        "MultiPolygon" => g["coordinates"].as_array()?.iter().collect(),
        _ => return None,
    };
    // Over the 180th meridian the longitudes go on, to 183 and further.
    let point = |p: &Value| {
        let (x, y) = (p[0].as_f64()?, p[1].as_f64()?);
        (x.abs() <= 360.0 && y.abs() <= 90.0).then_some([x, y])
    };
    let mut rings: Vec<Vec<Point>> = Vec::new();
    for p in polygons {
        let ring = p[0].as_array().filter(|r| r.len() <= max)?;
        rings.push(ring.iter().map(point).collect::<Option<_>>()?);
    }
    let of = get("advisnum")?;
    Some(Cone {
        storm: format!("{}{number:02}", get("basin")?.to_ascii_lowercase()),
        number: of.trim_end_matches(char::is_alphabetic).parse().ok(),
        shape: bulletins::areas(&rings)?,
    })
}

/// One storm of all that is said about it.
fn storm(w: Option<&Warning>, t: Option<&Track>, cones: &[Cone], out: &mut Vec<(Value, Shape)>) {
    let newest = t.and_then(|t| t.fixes.last());
    let fresh = w.filter(|w| newest.is_none_or(|n| n.at <= w.now.at));
    let Some(now) = fresh.map(|w| &w.now).or(newest) else {
        return;
    };
    let ended = fresh.is_some_and(|w| w.last);
    let id = match (w, t) {
        (Some(w), _) => w.key.clone(),
        (None, Some(t)) => (t.key.clone())
            .unwrap_or_else(|| format!("{}-{}", t.name.to_lowercase(), season("", now.at))),
        (None, None) => return,
    };
    let name = w.map(|w| &w.name).or(t.map(|t| &t.name));
    let base = json!({
        "id": id, "name": name, "observed": now.at,
        "until": now.at + if ended { ENDED } else { KNOWN },
    });
    let mut add = |part: &str, shape: Option<Shape>, more: Value| {
        let (Some(shape), Some(base)) = (shape, base.as_object()) else {
            return;
        };
        let mut r: Map<String, Value> = base.clone();
        if !part.is_empty() {
            r.insert("id".into(), format!("{id}-{part}").into());
            r.insert("part".into(), part.into());
        }
        r.extend(more.as_object().cloned().unwrap_or_default());
        r.retain(|_, v| !v.is_null());
        out.push((Value::Object(r), shape));
    };
    let speed = |knots: Option<f64>| knots.map(|k| (k * MS).round());
    let reach = |miles: [f64; 4]| {
        let km = miles.map(|m| format!("{:.0}", m * 1.852));
        miles.iter().any(|m| *m > 0.0).then(|| km.join("/"))
    };

    // A forecast that is older than the storm's place by a day is no news.
    let from = w.filter(|w| now.at - w.now.at < KNOWN);
    let ahead: Vec<&Fix> = from
        .iter()
        .flat_map(|w| &w.ahead)
        .filter(|f| f.at > now.at)
        .collect();
    let later = |hours: i64| {
        let near = |f: &&&Fix| (f.at - now.at - hours * HOUR).abs() <= 3 * HOUR;
        speed(ahead.iter().find(near).and_then(|f| f.wind))
    };
    add(
        "",
        Some(Shape::Point(now.place)),
        json!({
            "knots": now.wind, "wind": speed(now.wind),
            "gust": speed(fresh.and_then(|w| w.gust)),
            "pressure": fresh.and_then(|w| w.pressure),
            "gale": fresh.and_then(|w| w.gale).and_then(reach),
            "wind_24": later(24), "wind_48": later(48), "wind_72": later(72),
            "center": w.map_or("NASA EONET", |w| w.center),
        }),
    );
    let behind = t.iter().flat_map(|t| &t.fixes);
    let mut behind: Vec<Point> = behind.filter(|f| f.at < now.at).map(|f| f.place).collect();
    behind.push(now.place);
    add("behind", way(&behind), Value::Null);
    let mut line = vec![now.place];
    line.extend(ahead.iter().map(|f| f.place));
    let last = ahead.last().map(|f| time::date(f.at));
    add("ahead", way(&line), json!({ "forecast_to": last }));
    let of = |c: &&Cone| w.is_some_and(|w| w.key.starts_with(&c.storm) && w.number == c.number);
    if let Some(c) = cones.iter().find(of).filter(|_| !ahead.is_empty()) {
        add(
            "cone",
            Some(c.shape.clone()),
            json!({ "forecast_to": last }),
        );
    }
}

/// The parts of a storm: `part` is `behind`, `ahead` or `cone`, and is not
/// there for the storm itself.
pub fn records(data: &[u8], limits: &Limits, each: Each) -> Result<(), FormatError> {
    let (mut warnings, mut tracks) = (Vec::<Warning>::new(), Vec::new());
    let mut cones = Vec::new();
    for t in bulletins::answers(data) {
        limits.check()?;
        if t.starts_with('{') {
            let v: Value = serde_json::from_str(&t).map_err(|e| FormatError::Syntax {
                format: "JSON",
                at: e.line() as u64,
            })?;
            if let Some(l) = v["events"].as_array() {
                tracks.extend(l.iter().filter_map(track));
            } else if let Some(l) = v["features"].as_array() {
                cones.extend(l.iter().filter_map(|f| cone(f, limits.vertices)));
            } else {
                bulletins::drop(each, "bad_format")?;
            }
            continue;
        }
        let read = match t.contains("WARNING POSITION") {
            true => jtwc(&t),
            false => nhc(&t),
        };
        match read {
            Some(w) => warnings.push(w),
            None => bulletins::drop(each, "bad_format")?,
        }
    }
    // The newest warning of a storm: another center may have taken it over.
    warnings.sort_by_key(|w| std::cmp::Reverse(w.now.at));
    let mut seen = std::collections::HashSet::new();
    warnings.retain(|w| seen.insert(w.key.clone()));

    let mut out = Vec::new();
    let mut taken = vec![false; tracks.len()];
    for w in &warnings {
        let same = |t: &Track| match &t.key {
            Some(k) => *k == w.key,
            // Names come again in other years.
            None => {
                let near = |f: &Fix| (f.at - w.now.at).abs() < 7 * KNOWN;
                t.name == w.name && t.fixes.last().is_some_and(near)
            }
        };
        let t = tracks.iter().position(same);
        if let Some(t) = t {
            taken[t] = true;
        }
        storm(Some(w), t.map(|t| &tracks[t]), &cones, &mut out);
    }
    for (t, _) in tracks.iter().zip(taken).filter(|(_, taken)| !taken) {
        storm(None, Some(t), &cones, &mut out);
    }
    for (r, shape) in out {
        if !each(r, Geo::Shape(shape))? {
            break;
        }
    }
    Ok(())
}
