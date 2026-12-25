//! Packed cells, on a part of the real data: `tests/data/README.md`.

use super::*;
use crate::cells::{BLOCK, TOP, find};
use hexgrid::Cell;
use std::io::Write;
use std::path::PathBuf;

const ID: &str = "kontur-population-world-400m";
const PEOPLE: f64 = 485_859.0;
const CELLS: u64 = 4988;

fn sample() -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/kontur_cells.gpkg.gz")
}

fn plain() -> Vec<u8> {
    let mut out = Vec::new();
    let file = std::fs::File::open(sample()).unwrap();
    std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(file), &mut out).unwrap();
    out
}

/// The sample with something changed.
fn changed(b: &Bench, name: &str, sql: &str) -> PathBuf {
    let path = b.dir.path().join(name);
    std::fs::write(&path, plain()).unwrap();
    let c = rusqlite::Connection::open(&path).unwrap();
    c.execute_batch(sql).unwrap();
    path
}

/// What the file itself says.
fn truth() -> Vec<(Cell, f64)> {
    let f = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(f.path(), plain()).unwrap();
    let c = rusqlite::Connection::open(f.path()).unwrap();
    let mut q = c.prepare("SELECT h3, population FROM population").unwrap();
    let rows = q
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get(1)?)))
        .unwrap();
    rows.map(|r| r.map(|(h, n)| (Cell::parse(&h).unwrap(), n)).unwrap())
        .collect()
}

fn take(e: &Engine, file: &std::path::Path) -> Run {
    e.import_cells(ID, file, &mut || true).unwrap()
}

fn parts_left(b: &Bench) -> usize {
    let all = std::fs::read_dir(b.dir.path().join("engine/sources")).unwrap();
    let part = |e: &std::fs::DirEntry| e.path().extension().is_some_and(|e| e == "part");
    all.filter(|e| part(e.as_ref().unwrap())).count()
}

#[test]
fn everything_in_the_file_is_there() {
    let b = Bench::new(Mode::AirGapped);
    let e = b.open();
    assert_eq!(e.source(ID).unwrap().current, None);
    assert!(e.cells(ID).unwrap().is_none());
    let r = take(&e, &sample());
    assert_eq!(
        (r.state, r.read, r.dropped.len()),
        (RunState::Done, CELLS, 0)
    );
    assert_eq!(parts_left(&b), 0);

    let s = e.source(ID).unwrap();
    assert_eq!(s.current.as_ref().unwrap().objects, CELLS);
    assert_eq!(s.by_category.values().sum::<u64>(), CELLS);
    assert_eq!(e.versions(ID).unwrap()[0].objects, CELLS);
    let all = e.cells(ID).unwrap().unwrap();
    let truth = truth();
    let mut sums: BTreeMap<Cell, (f64, u32)> = BTreeMap::new();
    for (c, n) in &truth {
        for r in 0..=TOP {
            let s = sums.entry(c.parent(r).unwrap()).or_default();
            *s = (s.0 + n, s.1 + 1);
        }
    }
    for r in 0..=TOP {
        let level = all.overview.level(r);
        assert!(level.is_sorted_by(|a, b| a.cell < b.cell));
        assert_eq!(level.iter().map(|s| s.people).sum::<f64>(), PEOPLE);
        assert_eq!(
            level.len(),
            sums.keys().filter(|c| c.resolution() == r).count()
        );
        for s in level {
            assert_eq!((s.people, s.cells), sums[&s.cell], "{}", s.cell);
        }
    }
    let mut found = Vec::new();
    for s in all.overview.level(BLOCK) {
        found.extend(all.block(s.cell).unwrap());
    }
    let mut truth = truth;
    truth.sort_by_key(|t| t.0);
    assert_eq!(found, truth);
    // One of the parents is a pentagon, and nobody lives in the sea.
    let blocks = all.overview.level(BLOCK);
    assert!(blocks.iter().any(|s| s.cell.is_pentagon()));
    let sea = Cell::at(geocore::Coord::from_degrees(-30.0, 0.0), BLOCK).unwrap();
    assert!(find(blocks, sea).is_none() && all.block(sea).unwrap().is_empty());

    // The same file again, unpacked, is the same version.
    let r = take(&e, &changed(&b, "same.gpkg", ""));
    assert_eq!((r.state, r.version), (RunState::Unchanged, Some(1)));
}

#[test]
fn outlines_for_the_map() {
    let b = Bench::new(Mode::AirGapped);
    let e = b.open();
    take(&e, &sample());
    let ask = |bbox: [f64; 4]| {
        let q = Query {
            bbox: Some(bbox),
            limit: 10_000,
            ..Query::default()
        };
        let (all, n) = e.query(ID, &q).unwrap();
        assert_eq!(
            (all.len() as u64, e.places(ID, &q).unwrap().len() as u64),
            (n, n)
        );
        all
    };
    let sum = |all: &[Object]| -> f64 {
        all.iter()
            .map(|o| o.props["population"].as_f64().unwrap())
            .sum()
    };
    // From afar large cells with everybody, near the finest.
    let world = ask([-180.0, -90.0, 180.0, 90.0]);
    assert!(sum(&world) == PEOPLE && world.len() <= 600);
    let city = ask([76.9, 43.21, 76.96, 43.26]);
    assert!(city.len() > 20 && city.iter().all(|o| o.id.starts_with("88")));
    let o = &city[0];
    assert_eq!(&e.object(ID, &o.id).unwrap(), o);
    assert!(o.category.is_some());
    let finer = Cell::parse(&o.id).unwrap().children(9).next().unwrap();
    assert!(matches!(
        e.object(ID, &finer.to_string()),
        Err(Error::NotFound)
    ));
    assert!(matches!(e.object(ID, "nothing"), Err(Error::NotFound)));
    // Both sides of the 180th meridian show the cells that lie over it.
    let ids = |all: Vec<Object>| -> std::collections::BTreeSet<String> {
        let two = |o: &Object| matches!(o.geometry, Shape::MultiPolygon(_));
        all.into_iter().filter(two).map(|o| o.id).collect()
    };
    let west = ids(ask([179.9, -17.0, 180.0, -16.7]));
    let east = ids(ask([-180.0, -17.0, -179.9, -16.7]));
    assert!(!west.is_empty() && west == east, "{west:?} {east:?}");
    // Only some categories, and no words: cells have no names.
    let q = Query {
        categories: vec!["p1000".into()],
        ..Query::default()
    };
    let some = e.places(ID, &q).unwrap();
    assert!(some.iter().all(|p| p.category.as_deref() == Some("p1000")));
    let q = Query {
        text: Some("x".into()),
        ..Query::default()
    };
    assert!(e.places(ID, &q).unwrap().is_empty());
}

#[test]
fn versions_rollback_and_a_package() {
    let b = Bench::new(Mode::AirGapped);
    let e = b.open();
    take(&e, &sample());
    let base = b.dir.path().join("whole.ndjson");
    e.export_layer(ID, None, None, &base).unwrap();

    let new = changed(
        &b,
        "new.gpkg",
        "UPDATE population SET population = population + 0.5 WHERE fid = 1;
         DELETE FROM population WHERE fid = 2;",
    );
    let r = take(&e, &new);
    assert_eq!((r.state, r.changed), (RunState::Done, 1), "only one block");
    let count = |e: &Engine| {
        let c = e.cells(ID).unwrap().unwrap();
        let people = c.overview.level(0).iter().map(|s| s.people).sum::<f64>();
        (c.overview.cells, people)
    };
    let now = count(&e);
    assert!(now.0 == CELLS - 1 && now.1.fract() == 0.5, "{now:?}");
    let update = b.dir.path().join("update.ndjson");
    let (head, _) = e.export_layer(ID, Some(1), None, &update).unwrap();
    assert_eq!((head.schema, head.base), (3, Some(1)));
    e.rollback(ID, 1).unwrap();
    assert_eq!(count(&e), (CELLS, PEOPLE));

    // Another server without a network: whole, then the difference.
    let far = Bench::new(Mode::AirGapped);
    let other = far.open();
    other
        .import_layers(std::slice::from_ref(&base), false)
        .unwrap();
    assert_eq!(count(&other), (CELLS, PEOPLE));
    other
        .import_layers(std::slice::from_ref(&update), true)
        .unwrap();
    assert_eq!(count(&other), now);
    assert_eq!(other.versions(ID).unwrap()[0].objects, CELLS - 1);
    let len = |p: &PathBuf| std::fs::metadata(p).unwrap().len();
    assert!(len(&update) * 2 < len(&base));

    // A cut has the blocks around it.
    let cut = b.dir.path().join("cut.ndjson");
    e.export_layer(ID, None, Some([76.0, 43.0, 78.0, 44.0]), &cut)
        .unwrap();
    let third = Bench::new(Mode::AirGapped);
    let third = third.open();
    third.import_layers(&[cut], false).unwrap();
    assert_eq!(count(&third), (72, 346_575.0));

    // Damaged ones change nothing.
    let text = std::fs::read_to_string(&base).unwrap();
    for (n, bad) in [
        text.replacen("\"data\":\"AQgA", "\"data\":\"AQcA", 1),
        text.replacen("\"resolution\":8", "\"resolution\":7", 1),
        text.replacen("{\"cells\":{\"id\":\"83", "{\"cells\":{\"id\":\"84", 1),
        text.replacen("{\"cells\":{", "{\"grid\":{", 1),
    ]
    .iter()
    .enumerate()
    {
        assert_ne!(*bad, text, "{n}");
        let file = b.dir.path().join("bad.ndjson");
        std::fs::write(&file, bad).unwrap();
        assert!(e.import_layers(&[file], true).is_err(), "{n}");
        assert_eq!(count(&e), (CELLS, PEOPLE));
    }
}

#[test]
fn what_is_wrong_in_a_file() {
    let b = Bench::new(Mode::AirGapped);
    let e = b.open();
    let mixed = changed(
        &b,
        "mixed.gpkg",
        "INSERT INTO population (h3, population) VALUES ('8820000001fffff', -1),
            ('872000000ffffff', 5), ('no cell', 5), (NULL, 5), ('8820000001fffff', 'many'),
            ('8820000001fffff', 0), ('8820000001fffff', 1e300), ('8820000001fffff', NULL);
         INSERT INTO population (h3, population) SELECT h3, 1 FROM population WHERE fid = 1;",
    );
    let r = take(&e, &mixed);
    let want = [
        ("bad_id", 3),
        ("bad_props", 4),
        ("duplicate", 1),
        ("empty", 1),
    ];
    let want = want.map(|(k, n)| (k.to_owned(), n));
    assert_eq!((r.state, r.dropped), (RunState::Done, want.into()));
    assert_eq!(e.source(ID).unwrap().current.unwrap().objects, CELLS);

    let cut = b.dir.path().join("cut.gpkg");
    std::fs::write(&cut, &plain()[..100_000]).unwrap();
    let packed = b.dir.path().join("cut.gz");
    let bytes = std::fs::read(sample()).unwrap();
    std::fs::write(&packed, &bytes[..bytes.len() / 2]).unwrap();
    let text = b.dir.path().join("text");
    std::fs::File::create(&text)
        .unwrap()
        .write_all(b"hello")
        .unwrap();
    let view = "ALTER TABLE population RENAME TO p; CREATE VIEW population AS SELECT * FROM p;";
    let computed = "ALTER TABLE population ADD COLUMN x AS (1);";
    for (file, code) in [
        (cut, "bad_format"),
        (packed, "bad_format"),
        (text, "bad_format"),
        (changed(&b, "v.gpkg", view), "no_records"),
        (changed(&b, "c.gpkg", computed), "bad_format"),
        (
            changed(&b, "n.gpkg", "ALTER TABLE population RENAME h3 TO h;"),
            "bad_mapping",
        ),
        (
            changed(&b, "e.gpkg", "DELETE FROM population;"),
            "nothing_readable",
        ),
    ] {
        let r = take(&e, &file);
        assert_eq!(
            (r.state, r.error.as_deref()),
            (RunState::Failed, Some(code)),
            "{file:?}"
        );
        assert_eq!(parts_left(&b), 0);
    }
    let r = e.import_cells(ID, &sample(), &mut || false).unwrap();
    // It may have been over before somebody asked.
    assert!([RunState::Cancelled, RunState::Unchanged].contains(&r.state));
    assert!(matches!(
        e.import_cells("kontur-population-world", &sample(), &mut || true),
        Err(Error::Invalid(_))
    ));
}

#[test]
fn from_the_network_only_when_it_is_new() {
    let b = Bench::new(Mode::Online);
    let e = b.open();
    assert!(
        !e.source(ID).unwrap().enabled,
        "large: only if it is wanted"
    );
    let body = std::fs::read(sample()).unwrap();
    let tag = |t: &'static str| {
        let body = body.clone();
        move |g: &net::Get| {
            let bytes = if g.range.is_some() {
                vec![0]
            } else {
                body.clone()
            };
            Ok(net::Reply {
                etag: Some(t.into()),
                ..reply(bytes)
            })
        }
    };
    b.answers(tag("\"1\""));
    let r = e.sync(ID, "manual").unwrap();
    assert_eq!((r.state, r.read), (RunState::Done, CELLS), "{r:?}");
    assert_eq!((b.requests(), parts_left(&b)), (2, 0));
    b.pass(4000);
    let r = e.sync(ID, "manual").unwrap();
    assert_eq!((r.state, b.requests()), (RunState::Unchanged, 3));
    b.answers(tag("\"2\""));
    b.pass(4000);
    let r = e.sync(ID, "manual").unwrap();
    assert_eq!((r.state, b.requests()), (RunState::Unchanged, 5));
    let t = e.test(&e.source(ID).unwrap().definition).unwrap();
    assert!(t.ok && b.requests() == 6, "only the first byte");
    b.answers(|_| Err(NetError::Http(404)));
    b.pass(4000);
    let r = e.sync(ID, "manual").unwrap();
    assert_eq!(r.error.as_deref(), Some("http_404"));
    assert_eq!(e.cells(ID).unwrap().unwrap().overview.cells, CELLS);
}

/// A part of the globe, and what a crash leaves.
#[test]
fn an_area_and_left_overs() {
    let b = Bench::new(Mode::AirGapped);
    let e = b.open();
    let area = Patch {
        area: Some(Some([76.0, 43.0, 78.0, 44.0])),
        ..Patch::default()
    };
    e.update(ID, area).unwrap();
    let r = take(&e, &sample());
    assert_eq!(r.dropped["outside"], CELLS - 72);
    assert_eq!(e.cells(ID).unwrap().unwrap().overview.cells, 72);
    drop(e);
    let left = b.dir.path().join("engine/sources/x-unpacked.part");
    std::fs::write(&left, b"half").unwrap();
    let e = b.open();
    assert!(!left.exists());
    assert_eq!(e.cells(ID).unwrap().unwrap().overview.cells, 72);
}
