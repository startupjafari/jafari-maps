//! Labels: choosing, placing without collisions, fading, laying out.
//!
//! Placement runs a few times per second; between runs the chosen labels are
//! only projected again, so they stick to the map while it moves.

use crate::camera::{View, World};
use crate::cover::{Piece, local_rect};
use crate::icons::Icon;
use crate::prepare::LabelSource;
use crate::style::{self, Group, LabelStyle, Look, SCENE, Surface, Weight};
use crate::text::{ATLAS, Atlas, EM, Fonts, Shaped, Sprite, Symbol, wrap};
use bytemuck::{Pod, Zeroable};
use geocore::body::{legible, legible_minor};
use geocore::{Class, Layer};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Language {
    Kk = 1,
    Ru = 2,
    En = 3,
}

/// One screen-aligned quad: a glyph, an icon or a rounded box.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Quad {
    /// CSS pixels.
    pub center: [f32; 2],
    pub half: [f32; 2],
    /// Cosine and sine of the rotation.
    pub turn: [f32; 2],
    /// Atlas pixels.
    pub uv: [u16; 4],
    pub color: [u8; 4],
    pub edge: [u8; 4],
    /// Glyph: field range in CSS pixels, halo width (0 = the glyph itself), 0.
    /// Box: corner radius, edge width, 1.
    /// Arc around the top of a disc, `turn` moves its middle: half of its
    /// angle, thickness, 2. Above π: the whole ring.
    pub shape: [f32; 3],
}

impl Quad {
    /// An icon of `side` pixels around `at`.
    pub fn icon(sp: &Sprite, at: [f32; 2], side: f32, color: [u8; 4]) -> Self {
        let k = side / EM;
        let half = [2, 3].map(|i| f32::from(sp.rect[i]) * k / 2.0);
        Self {
            center: [0, 1].map(|i| at[i] + (sp.offset[i] - 0.5) * side + half[i]),
            half,
            turn: [1.0, 0.0],
            uv: sp.rect,
            color,
            edge: [0; 4],
            shape: [2.0 * crate::sdf::SPREAD * k, 0.0, 0.0],
        }
    }
}

fn bytes(c: [f32; 4], alpha: f32) -> [u8; 4] {
    let q = |v: f32| (v * 255.0).round() as u8;
    [q(c[0]), q(c[1]), q(c[2]), q(c[3] * alpha)]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Center,
    Right,
    Left,
    Below,
    Above,
}

pub type Rect = [f32; 4];

/// Screen index of taken rectangles.
struct Grid {
    cells: HashMap<(i32, i32), Vec<Rect>>,
}

impl Grid {
    const CELL: f32 = 64.0;

    fn each(r: &Rect, mut f: impl FnMut((i32, i32)) -> bool) -> bool {
        let c = r.map(|v| (v / Self::CELL).floor() as i32);
        (c[1]..=c[3]).any(|y| (c[0]..=c[2]).any(|x| f((x, y))))
    }

    fn free(&self, r: &Rect) -> bool {
        !Self::each(r, |c| {
            self.cells.get(&c).is_some_and(|v| {
                v.iter()
                    .any(|o| r[0] < o[2] && o[0] < r[2] && r[1] < o[3] && o[1] < r[3])
            })
        })
    }

    fn take(&mut self, r: Rect) {
        Self::each(&r, |c| {
            self.cells.entry(c).or_default().push(r);
            false
        });
    }

    /// Taken rectangles that may touch `r`; one of them may come twice.
    fn near(&self, r: &Rect) -> Vec<Rect> {
        let mut out = Vec::new();
        Self::each(r, |c| {
            out.extend(self.cells.get(&c).into_iter().flatten().copied());
            false
        });
        out.retain(|o| crosses(o, r));
        out
    }
}

/// A mark of an overlay on the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cover {
    pub rect: Rect,
    /// Drawn over the labels: a word under it cannot be read.
    pub above: bool,
}

fn crosses(a: &Rect, b: &Rect) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

/// The name of a point of an overlay.
#[derive(Clone, Debug)]
pub struct Named {
    pub overlay: String,
    pub index: u32,
    pub text: String,
    pub world: World,
    /// Of the point with its outline, pixels.
    pub radius: f32,
    pub opacity: f32,
    /// `None`: as the names of the map.
    pub ink: Option<[f32; 4]>,
}

/// What stands on the map besides the names of its tiles.
#[derive(Default)]
pub struct Besides<'a> {
    /// They come first, in this order, and the names of the map step aside.
    pub named: Vec<Named>,
    pub far: Option<Far<'a>>,
}

/// Names from the tiles of another frame of the body.
pub struct Far<'a> {
    /// Of that frame.
    pub view: &'a View,
    pub tiles: Vec<(Piece, &'a [Arc<LabelSource>])>,
    /// Where a place is in the frame of the map; `None` when the tiles of the
    /// map have it themselves.
    pub turn: &'a dyn Fn(World) -> Option<World>,
}

/// Of names of overlays.
static NAMED: LabelStyle = LabelStyle {
    class: Class(0),
    min_zoom: 0.0,
    max_zoom: 99.0,
    size: &[(0.0, 12.0)],
    weight: Weight::Medium,
    ink: [0xf1f5fb, 0x1b2638],
    order: 0,
    upper: false,
    tracking: 0.0,
    icon: None,
    group: Group::Labels,
};

/// Of a label that belongs to an overlay.
struct Owner {
    overlay: String,
    index: u32,
    opacity: f32,
    ink: Option<[f32; 4]>,
}

enum Anchor {
    Point(World),
    /// Along a line: tile corner, world units per tile unit, distance from
    /// the start in tile units.
    Line {
        source: Arc<LabelSource>,
        corner: World,
        unit: f64,
        at: f32,
        /// `at` as the line itself gives it, before marks pushed the name.
        home: f32,
    },
}

struct Label {
    key: u64,
    style: &'static LabelStyle,
    /// Size relative to the style.
    grow: f32,
    class: Class,
    id: u64,
    name: String,
    lines: Vec<Arc<Shaped>>,
    anchor: Anchor,
    side: Side,
    /// Farther from the dot than usual, to step out of a mark that covers it.
    push: f32,
    /// Only the icon found room.
    icon_only: bool,
    kind: Kind,
    /// (order, rank) and text identity for repeats.
    order: (u16, i64),
    text: u64,
    opacity: f32,
    shown: bool,
    owner: Option<Owner>,
    /// Rectangles on the screen in the last frame, for picking.
    rects: Vec<Rect>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Text,
    /// Text beside a dot (settlements at low zoom).
    Dot,
    Icon(Icon),
    /// Icon without a plate.
    Bare(Icon),
    Shield,
    /// Beside a point of an overlay of this radius, which is drawn elsewhere.
    Beside(f32),
}

pub struct Hit {
    pub id: u64,
    pub class: Class,
    pub name: String,
    pub world: World,
}

#[derive(Default)]
pub struct Quads {
    pub plates: Vec<Quad>,
    pub halos: Vec<Quad>,
    pub glyphs: Vec<Quad>,
}

/// What the placer needs to know about the map around it.
pub struct Scene<'a> {
    pub view: &'a View,
    pub look: &'a Look,
    pub language: Language,
    /// Marks of overlays: names step out of them or stay away.
    pub marks: &'a [Cover],
}

#[derive(Default)]
pub struct Labels {
    pub fonts: Fonts,
    pub atlas: Atlas,
    labels: Vec<Label>,
}

const LINE_HEIGHT: f32 = 1.16;
/// Baseline below the visual middle of a line, em.
const BASELINE: f32 = 0.36;
const PLATE: f32 = 18.0;
const FADE_MS: f32 = 200.0;
/// Labels may start this far outside the screen, so they do not pop in.
const MARGIN: f32 = 80.0;
/// A name farther from its dot does not look like the name of it.
const MAX_PUSH: f32 = 24.0;
/// People. Beside the place of a smaller country is another one.
const LARGE_COUNTRY: i64 = 3_000_000;
/// Diameter, metres.
const LARGE_CRATER: i64 = 100_000;
/// The farthest step of the name of a country.
const MAX_NUDGE: f32 = 20.0;
/// A step of a street name along its street, away from a mark.
const SLIDE: f32 = 70.0;
/// Sharper bends make a name hard to read, cosine.
const STRAIGHT: f32 = 0.86;

fn hash(parts: &[&[u8]]) -> u64 {
    // FNV-1a: stable between runs, good enough for identity of labels.
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in parts.iter().flat_map(|p| p.iter().chain(&[0xff])) {
        h = (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3);
    }
    h
}

fn half_height(size: f32, lines: usize) -> f32 {
    size * (LINE_HEIGHT * lines as f32 - 0.12) / 2.0
}

impl LabelSource {
    /// How much larger, how many steps earlier and how many zooms later than
    /// its class: "city" covers both a capital and a town of a thousand people.
    fn importance(&self, class: Class) -> (f32, u16, f32) {
        match (class, self.capital, self.rank) {
            (Class::CITY, 1, _) => (1.3, 8, 0.0),
            (Class::CITY, _, 1_000_000..) => (1.15, 6, 0.0),
            (Class::CITY, 2, _) => (1.0, 4, 0.0),
            (Class::CITY, _, 100_000..) => (1.0, 0, 0.0),
            // Zero: the population is not known.
            (Class::CITY, _, 0) => (1.0, 0, 0.0),
            (Class::CITY, _, 30_000..) => (0.9, 0, 1.5),
            (Class::CITY, _, _) => (0.85, 0, 2.5),
            _ => (1.0, 0, 0.0),
        }
    }
}

impl Label {
    fn gap(&self) -> f32 {
        match self.kind {
            Kind::Icon(_) => PLATE / 2.0 + 4.0,
            Kind::Bare(_) => 9.0,
            Kind::Dot => 7.0 + self.push,
            Kind::Beside(r) => r + 4.0 + self.push,
            Kind::Text => self.push,
            Kind::Shield => 0.0,
        }
    }

    /// Names that give the reader the way about: they are better half covered
    /// than absent. Others under a mark are only noise around it.
    fn vital(&self) -> bool {
        matches!(
            self.class,
            Class::COUNTRY | Class::REGION | Class::CITY | Class::TOWN
        )
    }

    /// A small landform: where there is no room beside a mark, it is the name
    /// to go. One finds the way on the Moon by the seas and the large craters.
    fn yields(&self) -> bool {
        let large = match self.class {
            Class::MARE | Class::OCEANUS => true,
            Class::CRATER => self.order.1 >= LARGE_CRATER,
            _ => false,
        };
        self.class.is_landform() && !large
    }

    fn size(&self, zoom: f32) -> f32 {
        style::at(self.style.size, zoom) * self.grow
    }

    /// Text rectangle relative to the anchor.
    fn text_rect(&self, side: Side, size: f32) -> Rect {
        let w = self.lines.iter().map(|l| l.width).fold(0.0, f32::max) * size;
        let h = half_height(size, self.lines.len());
        let g = self.gap();
        match side {
            Side::Center => [-w / 2.0, -h, w / 2.0, h],
            Side::Right => [g, -h, g + w, h],
            Side::Left => [-g - w, -h, -g, h],
            Side::Below => [-w / 2.0, g, w / 2.0, g + 2.0 * h],
            Side::Above => [-w / 2.0, -g - 2.0 * h, w / 2.0, -g],
        }
    }

    /// The side where no mark covers the name, with the least step away from
    /// the dot. `None` where there is no such side: the name stays covered.
    fn step_aside<'a>(
        &mut self,
        sides: impl Iterator<Item = &'a Side>,
        size: f32,
        marks: &[Rect],
        free: impl Fn(Rect) -> bool,
    ) -> Option<Side> {
        let mut best: Option<(f32, Side)> = None;
        for &side in sides {
            self.push = 0.0;
            // Past one mark there may be another.
            for _ in 0..3 {
                let r = self.text_rect(side, size);
                let step = marks
                    .iter()
                    .filter(|m| crosses(m, &r))
                    .map(|m| match side {
                        Side::Right => m[2] - r[0],
                        Side::Left => r[2] - m[0],
                        Side::Above => r[3] - m[1],
                        _ => m[3] - r[1],
                    })
                    .fold(0.0, f32::max);
                if step == 0.0 || side == Side::Center {
                    if step == 0.0 && free(r) && best.is_none_or(|b| self.push < b.0) {
                        best = Some((self.push, side));
                    }
                    break;
                }
                self.push += step + 0.5;
                if self.push > MAX_PUSH {
                    break;
                }
            }
        }
        self.push = best.map_or(0.0, |b| b.0);
        best.map(|b| b.1)
    }

    /// Moves a name without a dot off its place by as little as makes it free
    /// of `taken`, names already placed relative to it. A country is large
    /// enough for that, and Poland must not vanish because of Germany.
    fn nudge(&mut self, size: f32, taken: &[Rect]) -> Option<Side> {
        let [w, n, e, s] = self.text_rect(Side::Center, size);
        let ways = [
            (Side::Above, [0.0, -1.0]),
            (Side::Below, [0.0, 1.0]),
            (Side::Right, [1.0, 0.0]),
            (Side::Left, [-1.0, 0.0]),
        ];
        let mut best: Option<(f32, Side)> = None;
        for (side, [x, y]) in ways {
            // Every step leaves at least one name behind.
            let mut d = 0.0;
            while d <= MAX_NUDGE && best.is_none_or(|b| d < b.0) {
                let r = [w + x * d, n + y * d, e + x * d, s + y * d];
                let step = taken
                    .iter()
                    .filter(|t| crosses(t, &r))
                    .map(|t| match side {
                        Side::Right => t[2] - r[0],
                        Side::Left => r[2] - t[0],
                        Side::Above => r[3] - t[1],
                        _ => t[3] - r[1],
                    })
                    .fold(0.0, f32::max);
                if step == 0.0 {
                    best = Some((d, side));
                    break;
                }
                d += step + 0.5;
            }
        }
        let (d, side) = best?;
        // `push` counts from a name that ends where its place is.
        self.push = match side {
            Side::Right | Side::Left => d - e,
            _ => d - s,
        };
        Some(side)
    }

    fn icon_rect(&self) -> Option<Rect> {
        let r = match self.kind {
            Kind::Icon(_) => PLATE / 2.0 + 1.0,
            Kind::Bare(_) => 7.0,
            Kind::Dot => 4.0,
            _ => return None,
        };
        Some([-r, -r, r, r])
    }
}

/// Glyph centres and directions along a polyline on the screen.
struct Along {
    /// The anchor on the ground.
    foot: [f64; 2],
    glyphs: Vec<([f32; 2], [f32; 2])>,
    /// Sharpest turn between neighbouring glyphs, cosine.
    bend: f32,
}

fn lay_along(
    view: &View,
    source: &LabelSource,
    corner: World,
    unit: f64,
    at: f32,
    text: &Shaped,
    size: f32,
) -> Option<Along> {
    let base = {
        // The corner already belongs to the right copy of the world.
        let dx = corner.x - view.camera.center.x;
        [
            dx * view.world_size,
            (corner.y - view.camera.center.y) * view.world_size,
        ]
    };
    let scale = unit * view.world_size;
    let screen = |p: [f32; 2]| {
        let l = [0, 1].map(|i| base[i] + f64::from(p[i]) * scale);
        view.project_local(l).map(|s| [s[0] as f32, s[1] as f32])
    };
    let pts: &[[i16; 2]] = &source.points;
    let f = |i: usize| pts[i].map(f32::from);
    // The segment that holds the anchor.
    let (mut seg, mut before) = (0, 0.0);
    let mut len = 0.0;
    for i in 0..pts.len() - 1 {
        let (a, b) = (f(i), f(i + 1));
        len = (b[0] - a[0]).hypot(b[1] - a[1]);
        seg = i;
        if before + len >= at {
            break;
        }
        before += len;
    }
    let t = if len > 0.0 {
        ((at - before) / len).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (a, b) = (f(seg), f(seg + 1));
    let middle = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
    let foot = [0, 1].map(|i| base[i] + f64::from(middle[i]) * scale);
    let middle = screen(middle)?;
    // Screen path long enough on both sides, with distances from the anchor.
    let need = text.width * size / 2.0 + size * 2.0;
    let walk = |ids: &mut dyn Iterator<Item = usize>| -> Option<Path> {
        let mut out = vec![(middle, 0.0)];
        let (mut last, mut d) = (middle, 0.0);
        for i in ids {
            let p = screen(f(i))?;
            let step = (p[0] - last[0]).hypot(p[1] - last[1]);
            if step < 0.01 {
                continue;
            }
            d += step;
            out.push((p, d));
            last = p;
            if d >= need {
                return Some(out);
            }
        }
        (d >= need - size * 1.9).then_some(out)
    };
    let forward = walk(&mut (seg + 1..pts.len()))?;
    let back = walk(&mut (0..=seg).rev())?;
    // Meanders smaller than a letter would throw the letters about.
    let (middle, forward, back) = smooth(&forward, &back, size)?;
    let point = |s: f32| -> [f32; 2] {
        let (path, s) = if s >= 0.0 { (&forward, s) } else { (&back, -s) };
        let i = path
            .partition_point(|p| p.1 <= s)
            .clamp(1, path.len().max(2) - 1);
        let (Some(a), Some(b)) = (path.get(i - 1), path.get(i)) else {
            return middle;
        };
        let t = (s - a.1) / (b.1 - a.1).max(1e-6);
        [
            a.0[0] + (b.0[0] - a.0[0]) * t,
            a.0[1] + (b.0[1] - a.0[1]) * t,
        ]
    };
    let half = text.width * size / 2.0;
    let length = |p: &Path| p.last().map_or(0.0, |p| p.1);
    if length(&forward) < half || length(&back) < half {
        return None;
    }
    let (l, r) = (point(-half), point(half));
    // Text always reads left to right, and bottom to top when vertical.
    let flip = if (r[0] - l[0]).abs() > 2.0 {
        r[0] < l[0]
    } else {
        r[1] > l[1]
    };
    let sign = if flip { -1.0 } else { 1.0 };
    let mut out = Along {
        foot,
        glyphs: Vec::with_capacity(text.glyphs.len()),
        bend: 1.0,
    };
    for (i, (_, x)) in text.glyphs.iter().enumerate() {
        let end = text.glyphs.get(i + 1).map_or(text.width, |g| g.1);
        let mid = ((x + end) / 2.0 * size - half) * sign;
        // Directions are averaged over a letter, which rounds off corners.
        let w = size * 0.55;
        let (p, q) = (point(mid - w), point(mid + w));
        let d = [(q[0] - p[0]) * sign, (q[1] - p[1]) * sign];
        let n = d[0].hypot(d[1]).max(1e-6);
        let d = [d[0] / n, d[1] / n];
        if let Some((_, e)) = out.glyphs.last() {
            let e: &[f32; 2] = e;
            out.bend = out.bend.min(d[0] * e[0] + d[1] * e[1]);
        }
        let c = point(mid);
        // Pull towards the averaged chord as well.
        let c = [
            (c[0] * 2.0 + p[0] + q[0]) / 4.0,
            (c[1] * 2.0 + p[1] + q[1]) / 4.0,
        ];
        out.glyphs.push((c, d));
    }
    Some(out)
}

type Path = Vec<([f32; 2], f32)>;

/// Averages a path over a window of a few letters and measures it again.
/// The path is given as its two halves from the middle outwards.
fn smooth(forward: &Path, back: &Path, size: f32) -> Option<([f32; 2], Path, Path)> {
    let all: Path = back
        .iter()
        .skip(1)
        .rev()
        .map(|p| (p.0, -p.1))
        .chain(forward.iter().copied())
        .collect();
    let (from, to) = (all.first()?.1, all.last()?.1);
    let step = size * 0.6;
    let at = |s: f32| -> [f32; 2] {
        let i = all.partition_point(|p| p.1 <= s).clamp(1, all.len() - 1);
        let (a, b) = (all[i - 1], all[i]);
        let t = ((s - a.1) / (b.1 - a.1).max(1e-6)).clamp(0.0, 1.0);
        [
            a.0[0] + (b.0[0] - a.0[0]) * t,
            a.0[1] + (b.0[1] - a.0[1]) * t,
        ]
    };
    if all.len() < 2 {
        return None;
    }
    let mean = |s: f32| {
        // Near an end the window shrinks on both sides, so the end stays.
        let r = (size * 1.8).min(s - from).min(to - s).max(0.0);
        let mut m = [0.0; 2];
        for k in -4..=4 {
            let p = at(s + r * k as f32 / 4.0);
            m = [m[0] + p[0] / 9.0, m[1] + p[1] / 9.0];
        }
        m
    };
    let middle = mean(0.0);
    let half = |sign: f32, end: f32| {
        let mut out = vec![(middle, 0.0)];
        let (mut last, mut d, mut s) = (middle, 0.0, step);
        while s < end + step {
            let p = mean(sign * s.min(end));
            d += (p[0] - last[0]).hypot(p[1] - last[1]);
            out.push((p, d));
            last = p;
            s += step;
        }
        out
    };
    Some((middle, half(1.0, to), half(-1.0, -from)))
}

type MakeLabel<'a> = dyn Fn(u64, String, Vec<Arc<Shaped>>, Anchor, Kind, (u16, i64)) -> Label + 'a;

impl Labels {
    pub fn clear(&mut self) {
        self.labels.clear();
    }

    /// The same places in another frame of the body, see [`crate::overlay::Overlays::turn`].
    /// Names along lines are laid anew.
    pub fn turn(&mut self, f: &dyn Fn(World) -> World) {
        self.labels.retain_mut(|l| match &mut l.anchor {
            Anchor::Point(w) => {
                *w = f(*w);
                true
            }
            Anchor::Line { .. } => false,
        });
    }

    pub fn count(&self) -> usize {
        self.labels.iter().filter(|l| l.shown).count()
    }

    fn name<'a>(&self, s: &'a LabelSource, lang: Language) -> Option<&'a str> {
        const LOCAL: usize = 0;
        let cyrillic = |n: &str| n.chars().any(|c| ('\u{400}'..='\u{52f}').contains(&c));
        // A Kazakh name equal to the local one is left out of the tile, so the
        // local one goes first. But "EESTI" is not a Kazakh name: a place
        // abroad is read more easily in Russian, the way Kazakh borrows it.
        // Of countries only one is called in Kazakh by itself: "Србија" is not.
        let own = |n: &str| n.chars().any(|c| "әғқңөұүһі".contains(c));
        let class = Class(s.class);
        let abroad = lang == Language::Kk
            && class.layer() == Some(Layer::Place)
            && !match class {
                Class::COUNTRY => own(&s.names[LOCAL].to_lowercase()),
                _ => cyrillic(&s.names[LOCAL]),
            };
        let order = if abroad {
            [1, 2, LOCAL, 3, 1]
        } else {
            [lang as usize, LOCAL, 2, 3, 1]
        };
        order
            .iter()
            .map(|&i| s.names[i].trim())
            .find(|n| !n.is_empty() && self.fonts.can_draw(n))
    }

    /// Chooses labels for the current view. Tiles come with their labels.
    pub fn place(&mut self, scene: &Scene, tiles: &[(Piece, &[Arc<LabelSource>])]) {
        self.place_with(scene, tiles, Besides::default());
    }

    pub fn place_with(
        &mut self,
        scene: &Scene,
        tiles: &[(Piece, &[Arc<LabelSource>])],
        besides: Besides,
    ) {
        let view = scene.view;
        let zoom = view.camera.zoom as f32;
        let mut old: HashMap<u64, (f32, Side, f32)> = HashMap::new();
        for l in &self.labels {
            let slide = match l.anchor {
                Anchor::Line { at, home, .. } => at - home,
                Anchor::Point(_) => 0.0,
            };
            old.insert(l.key, (l.opacity, l.side, slide));
        }
        let mut list: Vec<Label> = Vec::new();
        for (piece, sources) in tiles {
            for s in *sources {
                self.candidates(scene, piece, s, &mut list);
            }
        }
        if let Some(far) = &besides.far {
            self.far_candidates(scene, far, &mut list);
        }
        for (i, n) in besides.named.into_iter().enumerate() {
            list.push(self.named(n, i));
        }
        list.sort_by(|a, b| {
            let seen = |l: &Label| !old.contains_key(&l.key);
            (a.order.0, -a.order.1, seen(a), a.key).cmp(&(b.order.0, -b.order.1, seen(b), b.key))
        });
        let mut grid = Grid {
            cells: HashMap::new(),
        };
        // Marks near a name to step out of, and those that hide what is below.
        let mut marks = Grid {
            cells: HashMap::new(),
        };
        let mut over = Grid {
            cells: HashMap::new(),
        };
        for m in scene.marks {
            marks.take(m.rect);
            if m.above {
                over.take(m.rect);
            }
        }
        let mut used: HashMap<u64, Vec<[f32; 2]>> = HashMap::new();
        let mut keys = std::collections::HashSet::new();
        let (w, h) = (view.viewport.width as f32, view.viewport.height as f32);
        let mut chosen: Vec<Label> = Vec::new();
        for mut l in list {
            if chosen.len() >= 700 || keys.contains(&l.key) {
                continue;
            }
            let size = l.size(zoom);
            let vital = l.vital();
            let mut slid = None;
            let accepted = match &l.anchor {
                Anchor::Point(world) => {
                    let Some(p) = view.project_local(view.local(*world)) else {
                        continue;
                    };
                    let at = [p[0] as f32, p[1] as f32];
                    if at[0] < -MARGIN
                        || at[1] < -MARGIN
                        || at[0] > w + MARGIN
                        || at[1] > h + MARGIN
                        || view.haze(p[2]) > 0.35
                    {
                        continue;
                    }
                    let apart = match l.kind {
                        Kind::Shield => 240.0,
                        _ if l.style.group == Group::Transit => 90.0,
                        _ if l.class.layer() == Some(Layer::Poi) => 60.0,
                        _ => 24.0,
                    };
                    let near = |q: &[f32; 2]| (q[0] - at[0]).hypot(q[1] - at[1]) < apart;
                    if used.get(&l.text).is_some_and(|v| v.iter().any(near)) {
                        continue;
                    }
                    let shift = |r: Rect, pad: f32| {
                        [
                            at[0] + r[0] - pad,
                            at[1] + r[1] - pad,
                            at[0] + r[2] + pad,
                            at[1] + r[3] + pad,
                        ]
                    };
                    let pad = match l.class.layer() {
                        Some(Layer::Poi) => 4.0,
                        Some(Layer::Place) => 6.0,
                        _ => 2.5,
                    };
                    let icon = l.icon_rect().map(|r| shift(r, 2.0));
                    if icon.is_some_and(|r| !grid.free(&r)) || view.hidden(view.local(*world)) {
                        continue;
                    }
                    // The mark tells more than the place under it.
                    let bare = l.icon_rect().is_none_or(|r| over.free(&shift(r, -2.0)));
                    if !vital && !bare {
                        continue;
                    }
                    let sides: &[Side] = match l.kind {
                        Kind::Icon(_) => &[Side::Right, Side::Left, Side::Below],
                        Kind::Bare(_) => &[Side::Below, Side::Right, Side::Left],
                        Kind::Dot | Kind::Beside(_) => {
                            &[Side::Right, Side::Left, Side::Above, Side::Below]
                        }
                        Kind::Text
                            if l.class.layer() == Some(Layer::Place) || l.class.is_landform() =>
                        {
                            &[Side::Center, Side::Above, Side::Below]
                        }
                        _ => &[Side::Center],
                    };
                    // The side of the last time comes first: labels do not jump.
                    let last = old.get(&l.key).map(|o| o.1).filter(|s| sides.contains(s));
                    let steps = matches!(l.kind, Kind::Dot | Kind::Text | Kind::Beside(_))
                        && sides.len() > 1;
                    let aside = if steps && !l.lines.is_empty() {
                        // Marks near the name, relative to the dot.
                        let near = shift([-300.0, -80.0, 300.0, 80.0], 0.0);
                        let marks: Vec<Rect> = marks
                            .near(&near)
                            .into_iter()
                            .map(|m| [m[0] - at[0], m[1] - at[1], m[2] - at[0], m[3] - at[1]])
                            .collect();
                        // A name without a dot stands on its place if it can.
                        let first = (l.kind == Kind::Text).then_some(&Side::Center);
                        let order = first.into_iter().chain(&last).chain(sides);
                        l.step_aside(order, size, &marks, |r| grid.free(&shift(r, pad)))
                    } else {
                        None
                    };
                    let (yields, crowd) = (l.yields(), &marks);
                    let fit = aside.or_else(|| {
                        // Only the usual places of a name are left.
                        let usual = match l.kind {
                            Kind::Text => &sides[..1],
                            _ => sides,
                        };
                        let mut all = last.iter().filter(|s| usual.contains(s)).chain(usual);
                        let free = |s: &&Side| {
                            let r = l.text_rect(**s, size);
                            // On another point a name would be read as its one.
                            l.owner.is_none()
                                && !l.lines.is_empty()
                                && grid.free(&shift(r, pad))
                                && (vital || over.free(&shift(r, 0.0)))
                                && (!yields || crowd.free(&shift(r, 0.0)))
                        };
                        all.find(free).copied()
                    });
                    let fit = fit.or_else(|| {
                        let large = l.class == Class::COUNTRY && l.order.1 >= LARGE_COUNTRY;
                        if !large || l.lines.is_empty() {
                            return None;
                        }
                        let r = l.text_rect(Side::Center, size);
                        let taken: Vec<Rect> = grid
                            .near(&shift(r, MAX_NUDGE + pad))
                            .into_iter()
                            // Lines may be close, but two names in one line
                            // would be read as one.
                            .map(|t| {
                                [
                                    t[0] - at[0] - pad,
                                    t[1] - at[1],
                                    t[2] - at[0] + pad,
                                    t[3] - at[1],
                                ]
                            })
                            .collect();
                        l.nudge(size, &taken)
                    });
                    match fit {
                        Some(s) => {
                            l.side = s;
                            grid.take(shift(l.text_rect(s, size), pad));
                            if l.owner.is_some() {
                                // The names of the map step out of it as out
                                // of a mark, with room for their widest edge.
                                marks.take(shift(l.text_rect(s, size), pad + 6.5));
                            }
                        }
                        None if matches!(l.kind, Kind::Icon(_))
                            && (l.lines.is_empty() || zoom > l.style.min_zoom + 0.7) =>
                        {
                            l.icon_only = true;
                        }
                        None => continue,
                    }
                    if let Some(r) = icon {
                        grid.take(r);
                    }
                    used.entry(l.text).or_default().push(at);
                    true
                }
                Anchor::Line {
                    source,
                    corner,
                    unit,
                    at,
                    home,
                } => {
                    let text = &l.lines[0];
                    let lay = |at| lay_along(view, source, *corner, *unit, at, text, size);
                    let box_of = |g: &([f32; 2], [f32; 2])| {
                        let r = size * 0.62 + 1.5;
                        [g.0[0] - r, g.0[1] - r, g.0[0] + r, g.0[1] + r]
                    };
                    let bare = |a: &Along| a.glyphs.iter().all(|g| over.free(&box_of(g)));
                    let mut found = lay(*at);
                    if !scene.marks.is_empty() {
                        // Along the street the name slides out from under a
                        // mark; where it stood the last time comes first.
                        let step = SLIDE / (*unit * view.world_size) as f32;
                        let was = old.get(&l.key).map_or(0.0, |o| o.2);
                        let tries = [was, 0.0, step, -step, 2.0 * step, -2.0 * step];
                        let free = tries.into_iter().find_map(|d| {
                            let a = lay(home + d).filter(|a| a.bend >= STRAIGHT && bare(a))?;
                            Some((home + d, a))
                        });
                        found = free.map(|(at, a)| {
                            slid = Some(at);
                            a
                        });
                    }
                    let Some(a) = found else {
                        continue;
                    };
                    let Some(m) = a.glyphs.get(a.glyphs.len() / 2) else {
                        continue;
                    };
                    if a.bend < STRAIGHT
                        || m.0[0] < -MARGIN
                        || m.0[1] < -MARGIN
                        || m.0[0] > w + MARGIN
                        || m.0[1] > h + MARGIN
                    {
                        continue;
                    }
                    let near = |q: &[f32; 2]| (q[0] - m.0[0]).hypot(q[1] - m.0[1]) < 260.0;
                    if used.get(&l.text).is_some_and(|v| v.iter().any(near)) {
                        continue;
                    }
                    let rects: Vec<Rect> = a.glyphs.iter().map(box_of).collect();
                    if !rects.iter().all(|r| grid.free(r)) || view.hidden(a.foot) {
                        continue;
                    }
                    rects.into_iter().for_each(|r| grid.take(r));
                    used.entry(l.text).or_default().push(m.0);
                    true
                }
            };
            if accepted {
                if let (Some(to), Anchor::Line { at, .. }) = (slid, &mut l.anchor) {
                    *at = to;
                }
                keys.insert(l.key);
                l.opacity = old.get(&l.key).map_or(0.0, |o| o.0);
                l.shown = true;
                chosen.push(l);
            }
        }
        // The rejected ones fade out where they are.
        for mut l in self.labels.drain(..) {
            if !keys.contains(&l.key) && l.opacity > 0.0 {
                l.shown = false;
                chosen.push(l);
            }
        }
        self.labels = chosen;
    }

    fn named(&mut self, n: Named, order: usize) -> Label {
        let fonts = &mut self.fonts;
        let style = &NAMED;
        let mut width = |t: &str| fonts.shape(t, style.weight, style.tracking).width;
        let parts = wrap(&n.text, &mut width, 11.0);
        let index = n.index.to_le_bytes();
        Label {
            key: hash(&[n.overlay.as_bytes(), &index, n.text.as_bytes()]),
            style,
            grow: 1.0,
            class: style.class,
            id: 0,
            // Two of one name in one layer are two things.
            text: hash(&[n.overlay.as_bytes(), &index]),
            lines: parts
                .iter()
                .map(|t| fonts.shape(t, style.weight, style.tracking))
                .collect(),
            name: n.text,
            anchor: Anchor::Point(n.world),
            side: Side::Right,
            push: 0.0,
            icon_only: false,
            kind: Kind::Beside(n.radius),
            order: (0, -(order as i64)),
            opacity: 0.0,
            shown: true,
            owner: Some(Owner {
                overlay: n.overlay,
                index: n.index,
                opacity: n.opacity,
                ink: n.ink,
            }),
            rects: Vec::new(),
        }
    }

    fn far_candidates(&mut self, scene: &Scene, far: &Far, out: &mut Vec<Label>) {
        let there = Scene {
            view: far.view,
            look: scene.look,
            language: scene.language,
            marks: scene.marks,
        };
        let mut list = Vec::new();
        for (piece, sources) in &far.tiles {
            for s in sources.iter().filter(|s| !s.line) {
                self.candidates(&there, piece, s, &mut list);
            }
        }
        out.extend(list.into_iter().filter_map(|mut l| {
            let Anchor::Point(w) = l.anchor else {
                return None;
            };
            l.anchor = Anchor::Point((far.turn)(w)?);
            Some(l)
        }));
    }

    fn candidates(
        &mut self,
        scene: &Scene,
        piece: &Piece,
        s: &Arc<LabelSource>,
        out: &mut Vec<Label>,
    ) {
        let view = scene.view;
        let zoom = view.camera.zoom as f32;
        let class = Class(s.class);
        let Some(style) = style::label_style(class) else {
            return;
        };
        let on = scene.look.has(style.group)
            && scene.look.class_alpha(class) > 0.0
            && (scene.look.has(Group::Labels) || style.icon.is_some())
            && (class != Class::HOUSE_NUMBER || scene.look.has(Group::Buildings));
        if !on || s.points.is_empty() {
            return;
        }
        let (origin, side) = local_rect(view, piece.place);
        let scale = side / 4096.0;
        let n = f64::from(1u32 << piece.place.id.z);
        let corner = World {
            x: f64::from(piece.place.id.x) / n + f64::from(piece.place.wrap),
            y: f64::from(piece.place.id.y) / n,
        };
        let unit = 1.0 / n / 4096.0;
        let inside = |p: [f32; 2]| {
            p[0] >= piece.clip[0]
                && p[1] >= piece.clip[1]
                && p[0] < piece.clip[2]
                && p[1] < piece.clip[3]
        };
        let world = |p: [f32; 2]| World {
            x: corner.x + f64::from(p[0]) * unit,
            y: corner.y + f64::from(p[1]) * unit,
        };
        let label = |key, name: String, lines, anchor, kind, order| Label {
            key,
            style,
            grow: s.importance(class).0,
            class,
            id: s.id,
            text: hash(&[name.as_bytes(), &[style.group as u8]]),
            name,
            lines,
            anchor,
            side: Side::Center,
            push: 0.0,
            icon_only: false,
            kind,
            order,
            opacity: 0.0,
            shown: true,
            owner: None,
            rects: Vec::new(),
        };

        if s.line {
            self.line_candidates(
                scene,
                s,
                style,
                &inside,
                &world,
                (origin, scale),
                (corner, unit),
                &label,
                out,
            );
            return;
        }
        let large = if s.minor { legible_minor } else { legible };
        if class.is_landform() && !large(s.rank as f64, view.meters_per_pixel()) {
            return;
        }
        let (_, bonus, delay) = s.importance(class);
        // Capitals appear earlier than the zoom of their class.
        if zoom < style.min_zoom + delay - f32::from(bonus) * 0.25 || zoom >= style.max_zoom {
            return;
        }
        let p = s.points[0].map(f32::from);
        if !inside(p) {
            return;
        }
        // Cheap rejection before any text work.
        if view.globe == 0.0 && view.camera.pitch < 1.0 {
            let l = [0, 1].map(|i| origin[i] + f64::from(p[i]) * scale);
            let reach = view.viewport.width.hypot(view.viewport.height) + 200.0;
            if l[0].abs() > reach || l[1].abs() > reach {
                return;
            }
        }
        let name = self.name(s, scene.language).unwrap_or("").to_owned();
        if name.is_empty() && (style.icon.is_none() || class == Class::POI_OTHER) {
            return;
        }
        let kind = match style.icon {
            Some(i @ (Icon::Peak | Icon::Pass)) => Kind::Bare(i),
            Some(i) => Kind::Icon(i),
            None if matches!(class, Class::CITY | Class::TOWN | Class::VILLAGE) && zoom < 8.5 => {
                Kind::Dot
            }
            None => Kind::Text,
        };
        let text = if style.upper {
            name.to_uppercase()
        } else {
            name.clone()
        };
        let mut lines: Vec<Arc<Shaped>> = Vec::new();
        if !text.is_empty() {
            let max = match kind {
                Kind::Dot => 14.0,
                Kind::Icon(_) => 11.0,
                _ => 9.5,
            };
            let fonts = &mut self.fonts;
            let mut width = |t: &str| fonts.shape(t, style.weight, style.tracking).width;
            let mut parts = wrap(&text, &mut width, max);
            if let (Kind::Bare(_), Some(e)) = (kind, s.elevation) {
                let m = if scene.language == Language::En {
                    "m"
                } else {
                    "м"
                };
                parts.push(format!("{e} {m}"));
            }
            lines = parts
                .iter()
                .map(|t| fonts.shape(t, style.weight, style.tracking))
                .collect();
        }
        if s.room > 0.0 {
            // A name of an area must roughly fit into it.
            let w = lines.iter().map(|l| l.width).fold(0.0, f32::max) * style::at(style.size, zoom);
            if s.room * scale as f32 * 2.6 < w {
                return;
            }
        }
        let rank = if s.room > 0.0 {
            (s.room * scale as f32) as i64
        } else {
            s.rank
        };
        let key = hash(&[&s.id.to_le_bytes(), &s.class.to_le_bytes(), name.as_bytes()]);
        out.push(label(
            key,
            name,
            lines,
            Anchor::Point(world(p)),
            kind,
            // Borrowed names take what room the others leave.
            (style.order - bonus + u16::from(s.minor), rank),
        ));
    }

    #[expect(clippy::too_many_arguments)]
    fn line_candidates(
        &mut self,
        scene: &Scene,
        s: &Arc<LabelSource>,
        style: &'static LabelStyle,
        inside: &dyn Fn([f32; 2]) -> bool,
        world: &dyn Fn([f32; 2]) -> World,
        (origin, scale): ([f64; 2], f64),
        (corner, unit): (World, f64),
        label: &MakeLabel,
        out: &mut Vec<Label>,
    ) {
        let view = scene.view;
        let zoom = view.camera.zoom as f32;
        let class = Class(s.class);
        let pts: Vec<[f32; 2]> = s.points.iter().map(|p| p.map(f32::from)).collect();
        let total: f32 = pts
            .windows(2)
            .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
            .sum();
        // Anchors depend on the whole zoom only, so they stay while zooming.
        let step = 2f32.powf(zoom.floor() - zoom);
        let steady = scale as f32 * step;
        let at = |d: f32| {
            let mut left = d;
            for w in pts.windows(2) {
                let l = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
                if left <= l && l > 0.0 {
                    let t = left / l;
                    return [
                        w[0][0] + (w[1][0] - w[0][0]) * t,
                        w[0][1] + (w[1][1] - w[0][1]) * t,
                    ];
                }
                left -= l;
            }
            pts[pts.len() - 1]
        };
        let near = |p: [f32; 2]| {
            let l = [0, 1].map(|i| origin[i] + f64::from(p[i]) * scale);
            let reach = (view.viewport.width.hypot(view.viewport.height) + 200.0)
                * if view.camera.pitch > 1.0 { 4.0 } else { 1.0 };
            inside(p) && l[0].abs() < reach && l[1].abs() < reach
        };
        let spread = |spacing: f32, f: &mut dyn FnMut(f32, [f32; 2])| {
            let n = ((total * steady / spacing).floor() as usize).clamp(1, 64);
            for k in 0..n {
                let d = (k as f32 + 0.5) / n as f32 * total;
                let p = at(d);
                if near(p) {
                    f(d, p);
                }
            }
        };

        let plate_zoom = match class {
            Class::MOTORWAY | Class::TRUNK => 6.5,
            Class::PRIMARY => 8.5,
            Class::SECONDARY => 10.5,
            Class::TERTIARY => 12.5,
            _ => 99.0,
        };
        let number = s.reference.split(';').next().unwrap_or("").trim();
        if !number.is_empty()
            && zoom >= plate_zoom
            && number.chars().count() <= 9
            && self.fonts.can_draw(number)
            && total * scale as f32 > 40.0
        {
            let shaped = self.fonts.shape(number, Weight::SemiBold, 0.01);
            spread(420.0, &mut |d, p| {
                let key = hash(&[
                    number.as_bytes(),
                    b"#",
                    &world(p).x.to_le_bytes(),
                    &d.to_le_bytes(),
                ]);
                out.push(label(
                    key,
                    number.to_owned(),
                    vec![shaped.clone()],
                    Anchor::Point(world(p)),
                    Kind::Shield,
                    (style.order - 10, 0),
                ));
            });
        }
        if zoom < style.min_zoom || zoom >= style.max_zoom {
            return;
        }
        let Some(name) = self.name(s, scene.language) else {
            return;
        };
        if name == number {
            return;
        }
        let shaped = self.fonts.shape(name, style.weight, 0.02);
        let width = shaped.width * style::at(style.size, zoom);
        if width > total * scale as f32 {
            return;
        }
        spread(width + 320.0, &mut |d, p| {
            let key = hash(&[
                name.as_bytes(),
                &world(p).x.to_le_bytes(),
                &world(p).y.to_le_bytes(),
            ]);
            let anchor = Anchor::Line {
                source: s.clone(),
                corner,
                unit,
                at: d,
                home: d,
            };
            out.push(label(
                key,
                name.to_owned(),
                vec![shaped.clone()],
                anchor,
                Kind::Text,
                (style.order, s.rank),
            ));
        });
    }

    /// Advances fading; true while something still changes.
    pub fn fade(&mut self, ms: f32, instant: bool) -> bool {
        let step = if instant { 1.0 } else { ms / FADE_MS };
        let mut busy = false;
        for l in &mut self.labels {
            let goal = if l.shown { 1.0 } else { 0.0 };
            if l.opacity != goal {
                l.opacity = if l.shown {
                    (l.opacity + step).min(1.0)
                } else {
                    (l.opacity - step).max(0.0)
                };
                busy |= l.opacity != goal;
            }
        }
        self.labels.retain(|l| l.shown || l.opacity > 0.0);
        busy
    }

    /// Quads of the current frame. `crisp` aligns upright text to device
    /// pixels, which must not be done while the map moves.
    pub fn emit(&mut self, scene: &Scene, crisp: bool) -> Quads {
        let mut out = Quads::default();
        let view = scene.view;
        let zoom = view.camera.zoom as f32;
        let ratio = view.viewport.ratio as f32;
        let halo = scene.look.scene(Surface::Halo, SCENE.halo);
        let Self {
            fonts,
            atlas,
            labels,
        } = self;
        for l in labels.iter_mut() {
            l.rects.clear();
            if l.opacity <= 0.0 {
                continue;
            }
            let size = l.size(zoom);
            let (ink, group) = match &l.owner {
                Some(o) => (
                    o.ink.unwrap_or_else(|| scene.look.label(l.style)),
                    o.opacity,
                ),
                None => (
                    scene.look.label(l.style),
                    scene.look.alpha(l.style.group) * scene.look.class_alpha(l.class),
                ),
            };
            let mut glyph = |s: Symbol,
                             pen: [f32; 2],
                             turn: [f32; 2],
                             size: f32,
                             color: [f32; 4],
                             halo_px: f32,
                             alpha: f32| {
                let sp = atlas.sprite(fonts, s);
                if sp.rect[2] == 0 {
                    return;
                }
                let k = size / EM;
                let half = [
                    f32::from(sp.rect[2]) * k / 2.0,
                    f32::from(sp.rect[3]) * k / 2.0,
                ];
                let c = [sp.offset[0] * size + half[0], sp.offset[1] * size + half[1]];
                let center = [
                    pen[0] + c[0] * turn[0] - c[1] * turn[1],
                    pen[1] + c[0] * turn[1] + c[1] * turn[0],
                ];
                let q = Quad {
                    center,
                    half,
                    turn,
                    uv: sp.rect,
                    color: bytes(color, alpha),
                    edge: [0; 4],
                    shape: [2.0 * crate::sdf::SPREAD * k, 0.0, 0.0],
                };
                if halo_px > 0.0 {
                    out.halos.push(Quad {
                        color: bytes(halo, alpha * 0.92),
                        shape: [q.shape[0], halo_px, 0.0],
                        ..q
                    });
                }
                out.glyphs.push(q);
            };
            let halo_px = (size * 0.13).clamp(1.2, 2.2);
            match &l.anchor {
                Anchor::Line {
                    source,
                    corner,
                    unit,
                    at,
                    ..
                } => {
                    let Some(a) = lay_along(view, source, *corner, *unit, *at, &l.lines[0], size)
                    else {
                        continue;
                    };
                    if a.bend < 0.5 {
                        continue;
                    }
                    for ((s, x), (c, d)) in l.lines[0].glyphs.iter().zip(&a.glyphs) {
                        let i = l.lines[0].glyphs.partition_point(|g| g.1 <= *x);
                        let end = l.lines[0].glyphs.get(i).map_or(l.lines[0].width, |g| g.1);
                        // From the middle of the letter back to its pen position.
                        let (dx, dy) = (-(end - x) / 2.0 * size, BASELINE * size);
                        let pen = [c[0] + dx * d[0] - dy * d[1], c[1] + dx * d[1] + dy * d[0]];
                        glyph(*s, pen, *d, size, ink, halo_px, l.opacity * group);
                        let r = size * 0.55;
                        l.rects.push([c[0] - r, c[1] - r, c[0] + r, c[1] + r]);
                    }
                }
                Anchor::Point(w) => {
                    let Some(p) = view.project_local(view.local(*w)) else {
                        continue;
                    };
                    let alpha = l.opacity * group * (1.0 - view.haze(p[2]) as f32);
                    let snap = |v: f64| {
                        let v = v as f32;
                        if crisp {
                            (v * ratio).round() / ratio
                        } else {
                            v
                        }
                    };
                    let at = [snap(p[0]), snap(p[1])];
                    if at[0] < -400.0
                        || at[1] < -200.0
                        || at[0] > view.viewport.width as f32 + 400.0
                        || at[1] > view.viewport.height as f32 + 200.0
                    {
                        continue;
                    }
                    let upright = [1.0, 0.0];
                    let plate = |half: [f32; 2], radius: f32, color, edge, width: f32| Quad {
                        center: at,
                        half,
                        turn: upright,
                        uv: [0; 4],
                        color: bytes(color, alpha),
                        edge: bytes(edge, alpha),
                        shape: [radius, width, 1.0],
                    };
                    let (mut color, mut halo_px) = (ink, halo_px);
                    match l.kind {
                        Kind::Icon(i) => {
                            let h = PLATE / 2.0;
                            out.plates.push(plate([h + 1.0; 2], 6.5, ink, halo, 1.2));
                            let s = 11.5;
                            glyph(
                                Symbol::Icon(i),
                                [at[0] - s / 2.0, at[1] - s / 2.0],
                                upright,
                                s,
                                halo,
                                0.0,
                                alpha,
                            );
                        }
                        Kind::Bare(i) => {
                            let s = 11.0;
                            glyph(
                                Symbol::Icon(i),
                                [at[0] - s / 2.0, at[1] - s / 2.0],
                                upright,
                                s,
                                ink,
                                1.4,
                                alpha,
                            );
                        }
                        Kind::Dot => {
                            out.plates.push(plate([3.6; 2], 3.6, ink, halo, 1.3));
                        }
                        Kind::Shield => {
                            let [text, fill, edge] = style::shield(scene.look.theme, l.class);
                            let half = [l.lines[0].width * 10.5 / 2.0 + 5.0, 8.0];
                            out.plates.push(plate(half, 4.5, fill, edge, 1.0));
                            (color, halo_px) = (text, 0.0);
                            l.rects.push([
                                at[0] - half[0],
                                at[1] - half[1],
                                at[0] + half[0],
                                at[1] + half[1],
                            ]);
                        }
                        Kind::Text | Kind::Beside(_) => {}
                    }
                    if let Some(r) = l.icon_rect() {
                        l.rects
                            .push([at[0] + r[0], at[1] + r[1], at[0] + r[2], at[1] + r[3]]);
                    }
                    if l.icon_only {
                        continue;
                    }
                    let size = if l.kind == Kind::Shield { 10.5 } else { size };
                    let r = l.text_rect(l.side, size);
                    if !l.lines.is_empty() {
                        l.rects
                            .push([at[0] + r[0], at[1] + r[1], at[0] + r[2], at[1] + r[3]]);
                    }
                    for (i, line) in l.lines.iter().enumerate() {
                        let w = line.width * size;
                        let x = match l.side {
                            // Lines of a name without a dot are centred.
                            _ if l.kind == Kind::Text => (r[0] + r[2] - w) / 2.0,
                            Side::Right => r[0],
                            Side::Left => r[2] - w,
                            _ => (r[0] + r[2] - w) / 2.0,
                        };
                        let n = l.lines.len() as f32;
                        let mid =
                            (r[1] + r[3]) / 2.0 + (i as f32 - (n - 1.0) / 2.0) * size * LINE_HEIGHT;
                        let y = at[1] + mid + size * BASELINE;
                        let y = if crisp {
                            (y * ratio).round() / ratio
                        } else {
                            y
                        };
                        for (s, gx) in &line.glyphs {
                            glyph(
                                *s,
                                [at[0] + x + gx * size, y],
                                upright,
                                size,
                                color,
                                halo_px,
                                alpha,
                            );
                        }
                    }
                }
            }
        }
        out
    }

    pub fn icon(&mut self, i: Icon) -> Sprite {
        self.atlas.sprite(&self.fonts, Symbol::Icon(i))
    }

    /// A number of an overlay, in the middle of `at`.
    pub fn number(
        &mut self,
        text: &str,
        at: [f32; 2],
        size: f32,
        color: [u8; 4],
        out: &mut Vec<Quad>,
    ) {
        let shaped = self.fonts.shape(text, Weight::SemiBold, 0.0);
        let k = size / EM;
        for (s, x) in &shaped.glyphs {
            let sp = self.atlas.sprite(&self.fonts, *s);
            let half = [2, 3].map(|i| f32::from(sp.rect[i]) * k / 2.0);
            let pen = [
                at[0] + (x - shaped.width / 2.0) * size,
                at[1] + BASELINE * size,
            ];
            out.push(Quad {
                center: [0, 1].map(|i| pen[i] + sp.offset[i] * size + half[i]),
                half,
                turn: [1.0, 0.0],
                uv: sp.rect,
                color,
                edge: [0; 4],
                shape: [2.0 * crate::sdf::SPREAD * k, 0.0, 0.0],
            });
        }
    }

    /// Overlay and point of the names of overlays under a screen point.
    pub fn owners(&self, at: [f32; 2], radius: f32) -> impl Iterator<Item = (&str, u32)> {
        let hit = move |r: &Rect| {
            let r = [r[0] - radius, r[1] - radius, r[2] + radius, r[3] + radius];
            crosses(&r, &[at[0], at[1], at[0], at[1]])
        };
        let shown = self.labels.iter().filter(|l| l.shown);
        shown
            .filter(move |l| l.rects.iter().any(hit))
            .filter_map(|l| l.owner.as_ref())
            .map(|o| (o.overlay.as_str(), o.index))
    }

    /// Labels under a screen point, the most important first.
    pub fn pick(&self, view: &View, at: [f32; 2], radius: f32) -> Vec<Hit> {
        let mut hits: Vec<&Label> = self
            .labels
            .iter()
            .filter(|l| {
                l.shown
                    && l.owner.is_none()
                    && l.kind != Kind::Shield
                    && l.class != style::CONTOUR_CLASS
                    && l.rects.iter().any(|r| {
                        at[0] >= r[0] - radius
                            && at[0] <= r[2] + radius
                            && at[1] >= r[1] - radius
                            && at[1] <= r[3] + radius
                    })
            })
            .collect();
        hits.sort_by_key(|l| l.order);
        hits.into_iter()
            .map(|l| Hit {
                id: l.id,
                class: l.class,
                name: l.name.clone(),
                world: match &l.anchor {
                    Anchor::Point(w) => *w,
                    Anchor::Line { .. } => view.unproject_any(at.map(f64::from)),
                },
            })
            .collect()
    }

    /// Texts on the screen and their rectangles, for tests and accessibility.
    pub fn visible(&self) -> impl Iterator<Item = (&str, Class, &[[f32; 4]])> {
        self.labels
            .iter()
            .filter(|l| l.shown)
            .map(|l| (l.name.as_str(), l.class, l.rects.as_slice()))
    }
}

const _: () = assert!(ATLAS[0] <= u16::MAX as u32 && ATLAS[1] <= u16::MAX as u32);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{Camera, Padding, Projection, Viewport};
    use crate::cover::Placement;
    use geocore::TileId;

    fn view(zoom: f64, bearing: f64) -> View {
        let vp = Viewport {
            width: 800.0,
            height: 600.0,
            ratio: 1.0,
            padding: Padding::default(),
        };
        // The middle of tile 0/0/0.
        View::new(
            Camera {
                center: World { x: 0.5, y: 0.5 },
                zoom,
                bearing,
                pitch: 0.0,
            },
            vp,
            Projection::Mercator,
        )
    }

    fn piece() -> Piece {
        Piece {
            place: Placement {
                id: TileId { z: 0, x: 0, y: 0 },
                wrap: 0,
            },
            clip: [0.0, 0.0, 4096.0, 4096.0],
        }
    }

    fn source(id: u64, class: Class, name: &str, points: Vec<[i16; 2]>) -> Arc<LabelSource> {
        Arc::new(LabelSource {
            id,
            class: class.0,
            line: points.len() > 1,
            points,
            names: [name.into(), String::new(), String::new(), String::new()],
            ..LabelSource::default()
        })
    }

    fn place(l: &mut Labels, v: &View, s: &[Arc<LabelSource>], language: Language) -> Quads {
        let scene = Scene {
            view: v,
            look: &Look::default(),
            language,
            marks: &[],
        };
        l.place(&scene, &[(piece(), s)]);
        l.fade(0.0, true);
        l.emit(&scene, true)
    }

    fn named(id: u64, class: Class, at: [i16; 2], names: [&str; 4]) -> Arc<LabelSource> {
        Arc::new(LabelSource {
            names: names.map(str::to_owned),
            ..LabelSource::clone(&source(id, class, "", vec![at]))
        })
    }

    #[test]
    fn a_name_is_in_a_language_the_reader_knows() {
        use Language::{En, Kk, Ru};
        let l = Labels::default();
        let name = |class, names, lang| {
            let s = named(1, class, [0, 0], names);
            l.name(&s, lang).map(str::to_owned).unwrap_or_default()
        };
        // Local, Kazakh, Russian, English, as they are in the tiles.
        let can_tho = ["Cần Thơ", "", "Кантхо", ""];
        assert_eq!(name(Class::CITY, can_tho, En), "Cần Thơ");
        assert_eq!(name(Class::CITY, can_tho, Ru), "Кантхо");
        assert_eq!(name(Class::CITY, can_tho, Kk), "Кантхо");
        let estonia = ["Eesti", "", "Эстония", "Estonia"];
        assert_eq!(name(Class::COUNTRY, estonia, Kk), "Эстония");
        assert_eq!(name(Class::COUNTRY, estonia, En), "Estonia");
        let serbia = ["Србија", "", "Сербия", "Serbia"];
        assert_eq!(name(Class::COUNTRY, serbia, Kk), "Сербия");
        assert_eq!(name(Class::COUNTRY, serbia, Ru), "Сербия");
        let own = ["Қазақстан", "", "Казахстан", "Kazakhstan"];
        assert_eq!(name(Class::COUNTRY, own, Kk), "Қазақстан");
        assert_eq!(
            name(Class::COUNTRY, ["Беларусь", "", "", "Belarus"], Kk),
            "Беларусь"
        );
        // A town: "Арал" is "Аральск" in Russian only.
        assert_eq!(name(Class::TOWN, ["Арал", "", "Аральск", ""], Kk), "Арал");
        // The Kazakh name is the local one and is not repeated in the tile.
        let home = ["Қарағанды", "", "Караганда", "Karaganda"];
        assert_eq!(name(Class::CITY, home, Kk), "Қарағанды");
        // Without a Russian name the sign on the spot is better than English.
        assert_eq!(name(Class::TOWN, ["Põlva", "", "", ""], Kk), "Põlva");
        // A sign over a door stays as it is.
        let shop = ["Magnum", "", "Магнум", ""];
        assert_eq!(name(Class::SUPERMARKET, shop, Kk), "Magnum");
        assert_eq!(
            name(Class::CITY, ["北京市", "", "", "Beijing"], Kk),
            "Beijing"
        );
    }

    #[test]
    fn a_country_makes_way_for_its_neighbour() {
        // As Germany and Poland at zoom 2: 50 pixels apart.
        let v = view(2.0, 0.0);
        let on = |id, x: i16, rank, name: &str| {
            Arc::new(LabelSource {
                rank,
                ..LabelSource::clone(&source(id, Class::COUNTRY, name, vec![[x, 2048]]))
            })
        };
        let both = [
            on(1, 2048, 84_000_000, "Германия"),
            on(2, 2148, 37_000_000, "Польша"),
        ];
        let mut l = Labels::default();
        place(&mut l, &v, &both, Language::Ru);
        assert_eq!(l.count(), 2);
        let r: Vec<Rect> = l.visible().map(|l| l.2[0]).collect();
        assert!(!crosses(&r[0], &r[1]), "{r:?}");
        // The larger one stands on its place, the other close to its own.
        let middle = |r: &Rect| [(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0];
        let (a, b) = (middle(&r[0]), middle(&r[1]));
        assert!((a[0] - 400.0).abs() < 1.0 && (a[1] - 300.0).abs() < 1.0);
        assert!((b[0] - 450.0).abs() <= MAX_NUDGE + 1.0 && (b[1] - 300.0).abs() <= MAX_NUDGE + 1.0);
        // A small one is not moved into its neighbour.
        let both = [
            on(1, 2048, 47_000_000, "Испания"),
            on(2, 2100, 32_000, "Гибралтар"),
        ];
        let mut l = Labels::default();
        place(&mut l, &v, &both, Language::Ru);
        assert_eq!(l.count(), 1);
        // On the same spot there is no room for the second within reach.
        let mut l = Labels::default();
        let crowd: Vec<_> = (0..9)
            .map(|i| on(i, 2048, 9_000_000 - i as i64, "Германия и её соседи"))
            .collect();
        place(&mut l, &v, &crowd, Language::Ru);
        assert!(l.count() <= 3, "{}", l.count());
    }

    #[test]
    fn names_of_towns_step_out_of_marks() {
        let town = [source(1, Class::CITY, "Алматы", vec![[2048, 2048]])];
        let v = view(6.0, 0.0);
        let name = |marks: &[Rect]| {
            let marks: Vec<Cover> = marks.iter().map(|&r| over(r)).collect();
            let mut l = Labels::default();
            let scene = Scene {
                view: &v,
                look: &Look::default(),
                language: Language::Ru,
                marks: &marks,
            };
            l.place(&scene, &[(piece(), &town)]);
            l.fade(0.0, true);
            l.emit(&scene, true);
            // The dot, then the text.
            l.visible().next().unwrap().2[1]
        };
        let usual = name(&[]);
        assert!(usual[0] > 400.0);
        // On the dot itself, as the airport of the town.
        let on = [388.0, 288.0, 412.0, 312.0];
        let moved = name(&[on]);
        assert!(
            !crosses(&moved, &on) && moved[0] < usual[0] + MAX_PUSH,
            "{moved:?}"
        );
        // On the right: the name goes elsewhere.
        let right = [410.0, 280.0, 470.0, 320.0];
        assert!(!crosses(&name(&[right]), &right));
        // Everything is covered: the name does not disappear.
        assert_eq!(name(&[[0.0, 0.0, 800.0, 600.0]]), usual);
    }

    fn over(rect: Rect) -> Cover {
        Cover { rect, above: true }
    }

    /// Rectangles of the first label under these marks.
    fn under(v: &View, s: &Arc<LabelSource>, marks: &[Cover]) -> Option<Vec<Rect>> {
        let mut l = Labels::default();
        let look = Look::default();
        let scene = Scene {
            view: v,
            look: &look,
            language: Language::Ru,
            marks,
        };
        l.place(&scene, &[(piece(), std::slice::from_ref(s))]);
        l.fade(0.0, true);
        l.emit(&scene, true);
        l.visible().next().map(|l| l.2.to_vec())
    }

    #[test]
    fn borrowed_names_come_near_and_last() {
        let crater = |id, name: &str, rank, minor| {
            Arc::new(LabelSource {
                rank,
                minor,
                ..LabelSource::clone(&source(id, Class::CRATER, name, vec![[2048, 2048]]))
            })
        };
        let both = [
            crater(1, "Newton G", 67_000, true),
            crater(2, "Casatus", 60_000, false),
        ];
        let shown = |zoom, list: &[Arc<LabelSource>]| {
            let mut l = Labels::default();
            place(&mut l, &view(zoom, 0.0), list, Language::En);
            l.visible().map(|l| l.0.to_owned()).collect::<Vec<_>>()
        };
        // 1.2 km a pixel: 56 pixels wide. 300 m: 220 pixels.
        assert!(shown(6.0, &both[..1]).is_empty());
        assert_eq!(shown(6.0, &both), ["Casatus"]);
        assert_eq!(shown(8.0, &both[..1]), ["Newton G"]);
        assert_eq!(shown(8.0, &both), ["Casatus"]);
    }

    #[test]
    fn names_of_points_come_first() {
        let v = view(3.0, 0.0);
        let sea = [source(1, Class::MARE, "Mare Imbrium", vec![[2048, 2048]])];
        let sea = [Arc::new(LabelSource {
            rank: 1_100_000,
            ..LabelSource::clone(&sea[0])
        })];
        let named = |index, text: &str| Named {
            overlay: "missions".into(),
            index,
            text: text.into(),
            world: World { x: 0.5, y: 0.5 },
            radius: 8.0,
            opacity: 1.0,
            ink: None,
        };
        let mark = [392.0, 292.0, 408.0, 308.0];
        let scene = Scene {
            view: &v,
            look: &Look::default(),
            language: Language::En,
            marks: &[over(mark)],
        };
        let mut l = Labels::default();
        let besides = Besides {
            named: vec![named(3, "Luna 17"), named(4, "Apollo 15")],
            far: None,
        };
        l.place_with(&scene, &[(piece(), &sea)], besides);
        l.fade(0.0, true);
        l.emit(&scene, true);
        let at = |name: &str| {
            let mut all = l.visible();
            all.find(|l| l.0 == name).map(|l| l.2[0]).expect(name)
        };
        let (first, second, sea) = (at("Luna 17"), at("Apollo 15"), at("Mare Imbrium"));
        // The first of the list has the usual side; nothing lies on another.
        assert!(first[0] > 408.0 && first[0] < 420.0, "{first:?}");
        for (a, b) in [(first, second), (first, sea), (second, sea)] {
            assert!(!crosses(&a, &b), "{a:?} {b:?}");
        }
        for r in [first, second, sea] {
            assert!(!crosses(&r, &mark), "{r:?}");
        }
        // Between other points there is no place for a name, and it stays away.
        let crowd = [-90.0, -45.0, 0.0, 45.0, 90.0].map(|x| Cover {
            rect: [392.0 + x, 200.0, 408.0 + x, 400.0],
            above: false,
        });
        let mut alone = Labels::default();
        let besides = Besides {
            named: vec![named(3, "Surveyor 3")],
            far: None,
        };
        let crowded = Scene {
            view: &v,
            look: &Look::default(),
            language: Language::En,
            marks: &crowd,
        };
        alone.place_with(&crowded, &[], besides);
        assert_eq!(alone.count(), 0);
        let hit = [(first[0] + first[2]) / 2.0, (first[1] + first[3]) / 2.0];
        assert_eq!(l.owners(hit, 0.0).collect::<Vec<_>>(), [("missions", 3)]);
        assert!(l.pick(&v, hit, 0.0).is_empty());
    }

    #[test]
    fn small_landforms_leave_a_crowd_of_points() {
        let v = view(6.0, 0.0);
        let crowd = [-90.0, -45.0, 0.0, 45.0, 90.0].map(|x| Cover {
            rect: [392.0 + x, 200.0, 408.0 + x, 400.0],
            above: false,
        });
        let stays = |class, rank, marks: &[Cover]| {
            let s = source(1, class, "Dorsa Cato", vec![[2048, 2048]]);
            let s = Arc::new(LabelSource {
                rank,
                ..LabelSource::clone(&s)
            });
            under(&v, &s, marks).is_some()
        };
        for (class, rank, kept) in [
            (Class::DORSUM, 140_000, false),
            (Class::CRATER, 60_000, false),
            (Class::CRATER, 160_000, true),
            (Class::MARE, 500_000, true),
        ] {
            assert!(stays(class, rank, &[]), "{class:?} {rank}");
            assert_eq!(stays(class, rank, &crowd), kept, "{class:?} {rank}");
        }
    }

    #[test]
    fn suburbs_move_aside_or_leave() {
        let v = view(12.0, 0.0);
        let s = source(1, Class::SUBURB, "Алатауский район", vec![[2048, 2048]]);
        let usual = under(&v, &s, &[]).unwrap()[0];
        // A small sign on the name: it stands next to it.
        let sign = [390.0, 292.0, 410.0, 308.0];
        let moved = under(&v, &s, &[over(sign)]).unwrap()[0];
        assert!(!crosses(&moved, &sign), "{moved:?}");
        assert!((moved[1] - usual[1]).abs() < 40.0, "{moved:?}");
        // A large group leaves no room near its place.
        let group = over([300.0, 200.0, 500.0, 400.0]);
        assert_eq!(under(&v, &s, &[group]), None);
        // A plain point lies below the name and hides nothing.
        let below = Cover {
            above: false,
            ..group
        };
        assert_eq!(under(&v, &s, &[below]).unwrap()[0], usual);
        // A town is never left without its name.
        let town = source(1, Class::TOWN, "Талгар", vec![[2048, 2048]]);
        assert!(under(&v, &town, &[group]).is_some());
    }

    #[test]
    fn a_place_under_a_group_keeps_quiet() {
        let v = view(17.5, 0.0);
        let s = source(1, Class::HOSPITAL, "Больница", vec![[2048, 2048]]);
        assert!(under(&v, &s, &[]).is_some());
        assert_eq!(under(&v, &s, &[over([380.0, 280.0, 420.0, 320.0])]), None);
        // Elsewhere the group is no trouble.
        assert!(under(&v, &s, &[over([100.0, 100.0, 140.0, 140.0])]).is_some());
    }

    #[test]
    fn street_names_slide_out_from_under_marks() {
        let v = view(13.5, 0.0);
        let s = source(1, Class::PRIMARY, "улица", vec![[2040, 2048], [2056, 2048]]);
        let usual = under(&v, &s, &[]).unwrap();
        let mark = [
            usual[0][0] - 4.0,
            280.0,
            usual[usual.len() - 1][2] + 4.0,
            320.0,
        ];
        let moved = under(&v, &s, &[over(mark)]).unwrap();
        assert!(moved.iter().all(|r| !crosses(r, &mark)), "{moved:?}");
        // The whole street is covered.
        assert_eq!(under(&v, &s, &[over([0.0, 200.0, 800.0, 400.0])]), None);
    }

    #[test]
    fn labels_never_overlap_and_rank_wins() {
        let mut rows = Vec::new();
        for i in 0..400u64 {
            let mut s = LabelSource::clone(&source(
                i,
                Class::CITY,
                &format!("Қала {i}"),
                vec![[(2020 + (i % 20) * 3) as i16, (2020 + i / 20 * 3) as i16]],
            ));
            s.rank = i as i64;
            rows.push(Arc::new(s));
        }
        let mut l = Labels::default();
        place(&mut l, &view(6.0, 0.0), &rows, Language::Ru);
        let shown: Vec<_> = l.visible().collect();
        assert!(shown.len() > 5 && shown.iter().any(|s| s.0 == "Қала 399"));
        for (i, a) in shown.iter().enumerate() {
            for b in &shown[..i] {
                for (r, q) in a.2.iter().flat_map(|r| b.2.iter().map(move |q| (r, q))) {
                    assert!(
                        r[0] >= q[2] || q[0] >= r[2] || r[1] >= q[3] || q[1] >= r[3],
                        "{} {}",
                        a.0,
                        b.0
                    );
                }
            }
        }
    }

    #[test]
    fn language_falls_back_and_unknown_scripts_are_skipped() {
        let mut s = LabelSource::clone(&source(1, Class::CITY, "阿拉木图", vec![[2048, 2048]]));
        s.names[2] = "Алматы".into();
        let mut l = Labels::default();
        place(&mut l, &view(6.0, 0.0), &[Arc::new(s)], Language::En);
        assert_eq!(l.visible().next().unwrap().0, "Алматы");
        let mut l = Labels::default();
        let q = place(
            &mut l,
            &view(6.0, 0.0),
            &[source(1, Class::CITY, "قالا", vec![[2048, 2048]])],
            Language::Kk,
        );
        assert_eq!((l.count(), q.glyphs.len()), (0, 0));
    }

    #[test]
    fn street_names_read_left_to_right_at_any_bearing() {
        let road = source(
            1,
            Class::PRIMARY,
            "проспект Абая",
            vec![[2044, 2047], [2046, 2048], [2050, 2048], [2053, 2049]],
        );
        for bearing in [0.0, 60.0, 120.0, 180.0, 250.0, 330.0] {
            let mut l = Labels::default();
            let q = place(
                &mut l,
                &view(13.5, bearing),
                std::slice::from_ref(&road),
                Language::Ru,
            );
            assert!(l.count() > 0, "{bearing}");
            assert!(
                q.glyphs[0].center[0] < q.glyphs[11].center[0] + 1.0,
                "{bearing}"
            );
            assert!(q.glyphs.iter().all(|g| g.turn[0] > -0.1));
        }
    }

    #[test]
    fn the_same_street_in_two_tiles_gets_one_name() {
        let a = source(1, Class::MOTORWAY, "Абай", vec![[2046, 2048], [2048, 2048]]);
        let b = source(2, Class::MOTORWAY, "Абай", vec![[2048, 2048], [2050, 2048]]);
        let mut l = Labels::default();
        place(&mut l, &view(10.0, 0.0), &[a, b], Language::Ru);
        assert_eq!(l.count(), 1);
    }
}
