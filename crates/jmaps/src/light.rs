//! Light copies of detailed countries, see [`geobuild::light`].

use crate::data::{current, no_current, plain, region_dir};
use anyhow::{Context, Result, ensure};
use clitext::{say, tr};
use geobuild::{manifest, territory};
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(clap::Args)]
pub struct Light {
    pub region: String,
    /// Data directory for the light dataset. The detailed one stays as it is.
    #[arg(long, value_name = "DIR")]
    pub out: PathBuf,
    /// The OSM extract the country was built from; without it there are no
    /// routes.
    #[arg(long, value_name = "FILE")]
    pub pbf: Option<PathBuf>,
    /// The deepest zoom with detail of its own; a deeper one magnifies it.
    #[arg(long, default_value_t = 11, value_parser = clap::value_parser!(u8).range(8..=13))]
    pub zoom: u8,
}

pub fn run(data: &Path, o: &Light) -> Result<()> {
    let from = region_dir(data, &o.region)?;
    let version = current(&from).with_context(|| no_current(&o.region))?;
    let old = from.join(plain(&version)?);
    let mut m = manifest::read(&old)?;
    // The zooms between the countries and the sea come from the world.
    ensure!(
        m.files.contains_key(territory::FILE),
        crate::world::not_a_part(&o.region)
    );
    // `created` stays: the detailed map in a hub is newer than that, so it is
    // offered as an update and replaces the light one.
    m.version = format!("{version}-light");
    m.max_zoom = m.max_zoom.min(o.zoom);
    let home = region_dir(&o.out, &o.region)?;
    let target = home.join(plain(&m.version)?);
    ensure!(!target.exists(), crate::package::exists(&target));
    let dir = home.join(format!(".{}.part", m.version));
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    std::fs::create_dir_all(&dir)?;
    let progress = |_: &str, _: f32| {};
    let meta = m.meta();
    let before = std::mem::take(&mut m.files);
    let at = |name: &str| dir.join(name);
    // With what is only seen; the dataset gets the rest.
    let shapes = at("shapes.jgf");
    let mut made = Vec::new();
    let mut step = |name: &'static str, f: &dyn Fn(&Path) -> Result<()>| -> Result<()> {
        let start = Instant::now();
        f(&at(name))?;
        let new = std::fs::metadata(at(name))?.len() as f64 / 1e6;
        let old = before.get(name).map_or(0.0, |f| f.bytes as f64 / 1e6);
        let time = start.elapsed().as_secs_f64();
        say!(
            kk: "{name}: {old:.1} → {new:.1} МБ, {time:.0} с",
            ru: "{name}: {old:.1} → {new:.1} МБ, {time:.0} с",
            en: "{name}: {old:.1} → {new:.1} MB, {time:.0} s");
        made.push(name);
        Ok(())
    };
    geobuild::light::features(&old.join("features.jgf"), &shapes, o.zoom, &progress)?;
    step("tiles.jgf", &|out| {
        let opts = geobuild::TileOptions {
            max_zoom: m.max_zoom,
            meta: meta.clone(),
            sparse_sea: true,
            ..Default::default()
        };
        geobuild::build_tiles(&shapes, out, &opts, &progress)?;
        Ok(())
    })?;
    step("search.jgf", &|out| {
        geosearch::build(&shapes, out, &meta, &progress)?;
        Ok(())
    })?;
    step("features.jgf", &|out| {
        geobuild::light::known(&shapes, out, &progress)?;
        Ok(())
    })?;
    std::fs::remove_file(&shapes)?;
    if let Some(pbf) = &o.pbf {
        step("graph.jgf", &|out| {
            routing::build_main_roads(pbf, None, out, &meta, &progress)?;
            Ok(())
        })?;
    }
    step(territory::FILE, &|out| {
        Ok(std::fs::copy(old.join(territory::FILE), out).map(drop)?)
    })?;
    manifest::add_files(&mut m, &dir, &made)?;
    manifest::write(&dir, &m)?;
    std::fs::rename(&dir, &target)?;
    manifest::set_current(&home, &m.version)?;
    let sum = |files: &std::collections::BTreeMap<String, manifest::FileRecord>| {
        files.values().map(|f| f.bytes).sum::<u64>() as f64 / 1e6
    };
    let (id, a, b) = (&m.id, sum(&before), sum(&m.files));
    let share = a / b.max(1e-9);
    say!(
        kk: "{id}: {a:.1} → {b:.1} МБ, {share:.0} есе кіші",
        ru: "{id}: {a:.1} → {b:.1} МБ, в {share:.0} раз меньше",
        en: "{id}: {a:.1} → {b:.1} MB, {share:.0} times smaller");
    println!(
        "{}",
        tr!(
        kk: "толық картасы Data Hub-та жаңарту болып көрінеді",
        ru: "подробная карта в Data Hub видна как обновление",
        en: "the detailed map is an update in the Data Hub")
    );
    Ok(())
}
