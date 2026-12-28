//! Data of a dataset for other programs, and theirs for us:
//!
//! ```text
//! exchange cog <dataset> <width> <out.tif>              heights of the whole body
//! exchange cog <dataset>:<layer> <width> <out.tif>      numbers of a layer
//! exchange 3dtiles <dataset> <w,s,e,n> <levels> <out.zip>
//! exchange mbtiles <in.pmtiles> <out.mbtiles>
//! exchange pmtiles <in.mbtiles> <out.pmtiles>
//! exchange check <file> [body]
//! ```

use geocore::{Body, Frame};
use serde_json::Value;
use std::path::{Path, PathBuf};
use tilepack::grid::Grids;
use tilepack::{Error, Result, cog, mbtiles, pmtiles, tiles3d};

fn read(path: &Path) -> Result<Value> {
    serde_json::from_slice(&std::fs::read(path)?).map_err(|_| Error::Damaged("JSON"))
}

/// Heights of a dataset directory, or of `directory:layer`.
fn grids(from: &str) -> Result<Grids> {
    let (dir, mut layer) = from
        .rsplit_once(':')
        .map_or((from, None), |(d, l)| (d, Some(l)));
    let dir = Path::new(dir);
    let manifest = read(&dir.join("manifest.json"))?;
    let body = manifest["body"].as_str().unwrap_or("earth");
    let body = Body::by_id(body).ok_or(Error::Unsupported("the body"))?;
    let mut scale = (1.0, 0.0);
    if let Some(id) = layer {
        let all = read(&dir.join("layers.json"))?;
        let of = |l: &&Value| l["id"] == id;
        let l = all.as_array().and_then(|a| a.iter().find(of));
        let v = &l.ok_or(Error::Wrong("no such layer"))?["values"];
        if !v.is_object() {
            return Err(Error::Wrong("the layer has no numbers"));
        }
        scale = (
            v["scale"].as_f64().unwrap_or(1.0),
            v["offset"].as_f64().unwrap_or(0.0),
        );
        if v["from"] == "terrain" {
            layer = None;
        }
    }
    let name = |f: Frame| match (layer, f) {
        (Some(id), f) => format!("{id}-{}.values.jgf", f.id()),
        (None, Frame::Main) => "terrain.jgf".into(),
        (None, f) => format!("terrain-{}.jgf", f.id()),
    };
    let files: Vec<(Frame, PathBuf)> = Frame::ALL.map(|f| (f, dir.join(name(f)))).into();
    let there: Vec<_> = files.iter().filter(|f| f.1.exists()).collect();
    let there: Vec<_> = there.iter().map(|f| (f.0, f.1.as_path())).collect();
    Grids::open(body, &there, scale)
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let number = |s: &str| s.parse::<usize>().map_err(|_| Error::Wrong("a number"));
    match args[..] {
        ["cog", from, width, to] => cog::write_grid(
            to.as_ref(),
            &grids(from)?,
            [-180.0, -90.0, 180.0, 90.0],
            number(width)?,
        )?,
        ["3dtiles", from, bbox, levels, to] => {
            let b: Vec<f64> = bbox.split(',').filter_map(|v| v.parse().ok()).collect();
            let b = b.try_into().map_err(|_| Error::Wrong("w,s,e,n"))?;
            let levels = number(levels)?.min(255) as u8;
            println!(
                "{:?}",
                tiles3d::export(to.as_ref(), &grids(from)?, b, levels)?
            );
        }
        ["mbtiles", from, to] => mbtiles::from_pmtiles(from.as_ref(), to.as_ref())?,
        ["pmtiles", from, to] => {
            println!("{:?}", mbtiles::to_pmtiles(from.as_ref(), to.as_ref())?);
        }
        ["check", file, ref body @ ..] => {
            let path = Path::new(file);
            let body = Body::by_id(body.first().unwrap_or(&"moon"));
            match path.extension().and_then(|e| e.to_str()) {
                Some("pmtiles") => pmtiles::Reader::open(path)?.check()?,
                Some("mbtiles") => mbtiles::Reader::open(path)?.for_each(|_, _| Ok(()))?,
                Some("tif" | "tiff") => cog::check(path, body.ok_or(Error::Wrong("the body"))?)?,
                Some("zip" | "3tz") => println!("{:?}", tiles3d::Set::open(path)?.check()?),
                _ => return Err(Error::Unsupported("this kind of file")),
            }
            println!("{file}: sound");
        }
        _ => return Err(Error::Wrong("see the head of examples/exchange.rs")),
    }
    Ok(())
}
