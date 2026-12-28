//! Cuts a planet file into the extracts of regions, like the "smart" strategy
//! of other tools: a region gets the nodes inside its outline, every way that
//! has one of them, whole, and every multipolygon that has such a way, with
//! all its ways. Other relations are kept if they have a member in the region.
//!
//! The planet is larger than the memory and than the fast disk, so it is read
//! from end to end and little is kept in between:
//!
//! 1. nodes: where the set of regions changes along the ids ([`runs`]);
//! 2. ways: they go to a file of each region; nodes they need from outside of
//!    it are noted, ways of multipolygons are put aside;
//! 3. ways that only a multipolygon brings into a region;
//! 4. relations;
//! 5. nodes again, now straight into the extracts;
//! 6. each extract gets its ways and relations.
//!
//! The MD5 of the source is made on the way, so it need not be read for that.
//!
//! What is done stands in `state.json`; after a break the work goes on from
//! the last note, a few gigabytes back at most.

mod place;
mod runs;
mod store;

use anyhow::{Context, Result, bail, ensure};
use geocore::varint::{self, Cursor};
use geocore::{Coord, Polygon};
use geosource::osc::is_whole_area;
use geosource::pbf::{
    self, Block, BlockWriter, Frame, Header, MemberKind, Want, parse_blob, parse_header_blob,
};
use md5::{Digest, Md5};
use place::{Places, Sets};
use rayon::prelude::*;
use runs::{Lookup, Runs};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::time::Instant;
use store::{Lengths, Store};

/// One extract to make.
pub struct Cut {
    /// Name of the file before the date.
    pub name: String,
    pub outline: Vec<Polygon>,
    /// It has only what no other extract has: for the rest of a continent.
    pub last: bool,
}

/// Which nodes one of several extracts has by their place: for bringing it up
/// to date on its own.
pub struct Inside {
    sets: Sets,
    places: Places,
    region: u16,
}

impl Inside {
    /// The extract `cuts[n]`. The others matter only if one of them is `last`.
    pub fn new(cuts: &[Cut], n: usize) -> Self {
        let sets = Sets::new(&[]);
        let outlines: Vec<&[Polygon]> = cuts.iter().map(|c| &c.outline[..]).collect();
        let last = cuts.iter().map(|c| c.last).collect();
        Self {
            places: Places::new(&outlines, last, &sets),
            sets,
            region: n as u16,
        }
    }

    pub fn contains(&self, c: Coord) -> bool {
        let set = self.places.at(c, &self.sets, &mut Vec::new());
        set != 0 && self.sets.regions(set).contains(&self.region)
    }
}

pub struct Options<'a> {
    pub planet: &'a Path,
    /// Extracts go here as `<name>-<version>.osm.pbf`.
    pub out: &'a Path,
    /// For files in between; needs a fast disk.
    pub work: &'a Path,
    /// Date of the data, YYMMDD.
    pub version: &'a str,
    pub cuts: &'a [Cut],
    /// What the MD5 of the planet should be.
    pub md5: Option<&'a str>,
    /// Bytes of the source decoded at once.
    pub batch: usize,
    /// Bytes of the source between two notes of what is done.
    pub note_every: u64,
    /// Asked at every note; an error stops the work, which can go on later.
    /// Gets the bytes in `work`.
    pub may_go_on: &'a dyn Fn(u64) -> Result<()>,
    pub log: &'a dyn Fn(&Event),
}

/// What is told to the person who waits. Sizes in bytes; `between`: of the
/// files in between.
#[derive(Clone, Copy, Debug)]
pub enum Event {
    Begins(Step),
    At {
        step: Step,
        done: u64,
        of: u64,
        between: u64,
    },
    Ends {
        step: Step,
        between: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Step {
    Nodes,
    Ways,
    Areas,
    Relations,
    Checksum,
    Extracts,
    Join,
    Done,
}

/// What is in an extract.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    pub nodes: u64,
    /// Of them outside of the outline, for ways that cross it.
    pub nodes_outside: u64,
    pub ways: u64,
    /// Of them only because of a multipolygon.
    pub ways_outside: u64,
    pub relations: u64,
    /// Nodes and ways that the source itself does not have.
    pub nodes_missing: u64,
    pub ways_missing: u64,
    pub bytes: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct State {
    /// What the state belongs to: source, outlines, version of this program.
    key: String,
    pub version: String,
    pub step: Step,
    /// The step has done the source up to here.
    pub position: u64,
    pub source_bytes: u64,
    /// Where ways and relations begin.
    ways_at: u64,
    relations_at: u64,
    work: Lengths,
    out: Lengths,
    sets: Vec<Vec<u16>>,
    /// Files with nodes from outside.
    lists: usize,
    /// Is the source what its MD5 says? `None`: not known yet.
    pub checked: Option<bool>,
    pub regions: Vec<String>,
    pub counts: Vec<Counts>,
    /// Extracts that are complete.
    pub ready: Vec<String>,
    /// Time of each step, breaks not counted.
    pub seconds: Vec<(Step, f64)>,
    /// Most bytes in the directory for files in between.
    pub work_peak: u64,
}

const STATE: &str = "state.json";
const PART: &str = ".part";
/// Nodes from outside held in memory.
const LIST: usize = 30_000_000;
/// Format of the files in between.
const FORMAT: u32 = 1;

/// The state of the work in a directory, if there is any.
pub fn state(work: &Path) -> Option<State> {
    serde_json::from_slice(&std::fs::read(work.join(STATE)).ok()?).ok()
}

// ---------------------------------------------------------------- reading --

/// Blobs next to each other.
struct Batch {
    blobs: Vec<Vec<u8>>,
    /// Position in the source after them.
    end: u64,
}

/// Calls `each` with the blobs from `from` to `to`, while the next ones are
/// being read. `sum` gets the bytes too.
fn stream(
    path: &Path,
    (from, to): (u64, u64),
    batch: usize,
    sum: Option<&mut Md5>,
    each: &mut dyn FnMut(Batch) -> Result<()>,
) -> Result<()> {
    std::thread::scope(|s| {
        let (tx, rx) = sync_channel(2);
        let reader = s.spawn(move || {
            if let Err(e) = read_blobs(path, from, to, batch, sum, &tx) {
                tx.send(Err(e)).ok();
            }
        });
        let result = rx.iter().try_for_each(|b| each(b?));
        drop(rx); // The reader stops if it still has something to send.
        if let Err(panic) = reader.join() {
            std::panic::resume_unwind(panic);
        }
        result
    })
}

fn read_blobs(
    path: &Path,
    from: u64,
    to: u64,
    batch: usize,
    mut sum: Option<&mut Md5>,
    tx: &SyncSender<Result<Batch>>,
) -> Result<()> {
    const CHUNK: u64 = 8 << 20;
    let mut file = File::open(path).with_context(|| path.display().to_string())?;
    file.seek(SeekFrom::Start(from))?;
    let (mut buf, mut read, mut blobs, mut bytes) = (Vec::new(), from, Vec::new(), 0);
    let mut done = from;
    loop {
        let mut at = 0;
        while let Some(f) = pbf::frame(&buf[at..])? {
            let Some(blob) = buf[at..].get(f.blob.clone()) else {
                break;
            };
            if f.data {
                bytes += blob.len();
                blobs.push(blob.to_vec());
            }
            at += f.blob.end;
            done += f.blob.end as u64;
            if bytes >= batch {
                let blobs = std::mem::take(&mut blobs);
                bytes = 0;
                if tx.send(Ok(Batch { blobs, end: done })).is_err() {
                    return Ok(());
                }
            }
        }
        buf.drain(..at);
        if read == to {
            break;
        }
        let have = buf.len();
        let n = CHUNK.min(to - read);
        buf.resize(have + n as usize, 0);
        file.read_exact(&mut buf[have..])
            .context("the source ends too early")?;
        if let Some(s) = &mut sum {
            s.update(&buf[have..]);
        }
        read += n;
    }
    ensure!(buf.is_empty(), "the source ends in the middle of a block");
    tx.send(Ok(Batch { blobs, end: done })).ok();
    Ok(())
}

fn decode(blobs: &[Vec<u8>], want: Want) -> Result<Vec<Block>> {
    let read = |b: &Vec<u8>| Ok(parse_blob(b, want)?);
    blobs.par_iter().map(read).collect()
}

/// A position in the source, for [`Finder`].
struct Finder {
    file: File,
    len: u64,
}

impl Finder {
    fn read(&mut self, at: u64, len: u64) -> Result<Vec<u8>> {
        let mut buf = vec![0; len.min(self.len - at) as usize];
        self.file.seek(SeekFrom::Start(at))?;
        self.file.read_exact(&mut buf)?;
        Ok(buf)
    }

    /// Start of the first blob from `at` on, wherever that is.
    fn sync(&mut self, at: u64) -> Result<Option<u64>> {
        const NAME: &[u8] = b"\x0a\x07OSMData";
        let buf = self.read(at, 80 << 20)?;
        for (i, _) in buf
            .windows(NAME.len())
            .enumerate()
            .filter(|(_, w)| *w == NAME)
        {
            // The name may stand inside of a blob by chance; two blobs one
            // after the other do not.
            let Some(start) = i.checked_sub(4) else {
                continue;
            };
            let Ok(Some(f)) = pbf::frame(&buf[start..]) else {
                continue;
            };
            let next = start + f.blob.end;
            let end = at + next as u64 == self.len;
            if f.data && (end || buf.get(next..).is_some_and(is_blob)) {
                return Ok(Some(at + start as u64));
            }
        }
        Ok(None)
    }

    /// Kind of the objects of the blob at `at` (0 nodes, 1 ways, 2 relations)
    /// and the start of the next one.
    fn kind(&mut self, at: u64) -> Result<(Option<u8>, u64)> {
        let mut buf = self.read(at, 1 << 20)?;
        let f = pbf::frame(&buf)?.context("the source ends in the middle of a block")?;
        if buf.len() < f.blob.end {
            buf = self.read(at, f.blob.end as u64)?;
        }
        let next = at + f.blob.end as u64;
        let blob = buf
            .get(f.blob)
            .context("the source ends in the middle of a block")?;
        if !f.data {
            return Ok((None, next));
        }
        let b = parse_blob(blob, Want::ALL)?;
        let has = [
            !b.nodes.is_empty(),
            !b.ways.is_empty(),
            !b.relations.is_empty(),
        ];
        ensure!(
            has.iter().filter(|h| **h).count() < 2,
            "a block of the source has objects of several kinds"
        );
        Ok((has.iter().position(|h| *h).map(|k| k as u8), next))
    }

    /// Start of the first blob with objects of this kind or a later one.
    fn first(&mut self, kind: u8) -> Result<u64> {
        let (mut low, mut high) = (0, self.len);
        while high - low > 64 << 20 {
            let middle = low + (high - low) / 2;
            let mut later = true;
            if let Some(mut at) = self.sync(middle)? {
                while at < self.len {
                    let (k, next) = self.kind(at)?;
                    if let Some(k) = k {
                        later = k >= kind;
                        if !later {
                            low = at.max(low);
                        }
                        break;
                    }
                    at = next;
                }
            }
            if later {
                high = middle;
            } else if low < middle {
                low = middle;
            }
        }
        // `low` may be inside of a blob now.
        let mut at = if low == 0 {
            0
        } else {
            self.sync(low)?.unwrap_or(self.len)
        };
        while at < self.len {
            let (k, next) = self.kind(at)?;
            if k.is_some_and(|k| k >= kind) {
                return Ok(at);
            }
            at = next;
        }
        Ok(self.len)
    }
}

fn is_blob(b: &[u8]) -> bool {
    matches!(pbf::frame(b), Ok(Some(f)) if f.data)
}

fn read_header(planet: &Path) -> Result<Header> {
    let mut start = Vec::new();
    File::open(planet)?.take(1 << 20).read_to_end(&mut start)?;
    let f = pbf::frame(&start)?.context("the source is empty")?;
    ensure!(!f.data, "the source has no header");
    let blob = start.get(f.blob).context("the header is too long")?;
    Ok(parse_header_blob(blob)?)
}

// ---------------------------------------------------------------- writing --

/// Objects of one block for one file.
type Chosen = Vec<(u16, u32)>;

/// Packs the chosen objects of blocks into blobs; pairs of file and bytes, in
/// the order of the objects.
fn pack(
    blocks: &[Block],
    chosen: &[Chosen],
    files: usize,
    add: impl Fn(&mut BlockWriter, &Block, usize) + Sync,
) -> Result<Vec<(usize, Vec<u8>)>> {
    let mut lists: Vec<Vec<(u32, u32)>> = vec![Vec::new(); files];
    for (n, c) in chosen.iter().enumerate() {
        for &(file, i) in c {
            lists[usize::from(file)].push((n as u32, i));
        }
    }
    let work: Vec<(usize, &[(u32, u32)])> = lists
        .iter()
        .enumerate()
        .flat_map(|(f, l)| l.chunks(64_000).map(move |c| (f, c)))
        .collect();
    work.into_par_iter()
        .map(|(file, list)| {
            let (mut w, mut out) = (BlockWriter::default(), Vec::new());
            for &(block, i) in list {
                add(&mut w, &blocks[block as usize], i as usize);
                if w.is_full() {
                    out.extend(std::mem::take(&mut w).finish()?);
                }
            }
            if !w.is_empty() {
                out.extend(w.finish()?);
            }
            Ok((file, out))
        })
        .collect()
}

fn add_node(w: &mut BlockWriter, b: &Block, i: usize) {
    let n = &b.nodes[i];
    w.node(n.id, n.coord, b.node_tags(n).iter());
}

fn add_way(w: &mut BlockWriter, b: &Block, i: usize) {
    let x = &b.ways[i];
    w.way(x.id, b.way_refs(x), b.way_tags(x).iter());
}

fn add_relation(w: &mut BlockWriter, b: &Block, i: usize) {
    let r = &b.relations[i];
    let members = b.members(r).iter().map(|m| (m.kind, m.id, b.role(m)));
    w.relation(r.id, members, b.relation_tags(r).iter());
}

/// Sets of regions with their lists, without a lock for each object.
struct Known<'a> {
    sets: &'a Sets,
    lists: HashMap<u32, Arc<[u16]>>,
}

impl<'a> Known<'a> {
    fn new(sets: &'a Sets) -> Self {
        Self {
            sets,
            lists: HashMap::new(),
        }
    }

    fn regions(&mut self, set: u32) -> &[u16] {
        self.lists
            .entry(set)
            .or_insert_with(|| self.sets.regions(set))
    }
}

/// Blobs of a file in between, mapped.
struct Part(Option<memmap2::Mmap>);

impl Part {
    fn open(path: &Path) -> Result<Self> {
        let file = match File::open(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self(None)),
            f => f?,
        };
        // SAFETY: the file is in the directory of this run, which is locked,
        // and it is complete.
        Ok(Self(Some(unsafe { memmap2::Mmap::map(&file)? })))
    }

    fn bytes(&self) -> &[u8] {
        self.0.as_deref().unwrap_or_default()
    }

    /// Place and description of each blob.
    fn frames(&self) -> impl Iterator<Item = Result<(usize, Frame)>> {
        let (raw, mut at) = (self.bytes(), 0);
        std::iter::from_fn(move || {
            if at >= raw.len() {
                return None;
            }
            let start = at;
            let f = pbf::frame(&raw[at..]).map_err(anyhow::Error::from);
            let f = f.and_then(|f| f.context("a file in between is damaged"));
            at = f.as_ref().map_or(raw.len(), |f| start + f.blob.end);
            Some(f.map(|f| (start, f)))
        })
    }
}

// --------------------------------------------------- nodes from outside --

/// Writes pairs of a node and a region that needs it, sorted.
fn write_list(list: &mut Vec<(i64, u16)>) -> Vec<u8> {
    list.par_sort_unstable();
    list.dedup();
    let (mut out, mut last) = (Vec::with_capacity(list.len() * 3), 0);
    for (id, region) in list.drain(..) {
        varint::put_signed(&mut out, id - last);
        varint::put(&mut out, u64::from(region));
        last = id;
    }
    out
}

/// Reads several such lists as one.
struct Lists<'a> {
    parts: Vec<(Cursor<'a>, i64)>,
    heap: BinaryHeap<Reverse<(i64, u16, usize)>>,
}

impl<'a> Lists<'a> {
    fn new(files: &'a [Part]) -> Result<Self> {
        let mut l = Self {
            parts: files.iter().map(|p| (Cursor::new(p.bytes()), 0)).collect(),
            heap: BinaryHeap::new(),
        };
        (0..files.len()).try_for_each(|n| l.fill(n))?;
        Ok(l)
    }

    fn fill(&mut self, n: usize) -> Result<()> {
        let (c, last) = &mut self.parts[n];
        if !c.is_empty() {
            *last += c.signed()?;
            let region = c.varint()? as u16;
            self.heap.push(Reverse((*last, region, n)));
        }
        Ok(())
    }

    /// Shows the pairs up to a node, each once.
    fn each_up_to(&mut self, id: i64, mut show: impl FnMut(i64, u16)) -> Result<()> {
        let mut last = None;
        while let Some(&Reverse((node, region, n))) = self.heap.peek()
            && node <= id
        {
            self.heap.pop();
            if last.replace((node, region)) != Some((node, region)) {
                show(node, region);
            }
            self.fill(n)?;
        }
        Ok(())
    }

    fn up_to(&mut self, id: i64) -> Result<Vec<(i64, u16)>> {
        let mut out = Vec::new();
        self.each_up_to(id, |node, region| out.push((node, region)))?;
        Ok(out)
    }
}

// -------------------------------------------------------------------- run --

struct Run<'a> {
    o: &'a Options<'a>,
    state: State,
    work: Store,
    out: Store,
    sets: Sets,
    sum: Option<Md5>,
    started: Instant,
    /// Ways of multipolygons and the number of each multipolygon, by way.
    members: Vec<(i64, u32)>,
    areas: usize,
    /// Nodes that ways need from outside of a region, not written yet.
    outside: Vec<(i64, u16)>,
    /// Files to delete once the state no longer knows them.
    trash: Vec<String>,
}

fn way_file(region: usize) -> String {
    format!("ways-{region}{PART}")
}
fn late_file(region: usize) -> String {
    format!("areas-{region}{PART}")
}
fn relation_file(region: usize) -> String {
    format!("relations-{region}{PART}")
}
const ASIDE: &str = "aside.part";
const NODE_RUNS: [&str; 2] = ["nodes.part", "nodes-index.part"];
const WAY_RUNS: [&str; 2] = ["wayruns.part", "wayruns-index.part"];

fn list_file(n: usize) -> String {
    format!("outside-{n}{PART}")
}

/// Makes the extracts, or goes on making them.
pub fn split(o: &Options) -> Result<State> {
    ensure!(
        !o.cuts.is_empty() && o.cuts.len() < usize::from(u16::MAX),
        "no regions to cut"
    );
    std::fs::create_dir_all(o.work)?;
    std::fs::create_dir_all(o.out)?;
    let lock = File::create(o.work.join("lock"))?;
    ensure!(
        lock.try_lock().is_ok(),
        "another run works in {}",
        o.work.display()
    );
    let header = read_header(o.planet)?;
    let source_bytes = std::fs::metadata(o.planet)?.len();
    let mut h = blake3::Hasher::new();
    h.update(format!("{FORMAT} {source_bytes} {} {header:?}", o.version).as_bytes());
    for c in o.cuts {
        h.update(format!("{} {} {:?}\n", c.name, c.last, c.outline).as_bytes());
    }
    let key = h.finalize().to_hex().to_string();
    let state = match state(o.work) {
        Some(s) if s.key == key => s,
        Some(s) if s.step != Step::Done => bail!(
            "{} has the unfinished work on another source or other outlines: go on with them or \
             delete the directory",
            o.work.display()
        ),
        _ => {
            let mut f = Finder {
                file: File::open(o.planet)?,
                len: source_bytes,
            };
            let (ways_at, relations_at) = (f.first(1)?, f.first(2)?);
            State {
                key,
                version: o.version.into(),
                step: Step::Nodes,
                position: 0,
                source_bytes,
                ways_at,
                relations_at,
                work: Lengths::new(),
                out: Lengths::new(),
                sets: Vec::new(),
                lists: 0,
                checked: None,
                regions: o.cuts.iter().map(|c| c.name.clone()).collect(),
                counts: vec![Counts::default(); o.cuts.len()],
                ready: Vec::new(),
                seconds: Vec::new(),
                work_peak: 0,
            }
        }
    };
    if state.step == Step::Done {
        return Ok(state);
    }
    for name in &state.ready {
        finish_name(o, name)?;
    }
    let suffix = format!("-{}.osm.pbf{PART}", o.version);
    let mut run = Run {
        work: Store::open(o.work, state.work.clone(), PART, 256 << 10)?,
        // Large writes: this disk may be a slow one.
        out: Store::open(o.out, state.out.clone(), &suffix, 4 << 20)?,
        sets: Sets::new(&state.sets),
        // The sum is made on the way if nothing breaks.
        sum: (state.step == Step::Nodes && state.position == 0 && o.md5.is_some()).then(Md5::new),
        state,
        o,
        started: Instant::now(),
        members: Vec::new(),
        areas: 0,
        outside: Vec::new(),
        trash: Vec::new(),
    };
    run.save()?;
    loop {
        run.started = Instant::now();
        let step = run.state.step;
        (o.log)(&Event::Begins(step));
        let next = match step {
            Step::Nodes => run.nodes()?,
            Step::Ways => run.ways()?,
            Step::Areas => run.whole_areas()?,
            Step::Relations => run.relations()?,
            Step::Checksum => run.checksum()?,
            Step::Extracts => run.extracts(&header)?,
            Step::Join => run.join()?,
            Step::Done => break,
        };
        run.clock();
        run.state.step = next;
        run.state.position = match next {
            Step::Ways => run.state.ways_at,
            Step::Relations => run.state.relations_at,
            _ => 0,
        };
        run.save()?;
        let between = run.work.total();
        (o.log)(&Event::Ends { step, between });
    }
    let report = o.out.join(format!("split-{}.json", o.version));
    let counts: serde_json::Map<_, _> = run
        .state
        .regions
        .iter()
        .zip(&run.state.counts)
        .map(|(n, c)| Ok((n.clone(), serde_json::to_value(c)?)))
        .collect::<Result<_>>()?;
    std::fs::write(report, format!("{:#}\n", serde_json::Value::from(counts)))?;
    Ok(run.state)
}

fn extract_name(o: &Options, name: &str) -> String {
    format!("{name}-{}.osm.pbf", o.version)
}

/// Gives an extract that is complete its name.
fn finish_name(o: &Options, name: &str) -> Result<()> {
    let to = o.out.join(extract_name(o, name));
    let from = o.out.join(format!("{}{PART}", extract_name(o, name)));
    if from.exists() {
        std::fs::rename(&from, &to).with_context(|| to.display().to_string())?;
    }
    Ok(())
}

impl Run<'_> {
    /// Adds the time since the last call to that of the step.
    fn clock(&mut self) {
        let (step, time) = (self.state.step, self.started.elapsed().as_secs_f64());
        match self.state.seconds.iter_mut().find(|s| s.0 == step) {
            Some(s) => s.1 += time,
            None => self.state.seconds.push((step, time)),
        }
        self.started = Instant::now();
    }

    fn save(&mut self) -> Result<()> {
        self.state.work = self.work.safe()?;
        self.state.out = self.out.safe()?;
        self.state.sets = self.sets.all();
        let used = self.work.total();
        self.state.work_peak = self.state.work_peak.max(used);
        let part = self.o.work.join("state.json.new");
        let mut f = File::create(&part)?;
        std::io::Write::write_all(&mut f, &serde_json::to_vec(&self.state)?)?;
        f.sync_all()?;
        std::fs::rename(part, self.o.work.join(STATE))?;
        for name in std::mem::take(&mut self.trash) {
            match std::fs::remove_file(self.work.path(&name)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        (self.o.may_go_on)(used)
    }

    /// Reads the source from where the step is up to `to`.
    fn each(
        &mut self,
        to: u64,
        want: Want,
        f: &mut dyn FnMut(&mut Self, Vec<Block>) -> Result<()>,
    ) -> Result<()> {
        let (planet, batch) = (self.o.planet, self.o.batch);
        let from = self.state.position;
        // Taken out for the reader; it only counts what is read in order.
        let mut sum = self.sum.take();
        let mut noted = from;
        stream(planet, (from, to), batch, sum.as_mut(), &mut |b| {
            f(self, decode(&b.blobs, want)?)?;
            self.state.position = b.end;
            if b.end - noted >= self.o.note_every {
                noted = b.end;
                self.write_outside()?;
                self.clock();
                self.save()?;
                (self.o.log)(&Event::At {
                    step: self.state.step,
                    done: b.end - from,
                    of: to - from,
                    between: self.work.total(),
                });
            }
            Ok(())
        })?;
        self.sum = sum;
        Ok(())
    }

    fn write(
        &mut self,
        packed: Vec<(usize, Vec<u8>)>,
        name: impl Fn(usize) -> String,
    ) -> Result<()> {
        packed
            .iter()
            .try_for_each(|(file, bytes)| self.work.append(&name(*file), bytes))
    }

    fn write_runs(&mut self, names: [&str; 2], changes: Vec<Vec<(i64, u32)>>) -> Result<()> {
        let (mut w, written) = (runs::Writer::default(), self.work.len(names[0]));
        for (id, set) in changes.into_iter().flatten() {
            w.push(written, id, set)?;
        }
        self.work.append(names[0], &w.runs)?;
        self.work.append(names[1], &w.index)
    }

    fn read_runs(&mut self, names: [&str; 2]) -> Result<Runs> {
        // An empty source has none.
        for n in names {
            self.work.append(n, &[])?;
        }
        self.work.close()?;
        Runs::open(&self.work.path(names[0]), &self.work.path(names[1]))
    }

    fn places(&self) -> Places {
        let outlines: Vec<&[Polygon]> = self.o.cuts.iter().map(|c| &c.outline[..]).collect();
        let last = self.o.cuts.iter().map(|c| c.last).collect();
        Places::new(&outlines, last, &self.sets)
    }

    fn nodes(&mut self) -> Result<Step> {
        let places = self.places();
        self.each(self.state.ways_at, Want::NODES, &mut |run, blocks| {
            let sets = &run.sets;
            let changes = blocks.par_iter().map(|b| {
                let (mut out, mut buf) = (Vec::<(i64, u32)>::new(), Vec::new());
                for n in &b.nodes {
                    let set = places.at(n.coord, sets, &mut buf);
                    if out.last().is_none_or(|l| l.1 != set) {
                        out.push((n.id, set));
                    }
                }
                out
            });
            let changes = changes.collect();
            run.write_runs(NODE_RUNS, changes)
        })?;
        Ok(Step::Ways)
    }

    /// Finds the ways of multipolygons; they are at the end of the source.
    fn read_members(&mut self) -> Result<()> {
        let (mut members, mut areas) = (Vec::new(), 0u32);
        let range = (self.state.relations_at, self.state.source_bytes);
        stream(self.o.planet, range, self.o.batch, None, &mut |b| {
            let found: Vec<Vec<Vec<i64>>> = decode(&b.blobs, Want::RELATIONS)?
                .par_iter()
                .map(|b| {
                    let areas = b
                        .relations
                        .iter()
                        .filter(|r| is_whole_area(b.relation_tags(r)));
                    areas
                        .map(|r| {
                            let m = b.members(r).iter();
                            m.filter(|m| m.kind == MemberKind::Way)
                                .map(|m| m.id)
                                .collect()
                        })
                        .collect()
                })
                .collect();
            for ways in found.into_iter().flatten() {
                members.extend(ways.into_iter().map(|w| (w, areas)));
                areas += 1;
            }
            Ok(())
        })?;
        members.par_sort_unstable();
        members.dedup();
        members.shrink_to_fit();
        (self.members, self.areas) = (members, areas as usize);
        Ok(())
    }

    fn ways(&mut self) -> Result<Step> {
        self.read_members()?;
        let node_runs = self.read_runs(NODE_RUNS)?;
        let aside = self.o.cuts.len();
        self.each(self.state.relations_at, Want::WAYS, &mut |run, blocks| {
            struct Found {
                changes: Vec<(i64, u32)>,
                chosen: Chosen,
                outside: Vec<(i64, u16)>,
            }
            let (sets, members) = (&run.sets, &run.members);
            let found: Vec<Found> = blocks
                .par_iter()
                .map(|b| {
                    let mut look = node_runs.lookup();
                    let mut known = Known::new(sets);
                    let mut f = Found {
                        changes: Vec::new(),
                        chosen: Vec::new(),
                        outside: Vec::new(),
                    };
                    let first = b.ways.first().map_or(0, |w| w.id);
                    let mut m = members.partition_point(|m| m.0 < first);
                    for (i, w) in b.ways.iter().enumerate() {
                        let set = way_set(b.way_refs(w), &mut look, sets);
                        note_outside(b.way_refs(w), set, &mut look, &mut known, &mut f.outside);
                        if f.changes.last().is_none_or(|l| l.1 != set) {
                            f.changes.push((w.id, set));
                        }
                        let regions = known.regions(set).iter();
                        f.chosen.extend(regions.map(|r| (*r, i as u32)));
                        while members.get(m).is_some_and(|x| x.0 < w.id) {
                            m += 1;
                        }
                        if members.get(m).is_some_and(|x| x.0 == w.id) {
                            f.chosen.push((aside as u16, i as u32));
                        }
                    }
                    f
                })
                .collect();
            let (mut changes, mut chosen) = (Vec::new(), Vec::new());
            for f in found {
                for (r, _) in f.chosen.iter().filter(|c| usize::from(c.0) != aside) {
                    run.state.counts[usize::from(*r)].ways += 1;
                }
                changes.push(f.changes);
                chosen.push(f.chosen);
                run.outside.extend(f.outside);
            }
            run.write_runs(WAY_RUNS, changes)?;
            let packed = pack(&blocks, &chosen, aside + 1, add_way)?;
            run.write(packed, |f| {
                if f == aside {
                    ASIDE.into()
                } else {
                    way_file(f)
                }
            })?;
            if run.outside.len() >= LIST {
                run.write_outside()?;
            }
            Ok(())
        })?;
        self.write_outside()?;
        Ok(Step::Areas)
    }

    fn write_outside(&mut self) -> Result<()> {
        if !self.outside.is_empty() {
            let bytes = write_list(&mut self.outside);
            self.work.append(&list_file(self.state.lists), &bytes)?;
            self.state.lists += 1;
        }
        Ok(())
    }

    /// Ways that are in a region only because their multipolygon is.
    fn whole_areas(&mut self) -> Result<Step> {
        if self.members.is_empty() {
            self.read_members()?;
        }
        let node_runs = self.read_runs(NODE_RUNS)?;
        let way_runs = self.read_runs(WAY_RUNS)?;
        let aside = Part::open(&self.work.path(ASIDE))?;
        let frames: Vec<_> = aside.frames().collect::<Result<_>>()?;
        let batches = || {
            frames.chunks(256).map(|l| -> Result<Vec<Block>> {
                l.par_iter()
                    .map(|(at, f)| {
                        let blob = &aside.bytes()[*at..][f.blob.clone()];
                        Ok(parse_blob(blob, Want::WAYS)?)
                    })
                    .collect()
            })
        };
        let members = std::mem::take(&mut self.members);
        let of_way = |id: i64| {
            let l = &members[members.partition_point(|m| m.0 < id)..];
            &l[..l.partition_point(|m| m.0 == id)]
        };
        let mut areas = vec![0u32; self.areas];
        let mut look = way_runs.lookup();
        let mut present = vec![false; members.len()];
        for blocks in batches() {
            for w in blocks?.iter().flat_map(|b| &b.ways) {
                let set = look.get(w.id);
                let first = members.partition_point(|m| m.0 < w.id);
                for (k, (_, area)) in of_way(w.id).iter().enumerate() {
                    present[first + k] = true;
                    let a = &mut areas[*area as usize];
                    *a = self.sets.union(*a, set);
                }
            }
        }
        for (_, (_, area)) in present.iter().zip(&members).filter(|(p, _)| !**p) {
            for r in &*self.sets.regions(areas[*area as usize]) {
                self.state.counts[usize::from(*r)].ways_missing += 1;
            }
        }
        for blocks in batches() {
            let blocks = blocks?;
            let sets = &self.sets;
            let found: Vec<(Chosen, Vec<(i64, u16)>)> = blocks
                .par_iter()
                .map(|b| {
                    let (mut nodes, mut ways) = (node_runs.lookup(), way_runs.lookup());
                    let mut known = Known::new(sets);
                    let (mut chosen, mut out) = (Vec::new(), Vec::new());
                    for (i, w) in b.ways.iter().enumerate() {
                        let has = ways.get(w.id);
                        let all = of_way(w.id)
                            .iter()
                            .fold(has, |s, m| sets.union(s, areas[m.1 as usize]));
                        if all == has {
                            continue;
                        }
                        let has = known.regions(has).to_vec();
                        let new: Vec<u16> = known
                            .regions(all)
                            .iter()
                            .copied()
                            .filter(|r| !has.contains(r))
                            .collect();
                        chosen.extend(new.iter().map(|r| (*r, i as u32)));
                        let new = sets.number(&new);
                        note_outside(b.way_refs(w), new, &mut nodes, &mut known, &mut out);
                    }
                    (chosen, out)
                })
                .collect();
            let mut chosen = Vec::new();
            for (c, o) in found {
                for (r, _) in &c {
                    let n = &mut self.state.counts[usize::from(*r)];
                    n.ways += 1;
                    n.ways_outside += 1;
                }
                chosen.push(c);
                self.outside.extend(o);
            }
            let packed = pack(&blocks, &chosen, self.o.cuts.len(), add_way)?;
            self.write(packed, late_file)?;
            if self.outside.len() >= LIST {
                self.write_outside()?;
            }
        }
        self.write_outside()?;
        self.discard(ASIDE);
        Ok(Step::Relations)
    }

    /// Deletes a file as soon as the state on the disk does without it.
    fn discard(&mut self, name: &str) {
        self.work.forget(name);
        self.trash.push(name.to_owned());
    }

    fn relations(&mut self) -> Result<Step> {
        let node_runs = self.read_runs(NODE_RUNS)?;
        let way_runs = self.read_runs(WAY_RUNS)?;
        // Sets by relation, and which relation is a member of which.
        let (mut ids, mut found) = (Vec::<i64>::new(), Vec::<u32>::new());
        let mut links: Vec<(i64, u32)> = Vec::new();
        let range = (self.state.relations_at, self.state.source_bytes);
        let mut sum = self.sum.take();
        stream(self.o.planet, range, self.o.batch, sum.as_mut(), &mut |b| {
            let sets = &self.sets;
            let part: Vec<Vec<(i64, u32, Vec<i64>)>> = decode(&b.blobs, Want::RELATIONS)?
                .par_iter()
                .map(|b| {
                    let (mut nodes, mut ways) = (node_runs.lookup(), way_runs.lookup());
                    let one = |r: &pbf::Relation| {
                        let (mut set, mut inner) = (0, Vec::new());
                        for m in b.members(r) {
                            let s = match m.kind {
                                MemberKind::Node => nodes.get(m.id),
                                MemberKind::Way => ways.get(m.id),
                                MemberKind::Relation => {
                                    inner.push(m.id);
                                    0
                                }
                            };
                            set = sets.union(set, s);
                        }
                        (r.id, set, inner)
                    };
                    b.relations.iter().map(one).collect()
                })
                .collect();
            for (id, set, inner) in part.into_iter().flatten() {
                ensure!(
                    ids.last().is_none_or(|l| *l < id),
                    "the source file is not sorted by id (relation {id})"
                );
                links.extend(inner.into_iter().map(|m| (m, ids.len() as u32)));
                ids.push(id);
                found.push(set);
            }
            Ok(())
        })?;
        self.sum = sum;
        // A relation of relations is where its members are.
        let links: Vec<(u32, u32)> = links
            .iter()
            .filter_map(|(m, r)| Some((ids.binary_search(m).ok()? as u32, *r)))
            .collect();
        loop {
            let mut changed = false;
            for (member, r) in &links {
                let old = found[*r as usize];
                let new = self.sets.union(old, found[*member as usize]);
                if new != old {
                    found[*r as usize] = new;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        let mut n = 0;
        stream(self.o.planet, range, self.o.batch, None, &mut |b| {
            let blocks = decode(&b.blobs, Want::RELATIONS)?;
            let mut chosen = Vec::new();
            for b in &blocks {
                let mut c = Vec::new();
                for i in 0..b.relations.len() {
                    for r in &*self.sets.regions(found[n]) {
                        c.push((*r, i as u32));
                        self.state.counts[usize::from(*r)].relations += 1;
                    }
                    n += 1;
                }
                chosen.push(c);
            }
            let packed = pack(&blocks, &chosen, self.o.cuts.len(), add_relation)?;
            self.write(packed, relation_file)
        })?;
        for name in NODE_RUNS.iter().chain(&WAY_RUNS) {
            self.discard(name);
        }
        Ok(Step::Checksum)
    }

    fn checksum(&mut self) -> Result<Step> {
        if let Some(want) = self.o.md5 {
            let sum = match self.sum.take() {
                Some(s) => s,
                None => {
                    // The work was interrupted: read everything once more.
                    let mut s = Md5::new();
                    let mut file = File::open(self.o.planet)?;
                    let mut buf = vec![0; 8 << 20];
                    loop {
                        match file.read(&mut buf)? {
                            0 => break s,
                            n => s.update(&buf[..n]),
                        }
                    }
                }
            };
            let have: String = sum.finalize().iter().map(|b| format!("{b:02x}")).collect();
            let fine = have.eq_ignore_ascii_case(want);
            self.state.checked = Some(fine);
            ensure!(
                fine,
                "{} is damaged: its MD5 is {have}, not {want}",
                self.o.planet.display()
            );
        }
        Ok(Step::Extracts)
    }

    fn extracts(&mut self, header: &Header) -> Result<Step> {
        let names: Vec<String> = self
            .o
            .cuts
            .iter()
            .map(|c| format!("{}{PART}", extract_name(self.o, &c.name)))
            .collect();
        for n in &names {
            if self.out.len(n) == 0 {
                self.out.append(n, &pbf::header(header)?)?;
            }
        }
        self.work.close()?;
        let files: Vec<Part> = (0..self.state.lists)
            .map(|n| Part::open(&self.work.path(&list_file(n))))
            .collect::<Result<_>>()?;
        let mut lists = Lists::new(&files)?;
        let places = self.places();
        let mut first = true;
        self.each(self.state.ways_at, Want::NODES, &mut |run, blocks| {
            if std::mem::take(&mut first)
                && run.state.position > 0
                && let Some(n) = blocks.iter().find_map(|b| b.nodes.first())
            {
                // Those were done before the break. They may be most of the
                // planet's, so they are not collected.
                lists.each_up_to(n.id - 1, |_, _| {})?;
            }
            let mut needed = Vec::with_capacity(blocks.len());
            for b in &blocks {
                needed.push(match b.nodes.last() {
                    Some(n) => lists.up_to(n.id)?,
                    None => Vec::new(),
                });
            }
            let sets = &run.sets;
            let found: Vec<(Chosen, Chosen, Vec<u16>)> = blocks
                .par_iter()
                .zip(&needed)
                .map(|(b, needed)| {
                    let (mut known, mut buf) = (Known::new(sets), Vec::new());
                    let (mut chosen, mut more, mut missing) = (Vec::new(), Vec::new(), Vec::new());
                    let mut k = 0;
                    for (i, n) in b.nodes.iter().enumerate() {
                        let regions = known.regions(places.at(n.coord, sets, &mut buf));
                        chosen.extend(regions.iter().map(|r| (*r, i as u32)));
                        while let Some(&(id, r)) = needed.get(k).filter(|x| x.0 <= n.id) {
                            if id < n.id {
                                missing.push(r);
                            } else if !regions.contains(&r) {
                                chosen.push((r, i as u32));
                                more.push((r, i as u32));
                            }
                            k += 1;
                        }
                    }
                    (chosen, more, missing)
                })
                .collect();
            let counts = &mut run.state.counts;
            let mut chosen = Vec::with_capacity(found.len());
            for (c, more, missing) in found {
                c.iter().for_each(|x| counts[usize::from(x.0)].nodes += 1);
                more.iter()
                    .for_each(|x| counts[usize::from(x.0)].nodes_outside += 1);
                missing
                    .iter()
                    .for_each(|r| counts[usize::from(*r)].nodes_missing += 1);
                chosen.push(c);
            }
            for (file, bytes) in pack(&blocks, &chosen, names.len(), add_node)? {
                run.out.append(&names[file], &bytes)?;
            }
            Ok(())
        })?;
        let counts = &mut self.state.counts;
        lists.each_up_to(i64::MAX, |_, r| counts[usize::from(r)].nodes_missing += 1)?;
        self.out.close()?;
        for n in 0..self.state.lists {
            self.discard(&list_file(n));
        }
        Ok(Step::Join)
    }

    fn join(&mut self) -> Result<Step> {
        for (n, cut) in self.o.cuts.iter().enumerate() {
            if self.state.ready.contains(&cut.name) {
                continue;
            }
            let part = format!("{}{PART}", extract_name(self.o, &cut.name));
            let ways = Part::open(&self.work.path(&way_file(n)))?;
            let late = Part::open(&self.work.path(&late_file(n)))?;
            merge(&ways, &late, &mut |b| self.out.append(&part, b))?;
            let relations = Part::open(&self.work.path(&relation_file(n)))?;
            self.out.append(&part, relations.bytes())?;
            self.out.close()?;
            self.state.counts[n].bytes = self.out.len(&part);
            drop((ways, late, relations));
            // From here on it counts as complete, whatever its name.
            self.out.forget(&part);
            self.state.ready.push(cut.name.clone());
            for name in [way_file(n), late_file(n), relation_file(n)] {
                self.discard(&name);
            }
            self.save()?;
            finish_name(self.o, &cut.name)?;
        }
        Ok(Step::Done)
    }
}

/// Regions of the nodes of a way.
fn way_set(refs: &[i64], look: &mut Lookup, sets: &Sets) -> u32 {
    let (mut set, mut last) = (0, 0);
    for &r in refs {
        let s = look.get(r);
        if s != last {
            set = sets.union(set, s);
            last = s;
        }
    }
    set
}

/// Notes which regions of `set` need nodes that they do not have.
fn note_outside(
    refs: &[i64],
    set: u32,
    look: &mut Lookup,
    known: &mut Known,
    out: &mut Vec<(i64, u16)>,
) {
    if set == 0 {
        return;
    }
    let regions = known.sets.regions(set);
    for &r in refs {
        let s = look.get(r);
        if s != set {
            let has = known.regions(s);
            out.extend(regions.iter().filter(|x| !has.contains(x)).map(|x| (r, *x)));
        }
    }
}

/// Ways one after the other.
struct Later<'a, F> {
    bytes: &'a [u8],
    frames: F,
    block: Block,
    next: usize,
}

impl<F: Iterator<Item = Result<(usize, Frame)>>> Later<'_, F> {
    /// Id of the next way.
    fn peek(&mut self) -> Result<Option<i64>> {
        loop {
            if let Some(w) = self.block.ways.get(self.next) {
                return Ok(Some(w.id));
            }
            let Some(f) = self.frames.next() else {
                return Ok(None);
            };
            let (at, f) = f?;
            self.block = parse_blob(&self.bytes[at..][f.blob], Want::WAYS)?;
            self.next = 0;
        }
    }

    fn put(&mut self, w: &mut BlockWriter) {
        add_way(w, &self.block, self.next);
        self.next += 1;
    }
}

/// Writes a block that is full, or that nothing more goes into.
fn full(w: &mut BlockWriter, end: bool, out: &mut dyn FnMut(&[u8]) -> Result<()>) -> Result<()> {
    if w.is_full() || end && !w.is_empty() {
        out(&std::mem::take(w).finish()?)?;
    }
    Ok(())
}

/// Puts ways that came later in their places; most blobs stay as they are.
fn merge(ways: &Part, late: &Part, out: &mut dyn FnMut(&[u8]) -> Result<()>) -> Result<()> {
    let mut later = Later {
        bytes: late.bytes(),
        frames: late.frames(),
        block: Block::default(),
        next: 0,
    };
    let mut w = BlockWriter::default();
    for f in ways.frames() {
        let (at, f) = f?;
        let raw = &ways.bytes()[at..][..f.blob.end];
        let (_, last) = f.ids.context("a file in between is damaged")?;
        if later.peek()?.is_none_or(|id| id > last) {
            full(&mut w, true, out)?;
            out(raw)?;
            continue;
        }
        let b = parse_blob(&raw[f.blob], Want::WAYS)?;
        for (i, way) in b.ways.iter().enumerate() {
            while later.peek()?.is_some_and(|id| id < way.id) {
                later.put(&mut w);
                full(&mut w, false, out)?;
            }
            add_way(&mut w, &b, i);
            full(&mut w, false, out)?;
        }
    }
    while later.peek()?.is_some() {
        later.put(&mut w);
        full(&mut w, false, out)?;
    }
    full(&mut w, true, out)
}
