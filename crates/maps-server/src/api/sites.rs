//! What is within walking distance of every inhabited cell of a town: people,
//! and objects of the map by groups. What a place for a shop or a school is
//! chosen by; the choice itself and its weights are not made here.

use super::analytics::{counting, counts_people, people};
use super::catalog::{MAX_CATEGORIES, Maps, WANTED, maps, word};
use super::geo::corrupted;
use crate::App;
use crate::analytics::{Bounds, Frame, sound};
use crate::auth::{Ip, Principal};
use crate::catalog::table::LAYERS;
use crate::error::{ApiError, ApiResult, Body};
use axum::extract::State;
use axum::http::StatusCode;
use axum::{Extension, Json};
use geocore::Coord;
use hexgrid::Cell;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::ops::RangeInclusive;
use std::sync::Arc;

const MAX_GROUPS: usize = 6;
const RADIUS: RangeInclusive<f64> = 200.0..=3000.0;
/// The largest side of a window, degrees of latitude: a town, not a country.
const MAX_SIDE: f64 = 0.8;
/// Cells of 0.1 km²; a larger window has larger ones.
const RESOLUTION: u8 = 9;
/// Metres in a degree of a great circle.
const DEGREE: f64 = 111_195.0;
/// Pairs of a cell and something near it that cost as much as one heavy
/// request.
const WORK: f64 = 1e7;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Layer {
    id: String,
    #[serde(default)]
    categories: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Group {
    id: String,
    layers: Vec<Layer>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    dataset: Option<String>,
    bbox: Bounds,
    /// Metres in a straight line.
    radius: f64,
    groups: Vec<Group>,
}

impl Request {
    fn check(&self) -> ApiResult<()> {
        let bad = |what: &str| Err(ApiError::bad_request(what));
        let [w, s, e, n] = self.bbox;
        if !sound(self.bbox) {
            return bad("bbox is [west, south, east, north]");
        }
        let wide = if e < w { e + 360.0 - w } else { e - w };
        let squeezed = wide * ((s + n) / 2.0).to_radians().cos();
        if n - s > MAX_SIDE || squeezed > MAX_SIDE {
            return bad("bbox is larger than a town");
        }
        if !RADIUS.contains(&self.radius) {
            return bad("radius is 200 to 3000 metres");
        }
        let ids: HashSet<&str> = self.groups.iter().map(|g| &*g.id).collect();
        let known = |l: &Layer| {
            LAYERS.iter().any(|b| b.id == l.id)
                && l.categories.len() <= MAX_CATEGORIES
                && l.categories.iter().all(|c| word(c))
        };
        let ok = |g: &Group| {
            word(&g.id)
                && (1..=LAYERS.len()).contains(&g.layers.len())
                && g.layers.iter().all(known)
        };
        if !(1..=MAX_GROUPS).contains(&self.groups.len())
            || ids.len() != self.groups.len()
            || !self.groups.iter().all(ok)
        {
            return bad("groups is 1 to 6 different {id, layers} of layers of the map");
        }
        Ok(())
    }
}

/// Points of a town on a plane, in squares as wide as the radius: what is near
/// a place is in nine of them.
struct Near<T> {
    radius: f64,
    squares: HashMap<(i32, i32), Vec<Placed<T>>>,
}

type Placed<T> = ([f64; 2], T);

impl<T: Copy> Near<T> {
    fn new(radius: f64, all: impl Iterator<Item = ([f64; 2], T)>) -> Self {
        let mut squares: HashMap<_, Vec<_>> = HashMap::new();
        for (at, what) in all {
            let key = Self::square(at, radius);
            squares.entry(key).or_default().push((at, what));
        }
        Self { radius, squares }
    }

    fn square([x, y]: [f64; 2], radius: f64) -> (i32, i32) {
        ((x / radius).floor() as i32, (y / radius).floor() as i32)
    }

    /// Everything not farther than the radius with its distance; returns how
    /// much was looked at.
    fn each(&self, at: [f64; 2], mut f: impl FnMut(f64, T)) -> usize {
        let (x, y) = Self::square(at, self.radius);
        let mut looked = 0;
        for key in (x - 1..=x + 1).flat_map(|x| (y - 1..=y + 1).map(move |y| (x, y))) {
            let square = self.squares.get(&key).map_or(&[][..], |s| s);
            looked += square.len();
            for (p, what) in square {
                let d = (p[0] - at[0]).hypot(p[1] - at[1]);
                if d <= self.radius {
                    f(d, *what);
                }
            }
        }
        looked
    }
}

/// Metres from the middle of the window. A town is flat enough: at its edge the
/// error is below 1 %.
fn plane([w, s, e, n]: Bounds) -> impl Fn(Coord) -> [f64; 2] {
    let turn = if e < w { 360.0 } else { 0.0 };
    let (lon, lat) = ((w + e + turn) / 2.0, (s + n) / 2.0);
    let squeeze = lat.to_radians().cos();
    move |c| {
        let dx = (c.lon_deg() - lon + 540.0).rem_euclid(360.0) - 180.0;
        [dx * squeeze * DEGREE, (c.lat_deg() - lat) * DEGREE]
    }
}

/// The window and the radius around it.
fn grown([w, s, e, n]: Bounds, radius: f64) -> Bounds {
    let up = radius / DEGREE;
    let aside = up / s.abs().max(n.abs()).to_radians().cos().max(0.01);
    let turned = |x: f64| (x + 540.0).rem_euclid(360.0) - 180.0;
    [
        turned(w - aside),
        (s - up).max(-90.0),
        turned(e + aside),
        (n + up).min(90.0),
    ]
}

/// Places of the objects of a group, each once.
fn objects(maps: &Maps, group: &Group, frame: &Frame) -> ApiResult<Vec<Coord>> {
    let ready: Vec<_> = maps.ready().collect();
    let names: Vec<_> = ready.iter().map(|_| None).collect();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for l in &group.layers {
        let parts = maps.parts(&ready, &names, &l.id, None);
        for (d, part) in parts.iter().enumerate() {
            let c = part.index.columns();
            let c = c.map_err(|e| corrupted(ready[d].0, "layer index", e))?;
            for n in 0..frame.boxes.len() {
                part.each(&c, &l.categories, frame.grown(n), |i, _, at| {
                    if seen.insert((d, i)) {
                        out.push(at.to_coord());
                    }
                });
            }
        }
    }
    Ok(out)
}

pub async fn sites(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Body(r): Body<Request>,
) -> ApiResult<Json<Value>> {
    r.check()?;
    let toll = app.toll(&p, ip.0);
    let shared = app.clone();
    let work = move |cancel: &routing::Cancel| {
        let app = &*shared;
        let shown = app.shown(&p)?;
        let around = grown(r.bbox, r.radius);
        let known = counting(
            shown.sources.iter().filter(|s| counts_people(s)).collect(),
            around,
        );
        if known.is_empty() {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "no_population_data",
                "no source of population is installed",
            ));
        }
        toll.open(app)?;
        let maps = maps(app, r.dataset.as_deref(), Some(around))?;
        // Half of the shops would be half of the truth, and a server that has
        // just started does not know its maps yet.
        if maps.wait(app, WANTED) > 0 || app.catalog.all().is_empty() {
            return Err(ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "preparing",
                "the layers of the map are not ready",
            )
            .retry(3));
        }

        let people = people(app, &known, Some(&toll))?;
        let mut reader = people.reader();
        let failed = |e: dataengine::Error| ApiError::internal(e);
        let mut resolution = RESOLUTION;
        let cells = loop {
            let frame = Frame::new(around, resolution);
            match reader.cells(&frame, resolution).map_err(failed)? {
                Some(c) => break c,
                None => resolution -= 1,
            }
        };
        let flat = plane(r.bbox);
        let mut lived: Vec<(Cell, [f64; 2], f64)> = Vec::with_capacity(cells.len());
        let mut estimated = people.guessed(resolution);
        for c in cells {
            let (n, share) = reader.of(c).map_err(failed)?;
            estimated |= share;
            lived.push((c, flat(c.center()), n));
        }
        toll.pay_objects(app, reader.read / 20);
        let near_people = Near::new(r.radius, lived.iter().map(|(_, at, n)| (*at, *n)));

        let [w, s, e, n] = r.bbox;
        let inside = |c: Coord| {
            let lon = c.lon_deg();
            let across = if e < w {
                lon >= w || lon <= e
            } else {
                w <= lon && lon <= e
            };
            across && (s..=n).contains(&c.lat_deg())
        };
        let frame = Frame::new(around, resolution);
        let mut groups = Vec::with_capacity(r.groups.len());
        let mut totals = Map::new();
        for g in &r.groups {
            let all = objects(&maps, g, &frame)?;
            let total = all.iter().filter(|c| inside(**c)).count();
            totals.insert(g.id.clone(), json!(total));
            let points = all.iter().map(|c| (flat(*c), ()));
            groups.push(Near::new(r.radius, points));
        }

        let here: Vec<_> = lived.iter().filter(|l| inside(l.0.center())).collect();
        let mut looked = 0;
        let mut living = Vec::with_capacity(here.len());
        let mut counts = vec![Vec::with_capacity(here.len()); groups.len()];
        let mut nearest = Vec::with_capacity(here.len());
        for (i, (_, at, _)) in here.iter().enumerate() {
            if i % 256 == 0 && cancel.is_cancelled() {
                return Err(ApiError::internal("nobody waits for the cells"));
            }
            let mut sum = 0.0;
            looked += near_people.each(*at, |_, n| sum += n);
            living.push(sum.round() as u64);
            for (k, (g, out)) in groups.iter().zip(&mut counts).enumerate() {
                let (mut n, mut least) = (0u32, f64::INFINITY);
                looked += g.each(*at, |d, ()| {
                    n += 1;
                    least = least.min(d);
                });
                out.push(n);
                if k == 0 {
                    nearest.push((n > 0).then_some(least.round() as u32));
                }
            }
        }
        toll.pay(app, looked as f64 / WORK);
        let total: f64 = here.iter().map(|h| h.2).sum();
        let centre = |c: &Cell| {
            let at = c.center();
            let short = |v: f64| (v * 1e5).round() / 1e5;
            [short(at.lon_deg()), short(at.lat_deg())]
        };
        let ids = r.groups.iter().map(|g| g.id.clone());
        let counts: Map<String, Value> = ids.zip(counts.into_iter().map(|c| json!(c))).collect();
        let idle = |s: &&&Arc<_>| -> bool { !people.idle.contains(&id_of(s)) };
        let sources: Vec<String> = known.iter().filter(idle).map(|s| id_of(s)).collect();
        Ok(Json(json!({
            "resolution": resolution,
            "radius": r.radius,
            "cells": here.iter().map(|h| h.0.to_string()).collect::<Vec<_>>(),
            "centres": here.iter().map(|h| centre(&h.0)).collect::<Vec<_>>(),
            "own": here.iter().map(|h| h.2.round() as u64).collect::<Vec<_>>(),
            "people": living,
            "counts": counts,
            "nearest": nearest,
            "totals": totals,
            "population": total.round() as u64,
            "estimated": estimated,
            "sources": sources,
        })))
    };
    app.source_pool.run_with(work).await?
}

fn id_of(s: &Arc<dataengine::SourceState>) -> String {
    s.definition.id.clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_near_is_what_is_near() {
        let points: Vec<[f64; 2]> = (0..2000)
            .map(|i| {
                [
                    f64::from(i * 7919 % 5000) - 2500.0,
                    f64::from(i * 104_729 % 5000) - 2500.0,
                ]
            })
            .collect();
        for radius in [200.0, 700.0] {
            let near = Near::new(radius, points.iter().map(|p| (*p, ())));
            for at in &points[..50] {
                let mut n = 0;
                near.each(*at, |_, ()| n += 1);
                let far = |p: &&[f64; 2]| (p[0] - at[0]).hypot(p[1] - at[1]) <= radius;
                assert_eq!(n, points.iter().filter(far).count());
            }
        }
    }

    #[test]
    fn a_plane_goes_over_the_180th_meridian() {
        let flat = plane([179.9, -17.0, -179.9, -16.8]);
        let at = |lon, lat| flat(Coord::from_degrees(lon, lat));
        let [a, b] = [at(179.95, -16.9), at(-179.95, -16.9)];
        assert!((b[0] - a[0] - 0.1 * DEGREE * 16.9f64.to_radians().cos()).abs() < 1.0);
        assert!(a[1].abs() < 0.1);
        let [w, _, e, _] = grown([179.99, -17.0, -179.99, -16.9], 3000.0);
        assert!(w > 179.9 && e < -179.9);
        assert!(w < 179.99 && e > -179.99);
    }
}
