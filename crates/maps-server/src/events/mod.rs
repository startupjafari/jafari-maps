//! Events: what the sources with an `[event]` in their description say, by
//! kind and level. Nothing is copied: the feed is a view of the installed
//! versions, and only what a rule of an organization has found is kept.

pub mod area;
pub mod brief;
pub mod check;
pub mod letter;
pub mod store;

use crate::App;
use crate::catalog::same::{Peer, Same};
use dataengine::definition::{Event, EventKind, Level, Names};
use dataengine::{Engine, Query, Shape, SourceState};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};

/// An object of a source that is an event.
pub struct Item {
    pub id: String,
    pub level: Level,
    /// When it was observed, else when its version was fetched.
    pub at: i64,
    pub observed: Option<i64>,
    until: Option<i64>,
    pub position: [f64; 2],
    /// The number the level comes from.
    pub value: Option<f64>,
    names: Option<Box<Names>>,
    /// Lines and areas.
    pub shape: Option<Box<Shape>>,
}

impl Item {
    pub fn names(&self) -> Names {
        self.names.as_deref().cloned().unwrap_or_default()
    }
}

pub type Items = Arc<Vec<Item>>;

/// The events of a source as they were last read.
#[derive(Default)]
struct Slot {
    made: Mutex<Option<(String, Items)>>,
    /// Held while they are made: whoever waits would only make the same.
    making: Mutex<()>,
}

/// Events by source, made once for a version: a page asks every few seconds.
#[derive(Default)]
pub struct Cache(Mutex<HashMap<String, Arc<Slot>>>);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// What a source has to be for events: described as such, and with data.
pub fn event(s: &SourceState) -> Option<&Event> {
    s.current.as_ref()?;
    s.definition.event.as_ref()
}

/// Changes with the version and with the rule for the levels.
pub fn version(s: &SourceState) -> String {
    let v = s.current.as_ref().map(|v| (v.version, v.created));
    format!("{:?}", (v, &s.definition.event))
}

/// Where the mark of an object is.
pub fn position(s: &Shape) -> [f64; 2] {
    let line = match s {
        Shape::Point(p) => return *p,
        Shape::LineString(l) => Some(l),
        Shape::MultiLineString(l) => l.iter().max_by_key(|l| l.len()),
        Shape::Polygon(_) | Shape::MultiPolygon(_) => None,
    };
    if let Some(p) = line.and_then(|l| l.get(l.len() / 2)) {
        return *p;
    }
    let [w, s, e, n] = area::bounds(s);
    [(w + e) / 2.0, (s + n) / 2.0]
}

impl Cache {
    /// Blocking. While somebody else reads a new version, the one before it is
    /// the answer.
    pub fn get(&self, engine: &Engine, s: &SourceState) -> dataengine::Result<Items> {
        let id = &s.definition.id;
        let (Some(rule), Some(current)) = (event(s), &s.current) else {
            return Ok(Default::default());
        };
        let key = version(s);
        let slot = lock(&self.0).entry(id.clone()).or_default().clone();
        let made = |any: bool| {
            let m = lock(&slot.made);
            let m = m.as_ref().filter(|(k, _)| any || *k == key);
            m.map(|(_, items)| items.clone())
        };
        if let Some(items) = made(false) {
            return Ok(items);
        }
        let _making = match slot.making.try_lock() {
            Ok(m) => m,
            Err(TryLockError::WouldBlock) => match made(true) {
                Some(items) => return Ok(items),
                None => lock(&slot.making),
            },
            Err(TryLockError::Poisoned(e)) => e.into_inner(),
        };
        if let Some(items) = made(false) {
            return Ok(items);
        }
        let number: Vec<&str> = rule.severity.iter().map(|s| &*s.path).collect();
        let mut items: Vec<Item> = Vec::new();
        engine.sightings(id, &Query::default(), &number, |o| {
            let value = o.numbers.first().copied().flatten();
            let level = match &rule.severity {
                Some(_) => value.and_then(|v| rule.level_of(v)),
                None => Some(Level::Info),
            };
            let Some(level) = level else { return };
            items.push(Item {
                level,
                at: o.observed.unwrap_or(current.fetched),
                observed: o.observed,
                until: o.until,
                position: position(&o.geometry),
                value,
                names: (!o.names.is_empty()).then(|| Box::new(o.names)),
                shape: match o.geometry {
                    Shape::Point(_) => None,
                    s => Some(Box::new(s)),
                },
                id: o.id,
            });
        })?;
        items.shrink_to_fit();
        let items = Arc::new(items);
        // A newer version may have come meanwhile: right for this answer only.
        if engine.source(id).is_ok_and(|now| version(&now) == key) {
            *lock(&slot.made) = Some((key, items.clone()));
        }
        Ok(items)
    }

    /// Forgets the sources that are not there any more.
    pub fn keep(&self, sources: &[Arc<SourceState>]) {
        lock(&self.0).retain(|id, _| {
            let mut s = sources.iter();
            s.any(|s| s.definition.id == *id && event(s).is_some())
        });
    }
}

/// What is asked of the feed.
#[derive(Default)]
pub struct Ask {
    /// West, south, east, north; two for a window over the 180th meridian.
    /// Empty: everywhere.
    pub boxes: Vec<[f64; 4]>,
    /// Empty: all.
    pub kinds: Vec<EventKind>,
    pub since: Option<i64>,
    pub severity: Option<Level>,
}

impl Ask {
    fn takes(&self, i: &Item, now: i64) -> bool {
        let inside = |&[w, s, e, n]: &[f64; 4]| match &i.shape {
            None => {
                let [x, y] = i.position;
                x >= w && x <= e && y >= s && y <= n
            }
            Some(shape) => {
                let b = area::bounds(shape);
                b[0] <= e && w <= b[2] && b[1] <= n && s <= b[3]
            }
        };
        i.until.is_none_or(|t| t > now)
            && self.since.is_none_or(|t| i.at >= t)
            && self.severity.is_none_or(|l| i.level >= l)
            && (self.boxes.is_empty() || self.boxes.iter().any(inside))
    }
}

/// The events of one source that are asked for, without those that another
/// source in the answer tells about.
pub struct Part {
    pub source: Arc<SourceState>,
    pub kind: EventKind,
    items: Items,
    chosen: Vec<u32>,
    pub same: Option<Arc<Same>>,
}

impl Part {
    pub fn items(&self) -> impl ExactSizeIterator<Item = &Item> {
        self.chosen.iter().map(|i| &self.items[*i as usize])
    }
}

/// Blocking. The events of `shown`.
pub fn select(
    app: &App,
    engine: &Engine,
    shown: &[Arc<SourceState>],
    ask: &Ask,
    now: i64,
) -> dataengine::Result<Vec<Part>> {
    let mut parts = Vec::new();
    for s in shown {
        let Some(e) = event(s) else { continue };
        if !ask.kinds.is_empty() && !ask.kinds.contains(&e.kind) {
            continue;
        }
        let items = match app.events.cache.get(engine, s) {
            Ok(i) => i,
            // Removed a moment ago.
            Err(dataengine::Error::NotFound) => continue,
            Err(e) => return Err(e),
        };
        let taken = items.iter().enumerate().filter(|(_, i)| ask.takes(i, now));
        parts.push(Part {
            kind: e.kind,
            chosen: taken.map(|(n, _)| n as u32).collect(),
            source: s.clone(),
            items,
            same: app.same.get(engine, shown, s)?,
        });
    }
    // An event is hidden only behind a record that is in this very answer.
    let peer = |p: &Part| {
        let (id, same) = (&p.source.definition.id, p.same.as_ref()?);
        let shared = p.items().map(|i| &i.id);
        let shared = shared.filter(|o| same.others(id, o).next().is_some());
        Some(Peer {
            source: id.clone(),
            categories: Vec::new(),
            found: Some(shared.cloned().collect::<HashSet<_>>()),
        })
    };
    let peers: Vec<Peer> = parts.iter().filter_map(peer).collect();
    for p in &mut parts {
        if let Some(same) = &p.same {
            let (id, items) = (&p.source.definition.id, &p.items);
            p.chosen
                .retain(|i| !same.repeats(id, &items[*i as usize].id, &peers, now));
        }
    }
    Ok(parts)
}

/// What the server remembers about events between requests.
#[derive(Default)]
pub struct State {
    pub cache: Cache,
    /// Rule and source → events for which there was no room.
    skipped: Mutex<HashMap<(String, String), u64>>,
}

impl State {
    pub fn skipped(&self, watch: &str) -> u64 {
        let all = self.skipped.lock().unwrap_or_else(|e| e.into_inner());
        let own = all.iter().filter(|((w, _), _)| w == watch);
        own.map(|(_, n)| n).sum()
    }
}
