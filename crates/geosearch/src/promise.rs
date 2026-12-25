//! How good an answer an index may have, from the dictionary and the first
//! postings only: with hundreds of countries most of them need not be asked.

use crate::api::SearchQuery;
use crate::format::*;
use crate::index::{SearchIndex, UNIT_RANK, View, lang_index};
use crate::query::{Query, class_kinds};
use geocore::Class;
use geocore::varint::Cursor;
use geoformat::Result;
use std::time::{Duration, Instant};

/// Documents read of one word: the most important come first.
const HEAD: usize = 2_000;
/// Bytes read at once by [`SearchIndex::warm`].
const PIECE: usize = 1 << 20;
/// Words that begin like the last one of the query.
const BEGINNINGS: usize = 16;

/// For being what the text calls it: a mountain, a city.
const ROLE: f32 = 0.05;

/// See [`SearchIndex::promise`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Promise {
    /// Near to the score of the best hit; for a comparison only.
    pub score: f32,
    /// Every word of the query is known here as it is written.
    pub complete: bool,
}

/// What is known of a word: documents by falling importance.
struct Known {
    quality: f32,
    /// Document and the number of words in its name.
    docs: Vec<(u32, u8, f32)>,
}

fn head(v: &View, term: u64, quality: f32, room: usize) -> Result<Vec<(u32, u8, f32)>> {
    let mut c = Cursor::new(v.postings.get(term)?);
    let n = usize::try_from(c.varint()?).unwrap_or(usize::MAX);
    let mut doc = 0u32;
    let mut out = Vec::with_capacity(n.min(room));
    for _ in 0..n.min(room) {
        doc = doc.wrapping_add(c.varint()? as u32);
        let payload = c.u8()?;
        let field = match payload & 0xf0 {
            FIELD_NAME => 1.0,
            FIELD_CATEGORY => 0.0,
            _ => 0.95,
        };
        out.push((doc, payload & 15, quality * field));
    }
    Ok(out)
}

impl SearchIndex {
    /// Reads what every promise needs from the disk, a fortieth of the file.
    /// After every piece `more` hears how long it took: it may wait to leave
    /// the disk to others, and says whether to go on.
    pub fn warm(&self, more: &mut dyn FnMut(Duration) -> bool) -> Result<()> {
        let start = Instant::now();
        let v = self.view()?;
        if !more(start.elapsed()) {
            return Ok(());
        }
        for part in [v.dict.bytes(), bytemuck::cast_slice(v.postings.offsets)] {
            for piece in part.chunks(PIECE) {
                let start = Instant::now();
                for b in piece.iter().step_by(4096) {
                    std::hint::black_box(*b);
                }
                if !more(start.elapsed()) {
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    /// What may be expected of [`SearchIndex::search`], many times cheaper.
    /// Mistakes in the text are not looked through: they promise nothing.
    pub fn promise(&self, q: &SearchQuery) -> Result<Promise> {
        let v = self.quick_view()?;
        let query = Query::new(&q.q, lang_index(&q.lang), None, None);
        let mut all: Vec<Known> = Vec::new();
        let mut complete = true;
        for w in query.words.iter().filter(|w| w.content && !w.t.number) {
            let mut known = Known {
                quality: 0.0,
                docs: Vec::new(),
            };
            if let Some(term) = v.dict.get(w.t.key.as_bytes())? {
                known.quality = 1.0;
                known.docs = head(&v, term, 1.0, HEAD)?;
            } else if w.open
                && let Some((terms, _)) = v.dict.prefix(w.raw.as_bytes())?
            {
                known.quality = 0.8;
                for term in terms.take(BEGINNINGS) {
                    known.docs.extend(head(&v, term, 0.8, HEAD / BEGINNINGS)?);
                }
                known.docs.sort_unstable_by_key(|d| d.0);
                known.docs.dedup_by_key(|d| d.0);
            }
            complete &= known.quality == 1.0;
            all.push(known);
        }
        if all.iter().all(|k| k.docs.is_empty()) {
            return Ok(Promise::default());
        }
        let asked = query
            .words
            .iter()
            .filter(|w| !w.content)
            .filter_map(|w| w.t.kind)
            .fold(0, |k, w| k | w.bit());
        let words = all.len() as f32;
        // Documents of all lists, in order; a word that a document lacks may
        // be found above it.
        let mut at = vec![0usize; all.len()];
        let mut best = 0.0f32;
        let role = if asked == 0 { 0.0 } else { ROLE };
        // Importance falls from document to document. Only those that may be
        // better are looked at: each may be a page to read from the disk.
        let mut highest = 1.0f32;
        while let Some(doc) = (all.iter().zip(&at))
            .filter_map(|(k, i)| k.docs.get(*i))
            .map(|d| d.0)
            .min()
        {
            let (mut text, mut own, mut len) = (0.0, 0, 15);
            for (k, i) in all.iter().zip(&mut at) {
                match k.docs.get(*i).filter(|d| d.0 == doc) {
                    Some(d) => {
                        *i += 1;
                        text += d.2;
                        own += 1;
                        len = len.min(d.1.max(1));
                    }
                    None => text += 0.85 * k.quality,
                }
            }
            let cover = (own as f32 / f32::from(len)).min(1.0);
            let text = 0.8 * text / words * (0.85 + 0.15 * cover);
            let unit = v.unit(doc).is_some();
            if !unit && text + 0.2 * highest + role <= best {
                continue;
            }
            let Some(d) = v.docs.get(doc as usize) else {
                break;
            };
            highest = f32::from(d.rank) / 65535.0;
            let rank = match unit {
                true => f32::from(UNIT_RANK) / 65535.0,
                false => highest,
            };
            let fits = class_kinds(Class(d.class)) & asked != 0;
            let score = text + 0.2 * rank + if fits { ROLE } else { 0.0 };
            best = best.max(score);
        }
        Ok(Promise {
            score: best,
            complete,
        })
    }
}
