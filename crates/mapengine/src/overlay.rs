//! User layers: routes, areas, points. Coordinates stay in f64; the GPU gets
//! a copy relative to a nearby anchor, clipped to the surroundings of the
//! view, so a route across a country is exact at street zoom.

use crate::camera::{View, World};
use crate::labels::Quad;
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
                },
            );
        }
        self.changed = true;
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
                let color = bytes(o.color);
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
                strokes(
                    &mut b,
                    o.outline_color,
                    o.outline_color,
                    [width + 2.0 * edge, 0.0],
                );
                strokes(&mut b, color, color, [width, 0.0]);
            } else {
                strokes(&mut b, color, o.outline_color, [width, edge]);
            }
        }
        Some(b)
    }

    /// Points are drawn as upright discs, above all lines.
    pub fn points(&self, view: &View, out: &mut Vec<Quad>) {
        for e in &self.entries {
            let o = &e.overlay;
            if o.kind != OverlayKind::Points {
                continue;
            }
            let r = o.width / 2.0 + o.outline;
            for w in o.parts.iter().flatten() {
                let Some(s) = view.project(*w) else { continue };
                let at = s.map(|v| v as f32);
                let far = r + 2.0;
                if at[0] < -far
                    || at[1] < -far
                    || at[0] > view.viewport.width as f32 + far
                    || at[1] > view.viewport.height as f32 + far
                {
                    continue;
                }
                out.push(Quad {
                    center: at,
                    half: [r; 2],
                    turn: [1.0, 0.0],
                    uv: [0; 4],
                    color: bytes(o.color),
                    edge: bytes(o.outline_color),
                    shape: [r, o.outline, 1.0],
                });
            }
        }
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
        o.set("x", Some(line(vec![vec![], vec![World::default()]])));
        assert!(o.rebuild(&view(7.0), None).unwrap().strokes.is_empty());
    }
}
