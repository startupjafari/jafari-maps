//! Quality and speed of an index:
//! `evaluate INDEX tests/data/queries.tsv [FEATURES] [--quick]`; quick leaves
//! out the beginnings of queries.
//!
//! An expected answer is an id, or `@latitude,longitude~metres` for a
//! crossing, a coordinate or a postcode that near to the point.
//!
//! With FEATURES it also asks for the address of every 500th building with a
//! house number and expects that very building.
use geocore::{Coord, Geometry};
use geosearch::{Hit, SearchIndex, SearchQuery};
use std::collections::{BTreeMap, HashSet};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Score {
    n: u32,
    first: u32,
    five: u32,
    mrr: f64,
}

impl Score {
    fn add(&mut self, rank: Option<usize>) {
        self.n += 1;
        self.first += u32::from(rank == Some(0));
        self.five += u32::from(rank.is_some_and(|r| r < 5));
        self.mrr += rank.map_or(0.0, |r| 1.0 / (r + 1) as f64);
    }
    fn print(&self, name: &str) {
        let share = |v: u32| 100.0 * f64::from(v) / f64::from(self.n.max(1));
        println!(
            "{name:<14} {:>4}  @1 {:5.1} %  @5 {:5.1} %  MRR {:.3}",
            self.n,
            share(self.first),
            share(self.five),
            self.mrr / f64::from(self.n.max(1))
        );
    }
}

/// Whether the hit is one of the expected ones.
fn right(h: &Hit, expected: &HashSet<&str>) -> bool {
    let point = h.name.contains(" / ") || matches!(h.class.as_str(), "coordinate" | "postcode");
    let near = |e: &&str| -> Option<bool> {
        let (at, metres) = e.strip_prefix('@')?.split_once('~')?;
        let (lat, lon) = at.split_once(',')?;
        let want = Coord::from_degrees(lon.parse().ok()?, lat.parse().ok()?);
        let got = Coord::from_degrees(h.position[0], h.position[1]);
        Some(geocore::geodesy::haversine(want, got) <= metres.parse().ok()?)
    };
    expected.contains(h.id.as_str()) || point && expected.iter().any(|e| near(e).unwrap_or(false))
}

fn times(name: &str, mut t: Vec<Duration>) {
    t.sort();
    let at = |p: usize| t[(t.len() - 1) * p / 100].as_secs_f64() * 1e3;
    println!(
        "{name}: {} requests, median {:.2} ms, p95 {:.2}, p99 {:.2}, max {:.2}",
        t.len(),
        at(50),
        at(95),
        at(99),
        at(100)
    );
}

fn main() -> anyhow::Result<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let quick = args.iter().any(|a| a == "--quick");
    args.retain(|a| a != "--quick");
    let [path, queries, rest @ ..] = &args[..] else {
        anyhow::bail!("usage: evaluate INDEX QUERIES [FEATURES]");
    };
    let index = SearchIndex::open(path.as_ref())?;
    let text = std::fs::read_to_string(queries)?;
    let mut groups: BTreeMap<&str, Score> = BTreeMap::new();
    let mut all = Score::default();
    let (mut full, mut typed) = (Vec::new(), Vec::new());
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        let [group, q, lang, point, ids] = f[..] else {
            anyhow::bail!("bad line: {line}");
        };
        let expected: HashSet<&str> = ids
            .split(if ids.starts_with('@') { ';' } else { ',' })
            .collect();
        let from = point
            .split_once(',')
            .and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)));
        let ask = |q: &str, into: &mut Vec<Duration>| -> anyhow::Result<Vec<Hit>> {
            let q = SearchQuery {
                q: q.into(),
                lang: lang.into(),
                lat: from.map(|f| f.0),
                lon: from.map(|f| f.1),
                limit: Some(10),
                bbox: None,
            };
            index.search(&q)?; // pages of the file into memory
            let mut best = Duration::MAX;
            let mut hits = Vec::new();
            for _ in 0..3 {
                let t = Instant::now();
                hits = index.search(&q)?;
                best = best.min(t.elapsed());
            }
            into.push(best);
            Ok(hits)
        };
        // As typed: every beginning of the query.
        for (i, _) in q.char_indices().skip(1).filter(|_| all.n < 250 && !quick) {
            ask(&q[..i], &mut typed)?;
        }
        let hits = ask(q, &mut full)?;
        let rank = hits.iter().position(|h| right(h, &expected));
        groups.entry(group).or_default().add(rank);
        all.add(rank);
        if rank != Some(0) {
            println!(
                "{group}: «{q}» — {}",
                rank.map_or("not found".into(), |r| format!("place {}", r + 1))
            );
            for h in hits.iter().take(3) {
                println!(
                    "      {:.3} {} {} | {} | {}",
                    h.score, h.id, h.class, h.name, h.address
                );
            }
        }
    }
    println!();
    groups.iter().for_each(|(g, s)| s.print(g));
    all.print("all");
    times("full queries", full);
    if !typed.is_empty() {
        times("while typing", typed);
    }

    if let Some(path) = rest.first() {
        let file = geoformat::features::FeatureFile::open(path.as_ref())?;
        let (mut score, mut t, mut n) = (Score::default(), Vec::new(), 0u32);
        for i in 0..file.block_count()? {
            for f in file.block(i)? {
                let a = &f.attrs;
                if a.get("addr:housenumber").is_none()
                    || a.get("addr:street").is_none()
                    || !matches!(f.geometry, Geometry::Polygons(_))
                    || f.class != geocore::Class::BUILDING
                {
                    continue;
                }
                n += 1;
                if !n.is_multiple_of(500) {
                    continue;
                }
                let c: Coord = f.geometry.bbox().center();
                let start = Instant::now();
                let hits = index.reverse(c, "ru", 5)?;
                t.push(start.elapsed());
                let id = format!(
                    "{}{}",
                    b"nwro"[f.id.kind() as usize] as char,
                    f.id.source_id()
                );
                score.add(hits.iter().position(|h| h.id == id));
            }
        }
        score.print("reverse");
        times("reverse", t);
    }
    Ok(())
}
