//! Compares the finished file with plain Dijkstra on the real network:
//! `cargo run --release -p routing --example verify -- FILE.osm.pbf graph.jgf [SOURCES] [TARGETS] [TERRAIN.jgf]`
//!
//! Every source gives one full Dijkstra tree compared at random targets; the
//! set of avoided roads changes from source to source.
use rayon::prelude::*;
use routing::{Profile, Router, Vehicle, check};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

fn random(state: &mut u64) -> u64 {
    // SplitMix64.
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [pbf, graph, rest @ ..] = &args[..] else {
        anyhow::bail!("usage: verify FILE.osm.pbf graph.jgf [SOURCES] [TARGETS] [TERRAIN.jgf]");
    };
    let number = |i: usize, d: usize| rest.get(i).and_then(|v| v.parse().ok()).unwrap_or(d);
    let (sources, targets) = (number(0, 50), number(1, 40));
    let router = Router::open(graph.as_ref())?;
    router.verify()?;
    let roads = check::Roads::read(pbf.as_ref(), rest.get(2).map(AsRef::as_ref), false)?;
    let tiny = Vehicle {
        height: Some(0.1),
        width: Some(0.1),
        length: Some(0.1),
        weight: Some(0.1),
        axle_load: Some(0.1),
        hazmat: false,
    };
    let mut wrong_total = 0;
    for p in router.profiles() {
        let reference = check::Reference::new(&roads, p);
        let keys = reference.keys();
        // Limits are rare: half of the places are chosen next to them.
        let limited = reference.limited();
        let [same, unreachable, wrong, changed] = [0; 4].map(AtomicU64::new);
        (0..sources).into_par_iter().try_for_each(|s| {
            let mut seed = 0x4a41_4641 + s as u64 * 7919 + p as u64;
            let mut key = || keys[(random(&mut seed) % keys.len() as u64) as usize];
            // Half of the sources avoid nothing.
            let avoid = [0, 1, 0, 2, 0, 4, 0, 7][s % 8];
            let from = match limited.len() {
                n if n > 0 && s % 4 == 1 => limited[key() as usize % n],
                _ => key(),
            };
            // Trucks of every size, from a van to an oversized load.
            let mut share = || random(&mut seed) as f64 / u64::MAX as f64;
            let vehicle = if p == Profile::Truck {
                let weight = 1.0 + 50.0 * share();
                Vehicle {
                    height: Some(1.8 + 3.5 * share()),
                    width: Some(1.8 + 2.0 * share()),
                    length: Some(5.0 + 20.0 * share()),
                    weight: Some(weight),
                    axle_load: Some(weight * (0.2 + 0.4 * share())),
                    hazmat: share() < 0.3,
                }
            } else {
                Vehicle::default()
            };
            let mut key = || keys[(random(&mut seed) % keys.len() as u64) as usize];
            let tree = reference.tree(from, avoid, vehicle);
            for t in 0..targets {
                let to = if t % 2 == 1 && !limited.is_empty() {
                    limited[key() as usize % limited.len()]
                } else {
                    key()
                };
                let want = reference.cost(&tree, to);
                let got = check::file_cost(&router, p, (avoid, vehicle), from, to)?;
                if p == Profile::Truck {
                    let any = check::file_cost(&router, p, (avoid, tiny), from, to)?;
                    changed.fetch_add(u64::from(any != got), Relaxed);
                }
                if got != want {
                    wrong.fetch_add(1, Relaxed);
                    eprintln!("{p:?} {from} → {to} avoid {avoid}: {got:?}, expected {want:?}");
                } else if want.is_none() {
                    unreachable.fetch_add(1, Relaxed);
                } else {
                    same.fetch_add(1, Relaxed);
                }
            }
            Ok::<_, routing::RouteError>(())
        })?;
        wrong_total += wrong.load(Relaxed);
        println!(
            "{:8} {} pairs: {} equal, {} unreachable in both, {} different",
            p.name(),
            sources * targets,
            same.load(Relaxed),
            unreachable.load(Relaxed),
            wrong.load(Relaxed),
        );
        if p == Profile::Truck {
            println!(
                "         {} answers depend on the size",
                changed.load(Relaxed)
            );
        }
    }
    anyhow::ensure!(wrong_total == 0, "the hierarchy is wrong");
    Ok(())
}
