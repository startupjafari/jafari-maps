//! Which cells of one degree a country needs.

use crate::shapefile::{Shape, ShapeError, Table, shapes, unzip};
use geocore::mercator::unproject;
use geocore::{Coord, TileId};
use std::collections::BTreeSet;

/// Kept around a country, degrees: shading and routes look over the border,
/// and the outline of Natural Earth is only good to about a kilometre.
pub const MARGIN: f64 = 0.2;

/// Rings of the country with the code `ADM0_A3` from the archive
/// `ne_10m_admin_0_countries.zip`.
pub fn outline(archive: &[u8], code: &str) -> Result<Vec<Vec<Coord>>, ShapeError> {
    let list = shapes(&unzip(archive, ".shp")?)?;
    let table = Table::parse(&unzip(archive, ".dbf")?)?;
    if list.len() != table.len() {
        return Err(ShapeError::Broken("shapes without rows"));
    }
    let mut out = Vec::new();
    for (row, shape) in list.into_iter().enumerate() {
        if let Shape::Rings(r) = shape
            && table.get(row, "adm0_a3").as_deref() == Some(code)
        {
            out.extend(r);
        }
    }
    if out.is_empty() {
        return Err(ShapeError::Missing(code.into()));
    }
    Ok(out)
}

/// West and south edges of the cells that come within `margin` degrees of the
/// area inside `rings`, ordered.
pub fn covering(rings: &[Vec<Coord>], margin: f64) -> Vec<(i32, i32)> {
    let mut out = BTreeSet::new();
    let mut put = |w: i32, s: i32| {
        if (-90..90).contains(&s) {
            out.insert(((w + 180).rem_euclid(360) - 180, s));
        }
    };
    let edges = || {
        rings.iter().flat_map(|r| {
            let ends = r.iter().cycle().skip(1);
            let deg = |c: &Coord| (c.lon_deg(), c.lat_deg());
            r.iter().zip(ends).map(move |(a, b)| (deg(a), deg(b)))
        })
    };
    let range =
        |a: f64, b: f64| (a.min(b) - margin).ceil() as i32 - 1..=(a.max(b) + margin).floor() as i32;
    let mut lats = (90, -90);
    for (a, b) in edges() {
        let lat = a.1.floor() as i32;
        lats = (lats.0.min(lat), lats.1.max(lat));
        for w in range(a.0, b.0) {
            for s in range(a.1, b.1) {
                if touches(a, b, (w, s), margin) {
                    put(w, s);
                }
            }
        }
    }
    // Cells without an edge nearby are inside as a whole or not at all.
    for s in lats.0..=lats.1 {
        let y = f64::from(s) + 0.5;
        let mut cuts: Vec<f64> = edges()
            .filter(|(a, b)| (a.1 > y) != (b.1 > y))
            .map(|(a, b)| a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0))
            .collect();
        cuts.sort_by(f64::total_cmp);
        for [from, to] in cuts.as_chunks::<2>().0 {
            // Centres between the two crossings.
            for w in (from - 0.5).ceil() as i32..=(to - 0.5).floor() as i32 {
                put(w, s);
            }
        }
    }
    out.into_iter().collect()
}

/// Boxes `[west, south, east, north]` that together cover a country, for
/// sources that are asked by area. `outlines` is the directory of
/// [`crate::fetch::plan_natural_earth`].
pub fn boxes_of(
    region: &crate::registry::Region,
    outlines: &std::path::Path,
) -> Result<Vec<[f64; 4]>, crate::fetch::FetchError> {
    use crate::fetch::FetchError;
    let code = region
        .country
        .ok_or_else(|| FetchError::NotACountry("Overture", region.id.into()))?;
    let archive = std::fs::read(outlines.join("ne_10m_admin_0_countries.zip"))?;
    let rings = outline(&archive, code)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let cell = |(w, s): (i32, i32)| [w, s, w + 1, s + 1].map(f64::from);
    // The outline is good to about a kilometre.
    Ok(covering(&rings, 0.02).into_iter().map(cell).collect())
}

/// Whether a segment meets the cell widened by `margin` (Liang, Barsky, 1984).
fn touches(a: (f64, f64), b: (f64, f64), cell: (i32, i32), margin: f64) -> bool {
    let (mut from, mut to) = (0.0f64, 1.0f64);
    for (p, q, edge) in [(a.0, b.0, cell.0), (a.1, b.1, cell.1)] {
        let (low, high) = (f64::from(edge) - margin, f64::from(edge) + 1.0 + margin);
        let d = q - p;
        if d == 0.0 {
            if p < low || p > high {
                return false;
            }
            continue;
        }
        let (t0, t1) = ((low - p) / d, (high - p) / d);
        from = from.max(t0.min(t1));
        to = to.min(t0.max(t1));
    }
    from <= to
}

/// Name of a Copernicus DEM file without the extension.
pub fn file_stem(west: i32, south: i32) -> String {
    let side = |v: i32, plus, minus| if v < 0 { minus } else { plus };
    format!(
        "Copernicus_DSM_COG_10_{}{:02}_00_{}{:03}_00_DEM",
        side(south, 'N', 'S'),
        south.abs(),
        side(west, 'E', 'W'),
        west.abs()
    )
}

/// `N46E007`, as many collections call a cell.
pub fn short(west: i32, south: i32) -> String {
    let side = |v: i32, plus, minus| if v < 0 { minus } else { plus };
    let (ns, ew) = (side(south, 'N', 'S'), side(west, 'E', 'W'));
    format!("{ns}{:02}{ew}{:03}", south.abs(), west.abs())
}

/// Cells of one degree that touch a tile or come within `margin` degrees of
/// it, by their west and south edges.
pub fn around(tile: TileId, margin: f64) -> Vec<(i32, i32)> {
    let n = f64::from(1u32 << tile.z);
    let (west, north) = unproject(f64::from(tile.x) / n, f64::from(tile.y) / n);
    let (east, south) = unproject(f64::from(tile.x + 1) / n, f64::from(tile.y + 1) / n);
    let range = |a: f64, b: f64| (a - margin).floor() as i32..=(b + margin).ceil() as i32 - 1;
    let mut out = BTreeSet::new();
    for s in range(south, north).filter(|s| (-90..90).contains(s)) {
        out.extend(range(west, east).map(|w| ((w + 180).rem_euclid(360) - 180, s)));
    }
    out.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ring(points: &[(f64, f64)]) -> Vec<Coord> {
        points
            .iter()
            .map(|(x, y)| Coord::from_degrees(*x, *y))
            .collect()
    }

    #[test]
    fn covers_the_inside_and_the_margin() {
        let small = ring(&[(76.4, 43.4), (76.6, 43.4), (76.6, 43.6)]);
        assert_eq!(covering(std::slice::from_ref(&small), 0.2), [(76, 43)]);
        assert_eq!(covering(&[small], 0.45).len(), 8); // All but one corner.
        let big = ring(&[(10.5, 0.5), (14.5, 0.5), (14.5, 4.5), (10.5, 4.5)]);
        assert_eq!(covering(std::slice::from_ref(&big), 0.2).len(), 25);
        // A hole takes out what is inside of it, not what its edge crosses.
        let hole = ring(&[(11.3, 1.3), (13.7, 1.3), (13.7, 3.7), (11.3, 3.7)]);
        let cells = covering(&[big, hole], 0.2);
        assert_eq!(cells.len(), 24);
        assert!(!cells.contains(&(12, 2)));
        // Over the antimeridian and south of the equator.
        let edge = ring(&[(179.5, -0.5), (180.0, -0.5), (180.0, -0.1)]);
        assert_eq!(
            covering(&[edge], 0.2),
            [(-180, -1), (-180, 0), (179, -1), (179, 0)]
        );
    }

    #[test]
    fn names() {
        assert_eq!(
            file_stem(76, 43),
            "Copernicus_DSM_COG_10_N43_00_E076_00_DEM"
        );
        assert_eq!(
            file_stem(-5, -1),
            "Copernicus_DSM_COG_10_S01_00_W005_00_DEM"
        );
    }

    #[test]
    fn cells_around_a_tile() {
        let of = |z, x, y, m| around(TileId::new(z, x, y).unwrap(), m);
        // 5.6 degrees wide, across the equator and the antimeridian with a margin.
        assert_eq!(of(6, 32, 31, 0.0).len(), 6 * 6);
        let edge = of(6, 0, 31, 0.01);
        assert!(edge.contains(&(179, 0)) && edge.contains(&(-180, -1)));
        assert!(!of(6, 0, 31, 0.0).contains(&(179, 0)));
        // Nothing beyond the pole.
        assert!(of(0, 0, 0, 9.0).iter().all(|c| (-90..90).contains(&c.1)));
        assert_eq!(short(-17, 28), "N28W017");
        assert_eq!(short(55, -22), "S22E055");
    }
}
