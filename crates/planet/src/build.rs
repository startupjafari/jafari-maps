//! Files of a dataset, see `docs/MOON.md`, section 2.
//!
//! Every file is made in two steps: tiles go into a work file, which a run
//! that was stopped goes on with, and then into the finished file, which
//! appears whole. The manifest is the last one.

mod bring;
pub mod extend;
pub mod layers;
mod paint;
mod pyramid;
pub mod recipe;
mod spool;

pub use paint::Paint;

use crate::read::patiently;
use crate::warp::{Layout, SIDE, Sources};
use anyhow::{Context, Result, ensure};
pub use bring::bring;
use geobuild::manifest::{self, Manifest, SourceRecord};
use geocore::mercator::TileId;
use geocore::{Body, Frame};
use geoformat::raster::{BLOBS, SAMPLES};
use geoformat::{ContainerWriter, FileKind};
use paint::Palette;
use pyramid::{Content, grow};
use rayon::prelude::*;
use spool::{Done, Spool};
use std::fs::File;
use std::path::{Path, PathBuf};
use tilepack::TileType;
use tilepack::pmtiles;

/// Another result of the same sources needs another number.
const RECIPE: u32 = 1;
/// Deepest zoom of heights in the format.
const MAX_ZOOM: u8 = geoformat::raster::MAX_ZOOM;
/// The altimeter gives half metres.
const HEIGHT_STEP: u16 = 50;

/// Hears what is made and which part of it is done.
pub type Told<'a> = &'a (dyn Fn(&str, f32) + Sync);

pub struct Builder<'a> {
    body: &'static Body,
    dir: PathBuf,
    work: PathBuf,
    done: Done,
    /// The current version and what its files were made of.
    former: Option<(PathBuf, Done)>,
    manifest: Manifest,
    layers: Vec<layers::Info>,
    skipped: Vec<layers::Skipped>,
    told: Told<'a>,
}

/// The files are readable and have no value for any place of a frame.
#[derive(Debug)]
struct Nothing;

impl std::fmt::Display for Nothing {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("the sources have nothing for it")
    }
}

impl std::error::Error for Nothing {}

/// A layer of numbers or pictures.
pub struct Layer {
    /// `frames` and `values` are filled in here.
    pub info: layers::Info,
    pub sources: Sources,
    pub paint: Paint,
    pub frames: Vec<Frame>,
    /// Instead of the zoom of the finest source.
    pub max_zoom: Option<u8>,
    /// Unit and digits after the point of its numbers, to answer at a place.
    /// Not for photographs.
    pub values: Option<(String, u8)>,
    /// These numbers are the heights of the dataset: no file has them again.
    pub from_terrain: bool,
    /// Smallest and largest number to be expected; others are kept as well,
    /// a little less exactly.
    pub range: (f64, f64),
    /// Stands for the sources: another one makes the files anew.
    pub stamp: String,
    /// Records of the registry that it needs: id and version.
    pub records: Vec<(String, String)>,
}

/// `terrain.jgf`, `terrain-north.jgf`…
pub fn file_name(stem: &str, frame: Frame, ending: &str) -> String {
    match frame {
        Frame::Main => format!("{stem}.{ending}"),
        f => format!("{stem}-{}.{ending}", f.id()),
    }
}

/// `lro-wac-main.pmtiles`: layers always name their frame.
pub fn layer_file(id: &str, frame: Frame, ending: &str) -> String {
    format!("{id}-{}.{ending}", frame.id())
}

/// Which state a source file is in: name, size and time of the last change.
pub fn stamp(paths: &[PathBuf]) -> Result<String> {
    let mut out = String::new();
    for p in paths {
        let m = std::fs::metadata(p).with_context(|| p.display().to_string())?;
        let name = p.file_name().unwrap_or_default().to_string_lossy();
        let time = m.modified()?.duration_since(std::time::UNIX_EPOCH)?;
        out += &format!("{name} {} {}\n", m.len(), time.as_secs());
    }
    Ok(out)
}

/// Scale and middle that let numbers from `low` to `high` lie within ±150 m
/// of a height file, whose hundredths are its steps.
fn stored((low, high): (f64, f64)) -> (f64, f64) {
    let least = ((high - low) / 300.0).max(1e-9);
    let ten = 10f64.powf(least.log10().floor());
    let scale = [1.0, 2.0, 5.0, 10.0]
        .map(|k| k * ten)
        .into_iter()
        .find(|s| *s >= least * 0.999_999)
        .unwrap_or(ten * 10.0);
    // A decimal number to its last digit, not the sum of errors of doubles.
    let round = |v: f64| format!("{v:.12}").parse().unwrap_or(v);
    let offset = ((low + high) / 2.0 / scale / 10.0).round() * scale * 10.0;
    (round(scale), round(offset))
}

impl<'a> Builder<'a> {
    /// `dir` is the directory of the version; `work` is best on a fast disk:
    /// files are made there and come to `dir` ready.
    pub fn new(dir: &Path, work: &Path, manifest: Manifest, told: Told<'a>) -> Result<Self> {
        let body = manifest.body().context("an unknown body")?;
        std::fs::create_dir_all(dir)?;
        std::fs::create_dir_all(work)?;
        let kept = |version: &str| dir.with_file_name(format!(".built-{version}"));
        let list = work.join("done");
        // A finished version that is built again.
        let own = kept(&manifest.version);
        if !list.exists() && own.exists() {
            std::fs::copy(&own, &list)?;
        }
        let current = std::fs::read_to_string(dir.with_file_name("current")).unwrap_or_default();
        let current = current.trim();
        let former = (!current.is_empty() && current != manifest.version)
            .then(|| {
                Ok::<_, anyhow::Error>((dir.with_file_name(current), Done::open(&kept(current))?))
            })
            .transpose()?;
        Ok(Self {
            body,
            dir: dir.to_owned(),
            work: work.to_owned(),
            done: Done::open(&list)?,
            former,
            manifest,
            layers: Vec::new(),
            skipped: Vec::new(),
            told,
        })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn body(&self) -> &'static Body {
        self.body
    }

    /// A file that depends on nothing but `stamp`, unless it is there.
    /// Returns whether it was made.
    pub fn file(
        &mut self,
        name: &str,
        stamp: &str,
        make: impl FnOnce(&Path) -> Result<()>,
    ) -> Result<bool> {
        let plan = format!("{RECIPE}\n{name}\n{stamp}");
        let plan = blake3::hash(plan.as_bytes()).to_hex().to_string();
        let path = self.dir.join(name);
        let ready = (self.done.is(name, &plan) && path.exists()) || self.take(name, &plan)?;
        if !ready {
            (self.told)(name, 0.0);
            // It may be the very file of the version before: see `take`.
            if path.exists() {
                std::fs::remove_file(&path)?;
            }
            // Archives are put in order at the end: on a slow disk that would
            // take longer than the work itself.
            let fresh = self.work.join(name);
            make(&fresh).with_context(|| format!("making {name}"))?;
            bring_over(&fresh, &path).with_context(|| path.display().to_string())?;
            self.done.add(name, &plan)?;
        }
        (self.told)(name, 1.0);
        manifest::add_files(&mut self.manifest, &self.dir, &[name])?;
        Ok(!ready)
    }

    /// The same file of the version before: layers take hours, and an update
    /// between versions carries only what differs.
    fn take(&self, name: &str, plan: &str) -> Result<bool> {
        let Some((dir, done)) = &self.former else {
            return Ok(false);
        };
        let (from, to) = (dir.join(name), self.dir.join(name));
        if !done.is(name, plan) || !from.exists() {
            return Ok(false);
        }
        let part = self.dir.join(format!("{name}.part"));
        for old in [&part, &to] {
            if old.exists() {
                std::fs::remove_file(old)?;
            }
        }
        // `file` removes such a file before it writes a new one.
        if std::fs::hard_link(&from, &to).is_err() {
            std::fs::copy(&from, &part).with_context(|| from.display().to_string())?;
            std::fs::rename(&part, &to)?;
        }
        self.done.add(name, plan)?;
        Ok(true)
    }

    /// Sources that the dataset is made of; each is named once.
    pub fn source(&mut self, record: SourceRecord) {
        if !self.manifest.sources.contains(&record) {
            self.manifest.sources.push(record);
        }
    }

    /// A spool for tiles that depend on `stamp`.
    fn spool(&self, name: &str, stamp: &str) -> Result<Spool> {
        let plan = blake3::hash(format!("{RECIPE}\n{name}\n{stamp}").as_bytes());
        Spool::open(&self.work.join(format!("{name}.part")), plan.as_bytes())
    }

    /// Heights of the ground in every frame, metres above the sphere.
    pub fn terrain(&mut self, sources: &Sources, max_zoom: Option<u8>, stamp: &str) -> Result<()> {
        ensure!(sources.bands() == 1, "heights have one band");
        for frame in Frame::ALL {
            let zoom = max_zoom.unwrap_or(sources.best_zoom(frame)).min(MAX_ZOOM);
            let name = file_name("terrain", frame, "jgf");
            let content = Content::Heights {
                step_cm: HEIGHT_STEP,
            };
            self.raster(&name, sources, frame, zoom, content, stamp, &[])?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn raster(
        &mut self,
        name: &str,
        sources: &Sources,
        frame: Frame,
        max_zoom: u8,
        content: Content,
        stamp: &str,
        more: &[(&str, serde_json::Value)],
    ) -> Result<()> {
        let stamp = format!("{stamp}\n{max_zoom} {content:?} {more:?}");
        let mut spool = None;
        let mut meta: serde_json::Map<_, _> = serde_json::from_str(&self.manifest.meta())?;
        meta.insert("body".into(), self.body.id.into());
        meta.insert("frame".into(), frame.id().into());
        meta.insert("max_zoom".into(), max_zoom.into());
        meta.insert("bbox".into(), serde_json::json!(whole_map()));
        for (k, v) in more {
            meta.insert((*k).into(), v.clone());
        }
        let work = self.spool(name, &stamp);
        let told = self.told;
        self.file(name, &stamp, |path| {
            let mut s = work?;
            let part = |f: f32| told(name, f * 0.95);
            grow(&mut s, sources, frame, max_zoom, content, &part)?;
            let keys = s.keys();
            ensure!(!keys.is_empty(), Nothing);
            let mut file = ContainerWriter::create(path, FileKind::Raster)?;
            let meta = serde_json::Value::Object(meta).to_string();
            file.section(geoformat::features::TAG_META, meta.as_bytes())?;
            let mut set = file.blobs(BLOBS)?;
            for key in keys {
                if let Some(blob) = s.get(key)? {
                    set.push(key, &blob)?;
                }
            }
            set.finish()?;
            file.finish()?;
            spool = Some(s);
            Ok(())
        })?;
        self.sweep(spool, name)
    }

    /// The work file of a finished one is not needed any more.
    fn sweep(&self, spool: Option<Spool>, name: &str) -> Result<()> {
        if let Some(s) = spool {
            return s.remove();
        }
        let left = self.work.join(format!("{name}.part"));
        if left.exists() {
            std::fs::remove_file(left)?;
        }
        Ok(())
    }

    /// Pictures and numbers of a layer, and its line in `layers.json`. `false`:
    /// its sources have no value at all, and it is among the skipped ones.
    pub fn layer(&mut self, layer: Layer) -> Result<bool> {
        let Layer {
            mut info,
            sources,
            paint,
            frames,
            max_zoom,
            values,
            from_terrain,
            range,
            stamp,
            records: _,
        } = layer;
        let palette = Palette::new(&paint, info.legend.as_ref())?;
        let content = match (&palette, &info.legend) {
            (Palette::Photo { black, white, .. }, _) => Content::Numbers {
                low: *black,
                high: *white,
            },
            (Palette::Ramp { low, high, .. }, _) => Content::Numbers {
                low: *low,
                high: *high,
            },
            (Palette::Classes(_), _) => Content::Names,
        };
        let names = content == Content::Names;
        info.frames.clear();
        info.values = None;
        let mut empty = Vec::new();
        for frame in frames {
            let zoom = max_zoom.unwrap_or(sources.best_zoom(frame));
            let stamp = format!("{stamp}\n{zoom}");
            match self.pictures(&info, &sources, frame, zoom, content, &palette, &stamp) {
                Err(e) if e.is::<Nothing>() => {
                    empty.push((frame, e));
                    continue;
                }
                done => done?,
            }
            let zooms = layers::Zooms {
                min_zoom: 0,
                max_zoom: zoom,
            };
            info.frames.insert(frame.id().into(), zooms);
            let Some((unit, decimals)) = &values else {
                continue;
            };
            if from_terrain {
                info.values = Some(layers::Values {
                    from: Some(layers::TERRAIN.into()),
                    scale: 1.0,
                    offset: 0.0,
                    unit: unit.clone(),
                    decimals: *decimals,
                });
                continue;
            }
            let (scale, offset) = if names { (1.0, 0.0) } else { stored(range) };
            let name = layer_file(&info.id, frame, "values.jgf");
            let content = Content::Heights {
                step_cm: if names { 100 } else { 1 },
            };
            let more = [("scale", scale.into()), ("offset", offset.into())];
            let scaled = sources.stored_as(scale, offset);
            let zoom = zoom.min(MAX_ZOOM);
            self.raster(&name, &scaled, frame, zoom, content, &stamp, &more)?;
            info.values = Some(layers::Values {
                from: None,
                scale,
                offset,
                unit: unit.clone(),
                decimals: *decimals,
            });
        }
        if info.frames.is_empty() {
            for (frame, _) in empty {
                self.sweep(None, &layer_file(&info.id, frame, "pmtiles"))?;
            }
            self.skipped.push(layers::Skipped::no_values(&info));
            return Ok(false);
        }
        // Something is wrong with a layer that lacks one frame only.
        if let Some((_, e)) = empty.pop() {
            return Err(e);
        }
        info.check()?;
        self.layers.push(info);
        Ok(true)
    }

    #[allow(clippy::too_many_arguments)]
    fn pictures(
        &mut self,
        info: &layers::Info,
        sources: &Sources,
        frame: Frame,
        zoom: u8,
        content: Content,
        palette: &Palette,
        stamp: &str,
    ) -> Result<()> {
        let name = layer_file(&info.id, frame, "pmtiles");
        // The numbers do not change with the colors.
        let mut spool = None;
        let work = self.spool(&name, &format!("{stamp}\n{content:?}"));
        let bands = sources.bands();
        let mut stamp = format!("{stamp}\n{:?}\n{content:?}", info.legend);
        let last = palette.packing(bands, true);
        if last != palette.packing(bands, false) {
            stamp += &format!("\n{last:?}");
        }
        let told = self.told;
        let metadata = serde_json::json!({
            "name": info.names.en, "description": info.description.en,
            "attribution": info.source.attribution, "license": info.source.license,
            "body": self.body.id, "crs": self.body.crs, "frame": frame.id(),
        });
        self.file(&name, &stamp, |path| {
            let mut s = work?;
            grow(&mut s, sources, frame, zoom, content, &|f| {
                told(&name, f * 0.8);
            })?;
            let keys = s.keys();
            ensure!(!keys.is_empty(), Nothing);
            let options = pmtiles::Options::pictures(TileType::Webp, metadata);
            let mut out = pmtiles::Writer::create(path, options)?;
            for (i, batch) in keys.chunks(256).enumerate() {
                told(&name, 0.8 + 0.2 * (i * 256) as f32 / keys.len() as f32);
                let ready: Vec<Option<Vec<u8>>> = batch
                    .par_iter()
                    .map(|k| {
                        let blob = s.get(*k)?.context("a tile of the work file")?;
                        let v = content.unpack(&blob, SIDE * SIDE * bands)?;
                        let last = TileId::from_key(*k).is_some_and(|t| t.z == zoom);
                        palette.picture(&v, bands, SIDE, palette.packing(bands, last))
                    })
                    .collect::<Result<_>>()?;
                for (k, picture) in batch.iter().zip(ready) {
                    let t = TileId::from_key(*k).context("a tile of the work file")?;
                    if let Some(p) = picture {
                        out.add(t.z, t.x, t.y, &p)?;
                    }
                }
            }
            out.finish()?;
            spool = Some(s);
            Ok(())
        })?;
        self.sweep(spool, &name)
    }

    /// Writes `layers.json` and the manifest; the dataset is complete then.
    pub fn finish(mut self) -> Result<Manifest> {
        let text = serde_json::to_string_pretty(&self.layers)? + "\n";
        let stamp = text.clone();
        self.file(layers::FILE, &stamp, |p| write_text(p, &text))?;
        if !self.skipped.is_empty() {
            let text = serde_json::to_string_pretty(&self.skipped)? + "\n";
            self.file(layers::SKIPPED, &text, |p| write_text(p, &text))?;
        }
        let deepest = (self.layers.iter())
            .flat_map(|l| l.frames.values().map(|z| z.max_zoom))
            .max();
        self.manifest.max_zoom = self.manifest.max_zoom.max(deepest.unwrap_or(0));
        self.manifest.created = manifest::now();
        manifest::write(&self.dir, &self.manifest)?;
        Ok(self.manifest)
    }
}

/// The square of the map, in the degrees of its frame.
fn whole_map() -> [f64; 4] {
    let edge = geocore::mercator::MAX_LAT;
    [-180.0, -edge, 180.0, edge]
}

/// Moves a finished file, also to another disk; nobody sees a half of it.
fn bring_over(from: &Path, to: &Path) -> Result<()> {
    use std::io::{Read, Write};
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    let mut part = to.as_os_str().to_owned();
    part.push(".part");
    let (mut r, mut w) = (File::open(from)?, File::create(&part)?);
    let mut d = vec![0; 1 << 20];
    loop {
        let n = r.read(&mut d)?;
        let mut left = &d[..n];
        while !left.is_empty() {
            let n = patiently(|| w.write(left))?;
            ensure!(n > 0, "the disk takes no more");
            left = &left[n..];
        }
        if n == 0 {
            break;
        }
    }
    w.sync_all()?;
    drop(w);
    std::fs::rename(&part, to)?;
    Ok(std::fs::remove_file(from)?)
}

/// Under a temporary name first, so that nobody sees a half.
pub fn write_text(path: &Path, text: &str) -> Result<()> {
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    std::fs::write(&part, text)?;
    Ok(std::fs::rename(&part, path)?)
}

/// Opens a finished file of numbers and decodes every tile.
pub fn verify_raster(path: &Path) -> Result<u64> {
    geobuild::terrain::verify(path)?;
    let file = geoformat::Container::open(path, FileKind::Raster)?;
    Ok(file.blobs(BLOBS)?.len())
}

/// Reads every picture of a finished file.
pub fn verify_pictures(path: &Path) -> Result<()> {
    Ok(tilepack::pmtiles::Reader::open(path)?.check()?)
}

const _: () = assert!(SAMPLES == Layout::Corners.side());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_takes_what_has_not_changed_and_leaves_the_old_one_whole() {
        let root = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let source = geosource::registry::source("lola").unwrap();
        let source = SourceRecord::new(source, "1", None);
        let build = |version: &str, stamps: [&str; 2]| {
            let manifest = serde_json::from_value(serde_json::json!({
                "schema": manifest::SCHEMA, "id": "moon", "version": version, "body": "moon",
                "names": {}, "bbox": [-180, -90, 180, 90], "min_zoom": 0, "max_zoom": 0,
                "created": "",
                "sources": [source],
            }))
            .unwrap();
            let (dir, work) = (root.path().join(version), work.path().join(version));
            let mut b = Builder::new(&dir, &work, manifest, &|_, _| {}).unwrap();
            let made = ["a.json", "b.json"].map(|name| {
                let stamp = stamps[usize::from(name == "b.json")];
                b.file(name, stamp, |p| write_text(p, stamp)).unwrap()
            });
            b.finish().unwrap();
            let list = root.path().join(format!(".built-{version}"));
            std::fs::copy(work.join("done"), list).unwrap();
            std::fs::remove_dir_all(work).unwrap();
            std::fs::write(root.path().join("current"), version).unwrap();
            made
        };
        let text = |file: &str| std::fs::read_to_string(root.path().join(file)).unwrap();
        assert_eq!(build("1", ["x", "y"]), [true, true]);
        assert_eq!(build("2", ["x", "z"]), [false, true]);
        assert_eq!(
            (text("2/a.json"), text("2/b.json")),
            ("x".into(), "z".into())
        );
        // The same version again, with another content of a taken file.
        assert_eq!(build("2", ["w", "z"]), [true, false]);
        assert_eq!(
            (text("1/a.json"), text("2/a.json")),
            ("x".into(), "w".into())
        );
    }

    #[test]
    fn a_layer_without_a_value_is_left_out_and_other_errors_stop() {
        use crate::read::{Grid, Raster};
        use crate::warp::Part;
        let root = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let known = geosource::registry::source("lend").unwrap();
        let manifest = serde_json::from_value(serde_json::json!({
            "schema": manifest::SCHEMA, "id": "moon", "version": "1", "body": "moon",
            "names": {}, "bbox": [-180, -90, 180, 90], "min_zoom": 0, "max_zoom": 0,
            "created": "", "sources": [SourceRecord::new(known, "1", None)],
        }))
        .unwrap();
        let layer = |id: &str, data: Vec<f32>, whole: bool| {
            let text = serde_json::json!({"kk": id, "ru": id, "en": id});
            let info = serde_json::from_value(serde_json::json!({
                "id": id, "group": "temperature", "names": text, "description": text,
                "frames": {}, "coverage": "global", "default_opacity": 1, "base": false,
                "legend": {"kind": "ramp", "unit": "1", "stops": [[0, "#000000"], [9, "#ffffff"]]},
                "values": null, "resolution_m": 1000, "acquired": ["", ""], "published": "",
                "source": {"id": "lend", "product": "a.dat", "url": "https://a", "citation": "a",
                    "license": known.license, "attribution": known.attribution},
                "processing": text, "caveat": null,
            }))
            .unwrap();
            let body = &geocore::body::MOON;
            let grid = if whole {
                Grid::whole(36, 18, -180.0)
            } else {
                Grid::Cylindrical {
                    lon: -1.75,
                    lat: 0.85,
                    step: (0.1, -0.1),
                }
            };
            let map = Raster::from_memory(grid, 36, 18, &data).unwrap();
            Layer {
                info,
                sources: Sources::new(vec![Part::everywhere(map)], body, false).unwrap(),
                paint: Paint::Legend,
                frames: Frame::ALL.into(),
                max_zoom: Some(1),
                values: Some(("1".into(), 1)),
                from_terrain: false,
                range: (0.0, 9.0),
                stamp: id.into(),
                records: Vec::new(),
            }
        };
        let dir = root.path().join("1");
        let mut b = Builder::new(&dir, work.path(), manifest, &|_, _| {}).unwrap();
        let (none, some) = (vec![f32::NAN; 36 * 18], vec![5.0; 36 * 18]);
        assert!(!b.layer(layer("nothing", none, true)).unwrap());
        assert!(b.layer(layer("full", some.clone(), true)).unwrap());
        // Values only where the maps of the poles do not reach, though all
        // frames were promised.
        assert!(b.layer(layer("half", some.clone(), false)).is_err());
        // And a layer that cannot be painted.
        let mut bad = layer("bad", some, true);
        bad.info.legend = None;
        assert!(b.layer(bad).is_err());
        let m = b.finish().unwrap();
        assert!(!m.files.keys().any(|f| f.starts_with("nothing")));
        assert!(std::fs::read_dir(work.path()).unwrap().all(|f| {
            let name = f.unwrap().file_name();
            !name.to_string_lossy().starts_with("nothing")
        }));
        let ids = |l: &[layers::Info]| l.iter().map(|l| l.id.clone()).collect::<Vec<_>>();
        assert_eq!(
            ids(&layers::read(&dir.join(layers::FILE)).unwrap()),
            ["full"]
        );
        let text = std::fs::read(dir.join(layers::SKIPPED)).unwrap();
        let skipped: Vec<layers::Skipped> = serde_json::from_slice(&text).unwrap();
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].id, "nothing");
        assert!(m.files.contains_key(layers::SKIPPED));
    }

    #[test]
    fn numbers_fit_the_format() {
        for range in [
            (0.0, 400.0),
            (-1.5, 1.5),
            (0.0, 0.001),
            (-600.0, 1100.0),
            (20.0, 21.0),
        ] {
            let (scale, offset) = stored(range);
            for v in [range.0, range.1] {
                assert!(
                    ((v - offset) / scale).abs() <= 160.0,
                    "{range:?} {scale} {offset}"
                );
            }
            // At least three thousand steps for the range.
            assert!(
                (range.1 - range.0) / (scale * 0.01) > 3000.0,
                "{range:?} {scale}"
            );
        }
    }
}
