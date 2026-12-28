//! Objects of the map around a point, along a way or inside an area, with
//! what the map knows about each: opening hours, cuisine, size. "The nearest
//! pharmacy", "fuel on the way", "how many schools are in this district".

use super::catalog::{MAX_CATEGORIES, MAX_LAYERS, Maps, WANTED, maps, matching, word, words};
use super::geo::{self, corrupted, indexed};
use crate::App;
use crate::analytics::{Bounds, sound};
use crate::auth::{Ip, Principal};
use crate::catalog::LANGS;
use crate::catalog::index::{LayerIndex, WorldBox, intersects, world_box};
use crate::catalog::table::LAYERS;
use crate::data::Dataset;
use crate::error::{ApiError, ApiResult, Body};
use crate::features::{format_id, parse_id};
use axum::extract::State;
use axum::http::StatusCode;
use axum::{Extension, Json};
use geocore::mercator::WorldPoint;
use geocore::{BBox, Coord, FeatureId, Geometry, geodesy};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

const MAX_LIMIT: usize = 100;
/// Metres around a point, and to the sides of a way.
const MAX_RADIUS: f64 = 100_000.0;
const MAX_ASIDE: f64 = 5_000.0;
/// Metres to what an object has to be near.
const MAX_BESIDE: f64 = 5_000.0;
const MAX_LINE: usize = 5000;
const MAX_RING: usize = 1000;
/// Points of a way whose surroundings are looked through together.
const CHUNK: usize = 64;
/// Pairs of an object and something it may be near.
const MAX_PAIRS: usize = 40_000_000;
/// The largest objects whose shapes are read for their size.
const SHAPE_ZOOM: u32 = 14;
/// Metres in a degree of a great circle.
const DEGREE: f64 = 111_195.0;
/// What a card of an object is worth telling here.
const TOLD: &[&str] = &[
    "kind",
    "opening_hours",
    "cuisine",
    "brand",
    "operator",
    "phone",
    "contact:phone",
    "website",
    "contact:website",
    "ele",
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Layer {
    id: String,
    #[serde(default)]
    categories: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Beside {
    layers: Vec<Layer>,
    radius: f64,
}

/// An object with a border: a district, a town, a region.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Unit {
    id: String,
    at: [f64; 2],
}

#[derive(Deserialize, Default, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Order {
    #[default]
    Distance,
    /// The largest first; only what has a shape.
    Size,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    dataset: Option<String>,
    lang: Option<String>,
    layers: Vec<Layer>,
    /// One of these five says where.
    at: Option<[f64; 2]>,
    line: Option<Vec<[f64; 2]>>,
    area: Option<Vec<[f64; 2]>>,
    bbox: Option<Bounds>,
    unit: Option<Unit>,
    /// Of `at` and `line`.
    radius: Option<f64>,
    /// Not farther than this from something else.
    beside: Option<Beside>,
    /// Words of the name; `exact`: the whole name.
    q: Option<String>,
    #[serde(default)]
    exact: bool,
    #[serde(default)]
    order: Order,
    limit: usize,
}

fn degrees([lon, lat]: [f64; 2]) -> Option<Coord> {
    let ok = (-180.0..=180.0).contains(&lon) && (-90.0..=90.0).contains(&lat);
    ok.then(|| Coord::from_degrees(lon, lat))
}

fn bad<T>(what: &str) -> ApiResult<T> {
    Err(ApiError::bad_request(what))
}

enum Where {
    Point(Coord, f64),
    Line(Vec<Coord>, f64),
    Ring(Vec<Coord>),
    Box(Bounds),
    Unit(FeatureId, Coord),
}

impl Request {
    fn place(&self) -> ApiResult<Where> {
        let given = [
            self.at.is_some(),
            self.line.is_some(),
            self.area.is_some(),
            self.bbox.is_some(),
            self.unit.is_some(),
        ];
        if given.iter().filter(|g| **g).count() != 1 {
            return bad("give one of at, line, area, bbox and unit");
        }
        let radius = |most: f64| match self.radius {
            Some(r) if (1.0..=most).contains(&r) => Ok(r),
            _ => bad("radius is 1 to 100000 metres around a point, to 5000 along a line"),
        };
        let points = |l: &[[f64; 2]], n: std::ops::RangeInclusive<usize>| {
            let all: Option<Vec<Coord>> = l.iter().map(|p| degrees(*p)).collect();
            match all {
                Some(all) if n.contains(&all.len()) => Ok(all),
                _ => bad("line has 2 to 5000 points, area 3 to 1000, [longitude, latitude]"),
            }
        };
        if let Some(at) = self.at {
            let Some(at) = degrees(at) else {
                return bad("at is [longitude, latitude]");
            };
            return Ok(Where::Point(at, radius(MAX_RADIUS)?));
        }
        if let Some(l) = &self.line {
            return Ok(Where::Line(points(l, 2..=MAX_LINE)?, radius(MAX_ASIDE)?));
        }
        if let Some(l) = &self.area {
            return Ok(Where::Ring(points(l, 3..=MAX_RING)?));
        }
        if let Some(b) = self.bbox {
            return match sound(b) && b[0] <= b[2] {
                true => Ok(Where::Box(b)),
                false => bad("bbox is [west, south, east, north]"),
            };
        }
        let unit = self.unit.as_ref();
        match unit.and_then(|u| Some((parse_id(&u.id)?, degrees(u.at)?))) {
            Some((id, at)) => Ok(Where::Unit(id, at)),
            None => bad("unit is {id, at} of a found object"),
        }
    }

    fn check(&self) -> ApiResult<()> {
        let known = |l: &Layer| {
            LAYERS.iter().any(|b| b.id == l.id)
                && l.categories.len() <= MAX_CATEGORIES
                && l.categories.iter().all(|c| word(c))
        };
        let fits = |l: &[Layer]| (1..=MAX_LAYERS).contains(&l.len()) && l.iter().all(known);
        if !fits(&self.layers) {
            return bad("layers is 1 to 12 layers of the map, {id, categories}");
        }
        if let Some(b) = &self.beside
            && !(fits(&b.layers) && (1.0..=MAX_BESIDE).contains(&b.radius))
        {
            return bad("beside is {layers, radius}, radius is 1 to 5000 metres");
        }
        if !(1..=MAX_LIMIT).contains(&self.limit) {
            return bad("limit is 1 to 100");
        }
        if self.q.as_ref().is_some_and(|q| q.chars().count() > 200) {
            return bad("q is longer than 200 characters");
        }
        Ok(())
    }
}

/// Metres on a plane around `o`; good to a percent for what is near it.
fn plane(o: Coord) -> impl Fn(Coord) -> [f64; 2] {
    let squeeze = o.lat_deg().to_radians().cos();
    move |c| {
        let dx = (c.lon_deg() - o.lon_deg() + 540.0).rem_euclid(360.0) - 180.0;
        [dx * squeeze * DEGREE, (c.lat_deg() - o.lat_deg()) * DEGREE]
    }
}

/// From the middle of the plane to a piece of a line: metres, and how much of
/// the piece is before the nearest point.
fn to_piece([ax, ay]: [f64; 2], [bx, by]: [f64; 2]) -> (f64, f64) {
    let (dx, dy) = (bx - ax, by - ay);
    let long = dx * dx + dy * dy;
    let k = if long > 0.0 {
        (-(ax * dx + ay * dy) / long).clamp(0.0, 1.0)
    } else {
        0.0
    };
    ((ax + k * dx).hypot(ay + k * dy), k)
}

fn to_line(o: Coord, line: &[Coord]) -> (f64, usize, f64) {
    let flat = plane(o);
    let mut best = (f64::INFINITY, 0, 0.0);
    let mut last = line.first().map(|c| flat(*c));
    if line.len() == 1 {
        return (last.map_or(f64::INFINITY, |[x, y]| x.hypot(y)), 0, 0.0);
    }
    for (i, c) in line.iter().enumerate().skip(1) {
        let next = flat(*c);
        if let Some(a) = last {
            let (d, k) = to_piece(a, next);
            if d < best.0 {
                best = (d, i - 1, k);
            }
        }
        last = Some(next);
    }
    best
}

fn in_ring(o: Coord, ring: &[Coord]) -> bool {
    let (x, y) = (i64::from(o.lon), i64::from(o.lat));
    let mut inside = false;
    for (i, a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        let ((ax, ay), (bx, by)) = (
            (i64::from(a.lon), i64::from(a.lat)),
            (i64::from(b.lon), i64::from(b.lat)),
        );
        if (ay > y) != (by > y) {
            let at = ax as f64 + (y - ay) as f64 * (bx - ax) as f64 / (by - ay) as f64;
            inside ^= (x as f64) < at;
        }
    }
    inside
}

/// Metres to the nearest point of a shape; 0 inside.
fn to_shape(o: Coord, g: &Geometry) -> f64 {
    match g {
        Geometry::Points(p) => {
            let all = p.iter().map(|c| geodesy::distance(o, *c));
            all.fold(f64::INFINITY, f64::min)
        }
        Geometry::Lines(l) => {
            let all = l.iter().map(|l| to_line(o, l).0);
            all.fold(f64::INFINITY, f64::min)
        }
        Geometry::Polygons(p) => {
            let one = |p: &geocore::Polygon| {
                let inside = in_ring(o, &p.outer) && !p.holes.iter().any(|h| in_ring(o, h));
                if inside {
                    return 0.0;
                }
                let mut ring = p.outer.clone();
                ring.extend(p.outer.first());
                to_line(o, &ring).0
            };
            p.iter().map(one).fold(f64::INFINITY, f64::min)
        }
    }
}

/// A box with a strip around it, in two parts when it goes over the 180th
/// meridian.
fn grown(b: BBox, by: f64) -> Vec<BBox> {
    let (w, s) = (b.min.lon_deg(), b.min.lat_deg());
    let (e, n) = (b.max.lon_deg(), b.max.lat_deg());
    let up = by / DEGREE;
    let aside = up / s.abs().max(n.abs()).to_radians().cos().max(0.01);
    let (s, n) = ((s - up).max(-90.0), (n + up).min(90.0));
    let part = |w: f64, e: f64| BBox {
        min: Coord::from_degrees(w, s),
        max: Coord::from_degrees(e, n),
    };
    let (w, e) = (w - aside, e + aside);
    if e - w >= 360.0 {
        vec![part(-180.0, 180.0)]
    } else if w < -180.0 {
        vec![part(-180.0, e), part(w + 360.0, 180.0)]
    } else if e > 180.0 {
        vec![part(w, 180.0), part(-180.0, e - 360.0)]
    } else {
        vec![part(w, e)]
    }
}

fn box_of(points: &[Coord]) -> BBox {
    let mut b = BBox::EMPTY;
    points.iter().for_each(|c| b.extend(*c));
    b
}

fn area(b: &BBox) -> [f64; 4] {
    [
        b.min.lon_deg(),
        b.min.lat_deg(),
        b.max.lon_deg(),
        b.max.lat_deg(),
    ]
}

/// Pieces of a way that overlap by a point, each with its first point. A way
/// over the 180th meridian is two ways.
fn chunks(line: &[Coord]) -> Vec<(usize, &[Coord])> {
    let mut out = Vec::new();
    let mut from = 0;
    for i in 1..=line.len() {
        let over = i < line.len() && (line[i].lon_deg() - line[i - 1].lon_deg()).abs() > 180.0;
        if i == line.len() || over || i - from >= CHUNK {
            out.push((from, &line[from..i]));
            // The next one begins where this one ends.
            from = if over || i == line.len() { i } else { i - 1 };
        }
    }
    out
}

struct Found {
    /// Which dataset and which of its objects.
    set: usize,
    object: usize,
    layer: usize,
    category: u8,
    at: Coord,
    distance: Option<f64>,
    along: Option<f64>,
    /// Of the box around its shape, for the order.
    size: f64,
}

type Ready<'a> = [(&'a Arc<Dataset>, &'a LayerIndex)];

/// Calls `f` with every object of the layers in the windows: dataset, object,
/// layer, category, place.
fn each(
    m: &Maps,
    ready: &Ready,
    names: &[crate::catalog::Matching],
    layers: &[Layer],
    windows: &[WorldBox],
    mut f: impl FnMut(usize, usize, usize, u8, WorldPoint),
) -> ApiResult<()> {
    for (l, layer) in layers.iter().enumerate() {
        let parts = m.parts(ready, names, &layer.id, None);
        for (d, part) in parts.iter().enumerate() {
            let c = part.index.columns();
            let c = c.map_err(|e| corrupted(ready[d].0, "layer index", e))?;
            for w in windows {
                part.each(&c, &layer.categories, *w, |i, category, at| {
                    // The boxes of the index are larger than the window.
                    let mine = [at.x, at.y, at.x, at.y];
                    if intersects(&mine, w) || c.extent(i).is_some_and(|e| intersects(&e, w)) {
                        f(d, i, l, category, at);
                    }
                });
            }
        }
    }
    Ok(())
}

/// Square metres, and the islands in it.
fn measured(g: &Geometry) -> Option<Value> {
    match g {
        Geometry::Points(_) => None,
        Geometry::Lines(l) => {
            let long: f64 = l.iter().map(|l| geodesy::length(l)).sum();
            Some(json!({"length": long.round()}))
        }
        Geometry::Polygons(p) => {
            let holes = || p.iter().flat_map(|p| &p.holes);
            let outer: f64 = p.iter().map(|p| geodesy::ring_area(&p.outer)).sum();
            let inner: f64 = holes().map(|h| geodesy::ring_area(h)).sum();
            let largest = holes().map(|h| geodesy::ring_area(h)).fold(0.0, f64::max);
            Some(json!({
                "area": (outer - inner).round(),
                "holes": holes().count(),
                "largest_hole": largest.round(),
            }))
        }
    }
}

/// Of the box, in square units of the world; the more northern the larger.
fn extent(e: Option<WorldBox>) -> f64 {
    e.map_or(0.0, |e| {
        f64::from(e[2].saturating_sub(e[0])) * f64::from(e[3].saturating_sub(e[1]))
    })
}

/// The datasets of all windows, each once.
fn maps_of(app: &App, id: Option<&str>, windows: &[BBox]) -> ApiResult<Maps> {
    let mut all: Option<Maps> = None;
    for w in windows {
        let more = maps(app, id, Some(area(w)))?;
        match &mut all {
            None => all = Some(more),
            Some(all) => {
                for d in more.list {
                    if !all.list.iter().any(|x| Arc::ptr_eq(x, &d)) {
                        all.list.push(d);
                    }
                }
            }
        }
    }
    match all {
        Some(all) => Ok(all),
        None => maps(app, id, None),
    }
}

/// The dataset an object with a border is in, and the border.
fn border<'a>(m: &'a Maps, id: FeatureId) -> ApiResult<Option<geosearch::Border<'a>>> {
    for d in &m.list {
        let Some(index) = &d.search else { continue };
        for (_, i) in index.indexes() {
            let b = i.border(id).map_err(|e| corrupted(d, "search.jgf", e))?;
            if b.is_some() {
                return Ok(b);
            }
        }
    }
    Ok(None)
}

pub async fn around(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Body(r): Body<Request>,
) -> ApiResult<Json<Value>> {
    r.check()?;
    let place = r.place()?;
    let lang = geo::lang(r.lang.clone())?;
    let toll = app.toll(&p, ip.0);
    toll.open(&app)?;
    let id = r.dataset.as_deref();
    let around_unit = match &place {
        Where::Unit(_, at) => Some(maps_of(&app, id, &grown(box_of(&[*at]), 10.0))?),
        _ => None,
    };
    let edge = match (&place, &around_unit) {
        (Where::Unit(unit, _), Some(m)) => Some(border(m, *unit)?.ok_or_else(|| {
            ApiError::new(
                StatusCode::CONFLICT,
                "no_border",
                "the map has no border of it",
            )
        })?),
        _ => None,
    };
    let pieces = match &place {
        Where::Line(l, _) => chunks(l),
        _ => Vec::new(),
    };
    let windows: Vec<BBox> = match &place {
        Where::Point(at, r) => grown(box_of(&[*at]), *r),
        Where::Line(_, r) => {
            let all = pieces.iter().flat_map(|(_, l)| grown(box_of(l), *r));
            all.collect()
        }
        Where::Ring(l) => vec![box_of(l)],
        Where::Box([w, s, e, n]) => vec![box_of(&[
            Coord::from_degrees(*w, *s),
            Coord::from_degrees(*e, *n),
        ])],
        Where::Unit(..) => edge.iter().map(|b| b.bbox()).collect(),
    };
    drop(edge);
    let maps = maps_of(&app, id, &windows)?;
    // Half of the pharmacies would be a wrong nearest one.
    // Until all countries are opened, one that is not there yet is not an empty one.
    let mut waiting =
        maps.wait(&app, WANTED) > 0 || app.catalog.all().is_empty() || !app.catalog.scanned();
    for d in maps.list.iter().take(WANTED) {
        waiting |= !indexed(&app, d).await;
    }
    if waiting {
        return Err(ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "preparing",
            "the layers of the map are not ready",
        )
        .retry(3));
    }
    let shared = app.clone();
    let work = move |cancel: &routing::Cancel| {
        let app = &*shared;
        let number = LANGS.iter().position(|l| *l == lang).unwrap_or(1);
        let ready: Vec<_> = maps.ready().collect();
        let asked = words(r.q.as_deref().unwrap_or(""));
        let names = matching(&ready, &asked)?;
        let nameless: Vec<_> = ready.iter().map(|_| None).collect();
        let boxes: Vec<WorldBox> = windows.iter().map(world_box).collect();
        let edge = match (&place, &around_unit) {
            (Where::Unit(unit, _), Some(m)) => border(m, *unit)?,
            _ => None,
        };

        let pieces = match &place {
            Where::Line(l, _) => chunks(l),
            _ => Vec::new(),
        };
        // Metres from the beginning of the way to each of its points.
        let mut far = vec![0.0];
        if let Where::Line(l, _) = &place {
            for w in l.windows(2) {
                far.push(far[far.len() - 1] + geodesy::distance(w[0], w[1]));
            }
        }
        // How far it is, and how far along the way.
        let test = |at: Coord| -> Option<(Option<f64>, Option<f64>)> {
            match &place {
                Where::Point(o, r) => {
                    let d = geodesy::distance(*o, at);
                    (d <= *r).then_some((Some(d), None))
                }
                Where::Line(_, r) => {
                    let mut best = (f64::INFINITY, 0.0);
                    let near = |b: &BBox| grown(*b, *r).iter().any(|b| b.contains(at));
                    for (from, l) in pieces.iter().filter(|p| near(&box_of(p.1))) {
                        let (d, i, k) = to_line(at, l);
                        if d < best.0 {
                            let (a, b) = (far[from + i], far[(from + i + 1).min(far.len() - 1)]);
                            best = (d, a + (b - a) * k);
                        }
                    }
                    (best.0 <= *r).then_some((Some(best.0), Some(best.1)))
                }
                Where::Ring(l) => in_ring(at, l).then_some((None, None)),
                Where::Box(_) => windows[0].contains(at).then_some((None, None)),
                Where::Unit(..) => {
                    let inside = edge.as_ref().is_some_and(|b| b.contains(at));
                    inside.then_some((None, None))
                }
            }
        };

        // Windows of a way overlap, and one object may be in two layers.
        let mut seen: HashMap<(usize, usize), ()> = HashMap::new();
        let mut found: Vec<Found> = Vec::new();
        let mut looked = 0u64;
        let columns = ready.iter().map(|(d, i)| {
            let c = i.columns();
            c.map_err(|e| corrupted(d, "layer index", e))
        });
        let columns = columns.collect::<ApiResult<Vec<_>>>()?;
        each(
            &maps,
            &ready,
            &names,
            &r.layers,
            &boxes,
            |set, object, layer, category, at| {
                looked += 1;
                let at = at.to_coord();
                if seen.contains_key(&(set, object)) || cancel.is_cancelled() {
                    return;
                }
                let Some((distance, along)) = test(at) else {
                    return;
                };
                let c = &columns[set];
                if r.exact {
                    let own = c.name(c.named(object), number).unwrap_or("");
                    if words(own) != asked {
                        return;
                    }
                }
                seen.insert((set, object), ());
                let size = extent(c.extent(object));
                found.push(Found {
                    set,
                    object,
                    layer,
                    category,
                    at,
                    distance,
                    along,
                    size,
                });
            },
        )?;
        if cancel.is_cancelled() {
            return Err(ApiError::internal("nobody waits for the objects"));
        }

        if let Some(b) = &r.beside {
            let near: Vec<BBox> = windows.iter().flat_map(|w| grown(*w, b.radius)).collect();
            let near: Vec<WorldBox> = near.iter().map(world_box).collect();
            let mut list: Vec<Vec<usize>> = vec![Vec::new(); ready.len()];
            each(
                &maps,
                &ready,
                &nameless,
                &b.layers,
                &near,
                |set, object, _, _, _| {
                    list[set].push(object);
                },
            )?;
            let mut shapes: Vec<(BBox, Geometry)> = Vec::new();
            for (set, mut objects) in list.into_iter().enumerate() {
                objects.sort_unstable();
                objects.dedup();
                let (d, index) = ready[set];
                let c = &columns[set];
                let (drawn, plain): (Vec<usize>, Vec<usize>) =
                    objects.into_iter().partition(|i| c.extent(*i).is_some());
                for i in plain {
                    let at = c.at(i).to_coord();
                    shapes.push((box_of(&[at]), Geometry::Points(vec![at])));
                }
                let read = index.shapes(&drawn, SHAPE_ZOOM, |_, g| {
                    shapes.push((g.bbox(), g.clone()));
                    true
                });
                read.map_err(|e| corrupted(d, "layer index", e))?;
            }
            if shapes.len().saturating_mul(found.len()) > MAX_PAIRS {
                return Err(ApiError::new(
                    StatusCode::CONFLICT,
                    "too_many",
                    "too many objects to compare, ask for a smaller area",
                ));
            }
            looked += (shapes.len() * found.len() / 100) as u64;
            found.retain(|f| {
                let strip = grown(box_of(&[f.at]), b.radius);
                let near = |s: &(BBox, Geometry)| {
                    strip.iter().any(|w| w.intersects(&s.0)) && to_shape(f.at, &s.1) <= b.radius
                };
                shapes.iter().any(near)
            });
        }
        toll.pay_objects(app, looked);

        let mut by: BTreeMap<&str, u64> = BTreeMap::new();
        for f in &found {
            let layer = LAYERS.iter().find(|l| l.id == r.layers[f.layer].id);
            if let Some(c) = layer.and_then(|l| l.categories.get(usize::from(f.category))) {
                *by.entry(c.id).or_default() += 1;
            }
        }
        // The whole length of a river is the sum of its pieces.
        let (total, mut length) = (found.len(), None);
        if r.exact {
            let mut sum = 0.0;
            for (set, (d, index)) in ready.iter().enumerate() {
                let own = found.iter().filter(|f| f.set == set && f.size > 0.0);
                let own: Vec<usize> = own.map(|f| f.object).collect();
                let read = index.shapes(&own, SHAPE_ZOOM, |_, g| {
                    if let Geometry::Lines(l) = g {
                        sum += l.iter().map(|l| geodesy::length(l)).sum::<f64>();
                    }
                    true
                });
                read.map_err(|e| corrupted(d, "layer index", e))?;
            }
            length = (sum > 0.0).then(|| sum.round());
        }

        let first = |f: &Found| f.along.or(f.distance).unwrap_or(0.0);
        match r.order {
            Order::Distance => found.sort_by(|a, b| {
                let same = (a.set, a.object).cmp(&(b.set, b.object));
                first(a).total_cmp(&first(b)).then(same)
            }),
            Order::Size => {
                found.retain(|f| f.size > 0.0);
                found.sort_by(|a, b| b.size.total_cmp(&a.size));
            }
        }
        // Along a long way they are taken from all of it, not from its beginning.
        if matches!(place, Where::Line(..)) && found.len() > r.limit {
            let step = found.len() as f64 / r.limit as f64;
            let mut n = 0;
            let mut next = 0.0;
            found.retain(|_| {
                let take = n as f64 >= next;
                n += 1;
                if take {
                    next += step;
                }
                take
            });
        }
        found.truncate(r.limit);

        let mut hits = Vec::with_capacity(found.len());
        for f in &found {
            let (d, index) = ready[f.set];
            let c = &columns[f.set];
            let id = c.id(f.object);
            let card = geo::card(d, id, &lang)?;
            let mut told = Map::new();
            for (k, v) in card.iter().flat_map(|c| c.told(TOLD)) {
                told.insert(k.to_owned(), json!(v));
            }
            let mut size = None;
            if r.order == Order::Size {
                let read = index.shapes(&[f.object], SHAPE_ZOOM, |_, g| {
                    size = measured(g);
                    false
                });
                read.map_err(|e| corrupted(d, "layer index", e))?;
            }
            let layer = LAYERS.iter().find(|l| l.id == r.layers[f.layer].id);
            let category = layer.and_then(|l| l.categories.get(usize::from(f.category)));
            let bounds = c.extent(f.object).map(|e| {
                let nw = WorldPoint { x: e[0], y: e[1] }.to_coord();
                let se = WorldPoint { x: e[2], y: e[3] }.to_coord();
                [nw.lon_deg(), se.lat_deg(), se.lon_deg(), nw.lat_deg()]
            });
            hits.push(json!({
                "id": format_id(id),
                "dataset": d.manifest.id,
                "layer": r.layers[f.layer].id,
                "category": category.map(|c| c.id),
                "name": c.name(c.named(f.object), number),
                "address": card.and_then(|c| c.address),
                "position": [f.at.lon_deg(), f.at.lat_deg()],
                "bbox": bounds,
                "distance": f.distance.map(f64::round),
                "along": f.along.map(f64::round),
                "attrs": told,
                "size": size,
            }));
        }
        // Whose clocks go there.
        let countries: BTreeMap<&str, &[String]> = found
            .iter()
            .filter_map(|f| {
                let d = ready[f.set].0;
                Some((&d.manifest.id[..], &d.territory.as_ref()?.countries[..]))
            })
            .collect();
        Ok(Json(json!({
            "countries": countries,
            "hits": hits,
            "total": total,
            "by": by,
            "length": length,
        })))
    };
    app.source_pool.run_with(work).await?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(lon: f64, lat: f64) -> Coord {
        Coord::from_degrees(lon, lat)
    }

    #[test]
    fn how_far_from_a_line() {
        let line = [at(76.0, 43.0), at(76.1, 43.0), at(76.1, 43.1)];
        let (d, i, k) = to_line(at(76.05, 43.01), &line);
        assert!((d - 1112.0).abs() < 5.0, "{d}");
        assert_eq!(i, 0);
        assert!((k - 0.5).abs() < 0.01, "{k}");
        let (d, i, _) = to_line(at(76.2, 43.1), &line);
        assert!((d - 8120.0).abs() < 40.0, "{d}");
        assert_eq!(i, 1);
    }

    #[test]
    fn a_shape_with_a_hole() {
        let square = |x: f64, s: f64| vec![at(x, x), at(x + s, x), at(x + s, x + s), at(x, x + s)];
        let g = Geometry::Polygons(vec![geocore::Polygon {
            outer: square(0.0, 1.0),
            holes: vec![square(0.4, 0.2)],
        }]);
        assert_eq!(to_shape(at(0.2, 0.2), &g), 0.0);
        assert!((to_shape(at(1.01, 0.5), &g) - 1112.0).abs() < 5.0);
        let m = measured(&g).unwrap();
        let area = m["area"].as_f64().unwrap();
        assert!((area / 1e6 - 0.96 * 12_309.0).abs() < 60.0, "{area}");
        assert_eq!(m["holes"], 1);
    }

    #[test]
    fn pieces_of_a_way() {
        let line: Vec<Coord> = (0..200).map(|i| at(f64::from(i) * 0.1, 0.0)).collect();
        let all = chunks(&line);
        assert!(all.iter().all(|(_, l)| l.len() <= CHUNK));
        // Every piece of the way is in one of them.
        assert_eq!(all.iter().map(|(_, l)| l.len() - 1).sum::<usize>(), 199);
        assert!(all.iter().all(|(from, l)| line[*from] == l[0]));
        let over = [
            at(179.0, 0.0),
            at(179.9, 0.0),
            at(-179.9, 0.0),
            at(-179.0, 0.0),
        ];
        assert_eq!(chunks(&over).len(), 2);
    }

    #[test]
    fn a_window_over_the_180th_meridian() {
        let b = grown(box_of(&[at(179.99, 60.0)]), 5000.0);
        assert_eq!(b.len(), 2);
        assert!(b.iter().any(|b| b.contains(at(-179.97, 60.0))));
        assert_eq!(grown(box_of(&[at(10.0, 60.0)]), 5000.0).len(), 1);
    }
}
