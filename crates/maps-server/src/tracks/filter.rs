//! Which points of a device are believed.

use crate::events::area::kilometres;
use serde::Serialize;
use std::collections::BTreeMap;

/// Clocks of devices may be a little fast.
const AHEAD: i64 = 5 * 60_000;
/// Metres per second: more than an aircraft for passengers does.
const FASTEST: f64 = 400.0;
/// Neighbours in time that are compared. After a wrong position the right
/// ones are refused for so long at most.
const BESIDE: i64 = 60_000;
/// Two measurements of a device that stands still may be so far apart.
const NOISE: f64 = 100.0;

/// Where a device was; the time is in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fix {
    pub at: i64,
    pub position: [f64; 2],
    /// Metres per second.
    pub speed: Option<f64>,
    /// Degrees from the north, clockwise.
    pub heading: Option<f64>,
}

impl Fix {
    pub fn valid(&self) -> bool {
        let [lon, lat] = self.position;
        (-180.0..=180.0).contains(&lon)
            && (-90.0..=90.0).contains(&lat)
            && self.speed.is_none_or(|s| s >= 0.0 && s.is_finite())
            && self.heading.is_none_or(|h| (0.0..=360.0).contains(&h))
    }
}

/// Points that were not taken, by reason.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Rejected {
    /// Not a position, a speed or a time.
    pub invalid: u64,
    pub future: u64,
    /// Older than the organization keeps.
    pub too_old: u64,
    /// The device has a point of this moment; the first one stays.
    pub repeated: u64,
    /// Nothing moves like this.
    pub too_fast: u64,
}

/// The times between which known points are needed for `points`.
pub fn around(points: &[Fix]) -> Option<(i64, i64)> {
    let first = points.iter().map(|p| p.at).min()?;
    let last = points.iter().map(|p| p.at).max()?;
    Some((first - BESIDE, last + BESIDE))
}

fn jumps(a: &Fix, b: &Fix) -> bool {
    let ms = a.at.abs_diff(b.at);
    ms <= BESIDE as u64
        && kilometres(a.position, b.position) * 1000.0 > FASTEST * ms as f64 / 1000.0 + NOISE
}

/// The points to store, in the order of time; they may come in any.
pub fn accept(
    mut points: Vec<Fix>,
    known: &BTreeMap<i64, Fix>,
    now: i64,
    oldest: i64,
    rejected: &mut Rejected,
) -> Vec<Fix> {
    points.sort_by_key(|p| p.at);
    let mut out: Vec<Fix> = Vec::with_capacity(points.len());
    for p in points {
        let last = out.last();
        if !p.valid() {
            rejected.invalid += 1;
        } else if p.at > now + AHEAD {
            rejected.future += 1;
        } else if p.at < oldest {
            rejected.too_old += 1;
        } else if known.contains_key(&p.at) || last.is_some_and(|l| l.at == p.at) {
            rejected.repeated += 1;
        } else {
            let before = known.range(..p.at).next_back().map(|k| k.1);
            let before = [before, last].into_iter().flatten().max_by_key(|k| k.at);
            let after = known.range(p.at..).next().map(|k| k.1);
            let mut beside = before.into_iter().chain(after);
            if p.speed.is_some_and(|s| s > FASTEST) || beside.any(|k| jumps(k, &p)) {
                rejected.too_fast += 1;
            } else {
                out.push(p);
            }
        }
    }
    out
}

/// The track in pieces: where nothing was heard for longer than `gap`
/// milliseconds, nothing is known about the way in between.
pub fn segments(points: &[Fix], gap: i64) -> Vec<&[Fix]> {
    points.chunk_by(|a, b| b.at - a.at <= gap).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_798_000_000_000;

    fn fix(at: i64, lon: f64) -> Fix {
        Fix {
            at: NOW + at,
            position: [lon, 43.0],
            speed: None,
            heading: None,
        }
    }

    fn take(points: Vec<Fix>, known: &[Fix]) -> (Vec<i64>, Rejected) {
        let known = known.iter().map(|k| (k.at, *k)).collect();
        let mut r = Rejected::default();
        let out = accept(points, &known, NOW, NOW - 86_400_000, &mut r);
        (out.iter().map(|p| p.at - NOW).collect(), r)
    }

    #[test]
    fn order_repeats_and_times() {
        let (out, r) = take(
            vec![
                fix(-1000, 76.0),
                fix(-3000, 76.0),
                fix(-1000, 76.1),
                fix(-2000, 76.0),
                fix(AHEAD, 76.0),
                fix(AHEAD + 1, 76.0),
                fix(-86_400_001, 76.0),
            ],
            &[fix(-2000, 76.0)],
        );
        assert_eq!(out, [-3000, -1000, AHEAD]);
        let expected = Rejected {
            future: 1,
            too_old: 1,
            repeated: 2,
            ..Rejected::default()
        };
        assert_eq!(r, expected);
    }

    #[test]
    fn what_cannot_be() {
        let mut fast = fix(-5000, 76.0);
        fast.speed = Some(401.0);
        let mut nan = fix(-4000, f64::NAN);
        let (out, r) = take(vec![fast, nan, fix(-3000, 181.0)], &[]);
        assert_eq!((out.len(), r.too_fast, r.invalid), (0, 1, 2));
        nan.position = [76.0, 43.0];
        nan.heading = Some(360.5);
        assert!(!nan.valid());

        // 0.01° are 813 m: too far for one second, not for two.
        let (out, r) = take(vec![fix(-2000, 76.0), fix(-1000, 76.01)], &[]);
        assert_eq!((out, r.too_fast), (vec![-2000], 1));
        let (out, _) = take(vec![fix(-2000, 76.0), fix(0, 76.01)], &[]);
        assert_eq!(out.len(), 2);
        // Late points are compared with those on both sides.
        let known = [fix(-10_000, 76.0), fix(-8000, 76.0)];
        assert_eq!(take(vec![fix(-9000, 77.0)], &known).1.too_fast, 1);
        assert_eq!(take(vec![fix(-9000, 76.0001)], &known).0.len(), 1);
        // A wrong position does not shut a device out for ever.
        assert_eq!(take(vec![fix(52_001, 99.0)], &known).0.len(), 1);
        // Noise of a device that stands still.
        let (out, _) = take(vec![fix(-100, 76.0), fix(-90, 76.001)], &[]);
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn gaps_part_a_track() {
        let all = [fix(0, 1.0), fix(10, 1.0), fix(100, 1.0)];
        let lens = |gap| -> Vec<usize> { segments(&all, gap).iter().map(|s| s.len()).collect() };
        assert_eq!(lens(10), [2, 1]);
        assert_eq!(lens(100), [3]);
        assert!(segments(&[], 1).is_empty());
    }
}
