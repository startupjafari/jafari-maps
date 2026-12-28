//! Labels of PDS3 (Object Description Language, PDS Standards Reference 3.8,
//! chapter 12), attached to the image or beside it.

use super::label::{Map, metres, number};
use super::{Grid, Kind, Meaning, Order, Plain, Raster, named};
use anyhow::{Context, Result, bail, ensure};
use geocore::Body;
use std::path::Path;

struct Item {
    /// Objects and groups around it, the outer one first.
    inside: Vec<String>,
    key: String,
    value: String,
}

pub(super) struct Label(Vec<Item>);

impl Label {
    /// Reads up to the line `END`; the rest may be the image.
    pub(super) fn parse(raw: &[u8]) -> Result<Self> {
        let mut items = Vec::new();
        let mut inside: Vec<String> = Vec::new();
        let mut lines = raw.split(|b| *b == b'\n').map(|l| {
            let text = String::from_utf8_lossy(l);
            uncomment(text.trim_end_matches('\r')).trim().to_owned()
        });
        while let Some(line) = lines.next() {
            if line == "END" {
                return Ok(Self(items));
            }
            ensure!(items.len() < 100_000, "an endless label");
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let (key, mut value) = (key.trim().to_ascii_uppercase(), value.trim().to_owned());
            // Texts and lists go on until they are closed.
            while !closed(&value) {
                let next = lines.next().context("a value of the label has no end")?;
                value.push(' ');
                value.push_str(&next);
                ensure!(value.len() < 1 << 20, "an endless value in the label");
            }
            match key.as_str() {
                "OBJECT" | "GROUP" => inside.push(value.to_ascii_uppercase()),
                "END_OBJECT" | "END_GROUP" => drop(inside.pop()),
                _ => items.push(Item {
                    inside: inside.clone(),
                    key,
                    value,
                }),
            }
        }
        bail!("the label has no end")
    }

    /// A value in an object, at any depth; in no object for "".
    fn get(&self, object: &str, key: &str) -> Option<&str> {
        let fits = |i: &&Item| {
            i.key == key
                && if object.is_empty() {
                    i.inside.is_empty() || i.inside.iter().all(|o| o.ends_with("FILE"))
                } else {
                    i.inside.iter().any(|o| o == object)
                }
        };
        let value = self.0.iter().find(fits)?.value.trim();
        let plain = value.trim_matches(['"', '\'']).trim();
        (!matches!(plain, "" | "N/A" | "NULL" | "UNK")).then_some(value)
    }

    /// Text without quotes.
    fn text(&self, object: &str, key: &str) -> Option<String> {
        let v = self.get(object, key)?;
        Some(v.trim_matches(['"', '\'']).trim().to_owned())
    }

    /// A number with its unit.
    fn number(&self, object: &str, key: &str) -> Option<(f64, Option<String>)> {
        let (v, unit) = with_unit(self.get(object, key)?);
        Some((number(v, None)?, unit.map(str::to_owned)))
    }

    fn count(&self, object: &str, key: &str) -> Option<usize> {
        let v = self.number(object, key)?.0;
        ((0.0..1e15).contains(&v) && v.fract() == 0.0).then_some(v as usize)
    }
}

/// Without `/* … */`, which never spans lines, unless it is in a text.
fn uncomment(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(at) = rest.find("/*") {
        if rest[..at].matches('"').count() % 2 == 1 {
            break;
        }
        out.push_str(&rest[..at]);
        rest = match rest[at..].find("*/") {
            Some(end) => &rest[at + end + 2..],
            None => "",
        };
    }
    out + rest
}

fn closed(v: &str) -> bool {
    let count = |c| v.matches(c).count();
    !v.is_empty()
        && count('"').is_multiple_of(2)
        && count('(') <= count(')')
        && count('{') <= count('}')
        || v.starts_with('"') && v.len() > 1 && v.ends_with('"')
}

/// `16 <pix/deg>`: the number and what is in the brackets.
fn with_unit(v: &str) -> (&str, Option<&str>) {
    match v.split_once('<') {
        Some((v, unit)) => (v.trim(), Some(unit.trim_end_matches('>').trim())),
        None => (v.trim(), None),
    }
}

fn kind(name: &str, bits: usize) -> Result<(Kind, bool)> {
    let name = name.to_ascii_uppercase();
    let big = !(name.starts_with("LSB") || name.starts_with("PC") || name.starts_with("VAX"));
    let unsigned = name.contains("UNSIGNED");
    let kind = match (bits, name.contains("REAL") || name.contains("FLOAT")) {
        _ if name.starts_with("VAX") && name.contains("REAL") => {
            bail!("numbers of a VAX are not read")
        }
        (32, true) => Kind::F32,
        (64, true) => Kind::F64,
        (8, false) if unsigned || !name.contains("INTEGER") => Kind::U8,
        (8, false) => Kind::I8,
        (16, false) if unsigned => Kind::U16,
        (16, false) => Kind::I16,
        (32, false) if unsigned => Kind::U32,
        (32, false) => Kind::I32,
        _ => bail!("samples {name:?} of {bits} bits are not read"),
    };
    Ok((kind, big))
}

/// The file of a pointer and where the image begins there.
fn pointer(l: &Label, label: &Path, object: &str) -> Result<(std::path::PathBuf, u64)> {
    let value = l
        .get("", &format!("^{object}"))
        .with_context(|| format!("the label does not say where the {object} is"))?;
    let value = value.trim_matches(['(', ')']);
    let mut parts: Vec<&str> = value.split(',').map(str::trim).collect();
    let file = if parts[0].starts_with('"') || parts[0].starts_with('\'') {
        named(label, parts.remove(0).trim_matches(['"', '\'']).trim())?
    } else {
        label.to_owned()
    };
    let Some(at) = parts.first() else {
        return Ok((file, 0));
    };
    let (n, unit) = with_unit(at);
    let n: u64 = n.parse().ok().context("the pointer to the image")?;
    let unit = unit.map(str::to_ascii_uppercase);
    // Records and bytes are counted from 1.
    let from = n.checked_sub(1).context("the pointer to the image")?;
    let start = if unit.is_some_and(|u| u.starts_with("BYTE")) {
        Some(from)
    } else {
        let record = l.count("", "RECORD_BYTES").context("RECORD_BYTES")?;
        from.checked_mul(record as u64)
    };
    Ok((file, start.context("the pointer to the image")?))
}

fn map(l: &Label, body: &Body, width: usize, height: usize) -> Result<Grid> {
    const M: &str = "IMAGE_MAP_PROJECTION";
    let n = |key: &str| l.number(M, key);
    let plain = |key: &str| n(key).map(|v| v.0);
    let radii: Vec<f64> = ["A_AXIS_RADIUS", "B_AXIS_RADIUS", "C_AXIS_RADIUS"]
        .iter()
        .filter_map(|k| n(k))
        // Without a unit they are kilometres, as the dictionary has them.
        .map(|(v, u)| match u {
            Some(u) => metres(v, Some(&u)),
            None if v < 1e5 => v * 1000.0,
            None => v,
        })
        .collect();
    let west_positive = l
        .text(M, "POSITIVE_LONGITUDE_DIRECTION")
        .is_some_and(|d| d.eq_ignore_ascii_case("WEST"));
    let sign = if west_positive { -1.0 } else { 1.0 };
    let bounds = (|| {
        let (w, e) = (
            plain("WESTERNMOST_LONGITUDE")?,
            plain("EASTERNMOST_LONGITUDE")?,
        );
        let (s, n) = (plain("MINIMUM_LATITUDE")?, plain("MAXIMUM_LATITUDE")?);
        Some([sign * w, s, sign * e, n])
    })();
    Map {
        name: l
            .text(M, "MAP_PROJECTION_TYPE")
            .context("the label does not say the projection")?,
        radii,
        west_positive,
        bounds,
        center: (plain("CENTER_LONGITUDE"), plain("CENTER_LATITUDE")),
        resolution: n("MAP_RESOLUTION").and_then(|(v, u)| per_degree(v, u.as_deref())),
        scale: n("MAP_SCALE").and_then(|(v, u)| {
            let u = u.unwrap_or_default().to_ascii_lowercase();
            (!u.contains("deg")).then(|| metres(v, Some(&u)))
        }),
        origin: plain("SAMPLE_PROJECTION_OFFSET").zip(plain("LINE_PROJECTION_OFFSET")),
        corner: None,
    }
    .grid(body, width, height)
}

fn per_degree(v: f64, unit: Option<&str>) -> Option<f64> {
    let unit = unit.unwrap_or("pix/deg").to_ascii_lowercase();
    (v > 0.0 && unit.contains("deg")).then_some(v)
}

pub(super) fn open(path: &Path, raw: &[u8], body: &Body, grid: Option<Grid>) -> Result<Raster> {
    let l = Label::parse(raw)?;
    const I: &str = "IMAGE";
    let size = |key: &str| {
        l.count(I, key)
            .with_context(|| format!("{key} of the image"))
    };
    let (width, height) = (size("LINE_SAMPLES")?, size("LINES")?);
    let bands = l.count(I, "BANDS").unwrap_or(1);
    let (file, start) = pointer(&l, path, I)?;
    let name = l.text(I, "SAMPLE_TYPE").context("SAMPLE_TYPE")?;
    let (kind, big_endian) = kind(&name, size("SAMPLE_BITS")?)?;
    let order = match l.text(I, "BAND_STORAGE_TYPE").as_deref() {
        None | Some("BAND_SEQUENTIAL" | "BAND SEQUENTIAL") => Order::Bands,
        Some("LINE_INTERLEAVED" | "LINE INTERLEAVED") => Order::Lines,
        Some("SAMPLE_INTERLEAVED" | "SAMPLE INTERLEAVED") => Order::Pixels,
        Some(o) => bail!("the order of bands {o:?}"),
    };
    if let Some(packed) = l.text(I, "ENCODING_TYPE") {
        bail!("an image packed as {packed:?} is not read");
    }
    let mut meaning = Meaning::new(kind, big_endian);
    let n = |key: &str| {
        l.get(I, key)
            .and_then(|v| number(with_unit(v).0, Some(kind)))
    };
    meaning.scale = n("SCALING_FACTOR").unwrap_or(1.0);
    meaning.offset = n("OFFSET").unwrap_or(0.0);
    meaning.unit = l.text(I, "UNIT");
    meaning.made = l
        .text("", "PRODUCT_CREATION_TIME")
        .and_then(|t| Some(t.split('T').next()?.to_owned()));
    let fillers = [
        "MISSING_CONSTANT",
        "MISSING",
        "NULL",
        "CORE_NULL",
        "INVALID_CONSTANT",
        "NOT_APPLICABLE_CONSTANT",
        "UNKNOWN_CONSTANT",
        "CORE_LOW_REPR_SATURATION",
        "CORE_LOW_INSTR_SATURATION",
        "CORE_HIGH_REPR_SATURATION",
        "CORE_HIGH_INSTR_SATURATION",
    ];
    meaning.none = fillers.iter().filter_map(|k| n(k)).collect();
    meaning.valid.0 = n("VALID_MINIMUM")
        .or_else(|| n("CORE_VALID_MINIMUM"))
        .unwrap_or(f64::NEG_INFINITY);
    meaning.valid.1 = n("VALID_MAXIMUM").unwrap_or(f64::INFINITY);
    let plain = Plain {
        path: file,
        start,
        prefix: l.count(I, "LINE_PREFIX_BYTES").unwrap_or(0) as u64,
        suffix: l.count(I, "LINE_SUFFIX_BYTES").unwrap_or(0) as u64,
        order,
    };
    let grid = match grid {
        Some(g) => g,
        None => map(&l, body, width, height)?,
    };
    Raster::plain(plain, (width, height, bands), grid, meaning)
}
