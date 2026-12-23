//! Where the bytes of a tile file go. Every column is priced by how much the
//! tiles grow because of it: columns compressed alone would look larger.
//! `cargo run --release -p geoformat --example tile_size -- TILES [EVERY [PRIOR]]`
//! With PRIOR it also writes the start probabilities learnt from the other
//! tiles of the file (see `docs/GEOFORMAT.md`: they are a part of the format).

use geocore::{Layer, TileId};
use geoformat::tile::{self, Tile, TileGeom, Value};
use geoformat::{Container, FileKind};
use std::collections::BTreeMap;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn blob(t: &Tile) -> Result<usize> {
    Ok(t.to_blob()?.len())
}

fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let every: u64 = a.get(2).map_or("50", |v| v).parse()?;
    let file = Container::open(a[1].as_ref(), FileKind::Tiles)?;
    let mut zooms: BTreeMap<u8, [u64; 3]> = BTreeMap::new();
    let mut sizes: BTreeMap<u32, [u64; 2]> = BTreeMap::new();
    let mut picked: Vec<(TileId, Tile, usize)> = Vec::new();
    let mut n = 0u64;
    let mut census = geoformat::Census::default();
    file.blobs(tile::BLOBS)?.for_each(|k, b| {
        let id = TileId::from_key(k).expect("a key");
        let z = zooms.entry(id.z).or_default();
        *z = [z[0] + 1, z[1] + b.len() as u64, z[2].max(b.len() as u64)];
        let s = sizes.entry(b.len().next_power_of_two() as u32).or_default();
        *s = [s[0] + 1, s[1] + b.len() as u64];
        if n.is_multiple_of(every) {
            picked.push((id, Tile::from_blob(b)?, b.len()));
        } else if a.len() > 3 && n % every < 8 {
            census.add(&Tile::from_blob(b)?);
        }
        n += 1;
        Ok(())
    })?;
    if let Some(path) = a.get(3) {
        std::fs::write(path, census.prior())?;
    }
    versions(&picked)?;
    println!("zoom    tiles        bytes   average   largest");
    for (z, [n, b, m]) in &zooms {
        println!("{z:>4} {n:>8} {b:>12} {:>9} {m:>9}", b / n);
    }
    println!("blobs up to    tiles        bytes");
    for (s, [n, b]) in &sizes {
        println!("{s:>11} {n:>8} {b:>12}");
    }

    let mut all = 0;
    let mut cost: BTreeMap<&str, i64> = BTreeMap::new();
    let mut layers: BTreeMap<Layer, [i64; 4]> = BTreeMap::new();
    let mut raw = 0;
    for (_, t, _) in &picked {
        let whole = blob(t)? as i64;
        all += whole;
        raw += t.encode().len();
        let mut without = |name, f: &dyn Fn(&mut Tile)| -> Result<()> {
            let mut t = t.clone();
            f(&mut t);
            *cost.entry(name).or_default() += whole - blob(&t)? as i64;
            Ok(())
        };
        without("ids", &|t| {
            each(t, |f| f.id.0 = 0);
        })?;
        without("attributes", &|t| each(t, |f| f.attrs.clear()))?;
        without("names", &|t| {
            each(t, |f| f.attrs.retain(|(k, _)| !k.starts_with("name")));
        })?;
        without("numbers", &|t| {
            each(t, |f| f.attrs.retain(|(_, v)| matches!(v, Value::Str(_))));
        })?;
        without("geometry", &|t| each(t, |f| f.parts.clear()))?;
        for l in &t.layers {
            let mut u = t.clone();
            u.layers.retain(|o| o.layer != l.layer);
            let e = layers.entry(l.layer).or_default();
            e[0] += whole - blob(&u)? as i64;
            e[1] += l.features.len() as i64;
            for f in &l.features {
                e[2] += f.parts.len() as i64;
                e[3] += f.parts.iter().map(Vec::len).sum::<usize>() as i64;
            }
        }
    }
    println!(
        "sample: {} tiles, {all} bytes as written now ({} in the file), {raw} raw",
        picked.len(),
        picked.iter().map(|p| p.2).sum::<usize>()
    );
    let share = |v: i64| v as f64 * 100.0 / all as f64;
    for (name, v) in cost {
        println!("{name:<12} {v:>12} {:>5.1} %", share(v));
    }
    println!("layer            bytes     %  features     parts    points");
    for (l, [b, f, p, v]) in layers {
        let l = format!("{l:?}");
        println!("{l:<10} {b:>11} {:>5.1} {f:>9} {p:>9} {v:>9}", share(b));
    }
    Ok(())
}

/// Both encodings of the sample, by zoom, and the time to read them.
fn versions(picked: &[(TileId, Tile, usize)]) -> Result<()> {
    let mut zooms: BTreeMap<u8, [usize; 3]> = BTreeMap::new();
    let mut ms = [0.0f64; 2];
    for (id, t, _) in picked {
        let blobs = [t.to_blob_v1()?, t.to_blob()?];
        let z = zooms.entry(id.z).or_default();
        z[0] += 1;
        for i in 0..2 {
            z[i + 1] += blobs[i].len();
            let mut best = f64::MAX;
            let mut back = Tile::default();
            // Other programs disturb the clock: the fastest of three.
            for _ in 0..3 {
                let start = std::time::Instant::now();
                back = Tile::from_blob(&blobs[i])?;
                best = best.min(start.elapsed().as_secs_f64() * 1e3);
            }
            ms[i] += best;
            if back != *t {
                return Err(format!("{id:?} changed").into());
            }
        }
    }
    println!("zoom    tiles  version 1  version 2  ratio");
    let mut sum = [0; 3];
    for (z, v) in &zooms {
        let [n, a, b] = *v;
        println!("{z:>4} {n:>8} {a:>10} {b:>10}  {:.3}", b as f64 / a as f64);
        (0..3).for_each(|i| sum[i] += v[i]);
    }
    println!(
        " all {:>8} {:>10} {:>10}  {:.3}",
        sum[0],
        sum[1],
        sum[2],
        sum[2] as f64 / sum[1] as f64
    );
    println!("reading: {:.0} ms and {:.0} ms", ms[0], ms[1]);
    Ok(())
}

fn each(t: &mut Tile, mut f: impl FnMut(&mut tile::TileFeature)) {
    for x in t.layers.iter_mut().flat_map(|l| &mut l.features) {
        f(x);
        debug_assert!(x.geom != TileGeom::Point || x.parts.len() <= 1);
    }
}
