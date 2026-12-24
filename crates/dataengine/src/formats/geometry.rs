//! Geometry in the notations sources use. The reasons are those of
//! [`super::Read::dropped`].

use super::record::{local, parse_number, text};
use crate::model::Shape;
use serde_json::{Map, Value};

type Point = [f64; 2];
type Line = Vec<Point>;
pub type Result<T> = std::result::Result<T, &'static str>;

pub const BAD: &str = "bad_geometry";

/// How the numbers of a file become degrees.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Project {
    Degrees,
    /// EPSG:3857.
    Mercator,
}

impl Project {
    pub fn point(self, [x, y]: Point) -> Result<Point> {
        const RADIUS: f64 = 6_378_137.0;
        match self {
            Self::Degrees => position(x, y),
            Self::Mercator => position(
                (x / RADIUS).to_degrees(),
                (y / RADIUS).sinh().atan().to_degrees(),
            )
            // The edge of the world may be missed by a hair.
            .or_else(|e| match x.abs() / RADIUS < std::f64::consts::PI + 1e-6 {
                true if y.is_finite() => {
                    Ok([180f64.copysign(x), (y / RADIUS).sinh().atan().to_degrees()])
                }
                _ => Err(e),
            }),
        }
    }

    /// West, south, east, north; `None` if they are not on the world.
    pub fn bounds(self, [w, s, e, n]: [f64; 4]) -> Option<[f64; 4]> {
        let (a, b) = (self.point([w, s]).ok()?, self.point([e, n]).ok()?);
        Some([a[0], a[1], b[0], b[1]])
    }
}

/// A part of a geometry in the numbers of the file.
pub enum Way {
    Point(Point),
    Line(Line),
    Polygon(Vec<Line>),
}

pub fn build(parts: Vec<Way>, project: Project) -> Result<Shape> {
    let all = |l: Line| {
        l.into_iter()
            .map(|p| project.point(p))
            .collect::<Result<Line>>()
    };
    let parts = parts.into_iter().map(|p| match p {
        Way::Point(p) => project.point(p).map(Shape::Point),
        Way::Line(l) => line(all(l)?).map(Shape::LineString),
        Way::Polygon(r) => {
            let rings = r.into_iter().filter(|r| !r.is_empty()).map(all);
            polygon(rings.collect::<Result<_>>()?).map(Shape::Polygon)
        }
    });
    join(parts.collect::<Result<_>>()?)
}

/// The geometry a format has outside the mapping.
pub enum Geo {
    None,
    Shape(Shape),
    Bad(&'static str),
}

impl From<Result<Option<Shape>>> for Geo {
    fn from(r: Result<Option<Shape>>) -> Self {
        match r {
            Ok(Some(s)) => Self::Shape(s),
            Ok(None) => Self::None,
            Err(reason) => Self::Bad(reason),
        }
    }
}

pub fn position(lon: f64, lat: f64) -> Result<Point> {
    // NaN is in no range.
    let ok = (-180.0..=180.0).contains(&lon) && (-90.0..=90.0).contains(&lat);
    ok.then_some([lon, lat]).ok_or("bad_coordinates")
}

pub fn each(s: &Shape, f: &mut dyn FnMut(Point)) {
    match s {
        Shape::Point(p) => f(*p),
        Shape::LineString(l) => l.iter().for_each(|p| f(*p)),
        Shape::MultiLineString(l) | Shape::Polygon(l) => l.iter().flatten().for_each(|p| f(*p)),
        Shape::MultiPolygon(m) => m.iter().flatten().flatten().for_each(|p| f(*p)),
    }
}

pub fn vertices(s: &Shape) -> usize {
    match s {
        Shape::Point(_) => 1,
        Shape::LineString(l) => l.len(),
        Shape::MultiLineString(l) | Shape::Polygon(l) => l.iter().map(Vec::len).sum(),
        Shape::MultiPolygon(m) => m.iter().flatten().map(Vec::len).sum(),
    }
}

fn line(l: Line) -> Result<Line> {
    if l.len() < 2 { Err(BAD) } else { Ok(l) }
}

/// Closes the ring if the source forgot to.
fn ring(mut l: Line) -> Result<Line> {
    if l.first() != l.last() {
        l.push(l[0]);
    }
    if l.len() < 4 { Err(BAD) } else { Ok(l) }
}

fn polygon(rings: Vec<Line>) -> Result<Vec<Line>> {
    if rings.is_empty() {
        return Err(BAD);
    }
    rings.into_iter().map(ring).collect()
}

/// Parts of a collection as one shape, if they are of one kind.
fn join(parts: Vec<Shape>) -> Result<Shape> {
    let (mut points, mut lines, mut areas) = (Vec::new(), Vec::new(), Vec::new());
    for p in parts {
        match p {
            Shape::Point(p) => points.push(p),
            Shape::LineString(l) => lines.push(l),
            Shape::MultiLineString(l) => lines.extend(l),
            Shape::Polygon(p) => areas.push(p),
            Shape::MultiPolygon(m) => areas.extend(m),
        }
    }
    match (points.len(), lines.len(), areas.len()) {
        (0, 0, 0) => Err(BAD),
        (1, 0, 0) => Ok(Shape::Point(points[0])),
        (_, 0, 0) => Err("multipoint"),
        (0, 1, 0) => Ok(Shape::LineString(lines.remove(0))),
        (0, _, 0) => Ok(Shape::MultiLineString(lines)),
        (0, 0, 1) => Ok(Shape::Polygon(areas.remove(0))),
        (0, 0, _) => Ok(Shape::MultiPolygon(areas)),
        _ => Err("geometry_collection"),
    }
}

/// A value of a record: a GeoJSON object, or a text with GeoJSON, WKT, WKB in
/// hexadecimal, or GeoRSS (`name` is then the name of the element).
pub fn from_value(v: &Value, name: &str, max: usize) -> Result<Option<Shape>> {
    match v {
        Value::Null => return Ok(None),
        Value::Object(o) if o.contains_key("coordinates") || o.contains_key("geometries") => {
            return geojson(v, max);
        }
        Value::Object(o) if o.contains_key("type") => return geojson(v, max),
        _ => {}
    }
    let Some(t) = text(v) else {
        return if v.is_object() || v.is_array() {
            Err(BAD)
        } else {
            Ok(None)
        };
    };
    let numbers = t.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '+' | '.'));
    if numbers && matches!(name, "point" | "line" | "polygon" | "pos" | "posList") {
        let l = pairs(&t, 2, true, max)?;
        return match name {
            "point" | "pos" => match l[..] {
                [p] => Ok(Shape::Point(p)),
                _ => Err(BAD),
            },
            "polygon" => polygon(vec![l]).map(Shape::Polygon),
            _ => line(l).map(Shape::LineString),
        }
        .map(Some);
    }
    if t.starts_with('{') {
        let v: Value = serde_json::from_str(&t).map_err(|_| BAD)?;
        return geojson(&v, max);
    }
    if t.len() >= 42 && t.len() % 2 == 0 && t.bytes().all(|b| b.is_ascii_hexdigit()) {
        let bytes: Vec<u8> = (0..t.len())
            .step_by(2)
            .filter_map(|i| u8::from_str_radix(&t[i..i + 2], 16).ok())
            .collect();
        return wkb(&bytes).map(Some);
    }
    wkt(&t, max).map(Some)
}

pub fn wkb(data: &[u8]) -> Result<Shape> {
    use geocore::{Coord, Geometry as G};
    let line = |l: Vec<Coord>| {
        l.iter()
            .map(|c| [c.lon_deg(), c.lat_deg()])
            .collect::<Line>()
    };
    let shapes = match geosource::wkb::parse(data).ok_or(BAD)? {
        G::Points(p) => line(p).into_iter().map(Shape::Point).collect(),
        G::Lines(l) => l
            .into_iter()
            .map(|l| self::line(line(l)).map(Shape::LineString))
            .collect::<Result<Vec<_>>>()?,
        G::Polygons(p) => p
            .into_iter()
            .map(|p| {
                let rings = std::iter::once(p.outer).chain(p.holes).map(line).collect();
                polygon(rings).map(Shape::Polygon)
            })
            .collect::<Result<Vec<_>>>()?,
    };
    join(shapes)
}

pub fn geojson(v: &Value, max: usize) -> Result<Option<Shape>> {
    let Some(o) = v.as_object() else {
        return if v.is_null() { Ok(None) } else { Err(BAD) };
    };
    if o.is_empty() {
        return Ok(None);
    }
    let c = o.get("coordinates").unwrap_or(&Value::Null);
    let mut left = max;
    let shape = match o.get("type").and_then(Value::as_str) {
        Some("Point") => {
            if c.as_array().is_some_and(Vec::is_empty) {
                return Ok(None); // how some write an empty point
            }
            Shape::Point(json_point(c)?)
        }
        Some("MultiPoint") => {
            let l = json_line(c, &mut left)?;
            return join(l.into_iter().map(Shape::Point).collect()).map(Some);
        }
        Some("LineString") => Shape::LineString(line(json_line(c, &mut left)?)?),
        Some("MultiLineString") => {
            let parts = json_lines(c, &mut left)?.into_iter().map(line);
            let parts = parts.collect::<Result<Vec<_>>>()?;
            return join(parts.into_iter().map(Shape::LineString).collect()).map(Some);
        }
        Some("Polygon") => Shape::Polygon(polygon(json_lines(c, &mut left)?)?),
        Some("MultiPolygon") => {
            let parts = c.as_array().ok_or(BAD)?.iter();
            let parts = parts.map(|p| polygon(json_lines(p, &mut left)?));
            let parts = parts.collect::<Result<Vec<_>>>()?;
            return join(parts.into_iter().map(Shape::Polygon).collect()).map(Some);
        }
        Some("GeometryCollection") => return Err("geometry_collection"),
        _ => return Err(BAD),
    };
    Ok(Some(shape))
}

fn json_point(v: &Value) -> Result<Point> {
    let a = v.as_array().filter(|a| a.len() >= 2).ok_or(BAD)?;
    let at = a[0].as_f64().zip(a[1].as_f64()).ok_or("bad_coordinates")?;
    position(at.0, at.1)
}

fn json_line(v: &Value, left: &mut usize) -> Result<Line> {
    let a = v.as_array().filter(|a| !a.is_empty()).ok_or(BAD)?;
    *left = left.checked_sub(a.len()).ok_or("too_many_vertices")?;
    a.iter().map(json_point).collect()
}

fn json_lines(v: &Value, left: &mut usize) -> Result<Vec<Line>> {
    let a = v.as_array().filter(|a| !a.is_empty()).ok_or(BAD)?;
    a.iter().map(|l| json_line(l, left)).collect()
}

/// Positions of `dim` numbers separated by spaces or commas.
fn pairs(s: &str, dim: usize, lat_first: bool, max: usize) -> Result<Line> {
    let mut numbers = s
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|t| !t.is_empty())
        .map(|t| t.parse::<f64>().map_err(|_| "bad_coordinates"));
    let mut out = Vec::new();
    while let Some(a) = numbers.next() {
        let (a, b) = (a?, numbers.next().ok_or(BAD)??);
        for _ in 2..dim {
            numbers.next().ok_or(BAD)??;
        }
        if out.len() >= max {
            return Err("too_many_vertices");
        }
        let (lon, lat) = if lat_first { (b, a) } else { (a, b) };
        out.push(position(lon, lat)?);
    }
    if out.is_empty() { Err(BAD) } else { Ok(out) }
}

/// Well-Known Text, also with `SRID=4326;` before it.
pub fn wkt(s: &str, max: usize) -> Result<Shape> {
    let s = s.trim();
    let s = match s.split_once(';') {
        Some((srid, rest)) if srid.trim().eq_ignore_ascii_case("SRID=4326") => rest,
        Some(_) => return Err("bad_crs"),
        None => s,
    };
    let open = s.find('(').ok_or(BAD)?;
    let (head, body) = s.split_at(open);
    let mut words = head.split_whitespace();
    let kind = words.next().unwrap_or("").to_ascii_uppercase();
    let dim = match words.next().map(str::to_ascii_uppercase).as_deref() {
        None => None,
        Some("Z" | "M") => Some(3),
        Some("ZM") => Some(4),
        _ => return Err(BAD),
    };
    let mut p = Wkt {
        rest: body,
        dim,
        left: max,
    };
    let shape = match kind.as_str() {
        "POINT" => match p.line()?[..] {
            [at] => Shape::Point(at),
            _ => return Err(BAD),
        },
        "LINESTRING" => Shape::LineString(line(p.line()?)?),
        "POLYGON" => Shape::Polygon(polygon(p.list(Wkt::line)?)?),
        "MULTIPOINT" => {
            let inner = p.rest.trim_start().strip_prefix('(').unwrap_or("");
            let l = if inner.trim_start().starts_with('(') {
                p.list(Wkt::line)?.concat()
            } else {
                p.line()?
            };
            join(l.into_iter().map(Shape::Point).collect())?
        }
        "MULTILINESTRING" => {
            let l = p.list(Wkt::line)?.into_iter().map(line);
            let l = l.collect::<Result<Vec<_>>>()?;
            join(l.into_iter().map(Shape::LineString).collect())?
        }
        "MULTIPOLYGON" => {
            let l = p.list(|p| p.list(Wkt::line))?.into_iter().map(polygon);
            let l = l.collect::<Result<Vec<_>>>()?;
            join(l.into_iter().map(Shape::Polygon).collect())?
        }
        "GEOMETRYCOLLECTION" => return Err("geometry_collection"),
        _ => return Err(BAD),
    };
    if p.rest.trim().is_empty() {
        Ok(shape)
    } else {
        Err(BAD)
    }
}

struct Wkt<'a> {
    rest: &'a str,
    /// Numbers of a position; the first position tells if the head does not.
    dim: Option<usize>,
    left: usize,
}

impl Wkt<'_> {
    fn list<T>(&mut self, mut item: impl FnMut(&mut Self) -> Result<T>) -> Result<Vec<T>> {
        self.rest = self.rest.trim_start().strip_prefix('(').ok_or(BAD)?;
        let mut out = Vec::new();
        loop {
            out.push(item(self)?);
            self.rest = self.rest.trim_start();
            if let Some(r) = self.rest.strip_prefix(',') {
                self.rest = r;
            } else {
                self.rest = self.rest.strip_prefix(')').ok_or(BAD)?;
                return Ok(out);
            }
        }
    }

    fn line(&mut self) -> Result<Line> {
        let inner = self.rest.trim_start().strip_prefix('(').ok_or(BAD)?;
        let (body, rest) = inner.split_once(')').ok_or(BAD)?;
        self.rest = rest;
        let mut out = Vec::new();
        for p in body.split(',') {
            let mut n = 0;
            let mut at = [0.0; 2];
            for t in p.split_whitespace() {
                let v = t.parse::<f64>().map_err(|_| "bad_coordinates")?;
                if n < 2 {
                    at[n] = v;
                }
                n += 1;
            }
            if *self.dim.get_or_insert(n) != n || !(2..=4).contains(&n) {
                return Err(BAD);
            }
            self.left = self.left.checked_sub(1).ok_or("too_many_vertices")?;
            out.push(position(at[0], at[1])?);
        }
        Ok(out)
    }
}

/// The children of an element with this local name, one or many.
pub fn children<'v>(o: &'v Map<String, Value>, name: &str) -> impl Iterator<Item = &'v Value> {
    o.iter()
        .filter(move |(k, _)| !k.starts_with('@') && local(k) == name)
        .flat_map(|(_, v)| match v {
            Value::Array(l) => l.as_slice(),
            v => std::slice::from_ref(v),
        })
}

fn child<'v>(o: &'v Map<String, Value>, name: &str) -> Option<&'v Value> {
    children(o, name).next()
}

/// The first geometry inside a KML `Placemark`.
pub fn kml(o: &Map<String, Value>, max: usize) -> Result<Option<Shape>> {
    let mut left = max;
    let parts = kml_parts(o, &mut left)?;
    if parts.is_empty() {
        return Ok(None);
    }
    join(parts).map(Some)
}

fn kml_parts(o: &Map<String, Value>, left: &mut usize) -> Result<Vec<Shape>> {
    let mut out = Vec::new();
    for kind in ["Point", "LineString", "LinearRing", "Polygon"] {
        for g in children(o, kind) {
            let g = g.as_object().ok_or(BAD)?;
            out.push(match kind {
                "Point" => match kml_line(g, left)?[..] {
                    [p] => Shape::Point(p),
                    _ => return Err(BAD),
                },
                "Polygon" => {
                    let mut rings = Vec::new();
                    for side in ["outerBoundaryIs", "innerBoundaryIs"] {
                        for b in children(g, side) {
                            for r in children(b.as_object().ok_or(BAD)?, "LinearRing") {
                                rings.push(kml_line(r.as_object().ok_or(BAD)?, left)?);
                            }
                        }
                    }
                    Shape::Polygon(polygon(rings)?)
                }
                _ => Shape::LineString(line(kml_line(g, left)?)?),
            });
        }
    }
    for m in children(o, "MultiGeometry") {
        if let Some(m) = m.as_object() {
            out.extend(kml_parts(m, left)?);
        }
    }
    Ok(out)
}

fn o_of<'v>(o: &'v Map<String, Value>, name: &str) -> &'v Map<String, Value> {
    static EMPTY: std::sync::LazyLock<Map<String, Value>> = std::sync::LazyLock::new(Map::new);
    child(o, name).and_then(Value::as_object).unwrap_or(&EMPTY)
}

/// `lon,lat[,height] lon,lat…`
fn kml_line(o: &Map<String, Value>, left: &mut usize) -> Result<Line> {
    let t = child(o, "coordinates").and_then(text).ok_or(BAD)?;
    let mut out = Vec::new();
    for p in t.split_whitespace() {
        let mut n = p.split(',').map(str::parse::<f64>);
        let (Some(Ok(lon)), Some(Ok(lat))) = (n.next(), n.next()) else {
            return Err("bad_coordinates");
        };
        *left = left.checked_sub(1).ok_or("too_many_vertices")?;
        out.push(position(lon, lat)?);
    }
    if out.is_empty() { Err(BAD) } else { Ok(out) }
}

/// Order of the axes for a name of a reference system; `gml3` for the way of
/// GML 3 to write positions.
fn latitude_first(srs: &str, gml3: bool) -> Result<bool> {
    if srs.contains("CRS84") || srs.contains("CRS:84") {
        return Ok(false);
    }
    let code = srs.rsplit([':', '#', '/']).next().unwrap_or("");
    if code != "4326" {
        return Err("bad_crs");
    }
    // A URN or an address of the register means the axes of EPSG itself, and
    // `epsg.xml#4326` longitude first. The short `EPSG:4326` depends on the
    // version: longitude first in WFS 1.0, latitude (MapServer) in 1.1.
    let full = srs.starts_with("urn:") || srs.contains("/def/crs/");
    Ok(full || (gml3 && srs.eq_ignore_ascii_case("EPSG:4326")))
}

/// What parts of a GML geometry inherit.
#[derive(Clone, Copy)]
struct Gml<'v> {
    srs: Option<&'v str>,
    dim: usize,
}

const GML: [&str; 14] = [
    "Point",
    "LineString",
    "Curve",
    "CompositeCurve",
    "Polygon",
    "Surface",
    "Rectangle",
    "MultiPoint",
    "MultiLineString",
    "MultiCurve",
    "MultiPolygon",
    "MultiSurface",
    "MultiGeometry",
    "PolyhedralSurface",
];

/// The first GML geometry among the properties of a feature. `srs` is the
/// reference system named outside the feature.
pub fn gml(feature: &Map<String, Value>, srs: Option<&str>, max: usize) -> Result<Option<Shape>> {
    let bounds = o_of(o_of(feature, "boundedBy"), "Envelope");
    let ctx = Gml {
        srs: attribute(bounds, "srsName").or(srs),
        dim: 2,
    };
    for (name, property) in feature {
        if name.starts_with('@') || local(name) == "boundedBy" {
            continue;
        }
        let Some(p) = property.as_object() else {
            continue;
        };
        for kind in GML {
            if let Some(g) = child(p, kind) {
                let mut left = max;
                let mut out = Vec::new();
                gml_parts(kind, g, ctx, &mut left, &mut out)?;
                return join(out).map(Some);
            }
        }
    }
    Ok(None)
}

fn attribute<'v>(o: &'v Map<String, Value>, name: &str) -> Option<&'v str> {
    o.iter()
        .find(|(k, _)| k.strip_prefix('@') == Some(name))
        .and_then(|(_, v)| v.as_str())
}

fn gml_parts(
    kind: &str,
    g: &Value,
    ctx: Gml,
    left: &mut usize,
    out: &mut Vec<Shape>,
) -> Result<()> {
    let o = g.as_object().ok_or(BAD)?;
    let ctx = inherit(o, ctx);
    match kind {
        "Point" => match gml_line(o, ctx, left)?[..] {
            [p] => out.push(Shape::Point(p)),
            _ => return Err(BAD),
        },
        "LineString" => out.push(Shape::LineString(line(gml_line(o, ctx, left)?)?)),
        "Curve" | "CompositeCurve" => out.push(Shape::LineString(line(curve(o, ctx, left)?)?)),
        "Polygon" | "Rectangle" => out.push(Shape::Polygon(gml_polygon(o, ctx, left)?)),
        "Surface" => {
            for p in children(o_of(o, "patches"), "PolygonPatch") {
                let p = p.as_object().ok_or(BAD)?;
                out.push(Shape::Polygon(gml_polygon(p, ctx, left)?));
            }
        }
        _ if kind.starts_with("Multi") => {
            for (name, m) in o.iter().filter(|(k, _)| !k.starts_with('@')) {
                if !(local(name).ends_with("Member") || local(name).ends_with("Members")) {
                    continue;
                }
                let members = match m {
                    Value::Array(l) => l.as_slice(),
                    v => std::slice::from_ref(v),
                };
                for m in members.iter().filter_map(Value::as_object) {
                    for kind in GML {
                        for g in children(m, kind) {
                            gml_parts(kind, g, ctx, left, out)?;
                        }
                    }
                }
            }
        }
        _ => return Err(BAD),
    }
    Ok(())
}

fn inherit<'v>(o: &'v Map<String, Value>, ctx: Gml<'v>) -> Gml<'v> {
    let dim = attribute(o, "srsDimension").or_else(|| attribute(o, "dimension"));
    Gml {
        srs: attribute(o, "srsName").or(ctx.srs),
        dim: dim
            .and_then(|d| d.parse().ok())
            .filter(|d| (2..=4).contains(d))
            .unwrap_or(ctx.dim),
    }
}

/// Segments of straight lines end where the next begins; arcs are refused.
fn curve(o: &Map<String, Value>, ctx: Gml, left: &mut usize) -> Result<Line> {
    let mut out = Line::new();
    let mut add = |l: Line| {
        let skip = usize::from(!out.is_empty() && out.last() == l.first());
        out.extend(l.into_iter().skip(skip));
    };
    for (kind, list) in o_of(o, "segments") {
        if local(kind) != "LineStringSegment" {
            return Err(BAD);
        }
        let list = match list {
            Value::Array(l) => l.as_slice(),
            v => std::slice::from_ref(v),
        };
        for s in list {
            let s = s.as_object().ok_or(BAD)?;
            add(gml_line(s, inherit(s, ctx), left)?);
        }
    }
    for m in children(o, "curveMember") {
        let m = m.as_object().ok_or(BAD)?;
        if let Some(l) = child(m, "LineString").and_then(Value::as_object) {
            add(gml_line(l, inherit(l, ctx), left)?);
        } else if let Some(c) = child(m, "Curve").and_then(Value::as_object) {
            add(curve(c, inherit(c, ctx), left)?);
        } else {
            return Err(BAD);
        }
    }
    Ok(out)
}

fn gml_polygon(o: &Map<String, Value>, ctx: Gml, left: &mut usize) -> Result<Vec<Line>> {
    let mut rings = Vec::new();
    // GML 3 and 2; the outer ring first.
    for side in ["exterior", "outerBoundaryIs", "interior", "innerBoundaryIs"] {
        for b in children(o, side) {
            let b = b.as_object().ok_or(BAD)?;
            let r = if let Some(r) = child(b, "LinearRing").and_then(Value::as_object) {
                gml_line(r, inherit(r, ctx), left)?
            } else {
                let r = child(b, "Ring").and_then(Value::as_object).ok_or(BAD)?;
                curve(r, inherit(r, ctx), left)?
            };
            rings.push(r);
        }
    }
    polygon(rings)
}

fn gml_line(o: &Map<String, Value>, ctx: Gml, left: &mut usize) -> Result<Line> {
    let order = |gml3: bool| match ctx.srs {
        Some(s) => latitude_first(s, gml3),
        // GML 2 knows only longitude first.
        None if !gml3 => Ok(false),
        None => Err("bad_crs"),
    };
    let mut out = Line::new();
    if let Some(list) = child(o, "posList") {
        let dim = list.as_object().map_or(ctx.dim, |l| inherit(l, ctx).dim);
        out = pairs(&text(list).ok_or(BAD)?, dim, order(true)?, *left)?;
    } else if child(o, "pos").is_some() || child(o, "pointProperty").is_some() {
        let lat_first = order(true)?;
        let nested = children(o, "pointProperty").filter_map(|p| {
            let p = child(p.as_object()?, "Point")?;
            child(p.as_object()?, "pos")
        });
        for p in children(o, "pos").chain(nested) {
            let t = text(p).ok_or(BAD)?;
            let dim = t.split_whitespace().count();
            out.extend(pairs(&t, dim, lat_first, 1)?);
        }
    } else if let Some(c) = child(o, "coordinates") {
        let lat_first = order(false)?;
        let of = |name, default: char| {
            let v = c.as_object().and_then(|c| attribute(c, name));
            v.and_then(|v| v.chars().next()).unwrap_or(default)
        };
        let (decimal, cs, ts) = (of("decimal", '.'), of("cs", ','), of("ts", ' '));
        let t = text(c).ok_or(BAD)?;
        let tuple = |c: char| c == ts || (ts.is_whitespace() && c.is_whitespace());
        for p in t.split(tuple).filter(|p| !p.trim().is_empty()) {
            let mut n = p.split(cs).map(|n| {
                let n = n.trim();
                if decimal == '.' {
                    n.parse().ok()
                } else {
                    parse_number(&n.replace(decimal, "."))
                }
            });
            let (Some(Some(a)), Some(Some(b))) = (n.next(), n.next()) else {
                return Err("bad_coordinates");
            };
            if out.len() >= *left {
                return Err("too_many_vertices");
            }
            out.push(if lat_first {
                position(b, a)?
            } else {
                position(a, b)?
            });
        }
    } else {
        let lat_first = order(false)?;
        for c in children(o, "coord").filter_map(Value::as_object) {
            let n = |k| child(c, k).and_then(super::record::number);
            let (x, y) = n("X").zip(n("Y")).ok_or("bad_coordinates")?;
            out.push(if lat_first {
                position(y, x)?
            } else {
                position(x, y)?
            });
        }
    }
    *left = left.checked_sub(out.len()).ok_or("too_many_vertices")?;
    if out.is_empty() { Err(BAD) } else { Ok(out) }
}
