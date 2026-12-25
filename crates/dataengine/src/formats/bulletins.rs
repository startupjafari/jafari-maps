//! What the readers of bulletins have in common. Such an answer is a text for
//! people with a strict form. All answers of a source are read together, one
//! after another behind [`NEXT`]: one storm or volcano is in several of them.

use super::geometry::Geo;
use super::{Each, FormatError};
use crate::model::Shape;
use serde_json::Value;

/// Stands before every answer; no text and no JSON has it.
pub const NEXT: u8 = 0x1e;

pub type Point = [f64; 2];

/// The answers as texts, without the empty ones.
pub fn answers(data: &[u8]) -> impl Iterator<Item = String> + '_ {
    let parts = data.split(|b| *b == NEXT);
    parts
        .map(|p| super::to_utf8(p).trim().to_owned())
        .filter(|t| !t.is_empty())
}

/// An answer that is not what the reader knows, or not of interest.
pub fn drop(each: Each, reason: &'static str) -> Result<(), FormatError> {
    each(Value::Null, Geo::Bad(reason)).map(|_| ())
}

/// Seconds of a day and a time like `250600` or `25/0600Z`: of the days with
/// this number the one nearest to `about`.
pub fn day_time(text: &str, about: i64) -> Option<i64> {
    let t: String = text.trim_end_matches('Z').replacen('/', "", 1);
    if t.len() != 6 || !t.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let day: i8 = t[..2].parse().ok()?;
    let (h, m): (i64, i64) = (t[2..4].parse().ok()?, t[4..].parse().ok()?);
    if h > 24 || m > 59 {
        return None;
    }
    let first = crate::time::utc(about)?.date().first_of_month();
    [-1, 0, 1]
        .into_iter()
        .filter_map(|months| {
            let month = first.checked_add(jiff::Span::new().months(months)).ok()?;
            let date = jiff::civil::Date::new(month.year(), month.month(), day).ok()?;
            let start = jiff::tz::TimeZone::UTC.to_timestamp(date.at(0, 0, 0, 0));
            Some(start.ok()?.as_second() + h * 3600 + m * 60)
        })
        .min_by_key(|t| (t - about).abs())
}

/// The first number after `word`.
pub fn after(text: &str, word: &str) -> Option<f64> {
    let rest = &text[text.find(word)? + word.len()..];
    let mut words = rest.split(|c: char| c.is_whitespace() || c == ',');
    words.find_map(|w| w.trim_end_matches('.').parse().ok())
}

/// `TROPICAL CYCLONE` → `Tropical Cyclone`.
pub fn title(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut start = true;
    for c in s.trim().chars() {
        match start {
            true => out.extend(c.to_uppercase()),
            false => out.extend(c.to_lowercase()),
        }
        // `08P` is a number.
        start = !c.is_alphabetic();
    }
    out
}

/// Longitudes go on over the 180th meridian instead of jumping back.
fn unroll(line: &[Point]) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::with_capacity(line.len());
    for &[x, y] in line {
        let x = match out.last() {
            Some(last) => x + ((last[0] - x) / 360.0).round() * 360.0,
            None => x,
        };
        out.push([x, y]);
    }
    out
}

/// A way, cut at the 180th meridian. `None`: it has no length.
pub fn way(line: &[Point]) -> Option<Shape> {
    let mut line = unroll(line);
    line.dedup();
    if line.len() < 2 {
        return None;
    }
    let world = |x: f64| ((x + 180.0) / 360.0).floor();
    let mut parts: Vec<Vec<Point>> = Vec::new();
    let mut part: Vec<Point> = Vec::new();
    let mut at = world((line[0][0] + line[1][0]) / 2.0);
    for pair in line.windows(2) {
        let [a, b] = [pair[0], pair[1]];
        if part.is_empty() {
            part.push([a[0] - at * 360.0, a[1]]);
        }
        let next = world(b[0]);
        // An end right on the meridian is in both worlds.
        let edge = (at + if b[0] > a[0] { 1.0 } else { 0.0 }) * 360.0 - 180.0;
        if next != at && b[0] != edge {
            let y = a[1] + (b[1] - a[1]) * (edge - a[0]) / (b[0] - a[0]);
            part.push([edge - at * 360.0, y]);
            parts.push(std::mem::take(&mut part));
            at = next;
            part.push([edge - at * 360.0, y]);
        }
        part.push([b[0] - at * 360.0, b[1]]);
    }
    parts.push(part);
    parts.iter_mut().for_each(|p| p.dedup());
    parts.retain(|p| p.len() > 1);
    match parts.len() {
        0 => None,
        1 => parts.pop().map(Shape::LineString),
        _ => Some(Shape::MultiLineString(parts)),
    }
}

/// Outlines without holes, each cut at the 180th meridian.
pub fn areas(rings: &[Vec<Point>]) -> Option<Shape> {
    let mut out: Vec<Vec<Vec<Point>>> = Vec::new();
    for ring in rings {
        let mut ring = unroll(ring);
        ring.dedup();
        if ring.first() != ring.last() {
            ring.push(ring[0]);
        }
        for world in [-360.0, 0.0, 360.0] {
            let mut part: Vec<Point> = ring.iter().map(|p| [p[0] - world, p[1]]).collect();
            for edge in [-180.0, 180.0] {
                part = within(&part, edge);
            }
            let wide = part.iter().any(|p| p[0] != part[0][0]);
            let high = part.iter().any(|p| p[1] != part[0][1]);
            if part.len() > 3 && wide && high {
                out.push(vec![part]);
            }
        }
    }
    match out.len() {
        0 => None,
        1 => out.pop().map(Shape::Polygon),
        _ => Some(Shape::MultiPolygon(out)),
    }
}

/// The part of a closed ring on this side of the meridian `edge`.
fn within(ring: &[Point], edge: f64) -> Vec<Point> {
    let inside = |p: &Point| p[0] * edge.signum() <= edge.abs();
    let mut out: Vec<Point> = Vec::new();
    let mut put = |p: Point| {
        // Along the edge only the ends count: what goes there and back again
        // would be a line without an area.
        while let [.., a, b] = out[..]
            && [a[0], b[0], p[0]] == [edge; 3]
        {
            out.pop();
        }
        if out.last() != Some(&p) {
            out.push(p);
        }
    };
    for w in ring.windows(2) {
        let [a, b] = [w[0], w[1]];
        if inside(&a) {
            put(a);
        }
        if inside(&a) != inside(&b) {
            let t = (edge - a[0]) / (b[0] - a[0]);
            put([edge, a[1] + t * (b[1] - a[1])]);
        }
    }
    let Some(&first) = out.first() else {
        return out;
    };
    // The same where the ring closes.
    let on = |p: &Point| p[0] == edge;
    if on(&first) && out.len() > 2 {
        while out.len() > 2 && on(&out[out.len() - 1]) && on(&out[out.len() - 2]) {
            out.pop();
        }
        if on(&out[1]) && on(&out[out.len() - 1]) {
            out.remove(0);
        }
    }
    out.push(out[0]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> i64 {
        crate::time::iso(s).unwrap()
    }

    #[test]
    fn a_day_of_the_nearest_month() {
        let about = t("2026-12-31T18:00:00Z");
        assert_eq!(day_time("010600Z", about), Some(t("2027-01-01T06:00:00Z")));
        assert_eq!(day_time("31/1200Z", about), Some(t("2026-12-31T12:00:00Z")));
        let about = t("2027-03-01T00:00:00Z");
        assert_eq!(day_time("281800", about), Some(t("2027-02-28T18:00:00Z")));
        for bad in ["", "320000Z", "0106Z", "01060я", "010660Z"] {
            assert_eq!(day_time(bad, about), None, "{bad}");
        }
    }

    #[test]
    fn ways_over_the_180th_meridian() {
        let line = way(&[[170.0, 0.0], [178.0, 4.0], [-178.0, 8.0]]);
        let west = vec![[170.0, 0.0], [178.0, 4.0], [180.0, 6.0]];
        let east = vec![[-180.0, 6.0], [-178.0, 8.0]];
        assert_eq!(line, Some(Shape::MultiLineString(vec![west, east])));
        // It begins on the meridian, whatever its sign.
        for x in [180.0, -180.0] {
            let line = way(&[[x, 24.0], [177.0, 25.0]]);
            let whole = vec![[180.0, 24.0], [177.0, 25.0]];
            assert_eq!(line, Some(Shape::LineString(whole)), "{x}");
            let line = way(&[[177.0, 25.0], [x, 24.0]]);
            let whole = vec![[177.0, 25.0], [180.0, 24.0]];
            assert_eq!(line, Some(Shape::LineString(whole)), "{x}");
        }
        assert_eq!(way(&[[1.0, 1.0], [1.0, 1.0]]), None);
        assert_eq!(way(&[]), None);
    }

    #[test]
    fn areas_over_the_180th_meridian() {
        let ring = vec![[178.0, 0.0], [-178.0, 0.0], [-178.0, 2.0], [178.0, 2.0]];
        let Some(Shape::MultiPolygon(parts)) = areas(&[ring]) else {
            panic!("two parts");
        };
        assert_eq!(parts.len(), 2);
        let all = parts.iter().flatten().flatten();
        assert!(
            all.clone()
                .all(|p| p[0].abs() >= 178.0 && p[0].abs() <= 180.0)
        );
        // The edge is cut where it crosses, and nothing sticks out of the parts.
        let ring = vec![[170.0, 0.0], [182.0, 6.0], [170.0, 12.0], [170.0, 0.0]];
        let west = vec![
            [170.0, 0.0],
            [180.0, 5.0],
            [180.0, 7.0],
            [170.0, 12.0],
            [170.0, 0.0],
        ];
        let east = vec![[-180.0, 5.0], [-178.0, 6.0], [-180.0, 7.0], [-180.0, 5.0]];
        let whole = Shape::MultiPolygon(vec![vec![west], vec![east]]);
        assert_eq!(areas(&[ring]), Some(whole));
        // It begins on the meridian and comes back to it.
        let ring = vec![
            [180.0, 9.0],
            [180.0, 5.0],
            [181.0, 6.0],
            [180.0, 7.0],
            [170.0, 8.0],
        ];
        let Some(Shape::MultiPolygon(parts)) = areas(&[ring]) else {
            panic!("two parts");
        };
        let east = vec![[-180.0, 5.0], [-179.0, 6.0], [-180.0, 7.0], [-180.0, 5.0]];
        assert_eq!(parts[1], [east]);
        assert_eq!(areas(&[vec![[1.0, 1.0], [2.0, 2.0]]]), None);
        assert_eq!(areas(&[]), None);
    }
}
