//! Numbers the documents by importance and writes the sections.

use super::read::{SORT, Source, postcode_of};
use super::spill::SpillTable;
use super::streets::{Streets, crossings};
use super::*;
use crate::area::simplify;
use crate::dict;
use crate::table::TableWriter;
use anyhow::Context;
use geobuild::extsort::{Key, Merge, Record as Sorted, Sorter, Writer};
use geocore::varint::{self, Cursor};
use geoformat::{ContainerWriter, FileKind};
use rayon::prelude::*;

/// Names of all documents, each text stored once; frequent texts come first
/// and get short offsets.
struct Strings<'a> {
    data: Vec<u8>,
    at: HashMap<&'a str, u64>,
}

impl<'a> Strings<'a> {
    fn new(all: impl Iterator<Item = &'a str>) -> Self {
        let mut at: HashMap<&str, u64> = HashMap::new();
        all.for_each(|s| *at.entry(s).or_default() += 1);
        let mut list: Vec<_> = at.iter().map(|(s, n)| (*s, *n)).collect();
        list.sort_unstable_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        let mut data = Vec::new();
        for (s, _) in list {
            at.insert(s, data.len() as u64);
            varint::put_bytes(&mut data, s.as_bytes());
        }
        Self { data, at }
    }
}

fn table(w: &mut ContainerWriter, tags: [[u8; 4]; 2], t: &TableWriter) -> geoformat::Result<()> {
    w.array(tags[0], &t.offsets)?;
    w.raw(tags[1], &t.data)
}

fn spilled(w: &mut ContainerWriter, tags: [[u8; 4]; 2], t: SpillTable) -> anyhow::Result<()> {
    let (offsets, data) = t.finish()?;
    w.array(tags[0], &offsets)?;
    w.raw(tags[1], data.bytes())?;
    Ok(())
}

impl Builder {
    pub(super) fn write(
        &mut self,
        out: &Path,
        meta: &str,
        src: &mut Source,
        streets: &Streets,
        houses: &[u32],
    ) -> anyhow::Result<()> {
        // Draft number to final number.
        let mut order: Vec<u32> = (0..self.docs.len() as u32)
            .filter(|&i| !self.doc(i).names.is_empty() || !self.doc(i).categories.is_empty())
            .collect();
        order.sort_by(|&a, &b| {
            let (x, y) = (self.doc(a), self.doc(b));
            y.rank.total_cmp(&x.rank).then((x.id, a).cmp(&(y.id, b)))
        });
        let mut number = vec![NONE; self.docs.len()];
        for (new, old) in order.iter().enumerate() {
            number[*old as usize] = new as u32;
        }
        let remap = |i: u32| if i == NONE { NONE } else { number[i as usize] };

        let mut w = ContainerWriter::create(out, FileKind::Search)?;
        w.section(META, meta.as_bytes())?;
        let hot: Vec<Doc> = order
            .iter()
            .map(|&i| {
                let d = self.doc(i);
                Doc {
                    lon: d.at.lon,
                    lat: d.at.lat,
                    parent: remap(d.parent),
                    zone: remap(d.zone),
                    class: d.class.0,
                    rank: (d.rank.clamp(0.0, 1.0) * 65535.0) as u16,
                }
            })
            .collect();
        w.array(DOCS, &hot)?;
        self.stats.documents = hot.len() as u64;

        let mut place = self.places.clone();
        place.iter_mut().for_each(|p| p.doc = remap(p.doc));
        place.retain(|p| p.doc != NONE);
        w.array(PLACES, &place)?;
        let mut codes = match src.postcodes.take() {
            Some(sorted) => self.postcodes(sorted)?,
            None => Vec::new(),
        };
        let src = &*src;
        codes.iter_mut().for_each(|c| c.doc = remap(c.doc));
        self.stats.postcodes = codes.len() as u64;
        w.array(POSTCODES, &codes)?;
        self.areas
            .heads
            .iter_mut()
            .for_each(|h| h.doc = remap(h.doc));
        w.array(AREA_HEADS, &self.areas.heads)?;
        w.array(AREA_BUCKETS, &self.areas.buckets)?;
        w.array(AREA_EDGES, &self.areas.edges)?;

        // Houses: sorted by street, number, spelling.
        let mut by_street: Vec<(u32, u32, u32)> = houses
            .par_iter()
            .enumerate()
            .filter_map(|(i, &street)| {
                let street = remap(street);
                if street == NONE {
                    return None;
                }
                let a = &src.addresses()[i];
                let n = text::HouseNumber::parse(&src.strings[a.number as usize]);
                Some((street, n.map_or(0, |n| n.lead), i as u32))
            })
            .collect();
        by_street.par_sort_unstable_by(|a, b| {
            let label = |i: u32| {
                let a = &src.addresses()[i as usize];
                // Outlines before points: they are the better place.
                (&src.strings[a.number as usize], !a.outline(), a.id)
            };
            (a.0, a.1)
                .cmp(&(b.0, b.1))
                .then_with(|| label(a.2).cmp(&label(b.2)))
        });
        let mut house_table = SpillTable::new(folder(out))?;
        let mut house_list: HashMap<u32, u64> = HashMap::new();
        for run in by_street.chunk_by(|a, b| a.0 == b.0) {
            let mut list = Vec::with_capacity(run.len());
            for (_, lead, i) in run {
                let a = &src.addresses()[*i as usize];
                list.push(House {
                    lead: *lead,
                    label: src.strings[a.number as usize].as_str().into(),
                    id: a.id,
                    at: a.at(),
                });
            }
            house_list.insert(run[0].0, house_list.len() as u64);
            house_table.push(&encode_houses(&list))?;
        }
        spilled(&mut w, HOUSES, house_table)?;

        let mut cross: Vec<(u32, u32, Coord)> = crossings(streets, &src.lines)
            .into_iter()
            .map(|(a, b, c)| (remap(a), remap(b), c))
            .filter(|c| c.0 != NONE && c.1 != NONE)
            .collect();
        cross.par_sort_unstable();
        self.stats.crossings = cross.len() as u64 / 2;
        let mut cross_table = TableWriter::default();
        let mut cross_list: HashMap<u32, u64> = HashMap::new();
        for run in cross.chunk_by(|a, b| a.0 == b.0) {
            let mut o = Vec::new();
            let (mut doc, mut at) = (0u32, hot[run[0].0 as usize].coord());
            for (_, other, c) in run {
                varint::put(&mut o, u64::from(other - doc));
                varint::put_signed(&mut o, i64::from(c.lon) - i64::from(at.lon));
                varint::put_signed(&mut o, i64::from(c.lat) - i64::from(at.lat));
                (doc, at) = (*other, *c);
            }
            cross_list.insert(run[0].0, cross_list.len() as u64);
            cross_table.push(&o);
        }
        table(&mut w, CROSSINGS, &cross_table)?;

        let strings = Strings::new(order.iter().flat_map(|&i| {
            let d = self.doc(i);
            d.names.iter().map(|n| n.1).chain(d.house.as_deref())
        }));
        let mut records = SpillTable::new(folder(out))?;
        for (new, &i) in order.iter().enumerate() {
            let d = self.doc(i);
            let new = new as u32;
            records.push(
                &Record {
                    id: d.id,
                    names: d.names.iter().map(|(k, n)| (k, strings.at[n])).collect(),
                    bbox: d.bbox,
                    house: d.house.as_deref().map(|h| strings.at[h]),
                    houses: house_list.get(&new).copied(),
                    crossings: cross_list.get(&new).copied(),
                }
                .encode(),
            )?;
        }
        spilled(&mut w, RECORDS, records)?;
        w.raw(STRINGS, &strings.data)?;
        drop(strings);

        self.write_terms(&mut w, &order)?;

        // The reverse index.
        let sorter = Sorter::new(folder(out), SORT)?;
        let runs: Vec<_> = by_street.chunk_by(|a, b| a.0 == b.0).collect();
        runs.par_chunks(1 << 10).try_for_each(|runs| {
            sorter.with(|w| {
                for run in runs {
                    for (n, (street, _, i)) in run.iter().enumerate() {
                        let a = &src.addresses()[*i as usize];
                        let what = What::House {
                            index: n as u32,
                            at: a.at(),
                            half: a.half,
                        };
                        what.push(w, cell_key(cell_of(a.at())), *street);
                    }
                }
            })
        })?;
        drop(runs);
        drop(by_street);
        sorter.with(|w| {
            for (new, d) in hot.iter().enumerate() {
                if Class(d.class).layer() == Some(Layer::Poi) {
                    What::Object.push(w, cell_key(cell_of(d.coord())), new as u32);
                }
            }
        })?;
        streets.list.par_chunks(1 << 10).try_for_each(|list| {
            sorter.with(|w| {
                for s in list {
                    let doc = remap(s.doc);
                    for line in streets.lines(s, &src.lines) {
                        pieces(&line, |cell, line| What::Piece(line).push(w, cell, doc));
                    }
                }
            })
        })?;
        let mut cells = SpillTable::new(folder(out))?;
        let mut keys: Vec<u32> = Vec::new();
        let mut items: Vec<CellItem> = Vec::new();
        for r in sorter.finish()? {
            let item = CellItem::read(&r?)?;
            if items.first().is_some_and(|i| i.cell != item.cell) {
                keys.push(items[0].cell);
                cells.push(&encode_cell(&items))?;
                items.clear();
            }
            items.push(item);
        }
        if let Some(last) = items.first() {
            keys.push(last.cell);
            cells.push(&encode_cell(&items))?;
        }
        w.array(CELL_KEYS, &keys)?;
        spilled(&mut w, CELLS, cells)?;
        w.finish()?;
        self.stats.bytes = std::fs::metadata(out)?.len();
        Ok(())
    }

    /// Each code with the town where most of its places are: the rest are
    /// usually mistakes in the source.
    fn postcodes(&self, sorted: Merge) -> anyhow::Result<Vec<Postcode>> {
        const BATCH: usize = 1 << 18;
        let mut out: Vec<Postcode> = Vec::new();
        let mut batch: Vec<(Key, Vec<(Coord, u64)>)> = Vec::new();
        let mut size = 0;
        for r in sorted {
            let r = r?;
            let mut c = Cursor::new(&r.data);
            let at = Coord::new(c.u32()? as i32, c.u32()? as i32);
            let place = (at, c.u64()?);
            match batch.last_mut() {
                Some((key, places)) if *key == r.key => places.push(place),
                _ => {
                    if size >= BATCH {
                        out.par_extend(batch.par_drain(..).filter_map(|b| self.postcode(b)));
                        size = 0;
                    }
                    batch.push((r.key, vec![place]));
                }
            }
            size += 1;
        }
        out.par_extend(batch.into_par_iter().filter_map(|b| self.postcode(b)));
        Ok(out)
    }

    fn postcode(&self, (key, places): (Key, Vec<(Coord, u64)>)) -> Option<Postcode> {
        let mut towns: HashMap<u32, Vec<(Coord, u64)>> = HashMap::new();
        for p in places {
            towns.entry(self.locate(p.0).0).or_default().push(p);
        }
        let (doc, places) = towns
            .into_iter()
            .max_by_key(|(doc, p)| (p.len(), std::cmp::Reverse(*doc)))?;
        let mut lon: Vec<i32> = places.iter().map(|p| p.0.lon).collect();
        let mut lat: Vec<i32> = places.iter().map(|p| p.0.lat).collect();
        lon.sort_unstable();
        lat.sort_unstable();
        let part = |v: &[i32], percent: usize| v[(v.len() - 1) * percent / 100];
        let middle = Coord::new(part(&lon, 50), part(&lat, 50));
        // A real place and not a point in between.
        let (at, id) = places.into_iter().min_by(|a, b| {
            let far = |p: &(Coord, u64)| geocore::geodesy::haversine(p.0, middle);
            far(a).total_cmp(&far(b)).then(a.1.cmp(&b.1))
        })?;
        Some(Postcode {
            code: postcode_of(key),
            lon: at.lon,
            lat: at.lat,
            doc,
            bbox: [part(&lon, 5), part(&lat, 5), part(&lon, 95), part(&lat, 95)],
            id: [id as u32, (id >> 32) as u32],
        })
    }

    fn write_terms(&mut self, w: &mut ContainerWriter, order: &[u32]) -> anyhow::Result<()> {
        let mut words: HashMap<String, u32> = HashMap::new();
        let mut postings: Vec<(u32, u32, u8)> = Vec::new();
        let mut doc = 0;
        for part in order.chunks(1 << 16) {
            let lists: Vec<Vec<(String, u8)>> =
                part.par_iter().map(|&i| terms(self.doc(i))).collect();
            for list in lists {
                for (t, payload) in list {
                    let n = words.len() as u32;
                    let id = *words.entry(t).or_insert(n);
                    postings.push((id, doc, payload));
                }
                doc += 1;
            }
        }
        let mut sorted: Vec<(String, u32)> = words.into_iter().collect();
        sorted.par_sort_unstable();
        let mut ordinal = vec![0u32; sorted.len()];
        for (new, (_, old)) in sorted.iter().enumerate() {
            ordinal[*old as usize] = new as u32;
        }
        w.raw(DICT, &dict::build(sorted.iter().map(|s| s.0.as_bytes())))?;
        self.stats.terms = sorted.len() as u64;
        drop(sorted);
        postings
            .iter_mut()
            .for_each(|p| p.0 = ordinal[p.0 as usize]);
        postings.par_sort_unstable();
        self.stats.postings = postings.len() as u64;
        let mut t = TableWriter::default();
        for run in postings.chunk_by(|a, b| a.0 == b.0) {
            let mut o = Vec::with_capacity(run.len() * 3);
            varint::put(&mut o, run.len() as u64);
            let mut prev = 0;
            for (_, doc, payload) in run {
                varint::put(&mut o, u64::from(doc - prev));
                o.push(*payload);
                prev = *doc;
            }
            t.push(&o);
        }
        table(w, POSTINGS, &t)?;
        Ok(())
    }
}

/// Terms of one document, each once, with the best field.
fn terms(d: &Draft) -> Vec<(String, u8)> {
    let mut out: Vec<(String, u8)> = Vec::new();
    for (kind, name) in d.names.iter() {
        let field = match kind {
            NAME..=NAME_EN => FIELD_NAME,
            NAME_BRAND => FIELD_BRAND,
            _ => FIELD_ALT,
        };
        let n = text::analyze(name);
        let len = n.words.len().min(15) as u8;
        for w in &n.words {
            if !w.key.is_empty() {
                out.push((w.key.clone(), field | len));
            }
            if let Some(k) = text::plain_key(&w.norm) {
                out.push((text::stem(k), field | len));
            }
        }
        if field != FIELD_BRAND && n.words.len() <= 4 {
            for p in n.words.windows(2) {
                if !p[1].number && p[0].key.len() + p[1].key.len() >= 4 {
                    out.push((text::joined(&p[0], &p[1]), FIELD_JOINED | len));
                }
            }
        }
    }
    out.extend(
        d.categories
            .iter()
            .map(|c| (crate::lexicon::term(*c), FIELD_CATEGORY)),
    );
    out.sort();
    out.dedup_by(|a, b| a.0 == b.0);
    out
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum What {
    House {
        index: u32,
        at: Coord,
        half: [u8; 2],
    },
    Object,
    Piece(Vec<Coord>),
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct CellItem {
    cell: u32,
    doc: u32,
    what: What,
}

impl What {
    /// Sorted by cell and document; houses, then objects, then pieces.
    fn push(&self, w: &mut Writer, cell: u32, doc: u32) {
        let place = u64::from(cell) << 32 | u64::from(doc);
        let mut data = Vec::new();
        let kind = match self {
            Self::House { index, at, half } => {
                put_coord(&mut data, *at);
                data.extend_from_slice(half);
                u64::from(*index)
            }
            Self::Object => 1 << 32,
            Self::Piece(line) => {
                line.iter().for_each(|c| put_coord(&mut data, *c));
                2 << 32
            }
        };
        w.push([place, kind], &data);
    }
}

/// Bytes in the order of the numbers.
fn put_coord(out: &mut Vec<u8>, c: Coord) {
    for v in [c.lon, c.lat] {
        out.extend_from_slice(&(v as u32 ^ 1 << 31).to_be_bytes());
    }
}

impl CellItem {
    fn read(r: &Sorted) -> anyhow::Result<Self> {
        let coord = |b: &[u8]| {
            let v = |b: &[u8]| Some((u32::from_be_bytes(*b.first_chunk()?) ^ 1 << 31) as i32);
            Some(Coord::new(v(b)?, v(b.get(4..)?)?))
        };
        let what = match r.key[1] >> 32 {
            0 => What::House {
                index: r.key[1] as u32,
                at: coord(&r.data).context("a temporary file is damaged")?,
                half: *r.data.last_chunk().context("a temporary file is damaged")?,
            },
            1 => What::Object,
            _ => What::Piece(
                r.data
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .filter_map(|b| coord(b))
                    .collect(),
            ),
        };
        Ok(Self {
            cell: (r.key[0] >> 32) as u32,
            doc: r.key[0] as u32,
            what,
        })
    }
}

/// Cuts a line into pieces, each belonging to the cell of its middle.
fn pieces(line: &[Coord], mut put: impl FnMut(u32, Vec<Coord>)) {
    let line = simplify(line, 180.0); // about 2 m
    let mut open: Option<(u32, Vec<Coord>)> = None;
    for s in line.windows(2) {
        let n = (geocore::geodesy::haversine(s[0], s[1]) / MAX_PIECE)
            .ceil()
            .max(1.0) as i64;
        let at = |i: i64| {
            let mid =
                |a: i32, b: i32| (i64::from(a) + (i64::from(b) - i64::from(a)) * i / n) as i32;
            Coord::new(mid(s[0].lon, s[1].lon), mid(s[0].lat, s[1].lat))
        };
        for i in 0..n {
            let (a, b) = (at(i), at(i + 1));
            let cell = cell_key(cell_of(BBox::of([a, b]).center()));
            match &mut open {
                Some((c, l)) if *c == cell => l.push(b),
                _ => {
                    if let Some((c, l)) = open.replace((cell, vec![a, b])) {
                        put(c, l);
                    }
                }
            }
        }
    }
    if let Some((c, l)) = open {
        put(c, l);
    }
}

/// Houses, objects and street pieces of one cell, in this order.
fn encode_cell(items: &[CellItem]) -> Vec<u8> {
    let origin = cell_origin(items[0].cell);
    let mut o = Vec::new();
    let kind = |i: &CellItem| match i.what {
        What::House { .. } => 0,
        What::Object => 1,
        What::Piece(_) => 2,
    };
    for k in 0..3 {
        let list: Vec<_> = items.iter().filter(|i| kind(i) == k).collect();
        varint::put(&mut o, list.len() as u64);
        let mut doc = 0;
        for i in list {
            varint::put(&mut o, u64::from(i.doc - doc));
            doc = i.doc;
            match &i.what {
                What::House { index, at, half } => {
                    varint::put(&mut o, u64::from(*index));
                    for v in [
                        at.lon.wrapping_sub(origin.lon),
                        at.lat.wrapping_sub(origin.lat),
                    ] {
                        o.extend_from_slice(&(v.clamp(0, 65535) as u16).to_le_bytes());
                    }
                    o.extend_from_slice(half);
                }
                What::Object => {}
                What::Piece(line) => {
                    varint::put(&mut o, line.len() as u64);
                    let mut last = (0, 0);
                    for c in line {
                        // Tenths of a metre are enough here.
                        let p = (
                            (i64::from(c.lon) - i64::from(origin.lon)) / 10,
                            (i64::from(c.lat) - i64::from(origin.lat)) / 10,
                        );
                        varint::put_signed(&mut o, p.0 - last.0);
                        varint::put_signed(&mut o, p.1 - last.1);
                        last = p;
                    }
                }
            }
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn things_of_a_cell_come_back_in_order() {
        let dir = tempfile::tempdir().expect("a directory");
        let sorter = Sorter::new(dir.path(), 100).expect("a sorter");
        let line = |v: &[(i32, i32)]| {
            let l = v.iter().map(|c| Coord::new(c.0, c.1)).collect();
            What::Piece(l)
        };
        let house = |index| What::House {
            index,
            at: Coord::new(-5, 1_800_000_000),
            half: [3, 255],
        };
        let all = [
            (1, 9, house(0)),
            (2, 3, house(7)),
            (2, 3, house(300)),
            (2, 3, What::Object),
            (2, 3, line(&[(-7, 3)])),
            (2, 3, line(&[(-7, 3), (-8, 4)])),
            (2, 3, line(&[(2, -3)])),
            (2, 4, What::Object),
            (u32::MAX, 0, line(&[(1, 1), (2, 2)])),
        ]
        .map(|(cell, doc, what)| CellItem { cell, doc, what });
        for i in all.iter().rev() {
            let done = sorter.with(|w| i.what.push(w, i.cell, i.doc));
            done.expect("written");
        }
        let got: Vec<_> = (sorter.finish().expect("sorted"))
            .map(|r| CellItem::read(&r.expect("read")).expect("whole"))
            .collect();
        assert!(got.iter().eq(all.iter()));
        assert!(all.is_sorted());
    }
}
