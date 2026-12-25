//! A file with pictures of many days, brought by a person: SQLite with the
//! table `tiles (layer, date, z, x, y, data)`, tiles counted from the north,
//! and `picks (layer, date, covered, cloud)` if somebody has chosen the days.
//!
//! The file is a stranger's: what [`crate::formats::gpkg`] says about such
//! files is true here too. This one may have gigabytes, so it stays on the
//! disk, opened for reading only and as if it never changed: SQLite looks for
//! no journal beside it and makes no files. Every query is one pass over a
//! table without sorting, for the file may have no index.

use crate::definition::Raster;
use crate::formats::FormatError;
use crate::formats::gpkg::{failed, guard, plain, tables};
use crate::model::View;
use crate::quality::{Dropped, count};
use crate::time;
use rusqlite::limits::Limit;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags, Row};
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::io::Read;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

/// The world with a point every 80 m takes 45 to 75 GB.
pub(crate) const MAX_FILE: u64 = 100_000_000_000;
const MAX_TILE: i32 = 3_000_000;
/// Of a whole file; the land of the world to the zoom 11 is less.
pub(crate) const MAX_TILES: u64 = 2_000_000;
/// Pairs of a layer and a day.
const MAX_GROUPS: usize = 2000;
const MAX_PICKS: u64 = 100_000;
/// Seconds of one query.
const TIME: u64 = 600;
/// Steps of SQLite between two looks at the clock.
const STEPS: i32 = 10_000;
/// A day is over there earlier than here.
const FUTURE: i64 = 86_400;

/// What there is of one layer and day.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Contents {
    pub layer: String,
    /// As it is written; empty for pictures without a day.
    pub date: String,
    pub tiles: u64,
    pub bytes: u64,
}

pub struct Pictures {
    c: Connection,
    opened: Instant,
    /// Seconds since then a query has to be over in.
    end: Arc<AtomicU64>,
    pub bytes: u64,
    pub contents: Vec<Contents>,
    picks: bool,
}

/// Takes a tile and its picture.
type Take<'a> = &'a mut dyn FnMut((u8, u32, u32), &[u8]) -> Result<(), FormatError>;

/// Days with their layers and the number of tiles of each.
pub type Days = BTreeMap<i64, Vec<(String, u64)>>;

fn bad() -> FormatError {
    FormatError::Syntax {
        format: "SQLite",
        at: 0,
    }
}

/// What is in a file, without looking at the pictures.
pub fn inspect(file: &Path) -> Result<Vec<Contents>, &'static str> {
    let p = Pictures::open(file).map_err(|e| e.code())?;
    Ok(p.contents)
}

/// The path as an address: nothing in it is an option for SQLite.
fn address(file: &Path) -> String {
    let mut out = "file:".to_owned();
    for b in file.as_os_str().as_encoded_bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' => {
                out.push(char::from(*b));
            }
            b => out.push_str(&format!("%{b:02X}")),
        }
    }
    out + "?immutable=1"
}

fn text<'a>(r: &'a Row, i: usize) -> Result<&'a str, FormatError> {
    match r.get_ref(i).map_err(failed)? {
        ValueRef::Text(t) => std::str::from_utf8(t).map_err(|_| bad()),
        ValueRef::Null => Ok(""),
        _ => Err(bad()),
    }
}

fn number<T: TryFrom<i64>>(r: &Row, i: usize) -> Result<T, FormatError> {
    let v = r.get_ref(i).map_err(failed)?.as_i64().map_err(|_| bad())?;
    T::try_from(v).map_err(|_| bad())
}

impl Pictures {
    pub fn open(file: &Path) -> Result<Self, FormatError> {
        let io = |_| FormatError::Storage;
        let mut head = [0; 100];
        let mut f = std::fs::File::open(file).map_err(io)?;
        let bytes = f.metadata().map_err(io)?.len();
        f.read_exact(&mut head).map_err(|_| bad())?;
        let page = match u16::from_be_bytes([head[16], head[17]]) {
            1 => 65_536,
            n => u64::from(n),
        };
        let pages = u32::from_be_bytes([head[28], head[29], head[30], head[31]]);
        // Also a file that was cut.
        if !head.starts_with(b"SQLite format 3\0") || bytes < u64::from(pages) * page {
            return Err(bad());
        }
        if bytes > MAX_FILE {
            return Err(FormatError::TooLarge);
        }
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_URI;
        let file = std::path::absolute(file).map_err(io)?;
        let mut c = Connection::open_with_flags(address(&file), flags).map_err(failed)?;
        let (opened, end) = (Instant::now(), Arc::new(AtomicU64::new(TIME)));
        let last = end.clone();
        let stop =
            move || crate::net::cancelled() || opened.elapsed().as_secs() > last.load(Relaxed);
        c.progress_handler(STEPS, Some(stop)).map_err(failed)?;
        for (what, most) in [
            (Limit::SQLITE_LIMIT_LENGTH, MAX_TILE + 10_000),
            (Limit::SQLITE_LIMIT_COLUMN, 100),
        ] {
            c.set_limit(what, most).map_err(failed)?;
        }
        c.pragma_update(None, "trusted_schema", false)
            .map_err(failed)?;
        c.pragma_update(None, "cell_size_check", true)
            .map_err(failed)?;
        let schema = ["sqlite_master", "sqlite_schema"].map(str::to_owned);
        guard(&mut c, schema.into(), &[])?;
        let known = tables(&c).map_err(failed)?;
        let picks = known.contains_key("picks");
        if !known.contains_key("tiles") {
            return Err(FormatError::NoRecords);
        }
        let read: HashSet<String> = ["tiles", "picks"].map(str::to_owned).into();
        guard(&mut c, read, &["length"])?;
        plain(&c, "tiles")?;
        let mut me = Self {
            picks: picks && plain(&c, "picks").is_ok(),
            c,
            opened,
            end,
            bytes,
            contents: Vec::new(),
        };
        me.contents = me.survey()?;
        Ok(me)
    }

    fn again(&self) {
        self.end
            .store(self.opened.elapsed().as_secs() + TIME, Relaxed);
    }

    fn survey(&self) -> Result<Vec<Contents>, FormatError> {
        self.again();
        let mut all: BTreeMap<(String, String), (u64, u64)> = BTreeMap::new();
        let sql = "SELECT layer, date, length(data) FROM tiles";
        let mut q = self.c.prepare(sql).map_err(failed)?;
        let mut rows = q.query([]).map_err(failed)?;
        let mut last: Option<((String, String), (u64, u64))> = None;
        let mut tiles = 0;
        while let Some(r) = rows.next().map_err(failed)? {
            tiles += 1;
            if tiles > MAX_TILES {
                return Err(FormatError::TooManyRecords);
            }
            let (layer, date) = (text(r, 0)?, text(r, 1)?);
            if layer.len() > 500 || date.len() > 32 {
                return Err(bad());
            }
            let size: u64 = number(r, 2)?;
            match &mut last {
                Some((k, n)) if k.0 == layer && k.1 == date => {
                    *n = (n.0 + 1, n.1 + size);
                }
                other => {
                    let new = ((layer.to_owned(), date.to_owned()), (1, size));
                    if let Some((k, n)) = other.replace(new) {
                        add(&mut all, k, n)?;
                    }
                }
            }
        }
        if let Some((k, n)) = last {
            add(&mut all, k, n)?;
        }
        let one = |((layer, date), (tiles, bytes))| Contents {
            layer,
            date,
            tiles,
            bytes,
        };
        Ok(all.into_iter().map(one).collect())
    }

    /// What a source takes of it: its layers in the order they count.
    pub fn days_for(
        &self,
        raster: &Raster,
        now: i64,
        dropped: &mut Dropped,
    ) -> Result<Days, FormatError> {
        let mut out = Days::new();
        for name in [&raster.layer].into_iter().chain(&raster.also) {
            for x in self.contents.iter().filter(|x| x.layer == *name) {
                let day = match x.date.as_str() {
                    "" => raster.fixed_day(),
                    date => time::day(date),
                };
                let day = day.filter(|t| *t <= now + FUTURE);
                let day = day.ok_or(FormatError::Mapping("a wrong day".into()))?;
                out.entry(day).or_default().push((name.clone(), x.tiles));
            }
        }
        let ours = |x: &&Contents| x.layer != raster.layer && !raster.also.contains(&x.layer);
        let other = self.contents.iter().filter(ours).map(|x| x.tiles).sum();
        count(dropped, "another_layer", other);
        if out.is_empty() {
            return Err(FormatError::NoRecords);
        }
        Ok(out)
    }

    /// How the day is written in the file.
    fn dates(&self, layer: &str, day: i64, raster: &Raster) -> Vec<&str> {
        let of = |x: &&Contents| {
            x.layer == layer
                && match x.date.as_str() {
                    "" => raster.fixed_day() == Some(day),
                    date => time::day(date) == Some(day),
                }
        };
        let all = self.contents.iter().filter(of);
        all.map(|x| x.date.as_str()).collect()
    }

    pub fn each(&self, layer: &str, day: i64, raster: &Raster, f: Take) -> Result<(), FormatError> {
        let failed = |e| match crate::net::cancelled() {
            true => FormatError::Cancelled,
            false => failed(e),
        };
        for date in self.dates(layer, day, raster) {
            self.again();
            let sql = match date {
                "" => {
                    "SELECT z, x, y, data FROM tiles WHERE layer = ?1 AND (date = ?2 OR date IS NULL)"
                }
                _ => "SELECT z, x, y, data FROM tiles WHERE layer = ?1 AND date = ?2",
            };
            let mut q = self.c.prepare(sql).map_err(failed)?;
            let mut rows = q.query([layer, date]).map_err(failed)?;
            while let Some(r) = rows.next().map_err(failed)? {
                let tile = (number(r, 0)?, number(r, 1)?, number(r, 2)?);
                let data = r.get_ref(3).map_err(failed)?;
                let data = data.as_blob().map_err(|_| FormatError::Picture)?;
                if data.len() > MAX_TILE as usize {
                    return Err(FormatError::TooLarge);
                }
                f(tile, data)?;
            }
        }
        Ok(())
    }

    /// The worst of what was written about the places of a day. It is a note,
    /// so a wrong one is nothing.
    pub fn view(&self, day: i64, layers: &[(String, u64)]) -> Option<View> {
        if !self.picks {
            return None;
        }
        self.again();
        let sql = "SELECT layer, date, covered, cloud FROM picks";
        let mut q = self.c.prepare(sql).ok()?;
        let mut rows = q.query([]).ok()?;
        let (mut out, mut n): (Option<View>, u64) = (None, 0);
        while let Some(r) = rows.next().ok()? {
            n += 1;
            let (layer, date) = (text(r, 0).ok()?, text(r, 1).ok()?);
            if n > MAX_PICKS {
                return None;
            }
            if time::day(date) != Some(day) || !layers.iter().any(|l| l.0 == layer) {
                continue;
            }
            let share = |i| r.get::<_, f64>(i).ok().filter(|v| (0.0..=1.0).contains(v));
            let (covered, cloud) = (share(2)?, share(3)?);
            let old = out.unwrap_or(View { cloud, covered });
            out = Some(View {
                cloud: old.cloud.max(cloud),
                covered: old.covered.min(covered),
            });
        }
        out
    }
}

fn add(
    all: &mut BTreeMap<(String, String), (u64, u64)>,
    k: (String, String),
    (tiles, bytes): (u64, u64),
) -> Result<(), FormatError> {
    let old = all.entry(k).or_default();
    *old = (old.0 + tiles, old.1 + bytes);
    if all.len() > MAX_GROUPS {
        return Err(FormatError::TooManyRecords);
    }
    Ok(())
}
