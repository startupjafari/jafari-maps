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
use clitext::{Lang, say, tr};
use geobuild::manifest::{self, Manifest};
use geobuild::seas::Seas;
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
    /// Look for land in the open sea and sea on land in finished countries.
    /// A run does it too, after each country.
    Check {
        /// Only these regions.
        #[arg(long, value_delimiter = ',')]
        only: Vec<String>,
    },
}

#[derive(clap::Args)]
pub struct Choice {
    /// Only these regions.
    #[arg(long, value_delimiter = ',')]
    pub only: Vec<String>,
    /// Only a few regions that are hard in different ways: the date line, an
    /// extract with holes, the largest cities. Look at them before the rest.
    #[arg(long, conflicts_with = "only")]
    pub trial: bool,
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
    /// Leave out the routes; the same command without this adds them later
    /// from the same extract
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
        _ => {
            return Err(tr!(
                kk: "мөлшер 40GB не 500MB түрінде жазылады", ru: "размер пишут как 40GB или 500MB",
                en: "a size is like 40GB or 500MB"));
        }
    };
    let n: u64 = digits
        .parse()
        .map_err(|_| tr!(kk: "бұл сан емес", ru: "это не число", en: "not a number"))?;
    n.checked_mul(unit)
        .ok_or_else(|| tr!(kk: "тым үлкен", ru: "слишком много", en: "too large"))
}

pub fn reserve(text: &str) -> Result<Reserve, String> {
    let (dir, bytes) = text.rsplit_once(':').ok_or_else(
        || tr!(kk: "DIR:SIZE күтілген", ru: "ожидалось DIR:SIZE", en: "expected DIR:SIZE"),
    )?;
    Ok(Reserve {
        dir: dir.into(),
        bytes: size(bytes)?,
    })
}

#[cfg(unix)]
pub fn free(dir: &Path) -> Result<u64> {
    let s = rustix::fs::statvfs(dir).with_context(|| dir.display().to_string())?;
    Ok(s.f_bavail.saturating_mul(s.f_frsize))
}

#[cfg(not(unix))]
pub fn free(_: &Path) -> Result<u64> {
    bail!(tr!(
        kk: "бос орын тек Linux пен macOS-та белгілі", ru: "свободное место известно только в Linux и macOS",
        en: "free space is only known on Linux and macOS"))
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
    /// The sea of the map against the overview of the world.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    seas: Option<Seas>,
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

/// Measured on Kazakhstan, 24.12.2026, for extracts cut here; see `docs/DATASETS.md`.
const MEASURED: Rates = Rates {
    map: 1.75,
    routes: 0.31,
    temporary: 1.6,
};

/// Extracts cut here have no authors, versions and times, so they are smaller
/// than those of Geofabrik, whose sizes the list of regions has.
const OWN: f64 = 0.945;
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
        map: share(&|f| f != ROUTES && f != "terrain.jgf", MEASURED.map),
        routes: share(&|f| f == ROUTES, MEASURED.routes),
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
            crate::world::not_a_part(id)
        );
    }
    for c in &o.continent {
        let known = |r: &Region| r.continent == c;
        ensure!(
            registry::COUNTRIES.iter().any(known),
            tr!(kk: "{c:?} құрлығы жоқ", ru: "нет континента {c:?}", en: "no continent {c:?}")
        );
    }
    let has = |l: &[String], v: &str| l.iter().any(|x| x == v);
    let mut list: Vec<&Region> = registry::COUNTRIES
        .iter()
        .filter(|r| o.only.is_empty() || has(&o.only, r.id))
        .filter(|r| !o.trial || TRIAL.contains(&r.id))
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

/// New Zealand and Fiji are on both sides of the date line, the Caribbean is
/// cut out of a larger extract, Germany needs the most memory.
const TRIAL: [&str; 5] = [
    "fiji",
    "caribbean",
    "new-zealand",
    "germany-south",
    "germany-north",
];

/// The finished version of a region that is a part of the world map.
fn done(data: &Path, region: &str) -> Option<String> {
    let dir = region_dir(data, region).ok()?;
    let version = std::fs::read_to_string(dir.join("current")).ok()?;
    let m = manifest::read(&dir.join(version.trim())).ok()?;
    m.files
        .contains_key(geobuild::territory::FILE)
        .then_some(m.version)
}

/// What a region still lacks of what was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lack {
    All,
    /// The map is here, made without its routes.
    Routes,
}

fn lack(data: &Path, r: &Region, o: &Choice) -> Option<Lack> {
    let Some(version) = done(data, r.id) else {
        return Some(Lack::All);
    };
    let dir = region_dir(data, r.id).ok()?.join(&version);
    let routes = manifest::read(&dir).ok()?.files.contains_key(ROUTES);
    if routes || !Rates::routes_fit(source_bytes(r, o), o) {
        return None;
    }
    // They have to be made from the same map.
    let from = o.from.as_deref().and_then(|d| extract_in(d, r).ok());
    from.is_none_or(|(_, v)| v == version)
        .then_some(Lack::Routes)
}

const ROUTES: &str = "graph.jgf";

pub fn gb(bytes: u64) -> f64 {
    bytes as f64 / 1e9
}

pub fn run(data: &Path, command: World) -> Result<()> {
    match command {
        World::Split(o) => crate::split::run(data, &o),
        World::Plan(o) => plan(data, &o),
        World::Status => status(data),
        World::Check { only } => check(data, &only),
        World::Run(o) => go(data, &o),
    }
}

fn plan(data: &Path, o: &Choice) -> Result<()> {
    let list = choose(o)?;
    let left: Vec<_> = list
        .iter()
        .copied()
        .filter(|r| lack(data, r, o).is_some())
        .collect();
    let rates = rates(&journal(data)?);
    let (n, here) = (list.len(), list.len() - left.len());
    say!(kk: "өңірлер: {n}, оның ішінде дайыны: {here}", ru: "регионов: {n}, из них готово: {here}", en: "regions: {n}, here already: {here}");
    let head = match clitext::lang() {
        Lang::Kk => [
            "топ",
            "өңір",
            "үзінді МБ",
            "карта МБ",
            "бағыттар МБ",
            "жиыны ГБ",
        ],
        Lang::Ru => [
            "пачка",
            "регион",
            "исходник МБ",
            "карта МБ",
            "маршруты МБ",
            "всего ГБ",
        ],
        Lang::En => [
            "batch",
            "region",
            "source MB",
            "map MB",
            "routes MB",
            "sum GB",
        ],
    };
    println!(
        "{:>5} {:28} {:>11} {:>10} {:>12} {:>10}",
        head[0], head[1], head[2], head[3], head[4], head[5]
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
            let mut map = rates.result(source, false);
            let graph = rates.result(source, routes) - map;
            let mut most = rates.peak(source, routes);
            if lack(data, r, o) == Some(Lack::Routes) {
                (map, most) = (0, source + graph);
            }
            let result = map + graph;
            sum += result;
            sources += source;
            peak = peak.max(before + most);
            if o.store.is_none() {
                before += result;
            }
            println!(
                "{:>5} {:28} {:>11.1} {:>10.1} {:>12} {:>10.2}",
                n + 1,
                r.id,
                source as f64 / 1e6,
                map as f64 / 1e6,
                if routes {
                    format!("{:.1}", graph as f64 / 1e6)
                } else {
                    "-".into()
                },
                gb(sum)
            );
        }
    }
    let (from, all, most) = (gb(sources), gb(sum), gb(peak));
    say!(
        kk: "үзінділер {from:.1} ГБ; нәтиже {all:.1} ГБ алады, дерек каталогында бір мезетте ең көбі {most:.1} ГБ",
        ru: "выгрузки {from:.1} ГБ; результат займёт {all:.1} ГБ, в каталоге данных одновременно не больше {most:.1} ГБ",
        en: "extracts {from:.1} GB; the results take {all:.1} GB, the data directory at most {most:.1} GB at once");
    let Rates { map, routes, .. } = rates;
    say!(
        kk: "болжам: үзіндінің бір байтына картаның {map:.2} және бағыттардың {routes:.2} байты",
        ru: "оценка: на байт выгрузки {map:.2} байта карты и {routes:.2} маршрутов",
        en: "estimated with {map:.2} bytes of map and {routes:.2} of routes for a byte of an extract");
    let disk = |dir: &Path, keep: u64, need: u64| -> Result<()> {
        let free = free(dir)?;
        let usable = free.saturating_sub(keep);
        let (dir, have, spare) = (dir.display(), gb(free), gb(keep));
        let verdict = if usable >= need {
            tr!(kk: "жетеді", ru: "хватает", en: "enough")
        } else {
            let lack = gb(need - usable);
            tr!(kk: "{lack:.1} ГБ жетпейді", ru: "не хватает {lack:.1} ГБ", en: "{lack:.1} GB are missing")
        };
        say!(
            kk: "{dir}: {have:.1} ГБ бос, оның {spare:.1} ГБ бос қалады: {verdict}",
            ru: "{dir}: свободно {have:.1} ГБ, из них оставить {spare:.1} ГБ: {verdict}",
            en: "{dir}: {have:.1} GB free, {spare:.1} GB of them to keep: {verdict}");
        Ok(())
    };
    for r in &o.reserve {
        disk(&r.dir, r.bytes, peak)?;
    }
    if let Some(d) = &o.store {
        disk(d, SPARE, sum)?;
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
    let head = match clitext::lang() {
        Lang::Kk => [
            "өңір",
            "нұсқа",
            "үзінді МБ",
            "нәтиже МБ",
            "қатынас",
            "алу с",
            "жинау с",
            "тексеру с",
            "жад МБ",
        ],
        Lang::Ru => [
            "регион",
            "версия",
            "исходн. МБ",
            "итог МБ",
            "доля",
            "приём с",
            "сборка с",
            "проверка с",
            "память МБ",
        ],
        Lang::En => [
            "region",
            "version",
            "source MB",
            "result MB",
            "ratio",
            "load s",
            "build s",
            "check s",
            "memory MB",
        ],
    };
    println!(
        "{:28} {:8} {:>10} {:>9} {:>7} {:>8} {:>8} {:>10} {:>10}",
        head[0], head[1], head[2], head[3], head[4], head[5], head[6], head[7], head[8]
    );
    let mut failed = 0;
    for e in last.values() {
        if e.ok && !e.error.is_empty() {
            println!("{:28} {:8} {}", e.region, e.version, e.error);
        }
        if let Some(s) = &e.seas {
            warn(&e.region, s);
        }
        if !e.ok {
            failed += 1;
            let word = tr!(kk: "қате", ru: "ошибка", en: "failed");
            println!("{:28} {:8} {word}: {}", e.region, e.version, e.error);
            continue;
        }
        let result: u64 = e.files.values().sum();
        println!(
            "{:28} {:8} {:>10.1} {:>9.1} {:>7.2} {:>8.0} {:>8.0} {:>10.0} {:>10.0}",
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
    let (here, all) = (here.count(), registry::COUNTRIES.len());
    say!(
        kk: "{all} өңірдің {here} дайын, қатемен біткені: {failed}",
        ru: "готово регионов: {here} из {all}, с ошибкой: {failed}",
        en: "{here} of {all} regions are here, {failed} failed");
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
        let dir = data.display();
        bail!(tr!(
            kk: "{dir} ішінде басқа `jmaps world run` жұмыс істеп тұр",
            ru: "в {dir} уже работает другой `jmaps world run`",
            en: "another `jmaps world run` works in {dir}"));
    }
    let list = choose(&o.choice)?;
    let left: Vec<_> = list
        .into_iter()
        .filter(|r| o.update || lack(data, r, &o.choice).is_some())
        .collect();
    let batches = batches(&left, &o.choice);
    let earth = fetch::plan_natural_earth();
    ensure!(
        fetch::downloaded(data, earth.source, &earth.region).is_some(),
        crate::world::no_overview()
    );
    let taken = o.choice.batches.unwrap_or(batches.len()).min(batches.len());
    let (mut fine, mut failed) = (0, Vec::new());
    for (n, batch) in batches.iter().take(taken).enumerate() {
        let (n, size) = (n + 1, batch.len());
        say!(kk: "{taken} топтың {n}-і: {size} өңір", ru: "пачка {n} из {taken}, регионов: {size}", en: "batch {n} of {taken}: {size} regions");
        for region in batch {
            let mut e = Entry {
                region: region.id.into(),
                ..Entry::default()
            };
            let mut copied = None;
            let result = country(data, o, region, &mut e, &mut copied);
            if result.is_err() {
                clear(data, region, copied.filter(|_| !o.keep_sources));
            }
            e.time = manifest::now();
            for r in &o.choice.reserve {
                e.free.insert(r.dir.display().to_string(), free(&r.dir)?);
            }
            match result {
                Ok(true) => {
                    e.ok = true;
                    note(data, &e)?;
                    fine += 1;
                    let (id, version, time) = (&e.region, &e.version, e.build_seconds);
                    let size = e.files.values().sum::<u64>() as f64 / 1e6;
                    let memory = e.memory as f64 / 1e6;
                    say!(
                        kk: "{id} {version}: {size:.1} МБ, {time:.0} с, жад {memory:.0} МБ",
                        ru: "{id} {version}: {size:.1} МБ за {time:.0} с, память {memory:.0} МБ",
                        en: "{id} {version}: {size:.1} MB in {time:.0} s, {memory:.0} MB of memory");
                    if !e.error.is_empty() {
                        println!("  {}", e.error);
                    }
                }
                Ok(false) => {
                    let (id, version) = (&e.region, &e.version);
                    say!(kk: "{id} {version} дайын тұр", ru: "{id} {version} уже есть", en: "{id} {version} is here already");
                }
                Err(Stop::Region(why)) => {
                    e.error = format!("{why:#}");
                    let word = tr!(kk: "қате", ru: "ошибка", en: "failed");
                    eprintln!("{}: {word}: {}", e.region, e.error);
                    note(data, &e)?;
                    failed.push(region.id);
                }
                Err(Stop::All(why)) => {
                    let id = region.id;
                    return Err(why.context(tr!(
                        kk: "{id} өңірінде тоқтады", ru: "остановлено на {id}", en: "stopped at {id}")));
                }
            }
        }
    }
    let (bad, names) = (failed.len(), failed.join(", "));
    say!(kk: "жиналғаны: {fine}, қатемен біткені: {bad}", ru: "собрано: {fine}, с ошибкой: {bad}", en: "{fine} built, {bad} failed");
    ensure!(
        failed.is_empty(),
        tr!(kk: "қатемен біткендер: {names}", ru: "с ошибкой: {names}", en: "failed: {names}")
    );
    Ok(())
}

/// What is never filled of the disks with data.
const SPARE: u64 = 5_000_000_000;

fn short(dir: &Path, free: u64, keep: u64, need: u64) -> Stop {
    let (dir, have, keep, need) = (dir.display(), gb(free), gb(keep), gb(need));
    Stop::All(anyhow::Error::msg(tr!(
        kk: "{dir} дискінде {have:.1} ГБ бос; {keep:.1} ГБ бос қалуы керек және {need:.1} ГБ қажет",
        ru: "на диске {dir} свободно {have:.1} ГБ; {keep:.1} ГБ должны остаться и {need:.1} ГБ нужны",
        en: "{have:.1} GB are free on the disk of {dir}, {keep:.1} GB have to stay free and {need:.1} GB are needed")))
}

/// Is there room for `need` more bytes everywhere?
fn room(data: &Path, o: &Run, need: u64) -> Result<(), Stop> {
    let own = Reserve {
        dir: data.into(),
        bytes: SPARE,
    };
    for r in o.choice.reserve.iter().chain([&own]) {
        let free = free(&r.dir).map_err(Stop::All)?;
        if free < r.bytes.saturating_add(need) {
            return Err(short(&r.dir, free, r.bytes, need));
        }
    }
    Ok(())
}

/// Makes one country; `false` if its newest version is here already.
/// `copied` is where the extract was copied to, if it was not there before.
fn country(
    data: &Path,
    o: &Run,
    region: &'static Region,
    e: &mut Entry,
    copied: &mut Option<PathBuf>,
) -> Result<bool, Stop> {
    let rates = rates(&journal(data)?);
    let started = Instant::now();
    let from = o.choice.from.as_deref();
    let from = from.with_context(|| {
        tr!(
            kk: "үзінділер каталогын --from арқылы көрсетіңіз",
            ru: "назовите каталог выгрузок через --from",
            en: "name the directory of the extracts with --from")
    })?;
    let (file, version) = extract_in(from, region)?;
    e.version = version;
    e.source_bytes = file.metadata()?.len();
    let old = done(data, region.id);
    let here = old.as_ref() == Some(&e.version);
    if here && lack(data, region, &o.choice).is_none() {
        return Ok(false);
    }
    let routes = Rates::routes_fit(e.source_bytes, &o.choice);
    // The heights of the version before go into the new one; on another disk
    // that is a copy.
    let heights = old.as_ref().and_then(|v| {
        let m = manifest::read(&region_dir(data, region.id).ok()?.join(v)).ok()?;
        Some(m.files.get(manifest::TERRAIN)?.bytes)
    });
    let need = rates.peak(e.source_bytes, routes) + heights.unwrap_or(0);
    room(data, o, need)?;
    if let Some(store) = &o.choice.store {
        std::fs::create_dir_all(store)?;
        let (free, need) = (free(store)?, rates.result(e.source_bytes, routes));
        if free < need + SPARE {
            return Err(short(store, free, SPARE, need));
        }
    }
    check_md5(&file)?;
    let osm = &registry::OSM;
    let copy = data.join("sources/osm").join(region.id).join(&e.version);
    if !copy.exists() {
        *copied = Some(copy);
    }
    fetch::import(data, osm, region.id, &e.version, osm.license, &[file])?;
    e.download_seconds = started.elapsed().as_secs_f64();

    let dir = region_dir(data, region.id)?.join(&e.version);
    if dir.exists() && manifest::read(&dir).is_err() {
        // Left by a build that was interrupted.
        std::fs::remove_dir_all(&dir)?;
    }
    let started = Instant::now();
    let [map, graph] = commands(region.id, &e.version);
    // It may be there from a run that was stopped at the routes.
    let has_map = |m: Manifest| m.files.contains_key(geobuild::territory::FILE);
    if !manifest::read(&dir).is_ok_and(has_map) {
        let result = child(data, o, &map, &mut e.memory);
        if result.is_err() && manifest::read(&dir).is_err() {
            std::fs::remove_dir_all(&dir).ok();
        }
        result?;
    }
    // A map without routes is better than none.
    let without = tr!(kk: "бағыттарсыз", ru: "без маршрутов", en: "without routes");
    if o.choice.without_routes {
        e.error = format!("{without}: --without-routes");
    } else if !routes {
        let (need, limit) = (
            gb((e.source_bytes as f64 * ROUTES_MEMORY) as u64),
            gb(o.choice.memory),
        );
        e.error = tr!(
            kk: "{without}: {need:.1} ГБ жад керек, рұқсаты {limit:.1} ГБ",
            ru: "{without}: нужно {need:.1} ГБ памяти, разрешено {limit:.1} ГБ",
            en: "{without}: {need:.1} GB of memory are needed, {limit:.1} GB are allowed");
    } else if let Err(why) = child(data, o, &graph, &mut e.memory) {
        // A build that was killed leaves its files.
        tidy(&dir)?;
        match why {
            Stop::Region(why) => e.error = format!("{without}: {why:#}"),
            all @ Stop::All(_) => return Err(all),
        }
    }
    e.build_seconds = started.elapsed().as_secs_f64();
    let started = Instant::now();
    let check = ["verify", region.id, "--version", &e.version].map(str::to_owned);
    child(data, o, &check, &mut 0)?;
    let seas = seas(data, region.id, &dir)?;
    warn(region.id, &seas);
    e.seas = Some(seas);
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

/// Compares the sea of a finished map with the overview of the world.
fn seas(data: &Path, region: &str, dir: &Path) -> Result<Seas> {
    let prior = geobuild::coast::Prior::read(&fetch::plan_natural_earth().dir(data))
        .with_context(crate::world::no_overview)?;
    let limits = geosource::outlines::limits(region);
    let bbox = manifest::read(dir)?.bbox;
    let [west, south, east, north] = bbox;
    let bbox = geocore::BBox {
        min: geocore::Coord::from_degrees(west, south),
        max: geocore::Coord::from_degrees(east, north),
    };
    geobuild::seas::check(&dir.join("tiles.jgf"), &bbox, limits, &prior)
}

/// Says where to look, if the map and the overview contradict each other.
fn warn(region: &str, s: &Seas) -> bool {
    if s.cells.is_empty() {
        return false;
    }
    let share = |n: u64| n as f64 * 100.0 / s.points.max(1) as f64;
    let (land, sea) = (share(s.land_in_sea), share(s.sea_on_land));
    let places = s.cells.iter().take(8);
    let places: Vec<_> = places.map(|c| format!("{:.2}/{:.2}", c[1], c[0])).collect();
    let (n, places) = (s.cells.len(), places.join(" "));
    say!(
        kk: "  {region}: НАЗАР АУДАРЫҢЫЗ, ашық теңізде құрлық {land:.2} %, құрлықта теңіз {sea:.2} %; күмәнді ұяшықтар {n}, ендік/бойлық: {places}",
        ru: "  {region}: ВНИМАНИЕ, суша в открытом море {land:.2} %, море на суше {sea:.2} %; подозрительных клеток {n}, широта/долгота: {places}",
        en: "  {region}: WARNING, land in the open sea {land:.2} %, sea on land {sea:.2} %; suspicious cells {n}, latitude/longitude: {places}");
    true
}

fn check(data: &Path, only: &[String]) -> Result<()> {
    for id in only {
        ensure!(
            registry::COUNTRIES.iter().any(|r| r.id == id),
            crate::world::not_a_part(id)
        );
    }
    let (mut all, mut bad) = (0, 0);
    let wanted = |r: &&Region| only.is_empty() || only.iter().any(|o| o == r.id);
    for r in registry::COUNTRIES.iter().filter(wanted) {
        let Some(version) = done(data, r.id) else {
            continue;
        };
        all += 1;
        let dir = region_dir(data, r.id)?.join(version);
        bad += u32::from(warn(r.id, &seas(data, r.id, &dir)?));
    }
    say!(
        kk: "тексерілген өңірлер: {all}, күмәндісі: {bad}",
        ru: "проверено регионов: {all}, подозрительных: {bad}",
        en: "regions checked: {all}, suspicious: {bad}");
    Ok(())
}

/// The two builds of a country: its map and its routes. Heights are taken
/// over from the version before, or made if they were downloaded; routes know
/// them.
fn commands(region: &str, version: &str) -> [Vec<String>; 2] {
    [["--skip", "routing"], ["--only", "routing"]].map(|parts| {
        let mut all = vec!["build", region, "--version", version, "--world"];
        // It becomes the current one when it has passed the check.
        all.push("--no-activate");
        all.extend(parts);
        all.into_iter().map(str::to_owned).collect()
    })
}

/// After a failure: the next country must have the space.
fn clear(data: &Path, region: &Region, copied: Option<PathBuf>) {
    let cache = data.join("cache/osm").join(region.id);
    for dir in copied.iter().chain([&cache]).filter(|d| d.exists()) {
        if let Err(e) = std::fs::remove_dir_all(dir) {
            eprintln!("{}: {e}", dir.display());
        }
    }
}

/// Deletes what is in a version but not in its manifest.
fn tidy(dir: &Path) -> Result<()> {
    let m = manifest::read(dir)?;
    for f in std::fs::read_dir(dir)? {
        let f = f?;
        let name = f.file_name();
        let known = name
            .to_str()
            .is_some_and(|n| n == manifest::FILE || m.files.contains_key(n));
        if known {
            continue;
        }
        if f.file_type()?.is_dir() {
            std::fs::remove_dir_all(f.path())?;
        } else {
            std::fs::remove_file(f.path())?;
        }
    }
    Ok(())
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
    manifest::verify(&part).with_context(|| part.display().to_string())?;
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
    bail!(tr!(
        kk: "--store Linux пен macOS-та істейді", ru: "--store работает в Linux и macOS",
        en: "--store works on Linux and macOS"))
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
    let lang = match clitext::lang() {
        Lang::Kk => "kk",
        Lang::Ru => "ru",
        Lang::En => "en",
    };
    let mut c = Command::new(std::env::current_exe()?)
        .args(["--lang", lang, "--data"])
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
            let (what, limit) = (&args[0], gb(o.choice.memory));
            return Err(Stop::Region(anyhow::Error::msg(tr!(
                kk: "{what}: {limit:.1} ГБ-тан көп жад керек болды",
                ru: "{what}: понадобилось больше {limit:.1} ГБ памяти",
                en: "{what} needed more than {limit:.1} GB of memory"))));
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    if !status.success() {
        let text = std::fs::read_to_string(&log).unwrap_or_default();
        let mut tail: Vec<&str> = text.lines().rev().take(8).collect();
        tail.reverse();
        let (what, tail) = (&args[0], tail.join(" | "));
        return Err(Stop::Region(anyhow::Error::msg(tr!(
            kk: "{what}: {status}: {tail}", ru: "{what}: {status}: {tail}",
            en: "{what} ended with {status}: {tail}"))));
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
        let (stem, dir) = (region.file_stem(), dir.display());
        tr!(
            kk: "{dir} ішінде {stem}-<YYMMDD>.osm.pbf жоқ",
            ru: "в {dir} нет {stem}-<YYMMDD>.osm.pbf",
            en: "no {stem}-<YYMMDD>.osm.pbf in {dir}")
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
    let name = file.display();
    ensure!(
        want.eq_ignore_ascii_case(&have),
        tr!(
            kk: "{name} бүлінген: оның MD5-і {want} емес, {have}",
            ru: "{name} повреждён: его MD5 {have}, а не {want}",
            en: "{name} is damaged: its MD5 is {have}, not {want}")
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
            trial: false,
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
        assert_eq!(list.last().unwrap().id, "canada-east");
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
        assert_eq!(choose(&turned).unwrap()[0].id, "canada-east");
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

    /// A finished map of Malta with these files in it.
    fn malta(dir: &Path, files: &[&str]) -> Manifest {
        std::fs::create_dir_all(dir).unwrap();
        let mut m: Manifest = serde_json::from_value(serde_json::json!({
            "schema": 1, "id": "malta", "version": "261214", "names": {},
            "bbox": [14.0, 35.0, 15.0, 36.0], "min_zoom": 0, "max_zoom": 14,
            "created": "2026-12-24T00:00:00Z",
            "sources": [manifest::SourceRecord::new(&registry::OSM, "261214", None)],
        }))
        .unwrap();
        for f in files {
            std::fs::write(dir.join(f), f).unwrap();
        }
        manifest::add_files(&mut m, dir, files).unwrap();
        manifest::write(dir, &m).unwrap();
        m
    }

    #[test]
    fn a_map_without_routes_still_lacks_them() {
        let dir = tempfile::tempdir().unwrap();
        let (data, from) = (dir.path().join("data"), dir.path().join("pbf"));
        std::fs::create_dir(&from).unwrap();
        std::fs::write(from.join("malta-261214.osm.pbf"), [0; 100]).unwrap();
        let region = registry::region("malta").unwrap();
        let o = Choice {
            from: Some(from.clone()),
            ..choice()
        };
        assert_eq!(lack(&data, region, &o), Some(Lack::All));
        let home = data.join("datasets/malta");
        malta(&home.join("261214"), &["tiles.jgf", "territory.json"]);
        manifest::set_current(&home, "261214").unwrap();
        assert_eq!(lack(&data, region, &o), Some(Lack::Routes));
        // Not asked for, or no memory for them.
        let without = Choice {
            without_routes: true,
            from: Some(from.clone()),
            ..choice()
        };
        assert_eq!(lack(&data, region, &without), None);
        let small = Choice {
            memory: 100,
            from: Some(from.clone()),
            ..choice()
        };
        assert_eq!(lack(&data, region, &small), None);
        // The routes of another map do not fit this one.
        let new = from.join("malta-270101.osm.pbf");
        std::fs::write(&new, [0; 100]).unwrap();
        assert_eq!(lack(&data, region, &o), None);
        std::fs::remove_file(new).unwrap();
        malta(
            &home.join("261214"),
            &["tiles.jgf", "territory.json", ROUTES],
        );
        assert_eq!(lack(&data, region, &o), None);
    }

    #[test]
    fn a_new_version_keeps_the_heights() {
        let [map, routes] = commands("malta", "261214");
        assert!(!map.contains(&"terrain".into()) && !map.iter().any(|a| a.contains("terrain")));
        assert!(map.ends_with(&["--skip".into(), "routing".into()]));
        assert!(routes.ends_with(&["--only".into(), "routing".into()]));
    }

    #[test]
    fn a_failure_leaves_no_large_files() {
        let dir = tempfile::tempdir().unwrap();
        let (data, version) = (dir.path(), dir.path().join("datasets/malta/261214"));
        let copy = data.join("sources/osm/malta/261214");
        let cache = data.join("cache/osm/malta");
        let region = registry::region("malta").unwrap();
        for d in [&copy, &cache] {
            std::fs::create_dir_all(d).unwrap();
        }
        // An extract that was here before is not ours to delete.
        clear(data, region, None);
        assert!(copy.exists() && !cache.exists());
        clear(data, region, Some(copy.clone()));
        assert!(!copy.exists());
        // A build that was killed leaves its files next to good ones.
        malta(&version, &["tiles.jgf"]);
        std::fs::create_dir(version.join(".tmpAbCd")).unwrap();
        std::fs::write(version.join("graph.jgf"), "half").unwrap();
        tidy(&version).unwrap();
        let mut left: Vec<_> = std::fs::read_dir(&version)
            .unwrap()
            .map(|f| f.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, ["manifest.json", "tiles.jgf"]);
    }

    #[test]
    fn a_trial_is_a_few_hard_regions() {
        let o = Choice {
            trial: true,
            ..choice()
        };
        let list = choose(&o).unwrap();
        assert_eq!(list.len(), TRIAL.len());
    }

    #[test]
    fn a_dataset_moves_to_another_disk_and_goes_from_there() {
        let dir = tempfile::tempdir().unwrap();
        let (here, store) = (dir.path().join("malta/261214"), dir.path().join("store"));
        std::fs::create_dir_all(&store).unwrap();
        let m = malta(&here, &["tiles.jgf"]);
        // A copy that was broken off before.
        let far = store.join("datasets/malta/261214");
        std::fs::create_dir_all(store.join("datasets/malta/.261214.part/x")).unwrap();
        for _ in 0..2 {
            settle(&here, &store, "malta", "261214").unwrap();
            assert_eq!(std::fs::read(far.join("tiles.jgf")).unwrap(), b"tiles.jgf");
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
