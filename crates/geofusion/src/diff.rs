//! What changed between two versions of a map.

use crate::store;
use anyhow::Result;
use geocore::{Class, Feature, FeatureId, SourceKind};
use rayon::prelude::*;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Change {
    pub added: u64,
    pub removed: u64,
    pub changed: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Example {
    pub change: &'static str,
    pub id: String,
    pub class: &'static str,
    pub name: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Diff {
    pub total: Change,
    pub same: u64,
    /// By class of the object.
    pub classes: BTreeMap<&'static str, Change>,
    /// By source of the object.
    pub sources: BTreeMap<String, Change>,
    pub examples: Vec<Example>,
}

fn class_name(c: Class) -> &'static str {
    c.info().map_or("unknown", |i| i.name)
}

/// The form used by the API: `n12`, `w12`, `r12`, `o12`.
fn id_text(id: FeatureId) -> String {
    let kind = match id.kind() {
        SourceKind::Node => 'n',
        SourceKind::Way => 'w',
        SourceKind::Relation => 'r',
        SourceKind::Other => 'o',
    };
    format!("{kind}{}", id.source_id())
}

struct Entry {
    id: FeatureId,
    class: Class,
    hash: u64,
}

impl Entry {
    /// `BUILDING` and a point of the same OSM object are two objects.
    fn key(&self) -> (FeatureId, Class) {
        (self.id, self.class)
    }
}

fn read(path: &Path) -> Result<Vec<Entry>> {
    let parts = store::blocks(path, |block| {
        let one = |f: &Feature| Entry {
            id: f.id,
            class: f.class,
            hash: hash(f),
        };
        Ok(block.iter().map(one).collect::<Vec<_>>())
    })?;
    let mut all: Vec<Entry> = parts.into_iter().flatten().collect();
    // The hash as well: an object may be kept in several parts.
    all.par_sort_unstable_by_key(|e| (e.id, e.class, e.hash));
    Ok(all)
}

fn hash(f: &Feature) -> u64 {
    let bytes = geoformat::features::encode_block(std::slice::from_ref(f));
    u64::from_le_bytes(
        blake3::hash(&bytes).as_bytes()[..8]
            .try_into()
            .expect("8 bytes"),
    )
}

/// Compares two feature files, keeping up to `examples` of every kind of
/// change.
pub fn diff(old: &Path, new: &Path, examples: usize) -> Result<Diff> {
    let (a, b) = (read(old)?, read(new)?);
    let mut out = Diff::default();
    // Id, class and what happened: 0 added, 1 removed, 2 changed.
    let mut changes: Vec<(FeatureId, Class, u8)> = Vec::new();
    let (mut a, mut b) = (a.as_slice(), b.as_slice());
    let group = |s: &[Entry]| {
        s.first()
            .map_or(0, |f| s.iter().take_while(|e| e.key() == f.key()).count())
    };
    while !a.is_empty() || !b.is_empty() {
        let (ka, kb) = (a.first().map(Entry::key), b.first().map(Entry::key));
        let (old_first, new_first) = match (ka, kb) {
            (Some(x), Some(y)) => (x <= y, y <= x),
            (x, y) => (x.is_some(), y.is_some()),
        };
        let na = if old_first { group(a) } else { 0 };
        let nb = if new_first { group(b) } else { 0 };
        let (x, y) = (&a[..na], &b[..nb]);
        match (x.first(), y.first()) {
            (Some(o), Some(_)) => {
                if x.iter().map(|e| e.hash).eq(y.iter().map(|e| e.hash)) {
                    out.same += 1;
                } else {
                    changes.push((o.id, o.class, 2));
                }
            }
            (Some(o), None) => changes.push((o.id, o.class, 1)),
            (None, Some(n)) => changes.push((n.id, n.class, 0)),
            (None, None) => unreachable!("one of them comes first"),
        }
        (a, b) = (&a[na..], &b[nb..]);
    }
    let bump = |c: &mut Change, what: u8| match what {
        0 => c.added += 1,
        1 => c.removed += 1,
        _ => c.changed += 1,
    };
    for &(_, class, what) in &changes {
        bump(&mut out.total, what);
        bump(out.classes.entry(class_name(class)).or_default(), what);
    }
    // The source and the name are in the files; changed objects are described
    // as they are now.
    for (path, removed) in [(old, true), (new, false)] {
        let found = store::blocks(path, |block| {
            let mut found: BTreeMap<String, Change> = BTreeMap::new();
            let mut shown: Vec<(u8, Example)> = Vec::new();
            let mut last = None;
            for f in block {
                let Ok(i) = changes.binary_search_by_key(&(f.id, f.class), |c| (c.0, c.1)) else {
                    continue;
                };
                let what = changes[i].2;
                if (what == 1) != removed || last == Some((f.id, f.class)) {
                    continue;
                }
                last = Some((f.id, f.class));
                let source = f.attrs.get("source").unwrap_or("osm").to_owned();
                bump(found.entry(source).or_default(), what);
                if shown.iter().filter(|s| s.0 == what).count() < examples
                    && let Some(name) = f.attrs.get("name")
                {
                    let example = Example {
                        change: ["added", "removed", "changed"][what as usize],
                        id: id_text(f.id),
                        class: class_name(f.class),
                        name: Some(name.to_owned()),
                    };
                    shown.push((what, example));
                }
            }
            Ok((found, shown))
        })?;
        let mut left = [examples; 3];
        for (by_source, shown) in found {
            for (k, c) in by_source {
                let to = out.sources.entry(k).or_default();
                to.added += c.added;
                to.removed += c.removed;
                to.changed += c.changed;
            }
            for (what, e) in shown {
                if left[what as usize] > 0 {
                    left[what as usize] -= 1;
                    out.examples.push(e);
                }
            }
        }
    }
    Ok(out)
}
