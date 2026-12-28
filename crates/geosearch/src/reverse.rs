//! Reverse geocoding: the nearest house, organisations and street, then the
//! settlement, from a grid of small cells.

use crate::api::Hit;
use crate::area::point_segment;
use crate::format::*;
use crate::index::{Answer, SearchIndex, View, is_settlement, lang_index, metres};
use geocore::varint::Cursor;
use geocore::{Class, Coord};
use geoformat::Result;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// How far an object may be and still describe the point, metres.
const HOUSE_REACH: f64 = 150.0;
const OBJECT_REACH: f64 = 150.0;
const STREET_REACH: f64 = 500.0;
/// Entries read for one request, whatever the file says.
const MAX_ENTRIES: usize = 100_000;

pub(crate) enum What {
    House(u32),
    Object,
    Street,
}

pub(crate) struct Near {
    pub order: f64,
    pub distance: f64,
    pub doc: u32,
    pub what: What,
}

/// Local plane around a point, metres.
struct Plane {
    at: Coord,
    k: f64,
}

impl Plane {
    fn xy(&self, lon: i64, lat: i64) -> (f64, f64) {
        (
            (lon - i64::from(self.at.lon)) as f64 * self.k * METRES,
            (lat - i64::from(self.at.lat)) as f64 * METRES,
        )
    }
}

impl SearchIndex {
    /// What is at a point: the nearest house, organisations and street by
    /// distance, then the settlement or the district.
    pub fn reverse(&self, at: Coord, lang: &str, limit: usize) -> Result<Vec<Hit>> {
        let list = self.reverse_in(&self.view()?, at, lang_index(lang), limit.clamp(1, 50))?;
        Ok(list.into_iter().map(|a| a.hit).collect())
    }

    /// The settlement whose centre is nearest, however far it is.
    pub fn nearest_settlement(&self, at: Coord, lang: &str) -> Result<Option<Hit>> {
        self.nearest_settlement_of(at, lang, |_| true)
    }

    /// The nearest settlement that suits.
    pub(crate) fn nearest_settlement_of(
        &self,
        at: Coord,
        lang: &str,
        suits: impl Fn(&Hit) -> bool,
    ) -> Result<Option<Hit>> {
        let v = self.view()?;
        // Millimetres have an order, unlike floats.
        let mut near: BinaryHeap<_> = v
            .places
            .iter()
            .map(|p| {
                let d = metres(at, Coord::new(p.lon, p.lat));
                Reverse(((d * 1000.0) as u64, p.doc))
            })
            .collect();
        while let Some(Reverse((_, doc))) = near.pop() {
            let hit = v.hit(doc, lang_index(lang), Some(at), 0.3)?;
            if suits(&hit) {
                return Ok(Some(hit));
            }
        }
        Ok(None)
    }

    pub(crate) fn reverse_in(
        &self,
        v: &View,
        at: Coord,
        lang: usize,
        limit: usize,
    ) -> Result<Vec<Answer>> {
        let mut near = around(v, at)?;
        near.sort_by(|a, b| a.order.total_cmp(&b.order).then(a.doc.cmp(&b.doc)));
        let mut hits: Vec<Answer> = Vec::new();
        // The settlement keeps a place at the end of the list, the nearest
        // street before it: a row of houses must not push them out.
        let room = limit.saturating_sub(1).max(1);
        let mut street_waits = near.iter().any(|n| matches!(n.what, What::Street));
        for n in near {
            let street = matches!(n.what, What::Street);
            let left = room - hits.len();
            if left == 0 {
                break;
            }
            if left == 1 && street_waits && !street && !hits.is_empty() {
                continue;
            }
            street_waits &= !street;
            let score = (1.0 - n.order / (STREET_REACH * 2.0)) as f32;
            let mut a = match n.what {
                What::House(index) => {
                    let Some(house) = v.house(n.doc, index)? else {
                        continue;
                    };
                    v.house_answer(n.doc, &house, lang, Some(at), score)?
                }
                What::Object | What::Street => v.answer(n.doc, lang, Some(at), score)?,
            };
            a.hit.distance = Some((n.distance * 10.0).round() / 10.0);
            let same = |h: &Answer| h.hit.name == a.hit.name && h.hit.address == a.hit.address;
            if !hits.iter().any(same) {
                hits.push(a);
            }
        }
        if hits.len() < limit
            && let Some(place) = settlement(v, at)
        {
            let mut a = v.answer(place, lang, Some(at), 0.3)?;
            if let Some(u) = v.unit(place).filter(|_| v.is_unit_for(place, at, false)) {
                a.hit = v.unit_hit(u, lang, Some(at), 0.3)?;
            }
            if !hits.iter().any(|h| h.hit.id == a.hit.id) {
                hits.push(a);
            }
        }
        Ok(hits)
    }
}

/// The settlement of a point, else the smallest known unit.
pub(crate) fn settlement(v: &View, at: Coord) -> Option<u32> {
    let mut areas: Vec<_> = v.areas.at(at).map(|h| (h.level, h.doc)).collect();
    areas.sort_unstable_by(|a, b| b.cmp(a));
    let around = areas
        .iter()
        .find(|a| is_settlement(v.class(a.1)))
        .map(|a| a.1);
    let border = |doc: u32| v.areas.heads.iter().any(|h| h.doc == doc);
    settlement_at(v.places, at, around, &border)
        .or_else(|| areas.first().map(|a| a.1))
        .filter(|d| (*d as usize) < v.docs.len())
}

pub(crate) fn around(v: &View, at: Coord) -> Result<Vec<Near>> {
    let plane = Plane {
        at,
        k: at.lat_deg().to_radians().cos().max(0.01),
    };
    // Pieces of streets may stick out of their cell by half of their length.
    let reach = STREET_REACH + MAX_PIECE / 2.0;
    let dy = (reach / METRES) as i64;
    let dx = (reach / METRES / plane.k) as i64;
    let clamp = |v: i64, m: i64| v.clamp(-m, m) as i32;
    let corner = |sx: i64, sy: i64| {
        cell_of(Coord::new(
            clamp(i64::from(at.lon) + sx * dx, 1_800_000_000),
            clamp(i64::from(at.lat) + sy * dy, 900_000_000),
        ))
    };
    let (lo, hi) = (corner(-1, -1), corner(1, 1));
    let mut out: Vec<Near> = Vec::new();
    let mut left = MAX_ENTRIES;
    for y in lo.1..=hi.1 {
        let (first, last) = (cell_key((lo.0, y)), cell_key((hi.0, y)));
        let from = v.cell_keys.partition_point(|k| *k < first);
        let to = v.cell_keys.partition_point(|k| *k <= last);
        for i in from..to {
            let origin = cell_origin(v.cell_keys[i]);
            cell(
                v,
                &plane,
                origin,
                v.cells.get(i as u64)?,
                &mut left,
                &mut out,
            )?;
        }
    }
    // A street has many pieces: keep the nearest of each.
    out.sort_by(|a, b| {
        (a.doc, matches!(a.what, What::Street))
            .cmp(&(b.doc, matches!(b.what, What::Street)))
            .then(a.distance.total_cmp(&b.distance))
    });
    out.dedup_by(|b, a| {
        a.doc == b.doc && matches!((&a.what, &b.what), (What::Street, What::Street))
    });
    Ok(out)
}

fn cell(
    v: &View,
    plane: &Plane,
    origin: Coord,
    raw: &[u8],
    left: &mut usize,
    out: &mut Vec<Near>,
) -> Result<()> {
    let mut c = Cursor::new(raw);
    let mut doc = 0u32;
    for _ in 0..c.count()?.min(*left) {
        *left -= 1;
        doc = doc.wrapping_add(c.varint()? as u32);
        let index = c.varint()? as u32;
        let b = c.take(6)?;
        let at = |i: usize| i64::from(u16::from_le_bytes([b[i], b[i + 1]]));
        let (x, y) = plane.xy(i64::from(origin.lon) + at(0), i64::from(origin.lat) + at(2));
        // Distance to the box of the building, not to its middle.
        let half = |v: u8, k: f64| f64::from(v) * 100.0 * METRES * k;
        let dx = (x.abs() - half(b[4], plane.k)).max(0.0);
        let dy = (y.abs() - half(b[5], 1.0)).max(0.0);
        let distance = dx.hypot(dy);
        if distance <= HOUSE_REACH {
            out.push(Near {
                // Among overlapping boxes the closest middle wins.
                order: distance + x.hypot(y) * 0.01,
                distance,
                doc,
                what: What::House(index),
            });
        }
    }
    doc = 0;
    for _ in 0..c.count()?.min(*left) {
        *left -= 1;
        doc = doc.wrapping_add(c.varint()? as u32);
        let d = v.doc(doc)?;
        let (x, y) = plane.xy(i64::from(d.lon), i64::from(d.lat));
        let distance = x.hypot(y);
        if distance <= OBJECT_REACH {
            // The address first, then who is there; small things last.
            let minor = matches!(
                Class(d.class),
                Class::BUS_STOP
                    | Class::ATM
                    | Class::PARKING
                    | Class::TOILETS
                    | Class::DRINKING_WATER
            );
            out.push(Near {
                order: distance + if minor { 25.0 } else { 5.0 },
                distance,
                doc,
                what: What::Object,
            });
        }
    }
    doc = 0;
    for _ in 0..c.count()?.min(*left) {
        doc = doc.wrapping_add(c.varint()? as u32);
        let n = c.count()?;
        let mut p = (0i64, 0i64);
        let mut last: Option<(f64, f64)> = None;
        let mut distance = f64::MAX;
        for _ in 0..n {
            *left = left.saturating_sub(1);
            p.0 = p.0.wrapping_add(c.signed()?);
            p.1 = p.1.wrapping_add(c.signed()?);
            let xy = plane.xy(
                i64::from(origin.lon).wrapping_add(p.0.wrapping_mul(10)) % (1 << 40),
                i64::from(origin.lat).wrapping_add(p.1.wrapping_mul(10)) % (1 << 40),
            );
            if let Some(l) = last {
                distance = distance.min(point_segment((0.0, 0.0), l, xy).0);
            }
            last = Some(xy);
        }
        if distance <= STREET_REACH {
            out.push(Near {
                order: distance + 35.0,
                distance,
                doc,
                what: What::Street,
            });
        }
    }
    Ok(())
}
