//! What a source is: the description in a TOML file or from an administrator.

pub mod check;

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Texts by language: `kk`, `ru`, `en`.
pub type Names = BTreeMap<String, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Readiness {
    Ready,
    /// Works after the administrator enters a key.
    NeedsKey,
    /// Needs a contract or a permission; cannot be enabled.
    NeedsAgreement,
    /// No open data or no documented interface; cannot be enabled.
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Observation,
    Forecast,
    Reference,
}

/// Whether an address changes with the time.
pub(crate) fn moves(url: &str) -> bool {
    url.contains("{since}") || url.contains("{day}")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    /// JSON with a list of records somewhere inside.
    Json,
    Geojson,
    Csv,
    Xml,
    Kml,
    Gpx,
    Geoparquet,
    /// A ZIP with one or more layers; `records` is the name of one.
    Shapefile,
    /// The same for tables of a GeoPackage.
    Geopackage,
    Wfs,
    Wms,
    /// Fields of a model on a grid, see [`Grid`].
    Grib2,
    /// Only with [`Definition::statistics`].
    Xlsx,
    /// Bulletins about tropical cyclones, see [`crate::formats`]. The answers
    /// of all addresses are read together.
    Cyclones,
    /// The same about volcanoes and their ash.
    VolcanicAsh,
    /// Lists of public cameras of several services, each of its own form.
    Cameras,
}

impl Format {
    /// Many small answers that are one: an address may have nothing (404).
    pub fn together(self) -> bool {
        matches!(self, Self::Cyclones | Self::VolcanicAsh | Self::Cameras)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    Point,
    Line,
    Area,
    Raster,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    /// `[a-z0-9-]`, up to 48.
    pub id: String,
    pub names: Names,
    #[serde(default)]
    pub about: Names,
    /// What no objects mean, where that is news: `There are no hurricanes now`.
    #[serde(default, skip_serializing_if = "Names::is_empty")]
    pub nothing: Names,
    pub readiness: Readiness,
    /// Why it is not `ready`.
    #[serde(default)]
    pub reason: Names,
    pub license: License,
    /// Group of the layer catalogue: `services`, `transport`, `nature`, `live`, `other`.
    pub group: String,
    /// The layer it is shown as: `earthquakes`, `fires`, `weather`, `floods`, `air`, `cameras`, `roads`, …
    pub theme: String,
    pub color: String,
    pub icon: String,
    pub shape: Shape,
    pub kind: Kind,
    /// Absent for data that only arrives as files and packages.
    #[serde(default)]
    pub request: Option<Request>,
    pub schedule: Schedule,
    /// West, south, east, north. Objects outside are dropped.
    pub bbox: [f64; 4],
    #[serde(default)]
    pub mapping: Mapping,
    #[serde(default)]
    pub raster: Option<Raster>,
    /// Instead of `raster`: numbers, pictures are drawn from them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid: Option<Grid>,
    #[serde(default)]
    pub categories: Vec<Category>,
    #[serde(default)]
    pub legend: Vec<LegendEntry>,
    /// Inside the organization's network: only addresses of `--internal-net`.
    #[serde(default)]
    pub internal: bool,
    #[serde(default)]
    pub dedupe_metres: Option<f64>,
    #[serde(default)]
    pub min_zoom: u8,
    /// Page of an object on the site of the source, `https` with `{id}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
    /// Large: a built-in source that runs only when the administrator wants it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub optional: bool,
    /// Other sources report the same events.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub same_event: Option<SameEvent>,
    /// The objects are values of territories by years.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub statistics: Option<Statistics>,
    /// The objects are events that people may want to be told about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<Event>,
    /// The objects are cells of H3 with a number, too many to be kept as
    /// objects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cells: Option<Cells>,
    /// Not kept as objects and not on a schedule: asked while somebody looks.
    /// Only built-in sources.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live: Option<Live>,
    /// The objects are things to come, like the launches of rockets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned: Option<Planned>,
}

/// When something is planned, and how exactly that is known: a month is not
/// told as its last midnight.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Planned {
    /// Id of the prop with the time, RFC 3339.
    pub at: String,
    /// Id of the prop that says how exact it is.
    pub precision: String,
    /// What the values of that one mean.
    pub precisions: BTreeMap<String, Precision>,
    /// Categories of what has happened already.
    #[serde(default)]
    pub over: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Precision {
    Second,
    Minute,
    Hour,
    Day,
    Week,
    Month,
    Quarter,
    HalfYear,
    Year,
    FiscalYear,
    Decade,
}

impl Planned {
    /// Seconds since 1970, and `None` for a precision nobody has explained.
    pub fn of(&self, o: &crate::Object) -> Option<(i64, Option<Precision>)> {
        let at = crate::time::iso(o.props.get(&self.at)?.as_str()?)?;
        let precision = o.props.get(&self.precision).and_then(|v| match v {
            serde_json::Value::String(s) => self.precisions.get(s),
            v => self.precisions.get(&v.to_string()),
        });
        Some((at, precision.copied()))
    }

    pub fn is_over(&self, o: &crate::Object) -> bool {
        o.category.as_ref().is_some_and(|c| self.over.contains(c))
    }
}

/// What of [`crate::live`] a source is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Live {
    Satellites,
    Aircraft,
    Ships,
    /// Magnetic storms.
    Storms,
}

/// Instead of polygons only indexes and numbers are kept, see [`crate::cells`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cells {
    /// Of all cells.
    pub resolution: u8,
    /// Id of the only prop: what is counted.
    pub value: String,
}

impl Cells {
    /// Where the number is in a record.
    pub fn path<'a>(&self, d: &'a Definition) -> Option<&'a str> {
        let prop = d.mapping.props.iter().find(|p| p.id == self.value)?;
        Some(&prop.path)
    }
}

/// What kind of events a source has and how serious one is. The levels are a
/// rule of this program, not a warning of the source.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub kind: EventKind,
    /// Absent: every object is an event of the lowest level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<Severity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    Earthquake,
    Fire,
    Flood,
    Weather,
    Air,
    Infrastructure,
    Internal,
    Storm,
    Volcano,
}

/// Ordered: a later level is more serious.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Info,
    Warning,
    Critical,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Severity {
    /// Id of the prop with a number.
    pub path: String,
    /// From which value on, ascending. An object below the first one, or
    /// without the number, is no event.
    pub steps: Vec<(f64, Level)>,
    /// From this value on it is no event either: the end of the scale, where
    /// a broken instrument stays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub below: Option<f64>,
}

impl EventKind {
    pub const ALL: [Self; 9] = [
        Self::Earthquake,
        Self::Fire,
        Self::Flood,
        Self::Weather,
        Self::Air,
        Self::Infrastructure,
        Self::Internal,
        Self::Storm,
        Self::Volcano,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Earthquake => "earthquake",
            Self::Fire => "fire",
            Self::Flood => "flood",
            Self::Weather => "weather",
            Self::Air => "air",
            Self::Infrastructure => "infrastructure",
            Self::Internal => "internal",
            Self::Storm => "storm",
            Self::Volcano => "volcano",
        }
    }
}

impl Level {
    pub const ALL: [Self; 3] = [Self::Info, Self::Warning, Self::Critical];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Critical => "critical",
        }
    }
}

impl Event {
    /// `None`: the object is no event.
    pub fn level(&self, o: &crate::Object) -> Option<Level> {
        let Some(s) = &self.severity else {
            return Some(Level::Info);
        };
        let value = match o.props.get(&s.path)? {
            serde_json::Value::Number(n) => n.as_f64()?,
            serde_json::Value::String(t) => t.trim().parse().ok()?,
            _ => return None,
        };
        self.level_of(value)
    }

    /// The same for the number itself.
    pub fn level_of(&self, value: f64) -> Option<Level> {
        let Some(s) = &self.severity else {
            return Some(Level::Info);
        };
        if s.below.is_some_and(|end| value >= end) {
            return None;
        }
        let reached = s.steps.iter().take_while(|(from, _)| value >= *from);
        reached.last().map(|(_, level)| *level)
    }
}

/// Official statistics: what the tables have and what is counted from it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Statistics {
    /// One for each address of the request, in the same order.
    pub tables: Vec<Table>,
    #[serde(default)]
    pub derived: Vec<Derived>,
    #[serde(default, skip_serializing_if = "Territories::is_kato")]
    pub territories: Territories,
}

/// Whose values the tables have, and by that what they look like.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Territories {
    /// Regions and districts of Kazakhstan: tables of its Bureau, `xlsx`.
    #[default]
    Kato,
    /// Tables of the World Bank, `csv` in a ZIP; `sheet` is the code of the
    /// indicator.
    Countries,
    /// Regions of all countries: no tables, a file that `jmaps world regions`
    /// makes. An object without a year is a region with its border, one with a
    /// year has the values of it; the category is the country.
    Regions,
}

impl Territories {
    fn is_kato(&self) -> bool {
        *self == Self::Kato
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Table {
    /// Id of the prop the values go to; the prop has the names and the unit.
    pub id: String,
    /// Page of the source for people.
    pub page: String,
    pub sheet: String,
    pub layout: Layout,
    /// Text over or right under the years to take; of a list, the column.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub under: Option<String>,
    /// The row to take, for the layout `across`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row: Option<String>,
    /// Years before are not taken.
    pub from: u16,
    pub period: Period,
    /// After the point, to show.
    #[serde(default)]
    pub decimals: u8,
    /// The regions together are the country; otherwise it is between them.
    #[serde(default)]
    pub total: bool,
    /// What people have to know about the numbers.
    #[serde(default, skip_serializing_if = "Names::is_empty")]
    pub about: Names,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    /// Territories go down, years go right.
    Years,
    /// Territories go right, each with its years.
    Across,
    /// A territory and a year in every row.
    List,
}

/// What the year of a value means.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Period {
    /// On 1 January.
    Start,
    /// The whole year.
    Year,
    /// On 31 December.
    End,
    /// The beginning of the school year.
    School,
    /// The table does not say which part of the year.
    Unknown,
}

/// Counted by us, not by the source: `of × times ÷ per`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Derived {
    pub id: String,
    pub names: Names,
    pub unit: String,
    /// Id of a table.
    pub of: String,
    pub per: Per,
    pub times: f64,
    #[serde(default)]
    pub decimals: u8,
    /// The formula in words.
    pub about: Names,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Per {
    /// Square kilometres inside the border on the map.
    Area,
    /// People on 1 January of the next year; the table `population`.
    PeopleAtEnd,
    /// The mean of both ends of the year.
    PeopleOnAverage,
}

/// Sources of one `group` may each have a record of one event. The records
/// stay apart, as their licenses are; only the map shows the event once. Two
/// records are of one event if they agree in the time, the place and every
/// number of `within`; of two sources the stricter limits count.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SameEvent {
    pub group: String,
    /// The record of the source with the lowest rank stands on the map.
    pub rank: u8,
    pub within_seconds: u32,
    pub within_km: f64,
    /// Id of a prop → how far its values may be apart.
    #[serde(default)]
    pub within: BTreeMap<String, f64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct License {
    /// SPDX identifier or `LicenseRef-…`.
    pub id: String,
    pub attribution: String,
    /// Page with the terms.
    pub url: String,
    #[serde(default)]
    pub store: bool,
    #[serde(default)]
    pub redistribute: bool,
    #[serde(default)]
    pub commercial: bool,
    /// Longer text the license wants to be shown.
    #[serde(default)]
    pub notice: String,
}

impl License {
    /// `{year}` in the texts is the year of the data (UTC), as the terms of
    /// Copernicus want it: old data keeps its year in a new one.
    pub fn date(&mut self, data: i64) {
        let Some(t) = crate::time::utc(data) else {
            return;
        };
        let year = t.year().to_string();
        for s in [&mut self.attribution, &mut self.notice] {
            if s.contains("{year}") {
                *s = s.replace("{year}", &year);
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub format: Format,
    /// One or more addresses of the same format, results are joined.
    /// `{west} {south} {east} {north}`, `{since}` (RFC 3339, now minus `window`),
    /// `{day}` (its date, 2026-12-24), `{key}`.
    /// For `grib2` also `{date}` and `{hour}` of the model run and the `{step}` in hours.
    pub urls: Vec<String>,
    /// Length of `{since}`, for example `30d`.
    #[serde(default)]
    pub window: Option<String>,
    /// Header the key goes to, instead of `{key}` in the address.
    #[serde(default)]
    pub key_header: Option<String>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub paging: Option<Paging>,
    /// The owner of the source wants a contact in `User-Agent`.
    #[serde(default)]
    pub needs_contact: bool,
    /// Limit of the answer after decompression; 100 MB is the most.
    #[serde(default)]
    pub max_bytes: Option<u64>,
    /// The address is a broker that sends by itself, MQTT over WebSocket: it
    /// is listened to for a while, and the last message of every topic is a
    /// record of a JSON list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listen: Option<Listen>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Listen {
    /// A filter of MQTT, for example `sondes/#`.
    pub topic: String,
    /// From the moment the broker has agreed, for example `30s`.
    pub time: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Paging {
    /// Name of the query parameter with the page or the offset.
    pub param: String,
    pub first: u32,
    /// Added for the next page: 1 for page numbers, the page size for offsets.
    pub step: u32,
    pub max_pages: u32,
}

/// Durations are texts like `15m`, `6h`, `30d`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Schedule {
    pub every: String,
    /// Older data is stale.
    pub fresh_for: String,
    /// The administrator cannot ask more often than this.
    pub at_least: String,
}

/// Where the parts of an object are in a record. A path is `a.b.0.c`; for CSV
/// it is the name of a column, for XML names of elements, `@name` an attribute.
/// In a list `[key=value]` takes the first item with that value, for example
/// `values.[type=P2].value`; in a prop `*` takes the texts of all items,
/// `agencies.*.name`. The record of GeoJSON is the whole feature:
/// `id`, `properties.mag`, `geometry.coordinates.2`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Mapping {
    /// Path to the list of records (JSON), the element of a record (XML), or
    /// the name of the table in a ZIP (CSV).
    pub records: Option<String>,
    /// Without it the id is a hash of the position, the time and the name.
    pub id: Option<String>,
    pub lon: Option<String>,
    pub lat: Option<String>,
    /// One text with both, `51.117469,71.428171`: latitude first. Instead of `lon` and `lat`.
    pub lat_lon: Option<String>,
    /// GeoJSON, WKT or WKB, instead of `lon` and `lat`.
    pub geometry: Option<String>,
    /// Address to geocode if there are no coordinates; parts are joined.
    pub address: Vec<String>,
    pub name: Names,
    pub category: Option<String>,
    /// Value in the source → id of ours; without a match the value is dropped to `other`.
    pub category_values: BTreeMap<String, String>,
    /// Paths; two are joined with a space (a date and a time).
    pub observed: Vec<String>,
    /// `rfc3339`, `unix`, `unix_ms`, or a pattern of `strftime` like
    /// `%d.%m.%Y %H:%M`, see [`crate::time`]; UTC unless it has a zone.
    pub observed_format: Option<String>,
    /// After this time the object is gone.
    pub until: Option<String>,
    /// The object is gone so long after `observed`, for example `20m`: what
    /// moves is not there any more when nobody has heard of it since.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gone_after: Option<String>,
    pub props: Vec<Prop>,
    /// What stands in `props` where nothing is known: `-99`, `None`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
    /// Records are kept only if all match: path → allowed values.
    pub only: BTreeMap<String, Vec<String>>,
    /// Of very many, those without a name are kept only from a number on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notable: Option<Notable>,
    /// Lines and outlines lose vertices nearer than so many metres to the line
    /// without them. For sources finer than a map can show.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub simplify: Option<f64>,
    /// Records of the same place at different times: only the newest stays.
    pub latest_by: Option<String>,
    /// Category from a number: for magnitudes and concentrations.
    pub classes: Option<NumberClasses>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Notable {
    pub path: String,
    pub from: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prop {
    pub id: String,
    pub path: String,
    pub names: Names,
    #[serde(default)]
    pub unit: Option<String>,
    /// Multiplied, for units.
    #[serde(default)]
    pub scale: Option<f64>,
    /// The value is found in a code or a whole report, and is told in words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<Code>,
}

/// Parts of an airport weather report. All but `metar_weather`, which reads a
/// list of codes, take the whole report.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Code {
    /// Metres; `10000+` is ten kilometres and more.
    MetarVisibility,
    /// Degrees, `VRB` or `CALM`.
    MetarWindDirection,
    /// Metres per second.
    MetarWindSpeed,
    MetarWindGust,
    /// `-SN BR`.
    MetarWeather,
    /// `SCT040CB OVC100`, `NSC`, `CAVOK`.
    MetarClouds,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NumberClasses {
    pub path: String,
    /// Ascending: the category is the last whose `from` is not above the value.
    pub steps: Vec<(f64, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Category {
    pub id: String,
    pub names: Names,
    #[serde(default)]
    pub color: Option<String>,
    /// Diameter of the mark, CSS pixels.
    #[serde(default)]
    pub size: Option<u16>,
    /// Lines and areas that belong to another object of the source, like the
    /// way of a storm: not counted, and not a mark where they are too small.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub part: bool,
    /// Lines are drawn dashed: what is expected, not what was observed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dashed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LegendEntry {
    pub color: String,
    pub names: Names,
}

/// What the day of a picture means: the first day of what it shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Dated {
    #[default]
    Day,
    Month,
    /// Twelve months from that day.
    Year,
}

impl Dated {
    fn is_day(&self) -> bool {
        *self == Self::Day
    }
}

/// A small pyramid of 256 pixel Mercator tiles, downloaded whole: 1000 tiles
/// at most, see [`crate::formats::wms::most`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Raster {
    pub layer: String,
    #[serde(default)]
    pub style: String,
    pub min_zoom: u8,
    pub max_zoom: u8,
    /// Deeper zooms of a part of the box.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<Detail>,
    /// The same pictures of other instruments, for files: of one day and
    /// place those of `layer` count, then these in their order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<String>,
    /// `2004-08-01`: the day of pictures that do not change, also that of
    /// `{day}` when nobody asks for another one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub day: Option<String>,
    #[serde(default, skip_serializing_if = "Dated::is_day")]
    pub dated: Dated,
    /// First day the source has, for requests of a day.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    /// A day has pictures of some places only. Where a version has none, the
    /// last one before it is shown.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub places: bool,
    /// Versions kept instead of the usual number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep: Option<u32>,
}

impl Raster {
    /// Beginning of [`Raster::day`], seconds since 1970.
    pub fn fixed_day(&self) -> Option<i64> {
        crate::time::day(self.day.as_deref()?)
    }

    pub fn first_day(&self) -> Option<i64> {
        crate::time::day(self.since.as_deref()?)
    }

    /// The last zoom there may be a picture of.
    pub fn deepest(&self) -> u8 {
        self.detail.as_ref().map_or(self.max_zoom, |d| d.max_zoom)
    }

    /// What programs before 1.1 do not know.
    pub fn is_new(&self) -> bool {
        !self.also.is_empty()
            || self.day.is_some()
            || self.since.is_some()
            || self.places
            || self.keep.is_some()
            || !self.dated.is_day()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Detail {
    pub bbox: [f64; 4],
    /// Above that of the pyramid. Zooms the limit has no place for are left out.
    pub max_zoom: u8,
}

/// Fields of a numerical model: one run of it, several times, the box of the
/// source. The files are read by parts, as their index tells.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grid {
    /// Address of the index of a file: JSON lines of ECMWF.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub index: String,
    /// Hours of the day the wanted runs start at, UTC.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<u8>,
    /// So long after its start a run is not asked for.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ready_after: String,
    /// Hours from the start of the run.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<u16>,
    /// Instead of the four above: one answer with one time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now: Option<GridNow>,
    /// So many of them are downloaded unless the administrator wants another
    /// depth; without it, all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hours: Option<u16>,
    pub min_zoom: u8,
    pub max_zoom: u8,
    pub fields: Vec<GridField>,
    pub layers: Vec<GridLayer>,
}

/// JSON with a number for every point of the whole world, `[lon, lat, value]`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GridNow {
    /// Where the list is.
    pub records: String,
    /// Name of the time the model has begun with.
    pub observed: String,
    /// Name of the time the numbers are for.
    pub at: String,
    /// Degrees between the points.
    pub step: f64,
    /// Latitudes, from and to, whose numbers are known to be wrong.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wrong: Vec<[f64; 2]>,
}

impl Grid {
    /// What programs before 1.1 do not know.
    pub fn is_new(&self) -> bool {
        let new = |f: &GridField| {
            f.extra || f.peak || !f.or.is_empty() || f.derived.is_some() || f.params.is_empty()
        };
        self.now.is_some() || self.hours.is_some() || self.fields.iter().any(new)
    }
}

/// What is known in every point.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GridField {
    pub id: String,
    pub names: Names,
    /// After `scale` and `offset`.
    pub unit: String,
    /// Names in the index: one, or the parts of a vector to the east and north.
    #[serde(default)]
    pub params: Vec<String>,
    /// Discipline, category and number of each: another one has another unit.
    #[serde(default)]
    pub codes: Vec<[u8; 3]>,
    /// Other names of the only param at some times: the first one that is
    /// there is taken.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub or: Vec<String>,
    #[serde(default = "one")]
    pub scale: f64,
    #[serde(default)]
    pub offset: f64,
    /// Values are kept as whole numbers of these.
    pub precision: f64,
    /// Summed up from the start of the run; kept as sums between the steps.
    #[serde(default)]
    pub sum: bool,
    /// The most in an interval; the file says in which one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub peak: bool,
    /// Counted by us instead of `params`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub derived: Option<DerivedField>,
    /// Downloaded only if the administrator wants it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub extra: bool,
}

impl GridField {
    /// Numbers in every point.
    pub fn planes(&self) -> usize {
        self.params.len().max(1)
    }

    /// Whether a value is of an interval, not of a moment.
    pub fn lasts(&self) -> bool {
        self.sum || self.peak
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DerivedField {
    /// Ids of fields before this one.
    pub of: Vec<String>,
    pub rule: Rule,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    /// Percent, of the temperature and the dew point in °C, see
    /// [`crate::grid::relative_humidity`].
    RelativeHumidity,
}

fn one() -> f64 {
    1.0
}

/// A layer of the map: a field in colors.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GridLayer {
    /// The layer of the catalogue is `<source>_<id>`.
    pub id: String,
    pub names: Names,
    pub color: String,
    pub icon: String,
    pub field: String,
    /// Lower limit and color, ascending. Of a vector its length counts. If it
    /// is `smooth`, a color may end with its opacity, `#rrggbbaa`.
    pub bands: Vec<(f64, String)>,
    /// The first band has everything below it too; without this nothing is
    /// drawn there.
    #[serde(default)]
    pub open: bool,
    /// The colors flow into each other, and so do the points of the grid. Only
    /// with [`Grid::now`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub smooth: bool,
}
