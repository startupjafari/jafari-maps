//! `fetch_overture DATA REGION KIND`: only the size of a country, nothing is
//! saved. `fetch_overture DATA NAME KIND WEST SOUTH EAST NORTH [save]`: the
//! size of a box; with `save` it is downloaded as NAME. KIND is `place`, `address` or `building`.
use geosource::overture::{Kind, fetch};
use geosource::{cells, registry};
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().collect();
    let (data, client) = (Path::new(&a[1]), geosource::fetch::Client::default());
    let kind = Kind::by_name(&a[3]).ok_or("unknown kind")?;
    let release = fetch::latest(&client)?;
    if a.len() == 4 {
        let region = registry::region(&a[2]).ok_or("unknown region")?;
        let outlines = geosource::fetch::plan_natural_earth().dir(data);
        let area = cells::boxes_of(region, &outlines)?;
        let s = fetch::plan(&client, &release, kind, &area)?;
        println!("release {release}: {} rows, {} bytes", s.rows, s.bytes);
        return Ok(());
    }
    let mut area = [0.0; 4];
    for (o, v) in area.iter_mut().zip(&a[4..]) {
        *o = v.parse()?;
    }
    let s = fetch::plan(&client, &release, kind, &[area])?;
    println!("release {release}: {} rows, {} bytes", s.rows, s.bytes);
    if a.get(8).is_none_or(|v| v != "save") {
        return Ok(());
    }
    let dir = fetch::download(&client, &s, &a[2], data, None, &|_, _| {})?;
    println!("{}", dir.display());
    Ok(())
}
