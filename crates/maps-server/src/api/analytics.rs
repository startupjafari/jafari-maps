//! Objects and people by hexagons: who may count what, and what is kept.

use super::catalog::{
    Asked, MAX_CATEGORIES, MAX_LAYERS, Maps, Together, WANTED, maps, matching, source_of, word,
    words,
};
use super::geo::corrupted;
use super::statistics::Answer;
use crate::App;
use crate::analytics::{
    Bounds, Frame, MAX_CELLS, Packed, People, Tally, resolution_at, short, sound,
};
use crate::auth::{Ip, Principal, Toll};
use crate::catalog::table::LAYERS;
use crate::catalog::{self, Matching};
use crate::error::{ApiError, ApiResult, Body};
use crate::shown::Shown;
use crate::store::now;
use axum::Extension;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use dataengine::{Definition, SourceState};
use geocore::mercator::WorldPoint;
use hexgrid::{Cell, FINEST};
use routing::Cancel;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};

/// Changes with the form of the answer.
const FORMAT: &str = "hexes 1";
/// Bytes of the answers that are kept.
const KEPT: usize = 32 << 20;
/// Objects of the map that cost as much as one heavy request.
const WORK: f64 = 1e6;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Measure {
    #[default]
    Count,
    /// Objects on a square kilometre.
    Density,
    /// Objects for a thousand people.
    PerThousand,
    Population,
    /// People on a square kilometre.
    PopulationDensity,
}

impl Measure {
    fn unit(self) -> &'static str {
        match self {
            Self::Count => "count",
            Self::Density => "per_km2",
            Self::PerThousand => "per_1000_people",
            Self::Population => "people",
            Self::PopulationDensity => "people_per_km2",
        }
    }

    fn objects(self) -> bool {
        !matches!(self, Self::Population | Self::PopulationDensity)
    }

    fn people(self) -> bool {
        !matches!(self, Self::Count | Self::Density)
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Resolution {
    Fixed(u8),
    Word(String),
}

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
struct Layer {
    id: String,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    q: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    dataset: Option<String>,
    bbox: Bounds,
    resolution: Option<Resolution>,
    zoom: Option<f64>,
    #[serde(default)]
    measure: Measure,
    #[serde(default)]
    layers: Vec<Layer>,
}

/// What is asked, checked.
struct Task {
    dataset: Option<String>,
    bbox: Bounds,
    resolution: u8,
    measure: Measure,
    layers: Vec<Layer>,
    words: Vec<Vec<String>>,
}

impl Request {
    fn check(mut self) -> ApiResult<Task> {
        let bad = |what: &str| Err(ApiError::bad_request(what));
        if !sound(self.bbox) {
            return bad("bbox is [west, south, east, north]");
        }
        let resolution = match (&self.resolution, self.zoom) {
            (Some(Resolution::Fixed(r)), _) if *r <= FINEST => *r,
            (Some(Resolution::Word(w)), Some(z)) if w == "auto" && (0.0..=24.0).contains(&z) => {
                resolution_at(z)
            }
            (None, Some(z)) if (0.0..=24.0).contains(&z) => resolution_at(z),
            _ => return bad("resolution is 0 to 15, or auto with a zoom of 0 to 24"),
        };
        if self.measure.objects() {
            let ids: HashSet<&str> = self.layers.iter().map(|l| &*l.id).collect();
            let ok = |l: &Layer| {
                word(&l.id)
                    && l.categories.len() <= MAX_CATEGORIES
                    && l.categories.iter().all(|c| word(c))
                    && l.q.chars().count() <= 200
            };
            if !(1..=MAX_LAYERS).contains(&self.layers.len())
                || ids.len() != self.layers.len()
                || !self.layers.iter().all(ok)
            {
                return bad("layers is 1 to 12 different {id, categories, q}");
            }
        } else {
            self.layers.clear();
        }
        Ok(Task {
            words: self.layers.iter().map(|l| words(&l.q)).collect(),
            dataset: self.dataset,
            bbox: self.bbox,
            resolution,
            measure: self.measure,
            layers: self.layers,
        })
    }
}

/// People by the sources they are from.
type Known = (String, Arc<People>);

#[derive(Default)]
pub struct Cache {
    /// The newest at the end.
    answers: Mutex<Vec<(String, Arc<Answer>)>>,
    /// Somebody may see one source and somebody else two.
    people: Mutex<Vec<Known>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Cache {
    fn get(&self, key: &str) -> Option<Arc<Answer>> {
        let mut all = lock(&self.answers);
        let i = all.iter().position(|a| a.0 == key)?;
        let one = all.remove(i);
        let out = one.1.clone();
        all.push(one);
        Some(out)
    }

    fn put(&self, key: String, a: Arc<Answer>) {
        let mut all = lock(&self.answers);
        all.retain(|k| k.0 != key);
        all.push((key, a));
        let mut bytes: usize = all.iter().map(|a| a.1.bytes()).sum();
        while bytes > KEPT {
            bytes -= all.remove(0).1.bytes();
        }
    }
}

/// The layer of population of a source: its objects are cells of H3 with the
/// number of people. Any such source will do, also one of the administrator.
pub(super) fn counts_people(s: &SourceState) -> bool {
    let d = &s.definition;
    d.theme == "population"
        && s.current.is_some()
        && d.grid.is_none()
        && d.mapping.props.iter().any(|p| p.id == "population")
}

/// Everything that changes with a source.
fn state(s: &SourceState) -> ApiResult<String> {
    let v = serde_json::to_vec(&(&s.definition, &s.current)).map_err(ApiError::internal)?;
    Ok(blake3::hash(&v).to_hex().to_string())
}

/// Which of the sources count in a window: of the packed ones only the finest
/// that has all of it, or else the finest that has some.
pub(super) fn counting(all: Vec<&Arc<SourceState>>, window: Bounds) -> Vec<&Arc<SourceState>> {
    let [w, s, e, n] = window;
    let rank = |d: &Definition| {
        let [west, south, east, north] = d.bbox;
        let turned = e < w;
        let across = match turned {
            true => west <= -180.0 && east >= 180.0,
            false => west <= w && e <= east,
        };
        let whole = across && south <= s && n <= north;
        let some = south <= n && s <= north && (turned || west <= e && w <= east);
        let resolution = d.cells.as_ref().map(|c| c.resolution);
        (whole, some, resolution)
    };
    let packed = all.iter().filter(|s| s.definition.cells.is_some());
    let best = packed.max_by_key(|s| rank(&s.definition));
    let best = best.map(|s| s.definition.id.clone());
    let mut all = all;
    all.retain(|s| s.definition.cells.is_none() || Some(&s.definition.id) == best.as_ref());
    all
}

/// Blocking. Reads packed cells before anybody asks for them: millions of them
/// take a second. What is read already costs nothing.
pub fn prepare(app: &App) {
    if app.engine.is_none() {
        return;
    }
    let done = app.layer_state().map_err(ApiError::from).and_then(|s| {
        let all: Vec<_> = s.sources.iter().filter(|s| counts_people(s)).collect();
        let packed = |s: &&Arc<SourceState>| s.definition.cells.is_some();
        if !all.iter().any(packed) {
            return Ok(());
        }
        people(app, &counting(all, [-180.0, -90.0, 180.0, 90.0]), None).map(drop)
    });
    if let Err(e) = done {
        tracing::warn!(code = e.code, "people are not counted in advance");
    }
}

/// Blocking. The cells are read once for a version of the sources.
pub(super) fn people(
    app: &App,
    sources: &[&Arc<SourceState>],
    toll: Option<&Toll>,
) -> ApiResult<Arc<People>> {
    let key = sources
        .iter()
        .map(|s| state(s))
        .collect::<ApiResult<Vec<_>>>()?;
    let key = key.join(" ");
    // Whoever asks meanwhile needs the same.
    let mut kept = lock(&app.analytics.people);
    if let Some(p) = kept.iter().find(|p| p.0 == key) {
        return Ok(p.1.clone());
    }
    let mut all = Vec::new();
    let mut fine: Option<Box<dyn Packed>> = None;
    let mut others = Vec::new();
    for s in sources {
        if s.definition.cells.is_some() {
            match app.engine()?.cells(&s.definition.id) {
                Ok(c) => fine = c.map(|c| Box::new(c) as _),
                Err(dataengine::Error::NotFound) => {}
                Err(e) => return Err(ApiError::internal(e)),
            }
            continue;
        }
        let everything = dataengine::Query {
            limit: usize::MAX,
            ..Default::default()
        };
        let found = app.engine()?.query(&s.definition.id, &everything);
        let objects = match found {
            Ok((o, _)) => o,
            // Removed a moment ago.
            Err(dataengine::Error::NotFound) => continue,
            Err(e) => return Err(ApiError::internal(e)),
        };
        if let Some(t) = toll {
            t.pay_objects(app, objects.len() as u64);
        }
        let before = all.len();
        all.extend(objects.iter().filter_map(|o| {
            let n = o.props.get("population")?.as_f64()?;
            Some((Cell::parse(&o.id)?, n))
        }));
        let finest = all[before..].iter().map(|c| c.0.resolution()).max();
        others.push((s.definition.id.clone(), finest));
    }
    let packed = fine.as_ref().map(|f| f.resolution());
    let mut p = People::new(all, fine).map_err(ApiError::internal)?;
    if packed.is_some() {
        // Those whose people are all in the packed one.
        let (fine, coarse) = (p.takes_fine(), p.takes_coarse());
        let idle = others.into_iter().filter(|o| match o.1 < packed {
            true => !coarse,
            false => !fine,
        });
        p.idle = idle.map(|o| o.0).collect();
    }
    let p = Arc::new(p);
    if kept.len() > 1 {
        kept.remove(0);
    }
    kept.push((key, p.clone()));
    Ok(p)
}

/// Fields of a model have none, and packed cells are people, not objects.
fn has_objects(d: &Definition) -> bool {
    d.grid.is_none() && d.cells.is_none()
}

fn on_map(shown: &Shown, id: &str) -> bool {
    source_of(shown, id).is_none()
}

/// The datasets of the map around the window: a cell on its edge may reach
/// into the next country.
fn around(app: &App, t: &Task, frame: &Frame) -> ApiResult<Maps> {
    let mut out: Option<Maps> = None;
    for b in &frame.boxes {
        let more = maps(app, t.dataset.as_deref(), Some(*b))?;
        match &mut out {
            None => out = Some(more),
            Some(m) => {
                for d in more.list {
                    if m.list.iter().all(|o| !Arc::ptr_eq(o, &d)) {
                        m.list.push(d);
                    }
                }
            }
        }
    }
    out.ok_or_else(|| ApiError::internal("a window without boxes"))
}

struct Counted {
    cells: Vec<(Cell, u64)>,
    /// Of every layer that is there; an object of two layers is in both.
    layers: Vec<(String, u64)>,
    /// Of the map and of the sources that were read.
    sources: BTreeMap<String, Value>,
    /// Some countries are not ready yet.
    partial: bool,
    truncated: bool,
}

struct Work<'a> {
    app: &'a App,
    shown: &'a Shown,
    task: &'a Task,
    toll: &'a Toll,
    cancel: &'a Cancel,
}

impl Work<'_> {
    /// Objects by cells, or the resolution to try: this one has more cells
    /// than an answer may have.
    fn count(&self, resolution: u8) -> ApiResult<Result<Counted, u8>> {
        let (app, task) = (self.app, self.task);
        let frame = Frame::new(task.bbox, resolution);
        let mut tally = Tally::new(&frame, resolution);
        let mut out = Counted {
            cells: Vec::new(),
            layers: Vec::new(),
            sources: BTreeMap::new(),
            partial: false,
            truncated: false,
        };
        let of_map = task.layers.iter().any(|l| on_map(self.shown, &l.id));
        let maps = match of_map {
            true => around(app, task, &frame)?,
            false => Maps {
                far: 0,
                list: Vec::new(),
                world: None,
            },
        };
        let waiting = maps.wait(app, WANTED);
        let ready: Vec<_> = maps.ready().collect();
        if ready.is_empty() && waiting > 0 {
            return Err(ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "preparing",
                "the layers of the map are not ready",
            )
            .retry(5));
        }
        out.partial = waiting > 0;
        let asked = task.layers.iter().zip(&task.words);
        let asked: Vec<Asked> = asked.map(|(l, q)| (&l.id, &l.categories, &q[..])).collect();
        let together = match Together::of(app, self.shown, &asked, &[]) {
            Ok(t) => t,
            Err(dataengine::Error::NotFound) => Together::default(),
            Err(e) => return Err(ApiError::internal(e)),
        };
        self.toll.pay_objects(app, together.read);
        // Objects that are counted already, if several layers may have them:
        // by dataset a bit for each, and by source their ids.
        let several = asked.len() > 1;
        let mut bits: Vec<Vec<u64>> = vec![Vec::new(); ready.len()];
        let mut ids: HashMap<&str, HashSet<Box<str>>> = HashMap::new();
        let mut names: HashMap<&[String], Vec<Matching>> = HashMap::new();
        for (_, _, q) in &asked {
            if !names.contains_key(q) {
                names.insert(*q, matching(&ready, q)?);
            }
        }
        let (mut seen, mut stopped) = (0u64, false);
        for (id, categories, q) in asked {
            let mut total = 0;
            let theme = self.shown.themes.iter().find(|t| t.id == *id);
            match source_of(self.shown, id) {
                None => {
                    let parts = maps.parts(&ready, &names[q], id, theme.map(|t| &**t));
                    if parts.is_empty() {
                        continue;
                    }
                    for (d, part) in parts.iter().enumerate() {
                        let damaged = |e| corrupted(ready[d].0, "layer index", e);
                        let c = part.index.columns().map_err(damaged)?;
                        if several {
                            bits[d].resize(c.ids.len().div_ceil(64), 0);
                        }
                        for n in 0..frame.boxes.len() {
                            part.each(&c, categories, frame.grown(n), |i, _, at| {
                                seen += 1;
                                stopped |= seen % 4096 == 0 && self.cancel.is_cancelled();
                                if stopped {
                                    return;
                                }
                                let Some(cell) = tally.find(n, at, at.to_coord()) else {
                                    return;
                                };
                                total += 1;
                                let bit = 1u64 << (i % 64);
                                match bits[d].get_mut(i / 64) {
                                    Some(b) if *b & bit != 0 => return,
                                    Some(b) => *b |= bit,
                                    None => {}
                                }
                                tally.add(cell);
                            });
                        }
                        let stamp = &ready[d].0.manifest;
                        let osm = stamp.sources.iter().find(|s| s.id == "osm");
                        older(&mut out.sources, "osm", osm.and_then(|s| s.timestamp));
                    }
                }
                Some((source, only)) => {
                    let mut all = self.shown.sources.iter();
                    let found = all.find(|s| s.definition.id == source);
                    let (Some(s), Some(engine)) = (found, &app.engine) else {
                        continue; // hidden, unknown
                    };
                    let Some(v) = s.current.as_ref().filter(|_| has_objects(&s.definition)) else {
                        continue; // without objects
                    };
                    let (on_map, same, now) = (&together.on_map, together.same.get(source), now());
                    if let Some(categories) = catalog::chosen(only, categories) {
                        for (n, b) in frame.boxes.iter().enumerate() {
                            let found =
                                catalog::source_places(engine, source, *b, categories.clone(), q);
                            let (places, read) = match found {
                                Ok(p) => p,
                                Err(dataengine::Error::NotFound) => break,
                                Err(e) => return Err(ApiError::internal(e)),
                            };
                            self.toll.pay_objects(app, read);
                            out.truncated |= places.len() as u64 != read;
                            for p in places {
                                let at = catalog::middle(&p);
                                let world = WorldPoint::from_coord(at);
                                let Some(cell) = tally.find(n, world, at) else {
                                    continue;
                                };
                                if same.is_some_and(|s| s.repeats(source, &p.id, on_map, now)) {
                                    continue;
                                }
                                total += 1;
                                if several && !ids.entry(source).or_default().insert(p.id) {
                                    continue;
                                }
                                tally.add(cell);
                            }
                        }
                    }
                    let at = v.observed.unwrap_or(v.fetched);
                    older(&mut out.sources, source, Some(at));
                }
            }
            if self.cancel.is_cancelled() {
                return Err(ApiError::internal("nobody waits for the cells"));
            }
            out.layers.push((id.clone(), total));
        }
        self.toll.pay(app, seen as f64 / WORK);
        Ok(match tally.too_many() {
            Some(coarser) => Err(coarser),
            None => {
                out.cells = tally.finish();
                Ok(out)
            }
        })
    }

    /// The answer, and whether it is a complete one.
    fn answer(
        &self,
        people: Option<(Arc<People>, &[&Arc<SourceState>])>,
    ) -> ApiResult<(Value, bool)> {
        let task = self.task;
        let mut sources = BTreeMap::new();
        let used = people.iter().flat_map(|(p, all)| {
            let idle = |s: &&&Arc<SourceState>| p.idle.contains(&s.definition.id);
            all.iter().filter(move |s| !idle(s))
        });
        for s in used {
            if let Some(v) = &s.current {
                let at = v.observed.unwrap_or(v.fetched);
                older(&mut sources, &s.definition.id, Some(at));
            }
        }
        let people = people.map(|p| p.0);
        let mut reader = people.as_ref().map(|p| p.reader());
        let failed = |e: dataengine::Error| ApiError::internal(e);
        let mut resolution = task.resolution;
        let (mut estimated, mut left_out) = (false, 0);
        let mut found: Vec<(Cell, f64)>;
        let total: f64;
        let mut counted = None;
        if task.measure.objects() {
            let c = loop {
                match self.count(resolution)? {
                    Ok(c) => break c,
                    // There are only 122 cells of the coarsest one.
                    Err(coarser) => resolution = coarser.min(resolution.saturating_sub(1)),
                }
            };
            total = c.cells.iter().map(|c| c.1 as f64).sum();
            found = c.cells.iter().map(|(c, n)| (*c, *n as f64)).collect();
            if let (Some(p), Some(reader)) = (&people, &mut reader) {
                estimated = p.guessed(resolution);
                let mut lived = Vec::with_capacity(found.len());
                for (c, n) in found {
                    let (of, share) = reader.of(c).map_err(failed)?;
                    estimated |= share;
                    // Less than one person is no measure of anything.
                    if of >= 1.0 {
                        lived.push((c, n * 1000.0 / of));
                    } else {
                        left_out += n as u64;
                    }
                }
                found = lived;
            }
            counted = Some(c);
        } else {
            let p = people.as_ref().ok_or_else(ApiError::not_found)?;
            let reader = reader.as_mut().ok_or_else(ApiError::not_found)?;
            let cells = loop {
                let frame = Frame::new(task.bbox, resolution);
                if self.cancel.is_cancelled() {
                    return Err(ApiError::internal("nobody waits for the cells"));
                }
                match reader.cells(&frame, resolution).map_err(failed)? {
                    Some(c) => break c,
                    None => resolution = resolution.saturating_sub(1),
                }
            };
            estimated = p.guessed(resolution);
            found = Vec::with_capacity(cells.len());
            for c in cells {
                let (n, share) = reader.of(c).map_err(failed)?;
                estimated |= share;
                found.push((c, n));
            }
            total = found.iter().map(|c| c.1).sum::<f64>().round();
        }
        // A cell of a block costs a small part of what an object does.
        let read = reader.map_or(0, |r| r.read);
        self.toll.pay_objects(self.app, read / 20);
        if matches!(task.measure, Measure::Density | Measure::PopulationDensity) {
            for (c, n) in &mut found {
                *n /= c.area_km2();
            }
        }
        debug_assert!(found.len() <= MAX_CELLS);
        let whole = task.measure == Measure::Count;
        let number = |v: f64| {
            if whole {
                json!(v as u64)
            } else {
                json!(short(v))
            }
        };
        let max = found.iter().fold(0.0, |m: f64, c| m.max(c.1));
        let cells: Vec<String> = found.iter().map(|c| c.0.to_string()).collect();
        let values: Vec<Value> = found.iter().map(|c| number(c.1)).collect();
        let (mut layers, mut partial, mut truncated) = (Vec::new(), false, false);
        if let Some(c) = counted {
            let one = |(id, total): (String, u64)| json!({ "id": id, "total": total });
            layers = c.layers.into_iter().map(one).collect();
            (partial, truncated) = (c.partial, c.truncated);
            sources.extend(c.sources);
        }
        let mut v = json!({
            "resolution": resolution,
            "measure": task.measure,
            "unit": task.measure.unit(),
            "cells": cells,
            "values": values,
            "total": total as u64,
            "max": number(max),
            "partial": partial,
            "truncated": truncated,
            "estimated": estimated,
            "layers": layers,
            "sources": sources.into_values().collect::<Vec<_>>(),
        });
        if task.measure == Measure::PerThousand {
            v["without_people"] = json!(left_out);
        }
        Ok((v, !partial))
    }
}

/// The data are as old as the oldest of them.
fn older(all: &mut BTreeMap<String, Value>, id: &str, at: Option<i64>) {
    let new = at.map(super::time);
    match all.get_mut(id) {
        None => {
            all.insert(id.to_owned(), json!({ "id": id, "observed": new }));
        }
        Some(old) => {
            // Times of one form are in the order of their letters.
            if old["observed"].as_str() > new.as_deref() {
                old["observed"] = json!(new);
            }
        }
    }
}

/// What the answer depends on, but for the countries that are not ready.
fn key(app: &App, t: &Task, shown: &Shown, known: &[&Arc<SourceState>]) -> ApiResult<String> {
    let mut h = blake3::Hasher::new();
    let mut add = |s: &str| {
        h.update(s.as_bytes());
        h.update(b"\n");
    };
    add(FORMAT);
    add(env!("CARGO_PKG_VERSION"));
    let bbox = t.bbox.map(f64::to_bits);
    add(&format!("{:?}", (bbox, t.resolution, t.measure)));
    let mut live = false;
    for (l, q) in t.layers.iter().zip(&t.words) {
        add(&format!("{:?}", (&l.id, &l.categories, q)));
        if let Some(theme) = shown.themes.iter().find(|x| x.id == l.id) {
            add(&serde_json::to_string(&**theme).map_err(ApiError::internal)?);
        }
        if let Some((source, _)) = source_of(shown, &l.id) {
            live = true;
            let s = shown.sources.iter().find(|s| s.definition.id == source);
            add(&s.map(|s| state(s)).transpose()?.unwrap_or_default());
        }
    }
    for s in known {
        add(&state(s)?);
    }
    if live {
        // Objects of a source go when their time is over.
        add(&(now() / 60).to_string());
    }
    if t.layers.iter().any(|l| on_map(shown, &l.id)) {
        let m = maps(app, t.dataset.as_deref(), None)?;
        match &m.world {
            Some(w) => add(&w.version),
            None => m.list.iter().for_each(|d| add(&d.signature().to_hex())),
        }
    }
    Ok(h.finalize().to_hex()[..32].to_owned())
}

pub async fn hexes(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    headers: HeaderMap,
    Body(r): Body<Request>,
) -> ApiResult<Response> {
    let task = r.check()?;
    let toll = app.toll(&p, ip.0);
    let builtin = |l: &Layer| LAYERS.iter().any(|b| b.id == l.id);
    // Sources are read apart from the map and the search.
    let pool = match !task.measure.people() && task.layers.iter().all(builtin) {
        true => &app.search_pool,
        false => &app.source_pool,
    };
    let shared = app.clone();
    pool.run_with(move |cancel| {
        let app = &*shared;
        let shown = app.shown(&p)?;
        let known: Vec<_> = match task.measure.people() {
            true => {
                let all = shown.sources.iter().filter(|s| counts_people(s));
                counting(all.collect(), task.bbox)
            }
            false => Vec::new(),
        };
        if task.measure.people() && known.is_empty() {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "no_population_data",
                "no source of population is installed",
            ));
        }
        let key = key(app, &task, &shown, &known)?;
        let tag = format!("\"{key}\"");
        if let Some(r) = Answer::unchanged(&headers, &tag) {
            return Ok(r);
        }
        if let Some(a) = app.analytics.get(&key) {
            return Ok(a.send(&headers));
        }
        toll.open(app)?;
        let people = match known.is_empty() {
            true => None,
            false => Some((people(app, &known, Some(&toll))?, &known[..])),
        };
        let work = Work {
            app,
            shown: &shown,
            task: &task,
            toll: &toll,
            cancel,
        };
        let (v, complete) = work.answer(people)?;
        let a = Answer::new(&v, complete.then_some(tag))?;
        if complete {
            app.analytics.put(key, a.clone());
        }
        Ok(a.send(&headers))
    })
    .await?
}
