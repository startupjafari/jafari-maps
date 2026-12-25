//! Forward search: words to terms, terms to documents, two-stage ranking,
//! then houses and crossings on the best streets.

use crate::api::{self, Hit, SearchQuery, degrees, id_text};
use crate::dict::Fuzzy;
use crate::format::*;
use crate::index::{
    Answer, SearchIndex, UNIT_RANK, View, What, class_name, is_settlement, lang_index, metres,
    round,
};
use crate::lexicon;
use crate::pages::Pages;
use crate::table::Table;
use crate::text::{self, HouseNumber, Kind, Token};
use geocore::varint::{Corrupt, Cursor};
use geocore::{BBox, Class, Coord, Layer};
use geoformat::Result;
use std::cmp::Reverse;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::ops::Range;

// Limits that keep any query cheap.
const MAX_CHARS: usize = 160;
const MAX_WORDS: usize = 12;
/// Postings read for the whole query.
const MAX_POSTINGS: usize = 200_000;
/// The same when the words are known and many countries are asked: every
/// thousand may be a wait for the disk.
const FEW_POSTINGS: usize = 60_000;
/// And so many of the documents found are looked at.
const LOOKED_AT: usize = 6_000;
/// The longest list a search returns.
pub const MAX_HITS: usize = 200;
/// Documents compared word by word; three for every hit of a long list, as
/// repeated ones are dropped.
const REFINE: usize = 240;
/// Automaton nodes per query.
const FUZZY_NODES: u32 = 60_000;
/// Crossing entries looked at.
const MAX_CROSSINGS: usize = 20_000;

/// Share of the importance in the score.
const RANK: f32 = 0.2;

/// How much of the way to the greatest importance names in many languages
/// bring, and how many languages are many.
const FAME: f32 = 0.6;
const FAMOUS: f32 = 60.0;

/// Quality of the match per query word, 0..=255.
type Words = [u8; MAX_WORDS];

#[derive(Default, Clone, Copy)]
struct Mix(u64);

impl Hasher for Mix {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|b| self.write_u32(u32::from(*b)));
    }
    fn write_u32(&mut self, v: u32) {
        let x = (self.0 ^ u64::from(v)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        self.0 = x ^ (x >> 32);
    }
}

type Map<V> = HashMap<u32, V, BuildHasherDefault<Mix>>;

pub(crate) struct Word {
    pub t: Token,
    /// Skeleton with its ending.
    pub raw: String,
    /// Still being typed.
    pub open: bool,
    /// Has to be found (not a role word or a link).
    pub content: bool,
}

pub(crate) struct Query {
    pub words: Vec<Word>,
    near: bool,
    /// Words are found as they are written or not at all.
    exact: bool,
    lang: usize,
    from: Option<Coord>,
    area: Option<BBox>,
    /// `(category, words, quality)`.
    categories: Vec<(u16, u16, f32)>,
}

/// What stage one knows about a document.
#[derive(Clone, Copy, Default)]
struct Found {
    doc: u32,
    words: Words,
    /// Words of the shortest matching name.
    len: u8,
    /// Query words covered by the category, and its quality.
    category: (u16, f32),
}

struct Candidate {
    score: f32,
    answer: Answer,
    /// One line per name and address is enough: streets, houses, crossings,
    /// but not branches of one shop.
    line: bool,
}

impl SearchIndex {
    /// Finds places, addresses and organisations; the best come first.
    pub fn search(&self, q: &SearchQuery) -> Result<Vec<Hit>> {
        Ok(self.answers(q)?.into_iter().map(|a| a.hit).collect())
    }

    /// `search` of an index that knows all the words as they are written, see
    /// [`crate::Promise::complete`]: it does not look for mistakes in them,
    /// which is most of the work.
    pub fn search_known(&self, q: &SearchQuery) -> Result<Vec<Hit>> {
        let from = q.from();
        let query = Query {
            exact: true,
            ..Query::new(&q.q, lang_index(&q.lang), from, area_of(q))
        };
        let limit = q.limit.unwrap_or(10).clamp(1, MAX_HITS);
        let list = run(&self.view()?, &query, limit)?;
        Ok(list.into_iter().map(|a| a.hit).collect())
    }

    pub(crate) fn answers(&self, q: &SearchQuery) -> Result<Vec<Answer>> {
        let v = self.view()?;
        let limit = q.limit.unwrap_or(10).clamp(1, MAX_HITS);
        let from = q.from();
        let lang = lang_index(&q.lang);
        let text: String = q.q.chars().take(MAX_CHARS).collect();
        if let Some(c) = self.coordinate(&text)? {
            return self.at_coordinate(&v, c, lang, limit.min(50), from);
        }
        let area = area_of(q);
        let (code, text) = take_postcode(&v, text);
        let mut best = run(&v, &Query::new(&text, lang, from, area), limit)?;
        // A poor result may mean the wrong keyboard layout.
        let top = |l: &[Answer]| l.first().map_or(0.0, |a| a.hit.score);
        let weak = top(&best);
        // `to_gain`: how much better the other reading has to be.
        let mut retry = |other: Option<String>, to_gain: f64| -> Result<()> {
            if let Some(other) = other {
                let second = run(&v, &Query::new(&other, lang, from, area), limit)?;
                if top(&second) > top(&best) + to_gain {
                    best = second;
                }
            }
            Ok(())
        };
        if text::digit_inside_word(&text) {
            // "ал5а": no house number looks like this.
            retry(text::kazakh_layout(&text), -0.05)?;
        } else if weak < 0.7 {
            retry(text::kazakh_layout(&text), 0.1)?;
        }
        if weak < 0.55 {
            retry(text::other_layout(&text), 0.1)?;
        }
        // The code is the answer unless the rest of the text says more than
        // the name of its town.
        if let Some(code) = code
            && area.is_none_or(|a| a.contains(Coord::new(code.lon, code.lat)))
            && best.first().is_none_or(|a| {
                a.hit.score < 0.4
                    || a.doc == code.doc
                    || v.ancestors(code.doc).any(|up| up == a.doc)
            })
        {
            best.insert(0, at_postcode(&v, code, lang, from)?);
            best.truncate(limit);
        }
        Ok(best)
    }

    /// The point written in the text. "76.9, 43.2" may be meant either way:
    /// the order that falls inside the mapped area wins.
    pub(crate) fn coordinate(&self, text: &str) -> Result<Option<Coord>> {
        let Some(w) = api::parse_coordinates(text) else {
            return Ok(None);
        };
        let v = self.view()?;
        let mapped = |c: Coord| v.areas.at(c).next().is_some();
        Ok(Some(match w.swapped {
            Some(s) if !mapped(w.at) && mapped(s) => s,
            _ => w.at,
        }))
    }

    fn at_coordinate(
        &self,
        v: &View,
        c: Coord,
        lang: usize,
        limit: usize,
        from: Option<Coord>,
    ) -> Result<Vec<Answer>> {
        let mut around = self.reverse_in(v, c, lang, limit)?;
        let place = around
            .iter()
            .map(|a| &a.hit)
            .rfind(|h| h.distance.is_none_or(|d| d < 50_000.0))
            .map(|h| match h.address.is_empty() {
                true => h.name.clone(),
                false => format!("{}, {}", h.name, h.address),
            });
        around.insert(
            0,
            Answer {
                doc: NONE,
                what: What::Point,
                strength: None,
                hit: Hit {
                    id: "o0".into(),
                    class: "coordinate".into(),
                    name: format!("{:.6}, {:.6}", c.lat_deg(), c.lon_deg()),
                    address: place.unwrap_or_default(),
                    position: degrees(c),
                    bbox: None,
                    distance: from.map(|f| metres(f, c)),
                    score: 1.0,
                    source: None,
                },
            },
        );
        around.truncate(limit);
        Ok(around)
    }
}

fn area_of(q: &SearchQuery) -> Option<BBox> {
    q.bbox.map(|b| BBox {
        min: Coord::from_degrees(b[0], b[1]),
        max: Coord::from_degrees(b[2], b[3]),
    })
}

/// Takes the postcode out of the text, known or not: it is no house number.
fn take_postcode<'a>(v: &View<'a>, text: String) -> (Option<&'a Postcode>, String) {
    let mut code = None;
    let mut rest: Vec<&str> = Vec::new();
    let mut found = false;
    let words: Vec<&str> = text.split_whitespace().collect();
    for w in &words {
        let bare = w.trim_matches(|c: char| !c.is_alphanumeric());
        let Some(p) = text::postcode(bare).filter(|_| !found) else {
            rest.push(w);
            continue;
        };
        let mut key = [0; 12];
        key[..p.len()].copy_from_slice(p.as_bytes());
        let at = v.postcodes.binary_search_by(|c| c.code.cmp(&key)).ok();
        // Six digits are a postcode even when nobody mapped it.
        let shaped = p.len() == 6 && p.bytes().all(|b| b.is_ascii_digit());
        if at.is_none() && !(shaped && words.len() > 1) {
            rest.push(w);
            continue;
        }
        found = true;
        code = at.map(|i| &v.postcodes[i]);
    }
    if !found {
        return (None, text);
    }
    const LABELS: [&str; 9] = [
        "индекс",
        "почтовый",
        "пошталық",
        "пошта",
        "index",
        "postcode",
        "postal",
        "code",
        "zip",
    ];
    rest.retain(|w| {
        let w = text::normalize(w.trim_matches(|c: char| !c.is_alphanumeric()));
        !w.is_empty() && !LABELS.contains(&w.as_str())
    });
    let mut left = rest.join(" ");
    if text.ends_with(char::is_whitespace) {
        left.push(' ');
    }
    (code, left)
}

fn at_postcode(v: &View, p: &Postcode, lang: usize, from: Option<Coord>) -> Result<Answer> {
    let at = Coord::new(p.lon, p.lat);
    let town = match p.doc {
        NONE => None,
        doc => Some(v.hit(doc, lang, None, 1.0)?),
    };
    let code: Vec<u8> = p.code.iter().copied().take_while(|b| *b != 0).collect();
    let box_of = |b: [i32; 4]| BBox {
        min: Coord::new(b[0], b[1]),
        max: Coord::new(b[2], b[3]),
    };
    Ok(Answer {
        doc: NONE,
        what: What::Point,
        strength: None,
        hit: Hit {
            id: id_text(unpack_id(u64::from(p.id[1]) << 32 | u64::from(p.id[0]))),
            class: "postcode".into(),
            name: String::from_utf8_lossy(&code).into_owned(),
            address: town.map_or(String::new(), |t| match t.address.is_empty() {
                true => t.name,
                false => format!("{}, {}", t.name, t.address),
            }),
            position: degrees(at),
            bbox: (p.bbox[0] != p.bbox[2] || p.bbox[1] != p.bbox[3])
                .then(|| api::box_degrees(box_of(p.bbox))),
            distance: from.map(|f| metres(f, at)),
            score: 1.0,
            source: None,
        },
    })
}

/// Stations are mapped without the word for a station, which Chinese,
/// Japanese and Korean write together with the name: "東京駅" is "東京" there.
fn station_apart(text: &str) -> String {
    match text.char_indices().next_back() {
        Some((i, '駅' | '站' | '역')) if text[..i].ends_with(char::is_alphabetic) => {
            format!("{} {}", &text[..i], &text[i..])
        }
        _ => text.to_owned(),
    }
}

/// Does the text only name a kind of places, as «аптека» does? Then those
/// nearby are meant.
pub fn is_category(text: &str) -> bool {
    let q = Query::new(text, 0, None, None);
    !q.words.is_empty() && q.only_category()
}

/// Flats, entrances and floors are not in the data: the word and its number
/// are taken out when another number is left for the house.
fn drop_flats(tokens: &mut Vec<Token>) {
    // The number follows, or it stands before the word, as in Kazakh.
    const BEFORE: &str = " кв квартира оф офис ком комната каб кабинет помещение apt apartment flat suite unit office room ";
    const AFTER: &str =
        " пәтер патер подъезд под этаж эт қабат кіреберіс кеңсе бөлме floor entrance ";
    let is =
        |list: &str, t: Option<&Token>| t.is_some_and(|t| list.contains(&format!(" {} ", t.norm)));
    let mut i = 0;
    while i < tokens.len() {
        let number = |j: usize| tokens.get(j).is_some_and(|t| t.number);
        let (next, prev) = (number(i + 1), i > 0 && number(i - 1));
        // "2 подъезд 3 этаж", but «подъезд 2 этаж 3».
        let of_next = is(AFTER, tokens.get(i + 2));
        let first = if is(BEFORE, tokens.get(i)) && next {
            i
        } else if is(BEFORE, tokens.get(i)) || is(AFTER, tokens.get(i)) {
            let both = next && prev && of_next && !number(i + 3);
            if next && !both {
                i
            } else {
                i.saturating_sub(1)
            }
        } else {
            i += 1;
            continue;
        };
        let numbers = tokens.iter().filter(|t| t.number).count();
        if (next || prev) && numbers > 1 {
            tokens.drain(first..first + 2);
            i = first;
        } else {
            i += 1;
        }
    }
}

impl Query {
    pub fn new(text: &str, lang: usize, from: Option<Coord>, area: Option<BBox>) -> Self {
        let mut tokens = text::tokenize(&station_apart(text));
        tokens.retain(|t| !t.key.is_empty());
        drop_flats(&mut tokens);
        tokens.truncate(MAX_WORDS);
        let ended = !text.ends_with(char::is_alphanumeric);
        let n = tokens.len();
        let content = |t: &Token| t.kind.is_none();
        let any = tokens.iter().any(content);
        // "улица пер…": the last word is the beginning of a name.
        let last_is_name = !any && n > 1 && !ended;
        let near = tokens.iter().any(|t| t.kind == Some(Kind::Near));
        let mut words: Vec<Word> = Vec::with_capacity(n);
        for (i, t) in tokens.into_iter().enumerate() {
            let open = i + 1 == n && !ended;
            words.push(Word {
                raw: text::key(&t.norm),
                open,
                content: content(&t) || !any && (!last_is_name || open),
                t,
            });
        }
        let keys: Vec<&str> = words.iter().map(|w| w.t.key.as_str()).collect();
        let mut categories = Vec::new();
        for i in 0..n {
            for (id, len, quality) in lexicon::find(&keys[i..], !ended) {
                categories.push((id, ((1u16 << len) - 1) << i, quality));
            }
        }
        for c in &categories {
            // "сауда орталығы" may hold role words: now they matter.
            for (i, w) in words.iter_mut().enumerate() {
                w.content |= c.1 >> i & 1 == 1 && c.1.count_ones() > 1;
            }
        }
        Self {
            words,
            near,
            exact: false,
            lang,
            from,
            area,
            categories,
        }
    }

    /// All words name a category: what counts is how close it is.
    pub fn only_category(&self) -> bool {
        let content = (0..self.words.len())
            .filter(|&i| self.words[i].content)
            .fold(0u16, |a, i| a | 1 << i);
        self.categories
            .iter()
            .any(|c| c.2 >= 0.9 && content & !c.1 == 0)
    }

    fn weight(&self, i: usize) -> f32 {
        let w = &self.words[i];
        if w.content {
            if w.t.number { 0.8 } else { 1.0 }
        } else {
            match w.t.kind {
                Some(Kind::Stop | Kind::Near | Kind::House | Kind::Block) => 0.0,
                // One letter is too little to insist on.
                Some(_) if w.t.norm.chars().count() == 1 => 0.05,
                // "8 мкр" is the name itself, "улица Абая" is not.
                Some(Kind::Microdistrict)
                    if [i.wrapping_sub(1), i + 1]
                        .iter()
                        .any(|j| self.words.get(*j).is_some_and(|w| w.t.number)) =>
                {
                    0.8
                }
                _ => 0.3,
            }
        }
    }
}

/// Reads postings of terms into one table of documents.
struct Collector<'v, 'a> {
    v: &'v View<'a>,
    left: usize,
    found: Vec<Found>,
    index: Map<u32>,
}

impl Collector<'_, '_> {
    /// `words` get `quality` in every document of these terms.
    fn add(&mut self, terms: Range<u64>, words: u16, quality: f32, share: usize) -> Result<()> {
        let count = terms.end.saturating_sub(terms.start).clamp(1, 1 << 20) as usize;
        // Documents are numbered by importance: the head of a long list
        // holds the ones worth showing.
        let per_list = (share / count).max(8);
        let budget = share.max(8).min(self.left);
        let mut used = 0;
        for list in self.v.postings.from(terms.start)?.take(count) {
            if used >= budget {
                break;
            }
            let mut c = Cursor::new(list?);
            let n = usize::try_from(c.varint()?).unwrap_or(usize::MAX);
            let mut doc = 0u32;
            for _ in 0..n.min(per_list).min(budget - used) {
                doc = doc.wrapping_add(c.varint()? as u32);
                let payload = c.u8()?;
                used += 1;
                self.put(doc, payload, words, quality);
            }
        }
        self.left -= used.min(self.left);
        Ok(())
    }

    fn put(&mut self, doc: u32, payload: u8, words: u16, quality: f32) {
        let at = *self.index.entry(doc).or_insert_with(|| {
            self.found.push(Found {
                doc,
                ..Default::default()
            });
            self.found.len() as u32 - 1
        });
        let f = &mut self.found[at as usize];
        let field = payload & 0xf0;
        if field == FIELD_CATEGORY {
            if quality * words.count_ones() as f32 > f.category.1 * f.category.0.count_ones() as f32
            {
                f.category = (words, quality);
            }
            return;
        }
        let q = quality
            * match field {
                FIELD_NAME => 1.0,
                FIELD_BRAND => 0.9,
                _ => 0.95,
            };
        let q = (q * 255.0) as u8;
        for (i, w) in f.words.iter_mut().enumerate() {
            if words >> i & 1 == 1 {
                *w = (*w).max(q);
            }
        }
        let len = payload & 15;
        if f.len == 0 || len < f.len {
            f.len = len;
        }
    }
}

fn collect<'v, 'a>(v: &'v View<'a>, q: &Query) -> Result<Collector<'v, 'a>> {
    let budget = if q.exact { FEW_POSTINGS } else { MAX_POSTINGS };
    let mut c = Collector {
        v,
        left: budget,
        found: Vec::new(),
        index: Map::default(),
    };
    let one = |r: u64| r..r.saturating_add(1);
    let share = budget / (q.words.len() + 1).clamp(2, 6);
    let mut nodes = FUZZY_NODES;
    for (id, mask, quality) in &q.categories {
        if let Some(t) = v.dict.get(lexicon::term(*id).as_bytes())? {
            c.add(one(t), *mask, *quality, share)?;
        }
    }
    let content: Vec<usize> = (0..q.words.len()).filter(|&i| q.words[i].content).collect();
    for &i in &content {
        let w = &q.words[i];
        let bit = 1u16 << i;
        let key = w.t.key.as_bytes();
        let exact = v.dict.get(key)?;
        if let Some(t) = exact {
            c.add(one(t), bit, 1.0, share)?;
        }
        if w.t.number {
            continue;
        }
        let mut known = exact.is_some();
        if w.open
            && let Some((r, _)) = v.dict.prefix(w.raw.as_bytes())?
        {
            known = true;
            // Few letters fit everything; more letters say more.
            let quality = 0.7 + 0.02 * w.raw.len().min(10) as f32;
            c.add(r, bit, quality, share)?;
        }
        // Three letters: one mistake is a third of the word, so only when
        // nothing else fits.
        if key.len() < 3 || key.len() == 3 && known || q.exact && known {
            continue;
        }
        // The walk goes all over the dictionary.
        let mut pages = Pages::default();
        pages.add(v.dict.bytes());
        pages.read();
        for max in 1..=2u8 {
            if max == 2 && (known || key.len() < 6) {
                break;
            }
            let budget = nodes.min(FUZZY_NODES / 3);
            let mut f = Fuzzy {
                key,
                max,
                prefix: w.open && key.len() >= 5,
                tail: if !w.open && key.len() >= 8 { 3 } else { 0 },
                budget,
            };
            let mut hits: Vec<(Range<u64>, u8)> = Vec::new();
            v.dict.fuzzy(&mut f, &mut |r, d| {
                if d > 0 && hits.len() < 4000 {
                    hits.push((r, d));
                }
            })?;
            nodes -= budget - f.budget;
            hits.sort_by_key(|h| h.1);
            hits.truncate(400);
            let n = hits.len().max(1);
            read_lists(v, hits.iter().map(|h| h.0.start));
            for (r, d) in hits {
                let quality = if d == 1 { 0.7 } else { 0.5 };
                c.add(r, bit, quality, (share / 4 / n).max(16))?;
            }
        }
    }
    // "толеби" for "Толе би" is a term of its own; here is the reverse.
    for p in content.windows(2) {
        let (a, b) = (&q.words[p[0]], &q.words[p[1]]);
        if p[1] != p[0] + 1 || b.t.number {
            continue;
        }
        let mask = 1u16 << p[0] | 1 << p[1];
        let joined = text::joined(&a.t, &b.t);
        if let Some(t) = v.dict.get(joined.as_bytes())? {
            c.add(one(t), mask, 0.95, share / 4)?;
        } else if b.open
            && let Some((r, _)) = v
                .dict
                .prefix(text::key(&format!("{}{}", a.t.norm, b.t.norm)).as_bytes())?
        {
            c.add(r, mask, 0.8, share / 8)?;
        }
    }
    Ok(c)
}

/// Brings the beginnings of these posting lists into memory.
fn read_lists(v: &View, terms: impl Iterator<Item = u64> + Clone) {
    let mut pages = Pages::default();
    pages.items(v.postings.offsets, terms.clone().map(Table::entry));
    pages.read();
    let mut pages = Pages::default();
    terms.for_each(|t| pages.start(v.postings.near(t).unwrap_or(&[])));
    pages.read();
}

/// The documents worth a look, as numbers in the list of those found. When
/// the words are known, the best have most of them in the name and are among
/// the most important; the others would be read from all over the disk.
fn worth_a_look(q: &Query, found: &[Found]) -> Vec<u32> {
    let mut all: Vec<u32> = (0..found.len() as u32).collect();
    if q.exact && all.len() > LOOKED_AT {
        let key = |i: &u32| {
            let f = &found[*i as usize];
            let words = f.words.iter().filter(|w| **w > 0).count() as u32;
            (Reverse(words.max(f.category.0.count_ones())), f.doc)
        };
        all.select_nth_unstable_by_key(LOOKED_AT, key);
        all.truncate(LOOKED_AT);
        all.sort_unstable();
    }
    all
}

/// Brings into memory what stage one reads: the documents that were found
/// and those right above them.
fn read_documents(v: &View, docs: impl Iterator<Item = u32> + Clone) {
    let mut pages = Pages::default();
    pages.items(v.docs, docs.clone().map(|d| d as usize));
    pages.read();
    let above = docs
        .filter_map(|d| v.docs.get(d as usize))
        .flat_map(|d| [d.parent as usize, d.zone as usize]);
    let mut pages = Pages::default();
    pages.items(v.docs, above);
    pages.read();
}

/// Brings into memory what stage two reads: records, names, lists of houses.
fn read_records(v: &View, docs: impl Iterator<Item = u32> + Clone, houses: bool) {
    let mut pages = Pages::default();
    pages.items(
        v.records.offsets,
        docs.clone().map(|d| Table::entry(d.into())),
    );
    pages.read();
    let mut pages = Pages::default();
    docs.clone()
        .for_each(|d| pages.start(v.records.near(d.into()).unwrap_or(&[])));
    pages.read();
    let mut pages = Pages::default();
    let mut lists = Vec::new();
    for r in docs.filter_map(|d| v.record(d).ok()) {
        for (_, at) in &r.names {
            let at = usize::try_from(*at).ok();
            pages.start(at.and_then(|a| v.strings.get(a..)).unwrap_or(&[]));
        }
        lists.extend(r.houses.filter(|_| houses));
    }
    pages.items(v.houses.offsets, lists.iter().map(|l| Table::entry(*l)));
    pages.read();
    let mut pages = Pages::default();
    lists
        .iter()
        .for_each(|l| pages.start(v.houses.near(*l).unwrap_or(&[])));
    pages.read();
}

/// Matches of the words with the address above a document.
struct Context<'c, 'v, 'a> {
    c: &'c Collector<'v, 'a>,
    known: Map<Words>,
}

impl Context<'_, '_, '_> {
    fn of(&mut self, doc: u32, depth: u8) -> Words {
        let Some(d) = self.c.v.docs.get(doc as usize) else {
            return Words::default();
        };
        let mut out = self.up(d.parent, depth);
        if d.zone != NONE && d.zone != doc {
            merge(&mut out, &self.up(d.zone, depth.max(6)));
        }
        out
    }

    fn up(&mut self, doc: u32, depth: u8) -> Words {
        if doc == NONE || depth > 8 {
            return Words::default();
        }
        if let Some(w) = self.known.get(&doc) {
            return *w;
        }
        let mut out = self.of(doc, depth + 1);
        if let Some(&i) = self.c.index.get(&doc) {
            let f = &self.c.found[i as usize];
            let matched = f.words.iter().filter(|w| **w > 0).count() as f32;
            // Half a name of a region is weak evidence.
            let whole = (matched / f32::from(f.len.max(1))).min(1.0);
            // «Алматы» after a street is the city before it is the region.
            let wide = match self.c.v.class(doc) {
                Class::REGION | Class::DISTRICT => 0.88,
                _ => 1.0,
            };
            let part = wide * (0.6 + 0.4 * whole);
            let own = f.words.map(|w| (f32::from(w) * part) as u8);
            merge(&mut out, &own);
        }
        self.known.insert(doc, out);
        out
    }
}

fn merge(a: &mut Words, b: &Words) {
    a.iter_mut().zip(b).for_each(|(a, b)| *a = (*a).max(*b));
}

/// 1 at the point, about 0.75 in 3 km, 0.5 in 30 km, 0 beyond 3000 km.
fn nearness(from: Coord, to: Coord) -> f32 {
    let km = geocore::geodesy::haversine(from, to) as f32 / 1000.0;
    (1.0 - (1.0 + km / 0.3).ln() / 10_001f32.ln()).max(0.0)
}

fn run(v: &View, q: &Query, limit: usize) -> Result<Vec<Answer>> {
    if !q.words.iter().any(|w| w.content) {
        return Ok(Vec::new());
    }
    let c = collect(v, q)?;
    let chosen = worth_a_look(q, &c.found);
    read_documents(v, chosen.iter().map(|i| c.found[*i as usize].doc));
    let mut context = Context {
        c: &c,
        known: Map::default(),
    };
    let weights: Vec<f32> = (0..q.words.len()).map(|i| q.weight(i)).collect();
    let content: Vec<usize> = (0..q.words.len()).filter(|&i| q.words[i].content).collect();
    let total: f32 = content.iter().map(|&i| weights[i]).sum();

    // Words that are names of big cities: beside other words they say where.
    let mut towns = 0u16;
    // The greatest come first in the file: no need to read all the others.
    let great = v.docs.partition_point(|d| d.rank > 52_000);
    for f in c.found.iter().filter(|f| (f.doc as usize) < great) {
        let big = |d: &Doc| d.class == Class::CITY.0 && d.rank > 52_000;
        if v.docs.get(f.doc as usize).is_some_and(big) {
            let exact = |i: &usize| f.words[*i] >= 240;
            let mask = content
                .iter()
                .filter(|i| exact(i))
                .fold(0, |a, i| a | 1 << i);
            if u32::from(f.len) <= u16::count_ones(mask) {
                towns |= mask;
            }
        }
    }
    let close = q.near || q.only_category();

    // Stage one: cheap score for every document found.
    let mut scored: Vec<(f32, u32)> = Vec::with_capacity(chosen.len());
    for n in chosen {
        let f = &c.found[n as usize];
        let Some(d) = v.docs.get(f.doc as usize) else {
            return Err(Corrupt("document number").into());
        };
        let layer = Class(d.class).layer();
        let line = matches!(layer, Some(Layer::Road | Layer::Waterway));
        if let Some(a) = &q.area
            && !line
            && !a.contains(d.coord())
            && !matches!(layer, Some(Layer::Place))
        {
            continue;
        }
        let up = context.of(f.doc, 0);
        let mut sum = 0.0;
        let mut own = 0;
        for &i in &content {
            let mut m = f32::from(f.words[i].max((f32::from(up[i]) * 0.92) as u8)) / 255.0;
            own += u32::from(f.words[i] > 0);
            if f.category.0 >> i & 1 == 1 {
                m = m.max(f.category.1 * 0.95);
            }
            if m == 0.0 && q.words[i].t.number && matches!(layer, Some(Layer::Road | Layer::Place))
            {
                m = 0.45; // perhaps a house
            }
            sum += weights[i] * m;
        }
        let cover = if f.category.0 != 0 {
            0.85
        } else {
            (own as f32 / f32::from(f.len.max(1))).min(1.0)
        };
        let rank = match v.unit(f.doc) {
            Some(_) => d.rank.max(UNIT_RANK),
            None => d.rank,
        };
        let mut s = sum / total * (0.8 + 0.2 * cover) + RANK * f32::from(rank) / 65535.0;
        if let Some(from) = q.from {
            let weight = if close { 0.5 } else { 0.15 };
            s += weight * nearness(from, d.coord());
        }
        scored.push((s, n));
    }
    let refined = REFINE.max(limit * 3);
    if scored.len() > refined {
        scored.select_nth_unstable_by(refined, |a, b| b.0.total_cmp(&a.0));
        scored.truncate(refined);
    }
    scored.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));

    // Stage two: names word by word, then houses and crossings.
    let mut out: Vec<Candidate> = Vec::new();
    let mut crossings_left = MAX_CROSSINGS;
    let numbers = house_numbers(q);
    let docs = scored.iter().map(|s| c.found[s.1 as usize].doc);
    read_records(v, docs, !numbers.is_empty());
    for (_, n) in scored {
        let f = &c.found[n as usize];
        let up = context.of(f.doc, 0);
        refine(
            v,
            q,
            &c,
            f,
            &up,
            towns,
            &weights,
            &numbers,
            &mut crossings_left,
            &mut out,
        )?;
    }
    finish(out, limit)
}

/// House numbers written in the query: words they take, longest first.
fn house_numbers(q: &Query) -> Vec<(u16, HouseNumber)> {
    let mut out = Vec::new();
    for (i, w) in q.words.iter().enumerate() {
        if !w.t.number {
            continue;
        }
        // The number and what may continue it: "10 / 2", "10 к 2", "10 а".
        let mut s = w.t.norm.clone();
        let mut mask = 1u16 << i;
        // "С1715" was split into a letter and a number.
        if let Some(p) = i.checked_sub(1).map(|p| &q.words[p])
            && w.t.glue == '\0'
            && p.t.norm.chars().count() == 1
            && let Some(n) = HouseNumber::parse(&format!("{}{s}", p.t.norm))
        {
            out.push((mask | 1 << (i - 1), n));
        }
        let mut forms = vec![(mask, s.clone())];
        for (j, n) in q.words.iter().enumerate().skip(i + 1).take(4) {
            let letter = n.t.norm.chars().count() == 1;
            let block = n.t.kind == Some(Kind::Block);
            let glued = matches!(n.t.glue, '/' | '-' | '\0' | '\\');
            let after_block = q.words[j - 1].t.kind == Some(Kind::Block);
            if !(letter || block || glued && n.t.number || after_block) {
                break;
            }
            s.push(' ');
            s.push_str(&n.t.norm);
            mask |= 1 << j;
            forms.push((mask, s.clone()));
        }
        out.extend(
            forms
                .into_iter()
                .rev()
                .filter_map(|(m, s)| Some((m, HouseNumber::parse(&s)?))),
        );
    }
    out
}

struct Match {
    words: [f32; MAX_WORDS],
    /// Share of the name that the query covers.
    cover: f32,
    kinds: u32,
}

/// Quality of one query word against one word of a name.
fn compare(w: &Word, n: &Token) -> f32 {
    if w.t.norm == n.norm {
        // A word still being typed may well go on: «алма» is not yet a
        // reason to put the shop «Алма» above the city.
        return match w.raw.len() {
            _ if !w.open || w.t.number => 1.0,
            0..=2 => 0.86,
            _ => 0.94,
        };
    }
    if w.t.number || n.number {
        return if w.t.key == n.key { 0.98 } else { 0.0 };
    }
    let raw = text::key(&n.norm);
    if w.raw == raw {
        return if w.open { 0.93 } else { 0.98 };
    }
    if w.t.key == n.key {
        return if w.open { 0.91 } else { 0.94 };
    }
    let bare = text::plain_key(&n.norm);
    if let Some(b) = &bare
        && (*b == w.raw || w.open && b.starts_with(&w.raw))
    {
        return 0.8 + 0.12 * w.raw.len() as f32 / b.len() as f32;
    }
    if w.open && raw.starts_with(&w.raw) {
        return 0.8 + 0.12 * w.raw.len() as f32 / raw.len() as f32;
    }
    let (a, b) = (w.t.key.as_bytes(), n.key.as_bytes());
    if a.len() < 3 || a.len() == 3 && b.len() < 3 {
        return 0.0;
    }
    let max = if a.len() < 6 { 1 } else { 2 };
    let mut d = text::distance(a, b, max);
    if d.is_none_or(|d| d > 1) && a.len() >= 8 {
        // A mistake in the ending: the whole words are closer than the stems.
        let whole = text::distance(w.raw.as_bytes(), raw.as_bytes(), max);
        d = d.into_iter().chain(whole).min();
    }
    if d.is_none() && w.open && a.len() >= 5 {
        let cut = b.len().min(a.len());
        d = text::distance(a, &b[..cut], max).map(|d| d.max(1));
    }
    match d {
        // The same mistake costs less in a long word.
        // People rarely miss the first letter.
        Some(d) => {
            let first = if a[0] == b[0] { 0.0 } else { 0.06 };
            (0.88 - first - 0.9 * f32::from(d) / a.len() as f32).max(0.3)
        }
        None => 0.0,
    }
}

fn match_name(q: &Query, name: &str) -> Match {
    let n = text::analyze(name);
    let mut m = Match {
        words: [0.0; MAX_WORDS],
        cover: 0.0,
        kinds: n.kinds,
    };
    let mut used = [false; 32];
    let words = &n.words[..n.words.len().min(32)];
    let mut covered = 0.0;
    let mut next = 0;
    for (i, w) in q.words.iter().enumerate() {
        if !w.content {
            continue;
        }
        let mut best = (0.0f32, 0);
        for (j, t) in words.iter().enumerate() {
            if !used[j] {
                // Prefer the natural order among equal words.
                let s = compare(w, t) - if j == next { 0.0 } else { 0.001 };
                if s > best.0 {
                    best = (s, j);
                }
            }
        }
        if best.0 > 0.0 {
            used[best.1] = true;
            next = best.1 + 1;
            m.words[i] = best.0;
            covered += best.0;
        }
    }
    // One word in the query, two in the name and the other way round.
    for (i, w) in q.words.iter().enumerate() {
        if !w.content || w.t.number || m.words[i] >= 0.9 {
            continue;
        }
        for (j, p) in words.windows(2).enumerate() {
            if !p[1].number && text::joined(&p[0], &p[1]) == w.t.key {
                covered += 2.0 - m.words[i];
                m.words[i] = 0.95;
                (used[j], used[j + 1]) = (true, true);
            }
        }
        if let Some(b) = q.words.get(i + 1).filter(|b| b.content && !b.t.number) {
            let joined = text::joined(&w.t, &b.t);
            if let Some(j) = words.iter().position(|t| t.key == joined) {
                covered += 1.0 - m.words[i] - m.words[i + 1];
                (m.words[i], m.words[i + 1]) = (0.95, 0.95);
                used[j] = true;
            }
        }
    }
    m.cover = (covered / words.len().max(1) as f32).clamp(0.0, 1.0);
    // «Алматы» means the city, not «Алматы облысы».
    let asked = |k: Kind| q.words.iter().any(|w| w.t.kind == Some(k));
    if [Kind::Region, Kind::District]
        .iter()
        .any(|k| n.kinds & k.bit() != 0 && !asked(*k))
    {
        m.cover *= 0.6;
    }
    m
}

/// Roles a document has by its class.
pub(crate) fn class_kinds(c: Class) -> u32 {
    match c {
        Class::CITY | Class::TOWN => Kind::City.bit(),
        Class::VILLAGE | Class::HAMLET => Kind::Village.bit(),
        Class::REGION => Kind::Region.bit(),
        Class::DISTRICT => Kind::District.bit(),
        Class::SUBURB | Class::NEIGHBOURHOOD => Kind::Microdistrict.bit(),
        Class::LAKE | Class::RESERVOIR | Class::OCEAN => Kind::Water.bit(),
        Class::RIVER | Class::CANAL | Class::STREAM => Kind::River.bit(),
        Class::PEAK => Kind::Peak.bit(),
        _ => 0,
    }
}

#[allow(clippy::too_many_arguments)]
fn refine(
    v: &View,
    q: &Query,
    c: &Collector,
    f: &Found,
    up: &Words,
    towns: u16,
    weights: &[f32],
    numbers: &[(u16, HouseNumber)],
    crossings_left: &mut usize,
    out: &mut Vec<Candidate>,
) -> Result<()> {
    let d = v.doc(f.doc)?;
    let r = v.record(f.doc)?;
    let class = Class(d.class);
    let layer = class.layer();
    let road = layer == Some(Layer::Road);
    let mut kinds = class_kinds(class);
    let sum =
        |words: &[f32; MAX_WORDS]| -> f32 { words.iter().zip(weights).map(|(m, w)| m * w).sum() };

    let asked_unit = q
        .words
        .iter()
        .any(|w| matches!(w.t.kind, Some(Kind::Region | Kind::District)));
    let mut best: Option<(f32, Match)> = None;
    // A region that stands under the name of a settlement: which one is it?
    let unit = v.unit(f.doc);
    let (mut as_place, mut as_unit) = (0.0f32, 0.0f32);
    let asked_place = q
        .words
        .iter()
        .any(|w| matches!(w.t.kind, Some(Kind::City | Kind::Village)));
    let full: f32 = (0..q.words.len())
        .filter(|&i| q.words[i].content)
        .map(|i| weights[i])
        .sum();
    let mut languages = 0u32;
    for (kind, at) in &r.names {
        // Well known places have dozens of these; the own name comes first.
        if *kind == NAME_OTHER {
            languages += 1;
            if best.as_ref().is_some_and(|b| b.0 >= 0.8 * full) {
                continue;
            }
        }
        // The "brand" of an airport is the town that owns it.
        if *kind == NAME_BRAND && class == Class::AIRPORT {
            continue;
        }
        let name = v.string(*at)?;
        let mut m = match_name(q, name);
        // "Table Mountain (Maclear's beacon)": the remark is a help for the
        // reader, not a part of the name that is missing in the query. Of a
        // street it tells which of several is meant.
        if !road
            && let Some((name, _)) = name.split_once('(')
            && !name.trim().is_empty()
        {
            let short = match_name(q, name);
            if sum(&short.words) >= sum(&m.words) {
                m.cover = m.cover.max(short.cover * 0.95);
            }
        }
        kinds |= m.kinds;
        if *kind == NAME_BRAND || *kind == NAME_ALT {
            m.words.iter_mut().for_each(|w| *w *= 0.95);
        }
        if *kind == NAME_OTHER {
            // The word for "region" in these languages is not known here.
            let unit = matches!(class, Class::REGION | Class::DISTRICT);
            if unit && !asked_unit {
                m.cover *= 0.6;
            }
            m.words.iter_mut().for_each(|w| *w *= 0.9);
        }
        let s = sum(&m.words) * (0.8 + 0.2 * m.cover);
        let side = if *kind < NAME_ALT {
            &mut as_place
        } else {
            &mut as_unit
        };
        *side = side.max(s);
        if best.as_ref().is_none_or(|b| s > b.0) {
            best = Some((s, m));
        }
    }
    let unit = unit.filter(|_| as_unit >= 0.9 * as_place && !asked_place);
    let mut m = best.map_or(
        Match {
            words: [0.0; MAX_WORDS],
            cover: 0.0,
            kinds: 0,
        },
        |b| b.1,
    );
    let named = m.words.iter().any(|w| *w > 0.0);
    let by_category = f.category.0 != 0;
    if !named && !by_category {
        return Ok(());
    }
    let own = m.words;
    if by_category {
        for (i, w) in m.words.iter_mut().enumerate() {
            if f.category.0 >> i & 1 == 1 {
                *w = w.max(f.category.1 * 0.97);
            }
        }
        // «кофе»: a cafe is as good as a shop with that word in the name.
        m.cover = m.cover.max(0.9);
    }
    // The address explains the rest, but not the same word twice when the
    // name itself is the better reading.
    for (i, w) in m.words.iter_mut().enumerate() {
        if q.words.get(i).is_some_and(|w| w.content) {
            *w = w.max(f32::from(up[i]) / 255.0 * 0.95);
        }
    }

    // Role words: «проспект», «область», "city".
    let mut above = 0u32;
    if up.iter().any(|w| *w > 0) {
        above = v
            .ancestors(f.doc)
            .chain((d.zone != NONE).then_some(d.zone))
            .fold(0, |k, a| {
                k | class_kinds(v.class(a)) | if v.is_road(a) { Kind::STREETS } else { 0 }
            });
    }
    if road && kinds & Kind::STREETS == 0 {
        kinds |= Kind::Street.bit();
    }
    for (i, w) in q.words.iter().enumerate() {
        if let Some(k) = w.t.kind.filter(|_| !w.content) {
            m.words[i] = if kinds & k.bit() != 0 {
                1.0
            } else if above & k.bit() != 0 {
                0.9
            } else if road && k.bit() & Kind::STREETS != 0 {
                0.3
            } else {
                0.0
            };
        }
    }

    // "8 мкр": this number names a block; it is not a house or a street.
    let mut confusion = 0.0;
    for i in 0..q.words.len() {
        let is_block = q.words[i].t.number
            && [i.wrapping_sub(1), i + 1].iter().any(|j| {
                q.words
                    .get(*j)
                    .is_some_and(|w| w.t.kind == Some(Kind::Microdistrict))
            });
        if is_block && up[i] == 0 && (own[i] == 0.0 || kinds & Kind::Microdistrict.bit() == 0) {
            confusion = 0.25;
        }
        // "мкр 8 10": the first of two neighbours is meant.
        if is_block && own[i] > 0.0 {
            confusion = 0.0;
            break;
        }
    }

    // «Астана 4-ші көше» is the fourth street of the city, not the house 4
    // on the street «Астана».
    let mask = |words: &dyn Fn(usize) -> bool| {
        (0..q.words.len())
            .filter(|&i| q.words[i].content && words(i))
            .fold(0u16, |a, i| a | 1 << i)
    };
    let own_mask = mask(&|i| own[i] > 0.0);
    let elsewhere = mask(&|i| up[i] > 0) & towns & !own_mask != 0;
    if road && own_mask & !towns == 0 && !elsewhere && mask(&|_| true) != own_mask {
        confusion += 0.06;
    }

    // The station «Кайранколь» stands in the village «Кайранколь»: the bare
    // name means the village.
    if layer == Some(Layer::Poi)
        && !by_category
        && is_settlement(v.class(d.parent))
        && let Some(&town) = c.index.get(&d.parent)
        && (0..q.words.len())
            .filter(|&i| q.words[i].content)
            .all(|i| own[i] > 0.0 && c.found[town as usize].words[i] >= 150)
    {
        confusion += 0.03;
    }

    // What people of many languages have a name for is what they look for:
    // the tower in Paris, not a cafe called after it.
    let known = ((1.0 + languages as f32).ln() / FAMOUS.ln()).min(1.0);
    let rank = match unit {
        Some(_) => d.rank.max(UNIT_RANK),
        None => d.rank,
    };
    let rank = f32::from(rank) / 65535.0;
    let rank = rank + (1.0 - rank) * FAME * known;
    let total: f32 = weights.iter().sum::<f32>().max(0.1);
    let score = |words: &[f32; MAX_WORDS], cover: f32, at: Coord| -> f32 {
        let text = sum(words) / total;
        let mut near = 0.0;
        let mut near_weight = 0.0;
        if let Some(from) = q.from {
            near = nearness(from, at);
            near_weight = if q.near || q.only_category() {
                0.4
            } else {
                0.12
            };
        }
        let match_weight = 1.0 - RANK - near_weight;
        match_weight * text * (0.85 + 0.15 * cover) + RANK * rank + near_weight * near - confusion
    };
    let allowed = |at: Coord| q.area.is_none_or(|a| a.contains(at));

    // Houses of this street or place.
    let mut house_found = false;
    if let Some(list) = r.houses {
        // Words the name and the address leave open.
        let free: u16 = (0..q.words.len())
            .filter(|&i| m.words[i] < 0.5 || !q.words[i].content)
            .fold(0, |a, i| a | 1 << i);
        let mut wanted = numbers.iter().filter(|(mask, _)| {
            q.words
                .iter()
                .enumerate()
                .all(|(i, w)| mask >> i & 1 == 0 || free >> i & 1 == 1 || !w.t.number)
        });
        if let Some((mask, number)) = wanted.next() {
            let mut close: Vec<(f32, RawHouse)> = Vec::new();
            for h in HouseIter::new(v.houses.get(list)?) {
                let h = h?;
                if h.lead < number.lead {
                    continue;
                }
                if h.lead > number.lead {
                    break;
                }
                let have = if h.rest.is_empty() && !h.whole {
                    Vec::new()
                } else {
                    HouseNumber::parse(&h.label()).unwrap_or_default().parts
                };
                let quality = if have == number.parts {
                    1.0
                } else if have.starts_with(&number.parts) {
                    0.7 // "10/2" for "10"
                } else if number.parts.starts_with(&have) {
                    0.6 // "10" for "10/2"
                } else {
                    continue;
                };
                close.push((quality, h));
            }
            // Stable: outlines come before points.
            close.sort_by(|a, b| b.0.total_cmp(&a.0));
            let exact = close.first().is_some_and(|c| c.0 == 1.0);
            let mut taken = 0;
            for (quality, h) in close {
                if taken == 3 || taken > 0 && exact && !q.words.last().is_some_and(|w| w.open) {
                    break;
                }
                if !allowed(h.at) {
                    continue;
                }
                let mut words = m.words;
                for (i, w) in words.iter_mut().enumerate() {
                    if mask >> i & 1 == 1 {
                        *w = quality;
                    }
                }
                let s = score(&words, m.cover, h.at);
                out.push(Candidate {
                    score: s,
                    answer: v.house_answer(f.doc, &h, q.lang, q.from, s)?,
                    line: true,
                });
                taken += 1;
                house_found |= quality == 1.0;
            }
        }
    }
    if house_found {
        return Ok(());
    }

    // An organisation at the written address.
    if let Some(h) = r.house
        && let Some(h) = HouseNumber::parse(v.string(h)?)
        && let Some((mask, _)) = numbers.iter().find(|n| n.1 == h)
    {
        for (i, w) in m.words.iter_mut().enumerate() {
            if mask >> i & 1 == 1 {
                *w = w.max(0.95);
            }
        }
    }

    // A crossing: this street and another one explain all the words.
    if road
        && let Some(list) = r.crossings
        && (0..q.words.len()).any(|i| q.words[i].content && m.words[i] < 0.5)
        && *crossings_left > 0
    {
        let mut cur = Cursor::new(v.crossings.get(list)?);
        let (mut other, mut lon, mut lat) = (0u32, i64::from(d.lon), i64::from(d.lat));
        while !cur.is_empty() && *crossings_left > 0 {
            *crossings_left -= 1;
            other = other.wrapping_add(cur.varint()? as u32);
            lon = lon.wrapping_add(cur.signed()?);
            lat = lat.wrapping_add(cur.signed()?);
            let Some(&i) = c.index.get(&other) else {
                continue;
            };
            let theirs = &c.found[i as usize].words;
            let mut words = m.words;
            let mut added = false;
            for (i, w) in words.iter_mut().enumerate() {
                let t = f32::from(theirs[i]) / 255.0;
                if own[i] < 0.5 && t > *w && q.words.get(i).is_some_and(|w| w.content) {
                    *w = t;
                    added = true;
                }
            }
            let complete = (0..q.words.len()).all(|i| !q.words[i].content || words[i] >= 0.5);
            let at = Coord::new(lon as i32, lat as i32);
            if !added || !complete || !allowed(at) || !v.is_road(other) {
                continue;
            }
            // Each pair is met from both sides; the better one came first.
            let (this, that) = (v.name(&r, class, q.lang)?, v.name_of(other, q.lang)?);
            let known = |a: &str, b: &str| {
                let name = format!("{a} / {b}");
                out.iter()
                    .any(|c| c.answer.hit.position == degrees(at) && c.answer.hit.name == name)
            };
            if known(&this, &that) || known(&that, &this) {
                continue;
            }
            // Two whole streets, and less likely than one object.
            let len = f32::from(c.found[i as usize].len.max(1));
            let matched = theirs.iter().filter(|w| **w > 0).count() as f32;
            let s = score(&words, m.cover * (matched / len).min(1.0), at) - 0.04;
            // «Абая Усть-Каменогорск» is a street in the city, not its
            // crossing with «Усть-Каменогорская».
            let theirs_mask = mask(&|i| own[i] < 0.5 && theirs[i] > 0);
            let s = if theirs_mask & !towns == 0 && theirs_mask != 0 {
                s - 0.08
            } else {
                s
            };
            out.push(Candidate {
                score: s,
                answer: Answer {
                    doc: f.doc,
                    what: What::Crossing,
                    strength: None,
                    hit: Hit {
                        id: id_text(unpack_id(r.id)),
                        class: class_name(class),
                        name: format!("{this} / {that}"),
                        address: v.address(f.doc, v.zone_at(f.doc, at), None, q.lang)?,
                        position: degrees(at),
                        bbox: None,
                        distance: q.from.map(|f| metres(f, at)),
                        score: round(s),
                        source: None,
                    },
                },
                line: true,
            });
        }
    }

    if !allowed(d.coord()) {
        return Ok(());
    }
    let s = score(&m.words, m.cover, unit.map_or(d.coord(), |u| u.at));
    let mut answer = v.answer(f.doc, q.lang, q.from, s)?;
    if let Some(u) = unit {
        answer.hit = v.unit_hit(u, q.lang, q.from, s)?;
    }
    out.push(Candidate {
        score: s,
        answer,
        line: layer != Some(Layer::Poi) && !is_settlement(class),
    });
    Ok(())
}

/// Sorts, drops the weak tail and repeated lines.
fn finish(mut out: Vec<Candidate>, limit: usize) -> Result<Vec<Answer>> {
    out.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.answer.hit.id.cmp(&b.answer.hit.id))
    });
    let floor = out.first().map_or(0.0, |c| c.score) * 0.45;
    let mut hits: Vec<Answer> = Vec::with_capacity(limit);
    let mut lines: Vec<bool> = Vec::new();
    for c in out {
        if hits.len() >= limit || c.score < floor {
            break;
        }
        let at = |h: &Hit| Coord::from_degrees(h.position[0], h.position[1]);
        let new = &c.answer.hit;
        let repeated = hits.iter().zip(&lines).any(|(h, line)| {
            let h = &h.hit;
            h.name == new.name
                && (h.address == new.address && (*line || c.line)
                    // Both platforms of a stop, two doors of one shop.
                    || h.class == new.class && metres(at(h), at(new)) < 200.0
                    || *line && c.line && h.class == new.class && metres(at(h), at(new)) < 1000.0)
        });
        if !repeated {
            lines.push(c.line);
            hits.push(c.answer);
        }
    }
    Ok(hits)
}
