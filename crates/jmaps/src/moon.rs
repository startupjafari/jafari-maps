//! `jmaps moon`: the datasets of another body, from open archives to a map.

use crate::data::{self, plain};
use anyhow::{Context, Result, ensure};
use clitext::{lang, say, tr};
use geobuild::manifest::{self, SourceRecord};
use geocore::Frame;
use geocore::body::{Body, MOON};
use geoformat::{Container, FileKind};
use planet::build::extend::{Addition, extend};
use planet::build::recipe::{self, Options, Shelf};
use planet::build::{file_name, layer_file, layers, verify_raster};
use planet::catalog::{self, Layer, Tier};
use planet::check::{self, State};
use planet::fetch as load;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tilepack::grid::Grids;

/// The body of these commands. The rest of this file asks for it only here.
const BODY: &Body = &MOON;
const NAMES: [&str; 3] = ["Ай", "Луна", "Moon"];

#[derive(clap::Args)]
pub struct Moon {
    /// Directory with the files of the archives; `<data>/sources/moon` by
    /// default.
    #[arg(long, global = true, value_name = "DIR", env = "JMAPS_MOON_SOURCES")]
    sources: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(clap::Subcommand)]
enum Command {
    /// What would be downloaded and how large it is; nothing is downloaded.
    Plan(Choice),
    /// Download maps and tables of the Moon from the archives of NASA, USGS
    /// and the IAU. After a break the same command goes on.
    Fetch(Fetch),
    /// Take files of a product that were brought here by hand, after a check
    /// of their sums.
    Import(Import),
    /// Build heights, layers, names and search out of the sources and make
    /// the dataset the current one. After a break the same command goes on.
    Build(Build),
    /// Check the sources and the built dataset, whichever is here: sums,
    /// heights, layers, search.
    Check(Check),
    /// Write tiles, numbers or relief of the dataset for other programs. The
    /// ending of the file says what: .pmtiles, .mbtiles, .tif, .zip (3D Tiles).
    Export(Export),
    /// Add a file of another program to the dataset: tiles (.pmtiles,
    /// .mbtiles), a GeoTIFF or 3D Tiles (.zip). It becomes a new version; the
    /// one before stays as it is.
    Add(Add),
    /// List the layers of the current dataset: source, resolution, license.
    Layers(List),
}

#[derive(clap::Args)]
struct Choice {
    /// How much: small is the whole Moon roughly, up to 600 MB; standard adds
    /// mosaics of about 100 m, full adds local pictures and heights.
    #[arg(long, default_value = "small", value_parser = tier)]
    tier: Tier,
    /// Only for these layers.
    #[arg(long = "layer", value_name = "LAYER", value_delimiter = ',', value_parser = layer)]
    layers: Vec<Layer>,
}

#[derive(clap::Args)]
struct Fetch {
    #[command(flatten)]
    choice: Choice,
    /// Accept a download of up to this many megabytes. Larger plans than
    /// 100 MB are refused without it.
    #[arg(long, value_name = "MB")]
    confirm_mb: Option<u64>,
}

#[derive(clap::Args)]
struct Import {
    /// Product, as `jmaps moon plan` names it.
    product: String,
    #[arg(required = true)]
    files: Vec<PathBuf>,
}

#[derive(clap::Args)]
struct Check {
    /// This version of the dataset instead of the current one.
    #[arg(long)]
    version: Option<String>,
}

#[derive(clap::Args)]
struct Build {
    /// How much: small is the whole Moon roughly, up to 600 MB; standard adds
    /// mosaics of about 100 m, full adds local pictures and heights.
    #[arg(long, default_value = "small", value_parser = tier)]
    tier: Tier,
    /// Version of the dataset; by default the date of today.
    #[arg(long)]
    version: Option<String>,
    /// Directory for unfinished files, best on a fast disk.
    #[arg(long, value_name = "DIR")]
    work: Option<PathBuf>,
    /// The deepest zoom of the heights; by default as deep as the sources go.
    #[arg(long, value_name = "ZOOM", value_parser = clap::value_parser!(u8).range(4..=13))]
    terrain_zoom: Option<u8>,
    /// Do not make the new version the current one.
    #[arg(long)]
    no_activate: bool,
}

#[derive(clap::Args)]
struct Export {
    /// Layer, as `jmaps moon layers` names it, or `terrain`.
    what: String,
    /// File to write.
    to: PathBuf,
    /// This version of the dataset instead of the current one.
    #[arg(long)]
    version: Option<String>,
    /// Part of the body for tiles: main, north or south.
    #[arg(long, default_value = "main", value_parser = frame)]
    frame: Frame,
    /// Columns of the GeoTIFF.
    #[arg(long, default_value_t = 5760, value_parser = clap::value_parser!(u32).range(256..=131_072))]
    width: u32,
    /// West, south, east and north in degrees, for 3D Tiles and GeoTIFF.
    #[arg(long, value_name = "W,S,E,N", value_parser = area, allow_hyphen_values = true)]
    area: Option<Area>,
    /// How many times 3D Tiles are halved at most.
    #[arg(long, default_value_t = 6, value_parser = clap::value_parser!(u8).range(0..=16))]
    levels: u8,
}

#[derive(clap::Args)]
struct Add {
    /// One file; of tiles up to three, for main, north and south.
    #[arg(required = true, num_args = 1..=3)]
    files: Vec<PathBuf>,
    /// What the layer is: a file with one entry of `layers.json`. Needed for
    /// tiles and GeoTIFF.
    #[arg(long, value_name = "FILE", required_unless_present = "models")]
    about: Option<PathBuf>,
    /// Name of a set of 3D Tiles.
    #[arg(
        long,
        value_name = "NAME",
        requires = "source",
        conflicts_with = "about"
    )]
    models: Option<String>,
    /// Source of the set, as the registry of licenses names it.
    #[arg(long)]
    source: Option<String>,
    /// Version of the new dataset.
    #[arg(long)]
    version: String,
    /// Parts of the body in the order of the files: main, north, south.
    #[arg(long, value_delimiter = ',', default_value = "main", value_parser = frame)]
    frames: Vec<Frame>,
    /// Directory for unfinished files, best on a fast disk.
    #[arg(long, value_name = "DIR")]
    work: Option<PathBuf>,
    /// Do not make the new version the current one.
    #[arg(long)]
    no_activate: bool,
}

#[derive(clap::Args)]
struct List {
    /// `layers.json` as it is, for programs.
    #[arg(long)]
    json: bool,
}

fn tier(s: &str) -> Result<Tier, String> {
    s.parse().map_err(|_| "small, standard, full".to_owned())
}

/// West, south, east, north.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Area([f64; 4]);

fn area(s: &str) -> Result<Area, String> {
    let all: Vec<f64> = (s.split(','))
        .map_while(|n| n.trim().parse().ok())
        .collect();
    match all[..] {
        [w, s_, e, n]
            if s.split(',').count() == 4
                && (-180.0..=180.0).contains(&w)
                && w < e
                && e <= 180.0
                && (-90.0..=90.0).contains(&s_)
                && s_ < n
                && n <= 90.0 =>
        {
            Ok(Area([w, s_, e, n]))
        }
        _ => Err("W,S,E,N: -180 ≤ W < E ≤ 180, -90 ≤ S < N ≤ 90".to_owned()),
    }
}

fn frame(s: &str) -> Result<Frame, String> {
    Frame::by_id(s).ok_or_else(|| "main, north, south".to_owned())
}

fn layer(s: &str) -> Result<Layer, String> {
    s.parse().map_err(|_| {
        let all: Vec<&str> = Layer::ALL.iter().map(|l| l.id()).collect();
        all.join(", ")
    })
}

pub fn run(data: &Path, o: &Moon, may_connect: impl Fn() -> Result<()>) -> Result<()> {
    let sources = match &o.sources {
        Some(s) => s.clone(),
        None => data.join("sources").join(BODY.id),
    };
    match &o.command {
        Command::Plan(c) => plan(&sources, c),
        Command::Fetch(f) => {
            may_connect()?;
            fetch(&sources, f)
        }
        Command::Import(i) => import(&sources, i),
        Command::Build(b) => build(data, &sources, b),
        Command::Check(c) => check(data, &sources, c),
        Command::Export(e) => export(data, e),
        Command::Add(a) => add(data, a),
        Command::Layers(l) => list(data, l),
    }
}

/// Of the words of the program, not of the archives.
fn mb(bytes: u64) -> String {
    let unit = tr!(kk: "МБ", ru: "МБ", en: "MB");
    format!("{:.1} {unit}", bytes as f64 / 1e6)
}

/// One line for each file, and one for each tenth of it when it is long.
fn told() -> impl Fn(&str, f32) + Sync {
    let last = Mutex::new((String::new(), 0));
    move |name: &str, part: f32| {
        let tenth = (part * 10.0) as u8;
        let mut l = last.lock().unwrap_or_else(|e| e.into_inner());
        if l.0 != name {
            eprintln!("{name}");
            *l = (name.to_owned(), 0);
        }
        if tenth > l.1 {
            l.1 = tenth;
            eprintln!("  {}%", u32::from(tenth) * 10);
        }
    }
}

fn chosen(c: &Choice) -> Result<Vec<&'static catalog::Product>> {
    let list = catalog::select(BODY.id, c.tier, &c.layers);
    ensure!(
        !list.is_empty(),
        tr!(
            kk: "бұл деңгейде мұндай қабат жоқ",
            ru: "на этой ступени такого слоя нет",
            en: "this tier has no such layer")
    );
    Ok(list)
}

/// Product, size, resolution, terms.
fn show(plan: &load::Plan) {
    for i in &plan.items {
        let p = i.product;
        let state = if i.missing == 0 {
            tr!(kk: "бар", ru: "есть", en: "here")
        } else {
            mb(i.missing)
        };
        println!("{}: {}, {} — {state}", p.id, p.layer, mb(i.bytes()));
        if let Some(s) = p.source() {
            println!("  {} — {}", s.attribution, s.license);
        }
        if let Some(r) = p.resolution_m {
            say!(kk: "  қадамы {r:.0} м", ru: "  шаг {r:.0} м", en: "  step {r:.0} m");
        }
    }
    let (n, all, left) = (plan.items.len(), mb(plan.bytes()), mb(plan.missing()));
    say!(
        kk: "өнім: {n}, барлығы {all}, жүктелетіні {left}",
        ru: "продуктов {n}, всего {all}, загрузить осталось {left}",
        en: "{n} products, {all} in all, {left} to download");
}

fn plan(sources: &Path, c: &Choice) -> Result<()> {
    // Sizes of the catalog: a plan needs no network.
    show(&load::plan(None, sources, &chosen(c)?)?);
    Ok(())
}

fn fetch(sources: &Path, o: &Fetch) -> Result<()> {
    let client = load::client();
    let plan = load::plan(Some(&client), sources, &chosen(&o.choice)?)?;
    show(&plan);
    let last = Mutex::new((String::new(), 0));
    let progress = |p: &catalog::Product, done: u64, all: u64| {
        let tenth = done * 10 / all.max(1);
        let mut l = last.lock().unwrap_or_else(|e| e.into_inner());
        if l.0 != p.id {
            eprintln!("{}", p.id);
            *l = (p.id.to_owned(), 0);
        }
        if tenth > l.1 {
            l.1 = tenth;
            eprintln!("  {}%", tenth * 10);
        }
    };
    let confirmed = o.confirm_mb.map(|m| m.saturating_mul(1_000_000));
    load::fetch(&client, sources, &plan, confirmed, &progress)
}

fn import(sources: &Path, o: &Import) -> Result<()> {
    let id = &o.product;
    let product = catalog::product(id)
        .filter(|p| p.body == BODY.id)
        .with_context(|| {
            tr!(
                kk: "{id:?} өнімі белгісіз; `jmaps moon plan --tier full` қараңыз",
                ru: "неизвестный продукт {id:?}; список — `jmaps moon plan --tier full`",
                en: "unknown product {id:?}; see `jmaps moon plan --tier full`")
        })?;
    planet::build::bring(sources, product, &o.files)?;
    say!(kk: "{id}: файлдар қабылданды", ru: "{id}: файлы приняты", en: "{id}: files are accepted");
    Ok(())
}

/// Products that are here, whole or not.
fn check_sources(sources: &Path, up_to: Tier) -> Result<()> {
    let mut bad = Vec::new();
    let (mut whole, mut part) = (0, 0);
    for p in catalog::select(BODY.id, up_to, &[]) {
        if !check::dir(sources, p).is_dir() {
            continue;
        }
        let files = check::product(sources, p)?;
        let mut missing = false;
        for (f, state) in &files {
            match state {
                State::Whole(_) => {}
                State::Missing => missing = true,
                State::Damaged(why) => bad.push(format!("{}/{}: {why}", p.id, f.name)),
            }
        }
        if missing {
            part += 1;
            let id = p.id;
            say!(kk: "{id}: толық емес", ru: "{id}: загружен не весь", en: "{id}: not complete");
        } else {
            whole += 1;
        }
    }
    say!(
        kk: "бастапқы өнімдер: толық {whole}, толық емес {part}",
        ru: "исходные продукты: полных {whole}, неполных {part}",
        en: "products of the sources: {whole} complete, {part} not");
    let list = bad.join("\n");
    ensure!(
        bad.is_empty(),
        tr!(kk: "бүлінген файлдар:\n{list}", ru: "повреждённые файлы:\n{list}", en: "damaged files:\n{list}")
    );
    Ok(())
}

fn check(data: &Path, sources: &Path, o: &Check) -> Result<()> {
    let built =
        o.version.is_some() || data::current(&data.join("datasets").join(BODY.id)).is_some();
    ensure!(
        built || sources.is_dir(),
        tr!(
            kk: "тексеретін ештеңе жоқ: не дерек, не карта",
            ru: "проверять нечего: нет ни источников, ни карты",
            en: "there is nothing to check: no sources and no map")
    );
    if sources.is_dir() {
        check_sources(sources, Tier::Full)?;
    }
    if built {
        check_dataset(&dataset(data, o.version.as_deref())?)?;
    }
    Ok(())
}

fn build(data: &Path, sources: &Path, o: &Build) -> Result<()> {
    let version = match &o.version {
        Some(v) => plain(v)?.to_owned(),
        None => manifest::now()[..10].replace('-', ""),
    };
    let from = sources.display();
    ensure!(
        sources.is_dir(),
        tr!(
            kk: "{from} каталогы жоқ: алдымен `jmaps moon fetch` немесе `jmaps moon import`",
            ru: "нет каталога {from}: сначала `jmaps moon fetch` или `jmaps moon import`",
            en: "there is no {from}: first `jmaps moon fetch` or `jmaps moon import`")
    );
    // A map is made only of files that are what the catalog says.
    check_sources(sources, o.tier)?;
    let science = planet::science::collect(&Shelf::of(sources, o.tier)?, BODY)?;
    let options = Options {
        body: BODY,
        names: NAMES,
        sources,
        tier: o.tier,
        datasets: &data.join("datasets"),
        work: o.work.as_deref(),
        version: &version,
        terrain_zoom: o.terrain_zoom,
        activate: !o.no_activate,
    };
    let (dir, m) = recipe::build(&options, science, &told())?;
    for (name, f) in &m.files {
        println!("  {name} {}", mb(f.bytes));
    }
    let (n, size) = (m.files.len(), mb(m.files.values().map(|f| f.bytes).sum()));
    let dir = dir.display();
    say!(
        kk: "{version} нұсқасы дайын: {n} файл, {size}, {dir}",
        ru: "версия {version} готова: файлов {n}, {size}, {dir}",
        en: "version {version} is ready: {n} files, {size}, {dir}");
    Ok(())
}

fn dataset(data: &Path, version: Option<&str>) -> Result<PathBuf> {
    let root = data.join("datasets").join(BODY.id);
    let version = match version {
        Some(v) => plain(v)?.to_owned(),
        None => data::current(&root).with_context(|| {
            tr!(
                kk: "Ай картасы әлі жиналмаған: `jmaps moon build`",
                ru: "карта Луны ещё не собрана: `jmaps moon build`",
                en: "the map of the Moon is not built yet: `jmaps moon build`")
        })?,
    };
    Ok(root.join(version))
}

fn ending(path: &Path) -> String {
    let e = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    e.to_ascii_lowercase()
}

/// Heights, or the numbers of a layer.
fn numbers(dir: &Path, what: &str) -> Result<Grids> {
    let mut scale = (1.0, 0.0);
    let mut stem = None;
    if what != layers::TERRAIN {
        let v = described(dir, what)?.values.with_context(|| {
            tr!(
                kk: "{what} қабатында сандар жоқ, тек сурет бар",
                ru: "у слоя {what} нет чисел, только картинка",
                en: "the layer {what} has no numbers, only pictures")
        })?;
        scale = (v.scale, v.offset);
        stem = v.from.is_none().then_some(what);
    }
    let file = |f| match stem {
        Some(id) => layer_file(id, f, "values.jgf"),
        None => file_name("terrain", f, "jgf"),
    };
    let all = Frame::ALL.map(|f| (f, dir.join(file(f))));
    let there: Vec<(Frame, &Path)> = (all.iter())
        .filter(|(_, p)| p.exists())
        .map(|(f, p)| (*f, p.as_path()))
        .collect();
    Ok(Grids::open(BODY, &there, scale)?)
}

fn described(dir: &Path, id: &str) -> Result<layers::Info> {
    let all = layers::read(&dir.join(layers::FILE))?;
    all.into_iter().find(|l| l.id == id).with_context(|| {
        tr!(
            kk: "{id:?} қабаты жоқ; `jmaps moon layers` қараңыз",
            ru: "нет слоя {id:?}; список — `jmaps moon layers`",
            en: "there is no layer {id:?}; see `jmaps moon layers`")
    })
}

fn export(data: &Path, o: &Export) -> Result<()> {
    let dir = dataset(data, o.version.as_deref())?;
    let (what, to) = (&o.what, &o.to);
    let shown = to.display();
    ensure!(
        !to.exists(),
        tr!(kk: "{shown} файлы бар ғой", ru: "файл {shown} уже есть", en: "{shown} exists already")
    );
    let Area(area) = o.area.unwrap_or(Area([-180.0, -90.0, 180.0, 90.0]));
    match ending(to).as_str() {
        kind @ ("pmtiles" | "mbtiles") => {
            let l = described(&dir, what)?;
            let frame = o.frame.id();
            ensure!(
                l.frames.contains_key(frame),
                tr!(
                    kk: "{what} қабатында {frame} бөлігі жоқ",
                    ru: "у слоя {what} нет части {frame}",
                    en: "the layer {what} has no part {frame}")
            );
            let from = dir.join(layer_file(what, o.frame, "pmtiles"));
            if kind == "pmtiles" {
                std::fs::copy(from, to)?;
            } else {
                tilepack::mbtiles::from_pmtiles(&from, to)?;
            }
        }
        "tif" | "tiff" => {
            tilepack::cog::write_grid(to, &numbers(&dir, what)?, area, o.width as usize)?;
        }
        "zip" | "3tz" => {
            ensure!(
                what == layers::TERRAIN,
                tr!(
                    kk: "3D Tiles тек `terrain` үшін жазылады",
                    ru: "3D Tiles записывается только для `terrain`",
                    en: "3D Tiles are made only of `terrain`")
            );
            tilepack::tiles3d::export(to, &numbers(&dir, what)?, area, o.levels)?;
        }
        _ => anyhow::bail!(unknown(to)),
    }
    let size = mb(to.metadata()?.len());
    say!(kk: "{shown} жазылды, {size}", ru: "записан {shown}, {size}", en: "{shown} is written, {size}");
    Ok(())
}

fn unknown(path: &Path) -> String {
    let path = path.display();
    tr!(
        kk: "{path}: .pmtiles, .mbtiles, .tif немесе .zip күтілген",
        ru: "{path}: ожидался .pmtiles, .mbtiles, .tif или .zip",
        en: "{path}: expected .pmtiles, .mbtiles, .tif or .zip")
}

fn add(data: &Path, o: &Add) -> Result<()> {
    let region = data.join("datasets").join(BODY.id);
    let from = dataset(data, None)?;
    let from = from.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let version = plain(&o.version)?;
    let first = &o.files[0];
    let about = || -> Result<Box<layers::Info>> {
        let path = o.about.as_deref().unwrap_or(Path::new(""));
        let text = std::fs::read(path).with_context(|| path.display().to_string())?;
        serde_json::from_slice(&text).with_context(|| path.display().to_string())
    };
    let one = || {
        ensure!(
            o.files.len() == 1,
            tr!(kk: "бір файл керек", ru: "нужен один файл", en: "one file is needed")
        );
        Ok(())
    };
    let added = match (&o.models, ending(first).as_str()) {
        (Some(id), "zip" | "3tz") => {
            one()?;
            let source = o.source.as_deref().unwrap_or("");
            let known = geosource::registry::source(source).with_context(|| {
                tr!(
                    kk: "{source:?} дереккөзінің лицензиясы тізілімде жоқ",
                    ru: "источника {source:?} нет в реестре лицензий",
                    en: "source {source:?} is not in the registry of licenses")
            })?;
            Addition::Models(id.clone(), first, SourceRecord::new(known, version, None))
        }
        (None, "tif" | "tiff") => {
            one()?;
            Addition::Map(about()?, first)
        }
        (None, "pmtiles" | "mbtiles") => {
            ensure!(
                o.files.len() == o.frames.len(),
                tr!(
                    kk: "әр файлға бір бөлік керек: `--frames main,north,south`",
                    ru: "у каждого файла должна быть своя часть: `--frames main,north,south`",
                    en: "each file needs its part: `--frames main,north,south`")
            );
            let files = o
                .frames
                .iter()
                .copied()
                .zip(o.files.iter().map(PathBuf::as_path));
            Addition::Tiles(about()?, files.collect())
        }
        _ => anyhow::bail!(unknown(first)),
    };
    let (dir, m) = extend(&region, from, version, o.work.as_deref(), added, &told())?;
    if !o.no_activate {
        manifest::set_current(&region, version)?;
    }
    let (n, dir) = (m.files.len(), dir.display());
    say!(
        kk: "{version} нұсқасы дайын: {n} файл, {dir}",
        ru: "версия {version} готова: файлов {n}, {dir}",
        en: "version {version} is ready: {n} files, {dir}");
    Ok(())
}

/// That the files of a dataset are the built ones, and that they open.
fn check_dataset(dir: &Path) -> Result<()> {
    let m = manifest::verify(dir)?;
    let body = m.body.as_deref().unwrap_or("earth");
    ensure!(body == BODY.id, "{}: a dataset of {body}", dir.display());
    for name in m.files.keys() {
        let path = dir.join(name);
        let opens = || -> Result<()> {
            if name.starts_with("terrain") || name.ends_with(".values.jgf") {
                verify_raster(&path)?;
            } else if name.starts_with("tiles") {
                Container::open(&path, FileKind::Tiles)?;
            } else if name.starts_with("features") {
                Container::open(&path, FileKind::Features)?;
            } else if name.starts_with("search") {
                geosearch::SearchIndex::open(&path)?.verify()?;
            } else if name.ends_with(".pmtiles") {
                planet::build::verify_pictures(&path)?;
            } else if name.starts_with("models-") {
                tilepack::tiles3d::Set::open(&path)?.check()?;
            } else if name == layers::FILE {
                layers::read(&path)?;
            }
            Ok(())
        };
        opens().with_context(|| name.clone())?;
    }
    let (version, n) = (&m.version, m.files.len());
    say!(
        kk: "Ай, {version}: {n} файл бүтін және ашылады",
        ru: "Луна, {version}: файлы целы и открываются, всего {n}",
        en: "Moon, {version}: {n} files are intact and open");
    Ok(())
}

fn list(data: &Path, o: &List) -> Result<()> {
    let path = dataset(data, None)?.join(layers::FILE);
    let all = layers::read(&path)?;
    if o.json {
        println!("{}", serde_json::to_string_pretty(&all)?);
        return Ok(());
    }
    if all.is_empty() {
        say!(kk: "бұл жинақта қабат жоқ", ru: "в этом наборе нет слоёв", en: "this dataset has no layers");
    }
    for l in &all {
        let name = match lang() {
            clitext::Lang::Kk => &l.names.kk,
            clitext::Lang::Ru => &l.names.ru,
            clitext::Lang::En => &l.names.en,
        };
        let frames: Vec<String> = (l.frames.iter())
            .map(|(f, z)| format!("{f} z{}", z.max_zoom))
            .collect();
        println!("{}: {name}", l.id);
        let unit = tr!(kk: "м", ru: "м", en: "m");
        println!(
            "  {} {unit}; {}; {}",
            l.resolution_m,
            frames.join(", "),
            l.coverage
        );
        println!("  {} — {}", l.source.attribution, l.source.license);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_area_is_four_numbers_on_the_body() {
        assert_eq!(area("-25,5, -15,15"), Ok(Area([-25.0, 5.0, -15.0, 15.0])));
        for bad in [
            "",
            "1,2,3",
            "1,2,3,4,5",
            "1,2,x,4",
            "10,0,-10,5",
            "0,5,5,-5",
            "0,0,200,5",
            "0,0,NaN,5",
            "0,-91,5,5",
        ] {
            assert!(area(bad).is_err(), "{bad}");
        }
    }
}
