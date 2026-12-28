//! Numbers to colors, and colors to WebP.

use super::layers::{Legend, color};
use anyhow::{Context, Result, bail, ensure};

#[derive(Clone, Debug, PartialEq)]
pub enum Paint {
    /// Brightness from black to white; three bands are red, green and blue.
    Photo { black: f32, white: f32, gamma: f32 },
    /// Colors of the legend, in between and for classes.
    Legend,
}

/// Steps of a ramp: finer than the 256 of a color.
const STEPS: usize = 4096;

/// Ready to be used by many threads.
pub enum Palette {
    Photo {
        black: f32,
        white: f32,
        gamma: f32,
    },
    Ramp {
        low: f32,
        high: f32,
        table: Vec<[u8; 4]>,
    },
    Classes(Vec<[u8; 4]>),
}

impl Palette {
    pub fn new(paint: &Paint, legend: Option<&Legend>) -> Result<Self> {
        match (paint, legend) {
            (
                &Paint::Photo {
                    black,
                    white,
                    gamma,
                },
                _,
            ) => {
                ensure!(white > black && gamma > 0.0, "the brightness of a picture");
                Ok(Self::Photo {
                    black,
                    white,
                    gamma,
                })
            }
            (Paint::Legend, Some(Legend::Ramp { stops, .. })) => {
                let stops: Vec<(f64, [u8; 4])> = stops
                    .iter()
                    .map(|(v, c)| Ok((*v, color(c)?)))
                    .collect::<Result<_>>()?;
                let (Some(first), Some(last)) = (stops.first(), stops.last()) else {
                    bail!("a legend without stops");
                };
                let (low, high) = (first.0, last.0);
                ensure!(low < high, "the stops of the legend");
                let at = |i: usize| {
                    let v = low + (high - low) * i as f64 / (STEPS - 1) as f64;
                    let n = stops
                        .partition_point(|s| s.0 <= v)
                        .clamp(1, stops.len() - 1);
                    let (a, b) = (&stops[n - 1], &stops[n]);
                    let t = ((v - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
                    std::array::from_fn(|k| {
                        (f64::from(a.1[k]) * (1.0 - t) + f64::from(b.1[k]) * t).round() as u8
                    })
                };
                Ok(Self::Ramp {
                    low: low as f32,
                    high: high as f32,
                    table: (0..STEPS).map(at).collect(),
                })
            }
            (Paint::Legend, Some(Legend::Classes { items })) => {
                let last = items.iter().map(|i| i.code).max().unwrap_or(0);
                let mut table = vec![[0; 4]; usize::from(last) + 1];
                for i in items {
                    table[usize::from(i.code)] = color(&i.color)?;
                }
                Ok(Self::Classes(table))
            }
            (Paint::Legend, None) => bail!("colors of a legend that is not there"),
        }
    }

    /// Of the bands of a sample; nothing known is clear.
    fn one(&self, v: &[f32]) -> [u8; 4] {
        if v.iter().any(|v| v.is_nan()) {
            return [0; 4];
        }
        match self {
            Self::Photo {
                black,
                white,
                gamma,
            } => {
                let tone = |v: f32| {
                    let t = ((v - black) / (white - black)).clamp(0.0, 1.0);
                    (t.powf(1.0 / gamma) * 255.0).round() as u8
                };
                match v {
                    [r, g, b, ..] => [tone(*r), tone(*g), tone(*b), 255],
                    _ => [tone(v[0]), tone(v[0]), tone(v[0]), 255],
                }
            }
            Self::Ramp { low, high, table } => {
                let t = ((v[0] - low) / (high - low)).clamp(0.0, 1.0);
                table[(t * (STEPS - 1) as f32).round() as usize]
            }
            // A class without a line in the legend stays clear.
            Self::Classes(table) => table.get(v[0] as usize).copied().unwrap_or([0; 4]),
        }
    }

    /// Classes have hard edges, which only the exact kind of WebP keeps.
    fn exact(&self) -> bool {
        matches!(self, Self::Classes(_))
    }

    /// A picture of `side`² samples; `None`: there is nothing to see.
    pub fn picture(&self, v: &[f32], bands: usize, side: usize) -> Result<Option<Vec<u8>>> {
        let all: Vec<[u8; 4]> = v.chunks_exact(bands).map(|v| self.one(v)).collect();
        ensure!(all.len() == side * side, "the size of a picture");
        if all.iter().all(|c| c[3] == 0) {
            return Ok(None);
        }
        let whole = all.iter().all(|c| c[3] == 255);
        let mut config = webp::WebPConfig::new()
            .ok()
            .context("the WebP library has another version")?;
        config.method = 4;
        config.lossless = self.exact().into();
        config.quality = if self.exact() { 60.0 } else { 84.0 };
        config.alpha_quality = 90;
        let side = side as u32;
        let packed = if whole {
            let raw: Vec<u8> = all.iter().flat_map(|c| [c[0], c[1], c[2]]).collect();
            webp::Encoder::from_rgb(&raw, side, side).encode_advanced(&config)
        } else {
            webp::Encoder::from_rgba(all.as_flattened(), side, side).encode_advanced(&config)
        };
        match packed {
            Ok(p) => Ok(Some(p.to_vec())),
            Err(e) => bail!("a picture could not be packed: {e:?}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::layers::{Item, Text};

    #[test]
    fn colors_of_a_legend() {
        let ramp = Legend::Ramp {
            unit: "K".into(),
            stops: vec![(0.0, "#000000".into()), (100.0, "#ff000080".into())],
        };
        let p = Palette::new(&Paint::Legend, Some(&ramp)).unwrap();
        assert_eq!(p.one(&[-5.0]), [0, 0, 0, 255]);
        assert_eq!(p.one(&[200.0]), [255, 0, 0, 128]);
        assert_eq!(p.one(&[50.0])[0], 128);
        assert_eq!(p.one(&[f32::NAN]), [0; 4]);
        let classes = Legend::Classes {
            items: vec![Item {
                color: "#102030".into(),
                names: Text::new("а", "б", "c"),
                code: 3,
            }],
        };
        let p = Palette::new(&Paint::Legend, Some(&classes)).unwrap();
        assert_eq!(p.one(&[3.0]), [16, 32, 48, 255]);
        assert_eq!((p.one(&[2.0]), p.one(&[900.0])), ([0; 4], [0; 4]));
        assert!(Palette::new(&Paint::Legend, None).is_err());
    }

    #[test]
    fn pictures_open_again() {
        let photo = Paint::Photo {
            black: 0.0,
            white: 255.0,
            gamma: 1.0,
        };
        let p = Palette::new(&photo, None).unwrap();
        let mut v: Vec<f32> = (0..256 * 256).map(|i| (i % 256) as f32).collect();
        let whole = p.picture(&v, 1, 256).unwrap().unwrap();
        assert_eq!(tilepack::TileType::of(&whole), tilepack::TileType::Webp);
        let back = webp::Decoder::new(&whole).decode().unwrap();
        assert!(!back.is_alpha() && (back.width(), back.height()) == (256, 256));
        assert!(back[3 * 100].abs_diff(100) < 6);
        v[..256 * 128].fill(f32::NAN);
        let half = p.picture(&v, 1, 256).unwrap().unwrap();
        let back = webp::Decoder::new(&half).decode().unwrap();
        assert!(back.is_alpha() && back[3] == 0 && back[256 * 255 * 4 + 3] == 255);
        assert_eq!(p.picture(&vec![f32::NAN; 65536], 1, 256).unwrap(), None);
    }
}
