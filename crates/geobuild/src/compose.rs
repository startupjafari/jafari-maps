//! One map of many datasets: who answers for a place, and tiles where several
//! datasets meet. The rules are a contract, see `docs/WORLD.md`.

use crate::clean::{self, Edge};
use crate::clip::{P, cut_line, cut_ring};
use crate::territory::{Country, Territory};
use crate::tiles;
use geocore::{BBox, Class, Coord, FeatureId, Layer, Polygon, TileId, WorldPoint};
use geoformat::tile::{BUFFER, EXTENT, Tile, TileFeature, TileGeom, TileLayer, keys};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

/// Zoom of the cells that remember who is near.
const CELL: u8 = 8;
const MAX_CELLS: usize = 4096;
/// Territory is looked at this far around a tile, in tile units: further than
/// geometry reaches, so that the frame never cuts anything.
const FRAME: i32 = 2 * BUFFER;
/// Lines go on this far over a seam: half a pixel hides rounding.
const OVERLAP: f64 = 4.0;
/// Borders nearer than this are one border, 1.5 pixels.
const SAME_BORDER: f64 = 12.0;

/// Position in the square world, in units of 2^-32.
type World = [f64; 2];

struct Claim {
    set: usize,
    /// Rings of all polygons; the even-odd rule tells what is inside.
    rings: Vec<(Vec<World>, [World; 2])>,
}

/// Which dataset answers for which place.
pub struct Partition {
    /// The first one that contains a place wins.
    claims: Vec<Claim>,
    /// Positions in `claims` of the limits of each set.
    limits: Vec<usize>,
    codes: BTreeSet<String>,
    cells: Mutex<HashMap<(u32, u32), Arc<Cell>>>,
}

/// Claims cut to a square, in order, up to the first that covers all of it.
struct Cell(Vec<(usize, Vec<Vec<World>>)>);

/// Who has to do with a tile.
#[derive(Debug)]
pub enum Cover {
    /// One set, or the overview (`None`), and nobody else.
    One(Option<usize>),
    Seam(Seam),
}

/// A tile where territories meet, in tile units.
#[derive(Debug)]
pub struct Seam {
    /// Sets that own a part, in the order of their limits, then `None` if the
    /// overview does.
    pub owners: Vec<Option<usize>>,
    /// Edges of the part of each owner; closed.
    areas: Vec<Vec<Edge>>,
    /// Limits of each owner; `None` for the overview.
    limits: Vec<Option<Vec<Vec<[i32; 2]>>>>,
}

fn box_of(r: &[World]) -> [World; 2] {
    let mut b = [[f64::MAX; 2], [f64::MIN; 2]];
    for p in r {
        for i in 0..2 {
            b[0][i] = b[0][i].min(p[i]);
            b[1][i] = b[1][i].max(p[i]);
        }
    }
    b
}

fn world(c: Coord) -> World {
    let p = WorldPoint::from_coord(c);
    [f64::from(p.x), f64::from(p.y)]
}

fn claim(set: usize, polys: &[Polygon]) -> Claim {
    let rings = polys
        .iter()
        .flat_map(|p| std::iter::once(&p.outer).chain(&p.holes))
        .map(|r| {
            let r: Vec<World> = r.iter().map(|c| world(*c)).collect();
            let b = box_of(&r);
            (r, b)
        })
        .collect();
    Claim { set, rings }
}

/// Even-odd rule.
fn inside<'a>(rings: impl IntoIterator<Item = &'a [World]>, p: World) -> bool {
    let mut inside = false;
    for r in rings {
        let Some(mut a) = r.last() else { continue };
        for b in r {
            if (a[1] <= p[1]) != (b[1] <= p[1])
                && p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1])
            {
                inside = !inside;
            }
            a = b;
        }
    }
    inside
}

fn cut_to(ring: &[World], [lo, hi]: [World; 2]) -> Vec<World> {
    let mut r = ring.to_vec();
    for axis in 0..2 {
        for (at, sign) in [(hi[axis], 1.0), (lo[axis], -1.0)] {
            if r.iter().any(|p| (at - p[axis]) * sign < 0.0) {
                r = cut_ring(&r, axis, at, sign);
            }
        }
    }
    r
}

/// Is the square covered? True only if the edges say nothing but its frame.
fn covers(rings: &[Vec<World>], [lo, hi]: [World; 2]) -> bool {
    let along =
        |a: &World, b: &World| (0..2).any(|i| a[i] == b[i] && (a[i] == lo[i] || a[i] == hi[i]));
    let only_frame = rings
        .iter()
        .all(|r| (0..r.len()).all(|i| along(&r[i], &r[(i + 1) % r.len()])));
    let middle = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    only_frame && inside(rings.iter().map(Vec::as_slice), middle)
}

/// Nothing inside: only edges along the frame that go back and forth.
fn empty(rings: &[Vec<World>], [lo, hi]: [World; 2]) -> bool {
    let along =
        |a: &World, b: &World| (0..2).any(|i| a[i] == b[i] && (a[i] == lo[i] || a[i] == hi[i]));
    rings
        .iter()
        .all(|r| (0..r.len()).all(|i| along(&r[i], &r[(i + 1) % r.len()])))
        && !covers(rings, [lo, hi])
}

impl Partition {
    /// `sets` are ids and territories; answers name them by position.
    pub fn new(sets: &[(&str, &Territory)]) -> Self {
        // Complete borders first. An exclave of a neighbour may be complete
        // here too: the set that has more of that country has the country.
        let mut size: HashMap<FeatureId, f64> = HashMap::new();
        for c in sets.iter().flat_map(|s| &s.1.own) {
            let s = size.entry(c.id).or_default();
            *s = s.max(c.area);
        }
        let mut own: Vec<_> = sets
            .iter()
            .enumerate()
            .flat_map(|(n, s)| s.1.own.iter().map(move |c| (n, c)))
            .collect();
        let areas: Vec<f64> = sets.iter().map(|s| s.1.limits_area()).collect();
        // Simplified twice, one border has almost the same area twice.
        let part = |c: &Country| {
            let part = c.area / size[&c.id].max(1.0);
            if part > 0.99 { 1.0 } else { part }
        };
        own.sort_by(|(m, a), (n, b)| {
            size[&a.id]
                .total_cmp(&size[&b.id])
                .then(a.id.cmp(&b.id))
                .then(part(b).total_cmp(&part(a)))
                .then(areas[*m].total_cmp(&areas[*n]))
                .then(sets[*m].0.cmp(sets[*n].0))
        });
        let mut claims: Vec<Claim> = own.iter().map(|(n, c)| claim(*n, &c.polygons)).collect();
        let mut order: Vec<usize> = (0..sets.len()).collect();
        order.sort_by(|&a, &b| areas[a].total_cmp(&areas[b]).then(sets[a].0.cmp(sets[b].0)));
        let mut limits = vec![0; sets.len()];
        for n in order {
            limits[n] = claims.len();
            claims.push(claim(n, &sets[n].1.limits));
        }
        let codes = sets
            .iter()
            .filter(|s| !s.1.own.is_empty())
            .flat_map(|s| s.1.countries.iter().cloned())
            .collect();
        Self {
            claims,
            limits,
            codes,
            cells: Mutex::default(),
        }
    }

    /// Claims in a square, from all of them or from those of a larger one.
    fn cut(&self, frame: [World; 2], from: Option<&Cell>) -> Cell {
        let mut out = Vec::new();
        let mut take = |n: usize, rings: Vec<Vec<World>>| {
            let done = covers(&rings, frame);
            if !empty(&rings, frame) {
                out.push((n, rings));
            }
            done
        };
        let near =
            |b: &[World; 2]| (0..2).all(|i| b[0][i] <= frame[1][i] && b[1][i] >= frame[0][i]);
        let cut = |r: &[World]| Some(cut_to(r, frame)).filter(|r| r.len() >= 3);
        match from {
            Some(c) => {
                for (n, rings) in &c.0 {
                    if take(*n, rings.iter().filter_map(|r| cut(r)).collect()) {
                        break;
                    }
                }
            }
            None => {
                for (n, c) in self.claims.iter().enumerate() {
                    let rings = c.rings.iter().filter(|(_, b)| near(b));
                    if take(n, rings.filter_map(|(r, _)| cut(r)).collect()) {
                        break;
                    }
                }
            }
        }
        Cell(out)
    }

    fn cell(&self, x: u32, y: u32) -> Arc<Cell> {
        let known = |c: &Mutex<HashMap<_, _>>| {
            c.lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&(x, y))
                .cloned()
        };
        if let Some(c) = known(&self.cells) {
            return c;
        }
        let made = Arc::new(self.cut(frame(TileId { z: CELL, x, y }), None));
        let mut cells = self.cells.lock().unwrap_or_else(|e| e.into_inner());
        if cells.len() >= MAX_CELLS {
            cells.clear();
        }
        cells.insert((x, y), made.clone());
        made
    }

    /// The set that answers for a place; `None`: only the overview knows it.
    pub fn owner(&self, at: Coord) -> Option<usize> {
        let p = WorldPoint::from_coord(at);
        let cell = self.cell(p.x >> (32 - CELL), p.y >> (32 - CELL));
        let p = world(at);
        cell.0
            .iter()
            .find(|(_, r)| inside(r.iter().map(Vec::as_slice), p))
            .map(|(n, _)| self.claims[*n].set)
    }

    /// All sets that have data at a place, the owner first.
    pub fn sets_at(&self, at: Coord) -> Vec<usize> {
        let p = world(at);
        let mut out: Vec<usize> = self.owner(at).into_iter().collect();
        for (n, &l) in self.limits.iter().enumerate() {
            let near = |b: &[World; 2]| (0..2).all(|i| b[0][i] <= p[i] && p[i] <= b[1][i]);
            let rings = self.claims[l].rings.iter().filter(|(_, b)| near(b));
            if !out.contains(&n) && inside(rings.map(|(r, _)| r.as_slice()), p) {
                out.push(n);
            }
        }
        out
    }

    /// Sets with data in a box, in no special order.
    pub fn sets_in(&self, b: &BBox) -> Vec<usize> {
        let (mut nw, mut se) = (
            world(Coord::new(b.min.lon, b.max.lat)),
            world(Coord::new(b.max.lon, b.min.lat)),
        );
        for i in 0..2 {
            // The box of a straight road is a line.
            nw[i] -= 1.0;
            se[i] += 1.0;
        }
        let near = |r: &[World; 2]| (0..2).all(|i| r[0][i] <= se[i] && r[1][i] >= nw[i]);
        (0..self.limits.len())
            .filter(|&n| {
                self.claims[self.limits[n]].rings.iter().any(|(r, b)| {
                    near(b) && {
                        let cut = cut_to(r, [nw, se]);
                        cut.len() >= 3
                    }
                })
            })
            .collect()
    }

    pub fn cover(&self, t: TileId) -> Cover {
        let window = frame(t);
        let cell = if t.z >= CELL {
            let up = t.z - CELL;
            let c = self.cell(t.x >> up, t.y >> up);
            match &c.0[..] {
                [] => return Cover::One(None),
                [(n, r)]
                    if covers(
                        r,
                        frame(TileId {
                            z: CELL,
                            x: t.x >> up,
                            y: t.y >> up,
                        }),
                    ) =>
                {
                    return Cover::One(Some(self.claims[*n].set));
                }
                _ => self.cut(window, Some(&c)),
            }
        } else {
            self.cut(window, None)
        };
        let Some((last, rings)) = cell.0.last() else {
            return Cover::One(None);
        };
        let set = |n: usize| self.claims[n].set;
        let whole = covers(rings, window);
        if whole && cell.0.iter().all(|(n, _)| set(*n) == set(*last)) {
            return Cover::One(Some(set(*last)));
        }
        self.seam(t, &cell)
    }

    fn seam(&self, t: TileId, cell: &Cell) -> Cover {
        let unit = unit(t);
        let origin = [f64::from(t.x), f64::from(t.y)].map(|v| v * f64::from(EXTENT));
        let local = |r: &Vec<World>| {
            let mut out: Vec<[i32; 2]> = r
                .iter()
                .map(|p| [0, 1].map(|i| (p[i] / unit - origin[i]).round() as i32))
                .collect();
            out.dedup();
            out
        };
        let claims: Vec<(usize, Vec<Vec<[i32; 2]>>)> = cell
            .0
            .iter()
            .map(|(n, r)| (*n, r.iter().map(local).collect()))
            .collect();
        let (lo, hi) = (-FRAME, EXTENT + FRAME);
        let square = vec![[lo, lo], [hi, lo], [hi, hi], [lo, hi]];
        let mut edges: Vec<(Edge, u16)> = Vec::new();
        for (i, (_, rings)) in claims.iter().enumerate() {
            edges.extend(clean::edges_of(rings).into_iter().map(|e| (e, i as u16)));
        }
        let rest = claims.len() as u16;
        edges.extend(clean::edges_of(&[square]).into_iter().map(|e| (e, rest)));
        edges.retain(|((a, b), _)| a != b);
        let owner = |labels: &[bool]| {
            let n = labels.iter().position(|v| *v)?;
            Some(claims.get(n).map(|(n, _)| self.claims[*n].set))
        };
        // Never seen; better one map with a repeated strip than no map.
        let sides = clean::overlay(edges, owner).unwrap_or_default();
        let mut areas: BTreeMap<Option<usize>, Vec<Edge>> = BTreeMap::new();
        for (e, a, b) in sides {
            for side in [a, b].into_iter().flatten() {
                areas.entry(side).or_default().push(e);
            }
        }
        let mut parts: Vec<_> = areas.into_iter().collect();
        parts.sort_by_key(|(o, _)| o.map_or(usize::MAX, |n| self.limits[n]));
        if let [(one, _)] = &parts[..] {
            return Cover::One(*one);
        }
        let limits = |set: usize| {
            let known = claims.iter().find(|(n, _)| *n == self.limits[set]);
            // Behind a claim that covers all: then nothing is cut away.
            known.map(|(_, r)| r.clone())
        };
        Cover::Seam(Seam {
            limits: parts.iter().map(|(o, _)| o.and_then(limits)).collect(),
            owners: parts.iter().map(|(o, _)| *o).collect(),
            areas: parts.into_iter().map(|(_, e)| e).collect(),
        })
    }

    /// Puts a tile together. `parts` are the tiles of the owners, in their
    /// order: `None` where a set has no tile. `base` is the overview. With
    /// `one_sea` the sea is taken whole from it: at small scales it is the
    /// same everywhere, and cutting it by every country is slow.
    pub fn merge(&self, seam: &Seam, parts: Vec<Option<Tile>>, base: Tile, one_sea: bool) -> Tile {
        let mut layers: BTreeMap<u8, Vec<TileFeature>> = BTreeMap::new();
        if one_sea {
            let sea = ocean(&base).layers.into_iter().flat_map(|l| l.features);
            layers.insert(Layer::Water as u8, sea.collect());
        }
        let mut borders: Vec<TileFeature> = Vec::new();
        for (n, part) in parts.into_iter().enumerate() {
            let area = Area::new(&seam.areas[n]);
            let own;
            let tile = match (part, seam.owners[n]) {
                (_, None) => {
                    own = base.clone();
                    &own
                }
                (Some(t), Some(_)) => {
                    own = t;
                    &own
                }
                // Open sea inside of its limits, which it did not build.
                (None, Some(_)) => {
                    own = ocean(&base);
                    &own
                }
            };
            for l in &tile.layers {
                if l.layer == Layer::Boundary {
                    if seam.owners[n].is_some() {
                        let limits = seam.limits[n].as_deref();
                        borders.extend(l.features.iter().filter_map(|f| known_border(f, limits)));
                    }
                    continue;
                }
                let list = layers.entry(l.layer as u8).or_default();
                let own = l.features.iter();
                let own = own.filter(|f| !(one_sea && f.class == Class::OCEAN));
                list.extend(own.filter_map(|f| area.cut(l.layer, f)));
            }
        }
        for l in base.layers.iter().filter(|l| l.layer == Layer::Boundary) {
            borders.extend(
                l.features
                    .iter()
                    .filter(|f| self.unknown_border(f))
                    .cloned(),
            );
        }
        layers.insert(Layer::Boundary as u8, one_of_each(borders));
        let mut out = Tile::default();
        for layer in Layer::ALL {
            let Some(mut features) = layers.remove(&(layer as u8)) else {
                continue;
            };
            if !features.is_empty() {
                tiles::order(layer, &mut features);
                out.layers.push(TileLayer { layer, features });
            }
        }
        out
    }

    /// The overview where only it is shown, but countries are installed: some
    /// of its borders are known better.
    pub fn overview(&self, mut base: Tile) -> Tile {
        for l in &mut base.layers {
            if l.layer == Layer::Boundary {
                l.features.retain(|f| self.unknown_border(f));
            }
        }
        base.layers.retain(|l| !l.features.is_empty());
        base
    }

    /// Codes of the countries whose borders are known better.
    pub fn codes(&self) -> impl Iterator<Item = &str> {
        self.codes.iter().map(String::as_str)
    }

    /// Does [`Partition::overview`] change this tile?
    pub fn touches(&self, base: &Tile) -> bool {
        let borders = base.layers.iter().filter(|l| l.layer == Layer::Boundary);
        borders
            .flat_map(|l| &l.features)
            .any(|f| !self.unknown_border(f))
    }

    fn unknown_border(&self, f: &TileFeature) -> bool {
        let known = |key| f.str(key).is_some_and(|c| self.codes.contains(c));
        !known(keys::LEFT) && !known(keys::RIGHT)
    }
}

/// World units in one tile unit.
fn unit(t: TileId) -> f64 {
    ((1u64 << 32) as f64) / ((1u64 << t.z) as f64) / f64::from(EXTENT)
}

fn frame(t: TileId) -> [World; 2] {
    let u = unit(t);
    let at = |v: u32, more: i32| (f64::from(v) * f64::from(EXTENT) + f64::from(more)) * u;
    [
        [at(t.x, -FRAME), at(t.y, -FRAME)],
        [at(t.x, EXTENT + FRAME), at(t.y, EXTENT + FRAME)],
    ]
}

fn float(p: [i32; 2]) -> P {
    p.map(f64::from)
}

/// The part of a tile that one owner has.
struct Area<'a> {
    edges: &'a [Edge],
}

type Box2 = [[i32; 2]; 2];

fn bounds(points: impl IntoIterator<Item = [i32; 2]>) -> Box2 {
    points
        .into_iter()
        .fold([[i32::MAX; 2], [i32::MIN; 2]], |b, p| {
            [
                [b[0][0].min(p[0]), b[0][1].min(p[1])],
                [b[1][0].max(p[0]), b[1][1].max(p[1])],
            ]
        })
}

impl<'a> Area<'a> {
    fn new(edges: &'a [Edge]) -> Self {
        Self { edges }
    }

    fn has(&self, p: P) -> bool {
        let mut inside = false;
        for (a, b) in self.edges {
            let (a, b) = (float(*a), float(*b));
            if (a[1] <= p[1]) != (b[1] <= p[1])
                && p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1])
            {
                inside = !inside;
            }
        }
        inside
    }

    fn crossed(&self, b: Box2) -> bool {
        self.edges
            .iter()
            .any(|(p, q)| (0..2).all(|i| p[i].min(q[i]) <= b[1][i] && p[i].max(q[i]) >= b[0][i]))
    }

    fn cut(&self, layer: Layer, f: &TileFeature) -> Option<TileFeature> {
        let parts = match f.geom {
            TileGeom::Point => {
                let keep = |p: &[i32; 2]| self.has(float(*p));
                let points = |part: &Vec<[i32; 2]>| part.iter().copied().filter(keep).collect();
                let parts: Vec<Vec<_>> = f.parts.iter().map(points).collect();
                parts.into_iter().filter(|p| !p.is_empty()).collect()
            }
            TileGeom::Line => f
                .parts
                .iter()
                .flat_map(|l| cut_by(l, self.edges, |p| self.has(p)))
                .collect(),
            TileGeom::Polygon => {
                let mut out = Vec::new();
                for rings in f
                    .parts
                    .chunk_by(|_, next| geoformat::tile::signed_area(next) < 0)
                {
                    let b = bounds(rings.iter().flatten().copied());
                    let whole = layer == Layer::Building || !self.crossed(b);
                    if whole {
                        let middle = [0, 1].map(|i| f64::from(b[0][i] + b[1][i]) / 2.0);
                        if self.has(middle) {
                            out.extend_from_slice(rings);
                        }
                    } else {
                        // Geometry that cannot be cut stays: a repeated strip
                        // is better than a hole.
                        let cut = clean::intersect(rings, self.edges);
                        out.extend(cut.unwrap_or_else(|| rings.to_vec()));
                    }
                }
                out
            }
        };
        (!parts.is_empty()).then(|| TileFeature { parts, ..f.clone() })
    }
}

/// Pieces of a line where `keep` holds, which changes only at `edges`.
fn cut_by(line: &[[i32; 2]], edges: &[Edge], keep: impl Fn(P) -> bool) -> Vec<Vec<[i32; 2]>> {
    let b = bounds(line.iter().copied());
    let near: Vec<&Edge> = edges
        .iter()
        .filter(|(p, q)| (0..2).all(|i| p[i].min(q[i]) <= b[1][i] && p[i].max(q[i]) >= b[0][i]))
        .collect();
    if near.is_empty() {
        let first = line.first().is_some_and(|p| keep(float(*p)));
        return if first { vec![line.to_vec()] } else { vec![] };
    }
    let mut out: Vec<Vec<P>> = Vec::new();
    let mut open = false;
    for w in line.windows(2) {
        let (a, b) = (float(w[0]), float(w[1]));
        let d = [b[0] - a[0], b[1] - a[1]];
        let len = d[0].hypot(d[1]);
        if len == 0.0 {
            continue;
        }
        let mut cuts = vec![0.0, 1.0];
        for (p, q) in &near {
            let (p, q) = (float(*p), float(*q));
            let e = [q[0] - p[0], q[1] - p[1]];
            let det = d[0] * e[1] - d[1] * e[0];
            if det == 0.0 {
                continue;
            }
            let o = [p[0] - a[0], p[1] - a[1]];
            let t = (o[0] * e[1] - o[1] * e[0]) / det;
            let u = (o[0] * d[1] - o[1] * d[0]) / det;
            if t > 0.0 && t < 1.0 && (0.0..=1.0).contains(&u) {
                cuts.push(t);
            }
        }
        cuts.sort_by(f64::total_cmp);
        for c in cuts.windows(2) {
            if c[1] - c[0] < 1e-9 {
                continue;
            }
            let at = |t: f64| [a[0] + t * d[0], a[1] + t * d[1]];
            if !keep(at((c[0] + c[1]) / 2.0)) {
                if open && let Some(l) = out.last_mut() {
                    extend(l);
                }
                open = false;
                continue;
            }
            if !open {
                // It began at a seam, unless the line itself begins here.
                let start = if c[0] > 0.0 {
                    at((c[0] - OVERLAP / len).max(0.0))
                } else {
                    a
                };
                out.push(vec![start]);
                open = true;
            }
            if let Some(l) = out.last_mut() {
                l.push(at(c[1]));
            }
        }
    }
    out.into_iter()
        .map(|l| {
            let mut l: Vec<[i32; 2]> = l.iter().map(|p| p.map(|v| v.round() as i32)).collect();
            l.dedup();
            l
        })
        .filter(|l| l.len() >= 2)
        .collect()
}

/// Lengthens the end of a line that was cut.
fn extend(l: &mut [P]) {
    if let [.., a, b] = l {
        let d = [b[0] - a[0], b[1] - a[1]];
        let len = d[0].hypot(d[1]);
        if len > 0.0 {
            *b = [0, 1].map(|i| b[i] + d[i] / len * OVERLAP);
        }
    }
}

fn ocean(base: &Tile) -> Tile {
    let water = base.layers.iter().filter(|l| l.layer == Layer::Water);
    let features: Vec<TileFeature> = water
        .flat_map(|l| &l.features)
        .filter(|f| f.class == Class::OCEAN)
        .cloned()
        .collect();
    Tile {
        layers: vec![TileLayer {
            layer: Layer::Water,
            features,
        }],
    }
}

/// A border of a country set inside of its limits. Coarse borders of the
/// overview are taken from the overview itself.
fn known_border(f: &TileFeature, limits: Option<&[Vec<[i32; 2]>]>) -> Option<TileFeature> {
    if f.str(keys::LEFT).is_some() || f.str(keys::RIGHT).is_some() {
        return None;
    }
    let limits = match limits {
        // Borders of countries are only in a set if they are true. Drawn for
        // a small zoom they may pass a little outside of the limits, and a
        // cut would leave a gap.
        Some(l) if f.class != Class::COUNTRY_BORDER => l,
        _ => return Some(f.clone()),
    };
    let edges = clean::edges_of(limits);
    let area = Area::new(&edges);
    let parts: Vec<_> = f
        .parts
        .iter()
        .flat_map(|l| cut_by(l, &edges, |p| area.has(p)))
        .collect();
    (!parts.is_empty()).then(|| TileFeature { parts, ..f.clone() })
}

/// Both neighbours bring their common border: the first one stays. More
/// important classes have smaller numbers and are looked at first.
fn one_of_each(mut list: Vec<TileFeature>) -> Vec<TileFeature> {
    list.sort_by_key(|f| f.class); // stable: sets keep their order
    const STEP: i32 = 64;
    let mut seen: HashMap<[i32; 2], Vec<(P, P)>> = HashMap::new();
    let square = |p: P| p.map(|v| (v / f64::from(STEP)).floor() as i32);
    let mut out = Vec::with_capacity(list.len());
    for mut f in list {
        let mut fresh: Vec<(P, P)> = Vec::new();
        let mut parts: Vec<Vec<P>> = Vec::new();
        for l in std::mem::take(&mut f.parts) {
            let mut open = false;
            for w in l.windows(2) {
                let (a, b) = (float(w[0]), float(w[1]));
                let d = [b[0] - a[0], b[1] - a[1]];
                let n = (d[0].hypot(d[1]) / 16.0).ceil().max(1.0);
                for i in 0..n as usize {
                    let at = |t: f64| [a[0] + d[0] * t / n, a[1] + d[1] * t / n];
                    let (p, q) = (at(i as f64), at(i as f64 + 1.0));
                    let m = at(i as f64 + 0.5);
                    let [x, y] = square(m);
                    let known = (-1..=1)
                        .flat_map(|dx| (-1..=1).map(move |dy| [x + dx, y + dy]))
                        .filter_map(|s| seen.get(&s))
                        .flatten()
                        .any(|s| distance(m, s) < SAME_BORDER);
                    if known {
                        open = false;
                        continue;
                    }
                    if !open {
                        parts.push(vec![p]);
                        open = true;
                    }
                    if let Some(l) = parts.last_mut() {
                        l.push(q);
                    }
                    fresh.push((p, q));
                }
            }
        }
        // Lines of one feature do not hide each other.
        for s in fresh {
            let m = [(s.0[0] + s.1[0]) / 2.0, (s.0[1] + s.1[1]) / 2.0];
            seen.entry(square(m)).or_default().push(s);
        }
        f.parts = parts
            .into_iter()
            .map(|l| {
                let mut l: Vec<[i32; 2]> = l.iter().map(|p| p.map(|v| v.round() as i32)).collect();
                l.dedup();
                crate::simplify::tile_line(&mut l, 8);
                l
            })
            // Shorter pieces are where two versions of one line part a little.
            .filter(|l| {
                let len = |w: &[[i32; 2]]| {
                    let (a, b) = (float(w[0]), float(w[1]));
                    (b[0] - a[0]).hypot(b[1] - a[1])
                };
                l.windows(2).map(len).sum::<f64>() >= 2.0 * SAME_BORDER
            })
            .collect();
        if !f.parts.is_empty() {
            out.push(f);
        }
    }
    out
}

fn distance(p: P, (a, b): &(P, P)) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let len = d[0] * d[0] + d[1] * d[1];
    let o = [p[0] - a[0], p[1] - a[1]];
    let t = if len > 0.0 {
        ((o[0] * d[0] + o[1] * d[1]) / len).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (o[0] - t * d[0]).hypot(o[1] - t * d[1])
}

/// A tile deeper than its source goes: the part of the ancestor `from`,
/// magnified.
pub fn magnify(tile: &Tile, from: TileId, to: TileId) -> Tile {
    let up = to.z.saturating_sub(from.z);
    let k = f64::from(1u32 << up.min(24));
    let origin =
        [to.x - (from.x << up), to.y - (from.y << up)].map(|v| f64::from(v) * f64::from(EXTENT));
    let (lo, hi) = (f64::from(-BUFFER), f64::from(EXTENT + BUFFER));
    let round = |p: P| p.map(|v| v.round() as i32);
    let mut out = Tile::default();
    for l in &tile.layers {
        let mut features = Vec::new();
        for f in &l.features {
            let grow = |part: &Vec<[i32; 2]>| -> Vec<P> {
                let at = |p: &[i32; 2]| [0, 1].map(|i| f64::from(p[i]) * k - origin[i]);
                part.iter().map(at).collect()
            };
            let parts: Vec<Vec<[i32; 2]>> = match f.geom {
                TileGeom::Point => {
                    let here = |p: &P| p.iter().all(|v| (0.0..f64::from(EXTENT)).contains(v));
                    let points = f.parts.iter().map(|p| {
                        let p = grow(p).into_iter().filter(here).map(round);
                        p.collect::<Vec<_>>()
                    });
                    points.filter(|p| !p.is_empty()).collect()
                }
                TileGeom::Line => {
                    let mut lines: Vec<Vec<P>> = f.parts.iter().map(grow).collect();
                    for (axis, at, sign) in
                        [(0, hi, 1.0), (0, lo, -1.0), (1, hi, 1.0), (1, lo, -1.0)]
                    {
                        let mut next = Vec::new();
                        lines
                            .iter()
                            .for_each(|l| cut_line(l, axis, at, sign, &mut next));
                        lines = next;
                    }
                    let lines = lines.into_iter().map(|l| {
                        let mut l: Vec<_> = l.into_iter().map(round).collect();
                        l.dedup();
                        l
                    });
                    lines.filter(|l| l.len() >= 2).collect()
                }
                TileGeom::Polygon => {
                    let mut all = Vec::new();
                    for rings in f.parts.chunk_by(|_, n| geoformat::tile::signed_area(n) < 0) {
                        let rings: Vec<Vec<[i32; 2]>> = rings
                            .iter()
                            .map(|r| cut_to(&grow(r), [[lo; 2], [hi; 2]]))
                            .map(|r| r.into_iter().map(round).collect())
                            .collect();
                        all.extend(clean::polygon(rings).unwrap_or_default());
                    }
                    all
                }
            };
            if !parts.is_empty() {
                features.push(TileFeature { parts, ..f.clone() });
            }
        }
        if !features.is_empty() {
            out.layers.push(TileLayer {
                layer: l.layer,
                features,
            });
        }
    }
    out
}

/// Where a road crosses from one territory to another, for routes.
pub fn crossing(partition: &Partition, line: &[Coord]) -> Vec<(Coord, usize, usize)> {
    let mut out = Vec::new();
    let mut last = line.first().and_then(|c| partition.owner(*c));
    for w in line.windows(2) {
        let next = partition.owner(w[1]);
        if let (Some(a), Some(b)) = (last, next)
            && a != b
        {
            // Halving: the owner changes once between points so near.
            let (mut lo, mut hi) = (w[0], w[1]);
            for _ in 0..24 {
                let m = Coord::new(
                    ((i64::from(lo.lon) + i64::from(hi.lon)) / 2) as i32,
                    ((i64::from(lo.lat) + i64::from(hi.lat)) / 2) as i32,
                );
                if partition.owner(m) == Some(a) {
                    lo = m;
                } else {
                    hi = m;
                }
            }
            out.push((lo, a, b));
        }
        last = next;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::territory::contains;
    use geocore::{SourceKind, geodesy};
    use geoformat::tile::Value;

    fn square(w: f64, s: f64, e: f64, n: f64) -> Polygon {
        let c = Coord::from_degrees;
        Polygon {
            outer: vec![c(w, s), c(e, s), c(e, n), c(w, n)],
            holes: vec![],
        }
    }

    fn set(code: &str, own: &[(u64, Polygon)], limits: Polygon) -> Territory {
        Territory {
            countries: vec![code.into()],
            limits: vec![limits],
            own: own
                .iter()
                .map(|(id, p)| Country {
                    id: FeatureId::new(SourceKind::Relation, *id),
                    area: geodesy::ring_area(&p.outer),
                    polygons: vec![p.clone()],
                })
                .collect(),
        }
    }

    /// Two neighbours whose extracts overlap by half a degree on each side
    /// of the border at 10°, and a small country inside of the first.
    fn sets() -> [Territory; 3] {
        let exclave = square(2.0, 2.0, 3.0, 3.0);
        [
            set(
                "AA",
                &[
                    (1, square(0.0, 0.0, 10.0, 10.0)),
                    (3, square(5.0, 5.0, 5.2, 5.2)),
                ],
                square(-0.5, -0.5, 10.5, 10.5),
            ),
            set(
                "BB",
                &[(2, square(10.0, 0.0, 16.0, 10.0)), (2, exclave.clone())],
                square(9.5, -0.5, 16.5, 10.5),
            ),
            set(
                "CC",
                &[(3, square(5.0, 5.0, 5.2, 5.2))],
                square(4.9, 4.9, 5.3, 5.3),
            ),
        ]
    }

    fn partition(t: &[Territory]) -> Partition {
        let ids = ["aa", "bb", "cc"];
        let sets: Vec<_> = ids.iter().copied().zip(t).collect();
        Partition::new(&sets)
    }

    #[test]
    fn sets_along_a_straight_road() {
        let a = set(
            "AA",
            &[(1, square(0.0, 0.0, 10.0, 10.0))],
            square(0.0, 0.0, 10.1, 10.0),
        );
        let b = set(
            "BB",
            &[(2, square(10.0, 0.0, 20.0, 10.0))],
            square(9.9, 0.0, 20.0, 10.0),
        );
        let p = Partition::new(&[("a", &a), ("b", &b)]);
        let along = |w: f64, e: f64| BBox {
            min: Coord::from_degrees(w, 5.0),
            max: Coord::from_degrees(e, 5.0),
        };
        assert_eq!(p.sets_in(&along(9.0, 11.0)).len(), 2);
        assert_eq!(p.sets_in(&along(8.0, 9.0)), [0]);
        assert_eq!(p.sets_in(&along(5.0, 5.0)), [0]);
        assert!(p.sets_in(&along(30.0, 31.0)).is_empty());
    }

    #[test]
    fn a_place_has_one_owner() {
        let t = sets();
        let p = partition(&t);
        let at = |lon, lat| p.owner(Coord::from_degrees(lon, lat));
        assert_eq!(at(1.0, 1.0), Some(0));
        assert_eq!(at(9.99, 5.0), Some(0));
        assert_eq!(at(10.01, 5.0), Some(1));
        assert_eq!(at(2.5, 2.5), Some(1), "an exclave");
        assert_eq!(at(5.1, 5.1), Some(2), "a country with a set of its own");
        assert_eq!(at(10.2, 10.2), Some(1), "only limits: the smaller");
        assert_eq!(at(-0.2, 5.0), Some(0));
        assert_eq!(at(30.0, 5.0), None);
        // Without the small one the large one answers for it.
        let p = partition(&t[..2]);
        assert_eq!(p.owner(Coord::from_degrees(5.1, 5.1)), Some(0));
        let mut both = p.sets_at(Coord::from_degrees(9.9, 5.0));
        both.sort_unstable();
        assert_eq!(both, [0, 1]);
    }

    /// The fast answer from cells is the one of the polygons themselves.
    #[test]
    fn cells_agree_with_the_polygons() {
        let t = sets();
        let p = partition(&t);
        for i in 0..60 {
            for j in 0..60 {
                let c =
                    Coord::from_degrees(-1.03 + f64::from(i) * 0.31, -1.07 + f64::from(j) * 0.21);
                let own = |n: usize| t[n].own.iter().any(|o| contains(&o.polygons, c));
                let limits = |n: usize| contains(&t[n].limits, c);
                let want = [
                    (2, own(2)),
                    (1, own(1)),
                    (0, own(0)),
                    (2, limits(2)),
                    (1, limits(1)),
                    (0, limits(0)),
                ];
                let want = want.iter().find(|w| w.1).map(|w| w.0);
                assert_eq!(p.owner(c), want, "{i} {j}");
            }
        }
    }

    fn feature(
        layer: Layer,
        class: Class,
        id: u64,
        geom: TileGeom,
        parts: Vec<Vec<[i32; 2]>>,
    ) -> TileLayer {
        TileLayer {
            layer,
            features: vec![TileFeature {
                id: FeatureId::new(SourceKind::Way, id),
                class,
                geom,
                parts,
                attrs: vec![],
            }],
        }
    }

    fn full() -> Vec<[i32; 2]> {
        vec![[-128, -128], [4224, -128], [4224, 4224], [-128, 4224]]
    }

    /// The tile at the border on the equator side of the two neighbours.
    fn seam_tile(z: u8) -> TileId {
        TileId::containing(WorldPoint::from_coord(Coord::from_degrees(10.0, 7.0)), z)
    }

    fn content(shift: i32) -> Tile {
        Tile {
            layers: vec![
                feature(
                    Layer::Land,
                    Class::FOREST,
                    1,
                    TileGeom::Polygon,
                    vec![full()],
                ),
                feature(
                    Layer::Building,
                    Class::BUILDING,
                    2,
                    TileGeom::Polygon,
                    vec![
                        vec![[10, 10], [50, 10], [50, 50], [10, 50]],
                        vec![[4000, 10], [4050, 10], [4050, 50], [4000, 50]],
                    ],
                ),
                feature(
                    Layer::Road,
                    Class::PRIMARY,
                    3,
                    TileGeom::Line,
                    vec![vec![[-128, 2000], [4224, 2100]]],
                ),
                feature(
                    Layer::Boundary,
                    Class::COUNTRY_BORDER,
                    4,
                    TileGeom::Line,
                    vec![vec![[2000 + shift, -128], [2000 + shift, 4224]]],
                ),
                feature(
                    Layer::Place,
                    Class::VILLAGE,
                    5,
                    TileGeom::Point,
                    vec![vec![[30, 3000]], vec![[4060, 3000]]],
                ),
            ],
        }
    }

    #[test]
    fn nothing_is_drawn_twice_and_nothing_is_missing() {
        let t = sets();
        let p = partition(&t);
        let Cover::Seam(seam) = p.cover(seam_tile(10)) else {
            panic!("a tile on the border");
        };
        assert_eq!(seam.owners, [Some(1), Some(0)], "the smaller limits first");
        let m = p.merge(
            &seam,
            vec![Some(content(0)), Some(content(3))],
            Tile::default(),
            false,
        );
        let area = |layer| -> i64 {
            let l = m.layer(layer).unwrap();
            let rings = l.features.iter().flat_map(|f| &f.parts);
            rings.map(|r| geoformat::tile::signed_area(r)).sum()
        };
        assert_eq!(area(Layer::Land), 2 * 4352 * 4352);
        assert_eq!(area(Layer::Building), 2 * 40 * 40 + 2 * 50 * 40);
        let count = |layer| -> usize {
            let l = m.layer(layer).unwrap();
            l.features.iter().flat_map(|f| &f.parts).flatten().count()
        };
        assert_eq!(count(Layer::Place), 2);
        assert_eq!(m.layer(Layer::Boundary).unwrap().features.len(), 1);
        // Both halves of the road reach the seam and a little over it.
        let mut x: Vec<[i32; 2]> = m
            .layer(Layer::Road)
            .unwrap()
            .features
            .iter()
            .map(|f| [f.parts[0][0][0], f.parts[0][1][0]])
            .collect();
        x.sort_unstable();
        assert_eq!((x.len(), x[0][0], x[1][1]), (2, -128, 4224));
        assert!((4..=12).contains(&(x[0][1] - x[1][0])), "{x:?}");
    }

    #[test]
    fn tiles_of_one_owner_are_left_alone() {
        let t = sets();
        let p = partition(&t);
        let at = |lon, lat, z| {
            p.cover(TileId::containing(
                WorldPoint::from_coord(Coord::from_degrees(lon, lat)),
                z,
            ))
        };
        for z in [7, 8, 11, 14] {
            assert!(matches!(at(7.4, 7.4, z), Cover::One(Some(0))), "{z}");
            assert!(matches!(at(40.0, 40.0, z), Cover::One(None)), "{z}");
        }
        for z in 0..=5 {
            assert!(matches!(at(7.5, 7.5, z), Cover::Seam(_)), "{z}");
        }
        assert!(matches!(at(10.0, 5.0, 14), Cover::Seam(_)));
        assert!(matches!(
            partition(&[]).cover(seam_tile(3)),
            Cover::One(None)
        ));
    }

    #[test]
    fn missing_tiles_are_sea_and_coarse_borders_give_way() {
        let t = sets();
        let p = partition(&t[..1]);
        let border = |l: &str, r: &str, x: i32| {
            let mut b = feature(
                Layer::Boundary,
                Class::COUNTRY_BORDER,
                9,
                TileGeom::Line,
                vec![vec![[x, 0], [x, 4096]]],
            );
            b.features[0].attrs = vec![
                (keys::LEFT.into(), Value::Str(l.into())),
                (keys::RIGHT.into(), Value::Str(r.into())),
            ];
            b.features.remove(0)
        };
        let base = Tile {
            layers: vec![
                feature(
                    Layer::Water,
                    Class::OCEAN,
                    1,
                    TileGeom::Polygon,
                    vec![full()],
                ),
                TileLayer {
                    layer: Layer::Boundary,
                    features: vec![border("AA", "ZZ", 100), border("YY", "ZZ", 900)],
                },
            ],
        };
        assert!(p.touches(&base));
        assert_eq!(
            p.overview(base.clone())
                .layer(Layer::Boundary)
                .unwrap()
                .features
                .len(),
            1
        );
        let edge = TileId::containing(WorldPoint::from_coord(Coord::from_degrees(-0.5, 7.0)), 12);
        let Cover::Seam(seam) = p.cover(edge) else {
            panic!("the end of the limits");
        };
        assert_eq!(seam.owners, [Some(0), None]);
        let m = p.merge(&seam, vec![None, None], base, false);
        let water = &m.layer(Layer::Water).unwrap().features;
        let sum: i64 = water
            .iter()
            .flat_map(|f| &f.parts)
            .map(|r| geoformat::tile::signed_area(r))
            .sum();
        assert_eq!(sum, 2 * 4352 * 4352);
        assert_eq!(m.layer(Layer::Boundary).unwrap().features.len(), 1);
    }

    #[test]
    fn a_border_that_leaves_the_limits_has_no_gap() {
        let t = sets();
        let p = partition(&t[..1]);
        let edge = TileId::containing(WorldPoint::from_coord(Coord::from_degrees(-0.5, 7.0)), 12);
        let Cover::Seam(seam) = p.cover(edge) else {
            panic!("the end of the limits");
        };
        let line = |class, y| {
            let parts = vec![vec![[0, y], [4096, y]]];
            let mut l = feature(Layer::Boundary, class, 9, TileGeom::Line, parts);
            l.features.remove(0)
        };
        let own = Tile {
            layers: vec![TileLayer {
                layer: Layer::Boundary,
                features: vec![
                    line(Class::COUNTRY_BORDER, 1000),
                    line(Class::REGION_BORDER, 3000),
                ],
            }],
        };
        let m = p.merge(&seam, vec![Some(own), None], Tile::default(), false);
        let long = |class| {
            let l = m.layer(Layer::Boundary).unwrap();
            let f = l.features.iter().find(|f| f.class == class).unwrap();
            let x = f.parts.iter().flatten().map(|p| p[0]);
            x.clone().max().unwrap() - x.min().unwrap()
        };
        assert_eq!(long(Class::COUNTRY_BORDER), 4096);
        assert!(long(Class::REGION_BORDER) < 4000);
    }

    #[test]
    fn overview_is_magnified() {
        let base = Tile {
            layers: vec![
                feature(
                    Layer::Water,
                    Class::OCEAN,
                    1,
                    TileGeom::Polygon,
                    vec![vec![[0, 0], [2048, 0], [2048, 4096], [0, 4096]]],
                ),
                feature(
                    Layer::Place,
                    Class::COUNTRY,
                    2,
                    TileGeom::Point,
                    vec![vec![[100, 100]]],
                ),
            ],
        };
        let from = TileId {
            z: 9,
            x: 300,
            y: 200,
        };
        let to = |dx: u32, dy: u32| TileId {
            z: 11,
            x: 1200 + dx,
            y: 800 + dy,
        };
        let m = magnify(&base, from, to(1, 0));
        assert_eq!(m.layers.len(), 1);
        assert_eq!(
            m.layers[0].features[0].parts,
            [[[-128, 4224], [-128, 0], [4096, 0], [4096, 4224]]]
        );
        assert!(magnify(&base, from, to(3, 3)).is_empty());
        let m = magnify(&base, from, to(0, 0));
        assert_eq!(
            m.layer(Layer::Place).unwrap().features[0].parts,
            [[[400, 400]]]
        );
    }

    #[test]
    fn roads_cross_the_border_once() {
        let t = sets();
        let p = partition(&t);
        let line = [(9.0, 5.0), (9.7, 5.5), (10.4, 5.5), (11.0, 5.0)]
            .map(|(x, y)| Coord::from_degrees(x, y));
        let c = crossing(&p, &line);
        assert_eq!(c.len(), 1);
        assert_eq!((c[0].1, c[0].2), (0, 1));
        assert!((c[0].0.lon_deg() - 10.0).abs() < 1e-4);
    }
}
