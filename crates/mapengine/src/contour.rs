//! Lines of equal height, built in the worker from a terrain tile.
//!
//! Marching squares (Lorensen, Cline 1987, in two dimensions) on a smoothed
//! grid. Every filter here continues the grid past an edge of the terrain tile
//! by odd reflection, which leaves the values on the edge a function of the
//! samples on that edge alone. Neighbours share those samples, so lines of
//! two tiles meet in the same point although neither knows the other.

use crate::prepare::{LabelSource, LineInstance, Prepared, Range, sort_lines};
use crate::style;
use crate::terrain::fill_gaps;
use geocore::TileId;
use geoformat::raster::{CELLS, HeightTile, SAMPLES};
use std::collections::HashMap;

/// Contours are not shown at lower zooms.
pub const MIN_ZOOM: u8 = 9;
/// Deeper tiles would only repeat what the data can tell.
pub const MAX_ZOOM: u8 = 14;
/// Cells on a side of the grid that is contoured.
const GRID: usize = 128;
const UNIT: f32 = 4096.0 / GRID as f32;
/// Closed lines shorter than this are noise of the model or useless specks.
const SHORTEST_RING: f32 = 300.0;
const TOLERANCE: f32 = 1.6;

/// Height between two lines, metres.
pub fn step(zoom: u8) -> i32 {
    match zoom {
        ..=9 => 200,
        10 | 11 => 100,
        12 => 50,
        13 => 20,
        _ => 10,
    }
}

/// Smoothing passes. Fine steps show the noise of a surface model first.
fn passes(zoom: u8) -> usize {
    match zoom {
        ..=11 => 3,
        12 => 6,
        13 => 10,
        _ => 14,
    }
}

/// One binomial pass (1 2 1)/4 along rows and columns.
fn smooth(g: &mut [f32], n: usize) {
    for vertical in [false, true] {
        let at = |line: usize, k: usize| {
            if vertical { k * n + line } else { line * n + k }
        };
        for line in 0..n {
            // The reflected neighbour of an end keeps the end as it is.
            let mut before = g[at(line, 0)];
            for k in 1..n - 1 {
                let i = at(line, k);
                let here = g[i];
                g[i] = (before + 2.0 * here + g[at(line, k + 1)]) / 4.0;
                before = here;
            }
        }
    }
}

/// Weights of the uniform cubic B-spline (de Boor 1978) for `GRID` + 1 points
/// of a window that starts at `from` and is `cells` wide: first sample, weights.
fn spline(from: usize, cells: usize) -> Vec<(usize, [f32; 4])> {
    (0..=GRID)
        .map(|i| {
            let x = from as f32 + (i * cells) as f32 / GRID as f32;
            let k = (x as usize).min(SAMPLES - 2);
            let t = x - k as f32;
            let u = 1.0 - t;
            let w = [
                u * u * u / 6.0,
                (3.0 * t * t * t - 6.0 * t * t + 4.0) / 6.0,
                (3.0 * u * u * u - 6.0 * u * u + 4.0) / 6.0,
                t * t * t / 6.0,
            ];
            (k, w)
        })
        .collect()
}

fn blend(k: usize, w: [f32; 4], at: impl Fn(usize) -> f32) -> f32 {
    let (b, c) = (at(k), at(k + 1));
    let a = if k > 0 { at(k - 1) } else { 2.0 * b - c };
    let d = if k + 2 < SAMPLES {
        at(k + 2)
    } else {
        2.0 * c - b
    };
    a * w[0] + b * w[1] + c * w[2] + d * w[3]
}

/// Smooth heights at the corners of the contour grid.
fn resample(g: &[f32], col: usize, row: usize, cells: usize) -> Vec<f32> {
    let (xs, ys) = (spline(col, cells), spline(row, cells));
    let first = row.saturating_sub(1);
    let last = (row + cells + 2).min(SAMPLES - 1);
    let rows: Vec<f32> = (first..=last)
        .flat_map(|r| {
            xs.iter()
                .map(move |&(k, w)| blend(k, w, |c| g[r * SAMPLES + c]))
        })
        .collect();
    ys.iter()
        .flat_map(|&(k, w)| {
            let rows = &rows;
            (0..=GRID).map(move |c| blend(k, w, |r| rows[(r - first) * (GRID + 1) + c]))
        })
        .collect()
}

type P = [f32; 2];

/// Lines at one level. `known` tells whether a cell has data.
fn march(h: &[f32], known: &[bool], cells: &[u32], level: f32) -> Vec<Vec<P>> {
    let n = GRID + 1;
    // A crossing is named by the grid edge it lies on. Seen from the two cells
    // of an edge the height changes in opposite directions, so the end of a
    // segment in one cell is the beginning of the segment in the next.
    let mut next: HashMap<u32, u32> = HashMap::new();
    let mut ends: HashMap<u32, ()> = HashMap::new();
    for &cell in cells {
        let (x, y) = (cell as usize % GRID, cell as usize / GRID);
        if !known[cell as usize] {
            continue;
        }
        let i = y * n + x;
        let corners = [i, i + 1, i + n + 1, i + n];
        let above = corners.map(|c| h[c] >= level);
        // Clockwise from the northern edge: horizontal ones are even numbers.
        let edges = [2 * i, 2 * (i + 1) + 1, 2 * (i + n), 2 * i + 1].map(|e| e as u32);
        let cross: Vec<(u32, bool)> = (0..4)
            .filter(|&k| above[k] != above[(k + 1) % 4])
            .map(|k| (edges[k], above[k]))
            .collect();
        let mean = corners.iter().map(|&c| h[c]).sum::<f32>() / 4.0;
        for (k, &(edge, down)) in cross.iter().enumerate() {
            if !down {
                continue;
            }
            let c = cross.len();
            // In a saddle the middle decides which corners belong together.
            let to = if mean >= level { k + 1 } else { k + c - 1 };
            next.insert(edge, cross[to % c].0);
            ends.insert(cross[to % c].0, ());
        }
    }
    let point = |edge: u32| -> P {
        let i = edge as usize / 2;
        let j = if edge.is_multiple_of(2) { i + 1 } else { i + n };
        let t = ((level - h[i]) / (h[j] - h[i])).clamp(0.0, 1.0);
        let p = [(i % n) as f32, (i / n) as f32];
        if edge.is_multiple_of(2) {
            [(p[0] + t) * UNIT, p[1] * UNIT]
        } else {
            [p[0] * UNIT, (p[1] + t) * UNIT]
        }
    };
    let mut out = Vec::new();
    let mut open: Vec<u32> = next
        .keys()
        .copied()
        .filter(|k| !ends.contains_key(k))
        .collect();
    open.sort_unstable();
    let mut starts: Vec<u32> = next.keys().copied().collect();
    starts.sort_unstable();
    for (closed, list) in [(false, open), (true, starts)] {
        for s in list {
            let mut line = Vec::new();
            let mut at = s;
            if !next.contains_key(&s) {
                continue;
            }
            line.push(point(at));
            while let Some(to) = next.remove(&at) {
                line.push(point(to));
                at = to;
            }
            let length: f32 = line
                .windows(2)
                .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
                .sum();
            if !closed || length >= SHORTEST_RING {
                out.push(line);
            }
        }
    }
    out
}

/// Douglas, Peucker 1973, without recursion. Ends stay where they are.
fn simplify(line: &[P]) -> Vec<P> {
    let mut keep = vec![false; line.len()];
    let last = line.len() - 1;
    (keep[0], keep[last]) = (true, true);
    let mut stack = vec![(0, last)];
    if line[0] == line[last] {
        // A ring has no direction from its first to its last point.
        keep[last / 2] = true;
        stack = vec![(0, last / 2), (last / 2, last)];
    }
    while let Some((a, b)) = stack.pop() {
        let (p, q) = (line[a], line[b]);
        let d = [q[0] - p[0], q[1] - p[1]];
        let len = d[0].hypot(d[1]).max(1e-6);
        let far = (a + 1..b)
            .map(|i| {
                let e = [line[i][0] - p[0], line[i][1] - p[1]];
                ((e[0] * d[1] - e[1] * d[0]).abs() / len, i)
            })
            .max_by(|x, y| x.0.total_cmp(&y.0));
        if let Some((e, i)) = far
            && e > TOLERANCE
        {
            keep[i] = true;
            stack.extend([(a, i), (i, b)]);
        }
    }
    line.iter()
        .zip(keep)
        .filter(|(_, k)| *k)
        .map(|(p, _)| *p)
        .collect()
}

/// Contours of tile `id` from the blob of terrain tile `source`, which is the
/// same tile or one of its ancestors.
pub fn prepare_contours(id: TileId, source: u8, blob: &[u8]) -> geoformat::Result<Prepared> {
    Ok(build(id, source, &HeightTile::decode(blob)?))
}

pub fn build(id: TileId, source: u8, tile: &HeightTile) -> Prepared {
    let mut out = Prepared::default();
    let deeper = id.z.saturating_sub(source);
    let mut g = tile.heights().to_vec();
    if deeper > 5 || !fill_gaps(&mut g, SAMPLES) {
        return out;
    }
    for _ in 0..passes(id.z) {
        smooth(&mut g, SAMPLES);
    }
    let cells = CELLS >> deeper;
    let mask = (1u32 << deeper) - 1;
    let (col, row) = (
        (id.x & mask) as usize * cells,
        (id.y & mask) as usize * cells,
    );
    let h = resample(&g, col, row, cells);
    let known: Vec<bool> = (0..GRID * GRID)
        .map(|i| {
            let part = |k: usize| (k * cells + cells / 2) / GRID;
            let (c, r) = (col + part(i % GRID), row + part(i / GRID));
            (0..2).all(|dy| {
                (0..2).all(|dx| tile.at((c + dx).min(CELLS), (r + dy).min(CELLS)).is_some())
            })
        })
        .collect();

    let step = step(id.z);
    // Cells by level, so that a tile of high mountains is walked only once.
    let mut levels: std::collections::BTreeMap<i32, Vec<u32>> = Default::default();
    for y in 0..GRID {
        for x in 0..GRID {
            let i = y * (GRID + 1) + x;
            let c = [i, i + 1, i + GRID + 1, i + GRID + 2].map(|i| h[i]);
            let lo = c.iter().copied().fold(f32::MAX, f32::min);
            let hi = c.iter().copied().fold(f32::MIN, f32::max);
            let first = (lo / step as f32).floor() as i32 + 1;
            for k in first..=(hi / step as f32).floor() as i32 {
                levels.entry(k).or_default().push((y * GRID + x) as u32);
            }
        }
    }
    let mut minor = Vec::new();
    for (k, cells) in levels {
        let major = k % 5 == 0;
        let height = k * step;
        for line in march(&h, &known, &cells, height as f32) {
            let line: Vec<[i16; 2]> = simplify(&line)
                .iter()
                .map(|p| p.map(|v| v.round() as i16))
                .collect();
            let list = if major { &mut out.lines } else { &mut minor };
            for w in line.windows(2).filter(|w| w[0] != w[1]) {
                list.push(LineInstance {
                    a: w[0],
                    b: w[1],
                    row: if major {
                        style::CONTOUR_MAJOR
                    } else {
                        style::CONTOUR
                    },
                    flags: 0,
                    start: 0.0,
                });
            }
            if major && line.len() > 1 {
                out.labels.push(LabelSource {
                    class: style::CONTOUR_CLASS.0,
                    points: line,
                    line: true,
                    names: [
                        height.to_string(),
                        String::new(),
                        String::new(),
                        String::new(),
                    ],
                    ..LabelSource::default()
                });
            }
        }
    }
    // Heavier lines are drawn last, above the others.
    sort_lines(&mut minor, 0, &mut out.line_spans);
    sort_lines(&mut out.lines, minor.len() as u32, &mut out.line_spans);
    minor.append(&mut out.lines);
    out.lines = minor;
    if !out.lines.is_empty() {
        out.line_ranges.push(Range {
            key: 0,
            start: 0,
            count: out.lines.len() as u32,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: TileId = TileId {
        z: 11,
        x: 1461,
        y: 750,
    };

    /// A field over the whole plane, cut into tiles that share their edges.
    fn tile(id: TileId, f: impl Fn(f64, f64) -> f64) -> HeightTile {
        let h = (0..SAMPLES * SAMPLES).map(|i| {
            let x = f64::from(id.x % 64) * 256.0 + (i % SAMPLES) as f64;
            let y = f64::from(id.y % 64) * 256.0 + (i / SAMPLES) as f64;
            f(x, y) as f32
        });
        HeightTile::new(h.collect()).unwrap()
    }

    fn rough(x: f64, y: f64) -> f64 {
        let noise = ((x * 12.9898 + y * 78.233).sin() * 43758.5453).fract();
        1500.0 + 700.0 * (x / 47.0).sin() * (y / 61.0).cos() + noise * 6.0
    }

    /// Ends of lines on one side of a tile: position along the side and row.
    fn ends(p: &Prepared, axis: usize, side: i16) -> Vec<(i16, u16)> {
        let mut v: Vec<_> = p
            .lines
            .iter()
            .flat_map(|l| [(l.a, l.row), (l.b, l.row)])
            .filter(|(q, _)| q[axis] == side)
            .map(|(q, row)| (q[1 - axis], row))
            .collect();
        v.sort_unstable();
        v
    }

    #[test]
    fn lines_meet_at_the_borders_of_tiles() {
        // Neighbours of the terrain, and parts of one terrain tile.
        for zoom in [11u8, 12, 14] {
            let d = zoom - 11;
            let last = (1u32 << d) - 1;
            let deep = |t: TileId, x: u32, y: u32| TileId {
                z: zoom,
                x: (t.x << d) + x,
                y: (t.y << d) + y,
            };
            let east = TileId { x: ID.x + 1, ..ID };
            let south = TileId { y: ID.y + 1, ..ID };
            let make = |t: TileId, id| build(id, 11, &tile(t, rough));
            let a = make(ID, deep(ID, last, last));
            let b = make(east, deep(east, 0, last));
            let c = make(south, deep(south, last, 0));
            assert!(a.lines.len() > 50, "z{zoom} {}", a.lines.len());
            assert!(!ends(&a, 0, 4096).is_empty() && !ends(&a, 1, 4096).is_empty());
            assert_eq!(ends(&a, 0, 4096), ends(&b, 0, 0), "z{zoom} east");
            assert_eq!(ends(&a, 1, 4096), ends(&c, 1, 0), "z{zoom} south");
            if d > 0 {
                let e = make(ID, deep(ID, last - 1, last));
                assert_eq!(ends(&e, 0, 4096), ends(&a, 0, 0), "z{zoom} inside");
            }
        }
    }

    #[test]
    fn a_cone_has_rings_at_the_right_heights() {
        let (cx, cy) = (53.0 * 256.0 + 128.0, 46.0 * 256.0 + 128.0);
        let t = tile(ID, |x, y| 2000.0 - (x - cx).hypot(y - cy) * 10.0);
        let p = build(ID, 11, &t);
        // 1900, 1800 … every 100 m is 10 samples, 160 units.
        for l in &p.lines {
            let r = f32::from(l.a[0] - 2048).hypot(f32::from(l.a[1] - 2048)) / 160.0;
            assert!((r - r.round()).abs() < 0.03, "{r}");
            // 1500 and 1000 are the heavier ones.
            let major = (20 - r.round() as i32) % 5 == 0;
            assert_eq!(l.row == style::CONTOUR_MAJOR, major);
        }
        let names: Vec<_> = p.labels.iter().map(|l| l.names[0].as_str()).collect();
        assert!(
            names.contains(&"1500") && names.contains(&"1000"),
            "{names:?}"
        );
        assert!(p.labels.iter().all(|l| l.line));
    }

    #[test]
    fn flat_noisy_ground_stays_calm() {
        // Steppe with ±3 m of noise, right at a contour level.
        let noise = |x: f64, y: f64| ((x * 12.9898 + y * 78.233).sin() * 43758.5453).fract();
        let t = tile(ID, |x, y| {
            400.0 + (x - 53.0 * 256.0) * 0.12 + 3.0 * noise(x, y)
        });
        let id = TileId {
            z: 14,
            x: ID.x * 8 + 3,
            y: ID.y * 8 + 3,
        };
        let p = build(id, 11, &t);
        // Not more than a few lines across the tile: 4 m of slope, 10 m apart.
        let length: f32 = p
            .lines
            .iter()
            .map(|l| f32::from(l.b[0] - l.a[0]).hypot(f32::from(l.b[1] - l.a[1])))
            .sum();
        assert!(length < 3.0 * 4096.0, "{length}");
    }

    #[test]
    fn gaps_and_odd_input() {
        let t = tile(ID, |x, _| {
            if x > 53.0 * 256.0 + 100.0 {
                f64::NAN
            } else {
                x * 9.0
            }
        });
        let p = build(ID, 11, &t);
        assert!(!p.lines.is_empty());
        assert!(p.lines.iter().all(|l| l.a[0].max(l.b[0]) <= 1650));
        assert!(build(ID, 11, &tile(ID, |_, _| f64::NAN)).lines.is_empty());
        // Exactly on a level everywhere: nothing to draw, nothing to divide by.
        assert!(build(ID, 11, &tile(ID, |_, _| 500.0)).lines.is_empty());
        assert!(prepare_contours(ID, 11, &[1, 2, 3]).is_err());
    }
}
