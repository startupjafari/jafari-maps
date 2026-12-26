//! What takes the space in a feature file, and what other settings of the
//! compression would save: `feature_size <features.jgf> [every nth block]`.

use geocore::varint::Cursor;
use geocore::{Attrs, Class, Feature, FeatureId, Geometry};
use geoformat::codec;
use geoformat::features::{
    BLOBS, FeatureFile, decode_blob, decode_block, encode_blob, encode_blob_in, encode_block,
};

const COLUMNS: [&str; 7] = ["strings", "ids", "classes", "shape", "lon", "lat", "attrs"];

fn columns(raw: &[u8]) -> [&[u8]; 7] {
    let mut c = Cursor::new(raw);
    let _ = c.varint().unwrap();
    let before = c.remaining();
    let n = c.varint().unwrap();
    for _ in 0..n {
        c.bytes().unwrap();
    }
    let at = raw.len() - before;
    let strings = &raw[at..raw.len() - c.remaining()];
    let mut out = [strings; 7];
    for col in &mut out[1..] {
        *col = c.bytes().unwrap();
    }
    out
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let file = FeatureFile::open(a[1].as_ref()).unwrap();
    let step: usize = a.get(2).map_or(20, |v| v.parse().unwrap());
    let blobs = file.container().blobs(BLOBS).unwrap();
    let mut raw = Vec::new();
    let (mut stored, mut i) = (0, 0);
    blobs
        .for_each(|_, b| {
            i += 1;
            if i % step == 0 {
                stored += b.len();
                raw.push(match b {
                    [0, ..] => encode_block(&decode_blob(b)?),
                    _ => codec::decompress(b)?,
                });
            }
            Ok(())
        })
        .unwrap();
    println!("{} of {i} blocks, {stored} bytes stored", raw.len());
    let size = |l: i32, list: &[Vec<u8>]| -> usize {
        list.iter()
            .map(|r| codec::compress(r, l).unwrap().len())
            .sum()
    };
    for level in [3, 15, 19, 22] {
        let t = std::time::Instant::now();
        println!("zstd {level}: {} in {:.1?}", size(level, &raw), t.elapsed());
    }
    let mut total = 0;
    for (i, name) in COLUMNS.iter().enumerate() {
        let col: Vec<Vec<u8>> = raw.iter().map(|r| columns(r)[i].to_vec()).collect();
        let plain: usize = col.iter().map(Vec::len).sum();
        let zip = size(19, &col);
        total += zip;
        println!("{name:8} {plain:>10} {zip:>10}");
    }
    println!("columns apart: {total}");
    let t = std::time::Instant::now();
    let blocks: Vec<_> = raw.iter().map(|r| decode_block(r).unwrap()).collect();
    println!("read version 1: {:.1?}", t.elapsed());
    let t = std::time::Instant::now();
    let new: Vec<_> = blocks.iter().map(|b| encode_blob(b).unwrap()).collect();
    println!(
        "version 2: {} in {:.1?}",
        new.iter().map(Vec::len).sum::<usize>(),
        t.elapsed()
    );
    let t = std::time::Instant::now();
    for (b, z) in blocks.iter().zip(&new) {
        assert!(*b == decode_blob(z).unwrap());
    }
    println!("read version 2: {:.1?}", t.elapsed());
    // Coarser coordinates, in 1e-7 degrees.
    for unit in [2u16, 5, 10, 20, 50] {
        let size: usize = (blocks.iter())
            .map(|b| encode_blob_in(b, unit).unwrap().len())
            .sum();
        println!("coordinates in {unit:>2} * 1e-7: {size}");
    }
    for (name, want) in [("points", 0), ("lines", 1), ("areas", 2), ("houses", 3)] {
        let kind = |f: &Feature| match &f.geometry {
            Geometry::Points(_) => 0,
            Geometry::Lines(_) => 1,
            _ if f.class != Class::BUILDING => 2,
            _ => 3,
        };
        let (mut n, mut points, mut size) = (0, 0, 0);
        for b in &blocks {
            let list: Vec<Feature> = b
                .iter()
                .filter(|f| kind(f) == want)
                .map(|f| Feature {
                    id: FeatureId(0),
                    attrs: Attrs::default(),
                    ..f.clone()
                })
                .collect();
            n += list.len();
            points += list.iter().map(|f| count(&f.geometry)).sum::<usize>();
            size += encode_blob(&list).unwrap().len();
        }
        println!("{name:8} {n:>8} features {points:>8} points {size:>8} bytes");
    }
    // Neighbouring blocks together.
    let all: Vec<_> = (0..file.block_count().unwrap() / 4 / step)
        .map(|i| {
            let list: Vec<_> = (0..4)
                .flat_map(|k| file.block(i * step * 4 + k).unwrap())
                .collect();
            let parts: usize = list
                .chunks(2048)
                .map(|c| codec::compress(&encode_block(c), 19).unwrap().len())
                .sum();
            (
                parts,
                codec::compress(&encode_block(&list), 19).unwrap().len(),
            )
        })
        .collect();
    let (a, b) = all.iter().fold((0, 0), |s, v| (s.0 + v.0, s.1 + v.1));
    println!("blocks of 2048: {a}, of 8192: {b}");
}

fn count(g: &Geometry) -> usize {
    match g {
        Geometry::Points(p) => p.len(),
        Geometry::Lines(l) => l.iter().map(Vec::len).sum(),
        Geometry::Polygons(l) => l
            .iter()
            .map(|p| p.outer.len() + p.holes.iter().map(Vec::len).sum::<usize>())
            .sum(),
    }
}
