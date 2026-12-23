//! `build_terrain <directory with .tif> <out.jgf> [max_zoom] [step_cm] [zstd level]`
use geobuild::terrain::{self, TerrainOptions};
use geosource::registry::COPERNICUS_DEM as DEM;

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    anyhow::ensure!(
        a.len() > 2,
        "arguments: DIR OUT [MAX_ZOOM] [STEP_CM] [LEVEL]"
    );
    let mut opts = TerrainOptions {
        meta: serde_json::json!({ "id": "sample", "attribution": DEM.attribution, "notice": DEM.notice })
            .to_string(),
        ..Default::default()
    };
    if let Some(v) = a.get(3) {
        opts.max_zoom = v.parse()?;
    }
    if let Some(v) = a.get(4) {
        opts.step_cm = v.parse()?;
    }
    if let Some(v) = a.get(5) {
        opts.level = v.parse()?;
    }
    let out = a[2].as_ref();
    let stats = terrain::build(a[1].as_ref(), out, &opts, &|_, _| {})?;
    terrain::verify(out)?;
    println!("{}", serde_json::to_string_pretty(&stats)?);
    Ok(())
}
