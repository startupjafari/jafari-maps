//! Datasets: download, build, check.

use anyhow::{Context, Result, bail, ensure};
use geobuild::manifest::{self, Manifest, SourceRecord};
use geosource::fetch::{self, FetchError};
use geosource::pbf::PbfFile;
use geosource::registry;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Part {
    Features,
    Tiles,
    Search,
    Routing,
}

impl Part {
    const ALL: [Self; 4] = [Self::Features, Self::Tiles, Self::Search, Self::Routing];

    const fn file(self) -> &'static str {
        match self {
            Self::Features => "features.jgf",
            Self::Tiles => "tiles.jgf",
            Self::Search => "search.jgf",
            Self::Routing => "graph.jgf",
        }
    }
}

/// Names become directories: nothing but plain words is accepted.
fn plain(name: &str) -> Result<&str> {
    let ok = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    ensure!(
        !name.is_empty() && !name.starts_with('.') && name.chars().all(ok),
        "bad name {name:?}"
    );
    Ok(name)
}

pub fn region_dir(data: &Path, region: &str) -> Result<PathBuf> {
    Ok(data.join("datasets").join(plain(region)?))
}

fn known(region: &str) -> Result<&'static registry::Region> {
    registry::region(region)
        .with_context(|| format!("unknown region {region:?}; see `jmaps regions`"))
}

pub fn regions() -> Result<()> {
    for r in registry::REGIONS {
        println!("{:16} {}", r.id, r.names.join(" / "));
    }
    Ok(())
}

pub fn fetch(data: &Path, region: &str, confirm_mb: Option<u64>) -> Result<()> {
    let client = fetch::Client::default();
    let confirmed = confirm_mb.map(|m| m.saturating_mul(1_000_000));
    for plan in [
        fetch::plan_natural_earth(),
        fetch::plan_region(&client, known(region)?)?,
    ] {
        println!(
            "{} {} {}: {:.1} MB, {}",
            plan.source.name,
            plan.region,
            plan.version,
            plan.bytes() as f64 / 1e6,
            plan.source.license
        );
        let last = Mutex::new(0);
        let progress = |done: u64, all: u64| {
            let tenth = done * 10 / all.max(1);
            let mut l = last.lock().unwrap_or_else(|e| e.into_inner());
            if tenth > *l {
                *l = tenth;
                eprintln!("  {}%", tenth * 10);
            }
        };
        match fetch::download(&client, &plan, data, confirmed, &progress) {
            Ok(dir) => println!("  {}", dir.display()),
            Err(FetchError::NeedsConfirmation { bytes }) => bail!(
                "this download needs a confirmation: add --confirm-mb {}",
                bytes.div_ceil(1_000_000)
            ),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

/// The newest downloaded version whose PBF file is complete.
fn newest_source(data: &Path, region: &str) -> Result<String> {
    let dir = data.join("sources/osm").join(region);
    let mut found: Vec<String> = std::fs::read_dir(&dir)
        .with_context(|| format!("nothing is downloaded for {region}: run `jmaps fetch {region}`"))?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|v| pbf_path(data, region, v).is_file())
        .collect();
    found.sort_unstable(); // Versions are dates, YYMMDD.
    found.pop().context("no complete source file")
}

fn pbf_path(data: &Path, region: &str, version: &str) -> PathBuf {
    data.join("sources/osm")
        .join(region)
        .join(version)
        .join(format!("{region}-{version}.osm.pbf"))
}

pub fn build(
    data: &Path,
    region: &str,
    version: Option<String>,
    only: &[Part],
    max_zoom: u8,
) -> Result<()> {
    let known = known(region)?;
    let version = match version {
        Some(v) => plain(&v)?.to_owned(),
        None => newest_source(data, region)?,
    };
    let pbf = pbf_path(data, region, &version);
    let dir = region_dir(data, region)?.join(&version);
    std::fs::create_dir_all(&dir)?;
    let wanted = |p| only.is_empty() || only.contains(&p);

    let earth = fetch::plan_natural_earth();
    let header = PbfFile::open(&pbf)
        .with_context(|| format!("{}", pbf.display()))?
        .header;
    let mut m = Manifest {
        schema: manifest::SCHEMA,
        id: region.to_owned(),
        version: version.clone(),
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
            SourceRecord::new(&registry::OSM, &version, Some(&header)),
            SourceRecord::new(earth.source, &earth.version, None),
        ],
        files: Default::default(),
    };
    // Parts that are not rebuilt keep their record, so a stale or foreign
    // file is noticed by `verify` instead of being signed again.
    let old = manifest::read(&dir).ok();
    if let Some(old) = &old {
        m.files.clone_from(&old.files);
        if !wanted(Part::Tiles) {
            m.max_zoom = old.max_zoom;
        }
    }
    let osm_meta = Manifest {
        sources: m.sources[..1].to_vec(),
        ..m.clone()
    }
    .meta();

    let features = dir.join(Part::Features.file());
    for part in Part::ALL.into_iter().filter(|p| wanted(*p)) {
        let out = dir.join(part.file());
        let started = std::time::Instant::now();
        let last = Mutex::new(String::new());
        let progress = |step: &str, f: f32| {
            let mut l = last.lock().unwrap_or_else(|e| e.into_inner());
            if *l != step {
                eprintln!("  {:3.0}% {step}", f * 100.0);
                step.clone_into(&mut l);
            }
        };
        eprintln!("{}", part.file());
        match part {
            Part::Features => {
                geobuild::build_features(&pbf, &out, &osm_meta, &progress)?;
            }
            Part::Tiles => {
                let tmp = tempfile::tempdir_in(&dir)?;
                let world = tmp.path().join("world.jgf");
                geobuild::world::build(&earth.dir(data), &world, &m.meta(), &progress)
                    .with_context(|| format!("run `jmaps fetch {region}` first"))?;
                let opts = geobuild::TileOptions {
                    max_zoom,
                    world: Some(world),
                    meta: m.meta(),
                };
                geobuild::build_tiles(&features, &out, &opts, &progress)?;
            }
            Part::Search => {
                geosearch::build(&features, &out, &osm_meta, &progress)?;
            }
            Part::Routing => {
                routing::build(&pbf, &out, &osm_meta, &progress)?;
            }
        }
        manifest::add_files(&mut m, &dir, &[part.file()])?;
        println!(
            "{}: {:.1} MB in {:.0} s",
            part.file(),
            std::fs::metadata(&out)?.len() as f64 / 1e6,
            started.elapsed().as_secs_f64()
        );
    }
    m.bbox = manifest::data_bbox(&features)?;
    manifest::write(&dir, &m)?;
    manifest::set_current(&region_dir(data, region)?, &version)?;
    println!("{region} {version} is current");
    Ok(())
}

fn current(dir: &Path) -> Option<String> {
    let v = std::fs::read_to_string(dir.join("current")).ok()?;
    Some(v.trim().to_owned())
}

pub fn list(data: &Path) -> Result<()> {
    let root = data.join("datasets");
    if !root.exists() {
        println!("no datasets in {}", root.display());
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
            println!(
                "{mark} {} {} {mb:.0} MB: {}",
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
        None => current(&dir).with_context(|| format!("{region} has no current version"))?,
    };
    let dir = dir.join(version);
    let m = manifest::verify(&dir)?;
    // The sums prove that the bytes are the built ones; opening proves that
    // this program can use them.
    if m.files.contains_key(Part::Search.file()) {
        geosearch::SearchIndex::open(&dir.join(Part::Search.file()))?.verify()?;
    }
    if m.files.contains_key(Part::Routing.file()) {
        routing::Router::open(&dir.join(Part::Routing.file()))?.verify()?;
    }
    println!("{} {}: {} files are intact", m.id, m.version, m.files.len());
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
}
