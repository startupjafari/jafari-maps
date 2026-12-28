//! What each layer means and how its numbers get their colors.
//!
//! Words, legends and ranges are in `data/layers.json`; dates, steps and
//! citations come from the catalog, so that they are those of the files that
//! were really used. A layer without its files is left out.

mod grids;
pub mod objects;
mod tables;

use crate::build::layers::{Group, Info, Legend, Origin, Text};
use crate::build::recipe::{Science, Shelf};
use crate::build::{Layer, Paint, stamp};
use crate::catalog::{self, Product};
use crate::read::{Grid, Raster};
use crate::warp::{Part, Sources};
use crate::{missions, names};
use anyhow::{Context, Result, bail, ensure};
use geocore::{Body, Frame};
use serde::Deserialize;
use std::path::{Path, PathBuf};

const LAYERS: &str = include_str!("../data/layers.json");

/// Where a file of the catalog is, by its name.
pub type Find<'a> = &'a dyn Fn(&str) -> Option<PathBuf>;

#[derive(Debug, Deserialize)]
struct Numbers {
    /// `terrain`: those of the heights of the dataset.
    from: Option<String>,
    unit: String,
    decimals: u8,
    /// Smallest and largest number to be expected.
    range: (f64, f64),
}

/// A line of `data/layers.json`.
#[derive(Debug, Deserialize)]
struct Entry {
    id: String,
    group: Group,
    names: Text,
    description: Text,
    default_opacity: f64,
    base: bool,
    legend: Option<Legend>,
    values: Option<Numbers>,
    processing: Text,
    caveat: Option<Text>,
    /// Products to make it of, the best set first; coarse maps come before
    /// the finer ones that lie over them.
    sets: Vec<Vec<String>>,
}

fn entries() -> Result<Vec<Entry>> {
    serde_json::from_str(LAYERS).context("data/layers.json")
}

/// A product with its files on this machine, in the order of the catalog.
struct Stock {
    product: &'static Product,
    files: Vec<PathBuf>,
}

impl Stock {
    /// `None`: a file is missing.
    fn of(id: &str, find: Find) -> Result<Option<Self>> {
        let product = catalog::product(id).with_context(|| format!("no product {id:?}"))?;
        let files: Option<Vec<PathBuf>> = product.files.iter().map(|f| find(f.name)).collect();
        Ok(files.map(|files| Self { product, files }))
    }

    /// Files whose names, in small letters, are as wanted.
    fn named(&self, wanted: impl Fn(&str) -> bool) -> Vec<&Path> {
        let fits = |p: &&PathBuf| {
            let name = p.file_name().and_then(|n| n.to_str());
            name.is_some_and(|n| wanted(&n.to_ascii_lowercase()))
        };
        let all = self.files.iter().filter(fits);
        all.map(PathBuf::as_path).collect()
    }

    fn one(&self, ending: &str) -> Result<&Path> {
        let first = self.named(|n| n.ends_with(ending)).first().copied();
        first.with_context(|| format!("{}: no {ending}", self.product.id))
    }
}

/// Layers of a body that can be made of the files at hand, and the names of
/// those that cannot.
pub fn layers(find: Find, body: &'static Body) -> Result<(Vec<Layer>, Vec<String>)> {
    let (mut made, mut missing) = (Vec::new(), Vec::new());
    for e in entries()? {
        match chosen(&e, find, body)? {
            Some(set) => {
                let id = e.id.clone();
                made.push(layer(e, &set, body).with_context(|| format!("layer {id}"))?);
            }
            None => missing.push(e.id),
        }
    }
    Ok((made, missing))
}

/// All that this module adds to a dataset.
pub fn collect(shelf: &Shelf, body: &'static Body) -> Result<Science> {
    let mut science = Science::default();
    if catalog::products().all(|p| p.body != body.id) {
        return Ok(science);
    }
    let find = |name: &str| shelf.one(name).map(Path::to_owned);
    let (made, missing) = layers(&find, body)?;
    science.layers = made;
    // A layer names one source; the others of its set are recorded as well.
    for e in entries()? {
        for s in chosen(&e, &find, body)?.unwrap_or_default() {
            let day = s.product.published.unwrap_or("0").to_owned();
            science.sources.push((s.product.source.to_owned(), day));
        }
    }
    if !missing.is_empty() {
        eprintln!("no files for the layers: {}", missing.join(", "));
    }
    let gazetteer = shelf.all(|n| n.starts_with("MOON_NOMENCLATURE") && n.ends_with(".ZIP"));
    let Some(gazetteer) = gazetteer.first() else {
        return Ok(science);
    };
    let sites = missions::build()?;
    let maps = maps(&find, body)?;
    let list = objects::build(&names::read(gazetteer)?, &maps, &sites, body)?;
    science
        .texts
        .push(("objects.json".into(), serde_json::to_string(&list)?));
    let checked = sites["checked"].as_str().context("no day of the sites")?;
    let of_sites = missions::REGISTRY.map(|id| (id.to_owned(), checked.to_owned()));
    science.sources.extend(of_sites);
    Ok(science)
}

/// Maps for the cards of the objects.
fn maps(find: Find, body: &Body) -> Result<objects::Maps> {
    let known = |product: &str, layer: &str| -> Result<Option<objects::Known>> {
        let Some(s) = Stock::of(product, find)? else {
            return Ok(None);
        };
        let mut all = open(layer, &s, body).with_context(|| product.to_owned())?;
        ensure!(all.len() == 1, "{product}: not one map");
        objects::Known::new(all.remove(0), &s).map(Some)
    };
    let mut heights: Vec<objects::Known> = Vec::new();
    for product in [
        "lola-ldem-16",
        "lola-ldem-118m",
        "lola-ldem-75n-240m",
        "lola-ldem-75s-240m",
        "lola-ldem-60n-120m",
        "lola-ldem-60s-120m",
    ] {
        heights.extend(known(product, "lola-height")?);
    }
    // The same map as under the ground of the dataset, see `recipe::heights`.
    let step = |k: &objects::Known| {
        let step = k.raster.grid.spacing(body.radius);
        pole(&k.raster).map_or(step, |_| step / crate::build::recipe::POLAR)
    };
    heights.sort_by(|a, b| step(a).total_cmp(&step(b)));
    Ok(objects::Maps {
        heights,
        geology: known("usgs-geology-raster", "geology")?,
        iron: known("lp-iron-half", "iron")?,
        titanium: known("lp-titanium-2", "titanium")?,
    })
}

/// The best set that is whole.
fn chosen(e: &Entry, find: Find, body: &Body) -> Result<Option<Vec<Stock>>> {
    for set in &e.sets {
        let stock: Option<Vec<Stock>> = (set.iter())
            .map(|id| Stock::of(id, find))
            .collect::<Result<_>>()?;
        if let Some(stock) = stock.filter(|s| s.iter().all(|s| s.product.body == body.id)) {
            return Ok(Some(stock));
        }
    }
    Ok(None)
}

fn layer(e: Entry, set: &[Stock], body: &'static Body) -> Result<Layer> {
    let classes = matches!(e.legend, Some(Legend::Classes { .. }));
    let mut rasters = Vec::new();
    for s in set {
        rasters.extend(open(&e.id, s, body).with_context(|| s.product.id)?);
    }
    // Maps of other kinds under one layer are brought to its bytes in `open`.
    let eight_bits = rasters.iter().any(Raster::is_picture);
    let paint = match e.legend {
        Some(_) => Paint::Legend,
        None => Paint::Photo {
            black: 0.0,
            white: if eight_bits { 255.0 } else { 65535.0 },
            gamma: 1.0,
        },
    };
    let frames = Frame::ALL
        .into_iter()
        .filter(|f| *f == Frame::Main || rasters.iter().any(|r| reaches(r, *f)))
        .collect();
    let mut parts: Vec<Part> = Vec::new();
    let kept = KEPT / rasters.len().max(1);
    for r in rasters.into_iter().map(|r| r.keep(kept)) {
        // A map of a pole over another one comes in smoothly.
        let over = parts.iter().any(|p| lies_under(&p.raster, &r));
        let edge = r.grid.reach(r.width, r.height).filter(|_| over);
        parts.push(match edge {
            Some(edge) => Part::polar(r, edge),
            None => Part::everywhere(r),
        });
    }
    let files: Vec<PathBuf> = set.iter().flat_map(|s| s.files.clone()).collect();
    // Other colors make other pictures of the same files.
    let stamp = format!("{}{}", stamp(&files)?, serde_json::to_string(&e.legend)?);
    let products: Vec<_> = set.iter().map(|s| s.product).collect();
    let info = info(&e, &products)?;
    let from_terrain = (e.values.as_ref())
        .is_some_and(|v| v.from.as_deref() == Some(crate::build::layers::TERRAIN));
    let (values, range) = match e.values {
        Some(v) => (Some((v.unit, v.decimals)), v.range),
        None => (None, (0.0, 1.0)),
    };
    Ok(Layer {
        info,
        sources: Sources::new(parts, body, classes)?,
        paint,
        frames,
        max_zoom: None,
        values,
        from_terrain,
        range,
        stamp,
    })
}

/// The line of `layers.json`, with what the catalog knows of the products. A
/// day that no source gives stays empty.
fn info(e: &Entry, set: &[&'static Product]) -> Result<Info> {
    let first = set.first().context("a layer of nothing")?;
    let source = first.source().context("a product without a source")?;
    let list = |of: fn(&Product) -> &'static str| {
        let mut all: Vec<&str> = Vec::new();
        for p in set {
            if !all.contains(&of(p)) {
                all.push(of(p));
            }
        }
        all.join("; ")
    };
    let mut thanks: Vec<&str> = Vec::new();
    for s in set.iter().filter_map(|p| p.source()) {
        if !thanks.contains(&s.attribution) {
            thanks.push(s.attribution);
        }
    }
    let day = |d: Option<&str>| d.unwrap_or_default().to_owned();
    let days = |of: fn(&Product) -> Option<&'static str>| set.iter().filter_map(move |p| of(p));
    Ok(Info {
        id: e.id.clone(),
        group: e.group,
        names: e.names.clone(),
        description: e.description.clone(),
        frames: Default::default(),
        // Finer maps of the poles add nothing to a map of everything.
        coverage: if first.coverage == "global" {
            "global".into()
        } else {
            list(|p| p.coverage)
        },
        default_opacity: e.default_opacity,
        base: e.base,
        legend: e.legend.clone(),
        values: None,
        resolution_m: first.resolution_m.context("a product without a step")?,
        acquired: [
            day(days(|p| p.acquired[0]).min()),
            day(days(|p| p.acquired[1]).max()),
        ],
        published: day(days(|p| p.published).max()),
        source: Origin {
            id: source.id.into(),
            product: list(|p| p.files[0].name),
            url: first.files[0].url.into(),
            citation: list(|p| p.citation),
            license: source.license.into(),
            attribution: thanks.join("; "),
        },
        processing: e.processing.clone(),
        caveat: e.caveat.clone(),
    })
}

/// Whether it is a map of the south pole; `None`: of no pole.
fn pole(r: &Raster) -> Option<bool> {
    match r.grid {
        Grid::Cylindrical { .. } => None,
        Grid::Stereographic { south, .. } => Some(south),
    }
}

fn reaches(r: &Raster, f: Frame) -> bool {
    pole(r).is_none_or(|south| f == if south { Frame::South } else { Frame::North })
}

fn lies_under(below: &Raster, above: &Raster) -> bool {
    pole(above).is_some_and(|p| pole(below).is_none_or(|q| p == q))
}

/// Maps in a product for a layer.
fn open(id: &str, s: &Stock, body: &Body) -> Result<Vec<Raster>> {
    let one = |r: Raster| Ok(vec![r]);
    let whole = |w, h| Grid::whole(w, h, -180.0);
    match id {
        "lola-height" => {
            let path = s.one(".lbl").or_else(|_| s.one(".tif"))?;
            one(Raster::open(path, body)?.heights(body))
        }
        "lroc-color" => one(grids::unplaced(s.one(".tif")?, body, whole)?),
        "plagioclase" | "pyroxene" | "olivine" => {
            let path = s.one(&format!("{id}.tiff"))?;
            // The file has no place in it: it begins at 70° N, 180° W.
            let grid = |w: usize, h: usize| {
                let step = (360.0 / w as f64, -140.0 / h as f64);
                Grid::Cylindrical {
                    lon: -180.0 + step.0 / 2.0,
                    lat: 70.0 + step.1 / 2.0,
                    step,
                }
            };
            one(grids::unplaced(path, body, grid)?)
        }
        "geology" => one(geology(s.one(".zip")?, body)?),
        "iron" | "hydrogen" => one(tables::half_degrees(s.one(".dat")?)?),
        "titanium" => one(tables::cells(s.one(".txt")?, ',', 0, 4)?),
        // Limits follow the number of the cell; W_TH comes after ten others.
        "thorium" => one(tables::cells(s.one(".tab")?, ' ', 1, 14)?),
        "neutrons" => one(tables::lend(&s.named(|n| n.ends_with(".dat")))?),
        "ice-signs" => one(grids::outlines(s.one(".zip")?, 140.0, 330_000.0, body)?),
        "ice-depth" => ["north.tab", "south.tab"]
            .into_iter()
            .map(|f| tables::triangles(s.one(f)?, f == "south.tab", body))
            .collect(),
        "temperature-day" | "temperature-night" => {
            let day = id == "temperature-day";
            let mark = if day {
                "d_004_img.lbl"
            } else {
                "n_004_img.lbl"
            };
            let all: Vec<Raster> = (s.named(|n| n.ends_with(mark)).into_iter())
                .map(|p| Raster::open(p, body))
                .collect::<Result<_>>()?;
            one(grids::extreme(&all, day)?)
        }
        // The finer product has both.
        "gravity-bouguer" => one(Raster::open(s.one("_boug_l660.lbl")?, body)?),
        "gravity-freeair" => {
            let mark = |n: &str| n.contains("_anom_") && n.ends_with(".lbl");
            let path = s.named(mark).first().copied().context("no free-air map")?;
            one(Raster::open(path, body)?)
        }
        "sunlight" => one(Raster::open(light(s)?, body)?.rescale(100.0, 0.0)),
        "permanent-shadow" => {
            let ready = s.named(|n| n.starts_with("lpsr") && n.ends_with(".lbl"));
            match ready.first() {
                Some(path) => one(Raster::open(path, body)?),
                // The label of the share of sunlight: 0 is permanent shadow.
                None => one(grids::map(&Raster::open(light(s)?, body)?, |v| {
                    f32::from(v == 0.0)
                })?),
            }
        }
        "lroc-wac" => {
            let all = s.files.iter().map(|p| {
                let r = Raster::open(p, body)?;
                let measured = !r.is_picture();
                Ok(if measured {
                    r.rescale(WAC_BYTES.0, WAC_BYTES.1)
                } else {
                    r
                })
            });
            all.collect()
        }
        "titanium-oxide" | "ice-favorability" => {
            s.files.iter().map(|p| Raster::open(p, body)).collect()
        }
        _ => bail!("nobody knows how to read it"),
    }
}

/// Unpacked blocks that the maps of a layer keep together, bytes. A pole on a
/// map of 400 m needs all rows from 60° on.
const KEPT: usize = 768 << 20;

/// The mosaic of the USGS is the same photographs in bytes; those of the poles
/// have the share of the light that the ground sends back. A line through 1209
/// places between 60.5° and 70° of both hemispheres, whose means differ from it
/// by 3 of the 255 levels.
const WAC_BYTES: (f64, f64) = (1485.5, -2.7);

/// Numbers of the units of the geologic map.
fn geology(path: &Path, body: &Body) -> Result<Raster> {
    grids::zipped(path, "Moon_64ppd.tif", body, |w, h| {
        Grid::whole(w, h, -180.0)
    })
}

fn light(s: &Stock) -> Result<&Path> {
    let all = s.named(|n| n.starts_with("avgvisib") && n.ends_with(".lbl"));
    all.first().copied().context("no map of sunlight")
}

/// Names of the classes of a layer by their numbers.
fn class_names(layer: &str) -> Result<Vec<(u16, Text)>> {
    let e = entries()?.into_iter().find(|e| e.id == layer);
    let Some(Legend::Classes { items }) = e.and_then(|e| e.legend) else {
        bail!("{layer:?} has no classes");
    };
    ensure!(!items.is_empty(), "{layer:?} has no classes");
    Ok(items.into_iter().map(|i| (i.code, i.names)).collect())
}

#[cfg(test)]
mod tests;
