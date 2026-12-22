//! Counts `key=value` pairs of the given keys per element kind:
//! `cargo run --release -p geobuild --example pbf_tags -- FILE KEY…`.
use geosource::pbf::{PbfFile, Want};
use std::collections::HashMap;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let f = PbfFile::open(args[0].as_ref())?;
    let keys = &args[1..];
    let m = f.map_reduce(
        Want::ALL,
        HashMap::<(char, String), u64>::new,
        |mut m, b| {
            let mut add = |kind, tags: geosource::pbf::Tags| {
                for (k, v) in tags.iter() {
                    if keys.iter().any(|x| x == k) {
                        *m.entry((kind, format!("{k}={v}"))).or_default() += 1;
                    }
                }
            };
            b.nodes.iter().for_each(|n| add('n', b.node_tags(n)));
            b.ways.iter().for_each(|w| add('w', b.way_tags(w)));
            b.relations
                .iter()
                .for_each(|r| add('r', b.relation_tags(r)));
            m
        },
        |mut a, b| {
            b.into_iter()
                .for_each(|(k, v)| *a.entry(k).or_default() += v);
            a
        },
    )?;
    let mut v: Vec<_> = m.into_iter().collect();
    v.sort_by_key(|(k, n)| {
        (
            k.1.split('=').next().map(str::to_owned),
            std::cmp::Reverse(*n),
        )
    });
    for ((kind, t), n) in v {
        println!("{n:>9} {kind} {t}");
    }
    Ok(())
}
