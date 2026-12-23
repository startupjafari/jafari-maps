//! What takes the space in a feature file, and what other settings of the
//! compression would save: `feature_size <features.jgf> [every nth block]`.

use geocore::varint::Cursor;
use geoformat::codec;
use geoformat::features::{BLOBS, FeatureFile, encode_block};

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
                raw.push(codec::decompress(b)?);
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
            (parts, codec::compress(&encode_block(&list), 19).unwrap().len())
        })
        .collect();
    let (a, b) = all.iter().fold((0, 0), |s, v| (s.0 + v.0, s.1 + v.1));
    println!("blocks of 2048: {a}, of 8192: {b}");
}
