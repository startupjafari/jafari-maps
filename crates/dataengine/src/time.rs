//! Moments as sources write them, in seconds since 1970.
//!
//! Patterns are kept in definitions of sources, so what they accept is a
//! promise: the directives of `strftime`, where an offset may be written with
//! a colon or without. `%#z` also takes `Z` and hours alone, `%Z` skips the
//! name of a zone, and what has no offset is UTC.

use jiff::Timestamp;
use jiff::fmt::strtime::BrokenDownTime;
use jiff::fmt::{rfc2822 as mail, temporal};
use jiff::tz::TimeZone;

/// ISO 8601 as it is met in the wild: a space for `T`, no zone, only a day.
pub(crate) fn iso(s: &str) -> Option<i64> {
    static PARSER: temporal::DateTimeParser = temporal::DateTimeParser::new();
    // A name of a zone in brackets is an extension that nobody asked for.
    if s.contains('[') {
        return None;
    }
    if let Ok(t) = PARSER.parse_timestamp(s) {
        return Some(whole(t));
    }
    [
        "%Y-%m-%dT%H:%M:%S%.f%#z",
        "%Y-%m-%dT%H:%M%#z",
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%dT%H:%M",
        "%Y-%m-%d %H:%M:%S%.f%#z",
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%d %H:%M",
        "%Y-%m-%d",
        "%Y-%m-%dZ",
    ]
    .iter()
    .find_map(|p| pattern(s, p))
}

/// Dates of mail, of HTTP and of RSS.
pub(crate) fn rfc2822(s: &str) -> Option<i64> {
    static PARSER: mail::DateTimeParser = mail::DateTimeParser::new();
    PARSER.parse_timestamp(s).ok().map(whole)
}

pub(crate) fn pattern(s: &str, pattern: &str) -> Option<i64> {
    if pattern == "%+" {
        return iso(s);
    }
    let mut p = pattern.to_owned();
    for (short, long) in [
        ("%c", "%a %b %e %H:%M:%S %Y"),
        ("%x", "%D"),
        ("%X", "%T"),
        ("%r", "%I:%M:%S %p"),
        ("%v", "%e-%b-%Y"),
    ] {
        p = p.replace(short, long);
    }
    let (s, p) = without_zone_names(s, p);
    let offsets: &[&str] = if p.contains("%#z") {
        &["%z", "%:z", "%:::z", "Z", "z"]
    } else if p.contains("%z") || p.contains(":z") {
        &["%z", "%:z"]
    } else {
        &[""]
    };
    offsets.iter().find_map(|o| {
        let p = ["%#z", "%::z", "%:z"]
            .iter()
            .fold(p.clone(), |p, z| p.replace(z, "%z"))
            .replace("%z", o);
        seconds(&BrokenDownTime::parse(p, &s).ok()?)
    })
}

/// `%Z` and the word in its place are dropped together.
fn without_zone_names(s: &str, p: String) -> (String, String) {
    let (words, parts): (Vec<_>, Vec<_>) = (
        s.split_whitespace().collect(),
        p.split_whitespace().collect(),
    );
    if !parts.contains(&"%Z") || words.len() != parts.len() {
        return (s.to_owned(), p);
    }
    let kept = words.iter().zip(&parts).filter(|(_, p)| **p != "%Z");
    let (words, parts): (Vec<&str>, Vec<&str>) = kept.unzip();
    (words.join(" "), parts.join(" "))
}

/// The second that has begun, before 1970 too.
fn whole(t: Timestamp) -> i64 {
    t.as_nanosecond().div_euclid(1_000_000_000) as i64
}

fn seconds(t: &BrokenDownTime) -> Option<i64> {
    if let Ok(t) = t.to_timestamp() {
        return Some(whole(t));
    }
    let at = t
        .to_datetime()
        .or_else(|_| t.to_date().map(|d| d.at(0, 0, 0, 0)));
    TimeZone::UTC.to_timestamp(at.ok()?).ok().map(whole)
}

/// The beginning of a day written like 2026-12-24 and in no other way.
pub(crate) fn day(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    let shape = b.len() == 10
        && b.iter().enumerate().all(|(i, b)| match i {
            4 | 7 => *b == b'-',
            _ => b.is_ascii_digit(),
        });
    if !shape { None } else { pattern(s, "%Y-%m-%d") }
}

/// The day of a moment, 2026-12-24.
pub fn date(t: i64) -> String {
    let day = utc(t).map(|t| t.strftime("%Y-%m-%d").to_string());
    day.unwrap_or_default()
}

/// Seconds since 1970 as a date and time in UTC, unless that is out of all bounds.
pub(crate) fn utc(t: i64) -> Option<jiff::civil::DateTime> {
    let t = Timestamp::from_second(t).ok()?;
    Some(jiff::tz::Offset::UTC.to_datetime(t))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-04 10:20:30 UTC.
    const AT: i64 = 1_796_379_630;

    #[test]
    fn patterns_that_definitions_may_hold() {
        for (s, p) in [
            ("2026-12-04 10:20:30", "%Y-%m-%d %H:%M:%S"),
            ("04.12.2026 15:20:30 +0500", "%d.%m.%Y %H:%M:%S %z"),
            ("04.12.2026 15:20:30 +05:00", "%d.%m.%Y %H:%M:%S %z"),
            ("04.12.2026 15:20:30+0500", "%d.%m.%Y %H:%M:%S%:z"),
            ("4.12.2026 10:20:30Z", "%d.%m.%Y %H:%M:%S%#z"),
            ("4.12.2026 15:20:30+05", "%d.%m.%Y %H:%M:%S%#z"),
            ("Fri Dec  4 10:20:30 2026", "%c"),
            ("Fri Dec 04 15:20:30 +0500 2026", "%a %b %d %H:%M:%S %z %Y"),
            ("Fri Dec 04 10:20:30 UTC 2026", "%a %b %d %H:%M:%S %Z %Y"),
            ("December 4, 2026 10:20:30 AM", "%B %d, %Y %I:%M:%S %p"),
            ("20261204102030", "%Y%m%d%H%M%S"),
            ("2026-12-04T10:20:30.123456", "%Y-%m-%dT%H:%M:%S%.f"),
            ("1796379630", "%s"),
            ("2026-12-04T10:20:30Z", "%+"),
            ("12/04/26 10:20:30", "%D %T"),
        ] {
            assert_eq!(pattern(s, p), Some(AT), "{s} by {p}");
        }
        assert_eq!(pattern("04.12.2026", "%d.%m.%Y"), Some(AT - 37_230));
        // Old records keep their second: a catalogue of earthquakes would
        // look changed as a whole otherwise.
        assert_eq!(iso("1969-12-31T23:59:58.500Z"), Some(-2));
        assert_eq!(
            pattern("1969-12-31 23:59:58.5", "%Y-%m-%d %H:%M:%S%.f"),
            Some(-2)
        );
        for (s, p) in [
            ("31.02.2026", "%d.%m.%Y"),
            ("04.12.2026 tail", "%d.%m.%Y"),
            ("", "%Y"),
            ("2026", ""),
            ("10:20", "%H:%M"),
            ("2026-12-04", "%"),
            ("2026-12-04", "%Y-%m-%d %z"),
            ("Mon Dec 04 2026", "%a %b %d %Y"),
        ] {
            assert_eq!(pattern(s, p), None, "{s} by {p}");
        }
    }

    #[test]
    fn known_forms() {
        for s in [
            "2026-12-04T10:20:30Z",
            "2026-12-04t10:20:30z",
            "2026-12-04T15:20:30+05:00",
            "2026-12-04T15:20:30.9+0500",
            "2026-12-04 15:20:30+05",
            "2026-12-04 10:20:30",
            "2026-12-04T10:20:30.5",
        ] {
            assert_eq!(iso(s), Some(AT), "{s}");
        }
        assert_eq!(iso("2026-12-04T15:20+05:00"), Some(AT - 30));
        assert_eq!(iso("2026-12-04T10:20"), Some(AT - 30));
        assert_eq!(iso("2026-12-04"), Some(AT - 37_230));
        assert_eq!(iso("2026-12-04Z"), Some(AT - 37_230));
        for s in [
            "",
            "2026",
            "10:20",
            "2026-13-01",
            "2026-12-04T15:20+05:00[Asia/Almaty]",
        ] {
            assert_eq!(iso(s), None, "{s}");
        }
        for s in [
            "Fri, 04 Dec 2026 10:20:30 GMT",
            "Fri, 4 Dec 2026 15:20:30 +0500",
            "4 Dec 2026 10:20:30 +0000",
        ] {
            assert_eq!(rfc2822(s), Some(AT), "{s}");
        }
    }
}
