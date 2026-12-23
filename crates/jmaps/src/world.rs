//! What makes one world of many countries, see `docs/WORLD.md`.

use crate::data::region_dir;
use anyhow::{Context, Result, ensure};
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

/// Gives a finished dataset its place in the world. Its other files stay.
pub fn territory(data: &Path, o: &Outline) -> Result<()> {
    let region = region_dir(data, &o.region)?;
    let version = match &o.version {
        Some(v) => v.clone(),
        None => std::fs::read_to_string(region.join("current"))
            .with_context(|| format!("{} has no current version", o.region))?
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
    println!(
        "{} {}: {} border(s) inside, {:.0} thousand km² with data",
        m.id,
        m.version,
        t.own.len(),
        t.limits_area() / 1e9
    );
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
    let text =
        std::fs::read_to_string(poly).with_context(|| format!("reading {}", poly.display()))?;
    let limits =
        territory::parse_poly(&text).with_context(|| format!("reading {}", poly.display()))?;
    write_territory(m, dir, limits, countries.to_vec())
}

/// [`add_territory`] for a region whose outline is in this program.
pub fn add_known(m: &mut Manifest, dir: &Path, region: &str) -> Result<Territory> {
    let limits = geosource::outlines::limits(region);
    ensure!(
        !limits.is_empty(),
        "{region} is not a part of the world map; give its outline with --poly"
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

/// Builds the overview of the world and makes it current.
pub fn base(data: &Path, version: Option<&str>) -> Result<()> {
    let earth = fetch::plan_natural_earth();
    let version = crate::data::plain(version.unwrap_or(&earth.version))?;
    let region = data.join("datasets").join(BASE);
    let dir = region.join(version);
    std::fs::create_dir_all(&dir)?;
    let mut m = Manifest {
        schema: manifest::SCHEMA,
        id: BASE.into(),
        version: version.into(),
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
        .context("the archives of Natural Earth are needed: any `jmaps fetch` brings them")?;
    let search = dir.join("search.jgf");
    geosearch::build(&dir.join("features.jgf"), &search, &m.meta(), &quiet)?;
    manifest::add_files(
        &mut m,
        &dir,
        &["features.jgf", "tiles.jgf", "search.jgf", Lands::FILE],
    )?;
    manifest::write(&dir, &m)?;
    manifest::set_current(&region, version)?;
    println!(
        "{BASE} {version} is current: tiles {:.1} MB in {:.0} s",
        stats.bytes as f64 / 1e6,
        stats.seconds
    );
    Ok(())
}
