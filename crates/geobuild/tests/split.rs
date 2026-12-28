//! A planet cut into regions, against a slow and simple way to do the same.

use geobuild::rings;
use geobuild::split::{Cut, Options, Step, split, state};
use geocore::{Coord, Polygon};
use geosource::pbf::{self, BlockWriter, Header, MemberKind, PbfFile, Want};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

type Tagged = Vec<(&'static str, &'static str)>;

#[derive(Default)]
struct Planet {
    nodes: BTreeMap<i64, Coord>,
    ways: BTreeMap<i64, Vec<i64>>,
    relations: BTreeMap<i64, (Vec<(MemberKind, i64)>, Tagged)>,
}

struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (self.0 >> 33) % n
    }
}

fn planet() -> Planet {
    let mut r = Random(7);
    let mut p = Planet::default();
    let (mut x, mut y) = (5.0, 5.0);
    for i in 0..6000 {
        // Objects near in the list are near on the map, as in the source.
        if i % 40 == 0 {
            (x, y) = (r.below(1000) as f64 / 100.0, r.below(1000) as f64 / 100.0);
        }
        let (dx, dy) = (r.below(100) as f64 / 500.0, r.below(100) as f64 / 500.0);
        p.nodes
            .insert(10 + i * 3, Coord::from_degrees(x + dx, y + dy));
    }
    for i in 0..2500u64 {
        let near = r.below(5900);
        let n = 2 + r.below(6);
        let mut refs: Vec<i64> = (0..n)
            .map(|_| 10 + 3 * (near + r.below(60)) as i64)
            .collect();
        if i % 50 == 0 {
            refs.push(10 + 3 * r.below(6000) as i64); // far away
        }
        p.ways.insert(100 + 2 * i as i64, refs);
    }
    for i in 0..600u64 {
        let near = r.below(2400);
        let way = |r: &mut Random| (MemberKind::Way, 100 + 2 * (near + r.below(90)) as i64);
        let mut m: Vec<_> = (0..1 + r.below(5)).map(|_| way(&mut r)).collect();
        let tags: Tagged = match i % 4 {
            0 | 1 => vec![("type", "multipolygon"), ("natural", "water")],
            2 => vec![("type", "boundary"), ("name", "Шекара")],
            _ => vec![("type", "multipolygon"), ("place", "ocean")],
        };
        if i % 7 == 0 {
            m.push((MemberKind::Node, 10 + 3 * r.below(6000) as i64));
        }
        if i % 9 == 0 {
            m.push((MemberKind::Relation, 1 + 5 * r.below(600) as i64));
        }
        p.relations.insert(1 + 5 * i as i64, (m, tags));
    }
    // Members that the source does not have.
    p.ways.get_mut(&100).unwrap().push(19_000);
    p.relations
        .get_mut(&1)
        .unwrap()
        .0
        .push((MemberKind::Way, 99_999));
    p
}

fn write(p: &Planet, path: &Path) {
    let mut out = pbf::header(&Header {
        replication_timestamp: Some(1_797_206_400),
        ..Header::default()
    })
    .unwrap();
    let mut w = BlockWriter::default();
    let mut full = |w: &mut BlockWriter, n: usize, end: usize| {
        if n % 70 == 69 || n + 1 == end {
            out.extend(std::mem::take(w).finish().unwrap());
        }
    };
    for (n, (id, c)) in p.nodes.iter().enumerate() {
        let tag = [("name", "Ауыл")];
        w.node(*id, *c, tag.into_iter().filter(|_| id % 5 == 0));
        full(&mut w, n, p.nodes.len());
    }
    for (n, (id, refs)) in p.ways.iter().enumerate() {
        w.way(*id, refs, [("highway", "track")].into_iter());
        full(&mut w, n, p.ways.len());
    }
    for (n, (id, (m, tags))) in p.relations.iter().enumerate() {
        let members = m.iter().map(|m| (m.0, m.1, "outer"));
        w.relation(*id, members, tags.iter().copied());
        full(&mut w, n, p.relations.len());
    }
    std::fs::write(path, out).unwrap();
}

fn cuts() -> Vec<Cut> {
    let area = |l: &[(f64, f64)]| {
        let outer = l
            .iter()
            .map(|p| Coord::from_degrees(p.0 + 0.00037, p.1 + 0.00053))
            .collect();
        vec![Polygon {
            outer,
            holes: vec![],
        }]
    };
    let cut = |name: &str, outline, last| Cut {
        name: name.into(),
        outline,
        last,
    };
    vec![
        cut(
            "west",
            area(&[(0.5, 0.5), (4.6, 1.0), (4.1, 9.0), (0.5, 9.5)]),
            false,
        ),
        cut(
            "east",
            area(&[(4.0, 0.5), (9.0, 1.0), (9.3, 9.0), (3.9, 9.5)]),
            false,
        ),
        cut(
            "rest",
            area(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]),
            true,
        ),
        cut(
            "nothing",
            area(&[(50.0, 0.0), (51.0, 0.0), (51.0, 1.0)]),
            false,
        ),
    ]
}

type Ids = [BTreeSet<i64>; 3];

/// Everything of one region, by the rules and without any haste.
fn expected(p: &Planet, cuts: &[Cut], n: usize) -> Ids {
    let within = |c: &Cut, at: Coord| c.outline.iter().any(|q| rings::contains(q, at));
    let here = |id: &i64| {
        p.nodes.get(id).is_some_and(|c| {
            within(&cuts[n], *c) && !(cuts[n].last && cuts.iter().any(|o| !o.last && within(o, *c)))
        })
    };
    let mut nodes: BTreeSet<i64> = p.nodes.keys().copied().filter(here).collect();
    let touched = |w: &&i64| p.ways[w].iter().any(here);
    let mut ways: BTreeSet<i64> = p.ways.keys().filter(touched).copied().collect();
    let direct = ways.clone();
    for (m, tags) in p.relations.values() {
        let has = |m: &(MemberKind, i64)| m.0 == MemberKind::Way && direct.contains(&m.1);
        if tags[0].1 == "multipolygon" && tags[1].1 != "ocean" && m.iter().any(has) {
            let all = m
                .iter()
                .filter(|m| m.0 == MemberKind::Way && p.ways.contains_key(&m.1));
            ways.extend(all.map(|m| m.1));
        }
    }
    let mut relations = BTreeSet::new();
    loop {
        let before = relations.len();
        for (id, (m, _)) in &p.relations {
            let has = |m: &(MemberKind, i64)| match m.0 {
                MemberKind::Node => here(&m.1),
                MemberKind::Way => direct.contains(&m.1),
                MemberKind::Relation => relations.contains(&m.1),
            };
            if m.iter().any(has) {
                relations.insert(*id);
            }
        }
        if relations.len() == before {
            break;
        }
    }
    for w in &ways {
        nodes.extend(p.ways[w].iter().filter(|n| p.nodes.contains_key(n)));
    }
    [nodes, ways, relations]
}

fn found(p: &Planet, path: &Path) -> Ids {
    let f = PbfFile::open(path).unwrap();
    assert_eq!(f.header.replication_timestamp, Some(1_797_206_400));
    let mut out = Ids::default();
    f.for_each_ordered(Want::ALL, |b| {
        // Each kind in the order of its ids, once.
        for n in &b.nodes {
            assert!(out[0].last().is_none_or(|l| *l < n.id) && out[1].is_empty());
            out[0].insert(n.id);
            assert_eq!(n.coord, p.nodes[&n.id]);
            assert_eq!(b.node_tags(n).get("name").is_some(), n.id % 5 == 0);
        }
        for w in &b.ways {
            assert!(out[1].last().is_none_or(|l| *l < w.id) && out[2].is_empty());
            out[1].insert(w.id);
            assert_eq!(b.way_refs(w), p.ways[&w.id]);
            assert_eq!(b.way_tags(w).get("highway"), Some("track"));
        }
        for r in &b.relations {
            assert!(out[2].last().is_none_or(|l| *l < r.id));
            out[2].insert(r.id);
            let m: Vec<_> = b.members(r).iter().map(|m| (m.kind, m.id)).collect();
            assert_eq!(m, p.relations[&r.id].0);
            assert_eq!(
                b.relation_tags(r).iter().collect::<Vec<_>>(),
                p.relations[&r.id].1
            );
        }
        Ok(())
    })
    .unwrap();
    out
}

#[test]
fn every_region_has_whole_ways_and_areas_and_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let (p, cuts) = (planet(), cuts());
    let source = dir.path().join("planet.osm.pbf");
    write(&p, &source);
    let sum = geosource::fetch::md5_of(&source).unwrap();
    let options = |out: &'static str, go: &'static dyn Fn(u64) -> anyhow::Result<()>| {
        (
            dir.path().join(out),
            dir.path().join(format!("{out}-work")),
            go,
        )
    };
    let run = |(out, work, go): &(std::path::PathBuf, std::path::PathBuf, _), md5: &str| {
        split(&Options {
            planet: &source,
            out,
            work,
            version: "261214",
            cuts: &cuts,
            md5: Some(md5),
            batch: 3000,
            note_every: 6000,
            may_go_on: *go,
            log: &|_| {},
        })
    };
    let whole = options("whole", &|_| Ok(()));
    let done = run(&whole, &sum).unwrap();
    assert_eq!((done.step, done.checked), (Step::Done, Some(true)));
    let file = |out: &str, name: &str| dir.path().join(out).join(format!("{name}-261214.osm.pbf"));
    for (n, cut) in cuts.iter().enumerate() {
        let (want, have) = (expected(&p, &cuts, n), found(&p, &file("whole", &cut.name)));
        for k in 0..3 {
            assert_eq!(have[k], want[k], "{} {k}", cut.name);
        }
        let c = &done.counts[n];
        let sizes = [c.nodes, c.ways, c.relations].map(|v| v as usize);
        assert_eq!(sizes, [0, 1, 2].map(|k| want[k].len()));
        assert_eq!(c.bytes, file("whole", &cut.name).metadata().unwrap().len());
        assert!(n == 3 || (c.nodes_outside > 20 && c.ways_outside > 5 && c.relations > 50));
    }
    let missing = |f: fn(&geobuild::split::Counts) -> u64| done.counts.iter().map(f).sum::<u64>();
    assert!(missing(|c| c.nodes_missing) >= 1 && missing(|c| c.ways_missing) >= 1);
    // Nothing is left in between.
    let left: Vec<_> = std::fs::read_dir(&whole.1)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(left.len(), 2, "{left:?}");

    // An extract knows by itself which nodes are its own.
    for (n, count) in done.counts.iter().enumerate() {
        let inside = geobuild::split::Inside::new(&cuts, n);
        let own: BTreeSet<i64> = (p.nodes.iter())
            .filter(|(_, c)| inside.contains(**c))
            .map(|(id, _)| *id)
            .collect();
        assert!(own.is_subset(&expected(&p, &cuts, n)[0]));
        let all = count.nodes - count.nodes_outside;
        assert_eq!(own.len() as u64, all);
    }

    // Broken off again and again, the extracts have the same objects.
    thread_local!(static CALLS: Cell<u32> = const { Cell::new(0) });
    let broken = options("broken", &|_| {
        CALLS.set(CALLS.get() + 1);
        anyhow::ensure!(!CALLS.get().is_multiple_of(4), "a break");
        Ok(())
    });
    let mut breaks = 0;
    let again = loop {
        match run(&broken, &sum) {
            Ok(s) => break s,
            Err(e) => assert_eq!(e.to_string(), "a break"),
        }
        breaks += 1;
        // Bytes written after the last note must not matter.
        for e in std::fs::read_dir(&broken.1)
            .unwrap()
            .chain(std::fs::read_dir(&broken.0).unwrap())
        {
            let path = e.unwrap().path();
            // Extracts that are ready only wait for their names.
            let name = path.file_name().unwrap().to_str().unwrap();
            let ready = state(&broken.1).unwrap().ready;
            if name.ends_with(".part") && !ready.iter().any(|r| name.starts_with(&r[..])) {
                let mut b = std::fs::read(&path).unwrap();
                b.extend(b"torn");
                std::fs::write(&path, b).unwrap();
            }
        }
        std::fs::write(broken.1.join("ways-77.part"), "unknown").unwrap();
        assert!(breaks < 100);
    };
    assert!(breaks > 5, "{breaks}");
    assert_eq!((again.counts, again.checked), (done.counts, Some(true)));
    for cut in &cuts {
        assert_eq!(
            found(&p, &file("broken", &cut.name)),
            found(&p, &file("whole", &cut.name))
        );
    }
    // Another source does not take over unfinished work.
    assert!(state(&broken.1).is_some());

    let damaged = options("damaged", &|_| Ok(()));
    let e = run(&damaged, "00000000000000000000000000000000").unwrap_err();
    assert!(e.to_string().contains("damaged"), "{e}");
    assert!(!file("damaged", "west").exists());
}

#[test]
fn a_source_cut_short_or_out_of_order_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("p");
    write(&planet(), &source);
    let good = std::fs::read(&source).unwrap();
    let cuts = cuts();
    let run = |n: usize| {
        split(&Options {
            planet: &source,
            out: &dir.path().join("out"),
            work: &dir.path().join(format!("work{n}")),
            version: "261214",
            cuts: &cuts,
            md5: None,
            batch: 1 << 20,
            note_every: 1 << 30,
            may_go_on: &|_| Ok(()),
            log: &|_| {},
        })
    };
    for (n, cut) in [good.len() - 5, good.len() / 2, 60, 3]
        .into_iter()
        .enumerate()
    {
        std::fs::write(&source, &good[..cut]).unwrap();
        assert!(run(n).is_err(), "{cut}");
    }
    // Nodes twice.
    let end = |b: &[u8]| pbf::frame(b).unwrap().unwrap().blob.end;
    let head = end(&good);
    let one = head + end(&good[head..]);
    let twice = [&good[..one], &good[head..]].concat();
    std::fs::write(&source, twice).unwrap();
    assert!(run(9).is_err());
}
