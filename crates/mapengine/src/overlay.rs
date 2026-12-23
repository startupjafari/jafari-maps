//! User layers: routes, areas, points. Coordinates stay in f64; the GPU gets
//! a copy relative to a nearby anchor, clipped to the surroundings of the
//! view, so a route across a country is exact at street zoom.

use crate::camera::{FAR, View, World};
use crate::cluster::{self, Clustering, Node};
use crate::labels::{Labels, Quad};
use crate::triangulate::{Pt, subdivide, triangulate};
use bytemuck::{Pod, Zeroable};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayKind {
    Line,
    /// Rings; the first one of every polygon is its outer ring.
    Fill,
    Points,
}

#[derive(Clone, Debug)]
pub struct Overlay {
    pub kind: OverlayKind,
    /// Lines, or rings of one polygon each, or lists of points.
    pub parts: Vec<Vec<World>>,
    /// For fills: number of rings in every polygon.
    pub polygons: Vec<usize>,
    pub color: [f32; 4],
    pub width: f32,
    pub outline_color: [f32; 4],
    pub outline: f32,
    pub order: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Stroke {
    pub a: [f32; 2],
    pub b: [f32; 2],
    /// Normals of the joint planes at both ends; zero for a free end.
    pub cut_a: [f32; 2],
    pub cut_b: [f32; 2],
    pub color: [u8; 4],
    pub outline_color: [u8; 4],
    /// Width and outline on each side.
    pub size: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct AreaVertex {
    pub pos: [f32; 2],
    pub color: [u8; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Area { start: u32, count: u32 },
    Strokes { start: u32, count: u32 },
}

/// Geometry around `anchor`, in pixels at `zoom`.
#[derive(Default)]
pub struct Built {
    pub anchor: World,
    pub zoom: f64,
    curved: bool,
    pub strokes: Vec<Stroke>,
    pub vertices: Vec<AreaVertex>,
    pub indices: Vec<u32>,
    pub steps: Vec<Step>,
}

struct Entry {
    id: String,
    overlay: Overlay,
    /// Triangles of fills in world coordinates.
    mesh: (Vec<World>, Vec<u32>),
    /// Multiplies the opacity of the colours.
    opacity: f32,
    clusters: Option<(Clustering, Vec<Node>)>,
}

impl Entry {
    fn color(&self, c: [f32; 4]) -> [f32; 4] {
        [c[0], c[1], c[2], c[3] * self.opacity]
    }

    /// Points and groups on the screen or close to it, the lowest first.
    fn marks<'a>(&'a self, view: &'a View) -> impl Iterator<Item = Mark> + 'a {
        let o = &self.overlay;
        let level = self
            .clusters
            .as_ref()
            .map(|(c, _)| cluster::level(view.camera.zoom, c));
        let single = o
            .parts
            .iter()
            .filter(move |_| level.is_none())
            .flatten()
            .zip(0..)
            .map(|(&at, index)| Node {
                at,
                count: 1,
                index,
                from: 0,
                to: 0,
                min: at,
                max: at,
            });
        let grouped = self
            .clusters
            .iter()
            .flat_map(|c| &c.1)
            .filter(move |n| level.is_some_and(|l| (n.from..=n.to).contains(&l)))
            .copied();
        let screen = [view.viewport.width, view.viewport.height];
        // Nothing farther than this from the centre can be on the screen:
        // spares most points of a large layer the projection.
        let reach = if view.globe > 0.0 {
            f64::MAX
        } else {
            (screen[0].hypot(screen[1]) + 600.0) * (1.0 + FAR * view.camera.pitch.min(1.0))
        };
        single.chain(grouped).filter_map(move |node| {
            let p = view.local(node.at);
            if p[0].abs() > reach || p[1].abs() > reach {
                return None;
            }
            let at = view.project(node.at)?.map(|v| v as f32);
            let r = if node.is_group() {
                group_radius(o, node.count)
            } else {
                o.width / 2.0
            };
            let far = r + o.outline + 2.0;
            let inside = |i: usize| at[i] >= -far && at[i] <= screen[i] as f32 + far;
            (inside(0) && inside(1)).then_some(Mark { node, at, r })
        })
    }
}

/// A point or a group on the screen.
struct Mark {
    node: Node,
    at: [f32; 2],
    /// Without the outline.
    r: f32,
}

/// What the application learns about an overlay under the pointer.
#[derive(Clone, Debug, PartialEq)]
pub struct Touched {
    pub overlay: String,
    /// Of the point; of the first one for a group.
    pub index: u32,
    pub count: u32,
    pub at: World,
    pub min: World,
    pub max: World,
    /// First zoom at which a group falls apart.
    pub splits: Option<u8>,
}

const GROUP_TEXT: f32 = 12.0;

/// `12 345`: digits read the same in every language of the map.
fn group_text(count: u32) -> String {
    let digits = count.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

fn group_radius(o: &Overlay, count: u32) -> f32 {
    // Room for the number: a digit is about 0.65 em wide.
    let text = group_text(count).len() as f32 * GROUP_TEXT * 0.65 / 2.0 + 6.0;
    let size = 12.0 + 3.0 * (count as f32).log10();
    text.max(size).max(o.width / 2.0)
}

#[derive(Default)]
pub struct Overlays {
    entries: Vec<Entry>,
    changed: bool,
}

fn bytes(c: [f32; 4]) -> [u8; 4] {
    c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn mesh(o: &Overlay) -> (Vec<World>, Vec<u32>) {
    let all = || o.parts.iter().flatten();
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for w in all() {
        for (i, v) in [w.x, w.y].into_iter().enumerate() {
            lo[i] = lo[i].min(v);
            hi[i] = hi[i].max(v);
        }
    }
    let span = (hi[0] - lo[0]).max(hi[1] - lo[1]);
    if !span.is_finite() || span <= 0.0 {
        return (Vec::new(), Vec::new());
    }
    const GRID: f64 = (1 << 23) as f64;
    let q = GRID / span;
    let mut points: Vec<Pt> = Vec::new();
    let mut indices = Vec::new();
    let mut rest = &o.parts[..];
    for n in &o.polygons {
        let (rings, tail) = rest.split_at((*n).min(rest.len()));
        rest = tail;
        let rings: Vec<Vec<Pt>> = rings
            .iter()
            .map(|r| {
                r.iter()
                    .map(|w| [((w.x - lo[0]) * q) as i32, ((w.y - lo[1]) * q) as i32])
                    .collect()
            })
            .collect();
        let rings: Vec<&[Pt]> = rings.iter().map(Vec::as_slice).collect();
        triangulate(&rings, &mut points, &mut indices);
    }
    if span > 1.0 / 128.0 {
        // Large enough to be bent by the globe.
        subdivide(
            &mut points,
            &mut indices,
            ((GRID / span / 64.0) as i32).max(1 << 17),
        );
    }
    let world = points
        .iter()
        .map(|p| World {
            x: lo[0] + f64::from(p[0]) / q,
            y: lo[1] + f64::from(p[1]) / q,
        })
        .collect();
    (world, indices)
}

/// Part of a segment inside the square of half side `r` around the origin.
fn clip(a: [f64; 2], b: [f64; 2], r: f64) -> Option<([f64; 2], [f64; 2])> {
    let d = [b[0] - a[0], b[1] - a[1]];
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for i in 0..2 {
        if d[i].abs() < 1e-12 {
            if a[i].abs() > r {
                return None;
            }
            continue;
        }
        let (p, q) = ((-r - a[i]) / d[i], (r - a[i]) / d[i]);
        t0 = t0.max(p.min(q));
        t1 = t1.min(p.max(q));
    }
    let at = |t: f64| [a[0] + d[0] * t, a[1] + d[1] * t];
    (t0 < t1).then(|| (at(t0), at(t1)))
}

impl Overlays {
    pub fn set(&mut self, id: &str, overlay: Option<Overlay>) {
        // A new shape of the same layer keeps its opacity.
        let old = self.entries.iter().find(|e| e.id == id);
        let opacity = old.map_or(1.0, |e| e.opacity);
        self.entries.retain(|e| e.id != id);
        if let Some(overlay) = overlay {
            let mesh = if overlay.kind == OverlayKind::Fill {
                mesh(&overlay)
            } else {
                Default::default()
            };
            let at = self
                .entries
                .partition_point(|e| e.overlay.order <= overlay.order);
            self.entries.insert(
                at,
                Entry {
                    id: id.to_owned(),
                    overlay,
                    mesh,
                    opacity,
                    clusters: None,
                },
            );
        }
        self.changed = true;
    }

    /// Shows groups instead of crowded points; only for points.
    pub fn cluster(&mut self, id: &str, c: Clustering) {
        for e in &mut self.entries {
            if e.id == id && e.overlay.kind == OverlayKind::Points {
                let points = e.overlay.parts.concat();
                e.clusters = Some((c, cluster::build(&points, &c)));
            }
        }
    }

    pub fn set_opacity(&mut self, id: &str, opacity: f32) {
        for e in self.entries.iter_mut().filter(|e| e.id == id) {
            e.opacity = opacity.clamp(0.0, 1.0);
            self.changed = true;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// New geometry when the old one no longer fits the view.
    pub fn rebuild(&mut self, view: &View, old: Option<&Built>) -> Option<Built> {
        let reach = view.viewport.width.max(view.viewport.height);
        let fits = old.is_some_and(|o| {
            let d = view.local(o.anchor);
            let dz = view.camera.zoom - o.zoom;
            (-0.7..1.0).contains(&dz)
                && d[0].hypot(d[1]) < reach * 2.0
                && o.curved == (view.globe > 0.0)
        });
        if fits && !self.changed {
            return None;
        }
        self.changed = false;
        let mut b = Built {
            anchor: view.camera.center,
            zoom: view.camera.zoom,
            curved: view.globe > 0.0,
            ..Built::default()
        };
        for e in &self.entries {
            let o = &e.overlay;
            if o.kind == OverlayKind::Fill && !e.mesh.1.is_empty() {
                let base = b.vertices.len() as u32;
                let color = bytes(e.color(o.color));
                b.vertices.extend(e.mesh.0.iter().map(|w| AreaVertex {
                    pos: view.local(*w).map(|v| v as f32),
                    color,
                }));
                let start = b.indices.len() as u32;
                b.indices.extend(e.mesh.1.iter().map(|i| base + i));
                b.steps.push(Step::Area {
                    start,
                    count: e.mesh.1.len() as u32,
                });
            }
            let closed = o.kind == OverlayKind::Fill;
            if o.kind == OverlayKind::Points || (closed && o.outline <= 0.0) {
                continue;
            }
            let (color, width) = if closed {
                (o.outline_color, o.outline)
            } else {
                (o.color, o.width)
            };
            let (color, edge_color) = (e.color(color), e.color(o.outline_color));
            let edge = if closed { 0.0 } else { o.outline };
            let strokes = |b: &mut Built, color, edge_color, size: [f32; 2]| {
                let start = b.strokes.len() as u32;
                for part in &o.parts {
                    stroke(
                        view,
                        part,
                        closed,
                        reach * 16.0,
                        b.curved,
                        &mut b.strokes,
                        |s| Stroke {
                            color: bytes(color),
                            outline_color: bytes(edge_color),
                            size,
                            ..s
                        },
                    );
                }
                let count = b.strokes.len() as u32 - start;
                b.steps.push(Step::Strokes { start, count });
            };
            if edge > 0.0 && color[3] >= 1.0 {
                // Opaque lines cross themselves cleanly in two passes.
                strokes(&mut b, edge_color, edge_color, [width + 2.0 * edge, 0.0]);
                strokes(&mut b, color, color, [width, 0.0]);
            } else {
                strokes(&mut b, color, edge_color, [width, edge]);
            }
        }
        Some(b)
    }

    /// Points are drawn as upright discs, above all lines. Groups go to
    /// `groups`, each with its number: above the labels of the map.
    pub fn points(
        &self,
        view: &View,
        labels: &mut Labels,
        points: &mut Vec<Quad>,
        groups: &mut Vec<Quad>,
    ) {
        for e in &self.entries {
            let o = &e.overlay;
            if o.kind != OverlayKind::Points || e.opacity <= 0.0 {
                continue;
            }
            let (color, edge) = (bytes(e.color(o.color)), bytes(e.color(o.outline_color)));
            for m in e.marks(view) {
                let r = m.r + o.outline;
                let disc = Quad {
                    center: m.at,
                    half: [r; 2],
                    turn: [1.0, 0.0],
                    uv: [0; 4],
                    color,
                    edge,
                    shape: [r, o.outline, 1.0],
                };
                match &e.clusters {
                    Some((c, _)) if m.node.is_group() => {
                        groups.push(disc);
                        let ink = bytes(e.color(c.text_color));
                        labels.number(&group_text(m.node.count), m.at, GROUP_TEXT, ink, groups);
                    }
                    _ => points.push(disc),
                }
            }
        }
    }

    /// Points and groups within `radius` of a place on the screen, the
    /// topmost first.
    pub fn touched(&self, view: &View, at: [f32; 2], radius: f32) -> Vec<Touched> {
        let mut out: Vec<(bool, Touched)> = Vec::new();
        for e in &self.entries {
            if e.overlay.kind != OverlayKind::Points || e.opacity <= 0.0 {
                continue;
            }
            for m in e.marks(view) {
                let d = (m.at[0] - at[0]).hypot(m.at[1] - at[1]);
                if d > m.r + e.overlay.outline + radius {
                    continue;
                }
                let n = m.node;
                let hit = Touched {
                    overlay: e.id.clone(),
                    index: n.index,
                    count: n.count,
                    at: n.at,
                    min: n.min,
                    max: n.max,
                    splits: n.is_group().then_some(n.to.saturating_add(1)),
                };
                out.push((n.is_group(), hit));
            }
        }
        out.reverse();
        out.sort_by_key(|h| !h.0);
        out.into_iter().map(|h| h.1).collect()
    }
}

fn stroke(
    view: &View,
    part: &[World],
    closed: bool,
    reach: f64,
    curved: bool,
    out: &mut Vec<Stroke>,
    make: impl Fn(Stroke) -> Stroke,
) {
    let mut pts: Vec<[f64; 2]> = Vec::with_capacity(part.len());
    for (i, w) in part.iter().enumerate() {
        let p = view.local(*w);
        // Points closer than a fraction of a pixel add nothing.
        let near = pts
            .last()
            .is_some_and(|q| (p[0] - q[0]).hypot(p[1] - q[1]) < 0.35);
        if !near {
            pts.push(p);
        } else if i + 1 == part.len() && pts.len() > 1 {
            pts.pop();
            pts.push(p);
        }
    }
    if closed && pts.len() > 2 {
        let (a, b) = (pts[0], pts[pts.len() - 1]);
        if (a[0] - b[0]).hypot(a[1] - b[1]) < 0.35 {
            pts.pop();
        }
        pts.push(pts[0]);
    }
    if pts.len() == 1 && !closed {
        return;
    }
    let dir = |i: usize| -> Option<[f64; 2]> {
        let (a, b) = (pts.get(i)?, pts.get(i + 1)?);
        let d = [b[0] - a[0], b[1] - a[1]];
        let l = d[0].hypot(d[1]);
        (l > 0.0).then(|| [d[0] / l, d[1] / l])
    };
    let joint = |p: Option<[f64; 2]>, q: Option<[f64; 2]>| -> [f32; 2] {
        let (Some(p), Some(q)) = (p, q) else {
            return [0.0; 2];
        };
        let n = [p[0] + q[0], p[1] + q[1]];
        let l = n[0].hypot(n[1]);
        // A hairpin has no useful joint plane.
        if l < 0.2 {
            [0.0; 2]
        } else {
            [(n[0] / l) as f32, (n[1] / l) as f32]
        }
    };
    let last = pts.len().saturating_sub(2);
    for i in 0..pts.len().saturating_sub(1) {
        let (a, b) = (pts[i], pts[i + 1]);
        let Some((ca, cb)) = clip(a, b, reach) else {
            continue;
        };
        let before = if i > 0 {
            dir(i - 1)
        } else if closed {
            dir(last)
        } else {
            None
        };
        let after = if i < last {
            dir(i + 1)
        } else if closed {
            dir(0)
        } else {
            None
        };
        let straight = joint(dir(i), dir(i));
        let cut_a = if ca == a {
            joint(before, dir(i))
        } else {
            straight
        };
        let cut_b = if cb == b {
            joint(dir(i), after)
        } else {
            straight
        };
        let len = (cb[0] - ca[0]).hypot(cb[1] - ca[1]);
        let n = if curved {
            (len / 48.0).ceil().clamp(1.0, 4096.0) as usize
        } else {
            1
        };
        let at = |k: usize| [0, 1].map(|j| (ca[j] + (cb[j] - ca[j]) * k as f64 / n as f64) as f32);
        for k in 0..n {
            out.push(make(Stroke {
                a: at(k),
                b: at(k + 1),
                cut_a: if k == 0 { cut_a } else { straight },
                cut_b: if k + 1 == n { cut_b } else { straight },
                color: [0; 4],
                outline_color: [0; 4],
                size: [0.0; 2],
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{Camera, Padding, Projection, Viewport};

    fn view(zoom: f64) -> View {
        let vp = Viewport {
            width: 800.0,
            height: 600.0,
            ratio: 1.0,
            padding: Padding::default(),
        };
        View::new(
            Camera {
                center: World::from_lnglat(74.0, 47.0),
                zoom,
                bearing: 0.0,
                pitch: 0.0,
            },
            vp,
            Projection::Mercator,
        )
    }

    fn line(parts: Vec<Vec<World>>) -> Overlay {
        Overlay {
            kind: OverlayKind::Line,
            polygons: Vec::new(),
            parts,
            color: [1.0; 4],
            width: 5.0,
            outline_color: [0.0; 4],
            outline: 0.0,
            order: 0,
        }
    }

    #[test]
    fn a_very_long_segment_is_exact_near_the_view() {
        let v = view(20.0);
        // Passes exactly through the centre of the view.
        let c = v.camera.center;
        let part = vec![
            World {
                x: c.x - 0.05,
                y: c.y - 0.02,
            },
            World {
                x: c.x + 0.05,
                y: c.y + 0.02,
            },
        ];
        let mut o = Overlays::default();
        o.set("r", Some(line(vec![part])));
        let b = o.rebuild(&v, None).unwrap();
        let s = b.strokes[0];
        let d = [s.b[0] - s.a[0], s.b[1] - s.a[1]].map(f64::from);
        let off = (f64::from(s.a[0]) * d[1] - f64::from(s.a[1]) * d[0]) / d[0].hypot(d[1]);
        assert!(off.abs() < 0.01, "{off}");
        assert!(o.rebuild(&v, Some(&b)).is_none());
        assert!(o.rebuild(&view(18.0), Some(&b)).is_some());
    }

    #[test]
    fn fills_with_holes_and_order() {
        let sq = |a: f64, s: f64| {
            [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]
                .map(|(x, y)| World::from_lnglat(74.0 + a + x * s, 47.0 + a + y * s))
                .to_vec()
        };
        let mut f = line(vec![sq(0.0, 1.0), sq(0.2, 0.3), sq(3.0, 1.0)]);
        f.kind = OverlayKind::Fill;
        f.polygons = vec![2, 1];
        f.order = 5;
        let mut o = Overlays::default();
        o.set("f", Some(f));
        o.set("l", Some(line(vec![sq(0.0, 1.0)])));
        let b = o.rebuild(&view(7.0), None).unwrap();
        assert!(matches!(
            b.steps[..],
            [Step::Strokes { .. }, Step::Area { .. }]
        ));
        o.set("f", None);
        o.set("l", None);
        assert!(o.is_empty() && o.rebuild(&view(7.0), Some(&b)).unwrap().steps.is_empty());
        // Degenerate input.
        o.cluster("none", GROUPS);
        o.set("x", Some(line(vec![vec![], vec![World::default()]])));
        assert!(o.rebuild(&view(7.0), None).unwrap().strokes.is_empty());
    }

    const GROUPS: Clustering = Clustering {
        radius: 48.0,
        max_zoom: 16,
        min_points: 2,
        text_color: [1.0; 4],
    };

    fn points(list: Vec<World>) -> Overlay {
        Overlay {
            kind: OverlayKind::Points,
            width: 10.0,
            ..line(vec![list])
        }
    }

    #[test]
    fn groups_are_drawn_and_found() {
        let c = view(10.0).camera.center;
        let near = World { x: c.x + 2e-6, ..c };
        let far = World { x: c.x + 1e-3, ..c };
        let mut o = Overlays::default();
        o.set("p", Some(points(vec![c, near, far, World::default()])));
        let mut labels = Labels::default();
        let mut draw = |o: &Overlays, zoom| {
            let (mut p, mut g) = (vec![], vec![]);
            o.points(&view(zoom), &mut labels, &mut p, &mut g);
            (p.len(), g.len())
        };
        // Four points, one of them out of sight.
        assert_eq!(draw(&o, 9.0), (3, 0));
        o.cluster("p", GROUPS);
        // The number has one digit.
        assert_eq!(draw(&o, 9.0), (1, 2));
        assert_eq!(draw(&o, 17.0).1, 0);
        let v = view(9.0);
        let hits = o.touched(&v, [401.0, 301.0], 2.0);
        assert_eq!((hits.len(), hits[0].count, hits[0].index), (1, 2, 0));
        let splits = f64::from(hits[0].splits.unwrap());
        assert!(draw(&o, splits).0 >= 2 && draw(&o, splits - 0.01).1 == 2);
        assert!(o.touched(&v, [10.0, 10.0], 2.0).is_empty());
        o.set_opacity("p", 0.0);
        assert_eq!(draw(&o, 9.0), (0, 0));
        assert!(o.touched(&v, [401.0, 301.0], 2.0).is_empty());
    }

    #[test]
    fn numbers_are_readable() {
        assert_eq!(group_text(7), "7");
        assert_eq!(group_text(1234), "1 234");
        assert_eq!(group_text(1_000_000), "1 000 000");
    }
}
