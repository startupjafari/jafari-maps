//! Volcanoes that erupt: advisories of the nine Volcanic Ash Advisory Centers,
//! warnings for pilots (SIGMET) about ash as JSON of the Aviation Weather
//! Center, and the alert levels of the U.S. Geological Survey. All answers are
//! read together: a volcano is in several of them, its newest report counts.

use super::bulletins::{self, Point, areas, day_time, title};
use super::geometry::{self, Geo};
use super::record::text;
use super::{Each, FormatError, Limits};
use crate::model::Shape;
use crate::time;
use serde_json::{Map, Value, json};

const HOUR: i64 = 3600;
/// The next advisory comes in six hours at most.
const KNOWN: i64 = 24 * HOUR;
/// So long a volcano stays after its last advisory.
const WEEK: i64 = 7 * 24 * HOUR;
/// Reports as near as this are of one volcano, degrees.
const NEAR: f64 = 0.15;
const FOOT: f64 = 0.3048;
/// From this height, feet, the Alaska Volcano Observatory gave the red code.
const HIGH: f64 = 25_000.0;

struct Report {
    /// Number in the list of the Smithsonian Institution.
    number: Option<String>,
    name: String,
    place: Point,
    at: i64,
    until: i64,
    /// No ash any more, and no more advisories.
    ended: bool,
    cloud: Option<Shape>,
    /// Of the cloud, feet.
    top: Option<f64>,
    /// 1 to 3.
    hazard: Option<u8>,
    area: Option<String>,
    details: Option<String>,
    center: String,
}

const LABELS: [&str; 17] = [
    "STATUS",
    "DTG",
    "VAAC",
    "VOLCANO",
    "PSN",
    "AREA",
    "SUMMIT ELEV",
    "SOURCE ELEV",
    "ADVISORY NR",
    "INFO SOURCE",
    "AVIATION COLOUR CODE",
    "ERUPTION DETAILS",
    "OBS VA",
    "EST VA",
    "FCST VA",
    "RMK",
    "NXT ADVISORY",
];

/// Fields of an advisory; a long one goes on in the next lines.
fn fields(t: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for l in t.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let label = l
            .split_once(':')
            .filter(|(k, _)| LABELS.iter().any(|x| k.starts_with(x)) && k.len() < 24);
        match (label, out.last_mut()) {
            (Some((k, v)), _) => out.push((k.trim().into(), v.trim().into())),
            (None, Some((_, v))) => {
                v.push(' ');
                v.push_str(l);
            }
            _ => {}
        }
    }
    out
}

/// `N5639` and `E16122`: degrees and minutes.
fn angle(w: &str, plus: char, minus: char, digits: usize) -> Option<f64> {
    let sign = match w.chars().next()? {
        c if c == plus => 1.0,
        c if c == minus => -1.0,
        _ => return None,
    };
    let d = &w[1..];
    if d.len() != digits + 2 || !d.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let minutes: f64 = d[digits..].parse().ok()?;
    let degrees = d[..digits].parse::<f64>().ok()? + minutes / 60.0;
    (minutes < 60.0).then_some(sign * (degrees * 1e5).round() / 1e5)
}

fn place(lat: &str, lon: &str) -> Option<Point> {
    geometry::position(angle(lon, 'E', 'W', 3)?, angle(lat, 'N', 'S', 2)?).ok()
}

/// Outlines of the ash and its top: `SFC/FL330 N5931 E17652 - N5834 …`, the
/// height before the outline or behind it.
fn cloud(t: &str) -> (Option<Shape>, Option<f64>) {
    if t.contains("NOT IDENTIFIABLE") || t.contains("NOT AVBL") || t.contains("NO VA") {
        return (None, None);
    }
    let words = t.split(|c: char| c.is_whitespace() || c == '-');
    let words: Vec<&str> = words.filter(|w| !w.is_empty()).collect();
    let (mut rings, mut ring) = (Vec::new(), Vec::new());
    let mut top: Option<f64> = None;
    let mut i = 0;
    while i < words.len() {
        if let Some(p) = words.get(i + 1).and_then(|lon| place(words[i], lon)) {
            ring.push(p);
            i += 2;
            continue;
        }
        // Behind it stands the wind at some height, not the ash.
        if words[i] == "WIND" {
            break;
        }
        if let Some((_, level)) = words[i].rsplit_once("FL") {
            let level = level.rsplit('/').next().unwrap_or("");
            if let Ok(n) = level
                .trim_matches(|c: char| !c.is_ascii_digit())
                .parse::<f64>()
            {
                top = Some(top.unwrap_or(0.0).max(n * 100.0));
            }
        }
        // Whatever stands between two outlines.
        if !ring.is_empty() {
            rings.push(std::mem::take(&mut ring));
        }
        i += 1;
    }
    rings.push(ring);
    // A line with a width is no outline.
    rings.retain(|r| r.len() > 2);
    (areas(&rings), top)
}

/// The color codes of aviation: 2 is orange, 3 is red.
fn hazard(code: &str) -> Option<u8> {
    match code.trim() {
        "RED" | "WARNING" => Some(3),
        "ORANGE" | "WATCH" => Some(2),
        _ => None,
    }
}

/// `Err`: why it is left out.
fn advisory(t: &str) -> Result<Report, &'static str> {
    const BAD: &str = "bad_format";
    let all = fields(t);
    let get = |k: &str| all.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    let volcano = get("VOLCANO").ok_or(BAD)?;
    let test = get("STATUS").is_some_and(|s| s.starts_with("TEST") || s.starts_with("EXER"));
    let (name, number) = match volcano.rsplit_once(' ') {
        Some((n, v)) if v.len() == 6 && v.bytes().all(|b| b.is_ascii_digit()) => (n, Some(v)),
        _ => (volcano, None),
    };
    if test || t.contains("EXERCISE") || number == Some("999999") {
        return Err("filtered");
    }
    // The advisory is of another center, and that one is read too.
    let nothing = |k: &str| get(k).is_some_and(|v| v.starts_with("NOT PROVIDED"));
    if nothing("OBS VA CLD") && nothing("ERUPTION DETAILS") {
        return Err("filtered");
    }
    let at = get("DTG").and_then(|v| time::pattern(v.trim_end_matches('Z'), "%Y%m%d/%H%M"));
    let at = at.ok_or(BAD)?;
    let mut psn = get("PSN").ok_or(BAD)?.split_whitespace();
    let place = psn.next().zip(psn.next()).and_then(|(a, b)| place(a, b));
    let ended = get("NXT ADVISORY").is_some_and(|v| v.contains("NO FURTHER"));
    let seen = get("OBS VA CLD").or(get("EST VA CLD")).unwrap_or("");
    let (cloud, top) = cloud(seen);
    Ok(Report {
        number: number.map(str::to_owned),
        name: title(name),
        place: place.ok_or("bad_coordinates")?,
        at,
        until: at + if ended { WEEK } else { KNOWN },
        ended,
        cloud: cloud.filter(|_| !ended),
        top: top.filter(|_| !ended),
        hazard: get("AVIATION COLOUR CODE")
            .and_then(hazard)
            .filter(|_| !ended),
        area: get("AREA").map(title),
        details: get("ERUPTION DETAILS").map(str::to_owned),
        center: format!("VAAC {}", title(get("VAAC").unwrap_or(""))),
    })
}

fn sigmet(s: &Value) -> Option<Report> {
    let raw = s["rawSigmet"].as_str()?;
    let from = s["validTimeFrom"].as_i64()?;
    // The parts behind are what is expected.
    let raw = raw.split("FCST").next()?;
    let words: Vec<&str> = raw.split_whitespace().collect();
    let psn = words.iter().position(|w| *w == "PSN")?;
    let place = place(words.get(psn + 1)?, words.get(psn + 2)?)?;
    let name = s["qualifier"].as_str()?;
    let extra = ["ERUPTION", "CLD", "MT", "VOLCAN", "VOLCANO"];
    let name: Vec<&str> = name.split(' ').filter(|w| !extra.contains(w)).collect();
    let rest = words[psn + 3..].join(" ");
    let at = rest.split_once("OBS AT ").and_then(|(_, r)| {
        let t = r.split([' ', 'Z']).next()?;
        let day = time::date(from);
        let t = day_time(&format!("{}{t}", day.get(8..)?), from)?;
        // Seen before midnight, told after it.
        Some(if t > from { t - 24 * HOUR } else { t })
    });
    let (cloud, top) = cloud(&rest);
    Some(Report {
        number: None,
        name: title(&name.join(" ")),
        place,
        at: at.unwrap_or(from),
        until: s["validTimeTo"].as_i64()?,
        ended: false,
        cloud,
        top: top.or(s["top"].as_f64()),
        hazard: None,
        area: None,
        details: None,
        center: format!("SIGMET {}", s["icaoId"].as_str().unwrap_or("")),
    })
}

/// A volcano of the U.S. with the level WATCH or WARNING.
fn alert(f: &Value) -> Option<Report> {
    let p = &f["properties"];
    let hazard = hazard(p["alertLevel"].as_str()?)?;
    let Shape::Point(place) = geometry::geojson(&f["geometry"], 1).ok()?? else {
        return None;
    };
    let at = time::iso(p["alertDate"].as_str()?)?;
    let details = p["noticeSynopsis"].as_str().unwrap_or("");
    let details = details.split_once(" - ").map_or(details, |d| d.1);
    Some(Report {
        number: text(&p["vnum"]),
        name: p["volcanoName"].as_str()?.to_owned(),
        place,
        at,
        until: at + WEEK,
        ended: false,
        cloud: None,
        top: None,
        hazard: Some(hazard),
        area: text(&p["region"]),
        details: Some(details.to_owned()).filter(|d| !d.is_empty()),
        center: "USGS".into(),
    })
}

fn same(a: &Report, b: &Report) -> bool {
    if let (Some(a), Some(b)) = (&a.number, &b.number) {
        return a == b;
    }
    let lon = (a.place[0] - b.place[0]).abs();
    let lon = lon.min(360.0 - lon) * a.place[1].to_radians().cos();
    lon.hypot(a.place[1] - b.place[1]) < NEAR
}

/// A volcano and its cloud, as records.
fn put(all: &[Report], each: Each) -> Result<bool, FormatError> {
    // The newest first. Ash that was seen is not hidden by a report without
    // it, unless that one says it is over.
    let Some(first) = all.first() else {
        return Ok(true);
    };
    let ash = all
        .iter()
        .take_while(|r| !r.ended)
        .find(|r| r.top.is_some() || r.cloud.is_some());
    let main = ash.unwrap_or(first);
    let any = |f: fn(&Report) -> Option<String>| f(main).or_else(|| all.iter().find_map(f));
    let open = || all.iter().take_while(|r| !r.ended);
    let told = open().filter_map(|r| r.hazard).max();
    let high = main.top.is_some_and(|t| t >= HIGH);
    let kind = match (ash.is_some(), &main.ended) {
        (true, _) if high => "ash_high",
        (true, _) => "ash",
        (_, true) => "ended",
        _ if main.center == "USGS" => "alert",
        _ => "no_ash",
    };
    let counted = match kind {
        "ash_high" => Some(3),
        "ash" => Some(2),
        "no_ash" => Some(1),
        _ => None,
    };
    let id = any(|r| r.number.clone()).unwrap_or_else(|| main.name.to_lowercase());
    let name = all.iter().find(|r| r.number.is_some()).unwrap_or(main);
    let base = json!({
        "id": id, "name": name.name, "observed": main.at,
        "until": open().map(|r| r.until).max().unwrap_or(main.until),
        "ash_top": main.top.map(|t| (t * FOOT / 100.0).round() * 100.0),
        "center": main.center,
    });
    let mut record: Map<String, Value> = base.as_object().cloned().unwrap_or_default();
    record.retain(|_, v| !v.is_null());
    let mut volcano = record.clone();
    volcano.extend([
        ("kind".to_owned(), json!(kind)),
        ("hazard".to_owned(), json!(told.max(counted))),
        ("area".to_owned(), json!(any(|r| r.area.clone()))),
        ("details".to_owned(), json!(any(|r| r.details.clone()))),
    ]);
    volcano.retain(|_, v| !v.is_null());
    let more = each(Value::Object(volcano), Geo::Shape(Shape::Point(name.place)))?;
    let Some(cloud) = main.cloud.clone().filter(|_| more) else {
        return Ok(more);
    };
    record.insert("id".into(), format!("{id}-cloud").into());
    record.insert("kind".into(), "cloud".into());
    each(Value::Object(record), Geo::Shape(cloud))
}

/// A record is a volcano, or with the kind `cloud` its ash in the air.
pub fn records(data: &[u8], limits: &Limits, each: Each) -> Result<(), FormatError> {
    let mut all: Vec<Report> = Vec::new();
    for t in bulletins::answers(data) {
        limits.check()?;
        if !t.starts_with(['{', '[']) {
            match advisory(&t) {
                Ok(r) => all.push(r),
                Err(why) => bulletins::drop(each, why)?,
            }
            continue;
        }
        let v: Value = serde_json::from_str(&t).map_err(|e| FormatError::Syntax {
            format: "JSON",
            at: e.line() as u64,
        })?;
        if let Some(l) = v.as_array() {
            let ash = l.iter().filter(|s| s["hazard"] == "VA");
            all.extend(ash.filter_map(sigmet));
        } else if let Some(l) = v["features"].as_array() {
            all.extend(l.iter().filter_map(alert));
        } else {
            bulletins::drop(each, "bad_format")?;
        }
    }
    all.sort_by_key(|r| std::cmp::Reverse(r.at));
    let mut groups: Vec<Vec<Report>> = Vec::new();
    for r in all {
        match groups.iter_mut().find(|g| g.iter().any(|o| same(o, &r))) {
            Some(g) => g.push(r),
            None => groups.push(vec![r]),
        }
    }
    for g in &groups {
        if !put(g, each)? {
            break;
        }
    }
    Ok(())
}
