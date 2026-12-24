//! `jmaps world`: makes the countries of the world one after another.
//!
//! `split` cuts the planet file of OpenStreetMap into extracts, `run` builds
//! them. Nothing here downloads: the planet is one file that anybody can get.
//! A country is built and checked before the copy of its extract is deleted.
//! What was done stands in a journal, so a run can stop at any moment and the
//! next one goes on. One country that fails does not stop the others; a disk
//! or a memory that gets short does.

use crate::data::region_dir;
use anyhow::{Context, Result, bail, ensure};
use geobuild::manifest;
use geosource::fetch;
use geosource::registry::{self, Region};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

#[derive(clap::Subcommand)]
pub enum World {
    /// Cut a planet file into the extracts of all regions. After a break the
    /// same command goes on.
    Split(crate::split::Split),
    /// Show what a run would do, from small countries to large ones.
    Plan(Choice),
    /// Build and check the countries that are not here yet.
    Run(Run),
    /// Show what is done, what failed and what it took.
    Status,
}

#[derive(clap::Args)]
pub struct Choice {
    /// Only these regions.
    #[arg(long, value_delimiter = ',')]
    pub only: Vec<String>,
    /// Only regions of these continents, named as in the addresses of
    /// Geofabrik: `asia`, `europe`…
    #[arg(long, value_delimiter = ',')]
    pub continent: Vec<String>,
    #[arg(long, value_delimiter = ',')]
    pub skip: Vec<String>,
    /// Only regions with an extract of up to this many megabytes.
    #[arg(long, value_name = "MB")]
    pub up_to_mb: Option<u64>,
    /// Sources of one batch, megabytes. A batch is a place to stop and look.
    #[arg(long, value_name = "MB", default_value_t = 5000)]
    pub batch_mb: u64,
    /// At most this many batches in one run.
    #[arg(long)]
    pub batches: Option<usize>,
    /// Begin with the large countries: while the disk is empty there is room
    /// for their temporary files.
    #[arg(long)]
    pub large_first: bool,
    /// Leave out the routes; `jmaps build <region> --only routing` adds them
    /// later from the same extract.
    #[arg(long)]
    pub without_routes: bool,
    /// Extracts, as `jmaps world split` makes them: names with the date,
    /// `malta-261214.osm.pbf`. A file `….md5` next to one is checked.
    #[arg(long, value_name = "DIR")]
    pub from: Option<PathBuf>,
    /// Keep the finished datasets here, on another disk; the data directory
    /// gets links to them.
    #[arg(long, value_name = "DIR")]
    pub store: Option<PathBuf>,
    /// Memory for one build. A build that needs more is stopped, and routes
    /// are left out where they would.
    #[arg(long, value_name = "SIZE", value_parser = size, default_value = "5GB")]
    pub memory: u64,
    /// Keep so much free on the disk of a directory, as `/mnt/w:40GB`. Give
    /// the disk that really holds the data: on WSL that is a disk of Windows,
    /// and `df` inside shows space that is not there.
    #[arg(long, value_name = "DIR:SIZE", value_parser = reserve)]
    pub reserve: Vec<Reserve>,
}

#[derive(clap::Args)]
pub struct Run {
    #[command(flatten)]
    pub choice: Choice,
    /// Build again what is here from an older extract.
    #[arg(long)]
    pub update: bool,
    /// Do not delete the copies of the extracts in the data directory.
    #[arg(long)]
    pub keep_sources: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reserve {
    pub dir: PathBuf,
    pub bytes: u64,
}

pub fn size(text: &str) -> Result<u64, String> {
    let digits = text.trim_end_matches(|c: char| !c.is_ascii_digit());
    let unit = match &text[digits.len()..] {
        "GB" | "G" => 1_000_000_000,
        "MB" | "M" => 1_000_000,
        _ => return Err("a size is like 40GB or 500MB".into()),
    };
    let n: u64 = digits.parse().map_err(|_| "not a number".to_owned())?;
    n.checked_mul(unit).ok_or_else(|| "too large".into())
}

pub fn reserve(text: &str) -> Result<Reserve, String> {
    let (dir, bytes) = text.rsplit_once(':').ok_or("expected DIR:SIZE")?;
    Ok(Reserve {
        dir: dir.into(),
        bytes: size(bytes)?,
    })
}

#[cfg(unix)]
pub fn free(dir: &Path) -> Result<u64> {
    let s = rustix::fs::statvfs(dir).with_context(|| format!("disk of {}", dir.display()))?;
    Ok(s.f_bavail.saturating_mul(s.f_frsize))
}

#[cfg(not(unix))]
pub fn free(_: &Path) -> Result<u64> {
    bail!("free space is only known on Linux and macOS")
}

// ---------------------------------------------------------------- journal --

/// One line of `world/journal.jsonl`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Entry {
    /// UTC, RFC 3339.
    time: String,
    region: String,
    version: String,
    ok: bool,
    /// Why it failed, or what it is without.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    error: String,
    source_bytes: u64,
    /// Size of each file of the dataset.
    #[serde(default)]
    files: BTreeMap<String, u64>,
    /// Time to bring the extract here.
    download_seconds: f64,
    build_seconds: f64,
    verify_seconds: f64,
    /// Largest memory of the build without the page cache, bytes.
    memory: u64,
    /// Free space after it, by directory of `--reserve`.
    #[serde(default)]
    free: BTreeMap<String, u64>,
}

fn journal_path(data: &Path) -> PathBuf {
    data.join("world/journal.jsonl")
}

fn journal(data: &Path) -> Result<Vec<Entry>> {
    let text = match std::fs::read_to_string(journal_path(data)) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    // The last line may have been cut by a power failure.
    let entries = text.lines().filter_map(|l| serde_json::from_str(l).ok());
    Ok(entries.collect())
}

fn note(data: &Path, e: &Entry) -> Result<()> {
    // Begins with a line feed too, in case the last line was cut short.
    let line = format!("\n{}\n", serde_json::to_string(e)?);
    let mut f = File::options()
        .create(true)
        .append(true)
        .open(journal_path(data))?;
    f.write_all(line.as_bytes())?;
    f.sync_all()?;
    Ok(())
}

// --------------------------------------------------------------- estimate --

/// Size of the parts of a dataset for a byte of its extract.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Rates {
    /// `features.jgf`, `tiles.jgf` and `search.jgf`.
    map: f64,
    routes: f64,
    /// Space needed for a while during the build, besides the results.
    temporary: f64,
}

/// Measured on Kazakhstan, see `docs/DATASETS.md`.
const MEASURED: Rates = Rates {
    map: 1.65,
    routes: 2.31,
    temporary: 1.5,
};

/// Extracts cut here have no authors, versions and times, so they are smaller
/// than those of Geofabrik, whose sizes the list of regions has.
const OWN: f64 = 0.8;
/// Memory for the routes for a byte of the extract, see `docs/ROUTING.md`.
const ROUTES_MEMORY: f64 = 1.7 / OWN;

/// Once enough is built here, its sizes say more than ours.
fn rates(entries: &[Entry]) -> Rates {
    let done = |e: &&Entry| e.ok && e.source_bytes > 0;
    let share = |of: &dyn Fn(&str) -> bool, default: f64| {
        let with = entries
            .iter()
            .filter(done)
            .filter(|e| e.files.keys().any(|k| of(k)));
        let (mut from, mut to) = (0, 0);
        for e in with {
            from += e.source_bytes;
            to += e.files.iter().filter(|f| of(f.0)).map(|f| f.1).sum::<u64>();
        }
        if from < 200_000_000 {
            default
        } else {
            to as f64 / from as f64
        }
    };
    Rates {
        map: share(&|f| f != "graph.jgf" && f != "terrain.jgf", MEASURED.map),
        routes: share(&|f| f == "graph.jgf", MEASURED.routes),
        ..MEASURED
    }
}

impl Rates {
    /// Do the routes of a country fit in this memory?
    fn routes_fit(source: u64, o: &Choice) -> bool {
        !o.without_routes && source as f64 * ROUTES_MEMORY <= o.memory as f64
    }

    fn result(&self, source: u64, routes: bool) -> u64 {
        let k = self.map + if routes { self.routes } else { 0.0 };
        (source as f64 * k) as u64
    }

    /// Space needed at the worst moment of a build.
    fn peak(&self, source: u64, routes: bool) -> u64 {
        source + self.result(source, routes) + (source as f64 * self.temporary) as u64
    }
}

/// Size of the extract: of the file if it is there, else from the list.
fn source_bytes(r: &Region, o: &Choice) -> u64 {
    let file = o.from.as_deref().and_then(|d| extract_in(d, r).ok());
    let bytes = file.and_then(|f| Some(f.0.metadata().ok()?.len()));
    bytes.unwrap_or((f64::from(r.kilobytes) * 1000.0 * OWN) as u64)
}

fn choose(o: &Choice) -> Result<Vec<&'static Region>> {
    for id in o.only.iter().chain(&o.skip) {
        ensure!(
            registry::COUNTRIES.iter().any(|r| r.id == id),
            "{id:?} is not a part of the world map; see `jmaps world plan`"
        );
    }
    for c in &o.continent {
        let known = |r: &Region| r.continent == c;
        ensure!(registry::COUNTRIES.iter().any(known), "no continent {c:?}");
    }
    let has = |l: &[String], v: &str| l.iter().any(|x| x == v);
    let mut list: Vec<&Region> = registry::COUNTRIES
        .iter()
        .filter(|r| o.only.is_empty() || has(&o.only, r.id))
        .filter(|r| o.continent.is_empty() || has(&o.continent, r.continent))
        .filter(|r| !has(&o.skip, r.id))
        .filter(|r| {
            o.up_to_mb
                .is_none_or(|m| source_bytes(r, o) <= m * 1_000_000)
        })
        .collect();
    list.sort_by_cached_key(|r| (source_bytes(r, o), r.id));
    if o.large_first {
        list.reverse();
    }
    Ok(list)
}

/// Neighbours in size go together until a batch is full.
fn batches(list: &[&'static Region], o: &Choice) -> Vec<Vec<&'static Region>> {
    let limit = o.batch_mb * 1_000_000;
    let mut out: Vec<Vec<&Region>> = Vec::new();
    let mut bytes = 0;
    for r in list {
        let source = source_bytes(r, o);
        if out.is_empty() || bytes + source > limit {
            out.push(Vec::new());
            bytes = 0;
        }
        bytes += source;
        out.last_mut().expect("just added").push(r);
    }
    out
}

/// The finished version of a region that is a part of the world map.
fn done(data: &Path, region: &str) -> Option<String> {
    let dir = region_dir(data, region).ok()?;
    let version = std::fs::read_to_string(dir.join("current")).ok()?;
    let m = manifest::read(&dir.join(version.trim())).ok()?;
    m.files
        .contains_key(geobuild::territory::FILE)
        .then_some(m.version)
}

pub fn gb(bytes: u64) -> f64 {
    bytes as f64 / 1e9
}

pub fn run(data: &Path, command: World) -> Result<()> {
    match command {
        World::Split(o) => crate::split::run(data, &o),
        World::Plan(o) => plan(data, &o),
        World::Status => status(data),
        World::Run(o) => go(data, &o),
    }
}

fn plan(data: &Path, o: &Choice) -> Result<()> {
    let list = choose(o)?;
    let left: Vec<_> = list
        .iter()
        .copied()
        .filter(|r| done(data, r.id).is_none())
        .collect();
    let rates = rates(&journal(data)?);
    println!(
        "{} regions, {} of them are here",
        list.len(),
        list.len() - left.len()
    );
    println!(
        "{:>5} {:28} {:>10} {:>10} {:>12} {:>10}",
        "batch", "region", "source MB", "map MB", "routes MB", "sum GB"
    );
    let mut sum = 0;
    let all = batches(&left, o);
    let taken = o.batches.unwrap_or(all.len()).min(all.len());
    // Results of the countries before, and all that one country needs. With
    // `--store` results leave the disk where they are made.
    let (mut before, mut peak, mut sources) = (0, 0, 0);
    for (n, batch) in all.iter().take(taken).enumerate() {
        for r in batch {
            let source = source_bytes(r, o);
            let routes = Rates::routes_fit(source, o);
            let result = rates.result(source, routes);
            sum += result;
            sources += source;
            peak = peak.max(before + rates.peak(source, routes));
            if o.store.is_none() {
                before += result;
            }
            println!(
                "{:>5} {:28} {:>10.1} {:>10.1} {:>12} {:>10.2}",
                n + 1,
                r.id,
                source as f64 / 1e6,
                rates.result(source, false) as f64 / 1e6,
                if routes {
                    format!("{:.1}", source as f64 * rates.routes / 1e6)
                } else {
                    "-".into()
                },
                gb(sum)
            );
        }
    }
    println!(
        "extracts {:.1} GB; the results take {:.1} GB, the data directory at most {:.1} GB at once",
        gb(sources),
        gb(sum),
        gb(peak)
    );
    println!(
        "estimated with {:.2} bytes of map and {:.2} of routes for a byte of an extract",
        rates.map, rates.routes
    );
    let say = |dir: &Path, keep: u64, need: u64| -> Result<()> {
        let free = free(dir)?;
        let usable = free.saturating_sub(keep);
        println!(
            "{}: {:.1} GB free, {:.1} GB of them to keep: {}",
            dir.display(),
            gb(free),
            gb(keep),
            if usable >= need {
                "enough".to_owned()
            } else {
                format!("{:.1} GB are missing", gb(need - usable))
            }
        );
        Ok(())
    };
    for r in &o.reserve {
        say(&r.dir, r.bytes, peak)?;
    }
    if let Some(d) = &o.store {
        say(d, SPARE, sum)?;
    }
    Ok(())
}

fn status(data: &Path) -> Result<()> {
    crate::split::status(data);
    let entries = journal(data)?;
    let mut last: BTreeMap<&str, &Entry> = BTreeMap::new();
    for e in &entries {
        last.insert(&e.region, e);
    }
    println!(
        "{:28} {:8} {:>9} {:>9} {:>6} {:>8} {:>8} {:>7} {:>10}",
        "region",
        "version",
        "source MB",
        "result MB",
        "ratio",
        "load s",
        "build s",
        "check s",
        "memory MB"
    );
    let mut failed = 0;
    for e in last.values() {
        if e.ok && !e.error.is_empty() {
            println!("{:28} {:8} {}", e.region, e.version, e.error);
        }
        if !e.ok {
            failed += 1;
            println!("{:28} {:8} failed: {}", e.region, e.version, e.error);
            continue;
        }
        let result: u64 = e.files.values().sum();
        println!(
            "{:28} {:8} {:>9.1} {:>9.1} {:>6.2} {:>8.0} {:>8.0} {:>7.0} {:>10.0}",
            e.region,
            e.version,
            e.source_bytes as f64 / 1e6,
            result as f64 / 1e6,
            result as f64 / e.source_bytes.max(1) as f64,
            e.download_seconds,
            e.build_seconds,
            e.verify_seconds,
            e.memory as f64 / 1e6
        );
    }
    let here = registry::COUNTRIES
        .iter()
        .filter(|r| done(data, r.id).is_some());
    println!(
        "{} of {} regions are here, {failed} failed",
        here.count(),
        registry::COUNTRIES.len()
    );
    Ok(())
}

// -------------------------------------------------------------------- run --

/// Why a country could not be made: one is not a reason to stop, the other is.
enum Stop {
    Region(anyhow::Error),
    All(anyhow::Error),
}

impl<E: Into<anyhow::Error>> From<E> for Stop {
    fn from(e: E) -> Self {
        Self::Region(e.into())
    }
}

fn go(data: &Path, o: &Run) -> Result<()> {
    std::fs::create_dir_all(data.join("world"))?;
    let lock = File::create(data.join("world/lock"))?;
    if lock.try_lock().is_err() {
        bail!("another `jmaps world run` works in {}", data.display());
    }
    let list = choose(&o.choice)?;
    let left: Vec<_> = list
        .into_iter()
        .filter(|r| o.update || done(data, r.id).is_none())
        .collect();
    let batches = batches(&left, &o.choice);
    let earth = fetch::plan_natural_earth();
    ensure!(
        fetch::downloaded(data, earth.source, &earth.region).is_some(),
        "the overview of the world is missing: run `jmaps fetch kazakhstan`"
    );
    let taken = o.choice.batches.unwrap_or(batches.len()).min(batches.len());
    let (mut fine, mut failed) = (0, Vec::new());
    for (n, batch) in batches.iter().take(taken).enumerate() {
        println!("batch {} of {taken}: {} regions", n + 1, batch.len());
        for region in batch {
            let mut e = Entry {
                region: region.id.into(),
                ..Entry::default()
            };
            let result = country(data, o, region, &mut e);
            e.time = manifest::now();
            for r in &o.choice.reserve {
                e.free.insert(r.dir.display().to_string(), free(&r.dir)?);
            }
            match result {
                Ok(true) => {
                    e.ok = true;
                    note(data, &e)?;
                    fine += 1;
                    println!(
                        "{} {}: {:.1} MB in {:.0} s, {:.0} MB of memory",
                        e.region,
                        e.version,
                        e.files.values().sum::<u64>() as f64 / 1e6,
                        e.build_seconds,
                        e.memory as f64 / 1e6
                    );
                    if !e.error.is_empty() {
                        println!("  {}", e.error);
                    }
                }
                Ok(false) => println!("{} {} is here already", e.region, e.version),
                Err(Stop::Region(why)) => {
                    e.error = format!("{why:#}");
                    eprintln!("{} failed: {}", e.region, e.error);
                    note(data, &e)?;
                    failed.push(region.id);
                }
                Err(Stop::All(why)) => {
                    return Err(why.context(format!("stopped at {}", region.id)));
                }
            }
        }
    }
    println!("{fine} built, {} failed", failed.len());
    ensure!(failed.is_empty(), "failed: {}", failed.join(", "));
    Ok(())
}

/// What is never filled of the disks with data.
const SPARE: u64 = 5_000_000_000;

/// Is there room for `need` more bytes everywhere?
fn room(data: &Path, o: &Run, need: u64) -> Result<(), Stop> {
    let own = Reserve {
        dir: data.into(),
        bytes: SPARE,
    };
    for r in o.choice.reserve.iter().chain([&own]) {
        let free = free(&r.dir).map_err(Stop::All)?;
        if free < r.bytes.saturating_add(need) {
            return Err(Stop::All(anyhow::anyhow!(
                "{:.1} GB are free on the disk of {}, {:.1} GB have to stay free and {:.1} GB are needed",
                gb(free),
                r.dir.display(),
                gb(r.bytes),
                gb(need)
            )));
        }
    }
    Ok(())
}

/// Makes one country; `false` if its newest version is here already.
fn country(data: &Path, o: &Run, region: &'static Region, e: &mut Entry) -> Result<bool, Stop> {
    let rates = rates(&journal(data)?);
    let started = Instant::now();
    let from = o.choice.from.as_deref();
    let from = from.context("name the directory of the extracts with --from")?;
    let (file, version) = extract_in(from, region)?;
    e.version = version;
    e.source_bytes = file.metadata()?.len();
    if done(data, region.id).as_ref() == Some(&e.version) {
        return Ok(false);
    }
    let routes = Rates::routes_fit(e.source_bytes, &o.choice);
    room(data, o, rates.peak(e.source_bytes, routes))?;
    if let Some(store) = &o.choice.store {
        std::fs::create_dir_all(store)?;
        let (free, need) = (free(store)?, rates.result(e.source_bytes, routes));
        if free < need + SPARE {
            return Err(Stop::All(anyhow::anyhow!(
                "{:.1} GB are free on the disk of {}, {:.1} GB are needed",
                gb(free),
                store.display(),
                gb(need + SPARE)
            )));
        }
    }
    check_md5(&file)?;
    let osm = &registry::OSM;
    fetch::import(data, osm, region.id, &e.version, osm.license, &[file])?;
    e.download_seconds = started.elapsed().as_secs_f64();

    let old = done(data, region.id);
    let dir = region_dir(data, region.id)?.join(&e.version);
    if dir.exists() && manifest::read(&dir).is_err() {
        // Left by a build that was interrupted.
        std::fs::remove_dir_all(&dir)?;
    }
    let started = Instant::now();
    let build = |more: [&str; 2]| {
        let mut all = vec!["build", region.id, "--version", &e.version, "--world"];
        // It becomes the current one when it has passed the check.
        all.push("--no-activate");
        all.extend(more);
        all.into_iter().map(str::to_owned).collect::<Vec<_>>()
    };
    let (map, graph) = (
        build(["--skip", "terrain,routing"]),
        build(["--only", "routing"]),
    );
    let result = child(data, o, &map, &mut e.memory);
    if result.is_err() && manifest::read(&dir).is_err() {
        std::fs::remove_dir_all(&dir).ok();
    }
    result?;
    // A map without routes is better than none.
    if !routes {
        e.error = "without routes".into();
    } else if let Err(why) = child(data, o, &graph, &mut e.memory) {
        match why {
            Stop::Region(why) => e.error = format!("without routes: {why:#}"),
            all @ Stop::All(_) => return Err(all),
        }
    }
    e.build_seconds = started.elapsed().as_secs_f64();
    let started = Instant::now();
    let check = ["verify", region.id, "--version", &e.version].map(str::to_owned);
    child(data, o, &check, &mut 0)?;
    if let Some(store) = &o.choice.store {
        settle(&dir, store, region.id, &e.version)?;
    }
    e.verify_seconds = started.elapsed().as_secs_f64();
    let m = manifest::read(&dir)?;
    e.files = m.files.iter().map(|(k, f)| (k.clone(), f.bytes)).collect();
    manifest::set_current(&region_dir(data, region.id)?, &e.version)?;

    // Only now that the new version is good.
    let cache = data.join("cache/osm").join(region.id);
    if cache.exists() {
        std::fs::remove_dir_all(cache)?;
    }
    if !o.keep_sources {
        std::fs::remove_dir_all(data.join("sources/osm").join(region.id))?;
    }
    if let Some(old) = old.filter(|v| *v != e.version) {
        remove_version(&region_dir(data, region.id)?.join(old))?;
    }
    Ok(true)
}

/// Moves a finished version to another disk and leaves a link in its place.
fn settle(dir: &Path, store: &Path, region: &str, version: &str) -> Result<()> {
    if dir.symlink_metadata()?.is_symlink() {
        return Ok(());
    }
    let store = store
        .canonicalize()
        .with_context(|| store.display().to_string())?;
    let home = store.join("datasets").join(region);
    let (part, to) = (home.join(format!(".{version}.part")), home.join(version));
    for old in [&part, &to] {
        if old.exists() {
            std::fs::remove_dir_all(old)?;
        }
    }
    std::fs::create_dir_all(&part)?;
    for f in std::fs::read_dir(dir)? {
        let f = f?;
        let mut from = File::open(f.path())?;
        let mut to = File::create_new(part.join(f.file_name()))?;
        // In large pieces: such disks are slow with small ones.
        let mut buf = vec![0; 8 << 20];
        loop {
            match std::io::Read::read(&mut from, &mut buf)? {
                0 => break,
                n => to.write_all(&buf[..n])?,
            }
        }
        to.sync_all()?;
    }
    manifest::verify(&part).context("the copy in the store")?;
    std::fs::rename(&part, &to)?;
    std::fs::remove_dir_all(dir)?;
    link(&to, dir)
}

#[cfg(unix)]
fn link(to: &Path, at: &Path) -> Result<()> {
    Ok(std::os::unix::fs::symlink(to, at)?)
}

#[cfg(not(unix))]
fn link(_: &Path, _: &Path) -> Result<()> {
    bail!("--store works on Linux and macOS")
}

/// Deletes a version, also one that [`settle`] has moved.
fn remove_version(dir: &Path) -> Result<()> {
    if dir.symlink_metadata()?.is_symlink() {
        let far = std::fs::read_link(dir)?;
        std::fs::remove_file(dir)?;
        std::fs::remove_dir_all(far)?;
    } else {
        std::fs::remove_dir_all(dir)?;
    }
    Ok(())
}

/// Runs this program again, so that a build that dies or grows too large does
/// not take the run with it.
fn child(data: &Path, o: &Run, args: &[String], memory: &mut u64) -> Result<(), Stop> {
    let log = data.join("world/last.log");
    let out = File::create(&log)?;
    let mut c = Command::new(std::env::current_exe()?)
        .arg("--data")
        .arg(data)
        .args(args)
        .stdin(Stdio::null())
        .stdout(out.try_clone()?)
        .stderr(out)
        .spawn()?;
    let status = loop {
        if let Some(s) = c.try_wait()? {
            break s;
        }
        *memory = (*memory).max(resident(&c));
        let over = *memory > o.choice.memory;
        // Another program may be filling the disk as well.
        let full = room(data, o, 0);
        if over || full.is_err() {
            c.kill()?;
            c.wait()?;
            full?;
            return Err(Stop::Region(anyhow::anyhow!(
                "{} needed more than {:.1} GB of memory",
                args[0],
                gb(o.choice.memory)
            )));
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    if !status.success() {
        let text = std::fs::read_to_string(&log).unwrap_or_default();
        let mut tail: Vec<&str> = text.lines().rev().take(8).collect();
        tail.reverse();
        return Err(Stop::Region(anyhow::anyhow!(
            "{} ended with {status}: {}",
            args[0],
            tail.join(" | ")
        )));
    }
    Ok(())
}

/// Memory of a process that the system cannot take back: without the pages of
/// mapped files.
fn resident(c: &Child) -> u64 {
    let text = std::fs::read_to_string(format!("/proc/{}/status", c.id())).unwrap_or_default();
    let line = text.lines().find(|l| l.starts_with("RssAnon:"));
    let kb = line.and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok());
    kb.unwrap_or(0) * 1024
}

/// The newest extract of a region among files somebody brought.
fn extract_in(dir: &Path, region: &Region) -> Result<(PathBuf, String)> {
    let mut found = Vec::new();
    for e in std::fs::read_dir(dir).with_context(|| format!("{}", dir.display()))? {
        let e = e?;
        let name = e.file_name();
        let version = name
            .to_str()
            .and_then(|n| n.strip_prefix(region.file_stem()))
            .and_then(|n| n.strip_prefix('-')?.strip_suffix(".osm.pbf"))
            .filter(|v| v.len() == 6 && v.bytes().all(|b| b.is_ascii_digit()));
        if let Some(v) = version {
            found.push((v.to_owned(), e.path()));
        }
    }
    let (version, file) = found.into_iter().max().with_context(|| {
        let stem = region.file_stem();
        format!("no {stem}-<YYMMDD>.osm.pbf in {}", dir.display())
    })?;
    Ok((file, version))
}

fn check_md5(file: &Path) -> Result<()> {
    let mut name = file.as_os_str().to_owned();
    name.push(".md5");
    let Ok(text) = std::fs::read_to_string(&name) else {
        return Ok(());
    };
    let want = text.split_whitespace().next().unwrap_or_default();
    let have = fetch::md5_of(file)?;
    ensure!(
        want.eq_ignore_ascii_case(&have),
        "{} is damaged: its MD5 is {have}, not {want}",
        file.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice() -> Choice {
        Choice {
            only: vec![],
            continent: vec![],
            skip: vec![],
            up_to_mb: None,
            batch_mb: 5000,
            batches: None,
            large_first: false,
            without_routes: false,
            from: None,
            store: None,
            memory: 5_000_000_000,
            reserve: vec![],
        }
    }

    #[test]
    fn sizes_and_reserves() {
        assert_eq!(size("40GB"), Ok(40_000_000_000));
        assert_eq!(size("500M"), Ok(500_000_000));
        for bad in ["", "40", "GB", "-1GB", "4.5GB", "99999999999999GB"] {
            assert!(size(bad).is_err(), "{bad:?}");
        }
        let r = reserve("/mnt/w:40GB").unwrap();
        assert_eq!((r.dir, r.bytes), ("/mnt/w".into(), 40_000_000_000));
        assert!(reserve("40GB").is_err());
    }

    #[test]
    fn batches_go_from_small_to_large_and_have_everything_once() {
        let list = choose(&choice()).unwrap();
        assert_eq!(list.len(), registry::COUNTRIES.len());
        assert_eq!(list.last().unwrap().id, "canada");
        let all = batches(&list, &choice());
        let flat: Vec<&str> = all.iter().flatten().map(|r| r.id).collect();
        assert_eq!(flat, list.iter().map(|r| r.id).collect::<Vec<_>>());
        for b in &all {
            let sum: u64 = b.iter().map(|r| source_bytes(r, &choice())).sum();
            assert!(sum <= 5_000_000_000 || b.len() == 1);
        }
        let turned = Choice {
            large_first: true,
            ..choice()
        };
        assert_eq!(choose(&turned).unwrap()[0].id, "canada");
        let few = Choice {
            only: vec!["malta".into(), "monaco".into()],
            skip: vec!["malta".into()],
            ..choice()
        };
        assert_eq!(choose(&few).unwrap()[0].id, "monaco");
        let bad = Choice {
            only: vec!["atlantis".into()],
            ..choice()
        };
        assert!(choose(&bad).is_err());
    }

    #[test]
    fn estimates_follow_what_was_measured_here() {
        let e = |source, map, routes| Entry {
            ok: true,
            source_bytes: source,
            files: [
                ("tiles.jgf".to_owned(), map),
                ("graph.jgf".to_owned(), routes),
            ]
            .into_iter()
            .filter(|f| f.1 > 0)
            .collect(),
            ..Entry::default()
        };
        assert_eq!(rates(&[e(1_000_000, 9_000_000, 0)]), MEASURED);
        let failed = Entry {
            ok: false,
            ..e(900_000_000, 1, 1)
        };
        let r = rates(&[e(400_000_000, 200_000_000, 0), failed]);
        assert_eq!((r.map, r.routes), (0.5, MEASURED.routes));
    }

    #[test]
    fn a_journal_survives_a_line_cut_short() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("world")).unwrap();
        let e = Entry {
            region: "malta".into(),
            ok: true,
            ..Entry::default()
        };
        note(dir.path(), &e).unwrap();
        let mut f = File::options()
            .append(true)
            .open(journal_path(dir.path()))
            .unwrap();
        f.write_all(b"{\"time\":\"2026").unwrap();
        note(dir.path(), &e).unwrap();
        assert_eq!(journal(dir.path()).unwrap(), [e.clone(), e]);
    }

    #[test]
    fn a_dataset_moves_to_another_disk_and_goes_from_there() {
        let dir = tempfile::tempdir().unwrap();
        let (here, store) = (dir.path().join("malta/261214"), dir.path().join("store"));
        std::fs::create_dir_all(&here).unwrap();
        std::fs::create_dir_all(&store).unwrap();
        std::fs::write(here.join("tiles.jgf"), "tiles").unwrap();
        let mut m: manifest::Manifest = serde_json::from_value(serde_json::json!({
            "schema": 1, "id": "malta", "version": "261214", "names": {},
            "bbox": [14.0, 35.0, 15.0, 36.0], "min_zoom": 0, "max_zoom": 14,
            "created": "2026-12-24T00:00:00Z",
            "sources": [manifest::SourceRecord::new(&registry::OSM, "261214", None)],
        }))
        .unwrap();
        manifest::add_files(&mut m, &here, &["tiles.jgf"]).unwrap();
        let text = serde_json::to_string(&m).unwrap();
        std::fs::write(here.join("manifest.json"), text).unwrap();
        // A copy that was broken off before.
        let far = store.join("datasets/malta/261214");
        std::fs::create_dir_all(store.join("datasets/malta/.261214.part/x")).unwrap();
        for _ in 0..2 {
            settle(&here, &store, "malta", "261214").unwrap();
            assert_eq!(std::fs::read(far.join("tiles.jgf")).unwrap(), b"tiles");
            assert!(here.is_symlink());
            assert_eq!(manifest::read(&here).unwrap(), m);
        }
        remove_version(&here).unwrap();
        assert!(!far.exists() && !here.is_symlink());
    }

    #[test]
    fn brought_extracts_are_found_and_checked() {
        let dir = tempfile::tempdir().unwrap();
        let caribbean = registry::region("caribbean").unwrap();
        assert!(extract_in(dir.path(), caribbean).is_err());
        for name in [
            "central-america-261220.osm.pbf",
            "central-america-261223.osm.pbf",
            "central-america-latest.osm.pbf",
            "malta-261224.osm.pbf",
        ] {
            std::fs::write(dir.path().join(name), "x").unwrap();
        }
        let (file, version) = extract_in(dir.path(), caribbean).unwrap();
        assert_eq!(version, "261223");
        check_md5(&file).unwrap();
        let sum = dir.path().join("central-america-261223.osm.pbf.md5");
        // MD5 of "x".
        std::fs::write(&sum, "9dd4e461268c8034f5c8564e155c67a6  x\n").unwrap();
        check_md5(&file).unwrap();
        std::fs::write(&sum, "00000000000000000000000000000000  x\n").unwrap();
        assert!(check_md5(&file).is_err());
    }
}
