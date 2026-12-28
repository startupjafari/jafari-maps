//! What is under the pointer, answered from the tile itself.

use crate::camera::{View, World};
use crate::cover::{Piece, local_rect};
use crate::labels::Language;
use crate::prepare::segment_distance;
use crate::style::Row;
use geocore::{Class, FeatureId, Layer};
use geoformat::tile::{EXTENT, Tile, TileFeature, TileGeom, keys};

#[derive(Clone, Debug, PartialEq)]
pub struct Picked {
    pub id: FeatureId,
    pub class: Class,
    pub name: String,
    pub world: World,
}

pub fn name(f: &TileFeature, lang: Language) -> String {
    let key = ["", "name:kk", "name:ru", "name:en"][lang as usize];
    f.str(key)
        .or_else(|| f.str("name"))
        .unwrap_or("")
        .to_owned()
}

fn odd(parts: &[Vec<[i32; 2]>], p: [f64; 2]) -> bool {
    let mut odd = false;
    for r in parts {
        for i in 0..r.len() {
            let (a, b) = (r[i].map(f64::from), r[(i + 1) % r.len()].map(f64::from));
            if (a[1] > p[1]) != (b[1] > p[1])
                && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
            {
                odd = !odd;
            }
        }
    }
    odd
}

/// Largest share of the way from `p` to `q` that touches the polygon.
fn entry(parts: &[Vec<[i32; 2]>], p: [f64; 2], q: [f64; 2]) -> Option<f64> {
    let mut best = if odd(parts, q) { Some(1.0) } else { None };
    if best.is_none() {
        let d = [q[0] - p[0], q[1] - p[1]];
        for r in parts {
            for i in 0..r.len() {
                let (a, b) = (r[i].map(f64::from), r[(i + 1) % r.len()].map(f64::from));
                let e = [b[0] - a[0], b[1] - a[1]];
                let det = d[0] * e[1] - d[1] * e[0];
                if det == 0.0 {
                    continue;
                }
                let w = [a[0] - p[0], a[1] - p[1]];
                let t = (w[0] * e[1] - w[1] * e[0]) / det;
                let u = (w[0] * d[1] - w[1] * d[0]) / det;
                if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
                    best = Some(best.map_or(t, |b: f64| b.max(t)));
                }
            }
        }
        if best.is_none() && odd(parts, p) {
            best = Some(0.0);
        }
    }
    best
}

/// Features drawn at a screen point, topmost first. `tile` is the content of
/// `piece`, which must be the piece that shows the ground there.
#[expect(clippy::too_many_arguments)]
pub fn pick(
    view: &View,
    piece: &Piece,
    tile: &Tile,
    rows: &[Row],
    growth: f64,
    screen: [f64; 2],
    radius: f64,
    lang: Language,
) -> Vec<Picked> {
    let Some(ground) = view.unproject_local(screen) else {
        return Vec::new();
    };
    let (o, side) = local_rect(view, piece.place);
    let k = f64::from(EXTENT) / side;
    let unit = |l: [f64; 2]| [(l[0] - o[0]) * k, (l[1] - o[1]) * k];
    let p = unit(ground);
    let world = view.unproject_any(screen);
    let row = |c: Class| {
        crate::style::row_of(c)
            .and_then(|r| rows.get(usize::from(r)))
            .filter(|r| r.ink[3] > 0.05)
    };
    let mut out: Vec<(f64, &TileFeature)> = Vec::new();
    for l in &tile.layers {
        // Larger is nearer to the eye.
        let base = match l.layer {
            Layer::Building => 500.0,
            Layer::Road => 400.0,
            Layer::Rail => 390.0,
            Layer::Aeroway => 300.0,
            Layer::Waterway => 250.0,
            Layer::Water => 200.0,
            Layer::Land => 100.0,
            _ => continue,
        };
        for (n, f) in l.features.iter().enumerate() {
            let Some(row) = row(f.class) else { continue };
            let nth = n as f64 * 1e-6;
            match f.geom {
                TileGeom::Point => {}
                TileGeom::Line => {
                    let reach = (f64::from(row.size[0]) / 2.0 + radius) * k;
                    let near = f.parts.iter().any(|r| {
                        r.windows(2)
                            .any(|w| segment_distance(p, w[0], w[1]) <= reach)
                    });
                    if near {
                        out.push((base + nth, f));
                    }
                }
                TileGeom::Polygon if l.layer == Layer::Building && growth > 0.0 => {
                    let dm = f.int(keys::HEIGHT).unwrap_or(65).clamp(0, 30_000) as f64;
                    let h = dm / 10.0 / view.meters_per_pixel() * growth;
                    // The line of sight over the ground from the foot to the roof.
                    let top = view
                        .unproject_plane(screen, view.height(ground) + h)
                        .map_or(p, unit);
                    if let Some(t) = entry(&f.parts, p, top) {
                        out.push((base + t * dm * 1e-3 + nth, f));
                    }
                }
                TileGeom::Polygon => {
                    if odd(&f.parts, p) {
                        out.push((base + nth, f));
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    out.into_iter()
        .map(|(_, f)| Picked {
            id: f.id,
            class: f.class,
            name: name(f, lang),
            world,
        })
        .collect()
}
