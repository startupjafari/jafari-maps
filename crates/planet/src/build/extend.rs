//! A new version of a dataset with something of other programs added: pictures
//! in tiles, a GeoTIFF, or a set of 3D Tiles. Versions that are there are
//! never changed.

use super::layers::{self, Info, Legend};
use super::{Builder, Layer, Paint, Told, layer_file, stamp};
use crate::read::Raster;
use crate::warp::{Part, Sources};
use anyhow::{Context, Result, bail, ensure};
use geobuild::manifest::{self, Manifest, SourceRecord};
use geocore::Frame;
use std::path::{Path, PathBuf};
use tilepack::pmtiles::Reader;
use tilepack::{TileType, mbtiles, tiles3d};

pub enum Addition<'a> {
    /// PMTiles or MBTiles of a layer, one file for each frame that it has.
    Tiles(Box<Info>, Vec<(Frame, &'a Path)>),
    /// A map on the body with the projection in the file. Numbers need a
    /// legend; without one it has to be a picture of 8 bits.
    Map(Box<Info>, &'a Path),
    /// A ZIP with `tileset.json` at its root, under this name, and the source
    /// in the registry that it is of.
    Models(String, &'a Path, SourceRecord),
}

/// Makes the version `to` out of `from` and what is added. A layer with the
/// same id is replaced. The current version stays what it was.
pub fn extend(
    region: &Path,
    from: &str,
    to: &str,
    work: Option<&Path>,
    added: Addition,
    told: Told,
) -> Result<(PathBuf, Manifest)> {
    let (old, dir) = (region.join(from), region.join(to));
    ensure!(!dir.exists(), "the version {to} is there already");
    let m = manifest::read(&old)?;
    let mut list = match m.files.contains_key(layers::FILE) {
        true => layers::read(&old.join(layers::FILE))?,
        false => Vec::new(),
    };
    let replaced = |name: &str| match &added {
        Addition::Tiles(i, _) | Addition::Map(i, _) => Frame::ALL.into_iter().any(|f| {
            name == layer_file(&i.id, f, "pmtiles") || name == layer_file(&i.id, f, "values.jgf")
        }),
        Addition::Models(id, ..) => name == models_file(id),
    };
    let names: Vec<String> = (m.files.keys())
        .filter(|n| *n != layers::FILE && !replaced(n))
        .cloned()
        .collect();
    let work = tempfile::Builder::new()
        .prefix(".work-")
        .tempdir_in(work.unwrap_or(region))?;
    let new = Manifest {
        version: to.into(),
        files: m
            .files
            .iter()
            .filter(|f| names.contains(f.0))
            .map(|(n, f)| (n.clone(), f.clone()))
            .collect(),
        ..m
    };
    // In a place that goes away with an error, until it is whole.
    let room = tempfile::Builder::new()
        .prefix(".part-")
        .tempdir_in(region)?;
    let part = room.path().join(to);
    let mut b = Builder::new(&part, work.path(), new, told)?;
    for name in &names {
        let (from, to) = (old.join(name), part.join(name));
        if std::fs::hard_link(&from, &to).is_err() {
            std::fs::copy(&from, &to).with_context(|| from.display().to_string())?;
        }
    }
    match added {
        Addition::Models(id, path, source) => {
            ensure!(plain(&id), "the name {id:?}");
            let set = tiles3d::Set::open(path).with_context(|| path.display().to_string())?;
            set.check()?;
            b.source(source);
            b.file(&models_file(&id), "", |to| copy(path, to))?;
        }
        Addition::Tiles(mut info, files) => {
            list.retain(|l| l.id != info.id);
            ensure!(!files.is_empty(), "no tiles");
            info.frames.clear();
            info.values = None;
            info.check()?;
            b.source(origin(&info)?);
            for (frame, path) in files {
                let mut zooms = None;
                b.file(&layer_file(&info.id, frame, "pmtiles"), "", |to| {
                    if is(path, "mbtiles") {
                        mbtiles::to_pmtiles(path, to)
                            .with_context(|| path.display().to_string())?;
                    } else {
                        copy(path, to)?;
                    }
                    let tiles = Reader::open(to)?;
                    tiles.check()?;
                    let h = tiles.header();
                    ensure!(
                        matches!(h.tile_type, TileType::Png | TileType::Webp | TileType::Jpeg),
                        "a layer is made of pictures: PNG, WebP or JPEG"
                    );
                    zooms = Some(layers::Zooms {
                        min_zoom: h.min_zoom,
                        max_zoom: h.max_zoom,
                    });
                    Ok(())
                })?;
                let zooms = zooms.context("no zooms")?;
                info.frames.insert(frame.id().into(), zooms);
            }
            b.layers.push(*info);
        }
        Addition::Map(info, path) => {
            list.retain(|l| l.id != info.id);
            b.source(origin(&info)?);
            let some = b.layer(map(*info, path, b.body())?)?;
            ensure!(some, "{}: no value at all", path.display());
        }
    }
    // The new one last, where the list of the site shows it.
    list.append(&mut b.layers);
    b.layers = list;
    let m = b.finish()?;
    std::fs::rename(&part, &dir)?;
    Ok((dir, m))
}

fn map(info: Info, path: &Path, body: &'static geocore::Body) -> Result<Layer> {
    let raster = Raster::open(path, body).with_context(|| path.display().to_string())?;
    let (classes, range, paint) = match &info.legend {
        Some(Legend::Classes { .. }) => (true, (0.0, 1.0), Paint::Legend),
        Some(Legend::Ramp { stops, .. }) => {
            ensure!(
                raster.bands == 1,
                "a legend is for one number, not for {}",
                raster.bands
            );
            let ends = (stops.first(), stops.last());
            let (Some(low), Some(high)) = ends else {
                bail!("an empty legend");
            };
            (false, (low.0, high.0), Paint::Legend)
        }
        None => {
            ensure!(raster.is_picture(), "numbers need a legend");
            let photo = Paint::Photo {
                black: 0.0,
                white: 255.0,
                gamma: 1.0,
            };
            (false, (0.0, 255.0), photo)
        }
    };
    let values = match (&info.legend, &info.values) {
        (Some(_), Some(v)) => Some((v.unit.clone(), v.decimals)),
        _ => None,
    };
    let frames = match raster.grid.edge(raster.width, raster.height) {
        Some((true, _)) => vec![Frame::Main, Frame::South],
        Some((false, _)) => vec![Frame::Main, Frame::North],
        None => Frame::ALL.into(),
    };
    let part = match raster.grid.reach(raster.width, raster.height) {
        Some(edge) => Part::polar(raster, edge),
        None => Part::everywhere(raster),
    };
    let sources = Sources::new(vec![part], body, classes)?;
    Ok(Layer {
        frames,
        stamp: stamp(&[path.to_owned()])?,
        info,
        sources,
        paint,
        max_zoom: None,
        values,
        from_terrain: false,
        range,
        records: Vec::new(),
    })
}

fn origin(info: &Info) -> Result<SourceRecord> {
    let id = &info.source.id;
    let known = geosource::registry::source(id)
        .with_context(|| format!("source {id:?} has no license record: nothing is made of it"))?;
    Ok(SourceRecord::new(known, &info.published, None))
}

fn models_file(id: &str) -> String {
    format!("models-{id}.zip")
}

fn plain(id: &str) -> bool {
    let ok = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
    !id.is_empty() && id.bytes().all(ok)
}

fn is(path: &Path, ending: &str) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(ending))
}

fn copy(from: &Path, to: &Path) -> Result<()> {
    std::fs::copy(from, to).with_context(|| from.display().to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read::Grid;
    use geocore::body::MOON;
    use tilepack::grid::Grids;

    fn info(id: &str) -> Info {
        serde_json::from_value(serde_json::json!({
            "id": id, "group": "relief",
            "names": {"kk": "а", "ru": "б", "en": "c"},
            "description": {"kk": "а", "ru": "б", "en": "c"},
            "coverage": "global", "default_opacity": 1.0, "base": false,
            "legend": {"kind": "ramp", "unit": "m", "stops": [[-4000.0, "#000000"], [4000.0, "#ffffff"]]},
            "values": {"scale": 1.0, "offset": 0.0, "unit": "m", "decimals": 0},
            "resolution_m": 100000.0, "acquired": ["", ""], "published": "2026",
            "source": {"id": "lola", "product": "x", "url": "https://example.org", "citation": "x",
                "license": geosource::registry::source("lola").unwrap().license, "attribution": "x"},
            "processing": {"kk": "а", "ru": "б", "en": "c"}, "caveat": null,
        }))
        .unwrap()
    }

    #[test]
    fn what_goes_out_comes_in_again() {
        let region = tempfile::tempdir().unwrap();
        let region = region.path();
        let work = tempfile::tempdir().unwrap();
        let field = |lon: f64, lat: f64| {
            let (lon, lat) = (lon.to_radians(), lat.to_radians());
            (3000.0 * lat.cos() * lon.cos()) as f32
        };
        // A small dataset with heights only.
        let grid = Grid::whole(72, 36, -180.0);
        let data: Vec<f32> = (0..72 * 36)
            .map(|i| field((i % 72) as f64 * 5.0 - 177.5, 87.5 - (i / 72) as f64 * 5.0))
            .collect();
        let raster = Raster::from_memory(grid, 72, 36, &data).unwrap();
        let sources = Sources::new(vec![Part::everywhere(raster)], &MOON, false).unwrap();
        let m = serde_json::from_value(serde_json::json!({
            "schema": manifest::SCHEMA, "id": "moon", "version": "1", "body": "moon",
            "names": {}, "bbox": [-180, -90, 180, 90], "min_zoom": 0, "max_zoom": 0,
            "created": "", "sources": [origin(&info("x")).unwrap()],
        }))
        .unwrap();
        let first = region.join("1");
        let mut b = Builder::new(&first, &work.path().join("w"), m, &|_, _| {}).unwrap();
        b.terrain(&sources, Some(1), "a").unwrap();
        b.finish().unwrap();
        let before = std::fs::read(first.join("manifest.json")).unwrap();

        // Out as a COG, in as a layer of a new version.
        let tif = work.path().join("a.tif");
        let there = [(Frame::Main, first.join("terrain.jgf"))];
        let there = there.each_ref().map(|(f, p)| (*f, p.as_path()));
        let grids = Grids::open(&MOON, &there, (1.0, 0.0)).unwrap();
        tilepack::cog::write_grid(&tif, &grids, [-180.0, -90.0, 180.0, 90.0], 512).unwrap();
        let map = Addition::Map(Box::new(info("again")), &tif);
        let (dir, m) = extend(region, "1", "2", None, map, &|_, _| {}).unwrap();
        assert!(
            m.files.contains_key("terrain.jgf") && m.files.contains_key("again-main.values.jgf")
        );
        manifest::verify(&dir).unwrap();
        assert_eq!(
            layers::read(&dir.join(layers::FILE)).unwrap()[0].id,
            "again"
        );
        let l = &layers::read(&dir.join(layers::FILE)).unwrap()[0];
        let v = l.values.as_ref().unwrap();
        let there = [(Frame::Main, dir.join("again-main.values.jgf"))];
        let there = there.each_ref().map(|(f, p)| (*f, p.as_path()));
        let again = Grids::open(&MOON, &there, (v.scale, v.offset)).unwrap();
        for (lon, lat) in [(0.0, 0.0), (90.0, 45.0), (-170.0, -30.0)] {
            let have = again.at(lon, lat, 1.0).unwrap().unwrap();
            assert!(
                (have - f64::from(field(lon, lat))).abs() < 60.0,
                "{lon} {lat} {have}"
            );
        }

        // Its tiles through MBTiles, as another layer.
        let mb = work.path().join("a.mbtiles");
        mbtiles::from_pmtiles(&dir.join("again-main.pmtiles"), &mb).unwrap();
        let mut plain = info("tiles");
        plain.legend = None;
        let tiles = Addition::Tiles(Box::new(plain), vec![(Frame::Main, &mb)]);
        let (dir, m) = extend(region, "2", "3", None, tiles, &|_, _| {}).unwrap();
        assert!(
            m.files.contains_key("tiles-main.pmtiles")
                && m.files.contains_key("again-main.pmtiles")
        );
        assert_eq!(layers::read(&dir.join(layers::FILE)).unwrap().len(), 2);

        // And a set of 3D Tiles.
        let zip = work.path().join("a.zip");
        tiles3d::export(&zip, &grids, [-10.0, -10.0, 10.0, 10.0], 1).unwrap();
        let source = origin(&info("x")).unwrap();
        let set = Addition::Models("middle".into(), &zip, source.clone());
        let (dir, _) = extend(region, "3", "4", None, set, &|_, _| {}).unwrap();
        assert!(dir.join("models-middle.zip").exists());

        // What is damaged leaves nothing behind, and nothing old has changed.
        std::fs::write(&zip, b"PK damaged").unwrap();
        let set = Addition::Models("bad".into(), &zip, source);
        assert!(extend(region, "4", "5", None, set, &|_, _| {}).is_err());
        // Versions 1 to 4, and nothing hidden.
        assert_eq!(std::fs::read_dir(region).unwrap().count(), 4);
        assert_eq!(std::fs::read(first.join("manifest.json")).unwrap(), before);
        manifest::verify(&first).unwrap();
    }
}
