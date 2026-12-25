//! How the picture ends: softly, along the outline of a country.

use geocore::Polygon;
use std::ops::Range;

/// Outside of the outline the picture is gone after so many degrees.
pub const SOFT: f64 = 0.3;
/// Degrees between the points the distance is counted at.
const STEP: f64 = 0.02;

/// Distances to an outline from outside, degrees of latitude.
pub struct Edge {
    west: f64,
    north: f64,
    width: usize,
    away: Vec<f32>,
}

impl Edge {
    /// `None` without a point.
    pub fn new(outline: &[Polygon]) -> Option<Self> {
        let rings: Vec<Vec<[f64; 2]>> = outline
            .iter()
            .flat_map(|p| std::iter::once(&p.outer).chain(&p.holes))
            .map(|r| r.iter().map(|c| [c.lon_deg(), c.lat_deg()]).collect())
            .collect();
        let of = |i: usize| rings.iter().flatten().map(move |p| p[i]);
        let span = |i: usize| -> Option<Range<f64>> {
            Some(of(i).min_by(f64::total_cmp)?..of(i).max_by(f64::total_cmp)?)
        };
        let (lon, lat) = (span(0)?, span(1)?);
        // Degrees of longitude are shorter; beyond 85 degrees nothing is drawn.
        let wide = SOFT
            / lat
                .start
                .abs()
                .max(lat.end.abs())
                .min(85.0)
                .to_radians()
                .cos();
        let (west, north) = (lon.start - wide, lat.end + SOFT);
        let width = ((lon.end + wide - west) / STEP).ceil() as usize + 2;
        let height = ((north - lat.start + SOFT) / STEP).ceil() as usize + 2;
        let mut rows = vec![f32::MAX; width * height];
        for (y, row) in rows.chunks_exact_mut(width).enumerate() {
            let lat = north - y as f64 * STEP;
            let mut cuts: Vec<f64> = Vec::new();
            for r in &rings {
                for (a, b) in r.iter().zip(r.iter().cycle().skip(1)) {
                    if (a[1] <= lat) != (b[1] <= lat) {
                        cuts.push(a[0] + (lat - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
                    }
                }
            }
            cuts.sort_by(f64::total_cmp);
            for [from, to] in cuts.as_chunks::<2>().0 {
                let from = ((from - west) / STEP).ceil() as usize;
                let to = ((to - west) / STEP).floor() as usize;
                if from <= to {
                    row[from..=to].fill(0.0);
                }
            }
            let step = (STEP * lat.to_radians().cos()) as f32;
            for x in 1..width {
                row[x] = row[x].min(row[x - 1] + step);
            }
            for x in (1..width).rev() {
                row[x - 1] = row[x - 1].min(row[x] + step);
            }
        }
        let reach = (SOFT / STEP) as usize + 1;
        let mut away = vec![SOFT as f32; width * height];
        for (i, v) in away.iter_mut().enumerate() {
            let (x, y) = (i % width, i / width);
            for other in y.saturating_sub(reach)..(y + reach + 1).min(height) {
                let down = other.abs_diff(y) as f32 * STEP as f32;
                *v = v.min(rows[other * width + x].hypot(down));
            }
        }
        Some(Self {
            west,
            north,
            width,
            away,
        })
    }

    /// 0 inside, up to [`SOFT`].
    pub fn away(&self, lon: f64, lat: f64) -> f64 {
        let (x, y) = ((lon - self.west) / STEP, (self.north - lat) / STEP);
        let (w, h) = (self.width, self.away.len() / self.width);
        if x < 0.0 || y < 0.0 || x >= (w - 1) as f64 || y >= (h - 1) as f64 {
            return SOFT;
        }
        let (i, j) = (x as usize, y as usize);
        let (u, v) = (x.fract(), y.fract());
        let at = |i: usize, j: usize| f64::from(self.away[j * w + i]);
        let line = |j: usize| at(i, j) * (1.0 - u) + at(i + 1, j) * u;
        line(j) * (1.0 - v) + line(j + 1) * v
    }
}
