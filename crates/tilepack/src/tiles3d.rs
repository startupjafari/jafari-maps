//! 3D Tiles 1.1 (OGC 22-025r4) with glTF 2.0: a part of the relief for other
//! programs, and the check of a set that somebody brings. A set is one ZIP
//! with `tileset.json` at its root.

use crate::grid::Grids;
use crate::zip::{self, Archive};
use crate::{Error, Result};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::Path;

/// Squares on a side of a tile.
const CELLS: usize = 64;
const MAX_LEVELS: u8 = 7;
const TILESET: &str = "tileset.json";
const MAX_JSON: usize = 32 << 20;
/// Tiles of a set that are looked at.
const MAX_TILES: usize = 200_000;
/// Deeper sets say nothing but bad intent.
const MAX_DEPTH: usize = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub tiles: usize,
    pub contents: usize,
    pub bytes: u64,
}

type V3 = [f64; 3];

/// Extremes of what a tile and those under it show.
#[derive(Clone, Copy)]
struct Bounds(V3, V3);

impl Bounds {
    const NONE: Self = Self([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);

    fn add(&mut self, p: V3) {
        for (i, v) in p.into_iter().enumerate() {
            self.0[i] = self.0[i].min(v);
            self.1[i] = self.1[i].max(v);
        }
    }

    fn middle(&self) -> V3 {
        [0, 1, 2].map(|i| f64::midpoint(self.0[i], self.1[i]))
    }

    /// The middle and three half axes. Not a `region`: that is on the
    /// ellipsoid of the Earth.
    fn volume(&self) -> Value {
        let m = self.middle();
        let h = [0, 1, 2].map(|i| ((self.1[i] - self.0[i]) / 2.0).max(1.0));
        json!({ "box": [m[0], m[1], m[2], h[0], 0, 0, 0, h[1], 0, 0, 0, h[2]] })
    }
}

struct Export<'a> {
    grids: &'a Grids,
    out: zip::Writer,
    levels: u8,
    done: Summary,
}

/// The relief within `bbox` (west, south, east, north), as sharp as `levels`
/// halvings of the whole make it, or as the data are.
pub fn export(target: &Path, grids: &Grids, bbox: [f64; 4], levels: u8) -> Result<Summary> {
    let [w, s, e, n] = bbox;
    // Written so that NaN fails too.
    let sound = w >= -180.0 && e <= 180.0 && s >= -90.0 && n <= 90.0 && w < e && s < n;
    if !sound || !(1..=MAX_LEVELS).contains(&levels) {
        return Err(Error::Wrong("the place or the number of levels"));
    }
    let mut x = Export {
        grids,
        out: zip::Writer::create(target)?,
        levels,
        done: Summary::default(),
    };
    let (root, _) = x
        .tile(bbox, "0".into())?
        .ok_or(Error::Wrong("no height is known there"))?;
    let r = grids.body().radius;
    let set = json!({
        "asset": { "version": "1.1", "generator": "Jafari Maps" },
        "extensionsUsed": ["3DTILES_ellipsoid"],
        "extensions": { "3DTILES_ellipsoid": { "body": grids.body().id, "radii": [r, r, r] } },
        "geometricError": x.error(bbox) * 2.0,
        "root": root,
    });
    x.out.add(TILESET, set.to_string().as_bytes())?;
    x.out.finish()?;
    Ok(x.done)
}

impl Export<'_> {
    /// Metres on the ground between the points of a tile.
    fn step(&self, [_, s, _, n]: [f64; 4]) -> f64 {
        (n - s) / CELLS as f64 * self.grids.body().circumference() / 360.0
    }

    /// How far a tile is from the truth, metres: slopes are rarely steeper
    /// than one to two.
    fn error(&self, bbox: [f64; 4]) -> f64 {
        self.step(bbox) / 2.0
    }

    /// `name` has a digit for every level. `None`: nothing is known there.
    fn tile(&mut self, bbox: [f64; 4], name: String) -> Result<Option<(Value, Bounds)>> {
        let Some((glb, mut bounds)) = self.mesh(bbox)? else {
            return Ok(None);
        };
        let file = format!("{name}.glb");
        self.out.add(&file, &glb)?;
        self.done.tiles += 1;
        self.done.contents += 1;
        self.done.bytes += glb.len() as u64;
        let mut children = Vec::new();
        if name.len() < usize::from(self.levels) {
            let [w, s, e, n] = bbox;
            let (x, y) = (f64::midpoint(w, e), f64::midpoint(s, n));
            for (i, part) in [[w, y, x, n], [x, y, e, n], [w, s, x, y], [x, s, e, y]]
                .into_iter()
                .enumerate()
            {
                if let Some((child, b)) = self.tile(part, format!("{name}{i}"))? {
                    children.push(child);
                    bounds.add(b.0);
                    bounds.add(b.1);
                }
            }
        }
        let mut tile = json!({
            "boundingVolume": bounds.volume(),
            "geometricError": if children.is_empty() { 0.0 } else { self.error(bbox) },
            "refine": "REPLACE",
            "content": { "uri": file },
        });
        if !children.is_empty() {
            tile["children"] = children.into();
        }
        Ok(Some((tile, bounds)))
    }

    fn mesh(&self, bbox: [f64; 4]) -> Result<Option<(Vec<u8>, Bounds)>> {
        const SIDE: usize = CELLS + 1;
        let [w, s, e, n] = bbox;
        let r = self.grids.body().radius;
        let step = self.step(bbox);
        let mut points: Vec<Option<(V3, V3)>> = Vec::with_capacity(SIDE * SIDE);
        for i in 0..SIDE * SIDE {
            let part = |k: usize| k as f64 / CELLS as f64;
            let lon = w + (e - w) * part(i % SIDE);
            let lat = n - (n - s) * part(i / SIDE);
            let h = self.grids.at(lon, lat, step)?;
            points.push(h.map(|h| {
                let (a, b) = (lon.to_radians(), lat.to_radians());
                let up = [b.cos() * a.cos(), b.cos() * a.sin(), b.sin()];
                (up.map(|v| v * (r + h)), up)
            }));
        }
        let mut bounds = Bounds::NONE;
        for (p, _) in points.iter().flatten() {
            bounds.add(*p);
        }
        // Triangles between known points, against the clock from above.
        let mut faces: Vec<[usize; 3]> = Vec::new();
        for i in (0..CELLS * SIDE).filter(|i| i % SIDE < CELLS) {
            let (a, b, c, d) = (i, i + 1, i + SIDE, i + SIDE + 1);
            for f in [[a, c, b], [b, c, d]] {
                if f.iter().all(|i| points[*i].is_some()) {
                    faces.push(f);
                }
            }
        }
        if faces.is_empty() {
            return Ok(None);
        }
        let place = |i: usize| points[i].map_or([0.0; 3], |p| p.0);
        let mut normals = vec![[0.0; 3]; SIDE * SIDE];
        for f in &faces {
            let [a, b, c] = f.map(place);
            let n = cross(minus(b, a), minus(c, a));
            for i in f {
                normals[*i] = [0, 1, 2].map(|k| normals[*i][k] + n[k]);
            }
        }
        // Walls down from the edge hide the cracks between levels.
        let mut vertices: Vec<(V3, V3)> = Vec::new();
        let mut number = vec![usize::MAX; SIDE * SIDE];
        for (i, p) in points.iter().enumerate() {
            if let Some((p, up)) = p {
                let n = normals[i];
                let len = n.iter().map(|v| v * v).sum::<f64>().sqrt();
                let n = if len > 0.0 { n.map(|v| v / len) } else { *up };
                number[i] = vertices.len();
                vertices.push((*p, n));
            }
        }
        let mut faces: Vec<[usize; 3]> = faces.iter().map(|f| f.map(|i| number[i])).collect();
        let edges = [
            (0..SIDE).rev().collect::<Vec<_>>(),
            (0..SIDE).map(|i| i * SIDE).collect(),
            (0..SIDE).map(|i| CELLS * SIDE + i).collect(),
            (0..SIDE).rev().map(|i| i * SIDE + CELLS).collect(),
        ];
        for edge in edges {
            let mut last: Option<(usize, usize)> = None;
            for i in edge {
                let Some((p, up)) = points[i] else {
                    last = None;
                    continue;
                };
                let low = [0, 1, 2].map(|k| p[k] - up[k] * step);
                bounds.add(low);
                let now = (number[i], vertices.len());
                vertices.push((low, vertices[number[i]].1));
                if let Some(old) = last {
                    faces.push([old.0, old.1, now.0]);
                    faces.push([now.0, old.1, now.1]);
                }
                last = Some(now);
            }
        }
        Ok(Some((glb(&vertices, &faces, bounds.middle()), bounds)))
    }
}

fn minus(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// In glTF the second axis is up, in 3D Tiles the third. Places are counted
/// from the `middle`, or 32 bits would not be enough.
fn glb(vertices: &[(V3, V3)], faces: &[[usize; 3]], middle: V3) -> Vec<u8> {
    let turn = |p: V3| [p[0], p[2], -p[1]];
    let places = vertices.iter().map(|v| turn(minus(v.0, middle)));
    let places: Vec<[f32; 3]> = places.map(|p| p.map(|v| v as f32)).collect();
    let mut bin: Vec<u8> = Vec::new();
    // A tile has at most 65² + 4 · 65 vertices.
    let indices = faces
        .iter()
        .flatten()
        .flat_map(|i| (*i as u16).to_le_bytes());
    bin.extend(indices);
    bin.resize(bin.len().next_multiple_of(4), 0);
    let at = bin.len();
    bin.extend(places.iter().flatten().flat_map(|v| v.to_le_bytes()));
    let normals = vertices.iter().flat_map(|v| turn(v.1));
    bin.extend(normals.flat_map(|v| (v as f32).to_le_bytes()));
    let extreme = |f: fn(f32, f32) -> f32| {
        let mut m = places[0];
        for p in &places {
            m = [0, 1, 2].map(|i| f(m[i], p[i]));
        }
        m
    };
    let (n, size) = (vertices.len(), vertices.len() * 12);
    let json = json!({
        "asset": { "version": "2.0", "generator": "Jafari Maps" },
        "scene": 0,
        "scenes": [{ "nodes": [0] }],
        "nodes": [{ "mesh": 0, "translation": turn(middle) }],
        "meshes": [{ "primitives": [{
            "attributes": { "POSITION": 1, "NORMAL": 2 }, "indices": 0, "material": 0,
        }] }],
        "materials": [{ "pbrMetallicRoughness": {
            "baseColorFactor": [0.5, 0.5, 0.5, 1.0], "metallicFactor": 0.0, "roughnessFactor": 1.0,
        } }],
        "buffers": [{ "byteLength": bin.len() }],
        "bufferViews": [
            { "buffer": 0, "byteOffset": 0, "byteLength": faces.len() * 6, "target": 34963 },
            { "buffer": 0, "byteOffset": at, "byteLength": size, "target": 34962 },
            { "buffer": 0, "byteOffset": at + size, "byteLength": size, "target": 34962 },
        ],
        "accessors": [
            { "bufferView": 0, "componentType": 5123, "count": faces.len() * 3, "type": "SCALAR" },
            { "bufferView": 1, "componentType": 5126, "count": n, "type": "VEC3",
              "min": extreme(f32::min), "max": extreme(f32::max) },
            { "bufferView": 2, "componentType": 5126, "count": n, "type": "VEC3" },
        ],
    });
    let mut text = json.to_string().into_bytes();
    text.resize(text.len().next_multiple_of(4), b' ');
    let mut out = b"glTF\x02\0\0\0".to_vec();
    out.extend((28 + text.len() as u32 + bin.len() as u32).to_le_bytes());
    out.extend((text.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(text);
    out.extend((bin.len() as u32).to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(bin);
    out
}

/// A set that is served: its archive with a sound root.
pub struct Set {
    files: Archive,
}

impl Set {
    /// Looks at the root only; [`Set::check`] looks at everything.
    pub fn open(path: &Path) -> Result<Self> {
        let files = Archive::open(path)?;
        tileset(&files, TILESET)?;
        Ok(Self { files })
    }

    /// The file and its type; an error for what is neither a tileset nor a
    /// binary glTF.
    pub fn get(&self, name: &str) -> Result<Option<(Vec<u8>, &'static str)>> {
        let Some(data) = self.files.get(name)? else {
            return Ok(None);
        };
        if data.starts_with(b"glTF") {
            return Ok(Some((data, "model/gltf-binary")));
        }
        let object = |d: &[u8]| serde_json::from_slice::<Value>(d).is_ok_and(|v| v.is_object());
        if data.len() <= MAX_JSON && object(&data) {
            return Ok(Some((data, "application/json")));
        }
        Err(Error::Unsupported("contents other than glTF"))
    }

    pub fn etag(&self, name: &str) -> Option<u32> {
        self.files.sum(name)
    }

    /// Every tile, every file.
    pub fn check(&self) -> Result<Summary> {
        let mut done = Summary::default();
        let mut seen: HashSet<String> = HashSet::from([TILESET.to_owned()]);
        let mut sets = vec![(TILESET.to_owned(), 0)];
        while let Some((name, depth)) = sets.pop() {
            let set = tileset(&self.files, &name)?;
            let mut tiles = vec![(&set["root"], depth)];
            while let Some((t, depth)) = tiles.pop() {
                done.tiles += 1;
                if done.tiles > MAX_TILES || depth > MAX_DEPTH {
                    return Err(Error::Damaged("too many tiles"));
                }
                volume(t)?;
                if t.get("implicitTiling").is_some() {
                    return Err(Error::Unsupported("implicit tiling"));
                }
                let one = t.get("content").into_iter();
                let many = t.get("contents").and_then(Value::as_array);
                for c in one.chain(many.into_iter().flatten()) {
                    let uri = c["uri"].as_str().ok_or(Error::Damaged("a tile"))?;
                    let file = beside_of(&name, uri)?;
                    let known = !seen.insert(file.clone());
                    if file.ends_with(".json") {
                        // A set that contains itself never ends.
                        if known {
                            return Err(Error::Damaged("a tileset twice"));
                        }
                        sets.push((file, depth + 1));
                    } else if !known {
                        let d = self.files.get(&file)?;
                        let d = d.ok_or(Error::Damaged("a file is missing"))?;
                        check_glb(&d)?;
                        done.contents += 1;
                        done.bytes += d.len() as u64;
                    }
                }
                let children = t.get("children").and_then(Value::as_array);
                tiles.extend(children.into_iter().flatten().map(|c| (c, depth + 1)));
            }
        }
        Ok(done)
    }
}

/// A path from the file `from` within the archive.
fn beside_of(from: &str, uri: &str) -> Result<String> {
    let dir = from.rfind('/').map_or("", |i| &from[..=i]);
    let file = format!("{dir}{}", uri.strip_prefix("./").unwrap_or(uri));
    if !zip::safe(&file) {
        return Err(Error::Damaged("an address outside of the set"));
    }
    Ok(file)
}

fn tileset(files: &Archive, name: &str) -> Result<Value> {
    let d = files.get(name)?;
    let d = d.ok_or(Error::Damaged("no tileset.json"))?;
    if d.len() > MAX_JSON {
        return Err(Error::Damaged("a tileset that is too large"));
    }
    let v: Value = serde_json::from_slice(&d).map_err(|_| Error::Damaged("a tileset"))?;
    if !matches!(v["asset"]["version"].as_str(), Some("1.0" | "1.1")) {
        return Err(Error::Unsupported("the version of the 3D Tiles"));
    }
    if v["extensionsRequired"]
        .as_array()
        .is_some_and(|e| !e.is_empty())
    {
        return Err(Error::Unsupported("a required extension"));
    }
    volume(&v["root"])?;
    Ok(v)
}

fn volume(tile: &Value) -> Result<()> {
    let v = &tile["boundingVolume"];
    let numbers = |k: &str, n: usize| {
        v[k].as_array()
            .is_some_and(|a| a.len() == n && a.iter().all(|v| v.as_f64().is_some()))
    };
    let error = tile["geometricError"].as_f64().is_some_and(|e| e >= 0.0);
    if !error || !(numbers("box", 12) || numbers("region", 6) || numbers("sphere", 4)) {
        return Err(Error::Damaged("the volume of a tile"));
    }
    Ok(())
}

/// A binary glTF that needs no other file and stays within its bounds.
pub fn check_glb(d: &[u8]) -> Result<()> {
    const BAD: Error = Error::Damaged("glTF");
    let long = |at: usize| {
        let b = d.get(at..at + 4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    if !d.starts_with(b"glTF") || long(4) != Some(2) || long(8) != Some(d.len()) {
        return Err(BAD);
    }
    let chunk = |at: usize, kind: &[u8]| -> Option<&[u8]> {
        let len = long(at)?;
        (d.get(at + 4..at + 8)? == kind).then_some(())?;
        d.get(at + 8..)?.get(..len)
    };
    let text = chunk(12, b"JSON").ok_or(BAD)?;
    let bin = chunk(20 + text.len(), b"BIN\0").unwrap_or(&[]);
    let v: Value = serde_json::from_slice(text).map_err(|_| BAD)?;
    if v["asset"]["version"].as_str() != Some("2.0") {
        return Err(BAD);
    }
    let list = |k: &str| v[k].as_array().map_or(&[][..], Vec::as_slice);
    let size = |v: &Value, k: &str| match v.get(k) {
        None => Ok(0),
        Some(n) => n.as_u64().filter(|n| *n < 1 << 32).ok_or(BAD),
    };
    if list("buffers")
        .iter()
        .chain(list("images"))
        .any(|b| b.get("uri").is_some())
    {
        return Err(Error::Unsupported("glTF of several files"));
    }
    if list("buffers").len() > 1 {
        return Err(BAD);
    }
    if let Some(b) = list("buffers").first()
        && size(b, "byteLength")? > bin.len() as u64
    {
        return Err(BAD);
    }
    for view in list("bufferViews") {
        if size(view, "buffer")? != 0
            || size(view, "byteOffset")? + size(view, "byteLength")? > bin.len() as u64
        {
            return Err(BAD);
        }
    }
    for a in list("accessors") {
        let part = match a["componentType"].as_u64() {
            Some(5120 | 5121) => 1,
            Some(5122 | 5123) => 2,
            Some(5125 | 5126) => 4,
            _ => return Err(BAD),
        };
        let parts = match a["type"].as_str() {
            Some("SCALAR") => 1,
            Some("VEC2") => 2,
            Some("VEC3") => 3,
            Some("VEC4" | "MAT2") => 4,
            Some("MAT3") => 9,
            Some("MAT4") => 16,
            _ => return Err(BAD),
        };
        let count = size(a, "count")?;
        if count == 0 {
            return Err(BAD);
        }
        // Without a view the numbers are zeros, or packed by an extension.
        if let Some(i) = a.get("bufferView") {
            let view = i.as_u64().and_then(|i| list("bufferViews").get(i as usize));
            let view = view.ok_or(BAD)?;
            let one = part * parts;
            let stride = size(view, "byteStride")?.max(one);
            if size(a, "byteOffset")? + (count - 1) * stride + one > size(view, "byteLength")? {
                return Err(BAD);
            }
        }
    }
    Ok(())
}
