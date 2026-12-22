//! Prints what a tile file or one tile contains.
//! map_inspect TILES.jgf [Z X Y]

use geocore::TileId;
use geoformat::{Container, FileKind, tile};
use mapengine::prepare::prepare;
use std::collections::BTreeMap;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let file = Container::open(a[0].as_ref(), FileKind::Tiles).expect("tiles.jgf");
    let blobs = file.blobs(tile::BLOBS).expect("tiles");
    if a.len() == 4 {
        let n: Vec<u32> = a[1..]
            .iter()
            .map(|v| v.parse().expect("a number"))
            .collect();
        let id = TileId::new(n[0] as u8, n[1], n[2]).expect("a tile");
        let b = blobs.get(id.key()).expect("read").expect("the tile exists");
        let t = tile::Tile::from_blob(b).expect("decode");
        for l in &t.layers {
            println!("{:?}: {}", l.layer, l.features.len());
            for f in l.features.iter().take(12) {
                let pts: usize = f.parts.iter().map(Vec::len).sum();
                let area: i64 = f.parts.iter().map(|p| tile::signed_area(p)).sum();
                println!(
                    "  {:?} {:?} {:?} parts {} points {pts} area {} {:?}",
                    f.id,
                    f.class.info().map(|i| i.name),
                    f.geom,
                    f.parts.len(),
                    area / 2,
                    f.attrs
                );
            }
        }
        println!("failed polygons: {}", prepare(id.z, &t).failed_polygons);
        return;
    }
    let mut zooms: BTreeMap<u8, (u32, usize, [u32; 4])> = BTreeMap::new();
    blobs
        .for_each(|k, b| {
            let t = TileId::from_key(k).expect("a key");
            let e = zooms
                .entry(t.z)
                .or_insert((0, 0, [u32::MAX, u32::MAX, 0, 0]));
            e.0 += 1;
            e.1 += b.len();
            e.2 = [
                e.2[0].min(t.x),
                e.2[1].min(t.y),
                e.2[2].max(t.x),
                e.2[3].max(t.y),
            ];
            Ok(())
        })
        .expect("a readable file");
    for (z, (n, bytes, r)) in zooms {
        println!(
            "z{z}: {n} tiles, {bytes} bytes, x {}..{} y {}..{}",
            r[0], r[2], r[1], r[3]
        );
    }
}
