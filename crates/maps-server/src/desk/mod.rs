//! What an organization decides about Jafari Nano: who may ask about what,
//! named lists of requests, and a journal of how well it answers.

pub mod bot;
pub mod reply;
pub mod store;
pub mod words;

use crate::App;
use crate::auth::Principal;
use crate::error::{ApiError, ApiResult};
use crate::outbox::store::{Channel, Target};
use crate::store::{Role, StoreError, now};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Texts of requests are kept so long, days.
pub const KEEP_DAYS: i64 = 30;
const DAY: i64 = 86_400;

/// Kinds of requests with data of the server behind them. What the page does
/// alone needs no permission: it shows nothing that is not there already.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Skill {
    Model,
    Voice,
    Devices,
    Sites,
    Cells,
    Events,
    Routes,
    Commands,
}

impl Skill {
    pub const ALL: [Self; 8] = [
        Self::Model,
        Self::Voice,
        Self::Devices,
        Self::Sites,
        Self::Cells,
        Self::Events,
        Self::Routes,
        Self::Commands,
    ];

    /// The kind of a route, by the template of its path.
    pub fn of(path: &str) -> Option<Self> {
        let p = path.strip_prefix("/api/v1/")?;
        Some(match p {
            "assistant/plan" | "assistant/answer" | "assistant/know" => Self::Model,
            "voice/speak" | "voice/listen" => Self::Voice,
            "tracks/latest" | "tracks/{device}" => Self::Devices,
            "analytics/sites" => Self::Sites,
            "analytics/hexes" => Self::Cells,
            "route" | "matrix" => Self::Routes,
            _ if p == "events" || p.starts_with("events/") => Self::Events,
            _ if p.starts_with("assistant/commands") => Self::Commands,
            _ => return None,
        })
    }
}

/// Who may ask; every next one includes less people.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Who {
    Everybody,
    Viewer,
    Editor,
    Admin,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    /// Texts of requests that were not understood or were rated are kept.
    pub journal: bool,
    /// What is missing is open to everybody who may see the map.
    pub skills: BTreeMap<Skill, Who>,
    /// Channels of Telegram in whose chats Jafari Nano answers.
    pub telegram: Vec<String>,
}

impl Rules {
    pub fn allows(&self, skill: Skill, role: Option<Role>) -> bool {
        let who = match role {
            None => Who::Everybody,
            Some(Role::Viewer) => Who::Viewer,
            Some(Role::Editor) => Who::Editor,
            Some(Role::Admin | Role::Owner) => Who::Admin,
        };
        self.skills.get(&skill).is_none_or(|w| who >= *w)
    }
}

/// Another process may have changed them.
const FRESH: Duration = Duration::from_secs(10);

type Known = HashMap<Option<String>, (Instant, Arc<Rules>)>;

/// Rules of organizations; without one, those of the first: the common map
/// is its own.
#[derive(Default)]
pub struct Cache(Mutex<Known>);

impl Cache {
    fn get(&self, org: Option<&str>) -> Option<Arc<Rules>> {
        let known = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let (at, rules) = known.get(&org.map(str::to_owned))?;
        (at.elapsed() < FRESH).then(|| rules.clone())
    }
    fn put(&self, org: Option<String>, rules: Arc<Rules>) {
        let mut known = self.0.lock().unwrap_or_else(|e| e.into_inner());
        known.insert(org, (Instant::now(), rules));
    }
    pub fn clear(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

fn fact(org: &str) -> String {
    format!("nano.rules {org}")
}

impl App {
    /// Blocking.
    pub fn write_rules(&self, org: &str, rules: &Rules) -> Result<(), StoreError> {
        let text = serde_json::to_string(rules).map_err(anyhow::Error::from)?;
        self.store.fact_set(&fact(org), &text)?;
        self.rules.clear();
        Ok(())
    }

    pub async fn rules_for(&self, p: &Principal) -> ApiResult<Arc<Rules>> {
        self.rules_of(match p {
            Principal::Anonymous => None,
            _ => Some(p.org()?),
        })
        .await
    }

    pub async fn rules_of(&self, org: Option<&str>) -> ApiResult<Arc<Rules>> {
        let org = org.map(str::to_owned);
        if let Some(r) = self.rules.get(org.as_deref()) {
            return Ok(r);
        }
        let key = org.clone();
        let text = self.db(move |s| {
            let org = match org {
                Some(o) => Some(o),
                None => s.first_org()?,
            };
            Ok(org.map(|o| s.fact(&fact(&o))).transpose()?.flatten())
        });
        // Damaged rules must not open what was closed: nobody gets in.
        let rules = match text.await? {
            Some(t) => serde_json::from_str(&t).map_err(ApiError::internal)?,
            None => Rules::default(),
        };
        let rules = Arc::new(rules);
        self.rules.put(key, rules.clone());
        Ok(rules)
    }

    /// Channels in whose chats Jafari Nano answers: one that is on, and that
    /// the administrator has allowed besides.
    async fn bots(&self) -> ApiResult<Vec<(String, Channel)>> {
        let mut on = Vec::new();
        for (org, c) in self.db(|s| s.channels_on()).await? {
            let telegram = matches!(c.data.to, Target::Telegram(_));
            if telegram && self.rules_of(Some(&org)).await?.telegram.contains(&c.id) {
                on.push((org, c));
            }
        }
        Ok(on)
    }

    /// Whether the organization has left this kind of requests to whoever
    /// asks. A key is not asked: what it may do is written in its scopes.
    pub async fn check_skill(&self, p: &Principal, path: &str) -> ApiResult<()> {
        let Some(skill) = Skill::of(path) else {
            return Ok(());
        };
        let role = match p {
            Principal::Key(_) => return Ok(()),
            Principal::User { account, .. } => Some(account.user.role),
            Principal::Anonymous => None,
        };
        if self.rules_for(p).await?.allows(skill, role) {
            return Ok(());
        }
        Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "skill_closed",
            "the organization has closed this kind of requests to your role",
        ))
    }

    /// Blocking: forgets old entries of the journal.
    pub fn sweep_journal(&self) -> Result<(), StoreError> {
        self.store.desk_journal_forget(now() - KEEP_DAYS * DAY)
    }
}

/// The day, so that a rating does not tell when somebody was at the map.
pub fn day(t: i64) -> i64 {
    t.div_euclid(DAY) * DAY
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_closes_a_skill_from_below() {
        let rules: Rules =
            serde_json::from_str(r#"{"skills":{"devices":"editor","model":"viewer"}}"#).unwrap();
        assert!(!rules.journal);
        assert!(!rules.allows(Skill::Devices, Some(Role::Viewer)));
        assert!(rules.allows(Skill::Devices, Some(Role::Editor)));
        assert!(rules.allows(Skill::Devices, Some(Role::Owner)));
        assert!(!rules.allows(Skill::Model, None));
        assert!(rules.allows(Skill::Model, Some(Role::Viewer)));
        assert!(rules.allows(Skill::Events, None));
    }

    #[test]
    fn every_skill_has_a_route() {
        let has = |s| {
            let of = |r: &crate::routes::Route| Skill::of(r.path) == Some(s);
            crate::routes::routes().iter().any(of)
        };
        for s in Skill::ALL {
            assert!(has(s), "{s:?}");
        }
        assert_eq!(Skill::of("/api/v1/tracks/settings"), None);
    }
}
