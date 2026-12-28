//! What each attribute costs: `attr_size features.jgf [every nth block]`.
//! Blocks are written again without it.

use geocore::{Attrs, Feature};
use geoformat::features::{FeatureFile, encode_blob};
use std::collections::BTreeMap;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let file = FeatureFile::open(a[1].as_ref()).unwrap();
    let step: usize = a.get(2).map_or(20, |v| v.parse().unwrap());
    let blocks: Vec<Vec<Feature>> = (0..file.block_count().unwrap())
        .step_by(step)
        .map(|i| file.block(i).unwrap())
        .collect();
    let mut count: BTreeMap<String, usize> = BTreeMap::new();
    for (k, _) in blocks.iter().flatten().flat_map(|f| f.attrs.iter()) {
        // Names in the languages of the interface are apart.
        let kind = match k.strip_prefix("name:") {
            Some(l) if !matches!(l, "kk" | "ru" | "en") => "name:*",
            _ => k,
        };
        *count.entry(kind.to_owned()).or_default() += 1;
    }
    let size = |keep: &dyn Fn(&Feature, &str) -> bool| -> usize {
        let one = |b: &Vec<Feature>| {
            let mut b = b.clone();
            for f in &mut b {
                let kept = f.attrs.iter().filter(|(k, _)| keep(f, k));
                f.attrs = kept
                    .map(|(k, v)| (k.to_owned(), v.to_owned()))
                    .collect::<Attrs>();
            }
            encode_blob(&b).unwrap().len()
        };
        blocks.iter().map(one).sum()
    };
    let all = size(&|_, _| true);
    println!("{} blocks, {all} bytes", blocks.len());
    println!("no attributes: {}", size(&|_, _| false));
    let lang = |k: &str| {
        k.strip_prefix("name:")
            .is_some_and(|l| !matches!(l, "kk" | "ru" | "en"))
    };
    // Nothing reads these once the tiles and the search are made.
    let unread = |k: &str| {
        let read = [
            "contact:phone",
            "contact:mobile",
            "contact:website",
            "contact:email",
            "addr:street",
            "addr:place",
            "addr:housenumber",
            "addr:postcode",
            "addr:city",
            "addr:neighbourhood",
        ];
        (k.starts_with("contact:") || k.starts_with("addr:")) && !read.contains(&k)
            || matches!(k, "surface" | "admin_level")
    };
    let contacts = |k: &str| {
        k.starts_with("contact:") || matches!(k, "phone" | "website" | "email" | "opening_hours")
    };
    for (what, saved) in [
        ("unread", all - size(&|_, k| !unread(k))),
        ("names in other languages", all - size(&|_, k| !lang(k))),
        ("contacts and hours", all - size(&|_, k| !contacts(k))),
        ("addresses", all - size(&|_, k| !k.starts_with("addr:"))),
    ] {
        println!("{what}: {saved} {:.2} %", 100.0 * saved as f64 / all as f64);
    }
    // What a coder common to blocks could give: the same attributes, eight
    // neighbouring blocks in one.
    let bare = |mut f: Feature| {
        f.geometry = geocore::Geometry::Points(vec![geocore::Coord::new(0, 0)]);
        f
    };
    let (mut apart, mut joined) = (0, 0);
    for i in (0..file.block_count().unwrap().saturating_sub(8)).step_by(step * 4) {
        let mut list = Vec::new();
        for i in i..i + 8 {
            let b: Vec<Feature> = file.block(i).unwrap().into_iter().map(bare).collect();
            apart += encode_blob(&b).unwrap().len();
            list.extend(b);
        }
        joined += encode_blob(&list).unwrap().len();
    }
    println!("attributes and ids of 8 blocks: {apart} apart, {joined} together");
    let mut rows: Vec<(usize, String, usize)> = count
        .into_iter()
        .filter(|c| c.1 > 20)
        .map(|(key, n)| {
            let of = |k: &str| match key.as_str() {
                "name:*" => k.starts_with("name:") && !matches!(&k[5..], "kk" | "ru" | "en"),
                key => k == key,
            };
            (all - size(&|_, k| !of(k)).min(all), key.clone(), n)
        })
        .collect();
    rows.sort_by(|a, b| b.cmp(a));
    for (saved, key, n) in rows.iter().take(40) {
        println!(
            "{key:24} {n:>8} {saved:>9} {:.2} %",
            100.0 * *saved as f64 / all as f64
        );
    }
}
