//! Reading and writing whole feature files.

use anyhow::{Context, Result};
use geobuild::extsort::{Sorter, Writer};
use geobuild::features::{sort_key, write_blocks};
use geocore::{BBox, Feature};
use geoformat::features::{self as format, FeatureFile, FeatureWriter};
use geoformat::{ContainerWriter, FileKind};
use rayon::prelude::*;
use std::path::Path;

/// Sort buffer of one thread.
const BUFFER: usize = 48 << 20;

pub fn sorter(dir: &Path) -> Result<Sorter> {
    Sorter::new(dir, BUFFER)
}

pub fn push(w: &mut Writer, f: &Feature) {
    w.push(sort_key(f), &format::encode_block(std::slice::from_ref(f)));
}

/// Writes everything in the sorter as a feature file; the file appears under
/// its name only when it is complete.
pub fn write(sorter: Sorter, out: &Path, meta: &str, done: &dyn Fn(usize)) -> Result<()> {
    let mut file = ContainerWriter::create(out, FileKind::Features)?;
    file.section(format::TAG_META, meta.as_bytes())?;
    let mut writer = FeatureWriter::new(&mut file)?;
    write_blocks(sorter, &mut writer, done)?;
    let boxes = writer.finish()?;
    format::write_boxes(&mut file, &boxes)?;
    file.finish()?;
    Ok(())
}

/// Metadata of a feature file; `None` if there is no usable file.
pub fn meta(path: &Path) -> Option<serde_json::Value> {
    let f = FeatureFile::open(path).ok()?;
    let raw = f.container().section(format::TAG_META).ok()?;
    serde_json::from_slice(&raw).ok()
}

fn open(path: &Path) -> Result<FeatureFile> {
    FeatureFile::open(path).with_context(|| format!("opening {}", path.display()))
}

/// Calls `f` for every block, from several threads, and collects what it
/// returns in the order of the file.
pub fn blocks<T: Send>(
    path: &Path,
    f: impl Fn(Vec<Feature>) -> Result<T> + Sync,
) -> Result<Vec<T>> {
    let file = open(path)?;
    (0..file.block_count()?)
        .into_par_iter()
        .map(|i| f(file.block(i)?))
        .collect()
}

/// Boxes of the blocks of a file.
pub fn boxes(path: &Path) -> Result<Vec<BBox>> {
    Ok(open(path)?.boxes()?)
}

/// [`blocks`] with only the features that touch `area`.
pub fn blocks_in<T: Send>(
    path: &Path,
    area: &BBox,
    f: impl Fn(Vec<Feature>) -> Result<T> + Sync,
) -> Result<Vec<T>> {
    let file = open(path)?;
    let boxes = file.boxes()?;
    (0..boxes.len())
        .into_par_iter()
        .filter(|i| boxes[*i].intersects(area))
        .map(|i| {
            let mut list = file.block(i)?;
            list.retain(|x| x.geometry.bbox().intersects(area));
            f(list)
        })
        .collect()
}
