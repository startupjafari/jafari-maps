//! Reverse search against a brute-force answer:
//! `reverse INDEX tests/data/reverse.tsv [-v]`. The points and the nearest
//! street, house and settlement come from `make_reverse.py`, which reads the
//! source listing and not the index.
use geocore::Coord;
use geosearch::{Hit, SearchIndex};
use std::collections::BTreeMap;
use std::time::Instant;

/// Outlines are simplified by 2 m and coordinates rounded to 0.1 m.
const TOLERANCE: f64 = 8.0;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [path, points, rest @ ..] = &args[..] else {
        anyhow::bail!("usage: reverse INDEX POINTS [-v]");
    };
    let index = SearchIndex::open(path.as_ref())?;
    // Group and question: right answers and all.
    let mut score: BTreeMap<(String, &str), (u32, u32)> = BTreeMap::new();
    let mut times = Vec::new();
    for line in std::fs::read_to_string(points)?.lines() {
        if line.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        let [group, lat, lon, street, _, house, house_id, place, place_id] = f[..] else {
            anyhow::bail!("bad line: {line}");
        };
        let at = Coord::from_degrees(lon.parse()?, lat.parse()?);
        let start = Instant::now();
        let hits = index.reverse(at, "ru", 10)?;
        times.push(start.elapsed());
        let far = |s: &str| s.parse::<f64>().unwrap_or(f64::MAX);
        let class = |h: &Hit| geocore::Class::by_name(&h.class).and_then(|c| c.layer());
        let road = hits
            .iter()
            .find(|h| class(h) == Some(geocore::Layer::Road))
            .and_then(|h| h.distance);
        let settlement = hits
            .last()
            .filter(|h| ["city", "town", "village", "hamlet"].contains(&h.class.as_str()));
        let mut check = |what: &'static str, right: bool| {
            let s = score.entry((group.to_owned(), what)).or_default();
            s.1 += 1;
            s.0 += u32::from(right);
            if !right && !rest.is_empty() {
                println!("{what}: {line}");
                for h in &hits {
                    println!(
                        "    {} {} {} | {} | {:?}",
                        h.id, h.class, h.name, h.address, h.distance
                    );
                }
            }
        };
        check("answered", !hits.is_empty());
        check(
            "street",
            match far(street) {
                d if d < 490.0 => road.is_some_and(|r| (r - d).abs() < TOLERANCE),
                _ => road.is_none_or(|r| r > 480.0),
            },
        );
        // The middle of the house is this near: it must be among the first.
        if far(house) < 15.0 {
            check("house", hits.iter().take(3).any(|h| h.id == house_id));
        }
        if far(place) < 1000.0 {
            check("settlement near", settlement.is_some());
            check(
                "nearest settlement",
                settlement.is_some_and(|h| h.id == place_id),
            );
        }
        if far(place) > 40_000.0 {
            check("no settlement", settlement.is_none());
        }
    }
    for ((group, what), (right, all)) in &score {
        println!("{group:<8} {what:<20} {right:>4} of {all}");
    }
    times.sort();
    let at = |p: usize| times[(times.len() - 1) * p / 100].as_secs_f64() * 1e3;
    println!(
        "{} requests, median {:.2} ms, p95 {:.2}",
        times.len(),
        at(50),
        at(95)
    );
    Ok(())
}
