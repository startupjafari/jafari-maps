//! The ocean of one extract, from its `natural=coastline`.
//!
//! A coastline goes around the world, an extract has pieces of it. So the area
//! is divided into cells: in a cell with a coast its pieces are closed along
//! the edge, with the water on their right; a cell without one is sea or land
//! as a whole, which the nearest coast tells. Where that coast has ended, in
//! the outline of another extract and far from any coast the shore is that of
//! Natural Earth, with its shape.
//! A cell where the coast has a gap is divided further, so an error in the
//! source spoils a kilometre and not a sea.

use crate::rings;
use anyhow::{Context, Result};
use geocore::{BBox, Coord, Polygon, TileId};
use geosource::shapefile::{Shape, Table, shapes, unzip};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Cells with a coast are at least this small…
const COAST_ZOOM: u8 = 10;
/// …and not smaller than this…
const LAST_ZOOM: u8 = 14;
/// Where a coast breaks off its cell is divided further: all of Monaco is one,
/// with an end on either side.
const GAP_ZOOM: u8 = 17;
/// How far to look for a coast, in cells.
const FAR: i64 = 64;
/// Seas farther inland than the overview has them end so far from their coast,
/// metres.
const INLAND: f64 = 10_000.0;
/// How far near the poles, metres: about as far as elsewhere.
const POLAR: f64 = 1_500_000.0;
/// How far from its shores the overview is right about sea and land, metres.
pub(crate) const OPEN: f64 = 30_000.0;

/// So near the own coast is right in the outline of another extract too.
const BESIDE: f64 = 5_000.0;
/// Metres in a unit of latitude.
const METRES: f64 = 0.011_132;

type Edge = (Coord, Coord);

// ------------------------------------------------------------------ prior --

/// What Natural Earth knows about sea and land.
pub struct Prior {
    /// On a grid of 0.1°.
    grid: Vec<bool>,
    /// Its shores, with the water on their right.
    shores: Vec<Edge>,
    coasts: Coasts,
}

const COLUMNS: usize = 3600;
const ROWS: usize = 1800;

impl Prior {
    /// `dir` has the archives of `geosource::fetch::plan_natural_earth`.
    pub fn read(dir: &Path) -> Result<Self> {
        let open = |name: &str| -> Result<(Vec<Shape>, Table)> {
            let path = dir.join(name);
            let zip =
                std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
            Ok((
                shapes(&unzip(&zip, ".shp")?)?,
                Table::parse(&unzip(&zip, ".dbf")?)?,
            ))
        };
        let rings = |s: Shape| match s {
            Shape::Rings(r) => r,
            _ => Vec::new(),
        };
        let sea: Vec<_> = open("ne_10m_ocean.zip")?
            .0
            .into_iter()
            .flat_map(rings)
            .collect();
        // Its shore is a coastline in OSM.
        let (list, table) = open("ne_10m_lakes.zip")?;
        let caspian: Vec<_> = list
            .into_iter()
            .enumerate()
            .filter(|(row, _)| table.get(*row, "name_en").as_deref() == Some("Caspian Sea"))
            .flat_map(|(_, s)| rings(s))
            .collect();
        Ok(Self::new(&[sea, caspian]))
    }

    /// Bodies of water that do not overlap, each as rings of one polygon:
    /// clockwise, and holes the other way. A ring alone may go either way.
    pub fn new(waters: &[Vec<Vec<Coord>>]) -> Self {
        let mut grid = vec![false; COLUMNS * ROWS];
        let place = |c: Coord| {
            let x = (f64::from(c.lon) / 1e6 + 1800.0).clamp(0.0, COLUMNS as f64 - 0.001);
            let y = (f64::from(c.lat) / 1e6 + 900.0).clamp(0.0, ROWS as f64 - 0.001);
            (x, y)
        };
        for rings in waters {
            let mut cuts: Vec<Vec<f64>> = vec![Vec::new(); ROWS];
            for r in rings {
                for (i, &b) in r.iter().enumerate() {
                    let (p, q) = (place(r[(i + r.len() - 1) % r.len()]), place(b));
                    let (lo, hi) = if p.1 < q.1 { (p, q) } else { (q, p) };
                    for (row, cuts) in cuts.iter_mut().enumerate().skip(lo.1 as usize) {
                        let y = row as f64 + 0.5;
                        if y >= hi.1 {
                            break;
                        }
                        if y >= lo.1 {
                            cuts.push(lo.0 + (y - lo.1) / (hi.1 - lo.1) * (hi.0 - lo.0));
                        }
                    }
                }
            }
            for (row, mut c) in cuts.into_iter().enumerate() {
                c.sort_by(f64::total_cmp);
                for [from, to] in c.as_chunks::<2>().0 {
                    let (from, to) = ((from + 0.5) as usize, (to + 0.5) as usize);
                    for v in &mut grid[row * COLUMNS + from..row * COLUMNS + to.min(COLUMNS)] {
                        *v = true;
                    }
                }
            }
        }
        let mut shores = Vec::new();
        for rings in waters {
            for r in rings {
                let back = rings.len() == 1 && rings::area2(r) > 0;
                for (i, &b) in r.iter().enumerate() {
                    let a = r[(i + r.len() - 1) % r.len()];
                    // The ends of the map are no shores.
                    let end = is_end(&(a, b)) || a.lat == b.lat && a.lat < -899_000_000;
                    if a != b && !end {
                        shores.push(if back { (b, a) } else { (a, b) });
                    }
                }
            }
        }
        Self {
            grid,
            coasts: Coasts::new(&shores),
            shores,
        }
    }

    /// Is there a shore in a region?
    pub fn is_coastal(&self, limits: &[Polygon]) -> bool {
        // Not farther than the overview may be wrong.
        const ASIDE: i32 = 500_000;
        let boxes = limits.iter().map(|p| BBox::of(p.outer.iter().copied()));
        let boxes = boxes.map(|mut b| {
            for v in [&mut b.min.lon, &mut b.min.lat] {
                *v = v.saturating_sub(ASIDE);
            }
            for v in [&mut b.max.lon, &mut b.max.lat] {
                *v = v.saturating_add(ASIDE);
            }
            b
        });
        let boxes: Vec<BBox> = boxes.collect();
        (self.shores.iter()).any(|e| boxes.iter().any(|b| touches(e, b)))
    }

    /// Is a point in the sea, as exactly as the overview has it?
    fn sea(&self, c: Coord) -> bool {
        // Two cells of the grid away from a shore it is not asked for.
        self.far(c, 20_000.0).unwrap_or_else(|| {
            let side = self.coasts.side(c);
            side.map_or_else(|| self.at(c), |s| s.1)
        })
    }

    /// The same if the shore of the overview is not nearer than this.
    pub(crate) fn beyond(&self, c: Coord, metres: f64) -> Option<bool> {
        self.far(c, metres.max(20_000.0)).or_else(|| {
            let (near, sea) = self.coasts.side(c)?;
            (square(near).sqrt() * METRES > metres).then_some(sea)
        })
    }

    /// Is there land in the cell of the grid or one next to it?
    fn has_land_near(&self, c: Coord) -> bool {
        let near = |i: i32| {
            let lon = c.lon.saturating_add((i % 3 - 1) * 1_000_000);
            Coord::new(lon, c.lat.saturating_add((i / 3 - 1) * 1_000_000))
        };
        (0..9).any(|i| !self.at(near(i)))
    }

    /// Is the point in the sea?
    fn at(&self, c: Coord) -> bool {
        let x = ((c.lon as i64 + 1_800_000_000) / 1_000_000).clamp(0, COLUMNS as i64 - 1);
        let y = ((c.lat as i64 + 900_000_000) / 1_000_000).clamp(0, ROWS as i64 - 1);
        self.grid[y as usize * COLUMNS + x as usize]
    }

    /// The same for a point with nothing else that near; `None` near a shore.
    pub(crate) fn far(&self, c: Coord, metres: f64) -> Option<bool> {
        let sea = self.at(c);
        let (degree, step) = (111_000.0, 1_000_000);
        let rows = (metres / degree * 10.0).ceil() as i64;
        let narrow = c.lat_deg().to_radians().cos().max(0.02);
        let columns = (metres / degree / narrow * 10.0).ceil() as i64;
        let same = |(x, y): (i64, i64)| {
            let lon = i64::from(c.lon) + x * step + 1_800_000_000;
            let lon = lon.rem_euclid(3_600_000_000) - 1_800_000_000;
            let lat = (i64::from(c.lat) + y * step).clamp(-900_000_000, 900_000_000);
            self.at(Coord::new(lon as i32, lat as i32)) == sea
        };
        (-rows..=rows)
            .all(|y| (-columns..=columns).all(|x| same((x, y))))
            .then_some(sea)
    }
}

// ------------------------------------------------------------------- area --

/// Where an extract has data that is its own.
#[derive(Default)]
pub struct Area {
    pub limits: Vec<Polygon>,
    /// Parts that belong to other extracts, for an extract larger than its
    /// region. Its coasts are not known there, but the sea has to be: the
    /// waters of an island may reach into the outline of a neighbour.
    pub without: Vec<Polygon>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cover {
    Out,
    Cross,
    In,
}

pub(crate) fn cover(polys: &[Polygon], b: &BBox) -> Cover {
    let mut inside = false;
    for p in polys {
        for r in std::iter::once(&p.outer).chain(&p.holes) {
            let crossed = |i: usize| touches(&(r[(i + r.len() - 1) % r.len()], r[i]), b);
            if (0..r.len()).any(crossed) {
                return Cover::Cross;
            }
        }
        inside |= rings::contains(p, b.min);
    }
    if inside { Cover::In } else { Cover::Out }
}

impl Area {
    /// Whether objects in this box may be left to other extracts.
    pub fn is_foreign(&self, b: &BBox) -> bool {
        !self.without.is_empty() && cover(&self.without, b) == Cover::In
    }
}

/// Does an edge meet a box? (Liang, Barsky, 1984)
fn touches(e: &Edge, b: &BBox) -> bool {
    clip(e, b).is_some()
}

/// The part of an edge in a box. Ends on the edge of the box lie exactly on it.
fn clip(e: &Edge, b: &BBox) -> Option<Edge> {
    if b.contains(e.0) && b.contains(e.1) {
        return Some(*e);
    }
    let (p, q) = (
        [i64::from(e.0.lon), i64::from(e.0.lat)],
        [i64::from(e.1.lon), i64::from(e.1.lat)],
    );
    let lo = [i64::from(b.min.lon), i64::from(b.min.lat)];
    let hi = [i64::from(b.max.lon), i64::from(b.max.lat)];
    let (mut from, mut to) = ((0.0f64, None), (1.0f64, None));
    for i in 0..2 {
        let d = (q[i] - p[i]) as f64;
        if d == 0.0 {
            if p[i] < lo[i] || p[i] > hi[i] {
                return None;
            }
            continue;
        }
        let (near, far) = if d > 0.0 {
            (lo[i], hi[i])
        } else {
            (hi[i], lo[i])
        };
        let (t0, t1) = ((near - p[i]) as f64 / d, (far - p[i]) as f64 / d);
        if t0 > from.0 {
            from = (t0, Some((i, near)));
        }
        if t1 < to.0 {
            to = (t1, Some((i, far)));
        }
    }
    if from.0 > to.0 {
        return None;
    }
    let point = |(t, edge): (f64, Option<(usize, i64)>), end: Coord| match edge {
        None => end,
        Some((axis, v)) => {
            let mut c = [0, 1].map(|i| (p[i] as f64 + t * (q[i] - p[i]) as f64).round() as i64);
            c[axis] = v;
            let o = 1 - axis;
            c[o] = c[o].clamp(lo[o], hi[o]);
            Coord::new(c[0] as i32, c[1] as i32)
        }
    };
    Some((point(from, e.0), point(to, e.1)))
}

// ------------------------------------------------------------------ cells --

#[derive(Clone, Copy, PartialEq, Eq)]
enum Cell {
    /// Nothing of ours.
    Any,
    Sea,
    Land,
    /// Written already.
    Done,
}

/// What was found, for the statistics.
#[derive(Default, Debug, PartialEq, Eq)]
pub struct Report {
    /// Smallest cells where the coast is broken.
    pub broken: u64,
    /// Ways that are no coast, see [`stray`].
    pub stray: u64,
}

struct Builder<'a> {
    area: &'a Area,
    prior: &'a Prior,
    coasts: Coasts,
    /// Where a coast ends because the extract does.
    ends: Vec<Coord>,
    report: Report,
    emit: &'a mut dyn FnMut(TileId, Vec<Polygon>),
}

/// Grows when the sea of an extract gets another shape, so that maps made
/// before can be found.
pub const RULES: u32 = 4;

/// Calls `emit` with the sea in each cell. `ways` keep the water on their right.
pub fn build(
    ways: &[Vec<Coord>],
    area: &Area,
    prior: &Prior,
    emit: &mut dyn FnMut(TileId, Vec<Polygon>),
) -> Report {
    let stray = stray(ways, prior);
    let foreign = foreign(ways, &area.limits);
    let own = || {
        let all = ways.iter().zip(stray.iter().zip(&foreign));
        all.filter(|(_, (s, f))| !**s && !**f).map(|w| w.0)
    };
    let edges: Vec<Edge> = own()
        .flat_map(|w| w.windows(2).map(|e| (e[0], e[1])))
        .filter(|e| e.0 != e.1)
        .collect();
    let mut b = Builder {
        area,
        prior,
        coasts: Coasts::new(&edges),
        ends: ends(own()),
        report: Report {
            stray: stray.iter().filter(|s| **s).count() as u64,
            ..Default::default()
        },
        emit,
    };
    let root = TileId { z: 0, x: 0, y: 0 };
    let cell = b.cell(root, edges, prior.shores.clone(), false);
    b.put(root, cell);
    b.report
}

/// Ways that cannot be a coast: islands in the middle of a land. A shop in
/// Tehran was one, and made a sea of everything around it; a yard in Buenos
/// Aires, seven kilometres from the shore, flooded the south of the city. Both
/// the overview and the nearest other coast have land there. Islands of a long
/// estuary, which the overview does not have, lie on the water side of its
/// shores.
pub fn stray(ways: &[Vec<Coord>], prior: &Prior) -> Vec<bool> {
    let inland = |w: &Vec<Coord>| w.iter().all(|c| prior.far(*c, OPEN) == Some(false));
    let dry = |w: &Vec<Coord>| w.iter().all(|c| !prior.sea(*c));
    // The overview has bays where there are none, so for a small ring it is
    // enough that there is land not far from it.
    let small = |w: &Vec<Coord>| {
        let b = BBox::of(w.iter().copied());
        let high = (f64::from(b.max.lat) - f64::from(b.min.lat)) * METRES;
        let wide = (f64::from(b.max.lon) - f64::from(b.min.lon)) * METRES;
        high < BESIDE && wide * b.min.lat_deg().to_radians().cos() < BESIDE
    };
    let starts_on_land = |w: &Vec<Coord>| {
        let on_land = |c: &Coord| {
            if small(w) {
                prior.has_land_near(*c)
            } else {
                !prior.sea(*c)
            }
        };
        w.first().is_some_and(on_land)
    };
    // Is there land all around? A river may cross it, a lonely atoll has sea.
    let enclosed = |w: &Vec<Coord>| {
        const ASIDE: f64 = 15_000.0;
        let at = w[0];
        let k = at.lat_deg().to_radians().cos().max(0.01);
        let land = |n: &i32| {
            let (y, x) = (f64::from(*n) * std::f64::consts::FRAC_PI_4).sin_cos();
            let lon = f64::from(at.lon) + x * ASIDE / METRES / k;
            let lat = f64::from(at.lat) + y * ASIDE / METRES;
            !prior.sea(Coord::new(lon as i32, lat as i32))
        };
        (0..8).filter(land).count() >= 7
    };
    let mut out = vec![false; ways.len()];
    // Ways that hang together are judged together.
    let mut at: HashMap<Coord, Vec<usize>> = HashMap::new();
    for (i, w) in ways.iter().enumerate() {
        for c in w.first().into_iter().chain(w.last()) {
            at.entry(*c).or_default().push(i);
        }
    }
    // With other coasts next to it an island floods nothing, and there are too
    // many of them to look at each.
    const CROWD: usize = 50;
    let mut points: HashMap<(u32, u32), u32> = HashMap::new();
    for c in ways.iter().flatten() {
        *points.entry(cell_of(*c, LAST_ZOOM)).or_default() += 1;
    }
    let at_ends: HashSet<_> = (ends(ways.iter()).into_iter())
        .flat_map(cells_around)
        .collect();
    let crowded = |group: &[usize]| {
        // Beyond the end of a coast there is nobody else.
        if at_ends.contains(&cell_of(ways[group[0]][0], COAST_ZOOM)) {
            return false;
        }
        let own: usize = group.iter().map(|&w| ways[w].len()).sum();
        let (x, y) = cell_of(ways[group[0]][0], LAST_ZOOM);
        let near = (0..9u32).filter_map(|i| {
            let cell = ((x + i % 3).wrapping_sub(1), (y + i / 3).wrapping_sub(1));
            points.get(&cell)
        });
        near.map(|n| *n as usize).sum::<usize>() > own + CROWD
    };
    let mut seen = vec![false; ways.len()];
    let mut doubtful: Vec<Vec<usize>> = Vec::new();
    for i in 0..ways.len() {
        if std::mem::replace(&mut seen[i], true) || !starts_on_land(&ways[i]) {
            continue;
        }
        let mut group = vec![i];
        let mut next = 0;
        while let Some(&w) = group.get(next) {
            next += 1;
            for c in ways[w].first().into_iter().chain(ways[w].last()) {
                for &o in &at[c] {
                    if !std::mem::replace(&mut seen[o], true) {
                        group.push(o);
                    }
                }
            }
        }
        let list = || group.iter().map(|&w| &ways[w]);
        // A sea of its own that the overview does not have may well be one, and
        // a coast that is cut off says nothing.
        let (rings, left) = rings::join(&list().cloned().collect::<Vec<_>>());
        let island = left == 0 && rings.iter().all(|r| rings::area2(r) > 0);
        if island && !crowded(&group) && (list().all(small) || list().all(dry)) {
            group.iter().for_each(|&w| out[w] = true);
            doubtful.push(group);
        }
    }
    // What a coast has on its water side is one too, and so is what that has.
    while !doubtful.is_empty() {
        let points = doubtful
            .iter()
            .flat_map(|g| g.iter().flat_map(|&w| &ways[w]));
        let cells: HashMap<_, Coord> = points.map(|c| (cell_of(*c, COAST_ZOOM), *c)).collect();
        let around: HashSet<_> = cells.into_values().flat_map(cells_around).collect();
        let sure = || ways.iter().zip(&out).filter(|w| !w.1).map(|w| w.0);
        let near = |c: Coord| around.contains(&cell_of(c, COAST_ZOOM));
        let edges: Vec<Edge> = sure()
            .flat_map(|w| w.windows(2).map(|e| (e[0], e[1])))
            .filter(|e| near(e.0) || near(e.1))
            .collect();
        let coasts = Coasts::new(&edges);
        let ends: Vec<Coord> = ends(sure()).into_iter().filter(|c| near(*c)).collect();
        // Land if the nearest coast says so, or the overview if it ends there.
        let on_land = |c: &Coord| {
            let (near, sea) = coasts.side(*c)?;
            let far = square(near);
            let known = far.sqrt() * METRES < OPEN;
            let loose = is_loose(&ends, *c, near, far / 4.0);
            known.then_some(far > 0.0 && if loose { !prior.sea(*c) } else { !sea })
        };
        let (mut left, mut found) = (Vec::new(), Vec::new());
        for g in doubtful {
            let points = || g.iter().flat_map(|&w| &ways[w]);
            // Nobody is near: only the overview is left to ask.
            let mut alone = true;
            let land = points()
                .filter_map(on_land)
                .inspect(|_| alone = false)
                .all(|l| l);
            let inland = || g.iter().all(|&w| inland(&ways[w])) || enclosed(&ways[g[0]]);
            if land && (!alone || inland()) {
                left.push(g);
            } else {
                found.extend(g);
            }
        }
        doubtful = left;
        if found.is_empty() {
            break;
        }
        found.into_iter().for_each(|w| out[w] = false);
    }
    out
}

/// Cells of [`COAST_ZOOM`] that have everything nearer than [`OPEN`].
fn cells_around(c: Coord) -> impl Iterator<Item = (u32, u32)> {
    let n = 1i64 << COAST_ZOOM;
    let wide = 40_075_000.0 / n as f64 * c.lat_deg().to_radians().cos().max(0.05);
    // One more, as another point of the cell may be farther from the equator.
    let many = (OPEN / wide).ceil() as i64 + 1;
    let (x, y) = cell_of(c, COAST_ZOOM);
    let all = (-many..=many).flat_map(move |dx| (-many..=many).map(move |dy| (dx, dy)));
    all.filter_map(move |(dx, dy)| {
        let row = u32::try_from(i64::from(y) + dy).ok()?;
        Some(((i64::from(x) + dx).rem_euclid(n) as u32, row))
    })
}

/// Coasts that are broken off and do not come into the area: one side of an
/// island of somebody else. Without the other side all in front of it is land.
/// Japan has the east of Kunashir and lost a strait to it.
fn foreign(ways: &[Vec<Coord>], limits: &[Polygon]) -> Vec<bool> {
    let ends: HashSet<Coord> = ends(ways.iter()).into_iter().collect();
    let mut out = vec![false; ways.len()];
    if ends.is_empty() {
        return out;
    }
    let mut at: HashMap<Coord, Vec<usize>> = HashMap::new();
    for (i, w) in ways.iter().enumerate() {
        for c in w.first().into_iter().chain(w.last()) {
            at.entry(*c).or_default().push(i);
        }
    }
    let boxes: Vec<BBox> = (limits.iter())
        .map(|p| BBox::of(p.outer.iter().copied()))
        .collect();
    let inside = |c: &Coord| {
        let mut near = limits.iter().zip(&boxes).filter(|l| l.1.contains(*c));
        near.any(|(p, _)| rings::contains(p, *c))
    };
    let mut seen = vec![false; ways.len()];
    for start in ends {
        let mut group: Vec<usize> = Vec::new();
        let mut open = vec![start];
        while let Some(c) = open.pop() {
            for &w in &at[&c] {
                if !std::mem::replace(&mut seen[w], true) {
                    group.push(w);
                    open.extend(ways[w].first().into_iter().chain(ways[w].last()));
                }
            }
        }
        // Also those that pass through between two points.
        let through = |e: &[Coord]| {
            const STEP: f64 = 100_000.0;
            let [x, y] = [(e[0].lon, e[1].lon), (e[0].lat, e[1].lat)]
                .map(|(a, b)| (f64::from(a), f64::from(b) - f64::from(a)));
            let n = (x.1.hypot(y.1) / STEP) as i32;
            let at = |i: i32| f64::from(i) / f64::from(n + 1);
            (1..=n).any(|i| {
                let c = [x, y].map(|v| (v.0 + v.1 * at(i)) as i32);
                inside(&Coord::new(c[0], c[1]))
            })
        };
        let comes = |w: &Vec<Coord>| w.iter().any(inside) || w.windows(2).any(through);
        if !group.iter().any(|&w| comes(&ways[w])) {
            group.into_iter().for_each(|w| out[w] = true);
        }
    }
    out
}

/// Ends of coasts that go on in another extract. At the 180th meridian a coast
/// goes on at its other side.
fn ends<'a>(ways: impl Iterator<Item = &'a Vec<Coord>>) -> Vec<Coord> {
    let mut n: HashMap<Coord, i32> = HashMap::new();
    for w in ways {
        if let (Some(a), Some(b)) = (w.first(), w.last()) {
            *n.entry(*a).or_default() += 1;
            *n.entry(*b).or_default() -= 1;
        }
    }
    n.retain(|c, n| *n != 0 && c.lon.abs() < rings::EDGE - rings::NEAR_EDGE);
    n.into_keys().collect()
}

fn cell_of(c: Coord, zoom: u8) -> (u32, u32) {
    let t = TileId::containing(geocore::WorldPoint::from_coord(c), zoom);
    (t.x, t.y)
}

fn box_ring(b: &BBox) -> Vec<Coord> {
    vec![
        b.min,
        Coord::new(b.max.lon, b.min.lat),
        b.max,
        Coord::new(b.min.lon, b.max.lat),
    ]
}

impl Builder<'_> {
    fn put(&mut self, id: TileId, cell: Cell) {
        if cell == Cell::Sea {
            let outer = box_ring(&id.bbox());
            (self.emit)(
                id,
                vec![Polygon {
                    outer,
                    holes: Vec::new(),
                }],
            );
        }
    }

    /// `edges` are those of the parent; `inside` tells that the parent is
    /// ours as a whole.
    fn cell(
        &mut self,
        id: TileId,
        mut edges: Vec<Edge>,
        mut shores: Vec<Edge>,
        inside: bool,
    ) -> Cell {
        let b = id.bbox();
        let inside = inside
            || match cover(&self.area.limits, &b) {
                Cover::Out => return Cell::Any,
                c => c == Cover::In,
            };
        edges.retain(|e| touches(e, &b));
        shores.retain(|e| touches(e, &b));
        if edges.is_empty() && (inside || id.z >= LAST_ZOOM) {
            let at = b.center();
            let own = self.own(at);
            let sea = |sea: bool| if sea { Cell::Sea } else { Cell::Land };
            if id.z < COAST_ZOOM {
                // One point speaks for much only if nobody contradicts it.
                let told = self.prior.sea(at);
                if shores.is_empty() && own.is_none_or(|s| s == told) {
                    return sea(told);
                }
            } else if let Some(s) = own.filter(|s| !s || !self.is_missing(&shores, &b)) {
                return sea(s);
            } else if let Some(cell) = self.overview(id, &shores) {
                return cell;
            }
        }
        if !edges.is_empty() && id.z >= COAST_ZOOM {
            if let Some(polys) = close(&edges, &b) {
                if polys.is_empty() {
                    // The coast only touches the edge of the cell.
                    return self.uniform(id, &shores);
                }
                (self.emit)(id, polys);
                return Cell::Done;
            }
            if id.z == GAP_ZOOM {
                self.report.broken += 1;
                return self.uniform(id, &shores);
            }
        }
        let children = id.children();
        let found = children.map(|c| self.cell(c, edges.clone(), shores.clone(), inside));
        let whole = |v: Cell| {
            // What is not ours must not make a cell much larger.
            let same = |c: &Cell| *c == v || (*c == Cell::Any && id.z >= COAST_ZOOM);
            found.iter().all(same) && found.contains(&v)
        };
        if let Some(v) = [Cell::Any, Cell::Sea, Cell::Land]
            .into_iter()
            .find(|v| whole(*v))
        {
            return v;
        }
        for (id, cell) in children.into_iter().zip(found) {
            self.put(id, cell);
        }
        Cell::Done
    }

    /// Sea or land for a cell whose own coast does not part it.
    fn uniform(&mut self, id: TileId, shores: &[Edge]) -> Cell {
        let at = id.bbox().center();
        let whole = |sea: bool| if sea { Cell::Sea } else { Cell::Land };
        match self.own(at) {
            Some(sea) => whole(sea),
            None => self
                .overview(id, shores)
                .unwrap_or_else(|| whole(self.prior.sea(at))),
        }
    }

    /// The cell as the overview has it, with the shape of its shore; `None` if
    /// that has to be looked at in smaller cells.
    fn overview(&mut self, id: TileId, shores: &[Edge]) -> Option<Cell> {
        let b = id.bbox();
        let polys = match close(shores, &b) {
            Some(p) => p,
            None if id.z >= LAST_ZOOM => Vec::new(),
            None => return None,
        };
        if shores.is_empty() || polys.is_empty() {
            let sea = self.prior.sea(b.center());
            return Some(if sea { Cell::Sea } else { Cell::Land });
        }
        (self.emit)(id, polys);
        Some(Cell::Done)
    }

    /// Does the overview have a shore in a box that the own coast has not?
    fn is_missing(&self, shores: &[Edge], b: &BBox) -> bool {
        let far = |c: Coord| {
            let near = self.coasts.side(c);
            near.is_none_or(|(near, _)| square(near).sqrt() * METRES > OPEN)
        };
        let ends = shores.iter().filter_map(|e| clip(e, b));
        ends.flat_map(|e| [e.0, e.1]).any(far)
    }

    /// Is a point in the sea? `None` if the own coast cannot tell.
    fn own(&self, at: Coord) -> Option<bool> {
        let (near, sea) = self.coasts.side(at)?;
        let far = square(near);
        // Beyond the end of a coast its side says nothing: that is where the
        // nearest point is the end or, seen from here, close to it. Farther
        // from the end the overview may be older than the coast: it has bays
        // that are dry today and takes the ice shelves of Antarctica for sea,
        // but it seldom has a land that is none.
        if is_loose(&self.ends, at, near, far / 4.0)
            || is_loose(&self.ends, at, [0.0; 2], far * 2.0)
                && if sea {
                    self.prior.beyond(at, BESIDE) == Some(false)
                } else {
                    self.prior.far(at, OPEN) == Some(true)
                }
        {
            return None;
        }
        // The next coast is far, and the overview has nothing but land here.
        // Where that has water near, the coast has to be much farther: it takes
        // the flats of a delta for land. The shore of the land is missing then,
        // as in the outline of another extract.
        let metres = far.sqrt() * METRES;
        if sea
            && (metres > INLAND && self.prior.far(at, OPEN) == Some(false)
                || metres > OPEN && !self.prior.sea(at))
        {
            return None;
        }
        // A coast between here and there may be missing.
        let foreign = || self.area.without.iter().any(|p| rings::contains(p, at));
        (far.sqrt() * METRES <= BESIDE || !foreign()).then_some(sea)
    }
}

/// Does a coast end within this distance (squared) of a place near `at`?
fn is_loose(ends: &[Coord], at: Coord, place: [f64; 2], far: f64) -> bool {
    let to = flat(at);
    ends.iter().any(|c| {
        let [x, y] = to(*c);
        square([x - place[0], y - place[1]]) <= far
    })
}

fn square([x, y]: [f64; 2]) -> f64 {
    x * x + y * y
}

/// Edges of coasts with the water on their right, by cell.
struct Coasts([HashMap<(u32, u32), Vec<Edge>>; 2]);

/// Near the poles cells are too narrow to look far.
const NEAR_ZOOMS: [u8; 2] = [COAST_ZOOM, COAST_ZOOM - 4];

/// The ends of the map at the 180th meridian are no shores. They are not drawn
/// quite straight: some points in Antarctica are 200 units aside.
fn is_end(e: &Edge) -> bool {
    let edge = rings::EDGE - 1000;
    e.0.lon.abs() >= edge && e.1.lon.abs() >= edge && (e.0.lon < 0) == (e.1.lon < 0)
}

fn is_polar(at: Coord) -> bool {
    at.lat.abs() > 600_000_000
}

impl Coasts {
    fn new(edges: &[Edge]) -> Self {
        Self(NEAR_ZOOMS.map(|z| {
            let mut near: HashMap<(u32, u32), Vec<Edge>> = HashMap::new();
            for e in edges.iter().filter(|e| !is_end(e)) {
                // Long edges are rare; both ends find them well enough.
                let (a, b) = (cell_of(e.0, z), cell_of(e.1, z));
                near.entry(a).or_default().push(*e);
                if b != a {
                    near.entry(b).or_default().push(*e);
                }
            }
            near
        }))
    }

    /// Is the point on the water side of the nearest coast? With the place of
    /// that, see [`flat`].
    fn side(&self, at: Coord) -> Option<([f64; 2], bool)> {
        self.side_in(at, 0).or_else(|| {
            let found = is_polar(at).then(|| self.side_in(at, 1)).flatten();
            found.filter(|(near, _)| square(*near).sqrt() * METRES < POLAR)
        })
    }

    fn side_in(&self, at: Coord, level: usize) -> Option<([f64; 2], bool)> {
        let zoom = NEAR_ZOOMS[level];
        let flat = flat(at);
        let (x, y) = cell_of(at, zoom);
        let mut best: Option<(f64, f64, [f64; 2])> = None;
        let many = if level == 0 && is_polar(at) {
            FAR / 4
        } else {
            FAR
        };
        let mut last = many;
        for r in 0..=many {
            if r > last {
                break;
            }
            for dx in -r..=r {
                for dy in -r..=r {
                    if dx.abs().max(dy.abs()) != r {
                        continue;
                    }
                    let n = 1i64 << zoom;
                    let key = ((i64::from(x) + dx).rem_euclid(n), i64::from(y) + dy);
                    let Ok(row) = u32::try_from(key.1) else {
                        continue;
                    };
                    for e in self.0[level]
                        .get(&(key.0 as u32, row))
                        .into_iter()
                        .flatten()
                    {
                        let (a, b) = (flat(e.0), flat(e.1));
                        let d = [b[0] - a[0], b[1] - a[1]];
                        let len = d[0] * d[0] + d[1] * d[1];
                        if len == 0.0 {
                            continue;
                        }
                        let t = (-(a[0] * d[0] + a[1] * d[1]) / len).clamp(0.0, 1.0);
                        let q = [a[0] + t * d[0], a[1] + t * d[1]];
                        let far = q[0] * q[0] + q[1] * q[1];
                        // At a common end of two edges the one that is seen
                        // more from the side knows better.
                        let side = (d[0] * a[1] - d[1] * a[0]) / (len * far.max(1e-9)).sqrt();
                        let closer = |b: (f64, f64, [f64; 2])| {
                            far < b.0 * (1.0 - 1e-9)
                                || (far <= b.0 * (1.0 + 1e-9) && side.abs() > b.1.abs())
                        };
                        if best.is_none_or(closer) {
                            best = Some((far, side, q));
                        }
                    }
                }
            }
            // Something in the corner of this ring may be farther than what
            // is in the next ones.
            if best.is_some() {
                last = last.min(r * 3 / 2 + 1);
            }
        }
        best.map(|b| (b.2, b.1 > 0.0))
    }
}

/// Offsets from a point, in units of latitude.
fn flat(at: Coord) -> impl Fn(Coord) -> [f64; 2] {
    let k = at.lat_deg().to_radians().cos().max(0.01);
    move |c: Coord| {
        // The short way, also over the 180th meridian.
        let d = i64::from(c.lon) - i64::from(at.lon);
        let d = (d + 1_800_000_000).rem_euclid(3_600_000_000) - 1_800_000_000;
        [d as f64 * k, f64::from(c.lat) - f64::from(at.lat)]
    }
}

/// Position on the edge of a box, clockwise from the north-west corner.
fn around(p: Coord, b: &BBox) -> Option<f64> {
    let part = |v: i32, from: i32, to: i32| {
        (f64::from(v) - f64::from(from)) / (f64::from(to) - f64::from(from))
    };
    Some(if p.lat == b.max.lat && p.lon < b.max.lon {
        part(p.lon, b.min.lon, b.max.lon)
    } else if p.lon == b.max.lon && p.lat > b.min.lat {
        1.0 + part(p.lat, b.max.lat, b.min.lat)
    } else if p.lat == b.min.lat && p.lon > b.min.lon {
        2.0 + part(p.lon, b.max.lon, b.min.lon)
    } else if p.lon == b.min.lon {
        3.0 + part(p.lat, b.min.lat, b.max.lat)
    } else {
        return None;
    })
}

/// The sea in a box whose coast is `edges`; `None` if the coast has gaps or
/// contradicts itself.
fn close(edges: &[Edge], b: &BBox) -> Option<Vec<Polygon>> {
    let mut next: HashMap<Coord, Vec<Coord>> = HashMap::new();
    let mut ends: HashMap<Coord, i32> = HashMap::new();
    for e in edges {
        let Some((p, q)) = clip(e, b).filter(|e| e.0 != e.1) else {
            continue;
        };
        // An edge along the edge of the box parts nothing inside it.
        let along = p.lon == q.lon && (p.lon == b.min.lon || p.lon == b.max.lon)
            || p.lat == q.lat && (p.lat == b.min.lat || p.lat == b.max.lat);
        if along {
            continue;
        }
        next.entry(p).or_default().push(q);
        *ends.entry(p).or_default() -= 1;
        *ends.entry(q).or_default() += 1;
    }
    let mut chains: Vec<Vec<Coord>> = Vec::new();
    let walk = |from: Coord, next: &mut HashMap<Coord, Vec<Coord>>| {
        let mut line = vec![from];
        let mut p = from;
        while let Some(q) = next.get_mut(&p).and_then(Vec::pop) {
            line.push(q);
            p = q;
        }
        line
    };
    // Open chains first: they start where more leaves than arrives.
    let mut starts: Vec<Coord> = Vec::new();
    for (&p, &n) in &ends {
        if n != 0 && around(p, b).is_none() {
            return None; // a gap
        }
        starts.extend((n < 0).then_some(p));
    }
    starts.sort_unstable();
    for p in starts {
        for _ in 0..-ends[&p] {
            chains.push(walk(p, &mut next));
        }
    }
    let mut loops: Vec<Vec<Coord>> = Vec::new();
    let mut rest: Vec<Coord> = next.keys().copied().collect();
    rest.sort_unstable();
    for p in rest {
        while next.get(&p).is_some_and(|n| !n.is_empty()) {
            let mut line = walk(p, &mut next);
            if line.last() != line.first() {
                return None;
            }
            line.pop();
            rings::simple_loops(&line, &mut loops);
        }
    }
    // Water has to be on the right of every loop: an island counter-clockwise.
    let mut seas = Vec::new();
    let mut lands = Vec::new();
    for l in loops {
        match rings::area2(&l) {
            0 => {}
            a if a > 0 => lands.push(l),
            _ => seas.push(l),
        }
    }
    if chains.is_empty() {
        let largest = |l: &[Vec<Coord>]| l.iter().map(|r| rings::area2(r).abs()).max();
        if largest(&lands) > largest(&seas) {
            seas.push(box_ring(b));
        }
    } else {
        // From where a chain leaves the box, along its edge to where the next
        // one enters.
        let mut events: Vec<(f64, bool, usize)> = Vec::new();
        for (i, c) in chains.iter().enumerate() {
            events.push((around(*c.first()?, b)?, true, i));
            events.push((around(*c.last()?, b)?, false, i));
        }
        events.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let n = events.len();
        let mut after = vec![(0usize, 0.0, 0.0); chains.len()];
        for k in 0..n {
            let (here, there) = (events[k], events[(k + 1) % n]);
            if here.1 == there.1 {
                return None;
            }
            if !here.1 {
                after[here.2] = (there.2, here.0, there.0);
            }
        }
        // Clockwise from the north-west; position 0 is the first.
        let corners = [
            Coord::new(b.min.lon, b.max.lat),
            b.max,
            Coord::new(b.max.lon, b.min.lat),
            b.min,
        ];
        let mut used = vec![false; chains.len()];
        for start in 0..chains.len() {
            let (mut i, mut ring) = (start, Vec::new());
            while !std::mem::replace(&mut used[i], true) {
                ring.extend_from_slice(&chains[i]);
                let (to, s, t) = after[i];
                let t = if t < s { t + 4.0 } else { t };
                let mut k = s.floor() + 1.0;
                while k < t {
                    ring.push(corners[k as usize % 4]);
                    k += 1.0;
                }
                i = to;
            }
            if !ring.is_empty() {
                ring.dedup();
                rings::simple_loops(&ring, &mut seas);
            }
        }
    }
    let signs: HashSet<Vec<Coord>> = seas.iter().map(|r| normal(r.clone())).collect();
    let polys = rings::nest(seas.into_iter().chain(lands).collect());
    // Sea and land must alternate.
    let ok = polys.iter().all(|p| {
        signs.contains(&normal(p.outer.clone()))
            && p.holes.iter().all(|h| !signs.contains(&normal(h.clone())))
    });
    ok.then_some(polys)
}

/// A ring without its starting point and direction.
fn normal(mut r: Vec<Coord>) -> Vec<Coord> {
    if rings::area2(&r) < 0 {
        r.reverse();
    }
    let first = (0..r.len()).min_by_key(|&i| r[i]).unwrap_or(0);
    r.rotate_left(first);
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(lon: f64, lat: f64) -> Coord {
        Coord::from_degrees(lon, lat)
    }

    fn line(p: &[(f64, f64)]) -> Vec<Coord> {
        p.iter().map(|&(x, y)| at(x, y)).collect()
    }

    /// The same with a point every 0.05°, as real shores have them.
    fn fine(p: &[(f64, f64)]) -> Vec<Coord> {
        let mut out = vec![at(p[0].0, p[0].1)];
        for e in p.windows(2) {
            let ((x, y), (u, v)) = (e[0], e[1]);
            let n = ((u - x).hypot(v - y) / 0.05).ceil();
            let part = |i: u32| f64::from(i) / n;
            out.extend((1..=n as u32).map(|i| at(x + part(i) * (u - x), y + part(i) * (v - y))));
        }
        out
    }

    fn square(w: f64, s: f64, e: f64, n: f64) -> Polygon {
        Polygon {
            outer: line(&[(w, s), (e, s), (e, n), (w, n)]),
            holes: vec![],
        }
    }

    struct Map(Vec<(TileId, Vec<Polygon>)>);

    impl Map {
        fn sea(&self, lon: f64, lat: f64) -> bool {
            let p = at(lon, lat);
            self.0
                .iter()
                .any(|(_, l)| l.iter().any(|x| rings::contains(x, p)))
        }
    }

    fn map(ways: &[Vec<Coord>], area: &Area, prior: &Prior) -> (Map, Report) {
        let mut out = Vec::new();
        let r = build(ways, area, prior, &mut |id, p| out.push((id, p)));
        (Map(out), r)
    }

    /// Land in the south, sea in the north of latitude 10.
    fn north() -> Prior {
        Prior::new(&[vec![line(&[
            (-180.0, 10.0),
            (180.0, 10.0),
            (180.0, 80.0),
            (-180.0, 80.0),
        ])]])
    }

    fn area() -> Area {
        Area {
            limits: vec![square(20.0, 8.0, 24.0, 12.0)],
            without: vec![],
        }
    }

    #[test]
    fn a_coast_that_leaves_the_extract_bounds_its_sea() {
        // Water on the right: the coast runs to the west, with a bay.
        let coast = line(&[
            (25.0, 10.02),
            (22.31, 10.01),
            (22.3, 9.5),
            (22.1, 9.5),
            (22.09, 10.03),
            (19.0, 10.01),
        ]);
        // Islands are counter-clockwise, and one has a pond of the sea.
        let island = |x: f64, y: f64, r: f64| {
            line(&[(x, y), (x + r, y), (x + r, y + r), (x, y + r), (x, y)])
        };
        let mut pond = island(21.05, 11.05, 0.1);
        pond.reverse();
        let ways = [
            coast[..3].to_vec(),
            coast[2..].to_vec(),
            island(21.0, 11.0, 0.3),
            pond,
            island(23.001, 11.001, 0.002),
        ];
        let (m, r) = map(&ways, &area(), &north());
        assert_eq!(r, Report::default());
        for (lon, lat, sea) in [
            (22.0, 10.5, true),
            (22.2, 9.7, true), // the bay
            (22.2, 9.4, false),
            (21.5, 9.9, false),
            (20.1, 8.1, false),
            (23.9, 11.9, true),
            (21.02, 11.02, false),
            (21.1, 11.1, true),
            (23.002, 11.002, false),
            (23.01, 11.01, true),
        ] {
            assert_eq!(m.sea(lon, lat), sea, "{lon} {lat}");
        }
        // Open sea comes in large cells, and cells do not overlap.
        assert!(m.0.iter().any(|(id, _)| id.z < COAST_ZOOM));
        for (i, (a, _)) in m.0.iter().enumerate() {
            for (b, _) in &m.0[..i] {
                let z = a.z.min(b.z);
                let up = |t: &TileId| (t.x >> (t.z - z), t.y >> (t.z - z));
                assert_ne!(up(a), up(b));
            }
        }
    }

    #[test]
    fn a_coast_is_near_over_the_date_line() {
        let a = Area {
            limits: vec![
                square(171.0, -42.0, 180.0, -34.0),
                square(-180.0, -42.0, -175.0, -34.0),
            ],
            without: vec![],
        };
        // Land in the west, as New Zealand has it.
        let coast = line(&[
            (172.0, -42.2),
            (173.0, -41.0),
            (178.5, -34.5),
            (179.0, -33.8),
        ]);
        let water = |w: f64, e: f64| vec![line(&[(w, -60.0), (e, -60.0), (e, 0.0), (w, 0.0)])];
        let prior = Prior::new(&[water(173.7, 180.0), water(-180.0, -170.0)]);
        let (m, r) = map(&[coast], &a, &prior);
        assert_eq!(r, Report::default());
        for (lon, lat) in [
            (-179.0, -38.0),
            (-175.1, -41.9),
            (-179.9, -34.1),
            (179.9, -40.0),
            (174.0, -41.9),
        ] {
            assert!(m.sea(lon, lat), "{lon} {lat}");
        }
        assert!(!m.sea(171.5, -36.0) && !m.sea(177.0, -35.0));
    }

    #[test]
    fn a_coast_that_touches_a_cell_leaves_it_whole() {
        // An edge of cells of zoom 10.
        let x = 21.09375;
        let corner = [(x, 11.1), (21.2, 11.05), (21.2, 11.15), (x, 11.1)];
        let side = [
            (x, 11.05),
            (21.2, 11.05),
            (21.2, 11.15),
            (x, 11.15),
            (x, 11.05),
        ];
        for island in [&corner[..], &side] {
            let (m, r) = map(&[line(island)], &area(), &north());
            assert_eq!(r, Report::default());
            assert!(m.sea(20.9, 11.1) && m.sea(21.09, 11.1) && m.sea(21.3, 11.1));
            assert!(!m.sea(21.15, 11.1));
        }
    }

    #[test]
    fn a_gap_in_the_coast_spoils_only_its_place() {
        let ways = [
            line(&[(25.0, 10.01), (22.001, 10.01)]),
            line(&[(21.999, 10.01), (19.0, 10.01)]),
        ];
        let (m, r) = map(&ways, &area(), &north());
        assert!((1..=4).contains(&r.broken), "{r:?}");
        assert!(m.sea(22.0, 10.1) && !m.sea(22.0, 9.9));
        assert!(m.sea(21.9, 10.02) && !m.sea(21.9, 10.0));
    }

    #[test]
    fn without_a_coast_the_overview_decides() {
        let far = Area {
            limits: vec![square(20.0, 20.0, 21.0, 21.0)],
            without: vec![],
        };
        assert!(map(&[], &far, &north()).0.sea(20.5, 20.5));
        let inland = Area {
            limits: vec![square(20.0, 0.0, 21.0, 1.0)],
            without: vec![],
        };
        assert!(map(&[], &inland, &north()).0.0.is_empty());
    }

    /// Alaska: of the cape of Chukotka there is one way, and the sea to the
    /// north of its end is not on the side of the land.
    #[test]
    fn beyond_the_end_of_a_coast_its_side_says_nothing() {
        // Water on the right, the land is in the south-west.
        let cape = line(&[(20.4, 7.0), (20.5, 9.0), (20.6, 10.0)]);
        let (m, _) = map(&[cape], &area(), &north());
        for lon in [20.1, 20.5, 21.0, 22.0] {
            assert!(m.sea(lon, 10.7) && m.sea(lon, 11.9), "{lon}");
        }
        assert!(!m.sea(20.2, 9.0));
    }

    /// Montenegro: the coast ends at the border and the sea goes on. The
    /// neighbour's coast is only in the overview.
    #[test]
    fn at_the_end_of_a_coast_the_overview_goes_on_with_its_shape() {
        // The shore goes from the north-west to the south-east.
        let shore = |x: f64| (x, 32.0 - x);
        let sea = line(&[shore(14.0), shore(30.0), (14.0, 2.0)]);
        let prior = Prior::new(&[vec![sea]]);
        // Of it only the part in the south-east is in the extract; at its end
        // it turns to the land.
        let own = line(&[(22.05, 9.99), shore(22.03), shore(27.0)]);
        let (m, _) = map(&[own], &area(), &prior);
        for x in [20.1, 20.7, 21.3, 21.9, 22.5, 23.5] {
            let (x, y) = shore(x);
            if !(8.0..12.0).contains(&y) {
                continue;
            }
            for d in [0.03, 0.1, 0.3] {
                assert!(m.sea(x - d, y - d), "{x} -{d}");
                assert!(!m.sea(x + d, y + d), "{x} +{d}");
            }
        }
    }

    /// The Caribbean: a large extract without the coast of Honduras.
    #[test]
    fn a_missing_coast_of_another_has_the_shape_of_the_overview() {
        let a = Area {
            without: vec![square(19.0, 7.0, 25.0, 13.0)],
            ..area()
        };
        let island = line(&[(20.5, 11.0), (20.6, 11.0), (20.6, 11.1), (20.5, 11.0)]);
        let (m, _) = map(&[island], &a, &north());
        for lon in [20.1, 21.0, 22.7, 23.9] {
            assert!(m.sea(lon, 10.01) && !m.sea(lon, 9.99), "{lon}");
        }
        assert!(!m.sea(20.58, 11.03) && m.sea(20.48, 11.03));
    }

    /// Antarctica: its coast is closed along the 180th meridian, and the shelf
    /// ice is land today, also far behind its edge.
    #[test]
    fn polar_land_is_closed_along_the_edge_of_the_map() {
        let a = Area {
            limits: vec![
                square(-180.0, -83.0, -172.0, -73.0),
                square(174.0, -83.0, 180.0, -73.0),
            ],
            without: vec![],
        };
        let coast = line(&[
            (-110.0, -74.0),
            (-180.0, -74.0),
            (-180.0, -79.7),
            (-179.99999, -80.7),
            (-180.0, -81.7),
            (-180.0, -85.0),
            (-110.0, -85.0),
        ]);
        let east = line(&[
            (110.0, -85.0),
            (180.0, -85.0),
            (180.0, -74.0),
            (110.0, -74.0),
        ]);
        // The overview has the shore of the rock.
        let sea = square(-180.0, -83.5, 180.0, -60.0).outer;
        let (m, r) = map(&[coast, east], &a, &Prior::new(&[vec![sea]]));
        assert_eq!(r, Report::default());
        for lon in [-179.99, -179.7, -179.3, -176.0, -172.1, 179.9, 178.0, 175.0] {
            assert!(m.sea(lon, -73.9), "{lon}");
            for lat in [-74.1, -77.8, -79.3, -80.2, -80.7, -81.2, -82.9] {
                assert!(!m.sea(lon, lat), "{lon} {lat}");
            }
        }
    }

    #[test]
    fn a_bay_that_fell_dry_is_land() {
        // The overview still has the coast at 10, today it is at 11.2.
        let ways = [line(&[(25.0, 11.2), (22.0, 11.2), (19.0, 11.2)])];
        let (m, _) = map(&ways, &area(), &north());
        assert!(m.sea(22.0, 11.3));
        for lat in [8.1, 9.9, 10.1, 10.6, 11.1] {
            assert!(!m.sea(21.0, lat) && !m.sea(23.9, lat), "{lat}");
        }
    }

    /// Japan: of Kunashir, outside of its outline, there is only the eastern
    /// side, and a cell with a piece of it was land up to its western edge.
    #[test]
    fn half_an_island_of_others_makes_no_land() {
        // The overview has all of it, from 24.3 to 24.5.
        let prior = Prior::new(&[vec![
            fine(&[
                (18.0, 6.0),
                (18.0, 14.0),
                (26.0, 14.0),
                (26.0, 6.0),
                (18.0, 6.0),
            ]),
            fine(&[
                (24.3, 9.0),
                (24.5, 9.0),
                (24.5, 11.0),
                (24.3, 11.0),
                (24.3, 9.0),
            ]),
        ]]);
        let own = square(21.0, 9.9, 21.1, 10.1);
        let own = [own.outer.clone(), own.outer[..1].to_vec()].concat();
        let half = fine(&[(24.5, 9.0), (24.5, 11.0)]);
        let (m, _) = map(&[own.clone(), half.clone()], &area(), &prior);
        for y in [9.1, 9.7, 10.3, 10.9] {
            assert!(m.sea(23.99, y) && m.sea(23.8, y), "{y}");
        }
        assert!(!m.sea(21.05, 10.0) && m.sea(21.15, 10.0));
        // One that comes into the outline stays.
        let limits = area().limits;
        assert_eq!(foreign(&[own.clone(), half], &limits), [false, true]);
        let into = fine(&[(23.9, 9.0), (24.5, 11.0)]);
        assert_eq!(foreign(&[own, into], &limits), [false, false]);
    }

    /// Finland: islets of a river, beyond the end of the coast at its mouth.
    #[test]
    fn an_islet_beyond_the_end_of_a_coast_makes_no_sea() {
        let islet = line(&[
            (22.02, 9.95),
            (22.0205, 9.95),
            (22.0205, 9.9505),
            (22.02, 9.95),
        ]);
        let coast = fine(&[(25.0, 10.0), (22.03, 10.0)]);
        assert_eq!(stray(&[coast, islet], &north()), [false, true]);
    }

    /// Monaco: the coast ends at both borders, less than a cell apart.
    #[test]
    fn a_short_coast_keeps_its_harbour() {
        // The overview has the shore some metres off, in the sea.
        let prior = Prior::new(&[vec![line(&[
            (15.0, 10.0005),
            (30.0, 10.0005),
            (30.0, 20.0),
            (15.0, 20.0),
        ])]]);
        let own = line(&[
            (22.02, 10.0),
            (22.012, 10.0),
            (22.012, 9.996),
            (22.008, 9.996),
            (22.008, 10.0),
            (22.0, 10.0),
        ]);
        let a = Area {
            limits: vec![square(22.001, 9.98, 22.019, 10.03)],
            without: vec![],
        };
        let (m, _) = map(&[own], &a, &prior);
        for x in [22.004, 22.01, 22.016] {
            assert!(m.sea(x, 10.003) && m.sea(x, 10.015), "{x}");
            assert!(!m.sea(x, 9.994), "{x}");
        }
        assert!(m.sea(22.01, 9.998) && !m.sea(22.006, 9.998) && !m.sea(22.014, 9.998));
    }

    /// Iran: a shop in Tehran is an island in a sea nobody else knows of.
    #[test]
    fn an_island_in_the_middle_of_a_land_is_none() {
        let ring = |x: f64, y: f64, d: f64| {
            line(&[(x, y), (x + d, y), (x + d, y + d), (x, y + d), (x, y)])
        };
        let coast = line(&[(25.0, 10.0), (19.0, 10.0)]);
        let shop = ring(22.0, 8.6, 0.0002);
        let (m, r) = map(&[coast.clone(), shop.clone()], &area(), &north());
        assert_eq!(r.stray, 1);
        assert!(m.sea(22.0, 10.1));
        for (lon, lat) in [(22.0001, 8.6001), (22.001, 8.601), (22.3, 8.7), (20.5, 8.3)] {
            assert!(!m.sea(lon, lat), "{lon} {lat}");
        }
        // Without any other coast too.
        let (m, _) = map(&[shop], &area(), &north());
        assert!(m.sea(22.0, 10.1) && !m.sea(22.3, 8.7) && !m.sea(22.001, 8.601));
        // Islands far up an estuary, which the overview does not have, stay.
        let estuary = line(&[
            (25.0, 10.0),
            (22.1, 10.0),
            (22.1, 9.0),
            (22.0, 9.0),
            (22.0, 10.0),
            (19.0, 10.0),
        ]);
        let islands = [ring(22.04, 9.2, 0.02), ring(22.04, 9.05, 0.02)];
        let ways = [estuary, islands[0].clone(), islands[1].clone()];
        let (m, r) = map(&ways, &area(), &north());
        assert_eq!(r.stray, 0);
        assert!(m.sea(22.05, 9.3) && !m.sea(22.05, 9.21) && !m.sea(22.05, 9.06));
        // And so does a lake with the sign of a sea, but nothing around it.
        let mut lake = ring(22.0, 8.6, 0.1);
        lake.reverse();
        let (m, r) = map(&[coast, lake], &area(), &north());
        assert_eq!(r.stray, 0);
        assert!(m.sea(22.05, 8.65) && !m.sea(22.3, 8.65));
    }

    /// Buenos Aires: a yard with the sign of a coast, seven kilometres from the
    /// real one. Where nobody had another coast near, all was sea.
    #[test]
    fn an_island_on_the_land_side_of_a_coast_is_none() {
        let ring = |x: f64, y: f64, d: f64| {
            line(&[(x, y), (x + d, y), (x + d, y + d), (x, y + d), (x, y)])
        };
        let coast = fine(&[(25.0, 10.0), (19.0, 10.0)]);
        // Two of them: one does not make the other an island.
        let ways = [coast, ring(22.0, 9.93, 0.0005), ring(22.01, 9.93, 0.0005)];
        let (m, r) = map(&ways, &area(), &north());
        assert_eq!(r.stray, 2);
        for (lon, lat) in [(22.0002, 9.9302), (22.005, 9.93), (22.0, 9.8), (21.9, 9.9)] {
            assert!(!m.sea(lon, lat), "{lon} {lat}");
        }
        assert!(m.sea(22.0, 10.01));
        // An island before the shore stays, also where the overview has land.
        let bay = fine(&[
            (25.0, 10.0),
            (22.1, 10.0),
            (22.1, 9.8),
            (21.9, 9.8),
            (21.9, 10.0),
            (19.0, 10.0),
        ]);
        let ways = [bay, ring(22.0, 9.9, 0.01), ring(22.02, 9.9, 0.01)];
        let (m, r) = map(&ways, &area(), &north());
        assert_eq!(r.stray, 0);
        assert!(m.sea(22.015, 9.905) && !m.sea(22.005, 9.905) && !m.sea(22.025, 9.905));
        // So does one next to the end of a coast, if the overview has sea there.
        let end = fine(&[(25.0, 10.0), (22.05, 10.0)]);
        let ways = [end, ring(22.0, 10.01, 0.01)];
        assert_eq!(stray(&ways, &north()), [false, false]);
    }

    /// Canada: of Alaska there are some islands and no mainland. They have the
    /// sea around them, but not a hundred kilometres inland.
    #[test]
    fn an_island_does_not_make_a_far_land_a_sea() {
        // A shore with inlets everywhere, so that no place of the land is far
        // from water. It goes from the north-west to the south-east.
        let mut shore: Vec<(f64, f64)> = Vec::new();
        for i in 0..80 {
            let y = 6.0 + 0.1 * f64::from(i);
            let inlet = if i % 4 == 0 { 23.9 } else { 21.0 };
            shore.extend([(inlet, y), (inlet, y + 0.1)]);
        }
        shore.extend([(10.0, 14.0), (10.0, 6.0)]);
        let sea = fine(&shore);
        let prior = Prior::new(&[vec![sea]]);
        let island = line(&[(20.2, 9.0), (20.3, 9.0), (20.3, 9.1), (20.2, 9.0)]);
        let (m, _) = map(&[island], &area(), &prior);
        for i in 20..59 {
            let y = 6.05 + 0.1 * f64::from(i);
            assert!(m.sea(20.6, y), "{y}");
            for x in [21.5, 22.4, 23.5] {
                assert_eq!(m.sea(x, y), i % 4 == 0, "{x} {y}");
            }
        }
    }

    #[test]
    fn small_coasts_correct_a_coarse_overview() {
        // The overview is 5 km off: the coast is at 9.95.
        let ways = [line(&[(25.0, 9.95), (19.0, 9.95)])];
        let (m, _) = map(&ways, &area(), &north());
        assert!(m.sea(22.0, 9.96) && !m.sea(22.0, 9.94));
        assert!(m.sea(20.001, 9.96) && !m.sea(23.999, 9.94));
    }

    #[test]
    fn parts_of_other_extracts_are_left_to_them() {
        let a = Area {
            without: vec![square(22.0, 7.0, 25.0, 13.0)],
            ..area()
        };
        let (m, _) = map(&[line(&[(25.0, 10.0), (19.0, 10.0)])], &a, &north());
        assert!(m.sea(21.0, 11.0) && m.sea(23.0, 11.0) && !m.sea(23.0, 9.0));
        // Their coasts are not here: the overview keeps their land dry.
        let island = line(&[(20.5, 11.0), (20.6, 11.0), (20.6, 11.1), (20.5, 11.0)]);
        let (m, _) = map(&[island], &a, &north());
        assert!(m.sea(21.0, 11.0) && m.sea(23.0, 11.0) && !m.sea(23.0, 9.0));
        assert!(a.is_foreign(&BBox::of(line(&[(23.0, 9.0), (23.1, 9.1)]))));
        assert!(!a.is_foreign(&BBox::of(line(&[(21.9, 9.0), (22.1, 9.1)]))));
        assert!(!area().is_foreign(&BBox::of(line(&[(23.0, 9.0), (23.1, 9.1)]))));
    }
}
