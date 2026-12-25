//! Objects and people by the hexagons of the globe: what is counted for
//! `POST /api/v1/analytics/hexes`, apart from who asks and what for.
//! `docs/ANALYTICS.md` tells the rules.

use crate::catalog::index::{WorldBox, intersects, world_box};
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
pub struct People {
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

impl People {
    /// `all` are the cells of every source.
    pub fn new(all: impl IntoIterator<Item = (Cell, f64)>) -> Self {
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
    pub fn guessed(&self, resolution: u8) -> bool {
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
    pub fn of(&self, c: Cell) -> (f64, bool) {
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
    pub fn cells(&self, frame: &Frame, resolution: u8) -> Option<Vec<Cell>> {
        // The frame of a fine resolution is too narrow for large cells.
        let around = Frame::new(frame.window, self.resolutions.first().map_or(0, |r| *r));
        let larger = |c: &&Cell| c.resolution() < resolution && around.takes(**c);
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
        let p = People::new(some.chain([(a, 890.0), (b, 49.0)]));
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
        let p = People::new(same.chain([(a, 490.4)]));
        assert!(!p.guessed(6));
        close(p.of(a).0, 490.0);
        let odd = People::new([(a, f64::NAN), (b, -1.0)]);
        assert!(odd.cells.is_empty() && odd.of(a).0 == 0.0);
        assert_eq!(odd.cells(&Frame::new(window, 5), 5), Some(vec![]));
    }

    #[test]
    fn five_digits() {
        assert_eq!(
            [0.0, 123456.0, 0.001234567].map(short),
            [0.0, 123460.0, 0.0012346]
        );
    }
}
