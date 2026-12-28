//! Objects and what is known about a source.

use crate::definition::{Definition, License, Names};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "coordinates")]
pub enum Shape {
    Point([f64; 2]),
    LineString(Vec<[f64; 2]>),
    MultiLineString(Vec<Vec<[f64; 2]>>),
    Polygon(Vec<Vec<[f64; 2]>>),
    MultiPolygon(Vec<Vec<Vec<[f64; 2]>>>),
}

/// Times are seconds since 1970, UTC.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Object {
    pub id: String,
    pub geometry: Shape,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub names: Names,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<i64>,
    /// Numbers, texts and booleans by [`crate::definition::Prop::id`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub props: BTreeMap<String, serde_json::Value>,
}

/// An object without what a list of tens of thousands has no use for.
#[derive(Clone, Debug, PartialEq)]
pub struct Sighting {
    pub id: String,
    pub geometry: Shape,
    pub names: Names,
    pub category: Option<String>,
    pub observed: Option<i64>,
    pub until: Option<i64>,
    /// The numbers that were asked for, in the order of the question. A text
    /// with a number in it is a number too.
    pub numbers: Vec<Option<f64>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Current,
    Local,
    Stale,
    Unavailable,
    Empty,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    Queued,
    Running,
    Done,
    /// The data was the same as before.
    Unchanged,
    Failed,
    /// Downloaded, but the check of quality did not let it in.
    Rejected,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub id: i64,
    pub state: RunState,
    /// `schedule`, `manual`, `package`, `file` or `rollback`.
    pub cause: String,
    pub started: i64,
    pub finished: Option<i64>,
    pub bytes: u64,
    pub read: u64,
    /// By reason: `duplicate`, `outside`, `bad_coordinates`, `bad_geometry`, `bad_time`, …
    pub dropped: BTreeMap<String, u64>,
    pub added: u64,
    pub changed: u64,
    pub removed: u64,
    pub version: Option<u64>,
    /// Stable code of an error, for example `timeout`, `http_403`, `address_forbidden`.
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Version {
    pub version: u64,
    pub created: i64,
    pub observed: Option<i64>,
    pub fetched: i64,
    pub objects: u64,
    pub current: bool,
}

/// How much one can see on the pictures of a day, as whoever chose them says.
/// Shares of one.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct View {
    /// Not more than so much is clouds.
    pub cloud: f64,
    /// Not less than so much is covered at all.
    pub covered: f64,
}

/// A version of a source of pictures by the day of its pictures.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Day {
    pub version: u64,
    /// The first moment of what [`crate::definition::Dated`] says.
    pub at: i64,
    pub current: bool,
    pub tiles: u64,
    pub view: Option<View>,
    /// The deepest picture of a place, if one was asked about; of a source
    /// whose pictures come only from files, the deepest one there is.
    pub zoom: Option<u8>,
}

/// A picture and its day.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub bytes: Vec<u8>,
    pub media: &'static str,
    pub at: Option<i64>,
}

/// How much of a model is downloaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Depth {
    /// Set by the administrator, or `usual`.
    pub hours: u16,
    pub usual: u16,
    pub most: u16,
    pub extra: bool,
    /// Whether there are fields for `extra`.
    pub has_extra: bool,
}

/// Everything the administrator sees about a source.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SourceState {
    pub definition: Definition,
    pub builtin: bool,
    /// It has the id of a built-in source, which is not there because of it.
    pub hides_builtin: bool,
    pub enabled: bool,
    /// Seconds between runs, as set by the administrator or the definition.
    pub every: u64,
    /// Set by the administrator; `definition` has it already.
    pub area: Option<[f64; 4]>,
    pub has_key: bool,
    pub status: Status,
    /// Why it cannot run now: `air_gapped`, `needs_key`, `needs_contact`,
    /// `needs_agreement`, `unavailable`, `license_forbids`.
    pub blocked: Option<String>,
    pub current: Option<Version>,
    pub fresh_for: u64,
    pub last_run: Option<Run>,
    pub next_run: Option<i64>,
    pub bytes_on_disk: u64,
    pub by_category: BTreeMap<String, u64>,
    /// Of a model: the times its installed run is for.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub times: Vec<i64>,
    /// Of a model: its times by fields, and the start of the interval of each
    /// (the time itself for a moment). Older runs have fewer fields.
    #[serde(skip)]
    pub fields: BTreeMap<String, Vec<(i64, i64)>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<Depth>,
    /// Of pictures: tiles of one download, and the days there are, the newest
    /// first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tiles: Option<u64>,
    #[serde(skip)]
    pub days: Vec<Day>,
    /// The deeper pictures come for any place, when somebody looks there.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub anywhere: bool,
}

impl SourceState {
    /// As it is to be shown: with the year of the data that is installed.
    pub fn license(&self, now: i64) -> License {
        let mut l = self.definition.license.clone();
        let v = self.current.as_ref();
        l.date(v.map_or(now, |v| v.observed.unwrap_or(v.fetched)));
        l
    }
}

/// What a model says about a point.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Forecast {
    /// Start of the run.
    pub run: Option<i64>,
    pub times: Vec<ForecastTime>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ForecastTime {
    pub at: i64,
    /// In the order of [`crate::definition::Grid::fields`].
    pub values: Vec<Option<ForecastValue>>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ForecastValue {
    /// Of a vector its length.
    pub value: f64,
    /// Where the vector comes from, clockwise from the north.
    pub from_degrees: Option<f64>,
    /// A sum: since then until `at`.
    pub since: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TestReport {
    pub ok: bool,
    pub error: Option<String>,
    pub millis: u64,
    pub bytes: u64,
    pub read: u64,
    pub dropped: BTreeMap<String, u64>,
    pub sample: Vec<Object>,
    /// Leaves of the first record, also when the mapping is empty or wrong.
    pub fields: Vec<Field>,
    /// JSON and XML: where lists of records were found, the longest first.
    pub records: Vec<String>,
}

/// A path that can go to a [`crate::definition::Mapping`], and a value found there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Field {
    pub path: String,
    pub sample: String,
}
