//! All zooms of a map of a frame: the deepest one from the sources, the
//! others from the next one, except where that has no tiles.

use super::spool::Spool;
use crate::warp::{Layout, OVERVIEW, SIDE, Sources, is_built, position, tiles};
use anyhow::{Context, Result, ensure};
use geocore::Frame;
use geocore::mercator::TileId;
use geoformat::raster::{HeightTile, SAMPLES};
use rayon::prelude::*;

/// Tiles between two writes.
const BATCH: usize = 64;

/// What the tiles of the spool hold.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Content {
    /// Heights in the format of the map, rounded to so many centimetres.
    Heights { step_cm: u16 },
    /// Numbers of the bands from `low` to `high` in 16 bits, for pictures.
    Numbers { low: f32, high: f32 },
    /// Numbers that are names, the same way.
    Names,
}

impl Content {
    pub fn layout(self) -> Layout {
        match self {
            Self::Heights { .. } => Layout::Corners,
            _ => Layout::Centres,
        }
    }

    /// `None`: nothing is known in this tile.
    fn pack(self, v: Vec<f32>) -> Result<Option<Vec<u8>>> {
        if v.iter().all(|v| v.is_nan()) {
            return Ok(None);
        }
        let (low, step) = match self {
            Self::Heights { step_cm } => {
                let t = HeightTile::new(v).context("the size of a tile")?;
                return Ok(Some(pack_heights(&t, step_cm)?));
            }
            Self::Numbers { low, high } => (low, (high - low) / LAST),
            Self::Names => (0.0, 1.0),
        };
        let one = |v: &f32| {
            if v.is_nan() {
                NONE
            } else {
                ((v - low) / step).round().clamp(0.0, LAST) as u16
            }
        };
        // Low bytes and high bytes apart: the latter hardly change.
        let all: Vec<u16> = v.iter().map(one).collect();
        let mut raw: Vec<u8> = all.iter().map(|v| *v as u8).collect();
        raw.extend(all.iter().map(|v| (*v >> 8) as u8));
        Ok(Some(zstd::bulk::compress(&raw, 1)?))
    }

    /// Of `n` numbers.
    pub fn unpack(self, blob: &[u8], n: usize) -> Result<Vec<f32>> {
        let (low, step) = match self {
            Self::Heights { .. } => return Ok(HeightTile::decode(blob)?.heights().to_vec()),
            Self::Numbers { low, high } => (low, (high - low) / LAST),
            Self::Names => (0.0, 1.0),
        };
        let raw = zstd::bulk::decompress(blob, n * 2)?;
        ensure!(raw.len() == n * 2, "a tile of the work file");
        let (a, b) = raw.split_at(n);
        let one = |(a, b): (&u8, &u8)| match u16::from_le_bytes([*a, *b]) {
            NONE => f32::NAN,
            v => f32::from(v) * step + low,
        };
        Ok(a.iter().zip(b).map(one).collect())
    }
}

const NONE: u16 = u16::MAX;
const LAST: f32 = (u16::MAX - 1) as f32;

/// Steps between neighbours have 16 bits: where the ground is wilder than
/// that, a coarser step has to do.
fn pack_heights(t: &HeightTile, step_cm: u16) -> Result<Vec<u8>> {
    let mut step = step_cm;
    loop {
        match t.encode(step, 12) {
            Err(_) if step < 1000 => step *= 5,
            done => return Ok(done?),
        }
    }
}

/// Fills the spool with the tiles that it does not have. `told` hears the part
/// that is done.
pub fn grow(
    spool: &mut Spool,
    sources: &Sources,
    frame: Frame,
    max_zoom: u8,
    content: Content,
    told: &dyn Fn(f32),
) -> Result<()> {
    let all: usize = (0..=max_zoom).map(|z| tiles(frame, z).len()).sum();
    // Rows of tiles read the same rows of the source.
    let order = |t: &TileId| (t.y, t.x);
    let mut done = 0;
    let open = |t: &TileId| !spool.has(t.key());
    if frame != Frame::Main && (0..=OVERVIEW).any(|z| tiles(frame, z).iter().any(open)) {
        sources.prepare()?;
    }
    for z in (0..=max_zoom).rev() {
        let mut todo = tiles(frame, z);
        done += todo.len();
        todo.retain(|t| !spool.has(t.key()));
        done -= todo.len();
        todo.sort_unstable_by_key(order);
        for batch in todo.chunks(BATCH) {
            told(done as f32 / all as f32);
            let ready: Vec<(u64, Option<Vec<u8>>)> = batch
                .par_iter()
                .map_init(
                    || sources.warper(frame),
                    |warper, t| {
                        if !sources.reach(frame, *t) {
                            return Ok((t.key(), None));
                        }
                        let v = if z == max_zoom {
                            warper.tile(*t, content.layout())?
                        } else {
                            let from_source = |x, y, out: &mut [f32]| warper.sample(z, x, y, out);
                            above(spool, frame, *t, content, sources.bands(), from_source)?
                        };
                        Ok((t.key(), content.pack(v)?))
                    },
                )
                .collect::<Result<_>>()?;
            spool.push(&ready)?;
            done += batch.len();
        }
    }
    told(1.0);
    Ok(())
}

/// A tile from those of the next zoom; `source` gives what they do not cover.
fn above(
    spool: &Spool,
    frame: Frame,
    t: TileId,
    content: Content,
    bands: usize,
    source: impl FnMut(f64, f64, &mut [f32]) -> Result<()>,
) -> Result<Vec<f32>> {
    match content {
        Content::Heights { .. } => corners(spool, frame, t, content, source),
        _ => centres(spool, frame, t, content, bands, source),
    }
}

/// Each sample is the mean of nine, weighted 1-2-1 both ways; it takes in the
/// neighbours of the four children, for the edges.
fn corners(
    spool: &Spool,
    frame: Frame,
    t: TileId,
    content: Content,
    mut source: impl FnMut(f64, f64, &mut [f32]) -> Result<()>,
) -> Result<Vec<f32>> {
    const GRID: usize = 2 * SIDE + 3;
    let n = 1i64 << (t.z + 1);
    let mut grid = vec![f32::NAN; GRID * GRID];
    // Beyond the upper and lower edge of the map there is nothing to miss.
    let mut covered = vec![false; GRID * GRID];
    let (x0, y0) = (i64::from(t.x) * 2, i64::from(t.y) * 2);
    for (dx, dy) in (-1..=2i64).flat_map(|y| (-1..=2i64).map(move |x| (x, y))) {
        let (x, y) = ((x0 + dx).rem_euclid(n), y0 + dy);
        let outside = !(0..n).contains(&y);
        let child = TileId::new(t.z + 1, x as u32, y.clamp(0, n - 1) as u32);
        let child = child.context("a tile below")?;
        if !outside && !is_built(frame, child) {
            continue;
        }
        let blob = if outside {
            None
        } else {
            spool.get(child.key())?
        };
        let v = blob
            .map(|b| content.unpack(&b, SAMPLES * SAMPLES))
            .transpose()?;
        for r in 0..=SIDE {
            let row = dy * SIDE as i64 + r as i64 + 1;
            if !(0..GRID as i64).contains(&row) {
                continue;
            }
            for c in 0..=SIDE {
                let col = dx * SIDE as i64 + c as i64 + 1;
                if !(0..GRID as i64).contains(&col) {
                    continue;
                }
                let at = row as usize * GRID + col as usize;
                covered[at] = true;
                if let Some(v) = &v
                    && !v[r * SAMPLES + c].is_nan()
                {
                    grid[at] = v[r * SAMPLES + c];
                }
            }
        }
    }
    let mut out = vec![f32::NAN; SAMPLES * SAMPLES];
    for (i, out) in out.iter_mut().enumerate() {
        let (r, c) = (i / SAMPLES, i % SAMPLES);
        let nine = (0..9).map(|k| {
            let weight = [1.0, 2.0, 1.0];
            (
                (2 * r + k / 3) * GRID + 2 * c + k % 3,
                weight[k / 3] * weight[k % 3],
            )
        });
        if nine.clone().any(|(at, _)| !covered[at]) {
            let (x, y) = position(t, Layout::Corners, c, r);
            source(x, y, std::slice::from_mut(out))?;
            continue;
        }
        let (mut sum, mut known) = (0.0, 0.0);
        for (at, w) in nine {
            if !grid[at].is_nan() {
                sum += f64::from(grid[at]) * w;
                known += w;
            }
        }
        if known >= 8.0 {
            *out = (sum / known) as f32;
        }
    }
    Ok(out)
}

fn centres(
    spool: &Spool,
    frame: Frame,
    t: TileId,
    content: Content,
    bands: usize,
    mut source: impl FnMut(f64, f64, &mut [f32]) -> Result<()>,
) -> Result<Vec<f32>> {
    let mut out = vec![f32::NAN; SIDE * SIDE * bands];
    let half = SIDE / 2;
    for (n, child) in t.children().into_iter().enumerate() {
        let (left, top) = (n % 2 * half, n / 2 * half);
        let there = is_built(frame, child);
        let v = match spool.get(child.key())? {
            Some(b) => content.unpack(&b, SIDE * SIDE * bands)?,
            None if there => continue,
            None => Vec::new(),
        };
        for (r, c) in (0..half).flat_map(|r| (0..half).map(move |c| (r, c))) {
            let to = ((top + r) * SIDE + left + c) * bands;
            let to = &mut out[to..to + bands];
            if !there {
                let (x, y) = position(t, Layout::Centres, left + c, top + r);
                source(x, y, to)?;
                continue;
            }
            for (band, to) in to.iter_mut().enumerate() {
                let four = [(0, 0), (0, 1), (1, 0), (1, 1)]
                    .map(|(y, x)| v[((2 * r + y) * SIDE + 2 * c + x) * bands + band]);
                *to = if content == Content::Names {
                    most(four)
                } else {
                    mean(four)
                };
            }
        }
    }
    Ok(out)
}

/// Known if half of the four are.
fn mean(four: [f32; 4]) -> f32 {
    let known = four.iter().filter(|v| !v.is_nan());
    let n = known.clone().count();
    if n < 2 {
        return f32::NAN;
    }
    known.sum::<f32>() / n as f32
}

/// The name that most of the four have; of several the first one.
fn most(four: [f32; 4]) -> f32 {
    let count = |v: f32| four.iter().filter(|o| **o == v).count();
    let mut best = (0, f32::NAN);
    for v in four {
        if count(v) > best.0 {
            best = (count(v), v);
        }
    }
    best.1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read::{Grid, Raster};
    use crate::warp::Part;
    use geocore::body::MOON;

    fn sources(names: bool) -> Sources {
        let (w, h) = (360, 180);
        let mut data = Vec::new();
        for (r, c) in (0..h).flat_map(|r| (0..w).map(move |c| (r, c))) {
            let (lon, lat) = (f64::from(c) + 0.5, 89.5 - f64::from(r));
            let v = lat.to_radians().sin() * 5000.0
                + lat.to_radians().cos() * lon.to_radians().cos() * 3000.0;
            data.push(if names { (v / 1000.0).round().abs() } else { v } as f32);
        }
        let grid = Grid::whole(w as usize, h as usize, 0.0);
        let r = Raster::from_memory(grid, w as usize, h as usize, &data).unwrap();
        Sources::new(vec![Part::everywhere(r)], &MOON, names).unwrap()
    }

    #[test]
    fn neighbours_agree_at_every_zoom_and_a_broken_run_ends_the_same() {
        let dir = tempfile::tempdir().unwrap();
        let s = sources(false);
        let content = Content::Heights { step_cm: 50 };
        for frame in [Frame::Main, Frame::South] {
            let path = dir.path().join(frame.id());
            let mut spool = Spool::open(&path, &[1; 32]).unwrap();
            grow(&mut spool, &s, frame, 5, content, &|_| {}).unwrap();
            for z in 0..=5u8 {
                let get = |x: u32, y: u32| {
                    let t = TileId::new(z, x, y).unwrap();
                    let b = spool.get(t.key()).unwrap()?;
                    Some(content.unpack(&b, SAMPLES * SAMPLES).unwrap())
                };
                for t in tiles(frame, z)
                    .into_iter()
                    .step_by(if z > 3 { 7 } else { 3 })
                {
                    let v = get(t.x, t.y).unwrap();
                    assert!(v.iter().all(|v| !v.is_nan()), "{t:?}");
                    let last = SAMPLES - 1;
                    if let Some(o) = get((t.x + 1) % (1 << z), t.y) {
                        for r in 0..SAMPLES {
                            assert_eq!(v[r * SAMPLES + last], o[r * SAMPLES], "{t:?} {r}");
                        }
                    }
                    if let Some(o) = (t.y + 1 < 1 << z).then(|| get(t.x, t.y + 1)).flatten() {
                        assert_eq!(v[last * SAMPLES..], o[..SAMPLES], "{t:?}");
                    }
                }
            }
            // Half of the file is lost.
            let whole: Vec<_> = spool
                .keys()
                .iter()
                .map(|k| spool.get(*k).unwrap())
                .collect();
            drop(spool);
            let len = std::fs::metadata(&path).unwrap().len();
            let f = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
            f.set_len(len / 2).unwrap();
            drop(f);
            let mut spool = Spool::open(&path, &[1; 32]).unwrap();
            assert!(spool.len() > 10);
            grow(&mut spool, &s, frame, 5, content, &|_| {}).unwrap();
            let again: Vec<_> = spool
                .keys()
                .iter()
                .map(|k| spool.get(*k).unwrap())
                .collect();
            assert!(whole == again);
        }
    }

    #[test]
    fn pictures_and_names() {
        let dir = tempfile::tempdir().unwrap();
        for (names, content) in [
            (
                false,
                Content::Numbers {
                    low: -6000.0,
                    high: 6000.0,
                },
            ),
            (true, Content::Names),
        ] {
            let s = sources(names);
            let mut spool = Spool::open(&dir.path().join("p"), &[names.into(); 32]).unwrap();
            grow(&mut spool, &s, Frame::North, 5, content, &|_| {}).unwrap();
            let t = TileId::new(1, 1, 0).unwrap();
            let v = spool.get(t.key()).unwrap().unwrap();
            let v = content.unpack(&v, SIDE * SIDE).unwrap();
            let straight = s.warper(Frame::North).tile(t, Layout::Centres).unwrap();
            for (a, b) in v.iter().zip(&straight) {
                if names {
                    assert!(a.fract() == 0.0 && (a - b).abs() <= 1.0);
                } else {
                    assert!((a - b).abs() < 20.0, "{a} {b}");
                }
            }
        }
        assert_eq!(most([f32::NAN, 3.0, 4.0, 4.0]), 4.0);
        assert!(mean([f32::NAN, f32::NAN, f32::NAN, 1.0]).is_nan());
    }
}
