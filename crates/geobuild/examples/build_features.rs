//! `cargo run --release -p geobuild --example build_features -- PBF OUT`
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let last = std::sync::Mutex::new(String::new());
    let stats = geobuild::build_features(a[1].as_ref(), a[2].as_ref(), "{}", &|step, f| {
        let mut l = last.lock().unwrap();
        if *l != step {
            eprintln!("{:5.1}% {step}", f * 100.0);
            *l = step.into();
        }
    })?;
    println!("{}", serde_json::to_string_pretty(&stats)?);
    Ok(())
}
