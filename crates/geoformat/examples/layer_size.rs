//! What each layer takes, with a name and without: `layer_size features.jgf`.

use geocore::Feature;
use geoformat::features::{FeatureFile, encode_blob_in};
use std::collections::BTreeMap;

fn main() {
    let path = std::env::args().nth(1).unwrap();
    let file = FeatureFile::open(path.as_ref()).unwrap();
    let mut size: BTreeMap<(String, bool), (usize, usize)> = BTreeMap::new();
    for i in 0..file.block_count().unwrap() {
        let mut lists: BTreeMap<(String, bool), Vec<Feature>> = BTreeMap::new();
        for f in file.block(i).unwrap() {
            let key = (
                format!("{:?}", f.class.layer()),
                f.attrs.get("name").is_some() || f.attrs.get("ref").is_some(),
            );
            lists.entry(key).or_default().push(f);
        }
        for (k, l) in lists {
            let s = size.entry(k).or_default();
            s.0 += l.len();
            s.1 += encode_blob_in(&l, 10).unwrap().len();
        }
    }
    for ((layer, named), (n, bytes)) in size {
        println!("{layer:18} named {named:5} {n:>9} {bytes:>11}");
    }
}
