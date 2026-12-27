//! How many blocks the tiles that were left out need, and what it would take to
//! keep those that need many: `lean_needs old-tiles.jgf lean-tiles.jgf features.jgf`.

use geobuild::lean::Lean;
use geocore::TileId;
use geoformat::{Container, FileKind};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let old = Container::open(a[0].as_ref(), FileKind::Tiles).unwrap();
    let new = Container::open(a[1].as_ref(), FileKind::Tiles).unwrap();
    let lean = Lean::open(&new, a[2].as_ref()).unwrap().unwrap();
    let mut list = Vec::new();
    let blobs = old.blobs(geoformat::tile::BLOBS).unwrap();
    blobs
        .sizes(|k, n| {
            let t = TileId::from_key(k).unwrap();
            if lean.may_make(t)
                && let Some(b) = lean.needs(&new, t).unwrap()
            {
                list.push((t.z, b, n));
            }
        })
        .unwrap();
    for z in [13, 14] {
        let of: Vec<_> = list.iter().filter(|l| l.0 == z).collect();
        let all: usize = of.iter().map(|l| l.2).sum();
        println!("zoom {z}: {} tiles, {all} bytes", of.len());
        for most in [2, 4, 8, 12, 16, 24, 32, 48, 64] {
            let many: Vec<_> = of.iter().filter(|l| l.1 > most).collect();
            let bytes: usize = many.iter().map(|l| l.2).sum();
            println!(
                "  more than {most:2} blocks: {:6} tiles {bytes:>10} bytes",
                many.len()
            );
        }
    }
}
