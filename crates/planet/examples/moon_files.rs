//! Writes `orbits.json` and `ephemeris.json` out of the kernels, to look at it without a whole
//! build: `cargo run -p planet --example moon_files -- <sources> <out>`.

use anyhow::{Context, Result};
use planet::ephemeris::{self, Kernels, orbits};
use std::path::PathBuf;

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let sources = args.next().context("directory of the sources")?;
    let out = args.next().context("directory for the files")?;
    let read = |n: &str| std::fs::read(sources.join(n)).context(n.to_owned());
    let kernels = Kernels::read(
        &read("naif-kernels/de440s.bsp")?,
        &read("naif-orientation/moon_pa_de440_200625.bpc")?,
    )?;
    let tracks = orbits::read(&sources.join("horizons"), &kernels)?;
    let value = ephemeris::build(&kernels, &tracks)?;
    println!("{}", value["error"]);
    for t in &tracks {
        println!("{} ±{} km", t["id"], t["error_km"]);
    }
    // The recipe of a dataset takes the orbits from this file.
    std::fs::write(out.join("orbits.json"), serde_json::to_vec(&tracks)?)?;
    std::fs::write(out.join("ephemeris.json"), serde_json::to_vec(&value)?)?;
    Ok(())
}
