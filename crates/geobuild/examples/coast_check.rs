//! The coast of a PBF file: where it is broken off, rings that go the wrong
//! way, and what is nearest to a point.
//! `cargo run -p geobuild --example coast_check -- FILE [LON LAT]`, or for
//! islands in the middle of a land `… -- stray NATURAL_EARTH_DIR FILE…`, or for
//! the sea a build makes of it `… -- sea NATURAL_EARTH_DIR FILE REGION LON/LAT…`.
use geocore::{BBox, Coord};
use geosource::pbf::{PbfFile, Want};
use std::collections::{HashMap, HashSet};

/// Number, nodes and name.
type Way = (i64, Vec<i64>, String);

fn read(file: &str) -> anyhow::Result<(Vec<Way>, HashMap<i64, Coord>)> {
    let pbf = PbfFile::open(file.as_ref())?;
    let mut ways: Vec<Way> = Vec::new();
    pbf.for_each_ordered(Want::WAYS, |b| {
        for w in &b.ways {
            let t = b.way_tags(w);
            if t.get("natural") == Some("coastline") {
                let name = t.get("name").unwrap_or_default().to_owned();
                ways.push((w.id, b.way_refs(w).to_vec(), name));
            }
        }
        Ok(())
    })?;
    let points: HashSet<i64> = ways.iter().flat_map(|w| &w.1).copied().collect();
    let mut at: HashMap<i64, Coord> = HashMap::new();
    pbf.for_each_ordered(Want::NODES, |b| {
        let here = b.nodes.iter().filter(|n| points.contains(&n.id));
        at.extend(here.map(|n| (n.id, n.coord)));
        Ok(())
    })?;
    Ok((ways, at))
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args[0] == "stray" {
        let prior = geobuild::coast::Prior::read(args[1].as_ref())?;
        for file in &args[2..] {
            let (ways, at) = read(file)?;
            let line = |w: &Way| w.1.iter().filter_map(|r| at.get(r).copied()).collect();
            let lines: Vec<Vec<Coord>> = ways.iter().map(line).collect();
            println!("{file}: {} ways", ways.len());
            let stray = geobuild::coast::stray(&lines, &prior);
            for ((w, l), _) in ways.iter().zip(&lines).zip(stray).filter(|w| w.1) {
                let c = l[0];
                let (lon, lat) = (c.lon_deg(), c.lat_deg());
                println!("  STRAY way {} {:?} {lon:.4} {lat:.4}", w.0, w.2);
            }
        }
        return Ok(());
    }
    if args[0] == "sea" {
        let prior = geobuild::coast::Prior::read(args[1].as_ref())?;
        let (ways, at) = read(&args[2])?;
        let line = |w: &Way| w.1.iter().filter_map(|r| at.get(r).copied()).collect();
        let lines: Vec<Vec<Coord>> = ways.iter().map(line).collect();
        let area = geobuild::coast::Area {
            limits: geosource::outlines::limits(&args[3]).to_vec(),
            without: Vec::new(),
        };
        let mut sea = Vec::new();
        let report = geobuild::coast::build(&lines, &area, &prior, &mut |_, p| sea.extend(p));
        println!("{report:?}, {} polygons", sea.len());
        for p in &args[4..] {
            let (lon, lat) = p.split_once('/').unwrap_or_default();
            let c = Coord::from_degrees(lon.parse()?, lat.parse()?);
            let wet = sea.iter().any(|s| geobuild::rings::contains(s, c));
            println!("{p}: {}", if wet { "sea" } else { "land" });
        }
        return Ok(());
    }
    let (ways, at) = read(&args[0])?;
    let points = ways.iter().flat_map(|w| &w.1);
    let points: HashSet<i64> = points.copied().collect();
    println!(
        "{} ways, {} of {} points",
        ways.len(),
        at.len(),
        points.len()
    );
    let mut n: HashMap<i64, i32> = HashMap::new();
    for (_, r, _) in &ways {
        *n.entry(r[0]).or_default() += 1;
        *n.entry(r[r.len() - 1]).or_default() -= 1;
    }
    let show = |c: &Coord| format!("{:.4} {:.4}", c.lon_deg(), c.lat_deg());
    for (id, refs, name) in &ways {
        for (r, what) in [(refs[0], "begins"), (refs[refs.len() - 1], "ends")] {
            if n[&r] != 0 {
                let place = at.get(&r).map(show);
                println!("way {id} {name:?} {what} at {place:?}, node {r}");
            }
        }
        if refs[0] == refs[refs.len() - 1] {
            let line: Vec<Coord> = refs.iter().filter_map(|r| at.get(r).copied()).collect();
            if geobuild::rings::area2(&line) < 0 {
                let b = BBox::of(line.iter().copied());
                println!(
                    "way {id} {name:?} has the sea inside: {} – {}",
                    show(&b.min),
                    show(&b.max)
                );
            }
        }
    }
    if let [_, lon, lat] = &args[..] {
        let (lon, lat): (f64, f64) = (lon.parse()?, lat.parse()?);
        let k = lat.to_radians().cos();
        let mut near: Vec<(f64, i64, String)> = Vec::new();
        for (id, refs, name) in &ways {
            let far = |c: &Coord| ((c.lon_deg() - lon) * k).hypot(c.lat_deg() - lat) * 111.2;
            let line = refs.iter().filter_map(|r| at.get(r));
            if let Some(c) = line.min_by(|a, b| far(a).total_cmp(&far(b))) {
                let ends = [refs[0], refs[refs.len() - 1]].map(|r| at.get(&r).map(show));
                near.push((far(c), *id, format!("{name:?} at {}, {ends:?}", show(c))));
            }
        }
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (far, id, what) in near.iter().take(8) {
            println!("{far:.1} km: way {id} {what}");
        }
    }
    Ok(())
}
