//! The brief of the morning: once a day, at the hour somebody has chosen,
//! what is near their places and what weather waits there. Only facts are
//! kept; the words are made by the page that shows them.

use super::area::{between, bounds, reach};
use super::letter::letter;
use super::store::{Brief, BriefPlan};
use super::{Ask, Item, Part, position, select};
use crate::App;
use crate::outbox::mail;
use crate::store::{Reader, StoreError, now};
use dataengine::definition::EventKind;
use dataengine::{Engine, Shape, SourceState};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

const DAY: i64 = 86_400;
/// What is looked for, how near, km, and since how long, days. The same
/// numbers as in the page: `AROUND` in features/nano/mine-events.ts.
const AROUND: [(EventKind, f64, i64); 5] = [
    (EventKind::Earthquake, 300.0, 1),
    (EventKind::Fire, 50.0, 1),
    (EventKind::Volcano, 300.0, 7),
    (EventKind::Storm, 1000.0, 7),
    (EventKind::Air, 25.0, 1),
];
/// Objects of one brief, and cells of the forecast; what is over is told as
/// not looked at.
const OBJECTS: usize = 20_000;
const CELLS: usize = 5000;
/// Objects near events of one kind, the nearest first.
const HITS: usize = 500;
/// The grid of the forecast, degrees: neighbours have the same weather.
const GRID: f64 = 0.25;
/// Briefs are kept so long.
pub const KEEP_DAYS: i64 = 30;

struct Object {
    name: String,
    shape: Shape,
}

/// The day by the clock of the plan, `2026-12-27`.
fn day(t: i64, offset_minutes: i32) -> String {
    let t = t + i64::from(offset_minutes) * 60;
    crate::api::time(t).chars().take(10).collect()
}

/// The next moment after `t` when it is the chosen hour there.
pub fn next(t: i64, hour: u8, offset_minutes: i32) -> i64 {
    let offset = i64::from(offset_minutes) * 60;
    let midnight = (t + offset).div_euclid(DAY) * DAY - offset;
    let at = midnight + i64::from(hour) * 3600;
    if at > t { at } else { at + DAY }
}

/// Least and most of the hours of one place.
fn outlook(f: &dataengine::Forecast, fields: &[usize; 4], from: i64, to: i64) -> Option<Value> {
    let [temperature, gusts, wind, rain] = *fields;
    let value = |t: &dataengine::ForecastTime, i: usize| {
        t.values.get(i).and_then(|v| v.as_ref()).map(|v| v.value)
    };
    let (mut min, mut max, mut strongest) = (f64::MAX, f64::MIN, 0f64);
    let (mut fallen, mut snow) = (0.0, 0.0);
    for t in f.times.iter().filter(|t| (from..=to).contains(&t.at)) {
        let c = value(t, temperature);
        if let Some(c) = c {
            (min, max) = (min.min(c), max.max(c));
        }
        strongest = strongest.max(value(t, gusts).or(value(t, wind)).unwrap_or(0.0));
        let mm = value(t, rain).unwrap_or(0.0);
        fallen += mm;
        if c.is_some_and(|c| c <= 1.0) {
            snow += mm;
        }
    }
    let round = |v: f64| (v * 10.0).round() / 10.0;
    (min <= max).then(|| {
        json!({"min": round(min), "max": round(max), "gusts": round(strongest),
            "rain": round(fallen), "snow": round(snow)})
    })
}

fn weather(
    engine: &Engine,
    sources: &[Arc<SourceState>],
    objects: &[Object],
    t: i64,
) -> anyhow::Result<Option<Value>> {
    // The same source as in the page: the first with a temperature.
    let model = sources.iter().find_map(|s| {
        let g = s.definition.grid.as_ref()?;
        let current = s.current.as_ref()?;
        let of = |id: &str| g.fields.iter().position(|f| f.id == id);
        let none = usize::MAX;
        let fields = [
            of("temperature")?,
            of("gusts").unwrap_or(none),
            of("wind").unwrap_or(none),
            of("precipitation").unwrap_or(none),
        ];
        Some((s, fields, current.fetched))
    });
    let Some((s, fields, fetched)) = model else {
        return Ok(None);
    };
    let mut cells: BTreeMap<(i64, i64), (usize, usize)> = BTreeMap::new();
    for (i, o) in objects.iter().enumerate() {
        let [x, y] = position(&o.shape);
        let cell = ((x / GRID).round() as i64, (y / GRID).round() as i64);
        cells.entry(cell).or_insert((i, 0)).1 += 1;
    }
    let (from, to) = (t - 3 * 3600, t + DAY);
    let at = cells.keys().take(CELLS);
    let at: Vec<_> = at
        .map(|(x, y)| [*x as f64 * GRID, *y as f64 * GRID])
        .collect();
    let need = |field: &str, at: i64| {
        ["temperature", "gusts", "wind", "precipitation"].contains(&field)
            && (from..=to).contains(&at)
    };
    let found = match engine.forecasts(&s.definition.id, &at, need) {
        Ok(f) => f,
        // Removed a moment ago.
        Err(dataengine::Error::NotFound) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let mut found = found.into_iter();
    let mut out = Vec::new();
    let mut missing = 0;
    for (first, count) in cells.into_values() {
        let f = found.next().flatten();
        let Some(outlook) = f.and_then(|f| outlook(&f, &fields, from, to)) else {
            missing += count;
            continue;
        };
        let o = &objects[first];
        out.push(
            json!({"name": o.name, "position": position(&o.shape), "objects": count,
            "outlook": outlook}),
        );
    }
    // An old forecast has no hours of this day: then nothing is known.
    Ok((!out.is_empty()).then(|| {
        json!({"source": s.definition.id, "attribution": s.definition.license.attribution,
            "fetched": crate::api::time(fetched), "cells": out, "missing": missing})
    }))
}

/// Which objects are near the events of a kind: each with the
/// strongest one, of equal ones the nearest.
fn hits(objects: &[Object], parts: &[&Part], km: f64) -> (usize, Vec<Value>) {
    let mut events: Vec<(f64, f64, &Part, &Item)> = Vec::new();
    for p in parts {
        for i in p.items() {
            let b = i.shape.as_deref().map_or_else(
                || [i.position[0], i.position[1], i.position[0], i.position[1]],
                bounds,
            );
            events.push((b[1], b[3], p, i));
        }
    }
    events.sort_by(|a, b| a.0.total_cmp(&b.0));
    let tallest = events.iter().map(|e| e.1 - e.0).fold(0.0, f64::max);
    let mut out = Vec::new();
    for o in objects {
        let b = bounds(&o.shape);
        let r = reach(b, km);
        let everywhere = r[0] <= -180.0 && r[2] >= 180.0;
        let from = events.partition_point(|e| e.0 < r[1] - tallest);
        let (mut count, mut best): (u64, Option<(f64, &Part, &Item)>) = (0, None);
        for &(south, north, p, i) in events[from..].iter().take_while(|e| e.0 <= r[3]) {
            let x = i.position[0];
            let apart = i.shape.is_none() && !everywhere && (x < r[0] || x > r[2]);
            if north < r[1] || south > r[3] || apart {
                continue;
            }
            let d = between(i.position, i.shape.as_deref(), &o.shape);
            if d <= km {
                count += 1;
                // A strong shock farther off matters more than a weak one
                // next door.
                let more = |b: &(f64, &Part, &Item)| {
                    i.level > b.2.level || (i.level == b.2.level && d < b.0)
                };
                if best.as_ref().is_none_or(more) {
                    best = Some((d, p, i));
                }
            }
        }
        if let Some((d, p, i)) = best {
            out.push((d, o, count, p, i));
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    let all = out.len();
    let list = out.into_iter().take(HITS).map(|(d, o, n, p, i)| {
        json!({"name": o.name, "position": position(&o.shape), "events": n,
            "km": (d * 10.0).round() / 10.0, "event": crate::api::events::event_json(p, i, &[])})
    });
    (all, list.collect())
}

impl App {
    fn brief_objects(
        &self,
        org: &str,
        who: &Reader,
        plan: &BriefPlan,
    ) -> Result<(Vec<Object>, usize), StoreError> {
        let mut out = Vec::new();
        let user = who.user.as_deref().unwrap_or_default();
        if plan.places {
            for p in self.store.places(org, user)? {
                out.push(Object {
                    name: p.data.name,
                    shape: Shape::Point(p.data.position),
                });
            }
        }
        let mut skipped = 0;
        for l in self.store.layers(org, who)? {
            // Those that were chosen and may still be seen.
            if !plan.layers.contains(&l.id) {
                continue;
            }
            if out.len() + l.features as usize > OBJECTS {
                skipped += 1;
                continue;
            }
            let (_, body) = match self.store.layer_get(org, who, &l.id) {
                Err(StoreError::NotFound) => continue,
                r => r?,
            };
            for s in crate::geojson::shapes(&body).map_err(anyhow::Error::from)? {
                let name = s.name.filter(|n| !n.is_empty());
                out.push(Object {
                    name: name.unwrap_or_else(|| format!("{}, {}", l.name, s.index + 1)),
                    shape: s.shape,
                });
            }
        }
        // A watch keeps a copy of the places in a layer of its own: one place
        // is not two.
        let mut had = HashSet::new();
        out.retain(|o| match &o.shape {
            Shape::Point([lon, lat]) => {
                let at = [lon, lat].map(|v| (v * 1e6).round() as i64);
                had.insert((at, o.name.clone()))
            }
            _ => true,
        });
        Ok((out, skipped))
    }

    fn brief(&self, org: &str, who: &Reader, plan: &BriefPlan, t: i64) -> anyhow::Result<Value> {
        let (objects, skipped) = self.brief_objects(org, who, plan)?;
        let mut out = self.around(org, who, &objects, t)?;
        out["objects"] = json!(objects.len());
        out["skipped_layers"] = json!(skipped);
        Ok(out)
    }

    /// Blocking. The weather of the day and the events near one place.
    pub fn around_point(
        &self,
        org: &str,
        who: &Reader,
        name: &str,
        at: [f64; 2],
        t: i64,
    ) -> anyhow::Result<Value> {
        let object = Object {
            name: name.to_owned(),
            shape: Shape::Point(at),
        };
        self.around(org, who, &[object], t)
    }

    fn around(&self, org: &str, who: &Reader, objects: &[Object], t: i64) -> anyhow::Result<Value> {
        let mut events = Vec::new();
        let mut forecast = None;
        if let Some(engine) = &self.engine {
            let sources = self.layer_state()?.sources_for(org, who);
            forecast = weather(engine, &sources, objects, t)?;
            for (kind, km, days) in AROUND {
                let ask = Ask {
                    kinds: vec![kind],
                    since: Some(t - days * DAY),
                    ..Default::default()
                };
                let mut parts = select(self, engine, &sources, &ask, t)?;
                // One that has brought nothing yet says nothing.
                parts.retain(|p| p.source.current.is_some());
                // Without a source this kind is not there at all: not known.
                if parts.is_empty() {
                    continue;
                }
                let by: Vec<Value> = parts
                    .iter()
                    .map(|p| {
                        let d = &p.source.definition;
                        let v = p.source.current.as_ref();
                        json!({"id": d.id, "attribution": d.license.attribution,
                            "status": p.source.status, "fetched": v.map(|v| crate::api::time(v.fetched))})
                    })
                    .collect();
                let (count, list) = hits(objects, &parts.iter().collect::<Vec<_>>(), km);
                events.push(json!({"kind": kind, "radius_km": km, "days": days,
                    "objects": count, "hits": list, "sources": by}));
            }
        }
        Ok(json!({"weather": forecast, "events": events}))
    }

    /// Blocking. Makes the briefs whose hour has come; returns how many. After
    /// a pause of the server there is one for today, not one for every day.
    pub fn make_briefs(&self) -> anyhow::Result<usize> {
        let t = now();
        let mut made = 0;
        self.store.briefs_forget(t - KEEP_DAYS * DAY)?;
        let mut users: HashMap<String, Vec<crate::store::User>> = HashMap::new();
        for (org, user, plan) in self.store.brief_plans_due(t)? {
            if !users.contains_key(&org) {
                users.insert(org.clone(), self.store.users(&org)?);
            }
            let next = next(t, plan.hour, plan.offset_minutes);
            let person = users[&org].iter().find(|u| u.id == user && !u.disabled);
            let Some(person) = person else {
                self.store.brief_done(&org, &user, next, None)?;
                continue;
            };
            let who = Reader {
                role: person.role,
                user: Some(user.clone()),
            };
            // One that fails must not stand in the way of the others.
            let brief = match self.brief(&org, &who, &plan, t) {
                Ok(body) => Some(Brief {
                    day: day(t, plan.offset_minutes),
                    created: t,
                    body,
                }),
                Err(e) => {
                    tracing::error!(error = %format!("{e:#}"), "cannot make a brief");
                    None
                }
            };
            made += usize::from(brief.is_some());
            // Not at once again: the reason will hardly be gone in a minute.
            let next = if brief.is_some() { next } else { t + 1800 };
            self.store.brief_done(&org, &user, next, brief.as_ref())?;
            if let Some(b) = brief.filter(|_| plan.mail) {
                let url = self.config.public_url.as_deref();
                let (subject, text) =
                    letter(&b.body, &b.day, &plan.lang, t, plan.offset_minutes, url);
                // The brief is on the map whatever becomes of the letter.
                if let Err(e) = mail::enqueue(self, &org, &user, &subject, &text) {
                    tracing::error!(error = %e, "cannot queue a brief as a letter");
                }
            }
        }
        Ok(made)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hour_is_that_of_the_person() {
        // 2026-12-26 01:30 UTC is 06:30 in Almaty (+5).
        let t = 1_798_248_600;
        assert_eq!(day(t, 300), "2026-12-26");
        assert_eq!(next(t, 7, 300), t + 1800);
        assert_eq!(next(t, 6, 300), t + 23 * 3600 + 1800);
        // It is still yesterday in New York.
        assert_eq!(day(t, -300), "2026-12-25");
        assert_eq!(next(t, 21, -300), t + 1800);
        assert_eq!(next(t + 1800, 7, 300), t + 1800 + DAY, "not twice");
    }
}
