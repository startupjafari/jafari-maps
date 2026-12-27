//! Tiles of satellite mosaics, for the source that shows them.

use anyhow::{Context, Result, bail};
use clitext::{say, tr};
use dataengine::mosaic;
use geosource::outlines;
use std::path::PathBuf;

#[derive(clap::Args)]
pub struct Pictures {
    /// Source the pictures are for, such as `esa-worldcover-s2`.
    pub source: String,
    /// Directory with GeoTIFF sheets of one degree: red, green and blue, 16 bits.
    pub sheets: PathBuf,
    /// File to write. A stopped run goes on from `<file>.part`.
    pub to: PathBuf,
    /// The deepest zoom; by default as deep as the sheets go.
    #[arg(long)]
    pub max_zoom: Option<u8>,
    /// Region of `jmaps regions`: outside of it the picture ends softly.
    /// Otherwise it ends with the sheets.
    #[arg(long, value_name = "REGION")]
    pub within: Option<String>,
    #[arg(long, default_value_t = 3, value_parser = clap::value_parser!(u8).range(1..=64))]
    pub threads: u8,
}

#[derive(clap::Args)]
pub struct Smaller {
    /// Pictures of a source in the state directory: `engine/sources/<source>.db`.
    /// It is only read; stop the server before you put the copy in its place.
    pub from: PathBuf,
    /// File to write. A stopped run goes on.
    pub to: PathBuf,
    /// Quality of WebP.
    #[arg(long, default_value_t = 85, value_parser = clap::value_parser!(u8).range(1..=100))]
    pub quality: u8,
    #[arg(long, default_value_t = 3, value_parser = clap::value_parser!(u8).range(1..=64))]
    pub threads: u8,
}

/// For photographs; see [`mosaic::smaller`].
pub fn smaller(o: &Smaller) -> Result<()> {
    let mut last = u64::MAX;
    let mut told = |done: u64, all: u64| {
        let percent = done * 100 / all.max(1);
        if percent != last {
            eprintln!("  {percent:3}%");
            last = percent;
        }
    };
    let r = mosaic::smaller(&o.from, &o.to, o.quality, o.threads.into(), &mut told)?;
    let (tiles, new) = (r.tiles, r.converted);
    let (a, b) = (r.bytes_before as f64 / 1e6, r.bytes as f64 / 1e6);
    say!(
        kk: "{tiles} сурет, оның {new} WebP болды: {a:.0} → {b:.0} МБ",
        ru: "картинок {tiles}, из них стали WebP {new}: {a:.0} → {b:.0} МБ",
        en: "{tiles} pictures, {new} became WebP: {a:.0} → {b:.0} MB");
    Ok(())
}

pub fn make(o: &Pictures) -> Result<()> {
    let id = &o.source;
    let source = dataengine::builtin_source(id).with_context(|| {
        tr!(
            kk: "{id:?} деген дереккөз жоқ",
            ru: "нет источника {id:?}",
            en: "there is no source {id:?}")
    })?;
    let within = o.within.as_deref().map_or(&[][..], outlines::limits);
    if let Some(region) = o.within.as_deref().filter(|_| within.is_empty()) {
        bail!(tr!(
            kk: "{region:?} өңірінің шекарасы белгісіз; `jmaps regions` қараңыз",
            ru: "граница региона {region:?} неизвестна; список — `jmaps regions`",
            en: "the outline of {region:?} is not known; see `jmaps regions`"));
    }
    let options = mosaic::Options {
        max_zoom: o.max_zoom,
        within: within.to_vec(),
        threads: o.threads.into(),
    };
    let mut last = usize::MAX;
    let mut told = |done: usize, all: usize| {
        let percent = done * 100 / all.max(1);
        if percent != last {
            eprintln!("  {percent:3}%");
            last = percent;
        }
    };
    let made = mosaic::make(
        &source,
        mosaic::Input::Directory(&o.sheets),
        &o.to,
        &options,
        &mut told,
    )?;
    report(&o.to, &made);
    Ok(())
}

pub fn report(to: &std::path::Path, made: &mosaic::Made) {
    for z in &made.zooms {
        let (zoom, tiles, size) = (z.zoom, z.tiles, z.bytes as f64 / 1e6);
        println!("z{zoom:<2} {tiles:7} {size:9.1} MB");
    }
    let (file, sheets) = (to.display(), made.sheets);
    let tiles: u64 = made.zooms.iter().map(|z| z.tiles).sum();
    let (size, time) = (made.bytes as f64 / 1e6, made.seconds);
    say!(
        kk: "{file}: {sheets} парақтан {tiles} тайл, {size:.0} МБ, {time:.0} с. Серверге «Деректер орталығы» арқылы орнатылады",
        ru: "{file}: {tiles} тайлов из {sheets} листов, {size:.0} МБ, {time:.0} с. На сервер ставится в «Центре данных»",
        en: "{file}: {tiles} tiles of {sheets} sheets, {size:.0} MB, {time:.0} s. Install it on the server in the Data Center");
}
