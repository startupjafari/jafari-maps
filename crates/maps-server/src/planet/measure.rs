//! Measures on a sphere: lines, areas, profiles and craters. Lines are arcs
//! of great circles between the points.

use super::Grids;
use crate::terrain::{Elevation, summary};
use geocore::Body;
use routing::Cancel;
use serde_json::{Value, json};
use std::f64::consts::TAU;

pub type Point = [f64; 2];

pub fn length(body: &Body, line: &[Point]) -> f64 {
    let pairs = line.windows(2);
    pairs.map(|w| distance(body, w[0], w[1])).sum()
}

fn distance(body: &Body, a: Point, b: Point) -> f64 {
    body.distance((a[0], a[1]), (b[0], b[1]))
}

fn unit([lon, lat]: Point) -> [f64; 3] {
    let ((sl, cl), (sp, cp)) = (lon.to_radians().sin_cos(), lat.to_radians().sin_cos());
    [cp * cl, cp * sl, sp]
}

fn place([x, y, z]: [f64; 3]) -> Point {
    [y.atan2(x).to_degrees(), z.atan2(x.hypot(y)).to_degrees()]
}

/// `t` of the way along the great circle. Between opposite points every way is
/// as short: any of them will do.
fn between(a: Point, b: Point, t: f64) -> Point {
    let (p, q) = (unit(a), unit(b));
    let dot: f64 = (0..3).map(|i| p[i] * q[i]).sum();
    let angle = dot.clamp(-1.0, 1.0).acos();
    let sin = angle.sin();
    if sin < 1e-9 {
        return if t < 0.5 { a } else { b };
    }
    let (k, l) = (((1.0 - t) * angle).sin() / sin, (t * angle).sin() / sin);
    place([0, 1, 2].map(|i| p[i] * k + q[i] * l))
}

/// The point at an angle from `from` in a direction, both in radians.
fn towards(from: Point, bearing: f64, angle: f64) -> Point {
    let ((sp, cp), (sa, ca)) = (from[1].to_radians().sin_cos(), angle.sin_cos());
    let lat = (sp * ca + cp * sa * bearing.cos()).clamp(-1.0, 1.0).asin();
    let east = (bearing.sin() * sa * cp).atan2(ca - sp * lat.sin());
    let lon = from[0] + east.to_degrees();
    [(lon + 180.0).rem_euclid(360.0) - 180.0, lat.to_degrees()]
}

/// Heights that are read for one line.
const SAMPLES: usize = 4000;
/// Not closer, metres: the finest grids are of about that.
const CLOSEST: f64 = 5.0;

pub struct Profile {
    pub length: f64,
    /// `None`: no height is known on the whole line.
    pub heights: Option<Elevation>,
    /// The largest distance between the samples behind it, metres.
    pub resolution: Option<f64>,
}

pub fn profile(
    grids: &Grids,
    body: &Body,
    line: &[Point],
    cancel: &Cancel,
) -> geoformat::Result<Profile> {
    let length = length(body, line);
    let n = ((length / CLOSEST).ceil() as usize + 1).clamp(2, SAMPLES);
    let step = length / (n - 1) as f64;
    let mut heights = Vec::with_capacity(n);
    let mut resolution = None;
    let (mut part, mut start) = (0, 0.0);
    let mut long = line.get(1).map_or(0.0, |b| distance(body, line[0], *b));
    for i in 0..n {
        let d = step * i as f64;
        while part + 2 < line.len() && start + long < d {
            start += long;
            part += 1;
            long = distance(body, line[part], line[part + 1]);
        }
        let p = match line.get(part + 1) {
            Some(b) if long > 0.0 => between(line[part], *b, ((d - start) / long).min(1.0)),
            _ => line[part],
        };
        if cancel.is_cancelled() {
            break;
        }
        let h = grids.at(p, step, false)?;
        heights.push(h.map(|h| h.0));
        resolution = h
            .map(|h| h.1)
            .into_iter()
            .chain(resolution)
            .reduce(f64::max);
    }
    Ok(Profile {
        length,
        heights: summary(&heights, step),
        resolution,
    })
}

/// Directions from the middle in which the rim is looked for.
const RAYS: usize = 72;
/// Steps along each.
const STEPS: usize = 48;
/// Where the rim may be, in radii: a point set by hand is rarely on the crest.
const RIM: [f64; 2] = [0.8, 1.2];
/// The floor is looked for this near to the middle, in radii.
const FLOOR: f64 = 0.6;
/// A smaller crater, in samples across, is smoothed away by the grid.
const LEAST_ACROSS: f64 = 8.0;

#[derive(Debug, PartialEq)]
pub struct Crater {
    pub diameter: f64,
    /// Rim and floor; `None`: heights are not known, or too coarse.
    pub found: Option<Found>,
    pub resolution: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    pub rim: f64,
    pub floor: f64,
    pub uncertainty: f64,
}

/// The height below which `part` of the sorted ones are.
fn quantile(sorted: &[f64], part: f64) -> f64 {
    let at = part * (sorted.len() - 1) as f64;
    let (i, f) = (at as usize, at.fract());
    let next = sorted[(i + 1).min(sorted.len() - 1)];
    sorted[i] + (next - sorted[i]) * f
}

/// A crater by its middle and a point on its rim. The rim is the median of the
/// highest places on [`RAYS`] radii between 0.8 and 1.2 of the radius; the
/// floor is the median of the lowest tenth of the heights within 0.6 of it, so
/// that neither a central peak nor one small pit decides. How uneven both are,
/// half of the distance between their quartiles, makes the uncertainty,
/// together with what the grid may hide.
pub fn crater(
    grids: &Grids,
    body: &Body,
    middle: Point,
    rim: Point,
    cancel: &Cancel,
) -> geoformat::Result<Crater> {
    let radius = distance(body, middle, rim);
    let step = radius * RIM[1] / STEPS as f64;
    let angle = |part: f64| radius * part / body.radius;
    let mut resolution = None::<f64>;
    let mut inside = Vec::new();
    let mut crest = Vec::with_capacity(RAYS);
    for ray in 0..RAYS {
        let bearing = ray as f64 / RAYS as f64 * TAU;
        let mut highest = None::<f64>;
        for i in 0..=STEPS {
            let part = i as f64 / STEPS as f64 * RIM[1];
            if FLOOR < part && part < RIM[0] {
                continue;
            }
            if cancel.is_cancelled() {
                break;
            }
            let p = towards(middle, bearing, angle(part));
            let Some((h, grid)) = grids.at(p, step, false)? else {
                continue;
            };
            resolution = Some(resolution.map_or(grid, |r| r.max(grid)));
            if part <= FLOOR {
                // A ring has more ground the wider it is.
                inside.push((h, part));
            } else {
                highest = Some(highest.map_or(h, |x| x.max(h)));
            }
        }
        crest.extend(highest);
    }
    let across = resolution.map_or(0.0, |r| 2.0 * radius / r);
    let known = crest.len() * 4 >= RAYS * 3 && inside.len() * 4 >= RAYS * STEPS;
    let found = (known && across >= LEAST_ACROSS).then(|| {
        crest.sort_by(f64::total_cmp);
        inside.sort_by(|a, b| a.0.total_cmp(&b.0));
        let ground: f64 = inside.iter().map(|x| x.1).sum();
        let mut lowest = Vec::new();
        let mut sum = 0.0;
        for (h, part) in &inside {
            sum += part;
            lowest.push(*h);
            if sum >= ground / 10.0 {
                break;
            }
        }
        let half = |v: &[f64]| (quantile(v, 0.75) - quantile(v, 0.25)) / 2.0;
        let (rim, floor) = (quantile(&crest, 0.5), quantile(&lowest, 0.5));
        // A crest between two samples is missed by about the slope of the
        // wall over half a step; the wall is some fifth of the diameter wide.
        let hidden = (rim - floor).max(0.0) / (0.2 * across) / 2.0;
        let sum = half(&crest).powi(2) + half(&lowest).powi(2) + hidden.powi(2);
        Found {
            rim,
            floor,
            uncertainty: sum.sqrt(),
        }
    });
    Ok(Crater {
        diameter: 2.0 * radius,
        found,
        resolution,
    })
}

impl Crater {
    pub fn answer(&self) -> Value {
        let whole = |v: f64| v.round();
        let f = self.found;
        json!({
            "diameter_m": whole(self.diameter),
            "rim_m": f.map(|f| whole(f.rim)),
            "floor_m": f.map(|f| whole(f.floor)),
            "depth_m": f.map(|f| whole(f.rim) - whole(f.floor)),
            "uncertainty_m": f.map(|f| f.uncertainty.ceil()),
            "resolution_m": self.resolution.map(whole),
            "method": method(self),
        })
    }
}

fn method(c: &Crater) -> Value {
    if c.found.is_none() {
        return match c.resolution {
            Some(_) => json!({
                "kk": "Шұңқыр биіктіктер торы үшін тым кішкентай немесе деректер толық емес: тереңдігі есептелмеді.",
                "ru": "Кратер слишком мал для сетки высот или данные неполны: глубина не посчитана.",
                "en": "The crater is too small for the grid of heights, or the data are incomplete: no depth is given.",
            }),
            None => json!({
                "kk": "Мұнда биіктік деректері жоқ.",
                "ru": "Здесь нет данных о высотах.",
                "en": "There are no heights here.",
            }),
        };
    }
    json!({
        "kk": "Жиек — 72 радиустағы ең биік нүктелердің медианасы (радиустың 0,8–1,2 бөлігінде); түбі — радиустың 0,6 бөлігіндегі ең төмен ондық бөліктің медианасы. Қателік — жиек пен түбінің біркелкі еместігі және тор қадамы.",
        "ru": "Вал — медиана самых высоких точек на 72 радиусах (от 0,8 до 1,2 радиуса); дно — медиана самой низкой десятой части площади внутри 0,6 радиуса. Погрешность — неровность вала и дна и шаг сетки высот.",
        "en": "The rim is the median of the highest points on 72 radii (0.8 to 1.2 of the radius); the floor is the median of the lowest tenth of the ground within 0.6 of it. The uncertainty is how uneven both are, with the step of the grid.",
    })
}
