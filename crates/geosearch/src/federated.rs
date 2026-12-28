//! Several indexes behind one search: the main one and independent layers
//! whose licence forbids merging them into it (`search-<source>.jgf`).
//!
//! The main index sets the order. A layer adds only what the main one lacks:
//! the same place is recognised by name and position and answered from the
//! main index, even when only the layer knows the name that was asked for.

use crate::address::{self, Located};
use crate::api::{Hit, SearchQuery};
use crate::format::Record;
use crate::index::{Answer, SearchIndex, View, What, is_settlement, lang_index, metres};
use crate::promise::Promise;
use crate::query::MAX_HITS;
use crate::reverse::{self, around};
use crate::text::{self, HouseNumber, Name};
use geocore::varint::Cursor;
use geocore::{BBox, Class, Coord, Layer};
use geoformat::Result;
use std::time::Duration;

/// A hit of a layer needs this much more to stand above a main one: about
/// the difference between a full match and one with a mistake.
const MARGIN: f64 = 0.12;
/// Weaker hits of a layer are noise beside the main index.
const FLOOR: f64 = 0.5;
/// Reverse search: a metre of distance is 0.001, so a layer loses 30 m.
const REVERSE_MARGIN: f64 = 0.03;
/// Two outlines or points with one house number are one house within this.
const SAME_HOUSE: f64 = 60.0;
/// Postings looked at while recognising one place.
const MAX_LOOKUP: usize = 20_000;

/// The main index and the layers beside it.
pub struct Federated {
    /// Source (empty for the main one) and index; the main one is first.
    list: Vec<(String, SearchIndex)>,
}

impl Federated {
    /// `""` marks the main index; without one the first in the list sets the
    /// order. Layers keep their order: earlier ones win over later ones.
    pub fn new(mut list: Vec<(String, SearchIndex)>) -> Self {
        list.sort_by_key(|(source, _)| !source.is_empty()); // stable
        Self { list }
    }

    /// Sources and indexes, the main one first.
    pub fn indexes(&self) -> impl Iterator<Item = (&str, &SearchIndex)> {
        self.list.iter().map(|(s, i)| (s.as_str(), i))
    }

    /// Checks every checksum of every index.
    pub fn verify(&self) -> Result<()> {
        self.list.iter().try_for_each(|(_, i)| i.verify())
    }

    /// See [`SearchIndex::warm`].
    pub fn warm(&self, more: &mut dyn FnMut(Duration) -> bool) -> Result<()> {
        self.list.iter().try_for_each(|(_, i)| i.warm(more))
    }

    /// The best of the indexes, see [`SearchIndex::promise`].
    pub fn promise(&self, q: &SearchQuery) -> Result<Promise> {
        let mut best = Promise::default();
        for (_, index) in &self.list {
            let p = index.promise(q)?;
            best.score = best.score.max(p.score);
            best.complete |= p.complete;
        }
        Ok(best)
    }

    /// See [`SearchIndex::search_known`]; for one index without layers, with
    /// them it is the same as [`Federated::search`].
    pub fn search_known(&self, q: &SearchQuery) -> Result<Vec<Hit>> {
        match &self.list[..] {
            [(source, index)] if source.is_empty() => index.search_known(q),
            _ => self.search(q),
        }
    }

    pub fn search(&self, q: &SearchQuery) -> Result<Vec<Hit>> {
        let limit = q.limit.unwrap_or(10).clamp(1, MAX_HITS);
        let Some((main, layers)) = self.list.split_first() else {
            return Ok(Vec::new());
        };
        if !layers.is_empty()
            && let Some(at) = main.1.coordinate(&q.q)?
        {
            let point = main.1.answers(&SearchQuery {
                limit: Some(1),
                ..q.clone()
            })?;
            let mut hits: Vec<Hit> = tagged(main, point).into_iter().map(|a| a.hit).collect();
            if limit > 1 {
                hits.extend(self.reverse(at, &q.lang, limit - 1)?);
            }
            return Ok(hits);
        }
        let mut out = tagged(main, main.1.answers(q)?);
        let from = q.from();
        let inside = |h: &Hit| {
            q.bbox.is_none_or(|b| {
                let [x, y] = h.position;
                b[0] <= x && x <= b[2] && b[1] <= y && y <= b[3]
            })
        };
        for (n, (source, index)) in layers.iter().enumerate() {
            for a in index.answers(q)? {
                // The roads of the main index have their own crossings.
                if a.hit.score < FLOOR || matches!(a.what, What::Crossing) {
                    continue;
                }
                // One line per postcode, from the first index that has it.
                let point = |h: &Answer| matches!(h.what, What::Point);
                if point(&a) && out.iter().any(point) {
                    continue;
                }
                let score = a.hit.score;
                let known = self.twin(n + 1, &a, lang_index(&q.lang), from)?;
                let found = match known {
                    Some(k) if !inside(&k.hit) => continue,
                    Some(k) => k,
                    None => tag(source, a),
                };
                insert(&mut out, found, score, score - MARGIN);
            }
        }
        out.truncate(limit);
        Ok(out.into_iter().map(|a| a.hit).collect())
    }

    pub fn reverse(&self, at: Coord, lang: &str, limit: usize) -> Result<Vec<Hit>> {
        let limit = limit.clamp(1, 50);
        let Some((main, layers)) = self.list.split_first() else {
            return Ok(Vec::new());
        };
        let lang = lang_index(lang);
        let mut body = tagged(main, main.1.reverse_in(&main.1.view()?, at, lang, limit)?);
        // The settlement or region stays last.
        let mut place = body.pop_if(|a| matches!(a.what, What::Area));
        for (n, (source, index)) in layers.iter().enumerate() {
            for a in index.reverse_in(&index.view()?, at, lang, limit)? {
                let area = matches!(a.what, What::Area);
                // A layer knows a hamlet that the main index does not: it
                // says more than the name of the region.
                let vague = place
                    .as_ref()
                    .is_none_or(|p| !settlement_class(&p.hit.class));
                if area && !(vague && settlement_class(&a.hit.class)) {
                    continue;
                }
                let score = a.hit.score;
                let distance = a.hit.distance;
                let known = self.twin(n + 1, &a, lang, Some(at))?;
                if area {
                    place = Some(known.unwrap_or_else(|| tag(source, a)));
                    continue;
                }
                let found = match known {
                    Some(mut k) => {
                        // Outlines are nearer than the points that stand for
                        // them; the main index has had its say about those.
                        k.hit.distance = match (distance, k.hit.distance) {
                            (Some(a), Some(b)) => Some(a.min(b)),
                            (a, b) => a.or(b),
                        };
                        k
                    }
                    None => tag(source, a),
                };
                insert(&mut body, found, score, score - REVERSE_MARGIN);
            }
        }
        let room = limit.saturating_sub(usize::from(place.is_some())).max(1);
        let is_street = |a: &Answer| matches!(a.what, What::Street);
        if body.len() > room
            && let Some(street) = body.iter().position(is_street)
            && street >= room
            && room > 1
        {
            body.swap(street, room - 1);
        }
        body.truncate(room);
        if body.len() < limit {
            body.extend(place);
        }
        Ok(body.into_iter().map(|a| a.hit).collect())
    }

    /// The address line of an object that is known by its id: the same that
    /// `reverse` gives for it, else the settlement or unit it lies in.
    pub fn address(&self, of: &Located, lang: &str) -> Result<Option<String>> {
        let lang = lang_index(lang);
        for (_, index) in &self.list {
            if let Some(line) = address::of_document(&index.view()?, of, lang)? {
                return Ok(Some(line));
            }
        }
        match self.list.first() {
            Some((_, main)) => address::of_place(&main.view()?, of, lang),
            None => Ok(None),
        }
    }

    /// The settlement whose centre is nearest, however far it is.
    pub fn nearest_settlement(&self, at: Coord, lang: &str) -> Result<Option<Hit>> {
        let mut best: Option<Hit> = None;
        for (source, index) in &self.list {
            // The gazetteer rounds the points of many hamlets to minutes of
            // a degree and keeps ones long gone: "9 km away" would be wrong.
            let suits = |h: &Hit| source != "geonames" || h.class != "hamlet";
            let Some(mut h) = index.nearest_settlement_of(at, lang, suits)? else {
                continue;
            };
            // Of the same place in two indexes the main one speaks.
            if best.as_ref().is_none_or(|b| h.distance < b.distance) {
                h.source = (!source.is_empty()).then(|| source.clone());
                best = Some(h);
            }
        }
        Ok(best)
    }

    /// The place of `a` (from index number `n`) as an earlier index has it.
    fn twin(
        &self,
        n: usize,
        a: &Answer,
        lang: usize,
        from: Option<Coord>,
    ) -> Result<Option<Answer>> {
        let own = self.list[n].1.view()?;
        for earlier in &self.list[..n] {
            let v = earlier.1.view()?;
            if let Some(t) = twin(&v, &own, a, lang, from)? {
                return Ok(Some(tag(&earlier.0, t)));
            }
        }
        Ok(None)
    }
}

fn settlement_class(name: &str) -> bool {
    ["city", "town", "village", "hamlet"].contains(&name)
}

fn tag(source: &str, mut a: Answer) -> Answer {
    a.hit.source = (!source.is_empty()).then(|| source.to_owned());
    a
}

fn tagged((source, _): &(String, SearchIndex), list: Vec<Answer>) -> Vec<Answer> {
    list.into_iter().map(|a| tag(source, a)).collect()
}

/// Puts a hit in front of the first weaker one; what is there stays in order.
fn insert(out: &mut Vec<Answer>, mut a: Answer, score: f64, strength: f64) {
    if out
        .iter()
        .any(|h| h.hit.id == a.hit.id && h.hit.source == a.hit.source)
    {
        return;
    }
    a.hit.score = score;
    a.strength = Some(strength);
    let strength_of = |h: &Answer| h.strength.unwrap_or(h.hit.score);
    let at = out
        .iter()
        .position(|h| strength_of(h) < strength)
        .unwrap_or(out.len());
    out.insert(at, a);
}

/// Classes that sources may confuse for one object.
#[derive(PartialEq, Clone, Copy)]
enum Group {
    Settlement,
    Unit,
    Relief,
    Water,
    Stream,
    Road,
    Site,
    Land,
    Other,
}

fn group(c: Class) -> Group {
    match c {
        Class::REGION | Class::DISTRICT | Class::COUNTRY => Group::Unit,
        Class::PEAK | Class::MOUNTAIN_PASS => Group::Relief,
        Class::RIVER_AREA => Group::Stream,
        _ => match c.layer() {
            Some(Layer::Place) => Group::Settlement,
            Some(Layer::Water) => Group::Water,
            Some(Layer::Waterway) => Group::Stream,
            Some(Layer::Road) => Group::Road,
            Some(Layer::Poi | Layer::Building | Layer::Aeroway) => Group::Site,
            Some(Layer::Land) => Group::Land,
            _ => Group::Other,
        },
    }
}

/// How far apart, in metres, two records of one object may stand.
fn reach(a: Class, b: Class) -> f64 {
    let either = |c: &[Class]| c.contains(&a) || c.contains(&b);
    match group(a) {
        Group::Settlement if either(&[Class::CITY]) => 20_000.0,
        Group::Settlement if either(&[Class::TOWN]) => 10_000.0,
        Group::Settlement => 6_000.0,
        Group::Unit => 300_000.0,
        Group::Water | Group::Stream => 20_000.0,
        Group::Relief | Group::Land => 3_000.0,
        Group::Road => 2_000.0,
        Group::Site if either(&[Class::AIRPORT]) => 5_000.0,
        Group::Site if either(&[Class::UNIVERSITY, Class::MALL, Class::STADIUM]) => 700.0,
        Group::Site => 300.0,
        Group::Other => 500.0,
    }
}

fn names_of(v: &View, r: &Record) -> Result<Vec<Name>> {
    r.names
        .iter()
        .map(|n| Ok(text::analyze(v.string(n.1)?)))
        .collect()
}

fn distance_to(at: Coord, bbox: Option<BBox>, from: Coord) -> f64 {
    match bbox {
        Some(b) if b.contains(from) => 0.0,
        _ => metres(at, from),
    }
}

fn twin(
    v: &View,
    own: &View,
    a: &Answer,
    lang: usize,
    from: Option<Coord>,
) -> Result<Option<Answer>> {
    let at = Coord::from_degrees(a.hit.position[0], a.hit.position[1]);
    let score = a.hit.score as f32;
    let names = match a.what {
        What::Crossing | What::Point => return Ok(None),
        _ => names_of(own, &own.record(a.doc)?)?,
    };
    let shared = |theirs: &[Name], same: &dyn Fn(&Name, &Name) -> bool| {
        names.iter().any(|n| theirs.iter().any(|t| same(n, t)))
    };
    if let What::House(label) = &a.what {
        let number = HouseNumber::parse(label);
        for n in around(v, at)? {
            let reverse::What::House(index) = n.what else {
                continue;
            };
            if n.distance > SAME_HOUSE {
                continue;
            }
            let Some(house) = v.house(n.doc, index)? else {
                continue;
            };
            // Corner houses share a number: the streets must agree too.
            let theirs = house.label();
            let same_number = match &number {
                Some(n) => HouseNumber::parse(&theirs).as_ref() == Some(n),
                None => theirs == *label,
            };
            if same_number && shared(&names_of(v, &v.record(n.doc)?)?, &one_in_other) {
                return v.house_answer(n.doc, &house, lang, from, score).map(Some);
            }
        }
        return Ok(None);
    }

    let class = own.class(a.doc);
    // Organisations: what stands right here, with a similar name.
    if group(class) == Group::Site {
        for n in around(v, at)? {
            let same_class = v.class(n.doc) == class;
            if !matches!(n.what, reverse::What::Object) || !same_class {
                continue;
            }
            let theirs = names_of(v, &v.record(n.doc)?)?;
            let nameless = names.is_empty() || theirs.is_empty();
            if nameless && n.distance <= 40.0 || shared(&theirs, &one_in_other) {
                return v.answer(n.doc, lang, from, score).map(Some);
            }
        }
    }
    let same = |a: &Name, b: &Name| !a.words.is_empty() && a.content() == b.content();
    let mut left = MAX_LOOKUP;
    let mut best: Option<(f64, u32)> = None;
    for name in &names {
        // Any word finds the place; the rarest one does it cheapest.
        let mut lists = Vec::new();
        for w in &name.words {
            match v.dict.get(w.key.as_bytes())? {
                Some(t) => lists.push(v.postings.get(t)?),
                None => {
                    lists.clear();
                    break;
                }
            }
        }
        let Some(list) = lists.into_iter().min_by_key(|l| l.len()) else {
            continue;
        };
        let mut c = Cursor::new(list);
        let n = usize::try_from(c.varint()?).unwrap_or(usize::MAX);
        let mut doc = 0u32;
        for _ in 0..n.min(left) {
            left -= 1;
            doc = doc.wrapping_add(c.varint()? as u32);
            c.u8()?;
            let d = v.doc(doc)?;
            let other = Class(d.class);
            // Boxes are looked at only when the middle is not absurdly far.
            let centre = metres(d.coord(), at);
            if group(other) != group(class) || centre > 500_000.0 {
                continue;
            }
            let r = v.record(doc)?;
            let distance = distance_to(d.coord(), r.bbox, at);
            if distance <= reach(class, other)
                && best.is_none_or(|b| centre < b.0)
                && shared(&names_of(v, &r)?, &same)
            {
                best = Some((centre, doc));
            }
        }
    }
    best.map(|(_, doc)| v.answer(doc, lang, from, score))
        .transpose()
}

/// "Садыхан" and "Аптека Садыхан": all words of one name are in the other.
fn one_in_other(a: &Name, b: &Name) -> bool {
    let within = |a: &Name, b: &Name| {
        !a.words.is_empty()
            && a.words
                .iter()
                .all(|w| b.words.iter().any(|x| x.key == w.key))
    };
    within(a, b) || within(b, a)
}

impl View<'_> {
    pub(crate) fn answer(
        &self,
        doc: u32,
        lang: usize,
        from: Option<Coord>,
        score: f32,
    ) -> Result<Answer> {
        let class = self.class(doc);
        Ok(Answer {
            hit: self.hit(doc, lang, from, score)?,
            doc,
            what: if self.is_road(doc) {
                What::Street
            } else if is_settlement(class) || group(class) == Group::Unit {
                What::Area
            } else {
                What::Object
            },
            strength: None,
        })
    }
}
