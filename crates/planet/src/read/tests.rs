use super::*;
use geocore::body::MOON;
use std::io::Write;

/// Type, count and bytes of a tag.
type Entry = (u16, usize, Vec<u8>);

/// A smooth field without a seam or a pole.
pub fn field(lon: f64, lat: f64) -> f64 {
    let ((sl, cl), (sp, cp)) = (lon.to_radians().sin_cos(), lat.to_radians().sin_cos());
    3000.0 * sp + 2000.0 * cp * cl - 1500.0 * cp * sl + 500.0 * sp * cp * cl
}

/// Place of the middle of a sample of a stereographic map.
fn from_polar(south: bool, x: f64, y: f64) -> (f64, f64) {
    let up = 90.0 - 2.0 * (x.hypot(y) / (2.0 * MOON.radius)).atan().to_degrees();
    if south {
        (x.atan2(y).to_degrees(), -up)
    } else {
        (x.atan2(-y).to_degrees(), up)
    }
}

fn check(r: &Raster, step: f64, near: impl Fn(f64, f64) -> bool) {
    let mut reader = r.reader();
    let (mut seen, mut out) = (0, [0.0]);
    for i in 0..400 {
        // Even over the sphere, with both poles and the seams.
        let (lon, lat) = match i {
            0 => (0.0, 90.0),
            1 => (0.0, -90.0),
            2 => (180.0, 10.0),
            3 => (-180.0, 10.0),
            4 => (0.0, 10.0),
            _ => (
                (f64::from(i) * 137.507_764).rem_euclid(360.0) - 180.0,
                (f64::from(i) / 200.0 - 1.0).asin().to_degrees(),
            ),
        };
        reader.sample(lon, lat, &mut out).unwrap();
        if near(lon, lat) {
            seen += 1;
            let off = (f64::from(out[0]) - field(lon, lat)).abs();
            // Of the second order in the step, and the rounding to 0.5.
            assert!(off < 2.0 * step * step + 0.5, "{lon} {lat}: {off} {r:?}");
        }
    }
    assert!(seen > 20, "{seen}");
}

fn write(dir: &Path, name: &str, data: &[u8]) -> PathBuf {
    let p = dir.join(name);
    File::create(&p).unwrap().write_all(data).unwrap();
    p
}

fn cylindrical_label(more: &str) -> String {
    format!(
        "PDS_VERSION_ID = \"PDS3\"\r
/* a comment = 1 */\r
DESCRIPTION = \"a text of several lines with LINES = 5\r
   and END\r
\"\r
OBJECT = UNCOMPRESSED_FILE\r
 RECORD_BYTES = 720\r
 ^IMAGE = \"A.IMG\"\r
 OBJECT = IMAGE\r
  LINES = 180\r
  LINE_SAMPLES = 360\r
  SAMPLE_TYPE = LSB_INTEGER\r
  SAMPLE_BITS = 16\r
  UNIT = METER\r
  SCALING_FACTOR = 0.5\r
  OFFSET = 1737400.\r
  MISSING_CONSTANT = -32768\r
 END_OBJECT = IMAGE\r
END_OBJECT = UNCOMPRESSED_FILE\r
OBJECT = IMAGE_MAP_PROJECTION\r
 MAP_PROJECTION_TYPE = \"SIMPLE CYLINDRICAL\"\r
 A_AXIS_RADIUS = 1737.4 <km>\r
 MAP_RESOLUTION = 1 <pix/deg>\r
{more}\r
END_OBJECT = IMAGE_MAP_PROJECTION\r
END\r
"
    )
}

/// Half metres of a map with these first sample and direction.
fn whole(west: f64, sign: f64) -> Vec<i16> {
    let at = |row: i32, col: i32| {
        let lon = sign * (west + 0.5 + f64::from(col));
        (field(lon, 89.5 - f64::from(row)) * 2.0).round() as i16
    };
    (0..180)
        .flat_map(|r| (0..360).map(move |c| at(r, c)))
        .collect()
}

#[test]
fn pds3_maps_with_any_longitudes() {
    let bounds = |w: i32, e: i32| {
        format!(
            "MINIMUM_LATITUDE = -90 <deg>\nMAXIMUM_LATITUDE = 90 <deg>\n\
             WESTERNMOST_LONGITUDE = {w} <deg>\nEASTERNMOST_LONGITUDE = {e} <deg>"
        )
    };
    let offsets = "CENTER_LATITUDE = 0\nCENTER_LONGITUDE = 180\n\
                   LINE_PROJECTION_OFFSET = 89.5\nSAMPLE_PROJECTION_OFFSET = 179.5";
    let west = "POSITIVE_LONGITUDE_DIRECTION = WEST\n";
    for (more, first, sign) in [
        (bounds(0, 360), 0.0, 1.0),
        (offsets.to_owned(), 0.0, 1.0),
        (bounds(-180, 180), -180.0, 1.0),
        // West longitude 360 at the left edge.
        (west.to_owned() + &bounds(360, 0), -360.0, 1.0),
        (west.to_owned() + &bounds(180, -180), -180.0, 1.0),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut data = whole(first, sign);
        data[200 * 90] = -32768;
        let bytes: Vec<u8> = data.iter().flat_map(|v| v.to_le_bytes()).collect();
        let img = write(dir.path(), "a.img", &bytes);
        let lbl = write(dir.path(), "a.lbl", cylindrical_label(&more).as_bytes());
        for p in [&img, &lbl] {
            let r = Raster::open(p, &MOON).unwrap().heights(&MOON);
            assert_eq!((r.width, r.height, r.bands), (360, 180, 1));
            check(&r, 1.0, |_, _| true);
            let mut one = r.reader();
            assert!(one.get(0, 50, 0).unwrap().is_nan());
            assert!(one.get(360, 0, 0).is_err());
        }
        // Without its end.
        write(dir.path(), "a.img", &bytes[..bytes.len() - 1]);
        assert!(Raster::open(&lbl, &MOON).is_err());
    }
}

#[test]
fn pds3_polar_maps_and_attached_labels() {
    for south in [false, true] {
        // 101 samples of 9 km with the pole in the middle one: to 75°.
        let (n, metres) = (101, 9000.0);
        let mut data = Vec::new();
        for (row, col) in (0..n).flat_map(|r| (0..n).map(move |c| (r, c))) {
            let (x, y) = (f64::from(col - 50) * metres, f64::from(50 - row) * metres);
            let (lon, lat) = from_polar(south, x, y);
            data.extend((field(lon, lat) as f32 / 1000.0).to_be_bytes());
        }
        let label = format!(
            "PDS_VERSION_ID = PDS3
RECORD_BYTES = 404
^IMAGE = 5
OBJECT = IMAGE
 LINES = 101
 LINE_SAMPLES = 101
 SAMPLE_TYPE = IEEE_REAL
 SAMPLE_BITS = 32
 UNIT = KILOMETER
 CORE_NULL = 16#FF7FFFFB#
END_OBJECT = IMAGE
OBJECT = IMAGE_MAP_PROJECTION
 MAP_PROJECTION_TYPE = \"POLAR STEREOGRAPHIC\"
 A_AXIS_RADIUS = 1737.4 <km>
 C_AXIS_RADIUS = 1737.4 <km>
 CENTER_LATITUDE = {}
 CENTER_LONGITUDE = 0
 MAP_SCALE = 9 <km/pix>
 LINE_PROJECTION_OFFSET = 50
 SAMPLE_PROJECTION_OFFSET = 50
END_OBJECT = IMAGE_MAP_PROJECTION
END
",
            if south { -90 } else { 90 }
        );
        let mut file = label.into_bytes();
        file.resize(404 * 4, b' ');
        file.extend(data);
        let dir = tempfile::tempdir().unwrap();
        let r = Raster::open(&write(dir.path(), "p.img", &file), &MOON).unwrap();
        let r = r.heights(&MOON);
        let near = |_: f64, lat: f64| if south { lat < -75.5 } else { lat > 75.5 };
        let mut reader = r.reader();
        let mut out = [0.0];
        reader.sample(30.0, 0.0, &mut out).unwrap();
        assert!(out[0].is_nan());
        let mut seen = 0;
        for i in 0..200 {
            let (lon, lat) = (f64::from(i) * 7.3 - 180.0, 75.6 + f64::from(i) * 0.072);
            let lat = if south { -lat } else { lat };
            assert!(near(lon, lat));
            reader.sample(lon, lat, &mut out).unwrap();
            assert!(
                (f64::from(out[0]) - field(lon, lat)).abs() < 0.5,
                "{lon} {lat}"
            );
            seen += 1;
        }
        assert_eq!(seen, 200);
    }
}

#[test]
fn pds4_labels() {
    let label = |file: &str| {
        format!(
            r#"<?xml version="1.0"?>
<Product_Observational xmlns:cart="x"><Observation_Area><Discipline_Area><cart:Cartography>
<cart:Bounding_Coordinates>
<cart:west_bounding_coordinate unit="deg">-180</cart:west_bounding_coordinate>
<cart:east_bounding_coordinate unit="deg">180</cart:east_bounding_coordinate>
<cart:north_bounding_coordinate unit="deg">90</cart:north_bounding_coordinate>
<cart:south_bounding_coordinate unit="deg">-90</cart:south_bounding_coordinate>
</cart:Bounding_Coordinates>
<cart:map_projection_name>Equirectangular</cart:map_projection_name>
<cart:pixel_scale_x unit="pixel/deg">1</cart:pixel_scale_x>
<cart:a_axis_radius unit="km">1737.4</cart:a_axis_radius>
<cart:longitude_direction>Positive East</cart:longitude_direction>
</cart:Cartography></Discipline_Area></Observation_Area>
<File_Area_Observational><File><file_name>{file}</file_name></File>
<Array_2D_Image><offset unit="byte">16</offset><axes>2</axes>
<Element_Array><data_type>SignedMSB2</data_type><unit>m</unit>
<scaling_factor>0.5</scaling_factor><value_offset>0</value_offset></Element_Array>
<Axis_Array><axis_name>Line</axis_name><elements>180</elements></Axis_Array>
<Axis_Array><axis_name>Sample</axis_name><elements>360</elements></Axis_Array>
<Special_Constants><missing_constant>-32768</missing_constant></Special_Constants>
</Array_2D_Image></File_Area_Observational></Product_Observational>"#
        )
    };
    let mut data = vec![0; 16];
    data.extend(whole(-180.0, 1.0).iter().flat_map(|v| v.to_be_bytes()));
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "b.img", &data);
    let xml = write(dir.path(), "b.xml", label("b.img").as_bytes());
    let r = Raster::open(&xml, &MOON).unwrap().heights(&MOON);
    check(&r, 1.0, |_, _| true);
    let away = write(dir.path(), "c.xml", label("../b.img").as_bytes());
    assert!(Raster::open(&away, &MOON).is_err());
    for cut in (0..label("b.img").len()).step_by(97) {
        let cut = write(dir.path(), "d.xml", &label("b.img").as_bytes()[..cut]);
        assert!(Raster::open(&cut, &MOON).is_err());
    }
}

/// A picture of one band of `float32` or `int16`.
struct Made {
    size: (usize, usize),
    /// Columns and rows of tiles, or rows of strips.
    tiles: Option<(usize, usize)>,
    rows: usize,
    big: bool,
    packing: u16,
    predictor: u16,
    keys: Vec<u16>,
    doubles: Vec<f64>,
    scale: [f64; 3],
    tie: [f64; 6],
}

impl Made {
    fn new(size: (usize, usize)) -> Self {
        Self {
            size,
            tiles: None,
            rows: 7,
            big: false,
            packing: 1,
            predictor: 1,
            keys: vec![],
            doubles: vec![],
            scale: [1.0, 1.0, 0.0],
            tie: [0.0; 6],
        }
    }

    fn pack(&self, mut raw: Vec<u8>, line: usize) -> Vec<u8> {
        for l in raw.chunks_exact_mut(line * 4) {
            if self.predictor == 3 {
                let from = l.to_vec();
                for (i, v) in from.as_chunks::<4>().0.iter().enumerate() {
                    for b in 0..4 {
                        l[b * line + i] = v[3 - b];
                    }
                }
                for i in (1..l.len()).rev() {
                    l[i] = l[i].wrapping_sub(l[i - 1]);
                }
            }
        }
        match self.packing {
            8 => {
                let mut z = flate2::write::ZlibEncoder::new(Vec::new(), Default::default());
                z.write_all(&raw).unwrap();
                z.finish().unwrap()
            }
            5 => weezl::encode::Encoder::with_tiff_size_switch(weezl::BitOrder::Msb, 8)
                .encode(&raw)
                .unwrap(),
            _ => raw,
        }
    }

    fn write(&self, data: &[f32]) -> Vec<u8> {
        let (w, h) = self.size;
        let block = self.tiles.unwrap_or((w, self.rows));
        let mut body = Vec::new();
        let (mut at, mut len) = (Vec::new(), Vec::new());
        let head = if self.big { 16 } else { 8 };
        for by in 0..h.div_ceil(block.1) {
            for bx in 0..w.div_ceil(block.0) {
                let rows = if self.tiles.is_some() {
                    block.1
                } else {
                    block.1.min(h - by * block.1)
                };
                let mut raw = Vec::new();
                for (y, x) in (0..rows).flat_map(|y| (0..block.0).map(move |x| (y, x))) {
                    let (x, y) = (bx * block.0 + x, by * block.1 + y);
                    let v = if x < w && y < h { data[y * w + x] } else { 0.0 };
                    raw.extend(v.to_le_bytes());
                }
                let packed = self.pack(raw, block.0);
                at.push((head + body.len()) as u64);
                len.push(packed.len() as u64);
                body.extend(packed);
            }
        }
        let wide = |v: &[u64]| -> (u16, usize, Vec<u8>) {
            let b = v.iter().flat_map(|v| (*v as u32).to_le_bytes()).collect();
            (4, v.len(), b)
        };
        let short = |v: &[u16]| (3, v.len(), v.iter().flat_map(|v| v.to_le_bytes()).collect());
        let real = |v: &[f64]| {
            (
                12,
                v.len(),
                v.iter().flat_map(|v| v.to_le_bytes()).collect(),
            )
        };
        let mut tags: Vec<(u16, Entry)> = vec![
            (256, wide(&[w as u64])),
            (257, wide(&[h as u64])),
            (258, short(&[32])),
            (259, short(&[self.packing])),
            (277, short(&[1])),
            (317, short(&[self.predictor])),
            (339, short(&[3])),
            (33550, real(&self.scale)),
            (33922, real(&self.tie)),
            (34735, short(&self.keys)),
            (34736, real(&self.doubles)),
            (42113, (2, 6, b"-9999\0".to_vec())),
        ];
        match self.tiles {
            Some(t) => tags.extend([
                (322, wide(&[t.0 as u64])),
                (323, wide(&[t.1 as u64])),
                (324, wide(&at)),
                (325, wide(&len)),
            ]),
            None => tags.extend([
                (273, wide(&at)),
                (278, wide(&[self.rows as u64])),
                (279, wide(&len)),
            ]),
        }
        tags.sort_by_key(|t| t.0);
        let word = if self.big { 8 } else { 4 };
        let put = |out: &mut Vec<u8>, v: usize| {
            out.extend(&(v as u64).to_le_bytes()[..word]);
        };
        let mut out = b"II".to_vec();
        if self.big {
            out.extend([43, 0, 8, 0, 0, 0]);
        } else {
            out.extend([42, 0]);
        }
        put(&mut out, head + body.len());
        out.extend(&body);
        let table = if self.big {
            8 + tags.len() * 20 + 8
        } else {
            2 + tags.len() * 12 + 4
        };
        let mut far = Vec::new();
        let base = out.len() + table;
        if self.big {
            out.extend((tags.len() as u64).to_le_bytes());
        } else {
            out.extend((tags.len() as u16).to_le_bytes());
        }
        for (tag, (kind, n, data)) in tags {
            out.extend(tag.to_le_bytes());
            out.extend(kind.to_le_bytes());
            put(&mut out, n);
            if data.len() <= word {
                out.extend(&data);
                out.resize(out.len() + word - data.len(), 0);
            } else {
                put(&mut out, base + far.len());
                far.extend(data);
            }
        }
        put(&mut out, 0);
        assert_eq!(out.len(), base);
        out.extend(far);
        out
    }
}

/// Equirectangular in metres with the middle at 180°, in every packing.
fn pictures() -> Vec<Vec<u8>> {
    let metres = MOON.radius.to_radians();
    let data: Vec<f32> = whole(0.0, 1.0)
        .iter()
        .map(|v| f32::from(*v) / 2.0)
        .collect();
    let mut out = Vec::new();
    for (packing, predictor, tiles, big) in [
        (1, 1, None, false),
        (8, 1, None, true),
        (8, 3, Some((64, 32)), false),
        (5, 1, Some((128, 128)), true),
        (5, 3, None, false),
        (1, 1, Some((64, 64)), true),
    ] {
        let mut m = Made::new((360, 180));
        (m.packing, m.predictor, m.tiles, m.big) = (packing, predictor, tiles, big);
        m.scale = [metres, metres, 0.0];
        m.tie = [0.0, 0.0, 0.0, -180.0 * metres, 90.0 * metres, 0.0];
        m.doubles = vec![MOON.radius, 180.0, 0.0];
        m.keys = vec![
            1, 1, 0, 6, 1024, 0, 1, 1, 1025, 0, 1, 1, 2057, 34736, 1, 0, 3075, 0, 1, 17, 3076, 0,
            1, 9001, 3088, 34736, 1, 1,
        ];
        out.push(m.write(&data));
    }
    out
}

#[test]
fn geotiff_of_a_sphere() {
    let dir = tempfile::tempdir().unwrap();
    for data in pictures() {
        let r = Raster::open(&write(dir.path(), "a.tif", &data), &MOON).unwrap();
        check(&r, 1.0, |_, _| true);
    }
    // The same without a place: only on a grid that the caller knows.
    let mut m = Made::new((360, 180));
    m.keys = vec![1, 1, 0, 0];
    let numbers: Vec<f32> = whole(0.0, 1.0)
        .iter()
        .map(|v| f32::from(*v) / 2.0)
        .collect();
    let p = write(dir.path(), "a.tif", &m.write(&numbers));
    assert!(Raster::open(&p, &MOON).is_err());
    let grid = Grid::whole(360, 180, 0.0);
    check(
        &Raster::open_on(&p, &MOON, Some(grid)).unwrap(),
        1.0,
        |_, _| true,
    );
}

#[test]
fn geotiff_around_a_pole_and_of_other_bodies() {
    let (n, metres) = (200, 5000.0);
    let mut m = Made::new((n, n));
    let half = n as f64 / 2.0 * metres;
    let mut data = Vec::new();
    for (row, col) in (0..n).flat_map(|r| (0..n).map(move |c| (r, c))) {
        let at = |i: usize| (i as f64 + 0.5) * metres - half;
        let (lon, lat) = from_polar(true, at(col), -at(row));
        data.push(field(lon, lat) as f32);
    }
    m.scale = [metres, metres, 0.0];
    m.tie = [0.0, 0.0, 0.0, -half, half, 0.0];
    m.doubles = vec![MOON.radius, -90.0, 0.0, 1.0];
    m.keys = vec![
        1, 1, 0, 6, 1024, 0, 1, 1, 2057, 34736, 1, 0, 3075, 0, 1, 15, 3081, 34736, 1, 1, 3095,
        34736, 1, 2, 3092, 34736, 1, 3,
    ];
    let dir = tempfile::tempdir().unwrap();
    let r = Raster::open(&write(dir.path(), "s.tif", &m.write(&data)), &MOON).unwrap();
    let mut out = [0.0];
    for i in 0..100 {
        let (lon, lat) = (f64::from(i) * 11.0 - 180.0, -90.0 + f64::from(i) * 0.15);
        r.reader().sample(lon, lat, &mut out).unwrap();
        assert!(
            (f64::from(out[0]) - field(lon, lat)).abs() < 0.2,
            "{lon} {lat}"
        );
    }
    m.doubles[0] = 3_396_190.0;
    let e = Raster::open(&write(dir.path(), "m.tif", &m.write(&data)), &MOON);
    assert!(format!("{:#}", e.unwrap_err()).contains("body of 3396190"));
}

#[test]
fn damaged_files_are_errors() {
    let dir = tempfile::tempdir().unwrap();
    let damage = |good: &[u8], name: &str| {
        let mut state = 1u32;
        let mut random = |n: usize| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) as usize % n
        };
        for turn in 0..300 {
            let mut bad = good.to_vec();
            if turn % 5 == 0 {
                bad.truncate(random(good.len()));
            }
            // Tables are at the end of these files, labels at the beginning.
            for _ in 0..3 {
                let n = bad.len().max(1);
                let at = if turn % 2 == 0 {
                    n - 1 - random(n.min(900))
                } else {
                    random(n)
                };
                if let Some(b) = bad.get_mut(at) {
                    *b = random(256) as u8;
                }
            }
            let p = write(dir.path(), name, &bad);
            // An error or other numbers; neither a panic nor much memory.
            if let Ok(r) = Raster::open(&p, &MOON) {
                let mut out = vec![0.0; r.bands];
                for lat in [-89.0, -20.0, 0.0, 89.0] {
                    let _ = r.reader().sample(33.0, lat, &mut out);
                }
            }
        }
    };
    for p in pictures() {
        damage(&p, "a.tif");
    }
    let bounds = "MINIMUM_LATITUDE = -90\nMAXIMUM_LATITUDE = 90\n\
                  WESTERNMOST_LONGITUDE = 0\nEASTERNMOST_LONGITUDE = 360";
    write(dir.path(), "a.img", &vec![0; 360 * 180 * 2]);
    damage(cylindrical_label(bounds).as_bytes(), "a.lbl");
}
