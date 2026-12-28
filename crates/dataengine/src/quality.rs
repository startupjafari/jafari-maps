//! The check every object goes through, from the network, a file or a package.

use crate::definition::{Definition, Kind};
use crate::model::{Object, Shape};
use geocore::Coord;
use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap};
use std::hash::{BuildHasher, RandomState};

pub const MAX_OBJECTS: usize = 500_000;
const MAX_VERTICES: usize = 50_000;
/// Clocks of sources are not exact.
const FUTURE: i64 = 3600;

pub type Dropped = BTreeMap<String, u64>;

pub fn count(dropped: &mut Dropped, why: &str, n: u64) {
    if n > 0 {
        *dropped.entry(why.into()).or_default() += n;
    }
}

/// `[w, s, e, n]` of a geometry with finite coordinates.
pub fn bounds(g: &Shape) -> [f64; 4] {
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    each(g, &mut |p| {
        b = [
            b[0].min(p[0]),
            b[1].min(p[1]),
            b[2].max(p[0]),
            b[3].max(p[1]),
        ]
    });
    b
}

pub fn touches(a: &[f64; 4], b: &[f64; 4]) -> bool {
    a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1]
}

fn each(g: &Shape, f: &mut dyn FnMut(&[f64; 2])) {
    match g {
        Shape::Point(p) => f(p),
        Shape::LineString(l) => l.iter().for_each(f),
        Shape::MultiLineString(l) | Shape::Polygon(l) => l.iter().flatten().for_each(f),
        Shape::MultiPolygon(l) => l.iter().flatten().flatten().for_each(f),
    }
}

/// 1e-7 of a degree, a centimetre: noise in the last digits of a source is
/// not a change of an object.
fn round(p: &mut [f64; 2]) {
    for v in p {
        // Adding zero turns -0 into 0.
        *v = (*v * geocore::coord::SCALE).round() / geocore::coord::SCALE + 0.0;
    }
}

fn clean_line(l: &mut Vec<[f64; 2]>) -> bool {
    l.iter_mut().for_each(round);
    l.dedup();
    l.len() >= 2
}

/// Closes a ring; `false` if it has no area.
fn clean_ring(r: &mut Vec<[f64; 2]>) -> bool {
    r.iter_mut().for_each(round);
    r.dedup();
    if r.first() != r.last() {
        r.push(r[0]);
    }
    if r.len() < 4 {
        return false;
    }
    let o = r[0];
    let area: f64 = r
        .windows(2)
        .map(|w| (w[0][0] - o[0]) * (w[1][1] - o[1]) - (w[1][0] - o[0]) * (w[0][1] - o[1]))
        .sum();
    area.abs() > 1e-13
}

fn clean_polygon(p: &mut Vec<Vec<[f64; 2]>>) -> bool {
    let mut outer = true;
    let mut ok = true;
    // A hole without area is nothing, an outline without area is an error.
    p.retain_mut(|r| {
        let keep = clean_ring(r);
        if std::mem::take(&mut outer) {
            ok = keep;
        }
        keep
    });
    ok && !p.is_empty()
}

fn clean_geometry(g: &mut Shape) -> Result<(), &'static str> {
    let (mut n, mut valid) = (0usize, true);
    each(g, &mut |p| {
        n += 1;
        valid &= (-180.0..=180.0).contains(&p[0]) && (-90.0..=90.0).contains(&p[1]);
    });
    if !valid {
        return Err("bad_coordinates");
    }
    if n > MAX_VERTICES {
        return Err("too_many_vertices");
    }
    let ok = match g {
        Shape::Point(p) => {
            round(p);
            true
        }
        Shape::LineString(l) => clean_line(l),
        Shape::MultiLineString(l) => {
            l.retain_mut(clean_line);
            !l.is_empty()
        }
        Shape::Polygon(p) => clean_polygon(p),
        Shape::MultiPolygon(p) => {
            p.retain_mut(clean_polygon);
            !p.is_empty()
        }
    };
    ok.then_some(()).ok_or("bad_geometry")
}

/// Checks one object and brings its geometry into order; the error is the
/// reason to drop it.
pub fn check(d: &Definition, o: &mut Object, now: i64) -> Result<(), &'static str> {
    let long = |s: &str, max: usize| s.len() > max * 4 || s.chars().count() > max;
    if o.id.is_empty() || o.id.chars().any(char::is_control) {
        return Err("bad_id");
    }
    if long(&o.id, 256)
        || o.names.len() > 16
        || o.names.iter().any(|(k, v)| k.len() > 16 || long(v, 500))
        || o.category.as_ref().is_some_and(|c| long(c, 64))
        || o.props.len() > 64
    {
        return Err("too_long");
    }
    for (k, v) in &o.props {
        match v {
            serde_json::Value::String(s) if long(s, 4000) => return Err("too_long"),
            serde_json::Value::Array(_) | serde_json::Value::Object(_) => return Err("bad_props"),
            _ if long(k, 64) => return Err("too_long"),
            _ => {}
        }
    }
    clean_geometry(&mut o.geometry)?;
    if !touches(&bounds(&o.geometry), &d.bbox) {
        return Err("outside");
    }
    if let Some(t) = o.observed {
        // The time of a forecast is the time it is for.
        let ahead = d.kind != Kind::Forecast && t > now.saturating_add(FUTURE);
        if ahead || !(-(1 << 40)..1 << 40).contains(&t) {
            return Err("bad_time");
        }
    }
    if o.until.is_some_and(|t| !(-(1 << 40)..1 << 40).contains(&t)) {
        return Err("bad_time");
    }
    Ok(())
}

/// Checks everything of one download and removes repeats and what is over.
pub fn filter(
    d: &Definition,
    objects: Vec<Object>,
    now: i64,
    dropped: &mut Dropped,
) -> Vec<Object> {
    let mut out: Vec<Object> = Vec::with_capacity(objects.len());
    let mut ids: HashMap<String, usize> = HashMap::with_capacity(objects.len());
    let mut near = Near::new(d.dedupe_metres.unwrap_or(0.0));
    for mut o in objects {
        let why = match check(d, &mut o, now) {
            Err(why) => why,
            Ok(()) if o.until.is_some_and(|t| t <= now) => "expired",
            Ok(()) => match ids.entry(o.id.clone()) {
                Entry::Occupied(e) => {
                    let old = &mut out[*e.get()];
                    if o.observed > old.observed {
                        *old = o;
                    }
                    "duplicate"
                }
                Entry::Vacant(e) => {
                    if near.seen(&o) {
                        "duplicate"
                    } else {
                        e.insert(out.len());
                        out.push(o);
                        continue;
                    }
                }
            },
        };
        count(dropped, why, 1);
    }
    out
}

/// Points with the same name and category closer than a distance.
struct Near {
    metres: f64,
    hash: RandomState,
    cells: HashMap<(u64, [i32; 3]), Vec<Coord>>,
}

impl Near {
    fn new(metres: f64) -> Self {
        Self {
            metres,
            hash: RandomState::new(),
            cells: HashMap::new(),
        }
    }

    fn seen(&mut self, o: &Object) -> bool {
        let Shape::Point([lon, lat]) = o.geometry else {
            return false;
        };
        // Without a name two sensors on one pole would become one.
        if self.metres <= 0.0 || o.names.values().all(|n| n.trim().is_empty()) {
            return false;
        }
        let names: Vec<_> = o.names.iter().map(|(k, n)| (k, fold(n))).collect();
        let key = self.hash.hash_one((&o.category, names));
        // Cells of space, not of degrees: the same size at every latitude. The
        // radius is below any real one, so near points are never two cells away.
        let (a, b) = (lon.to_radians(), lat.to_radians());
        let size = self.metres.max(0.1);
        let cell = [b.cos() * a.cos(), b.cos() * a.sin(), b.sin()]
            .map(|v| (v * 6_300_000.0 / size).floor() as i32);
        let at = Coord::from_degrees(lon, lat);
        for i in 0..27 {
            let c = [
                cell[0] + i % 3 - 1,
                cell[1] + i / 3 % 3 - 1,
                cell[2] + i / 9 - 1,
            ];
            if let Some(l) = self.cells.get(&(key, c))
                && l.iter()
                    .any(|p| geocore::geodesy::distance(*p, at) <= self.metres)
            {
                return true;
            }
        }
        self.cells.entry((key, cell)).or_default().push(at);
        false
    }
}

/// For comparing texts: case does not matter, in Kazakh neither.
pub fn fold(s: &str) -> String {
    s.trim()
        .chars()
        .flat_map(char::to_lowercase)
        .map(|c| if c == 'ё' { 'е' } else { c })
        .collect()
}

/// Whether a reference source lost so much that somebody has to look.
pub fn fell(d: &Definition, before: u64, after: u64) -> bool {
    d.kind == Kind::Reference && before >= 100 && after * 2 < before
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{definition, point};

    const NOW: i64 = 1_800_000_000;

    fn why(o: Object) -> Option<&'static str> {
        check(&definition("a"), &mut o.clone(), NOW).err()
    }

    fn with(geometry: Shape) -> Object {
        Object {
            geometry,
            ..point("a", 70.0, 45.0)
        }
    }

    #[test]
    fn reasons() {
        assert_eq!(why(point("a", 70.0, 45.0)), None);
        assert_eq!(why(point("", 70.0, 45.0)), Some("bad_id"));
        assert_eq!(why(point("a", f64::NAN, 45.0)), Some("bad_coordinates"));
        assert_eq!(why(point("a", 70.0, 91.0)), Some("bad_coordinates"));
        assert_eq!(why(point("a", 0.0, 0.0)), Some("outside"));
        let mut o = point("a", 70.0, 45.0);
        o.observed = Some(NOW + 3601);
        assert_eq!(why(o.clone()), Some("bad_time"));
        o.observed = Some(NOW + 3599);
        assert_eq!(why(o.clone()), None);
        o.names.insert("ru".into(), "я".repeat(501));
        assert_eq!(why(o), Some("too_long"));
        let line = vec![[70.0, 45.0]; 5];
        assert_eq!(why(with(Shape::LineString(line))), Some("bad_geometry"));
        let long = (0..60_000).map(|i| [70.0 + f64::from(i) * 1e-5, 45.0]);
        assert_eq!(
            why(with(Shape::LineString(long.collect()))),
            Some("too_many_vertices")
        );
        let flat = vec![[70.0, 45.0], [71.0, 45.0], [72.0, 45.0]];
        assert_eq!(why(with(Shape::Polygon(vec![flat]))), Some("bad_geometry"));
        assert_eq!(why(with(Shape::Polygon(vec![]))), Some("bad_geometry"));
        assert_eq!(
            why(with(Shape::Polygon(vec![vec![]]))),
            Some("bad_geometry")
        );
    }

    #[test]
    fn closes_rings_and_forgets_empty_holes() {
        let mut o = with(Shape::Polygon(vec![
            vec![[70.0, 45.0], [71.0, 45.0], [71.0, 46.0]],
            vec![[70.5, 45.1], [70.5, 45.1]],
        ]));
        check(&definition("a"), &mut o, NOW).unwrap();
        let Shape::Polygon(p) = o.geometry else {
            panic!()
        };
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].first(), p[0].last());
    }

    #[test]
    fn repeats() {
        let mut d = definition("a");
        d.dedupe_metres = Some(50.0);
        let named = |id: &str, lat: f64, name: &str| {
            let mut o = point(id, 70.0, lat);
            if !name.is_empty() {
                o.names.insert("kk".into(), name.into());
            }
            o
        };
        let mut newer = named("1", 45.0, "Қазақ");
        newer.observed = Some(5);
        let mut dropped = Dropped::new();
        let out = filter(
            &d,
            vec![
                named("1", 45.0, "Қазақ"),
                named("2", 45.0003, "ҚАЗАҚ"), // 33 m
                named("3", 45.0008, "Қазақ"), // 89 m
                named("4", 45.0, "Другой"),
                named("5", 45.0, ""),
                named("6", 45.0, ""),
                newer,
            ],
            NOW,
            &mut dropped,
        );
        let ids: Vec<_> = out.iter().map(|o| o.id.as_str()).collect();
        assert_eq!(ids, ["1", "3", "4", "5", "6"]);
        assert_eq!(out[0].observed, Some(5));
        assert_eq!(dropped["duplicate"], 2);
    }
}
