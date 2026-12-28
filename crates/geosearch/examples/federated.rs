//! An index beside itself: `federated INDEX QUERIES POINTS`. Every place of
//! the layer is known to the main index, so nothing may come from the layer
//! and the order may not change.
use geocore::Coord;
use geosearch::{Federated, SearchIndex, SearchQuery};
use std::time::{Duration, Instant};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [path, queries, points] = &args[..] else {
        anyhow::bail!("usage: federated INDEX QUERIES POINTS");
    };
    let open = || SearchIndex::open(path.as_ref());
    let main = open()?;
    let both = Federated::new(vec![(String::new(), open()?), ("copy".into(), open()?)]);
    let (mut n, mut extra, mut changed) = (0, 0, 0);
    let (mut alone, mut together) = (Duration::ZERO, Duration::ZERO);
    let mut check = |what: &str, one: Vec<geosearch::Hit>, two: Vec<geosearch::Hit>| {
        n += 1;
        let foreign = two.iter().filter(|h| h.source.is_some()).count();
        extra += foreign;
        for h in two.iter().filter(|h| h.source.is_some()) {
            println!("+ {} {} | {} | {}", h.id, h.class, h.name, h.address);
        }
        let ids = |l: &[geosearch::Hit]| l.iter().map(|h| h.id.clone()).collect::<Vec<_>>();
        if ids(&one) != ids(&two) {
            changed += 1;
            println!("{what}: {:?}\n    {:?}", ids(&one), ids(&two));
        }
    };
    for line in std::fs::read_to_string(queries)?.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if line.starts_with('#') || f.len() < 3 {
            continue;
        }
        let q = SearchQuery {
            q: f[1].into(),
            lang: f[2].into(),
            ..Default::default()
        };
        let t = Instant::now();
        let one = main.search(&q)?;
        alone += t.elapsed();
        let t = Instant::now();
        let two = both.search(&q)?;
        together += t.elapsed();
        check(f[1], one, two);
    }
    for line in std::fs::read_to_string(points)?.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if line.starts_with('#') || f.len() < 3 {
            continue;
        }
        let at = Coord::from_degrees(f[2].parse()?, f[1].parse()?);
        check(line, main.reverse(at, "ru", 8)?, both.reverse(at, "ru", 8)?);
    }
    println!("{n} requests, {extra} hits of the layer, {changed} lists changed");
    println!("searches: {alone:?} alone, {together:?} with the copy");
    Ok(())
}
