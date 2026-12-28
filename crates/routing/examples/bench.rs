//! Time of complete requests (snapping, search, geometry, instructions):
//! `cargo run --release -p routing --example bench -- graph.jgf [REQUESTS]`
use rayon::prelude::*;
use routing::{Lang, RouteRequest, Router};
use std::time::Instant;

/// Centres of cities of Kazakhstan, `[lon, lat]`.
const CITIES: [(&str, [f64; 2]); 14] = [
    ("Almaty", [76.945, 43.238]),
    ("Astana", [71.430, 51.128]),
    ("Shymkent", [69.590, 42.317]),
    ("Karaganda", [73.088, 49.806]),
    ("Aktobe", [57.167, 50.284]),
    ("Taraz", [71.366, 42.900]),
    ("Pavlodar", [76.967, 52.287]),
    ("Oskemen", [82.615, 49.949]),
    ("Semey", [80.227, 50.411]),
    ("Atyrau", [51.920, 47.107]),
    ("Kostanay", [63.625, 53.214]),
    ("Kyzylorda", [65.509, 44.848]),
    ("Oral", [51.367, 51.228]),
    ("Aktau", [51.160, 43.650]),
];

fn random(state: &mut u64) -> f64 {
    // SplitMix64, to [0, 1).
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let graph = args
        .next()
        .ok_or_else(|| anyhow::anyhow!("usage: bench graph.jgf [REQUESTS]"))?;
    let n: usize = args.next().and_then(|v| v.parse().ok()).unwrap_or(2000);
    let t = Instant::now();
    let router = Router::open(graph.as_ref())?;
    println!("open: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0);
    let mut seed = 20_261_221;
    let mut near = |c: [f64; 2]| {
        // A square of about 10 by 10 km.
        let mut d = |k: f64| (random(&mut seed) - 0.5) * k;
        [c[0] + d(0.125), c[1] + d(0.09)]
    };
    let city: Vec<_> = (0..n)
        .map(|i| {
            let c = CITIES[i % CITIES.len()].1;
            vec![near(c), near(c)]
        })
        .collect();
    let country: Vec<_> = (0..n)
        .map(|i| {
            let a = i % CITIES.len();
            let b = (a + 1 + i / CITIES.len() % (CITIES.len() - 1)) % CITIES.len();
            vec![near(CITIES[a].1), near(CITIES[b].1)]
        })
        .collect();
    let mut codes = std::collections::BTreeMap::new();
    println!(
        "{:8} {:8} {:>4} {:>9} {:>9} {:>9} {:>9} {:>7} {:>9} {:>7} {:>7}",
        "profile",
        "trips",
        "alt",
        "median ms",
        "p95 ms",
        "p99 ms",
        "max ms",
        "failed",
        "mean km",
        "routes",
        "slower"
    );
    for profile in router.profiles() {
        for (name, trips) in [("city", &city), ("country", &country)] {
            for alternatives in [0, 2] {
                let ask = |points: &Vec<[f64; 2]>| {
                    router.route(&RouteRequest {
                        profile,
                        points: points.clone(),
                        alternatives,
                        lang: Lang::Ru,
                        avoid: Vec::new(),
                        depart_bearing: None,
                        vehicle: None,
                        avoid_areas: Vec::new(),
                        booths: Vec::new(),
                    })
                };
                // The first pass brings the file into memory.
                trips.par_iter().for_each(|t| drop(ask(t)));
                let (mut times, mut km, mut routes) = (Vec::new(), 0.0, 0);
                // Answers whose first route is not the fastest one.
                let mut slower = 0;
                for t in trips {
                    let start = Instant::now();
                    let a = ask(t);
                    let ms = start.elapsed().as_secs_f64() * 1000.0;
                    match a {
                        Ok(a) => {
                            times.push(ms);
                            km += a.routes[0].distance / 1000.0;
                            routes += a.routes.len();
                            let first = a.routes[0].duration;
                            slower += usize::from(a.routes.iter().any(|r| r.duration < first));
                        }
                        Err(e) => *codes.entry(e.code()).or_insert(0) += 1,
                    }
                }
                let ok = times.len();
                anyhow::ensure!(ok > 0, "no answers");
                times.sort_by(f64::total_cmp);
                let q = |p: f64| times[((ok - 1) as f64 * p) as usize];
                println!(
                    "{:8} {:8} {:>4} {:>9.2} {:>9.2} {:>9.2} {:>9.2} {:>7} {:>9.1} {:>7.2} {:>7}",
                    profile.name(),
                    name,
                    alternatives,
                    q(0.5),
                    q(0.95),
                    q(0.99),
                    times[ok - 1],
                    n - ok,
                    km / ok as f64,
                    routes as f64 / ok as f64,
                    slower
                );
            }
        }
    }
    println!("failures by code, all rows together: {codes:?}");
    Ok(())
}
