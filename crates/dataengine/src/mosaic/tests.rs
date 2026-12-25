//! Sheets that are written here, and what becomes of them.

use super::*;
use crate::formats::wms;
use std::io::Write;

const SIZE: usize = 60;

/// A sheet of 60 × 60 samples with its north-west corner at `west`, `north`.
fn sheet(dir: &Path, west: i32, north: i32, f: impl Fn(usize, usize) -> [u16; 4]) {
    let pixels = (0..64 * 64).flat_map(|i| {
        let (x, y) = (i % 64, i / 64);
        if x < SIZE && y < SIZE {
            f(x, y)
        } else {
            [0; 4]
        }
    });
    let raw: Vec<u8> = pixels.flat_map(u16::to_le_bytes).collect();
    let mut out = b"II\x2a\0\0\0\0\0".to_vec();
    let mut place = |d: Vec<u8>| {
        out.extend(&d);
        (out.len() - d.len()) as u32
    };
    let shorts = |v: &[u16]| v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
    let reals = |v: &[f64]| v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
    let len = raw.len() as u32;
    let data = place(raw);
    let step = 1.0 / SIZE as f64;
    let bits = place(shorts(&[16; 4]));
    let scale = place(reals(&[step, step, 0.0]));
    let tie = place(reals(&[0.0, 0.0, 0.0, west.into(), north.into(), 0.0]));
    let keys = place(shorts(&[1, 1, 0, 2, 1024, 0, 1, 2, 2048, 0, 1, 4326]));
    let tags: [(u16, u16, u32, u32); 13] = [
        (256, 4, 1, SIZE as u32),
        (257, 4, 1, SIZE as u32),
        (258, 3, 4, bits),
        (259, 4, 1, 1),
        (277, 4, 1, 4),
        (322, 4, 1, 64),
        (323, 4, 1, 64),
        (324, 4, 1, data),
        (325, 4, 1, len),
        (33550, 12, 3, scale),
        (33922, 12, 6, tie),
        (34735, 3, 12, keys),
        (42113, 2, 2, u32::from(b'0')),
    ];
    let at = out.len() as u32;
    out[4..8].copy_from_slice(&at.to_le_bytes());
    out.extend((tags.len() as u16).to_le_bytes());
    for (tag, kind, n, v) in tags {
        out.extend(tag.to_le_bytes());
        out.extend(kind.to_le_bytes());
        out.extend(n.to_le_bytes());
        out.extend(v.to_le_bytes());
    }
    out.extend([0; 4]);
    let name = dir.join(format!("{west}_{north}.tif"));
    std::fs::File::create(name)
        .unwrap()
        .write_all(&out)
        .unwrap();
}

fn source() -> Definition {
    let d = include_str!("../../sources/esa-worldcover-s2.toml");
    Definition::builtin("esa-worldcover-s2", d).unwrap()
}

fn run(dir: &Path, to: &Path) -> Result<Made> {
    let o = Options {
        max_zoom: None,
        within: Vec::new(),
        threads: 2,
    };
    make(&source(), Input::Directory(dir), to, &o, &mut |_, _| ())
}

fn rows(file: &Path) -> Vec<(u8, u32, u32, Vec<u8>)> {
    let c = Connection::open(file).unwrap();
    let mut q = c
        .prepare("SELECT z, x, y, data FROM tiles ORDER BY z, x, y")
        .unwrap();
    let all = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)));
    all.unwrap().map(Result::unwrap).collect()
}

/// The light at a place, from its tile.
fn light(s: &Sheets, z: u8, lon: f64, lat: f64) -> Light {
    let p = geocore::WorldPoint::from_coord(geocore::Coord::from_degrees(lon, lat));
    let t = TileId::containing(p, z);
    let (x, y) = geocore::mercator::project(lon, lat);
    let at = |v: f64, t: u32| ((v * f64::from(1u32 << z) - f64::from(t)) * SIDE as f64) as usize;
    let tile = s.tile(t).unwrap().unwrap();
    tile[at(y, t.y) * SIDE + at(x, t.x)]
}

#[test]
fn a_mosaic_becomes_a_file_the_engine_takes() {
    let dir = tempfile::tempdir().unwrap();
    for (w, n) in [(70, 50), (71, 50), (70, 51), (71, 51)] {
        sheet(dir.path(), w, n, |_, _| [2000, 1500, 1000, 3000]);
    }
    let to = dir.path().join("out.sqlite");
    let made = run(dir.path(), &to).unwrap();
    // 60 samples in a degree: 256 × 2^6 pixels in 360 degrees are not enough.
    assert_eq!(made.zooms.last().unwrap().zoom, 7);
    assert_eq!((made.sheets, made.kept, made.zooms.len()), (4, 0, 8));
    let part = beside(&to, ".part");
    assert!(!part.exists() && !work(&part).exists());
    let all = rows(&to);
    for (.., data) in &all {
        assert!(!wms::check_whole(data).unwrap().1);
    }
    // Again: the file is there. Another one is the same to the byte.
    assert!(run(dir.path(), &to).is_err());
    let second = dir.path().join("second.sqlite");
    run(dir.path(), &second).unwrap();
    assert!(rows(&second) == all);

    let bench = crate::testing::Bench::new(crate::Mode::AirGapped);
    let e = bench.open();
    let id = "esa-worldcover-s2";
    let r = e.import_pictures(id, &to, &mut |_, _| true).unwrap();
    assert_eq!((r.state, r.error), (crate::RunState::Done, None));
    assert_eq!(r.added as usize, all.len());
    // The source may go to 14, this file does not.
    let day = &e.days(id, None).unwrap()[0];
    assert_eq!((day.zoom, day.current), (Some(7), true));
    let (z, x, y, data) = &all[3];
    let got = e.picture(id, 1, (*z, *x, *y)).unwrap().unwrap();
    assert_eq!(got.bytes, *data);
    // Sharper pictures of the same year replace them.
    let o = Options {
        max_zoom: Some(6),
        within: Vec::new(),
        threads: 1,
    };
    let third = dir.path().join("third.sqlite");
    make(
        &source(),
        Input::Directory(dir.path()),
        &third,
        &o,
        &mut |_, _| (),
    )
    .unwrap();
    e.import_pictures(id, &third, &mut |_, _| true).unwrap();
    let day = &e.days(id, None).unwrap()[0];
    assert_eq!((day.version, day.zoom, day.current), (2, Some(6), true));
}

#[test]
fn a_stopped_run_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    // Far from each other: two branches.
    for w in [50, 80] {
        sheet(dir.path(), w, 50, |x, y| {
            [x as u16 * 50 + 1, y as u16 * 50 + 1, 900, 9]
        });
    }
    let whole = dir.path().join("whole.sqlite");
    run(dir.path(), &whole).unwrap();

    let to = dir.path().join("out.sqlite");
    let part = beside(&to, ".part");
    let o = Options {
        max_zoom: None,
        within: Vec::new(),
        threads: 1,
    };
    let stop = std::panic::AssertUnwindSafe(|| {
        make(
            &source(),
            Input::Directory(dir.path()),
            &to,
            &o,
            &mut |done, _| {
                assert!(done < 1, "stopped");
            },
        )
    });
    assert!(std::panic::catch_unwind(stop).is_err());
    assert!(part.exists() && !to.exists());
    let made = run(dir.path(), &to).unwrap();
    assert_eq!(made.kept, 1);
    assert!(rows(&to) == rows(&whole));

    // Other sheets: what was done is of no use. A stranger's file stays.
    std::fs::remove_file(&to).unwrap();
    let stop = std::panic::AssertUnwindSafe(|| {
        make(
            &source(),
            Input::Directory(dir.path()),
            &to,
            &o,
            &mut |done, _| assert!(done < 1),
        )
    });
    assert!(std::panic::catch_unwind(stop).is_err());
    sheet(dir.path(), 60, 50, |_, _| [500; 4]);
    assert_eq!(run(dir.path(), &to).unwrap().kept, 0);
    std::fs::remove_file(&to).unwrap();
    std::fs::write(&part, b"mine").unwrap();
    assert!(run(dir.path(), &to).is_err());
    assert_eq!(std::fs::read(&part).unwrap(), b"mine");
    std::fs::rename(&part, work(&part)).unwrap();
    assert!(run(dir.path(), &to).is_err());
    assert_eq!(std::fs::read(work(&part)).unwrap(), b"mine");
}

#[test]
fn colors_stand_where_they_were() {
    let dir = tempfile::tempdir().unwrap();
    // A slope over both sheets: any shift or seam would break it.
    for w in [70i32, 71] {
        sheet(dir.path(), w, 50, move |x, y| {
            let x = (w - 70) as u16 * SIZE as u16 + x as u16;
            [1000 + 10 * x, 1000 + 10 * y as u16, 2000, 1]
        });
    }
    let s = Sheets::open(dir.path(), None, None).unwrap();
    for (lon, lat) in [(70.4, 49.5), (70.99, 49.3), (71.0, 49.7), (71.013, 49.41)] {
        let z = 12; // Much finer than the samples.
        let v = light(&s, z, lon, lat);
        let want = [
            1000.0 + 10.0 * ((lon - 70.0) * 60.0 - 0.5),
            1000.0 + 10.0 * ((50.0 - lat) * 60.0 - 0.5),
        ];
        for i in 0..2 {
            // A hundredth of a sample is 0.1; the pixel has a size as well.
            assert!(
                (v[i] / v[3] - want[i] as f32).abs() < 0.3,
                "{lon} {lat}: {v:?} {want:?}"
            );
        }
        assert!((v[3] - 1.0).abs() < 1e-3);
    }
}

#[test]
fn what_is_not_known_is_transparent() {
    let dir = tempfile::tempdir().unwrap();
    // A hole and black water.
    sheet(dir.path(), 70, 50, |x, y| match (x / 10, y / 10) {
        (3, 3) => [0; 4],
        (1, 3) => [0, 0, 0, 40],
        _ => [3000; 4],
    });
    let s = Sheets::open(dir.path(), None, None).unwrap();
    let at = |lon, lat| light(&s, 10, lon, lat);
    assert_eq!(at(70.0 + 35.0 / 60.0, 50.0 - 35.0 / 60.0), [0.0; 4]);
    let water = at(70.0 + 15.0 / 60.0, 50.0 - 35.0 / 60.0);
    assert!(water[3] == 1.0 && water[0] <= 1.0);
    // Beside the hole nothing gets darker.
    let edge = at(70.0 + 30.05 / 60.0, 50.0 - 35.0 / 60.0);
    assert!(edge[3] > 0.2 && edge[3] < 0.8);
    assert!((edge[0] / edge[3] - 3000.0).abs() < 1.0);
    // Where no sheet follows, it goes out little by little.
    let share = |lon| at(lon, 49.3)[3];
    assert!(share(70.004) < 0.05 && share(70.1) < share(70.11) && share(70.3) == 1.0);
}

#[test]
fn wrong_sheets_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let why = |dir: &Path| format!("{:#}", Sheets::open(dir, None, None).err().unwrap());
    assert!(why(dir.path()).contains("no .tif"));
    std::fs::write(dir.path().join("a.tif"), b"II\x2a\0").unwrap();
    assert!(why(dir.path()).contains("a.tif"));
    std::fs::remove_file(dir.path().join("a.tif")).unwrap();
    sheet(dir.path(), 70, 50, |_, _| [1; 4]);
    std::fs::copy(dir.path().join("70_50.tif"), dir.path().join("b.tif")).unwrap();
    assert!(why(dir.path()).contains("two sheets"));
}

#[test]
fn a_flat_jpeg_is_flat() {
    let d = encode::jpeg(&vec![[200, 120, 40]; SIDE * SIDE]);
    assert_eq!(wms::check_whole(&d).unwrap(), ("image/jpeg", false));
    // Nothing changes from block to block: six codes for each of them.
    assert!(d.len() < 3000, "{}", d.len());
}

#[test]
fn an_outline_ends_the_picture_softly() {
    let dir = tempfile::tempdir().unwrap();
    sheet(dir.path(), 70, 50, |_, _| [3000; 4]);
    let corner = |lon, lat| geocore::Coord::from_degrees(lon, lat);
    let outline = Polygon {
        outer: vec![
            corner(70.2, 49.2),
            corner(70.5, 49.2),
            corner(70.5, 49.8),
            corner(70.2, 49.8),
        ],
        holes: Vec::new(),
    };
    let edge = edge::Edge::new(&[outline]).unwrap();
    // A degree of longitude is 0.65 of one of latitude here.
    for (lon, lat, want) in [
        (70.3, 49.5, 0.0),
        (70.7, 49.5, 0.2 * 0.6494),
        (70.3, 49.1, 0.1),
        (71.5, 49.5, edge::SOFT),
        (10.0, 0.0, edge::SOFT),
    ] {
        let got = edge.away(lon, lat);
        assert!((got - want).abs() < 0.021, "{lon} {lat}: {got}");
    }
    let s = Sheets::open(dir.path(), Some(edge), None).unwrap();
    let share = |lon| light(&s, 10, lon, 49.5)[3];
    assert_eq!(share(70.4), 1.0);
    assert!(share(70.6) > share(70.7) && share(70.7) > share(70.8) && share(70.8) > 0.0);
    let far = geocore::WorldPoint::from_coord(corner(70.99, 49.99));
    assert!(s.tile(TileId::containing(far, 12)).unwrap().is_none());
}

#[test]
fn a_thinned_sample_stands_in_its_corner() {
    let dir = tempfile::tempdir().unwrap();
    sheet(dir.path(), 70, 50, |x, y| {
        [1000 + 10 * x as u16, 1000 + 10 * y as u16, 2000, 1]
    });
    let at = |original| {
        let s = Sheets::open(dir.path(), None, original).unwrap();
        let v = light(&s, 12, 70.5, 49.5);
        [v[0] / v[3], v[1] / v[3]]
    };
    let (plain, thin) = (at(None), at(Some(SIZE * 8)));
    // Sample 30 begins here: 29.5 if it is the middle of a square, 29.94 if
    // the first of eight.
    for i in 0..2 {
        assert!((plain[i] - 1295.0).abs() < 0.3, "{plain:?}");
        assert!((thin[i] - plain[i] - 4.375).abs() < 0.01, "{thin:?}");
    }
    assert_eq!(at(Some(SIZE)), plain);
}

/// Copies sheets from one directory to another when they are asked for.
struct Courier {
    from: std::path::PathBuf,
    to: std::path::PathBuf,
    /// Branches that still need a sheet.
    left: std::sync::Mutex<std::collections::BTreeMap<(i32, i32), usize>>,
    /// Fails at this one.
    lost: Option<(i32, i32)>,
}

const FOUR: [(i32, i32); 4] = [(70, 49), (71, 49), (70, 50), (71, 50)];

fn under(branch: TileId) -> Vec<(i32, i32)> {
    let mut all = geosource::cells::around(branch, 0.02);
    all.retain(|c| FOUR.contains(c));
    all
}

fn file((w, s): (i32, i32)) -> String {
    format!("{w}_{}.tif", s + 1)
}

impl Feed for Courier {
    fn plan(&mut self, branches: &[TileId]) -> Result<()> {
        let mut left = self.left.lock().unwrap();
        left.clear();
        for c in branches.iter().flat_map(|b| under(*b)) {
            *left.entry(c).or_default() += 1;
        }
        Ok(())
    }

    fn bring(&self, branch: TileId) -> Result<()> {
        for c in under(branch) {
            ensure!(self.lost != Some(c), "lost");
            std::fs::copy(self.from.join(file(c)), self.to.join(file(c)))?;
        }
        Ok(())
    }

    fn finish(&self, branch: TileId) -> Vec<(i32, i32)> {
        let mut left = self.left.lock().unwrap();
        let mut last = |c: &(i32, i32)| {
            let n = left.get_mut(c).unwrap();
            *n -= 1;
            *n == 0
        };
        let gone: Vec<_> = under(branch).into_iter().filter(|c| last(c)).collect();
        for c in &gone {
            std::fs::remove_file(self.to.join(file(*c))).unwrap();
        }
        gone
    }
}

#[test]
fn sheets_that_come_later_make_the_same_file() {
    let dir = tempfile::tempdir().unwrap();
    let (from, to) = (dir.path().join("from"), dir.path().join("to"));
    std::fs::create_dir(&from).unwrap();
    std::fs::create_dir(&to).unwrap();
    for (w, s) in FOUR {
        sheet(&from, w, s + 1, |x, y| {
            [1000 + 20 * x as u16, 900 + 15 * y as u16, 800, 3000]
        });
    }
    let whole = dir.path().join("whole.sqlite");
    run(&from, &whole).unwrap();
    let out = dir.path().join("later.sqlite");
    let go = |lost| {
        let mut feed = Courier {
            from: from.clone(),
            to: to.clone(),
            left: Default::default(),
            lost,
        };
        let sheets = Later {
            sheets: FOUR.map(|c| (c, to.join(file(c)))).into(),
            reduced: 1,
            size: SIZE,
        };
        let id = "four".to_owned();
        let feed = &mut feed;
        let o = Options {
            max_zoom: None,
            within: Vec::new(),
            threads: 1,
        };
        let input = Input::Later { sheets, id, feed };
        make(&source(), input, &out, &o, &mut |_, _| ())
    };
    // The way of a sheet breaks off; the next run goes on.
    assert!(go(Some((71, 49))).is_err());
    assert!(!out.exists());
    go(None).unwrap();
    assert!(rows(&out) == rows(&whole));
    assert_eq!(
        std::fs::read_dir(&to).unwrap().count(),
        0,
        "all are deleted"
    );
}
