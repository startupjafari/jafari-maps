//! Layer files of packages, part 6 of the contract: writing, looking, installing.

use crate::definition::{Definition, Raster, Shape, check};
use crate::engine::{Core, json};
use crate::formats::wms;
use crate::grid;
use crate::model::{Object, Run, RunState};
use crate::quality::{self, touches};
use crate::store::central::{self, From as Origin, Stored};
use crate::store::items::{self, Item, Items, Stage, tile_id};
use crate::sync::{blank, succeed};
use crate::{Changes, Error, LayerHead, Result};
use anyhow::Context;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Longer than any object and tile that pass the check.
const MAX_LINE: u64 = 8_000_000;
const MAX_FILE: u64 = 4_000_000_000;
const MAX_TILE: usize = 5_000_000;
/// Of the last line: a few numbers and digests.
const MAX_END: u64 = 1 << 16;
/// Far above what a source can reach; keeps the numbers of hostile files away.
const MAX_VERSION: u64 = 1 << 31;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Line {
    Put(Object),
    /// Raster sources have these instead of `put`; their id is `z/x/y`.
    Tile(Tile),
    /// The numbers of a model, in files of the schema 2.
    Grid(Field),
    /// A block of cells, in files of the schema 3; its id is a cell of H3.
    Cells(Field),
    Del(String),
    End(End),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Tile {
    z: u8,
    x: u32,
    y: u32,
    data: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Field {
    /// Field, time and part, see [`grid::parse_id`], or of a block.
    id: String,
    data: String,
}

#[derive(PartialEq, Serialize, Deserialize)]
struct End {
    /// Objects or tiles.
    put: u64,
    del: u64,
    /// Of everything in the version, not only of what is in this file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    digest: Option<String>,
    /// Of the version the differences are from. A number is not enough: a cut
    /// and the whole, or two installations, have different things under it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    base_digest: Option<String>,
}

/// 2 has `statistics`, which programs before 0.4.0 do not know: they answer
/// that the file is newer than they are.
fn bad(what: &str) -> Error {
    Error::Invalid(format!("layer file: {what}"))
}

/// 2: what a program before 1.0 cannot read, so it says so; 3 is the same for
/// programs before 1.1.
fn schema(d: &Definition) -> u32 {
    let newer = d.grid.as_ref().is_some_and(|g| g.is_new())
        || d.raster.as_ref().is_some_and(|r| r.is_new())
        || d.event.is_some()
        || d.cells.is_some()
        || d.categories.iter().any(|c| c.part || c.dashed)
        || !d.nothing.is_empty()
        || d.request.as_ref().is_some_and(|r| r.format.together())
        || d.planned.is_some()
        || d.mapping.notable.is_some()
        || d.mapping.simplify.is_some()
        || d.statistics
            .as_ref()
            .is_some_and(|s| s.territories != Default::default());
    if newer {
        return 3;
    }
    let new = d.grid.is_some()
        || d.statistics.is_some()
        || d.mapping.props.iter().any(|p| p.code.is_some());
    1 + u32::from(new)
}

fn area(d: &Definition) -> String {
    let b = d.bbox;
    format!("{},{},{},{}", b[0], b[1], b[2], b[3])
}

impl Core {
    pub fn export_layer(
        &self,
        id: &str,
        base: Option<u64>,
        bbox: Option<[f64; 4]>,
        out: &Path,
    ) -> Result<(LayerHead, Changes)> {
        let mut e = self.entry(id)?;
        if !e.definition.license.store || !e.definition.license.redistribute {
            return Err(Error::LicenseForbids);
        }
        if let Some(b) = bbox {
            if !check::bbox(&b) {
                return Err(Error::Invalid("bbox".into()));
            }
            let d = e.definition.bbox;
            let cut = [
                b[0].max(d[0]),
                b[1].max(d[1]),
                b[2].min(d[2]),
                b[3].min(d[3]),
            ];
            if !check::bbox(&cut) {
                return Err(Error::Invalid("bbox: outside of the source".into()));
            }
            // The file says itself that it is a cut.
            e.definition.bbox = cut;
        }
        let (current, old) = self.db.read(|c| {
            let current = central::current(c, id)?.ok_or(Error::NotFound)?;
            let old = match base {
                Some(b) => Some(central::version(c, id, b)?.ok_or(Error::WrongBase)?),
                None => None,
            };
            Ok((current, old))
        })?;
        // The same version: nothing changed, but it was compared again.
        if old.as_ref().is_some_and(|o| o.version > current.version) {
            return Err(Error::WrongBase);
        }
        // An old program has these sources itself, and can read the rest.
        if e.builtin {
            let d = &mut e.definition;
            d.license.date(current.observed.unwrap_or(current.fetched));
            d.mapping.props.iter_mut().for_each(|p| p.code = None);
            d.event = None;
        }
        let head = LayerHead {
            schema: schema(&e.definition),
            version: current.version,
            base,
            observed: current.observed,
            fetched: current.fetched,
            definition: e.definition,
        };
        let done = self
            .items(id)
            .read(|c| write(c, &head, out))
            .inspect_err(|_| drop(std::fs::remove_file(out)))?;
        Ok((head, done))
    }

    pub fn preview_layers(&self, files: &[PathBuf]) -> Result<Vec<(LayerHead, Changes)>> {
        files
            .iter()
            .map(|f| {
                let (head, mut reader) = open(f)?;
                let items = self.items(&head.definition.id);
                let _w = items.writing();
                // Never committed: the transaction goes with its connection.
                let s = self.stage(&head, &mut reader, &items, true, true)?;
                Ok((head, s.changes))
            })
            .collect()
    }

    pub fn import_layers(&self, files: &[PathBuf], allow_older: bool) -> Result<Vec<Run>> {
        let mut heads = Vec::new();
        // The same order of locks everywhere, or two installations wait for
        // each other.
        let mut items: BTreeMap<String, Arc<Items>> = BTreeMap::new();
        for f in files {
            let (head, reader) = open(f)?;
            let id = head.definition.id.clone();
            if items.insert(id.clone(), self.items(&id)).is_some() {
                return Err(bad("the same source twice"));
            }
            let bytes = std::fs::metadata(f).context("layer file")?.len();
            heads.push((head, reader, bytes));
        }
        let _w: Vec<_> = items.values().map(|i| i.writing()).collect();
        // All are read and checked before the first is committed.
        let mut staged = Vec::new();
        for (head, reader, _) in &mut heads {
            let items = &items[&head.definition.id];
            staged.push(self.stage(head, reader, items, allow_older, false)?);
        }
        for s in &mut staged {
            if matches!(s.how, How::New)
                && let Some(stage) = s.stage.take()
            {
                stage.commit()?;
            }
        }

        let now = self.now();
        let (runs, oldest) = self.db.write(|c| {
            let (mut runs, mut oldest) = (Vec::new(), Vec::new());
            for ((head, _, bytes), s) in heads.iter().zip(&staged) {
                let id = head.definition.id.as_str();
                self.adopt(c, &head.definition)?;
                let run = central::add_run(c, id, "package", RunState::Running, now)?;
                let mut r = blank(run, now);
                r.cause = "package".into();
                central::put_changes(&mut r, s.changes);
                (r.bytes, r.read) = (*bytes, s.lines);
                r.version = Some(s.version);
                match s.how {
                    How::New => {
                        let v = Stored {
                            version: s.version,
                            created: now,
                            observed: head.observed,
                            fetched: head.fetched,
                            objects: s.objects,
                            digest: s.digest.clone(),
                            local: true,
                            area: Some(area(&head.definition)),
                            view: None,
                        };
                        central::add_version(c, id, &v, Origin::Package)?;
                    }
                    How::Known => {
                        central::touch(
                            c,
                            id,
                            s.version,
                            head.fetched,
                            head.observed,
                            Origin::Package,
                        )?;
                    }
                    How::Same => {
                        r.state = RunState::Unchanged;
                        central::touch(
                            c,
                            id,
                            s.version,
                            head.fetched,
                            head.observed,
                            Origin::Package,
                        )?;
                    }
                }
                central::switch(c, id, Some(s.version), None)?;
                succeed(c, id, &r)?;
                oldest.push((
                    id.to_owned(),
                    central::prune(c, id, self.kept(&head.definition))?,
                ));
                runs.push(r);
            }
            Ok((runs, oldest))
        })?;
        for (id, v) in oldest {
            self.forget(&id, v)?;
        }
        self.changed();
        Ok(runs)
    }

    /// The description from a package: only for sources that came with one. An
    /// address in a package must not replace ours, and starts no requests.
    fn adopt(&self, c: &rusqlite::Connection, d: &Definition) -> Result<()> {
        let id = d.id.as_str();
        match central::source(c, id)? {
            None if self.is_builtin(id) => central::ensure(c, id)?,
            None => {
                c.execute(
                    "INSERT INTO sources (id, definition, origin, enabled) VALUES (?1, ?2, 'package', 0)",
                    [id, &json(d)?],
                )?;
            }
            Some(s) if s.origin == "package" => {
                let old: Option<Definition> = s
                    .definition
                    .as_deref()
                    .and_then(|t| serde_json::from_str(t).ok());
                let same = old.is_some_and(|o| o.request == d.request && o.internal == d.internal);
                c.execute(
                    "UPDATE sources SET definition = ?2 WHERE id = ?1",
                    [id, &json(d)?],
                )?;
                if !same {
                    c.execute(
                        "UPDATE sources SET enabled = 0, key = NULL WHERE id = ?1",
                        [id],
                    )?;
                }
            }
            Some(_) => {}
        }
        Ok(())
    }

    fn stage(
        &self,
        head: &LayerHead,
        reader: &mut BufReader<File>,
        items: &Items,
        allow_older: bool,
        look: bool,
    ) -> Result<Staged> {
        let d = &head.definition;
        let ours = match self.entry(&d.id) {
            // The package means the built-in source; ours only has its id.
            Ok(e) if !e.builtin && self.is_builtin(&d.id) && e.row.origin != "package" => {
                return Err(Error::Blocked("id_taken"));
            }
            Ok(e) => Some(e.definition),
            Err(Error::NotFound) => None,
            Err(e) => return Err(e),
        };
        for l in ours.iter().chain([d]).map(|d| &d.license) {
            if !l.store || !l.redistribute {
                return Err(Error::LicenseForbids);
            }
        }
        let raster = d.shape == Shape::Raster;
        let known = ours.as_ref().map(|o| o.cells.clone());
        if ours.is_some_and(|o| (o.shape == Shape::Raster) != raster) {
            return Err(bad("pictures instead of objects"));
        }
        if known.is_some_and(|c| c != d.cells) {
            return Err(bad("other cells than those of the source"));
        }
        let (current, all) = self
            .db
            .read(|c| Ok((central::current(c, &d.id)?, central::versions(c, &d.id)?)))?;
        if !allow_older && current.as_ref().is_some_and(|c| head.fetched < c.fetched) {
            return Err(Error::Older);
        }
        let from = match head.base {
            Some(b) => {
                let end = last_line(reader)?;
                let from = Start::find(b, &area(d), &end, current.as_ref(), &all);
                Some((from.ok_or(Error::WrongBase)?, end))
            }
            None => None,
        };
        let newest = all.first().map_or(0, |v| v.version);
        // The number of the package if it is free: then a server and its hub
        // speak about the same versions.
        let n = head.version.max(newest + 1);
        let mut stage = if look && !items.exists() {
            Items::stage_in_memory()?
        } else {
            let from = from.as_ref().map(|(s, _)| s.version());
            items.stage(current.as_ref().map(|c| c.version), newest, n, from)?
        };
        let ready = matches!(from, Some((Start::Result(_), _)));
        let end = self.read_lines(head, reader, &mut stage, ready)?;
        if from.is_some_and(|(_, e)| e != end) {
            return Err(bad("it changes while it is read"));
        }
        let (changes, mut objects, digest) = stage.finish()?;
        if d.cells.is_some() {
            objects = stage.cells()?;
        }
        if end.digest.as_ref().is_some_and(|e| *e != digest) {
            return Err(bad("the content is not what it says"));
        }
        // Under the number of the package if there is one: content that is
        // here already must not push old versions out as a new one.
        let same = |v: &&Stored| v.digest == digest && head.version <= newest;
        let known = all
            .iter()
            .filter(same)
            .max_by_key(|v| (v.version == head.version, v.version));
        let (how, version) = match (&current, known) {
            (Some(c), _) if same(&c) => (How::Same, c.version),
            (_, Some(v)) => (How::Known, v.version),
            _ => (How::New, n),
        };
        Ok(Staged {
            stage: Some(stage),
            how,
            version,
            changes,
            objects,
            digest,
            lines: end.put + end.del,
        })
    }

    fn read_lines(
        &self,
        head: &LayerHead,
        reader: &mut BufReader<File>,
        stage: &mut Stage,
        // The stage has the result already: the lines only have to agree.
        ready: bool,
    ) -> Result<End> {
        let d = &head.definition;
        // The clock of a closed network may be behind.
        let now = self.now().max(head.fetched);
        let mut ids: HashSet<[u8; 16]> = HashSet::new();
        let (mut put, mut del) = (0u64, 0u64);
        let mut line = Vec::new();
        let mut total = 0;
        loop {
            total += read_line(reader, &mut line)?;
            if total > MAX_FILE || put + del > 2 * quality::MAX_OBJECTS as u64 {
                return Err(bad("too large"));
            }
            // The text of the error may repeat the data: it is not shown.
            let line: Line = serde_json::from_slice(&line).map_err(|_| bad("a wrong line"))?;
            let item = match line {
                Line::Put(mut o) => {
                    if d.shape == Shape::Raster || d.cells.is_some() {
                        return Err(bad("an object of a raster source"));
                    }
                    quality::check(d, &mut o, now)
                        .map_err(|why| bad(&format!("object {}: {why}", put + 1)))?;
                    Item::object(&o)
                }
                Line::Tile(t) => tile(d, t)?,
                Line::Grid(f) => {
                    let data = STANDARD.decode(&f.data).ok();
                    data.filter(|d| d.len() <= MAX_TILE)
                        .and_then(|data| grid::item(d, &f.id, data))
                        .filter(|i| touches(&i.bounds, &d.bbox))
                        .ok_or_else(|| bad("a wrong field"))?
                }
                Line::Cells(f) => {
                    let body = STANDARD.decode(&f.data).ok();
                    body.and_then(|b| crate::cells::checked(d, &f.id, b))
                        .filter(|i| touches(&i.bounds, &d.bbox))
                        .ok_or_else(|| bad("a wrong block of cells"))?
                }
                Line::Del(id) => {
                    if head.base.is_none() {
                        return Err(bad("a removal without a base"));
                    }
                    if !ids.insert(short(&id)) {
                        return Err(bad("an id twice"));
                    }
                    if ready && stage.has(&id)? {
                        return Err(bad("the content is not what it says"));
                    }
                    if !ready && !stage.delete(&id)? {
                        return Err(Error::WrongBase);
                    }
                    del += 1;
                    continue;
                }
                Line::End(end) => {
                    if (end.put, end.del) != (put, del) {
                        return Err(bad("another number of objects than it says"));
                    }
                    if !reader.fill_buf().context("layer file")?.is_empty() {
                        return Err(bad("something after the end"));
                    }
                    return Ok(end);
                }
            };
            if !ids.insert(short(&item.id)) {
                return Err(bad("an id twice"));
            }
            if !ready {
                stage.put(&item)?;
            } else if !stage.holds(&item)? {
                return Err(bad("the content is not what it says"));
            }
            put += 1;
            if put > quality::MAX_OBJECTS as u64 {
                return Err(bad("too many objects"));
            }
        }
    }
}

/// What of ours the differences in a file start from.
enum Start {
    /// The version they were made from.
    Base(u64),
    /// It is gone, but what they lead to is here.
    Result(u64),
}

impl Start {
    /// Any version that is kept will do, not only the installed one: one
    /// source of a package may have been rolled back, and the others not. The
    /// content decides, for numbers mean different things in different places.
    fn find(
        base: u64,
        area: &str,
        end: &End,
        current: Option<&Stored>,
        all: &[Stored],
    ) -> Option<Self> {
        let find = |f: &dyn Fn(&Stored) -> bool| {
            let v = current.into_iter().chain(all).find(|v| f(v))?;
            Some(v.version)
        };
        // Only a number: the installed version, or the result must be checked.
        let numbered = |v: &Stored| {
            let known = end.digest.is_some() || current.is_some_and(|c| c.version == v.version);
            v.version == base && v.area.as_deref() == Some(area) && known
        };
        let from = match &end.base_digest {
            Some(b) => find(&|v| v.digest == *b),
            None => find(&numbered),
        };
        let result = || find(&|v| end.digest.as_ref() == Some(&v.digest));
        from.map(Self::Base).or_else(|| result().map(Self::Result))
    }

    fn version(&self) -> u64 {
        match self {
            Self::Base(v) | Self::Result(v) => *v,
        }
    }
}

enum How {
    New,
    /// A version we already have, but another one is installed.
    Known,
    /// What is installed.
    Same,
}

struct Staged {
    stage: Option<Stage>,
    how: How,
    version: u64,
    changes: Changes,
    objects: u64,
    digest: String,
    lines: u64,
}

fn short(id: &str) -> [u8; 16] {
    let h = blake3::hash(id.as_bytes());
    h.as_bytes()[..16].try_into().expect("32 bytes")
}

/// Where a source has pictures of a zoom.
pub fn area_of(d: &Definition, r: &Raster, z: u8) -> [f64; 4] {
    match &r.detail {
        // Files bring places from anywhere.
        Some(x) if z > r.max_zoom && !r.places => x.bbox,
        _ => d.bbox,
    }
}

fn tile(d: &Definition, t: Tile) -> Result<Item> {
    let r = d.raster.as_ref();
    let Some(r) = r.filter(|r| (r.min_zoom..=r.deepest()).contains(&t.z)) else {
        return Err(bad("a tile the source does not have"));
    };
    let area = area_of(d, r, t.z);
    let data = STANDARD.decode(&t.data).map_err(|_| bad("a wrong tile"))?;
    let media = wms::check_tile(&data).map_err(|_| bad("a tile is not a picture"))?;
    if data.len() > MAX_TILE {
        return Err(bad("a tile is too large"));
    }
    Item::tile((t.z, t.x, t.y), media, data)
        .filter(|i| touches(&i.bounds, &area))
        .ok_or_else(|| bad("a tile outside"))
}

/// One line without its end into `line`; its length. A cut file is an error.
fn read_line(r: &mut BufReader<File>, line: &mut Vec<u8>) -> Result<u64> {
    line.clear();
    r.take(MAX_LINE + 1)
        .read_until(b'\n', line)
        .context("layer file")?;
    let n = line.len() as u64;
    if line.pop() != Some(b'\n') {
        return Err(bad(if n > MAX_LINE {
            "a line is too long"
        } else {
            "it is cut"
        }));
    }
    Ok(n)
}

/// The end of the file, which says what the differences are from; the reader
/// stays where it was.
fn last_line(r: &mut BufReader<File>) -> Result<End> {
    let at = r.stream_position().context("layer file")?;
    let len = r.seek(SeekFrom::End(0)).context("layer file")?;
    let from = len.saturating_sub(MAX_END).max(at);
    r.seek(SeekFrom::Start(from)).context("layer file")?;
    let mut tail = Vec::new();
    r.take(MAX_END)
        .read_to_end(&mut tail)
        .context("layer file")?;
    r.seek(SeekFrom::Start(at)).context("layer file")?;
    if tail.pop() != Some(b'\n') {
        return Err(bad("it is cut"));
    }
    let line = tail.rsplit(|b| *b == b'\n').next().unwrap_or_default();
    match serde_json::from_slice(line) {
        Ok(Line::End(end)) => Ok(end),
        _ => Err(bad("a wrong end")),
    }
}

fn open(path: &Path) -> Result<(LayerHead, BufReader<File>)> {
    let file = File::open(path).context("layer file")?;
    let mut reader = BufReader::with_capacity(1 << 16, file);
    let mut line = Vec::new();
    read_line(&mut reader, &mut line)?;
    #[derive(Deserialize)]
    struct Schema {
        schema: u32,
    }
    // First alone: a newer file may have another head.
    let s: Schema = serde_json::from_slice(&line).map_err(|_| bad("a wrong head"))?;
    if !(1..=3).contains(&s.schema) {
        return Err(bad("made by a newer program"));
    }
    let head: LayerHead = serde_json::from_slice(&line).map_err(|_| bad("a wrong head"))?;
    let d = &head.definition;
    d.check(false).map_err(|e| bad(&e))?;
    let times = 0..1i64 << 40;
    let fits = d.has_data()
        && schema(d) == s.schema
        && (1..MAX_VERSION).contains(&head.version)
        && head.base.is_none_or(|b| (1..=head.version).contains(&b))
        && times.contains(&head.fetched)
        && head.observed.is_none_or(|t| t.abs() < 1 << 40);
    if !fits {
        return Err(bad("a wrong head"));
    }
    Ok((head, reader))
}

fn write(c: &rusqlite::Connection, head: &LayerHead, out: &Path) -> Result<Changes> {
    // One view of the data, whatever is installed meanwhile.
    let tx = c.unchecked_transaction()?;
    let raster = head.definition.shape == Shape::Raster;
    let model = head.definition.grid.is_some();
    let cells = head.definition.cells.is_some();
    let bbox = Some(head.definition.bbox);
    let io = |e: std::io::Error| Error::from(anyhow::Error::new(e).context("layer file"));
    let mut w = BufWriter::new(File::create(out).map_err(io)?);
    let line = |w: &mut BufWriter<File>,
                v: &dyn Fn(&mut BufWriter<File>) -> serde_json::Result<()>| {
        v(w).map_err(std::io::Error::from)
            .and_then(|()| w.write_all(b"\n"))
            .map_err(io)
    };
    line(&mut w, &|w| serde_json::to_writer(w, head))?;
    let (mut put, mut del) = (0, 0);
    items::each_new(&tx, head.base, head.version, bbox, &mut |id, body| {
        put += 1;
        if model || cells {
            let data = STANDARD.encode(body);
            let id = id.into();
            let f = match cells {
                true => Line::Cells(Field { id, data }),
                false => Line::Grid(Field { id, data }),
            };
            return line(&mut w, &|w| serde_json::to_writer(w, &f));
        }
        if raster {
            let (z, x, y) = tile_id(id).context("a damaged tile")?;
            let data = STANDARD.encode(body);
            let t = Line::Tile(Tile { z, x, y, data });
            return line(&mut w, &|w| serde_json::to_writer(w, &t));
        }
        // The very text that was hashed.
        for part in [b"{\"put\":", body, b"}\n"] {
            w.write_all(part).map_err(io)?;
        }
        Ok(())
    })?;
    if let Some(b) = head.base {
        items::each_gone(&tx, b, head.version, bbox, &mut |id| {
            del += 1;
            line(&mut w, &|w| serde_json::to_writer(w, &Line::Del(id.into())))
        })?;
    }
    let base_digest = match head.base {
        Some(b) => Some(items::digest(&tx, b, bbox)?.1),
        None => None,
    };
    let end = Line::End(End {
        put,
        del,
        digest: Some(items::digest(&tx, head.version, bbox)?.1),
        base_digest,
    });
    line(&mut w, &|w| serde_json::to_writer(w, &end))?;
    w.into_inner()
        .map_err(|e| io(e.into_error()))?
        .sync_all()
        .map_err(io)?;
    items::changes(&tx, head.base, head.version, bbox)
}
