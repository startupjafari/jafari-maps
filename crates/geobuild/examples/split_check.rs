//! Compares extracts cut by `jmaps world split --poly` with what a simple
//! program finds that holds everything in memory.
//!
//! The place of a member that is not in the source is unknown to both; the
//! split takes the neighbour's by id. A relation too many is accepted only if
//! it has such a member, or a relation like that; their number is shown.
//!
//! `split_check <source.osm.pbf> <directory of .poly> <directory of extracts>`

use anyhow::{Context, Result, ensure};
use geobuild::territory::{contains, parse_poly};
use geocore::BBox;
use geosource::pbf::{MemberKind, PbfFile, Want};
use rayon::prelude::*;
use std::collections::HashSet;
use std::path::Path;

fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [source, polys, extracts] = &a[..] else {
        anyhow::bail!("source, outlines, extracts");
    };
    let source = PbfFile::open(Path::new(source))?;
    let mut names: Vec<String> = std::fs::read_dir(polys)?
        .filter_map(|e| {
            Some(
                e.ok()?
                    .file_name()
                    .to_str()?
                    .strip_suffix(".poly")?
                    .to_owned(),
            )
        })
        .collect();
    names.sort();
    let mut there: [Vec<i64>; 3] = Default::default();
    source.for_each_ordered(Want::ALL, |b| {
        there[0].extend(b.nodes.iter().map(|n| n.id));
        there[1].extend(b.ways.iter().map(|w| w.id));
        there[2].extend(b.relations.iter().map(|r| r.id));
        Ok(())
    })?;
    let absent = |m: &geosource::pbf::Member| {
        let ids = match m.kind {
            MemberKind::Node => &there[0],
            MemberKind::Way => &there[1],
            MemberKind::Relation => return false,
        };
        ids.binary_search(&m.id).is_err()
    };
    for name in names {
        let text = std::fs::read_to_string(Path::new(polys).join(format!("{name}.poly")))?;
        let outline = parse_poly(&text)?;
        let mut bbox = BBox::EMPTY;
        for p in &outline {
            bbox.union(&BBox::of(p.outer.iter().copied()));
        }
        let inside = source.map_reduce(
            Want::NODES,
            Vec::new,
            |mut v: Vec<i64>, b| {
                let here = |n: &&geosource::pbf::Node| {
                    bbox.contains(n.coord) && contains(&outline, n.coord)
                };
                v.extend(b.nodes.iter().filter(here).map(|n| n.id));
                v
            },
            join,
        )?;
        let inside: HashSet<i64> = inside.into_iter().collect();
        let direct = source.map_reduce(
            Want::WAYS,
            Vec::new,
            |mut v: Vec<i64>, b| {
                let here =
                    |w: &&geosource::pbf::Way| b.way_refs(w).iter().any(|r| inside.contains(r));
                v.extend(b.ways.iter().filter(here).map(|w| w.id));
                v
            },
            join,
        )?;
        let direct: HashSet<i64> = direct.into_iter().collect();
        let (mut whole, mut relations) = (direct.clone(), HashSet::new());
        let mut areas = 0;
        loop {
            let before = relations.len();
            source.for_each_ordered(Want::RELATIONS, |b| {
                for r in &b.relations {
                    let has = |m: &geosource::pbf::Member| match m.kind {
                        MemberKind::Node => inside.contains(&m.id),
                        MemberKind::Way => direct.contains(&m.id),
                        MemberKind::Relation => relations.contains(&m.id),
                    };
                    let ways = || b.members(r).iter().filter(|m| m.kind == MemberKind::Way);
                    let t = b.relation_tags(r);
                    if b.members(r).iter().any(has)
                        && relations.insert(r.id)
                        && t.get("type") == Some("multipolygon")
                        && !matches!(t.get("place"), Some("continent" | "ocean"))
                        && ways().any(|m| direct.contains(&m.id))
                    {
                        areas += 1;
                        whole.extend(ways().map(|m| m.id));
                    }
                }
                Ok(())
            })?;
            if relations.len() == before {
                break;
            }
        }
        let (ways, needed) = source.map_reduce(
            Want::WAYS,
            Default::default,
            |(mut w, mut n): (Vec<i64>, Vec<i64>), b| {
                for x in b.ways.iter().filter(|x| whole.contains(&x.id)) {
                    w.push(x.id);
                    n.extend(b.way_refs(x));
                }
                (w, n)
            },
            |a, b| (join(a.0, b.0), join(a.1, b.1)),
        )?;
        let mut nodes = inside;
        nodes.extend(needed);
        let before = nodes.len();
        nodes.retain(|n| there[0].binary_search(n).is_ok());
        let missing = before - nodes.len();

        let file = std::fs::read_dir(extracts)?
            .filter_map(|e| Some(e.ok()?.path()))
            .find(|p| {
                let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                n.starts_with(&format!("{name}-")) && n.ends_with(".osm.pbf")
            })
            .with_context(|| format!("no extract {name}"))?;
        let mut got: [Vec<i64>; 3] = Default::default();
        PbfFile::open(&file)?.for_each_ordered(Want::ALL, |b| {
            got[0].extend(b.nodes.iter().map(|n| n.id));
            got[1].extend(b.ways.iter().map(|w| w.id));
            got[2].extend(b.relations.iter().map(|r| r.id));
            Ok(())
        })?;
        let ways: HashSet<i64> = ways.into_iter().collect();
        let mut unknown = relations.clone();
        loop {
            let before = unknown.len();
            source.for_each_ordered(Want::RELATIONS, |b| {
                for r in &b.relations {
                    let of = |m: &geosource::pbf::Member| {
                        absent(m) || m.kind == MemberKind::Relation && unknown.contains(&m.id)
                    };
                    if b.members(r).iter().any(of) {
                        unknown.insert(r.id);
                    }
                }
                Ok(())
            })?;
            if unknown.len() == before {
                break;
            }
        }
        let extra = got[2].iter().filter(|r| !relations.contains(r)).count();
        got[2].retain(|r| relations.contains(r) || !unknown.contains(r));
        for (kind, got, want) in [
            ("nodes", &got[0], &nodes),
            ("ways", &got[1], &ways),
            ("relations", &got[2], &relations),
        ] {
            ensure!(
                got.is_sorted_by(|a, b| a < b),
                "{name}: {kind} out of order or twice"
            );
            let more = got.par_iter().filter(|id| !want.contains(id)).count();
            ensure!(
                more == 0 && got.len() == want.len(),
                "{name}: {kind}: {} instead of {}, {more} too many",
                got.len(),
                want.len()
            );
        }
        println!(
            "{name}: the same {} nodes ({missing} are not in the source), {} ways, {} relations, \
             {areas} whole areas; {extra} more relations with members that are not in the source",
            got[0].len(),
            got[1].len(),
            got[2].len()
        );
    }
    Ok(())
}

fn join(mut a: Vec<i64>, b: Vec<i64>) -> Vec<i64> {
    a.extend(b);
    a
}
