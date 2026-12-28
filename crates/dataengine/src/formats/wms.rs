//! Web Map Service: requests for tiles and the check of what came.
//! OGC 01-068r3 (1.1.1) and 06-042 (1.3.0).

use super::{FormatError, with_params};
use crate::definition::{Detail, Raster};
use std::io::Read;

/// Of all zooms together.
pub const MAX_TILES: usize = 1000;
/// Of pictures of places: the overview of the world and an area with room for
/// a large country.
const MAX_PLACES: usize = 1200;
/// Of pictures that never change and are downloaded once.
const MAX_STILL: usize = 2500;

/// The most tiles the pyramid may have.
pub fn most(raster: &Raster) -> usize {
    if raster.places {
        MAX_PLACES
    } else if raster.day.is_some() {
        MAX_STILL
    } else {
        MAX_TILES
    }
}
/// The edge of the square map.
const NORTH: f64 = 85.051_128;
const EDGE: f64 = 20_037_508.342_789_244;

/// `GetMap` for a Mercator tile. `base` is the address of the service; its own
/// parameters stay, among them `version` (1.3.0 without it) and `format`.
/// An address with `{z}`, `{x}` and `{y}` is used as a template of tiles.
pub fn tile_url(base: &str, raster: &Raster, z: u8, x: u32, y: u32) -> String {
    if ["{z}", "{x}", "{y}"].iter().all(|p| base.contains(p)) {
        return base
            .replace("{z}", &z.to_string())
            .replace("{x}", &x.to_string())
            .replace("{y}", &y.to_string());
    }
    let query = base.split_once('?').map_or("", |(_, q)| q);
    let param = |name: &str| {
        query
            .split('&')
            .filter_map(|p| p.split_once('='))
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v)
    };
    let old = param("version").is_some_and(|v| v.starts_with("1.1") || v.starts_with("1.0"));
    let size = 2.0 * EDGE / f64::from(1u32 << z.min(30));
    let (west, north) = (f64::from(x) * size - EDGE, EDGE - f64::from(y) * size);
    // The axes of EPSG:3857 are east, north in both versions.
    let bbox = format!(
        "{west:.4},{:.4},{:.4},{north:.4}",
        north - size,
        west + size
    );
    let mut set = vec![
        ("service", "WMS"),
        ("request", "GetMap"),
        ("version", if old { "1.1.1" } else { "1.3.0" }),
        ("layers", &raster.layer),
        ("styles", &raster.style),
        (if old { "srs" } else { "crs" }, "EPSG:3857"),
        ("bbox", &bbox),
        ("width", "256"),
        ("height", "256"),
    ];
    if param("format").is_none() {
        set.push(("format", "image/png"));
    }
    if param("transparent").is_none() {
        set.push(("transparent", "true"));
    }
    with_params(base, &set)
}

/// Tiles `(z, x, y)` of the pyramid that touch the box, then those of the
/// detail; an error above [`most`].
pub fn tiles(raster: &Raster, bbox: [f64; 4]) -> Result<Vec<(u8, u32, u32)>, FormatError> {
    let bad = |s: &str| Err(FormatError::Mapping(s.into()));
    if !valid(&bbox) {
        return bad("bbox");
    }
    if raster.min_zoom > raster.max_zoom || raster.max_zoom > 22 {
        return bad("raster zooms");
    }
    let (mut out, most) = (Vec::new(), most(raster));
    for z in raster.min_zoom..=raster.max_zoom {
        if !add(&mut out, z, bbox, most) {
            return bad(&format!("more than {most} tiles"));
        }
    }
    if let Some(d) = &raster.detail {
        if !valid(&d.bbox) || d.max_zoom <= raster.max_zoom || d.max_zoom > 22 {
            return bad("raster detail");
        }
        for z in raster.max_zoom + 1..=d.max_zoom {
            if !add(&mut out, z, d.bbox, most) {
                break;
            }
        }
    }
    Ok(out)
}

/// The detail as far as there are tiles for it. Places come from files too,
/// with all their zooms and from anywhere in the box, as far as Mercator goes.
pub fn detail(raster: &Raster, bbox: [f64; 4]) -> Option<Detail> {
    let d = raster.detail.as_ref()?;
    if raster.places {
        let [w, s, e, n] = bbox;
        return Some(Detail {
            bbox: [w, s.max(-NORTH), e, n.min(NORTH)],
            max_zoom: d.max_zoom,
        });
    }
    let deepest = tiles(raster, bbox).ok()?.last()?.0;
    (deepest > raster.max_zoom).then_some(Detail {
        bbox: d.bbox,
        max_zoom: deepest,
    })
}

fn valid([w, s, e, n]: &[f64; 4]) -> bool {
    [w, s, e, n].iter().all(|v| v.is_finite()) && w <= e && s <= n
}

/// `false`: there is no place for this zoom.
fn add(out: &mut Vec<(u8, u32, u32)>, z: u8, [w, s, e, n]: [f64; 4], most: usize) -> bool {
    let side = f64::from(1u32 << z);
    let cell = |v: f64| (v * side).floor().clamp(0.0, side - 1.0) as u32;
    let col = |lon: f64| cell((lon + 180.0) / 360.0);
    let row = |lat: f64| {
        let r = lat.clamp(-NORTH, NORTH).to_radians();
        cell((1.0 - r.tan().asinh() / std::f64::consts::PI) / 2.0)
    };
    let (x0, x1, y0, y1) = (col(w), col(e), row(n), row(s));
    let count = u64::from(x1 - x0 + 1) * u64::from(y1 - y0 + 1);
    if out.len() as u64 + count > most as u64 {
        return false;
    }
    for y in y0..=y1 {
        out.extend((x0..=x1).map(|x| (z, x, y)));
    }
    true
}

/// The media type of a whole PNG or JPEG of 256×256. Services answer errors
/// as XML with the status 200; that is [`FormatError::Service`].
pub fn check_tile(data: &[u8]) -> Result<&'static str, FormatError> {
    let (media, size) = picture(data)?;
    if size == (256, 256) {
        Ok(media)
    } else {
        Err(FormatError::Picture)
    }
}

/// Media type and size of a whole PNG or JPEG, for example of a camera.
pub fn picture(data: &[u8]) -> Result<(&'static str, (u32, u32)), FormatError> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        let int = |at: usize| {
            data.get(at..at + 4)
                .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
        };
        let whole = data.ends_with(b"IEND\xae\x42\x60\x82") && data.get(12..16) == Some(b"IHDR");
        return match (whole, int(16), int(20)) {
            (true, Some(w), Some(h)) => Ok(("image/png", (w, h))),
            _ => Err(FormatError::Picture),
        };
    }
    if data.starts_with(&[0xff, 0xd8, 0xff]) {
        return jpeg_size(data)
            .map(|s| ("image/jpeg", s))
            .ok_or(FormatError::Picture);
    }
    Err(super::xml::service_error(data).unwrap_or(FormatError::Picture))
}

/// [`check_tile`] for a file of a stranger: every part of a PNG is where it
/// has to be, whole, and as large as the head says. Tells also whether
/// nothing at all can be seen.
pub fn check_whole(data: &[u8]) -> Result<(&'static str, bool), FormatError> {
    let media = check_tile(data)?;
    if media != "image/png" {
        return Ok((media, false));
    }
    let seen = unpack(data).ok_or(FormatError::Picture)?.has_something();
    Ok((media, !seen))
}

/// Whether nothing is seen at a point of a tile, `x` and `y` in 0..256.
/// What cannot be told so simply counts as seen.
pub fn is_clear_at(data: &[u8], x: usize, y: usize) -> bool {
    unpack(data).and_then(|p| p.alpha(x, y)) == Some(0)
}

/// The points of a PNG of 256×256, still as differences.
struct Png {
    bits: u8,
    color: u8,
    interlaced: bool,
    /// Bytes of a row, with that of its filter.
    row: usize,
    raw: Vec<u8>,
    /// How much of each color of the palette is seen.
    alphas: Vec<u8>,
}

impl Png {
    fn has_something(&self) -> bool {
        if self.interlaced {
            return true;
        }
        // Differences of zeros are zeros whatever the filter is: transparent
        // black, or the first color of a palette that begins with nothing.
        let clear = self.alphas.first() == Some(&0);
        let nothing = [4, 6].contains(&self.color) || self.color == 3 && clear;
        let zero = |r: &[u8]| r[1..].iter().all(|b| *b == 0);
        !(nothing && self.raw.chunks(self.row).all(zero))
    }

    fn alpha(&self, x: usize, y: usize) -> Option<u8> {
        let wide = match (self.color, self.bits, self.interlaced) {
            (3, 8, false) => 1,
            (4, 8, false) => 2,
            (6, 8, false) => 4,
            _ => return None,
        };
        let mut above = vec![0; self.row - 1];
        for r in self.raw.chunks(self.row).take(y + 1) {
            let mut line = r[1..].to_vec();
            for i in 0..line.len() {
                let left = if i < wide { 0 } else { line[i - wide] };
                let corner = if i < wide { 0 } else { above[i - wide] };
                let (a, b, c) = (i32::from(left), i32::from(above[i]), i32::from(corner));
                let guess = match r[0] {
                    0 => 0,
                    1 => a,
                    2 => b,
                    3 => (a + b) / 2,
                    4 => {
                        let far = |v: i32| (a + b - c - v).abs();
                        if far(a) <= far(b) && far(a) <= far(c) {
                            a
                        } else if far(b) <= far(c) {
                            b
                        } else {
                            c
                        }
                    }
                    _ => return None,
                };
                line[i] = line[i].wrapping_add(guess as u8);
            }
            above = line;
        }
        let last = *above.get(x * wide + wide - 1)?;
        Some(match self.color {
            3 => self.alphas.get(usize::from(last)).copied().unwrap_or(255),
            _ => last,
        })
    }
}

/// `None`: it is damaged. <https://www.w3.org/TR/png-3/>
fn unpack(data: &[u8]) -> Option<Png> {
    let mut rest = data.get(8..)?;
    let (mut head, mut packed, mut alphas) = (None, Vec::new(), Vec::new());
    loop {
        let len = u32::from_be_bytes(*rest.first_chunk()?) as usize;
        let body = rest.get(4..len.checked_add(8)?)?;
        let crc = rest.get(len + 8..len + 12)?;
        let mut c = flate2::Crc::new();
        c.update(body);
        if c.sum().to_be_bytes() != crc {
            return None;
        }
        let (name, body) = body.split_at(4);
        rest = &rest[len + 12..];
        match name {
            b"IHDR" if head.is_none() => {
                let h: &[u8; 13] = body.try_into().ok()?;
                head = Some((h[8], h[9], h[12]));
            }
            _ if head.is_none() => return None,
            b"IDAT" => packed.extend_from_slice(body),
            b"tRNS" => alphas = body.to_vec(),
            b"IEND" => break,
            _ => {}
        }
    }
    if !rest.is_empty() {
        return None;
    }
    let (bits, color, interlaced) = head?;
    let (channels, fits): (usize, &[u8]) = match color {
        0 => (1, &[1, 2, 4, 8, 16]),
        2 => (3, &[8, 16]),
        3 => (1, &[1, 2, 4, 8]),
        4 => (2, &[8, 16]),
        6 => (4, &[8, 16]),
        _ => return None,
    };
    if !fits.contains(&bits) || interlaced > 1 {
        return None;
    }
    let row = 1 + (256 * channels * usize::from(bits)).div_ceil(8);
    // Seven passes have more filters and more rounding, but not twice.
    let most = row * 256 * if interlaced == 1 { 2 } else { 1 };
    let mut raw = Vec::new();
    std::io::Read::take(flate2::read::ZlibDecoder::new(&packed[..]), most as u64 + 1)
        .read_to_end(&mut raw)
        .ok()?;
    let whole = if interlaced == 1 {
        raw.len() > row * 128 && raw.len() <= most
    } else {
        raw.len() == most
    };
    whole.then_some(Png {
        bits,
        color,
        interlaced: interlaced == 1,
        row,
        raw,
        alphas,
    })
}

fn jpeg_size(data: &[u8]) -> Option<(u32, u32)> {
    // Some encoders pad the end with zeros.
    let end = data.iter().rposition(|b| *b != 0)?;
    if data[..=end].last_chunk::<2>()? != &[0xff, 0xd9] {
        return None;
    }
    let two = |i: usize| {
        data.get(i..i + 2)
            .map(|b| u32::from(u16::from_be_bytes([b[0], b[1]])))
    };
    let mut at = 2;
    loop {
        if *data.get(at)? != 0xff {
            return None;
        }
        match *data.get(at + 1)? {
            0xff => at += 1, // fill byte
            // Start of frame; C4, C8 and CC are other segments.
            m @ 0xc0..=0xcf if ![0xc4, 0xc8, 0xcc].contains(&m) => {
                return Some((two(at + 7)?, two(at + 5)?));
            }
            0xd8..=0xda | 0x01 => return None,
            _ => at += 2 + two(at + 2)?.max(2) as usize,
        }
    }
}
