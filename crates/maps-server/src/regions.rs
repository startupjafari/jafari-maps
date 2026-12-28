//! Regions of all countries out of the installed maps: their borders, how much
//! land they have and how many people live there. The file made of them is the
//! layer `region-statistics`.

use crate::borders::{self, Border};
use crate::data::Catalog;
use anyhow::{Context, Result};
use dataengine::cells::{BLOCK, Counted};
use geobuild::territory::BASE;
use geobuild::world::Lands;
use geocore::geodesy::ring_area;
use geocore::{BBox, Coord, FeatureId, Geometry, Polygon, SourceKind};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

/// A layer refuses objects with 50 000.
const MAX_POINTS: usize = 40_000;
/// Of one country: a page draws them all.
const MAX_SUM: usize = 100_000;
/// Points a region is looked at for land.
const LOOKS: f64 = 4000.0;

pub struct Region {
    /// The relation.
    pub id: u64,
    /// Inside of it, on land if there is any.
    pub at: Coord,
    /// Square kilometres: without the sea that belongs to it, with its lakes.
    pub land: f64,
    /// Without the cells of people there is no number.
    pub people: Option<f64>,
    pub shape: Vec<Polygon>,
}

/// The number of a region, its land, a point and its people.
type Found = (usize, f64, Coord, Option<f64>);

/// Tells quickly whether a point is inside.
struct Inside {
    bbox: BBox,
    /// Units of latitude in a row.
    row: i64,
    /// Edges by the rows they touch.
    rows: Vec<Vec<[Coord; 2]>>,
}

impl Inside {
    fn new(shape: &[Polygon]) -> Self {
        let rings = || {
            shape
                .iter()
                .flat_map(|p| std::iter::once(&p.outer).chain(&p.holes))
        };
        let bbox = BBox::of(rings().flatten().copied());
        let points: usize = rings().map(Vec::len).sum();
        let height = i64::from(bbox.max.lat) - i64::from(bbox.min.lat) + 1;
        let count = (points / 4).clamp(1, 20_000) as i64;
        let row = height / count + 1;
        let mut rows = vec![Vec::new(); (height / row + 1) as usize];
        for r in rings() {
            for (i, a) in r.iter().enumerate() {
                let b = r[(i + 1) % r.len()];
                if a.lat == b.lat {
                    continue;
                }
                let at = |lat: i32| ((i64::from(lat) - i64::from(bbox.min.lat)) / row) as usize;
                for row in &mut rows[at(a.lat.min(b.lat))..=at(a.lat.max(b.lat))] {
                    row.push([*a, b]);
                }
            }
        }
        Self { bbox, row, rows }
    }

    /// Where a parallel crosses the outlines, ascending.
    fn crossings(&self, lat: i32) -> Vec<f64> {
        if lat < self.bbox.min.lat || lat > self.bbox.max.lat {
            return Vec::new();
        }
        let n = (i64::from(lat) - i64::from(self.bbox.min.lat)) / self.row;
        let edges = self.rows[n as usize].iter();
        let mut x: Vec<f64> = edges
            .filter(|[a, b]| (a.lat > lat) != (b.lat > lat))
            .map(|[a, b]| {
                let t = f64::from(lat - a.lat) / (f64::from(b.lat) - f64::from(a.lat));
                f64::from(a.lon) + t * (f64::from(b.lon) - f64::from(a.lon))
            })
            .collect();
        x.sort_by(f64::total_cmp);
        x
    }

    fn has(&self, c: Coord) -> bool {
        if !self.bbox.contains(c) {
            return false;
        }
        let x = self.crossings(c.lat);
        x.iter().filter(|x| **x < f64::from(c.lon)).count() % 2 == 1
    }

    /// The share of the area that is land, and the middle of the widest place,
    /// on land if there is any.
    fn land(&self, is_land: &impl Fn(Coord) -> bool) -> (f64, Coord) {
        let b = self.bbox;
        let (w, h) = (
            f64::from(b.max.lon) - f64::from(b.min.lon) + 1.0,
            f64::from(b.max.lat) - f64::from(b.min.lat) + 1.0,
        );
        let rows = LOOKS.sqrt() as i32;
        let step = w / LOOKS.sqrt();
        let (mut all, mut land) = (0.0, 0.0);
        let middle = Coord::new(
            (f64::from(b.min.lon) + w / 2.0) as i32,
            (f64::from(b.min.lat) + h / 2.0) as i32,
        );
        let mut best = [(0.0, middle); 2];
        for i in 0..rows {
            let part = (f64::from(i) + 0.5) / f64::from(rows);
            let lat = (f64::from(b.min.lat) + h * part) as i32;
            let share = Coord::new(0, lat).lat_deg().to_radians().cos();
            // Towards the edges in the north and south a wide place is a thin one.
            let deep = part.min(1.0 - part).sqrt();
            for s in self.crossings(lat).as_chunks::<2>().0 {
                // The points of the grid of the whole box that are inside.
                let from = ((s[0] - f64::from(b.min.lon)) / step - 0.5).ceil().max(0.0);
                let mut start = None;
                let mut n = from;
                let x = |n: f64| f64::from(b.min.lon) + (n + 0.5) * step;
                let mut run = |a: f64, z: f64, i: usize| {
                    let size = (z - a) * deep;
                    if size > best[i].0 {
                        best[i] = (size, Coord::new(f64::midpoint(a, z) as i32, lat));
                    }
                };
                run(s[0], s[1], 0);
                while x(n) < s[1] {
                    all += share;
                    if is_land(Coord::new(x(n) as i32, lat)) {
                        land += share;
                        start.get_or_insert(x(n));
                    } else if let Some(a) = start.take() {
                        run(a, x(n - 1.0) + 1.0, 1);
                    }
                    n += 1.0;
                }
                if let Some(a) = start {
                    run(a, x(n - 1.0) + 1.0, 1);
                }
            }
        }
        let at = if best[1].0 > 0.0 {
            best[1].1
        } else {
            best[0].1
        };
        (if all > 0.0 { land / all } else { 1.0 }, at)
    }

    /// People of the cells whose middle is inside.
    fn people(&self, cells: &Counted) -> Result<f64> {
        let mut sum = 0.0;
        for block in cells.overview.level(BLOCK) {
            // 13 000 blocks of 60 km from the middle to a corner.
            let c = block.cell.center();
            let lat = (f64::from(c.lat) / geocore::coord::SCALE)
                .to_radians()
                .cos();
            let (dy, dx) = (0.9, 0.9 / lat.max(0.01));
            let far = |v: i32, min: i32, max: i32, d: f64| {
                let d = d * geocore::coord::SCALE;
                f64::from(v) < f64::from(min) - d || f64::from(v) > f64::from(max) + d
            };
            let b = self.bbox;
            if far(c.lat, b.min.lat, b.max.lat, dy) || far(c.lon, b.min.lon, b.max.lon, dx) {
                continue;
            }
            let own = cells.block(block.cell).map_err(anyhow::Error::from)?;
            sum += own
                .iter()
                .filter(|(c, _)| self.has(c.center()))
                .map(|c| c.1)
                .sum::<f64>();
        }
        Ok(sum)
    }
}

fn area(shape: &[Polygon]) -> f64 {
    let of = |p: &Polygon| ring_area(&p.outer) - p.holes.iter().map(|h| ring_area(h)).sum::<f64>();
    shape.iter().map(of).sum()
}

/// The largest shape of a relation in all maps: a map of a part of a country
/// may have only a part of a border. The keys are those of `want`, relations
/// of countries.
fn shapes(
    maps: &Arc<Catalog>,
    want: &BTreeMap<String, Vec<u64>>,
    read: &mut impl FnMut(&str, usize),
) -> Result<BTreeMap<u64, Vec<Polygon>>> {
    let mut out: BTreeMap<u64, (f64, Vec<Polygon>)> = BTreeMap::new();
    for d in maps.all() {
        let Some(f) = &d.features else { continue };
        let index = maps.open_index(&d)?.context("no index of a map")?;
        for id in want.values().flatten() {
            let found = index.find(&f.file, FeatureId::new(SourceKind::Relation, *id));
            for one in found.with_context(|| d.manifest.id.clone())? {
                if let Geometry::Polygons(p) = one.geometry {
                    let size = area(&p);
                    if out.get(id).is_none_or(|o| o.0 < size) {
                        out.insert(*id, (size, p));
                    }
                }
            }
        }
        read(&d.manifest.id, out.len());
    }
    Ok(out.into_iter().map(|(id, o)| (id, o.1)).collect())
}

/// Borders of one country with as few points as a layer may have.
fn thinned(all: Vec<(u64, Vec<Polygon>)>) -> Vec<Border> {
    let sizes = all.iter().map(|(_, s)| area(s)).filter(|a| *a > 0.0);
    // 200 m, but not more than a fraction of the smallest region.
    let least = sizes.fold(f64::INFINITY, f64::min).sqrt() / 40.0;
    let mut metres = least.clamp(10.0, 200.0);
    loop {
        let mut now: Vec<Border> = all
            .iter()
            .map(|(id, s)| Border {
                id: *id,
                area: area(s),
                shape: s.clone(),
            })
            .collect();
        borders::thin(&mut now, metres);
        let points = |b: &Border| -> usize {
            let of = |p: &Polygon| p.outer.len() + p.holes.iter().map(Vec::len).sum::<usize>() + 1;
            b.shape.iter().map(of).sum()
        };
        let sum: usize = now.iter().map(points).sum();
        if sum <= MAX_SUM && now.iter().all(|b| points(b) <= MAX_POINTS) {
            return now;
        }
        metres *= 1.6;
    }
}

/// `want`: relations by country. The state directory is that of a server, for
/// the indexes of its maps.
pub fn make(
    data: &Path,
    state: &Path,
    want: &BTreeMap<String, Vec<u64>>,
    // Borders of regions that no map has as a whole.
    more: BTreeMap<u64, Vec<Polygon>>,
    cells: Option<&Counted>,
    // After every map: its name and how many borders there are by now.
    mut read: impl FnMut(&str, usize),
    mut each: impl FnMut(&str, Vec<Region>) -> Result<()>,
) -> Result<()> {
    let maps = Arc::new(Catalog::new(data, state, false));
    maps.open_all()?;
    let world = maps
        .get(BASE)
        .context("the overview of the world is not installed")?;
    let lands: &Lands = world.lands.as_ref().context("no outlines of countries")?;
    let mut left = want.clone();
    left.values_mut()
        .for_each(|ids| ids.retain(|id| !more.contains_key(id)));
    let mut shapes = shapes(&maps, &left, &mut read)?;
    shapes.extend(more);
    for (country, ids) in want {
        let own: Vec<_> = ids
            .iter()
            .filter_map(|id| Some((*id, shapes.remove(id)?)))
            .collect();
        let next = std::sync::atomic::AtomicUsize::new(0);
        let work = || -> Result<Vec<Found>> {
            let mut out = Vec::new();
            loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some((_, shape)) = own.get(i) else {
                    return Ok(out);
                };
                let inside = Inside::new(shape);
                let (part, at) = inside.land(&|c| lands.at(c).is_some());
                let people = cells.map(|c| inside.people(c)).transpose()?;
                // A coast is known to 1 km here: too rough for a small island.
                let whole = area(shape) / 1e6;
                let small = whole < 100.0 || part < 0.02;
                out.push((i, if small { whole } else { whole * part }, at, people));
            }
        };
        let mut found = std::thread::scope(|s| {
            let all: Vec<_> = (0..6).map(|_| s.spawn(work)).collect();
            let mut out = Vec::new();
            for t in all {
                let part = t
                    .join()
                    .map_err(|_| anyhow::anyhow!("a thread has panicked"))?;
                out.extend(part?);
            }
            anyhow::Ok(out)
        })?;
        found.sort_unstable_by_key(|f| f.0);
        let regions = thinned(own).into_iter().zip(found);
        let regions = regions.map(|(b, (_, land, at, people))| Region {
            id: b.id,
            at,
            land,
            people,
            shape: b.shape,
        });
        each(country, regions.collect())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x: f64, y: f64, size: f64) -> Vec<Coord> {
        [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]
            .map(|(a, b)| Coord::from_degrees(x + a * size, y + b * size))
            .to_vec()
    }

    #[test]
    fn land_of_a_region_with_a_sea() {
        let shape = [Polygon {
            outer: square(10.0, 0.0, 4.0),
            holes: vec![square(13.0, 3.0, 0.5)],
        }];
        let i = Inside::new(&shape);
        assert!(i.has(Coord::from_degrees(11.0, 1.0)));
        assert!(!i.has(Coord::from_degrees(13.2, 3.2)));
        assert!(!i.has(Coord::from_degrees(9.9, 1.0)));
        // The east half is sea.
        let (part, at) = i.land(&|c| c.lon_deg() < 12.0);
        assert!((part - 0.508).abs() < 0.02, "{part}");
        assert!(at.lon_deg() < 12.0 && i.has(at));
        // An island the overview does not know.
        let (part, at) = i.land(&|_| false);
        assert!(part == 0.0 && i.has(at));
    }

    #[test]
    fn small_regions_keep_their_borders() {
        let one = |id, x| {
            let shape = Polygon {
                outer: square(x, 35.9, 0.01),
                holes: Vec::new(),
            };
            (id, vec![shape])
        };
        let all = thinned(vec![one(1, 14.40), one(2, 14.41)]);
        assert!(
            all.iter()
                .all(|b| b.shape.len() == 1 && b.shape[0].outer.len() == 4)
        );
    }
}
