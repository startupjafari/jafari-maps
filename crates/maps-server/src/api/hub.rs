//! The Data Hub: everything there is to have, in one list. It keeps nothing:
//! maps and layers come from the repository of updates, the data engine and
//! the installed datasets, and are installed by the jobs of the Data Center
//! and the runs of the engine.

use super::data_center::{Refusal, job_json};
use super::geo::parse_bbox;
use super::sources::blocking;
use super::time;
use crate::App;
use crate::auth::{Ip, Principal};
use crate::data::Dataset;
use crate::error::{ApiError, ApiResult, Body, Query};
use crate::jobs::{RESERVE, Spec, disk};
use crate::store::AuditEvent;
use axum::extract::State;
use axum::http::StatusCode;
use axum::{Extension, Json};
use dataengine::{RunState, SourceState};
use datahub::repo::Entry;
use geocore::{BBox, Coord, Polygon};
use geosource::outlines;
use geosource::registry::{self, COUNTRIES, HEIGHTS};
use mappackage::PackageKind;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Map,
    Terrain,
    Layer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Condition {
    Installed,
    /// Installed, and there is a newer version.
    Update,
    Available,
    /// Cannot be installed from here now; `reason` tells why.
    Unavailable,
}

/// How an item is installed.
#[derive(Clone, Debug, PartialEq)]
enum Way {
    /// Packages of the repository, each based on the one before, and whether
    /// the file is here already.
    Packages(Vec<(String, bool)>),
    Source(String),
}

#[derive(Debug, Serialize)]
struct Item {
    id: String,
    kind: Kind,
    names: BTreeMap<String, String>,
    /// West, south, east, north; `null`: not known.
    bbox: Option<[f64; 4]>,
    /// To be downloaded; of what needs no download, the space it takes.
    bytes: Option<u64>,
    /// The newest there is.
    version: Option<String>,
    installed: Option<String>,
    update: Option<String>,
    license: String,
    /// `repository`, `source`, or `local` for what is only here.
    origin: Option<&'static str>,
    state: Condition,
    reason: Option<String>,
    /// A job or a run is at work on it.
    busy: bool,
    #[serde(skip)]
    way: Option<Way>,
}

fn licenses<'a>(all: impl Iterator<Item = &'a str>) -> String {
    let all: BTreeSet<&str> = all.flat_map(|l| l.split(" AND ")).collect();
    all.into_iter().collect::<Vec<_>>().join(" AND ")
}

/// The cheapest way to a version: packages one after another, the first of
/// which needs nothing or something that is here. `bytes` is what is still to
/// be downloaded for one.
fn way_to<'a>(
    list: &[&'a Entry],
    version: &str,
    here: impl Fn(&str) -> bool,
    bytes: impl Fn(&Entry) -> u64,
) -> Option<(u64, Vec<&'a Entry>)> {
    // The best package for each version, and what it takes to get there.
    let mut best: BTreeMap<&str, (u64, &'a Entry)> = BTreeMap::new();
    // A way has every version once at most.
    for _ in 0..=list.len() {
        let mut better = false;
        for e in list.iter().filter(|e| !here(&e.version)) {
            let before = match e.base.as_deref() {
                None => Some(0),
                Some(b) if here(b) => Some(0),
                Some(b) => best.get(b).map(|b| b.0),
            };
            let Some(all) = before.map(|b| b.saturating_add(bytes(e)).saturating_add(1)) else {
                continue;
            };
            if best.get(&*e.version).is_none_or(|b| all < b.0) {
                best.insert(&e.version, (all, e));
                better = true;
            }
        }
        if !better {
            break;
        }
    }
    let mut way = Vec::new();
    let mut at = version;
    while let Some((_, e)) = best.get(at) {
        way.push(*e);
        match e.base.as_deref() {
            // Every step costs something, so there are no circles.
            Some(b) if !here(b) => at = b,
            _ => break,
        }
    }
    way.reverse();
    let sum = way.iter().map(|e| bytes(e)).sum();
    (!way.is_empty()).then_some((sum, way))
}

fn newest<'a>(list: &[&'a Entry]) -> Option<&'a Entry> {
    let key = |e: &&&Entry| (e.packed.clone(), e.version.clone());
    list.iter().max_by_key(key).copied()
}

/// Of a region of the world map.
fn outline(id: &str) -> Option<&'static [Polygon]> {
    Some(outlines::limits(id)).filter(|l| !l.is_empty())
}

fn frame(l: &[Polygon]) -> [f64; 4] {
    let b = BBox::of(l.iter().flat_map(|p| p.outer.iter().copied()));
    [
        b.min.lon_deg(),
        b.min.lat_deg(),
        b.max.lon_deg(),
        b.max.lat_deg(),
    ]
}

impl App {
    fn hub_maps(&self, repo: &[Entry], out: &mut Vec<Item>) {
        let mut offered: BTreeMap<&str, Vec<&Entry>> = BTreeMap::new();
        for e in repo.iter().filter(|e| e.kind == PackageKind::Map) {
            offered.entry(&e.id).or_default().push(e);
        }
        let base = self.catalog.world().map(|w| w.base.clone());
        let mut here: BTreeMap<String, Arc<Dataset>> = BTreeMap::new();
        for d in self
            .catalog
            .all()
            .into_iter()
            .chain(self.catalog.planets())
            .chain(base)
        {
            here.insert(d.manifest.id.clone(), d);
        }
        let ids: BTreeSet<&str> = (offered.keys().copied())
            .chain(here.keys().map(String::as_str))
            .collect();
        for id in &ids {
            let offer = offered.get(id).map_or(&[][..], |l| l);
            self.hub_map(id, here.get(*id).map(|d| &**d), offer, out);
        }
        for r in COUNTRIES.iter().filter(|r| !ids.contains(r.id)) {
            let names = ["kk", "ru", "en"].into_iter().zip(r.names);
            out.push(Item {
                id: format!("map:{}", r.id),
                kind: Kind::Map,
                names: names.map(|(l, n)| (l.into(), n.into())).collect(),
                bbox: outline(r.id).map(frame),
                bytes: None,
                version: None,
                installed: None,
                update: None,
                license: registry::OSM.license.into(),
                origin: None,
                state: Condition::Unavailable,
                reason: Some("not_offered".into()),
                busy: false,
                way: None,
            });
        }
    }

    fn hub_map(&self, id: &str, d: Option<&Dataset>, offer: &[&Entry], out: &mut Vec<Item>) {
        let region = self.config.data_dir.join("datasets").join(id);
        let on_disk = |v: &str| region.join(v).join("manifest.json").is_file();
        let (packages, manifest) = (self.jobs.packages(), d.map(|d| &d.manifest));
        let ready = |e: &Entry| {
            let file = packages.join(&e.file).metadata();
            file.is_ok_and(|m| m.len() == e.bytes)
        };
        let remote = |e: &Entry| if ready(e) { 0 } else { e.bytes };
        let new = newest(offer);
        // A map that was built here after the package is not to go back.
        let fresh =
            new.filter(|e| !on_disk(&e.version) && manifest.is_none_or(|m| *m.created < *e.packed));
        let way = fresh.and_then(|e| way_to(offer, &e.version, on_disk, remote));
        let installed = manifest.map(|m| m.version.clone());
        let state = match (&installed, &way) {
            (Some(_), Some(_)) => Condition::Update,
            (Some(_), None) => Condition::Installed,
            (None, Some(_)) => Condition::Available,
            (None, None) => Condition::Unavailable,
        };
        let reason = match state {
            // It is on the disk, but nobody has made it current.
            Condition::Unavailable if new.is_some_and(|e| on_disk(&e.version)) => {
                Some("not_active".into())
            }
            Condition::Unavailable => Some("needs_base".into()),
            _ => None,
        };
        let size = |f: &dyn Fn(&str) -> bool| {
            let m = manifest?;
            Some(m.files().filter(|(n, _)| f(n)).map(|f| f.1).sum::<u64>())
        };
        let steps = way.as_ref().map(|(_, l)| {
            let step = |e: &&Entry| (e.file.clone(), ready(e));
            Way::Packages(l.iter().map(step).collect())
        });
        let version = way.as_ref().and(fresh).map(|e| e.version.clone());
        let item = Item {
            id: format!("map:{id}"),
            kind: Kind::Map,
            names: match (manifest, new) {
                (Some(m), _) => m.names.clone(),
                (None, Some(e)) => e.names.clone(),
                _ => BTreeMap::new(),
            },
            bbox: manifest.map(|m| m.bbox).or(new.and_then(|e| e.bbox)),
            bytes: way.as_ref().map(|w| w.0).or(size(&|_| true)),
            update: version.clone().filter(|_| installed.is_some()),
            version: version
                .or(installed.clone())
                .or(new.map(|e| e.version.clone())),
            license: match (manifest, new) {
                (_, Some(e)) => licenses(e.sources.iter().map(|s| &*s.license)),
                (Some(m), _) => licenses(m.sources.iter().map(|s| &*s.license)),
                _ => String::new(),
            },
            origin: Some(if new.is_some() { "repository" } else { "local" }),
            installed,
            state,
            reason,
            busy: offer.iter().any(|e| self.at_work(&e.file)),
            way: steps,
        };
        // Heights are a file of the same map: installed with it.
        let of = |id: &str| HEIGHTS.contains(&id);
        let old = manifest.and_then(|m| {
            let has = m.files().any(|f| f.0 == geobuild::manifest::TERRAIN);
            m.sources.iter().find(|s| of(&s.id)).filter(|_| has)
        });
        let old = old.map(|s| (s.version.clone(), s.license.clone()));
        let next = new.and_then(|e| e.sources.iter().find(|s| of(&s.id)));
        let next = next.map(|s| (s.version.clone(), s.license.clone()));
        if let Some((version, license)) = next.clone().or(old.clone()) {
            let changes = item.way.is_some() && next.is_some() && next != old;
            let state = match (&old, changes) {
                (Some(_), true) => Condition::Update,
                (Some(_), false) => Condition::Installed,
                (None, true) => Condition::Available,
                (None, false) => Condition::Unavailable,
            };
            out.push(Item {
                id: format!("terrain:{id}"),
                kind: Kind::Terrain,
                names: item.names.clone(),
                bbox: item.bbox,
                bytes: match changes {
                    true => item.bytes,
                    false => size(&|n| n == geobuild::manifest::TERRAIN),
                },
                update: (state == Condition::Update).then(|| version.clone()),
                version: Some(version),
                installed: old.map(|o| o.0),
                license,
                origin: item.origin,
                state,
                reason: (state == Condition::Unavailable)
                    .then(|| item.reason.clone().unwrap_or_else(|| "not_offered".into())),
                busy: item.busy,
                way: item.way.clone().filter(|_| changes),
            });
        }
        out.push(item);
    }

    /// Does an unfinished job use the file?
    fn at_work(&self, file: &str) -> bool {
        self.jobs.uses(|s| s.uses_file(file))
    }

    /// Series of packages with layers.
    fn hub_packages(&self, repo: &[Entry], sources: &[Arc<SourceState>], out: &mut Vec<Item>) {
        let mut offered: BTreeMap<&str, Vec<&Entry>> = BTreeMap::new();
        for e in repo.iter().filter(|e| e.kind == PackageKind::Layers) {
            offered.entry(&e.id).or_default().push(e);
        }
        for (id, list) in offered {
            let Some(new) = newest(&list) else { continue };
            let ready = |e: &Entry| self.entry_state(e, sources) == "downloaded";
            let remote = |e: &Entry| if ready(e) { 0 } else { e.bytes };
            let done = self.entry_state(new, sources) == "installed";
            let known = |s: &&Arc<SourceState>| {
                s.current.is_some() && new.layers.iter().any(|l| l.source == s.definition.id)
            };
            let had = sources.iter().any(|s| known(&s));
            let at_once = |e: &&&Entry| {
                e.version == new.version && self.entry_state(e, sources) != "needs_base"
            };
            let way = match list.iter().filter(at_once).min_by_key(|e| remote(e)) {
                _ if done => None,
                Some(e) => Some((remote(e), vec![*e])),
                // Older ones first would be a step back for what is here.
                None if had => None,
                None => way_to(&list, &new.version, |_| false, remote),
            };
            let state = match (done, had, &way) {
                (true, ..) => Condition::Installed,
                (_, _, None) => Condition::Unavailable,
                (_, true, _) => Condition::Update,
                _ => Condition::Available,
            };
            // The newest whole package that is in use as it is.
            let installed = list
                .iter()
                .filter(|e| self.entry_state(e, sources) == "installed")
                .max_by_key(|e| &e.packed)
                .map(|e| e.version.clone());
            out.push(Item {
                id: format!("package:{id}"),
                kind: Kind::Layer,
                names: new.names.clone(),
                bbox: new.bbox,
                bytes: Some(way.as_ref().map_or(new.bytes, |w| w.0)),
                version: Some(new.version.clone()),
                update: (state == Condition::Update).then(|| new.version.clone()),
                installed,
                license: licenses(new.layers.iter().map(|l| &*l.license)),
                origin: Some("repository"),
                state,
                reason: (state == Condition::Unavailable).then(|| "needs_base".into()),
                busy: list.iter().any(|e| self.at_work(&e.file)),
                way: way.map(|(_, l)| {
                    Way::Packages(l.iter().map(|e| (e.file.clone(), ready(e))).collect())
                }),
            });
        }
    }

    fn hub_items(&self, repo: &[Entry]) -> ApiResult<Vec<Item>> {
        let mut out = Vec::new();
        self.hub_maps(repo, &mut out);
        let state = self.layer_state()?;
        self.hub_packages(repo, &state.sources, &mut out);
        out.extend(state.sources.iter().map(|s| source(s)));
        out.sort_by(|a, b| (a.kind, &a.id).cmp(&(b.kind, &b.id)));
        Ok(out)
    }

    fn offers(&self) -> (Arc<Vec<Entry>>, Value) {
        let Some(c) = self.checked() else {
            return (Arc::default(), json!({ "configured": false }));
        };
        let error = c.answer.as_ref().err();
        let about = json!({ "configured": true, "checked": time(c.time), "error": error });
        (c.answer.unwrap_or_default(), about)
    }
}

/// A source of the data engine: installed is what it has loaded.
fn source(s: &SourceState) -> Item {
    let d = &s.definition;
    let version = s.current.as_ref().map(|v| v.version.to_string());
    // Data without an address arrive in packages and files only.
    let reason = match (&s.blocked, &d.request) {
        (Some(why), _) => Some(why.clone()),
        (None, None) => Some("no_request".into()),
        _ => None,
    };
    let state = match (&version, &reason) {
        (Some(_), _) => Condition::Installed,
        (None, Some(_)) => Condition::Unavailable,
        (None, None) => Condition::Available,
    };
    Item {
        id: format!("source:{}", d.id),
        kind: Kind::Layer,
        names: d.names.clone(),
        bbox: Some(d.bbox),
        bytes: (s.bytes_on_disk > 0).then_some(s.bytes_on_disk),
        installed: version.clone(),
        version,
        // What the source has now is known only after a request.
        update: None,
        license: d.license.id.clone(),
        origin: Some(if d.request.is_some() {
            "source"
        } else {
            "local"
        }),
        state,
        busy: {
            let run = s.last_run.as_ref().map(|r| r.state);
            matches!(run, Some(RunState::Queued | RunState::Running))
        },
        way: reason.is_none().then(|| Way::Source(d.id.clone())),
        reason,
    }
}

// --------------------------------------------------------------- choosing --

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Filter {
    #[serde(default)]
    q: String,
    bbox: Option<String>,
    /// ISO 3166-1 alpha-2.
    country: Option<String>,
    /// Kinds with commas between them.
    group: Option<String>,
    state: Option<String>,
    /// SPDX identifier.
    license: Option<String>,
    max_bytes: Option<u64>,
}

fn words<T: serde::de::DeserializeOwned>(text: Option<&str>, what: &str) -> ApiResult<Vec<T>> {
    let one = |w: &str| {
        serde_json::from_value(json!(w.trim()))
            .map_err(|_| ApiError::bad_request(format!("{what} has an unknown word")))
    };
    let text = text.filter(|t| !t.is_empty());
    text.map_or(Ok(Vec::new()), |t| t.split(',').map(one).collect())
}

/// Do an area and a window have a place in common? Not only their frames: that
/// of Kazakhstan has half of Kyrgyzstan.
fn touches(area: &[Polygon], [w, s, e, n]: [f64; 4]) -> bool {
    let window = BBox::of([Coord::from_degrees(w, s), Coord::from_degrees(e, n)]);
    let corner = window.min;
    area.iter().any(|p| {
        let b = BBox::of(p.outer.iter().copied());
        if !b.intersects(&window) {
            return false;
        }
        let rings = || std::iter::once(&p.outer).chain(&p.holes);
        let sides = rings().flat_map(|r| r.iter().zip(r.iter().cycle().skip(1)));
        // A shore goes through the window, or the window is all on one side.
        sides.clone().any(|(a, b)| crosses(*a, *b, &window))
            || sides.fold(false, |odd, (a, b)| odd ^ east_of(corner, *a, *b))
    })
}

fn east_of(p: Coord, a: Coord, b: Coord) -> bool {
    let [x, y, ax, ay, bx, by] = [p.lon, p.lat, a.lon, a.lat, b.lon, b.lat].map(f64::from);
    (ay > y) != (by > y) && x < ax + (y - ay) / (by - ay) * (bx - ax)
}

/// Cuts the side at the edges of the window until nothing or a piece is left.
fn crosses(a: Coord, b: Coord, w: &BBox) -> bool {
    let [ax, ay, bx, by] = [a.lon, a.lat, b.lon, b.lat].map(f64::from);
    let (dx, dy) = (bx - ax, by - ay);
    let edges = [
        (-dx, ax - f64::from(w.min.lon)),
        (dx, f64::from(w.max.lon) - ax),
        (-dy, ay - f64::from(w.min.lat)),
        (dy, f64::from(w.max.lat) - ay),
    ];
    let (mut from, mut to) = (0.0f64, 1.0f64);
    for (p, q) in edges {
        if p == 0.0 {
            if q < 0.0 {
                return false;
            }
        } else if p < 0.0 {
            from = from.max(q / p);
        } else {
            to = to.min(q / p);
        }
    }
    from <= to
}

fn overlap(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3]
}

struct Choice {
    words: Vec<String>,
    window: Option<[f64; 4]>,
    /// The regions with the country.
    country: Option<Vec<(&'static str, &'static [Polygon])>>,
    kinds: Vec<Kind>,
    states: Vec<Condition>,
    license: Option<String>,
    max_bytes: Option<u64>,
}

impl Choice {
    fn new(f: &Filter) -> ApiResult<Self> {
        if f.q.chars().count() > 100 {
            return Err(ApiError::bad_request("q is up to 100 characters"));
        }
        let window = match f.bbox.as_deref() {
            Some(b) => Some(parse_bbox(b).ok_or_else(|| {
                ApiError::bad_request("bbox is west,south,east,north in degrees")
            })?),
            None => None,
        };
        let country = match f.country.as_deref() {
            Some(c) => {
                let with = COUNTRIES.iter().filter(|r| r.iso.contains(&c));
                let list: Vec<_> = with.filter_map(|r| Some((r.id, outline(r.id)?))).collect();
                if list.is_empty() {
                    return Err(ApiError::bad_request("country is a code like KZ"));
                }
                Some(list)
            }
            None => None,
        };
        Ok(Self {
            words: f
                .q
                .to_lowercase()
                .split_whitespace()
                .map(str::to_owned)
                .collect(),
            window,
            country,
            kinds: words(f.group.as_deref(), "group")?,
            states: words(f.state.as_deref(), "state")?,
            license: f.license.clone().filter(|l| !l.is_empty()),
            max_bytes: f.max_bytes,
        })
    }

    fn wants(&self, i: &Item) -> bool {
        let dataset = i.id.split_once(':').filter(|_| i.kind != Kind::Layer);
        let text = || {
            let mut t = i.id.to_lowercase();
            for n in i.names.values() {
                t.push('\n');
                t.push_str(&n.to_lowercase());
            }
            t
        };
        let placed = |w: [f64; 4]| match dataset.and_then(|d| outline(d.1)) {
            Some(area) => touches(area, w),
            // What does not tell its place is not hidden.
            None => i.bbox.is_none_or(|b| overlap(b, w)),
        };
        let of_country = |list: &Vec<(&str, &[Polygon])>| match dataset {
            Some((_, id)) if outline(id).is_some() => list.iter().any(|r| r.0 == id),
            _ => i.bbox.is_none_or(|b| list.iter().any(|r| touches(r.1, b))),
        };
        (self.kinds.is_empty() || self.kinds.contains(&i.kind))
            && (self.states.is_empty() || self.states.contains(&i.state))
            && (self.license.as_deref())
                .is_none_or(|l| i.license.split(" AND ").any(|o| o.eq_ignore_ascii_case(l)))
            // An unknown size is not within a limit.
            && self.max_bytes.is_none_or(|m| i.bytes.is_some_and(|b| b <= m))
            && self.country.as_ref().is_none_or(of_country)
            && self.window.is_none_or(placed)
            && (self.words.is_empty() || {
                let text = text();
                self.words.iter().all(|w| text.contains(w.as_str()))
            })
    }
}

/// `GET /api/v1/hub`
pub async fn hub(State(app): State<Arc<App>>, Query(f): Query<Filter>) -> ApiResult<Json<Value>> {
    let choice = Choice::new(&f)?;
    blocking(&app, move |app| {
        let (repo, repository) = app.offers();
        let mut items = app.hub_items(&repo)?;
        items.retain(|i| choice.wants(i));
        let (total, free) = disk(&app.config.data_dir).map_err(Refusal::from)?;
        Ok(Json(json!({
            "items": items, "repository": repository,
            "disk": { "total": total, "free": free, "reserve": RESERVE },
        })))
    })
    .await
}

// ------------------------------------------------------------- installing --

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Install {
    ids: Vec<String>,
}

const MOST: usize = 32;

/// `POST /api/v1/hub/install`: all of it can begin, or nothing does.
pub async fn install(
    State(app): State<Arc<App>>,
    Extension(ip): Extension<Ip>,
    Extension(p): Extension<Principal>,
    Body(b): Body<Install>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let ids: BTreeSet<String> = b.ids.into_iter().collect();
    if !(1..=MOST).contains(&ids.len()) {
        return Err(ApiError::bad_request("ids has 1 to 32 entries"));
    }
    let org = p.org()?.to_owned();
    let login = p.account()?.user.login.clone();
    let job = p.event("data.job.create", ip);
    let sync = p.event("source.sync", ip);
    blocking(&app, move |app| {
        let (repo, _) = app.offers();
        let mut items = app.hub_items(&repo)?;
        items.retain(|i| ids.contains(&i.id));
        if items.len() != ids.len() {
            return Err(ApiError::not_found());
        }
        app.hub_install(&items, &repo, (&org, &login), &job, &sync)
    })
    .await
}

impl App {
    fn hub_install(
        &self,
        items: &[Item],
        repo: &[Entry],
        (org, login): (&str, &str),
        job: &AuditEvent,
        sync: &AuditEvent,
    ) -> ApiResult<(StatusCode, Json<Value>)> {
        let mut specs: Vec<Spec> = Vec::new();
        let mut sources = Vec::new();
        let mut need = 0u64;
        for i in items {
            if i.busy {
                return Err(Refusal::InUse.into());
            }
            let steps = match &i.way {
                Some(Way::Packages(l)) => l,
                Some(Way::Source(id)) => {
                    sources.push(id.as_str());
                    continue;
                }
                // Asked for twice is done once.
                None if i.state == Condition::Installed => continue,
                None => {
                    let why = i.reason.as_deref().unwrap_or("unavailable");
                    let text = format!("{} cannot be installed: {why}", i.id);
                    return Err(ApiError::new(StatusCode::CONFLICT, "unavailable", text));
                }
            };
            let mut after = None;
            let last = steps.last();
            for step in steps {
                let (file, here) = step;
                let install = Spec::Install {
                    file: file.clone(),
                    allow_older: false,
                    // Not what is only on the way.
                    activate: i.kind != Kind::Layer && Some(step) == last,
                    after: after.replace(file.clone()),
                };
                // The map and its heights are the same packages.
                if specs.contains(&install) {
                    continue;
                }
                let bytes = repo.iter().find(|e| e.file == *file).map_or(0, |e| e.bytes);
                // What is unpacked is about twice as large; the job itself
                // looks again when it knows better.
                need = need.saturating_add(bytes.saturating_mul(2));
                if !here {
                    need = need.saturating_add(bytes);
                    specs.push(Spec::Download {
                        package: file.clone(),
                    });
                }
                specs.push(install);
            }
        }
        let free = disk(&self.config.data_dir).map_err(Refusal::from)?.1;
        if need > 0 && need.saturating_add(RESERVE) > free {
            return Err(Refusal::NoSpace.into());
        }
        let jobs = self.jobs.add_all(org, Some(login), specs, job)?;
        // One that refuses now does not take back the others.
        let runs: Vec<Value> = sources
            .into_iter()
            .map(|id| {
                let e = sync.clone().target(id);
                let r = self
                    .engine()
                    .and_then(|engine| self.recorded(e, || engine.request_sync(id)));
                json!({ "source": id, "error": r.err().map(|e| e.code) })
            })
            .collect();
        let jobs: Vec<Value> = jobs.iter().map(job_json).collect();
        let out = json!({ "jobs": jobs, "sources": runs });
        Ok((StatusCode::ACCEPTED, Json(out)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(version: &str, base: Option<&str>, bytes: u64) -> Entry {
        serde_json::from_value(json!({
            "file": format!("{version}-{}.jmp", base.unwrap_or("whole")), "kind": "map",
            "id": "kazakhstan", "version": version, "base": base, "bytes": bytes,
            "blake3": "", "packed": format!("2026-12-{version}T00:00:00Z"), "platform": "1.0.0",
        }))
        .unwrap()
    }

    #[test]
    fn the_cheapest_way_to_a_version() {
        let all = [
            entry("10", None, 1000),
            entry("11", Some("10"), 50),
            entry("12", Some("11"), 60),
            entry("12", Some("10"), 200),
            entry("12", None, 1100),
            entry("13", Some("9"), 5),
            // A circle leads nowhere.
            entry("20", Some("21"), 1),
            entry("21", Some("20"), 1),
        ];
        let list: Vec<&Entry> = all.iter().collect();
        let way = |to: &str, here: &[&str]| {
            let w = way_to(&list, to, |v| here.contains(&v), |e| e.bytes)?;
            Some((w.0, w.1.iter().map(|e| e.file.as_str()).collect::<Vec<_>>()))
        };
        assert_eq!(
            way("12", &["10"]),
            Some((110, vec!["11-10.jmp", "12-11.jmp"]))
        );
        assert_eq!(way("12", &["11"]), Some((60, vec!["12-11.jmp"])));
        assert_eq!(way("12", &[]), Some((1100, vec!["12-whole.jmp"])));
        assert_eq!(way("13", &[]), None);
        assert_eq!(way("20", &[]), None);
        assert_eq!(way("12", &["12"]), None);
        assert_eq!(newest(&list).unwrap().version, "21");
    }

    #[test]
    fn a_window_is_compared_with_the_outline() {
        let kz = outline("kazakhstan").unwrap();
        // Bishkek lies in the frame and not in the country.
        let f = frame(kz);
        let bishkek = [74.5, 42.5, 74.7, 42.7];
        assert!(overlap(f, bishkek) && !touches(kz, bishkek));
        assert!(touches(kz, [76.8, 43.2, 77.0, 43.3]), "all inside");
        assert!(touches(kz, [-180.0, -90.0, 180.0, 90.0]), "all around");
        assert!(touches(kz, [74.0, 42.0, 77.0, 44.0]), "over the border");
        assert!(!touches(kz, [0.0, 0.0, 1.0, 1.0]));
        assert!(touches(kz, [76.9, 43.2, 76.9, 43.2]), "a point");
    }
}
