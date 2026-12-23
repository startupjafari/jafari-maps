//! Finding the objects that the map already has, and writing the result.

use crate::grid::{Area, Grid, around, metres};
use crate::names::{self, Name};
use crate::parts::{self, Part};
use crate::{Counts, Input, Kind, PRIORITIES, Report, SourceReport, address, category, store};
use anyhow::{Context, Result, ensure};
use geobuild::{Progress, rings};
use geocore::{Attrs, BBox, Class, Coord, Feature, FeatureId, Geometry, Layer, Polygon};
use geoformat::features::FeatureWriter;
use geosource::registry;
use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};

/// A place is looked for this far from its position, metres.
const PLACE_RADIUS: f64 = 250.0;
/// Large places are marked anywhere on their ground.
const LARGE_EXTRA: f64 = 150.0;
const AIRPORT_EXTRA: f64 = 3000.0;
const ADDRESS_RADIUS: f64 = 150.0;
const SAME_STREET: f32 = 0.75;
/// A place is added when its source is at least this sure that it exists.
const MIN_CONFIDENCE: f32 = 0.7;
/// Values are filled in from matched places with at least this confidence.
const MIN_FILL: f32 = 0.5;
/// Part of a building that may lie on another one.
const MAX_OVERLAP: f64 = 0.15;

/// A match, for judging the rules by eye.
#[derive(Clone, Debug)]
pub struct Pair {
    pub osm: FeatureId,
    pub osm_class: Class,
    pub other: String,
    pub other_name: String,
    pub other_class: Class,
    pub at: Coord,
    pub distance: f64,
    pub similarity: f32,
}

type Key = (FeatureId, Class);
/// Values for an object of the map, from the most trusted source to the least.
type Fills = HashMap<Key, Vec<Fill>>;

struct Fill {
    /// Index of the source.
    source: usize,
    kind: Kind,
    values: Vec<(String, String)>,
}

struct Place {
    key: Key,
    at: Coord,
    names: Vec<Name>,
    phones: Vec<String>,
}

struct House {
    at: Coord,
    street: Option<Name>,
    number: String,
}

/// A building outline in [`Osm::outlines`].
struct Outline {
    key: Key,
    from: usize,
    len: u32,
    /// Key of its house number.
    number: Option<Box<str>>,
    street: bool,
}

/// What is known about the whole map before its parts are looked at.
struct Country {
    count: u64,
    area: Option<Area>,
    /// Keys of the names of settlements and regions.
    settlements: HashSet<String>,
}

impl Country {
    fn read(path: &Path) -> Result<Self> {
        let parts = store::blocks(path, |block| {
            let (mut borders, mut settlements) = (Vec::new(), Vec::new());
            let count = block.len() as u64;
            for f in block {
                if f.class.layer() == Some(Layer::Place)
                    && !matches!(f.class, Class::PEAK | Class::MOUNTAIN_PASS)
                {
                    for k in ["name", "name:kk", "name:ru", "name:en"] {
                        settlements.extend(f.attrs.get(k).map(names::settlement_key));
                    }
                }
                if f.class == Class::COUNTRY_BORDER
                    && let Geometry::Polygons(p) = f.geometry
                {
                    for p in p {
                        borders.push(p.outer);
                        borders.extend(p.holes);
                    }
                }
            }
            Ok((count, borders, settlements))
        })?;
        let area = parts.iter().flat_map(|p| p.1.iter().map(Vec::as_slice));
        Ok(Self {
            area: Area::new(area),
            count: parts.iter().map(|p| p.0).sum(),
            settlements: parts.into_iter().flat_map(|p| p.2).collect(),
        })
    }

    fn inside(&self, c: Coord) -> bool {
        self.area.as_ref().is_none_or(|a| a.contains(c))
    }
}

/// What has to be known about a part of the map while other sources are
/// compared.
struct Osm {
    places: Vec<Place>,
    place_grid: Grid,
    houses: Vec<House>,
    house_grid: Grid,
    outlines: Vec<Outline>,
    points: Vec<Coord>,
    outline_grid: Grid,
}

fn phones(a: &Attrs) -> Vec<String> {
    ["phone", "contact:phone", "contact:mobile"]
        .iter()
        .filter_map(|k| a.get(k))
        .flat_map(|v| v.split([';', ',']))
        .map(|p| {
            p.bytes()
                .filter(u8::is_ascii_digit)
                .map(char::from)
                .collect::<String>()
        })
        // Without the prefix of the country: +7 and 8 mean the same.
        .filter(|p| p.len() >= 10)
        .map(|p| p[p.len() - 10..].to_owned())
        .collect()
}

fn names(a: &Attrs) -> Vec<Name> {
    let mut out: Vec<Name> = Vec::new();
    for (k, v) in a.iter() {
        let own = matches!(
            k,
            "name"
                | "alt_name"
                | "int_name"
                | "short_name"
                | "official_name"
                | "brand"
                | "operator"
        ) || k.starts_with("name:");
        if own {
            for n in v.split([';', '/']).filter_map(Name::new) {
                if !out.contains(&n) {
                    out.push(n);
                }
            }
        }
    }
    // A slash may also belong to the name.
    if let Some(n) = a.get("name").and_then(Name::new)
        && !out.contains(&n)
    {
        out.push(n);
    }
    out
}

#[derive(Default)]
struct Pieces {
    places: Vec<Place>,
    houses: Vec<House>,
    outlines: Vec<(Outline, Vec<Coord>)>,
}

impl Osm {
    fn empty() -> Self {
        Self {
            places: Vec::new(),
            place_grid: Grid::new(0.004),
            houses: Vec::new(),
            house_grid: Grid::new(0.002),
            outlines: Vec::new(),
            points: Vec::new(),
            outline_grid: Grid::new(0.001),
        }
    }

    fn read(path: &Path, area: &BBox, buildings: bool) -> Result<Self> {
        let parts = store::blocks_in(path, area, |block| {
            let mut p = Pieces::default();
            for f in block {
                p.take(f, buildings);
            }
            Ok(p)
        })?;
        let mut out = Self::empty();
        for p in parts {
            for x in p.places {
                out.place_grid
                    .insert(out.places.len() as u32, &BBox::of([x.at]));
                out.places.push(x);
            }
            for x in p.houses {
                out.house_grid
                    .insert(out.houses.len() as u32, &BBox::of([x.at]));
                out.houses.push(x);
            }
            for (mut x, ring) in p.outlines {
                let b = BBox::of(ring.iter().copied());
                out.outline_grid.insert(out.outlines.len() as u32, &b);
                x.from = out.points.len();
                out.points.extend(ring);
                out.outlines.push(x);
            }
        }
        rayon::join(
            || out.outline_grid.finish(),
            || {
                out.house_grid.finish();
                out.place_grid.finish();
            },
        );
        Ok(out)
    }

    fn ring(&self, o: &Outline) -> &[Coord] {
        &self.points[o.from..o.from + o.len as usize]
    }
}

impl Pieces {
    fn take(&mut self, f: Feature, buildings: bool) {
        let key = (f.id, f.class);
        let layer = f.class.layer();
        let building = f.class == Class::BUILDING;
        if layer == Some(Layer::Poi) || building && f.attrs.name("ru").is_some() {
            let names = names(&f.attrs);
            if let Some(at) = crate::sources::position(&f)
                && !(building && names.iter().all(Name::is_generic))
            {
                self.places.push(Place {
                    key,
                    at,
                    names,
                    phones: phones(&f.attrs),
                });
            }
        }
        if !buildings || !(building || f.class == Class::HOUSE_NUMBER) {
            return;
        }
        let street = f
            .attrs
            .get("addr:street")
            .or_else(|| f.attrs.get("addr:place"));
        let number = f.attrs.get("addr:housenumber").unwrap_or("");
        let at = crate::sources::position(&f);
        // «10;12» and «Абая 10 / Ленина 5» stand for each of their numbers.
        for n in number.split([';', ',']) {
            let n = address::number_key(n);
            if let Some(at) = at.filter(|_| !n.is_empty()) {
                self.houses.push(House {
                    at,
                    street: street.and_then(Name::new),
                    number: n,
                });
            }
        }
        if let Geometry::Polygons(polygons) = f.geometry
            && building
        {
            for p in polygons {
                let o = Outline {
                    key,
                    from: 0,
                    len: p.outer.len() as u32,
                    number: Some(address::number_key(number).into())
                        .filter(|n: &Box<_>| !str::is_empty(n)),
                    street: street.is_some(),
                };
                self.outlines.push((o, p.outer));
            }
        }
    }
}

// ------------------------------------------------------------------ places --

fn extent(c: Class) -> f64 {
    match c {
        Class::AIRPORT => AIRPORT_EXTRA,
        Class::UNIVERSITY
        | Class::HOSPITAL
        | Class::MALL
        | Class::MARKET
        | Class::STADIUM
        | Class::PARK_POI
        | Class::TRAIN_STATION
        | Class::ATTRACTION => LARGE_EXTRA,
        _ => 0.0,
    }
}

/// How far from a place of this class the same one is looked for.
fn reach(c: Class) -> f64 {
    PLACE_RADIUS + extent(c).max(LARGE_EXTRA)
}

/// Decides whether two places are one. Returns the certainty for choosing
/// among several, and the similarity of the names.
fn same_place(
    (class, names, phones): (Class, &[Name], &[String]),
    other: &Place,
    distance: f64,
) -> Option<(f32, f32)> {
    let alike = category::alike(class, other.key.1);
    if alike == 0.0 {
        return None;
    }
    let extra = extent(other.key.1);
    let d = (distance - extra).max(0.0);
    let n = names::best(names, &other.names);
    let phone = phones.iter().any(|p| other.phones.contains(p));
    let unnamed = other.names.iter().all(Name::is_generic) || names.iter().all(Name::is_generic);
    // In a street of shops the unnamed one is any of them.
    let everywhere = matches!(
        class,
        Class::SHOP | Class::OFFICE | Class::POI_OTHER | Class::FOOD | Class::CAFE
    );
    let same = n >= 0.8 && alike >= 0.6 && d <= PLACE_RADIUS
        // Another category, but the same name at the same spot.
        || n >= 0.9 && d <= 60.0
        || n >= 0.7 && alike >= 0.8 && d <= 80.0
        // «Сеть пиццерий Nexxio» at the door of "Nexxio".
        || n >= 0.6 && alike >= 0.8 && d <= 20.0
        // Branches of a bank share one phone: another name is believed only
        // at the same spot.
        || phone && (n >= 0.5 && d <= 150.0 || alike >= 0.8 && d <= 50.0)
        // «Аптека» here and a pharmacy with a name a few steps away.
        || unnamed && alike == 1.0 && distance <= 20.0 && !everywhere;
    let near = 1.0 - (d / PLACE_RADIUS) as f32;
    same.then_some((
        n + 0.4 * near + 0.2 * alike + if phone { 0.4 } else { 0.0 },
        n,
    ))
}

struct Candidate {
    feature: Feature,
    at: Coord,
    names: Vec<Name>,
    phones: Vec<String>,
    confidence: f32,
}

impl Candidate {
    fn new(feature: Feature) -> Option<Self> {
        let number = |k| feature.attrs.get(k).and_then(|v| v.parse().ok());
        Some(Self {
            at: crate::sources::position(&feature)?,
            names: names(&feature.attrs),
            phones: phones(&feature.attrs),
            confidence: number("source:confidence").unwrap_or(1.0),
            feature,
        })
    }

    /// Why the place is not good enough to be put on the map.
    fn weakness(&self, country: &Country) -> Option<&'static str> {
        let a = &self.feature.attrs;
        if a.get("kind").is_none() {
            return Some("no_category");
        }
        if self.confidence < MIN_CONFIDENCE {
            return Some("low_confidence");
        }
        if self.names.iter().all(Name::is_generic) {
            return Some("generic_name");
        }
        // "Almaty" as a shop: a post of somebody who was there.
        let name = names::settlement_key(a.get("name").unwrap_or(""));
        country
            .settlements
            .contains(&name)
            .then_some("name_of_settlement")
    }
}

/// What is filled in for places: the attribute and others that mean the same.
const FILL: &[&[&str]] = &[
    &["phone", "contact:phone", "contact:mobile"],
    &["website", "contact:website", "url"],
    &["email", "contact:email"],
    &["brand"],
];

impl Fill {
    /// Sets what is not there yet, with its origin; tells what it set.
    fn apply<'a>(&'a self, a: &mut Attrs, source: &str) -> Vec<&'a str> {
        let mut set = Vec::new();
        for (k, v) in &self.values {
            let same = FILL.iter().find(|f| f[0] == k);
            let known =
                a.get(k).is_some() || same.is_some_and(|s| s.iter().any(|k| a.get(k).is_some()));
            if !known {
                a.set(k, v.as_str());
                a.set(&format!("source:{k}"), source);
                set.push(k.as_str());
            }
        }
        set
    }
}

struct Work<'a> {
    country: &'a Country,
    part: Part,
    osm: Osm,
    out: &'a geobuild::extsort::Sorter,
    /// Ids of added objects.
    ids: Mutex<HashSet<FeatureId>>,
    fills: Fills,
    /// What was added so far; of finished parts, only along their edges.
    listed: Listed,
    added: Near,
    pairs: Option<&'a mut Vec<Pair>>,
}

impl Work<'_> {
    fn add(&self, f: &Feature) -> Result<()> {
        let new = self.ids.lock().expect("no panics").insert(f.id);
        ensure!(
            new,
            "two objects with the id o{}: {:?} is one of them",
            f.id.source_id(),
            f.attrs.get("source:id")
        );
        self.out.with(|w| store::push(w, f))
    }

    fn places(
        &mut self,
        source: usize,
        input: &Input,
        counts: &mut Counts,
        datasets: &mut Datasets,
    ) -> Result<()> {
        let (osm, part, country) = (&self.osm, self.part, self.country);
        let read = store::blocks_in(&input.path, &part.with_margin(), |block| {
            let mut found = Vec::new();
            for f in block
                .into_iter()
                .filter(|f| f.class.layer() == Some(Layer::Poi) && part.owns(&f.geometry.bbox()))
            {
                let Some(c) = Candidate::new(f) else { continue };
                let inside = country.inside(c.at);
                let best = if inside { osm.find_place(&c) } else { None };
                found.push((c, inside, best));
            }
            Ok(found)
        })?;
        let mut list: Vec<_> = read.into_iter().flatten().collect();
        // The surest first: they are kept, their doubles are not.
        list.sort_by(|(a, ..), (b, ..)| {
            b.confidence
                .total_cmp(&a.confidence)
                .then(a.feature.id.cmp(&b.feature.id))
        });
        for (c, inside, best) in list {
            if !inside {
                counts.drop("outside");
                continue;
            }
            if let Some((i, similarity)) = best {
                counts.matched += 1;
                let p = &self.osm.places[i as usize];
                if let Some(pairs) = &mut self.pairs {
                    pairs.push(Pair {
                        osm: p.key.0,
                        osm_class: p.key.1,
                        other: c.feature.attrs.get("source:id").unwrap_or("").into(),
                        other_name: c.feature.attrs.get("name").unwrap_or("").into(),
                        other_class: c.feature.class,
                        at: c.at,
                        distance: metres(c.at, p.at),
                        similarity,
                    });
                }
                // Names must agree: a filled phone of a neighbour is worse
                // than none.
                let filled = |l: &Vec<Fill>| {
                    let own = |f: &Fill| f.source == source && f.kind == Kind::Place;
                    l.iter().any(own)
                };
                if c.confidence >= MIN_FILL
                    && similarity >= 0.8
                    && !self.fills.get(&p.key).is_some_and(filled)
                {
                    let value = |k: &str| Some((k.to_owned(), c.feature.attrs.get(k)?.to_owned()));
                    self.fills.entry(p.key).or_default().push(Fill {
                        source,
                        kind: Kind::Place,
                        values: FILL.iter().filter_map(|f| value(f[0])).collect(),
                    });
                }
                continue;
            }
            if let Some(why) = c.weakness(country) {
                counts.drop(why);
            } else if self.added.has(&c) {
                counts.drop("duplicate");
            } else {
                self.add(&c.feature)?;
                counts.added += 1;
                credit(datasets, &c.feature);
                self.added.insert(c);
            }
        }
        Ok(())
    }

    fn addresses(
        &mut self,
        source: usize,
        input: &Input,
        counts: &mut Counts,
        datasets: &mut Datasets,
    ) -> Result<()> {
        enum Found {
            Outside,
            Known,
            Conflict,
            /// Belongs to this outline.
            In(u32),
            New,
        }
        let (osm, part, country) = (&self.osm, self.part, self.country);
        let read = store::blocks_in(&input.path, &part.with_margin(), |block| {
            let mut out = Vec::new();
            for f in block
                .into_iter()
                .filter(|f| f.class == Class::HOUSE_NUMBER && part.owns(&f.geometry.bbox()))
            {
                let Some(at) = crate::sources::position(&f) else {
                    continue;
                };
                let number = address::number_key(f.attrs.get("addr:housenumber").unwrap_or(""));
                let street = f.attrs.get("addr:street").and_then(Name::new);
                let found = if !country.inside(at) {
                    Found::Outside
                } else if let Some(same) = osm.house(at, &number, street.as_ref()) {
                    if same { Found::Known } else { Found::Conflict }
                } else {
                    match osm.outline_at(at) {
                        Some(i) if osm.outlines[i as usize].number.is_none() => Found::In(i),
                        Some(i) if osm.outlines[i as usize].number.as_deref() == Some(&number) => {
                            Found::Known
                        }
                        Some(_) => Found::Conflict,
                        None => Found::New,
                    }
                };
                out.push((f, at, number, found));
            }
            Ok(out)
        })?;
        // One address is often listed several times: for every flat, entrance.
        for (f, at, number, found) in read.into_iter().flatten() {
            match found {
                Found::Outside => counts.drop("outside"),
                Found::Known => counts.matched += 1,
                Found::Conflict => counts.drop("conflict"),
                Found::In(_) | Found::New => {
                    let street = f.attrs.get("addr:street").and_then(Name::new);
                    if !self.listed.insert(at, number, street) {
                        counts.drop("duplicate");
                        continue;
                    }
                    // The house gets the address if it has none at all.
                    if let Found::In(i) = found
                        && let o = &self.osm.outlines[i as usize]
                        && !o.street
                        && !self
                            .fills
                            .get(&o.key)
                            .is_some_and(|l| l.iter().any(|f| f.kind == Kind::Address))
                    {
                        counts.matched += 1;
                        let values = f
                            .attrs
                            .iter()
                            .filter(|(k, _)| k.starts_with("addr:") && *k != "addr:unit")
                            .map(|(k, v)| (k.to_owned(), v.to_owned()))
                            .collect();
                        self.fills.entry(o.key).or_default().push(Fill {
                            source,
                            kind: Kind::Address,
                            values,
                        });
                        continue;
                    }
                    self.add(&f)?;
                    counts.added += 1;
                    credit(datasets, &f);
                }
            }
        }
        Ok(())
    }

    /// Block by block: there may be more of them than fit in memory.
    fn buildings(&self, input: &Input, counts: &mut Counts, datasets: &mut Datasets) -> Result<()> {
        let part = self.part;
        let parts = store::blocks_in(&input.path, &part.with_margin(), |block| {
            let (mut n, mut d) = (Counts::default(), Datasets::default());
            for f in block
                .into_iter()
                .filter(|f| f.class == Class::BUILDING && part.owns(&f.geometry.bbox()))
            {
                let Geometry::Polygons(p) = &f.geometry else {
                    continue;
                };
                if !rings::label_point(p).is_some_and(|c| self.country.inside(c)) {
                    n.drop("outside");
                } else if self.osm.covers(p) {
                    n.matched += 1;
                } else {
                    self.add(&f)?;
                    n.added += 1;
                    credit(&mut d, &f);
                }
            }
            Ok((n, d))
        })?;
        for (n, d) in parts {
            counts.add(&n);
            for (k, n) in d {
                *datasets.entry(k).or_default() += n;
            }
        }
        Ok(())
    }
}

/// Addresses taken so far: by number and square, wider than
/// [`ADDRESS_RADIUS`].
#[derive(Default)]
struct Listed(HashMap<(String, i32, i32), Vec<Spot>>);

type Spot = (Coord, Option<Name>);

impl Listed {
    /// Forgets what no other part can meet.
    fn forget(&mut self, done: &Part) {
        self.0.retain(|_, l| {
            l.retain(|(c, _)| !done.is_deep(*c));
            !l.is_empty()
        });
    }

    /// `false` if the address is there already.
    fn insert(&mut self, at: Coord, number: String, street: Option<Name>) -> bool {
        let (x, y) = (Near::cell(at.lon), Near::cell(at.lat));
        let mut key = (number, x, y);
        for i in x - 1..=x + 1 {
            for j in y - 1..=y + 1 {
                (key.1, key.2) = (i, j);
                let near = self.0.get(&key).map_or(&[][..], Vec::as_slice);
                let same = |(c, s): &Spot| {
                    let street = match (s, &street) {
                        (Some(a), Some(b)) => names::similarity(a, b) >= SAME_STREET,
                        _ => true,
                    };
                    street && metres(*c, at) <= ADDRESS_RADIUS
                };
                if near.iter().any(same) {
                    return false;
                }
            }
        }
        (key.1, key.2) = (x, y);
        self.0.entry(key).or_default().push((at, street));
        true
    }
}

/// Objects added, by the supplier that the source names.
type Datasets = BTreeMap<String, u64>;

fn credit(datasets: &mut Datasets, f: &Feature) {
    if let Some(d) = f.attrs.get("source:dataset") {
        *datasets.entry(d.to_owned()).or_default() += 1;
    }
}

/// Places added so far.
#[derive(Default)]
struct Near(HashMap<(i32, i32), Vec<Place>>);

impl Near {
    const SIDE: i32 = 60_000;

    fn forget(&mut self, done: &Part) {
        self.0.retain(|_, l| {
            l.retain(|p| !done.is_deep(p.at));
            !l.is_empty()
        });
    }

    fn cell(v: i32) -> i32 {
        v.div_euclid(Self::SIDE)
    }

    fn has(&self, c: &Candidate) -> bool {
        let b = around(c.at, PLACE_RADIUS);
        let range = |a: i32, b: i32| Self::cell(a)..=Self::cell(b);
        range(b.min.lon, b.max.lon).any(|x| {
            range(b.min.lat, b.max.lat).any(|y| {
                let list = self.0.get(&(x, y)).map_or(&[][..], Vec::as_slice);
                list.iter().any(|p| {
                    let d = metres(c.at, p.at);
                    let own = (c.feature.class, c.names.as_slice(), c.phones.as_slice());
                    d <= PLACE_RADIUS && same_place(own, p, d).is_some()
                })
            })
        })
    }

    fn insert(&mut self, c: Candidate) {
        let cell = (Self::cell(c.at.lon), Self::cell(c.at.lat));
        self.0.entry(cell).or_default().push(Place {
            key: (c.feature.id, c.feature.class),
            at: c.at,
            names: c.names,
            phones: c.phones,
        });
    }
}

impl Osm {
    fn find_place(&self, c: &Candidate) -> Option<(u32, f32)> {
        let mut near = Vec::new();
        let radius = reach(c.feature.class);
        self.place_grid.query(&around(c.at, radius), &mut near);
        let own = (c.feature.class, c.names.as_slice(), c.phones.as_slice());
        near.into_iter()
            .filter_map(|i| {
                let p = &self.places[i as usize];
                let d = metres(c.at, p.at);
                if d > radius {
                    return None;
                }
                let (score, similarity) = same_place(own, p, d)?;
                Some((score, i, similarity))
            })
            .max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)))
            .map(|(_, i, s)| (i, s))
    }

    /// An address with this number nearby: `Some(true)` if it is the same
    /// one, `Some(false)` if the same spot has another street.
    fn house(&self, at: Coord, number: &str, street: Option<&Name>) -> Option<bool> {
        let mut near = Vec::new();
        self.house_grid
            .query(&around(at, ADDRESS_RADIUS), &mut near);
        let mut out = None;
        for i in near {
            let h = &self.houses[i as usize];
            let d = metres(at, h.at);
            if d > ADDRESS_RADIUS || h.number != number {
                continue;
            }
            match (&h.street, street) {
                (Some(a), Some(b)) if names::similarity(a, b) >= SAME_STREET => return Some(true),
                // Two spellings of one street, more likely than two streets.
                (Some(a), Some(b)) if d <= 25.0 && names::similarity(a, b) >= 0.5 => {
                    return Some(true);
                }
                (Some(_), Some(_)) if d <= 25.0 => out = Some(false),
                (Some(_), Some(_)) => {}
                _ if d <= 40.0 => return Some(true),
                _ => {}
            }
        }
        out
    }

    fn outline_at(&self, at: Coord) -> Option<u32> {
        let mut near = Vec::new();
        self.outline_grid.query(&BBox::of([at]), &mut near);
        near.into_iter().find(|i| {
            let ring = self.ring(&self.outlines[*i as usize]);
            rings::locate(at, ring) != rings::Side::Outside
        })
    }

    /// Does the map have a building there? Compared on a small raster, which
    /// is enough to tell a neighbour from the same house.
    fn covers(&self, polygons: &[Polygon]) -> bool {
        let b = BBox::of(polygons.iter().flat_map(|p| p.outer.iter().copied()));
        let mut near = Vec::new();
        self.outline_grid.query(&b, &mut near);
        near.retain(|i| {
            BBox::of(self.ring(&self.outlines[*i as usize]).iter().copied()).intersects(&b)
        });
        if near.is_empty() {
            return false;
        }
        const SIDE: i64 = 12;
        let step = |a: i32, b: i32, i: i64| {
            (i64::from(a) + (i64::from(b) - i64::from(a)) * (2 * i + 1) / (2 * SIDE)) as i32
        };
        let (mut own, mut both) = (0u32, 0u32);
        for y in 0..SIDE {
            for x in 0..SIDE {
                let c = Coord::new(step(b.min.lon, b.max.lon, x), step(b.min.lat, b.max.lat, y));
                if !polygons.iter().any(|p| rings::contains(p, c)) {
                    continue;
                }
                own += 1;
                both += u32::from(near.iter().any(|i| {
                    let ring = self.ring(&self.outlines[*i as usize]);
                    rings::locate(c, ring) != rings::Side::Outside
                }));
            }
        }
        // A large outline around a small house of the map.
        let around_one = || {
            near.iter().any(|i| {
                let b = BBox::of(self.ring(&self.outlines[*i as usize]).iter().copied());
                polygons.iter().any(|p| rings::contains(p, b.center()))
            })
        };
        own == 0 || f64::from(both) > MAX_OVERLAP * f64::from(own) || around_one()
    }
}

// ------------------------------------------------------------------- names --

/// A settlement or an organisation is this near to its item, metres. A river
/// or a region may be anywhere.
const LABEL_RADIUS: f64 = 30_000.0;

struct Label {
    source: usize,
    at: Coord,
    names: Attrs,
    /// [`Self::UNUSED`] and so on: what the map has under this id.
    found: AtomicU8,
}

impl Label {
    const UNUSED: u8 = 0;
    const FAR: u8 = 1;
    const USED: u8 = 2;
}

/// Names by the id of Wikidata.
#[derive(Default)]
struct Labels {
    by_id: HashMap<String, Label>,
    /// Sources of repeated ids.
    doubles: Vec<usize>,
}

impl Labels {
    fn read(extras: &[Input]) -> Result<Self> {
        let mut out = Self::default();
        for (source, input) in extras.iter().enumerate() {
            if !input.kinds.contains_key(&Kind::Name) {
                continue;
            }
            for f in store::blocks(&input.path, Ok)?.into_iter().flatten() {
                let at = crate::sources::position(&f);
                let (Some(id), Some(at)) = (f.attrs.get("wikidata"), at) else {
                    continue;
                };
                let label = Label {
                    source,
                    at,
                    names: f
                        .attrs
                        .iter()
                        .filter(|a| a.0.starts_with("name:"))
                        .collect(),
                    found: AtomicU8::new(Label::UNUSED),
                };
                match out.by_id.entry(id.to_owned()) {
                    Entry::Vacant(e) => drop(e.insert(label)),
                    Entry::Occupied(_) => out.doubles.push(source),
                }
            }
        }
        Ok(out)
    }

    /// Gives an object the names it lacks; returns the source and what was
    /// set, if anything was.
    fn apply(&self, f: &mut Feature) -> Option<(usize, Vec<String>)> {
        if self.by_id.is_empty() {
            return None;
        }
        let label = self.by_id.get(f.attrs.get("wikidata")?)?;
        let wide = matches!(f.class, Class::REGION | Class::DISTRICT | Class::COUNTRY);
        let small = matches!(f.class.layer(), Some(Layer::Place | Layer::Poi));
        if small && !wide && metres(label.at, f.geometry.bbox().center()) > LABEL_RADIUS {
            label.found.fetch_max(Label::FAR, Ordering::Relaxed);
            return None;
        }
        label.found.fetch_max(Label::USED, Ordering::Relaxed);
        let mut set = Vec::new();
        for (k, v) in label.names.iter() {
            if f.attrs.get(k).is_none() {
                f.attrs.set(k, v);
                f.attrs.set(&format!("source:{k}"), registry::WIKIDATA.id);
                set.push(k.to_owned());
            }
        }
        (!set.is_empty()).then_some((label.source, set))
    }

    fn count(&self, sources: &mut [SourceReport]) {
        for i in &self.doubles {
            let n = sources[*i].kinds.entry(Kind::Name).or_default();
            n.drop("duplicate");
        }
        for l in self.by_id.values() {
            let n = sources[l.source].kinds.entry(Kind::Name).or_default();
            match l.found.load(Ordering::Relaxed) {
                Label::USED => n.matched += 1,
                Label::FAR => n.drop("far_away"),
                _ => n.drop("not_on_map"),
            }
        }
    }
}

// ------------------------------------------------------------------ result --

/// Blocks of everything that is held in memory while a part is compared.
fn weights(osm: &Path, extras: &[Input]) -> Result<Vec<(Coord, u64)>> {
    let mut out: Vec<(Coord, u64)> = Vec::new();
    let block = FeatureWriter::BLOCK as u64;
    out.extend(store::boxes(osm)?.iter().map(|b| (b.center(), block)));
    for e in extras {
        let left = |k: &Kind| {
            let n = e.kinds.get(k);
            n.map_or(0, |n| n.read - n.dropped.values().sum::<u64>())
        };
        // Buildings are read one block after another.
        let held = left(&Kind::Place) + left(&Kind::Address);
        let all = held + left(&Kind::Building);
        if held > 0 {
            let own = (block * held).div_ceil(all);
            out.extend(store::boxes(&e.path)?.iter().map(|b| (b.center(), own)));
        }
    }
    Ok(out)
}

/// Merges normalised sources into the feature file of OpenStreetMap and
/// writes a new one. `meta` is its JSON metadata.
pub fn fuse(
    osm: &Path,
    extras: &[Input],
    out: &Path,
    meta: &str,
    progress: Progress,
) -> Result<Report> {
    fuse_with(osm, extras, out, meta, progress, None)
}

/// [`fuse`] that also tells which places were taken for the same.
pub fn fuse_with(
    osm: &Path,
    extras: &[Input],
    out: &Path,
    meta: &str,
    progress: Progress,
    pairs: Option<&mut Vec<Pair>>,
) -> Result<Report> {
    fuse_in_parts(osm, extras, out, meta, progress, pairs, parts::LIMIT)
}

fn fuse_in_parts(
    osm: &Path,
    extras: &[Input],
    out: &Path,
    meta: &str,
    progress: Progress,
    pairs: Option<&mut Vec<Pair>>,
    limit: u64,
) -> Result<Report> {
    let start = std::time::Instant::now();
    for e in extras {
        ensure!(
            e.mergeable,
            "{} may not be merged with OpenStreetMap: its license is {}",
            e.source.name,
            e.license
        );
        ensure!(e.source.namespace != 0, "{} has no ids", e.source.name);
        for k in e.kinds.keys() {
            let known = |p: &&(Kind, &[&str])| p.0 == *k && p.1.contains(&e.source.id);
            ensure!(
                PRIORITIES.iter().any(|p| known(&p)),
                "no priority is set for {k:?} of {}",
                e.source.name
            );
        }
    }
    progress("index of the map", 0.0);
    let has = |k| extras.iter().any(|e| e.kinds.contains_key(&k));
    let buildings = has(Kind::Address) || has(Kind::Building);
    let country = Country::read(osm)?;
    let mut parts = parts::divide(&weights(osm, extras)?, limit).into_iter();
    let count = parts.len();
    let first = parts.next().context("no parts")?;
    let labels = Labels::read(extras)?;
    let dir = out.parent().context("no output directory")?;
    std::fs::create_dir_all(dir)?;
    let sorter = store::sorter(dir)?;
    let mut work = Work {
        country: &country,
        part: first,
        osm: Osm::read(osm, &first.with_margin(), buildings)?,
        out: &sorter,
        ids: Mutex::default(),
        fills: Fills::new(),
        listed: Listed::default(),
        added: Near::default(),
        pairs,
    };
    let mut sources: Vec<SourceReport> = extras
        .iter()
        .map(|e| SourceReport {
            id: e.source.id.into(),
            version: e.version.clone(),
            license: e.license.clone(),
            layer: "features.jgf".into(),
            kinds: e.kinds.clone(),
            datasets: BTreeMap::new(),
        })
        .collect();
    for (n, next) in parts.map(Some).chain([None]).enumerate() {
        for (step, (kind, order)) in PRIORITIES.iter().enumerate() {
            let step = (n as f32 + step as f32 / PRIORITIES.len() as f32) / count as f32;
            let name = match kind {
                Kind::Place => "places",
                Kind::Address => "addresses",
                Kind::Building => "buildings",
                Kind::Name => continue, // While writing.
            };
            progress(name, 0.15 + 0.45 * step);
            for id in *order {
                let Some(i) = extras.iter().position(|e| e.source.id == *id) else {
                    continue;
                };
                let SourceReport {
                    kinds, datasets, ..
                } = &mut sources[i];
                let Some(counts) = kinds.get_mut(kind) else {
                    continue;
                };
                match kind {
                    Kind::Place => work.places(i, &extras[i], counts, datasets)?,
                    Kind::Address => work.addresses(i, &extras[i], counts, datasets)?,
                    Kind::Building => work.buildings(&extras[i], counts, datasets)?,
                    Kind::Name => {}
                }
            }
        }
        let Some(next) = next else { break };
        work.added.forget(&work.part);
        work.listed.forget(&work.part);
        // The old part has to go before the new one comes.
        work.osm = Osm::empty();
        work.osm = Osm::read(osm, &next.with_margin(), buildings)?;
        work.part = next;
    }
    progress("writing", 0.6);
    let Work { ids, fills, .. } = work;
    let osm_count = country.count;
    let done = AtomicU64::new(0);
    let gains: Mutex<BTreeMap<(usize, Kind), Counts>> = Mutex::default();
    store::blocks(osm, |block| {
        sorter.with(|w| {
            for mut f in block {
                if let Some((source, set)) = labels.apply(&mut f) {
                    let mut all = gains.lock().expect("no panics");
                    let n = all.entry((source, Kind::Name)).or_default();
                    n.enriched += 1;
                    for k in set {
                        *n.filled.entry(k).or_default() += 1;
                    }
                }
                for fill in fills.get(&(f.id, f.class)).into_iter().flatten() {
                    let set = fill.apply(&mut f.attrs, extras[fill.source].source.id);
                    if set.is_empty() {
                        continue;
                    }
                    let mut all = gains.lock().expect("no panics");
                    let n = all.entry((fill.source, fill.kind)).or_default();
                    n.enriched += 1;
                    for k in set {
                        *n.filled.entry(k.to_owned()).or_default() += 1;
                    }
                }
                store::push(w, &f);
            }
        })?;
        done.fetch_add(1, Ordering::Relaxed);
        Ok(())
    })?;
    for ((i, kind), gain) in gains.into_inner().expect("no panics") {
        sources[i].kinds.entry(kind).or_default().add(&gain);
    }
    labels.count(&mut sources);
    let objects = osm_count + ids.into_inner().expect("no panics").len() as u64;
    store::write(sorter, out, meta, &|n| {
        progress("writing", 0.8 + 0.2 * n as f32 / objects.max(1) as f32);
    })?;
    Ok(Report {
        schema: 1,
        osm: osm_count,
        objects,
        priorities: PRIORITIES
            .iter()
            .map(|(k, l)| {
                let all = std::iter::once("osm").chain(l.iter().copied());
                (*k, all.map(Into::into).collect())
            })
            .collect(),
        sources,
        seconds: start.elapsed().as_secs_f64(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::feature_id;
    use geocore::SourceKind;
    use geosource::registry::{GEONAMES, OPENADDRESSES, OVERTURE, Source, WIKIDATA};

    /// Metres east and north of a corner in the test country.
    fn at(x: f64, y: f64) -> Coord {
        let lat = 43.0 + y / 111_195.0;
        Coord::from_degrees(76.0 + x / (111_195.0 * 43.0f64.to_radians().cos()), lat)
    }

    fn square(x: f64, y: f64, side: f64) -> Geometry {
        let outer = vec![
            at(x, y),
            at(x + side, y),
            at(x + side, y + side),
            at(x, y + side),
        ];
        Geometry::Polygons(vec![Polygon {
            outer,
            holes: vec![],
        }])
    }

    fn osm(id: u64, class: Class, geometry: Geometry, attrs: &[(&str, &str)]) -> Feature {
        Feature {
            id: FeatureId::new(SourceKind::Way, id),
            class,
            geometry,
            attrs: attrs.iter().copied().collect(),
        }
    }

    fn other(
        source: &'static Source,
        id: &str,
        class: Class,
        geometry: Geometry,
        attrs: &[(&str, &str)],
    ) -> Feature {
        let mut attrs: Attrs = attrs.iter().copied().collect();
        attrs.set("source", source.id);
        attrs.set("source:id", id);
        Feature {
            id: feature_id(source, id),
            class,
            geometry,
            attrs,
        }
    }

    fn shop(id: &str, x: f64, y: f64, name: &str, more: &[(&str, &str)]) -> Feature {
        let mut a = vec![
            ("name", name),
            ("kind", "shop=yes"),
            ("source:confidence", "0.90"),
        ];
        a.extend_from_slice(more);
        other(
            &OVERTURE,
            id,
            Class::SHOP,
            Geometry::Points(vec![at(x, y)]),
            &a,
        )
    }

    fn house(source: &'static Source, id: &str, x: f64, street: &str, n: &str) -> Feature {
        let a = [("addr:street", street), ("addr:housenumber", n)];
        other(
            source,
            id,
            Class::HOUSE_NUMBER,
            Geometry::Points(vec![at(x, 5.0)]),
            &a,
        )
    }

    fn save(path: &Path, list: &[Feature]) {
        let s = store::sorter(path.parent().unwrap()).unwrap();
        s.with(|w| list.iter().for_each(|f| store::push(w, f)))
            .unwrap();
        store::write(s, path, "{}", &|_| {}).unwrap();
    }

    struct Run {
        report: Report,
        out: Vec<Feature>,
        dir: tempfile::TempDir,
    }

    impl Run {
        fn new(map: &[Feature], extras: &[(&'static Source, Kind, Vec<Feature>)]) -> Self {
            Self::in_parts(map, extras, parts::LIMIT)
        }

        fn in_parts(
            map: &[Feature],
            extras: &[(&'static Source, Kind, Vec<Feature>)],
            limit: u64,
        ) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let base = dir.path().join("osm.jgf");
            save(&base, map);
            let inputs: Vec<Input> = extras
                .iter()
                .enumerate()
                .map(|(i, (source, kind, list))| {
                    let path = dir.path().join(format!("{i}.jgf"));
                    save(&path, list);
                    let read = list.len() as u64;
                    let counts = Counts {
                        read,
                        ..Counts::default()
                    };
                    Input {
                        source,
                        version: "1".into(),
                        license: source.license.into(),
                        mergeable: source.mergeable,
                        path,
                        kinds: [(*kind, counts)].into(),
                    }
                })
                .collect();
            let out = dir.path().join("out.jgf");
            let quiet = &|_: &str, _: f32| {};
            let report = fuse_in_parts(&base, &inputs, &out, "{}", quiet, None, limit).unwrap();
            // Everything that was read is accounted for.
            for c in report.sources.iter().flat_map(|s| s.kinds.values()) {
                let dropped: u64 = c.dropped.values().sum();
                assert_eq!(c.read, dropped + c.matched + c.added, "{c:?}");
            }
            let list = store::blocks(&out, Ok).unwrap().into_iter().flatten();
            let out: Vec<Feature> = list.collect();
            assert_eq!(out.len() as u64, report.objects);
            Self { report, out, dir }
        }

        fn count(&self, kind: Kind) -> &Counts {
            &self.report.sources[0].kinds[&kind]
        }

        fn get(&self, id: FeatureId, class: Class) -> &Feature {
            let mut found = self.out.iter().filter(|f| (f.id, f.class) == (id, class));
            let f = found.next().unwrap();
            assert!(found.next().is_none());
            f
        }
    }

    #[test]
    fn a_known_place_is_completed_and_never_changed() {
        let map = [
            osm(
                1,
                Class::SUPERMARKET,
                square(0.0, 0.0, 40.0),
                &[("name", "Рамстор"), ("contact:phone", "+7 727 111 22 33")],
            ),
            osm(1, Class::BUILDING, square(0.0, 0.0, 40.0), &[]),
        ];
        let theirs = shop(
            "a",
            60.0,
            20.0,
            "Ramstore",
            &[
                ("phone", "+77270000000"),
                ("website", "https://ramstore.kz"),
            ],
        );
        let r = Run::new(&map, &[(&OVERTURE, Kind::Place, vec![theirs])]);
        let n = r.count(Kind::Place);
        assert_eq!((n.matched, n.added, n.enriched), (1, 0, 1));
        assert_eq!(n.filled, [("website".to_owned(), 1)].into());
        let f = r.get(map[0].id, Class::SUPERMARKET);
        // It has a phone under another key: theirs would contradict it.
        assert_eq!(f.attrs.get("phone"), None);
        assert_eq!(f.attrs.get("website"), Some("https://ramstore.kz"));
        assert_eq!(f.attrs.get("source:website"), Some("overture"));
        assert_eq!(f.attrs.get("source"), None);
        for (k, v) in map[0].attrs.iter() {
            assert_eq!(f.attrs.get(k), Some(v));
        }
        // The building of the same id is another object.
        assert_eq!(r.get(map[1].id, Class::BUILDING), &map[1]);
    }

    #[test]
    fn places_at_the_edge_of_a_match() {
        let map = [osm(
            1,
            Class::SHOP,
            Geometry::Points(vec![at(0.0, 0.0)]),
            &[("name", "Береке")],
        )];
        let matched = |f: Feature| {
            let r = Run::new(&map, &[(&OVERTURE, Kind::Place, vec![f])]);
            r.count(Kind::Place).matched == 1
        };
        assert!(matched(shop("a", PLACE_RADIUS - 5.0, 0.0, "Bereke", &[])));
        assert!(!matched(shop("a", PLACE_RADIUS + 5.0, 0.0, "Bereke", &[])));
        // Next door, but another name.
        assert!(!matched(shop("a", 3.0, 0.0, "Айгерим", &[])));
        // The same name on something of another kind: only at the same spot.
        let mut school = shop("a", 100.0, 0.0, "Bereke", &[]);
        school.class = Class::SCHOOL;
        assert!(!matched(school.clone()));
        school.geometry = Geometry::Points(vec![at(20.0, 0.0)]);
        assert!(matched(school.clone()));
        // A cash machine is never the shop it stands in.
        school.class = Class::ATM;
        assert!(!matched(school));
    }

    #[test]
    fn weak_places_and_doubles_are_not_added() {
        let border = osm(
            1,
            Class::COUNTRY_BORDER,
            square(-5000.0, -5000.0, 10_000.0),
            &[],
        );
        let town = osm(
            2,
            Class::TOWN,
            Geometry::Points(vec![at(4000.0, 4000.0)]),
            &[("name", "Талгар")],
        );
        let list = vec![
            shop("best", 0.0, 0.0, "Айгерим", &[("source:dataset", "meta")]),
            shop(
                "double",
                50.0,
                0.0,
                "Aigerim",
                &[("source:confidence", "0.80")],
            ),
            shop("far", 700.0, 0.0, "Aigerim", &[]),
            shop(
                "unsure",
                900.0,
                0.0,
                "Мечта",
                &[("source:confidence", "0.69")],
            ),
            shop("kind", 1200.0, 0.0, "Магазин", &[]),
            shop("town", 1500.0, 0.0, "талгар", &[]),
            shop("abroad", 6000.0, 0.0, "Орёл", &[]),
        ];
        let r = Run::new(&[border, town], &[(&OVERTURE, Kind::Place, list)]);
        let n = r.count(Kind::Place);
        assert_eq!(n.added, 2, "{n:?}");
        for why in [
            "duplicate",
            "low_confidence",
            "generic_name",
            "name_of_settlement",
            "outside",
        ] {
            assert_eq!(n.dropped.get(why), Some(&1), "{why}");
        }
        assert_eq!(
            r.report.sources[0].datasets,
            [("meta".to_owned(), 1)].into()
        );
        r.get(feature_id(&OVERTURE, "best"), Class::SHOP);
    }

    #[test]
    fn addresses_by_priority() {
        let map = [
            osm(
                1,
                Class::BUILDING,
                square(0.0, 0.0, 20.0),
                &[("addr:street", "улица Абая"), ("addr:housenumber", "10/2")],
            ),
            osm(2, Class::BUILDING, square(100.0, 0.0, 20.0), &[]),
            osm(
                3,
                Class::BUILDING,
                square(200.0, 0.0, 20.0),
                &[("addr:street", "улица Абая"), ("addr:housenumber", "14")],
            ),
        ];
        let open = vec![
            house(&OPENADDRESSES, "known", 25.0, "Abay", "10 корпус 2"),
            house(&OPENADDRESSES, "inside", 110.0, "ул. Абая", "12"),
            house(&OPENADDRESSES, "conflict", 210.0, "ул. Абая", "16"),
            house(&OPENADDRESSES, "new", 400.0, "ул. Абая", "20"),
        ];
        let theirs = vec![
            house(&OVERTURE, "again", 402.0, "ул. Абая", "20"),
            house(&OVERTURE, "inside-too", 111.0, "Абая", "12А"),
        ];
        let r = Run::new(
            &map,
            &[
                (&OVERTURE, Kind::Address, theirs),
                (&OPENADDRESSES, Kind::Address, open),
            ],
        );
        let n = &r.report.sources[1].kinds[&Kind::Address];
        assert_eq!((n.matched, n.added, n.enriched), (2, 1, 1), "{n:?}");
        assert_eq!(n.dropped, [("conflict".to_owned(), 1)].into());
        let b = r.get(map[1].id, Class::BUILDING);
        assert_eq!(b.attrs.get("addr:housenumber"), Some("12"));
        assert_eq!(
            b.attrs.get("source:addr:housenumber"),
            Some("openaddresses")
        );
        assert_eq!(r.get(map[2].id, Class::BUILDING), &map[2]);
    }

    #[test]
    fn a_later_source_does_not_double_an_added_address() {
        let r = Run::new(
            &[],
            &[
                (
                    &OPENADDRESSES,
                    Kind::Address,
                    vec![house(&OPENADDRESSES, "a", 0.0, "Абая", "1")],
                ),
                (
                    &OVERTURE,
                    Kind::Address,
                    vec![house(&OVERTURE, "b", 9.0, "Абая", "1")],
                ),
            ],
        );
        assert_eq!(r.report.objects, 1);
        assert_eq!(r.out[0].attrs.get("source"), Some("openaddresses"));
    }

    #[test]
    fn buildings_only_where_there_are_none() {
        let map = [osm(1, Class::BUILDING, square(0.0, 0.0, 20.0), &[])];
        let one = |id: &str, x: f64, side: f64| {
            other(&OVERTURE, id, Class::BUILDING, square(x, 0.0, side), &[])
        };
        let list = vec![
            one("same", 3.0, 20.0),
            one("around", -50.0, 200.0),
            one("inside", 5.0, 5.0),
            one("wall", 19.0, 20.0), // 5 % on the neighbour
            one("free", 300.0, 20.0),
        ];
        let r = Run::new(&map, &[(&OVERTURE, Kind::Building, list)]);
        let n = r.count(Kind::Building);
        assert_eq!((n.matched, n.added), (3, 2), "{n:?}");
    }

    /// More than one block of everything, on both sides of every edge.
    #[test]
    fn a_country_in_parts_is_the_same_country() {
        let (mut map, mut places, mut houses, mut buildings) = (vec![], vec![], vec![], vec![]);
        for i in 0..90u32 {
            for j in 0..60u32 {
                let (x, y) = (f64::from(i) * 500.0, f64::from(j) * 500.0);
                let n = u64::from(i * 60 + j);
                let name = format!("{} {n}", ["Айгерим", "Береке", "Достық"][n as usize % 3]);
                let id = n.to_string();
                map.push(osm(n, Class::BUILDING, square(x, y, 20.0), &[]));
                if n % 2 == 0 {
                    let at = Geometry::Points(vec![at(x, y)]);
                    map.push(osm(n, Class::SHOP, at, &[("name", &name)]));
                }
                places.push(shop(&id, x + 30.0, y, &name, &[("phone", "+77270000000")]));
                let a = [("addr:street", "Абая"), ("addr:housenumber", id.as_str())];
                let place = Geometry::Points(vec![at(x + 5.0, y + 5.0)]);
                houses.push(other(&OVERTURE, &id, Class::HOUSE_NUMBER, place, &a));
                let side = square(x + 10.0 * f64::from(n as u32 % 5), y, 20.0);
                buildings.push(other(
                    &OVERTURE,
                    &format!("b{n}"),
                    Class::BUILDING,
                    side,
                    &[],
                ));
            }
        }
        let extras = [
            (&OVERTURE, Kind::Place, places),
            (&OPENADDRESSES, Kind::Address, houses),
        ];
        let sorted = |mut r: Run| {
            r.out.sort_by_key(|f| (f.id, f.class));
            let counts: Vec<_> = r.report.sources.into_iter().map(|s| s.kinds).collect();
            (r.out, counts)
        };
        let whole = sorted(Run::new(&map, &extras));
        assert!(whole.1[0][&Kind::Place].matched >= 2700, "{:?}", whole.1);
        assert!(whole.1[1][&Kind::Address].enriched > 5000, "{:?}", whole.1);
        assert!(whole == sorted(Run::in_parts(&map, &extras, 4096)));
        let extras = [(&OVERTURE, Kind::Building, buildings)];
        let whole = sorted(Run::new(&map, &extras));
        assert!(whole.1[0][&Kind::Building].added > 1000);
        assert!(whole == sorted(Run::in_parts(&map, &extras, 4096)));
    }

    #[test]
    fn names_come_by_the_id_of_wikidata() {
        let point = |x| Geometry::Points(vec![at(x, 0.0)]);
        let map = [
            osm(
                1,
                Class::VILLAGE,
                point(0.0),
                &[
                    ("name", "Қарабас"),
                    ("name:ru", "Карабас"),
                    ("wikidata", "Q1"),
                ],
            ),
            // The tag is that of a village of the same name elsewhere.
            osm(2, Class::VILLAGE, point(0.0), &[("wikidata", "Q2")]),
            // A river is long, its item one point.
            osm(3, Class::RIVER, point(0.0), &[("wikidata", "Q3")]),
            osm(4, Class::VILLAGE, point(0.0), &[("name", "Қарабас")]),
        ];
        let item = |id: &str, x: f64, names: &[(&str, &str)]| {
            let mut a = names.to_vec();
            a.push(("wikidata", id));
            other(&WIKIDATA, id, Class::LOCALITY, point(x), &a)
        };
        let list = vec![
            item(
                "Q1",
                900.0,
                &[("name:kk", "Қарабас"), ("name:ru", "Другое")],
            ),
            item("Q2", 90_000.0, &[("name:kk", "Алыс")]),
            item("Q3", 90_000.0, &[("name:kk", "Өзен")]),
            item("Q4", 0.0, &[("name:kk", "Жоқ")]),
        ];
        let r = Run::new(&map, &[(&WIKIDATA, Kind::Name, list)]);
        let n = r.count(Kind::Name);
        assert_eq!((n.matched, n.added, n.enriched), (2, 0, 2), "{n:?}");
        assert_eq!(n.filled, [("name:kk".to_owned(), 2)].into());
        assert_eq!(n.dropped.len(), 2, "{n:?}");
        let a = &r.get(map[0].id, Class::VILLAGE).attrs;
        assert_eq!(a.get("name:ru"), Some("Карабас")); // never replaced
        assert_eq!(a.get("name:kk"), Some("Қарабас"));
        assert_eq!(a.get("source:name:kk"), Some("wikidata"));
        assert_eq!(r.get(map[1].id, Class::VILLAGE), &map[1]);
        let river = r.get(map[2].id, Class::RIVER);
        assert_eq!(river.attrs.get("name:kk"), Some("Өзен"));
        assert_eq!(r.get(map[3].id, Class::VILLAGE), &map[3]);
    }

    #[test]
    fn what_may_not_be_merged_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("osm.jgf");
        save(&base, &[]);
        let mut input = Input {
            source: &GEONAMES,
            version: "1".into(),
            license: GEONAMES.license.into(),
            mergeable: false,
            path: base.clone(),
            kinds: BTreeMap::new(),
        };
        let out = dir.path().join("out.jgf");
        let run = |i: &Input| fuse(&base, std::slice::from_ref(i), &out, "{}", &|_, _| {});
        assert!(run(&input).unwrap_err().to_string().contains("CC-BY-4.0"));
        assert!(!out.exists());
        // A damaged normalised source stops the build; nothing half made.
        input.mergeable = true;
        input.source = &OVERTURE;
        input.kinds = [(Kind::Place, Counts::default())].into();
        input.path = dir.path().join("bad.jgf");
        let mut bytes = std::fs::read(&base).unwrap();
        let mid = bytes.len() / 2;
        bytes[mid] ^= 0xff;
        for cut in [0, 10, bytes.len() - 1] {
            std::fs::write(&input.path, &bytes[..cut]).unwrap();
            assert!(run(&input).is_err(), "{cut}");
        }
        assert!(!out.exists());
    }

    #[test]
    fn versions_are_compared() {
        let a = osm(1, Class::BUILDING, square(0.0, 0.0, 20.0), &[]);
        let gone = osm(2, Class::SHOP, square(0.0, 50.0, 20.0), &[("name", "Б")]);
        let first = Run::new(&[a.clone(), gone], &[]);
        let mut changed = a.clone();
        changed.attrs.set("height", "9");
        let list = vec![shop("a", 500.0, 0.0, "Айгерим", &[])];
        let second = Run::new(&[changed], &[(&OVERTURE, Kind::Place, list)]);
        let file = |r: &Run| r.dir.path().join("out.jgf");
        let d = crate::diff::diff(&file(&first), &file(&second), 5).unwrap();
        let t = d.total;
        assert_eq!((t.added, t.removed, t.changed, d.same), (1, 1, 1, 0));
        assert_eq!(d.sources["overture"].added, 1);
        assert_eq!(d.sources["osm"].removed, 1);
        assert_eq!(d.examples.len(), 2); // the building has no name
        let same = crate::diff::diff(&file(&first), &file(&first), 5).unwrap();
        assert_eq!((same.total, same.same), (crate::diff::Change::default(), 2));
    }
}
