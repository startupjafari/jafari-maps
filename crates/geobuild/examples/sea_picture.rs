//! Draws the sea of a map as it is in `tiles.jgf`: blue is written, grey is
//! open sea told by a tile above, white is land, yellow is not built.
//! `sea_picture TILES ZOOM WEST SOUTH EAST NORTH OUT.ppm`

use geocore::{Class, Coord, Layer, TileId, WorldPoint};
use geoformat::tile::{self, EXTENT, Tile};
use geoformat::{Container, FileKind};
use std::collections::HashMap;

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [tiles, zoom, sides @ .., out] = &a[..] else {
        anyhow::bail!("usage: sea_picture TILES ZOOM WEST SOUTH EAST NORTH OUT.ppm");
    };
    let z: u8 = zoom.parse()?;
    let s: Vec<f64> = sides.iter().map(|v| v.parse()).collect::<Result<_, _>>()?;
    let nw = WorldPoint::from_coord(Coord::from_degrees(s[0], s[3]));
    let se = WorldPoint::from_coord(Coord::from_degrees(s[2], s[1]));
    let file = Container::open(tiles.as_ref(), FileKind::Tiles)?;
    let blobs = file.blobs(tile::BLOBS)?;
    let mut known: HashMap<TileId, (Option<Tile>, u8)> = HashMap::new();
    let wide = 1000u64;
    let step = u64::from(se.x - nw.x) / wide;
    let high = u64::from(se.y - nw.y) / step;
    let mut picture = format!("P6 {wide} {high} 255\n").into_bytes();
    for i in 0..wide * high {
        let p = WorldPoint {
            x: nw.x + (i % wide * step) as u32,
            y: nw.y + (i / wide * step) as u32,
        };
        let id = TileId::containing(p, z);
        let (tile, from) = known.entry(id).or_insert_with(|| {
            for z in (0..=id.z).rev() {
                let up = TileId::containing(p, z);
                if let Ok(Some(b)) = blobs.get(up.key()) {
                    return (Tile::from_blob(b).ok(), z);
                }
            }
            (None, 0)
        });
        let colour = match tile {
            None => [255, 230, 0],
            Some(t) if *from < z && t.is_open_sea() => [170, 170, 190],
            Some(t) => {
                let (x, y, side) = TileId::containing(p, *from).origin();
                let local = |v: u32, o: u64| ((u64::from(v) - o) * EXTENT as u64 / side) as i32;
                let at = [local(p.x, x), local(p.y, y)];
                match (is_sea(t, at), *from < z) {
                    (true, _) => [120, 170, 240],
                    (false, true) => [255, 250, 190],
                    (false, false) => [255, 255, 255],
                }
            }
        };
        picture.extend(colour);
    }
    Ok(std::fs::write(out, picture)?)
}

fn is_sea(t: &Tile, [x, y]: [i32; 2]) -> bool {
    let water = t.layer(Layer::Water).into_iter().flat_map(|l| &l.features);
    water.filter(|f| f.class == Class::OCEAN).any(|f| {
        let mut inside = false;
        for r in &f.parts {
            for i in 0..r.len() {
                let (a, b) = (r[i], r[(i + 1) % r.len()]);
                if (a[1] > y) != (b[1] > y) {
                    let t = f64::from(y - a[1]) / f64::from(b[1] - a[1]);
                    inside ^= f64::from(x) < f64::from(a[0]) + t * f64::from(b[0] - a[0]);
                }
            }
        }
        inside
    })
}
