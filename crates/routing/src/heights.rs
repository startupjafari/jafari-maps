//! Heights along the roads: from a terrain file to time factors of segments.
//!
//! The terrain model is a surface with houses, trees and noise, so raw
//! differences would add climbs that do not exist. The profile of the whole
//! network is smoothed at once: heights `h` minimise
//!
//! `∫ (h - raw)² dx + SMOOTH² ∫ h'² dx`
//!
//! along the roads. Bridges and tunnels have no first term, which makes them
//! straight lines between their ends, however many pieces they consist of.
//! Inner points of a segment are eliminated exactly, and only the junctions
//! remain as unknowns, solved by conjugate gradients.

use crate::format::{Seg, flag};
use crate::import::Network;
use crate::slope::{Factors, LEVEL, STEPS};
use anyhow::Context;
use geocore::varint::Cursor;
use geocore::{Coord, geodesy};
use geoformat::raster::{self, HeightTile};
use geoformat::{BlobReader, Container, FileKind};
use rayon::prelude::*;
use serde::Serialize;
use std::path::Path;

/// Longest distance between height samples, metres. The terrain grid is
/// about twice as coarse.
const SAMPLE: f64 = 25.0;
/// Reach of the smoothing, metres.
const SMOOTH: f64 = 60.0;
/// Accuracy of the heights of junctions, metres.
const EXACT: f64 = 1e-4;
const ROUNDS: usize = 5000;
/// Decoded tiles per thread, 264 KB each.
const TILES: usize = 24;

#[derive(Clone, Debug, Default, Serialize)]
pub struct TerrainStats {
    /// Kilometres of roads with known heights.
    pub known_km: f64,
    /// Segments on bridges and in tunnels.
    pub structures: usize,
    pub rounds: usize,
    pub seconds: f64,
}

struct Terrain {
    file: Container,
    zoom: u8,
}

impl Terrain {
    fn open(path: &Path) -> anyhow::Result<Self> {
        let file = Container::open(path, FileKind::Raster)?;
        let meta: serde_json::Value = serde_json::from_slice(&file.section(*b"META")?)?;
        let zoom = meta["max_zoom"]
            .as_u64()
            .filter(|z| *z <= u64::from(raster::MAX_ZOOM))
            .context("the terrain file has no valid max_zoom")? as u8;
        Ok(Self { file, zoom })
    }
}

/// Heights from the deepest zoom only: coarse tiles smear the values over
/// kilometres at the rim of the data.
struct Sampler<'a> {
    set: BlobReader<'a>,
    zoom: u8,
    /// Key, time of the last use, tile (`None`: not in the file).
    tiles: Vec<(u64, u64, Option<HeightTile>)>,
    clock: u64,
}

impl<'a> Sampler<'a> {
    fn new(t: &'a Terrain) -> geoformat::Result<Self> {
        Ok(Self {
            set: t.file.blobs(raster::BLOBS)?,
            zoom: t.zoom,
            tiles: Vec::new(),
            clock: 0,
        })
    }

    fn at(&mut self, p: Coord) -> geoformat::Result<Option<f64>> {
        let (tile, u, v) = raster::locate(p, self.zoom);
        let key = tile.key();
        self.clock += 1;
        let i = match self.tiles.iter().position(|t| t.0 == key) {
            Some(i) => i,
            None => {
                let new = self.set.get(key)?.map(HeightTile::decode).transpose()?;
                if self.tiles.len() >= TILES {
                    let oldest = (0..TILES).min_by_key(|i| self.tiles[*i].1).unwrap_or(0);
                    self.tiles.swap_remove(oldest);
                }
                self.tiles.push((key, 0, new));
                self.tiles.len() - 1
            }
        };
        self.tiles[i].1 = self.clock;
        Ok(self.tiles[i]
            .2
            .as_ref()
            .and_then(|t| t.sample(u, v))
            .map(f64::from))
    }
}

/// A segment as an equation between the heights of its ends:
/// `[[aa, ab], [ab, bb]] · h = [fa, fb]`. Zeros: heights are not known.
#[derive(Clone, Copy, Default)]
struct Link {
    aa: f64,
    ab: f64,
    bb: f64,
    fa: f64,
    fb: f64,
}

#[derive(Default)]
struct Scratch {
    line: Vec<Coord>,
    raw: Vec<f64>,
    /// Heights of the inner points when both ends are at zero.
    inner: Vec<f64>,
    /// Share of the first end in them; that of the last end mirrors it.
    share: Vec<f64>,
    ratio: Vec<f64>,
    slopes: Vec<i32>,
}

fn structure(s: &Seg) -> bool {
    s.flags & flag::STRUCTURE != 0
}

fn points(net: &Network, s: &Seg, line: &mut Vec<Coord>) -> anyhow::Result<()> {
    let node = |n: u32| {
        let c = net.nodes[n as usize];
        Coord::new(c[0], c[1])
    };
    line.clear();
    let mut p = node(s.from);
    line.push(p);
    if s.geom != 0 {
        let mut c = Cursor::new(&net.geom[s.geom as usize * 4..]);
        for _ in 0..c.count()? {
            let (x, y) = (c.signed()? as i32, c.signed()? as i32);
            p = Coord::new(p.lon + x, p.lat + y);
            line.push(p);
        }
    }
    line.push(node(s.to));
    Ok(())
}

impl Scratch {
    /// Raw heights at equal distances along a segment; `false` if any of
    /// them is unknown.
    fn sample(
        &mut self,
        net: &Network,
        s: &Seg,
        terrain: &mut Sampler<'_>,
    ) -> anyhow::Result<bool> {
        points(net, s, &mut self.line)?;
        self.raw.clear();
        let n = (s.metres() / SAMPLE).ceil().max(1.0) as usize;
        let lengths: Vec<f64> = self
            .line
            .windows(2)
            .map(|w| geodesy::haversine(w[0], w[1]))
            .collect();
        let total: f64 = lengths.iter().sum();
        let (mut i, mut before) = (0, 0.0);
        for k in 0..=n {
            let want = total * k as f64 / n as f64;
            while i + 1 < lengths.len() && before + lengths[i] < want {
                before += lengths[i];
                i += 1;
            }
            let part = if lengths[i] > 0.0 {
                ((want - before) / lengths[i]).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let (a, b) = (self.line[i], self.line[i + 1]);
            let mix = |a: i32, b: i32| {
                (f64::from(a) + (f64::from(b) - f64::from(a)) * part).round() as i32
            };
            match terrain.at(Coord::new(mix(a.lon, b.lon), mix(a.lat, b.lat)))? {
                Some(h) => self.raw.push(h),
                None => return Ok(false),
            }
        }
        Ok(true)
    }

    /// Eliminates the inner points of the sampled segment.
    fn link(&mut self, metres: f64) -> Link {
        let n = self.raw.len() - 1;
        let d = (metres / n as f64).max(0.1);
        let c = SMOOTH * SMOOTH / d;
        let diagonal = d + 2.0 * c;
        let m = n - 1;
        // Tridiagonal elimination, both right sides at once.
        self.ratio.clear();
        self.inner.clear();
        self.share.clear();
        for i in 0..m {
            let (r, p, s) = match i {
                0 => (0.0, 0.0, 1.0),
                _ => (self.ratio[i - 1], self.inner[i - 1], self.share[i - 1]),
            };
            let pivot = diagonal - c * r;
            self.ratio.push(c / pivot);
            self.inner.push((d * self.raw[i + 1] + c * p) / pivot);
            self.share.push(c * s / pivot);
        }
        for i in (0..m.saturating_sub(1)).rev() {
            self.inner[i] += self.ratio[i] * self.inner[i + 1];
            self.share[i] += self.ratio[i] * self.share[i + 1];
        }
        let (near, far) = match m {
            0 => (0.0, 1.0),
            _ => (self.share[0], self.share[m - 1]),
        };
        let own = d / 2.0 + c - c * near;
        let inner = |v: Option<&f64>| c * v.copied().unwrap_or(0.0);
        Link {
            aa: own,
            ab: -c * far,
            bb: own,
            fa: d / 2.0 * self.raw[0] + inner(self.inner.first()),
            fb: d / 2.0 * self.raw[n] + inner(self.inner.last()),
        }
    }

    /// Slopes between the samples once the heights of the ends are known.
    fn slopes(&mut self, metres: f64, a: f64, b: f64) {
        let m = self.inner.len();
        let d = (metres / (m + 1) as f64).max(0.1);
        self.slopes.clear();
        let mut last = a;
        for i in 0..=m {
            let h = if i == m {
                b
            } else {
                self.inner[i] + a * self.share[i] + b * self.share[m - 1 - i]
            };
            self.slopes.push(((h - last) / d * STEPS).round() as i32);
            last = h;
        }
    }
}

/// Time factors `(profile - 1) * 2 + direction` of every segment.
pub fn grades(net: &Network, terrain: &Path) -> anyhow::Result<(Vec<[u16; 4]>, TerrainStats)> {
    const CHUNK: usize = 4096;
    let start = std::time::Instant::now();
    let terrain = Terrain::open(terrain)
        .with_context(|| format!("reading heights from {}", terrain.display()))?;
    // Neighbours on the map are neighbours in the list, so a few tiles per
    // thread are enough.
    let links: Vec<Vec<Link>> = net
        .segs
        .par_chunks(CHUNK)
        .map(|segs| {
            let mut sampler = Sampler::new(&terrain)?;
            let mut scratch = Scratch::default();
            let mut link = |s: &Seg| -> anyhow::Result<Link> {
                if s.flags & flag::FERRY != 0 {
                    return Ok(Link::default());
                }
                if structure(s) {
                    let c = SMOOTH * SMOOTH / s.metres().max(0.1);
                    return Ok(Link {
                        aa: c,
                        ab: -c,
                        bb: c,
                        ..Link::default()
                    });
                }
                let known = scratch.sample(net, s, &mut sampler)?;
                Ok(if known {
                    scratch.link(s.metres())
                } else {
                    Link::default()
                })
            };
            segs.iter().map(&mut link).collect()
        })
        .collect::<anyhow::Result<_>>()?;
    let links: Vec<Link> = links.concat();
    let (heights, rounds) = solve(net, &links)?;

    let factors = Factors::new();
    let grades: Vec<Vec<[u16; 4]>> = net
        .segs
        .par_chunks(CHUNK)
        .zip(links.par_chunks(CHUNK))
        .map(|(segs, links)| {
            let mut sampler = Sampler::new(&terrain)?;
            let mut scratch = Scratch::default();
            let mut grade = |(s, l): (&Seg, &Link)| -> anyhow::Result<[u16; 4]> {
                if l.aa == 0.0 {
                    return Ok([LEVEL; 4]);
                }
                if structure(s) {
                    scratch.inner.clear();
                } else {
                    scratch.sample(net, s, &mut sampler)?;
                    scratch.link(s.metres());
                }
                let (a, b) = (heights[s.from as usize], heights[s.to as usize]);
                scratch.slopes(s.metres(), a, b);
                Ok(std::array::from_fn(|k| {
                    factors.of(s, k / 2 + 1, k % 2, &scratch.slopes)
                }))
            };
            segs.iter().zip(links).map(&mut grade).collect()
        })
        .collect::<anyhow::Result<_>>()?;
    let on_land = |(s, l): (&Seg, &Link)| (l.aa != 0.0).then(|| s.metres());
    let stats = TerrainStats {
        known_km: net
            .segs
            .iter()
            .zip(&links)
            .filter(|(s, _)| !structure(s))
            .filter_map(on_land)
            .sum::<f64>()
            / 1000.0,
        structures: net.segs.iter().filter(|s| structure(s)).count(),
        rounds,
        seconds: start.elapsed().as_secs_f64(),
    };
    Ok((grades.concat(), stats))
}

/// Heights of the junctions and the number of iterations. Sums are taken in
/// fixed chunks: the result must not depend on the threads, or the reference
/// search would see other weights than the file.
fn solve(net: &Network, links: &[Link]) -> anyhow::Result<(Vec<f64>, usize)> {
    const CHUNK: usize = 1 << 14;
    let n = net.nodes.len();
    let around = |v: usize| {
        net.leaving(v as u32)
            .iter()
            .map(|&d| (&links[d as usize / 2], d & 1 == 0, net.ends(d).1))
    };
    let dot = |a: &[f64], b: &[f64]| -> f64 {
        let parts: Vec<f64> = a
            .par_chunks(CHUNK)
            .zip(b.par_chunks(CHUNK))
            .map(|(a, b)| a.iter().zip(b).map(|(a, b)| a * b).sum())
            .collect();
        parts.iter().sum()
    };
    let own: Vec<(f64, f64)> = (0..n)
        .into_par_iter()
        .map(|v| {
            around(v).fold((0.0, 0.0), |(k, f), (l, first, _)| {
                if first {
                    (k + l.aa, f + l.fa)
                } else {
                    (k + l.bb, f + l.fb)
                }
            })
        })
        .collect();
    let apply = |x: &[f64], out: &mut Vec<f64>| {
        (0..n)
            .into_par_iter()
            .map(|v| own[v].0 * x[v] + around(v).map(|(l, _, u)| l.ab * x[u as usize]).sum::<f64>())
            .collect_into_vec(out);
    };
    // Conjugate gradients with the diagonal as preconditioner.
    let scaled = |r: &[f64], out: &mut Vec<f64>| {
        r.par_iter()
            .zip(&own)
            .map(|(r, o)| if o.0 > 0.0 { r / o.0 } else { 0.0 })
            .collect_into_vec(out);
    };
    let f: Vec<f64> = own.iter().map(|o| o.1).collect();
    let (mut x, mut ax, mut z) = (Vec::new(), Vec::new(), Vec::new());
    scaled(&f, &mut x);
    apply(&x, &mut ax);
    let mut r: Vec<f64> = f.iter().zip(&ax).map(|(f, a)| f - a).collect();
    scaled(&r, &mut z);
    let mut p = z.clone();
    let mut rz = dot(&r, &z);
    for round in 0..ROUNDS {
        if z.par_iter().all(|z| z.abs() < EXACT) {
            return Ok((x, round));
        }
        apply(&p, &mut ax);
        let step = rz / dot(&p, &ax);
        x.par_iter_mut().zip(&p).for_each(|(x, p)| *x += step * p);
        r.par_iter_mut().zip(&ax).for_each(|(r, a)| *r -= step * a);
        scaled(&r, &mut z);
        let next = dot(&r, &z);
        let keep = next / rz;
        rz = next;
        p.par_iter_mut()
            .zip(&z)
            .for_each(|(p, z)| *p = z + keep * *p);
    }
    anyhow::bail!("smoothing the heights did not converge")
}
