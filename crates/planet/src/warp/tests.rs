use super::*;
use crate::read::Grid;
use geocore::body::MOON;

fn field(lon: f64, lat: f64) -> f64 {
    let ((sl, cl), (sp, cp)) = (lon.to_radians().sin_cos(), lat.to_radians().sin_cos());
    3000.0 * sp + 2000.0 * cp * cl - 1500.0 * cp * sl
}

fn globe(w: usize, h: usize, west: f64, f: impl Fn(f64, f64) -> f64) -> Raster {
    let step = 360.0 / w as f64;
    let mut data = Vec::new();
    for (r, c) in (0..h).flat_map(|r| (0..w).map(move |c| (r, c))) {
        let (lon, lat) = (
            west + (c as f64 + 0.5) * step,
            90.0 - (r as f64 + 0.5) * step,
        );
        data.push(f(lon, lat) as f32);
    }
    Raster::from_memory(Grid::whole(w, h, west), w, h, &data).unwrap()
}

fn corners(s: &Sources, frame: Frame, t: TileId) -> Vec<f32> {
    s.warper(frame).tile(t, Layout::Corners).unwrap()
}

#[test]
fn every_frame_has_the_field_and_no_seams() {
    let s = Part::everywhere(globe(720, 360, 0.0, field));
    let s = Sources::new(vec![s], &MOON, false).unwrap();
    let n = Layout::Corners.side();
    for frame in Frame::ALL {
        for z in [0u8, 2] {
            let last = (1u32 << z) - 1;
            for y in 0..=last {
                let row: Vec<Vec<f32>> = (0..=last)
                    .map(|x| corners(&s, frame, TileId::new(z, x, y).unwrap()))
                    .collect();
                for (x, t) in row.iter().enumerate() {
                    // The right edge is the left one of the next, over 180° too.
                    let next = &row[(x + 1) % row.len()];
                    for r in 0..n {
                        assert_eq!(t[r * n + n - 1].to_bits(), next[r * n].to_bits());
                    }
                    let id = TileId::new(z, x as u32, y).unwrap();
                    for i in (0..n * n).step_by(97) {
                        let (px, py) = position(id, Layout::Corners, i % n, i / n);
                        let side = 256.0 * f64::from(1u32 << z);
                        let (lon, lat) = unproject(px / side, py / side);
                        let (lon, lat) = frame.inverse(lon, lat);
                        let off = (f64::from(t[i]) - field(lon, lat)).abs();
                        assert!(off < 4.0, "{frame:?} {id:?} {lon} {lat}: {off}");
                    }
                }
            }
        }
    }
}

#[test]
fn the_pole_is_one_place() {
    // Every meridian has its own number: only the pole itself mixes them.
    let s = Part::everywhere(globe(360, 180, -180.0, field));
    let s = Sources::new(vec![s], &MOON, false).unwrap();
    let n = Layout::Corners.side();
    for (frame, lat) in [(Frame::North, 90.0), (Frame::South, -90.0)] {
        let four = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(x, y)| {
            let t = corners(&s, frame, TileId::new(1, x, y).unwrap());
            t[(1 - y as usize) * (n - 1) * n + (1 - x as usize) * (n - 1)]
        });
        assert!(
            four.iter().all(|v| v.to_bits() == four[0].to_bits()),
            "{four:?}"
        );
        assert!((f64::from(four[0]) - field(0.0, lat)).abs() < 1.0);
    }
}

#[test]
fn coarse_samples_are_means() {
    // Stripes of a sample: the mean is zero, any one sample is not.
    let stripes = |lon: f64, lat: f64| {
        let odd = (lon.floor() + lat.floor()).rem_euclid(2.0);
        if odd == 0.0 { 1000.0 } else { -1000.0 }
    };
    let s = Part::everywhere(globe(360, 180, 0.0, stripes));
    let s = Sources::new(vec![s], &MOON, false).unwrap();
    let t = TileId::new(0, 0, 0).unwrap();
    let mut w = s.warper(Frame::Main);
    let mut out = [0.0];
    // Sixteen times coarser than the source.
    for i in 1..15 {
        let x = f64::from(i);
        w.sample(0, x * 16.0 + 0.3, 128.0, &mut out).unwrap();
        assert!(out[0].abs() <= 1000.0);
    }
    let all = w.tile(t, Layout::Centres).unwrap();
    let mean = all.iter().map(|v| f64::from(*v)).sum::<f64>() / all.len() as f64;
    assert!(mean.abs() < 30.0, "{mean}");
}

#[test]
fn a_polar_map_comes_in_without_a_step() {
    let base = Part::everywhere(globe(360, 180, 0.0, |_, _| 100.0));
    let (n, metres) = (300, 7000.0);
    let grid = Grid::polar(false, n, n, metres, MOON.radius);
    let polar = Raster::from_memory(grid, n, n, &vec![200.0; n * n]).unwrap();
    let s = Sources::new(vec![base, Part::polar(polar, 60.0)], &MOON, false).unwrap();
    let mut w = s.warper(Frame::Main);
    let mut at = |lat: f64| {
        let (_, y) = geocore::mercator::project(0.0, lat);
        let mut out = [0.0];
        w.sample(4, 77.0, y * 4096.0, &mut out).unwrap();
        out[0]
    };
    assert_eq!((at(-70.0), at(59.9), at(64.0)), (100.0, 100.0, 200.0));
    let mut last = 100.0;
    for i in 0..=40 {
        let v = at(60.0 + f64::from(i) * 0.1);
        assert!(v >= last - 1e-3 && v - last < 10.0);
        last = v;
    }
}

#[test]
fn gaps_and_names() {
    let holes = |lon: f64, lat: f64| {
        if lon > 90.0 && lat > 0.0 {
            f64::NAN
        } else {
            7.0
        }
    };
    let s = Part::everywhere(globe(360, 180, 0.0, holes));
    let s = Sources::new(vec![s], &MOON, false).unwrap();
    let t = corners(&s, Frame::Main, TileId::new(0, 0, 0).unwrap());
    let at = |c: usize, r: usize| t[r * 257 + c];
    assert!(at(230, 60).is_nan() && at(20, 60).is_nan());
    assert_eq!((at(150, 60), at(230, 200)), (7.0, 7.0));
    // Names are taken as they are, at the edges too.
    let kinds = |lon: f64, _: f64| if lon > 100.0 { 5.0 } else { 9.0 };
    let s = Part::everywhere(globe(360, 180, 0.0, kinds));
    let s = Sources::new(vec![s], &MOON, true).unwrap();
    let t = corners(&s, Frame::North, TileId::new(1, 0, 1).unwrap());
    assert!(t.iter().all(|v| *v == 5.0 || *v == 9.0));
}

#[test]
fn polar_frames_have_the_pole_and_an_overview() {
    assert_eq!(tiles(Frame::Main, 3).len(), 64);
    assert_eq!(tiles(Frame::North, 4).len(), 256);
    for z in 5..9 {
        let few = tiles(Frame::South, z);
        // A cap of 30° is a disc of a twelfth of the map around the middle.
        let disc = std::f64::consts::PI * (4f64.powi(z.into())) * 0.0875 * 0.0875;
        assert!(few.len() as f64 > disc && (few.len() as f64) < disc * 2.0 + 60.0);
        for t in &few {
            assert!(is_built(Frame::South, t.parent().unwrap()));
        }
        let n = 1u32 << z;
        let all = (0..n).flat_map(|y| (0..n).filter_map(move |x| TileId::new(z, x, y)));
        assert_eq!(
            all.filter(|t| is_built(Frame::South, *t)).count(),
            few.len()
        );
    }
}

#[test]
fn tiles_out_of_reach_are_empty() {
    for south in [false, true] {
        let (n, metres) = (80, 5000.0);
        let grid = Grid::polar(south, n, n, metres, MOON.radius);
        let cap = Raster::from_memory(grid, n, n, &vec![1.0; n * n]).unwrap();
        let edge = cap.grid.reach(n, n).unwrap();
        let s = Sources::new(vec![Part::polar(cap, edge)], &MOON, false).unwrap();
        for frame in Frame::ALL {
            let mut w = s.warper(frame);
            let mut skipped = 0;
            for t in tiles(frame, 5) {
                if !s.reach(frame, t) {
                    skipped += 1;
                    let v = w.tile(t, Layout::Corners).unwrap();
                    assert!(v.iter().all(|v| v.is_nan()), "{frame:?} {t:?}");
                }
            }
            assert!(frame != Frame::Main || skipped > 800, "{skipped}");
        }
    }
}

#[test]
fn a_small_copy_gives_the_same_overview() {
    // Heights of 16 bits in a file that does not fit into the cache.
    let dir = tempfile::tempdir().unwrap();
    let (w, h) = (23_040usize, 11_520usize);
    let ground = |lon: f64, lat: f64| {
        let (lon, lat) = (lon.to_radians(), lat.to_radians());
        3000.0 * lat.sin() + 2000.0 * lat.cos() * (3.0 * lon).cos()
    };
    let mut data = Vec::with_capacity(w * h * 2);
    for r in 0..h {
        let lat = 90.0 - (r as f64 + 0.5) * 180.0 / h as f64;
        for c in 0..w {
            let lon = (c as f64 + 0.5) * 360.0 / w as f64;
            data.extend((ground(lon, lat).round() as i16).to_le_bytes());
        }
    }
    std::fs::write(dir.path().join("A.IMG"), data).unwrap();
    let label = format!(
        "PDS_VERSION_ID = PDS3\r\n^IMAGE = \"A.IMG\"\r\nOBJECT = IMAGE\r\nLINES = {h}\r\n\
         LINE_SAMPLES = {w}\r\nSAMPLE_TYPE = LSB_INTEGER\r\nSAMPLE_BITS = 16\r\nEND_OBJECT = IMAGE\r\n\
         OBJECT = IMAGE_MAP_PROJECTION\r\nMAP_PROJECTION_TYPE = \"SIMPLE CYLINDRICAL\"\r\n\
         A_AXIS_RADIUS = 1737.4 <km>\r\nCENTER_LATITUDE = 0\r\nCENTER_LONGITUDE = 180\r\n\
         MAP_RESOLUTION = 64 <pix/deg>\r\nMAXIMUM_LATITUDE = 90\r\nMINIMUM_LATITUDE = -90\r\n\
         WESTERNMOST_LONGITUDE = 0\r\nEASTERNMOST_LONGITUDE = 360\r\n\
         END_OBJECT = IMAGE_MAP_PROJECTION\r\nEND\r\n"
    );
    let path = dir.path().join("A.LBL");
    std::fs::write(&path, label).unwrap();
    let open = |kept: usize| {
        let r = Raster::open(&path, &MOON).unwrap().keep(kept);
        Sources::new(vec![Part::everywhere(r)], &MOON, false).unwrap()
    };
    let (large, small) = (open(1 << 30), open(64 << 20));
    large.prepare().unwrap();
    small.prepare().unwrap();
    assert!(large.warper(Frame::North).small[0].is_none());
    let (mut a, mut b) = (large.warper(Frame::North), small.warper(Frame::North));
    assert!(b.small[0].is_some());
    for (x, y) in [
        (0.0, 700.3),
        (1024.0, 1024.0),
        (1500.7, 300.2),
        (4095.5, 2048.5),
    ] {
        let (mut p, mut q) = ([0.0], [0.0]);
        a.sample(OVERVIEW, x, y, &mut p).unwrap();
        b.sample(OVERVIEW, x, y, &mut q).unwrap();
        assert!((p[0] - q[0]).abs() < 6.0, "{x} {y}: {p:?} {q:?}");
        // Deeper zooms take the file itself.
        a.sample(OVERVIEW + 1, x, y, &mut p).unwrap();
        b.sample(OVERVIEW + 1, x, y, &mut q).unwrap();
        assert_eq!(p, q);
    }
}
