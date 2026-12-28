//! Builds `search.jgf` from `features.jgf`.

mod read;
mod spill;
mod streets;
mod write;

use crate::area::AreaBuilder;
use crate::format::*;
use crate::index::UNIT_SIZE;
use crate::lexicon;
use crate::text::{self, Kind};
use geocore::{BBox, Class, Coord, Layer};
use geoformat::features::FeatureFile;
use rayon::prelude::*;
use read::{Names, Object, Packed, Rings, Signs, Source};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// What the index holds.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Stats {
    pub features: u64,
    pub documents: u64,
    pub settlements: u64,
    pub areas: u64,
    pub streets: u64,
    pub objects: u64,
    pub houses: u64,
    /// House numbers whose street is not drawn as a road.
    pub houses_without_road: u64,
    /// House numbers without a street or place: only the source is to blame.
    pub houses_without_street: u64,
    pub crossings: u64,
    pub terms: u64,
    pub postings: u64,
    pub postcodes: u64,
    pub bytes: u64,
}

/// A document before numbering. References point into the draft list.
struct Draft {
    id: u64,
    class: Class,
    at: Coord,
    bbox: Option<BBox>,
    names: Packed,
    rank: f32,
    parent: u32,
    zone: u32,
    house: Option<Box<str>>,
    categories: Box<[u16]>,
    /// Role words of all names; filled by [`Builder::index_content`].
    kinds: u32,
}

/// The names an object is known by here; the others are only for finding it.
fn own(names: &Packed) -> impl Iterator<Item = (u8, &str)> {
    names.iter().filter(|n| n.0 != NAME_OTHER)
}

/// Has the settlement a name of the border without a word of its own in it?
/// "Kansas City" is not Kansas.
fn is_called(settlement: &Packed, border: &Packed) -> bool {
    own(settlement).any(|(_, n)| {
        let n = text::analyze(n);
        own(border).any(|(_, b)| {
            let b = text::analyze(b);
            n.content() == b.content() && n.kinds & !b.kinds == 0
        })
    })
}

fn is_settlement(c: Class) -> bool {
    matches!(
        c,
        Class::CITY | Class::TOWN | Class::VILLAGE | Class::HAMLET
    )
}

/// Builds the index. `meta` is stored as is (source, version, license).
pub fn build(
    features: &Path,
    out: &Path,
    meta: &str,
    progress: &(dyn Fn(&str, f32) + Sync),
) -> anyhow::Result<Stats> {
    let file = FeatureFile::open(features)?;
    let mut src = read::read(&file, folder(out), progress)?;
    drop(file);
    let mut b = Builder {
        stats: Stats {
            features: src.features,
            houses_without_street: src.homeless,
            ..Default::default()
        },
        ..Default::default()
    };
    progress("places", 0.0);
    b.add_places(&mut src);
    progress("streets", 0.0);
    let mut streets = b.add_streets(&mut src);
    progress("addresses", 0.0);
    b.sort_by_cell();
    let houses = b.match_houses(&src, &streets);
    // Now with the streets that only addresses know.
    b.sort_by_cell();
    b.add_objects(&mut src, &houses)?;
    // Only for finding the street of an address.
    (b.by_content, b.by_cell) = (HashMap::new(), HashMap::new());
    streets.forget_points();
    b.stats.houses = houses.iter().filter(|h| **h != NONE).count() as u64;
    b.docs.par_iter_mut().for_each(drop_known_spellings);
    progress("write", 0.0);
    b.write(out, meta, &mut src, &streets, houses)?;
    progress("write", 1.0);
    Ok(b.stats)
}

#[derive(Default)]
struct Builder {
    docs: Vec<Draft>,
    areas: AreaBuilder,
    /// Areas whose box touches a coarse cell.
    area_cells: Cells<u32>,
    places: Vec<Place>,
    /// Documents with a border of their own.
    bordered: HashSet<u32>,
    /// Streets, places and suburbs by the own words of their names.
    by_content: HashMap<String, Vec<u32>>,
    /// The same for names that many have, by coarse cell, see [`reach`].
    by_cell: HashMap<String, Cells<u32>>,
    /// [`Builder::places`] that may claim a point of a coarse cell.
    near: Cells<Place>,
    stats: Stats,
}

/// Coarse cell of the area lookup, 0.1 degree.
const AREA_CELL: i32 = 1_000_000;

/// What a coarse cell has, in the order of the whole list.
type Cells<T> = HashMap<(i32, i32), Vec<T>>;

/// Coarse cells from which something may be nearer than so many metres.
fn reach(b: &BBox, metres: f64) -> impl Iterator<Item = (i32, i32)> + use<> {
    const WORLD: f64 = 1_800_000_000.0;
    let high = metres / METRES + 10.0;
    let lat = f64::from(b.min.lat.unsigned_abs().max(b.max.lat.unsigned_abs()));
    // The distance on the plane is measured at one of the two latitudes.
    let k = ((lat + high) / 1e7).min(90.0).to_radians().cos();
    let wide = high / k.max(1e-6);
    let low = |v: i32, d: f64| ((f64::from(v) - d).max(-WORLD) as i32).div_euclid(AREA_CELL);
    let top = |v: i32, d: f64| ((f64::from(v) + d).min(WORLD) as i32).div_euclid(AREA_CELL);
    let (x0, x1) = (low(b.min.lon, wide), top(b.max.lon, wide));
    let (y0, y1) = (low(b.min.lat, high), top(b.max.lat, high));
    (x0..=x1).flat_map(move |x| (y0..=y1).map(move |y| (x, y)))
}

fn grid(c: Coord, step: i32) -> (i32, i32) {
    (c.lon.div_euclid(step), c.lat.div_euclid(step))
}

fn unit(v: f64) -> f64 {
    v.clamp(0.0, 1.0)
}

impl Builder {
    fn doc(&self, i: u32) -> &Draft {
        &self.docs[i as usize]
    }

    fn push(&mut self, d: Draft) -> u32 {
        self.docs.push(d);
        self.docs.len() as u32 - 1
    }

    /// Areas around a point, deepest first: `(level, doc)`.
    fn around(&self, p: Coord) -> Vec<(u32, u32)> {
        let v = self.areas.view();
        let mut out: Vec<_> = self
            .area_cells
            .get(&grid(p, AREA_CELL))
            .into_iter()
            .flatten()
            .map(|&i| &self.areas.heads[i as usize])
            .filter(|h| v.contains(h, p))
            .collect();
        // Units of one level may be nested (a city inside its region).
        out.sort_unstable_by_key(|h| {
            let size = |i: usize| i64::from(h.max[i]) - i64::from(h.min[i]);
            (
                std::cmp::Reverse(h.level),
                size(0).saturating_mul(size(1)),
                h.doc,
            )
        });
        out.into_iter().map(|h| (h.level, h.doc)).collect()
    }

    /// The settlement of a point, see [`settlement_at`].
    fn settlement(&self, p: Coord, around: &[(u32, u32)]) -> Option<u32> {
        let town = around
            .iter()
            .find(|a| is_settlement(self.doc(a.1).class))
            .map(|a| a.1);
        let near = self.near.get(&grid(p, AREA_CELL));
        settlement_at(near.map_or(&[], |n| n), p, town, &|d| {
            self.bordered.contains(&d)
        })
    }

    /// Parent and zone of something that stands at `p`.
    fn locate(&self, p: Coord) -> (u32, u32) {
        let around = self.around(p);
        let Some(town) = self.settlement(p, &around) else {
            return (region_of(&around), NONE);
        };
        let zone = around
            .iter()
            .take_while(|a| a.1 != town)
            .filter(|a| a.0 <= MAX_ZONE_LEVEL)
            .find(|a| self.doc(a.1).class == Class::DISTRICT && self.doc(a.1).parent == town)
            .map_or(NONE, |a| a.1);
        (town, zone)
    }

    fn add_places(&mut self, src: &mut Source) {
        // Drawn twice or tagged twice: one settlement.
        let mut seen: HashMap<(String, i32, i32), u32> = HashMap::new();
        let mut places = std::mem::take(&mut src.places);
        places.retain(|p| !p.names.is_empty());
        places.sort_by(|a, b| b.rank.total_cmp(&a.rank).then(a.id.cmp(&b.id)));
        let mut same: HashMap<String, Vec<u32>> = HashMap::new();
        let mut population = Vec::new();
        for mut p in places {
            let mut names = p.names.unpack();
            let first = text::analyze(&names[0].1);
            // "1 микрорайон" and "1 квартал" are two places.
            let numbered = first.words.iter().any(|w| w.number);
            let key = if numbered {
                text::normalize(&names[0].1)
            } else {
                first.content()
            };
            let g = grid(p.at, 200_000);
            let twin = (-1..=1)
                .flat_map(|x| (-1..=1).map(move |y| (x, y)))
                .find_map(|(x, y)| seen.get(&(key.clone(), g.0 + x, g.1 + y)));
            if let Some(&t) = twin
                && p.class.layer() == Some(Layer::Place)
                && !matches!(
                    p.class,
                    Class::REGION | Class::DISTRICT | Class::PEAK | Class::MOUNTAIN_PASS
                )
            {
                self.add_names(t, names);
                continue;
            }
            population.push(p.population);
            if is_settlement(p.class) {
                let old = names
                    .iter()
                    .filter(|n| n.0 != NAME_OTHER)
                    .flat_map(|n| lexicon::former_names(&text::analyze(&n.1).content()))
                    .map(|n| (NAME_ALT, (*n).to_owned()))
                    .collect();
                merge_names(&mut names, old);
            }
            p.names = names.into();
            let mut keys: Vec<_> = (own(&p.names))
                .map(|n| text::analyze(n.1).content())
                .collect();
            let i = self.push(draft(p));
            seen.insert((key.clone(), g.0, g.1), i);
            keys.sort();
            keys.dedup();
            for k in keys {
                same.entry(k).or_default().push(i);
            }
        }
        let mut borders = std::mem::take(&mut src.borders);
        borders.sort_by_key(|b| (b.level, b.id));
        let mut own_level: HashMap<u32, u32> = HashMap::new();
        for b in borders {
            let mut probe = AreaBuilder::default();
            probe.add(0, 0, &b.polygons);
            let Some(head) = probe.heads.first() else {
                continue;
            };
            let kinds = own(&b.names).fold(0, |k, n| k | text::analyze(n.1).kinds);
            let unit = kinds & (Kind::Region.bit() | Kind::District.bit()) != 0;
            // A region this large is no village, whatever they are called, and a
            // city only by its very name, like «Москва».
            let large = streets::metres(b.bbox.min, b.bbox.max) >= UNIT_SIZE;
            let region = matches!(b.level, 3..=4) && large;
            let mut twins: Vec<u32> = own(&b.names)
                .filter_map(|n| same.get(&text::analyze(n.1).content()))
                .flatten()
                .copied()
                .filter(|&i| {
                    let d = self.doc(i);
                    let fits = match d.class {
                        Class::REGION => matches!(b.level, 3..=4),
                        Class::DISTRICT => b.level >= 5,
                        Class::COUNTRY => b.level == 2,
                        Class::VILLAGE | Class::HAMLET if region => false,
                        c if is_settlement(c) && region => !unit && is_called(&d.names, &b.names),
                        c => is_settlement(c) && !unit && b.level > 2,
                    };
                    let inside = probe.view().contains(head, d.at);
                    d.id == b.id && !is_settlement(d.class) || fits && inside
                })
                .collect();
            // «Алматы» is a region by its border and a city by its nature.
            twins.sort_by(|&x, &y| {
                let key = |i: u32| (is_settlement(self.doc(i).class), self.doc(i).rank);
                key(y)
                    .partial_cmp(&key(x))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            twins.dedup();
            let doc = match twins.first() {
                Some(&i) => {
                    for &t in &twins[1..] {
                        // The other label of the same unit.
                        if matches!(self.doc(t).class, Class::REGION | Class::DISTRICT) {
                            self.docs[t as usize].names = Packed::default();
                        }
                    }
                    i
                }
                None => {
                    let (class, rank) = match b.level {
                        2 => (Class::COUNTRY, 0.85),
                        3 | 4 => (Class::REGION, 0.72),
                        5 | 6 => (Class::DISTRICT, 0.5),
                        _ => (Class::DISTRICT, 0.25),
                    };
                    population.push(0.0);
                    self.push(Draft {
                        id: b.id,
                        class,
                        at: read::inside_largest(&b.polygons).unwrap_or(b.bbox.center()),
                        bbox: None,
                        names: Packed::default(),
                        rank,
                        parent: NONE,
                        zone: NONE,
                        house: None,
                        categories: Box::default(),
                        kinds: 0,
                    })
                }
            };
            let mut names = b.names.unpack();
            if is_settlement(self.doc(doc).class) {
                // «Павлодар Қ.Ә.» is the unit, not a name for the town.
                names
                    .iter_mut()
                    .filter(|n| n.0 != NAME_OTHER)
                    .for_each(|n| n.0 = NAME_ALT);
            }
            self.add_names(doc, names);
            self.docs[doc as usize].bbox = Some(b.bbox);
            // The first border of a unit is its widest one.
            own_level.entry(doc).or_insert(u32::from(b.level));
            self.areas.add(doc, u32::from(b.level), &b.polygons);
        }
        self.bordered = self.areas.heads.iter().map(|h| h.doc).collect();
        for (i, h) in self.areas.heads.iter().enumerate() {
            let (a, b) = (
                grid(Coord::new(h.min[0], h.min[1]), AREA_CELL),
                grid(Coord::new(h.max[0], h.max[1]), AREA_CELL),
            );
            for x in a.0..=b.0 {
                for y in a.1..=b.1 {
                    self.area_cells.entry((x, y)).or_default().push(i as u32);
                }
            }
        }
        for (i, d) in self.docs.iter().enumerate() {
            if is_settlement(d.class) && !d.names.is_empty() {
                let pop = population[i];
                let radius = match d.class {
                    Class::CITY => 7_000.0 + 12.0 * pop.sqrt(),
                    Class::TOWN => 4_000.0 + 12.0 * pop.sqrt(),
                    Class::VILLAGE => 2_500.0 + 12.0 * pop.sqrt(),
                    _ => 1_500.0,
                };
                self.places.push(Place {
                    lat: d.at.lat,
                    lon: d.at.lon,
                    doc: i as u32,
                    radius: f64::min(radius, MAX_RADIUS) as u32,
                });
                self.stats.settlements += 1;
            }
        }
        self.places.sort_by_key(|p| (p.lat, p.lon));
        for p in &self.places {
            let at = Coord::new(p.lon, p.lat);
            for cell in reach(&BBox { min: at, max: at }, p.radius.into()) {
                self.near.entry(cell).or_default().push(*p);
            }
        }
        self.stats.areas = self.areas.heads.len() as u64;
        // Parents: areas first, since zones look at the parents of areas.
        for i in 0..self.docs.len() as u32 {
            let d = self.doc(i);
            let around = self.around(d.at);
            let parent = match (own_level.get(&i), d.class) {
                (Some(&l), _) => around
                    .iter()
                    .find(|a| a.0 < l.min(7) && a.1 != i)
                    .map(|a| a.1),
                (None, Class::SUBURB | Class::NEIGHBOURHOOD) => self.settlement(d.at, &around),
                (None, Class::REGION | Class::DISTRICT | Class::COUNTRY) => around
                    .iter()
                    .find(|a| a.1 != i && self.doc(a.1).class < d.class)
                    .map(|a| a.1),
                (None, _) => Some(region_of(&around)).filter(|p| *p != i),
            };
            self.docs[i as usize].parent = parent.unwrap_or(NONE);
        }
        for i in 0..self.docs.len() as u32 {
            if matches!(self.doc(i).class, Class::SUBURB | Class::NEIGHBOURHOOD) {
                self.docs[i as usize].zone = self.locate(self.doc(i).at).1;
            }
        }
        for i in 0..self.docs.len() as u32 {
            if !matches!(self.doc(i).class, Class::PEAK | Class::MOUNTAIN_PASS) {
                self.index_content(i);
            }
        }
    }

    fn add_names(&mut self, doc: u32, more: Names) {
        let mut names = self.doc(doc).names.unpack();
        merge_names(&mut names, more);
        self.docs[doc as usize].names = names.into();
    }

    fn index_content(&mut self, i: u32) {
        let names: Vec<_> = own(&self.doc(i).names)
            .map(|n| text::analyze(n.1))
            .collect();
        self.docs[i as usize].kinds = names.iter().fold(0, |k, n| k | n.kinds);
        let mut keys: Vec<String> = names.iter().map(text::Name::content).collect();
        keys.sort();
        keys.dedup();
        for k in keys {
            self.by_content.entry(k).or_default().push(i);
        }
    }

    /// In a large country thousands of streets have the same name: only those
    /// near a house are worth a look.
    fn sort_by_cell(&mut self) {
        const MANY: usize = 16;
        let many = self.by_content.iter().filter(|c| c.1.len() > MANY);
        self.by_cell = many
            .map(|(content, docs)| {
                let mut cells: Cells<u32> = HashMap::new();
                for &i in docs {
                    let d = self.doc(i);
                    let point = BBox {
                        min: d.at,
                        max: d.at,
                    };
                    let place = d.class.layer() == Some(Layer::Place);
                    let b = d.bbox.filter(|_| !place).unwrap_or(point);
                    for cell in reach(&b, streets::FARTHEST) {
                        cells.entry(cell).or_default().push(i);
                    }
                }
                (content.clone(), cells)
            })
            .collect();
    }

    /// Documents with this name that may be near a point, in their order.
    fn namesakes(&self, content: &str, at: Coord) -> &[u32] {
        let list = match self.by_cell.get(content) {
            Some(cells) => cells.get(&grid(at, AREA_CELL)),
            None => self.by_content.get(content),
        };
        list.map_or(&[], |l| l)
    }

    /// Organisations, parks, lakes, named buildings.
    fn add_objects(&mut self, src: &mut Source, houses: &[u32]) -> std::io::Result<()> {
        let mut objects = std::mem::take(&mut src.objects);
        // One source object may come as several classes: the organisation
        // says the most, then the land or water, then the building.
        objects.sort_by_cached_key(|o| {
            let order = match o.class.layer() {
                Some(Layer::Poi) => 0,
                Some(Layer::Building) => 2,
                _ => 1,
            };
            (o.id, order)
        });
        objects.dedup_by_key(|o| o.id);
        let mut inside = buildings_around(src.rings.take(), &objects)?;
        // The last ones are taken off first, so the list makes room for the
        // documents made of it.
        objects.reverse();
        inside.reverse();
        while let Some((o, building)) = objects.pop().zip(inside.pop()) {
            if objects.len().is_multiple_of(1 << 18) {
                objects.shrink_to_fit();
            }
            let (town, zone) = self.locate(o.at);
            // The built-up area of a village under the name of the village.
            if o.class.layer() == Some(Layer::Land) && town != NONE {
                let key = |n: &Packed| n.iter().next().map(|n| text::analyze(n.1).content());
                if key(&o.names) == key(&self.doc(town).names) {
                    continue;
                }
            }
            let mut parent = town;
            let mut house = None;
            if let Some(s) = &o.street {
                if let Some(street) = self.find_street(s, o.at, town) {
                    parent = street;
                    house = o.house.clone();
                }
            } else if building != NONE {
                let a = &src.addresses()[building as usize];
                parent = houses[building as usize];
                house = Some(src.strings[a.number as usize].as_str().into());
            }
            let town_rank = if town == NONE {
                0.0
            } else {
                self.doc(town).rank
            };
            let rank = o.rank;
            let mut d = draft(o);
            d.rank = (rank + 0.1 * f64::from(town_rank)) as f32;
            d.parent = parent;
            d.zone = zone;
            d.house = house;
            self.push(d);
            self.stats.objects += 1;
        }
        Ok(())
    }
}

/// Where a file is or will be.
fn folder(file: &Path) -> &Path {
    file.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

/// For each object without an own address, the addressed building it stands
/// in (an exact point-in-polygon test, not the nearest one).
fn buildings_around(rings: Option<Rings>, objects: &[Object]) -> std::io::Result<Vec<u32>> {
    const STEP: i32 = 10_000; // about 100 m
    let mut cells: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
    for (i, o) in objects.iter().enumerate() {
        if o.street.is_none() && o.class.layer() == Some(Layer::Poi) {
            cells.entry(grid(o.at, STEP)).or_default().push(i as u32);
        }
    }
    let mut out = vec![NONE; objects.len()];
    let Some(rings) = rings else { return Ok(out) };
    rings.for_each(|i, ring| {
        if ring.len() < 3 {
            return;
        }
        let b = BBox::of(ring.iter().copied());
        let (lo, hi) = (grid(b.min, STEP), grid(b.max, STEP));
        for x in lo.0..=hi.0 {
            for y in lo.1..=hi.1 {
                for &o in cells.get(&(x, y)).into_iter().flatten() {
                    if b.contains(objects[o as usize].at) && in_ring(ring, objects[o as usize].at) {
                        out[o as usize] = i as u32;
                    }
                }
            }
        }
    })?;
    Ok(out)
}

fn in_ring(ring: &[Coord], p: Coord) -> bool {
    let mut inside = false;
    for (i, a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        if (a.lat > p.lat) != (b.lat > p.lat) {
            let t = (f64::from(p.lat) - f64::from(a.lat)) / (f64::from(b.lat) - f64::from(a.lat));
            if f64::from(p.lon) < f64::from(a.lon) + t * (f64::from(b.lon) - f64::from(a.lon)) {
                inside = !inside;
            }
        }
    }
    inside
}

/// The smallest unit from country to district; rural okrugs are left out,
/// nobody writes them in addresses.
fn region_of(around: &[(u32, u32)]) -> u32 {
    around.iter().find(|a| a.0 <= 6).map_or(NONE, |a| a.1)
}

fn draft(o: Object) -> Draft {
    Draft {
        id: o.id,
        class: o.class,
        at: o.at,
        bbox: o.bbox,
        names: o.names,
        rank: o.rank as f32,
        parent: NONE,
        zone: NONE,
        house: None,
        categories: o.categories,
        kinds: 0,
    }
}

/// Most translations are transliterations with the same key: only spellings
/// that would not be found otherwise are worth their place.
fn drop_known_spellings(d: &mut Draft) {
    if own(&d.names).count() == d.names.iter().count() {
        return;
    }
    let mut seen: HashSet<String> = own(&d.names)
        .map(|n| text::analyze(n.1).content())
        .collect();
    let mut names = d.names.unpack();
    names.retain(|n| n.0 != NAME_OTHER || seen.insert(text::analyze(&n.1).content()));
    d.names = names.into();
}

/// Adds names that are not there yet; a second name in the same language
/// becomes an alternative.
fn merge_names(into: &mut Names, from: Names) {
    for (k, n) in from {
        if into
            .iter()
            .any(|(ik, i)| *i == n && (*ik == k || k == NAME || k >= NAME_ALT))
        {
            continue;
        }
        let kind = if k < NAME_ALT && into.iter().any(|(ik, _)| *ik == k) {
            NAME_ALT
        } else {
            k
        };
        let limit = if k == NAME_OTHER { 300 } else { 12 };
        let same_sort = |n: &&(u8, String)| (n.0 == NAME_OTHER) == (k == NAME_OTHER);
        if into.iter().filter(same_sort).count() < limit {
            into.push((kind, n));
        }
    }
}

fn place_rank(p: &Signs) -> f64 {
    let base: f64 = match p.class {
        Class::COUNTRY => 0.85,
        Class::REGION => 0.72,
        Class::CITY => 0.70,
        Class::TOWN => 0.52,
        Class::DISTRICT => 0.50,
        Class::VILLAGE => 0.34,
        Class::SUBURB => 0.34,
        Class::NEIGHBOURHOOD => 0.28,
        Class::HAMLET => 0.22,
        Class::PEAK => 0.12 + unit(p.ele / 7000.0) * 0.2,
        Class::MOUNTAIN_PASS => 0.15,
        // From 1 km to 3000 km.
        c if c.is_landform() => 0.16 + 0.13 * (p.size / 1000.0).max(1.0).log10(),
        _ => 0.16,
    };
    // Each tenfold growth of the population adds the same amount.
    let people = if p.population > 0.0 {
        0.05 * (p.population / 1000.0).log10().clamp(-1.0, 4.0)
    } else {
        0.0
    };
    unit(base + people + f64::from(u8::from(p.capital)) * 0.1 + f64::from(u8::from(p.known)) * 0.02)
}

fn object_rank(o: &Signs) -> f64 {
    let base = match o.class {
        Class::AIRPORT => 0.5,
        Class::UNIVERSITY | Class::MALL => 0.32,
        Class::TRAIN_STATION => 0.25,
        Class::STADIUM
        | Class::MUSEUM
        | Class::THEATRE
        | Class::HOSPITAL
        | Class::SUBWAY_STATION => 0.28,
        Class::ATTRACTION | Class::PARK_POI | Class::BUS_STATION | Class::CINEMA => 0.25,
        Class::MARKET
        | Class::HOTEL
        | Class::GOVERNMENT
        | Class::LIBRARY
        | Class::EMBASSY
        | Class::MONUMENT
        | Class::VIEWPOINT
        | Class::SPORT => 0.2,
        Class::BUS_STOP | Class::ATM | Class::TOILETS | Class::PARKING | Class::DRINKING_WATER => {
            0.05
        }
        Class::POI_OTHER | Class::OFFICE => 0.1,
        Class::LAKE | Class::RESERVOIR | Class::OCEAN => {
            0.1 + 0.05 * (o.size / 1e6).max(0.01).log10()
        }
        Class::NATURE_RESERVE => 0.3,
        Class::PARK => 0.22,
        Class::BUILDING => 0.1,
        c if c.layer() == Some(Layer::Land) => 0.1,
        _ => 0.15,
    };
    let known = if o.known { 0.15 } else { 0.0 };
    // Only sights: a translated name of a station or a shop says little.
    let sight = matches!(
        o.class,
        Class::MONUMENT | Class::ATTRACTION | Class::MUSEUM | Class::THEATRE | Class::VIEWPOINT
    );
    let fame = if sight {
        0.04 * o.translations.min(5) as f64
    } else {
        0.0
    };
    unit(base + known + fame + if o.named { 0.0 } else { -0.05 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whatever_is_near_reaches_the_cell_of_a_point() {
        let mut x = 88_172_645_463_325_252u64;
        let mut random = |low: i64, high: i64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (low + (x % (high - low + 1) as u64) as i64) as i32
        };
        let mut near = 0;
        for i in 0..20_000 {
            let lat = [0, 480_000_000, -430_000_000, 699_900_000, 890_000_000][i % 5];
            let lon = [0, 100_000_000, 1_799_000_000, -1_799_000_000][i % 4];
            let mut corner = |c: Coord, d: i64| {
                let lat = random(i64::from(c.lat) - d, i64::from(c.lat) + d);
                let lon = random(i64::from(c.lon) - d, i64::from(c.lon) + d);
                Coord::new(lon.clamp(-1_800_000_000, 1_800_000_000), lat)
            };
            let a = corner(Coord::new(lon, lat), 900_000);
            let b = BBox::of([a, corner(a, 2_000_000)]);
            let p = corner(a, 3_000_000);
            let point = |c: Coord| BBox { min: c, max: c };
            for (b, far) in [
                (b, streets::gap(&b, &point(p))),
                (point(a), streets::metres(a, p)),
                (point(a), streets::metres(p, a)),
            ] {
                for limit in [1_500.0, streets::FARTHEST, MAX_RADIUS] {
                    if far <= limit {
                        near += 1;
                        let cell = grid(p, AREA_CELL);
                        assert!(reach(&b, limit).any(|c| c == cell), "{b:?} {p:?} {far}");
                    }
                }
            }
        }
        assert!(near > 5_000, "{near}");
    }
}
