//! Numbers of a model as they are stored, and what is made of them: pictures,
//! legends and the values in a point.

use crate::definition::{Definition, Grid, GridField, GridLayer, LegendEntry, Names};
use crate::formats::grib::Field;
use crate::model::{Forecast, ForecastTime, ForecastValue};
use crate::store::items::Item;
use std::collections::BTreeMap;
use std::f64::consts::PI;
use std::io::{Read, Write};

const MAGIC: &[u8; 4] = b"JMG1";
const HEAD: usize = 4 + 1 + 3 * 8 + 4 * 8 + 2 * 2 + 8;
pub const MISSING: i16 = i16::MIN;
/// Of one body: a whole world by 0.25° is 1.04 million.
const MAX_POINTS: usize = 1_100_000;
pub const MEDIA: &str = "application/x-jafari-grid";

/// A field is stored in parts of 45° by 30°: a point needs one of them, and a
/// package for a country takes only its own.
const PART: [f64; 2] = [45.0, 30.0];
const ACROSS: usize = 8;
const DOWN: usize = 6;

pub fn part_of(lon: f64, lat: f64) -> usize {
    let n = |v: f64, size: f64, all: usize| ((v / size).floor().max(0.0) as usize).min(all - 1);
    n(90.0 - lat, PART[1], DOWN) * ACROSS + n(lon + 180.0, PART[0], ACROSS)
}

/// Parts of a box: their numbers and boxes.
pub fn parts(bbox: [f64; 4]) -> Vec<(usize, [f64; 4])> {
    let cut = |k: usize| {
        let w = (k % ACROSS) as f64 * PART[0] - 180.0;
        let n = 90.0 - (k / ACROSS) as f64 * PART[1];
        [
            w.max(bbox[0]),
            (n - PART[1]).max(bbox[1]),
            (w + PART[0]).min(bbox[2]),
            n.min(bbox[3]),
        ]
    };
    (0..ACROSS * DOWN)
        .map(|k| (k, cut(k)))
        .filter(|(_, b)| b[0] < b[2] && b[1] < b[3])
        .collect()
}

/// A part of one field at one time.
#[derive(Clone, Debug, PartialEq)]
pub struct Body {
    pub run: i64,
    pub at: i64,
    /// Start of the interval of a sum; `at` for everything else.
    pub from: i64,
    pub west: f64,
    pub north: f64,
    pub step: [f64; 2],
    pub columns: usize,
    pub rows: usize,
    pub precision: f64,
    /// One, or the two parts of a vector.
    pub planes: Vec<Vec<i16>>,
}

/// The part of a global field that covers a box, with the points around it.
#[derive(Clone, Debug)]
pub struct Window {
    pub west: f64,
    pub north: f64,
    pub columns: usize,
    pub rows: usize,
    pub values: Vec<f64>,
}

/// Percent, from the temperature and the dew point in °C: the pressure of
/// saturation over water as the model of ECMWF itself counts it (Tetens),
/// IFS Documentation, Part IV, 7.2.1.
pub fn relative_humidity(t: f64, dew: f64) -> f64 {
    let e = |t: f64| 17.502 * (t - 0.01) / (t + 240.96);
    // The dew point is rounded by itself and may be above the temperature.
    (100.0 * (e(dew) - e(t)).exp()).clamp(0.0, 100.0)
}

/// How many rows from the north the box needs.
pub fn rows(north: f64, step: f64, bbox: [f64; 4]) -> usize {
    ((north - bbox[1]) / step).ceil().max(0.0) as usize + 1
}

/// `None`: the field does not cover the box.
pub fn window(f: &Field, bbox: [f64; 4]) -> Option<Window> {
    let h = &f.head;
    let [w, _, e, n] = bbox;
    let read = f.values.len() / h.columns;
    let top = ((h.north - n) / h.step[1]).floor();
    let bottom = rows(h.north, h.step[1], bbox);
    if top < 0.0 || bottom > read {
        return None;
    }
    let top = top as usize;
    let round = (h.columns as f64 * h.step[0] - 360.0).abs() < 1e-6;
    let from = ((w - h.west) / h.step[0]).floor() as i64;
    let to = ((e - h.west) / h.step[0]).ceil() as i64;
    let column = |c: i64| {
        let all = h.columns as i64;
        let c = if round { c.rem_euclid(all) } else { c };
        (0..all).contains(&c).then_some(c as usize)
    };
    let columns = (from..=to).map(column).collect::<Option<Vec<_>>>()?;
    let values = (top..bottom)
        .flat_map(|r| columns.iter().map(move |c| f.values[r * h.columns + c]))
        .collect();
    Some(Window {
        west: h.west + from as f64 * h.step[0],
        north: h.north - top as f64 * h.step[1],
        columns: columns.len(),
        rows: bottom - top,
        values,
    })
}

/// Whole numbers of `precision`; the rest of the range stays at its ends.
pub fn pack(values: &[f64], f: &GridField) -> Vec<i16> {
    let one = |v: &f64| whole(v * f.scale + f.offset, f.precision);
    values.iter().map(one).collect()
}

fn whole(v: f64, precision: f64) -> i16 {
    if v.is_nan() {
        return MISSING;
    }
    let v = (v / precision).round();
    v.clamp(f64::from(-i16::MAX), f64::from(i16::MAX)) as i16
}

/// Start of the interval, from the beginning of a body.
pub fn since(b: &[u8]) -> Option<i64> {
    let head: &[u8; HEAD] = b.first_chunk()?;
    let from = i64::from_le_bytes(head[21..29].try_into().expect("eight"));
    (&head[..4] == MAGIC).then_some(from)
}

/// So much of a body [`since`] needs.
pub const START: usize = HEAD;

/// Numbers for a map that draws them itself, see [`crate::Engine::field`].
pub const FIELD_MEDIA: &str = "application/x-jafari-field";
/// Samples of the long side.
pub const FIELD_SIZES: std::ops::RangeInclusive<u16> = 16..=512;

/// `east` may be up to a whole turn past 180°, `parts` have both sides then.
/// Every sample is what [`forecast`] tells there, between the same points.
pub fn field(
    parts: &BTreeMap<usize, Body>,
    f: &GridField,
    area: [f64; 4],
    bbox: [f64; 4],
    size: u16,
) -> Vec<u8> {
    let [w, s, e, n] = bbox;
    let long = (e - w).max(n - s);
    let side = |d: f64| ((d / long * f64::from(size)).round() as u16).clamp(2, size);
    let (columns, rows) = (side(e - w), side(n - s));
    let mut out = b"JFL1".to_vec();
    out.extend([f.planes() as u8, 0, 0, 0]);
    bbox.iter().for_each(|v| out.extend(v.to_le_bytes()));
    out.extend(columns.to_le_bytes());
    out.extend(rows.to_le_bytes());
    out.extend((f.precision as f32).to_le_bytes());
    let at =
        |from: f64, to: f64, i: u16, n: u16| from + (to - from) * f64::from(i) / f64::from(n - 1);
    let mut planes = vec![Vec::new(); f.planes()];
    for j in 0..rows {
        let lat = at(n, s, j, rows);
        for i in 0..columns {
            let lon = turned(at(w, e, i, columns));
            let inside = (area[0]..=area[2]).contains(&lon) && (area[1]..=area[3]).contains(&lat);
            let part = parts.get(&part_of(lon, lat)).filter(|_| inside);
            let v = part.and_then(|b| b.value(lon, lat));
            for (k, p) in planes.iter_mut().enumerate() {
                let v = v.as_ref().and_then(|v| v.get(k));
                p.push(v.map_or(MISSING, |v| whole(*v, f.precision)));
            }
        }
    }
    for v in planes.iter().flatten() {
        out.extend(v.to_le_bytes());
    }
    out
}

fn turned(lon: f64) -> f64 {
    if lon > 180.0 { lon - 360.0 } else { lon }
}

/// Numbers of the parts under a box of [`field`].
pub fn parts_under([w, s, e, n]: [f64; 4], area: [f64; 4]) -> Vec<usize> {
    // What lies on the edge of two parts is of the southern or eastern one: a
    // box that ends there needs all of those along its side.
    let hair = 1e-9;
    let cut = |w: f64, e: f64| {
        [
            w.max(area[0]),
            s.max(area[1]) - hair,
            e.min(area[2]) + hair,
            n.min(area[3]),
        ]
    };
    let mut out: Vec<usize> = parts(cut(w, e.min(180.0)))
        .into_iter()
        .chain(parts(cut(-180.0, e - 360.0)))
        .map(|p| p.0)
        .collect();
    // A box that only touches an edge has no area there, but has points.
    let corners = [(w, s), (w, n), (e, s), (e, n)];
    out.extend(corners.map(|(x, y)| part_of(turned(x), y)));
    out.sort_unstable();
    out.dedup();
    out
}

impl Body {
    pub fn bounds(&self) -> [f64; 4] {
        [
            self.west,
            self.north - self.step[1] * (self.rows - 1) as f64,
            self.west + self.step[0] * (self.columns - 1) as f64,
            self.north,
        ]
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.push(self.planes.len() as u8);
        for t in [self.run, self.at, self.from] {
            out.extend(t.to_le_bytes());
        }
        for v in [self.west, self.north, self.step[0], self.step[1]] {
            out.extend(v.to_le_bytes());
        }
        for n in [self.columns, self.rows] {
            out.extend((n as u16).to_le_bytes());
        }
        out.extend(self.precision.to_le_bytes());
        // Neighbours are alike: their differences are small.
        let mut raw = Vec::new();
        for row in self.planes.iter().flat_map(|p| p.chunks(self.columns)) {
            let mut last = 0i16;
            for v in row {
                raw.extend(v.wrapping_sub(last).to_le_bytes());
                last = *v;
            }
        }
        let mut z = flate2::write::ZlibEncoder::new(out, flate2::Compression::best());
        z.write_all(&raw).expect("written to memory");
        z.finish().expect("written to memory")
    }

    /// `None`: damaged. Files of strangers come here too.
    pub fn decode(b: &[u8]) -> Option<Self> {
        let head: &[u8; HEAD] = b.first_chunk()?;
        if &head[..4] != MAGIC {
            return None;
        }
        let planes = usize::from(head[4]);
        let long = |i: usize| head[5 + i * 8..13 + i * 8].try_into().expect("eight");
        let [run, at, from] = [0, 1, 2].map(|i| i64::from_le_bytes(long(i)));
        let [west, north, dx, dy] = [3, 4, 5, 6].map(|i| f64::from_le_bytes(long(i)));
        let two = |i: usize| usize::from(u16::from_le_bytes([head[i], head[i + 1]]));
        let (columns, rows) = (two(61), two(63));
        let precision = f64::from_le_bytes(head[65..73].try_into().expect("eight"));
        let points = columns * rows;
        let times = 0..1i64 << 40;
        let fits = (1..=2).contains(&planes)
            && columns >= 2
            && rows >= 2
            && points <= MAX_POINTS
            && [run, from, at].iter().all(|t| times.contains(t))
            && run <= from
            && from <= at
            && (-540.0..=540.0).contains(&west)
            && (-90.0..=90.0).contains(&north)
            && [dx, dy].iter().all(|d| *d > 1e-4 && *d <= 10.0)
            && precision > 0.0
            && precision <= 1e9;
        if !fits {
            return None;
        }
        let size = points * planes * 2;
        let mut raw = Vec::new();
        flate2::read::ZlibDecoder::new(&b[HEAD..])
            .take(size as u64 + 1)
            .read_to_end(&mut raw)
            .ok()?;
        if raw.len() != size {
            return None;
        }
        let plane = |p: &[u8]| {
            let mut out = Vec::with_capacity(points);
            for row in p.chunks(columns * 2) {
                let mut last = 0i16;
                for d in row.as_chunks::<2>().0 {
                    last = last.wrapping_add(i16::from_le_bytes(*d));
                    out.push(last);
                }
            }
            out
        };
        Some(Self {
            run,
            at,
            from,
            west,
            north,
            step: [dx, dy],
            columns,
            rows,
            precision,
            planes: raw.chunks(points * 2).map(plane).collect(),
        })
    }

    /// Between the four points around; `None` outside and beside a missing one.
    fn at(&self, plane: &[i16], x: f64, y: f64) -> Option<f64> {
        let edge = |v: f64, n: usize| {
            let v = if v < 0.0 && v > -1e-6 { 0.0 } else { v };
            let i = (v.floor() as usize).min(n - 2);
            let t = v - i as f64;
            (v >= 0.0 && t <= 1.0 + 1e-6).then_some((i, t.min(1.0)))
        };
        let ((i, tx), (j, ty)) = (edge(x, self.columns)?, edge(y, self.rows)?);
        let mut sum = 0.0;
        for (dj, wy) in [(0, 1.0 - ty), (1, ty)] {
            for (di, wx) in [(0, 1.0 - tx), (1, tx)] {
                let w = wx * wy;
                if w > 0.0 {
                    let v = plane[(j + dj) * self.columns + i + di];
                    if v == MISSING {
                        return None;
                    }
                    sum += w * f64::from(v);
                }
            }
        }
        Some(sum * self.precision)
    }

    fn cell(&self, lon: f64, lat: f64) -> (f64, f64) {
        (
            (lon - self.west) / self.step[0],
            (self.north - lat) / self.step[1],
        )
    }

    pub fn value(&self, lon: f64, lat: f64) -> Option<Vec<f64>> {
        let (x, y) = self.cell(lon, lat);
        self.planes.iter().map(|p| self.at(p, x, y)).collect()
    }

    /// Its length, for a vector.
    fn size(&self, x: f64, y: f64) -> Option<f64> {
        let first = self.at(&self.planes[0], x, y)?;
        match self.planes.get(1) {
            Some(p) => Some(first.hypot(self.at(p, x, y)?)),
            None => Some(first),
        }
    }
}

/// A picture of 256×256 of a layer, transparent outside `bbox`. `parts` are
/// those [`parts`] tells for the tile, by their numbers.
pub fn tile(
    parts: &BTreeMap<usize, Body>,
    l: &GridLayer,
    bbox: [f64; 4],
    (z, x, y): (u8, u32, u32),
) -> Vec<u8> {
    let side = 256.0 * f64::from(1u32 << z);
    let place = |i: u32, k: u32| (f64::from(i) * 256.0 + f64::from(k) + 0.5) / side;
    if l.smooth {
        return soft(parts, l, bbox, (z, x, y));
    }
    let [w, s, e, n] = bbox;
    let columns: Vec<f64> = (0..256).map(|k| place(x, k) * 360.0 - 180.0).collect();
    let mut pixels = Vec::with_capacity(257 * 256);
    for k in 0..256 {
        // No filter.
        pixels.push(0);
        let lat = (PI * (1.0 - 2.0 * place(y, k))).sinh().atan().to_degrees();
        // Of the column before: a search for every pixel would be slow.
        let mut last: Option<(usize, Option<&Body>)> = None;
        for lon in &columns {
            let inside = (w..=e).contains(lon) && (s..=n).contains(&lat);
            let number = part_of(*lon, lat);
            let part = match last {
                Some((n, b)) if n == number => b,
                _ => parts.get(&number),
            };
            last = Some((number, part));
            let v = part.filter(|_| inside).and_then(|b| {
                let (x, y) = b.cell(*lon, lat);
                b.size(x, y)
            });
            pixels.push(v.map_or(0, |v| band(l, v)));
        }
    }
    png(&pixels, &palette(l))
}

/// Points of the grid beside a place that a smooth picture looks at.
const BESIDE: f64 = 2.0;

/// The box a picture needs, with the points beyond its edges and on the other
/// side of the 180th meridian.
pub fn parts_beside([w, s, e, n]: [f64; 4], step: f64) -> Vec<usize> {
    let more = BESIDE * step;
    let turn = |by: f64| {
        parts([
            (w - more + by).max(-180.0),
            (s - more).max(-90.0),
            (e + more + by).min(180.0),
            (n + more).min(90.0),
        ])
    };
    let all = [0.0, 360.0, -360.0].into_iter().flat_map(turn);
    let mut out: Vec<usize> = all.map(|p| p.0).collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// [`tile`] of a smooth layer. Between whole numbers on a coarse grid straight
/// lines leave teeth along the edges: a cubic B-spline does not.
fn soft(
    parts: &BTreeMap<usize, Body>,
    l: &GridLayer,
    bbox: [f64; 4],
    (z, x, y): (u8, u32, u32),
) -> Vec<u8> {
    let Some(step) = parts.values().next().map(|b| b.step) else {
        return png(&[0; 257 * 256], &palette(l));
    };
    let side = 256.0 * f64::from(1u32 << z);
    let place = |i: u32, k: u32| (f64::from(i) * 256.0 + f64::from(k) + 0.5) / side;
    let [w, s, e, n] = bbox;
    let lons: Vec<f64> = (0..256).map(|k| place(x, k) * 360.0 - 180.0).collect();
    let lat = |k: u32| (PI * (1.0 - 2.0 * place(y, k))).sinh().atan().to_degrees();
    let lats: Vec<f64> = (0..256).map(lat).collect();
    // The first of four points and their weights.
    let spline = |v: f64, step: f64| {
        let v = v / step;
        let t = v - v.floor();
        let u = 1.0 - t;
        let near = |t: f64| (3.0 * t * t * t - 6.0 * t * t + 4.0) / 6.0;
        (
            v.floor() as i64 - 1,
            [u * u * u / 6.0, near(t), near(u), t * t * t / 6.0],
        )
    };
    let across: Vec<_> = lons.iter().map(|v| spline(*v, step[0])).collect();
    let down: Vec<_> = lats.iter().map(|v| spline(*v, step[1])).collect();
    let (left, right) = (across[0].0, across[255].0 + 4);
    let node = |i: i64, j: i64| {
        let lon = (i as f64 * step[0] + 180.0).rem_euclid(360.0) - 180.0;
        // Over a pole there is nothing.
        let lat = (j as f64 * step[1]).clamp(-90.0, 90.0);
        let b = parts.get(&part_of(lon, lat))?;
        let (x, y) = b.cell(lon, lat);
        b.size(x, y)
    };
    let mut rows: BTreeMap<i64, Vec<Option<f64>>> = BTreeMap::new();
    let mut pixels = Vec::with_capacity(257 * 256);
    for (lat, (top, wy)) in lats.iter().zip(&down) {
        // No filter.
        pixels.push(0);
        for j in *top..top + 4 {
            rows.entry(j)
                .or_insert_with(|| (left..right).map(|i| node(i, j)).collect());
        }
        // To the south the numbers grow smaller.
        rows.retain(|j, _| (*top..top + 4).contains(j));
        let four: Vec<&Vec<Option<f64>>> = rows.values().collect();
        for (lon, (first, wx)) in lons.iter().zip(&across) {
            let at = (first - left) as usize;
            let inside = (w..=e).contains(lon) && (s..=n).contains(lat);
            let v = inside.then(|| {
                (0..4).try_fold(0.0, |sum, k| {
                    let row = &four[k][at..at + 4];
                    let of = row.iter().zip(wx);
                    let row = of.map(|(v, w)| Some((*v)? * w)).sum::<Option<f64>>()?;
                    Some(sum + row * wy[k])
                })
            });
            pixels.push(v.flatten().map_or(0, |v| shade(l, v)));
        }
    }
    png(&pixels, &palette(l))
}

/// Shades from the first band of a smooth layer to its last one.
const SHADES: usize = 255;

/// Number of the shade from 1; 0 is nothing.
fn shade(l: &GridLayer, v: f64) -> u8 {
    let (first, last) = (l.bands[0].0, l.bands[l.bands.len() - 1].0);
    if v < first {
        return 0;
    }
    let share = ((v - first) / (last - first)).min(1.0);
    1 + (share * (SHADES - 1) as f64).round() as u8
}

/// Red, green, blue and opacity of the numbers from 1.
fn palette(l: &GridLayer) -> Vec<[u8; 4]> {
    let parts = |c: &str| {
        let part = |i: usize| c.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok());
        [part(1), part(3), part(5), part(7).or(Some(255))].map(|v| v.unwrap_or(0))
    };
    let bands: Vec<(f64, [u8; 4])> = l.bands.iter().map(|(v, c)| (*v, parts(c))).collect();
    if !l.smooth {
        return bands.into_iter().map(|b| b.1).collect();
    }
    let (first, last) = (bands[0].0, bands[bands.len() - 1].0);
    let of = |i: usize| {
        let v = first + (last - first) * i as f64 / (SHADES - 1) as f64;
        let next = bands.partition_point(|b| b.0 <= v).min(bands.len() - 1);
        let (a, b) = (&bands[next - 1], &bands[next]);
        let t = ((v - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
        [0, 1, 2, 3].map(|k| {
            let (a, b) = (f64::from(a.1[k]), f64::from(b.1[k]));
            (a + (b - a) * t).round() as u8
        })
    };
    (0..SHADES).map(of).collect()
}

/// Of the ground beyond the tiles, `#rrggbbaa`: the mean of what is around a
/// pole. Only of a smooth layer.
pub fn color(l: &GridLayer, around: &[f64]) -> Option<String> {
    if !l.smooth || around.is_empty() {
        return None;
    }
    let mean = around.iter().sum::<f64>() / around.len() as f64;
    let i = shade(l, mean).max(1);
    let [r, g, b, a] = palette(l)[usize::from(i) - 1];
    Some(format!("#{r:02x}{g:02x}{b:02x}{a:02x}"))
}

/// Number of the band from 1; 0 is nothing.
fn band(l: &GridLayer, v: f64) -> u8 {
    let n = l.bands.partition_point(|b| b.0 <= v);
    if n == 0 && l.open { 1 } else { n as u8 }
}

/// 256×256, color 0 is transparent. <https://www.w3.org/TR/png-3/>
fn png(pixels: &[u8], colors: &[[u8; 4]]) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |name: &[u8; 4], data: &[u8]| {
        out.extend((data.len() as u32).to_be_bytes());
        let from = out.len();
        out.extend(name);
        out.extend(data);
        let mut crc = flate2::Crc::new();
        crc.update(&out[from..]);
        out.extend(crc.sum().to_be_bytes());
    };
    // 8 bits, a palette.
    chunk(b"IHDR", &[0, 0, 1, 0, 0, 0, 1, 0, 8, 3, 0, 0, 0]);
    let mut palette = vec![0; 3];
    palette.extend(colors.iter().flat_map(|c| [c[0], c[1], c[2]]));
    chunk(b"PLTE", &palette);
    let mut opacity = vec![0];
    if colors.iter().any(|c| c[3] < 255) {
        opacity.extend(colors.iter().map(|c| c[3]));
    }
    chunk(b"tRNS", &opacity);
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    z.write_all(pixels).expect("written to memory");
    chunk(b"IDAT", &z.finish().expect("written to memory"));
    chunk(b"IEND", &[]);
    out
}

/// Colors with their limits, made of the bands: they cannot disagree.
pub fn legend(g: &Grid, l: &GridLayer) -> Vec<LegendEntry> {
    let unit = g.fields.iter().find(|f| f.id == l.field);
    let unit = unit.map_or("", |f| f.unit.as_str());
    let last = l.bands.len() - 1;
    let one = |(i, (from, color)): (usize, &(f64, String))| {
        let text = |lang: usize| {
            let n = |v: f64| {
                let s = v.to_string().replace('-', "\u{2212}");
                if lang == 2 { s } else { s.replace('.', ",") }
            };
            let to = l.bands.get(i + 1).map(|b| n(b.0));
            let from = n(*from);
            let u = unit_name(unit, lang);
            match to {
                Some(to) if i == 0 && l.open => {
                    match (lang, u) {
                        (0, "°C") => format!("{to} °C-тан төмен"),
                        // The ending would have to agree with the unit.
                        (0, _) => format!("< {to} {u}"),
                        (1, _) => format!("ниже {to} {u}"),
                        _ => format!("below {to} {u}"),
                    }
                }
                Some(to) => format!("{from}…{to} {u}"),
                None if last == 0 && l.open => u.to_owned(),
                None => format!("≥ {from} {u}"),
            }
        };
        LegendEntry {
            // How faint it is belongs to the map.
            color: color[..7].to_owned(),
            names: texts([text(0), text(1), text(2)]),
        }
    };
    l.bands.iter().enumerate().map(one).collect()
}

pub fn texts([kk, ru, en]: [String; 3]) -> Names {
    [("kk", kk), ("ru", ru), ("en", en)]
        .map(|(l, t)| (l.to_owned(), t))
        .into()
}

fn unit_name(u: &str, lang: usize) -> &str {
    let ours = match u {
        "mm" => "мм",
        "m/s" => "м/с",
        "hPa" => "гПа",
        u => u,
    };
    if lang == 2 { u } else { ours }
}

pub fn item_id(field: &str, at: i64, part: usize) -> String {
    format!("{field}/{at}/{part}")
}

/// Field, time and part.
pub fn parse_id(id: &str) -> Option<(&str, i64, usize)> {
    let mut p = id.split('/');
    let (field, at, part) = (p.next()?, p.next()?.parse().ok()?, p.next()?.parse().ok()?);
    let fits = part < ACROSS * DOWN && item_id(field, at, part) == id;
    fits.then_some((field, at, part))
}

/// A body from a package, looked at before it is stored.
pub fn item(d: &Definition, id: &str, data: Vec<u8>) -> Option<Item> {
    let (field, at, _) = parse_id(id)?;
    let f = d.grid.as_ref()?.fields.iter().find(|f| f.id == field)?;
    let b = Body::decode(&data)?;
    if b.at != at || b.planes.len() != f.planes() || b.precision != f.precision {
        return None;
    }
    Some(Item {
        id: id.to_owned(),
        category: None,
        until: None,
        bounds: b.bounds(),
        names: MEDIA.into(),
        body: data,
    })
}

/// Values of all fields and times in points of one part, from its bodies. Each
/// body is unpacked once, however many points there are.
pub fn forecasts(
    d: &Definition,
    points: &[[f64; 2]],
    bodies: &[(String, Vec<u8>)],
) -> Vec<Forecast> {
    let none = Forecast {
        run: None,
        times: Vec::new(),
    };
    let mut all = vec![none; points.len()];
    let Some(g) = &d.grid else { return all };
    for (n, f) in g.fields.iter().enumerate() {
        for (id, body) in bodies {
            let Some((field, at, _)) = parse_id(id).filter(|p| p.0 == f.id) else {
                continue;
            };
            let Some(b) = Body::decode(body) else {
                tracing::error!(source = d.id, field, at, "a damaged field");
                continue;
            };
            for (out, [lon, lat]) in all.iter_mut().zip(points) {
                out.run = out.run.max(Some(b.run));
                let Some(v) = b.value(*lon, *lat) else {
                    continue;
                };
                let value = match v[..] {
                    [east, north] => ForecastValue {
                        value: round(east.hypot(north), f.precision),
                        // Where it blows from, as people say it.
                        from_degrees: Some(
                            (-east).atan2(-north).to_degrees().rem_euclid(360.0).round() % 360.0,
                        ),
                        since: None,
                    },
                    _ => ForecastValue {
                        value: round(v[0], f.precision),
                        from_degrees: None,
                        since: f.lasts().then_some(b.from),
                    },
                };
                let t = match out.times.iter_mut().find(|t| t.at == at) {
                    Some(t) => t,
                    None => {
                        out.times.push(ForecastTime {
                            at,
                            values: vec![None; g.fields.len()],
                        });
                        out.times.last_mut().expect("just added")
                    }
                };
                t.values[n] = Some(value);
            }
        }
    }
    for out in &mut all {
        out.times.sort_by_key(|t| t.at);
    }
    all
}

fn round(v: f64, precision: f64) -> f64 {
    let n = (v / precision).round();
    // 0.1 × 3 is not 0.30000000000000004.
    let v: f64 = format!("{:.9e}", n * precision).parse().unwrap_or(v);
    if v == 0.0 { 0.0 } else { v }
}

#[cfg(test)]
mod tests;
