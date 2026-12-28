use super::*;
use crate::testing::model;

fn body() -> Body {
    Body {
        run: 0,
        at: 3600,
        from: 3600,
        west: 0.0,
        north: 60.0,
        step: [10.0, 10.0],
        columns: 3,
        rows: 2,
        precision: 0.5,
        planes: vec![vec![0, 2, 4, 20, MISSING, 24]],
    }
}

#[test]
fn a_body_comes_back() {
    let b = body();
    let bytes = b.encode();
    assert_eq!(Body::decode(&bytes), Some(b));
    for n in 0..bytes.len() {
        assert_eq!(Body::decode(&bytes[..n]), None, "{n}");
        // A changed byte is another body or none, but no panic.
        let mut c = bytes.clone();
        c[n] ^= 0x55;
        if let Some(b) = Body::decode(&c) {
            b.value(5.0, 55.0);
        }
    }
}

#[test]
fn a_body_cannot_be_larger_than_it_says() {
    let mut b = body();
    b.planes = vec![vec![0; 5_000_000]];
    assert_eq!(Body::decode(&b.encode()), None);
    (b.columns, b.rows) = (2500, 2000);
    assert_eq!(Body::decode(&b.encode()), None, "too many points");
}

#[test]
fn values_between_points() {
    let b = body();
    assert_eq!(b.value(0.0, 60.0), Some(vec![0.0]));
    assert_eq!(b.value(5.0, 60.0), Some(vec![0.5]));
    assert_eq!(b.value(20.0, 55.0), Some(vec![7.0]));
    // Beside the missing one nothing is made up.
    assert_eq!(b.value(5.0, 55.0), None);
    assert_eq!(b.value(20.1, 55.0), None);
    assert_eq!(b.value(5.0, 61.0), None);
}

#[test]
fn parts_cover_the_world_once() {
    assert_eq!(parts([-180.0, -90.0, 180.0, 90.0]).len(), 48);
    let kz = parts([46.0, 40.0, 88.0, 56.0]);
    assert_eq!(kz, [(13, [46.0, 40.0, 88.0, 56.0])]);
    for (lon, lat) in [(180.0, -90.0), (-180.0, 90.0), (45.0, 60.0), (44.9, 30.1)] {
        let n = part_of(lon, lat);
        let all = parts([-180.0, -90.0, 180.0, 90.0]);
        let b = all[n].1;
        assert!(
            b[0] <= lon && lon <= b[2] && b[1] <= lat && lat <= b[3],
            "{lon} {lat}"
        );
        assert_eq!(parse_id(&item_id("t", 5, n)), Some(("t", 5, n)));
    }
    for bad in ["t/5", "t/5/48", "t/05/4", "t/5/4/1", "/", "t/x/1", ""] {
        assert_eq!(parse_id(bad), None, "{bad}");
    }
}

/// Colors of a picture by its pixels: 0 is transparent.
fn pixels(png: &[u8]) -> Vec<u8> {
    let at = png.windows(4).position(|w| w == b"IDAT").unwrap();
    let mut out = Vec::new();
    let mut z = flate2::read::ZlibDecoder::new(&png[at + 4..]);
    z.read_to_end(&mut out).unwrap();
    assert_eq!(out.len(), 257 * 256);
    out.chunks(257).flat_map(|r| r[1..].to_vec()).collect()
}

#[test]
fn a_picture_shows_the_same_numbers() {
    let d = model("m");
    let g = d.grid.as_ref().unwrap();
    let whole = [-180.0, -90.0, 180.0, 90.0];
    // Latitude in tenths: cold in the south.
    let of = |b: [f64; 4]| Body {
        west: b[0],
        north: b[3],
        step: [45.0, 30.0],
        columns: 2,
        rows: 2,
        precision: 0.1,
        planes: vec![[b[3], b[3], b[1], b[1]].map(|v| v as i16).to_vec()],
        ..body()
    };
    let all: BTreeMap<_, _> = parts(whole).into_iter().map(|(n, b)| (n, of(b))).collect();
    let p = pixels(&tile(&all, &g.layers[0], whole, (0, 0, 0)));
    assert!(p[..128 * 256].iter().all(|v| *v == 2), "warm: from 0");
    assert!(p[128 * 256..].iter().all(|v| *v == 1), "below 0");
    // Only within the box, and nothing below the first band.
    let box_ = [0.0, 0.0, 90.0, 60.0];
    let p = pixels(&tile(&all, &g.layers[0], box_, (0, 0, 0)));
    assert_eq!((p[127 * 256 + 127], p[127 * 256 + 128]), (0, 2));
    assert_eq!((p[127 * 256 + 191], p[127 * 256 + 192]), (2, 0));
    let p = pixels(&tile(&all, &g.layers[1], whole, (0, 0, 0)));
    assert_eq!((p[0], p[129 * 256]), (1, 0));
}

#[test]
fn a_legend_is_made_of_the_bands() {
    let d = model("m");
    let g = d.grid.as_ref().unwrap();
    let texts: Vec<_> = legend(g, &g.layers[0])
        .into_iter()
        .map(|e| e.names)
        .collect();
    assert_eq!(texts[0]["ru"], "ниже 0 °C");
    assert_eq!(texts[0]["kk"], "0 °C-тан төмен");
    assert_eq!(texts[1]["en"], "≥ 0 °C");
    let rain = legend(g, &g.layers[1]);
    assert_eq!(
        (&*rain[0].names["ru"], &*rain[0].names["en"]),
        ("≥ 0,2 мм", "≥ 0.2 mm")
    );
}

#[test]
fn numbers_are_kept_as_whole_ones() {
    let d = model("m");
    let f = &d.grid.as_ref().unwrap().fields[1];
    // Metres to tenths of a millimetre; too much stays at the end.
    assert_eq!(pack(&[0.0012, f64::NAN, 99.0], f), [12, MISSING, i16::MAX]);
    assert_eq!(round(0.3000001, 0.1), 0.3);
    assert_eq!(round(-0.01, 0.1).to_bits(), 0.0f64.to_bits());
}

fn real(name: &str, rows: usize) -> crate::formats::grib::Field {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let data = std::fs::read(dir.join(format!("ecmwf_{name}_north.grib2"))).unwrap();
    crate::formats::grib::read(&data, |_| rows).unwrap()
}

#[test]
fn humidity_as_ecmwf_counts_it() {
    for (t, dew, percent) in [
        (20.0, 20.0, 100.0),
        (20.0, 10.0, 52.5),
        (35.0, 5.0, 15.5),
        (-20.0, -25.0, 64.0),
        // Rounded apart.
        (1.0, 1.1, 100.0),
    ] {
        let v = relative_humidity(t, dew);
        assert!((v - percent).abs() < 0.6, "{t} {dew}: {v}");
    }
    assert!(relative_humidity(f64::NAN, 1.0).is_nan());
    // Of one real run: every point has a number, and most are damp, for
    // it is the Arctic in winter.
    let (t, d) = (real("2t_00z", 16), real("2d", 16));
    assert_eq!((t.head.run, t.head.at), (d.head.run, d.head.at));
    assert_eq!(d.head.code, [0, 0, 6]);
    let c = |v: &f64| v - 273.15;
    let all = t.values.iter().zip(&d.values);
    let all: Vec<f64> = all.map(|(t, d)| relative_humidity(c(t), c(d))).collect();
    assert!(all.iter().all(|v| (30.0..=100.0).contains(v)));
    let mean = all.iter().sum::<f64>() / all.len() as f64;
    assert!((70.0..100.0).contains(&mean), "{mean}");
}

/// `10fg` is of the last hour and `10fg3` of three: the names do not say it.
#[test]
fn real_gusts_say_of_which_hours_they_are() {
    for (name, step, hours) in [("10fg", 24, 1), ("10fg3", 96, 3)] {
        let f = real(name, 16);
        let h = f.head;
        assert_eq!((h.code, h.peak), ([0, 2, 22], true), "{name}");
        assert_eq!(h.at - h.run, step * 3600, "{name}");
        assert_eq!(h.from, Some(h.at - hours * 3600), "{name}");
        assert!(f.values.iter().all(|v| (0.0..60.0).contains(v)), "{name}");
    }
}

/// Every point of a box has its part, also where the box ends between two.
#[test]
fn a_box_has_the_parts_of_its_edges() {
    let world = [-180.0, -90.0, 180.0, 90.0];
    for b in [
        [-180.0, 60.0, 180.0, 90.0],
        [-180.0, -30.0, 180.0, 0.0],
        [-90.0, -90.0, 45.0, 90.0],
        [100.0, 10.0, 225.0, 30.0],
    ] {
        let under = parts_under(b, world);
        for i in 0..=100 {
            let t = f64::from(i) / 100.0;
            let (x, y) = (b[0] + (b[2] - b[0]) * t, b[1] + (b[3] - b[1]) * t);
            for (lon, lat) in [(x, b[1]), (x, b[3]), (b[0], y), (b[2], y)] {
                assert!(
                    under.contains(&part_of(turned(lon), lat)),
                    "{b:?} {lon} {lat}"
                );
            }
        }
    }
}

#[test]
fn a_smooth_picture_has_no_seam_and_makes_nothing_up() {
    let mut l = model("m").grid.unwrap().layers[0].clone();
    l.smooth = true;
    l.bands = vec![(0.0, "#00000000".into()), (127.0, "#ffffff".into())];
    let whole = [-180.0, -90.0, 180.0, 90.0];
    // A hill on the 180th meridian at 45° N, and nothing between 1° S and 1° N.
    let height = |lon: f64, lat: f64| match lat.abs() {
        v if v <= 1.0 => MISSING,
        _ => (100.0 - (180.0 - lon.abs()).hypot(lat - 45.0)).max(20.0) as i16,
    };
    let of = |b: [f64; 4]| {
        let points = (0..=30).flat_map(|j| (0..=45).map(move |i| (f64::from(i), f64::from(j))));
        Body {
            west: b[0],
            north: b[3],
            step: [1.0, 1.0],
            columns: 46,
            rows: 31,
            precision: 1.0,
            planes: vec![points.map(|(i, j)| height(b[0] + i, b[3] - j)).collect()],
            ..body()
        }
    };
    let all: BTreeMap<_, _> = parts(whole).into_iter().map(|(n, b)| (n, of(b))).collect();
    let tile = |x| {
        let under = parts_beside([x as f64 * 180.0 - 180.0, 0.0, x as f64 * 180.0, 85.1], 1.0);
        let some = all.iter().filter(|(n, _)| under.contains(n));
        let some = some.map(|(n, b)| (*n, b.clone())).collect();
        pixels(&tile(&some, &l, whole, (1, x, 0)))
    };
    let (west, east) = (tile(0), tile(1));
    for y in 0..256 {
        let (a, b) = (west[y * 256], east[y * 256 + 255]);
        assert_eq!(a, b, "row {y}: both sides of the line are one place");
    }
    // Every shade between the neighbours: no steps of whole numbers.
    let column: Vec<u8> = (0..250).map(|y| west[y * 256]).collect();
    assert!(column.windows(2).all(|w| w[0].abs_diff(w[1]) <= 3));
    // Its height is that of the hill, a little lower at the very top.
    let top = *column.iter().max().unwrap();
    assert!((195..=201).contains(&top), "{top}");
    assert!(west[255 * 256..].iter().all(|v| *v == 0), "at the equator");
}
