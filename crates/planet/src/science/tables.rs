//! Tables of cells as maps.

use crate::read::{Grid, Raster};
use anyhow::{Context, Result, bail, ensure};
use geocore::Body;
use std::io::{BufRead, BufReader};
use std::path::Path;

/// 360 rows of 720 numbers from the south pole and 180° W, each ten times its
/// value, the high byte first: Lunar Prospector.
pub fn half_degrees(path: &Path) -> Result<Raster> {
    let d = std::fs::read(path)?;
    ensure!(d.len() == 720 * 360 * 2, "the size of the table");
    let v: Vec<f32> = d
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| f32::from(i16::from_be_bytes([b[0], b[1]])) / 10.0)
        .collect();
    let grid = Grid::Cylindrical {
        lon: -179.75,
        lat: -89.75,
        step: (0.5, 0.5),
    };
    Raster::from_memory(grid, 720, 360, &v)
}

/// Numbers of a line; words are an error.
fn numbers(line: &str, between: char) -> Result<Vec<f64>> {
    line.split(between)
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .map(str::parse)
        .collect::<Result<_, _>>()
        .with_context(|| format!("a row of the table: {line:.80}"))
}

/// Rows with the limits of a cell, two of latitude and two of longitude from
/// column `limits` on, and its number in column `value`.
pub fn cells(path: &Path, between: char, limits: usize, value: usize) -> Result<Raster> {
    // Quarters of a degree.
    const W: usize = 1440;
    const H: usize = 720;
    let mut out = vec![f32::NAN; W * H];
    let mut any = false;
    for line in BufReader::new(std::fs::File::open(path)?).lines() {
        let line = line?;
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let row = numbers(&line, between)?;
        let (Some(&[s, n, w, e]), Some(&v)) = (row.get(limits..limits + 4), row.get(value)) else {
            bail!("a short row: {line:.80}");
        };
        ensure!(
            -90.0 <= s && s < n && n <= 90.0 && -180.0 <= w && w < e && e <= 180.0,
            "a cell outside of the body: {line:.80}"
        );
        any = true;
        let at = |v: f64| (v * 4.0).round() as usize;
        for r in at(s + 90.0)..at(n + 90.0) {
            out[r * W + at(w + 180.0)..r * W + at(e + 180.0)].fill(v as f32);
        }
    }
    ensure!(any, "an empty table");
    let grid = Grid::Cylindrical {
        lon: -179.875,
        lat: -89.875,
        step: (0.25, 0.25),
    };
    Raster::from_memory(grid, W, H, &out)
}

/// Counts of epithermal neutrons in averages of LEND.
pub fn lend(paths: &[&Path]) -> Result<Raster> {
    const RECORD: usize = 310;
    // Where the latitude, the longitude, SETN_EXPOSURE and SETN_RATE begin.
    const FIELDS: [usize; 4] = [46, 50, 70, 74];
    let mut sum = vec![(0f64, 0f64); 720 * 360];
    for path in paths {
        let d = std::fs::read(path)?;
        ensure!(d.len() % RECORD == 0, "the size of the table");
        for rec in d.as_chunks::<RECORD>().0 {
            let [lat, lon, time, rate] = FIELDS.map(|at| {
                let b = [rec[at], rec[at + 1], rec[at + 2], rec[at + 3]];
                f64::from(f32::from_be_bytes(b))
            });
            // Cells that were never seen are filled with zeros.
            if !(time > 0.0 && rate > 0.0) {
                continue;
            }
            ensure!(
                lat.abs() < 90.0 && (0.0..360.0).contains(&lon) && (time * rate).is_finite(),
                "a cell outside of the body"
            );
            let i = ((lat + 90.0) * 2.0) as usize * 720 + (lon * 2.0) as usize;
            sum[i].0 += rate * time;
            sum[i].1 += time;
        }
    }
    let v: Vec<f32> = sum.iter().map(|(s, t)| (s / t) as f32).collect();
    let grid = Grid::Cylindrical {
        lon: 0.25,
        lat: -89.75,
        step: (0.5, 0.5),
    };
    Raster::from_memory(grid, 720, 360, &v)
}

/// Depth of stable ice in the polar table of Diviner: a triangle in each row,
/// its corners in kilometres from the middle of the Moon.
pub fn triangles(path: &Path, south: bool, body: &Body) -> Result<Raster> {
    const STEP: f64 = 240.0;
    const N: usize = 3900;
    const DEPTH: usize = 14;
    let grid = Grid::polar(south, N, N, STEP, body.radius);
    let mut out = vec![f32::NAN; N * N];
    let mut rows = BufReader::new(std::fs::File::open(path)?).lines();
    let head = rows.next().context("an empty table")??;
    ensure!(
        head.split(',').nth(DEPTH).map(str::trim) == Some("ice_depth"),
        "another table"
    );
    for line in rows {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let c = numbers(&line, ',')?;
        ensure!(c.len() > DEPTH, "a short row: {line:.80}");
        // Deeper than the model goes.
        if c[DEPTH] < 0.0 {
            continue;
        }
        let corner = |i: usize| {
            let (x, y, z) = (c[3 * i], c[3 * i + 1], c[3 * i + 2]);
            let lat = z.atan2(x.hypot(y)).to_degrees();
            grid.place(y.atan2(x).to_degrees(), lat)
        };
        if let (Some(p), Some(q), Some(r)) = (corner(0), corner(1), corner(2)) {
            inside([p, q, r], N, |i| out[i] = c[DEPTH] as f32);
        }
    }
    Raster::from_memory(grid, N, N, &out)
}

/// Samples in a triangle, with its edges, so that neighbours leave no gaps.
fn inside(t: [(f64, f64); 3], n: usize, mut paint: impl FnMut(usize)) {
    let span = |v: [f64; 3]| {
        let low = v.iter().copied().fold(f64::INFINITY, f64::min);
        let high = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        (
            low.ceil().max(0.0) as i64,
            high.floor().min(n as f64 - 1.0) as i64,
        )
    };
    let (left, right) = span(t.map(|p| p.0));
    let (top, bottom) = span(t.map(|p| p.1));
    let side = |a: (f64, f64), b: (f64, f64), x: f64, y: f64| {
        (b.0 - a.0) * (y - a.1) - (b.1 - a.1) * (x - a.0)
    };
    for row in top..=bottom {
        for col in left..=right {
            let (x, y) = (col as f64, row as f64);
            let s = [(0, 1), (1, 2), (2, 0)].map(|(a, b)| side(t[a], t[b], x, y));
            if s.iter().all(|v| *v >= -1e-9) || s.iter().all(|v| *v <= 1e-9) {
                paint(row as usize * n + col as usize);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geocore::body::MOON;

    fn file(text: impl AsRef<[u8]>) -> tempfile::NamedTempFile {
        let f = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(f.path(), text).unwrap();
        f
    }

    fn at(r: &Raster, lon: f64, lat: f64) -> f32 {
        let mut v = [0.0];
        r.reader().nearest(lon, lat, &mut v).unwrap();
        v[0]
    }

    #[test]
    fn rows_of_prospector_go_up() {
        let mut d = vec![0u8; 720 * 360 * 2];
        d[..2].copy_from_slice(&1474i16.to_be_bytes());
        let r = half_degrees(file(&d).path()).unwrap();
        assert_eq!(at(&r, -179.8, -89.8), 147.4);
        assert_eq!(at(&r, -179.8, 89.8), 0.0);
        assert!(half_degrees(file(&d[2..]).path()).is_err());
    }

    #[test]
    fn cells_have_limits() {
        let f = file("#\n -90.00, -89.00, -180.00, 180.00, 0.5\n -89.00,-87.00,45.00,90.00,0.25\n");
        let r = cells(f.path(), ',', 0, 4).unwrap();
        assert_eq!((at(&r, 10.0, -89.5), at(&r, 46.0, -88.0)), (0.5, 0.25));
        assert!(at(&r, 44.0, -88.0).is_nan());
        let bad = [
            "",
            "1,2,3,4",
            "-90,-89,0,x,1",
            "-95,-89,0,10,1",
            "-90,-89,0,400,1",
        ];
        for bad in bad {
            assert!(cells(file(bad).path(), ',', 0, 4).is_err(), "{bad}");
        }
    }

    #[test]
    fn neutrons_are_weighted_by_time() {
        let rec = |lat: f32, lon: f32, time: f32, rate: f32| {
            let mut r = vec![0u8; 310];
            for (at, v) in [(46, lat), (50, lon), (70, time), (74, rate)] {
                r[at..at + 4].copy_from_slice(&v.to_be_bytes());
            }
            r
        };
        let (a, b) = (
            file([rec(-89.75, 0.25, 10.0, 8.0), rec(0.25, 359.75, 0.0, 0.0)].concat()),
            file(rec(-89.75, 0.25, 30.0, 9.0)),
        );
        let r = lend(&[a.path(), b.path()]).unwrap();
        assert_eq!(at(&r, 0.3, -89.7), 8.75);
        assert!(at(&r, -0.2, 0.2).is_nan());
        assert!(lend(&[file(&rec(0.0, 0.0, 1.0, 1.0)[1..]).path()]).is_err());
        assert!(lend(&[file(rec(100.0, 0.0, 1.0, 1.0)).path()]).is_err());
    }

    #[test]
    fn triangles_cover_the_ground() {
        let head = "a,".repeat(14) + " ice_depth\n";
        // Two triangles of a square round the point at 85° S, 0° E.
        let p = |lon: f64, lat: f64| {
            let (l, b) = (lon.to_radians(), lat.to_radians());
            format!("{},{},{}", b.cos() * l.cos(), b.cos() * l.sin(), b.sin())
        };
        let (a, b) = (p(-1.0, -85.1), p(1.0, -85.1));
        let (c, d) = (p(1.0, -84.9), p(-1.0, -84.9));
        let row = |x: &str, y: &str, z: &str, v: &str| format!("{x},{y},{z},0,0,0,100,200,{v}\n");
        let text = head + &row(&a, &b, &c, "0.5") + &row(&a, &c, &d, "-999.0");
        let r = triangles(file(&text).path(), true, &MOON).unwrap();
        assert_eq!(at(&r, 0.5, -85.05), 0.5);
        assert!(at(&r, -0.5, -84.95).is_nan() && at(&r, 30.0, -85.0).is_nan());
        assert!(triangles(file("x,y\n1,2\n").path(), true, &MOON).is_err());
        let bad = text.replace("200,0.5", "200,?");
        assert!(triangles(file(bad).path(), true, &MOON).is_err());
    }
}
