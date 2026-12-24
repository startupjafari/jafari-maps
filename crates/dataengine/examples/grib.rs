//! Writes a GRIB2 field as text, to compare it with another reader:
//! `cargo run -p dataengine --example grib -- file.grib2 [rows]`.
//! The values go to standard output as f64, little-endian; the head and the
//! bytes that were needed for these rows, to standard error.

use dataengine::formats::grib::{GribError, read};
use std::io::Write;

fn main() {
    let mut args = std::env::args().skip(1);
    let data = std::fs::read(args.next().expect("a file")).expect("the file is read");
    let rows: usize = args.next().map_or(usize::MAX, |r| r.parse().expect("rows"));
    let f = read(&data, |_| rows).expect("a readable message");
    let (mut low, mut high) = (0, data.len());
    while low < high {
        let mid = (low + high) / 2;
        match read(&data[..mid], |_| rows) {
            Err(GribError::Short) => low = mid + 1,
            Err(e) => panic!("{e}"),
            Ok(_) => high = mid,
        }
    }
    eprintln!("{:?}\nneeds {low} of {} bytes", f.head, data.len());
    let bytes: Vec<u8> = f.values.iter().flat_map(|v| v.to_le_bytes()).collect();
    std::io::stdout().write_all(&bytes).expect("written");
}
