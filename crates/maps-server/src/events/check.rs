//! Compares the rules of organizations with the events, whenever a source has
//! another version or a rule is another one.

use super::area::Region;
use super::store::{Area, Found, Told, Watch};
use super::{Items, event, version};
use crate::App;
use crate::catalog::same::Same;
use crate::shown::{self, effective};
use crate::store::{Reader, Role, StoreError, now};
use dataengine::{Engine, SourceState};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// An event that is older than its rule by more than this makes no alert:
/// a new rule must not begin with a month of old earthquakes.
const BEFORE: i64 = 86_400;
/// Alerts that are over are forgotten after this.
const FORGET: i64 = 365 * 86_400;
/// Everything again after this, also what ended by its own time.
const AGAIN: i64 = 600;
/// What the rules of one organization may take in a round. The rest waits for
/// the next one, those that have waited longest first.
const TURN: Duration = Duration::from_secs(5);

/// What was compared last: rule and source → their versions.
#[derive(Default)]
pub struct Seen {
    done: HashMap<(String, String), (String, i64)>,
    forgot: i64,
}

impl Seen {
    /// When a rule was compared last, with the source that waits longest.
    fn last(&self) -> HashMap<String, i64> {
        let mut out = HashMap::new();
        for ((w, _), (_, at)) in &self.done {
            let t = out.entry(w.clone()).or_insert(*at);
            *t = (*at).min(*t);
        }
        out
    }
}

/// For work of the server itself: who may see an alert is asked when it is
/// shown.
pub const SERVER: Reader = Reader {
    role: Role::Owner,
    user: None,
};

/// Layers of organizations as they are now, for one round.
#[derive(Default)]
struct Layers(HashMap<String, HashMap<String, i64>>);

impl Layers {
    /// When the layer was changed; `None`: there is no such layer.
    fn updated(&mut self, app: &App, org: &str, id: &str) -> Result<Option<i64>, StoreError> {
        if !self.0.contains_key(org) {
            let list = app.store.layers(org, &SERVER)?;
            let list = list.into_iter().map(|l| (l.id, l.updated)).collect();
            self.0.insert(org.to_owned(), list);
        }
        Ok(self.0.get(org).and_then(|l| l.get(id)).copied())
    }
}

fn region(app: &App, org: &str, w: &Watch) -> Result<Region, StoreError> {
    Ok(match &w.rule.area {
        None => Region::Everywhere,
        Some(Area::Polygon { polygon }) => Region::polygon(polygon),
        Some(Area::Layer { layer, radius_km }) => {
            let (_, body) = app.store.layer_get(org, &SERVER, layer)?;
            let shapes = crate::geojson::shapes(&body).map_err(anyhow::Error::from)?;
            Region::near(shapes, *radius_km)
        }
    })
}

fn found(
    w: &Watch,
    region: &Region,
    s: &SourceState,
    items: &Items,
    same: Option<&Same>,
) -> Vec<Found> {
    let Some(e) = event(s) else {
        return Vec::new();
    };
    let id = &s.definition.id;
    let now = now();
    let fits = items.iter().filter(|i| {
        i.level >= w.rule.severity
            && i.until.is_none_or(|t| t > now)
            && region.has(i.position, i.shape.as_deref())
    });
    let mut out: Vec<Found> = fits
        .map(|i| Found {
            object: i.id.clone(),
            same: same
                .into_iter()
                .flat_map(|s| s.others(id, &i.id))
                .map(|m| (m.source.to_string(), m.id.to_string()))
                .collect(),
            level: i.level,
            observed: i.observed,
            event: Told {
                kind: e.kind,
                at: i.at,
                names: i.names(),
                position: i.position,
                value: i.value,
            },
            fresh: i.at >= w.updated - BEFORE,
        })
        .collect();
    // If there is no room for all, the most important ones are told about.
    out.sort_by(|a, b| (b.level, b.event.at, &a.object).cmp(&(a.level, a.event.at, &b.object)));
    out
}

impl App {
    /// Reads new versions before somebody asks: the fires of the world take
    /// longer than a page should wait.
    fn warm(&self, engine: &Engine, state: &shown::State) {
        let public = |s: &&Arc<SourceState>| effective(s, &state.access).is_none();
        let public: Vec<_> = state.sources.iter().filter(public).cloned().collect();
        let sets = [&public, &state.sources];
        let sets = if public.len() == state.sources.len() {
            &sets[..1]
        } else {
            &sets[..]
        };
        for all in sets {
            for s in all.iter().filter(|s| event(s).is_some()) {
                let done = self.events.cache.get(engine, s).map(|_| ());
                let done = done.and_then(|()| self.same.get(engine, all, s).map(|_| ()));
                match done {
                    Ok(()) | Err(dataengine::Error::NotFound) => {}
                    Err(e) => {
                        let source = &s.definition.id;
                        tracing::error!(source, error = %format!("{e:#}"), "cannot read the events");
                    }
                }
            }
        }
    }

    /// One round; blocking. Costs next to nothing when nothing has changed.
    pub fn check_events(&self, seen: &mut Seen) -> anyhow::Result<()> {
        let Some(engine) = &self.engine else {
            return Ok(());
        };
        let state = self.layer_state()?;
        self.events.cache.keep(&state.sources);
        self.warm(engine, &state);
        let mut watches = self.store.watches_on()?;
        let now = now();
        if now - seen.forgot >= AGAIN || now < seen.forgot {
            seen.forgot = now;
            self.store.alerts_forget(now - FORGET)?;
        }
        let live: HashSet<&str> = watches.iter().map(|(_, w)| &w.id[..]).collect();
        seen.done.retain(|(w, _), _| live.contains(&w[..]));
        let mut skipped = self
            .events
            .skipped
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        skipped.retain(|(w, _), _| live.contains(&w[..]));
        drop(skipped);

        let last = seen.last();
        watches.sort_by_key(|(_, w)| last.get(&w.id).copied().unwrap_or(0));
        let mut spent: HashMap<&str, Duration> = HashMap::new();
        let mut layers = Layers::default();
        for (org, w) in &watches {
            let layer = match &w.rule.area {
                Some(Area::Layer { layer, .. }) => match layers.updated(self, org, layer)? {
                    Some(t) => t,
                    // The list of the rules says so; what was told stays.
                    None => continue,
                },
                _ => 0,
            };
            let mut ready: Option<Region> = None;
            // Restricted sources belong to the first organization.
            let visible: Vec<Arc<SourceState>> = state
                .sources
                .iter()
                .filter(|s| {
                    effective(s, &state.access).is_none() || state.first_org() == Some(&org[..])
                })
                .cloned()
                .collect();
            for s in &visible {
                let Some(e) = event(s) else { continue };
                if !w.rule.kinds.is_empty() && !w.rule.kinds.contains(&e.kind) {
                    continue;
                }
                let place = (w.id.clone(), s.definition.id.clone());
                let key = format!("{} {layer} {}", w.updated, version(s));
                let same = |(k, at): &(String, i64)| *k == key && (0..AGAIN).contains(&(now - at));
                if seen.done.get(&place).is_some_and(same) {
                    continue;
                }
                if spent.get(&org[..]).is_some_and(|t| *t >= TURN) {
                    break;
                }
                let start = Instant::now();
                let items = match self.events.cache.get(engine, s) {
                    Ok(i) => i,
                    Err(dataengine::Error::NotFound) => continue,
                    Err(e) => return Err(e.into()),
                };
                let region = match &mut ready {
                    Some(r) => r,
                    none => none.insert(match region(self, org, w) {
                        Ok(r) => r,
                        Err(StoreError::NotFound) => break,
                        Err(e) => return Err(e.into()),
                    }),
                };
                let same = self.same.get(engine, &visible, s)?;
                let found = found(w, region, s, &items, same.as_deref());
                let most = self.config.limits.alerts_per_watch;
                let source = &s.definition.id;
                match self.store.alerts_apply(org, w, source, &found, most, now) {
                    Ok(a) => {
                        if a != Default::default() {
                            tracing::info!(
                                source,
                                opened = a.opened,
                                raised = a.raised,
                                ended = a.ended,
                                skipped = a.skipped,
                                "alerts"
                            );
                        }
                        let all = &self.events.skipped;
                        let mut all = all.lock().unwrap_or_else(|e| e.into_inner());
                        all.insert(place.clone(), a.skipped);
                    }
                    // Changed or removed a moment ago: the next round.
                    Err(StoreError::NotFound) => break,
                    Err(e) => return Err(e.into()),
                }
                seen.done.insert(place, (key, now));
                *spent.entry(org).or_default() += start.elapsed();
            }
        }
        Ok(())
    }
}
