//! Lists the administrative units of an extract, one in a line: the relation,
//! the area in km², a point inside, the unit of level 4 around it, the tags.
//! `crates/dataengine/src/statistics/regions.tsv` was checked against it.
//!
//! `cargo run -p geobuild --example regions -- <extract.osm.pbf> <features.jgf>`

use geocore::{Coord, Geometry, Polygon, SourceKind, geodesy::ring_area};
use geosource::pbf::{PbfFile, Want};
use std::collections::BTreeMap;

/// Where a parallel crosses the outlines, ascending.
fn crossings(p: &Polygon, lat: i32) -> Vec<f64> {
    let mut x = Vec::new();
    for ring in std::iter::once(&p.outer).chain(&p.holes) {
        for (i, a) in ring.iter().enumerate() {
            let b = &ring[(i + 1) % ring.len()];
            if (a.lat > lat) != (b.lat > lat) {
                let t = f64::from(lat - a.lat) / (f64::from(b.lat) - f64::from(a.lat));
                x.push(f64::from(a.lon) + t * (f64::from(b.lon) - f64::from(a.lon)));
            }
        }
    }
    x.sort_by(f64::total_cmp);
    x
}

/// The middle of the widest place, looked for on 31 parallels.
fn inside(polygons: &[Polygon]) -> Option<Coord> {
    let g = Geometry::Polygons(polygons.to_vec()).bbox();
    let mut best = (0.0, None);
    for i in 1..32 {
        let step = (i64::from(g.max.lat) - i64::from(g.min.lat)) * i / 32;
        let lat = (i64::from(g.min.lat) + step) as i32;
        // Towards the edges in the north and south a wide place is a thin one.
        let deep = i.min(32 - i) as f64 / 16.0;
        for p in polygons {
            for s in crossings(p, lat).as_chunks::<2>().0 {
                let width = (s[1] - s[0]) * deep.sqrt();
                if width > best.0 {
                    best = (width, Some(Coord::new(((s[0] + s[1]) / 2.0) as i32, lat)));
                }
            }
        }
    }
    best.1
}

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let (Some(pbf), Some(features)) = (args.next(), args.next()) else {
        anyhow::bail!("give an extract and a feature file");
    };
    let mut units: BTreeMap<u64, (String, Vec<String>)> = BTreeMap::new();
    PbfFile::open(pbf.as_ref())?.for_each_ordered(Want::RELATIONS, |b| {
        for r in &b.relations {
            let t = b.relation_tags(r);
            let level = t.get("admin_level").unwrap_or("");
            let wanted = ["4", "5", "6", "7", "8"].contains(&level);
            if wanted && t.get("boundary") == Some("administrative") {
                let all = t.iter().map(|(k, v)| format!("{k}={v}")).collect();
                units.insert(r.id as u64, (level.to_owned(), all));
            }
        }
        Ok(())
    })?;
    let file = geoformat::features::FeatureFile::open(features.as_ref())?;
    let mut shapes: BTreeMap<u64, Vec<Polygon>> = BTreeMap::new();
    for i in 0..file.block_count()? {
        for f in file.block(i)? {
            let id = f.id.source_id();
            if f.id.kind() == SourceKind::Relation
                && units.contains_key(&id)
                && let Geometry::Polygons(p) = f.geometry
            {
                shapes.insert(id, p);
            }
        }
    }
    for (id, (_, tags)) in &units {
        let Some(shape) = shapes.get(id) else {
            continue;
        };
        let ring = |r: &Vec<Coord>| ring_area(r).abs();
        let whole = |p: &Polygon| ring(&p.outer) - p.holes.iter().map(ring).sum::<f64>();
        let area = shape.iter().map(whole).sum::<f64>() / 1e6;
        let Some(at) = inside(shape) else { continue };
        let around = shapes.iter().find(|(other, s)| {
            let odd = |p: &Polygon| {
                let n = crossings(p, at.lat);
                n.iter().filter(|x| **x < f64::from(at.lon)).count() % 2 == 1
            };
            units[other].0 == "4" && s.iter().any(odd)
        });
        let around = around.map_or(0, |(id, _)| *id);
        let (lon, lat) = (at.lon_deg(), at.lat_deg());
        let tags = tags.join("\t");
        println!("{id}\t{area:.1}\t{lon:.4}\t{lat:.4}\t{around}\t{tags}");
    }
    Ok(())
}
