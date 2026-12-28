//! What labels of both kinds say about the map of an image.

use super::{Grid, Kind};
use anyhow::{Context, Result, bail, ensure};
use geocore::Body;

/// Bounds west, south, east, north, with the longitudes growing to the east.
pub(super) type Bounds = [f64; 4];

/// One turn of the sphere and its ground, as different programs name it.
#[derive(Debug, Default)]
pub(super) struct Map {
    pub name: String,
    /// Metres; may be missing.
    pub radii: Vec<f64>,
    pub west_positive: bool,
    pub bounds: Option<Bounds>,
    pub center: (Option<f64>, Option<f64>),
    /// Samples per degree and metres per sample.
    pub resolution: Option<f64>,
    pub scale: Option<f64>,
    /// Column and row, from 0, of the origin of the projection.
    pub origin: Option<(f64, f64)>,
    /// Metres of the corner of the first sample.
    pub corner: Option<(f64, f64)>,
}

/// The ground of these files has to be the sphere of the maps: neither an
/// ellipsoid nor another body.
pub(super) fn sphere(radii: &[f64], body: &Body) -> Result<f64> {
    for r in radii {
        ensure!(
            (r / body.radius - 1.0).abs() < 0.002,
            "the map is of a body of {r} m, not of {} m: {}",
            body.radius,
            body.id
        );
    }
    let first = radii.first().copied().unwrap_or(body.radius);
    ensure!(
        radii.iter().all(|r| (r / first - 1.0).abs() < 1e-5) || !body.sphere,
        "the map is of an ellipsoid"
    );
    Ok(first)
}

impl Map {
    pub(super) fn grid(&self, body: &Body, width: usize, height: usize) -> Result<Grid> {
        let radius = sphere(&self.radii, body)?;
        let name: String = self
            .name
            .chars()
            .filter(char::is_ascii_alphabetic)
            .map(|c| c.to_ascii_uppercase())
            .collect();
        let degree = radius.to_radians();
        let scale = self.scale.or_else(|| Some(degree / self.resolution?));
        let sign = if self.west_positive { -1.0 } else { 1.0 };
        match name.as_str() {
            "SIMPLECYLINDRICAL" | "EQUIRECTANGULAR" | "CYLINDRICAL" | "PLATECARREE" => {
                let per = self.resolution.or_else(|| Some(degree / self.scale?));
                let per = per.context("the label does not say the resolution")?;
                // Bounds are the safest: offsets are counted in several ways.
                if let Some([w, s, e, n]) = self.bounds {
                    let turn = if e > w { e - w } else { e - w + 360.0 };
                    let step = (turn / width as f64, (n - s) / height as f64);
                    // Rounded to degrees they may be off by more than a sample.
                    let off = |step: f64, n: usize| (step * per - 1.0).abs() * n as f64;
                    let fine = off(step.0, width).max(off(step.1, height));
                    let near =
                        (step.0 * per - 1.0).abs() < 0.01 && (step.1 * per - 1.0).abs() < 0.01;
                    if near && (fine < 0.5 || self.origin.is_none()) {
                        return Ok(Grid::Cylindrical {
                            lon: w + step.0 / 2.0,
                            lat: n - step.1 / 2.0,
                            step: (step.0, -step.1),
                        });
                    }
                }
                let (Some(lon), lat) = (self.center.0, self.center.1.unwrap_or(0.0)) else {
                    bail!("the label does not say where the map is");
                };
                let (x, y) = (self.origin)
                    .or_else(|| {
                        let (x, y) = self.corner?;
                        Some((-x * per / degree - 0.5, y * per / degree - 0.5))
                    })
                    .context("the label does not say where the map is")?;
                Ok(Grid::Cylindrical {
                    lon: sign * lon - x / per,
                    lat: lat + y / per,
                    step: (1.0 / per, -1.0 / per),
                })
            }
            "POLARSTEREOGRAPHIC" | "STEREOGRAPHIC" => {
                let scale = scale.context("the label does not say the scale")?;
                let lat = self.center.1.context("the label does not say the pole")?;
                ensure!((lat.abs() - 90.0).abs() < 1e-6, "a map around no pole");
                let at = match (self.origin, self.corner) {
                    (Some((x, y)), _) => (-x * scale, y * scale),
                    (_, Some((x, y))) => (x + scale / 2.0, y - scale / 2.0),
                    _ => bail!("the label does not say where the map is"),
                };
                Ok(Grid::Stereographic {
                    south: lat < 0.0,
                    lon: sign * self.center.0.unwrap_or(0.0),
                    at,
                    step: (scale, -scale),
                    radius,
                })
            }
            _ => bail!("a map in the projection {:?} is not read", self.name),
        }
    }
}

/// A number of a label: decimal, or bits as `16#FF7FFFFB#`.
pub(super) fn number(text: &str, kind: Option<Kind>) -> Option<f64> {
    let t = text.trim().trim_matches('"').trim();
    if let Some(hex) = t.strip_prefix("16#") {
        let bits = u64::from_str_radix(hex.trim_end_matches('#'), 16).ok()?;
        return Some(match kind {
            Some(Kind::F32) => f32::from_bits(bits as u32).into(),
            Some(Kind::F64) => f64::from_bits(bits),
            Some(Kind::I16) => (bits as u16 as i16).into(),
            Some(Kind::I32) => (bits as u32 as i32).into(),
            _ => bits as f64,
        });
    }
    t.parse().ok()
}

/// Metres of a length with its unit.
pub(super) fn metres(value: f64, unit: Option<&str>) -> f64 {
    let km = unit.is_some_and(|u| {
        let u = u.trim().to_ascii_lowercase();
        u.starts_with("km") || u.starts_with("kilomet")
    });
    if km { value * 1000.0 } else { value }
}
