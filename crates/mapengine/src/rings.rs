//! Groups drawn as rings of coloured parts. Rings of one overlay never lie on
//! each other on the screen, and move into each other when groups change.

use crate::camera::{View, World};
use crate::icons::Icon;
use crate::labels::{Labels, Quad};
use crate::overlay::Marks;
use crate::text::Sprite;
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};

/// What the rings of an overlay are made of.
#[derive(Clone, Debug, Default)]
pub struct Rings {
    /// Where the parts of every point end in `parts`.
    pub ends: Vec<u32>,
    /// Number in `colors`, objects.
    pub parts: Vec<(u8, u32)>,
    pub colors: Vec<[f32; 4]>,
    pub background: [f32; 4],
    pub track: [f32; 4],
}

impl Rings {
    /// Parts of one point.
    pub fn of(&self, point: u32) -> &[(u8, u32)] {
        let i = point as usize;
        let from = i.checked_sub(1).and_then(|i| self.ends.get(i)).copied();
        let to = self.ends.get(i).copied().unwrap_or_default();
        self.parts
            .get(from.unwrap_or_default() as usize..to as usize)
            .unwrap_or_default()
    }

    /// Parts of several points together, in the order of the first of them.
    fn mix(&self, points: impl Iterator<Item = u32>) -> Vec<([f32; 4], u32)> {
        let mut out: Vec<(u8, u32)> = Vec::new();
        for &(color, n) in points.flat_map(|p| self.of(p)) {
            match out.iter_mut().find(|o| o.0 == color) {
                Some(o) => o.1 = o.1.saturating_add(n),
                None => out.push((color, n)),
            }
        }
        let color = |c: u8| self.colors.get(usize::from(c)).copied().unwrap_or_default();
        out.into_iter()
            .filter(|p| p.1 > 0)
            .map(|(c, n)| (color(c), n))
            .collect()
    }
}

/// `539K`: cut and not rounded, so that it never says more than there is.
pub fn short(n: u32) -> String {
    let (unit, name) = match n {
        0..1_000 => return n.to_string(),
        1_000..1_000_000 => (1_000, "K"),
        1_000_000..1_000_000_000 => (1_000_000, "M"),
        _ => (1_000_000_000, "B"),
    };
    match (n / unit, n / (unit / 10) % 10) {
        (whole @ 0..10, tenth @ 1..) => format!("{whole}.{tenth}{name}"),
        (whole, _) => format!("{whole}{name}"),
    }
}

// ----------------------------------------------------------------- layout --

/// A group or a lone point on the screen.
#[derive(Clone, Copy, Debug)]
pub struct Disc {
    pub index: u32,
    pub world: World,
    pub at: [f32; 2],
    /// With the ring or the outline.
    pub r: f32,
    /// 1: a lone point, drawn with its own sign.
    pub count: u32,
}

/// A ring and what it has taken in, or a lone point.
#[derive(Clone, Debug)]
pub struct Cluster {
    /// Its radius is that of the whole.
    pub lead: Disc,
    /// Without the lead.
    pub others: Vec<Disc>,
    count: u32,
}

impl Cluster {
    pub fn members(&self) -> impl Iterator<Item = u32> + '_ {
        std::iter::once(&self.lead)
            .chain(&self.others)
            .map(|d| d.index)
    }

    pub fn count(&self) -> u32 {
        self.count
    }

    pub fn is_ring(&self) -> bool {
        self.count > 1
    }

    /// A ring of lone points only.
    pub fn is_formed(&self) -> bool {
        self.is_ring() && self.lead.count == 1
    }

    /// How deep the two may lie in each other: a sign is still known when a
    /// little of it is covered.
    fn depth(&self, o: &Self) -> f32 {
        match (self.is_ring(), o.is_ring()) {
            (true, true) => TOUCH,
            (false, false) => 8.0,
            _ => 4.0,
        }
    }

    fn take(&mut self, o: Self) {
        self.count = self.count.saturating_add(o.count);
        self.others.push(o.lead);
        self.others.extend(o.others);
        if self.is_formed() {
            let room = 15.0 + 3.7 * (self.count as f32).log10();
            self.lead.r = self.lead.r.max(room);
        }
    }
}

/// Places on the screen by squares: whatever is within a side of a place lies
/// in the nine squares around it.
struct Squares {
    side: f32,
    of: HashMap<[i32; 2], Vec<([f32; 2], u32)>>,
}

impl Squares {
    fn new(side: f32) -> Self {
        Self {
            side: side.max(1.0),
            of: HashMap::new(),
        }
    }

    fn square(&self, at: [f32; 2]) -> [i32; 2] {
        at.map(|v| (v / self.side).floor() as i32)
    }

    fn put(&mut self, at: [f32; 2], what: u32) {
        let s = self.square(at);
        self.of.entry(s).or_default().push((at, what));
    }

    /// The nearest one, no farther than a side.
    fn nearest(&self, at: [f32; 2], fits: impl Fn(u32, f32) -> bool) -> Option<(u32, f32)> {
        let [x, y] = self.square(at);
        (-1..=1)
            .flat_map(|i| (-1..=1).map(move |j| [x + i, y + j]))
            .filter_map(|s| self.of.get(&s))
            .flatten()
            .map(|(p, w)| (*w, (p[0] - at[0]).hypot(p[1] - at[1])))
            .filter(|(w, d)| *d <= self.side && fits(*w, *d))
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }
}

/// Rings may touch: rounding is not an overlap.
const TOUCH: f32 = 0.5;
/// What is taken in comes out only when it is clear by this much more, so
/// that it does not flicker at the border. Less than the gap of the web.
const HOLD: f32 = 2.0;

/// The larger rings stay, what would lie on them joins them; lone points that
/// lie on each other become a ring. `taken`: what is in which ring now.
pub fn layout(discs: Vec<Disc>, taken: &HashMap<u32, u32>) -> Vec<Cluster> {
    let mut all: Vec<Cluster> = discs
        .into_iter()
        .map(|lead| Cluster {
            count: lead.count.max(1),
            others: Vec::new(),
            lead,
        })
        .collect();
    loop {
        all.sort_unstable_by_key(|c| (std::cmp::Reverse(c.count), c.lead.index));
        let most = all.iter().fold(0.0, |r, c| c.lead.r.max(r));
        let mut squares = Squares::new(2.0 * most + HOLD);
        let mut out: Vec<Cluster> = Vec::with_capacity(all.len());
        let mut grown = false;
        for c in all {
            let d = c.lead;
            let by = taken.get(&d.index);
            let on = squares.nearest(d.at, |i, far| {
                let o = &out[i as usize];
                let hold = if by == Some(&o.lead.index) { HOLD } else { 0.0 };
                far < d.r + o.lead.r - c.depth(o) + hold
            });
            match on {
                Some((i, _)) => {
                    let into = &mut out[i as usize];
                    let (r, ring) = (into.lead.r, into.is_ring());
                    into.take(c);
                    grown |= !ring || into.lead.r > r;
                }
                None => {
                    squares.put(d.at, out.len() as u32);
                    out.push(c);
                }
            }
        }
        // A new ring needs more room than the point it was.
        if !grown {
            return out;
        }
        all = out;
    }
}

// ----------------------------------------------------------------- motion --

const MOVE_MS: f32 = 260.0;
/// Something appears or is gone in this time.
const FADE_MS: f32 = 120.0;
/// Numbers that come out of one place are not shown until they part.
const INK_MS: f32 = 70.0;
/// A ring comes out of an old one no farther than this, pixels.
const REACH: f32 = 220.0;
/// The same objects may step aside a little on a new grid.
const STEP: f32 = 48.0;
/// The same lone point.
const NUDGE: f32 = 24.0;
/// An old ring goes on as a new one no farther than this.
const HEIR: f32 = 110.0;

/// How a lone point is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lone {
    pub color: [f32; 4],
    pub edge: [f32; 4],
    pub ink: [f32; 4],
    pub outline: f32,
    pub icon: Option<Icon>,
}

/// Colours of the points of an overlay.
pub struct Paint<'a> {
    pub rings: &'a Rings,
    pub lone: &'a dyn Fn(&Disc) -> Lone,
    /// Of the number of a ring.
    pub ink: &'a dyn Fn(&Cluster) -> [f32; 4],
}

impl Paint<'_> {
    fn lone_of(&self, c: &Cluster) -> Option<Lone> {
        (!c.is_ring()).then(|| (self.lone)(&c.lead))
    }
}

#[derive(Clone, Copy, Debug)]
struct Pose {
    at: World,
    alpha: f32,
    r: f32,
}

#[derive(Clone, Debug)]
struct Shown {
    /// Index of the point; nothing for what goes away.
    index: Option<u32>,
    /// The index before it went away; it may come back.
    was: Option<u32>,
    from: Pose,
    to: Pose,
    age: f32,
    /// How much of the number is seen; only grows.
    ink: f32,
    count: u32,
    members: Vec<u32>,
    parts: Vec<([f32; 4], u32)>,
    number: [f32; 4],
    lone: Option<Lone>,
}

impl Shown {
    fn over(&self) -> bool {
        self.index.is_none() && self.age >= FADE_MS
    }

    fn moves(&self) -> bool {
        self.age < MOVE_MS || self.index.is_none()
    }

    fn pose(&self) -> Pose {
        if self.age >= MOVE_MS {
            return self.to;
        }
        let k = 1.0 - (1.0 - self.age / MOVE_MS).powi(3);
        let fade = (self.age / FADE_MS).min(1.0);
        let dx = self.to.at.x - self.from.at.x;
        let mix = |a: f32, b: f32, k: f32| a + (b - a) * k;
        Pose {
            at: World {
                x: self.from.at.x + (dx - dx.round()) * f64::from(k),
                y: self.from.at.y + (self.to.at.y - self.from.at.y) * f64::from(k),
            },
            alpha: mix(self.from.alpha, self.to.alpha, fade),
            r: mix(self.from.r, self.to.r, k),
        }
    }

    /// From wherever it is now.
    fn go(&mut self, to: Pose) {
        self.from = self.pose();
        self.to = to;
        self.age = 0.0;
    }

    fn leave(&mut self, at: Option<World>) {
        let now = self.pose();
        self.go(Pose {
            at: at.unwrap_or(now.at),
            alpha: 0.0,
            r: now.r * 0.8,
        });
        self.was = self.index.take();
    }

    /// Out of sight: gone at once.
    fn vanish(&mut self) {
        self.index = None;
        self.age = MOVE_MS;
        self.to.alpha = 0.0;
    }

    fn fill(&mut self, c: &Cluster, paint: &Paint, lone: Option<Lone>) {
        self.count = c.count();
        self.members.clear();
        self.members.extend(c.members());
        self.lone = lone;
        if lone.is_none() {
            self.parts = paint.rings.mix(c.members());
            self.number = (paint.ink)(c);
        }
    }
}

/// The rings of an overlay as they are drawn; outlives the change of its data.
#[derive(Clone, Debug, Default)]
pub struct Stage {
    shown: Vec<Shown>,
    /// The data are other ones than at the last step.
    fresh: bool,
    /// What has been taken in, and by which ring.
    taken: HashMap<u32, u32>,
}

impl Stage {
    pub fn renew(&mut self) {
        self.fresh = true;
        // Numbers of points of the data before.
        self.taken.clear();
        for s in &mut self.shown {
            s.was = None;
        }
    }

    /// What lies in which ring now, for [`layout`].
    pub fn taken(&self) -> &HashMap<u32, u32> {
        &self.taken
    }

    /// `ms` since the last step. Whether something still moves.
    pub fn step(
        &mut self,
        view: &View,
        clusters: &[Cluster],
        paint: &Paint,
        ms: f32,
        still: bool,
    ) -> bool {
        for s in &mut self.shown {
            s.age += ms;
            s.ink = (s.ink + ms / INK_MS).min(1.0);
        }
        self.shown.retain(|s| !s.over());
        let fresh = std::mem::take(&mut self.fresh);
        // Number of the drawn ring for every cluster.
        let old = if fresh {
            self.heirs(view, clusters, paint)
        } else {
            self.known(clusters)
        };
        let mut stays = vec![false; self.shown.len()];
        for i in old.iter().flatten() {
            stays[*i] = true;
        }
        let go = self.shown.iter().zip(&stays);
        let go = go
            .filter(|(s, stays)| s.index.is_some() && !**stays)
            .count();
        // More go than come: rings join. Otherwise they fall apart.
        let join = go > old.iter().filter(|o| o.is_none()).count();
        let taken: HashMap<u32, u32> = clusters
            .iter()
            .flat_map(|c| c.others.iter().map(|d| (d.index, c.lead.index)))
            .collect();
        let sources = self.sources(view, clusters, &old, fresh, join);
        if go > 0 {
            self.dismiss(view, clusters, &stays, &taken, fresh, join);
        }
        self.taken = taken;

        for (c, (old, source)) in clusters.iter().zip(old.into_iter().zip(sources)) {
            let to = Pose {
                at: c.lead.world,
                alpha: 1.0,
                r: c.lead.r,
            };
            if let Some(i) = old {
                let s = &mut self.shown[i];
                let back = s.index.is_none();
                s.index = Some(c.lead.index);
                if back || s.to.at != to.at || s.to.r != to.r {
                    if !back && s.age >= MOVE_MS && near(view, s.to.at, to.at) && s.to.r == to.r {
                        s.to = to;
                    } else {
                        s.go(to);
                    }
                }
                if fresh || back || !c.members().eq(s.members.iter().copied()) {
                    s.fill(c, paint, paint.lone_of(c));
                }
                continue;
            }
            let (from, ink) = match source {
                Source::Known => (to, 1.0),
                Source::Place(at) => {
                    let from = Pose {
                        at: at.unwrap_or(to.at),
                        alpha: 0.0,
                        r: to.r * 0.6,
                    };
                    (from, if at.is_some() { 0.0 } else { 1.0 })
                }
            };
            let mut s = Shown {
                index: Some(c.lead.index),
                was: None,
                from,
                to,
                age: if from.alpha > 0.0 { MOVE_MS } else { 0.0 },
                ink,
                count: 0,
                members: Vec::new(),
                parts: Vec::new(),
                number: [0.0; 4],
                lone: None,
            };
            s.fill(c, paint, paint.lone_of(c));
            self.shown.push(s);
        }
        self.shown
            .retain(|s| s.index.is_some() || (!still && !s.over()));
        if still {
            for s in &mut self.shown {
                (s.age, s.ink) = (MOVE_MS, 1.0);
            }
        }
        self.shown.iter().any(Shown::moves)
    }

    /// The same data: rings that are there, or are still on their way out.
    fn known(&self, clusters: &[Cluster]) -> Vec<Option<usize>> {
        let mut of: HashMap<u32, usize> = HashMap::with_capacity(self.shown.len());
        for (i, s) in self.shown.iter().enumerate() {
            match (s.index, s.was) {
                (Some(n), _) => _ = of.insert(n, i),
                (None, Some(n)) => _ = of.entry(n).or_insert(i),
                _ => {}
            }
        }
        let find = |c: &Cluster| of.get(&c.lead.index).copied();
        clusters.iter().map(find).collect()
    }

    /// Other data: rings that show the same as before, then those that go on
    /// as the nearest new one, so that a number is always there.
    fn heirs(&self, view: &View, clusters: &[Cluster], paint: &Paint) -> Vec<Option<usize>> {
        let mut squares = Squares::new(HEIR);
        for (s, i) in self.shown.iter().zip(0..) {
            if s.index.is_some()
                && let Some(at) = view.project(s.to.at)
            {
                squares.put(at.map(|v| v as f32), i);
            }
        }
        let mut free = vec![true; self.shown.len()];
        let mut out = vec![None; clusters.len()];
        for same in [true, false] {
            for (c, out) in clusters.iter().zip(&mut out) {
                let lone = paint.lone_of(c);
                if out.is_some() || (!same && lone.is_some()) {
                    continue;
                }
                let fits = |i: u32, d: f32| {
                    let s = &self.shown[i as usize];
                    free[i as usize]
                        && match (&lone, same) {
                            (Some(_), _) => d < NUDGE && s.lone == lone,
                            (None, true) => {
                                s.lone.is_none() && (d < 1.5 || (d < STEP && s.count == c.count()))
                            }
                            (None, false) => s.lone.is_none(),
                        }
                };
                *out = squares.nearest(c.lead.at, fits).map(|(i, _)| i as usize);
                if let Some(i) = *out {
                    free[i] = false;
                }
            }
        }
        out
    }

    /// Where the rings that were not there come from.
    fn sources(
        &self,
        view: &View,
        clusters: &[Cluster],
        old: &[Option<usize>],
        fresh: bool,
        join: bool,
    ) -> Vec<Source> {
        if old.iter().all(Option::is_some) {
            return vec![Source::Known; old.len()];
        }
        if !fresh {
            let of: HashMap<u32, &Shown> = (self.shown.iter())
                .filter_map(|s| Some((s.index?, s)))
                .collect();
            // What was taken in comes out; the rest was out of sight.
            let find = |c: &Cluster| match self.taken.get(&c.lead.index) {
                Some(by) => Source::Place(of.get(by).map(|s| s.pose().at)),
                None => Source::Known,
            };
            return clusters.iter().map(find).collect();
        }
        if join {
            // The new ones appear where they are.
            return vec![Source::Place(None); old.len()];
        }
        let mut squares = Squares::new(REACH);
        let mut places = Vec::new();
        for s in self.shown.iter().filter(|s| s.index.is_some()) {
            let at = s.pose().at;
            if let Some(p) = view.project(at) {
                squares.put(p.map(|v| v as f32), places.len() as u32);
                places.push(at);
            }
        }
        let find = |(c, old): (&Cluster, &Option<usize>)| {
            let from = match old {
                Some(_) => None,
                None => squares.nearest(c.lead.at, |_, _| true),
            };
            Source::Place(from.map(|(i, _)| places[i as usize]))
        };
        clusters.iter().zip(old).map(find).collect()
    }

    /// Sends away the rings that are not there any more. None is removed: the
    /// caller knows them by number.
    fn dismiss(
        &mut self,
        view: &View,
        clusters: &[Cluster],
        stays: &[bool],
        taken: &HashMap<u32, u32>,
        fresh: bool,
        join: bool,
    ) {
        let place: HashMap<u32, World> = (clusters.iter())
            .map(|c| (c.lead.index, c.lead.world))
            .collect();
        let mut squares = Squares::new(REACH);
        // The old ones move into the new, or fade where they are.
        if fresh && join {
            for (c, i) in clusters.iter().zip(0..) {
                squares.put(c.lead.at, i);
            }
        }
        for (s, stays) in self.shown.iter_mut().zip(stays) {
            let Some(index) = s.index.filter(|_| !*stays) else {
                continue;
            };
            if fresh {
                let to = view
                    .project(s.pose().at)
                    .and_then(|p| squares.nearest(p.map(|v| v as f32), |_, _| true))
                    .map(|(i, _)| clusters[i as usize].lead.world);
                s.leave(to);
                s.was = None;
            } else {
                match taken.get(&index).and_then(|by| place.get(by)) {
                    Some(w) => s.leave(Some(*w)),
                    None => s.vanish(),
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Source {
    /// Nothing to be shown: it was there before, out of sight.
    Known,
    /// Appears, out of another ring if there is one.
    Place(Option<World>),
}

/// Too little to be seen as a movement.
fn near(view: &View, a: World, b: World) -> bool {
    let (a, b) = (view.local(a), view.local(b));
    (a[0] - b[0]).hypot(a[1] - b[1]) < 0.25
}

// ---------------------------------------------------------------- drawing --

/// Between the parts, pixels.
const GAP: f32 = 1.5;
/// A part smaller than this could not be seen, pixels.
const LEAST: f32 = 2.5;
const TEXT: f32 = 15.0;

fn thickness(r: f32) -> f32 {
    (r * 0.17).clamp(3.5, 5.0)
}

/// Middle and half of the angle of every part, clockwise from the top. What
/// lacks to `count` stays empty. A half above π is a whole ring.
fn arcs(parts: &[u32], count: u32, r: f32) -> Vec<(f32, f32)> {
    let sum: f64 = parts.iter().map(|n| f64::from(*n)).sum();
    let all = sum.max(f64::from(count));
    if parts.is_empty() || all <= 0.0 {
        return Vec::new();
    }
    if parts.len() == 1 && sum >= all {
        return vec![(0.0, 4.0)];
    }
    // Around the middle of the ring.
    let px = 1.0 / (r - thickness(r) / 2.0).max(1.0);
    let least = ((GAP + LEAST) * px).min(TAU / parts.len() as f32);
    let mut size: Vec<f32> = parts
        .iter()
        .map(|n| (f64::from(*n) / all) as f32 * TAU)
        .collect();
    // The small ones get their due from the others in proportion.
    let mut fixed = vec![false; size.len()];
    while let Some(i) = (0..size.len()).find(|i| !fixed[*i] && size[*i] < least) {
        fixed[i] = true;
        let rest: f32 = (0..size.len())
            .filter(|i| !fixed[*i])
            .map(|i| size[i])
            .sum();
        let k = if rest > 0.0 {
            ((rest - (least - size[i])) / rest).max(0.0)
        } else {
            1.0
        };
        size[i] = least;
        for j in 0..size.len() {
            if !fixed[j] {
                size[j] *= k;
            }
        }
    }
    let mut from = 0.0;
    size.iter()
        .map(|s| {
            let middle = from + s / 2.0;
            from += s;
            (middle, ((s - GAP * px) / 2.0).max(0.25 * px))
        })
        .collect()
}

fn bytes(c: [f32; 4], alpha: f32) -> [u8; 4] {
    [c[0], c[1], c[2], c[3] * alpha].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// Icons in smaller points could not be told apart.
pub const ICON_FROM: f32 = 12.0;
/// Side of an icon, share of the diameter.
pub const ICON: f32 = 0.62;
pub type Sprites = [Option<Sprite>; Icon::ALL.len()];

impl Lone {
    pub fn draw(
        &self,
        at: [f32; 2],
        r: f32,
        alpha: f32,
        labels: &mut Labels,
        sprites: &mut Sprites,
        out: &mut Marks,
    ) {
        let disc = Quad {
            center: at,
            half: [r; 2],
            turn: [1.0, 0.0],
            uv: [0; 4],
            color: bytes(self.color, alpha),
            edge: bytes(self.edge, alpha),
            shape: [r, self.outline, 1.0],
        };
        let Some(i) = self.icon else {
            out.points.push(disc);
            return;
        };
        out.signs.push(disc);
        let s = sprites[i as usize].get_or_insert_with(|| labels.icon(i));
        let side = (r - self.outline) * 2.0 * ICON;
        out.signs
            .push(Quad::icon(s, at, side, bytes(self.ink, alpha)));
    }
}

impl Stage {
    /// The rings and the lone points, those that go away the lowest.
    pub fn draw(
        &self,
        view: &View,
        rings: &Rings,
        opacity: f32,
        labels: &mut Labels,
        sprites: &mut Sprites,
        out: &mut Marks,
    ) {
        for here in [false, true] {
            for s in self.shown.iter().filter(|s| s.index.is_some() == here) {
                let pose = s.pose();
                let alpha = pose.alpha * opacity;
                let (Some(at), true) = (view.project(pose.at), alpha > 0.0) else {
                    continue;
                };
                let at = at.map(|v| v as f32);
                match &s.lone {
                    Some(l) => l.draw(at, pose.r, alpha, labels, sprites, out),
                    None => s.ring(at, pose.r, alpha, rings, labels, &mut out.groups),
                }
            }
        }
    }
}

impl Shown {
    fn ring(
        &self,
        at: [f32; 2],
        r: f32,
        alpha: f32,
        rings: &Rings,
        labels: &mut Labels,
        out: &mut Vec<Quad>,
    ) {
        let thick = thickness(r);
        let disc = bytes(rings.background, alpha);
        out.push(Quad {
            center: at,
            half: [r; 2],
            turn: [1.0, 0.0],
            uv: [0; 4],
            color: disc,
            edge: disc,
            shape: [r, 0.0, 1.0],
        });
        let mut arc = |middle: f32, half: f32, color| {
            out.push(Quad {
                center: at,
                half: [r; 2],
                turn: [middle.cos(), middle.sin()],
                uv: [0; 4],
                color: bytes(color, alpha),
                edge: [0; 4],
                shape: [half, thick, 2.0],
            });
        };
        arc(0.0, 2.0 * PI, rings.track);
        let counts: Vec<u32> = self.parts.iter().map(|p| p.1).collect();
        for ((middle, half), (color, _)) in
            arcs(&counts, self.count, r).into_iter().zip(&self.parts)
        {
            arc(middle, half, *color);
        }
        let text = short(self.count);
        let wide = text.len() as f32 * 0.64;
        let room = 2.0 * (r - thick - 2.0);
        let size = (room / (wide * wide + 1.0).sqrt()).min(TEXT);
        if self.ink > 0.0 && size > 3.0 {
            labels.number(&text, at, size, bytes(self.number, alpha * self.ink), out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{Camera, Padding, Projection, Viewport};

    fn view(zoom: f64, pitch: f64, projection: Projection) -> View {
        let vp = Viewport {
            width: 1200.0,
            height: 800.0,
            ratio: 1.0,
            padding: Padding::default(),
        };
        let camera = Camera {
            center: World::from_lnglat(74.0, 47.0),
            zoom,
            bearing: 20.0,
            pitch,
        };
        View::new(camera, vp, projection)
    }

    fn flat(zoom: f64) -> View {
        view(zoom, 0.0, Projection::Mercator)
    }

    /// Rings 96 pixels apart at a zoom, as the web lays them out.
    fn grid(side: u32, zoom: f64) -> Vec<World> {
        let c = World::from_lnglat(74.0, 47.0);
        let unit = 96.0 / (512.0 * zoom.exp2());
        let at = |i: u32| f64::from(i) - f64::from(side) / 2.0;
        (0..side * side)
            .map(|i| World {
                x: c.x + at(i % side) * unit,
                y: c.y + at(i / side) * unit,
            })
            .collect()
    }

    fn discs(view: &View, places: &[World]) -> Vec<Disc> {
        let disc = |(world, index): (&World, u32)| {
            Some(Disc {
                index,
                world: *world,
                at: view.project(*world)?.map(|v| v as f32),
                r: 20.0 + (index % 5) as f32 * 6.0,
                count: 10 + index * 37 % 1000,
            })
        };
        places.iter().zip(0..).filter_map(disc).collect()
    }

    fn rings(n: usize) -> Rings {
        Rings {
            ends: (1..=n as u32).map(|i| i * 2).collect(),
            parts: [(0, 6), (1, 4)].repeat(n),
            colors: vec![[1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]],
            ..Rings::default()
        }
    }

    fn layout(discs: Vec<Disc>) -> Vec<Cluster> {
        super::layout(discs, &HashMap::new())
    }

    const SHOP: Lone = Lone {
        color: [1.0, 0.0, 0.0, 1.0],
        edge: [1.0; 4],
        ink: [1.0; 4],
        outline: 1.5,
        icon: Some(Icon::Book),
    };

    fn step(s: &mut Stage, v: &View, c: &[Cluster], r: &Rings, ms: f32, still: bool) -> bool {
        let paint = Paint {
            rings: r,
            lone: &|_| SHOP,
            ink: &|_| [1.0; 4],
        };
        s.step(v, c, &paint, ms, still)
    }

    /// As the overlay does it: what is held stays held.
    fn look(s: &mut Stage, v: &View, d: Vec<Disc>, r: &Rings, ms: f32) -> bool {
        let c = super::layout(d, s.taken());
        step(s, v, &c, r, ms, false)
    }

    /// Lone points among rings, both 48 pixels from their neighbours.
    fn mixed(v: &View, places: &[World]) -> Vec<Disc> {
        let mut all = discs(v, places);
        for d in &mut all {
            (d.r, d.count) = match d.index % 2 {
                0 => (13.5, 1),
                _ => (20.0, 5 + d.index),
            };
        }
        all
    }

    fn live(s: &Stage) -> Vec<&Shown> {
        s.shown.iter().filter(|s| s.index.is_some()).collect()
    }

    #[test]
    fn numbers_are_cut() {
        for (n, text) in [
            (0, "0"),
            (999, "999"),
            (1_000, "1K"),
            (1_234, "1.2K"),
            (9_999, "9.9K"),
            (12_345, "12K"),
            (539_323, "539K"),
            (999_999, "999K"),
            (1_234_567, "1.2M"),
            (12_345_678, "12M"),
            (u32::MAX, "4.2B"),
        ] {
            assert_eq!(short(n), text);
        }
    }

    #[test]
    fn arcs_are_in_proportion() {
        let gap = GAP / (30.0 - thickness(30.0) / 2.0);
        let a = arcs(&[50, 25, 25], 100, 30.0);
        for ((middle, half), (at, share)) in
            a.iter().zip([(0.25, 0.5), (0.625, 0.25), (0.875, 0.25)])
        {
            assert!((middle / TAU - at).abs() < 1e-5, "{a:?}");
            assert!((2.0 * half + gap - share * TAU).abs() < 1e-5, "{a:?}");
        }
        assert!(arcs(&[7], 7, 30.0)[0].1 > PI, "one part is a whole ring");
        assert!(arcs(&[], 7, 30.0).is_empty());
        // Half of the objects have no part.
        assert!((arcs(&[5], 10, 30.0)[0].0 - PI / 2.0).abs() < 1e-5);
        // Everything is seen, and nothing goes around twice.
        for parts in [vec![1, 1_000_000, 1, 1], vec![1; 200], vec![u32::MAX, 1, 3]] {
            let a = arcs(&parts, 0, 20.0);
            let end = a.last().map(|(m, h)| m + h).unwrap();
            assert!(a.iter().all(|a| a.1 > 0.0) && end <= TAU + 1e-3, "{end}");
            assert!(
                a.windows(2)
                    .all(|w| w[0].0 + w[0].1 <= w[1].0 - w[1].1 + 0.02)
            );
        }
        let small = arcs(&[1, 1_000_000], 0, 30.0)[0].1 * 2.0 * 27.5;
        assert!(small > LEAST - 0.1, "{small}");
    }

    #[test]
    fn rings_never_lie_on_each_other() {
        let places = grid(24, 5.0);
        for v in [
            view(5.0, 60.0, Projection::Mercator),
            view(3.6, 0.0, Projection::Mercator),
            view(2.5, 0.0, Projection::Globe),
            view(3.0, 45.0, Projection::Globe),
        ] {
            let all = discs(&v, &places);
            let (n, sum) = (all.len(), all.iter().map(|d| d.count).sum::<u32>());
            let out = layout(all);
            assert!(out.len() < n && out.len() > 3, "{} of {n}", out.len());
            assert_eq!(out.iter().map(Cluster::count).sum::<u32>(), sum);
            assert_eq!(out.iter().flat_map(Cluster::members).count(), n);
            for (i, a) in out.iter().enumerate() {
                for b in &out[..i] {
                    let (a, b) = (a.lead, b.lead);
                    let far = (a.at[0] - b.at[0]).hypot(a.at[1] - b.at[1]);
                    assert!(far >= a.r + b.r - TOUCH, "{far}");
                }
            }
        }
    }

    #[test]
    fn a_flat_map_takes_nothing_in() {
        for zoom in [5.0, 5.4, 5.99] {
            let out = layout(discs(&flat(zoom), &grid(12, 5.0)));
            assert!(out.len() == 144 && out.iter().all(|c| c.others.is_empty()));
        }
    }

    #[test]
    fn rings_fall_apart_and_come_to_rest() {
        let v = flat(5.0);
        let (one, four) = (grid(1, 5.0), grid(2, 5.0));
        let mut s = Stage::default();
        let first = layout(discs(&v, &one));
        s.renew();
        assert!(
            step(&mut s, &v, &first, &rings(1), 16.0, false),
            "it appears"
        );
        assert!(!step(&mut s, &v, &first, &rings(1), 300.0, false));
        // Other counts: not the same group.
        let next = layout(discs(&v, &four));
        s.renew();
        assert!(step(&mut s, &v, &next, &rings(4), 16.0, false));
        let out = live(&s);
        // One of them goes on from the old ring, the others come out of it.
        assert_eq!((out.len(), s.shown.len()), (4, 4));
        let from = one[0];
        assert!(out.iter().all(|r| r.from.at == from));
        assert_eq!(out.iter().filter(|r| r.ink == 1.0).count(), 1);
        assert!(step(&mut s, &v, &next, &rings(4), 100.0, false));
        assert!(!step(&mut s, &v, &next, &rings(4), 200.0, false), "at rest");
        assert_eq!(s.shown.len(), 4);
        assert!(s.shown.iter().all(|r| r.pose().alpha == 1.0));
        // The same data again move nothing.
        s.renew();
        assert!(!step(&mut s, &v, &next, &rings(4), 16.0, false));
        // Together again: the old ones go to the new one.
        s.renew();
        assert!(step(&mut s, &v, &first, &rings(1), 16.0, false));
        assert_eq!(live(&s).len(), 1);
        let gone: Vec<_> = s.shown.iter().filter(|r| r.index.is_none()).collect();
        assert!(gone.len() == 3 && gone.iter().all(|r| r.to.at == from && r.to.alpha == 0.0));
        assert!(!step(&mut s, &v, &first, &rings(1), 300.0, false));
        assert_eq!(s.shown.len(), 1);
    }

    #[test]
    fn an_interrupted_move_goes_on_from_where_it_is() {
        let v = flat(5.0);
        let mut s = Stage::default();
        let (one, four) = (grid(1, 5.0), grid(2, 5.0));
        let (first, next) = (layout(discs(&v, &one)), layout(discs(&v, &four)));
        for (c, n, ms) in [
            (&first, 1, 0.0),
            (&first, 1, 300.0),
            (&next, 4, 0.0),
            (&next, 4, 80.0),
        ] {
            if ms == 0.0 {
                s.renew();
            }
            step(&mut s, &v, c, &rings(n), ms, false);
        }
        let before: Vec<Pose> = live(&s).iter().map(|r| r.pose()).collect();
        s.renew();
        step(&mut s, &v, &first, &rings(1), 0.0, false);
        for p in before {
            let on =
                |r: &&Shown| near(&v, r.pose().at, p.at) && (r.pose().alpha - p.alpha).abs() < 0.01;
            assert!(s.shown.iter().any(|r| on(&r)), "a jump");
        }
        assert!(!step(&mut s, &v, &first, &rings(1), 300.0, false));
    }

    #[test]
    fn the_camera_takes_rings_in_and_lets_them_out() {
        let places = grid(6, 5.0);
        let (near, far) = (flat(5.0), flat(4.0));
        let r = rings(36);
        let mut s = Stage::default();
        s.renew();
        step(
            &mut s,
            &near,
            &layout(discs(&near, &places)),
            &r,
            16.0,
            false,
        );
        step(
            &mut s,
            &near,
            &layout(discs(&near, &places)),
            &r,
            300.0,
            false,
        );
        let less = layout(discs(&far, &places));
        assert!(step(&mut s, &far, &less, &r, 16.0, false));
        assert_eq!(live(&s).len(), less.len());
        let full = live(&s)
            .iter()
            .map(|r| r.parts.iter().map(|p| p.1).sum::<u32>())
            .sum::<u32>();
        assert_eq!(full, 360, "the parts are added as well");
        assert!(!step(&mut s, &far, &less, &r, 300.0, false));
        assert!(step(
            &mut s,
            &near,
            &layout(discs(&near, &places)),
            &r,
            16.0,
            false
        ));
        assert_eq!(live(&s).len(), 36);
        // What comes from out of sight is simply there.
        let mut s = Stage::default();
        let all = layout(discs(&near, &places));
        s.renew();
        step(&mut s, &near, &all[..20], &r, 16.0, true);
        assert!(!step(&mut s, &near, &all, &r, 16.0, false));
        assert!(!step(&mut s, &near, &all[..9], &r, 16.0, false) && s.shown.len() == 9);
        // The first ones leave the screen while others stay and come in.
        for cut in [3..20, 9..36, 0..12, 30..36, 5..31] {
            assert!(!step(&mut s, &near, &all[cut.clone()], &r, 16.0, false));
            assert_eq!(s.shown.len(), cut.len());
            for c in &all[cut] {
                let ring = s.shown.iter().find(|r| r.index == Some(c.lead.index));
                let ring = ring.expect("a ring for every group");
                assert_eq!((ring.to.at, ring.count), (c.lead.world, c.count()));
                assert_eq!(ring.members, [c.lead.index]);
            }
        }
    }

    #[test]
    fn reduced_motion_is_at_once() {
        let v = flat(5.0);
        let mut s = Stage::default();
        for side in [1, 3, 2] {
            s.renew();
            let all = layout(discs(&v, &grid(side, 5.0)));
            assert!(!step(&mut s, &v, &all, &rings(9), 16.0, true));
            assert_eq!(s.shown.len(), all.len());
            assert!(s.shown.iter().all(|r| r.pose().alpha == 1.0));
        }
    }

    #[test]
    fn rings_take_in_lone_points_that_lie_under_them() {
        let places = grid(24, 6.0);
        for v in [
            view(6.0, 60.0, Projection::Mercator),
            view(4.6, 0.0, Projection::Mercator),
            view(3.0, 0.0, Projection::Globe),
        ] {
            let all = mixed(&v, &places);
            let (n, sum) = (all.len(), all.iter().map(|d| d.count).sum::<u32>());
            let out = layout(all);
            assert!(out.len() < n);
            assert_eq!(out.iter().map(Cluster::count).sum::<u32>(), sum);
            assert_eq!(out.iter().flat_map(Cluster::members).count(), n);
            for (i, a) in out.iter().enumerate() {
                for b in &out[..i] {
                    let (p, q) = (a.lead, b.lead);
                    let far = (p.at[0] - q.at[0]).hypot(p.at[1] - q.at[1]);
                    let deep = p.r + q.r - far;
                    let most =
                        [8.0, 4.0, TOUCH][usize::from(a.is_ring()) + usize::from(b.is_ring())];
                    assert!(deep <= most + 1e-3, "{deep} of {most}");
                }
            }
        }
    }

    fn at(index: u32, x: f32, r: f32, count: u32) -> Disc {
        Disc {
            index,
            world: World {
                x: 0.5 + f64::from(x) * 1e-6,
                y: 0.5,
            },
            at: [x, 0.0],
            r,
            count,
        }
    }

    #[test]
    fn lone_points_become_a_ring_with_room_for_its_number() {
        // A little over each other is no reason.
        let out = layout(vec![
            at(0, 0.0, 13.5, 1),
            at(1, 20.0, 13.5, 1),
            at(2, 50.0, 20.0, 9),
        ]);
        assert!(out.len() == 3, "{out:?}");
        let out = layout(vec![at(0, 0.0, 13.5, 1), at(1, 18.0, 13.5, 1)]);
        assert!(out.len() == 1 && out[0].is_formed() && out[0].lead.r > 16.0);
        assert_eq!(out[0].count(), 2);
        // The new ring is larger than the point was and meets the next one.
        let out = layout(vec![
            at(0, 0.0, 13.5, 1),
            at(1, -10.0, 13.5, 1),
            at(2, 23.0, 13.5, 1),
        ]);
        assert_eq!((out.len(), out[0].count()), (1, 3));
    }

    #[test]
    fn a_flat_map_leaves_lone_points() {
        for zoom in [6.0, 6.5] {
            // Half as far apart as the cells: 48 pixels.
            let out = layout(
                mixed(&flat(zoom), &grid(20, 7.0)[..])
                    .into_iter()
                    .map(|d| Disc {
                        r: d.r.min(23.0),
                        ..d
                    })
                    .collect(),
            );
            assert!(out.iter().all(|c| c.others.is_empty()));
        }
    }

    #[test]
    fn what_is_taken_in_is_held_for_a_while() {
        let two = |x| vec![at(0, 0.0, 20.0, 9), at(1, x, 20.0, 5)];
        let free = HashMap::new();
        let held = HashMap::from([(1, 0)]);
        assert_eq!(super::layout(two(39.0), &free).len(), 1);
        assert_eq!(super::layout(two(40.0), &free).len(), 2);
        assert_eq!(super::layout(two(41.0), &held).len(), 1);
        // The web leaves two pixels between rings.
        assert_eq!(super::layout(two(42.0), &held).len(), 2);
        // A trembling pinch at the border changes the rings once.
        let v = flat(5.0);
        let mut s = Stage::default();
        s.renew();
        look(&mut s, &v, two(40.0), &rings(2), 300.0);
        look(&mut s, &v, two(39.4), &rings(2), 16.0);
        look(&mut s, &v, two(39.4), &rings(2), 300.0);
        for i in 0..20 {
            assert!(!look(
                &mut s,
                &v,
                two(39.4 + (i % 2) as f32),
                &rings(2),
                16.0
            ));
        }
    }

    #[test]
    fn a_ring_let_out_early_goes_on() {
        let v = flat(5.0);
        let two = |x| vec![at(0, 0.0, 20.0, 9), at(1, x, 20.0, 5)];
        let mut s = Stage::default();
        s.renew();
        look(&mut s, &v, two(60.0), &rings(2), 300.0);
        look(&mut s, &v, two(60.0), &rings(2), 300.0);
        look(&mut s, &v, two(30.0), &rings(2), 0.0);
        look(&mut s, &v, two(30.0), &rings(2), 50.0);
        let gone = s.shown.iter().find(|r| r.index.is_none()).unwrap().pose();
        assert!(gone.alpha > 0.3 && gone.alpha < 1.0);
        look(&mut s, &v, two(60.0), &rings(2), 0.0);
        assert_eq!(s.shown.len(), 2);
        let back = s.shown.iter().find(|r| r.index == Some(1)).unwrap();
        assert!((back.pose().alpha - gone.alpha).abs() < 0.01 && back.ink == 1.0);
        assert!(!look(&mut s, &v, two(60.0), &rings(2), 300.0));
    }

    #[test]
    fn no_ring_is_without_its_number() {
        let places = grid(8, 5.0);
        let mut s = Stage::default();
        let r = rings(64);
        s.renew();
        let v = flat(5.0);
        look(&mut s, &v, discs(&v, &places), &r, 300.0);
        look(&mut s, &v, discs(&v, &places), &r, 300.0);
        for i in 0..40 {
            // Away in 400 ms, then other data and closer again.
            let v = flat(5.0 - 2.0 * f64::from((40 - i).min(25).min(i)) / 25.0);
            let few = &places[..if i < 30 { 64 } else { 20 }];
            if i == 30 {
                s.renew();
            }
            look(&mut s, &v, discs(&v, few), &r, 16.0);
            for x in &s.shown {
                let seen = x.pose().alpha;
                assert!(
                    x.ink + 0.01 >= seen || seen < 0.7,
                    "{seen} without {}",
                    x.ink
                );
                assert!(x.index.is_some() || x.age < FADE_MS);
            }
        }
    }

    #[test]
    fn a_number_stays_when_the_grid_changes() {
        // Four rings become one a little aside, and four again.
        let v = flat(5.0);
        let (four, one) = (grid(2, 5.0), grid(1, 5.0));
        let mut s = Stage::default();
        for (places, n) in [(&four, 4), (&one, 1), (&four, 4)] {
            let c = layout(discs(&v, places));
            s.renew();
            step(&mut s, &v, &c, &rings(n), 0.0, false);
            if n == 1 {
                let r = live(&s)[0];
                assert!(r.pose().alpha == 1.0 && r.ink == 1.0);
            }
            step(&mut s, &v, &c, &rings(n), 80.0, false);
            assert!(live(&s).iter().all(|r| r.ink == 1.0));
            step(&mut s, &v, &c, &rings(n), 300.0, false);
        }
    }
}
