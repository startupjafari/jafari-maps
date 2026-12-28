//! What makes one world of many countries, see `docs/WORLD.md`.

use crate::data::region_dir;
use anyhow::{Context, Result, ensure};
use clitext::{say, tr};
use geobuild::manifest::{self, Manifest, SourceRecord};
use geobuild::territory::{self, BASE, Territory};
use geobuild::world::Lands;
use geocore::Polygon;
use geosource::fetch;
use std::path::{Path, PathBuf};

#[derive(clap::Args)]
pub struct Outline {
    pub region: String,
    /// Outline of the extract, the `.poly` file next to it at Geofabrik.
    /// Known already for the regions of `jmaps regions`.
    #[arg(long)]
    pub poly: Option<PathBuf>,
    /// ISO 3166-1 alpha-2 codes of the countries in it; needed with `--poly`.
    #[arg(long, value_delimiter = ',', requires = "poly")]
    pub countries: Vec<String>,
    /// The current version by default.
    #[arg(long)]
    pub version: Option<String>,
}

/// Directory of the heights of the world under their source.
pub const HEIGHTS: &str = "world";
/// Deepest zoom of those: their samples are as far apart as the source's.
const HEIGHTS_ZOOM: u8 = 7;

#[derive(clap::Args)]
pub struct Base {
    #[arg(long)]
    pub version: Option<String>,
    /// Add the relief of the world for small scales, made of the heights that
    /// `jmaps fetch planet --terrain` brings.
    #[arg(long)]
    pub terrain: bool,
}

#[derive(clap::Args)]
pub struct Heights {
    pub region: String,
    /// The dataset that has the heights: its directory with `manifest.json`,
    /// here or in the data of another installation. By default the newest
    /// other version of the region.
    #[arg(long, value_name = "DIR")]
    pub from: Option<PathBuf>,
    /// The version that gets them; the current one by default.
    #[arg(long)]
    pub version: Option<String>,
    /// Leave that version as it is and make a new one of this name with the
    /// same files and the heights.
    #[arg(long = "as", value_name = "NAME")]
    pub name: Option<String>,
}

pub fn not_a_part(region: &str) -> String {
    tr!(
        kk: "{region:?} — әлем картасының бөлігі емес; тізімі — `jmaps world plan`",
        ru: "{region:?} не часть карты мира; список — `jmaps world plan`",
        en: "{region:?} is not a part of the world map; see `jmaps world plan`")
}

pub fn no_overview() -> String {
    tr!(
        kk: "Natural Earth әлем шолуы керек: оны `jmaps fetch planet` әкеледі",
        ru: "нужен обзор мира Natural Earth: его приносит `jmaps fetch planet`",
        en: "the overview of the world, Natural Earth, is needed: `jmaps fetch planet` brings it")
}

/// Gives a finished dataset its place in the world. Its other files stay.
pub fn territory(data: &Path, o: &Outline) -> Result<()> {
    let region = region_dir(data, &o.region)?;
    let version = match &o.version {
        Some(v) => v.clone(),
        None => std::fs::read_to_string(region.join("current"))
            .with_context(|| {
                let id = &o.region;
                tr!(
                kk: "{id} үшін қолданыстағы нұсқа жоқ", ru: "у {id} нет действующей версии",
                en: "{id} has no current version")
            })?
            .trim()
            .to_owned(),
    };
    let dir = region.join(crate::data::plain(&version)?);
    let mut m = manifest::read(&dir)?;
    let t = match &o.poly {
        Some(poly) => add_territory(&mut m, &dir, poly, &o.countries)?,
        None => add_known(&mut m, &dir, &o.region)?,
    };
    manifest::write(&dir, &m)?;
    let (id, version, own) = (&m.id, &m.version, t.own.len());
    let area = t.limits_area() / 1e9;
    say!(
        kk: "{id} {version}: ішіндегі ел шекаралары: {own}, дерегі бар аумақ {area:.0} мың км²",
        ru: "{id} {version}: границ стран внутри: {own}, с данными {area:.0} тыс. км²",
        en: "{id} {version}: borders inside: {own}, {area:.0} thousand km² with data");
    Ok(())
}

/// Writes `territory.json` of a dataset whose features are built and enters
/// it into the manifest, which the caller writes.
pub fn add_territory(
    m: &mut Manifest,
    dir: &Path,
    poly: &Path,
    countries: &[String],
) -> Result<Territory> {
    let name = || poly.display().to_string();
    let text = std::fs::read_to_string(poly).with_context(name)?;
    let limits = territory::parse_poly(&text).with_context(name)?;
    write_territory(m, dir, limits, countries.to_vec())
}

/// [`add_territory`] for a region whose outline is in this program.
pub fn add_known(m: &mut Manifest, dir: &Path, region: &str) -> Result<Territory> {
    let limits = geosource::outlines::limits(region);
    ensure!(
        !limits.is_empty(),
        tr!(
            kk: "{region} — әлем картасының бөлігі емес; контурын --poly арқылы беріңіз",
            ru: "{region} не часть карты мира; задайте контур через --poly",
            en: "{region} is not a part of the world map; give its outline with --poly")
    );
    let codes = geosource::registry::region(region).map_or(&[][..], |r| r.iso);
    let codes = codes.iter().map(|c| (*c).to_owned()).collect();
    write_territory(m, dir, limits.to_vec(), codes)
}

fn write_territory(
    m: &mut Manifest,
    dir: &Path,
    limits: Vec<Polygon>,
    countries: Vec<String>,
) -> Result<Territory> {
    let t = territory::build(&dir.join("features.jgf"), limits, countries)?;
    let tmp = tempfile::tempdir_in(dir)?;
    let new = tmp.path().join(territory::FILE);
    std::fs::write(&new, t.to_json()?)?;
    std::fs::rename(&new, dir.join(territory::FILE))?;
    manifest::add_files(m, dir, &[territory::FILE])?;
    Ok(t)
}

/// Gives a finished dataset the heights of another. Its map, search and routes
/// stay as they are.
pub fn heights(data: &Path, o: &Heights) -> Result<()> {
    let region = region_dir(data, &o.region)?;
    let version = match &o.version {
        Some(v) => v.clone(),
        None => {
            crate::data::current(&region).with_context(|| crate::data::no_current(&o.region))?
        }
    };
    let old = region.join(crate::data::plain(&version)?);
    let mut m = manifest::read(&old)?;
    let name = o.name.as_deref().unwrap_or(&version);
    let dir = region.join(crate::data::plain(name)?);
    if let Some(from) = &o.from {
        let id = manifest::read(from)?.id;
        ensure!(
            id == m.id,
            tr!(
                kk: "бұл биіктіктер {id} аумағынікі", ru: "это высоты другого набора: {id}",
                en: "these are the heights of {id}")
        );
    }
    let take = |target: &Path| -> Result<Vec<SourceRecord>> {
        let found = match &o.from {
            Some(from) => manifest::take_terrain(from, target)?,
            None => {
                let name = target.file_name().and_then(|n| n.to_str());
                manifest::reuse_terrain(&region, name.unwrap_or_default(), None)?
            }
        };
        let some = (!found.is_empty()).then_some(found);
        some.with_context(|| {
            let id = &o.region;
            tr!(
                kk: "{id} аумағының биіктігі бар басқа нұсқасы жоқ; оны --from арқылы көрсетіңіз",
                ru: "у {id} нет другой версии с высотами; укажите набор через --from",
                en: "{id} has no other version with heights; name a dataset with --from")
        })
    };
    // A new version is put together aside, so that a failure or a break leaves
    // nothing in the way of the next try.
    let new = region.join(format!(".{name}.new"));
    let at = if dir == old { &dir } else { &new };
    if dir != old {
        ensure!(!dir.exists(), crate::package::exists(&dir));
        if new.exists() {
            std::fs::remove_dir_all(&new)?;
        }
        std::fs::create_dir_all(&new)?;
        for f in m.files.keys().filter(|f| *f != manifest::TERRAIN) {
            crate::data::share(&old.join(f), &new.join(f))?;
        }
        m.version = name.to_owned();
        m.created = manifest::now();
    }
    let records = take(at).inspect_err(|_| {
        if dir != old {
            let _ = std::fs::remove_dir_all(&new);
        }
    })?;
    m.sources
        .retain(|s| !geosource::registry::HEIGHTS.contains(&s.id.as_str()));
    m.sources.extend(records);
    manifest::add_files(&mut m, at, &[manifest::TERRAIN])?;
    manifest::write(at, &m)?;
    if dir != old {
        std::fs::rename(&new, &dir)?;
    }
    let (id, size) = (&m.id, m.files[manifest::TERRAIN].bytes as f64 / 1e6);
    say!(
        kk: "{id} {name}: биіктіктер қосылды, {size:.1} МБ", ru: "{id} {name}: высоты подключены, {size:.1} МБ",
        en: "{id} {name}: has heights now, {size:.1} MB");
    if name != version {
        say!(
            kk: "оны `jmaps use {id} {name}` қосады", ru: "включить: `jmaps use {id} {name}`",
            en: "`jmaps use {id} {name}` makes it current");
    }
    if m.files.contains_key("graph.jgf") {
        say!(
            kk: "маршруттар биіктіктерді `jmaps build {id} --only routing` командасынан кейін ескереді",
            ru: "маршруты учтут высоты после `jmaps build {id} --only routing`",
            en: "routes use the heights after `jmaps build {id} --only routing`");
    }
    Ok(())
}

fn base_terrain(data: &Path, dir: &Path, earth: &Path) -> Result<SourceRecord> {
    let source = &geosource::registry::ETOPO;
    let (version, from) = fetch::downloaded(data, source, HEIGHTS).with_context(|| {
        tr!(
            kk: "әлем биіктіктері жоқ: алдымен `jmaps fetch planet --terrain` іске қосыңыз",
            ru: "нет высот мира: сначала выполните `jmaps fetch planet --terrain`",
            en: "no heights of the world: run `jmaps fetch planet --terrain` first")
    })?;
    let mut files: Vec<PathBuf> = std::fs::read_dir(&from)?
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "tif"))
        .collect();
    files.sort();
    let file = files
        .first()
        .with_context(|| format!("no .tif in {}", from.display()))?;
    let record = SourceRecord::new(source, &version, None);
    let meta = serde_json::json!({
        "id": BASE, "version": version, "sources": [&record], "notice": source.notice,
    });
    let opts = geobuild::terrain::TerrainOptions {
        max_zoom: HEIGHTS_ZOOM,
        meta: meta.to_string(),
        ..Default::default()
    };
    let waters = geobuild::world::waters(earth).with_context(no_overview)?;
    // The old file stays whole until the new one is.
    let tmp = tempfile::tempdir_in(dir)?;
    let new = tmp.path().join(manifest::TERRAIN);
    let stats = geobuild::terrain::build_world(file, &waters, &new, &opts, &|_, _| {})?;
    std::fs::rename(&new, dir.join(manifest::TERRAIN))?;
    let (file, size, time) = (manifest::TERRAIN, stats.bytes as f64 / 1e6, stats.seconds);
    say!(
        kk: "{file}: {size:.1} МБ, {time:.0} с", ru: "{file}: {size:.1} МБ за {time:.0} с",
        en: "{file}: {size:.1} MB in {time:.0} s");
    Ok(record)
}

/// Builds the overview of the world and makes it current.
pub fn base(data: &Path, o: &Base) -> Result<()> {
    let earth = fetch::plan_natural_earth();
    let version = crate::data::plain(o.version.as_deref().unwrap_or(&earth.version))?;
    let region = data.join("datasets").join(BASE);
    let dir = region.join(version);
    std::fs::create_dir_all(&dir)?;
    let mut m = Manifest {
        schema: manifest::SCHEMA,
        id: BASE.into(),
        version: version.into(),
        body: None,
        names: [("kk", "Әлем"), ("ru", "Мир"), ("en", "World")]
            .map(|(l, n)| (l.into(), n.into()))
            .into(),
        bbox: [-180.0, -85.0, 180.0, 85.0],
        min_zoom: 0,
        max_zoom: geobuild::world::BASE_ZOOM,
        created: manifest::now(),
        sources: vec![SourceRecord::new(earth.source, &earth.version, None)],
        files: Default::default(),
    };
    let quiet = |_: &str, _: f32| {};
    let stats = geobuild::world::build_base(&earth.dir(data), &dir, &m.meta(), &quiet)
        .with_context(no_overview)?;
    let search = dir.join("search.jgf");
    geosearch::build(&dir.join("features.jgf"), &search, &m.meta(), &quiet)?;
    manifest::add_files(
        &mut m,
        &dir,
        &["features.jgf", "tiles.jgf", "search.jgf", Lands::FILE],
    )?;
    // Heights that were made once stay, in this version and in the next.
    let had = manifest::read(&dir).ok();
    let had = had.filter(|old| old.files.contains_key(manifest::TERRAIN));
    let heights = match had {
        _ if o.terrain => vec![base_terrain(data, &dir, &earth.dir(data))?],
        Some(old) => old.all_heights().cloned().collect(),
        None => manifest::reuse_terrain(&region, version, None)?,
    };
    if !heights.is_empty() {
        m.sources.extend(heights);
        manifest::add_files(&mut m, &dir, &[manifest::TERRAIN])?;
    }
    manifest::write(&dir, &m)?;
    manifest::set_current(&region, version)?;
    let (size, time) = (stats.bytes as f64 / 1e6, stats.seconds);
    say!(
        kk: "{BASE} {version} қолданыста: тайлдар {size:.1} МБ, {time:.0} с",
        ru: "{BASE} {version} действует: тайлы {size:.1} МБ, {time:.0} с",
        en: "{BASE} {version} is current: tiles {size:.1} MB, {time:.0} s");
    Ok(())
}
