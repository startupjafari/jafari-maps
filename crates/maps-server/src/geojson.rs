//! Strict reading of user layers. What is stored is written anew from the
//! checked structure, so nothing unchecked is kept or served.

use crate::config::Limits;
use crate::store::LayerAccess;
use serde::de::{self, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

/// Longitude, latitude and an optional height.
#[derive(Clone, Copy, PartialEq)]
struct Position(f64, f64, Option<f64>);

impl<'de> Deserialize<'de> for Position {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Position;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a position")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut s: A) -> Result<Position, A::Error> {
                let short = || de::Error::custom("a position needs two numbers");
                let lon: f64 = s.next_element()?.ok_or_else(short)?;
                let lat: f64 = s.next_element()?.ok_or_else(short)?;
                let height = s.next_element()?;
                if s.next_element::<f64>()?.is_some() {
                    return Err(de::Error::custom("a position has too many numbers"));
                }
                Ok(Position(lon, lat, height))
            }
        }
        d.deserialize_seq(V)
    }
}

impl Serialize for Position {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self.2 {
            Some(h) => [self.0, self.1, h].serialize(s),
            None => [self.0, self.1].serialize(s),
        }
    }
}

type Line = Vec<Position>;

#[derive(Deserialize, Serialize)]
#[serde(tag = "type", content = "coordinates")]
enum Geometry {
    Point(Position),
    MultiPoint(Line),
    LineString(Line),
    MultiLineString(Vec<Line>),
    Polygon(Vec<Line>),
    MultiPolygon(Vec<Vec<Line>>),
}

#[derive(Deserialize, Serialize, PartialEq)]
enum FeatureTag {
    Feature,
}

#[derive(Deserialize, Serialize, PartialEq)]
enum CollectionTag {
    FeatureCollection,
}

#[derive(Deserialize, Serialize)]
struct Feature {
    r#type: FeatureTag,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<Value>,
    #[serde(default)]
    properties: Option<Map<String, Value>>,
    geometry: Option<Geometry>,
}

#[derive(Deserialize, Serialize)]
struct Collection {
    r#type: CollectionTag,
    name: String,
    /// Ours, not of GeoJSON: kept beside the layer and not in it.
    #[serde(default, skip_serializing)]
    access: Option<LayerAccess>,
    features: Vec<Feature>,
}

#[derive(Debug)]
pub struct Layer {
    pub name: String,
    pub features: usize,
    pub access: Option<LayerAccess>,
    pub body: Vec<u8>,
}

/// The error text says what is wrong and where by number, never with data.
pub fn check(raw: &[u8], limits: &Limits) -> Result<Layer, String> {
    let mut c: Collection = serde_json::from_slice(raw).map_err(|e| {
        format!(
            "not a valid GeoJSON FeatureCollection with a name (line {}, column {})",
            e.line(),
            e.column()
        )
    })?;
    c.name = c.name.trim().to_owned();
    let n = c.name.chars().count();
    if n == 0 || n > 120 || c.name.chars().any(char::is_control) {
        return Err("the layer name must have 1 to 120 characters".into());
    }
    if c.features.len() > limits.layer_features {
        return Err(format!("more than {} features", limits.layer_features));
    }
    let mut vertices = 0usize;
    for (i, f) in c.features.iter().enumerate() {
        if !matches!(f.id, None | Some(Value::String(_) | Value::Number(_))) {
            return Err(format!("feature {i}: the id is not a string or number"));
        }
        if let Some(g) = &f.geometry {
            vertices += check_geometry(g).map_err(|e| format!("feature {i}: {e}"))?;
        }
        if vertices > limits.layer_vertices {
            return Err(format!("more than {} vertices", limits.layer_vertices));
        }
    }
    Ok(Layer {
        features: c.features.len(),
        access: c.access.take(),
        body: serde_json::to_vec(&c).map_err(|_| "cannot be stored".to_owned())?,
        name: c.name,
    })
}

fn check_geometry(g: &Geometry) -> Result<usize, &'static str> {
    let points = |l: &Line| {
        let ok = l.iter().all(|p| {
            (-180.0..=180.0).contains(&p.0)
                && (-90.0..=90.0).contains(&p.1)
                && p.2.is_none_or(|h| h.abs() < 1e6)
        });
        if ok {
            Ok(l.len())
        } else {
            Err("a coordinate is out of range (longitude comes first)")
        }
    };
    let line = |l: &Line| {
        if l.len() < 2 {
            return Err("a line needs two positions");
        }
        points(l)
    };
    let polygon = |rings: &Vec<Line>| {
        if rings.is_empty() {
            return Err("a polygon needs a ring");
        }
        rings.iter().try_fold(0, |n, r| {
            if r.len() < 4 || r.first() != r.last() {
                return Err("a ring needs four positions and must be closed");
            }
            Ok(n + points(r)?)
        })
    };
    match g {
        Geometry::Point(p) => points(&vec![*p]),
        Geometry::MultiPoint(l) => points(l),
        Geometry::LineString(l) => line(l),
        Geometry::MultiLineString(ls) => ls.iter().try_fold(0, |n, l| Ok(n + line(l)?)),
        Geometry::Polygon(p) => polygon(p),
        Geometry::MultiPolygon(ps) => ps.iter().try_fold(0, |n, p| Ok(n + polygon(p)?)),
    }
}

/// An object of a stored layer for measuring distances.
pub struct Shaped {
    /// Its place in the layer, from 0.
    pub index: usize,
    pub name: Option<String>,
    pub shape: dataengine::Shape,
}

/// The objects of a stored layer; one of several points becomes several.
pub fn shapes(body: &[u8]) -> Result<Vec<Shaped>, serde_json::Error> {
    use dataengine::Shape as S;
    let line = |l: Line| -> Vec<[f64; 2]> { l.into_iter().map(|p| [p.0, p.1]).collect() };
    let lines = |ls: Vec<Line>| -> Vec<_> { ls.into_iter().map(line).collect() };
    let c: Collection = serde_json::from_slice(body)?;
    let mut out = Vec::new();
    for (index, f) in c.features.into_iter().enumerate() {
        let props = f.properties.unwrap_or_default();
        let name = props.get("name").and_then(Value::as_str);
        let shapes = match f.geometry {
            None => continue,
            Some(Geometry::Point(p)) => vec![S::Point([p.0, p.1])],
            Some(Geometry::MultiPoint(l)) => line(l).into_iter().map(S::Point).collect(),
            Some(Geometry::LineString(l)) => vec![S::LineString(line(l))],
            Some(Geometry::MultiLineString(l)) => vec![S::MultiLineString(lines(l))],
            Some(Geometry::Polygon(p)) => vec![S::Polygon(lines(p))],
            Some(Geometry::MultiPolygon(p)) => {
                vec![S::MultiPolygon(p.into_iter().map(lines).collect())]
            }
        };
        out.extend(shapes.into_iter().map(|shape| Shaped {
            index,
            name: name.map(|n| n.chars().take(200).collect()),
            shape,
        }));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn layer(geometry: Value) -> Result<Layer, String> {
        let v = json!({ "type": "FeatureCollection", "name": " L ", "extra": 1, "features": [
            { "type": "Feature", "id": 7, "properties": {"a": [1]}, "geometry": geometry, "x": 2 }
        ]});
        check(v.to_string().as_bytes(), &Limits::default())
    }

    #[test]
    fn valid_layers_are_normalized() {
        for g in [
            Value::Null,
            json!({"type": "Point", "coordinates": [76.9, 43.2, 800]}),
            json!({"coordinates": [[1, 2], [3, 4]], "type": "LineString"}),
            json!({"type": "Polygon", "coordinates": [[[0,0],[1,0],[1,1],[0,0]]]}),
            json!({"type": "MultiPolygon", "coordinates": [[[[0,0],[1,0],[1,1],[0,0]]]]}),
        ] {
            let l = layer(g).unwrap();
            assert_eq!((l.name.as_str(), l.features), ("L", 1));
            let back: Value = serde_json::from_slice(&l.body).unwrap();
            assert!(back.get("extra").is_none() && back["features"][0].get("x").is_none());
            assert_eq!(back["features"][0]["properties"]["a"][0], 1);
        }
    }

    #[test]
    fn invalid_layers_are_refused() {
        for g in [
            json!({"type": "Point", "coordinates": [181, 0]}),
            json!({"type": "Point", "coordinates": [0, 91]}),
            json!({"type": "Point", "coordinates": [0]}),
            json!({"type": "Point", "coordinates": ["0", 1]}),
            json!({"type": "Point", "coordinates": [0, 1, 2, 3]}),
            json!({"type": "LineString", "coordinates": [[0, 1]]}),
            json!({"type": "Polygon", "coordinates": [[[0,0],[1,0],[1,1],[0,1]]]}),
            json!({"type": "Polygon", "coordinates": []}),
            json!({"type": "Circle", "coordinates": [0, 1]}),
            json!({"type": "Point"}),
        ] {
            assert!(layer(g.clone()).is_err(), "{g}");
        }
        for raw in [
            "",
            "[]",
            "{",
            r#"{"type":"FeatureCollection","features":[]}"#,
        ] {
            assert!(check(raw.as_bytes(), &Limits::default()).is_err(), "{raw}");
        }
        let deep = format!("{}{}", "[".repeat(100_000), "]".repeat(100_000));
        assert!(check(deep.as_bytes(), &Limits::default()).is_err());
    }

    #[test]
    fn limits_are_enforced() {
        let f = json!({"type": "Feature", "properties": null,
            "geometry": {"type": "LineString", "coordinates": [[0,0],[1,1]]}});
        let v = json!({"type": "FeatureCollection", "name": "x", "features": [f, f, f]});
        let raw = v.to_string();
        let l = |features, vertices| Limits {
            layer_features: features,
            layer_vertices: vertices,
            ..Limits::default()
        };
        assert!(check(raw.as_bytes(), &l(3, 6)).is_ok());
        assert!(check(raw.as_bytes(), &l(2, 6)).is_err());
        assert!(check(raw.as_bytes(), &l(3, 5)).is_err());
    }
}
