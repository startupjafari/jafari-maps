//! `cargo run --release -p geosource --example fetch -- DATA REGION|naturalearth`
//! Downloads a small region; larger ones are only announced.
use geosource::{fetch, registry};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().collect();
    let client = fetch::Client::default();
    let plan = if a[2] == "naturalearth" {
        fetch::plan_natural_earth()
    } else {
        fetch::plan_region(&client, registry::region(&a[2]).ok_or("unknown region")?)?
    };
    println!("{} {}: {} bytes", plan.region, plan.version, plan.bytes());
    let dir = fetch::download(&client, &plan, a[1].as_ref(), None, &|_, _| {})?;
    println!("{}", dir.display());
    Ok(())
}
