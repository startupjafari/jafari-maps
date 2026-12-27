//! Sections of any `.jgf` or index file, and how much smaller each would be
//! if it were compressed in pieces: `sections <file> [megabytes of a sample]`.

use geoformat::{Container, FileKind, codec};

const PIECES: [usize; 4] = [4 << 10, 16 << 10, 64 << 10, 1 << 20];

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let sample: usize = a.get(2).map_or(16, |v| v.parse().unwrap()) << 20;
    let kinds = [
        FileKind::Features,
        FileKind::Tiles,
        FileKind::Graph,
        FileKind::Search,
        FileKind::Raster,
    ];
    let file = kinds
        .iter()
        .find_map(|k| Container::open(a[1].as_ref(), *k).ok())
        .expect("a file of maps");
    let all: usize = file.sections().map(|s| s.1).sum();
    println!("{} {all} bytes", a[1]);
    println!("section        bytes     %    4K   16K   64K    1M  (zstd 19, share of the size)");
    let mut sums = [0.0; PIECES.len()];
    for (tag, len) in file.sections().collect::<Vec<_>>() {
        let share = 100.0 * len as f64 / all as f64;
        print!("{} {len:>14} {share:>5.1}", String::from_utf8_lossy(&tag));
        let Ok(raw) = file.raw(tag) else {
            println!("  compressed");
            sums.iter_mut().for_each(|s| *s += len as f64);
            continue;
        };
        for (i, size) in PIECES.iter().enumerate() {
            let step = raw.len().div_ceil(sample.max(1)).max(1);
            let (mut n, mut z) = (0, 0);
            for c in raw.chunks(*size).step_by(step) {
                n += c.len();
                z += codec::compress(c, 19).unwrap().len().min(c.len());
            }
            let r = z as f64 / n.max(1) as f64;
            sums[i] += r * len as f64;
            print!(" {r:>5.3}");
        }
        println!();
    }
    print!("all                       ");
    sums.iter().for_each(|s| print!(" {:>5.3}", s / all as f64));
    println!();
}
