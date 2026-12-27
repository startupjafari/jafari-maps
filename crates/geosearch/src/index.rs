//! An opened index: section views, names and address lines.

use crate::api::{Hit, box_degrees, degrees, id_text};
use crate::area::{AreaHead, Areas, Border};
use crate::dict::Dict;
use crate::format::*;
use crate::lexicon;
use crate::table::Table;
use crate::text;
use geocore::varint::{Corrupt, Cursor};
use geocore::{Class, Coord, FeatureId, Layer};
use geoformat::{Container, FileKind, Result};
use std::path::Path;
use std::sync::OnceLock;

/// An open `search.jgf`. The file is mapped and read in place; the index is
/// `Send + Sync` and needs no locks.
pub struct SearchIndex {
    file: Container,
    /// Found when somebody asks for the first time.
    units: OnceLock<Vec<Unit>>,
}

/// A region whose border was given to a settlement of the same name when the
/// index was built: "Illinois" to the hamlet "Illinois City". `build` does so
/// no more, but in older files the two are told apart here.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Unit {
    pub doc: u32,
    /// The middle of the region; the document stands in the settlement.
    pub at: Coord,
}

/// No village has a border this long from corner to corner, metres.
pub(crate) const UNIT_SIZE: f64 = 100_000.0;
/// The importance of a region, as `build` gives it.
pub(crate) const UNIT_RANK: u16 = 61_602;

/// A hit that still knows where it came from.
pub(crate) struct Answer {
    pub hit: Hit,
    pub doc: u32,
    pub what: What,
    /// Place in a merged list, when it is not the score.
    pub strength: Option<f64>,
}

pub(crate) enum What {
    /// The number as mapped.
    House(String),
    Crossing,
    Street,
    Object,
    /// A settlement or a unit above it.
    Area,
    /// The coordinate that was asked for.
    Point,
}

/// All sections with their types.
#[derive(Clone, Copy)]
pub(crate) struct View<'a> {
    pub docs: &'a [Doc],
    pub records: Table<'a>,
    pub strings: &'a [u8],
    pub dict: Dict<'a>,
    pub postings: Table<'a>,
    pub houses: Table<'a>,
    pub crossings: Table<'a>,
    pub cell_keys: &'a [u32],
    pub cells: Table<'a>,
    pub areas: Areas<'a>,
    pub places: &'a [Place],
    pub postcodes: &'a [Postcode],
    /// Sorted by document.
    pub units: &'a [Unit],
}

impl SearchIndex {
    pub fn open(path: &Path) -> Result<Self> {
        Self::new(Container::open(path, FileKind::Search)?)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        Self::new(Container::from_bytes(bytes, FileKind::Search)?)
    }

    fn new(file: Container) -> Result<Self> {
        let this = Self {
            file,
            units: OnceLock::new(),
        };
        this.plain_view()?;
        Ok(this)
    }

    /// Checks every section checksum; run once after a copy or download.
    pub fn verify(&self) -> Result<()> {
        self.file.verify()
    }

    /// The JSON given to [`crate::build`].
    pub fn meta(&self) -> Result<String> {
        Ok(String::from_utf8_lossy(&self.file.section(META)?).into_owned())
    }

    pub fn document_count(&self) -> usize {
        self.plain_view().map_or(0, |v| v.docs.len())
    }

    /// The border of a hit of this index; `None`: it has none on the map.
    pub fn border(&self, id: FeatureId) -> Result<Option<Border<'_>>> {
        let v = self.plain_view()?;
        let id = pack_id(id);
        let mut heads = Vec::new();
        for h in v.areas.heads {
            if v.record(h.doc)?.id == id {
                heads.push(h);
            }
        }
        Ok(Border::new(v.areas, heads))
    }

    pub(crate) fn view(&self) -> Result<View<'_>> {
        let mut v = self.plain_view()?;
        // What is damaged is reported by those who need it.
        let units = self
            .units
            .get_or_init(|| v.find_units().unwrap_or_default());
        v.units = units;
        Ok(v)
    }

    /// [`SearchIndex::view`] that does not look for units if nobody has: that
    /// is some waits for the disk, too many for a promise.
    pub(crate) fn quick_view(&self) -> Result<View<'_>> {
        let mut v = self.plain_view()?;
        v.units = self.units.get().map_or(&[], Vec::as_slice);
        Ok(v)
    }

    /// The sections as they are in the file.
    fn plain_view(&self) -> Result<View<'_>> {
        let f = &self.file;
        let table = |t: [[u8; 4]; 2]| -> Result<Table<'_>> {
            Ok(Table {
                offsets: f.array(t[0])?,
                data: f.raw(t[1])?,
            })
        };
        Ok(View {
            docs: f.array(DOCS)?,
            records: table(RECORDS)?,
            strings: f.raw(STRINGS)?,
            dict: Dict::new(f.raw(DICT)?)?,
            postings: table(POSTINGS)?,
            houses: table(HOUSES)?,
            crossings: table(CROSSINGS)?,
            cell_keys: f.array(CELL_KEYS)?,
            cells: table(CELLS)?,
            areas: Areas {
                heads: f.array::<AreaHead>(AREA_HEADS)?,
                buckets: f.array(AREA_BUCKETS)?,
                edges: f.array(AREA_EDGES)?,
            },
            places: f.array(PLACES)?,
            postcodes: match f.has(POSTCODES) {
                true => f.array(POSTCODES)?,
                false => &[],
            },
            units: &[],
        })
    }
}

/// 0 — kk, 1 — ru, 2 — en, 3 — local names.
pub(crate) fn lang_index(lang: &str) -> usize {
    match lang.get(..2).unwrap_or("") {
        "kk" | "kz" => 0,
        "ru" => 1,
        "en" => 2,
        _ => 3,
    }
}

pub(crate) fn is_settlement(c: Class) -> bool {
    matches!(
        c,
        Class::CITY | Class::TOWN | Class::VILLAGE | Class::HAMLET
    )
}

impl<'a> View<'a> {
    pub fn doc(&self, i: u32) -> Result<&'a Doc> {
        Ok(self
            .docs
            .get(i as usize)
            .ok_or(Corrupt("document number"))?)
    }

    pub fn class(&self, i: u32) -> Class {
        Class(self.docs.get(i as usize).map_or(0, |d| d.class))
    }

    pub fn record(&self, i: u32) -> Result<Record> {
        Ok(Record::decode(self.records.get(u64::from(i))?)?)
    }

    pub fn string(&self, at: u64) -> Result<&'a str> {
        let raw = usize::try_from(at)
            .ok()
            .and_then(|a| self.strings.get(a..))
            .ok_or(Corrupt("string offset"))?;
        Ok(Cursor::new(raw).str()?)
    }

    /// The documents above `i`: street, suburb, town, district, region...
    pub fn ancestors(self, i: u32) -> impl Iterator<Item = u32> + 'a {
        let mut at = i;
        // Bounded: a damaged file may contain a loop.
        (0..8).map_while(move |_| {
            at = self.docs.get(at as usize)?.parent;
            (at != NONE).then_some(at)
        })
    }

    /// The name in the wanted language, else the local one, else what the
    /// object is.
    pub fn name(&self, r: &Record, class: Class, lang: usize) -> Result<String> {
        let get = |k: u8| r.names.iter().find(|n| n.0 == k).map(|n| n.1);
        let own = (lang < 3).then(|| get(lang as u8 + 1)).flatten();
        let any = || r.names.first().map(|n| n.1);
        match own
            .or_else(|| get(NAME))
            .or_else(|| get(NAME_BRAND))
            .or_else(any)
        {
            Some(at) => Ok(self.string(at)?.to_owned()),
            None => Ok(lexicon::label(class, if lang == 3 { 0 } else { lang })
                .unwrap_or("")
                .to_owned()),
        }
    }

    fn find_units(&self) -> Result<Vec<Unit>> {
        let mut out: Vec<Unit> = Vec::new();
        for h in self.areas.heads.iter().filter(|h| matches!(h.level, 3 | 4)) {
            let b = h.bbox();
            let class = self.class(h.doc);
            if metres(b.min, b.max) < UNIT_SIZE
                || !is_settlement(class)
                || out.iter().any(|u| u.doc == h.doc)
            {
                continue;
            }
            // «Алматы» and "New York" are what their borders say; a town or a
            // city is doubted only when it adds a word to the name.
            let small = matches!(class, Class::VILLAGE | Class::HAMLET);
            if small || self.region_beside(&self.record(h.doc)?)?.is_some() {
                out.push(Unit {
                    doc: h.doc,
                    at: b.center(),
                });
            }
        }
        out.sort_by_key(|u| u.doc);
        Ok(out)
    }

    /// The first name without the word that the settlement adds: "Kansas" of
    /// "Kansas City".
    fn region_beside(&self, r: &Record) -> Result<Option<&'a str>> {
        let Some(own) = r.names.iter().find(|n| n.0 == NAME) else {
            return Ok(None);
        };
        let own = text::analyze(self.string(own.1)?);
        if own.kinds == 0 {
            return Ok(None);
        }
        for (_, at) in r.names.iter().filter(|n| n.0 == NAME_ALT) {
            let name = self.string(*at)?;
            let other = text::analyze(name);
            if other.kinds == 0 && other.content() == own.content() {
                return Ok(Some(name));
            }
        }
        Ok(None)
    }

    pub fn unit(&self, doc: u32) -> Option<&'a Unit> {
        let i = self.units.binary_search_by_key(&doc, |u| u.doc).ok()?;
        self.units.get(i)
    }

    /// Is the region meant, when `doc` stands above something at `at`? Not in
    /// the settlement itself; another settlement is never a part of it.
    pub fn is_unit_for(&self, doc: u32, at: Coord, settled: bool) -> bool {
        let reach = match self.class(doc) {
            Class::CITY => 25_000.0,
            Class::TOWN => 8_000.0,
            Class::VILLAGE => 4_000.0,
            _ => 2_000.0,
        };
        self.unit(doc).is_some()
            && (settled
                || self
                    .docs
                    .get(doc as usize)
                    .is_none_or(|d| metres(d.coord(), at) > reach))
    }

    /// The name of the region of [`Unit`]. Its languages were not kept: the
    /// names stand in the order local, Kazakh, Russian, English, other, and
    /// those that the settlement has too are not repeated.
    pub fn unit_name(&self, r: &Record, lang: usize) -> Result<String> {
        let mut names: Vec<&str> = Vec::new();
        for (_, at) in r.names.iter().filter(|n| n.0 == NAME_ALT) {
            names.push(self.string(*at)?);
        }
        let own = |kind: u8| {
            let at = r.names.iter().find(|n| n.0 == kind);
            at.map(|n| self.string(n.1)).transpose()
        };
        let own_name = own(NAME)?.unwrap_or("");
        let local = match (self.region_beside(r)?, names.first()) {
            (Some(n), _) => n,
            // «Краснодарский край» around the village «Кубань», but «Морелос»
            // is a translation: the region is called like the village Morelos.
            (None, Some(n)) if own_name.is_empty() || script(n) == script(own_name) => n,
            _ => own_name,
        };
        let written = |wanted: u32| {
            let fits = |n: &&str| !n.ends_with('.') && script(n) == wanted;
            std::iter::once(local)
                .chain(names.iter().copied())
                .find(fits)
        };
        let name = match lang {
            0 | 1 => written(script("а")).or(own(NAME_RU)?),
            2 => written(script("a")).or(own(NAME_EN)?),
            _ => None,
        };
        Ok(name.unwrap_or(local).to_owned())
    }

    /// A hit for the region of [`Unit`].
    pub fn unit_hit(&self, u: &Unit, lang: usize, from: Option<Coord>, score: f32) -> Result<Hit> {
        let r = self.record(u.doc)?;
        let above = self.ancestors(u.doc);
        Ok(Hit {
            id: id_text(unpack_id(r.id)),
            class: class_name(Class::REGION),
            name: self.unit_name(&r, lang)?,
            address: self.line(Class::REGION, u.at, above, NONE, None, lang)?,
            position: degrees(u.at),
            bbox: r.bbox.map(box_degrees),
            distance: from.map(|f| metres(f, u.at)),
            score: round(score),
            source: None,
        })
    }

    pub fn name_of(&self, i: u32, lang: usize) -> Result<String> {
        self.name(&self.record(i)?, self.class(i), lang)
    }

    /// Everything above the object, nearest first: "улица Абая 10,
    /// Бостандыкский район, Алматы".
    pub fn address(&self, i: u32, zone: u32, house: Option<&str>, lang: usize) -> Result<String> {
        let at = self.doc(i)?.coord();
        self.line(self.class(i), at, self.ancestors(i), zone, house, lang)
    }

    /// The same for something of class `own` at `at` that stands under `above`.
    pub fn line(
        &self,
        own: Class,
        at: Coord,
        above: impl Iterator<Item = u32>,
        mut zone: u32,
        mut house: Option<&str>,
        lang: usize,
    ) -> Result<String> {
        let mut parts: Vec<String> = Vec::new();
        let mut town = own == Class::CITY;
        let mut settled = is_settlement(own);
        for a in above {
            let unit = self.is_unit_for(a, at, settled);
            let class = if unit { Class::REGION } else { self.class(a) };
            settled |= is_settlement(class);
            if town && class == Class::DISTRICT || class == Class::COUNTRY && !parts.is_empty() {
                continue;
            }
            // Regions add nothing to a big city.
            if town && own != Class::CITY && class == Class::REGION {
                continue;
            }
            if zone != NONE && (unit || is_settlement(class)) {
                parts.push(self.name_of(zone, lang)?);
                zone = NONE;
            }
            let mut name = match unit {
                true => self.unit_name(&self.record(a)?, lang)?,
                false => self.name_of(a, lang)?,
            };
            if let Some(h) = house.take() {
                name = format!("{name} {h}");
            }
            town |= class == Class::CITY;
            parts.push(name);
        }
        parts.retain(|p| !p.is_empty());
        parts.dedup();
        Ok(parts.join(", "))
    }

    /// The town district around a point that belongs to the address of `i`;
    /// a long street itself crosses several.
    pub fn zone_at(&self, i: u32, at: Coord) -> u32 {
        self.ancestors(i)
            .find(|a| is_settlement(self.class(*a)))
            .map_or(NONE, |town| self.zone_of(town, at))
    }

    /// The district of the settlement `town` around a point.
    pub fn zone_of(&self, town: u32, at: Coord) -> u32 {
        self.areas
            .at(at)
            .filter(|h| h.level <= MAX_ZONE_LEVEL && self.class(h.doc) == Class::DISTRICT)
            .filter(|h| {
                self.docs
                    .get(h.doc as usize)
                    .is_some_and(|d| d.parent == town)
            })
            .max_by_key(|h| h.level)
            .map_or(NONE, |h| h.doc)
    }

    /// A hit for the document itself.
    pub fn hit(&self, i: u32, lang: usize, from: Option<Coord>, score: f32) -> Result<Hit> {
        let d = self.doc(i)?;
        let r = self.record(i)?;
        let class = Class(d.class);
        let house = r.house.map(|h| self.string(h)).transpose()?;
        Ok(Hit {
            id: id_text(unpack_id(r.id)),
            class: class_name(class),
            name: self.name(&r, class, lang)?,
            address: self.address(i, d.zone, house, lang)?,
            position: degrees(d.coord()),
            bbox: r.bbox.map(box_degrees),
            distance: from.map(|f| metres(f, d.coord())),
            score: round(score),
            source: None,
        })
    }

    /// A hit for a house on the street or in the place `street`.
    pub fn house_hit(
        &self,
        street: u32,
        house: &RawHouse,
        lang: usize,
        from: Option<Coord>,
        score: f32,
    ) -> Result<Hit> {
        let id = unpack_id(house.id);
        // Other sources deliver address points, outlines come from OSM.
        let point = matches!(
            id.kind(),
            geocore::SourceKind::Node | geocore::SourceKind::Other
        );
        Ok(Hit {
            id: id_text(id),
            class: class_name(if point {
                Class::HOUSE_NUMBER
            } else {
                Class::BUILDING
            }),
            name: format!("{} {}", self.name_of(street, lang)?, house.label()),
            address: self.address(street, self.zone_at(street, house.at), None, lang)?,
            position: degrees(house.at),
            bbox: None,
            distance: from.map(|f| metres(f, house.at)),
            score: round(score),
            source: None,
        })
    }

    pub fn house_answer(
        &self,
        street: u32,
        house: &RawHouse,
        lang: usize,
        from: Option<Coord>,
        score: f32,
    ) -> Result<Answer> {
        Ok(Answer {
            hit: self.house_hit(street, house, lang, from, score)?,
            doc: street,
            what: What::House(house.label()),
            strength: None,
        })
    }

    /// The house number `index` of a street.
    pub fn house(&self, street: u32, index: u32) -> Result<Option<RawHouse<'a>>> {
        let Some(list) = self.record(street)?.houses else {
            return Ok(None);
        };
        let house = HouseIter::new(self.houses.get(list)?).nth(index as usize);
        Ok(house.transpose()?)
    }

    pub fn is_road(&self, i: u32) -> bool {
        self.class(i).layer() == Some(Layer::Road)
    }
}

/// A number for the writing of a name, by its first letter.
fn script(name: &str) -> u32 {
    match name.chars().find(|c| c.is_alphabetic()).map(u32::from) {
        None => 0,
        Some(0..=0x24f | 0x1e00..=0x1eff) => 1,
        Some(0x400..=0x52f) => 2,
        // Chinese characters and both kinds of kana.
        Some(0x3000..=0x9fff) => 3,
        Some(c) => c >> 7,
    }
}

pub(crate) fn class_name(c: Class) -> String {
    c.info().map_or("unknown", |i| i.name).to_owned()
}

pub(crate) fn metres(a: Coord, b: Coord) -> f64 {
    (geocore::geodesy::haversine(a, b) * 10.0).round() / 10.0
}

pub(crate) fn round(score: f32) -> f64 {
    (f64::from(score.clamp(0.0, 1.0)) * 1000.0).round() / 1000.0
}
