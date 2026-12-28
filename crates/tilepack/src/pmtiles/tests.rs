use super::*;
use std::path::Path;

fn options() -> Options {
    let about = serde_json::json!({"name": "Test", "attribution": "Nobody"});
    Options::pictures(TileType::Png, about)
}

/// Every tile of zooms 0..=`z`; every third one is the same.
fn full(path: &Path, z: u8, backwards: bool) -> Summary {
    let mut w = Writer::create(path, options()).unwrap();
    let mut all: Vec<_> = (0..first_id(z + 1)).collect();
    if backwards {
        all.reverse();
    }
    for id in all {
        let (z, x, y) = tile_of(id).unwrap();
        w.add(z, x, y, &body(id)).unwrap();
    }
    w.finish().unwrap()
}

fn body(id: u64) -> Vec<u8> {
    if id % 100 < 30 {
        return b"sea".to_vec();
    }
    let noise = blake3::hash(&id.to_le_bytes()).as_bytes()[0];
    format!("tile {id} {}", "x".repeat(noise.into())).into_bytes()
}

#[test]
fn numbers_are_those_of_the_specification() {
    // The table of the specification.
    for (id, t) in [
        (0, (0, 0, 0)),
        (1, (1, 0, 0)),
        (2, (1, 0, 1)),
        (3, (1, 1, 1)),
        (4, (1, 1, 0)),
        (5, (2, 0, 0)),
        (19_078_479, (12, 3423, 1763)),
    ] {
        assert_eq!(tile_id(t.0, t.1, t.2), Some(id));
        assert_eq!(tile_of(id), Some(t));
    }
    let most = (1u32 << 31) - 1;
    let id = tile_id(31, most, most).unwrap();
    assert_eq!(tile_of(id), Some((31, most, most)));
    assert_eq!(tile_of(u64::MAX), None);
    assert_eq!(tile_id(1, 2, 0), None);
    assert_eq!(tile_id(32, 0, 0), None);
}

#[test]
fn what_is_written_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.pmtiles");
    // 21 845 tiles do not fit the root directory.
    let made = full(&path, 7, false);
    let r = Reader::open(&path).unwrap();
    r.check().unwrap();
    let h = r.header();
    assert!(h.leaves.1 > 0 && h.clustered);
    assert_eq!((h.min_zoom, h.max_zoom), (0, 7));
    assert_eq!((h.tiles, made.tiles), (21_845, 21_845));
    assert!(h.entries < h.tiles && h.contents == made.contents && h.contents < h.entries);
    assert_eq!(made.bytes, std::fs::metadata(&path).unwrap().len());
    assert_eq!(r.metadata().unwrap()["attribution"], "Nobody");
    for id in (0..21_845).step_by(7) {
        let (z, x, y) = tile_of(id).unwrap();
        assert_eq!(r.get(z, x, y).unwrap().unwrap(), body(id), "{id}");
    }
    assert_eq!(r.get(8, 0, 0).unwrap(), None);
    assert_eq!(r.get(3, 8, 0).unwrap(), None);
    let mut next = 0;
    r.for_each(|(z, x, y), tile| {
        assert_eq!(tile_id(z, x, y), Some(next));
        assert_eq!(tile, body(next));
        next += 1;
        Ok(())
    })
    .unwrap();
    assert_eq!(next, 21_845);

    // The order in which tiles come does not matter.
    let other = dir.path().join("b.pmtiles");
    full(&other, 7, true);
    assert!(std::fs::read(&path).unwrap() == std::fs::read(&other).unwrap());
}

#[test]
fn wrong_use_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.pmtiles");
    let mut w = Writer::create(&path, options()).unwrap();
    assert!(w.add(1, 2, 0, b"x").is_err());
    w.add(1, 1, 0, b"x").unwrap();
    w.add(1, 1, 0, b"y").unwrap();
    assert!(w.finish().is_err());
    let w = Writer::create(&path, options()).unwrap();
    assert!(w.finish().is_err());
    // Neither the target nor anything else is left.
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn damaged_archives_are_errors() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.pmtiles");
    full(&path, 2, false);
    let good = std::fs::read(&path).unwrap();
    let read = |bytes: &[u8]| -> Result<()> {
        std::fs::write(&path, bytes).unwrap();
        let r = Reader::open(&path)?;
        for id in 0..21 {
            let (z, x, y) = tile_of(id).unwrap();
            r.get(z, x, y)?;
        }
        r.for_each(|_, _| Ok(()))?;
        r.check()
    };
    read(&good).unwrap();
    for cut in [0, 7, 126, 127, 200, good.len() - 1] {
        assert!(read(&good[..cut]).is_err(), "{cut}");
    }
    for i in 0..good.len() {
        for flip in [0x01, 0x80, 0xff] {
            let mut bad = good.clone();
            bad[i] ^= flip;
            let _ = read(&bad); // An error or other tiles, no panic.
        }
    }

    // Damage under the packing.
    let mut h = Header::parse(&good).unwrap();
    h.internal = Compression::None;
    let archive = |mut h: Header, root: &[u8], leaves: &[u8]| {
        h.root = (127, root.len() as u64);
        h.metadata = (127, 0);
        h.leaves = (127 + root.len() as u64, leaves.len() as u64);
        h.data = (h.leaves.0 + h.leaves.1, 10);
        [&h.write(), root, leaves, &[1; 10]].concat()
    };
    let e = |id, offset, len, run| Entry {
        id,
        offset,
        len,
        run,
    };
    let dir = |e: &[Entry]| put_directory(e);
    (h.tiles, h.entries) = (0, 0);
    read(&archive(h.clone(), &dir(&[e(0, 0, 10, 1)]), &[])).unwrap();
    // Outside of the tiles; a run over the end; number beyond the grid.
    for bad in [
        dir(&[e(0, 1, 10, 1)]),
        dir(&[e(0, u64::MAX - 10, 9, 1)]),
        dir(&[e(0, 0, 1, u32::MAX)]),
        dir(&[e(0, 0, 1, 3), e(2, 0, 1, 1)]),
        dir(&[e(u64::MAX, 0, 1, 1)]),
        // The first offset must not lean on nothing; count without entries.
        vec![1, 0, 1, 1, 0],
        vec![255, 255, 255, 127, 0],
        vec![0],
    ] {
        assert!(read(&archive(h.clone(), &bad, &[])).is_err(), "{bad:?}");
    }
    // A leaf that leads to itself.
    let own = dir(&[e(0, 0, 5, 0)]);
    assert_eq!(own.len(), 5);
    assert!(read(&archive(h.clone(), &own, &own)).is_err());
    // A directory that unpacks to much more than allowed.
    let bomb = Compression::Gzip.pack(&vec![0; 64 << 20]).unwrap();
    h.internal = Compression::Gzip;
    if bomb.len() < HEAD - HEADER {
        assert!(read(&archive(h, &bomb, &[])).is_err());
    } else {
        assert!(Compression::Gzip.unpack(&bomb, 4 << 20).is_err());
    }
}
