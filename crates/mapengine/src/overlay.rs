//! User layers: routes, areas, points. Coordinates stay in f64; the GPU gets
//! a copy relative to a nearby anchor, clipped to the surroundings of the
//! view, so a route across a country is exact at street zoom.

use crate::camera::{FAR, View, World};
use crate::cluster::{self, ALONE, Clustering, Node};
use crate::icons::Icon;
use crate::labels::{Cover, Labels, Named, Quad};
use crate::rings::{Cluster, Disc, ICON_FROM, Lone, Paint, Rings, Sprites, Stage, layout};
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

/// What differs between the parts of one overlay. Lists are empty or have an
/// entry for every point, line or polygon; entries that lack are common ones.
#[derive(Clone, Debug, Default)]
pub struct Styles {
    /// More than 1: the point is a ready group.
    pub counts: Vec<u32>,
    pub colors: Vec<[f32; 4]>,
    /// Diameters of points.
    pub widths: Vec<f32>,
    pub icons: Vec<Option<Icon>>,
    /// Of numbers and icons.
    pub ink: [f32; 4],
    /// Instead of `ink`.
    pub inks: Vec<[f32; 4]>,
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

/// Triangles of fills in world coordinates.
#[derive(Default)]
struct Mesh {
    points: Vec<World>,
    indices: Vec<u32>,
    /// Where the points of every polygon end.
    ends: Vec<usize>,
}

struct Entry {
    id: String,
    overlay: Overlay,
    styles: Styles,
    mesh: Mesh,
    /// Multiplies the opacity of the colours.
    opacity: f32,
    clusters: Option<(Clustering, Vec<Node>)>,
    rings: Option<Rings>,
    /// Of the points, empty where there is none.
    names: Vec<String>,
    names_ink: Option<[f32; 4]>,
    /// Rings on the screen; the next data of the layer take them over.
    stage: Stage,
}

impl Entry {
    fn color(&self, c: [f32; 4]) -> [f32; 4] {
        [c[0], c[1], c[2], c[3] * self.opacity]
    }

    /// Colour of a point, a line or a polygon.
    fn part_color(&self, i: usize) -> [f32; 4] {
        self.color(
            self.styles
                .colors
                .get(i)
                .copied()
                .unwrap_or(self.overlay.color),
        )
    }

    fn count(&self, i: u32) -> u32 {
        self.styles
            .counts
            .get(i as usize)
            .map_or(1, |n| (*n).max(1))
    }

    fn ink(&self, i: u32) -> [f32; 4] {
        let own = self.styles.inks.get(i as usize);
        own.copied().unwrap_or(self.styles.ink)
    }

    fn icon(&self, m: &Mark) -> Option<Icon> {
        self.icon_of(m.node.index, m.r)
            .filter(|_| !m.node.is_group())
    }

    fn icon_of(&self, index: u32, r: f32) -> Option<Icon> {
        let icons = self.styles.icons.get(index as usize);
        *icons.filter(|_| r * 2.0 >= ICON_FROM)?
    }

    /// Looks without the opacity of the overlay.
    fn lone(&self, index: u32, r: f32) -> Lone {
        let colors = self.styles.colors.get(index as usize);
        Lone {
            color: colors.copied().unwrap_or(self.overlay.color),
            edge: self.overlay.outline_color,
            ink: self.ink(index),
            outline: self.overlay.outline,
            icon: self.icon_of(index, r),
        }
    }

    /// Drawn by the stage: groups and the points that rings take in.
    fn is_staged(&self, n: &Node) -> bool {
        let rings = self.rings.as_ref();
        rings.is_some_and(|r| n.is_group() || !r.of(n.index).is_empty())
    }

    /// Rings and their points on the screen and around it. The same for the
    /// same view, so that the pointer finds what is drawn.
    fn staged(&self, view: &View) -> Vec<Cluster> {
        if self.rings.is_none() {
            return Vec::new();
        }
        let marks = self.marks(view, RING_MARGIN);
        let marks = marks.filter(|m| self.is_staged(&m.node));
        let disc = |m: Mark| Disc {
            index: m.node.index,
            world: m.node.at,
            at: m.at,
            r: if m.node.is_group() {
                m.r
            } else {
                m.r + self.overlay.outline
            },
            count: m.node.count,
        };
        layout(marks.map(disc).collect(), self.stage.taken())
    }

    /// Points and groups on the screen or `margin` pixels from it, the lowest
    /// first.
    fn marks<'a>(&'a self, view: &'a View, margin: f32) -> impl Iterator<Item = Mark> + 'a {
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
                count: self.count(index),
                index,
                from: 0,
                to: ALONE,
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
            let width = if node.is_made() {
                o.width
            } else {
                let own = self.styles.widths.get(node.index as usize);
                own.copied().unwrap_or(o.width)
            };
            let r = if node.is_group() && self.rings.is_some() {
                (width / 2.0).max(RING_LEAST)
            } else if node.is_group() {
                group_radius(width, node.count)
            } else {
                width / 2.0
            };
            let far = r + o.outline + 2.0 + margin;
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
    pub kind: OverlayKind,
    /// Of the point, the line or the polygon; `None` for a group made here.
    pub index: Option<u32>,
    pub count: u32,
    /// All points of a ring, also those it has taken in.
    pub members: Vec<u32>,
    pub at: World,
    pub min: World,
    pub max: World,
    /// First zoom at which a group falls apart.
    pub splits: Option<u8>,
}

/// Quads of points, the lowest first.
#[derive(Default)]
pub struct Marks {
    /// Below the labels of the map.
    pub points: Vec<Quad>,
    /// Points with icons, above the labels.
    pub signs: Vec<Quad>,
    /// Groups with their numbers, above everything.
    pub groups: Vec<Quad>,
}

impl Marks {
    pub fn clear(&mut self) {
        self.points.clear();
        self.signs.clear();
        self.groups.clear();
    }
}

const GROUP_TEXT: f32 = 12.0;
/// Radius with room for a number.
const RING_LEAST: f32 = 12.0;
/// Rings just out of sight take in the ones at the edge as well.
const RING_MARGIN: f32 = 100.0;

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

fn group_radius(width: f32, count: u32) -> f32 {
    // Room for the number: a digit is about 0.65 em wide.
    let text = group_text(count).len() as f32 * GROUP_TEXT * 0.65 / 2.0 + 6.0;
    let size = 12.0 + 3.0 * (count as f32).log10();
    text.max(size).max(width / 2.0)
}

#[derive(Default)]
pub struct Overlays {
    entries: Vec<Entry>,
    changed: bool,
}

fn bytes(c: [f32; 4]) -> [u8; 4] {
    c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn mesh(o: &Overlay) -> Mesh {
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
        return Mesh::default();
    }
    const GRID: f64 = (1 << 23) as f64;
    let q = GRID / span;
    let mut out = Mesh::default();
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
        let (mut points, mut indices): (Vec<Pt>, Vec<u32>) = Default::default();
        triangulate(&rings, &mut points, &mut indices);
        if span > 1.0 / 128.0 {
            // Large enough to be bent by the globe.
            subdivide(
                &mut points,
                &mut indices,
                ((GRID / span / 64.0) as i32).max(1 << 17),
            );
        }
        let base = out.points.len() as u32;
        out.indices.extend(indices.iter().map(|i| base + i));
        out.points.extend(points.iter().map(|p| World {
            x: lo[0] + f64::from(p[0]) / q,
            y: lo[1] + f64::from(p[1]) / q,
        }));
        out.ends.push(out.points.len());
    }
    out
}

/// [`View::local`] of a line or an outline as a whole. Point by point it would
/// be torn where the world ends on the other side of the centre, and lines
/// across the whole map would join the pieces.
fn unbroken(view: &View, part: &[World]) -> Vec<[f64; 2]> {
    let mut out: Vec<[f64; 2]> = Vec::with_capacity(part.len());
    let (mut min, mut max) = (f64::MAX, f64::MIN);
    for w in part {
        let mut p = view.local(*w);
        if let Some(last) = out.last() {
            p[0] -= ((p[0] - last[0]) / view.world_size).round() * view.world_size;
        }
        (min, max) = (min.min(p[0]), max.max(p[0]));
        out.push(p);
    }
    let away = ((min + max) / 2.0 / view.world_size).round() * view.world_size;
    if away != 0.0 {
        out.iter_mut().for_each(|p| p[0] -= away);
    }
    out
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
        let lies = |o: &Overlay| o.kind != OverlayKind::Points;
        // A new shape of the same layer keeps its opacity and its place.
        let old = self.entries.iter().position(|e| e.id == id);
        let old = old.map(|i| (i, self.entries.remove(i)));
        let opacity = old.as_ref().map_or(1.0, |(_, e)| e.opacity);
        // Lines and areas are built only when one of them changes: layers of
        // points come anew with every move of the map.
        self.changed |= old.as_ref().is_some_and(|(_, e)| lies(&e.overlay))
            || overlay.as_ref().is_some_and(lies);
        if let Some(overlay) = overlay {
            let mesh = if overlay.kind == OverlayKind::Fill {
                mesh(&overlay)
            } else {
                Default::default()
            };
            let (old, stage) = match old {
                Some((i, e)) => (Some((i, e.overlay.order)), e.stage),
                None => (None, Stage::default()),
            };
            let at = match old {
                Some((i, order)) if order == overlay.order => i,
                _ => self
                    .entries
                    .partition_point(|e| e.overlay.order <= overlay.order),
            };
            self.entries.insert(
                at,
                Entry {
                    id: id.to_owned(),
                    overlay,
                    styles: Styles::default(),
                    mesh,
                    opacity,
                    clusters: None,
                    rings: None,
                    names: Vec::new(),
                    names_ink: None,
                    stage,
                },
            );
        }
    }

    /// The same places in another frame of the body. `f` tells where one place
    /// is there.
    pub fn turn(&mut self, f: &dyn Fn(World) -> World) {
        for e in &mut self.entries {
            for part in &mut e.overlay.parts {
                for i in 0..part.len() {
                    part[i] = f(part[i]);
                    // Where the world ends the line goes on beside it.
                    if i > 0 && e.overlay.kind != OverlayKind::Points {
                        part[i].x -= (part[i].x - part[i - 1].x).round();
                    }
                }
            }
            if e.overlay.kind == OverlayKind::Fill {
                e.mesh = mesh(&e.overlay);
            }
            if let Some((c, nodes)) = &mut e.clusters {
                *nodes = cluster::build(&e.overlay.parts.concat(), &e.styles.counts, c);
            }
            e.stage.renew();
        }
        self.changed = true;
    }

    /// Looks of single parts; comes before [`Overlays::cluster`].
    pub fn style(&mut self, id: &str, styles: Styles) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.id == id) {
            e.styles = styles;
            self.changed |= e.overlay.kind != OverlayKind::Points;
        }
    }

    /// Names of the points, one for each; only for points. `ink`: `None` as the
    /// names of the map.
    pub fn name(&mut self, id: &str, names: Vec<String>, ink: Option<[f32; 4]>) {
        for e in self.entries.iter_mut().filter(|e| e.id == id) {
            if e.overlay.kind == OverlayKind::Points {
                (e.names, e.names_ink) = (names, ink);
                return;
            }
        }
    }

    /// Names of the points that stand alone on the screen, the most important
    /// first: those of the upper layers, in a layer as they are listed.
    pub fn named(&self, view: &View) -> Vec<Named> {
        let mut out = Vec::new();
        for e in self.entries.iter().rev() {
            if e.names.is_empty() || e.opacity <= 0.0 {
                continue;
            }
            for m in e.marks(view, 0.0) {
                if m.node.is_group() || e.is_staged(&m.node) {
                    continue;
                }
                let Some(text) = e.names.get(m.node.index as usize) else {
                    continue;
                };
                if text.trim().is_empty() {
                    continue;
                }
                out.push(Named {
                    overlay: e.id.clone(),
                    index: m.node.index,
                    text: text.trim().to_owned(),
                    world: m.node.at,
                    radius: m.r + e.overlay.outline,
                    opacity: e.opacity,
                    ink: e.names_ink,
                });
            }
        }
        out
    }

    /// What a hit of the name of a point tells: the same as one of the point.
    pub fn touched_name(&self, id: &str, index: u32) -> Option<Touched> {
        let e = self.entries.iter().find(|e| e.id == id)?;
        let at = *e.overlay.parts.iter().flatten().nth(index as usize)?;
        Some(Touched {
            overlay: e.id.clone(),
            kind: OverlayKind::Points,
            index: Some(index),
            count: 1,
            members: Vec::new(),
            at,
            min: at,
            max: at,
            splits: None,
        })
    }

    /// Shows groups instead of crowded points; only for points.
    pub fn cluster(&mut self, id: &str, c: Clustering) {
        for e in &mut self.entries {
            if e.id == id && e.overlay.kind == OverlayKind::Points {
                let points = e.overlay.parts.concat();
                e.clusters = Some((c, cluster::build(&points, &e.styles.counts, &c)));
            }
        }
    }

    /// Draws the ready groups as rings; comes after [`Overlays::style`].
    pub fn ring(&mut self, id: &str, r: Rings) {
        for e in &mut self.entries {
            if e.id == id && e.overlay.kind == OverlayKind::Points {
                e.rings = Some(r.clone());
                e.stage.renew();
            }
        }
    }

    /// Moves the rings on by `ms`. Whether another frame is due.
    pub fn animate(&mut self, view: &View, ms: f32, still: bool) -> bool {
        let mut moves = false;
        for e in &mut self.entries {
            let clusters = e.staged(view);
            let mut stage = std::mem::take(&mut e.stage);
            if let Some(rings) = &e.rings {
                let paint = Paint {
                    rings,
                    lone: &|d| e.lone(d.index, d.r - e.overlay.outline),
                    // The colours of the points are those of their signs.
                    ink: &|c| match c.is_formed() {
                        true => e.styles.ink,
                        false => e.ink(c.lead.index),
                    },
                };
                moves |= stage.step(view, &clusters, &paint, ms, still);
                e.stage = stage;
            }
        }
        moves
    }

    pub fn set_opacity(&mut self, id: &str, opacity: f32) {
        for e in self.entries.iter_mut().filter(|e| e.id == id) {
            e.opacity = opacity.clamp(0.0, 1.0);
            self.changed |= e.overlay.kind != OverlayKind::Points;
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
            let dz = view.tile_zoom - o.zoom;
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
            zoom: view.tile_zoom,
            curved: view.globe > 0.0,
            ..Built::default()
        };
        for e in &self.entries {
            let o = &e.overlay;
            if o.kind == OverlayKind::Fill && !e.mesh.indices.is_empty() {
                let base = b.vertices.len() as u32;
                let mut from = 0;
                for (i, &end) in e.mesh.ends.iter().enumerate() {
                    let color = bytes(e.part_color(i));
                    let points = &e.mesh.points[from..end];
                    b.vertices
                        .extend(unbroken(view, points).iter().map(|p| AreaVertex {
                            pos: p.map(|v| v as f32),
                            color,
                        }));
                    from = end;
                }
                let start = b.indices.len() as u32;
                b.indices.extend(e.mesh.indices.iter().map(|i| base + i));
                b.steps.push(Step::Area {
                    start,
                    count: e.mesh.indices.len() as u32,
                });
            }
            let closed = o.kind == OverlayKind::Fill;
            if o.kind == OverlayKind::Points || (closed && o.outline <= 0.0) {
                continue;
            }
            let width = if closed { o.outline } else { o.width };
            let edge_color = e.color(o.outline_color);
            let color = |i: usize| if closed { edge_color } else { e.part_color(i) };
            let edge = if closed { 0.0 } else { o.outline };
            type Paint<'a> = &'a dyn Fn(usize) -> [f32; 4];
            let strokes = |b: &mut Built, color: Paint, size: [f32; 2]| {
                let start = b.strokes.len() as u32;
                for (i, part) in o.parts.iter().enumerate() {
                    let color = bytes(color(i));
                    stroke(
                        view,
                        part,
                        closed,
                        reach * 16.0,
                        b.curved,
                        &mut b.strokes,
                        |s| Stroke {
                            color,
                            outline_color: bytes(edge_color),
                            size,
                            ..s
                        },
                    );
                }
                let count = b.strokes.len() as u32 - start;
                b.steps.push(Step::Strokes { start, count });
            };
            if edge > 0.0 && (0..o.parts.len()).all(|i| color(i)[3] >= 1.0) {
                // Opaque lines cross themselves cleanly in two passes.
                strokes(&mut b, &|_| edge_color, [width + 2.0 * edge, 0.0]);
                strokes(&mut b, &color, [width, 0.0]);
            } else {
                strokes(&mut b, &color, [width, edge]);
            }
        }
        Some(b)
    }

    /// Points are drawn as upright discs, above all lines.
    pub fn points(&self, view: &View, labels: &mut Labels, out: &mut Marks) {
        let mut sprites: Sprites = [None; Icon::ALL.len()];
        for e in &self.entries {
            let o = &e.overlay;
            if o.kind != OverlayKind::Points || e.opacity <= 0.0 {
                continue;
            }
            for m in e.marks(view, 0.0) {
                let n = &m.node;
                if e.is_staged(n) {
                    continue;
                }
                let r = m.r + o.outline;
                if !n.is_group() {
                    let look = e.lone(n.index, m.r);
                    look.draw(m.at, r, e.opacity, labels, &mut sprites, out);
                    continue;
                }
                out.groups.push(Quad {
                    center: m.at,
                    half: [r; 2],
                    turn: [1.0, 0.0],
                    uv: [0; 4],
                    color: bytes(if n.is_made() {
                        e.color(o.color)
                    } else {
                        e.part_color(n.index as usize)
                    }),
                    edge: bytes(e.color(o.outline_color)),
                    shape: [r, o.outline, 1.0],
                });
                let ink = match &e.clusters {
                    Some((c, _)) => c.text_color,
                    None => e.ink(n.index),
                };
                let text = group_text(n.count);
                let ink = bytes(e.color(ink));
                labels.number(&text, m.at, GROUP_TEXT, ink, &mut out.groups);
            }
            if let Some(r) = &e.rings {
                e.stage.draw(view, r, e.opacity, labels, &mut sprites, out);
            }
        }
    }

    /// Points large enough to hide a word.
    pub fn covered(&self, view: &View) -> Vec<Cover> {
        let shown = self
            .entries
            .iter()
            .filter(|e| e.overlay.kind == OverlayKind::Points && e.opacity > 0.3);
        shown
            .flat_map(|e| {
                // A point with a name keeps its place, however small it is.
                let named = !e.names.is_empty();
                let cover = |[x, y]: [f32; 2], r: f32, above| Cover {
                    rect: [x - r, y - r, x + r, y + r],
                    above,
                };
                let above = move |c: &Cluster| {
                    let l = &c.lead;
                    c.is_ring() || e.icon_of(l.index, l.r - e.overlay.outline).is_some()
                };
                let staged = e.staged(view).into_iter();
                let rings = staged.map(move |c| cover(c.lead.at, c.lead.r, above(&c)));
                let marks = e.marks(view, 0.0).filter(|m| !e.is_staged(&m.node));
                // Plain points lie below the labels.
                let marks = marks.map(move |m| {
                    let above = m.node.is_group() || e.icon(&m).is_some();
                    cover(m.at, m.r + e.overlay.outline, above)
                });
                let large = move |c: &Cover| named || c.rect[2] - c.rect[0] >= 12.0;
                rings.chain(marks).filter(large)
            })
            .collect()
    }

    /// What lies within `radius` of a place on the screen, the topmost first:
    /// groups, points with icons, points, then lines and areas.
    pub fn touched(&self, view: &View, at: [f32; 2], radius: f32) -> Vec<Touched> {
        let mut out: Vec<(u8, Touched)> = Vec::new();
        let ground = Pointer::new(view, at.map(f64::from));
        for e in &self.entries {
            if e.opacity <= 0.0 {
                continue;
            }
            if e.overlay.kind != OverlayKind::Points {
                if let Some(p) = &ground {
                    let hits = p.parts(view, e, f64::from(radius));
                    out.extend(hits.into_iter().map(|h| (0, h)));
                }
                continue;
            }
            for c in e.staged(view) {
                let l = c.lead;
                if (l.at[0] - at[0]).hypot(l.at[1] - at[1]) > l.r + radius {
                    continue;
                }
                let of = |f: fn(f64, f64) -> f64| {
                    c.others.iter().fold(l.world, |a, d| World {
                        x: f(a.x, d.world.x),
                        y: f(a.y, d.world.y),
                    })
                };
                let level = match e.icon_of(l.index, l.r - e.overlay.outline) {
                    _ if c.is_ring() => 3,
                    Some(_) => 2,
                    None => 1,
                };
                out.push((
                    level,
                    Touched {
                        overlay: e.id.clone(),
                        kind: OverlayKind::Points,
                        index: Some(l.index),
                        count: c.count(),
                        members: c.members().filter(|_| c.is_ring()).collect(),
                        at: l.world,
                        min: of(f64::min),
                        max: of(f64::max),
                        splits: None,
                    },
                ));
            }
            for m in e.marks(view, 0.0) {
                if e.is_staged(&m.node) {
                    continue;
                }
                let d = (m.at[0] - at[0]).hypot(m.at[1] - at[1]);
                if d > m.r + e.overlay.outline + radius {
                    continue;
                }
                let n = m.node;
                let hit = Touched {
                    overlay: e.id.clone(),
                    kind: OverlayKind::Points,
                    index: (!n.is_made()).then_some(n.index),
                    count: n.count,
                    members: Vec::new(),
                    at: n.at,
                    min: n.min,
                    max: n.max,
                    splits: n.is_made().then_some(n.to.saturating_add(1)),
                };
                let level = match e.icon(&m) {
                    _ if n.is_group() => 3,
                    Some(_) => 2,
                    None => 1,
                };
                out.push((level, hit));
            }
        }
        out.reverse();
        out.sort_by_key(|h| std::cmp::Reverse(h.0));
        out.into_iter().map(|h| h.1).collect()
    }
}

/// A place on the ground, and how the screen measures distances around it.
struct Pointer {
    at: [f64; 2],
    /// Screen offsets of one step east and one step south.
    axes: [[f64; 2]; 2],
}

impl Pointer {
    fn new(view: &View, screen: [f64; 2]) -> Option<Self> {
        let at = view.unproject_local(screen)?;
        let o = view.project_local(at)?;
        let axis = |d: [f64; 2]| {
            let p = view.project_local([at[0] + d[0], at[1] + d[1]])?;
            Some([p[0] - o[0], p[1] - o[1]])
        };
        Some(Self {
            at,
            axes: [axis([1.0, 0.0])?, axis([0.0, 1.0])?],
        })
    }

    /// From the pointer to a place on the ground, screen pixels.
    fn offset(&self, p: [f64; 2]) -> [f64; 2] {
        let d = [p[0] - self.at[0], p[1] - self.at[1]];
        [0, 1].map(|i| self.axes[0][i] * d[0] + self.axes[1][i] * d[1])
    }

    /// Nearest place of a line, and its distance on the screen.
    fn nearest(&self, line: &[[f64; 2]], closed: bool) -> Option<(f64, [f64; 2])> {
        let next = line.iter().skip(1).chain(line.first().filter(|_| closed));
        let mut best: Option<(f64, [f64; 2])> = None;
        for (a, b) in line.iter().zip(next) {
            let (p, q) = (self.offset(*a), self.offset(*b));
            let d = [q[0] - p[0], q[1] - p[1]];
            let long = d[0] * d[0] + d[1] * d[1];
            let t = if long > 0.0 {
                (-(p[0] * d[0] + p[1] * d[1]) / long).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let far = (p[0] + d[0] * t).hypot(p[1] + d[1] * t);
            if best.is_none_or(|b| far < b.0) {
                best = Some((far, [0, 1].map(|i| a[i] + (b[i] - a[i]) * t)));
            }
        }
        best
    }

    /// Even-odd rule, as the areas are filled.
    fn inside(&self, rings: &[Vec<[f64; 2]>]) -> bool {
        let p = self.at;
        let mut odd = false;
        for r in rings {
            for (a, b) in r.iter().zip(r.iter().cycle().skip(1)) {
                if (a[1] > p[1]) != (b[1] > p[1])
                    && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
                {
                    odd = !odd;
                }
            }
        }
        odd
    }

    /// Lines or polygons of an overlay under the pointer, the lowest first.
    fn parts(&self, view: &View, e: &Entry, radius: f64) -> Vec<Touched> {
        let o = &e.overlay;
        let closed = o.kind == OverlayKind::Fill;
        let mut out = Vec::new();
        let mut rest = &o.parts[..];
        let single = vec![1; if closed { 0 } else { o.parts.len() }];
        let sizes = if closed { &o.polygons } else { &single };
        for (i, n) in sizes.iter().enumerate() {
            let (part, tail) = rest.split_at((*n).min(rest.len()));
            rest = tail;
            let local: Vec<Vec<[f64; 2]>> = part.iter().map(|r| unbroken(view, r)).collect();
            let reach = if closed {
                f64::from(o.outline) / 2.0
            } else {
                f64::from(o.width) / 2.0 + f64::from(o.outline)
            } + radius;
            let near = local
                .iter()
                .filter_map(|r| self.nearest(r, closed))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            let place = if closed && self.inside(&local) {
                self.at
            } else {
                match near {
                    Some((d, p)) if d <= reach => p,
                    _ => continue,
                }
            };
            let (mut min, mut max) = (World { x: 2.0, y: 2.0 }, World { x: -1.0, y: -1.0 });
            for w in part.iter().flatten() {
                min = World {
                    x: min.x.min(w.x),
                    y: min.y.min(w.y),
                };
                max = World {
                    x: max.x.max(w.x),
                    y: max.y.max(w.y),
                };
            }
            out.push(Touched {
                overlay: e.id.clone(),
                kind: o.kind,
                index: Some(i as u32),
                count: 1,
                members: Vec::new(),
                at: view.world(place),
                min,
                max,
                splits: None,
            });
        }
        out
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
    for (i, p) in unbroken(view, part).into_iter().enumerate() {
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

    /// From afar the end of the world is near: a country that lies there stays
    /// one, whatever is in the middle.
    #[test]
    fn a_country_at_the_end_of_the_world_is_not_torn() {
        for center in [0.05, 0.3, 0.5, 0.95] {
            let mut v = view(2.0);
            v.camera.center.x = center;
            for from in [0.0, 0.4, 0.55, 0.9] {
                let ring = [[0.0, 0.3], [0.1, 0.3], [0.1, 0.4], [0.0, 0.4]];
                let ring = ring.map(|[x, y]| World { x: from + x, y });
                let l = unbroken(&v, &ring);
                let xs = || l.iter().map(|p| p[0] / v.world_size);
                let (min, max) = (xs().fold(9.0, f64::min), xs().fold(-9.0, f64::max));
                assert!(
                    (max - min - 0.1).abs() < 1e-9,
                    "{center} {from}: {min} {max}"
                );
                assert!((min + max).abs() <= 1.0 + 1e-9);
            }
        }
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
            let mut m = Marks::default();
            o.points(&view(zoom), &mut labels, &mut m);
            (m.points.len(), m.groups.len())
        };
        // Four points, one of them out of sight.
        assert_eq!(draw(&o, 9.0), (3, 0));
        o.cluster("p", GROUPS);
        // The number has one digit.
        assert_eq!(draw(&o, 9.0), (1, 2));
        assert_eq!(draw(&o, 17.0).1, 0);
        let v = view(9.0);
        let hits = o.touched(&v, [401.0, 301.0], 2.0);
        assert_eq!((hits.len(), hits[0].count, hits[0].index), (1, 2, None));
        let splits = f64::from(hits[0].splits.unwrap());
        assert!(draw(&o, splits).0 >= 2 && draw(&o, splits - 0.01).1 == 2);
        assert!(o.touched(&v, [10.0, 10.0], 2.0).is_empty());
        o.set_opacity("p", 0.0);
        assert_eq!(draw(&o, 9.0), (0, 0));
        assert!(o.touched(&v, [401.0, 301.0], 2.0).is_empty());
    }

    #[test]
    fn ready_groups_keep_their_index_and_join() {
        let c = view(10.0).camera.center;
        let near = World { x: c.x + 2e-6, ..c };
        let far = World { x: c.x + 1e-3, ..c };
        let styles = Styles {
            counts: vec![1, 40, 0],
            icons: vec![Some(Icon::Book), Some(Icon::Book), None],
            widths: vec![24.0, 60.0, 8.0],
            colors: vec![[1.0; 4], [0.0, 1.0, 0.0, 1.0]],
            ink: [1.0; 4],
            ..Styles::default()
        };
        let mut o = Overlays::default();
        o.set("p", Some(points(vec![near, far, c])));
        o.style("p", styles.clone());
        let mut labels = Labels::default();
        let mut m = Marks::default();
        o.points(&view(9.0), &mut labels, &mut m);
        assert_eq!((m.points.len(), m.signs.len(), m.groups.len()), (1, 2, 3));
        assert_eq!((m.points[0].half[0], m.signs[0].half[0]), (4.0, 12.0));
        assert_eq!(
            (m.groups[0].half[0], m.groups[0].color),
            (30.0, [0, 255, 0, 255])
        );
        let v = view(9.0);
        let at = v.project(far).unwrap().map(|v| v as f32);
        let hit = &o.touched(&v, at, 0.0)[0];
        assert_eq!((hit.index, hit.count, hit.splits), (Some(1), 40, None));
        // The point with a sign lies above the plain one.
        let hits = o.touched(&v, [400.0, 300.0], 3.0);
        assert_eq!(
            hits.iter().map(|h| h.index).collect::<Vec<_>>(),
            [Some(0), Some(2)]
        );
        // Groups made here count what the ready ones stand for.
        o.cluster("p", GROUPS);
        let hit = &o.touched(&view(1.0), [400.0, 300.0], 9.0)[0];
        assert_eq!((hit.index, hit.count), (None, 42));
    }

    #[test]
    fn lone_points_are_found_alone_and_in_a_ring() {
        let c = view(9.0).camera.center;
        let aside = |px: f64| World {
            x: c.x + px / (512.0 * 9f64.exp2()),
            ..c
        };
        let mut o = Overlays::default();
        // A ring, a point that gives way to it, and one that does not.
        o.set("p", Some(points(vec![c, aside(60.0), aside(-60.0)])));
        let styles = Styles {
            counts: vec![9, 1, 1],
            icons: vec![None, Some(Icon::Book), Some(Icon::Book)],
            widths: vec![40.0, 24.0, 24.0],
            ink: [1.0; 4],
            inks: vec![[1.0; 4], [0.0, 0.0, 0.0, 1.0], [1.0; 4]],
            ..Styles::default()
        };
        o.style("p", styles);
        let rings = Rings {
            ends: vec![1, 2, 2],
            parts: vec![(0, 9), (0, 1)],
            colors: vec![[1.0; 4]],
            ..Rings::default()
        };
        o.ring("p", rings);
        let mut labels = Labels::default();
        let mut draw = |o: &mut Overlays, zoom| {
            o.animate(&view(zoom), 0.0, true);
            let mut m = Marks::default();
            o.points(&view(zoom), &mut labels, &mut m);
            (
                m.signs.iter().map(|q| q.color).collect::<Vec<_>>(),
                m.groups.len(),
            )
        };
        let (signs, ring) = draw(&mut o, 9.0);
        assert_eq!((signs.len(), ring), (4, 4));
        assert!(
            signs.contains(&[0, 0, 0, 255]),
            "its own colour of the sign"
        );
        let hit = |o: &Overlays, zoom, x| {
            let h = o.touched(&view(zoom), [x, 300.0], 1.0);
            h.first().map(|h| (h.index, h.count, h.members.clone()))
        };
        assert_eq!(hit(&o, 9.0, 460.0), Some((Some(1), 1, vec![])));
        assert_eq!(hit(&o, 9.0, 400.0), Some((Some(0), 9, vec![0])));
        assert_eq!(o.covered(&view(9.0)).len(), 3);
        // Half as far: only the first point goes in.
        assert_eq!(draw(&mut o, 7.5).0.len(), 2);
        assert_eq!(hit(&o, 7.5, 400.0), Some((Some(0), 10, vec![0, 1])));
        assert_eq!(hit(&o, 7.5, 372.0), Some((Some(2), 1, vec![])));
        assert_eq!(o.covered(&view(7.5)).len(), 2);
        let h = &o.touched(&view(7.5), [400.0, 300.0], 1.0)[0];
        assert!((h.max.x - aside(60.0).x).abs() < 1e-12 && h.min == h.at);
    }

    #[test]
    fn points_do_not_rebuild_lines_and_keep_their_order() {
        let v = view(9.0);
        let c = v.camera.center;
        let mut o = Overlays::default();
        o.set("l", Some(line(vec![vec![c, World::default()]])));
        o.set("a", Some(points(vec![c])));
        o.set("b", Some(points(vec![c])));
        let b = o.rebuild(&v, None).unwrap();
        o.set("a", Some(points(vec![c])));
        o.set_opacity("a", 0.5);
        assert!(o.rebuild(&v, Some(&b)).is_none());
        let names = |o: &Overlays| -> Vec<String> {
            let hits = o.touched(&v, [400.0, 300.0], 1.0);
            hits.into_iter().map(|h| h.overlay).collect()
        };
        assert_eq!(names(&o), ["b", "a", "l"]);
        o.set("l", None);
        assert!(o.rebuild(&v, Some(&b)).is_some());
    }

    #[test]
    fn lines_and_areas_are_found() {
        for (projection, zoom, pitch) in [
            (Projection::Mercator, 7.0, 0.0),
            (Projection::Mercator, 7.0, 60.0),
            (Projection::Globe, 3.0, 0.0),
        ] {
            let base = view(zoom);
            let camera = Camera {
                pitch,
                bearing: 30.0,
                ..base.camera
            };
            let v = View::new(camera, base.viewport, projection);
            let at = |x, y| World::from_lnglat(74.0 + x, 47.0 + y);
            let sq = |x: f64, s: f64| vec![at(x, x), at(x + s, x), at(x + s, x + s), at(x, x + s)];
            let mut o = Overlays::default();
            let mut f = line(vec![sq(0.0, 1.0), sq(0.2, 0.3), sq(3.0, 1.0)]);
            f.kind = OverlayKind::Fill;
            f.polygons = vec![2, 1];
            o.set("f", Some(f));
            o.set(
                "l",
                Some(line(vec![vec![], vec![at(-9.0, -1.0), at(9.0, -1.0)]])),
            );
            let ask = |w: World, dy: f64| {
                let p = v.project(w).unwrap();
                let hits = o.touched(&v, [p[0] as f32, (p[1] + dy) as f32], 3.0);
                let only = hits.first().map(|h| (h.overlay.clone(), h.index));
                (only, hits.first().map(|h| h.at))
            };
            let hit = |id: &str, i| Some((id.to_owned(), Some(i)));
            assert_eq!(
                ask(at(0.7, 0.7), 0.0).0,
                hit("f", 0),
                "{projection:?} {pitch}"
            );
            assert_eq!(ask(at(3.5, 3.5), 0.0).0, hit("f", 1));
            // On the globe the hole is smaller than the radius.
            if zoom > 5.0 {
                assert_eq!(ask(at(0.35, 0.35), 0.0).0, None, "a hole");
            }
            let (l, place) = ask(at(1.0, -1.0), 0.0);
            assert_eq!(l, hit("l", 1));
            assert!((place.unwrap().y - at(1.0, -1.0).y).abs() < 1e-6);
            // Half of the width, then the radius.
            assert_eq!(ask(at(1.0, -1.0), 4.5).0, hit("l", 1));
            assert_eq!(ask(at(1.0, -1.0), 14.0).0, None);
        }
    }

    #[test]
    fn numbers_are_readable() {
        assert_eq!(group_text(7), "7");
        assert_eq!(group_text(1234), "1 234");
        assert_eq!(group_text(1_000_000), "1 000 000");
    }
}
