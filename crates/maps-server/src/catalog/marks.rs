//! From objects to what a map draws: groups on a grid that is fixed to the
//! world, and simplified pieces of lines and areas.

use super::index::{WorldBox, intersects};
use geocore::mercator::WorldPoint;
use geocore::{BBox, Coord, Geometry};
use serde::Serialize;
use std::collections::HashMap;
use std::collections::hash_map::Entry;

/// Marks of one layer in one answer.
pub const MAX_MARKS: usize = 2000;
pub const MAX_SHAPES: usize = 600;
/// Vertices of all shapes of a layer.
pub const MAX_VERTICES: usize = 40_000;
/// Smaller lines and areas are marks, CSS pixels.
const MIN_SHAPE: f64 = 12.0;
/// From this zoom every object is a mark of its own.
const SINGLE_ZOOM: u32 = 17;
/// Side of a cell of the grid at whole zooms for one layer, CSS pixels.
const CELL: f64 = 96.0;
/// A tile has 512 pixels, the world has 2^32 units.
const UNITS_LOG2: u32 = 32 - 9;

/// Several layers share the map: the more there are, the larger the cells, so
/// that all together put about as many marks on it as one. The client knows
/// the same rule: it moves the marks of one cell apart.
fn cell_px(layers: usize) -> u32 {
    (CELL * (layers.clamp(1, 12) as f64).sqrt()).round() as u32
}

/// What the client looks at.
#[derive(Clone, Copy, Debug)]
pub struct Window {
    /// West, south, east, north in degrees.
    pub bbox: [f64; 4],
    /// The same on the world.
    pub exact: WorldBox,
    /// Grown to whole cells, so that a group is the same in every window.
    pub cells: WorldBox,
    pub zoom: u32,
    /// Side of a cell in units of the world; 1: no groups.
    cell: u32,
}

impl Window {
    /// `layers`: how many are on the map together.
    pub fn new(bbox: [f64; 4], zoom: f64, layers: usize) -> Self {
        let zoom = zoom.clamp(0.0, 24.0) as u32;
        let cell = if zoom >= SINGLE_ZOOM {
            1
        } else {
            // At zoom 0 the largest cell is 333 px of the 512.
            cell_px(layers) << (UNITS_LOG2 - zoom)
        };
        let [w, s, e, n] = bbox;
        let nw = WorldPoint::from_coord(Coord::from_degrees(w, n));
        let se = WorldPoint::from_coord(Coord::from_degrees(e, s));
        let low = |v: u32| v / cell * cell;
        // The last cell ends with the world.
        let high = |v: u32| low(v).saturating_add(cell - 1);
        Self {
            bbox,
            exact: [nw.x, nw.y, se.x, se.y],
            cells: [low(nw.x), low(nw.y), high(se.x), high(se.y)],
            zoom,
            cell,
        }
    }

    /// The whole cells in degrees, for a source to be asked.
    pub fn cells_bbox(&self) -> [f64; 4] {
        let [x0, y0, x1, y1] = self.cells;
        let nw = WorldPoint { x: x0, y: y0 }.to_coord();
        let se = WorldPoint { x: x1, y: y1 }.to_coord();
        // Where Mercator ends the poles belong to the last cell.
        let (n, s) = (
            if y0 == 0 { 90.0 } else { nw.lat_deg() },
            if y1 == u32::MAX { -90.0 } else { se.lat_deg() },
        );
        let e = if x1 == u32::MAX { 180.0 } else { se.lon_deg() };
        [nw.lon_deg(), s, e, n]
    }

    pub fn has(&self, p: WorldPoint) -> bool {
        intersects(&self.exact, &[p.x, p.y, p.x, p.y])
    }

    /// The window with one more window on every side.
    fn margin(&self) -> BBox {
        let [w, s, e, n] = self.bbox;
        let (dx, dy) = (e - w, n - s);
        BBox {
            min: Coord::from_degrees(w - dx, s - dy),
            max: Coord::from_degrees(e + dx, n + dy),
        }
    }
}

/// Objects of one cell. `first` stands for a lone one.
#[derive(Clone, Copy, Debug)]
pub struct Group {
    pub n: u32,
    pub first: usize,
    /// Its first [`Tally`]; [`NONE`]: no object has a category.
    tally: u32,
    sum: [u64; 2],
    bounds: WorldBox,
}

impl Group {
    pub fn at(&self) -> [f64; 2] {
        let n = u64::from(self.n);
        let c = WorldPoint {
            x: (self.sum[0] / n) as u32,
            y: (self.sum[1] / n) as u32,
        }
        .to_coord();
        [c.lon_deg(), c.lat_deg()]
    }

    /// Several objects that no zoom takes apart.
    pub fn in_one_place(&self) -> bool {
        self.n > 1 && self.bounds[0] == self.bounds[2] && self.bounds[1] == self.bounds[3]
    }

    /// West, south, east, north; nothing for a lone object.
    pub fn bounds(&self) -> Option<[f64; 4]> {
        let [x0, y0, x1, y1] = self.bounds;
        let (nw, se) = (
            WorldPoint { x: x0, y: y0 }.to_coord(),
            WorldPoint { x: x1, y: y1 }.to_coord(),
        );
        (self.n > 1).then(|| [nw.lon_deg(), se.lat_deg(), se.lon_deg(), nw.lat_deg()])
    }

    fn take(&mut self, o: &Group) {
        self.n += o.n;
        self.first = self.first.min(o.first);
        self.sum = [self.sum[0] + o.sum[0], self.sum[1] + o.sum[1]];
        let (a, b) = (self.bounds, o.bounds);
        self.bounds = [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ];
    }
}

/// Objects of one category in one group, and the next category of the group.
/// Lists in one array: a window may have as many cells as objects, and most
/// of them have one category.
struct Tally {
    category: u16,
    n: u32,
    next: u32,
}

const NONE: u32 = u32::MAX;

/// The groups, the largest first.
pub struct Groups {
    pub list: Vec<Group>,
    /// Some did not fit.
    pub more: bool,
    tallies: Vec<Tally>,
}

impl Groups {
    /// Categories of a group and their objects; nothing for a lone object.
    pub fn by(&self, g: &Group) -> impl Iterator<Item = (u16, u32)> {
        let first = if g.n > 1 { g.tally } else { NONE };
        let of = |i: u32| self.tallies.get(i as usize);
        std::iter::successors(of(first), move |t| of(t.next)).map(|t| (t.category, t.n))
    }
}

pub struct Grouper {
    cell: u32,
    groups: Vec<Group>,
    /// Cell to its group.
    cells: HashMap<u64, u32>,
    /// Neighbours in the index are mostly in one cell.
    last: Option<(u64, u32)>,
    /// Categories of the neighbours, and which of them there are: counted
    /// here first, for the lists are slow.
    run: [u32; 64],
    seen: u64,
    tallies: Vec<Tally>,
}

impl Grouper {
    pub fn new(w: &Window) -> Self {
        Self {
            cell: w.cell,
            groups: Vec::new(),
            cells: HashMap::new(),
            last: None,
            run: [0; 64],
            seen: 0,
            tallies: Vec::new(),
        }
    }

    pub fn add(&mut self, p: WorldPoint, object: usize, category: Option<u16>) {
        self.add_many(1, p, [p.x, p.y, p.x, p.y], object, category);
    }

    /// Several objects of one category at once, with their mean place.
    pub fn add_many(
        &mut self,
        n: u32,
        p: WorldPoint,
        bounds: WorldBox,
        object: usize,
        category: Option<u16>,
    ) {
        let one = Group {
            n,
            first: object,
            tally: NONE,
            sum: [p.x, p.y].map(|v| u64::from(v) * u64::from(n)),
            bounds,
        };
        if self.cell == 1 {
            self.groups.push(one);
            return;
        }
        let cell = u64::from(p.y / self.cell) << 32 | u64::from(p.x / self.cell);
        match self.last {
            Some((c, at)) if c == cell => self.groups[at as usize].take(&one),
            _ => {
                self.end_run();
                let at = match self.cells.entry(cell) {
                    Entry::Occupied(e) => {
                        self.groups[*e.get() as usize].take(&one);
                        *e.get()
                    }
                    Entry::Vacant(e) => {
                        self.groups.push(one);
                        *e.insert(self.groups.len() as u32 - 1)
                    }
                };
                self.last = Some((cell, at));
            }
        }
        if let Some(c) = category {
            if let Some(all) = self.run.get_mut(usize::from(c)) {
                *all += n;
                self.seen |= 1 << c;
            } else if let Some((_, at)) = self.last {
                self.tally(at, c, n);
            }
        }
    }

    fn end_run(&mut self) {
        let Some((_, at)) = self.last else { return };
        while self.seen != 0 {
            let c = self.seen.trailing_zeros();
            self.seen &= self.seen - 1;
            let n = std::mem::take(&mut self.run[c as usize]);
            self.tally(at, c as u16, n);
        }
    }

    fn tally(&mut self, group: u32, category: u16, n: u32) {
        let first = self.groups[group as usize].tally;
        let mut i = first;
        while let Some(t) = self.tallies.get_mut(i as usize) {
            if t.category == category {
                t.n += n;
                return;
            }
            i = t.next;
        }
        self.groups[group as usize].tally = self.tallies.len() as u32;
        self.tallies.push(Tally {
            category,
            n,
            next: first,
        });
    }

    pub fn finish(mut self) -> Groups {
        self.end_run();
        let mut list = self.groups;
        list.sort_unstable_by_key(|g| (std::cmp::Reverse(g.n), g.first));
        let more = list.len() > MAX_MARKS;
        list.truncate(MAX_MARKS);
        Groups {
            list,
            more,
            tallies: self.tallies,
        }
    }
}

/// Whether something of this size is worth drawing as a shape.
pub fn shows(b: &WorldBox, zoom: u32) -> bool {
    let side = f64::from((b[2] - b[0]).max(b[3] - b[1]));
    side * 512.0 * f64::from(1u32 << zoom) / f64::from(u32::MAX) >= MIN_SHAPE
}

/// Half a pixel of a zoom in units of longitude.
pub fn tolerance(zoom: u32) -> f64 {
    0.5 * 3.6e9 / (512.0 * f64::from(1u32 << zoom))
}

/// A degree of latitude is longer on the map than one of longitude.
pub fn stretch(lat: f64) -> f64 {
    1.0 / lat.to_radians().cos().max(0.05)
}

type Line = Vec<[f64; 2]>;

#[derive(Debug, Serialize, PartialEq)]
#[serde(tag = "type", content = "coordinates", rename_all = "snake_case")]
pub enum Drawn {
    /// As a `MultiLineString`.
    Line(Vec<Line>),
    /// As a `MultiPolygon`.
    Area(Vec<Vec<Line>>),
}

/// The part of a geometry near the window, as exact as the zoom shows, and
/// how many vertices it has. `None`: nothing is left of it.
pub fn draw(g: &Geometry, w: &Window) -> Option<(Drawn, usize)> {
    let frame = w.margin();
    let lat = (w.bbox[1] + w.bbox[3]) / 2.0;
    let (stretch, tolerance) = (stretch(lat), tolerance(w.zoom));
    let mut vertices = 0;
    let mut finish = |line: &[Coord], ring: bool| {
        let mut line = simplify(line, tolerance, stretch);
        if ring {
            // Rings are stored open and sent closed.
            line.push(*line.first()?);
        }
        (line.len() >= if ring { 4 } else { 2 }).then(|| {
            vertices += line.len();
            line.iter()
                .map(|c| [degrees(c.lon), degrees(c.lat)])
                .collect()
        })
    };
    let drawn = match g {
        Geometry::Points(_) => return None,
        Geometry::Lines(lines) => Drawn::Line(
            lines
                .iter()
                .flat_map(|l| pieces(l, &frame))
                .filter_map(|l| finish(&l, false))
                .collect(),
        ),
        Geometry::Polygons(polygons) => {
            let mut out = Vec::new();
            for p in polygons {
                let Some(outer) = finish(&clip_ring(&p.outer, &frame), true) else {
                    continue;
                };
                let holes = p.holes.iter();
                let holes = holes.filter_map(|h| finish(&clip_ring(h, &frame), true));
                out.push(std::iter::once(outer).chain(holes).collect());
            }
            Drawn::Area(out)
        }
    };
    (vertices > 0).then_some((drawn, vertices))
}

/// Six decimals are eleven centimetres.
fn degrees(v: i32) -> f64 {
    (f64::from(v) / 10.0).round() / 1e6
}

/// The runs of segments that may cross the frame.
fn pieces(line: &[Coord], frame: &BBox) -> Vec<Vec<Coord>> {
    let mut out: Vec<Vec<Coord>> = Vec::new();
    let mut open = false;
    for s in line.windows(2) {
        let near = BBox::of([s[0], s[1]]).intersects(frame);
        match out.last_mut().filter(|_| near && open) {
            Some(l) => l.push(s[1]),
            None if near => out.push(s.to_vec()),
            None => {}
        }
        open = near;
    }
    out
}

/// Sutherland and Hodgman, "Reentrant polygon clipping", 1974. The edges it
/// adds along the frame are out of sight: the frame is wider than the window.
fn clip_ring(ring: &[Coord], frame: &BBox) -> Vec<Coord> {
    let b = BBox::of(ring.iter().copied());
    if !b.intersects(frame) {
        return Vec::new();
    }
    let mut ring = ring.to_vec();
    if frame.contains(b.min) && frame.contains(b.max) {
        return ring;
    }
    type Axis = fn(&mut Coord) -> (&mut i32, &mut i32);
    let sides: [(Axis, i32, bool); 4] = [
        (|c| (&mut c.lon, &mut c.lat), frame.min.lon, true),
        (|c| (&mut c.lon, &mut c.lat), frame.max.lon, false),
        (|c| (&mut c.lat, &mut c.lon), frame.min.lat, true),
        (|c| (&mut c.lat, &mut c.lon), frame.max.lat, false),
    ];
    for (axis, limit, above) in sides {
        let part = |mut c: Coord| {
            let (a, b) = axis(&mut c);
            (*a, *b)
        };
        let inside = |c: Coord| {
            let v = part(c).0;
            if above { v >= limit } else { v <= limit }
        };
        let mut out = Vec::with_capacity(ring.len());
        for (i, &b) in ring.iter().enumerate() {
            let a = ring[(i + ring.len() - 1) % ring.len()];
            if inside(a) != inside(b) {
                let ((a0, a1), (b0, b1)) = (part(a), part(b));
                let t = (f64::from(limit) - f64::from(a0)) / (f64::from(b0) - f64::from(a0));
                let mut c = Coord::default();
                let (x, y) = axis(&mut c);
                *x = limit;
                *y = (f64::from(a1) + t * (f64::from(b1) - f64::from(a1))).round() as i32;
                out.push(c);
            }
            if inside(b) {
                out.push(b);
            }
        }
        ring = out;
    }
    ring
}

/// Douglas and Peucker, 1973, after dropping points on top of each other.
pub fn simplify(line: &[Coord], tolerance: f64, stretch: f64) -> Vec<Coord> {
    let d = |a: Coord, b: Coord| {
        (
            f64::from(b.lon) - f64::from(a.lon),
            (f64::from(b.lat) - f64::from(a.lat)) * stretch,
        )
    };
    let mut thin: Vec<Coord> = Vec::with_capacity(line.len());
    for (i, &c) in line.iter().enumerate() {
        let near = thin.last().is_some_and(|&l| {
            let (x, y) = d(l, c);
            x.abs().max(y.abs()) < tolerance
        });
        if !near {
            thin.push(c);
        } else if i + 1 == line.len() && thin.len() > 1 {
            // The end of a line stays where it is.
            thin.pop();
            thin.push(c);
        }
    }
    if thin.len() < 3 {
        return thin;
    }
    let mut keep = vec![false; thin.len()];
    keep[0] = true;
    keep[thin.len() - 1] = true;
    let mut todo = vec![(0, thin.len() - 1)];
    while let Some((a, b)) = todo.pop() {
        let (dx, dy) = d(thin[a], thin[b]);
        let len2 = dx * dx + dy * dy;
        let mut worst = (tolerance * tolerance, 0);
        for i in a + 1..b {
            let (px, py) = d(thin[a], thin[i]);
            let t = if len2 > 0.0 {
                ((px * dx + py * dy) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let (ex, ey) = (px - t * dx, py - t * dy);
            let e = ex * ex + ey * ey;
            if e > worst.0 {
                worst = (e, i);
            }
        }
        if worst.1 > 0 {
            keep[worst.1] = true;
            todo.extend([(a, worst.1), (worst.1, b)]);
        }
    }
    let mut keep = keep.into_iter();
    thin.retain(|_| keep.next().unwrap_or(true));
    thin
}

#[cfg(test)]
mod tests {
    use super::*;
    use geocore::Polygon;

    fn c(lon: f64, lat: f64) -> Coord {
        Coord::from_degrees(lon, lat)
    }

    #[test]
    fn more_layers_make_larger_cells() {
        let side = |layers| {
            let w = Window::new([76.9, 43.2, 76.9, 43.2], 14.0, layers);
            f64::from(w.cells[2] - w.cells[0] + 1) / f64::from(1u32 << (UNITS_LOG2 - 14))
        };
        assert_eq!(
            [1, 2, 4, 12, 99].map(side),
            [96.0, 136.0, 192.0, 333.0, 333.0]
        );
    }

    #[test]
    fn windows_at_the_edges_of_the_world() {
        for zoom in 0..=24 {
            let w = Window::new([-180.0, -90.0, 180.0, 90.0], f64::from(zoom), 1);
            assert_eq!(w.cells, [0, 0, u32::MAX, u32::MAX], "{zoom}");
            assert_eq!(w.cells_bbox()[1..], [-90.0, 180.0, 90.0]);
            let p = Window::new([76.9, 43.2, 76.9, 43.2], f64::from(zoom), 1);
            assert!(p.has(WorldPoint::from_coord(c(76.9, 43.2))));
            assert!(shows(&[0, 0, u32::MAX, 1], zoom));
        }
    }

    #[test]
    fn categories_of_a_group() {
        let w = Window::new([70.0, 40.0, 80.0, 50.0], 4.0, 1);
        let mut g = Grouper::new(&w);
        let p = |lon, lat| WorldPoint::from_coord(c(lon, lat));
        // The cells alternate: a group goes on after another one.
        for i in 0..30u16 {
            g.add(p(76.9, 43.2), i.into(), (i % 3 > 0).then_some(i % 3));
            // More categories than are counted ahead.
            g.add(p(-76.9, -43.2), 100 + usize::from(i), Some(63 + i % 2));
        }
        g.add(p(0.1, 0.1), 500, Some(7));
        let g = g.finish();
        let got = g.list.iter().map(|x| {
            let mut by: Vec<_> = g.by(x).collect();
            by.sort_unstable();
            (x.n, x.first, by)
        });
        let want = [
            (30, 0, vec![(1, 10), (2, 10)]),
            (30, 100, vec![(63, 15), (64, 15)]),
            (1, 500, vec![]),
        ];
        assert_eq!(got.collect::<Vec<_>>(), want);
    }

    #[test]
    fn a_line_is_cut_and_simplified() {
        // Straight along the equator, with a detour far away.
        let mut line: Vec<Coord> = (0..=1000).map(|i| c(f64::from(i) / 100.0, 0.0)).collect();
        line.push(c(9.0, 5.0));
        let w = Window::new([4.0, -0.5, 5.0, 0.5], 8.0, 1);
        let (d, n) = draw(&Geometry::Lines(vec![line]), &w).unwrap();
        let Drawn::Line(l) = d else { panic!() };
        assert_eq!((l.len(), n), (1, 2), "{l:?}");
        assert!(l[0][0][0] <= 3.0 && l[0][1][0] >= 6.0 && l[0][1][0] < 6.1);
        let far = Window::new([40.0, 40.0, 41.0, 41.0], 8.0, 1);
        assert!(draw(&Geometry::Lines(vec![vec![c(0.0, 0.0), c(1.0, 0.0)]]), &far).is_none());
    }

    #[test]
    fn an_area_around_the_window_fills_it() {
        let outer = vec![c(0.0, 0.0), c(50.0, 0.0), c(50.0, 50.0), c(0.0, 50.0)];
        let hole = vec![c(1.0, 1.0), c(2.0, 1.0), c(2.0, 2.0)];
        let g = Geometry::Polygons(vec![Polygon {
            outer,
            holes: vec![hole],
        }]);
        let (d, _) = draw(&g, &Window::new([20.0, 20.0, 21.0, 21.0], 9.0, 1)).unwrap();
        let ring = |a: [f64; 2], b: [f64; 2]| vec![a, [b[0], a[1]], b, [a[0], b[1]], a];
        let Drawn::Area(a) = d else { panic!() };
        assert_eq!((a.len(), a[0].len()), (1, 1), "the hole is far away");
        let mut got = a[0][0].clone();
        got.pop();
        got.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let mut want = ring([19.0, 19.0], [22.0, 22.0]);
        want.pop();
        want.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(got, want);
    }
}
