//! Events: what the sources with an `[event]` in their description say, by
//! kind and level. Nothing is copied: the feed is a view of the installed
//! versions, and only what a rule of an organization has found is kept.

pub mod area;
pub mod check;
pub mod store;

use crate::App;
use crate::catalog::same::{Peer, Same};
use dataengine::definition::{Event, EventKind, Level, Names};
use dataengine::{Engine, Query, Shape, SourceState};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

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

/// Events by source, made once for a version: a page asks every few seconds.
#[derive(Default)]
pub struct Cache(Mutex<HashMap<String, (String, Items)>>);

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
    /// Blocking. Also says how many objects were read for it.
    pub fn get(&self, engine: &Engine, s: &SourceState) -> dataengine::Result<(Items, u64)> {
        let id = &s.definition.id;
        let (Some(rule), Some(current)) = (event(s), &s.current) else {
            return Ok(Default::default());
        };
        let key = version(s);
        // Held while it is made: whoever waits would only make the same.
        let mut all = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((k, items)) = all.get(id)
            && *k == key
        {
            return Ok((items.clone(), 0));
        }
        let everything = Query {
            limit: usize::MAX,
            ..Query::default()
        };
        let (objects, read) = engine.query(id, &everything)?;
        let value = |o: &dataengine::Object| {
            let v = o.props.get(&rule.severity.as_ref()?.path)?;
            v.as_f64().or_else(|| v.as_str()?.trim().parse().ok())
        };
        let mut items: Vec<Item> = objects
            .into_iter()
            .filter_map(|o| {
                Some(Item {
                    level: rule.level(&o)?,
                    at: o.observed.unwrap_or(current.fetched),
                    observed: o.observed,
                    until: o.until,
                    position: position(&o.geometry),
                    value: value(&o),
                    names: (!o.names.is_empty()).then(|| Box::new(o.names)),
                    shape: match o.geometry {
                        Shape::Point(_) => None,
                        s => Some(Box::new(s)),
                    },
                    id: o.id,
                })
            })
            .collect();
        items.shrink_to_fit();
        let items = Arc::new(items);
        // A newer version may have come meanwhile: right for this answer only.
        if engine.source(id).is_ok_and(|now| version(&now) == key) {
            all.insert(id.clone(), (key, items.clone()));
        } else {
            all.remove(id);
        }
        Ok((items, read))
    }

    /// Forgets the sources that are not there any more.
    pub fn keep(&self, sources: &[Arc<SourceState>]) {
        let mut all = self.0.lock().unwrap_or_else(|e| e.into_inner());
        all.retain(|id, _| {
            let mut s = sources.iter();
            s.any(|s| s.definition.id == *id && event(s).is_some())
        });
    }
}

/// What is asked of the feed.
#[derive(Default)]
pub struct Ask {
    pub bbox: Option<[f64; 4]>,
    /// Empty: all.
    pub kinds: Vec<EventKind>,
    pub since: Option<i64>,
    pub severity: Option<Level>,
}

impl Ask {
    fn takes(&self, i: &Item, now: i64) -> bool {
        let inside = |[w, s, e, n]: [f64; 4]| match &i.shape {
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
            && self.bbox.is_none_or(inside)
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

/// Blocking. The events of `shown`, and how many objects were read.
pub fn select(
    app: &App,
    engine: &Engine,
    shown: &[Arc<SourceState>],
    ask: &Ask,
    now: i64,
) -> dataengine::Result<(Vec<Part>, u64)> {
    let (mut parts, mut read) = (Vec::new(), 0);
    for s in shown {
        let Some(e) = event(s) else { continue };
        if !ask.kinds.is_empty() && !ask.kinds.contains(&e.kind) {
            continue;
        }
        let (items, n) = match app.events.cache.get(engine, s) {
            Ok(i) => i,
            // Removed a moment ago.
            Err(dataengine::Error::NotFound) => continue,
            Err(e) => return Err(e),
        };
        read += n;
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
    Ok((parts, read))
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
