//! The journal of those on duty, and drills. A drill is never an event or an
//! alert: it lives in a table of its own and is marked wherever it is told.

use super::store::{ChannelData, Message};
use super::words::{clock, kind, level, say};
use crate::events::store::{Allowed, Told};
use crate::store::{AuditEvent, Result};
use dataengine::definition::{EventKind, Level};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// What was done. Entries are only added, never changed or taken away.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Deed {
    /// Somebody has taken an alert on.
    Acknowledged,
    Note,
    DrillStarted,
    DrillEnded,
}

impl Deed {
    pub const ALL: [Self; 4] = [
        Self::Acknowledged,
        Self::Note,
        Self::DrillStarted,
        Self::DrillEnded,
    ];
}

/// The encrypted part of an entry.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub text: String,
    /// The event as it was then: the alert may be forgotten earlier.
    pub event: Option<Told>,
    /// Name of the drill.
    pub drill: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub seq: i64,
    pub id: String,
    pub at: i64,
    pub by: String,
    pub deed: Deed,
    pub alert: Option<String>,
    pub drill: Option<String>,
    pub page: Page,
}

/// The encrypted part of a drill: a made-up event.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    pub name: String,
    pub kind: EventKind,
    pub level: Level,
    pub position: [f64; 2],
    pub radius_km: f64,
    pub note: String,
}

#[derive(Clone, Debug)]
pub struct Drill {
    pub id: String,
    pub started: i64,
    pub by: String,
    pub ended: Option<i64>,
    pub scene: Scene,
}

pub trait DutyStore {
    /// The newest first; of alerts only those that `from` allows.
    fn journal(
        &self,
        org: &str,
        from: &Allowed,
        about: Option<&str>,
        before: Option<i64>,
        limit: u32,
    ) -> Result<Vec<Entry>>;
    /// An alert or a drill that is named must be there and be seen by `from`.
    fn journal_add(&self, org: &str, from: &Allowed, e: &Entry, a: AuditEvent) -> Result<()>;
    /// The running ones and the last that have ended.
    fn drills(&self, org: &str, limit: u32) -> Result<Vec<Drill>>;
    /// `quota`: so many may run at a time.
    fn drill_start(&self, org: &str, d: &Drill, quota: u32, a: AuditEvent) -> Result<()>;
    /// One that has ended already stays as it is.
    fn drill_end(&self, org: &str, id: &str, by: &str, now: i64, a: AuditEvent) -> Result<Drill>;
}

/// Marked in the title, in the first and in the last line: a part of a message
/// that is passed on must not be taken for the truth.
pub fn message(c: &ChannelData, d: &Drill) -> Message {
    let lang = &c.lang[..];
    let mark = say(lang, ["ОҚУ-ЖАТТЫҒУ", "УЧЕНИЕ", "DRILL"]);
    let s = &d.scene;
    let title = match d.ended {
        None => format!("{mark}: {}", s.name),
        Some(_) => format!(
            "{mark}: {}: {}",
            say(lang, ["аяқталды", "окончено", "over"]),
            s.name
        ),
    };
    let made_up = say(
        lang,
        [
            "Оқиға ойдан шығарылған. Ешқандай қауіп жоқ.",
            "Событие условное. Настоящей опасности нет.",
            "The event is made up. There is no real danger.",
        ],
    );
    let mut text = vec![made_up.to_owned()];
    if d.ended.is_none() {
        let [lon, lat] = s.position;
        text.push(format!("{}, {}", kind(s.kind, lang), level(s.level, lang)));
        text.push(format!(
            "{lat:.4}, {lon:.4}, {} {}",
            s.radius_km,
            say(lang, ["км", "км", "km"])
        ));
        if !s.note.is_empty() {
            text.push(s.note.clone());
        }
    }
    let at = clock(d.ended.unwrap_or(d.started), c.offset_minutes);
    text.push(format!("{at}, {}", d.by));
    text.push(format!("— {mark} —"));
    Message {
        kind: "drill".into(),
        drill: true,
        title,
        text: text.join("\n"),
        data: json!({
            "drill": true, "id": d.id, "name": s.name, "kind": s.kind, "severity": s.level,
            "position": s.position, "radius_km": s.radius_km,
            "started": crate::api::time(d.started), "ended": d.ended.map(crate::api::time),
        }),
        ..Message::default()
    }
}
