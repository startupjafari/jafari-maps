//! Objects and people by the hexagons of the globe: what is counted for
//! `POST /api/v1/analytics/hexes`, apart from who asks and what for.
//! `docs/ANALYTICS.md` tells the rules.

use crate::catalog::index::{WorldBox, intersects, world_box};
use dataengine::cells::{BLOCK, Sum, TOP, find, sums};
use geocore::mercator::WorldPoint;
use geocore::{BBox, Coord};
use hexgrid::{Cell, FINEST};
use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

/// Cells in one answer; for more the resolution gets coarser.
pub const MAX_CELLS: usize = 20_000;
/// Parts of larger cells that are gone through one by one.
const MAX_PARTS: u64 = 16 * MAX_CELLS as u64;
/// A side of a cell is not shorter on the screen, CSS pixels at the equator;
/// one resolution coarser it is 2.6 times as long.
const MIN_SIDE: f64 = 12.0;

/// The finest resolution whose cells can be told apart at a zoom.
pub fn resolution_at(zoom: f64) -> u8 {
    let px = 512.0 * zoom.exp2() / std::f64::consts::TAU;
    let shown = |r: &u8| hexgrid::side(*r) * px >= MIN_SIDE;
    (0..=FINEST).rev().find(shown).unwrap_or(0)
}

/// West, south, east, north. It may go over the 180th meridian: then the east
/// is west of the west.
pub type Bounds = [f64; 4];

pub fn sound([w, s, e, n]: Bounds) -> bool {
    let turn = -180.0..=180.0;
    turn.contains(&w) && turn.contains(&e) && -90.0 <= s && s <= n && n <= 90.0
}

/// A window and around it as much as the cells on its edge need to be whole.
pub struct Frame {
    window: Bounds,
    exact: Vec<WorldBox>,
    /// One or two that have nothing in common.
    pub boxes: Vec<Bounds>,
    grown: Vec<WorldBox>,
}

/// From west to east without the jump at the 180th meridian.
fn split(w: f64, e: f64) -> Vec<[f64; 2]> {
    if e - w >= 360.0 {
        vec![[-180.0, 180.0]]
    } else if w < -180.0 {
        vec![[w + 360.0, 180.0], [-180.0, e]]
    } else if e > 180.0 {
        vec![[w, 180.0], [-180.0, e - 360.0]]
    } else {
        vec![[w, e]]
    }
}

fn on_world([w, s, e, n]: Bounds) -> WorldBox {
    world_box(&BBox {
        min: Coord::from_degrees(w, s),
        max: Coord::from_degrees(e, n),
    })
}

impl Frame {
    pub fn new(window: Bounds, resolution: u8) -> Self {
        let [w, s, mut e, n] = window;
        if e < w {
            e += 360.0;
        }
        let more = hexgrid::widest(resolution).to_degrees();
        let (south, north) = ((s - more).max(-90.0), (n + more).min(90.0));
        // So many degrees of longitude the same way is near the poles.
        let far = south.abs().max(north.abs()).to_radians();
        let aside = (more / far.cos().max(1e-9)).min(360.0);
        let boxes = |w, s, e, n| split(w, e).into_iter().map(move |[w, e]| [w, s, e, n]);
        let grown: Vec<Bounds> = boxes(w - aside, south, e + aside, north).collect();
        Self {
            window,
            exact: boxes(w, s, e, n).map(on_world).collect(),
            grown: grown.iter().copied().map(on_world).collect(),
            boxes: grown,
        }
    }

    /// Whether a point is in the window or around it as far as this frame goes.
    fn near(&self, at: Coord) -> bool {
        Self::within(&self.grown, WorldPoint::from_coord(at))
    }

    /// Which part of the globe the window is.
    fn share(&self) -> f64 {
        let [w, s, e, n] = self.window;
        let turn = if e < w { 360.0 } else { 0.0 };
        let high = n.to_radians().sin() - s.to_radians().sin();
        (e + turn - w) / 360.0 * high / 2.0
    }

    /// The box as the index of the layers knows it.
    pub fn grown(&self, n: usize) -> WorldBox {
        self.grown[n]
    }

    fn within(boxes: &[WorldBox], at: WorldPoint) -> bool {
        let at = [at.x, at.y, at.x, at.y];
        boxes.iter().any(|b| intersects(b, &at))
    }

    /// Whether a cell is one of the window.
    fn takes(&self, c: Cell) -> bool {
        let at = WorldPoint::from_coord(c.center());
        Self::within(&self.grown, at) && (Self::within(&self.exact, at) || c.touches(self.window))
    }
}

/// Objects by cells: whole cells of those that reach into the window.
pub struct Tally<'a> {
    frame: &'a Frame,
    resolution: u8,
    /// There were too many cells.
    folded: bool,
    /// `None`: outside of the window.
    counts: Vec<(Cell, Option<u64>)>,
    places: HashMap<Cell, u32>,
    used: usize,
    /// Neighbours in the index are mostly in one cell.
    last: Option<(Cell, u32)>,
}

impl<'a> Tally<'a> {
    pub fn new(frame: &'a Frame, resolution: u8) -> Self {
        Self {
            frame,
            resolution,
            folded: false,
            counts: Vec::new(),
            places: HashMap::new(),
            used: 0,
            last: None,
        }
    }

    /// The resolution to count again with, if this one has more cells than an
    /// answer may have.
    pub fn too_many(&mut self) -> Option<u8> {
        if self.used > MAX_CELLS {
            self.fold();
        }
        self.folded.then_some(self.resolution)
    }

    /// Goes on with coarser cells. What is counted then is only good to see
    /// which resolution will do: children do not fill their parent exactly.
    fn fold(&mut self) {
        self.folded = true;
        self.last = None;
        while self.used > MAX_CELLS && self.resolution > 0 {
            self.resolution -= 1;
            let inside = self.counts.iter().filter(|c| c.1.is_some());
            let up: HashSet<Cell> = inside.filter_map(|c| c.0.parent(self.resolution)).collect();
            self.used = up.len();
            self.places = up.iter().copied().zip(0..).collect();
            let in_order = up.into_iter().map(|c| (c, Some(0)));
            self.counts = in_order.collect();
        }
    }

    /// The cell of a place in the grown box `n`, if it is one of the window;
    /// good until the next call.
    pub fn find(&mut self, n: usize, at: WorldPoint, exact: Coord) -> Option<usize> {
        if self.used > MAX_CELLS {
            self.fold();
        }
        if !Frame::within(&self.frame.grown[n..=n], at) {
            return None;
        }
        let cell = Cell::at(exact, self.resolution)?;
        let place = match self.last {
            Some((c, i)) if c == cell => i,
            _ => match self.places.entry(cell) {
                Entry::Occupied(e) => *e.get(),
                Entry::Vacant(e) => {
                    // An object of the window is enough to know it.
                    let inside =
                        Frame::within(&self.frame.exact, at) || cell.touches(self.frame.window);
                    self.used += usize::from(inside);
                    self.counts.push((cell, inside.then_some(0)));
                    *e.insert(self.counts.len() as u32 - 1)
                }
            },
        };
        self.last = Some((cell, place));
        let place = place as usize;
        self.counts[place].1.is_some().then_some(place)
    }

    pub fn add(&mut self, place: usize) {
        if let Some(n) = &mut self.counts[place].1 {
            *n += 1;
        }
    }

    /// Cells with objects in the order of their indexes.
    pub fn finish(self) -> Vec<(Cell, u64)> {
        let all = self.counts.into_iter();
        let mut out: Vec<_> = all.filter_map(|(c, n)| Some((c, n?))).collect();
        out.retain(|(_, n)| *n > 0);
        out.sort_unstable_by_key(|(c, _)| *c);
        out
    }
}

type Counts = HashMap<Cell, f64>;

/// People by cells that have nothing in common, of several resolutions: where
/// a fine source knows something, that is taken instead of a coarse one.
#[derive(Default)]
struct Listed {
    cells: Counts,
    /// From the coarsest to the finest.
    resolutions: Vec<u8>,
    /// Some of a coarse cell was left to the parts of it that no fine source
    /// knows.
    rest: bool,
    /// By resolution: the sums of everything that is finer.
    sums: [OnceLock<Counts>; 16],
}

/// A difference between two sources that is only that of their rounding.
const NEGLIGIBLE: f64 = 0.01;

impl Listed {
    /// `all` are the cells of every source.
    fn new(all: impl IntoIterator<Item = (Cell, f64)>) -> Self {
        let mut levels: BTreeMap<u8, Counts> = BTreeMap::new();
        for (c, n) in all {
            if n.is_finite() && n > 0.0 {
                let level = levels.entry(c.resolution()).or_default();
                level.entry(c).or_insert(n);
            }
        }
        let mut out = Self::default();
        for (r, finer) in levels {
            out.refine(r, finer);
        }
        let known: HashSet<u8> = out.cells.keys().map(|c| c.resolution()).collect();
        out.resolutions = known.into_iter().collect();
        out.resolutions.sort_unstable();
        out
    }

    /// Puts finer cells in the place of the coarse ones they are in. People of
    /// a coarse cell that they do not have live in its other parts: at the
    /// edge of a country its own source knows only one side.
    fn refine(&mut self, resolution: u8, finer: Counts) {
        let mut over: HashMap<Cell, Vec<(Cell, f64)>> = HashMap::new();
        for (c, n) in finer {
            let above = (0..resolution).rev().filter_map(|r| c.parent(r));
            match above.into_iter().find(|a| self.cells.contains_key(a)) {
                Some(a) => over.entry(a).or_default().push((c, n)),
                None => {
                    self.cells.insert(c, n);
                }
            }
        }
        for (above, known) in over {
            let all = self.cells.remove(&above).unwrap_or(0.0);
            let rest = all - known.iter().map(|k| k.1).sum::<f64>();
            let free = above.children_count(resolution) - known.len() as u64;
            if rest > all * NEGLIGIBLE && free > 0 {
                self.rest = true;
                let within = |k: &(Cell, f64)| {
                    let up = above.resolution()..=resolution;
                    up.filter_map(|r| k.0.parent(r)).collect::<Vec<_>>()
                };
                let taken: HashSet<Cell> = known.iter().flat_map(within).collect();
                self.spread(above, resolution, rest / free as f64, &taken);
            }
            self.cells.extend(known);
        }
    }

    /// `each` to every cell of `resolution` under `c` that is not taken, in
    /// as few cells as it takes.
    fn spread(&mut self, c: Cell, resolution: u8, each: f64, taken: &HashSet<Cell>) {
        if !taken.contains(&c) {
            let n = each * c.children_count(resolution) as f64;
            self.cells.insert(c, n);
        } else if c.resolution() < resolution {
            for part in c.children(c.resolution() + 1) {
                self.spread(part, resolution, each, taken);
            }
        }
    }

    /// Whether people of this resolution are partly a guess: those of a
    /// larger cell are shared out evenly.
    fn guessed(&self, resolution: u8) -> bool {
        self.rest && self.resolutions.first().is_some_and(|r| *r < resolution)
    }

    /// Everything that is not coarser, by cells of this resolution.
    fn sums(&self, resolution: u8) -> &Counts {
        self.sums[usize::from(resolution.min(FINEST))].get_or_init(|| {
            let mut out = Counts::new();
            for (c, n) in &self.cells {
                if let Some(c) = c.parent(resolution) {
                    *out.entry(c).or_default() += n;
                }
            }
            out
        })
    }

    /// People of a cell and whether they are only a share of a larger one.
    fn of(&self, c: Cell) -> (f64, bool) {
        let resolution = c.resolution();
        for r in self.resolutions.iter().take_while(|r| **r < resolution) {
            let above = c.parent(*r);
            if let Some((a, n)) = above.and_then(|a| Some((a, self.cells.get(&a)?))) {
                return (n / a.children_count(resolution) as f64, true);
            }
        }
        (self.sums(resolution).get(&c).copied().unwrap_or(0.0), false)
    }

    /// Cells of the window with people, in the order of their indexes.
    /// `None`: more than an answer may have.
    fn cells(&self, frame: &Frame, resolution: u8) -> Option<Vec<Cell>> {
        // The frame of a fine resolution is too narrow for large cells.
        let around = Frame::new(frame.window, self.resolutions.first().map_or(0, |r| *r));
        // Parts may lie outside of their cell, so its middle decides.
        let larger = |c: &&Cell| c.resolution() < resolution && around.near(c.center());
        let larger: Vec<Cell> = self.cells.keys().filter(larger).copied().collect();
        let parts: u64 = larger.iter().map(|c| c.children_count(resolution)).sum();
        let mut out = Vec::new();
        if parts > MAX_PARTS {
            // A small window in large cells: it is quicker to fill it. Many
            // times more than allowed need not be listed to be counted.
            if frame.share() * hexgrid::count(resolution) as f64 > 4.0 * MAX_CELLS as f64 {
                return None;
            }
            out = hexgrid::cover(frame.window, resolution, MAX_CELLS)?;
        } else {
            let parts = larger.iter().flat_map(|c| c.children(resolution));
            for c in parts.chain(self.sums(resolution).keys().copied()) {
                if frame.takes(c) {
                    out.push(c);
                    if out.len() > MAX_CELLS {
                        return None;
                    }
                }
            }
        }
        out.retain(|c| self.of(*c).0 > 0.0);
        out.sort_unstable();
        Some(out)
    }
}

/// A source whose cells are too many to be listed: blocks of the finest ones,
/// that are read when they are needed, and sums of the coarse ones.
pub trait Packed: Send + Sync {
    /// Of the finest cells.
    fn resolution(&self) -> u8;
    /// Sums by the cells of a resolution up to [`TOP`], in order.
    fn level(&self, resolution: u8) -> &[Sum];
    /// The finest cells with this parent of the resolution [`BLOCK`], in order.
    fn block(&self, block: Cell) -> dataengine::Result<Vec<(Cell, f64)>>;
}

impl Packed for dataengine::cells::Counted {
    fn resolution(&self) -> u8 {
        self.overview.resolution
    }

    fn level(&self, resolution: u8) -> &[Sum] {
        self.overview.level(resolution)
    }

    fn block(&self, block: Cell) -> dataengine::Result<Vec<(Cell, f64)>> {
        Self::block(self, block)
    }
}

/// What the other sources change in a packed one.
struct Over {
    fine: Box<dyn Packed>,
    /// The finest cells that another source knows better, as the packed one
    /// has them; [`People::listed`] is there instead.
    replaced: HashMap<Cell, f64>,
    /// By resolution below that of the packed one: people that are more
    /// because of it, and cells the packed one does not have.
    more: Vec<HashMap<Cell, (f64, u32)>>,
    /// People of coarse sources that the packed one does not know, for each of
    /// its cells without people there.
    rests: Counts,
    /// The same as all people of each such cell.
    rest: Listed,
}

/// People of all sources together: a packed one or none, and the others.
pub struct People {
    listed: Listed,
    over: Option<Over>,
    /// Sources that told nothing the others do not know better.
    pub idle: Vec<String>,
}

impl People {
    pub fn new(
        all: impl IntoIterator<Item = (Cell, f64)>,
        fine: Option<Box<dyn Packed>>,
    ) -> dataengine::Result<Self> {
        let Some(fine) = fine else {
            return Ok(Self {
                listed: Listed::new(all),
                over: None,
                idle: Vec::new(),
            });
        };
        let finest = fine.resolution();
        let known = |c: &(Cell, f64)| c.1.is_finite() && c.1 > 0.0;
        let (mut close, coarse): (Vec<_>, Vec<_>) = all
            .into_iter()
            .filter(known)
            .partition(|c| c.0.resolution() >= finest);
        // In order, so that every block is read once.
        close.sort_by_key(|c| c.0.parent(finest));
        let mut me = Self {
            listed: Listed::default(),
            over: Some(Over {
                fine,
                replaced: Counts::new(),
                more: vec![HashMap::new(); finest.into()],
                rests: Counts::new(),
                rest: Listed::default(),
            }),
            idle: Vec::new(),
        };
        let mut replaced = Counts::new();
        let mut reader = me.reader();
        for group in close.chunk_by(|a, b| a.0.parent(finest) == b.0.parent(finest)) {
            if let Some(c) = group[0].0.parent(finest) {
                let old = reader.sum(c)?.0;
                // Mostly the same data for one country, and at its border only
                // the people of its side: the larger number has all of them.
                if group.iter().any(|g| g.0 != c || g.1 > old) {
                    replaced.insert(c, old);
                }
            }
        }
        close.retain(|c| {
            c.0.parent(finest)
                .is_some_and(|c| replaced.contains_key(&c))
        });
        let old = replaced.iter().map(|(c, n)| (*c, *n));
        let listed = Listed::new(close.iter().copied().chain(old));
        let mut more = vec![HashMap::<Cell, (f64, u32)>::new(); finest.into()];
        for (c, old) in &replaced {
            let new = listed.of(*c).0;
            for (r, more) in (0..).zip(&mut more) {
                if let Some(up) = c.parent(r) {
                    let m = more.entry(up).or_default();
                    m.0 += new - old;
                    m.1 += u32::from(*old == 0.0);
                }
            }
        }
        me.listed = listed;
        if let Some(o) = &mut me.over {
            (o.replaced, o.more) = (replaced, more);
        }

        let mut coarse: Vec<_> = Listed::new(coarse).cells.into_iter().collect();
        coarse.sort_unstable_by_key(|c| c.0);
        let mut rests = Counts::new();
        let mut reader = me.reader();
        for (c, all) in &coarse {
            let (known, cells) = reader.known(*c)?;
            let known = known.max(reader.sum(*c)?.0);
            let free = c.children_count(finest) - u64::from(cells);
            if all - known > all * NEGLIGIBLE && free > 0 {
                rests.insert(*c, (all - known) / free as f64);
            }
        }
        let mut whole = Vec::new();
        for (c, each) in &rests {
            let free = c.children_count(finest) - u64::from(reader.known(*c)?.1);
            whole.push((*c, each * free as f64));
        }
        if let Some(o) = &mut me.over {
            o.rests = rests;
            o.rest = Listed::new(whole);
        }
        Ok(me)
    }

    /// Whether other sources know something better than the packed one.
    pub fn takes_fine(&self) -> bool {
        let same = |o: &Over| o.replaced.is_empty();
        !self.over.as_ref().is_some_and(same)
    }

    /// Whether coarse sources tell something the packed one does not know.
    pub fn takes_coarse(&self) -> bool {
        self.over.as_ref().is_none_or(|o| !o.rests.is_empty())
    }

    pub fn guessed(&self, resolution: u8) -> bool {
        self.listed.guessed(resolution)
    }

    /// Ask it in the order of the indexes: it keeps the last block.
    pub fn reader(&self) -> Reader<'_> {
        Reader {
            people: self,
            block: None,
            levels: Default::default(),
            parts: Vec::new(),
            read: 0,
        }
    }
}

pub struct Reader<'a> {
    people: &'a People,
    block: Option<Cell>,
    /// Of the block, by resolution.
    levels: [OnceLock<Vec<Sum>>; 16],
    parts: Vec<(Cell, f64)>,
    /// Cells that were read for the answer.
    pub read: u64,
}

impl Reader<'_> {
    /// Cells of the packed source in a block, of a resolution above [`TOP`].
    fn level(&mut self, o: &dyn Packed, block: Cell, resolution: u8) -> dataengine::Result<&[Sum]> {
        if self.block != Some(block) {
            self.block = None;
            self.parts = o.block(block)?;
            self.read += self.parts.len() as u64;
            self.levels = Default::default();
            self.block = Some(block);
        }
        let one = |(cell, people): &(Cell, f64)| Sum {
            cell: *cell,
            people: *people,
            cells: 1,
        };
        let parts = &self.parts;
        let level = &self.levels[usize::from(resolution.min(FINEST))];
        Ok(level.get_or_init(|| sums(parts.iter().map(one), resolution)))
    }

    /// What the packed source has in a cell that is not finer than its own,
    /// and in how many of its cells.
    fn sum(&mut self, c: Cell) -> dataengine::Result<(f64, u32)> {
        let Some(o) = &self.people.over else {
            return Ok((0.0, 0));
        };
        let r = c.resolution();
        let found = match c.parent(BLOCK) {
            Some(block) if r > TOP => find(self.level(&*o.fine, block, r)?, c),
            _ => find(o.fine.level(r), c),
        };
        Ok(found.map_or((0.0, 0), |s| (s.people, s.cells)))
    }

    /// The same together with the finer sources, of a coarser cell.
    fn known(&mut self, c: Cell) -> dataengine::Result<(f64, u32)> {
        let (people, cells) = self.sum(c)?;
        let over = self.people.over.as_ref();
        let more = over.and_then(|o| o.more.get(usize::from(c.resolution()))?.get(&c));
        let more = more.copied().unwrap_or_default();
        Ok((people + more.0, cells + more.1))
    }

    /// People of a cell and whether they are only a share of a larger one.
    pub fn of(&mut self, c: Cell) -> dataengine::Result<(f64, bool)> {
        let Some(o) = &self.people.over else {
            return Ok(self.people.listed.of(c));
        };
        let (r, finest) = (c.resolution(), o.fine.resolution());
        // The nearest coarse cell some of whose people nobody else knows.
        let rest = |c: Cell| {
            let above = o.rest.resolutions.iter().rev();
            let mut above = above.filter_map(|r| c.parent(*r));
            let up = above.find(|a| o.rests.contains_key(a))?;
            Some((up, o.rests[&up]))
        };
        if let Some(own) = c.parent(finest) {
            if o.replaced.contains_key(&own) {
                return Ok(self.people.listed.of(c));
            }
            let share = 1.0 / own.children_count(r) as f64;
            let (n, cells) = self.sum(own)?;
            if cells > 0 {
                return Ok((n * share, r > finest));
            }
            return Ok(rest(own).map_or((0.0, false), |(_, each)| (each * share, true)));
        }
        let (known, cells) = self.known(c)?;
        if let Some((up, each)) = rest(c) {
            let free = c.children_count(finest) - u64::from(cells);
            let guess = up != c && free > 0;
            return Ok((known + each * free as f64, guess));
        }
        // Rounding must not leave a trace of people where nobody is.
        let known = if known > 1e-6 { known } else { 0.0 };
        let finer = o.rest.resolutions.last().is_some_and(|f| *f > r);
        let below = finer.then(|| o.rest.sums(r).get(&c).copied());
        Ok((known + below.flatten().unwrap_or(0.0), false))
    }

    /// Cells of the window with people, in the order of their indexes.
    /// `None`: more than an answer may have.
    pub fn cells(
        &mut self,
        frame: &Frame,
        resolution: u8,
    ) -> dataengine::Result<Option<Vec<Cell>>> {
        let listed = self.people.listed.cells(frame, resolution);
        let Some(o) = &self.people.over else {
            return Ok(listed);
        };
        let rest = o.rest.cells(frame, resolution);
        let (Some(mut out), Some(rest)) = (listed, rest) else {
            return Ok(None);
        };
        out.extend(rest);
        let Some(packed) = self.packed(&*o.fine, frame, resolution)? else {
            return Ok(None);
        };
        out.extend(packed);
        out.sort_unstable();
        out.dedup();
        if out.len() > MAX_CELLS {
            return Ok(None);
        }
        let mut lived = Vec::with_capacity(out.len());
        for c in out {
            if self.of(c)?.0 > 0.0 {
                lived.push(c);
            }
        }
        Ok(Some(lived))
    }

    /// Those that the packed source has something in.
    fn packed(
        &mut self,
        fine: &dyn Packed,
        frame: &Frame,
        resolution: u8,
    ) -> dataengine::Result<Option<Vec<Cell>>> {
        let mut out = Vec::new();
        let coarse = fine.level(resolution);
        if resolution <= BLOCK {
            let inside = coarse.iter().map(|s| s.cell).filter(|c| frame.takes(*c));
            return Ok(Some(inside.collect()));
        }
        // Parts of a block may lie outside of it, but not by far.
        let far = Frame::new(frame.window, BLOCK);
        let blocks = fine.level(BLOCK).iter().map(|s| s.cell);
        let blocks = blocks.filter(|b| far.near(b.center()));
        let finest = fine.resolution();
        if resolution <= finest {
            for b in blocks {
                let own = if resolution <= TOP {
                    let from = coarse.partition_point(|s| s.cell.parent(BLOCK) < Some(b));
                    let to = coarse.partition_point(|s| s.cell.parent(BLOCK) <= Some(b));
                    &coarse[from..to]
                } else {
                    self.level(fine, b, resolution)?
                };
                out.extend(own.iter().map(|s| s.cell).filter(|c| frame.takes(*c)));
                if out.len() > MAX_CELLS {
                    return Ok(None);
                }
            }
            return Ok(Some(out));
        }
        let around = Frame::new(frame.window, finest);
        let most = MAX_PARTS / 7u64.pow((resolution - finest).into());
        let mut larger = Vec::new();
        for b in blocks {
            let own = self.level(fine, b, finest)?.iter().map(|s| s.cell);
            larger.extend(own.filter(|c| around.near(c.center())));
            if larger.len() as u64 > most {
                // As [`Listed::cells`].
                if frame.share() * hexgrid::count(resolution) as f64 > 4.0 * MAX_CELLS as f64 {
                    return Ok(None);
                }
                return Ok(hexgrid::cover(frame.window, resolution, MAX_CELLS));
            }
        }
        for c in larger.iter().flat_map(|c| c.children(resolution)) {
            if frame.takes(c) {
                out.push(c);
                if out.len() > MAX_CELLS {
                    return Ok(None);
                }
            }
        }
        Ok(Some(out))
    }
}

/// Five digits: the numbers these are made of do not have more.
pub fn short(v: f64) -> f64 {
    format!("{v:.4e}").parse().unwrap_or(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(lon: f64, lat: f64, r: u8) -> Cell {
        Cell::at(Coord::from_degrees(lon, lat), r).unwrap()
    }

    fn sorted(mut all: Vec<Cell>) -> Vec<Cell> {
        all.sort_unstable();
        all
    }

    #[test]
    fn resolutions_of_zooms() {
        assert_eq!([0.0, 9.4, 24.0].map(resolution_at), [0, 7, 15]);
        let all: Vec<u8> = (0..=240)
            .map(|z| resolution_at(f64::from(z) / 10.0))
            .collect();
        assert!(all.is_sorted() && all.windows(2).all(|w| w[1] - w[0] < 2));
    }

    #[test]
    fn windows_over_the_180th_meridian() {
        let f = Frame::new([170.0, 50.0, -170.0, 60.0], 5);
        assert_eq!((f.boxes.len(), f.exact.len()), (2, 2));
        assert!(f.boxes[0][0] < 170.0 && f.boxes[0][2] == 180.0);
        assert!(f.boxes[1][0] == -180.0 && f.boxes[1][2] > -170.0);
        // Only the cells at its edge go over.
        let f = Frame::new([170.0, 50.0, 180.0, 60.0], 5);
        assert_eq!((f.boxes.len(), f.exact.len()), (2, 1));
        for whole in [[-180.0, -90.0, 180.0, 90.0], [0.0, 80.0, 1.0, 90.0]] {
            let f = Frame::new(whole, 3);
            assert_eq!((f.boxes.len(), f.boxes[0][2]), (1, 180.0));
        }
        assert!(sound([170.0, 1.0, -170.0, 1.0]) && !sound([f64::NAN; 4]));
        assert!(!sound([0.0, 1.0, 1.0, 0.0]) && !sound([0.0, 0.0, 181.0, 1.0]));
    }

    /// Objects all around are counted by whole cells, wherever the window
    /// ends, and as many as there are.
    #[test]
    fn whole_cells_of_a_window() {
        let step = |i: u32| f64::from(i) * 0.05;
        let all: Vec<Coord> = (0..200)
            .flat_map(|i| (0..100).map(move |j| (i, j)))
            .map(|(i, j)| {
                let lon = 175.0 + step(i);
                let lon = if lon > 180.0 { lon - 360.0 } else { lon };
                Coord::from_degrees(lon, 50.0 + step(j))
            })
            .collect();
        let count = |window| {
            let frame = Frame::new(window, 5);
            let mut t = Tally::new(&frame, 5);
            for n in 0..frame.boxes.len() {
                for p in &all {
                    if let Some(i) = t.find(n, WorldPoint::from_coord(*p), *p) {
                        t.add(i);
                    }
                }
            }
            t.finish()
        };
        let whole = count([-180.0, -90.0, 180.0, 90.0]);
        assert_eq!(whole.iter().map(|c| c.1).sum::<u64>(), 20_000);
        let by: HashMap<Cell, u64> = whole.into_iter().collect();
        for window in [[179.0, 51.0, -179.0, 52.0], [177.0, 51.0, 178.0, 52.0]] {
            let part = count(window);
            assert!(part.len() > 20, "{}", part.len());
            assert!(part.iter().all(|(c, n)| by[c] == *n && c.touches(window)));
            let wanted = by.keys().filter(|c| c.touches(window)).count();
            assert_eq!(part.len(), wanted);
        }
    }

    #[test]
    fn people_of_two_sources() {
        let a = cell(76.9, 43.2, 4);
        let b = a.neighbors().next().unwrap();
        let fine: Vec<Cell> = a.children(6).collect();
        // Forty of them have ten people each; the coarse source has 890 there.
        let some = fine[..40].iter().map(|c| (*c, 10.0));
        let p = Listed::new(some.chain([(a, 890.0), (b, 49.0)]));
        assert!(p.guessed(5) && !p.guessed(4));
        let close = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} {b}");
        close(p.of(a).0, 890.0);
        assert_eq!(p.of(fine[0]), (10.0, false));
        // The other nine share the rest.
        close(p.of(fine[48]).0, 490.0 / 9.0);
        for r in 3..=8 {
            let of = |c: Cell| match r {
                3 => p.of(c.parent(3).unwrap()).0,
                _ => c.children(r).map(|c| p.of(c).0).sum(),
            };
            close(of(a), if r == 3 { 939.0 } else { 890.0 });
        }
        close(p.of(b.children(5).next().unwrap()).0, 7.0);
        assert!(p.of(b.children(5).next().unwrap()).1);
        // Together as many as there are, by any cells.
        let window = [70.0, 38.0, 84.0, 48.0];
        for r in 3..=6 {
            let cells = p.cells(&Frame::new(window, r), r).unwrap();
            assert!(cells.is_sorted());
            close(cells.iter().map(|c| p.of(*c).0).sum(), 939.0);
        }
        // 7 to the fifth twice are too many, a part of them is not.
        assert_eq!(p.cells(&Frame::new(window, 9), 9), None);
        let m = a.center();
        let (x, y) = (m.lon_deg(), m.lat_deg());
        let small = [x - 0.01, y - 0.01, x + 0.01, y + 0.01];
        for r in [9, 12] {
            let cells = p.cells(&Frame::new(small, r), r).unwrap();
            assert_eq!(
                cells,
                hexgrid::cover(small, r, MAX_CELLS).map(sorted).unwrap()
            );
        }
        // Nobody is taken twice where the sources agree.
        let same = fine.iter().map(|c| (*c, 10.0));
        let p = Listed::new(same.chain([(a, 490.4)]));
        assert!(!p.guessed(6));
        close(p.of(a).0, 490.0);
        let odd = Listed::new([(a, f64::NAN), (b, -1.0)]);
        assert!(odd.cells.is_empty() && odd.of(a).0 == 0.0);
        assert_eq!(odd.cells(&Frame::new(window, 5), 5), Some(vec![]));
    }

    /// All cells of one resolution, as blocks give them.
    struct Blocks {
        resolution: u8,
        cells: Vec<(Cell, f64)>,
        levels: Vec<Vec<Sum>>,
    }

    fn packed(resolution: u8, mut cells: Vec<(Cell, f64)>) -> Option<Box<dyn Packed>> {
        cells.sort_by_key(|c| c.0);
        let one = |c: &(Cell, f64)| Sum {
            cell: c.0,
            people: c.1,
            cells: 1,
        };
        let level = |r| sums(cells.iter().map(one), r);
        let levels = (0..=TOP).map(level).collect();
        Some(Box::new(Blocks {
            resolution,
            cells,
            levels,
        }))
    }

    impl Packed for Blocks {
        fn resolution(&self) -> u8 {
            self.resolution
        }
        fn level(&self, resolution: u8) -> &[Sum] {
            self.levels.get(usize::from(resolution)).map_or(&[], |l| l)
        }
        fn block(&self, block: Cell) -> dataengine::Result<Vec<(Cell, f64)>> {
            let own = self.cells.iter().copied();
            Ok(own.filter(|c| c.0.parent(BLOCK) == Some(block)).collect())
        }
    }

    /// The rules of a packed source with others are those of the listed ones.
    #[test]
    fn packed_and_listed_agree() {
        // Around a place, over the 180th meridian and around a pentagon.
        let five = Cell::parse("830800fffffffff").unwrap();
        assert!(five.is_pentagon());
        let five = five.center();
        let places = [
            (76.9, 43.2),
            (179.9, -17.0),
            (five.lon_deg(), five.lat_deg()),
        ];
        for (lon, lat) in places {
            let a = cell(lon, lat, 4);
            let near: Vec<Cell> = a.neighbors().collect();
            let mut fine = Vec::new();
            for (i, c) in [a, near[0], near[1]].iter().enumerate() {
                let parts = c.children(7).enumerate();
                let some = parts.filter(|(n, _)| n % (i + 2) != 0);
                fine.extend(some.map(|(n, c)| (c, (n % 9 + 1) as f64)));
            }
            // A better source of the same cells, one of finer ones, a coarse
            // one that knows more here, less there and somebody elsewhere.
            let better: Vec<_> = a.children(7).take(60).map(|c| (c, 20.0)).collect();
            let finer = near[0].children(8).skip(100).take(40).map(|c| (c, 3.0));
            let coarse = [(a, 5000.0), (near[0], 1.0), (near[2], 800.0)];
            let others: Vec<_> = better.iter().copied().chain(finer).chain(coarse).collect();

            // What the listed ones give when the better ones come instead.
            let hidden = |c: &(Cell, f64)| !others.iter().any(|o| o.0.parent(7) == Some(c.0));
            // A cell of which a part is known better keeps its other people.
            let split = fine
                .iter()
                .filter(|c| !hidden(c) && !better.iter().any(|b| b.0 == c.0));
            let kept = fine.iter().filter(|c| hidden(c)).chain(split).copied();
            let want = Listed::new(kept.chain(others.iter().copied()));
            let have = People::new(others.clone(), packed(7, fine.clone())).unwrap();
            assert!(have.takes_coarse());
            let mut r = have.reader();
            let close = |a: f64, b: f64, c: Cell| {
                assert!((a - b).abs() < 1e-6 * b.max(1.0), "{c}: {a}, not {b}");
            };
            for up in 0..=9 {
                let mut all: Vec<Cell> = match up {
                    0..=4 => [a, near[0], near[1], near[2]]
                        .iter()
                        .filter_map(|c| c.parent(up))
                        .collect(),
                    _ => [a, near[0], near[1], near[2]]
                        .iter()
                        .flat_map(|c| c.children(up))
                        .collect(),
                };
                all.sort_unstable();
                all.dedup();
                for c in all {
                    close(r.of(c).unwrap().0, want.of(c).0, c);
                }
            }
            let window = [lon - 1.5, lat - 1.5, lon + 1.5, lat + 1.5];
            let window = [
                window[0],
                window[1].max(-90.0),
                if window[2] > 180.0 {
                    window[2] - 360.0
                } else {
                    window[2]
                },
                window[3].min(90.0),
            ];
            for level in 0..=8 {
                let frame = Frame::new(window, level);
                let cells = r.cells(&frame, level).unwrap().unwrap();
                assert_eq!(Some(cells), want.cells(&frame, level), "{level}");
            }
            // A few cells of a fine resolution inside of a coarse one.
            let small = [lon - 0.002, lat - 0.002, lon + 0.002, lat + 0.002];
            let frame = Frame::new(small, 12);
            let cells = r.cells(&frame, 12).unwrap().unwrap();
            let other = want.cells(&frame, 12).unwrap();
            assert!(cells == other, "{} {}", cells.len(), other.len());
        }
    }

    #[test]
    fn packed_alone() {
        let a = cell(76.9, 43.2, 4);
        let fine: Vec<_> = a.children(8).step_by(2).map(|c| (c, 2.0)).collect();
        let n = fine.len() as f64;
        // The same people by coarse cells, and the same cells again.
        let same = fine.clone().into_iter().chain([(a, 2.0 * n)]);
        let p = People::new(same, packed(8, fine.clone())).unwrap();
        assert!(!p.takes_coarse() && !p.takes_fine() && !p.guessed(8));
        assert!(p.over.as_ref().unwrap().replaced.is_empty());
        let mut r = p.reader();
        assert_eq!(r.of(a).unwrap(), (2.0 * n, false));
        assert_eq!(r.of(fine[0].0).unwrap(), (2.0, false));
        let part = fine[0].0.children(10).next().unwrap();
        assert_eq!(r.of(part).unwrap(), (2.0 / 49.0, true));
        // At its border another country knows only its own people.
        let own = [(fine[0].0, 1.0), (a, 2.0 * n)];
        let border = People::new(own, packed(8, fine.clone())).unwrap();
        assert!(!border.takes_coarse() && !border.takes_fine());
        assert_eq!(border.reader().of(fine[0].0).unwrap(), (2.0, false));
        let empty = a.children(8).nth(1).unwrap();
        assert_eq!(r.of(empty).unwrap(), (0.0, false));
        // The whole world: too many cells of the finest one.
        let all = [-180.0, -90.0, 180.0, 90.0];
        let many: Vec<_> = a
            .neighbors()
            .chain([a])
            .flat_map(|c| c.children(9))
            .map(|c| (c, 1.0))
            .collect();
        assert!(many.len() > MAX_CELLS);
        let p = People::new([], packed(9, many)).unwrap();
        assert_eq!(p.reader().cells(&Frame::new(all, 9), 9).unwrap(), None);
        assert_eq!(
            p.reader()
                .cells(&Frame::new(all, 1), 1)
                .unwrap()
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn five_digits() {
        assert_eq!(
            [0.0, 123456.0, 0.001234567].map(short),
            [0.0, 123460.0, 0.0012346]
        );
    }
}
