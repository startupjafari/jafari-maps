//! `jmaps world relief` and `jmaps world pictures`: heights and a satellite
//! mosaic of the whole world or of a part of it, from collections that are too
//! large to be kept. Sheets are downloaded for the piece that is made next and
//! deleted after the last piece that needs them. Every finished piece stays, so
//! a run may stop at any moment and the same command goes on.

use crate::batch::{self, Reserve, reserve};
use anyhow::{Context, Result, bail, ensure};
use clitext::{say, tr};
use dataengine::mosaic;
use geobuild::manifest::{self, SourceRecord};
use geobuild::terrain::roots::{self, Ground, Input, Overview};
use geobuild::terrain::{self, TerrainOptions};
use geobuild::territory::BASE;
use geocore::TileId;
use geosource::fetch::{Client, FREE_LIMIT, FetchError};
use geosource::supply::{self, Cell, Collection, Kind, Sheet, Supply};
use geosource::{cells, outlines};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

#[derive(clap::Args)]
pub struct Work {
    /// Only these regions of `jmaps regions`; the whole world by default.
    #[arg(long, value_delimiter = ',')]
    pub only: Vec<String>,
    /// Only this rectangle: west,south,east,north in degrees.
    #[arg(long, value_name = "W,S,E,N", value_parser = rectangle, allow_hyphen_values = true)]
    pub bbox: Vec<[f64; 4]>,
    /// Say what it takes and stop. The sizes of all files are asked for, about
    /// 2 KB each.
    #[arg(long)]
    pub plan: bool,
    /// Accept a download of up to this many megabytes. Larger plans than
    /// 100 MB are refused without it.
    #[arg(long, value_name = "MB")]
    pub confirm_mb: Option<u64>,
    /// Download at most this many megabytes per second
    #[arg(long, value_name = "MB")]
    pub speed: Option<f64>,
    /// Directory for sheets and finished pieces, on a fast disk; `cache` in the
    /// data directory by default
    #[arg(long, value_name = "DIR")]
    pub work: Option<PathBuf>,
    /// Keep so much free on the disk of a directory, as `/mnt/w:40GB`. Give
    /// the disk that really holds the data: on WSL that is a disk of Windows,
    /// and `df` inside shows space that is not there.
    #[arg(long, value_name = "DIR:SIZE", value_parser = reserve)]
    pub reserve: Vec<Reserve>,
    /// Files downloaded at once
    #[arg(long, default_value_t = 8, value_parser = clap::value_parser!(u8).range(1..=32))]
    pub downloads: u8,
    /// Pieces made at once: one is built while the next one is downloaded
    #[arg(long, value_name = "N", default_value_t = 2,
        value_parser = clap::value_parser!(u8).range(1..=16))]
    pub jobs: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Heights {
    #[value(name = "360m")]
    M360,
    #[value(name = "180m")]
    M180,
    #[value(name = "120m")]
    M120,
    #[value(name = "90m")]
    M90,
    #[value(name = "60m")]
    M60,
    #[value(name = "30m")]
    M30,
}

impl Heights {
    /// The collection, which copy in it, its rows and the zoom it is good for.
    const fn about(self) -> (Collection, usize, usize, u8) {
        use Collection::{Glo30, Glo90};
        match self {
            Self::M360 => (Glo90, 4, 300, 9),
            Self::M180 => (Glo90, 2, 600, 10),
            Self::M120 => (Glo30, 4, 900, 10),
            Self::M90 => (Glo90, 1, 1200, 11),
            Self::M60 => (Glo30, 2, 1800, 11),
            Self::M30 => (Glo30, 1, 3600, 12),
        }
    }

    /// Bytes of the finished file, without the overview, for one that was
    /// downloaded: measured 25.12.2026 in the Alps, more than in other places.
    const fn grows(self) -> f64 {
        match self {
            Self::M360 => 1.05,
            Self::M180 => 0.95,
            Self::M120 => 0.46,
            Self::M90 => 0.87,
            Self::M60 => 0.41,
            Self::M30 => 0.35,
        }
    }
}

#[derive(clap::Args)]
pub struct Relief {
    /// Distance between the heights that are downloaded.
    #[arg(long, value_enum)]
    pub detail: Heights,
    #[command(flatten)]
    pub work: Work,
    /// Name of the new version of the overview; the old one stays.
    #[arg(long = "as", value_name = "NAME")]
    pub name: Option<String>,
    /// Keep the finished datasets here, on another disk; the data directory
    /// gets links to them.
    #[arg(long, value_name = "DIR")]
    pub store: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Points {
    #[value(name = "160m")]
    M160,
    #[value(name = "80m")]
    M80,
    #[value(name = "40m")]
    M40,
}

#[derive(clap::Args)]
pub struct Pictures {
    /// Distance between the points of the pictures.
    #[arg(long, value_enum)]
    pub detail: Points,
    /// File to write. A stopped run goes on from `<file>.part`.
    pub to: PathBuf,
    #[command(flatten)]
    pub work: Work,
}

/// Source in the Data Engine that shows the mosaic of the world.
const WORLD_S2: &str = "esa-worldcover-s2-world";

fn rectangle(text: &str) -> Result<[f64; 4], String> {
    let all: Vec<f64> = text
        .split(',')
        .filter_map(|p| p.trim().parse().ok())
        .collect();
    match *all.as_slice() {
        [w, s, e, n]
            if (-180.0..=180.0).contains(&w)
                && (-180.0..=180.0).contains(&e)
                && s >= -90.0
                && n <= 90.0
                && w < e
                && s < n =>
        {
            Ok([w, s, e, n])
        }
        _ => Err(tr!(
            kk: "батыс,оңтүстік,шығыс,солтүстік градуспен күтілген, мысалы 5,44,11,48",
            ru: "ожидались запад,юг,восток,север в градусах, например 5,44,11,48",
            en: "expected west,south,east,north in degrees, such as 5,44,11,48")),
    }
}

/// `120m`: as it is written in the command.
fn named(detail: impl clap::ValueEnum) -> String {
    let value = detail.to_possible_value();
    value.map(|v| v.get_name().to_owned()).unwrap_or_default()
}

fn gb(bytes: u64) -> f64 {
    bytes as f64 / 1e9
}

/// Held while a run works in a directory.
struct Bench {
    dir: PathBuf,
    client: Client,
    _lock: File,
}

fn bench(data: &Path, o: &Work, name: &str) -> Result<Bench> {
    let dir = match &o.work {
        Some(d) => d.join(name),
        None => data.join("cache").join(name),
    };
    std::fs::create_dir_all(&dir).with_context(|| dir.display().to_string())?;
    let lock = File::create(dir.join("lock"))?;
    if lock.try_lock().is_err() {
        let dir = dir.display();
        bail!(tr!(
            kk: "{dir} ішінде басқа іске қосу жұмыс істеп тұр", ru: "в {dir} уже идёт другой запуск",
            en: "another run works in {dir}"));
    }
    let speed = o.speed.map(|mb| (mb.max(0.001) * 1e6) as u64);
    Ok(Bench {
        dir,
        client: Client::default().at_most(speed),
        _lock: lock,
    })
}

impl Bench {
    /// The list of the cells of a collection, as it was at the first run: the
    /// whole work has to be of one kind.
    fn list(&self, of: Collection) -> Result<Vec<Cell>> {
        let file = self.dir.join(format!("{of:?}.cells").to_lowercase());
        if let Ok(text) = std::fs::read(&file) {
            return serde_json::from_slice(&text).with_context(|| file.display().to_string());
        }
        let all = of.cells(&self.client)?;
        write(&file, &serde_json::to_vec(&all)?)?;
        Ok(all)
    }

    fn plan(
        &self,
        of: Collection,
        reduced: usize,
        want: &[Cell],
        o: &Work,
    ) -> Result<BTreeMap<Cell, Sheet>> {
        let journal = format!("{of:?}-{reduced}.plan").to_lowercase();
        let shown = AtomicUsize::new(0);
        let told = |done: usize, all: usize| {
            let part = done * 10 / all.max(1);
            if all > 500 && shown.fetch_max(part, Relaxed) < part {
                say!(
                    kk: "  файл өлшемдері: {done} / {all}", ru: "  размеры файлов: {done} из {all}",
                    en: "  sizes of files: {done} of {all}");
            }
        };
        let threads = usize::from(o.downloads) * 2;
        let journal = self.dir.join(journal);
        Ok(supply::plan(
            &self.client,
            of,
            reduced,
            want,
            &journal,
            threads,
            &told,
        )?)
    }
}

fn write(file: &Path, data: &[u8]) -> Result<()> {
    let part = file.with_extension("new");
    std::fs::write(&part, data)?;
    Ok(std::fs::rename(&part, file)?)
}

/// Cells that are asked for, of those that are on the map.
fn chosen(all: &[Cell], o: &Work) -> Result<BTreeSet<Cell>> {
    // Mercator ends at 85.05 degrees.
    let drawn = all.iter().filter(|(_, s)| (-86..=85).contains(s)).copied();
    let drawn: Vec<Cell> = drawn.collect();
    if o.only.is_empty() && o.bbox.is_empty() {
        return Ok(drawn.into_iter().collect());
    }
    let mut out: BTreeSet<Cell> = supply::within(&drawn, &o.bbox).into_iter().collect();
    let there: BTreeSet<Cell> = drawn.into_iter().collect();
    for region in &o.only {
        let limits = outlines::limits(region);
        ensure!(!limits.is_empty(), crate::world::not_a_part(region));
        let rings: Vec<_> = limits.iter().map(|p| p.outer.clone()).collect();
        let near = cells::covering(&rings, cells::MARGIN);
        out.extend(near.iter().filter(|c| there.contains(c)));
    }
    ensure!(
        !out.is_empty(),
        tr!(
            kk: "бұл жерде дерек жоқ", ru: "для этого места данных нет",
            en: "there is no data for this place")
    );
    Ok(out)
}

fn confirm(bytes: u64, o: &Work) -> Result<()> {
    let confirmed = o.confirm_mb.map(|m| m.saturating_mul(1_000_000));
    if bytes > FREE_LIMIT && confirmed.is_none_or(|c| c < bytes) {
        return Err(FetchError::NeedsConfirmation { bytes }.into());
    }
    Ok(())
}

/// Tells how far the work is, not more often than every few seconds.
struct Told {
    began: Instant,
    /// Pieces that were there before.
    from: usize,
    last: Mutex<Option<Instant>>,
}

impl Told {
    fn new(from: usize) -> Self {
        Self {
            began: Instant::now(),
            from,
            last: Mutex::new(None),
        }
    }

    fn tell(&self, done: usize, all: usize, loaded: u64, bytes: u64) {
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        if done < all && last.is_some_and(|t| t.elapsed().as_secs() < 5) {
            return;
        }
        *last = Some(Instant::now());
        let seconds = self.began.elapsed().as_secs_f64().max(0.001);
        let (have, need) = (gb(loaded), gb(bytes));
        let speed = loaded as f64 / 1e6 / seconds;
        let new = done.saturating_sub(self.from).max(1);
        let left = seconds * (all - done) as f64 / new as f64 / 60.0;
        say!(
            kk: "  бөліктер {done}/{all}, жүктелді {have:.2}/{need:.2} ГБ, {speed:.1} МБ/с, шамамен {left:.0} мин қалды",
            ru: "  частей {done} из {all}, загружено {have:.2} из {need:.2} ГБ, {speed:.1} МБ/с, осталось около {left:.0} мин",
            en: "  pieces {done} of {all}, downloaded {have:.2} of {need:.2} GB, {speed:.1} MB/s, about {left:.0} min left");
    }
}

// ----------------------------------------------------------------- relief --

pub fn relief(data: &Path, o: &Relief) -> Result<()> {
    let (of, reduced, rows, zoom) = o.detail.about();
    let region = data.join("datasets").join(BASE);
    let version = crate::data::current(&region).with_context(|| crate::data::no_current(BASE))?;
    let old = region.join(&version);
    let mut m = manifest::read(&old)?;
    ensure!(
        m.files.contains_key(manifest::TERRAIN),
        tr!(
            kk: "алдымен әлемнің ұсақ бедері керек: `jmaps fetch planet --terrain`, содан кейін `jmaps base --terrain`",
            ru: "сначала нужен рельеф мира для мелких масштабов: `jmaps fetch planet --terrain`, затем `jmaps base --terrain`",
            en: "the relief of the world for small scales is needed first: `jmaps fetch planet --terrain`, then `jmaps base --terrain`")
    );
    let detail = named(o.detail);
    let name = o.name.clone().unwrap_or_else(|| {
        let plain = version.split("-relief").next().unwrap_or(&version);
        format!("{plain}-relief-{detail}")
    });
    let dir = region.join(crate::data::plain(&name)?);
    ensure!(!dir.exists(), crate::package::exists(&dir));

    let b = bench(data, &o.work, &format!("relief-{detail}"))?;
    let own = b.list(of)?;
    // It has every cell; what the other one leaves out is taken from here.
    let whole = b.list(Collection::Glo90)?;
    let mut want = chosen(&whole, &o.work)?;
    // What was asked for before stays: the world may be made in parts.
    let file = b.dir.join("chosen.json");
    if let Ok(text) = std::fs::read(&file) {
        let before: Vec<Cell> = serde_json::from_slice(&text)?;
        want.extend(before);
    }
    let of_own: BTreeSet<Cell> = own.into_iter().collect();
    let (ours, foreign): (Vec<Cell>, Vec<Cell>) = want.iter().partition(|c| of_own.contains(c));
    let mut sheets: HashMap<Cell, (Kind, Sheet)> = HashMap::new();
    for (of, reduced, list) in [(of, reduced, ours), (Collection::Glo90, 1, foreign)] {
        let plan = b.plan(of, reduced, &list, &o.work)?;
        sheets.extend(plan.into_iter().map(|(c, s)| (c, ((of, reduced), s))));
    }

    let pieces = b.dir.join("pieces");
    std::fs::create_dir_all(&pieces)?;
    let mut all = Vec::new();
    for root in roots::roots(sheets.keys().copied()) {
        let mut job = cells::around(root, roots::MARGIN);
        job.retain(|c| sheets.contains_key(c));
        let mut h = blake3::Hasher::new();
        h.update(format!("1 {of:?} {reduced} {zoom}").as_bytes());
        for c in &job {
            h.update(format!("\n{c:?} {:?} {}", sheets[c].0, sheets[c].1.etag).as_bytes());
        }
        let out = pieces.join(roots::name(root));
        all.push((root, job, *h.finalize().as_bytes(), out));
    }
    let left: Vec<_> = all
        .iter()
        .filter(|(_, _, id, out)| roots::made_of(out) != Some(*id))
        .collect();
    let supply = Supply::new(
        &b.client,
        b.dir.join("sheets"),
        sheets.values().cloned(),
        left.iter().map(|j| &j.1[..]),
        usize::from(o.work.downloads.div_ceil(o.work.jobs)),
    )?;
    let bytes = supply.bytes();
    let full: u64 = sheets.values().map(|s| s.1.bytes()).sum();
    let (n, done, count) = (sheets.len(), all.len() - left.len(), all.len());
    let new = (full as f64 * o.detail.grows()) as u64;
    let coarse = old.join(manifest::TERRAIN).metadata()?.len();
    let (need, size) = (gb(bytes), gb(new + coarse));
    say!(
        kk: "бедер z{zoom} дейін: {n} ұяшық, {count} бөлік (дайыны {done}); жүктеу керек: {need:.2} ГБ, дайын файл шамамен {size:.1} ГБ",
        ru: "рельеф до z{zoom}: ячеек {n}, частей {count} (готово {done}); загрузить {need:.2} ГБ, готовый файл — около {size:.1} ГБ",
        en: "relief to z{zoom}: {n} cells, {count} pieces ({done} done); to download {need:.2} GB, the finished file takes about {size:.1} GB");
    for s in used(&sheets) {
        println!("  {}: {}\n  {}", s.name, s.license, s.notice);
    }
    if o.work.plan {
        return Ok(());
    }
    confirm(bytes, &o.work)?;
    // The pieces, which hold the most, and the finished file beside them.
    batch::room_for(&b.dir, &o.work.reserve, new * 2 + coarse)?;
    write(&file, &serde_json::to_vec(&want)?)?;

    let ground = Ground {
        rows,
        reduced,
        max_zoom: zoom,
        step_cm: TerrainOptions::default().step_cm,
        level: TerrainOptions::default().level,
        land: std::sync::Arc::new(whole.into_iter().collect()),
        overview: Overview::open(&old.join(manifest::TERRAIN))?,
    };
    let make = |(root, job, id, out): &(TileId, Vec<Cell>, [u8; 32], PathBuf)| -> Result<()> {
        batch::room_for(&b.dir, &o.work.reserve, 0)?;
        supply.bring(job)?;
        let input = |c: &Cell| {
            let kind = sheets[c].0;
            Input {
                cell: *c,
                path: supply.path(*c),
                reduced: kind.1,
                foreign: kind.0 != of,
            }
        };
        let inputs: Vec<Input> = job.iter().map(input).collect();
        roots::make(&ground, *root, &inputs, *id, out)?;
        supply.finish(job);
        Ok(())
    };
    let told = Told::new(done);
    let done = AtomicUsize::new(done);
    parallel(o.work.jobs.into(), &left, |job| {
        make(job)?;
        let n = done.fetch_add(1, Relaxed) + 1;
        told.tell(n, count, supply.loaded(), bytes);
        Ok(())
    })?;

    // A new version beside the old one: a server that runs is not disturbed.
    let new = region.join(format!(".{name}.new"));
    if new.exists() {
        std::fs::remove_dir_all(&new)?;
    }
    std::fs::create_dir_all(&new)?;
    let coarse: Vec<SourceRecord> = m
        .all_heights()
        .filter(|s| s.id == geosource::registry::ETOPO.id)
        .cloned()
        .collect();
    let mut records: Vec<SourceRecord> = Vec::new();
    for s in used(&sheets) {
        let days = sheets.values().filter(|x| x.0.0.source() == Some(s));
        let day = days.map(|x| x.1.day.as_str()).max().unwrap_or_default();
        records.push(SourceRecord::new(s, day, None));
    }
    records.extend(coarse);
    let all_used = used(&sheets)
        .into_iter()
        .chain([&geosource::registry::ETOPO]);
    let notices: Vec<&str> = all_used.map(|s| s.notice).collect();
    let opts = TerrainOptions {
        max_zoom: zoom,
        meta: serde_json::json!({
            "id": BASE, "version": name, "sources": &records, "notice": notices.join("; "),
        })
        .to_string(),
        ..TerrainOptions::default()
    };
    let files: Vec<PathBuf> = all.into_iter().map(|j| j.3).collect();
    let step = Mutex::new(String::new());
    let told = |now: &str, part: f32| {
        let mut last = step.lock().unwrap_or_else(|e| e.into_inner());
        if *last != now {
            now.clone_into(&mut last);
            let part = part * 100.0;
            say!(
                kk: "  бөліктерді біріктіру: {part:.0} %", ru: "  соединение частей: {part:.0} %",
                en: "  putting the pieces together: {part:.0} %");
        }
    };
    let out = new.join(manifest::TERRAIN);
    let stats = roots::join(&ground, &files, &out, &opts, &told)?;
    terrain::verify(&out)?;
    for f in m.files.keys().filter(|f| *f != manifest::TERRAIN) {
        crate::data::share(&old.join(f), &new.join(f))?;
    }
    m.version.clone_from(&name);
    m.created = manifest::now();
    m.sources
        .retain(|s| !geosource::registry::HEIGHTS.contains(&s.id.as_str()));
    m.sources.extend(records);
    manifest::add_files(&mut m, &new, &[manifest::TERRAIN])?;
    manifest::write(&new, &m)?;
    std::fs::rename(&new, &dir)?;
    if let Some(store) = &o.store {
        batch::keep_in(&dir, store, BASE, &name)?;
    }
    for z in &stats.zooms {
        println!(
            "z{:<2} {:8} {:9.1} MB",
            z.zoom,
            z.tiles,
            z.bytes as f64 / 1e6
        );
    }
    let (size, time) = (gb(stats.bytes), stats.seconds);
    let (pieces, b) = (pieces.display(), BASE);
    say!(
        kk: "{b} {name}: {size:.2} ГБ, біріктіру {time:.0} с. Қосу: `jmaps use {b} {name}`. {pieces} каталогын өшіруге болады; қалса, жаңа жерлер соған қосылады",
        ru: "{b} {name}: {size:.2} ГБ, сборка в файл {time:.0} с. Включить: `jmaps use {b} {name}`. Каталог {pieces} можно удалить; если оставить, новые места добавятся к готовым",
        en: "{b} {name}: {size:.2} GB, put together in {time:.0} s. `jmaps use {b} {name}` makes it current. {pieces} may be deleted; while it is there, new places are added to it");
    Ok(())
}

/// Sources of the sheets, the best one first.
fn used(sheets: &HashMap<Cell, (Kind, Sheet)>) -> Vec<&'static geosource::registry::Source> {
    let all = [Collection::Glo30, Collection::Glo90];
    let there = |c: &Collection| sheets.values().any(|s| s.0.0 == *c);
    let some = all.into_iter().filter(there);
    some.filter_map(Collection::source).collect()
}

/// Calls `f` for all items on some threads and stops at the first error.
fn parallel<T: Sync>(
    threads: usize,
    items: &[T],
    f: impl Fn(&T) -> Result<()> + Sync,
) -> Result<()> {
    let (next, stop) = (AtomicUsize::new(0), AtomicBool::new(false));
    let work = || -> Result<()> {
        while !stop.load(Relaxed)
            && let Some(item) = items.get(next.fetch_add(1, Relaxed))
        {
            f(item).inspect_err(|_| stop.store(true, Relaxed))?;
        }
        Ok(())
    };
    std::thread::scope(|s| {
        let all: Vec<_> = (0..threads.max(1)).map(|_| s.spawn(work)).collect();
        let mut result = Ok(());
        for t in all {
            let done = t.join().unwrap_or_else(|p| std::panic::resume_unwind(p));
            result = result.and(done);
        }
        result
    })
}

// --------------------------------------------------------------- pictures --

/// Bytes of the finished file for one that was downloaded.
const PICTURES_GROW: f64 = 0.4;
const S2_MARGIN: f64 = 0.02;

struct Feeder<'a> {
    b: &'a Bench,
    o: &'a Work,
    sheets: &'a BTreeMap<Cell, Sheet>,
    kind: Kind,
    supply: Option<Supply<'a>>,
}

impl Feeder<'_> {
    fn job(&self, branch: TileId) -> Vec<Cell> {
        let mut job = cells::around(branch, S2_MARGIN);
        job.retain(|c| self.sheets.contains_key(c));
        job
    }

    fn supply(&self) -> Result<&Supply<'_>> {
        self.supply.as_ref().context("nothing was planned")
    }
}

impl mosaic::Feed for Feeder<'_> {
    fn plan(&mut self, branches: &[TileId]) -> Result<()> {
        let jobs: Vec<Vec<Cell>> = branches.iter().map(|b| self.job(*b)).collect();
        let supply = Supply::new(
            &self.b.client,
            self.b.dir.join("sheets"),
            self.sheets.values().map(|s| (self.kind, s.clone())),
            jobs.iter().map(|j| &j[..]),
            usize::from(self.o.downloads.div_ceil(self.o.jobs)),
        )?;
        let bytes = supply.bytes();
        let need = gb(bytes);
        say!(kk: "жүктеу керек: {need:.2} ГБ", ru: "загрузить: {need:.2} ГБ", en: "to download: {need:.2} GB");
        confirm(bytes, self.o)?;
        self.supply = Some(supply);
        Ok(())
    }

    fn bring(&self, branch: TileId) -> Result<()> {
        batch::room_for(&self.b.dir, &self.o.reserve, 0)?;
        Ok(self.supply()?.bring(&self.job(branch))?)
    }

    fn finish(&self, branch: TileId) -> Vec<Cell> {
        let s = self.supply.as_ref();
        s.map(|s| s.finish(&self.job(branch))).unwrap_or_default()
    }
}

pub fn pictures(data: &Path, o: &Pictures) -> Result<()> {
    let (reduced, size) = match o.detail {
        Points::M160 => (16, 750),
        Points::M80 => (8, 1500),
        Points::M40 => (4, 3000),
    };
    let source = dataengine::builtin_source(WORLD_S2).context(WORLD_S2)?;
    let detail = named(o.detail);
    let b = bench(data, &o.work, &format!("pictures-{detail}"))?;
    let of = Collection::WorldCover;
    let want: Vec<Cell> = chosen(&b.list(of)?, &o.work)?.into_iter().collect();
    let sheets = b.plan(of, reduced, &want, &o.work)?;
    let full: u64 = sheets.values().map(Sheet::bytes).sum();
    let (n, all, made) = (
        sheets.len(),
        gb(full),
        gb((full as f64 * PICTURES_GROW) as u64),
    );
    say!(
        kk: "Sentinel-2 суреттері, {detail}: {n} парақ, барлығы {all:.2} ГБ, дайын файл шамамен {made:.1} ГБ",
        ru: "снимки Sentinel-2, {detail}: листов {n}, всего {all:.2} ГБ, готовый файл — около {made:.1} ГБ",
        en: "pictures of Sentinel-2, {detail}: {n} sheets, {all:.2} GB in all, the finished file takes about {made:.1} GB");
    println!("  {}: {}", source.license.id, source.license.attribution);
    if o.work.plan {
        return Ok(());
    }
    batch::room_for(
        &b.dir,
        &o.work.reserve,
        (full as f64 * PICTURES_GROW) as u64,
    )?;
    let mut h = blake3::Hasher::new();
    for (c, s) in &sheets {
        h.update(format!("{c:?} {}\n", s.etag).as_bytes());
    }
    let mut feed = Feeder {
        b: &b,
        o: &o.work,
        sheets: &sheets,
        kind: (of, reduced),
        supply: None,
    };
    let later = mosaic::Later {
        sheets: sheets
            .keys()
            .map(|c| (*c, path_of(&b, reduced, *c)))
            .collect(),
        reduced,
        size,
    };
    let options = mosaic::Options {
        max_zoom: None,
        within: Vec::new(),
        threads: o.work.jobs.into(),
    };
    let (began, mut last) = (Instant::now(), 0);
    let mut first = None;
    let mut told = |done: usize, all: usize| {
        let from = *first.get_or_insert(done);
        let percent = done * 100 / all.max(1);
        if percent != last {
            last = percent;
            let gone = began.elapsed().as_secs_f64() / 60.0;
            let left = gone * (all - done) as f64 / (done - from).max(1) as f64;
            say!(
                kk: "  {percent} %, шамамен {left:.0} мин қалды", ru: "  {percent} %, осталось около {left:.0} мин",
                en: "  {percent} %, about {left:.0} min left");
        }
    };
    let input = mosaic::Input::Later {
        sheets: later,
        id: format!("{reduced} {}", h.finalize()),
        feed: &mut feed,
    };
    let made = mosaic::make(&source, input, &o.to, &options, &mut told)?;
    crate::pictures::report(&o.to, &made);
    Ok(())
}

fn path_of(b: &Bench, reduced: usize, c: Cell) -> PathBuf {
    supply::path(&b.dir.join("sheets"), (Collection::WorldCover, reduced), c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangles_are_checked() {
        assert_eq!(rectangle("5,44,11.5,48"), Ok([5.0, 44.0, 11.5, 48.0]));
        assert_eq!(rectangle("-17,28,-16,29"), Ok([-17.0, 28.0, -16.0, 29.0]));
        for bad in [
            "",
            "1,2,3",
            "11,44,5,48",
            "5,44,11,95",
            "5,44,11,x",
            "5,NaN,6,7",
        ] {
            assert!(rectangle(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_place_is_chosen_by_name_or_by_a_rectangle() {
        let mut all: Vec<Cell> = (-180..180)
            .flat_map(|w| (-90..90).map(move |s| (w, s)))
            .collect();
        all.retain(|c| *c != (9, 47)); // The source has nothing here.
        let work = |only: &[&str], bbox: &[[f64; 4]]| Work {
            only: only.iter().map(|s| (*s).to_owned()).collect(),
            bbox: bbox.to_vec(),
            plan: false,
            confirm_mb: None,
            speed: None,
            work: None,
            reserve: Vec::new(),
            downloads: 1,
            jobs: 1,
        };
        let of = |only: &[&str], bbox: &[[f64; 4]]| chosen(&all, &work(only, bbox));
        // The poles are not on the map.
        assert_eq!(of(&[], &[]).unwrap().len(), 360 * 172 - 1);
        assert_eq!(
            of(&[], &[[7.2, 45.0, 8.0, 46.5]]).unwrap(),
            [(7, 45), (7, 46)].into()
        );
        let l = of(&["liechtenstein"], &[]).unwrap();
        assert!(
            l.contains(&(9, 46)) && !l.contains(&(9, 47)) && l.len() < 6,
            "{l:?}"
        );
        assert!(of(&["atlantis"], &[]).is_err());
        assert!(of(&[], &[[9.1, 47.1, 9.2, 47.2]]).is_err());
    }

    #[test]
    fn nothing_new_is_begun_after_a_failure() {
        let seen = AtomicUsize::new(0);
        let items: Vec<usize> = (0..100).collect();
        let all = parallel(1, &items, |n| {
            seen.fetch_add(1, Relaxed);
            ensure!(*n < 3, "no");
            Ok(())
        });
        assert!(all.is_err() && seen.load(Relaxed) == 4);
        assert!(parallel(4, &items, |_| Ok(())).is_ok());
    }
}
