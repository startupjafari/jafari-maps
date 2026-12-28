//! Turns a decoded tile into arrays that go to the GPU as they are, plus the
//! sources of labels. Knows nothing about themes, zoom or language, so its
//! result lives as long as the tile. Runs in a worker thread in browsers.

use crate::cells::{self, Span};
use crate::style::{self, TUNNEL};
use crate::triangulate::{Pt, subdivide, triangulate};
use bytemuck::{Pod, Zeroable};
use geocore::varint::{self, Corrupt, Cursor};
use geocore::{Class, Layer};
use geoformat::tile::{EXTENT, Tile, TileFeature, TileGeom, keys, signed_area};
use std::collections::HashMap;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct FillVertex {
    pub pos: [i16; 2],
    pub row: u16,
    pub pad: u16,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct LineInstance {
    pub a: [i16; 2],
    pub b: [i16; 2],
    pub row: u16,
    pub flags: u16,
    /// Length of the line before `a`, tile units.
    pub start: f32,
}

/// Flags of [`LineInstance`].
pub const BUTT_START: u16 = 1;
pub const BUTT_END: u16 = 2;
pub const ONEWAY: u16 = 4;
pub const ONEWAY_BACK: u16 = 8;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct MeshVertex {
    pub pos: [i16; 2],
    /// Decimetres.
    pub height: u16,
    pub row: u16,
    /// Normal, and 127 at the top / 0 at the ground.
    pub normal: [i8; 4],
    /// The point whose height above the sea the whole building stands on.
    pub foot: [i16; 2],
}

/// One building or part of it in [`Prepared::mesh_vertices`].
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Pod, Zeroable)]
pub struct Block {
    pub id: u64,
    /// Of a part: the building whose outline it lies in, otherwise 0.
    pub owner: u64,
    pub start: u32,
    pub count: u32,
    /// Decimetres; [`UNKNOWN`] when the data has none.
    pub height: u32,
    pub pad: u32,
}

pub const UNKNOWN: u32 = u32::MAX;

/// Consecutive elements with the same drawing order.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Pod, Zeroable)]
pub struct Range {
    pub key: u32,
    pub start: u32,
    pub count: u32,
}

/// Keys of fill ranges.
pub const FILL_LAND: u32 = 0;
pub const FILL_WATER: u32 = 1;
pub const FILL_AEROWAY: u32 = 2;

/// Keys of line ranges, in drawing order.
pub const LINE_WATERWAY: u32 = 0;
pub const LINE_AEROWAY: u32 = 10;
pub const LINE_BUILDING: u32 = 11;
pub const LINE_BOUNDARY: u32 = 12;
pub const LINE_FERRY: u32 = 13;
pub const LINE_TUNNEL: u32 = 20;
pub const LINE_ROAD: u32 = 30;
pub const LINE_RAIL: u32 = 31;
/// Plus twice the level (1..=5), plus one for rails.
pub const LINE_BRIDGE: u32 = 40;

/// Index into [`LabelSource::names`].
pub const LANGS: [&str; 4] = ["", "kk", "ru", "en"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LabelSource {
    pub id: u64,
    pub class: u16,
    /// Points of a line, or a single point.
    pub points: Vec<[i16; 2]>,
    pub line: bool,
    pub names: [String; 4],
    pub reference: String,
    pub rank: i64,
    pub capital: u8,
    /// Radius of the largest circle around the point inside its area, tile
    /// units; 0 when the label is not bound to an area.
    pub room: f32,
    pub elevation: Option<i32>,
    /// Borrows the name of a larger neighbour, see [`keys::MINOR`].
    pub minor: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Prepared {
    pub fill_vertices: Vec<FillVertex>,
    pub fill_indices: Vec<u32>,
    pub fill_ranges: Vec<Range>,
    pub lines: Vec<LineInstance>,
    pub line_ranges: Vec<Range>,
    pub mesh_vertices: Vec<MeshVertex>,
    /// All roofs, then all walls.
    pub mesh_indices: Vec<u32>,
    pub roofs: u32,
    /// Where the elements of the three lists are, in their order.
    pub fill_spans: Vec<Span>,
    pub line_spans: Vec<Span>,
    pub mesh_spans: Vec<Span>,
    pub blocks: Vec<Block>,
    pub labels: Vec<LabelSource>,
    /// Polygons that could not be triangulated (hopelessly tangled input).
    pub failed_polygons: u32,
}

/// Height of a building without height data, decimetres: about two floors.
const DEFAULT_HEIGHT: i64 = 65;
/// Lines are kept this far outside the tile for the width of strokes.
const MARGIN: i32 = 64;
/// Below this zoom geometry is cut finely enough to bend around the globe.
const CURVED_ZOOM: u8 = 6;

fn small(p: Pt) -> [i16; 2] {
    p.map(|v| v.clamp(-32000, 32000) as i16)
}

struct Builder {
    out: Prepared,
    zoom: u8,
    /// (range key, rank in the range, index) → sorted before output.
    lines: Vec<(u32, u8, LineInstance)>,
    fills: Vec<(u32, u16, Vec<Pt>, Vec<u32>)>,
}

/// Outer rings with their holes.
fn polygons(f: &TileFeature) -> impl Iterator<Item = &[Vec<Pt>]> {
    let mut rest = &f.parts[..];
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let n = 1 + rest[1..]
            .iter()
            .position(|r| signed_area(r) > 0)
            .unwrap_or(rest.len() - 1);
        let (head, tail) = rest.split_at(n);
        rest = tail;
        Some(head)
    })
}

impl Builder {
    fn mesh(&mut self, rings: &[Vec<Pt>], points: &mut Vec<Pt>, indices: &mut Vec<u32>) {
        let rings: Vec<&[Pt]> = rings.iter().map(Vec::as_slice).collect();
        if !triangulate(&rings, points, indices) {
            self.out.failed_polygons += 1;
        }
    }

    fn fill(&mut self, key: u32, f: &TileFeature) {
        let Some(row) = style::row_of(f.class) else {
            return;
        };
        let (mut p, mut i) = (Vec::new(), Vec::new());
        for poly in polygons(f) {
            self.mesh(poly, &mut p, &mut i);
        }
        if self.zoom < CURVED_ZOOM {
            // Hostile coordinates must not turn into millions of pieces.
            p.iter_mut()
                .for_each(|p| *p = p.map(|v| v.clamp(-EXTENT, 2 * EXTENT)));
            subdivide(&mut p, &mut i, 512);
        }
        self.fills.push((key, row, p, i));
    }

    #[expect(clippy::too_many_arguments)]
    fn stroke(
        &mut self,
        key: u32,
        rank: u8,
        row: u16,
        parts: &[Vec<Pt>],
        flags: u16,
        butt: bool,
        closed: bool,
    ) {
        for part in parts {
            let n = part.len();
            let mut start = 0.0;
            let count = if closed { n } else { n.saturating_sub(1) };
            for k in 0..count {
                let (a, b) = (part[k], part[(k + 1) % n]);
                let d = [0, 1].map(|i| f64::from(b[i]) - f64::from(a[i]));
                let len = d[0].hypot(d[1]) as f32;
                let outside =
                    (0..2).any(|i| a[i].max(b[i]) < -MARGIN || a[i].min(b[i]) > EXTENT + MARGIN);
                if len > 0.0 && !outside {
                    let mut flags = flags;
                    if butt && k == 0 {
                        flags |= BUTT_START;
                    }
                    if butt && k + 1 == count {
                        flags |= BUTT_END;
                    }
                    let steps = if self.zoom < CURVED_ZOOM {
                        (len / 256.0).ceil()
                    } else {
                        1.0
                    };
                    let at = |t: f32| {
                        small([0, 1].map(|i| a[i] + (d[i] * f64::from(t / steps)).round() as i32))
                    };
                    for s in 0..steps as u32 {
                        let s = s as f32;
                        let line = LineInstance {
                            a: at(s),
                            b: at(s + 1.0),
                            row,
                            flags,
                            start: start + len * s / steps,
                        };
                        self.lines.push((key, rank, line));
                    }
                }
                start += len;
            }
        }
    }

    fn road(&mut self, f: &TileFeature, rail: bool) {
        let Some(row) = style::row_of(f.class) else {
            return;
        };
        let rank = style::line_rank(f.class);
        if f.geom == TileGeom::Polygon {
            // Squares and platforms mapped as areas.
            if !rail {
                self.fill(
                    FILL_LAND,
                    &TileFeature {
                        class: Class::PEDESTRIAN_AREA,
                        ..f.clone()
                    },
                );
            }
            return;
        }
        let level = f.int(keys::LEVEL).unwrap_or(0);
        let yes = |k| f.int(k).unwrap_or(0) != 0 || f.str(k).is_some();
        let (tunnel, bridge) = (yes(keys::TUNNEL), yes(keys::BRIDGE));
        let flags = match f.int(keys::ONEWAY).unwrap_or(0) {
            1.. if !rail => ONEWAY,
            ..=-1 if !rail => ONEWAY_BACK,
            _ => 0,
        };
        let (key, row) = if f.class == Class::FERRY {
            (LINE_FERRY, row)
        } else if tunnel {
            (LINE_TUNNEL, row + TUNNEL)
        } else if bridge || level > 0 {
            let level = level.clamp(1, 5) as u32;
            (LINE_BRIDGE + 2 * level + u32::from(rail), row)
        } else {
            (if rail { LINE_RAIL } else { LINE_ROAD }, row)
        };
        self.stroke(key, rank, row, &f.parts, flags, bridge || tunnel, false);
    }

    fn building(&mut self, f: &TileFeature, extrude: bool) {
        let Some(row) = style::row_of(f.class) else {
            return;
        };
        let dm = |v: i64| v.clamp(0, 30_000) as u16;
        let known = f.int(keys::HEIGHT).map_or(UNKNOWN, |v| u32::from(dm(v)));
        let first = self.out.mesh_vertices.len() as u32;
        let top = dm(f.int(keys::HEIGHT).unwrap_or(DEFAULT_HEIGHT));
        let base = dm(f.int(keys::MIN_HEIGHT).unwrap_or(0));
        let (top, base) = if extrude && top > base {
            (top, base)
        } else {
            (0, 0)
        };
        for poly in polygons(f) {
            let (mut p, mut i) = (Vec::new(), Vec::new());
            self.mesh(poly, &mut p, &mut i);
            let start = self.out.mesh_vertices.len() as u32;
            let foot = small(middle(&poly[0]));
            let v = |p: Pt, height, normal| MeshVertex {
                pos: small(p),
                height,
                row,
                normal,
                foot,
            };
            self.out
                .mesh_vertices
                .extend(p.iter().map(|&p| v(p, top, [0, 0, 127, 127])));
            self.out.mesh_indices.extend(i.iter().map(|i| start + i));
            if top > base {
                for ring in poly {
                    for k in 0..ring.len() {
                        let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
                        let d = [0, 1].map(|i| f64::from(b[i]) - f64::from(a[i]));
                        let len = d[0].hypot(d[1]);
                        if len == 0.0 {
                            continue;
                        }
                        let n = |v: f64| (v / len * 127.0).round() as i8;
                        let (nx, ny) = (n(d[1]), n(-d[0]));
                        let s = self.out.mesh_vertices.len() as u32;
                        let low = if base == 0 { 0 } else { 90 };
                        self.out.mesh_vertices.extend([
                            v(a, base, [nx, ny, 0, low]),
                            v(b, base, [nx, ny, 0, low]),
                            v(b, top, [nx, ny, 0, 127]),
                            v(a, top, [nx, ny, 0, 127]),
                        ]);
                        self.out
                            .mesh_indices
                            .extend([0, 1, 2, 0, 2, 3].map(|i| s + i));
                    }
                }
            }
        }
        self.out.blocks.push(Block {
            id: f.id.0,
            owner: 0,
            start: first,
            count: self.out.mesh_vertices.len() as u32 - first,
            height: known,
            pad: 0,
        });
        self.stroke(LINE_BUILDING, 0, row, &f.parts, 0, false, true);
    }

    fn finish(mut self, owners: &HashMap<u64, u64>) -> Prepared {
        self.fills.sort_by_key(|f| f.0);
        for (key, row, p, i) in self.fills {
            let base = self.out.fill_vertices.len() as u32;
            let start = self.out.fill_indices.len() as u32;
            self.out.fill_vertices.extend(p.iter().map(|&p| FillVertex {
                pos: small(p),
                row,
                pad: 0,
            }));
            self.out.fill_indices.extend(i.iter().map(|i| base + i));
            push_range(&mut self.out.fill_ranges, key, start, i.len() as u32);
        }
        // Areas lie above each other in their order: only neighbours of one
        // colour may change places.
        let out = &mut self.out;
        let v = &out.fill_vertices;
        for r in &out.fill_ranges {
            let part = &mut out.fill_indices[r.start as usize..(r.start + r.count) as usize];
            let mut at = r.start;
            let row = |t: &[u32; 3]| v[t[0] as usize].row;
            for run in part.as_chunks_mut().0.chunk_by_mut(|a, b| row(a) == row(b)) {
                let row = u32::from(row(&run[0]));
                cells::sort(run, at, 3, row, &mut out.fill_spans, |t| {
                    t.map(|i| v[i as usize].pos)
                });
                at += run.len() as u32 * 3;
            }
        }
        self.lines.sort_by_key(|l| (l.0, l.1, l.2.row));
        for part in self
            .lines
            .chunk_by(|a, b| (a.0, a.1, a.2.row) == (b.0, b.1, b.2.row))
        {
            let start = out.lines.len();
            out.lines.extend(part.iter().map(|l| l.2));
            push_range(
                &mut out.line_ranges,
                part[0].0,
                start as u32,
                part.len() as u32,
            );
            sort_lines(&mut out.lines[start..], start as u32, &mut out.line_spans);
        }
        // Seen from above the walls have no area, and roofs lie on each other
        // in the order of the tile: a building and its parts stay together.
        let v = &out.mesh_vertices;
        let mut homes: HashMap<u64, [[i16; 2]; 2]> = HashMap::new();
        for b in &mut out.blocks {
            let owner = owners.get(&b.id).copied().filter(|o| *o != b.id);
            b.owner = owner.unwrap_or(0);
            let own = &v[b.start as usize..(b.start + b.count) as usize];
            let [lo, hi] = homes
                .entry(owner.unwrap_or(b.id))
                .or_insert([[i16::MAX; 2], [i16::MIN; 2]]);
            for p in own {
                for k in 0..2 {
                    lo[k] = lo[k].min(p.pos[k]);
                    hi[k] = hi[k].max(p.pos[k]);
                }
            }
        }
        let places: Vec<u32> = (out.blocks.iter())
            .map(|b| cells::reach(&homes[&if b.owner == 0 { b.id } else { b.owner }]).0)
            .collect();
        let all = out.mesh_indices.as_chunks_mut::<3>().0;
        let wall = |t: &[u32; 3]| v[t[0] as usize].normal[2] <= 0;
        all.sort_by_key(wall);
        let roofs = all.partition_point(|t| !wall(t));
        out.roofs = roofs as u32 * 3;
        let (tops, sides) = all.split_at_mut(roofs);
        for (part, first) in [(tops, 0), (sides, out.roofs)] {
            cells::sort_by(part, first, 3, 0, &mut out.mesh_spans, |t| {
                let block = out.blocks.partition_point(|b| b.start <= t[0]) - 1;
                let cells = cells::reach(&t.map(|i| v[i as usize].pos)).1;
                (places[block], cells)
            });
        }
        self.out
    }
}

/// Sorts lines of one row, which start at `first`, by their cells.
pub(crate) fn sort_lines(lines: &mut [LineInstance], first: u32, spans: &mut Vec<Span>) {
    let row = lines.first().map_or(0, |l| u32::from(l.row));
    cells::sort(lines, first, 1, row, spans, |l| [l.a, l.b, l.b]);
}

/// Middle of the box around a ring.
fn middle(ring: &[Pt]) -> Pt {
    if ring.is_empty() {
        return [0; 2];
    }
    let [lo, hi] = bounds(ring);
    [0, 1].map(|i| (lo[i] + hi[i]) / 2)
}

fn push_range(ranges: &mut Vec<Range>, key: u32, start: u32, count: u32) {
    match ranges.last_mut() {
        _ if count == 0 => {}
        Some(r) if r.key == key => r.count += count,
        _ => ranges.push(Range { key, start, count }),
    }
}

/// Those of `points`, sorted by x, that are inside.
fn within<'a>(rings: &'a [Vec<Pt>], points: &'a [(Pt, u64)]) -> impl Iterator<Item = u64> + 'a {
    let [lo, hi] = rings.first().map_or([[0; 2], [-1; 2]], |r| bounds(r));
    let from = points.partition_point(|p| p.0[0] < lo[0]);
    points[from..]
        .iter()
        .take_while(move |p| p.0[0] <= hi[0])
        .filter(move |p| (lo[1]..=hi[1]).contains(&p.0[1]) && contains(rings, p.0))
        .map(|p| p.1)
}

fn bounds(ring: &[Pt]) -> [Pt; 2] {
    ring.iter()
        .fold([[i32::MAX; 2], [i32::MIN; 2]], |[lo, hi], p| {
            [
                [lo[0].min(p[0]), lo[1].min(p[1])],
                [hi[0].max(p[0]), hi[1].max(p[1])],
            ]
        })
}

fn contains(rings: &[Vec<Pt>], p: Pt) -> bool {
    let (x, y) = (f64::from(p[0]) + 0.01, f64::from(p[1]) + 0.013);
    let mut odd = false;
    for r in rings {
        for i in 0..r.len() {
            let (a, b) = (r[i].map(f64::from), r[(i + 1) % r.len()].map(f64::from));
            if (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0] {
                odd = !odd;
            }
        }
    }
    odd
}

pub(crate) fn segment_distance(p: [f64; 2], a: Pt, b: Pt) -> f64 {
    let (a, b) = (a.map(f64::from), b.map(f64::from));
    let d = [b[0] - a[0], b[1] - a[1]];
    let len2 = d[0] * d[0] + d[1] * d[1];
    squared([p[0] - a[0], p[1] - a[1]], d, len2).sqrt()
}

/// Squared distance to a segment from its start along `d`; `p` is relative to
/// the start.
fn squared(p: [f64; 2], d: [f64; 2], len2: f64) -> f64 {
    let t = if len2 == 0.0 {
        0.0
    } else {
        ((p[0] * d[0] + p[1] * d[1]) / len2).clamp(0.0, 1.0)
    };
    let e = [p[0] - d[0] * t, p[1] - d[1] * t];
    e[0] * e[0] + e[1] * e[1]
}

/// A point well inside a polygon and its distance to the edge: the best cell
/// of a coarse grid, refined around the winner.
fn roomy_point(rings: &[Vec<Pt>]) -> Option<(Pt, f32)> {
    let outer = rings.first().filter(|r| !r.is_empty())?;
    let [lo, hi] = bounds(outer).map(|p| p.map(|v| v.clamp(0, EXTENT)));
    struct Edge {
        a: [f64; 2],
        d: [f64; 2],
        len2: f64,
    }
    let edges: Vec<Edge> = rings
        .iter()
        .flat_map(|r| (0..r.len()).map(move |i| (r[i], r[(i + 1) % r.len()])))
        .map(|(a, b)| {
            let d = [0, 1].map(|i| f64::from(b[i]) - f64::from(a[i]));
            Edge {
                a: a.map(f64::from),
                d,
                len2: d[0] * d[0] + d[1] * d[1],
            }
        })
        .collect();
    let mut center = [(lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2];
    let mut half = [(hi[0] - lo[0]) / 2, (hi[1] - lo[1]) / 2];
    // Squared; negative while no point inside is known.
    let mut best = -1.0;
    let mut offer = |p: Pt, center: &mut Pt| {
        let q = p.map(f64::from);
        let mut room = f64::MAX;
        for e in &edges {
            room = room.min(squared([q[0] - e.a[0], q[1] - e.a[1]], e.d, e.len2));
            // Most points of the grid lose here, long before the last edge.
            if room <= best {
                return;
            }
        }
        if contains(rings, p) {
            (best, *center) = (room, p);
        }
    };
    offer(center, &mut center.clone());
    for _ in 0..3 {
        let from = center;
        for gy in -3..=3 {
            for gx in -3..=3 {
                let p = [
                    (from[0] + half[0] * gx * 2 / 7).clamp(lo[0], hi[0]),
                    (from[1] + half[1] * gy * 2 / 7).clamp(lo[1], hi[1]),
                ];
                offer(p, &mut center);
            }
        }
        half = half.map(|h| h / 3);
    }
    (best >= 0.0).then_some((center, best.sqrt() as f32))
}

fn names(f: &TileFeature) -> [String; 4] {
    let get = |k: &str| f.str(k).unwrap_or("").to_owned();
    [get("name"), get("name:kk"), get("name:ru"), get("name:en")]
}

fn label(f: &TileFeature) -> LabelSource {
    LabelSource {
        id: f.id.0,
        class: f.class.0,
        names: names(f),
        reference: f.str(keys::REF).unwrap_or("").to_owned(),
        // Landforms are as important as they are large.
        rank: f
            .int(if f.class.is_landform() {
                keys::DIAMETER
            } else {
                keys::RANK
            })
            .unwrap_or(0),
        capital: f.int(keys::CAPITAL).unwrap_or(0).clamp(0, 9) as u8,
        elevation: f.int(keys::ELEVATION).and_then(|v| i32::try_from(v).ok()),
        minor: f.int(keys::MINOR) == Some(1),
        ..LabelSource::default()
    }
}

/// Joins pieces of one street that meet end to end, preferring the straightest
/// continuation, so that its name has room.
fn join_lines(mut parts: Vec<Vec<Pt>>) -> Vec<Vec<Pt>> {
    // Ends of the parts, close together: they are compared again and again.
    let mut ends: Vec<[Pt; 2]> = parts.iter().map(|p| [p[0], p[p.len() - 1]]).collect();
    let mut out = Vec::new();
    while let Some(mut line) = parts.pop() {
        ends.pop();
        for _ in 0..2 {
            loop {
                let end = line[line.len() - 1];
                let before = line[line.len() - 2];
                let dir = |a: Pt, b: Pt| {
                    let d = [0, 1].map(|i| f64::from(b[i]) - f64::from(a[i]));
                    let l = d[0].hypot(d[1]).max(1e-9);
                    d.map(|v| v / l)
                };
                let d = dir(before, end);
                let mut best: Option<(f64, usize, bool)> = None;
                for (i, e) in ends.iter().enumerate() {
                    if e[0] != end && e[1] != end {
                        continue;
                    }
                    let p = &parts[i];
                    for flip in [false, true] {
                        let n = p.len();
                        let (a, b) = if flip {
                            (p[n - 1], p[n - 2])
                        } else {
                            (p[0], p[1])
                        };
                        if a == end {
                            let e = dir(a, b);
                            let cos = d[0] * e[0] + d[1] * e[1];
                            if cos > 0.3 && best.is_none_or(|b| cos > b.0) {
                                best = Some((cos, i, flip));
                            }
                        }
                    }
                }
                let Some((_, i, flip)) = best else { break };
                let mut next = parts.swap_remove(i);
                ends.swap_remove(i);
                if flip {
                    next.reverse();
                }
                line.extend(next.into_iter().skip(1));
            }
            line.reverse();
        }
        out.push(line);
    }
    out
}

fn line_labels(layers: &Tile, out: &mut Vec<LabelSource>) {
    type Key<'a> = (u16, &'a str, &'a str);
    let mut groups: HashMap<Key, (&TileFeature, Vec<Vec<Pt>>)> = HashMap::new();
    for layer in [Layer::Road, Layer::Waterway] {
        for f in layers.layer(layer).map_or(&[][..], |l| &l.features) {
            let (name, reference) = (f.str("name").unwrap_or(""), f.str(keys::REF).unwrap_or(""));
            if f.geom != TileGeom::Line || (name.is_empty() && reference.is_empty()) {
                continue;
            }
            let g = groups
                .entry((f.class.0, name, reference))
                .or_insert((f, Vec::new()));
            for p in &f.parts {
                let mut p = p.clone();
                p.dedup();
                if p.len() > 1 {
                    g.1.push(p);
                }
            }
        }
    }
    let mut groups: Vec<_> = groups.into_iter().collect();
    groups.sort_by_key(|g| g.0);
    for (_, (f, parts)) in groups {
        // Quadratic joining is only for streets of a sane size.
        let parts = if parts.len() < 400 {
            join_lines(parts)
        } else {
            parts
        };
        for p in parts {
            out.push(LabelSource {
                points: p.into_iter().map(small).collect(),
                line: true,
                ..label(f)
            });
        }
    }
}

fn point_labels(tile: &Tile, out: &mut Vec<LabelSource>) {
    for l in &tile.layers {
        let house = l.layer == Layer::Building || l.layer == Layer::Address;
        if matches!(
            l.layer,
            Layer::Road | Layer::Waterway | Layer::Rail | Layer::Boundary
        ) {
            continue;
        }
        for f in &l.features {
            let number = f.str(keys::HOUSE);
            if house && number.is_none() && f.class != Class::HOUSE_NUMBER {
                continue;
            }
            let mut s = label(f);
            let mut place = |p: Pt, room: f32| {
                // Every point belongs to exactly one tile.
                if p.iter().all(|v| (0..EXTENT).contains(v)) {
                    s.points = vec![small(p)];
                    s.room = room;
                }
            };
            match f.geom {
                TileGeom::Point => {
                    if let Some(p) = f.parts.first().and_then(|p| p.first()) {
                        place(*p, 0.0);
                    }
                }
                TileGeom::Polygon if house || !s.names[0].is_empty() => {
                    let best = polygons(f)
                        .max_by_key(|p| signed_area(&p[0]))
                        .and_then(roomy_point);
                    if let Some((p, room)) = best {
                        place(p, room);
                    }
                }
                _ => {}
            }
            if s.points.is_empty() {
                continue;
            }
            if house {
                let text = number.map_or_else(|| s.names[0].clone(), str::to_owned);
                s.names = [text, String::new(), String::new(), String::new()];
                s.class = Class::HOUSE_NUMBER.0;
                s.room = 0.0;
            }
            if s.names.iter().any(|n| !n.is_empty()) || l.layer == Layer::Poi {
                out.push(s);
            }
        }
    }
}

/// A place inside every part of a building. Outlines of buildings that are
/// described by parts stay flat: the parts carry the real shape.
fn parts_of(tile: &Tile) -> Vec<(Pt, u64)> {
    tile.layer(Layer::Building).map_or(Vec::new(), |l| {
        l.features
            .iter()
            .filter(|f| f.class == Class::BUILDING_PART)
            .filter_map(|f| {
                let p = polygons(f).next().and_then(roomy_point)?;
                Some((p.0, f.id.0))
            })
            .collect()
    })
}

pub fn prepare(zoom: u8, tile: &Tile) -> Prepared {
    // Valid tiles stay near their square. Anything far away is hostile or
    // broken, and is pulled in so that arithmetic below cannot overflow.
    const REACH: i32 = 32_000;
    let far = |t: &Tile| -> bool {
        let mut all = t
            .layers
            .iter()
            .flat_map(|l| &l.features)
            .flat_map(|f| f.parts.iter().flatten());
        all.any(|p| p.iter().any(|v| !(-REACH..=REACH).contains(v)))
    };
    if far(tile) {
        let mut t = tile.clone();
        for f in t.layers.iter_mut().flat_map(|l| &mut l.features) {
            for p in f.parts.iter_mut().flatten() {
                *p = p.map(|v| v.clamp(-REACH, REACH));
            }
        }
        return prepare(zoom, &t);
    }
    let mut b = Builder {
        out: Prepared::default(),
        zoom,
        lines: Vec::new(),
        fills: Vec::new(),
    };
    let mut parts = parts_of(tile);
    parts.sort_unstable();
    let mut owners: HashMap<u64, u64> = HashMap::new();
    for l in &tile.layers {
        for f in &l.features {
            let polygon = f.geom == TileGeom::Polygon;
            match l.layer {
                Layer::Land if polygon => b.fill(FILL_LAND, f),
                Layer::Water if polygon => b.fill(FILL_WATER, f),
                Layer::Aeroway if polygon => b.fill(FILL_AEROWAY, f),
                Layer::Waterway | Layer::Aeroway | Layer::Boundary => {
                    let Some(mut row) = style::row_of(f.class) else {
                        continue;
                    };
                    // Borders have no tunnels: the second row is for these.
                    if l.layer == Layer::Boundary && f.int(keys::DISPUTED) == Some(1) {
                        row += TUNNEL;
                    }
                    let key = match l.layer {
                        Layer::Waterway => LINE_WATERWAY,
                        Layer::Aeroway => LINE_AEROWAY,
                        _ => LINE_BOUNDARY,
                    };
                    if f.geom != TileGeom::Point {
                        let butt = l.layer == Layer::Aeroway;
                        b.stroke(
                            key,
                            style::line_rank(f.class),
                            row,
                            &f.parts,
                            0,
                            butt,
                            polygon,
                        );
                    }
                }
                Layer::Road if f.geom != TileGeom::Point => b.road(f, false),
                Layer::Rail if f.geom != TileGeom::Point => b.road(f, true),
                Layer::Building if polygon => {
                    let mut outline = false;
                    if f.class == Class::BUILDING {
                        for part in within(&f.parts, &parts) {
                            outline = true;
                            owners.entry(part).or_insert(f.id.0);
                        }
                    }
                    b.building(f, !outline);
                }
                _ => {}
            }
        }
    }
    let mut out = b.finish(&owners);
    line_labels(tile, &mut out.labels);
    point_labels(tile, &mut out.labels);
    out
}

/// Decodes the blob sent by the server and prepares it.
pub fn prepare_blob(zoom: u8, blob: &[u8]) -> geoformat::Result<Prepared> {
    Ok(prepare(zoom, &Tile::from_blob(blob)?))
}

// ---------------------------------------------- transfer between threads --

fn put_pod<T: Pod>(out: &mut Vec<u8>, v: &[T]) {
    varint::put_bytes(out, bytemuck::cast_slice(v));
}

fn get_pod<T: Pod>(c: &mut Cursor) -> Result<Vec<T>, Corrupt> {
    let b = c.bytes()?;
    if b.len() % size_of::<T>() != 0 {
        return Err(Corrupt("array size"));
    }
    let mut v = vec![T::zeroed(); b.len() / size_of::<T>()];
    bytemuck::cast_slice_mut(&mut v).copy_from_slice(b);
    Ok(v)
}

impl Prepared {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut o = Vec::with_capacity(self.gpu_bytes() + 1024);
        put_pod(&mut o, &self.fill_vertices);
        put_pod(&mut o, &self.fill_indices);
        put_pod(&mut o, &self.fill_ranges);
        put_pod(&mut o, &self.lines);
        put_pod(&mut o, &self.line_ranges);
        put_pod(&mut o, &self.mesh_vertices);
        put_pod(&mut o, &self.mesh_indices);
        put_pod(&mut o, &self.blocks);
        for spans in [&self.fill_spans, &self.line_spans, &self.mesh_spans] {
            put_pod(&mut o, spans);
        }
        varint::put(&mut o, u64::from(self.roofs));
        varint::put(&mut o, u64::from(self.failed_polygons));
        varint::put(&mut o, self.labels.len() as u64);
        for l in &self.labels {
            varint::put(&mut o, l.id);
            varint::put(&mut o, u64::from(l.class) << 1 | u64::from(l.line));
            put_pod(&mut o, &l.points);
            for n in l.names.iter().chain([&l.reference]) {
                varint::put_bytes(&mut o, n.as_bytes());
            }
            varint::put_signed(&mut o, l.rank);
            o.push(l.capital);
            o.extend(l.room.to_le_bytes());
            varint::put_signed(&mut o, l.elevation.map_or(i64::MIN, i64::from));
            o.push(u8::from(l.minor));
        }
        o
    }

    pub fn from_bytes(b: &[u8]) -> Result<Self, Corrupt> {
        let mut c = Cursor::new(b);
        let mut p = Self {
            fill_vertices: get_pod(&mut c)?,
            fill_indices: get_pod(&mut c)?,
            fill_ranges: get_pod(&mut c)?,
            lines: get_pod(&mut c)?,
            line_ranges: get_pod(&mut c)?,
            mesh_vertices: get_pod(&mut c)?,
            mesh_indices: get_pod(&mut c)?,
            blocks: get_pod(&mut c)?,
            fill_spans: get_pod(&mut c)?,
            line_spans: get_pod(&mut c)?,
            mesh_spans: get_pod(&mut c)?,
            roofs: c.varint()? as u32,
            failed_polygons: c.varint()? as u32,
            labels: Vec::new(),
        };
        let vertices = p.mesh_vertices.len() as u64;
        let within = |r: &[Range], n: usize| {
            r.iter()
                .all(|r| u64::from(r.start) + u64::from(r.count) <= n as u64)
        };
        let spans = |s: &[Span], n: usize| {
            s.iter()
                .all(|s| u64::from(s.start) + u64::from(s.count) <= n as u64)
        };
        if !spans(&p.fill_spans, p.fill_indices.len())
            || !spans(&p.line_spans, p.lines.len())
            || !spans(&p.mesh_spans, p.mesh_indices.len())
            || p.roofs as usize > p.mesh_indices.len()
            || !within(&p.fill_ranges, p.fill_indices.len())
            || !within(&p.line_ranges, p.lines.len())
            || p.fill_indices
                .iter()
                .any(|&i| i as usize >= p.fill_vertices.len())
            || p.mesh_indices
                .iter()
                .any(|&i| i as usize >= p.mesh_vertices.len())
            || (p.blocks.iter()).any(|b| u64::from(b.start) + u64::from(b.count) > vertices)
        {
            return Err(Corrupt("range"));
        }
        for _ in 0..c.count()? {
            let id = c.varint()?;
            let head = c.varint()?;
            let points: Vec<[i16; 2]> = get_pod(&mut c)?;
            if points.is_empty() {
                return Err(Corrupt("label without a point"));
            }
            let mut s = || c.str().map(str::to_owned);
            let names = [s()?, s()?, s()?, s()?];
            let reference = s()?;
            let rank = c.signed()?;
            let capital = c.u8()?;
            let room = f32::from_le_bytes(c.take(4)?.try_into().map_err(|_| Corrupt("room"))?);
            p.labels.push(LabelSource {
                id,
                class: (head >> 1) as u16,
                line: head & 1 == 1,
                points,
                names,
                reference,
                rank,
                capital,
                room,
                elevation: i32::try_from(c.signed()?).ok(),
                minor: c.u8()? == 1,
            });
        }
        Ok(p)
    }

    pub fn gpu_bytes(&self) -> usize {
        size_of_val(&self.fill_vertices[..])
            + size_of_val(&self.fill_indices[..])
            + size_of_val(&self.lines[..])
            + size_of_val(&self.mesh_vertices[..])
            + size_of_val(&self.mesh_indices[..])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geocore::{FeatureId, SourceKind};
    use geoformat::tile::{TileLayer, Value};

    fn feature(
        i: u64,
        class: Class,
        geom: TileGeom,
        parts: Vec<Vec<Pt>>,
        attrs: &[(&str, Value)],
    ) -> TileFeature {
        TileFeature {
            id: FeatureId::new(SourceKind::Way, i),
            class,
            geom,
            parts,
            attrs: attrs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), v.clone()))
                .collect(),
        }
    }

    fn square(x: i32, y: i32, s: i32) -> Vec<Pt> {
        vec![[x, y], [x + s, y], [x + s, y + s], [x, y + s]]
    }

    fn layer(layer: Layer, features: Vec<TileFeature>) -> TileLayer {
        TileLayer { layer, features }
    }

    fn sample() -> Tile {
        let s = |v: &str| Value::Str(v.into());
        let mut hole = square(1100, 1100, 100);
        hole.reverse();
        Tile {
            layers: vec![
                layer(
                    Layer::Water,
                    vec![feature(
                        1,
                        Class::LAKE,
                        TileGeom::Polygon,
                        vec![square(1000, 1000, 800), hole],
                        &[("name", s("Үлкен көл"))],
                    )],
                ),
                layer(
                    Layer::Road,
                    vec![
                        feature(
                            2,
                            Class::PRIMARY,
                            TileGeom::Line,
                            vec![vec![[0, 0], [500, 0]]],
                            &[("name", s("Абай")), (keys::ONEWAY, Value::Int(1))],
                        ),
                        feature(
                            3,
                            Class::PRIMARY,
                            TileGeom::Line,
                            vec![vec![[900, 10], [500, 0]]],
                            &[("name", s("Абай"))],
                        ),
                        feature(
                            4,
                            Class::MOTORWAY,
                            TileGeom::Line,
                            vec![vec![[0, 50], [900, 50]]],
                            &[(keys::BRIDGE, Value::Int(1)), (keys::LEVEL, Value::Int(2))],
                        ),
                        feature(
                            5,
                            Class::TERTIARY,
                            TileGeom::Line,
                            vec![vec![[5000, 50], [5000, 90]]],
                            &[],
                        ),
                    ],
                ),
                layer(
                    Layer::Building,
                    vec![
                        feature(
                            6,
                            Class::BUILDING,
                            TileGeom::Polygon,
                            vec![square(100, 100, 50)],
                            &[(keys::HEIGHT, Value::Int(300)), (keys::HOUSE, s("12/1"))],
                        ),
                        feature(
                            7,
                            Class::BUILDING_PART,
                            TileGeom::Polygon,
                            vec![square(110, 110, 20)],
                            &[(keys::HEIGHT, Value::Int(500))],
                        ),
                    ],
                ),
            ],
        }
    }

    #[test]
    fn ranges_labels_and_heights() {
        let p = prepare(14, &sample());
        assert_eq!(p.failed_polygons, 0);
        assert_eq!(
            p.fill_ranges.iter().map(|r| r.key).collect::<Vec<_>>(),
            [FILL_WATER]
        );
        // The road outside the tile is dropped.
        let keys: Vec<u32> = p.line_ranges.iter().map(|r| r.key).collect();
        assert_eq!(keys, [LINE_BUILDING, LINE_ROAD, LINE_BRIDGE + 4]);
        let bridge = p.lines[p.line_ranges[2].start as usize];
        assert_eq!(bridge.flags, BUTT_START | BUTT_END);
        // Two pieces of the street became one label line.
        let abay: Vec<_> = p.labels.iter().filter(|l| l.names[0] == "Абай").collect();
        assert_eq!(abay.len(), 1);
        assert_eq!(abay[0].points.len(), 3);
        let lake = p.labels.iter().find(|l| l.class == Class::LAKE.0).unwrap();
        assert!(lake.room > 200.0, "{}", lake.room);
        assert!(
            p.labels
                .iter()
                .any(|l| l.class == Class::HOUSE_NUMBER.0 && l.names[0] == "12/1")
        );
        // The outline with a part inside is flat, the part is extruded.
        let top = |row| {
            p.mesh_vertices
                .iter()
                .filter(|v| v.row == row)
                .map(|v| v.height)
                .max()
        };
        assert_eq!(top(style::row_of(Class::BUILDING).unwrap()), Some(0));
        assert_eq!(top(style::row_of(Class::BUILDING_PART).unwrap()), Some(500));
        // The part belongs to the building around it.
        let id = |i| FeatureId::new(SourceKind::Way, i).0;
        let blocks: Vec<_> = p.blocks.iter().map(|b| (b.id, b.owner, b.height)).collect();
        assert_eq!(blocks, [(id(6), 0, 300), (id(7), id(6), 500)]);
        let last = p.blocks[1];
        assert_eq!(p.blocks[0].count, last.start);
        assert_eq!((last.start + last.count) as usize, p.mesh_vertices.len());
        // Roofs come first, and that of the part covers its outline.
        let up: Vec<_> = (p.mesh_indices.iter())
            .map(|&i| p.mesh_vertices[i as usize].normal[2] > 0)
            .collect();
        assert_eq!(up.iter().filter(|u| **u).count(), p.roofs as usize);
        assert!(up[..p.roofs as usize].iter().all(|u| *u));
        let roofs = &p.mesh_indices[..p.roofs as usize];
        assert!(roofs.iter().is_sorted_by_key(|i| *i >= last.start));
        for (spans, n) in [
            (&p.fill_spans, p.fill_indices.len()),
            (&p.line_spans, p.lines.len()),
            (&p.mesh_spans, p.mesh_indices.len()),
        ] {
            assert_eq!(spans.iter().map(|s| s.count as usize).sum::<usize>(), n);
        }
    }

    #[test]
    fn transfer_round_trip_and_damage() {
        let p = prepare(3, &sample());
        let b = p.to_bytes();
        assert_eq!(Prepared::from_bytes(&b).unwrap(), p);
        for i in 0..b.len() {
            assert!(Prepared::from_bytes(&b[..i]).is_err());
            let mut bad = b.clone();
            bad[i] ^= 0x41;
            let _ = Prepared::from_bytes(&bad);
        }
    }

    #[test]
    fn strange_geometry_does_not_panic() {
        let far = vec![[i32::MIN, 0], [i32::MAX, i32::MIN], [5, i32::MAX]];
        for class in [
            Class::LAKE,
            Class::BUILDING,
            Class::PRIMARY,
            Class::RAILWAY,
            Class(9999),
        ] {
            for geom in [TileGeom::Point, TileGeom::Line, TileGeom::Polygon] {
                for parts in [
                    vec![],
                    vec![vec![]],
                    vec![vec![[1, 1]]],
                    vec![far.clone()],
                    vec![vec![], far.clone()],
                ] {
                    for l in Layer::ALL {
                        let f = feature(
                            1,
                            class,
                            geom,
                            parts.clone(),
                            &[
                                ("name", Value::Str("x".into())),
                                (keys::HEIGHT, Value::Int(-5)),
                            ],
                        );
                        prepare(
                            14,
                            &Tile {
                                layers: vec![layer(l, vec![f])],
                            },
                        );
                    }
                }
            }
        }
    }
}
