//! `cargo run --release -p geobuild --example build_world -- NATURAL_EARTH_DIR OUT`
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let stats =
        geobuild::world::build(a[1].as_ref(), a[2].as_ref(), "{}", &|s, _| eprintln!("{s}"))?;
    println!("{}", serde_json::to_string_pretty(&stats)?);
    Ok(())
}
