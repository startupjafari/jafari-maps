//! `jmaps world split`: cuts a planet file into the extracts of all regions.

use crate::batch::{Reserve, free, gb, reserve, size};
use anyhow::{Context, Result, ensure};
use clitext::{Lang, say, tr};
use geobuild::split::{self, Cut, Event, Options, Step};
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
            crate::world::not_a_part(id)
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
            let shown = planet.display();
            tr!(
                kk: "{shown} атауында күн жоқ: <name>-<YYMMDD>.osm.pbf күтілген",
                ru: "в имени {shown} нет даты: ожидается <name>-<YYMMDD>.osm.pbf",
                en: "{shown} has no date in its name: <name>-<YYMMDD>.osm.pbf is expected")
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
        say!(
            kk: "дереккөз жанында MD5 жоқ: ол тексерілмейді",
            ru: "рядом с исходником нет MD5: он не проверяется",
            en: "there is no MD5 next to the source: it is not checked");
    }
    let may_go_on = |used: u64| {
        let size = gb(used);
        ensure!(
            used <= o.work_limit,
            tr!(
                kk: "аралық файлдар {size:.1} ГБ алады, бұл --work-limit мәнінен көп; сол команда жұмысты жалғастырады",
                ru: "промежуточные файлы занимают {size:.1} ГБ, больше --work-limit; та же команда продолжит работу",
                en: "the files in between take {size:.1} GB, more than --work-limit; the same command goes on")
        );
        let own = [&work, &o.out].map(|d| Reserve {
            dir: d.clone(),
            bytes: 5_000_000_000,
        });
        for r in o.reserve.iter().chain(&own) {
            let free = free(&r.dir)?;
            let (have, dir, keep) = (gb(free), r.dir.display(), gb(r.bytes));
            ensure!(
                free >= r.bytes,
                tr!(
                    kk: "{dir} дискінде {have:.1} ГБ бос, {keep:.1} ГБ бос қалуы керек; орын босағанда сол команда жалғастырады",
                    ru: "на диске {dir} свободно {have:.1} ГБ, а {keep:.1} ГБ должны остаться свободными; когда место появится, та же команда продолжит",
                    en: "{have:.1} GB are free on the disk of {dir}, {keep:.1} GB have to stay free; the same command goes on when there is room")
            );
        }
        Ok(())
    };
    let (n, planet) = (cuts.len(), o.planet.display());
    say!(kk: "{planet}: {n} өңір кесіледі", ru: "{planet}: вырезается регионов: {n}", en: "{planet}: {n} regions to cut");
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
        log: &tell,
    })?;
    table(&done);
    Ok(())
}

fn tell(e: &Event) {
    let text = match *e {
        // The table is next.
        Event::Begins(Step::Done) => return,
        Event::Begins(step) => format!("{}…", step_name(step)),
        Event::At {
            step,
            done,
            of,
            between,
        } => {
            let (step, done, of, between) = (step_name(step), gb(done), gb(of), gb(between));
            tr!(
                kk: "{step}: {of:.1} ГБ ішінен {done:.1} ГБ, аралық файлдар {between:.1} ГБ",
                ru: "{step}: {done:.1} из {of:.1} ГБ, промежуточных файлов {between:.1} ГБ",
                en: "{step}: {done:.1} of {of:.1} GB, {between:.1} GB in between")
        }
        Event::Ends { step, between } => {
            let (step, between) = (step_name(step), gb(between));
            tr!(
                kk: "{step}: біткен, аралық файлдар {between:.1} ГБ",
                ru: "{step}: сделано, промежуточных файлов {between:.1} ГБ",
                en: "{step}: finished, {between:.1} GB in between")
        }
    };
    println!("{} {text}", geobuild::manifest::now());
}

fn table(s: &split::State) {
    let head = |l: [&str; 8]| {
        println!(
            "{:28} {:>10} {:>11} {:>9} {:>10} {:>11} {:>9} {:>8}",
            l[0], l[1], l[2], l[3], l[4], l[5], l[6], l[7]
        );
    };
    head(match clitext::lang() {
        Lang::Kk => [
            "үзінді",
            "МБ",
            "нүкте",
            "сыртта",
            "жол",
            "аумаққа",
            "байланыс",
            "жоқ",
        ],
        Lang::Ru => [
            "выгрузка",
            "МБ",
            "узлов",
            "снаружи",
            "путей",
            "для площ.",
            "отношений",
            "нет",
        ],
        Lang::En => [
            "extract",
            "MB",
            "nodes",
            "outside",
            "ways",
            "for areas",
            "relations",
            "missing",
        ],
    });
    for (name, c) in s.regions.iter().zip(&s.counts) {
        println!(
            "{name:28} {:>10.1} {:>11} {:>9} {:>10} {:>11} {:>9} {:>8}",
            c.bytes as f64 / 1e6,
            c.nodes,
            c.nodes_outside,
            c.ways,
            c.ways_outside,
            c.relations,
            c.nodes_missing + c.ways_missing
        );
    }
    let sum = gb(s.counts.iter().map(|c| c.bytes).sum());
    let time: f64 = s.seconds.iter().map(|t| t.1).sum();
    let (from, between) = (gb(s.source_bytes), gb(s.work_peak));
    say!(
        kk: "{from:.1} ГБ дереккөзден {sum:.1} ГБ үзінді, {time:.0} с, аралық файлдар ең көбі {between:.1} ГБ",
        ru: "выгрузок {sum:.1} ГБ из {from:.1} ГБ за {time:.0} с, промежуточных файлов не больше {between:.1} ГБ",
        en: "{sum:.1} GB of extracts from {from:.1} GB in {time:.0} s, at most {between:.1} GB in between");
    match s.checked {
        Some(true) => {
            say!(kk: "дереккөз MD5-ке сай", ru: "исходник соответствует своему MD5", en: "the source is what its MD5 says")
        }
        Some(false) => {
            say!(kk: "ДЕРЕККӨЗ БҮЛІНГЕН", ru: "ИСХОДНИК ПОВРЕЖДЁН", en: "THE SOURCE IS DAMAGED")
        }
        None => {
            say!(kk: "дереккөз тексерілген жоқ", ru: "исходник не проверялся", en: "the source was not checked")
        }
    }
    for (step, t) in &s.seconds {
        let step = step_name(*step);
        say!(kk: "  {step}: {t:.0} с", ru: "  {step}: {t:.0} с", en: "  {step}: {t:.0} s");
    }
}

fn step_name(step: Step) -> String {
    match step {
        Step::Nodes => tr!(kk: "нүктелердің орны", ru: "места узлов", en: "places of nodes"),
        Step::Ways => tr!(kk: "жолдар", ru: "пути", en: "ways"),
        Step::Areas => tr!(kk: "тұтас аумақтар", ru: "целые площади", en: "whole areas"),
        Step::Relations => tr!(kk: "байланыстар", ru: "отношения", en: "relations"),
        Step::Checksum => tr!(kk: "бақылау қосындысы", ru: "контрольная сумма", en: "checksum"),
        Step::Extracts => {
            tr!(kk: "үзінділерге нүктелер жазу", ru: "запись узлов в выгрузки", en: "nodes into extracts")
        }
        Step::Join => {
            tr!(kk: "үзінділерді аяқтау", ru: "завершение выгрузок", en: "finishing extracts")
        }
        Step::Done => tr!(kk: "дайын", ru: "готово", en: "done"),
    }
}

/// How far the work in the usual place is.
pub fn status(data: &Path) {
    let Some(s) = split::state(&work_dir(data)) else {
        return;
    };
    let (version, ready) = (&s.version, s.ready.len());
    if s.step == Step::Done {
        let sum = gb(s.counts.iter().map(|c| c.bytes).sum());
        say!(
            kk: "ғаламшар {version}: {ready} үзіндіге кесілген, {sum:.1} ГБ",
            ru: "планета {version}: разрезана на выгрузки: {ready}, {sum:.1} ГБ",
            en: "planet {version}: cut into {ready} extracts, {sum:.1} GB");
    } else {
        let (step, at, all) = (step_name(s.step), gb(s.position), gb(s.source_bytes));
        say!(
            kk: "ғаламшар {version} кесілуде: {step}, {all:.1} ГБ ішінен {at:.1} ГБ, дайын үзінді: {ready}",
            ru: "планета {version} разрезается: {step}, {at:.1} из {all:.1} ГБ, готово выгрузок: {ready}",
            en: "planet {version} is being cut: {step}, at {at:.1} of {all:.1} GB, {ready} extracts ready");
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
