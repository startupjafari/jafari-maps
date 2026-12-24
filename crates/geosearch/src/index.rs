//! An opened index: section views, names and address lines.

use crate::api::{Hit, box_degrees, degrees, id_text};
use crate::area::{AreaHead, Areas};
use crate::dict::Dict;
use crate::format::*;
use crate::lexicon;
use crate::table::Table;
use geocore::varint::{Corrupt, Cursor};
use geocore::{Class, Coord, Layer};
use geoformat::{Container, FileKind, Result};
use std::path::Path;

/// An open `search.jgf`. The file is mapped and read in place; the index is
/// `Send + Sync` and needs no locks.
pub struct SearchIndex {
    file: Container,
}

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
}

impl SearchIndex {
    pub fn open(path: &Path) -> Result<Self> {
        Self::new(Container::open(path, FileKind::Search)?)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        Self::new(Container::from_bytes(bytes, FileKind::Search)?)
    }

    fn new(file: Container) -> Result<Self> {
        let this = Self { file };
        this.view()?;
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
        self.view().map_or(0, |v| v.docs.len())
    }

    pub(crate) fn view(&self) -> Result<View<'_>> {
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

    pub fn name_of(&self, i: u32, lang: usize) -> Result<String> {
        self.name(&self.record(i)?, self.class(i), lang)
    }

    /// Everything above the object, nearest first: "улица Абая 10,
    /// Бостандыкский район, Алматы".
    pub fn address(&self, i: u32, zone: u32, house: Option<&str>, lang: usize) -> Result<String> {
        self.line(self.class(i), self.ancestors(i), zone, house, lang)
    }

    /// The same for something of class `own` that stands under `above`.
    pub fn line(
        &self,
        own: Class,
        above: impl Iterator<Item = u32>,
        mut zone: u32,
        mut house: Option<&str>,
        lang: usize,
    ) -> Result<String> {
        let mut parts: Vec<String> = Vec::new();
        let mut town = own == Class::CITY;
        for a in above {
            let class = self.class(a);
            if town && class == Class::DISTRICT || class == Class::COUNTRY && !parts.is_empty() {
                continue;
            }
            // Regions add nothing to a big city.
            if town && own != Class::CITY && class == Class::REGION {
                continue;
            }
            if zone != NONE && is_settlement(class) {
                parts.push(self.name_of(zone, lang)?);
                zone = NONE;
            }
            let mut name = self.name_of(a, lang)?;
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

pub(crate) fn class_name(c: Class) -> String {
    c.info().map_or("unknown", |i| i.name).to_owned()
}

pub(crate) fn metres(a: Coord, b: Coord) -> f64 {
    (geocore::geodesy::haversine(a, b) * 10.0).round() / 10.0
}

pub(crate) fn round(score: f32) -> f64 {
    (f64::from(score.clamp(0.0, 1.0)) * 1000.0).round() / 1000.0
}
