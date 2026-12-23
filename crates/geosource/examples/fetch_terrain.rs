//! `fetch_terrain DATA REGION`: only the plan of a country, nothing is saved.
//! `fetch_terrain DATA NAME WEST,SOUTH …`: downloads single cells as NAME.
use geosource::{fetch, registry};
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().collect();
    let (data, client) = (Path::new(&a[1]), fetch::Client::default());
    if a.len() == 3 {
        let region = registry::region(&a[2]).ok_or("unknown region")?;
        let outlines = fetch::plan_natural_earth().dir(data);
        let (plan, missing) = fetch::plan_terrain(&client, region, &outlines)?;
        for f in &plan.files {
            println!("{} {}", f.bytes, f.name);
        }
        println!(
            "version {}, {} files, {} bytes, {missing} cells without data",
            plan.version,
            plan.files.len(),
            plan.bytes()
        );
        return Ok(());
    }
    let mut cells = Vec::new();
    for c in &a[3..] {
        let (w, s) = c.split_once(',').ok_or("WEST,SOUTH")?;
        cells.push((w.parse()?, s.parse()?));
    }
    let (plan, _) = fetch::plan_cells(&client, registry::COPERNICUS_DEM_URL, &a[2], &cells)?;
    println!("version {}, {} bytes", plan.version, plan.bytes());
    let dir = fetch::download(&client, &plan, data, None, &|_, _| {})?;
    println!("{}", dir.display());
    Ok(())
}
