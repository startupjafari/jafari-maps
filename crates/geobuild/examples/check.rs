//! Checks built files against each other and the source:
//! `cargo run --release -p geobuild --example check -- DIR PBF`.
use geobuild::clean;
use geocore::{Class, Coord, Geometry, Layer, geodesy};
use geoformat::features::FeatureFile;
use geoformat::tile::{self, Tile, TileGeom};
use geoformat::{Container, FileKind};
use geosource::pbf::{PbfFile, Want};
use rayon::prelude::*;
use std::collections::BTreeMap;
use std::path::PathBuf;

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let dir = PathBuf::from(&a[1]);
    features(&dir, a[2].as_ref())?;
    tiles(&dir)?;
    geography(&dir)?;
    geobuild::manifest::verify(&dir)?;
    println!("manifest matches the files");
    Ok(())
}

fn features(dir: &std::path::Path, pbf: &std::path::Path) -> anyhow::Result<()> {
    let f = FeatureFile::open(&dir.join("features.jgf"))?;
    f.container().verify()?;
    let mut counts: BTreeMap<Layer, u64> = BTreeMap::new();
    let mut outside = 0;
    let almaty = Coord::from_degrees(76.9286, 43.2567);
    let mut areas = BTreeMap::new();
    for i in 0..f.block_count()? {
        for x in f.block(i)? {
            if let Some(l) = x.class.layer() {
                *counts.entry(l).or_default() += 1;
            }
            let Geometry::Polygons(p) = &x.geometry else {
                continue;
            };
            let name = x.attrs.name("ru").unwrap_or("?").to_owned();
            let sum = |r: &geocore::Polygon| {
                geodesy::ring_area(&r.outer)
                    - r.holes.iter().map(|h| geodesy::ring_area(h)).sum::<f64>()
            };
            let km2 = p.iter().map(sum).sum::<f64>() / 1e6;
            let region = matches!(x.class, Class::COUNTRY_BORDER | Class::REGION_BORDER);
            if region || (x.class.layer() == Some(Layer::Water) && km2 > 900.0) {
                areas.insert((x.class.info().map(|c| c.name), name.clone()), km2);
            }
            if region && p.iter().any(|p| geobuild::rings::contains(p, almaty)) {
                println!("Almaty is in {name}");
            }
            for p in p {
                outside += p
                    .holes
                    .iter()
                    .filter(|h| {
                        h.iter().all(|&c| {
                            geobuild::rings::locate(c, &p.outer) == geobuild::rings::Side::Outside
                        })
                    })
                    .count();
            }
        }
    }
    for ((class, name), km2) in areas {
        println!("{km2:>12.0} km² {} {name}", class.unwrap_or("?"));
    }
    println!("holes outside of their polygon: {outside}\n{counts:?}");
    let src = PbfFile::open(pbf)?;
    let n = src.map_reduce(
        Want::ALL,
        || [0u64; 4],
        |mut n, b| {
            let mut add = |t: geosource::pbf::Tags, area: bool, node: bool| {
                n[0] += u64::from(area && t.get("building").is_some_and(|v| v != "no"));
                n[1] += u64::from(node && t.get("place").is_some() && t.get("name").is_some());
                n[2] += u64::from(!node && t.get("highway").is_some());
                n[3] += u64::from(t.get("amenity") == Some("pharmacy"));
            };
            b.nodes
                .iter()
                .for_each(|x| add(b.node_tags(x), false, true));
            b.ways.iter().for_each(|x| {
                let r = b.way_refs(x);
                add(b.way_tags(x), r.len() > 3 && r.first() == r.last(), false);
            });
            b.relations.iter().for_each(|x| {
                add(
                    b.relation_tags(x),
                    b.relation_tags(x).get("type") == Some("multipolygon"),
                    false,
                );
            });
            n
        },
        |a, b| std::array::from_fn(|i| a[i] + b[i]),
    )?;
    println!(
        "in PBF: buildings {}, named place nodes {}, highway ways {}, pharmacies {}",
        n[0], n[1], n[2], n[3]
    );
    Ok(())
}

fn tiles(dir: &std::path::Path) -> anyhow::Result<()> {
    let c = Container::open(&dir.join("tiles.jgf"), FileKind::Tiles)?;
    c.verify()?;
    let mut list = Vec::new();
    c.blobs(tile::BLOBS)?.for_each(|k, b| {
        list.push((k, b));
        Ok(())
    })?;
    // polygons, invalid ones, bad attributes, points out of the tile
    let n = list
        .par_iter()
        .map(|(key, blob)| -> anyhow::Result<[u64; 4]> {
            let id = geocore::TileId::from_key(*key).expect("key");
            let mut n = [0; 4];
            for f in Tile::from_blob(blob)?
                .layers
                .iter()
                .flat_map(|l| &l.features)
            {
                let limit = tile::EXTENT + tile::BUFFER;
                n[3] += u64::from(
                    f.parts
                        .iter()
                        .flatten()
                        .flatten()
                        .any(|v| *v < -tile::BUFFER || *v > limit),
                );
                n[2] += u64::from(f.geom == TileGeom::Point && f.attrs.is_empty());
                if f.geom != TileGeom::Polygon {
                    continue;
                }
                // One outer ring with its holes at a time.
                let mut start = 0;
                for i in 1..=f.parts.len() {
                    if i == f.parts.len() || tile::signed_area(&f.parts[i]) > 0 {
                        n[0] += 1;
                        if !clean::is_valid(&f.parts[start..i]) {
                            n[1] += 1;
                            if n[1] == 1 {
                                eprintln!(
                                    "invalid in {id:?}: {:?}",
                                    f.class.info().map(|c| c.name)
                                );
                            }
                        }
                        start = i;
                    }
                }
            }
            Ok(n)
        })
        .try_reduce(|| [0; 4], |a, b| Ok(std::array::from_fn(|i| a[i] + b[i])))?;
    println!(
        "tiles {}, polygons {}, invalid {}, points without attributes {}, features out of the buffer {}",
        list.len(),
        n[0],
        n[1],
        n[2],
        n[3]
    );
    Ok(())
}

/// Land must be land and sea must be sea at every zoom, and the border of the
/// country must be drawn once.
fn geography(dir: &std::path::Path) -> anyhow::Result<()> {
    let f = FeatureFile::open(&dir.join("features.jgf"))?;
    let (mut country, mut sea, mut waters) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..f.block_count()? {
        for x in f.block(i)? {
            let Geometry::Polygons(p) = x.geometry else {
                continue;
            };
            match x.class {
                Class::COUNTRY_BORDER => country.extend(p),
                Class::OCEAN => sea.extend(p),
                c if c.layer() == Some(Layer::Water) => {
                    waters.extend(p.into_iter().filter(|p| geodesy::ring_area(&p.outer) > 1e6));
                }
                _ => {}
            }
        }
    }
    let within =
        |list: &[geocore::Polygon], c: Coord| list.iter().any(|p| geobuild::rings::contains(p, c));
    // A point counts when everything around it is of the same kind: at small
    // scales the shore moves by some kilometres.
    let around = |c: Coord| {
        let m = 3_000_000;
        [
            (0, 0),
            (m, 0),
            (-m, 0),
            (0, m),
            (0, -m),
            (m, m),
            (-m, -m),
            (m, -m),
            (-m, m),
        ]
        .map(|(x, y)| Coord::new(c.lon + x, c.lat + y))
    };
    let grid: Vec<Coord> = (46 * 4..88 * 4)
        .flat_map(|x| (36 * 4..56 * 4).map(move |y| (x, y)))
        .map(|(x, y)| Coord::from_degrees(f64::from(x) / 4.0 + 0.013, f64::from(y) / 4.0 + 0.017))
        .collect();
    let mut land: Vec<Coord> = grid
        .par_iter()
        .copied()
        .filter(|&c| {
            around(c)
                .iter()
                .all(|&c| within(&country, c) && !within(&sea, c))
                && !within(&waters, c)
        })
        .collect();
    for (lon, lat) in [
        (65.51, 44.85),
        (71.43, 51.13),
        (76.93, 43.25),
        (73.10, 49.80),
    ] {
        land.push(Coord::from_degrees(lon, lat));
    }
    let deep: Vec<Coord> = grid
        .par_iter()
        .copied()
        .filter(|&c| around(c).iter().all(|&c| within(&sea, c)))
        .collect();
    // The border runs through the sea; land statistics do not count that part.
    let cell = 0.25_f64.to_radians().powi(2) * 6371.0_f64.powi(2);
    let marine: f64 = grid
        .par_iter()
        .filter(|&&c| within(&country, c) && within(&sea, c))
        .map(|c| cell * (f64::from(c.lat) / 1e7).to_radians().cos())
        .sum();
    println!("the country has about {marine:.0} km² of sea");
    println!(
        "control points: {} on land, {} at sea",
        land.len(),
        deep.len()
    );
    let c = Container::open(&dir.join("tiles.jgf"), FileKind::Tiles)?;
    let blobs = c.blobs(tile::BLOBS)?;
    let tile_at = |z: u8, p: geocore::WorldPoint| -> anyhow::Result<Option<(Tile, [i32; 2])>> {
        let id = geocore::TileId::containing(p, z);
        let (x, y, side) = id.origin();
        let at = [u64::from(p.x) - x, u64::from(p.y) - y]
            .map(|v| (v * tile::EXTENT as u64 / side) as i32);
        Ok(match blobs.get(id.key())? {
            Some(b) => Some((Tile::from_blob(b)?, at)),
            None => None,
        })
    };
    let ocean = |z: u8, c: Coord| -> anyhow::Result<bool> {
        let p = geocore::WorldPoint::from_coord(c);
        let Some((t, at)) = tile_at(z, p)? else {
            // A tile that is missing below open sea is open sea.
            for z in (0..z).rev() {
                if let Some((t, _)) = tile_at(z, p)? {
                    return Ok(t.is_open_sea());
                }
            }
            return Ok(false);
        };
        // Rings of one polygon follow each other: count crossings per part.
        Ok(t.layer(Layer::Water)
            .iter()
            .flat_map(|l| &l.features)
            .any(|f| {
                f.class == Class::OCEAN && f.geom == TileGeom::Polygon && {
                    let depth: i32 = f
                        .parts
                        .iter()
                        .filter(|r| inside(r, at))
                        .map(|r| if tile::signed_area(r) > 0 { 1 } else { -1 })
                        .sum();
                    depth > 0
                }
            }))
    };
    let mut failed = 0;
    for z in 0..=14u8 {
        let wet = land
            .par_iter()
            .map(|&c| ocean(z, c))
            .collect::<anyhow::Result<Vec<_>>>()?;
        // From zoom 10 on, tiles exist only around the country.
        let near = |c: &&Coord| z < 10 || c.lat > 406_000_000;
        let dry = deep
            .par_iter()
            .filter(near)
            .map(|&c| ocean(z, c).map(|v| !v))
            .collect::<anyhow::Result<Vec<_>>>()?;
        let bad = [&wet, &dry].map(|l| l.iter().filter(|b| **b).count());
        let ratio = border_ratio(&country, &blobs, z)?;
        println!(
            "zoom {z:>2}: land under the ocean {} of {}, sea gone dry {} of {}, border drawn {ratio:.2} times",
            bad[0],
            wet.len(),
            bad[1],
            dry.len()
        );
        failed += bad[0] + bad[1] + usize::from(ratio > 1.25);
    }
    anyhow::ensure!(failed == 0, "{failed} geographic checks failed");
    Ok(())
}

fn inside(r: &[[i32; 2]], p: [i32; 2]) -> bool {
    let mut odd = false;
    for i in 0..r.len() {
        let (a, b) = (r[i], r[(i + 1) % r.len()]);
        if (a[1] <= p[1]) != (b[1] <= p[1]) {
            let t = f64::from(p[1] - a[1]) / f64::from(b[1] - a[1]);
            odd ^= f64::from(p[0]) < f64::from(a[0]) + t * f64::from(b[0] - a[0]);
        }
    }
    odd
}

/// Length of country borders drawn within some 8 km of the true border, as a
/// share of the true length (in Mercator units).
fn border_ratio(
    country: &[geocore::Polygon],
    blobs: &geoformat::BlobReader,
    z: u8,
) -> anyhow::Result<f64> {
    use std::collections::HashSet;
    let cell = |x: f64, y: f64| ((x / 2e6).floor() as i64, (y / 2e6).floor() as i64);
    let mut near = HashSet::new();
    let mut tiles = HashSet::new();
    let mut whole = 0.0;
    for ring in country.iter().map(|p| &p.outer) {
        let p: Vec<[f64; 2]> = ring
            .iter()
            .map(|&c| geocore::WorldPoint::from_coord(c))
            .map(|p| [f64::from(p.x), f64::from(p.y)])
            .collect();
        for i in 0..p.len() {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            let len = (b[0] - a[0]).hypot(b[1] - a[1]);
            whole += len;
            let n = (len / 2e5).ceil().max(1.0);
            for k in 0..n as i64 {
                let t = k as f64 / n;
                let (x, y) = (a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1]));
                let c = cell(x, y);
                near.extend((0..9).map(|k| (c.0 + k % 3 - 1, c.1 + k / 3 - 1)));
                let w = geocore::WorldPoint {
                    x: x as u32,
                    y: y as u32,
                };
                tiles.insert(geocore::TileId::containing(w, z));
            }
        }
    }
    let mut drawn = 0.0;
    for id in tiles {
        let Some(b) = blobs.get(id.key())? else {
            continue;
        };
        let (ox, oy, side) = id.origin();
        let unit = side as f64 / f64::from(tile::EXTENT);
        let t = Tile::from_blob(b)?;
        for f in t.layer(Layer::Boundary).iter().flat_map(|l| &l.features) {
            if f.class != Class::COUNTRY_BORDER {
                continue;
            }
            for s in f.parts.iter().flat_map(|p| p.windows(2)) {
                let d = [0, 1].map(|k| f64::from(s[1][k] - s[0][k]));
                // Small steps, each counted in the tile that owns it.
                let n = d[0].hypot(d[1]).ceil().clamp(1.0, 2000.0);
                for k in 0..n as i64 {
                    let t = (k as f64 + 0.5) / n;
                    let q = [0, 1].map(|i| f64::from(s[0][i]) + t * d[i]);
                    let own = q.iter().all(|v| (0.0..f64::from(tile::EXTENT)).contains(v));
                    if own && near.contains(&cell(ox as f64 + q[0] * unit, oy as f64 + q[1] * unit))
                    {
                        drawn += d[0].hypot(d[1]) / n * unit;
                    }
                }
            }
        }
    }
    Ok(drawn / whole)
}
