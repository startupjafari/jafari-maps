//! What the ground of a rectangle is like, cell by cell: heights and what lies
//! on it. A page counts visibility, volumes, slopes and ways across country
//! from it without asking for every point.

use super::geo::{DatasetParam, candidates, corrupted, point};
use super::world::whole;
use crate::App;
use crate::data::Dataset;
use crate::error::{ApiError, ApiResult, Body};
use crate::terrain::{Ground, Sampler};
use axum::Json;
use axum::extract::{Query, State};
use geocore::mercator::WorldPoint;
use geocore::{Class, Coord, Layer, TileId, geodesy};
use geoformat::tile::{EXTENT, Tile, TileFeature, TileGeom, keys};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

/// Cells of one answer: a square of 512.
const MOST: usize = 512 * 512;
/// Of one side.
const SIDE: usize = 1024;
/// Metres; the farthest corner of a view of 50 km to every side.
const WIDEST: f64 = 110_000.0;
/// Tiles that are read for what lies on the ground.
const TILES: u64 = 90;
/// Rivers of less than this zoom are only the largest ones.
const COARSEST: u8 = 9;

pub const WATER: u8 = 1;
pub const ROAD: u8 = 2;
pub const RAIL: u8 = 4;
pub const BUILT: u8 = 8;
pub const FOREST: u8 = 16;
pub const WET: u8 = 32;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// West, south, east, north; not over the 180th meridian.
    bbox: [f64; 4],
    columns: usize,
    rows: usize,
    /// Also what lies on the ground.
    #[serde(default)]
    cover: bool,
}

/// Cells in rows from the north, evenly in degrees.
#[derive(Clone, Copy)]
struct Grid {
    bbox: [f64; 4],
    columns: usize,
    rows: usize,
}

impl Grid {
    fn check(&self) -> ApiResult<()> {
        let [w, s, e, n] = self.bbox;
        point(Some(s), Some(w))?;
        point(Some(n), Some(e))?;
        // Written so that NaN fails too.
        let sound = w < e && s < n && s > -85.0 && n < 85.0;
        if !sound {
            return Err(ApiError::bad_request("bbox is [west, south, east, north]"));
        }
        if !(2..=SIDE).contains(&self.columns)
            || !(2..=SIDE).contains(&self.rows)
            || self.columns * self.rows > MOST
        {
            return Err(ApiError::bad_request(
                "columns and rows are 2 to 1024, together at most 262144 cells",
            ));
        }
        let c = Coord::from_degrees;
        let low = if s.abs() < n.abs() { s } else { n };
        if geodesy::distance(c(w, low), c(e, low)) > WIDEST
            || geodesy::distance(c(w, s), c(w, n)) > WIDEST
        {
            return Err(ApiError::bad_request("a side is longer than 110 km"));
        }
        Ok(())
    }

    fn middle(&self, column: usize, row: usize) -> [f64; 2] {
        let [w, s, e, n] = self.bbox;
        [
            w + (e - w) * (column as f64 + 0.5) / self.columns as f64,
            n - (n - s) * (row as f64 + 0.5) / self.rows as f64,
        ]
    }

    /// In cells; the middle of the first one is at 0.5.
    fn place(&self, c: Coord) -> [f64; 2] {
        let [w, s, e, n] = self.bbox;
        [
            (c.lon_deg() - w) / (e - w) * self.columns as f64,
            (n - c.lat_deg()) / (n - s) * self.rows as f64,
        ]
    }
}

struct Cover {
    grid: Grid,
    kinds: Vec<u8>,
}

impl Cover {
    fn line(&mut self, line: &[[f64; 2]], kind: u8) {
        for w in line.windows(2) {
            let ([ax, ay], [bx, by]) = (w[0], w[1]);
            // Twice in a cell: no gap to slip through on the way across.
            let n = ((bx - ax).abs().max((by - ay).abs()) * 2.0).ceil().min(1e5) as usize;
            for i in 0..=n {
                let t = i as f64 / n.max(1) as f64;
                let (x, y) = (ax + (bx - ax) * t, ay + (by - ay) * t);
                if x >= 0.0 && y >= 0.0 {
                    let (x, y) = (x as usize, y as usize);
                    if x < self.grid.columns && y < self.grid.rows {
                        self.kinds[y * self.grid.columns + x] |= kind;
                    }
                }
            }
        }
    }

    /// Cells whose middle is inside; holes are rings like the others.
    fn area(&mut self, rings: &[Vec<[f64; 2]>], kind: u8) {
        let ends = |f: fn(f64, f64) -> f64, from: f64| {
            rings.iter().flatten().fold(from, |a, p| f(a, p[1]))
        };
        let from = ends(f64::min, f64::MAX).max(0.0) as usize;
        let to = ends(f64::max, 0.0).ceil().max(0.0) as usize;
        let mut cuts: Vec<f64> = Vec::new();
        for row in from..to.min(self.grid.rows) {
            let y = row as f64 + 0.5;
            cuts.clear();
            for ring in rings {
                for (i, a) in ring.iter().enumerate() {
                    let b = ring[(i + 1) % ring.len()];
                    if (a[1] > y) != (b[1] > y) {
                        cuts.push(a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
                    }
                }
            }
            cuts.sort_by(f64::total_cmp);
            for pair in cuts.as_chunks::<2>().0 {
                let edge = |x: f64| (x - 0.5).ceil().clamp(0.0, self.grid.columns as f64) as usize;
                for x in edge(pair[0])..edge(pair[1]) {
                    self.kinds[row * self.grid.columns + x] |= kind;
                }
            }
        }
    }

    fn draw(&mut self, id: TileId, layer: Layer, f: &TileFeature) {
        let kind = match (layer, f.class) {
            // What is under the ground is not in the way of anything on it.
            _ if f.int(keys::TUNNEL).unwrap_or(0) != 0 => return,
            (Layer::Water, Class::POOL) | (_, Class::FERRY | Class::SUBWAY | Class::AERIALWAY) => {
                return;
            }
            (Layer::Water | Layer::Waterway, _) => WATER,
            (Layer::Road, _) => ROAD,
            (Layer::Rail, _) => RAIL,
            (Layer::Building, _) => BUILT,
            (_, Class::FOREST) => FOREST,
            (_, Class::WETLAND) => WET,
            _ => return,
        };
        let (left, top, side) = id.origin();
        let world = (1u64 << 32) as f64;
        let part = |p: &Vec<[i32; 2]>| -> Vec<[f64; 2]> {
            let at = |v: i32, from: u64| {
                (from as f64 + f64::from(v) / f64::from(EXTENT) * side as f64)
                    .clamp(0.0, world - 1.0)
            };
            p.iter()
                .map(|[x, y]| {
                    let p = WorldPoint {
                        x: at(*x, left) as u32,
                        y: at(*y, top) as u32,
                    };
                    self.grid.place(p.to_coord())
                })
                .collect()
        };
        let parts: Vec<_> = f.parts.iter().map(part).collect();
        match f.geom {
            TileGeom::Polygon => self.area(&parts, kind),
            TileGeom::Line => parts.iter().for_each(|p| self.line(p, kind)),
            TileGeom::Point => (),
        }
    }
}

/// Tiles over the grid: the deepest zoom that is not too many of them.
fn tiles(bbox: [f64; 4], deepest: u8) -> Option<(u8, Vec<TileId>)> {
    let [w, s, e, n] = bbox;
    let at =
        |lon, lat, z| TileId::containing(WorldPoint::from_coord(Coord::from_degrees(lon, lat)), z);
    (COARSEST..=deepest).rev().find_map(|z| {
        let (a, b) = (at(w, n, z), at(e, s, z));
        let many = u64::from(b.x - a.x + 1) * u64::from(b.y - a.y + 1);
        (many <= TILES).then(|| {
            let all =
                (a.y..=b.y).flat_map(|y| (a.x..=b.x).filter_map(move |x| TileId::new(z, x, y)));
            (z, all.collect())
        })
    })
}

fn cover(grid: Grid, list: &[Arc<Dataset>]) -> ApiResult<Option<(u8, Vec<u8>)>> {
    let drawn: Vec<_> = list
        .iter()
        .filter_map(|d| Some((d, d.tiles.as_ref()?)))
        .collect();
    let deepest = drawn.iter().map(|(d, _)| d.manifest.max_zoom).min();
    let Some((zoom, ids)) = deepest.and_then(|z| tiles(grid.bbox, z)) else {
        return Ok(None);
    };
    let mut all = Cover {
        grid,
        kinds: vec![0; grid.columns * grid.rows],
    };
    for (d, set) in drawn {
        for id in &ids {
            let bad = |e| corrupted(d, "tiles.jgf", e);
            let Some(blob) = set.get(*id).map_err(bad)? else {
                continue;
            };
            let tile = Tile::from_blob(&blob).map_err(bad)?;
            for l in &tile.layers {
                l.features.iter().for_each(|f| all.draw(*id, l.layer, f));
            }
        }
    }
    Ok(Some((zoom, all.kinds)))
}

pub async fn ground(
    State(app): State<Arc<App>>,
    Query(q): Query<DatasetParam>,
    Body(r): Body<Request>,
) -> ApiResult<Json<Value>> {
    let grid = Grid {
        bbox: r.bbox,
        columns: r.columns,
        rows: r.rows,
    };
    grid.check()?;
    let some: Vec<[f64; 2]> = (0..81)
        .map(|i| {
            let part = |k: usize, of: usize| (k * (of - 1) + 4) / 8;
            grid.middle(part(i % 9, grid.columns), part(i / 9, grid.rows))
        })
        .collect();
    let (high, flat) = match whole(&app, q.dataset.as_deref())? {
        Some(w) => {
            let mut lands: Vec<Arc<Dataset>> = Vec::new();
            for p in &some {
                for d in w.at(Coord::from_degrees(p[0], p[1])) {
                    if !lands.iter().any(|l| Arc::ptr_eq(l, &d)) {
                        lands.push(d);
                    }
                }
            }
            (w.grounds(&some), lands)
        }
        None => {
            let id = q.dataset.as_deref();
            let has: fn(&Dataset) -> bool = |d| d.terrain.is_some() && d.on_earth();
            let mut high = candidates(&app, id, None, has, "no_terrain_data")?.0;
            let [w, s, e, n] = r.bbox;
            let over = |d: &Arc<Dataset>| {
                let (a, b) = (d.bbox.min, d.bbox.max);
                w <= b.lon_deg() && e >= a.lon_deg() && s <= b.lat_deg() && n >= a.lat_deg()
            };
            high.retain(over);
            let flat = high.iter().filter(|d| d.tiles.is_some()).cloned().collect();
            (high, flat)
        }
    };
    let shared = app.clone();
    app.route_pool
        .run(move || {
            let mut from: Vec<_> = high
                .iter()
                .filter_map(|d| Some((d, d.terrain.as_ref()?)))
                .map(|(d, t)| (d, t, Sampler::new(t, &shared.heights), 0usize))
                .collect();
            let mut heights: Vec<Option<i32>> = Vec::with_capacity(grid.columns * grid.rows);
            for row in 0..grid.rows {
                for column in 0..grid.columns {
                    let p = grid.middle(column, row);
                    let mut found = None;
                    // The most specific dataset first, the others fill the gaps.
                    for (d, _, sampler, used) in &mut from {
                        let h = Ground::height(sampler, p);
                        if let Some(h) = h.map_err(|e| corrupted(d, "terrain.jgf", e))? {
                            *used += 1;
                            found = Some((h * 10.0).round() as i32);
                            break;
                        }
                    }
                    heights.push(found);
                }
            }
            let known = from.iter().any(|f| f.3 > 0);
            // The coarsest of those that told something: no better is promised.
            let zoom = from
                .iter()
                .filter(|f| f.3 > 0)
                .map(|f| f.1.info.max_zoom)
                .min();
            let lies = if r.cover { cover(grid, &flat)? } else { None };
            // One letter for a cell, from "0" to "o".
            let letters = lies
                .as_ref()
                .map(|(_, k)| k.iter().map(|k| char::from(b'0' + k)).collect::<String>());
            Ok(Json(json!({
                "columns": grid.columns,
                "rows": grid.rows,
                "bbox": grid.bbox,
                "heights": if known { json!(heights) } else { Value::Null },
                "terrain_zoom": zoom,
                "cover": letters,
                "cover_zoom": lies.map(|l| l.0),
            })))
        })
        .await?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cover_of(columns: usize, rows: usize) -> Cover {
        let grid = Grid {
            bbox: [76.0, 43.0, 77.0, 44.0],
            columns,
            rows,
        };
        Cover {
            grid,
            kinds: vec![0; columns * rows],
        }
    }

    #[test]
    fn an_area_is_filled_without_its_hole() {
        let mut c = cover_of(10, 10);
        let square = |a: f64, b: f64| vec![[a, a], [b, a], [b, b], [a, b]];
        c.area(&[square(1.0, 9.0), square(3.0, 6.0)], WATER);
        let full = c.kinds.iter().filter(|k| **k == WATER).count();
        assert_eq!(full, 64 - 9);
        assert_eq!((c.kinds[11], c.kinds[44], c.kinds[0]), (WATER, 0, 0));
        // Far outside on every side.
        c.area(&[square(-50.0, 80.0)], ROAD);
        assert!(c.kinds.iter().all(|k| k & ROAD > 0));
    }

    #[test]
    fn a_line_has_no_gaps() {
        let mut c = cover_of(20, 20);
        c.line(&[[-5.0, 3.2], [25.0, 17.9]], RAIL);
        for x in 0..20 {
            assert!((0..20).any(|y| c.kinds[y * 20 + x] == RAIL), "{x}");
        }
    }

    #[test]
    fn a_window_is_checked() {
        let ok = |bbox, columns, rows| {
            let g = Grid {
                bbox,
                columns,
                rows,
            };
            g.check().is_ok()
        };
        let small = [76.8, 43.1, 77.0, 43.3];
        assert!(ok(small, 512, 512));
        assert!(!ok(small, 1, 512) && !ok(small, 1024, 1024) && !ok(small, 2000, 10));
        assert!(!ok([77.0, 43.1, 76.8, 43.3], 9, 9));
        assert!(!ok([f64::NAN, 43.1, 76.8, 43.3], 9, 9));
        assert!(!ok([70.0, 43.0, 77.0, 43.3], 9, 9));
    }

    #[test]
    fn a_wide_window_takes_coarser_tiles() {
        let (z, all) = tiles([76.8, 43.2, 76.9, 43.3], 14).unwrap();
        assert!(z >= 13 && all.len() as u64 <= TILES);
        let (z, all) = tiles([76.0, 43.0, 77.3, 44.0], 14).unwrap();
        assert!(z < 13 && all.len() as u64 <= TILES);
    }
}
