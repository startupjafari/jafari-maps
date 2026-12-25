//! Shapefile and GeoPackage: real cuts, damage and what claims to be small.

use super::*;
use crate::model::Shape;
use std::io::Write as _;

const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/");

fn sample(file: &str) -> Vec<u8> {
    std::fs::read(format!("{DATA}{file}")).unwrap()
}

fn m(toml: &str) -> Mapping {
    toml::from_str(toml).unwrap()
}

fn code(format: Format, data: &[u8], mapping: &Mapping) -> &'static str {
    read(format, data, mapping).unwrap_err().code()
}

/// Name, contents, and the size to be claimed instead of the true one.
fn archive(files: &[(&str, Vec<u8>, Option<u32>)]) -> Vec<u8> {
    let (mut out, mut list) = (Vec::new(), Vec::new());
    for (name, data, size) in files {
        let at = out.len() as u32;
        let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
        e.write_all(data).unwrap();
        let packed = e.finish().unwrap();
        let mut crc = flate2::Crc::new();
        crc.update(data);
        let mut fields = vec![0u8; 6];
        fields.extend(8u16.to_le_bytes());
        fields.extend([0; 4]);
        fields.extend(crc.sum().to_le_bytes());
        fields.extend((packed.len() as u32).to_le_bytes());
        fields.extend(size.unwrap_or(data.len() as u32).to_le_bytes());
        fields.extend((name.len() as u16).to_le_bytes());
        fields.extend([0; 2]);
        out.extend(b"PK\x03\x04");
        out.extend(&fields[2..]);
        out.extend(name.as_bytes());
        out.extend(packed);
        list.extend(b"PK\x01\x02");
        list.extend(&fields);
        list.extend([0; 10]);
        list.extend(at.to_le_bytes());
        list.extend(name.as_bytes());
    }
    let at = out.len() as u32;
    let n = (files.len() as u16).to_le_bytes();
    let size = (list.len() as u32).to_le_bytes();
    out.extend(list);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend([n, n].concat());
    out.extend(size);
    out.extend(at.to_le_bytes());
    out.extend([0; 2]);
    out
}

fn unpacked(zip: &[u8], ending: &str) -> Vec<u8> {
    let all = zip::members(zip).unwrap();
    let one = all.iter().find(|m| m.stem(ending).is_some()).unwrap();
    one.whole(1 << 30).unwrap()
}

fn altai(change: impl Fn(&str, Vec<u8>) -> Vec<u8>) -> Vec<u8> {
    let z = sample("rgi_altai.zip");
    let names = [".shp", ".dbf", ".prj", ".cpg"].map(|e| (e, format!("x/glaciers{e}")));
    let files = names
        .each_ref()
        .map(|(e, name)| (name.as_str(), change(e, unpacked(&z, e)), None));
    archive(&files)
}

#[test]
fn a_shapefile() {
    let map = m(r#"
        id = "rgi_id"
        name = { en = "glac_name" }
        props = [{ id = "area", path = "AREA_KM2", names = {} }, { id = "time", path = "src_date", names = {} }]
    "#);
    let z = sample("rgi_altai.zip");
    let r = read(Format::Shapefile, &z, &map).unwrap();
    assert_eq!((r.read, r.records.len()), (32, 32), "{:?}", r.dropped);
    let area: f64 = r
        .records
        .iter()
        .map(|r| r.object.props["area"].as_f64().unwrap())
        .sum();
    // The inventory says it in the table; the outlines agree.
    let of = |ring: &[[f64; 2]]| {
        let k = 111.2 * 111.2 * 49.8f64.to_radians().cos();
        let sum: f64 = ring
            .windows(2)
            .map(|w| (w[0][0] - 86.5) * (w[1][1] - 49.8) - (w[1][0] - 86.5) * (w[0][1] - 49.8))
            .sum();
        (sum / 2.0 * k).abs()
    };
    let drawn = |p: &Vec<Vec<[f64; 2]>>| of(&p[0]) - p[1..].iter().map(|h| of(h)).sum::<f64>();
    let mut holes = 0;
    let outlines: f64 = r
        .records
        .iter()
        .map(|r| match &r.object.geometry {
            Shape::Polygon(p) => {
                holes += p.len() - 1;
                drawn(p)
            }
            Shape::MultiPolygon(p) => p.iter().map(drawn).sum(),
            g => panic!("{g:?}"),
        })
        .sum();
    assert!((area - outlines).abs() / area < 0.01, "{area} {outlines}");
    assert!(holes > 0);
    assert!(r.records[0].object.id.starts_with("RGI2000-v7.0-G-10-"));

    let i = inspect(Format::Shapefile, &z, &Mapping::default());
    assert_eq!(i.records, ["RGI2000-v7.0-G-10_north_asia"]);
    assert!(i.fields.iter().any(|f| f.path == "area_km2"));
}

#[test]
fn a_layer_is_chosen() {
    let z = sample("gdw_barriers.zip");
    let map = |layer: &str| m(&format!("records = {layer:?}\nid = \"GDW_ID\""));
    let r = read(Format::Shapefile, &z, &map("GDW_barriers_v1_0")).unwrap();
    assert_eq!(r.records.len(), 6);
    assert!(matches!(r.records[0].object.geometry, Shape::Point(_)));
    assert_eq!(code(Format::Shapefile, &z, &map("other")), "no_records");
    let g = sample("mining_polygons.gpkg");
    assert_eq!(code(Format::Geopackage, &g, &map("other")), "no_records");
    // A table of the file, but not one with geometry.
    assert_eq!(
        code(Format::Geopackage, &g, &map("gpkg_contents")),
        "no_records"
    );
}

#[test]
fn a_geopackage_in_degrees_and_in_metres() {
    let g = sample("mining_polygons.gpkg");
    let r = read(Format::Geopackage, &g, &m("records = \"mining_polygons\"")).unwrap();
    assert_eq!(r.records.len(), 12);
    let i = inspect(Format::Geopackage, &g, &Mapping::default());
    assert_eq!(i.records, ["mining_polygons"]);

    let g = sample("kontur_population.gpkg");
    let map = m(r#"
        id = "h3"
        props = [{ id = "population", path = "population", names = {} }]
    "#);
    let r = read(Format::Geopackage, &g, &map).unwrap();
    assert_eq!(r.records.len(), 8);
    for r in &r.records {
        assert!(r.object.props["population"].as_f64().unwrap() > 5e6);
        let b = crate::quality::bounds(&r.object.geometry);
        // Hexagons of 22 km, degrees and not metres.
        assert!(b[2] - b[0] > 0.2 && b[2] - b[0] < 1.0, "{b:?}");
    }
    let area = |a| Limits {
        area: Some(a),
        ..Limits::default()
    };
    // The most crowded places are not in Kazakhstan.
    let r = read_within(
        Format::Geopackage,
        &g,
        &map,
        &area([46.0, 40.0, 88.0, 56.0]),
    )
    .unwrap();
    assert_eq!((r.records.len(), r.dropped["outside"]), (0, 8));
    let z = sample("rgi_altai.zip");
    let r = read_within(Format::Shapefile, &z, &map, &area([0.0, 0.0, 1.0, 1.0])).unwrap();
    assert_eq!((r.records.len(), r.dropped["outside"]), (0, 32));
}

#[test]
fn another_datum_is_not_shown_in_a_wrong_place() {
    let with = |prj: &str| {
        let z = altai(|e, d| if e == ".prj" { prj.into() } else { d });
        read(Format::Shapefile, &z, &Mapping::default()).map(|r| r.records.len())
    };
    let bad = |prj: &str| with(prj).unwrap_err().code();
    assert_eq!(with("GEOGCS[\"WGS 84\",DATUM[\"WGS_1984\"]]").unwrap(), 32);
    assert_eq!(
        bad("GEOGCS[\"Pulkovo 1942\",DATUM[\"D_Pulkovo_1942\"]]"),
        "bad_crs"
    );
    assert_eq!(
        bad("PROJCS[\"WGS 84 / UTM zone 43N\",GEOGCS[\"WGS 84\"]]"),
        "bad_crs"
    );
}

#[test]
fn russian_tables() {
    let table = |letters: u8, name: &[u8]| {
        let mut d = vec![3, 0, 0, 0];
        d.extend(1u32.to_le_bytes());
        d.extend(65u16.to_le_bytes());
        d.extend(21u16.to_le_bytes());
        d.resize(32, 0);
        d[29] = letters;
        let mut f = b"NAME".to_vec();
        f.resize(32, 0);
        f[11] = b'C';
        f[16] = 20;
        d.extend(f);
        d.push(0x0d);
        d.push(b' ');
        let end = d.len() + 20;
        d.extend(name);
        d.resize(end, b' ');
        d
    };
    let mut shp = 9994u32.to_be_bytes().to_vec();
    shp.resize(100, 0);
    shp.extend(1u32.to_be_bytes());
    shp.extend(10u32.to_be_bytes());
    shp.extend(1u32.to_le_bytes());
    shp.extend(76.9f64.to_le_bytes());
    shp.extend(43.2f64.to_le_bytes());
    let name = |dbf: Vec<u8>, cpg: &[u8]| {
        let mut files = vec![("a.SHP", shp.clone(), None), ("a.dbf", dbf, None)];
        if !cpg.is_empty() {
            files.push(("a.cpg", cpg.to_vec(), None));
        }
        let r = read(Format::Shapefile, &archive(&files), &Mapping::default()).unwrap();
        assert_eq!(r.records[0].object.geometry, Shape::Point([76.9, 43.2]));
        r.records[0].object.names["und"].clone()
    };
    let dos = [0x80, 0xab, 0xac, 0xa0, 0xe2, 0xeb];
    assert_eq!(name(table(0x26, &dos), b""), "Алматы");
    assert_eq!(name(table(0, &dos), b"CP866"), "Алматы");
    let windows = [0xc0, 0xeb, 0xec, 0xe0, 0xf2, 0xfb];
    assert_eq!(name(table(0, &windows), b"1251"), "Алматы");
    assert_eq!(name(table(0, "Қордай".as_bytes()), b"UTF-8"), "Қордай");
}

#[test]
fn damage_is_an_error_and_not_a_panic() {
    let map = Mapping::default();
    for (format, file) in [
        (Format::Shapefile, "gdw_barriers.zip"),
        (Format::Geopackage, "kontur_population.gpkg"),
    ] {
        let whole = sample(file);
        for i in 0..40 {
            let cut = &whole[..whole.len() * i / 40];
            assert!(read(format, cut, &map).is_err(), "{file} {i}");
        }
        let mut x: u32 = 7;
        for _ in 0..400 {
            let mut bad = whole.clone();
            for _ in 0..3 {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let at = x as usize % bad.len();
                bad[at] ^= (x >> 24) as u8 | 1;
            }
            _ = read(format, &bad, &map);
            _ = inspect(format, &bad, &map);
        }
    }
    // Inside of the archive, where its checksum does not help.
    let mut x: u32 = 11;
    for i in 0..60 {
        let z = altai(|e, mut d| {
            if e == ".shp" || e == ".dbf" {
                for k in 0..4u32 {
                    let at = (x.wrapping_mul(i + 3).wrapping_add(k * 7919)) as usize % d.len();
                    d[at] ^= 0xff;
                }
            }
            d
        });
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        _ = read(Format::Shapefile, &z, &map);
    }
}

#[test]
fn archives_that_lie_about_their_size() {
    let map = Mapping::default();
    let zeros = vec![0u8; 3_000_000];
    // More inside than was said.
    let z = archive(&[("a.shp", zeros.clone(), Some(200))]);
    assert_eq!(code(Format::Shapefile, &z, &map), "bad_format");
    // Said honestly, and too much.
    let z = archive(&[("a.shp", zeros.clone(), Some(u32::MAX))]);
    assert_eq!(code(Format::Shapefile, &z, &map), "too_large");
    let small = Limits {
        bytes: 1_000_000,
        ..Limits::default()
    };
    let z = archive(&[("a.gpkg", zeros, None)]);
    let r = read_within(Format::Geopackage, &z, &map, &small);
    assert_eq!(r.unwrap_err().code(), "too_large");
    // A record that says it has two thousand million points.
    let z = altai(|e, mut d| {
        if e == ".shp" {
            d[100 + 8 + 40..100 + 8 + 44].copy_from_slice(&i32::MAX.to_le_bytes());
        }
        d
    });
    let r = read(Format::Shapefile, &z, &map).unwrap();
    assert_eq!(r.dropped["too_many_vertices"], 1);
    assert_eq!(r.records.len(), 31);
}

/// A reading that has only so much time.
fn seconds(n: u64) -> Limits {
    Limits {
        until: Instant::now() + Duration::from_secs(n),
        ..Limits::default()
    }
}

/// The error of a file, and that it did not take long to find.
fn soon(format: Format, data: Vec<u8>, limits: Limits) -> &'static str {
    let (tx, rx) = std::sync::mpsc::channel();
    // What never ends must fail the test and not stop it.
    std::thread::spawn(move || {
        let r = read_within(format, &data, &Mapping::default(), &limits);
        _ = tx.send(r.map_or_else(|e| e.code(), |_| "read"));
    });
    let wait = limits.until - Instant::now() + Duration::from_secs(15);
    rx.recv_timeout(wait).unwrap_or("still reading")
}

/// A GeoPackage made by this SQL, with a layer `t` unless it says otherwise.
fn package(srs: &str, columns: &str, layer: &str) -> Vec<u8> {
    let mut c = rusqlite::Connection::open_in_memory().unwrap();
    let or = |sql: &str, usual: &str| if sql.is_empty() { usual } else { sql }.to_owned();
    let sql = [
        or(
            srs,
            "CREATE TABLE gpkg_spatial_ref_sys(srs_id INTEGER, organization TEXT, organization_coordsys_id INTEGER);
             INSERT INTO gpkg_spatial_ref_sys VALUES(4326, 'EPSG', 4326);",
        ),
        or(
            columns,
            "CREATE TABLE gpkg_geometry_columns(table_name TEXT, column_name TEXT, srs_id INTEGER);
             INSERT INTO gpkg_geometry_columns VALUES('t', 'geom', 4326);",
        ),
        or(
            layer,
            "CREATE TABLE t(geom BLOB, name TEXT);
             INSERT INTO t VALUES(x'47500001e6100000010100000000000000000034400000000000003440', 'a');",
        ),
    ];
    c.execute_batch(&sql.concat()).unwrap();
    c.serialize("main").unwrap().to_vec()
}

const ENDLESS: &str = "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c)";

#[test]
fn a_geopackage_is_not_a_program() {
    let gpkg = |d| soon(Format::Geopackage, d, seconds(5));
    assert_eq!(gpkg(package("", "", "")), "read");

    let view = format!(
        "CREATE VIEW gpkg_geometry_columns AS {ENDLESS}
         SELECT 'none' AS table_name, 'geom' AS column_name, 4326 AS srs_id FROM c;"
    );
    assert_eq!(gpkg(package("", &view, "")), "bad_format");
    let view = format!(
        "CREATE VIEW gpkg_spatial_ref_sys AS {ENDLESS}
         SELECT 0 AS srs_id, 'EPSG' AS organization, 4326 AS organization_coordsys_id FROM c;"
    );
    assert_eq!(gpkg(package(&view, "", "")), "bad_format");
    let view = format!("CREATE VIEW t AS {ENDLESS} SELECT x AS geom FROM c;");
    assert_eq!(gpkg(package("", "", &view)), "no_records");
    let table = "CREATE VIRTUAL TABLE t USING rtree(id, a, b);";
    assert_eq!(gpkg(package("", "", table)), "no_records");

    // Kilobytes that become a gigabyte.
    let columns: String = (0..20)
        .map(|i| format!(", c{i} TEXT AS (printf('%.*c', 50000000, 'x')) VIRTUAL"))
        .collect();
    let table = format!("CREATE TABLE t(geom BLOB{columns}); INSERT INTO t VALUES(x'00');");
    assert_eq!(gpkg(package("", "", &table)), "bad_format");
    let table = "CREATE TABLE t(geom BLOB, n INTEGER AS (1) STORED); INSERT INTO t VALUES(x'00');";
    assert_eq!(gpkg(package("", "", table)), "bad_format");
    let table =
        "CREATE TABLE gpkg_geometry_columns(table_name TEXT, column_name TEXT AS ('geom'), srs_id);
         INSERT INTO gpkg_geometry_columns VALUES('t', 4326);";
    assert_eq!(gpkg(package("", table, "")), "bad_format");
}

#[test]
fn a_row_of_a_geopackage_has_a_size() {
    let row = |sizes: [u32; 3]| {
        let [a, b, c] = sizes.map(|n| format!("zeroblob({n})"));
        let sql =
            format!("CREATE TABLE t(geom, a, b, c); INSERT INTO t VALUES(NULL, {a}, {b}, {c});");
        soon(Format::Geopackage, package("", "", &sql), seconds(30))
    };
    assert_eq!(row([20 << 20, 20 << 20, 1]), "read");
    assert_eq!(row([33 << 20, 1, 1]), "too_large");
    assert_eq!(row([22 << 20; 3]), "too_large");
}

#[test]
fn the_time_of_a_reading_ends() {
    let late = || Limits {
        until: Instant::now() - Duration::from_millis(1),
        ..Limits::default()
    };
    for (format, file) in [
        (Format::Shapefile, "rgi_altai.zip"),
        (Format::Geopackage, "kontur_population.gpkg"),
        (Format::Csv, "ourairports_navaids.csv"),
    ] {
        let r = read_within(format, &sample(file), &Mapping::default(), &late());
        assert_eq!(r.unwrap_err().code(), "too_large", "{file}");
    }
    // Deleted rows are not given to the caller, who would look at the clock.
    let [shp, dbf] = deleted(10);
    let hidden = archive(&[("a.shp", shp, None), ("a.dbf", dbf, None)]);
    let r = read_within(Format::Shapefile, &hidden, &Mapping::default(), &late());
    assert_eq!(r.unwrap_err().code(), "too_large");
    let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let _flag = crate::net::Cancelling::new(Some(flag));
    assert_eq!(
        code(Format::Shapefile, &hidden, &Mapping::default()),
        "cancelled"
    );
    for (format, file) in [
        (Format::Shapefile, "rgi_altai.zip"),
        (Format::Geopackage, "kontur_population.gpkg"),
    ] {
        assert_eq!(
            code(format, &sample(file), &Mapping::default()),
            "cancelled"
        );
    }
}

/// Null shapes and as many deleted rows of a table.
fn deleted(rows: u32) -> [Vec<u8>; 2] {
    let mut shp = 9994u32.to_be_bytes().to_vec();
    shp.resize(100 + rows as usize * 8, 0);
    let mut dbf = vec![3, 0, 0, 0];
    dbf.extend(rows.to_le_bytes());
    dbf.extend([33, 0, 1, 0]);
    dbf.resize(32, 0);
    dbf.push(0x0d);
    dbf.resize(33 + rows as usize, b'*');
    [shp, dbf]
}

#[test]
fn members_that_share_their_bytes() {
    let [shp, dbf] = deleted(10);
    let z = archive(&[("a.shp", shp, None), ("a.dbf", dbf, None)]);
    let r = read(Format::Shapefile, &z, &Mapping::default()).unwrap();
    assert_eq!((r.read, r.records.len()), (0, 0));
    // The directory once more, as another two files.
    let end = z.len() - 22;
    let at = u32::from_le_bytes(z[end + 16..end + 20].try_into().unwrap()) as usize;
    let (list, tail) = (&z[at..end], &z[end..]);
    let mut other = list.to_vec();
    for i in 0..=other.len() - 5 {
        if other[i..].starts_with(b"a.shp") || other[i..].starts_with(b"a.dbf") {
            other[i] = b'b';
        }
    }
    let mut bad = [&z[..end], &other, tail].concat();
    let end = bad.len() - 22;
    bad[end + 10] = 4;
    assert_eq!(
        code(Format::Shapefile, &bad, &Mapping::default()),
        "bad_format"
    );
}

#[test]
fn deleted_rows_are_work_too() {
    let [shp, dbf] = deleted(2_000_001);
    let z = archive(&[("a.shp", shp, None), ("a.dbf", dbf, None)]);
    assert_eq!(soon(Format::Shapefile, z, seconds(60)), "too_many_records");
    // All layers together.
    let [shp, dbf] = deleted(400);
    let names: Vec<String> = (0..6).map(|i| format!("{}.", i / 2)).collect();
    let files: Vec<_> = names
        .iter()
        .enumerate()
        .map(|(i, n)| match i % 2 {
            0 => (format!("{n}shp"), shp.clone()),
            _ => (format!("{n}dbf"), dbf.clone()),
        })
        .collect();
    let files: Vec<_> = files.iter().map(|(n, d)| (&**n, d.clone(), None)).collect();
    let few = Limits {
        records: 1000,
        ..seconds(60)
    };
    assert_eq!(
        soon(Format::Shapefile, archive(&files), few),
        "too_many_records"
    );
}

#[test]
fn an_archive_has_a_size_as_a_whole() {
    // One layer that says it is of 1 GB is begun.
    let [shp, dbf] = deleted(3);
    let gig = Some(1 << 30);
    let one = archive(&[("a.shp", shp.clone(), gig)]);
    assert_eq!(
        code(Format::Shapefile, &one, &Mapping::default()),
        "bad_format"
    );
    // Two are too much, here one table that belongs to both.
    let z = archive(&[
        ("a.shp", shp.clone(), None),
        ("A.shp", shp, None),
        ("a.dbf", dbf, gig),
    ]);
    let r = read(Format::Shapefile, &z, &Mapping::default());
    assert_eq!(r.unwrap_err().code(), "too_large");
}

/// Outlines around one place, and holes that are in none of them.
fn rings(outlines: usize, vertices: usize, holes: usize) -> Vec<Vec<[f64; 2]>> {
    let outline = |i: usize| {
        let far = 50.0 + i as f64 / 1000.0;
        // A corner is cut off, and there the holes are.
        let mut r = vec![[far, 0.0], [0.0, -far], [-far, 0.0], [0.0, far]];
        let step = |k: usize| k as f64 / vertices as f64 * far;
        r.extend((1..vertices).map(|k| [step(k), far - step(k)]));
        r.push([far, 0.0]);
        r
    };
    let hole = [[45.0, 45.0], [46.0, 45.0], [46.0, 46.0], [45.0, 45.0]];
    let mut out: Vec<_> = (0..outlines).map(outline).collect();
    out.extend((0..holes).map(|_| hole.to_vec()));
    out
}

#[test]
fn holes_are_not_looked_for_without_end() {
    let few = || rings(3, 100, 5);
    let got = shapefile::polygons(few(), 1 << 30, &seconds(60)).unwrap();
    assert_eq!(got.len(), 8);
    assert!(shapefile::polygons(few(), 1000, &seconds(60)).is_none());

    // 2400 × 2400 × 80 × 8 edges: minutes.
    let all = rings(2400, 75, 2400);
    let count: usize = all.iter().map(Vec::len).sum();
    assert!(count < 200_000 && all.len() < 5000);
    let mut body = 5u32.to_le_bytes().to_vec();
    for n in [-90.0f64, -90.0, 90.0, 90.0] {
        body.extend(n.to_le_bytes());
    }
    body.extend((all.len() as u32).to_le_bytes());
    body.extend((count as u32).to_le_bytes());
    let mut at = 0u32;
    for r in &all {
        body.extend(at.to_le_bytes());
        at += r.len() as u32;
    }
    for p in all.iter().flatten().flatten() {
        body.extend(p.to_le_bytes());
    }
    let mut shp = 9994u32.to_be_bytes().to_vec();
    shp.resize(100, 0);
    for i in 1..=50u32 {
        shp.extend(i.to_be_bytes());
        shp.extend((body.len() as u32 / 2).to_be_bytes());
        shp.extend(&body);
    }
    let z = archive(&[("a.shp", shp, None)]);
    assert_eq!(soon(Format::Shapefile, z, seconds(8)), "too_large");
}

#[test]
fn empty_rings_and_parts_are_counted() {
    let head = |kind: u32, n: u32| {
        let mut d = vec![1];
        d.extend(kind.to_le_bytes());
        d.extend(n.to_le_bytes());
        d
    };
    let parse = |d: &[u8]| wkb::parse(d, geometry::Project::Degrees, 200_000);
    let many = 200_001u32;
    let mut polygon = head(3, many);
    polygon.resize(9 + many as usize * 4, 0);
    assert_eq!(parse(&polygon).unwrap_err(), "too_many_vertices");
    for (kind, part) in [(5, 2), (6, 3), (7, 7)] {
        let mut d = head(kind, many);
        for _ in 0..many {
            d.extend(head(part, 0));
        }
        assert_eq!(parse(&d).unwrap_err(), "too_many_vertices", "{kind}");
    }
    // As empty geometries are written.
    for kind in [2, 3, 5, 6, 7] {
        assert_eq!(parse(&head(kind, 0)).unwrap(), None, "{kind}");
    }
    // As many vertices as are allowed, and a ring more or less.
    let mut line = head(2, 200_000);
    line.resize(9 + 200_000 * 16, 0);
    assert!(parse(&line).unwrap().is_some());
}

/// `GIS=<folder>`: files that are too large for the repository.
#[test]
#[ignore]
fn files_of_a_folder() {
    let Some(folder) = std::env::var_os("GIS") else {
        return;
    };
    for f in std::fs::read_dir(folder).unwrap() {
        let f = f.unwrap().path();
        let format = match f.extension().and_then(|e| e.to_str()) {
            Some("zip") => Format::Shapefile,
            Some("gpkg" | "gz") => Format::Geopackage,
            _ => continue,
        };
        let start = Instant::now();
        let r = read(format, &std::fs::read(&f).unwrap(), &Mapping::default());
        let r = r.map(|r| {
            let all = r.records.iter().map(|r| format!("{:?}", r.object));
            let sum = blake3::hash(all.collect::<String>().as_bytes()).to_hex();
            (r.read, r.records.len(), r.dropped, sum[..16].to_owned())
        });
        println!("{:?} {r:?}", f.file_name().unwrap());
        eprintln!("{:?}", start.elapsed());
    }
}

/// Of a table with very many rows only what has a name or is worth it, from
/// the named file of an archive.
#[test]
fn the_notable_rows_of_one_table() {
    let map = m(r#"
        records = "all(1)"
        id = "id"
        lon = "x"
        lat = "y"
        name = { en = "n" }
        notable = { path = "d", from = 10 }
    "#);
    let rows = "id,n,x,y,d\n1,,1,1,9.9\n2,,1,1,10\n3,Shallow,1,1,2\n4,,1,1,\n5, ,1,1,1\n";
    let files = [
        ("a/part.csv", b"id,n,x,y,d\n9,,1,1,99\n".to_vec(), None),
        ("a/all(1).csv", rows.as_bytes().to_vec(), None),
    ];
    let r = read(Format::Csv, &archive(&files), &map).unwrap();
    let ids: Vec<_> = r.records.iter().map(|r| r.object.id.as_str()).collect();
    assert_eq!((ids, r.dropped["filtered"]), (vec!["2", "3"], 3));
    let e = read(Format::Csv, &archive(&files[..1]), &map).unwrap_err();
    assert_eq!(e.code(), "no_records");
}

#[test]
fn outlines_with_fewer_vertices() {
    let z = sample("rgi_altai.zip");
    let count = |map| {
        let r = read(Format::Shapefile, &z, &map).unwrap();
        assert_eq!(r.records.len(), 32);
        let n = r
            .records
            .iter()
            .map(|r| crate::formats::geometry::vertices(&r.object.geometry));
        n.sum::<usize>()
    };
    let (all, few) = (count(m("")), count(m("simplify = 15")));
    assert!(few * 2 < all, "{few} of {all}");
}
