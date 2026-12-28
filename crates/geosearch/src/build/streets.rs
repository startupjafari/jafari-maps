//! One street is dozens of road objects. They are joined by name and
//! nearness inside a settlement, then houses are attached to streets.

use super::read::{Lines, Road, Source};
use super::*;
use rayon::prelude::*;
use std::ops::Range;

/// The geometry of a merged street, by document.
pub struct Street {
    pub doc: u32,
    /// In [`Streets::parts`].
    parts: Range<usize>,
    /// In [`Streets::points`].
    points: Range<usize>,
}

#[derive(Default)]
pub struct Streets {
    pub list: Vec<Street>,
    pub of_doc: HashMap<u32, u32>,
    /// Lines of the pieces in [`Source::lines`], street after street.
    parts: Vec<u64>,
    /// Points for distance tests, thinned.
    points: Vec<Coord>,
}

impl Streets {
    pub fn forget_points(&mut self) {
        self.points = Vec::new();
        self.of_doc = HashMap::new();
    }

    pub fn lines<'a>(&'a self, s: &Street, all: &'a Lines) -> impl Iterator<Item = Vec<Coord>> {
        self.parts[s.parts.clone()].iter().map(|at| all.get(*at))
    }
}

/// What a road is joined by.
struct Joint {
    area: u32,
    names: u32,
    limit: f64,
}

/// Gap between pieces that are still one street, metres.
const STREET_GAP: f64 = 700.0;
const ROAD_GAP: f64 = 20_000.0;
const WATER_GAP: f64 = 15_000.0;

/// How far from a house its street or village may be, metres.
pub const FARTHEST: f64 = 4_000.0;

pub fn metres(a: Coord, b: Coord) -> f64 {
    let k = a.lat_deg().to_radians().cos();
    let dx = (f64::from(a.lon) - f64::from(b.lon)) * k;
    let dy = f64::from(a.lat) - f64::from(b.lat);
    dx.hypot(dy) * METRES
}

/// Distance between boxes, metres; zero when they touch.
pub fn gap(a: &BBox, b: &BBox) -> f64 {
    let axis = |al: i32, ah: i32, bl: i32, bh: i32| {
        (i64::from(bl) - i64::from(ah))
            .max(i64::from(al) - i64::from(bh))
            .max(0) as f64
    };
    let k = a.min.lat_deg().to_radians().cos();
    let dx = axis(a.min.lon, a.max.lon, b.min.lon, b.max.lon) * k;
    let dy = axis(a.min.lat, a.max.lat, b.min.lat, b.max.lat);
    dx.hypot(dy) * METRES
}

struct Union(Vec<u32>);

impl Union {
    fn root(&mut self, mut i: u32) -> u32 {
        while self.0[i as usize] != i {
            self.0[i as usize] = self.0[self.0[i as usize] as usize];
            i = self.0[i as usize];
        }
        i
    }
    fn join(&mut self, a: u32, b: u32) {
        let (a, b) = (self.root(a), self.root(b));
        self.0[a.max(b) as usize] = a.min(b);
    }
}

/// Joins members of one group whose boxes are closer than `limit`.
fn join_near(roads: &[Road], group: &mut [u32], limit: f64, u: &mut Union) {
    group.sort_unstable_by_key(|&i| (roads[i as usize].bbox.min.lon, i));
    let mut open: Vec<u32> = Vec::new();
    for &i in group.iter() {
        let b = &roads[i as usize].bbox;
        let k = b.min.lat_deg().to_radians().cos().max(0.05);
        let reach = (limit / METRES / k) as i64;
        open.retain(|&o| i64::from(roads[o as usize].bbox.max.lon) + reach >= i64::from(b.min.lon));
        for &o in &open {
            if gap(&roads[o as usize].bbox, b) <= limit {
                u.join(o, i);
            }
        }
        open.push(i);
    }
}

/// Merges roads: pieces with a common `(area, name)` and small gaps. `names`:
/// numbers of the names by [`Joint::names`].
fn cluster(roads: &[Road], keys: &[Joint], names: &[Vec<u32>]) -> Vec<Vec<u32>> {
    let mut u = Union((0..roads.len() as u32).collect());
    let mut groups: Vec<(u32, u32, u32)> = Vec::new();
    for (k, i) in keys.iter().zip(0..) {
        groups.extend(names[k.names as usize].iter().map(|n| (k.area, *n, i)));
    }
    groups.par_sort_unstable();
    for g in groups.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)) {
        let limit = keys[g[0].2 as usize].limit;
        let mut g: Vec<u32> = g.iter().map(|g| g.2).collect();
        join_near(roads, &mut g, limit, &mut u);
    }
    drop(groups);
    let mut out: Vec<(u32, u32)> = (keys.iter().zip(0..))
        .filter(|(k, _)| !names[k.names as usize].is_empty())
        .map(|(_, i)| (u.root(i), i))
        .collect();
    out.par_sort_unstable();
    out.chunk_by(|a, b| a.0 == b.0)
        .map(|g| g.iter().map(|g| g.1).collect())
        .collect()
}

/// For every list of names the numbers of different `key`s of its names.
fn numbered(lists: &[Vec<String>]) -> Vec<Vec<u32>> {
    let mut known: HashMap<&str, u32> = HashMap::new();
    lists
        .iter()
        .map(|l| {
            let mut out: Vec<u32> = Vec::with_capacity(l.len());
            for k in l {
                let n = known.len() as u32;
                out.push(*known.entry(k).or_insert(n));
            }
            out.sort_unstable();
            out.dedup();
            out
        })
        .collect()
}

fn road_rank(c: Class) -> f64 {
    match c {
        Class::MOTORWAY | Class::TRUNK | Class::PRIMARY => 0.12,
        Class::SECONDARY => 0.1,
        Class::TERTIARY | Class::PEDESTRIAN => 0.09,
        Class::RESIDENTIAL_ROAD | Class::LIVING_STREET | Class::UNCLASSIFIED => 0.05,
        _ => 0.0,
    }
}

impl Builder {
    pub(super) fn add_streets(&mut self, src: &mut Source) -> Streets {
        let roads = std::mem::take(&mut src.roads);
        let src = &*src;
        let mut out = Streets::default();
        let analyzed: Vec<(Vec<String>, u32)> = (src.names.par_iter())
            .map(|l| {
                let list: Vec<_> = own(l).map(|n| text::analyze(n.1)).collect();
                (
                    list.iter().map(text::Name::identity).collect(),
                    list.iter().fold(0, |k, n| k | n.kinds),
                )
            })
            .collect();
        let (identities, kinds): (Vec<_>, Vec<u32>) = analyzed.into_iter().unzip();
        let keys: Vec<Joint> = roads
            .par_iter()
            .map(|r| {
                let line = src.lines.get(r.line);
                let highway = kinds[r.names as usize] & Kind::STREETS == Kind::Highway.bit()
                    && matches!(r.class, Class::MOTORWAY | Class::TRUNK | Class::PRIMARY);
                // A highway crosses many villages and stays one road.
                let (area, limit) = if highway {
                    (NONE - 1, ROAD_GAP)
                } else {
                    (self.locate(line[line.len() / 2]).0, STREET_GAP)
                };
                let names = r.names;
                Joint { area, names, limit }
            })
            .collect();
        for group in cluster(&roads, &keys, &numbered(&identities)) {
            let doc = self.add_line(src, &roads, &group, true);
            self.index_content(doc);
            let (parts, points) = (out.parts.len(), out.points.len());
            for i in group {
                let at = roads[i as usize].line;
                out.parts.push(at);
                out.points.extend(thin(&src.lines.get(at)));
            }
            out.of_doc.insert(doc, out.list.len() as u32);
            out.list.push(Street {
                doc,
                points: points..out.points.len(),
                parts: parts..out.parts.len(),
            });
        }
        drop((keys, identities));
        self.stats.streets = out.list.len() as u64;
        self.add_refs(src, &roads);
        drop(roads);

        let water = &src.waterways;
        let contents: Vec<Vec<String>> = (src.names.par_iter())
            .map(|l| own(l).map(|n| text::analyze(n.1).content()).collect())
            .collect();
        let keys: Vec<_> = water
            .iter()
            .map(|r| Joint {
                area: 0,
                names: r.names,
                limit: if r.class == Class::RIVER {
                    WATER_GAP
                } else {
                    WATER_GAP / 5.0
                },
            })
            .collect();
        for group in cluster(water, &keys, &numbered(&contents)) {
            self.add_line(src, water, &group, false);
            self.stats.objects += 1;
        }
        out
    }

    /// One document for a group of road or river pieces.
    fn add_line(&mut self, src: &Source, all: &[Road], group: &[u32], street: bool) -> u32 {
        let parts: Vec<&Road> = group.iter().map(|&i| &all[i as usize]).collect();
        let lines: Vec<Vec<Coord>> = parts.iter().map(|r| src.lines.get(r.line)).collect();
        let length: f64 = parts.iter().map(|r| r.length).sum();
        // Names by the length they are signed on.
        let mut names: HashMap<(u8, &str), f64> = HashMap::new();
        for r in &parts {
            for (k, n) in src.names[r.names as usize].iter() {
                *names.entry((k, n)).or_default() += r.length + 1.0;
            }
        }
        let mut names: Vec<_> = names.into_iter().collect();
        names.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        let mut merged = Names::new();
        merge_names(
            &mut merged,
            names
                .into_iter()
                .map(|((k, n), _)| (k, n.to_owned()))
                .collect(),
        );
        // The point of the line closest to its centre of mass.
        let (mut x, mut y, mut w) = (0.0, 0.0, 0.0);
        for (r, line) in parts.iter().zip(&lines) {
            let c = line[line.len() / 2];
            x += f64::from(c.lon) * (r.length + 1.0);
            y += f64::from(c.lat) * (r.length + 1.0);
            w += r.length + 1.0;
        }
        let centre = Coord::new((x / w) as i32, (y / w) as i32);
        let (at, main) = parts
            .iter()
            .zip(&lines)
            .flat_map(|(r, line)| line.iter().map(move |c| (*c, *r)))
            .min_by(|a, b| metres(a.0, centre).total_cmp(&metres(b.0, centre)))
            .unwrap_or((centre, parts[0]));
        let (town, zone) = self.locate(at);
        // A long street crosses districts: then none is its own.
        let one_zone = zone != NONE
            && lines.iter().all(|line| {
                let ends = [line[0], line[line.len() - 1]];
                ends.iter().all(|c| self.locate(*c).1 == zone)
            });
        let zone = if one_zone { zone } else { NONE };
        let mut bbox = BBox::EMPTY;
        parts.iter().for_each(|r| bbox.union(&r.bbox));
        let km = length / 1000.0;
        let rank = if street {
            let town_rank = if town == NONE {
                0.1
            } else {
                f64::from(self.doc(town).rank)
            };
            let class = parts.iter().map(|r| road_rank(r.class)).fold(0.0, f64::max);
            0.25 * town_rank + class + (km * 0.01).min(0.1)
        } else {
            0.05 + 0.08 * (km + 1.0).log10()
        };
        self.push(Draft {
            id: main.id,
            class: main.class,
            at,
            bbox: Some(bbox),
            names: merged.into(),
            rank: rank as f32,
            parent: if street {
                town
            } else {
                region_of(&self.around(at))
            },
            zone,
            house: None,
            categories: Box::default(),
            kinds: 0,
        })
    }

    /// Road numbers: one document for the whole road "A-2".
    fn add_refs(&mut self, src: &Source, roads: &[Road]) {
        let mut by_ref: HashMap<String, Vec<u32>> = HashMap::new();
        for (i, r) in roads.iter().enumerate() {
            for n in r.refs.iter().flat_map(|r| r.split([';', ','])) {
                let n = n.trim();
                if !n.is_empty() && n.len() <= 20 {
                    by_ref.entry(n.to_uppercase()).or_default().push(i as u32);
                }
            }
        }
        let mut by_ref: Vec<_> = by_ref.into_iter().collect();
        by_ref.sort();
        for (name, group) in by_ref {
            let i = self.add_line(src, roads, &group, false);
            let around = self.around(self.doc(i).at);
            let country = around.iter().find(|a| a.0 == 2).map_or(NONE, |a| a.1);
            let d = &mut self.docs[i as usize];
            d.names = vec![(NAME, name)].into();
            d.zone = NONE;
            d.parent = country;
            self.stats.streets += 1;
        }
    }

    /// The street document of every address, or [`NONE`].
    pub(super) fn match_houses(&mut self, src: &Source, streets: &Streets) -> Vec<u32> {
        let analyzed: Vec<(String, u32)> = src
            .strings
            .par_iter()
            .map(|s| {
                let n = text::analyze(s);
                (n.content(), n.kinds)
            })
            .collect();
        let this = &*self;
        let mut out: Vec<u32> = src
            .addresses()
            .par_iter()
            .map(|a| {
                let town = this.locate(a.at()).0;
                let (content, kinds) = &analyzed[a.street as usize];
                this.pick(content, *kinds, a.at(), town, Some(streets))
            })
            .collect();
        // Streets that exist only as addresses still can be found.
        let mut lost: HashMap<(u32, &str, bool), Vec<u32>> = HashMap::new();
        for (i, a) in src.addresses().iter().enumerate() {
            if out[i] == NONE {
                let (content, _) = &analyzed[a.street as usize];
                lost.entry((self.locate(a.at()).0, content, a.place()))
                    .or_default()
                    .push(i as u32);
            }
        }
        let mut lost: Vec<_> = lost.into_iter().collect();
        lost.sort_unstable();
        for ((town, content, place), houses) in lost {
            if content.is_empty() {
                continue;
            }
            let at = |i: u32| src.addresses()[i as usize].at();
            let n = houses.len() as i64;
            let mean = Coord::new(
                (houses.iter().map(|&i| i64::from(at(i).lon)).sum::<i64>() / n) as i32,
                (houses.iter().map(|&i| i64::from(at(i).lat)).sum::<i64>() / n) as i32,
            );
            let Some(&main) = houses
                .iter()
                .min_by(|&&a, &&b| metres(at(a), mean).total_cmp(&metres(at(b), mean)))
            else {
                continue;
            };
            let a = &src.addresses()[main as usize];
            let kinds = analyzed[a.street as usize].1;
            let place = place || kinds & Kind::Microdistrict.bit() != 0;
            let town_rank = if town == NONE {
                0.0
            } else {
                self.doc(town).rank
            };
            let zone = self.locate(a.at()).1;
            let doc = self.push(Draft {
                id: a.id,
                class: if place {
                    Class::NEIGHBOURHOOD
                } else {
                    Class::RESIDENTIAL_ROAD
                },
                at: a.at(),
                bbox: Some(BBox::of(houses.iter().map(|&i| at(i)))),
                names: vec![(NAME, src.strings[a.street as usize].clone())].into(),
                rank: 0.25 * town_rank + 0.03,
                parent: town,
                zone,
                house: None,
                categories: Box::default(),
                kinds: 0,
            });
            self.index_content(doc);
            self.stats.streets += 1;
            self.stats.houses_without_road += houses.len() as u64;
            for i in houses {
                out[i as usize] = doc;
            }
        }
        out
    }

    /// The document a written street name means at this point.
    pub(super) fn find_street(&self, name: &str, at: Coord, town: u32) -> Option<u32> {
        let n = text::analyze(name);
        Some(self.pick(&n.content(), n.kinds, at, town, None)).filter(|d| *d != NONE)
    }

    fn pick(
        &self,
        content: &str,
        kinds: u32,
        at: Coord,
        town: u32,
        streets: Option<&Streets>,
    ) -> u32 {
        let road_kinds = kinds & Kind::STREETS;
        let mut best = (f64::MAX, NONE);
        for &c in self.namesakes(content, at) {
            let d = self.doc(c);
            let is_place = d.class.layer() == Some(Layer::Place);
            // Houses stand by streets, blocks and villages, not by regions.
            let limit = match d.class {
                Class::REGION | Class::DISTRICT | Class::COUNTRY | Class::PEAK => continue,
                Class::CITY | Class::TOWN if d.names.is_empty() => continue,
                _ if is_place => FARTHEST,
                _ if d.parent == town => 2_500.0,
                _ => 600.0,
            };
            let here = BBox { min: at, max: at };
            if gap(
                &d.bbox.unwrap_or(BBox {
                    min: d.at,
                    max: d.at,
                }),
                &here,
            ) > limit
                && !is_place
            {
                continue;
            }
            let street = streets.and_then(|s| {
                let street = &s.list[*s.of_doc.get(&c)? as usize];
                Some(&s.points[street.points.clone()])
            });
            let mut far = match (street, &d.bbox) {
                (Some(points), _) => points
                    .iter()
                    .map(|p| metres(at, *p))
                    .fold(f64::MAX, f64::min),
                (None, Some(b)) if !is_place => gap(b, &here),
                _ => metres(at, d.at),
            };
            if far > limit {
                continue;
            }
            // Another role («проспект» for «улица») or a place under a
            // street name is possible, but only when nothing fits better.
            let own = d.kinds;
            let street_bit = |k: u32| if k == 0 { Kind::Street.bit() } else { k };
            if is_place {
                if kinds & Kind::Microdistrict.bit() == 0 {
                    far += 2_000.0;
                }
            } else if street_bit(own & Kind::STREETS) & street_bit(road_kinds) == 0 {
                far += 800.0;
            }
            if kinds & Kind::Microdistrict.bit() != 0
                && !is_place
                && own & Kind::Microdistrict.bit() == 0
            {
                far += 1_500.0;
            }
            if far < best.0 {
                best = (far, c);
            }
        }
        best.1
    }
}

/// Vertices no closer than about 50 m to each other, with long gaps filled.
fn thin(line: &[Coord]) -> Vec<Coord> {
    let mut out = vec![line[0]];
    for w in line.windows(2) {
        let n = (metres(w[0], w[1]) / 100.0).ceil().clamp(1.0, 1000.0) as i64;
        for i in 1..=n {
            let mid =
                |a: i32, b: i32| (i64::from(a) + (i64::from(b) - i64::from(a)) * i / n) as i32;
            let p = Coord::new(mid(w[0].lon, w[1].lon), mid(w[0].lat, w[1].lat));
            if out.last().is_none_or(|l| metres(*l, p) >= 50.0) {
                out.push(p);
            }
        }
    }
    out
}

/// Points where two streets share a road vertex: `(street, other, point)`,
/// both directions, by street document.
pub fn crossings(streets: &Streets, all: &Lines) -> Vec<(u32, u32, Coord)> {
    let mut at: Vec<(Coord, u32)> = streets
        .list
        .iter()
        .flat_map(|s| {
            let lines = streets.lines(s, all);
            lines.flat_map(|l| l.into_iter().map(|c| (c, s.doc)))
        })
        .collect();
    at.par_sort_unstable();
    at.dedup();
    let mut out: Vec<(u32, u32, Coord)> = Vec::new();
    for run in at.chunk_by(|a, b| a.0 == b.0).filter(|r| r.len() > 1) {
        for a in run {
            for b in run.iter().filter(|b| b.1 != a.1) {
                out.push((a.1, b.1, a.0));
            }
        }
    }
    out.par_sort_unstable();
    // A dual carriageway crosses in several points close together.
    let mut kept: Vec<(u32, u32, Coord)> = Vec::with_capacity(out.len());
    for c in out {
        let near = kept
            .iter()
            .rev()
            .take_while(|k| (k.0, k.1) == (c.0, c.1))
            .any(|k| metres(k.2, c.2) < 150.0);
        if !near {
            kept.push(c);
        }
    }
    kept
}
