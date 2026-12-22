//! Prints `features.jgf` as text, one object per line: id, class, longitude,
//! latitude, attributes. The expected answers of `tests/data/queries.tsv`
//! come from this listing, not from the search itself.
use std::io::Write;

fn main() -> anyhow::Result<()> {
    let path = std::env::args().nth(1).unwrap_or_default();
    let file = geoformat::features::FeatureFile::open(path.as_ref())?;
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    for i in 0..file.block_count()? {
        for f in file.block(i)? {
            if !f.attrs.iter().any(|(k, _)| {
                k == "name" || k.starts_with("name:") || k == "addr:housenumber" || k == "brand"
            }) && f.class.layer() != Some(geocore::Layer::Poi)
            {
                continue;
            }
            let k = b"nwro"[f.id.kind() as usize] as char;
            let c = f.geometry.bbox().center();
            let class = f.class.info().map_or("?", |i| i.name);
            write!(
                out,
                "{k}{}\t{class}\t{:.7}\t{:.7}",
                f.id.source_id(),
                c.lon_deg(),
                c.lat_deg()
            )?;
            for (k, v) in f.attrs.iter() {
                write!(out, "\t{k}={}", v.replace(['\t', '\n'], " "))?;
            }
            writeln!(out)?;
        }
    }
    Ok(())
}
