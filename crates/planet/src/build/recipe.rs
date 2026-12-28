//! A whole dataset of a body out of a directory with its sources.
//!
//! Files are found by the names that their publishers gave them, whatever
//! directory they are in. What is there decides what the dataset has: the
//! heights are made of the finest maps, and each pole of its own.

use super::{Builder, Layer, Told, stamp, write_text};
use crate::catalog::{self, Tier};
use crate::check;
use crate::read::{Grid, Raster};
use crate::warp::{Part, Sources};
use crate::{ephemeris, missions, names};
use anyhow::{Context, Result, ensure};
use geobuild::manifest::{self, Manifest, SourceRecord};
use geocore::{Attrs, Body, Class, Coord, Feature, FeatureId, Frame, Geometry, SourceKind};
use geosource::registry;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The files below a directory.
pub struct Shelf(Vec<PathBuf>);

impl Shelf {
    /// Without products of the catalog above a tier: they may be there only in
    /// part, or belong to another dataset. What the catalog does not know
    /// stays.
    pub fn of(dir: &Path, up_to: Tier) -> Result<Self> {
        let mut all = Self::open(dir)?;
        let above: Vec<PathBuf> = catalog::products()
            .filter(|p| p.tier > up_to)
            .map(|p| check::dir(dir, p))
            .collect();
        all.0.retain(|f| !above.iter().any(|d| f.starts_with(d)));
        Ok(all)
    }

    pub fn open(dir: &Path) -> Result<Self> {
        let (mut all, mut left) = (Vec::new(), vec![(dir.to_owned(), 0)]);
        while let Some((dir, depth)) = left.pop() {
            for e in std::fs::read_dir(&dir).with_context(|| dir.display().to_string())? {
                let e = e?;
                // Through links: large sources may be on another disk.
                let Ok(kind) = std::fs::metadata(e.path()) else {
                    continue;
                };
                if kind.is_file() {
                    all.push(e.path());
                } else if kind.is_dir() && depth < 6 {
                    left.push((e.path(), depth + 1));
                }
            }
        }
        all.sort();
        Ok(Self(all))
    }

    /// Files whose names, in capitals, are as wanted.
    pub fn all(&self, wanted: impl Fn(&str) -> bool) -> Vec<&Path> {
        let fits = |p: &&PathBuf| {
            let name = p.file_name().and_then(|n| n.to_str());
            name.is_some_and(|n| wanted(&n.to_ascii_uppercase()))
        };
        self.0.iter().filter(fits).map(PathBuf::as_path).collect()
    }

    /// The files of one directory.
    fn beside(&self, dir: Option<&Path>) -> impl Iterator<Item = PathBuf> {
        let same = move |p: &&PathBuf| dir.is_some() && p.parent() == dir;
        self.0.iter().filter(same).cloned()
    }

    pub fn one(&self, name: &str) -> Option<&Path> {
        self.all(|n| n == name.to_ascii_uppercase())
            .first()
            .copied()
    }
}

pub struct Options<'a> {
    pub body: &'static Body,
    /// Names of the body in kk, ru and en.
    pub names: [&'a str; 3],
    pub sources: &'a Path,
    pub tier: Tier,
    /// `<data>/datasets`.
    pub datasets: &'a Path,
    /// For unfinished files; beside the dataset if there is none.
    pub work: Option<&'a Path>,
    pub version: &'a str,
    /// Instead of the zoom of the finest source.
    pub terrain_zoom: Option<u8>,
    /// Make it the current version.
    pub activate: bool,
}

/// How much coarser a map of a pole may be and still be taken there instead of
/// a map of the whole body: that one is stretched along the parallels, and all
/// of its long rows would have to be read for a few samples.
pub(crate) const POLAR: f64 = 1.2;

/// Labels of the archive of LOLA and the mosaic of the USGS, by their names in
/// capitals.
fn is_heights(n: &str) -> bool {
    n.starts_with("LDEM_") && n.ends_with(".LBL")
        || n.contains("LOLA_GLOBAL_LDEM_") && n.ends_with(".TIF")
}

/// Heights of LOLA in a directory: the finest map of the whole body and those
/// of the poles that are not much coarser than it.
pub fn heights(shelf: &Shelf, body: &Body) -> Result<(Vec<Part>, Vec<PathBuf>)> {
    let mut all = Vec::new();
    for path in shelf.all(is_heights) {
        // Integers and their twins in float have the same numbers.
        let raster = Raster::open(path, body)?.heights(body);
        all.push((raster.grid.spacing(body.radius), raster, path.to_owned()));
    }
    // Coarse ones first: they lie under the others.
    all.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.2.cmp(&b.2)));
    let whole = |r: &Raster| matches!(r.grid, Grid::Cylindrical { .. });
    let base = all.iter().rposition(|(_, r, _)| whole(r));
    let base = base.context(
        "no heights of the whole body: LDEM_*.LBL with its IMG, or the GeoTIFF of the USGS",
    )?;
    let finest = all[base].0;
    let (mut parts, mut used) = (Vec::new(), Vec::new());
    for (n, (spacing, raster, path)) in all.into_iter().enumerate() {
        let part = if n == base {
            Part::everywhere(raster)
        } else if !whole(&raster) && spacing < finest * POLAR {
            let edge = raster.grid.reach(raster.width, raster.height);
            Part::polar(raster, edge.context("a map of a pole")?)
        } else {
            continue;
        };
        used.push(path.clone());
        used.push(PathBuf::from(part.raster.name()));
        // The map of everything has to be the first one.
        if n == base {
            parts.insert(0, part);
        } else {
            parts.push(part);
        }
    }
    used.sort();
    used.dedup();
    Ok((parts, used))
}

/// When a file came here: answers of services have no version of their own.
fn day(path: &Path) -> Result<String> {
    let time = std::fs::metadata(path)?.modified()?;
    let secs = time.duration_since(std::time::UNIX_EPOCH)?.as_secs();
    Ok(manifest::rfc3339(secs)[..10].to_owned())
}

fn record(id: &str, version: &str) -> Result<SourceRecord> {
    let known = registry::source(id)
        .with_context(|| format!("source {id:?} has no license record: nothing is made of it"))?;
    Ok(SourceRecord::new(known, version, None))
}

/// Number of a site or a track of `missions.json`: always the same for the
/// same id, and far from the numbers of the gazetteer.
fn number(id: &str) -> FeatureId {
    let hash = blake3::hash(id.as_bytes());
    let bits = hash.as_bytes()[..5]
        .iter()
        .fold(0, |n, b| n << 8 | u64::from(*b));
    FeatureId::new(SourceKind::Other, 1 << 41 | bits)
}

/// Landing sites and tracks for the vector tiles and the search.
fn mission_features(missions: &Value) -> Vec<Feature> {
    let place = |p: &Value| Some(Coord::from_degrees(p[0].as_f64()?, p[1].as_f64()?));
    let text = |v: &Value| v.as_str().map(str::to_owned);
    let mut out = Vec::new();
    let sites = missions["sites"].as_array();
    for s in sites.into_iter().flatten() {
        let (Some(id), Some(at)) = (text(&s["id"]), place(&s["position"])) else {
            continue;
        };
        let mut attrs = Attrs::default();
        for (key, v) in [
            ("name", &s["names"]["en"]),
            ("name:kk", &s["names"]["kk"]),
            ("name:ru", &s["names"]["ru"]),
            ("mission", &s["id"]),
            ("start_date", &s["date"]),
        ] {
            if let Some(v) = text(v) {
                attrs.set(key, v);
            }
        }
        if let Some(k) = text(&s["kind"]) {
            attrs.set("kind", format!("landing={k}"));
        }
        out.push(Feature {
            id: number(&id),
            class: Class::LANDING_SITE,
            geometry: Geometry::Points(vec![at]),
            attrs,
        });
    }
    let tracks = missions["tracks"].as_array();
    for t in tracks.into_iter().flatten() {
        let lines: Vec<Vec<Coord>> = (t["lines"].as_array().into_iter().flatten())
            .map(|l| {
                l.as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(place)
                    .collect()
            })
            .filter(|l: &Vec<Coord>| l.len() > 1)
            .collect();
        let Some(id) = text(&t["id"]).filter(|_| !lines.is_empty()) else {
            continue;
        };
        let mut attrs = Attrs::default();
        for key in ["mission", "kind"] {
            if let Some(v) = text(&t[key]) {
                let v = if key == "kind" {
                    format!("track={v}")
                } else {
                    v
                };
                attrs.set(key, v);
            }
        }
        out.push(Feature {
            id: number(&format!("track {id}")),
            class: Class::ROVER_TRACK,
            geometry: Geometry::Lines(lines),
            attrs,
        });
    }
    out
}

/// What [`crate::science`] adds to a dataset.
#[derive(Default)]
pub struct Science {
    pub layers: Vec<Layer>,
    /// Other files: their names and texts, such as `objects.json`.
    pub texts: Vec<(String, String)>,
    /// Records of the registry that those files need: id and version.
    pub sources: Vec<(String, String)>,
}

/// Builds everything that the sources allow and makes it a dataset. A run that
/// was stopped is gone on with by the same call.
pub fn build(o: &Options, science: Science, told: Told) -> Result<(PathBuf, Manifest)> {
    let shelf = Shelf::of(o.sources, o.tier)?;
    let region = o.datasets.join(o.body.id);
    let dir = region.join(o.version);
    let work = match o.work {
        Some(w) => w.join(format!("{}-{}", o.body.id, o.version)),
        None => region.join(format!(".work-{}", o.version)),
    };
    let names_of = ["kk", "ru", "en"].map(str::to_owned);
    let manifest = Manifest {
        schema: manifest::SCHEMA,
        id: o.body.id.into(),
        version: o.version.into(),
        body: Some(o.body.id.into()),
        names: names_of
            .into_iter()
            .zip(o.names.map(str::to_owned))
            .collect(),
        bbox: [-180.0, -90.0, 180.0, 90.0],
        min_zoom: 0,
        max_zoom: 0,
        created: manifest::now(),
        sources: Vec::new(),
        files: Default::default(),
    };
    let mut b = Builder::new(&dir, &work, manifest, told)?;

    let (parts, files) = heights(&shelf, o.body)?;
    let made = parts.iter().filter_map(|p| p.raster.made()).max();
    if let Some(made) = made {
        b.source(record("lola", made)?);
    }
    // A GeoTIFF does not say when it was made: the catalog does.
    let named = |f: &catalog::File| files.iter().any(|p| p.ends_with(f.name));
    for p in catalog::products().filter(|p| p.body == o.body.id && p.source != "lola") {
        if p.files.iter().any(named) {
            b.source(record(p.source, p.version)?);
        }
    }
    let sources = Sources::new(parts, o.body, false)?;
    b.terrain(&sources, o.terrain_zoom, &stamp(&files)?)?;
    drop(sources);

    for l in science.layers {
        // Its files name their sources, so these come first.
        let others = b.manifest.sources.clone();
        b.source(record(&l.info.source.id, &l.info.published)?);
        for (id, version) in &l.records {
            b.source(record(id, version)?);
        }
        if !b.layer(l)? {
            b.manifest.sources = others;
            if let Some(s) = b.skipped.last() {
                eprintln!("the layer {} is left out: {}", s.id, s.reason.en);
            }
        }
    }
    for (id, version) in &science.sources {
        b.source(record(id, version)?);
    }
    for (name, text) in &science.texts {
        b.file(name, text, |p| write_text(p, text))?;
    }

    vectors(&mut b, &shelf)?;
    if let (Some(planets), Some(turn)) = (
        shelf.one("de440s.bsp"),
        shelf.one("moon_pa_de440_200625.bpc"),
    ) {
        b.source(record("naif", "DE440")?);
        let mut files = vec![planets.to_owned(), turn.to_owned()];
        // The list of spacecraft and the answers of Horizons beside it.
        let orbits = shelf.one("orbits.json").and_then(Path::parent);
        files.extend(shelf.beside(orbits));
        b.file("ephemeris.json", &stamp(&files)?, |out| {
            let kernels =
                ephemeris::Kernels::read(&std::fs::read(planets)?, &std::fs::read(turn)?)?;
            let orbits = match orbits {
                Some(dir) => ephemeris::orbits::read(dir, &kernels)?,
                None => Vec::new(),
            };
            write_text(out, &ephemeris::build(&kernels, &orbits)?.to_string())
        })?;
        if let Some(dir) = orbits {
            b.source(record("jpl-horizons", &day(&dir.join("orbits.json"))?)?);
        }
    }
    // `objects.json` names these pictures.
    if science.texts.iter().any(|(name, _)| name == "objects.json") {
        for (name, bytes) in crate::science::objects::PICTURES {
            let stamp = blake3::hash(bytes).to_string();
            b.file(&format!("photo-{name}"), &stamp, |p| {
                Ok(std::fs::write(p, bytes)?)
            })?;
        }
    }
    let manifest = b.finish()?;
    if o.activate {
        manifest::set_current(&region, o.version)?;
    }
    // The next version takes from this one what has not changed.
    std::fs::copy(
        work.join("done"),
        region.join(format!(".built-{}", o.version)),
    )?;
    std::fs::remove_dir_all(&work)?;
    Ok((dir, manifest))
}

/// Names, landing sites and tracks: tiles, cards and search.
fn vectors(b: &mut Builder, shelf: &Shelf) -> Result<()> {
    let gazetteer = shelf.all(|n| n.starts_with("MOON_NOMENCLATURE") && n.ends_with(".ZIP"));
    let gazetteer = gazetteer
        .first()
        .context("no names: MOON_nomenclature_center_pts.zip")?;
    let translated = shelf.one("moon-names-wikidata.json");
    let mut files = vec![gazetteer.to_path_buf()];
    files.extend(translated.map(Path::to_owned));

    let body = b.body();
    let list = names::read(gazetteer)?;
    let other = translated.map(names::translations).transpose()?;
    let known = registry::source("iau-nomenclature").context("no license record of the IAU")?;
    // The gazetteer has no version: the newest approval tells its state.
    let newest = list.iter().filter_map(|n| n.approved.as_deref()).max();
    b.source(record(known.id, newest.unwrap_or("0"))?);
    if let Some(p) = translated {
        b.source(record("wikidata", &day(p)?)?);
    }
    let mut features = names::features(&list, &other.unwrap_or_default(), body, known.namespace);
    ensure!(!features.is_empty(), "no names");
    let mut text = stamp(&files)?;
    if body.id == geocore::body::MOON.id {
        let missions = missions::build()?;
        features.extend(mission_features(&missions));
        text += &missions.to_string();
        let checked = missions["checked"].as_str().unwrap_or("0").to_owned();
        for id in missions::REGISTRY {
            b.source(record(id, &checked)?);
        }
        b.file("missions.json", &text, |p| {
            write_text(p, &missions.to_string())
        })?;
    }
    text += "\nfeatures 2";
    let meta = b.manifest.meta();
    b.file("features.jgf", &text, |p| names::write(&features, p, &meta))?;
    for frame in Frame::ALL {
        let name = super::file_name("tiles", frame, "jgf");
        let work = b.work.clone();
        b.file(&name, &text, |p| {
            names::tiles(&features, frame, p, &work, &meta)
        })?;
    }
    let from = b.dir().join("features.jgf");
    b.file("search.jgf", &text, |p| {
        geosearch::build(&from, p, &meta, &|_, _| {}).map(drop)
    })?;
    b.manifest.max_zoom = names::MAX_ZOOM;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tier_does_not_see_the_products_above_it() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["lola-ldem-16/A", "lola-ldem-118m/B", "wikidata/C"] {
            let path = dir.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        let here = |t| Shelf::of(dir.path(), t).unwrap().0.len();
        assert_eq!(here(Tier::Small), 2);
        assert_eq!(here(Tier::Standard), 3);
    }
}
