//! Jafari GeoFusion: merges the map of OpenStreetMap with other sources, see
//! `docs/GEOFUSION.md`.
//!
//! [`sources::normalise`] brings a source into one form, [`fuse`] finds what
//! the map already has, fills in what is missing there and adds the rest.
//! Values of OpenStreetMap are never changed.

mod address;
mod category;
pub mod diff;
mod fuse;
pub mod grid;
mod names;
mod parts;
pub mod sources;
mod store;

pub use fuse::{Pair, fuse, fuse_with};

use geosource::registry::Source;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Name of the report in a dataset.
pub const REPORT: &str = "fusion.json";
/// The first of them is trusted most. OpenStreetMap always stands above.
pub const PRIORITIES: &[(Kind, &[&str])] = &[
    (Kind::Place, &["overture"]),
    (Kind::Address, &["openaddresses", "overture"]),
    (Kind::Building, &["overture"]),
    (Kind::Name, &["wikidata"]),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Place,
    Address,
    Building,
    /// Names of objects that the map has; nothing is added.
    Name,
}

/// What happened to the objects of one kind of one source. Every object that
/// was read is dropped, matched or added.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    pub read: u64,
    /// By reason, see `docs/GEOFUSION.md`.
    #[serde(default)]
    pub dropped: BTreeMap<String, u64>,
    /// The map had them.
    #[serde(default)]
    pub matched: u64,
    #[serde(default)]
    pub added: u64,
    /// Objects of the map that got something from this source.
    #[serde(default)]
    pub enriched: u64,
    /// Values filled in, by attribute.
    #[serde(default)]
    pub filled: BTreeMap<String, u64>,
}

impl Counts {
    pub(crate) fn drop(&mut self, why: &str) {
        match self.dropped.get_mut(why) {
            Some(n) => *n += 1,
            None => drop(self.dropped.insert(why.to_owned(), 1)),
        }
    }

    pub(crate) fn add(&mut self, o: &Self) {
        self.read += o.read;
        self.matched += o.matched;
        self.added += o.added;
        self.enriched += o.enriched;
        for (to, from) in [
            (&mut self.dropped, &o.dropped),
            (&mut self.filled, &o.filled),
        ] {
            for (k, n) in from {
                *to.entry(k.clone()).or_default() += n;
            }
        }
    }
}

/// A normalised source, made by [`sources::normalise`].
#[derive(Clone, Debug)]
pub struct Input {
    pub source: &'static Source,
    pub version: String,
    /// Of these files; differs from that of the source when every file has
    /// its own.
    pub license: String,
    /// May be merged into the map; otherwise the file is a layer of its own.
    pub mergeable: bool,
    pub path: PathBuf,
    /// What was read and dropped while normalising.
    pub kinds: BTreeMap<Kind, Counts>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SourceReport {
    pub id: String,
    pub version: String,
    pub license: String,
    /// File of the dataset with the objects of this source.
    pub layer: String,
    pub kinds: BTreeMap<Kind, Counts>,
    /// Objects added, by the supplier that the source names.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub datasets: BTreeMap<String, u64>,
}

/// `fusion.json`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Report {
    pub schema: u32,
    /// Objects of OpenStreetMap, all of them kept.
    pub osm: u64,
    /// Objects in the result.
    pub objects: u64,
    pub priorities: BTreeMap<Kind, Vec<String>>,
    pub sources: Vec<SourceReport>,
    pub seconds: f64,
}

impl Report {
    /// A source that is not merged but shown as a layer of its own.
    pub fn add_layer(&mut self, input: &Input, file: &str) {
        let mut kinds = input.kinds.clone();
        for c in kinds.values_mut() {
            c.added = c.read - c.dropped.values().sum::<u64>();
        }
        self.sources.push(SourceReport {
            id: input.source.id.into(),
            version: input.version.clone(),
            license: input.license.clone(),
            layer: file.into(),
            kinds,
            datasets: BTreeMap::new(),
        });
    }
}
