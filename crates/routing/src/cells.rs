//! Shortest ways across the cells of the network.
//!
//! The network is cut into nested cells (`cut.rs`). For every cell the file
//! has the costs from each state that enters it to each state that leaves it,
//! inside the cell. A search looks into the small cells at both ends of a
//! route and passes the rest over the largest cells it can ("multi-level
//! overlay": D. Delling, A. Goldberg, T. Pajor, R. Werneck, Customizable Route
//! Planning in Road Networks, Transportation Science 51(2), 2017). A cell is
//! computed from its own roads alone.
//!
//! Costs are kept for the vehicle that fits everywhere and nothing to avoid,
//! together with the road kinds and limits met on those shortest ways. When a
//! request may not use them, the cell has either costs for its case or is
//! looked into: the answer is always exact.

use crate::cancel::Cancel;
use crate::format::{Damaged, NONE, phase};
use crate::heap::Labels;
use crate::pages::{Bits, GROUP, Pages, ROWS, bits};
use crate::query::{Halt, PATIENCE};
use crate::roads::{Roads, Step, phase_of};
use crate::spread::{Ahead, spread, together};
use crate::vehicle::Limits;
use geocore::Coord;
use rayon::prelude::*;

/// Numbers of the cells of a junction.
#[derive(Clone, Copy)]
pub struct Map<'a> {
    /// The number of a smallest cell is that of its first page of junctions.
    /// For every page: how many of its cell are before it.
    pub pages: &'a [u8],
    /// By level from the second one: the cell by the group of pages. Cells of
    /// the second level begin at a group.
    pub up: [&'a [u32]; crate::cut::LEVELS - 1],
}

impl Map<'_> {
    pub fn levels(&self) -> usize {
        1 + self.up.iter().take_while(|u| !u.is_empty()).count()
    }

    pub fn count(&self, level: usize) -> usize {
        match level {
            1 => self.pages.len(),
            l => self.up[l - 2].last().map_or(0, |c| *c as usize + 1),
        }
    }

    pub fn leaf(&self, junction: u32) -> Result<u32, Damaged> {
        let i = junction as usize / ROWS;
        let before = self.pages.get(i).copied().ok_or(Damaged)?;
        (i as u32).checked_sub(before.into()).ok_or(Damaged)
    }

    /// Levels are counted from 1.
    pub fn up(&self, leaf: u32, level: usize) -> Result<u32, Damaged> {
        if level == 1 {
            return Ok(leaf);
        }
        self.up[level - 2]
            .get(leaf as usize / (GROUP / ROWS))
            .copied()
            .ok_or(Damaged)
    }

    /// Junctions of a smallest cell; some numbers may not be used.
    fn junctions(&self, leaf: u32) -> std::ops::Range<u32> {
        let after = &self.pages[leaf as usize + 1..];
        let more = after.iter().take_while(|b| **b > 0).count();
        leaf * ROWS as u32..(leaf + 1 + more as u32) * ROWS as u32
    }

    /// Is there a smallest cell of this number?
    fn is_leaf(&self, roads: &Roads, page: u32) -> bool {
        self.pages[page as usize] == 0 && roads.view.node(page * ROWS as u32).is_ok()
    }
}

/// Costs of the cells of one level and profile: where each begins, and all.
#[derive(Clone, Copy)]
pub struct Level<'a> {
    pub index: Index<'a>,
    pub data: &'a [u8],
}

#[derive(Clone, Copy)]
pub enum Index<'a> {
    Plain(&'a [u32]),
    Paged(Pages<'a>),
}

const HEAD: usize = 16;
const VARIANT: usize = 16;

/// One cell:
///
/// ```text
/// states that enter, states that leave: u16 each
/// width of their numbers in bits: u8 each; variants: u8; 0: u8
/// the smallest number of each list: u32 each
/// variants, 16 bytes each: kinds avoided, kinds met, 1 for the usual truck
///     and larger, width of a cost: u8 each; number of the limits met, the
///     smallest cost, place of the costs from the start of the cell: u32 each
/// numbers of the states, ascending, less the smallest
/// costs by variant, a row for each state that enters, less the smallest;
///     all bits set: there is no way
/// ```
#[derive(Clone, Copy)]
pub struct Cell<'a> {
    bytes: &'a [u8],
    ins: usize,
    outs: usize,
    widths: [u32; 2],
    low: [u32; 2],
    variants: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct Variant {
    pub kinds: u32,
    pub limit: u32,
    width: u32,
    low: u32,
    at: usize,
}

fn int(b: &[u8], at: usize) -> Result<u32, Damaged> {
    let b = b.get(at..).and_then(|b| b.first_chunk::<4>());
    b.map(|b| u32::from_le_bytes(*b)).ok_or(Damaged)
}

impl<'a> Cell<'a> {
    fn new(bytes: &'a [u8]) -> Result<Self, Damaged> {
        let head = bytes.first_chunk::<HEAD>().ok_or(Damaged)?;
        let sizes = int(head, 0)?;
        Ok(Self {
            bytes,
            ins: (sizes & 0xffff) as usize,
            outs: (sizes >> 16) as usize,
            widths: [head[4], head[5]].map(u32::from),
            low: [int(head, 8)?, int(head, 12)?],
            variants: head[6].into(),
        })
    }

    /// `list`: 0 — states that enter, 1 — that leave.
    fn len(&self, list: usize) -> usize {
        [self.ins, self.outs][list]
    }

    fn list(&self, list: usize) -> Result<&'a [u8], Damaged> {
        let first = HEAD + self.variants * VARIANT;
        let skip = if list == 0 {
            0
        } else {
            (self.ins * self.widths[0] as usize).div_ceil(8)
        };
        self.bytes.get(first + skip..).ok_or(Damaged)
    }

    fn state(&self, list: usize, data: &[u8], i: usize) -> Result<u32, Damaged> {
        let v = bits(data, self.widths[list], i).ok_or(Damaged)?;
        Ok(self.low[list].wrapping_add(v))
    }

    fn states(&self, list: usize) -> Result<Vec<u32>, Damaged> {
        let data = self.list(list)?;
        (0..self.len(list))
            .map(|i| self.state(list, data, i))
            .collect()
    }

    fn find(&self, list: usize, state: u32) -> Result<Option<usize>, Damaged> {
        let data = self.list(list)?;
        let (mut a, mut z) = (0, self.len(list));
        while a < z {
            let m = usize::midpoint(a, z);
            let v = self.state(list, data, m)?;
            match v.cmp(&state) {
                std::cmp::Ordering::Equal => return Ok(Some(m)),
                std::cmp::Ordering::Less => a = m + 1,
                std::cmp::Ordering::Greater => z = m,
            }
        }
        Ok(None)
    }

    /// Costs that hold for this search, if the cell has them.
    fn variant(&self, r: &Roads, heavy: bool) -> Result<Option<Variant>, Damaged> {
        for i in 0..self.variants {
            let at = HEAD + i * VARIANT;
            let b = int(self.bytes, at)?;
            let [avoid, kinds, usual, width] = b.to_le_bytes().map(u32::from);
            let limit = int(self.bytes, at + 4)?;
            // The best of more ways than are allowed, but an allowed one.
            if avoid & !r.avoid == 0
                && kinds & r.avoid == 0
                && (usual == 0 || heavy)
                && (limit == 0 || r.fits.is_empty() || r.fits.get(limit as usize) == Some(&true))
            {
                return Ok(Some(Variant {
                    kinds,
                    limit,
                    width,
                    low: int(self.bytes, at + 8)?,
                    at: int(self.bytes, at + 12)? as usize,
                }));
            }
        }
        Ok(None)
    }

    /// Calls `f` with every state that can be reached and the cost.
    fn row(&self, v: &Variant, i: usize, mut f: impl FnMut(u32, u32)) -> Result<(), Damaged> {
        let costs = self.bytes.get(v.at..).ok_or(Damaged)?;
        let names = self.list(1)?;
        let none = ((1u64 << v.width.min(32)) - 1) as u32;
        for j in 0..self.outs {
            let c = bits(costs, v.width, i * self.outs + j).ok_or(Damaged)?;
            if c != none {
                f(self.state(1, names, j)?, v.low.wrapping_add(c));
            }
        }
        Ok(())
    }

    fn column(&self, v: &Variant, j: usize, mut f: impl FnMut(u32, u32)) -> Result<(), Damaged> {
        let costs = self.bytes.get(v.at..).ok_or(Damaged)?;
        let names = self.list(0)?;
        let none = ((1u64 << v.width.min(32)) - 1) as u32;
        for i in 0..self.ins {
            let c = bits(costs, v.width, i * self.outs + j).ok_or(Damaged)?;
            if c != none {
                f(self.state(0, names, i)?, v.low.wrapping_add(c));
            }
        }
        Ok(())
    }
}

/// Cells that a search must look into: those of its ends.
#[derive(Default, Clone)]
pub struct Opened(Vec<Vec<u32>>);

impl Opened {
    fn add(&mut self, map: &Map, junction: u32, levels: usize) -> Result<(), Damaged> {
        self.0.resize(levels, Vec::new());
        let leaf = map.leaf(junction)?;
        for l in 1..=levels {
            let c = map.up(leaf, l)?;
            if let Err(i) = self.0[l - 1].binary_search(&c) {
                self.0[l - 1].insert(i, c);
            }
        }
        Ok(())
    }

    /// The cells of one more junction.
    pub fn open(&mut self, net: &Net, junction: u32) -> Result<(), Damaged> {
        self.add(&net.map, junction, net.levels.len())
    }

    fn has(&self, level: usize, cell: u32) -> bool {
        self.0
            .get(level - 1)
            .is_some_and(|l| l.binary_search(&cell).is_ok())
    }
}

/// A move by road: from a state to a state, how.
pub type Taken = (u32, u32, Step);

/// What a junction belongs to in a search.
type Place<'a> = Option<(usize, u32, Cell<'a>, Variant)>;

/// From a state to a state, how, at what cost.
pub type Move = (u32, u32, Via, u32);

/// Where a way of a known cost most likely goes: from every place on it the
/// rest is not much faster than the whole.
#[derive(Clone, Copy)]
struct Corridor {
    to: Coord,
    /// Metres in a unit of longitude; the cost of a metre.
    narrow: f64,
    pace: f64,
    cost: f64,
}

impl Corridor {
    const ANY: Self = Self {
        to: Coord { lon: 0, lat: 0 },
        narrow: 0.0,
        pace: 0.0,
        cost: f64::INFINITY,
    };
    /// Metres in a unit of latitude.
    const UNIT: f64 = 0.011_13;
    /// How the pace of the rest may differ from that of the whole.
    const PACE: f64 = 0.6;

    fn new(from: Coord, to: Coord, cost: u32) -> Self {
        let mut c = Self {
            to,
            narrow: Self::UNIT * to.lat_deg().to_radians().cos(),
            pace: 0.0,
            cost: cost.into(),
        };
        c.pace = Self::PACE * c.cost / c.metres(from).max(1.0);
        c
    }

    fn metres(&self, p: Coord) -> f64 {
        let x = f64::from(p.lon) - f64::from(self.to.lon);
        let y = f64::from(p.lat) - f64::from(self.to.lat);
        (x * self.narrow).hypot(y * Self::UNIT)
    }

    fn has(&self, spent: u32, p: Coord) -> bool {
        f64::from(spent) + self.pace * self.metres(p) <= self.cost
    }
}

/// The graph of a search over the cells.
#[derive(Clone)]
pub struct Net<'a> {
    pub roads: Roads<'a>,
    pub map: Map<'a>,
    /// Smallest cells first.
    pub levels: Vec<Level<'a>>,
    /// Is the truck not smaller than the usual one?
    pub heavy: bool,
}

/// How a label was reached: 0 — by road, else over a cell of this level.
type Via = u32;

impl<'a> Net<'a> {
    pub fn cell(&self, level: usize, cell: u32) -> Result<Cell<'a>, Damaged> {
        let l = self.levels.get(level - 1).ok_or(Damaged)?;
        let at = match l.index {
            Index::Plain(v) => v.get(cell as usize).copied(),
            Index::Paged(p) => p.first(cell as usize),
        };
        let at = at.ok_or(Damaged)?;
        Cell::new(l.data.get(at as usize * 4..).ok_or(Damaged)?)
    }

    /// The largest closed cell of a junction whose costs hold, below a level.
    fn place(
        &self,
        junction: u32,
        below: usize,
        opened: Option<&Opened>,
    ) -> Result<Place<'a>, Damaged> {
        let leaf = self.map.leaf(junction)?;
        for l in (1..below).rev() {
            let c = self.map.up(leaf, l)?;
            if opened.is_some_and(|o| o.has(l, c)) {
                continue;
            }
            let cell = self.cell(l, c)?;
            if let Some(v) = cell.variant(&self.roads, self.heavy)? {
                return Ok(Some((l, c, cell, v)));
            }
        }
        Ok(None)
    }

    /// Everything reached from a state in one move: state, cost, [`Via`].
    pub fn forward(
        &self,
        state: u32,
        opened: &Opened,
        mut f: impl FnMut(u32, u32, Via),
    ) -> Result<(), Damaged> {
        if phase_of(state) == phase::OPEN
            && let Some((l, _, cell, v)) =
                self.place(self.roads.at(state)?, self.levels.len() + 1, Some(opened))?
        {
            if let Some(i) = cell.find(0, state)? {
                cell.row(&v, i, |s, c| f(s, c, l as u32))?;
            }
            return Ok(());
        }
        self.roads.forward(state, |s| f(s.state, s.weight, 0))
    }

    fn backward(
        &self,
        state: u32,
        opened: &Opened,
        mut f: impl FnMut(u32, u32, Via),
    ) -> Result<(), Damaged> {
        if phase_of(state) != phase::OPEN {
            return self.roads.backward(state, |s| f(s.state, s.weight, 0));
        }
        let top = self.levels.len() + 1;
        let column = |junction: u32, f: &mut dyn FnMut(u32, u32, Via), seen: &mut Vec<_>| {
            let Some((l, c, cell, v)) = self.place(junction, top, Some(opened))? else {
                return Ok::<_, Damaged>(true);
            };
            if !seen.contains(&(l, c)) {
                seen.push((l, c));
                if let Some(j) = cell.find(1, state)? {
                    cell.column(&v, j, |s, w| f(s, w, l as u32))?;
                }
            }
            Ok(false)
        };
        let mut seen = Vec::new();
        if self.roads.profile != crate::cost::FOOT {
            if column(self.roads.before(state)?, &mut f, &mut seen)? {
                self.roads.backward(state, |s| f(s.state, s.weight, 0))?;
            }
            return Ok(());
        }
        // On foot one may come to a junction from several cells.
        let mut steps: Vec<Step> = Vec::new();
        self.roads.backward(state, |s| steps.push(s))?;
        for s in steps {
            if column(s.state >> 2, &mut f, &mut seen)? {
                f(s.state, s.weight, 0);
            }
        }
        Ok(())
    }

    /// The cells to be looked into for these ends of a search.
    pub fn opened(
        &self,
        from: &[(u32, u32)],
        to: &[(u32, u32)],
        patience: &mut impl FnMut() -> Result<(), Halt>,
    ) -> Result<Opened, Halt> {
        let mut out = Opened::default();
        let levels = self.levels.len();
        for n in &self.roads.shut.junctions {
            patience()?;
            out.add(&self.map, *n, levels)?;
        }
        let foot = self.roads.profile == crate::cost::FOOT;
        for (list, own, back) in [(from, phase::START, false), (to, phase::END, true)] {
            // Zones closed to through traffic may lie in several cells.
            let mut seen = std::collections::HashSet::new();
            let mut queue: Vec<u32> = list.iter().map(|s| s.0).collect();
            for s in &queue {
                out.add(&self.map, self.roads.at(*s)?, levels)?;
                if !foot {
                    out.add(&self.map, self.roads.before(*s)?, levels)?;
                }
            }
            queue.retain(|s| phase_of(*s) == own);
            while let Some(s) = queue.pop() {
                if !seen.insert(s) {
                    continue;
                }
                patience()?;
                let place = if back && !foot {
                    self.roads.before(s)?
                } else {
                    self.roads.at(s)?
                };
                out.add(&self.map, place, levels)?;
                let add = |x: Step| {
                    if phase_of(x.state) == own {
                        queue.push(x.state);
                    }
                };
                if back {
                    self.roads.backward(s, add)?;
                } else {
                    self.roads.forward(s, add)?;
                }
            }
        }
        Ok(out)
    }

    /// Searches from both ends until the best way is certain, or, if `wide`,
    /// until everything up to that much of its cost is known. The state where
    /// they meet and the cost.
    pub fn meet(
        &self,
        [fwd, bwd]: [&mut Labels; 2],
        opened: &Opened,
        wide: Option<f64>,
        patience: &mut impl FnMut() -> Result<(), Halt>,
    ) -> Result<Option<(u32, u32)>, Halt> {
        let mut best: Option<(u32, u32)> = None;
        for l in fwd.all() {
            let d = l.dist.saturating_add(bwd.dist(l.node));
            if d < best.map_or(u32::MAX, |b| b.1) {
                best = Some((l.node, d));
            }
        }
        let mut disk = [Ahead::new(), Ahead::new()];
        loop {
            patience()?;
            let (f, b) = (fwd.peek(), bwd.peek());
            let done = match (wide, best) {
                (Some(k), Some((_, c))) => {
                    let most = (f64::from(c) * k) as u32;
                    f.is_none_or(|f| f > most) && b.is_none_or(|b| b > most)
                }
                (None, Some((_, c))) => f.zip(b).is_none_or(|(f, b)| f.saturating_add(b) >= c),
                // One side has seen all it can.
                (_, None) => f.is_none() || b.is_none(),
            };
            if done {
                return Ok(best);
            }
            let ahead = f.is_some_and(|f| b.is_none_or(|b| f <= b));
            let (own, other) = if ahead {
                (&mut *fwd, &*bwd)
            } else {
                (&mut *bwd, &*fwd)
            };
            let Some((label, d)) = own.pop() else {
                return Ok(best);
            };
            let state = own.get(label).node;
            let mut add = |s: u32, c: u32, via: Via| {
                let n = d.saturating_add(c);
                own.improve(s, n, label, via);
                let whole = n.saturating_add(other.dist(s));
                if whole < best.map_or(u32::MAX, |b| b.1) {
                    best = Some((s, whole));
                }
            };
            let disk = &mut disk[usize::from(ahead)];
            disk.begin();
            if ahead {
                self.forward(state, opened, &mut add)?;
            } else {
                self.backward(state, opened, &mut add)?;
            }
            self.read(&disk.next(own), &mut (), |(), s| {
                if ahead {
                    self.forward(s, opened, |_, _, _| ())
                } else {
                    self.backward(s, opened, |_, _, _| ())
                }
            });
        }
    }

    /// Has the places where a search goes next read by several threads. What
    /// is damaged the search itself will find.
    pub fn read<S: Default>(
        &self,
        states: &[u32],
        own: &mut S,
        f: impl Fn(&mut S, u32) -> Result<(), Damaged> + Sync,
    ) {
        if !states.is_empty() {
            let _ = together(states, own, |own, s| f(own, *s));
        }
    }

    /// Shortest ways from a state inside a cell and one step out of it.
    /// `target`: stop there, and do not go where it will not be found.
    fn inside(
        &self,
        labels: &mut Labels,
        (level, cell): (usize, u32),
        from: u32,
        target: Option<(u32, Corridor)>,
    ) -> Result<(), Damaged> {
        labels.clear();
        labels.improve(from, 0, NONE, 0);
        while let Some((label, d)) = labels.pop() {
            let state = labels.get(label).node;
            if target.is_some_and(|t| t.0 == state) {
                break;
            }
            let junction = self.roads.at(state)?;
            if let Some((_, c)) = &target
                && !c.has(d, self.roads.view.node(junction)?)
            {
                continue;
            }
            if self.map.up(self.map.leaf(junction)?, level)? != cell {
                continue;
            }
            let mut add = |s, c: u32, via| labels.improve(s, d.saturating_add(c), label, via);
            match self.place(junction, level, None)? {
                Some((l, _, cell, v)) => {
                    if let Some(i) = cell.find(0, state)? {
                        cell.row(&v, i, |s, c| add(s, c, l as u32))?;
                    }
                }
                None => self.roads.forward(state, |s| {
                    if phase_of(s.state) == phase::OPEN {
                        add(s.state, s.weight, 0);
                    }
                })?,
            }
        }
        Ok(())
    }

    /// Replaces a move over a cell by steps along roads.
    pub fn unpack(
        &self,
        labels: &mut Labels,
        whole: Move,
        out: &mut Vec<Taken>,
        patience: &mut impl FnMut() -> Result<(), Halt>,
    ) -> Result<(), Halt> {
        let mut stack = vec![whole];
        while let Some((from, to, via, cost)) = stack.pop() {
            patience()?;
            if via == 0 {
                let mut best: Option<Step> = None;
                self.roads.forward(from, |s| {
                    if s.state == to && best.is_none_or(|b| s.weight < b.weight) {
                        best = Some(s);
                    }
                })?;
                out.push((from, to, best.ok_or(Damaged)?));
                continue;
            }
            let level = via as usize;
            let leaf = self.map.leaf(self.roads.at(from)?)?;
            let cell = self.map.up(leaf, level)?;
            // The cost is known, so a guess about the way can be checked.
            let view = &self.roads.view;
            let ends = [from, to].map(|s| view.node(self.roads.at(s)?));
            let [a, b] = ends;
            let narrow = Corridor::new(a?, b?, cost);
            self.inside(labels, (level, cell), from, Some((to, narrow)))?;
            if labels.dist(to) != cost {
                self.inside(labels, (level, cell), from, Some((to, Corridor::ANY)))?;
            }
            let mut l = labels.get(labels.find(to).ok_or(Damaged)?);
            while l.parent != NONE {
                let p = labels.get(l.parent);
                // Strictly smaller cells, so the end is certain.
                stack.push((p.node, l.node, l.via, l.dist - p.dist));
                l = p;
            }
        }
        Ok(())
    }

    /// The roads of several moves.
    pub fn unpack_all(
        &self,
        labels: &mut Labels,
        moves: &[Move],
        cancel: &Cancel,
    ) -> Result<Vec<Vec<Taken>>, Halt> {
        spread(moves, labels, |labels, m| {
            let mut steps = 0usize;
            let mut out = Vec::new();
            self.unpack(labels, *m, &mut out, &mut || {
                steps += 1;
                if steps.is_multiple_of(PATIENCE) && cancel.is_cancelled() {
                    return Err(Halt::Stopped);
                }
                Ok(())
            })?;
            Ok(out)
        })
    }
}

// ------------------------------------------------------------------- build --

/// Costs of one level, as they are stored.
#[derive(Default)]
pub struct Built {
    pub index: Vec<u32>,
    pub data: Vec<u8>,
}

impl Built {
    pub fn level(&self) -> Level<'_> {
        Level {
            index: Index::Plain(&self.index),
            data: &self.data,
        }
    }
}

struct Case {
    avoid: u32,
    kinds: u32,
    usual: bool,
    limit: Limits,
    /// Rows for states that enter; `u32::MAX`: no way.
    costs: Vec<u32>,
}

/// States that enter a cell and that leave it.
fn borders(net: &Net, level: usize, cell: u32, children: &[u32]) -> Result<[Vec<u32>; 2], Damaged> {
    let (r, v) = (&net.roads, &net.roads.view);
    let foot = r.profile == crate::cost::FOOT;
    let of = |junction: u32| net.map.up(net.map.leaf(junction)?, level);
    let mut lists = [Vec::new(), Vec::new()];
    if level > 1 {
        for &c in children {
            let c = net.cell(level - 1, c)?;
            for (i, list) in lists.iter_mut().enumerate() {
                for s in c.states(i)? {
                    if i == 0 && (foot || of(r.before(s)?)? != cell)
                        || i == 1 && of(r.at(s)?)? != cell
                    {
                        list.push(s);
                    }
                }
            }
        }
        if foot {
            // A junction at the border of a smaller cell is at the border of
            // this one if one can come to it from outside.
            let mut kept = Vec::new();
            for s in std::mem::take(&mut lists[0]) {
                let mut outside = false;
                let mut failed = Ok(());
                r.backward(s, |b| match of(b.state >> 2) {
                    Ok(c) => outside |= c != cell && phase_of(b.state) == phase::OPEN,
                    Err(e) => failed = Err(e),
                })?;
                failed?;
                if outside {
                    kept.push(s);
                }
            }
            lists[0] = kept;
        }
    } else {
        for n in net.map.junctions(cell) {
            if v.node(n).is_err() {
                continue; // The number is not used.
            }
            for d in v.leaving(n)? {
                let u = v.ends(d)?.1;
                if of(u)? == cell {
                    continue;
                }
                let (come, leave) = if foot { (n, u) } else { (d ^ 1, d) };
                for (list, key) in lists.iter_mut().zip([come, leave]) {
                    list.extend(
                        r.states(key)?
                            .into_iter()
                            .filter(|s| phase_of(*s) == phase::OPEN),
                    );
                }
            }
        }
    }
    for l in &mut lists {
        l.sort_unstable();
        l.dedup();
    }
    Ok(lists)
}

fn case(
    net: &Net,
    labels: &mut Labels,
    at: (usize, u32),
    [ins, outs]: &[Vec<u32>; 2],
    usual: bool,
    limits: &[Limits],
) -> Result<Case, Damaged> {
    let mut costs = Vec::with_capacity(ins.len() * outs.len());
    let mut kinds = 0;
    let mut limit = Limits::NONE;
    let mut needed: Vec<bool> = Vec::new();
    for &i in ins {
        net.inside(labels, at, i, None)?;
        needed.clear();
        needed.resize(labels.all().len(), false);
        for &o in outs {
            let found = labels.find(o).filter(|_| o != i);
            costs.push(found.map_or(u32::MAX, |l| labels.get(l).dist));
            let mut l = found.unwrap_or(NONE);
            while l != NONE && !std::mem::replace(&mut needed[l as usize], true) {
                let own = labels.get(l);
                l = own.parent;
                if l == NONE {
                    break;
                }
                let from = labels.get(l).node;
                if own.via == 0 {
                    let mut best: Option<Step> = None;
                    net.roads.forward(from, |s| {
                        if s.state == own.node && best.is_none_or(|b| s.weight < b.weight) {
                            best = Some(s);
                        }
                    })?;
                    let s = best.ok_or(Damaged)?;
                    kinds |= s.kinds;
                    for l in s.limits.iter().filter(|l| **l != 0) {
                        limit = limit.and(&limits[*l as usize]);
                    }
                } else {
                    let place = net.place(net.roads.at(from)?, own.via as usize + 1, None)?;
                    let (_, _, _, v) = place.ok_or(Damaged)?;
                    kinds |= v.kinds;
                    limit = limit.and(&limits[v.limit as usize]);
                }
            }
        }
    }
    Ok(Case {
        avoid: net.roads.avoid,
        kinds,
        usual,
        limit,
        costs,
    })
}

fn compute(
    net: &Net,
    labels: &mut Labels,
    (level, cell): (usize, u32),
    children: &[u32],
    limits: &[Limits],
    usual: Option<(&[bool], &crate::vehicle::Load)>,
) -> Result<([Vec<u32>; 2], Vec<Case>), Damaged> {
    let at = (level, cell);
    let mut sides = borders(net, level, cell, children)?;
    let mut first = case(net, labels, at, &sides, false, limits)?;
    // States without any way across are of no use.
    let w = sides[1].len();
    let rows: Vec<bool> = first
        .costs
        .chunks(w.max(1))
        .map(|r| r.iter().any(|c| *c != u32::MAX))
        .collect();
    let columns: Vec<bool> = (0..w)
        .map(|j| (0..sides[0].len()).any(|i| first.costs[i * w + j] != u32::MAX))
        .collect();
    let mut i = 0;
    first.costs.retain(|_| {
        i += 1;
        columns[(i - 1) % w] && rows[(i - 1) / w]
    });
    let mut it = rows.iter();
    sides[0].retain(|_| *it.next().unwrap_or(&false));
    let mut it = columns.iter();
    sides[1].retain(|_| *it.next().unwrap_or(&false));

    let mut cases = vec![first];
    if !crate::cost::motor(net.roads.profile) {
        return Ok((sides, cases));
    }
    let avoids = if level > 1 { 0..8 } else { 0..1 };
    for avoid in avoids {
        let known = cases.iter().any(|c| {
            c.avoid & !avoid == 0
                && c.kinds & avoid == 0
                && usual.is_none_or(|(_, load)| c.limit.lets(load))
        });
        if known {
            continue;
        }
        let mut own = net.clone();
        own.roads.avoid = avoid;
        if let Some((fits, _)) = usual {
            own.roads.fits = fits;
            own.heavy = true;
        }
        let c = case(&own, labels, at, &sides, usual.is_some(), limits)?;
        cases.push(c);
    }
    Ok((sides, cases))
}

fn encode(sides: &[Vec<u32>; 2], cases: &[Case], numbers: &[u32], out: &mut Vec<u8>) {
    let start = out.len();
    let low = sides.each_ref().map(|s| s.first().copied().unwrap_or(0));
    let widths: [u32; 2] = std::array::from_fn(|i| {
        let last = sides[i].last().copied().unwrap_or(0);
        32 - (last - low[i]).leading_zeros()
    });
    out.extend_from_slice(&(sides[0].len() as u16).to_le_bytes());
    out.extend_from_slice(&(sides[1].len() as u16).to_le_bytes());
    out.extend([widths[0] as u8, widths[1] as u8, cases.len() as u8, 0]);
    out.extend_from_slice(&low[0].to_le_bytes());
    out.extend_from_slice(&low[1].to_le_bytes());
    let about = out.len();
    out.resize(about + cases.len() * VARIANT, 0);
    for i in 0..2 {
        let mut b = Bits::new(out);
        for s in &sides[i] {
            b.put(s - low[i], widths[i]);
        }
        b.finish();
    }
    for (k, c) in cases.iter().enumerate() {
        let real = || c.costs.iter().filter(|c| **c != u32::MAX);
        let low = real().min().copied().unwrap_or(0);
        let high = real().max().copied().unwrap_or(0);
        // One more value for "no way".
        let width = 32 - (high - low + 1).leading_zeros();
        let none = ((1u64 << width) - 1) as u32;
        let at = (out.len() - start) as u32;
        let head = [c.avoid as u8, c.kinds as u8, c.usual.into(), width as u8];
        let words = [u32::from_le_bytes(head), numbers[k], low, at];
        for (i, w) in words.iter().enumerate() {
            let p = about + k * VARIANT + i * 4;
            out[p..p + 4].copy_from_slice(&w.to_le_bytes());
        }
        let mut b = Bits::new(out);
        for v in &c.costs {
            b.put(if *v == u32::MAX { none } else { v - low }, width);
        }
        b.finish();
    }
    out.resize(out.len().next_multiple_of(4), 0);
}

/// Costs of all cells of the next level; `net` has the levels below it. New
/// combinations of limits are added to `limits`.
pub fn build(
    net: &Net,
    count: usize,
    limits: &mut Vec<Limits>,
    usual: Option<&crate::vehicle::Load>,
) -> anyhow::Result<Built> {
    let level = net.levels.len() + 1;
    let fits: Vec<bool> = match usual {
        Some(v) => limits.iter().map(|l| l.lets(v)).collect(),
        None => Vec::new(),
    };
    // Children of every cell are neighbours.
    let mut children: Vec<Vec<u32>> = vec![Vec::new(); if level > 1 { count } else { 0 }];
    if level > 1 {
        for leaf in 0..net.map.pages.len() as u32 {
            if !net.map.is_leaf(&net.roads, leaf) {
                continue;
            }
            let c = &mut children[net.map.up(leaf, level)? as usize];
            let own = net.map.up(leaf, level - 1)?;
            if c.last() != Some(&own) {
                c.push(own);
            }
        }
    }
    let mut out = Built::default();
    let mut known: std::collections::HashMap<Limits, u32> =
        limits.iter().copied().zip(0..).collect();
    const BATCH: usize = 1 << 12;
    for start in (0..count).step_by(BATCH) {
        let done: Vec<_> = (start..(start + BATCH).min(count))
            .into_par_iter()
            .map_init(Labels::default, |labels, c| {
                if level == 1 && !net.map.is_leaf(&net.roads, c as u32) {
                    return Ok(None);
                }
                let own = children.get(c).map_or(&[][..], |v| v);
                let usual = usual.map(|u| (&fits[..], u));
                compute(net, labels, (level, c as u32), own, limits, usual).map(Some)
            })
            .collect::<Result<_, Damaged>>()?;
        for r in done {
            out.index.push(u32::try_from(out.data.len() / 4)?);
            let Some((sides, cases)) = r else { continue };
            anyhow::ensure!(
                sides.iter().all(|s| s.len() < 1 << 16),
                "too many roads leave a cell"
            );
            let numbers: Vec<u32> = cases
                .iter()
                .map(|c| {
                    *known.entry(c.limit).or_insert_with(|| {
                        limits.push(c.limit);
                        limits.len() as u32 - 1
                    })
                })
                .collect();
            encode(&sides, &cases, &numbers, &mut out.data);
        }
    }
    out.data.extend_from_slice(&[0; 8]);
    Ok(out)
}
