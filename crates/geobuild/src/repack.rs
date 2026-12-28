//! Smaller files out of finished ones, without the sources they were made of.
//! Tiles are in [`crate::lean`]; here are the heights and the objects. Every
//! block is read back and compared before it is written.

use crate::Progress;
use anyhow::{Context, Result, ensure};
use geocore::{Coord, Feature, Geometry, TileId};
use geoformat::features::{self, FeatureFile, decode_blob, encode_blob_in, write_boxes};
use geoformat::raster::{self, HeightTile};
use geoformat::{Container, ContainerWriter, FileKind};
use rayon::prelude::*;
use std::path::Path;

const BATCH: usize = 512;

/// Bytes before and after, and by how much anything moved at most.
#[derive(Clone, Copy, Debug, Default, serde::Serialize)]
pub struct Repacked {
    pub bytes_before: u64,
    pub bytes: u64,
    /// Metres of height, or 1e-7 degrees of a coordinate.
    pub moved: f64,
}

fn sizes(old: &Path, new: &Path, moved: f64) -> Result<Repacked> {
    Ok(Repacked {
        bytes_before: std::fs::metadata(old)?.len(),
        bytes: std::fs::metadata(new)?.len(),
        moved,
    })
}

/// Heights in the denser form. `metres`: how far inner heights may be rounded;
/// 0 keeps each one as it is. Tiles deeper than `max_zoom` are left out.
pub fn heights(
    old: &Path,
    out: &Path,
    metres: f64,
    max_zoom: Option<u8>,
    progress: Progress,
) -> Result<Repacked> {
    let file = Container::open(old, FileKind::Raster).with_context(|| old.display().to_string())?;
    let blobs = file.blobs(raster::BLOBS)?;
    let mut target = ContainerWriter::create(out, FileKind::Raster)?;
    target.needs_version(3);
    for (tag, _) in file.sections().filter(|(t, _)| t[..3] != raster::BLOBS) {
        let mut bytes = file.section(tag)?.to_vec();
        if let (Some(most), b"META") = (max_zoom, &tag) {
            let mut meta: serde_json::Value = serde_json::from_slice(&bytes)?;
            let have = meta["max_zoom"].as_u64().context("META has no max_zoom")?;
            meta["max_zoom"] = have.min(most.into()).into();
            bytes = serde_json::to_vec(&meta)?;
        }
        target.section(tag, &bytes)?;
    }
    let mut keys = Vec::new();
    blobs.sizes(|k, _| keys.push(k))?;
    if let Some(most) = max_zoom {
        keys.retain(|k| TileId::from_key(*k).is_some_and(|t| t.z <= most));
    }
    let mut moved = 0f64;
    let mut w = target.blobs(raster::BLOBS)?;
    for (i, part) in keys.chunks(BATCH).enumerate() {
        progress("heights", (i * BATCH) as f32 / keys.len() as f32);
        let made: Vec<(Vec<u8>, f64)> = part
            .par_iter()
            .map(|k| height_tile(blobs.get(*k)?.context("a tile is gone")?, metres))
            .collect::<Result<_>>()?;
        for (k, (blob, off)) in part.iter().zip(made) {
            moved = moved.max(off);
            w.push(*k, &blob)?;
        }
    }
    w.finish()?;
    target.finish()?;
    progress("done", 1.0);
    sizes(old, out, moved)
}

fn height_tile(blob: &[u8], metres: f64) -> Result<(Vec<u8>, f64)> {
    let step = HeightTile::step_cm(blob)?;
    // An odd number of steps, so that rounding is the same both ways: of `2n + 1`
    // heights those at the ends move by `n` steps.
    let most = (metres * 100.0 / f64::from(step) + 1e-6).floor();
    let coarse = 2 * most.clamp(0.0, 127.0) as u8 + 1;
    let tile = HeightTile::decode(blob)?;
    let new = tile.encode_dense(step, coarse)?;
    // Not denser: a plain, or one that was packed before.
    if new.len() >= blob.len() {
        return Ok((blob.to_vec(), 0.0));
    }
    let back = HeightTile::decode(&new)?;
    let mut off = 0f32;
    for (a, b) in tile.heights().iter().zip(back.heights()) {
        ensure!(a.is_nan() == b.is_nan(), "a height appeared or was lost");
        if !a.is_nan() {
            off = off.max((a - b).abs());
        }
    }
    let most = f64::from(coarse / 2) * f64::from(step) / 100.0;
    ensure!(f64::from(off) <= most + 0.002, "a height moved by {off} m");
    Ok((new, off.into()))
}

/// Objects with coordinates rounded to `unit` times 1e-7 degrees.
pub fn objects(old: &Path, out: &Path, unit: u16, progress: Progress) -> Result<Repacked> {
    let file = FeatureFile::open(old).with_context(|| old.display().to_string())?;
    let c = file.container();
    let blobs = c.blobs(features::BLOBS)?;
    let mut target = ContainerWriter::create(out, FileKind::Features)?;
    target.needs_version(if unit > 1 { 3 } else { 2 });
    if c.has(features::TAG_META) {
        target.section(features::TAG_META, &c.section(features::TAG_META)?)?;
    }
    let numbers: Vec<u64> = (0..file.block_count()? as u64).collect();
    let (mut boxes, mut moved) = (Vec::with_capacity(numbers.len()), 0);
    let mut w = target.blobs(features::BLOBS)?;
    for part in numbers.chunks(BATCH) {
        progress("objects", part[0] as f32 / numbers.len() as f32);
        let made: Vec<(Vec<u8>, [i32; 4], u32)> = part
            .par_iter()
            .map(|n| object_block(blobs.get(*n)?.context("a block is gone")?, unit))
            .collect::<Result<_>>()?;
        for (n, (blob, b, off)) in part.iter().zip(made) {
            moved = moved.max(off);
            boxes.push(b);
            w.push(*n, &blob)?;
        }
    }
    w.finish()?;
    write_boxes(&mut target, &boxes)?;
    target.finish()?;
    progress("done", 1.0);
    sizes(old, out, moved.into())
}

fn object_block(blob: &[u8], unit: u16) -> Result<(Vec<u8>, [i32; 4], u32)> {
    let list = decode_blob(blob)?;
    let mut new = encode_blob_in(&list, unit)?;
    if unit == 1 && new.len() >= blob.len() {
        new = blob.to_vec();
    }
    let back = decode_blob(&new)?;
    let off = distance(&list, &back).context("a block came back another one")?;
    ensure!(off <= u32::from(unit).div_ceil(2), "a point moved by {off}");
    let mut b = geocore::BBox::EMPTY;
    back.iter().for_each(|f| b.union(&f.geometry.bbox()));
    Ok((new, [b.min.lon, b.min.lat, b.max.lon, b.max.lat], off))
}

fn lines(g: &Geometry) -> Vec<&[Coord]> {
    match g {
        Geometry::Points(p) => vec![p],
        Geometry::Lines(l) => l.iter().map(Vec::as_slice).collect(),
        Geometry::Polygons(l) => (l.iter())
            .flat_map(|p| std::iter::once(&p.outer).chain(&p.holes))
            .map(Vec::as_slice)
            .collect(),
    }
}

/// The longest way of a coordinate; `None` if anything else differs.
fn distance(a: &[Feature], b: &[Feature]) -> Option<u32> {
    let mut far = 0;
    if a.len() != b.len() {
        return None;
    }
    for (a, b) in a.iter().zip(b) {
        let kind = std::mem::discriminant(&a.geometry) == std::mem::discriminant(&b.geometry);
        let (la, lb) = (lines(&a.geometry), lines(&b.geometry));
        if !kind || a.id != b.id || a.class != b.class || a.attrs != b.attrs || la.len() != lb.len()
        {
            return None;
        }
        for (a, b) in la.iter().zip(&lb) {
            if a.len() != b.len() {
                return None;
            }
            for (a, b) in a.iter().zip(*b) {
                far = far.max(a.lon.abs_diff(b.lon)).max(a.lat.abs_diff(b.lat));
            }
        }
    }
    Some(far)
}

#[cfg(test)]
mod tests {
    use super::*;
    use geocore::{Attrs, Class, FeatureId, SourceKind};
    use geoformat::features::{FeatureWriter, encode_blob};

    const QUIET: Progress = &|_, _| {};

    /// Below `most`, and nothing a coder could guess.
    fn noise(i: i32, most: i32) -> i32 {
        let h = (i as u32).wrapping_mul(0x9e37_79b9);
        ((h ^ h >> 15).wrapping_mul(0x85eb_ca6b) >> 12) as i32 % most
    }

    fn list() -> Vec<Feature> {
        let line = |i: i32| {
            (0..30).map(move |k| {
                let n = i * 60 + k * 2;
                let lon = -7_654_321 + i * 1000 + k * 900 + noise(n, 800);
                Coord::new(lon, 9 - k * 700 + noise(n + 1, 600))
            })
        };
        (0..3000)
            .map(|i| Feature {
                id: FeatureId::new(SourceKind::Way, i),
                class: Class::RIVER,
                geometry: Geometry::Lines(vec![line(i as i32).collect()]),
                attrs: Attrs::default(),
            })
            .collect()
    }

    #[test]
    fn objects_lose_only_what_was_said() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("old"), dir.path().join("new"));
        let mut f = ContainerWriter::create(&old, FileKind::Features).unwrap();
        let mut w = FeatureWriter::new(&mut f).unwrap();
        for b in list().chunks(1000) {
            w.push(FeatureWriter::prepare(b).unwrap()).unwrap();
        }
        let boxes = w.finish().unwrap();
        write_boxes(&mut f, &boxes).unwrap();
        f.finish().unwrap();
        for (unit, most) in [(1, 0.0), (10, 5.0)] {
            let r = objects(&old, &new, unit, QUIET).unwrap();
            assert!(
                r.moved <= most && r.bytes < r.bytes_before + u64::from(unit == 1),
                "{r:?}"
            );
            let (a, b) = (
                FeatureFile::open(&old).unwrap(),
                FeatureFile::open(&new).unwrap(),
            );
            for i in 0..a.block_count().unwrap() {
                let off = distance(&a.block(i).unwrap(), &b.block(i).unwrap());
                assert!(f64::from(off.unwrap()) <= most);
            }
            // Rounded once, the same for ever.
            let twice = dir.path().join("twice");
            assert_eq!(objects(&new, &twice, unit, QUIET).unwrap().moved, 0.0);
        }
        let mut other = list();
        other[7].class = Class::STREAM;
        assert_eq!(distance(&list(), &other), None);
        let blob = encode_blob_in(&list()[..50], 10).unwrap();
        for at in 0..blob.len() {
            let mut bad = blob.clone();
            bad[at] ^= 0x41;
            let _ = decode_blob(&bad);
            let _ = decode_blob(&blob[..at]);
        }
        assert!(encode_blob_in(&list(), 0).is_err());
        assert!(encode_blob(&list()[..50]).unwrap().len() > blob.len());
    }

    #[test]
    fn deeper_heights_can_be_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("old"), dir.path().join("new"));
        let mut f = ContainerWriter::create(&old, FileKind::Raster).unwrap();
        f.section(*b"META", br#"{"max_zoom":2,"bbox":[0,0,1,1]}"#)
            .unwrap();
        let tile = HeightTile::new(vec![5.0; raster::SAMPLES * raster::SAMPLES]).unwrap();
        let mut keys: Vec<u64> = (0..3u8)
            .map(|z| TileId::new(z, 0, 0).unwrap().key())
            .collect();
        keys.sort_unstable();
        let mut w = f.blobs(raster::BLOBS).unwrap();
        for k in &keys {
            w.push(*k, &tile.encode(30, 9).unwrap()).unwrap();
        }
        w.finish().unwrap();
        f.finish().unwrap();
        for (most, zoom, tiles) in [(1, 1, 2), (9, 2, 3)] {
            heights(&old, &new, 0.0, Some(most), QUIET).unwrap();
            let c = Container::open(&new, FileKind::Raster).unwrap();
            let meta: serde_json::Value =
                serde_json::from_slice(&c.section(*b"META").unwrap()).unwrap();
            assert_eq!(meta["max_zoom"], zoom);
            assert_eq!(c.blobs(raster::BLOBS).unwrap().len(), tiles);
        }
    }

    #[test]
    fn heights_lose_only_what_was_said() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("old"), dir.path().join("new"));
        let mut f = ContainerWriter::create(&old, FileKind::Raster).unwrap();
        f.section(*b"META", b"{}").unwrap();
        let mut w = f.blobs(raster::BLOBS).unwrap();
        for k in 0..3 {
            let height = |i: usize| {
                let (x, y) = ((i % raster::SAMPLES) as f32, (i / raster::SAMPLES) as f32);
                if k == 1 && x + y < 90.0 {
                    return f32::NAN;
                }
                800.0
                    + (x / 9.0).sin() * 70.0 * k as f32
                    + (y / 5.0).cos() * 31.0
                    + noise(i as i32, 30) as f32 / 10.0
            };
            let n = raster::SAMPLES * raster::SAMPLES;
            let tile = HeightTile::new((0..n).map(height).collect()).unwrap();
            w.push(k, &tile.encode(30, 9).unwrap()).unwrap();
        }
        w.finish().unwrap();
        f.finish().unwrap();
        let exact = heights(&old, &new, 0.0, None, QUIET).unwrap();
        assert!(
            exact.moved == 0.0 && exact.bytes < exact.bytes_before,
            "{exact:?}"
        );
        let rough = heights(&old, &new, 1.0, None, QUIET).unwrap();
        assert!(rough.moved > 0.1 && rough.moved <= 1.001, "{rough:?}");
        assert!(rough.bytes < exact.bytes);
        // One step of 30 cm is enough for a third of the numbers.
        let step = heights(&old, &new, 0.3, None, QUIET).unwrap();
        assert!(step.moved > 0.29 && step.moved < 0.301, "{step:?}");
        assert!(step.bytes < exact.bytes && step.bytes > rough.bytes);
        let rough = heights(&old, &new, 1.0, None, QUIET).unwrap();
        assert!(rough.bytes < step.bytes);
        let c = Container::open(&new, FileKind::Raster).unwrap();
        assert_eq!(&*c.section(*b"META").unwrap(), b"{}");
        // What is damaged is refused or read as other heights.
        let blob = c
            .blobs(raster::BLOBS)
            .unwrap()
            .get(1)
            .unwrap()
            .unwrap()
            .to_vec();
        for at in (0..blob.len()).step_by(37) {
            let mut bad = blob.clone();
            bad[at] ^= 0x23;
            let _ = HeightTile::decode(&bad);
            let _ = HeightTile::decode(&blob[..at]);
        }
    }
}
