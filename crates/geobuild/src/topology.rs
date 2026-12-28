//! Facts about how objects connect, gathered in one pass over the features
//! before tiles are cut.

use crate::extsort::{Sorter, Writer};
use crate::rings;
use anyhow::{Context, Result};
use geocore::{BBox, Class, Coord, Feature, FeatureId, Geometry, Layer, Polygon, geodesy};
use geoformat::features::FeatureFile;
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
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

    pub fn of(points: Vec<Coord>) -> Self {
        let mut all: Vec<u64> = points.into_iter().map(pack).collect();
        all.sort_unstable();
        all.dedup();
        Self(all)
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

/// An edge that only closes a surface cut at the 180th meridian or at a pole:
/// there is no border.
fn is_seam(a: Coord, b: Coord) -> bool {
    // Points of such a cut may be off by a centimetre.
    let at = |v: i32, w: i32, edge: i32| {
        (v < 0) == (w < 0) && v.abs().min(w.abs()) >= edge - rings::NEAR_EDGE
    };
    at(a.lon, b.lon, rings::EDGE) || at(a.lat, b.lat, rings::EDGE / 2)
}

/// A piece of border between two junctions, once for all units it separates.
pub struct Border {
    pub line: Vec<Coord>,
    /// The most important level (smallest number) and its unit.
    pub level: u8,
    pub id: FeatureId,
}

struct Edge {
    a: u64,
    b: u64,
    level: u8,
    id: FeatureId,
}

/// Edges of administrative borders, each once. A large country has tens of
/// millions, so they are flat lists and not maps.
struct Edges {
    /// By `a`, then `b`; `a < b`.
    list: Vec<Edge>,
    /// Places in `list`, by `b`.
    by_b: Vec<u32>,
}

impl Edges {
    fn put(w: &mut Writer, a: u64, b: u64, level: u8, id: FeatureId) {
        // Equal keys come out ordered by content: the highest level first.
        let mut data = [level; 9];
        data[1..].copy_from_slice(&id.0.to_be_bytes());
        w.push([a.min(b), a.max(b)], &data);
    }

    fn from_sorted(sorter: Sorter) -> Result<Self> {
        let mut list: Vec<Edge> = Vec::new();
        for r in sorter.finish()? {
            let r = r?;
            let [a, b] = r.key;
            if list.last().is_some_and(|e| (e.a, e.b) == (a, b)) {
                continue;
            }
            let id = r.data[1..].try_into().context("a temporary record")?;
            list.push(Edge {
                a,
                b,
                level: r.data[0],
                id: FeatureId(u64::from_be_bytes(id)),
            });
        }
        list.shrink_to_fit();
        let mut by_b: Vec<u32> = (0..u32::try_from(list.len())?).collect();
        by_b.sort_unstable_by_key(|&i| (list[i as usize].b, i));
        Ok(Self { list, by_b })
    }

    /// Edges that end in a point.
    fn at(&self, p: u64) -> impl Iterator<Item = usize> + '_ {
        let from = self.list.partition_point(|e| e.a < p);
        let starts = (from..self.list.len()).take_while(move |&i| self.list[i].a == p);
        let from = self.by_b.partition_point(|&i| self.list[i as usize].b < p);
        let ends = self.by_b[from..].iter().map(|&i| i as usize);
        starts.chain(ends.take_while(move |&i| self.list[i].b == p))
    }

    /// The edge on which a chain goes on through a point: only if exactly two
    /// edges of the same level meet there.
    fn through(&self, p: u64, from: usize) -> Option<usize> {
        let mut here = self.at(p);
        let (Some(x), Some(y), None) = (here.next(), here.next(), here.next()) else {
            return None;
        };
        let next = if x == from { y } else { x };
        (self.list[from].level == self.list[next].level).then_some(next)
    }
}

fn borders(edges: &Edges) -> Vec<Border> {
    let mut used = vec![false; edges.list.len()];
    let mut out = Vec::new();
    let mut walk = |first: usize, start: u64| {
        if std::mem::replace(&mut used[first], true) {
            return;
        }
        let other = |e: usize, p: u64| {
            let e = &edges.list[e];
            if e.a == p { e.b } else { e.a }
        };
        let Edge { level, mut id, .. } = edges.list[first];
        let (mut edge, mut p) = (first, other(first, start));
        let mut line = vec![start, p];
        while let Some(next) = edges.through(p, edge) {
            if std::mem::replace(&mut used[next], true) {
                break;
            }
            id = id.min(edges.list[next].id);
            (edge, p) = (next, other(next, p));
            line.push(p);
        }
        let unpack = |v: u64| Coord::new((v >> 32) as i32, v as u32 as i32);
        out.push(Border {
            line: line.into_iter().map(unpack).collect(),
            level,
            id,
        });
    };
    // Chains begin where they cannot go on.
    for (i, e) in edges.list.iter().enumerate() {
        for p in [e.a, e.b] {
            if edges.through(p, i).is_none() {
                walk(i, p);
            }
        }
    }
    // What is left are closed borders without junctions.
    for (i, e) in edges.list.iter().enumerate() {
        walk(i, e.a);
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
    /// Wikidata ids of the settlements of the main source.
    pub settlements: HashSet<String>,
}

impl Survey {
    /// Enough to cut the high zooms of some objects.
    pub(crate) fn with_junctions(junctions: Junctions) -> Self {
        Self {
            junctions,
            borders: Vec::new(),
            rivers: Rivers::new(),
            bbox: BBox::EMPTY,
            covered: Vec::new(),
            countries: Vec::new(),
            settlements: HashSet::new(),
        }
    }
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
            // Lines are what an extract has of a border that is not whole: they
            // run along the south of Canada and say nothing of its north.
            if f.class == Class::COUNTRY_BORDER && matches!(f.geometry, Geometry::Polygons(_)) {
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
    let edges = Sorter::new(tmp, 24 << 20)?;
    let river_ways = Mutex::new(Vec::new());
    let extent = Mutex::new(Extent::default());
    let covered = Mutex::new(Vec::new());
    let countries = Mutex::new(Vec::new());
    let settlements = Mutex::new(HashSet::new());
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
                if matches!(f.class, Class::CITY | Class::TOWN | Class::VILLAGE)
                    && let Some(id) = f.attrs.get("wikidata")
                {
                    let mut all = settlements.lock().expect("no panics");
                    all.insert(id.to_owned());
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
            collect(f, &edges, &river_ways, &covered)?;
        }
        anyhow::Ok(())
    })?;
    Ok(Survey {
        junctions: Junctions::from_sorted(sorter)?,
        borders: borders(&Edges::from_sorted(edges)?),
        rivers: rivers(river_ways.into_inner().expect("no panics")),
        bbox: extent.into_inner().expect("no panics").bbox(),
        covered: covered.into_inner().expect("no panics"),
        countries: countries.into_inner().expect("no panics"),
        settlements: settlements.into_inner().expect("no panics"),
    })
}

fn collect(
    f: Feature,
    edges: &Sorter,
    rivers: &Mutex<Vec<RiverWay>>,
    covered: &Mutex<Vec<Covered>>,
) -> Result<()> {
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
    let open_border = is_open_border(&f);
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
        // A border with a way missing. Those of the overview are lines too,
        // but they know their sides and are drawn as they are.
        Geometry::Lines(lines) if open_border => {
            edges.with(|w| {
                for e in lines.iter().flat_map(|l| l.windows(2)) {
                    let (a, b) = (pack(e[0]), pack(e[1]));
                    if a != b && !is_seam(e[0], e[1]) {
                        Edges::put(w, a, b, 2, f.id);
                    }
                }
            })?;
        }
        Geometry::Polygons(polys) if f.class.layer() == Some(Layer::Boundary) => {
            let level = f.attrs.get("admin_level").and_then(|l| l.parse().ok());
            if let Some(level) = level.filter(|l| *l <= 6) {
                edges.with(|w| {
                    for p in &polys {
                        ring_edges(p, |_, a, b| {
                            if !is_seam(a, b) {
                                Edges::put(w, pack(a), pack(b), level, f.id);
                            }
                        });
                    }
                })?;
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
    Ok(())
}

/// A border of a country whose data have only a part of it, as lines.
pub(crate) fn is_open_border(f: &Feature) -> bool {
    f.class == Class::COUNTRY_BORDER
        && matches!(f.geometry, Geometry::Lines(_))
        && f.attrs.get(geoformat::tile::keys::LEFT).is_none()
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
    fn the_edge_of_the_world_is_no_border() {
        let e = rings::EDGE;
        assert!(is_seam(c(-e, 5), c(1 - e, 900)) && is_seam(c(e, 5), c(e, 9)));
        assert!(is_seam(c(5, -e / 2), c(900, -e / 2)));
        assert!(!is_seam(c(-e, 5), c(500 - e, 900)) && !is_seam(c(-e, 5), c(e, 5)));
    }

    /// Settlements of the south must not hide the north of a country whose
    /// border is there in part.
    #[test]
    fn only_a_whole_border_says_how_far_the_data_go() {
        let at = Coord::from_degrees;
        let feature = |class, geometry| Feature {
            id: FeatureId::new(SourceKind::Way, 1),
            class,
            geometry,
            attrs: geocore::Attrs::default(),
        };
        let south = [
            at(-120.0, 49.0),
            at(-100.0, 49.0),
            at(-100.0, 53.0),
            at(-120.0, 53.0),
        ];
        let towns = vec![feature(Class::CITY, Geometry::Points(vec![at(-114.0, 51.0)])); 99];
        let north = [feature(
            Class::TOWN,
            Geometry::Points(vec![at(-114.0, 62.0)]),
        )];
        let part = Geometry::Lines(vec![south.to_vec()]);
        let whole = Geometry::Polygons(vec![Polygon {
            outer: south.to_vec(),
            holes: vec![],
        }]);
        for (border, top) in [(part, 62.0), (whole, 53.0)] {
            let mut e = Extent::default();
            for block in [
                &towns[..],
                &north,
                &[feature(Class::COUNTRY_BORDER, border)],
            ] {
                e.add(block);
            }
            assert_eq!(e.bbox().max.lat, at(0.0, top).lat);
        }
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
        let dir = tempfile::tempdir().unwrap();
        let e = Sorter::new(dir.path(), 100).unwrap();
        let add = |ring: &[Coord], level: u8, i: u64| {
            e.with(|w| {
                for k in 0..ring.len() {
                    let (a, b) = (pack(ring[k]), pack(ring[(k + 1) % ring.len()]));
                    Edges::put(w, a, b, level, id(i));
                }
            })
            .unwrap();
        };
        let (a, b, x, y, m) = (c(0, 0), c(0, 10), c(10, 0), c(10, 10), c(5, 0));
        let n = c(5, 10);
        add(&[a, m, x, y, n, b], 2, 1);
        add(&[a, m, n, b], 4, 2);
        add(&[m, x, y, n], 4, 3);
        // An island: a border without a beginning.
        add(&[c(50, 0), c(55, 0), c(55, 5)], 2, 4);
        let e = Edges::from_sorted(e).unwrap();
        let mut got: Vec<_> = borders(&e)
            .iter()
            .map(|b| (b.level, b.line.len()))
            .collect();
        got.sort_unstable();
        assert_eq!(got, [(2, 4), (2, 4), (2, 4), (4, 2)]);
    }

    #[test]
    fn surfaces_cut_at_the_edge_of_the_world_have_no_border_there() {
        const E: i32 = 1_800_000_000;
        let ring = vec![c(E - 10, 0), c(E, 0), c(E, 5), c(E, 20), c(E - 10, 20)];
        let polar = vec![c(0, -E / 2), c(50, -E / 2), c(50, 0), c(0, 0)];
        let area = |class, outer: &Vec<Coord>, level: &str| Feature {
            id: id(1),
            class,
            geometry: Geometry::Polygons(vec![Polygon {
                outer: outer.clone(),
                holes: vec![],
            }]),
            attrs: [("admin_level".to_owned(), level.to_owned())]
                .into_iter()
                .collect(),
        };
        let lines = |ring: &Vec<Coord>| Feature {
            geometry: Geometry::Lines(vec![ring.clone()]),
            ..area(Class::COUNTRY_BORDER, ring, "2")
        };
        for (f, edges) in [
            (area(Class::COUNTRY_BORDER, &ring, "2"), 3),
            (area(Class::REGION_BORDER, &ring, "4"), 3),
            (area(Class::COUNTRY_BORDER, &polar, "2"), 3),
            (lines(&ring), 2),
            (lines(&polar), 2),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let s = Sorter::new(dir.path(), 100).unwrap();
            let shape = f.geometry.clone();
            collect(f, &s, &Mutex::default(), &Mutex::default()).unwrap();
            let e = Edges::from_sorted(s).unwrap();
            assert_eq!(e.list.len(), edges, "{shape:?}");
        }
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
