//! Sheets of one degree of large collections, brought when they are needed and
//! deleted when they are not.
//!
//! The files are Cloud Optimized GeoTIFFs: reduced copies of the picture lie
//! in front of it, each in one piece. Only the head of a file and the copy that
//! is wanted are downloaded. They keep their places, and what lies between
//! them is a hole that takes no room, so [`GeoTiff`] reads the file as if it
//! were whole.
//!
//! The collections publish no sums of a part of a file. A part is accepted
//! when the file still has the tag it was planned with, the length is right
//! and every block unpacks: a zlib stream ends with the sum of what is in it.

use crate::cells;
use crate::fetch::{self, Client, FetchError, in_parallel};
use crate::geotiff::{GeoTiff, TiffError, part_of_level};
use crate::registry::{self, Source};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{ErrorKind, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};

type Result<T> = std::result::Result<T, FetchError>;
/// West and south edge of a cell.
pub type Cell = (i32, i32);

/// More of a head than this is not asked for.
const LONGEST_HEAD: u64 = 1 << 20;
/// The largest part: the full picture of a cell of Copernicus DEM has 60 MB.
const LARGEST: u64 = 200_000_000;

/// A collection of files, one for each cell of one degree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Collection {
    /// Heights, 30 m.
    Glo30,
    /// Heights, 90 m; it has the cells that the other one leaves out.
    Glo90,
    /// Yearly median of Sentinel-2, 10 m.
    WorldCover,
}

impl Collection {
    pub const fn source(self) -> Option<&'static Source> {
        match self {
            Self::Glo30 => Some(&registry::COPERNICUS_DEM),
            Self::Glo90 => Some(&registry::COPERNICUS_DEM_90),
            // Known to the Data Engine, not to the builds.
            Self::WorldCover => None,
        }
    }

    fn bucket(self) -> &'static str {
        #[cfg(test)]
        if let Some(s) = tests::SERVER.get() {
            return s;
        }
        match self {
            Self::Glo30 => registry::COPERNICUS_DEM_URL,
            Self::Glo90 => registry::COPERNICUS_DEM_90_URL,
            Self::WorldCover => registry::WORLDCOVER_S2_URL,
        }
    }

    fn url(self, (west, south): Cell) -> String {
        let bucket = self.bucket();
        match self {
            Self::Glo30 | Self::Glo90 => {
                let name = self.stem((west, south));
                format!("{bucket}/{name}/{name}.tif")
            }
            Self::WorldCover => {
                let name = cells::short(west, south);
                let row = &name[..3];
                format!("{bucket}/{S2}{row}/ESA_WorldCover_10m_2021_v200_{name}_S2RGBNIR.tif")
            }
        }
    }

    fn stem(self, (west, south): Cell) -> String {
        let name = cells::file_stem(west, south);
        match self {
            Self::Glo90 => name.replace("_COG_10_", "_COG_30_"),
            _ => name,
        }
    }

    /// Bytes that hold the tables of nearly every file.
    const fn head(self) -> u64 {
        match self {
            Self::Glo30 => 1536,
            Self::Glo90 => 1024,
            Self::WorldCover => 5120,
        }
    }

    fn check(self, file: &Path, reduced: usize) -> std::result::Result<(), TiffError> {
        let heights = !matches!(self, Self::WorldCover);
        let f = match heights {
            true => GeoTiff::open_reduced(file, reduced)?,
            false => GeoTiff::open_reduced_colors(file, reduced)?,
        };
        let (across, down) = f.grid();
        for (x, y) in (0..down).flat_map(|y| (0..across).map(move |x| (x, y))) {
            match heights {
                true => drop(f.read_block(x, y)?),
                false => drop(f.read_colors(x, y)?),
            }
        }
        Ok(())
    }

    /// All cells the collection has now, from its own list.
    pub fn cells(self, client: &Client) -> Result<Vec<Cell>> {
        let bucket = self.bucket();
        let mut out = match self {
            Self::Glo30 | Self::Glo90 => {
                let text = client.text(&format!("{bucket}/tileList.txt"), 10 << 20)?;
                let of = |l: &str| {
                    let rest = l.trim().split_once("_COG_")?.1.get(3..)?;
                    let (lat, lon) = (rest.get(..3)?, rest.get(7..11)?);
                    named(&format!("{lat}{lon}"))
                };
                text.lines()
                    .filter(|l| !l.trim().is_empty())
                    .map(|l| of(l).ok_or(FetchError::Unknown("the names of its files")))
                    .collect::<Result<Vec<_>>>()?
            }
            Self::WorldCover => {
                let mut out = Vec::new();
                let mut next = String::new();
                loop {
                    let url = format!("{bucket}/?list-type=2&prefix={S2}{next}");
                    let page = client.text(&url, 10 << 20)?;
                    let keys = between(&page, "<Key>", "</Key>");
                    out.extend(keys.iter().filter_map(|k| {
                        let name = k.strip_suffix("_S2RGBNIR.tif")?;
                        named(name.rsplit('_').next()?)
                    }));
                    let more =
                        between(&page, "<NextContinuationToken>", "</NextContinuationToken>");
                    let Some(token) = more.first() else {
                        break;
                    };
                    next = format!("&continuation-token={}", escaped(token));
                }
                out
            }
        };
        out.sort_unstable();
        out.dedup();
        if out.is_empty() {
            return Err(FetchError::Unknown("the names of its files"));
        }
        Ok(out)
    }
}

const S2: &str = "rgbnir/2021/";

/// `N46E007`.
fn named(name: &str) -> Option<Cell> {
    let part = |s: &str, plus: char, minus: char| {
        let sign = match s.chars().next()? {
            c if c == plus => 1,
            c if c == minus => -1,
            _ => return None,
        };
        Some(sign * s[1..].parse::<i32>().ok()?)
    };
    if name.len() != 7 || !name.is_ascii() {
        return None;
    }
    let (s, w) = (part(&name[..3], 'N', 'S')?, part(&name[3..], 'E', 'W')?);
    ((-90..90).contains(&s) && (-180..180).contains(&w)).then_some((w, s))
}

fn between<'a>(text: &'a str, open: &str, close: &str) -> Vec<&'a str> {
    let parts = text.split(open).skip(1);
    parts.filter_map(|p| Some(p.split_once(close)?.0)).collect()
}

fn escaped(token: &str) -> String {
    let one = |b: u8| match b {
        b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => char::from(b).to_string(),
        b => format!("%{b:02X}"),
    };
    token.bytes().map(one).collect()
}

/// What is taken of one file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sheet {
    pub cell: Cell,
    pub etag: String,
    /// Day of the file, YYMMDD.
    pub day: String,
    /// Bytes from the beginning.
    pub head: u64,
    /// ... and of the copy.
    pub from: u64,
    pub to: u64,
}

impl Sheet {
    pub const fn bytes(&self) -> u64 {
        self.head + self.to - self.from
    }
}

fn plan_one(client: &Client, of: Collection, reduced: usize, cell: Cell) -> Result<Option<Sheet>> {
    let url = of.url(cell);
    let mut want = of.head();
    loop {
        let Some((head, about)) = client.beginning(&url, want)? else {
            return Ok(None);
        };
        let len = about
            .bytes
            .ok_or(FetchError::Unknown("the size of the file"))?;
        let part = match part_of_level(&head, len, reduced) {
            Err(TiffError::Io(e)) if e.kind() == ErrorKind::UnexpectedEof => {
                want *= 4;
                if want > LONGEST_HEAD {
                    return Err(broken(&url, "its tables are too long"));
                }
                continue;
            }
            Err(e) => return Err(broken(&url, &e.to_string())),
            Ok(p) => p,
        };
        if part.end - part.start > LARGEST {
            return Err(broken(&url, "the part is too large"));
        }
        let day = about.modified.as_deref().and_then(fetch::yymmdd);
        return Ok(Some(Sheet {
            cell,
            etag: about
                .etag
                .ok_or(FetchError::Unknown("the tag of the file"))?,
            day: day.ok_or(FetchError::Unknown("the date of the file"))?,
            head: head.len() as u64,
            from: part.start,
            to: part.end,
        }));
    }
}

fn broken(url: &str, reason: &str) -> FetchError {
    FetchError::Http {
        url: url.into(),
        reason: reason.into(),
    }
}

/// Asks every file for its size and tables, about 2 KB each. What is known
/// stands in `journal`, so that a second run asks for nothing. Cells without a
/// file are left out.
pub fn plan(
    client: &Client,
    of: Collection,
    reduced: usize,
    want: &[Cell],
    journal: &Path,
    threads: usize,
    told: &(dyn Fn(usize, usize) + Sync),
) -> Result<BTreeMap<Cell, Sheet>> {
    let mut known: BTreeMap<Cell, Option<Sheet>> = BTreeMap::new();
    let mut whole = 0;
    match std::fs::read_to_string(journal) {
        Ok(text) => {
            for l in text.split_inclusive('\n').filter(|l| l.ends_with('\n')) {
                // A line that was cut by a break ends the good part.
                let Ok((cell, sheet)) = serde_json::from_str(l) else {
                    break;
                };
                known.insert(cell, sheet);
                whole += l.len() as u64;
            }
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    let mut out = File::options()
        .create(true)
        .write(true)
        .truncate(false)
        .open(journal)?;
    out.set_len(whole)?;
    out.seek(SeekFrom::End(0))?;
    let out = Mutex::new(out);
    let left: Vec<Cell> = want
        .iter()
        .filter(|c| !known.contains_key(c))
        .copied()
        .collect();
    let done = AtomicUsize::new(want.len() - left.len());
    let new = in_parallel(threads, &left, |cell| {
        let sheet = plan_one(client, of, reduced, *cell)?;
        let line = serde_json::to_string(&(cell, &sheet)).map_err(std::io::Error::from)?;
        let mut f = out.lock().unwrap_or_else(PoisonError::into_inner);
        f.write_all(format!("{line}\n").as_bytes())?;
        told(done.fetch_add(1, Relaxed) + 1, want.len());
        Ok((*cell, sheet))
    })?;
    known.extend(new);
    let all = want
        .iter()
        .filter_map(|c| Some((*c, known.get(c)?.clone()?)));
    Ok(all.collect())
}

/// Where a [`Supply`] with the directory `dir` puts a sheet.
pub fn path(dir: &Path, (of, reduced): Kind, cell: Cell) -> PathBuf {
    let of = match of {
        Collection::Glo30 => "glo30",
        Collection::Glo90 => "glo90",
        Collection::WorldCover => "s2",
    };
    dir.join(format!(
        "{of}-{reduced}-{}.tif",
        cells::short(cell.0, cell.1)
    ))
}

struct State {
    of: Collection,
    reduced: usize,
    sheet: Sheet,
    /// Jobs that still need it.
    left: AtomicUsize,
    here: Mutex<bool>,
}

/// Brings the sheets of jobs, one after another or several at once.
pub struct Supply<'a> {
    client: &'a Client,
    dir: PathBuf,
    sheets: HashMap<Cell, State>,
    /// Files downloaded at once for one job.
    threads: usize,
    loaded: AtomicU64,
}

/// Which copy of which collection a sheet is of.
pub type Kind = (Collection, usize);

impl<'a> Supply<'a> {
    /// `jobs`: the cells each of them needs. A sheet is deleted after the last
    /// job with it; cells without a sheet are passed over.
    pub fn new<'j>(
        client: &'a Client,
        dir: PathBuf,
        sheets: impl IntoIterator<Item = (Kind, Sheet)>,
        jobs: impl IntoIterator<Item = &'j [Cell]>,
        threads: usize,
    ) -> Result<Self> {
        std::fs::create_dir_all(&dir)?;
        let state = |((of, reduced), sheet): (Kind, Sheet)| {
            let s = State {
                of,
                reduced,
                sheet,
                left: AtomicUsize::new(0),
                here: Mutex::new(false),
            };
            (s.sheet.cell, s)
        };
        let sheets: HashMap<Cell, State> = sheets.into_iter().map(state).collect();
        for c in jobs.into_iter().flatten() {
            if let Some(s) = sheets.get(c) {
                s.left.fetch_add(1, Relaxed);
            }
        }
        Ok(Self {
            client,
            dir,
            sheets,
            threads,
            loaded: AtomicU64::new(0),
        })
    }

    /// Bytes that the jobs take together if nothing is here.
    pub fn bytes(&self) -> u64 {
        let used = self.sheets.values().filter(|s| s.left.load(Relaxed) > 0);
        used.map(|s| s.sheet.bytes()).sum()
    }

    /// Bytes that came through the net so far.
    pub fn loaded(&self) -> u64 {
        self.loaded.load(Relaxed)
    }

    pub fn has(&self, cell: Cell) -> bool {
        self.sheets.contains_key(&cell)
    }

    /// Where the sheet of a cell is while it is here.
    pub fn path(&self, cell: Cell) -> PathBuf {
        let kind = self.sheets.get(&cell).map(|s| (s.of, s.reduced));
        path(&self.dir, kind.unwrap_or((Collection::Glo30, 1)), cell)
    }

    /// Everything a job needs is here afterwards.
    pub fn bring(&self, job: &[Cell]) -> Result<()> {
        let need: Vec<Cell> = job.iter().filter(|c| self.has(**c)).copied().collect();
        // With what others are loading as well: better too much than too little.
        let absent = need.iter().filter(|c| !self.path(**c).exists());
        let bytes = absent.map(|c| self.sheets[c].sheet.bytes()).sum();
        fetch::check_space(&self.dir, bytes)?;
        in_parallel(self.threads, &need, |c| {
            let s = &self.sheets[c];
            let mut here = s.here.lock().unwrap_or_else(PoisonError::into_inner);
            if !*here {
                self.bring_one(s)?;
                *here = true;
            }
            Ok(())
        })?;
        Ok(())
    }

    fn bring_one(&self, s: &State) -> Result<()> {
        let path = self.path(s.sheet.cell);
        // From the last run: it got its name when it was whole.
        if path.metadata().is_ok_and(|m| m.len() == s.sheet.to) {
            return Ok(());
        }
        let url = s.of.url(s.sheet.cell);
        let part = path.with_extension("part");
        for again in [true, false] {
            let get = |r| self.client.range(&url, &s.sheet.etag, r);
            let (head, body) = (get(0..s.sheet.head)?, get(s.sheet.from..s.sheet.to)?);
            self.loaded.fetch_add(s.sheet.bytes(), Relaxed);
            let mut f = File::create(&part)?;
            // The first blocks may begin inside of the head: the same bytes.
            f.write_all(&head)?;
            f.seek(SeekFrom::Start(s.sheet.from))?;
            f.write_all(&body)?;
            f.set_len(s.sheet.to)?;
            drop(f);
            match s.of.check(&part, s.reduced) {
                Ok(()) => break,
                Err(_) if again => {}
                Err(e) => {
                    let _ = std::fs::remove_file(&part);
                    return Err(broken(&url, &e.to_string()));
                }
            }
        }
        std::fs::rename(&part, &path)?;
        Ok(())
    }

    /// A job is over. Deletes the sheets nobody needs any more and names them.
    pub fn finish(&self, job: &[Cell]) -> Vec<Cell> {
        let last = |c: &&Cell| {
            let s = self.sheets.get(c);
            s.is_some_and(|s| s.left.fetch_sub(1, Relaxed) == 1)
        };
        let gone: Vec<Cell> = job.iter().filter(last).copied().collect();
        for c in &gone {
            // A file that stays costs room and nothing else.
            let _ = std::fs::remove_file(self.path(*c));
        }
        gone
    }
}

/// Cells of `all` that touch one of the boxes (west, south, east, north).
pub fn within(all: &[Cell], boxes: &[[f64; 4]]) -> HashSet<Cell> {
    let inside = |(w, s): &&Cell| {
        let (x, y) = (f64::from(*w), f64::from(*s));
        boxes
            .iter()
            .any(|b| x < b[2] && x + 1.0 > b[0] && y < b[3] && y + 1.0 > b[1])
    };
    all.iter().filter(inside).copied().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::sync::OnceLock;

    /// Stands in for all buckets.
    pub static SERVER: OnceLock<String> = OnceLock::new();
    const SIDE: usize = 32;

    /// 32 × 32 heights of a cell and a copy of 8 × 8 means before them, as in
    /// a Cloud Optimized GeoTIFF.
    fn cog(west: i32, south: i32) -> Vec<u8> {
        let h = |x: usize, y: usize| (x + 100 * y) as f32;
        let mean = |x: usize, y: usize| {
            let all = (0..16).map(|i| h(x * 4 + i % 4, y * 4 + i / 4));
            all.sum::<f32>() / 16.0
        };
        let packed = |n: usize, f: &dyn Fn(usize, usize) -> f32| {
            let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
            for i in 0..32 * 32 {
                let (x, y) = (i % 32, i / 32);
                let v = if x < n && y < n { f(x, y) } else { 0.0 };
                z.write_all(&v.to_le_bytes()).unwrap();
            }
            z.finish().unwrap()
        };
        let (small, full) = (packed(8, &mean), packed(SIDE, &h));
        let real = |v: &[f64]| v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
        let step = 1.0 / SIDE as f64;
        let keys: [u16; 16] = [1, 1, 0, 3, 1024, 0, 1, 2, 1025, 0, 1, 2, 2048, 0, 1, 4326];
        let extra = [
            real(&[step, step, 0.0]),
            real(&[0.0, 0.0, 0.0, west.into(), f64::from(south) + 1.0, 0.0]),
            keys.iter().flat_map(|k| k.to_le_bytes()).collect(),
        ];
        const DATA: usize = 600;
        let table = |n: usize, copy: u32, at: usize, len: usize, place: Option<usize>| {
            let mut tags: Vec<(u16, u16, u32, u32)> = vec![
                (254, 4, 1, copy),
                (256, 4, 1, n as u32),
                (257, 4, 1, n as u32),
                (258, 3, 1, 32),
                (259, 3, 1, 8),
                (322, 4, 1, 32),
                (323, 4, 1, 32),
                (324, 4, 1, at as u32),
                (325, 4, 1, len as u32),
                (339, 3, 1, 3),
            ];
            if let Some(p) = place.map(|p| p as u32) {
                tags.push((33550, 12, 3, p));
                tags.push((33922, 12, 6, p + 24));
                tags.push((34735, 3, 16, p + 72));
            }
            let mut out = (tags.len() as u16).to_le_bytes().to_vec();
            for (t, k, n, v) in tags {
                out.extend(t.to_le_bytes());
                out.extend(k.to_le_bytes());
                out.extend(n.to_le_bytes());
                out.extend(v.to_le_bytes());
            }
            out
        };
        // Header, both tables, what the first one points to, the copies.
        let first_len = 2 + 13 * 12 + 4;
        let second_len = 2 + 10 * 12 + 4;
        let place = 8 + first_len + second_len;
        let mut out = b"II\x2a\0\x08\0\0\0".to_vec();
        out.extend(table(SIDE, 0, DATA + small.len(), full.len(), Some(place)));
        out.extend(((8 + first_len) as u32).to_le_bytes());
        out.extend(table(8, 1, DATA, small.len(), None));
        out.extend([0; 4]);
        out.extend(extra.concat());
        assert!(out.len() <= DATA);
        out.resize(DATA, 0);
        out.extend(small);
        out.extend(full);
        out
    }

    /// Knows the cells of the fifth row north of the equator. The one at 9
    /// comes damaged once, the one at 8 always.
    fn serve() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        SERVER
            .set(format!("http://{}", l.local_addr().unwrap()))
            .unwrap();
        std::thread::spawn(move || {
            let mut damaged = false;
            for s in l.incoming() {
                let mut s = s.unwrap();
                let mut lines = BufReader::new(s.try_clone().unwrap()).lines();
                let first = lines.next().unwrap().unwrap();
                let mut range = (0, usize::MAX);
                for l in lines.map_while(|l| l.ok()).take_while(|l| !l.is_empty()) {
                    if let Some(v) = l.to_ascii_lowercase().strip_prefix("range: bytes=") {
                        let (a, b) = v.split_once('-').unwrap();
                        range = (a.parse().unwrap(), b.parse::<usize>().unwrap() + 1);
                    }
                }
                let found = (5..20).find(|w| first.contains(&cells::file_stem(*w, 5)));
                let Some(w) = found else {
                    let no = b"HTTP/1.1 404 No\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                    s.write_all(no).unwrap();
                    continue;
                };
                let mut all = cog(w, 5);
                let n = all.len();
                if range.0 >= 600 && (w == 8 || w == 9 && !damaged) {
                    damaged |= w == 9;
                    all[range.0 + 9] ^= 0x55;
                }
                let part = &all[range.0..range.1.min(n)];
                let head = format!(
                    "HTTP/1.1 206 Part\r\nContent-Range: bytes {}-{}/{n}\r\nETag: \"abc{w}\"\r\n\
                     Last-Modified: Mon, 09 May 2022 10:00:00 GMT\r\nContent-Length: {}\r\n\
                     Connection: close\r\n\r\n",
                    range.0,
                    range.0 + part.len() - 1,
                    part.len()
                );
                s.write_all(head.as_bytes()).unwrap();
                s.write_all(part).unwrap();
            }
        });
    }

    #[test]
    fn sheets_come_and_go() {
        serve();
        let client = Client::for_tests();
        let dir = tempfile::tempdir().unwrap();
        let journal = dir.path().join("plan");
        let want = [(5, 5), (6, 5), (7, 5), (30, 5)];
        let of = Collection::Glo30;
        let kind = (of, 4);
        let plan = |told: &(dyn Fn(usize, usize) + Sync)| {
            super::plan(&client, of, 4, &want, &journal, 2, told).unwrap()
        };
        let sheets = plan(&|_, _| {});
        // The last one has no file.
        assert_eq!(sheets.keys().copied().collect::<Vec<_>>(), want[..3]);
        let one = &sheets[&(5, 5)];
        let full = cog(5, 5).len() as u64;
        assert_eq!((one.from, one.day.as_str()), (600, "220509"));
        assert!(one.to < full && one.head <= full);
        // Again: nobody is asked. A line that was cut is asked for again.
        assert_eq!(plan(&|_, _| panic!("asked")), sheets);
        let text = std::fs::read_to_string(&journal).unwrap();
        std::fs::write(&journal, &text[..text.len() - 9]).unwrap();
        let asked = AtomicUsize::new(0);
        assert_eq!(
            plan(&|_, _| {
                asked.fetch_add(1, Relaxed);
            }),
            sheets
        );
        assert_eq!(asked.load(Relaxed), 1);

        let jobs: [&[Cell]; 2] = [&[(5, 5), (6, 5)], &[(6, 5), (7, 5), (30, 5)]];
        let place = dir.path().join("sheets");
        let all = || sheets.values().map(|s| (kind, s.clone()));
        let s = Supply::new(&client, place.clone(), all(), jobs, 2).unwrap();
        let bytes: u64 = sheets.values().map(Sheet::bytes).sum();
        assert_eq!(s.bytes(), bytes);
        s.bring(jobs[0]).unwrap();
        let f = GeoTiff::open_reduced(&s.path((6, 5)), 4).unwrap();
        assert_eq!((f.width, f.height), (8, 8));
        // The mean of the first 4 × 4 lies between them.
        let block = f.read_block(0, 0).unwrap();
        assert!((block[0] - 151.5).abs() < 0.01, "{}", block[0]);
        assert!((f.origin.0 - (6.0 + 1.5 / 32.0)).abs() < 1e-9);
        assert!((f.origin.1 - (6.0 - 1.5 / 32.0)).abs() < 1e-9);
        assert!((f.step.0 - 0.125).abs() < 1e-9);
        assert!(GeoTiff::open_reduced(&s.path((6, 5)), 2).is_err());
        // The second job needs one of them.
        assert_eq!(s.finish(jobs[0]), [(5, 5)]);
        assert!(!s.path((5, 5)).exists() && s.path((6, 5)).exists());

        // The next run takes what is here.
        let s = Supply::new(&client, place, all(), [jobs[1]], 2).unwrap();
        s.bring(jobs[1]).unwrap();
        assert_eq!(s.loaded(), sheets[&(7, 5)].bytes());
        assert_eq!(s.finish(jobs[1]), [(6, 5), (7, 5)]);

        // Damage is noticed; it is asked for once more and never kept.
        let bad = [(8, 5), (9, 5)];
        let sheets = super::plan(&client, of, 4, &bad, &journal, 1, &|_, _| {}).unwrap();
        let all = sheets.values().map(|s| (kind, s.clone()));
        let s = Supply::new(&client, dir.path().join("bad"), all, [&bad[..]], 1).unwrap();
        s.bring(&bad[1..]).unwrap();
        assert!(s.bring(&bad[..1]).is_err());
        assert!(s.path((9, 5)).exists() && !s.path((8, 5)).exists());
    }

    #[test]
    fn names_of_cells() {
        assert_eq!(named("N46E007"), Some((7, 46)));
        assert_eq!(named("S22W171"), Some((-171, -22)));
        for bad in ["N46E07", "X46E007", "N96E007", "N46E190", "N4\u{e9}E007"] {
            assert_eq!(named(bad), None, "{bad}");
        }
        assert_eq!(escaped("a+/=z"), "a%2B%2F%3Dz");
        let all = [(5, 44), (6, 44), (6, 45), (-17, 28)];
        assert_eq!(
            within(&all, &[[6.0, 44.2, 6.9, 45.0]]),
            HashSet::from([(6, 44)])
        );
    }
}
