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
