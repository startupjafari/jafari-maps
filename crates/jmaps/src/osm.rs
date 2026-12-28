//! `jmaps osm update`: brings the map of a region up to date with the daily
//! changes of OpenStreetMap, without a new download of the extract.
//!
//! The new extract is a new version next to the old one, which stays as it
//! is; it gets its name only when it is complete. Building the dataset, its
//! activation and the package are those of `build` and `package create`.

use crate::data::{self, Build, Part};
use crate::package::{self, Package};
use anyhow::{Context, Result, anyhow, bail, ensure};
use clitext::{say, tr};
use geobuild::manifest;
use geobuild::split::{Cut, Inside};
use geosource::fetch::{self, FetchError};
use geosource::osc::{self, State, Tally, stream};
use geosource::pbf::{Header, PbfFile};
use geosource::{outlines, registry};
use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(clap::Subcommand)]
pub enum Osm {
    /// Apply the daily changes since the extract of a region, build its map
    /// again and make it current. After a break the same command goes on.
    Update(Update),
}

#[derive(clap::Args)]
pub struct Update {
    pub region: String,
    /// Take the changes from this directory and open no connection. It has
    /// the files as the source has them: `000/005/217.osc.gz` and
    /// `000/005/217.state.txt`.
    #[arg(long, value_name = "DIR")]
    pub from: Option<PathBuf>,
    /// Accept a download of up to this many megabytes. Larger plans than
    /// 100 MB are refused without it.
    #[arg(long, value_name = "MB")]
    pub confirm_mb: Option<u64>,
    /// Only make the new extract.
    #[arg(long, conflicts_with_all = ["package", "no_activate"])]
    pub no_build: bool,
    /// Do not make the built version the current one.
    #[arg(long)]
    pub no_activate: bool,
    /// Write a signed update here (.jmp) for servers that have the version
    /// that was current before.
    #[arg(long, value_name = "FILE", requires = "key")]
    pub package: Option<PathBuf>,
    #[arg(long, env = "JMAPS_PACKAGE_KEY")]
    pub key: Option<PathBuf>,
}

pub fn run(data: &Path, o: &Osm, may_connect: impl Fn() -> Result<()>) -> Result<()> {
    let Osm::Update(o) = o;
    let region = data::known(&o.region)?;
    if let Some(p) = &o.package {
        // Not after an hour of work.
        ensure!(!p.exists(), package::exists(p));
    }
    let id = region.id;
    let root = data.join("sources/osm").join(id);
    let base = data::newest_source(data, region.id)?;
    let lock = File::create(root.join(".update.lock"))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => bail!(tr!(
            kk: "{id} картасын басқа команда жаңартып жатыр",
            ru: "карту {id} уже обновляет другая команда",
            en: "another command is updating the map of {id}")),
        Err(TryLockError::Error(e)) => return Err(e.into()),
    }
    let file = data::pbf_path(data, region.id, &base);
    let header = PbfFile::open(&file)
        .with_context(|| file.display().to_string())?
        .header;
    let changes = match &o.from {
        Some(dir) => brought(dir, &header)?,
        None => {
            may_connect()?;
            download(data, &header, o.confirm_mb)?
        }
    };
    let version = match changes.last() {
        None => {
            say!(
                kk: "{id} {base}: жаңа өзгеріс жоқ", ru: "{id} {base}: новых изменений нет",
                en: "{id} {base}: there are no new changes");
            base
        }
        Some((last, _)) => {
            let version = after(&base, last);
            make(&root, region, &file, &version, *last, &changes)?;
            version
        }
    };
    if o.no_build {
        return Ok(());
    }
    build(data, region.id, &version, o)
}

/// Versions are dates and sorted by name; the date of an extract may be a day
/// ahead of its data.
fn after(base: &str, last: &State) -> String {
    let day = osc::day(last.timestamp);
    if day.as_str() > base {
        day
    } else {
        format!("{base}.{}", last.sequence)
    }
}

type Changes = Vec<(State, PathBuf)>;

fn missing(n: i64) -> anyhow::Error {
    let place = osc::place(n).unwrap_or_default();
    anyhow!(tr!(
        kk: "{n} нөмірлі өзгерістер ({place}) жоқ. Олар түсіп қалса, карта қате болар еді, сондықтан ештеңе өзгертілмеді",
        ru: "нет изменений номер {n} ({place}). Без них карта была бы неверной, поэтому ничего не изменено",
        en: "changes number {n} ({place}) are missing. Without them the map would be wrong, so nothing was changed"))
}

/// Changes in a directory.
fn brought(dir: &Path, header: &Header) -> Result<Changes> {
    let state = |n: i64| -> Result<Option<State>> {
        let place = osc::place(n).ok_or_else(|| missing(n))?;
        let path = dir.join(format!("{place}.state.txt"));
        let name = || path.display().to_string();
        match path.metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            m => ensure!(m.with_context(name)?.len() <= 4096, name()),
        }
        let text = std::fs::read_to_string(&path).with_context(name)?;
        let s = State::parse(&text).with_context(|| {
            let path = name();
            tr!(kk: "{path}: күй файлы емес", ru: "{path}: это не файл состояния", en: "{path}: not a state file")
        })?;
        Ok(Some(s))
    };
    let last = newest(dir)?.with_context(|| {
        let dir = dir.display();
        tr!(
            kk: "{dir} ішінде өзгерістер жоқ: 000/005/217.state.txt түріндегі файлдар күтілген",
            ru: "в {dir} нет изменений: ожидаются файлы вида 000/005/217.state.txt",
            en: "no changes in {dir}: files like 000/005/217.state.txt are expected")
    })?;
    let last = state(last)?.ok_or_else(|| missing(last))?;
    let list = stream::needed(header, last, state, missing)?;
    let file = |s: State| {
        let place = osc::place(s.sequence).unwrap_or_default();
        let path = dir.join(format!("{place}.osc.gz"));
        ensure!(path.is_file(), missing(s.sequence));
        Ok((s, path))
    };
    list.into_iter().map(file).collect()
}

/// The largest number of a state in a directory.
fn newest(dir: &Path) -> Result<Option<i64>> {
    let part = |name: &str| {
        let fine = name.len() == 3 && name.bytes().all(|b| b.is_ascii_digit());
        fine.then(|| name.parse::<i64>().ok()).flatten()
    };
    let list = |dir: &Path, suffix: &str| -> Result<Vec<(i64, PathBuf)>> {
        let mut out = Vec::new();
        for e in std::fs::read_dir(dir).with_context(|| dir.display().to_string())? {
            let e = e?;
            let name = e.file_name();
            let n = name.to_str().and_then(|n| part(n.strip_suffix(suffix)?));
            out.extend(n.map(|n| (n, e.path())));
        }
        out.sort_unstable_by(|a, b| b.cmp(a));
        Ok(out)
    };
    for (a, dir) in list(dir, "")? {
        for (b, dir) in list(&dir, "")? {
            if let Some((c, _)) = list(&dir, ".state.txt")?.first() {
                return Ok(Some((a * 1000 + b) * 1000 + c));
            }
        }
    }
    Ok(None)
}

/// Downloads what the extract needs. The changes are of the whole world, so
/// they are kept for the other regions.
fn download(data: &Path, header: &Header, confirm_mb: Option<u64>) -> Result<Changes> {
    let client = fetch::Client::default();
    let last = stream::latest(&client)?;
    let state = |n| Ok(Some(stream::state(&client, n)?));
    let list = stream::needed(header, last, state, missing)?;
    let plans = (list.iter())
        .map(|s| stream::plan(&client, s.sequence))
        .collect::<Result<Vec<_>, _>>()?;
    let bytes: u64 = plans.iter().map(fetch::Plan::bytes).sum();
    let (days, size) = (plans.len(), bytes as f64 / 1e6);
    if days > 0 {
        say!(
            kk: "OpenStreetMap өзгерістері: {days} күн, {size:.0} МБ, ODbL-1.0",
            ru: "изменения OpenStreetMap: дней — {days}, {size:.0} МБ, ODbL-1.0",
            en: "changes of OpenStreetMap: {days} days, {size:.0} MB, ODbL-1.0");
    }
    // One question for all days, and none for those that are here.
    let absent = |p: &&fetch::Plan| {
        let name = p.dir(data).join(&p.files[0].name);
        name.metadata().map_or(0, |m| m.len()) != p.bytes()
    };
    let need: u64 = plans.iter().filter(absent).map(fetch::Plan::bytes).sum();
    let confirmed = confirm_mb.map(|m| m.saturating_mul(1_000_000));
    if need > fetch::FREE_LIMIT && confirmed.is_none_or(|c| c < need) {
        return Err(FetchError::NeedsConfirmation { bytes: need }.into());
    }
    let mut out = Changes::new();
    for (s, p) in list.into_iter().zip(&plans) {
        let progress = data::percent(p.bytes());
        let dir = fetch::download(&client, p, data, Some(p.bytes()), &progress)?;
        out.push((s, dir.join(stream::file_name(s.sequence))));
    }
    Ok(out)
}

/// Where a region has its data, by the rule that `jmaps world split` cuts by.
fn inside(region: &registry::Region) -> Result<Inside> {
    let cut = |r: &registry::Region| Cut {
        name: r.file_stem().into(),
        outline: outlines::limits(r.id).to_vec(),
        last: r.file_stem() != r.id,
    };
    ensure!(
        !outlines::limits(region.id).is_empty(),
        crate::world::not_a_part(region.id)
    );
    // The others matter to one that has them inside of its outline.
    let mut cuts = vec![cut(region)];
    if cuts[0].last {
        let others = registry::COUNTRIES.iter().filter(|r| r.id != region.id);
        cuts.extend(others.map(cut));
    }
    Ok(Inside::new(&cuts, 0))
}

fn make(
    root: &Path,
    region: &registry::Region,
    base: &Path,
    version: &str,
    last: State,
    changes: &[(State, PathBuf)],
) -> Result<()> {
    let ready = root.join(version);
    // What is there is not a complete extract, or it would be the newest.
    ensure!(!ready.exists(), package::exists(&ready));
    // Left by a run that was stopped; the lock says that nobody uses it.
    let work = root.join(".update");
    if work.exists() {
        std::fs::remove_dir_all(&work)?;
    }
    let dir = work.join(version);
    std::fs::create_dir_all(&dir)?;
    let size = |p: &Path| p.metadata().map(|m| m.len());
    // Changes are kept unpacked for the time of the work.
    let mut need = size(base)?.saturating_mul(2);
    for (_, c) in changes {
        need = need.saturating_add(size(c)?.saturating_mul(3));
    }
    fetch::check_space(&work, need)?;
    let name = format!("{}-{version}.osm.pbf", region.file_stem());
    let shown = Mutex::new(String::new());
    let progress = |step: &str, f: f32| {
        let mut l = shown.lock().unwrap_or_else(|e| e.into_inner());
        let line = format!("  {:3.0}% {step}", f * 100.0);
        if *l != line {
            eprintln!("{line}");
            *l = line;
        }
    };
    let inside = inside(region)?;
    let files: Vec<PathBuf> = changes.iter().map(|c| c.1.clone()).collect();
    let started = std::time::Instant::now();
    let done = osc::apply(&osc::Apply {
        base,
        changes: &files,
        out: &dir.join(&name),
        work: &work,
        header: &Header {
            writing_program: Some("jafari-maps".into()),
            replication_timestamp: Some(last.timestamp),
            replication_sequence: Some(last.sequence),
            replication_url: Some(stream::STREAM.into()),
        },
        inside: &|c| inside.contains(c),
        limits: osc::Limits::default(),
        progress: &progress,
    })?;
    fetch::record_made(&registry::OSM, region.id, version, &name, &dir)?;
    std::fs::rename(&dir, &ready)?;
    std::fs::remove_dir_all(&work)?;

    let (id, days, number) = (region.id, changes.len(), last.sequence);
    let (time, size) = (started.elapsed().as_secs_f64(), done.bytes as f64 / 1e6);
    say!(
        kk: "{id} {version}: {days} күннің өзгерістері қосылды, соңғысы {number} нөмірлі; {size:.1} МБ, {time:.0} с",
        ru: "{id} {version}: применены изменения за дни — {days}, последний номер {number}; {size:.1} МБ за {time:.0} с",
        en: "{id} {version}: changes of {days} days applied, the last is number {number}; {size:.1} MB in {time:.0} s");
    let line = |what: String, t: Tally| {
        let (before, after, updated) = (t.before, t.after, t.updated);
        say!(
            kk: "  {what}: {before} → {after}, өзгергені мен жаңасы {updated}",
            ru: "  {what}: {before} → {after}, изменённых и новых {updated}",
            en: "  {what}: {before} → {after}, changed and new {updated}");
    };
    line(tr!(kk: "нүктелер", ru: "точки", en: "nodes"), done.nodes);
    line(tr!(kk: "жолдар", ru: "линии", en: "ways"), done.ways);
    line(
        tr!(kk: "қатынастар", ru: "отношения", en: "relations"),
        done.relations,
    );
    let (nodes, ways) = (done.nodes_missing, done.ways_missing);
    if nodes + ways > 0 {
        say!(
            kk: "  шекарадан тыс белгісіз нысандар: нүкте {nodes}, жол {ways}. Олардың саны өссе, жаңа толық үзінді әкеліңіз",
            ru: "  неизвестных объектов за границей региона: точек {nodes}, линий {ways}. Если их становится больше, привезите свежую полную выгрузку",
            en: "  unknown objects outside of the region: {nodes} nodes, {ways} ways. When there are more of them each time, bring a new whole extract");
    }
    Ok(())
}

fn build(data: &Path, region: &str, version: &str, o: &Update) -> Result<()> {
    let dir = data::region_dir(data, region)?;
    let old = data::current(&dir);
    let m = match &old {
        Some(v) => Some(manifest::read(&dir.join(data::plain(v)?))?),
        None => None,
    };
    if manifest::read(&dir.join(version)).is_err() {
        // As the one in use: a part that it lacks was left out on purpose.
        let lacks = |f: &str| m.as_ref().is_some_and(|m| !m.files.contains_key(f));
        let parts = [Part::Search, Part::Routing];
        data::build(
            data,
            &Build {
                region: region.into(),
                version: Some(version.into()),
                name: None,
                only: Vec::new(),
                skip: parts.into_iter().filter(|p| lacks(p.file())).collect(),
                without: Vec::new(),
                world: (m.as_ref())
                    .is_some_and(|m| m.files.contains_key(geobuild::territory::FILE)),
                no_activate: o.no_activate,
                max_zoom: m.as_ref().map_or(14, |m| m.max_zoom),
                terrain_zoom: 11,
            },
        )?;
    } else if !o.no_activate && old.as_deref() != Some(version) {
        manifest::set_current(&dir, version)?;
    }
    if let (Some(out), Some(key)) = (&o.package, &o.key) {
        package::run(
            data,
            Package::Create {
                region: region.into(),
                version: Some(version.into()),
                base: old.filter(|v| v != version),
                plain: false,
                files: None,
                area: None,
                key: key.clone(),
                out: out.clone(),
            },
        )?;
    }
    Ok(())
}
