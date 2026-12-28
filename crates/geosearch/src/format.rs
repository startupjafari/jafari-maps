//! Sections of `search.jgf`; the layout is described in `docs/SEARCH.md`.

use geocore::varint::{self, Corrupt, Cursor};
use geocore::{BBox, Coord, FeatureId, SourceKind};

pub const META: [u8; 4] = *b"META";
pub const DOCS: [u8; 4] = *b"DOCS";
pub const RECORDS: [[u8; 4]; 2] = [*b"RECO", *b"RECD"];
pub const STRINGS: [u8; 4] = *b"STRS";
pub const DICT: [u8; 4] = *b"DICT";
pub const POSTINGS: [[u8; 4]; 2] = [*b"PSTO", *b"PSTD"];
pub const HOUSES: [[u8; 4]; 2] = [*b"HSEO", *b"HSED"];
pub const CROSSINGS: [[u8; 4]; 2] = [*b"XNGO", *b"XNGD"];
pub const CELL_KEYS: [u8; 4] = *b"CELK";
pub const CELLS: [[u8; 4]; 2] = [*b"CELO", *b"CELD"];
pub const AREA_HEADS: [u8; 4] = *b"AHED";
pub const AREA_BUCKETS: [u8; 4] = *b"ABKT";
pub const AREA_EDGES: [u8; 4] = *b"AEDG";
pub const PLACES: [u8; 4] = *b"PLCS";
/// Absent in files written before postcodes were indexed.
pub const POSTCODES: [u8; 4] = *b"POST";

pub const NONE: u32 = u32::MAX;

/// The part of a document that ranking reads for every candidate.
/// Documents are numbered by falling importance.
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct Doc {
    pub lon: i32,
    pub lat: i32,
    /// Next document up the address: street, town, district, region, country.
    pub parent: u32,
    /// Town district or suburb around it, when known.
    pub zone: u32,
    pub class: u16,
    /// Importance, 0..=65535.
    pub rank: u16,
}

impl Doc {
    pub fn coord(&self) -> Coord {
        Coord::new(self.lon, self.lat)
    }
}

/// A postcode and where it is mostly used; sorted by `code`.
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct Postcode {
    /// See [`crate::text::postcode`]; padded with zeros.
    pub code: [u8; 12],
    pub lon: i32,
    pub lat: i32,
    /// The settlement or region.
    pub doc: u32,
    /// West, south, east, north of the middle nine tenths.
    pub bbox: [i32; 4],
    /// Packed id of the object at `lon`, `lat`, low half first.
    pub id: [u32; 2],
}

/// Deepest border that is a district of a town; below are rural okrugs.
pub const MAX_ZONE_LEVEL: u32 = 7;

/// A town or village as a point with an assumed radius.
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct Place {
    pub lat: i32,
    pub lon: i32,
    pub doc: u32,
    /// Metres.
    pub radius: u32,
}

/// The widest `Place::radius`; bounds the search window.
pub const MAX_RADIUS: f64 = 25_000.0;

/// A village inside the border of a city (the border covers the villages the
/// city governs) takes the points within this share of its radius, and all of
/// it far from the city.
const NESTED: f64 = 0.6;

/// The settlement of a point. `around` is the one whose border contains it;
/// `border` tells which other settlements have a border: that border does not
/// contain the point, so they are only the last resort.
pub fn settlement_at(
    places: &[Place],
    p: Coord,
    around: Option<u32>,
    border: &dyn Fn(u32) -> bool,
) -> Option<u32> {
    let near = nearest_place(places, p, &|d| Some(d) == around || !border(d));
    match (around, near) {
        (Some(town), Some((ratio, doc)))
            if ratio < NESTED
                // The city itself is too far to claim the point.
                || nearest_place(places, p, &|d| d == town).is_none() =>
        {
            Some(doc)
        }
        (Some(town), _) => Some(town),
        (None, Some((_, doc))) => Some(doc),
        (None, None) => nearest_place(places, p, &|_| true).map(|n| n.1),
    }
}

/// The smallest ratio of distance to radius, at most one. `places` are
/// sorted by latitude.
fn nearest_place(places: &[Place], p: Coord, fits: &dyn Fn(u32) -> bool) -> Option<(f64, u32)> {
    let window = (MAX_RADIUS / 11_000.0 * 1e6) as i32; // 1e-7 degrees
    let from = places.partition_point(|x| x.lat < p.lat.saturating_sub(window));
    let k = p.lat_deg().to_radians().cos();
    let mut best = (1.0f64, None);
    for x in &places[from..] {
        if x.lat > p.lat.saturating_add(window) {
            break;
        }
        let dy = (f64::from(x.lat) - f64::from(p.lat)) * METRES;
        let dx = (f64::from(x.lon) - f64::from(p.lon)) * METRES * k;
        let ratio = dx.hypot(dy) / f64::from(x.radius.max(1));
        if ratio < best.0 && fits(x.doc) {
            best = (ratio, Some(x.doc));
        }
    }
    best.1.map(|doc| (best.0, doc))
}

/// Metres in 1e-7 degree of latitude.
pub const METRES: f64 = 0.011_119_5;

// Kinds of names in a record.
pub const NAME: u8 = 0;
pub const NAME_KK: u8 = 1;
pub const NAME_RU: u8 = 2;
pub const NAME_EN: u8 = 3;
pub const NAME_ALT: u8 = 4;
pub const NAME_BRAND: u8 = 5;
/// A name in a language that is not shown, only found.
pub const NAME_OTHER: u8 = 6;

// Fields of a posting; the low four bits are the number of words in the name.
pub const FIELD_NAME: u8 = 0;
pub const FIELD_ALT: u8 = 1 << 4;
pub const FIELD_BRAND: u8 = 2 << 4;
/// Two neighbouring words written together.
pub const FIELD_JOINED: u8 = 3 << 4;
pub const FIELD_CATEGORY: u8 = 4 << 4;

pub fn pack_id(id: FeatureId) -> u64 {
    id.source_id() << 2 | id.kind() as u64
}

pub fn unpack_id(v: u64) -> FeatureId {
    let kind = match v & 3 {
        0 => SourceKind::Node,
        1 => SourceKind::Way,
        2 => SourceKind::Relation,
        _ => SourceKind::Other,
    };
    FeatureId::new(kind, v >> 2)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Record {
    pub id: u64,
    /// Kind and offset of the string.
    pub names: Vec<(u8, u64)>,
    pub bbox: Option<BBox>,
    /// House number of an organisation: offset of the string.
    pub house: Option<u64>,
    pub houses: Option<u64>,
    pub crossings: Option<u64>,
}

impl Record {
    pub fn encode(&self) -> Vec<u8> {
        let mut o = Vec::with_capacity(32);
        varint::put(&mut o, self.id);
        let mut flags = 0u8;
        for (i, set) in [
            self.bbox.is_some(),
            self.house.is_some(),
            self.houses.is_some(),
            self.crossings.is_some(),
        ]
        .into_iter()
        .enumerate()
        {
            flags |= u8::from(set) << i;
        }
        o.push(flags);
        if let Some(b) = self.bbox {
            for v in [b.min.lon, b.min.lat, b.max.lon, b.max.lat] {
                o.extend_from_slice(&v.to_le_bytes());
            }
        }
        for v in [self.house, self.houses, self.crossings]
            .into_iter()
            .flatten()
        {
            varint::put(&mut o, v);
        }
        for (k, s) in &self.names {
            varint::put(&mut o, s << 3 | u64::from(*k));
        }
        o
    }

    pub fn decode(raw: &[u8]) -> Result<Self, Corrupt> {
        let mut c = Cursor::new(raw);
        let id = c.varint()?;
        let flags = c.u8()?;
        let bbox = if flags & 1 != 0 {
            let mut v = || c.u32().map(|v| v as i32);
            Some(BBox {
                min: Coord::new(v()?, v()?),
                max: Coord::new(v()?, v()?),
            })
        } else {
            None
        };
        let mut opt = |bit: u8| (flags & bit != 0).then(|| c.varint()).transpose();
        let (house, houses, crossings) = (opt(2)?, opt(4)?, opt(8)?);
        let mut names = Vec::with_capacity(6);
        while !c.is_empty() {
            let v = c.varint()?;
            names.push(((v & 7) as u8, v >> 3));
        }
        Ok(Self {
            id,
            names,
            bbox,
            house,
            houses,
            crossings,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct House<'a> {
    pub lead: u32,
    /// The number as mapped.
    pub label: std::borrow::Cow<'a, str>,
    pub id: u64,
    pub at: Coord,
}

/// Houses sorted by `lead`.
pub fn encode_houses(houses: &[House]) -> Vec<u8> {
    let mut o = Vec::new();
    let (mut lead, mut id, mut at) = (0u32, 0u64, Coord::default());
    for h in houses {
        varint::put(&mut o, u64::from(h.lead - lead));
        lead = h.lead;
        // Most labels are the number itself or start with it.
        match h.label.strip_prefix(lead.to_string().as_str()) {
            Some(rest) => {
                varint::put(&mut o, (rest.len() as u64) << 1);
                o.extend_from_slice(rest.as_bytes());
            }
            None => {
                varint::put(&mut o, (h.label.len() as u64) << 1 | 1);
                o.extend_from_slice(h.label.as_bytes());
            }
        }
        varint::put_signed(&mut o, h.id.wrapping_sub(id) as i64);
        id = h.id;
        varint::put_signed(&mut o, i64::from(h.at.lon) - i64::from(at.lon));
        varint::put_signed(&mut o, i64::from(h.at.lat) - i64::from(at.lat));
        at = h.at;
    }
    o
}

/// Reads houses one by one, without allocation for plain numbers.
pub struct HouseIter<'a> {
    c: Cursor<'a>,
    lead: u32,
    id: u64,
    at: (i64, i64),
}

/// A house before its label is put together.
pub struct RawHouse<'a> {
    pub lead: u32,
    pub rest: &'a [u8],
    pub whole: bool,
    pub id: u64,
    pub at: Coord,
}

impl<'a> RawHouse<'a> {
    pub fn label(&self) -> String {
        let rest = String::from_utf8_lossy(self.rest);
        if self.whole {
            rest.into_owned()
        } else {
            format!("{}{rest}", self.lead)
        }
    }
}

impl<'a> HouseIter<'a> {
    pub fn new(raw: &'a [u8]) -> Self {
        Self {
            c: Cursor::new(raw),
            lead: 0,
            id: 0,
            at: (0, 0),
        }
    }

    fn read(&mut self) -> Result<RawHouse<'a>, Corrupt> {
        let c = &mut self.c;
        self.lead = self.lead.wrapping_add(c.varint()? as u32);
        let n = c.varint()?;
        let rest = c.take(usize::try_from(n >> 1).unwrap_or(usize::MAX))?;
        self.id = self.id.wrapping_add(c.signed()? as u64);
        self.at.0 = self.at.0.wrapping_add(c.signed()?);
        self.at.1 = self.at.1.wrapping_add(c.signed()?);
        Ok(RawHouse {
            lead: self.lead,
            rest,
            whole: n & 1 == 1,
            id: self.id,
            at: Coord::new(self.at.0 as i32, self.at.1 as i32),
        })
    }
}

impl<'a> Iterator for HouseIter<'a> {
    type Item = Result<RawHouse<'a>, Corrupt>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.c.is_empty() {
            return None;
        }
        let r = self.read();
        if r.is_err() {
            self.c = Cursor::new(&[]);
        }
        Some(r)
    }
}

/// Grid of the reverse index: 2^16 columns by 2^15 rows of 0.0055 degrees.
pub const CELL: i64 = 54_932; // 1e-7 degrees

pub fn cell_of(c: Coord) -> (u32, u32) {
    (
        ((i64::from(c.lon) + 1_800_000_000) / CELL) as u32,
        ((i64::from(c.lat) + 900_000_000) / CELL) as u32,
    )
}

pub fn cell_key((x, y): (u32, u32)) -> u32 {
    y << 16 | x & 0xffff
}

pub fn cell_origin(key: u32) -> Coord {
    let f = |v: u32, off: i64| (i64::from(v) * CELL - off).clamp(-1_800_000_000, 1_800_000_000);
    Coord::new(
        f(key & 0xffff, 1_800_000_000) as i32,
        f(key >> 16, 900_000_000) as i32,
    )
}

/// Longest piece of a street kept in one cell, so that a piece never lies
/// farther than half of this from its cell.
pub const MAX_PIECE: f64 = 200.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_and_houses_round_trip() {
        let r = Record {
            id: pack_id(FeatureId::new(SourceKind::Relation, 77)),
            names: vec![(NAME, 0), (NAME_RU, 1 << 33)],
            bbox: Some(BBox::of([Coord::new(-5, 6), Coord::new(7, 8)])),
            house: Some(3),
            houses: None,
            crossings: Some(500),
        };
        let raw = r.encode();
        assert_eq!(Record::decode(&raw).unwrap(), r);
        for n in 0..raw.len() {
            let _ = Record::decode(&raw[..n]);
        }
        let h = |lead, label: &str, id, lon| House {
            lead,
            label: label.to_owned().into(),
            id,
            at: Coord::new(lon, -lon),
        };
        let list = [
            h(1, "1", 9, 5),
            h(10, "10/2", 4, 3),
            h(10, "№10", u64::MAX, -4),
        ];
        let raw = encode_houses(&list);
        let got: Vec<_> = HouseIter::new(&raw)
            .map(|h| {
                let h = h.unwrap();
                (h.lead, h.label(), h.id, h.at)
            })
            .collect();
        for (a, b) in got.iter().zip(&list) {
            assert_eq!(*a, (b.lead, b.label.to_string(), b.id, b.at));
        }
        for n in 0..raw.len() {
            HouseIter::new(&raw[..n]).for_each(drop);
        }
    }

    #[test]
    fn cells() {
        for (lon, lat) in [(-180.0, -90.0), (76.9, 43.2), (180.0, 90.0)] {
            let c = Coord::from_degrees(lon, lat);
            let o = cell_origin(cell_key(cell_of(c)));
            assert!((i64::from(c.lon) - i64::from(o.lon)).abs() <= CELL, "{o:?}");
            assert!((i64::from(c.lat) - i64::from(o.lat)).abs() <= CELL, "{o:?}");
        }
    }
}
