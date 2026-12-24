//! `jmaps world split`: cuts a planet file into the extracts of all regions.

use crate::batch::{Reserve, free, gb, reserve, size};
use anyhow::{Context, Result, ensure};
use geobuild::split::{self, Cut, Options, Step};
use geosource::{outlines, registry};
use std::path::{Path, PathBuf};

#[derive(clap::Args)]
pub struct Split {
    /// The planet, `planet-<YYMMDD>.osm.pbf`. The MD5 in `….md5` next to it is
    /// checked on the way.
    pub planet: PathBuf,
    /// Directory for the extracts. May be on a large and slow disk.
    #[arg(long, value_name = "DIR")]
    pub out: PathBuf,
    /// Directory for files in between, on a fast disk; `world/split` in the
    /// data directory by default.
    #[arg(long, value_name = "DIR")]
    pub work: Option<PathBuf>,
    /// Stop when the files in between take more than this.
    #[arg(long, value_name = "SIZE", value_parser = size, default_value = "60GB")]
    pub work_limit: u64,
    /// Only these regions.
    #[arg(long, value_delimiter = ',')]
    pub only: Vec<String>,
    /// Cut by the outlines in this directory, `<name>.poly`, instead of by
    /// the regions of the world map.
    #[arg(long, value_name = "DIR", conflicts_with = "only")]
    pub poly: Option<PathBuf>,
    /// Space that must stay free: a directory of a disk and a size.
    #[arg(long, value_name = "DIR:SIZE", value_parser = reserve)]
    pub reserve: Vec<Reserve>,
}

fn work_dir(data: &Path) -> PathBuf {
    data.join("world/split")
}

fn cuts(o: &Split) -> Result<Vec<Cut>> {
    if let Some(dir) = &o.poly {
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
            .with_context(|| dir.display().to_string())?
            .map(|e| Ok(e?.path()))
            .collect::<Result<_>>()?;
        files.retain(|f| f.extension().is_some_and(|e| e == "poly"));
        files.sort();
        let read = |f: &PathBuf| {
            let name = f.file_stem().and_then(|n| n.to_str()).unwrap_or_default();
            let text = std::fs::read_to_string(f)?;
            let outline = geobuild::territory::parse_poly(&text);
            Ok(Cut {
                name: crate::data::plain(name)?.into(),
                outline: outline.with_context(|| f.display().to_string())?,
                last: false,
            })
        };
        return files.iter().map(read).collect();
    }
    for id in &o.only {
        ensure!(
            registry::COUNTRIES.iter().any(|r| r.id == id),
            "{id:?} is not a part of the world map; see `jmaps world plan`"
        );
    }
    let cut = |r: &registry::Region| Cut {
        name: r.file_stem().into(),
        outline: outlines::limits(r.id).to_vec(),
        // Its outline has other regions inside, which own their part. Alone
        // it is larger than it needs to be, which does no harm.
        last: r.file_stem() != r.id,
    };
    let wanted = |r: &&registry::Region| o.only.is_empty() || o.only.iter().any(|x| x == r.id);
    Ok(registry::COUNTRIES.iter().filter(wanted).map(cut).collect())
}

/// Date of the data: in the name of the file as everywhere here.
fn version(planet: &Path) -> Result<String> {
    let name = planet.file_name().and_then(|n| n.to_str());
    name.and_then(|n| n.strip_suffix(".osm.pbf")?.rsplit_once('-'))
        .map(|(_, v)| v)
        .filter(|v| v.len() == 6 && v.bytes().all(|b| b.is_ascii_digit()))
        .map(str::to_owned)
        .with_context(|| {
            format!(
                "{} has no date in its name: <name>-<YYMMDD>.osm.pbf is expected",
                planet.display()
            )
        })
}

fn md5(planet: &Path) -> Option<String> {
    let mut name = planet.as_os_str().to_owned();
    name.push(".md5");
    let text = std::fs::read_to_string(name).ok()?;
    let sum = text.split_whitespace().next()?;
    (sum.len() == 32).then(|| sum.to_owned())
}

pub fn run(data: &Path, o: &Split) -> Result<()> {
    let cuts = cuts(o)?;
    let work = o.work.clone().unwrap_or_else(|| work_dir(data));
    std::fs::create_dir_all(&work)?;
    std::fs::create_dir_all(&o.out)?;
    let version = version(&o.planet)?;
    let md5 = md5(&o.planet);
    if md5.is_none() {
        println!("there is no MD5 next to the source: it is not checked");
    }
    let may_go_on = |used: u64| {
        ensure!(
            used <= o.work_limit,
            "the files in between take {:.1} GB, more than --work-limit; the same command goes on",
            gb(used)
        );
        let own = [&work, &o.out].map(|d| Reserve {
            dir: d.clone(),
            bytes: 5_000_000_000,
        });
        for r in o.reserve.iter().chain(&own) {
            let free = free(&r.dir)?;
            ensure!(
                free >= r.bytes,
                "{:.1} GB are free on the disk of {}, {:.1} GB have to stay free; the same command \
                 goes on when there is room",
                gb(free),
                r.dir.display(),
                gb(r.bytes)
            );
        }
        Ok(())
    };
    println!("{} regions from {}", cuts.len(), o.planet.display());
    let done = split::split(&Options {
        planet: &o.planet,
        out: &o.out,
        work: &work,
        version: &version,
        cuts: &cuts,
        md5: md5.as_deref(),
        batch: 48 << 20,
        note_every: 4_000_000_000,
        may_go_on: &may_go_on,
        log: &|text| println!("{} {text}", geobuild::manifest::now()),
    })?;
    table(&done);
    Ok(())
}

fn table(s: &split::State) {
    println!(
        "{:28} {:>9} {:>11} {:>9} {:>10} {:>9} {:>9} {:>8}",
        "extract", "MB", "nodes", "outside", "ways", "for areas", "relations", "missing"
    );
    for (name, c) in s.regions.iter().zip(&s.counts) {
        println!(
            "{name:28} {:>9.1} {:>11} {:>9} {:>10} {:>9} {:>9} {:>8}",
            c.bytes as f64 / 1e6,
            c.nodes,
            c.nodes_outside,
            c.ways,
            c.ways_outside,
            c.relations,
            c.nodes_missing + c.ways_missing
        );
    }
    let sum: u64 = s.counts.iter().map(|c| c.bytes).sum();
    let time: f64 = s.seconds.iter().map(|t| t.1).sum();
    println!(
        "{:.1} GB of extracts from {:.1} GB in {time:.0} s, {:.1} GB in between; the source {}",
        gb(sum),
        gb(s.source_bytes),
        gb(s.work_peak),
        match s.checked {
            Some(true) => "is what its MD5 says",
            Some(false) => "IS DAMAGED",
            None => "was not checked",
        }
    );
    for (step, t) in &s.seconds {
        println!("  {step:?}: {t:.0} s");
    }
}

/// How far the work in the usual place is.
pub fn status(data: &Path) {
    let Some(s) = split::state(&work_dir(data)) else {
        return;
    };
    if s.step == Step::Done {
        let sum: u64 = s.counts.iter().map(|c| c.bytes).sum();
        println!(
            "planet {}: cut into {} extracts, {:.1} GB",
            s.version,
            s.ready.len(),
            gb(sum)
        );
    } else {
        println!(
            "planet {}: being cut, step {:?}, at {:.1} of {:.1} GB, {} extracts ready",
            s.version,
            s.step,
            gb(s.position),
            gb(s.source_bytes),
            s.ready.len()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split() -> Split {
        Split {
            planet: "planet-261214.osm.pbf".into(),
            out: "out".into(),
            work: None,
            work_limit: 1,
            only: vec![],
            poly: None,
            reserve: vec![],
        }
    }

    #[test]
    fn every_region_gets_the_file_that_a_run_looks_for() {
        let all = cuts(&split()).unwrap();
        assert_eq!(all.len(), registry::COUNTRIES.len());
        let mut names: Vec<&str> = all.iter().map(|c| &c.name[..]).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), all.len(), "one file for each");
        assert!(all.iter().all(|c| !c.outline.is_empty()));
        assert_eq!(all.iter().filter(|c| c.last).count(), 1, "the Caribbean");
        let few = Split {
            only: vec!["malta".into()],
            ..split()
        };
        assert_eq!(cuts(&few).unwrap()[0].name, "malta");
        let bad = Split {
            only: vec!["atlantis".into()],
            ..split()
        };
        assert!(cuts(&bad).is_err());
    }

    #[test]
    fn the_date_is_in_the_name() {
        assert_eq!(
            version(Path::new("/x/planet-261214.osm.pbf")).unwrap(),
            "261214"
        );
        for bad in [
            "planet.osm.pbf",
            "planet-latest.osm.pbf",
            "planet-261214.pbf",
        ] {
            assert!(version(Path::new(bad)).is_err(), "{bad}");
        }
    }
}
