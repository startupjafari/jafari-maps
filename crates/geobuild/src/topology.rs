//! Facts about how objects connect, gathered in one pass over the features
//! before tiles are cut.

use crate::extsort::Sorter;
use crate::rings;
use anyhow::Result;
use geocore::{BBox, Class, Coord, Feature, FeatureId, Geometry, Layer, Polygon, geodesy};
use geoformat::features::FeatureFile;
use rayon::prelude::*;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

fn pack(c: Coord) -> u64 {
    u64::from(c.lon as u32) << 32 | u64::from(c.lat as u32)
}

/// Points where boundaries of land and water areas branch: simplification
/// must keep them, see [`crate::simplify`].
#[derive(Default)]
pub struct Junctions(Vec<u64>);

impl Junctions {
    pub fn contains(&self, c: Coord) -> bool {
        self.0.binary_search(&pack(c)).is_ok()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// A point is a junction if two rings pass it with different neighbours.
    fn from_sorted(sorter: Sorter) -> Result<Self> {
        let mut out = Vec::new();
        let mut last: Option<[u64; 2]> = None;
        for r in sorter.finish()? {
            let key = r?.key;
            if last.is_some_and(|l| l[0] == key[0] && l[1] != key[1]) && out.last() != Some(&key[0])
            {
                out.push(key[0]);
            }
            last = Some(key);
        }
        Ok(Self(out))
    }
}

/// A key for the unordered pair of neighbours.
fn pair(a: u64, b: u64) -> u64 {
    let mix = |v: u64| {
        let v = (v ^ v >> 31).wrapping_mul(0x7fb5_d329_728e_a185);
        v ^ v >> 29
    };
    mix(a).wrapping_add(mix(b))
}

fn ring_edges(p: &Polygon, mut f: impl FnMut(Coord, Coord, Coord)) {
    for r in std::iter::once(&p.outer).chain(&p.holes) {
        let n = r.len();
        for i in 0..n {
            f(r[(i + n - 1) % n], r[i], r[(i + 1) % n]);
        }
    }
}

/// A piece of border between two junctions, once for all units it separates.
pub struct Border {
    pub line: Vec<Coord>,
    /// The most important level (smallest number) and its unit.
    pub level: u8,
    pub id: FeatureId,
}

type Edges = HashMap<(u64, u64), (u8, FeatureId)>;

fn borders(edges: Edges) -> Vec<Border> {
    let mut at: HashMap<u64, Vec<u64>> = HashMap::new();
    let mut keys: Vec<_> = edges.keys().copied().collect();
    keys.sort_unstable();
    for &(a, b) in &keys {
        at.entry(a).or_default().push(b);
        at.entry(b).or_default().push(a);
    }
    let level = |a: u64, b: u64| edges[&(a.min(b), a.max(b))];
    // A chain goes on through a point only if exactly two edges of the same
    // level meet there.
    let through = |p: u64, from: u64| -> Option<u64> {
        match at[&p][..] {
            [x, y] => {
                let next = if x == from { y } else { x };
                (level(p, from).0 == level(p, next).0).then_some(next)
            }
            _ => None,
        }
    };
    let mut used = std::collections::HashSet::with_capacity(keys.len());
    let mut out = Vec::new();
    let mut walk = |a: u64, b: u64| {
        if !used.insert((a.min(b), a.max(b))) {
            return;
        }
        let (lvl, mut id) = level(a, b);
        let (mut line, mut from, mut p) = (vec![a, b], a, b);
        while let Some(next) = through(p, from) {
            if !used.insert((p.min(next), p.max(next))) {
                break;
            }
            id = id.min(level(p, next).1);
            line.push(next);
            (from, p) = (p, next);
        }
        let unpack = |v: u64| Coord::new((v >> 32) as i32, v as u32 as i32);
        out.push(Border {
            line: line.into_iter().map(unpack).collect(),
            level: lvl,
            id,
        });
    };
    let mut starts: Vec<u64> = at.keys().copied().collect();
    starts.sort_unstable();
    for &p in &starts {
        for &q in &at[&p] {
            if through(p, q).is_none() {
                walk(p, q);
            }
        }
    }
    // What is left are closed borders without junctions.
    for (a, b) in keys {
        walk(a, b);
    }
    out
}

/// Total length in metres of each connected river of one name, by way.
pub type Rivers = HashMap<FeatureId, f32>;

struct RiverWay {
    id: FeatureId,
    name: String,
    ends: Vec<Coord>,
    metres: f64,
}

fn rivers(mut ways: Vec<RiverWay>) -> Rivers {
    ways.sort_by_key(|w| w.id);
    let mut root: Vec<usize> = (0..ways.len()).collect();
    fn find(root: &mut [usize], mut i: usize) -> usize {
        while root[i] != i {
            root[i] = root[root[i]];
            i = root[i];
        }
        i
    }
    let mut seen: HashMap<(Coord, &str), usize> = HashMap::new();
    for (i, w) in ways.iter().enumerate() {
        for &c in &w.ends {
            if let Some(&j) = seen.get(&(c, w.name.as_str())) {
                let (a, b) = (find(&mut root, i), find(&mut root, j));
                root[a.max(b)] = a.min(b);
            }
            seen.insert((c, &w.name), i);
        }
    }
    let mut total = vec![0.0; ways.len()];
    for (i, w) in ways.iter().enumerate() {
        total[find(&mut root, i)] += w.metres;
    }
    (0..ways.len())
        .map(|i| (ways[i].id, total[find(&mut root, i)] as f32))
        .collect()
}

/// Everything the tile builder needs to know in advance.
pub struct Survey {
    pub junctions: Junctions,
    pub borders: Vec<Border>,
    pub rivers: Rivers,
    /// Box of the country borders, or of all features if there are none.
    pub bbox: BBox,
    /// Countries and large waters of the main source. Objects of the overview
    /// source that lie inside are duplicates.
    pub covered: Vec<Covered>,
    /// English names of the countries whose borders are complete.
    pub countries: Vec<String>,
}

/// A polygon of the main source that replaces overview data.
pub struct Covered {
    pub polygon: Polygon,
    pub label: Coord,
    /// Square metres.
    pub area: f64,
    /// A water, not a country.
    pub water: bool,
}

/// Where the data of a file are, gathered by blocks.
#[derive(Default)]
pub(crate) struct Extent {
    /// Middle of a block and how many features it has: they are near one
    /// another.
    blocks: Vec<(Coord, usize)>,
    all: Option<BBox>,
    country: Option<BBox>,
}

impl Extent {
    pub fn add(&mut self, block: &[Feature]) {
        let mut own = BBox::EMPTY;
        for f in block {
            let b = f.geometry.bbox();
            own.union(&b);
            if f.class == Class::COUNTRY_BORDER {
                self.country.get_or_insert(BBox::EMPTY).union(&b);
            }
        }
        if !own.is_empty() {
            self.all.get_or_insert(BBox::EMPTY).union(&own);
            self.blocks.push((own.center(), block.len()));
        }
    }

    pub fn merge(&mut self, o: Self) {
        self.blocks.extend(o.blocks);
        for (a, b) in [(&mut self.all, o.all), (&mut self.country, o.country)] {
            if let Some(b) = b {
                a.get_or_insert(BBox::EMPTY).union(&b);
            }
        }
    }

    /// The box of the countries, if nearly all data are in it: the only
    /// borders that an extract has in full may be those of an exclave.
    /// Otherwise of everything.
    pub fn bbox(&self) -> BBox {
        let all = self.all.unwrap_or(BBox::EMPTY);
        let Some(country) = self.country else {
            return all;
        };
        let count = |inside: &dyn Fn(Coord) -> bool| -> usize {
            let here = self.blocks.iter().filter(|b| inside(b.0));
            here.map(|b| b.1).sum()
        };
        let share = |n: usize| n * 100 >= count(&|_| true) * 95;
        if share(count(&|c| country.contains(c))) {
            country
        } else {
            all
        }
    }
}

/// Waters larger than this, in square metres, hide the overview ones.
const LARGE_WATER: f64 = 20e6;

pub fn survey(file: &FeatureFile, tmp: &Path) -> Result<Survey> {
    let sorter = Sorter::new(tmp, 48 << 20)?;
    let edges = Mutex::new(Edges::new());
    let river_ways = Mutex::new(Vec::new());
    let extent = Mutex::new(Extent::default());
    let covered = Mutex::new(Vec::new());
    let countries = Mutex::new(Vec::new());
    (0..file.block_count()?).into_par_iter().try_for_each(|i| {
        let block = file.block(i)?;
        extent.lock().expect("no panics").add(&block);
        sorter.with(|w| {
            for f in &block {
                if f.class == Class::COUNTRY_BORDER
                    && let Some(name) = f.attrs.name("en")
                {
                    countries.lock().expect("no panics").push(name.to_owned());
                }
                let Geometry::Polygons(polys) = &f.geometry else {
                    continue;
                };
                if matches!(f.class.layer(), Some(Layer::Land | Layer::Water)) {
                    for p in polys {
                        ring_edges(p, |a, c, b| {
                            w.push([pack(c), pair(pack(a), pack(b))], &[]);
                        });
                    }
                }
            }
        })?;
        for f in block {
            collect(f, &edges, &river_ways, &covered);
        }
        anyhow::Ok(())
    })?;
    Ok(Survey {
        junctions: Junctions::from_sorted(sorter)?,
        borders: borders(edges.into_inner().expect("no panics")),
        rivers: rivers(river_ways.into_inner().expect("no panics")),
        bbox: extent.into_inner().expect("no panics").bbox(),
        covered: covered.into_inner().expect("no panics"),
        countries: countries.into_inner().expect("no panics"),
    })
}

fn collect(
    f: Feature,
    edges: &Mutex<Edges>,
    rivers: &Mutex<Vec<RiverWay>>,
    covered: &Mutex<Vec<Covered>>,
) {
    let cover = |polygon: Polygon, water: bool| {
        let area = geodesy::ring_area(&polygon.outer);
        if water && area < LARGE_WATER {
            return;
        }
        if let Some(label) = rings::label_point(std::slice::from_ref(&polygon)) {
            covered.lock().expect("no panics").push(Covered {
                polygon,
                label,
                area,
                water,
            });
        }
    };
    match f.geometry {
        Geometry::Lines(lines) if f.class == Class::RIVER => {
            let ends = lines
                .iter()
                .flat_map(|l| [l.first(), l.last()])
                .flatten()
                .copied()
                .collect();
            let metres = lines
                .iter()
                .flat_map(|l| l.windows(2))
                .map(|w| geodesy::haversine(w[0], w[1]))
                .sum();
            rivers.lock().expect("no panics").push(RiverWay {
                id: f.id,
                name: f.attrs.get("name").unwrap_or_default().to_lowercase(),
                ends,
                metres,
            });
        }
        // A border with a way missing.
        Geometry::Lines(lines) if f.class == Class::COUNTRY_BORDER => {
            let mut map = edges.lock().expect("no panics");
            for e in lines.iter().flat_map(|l| l.windows(2)) {
                let (a, b) = (pack(e[0]), pack(e[1]));
                if a != b {
                    map.insert((a.min(b), a.max(b)), (2, f.id));
                }
            }
        }
        Geometry::Polygons(polys) if f.class.layer() == Some(Layer::Boundary) => {
            let level = f.attrs.get("admin_level").and_then(|l| l.parse().ok());
            if let Some(level) = level.filter(|l| *l <= 6) {
                let mut map = edges.lock().expect("no panics");
                for p in &polys {
                    ring_edges(p, |_, a, b| {
                        let (a, b) = (pack(a), pack(b));
                        let e = map.entry((a.min(b), a.max(b))).or_insert((level, f.id));
                        *e = (level, f.id).min(*e);
                    });
                }
            }
            if f.class == Class::COUNTRY_BORDER {
                polys.into_iter().for_each(|p| cover(p, false));
            }
        }
        Geometry::Polygons(polys) if f.class.layer() == Some(Layer::Water) => {
            polys.into_iter().for_each(|p| cover(p, true));
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geocore::SourceKind;

    fn c(x: i32, y: i32) -> Coord {
        Coord::new(x, y)
    }
    fn id(i: u64) -> FeatureId {
        FeatureId::new(SourceKind::Relation, i)
    }

    #[test]
    fn junctions_are_where_rings_part() {
        let left = [c(0, 0), c(5, 0), c(5, 5), c(5, 10), c(0, 10)];
        let right = [c(5, 0), c(10, 0), c(10, 10), c(5, 10), c(5, 5)];
        let dir = tempfile::tempdir().unwrap();
        let s = Sorter::new(dir.path(), 100).unwrap();
        s.with(|w| {
            for r in [left, right] {
                let p = Polygon {
                    outer: r.to_vec(),
                    holes: vec![],
                };
                ring_edges(&p, |a, v, b| w.push([pack(v), pair(pack(a), pack(b))], &[]));
            }
        })
        .unwrap();
        let j = Junctions::from_sorted(s).unwrap();
        assert_eq!(j.len(), 2);
        assert!(j.contains(c(5, 0)) && j.contains(c(5, 10)) && !j.contains(c(5, 5)));
    }

    #[test]
    fn common_borders_are_drawn_once_with_the_higher_level() {
        let mut e = Edges::new();
        let mut add = |ring: &[Coord], level: u8, i: u64| {
            for k in 0..ring.len() {
                let (a, b) = (pack(ring[k]), pack(ring[(k + 1) % ring.len()]));
                let v = e.entry((a.min(b), a.max(b))).or_insert((level, id(i)));
                *v = (level, id(i)).min(*v);
            }
        };
        let (a, b, x, y, m) = (c(0, 0), c(0, 10), c(10, 0), c(10, 10), c(5, 0));
        let n = c(5, 10);
        add(&[a, m, x, y, n, b], 2, 1);
        add(&[a, m, n, b], 4, 2);
        add(&[m, x, y, n], 4, 3);
        let mut got: Vec<_> = borders(e).iter().map(|b| (b.level, b.line.len())).collect();
        got.sort_unstable();
        assert_eq!(got, [(2, 4), (2, 4), (4, 2)]);
    }

    #[test]
    fn river_length_adds_up_along_the_name() {
        let w = |i, name: &str, a, b| RiverWay {
            id: id(i),
            name: name.into(),
            ends: vec![a, b],
            metres: 100.0,
        };
        let r = rivers(vec![
            w(1, "іле", c(0, 0), c(1, 0)),
            w(3, "іле", c(2, 0), c(3, 0)),
            w(2, "іле", c(1, 0), c(2, 0)),
            w(4, "шарын", c(2, 0), c(2, 5)),
        ]);
        assert_eq!((r[&id(1)], r[&id(4)]), (300.0, 100.0));
    }
}
