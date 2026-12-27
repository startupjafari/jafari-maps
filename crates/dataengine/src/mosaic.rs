//! Sheets of a satellite mosaic (GeoTIFF of one degree, reflectance in 16
//! bits) → a file with pictures that [`crate::Engine::import_pictures`] takes.
//!
//! The deepest zoom is made from the samples, every other one from the four
//! tiles below it: light is averaged, and only then turned into colors, with
//! the same curve everywhere. What is not known stays transparent.
//!
//! A branch of the pyramid is one transaction in `<file>.part`, so a run that
//! was stopped goes on from there; `<file>.part.work` beside it knows what is
//! done. The file gets its name when it is whole.

mod edge;
mod encode;
mod sheets;
mod smaller;
#[cfg(test)]
mod tests;

use crate::definition::Definition;
use crate::pictures::{MAX_FILE, MAX_TILES};
use anyhow::{Context, Result, bail, ensure};
use encode::SIDE;
use geocore::{Polygon, TileId};
use rusqlite::{Connection, OptionalExtension, params};
pub use sheets::Later;
use sheets::{Light, Picture, Sheets};
pub use smaller::{Smaller, smaller};
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::sync_channel;
use std::time::Instant;

/// Another result of the same sheets needs another number.
const RECIPE: u32 = 2;
/// Layers and samples per degree of their original. The reduced levels of
/// these files are not averages: each sample is the north-west one of its
/// square, for example of 8 × 8 at 80 m. Taken for the middle, everything
/// would stand almost half a sample to the south-east.
const THINNED: [(&str, usize); 1] = [("ESA_WorldCover_10m_2021_v200_S2RGBNIR", 12_000)];
/// Levels of a branch, and the deepest zoom it may begin at: a branch is what
/// is lost when the program stops, and its tiles are in memory.
const LEVELS: u8 = 4;
const DEEPEST_ROOT: u8 = 8;
/// Hardly to be told from nothing, and from a full pixel.
const CLEAR: f32 = 0.5 / 255.0;
const FULL: f32 = 1.0 - CLEAR;

pub struct Options {
    /// The deepest zoom; by default as deep as the samples go.
    pub max_zoom: Option<u8>,
    /// Outline of a country: the picture ends softly outside of it. Empty:
    /// everything there is.
    pub within: Vec<Polygon>,
    pub threads: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Zoom {
    pub zoom: u8,
    pub tiles: u64,
    pub bytes: u64,
}

#[derive(Debug)]
pub struct Made {
    pub sheets: usize,
    pub zooms: Vec<Zoom>,
    /// Of the whole file.
    pub bytes: u64,
    /// Parts of the work that were there from the last run.
    pub kept: usize,
    pub seconds: f64,
}

/// Reflectance of 0 to 1 is 0 to 10000. Steppe and fields reflect 5 to 20 %,
/// deserts 35 %, snow 60 % and more: the curve gives most of its range to the
/// first ones and bends before the last ones, so that none of them is burnt.
static TONES: LazyLock<Vec<u8>> = LazyLock::new(|| {
    let tone = |v: u16| {
        let t = f64::from(v) / 3400.0;
        let bent = t / (1.0 + t.powf(2.5)).powf(1.0 / 2.5);
        (bent.powf(1.0 / 1.45) * 255.0).round() as u8
    };
    (0..=u16::MAX).map(tone).collect()
});

/// Brings the sheets of [`Later`]. A branch is everything under one tile.
pub trait Feed: Sync {
    /// Called once before the work begins, with the branches that are left.
    fn plan(&mut self, branches: &[TileId]) -> Result<()>;
    /// The sheets under a branch, and a little around it, are here afterwards.
    fn bring(&self, branch: TileId) -> Result<()>;
    /// A branch is finished: names the sheets that were deleted.
    fn finish(&self, branch: TileId) -> Vec<(i32, i32)>;
}

/// Where the sheets are.
pub enum Input<'a> {
    Directory(&'a Path),
    /// `id` stands for the content of all sheets.
    Later {
        sheets: Later,
        id: String,
        feed: &'a mut dyn Feed,
    },
}

type Tile = (TileId, Vec<u8>);

/// All of a branch: its tiles and the light of the first one.
struct Branch {
    root: TileId,
    tiles: Vec<Tile>,
    light: Option<Picture>,
}

/// `told` hears how many parts of the work are done and how many there are.
pub fn make(
    d: &Definition,
    from: Input,
    to: &Path,
    o: &Options,
    told: &mut dyn FnMut(usize, usize),
) -> Result<Made> {
    let start = Instant::now();
    let raster = d.raster.as_ref();
    let raster = raster.filter(|r| r.fixed_day().is_some());
    let raster = raster.with_context(|| format!("{}: not pictures of one day", d.id))?;
    ensure!(!to.exists(), "{} is there already", to.display());
    let original = THINNED.iter().find(|t| t.0 == raster.layer).map(|t| t.1);
    let edge = edge::Edge::new(&o.within);
    let (sheets, id, mut feed) = match from {
        Input::Directory(dir) => (Sheets::open(dir, edge, original)?, listing(dir)?, None),
        Input::Later { sheets, id, feed } => {
            (Sheets::later(&sheets, edge, original)?, id, Some(feed))
        }
    };
    let deepest = o
        .max_zoom
        .unwrap_or(sheets.best_zoom().min(raster.deepest()));
    ensure!(
        (raster.min_zoom..=raster.deepest()).contains(&deepest),
        "{} takes the zooms {} to {}",
        d.id,
        raster.min_zoom,
        raster.deepest()
    );
    let mut all = 0;
    for z in raster.min_zoom..=deepest {
        let n = sheets.tiles(z, MAX_TILES as usize).map(|t| t.len());
        all += n.unwrap_or(usize::MAX / 64);
    }
    ensure!(
        all as u64 <= MAX_TILES,
        "more than {MAX_TILES} tiles to the zoom {deepest}: take fewer sheets or a smaller zoom"
    );

    let first = deepest
        .saturating_sub(LEVELS)
        .clamp(raster.min_zoom, DEEPEST_ROOT.max(raster.min_zoom));
    let roots = sheets.tiles(first, usize::MAX).unwrap_or_default();
    let part = beside(to, ".part");
    let plan = plan(&id, &o.within, &raster.layer, raster.min_zoom, deepest);
    let mut c = open(&part, &plan)?;
    let known = parts(&c)?;
    let left: Vec<TileId> = roots
        .iter()
        .filter(|k| !known.contains(k))
        .filter_map(|k| TileId::from_key(*k))
        .collect();
    let (kept, count) = (roots.len() - left.len(), roots.len() + 1);
    told(kept, count);
    if let Some(f) = &mut feed {
        f.plan(&left)?;
    }
    let feed = feed.as_deref();
    grow(
        &sheets,
        feed,
        &left,
        deepest,
        o.threads,
        &mut |b: Branch| {
            let tx = c.transaction()?;
            for t in &b.tiles {
                put(&tx, &raster.layer, t)?;
            }
            tx.execute(
                "INSERT INTO work.parts VALUES (?1, ?2)",
                params![b.root.key() as i64, b.light.as_deref().map(pack)],
            )?;
            tx.commit()?;
            let bytes = std::fs::metadata(&part)?.len();
            ensure!(
                bytes <= MAX_FILE,
                "more than {MAX_FILE} bytes: take fewer sheets"
            );
            told(parts(&c)?.len(), count);
            Ok(())
        },
    )?;

    // What is above the branches.
    let mut lights = HashMap::new();
    {
        let mut q = c.prepare("SELECT root, light FROM work.parts WHERE light IS NOT NULL")?;
        let mut rows = q.query([])?;
        while let Some(r) = rows.next()? {
            let light = unpack(r.get_ref(1)?.as_blob()?).context("a damaged part")?;
            lights.insert(r.get::<_, i64>(0)? as u64, light);
        }
    }
    let tx = c.transaction()?;
    for z in (raster.min_zoom..first).rev() {
        let mut above = HashMap::new();
        for key in sheets.tiles(z, usize::MAX).unwrap_or_default() {
            let Some(id) = TileId::from_key(key) else {
                continue;
            };
            let kids = id.children().map(|k| lights.remove(&k.key()));
            let Some(light) = reduce(&kids) else { continue };
            if let Some(data) = picture(&light) {
                put(&tx, &raster.layer, &(id, data))?;
            }
            above.insert(key, light);
        }
        lights = above;
    }
    tx.commit()?;
    let zooms = zooms(&c)?;
    c.close().map_err(|(_, e)| e)?;
    ensure!(!zooms.is_empty(), "the sheets are empty");
    // As the server will look at it.
    crate::pictures::inspect(&part).map_err(|e| anyhow::anyhow!("the file is not whole: {e}"))?;
    std::fs::File::open(&part)?.sync_all()?;
    std::fs::rename(&part, to)?;
    std::fs::remove_file(work(&part))?;
    told(count, count);
    Ok(Made {
        sheets: sheets.count(),
        zooms,
        bytes: std::fs::metadata(to)?.len(),
        kept,
        seconds: start.elapsed().as_secs_f64(),
    })
}

fn beside(to: &Path, end: &str) -> PathBuf {
    let mut name = OsString::from(to);
    name.push(end);
    name.into()
}

fn work(part: &Path) -> PathBuf {
    beside(part, ".work")
}

/// Of which files with which settings a half-finished file is.
fn plan(id: &str, within: &[Polygon], layer: &str, from: u8, to: u8) -> String {
    let text = format!("{RECIPE} {layer:?} {from} {to} {within:?}\n{id}");
    blake3::hash(text.as_bytes()).to_string()
}

fn listing(dir: &Path) -> Result<String> {
    let mut all = Vec::new();
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        if e.path().extension().is_some_and(|e| e == "tif") {
            // Through a link, as it is read.
            let m = std::fs::metadata(e.path())?;
            all.push(format!(
                "{:?} {} {:?}",
                e.file_name(),
                m.len(),
                m.modified()?
            ));
        }
    }
    all.sort();
    Ok(all.join("\n"))
}

/// The unfinished file: that of the last run if it is of the same work.
fn open(part: &Path, plan: &str) -> Result<Connection> {
    let work = work(part);
    if work.exists() {
        let old = Connection::open(&work)?;
        let old = old.query_row("SELECT id FROM plan", [], |r| r.get::<_, String>(0));
        match old.optional() {
            Ok(Some(old)) if old == plan && part.exists() => return join(part, &work),
            Ok(Some(_)) => {
                std::fs::remove_file(&work)?;
                if part.exists() {
                    std::fs::remove_file(part)?;
                }
            }
            // Whose it is we do not know.
            _ => bail!("{}", strange(&work)),
        }
    }
    ensure!(!part.exists(), "{}", strange(part));
    let mut c = join(part, &work)?;
    let tx = c.transaction()?;
    tx.execute_batch(
        "CREATE TABLE tiles(layer TEXT NOT NULL, date TEXT NOT NULL, z INTEGER NOT NULL,
             x INTEGER NOT NULL, y INTEGER NOT NULL, data BLOB NOT NULL);
         CREATE TABLE work.parts(root INTEGER PRIMARY KEY, light BLOB);
         CREATE TABLE work.plan(id TEXT NOT NULL);",
    )?;
    tx.execute("INSERT INTO work.plan VALUES (?1)", [plan])?;
    tx.commit()?;
    Ok(c)
}

fn strange(file: &Path) -> String {
    let file = file.display();
    format!("{file} is not a file of a stopped run: delete it")
}

/// Both files as one database: a transaction is in both or in none.
fn join(part: &Path, work: &Path) -> Result<Connection> {
    let name = |p: &Path| p.display().to_string();
    let c = Connection::open(part).with_context(|| name(part))?;
    let path = work.to_str().context("the name of the file is not UTF-8")?;
    c.execute("ATTACH ?1 AS work", [path])
        .with_context(|| name(work))?;
    c.pragma_update(None, "page_size", 16384)?;
    // Two runs into one file are kept apart.
    c.pragma_update(None, "locking_mode", "EXCLUSIVE")?;
    c.pragma_update(None, "journal_mode", "DELETE")?;
    c.execute_batch("BEGIN EXCLUSIVE; COMMIT;")
        .context("another run is writing this file")?;
    Ok(c)
}

fn parts(c: &Connection) -> Result<std::collections::HashSet<u64>> {
    let mut q = c.prepare_cached("SELECT root FROM work.parts")?;
    let all = q.query_map([], |r| Ok(r.get::<_, i64>(0)? as u64))?;
    Ok(all.collect::<rusqlite::Result<_>>()?)
}

fn put(c: &Connection, layer: &str, (id, data): &Tile) -> Result<()> {
    c.prepare_cached("INSERT INTO tiles VALUES (?1, '', ?2, ?3, ?4, ?5)")?
        .execute(params![layer, id.z, id.x, id.y, data])?;
    Ok(())
}

fn zooms(c: &Connection) -> Result<Vec<Zoom>> {
    let mut q = c.prepare("SELECT z, count(*), sum(length(data)) FROM tiles GROUP BY z")?;
    let all = q.query_map([], |r| {
        Ok(Zoom {
            zoom: r.get(0)?,
            tiles: r.get::<_, i64>(1)? as u64,
            bytes: r.get::<_, i64>(2)? as u64,
        })
    })?;
    Ok(all.collect::<rusqlite::Result<_>>()?)
}

/// Makes the branches in several threads and gives them away one by one.
fn grow(
    sheets: &Sheets,
    feed: Option<&dyn Feed>,
    roots: &[TileId],
    deepest: u8,
    threads: usize,
    take: &mut dyn FnMut(Branch) -> Result<()>,
) -> Result<()> {
    let (next, stop) = (AtomicUsize::new(0), AtomicBool::new(false));
    std::thread::scope(|s| {
        let (send, receive) = sync_channel(0);
        for _ in 0..threads.clamp(1, 64) {
            let send = send.clone();
            let (next, stop) = (&next, &stop);
            s.spawn(move || {
                while let Some(root) = roots.get(next.fetch_add(1, Relaxed)) {
                    let mut tiles = Vec::new();
                    let ready = match feed {
                        Some(f) if !stop.load(Relaxed) => f.bring(*root),
                        _ => Ok(()),
                    };
                    let light =
                        ready.and_then(|()| branch(sheets, *root, deepest, stop, &mut tiles));
                    let done = light.map(|light| Branch {
                        root: *root,
                        tiles,
                        light,
                    });
                    let whole = done.is_ok();
                    // It is taken, and so in the file, or nobody waits for it.
                    if send.send(done).is_err() {
                        return;
                    }
                    for cell in feed.filter(|_| whole).iter().flat_map(|f| f.finish(*root)) {
                        sheets.close(cell);
                    }
                }
            });
        }
        drop(send);
        for b in &receive {
            if let Err(e) = b.and_then(&mut *take) {
                stop.store(true, Relaxed);
                return Err(e); // `receive` goes too, and with it the threads.
            }
        }
        Ok(())
    })
}

fn branch(
    sheets: &Sheets,
    id: TileId,
    deepest: u8,
    stop: &AtomicBool,
    out: &mut Vec<Tile>,
) -> Result<Option<Picture>> {
    ensure!(!stop.load(Relaxed), "stopped");
    let light = if id.z == deepest {
        sheets.tile(id)?
    } else {
        let mut kids = [const { None }; 4];
        for (kid, id) in kids.iter_mut().zip(id.children()) {
            *kid = branch(sheets, id, deepest, stop, out)?;
        }
        reduce(&kids)
    };
    if let Some(data) = light.as_deref().and_then(picture) {
        out.push((id, data));
    }
    Ok(light)
}

/// One tile of the four below it, in the order of [`TileId::children`].
fn reduce(kids: &[Option<Picture>; 4]) -> Option<Picture> {
    if kids.iter().all(Option::is_none) {
        return None;
    }
    let half = SIDE / 2;
    let mut out = vec![[0.0; 4]; SIDE * SIDE];
    for (n, kid) in kids.iter().enumerate() {
        let Some(kid) = kid else { continue };
        for y in 0..half {
            for x in 0..half {
                let at = 2 * y * SIDE + 2 * x;
                let four = [kid[at], kid[at + 1], kid[at + SIDE], kid[at + SIDE + 1]];
                out[(n / 2 * half + y) * SIDE + n % 2 * half + x] =
                    std::array::from_fn(|i| four.iter().map(|p| p[i]).sum::<f32>() / 4.0);
            }
        }
    }
    Some(out)
}

fn color(p: &Light) -> [u8; 3] {
    [p[0], p[1], p[2]].map(|v| TONES[usize::from((v / p[3]).round() as u16)])
}

/// `None`: there is nothing to see.
fn picture(light: &[Light]) -> Option<Vec<u8>> {
    if light.iter().all(|p| p[3] >= FULL) {
        return Some(encode::jpeg(&light.iter().map(color).collect::<Vec<_>>()));
    }
    if light.iter().all(|p| p[3] < CLEAR) {
        return None;
    }
    let one = |p: &Light| {
        if p[3] < CLEAR {
            return [0; 4];
        }
        let [r, g, b] = color(p);
        [r, g, b, (p[3] * 255.0).round() as u8]
    };
    Some(encode::png(&light.iter().map(one).collect::<Vec<_>>()))
}

/// Light in 16 bits; the opacity as well.
fn pack(light: &[Light]) -> Vec<u8> {
    let one = |p: &Light| [p[0], p[1], p[2], p[3] * 65535.0].map(|v| v.round() as u16);
    light
        .iter()
        .flat_map(|p| one(p).map(u16::to_le_bytes))
        .flatten()
        .collect()
}

fn unpack(d: &[u8]) -> Option<Picture> {
    let one = |p: &[u8; 8]| {
        let v: Light =
            std::array::from_fn(|i| f32::from(u16::from_le_bytes([p[2 * i], p[2 * i + 1]])));
        [v[0], v[1], v[2], v[3] / 65535.0]
    };
    (d.len() == SIDE * SIDE * 8).then(|| d.as_chunks::<8>().0.iter().map(one).collect())
}
