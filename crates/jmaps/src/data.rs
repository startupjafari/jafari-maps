//! Datasets: download, build, check.

use anyhow::{Context, Result, bail, ensure};
use clap::ValueEnum;
use clitext::{say, tr};
use geobuild::manifest::{self, Manifest, SourceRecord};
use geosource::fetch::{self, FetchError};
use geosource::overture;
use geosource::pbf::PbfFile;
use geosource::registry;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Part {
    /// The map of OpenStreetMap, kept in `cache/`.
    Features,
    /// Merges it with the other downloaded sources; runs with `features`.
    Fusion,
    Tiles,
    Search,
    /// Heights; built only if they were downloaded.
    Terrain,
    /// Uses the heights when the dataset has them.
    Routing,
}

impl Part {
    const ALL: [Self; 6] = [
        Self::Features,
        Self::Fusion,
        Self::Tiles,
        Self::Search,
        Self::Terrain,
        Self::Routing,
    ];

    pub const fn file(self) -> &'static str {
        match self {
            Self::Features | Self::Fusion => "features.jgf",
            Self::Tiles => "tiles.jgf",
            Self::Search => "search.jgf",
            Self::Terrain => manifest::TERRAIN,
            Self::Routing => "graph.jgf",
        }
    }
}

/// Names become directories: nothing but plain words is accepted.
pub fn plain(name: &str) -> Result<&str> {
    let ok = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    ensure!(
        !name.is_empty() && !name.starts_with('.') && name.chars().all(ok),
        tr!(kk: "{name:?} атауы жарамайды", ru: "недопустимое имя {name:?}", en: "bad name {name:?}")
    );
    Ok(name)
}

pub fn region_dir(data: &Path, region: &str) -> Result<PathBuf> {
    ensure!(
        region != geobuild::territory::WORLD,
        "the world is made of the other datasets and has no directory"
    );
    Ok(data.join("datasets").join(plain(region)?))
}

pub fn known(region: &str) -> Result<&'static registry::Region> {
    registry::region(region).with_context(|| {
        tr!(
            kk: "{region:?} өңірі белгісіз; `jmaps regions` қараңыз",
            ru: "неизвестный регион {region:?}; список — `jmaps regions`",
            en: "unknown region {region:?}; see `jmaps regions`")
    })
}

pub fn regions() -> Result<()> {
    for r in registry::regions() {
        println!("{:16} {}", r.id, r.names.join(" / "));
    }
    Ok(())
}

/// What `jmaps fetch` can bring besides the map itself.
#[derive(clap::Args)]
pub struct Fetch {
    pub region: String,
    /// Download the heights of the country (Copernicus DEM, gigabytes)
    /// instead of its map; for `planet` those of the whole world for small
    /// scales (ETOPO 2022, 466 MB).
    #[arg(long, conflicts_with = "source")]
    pub terrain: bool,
    /// Download one more source for the region instead of its map.
    #[arg(long, value_enum)]
    pub source: Option<Extra>,
    /// Which data of Overture Maps to take. Buildings are large, more than a
    /// gigabyte for Kazakhstan; addresses do not cover every country.
    #[arg(long, value_enum, value_delimiter = ',', default_value = "place")]
    pub kinds: Vec<OvertureKind>,
    /// Accept a download of up to this many megabytes. Larger plans than
    /// 100 MB are refused without it.
    #[arg(long, value_name = "MB")]
    pub confirm_mb: Option<u64>,
}

/// Sources that are merged with the map or shown next to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Extra {
    Overture,
    Openaddresses,
    Geonames,
    /// Kazakh, Russian and English names, joined by the tag `wikidata`.
    Wikidata,
}

impl Extra {
    pub const fn source(self) -> &'static registry::Source {
        match self {
            Self::Overture => &registry::OVERTURE,
            Self::Openaddresses => &registry::OPENADDRESSES,
            Self::Geonames => &registry::GEONAMES,
            Self::Wikidata => &registry::WIKIDATA,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum OvertureKind {
    Place,
    Address,
    Building,
}

impl From<OvertureKind> for overture::Kind {
    fn from(k: OvertureKind) -> Self {
        match k {
            OvertureKind::Place => Self::Place,
            OvertureKind::Address => Self::Address,
            OvertureKind::Building => Self::Building,
        }
    }
}

pub fn fetch(data: &Path, o: &Fetch) -> Result<()> {
    let client = fetch::Client::default();
    let region = known(&o.region)?;
    let confirmed = o.confirm_mb.map(|m| m.saturating_mul(1_000_000));
    if o.terrain && region.origin == registry::Origin::Planet {
        let plan = fetch::plan_etopo(&client)?;
        return transfer(&client, &plan, data, confirmed);
    }
    match o.source {
        Some(Extra::Overture) => return fetch_overture(&client, region, data, &o.kinds, confirmed),
        Some(Extra::Geonames) => {
            let plan = fetch::plan_geonames(&client, region)?;
            return transfer(&client, &plan, data, confirmed);
        }
        Some(Extra::Openaddresses) => {
            let command = format!(
                "jmaps import {} --source openaddresses --version <YYMMDD> --license <SPDX> <file>",
                region.id
            );
            bail!(tr!(
                kk: "OpenAddresses файлдарын тек тіркелген пайдаланушыларға береді, әр файлдың өз шарттары бар. Файлды браузерде жүктеп, лицензиясын тауып, мынаны іске қосыңыз: `{command}`",
                ru: "OpenAddresses отдаёт файлы только зарегистрированным, и у каждого файла свои условия. Скачайте файл в браузере, найдите его лицензию и выполните `{command}`",
                en: "OpenAddresses gives its files only to registered users, and each file has terms of its own. Download the file in a browser, find its license, then run `{command}`"))
        }
        Some(Extra::Wikidata) => {
            let command = format!(
                "jmaps import {} --source wikidata --version <YYMMDD> <file>",
                region.id
            );
            bail!(tr!(
                kk: "Wikidata бағдарламалардан байланыс деректерін сұрайды, сондықтан атаулар браузерде жүктеледі: query.wikidata.org сайтына docs/GEOFUSION.md ішіндегі сұрауды беріп, жауабын CSV етіп сақтаңыз да, `{command}` іске қосыңыз",
                ru: "Wikidata просит у программ контакт, поэтому названия скачивают в браузере: задайте query.wikidata.org запрос из docs/GEOFUSION.md, сохраните ответ в CSV и выполните `{command}`",
                en: "Wikidata wants programs to name a contact, so names are downloaded in a browser: ask query.wikidata.org the question in docs/GEOFUSION.md, save the answer as CSV, then run `{command}`"))
        }
        None => {}
    }
    // The outline of the country in it decides which heights are needed.
    let earth = fetch::plan_natural_earth();
    transfer(&client, &earth, data, confirmed)?;
    if !o.terrain {
        if newest_source(data, region.id).is_ok() {
            return Ok(());
        }
        let (id, stem) = (region.id, region.file_stem());
        let split = "jmaps world split";
        if region.origin == registry::Origin::Planet {
            say!(
                kk: "әлем шолуы осында. Ғаламшар файлын (100 ГБ-қа жуық) бағдарлама жүктемейді; ол дайын болғанда елдерді `{split}` кесіп алады",
                ru: "обзор мира на месте. Файл планеты (около 100 ГБ) программа не загружает; когда он будет, страны из него вырежет `{split}`",
                en: "the overview of the world is here. The planet file, about 100 GB, is not downloaded by this program; once you have it, `{split}` cuts the countries out of it");
            return Ok(());
        }
        if region.origin == registry::Origin::Cut {
            bail!(tr!(
                kk: "{id} үзіндісін ешкім бөлек жарияламайды: оны ғаламшар файлынан `{split}` кесіп алады",
                ru: "выгрузку {id} никто отдельно не публикует: её вырезает из файла планеты `{split}`",
                en: "nobody publishes an extract of {id}: `{split}` cuts it out of the planet file"));
        }
        let url = region.latest_url();
        let command = format!("jmaps import {id} --source osm --version <YYMMDD> <file>");
        bail!(tr!(
            kk: "{id} картасын бағдарлама жүктемейді: Geofabrik robots.txt бұған рұқсат бермейді. {url} файлын браузерде жүктеп, деректер күнімен {stem}-<YYMMDD>.osm.pbf деп атаңыз да, `{command}` іске қосыңыз. Немесе барлық елді ғаламшар файлынан `{split}` арқылы кесіп алыңыз",
            ru: "карту {id} программа не загружает: robots.txt Geofabrik этого не разрешает. Скачайте {url} в браузере, назовите {stem}-<YYMMDD>.osm.pbf по дате данных и выполните `{command}`. Или вырежьте все страны из файла планеты: `{split}`",
            en: "the map of {id} is not downloaded by programs: the robots.txt of Geofabrik does not want that. Download {url} in a browser, name it {stem}-<YYMMDD>.osm.pbf after the date of the data and run `{command}`. Or cut all countries out of the planet file: `{split}`"));
    }
    let (plan, missing) = fetch::plan_terrain(&client, region, &earth.dir(data))?;
    let cells = plan.files.len();
    say!(kk: "бір градустық ұяшықтар: {cells}", ru: "ячеек в один градус: {cells}", en: "{cells} cells of one degree");
    if missing > 0 {
        say!(
            kk: "тағы {missing} ұяшықта дереккөзде дерек жоқ: ашық теңіз немесе жарияланбаған",
            ru: "ещё для {missing} у источника нет данных: открытое море или не опубликовано",
            en: "{missing} more have no data at the source: open sea, or not released");
    }
    transfer(&client, &plan, data, confirmed)
}

fn fetch_overture(
    client: &fetch::Client,
    region: &registry::Region,
    data: &Path,
    kinds: &[OvertureKind],
    confirmed: Option<u64>,
) -> Result<()> {
    // Its outline of the country says which parts of the release to take.
    let earth = fetch::plan_natural_earth();
    transfer(client, &earth, data, confirmed)?;
    let area = geosource::cells::boxes_of(region, &earth.dir(data))?;
    let release = overture::fetch::latest(client)?;
    let mut slices = Vec::new();
    for k in kinds {
        let slice = overture::fetch::plan(client, &release, (*k).into(), &area)?;
        let (kind, rows, area) = (slice.kind.name(), slice.rows, region.id);
        let size = slice.bytes as f64 / 1e6;
        say!(
            kk: "Overture Maps {release}, {kind}: {area} маңында {rows} жазба, {size:.1} МБ",
            ru: "Overture Maps {release}, {kind}: записей рядом с {area} — {rows}, {size:.1} МБ",
            en: "Overture Maps {release}, {kind}: {rows} records near {area}, {size:.1} MB");
        slices.push(slice);
    }
    // One question for all of them, not one for each.
    let bytes: u64 = slices.iter().map(|s| s.bytes).sum();
    if bytes > fetch::FREE_LIMIT && confirmed.is_none_or(|c| c < bytes) {
        return Err(FetchError::NeedsConfirmation { bytes }.into());
    }
    for slice in slices.iter().filter(|s| s.rows > 0) {
        let progress = percent(slice.bytes);
        let dir =
            overture::fetch::download(client, slice, region.id, data, Some(bytes), &progress)?;
        println!("  {}", dir.display());
    }
    Ok(())
}

/// Sources whose files can be brought: the map and all that is merged with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Brought {
    Osm,
    Overture,
    Openaddresses,
    Geonames,
    Wikidata,
    /// Heights of the whole world; the region is `planet`.
    Etopo,
}

impl Brought {
    const fn source(self) -> &'static registry::Source {
        match self {
            Self::Osm => &registry::OSM,
            Self::Overture => Extra::Overture.source(),
            Self::Openaddresses => Extra::Openaddresses.source(),
            Self::Geonames => Extra::Geonames.source(),
            Self::Wikidata => Extra::Wikidata.source(),
            Self::Etopo => &registry::ETOPO,
        }
    }
}

/// The one file of the map, under the name that a build looks for.
fn check_map(region: &registry::Region, version: &str, files: &[PathBuf]) -> Result<()> {
    let want = format!("{}-{version}.osm.pbf", region.file_stem());
    let [file] = files else {
        bail!(
            tr!(kk: "карта — бір файл, {want}", ru: "карта — один файл, {want}", en: "the map is one file, {want}")
        );
    };
    let shown = file.display();
    ensure!(
        file.file_name().is_some_and(|n| n == want.as_str()),
        tr!(kk: "{shown}: {want} атауы күтілген", ru: "{shown}: ожидалось имя {want}", en: "{shown}: expected the name {want}")
    );
    geosource::pbf::PbfFile::open(file).with_context(|| file.display().to_string())?;
    Ok(())
}

/// Files of a source that were brought here by hand.
#[derive(clap::Args)]
pub struct Import {
    pub region: String,
    #[arg(long, value_enum)]
    pub source: Brought,
    /// Version of the data: the release of Overture, or the date as YYMMDD.
    #[arg(long)]
    pub version: String,
    /// SPDX identifier of the license of the files. Needed for OpenAddresses,
    /// where every file has its own.
    #[arg(long)]
    pub license: Option<String>,
    #[arg(required = true)]
    pub files: Vec<PathBuf>,
}

pub fn import(data: &Path, o: &Import) -> Result<()> {
    let region = known(&o.region)?;
    let source = o.source.source();
    let license = match (&o.license, source.license) {
        (Some(l), registry::PER_FILE) => {
            registry::terms(l)
                .with_context(|| {
                    tr!(
                    kk: "{l:?} лицензиясы біз оқып, қабылдағандардың арасында жоқ",
                    ru: "лицензии {l:?} нет среди тех, что мы прочли и приняли",
                    en: "license {l:?} is not one we have read and accepted")
                })?
                .license
        }
        (None, registry::PER_FILE) => {
            let name = source.name;
            bail!(tr!(
                kk: "{name} файлдарының лицензиялары әртүрлі: осы файлдікін --license арқылы көрсетіңіз. Лицензиясы анық емес файлды қолдануға болмайды",
                ru: "у файлов {name} разные лицензии: назовите эту через --license. Файл без ясной лицензии использовать нельзя",
                en: "the files of {name} have different licenses: name this one with --license. A file without a clear license cannot be used"))
        }
        (Some(l), own) if l != own => {
            let name = source.name;
            bail!(tr!(
                kk: "{name} лицензиясы {l} емес, {own}", ru: "{name} — под лицензией {own}, а не {l}",
                en: "{name} is under {own}, not {l}"))
        }
        (_, own) => own,
    };
    let mut place = region.id;
    if o.source == Brought::Osm {
        check_map(region, &o.version, &o.files)?;
    } else if o.source == Brought::Etopo {
        let ([file], registry::Origin::Planet) = (&o.files[..], region.origin) else {
            bail!(tr!(
                kk: "бұл — бүкіл әлемнің бір файлы, өңірі `planet`",
                ru: "это один файл на весь мир, регион — `planet`",
                en: "this is one file for the whole world, its region is `planet`"))
        };
        geosource::geotiff::GeoTiff::open(file).with_context(|| file.display().to_string())?;
        place = crate::world::HEIGHTS;
    } else {
        geofusion::sources::check(source, region, &o.files)?;
    }
    let dir = fetch::import(data, source, place, plain(&o.version)?, license, &o.files)?;
    println!("{}: {license}\n  {}", source.name, dir.display());
    Ok(())
}

/// Prints how far a transfer is. Large ones take hours: a line for every
/// percent then, else for every ten.
pub fn percent(bytes: u64) -> impl Fn(u64, u64) + Sync {
    let parts = if bytes > 1_000_000_000 { 100 } else { 10 };
    let last = Mutex::new(0);
    move |done: u64, all: u64| {
        let part = done * parts / all.max(1);
        let mut l = last.lock().unwrap_or_else(|e| e.into_inner());
        if part > *l {
            *l = part;
            eprintln!("  {}%", part * 100 / parts);
        }
    }
}

fn transfer(
    client: &fetch::Client,
    plan: &fetch::Plan,
    data: &Path,
    confirmed: Option<u64>,
) -> Result<()> {
    println!(
        "{} {} {}: {:.1} {}, {}",
        plan.source.name,
        plan.region,
        plan.version,
        plan.bytes() as f64 / 1e6,
        tr!(kk: "МБ", ru: "МБ", en: "MB"),
        plan.source.license
    );
    if !plan.source.notice.is_empty() {
        println!("  {}", plan.source.notice);
    }
    let progress = percent(plan.bytes());
    let dir = fetch::download(client, plan, data, confirmed, &progress)?;
    println!("  {}", dir.display());
    Ok(())
}

/// The newest downloaded version whose PBF file is complete.
pub fn newest_source(data: &Path, region: &str) -> Result<String> {
    let dir = data.join("sources/osm").join(region);
    let mut found: Vec<String> = std::fs::read_dir(&dir)
        .with_context(|| {
            tr!(
            kk: "{region} үшін ештеңе әкелінбеген: `jmaps fetch {region}` не істеу керегін айтады",
            ru: "для {region} ничего нет: `jmaps fetch {region}` скажет, что сделать",
            en: "there is nothing for {region}: `jmaps fetch {region}` says what to do")
        })?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|v| pbf_path(data, region, v).is_file())
        .collect();
    found.sort_unstable(); // Versions are dates, YYMMDD.
    found.pop().with_context(|| tr!(
        kk: "толық бастапқы файл жоқ", ru: "нет полного исходного файла", en: "no complete source file"))
}

pub fn pbf_path(data: &Path, region: &str, version: &str) -> PathBuf {
    let stem = registry::region(region).map(registry::Region::file_stem);
    let stem = stem.unwrap_or(region);
    data.join("sources/osm")
        .join(region)
        .join(version)
        .join(format!("{stem}-{version}.osm.pbf"))
}

#[derive(clap::Args)]
pub struct Build {
    pub region: String,
    /// Version of the source files; the newest downloaded by default.
    #[arg(long)]
    pub version: Option<String>,
    /// Name of the version to build, when it is not that of the source files.
    /// Other versions are not touched.
    #[arg(long = "as", value_name = "NAME")]
    pub name: Option<String>,
    /// Rebuild only these parts; the others must exist already.
    #[arg(long, value_enum, value_delimiter = ',')]
    pub only: Vec<Part>,
    /// Leave out these parts.
    #[arg(long, value_enum, value_delimiter = ',', conflicts_with = "only")]
    pub skip: Vec<Part>,
    /// Do not use these sources even if they are downloaded.
    #[arg(long, value_enum, value_delimiter = ',')]
    pub without: Vec<Extra>,
    /// Build a part of the world map: with the ocean along its coast and
    /// without the overview of the rest of the world, which is a dataset of
    /// its own (`jmaps base`).
    #[arg(long)]
    pub world: bool,
    /// Do not make the built version the current one.
    #[arg(long)]
    pub no_activate: bool,
    #[arg(long, default_value_t = 14, value_parser = clap::value_parser!(u8).range(6..=16))]
    pub max_zoom: u8,
    /// The deepest zoom of the heights: at 11 they are 50 m apart in the
    /// middle of Kazakhstan, at 12 25 m, as fine as Copernicus DEM is.
    #[arg(long, default_value_t = 11, value_parser = clap::value_parser!(u8).range(6..=12))]
    pub terrain_zoom: u8,
}

impl Build {
    fn wants(&self, p: Part) -> bool {
        // Merging needs the map, and a new map has to be merged.
        let one = |list: &[Part]| {
            list.contains(&p)
                || p == Part::Fusion && list.contains(&Part::Features)
                || p == Part::Features && list.contains(&Part::Fusion)
        };
        (self.only.is_empty() || one(&self.only)) && !one(&self.skip)
    }
}

/// Version of the map that a dataset was built from.
fn map_version(m: &Manifest) -> Option<&str> {
    let osm = m.sources.iter().find(|s| s.id == registry::OSM.id)?;
    Some(&osm.version)
}

fn blake3_of(path: &Path) -> Result<String> {
    let mut h = blake3::Hasher::new();
    let mut f = std::fs::File::open(path).with_context(|| format!("{}", path.display()))?;
    std::io::copy(&mut f, &mut h)?;
    Ok(h.finalize().to_hex().to_string())
}

/// The same file under another name, without a copy where possible. Finished
/// files are only replaced, never written to, so they can be shared.
pub fn share(from: &Path, to: &Path) -> Result<()> {
    let tmp = tempfile::tempdir_in(to.parent().context("no parent directory")?)?;
    let new = tmp.path().join("file");
    if std::fs::hard_link(from, &new).is_err() {
        std::fs::copy(from, &new)?;
    }
    std::fs::rename(&new, to)?;
    Ok(())
}

/// The map alone, from the cache unless `again` or made from another file or
/// by another version of this program.
fn osm_features(
    data: &Path,
    region: &str,
    record: &SourceRecord,
    pbf: &Path,
    again: bool,
    own: Option<&geobuild::Own>,
    progress: geobuild::Progress,
) -> Result<PathBuf> {
    let dir = data.join("cache/osm").join(region);
    std::fs::create_dir_all(&dir)?;
    let out = dir.join(format!("{}.jgf", record.version));
    let world = if own.is_some() { ":world" } else { "" };
    let key = format!("{}:{}{world}", env!("CARGO_PKG_VERSION"), blake3_of(pbf)?);
    let kept = || {
        let f = geoformat::features::FeatureFile::open(&out).ok()?;
        let meta = f.container().section(geoformat::features::TAG_META).ok()?;
        let meta: serde_json::Value = serde_json::from_slice(&meta).ok()?;
        (meta["key"] == key.as_str()).then_some(())
    };
    if !again && kept().is_some() {
        let from = out.display();
        say!(kk: "карта: {from} файлынан алынды", ru: "карта: взята из {from}", en: "map: taken from {from}");
        return Ok(out);
    }
    let meta = serde_json::json!({
        "id": region, "version": record.version, "sources": [record], "key": key,
    });
    let meta = meta.to_string();
    match own {
        Some(own) => geobuild::build_own_features(pbf, &out, &meta, own, progress)?,
        None => geobuild::build_features(pbf, &out, &meta, progress)?,
    };
    Ok(out)
}

/// Where a region has data that is its own, for a part of the world map.
fn own_area(data: &Path, region: &str) -> Result<geobuild::Own> {
    let limits = geosource::outlines::limits(region).to_vec();
    ensure!(!limits.is_empty(), crate::world::not_a_part(region));
    let here = known(region)?;
    // An extract larger than its region has others inside.
    let shared = here.file_stem() != here.id;
    let others = registry::COUNTRIES
        .iter()
        .filter(|r| shared && r.id != region);
    let boxes =
        |l: &[geocore::Polygon]| geocore::BBox::of(l.iter().flat_map(|p| p.outer.iter().copied()));
    let around = boxes(&limits);
    let without = others
        .map(|r| geosource::outlines::limits(r.id))
        .filter(|l| boxes(l).intersects(&around))
        .flatten()
        .cloned()
        .collect();
    let earth = fetch::plan_natural_earth().dir(data);
    let prior = geobuild::coast::Prior::read(&earth).with_context(crate::world::no_overview)?;
    let area = geobuild::coast::Area { limits, without };
    Ok(geobuild::Own { area, prior })
}

/// What [`fusion`] made besides the feature file.
#[derive(Default)]
struct Fused {
    files: Vec<String>,
    /// Sources whose data is in the feature file.
    merged: Vec<SourceRecord>,
    /// Sources with layers of their own.
    layers: Vec<SourceRecord>,
}

fn layer_files(id: &str) -> [String; 2] {
    [format!("extra-{id}.jgf"), format!("search-{id}.jgf")]
}

fn fusion(
    data: &Path,
    dir: &Path,
    osm: &Path,
    m: &Manifest,
    without: &[Extra],
    progress: geobuild::Progress,
) -> Result<Fused> {
    let region = known(&m.id)?;
    let mut inputs = Vec::new();
    for extra in Extra::value_variants() {
        let source = extra.source();
        if without.contains(extra) {
            continue;
        }
        let Some((version, from)) = fetch::downloaded(data, source, region.id) else {
            continue;
        };
        let i = geofusion::sources::normalise(data, source, region, &version, &from, progress)
            .with_context(|| format!("{} {version}", source.name))?;
        inputs.push(i);
    }
    let mut out = Fused::default();
    let features = dir.join(Part::Features.file());
    if inputs.is_empty() {
        share(osm, &features)?;
        return Ok(out);
    }
    let (merged, layers): (Vec<_>, Vec<_>) = inputs.into_iter().partition(|i| i.mergeable);
    let record = |i: &geofusion::Input| SourceRecord {
        license: i.license.clone(),
        ..SourceRecord::new(i.source, &i.version, None)
    };
    out.merged = merged.iter().map(record).collect();
    out.layers = layers.iter().map(record).collect();
    let mut sources = m.sources[..1].to_vec();
    sources.extend(out.merged.iter().cloned());
    let meta = Manifest {
        sources,
        ..m.clone()
    }
    .meta();
    let mut report = geofusion::fuse(osm, &merged, &features, &meta, progress)?;
    for i in &layers {
        let [layer, search] = layer_files(i.source.id);
        share(&i.path, &dir.join(&layer))?;
        let meta = Manifest {
            sources: vec![record(i)],
            ..m.clone()
        }
        .meta();
        geosearch::build(&dir.join(&layer), &dir.join(&search), &meta, progress)?;
        report.add_layer(i, &layer);
        out.files.extend([layer, search]);
    }
    let text = serde_json::to_vec_pretty(&report)?;
    let tmp = tempfile::tempdir_in(dir)?;
    let new = tmp.path().join(geofusion::REPORT);
    std::fs::write(&new, &text)?;
    std::fs::rename(&new, dir.join(geofusion::REPORT))?;
    out.files.push(geofusion::REPORT.into());
    for s in &report.sources {
        for (kind, n) in &s.kinds {
            let (id, version) = (&s.id, &s.version);
            let (read, matched, added, enriched) = (n.read, n.matched, n.added, n.enriched);
            say!(
                kk: "  {id} {version}, {kind:?}: оқылды {read}, картада болғаны {matched}, қосылды {added}, толықтырылды {enriched}",
                ru: "  {id} {version}, {kind:?}: прочитано {read}, уже было на карте {matched}, добавлено {added}, дополнено {enriched}",
                en: "  {id} {version}, {kind:?}: {read} read, {matched} the map had, {added} added, {enriched} objects completed");
        }
    }
    Ok(out)
}

pub fn build(data: &Path, o: &Build) -> Result<()> {
    let (region, max_zoom) = (o.region.as_str(), o.max_zoom);
    let known = known(region)?;
    let wanted = |p| o.wants(p);
    let name = o.name.as_deref().map(plain).transpose()?;
    // A part of a finished dataset is made again from the same map.
    let same = || {
        let m = manifest::read(&region_dir(data, region).ok()?.join(name?)).ok()?;
        (!o.only.is_empty()).then(|| map_version(&m).map(str::to_owned))?
    };
    let from = match &o.version {
        Some(v) => plain(v)?.to_owned(),
        None => match same() {
            Some(v) => v,
            None => newest_source(data, region)?,
        },
    };
    let version = name.unwrap_or(&from).to_owned();
    let pbf = pbf_path(data, region, &from);
    let dir = region_dir(data, region)?.join(&version);
    std::fs::create_dir_all(&dir)?;

    let earth = fetch::plan_natural_earth();
    let header = PbfFile::open(&pbf)
        .with_context(|| format!("{}", pbf.display()))?
        .header;
    let mut m = Manifest {
        schema: manifest::SCHEMA,
        id: region.to_owned(),
        version: version.clone(),
        body: None,
        names: ["kk", "ru", "en"]
            .into_iter()
            .zip(known.names)
            .map(|(l, n)| (l.into(), n.into()))
            .collect(),
        bbox: [0.0; 4],
        min_zoom: 0,
        max_zoom,
        created: manifest::now(),
        sources: vec![
            SourceRecord::new(&registry::OSM, &from, Some(&header)),
            SourceRecord::new(earth.source, &earth.version, None),
            SourceRecord::new(&geosource::cldr::SOURCE, geosource::cldr::VERSION, None),
        ],
        files: Default::default(),
    };
    // Parts that are not rebuilt keep their record, so a stale or foreign
    // file is noticed by `verify` instead of being signed again.
    let old = manifest::read(&dir).ok();
    let dem = registry::COPERNICUS_DEM;
    let mut heights: Option<SourceRecord> = None;
    let extras = Extra::value_variants().iter().map(|e| e.source().id);
    let extras: Vec<&str> = extras.collect();
    let mut fused = Fused::default();
    if let Some(old) = &old {
        ensure!(
            wanted(Part::Features) || map_version(old) == Some(&from),
            tr!(
                kk: "{version} картаның басқа нұсқасынан жиналған: оны толық қайта жинаңыз",
                ru: "{version} собрана из другой версии карты: соберите её целиком",
                en: "{version} was built from another version of the map: rebuild it whole")
        );
        m.files.clone_from(&old.files);
        for s in old
            .sources
            .iter()
            .filter(|s| extras.contains(&s.id.as_str()))
        {
            let layer = old.files.contains_key(&layer_files(&s.id)[0]);
            let to = if layer {
                &mut fused.layers
            } else {
                &mut fused.merged
            };
            to.push(s.clone());
        }
        if !wanted(Part::Tiles) {
            m.max_zoom = old.max_zoom;
            // Its names are in the tiles, unless these were made before.
            let cldr = geosource::cldr::SOURCE.id;
            let had = old.sources.iter().any(|s| s.id == cldr);
            m.sources.retain(|s| had || s.id != cldr);
        }
        if old.files.contains_key(manifest::TERRAIN) {
            heights = old.heights().cloned();
        }
    }
    let mut osm = PathBuf::new();
    let features = dir.join(Part::Features.file());
    for part in Part::ALL.into_iter().filter(|p| wanted(*p)) {
        let out = dir.join(part.file());
        let started = std::time::Instant::now();
        // Heights change with their source, not with the map: a full build
        // takes finished ones, `--only terrain` makes them again.
        let mut source = None;
        if part == Part::Terrain {
            source = fetch::downloaded(data, &dem, region);
            let newest = source.as_ref().map(|s| s.0.as_str());
            if o.only.is_empty() {
                let current = |h: &SourceRecord| newest.is_none_or(|n| n == h.version);
                if heights.as_ref().is_some_and(current) {
                    let file = part.file();
                    say!(kk: "{file}: сол күйі қалды", ru: "{file}: оставлен прежний", en: "{file}: kept");
                    continue;
                }
                // A country has one source of them.
                let taken = manifest::reuse_terrain(&region_dir(data, region)?, &version, newest)?;
                if let Some(record) = taken.into_iter().next() {
                    let file = part.file();
                    say!(kk: "{file}: басқа нұсқадан алынды", ru: "{file}: взят из другой версии", en: "{file}: taken from another version");
                    manifest::add_files(&mut m, &dir, &[part.file()])?;
                    heights = Some(record);
                    continue;
                }
                if source.is_none() {
                    say!(
                        kk: "биіктіктер жоқ: керек болса, `jmaps fetch {region} --terrain` іске қосыңыз",
                        ru: "высот нет: чтобы они были, выполните `jmaps fetch {region} --terrain`",
                        en: "no heights: run `jmaps fetch {region} --terrain` to have them");
                    continue;
                }
            }
        }
        let last = Mutex::new(String::new());
        let progress = |step: &str, f: f32| {
            let mut l = last.lock().unwrap_or_else(|e| e.into_inner());
            if *l != step {
                eprintln!("  {:3.0}% {step}", f * 100.0);
                step.clone_into(&mut l);
            }
        };
        eprintln!(
            "{}",
            if part == Part::Features {
                tr!(kk: "карта", ru: "карта", en: "map")
            } else {
                part.file().into()
            }
        );
        // Data and terms of the sources that are in the feature file.
        let with_merged = |last: &[SourceRecord], fused: &Fused| {
            let mut sources = m.sources[..1].to_vec();
            sources.extend(fused.merged.iter().cloned());
            sources.extend(last.iter().cloned());
            let of = Manifest {
                sources,
                ..m.clone()
            };
            of.meta()
        };
        match part {
            Part::Features => {
                let again = o.only.contains(&Part::Features);
                let own = o.world.then(|| own_area(data, region)).transpose()?;
                osm = osm_features(
                    data,
                    region,
                    &m.sources[0],
                    &pbf,
                    again,
                    own.as_ref(),
                    &progress,
                )?;
                let time = started.elapsed().as_secs_f64();
                say!(kk: "карта: {time:.0} с", ru: "карта: {time:.0} с", en: "map: {time:.0} s");
                continue;
            }
            Part::Fusion => {
                fused = fusion(data, &dir, &osm, &m, &o.without, &progress)?;
                // Layers of an earlier build of this version.
                let layers: Vec<String> = extras.iter().flat_map(|e| layer_files(e)).collect();
                m.files
                    .retain(|f, _| f != geofusion::REPORT && !layers.contains(f));
                let files: Vec<&str> = fused.files.iter().map(String::as_str).collect();
                manifest::add_files(&mut m, &dir, &files)?;
            }
            Part::Tiles => {
                let tmp = tempfile::tempdir_in(&dir)?;
                let world = tmp.path().join("world.jgf");
                let meta = with_merged(&m.sources[1..], &fused);
                if o.world {
                    let opts = geobuild::TileOptions {
                        max_zoom,
                        meta,
                        sparse_sea: true,
                        ..Default::default()
                    };
                    geobuild::build_tiles(&features, &out, &opts, &progress)?;
                    manifest::add_files(&mut m, &dir, &[part.file()])?;
                    let (file, time) = (part.file(), started.elapsed().as_secs_f64());
                    say!(kk: "{file}: {time:.0} с", ru: "{file}: {time:.0} с", en: "{file}: {time:.0} s");
                    continue;
                }
                geobuild::world::build(&earth.dir(data), &world, &meta, &progress).with_context(
                    || {
                        tr!(
                        kk: "алдымен `jmaps fetch {region}` іске қосыңыз",
                        ru: "сначала выполните `jmaps fetch {region}`",
                        en: "run `jmaps fetch {region}` first")
                    },
                )?;
                let opts = geobuild::TileOptions {
                    max_zoom,
                    world: Some(world),
                    meta,
                    ..Default::default()
                };
                geobuild::build_tiles(&features, &out, &opts, &progress)?;
            }
            Part::Search => {
                geosearch::build(&features, &out, &with_merged(&[], &fused), &progress)?;
            }
            Part::Terrain => {
                let (from, dir) = source.with_context(|| tr!(
                    kk: "толық биіктіктер жоқ: алдымен `jmaps fetch {region} --terrain` іске қосыңыз",
                    ru: "нет полных высот: сначала выполните `jmaps fetch {region} --terrain`",
                    en: "no complete heights: run `jmaps fetch {region} --terrain` first"))?;
                let record = SourceRecord::new(&dem, &from, None);
                let meta = serde_json::json!({
                    "id": region, "version": from, "sources": [&record], "notice": dem.notice,
                });
                let opts = geobuild::terrain::TerrainOptions {
                    max_zoom: o.terrain_zoom,
                    meta: meta.to_string(),
                    ..Default::default()
                };
                geobuild::terrain::build(&dir, &out, &opts, &progress)?;
                heights = Some(record);
            }
            Part::Routing => {
                // Only heights that the manifest knows: anything else in the
                // directory may be left from a build that failed.
                let terrain = dir.join(manifest::TERRAIN);
                let mut sources = m.sources[..1].to_vec();
                sources.extend(heights.clone());
                let meta = Manifest {
                    sources,
                    ..m.clone()
                }
                .meta();
                let terrain = heights.is_some().then_some(terrain.as_path());
                routing::build(&pbf, terrain, &out, &meta, &progress)?;
            }
        }
        manifest::add_files(&mut m, &dir, &[part.file()])?;
        let (file, time) = (part.file(), started.elapsed().as_secs_f64());
        let size = std::fs::metadata(&out)?.len() as f64 / 1e6;
        say!(
            kk: "{file}: {size:.1} МБ, {time:.0} с", ru: "{file}: {size:.1} МБ за {time:.0} с",
            en: "{file}: {size:.1} MB in {time:.0} s");
    }
    if wanted(Part::Terrain) && !wanted(Part::Routing) && m.files.contains_key("graph.jgf") {
        say!(
            kk: "маршруттар биіктіктерді `jmaps build {region} --only routing` командасынан кейін ескереді",
            ru: "маршруты учтут высоты после `jmaps build {region} --only routing`",
            en: "routes use the heights after `jmaps build {region} --only routing`");
    }
    m.sources.extend(fused.merged);
    m.sources.extend(fused.layers);
    m.sources.extend(heights);
    m.bbox = manifest::data_bbox(&features)?;
    if o.world {
        crate::world::add_known(&mut m, &dir, region)?;
    }
    manifest::write(&dir, &m)?;
    if o.no_activate {
        say!(
            kk: "{region} {version} жиналды; оны `jmaps use {region} {version}` қосады",
            ru: "{region} {version} собрана; включить: `jmaps use {region} {version}`",
            en: "{region} {version} is built; `jmaps use {region} {version}` makes it current");
    } else {
        manifest::set_current(&region_dir(data, region)?, &version)?;
        say!(
            kk: "{region} {version} қолданыста", ru: "{region} {version} действует",
            en: "{region} {version} is current");
    }
    Ok(())
}

/// Numbers of objects changed between two versions, if both have objects.
pub fn count_changes(old: &Path, new: &Path) -> Result<Option<mappackage::Changes>> {
    let (a, b) = [old, new].map(|d| d.join(Part::Features.file())).into();
    if !a.is_file() || !b.is_file() {
        return Ok(None);
    }
    let t = geofusion::diff::diff(&a, &b, 0)?.total;
    Ok(Some(mappackage::Changes {
        added: t.added,
        changed: t.changed,
        removed: t.removed,
    }))
}

/// Shows what changed on the map between two versions.
pub fn diff(data: &Path, region: &str, a: &str, b: &str, json: bool) -> Result<()> {
    let file = |v: &str| -> Result<PathBuf> {
        let dir = region_dir(data, region)?.join(plain(v)?);
        manifest::read(&dir).with_context(|| {
            tr!(
            kk: "{region} картасының {v} нұсқасы жоқ", ru: "у {region} нет версии {v}",
            en: "no version {v} of {region}")
        })?;
        Ok(dir.join(Part::Features.file()))
    };
    let d = geofusion::diff::diff(&file(a)?, &file(b)?, 10)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&d)?);
        return Ok(());
    }
    let line = |name: &str, c: &geofusion::diff::Change| {
        println!(
            "{name:24} {:>10} {:>10} {:>10}",
            c.added, c.removed, c.changed
        );
    };
    println!(
        "{:24} {:>10} {:>10} {:>10}",
        "",
        tr!(kk: "қосылды", ru: "добавлено", en: "added"),
        tr!(kk: "жойылды", ru: "удалено", en: "removed"),
        tr!(kk: "өзгерді", ru: "изменено", en: "changed")
    );
    line(&tr!(kk: "барлығы", ru: "всего", en: "all"), &d.total);
    say!(kk: "дереккөздер бойынша", ru: "по источникам", en: "by source");
    d.sources.iter().for_each(|(k, c)| line(k, c));
    say!(kk: "кластар бойынша", ru: "по классам", en: "by class");
    d.classes.iter().for_each(|(k, c)| line(k, c));
    say!(kk: "мысалдар", ru: "примеры", en: "examples");
    for e in &d.examples {
        let name = e.name.as_deref().unwrap_or("");
        println!("  {:8} {} {} {name}", e.change, e.id, e.class);
    }
    let same = d.same;
    say!(kk: "өзгермеген нысандар: {same}", ru: "объектов без изменений: {same}", en: "{same} objects are the same");
    Ok(())
}

pub fn no_current(region: &str) -> String {
    tr!(
        kk: "{region} үшін қолданыстағы нұсқа жоқ", ru: "у {region} нет действующей версии",
        en: "{region} has no current version")
}

pub fn current(dir: &Path) -> Option<String> {
    let v = std::fs::read_to_string(dir.join("current")).ok()?;
    Some(v.trim().to_owned())
}

pub fn list(data: &Path) -> Result<()> {
    let root = data.join("datasets");
    if !root.exists() {
        let root = root.display();
        say!(kk: "{root} ішінде карта жоқ", ru: "в {root} карт нет", en: "no datasets in {root}");
        return Ok(());
    }
    for region in std::fs::read_dir(&root)? {
        let dir = region?.path();
        let now = current(&dir);
        for version in std::fs::read_dir(&dir).into_iter().flatten() {
            let path = version?.path();
            let Ok(m) = manifest::read(&path) else {
                continue;
            };
            let mb = m.files.values().map(|f| f.bytes).sum::<u64>() as f64 / 1e6;
            let files: Vec<&str> = m.files.keys().map(String::as_str).collect();
            let mark = if now.as_ref() == Some(&m.version) {
                '*'
            } else {
                ' '
            };
            let unit = tr!(kk: "МБ", ru: "МБ", en: "MB");
            println!(
                "{mark} {} {} {mb:.0} {unit}: {}",
                m.id,
                m.version,
                files.join(", ")
            );
        }
    }
    Ok(())
}

pub fn verify(data: &Path, region: &str, version: Option<String>) -> Result<()> {
    let dir = region_dir(data, region)?;
    let version = match version {
        Some(v) => plain(&v)?.to_owned(),
        None => current(&dir).with_context(|| no_current(region))?,
    };
    let dir = dir.join(version);
    let m = manifest::verify(&dir)?;
    // The sums prove that the bytes are the built ones; opening proves that
    // this program can use them.
    let index = |f: &&String| f.starts_with("search-") || *f == Part::Search.file();
    for f in m.files.keys().filter(index) {
        geosearch::SearchIndex::open(&dir.join(f))?.verify()?;
    }
    if m.files.contains_key(Part::Terrain.file()) {
        geobuild::terrain::verify(&dir.join(Part::Terrain.file()))?;
    }
    if m.files.contains_key(Part::Routing.file()) {
        routing::Router::open(&dir.join(Part::Routing.file()))?.verify()?;
    }
    let (id, version, n) = (&m.id, &m.version, m.files.len());
    say!(
        kk: "{id} {version}: {n} файл бүтін", ru: "{id} {version}: файлы целы, всего {n}",
        en: "{id} {version}: {n} files are intact");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_cannot_leave_the_data_directory() {
        for bad in ["", ".", "..", "../x", "a/b", "a\\b", "/etc", ".hidden"] {
            assert!(plain(bad).is_err(), "{bad:?}");
        }
        assert!(plain("north-america").is_ok());
    }

    #[test]
    fn a_new_map_is_always_merged_again() {
        let build = |only: &[Part], skip: &[Part]| Build {
            region: "kazakhstan".into(),
            version: None,
            name: None,
            only: only.to_vec(),
            skip: skip.to_vec(),
            without: Vec::new(),
            world: false,
            no_activate: true,
            max_zoom: 14,
            terrain_zoom: 11,
        };
        for one in [Part::Features, Part::Fusion] {
            let b = build(&[one], &[]);
            assert!(b.wants(Part::Features) && b.wants(Part::Fusion));
            assert!(!b.wants(Part::Tiles));
        }
        let b = build(&[], &[Part::Routing]);
        assert!(b.wants(Part::Search) && !b.wants(Part::Routing));
    }
}
