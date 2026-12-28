//! Terrain from made-up cells whose heights are known everywhere.

use geobuild::terrain::roots::{self, Ground, Input, Overview};
use geobuild::terrain::{TerrainOptions, Water, build, build_world, verify};
use geocore::Coord;
use geocore::mercator::{TileId, unproject};
use geoformat::raster::{BLOBS, CELLS, HeightTile, SAMPLES};
use geoformat::{Container, ContainerWriter, FileKind};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Rows of a cell; as many columns up to 50° of latitude, fewer beyond it.
const ROWS: usize = 90;

/// A cell as the source has it: without its east and south edge.
fn cell(dir: &Path, west: i32, south: i32, h: impl Fn(f64, f64) -> f32) {
    let width = if south >= 50 { ROWS * 2 / 3 } else { ROWS };
    let step = (1.0 / width as f64, 1.0 / ROWS as f64);
    let (lon, lat) = (f64::from(west), f64::from(south + 1));
    let data = grid(96, (width, ROWS), (0, 0), |x, y| {
        h(lon + x as f64 * step.0, lat - y as f64 * step.1)
    });
    let path = dir.join(format!("{south}_{west}.tif"));
    tiff(&path, (width, ROWS), 96, &[data], step, (lon, lat), true);
}

/// A block of a file of `size` whose first sample is at `from`.
fn grid(
    side: usize,
    size: (usize, usize),
    from: (usize, usize),
    h: impl Fn(usize, usize) -> f32,
) -> Vec<u8> {
    let place = |i| (from.0 + i % side, from.1 + i / side);
    let value = |(x, y)| match x < size.0 && y < size.1 {
        true => h(x, y),
        false => 5000.0, // Padding must never be seen.
    };
    let all = (0..side * side).map(|i| value(place(i)));
    all.flat_map(f32::to_le_bytes).collect()
}

fn tiff(
    path: &Path,
    size: (usize, usize),
    side: usize,
    blocks: &[Vec<u8>],
    step: (f64, f64),
    corner: (f64, f64),
    point: bool,
) {
    let real = |v: &[f64]| v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
    let long = |v: usize| (v as u32).to_le_bytes().to_vec();
    let longs = |v: Vec<usize>| v.into_iter().flat_map(long).collect::<Vec<u8>>();
    let kind = if point { 2 } else { 1 };
    let keys: [u16; 16] = [
        1, 1, 0, 3, 1024, 0, 1, 2, 1025, 0, 1, kind, 2048, 0, 1, 4326,
    ];
    let starts = (0..blocks.len()).map(|i| 8 + i * blocks[0].len()).collect();
    let n = blocks.len() as u32;
    let tags: Vec<(u16, u16, u32, Vec<u8>)> = vec![
        (256, 3, 1, long(size.0)),
        (257, 3, 1, long(size.1)),
        (258, 3, 1, long(32)),
        (322, 3, 1, long(side)),
        (323, 3, 1, long(side)),
        (324, 4, n, longs(starts)),
        (325, 4, n, longs(blocks.iter().map(Vec::len).collect())),
        (339, 3, 1, long(3)),
        (33550, 12, 3, real(&[step.0, step.1, 0.0])),
        (
            33922,
            12,
            6,
            real(&[0.0, 0.0, 0.0, corner.0, corner.1, 0.0]),
        ),
        (
            34735,
            3,
            16,
            keys.iter().flat_map(|k| k.to_le_bytes()).collect(),
        ),
    ];
    let data = blocks.concat();
    let mut out = b"II\x2a\0".to_vec();
    out.extend((8 + data.len() as u32).to_le_bytes());
    out.extend(&data);
    out.extend((tags.len() as u16).to_le_bytes());
    let mut at = out.len() + tags.len() * 12 + 4;
    let mut tail = Vec::new();
    for (tag, kind, n, d) in tags {
        out.extend(tag.to_le_bytes());
        out.extend(kind.to_le_bytes());
        out.extend(n.to_le_bytes());
        if d.len() == 4 {
            out.extend(d);
        } else {
            out.extend((at as u32).to_le_bytes());
            at += d.len();
            tail.extend(d);
        }
    }
    out.extend([0; 4]);
    out.extend(tail);
    std::fs::write(path, out).unwrap();
}

/// The whole world in one file, two samples a degree in blocks of 256, tied
/// by the corner of a pixel as ETOPO is.
fn world(path: &Path, size: (usize, usize), h: impl Fn(f64, f64) -> f32) {
    let step = (360.0 / size.0 as f64, 180.0 / size.1 as f64);
    let blocks =
        (0..size.1.div_ceil(256)).flat_map(|y| (0..size.0.div_ceil(256)).map(move |x| (x, y)));
    let blocks: Vec<Vec<u8>> = blocks
        .map(|(x, y)| {
            grid(256, size, (x * 256, y * 256), |x, y| {
                let (x, y) = (x as f64 + 0.5, y as f64 + 0.5);
                h(x * step.0 - 180.0, 90.0 - y * step.1)
            })
        })
        .collect();
    tiff(path, size, 256, &blocks, step, (-180.0, 90.0), false);
}

fn world_tiles(file: &Path, waters: &[Water], max_zoom: u8) -> Tiles {
    let out = file.with_extension("jgf");
    build_world(file, waters, &out, &opts(max_zoom), &|_, _| {}).unwrap();
    read_tiles(&out)
}

#[test]
fn one_file_of_the_whole_world() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("world.tif");
    // Goes on over the 180th meridian; half a sample aside is up to 9 m.
    let hills = |lon: f64, lat: f64| 2000.0 + 1000.0 * (2.0 * lon.to_radians()).sin() + 10.0 * lat;
    world(&file, (720, 360), |x, y| hills(x, y) as f32);
    let tiles = world_tiles(&file, &[], 2);
    assert_eq!(tiles.len(), 1 + 4 + 16, "no gaps, up to the poles");
    for (t, lon, lat, h) in samples(&tiles).filter(|s| s.0.z == 2) {
        let h = f64::from(h.expect("a gap"));
        // An average flattens what is curved.
        assert!((h - hills(lon, lat)).abs() < 1.5, "{t:?} {lon} {lat}: {h}");
    }
    for (t, h) in &tiles {
        let n = 1 << t.z;
        let east = &tiles[&TileId {
            x: (t.x + 1) % n,
            ..*t
        }];
        for i in 0..SAMPLES {
            assert_eq!(h.at(CELLS, i), east.at(0, i), "{t:?}");
        }
    }
}

#[test]
fn water_has_its_surface_and_not_its_bottom() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("world.tif");
    // Everything is deep; islands and dry land below the sea stay.
    world(&file, (720, 360), |x, y| match (x, y) {
        (10.0..16.0, 10.0..16.0) => 700.0,
        (-60.0..-50.0, 20.0..30.0) => -120.0,
        _ => -4000.0,
    });
    let ring = |w: f64, s: f64, e: f64, n: f64| {
        let corners = [(w, s), (e, s), (e, n), (w, n)];
        corners.map(|(x, y)| Coord::from_degrees(x, y)).to_vec()
    };
    let waters = [
        Water {
            // With a hole, and to the very edge.
            rings: vec![
                ring(-40.0, -90.0, 180.0, 89.9),
                ring(60.0, 30.0, 70.0, 40.0),
            ],
            level: 0.0,
        },
        Water {
            rings: vec![ring(-100.0, 0.0, -90.0, 10.0)],
            level: -28.0,
        },
    ];
    let tiles = world_tiles(&file, &waters, 3);
    let want = |lon: f64, lat: f64| match (lon, lat) {
        (10.0..16.0, 10.0..16.0) => 700.0,
        (-60.0..-50.0, 20.0..30.0) => -120.0,
        (60.0..70.0, 30.0..40.0) => -4000.0,
        (-100.0..-90.0, 0.0..10.0) => -28.0,
        (-40.0.., _) => 0.0,
        _ => -4000.0,
    };
    let mut seen = [0; 5];
    for (_, lon, lat, h) in samples(&tiles).filter(|s| s.0.z == 3) {
        let around = [(-0.9, -0.9), (0.9, -0.9), (-0.9, 0.9), (0.9, 0.9)];
        let w = want(lon, lat);
        // Only where everything that is averaged is the same.
        if around.iter().any(|d| want(lon + d.0, lat + d.1) != w) || lon.abs() > 179.0 {
            continue;
        }
        assert_eq!(h.map(f32::round), Some(w as f32), "{lon} {lat}");
        let kind = [700.0, -120.0, -28.0, 0.0, -4000.0]
            .iter()
            .position(|k| *k == w);
        seen[kind.unwrap()] += 1;
    }
    assert!(seen.iter().all(|n| *n > 5), "{seen:?}");
}

#[test]
fn other_grids_are_not_the_world() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("world.tif");
    let out = dir.path().join("x.jgf");
    let refused = |step: (f64, f64), size, corner, point| {
        let block = grid(256, size, (0, 0), |_, _| 1.0);
        let n = size.0.div_ceil(256) * size.1.div_ceil(256);
        tiff(&file, size, 256, &vec![block; n], step, corner, point);
        build_world(&file, &[], &out, &opts(1), &|_, _| {}).is_err()
    };
    let nw = (-180.0, 90.0);
    assert!(!refused((0.5, 0.5), (720, 360), nw, false));
    assert!(!refused((0.5, 0.5), (720, 360), nw, true));
    assert!(refused((0.5, 0.5), (720, 180), nw, false));
    assert!(refused((0.25, 0.25), (720, 360), nw, false));
    assert!(refused((0.5, 0.5), (720, 360), (0.0, 90.0), false));
    assert!(refused((0.5, 0.5), (720, 360), (-179.8, 90.0), false));
    assert!(refused((1.0, 1.0), (100, 90), nw, false));
}

fn opts(max_zoom: u8) -> TerrainOptions {
    TerrainOptions {
        max_zoom,
        step_cm: 30,
        ..TerrainOptions::default()
    }
}

type Tiles = HashMap<TileId, HeightTile>;

fn built(dir: &Path, max_zoom: u8) -> Tiles {
    let out = dir.join("out/terrain.jgf");
    build(dir, &out, &opts(max_zoom), &|_, _| {}).unwrap();
    read_tiles(&out)
}

fn read_tiles(out: &Path) -> Tiles {
    verify(out).unwrap();
    let file = Container::open(out, FileKind::Raster).unwrap();
    let mut tiles = HashMap::new();
    file.blobs(BLOBS)
        .unwrap()
        .for_each(|k, b| {
            tiles.insert(TileId::from_key(k).unwrap(), HeightTile::decode(b)?);
            Ok(())
        })
        .unwrap();
    tiles
}

/// Every sample with its place, degrees.
fn samples(tiles: &Tiles) -> impl Iterator<Item = (TileId, f64, f64, Option<f32>)> {
    tiles.iter().flat_map(|(t, h)| {
        (0..SAMPLES * SAMPLES).map(move |i| {
            let n = f64::from(1u32 << t.z);
            let part = |t: u32, i: usize| (f64::from(t) + i as f64 / CELLS as f64) / n;
            let (c, r) = (i % SAMPLES, i / SAMPLES);
            let (lon, lat) = unproject(part(t.x, c), part(t.y, r));
            (*t, lon, lat, h.at(c, r))
        })
    })
}

#[test]
fn a_slope_goes_through_cells_and_resolutions() {
    let dir = tempfile::tempdir().unwrap();
    // Half a source sample aside would be 1.7 m, a seam far more.
    let plane = |lon: f64, lat: f64| 300.0 * (lon - 10.0) + 200.0 * (lat - 49.0);
    for (w, s) in [(10, 49), (11, 49), (10, 50), (11, 50)] {
        cell(dir.path(), w, s, |x, y| plane(x, y) as f32);
    }
    let tiles = built(dir.path(), 7);
    let mut seen = 0;
    for (t, lon, lat, h) in samples(&tiles) {
        let apart = 360.0 / f64::from(1u32 << t.z) / CELLS as f64;
        let inside = |v: f64, from: f64| v - from > 2.0 * apart && from + 2.0 - v > 2.0 * apart;
        if t.z >= 4 && inside(lon, 10.0) && inside(lat, 49.0) {
            let h = f64::from(h.expect("a gap inside of the data"));
            // The spacing of latitudes changes slightly within an average.
            let bound = 0.2 + 200.0 * apart * apart;
            assert!(
                (h - plane(lon, lat)).abs() < bound,
                "{t:?} {lon} {lat}: {h}"
            );
            seen += usize::from(t.z == 7);
        }
        let off = (10.0 - lon).max(lon - 12.0).max(49.0 - lat).max(lat - 51.0);
        assert!(off < 1.5 * apart || h.is_none(), "{t:?} {lon} {lat}: {h:?}");
    }
    assert!(seen > 10_000, "{seen}");
}

fn rough(lon: f64, lat: f64) -> f32 {
    (900.0 * (lon * 37.0).sin() * (lat * 53.0).cos() + 1500.0) as f32
}

#[test]
fn neighbours_agree_on_shared_edges_to_the_bit() {
    let dir = tempfile::tempdir().unwrap();
    // One corner is missing and one cell has a hole.
    for (w, s) in [(10, 49), (11, 49), (10, 50)] {
        cell(dir.path(), w, s, |x, y| {
            if (x - 10.5).hypot(y - 49.5) < 0.2 {
                f32::NAN
            } else {
                rough(x, y)
            }
        });
    }
    let tiles = built(dir.path(), 9);
    let bits = |h: Option<Option<f32>>| h.flatten().map(f32::to_bits);
    let (mut pairs, mut known) = (0, 0);
    for (t, h) in &tiles {
        assert!(t.z == 0 || tiles.contains_key(&t.parent().unwrap()));
        let east = tiles.get(&TileId { x: t.x + 1, ..*t });
        let south = tiles.get(&TileId { y: t.y + 1, ..*t });
        pairs += usize::from(east.is_some()) + usize::from(south.is_some());
        for i in 0..SAMPLES {
            // Without a neighbour the edge has no data in this tile either.
            assert_eq!(bits(Some(h.at(CELLS, i))), bits(east.map(|e| e.at(0, i))));
            assert_eq!(bits(Some(h.at(i, CELLS))), bits(south.map(|s| s.at(i, 0))));
            known += usize::from(h.at(CELLS, i).is_some());
        }
    }
    assert!(pairs > 20 && known > 2000, "{pairs} {known}");
    for (t, lon, lat, h) in samples(&tiles).filter(|s| s.0.z == 9) {
        if (lon - 10.5).hypot(lat - 49.5) < 0.17 || (lon > 11.02 && lat > 50.02) {
            assert_eq!(h, None, "{t:?} {lon} {lat}");
        }
    }
}

#[test]
fn small_scales_are_averages_and_not_picks() {
    let dir = tempfile::tempdir().unwrap();
    // Every other sample is 200 m higher: only the mean is left from afar.
    let n = ROWS as f64;
    cell(dir.path(), 10, 49, |x, y| {
        let odd = ((x * n).round() + (y * n).round()).rem_euclid(2.0);
        1000.0 + 200.0 * odd as f32
    });
    let tiles = built(dir.path(), 6);
    let mut seen = 0;
    for (_, lon, lat, h) in samples(&tiles).filter(|s| s.0.z <= 5) {
        if (10.2..10.8).contains(&lon) && (49.2..49.8).contains(&lat) {
            let h = h.unwrap();
            assert!((h - 1100.0).abs() < 12.0, "{lon} {lat}: {h}");
            seen += 1;
        }
    }
    assert!(seen > 100, "{seen}");
}

#[test]
fn builds_are_repeatable_and_bad_input_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out/t.jgf");
    let run = |zoom| build(dir.path(), &out, &opts(zoom), &|_, _| {});
    assert!(run(6).is_err(), "no files");
    cell(dir.path(), 10, 49, rough);
    cell(dir.path(), 11, 49, rough);
    run(8).unwrap();
    let first = std::fs::read(&out).unwrap();
    run(8).unwrap();
    assert_eq!(std::fs::read(&out).unwrap(), first);
    assert!(run(14).is_err());

    // A second file for the same place, a damaged one, one that is no TIFF.
    let name = |n: &str| dir.path().join(n);
    std::fs::copy(name("49_10.tif"), name("copy.tif")).unwrap();
    assert!(run(6).is_err());
    let good = std::fs::read(name("49_10.tif")).unwrap();
    for bad in [&good[..good.len() / 2], b"not a picture"] {
        std::fs::write(name("copy.tif"), bad).unwrap();
        assert!(run(6).is_err());
    }
    // The finished file stays as it was.
    assert_eq!(std::fs::read(&out).unwrap(), first);
    std::fs::write(&out, &first[..first.len() - 9]).unwrap();
    assert!(verify(&out).is_err());
}

/// An overview of the whole world with one height, to the zoom 7.
fn flat(path: &Path, height: f32) {
    let tile = HeightTile::new(vec![height; SAMPLES * SAMPLES]).unwrap();
    let blob = tile.encode(10, 1).unwrap();
    let mut w = ContainerWriter::create(path, FileKind::Raster).unwrap();
    w.section(*b"META", br#"{"max_zoom": 7}"#).unwrap();
    let all = (0..=7u8).flat_map(|z| (0..1u32 << (2 * z)).map(move |i| (z, i % (1 << z), i >> z)));
    let mut keys: Vec<u64> = all.map(|(z, x, y)| TileId { z, x, y }.key()).collect();
    keys.sort_unstable();
    let mut b = w.blobs(BLOBS).unwrap();
    keys.iter().for_each(|k| b.push(*k, &blob).unwrap());
    b.finish().unwrap();
    w.finish().unwrap();
}

/// What lies below the overview.
fn read_deep(path: &Path) -> Tiles {
    let c = Container::open(path, FileKind::Raster).unwrap();
    let mut out = Tiles::new();
    let blobs = c.blobs(BLOBS).unwrap();
    let mut add = |key, blob: &[u8]| {
        let t = TileId::from_key(key).filter(|t| t.z > 7);
        out.extend(t.map(|t| (t, HeightTile::decode(blob).unwrap())));
        Ok(())
    };
    blobs.for_each(&mut add).unwrap();
    out
}

/// The same cells at once and in pieces, over the borders of the pieces.
#[test]
fn the_world_in_pieces() {
    let dir = tempfile::tempdir().unwrap();
    let hills = |x: f64, y: f64| (900.0 + 300.0 * (3.0 * x).sin() + 200.0 * (2.0 * y).cos()) as f32;
    let coarse = dir.path().join("coarse.jgf");
    flat(&coarse, 70.0);

    // Two pieces side by side and two below: their corner is at 11.25, 48.92.
    let cells = [(10, 48), (11, 48), (10, 49), (11, 49)];
    let sheets = dir.path().join("sheets");
    std::fs::create_dir(&sheets).unwrap();
    for (w, s) in cells {
        cell(&sheets, w, s, hills);
    }
    let whole = dir.path().join("whole.jgf");
    build(&sheets, &whole, &opts(9), &|_, _| {}).unwrap();
    let whole = read_tiles(&whole);

    // There is land in the west that is not taken; all the rest is sea.
    let mut land: HashSet<(i32, i32)> = cells.into();
    land.insert((9, 48));
    let ground = Ground {
        rows: ROWS,
        reduced: 1,
        max_zoom: 9,
        step_cm: opts(9).step_cm,
        level: 3,
        land: land.into(),
        overview: Overview::open(&coarse).unwrap(),
    };
    let all = roots::roots(cells);
    assert_eq!(all.len(), 4, "{all:?}");
    let mut pieces = Vec::new();
    for root in &all {
        let near = geosource::cells::around(*root, roots::MARGIN);
        let of = |c: &(i32, i32)| Input {
            cell: *c,
            path: sheets.join(format!("{}_{}.tif", c.1, c.0)),
            reduced: 1,
            foreign: false,
        };
        let inputs: Vec<Input> = near.iter().filter(|c| cells.contains(c)).map(of).collect();
        let out = dir.path().join(roots::name(*root));
        assert_eq!(roots::made_of(&out), None);
        roots::make(&ground, *root, &inputs, [7; 32], &out).unwrap();
        assert_eq!(roots::made_of(&out), Some([7; 32]));
        pieces.push(out);
    }
    let out = dir.path().join("joined.jgf");
    let join = |to: &Path| roots::join(&ground, &pieces, to, &opts(9), &|_, _| {});
    join(&out).unwrap();
    let joined = read_deep(&out);
    let file = Container::open(&out, FileKind::Raster).unwrap();
    let blobs = file.blobs(BLOBS).unwrap();
    let paris = blobs.get(TileId { z: 7, x: 64, y: 44 }.key()).unwrap();
    let all = 21_845 + joined.len() as u64;
    assert_eq!(blobs.len(), all, "the overview stays");
    assert!(HeightTile::decode(paris.unwrap()).unwrap().at(9, 9) == Some(70.0));
    let mut same = 0;
    for (t, h) in whole.iter().filter(|(t, _)| t.z > 7) {
        for (i, (a, b)) in h.heights().iter().zip(joined[t].heights()).enumerate() {
            assert!(!b.is_nan(), "{t:?} has a hole");
            let n = CELLS as f64 * f64::from(1u32 << t.z);
            let at = |t: u32, i: usize| (f64::from(t) * CELLS as f64 + i as f64) / n;
            let (lon, lat) = unproject(at(t.x, i % SAMPLES), at(t.y, i / SAMPLES));
            // Inside of the cells nothing tells the two ways apart.
            if (10.05..11.95).contains(&lon) && (48.05..49.95).contains(&lat) {
                assert_eq!(a, b, "{t:?} {lon} {lat}");
                same += 1;
            } else if t.z == 9 && lon < 9.9 && (48.05..48.95).contains(&lat) {
                assert!((b - 70.0).abs() < 0.2, "land that was not taken: {b}");
            } else if t.z == 9 && (lon > 12.05 || lat > 50.05 || lat < 47.95) {
                assert!(b.abs() < 0.2, "sea at {lon} {lat}: {b}");
            }
        }
    }
    assert!(same > 100_000, "{same}");

    // A piece that was damaged on the disk is told, not used.
    let mut bytes = std::fs::read(&pieces[1]).unwrap();
    let n = bytes.len();
    bytes[n / 2] ^= 1;
    std::fs::write(&pieces[1], bytes).unwrap();
    assert!(join(&dir.path().join("again.jgf")).is_err());
}

/// A cell of another collection lies on the grid of the others.
#[test]
fn a_coarser_cell_fills_a_gap() {
    let dir = tempfile::tempdir().unwrap();
    let slope = |x: f64, y: f64| (100.0 * (x - 45.0) + 50.0 * (y - 39.0)) as f32;
    let coarse = dir.path().join("coarse.jgf");
    flat(&coarse, 0.0);
    let fine = dir.path().join("fine");
    let other = dir.path().join("other");
    std::fs::create_dir(&fine).unwrap();
    std::fs::create_dir(&other).unwrap();
    cell(&fine, 45, 39, slope);
    cell(&other, 46, 39, slope);
    let ground = Ground {
        rows: ROWS,
        reduced: 1,
        max_zoom: 9,
        step_cm: 10,
        level: 3,
        land: HashSet::from([(45, 39), (46, 39)]).into(),
        overview: Overview::open(&coarse).unwrap(),
    };
    let input = |dir: &Path, w: i32, foreign| Input {
        cell: (w, 39),
        path: dir.join(format!("39_{w}.tif")),
        reduced: 1,
        foreign,
    };
    let inputs = [input(&other, 46, true), input(&fine, 45, false)];
    let mut pieces = Vec::new();
    for root in roots::roots([(45, 39), (46, 39)]) {
        let out = dir.path().join(roots::name(root));
        roots::make(&ground, root, &inputs, [0; 32], &out).unwrap();
        pieces.push(out);
    }
    let out = dir.path().join("joined.jgf");
    roots::join(&ground, &pieces, &out, &opts(9), &|_, _| {}).unwrap();
    let mut seen = 0;
    for (_, lon, lat, h) in samples(&read_deep(&out)).filter(|s| s.0.z == 9) {
        if (45.1..46.9).contains(&lon) && (39.1..39.9).contains(&lat) {
            let (h, want) = (h.unwrap(), slope(lon, lat));
            assert!((h - want).abs() < 0.3, "{lon} {lat}: {h}, not {want}");
            seen += 1;
        }
    }
    assert!(seen > 20, "{seen}");
}
