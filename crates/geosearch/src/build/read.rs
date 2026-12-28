//! First pass: picks what search needs out of `features.jgf`.

use super::spill::{Spill, Stored};
use crate::format::*;
use crate::lexicon;
use crate::text;
use geobuild::extsort::{Key, Merge, Sorter};
use geocore::varint::{self, Cursor};
use geocore::{Attrs, BBox, Class, Coord, Feature, Geometry, Layer, Polygon};
use geoformat::features::FeatureFile;
use rayon::prelude::*;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Seek};
use std::path::Path;

pub type Names = Vec<(u8, String)>;

/// [`Names`] at rest: kind, length, text, one after another. Millions of
/// them wait to be written, and strings of their own would take three times
/// as much.
#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub struct Packed(Box<[u8]>);

impl Packed {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (u8, &str)> {
        let mut c = Cursor::new(&self.0);
        std::iter::from_fn(move || {
            let kind = c.u8().ok()?;
            Some((kind, c.str().ok()?))
        })
    }

    pub fn unpack(&self) -> Names {
        self.iter().map(|(k, n)| (k, n.to_owned())).collect()
    }
}

impl From<Names> for Packed {
    fn from(names: Names) -> Self {
        let mut out = Vec::with_capacity(names.iter().map(|n| n.1.len() + 3).sum());
        for (kind, name) in names {
            out.push(kind);
            varint::put_bytes(&mut out, name.as_bytes());
        }
        Self(out.into())
    }
}

/// What the importance of an object is made of.
pub struct Signs {
    pub class: Class,
    /// Square metres of polygons, metres of lines.
    pub size: f64,
    pub population: f64,
    pub capital: bool,
    pub known: bool,
    /// Languages beside our own that have a name for it: a sign of fame.
    pub translations: usize,
    pub ele: f64,
    pub named: bool,
}

/// A named object, or an unnamed one of a useful category.
pub struct Object {
    pub id: u64,
    pub class: Class,
    pub at: Coord,
    pub bbox: Option<BBox>,
    pub names: Packed,
    pub categories: Box<[u16]>,
    pub rank: f64,
    pub population: f64,
    pub street: Option<Box<str>>,
    pub house: Option<Box<str>>,
}

pub struct Border {
    pub id: u64,
    pub level: u8,
    pub names: Packed,
    pub polygons: Vec<Polygon>,
    pub bbox: BBox,
}

pub struct Road {
    pub id: u64,
    pub class: Class,
    /// Number in [`Source::names`]: pieces of one street have the same.
    pub names: u32,
    pub refs: Option<Box<str>>,
    /// Place in [`Source::lines`].
    pub line: u64,
    pub bbox: BBox,
    pub length: f64,
}

/// Lines of roads as differences of coordinates.
#[derive(Default)]
pub struct Lines(Stored);

fn encode_line(line: &[Coord]) -> Vec<u8> {
    let mut out = Vec::new();
    varint::put(&mut out, line.len() as u64);
    let mut last = Coord::default();
    for c in line {
        varint::put_signed(&mut out, i64::from(c.lon) - i64::from(last.lon));
        varint::put_signed(&mut out, i64::from(c.lat) - i64::from(last.lat));
        last = *c;
    }
    out
}

impl Lines {
    pub fn get(&self, at: u64) -> Vec<Coord> {
        let mut c = Cursor::new(&self.0.bytes()[at as usize..]);
        // Written a moment ago, it cannot be damaged.
        let count = c.varint().unwrap_or(0);
        let (mut lon, mut lat) = (0, 0);
        let points = (0..count).map(|_| {
            lon += c.signed().unwrap_or(0);
            lat += c.signed().unwrap_or(0);
            Coord::new(lon as i32, lat as i32)
        });
        points.collect()
    }
}

/// One house number; strings are interned in [`Source::strings`].
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct Address {
    pub id: u64,
    lon: i32,
    lat: i32,
    pub number: u32,
    pub street: u32,
    /// Half of the building box, in 1e-5 degree.
    pub half: [u8; 2],
    flags: u16,
    rest: u32,
}

/// The street field holds `addr:place`.
const IS_PLACE: u16 = 1;
/// Has an outer ring in [`Source::rings`].
const HAS_OUTLINE: u16 = 2;

impl Address {
    pub fn at(&self) -> Coord {
        Coord::new(self.lon, self.lat)
    }

    pub fn place(&self) -> bool {
        self.flags & IS_PLACE != 0
    }

    pub fn outline(&self) -> bool {
        self.flags & HAS_OUTLINE != 0
    }
}

/// Outer rings of addressed buildings, in the order of the addresses. They
/// are needed once and take more memory than all the rest, so they wait in a
/// file without a name.
pub struct Rings(Spill);

impl Rings {
    fn push(&mut self, ring: &[Coord]) -> std::io::Result<()> {
        self.0.push(&(ring.len() as u16).to_le_bytes())?;
        for c in ring {
            self.0.push(&c.lon.to_le_bytes())?;
            self.0.push(&c.lat.to_le_bytes())?;
        }
        Ok(())
    }

    /// Calls `f` with every ring and its number; an address without one has
    /// an empty ring.
    pub fn for_each(self, mut f: impl FnMut(usize, &[Coord])) -> std::io::Result<()> {
        let mut file = self.0.into_file()?;
        file.rewind()?;
        let mut file = BufReader::with_capacity(1 << 20, file);
        let mut ring = Vec::new();
        for i in 0.. {
            let mut head = [0; 2];
            if file.fill_buf()?.is_empty() {
                break;
            }
            file.read_exact(&mut head)?;
            ring.clear();
            for _ in 0..u16::from_le_bytes(head) {
                let mut c = [0; 8];
                file.read_exact(&mut c)?;
                let [a, b, c, d, e, f, g, h] = c;
                ring.push(Coord::new(
                    i32::from_le_bytes([a, b, c, d]),
                    i32::from_le_bytes([e, f, g, h]),
                ));
            }
            f(i, &ring);
        }
        Ok(())
    }
}

#[derive(Default)]
pub struct Source {
    pub features: u64,
    pub places: Vec<Object>,
    pub objects: Vec<Object>,
    pub borders: Vec<Border>,
    pub roads: Vec<Road>,
    pub waterways: Vec<Road>,
    pub names: Vec<Packed>,
    pub lines: Lines,
    addresses: Stored,
    pub strings: Vec<String>,
    pub rings: Option<Rings>,
    /// House numbers without a street or place.
    pub homeless: u64,
    /// Sorted by the code, see [`postcode_key`].
    pub postcodes: Option<Merge>,
}

impl Source {
    pub fn addresses(&self) -> &[Address] {
        // An empty slice of bytes may stand anywhere, not only at multiples of 8.
        match self.addresses.bytes() {
            [] => &[],
            all => bytemuck::cast_slice(all),
        }
    }
}

/// A code of up to 12 letters as a key of the sorter.
fn postcode_key(code: &str) -> Option<Key> {
    let mut b = [0; 16];
    b.get_mut(..12)?
        .get_mut(..code.len())?
        .copy_from_slice(code.as_bytes());
    let v = u128::from_be_bytes(b);
    Some([(v >> 64) as u64, v as u64])
}

pub fn postcode_of(key: Key) -> [u8; 12] {
    let b = (u128::from(key[0]) << 64 | u128::from(key[1])).to_be_bytes();
    std::array::from_fn(|i| b[i])
}

/// Memory of a sorter for each thread.
pub const SORT: usize = 16 << 20;

#[derive(Default)]
struct Part {
    features: u64,
    places: Vec<Object>,
    objects: Vec<Object>,
    borders: Vec<Border>,
    roads: Vec<(Road, Names, Vec<Coord>)>,
    waterways: Vec<(Road, Names, Vec<Coord>)>,
    addresses: Vec<(Address, String, String, Vec<Coord>)>,
    homeless: u64,
    postcodes: Vec<(String, Coord, u64)>,
}

/// `dir` is for a temporary file.
pub fn read(
    file: &FeatureFile,
    dir: &Path,
    progress: &(dyn Fn(&str, f32) + Sync),
) -> anyhow::Result<Source> {
    let mut out = Source::default();
    let mut rings = Rings(Spill::new(dir)?);
    let mut addresses = Spill::new(dir)?;
    let mut lines = Spill::new(dir)?;
    let mut interned: HashMap<String, u32> = HashMap::new();
    let mut lists: HashMap<Packed, u32> = HashMap::new();
    let codes = Sorter::new(dir, SORT)?;
    let blocks = file.block_count()?;
    let step = 64;
    for start in (0..blocks).step_by(step) {
        let parts: Vec<Part> = (start..blocks.min(start + step))
            .into_par_iter()
            .map(|i| {
                let mut p = Part::default();
                for f in file.block(i)? {
                    p.take(f);
                }
                anyhow::Ok(p)
            })
            .collect::<Result<_, _>>()?;
        for p in parts {
            out.features += p.features;
            out.homeless += p.homeless;
            out.places.extend(p.places);
            out.objects.extend(p.objects);
            out.borders.extend(p.borders);
            for (from, to) in [(p.roads, &mut out.roads), (p.waterways, &mut out.waterways)] {
                for (mut r, names, line) in from {
                    let n = lists.len() as u32;
                    r.names = *lists.entry(names.into()).or_insert(n);
                    r.line = lines.push(&encode_line(&line))?;
                    to.push(r);
                }
            }
            codes.with(|w| {
                for (code, at, id) in &p.postcodes {
                    if let Some(key) = postcode_key(code) {
                        let mut data = [0; 16];
                        data[..4].copy_from_slice(&at.lon.to_le_bytes());
                        data[4..8].copy_from_slice(&at.lat.to_le_bytes());
                        data[8..].copy_from_slice(&id.to_le_bytes());
                        w.push(key, &data);
                    }
                }
            })?;
            let mut intern = |s: String| {
                let n = interned.len() as u32;
                *interned.entry(s).or_insert(n)
            };
            for (mut a, number, street, ring) in p.addresses {
                a.number = intern(number);
                a.street = intern(street);
                let fits = ring.len() <= usize::from(u16::MAX);
                if fits && !ring.is_empty() {
                    a.flags |= HAS_OUTLINE;
                }
                rings.push(if fits { &ring } else { &[] })?;
                addresses.push(bytemuck::bytes_of(&a))?;
            }
        }
        progress("read", (start + step).min(blocks) as f32 / blocks as f32);
    }
    out.rings = Some(rings);
    out.addresses = addresses.finish()?;
    out.lines = Lines(lines.finish()?);
    out.names = by_number(lists);
    out.strings = by_number(interned);
    out.postcodes = Some(codes.finish()?);
    Ok(out)
}

fn by_number<T: Default + Clone>(all: HashMap<T, u32>) -> Vec<T> {
    let mut out = vec![T::default(); all.len()];
    for (v, i) in all {
        out[i as usize] = v;
    }
    out
}

fn names(a: &Attrs, brands: bool) -> Names {
    let mut out: Names = Vec::new();
    let mut add = |kind: u8, v: &str| {
        let v = v.trim();
        // The same text needs a second entry only for another language.
        let known = |k: u8, s: &str| s == v && (k == kind || kind >= NAME_ALT);
        if !v.is_empty() && v.len() <= 400 && !out.iter().any(|(k, s)| known(*k, s)) {
            out.push((kind, v.to_owned()));
        }
    };
    for (key, kind) in [
        ("name", NAME),
        ("name:kk", NAME_KK),
        ("name:ru", NAME_RU),
        ("name:en", NAME_EN),
    ] {
        if let Some(v) = a.get(key) {
            add(kind, v);
        }
    }
    let alternatives = [
        "int_name",
        "short_name",
        "official_name",
        "alt_name",
        "old_name",
        "iata",
    ];
    for v in alternatives.iter().filter_map(|k| a.get(k)) {
        v.split(';').for_each(|v| add(NAME_ALT, v));
    }
    // "Каспий теңізі / Каспийское море": several names in one value.
    if let Some(v) = a.get("name").filter(|v| v.contains(" / ")) {
        v.split(" / ").for_each(|v| add(NAME_ALT, v));
    }
    for (k, v) in a.iter() {
        if k.starts_with("name:kk") && k != "name:kk" {
            add(NAME_ALT, v);
        }
    }
    // Names in all other languages: found, but not shown.
    for (_, v) in a.iter().filter(|(k, _)| other_language(k)) {
        v.split(';').for_each(|v| add(NAME_OTHER, v));
    }
    if brands {
        for v in ["brand", "operator"].iter().filter_map(|k| a.get(k)) {
            v.split(';').for_each(|v| add(NAME_BRAND, v));
        }
    }
    out
}

/// `name:tr`, `name:uz-Latn`, but not `name:prefix` or `name:signed`.
fn other_language(key: &str) -> bool {
    let Some(tag) = key.strip_prefix("name:") else {
        return false;
    };
    let (lang, script) = tag.split_once('-').unwrap_or((tag, "Xxxx"));
    (2..=3).contains(&lang.len())
        && lang.bytes().all(|b| b.is_ascii_lowercase())
        && !matches!(lang, "kk" | "ru" | "en")
        && script.len() == 4
        && script.bytes().all(|b| b.is_ascii_alphabetic())
}

/// A point that stands for the object, and the size of the object.
fn anchor(g: &Geometry) -> Option<(Coord, Option<BBox>, f64)> {
    let b = g.bbox();
    if b.is_empty() {
        return None;
    }
    Some(match g {
        Geometry::Points(p) => (p[0], None, 0.0),
        Geometry::Lines(l) => {
            let l = l.iter().max_by_key(|l| l.len())?;
            let len = geocore::geodesy::length(l);
            (*l.get(l.len() / 2)?, Some(b), len)
        }
        Geometry::Polygons(ps) => {
            let area: f64 = ps
                .iter()
                .map(|p| geocore::geodesy::ring_area(&p.outer))
                .sum();
            (inner_point(ps, b), Some(b), area)
        }
    })
}

/// The middle of the box when it lies inside, else the middle of the widest
/// chord on that latitude.
fn inner_point(ps: &[Polygon], b: BBox) -> Coord {
    let c = b.center();
    let mut xs: Vec<f64> = Vec::new();
    for ring in ps
        .iter()
        .flat_map(|p| std::iter::once(&p.outer).chain(&p.holes))
    {
        for i in 0..ring.len() {
            let (p, q) = (ring[i], ring[(i + 1) % ring.len()]);
            if (p.lat > c.lat) != (q.lat > c.lat) {
                let t =
                    (f64::from(c.lat) - f64::from(p.lat)) / (f64::from(q.lat) - f64::from(p.lat));
                xs.push(f64::from(p.lon) + t * (f64::from(q.lon) - f64::from(p.lon)));
            }
        }
    }
    xs.sort_by(f64::total_cmp);
    let x = f64::from(c.lon);
    let chords = || xs.as_chunks::<2>().0.iter();
    if chords().any(|s| s[0] <= x && x <= s[1]) {
        return c;
    }
    chords()
        .max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0])))
        .map_or(c, |s| Coord::new(((s[0] + s[1]) / 2.0) as i32, c.lat))
}

/// A point inside the largest polygon. A country may have islands on the
/// other side of the globe, and the middle of its box is then nowhere near.
pub fn inside_largest(ps: &[Polygon]) -> Option<Coord> {
    let area = |p: &&Polygon| geocore::geodesy::ring_area(&p.outer).abs();
    let p = ps.iter().max_by(|a, b| area(a).total_cmp(&area(b)))?;
    let b = BBox::of(p.outer.iter().copied());
    (!b.is_empty()).then(|| inner_point(std::slice::from_ref(p), b))
}

fn number(a: &Attrs, key: &str) -> f64 {
    let digits: String = a
        .get(key)
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_whitespace())
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    digits.parse().unwrap_or(0.0)
}

impl Part {
    fn take(&mut self, f: Feature) {
        self.features += 1;
        if let Some(list) = f.attrs.get("addr:postcode")
            && let Some((at, ..)) = anchor(&f.geometry)
        {
            let codes = list.split([';', ',', '/']).filter_map(text::postcode);
            self.postcodes.extend(codes.map(|c| (c, at, pack_id(f.id))));
        }
        let Some(layer) = f.class.layer() else {
            return;
        };
        match layer {
            Layer::Road => {
                if let Some(r) = road(&f, true) {
                    self.roads.push(r);
                }
            }
            Layer::Waterway if f.class != Class::DAM => {
                if let Some(r) = road(&f, false) {
                    self.waterways.push(r);
                }
            }
            Layer::Boundary => {
                let names = names(&f.attrs, false);
                let level = number(&f.attrs, "admin_level") as u8;
                if let Geometry::Polygons(polygons) = &f.geometry
                    && !names.is_empty()
                    && (2..=10).contains(&level)
                {
                    self.borders.push(Border {
                        id: pack_id(f.id),
                        level,
                        names: names.into(),
                        bbox: f.geometry.bbox(),
                        polygons: polygons.clone(),
                    });
                }
            }
            Layer::Place => self.places.extend(object(&f)),
            Layer::Building | Layer::Address => {
                self.address(&f);
                if f.class == Class::BUILDING {
                    // A building with a real name, not a number or a letter.
                    self.objects.extend(object(&f).filter(|o| {
                        o.names.iter().any(|(k, n)| {
                            k <= NAME_EN && n.chars().filter(|c| c.is_alphabetic()).count() >= 3
                        })
                    }));
                }
            }
            Layer::Poi => self.objects.extend(object(&f)),
            Layer::Rail => {}
            _ if f.class == Class::RIVER_AREA => {}
            _ if matches!(f.geometry, Geometry::Polygons(_)) => {
                self.objects
                    .extend(object(&f).filter(|o| !o.names.is_empty()));
            }
            _ => {}
        }
    }

    fn address(&mut self, f: &Feature) {
        let Some(numbers) = f.attrs.get("addr:housenumber") else {
            return;
        };
        let street = f.attrs.get("addr:street").filter(|s| !s.trim().is_empty());
        let place = f
            .attrs
            .get("addr:place")
            .or_else(|| f.attrs.get("addr:neighbourhood"))
            .filter(|s| !s.trim().is_empty());
        let Some(name) = street.or(place) else {
            self.homeless += 1;
            return;
        };
        let Some((at, bbox, _)) = anchor(&f.geometry) else {
            return;
        };
        let half = bbox.map_or([0; 2], |b| {
            let h = |a: i32, b: i32| ((i64::from(b) - i64::from(a)) / 200).clamp(0, 255) as u8;
            [h(b.min.lon, b.max.lon), h(b.min.lat, b.max.lat)]
        });
        let mut ring = match &f.geometry {
            Geometry::Polygons(p) => p[0].outer.clone(),
            _ => Vec::new(),
        };
        for n in numbers.split([';', ',']).map(str::trim) {
            if n.is_empty() || n.len() > 40 {
                continue;
            }
            let a = Address {
                id: pack_id(f.id),
                lon: at.lon,
                lat: at.lat,
                number: 0,
                street: 0,
                half,
                flags: if street.is_none() { IS_PLACE } else { 0 },
                rest: 0,
            };
            let ring = std::mem::take(&mut ring);
            self.addresses
                .push((a, n.to_owned(), name.trim().to_owned(), ring));
        }
    }
}

fn road(f: &Feature, with_ref: bool) -> Option<(Road, Names, Vec<Coord>)> {
    let names = names(&f.attrs, false);
    let refs = f
        .attrs
        .get("ref")
        .filter(|_| {
            with_ref
                && matches!(
                    f.class,
                    Class::MOTORWAY
                        | Class::TRUNK
                        | Class::PRIMARY
                        | Class::SECONDARY
                        | Class::TERTIARY
                )
        })
        .map(Into::into);
    if names.is_empty() && refs.is_none() {
        return None;
    }
    let line = match &f.geometry {
        Geometry::Lines(l) => l.iter().max_by_key(|l| l.len())?.clone(),
        Geometry::Polygons(p) => {
            let mut l = p.first()?.outer.clone();
            l.push(*l.first()?);
            l
        }
        Geometry::Points(_) => return None,
    };
    let road = Road {
        id: pack_id(f.id),
        class: f.class,
        names: 0,
        refs,
        line: 0,
        bbox: f.geometry.bbox(),
        length: geocore::geodesy::length(&line),
    };
    Some((road, names, line))
}

fn object(f: &Feature) -> Option<Object> {
    let a = &f.attrs;
    let names = names(a, f.class.layer() == Some(Layer::Poi));
    let categories: Box<[u16]> = lexicon::categories_of(f.class, a).map(|c| c.id).collect();
    if names.is_empty() && (categories.is_empty() || f.class == Class::BUS_STOP) {
        return None;
    }
    let (at, bbox, size) = anchor(&f.geometry)?;
    let text = |k: &str| -> Option<Box<str>> {
        a.get(k)
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 200)
            .map(Into::into)
    };
    let signs = Signs {
        class: f.class,
        // A landform of another body is a point with a diameter.
        size: if f.class.is_landform() {
            number(a, "diameter_m")
        } else {
            size
        },
        named: !names.is_empty(),
        population: number(a, "population"),
        capital: a.get("capital").is_some_and(|c| c == "yes" || c == "2"),
        known: a.get("wikidata").is_some(),
        translations: a
            .iter()
            .filter_map(|(k, _)| k.strip_prefix("name:"))
            .filter(|l| l.len() <= 3 && !matches!(*l, "kk" | "ru" | "en"))
            .count(),
        ele: number(a, "ele"),
    };
    Some(Object {
        id: pack_id(f.id),
        class: f.class,
        at,
        bbox,
        names: names.into(),
        categories,
        rank: match f.class.layer() {
            Some(Layer::Place) => super::place_rank(&signs),
            _ => super::object_rank(&signs),
        },
        population: signs.population,
        street: text("addr:street").or_else(|| text("addr:place")),
        house: text("addr:housenumber").filter(|h| h.len() <= 40),
    })
}
