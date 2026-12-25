//! One event in several sources: one mark on the map.
//!
//! The catalogues of earthquakes have different licenses, so their records are
//! kept, packed and exported apart. Only what is shown is put together: the
//! record of the source with the lowest rank stands on the map, the others are
//! told in its card. Nothing is averaged. Which records are of one event is
//! decided over the whole versions of the sources, so it does not depend on a
//! window or a zoom, and without the internet as well as with it. When there is
//! any doubt, every record stays a mark of its own: see [`Same::of`].

use super::listed;
use dataengine::definition::SameEvent;
use dataengine::{Engine, Query, Shape, Sighting, SourceState};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, TryLockError};

/// Comparisons of two records: catalogues of earthquakes need some thousands.
/// A description that puts everything into one second gets no pairs at all.
const MAX_WORK: usize = 5_000_000;
const KEEP: usize = 8;

/// A record of one source in an event.
#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub source: Arc<str>,
    pub id: Arc<str>,
    category: Option<String>,
    until: Option<i64>,
}

/// The events of one group that several sources have.
#[derive(Default, Debug)]
pub struct Same {
    /// The one that stands on the map first.
    events: Vec<Vec<Member>>,
    /// Source → id → event.
    of: HashMap<Arc<str>, HashMap<Arc<str>, usize>>,
}

/// A layer that is on the map: which records of a source it shows.
pub struct Peer {
    pub source: String,
    /// Empty: all.
    pub categories: Vec<String>,
    /// The ids found by the filter by name; `None`: there is no filter.
    pub found: Option<HashSet<String>>,
}

impl Peer {
    fn shows(&self, m: &Member, now: i64) -> bool {
        self.source == *m.source
            && m.until.is_none_or(|t| t > now)
            && (self.categories.is_empty()
                || m.category
                    .as_ref()
                    .is_some_and(|c| self.categories.contains(c)))
            && self.found.as_ref().is_none_or(|f| f.contains(&*m.id))
    }
}

struct Record<'a> {
    source: usize,
    object: &'a Sighting,
    time: i64,
    at: [f64; 2],
}

fn kilometres(a: [f64; 2], b: [f64; 2]) -> f64 {
    let [ax, ay, bx, by] = [a[0], a[1], b[0], b[1]].map(f64::to_radians);
    let h = ((by - ay) / 2.0).sin().powi(2) + ay.cos() * by.cos() * ((bx - ax) / 2.0).sin().powi(2);
    2.0 * 6371.0088 * h.sqrt().min(1.0).asin()
}

/// The numbers any of the rules looks at: [`Sighting::numbers`] has them in
/// this order.
fn props<'a>(rules: impl Iterator<Item = &'a SameEvent>) -> Vec<&'a str> {
    let all: BTreeSet<&str> = rules.flat_map(|r| r.within.keys()).map(|p| &**p).collect();
    all.into_iter().collect()
}

/// Both rules have to be kept; a number that one record does not have is a doubt.
fn agree(props: &[&str], a: (&SameEvent, &Record), b: (&SameEvent, &Record)) -> bool {
    let near = [a.0, b.0].iter().all(|r| {
        a.1.time.abs_diff(b.1.time) <= r.within_seconds.into()
            && kilometres(a.1.at, b.1.at) <= r.within_km
    });
    near && [a.0, b.0].iter().flat_map(|r| &r.within).all(|(p, by)| {
        let at = props.iter().position(|x| x == p);
        let value = |r: &Record| *r.object.numbers.get(at?)?;
        match (value(a.1), value(b.1)) {
            // 4.4 and 2.9 are 1.5 apart, whatever the binary fractions say.
            (Some(x), Some(y)) => (x - y).abs() <= by + 1e-9,
            _ => false,
        }
    })
}

impl Same {
    /// Records that agree are joined. What is joined is one event only if
    /// every source has one record in it and each agrees with each: an
    /// aftershock a few seconds later makes it doubtful whose record is whose,
    /// and then all of them stay apart.
    pub fn of(sources: &[(&str, &SameEvent, &[Sighting])]) -> Self {
        let props = props(sources.iter().map(|s| s.1));
        let mut all: Vec<Record> = Vec::new();
        for (source, (_, _, objects)) in sources.iter().enumerate() {
            all.extend(objects.iter().filter_map(|object| match object.geometry {
                Shape::Point(at) => Some(Record {
                    source,
                    object,
                    time: object.observed?,
                    at,
                }),
                _ => None,
            }));
        }
        all.sort_by(|a, b| (a.time, a.source, &a.object.id).cmp(&(b.time, b.source, &b.object.id)));
        let longest = sources.iter().map(|s| s.1.within_seconds).max();
        let longest = u64::from(longest.unwrap_or(0));
        let mut joined: Vec<usize> = (0..all.len()).collect();
        fn root(joined: &mut [usize], mut i: usize) -> usize {
            while joined[i] != i {
                joined[i] = joined[joined[i]];
                i = joined[i];
            }
            i
        }
        // Only records of neighbouring times and latitudes are compared: a file
        // of a satellite has thousands of the same minute.
        let far = sources.iter().map(|s| s.1.within_km).fold(0.01, f64::max);
        let cell = |r: &Record| {
            let band = r.at[1].to_radians() * 6371.0088 / far;
            (
                r.time.div_euclid(longest.max(1) as i64),
                band.floor() as i64,
            )
        };
        let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (i, r) in all.iter().enumerate() {
            cells.entry(cell(r)).or_default().push(i);
        }
        let mut pairs = Vec::new();
        let mut work = 0;
        for (i, a) in all.iter().enumerate() {
            let (t, band) = cell(a);
            let near = (0..9).filter_map(|n| cells.get(&(t + n / 3 - 1, band + n % 3 - 1)));
            for &j in near.flatten().filter(|j| **j > i) {
                let b = &all[j];
                work += 1;
                if work > MAX_WORK {
                    tracing::warn!(
                        sources = ?sources.iter().map(|s| s.0).collect::<Vec<_>>(),
                        "too many records at the same time: the same events are not looked for"
                    );
                    return Self::default();
                }
                if a.source != b.source
                    && agree(&props, (sources[a.source].1, a), (sources[b.source].1, b))
                {
                    let (x, y) = (root(&mut joined, i), root(&mut joined, j));
                    joined[x.max(y)] = x.min(y);
                    pairs.push(i);
                }
            }
        }
        let mut groups: BTreeMap<usize, (Vec<usize>, usize)> = BTreeMap::new();
        for i in pairs {
            groups.entry(root(&mut joined, i)).or_default().1 += 1;
        }
        for i in 0..all.len() {
            if let Some(g) = groups.get_mut(&root(&mut joined, i)) {
                g.0.push(i);
            }
        }
        let mut out = Self::default();
        let names: Vec<Arc<str>> = sources.iter().map(|s| s.0.into()).collect();
        for (mut records, pairs) in groups.into_values() {
            let n = records.len();
            let from: HashSet<usize> = records.iter().map(|i| all[*i].source).collect();
            if from.len() != n || pairs != n * (n - 1) / 2 {
                continue;
            }
            records.sort_by_key(|i| (sources[all[*i].source].1.rank, sources[all[*i].source].0));
            let members = records.iter().map(|i| {
                let r = &all[*i];
                Member {
                    source: names[r.source].clone(),
                    id: r.object.id.as_str().into(),
                    category: r.object.category.clone(),
                    until: r.object.until,
                }
            });
            let members: Vec<Member> = members.collect();
            for m in &members {
                let ids = out.of.entry(m.source.clone()).or_default();
                ids.insert(m.id.clone(), out.events.len());
            }
            out.events.push(members);
        }
        out
    }

    fn event(&self, source: &str, id: &str) -> Option<&[Member]> {
        Some(&self.events[*self.of.get(source)?.get(id)?])
    }

    /// The other records of the event, in their order.
    pub fn others<'a>(&'a self, source: &'a str, id: &str) -> impl Iterator<Item = &'a Member> {
        let all = self.event(source, id).unwrap_or_default();
        all.iter().filter(move |m| *m.source != *source)
    }

    /// Whether a layer that is on the map shows the event by a record that
    /// goes before this one. What is filtered out there is shown here: an
    /// event is never lost.
    pub fn repeats(&self, source: &str, id: &str, on_map: &[Peer], now: i64) -> bool {
        let all = self.event(source, id).unwrap_or_default();
        all.iter()
            .take_while(|m| *m.source != *source)
            .any(|m| on_map.iter().any(|p| p.shows(m, now)))
    }

    /// How many records of a layer are left to the others.
    pub fn repeated(&self, layer: &Peer, on_map: &[Peer], now: i64) -> u64 {
        let own = self.events.iter().flatten();
        own.filter(|m| layer.shows(m, now) && self.repeats(&m.source, &m.id, on_map, now))
            .count() as u64
    }
}

struct Kept {
    /// Of which sources, whatever their versions.
    of: String,
    /// By what they are made of: people see different sources.
    whole: String,
    same: Arc<Same>,
}

#[derive(Default)]
pub struct Cache {
    kept: Mutex<Vec<Kept>>,
    /// Held while one is made: whoever waits would only make the same.
    making: Mutex<()>,
}

/// Name of the group a source is in, when its records can be compared.
pub fn group(s: &SourceState) -> Option<&str> {
    let rule = s.definition.same_event.as_ref()?;
    (listed(s) && s.current.is_some()).then_some(rule.group.as_str())
}

fn key(s: &SourceState) -> String {
    let v = s.current.as_ref();
    let v = v.map(|v| (v.version, v.created, v.objects));
    format!("{:?}", (&s.definition.id, &s.definition.same_event, v))
}

impl Cache {
    /// The events of the group of `source` among the sources somebody may
    /// see. `None`: there is nothing to compare with. Blocking.
    pub fn get(
        &self,
        engine: &Engine,
        shown: &[Arc<SourceState>],
        source: &SourceState,
    ) -> dataengine::Result<Option<Arc<Same>>> {
        let Some(name) = group(source) else {
            return Ok(None);
        };
        let mut all: Vec<&SourceState> = shown.iter().map(|s| &**s).collect();
        all.retain(|s| group(s) == Some(name));
        all.sort_by_key(|s| &s.definition.id);
        if all.len() < 2 {
            return Ok(None);
        }
        let keys: Vec<String> = all.iter().map(|s| key(s)).collect();
        let whole = keys.join("\n");
        let ids: Vec<&str> = all.iter().map(|s| &*s.definition.id).collect();
        let of = ids.join("\n");
        let lock = || self.kept.lock().unwrap_or_else(|e| e.into_inner());
        let find = |f: &dyn Fn(&Kept) -> bool| {
            let kept = lock();
            kept.iter().rev().find(|k| f(k)).map(|k| k.same.clone())
        };
        if let Some(s) = find(&|k| k.whole == whole) {
            return Ok(Some(s));
        }
        let _making = match self.making.try_lock() {
            Ok(m) => m,
            // A moment ago is good enough while somebody compares the new ones.
            Err(TryLockError::WouldBlock) => match find(&|k| k.of == of) {
                Some(s) => return Ok(Some(s)),
                None => self.making.lock().unwrap_or_else(|e| e.into_inner()),
            },
            Err(TryLockError::Poisoned(e)) => e.into_inner(),
        };
        if let Some(s) = find(&|k| k.whole == whole) {
            return Ok(Some(s));
        }
        let rules = || all.iter().filter_map(|s| s.definition.same_event.as_ref());
        let props = props(rules());
        let mut objects = Vec::new();
        for s in &all {
            // A source of the whole world: only where the others have something.
            let others = all.iter().filter(|o| o.definition.id != s.definition.id);
            let bbox = others.map(|o| o.definition.bbox).reduce(|a, b| {
                [
                    a[0].min(b[0]),
                    a[1].min(b[1]),
                    a[2].max(b[2]),
                    a[3].max(b[3]),
                ]
            });
            // A record at the very edge may have its pair outside.
            let everything = Query {
                bbox: bbox.map(|[w, s, e, n]| [w - 2.0, s - 1.0, e + 2.0, n + 1.0]),
                ..Query::default()
            };
            let mut list = Vec::new();
            engine.sightings(&s.definition.id, &everything, &props, |mut o| {
                o.names.clear();
                list.push(o);
            })?;
            objects.push(list);
        }
        let of_all: Vec<_> = all
            .iter()
            .zip(&objects)
            .filter_map(|(s, o)| {
                let d = &s.definition;
                Some((d.id.as_str(), d.same_event.as_ref()?, o.as_slice()))
            })
            .collect();
        let same = Arc::new(Same::of(&of_all));
        // A new version may have come while they were read: good for this
        // answer, but not to be kept under the old name.
        let still = |(s, k): (&&SourceState, &String)| {
            let now = engine.source(&s.definition.id);
            now.is_ok_and(|now| key(&now) == *k)
        };
        if !all.iter().zip(&keys).all(still) {
            return Ok(Some(same));
        }
        let mut kept = lock();
        // The one before it is no longer asked for, and it may be large.
        kept.retain(|k| k.of != of);
        kept.push(Kept {
            of,
            whole,
            same: same.clone(),
        });
        if kept.len() > KEEP {
            kept.remove(0);
        }
        Ok(Some(same))
    }
}

#[cfg(test)]
mod tests;
