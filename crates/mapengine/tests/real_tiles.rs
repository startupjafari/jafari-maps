//! Triangulation of real tiles. Needs a built dataset, so it runs on request:
//! JMAPS_TILES=…/tiles.jgf cargo test -p mapengine --release --test real_tiles -- --ignored

use geocore::{Class, TileId};
use geoformat::tile::{self, TileGeom, signed_area};
use geoformat::{Container, FileKind};
use mapengine::triangulate::triangulate;

/// Twice the area under the even-odd rule, by integrating over scan bands.
fn even_odd_area(rings: &[&[[i32; 2]]]) -> f64 {
    let mut edges: Vec<[[f64; 2]; 2]> = Vec::new();
    for r in rings {
        for i in 0..r.len() {
            let (a, b) = (r[i].map(f64::from), r[(i + 1) % r.len()].map(f64::from));
            if a[1] != b[1] {
                edges.push(if a[1] < b[1] { [a, b] } else { [b, a] });
            }
        }
    }
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for e in &edges {
        (lo, hi) = (lo.min(e[0][1]), hi.max(e[1][1]));
    }
    let (mut sum, mut y) = (0.0, lo);
    let step = 0.125;
    while y < hi {
        let m = y + step / 2.0;
        let mut xs: Vec<f64> = edges
            .iter()
            .filter(|e| e[0][1] <= m && m < e[1][1])
            .map(|e| e[0][0] + (e[1][0] - e[0][0]) * (m - e[0][1]) / (e[1][1] - e[0][1]))
            .collect();
        xs.sort_by(f64::total_cmp);
        sum += xs
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| c[1] - c[0])
            .sum::<f64>()
            * step;
        y += step;
    }
    sum * 2.0
}

#[test]
#[ignore = "needs JMAPS_TILES"]
fn triangles_cover_real_polygons_exactly() {
    let path = std::env::var("JMAPS_TILES").expect("JMAPS_TILES");
    let file = Container::open(path.as_ref(), FileKind::Tiles).expect("tiles");
    let blobs = file.blobs(tile::BLOBS).expect("tiles");
    let (mut polygons, mut exact, mut crossed, mut n) = (0u64, 0u64, 0u64, 0u64);
    blobs
        .for_each(|key, blob| {
            n += 1;
            // All overview tiles, then an even sample of the rest.
            if TileId::from_key(key).is_none_or(|t| t.z > 8) && n % 97 != 0 {
                return Ok(());
            }
            for f in tile::Tile::from_blob(blob)?
                .layers
                .iter()
                .flat_map(|l| &l.features)
            {
                if f.geom != TileGeom::Polygon {
                    continue;
                }
                let mut rest = &f.parts[..];
                while !rest.is_empty() {
                    let k = 1 + rest[1..]
                        .iter()
                        .position(|r| signed_area(r) > 0)
                        .unwrap_or(rest.len() - 1);
                    let rings: Vec<&[[i32; 2]]> = rest[..k].iter().map(Vec::as_slice).collect();
                    rest = &rest[k..];
                    let (mut p, mut i) = (Vec::new(), Vec::new());
                    assert!(
                        triangulate(&rings, &mut p, &mut i),
                        "{key} {:?} {:?}",
                        f.id,
                        f.class.info()
                    );
                    let area: i64 = i
                        .chunks(3)
                        .map(|t| {
                            signed_area(&[p[t[0] as usize], p[t[1] as usize], p[t[2] as usize]])
                        })
                        .sum();
                    let want: i64 = rings.iter().map(|r| signed_area(r)).sum();
                    polygons += 1;
                    if area == want {
                        exact += 1;
                    } else {
                        // Rings that cross or repeat: compare with an
                        // independent integration under the even-odd rule.
                        crossed += 1;
                        let real = even_odd_area(&rings);
                        let slack = 4.0 + 1.5 * rings.iter().map(|r| r.len() as f64).sum::<f64>();
                        assert!(
                            (area as f64 - real).abs() <= slack + real * 0.01,
                            "{key} {:?}: {area} {real} {want}",
                            f.id
                        );
                    }
                }
            }
            Ok(())
        })
        .expect("a readable file");
    println!("{polygons} polygons, {exact} exact, {crossed} with crossing rings");
    assert!(polygons > 1000 && Class::LAKE.info().is_some());
}
