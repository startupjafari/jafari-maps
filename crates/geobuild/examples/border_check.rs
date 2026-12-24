//! What the borders of countries are made of in a PBF file, ring by ring:
//! `cargo run -p geobuild --example border_check -- FILE [ADMIN_LEVEL…]`.
use geobuild::rings;
use geocore::{BBox, Coord};
use geosource::pbf::{MemberKind, PbfFile, Want};
use std::collections::{HashMap, HashSet};

type Relation = (i64, String, Vec<(i64, String)>);

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let levels = if args.len() > 1 {
        args[1..].to_vec()
    } else {
        vec!["2".into()]
    };
    let pbf = PbfFile::open(args[0].as_ref())?;
    let mut rels: Vec<Relation> = Vec::new();
    pbf.for_each_ordered(Want::RELATIONS, |b| {
        for r in &b.relations {
            let t = b.relation_tags(r);
            let level = t.get("admin_level").unwrap_or_default();
            if t.get("boundary") == Some("administrative") && levels.iter().any(|l| l == level) {
                let ways = b.members(r).iter().filter(|m| m.kind == MemberKind::Way);
                let list = ways.map(|m| (m.id, b.role(m).to_owned())).collect();
                let name = t.get("name:en").or(t.get("name")).unwrap_or_default();
                rels.push((r.id, name.to_owned(), list));
            }
        }
        Ok(())
    })?;
    let wanted: HashSet<i64> = rels.iter().flat_map(|r| &r.2).map(|m| m.0).collect();
    let mut refs: HashMap<i64, Vec<i64>> = HashMap::new();
    pbf.for_each_ordered(Want::WAYS, |b| {
        for w in b.ways.iter().filter(|w| wanted.contains(&w.id)) {
            refs.insert(w.id, b.way_refs(w).to_vec());
        }
        Ok(())
    })?;
    let points: HashSet<i64> = refs.values().flatten().copied().collect();
    let mut at: HashMap<i64, Coord> = HashMap::new();
    pbf.for_each_ordered(Want::NODES, |b| {
        let here = b.nodes.iter().filter(|n| points.contains(&n.id));
        at.extend(here.map(|n| (n.id, n.coord)));
        Ok(())
    })?;
    let box_of = |r: &[Coord]| {
        let b = BBox::of(r.iter().copied());
        [b.min.lon, b.min.lat, b.max.lon, b.max.lat].map(|v| f64::from(v) / 1e7)
    };
    for (id, name, members) in rels {
        let ids: Vec<i64> = members.iter().map(|m| m.0).collect();
        let here: Vec<i64> = ids
            .iter()
            .copied()
            .filter(|i| refs.contains_key(i))
            .collect();
        let line = |i: &i64| refs[i].iter().filter_map(|n| at.get(n).copied()).collect();
        let ways: Vec<Vec<Coord>> = here.iter().map(line).collect();
        let (_, left) = rings::join(&ways);
        let (loops, still) = rings::join(&[ways.clone(), rings::seams(&ways)].concat());
        println!(
            "r{id} {name}: {} of {} ways, {} rings, {left} left, {still} after closing at 180°",
            here.len(),
            ids.len(),
            loops.len()
        );
        // Ends that are not met by another way.
        let mut ends: HashMap<Coord, Vec<i64>> = HashMap::new();
        for (w, i) in ways.iter().zip(&here) {
            if let (Some(a), Some(b)) = (w.first(), w.last())
                && a != b
            {
                ends.entry(*a).or_default().push(*i);
                ends.entry(*b).or_default().push(*i);
            }
        }
        let mut open: Vec<_> = ends.iter().filter(|e| e.1.len() % 2 == 1).collect();
        open.sort();
        for (c, w) in open.iter().take(12) {
            println!(
                "  open end {:.7} {:.7} ways {w:?}",
                c.lon_deg(),
                c.lat_deg()
            );
        }
        let polys = rings::nest(loops);
        for p in polys
            .iter()
            .filter(|p| box_of(&p.outer)[0] <= -170.0 || box_of(&p.outer)[2] >= 170.0)
            .take(12)
        {
            println!(
                "  ring {:?} of {} points, {} holes",
                box_of(&p.outer),
                p.outer.len(),
                p.holes.len()
            );
        }
    }
    Ok(())
}
