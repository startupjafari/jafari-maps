//! The address of an object that somebody has already found by its id.

use crate::format::*;
use crate::index::{View, is_settlement};
use crate::reverse::{What, around, settlement};
use geocore::{BBox, Class, Coord, FeatureId};
use geoformat::Result;

/// An object whose address is wanted.
#[derive(Clone, Debug)]
pub struct Located<'a> {
    pub id: FeatureId,
    /// Its marker.
    pub at: Coord,
    pub bbox: BBox,
    /// Shown above the address, so not repeated in it.
    pub name: Option<&'a str>,
    /// Street and number from its own tags, for a house that is not indexed.
    pub street: Option<&'a str>,
}

/// The box of a house may end this far from the marker of its card, metres.
const HOUSE_REACH: f64 = 30.0;
/// A larger object may lie in several places at once, metres.
const LARGE: f64 = 1_000.0;

/// The line of the indexed house or object with this very id.
pub(crate) fn of_document(v: &View, of: &Located, lang: usize) -> Result<Option<String>> {
    let id = pack_id(of.id);
    let mut object = None;
    for n in around(v, of.at)? {
        match n.what {
            What::House(index) if n.distance <= HOUSE_REACH => {
                let Some(house) = v.house(n.doc, index)?.filter(|h| h.id == id) else {
                    continue;
                };
                // The number says more than the address of an organisation.
                let hit = v.house_hit(n.doc, &house, lang, None, 1.0)?;
                return Ok(join([hit.name.as_str(), &hit.address], of.name));
            }
            What::Object if object.is_none() && v.record(n.doc)?.id == id => {
                object = Some(n.doc);
            }
            _ => {}
        }
    }
    let Some(doc) = object else { return Ok(None) };
    let hit = v.hit(doc, lang, None, 1.0)?;
    Ok(join([of.street_unless(v, doc)?, &hit.address], None))
}

impl Located<'_> {
    /// Its own street, if the index could not find it on the map.
    fn street_unless(&self, v: &View, doc: u32) -> Result<&str> {
        let known = v.record(doc)?.house.is_some()
            || v.ancestors(doc)
                .next()
                .is_some_and(|above| v.is_road(above));
        Ok(self.street.filter(|_| !known).unwrap_or(""))
    }
}

/// What the object lies in: town district, settlement, region.
pub(crate) fn of_place(v: &View, of: &Located, lang: usize) -> Result<Option<String>> {
    let street = of.street.unwrap_or("");
    let chain = |at: Coord| -> Vec<u32> {
        settlement(v, at)
            .into_iter()
            .flat_map(|p| std::iter::once(p).chain(v.ancestors(p)))
            .collect()
    };
    let mut above = chain(of.at);
    let mut corners = vec![of.at];
    if geocore::geodesy::haversine(of.bbox.min, of.bbox.max) > LARGE {
        corners.extend([of.bbox.min, of.bbox.max]);
        for c in &corners[1..] {
            let there = chain(*c);
            let common = above.iter().position(|a| there.contains(a));
            above.drain(..common.unwrap_or(above.len()));
        }
    }
    // A settlement is not in itself, whichever of its records was asked for.
    if let Some(&first) = above.first()
        && (v.record(first)?.id == pack_id(of.id)
            || of.name.is_some() && of.name == Some(v.name_of(first, lang)?.as_str()))
    {
        above.remove(0);
        corners.clear();
    }
    let Some(&first) = above.first() else {
        return Ok(join([street, ""], None));
    };
    // "Kazakhstan" alone is not an address.
    if v.class(first) == Class::COUNTRY {
        return Ok(join([street, ""], None));
    }
    let mut zone = NONE;
    if is_settlement(v.class(first)) {
        let mut zones = corners.iter().map(|c| v.zone_of(first, *c));
        zone = zones.next().unwrap_or(NONE);
        if zones.any(|z| z != zone) {
            zone = NONE;
        }
    }
    let line = v.line(Class::BUILDING, of.at, above.into_iter(), zone, None, lang)?;
    Ok(join([street, &line], None))
}

fn join(parts: [&str; 2], but: Option<&str>) -> Option<String> {
    let list: Vec<_> = parts
        .into_iter()
        .filter(|p| !p.is_empty() && Some(*p) != but)
        .collect();
    (!list.is_empty()).then(|| list.join(", "))
}
