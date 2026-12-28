//! Shapefile: a ZIP with `.shp`, `.dbf`, `.prj` and `.cpg` of one or more
//! layers. ESRI, "Shapefile Technical Description", 1998, and dBASE III+.
//! The files are read side by side as streams: their size is time and not
//! memory, and has a limit for the whole archive.

use super::geometry::{BAD, Geo, Project, Way, build};
use super::zip::{self, Member, Reader};
use super::{Each, FormatError, Limits, record, to_utf8};
use serde_json::{Map, Value};
use std::io::{ErrorKind, Read};

/// Of one member, unpacked.
const MEMBER: u64 = 1 << 30;
/// Of all members that are read, as often as they are.
const TOTAL: u64 = 2 << 30;
/// Parts of one object: a hole is looked for in every outline.
const PARTS: usize = 5000;
/// Edges looked at to find the outlines of all holes of one object: a lake of
/// 200 000 vertices with 5000 islands is less.
const EDGES: usize = 1 << 30;

fn syntax(at: u64) -> FormatError {
    FormatError::Syntax {
        format: "Shapefile",
        at,
    }
}

/// Names of the layers, without the folder.
pub fn layers(data: &[u8]) -> Result<Vec<String>, FormatError> {
    let all = zip::members(data)?;
    let names = all.iter().filter_map(|m| m.stem(".shp"));
    Ok(names.map(|s| base(s).to_owned()).collect())
}

fn base(stem: &str) -> &str {
    stem.rsplit(['/', '\\']).next().unwrap_or(stem)
}

/// All layers, or the one with this name.
pub fn records(
    data: &[u8],
    layer: Option<&str>,
    limits: &Limits,
    each: Each,
) -> Result<(), FormatError> {
    if !zip::is_zip(data) {
        return Err(syntax(0));
    }
    let all = zip::members(data)?;
    let mut found = false;
    let mut spent = Spent { bytes: 0, rows: 0 };
    for m in &all {
        limits.check()?;
        let Some(stem) = m.stem(".shp") else { continue };
        if layer.is_some_and(|l| l != base(stem)) {
            continue;
        }
        found = true;
        let other = |ending: &str| {
            all.iter()
                .find(|m| m.stem(ending).is_some_and(|s| s.eq_ignore_ascii_case(stem)))
        };
        if !read_layer(m, other, limits, &mut spent, each)? {
            return Ok(());
        }
    }
    match (found, layer) {
        (true, _) => Ok(()),
        (false, Some(_)) => Err(FormatError::NoRecords),
        (false, None) => Err(syntax(0)),
    }
}

/// By all layers together.
struct Spent {
    bytes: u64,
    /// Also the deleted ones, which the caller does not see.
    rows: u64,
}

impl Spent {
    fn open<'d>(&mut self, m: &Member<'d>, max: u64) -> Result<Reader<'d>, FormatError> {
        let r = m.open(max)?;
        self.bytes += m.size();
        if self.bytes > TOTAL {
            return Err(FormatError::TooLarge);
        }
        Ok(r)
    }
}

/// `false`: the caller has enough.
fn read_layer<'m, 'd: 'm>(
    shp: &Member<'d>,
    other: impl Fn(&str) -> Option<&'m Member<'d>>,
    limits: &Limits,
    spent: &mut Spent,
    each: Each,
) -> Result<bool, FormatError> {
    // Small: 10 000 of them are less than one large member.
    let text = |ending: &str| -> Result<Option<String>, FormatError> {
        let m = other(ending).map(|m| m.whole(64 << 10)).transpose()?;
        Ok(m.map(|b| String::from_utf8_lossy(&b).trim().to_owned()))
    };
    let project = match text(".prj")? {
        Some(p) => projection(&p).ok_or(FormatError::Crs)?,
        None => Project::Degrees,
    };
    let mut table = match other(".dbf") {
        Some(m) => Some(Table::open(
            spent.open(m, MEMBER)?,
            text(".cpg")?.as_deref(),
        )?),
        None => None,
    };
    let mut shapes = spent.open(shp, MEMBER)?;
    let mut head = [0; 100];
    shapes.read_exact(&mut head).map_err(|_| syntax(0))?;
    if head[..4] != 9994u32.to_be_bytes() {
        return Err(syntax(0));
    }
    // Z and M double the numbers of a vertex.
    let most = 60 + PARTS * 4 + limits.vertices.saturating_mul(32);
    let mut body = Vec::new();
    let mut n = 0;
    loop {
        n += 1;
        let mut head = [0; 8];
        if !fill(&mut shapes, &mut head).map_err(|_| syntax(n))? {
            return Ok(true);
        }
        limits.check()?;
        spent.rows += 1;
        if spent.rows > limits.records {
            return Err(FormatError::TooManyRecords);
        }
        let words = u32::from_be_bytes([head[4], head[5], head[6], head[7]]);
        let len = u64::from(words) * 2;
        let large = len > most as u64;
        body.clear();
        let mut part = (&mut shapes).take(len);
        let got = if large {
            std::io::copy(&mut part, &mut std::io::sink())
        } else {
            part.read_to_end(&mut body).map(|n| n as u64)
        };
        if got.map_err(|_| syntax(n))? != len {
            return Err(syntax(n));
        }
        let row = match &mut table {
            Some(t) => t.next()?,
            None => None,
        };
        let geometry = if large {
            Geo::Bad("too_many_vertices")
        } else {
            shape(&body, project, limits)
        };
        let deleted = matches!(row, Some(Row::Deleted));
        if deleted {
            continue;
        }
        let far = matches!(geometry, Geo::Bad("outside"));
        let values = match (row, &table) {
            (Some(Row::Bytes(b)), Some(t)) if !far => t.values(&b),
            _ => Map::new(),
        };
        if !each(Value::Object(values), geometry)? {
            return Ok(false);
        }
    }
}

/// `false`: nothing more, exactly at the beginning.
fn fill(r: &mut impl Read, buf: &mut [u8]) -> std::io::Result<bool> {
    let mut have = 0;
    while have < buf.len() {
        match r.read(&mut buf[have..]) {
            Ok(0) if have == 0 => return Ok(false),
            Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
            Ok(n) => have += n,
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(true)
}

/// Only WGS 84 and what is the same within a metre. Other datums, as Pulkovo
/// 1942, are a hundred metres away: to show them would be wrong.
fn projection(wkt: &str) -> Option<Project> {
    let t: String = wkt
        .to_uppercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect();
    let same = ["WGS1984", "WGS84", "ETRS", "ITRF", "GRS1980", "CGCS2000"]
        .iter()
        .any(|d| t.contains(d));
    let mercator = ["AUXILIARYSPHERE", "PSEUDOMERCATOR", "EPSG3857"]
        .iter()
        .any(|d| t.contains(d));
    if t.starts_with("GEOGCS") || t.starts_with("GEOGCRS") || t.starts_with("GEODCRS") {
        same.then_some(Project::Degrees)
    } else {
        mercator.then_some(Project::Mercator)
    }
}

fn int(d: &[u8], at: usize) -> Option<usize> {
    let b = d.get(at..at + 4)?.try_into().ok()?;
    usize::try_from(i32::from_le_bytes(b)).ok()
}

fn pair(d: &[u8], at: usize) -> Option<[f64; 2]> {
    let one = |at: usize| Some(f64::from_le_bytes(d.get(at..at + 8)?.try_into().ok()?));
    Some([one(at)?, one(at + 8)?])
}

fn shape(d: &[u8], project: Project, limits: &Limits) -> Geo {
    let parts = || -> Option<Result<Vec<Way>, &'static str>> {
        let kind = int(d, 0)?;
        // 10 and 20 more: Z and M follow the same body.
        Some(Ok(match kind {
            0 => Vec::new(),
            1 | 11 | 21 => vec![Way::Point(pair(d, 4)?)],
            8 | 18 | 28 => {
                let n = int(d, 36)?;
                if n > limits.vertices {
                    return Some(Err("too_many_vertices"));
                }
                let all = (0..n).map(|i| pair(d, 40 + i * 16).map(Way::Point));
                all.collect::<Option<_>>()?
            }
            3 | 13 | 23 | 5 | 15 | 25 => {
                let (parts, points) = (int(d, 36)?, int(d, 40)?);
                if parts > PARTS || points > limits.vertices {
                    return Some(Err("too_many_vertices"));
                }
                let body = 44 + parts * 4;
                let mut lines = Vec::with_capacity(parts);
                for p in 0..parts {
                    let start = int(d, 44 + p * 4)?;
                    let end = if p + 1 < parts {
                        int(d, 48 + p * 4)?
                    } else {
                        points
                    };
                    if start > end || end > points {
                        return None;
                    }
                    let line = (start..end).map(|i| pair(d, body + i * 16));
                    lines.push(line.collect::<Option<Vec<_>>>()?);
                }
                lines.retain(|l| !l.is_empty());
                if kind % 10 == 5 {
                    match polygons(lines, EDGES, limits) {
                        Some(p) => p.into_iter().map(Way::Polygon).collect(),
                        None => return Some(Err("too_many_vertices")),
                    }
                } else {
                    lines.into_iter().map(Way::Line).collect()
                }
            }
            _ => return None,
        }))
    };
    // The box stands before the points: most of a world file is not needed.
    if let Some(area) = limits.area
        && int(d, 0).is_some_and(|k| !matches!(k % 10, 0 | 1))
        && let Some((sw, ne)) = pair(d, 4).zip(pair(d, 20))
        && let Some(b) = project.bounds([sw[0], sw[1], ne[0], ne[1]])
        && !crate::quality::touches(&b, &area)
    {
        return Geo::Bad("outside");
    }
    match parts() {
        None => Geo::Bad(BAD),
        Some(Err(why)) => Geo::Bad(why),
        Some(Ok(p)) if p.is_empty() => Geo::None,
        Some(Ok(p)) => build(p, project).map(Some).into(),
    }
}

/// Twice the area; clockwise is negative.
fn area(l: &[[f64; 2]]) -> f64 {
    let [ox, oy] = l[0];
    l.windows(2)
        .map(|w| (w[0][0] - ox) * (w[1][1] - oy) - (w[1][0] - ox) * (w[0][1] - oy))
        .sum()
}

fn inside([x, y]: [f64; 2], ring: &[[f64; 2]]) -> bool {
    let mut odd = false;
    for w in ring.windows(2) {
        let ([ax, ay], [bx, by]) = (w[0], w[1]);
        if (ay > y) != (by > y) && x < (bx - ax) * (y - ay) / (by - ay) + ax {
            odd = !odd;
        }
    }
    odd
}

/// Outlines run clockwise, holes the other way; a hole without an outline
/// around it is one that was drawn in the wrong direction. `None`: more than
/// `edges` would have to be looked at, or the time is over.
pub(super) fn polygons(
    rings: Vec<Vec<[f64; 2]>>,
    mut edges: usize,
    limits: &Limits,
) -> Option<Vec<Vec<Vec<[f64; 2]>>>> {
    struct Outline {
        size: f64,
        bounds: [f64; 4],
        rings: Vec<Vec<[f64; 2]>>,
    }
    let bounds = |l: &[[f64; 2]]| {
        l.iter().fold(
            [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
            |[w, s, e, n], [x, y]| [w.min(*x), s.min(*y), e.max(*x), n.max(*y)],
        )
    };
    let outline = |size: f64, r: Vec<[f64; 2]>| Outline {
        size: size.abs(),
        bounds: bounds(&r),
        rings: vec![r],
    };
    let (mut outer, mut holes) = (Vec::new(), Vec::new());
    for r in rings {
        match area(&r) {
            a if a > 0.0 => holes.push((a, r)),
            a => outer.push(outline(a, r)),
        }
    }
    let mut lost = Vec::new();
    for (a, r) in holes {
        let [x, y] = r[0];
        let mut best: Option<usize> = None;
        limits.check().ok()?;
        for (i, o) in outer.iter().enumerate() {
            let [w, s, e, n] = o.bounds;
            let near = (w..=e).contains(&x) && (s..=n).contains(&y) && o.size >= a;
            if near && best.is_none_or(|b: usize| o.size < outer[b].size) {
                for p in r.iter().take(8) {
                    edges = edges.checked_sub(o.rings[0].len())?;
                    if inside(*p, &o.rings[0]) {
                        best = Some(i);
                        break;
                    }
                }
            }
        }
        match best {
            Some(i) => outer[i].rings.push(r),
            None => lost.push(outline(a, r)),
        }
    }
    outer.extend(lost);
    Some(outer.into_iter().map(|o| o.rings).collect())
}

struct Column {
    name: String,
    kind: u8,
    from: usize,
    len: usize,
}

#[derive(Clone, Copy)]
enum Letters {
    Utf8,
    Dos,
    /// Found out by what is there.
    Unknown,
}

struct Table<'d> {
    data: Reader<'d>,
    columns: Vec<Column>,
    size: usize,
    left: u32,
    letters: Letters,
}

enum Row {
    Deleted,
    Bytes(Vec<u8>),
}

impl<'d> Table<'d> {
    fn open(mut data: Reader<'d>, cpg: Option<&str>) -> Result<Self, FormatError> {
        let bad = || syntax(0);
        let mut head = [0; 32];
        data.read_exact(&mut head).map_err(|_| bad())?;
        let left = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
        let start = usize::from(u16::from_le_bytes([head[8], head[9]]));
        let size = usize::from(u16::from_le_bytes([head[10], head[11]]));
        let mut fields = vec![0; start.checked_sub(32).ok_or_else(bad)?];
        data.read_exact(&mut fields).map_err(|_| bad())?;
        let letters = match cpg.map(|c| c.trim().to_uppercase()) {
            Some(c) if c.contains("UTF") || c == "65001" => Letters::Utf8,
            Some(c) if c.ends_with("866") => Letters::Dos,
            None if matches!(head[29], 0x26 | 0x65) => Letters::Dos,
            _ => Letters::Unknown,
        };
        let (mut columns, mut from) = (Vec::new(), 1);
        for f in fields
            .as_chunks::<32>()
            .0
            .iter()
            .take_while(|f| f[0] != 0x0d)
        {
            let end = f[..11].iter().position(|b| *b == 0).unwrap_or(11);
            let len = usize::from(f[16]);
            columns.push(Column {
                name: letters.read(&f[..end]),
                kind: f[11],
                from,
                len,
            });
            from += len;
        }
        if from > size {
            return Err(bad());
        }
        Ok(Self {
            data,
            columns,
            size,
            left,
            letters,
        })
    }

    fn next(&mut self) -> Result<Option<Row>, FormatError> {
        if self.left == 0 {
            return Ok(None);
        }
        self.left -= 1;
        let mut row = vec![0; self.size];
        self.data.read_exact(&mut row).map_err(|_| syntax(0))?;
        Ok(Some(match row[0] {
            b'*' => Row::Deleted,
            _ => Row::Bytes(row),
        }))
    }

    fn values(&self, row: &[u8]) -> Map<String, Value> {
        let mut out = Map::new();
        for c in &self.columns {
            let raw = &row[c.from..c.from + c.len];
            let text = self.letters.read(raw);
            let text = text.trim_matches(|c: char| c.is_whitespace() || c == '\0');
            if text.is_empty() {
                continue;
            }
            let value = match c.kind {
                b'N' | b'F' => record::parse_number(text)
                    .and_then(serde_json::Number::from_f64)
                    .map(Value::Number),
                b'L' => match text {
                    "T" | "t" | "Y" | "y" => Some(true.into()),
                    "F" | "f" | "N" | "n" => Some(false.into()),
                    _ => None,
                },
                b'D' if text.len() == 8 && text.is_ascii() => {
                    Some(format!("{}-{}-{}", &text[..4], &text[4..6], &text[6..]).into())
                }
                // Memo files and pictures are not read.
                b'M' | b'B' | b'G' | b'P' => None,
                _ => Some(text.into()),
            };
            if let Some(v) = value {
                out.insert(c.name.clone(), whole(v));
            }
        }
        out
    }
}

/// `12` and not `12.0`: a table does not tell them apart.
pub fn whole(v: Value) -> Value {
    match v.as_f64() {
        Some(n) if n.fract() == 0.0 && n.abs() < 9e15 => Value::from(n as i64),
        _ => v,
    }
}

impl Letters {
    fn read(self, b: &[u8]) -> String {
        match self {
            // A name is cut at a number of bytes, maybe inside a letter.
            Self::Utf8 => match std::str::from_utf8(b) {
                Err(e) if e.error_len().is_none() => {
                    String::from_utf8_lossy(&b[..e.valid_up_to()]).into_owned()
                }
                _ => String::from_utf8_lossy(b).into_owned(),
            },
            Self::Dos => b.iter().map(|b| cp866(*b)).collect(),
            Self::Unknown => to_utf8(b).into_owned(),
        }
    }
}

fn cp866(b: u8) -> char {
    let from = |base: u32, first: u8| char::from_u32(base + u32::from(b - first));
    match b {
        0..0x80 => Some(b.into()),
        0x80..=0xaf => from(0x410, 0x80),
        0xe0..=0xef => from(0x440, 0xe0),
        0xf0 => Some('Ё'),
        0xf1 => Some('ё'),
        0xfc => Some('№'),
        _ => None,
    }
    .unwrap_or('\u{fffd}')
}
