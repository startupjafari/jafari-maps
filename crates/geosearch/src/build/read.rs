//! First pass: picks what search needs out of `features.jgf`.

use crate::format::*;
use crate::lexicon;
use crate::text;
use geocore::{Attrs, BBox, Class, Coord, Feature, Geometry, Layer, Polygon};
use geoformat::features::FeatureFile;
use rayon::prelude::*;
use std::collections::HashMap;

pub type Names = Vec<(u8, String)>;

/// A named object, or an unnamed one of a useful category.
pub struct Object {
    pub id: u64,
    pub class: Class,
    pub at: Coord,
    pub bbox: Option<BBox>,
    /// Square metres of polygons, metres of lines.
    pub size: f64,
    pub names: Names,
    pub categories: Vec<u16>,
    pub population: f64,
    pub capital: bool,
    pub known: bool,
    /// Languages beside our own that have a name for it: a sign of fame.
    pub translations: usize,
    pub ele: f64,
    pub street: Option<String>,
    pub house: Option<String>,
}

pub struct Border {
    pub id: u64,
    pub level: u8,
    pub names: Names,
    pub polygons: Vec<Polygon>,
    pub bbox: BBox,
}

pub struct Road {
    pub id: u64,
    pub class: Class,
    pub names: Names,
    pub refs: Option<String>,
    pub line: Vec<Coord>,
    pub bbox: BBox,
    pub length: f64,
}

/// One house number; strings are interned in [`Source::strings`].
#[derive(Clone, Copy)]
pub struct Address {
    pub id: u64,
    pub at: Coord,
    /// Half of the building box, in 1e-5 degree.
    pub half: [u8; 2],
    pub number: u32,
    pub street: u32,
    /// The street field holds `addr:place`.
    pub place: bool,
    /// Outer ring in [`Source::rings`].
    pub ring: (u32, u16),
}

#[derive(Default)]
pub struct Source {
    pub features: u64,
    pub places: Vec<Object>,
    pub objects: Vec<Object>,
    pub borders: Vec<Border>,
    pub roads: Vec<Road>,
    pub waterways: Vec<Road>,
    pub addresses: Vec<Address>,
    pub strings: Vec<String>,
    pub rings: Vec<Coord>,
    /// House numbers without a street or place.
    pub homeless: u64,
    pub postcodes: Vec<(String, Coord, u64)>,
}

#[derive(Default)]
struct Part {
    features: u64,
    places: Vec<Object>,
    objects: Vec<Object>,
    borders: Vec<Border>,
    roads: Vec<Road>,
    waterways: Vec<Road>,
    addresses: Vec<(Address, String, String, Vec<Coord>)>,
    homeless: u64,
    postcodes: Vec<(String, Coord, u64)>,
}

pub fn read(file: &FeatureFile, progress: &(dyn Fn(&str, f32) + Sync)) -> anyhow::Result<Source> {
    let mut out = Source::default();
    let mut interned: HashMap<String, u32> = HashMap::new();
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
            out.roads.extend(p.roads);
            out.waterways.extend(p.waterways);
            out.postcodes.extend(p.postcodes);
            let mut intern = |s: String| {
                *interned.entry(s).or_insert_with_key(|s| {
                    out.strings.push(s.clone());
                    out.strings.len() as u32 - 1
                })
            };
            for (mut a, number, street, ring) in p.addresses {
                a.number = intern(number);
                a.street = intern(street);
                if ring.len() <= usize::from(u16::MAX) {
                    a.ring = (out.rings.len() as u32, ring.len() as u16);
                    out.rings.extend(ring);
                }
                out.addresses.push(a);
            }
        }
        progress("read", (start + step).min(blocks) as f32 / blocks as f32);
    }
    Ok(out)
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
                        names,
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
                            *k <= NAME_EN && n.chars().filter(|c| c.is_alphabetic()).count() >= 3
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
                at,
                half,
                number: 0,
                street: 0,
                place: street.is_none(),
                ring: (0, 0),
            };
            let ring = std::mem::take(&mut ring);
            self.addresses
                .push((a, n.to_owned(), name.trim().to_owned(), ring));
        }
    }
}

fn road(f: &Feature, with_ref: bool) -> Option<Road> {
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
        .map(str::to_owned);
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
    Some(Road {
        id: pack_id(f.id),
        class: f.class,
        names,
        refs,
        bbox: f.geometry.bbox(),
        length: geocore::geodesy::length(&line),
        line,
    })
}

fn object(f: &Feature) -> Option<Object> {
    let a = &f.attrs;
    let names = names(a, f.class.layer() == Some(Layer::Poi));
    let categories: Vec<u16> = lexicon::categories_of(f.class, a).map(|c| c.id).collect();
    if names.is_empty() && (categories.is_empty() || f.class == Class::BUS_STOP) {
        return None;
    }
    let (at, bbox, size) = anchor(&f.geometry)?;
    let text = |k: &str| {
        a.get(k)
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 200)
            .map(str::to_owned)
    };
    Some(Object {
        id: pack_id(f.id),
        class: f.class,
        at,
        bbox,
        size,
        names,
        categories,
        population: number(a, "population"),
        capital: a.get("capital").is_some_and(|c| c == "yes" || c == "2"),
        known: a.get("wikidata").is_some(),
        translations: a
            .iter()
            .filter_map(|(k, _)| k.strip_prefix("name:"))
            .filter(|l| l.len() <= 3 && !matches!(*l, "kk" | "ru" | "en"))
            .count(),
        ele: number(a, "ele"),
        street: text("addr:street").or_else(|| text("addr:place")),
        house: text("addr:housenumber").filter(|h| h.len() <= 40),
    })
}
