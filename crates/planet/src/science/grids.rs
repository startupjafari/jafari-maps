//! Maps that need more than opening a file.

use crate::read::{Grid, Raster};
use anyhow::{Context, Result, ensure};
use geocore::Body;
use geosource::shapefile::unzip;
use std::path::Path;

/// More than the largest archive that is read whole.
const MOST: u64 = 512 << 20;

/// A picture that does not say where it is; `grid` knows it by the size.
pub fn unplaced(path: &Path, body: &Body, grid: impl Fn(usize, usize) -> Grid) -> Result<Raster> {
    // The first time only for the size.
    let r = Raster::open_on(path, body, Some(Grid::whole(360, 180, -180.0)))?;
    let grid = grid(r.width, r.height);
    drop(r);
    Raster::open_on(path, body, Some(grid))
}

fn archive(path: &Path) -> Result<Vec<u8>> {
    let len = std::fs::metadata(path)?.len();
    ensure!(len <= MOST, "{}: too large", path.display());
    std::fs::read(path).with_context(|| path.display().to_string())
}

/// A picture in an archive, [`unplaced`].
pub fn zipped(
    path: &Path,
    member: &str,
    body: &Body,
    grid: impl Fn(usize, usize) -> Grid,
) -> Result<Raster> {
    let data = unzip(&archive(path)?, member)?;
    // The raster keeps its file open: the name is not needed after that.
    let file = tempfile::Builder::new().suffix(".tif").tempfile()?;
    std::fs::write(file.path(), data)?;
    unplaced(file.path(), body, grid)
}

/// Another number for each one; what is not known stays so.
pub fn map(r: &Raster, f: impl Fn(f32) -> f32) -> Result<Raster> {
    let mut reader = r.reader();
    let mut out = Vec::with_capacity(r.width * r.height);
    for row in 0..r.height {
        for col in 0..r.width {
            let v = reader.get(col, row, 0)?;
            out.push(if v.is_nan() { v } else { f(v) });
        }
    }
    Raster::from_memory(r.grid, r.width, r.height, &out)
}

/// The largest or the smallest number of several maps on the same grid.
pub fn extreme(all: &[Raster], largest: bool) -> Result<Raster> {
    let first = all.first().context("no maps")?;
    let (w, h) = (first.width, first.height);
    let mut out = vec![f32::NAN; w * h];
    for r in all {
        ensure!(
            (r.width, r.height, r.grid) == (w, h, first.grid),
            "maps on different grids"
        );
        let mut reader = r.reader();
        for (i, o) in out.iter_mut().enumerate() {
            let v = reader.get(i % w, i / w, 0)?;
            // Both of these ignore a number that is not known.
            *o = if largest { o.max(v) } else { o.min(v) };
        }
    }
    Raster::from_memory(first.grid, w, h, &out)
}

/// Outlines round the south pole, in metres of the usual map of it, as 1; the
/// rest is not known.
pub fn outlines(path: &Path, step: f64, half: f64, body: &Body) -> Result<Raster> {
    let archive = archive(path)?;
    let system = String::from_utf8(unzip(&archive, ".prj")?)?;
    ensure!(
        system.contains("Stereographic_South_Pole") && system.contains("UNIT[\"Meter\",1.0]"),
        "outlines in another projection"
    );
    let n = (2.0 * half / step).ceil() as usize;
    let last = n as f64 - 1.0;
    let mut out = vec![f32::NAN; n * n];
    for rings in polygons(&unzip(&archive, ".shp")?)? {
        let place = |p: &(f64, f64)| (last / 2.0 + p.0 / step, last / 2.0 - p.1 / step);
        let rings: Vec<Ring> = rings
            .iter()
            .map(|r| r.iter().map(place).collect())
            .collect();
        fill(&rings, n, n, |i| out[i] = 1.0);
    }
    Raster::from_memory(Grid::polar(true, n, n, step, body.radius), n, n, &out)
}

type Ring = Vec<(f64, f64)>;

/// Polygons of a shapefile in the units of the file.
fn polygons(d: &[u8]) -> Result<Vec<Vec<Ring>>> {
    fn at<const N: usize>(d: &[u8], i: usize) -> Result<[u8; N]> {
        let part = i.checked_add(N).and_then(|end| d.get(i..end));
        Ok(part.context("a short shapefile")?.try_into()?)
    }
    let whole = |d: &[u8], i: usize| Ok::<_, anyhow::Error>(u32::from_le_bytes(at(d, i)?) as usize);
    ensure!(
        at::<4>(d, 0)? == 9994i32.to_be_bytes() && d.len() >= 100,
        "not a shapefile"
    );
    let (mut out, mut pos) = (Vec::new(), 100);
    while pos < d.len() {
        let len = u32::from_be_bytes(at(d, pos + 4)?) as usize * 2;
        let rec = d.get(pos + 8..pos + 8 + len);
        let rec = rec.context("a short shapefile")?;
        pos += 8 + len;
        // Kinds 15 and 25 add heights and measures after the same body.
        if !matches!(whole(rec, 0)?, 5 | 15 | 25) {
            continue;
        }
        let (parts, points) = (whole(rec, 36)?, whole(rec, 40)?);
        ensure!(
            parts <= rec.len() / 4 && points <= rec.len() / 16,
            "a short shapefile"
        );
        let mut ends: Vec<usize> = (0..parts)
            .map(|i| whole(rec, 44 + 4 * i))
            .collect::<Result<_>>()?;
        ends.push(points);
        ensure!(ends.windows(2).all(|w| w[0] <= w[1]), "parts out of order");
        let base = 44 + 4 * parts;
        let point = |i: usize| -> Result<(f64, f64)> {
            let x = f64::from_le_bytes(at(rec, base + 16 * i)?);
            let y = f64::from_le_bytes(at(rec, base + 16 * i + 8)?);
            ensure!(x.abs() < 1e8 && y.abs() < 1e8, "a point far away");
            Ok((x, y))
        };
        let rings = ends.windows(2).map(|w| (w[0]..w[1]).map(point).collect());
        out.push(rings.collect::<Result<_>>()?);
    }
    Ok(out)
}

/// Calls `paint` with the number of each sample inside of the rings, given in
/// columns and rows; a ring within a ring is a hole.
fn fill(rings: &[Ring], width: usize, height: usize, mut paint: impl FnMut(usize)) {
    let ys = || rings.iter().flatten().map(|p| p.1);
    let low = ys().fold(f64::INFINITY, f64::min).ceil().max(0.0) as usize;
    let high = ys().fold(f64::NEG_INFINITY, f64::max).floor();
    let mut cuts = Vec::new();
    for row in (low..height).take_while(|r| *r as f64 <= high) {
        let y = row as f64;
        cuts.clear();
        for r in rings {
            for (i, a) in r.iter().enumerate() {
                let b = r[(i + 1) % r.len()];
                if (a.1 <= y) != (b.1 <= y) {
                    cuts.push(a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0));
                }
            }
        }
        cuts.sort_unstable_by(f64::total_cmp);
        for w in cuts.as_chunks::<2>().0 {
            let from = w[0].ceil().max(0.0) as usize;
            for col in (from..width).take_while(|c| *c as f64 <= w[1]) {
                paint(row * width + col);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hole_stays_empty() {
        let square = |a: f64, b: f64| vec![(a, a), (b, a), (b, b), (a, b), (a, a)];
        let mut seen = vec![0; 100];
        let holed = [square(0.5, 8.5), square(2.5, 5.5)];
        fill(&holed, 10, 10, |i| seen[i] += 1);
        assert_eq!(seen.iter().sum::<i32>(), 64 - 9);
        assert_eq!((seen[11], seen[44], seen[0], seen[99]), (1, 0, 0, 0));
        // Beyond the edges there is nothing to paint.
        fill(&[square(-50.0, 50.0)], 10, 10, |i| seen[i] = 7);
        assert!(seen.iter().all(|v| *v == 7));
    }

    #[test]
    fn broken_shapes_end_in_an_error() {
        let mut d = vec![0; 100];
        d[..4].copy_from_slice(&9994i32.to_be_bytes());
        assert!(polygons(&d).unwrap().is_empty());
        let mut rec = vec![0; 60];
        rec[0] = 5;
        rec[36..40].copy_from_slice(&u32::MAX.to_le_bytes());
        d.extend(1i32.to_be_bytes());
        d.extend(30i32.to_be_bytes());
        d.extend(&rec);
        assert!(polygons(&d).is_err());
        assert!(polygons(&d[..120]).is_err());
        assert!(polygons(b"nothing").is_err());
    }
}
