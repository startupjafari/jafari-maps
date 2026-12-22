//! Prints features in a box:
//! `cargo run --release -p geobuild --example query -- FEATURES W S E N [CLASS…]`.
use geocore::{BBox, Coord};

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let n: Vec<f64> = a[2..6]
        .iter()
        .map(|v| v.parse())
        .collect::<Result<_, _>>()?;
    let area = BBox {
        min: Coord::from_degrees(n[0], n[1]),
        max: Coord::from_degrees(n[2], n[3]),
    };
    let file = geoformat::features::FeatureFile::open(a[1].as_ref())?;
    for f in file.query(&area)? {
        let class = f.class.info().map_or("?", |c| c.name);
        if a.len() == 6 || a[6..].iter().any(|c| c == class) {
            let attrs: Vec<_> = f.attrs.iter().collect();
            println!("{:?}{} {class} {attrs:?}", f.id.kind(), f.id.source_id());
        }
    }
    Ok(())
}
