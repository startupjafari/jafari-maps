//! Lists the administrative units of many extracts, one in a line: the
//! extract, the relation and the tags that say what it is.
//! `crates/dataengine/src/statistics/world.tsv` is made from it.
//!
//! `cargo run -p geobuild --example world_units -- <directory with *.osm.pbf>`

use geosource::pbf::{Block, Want, parse_blob};
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::path::Path;

const KEPT: [&str; 12] = [
    "admin_level",
    "ISO3166-2",
    "ISO3166-1",
    "wikidata",
    "name",
    "name:kk",
    "name:ru",
    "name:en",
    "int_name",
    "ref:nuts",
    "ref:nuts:2",
    "ref:nuts:1",
];

/// Blocks with relations. They are at the end of an extract, and the rest of
/// it, tens of gigabytes of all countries, is not read.
fn tail(path: &Path) -> anyhow::Result<Vec<Block>> {
    const NAME: &[u8] = b"\x0a\x07OSMData";
    let mut file = std::fs::File::open(path)?;
    let size = file.metadata()?.len();
    let mut take = size.div_ceil(25).max(8 << 20);
    loop {
        let from = size.saturating_sub(take);
        file.seek(SeekFrom::Start(from))?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        let first = bytes.windows(NAME.len()).position(|w| w == NAME);
        let first = first.and_then(|i| i.checked_sub(4));
        let mut at = first.ok_or_else(|| anyhow::anyhow!("no blocks"))?;
        let (mut all, mut whole) = (Vec::new(), from == 0);
        while at + 4 < bytes.len() {
            let head = u32::from_be_bytes(bytes[at..at + 4].try_into()?) as usize;
            let head_end = at + 4 + head;
            // The name, perhaps the ids inside, the size of the blob.
            let mut field = at + 4 + NAME.len();
            if bytes[field] == 0x12 {
                field += 2 + usize::from(bytes[field + 1]);
            }
            anyhow::ensure!(bytes[field] == 0x18, "a block without a size");
            let mut len = 0usize;
            for (i, b) in bytes[field + 1..head_end].iter().enumerate() {
                len |= usize::from(b & 0x7f) << (7 * i);
            }
            let b = parse_blob(&bytes[head_end..head_end + len], Want::RELATIONS)?;
            if b.relations.is_empty() {
                whole = true;
            } else {
                all.push(b);
            }
            at = head_end + len;
        }
        if whole {
            return Ok(all);
        }
        take *= 3;
    }
}

fn main() -> anyhow::Result<()> {
    let Some(dir) = std::env::args().nth(1) else {
        anyhow::bail!("give a directory with extracts");
    };
    let mut files: Vec<_> = std::fs::read_dir(dir)?
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.to_string_lossy().ends_with(".osm.pbf"))
        .collect();
    files.sort();
    let out = std::io::stdout();
    for f in files {
        let name = f.file_name().unwrap_or_default().to_string_lossy();
        let id = name.trim_end_matches(".osm.pbf");
        let id = id.rsplit_once('-').map_or(id, |x| x.0);
        let mut lines = Vec::new();
        for b in &tail(&f)? {
            for r in &b.relations {
                let t = b.relation_tags(r);
                let level = t.get("admin_level").unwrap_or("");
                let wanted = ["3", "4", "5", "6", "7", "8"].contains(&level)
                    && (level <= "6" || t.get("ISO3166-2").is_some());
                if wanted && t.get("boundary") == Some("administrative") {
                    let tags = KEPT.map(|k| t.get(k).unwrap_or("").replace(['\t', '\n'], " "));
                    lines.push(format!("{id}\t{}\t{}", r.id, tags.join("\t")));
                }
            }
        }
        let mut out = out.lock();
        for l in lines {
            writeln!(out, "{l}")?;
        }
        eprintln!("{id}");
    }
    Ok(())
}
