//! The feature model shared by import, tiles, search and the editor.

use crate::{BBox, Class, Coord};

/// Which table of the source an id comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum SourceKind {
    Node = 0,
    Way = 1,
    Relation = 2,
    /// Anything that is not from OSM: Natural Earth, Overture, own edits.
    Other = 3,
}

/// Stable id: the source kind in the top two bits, the source id below.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FeatureId(pub u64);

impl FeatureId {
    pub const fn new(kind: SourceKind, id: u64) -> Self {
        Self((kind as u64) << 62 | (id & (u64::MAX >> 2)))
    }

    pub const fn kind(self) -> SourceKind {
        match self.0 >> 62 {
            0 => SourceKind::Node,
            1 => SourceKind::Way,
            2 => SourceKind::Relation,
            _ => SourceKind::Other,
        }
    }

    pub const fn source_id(self) -> u64 {
        self.0 & (u64::MAX >> 2)
    }
}

/// Rings are stored open (the first point is not repeated at the end).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Polygon {
    pub outer: Vec<Coord>,
    pub holes: Vec<Vec<Coord>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Geometry {
    Points(Vec<Coord>),
    Lines(Vec<Vec<Coord>>),
    Polygons(Vec<Polygon>),
}

impl Geometry {
    pub fn for_each_coord(&self, mut f: impl FnMut(Coord)) {
        match self {
            Self::Points(p) => p.iter().copied().for_each(f),
            Self::Lines(l) => l.iter().flatten().copied().for_each(f),
            Self::Polygons(ps) => {
                for p in ps {
                    p.outer.iter().copied().for_each(&mut f);
                    p.holes.iter().flatten().copied().for_each(&mut f);
                }
            }
        }
    }

    pub fn bbox(&self) -> BBox {
        let mut b = BBox::EMPTY;
        self.for_each_coord(|c| b.extend(c));
        b
    }
}

/// Attributes as key/value strings with keys as in the source (`name`,
/// `name:kk`, `addr:street`, `height`…). Sorted by key, keys are unique.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Attrs(Vec<(String, String)>);

impl Attrs {
    pub fn get(&self, key: &str) -> Option<&str> {
        let i = self.0.binary_search_by(|(k, _)| k.as_str().cmp(key)).ok()?;
        Some(&self.0[i].1)
    }

    pub fn set(&mut self, key: &str, value: impl Into<String>) {
        match self.0.binary_search_by(|(k, _)| k.as_str().cmp(key)) {
            Ok(i) => self.0[i].1 = value.into(),
            Err(i) => self.0.insert(i, (key.to_owned(), value.into())),
        }
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = (&str, &str)> {
        self.0.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Name in `lang` (`kk`, `ru`, `en`…), else the local `name`.
    pub fn name(&self, lang: &str) -> Option<&str> {
        self.get(&format!("name:{lang}"))
            .or_else(|| self.get("name"))
    }
}

impl<K: Into<String>, V: Into<String>> FromIterator<(K, V)> for Attrs {
    /// For a repeated key the last value wins.
    fn from_iter<T: IntoIterator<Item = (K, V)>>(iter: T) -> Self {
        let mut out = Self::default();
        for (k, v) in iter {
            out.set(&k.into(), v);
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Feature {
    pub id: FeatureId,
    pub class: Class,
    pub geometry: Geometry,
    pub attrs: Attrs,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_and_attrs() {
        let id = FeatureId::new(SourceKind::Relation, 214_665);
        assert_eq!((id.kind(), id.source_id()), (SourceKind::Relation, 214_665));
        let a: Attrs = [
            ("name", "Алматы"),
            ("name:en", "Almaty"),
            ("a", "1"),
            ("a", "2"),
        ]
        .into_iter()
        .collect();
        assert_eq!(a.name("en"), Some("Almaty"));
        assert_eq!(a.name("kk"), Some("Алматы"));
        assert_eq!((a.get("a"), a.len()), (Some("2"), 3));
    }
}
