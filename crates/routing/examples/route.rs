//! `cargo run --release -p routing --example route -- graph.jgf '{"profile":"car","points":[[76.95,43.24],[71.43,51.13]]}'`
//! prints the instructions, or the whole answer with a third argument `json`.
fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [graph, request, rest @ ..] = &args[..] else {
        anyhow::bail!("usage: route graph.jgf REQUEST.json-text [json]");
    };
    let router = routing::Router::open(graph.as_ref())?;
    let request: routing::RouteRequest = serde_json::from_str(request)?;
    let t = std::time::Instant::now();
    let answer = router.route(&request)?;
    eprintln!("{:.2} ms", t.elapsed().as_secs_f64() * 1000.0);
    if !rest.is_empty() {
        println!("{}", serde_json::to_string(&answer)?);
        return Ok(());
    }
    for w in &answer.waypoints {
        println!("• {:?} {} ({} m)", w.position, w.name, w.distance);
    }
    for r in &answer.routes {
        println!(
            "== {:.1} km, {:.0} min",
            r.distance / 1000.0,
            r.duration / 60.0
        );
        for s in r.legs.iter().flat_map(|l| &l.steps) {
            println!("{:9.0} m  {:?} — {}", s.distance, s.maneuver, s.instruction);
        }
    }
    Ok(())
}
