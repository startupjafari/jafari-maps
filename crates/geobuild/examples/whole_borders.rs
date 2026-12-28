//! Borders of regions that lie in several extracts: each has only the ways of
//! its own part, and no map has the region as a whole.
//!
//! `cargo run --release -p geobuild --example whole_borders -- <directory with
//! *.osm.pbf> <units.tsv of world_units> <relation>,<relation>... > borders.jsonl`
//!
//! A line is `[relation, [[outer, hole, ...], ...]]` in units of 1e-7 degree.

use geobuild::rings;
use geocore::Coord;
use geosource::pbf::{MemberKind, Want, parse_blob, write::frame};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::File;
use std::os::unix::fs::FileExt as _;
use std::path::Path;

struct Blob {
    at: u64,
    len: usize,
    ids: (i64, i64),
}

/// Blobs of nodes, ways and relations: in this order, and by ids in each.
struct Extract {
    file: File,
    kinds: [Vec<Blob>; 3],
}

impl Extract {
    fn open(path: &Path) -> anyhow::Result<Self> {
        let file = File::open(path)?;
        let size = file.metadata()?.len();
        let (mut at, mut kind, mut last) = (0, 0, i64::MIN);
        let mut kinds = [const { Vec::new() }; 3];
        while at < size {
            let mut head = [0; 128];
            let n = file.read_at(&mut head, at)?;
            let f = frame(&head[..n])?.ok_or_else(|| anyhow::anyhow!("a long header"))?;
            if f.data {
                let ids = f
                    .ids
                    .ok_or_else(|| anyhow::anyhow!("not made by `world split`"))?;
                if ids.0 <= last {
                    kind += 1;
                }
                last = ids.1;
                let blob = Blob {
                    at: at + f.blob.start as u64,
                    len: f.blob.len(),
                    ids,
                };
                let list = kinds.get_mut(kind);
                list.ok_or_else(|| anyhow::anyhow!("blocks are not sorted"))?
                    .push(blob);
            }
            at += f.blob.end as u64;
        }
        Ok(Self { file, kinds })
    }

    /// The blocks that may have any of these.
    fn blocks(
        &self,
        kind: usize,
        ids: &BTreeSet<i64>,
        mut each: impl FnMut(geosource::pbf::Block),
    ) -> anyhow::Result<()> {
        let want = [Want::NODES, Want::WAYS, Want::RELATIONS][kind];
        for b in &self.kinds[kind] {
            if ids.range(b.ids.0..=b.ids.1).next().is_some() {
                let mut raw = vec![0; b.len];
                self.file.read_exact_at(&mut raw, b.at)?;
                each(parse_blob(&raw, want)?);
            }
        }
        Ok(())
    }
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [dir, units, ids] = args.as_slice() else {
        anyhow::bail!("give a directory, units and relations");
    };
    let wanted: BTreeSet<i64> = ids.split(',').map(str::parse).collect::<Result<_, _>>()?;
    let mut places: BTreeMap<String, BTreeSet<i64>> = BTreeMap::new();
    for l in std::fs::read_to_string(units)?.lines() {
        let mut f = l.split('\t');
        if let (Some(extract), Some(Ok(id))) = (f.next(), f.next().map(str::parse))
            && wanted.contains(&id)
        {
            places.entry(extract.to_owned()).or_default().insert(id);
        }
    }
    let mut members: BTreeMap<i64, HashSet<i64>> = BTreeMap::new();
    let mut ways: HashMap<i64, Vec<Coord>> = HashMap::new();
    let files: Vec<_> = std::fs::read_dir(dir)?
        .filter_map(|e| Some(e.ok()?.path()))
        .collect();
    for (extract, ids) in places {
        let start = std::time::Instant::now();
        let is = |p: &&std::path::PathBuf| {
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            let name = name
                .strip_suffix(".osm.pbf")
                .and_then(|n| n.rsplit_once('-'));
            name.is_some_and(|n| n.0 == extract)
        };
        let path = files.iter().find(is);
        let e = Extract::open(path.ok_or_else(|| anyhow::anyhow!("no {extract}"))?)?;
        let mut need = BTreeSet::new();
        e.blocks(2, &ids, |b| {
            for r in b.relations.iter().filter(|r| ids.contains(&r.id)) {
                for m in b.members(r) {
                    let border = matches!(b.role(m), "outer" | "inner" | "");
                    if m.kind == MemberKind::Way && border {
                        members.entry(r.id).or_default().insert(m.id);
                        if !ways.contains_key(&m.id) {
                            need.insert(m.id);
                        }
                    }
                }
            }
        })?;
        let mut refs: HashMap<i64, Vec<i64>> = HashMap::new();
        e.blocks(1, &need, |b| {
            for w in b.ways.iter().filter(|w| need.contains(&w.id)) {
                refs.insert(w.id, b.way_refs(w).to_vec());
            }
        })?;
        let points: BTreeSet<i64> = refs.values().flatten().copied().collect();
        let mut at: HashMap<i64, Coord> = HashMap::with_capacity(points.len());
        e.blocks(0, &points, |b| {
            for n in b.nodes.iter().filter(|n| points.contains(&n.id)) {
                at.insert(n.id, n.coord);
            }
        })?;
        let found = refs.len();
        for (id, r) in refs {
            // Without one of its points a way would cut a corner.
            if let Some(w) = r.iter().map(|n| at.get(n).copied()).collect() {
                ways.insert(id, w);
            }
        }
        eprintln!(
            "{extract}: {found} of {} ways, {:.0} s",
            need.len(),
            start.elapsed().as_secs_f32()
        );
    }
    for (id, list) in members {
        let mut own: Vec<Vec<Coord>> = list.iter().filter_map(|w| ways.get(w).cloned()).collect();
        let none = list.len() - own.len();
        own.extend(rings::seams(&own));
        let (loops, open) = rings::join(&own);
        if open > 0 || loops.is_empty() {
            eprintln!(
                "r{id}: not closed, {open} ways are left, {none} of {} are nowhere",
                list.len()
            );
            continue;
        }
        let ring = |r: &Vec<Coord>| -> Vec<[i32; 2]> { r.iter().map(|c| [c.lon, c.lat]).collect() };
        let shape: Vec<Vec<_>> = rings::nest(loops)
            .iter()
            .map(|p| {
                std::iter::once(&p.outer)
                    .chain(&p.holes)
                    .map(ring)
                    .collect()
            })
            .collect();
        println!("{}", serde_json::to_string(&(id, shape))?);
    }
    Ok(())
}
