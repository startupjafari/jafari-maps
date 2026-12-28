//! What is kept about events: the rules of an organization and what they have
//! found. The events themselves stay where they are, in the sources.

use crate::store::{AuditEvent, Result};
use dataengine::definition::{EventKind, Level, Names};
use serde::{Deserialize, Serialize};

/// Whose alerts somebody may see.
pub struct Allowed {
    pub sources: Vec<String>,
    /// Rules around layers that are closed to them.
    pub hidden: Vec<String>,
}

/// Where a rule looks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Area {
    /// One ring, longitude first; closed by itself.
    Polygon { polygon: Vec<[f64; 2]> },
    /// Around the objects of a layer of the organization.
    Layer { layer: String, radius_km: f64 },
}

/// The encrypted part of a rule: it tells what somebody cares about.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub name: String,
    /// Empty: all.
    pub kinds: Vec<EventKind>,
    /// This level and above.
    pub severity: Level,
    /// `None`: everywhere.
    pub area: Option<Area>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Watch {
    pub id: String,
    /// Login of whoever made it.
    pub author: Option<String>,
    pub enabled: bool,
    pub created: i64,
    /// Older events than this, by more than a day, are not told about.
    pub updated: i64,
    pub rule: Rule,
}

/// The event as it was when it was last seen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Told {
    pub kind: EventKind,
    pub at: i64,
    pub names: Names,
    pub position: [f64; 2],
    pub value: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct Alert {
    /// Order of the list.
    pub seq: i64,
    pub id: String,
    pub watch: String,
    pub source: String,
    pub object: String,
    pub level: Level,
    pub observed: Option<i64>,
    pub event: Told,
    pub opened: i64,
    /// When the level last rose; takes the acknowledgement back.
    pub raised: Option<i64>,
    /// The source does not have it any more, or it does not fit the rule.
    pub ended: Option<i64>,
    pub acked: Option<(i64, String)>,
}

/// An event of the present version of a source that fits a rule.
#[derive(Clone, Debug)]
pub struct Found {
    pub object: String,
    /// The same event in other sources: source and id.
    pub same: Vec<(String, String)>,
    pub level: Level,
    pub observed: Option<i64>,
    pub event: Told,
    /// Late enough for a new alert.
    pub fresh: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    pub opened: u64,
    pub raised: u64,
    pub ended: u64,
    /// Not recorded: the rule has too many alerts already.
    pub skipped: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertState {
    /// Nobody has acknowledged it yet, ended or not.
    Open,
    Acknowledged,
    All,
}

/// Whether an organization collects tracks, and for how long.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct TrackSettings {
    pub enabled: bool,
    pub days: u32,
}

impl Default for TrackSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            days: 30,
        }
    }
}

/// When somebody wants a brief, and of what. Encrypted: it tells what they
/// care about and where they live.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BriefPlan {
    /// By the clock of the person, 0 to 23.
    pub hour: u8,
    /// East of UTC. The server has no list of time zones: the page tells the
    /// new one when the clocks there have changed.
    pub offset_minutes: i32,
    /// What the page calls the zone, `Asia/Almaty`; only shown.
    pub zone: String,
    /// The saved places.
    pub places: bool,
    /// Layers of the organization.
    pub layers: Vec<String>,
    /// Also as a letter to the address the person has given.
    #[serde(default)]
    pub mail: bool,
    /// Of the letter.
    #[serde(default = "russian")]
    pub lang: String,
}

pub fn russian() -> String {
    "ru".into()
}

/// What was near the places on one day.
#[derive(Clone, Debug)]
pub struct Brief {
    /// By the clock of the person, `2026-12-27`.
    pub day: String,
    pub created: i64,
    pub body: serde_json::Value,
}

/// The rules of [`crate::store::Store`] hold here too: every query is
/// restricted by the organization, and changes come with their audit event.
pub trait EventStore {
    fn watches(&self, org: &str) -> Result<Vec<Watch>>;
    /// Those that are on, of all organizations, for the server itself.
    fn watches_on(&self) -> Result<Vec<(String, Watch)>>;
    fn watch_create(&self, org: &str, w: &Watch, quota: u32, e: AuditEvent) -> Result<()>;
    fn watch_update(&self, org: &str, w: &Watch, e: AuditEvent) -> Result<()>;
    /// Its alerts go with it.
    fn watch_delete(&self, org: &str, id: &str, e: AuditEvent) -> Result<()>;

    /// Newest first, only of `sources`.
    /// Of the sources and rules in `from`.
    fn alerts(
        &self,
        org: &str,
        from: &Allowed,
        state: AlertState,
        before: Option<i64>,
        limit: u32,
    ) -> Result<Vec<Alert>>;
    /// How many nobody has acknowledged.
    fn alerts_open(&self, org: &str, from: &Allowed) -> Result<u64>;
    /// The first acknowledgement stays: a second one changes nothing.
    fn alert_ack(
        &self,
        org: &str,
        from: &Allowed,
        id: &str,
        by: &str,
        e: AuditEvent,
    ) -> Result<Alert>;
    /// Compares what fits `watch` in the present version of `source` with
    /// what is known. `found` has the most important first; at most `most`
    /// alerts of a rule are active.
    fn alerts_apply(
        &self,
        org: &str,
        watch: &Watch,
        source: &str,
        found: &[Found],
        most: u64,
        now: i64,
    ) -> Result<Applied>;
    /// Forgets what ended before.
    fn alerts_forget(&self, before: i64) -> Result<u64>;

    fn track_settings(&self, org: &str) -> Result<TrackSettings>;
    fn track_settings_all(&self) -> Result<Vec<(String, TrackSettings)>>;
    fn track_settings_set(&self, org: &str, s: TrackSettings, e: AuditEvent) -> Result<()>;

    /// Of this person only; nobody else can ask for it, not even an owner.
    fn brief_plan(&self, org: &str, user: &str) -> Result<Option<BriefPlan>>;
    /// Creates or replaces. `next`: when the first one is made.
    fn brief_plan_set(
        &self,
        org: &str,
        user: &str,
        plan: &BriefPlan,
        next: i64,
        e: AuditEvent,
    ) -> Result<()>;
    /// All briefs of the person go with it.
    fn brief_plan_delete(&self, org: &str, user: &str, e: AuditEvent) -> Result<()>;
    /// Organization, person and plan of those whose hour has come.
    fn brief_plans_due(&self, now: i64) -> Result<Vec<(String, String, BriefPlan)>>;
    /// Keeps the brief, in place of another one of that day, and the next hour.
    /// Nothing when the plan was removed meanwhile.
    fn brief_done(&self, org: &str, user: &str, next: i64, b: Option<&Brief>) -> Result<()>;
    /// Day and time of each, newest first.
    fn briefs(&self, org: &str, user: &str) -> Result<Vec<(String, i64)>>;
    fn brief(&self, org: &str, user: &str, day: &str) -> Result<Brief>;
    /// Removes those made before.
    fn briefs_forget(&self, before: i64) -> Result<()>;
}
