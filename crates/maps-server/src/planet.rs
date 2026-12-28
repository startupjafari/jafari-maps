//! What a dataset of another body has besides the common files: polar frames,
//! layers of pictures and numbers, cards, missions, the sky. The contract is
//! in `docs/MOON.md`.

use crate::data::{Dataset, Manifest, TileSet, plain};
use crate::terrain::{HeightCache, TerrainSet};
use anyhow::{Context, bail, ensure};
use bytes::Bytes;
use geocore::mercator::MAX_LAT;
use geocore::{Body, Coord, Frame, TileId};
use geoformat::raster;
use geoformat::{Container, FileKind};
use serde::Deserialize;
use serde_json::Value;
use serde_json::value::RawValue;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, OnceLock};
use tilepack::TileType;
use tilepack::{pmtiles, tiles3d};

pub mod measure;

/// Photographs in the manifest: `photo-<name>`.
const PHOTO: &str = "photo-";
/// Sets of 3D Tiles in the manifest: `models-<id>.zip`.
const MODELS: (&str, &str) = ("models-", ".zip");
/// The largest JSON file, bytes.
const MAX_JSON: u64 = 64 << 20;
const MAX_LAYERS: usize = 256;

/// What the server has to know of an entry of `layers.json`; the rest goes to
/// the client as it is.
#[derive(Deserialize)]
struct Described {
    id: String,
    frames: BTreeMap<String, Zooms>,
    #[serde(default)]
    legend: Option<Legend>,
    #[serde(default)]
    values: Option<Values>,
    source: Origin,
}

#[derive(Clone, Copy, Deserialize)]
struct Zooms {
    min_zoom: u8,
    max_zoom: u8,
}

#[derive(Deserialize)]
struct Legend {
    kind: String,
}

/// The number is the stored one times `scale` plus `offset`.
#[derive(Clone, Copy, Debug, Deserialize)]
struct Values {
    /// Where it is stored, when not in files of the layer.
    #[serde(default)]
    from: Option<Stored>,
    #[serde(default = "one")]
    scale: f64,
    #[serde(default)]
    offset: f64,
    #[serde(default)]
    decimals: Option<u8>,
}

fn one() -> f64 {
    1.0
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Stored {
    /// The heights of the dataset, metres.
    Terrain,
}

#[derive(Deserialize)]
struct Origin {
    license: String,
    attribution: String,
}

pub struct Layer {
    pub id: String,
    pictures: Vec<(Frame, Pictures)>,
    values: Option<Values>,
    /// Codes of classes: a number between two of them means nothing.
    classes: bool,
    numbers: Vec<(Frame, TerrainSet)>,
}

pub struct Pictures {
    file: pmtiles::Reader,
    zooms: std::ops::RangeInclusive<u8>,
    /// Identifies the file in `ETag`.
    tag: String,
}

impl Pictures {
    pub fn etag(&self, t: TileId) -> String {
        format!("\"{}-{:x}\"", self.tag, t.key())
    }

    pub fn has_zoom(&self, z: u8) -> bool {
        self.zooms.contains(&z)
    }

    /// `None`: nothing there.
    pub fn get(&self, t: TileId) -> tilepack::Result<Option<(Bytes, &'static str)>> {
        let Some(tile) = self.file.get(t.z, t.x, t.y)? else {
            return Ok(None);
        };
        Ok(Some(picture(tile)?))
    }
}

/// Only a picture leaves the server under this address: a page or a script in
/// its place would run with the rights of the map.
pub fn picture(file: Vec<u8>) -> tilepack::Result<(Bytes, &'static str)> {
    match TileType::of(&file) {
        TileType::Unknown | TileType::Mvt => Err(tilepack::Error::Damaged("not a picture")),
        kind => Ok((file.into(), kind.mime())),
    }
}

/// A file that is sent as it is.
pub struct Whole {
    pub json: Bytes,
    pub gzip: Bytes,
    pub etag: String,
}

impl Whole {
    fn new(json: Vec<u8>, sum: &str) -> anyhow::Result<Self> {
        let mut z = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut z, &json)?;
        Ok(Self {
            json: json.into(),
            gzip: z.finish()?.into(),
            etag: format!("\"{}\"", tag(sum)),
        })
    }
}

/// An object among the others of the body.
pub struct Ranked {
    pub id: String,
    pub class: String,
    pub names: Value,
    pub position: Value,
    /// By the names of [`MEASURES`]; `None`: not known of this one.
    pub numbers: [Option<f64>; 3],
}
/// Facts of a card that objects are compared by.
pub const MEASURES: [&str; 3] = ["diameter_m", "depth_m", "height_m"];

#[derive(Default)]
pub struct Planet {
    pub tiles: Vec<(Frame, Arc<TileSet>)>,
    pub terrain: Vec<(Frame, TerrainSet)>,
    pub layers: Vec<Layer>,
    /// `layers.json` without what has no files.
    pub described: Vec<Value>,
    objects: BTreeMap<String, Box<RawValue>>,
    /// The numbers of all objects side by side, made when first asked for.
    pub ranks: OnceLock<Vec<Ranked>>,
    /// 3D Tiles that somebody made or brought, by their ids.
    pub models: BTreeMap<String, tiles3d::Set>,
    pub missions: Option<Whole>,
    pub ephemeris: Option<Whole>,
    /// From and to, as the file writes them.
    pub term: Option<(Value, Value)>,
}

fn tag(sum: &str) -> String {
    let plain = sum.chars().filter(char::is_ascii_alphanumeric);
    plain.take(16).collect()
}

/// `tiles-north.jgf`; the main frame has no name in it.
fn polar(stem: &str, frame: Frame) -> String {
    match frame {
        Frame::Main => format!("{stem}.jgf"),
        f => format!("{stem}-{}.jgf", f.id()),
    }
}

fn json_file(path: &Path) -> anyhow::Result<Vec<u8>> {
    let len = std::fs::metadata(path)?.len();
    ensure!(len <= MAX_JSON, "{len} bytes are too many");
    Ok(std::fs::read(path)?)
}

/// Opens a file of the manifest after its size and sum are checked; those that
/// fail are remembered by the caller, those that are not listed are passed over.
pub type Open<'a> = &'a mut dyn FnMut(&str, &mut dyn FnMut(&Path, &str) -> anyhow::Result<()>);

impl Planet {
    pub fn open(m: &Manifest, open: Open) -> Self {
        let mut p = Self::default();
        for frame in [Frame::North, Frame::South] {
            open(&polar("tiles", frame), &mut |path, sum| {
                let file = Container::open(path, FileKind::Tiles)?;
                let set = TileSet::new(file, geoformat::tile::BLOBS, sum)?;
                p.tiles.push((frame, Arc::new(set)));
                Ok(())
            });
            open(&polar("terrain", frame), &mut |path, sum| {
                p.terrain.push((frame, TerrainSet::open(path, sum)?));
                Ok(())
            });
        }
        let mut described: Vec<Value> = Vec::new();
        open("layers.json", &mut |path, _| {
            described = serde_json::from_slice(&json_file(path)?)?;
            ensure!(described.len() <= MAX_LAYERS, "too many layers");
            for l in &described {
                p.layers.push(Layer::check(l, m)?);
            }
            let mut ids: Vec<_> = p.layers.iter().map(|l| &l.id).collect();
            ids.sort();
            ensure!(ids.windows(2).all(|w| w[0] != w[1]), "a layer twice");
            Ok(())
        });
        if p.layers.len() != described.len() {
            // Refused as a whole, and the caller knows why.
            p.layers.clear();
            described.clear();
        }
        for (l, about) in p.layers.iter_mut().zip(&described) {
            l.open(about, open);
        }
        p.described = described;
        open("objects.json", &mut |path, _| {
            #[derive(Deserialize)]
            struct Id {
                id: String,
            }
            let all: Vec<Box<RawValue>> = serde_json::from_slice(&json_file(path)?)?;
            for o in all {
                let Id { id } = serde_json::from_str(o.get()).context("an object without id")?;
                ensure!(p.objects.insert(id, o).is_none(), "an object twice");
            }
            Ok(())
        });
        let of = |name: &str| {
            let id = name.strip_prefix(MODELS.0)?.strip_suffix(MODELS.1)?;
            Some(id.to_owned())
        };
        let models: Vec<String> = m.files().filter_map(|f| of(f.0)).collect();
        for id in models {
            open(&format!("{}{id}{}", MODELS.0, MODELS.1), &mut |path, _| {
                let set = tiles3d::Set::open(path)?;
                p.models.insert(id.clone(), set);
                Ok(())
            });
        }
        open("missions.json", &mut |path, sum| {
            let json = json_file(path)?;
            let _: BTreeMap<String, &RawValue> = serde_json::from_slice(&json)?;
            p.missions = Some(Whole::new(json, sum)?);
            Ok(())
        });
        open("ephemeris.json", &mut |path, sum| {
            #[derive(Deserialize)]
            struct Term {
                from: Value,
                to: Value,
            }
            let json = json_file(path)?;
            let t: Term = serde_json::from_slice(&json)?;
            let whole = Whole::new(json, sum)?;
            (p.ephemeris, p.term) = (Some(whole), Some((t.from, t.to)));
            Ok(())
        });
        p
    }

    pub fn layer(&self, id: &str) -> Option<&Layer> {
        self.layers.iter().find(|l| l.id == id)
    }

    pub fn objects(&self) -> impl Iterator<Item = (&str, &RawValue)> {
        self.objects.iter().map(|(id, o)| (&id[..], &**o))
    }

    pub fn object(&self, id: &str) -> Option<&RawValue> {
        self.objects.get(id).map(|o| &**o)
    }
}

/// The name in the manifest of a photograph that is asked for.
pub fn photo_file(name: &str) -> Option<String> {
    let name = name.strip_prefix(PHOTO).unwrap_or(name);
    plain(name, 90).then(|| format!("{PHOTO}{name}"))
}

impl Layer {
    /// Without its files.
    fn check(about: &Value, m: &Manifest) -> anyhow::Result<Self> {
        let d = Described::deserialize(about).context("an entry of layers.json")?;
        let id = &d.id;
        ensure!(plain(id, 64), "name of a layer");
        ensure!(!d.frames.is_empty(), "{id} has no frames");
        for (name, z) in &d.frames {
            let frame = Frame::by_id(name).with_context(|| format!("{id}: frame {name:?}"))?;
            ensure!(
                z.min_zoom <= z.max_zoom && z.max_zoom <= geocore::mercator::MAX_ZOOM,
                "{id}: zooms"
            );
            let file = format!("{id}-{}.pmtiles", frame.id());
            ensure!(m.files().any(|f| f.0 == file), "{file} is not there");
        }
        // Data without a licence notice must not be published.
        ensure!(
            !d.source.license.trim().is_empty() && !d.source.attribution.trim().is_empty(),
            "{id} has no license or attribution"
        );
        if let Some(v) = d.values {
            let sound = v.scale.is_finite() && v.scale != 0.0 && v.offset.is_finite();
            ensure!(sound, "{id}: scale of the values");
            let is = |f: Frame| {
                let file = match v.from {
                    Some(Stored::Terrain) => polar("terrain", f),
                    None => values_file(id, f),
                };
                m.files().any(|x| x.0 == file)
            };
            ensure!(Frame::ALL.into_iter().any(is), "{id} has no file of values");
        }
        Ok(Self {
            id: d.id,
            pictures: Vec::new(),
            values: d.values,
            classes: d.legend.is_some_and(|l| l.kind == "classes"),
            numbers: Vec::new(),
        })
    }

    fn open(&mut self, about: &Value, open: Open) {
        for frame in Frame::ALL {
            let zooms = Zooms::deserialize(&about["frames"][frame.id()]);
            if let Ok(z) = zooms {
                let name = format!("{}-{}.pmtiles", self.id, frame.id());
                open(&name, &mut |path, sum| {
                    let file = pmtiles::Reader::open(path)?;
                    if file.header().compression != tilepack::Compression::None {
                        bail!("pictures that are packed once more");
                    }
                    let pictures = Pictures {
                        file,
                        zooms: z.min_zoom..=z.max_zoom,
                        tag: tag(sum),
                    };
                    self.pictures.push((frame, pictures));
                    Ok(())
                });
            }
            if self.values.is_some_and(|v| v.from.is_none()) {
                open(&values_file(&self.id, frame), &mut |path, sum| {
                    self.numbers.push((frame, TerrainSet::open(path, sum)?));
                    Ok(())
                });
            }
        }
    }

    pub fn pictures(&self, frame: Frame) -> Option<&Pictures> {
        let found = self.pictures.iter().find(|p| p.0 == frame);
        found.map(|p| &p.1)
    }

    pub fn has_values(&self) -> bool {
        match self.values {
            Some(v) => v.from.is_some() || !self.numbers.is_empty(),
            None => false,
        }
    }

    /// What the layer says at true coordinates; `None`: nothing.
    pub fn value(
        &self,
        d: &Dataset,
        cache: &HeightCache,
        p: [f64; 2],
    ) -> geoformat::Result<Option<f64>> {
        let Some(v) = self.values else {
            return Ok(None);
        };
        let grids = match v.from {
            Some(Stored::Terrain) => Grids::heights(d, cache),
            None => {
                let own = self.numbers.iter().map(|(f, s)| (*f, s));
                Grids::new(d.manifest.body(), cache, own)
            }
        };
        let found = grids.at(p, 0.0, self.classes)?;
        Ok(found.map(|(n, _)| {
            let n = n * v.scale + v.offset;
            let k = 10f64.powi(v.decimals.unwrap_or(6).min(9).into());
            (n * k).round() / k
        }))
    }
}

fn values_file(id: &str, frame: Frame) -> String {
    format!("{id}-{}.values.jgf", frame.id())
}

/// The same numbers in several frames.
pub struct Grids<'a> {
    around: f64,
    sets: Vec<(Frame, &'a TerrainSet)>,
    cache: &'a HeightCache,
}

/// Of three frames at most, by the distance between samples: the frame, the
/// place in it, the zoom.
type Choice<'a> = (f64, &'a TerrainSet, Coord, u8);

impl<'a> Grids<'a> {
    pub fn new(
        body: &Body,
        cache: &'a HeightCache,
        sets: impl Iterator<Item = (Frame, &'a TerrainSet)>,
    ) -> Self {
        Self {
            around: std::f64::consts::TAU * body.radius,
            sets: sets.collect(),
            cache,
        }
    }

    pub fn heights(d: &'a Dataset, cache: &'a HeightCache) -> Self {
        let main = d.terrain.iter().map(|t| (Frame::Main, t));
        let polar = d.planet.iter().flat_map(|p| &p.terrain);
        let sets = main.chain(polar.map(|(f, t)| (*f, t)));
        Self::new(d.manifest.body(), cache, sets)
    }

    pub fn is_empty(&self) -> bool {
        self.sets.is_empty()
    }

    /// The number at true coordinates and how far apart the samples it is made
    /// of are, metres. `step`: a grid this coarse is enough. The finest frame
    /// is asked first; where it has nothing, the others.
    pub fn at(
        &self,
        [lon, lat]: [f64; 2],
        step: f64,
        nearest: bool,
    ) -> geoformat::Result<Option<(f64, f64)>> {
        let mut choices: Vec<Choice> = Vec::with_capacity(3);
        for (frame, set) in &self.sets {
            let (l, p) = frame.forward(lon, lat);
            if p.abs() > MAX_LAT {
                continue;
            }
            // Between the samples of zoom 0, on the ground.
            let whole = self.around * p.to_radians().cos() / raster::CELLS as f64;
            let grid = |z: u8| whole / f64::from(1u32 << z);
            let deepest = set.info.max_zoom;
            let z = (0..deepest).find(|z| grid(*z) <= step).unwrap_or(deepest);
            choices.push((grid(z), set, Coord::from_degrees(l, p), z));
        }
        choices.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (grid, set, at, z) in choices {
            let (tile, u, v) = raster::locate(at, z);
            let Some(t) = self.cache.tile(set, tile)? else {
                continue;
            };
            let n = if nearest {
                let cell = |f: f64| (f * raster::CELLS as f64).round() as usize;
                t.at(cell(u), cell(v))
            } else {
                t.sample(u, v)
            };
            if let Some(n) = n {
                return Ok(Some((n.into(), grid)));
            }
        }
        Ok(None)
    }
}
