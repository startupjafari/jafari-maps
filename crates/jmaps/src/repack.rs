//! Finished datasets once more, smaller, in a data directory of their own.
//! See `docs/GEOFORMAT.md`, "Перепаковка".

use crate::data::{current, no_current, plain, region_dir, share};
use anyhow::{Context, Result, ensure};
use clitext::{say, tr};
use geobuild::manifest::{self, FileRecord, Manifest};
use geobuild::{lean, repack, territory};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

#[derive(clap::Args)]
pub struct Repack {
    /// Regions; all that have a current version by default.
    pub regions: Vec<String>,
    /// Data directory for the smaller datasets. The old ones stay as they are.
    #[arg(long, value_name = "DIR")]
    pub out: PathBuf,
    /// Tiles from this zoom are left out and made of the objects when asked
    /// for; 0 keeps all of them.
    #[arg(long, default_value_t = 13, value_name = "ZOOM")]
    pub tiles_from: u8,
    /// Round coordinates of objects to so many 1e-7 degrees; 10 moves nothing
    /// by more than 8 cm. The tiles are built again.
    #[arg(long, default_value_t = 1, value_name = "N", value_parser = clap::value_parser!(u16).range(1..=1000))]
    pub coordinates: u16,
    /// Round heights by up to so many metres.
    #[arg(long, default_value_t = 0.0, value_name = "METRES")]
    pub heights: f64,
    /// Leave out heights deeper than this zoom
    #[arg(long, value_name = "ZOOM", value_parser = clap::value_parser!(u8).range(5..=14))]
    pub heights_to: Option<u8>,
    /// Megabytes of memory for objects that are in use.
    #[arg(long, default_value_t = 768, value_name = "MB")]
    pub memory: usize,
}

/// What was asked for; files of another wish are made again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Wish {
    program: String,
    tiles_from: u8,
    coordinates: u16,
    heights: f64,
    #[serde(default)]
    heights_to: Option<u8>,
}

/// Files that are finished, so that a broken run goes on.
#[derive(Default, Serialize, Deserialize)]
struct Done {
    wish: Option<Wish>,
    /// By name: the sum of the old file and the new one.
    files: BTreeMap<String, (String, FileRecord)>,
}

const DONE: &str = "repack.json";
const FEATURES: &str = "features.jgf";
const TILES: &str = "tiles.jgf";

pub fn run(data: &Path, o: &Repack) -> Result<()> {
    let last = Mutex::new(String::new());
    let progress = |step: &str, _: f32| {
        let mut l = last.lock().unwrap_or_else(|e| e.into_inner());
        if *l != step {
            eprintln!("  {step}");
            step.clone_into(&mut l);
        }
    };
    std::fs::create_dir_all(&o.out)?;
    let old = data.join("datasets");
    ensure!(
        old.canonicalize()
            .with_context(|| old.display().to_string())?
            != o.out.join("datasets"),
        tr!(
            kk: "--out басқа каталог болуы керек: ескі жинақтар өзгермейді",
            ru: "--out должен быть другим каталогом: старые наборы не меняются",
            en: "--out has to be another directory: the old datasets are not changed")
    );
    ensure!(
        o.heights.is_finite() && (0.0..=50.0).contains(&o.heights),
        tr!(kk: "--heights: 0–50 метр", ru: "--heights: от 0 до 50 метров", en: "--heights is 0 to 50 metres")
    );
    ensure!(
        o.tiles_from == 0 || (lean::LEAST_ZOOM..=14).contains(&o.tiles_from),
        tr!(kk: "--tiles-from: 0 немесе 12–14", ru: "--tiles-from: 0 или 12–14", en: "--tiles-from is 0 or 12 to 14")
    );
    let mut regions = o.regions.clone();
    if regions.is_empty() {
        for e in std::fs::read_dir(&old)? {
            let e = e?;
            if e.path().join("current").exists() {
                regions.extend(e.file_name().into_string());
            }
        }
        regions.sort();
    }
    let (mut before, mut after) = (0, 0);
    for r in &regions {
        let (a, b) = region(data, r, o, &progress).with_context(|| r.clone())?;
        before += a;
        after += b;
    }
    if regions.len() > 1 {
        told(
            &tr!(kk: "барлығы", ru: "всего", en: "in all"),
            before,
            after,
            None,
        );
    }
    Ok(())
}

fn told(what: &str, before: u64, after: u64, time: Option<f64>) {
    let (a, b) = (before as f64 / 1e6, after as f64 / 1e6);
    let share = 100.0 * b / a.max(1e-9);
    let time = time.map_or_else(
        String::new,
        |t| tr!(kk: ", {t:.0} с", ru: ", {t:.0} с", en: ", {t:.0} s"),
    );
    say!(
        kk: "{what}: {a:.1} → {b:.1} МБ ({share:.0} %){time}",
        ru: "{what}: {a:.1} → {b:.1} МБ ({share:.0} %){time}",
        en: "{what}: {a:.1} → {b:.1} MB ({share:.0} %){time}");
}

fn region(data: &Path, id: &str, o: &Repack, progress: geobuild::Progress) -> Result<(u64, u64)> {
    let from = region_dir(data, id)?;
    let version = current(&from).with_context(|| no_current(id))?;
    let old = from.join(plain(&version)?);
    let mut m = manifest::read(&old)?;
    let sum = |m: &Manifest| m.files.values().map(|f| f.bytes).sum::<u64>();
    let before = sum(&m);

    let part_of_world = m.files.contains_key(territory::FILE);
    let lean = o.tiles_from > 0
        && o.tiles_from <= m.max_zoom
        && m.files.contains_key(FEATURES)
        && m.files.contains_key(TILES);
    // Without the overview its tiles were made with they cannot be built.
    let round = o.coordinates > 1 && part_of_world && lean;
    let wish = Wish {
        program: env!("CARGO_PKG_VERSION").into(),
        tiles_from: if lean { o.tiles_from } else { 0 },
        coordinates: if round { o.coordinates } else { 1 },
        heights: o.heights,
        heights_to: o.heights_to,
    };
    // Addresses of tiles have the version in them and are kept for a year.
    if round {
        m.version += &format!("-c{}", o.coordinates);
    }
    if o.heights > 0.0 && m.files.contains_key(manifest::TERRAIN) {
        m.version += &format!("-h{:.0}", o.heights * 100.0);
    }
    if let (Some(z), true) = (o.heights_to, m.files.contains_key(manifest::TERRAIN)) {
        m.version += &format!("-z{z}");
    }
    let home = region_dir(&o.out, id)?;
    let target = home.join(plain(&m.version)?);
    if target.exists() {
        let have = manifest::read(&target)?;
        let (id, after) = (&m.id, sum(&have));
        say!(kk: "{id}: дайын", ru: "{id}: уже готово", en: "{id}: ready already");
        return Ok((before, after));
    }
    let dir = home.join(format!(".{}.part", m.version));
    std::fs::create_dir_all(&dir)?;
    let mut done: Done = std::fs::read(dir.join(DONE))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    if done.wish.as_ref() != Some(&wish) {
        done = Done {
            wish: Some(wish.clone()),
            ..Default::default()
        };
    }

    // The objects first: the tiles are made of the new ones.
    let mut names: Vec<String> = m.files.keys().cloned().collect();
    names.sort_by_key(|n| (n != FEATURES, n != TILES));
    for name in names {
        let want = m.files[&name].clone();
        let (from, to) = (old.join(&name), dir.join(&name));
        let kept = done.files.get(&name).is_some_and(|(sum, new)| {
            *sum == want.blake3 && std::fs::metadata(&to).is_ok_and(|f| f.len() == new.bytes)
        });
        if !kept {
            let _ = std::fs::remove_file(&to);
            let started = Instant::now();
            ensure!(
                manifest::record(&from)? == want,
                tr!(
                    kk: "{name} манифестке сай емес: файл бүлінген",
                    ru: "{name} не совпадает с манифестом: файл повреждён",
                    en: "{name} differs from the manifest: it is damaged")
            );
            match name.as_str() {
                FEATURES if round => {
                    repack::objects(&from, &to, o.coordinates, progress)?;
                }
                TILES if lean => {
                    let features = dir.join(FEATURES);
                    let tmp = tempfile::tempdir_in(&dir)?;
                    let whole = if round {
                        let new = tmp.path().join(TILES);
                        let meta = meta(&from)?;
                        let opts = geobuild::TileOptions {
                            max_zoom: m.max_zoom,
                            meta,
                            sparse_sea: true,
                            ..Default::default()
                        };
                        geobuild::build_tiles(&features, &new, &opts, progress)?;
                        new
                    } else {
                        from.clone()
                    };
                    let cache = o.memory << 20;
                    let p =
                        lean::pack(&features, &whole, None, &to, o.tiles_from, cache, progress)?;
                    let (all, out, slow, other) = (p.tiles, p.left_out, p.slow, p.other);
                    say!(
                        kk: "  плиткалар: {all}, сақталмайтыны {out}, жылдамдық үшін қалғаны {slow}, өзгеше болып, қалғаны {other}",
                        ru: "  плиток: {all}, не хранится {out}, оставлено ради скорости {slow}, вышли иными и остались {other}",
                        en: "  tiles: {all}, {out} left out, {slow} kept for speed, {other} came out different and stay");
                }
                manifest::TERRAIN => {
                    let r = repack::heights(&from, &to, o.heights, o.heights_to, progress)?;
                    if r.moved > 0.0 {
                        let far = r.moved;
                        say!(
                            kk: "  биіктіктер ең көбі {far:.2} м жылжыды",
                            ru: "  высоты сдвинулись не больше чем на {far:.2} м",
                            en: "  heights moved by {far:.2} m at most");
                    }
                }
                _ => share(&from, &to)?,
            }
            let new = manifest::record(&to)?;
            told(
                &format!("{id} {name}"),
                want.bytes,
                new.bytes,
                Some(started.elapsed().as_secs_f64()),
            );
            done.files.insert(name.clone(), (want.blake3, new));
            let tmp = dir.join(format!("{DONE}.new"));
            std::fs::write(&tmp, serde_json::to_vec(&done)?)?;
            std::fs::rename(&tmp, dir.join(DONE))?;
        }
        m.files.insert(name.clone(), done.files[&name].1.clone());
    }
    m.created = manifest::now();
    manifest::write(&dir, &m)?;
    std::fs::remove_file(dir.join(DONE))?;
    std::fs::rename(&dir, &target)?;
    manifest::set_current(&home, &m.version)?;
    let after = sum(&m);
    told(id, before, after, None);
    Ok((before, after))
}

/// The description of the tiles, which the new file has too.
fn meta(tiles: &Path) -> Result<String> {
    let c = geoformat::Container::open(tiles, geoformat::FileKind::Tiles)?;
    let tag = geoformat::features::TAG_META;
    Ok(if c.has(tag) {
        String::from_utf8(c.section(tag)?.into_owned())?
    } else {
        "{}".into()
    })
}
