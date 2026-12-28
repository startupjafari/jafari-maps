//! Where roads pass from one country to another, and which of them may be
//! used. Looking through a border takes seconds, so what is found is kept on
//! the disk for as long as the country and its neighbours are the same.

use super::World;
use geobuild::compose::{self, Cover, Partition};
use geocore::mercator::WorldPoint;
use geocore::{BBox, Coord, TileId, geodesy};
use routing::{Cancel, Door, Profile, RouteError};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, TryLockError};
use std::time::{Duration, Instant};

/// A checkpoint this near belongs to the road, metres.
const CHECKPOINT: f64 = 3_000.0;
/// Large roads have it farther from the line, down in the valley or where
/// there is room for the queue: so far along the road, metres. The post of
/// Chile and Argentina at Cristo Redentor is 5 and 17 km away, that on the M1
/// between Russia and Belarus 7 km.
const POST: f64 = 20_000.0;
/// Far from both ends of a way a small road is not looked at when a large one
/// is so near, and for those who walk or cycle when any other is, metres.
const ASIDE: [f64; 2] = [10_000.0, 3_000.0];
/// Changes when something else is kept, or found in another way.
const EDITION: u32 = 3;
/// Between looks at whether another thread is ready.
const WAIT: Duration = Duration::from_millis(5);
/// The road must be this near to its own point in the other graph, metres.
const SAME_ROAD: f64 = 60.0;

/// Countries between which people pass wherever there is a road, December
/// 2026. The first group is the Schengen area: 29 countries, the last are
/// Bulgaria and Romania since 1 January 2025; Cyprus is not in it yet
/// (<https://home-affairs.ec.europa.eu/policies/schengen/schengen-area_en>).
/// Monaco is in effect a part of it, its controls are those of France
/// (<https://en.wikipedia.org/wiki/Schengen_Area>). The second is the land
/// border of Ireland, without controls in the Common Travel Area
/// (<https://www.gov.uk/government/publications/common-travel-area-guidance>).
/// Andorra is not here: it has customs posts on its few roads, and only these
/// lead out of it. This is about the usual order; what is closed today the
/// data do not know.
const OPEN: [&[&str]; 2] = [
    &[
        "AT", "BE", "BG", "CH", "CZ", "DE", "DK", "EE", "ES", "FI", "FR", "GR", "HR", "HU", "IS",
        "IT", "LI", "LT", "LU", "LV", "MC", "MT", "NL", "NO", "PL", "PT", "RO", "SE", "SI", "SK",
    ],
    &["GB", "IE"],
];

/// A road over the border of a country, as its graph has it.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Exit {
    /// Longitude and latitude, as in [`Coord`].
    at: [i32; 2],
    to: usize,
    /// Out of the country.
    door: Door,
    /// The bearing there.
    ahead: f64,
    /// See [`routing::Road::class`].
    class: u8,
    through: bool,
    /// A large road that comes to a checkpoint.
    post: bool,
    out: [bool; 4],
    back: [bool; 4],
}

/// What a country has at its border.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Edge {
    exits: Vec<Exit>,
    /// By latitude.
    checkpoints: Vec<[i32; 2]>,
}

/// An edge in a file: there `to` is a number in `ids`.
#[derive(Serialize, Deserialize)]
struct Kept {
    ids: Vec<String>,
    edge: Edge,
}

/// The sum stands before the content: a file may be half written.
fn read(path: &Path) -> Option<Kept> {
    let raw = std::fs::read(path).ok()?;
    let (sum, body) = raw.split_first_chunk::<32>()?;
    if blake3::hash(body) != *sum {
        return None;
    }
    serde_json::from_slice(&zstd::decode_all(body).ok()?).ok()
}

fn write(path: &Path, kept: &Kept) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(path);
    std::fs::create_dir_all(dir)?;
    let body = zstd::encode_all(&*serde_json::to_vec(kept)?, 3)?;
    let mut f = tempfile::NamedTempFile::new_in(dir)?;
    f.write_all(blake3::hash(&body).as_bytes())?;
    f.write_all(&body)?;
    f.persist(path)?;
    Ok(())
}

/// A road from one country to another that may be used.
#[derive(Clone, Debug)]
pub struct Way {
    pub at: Coord,
    pub to: usize,
    pub out: Door,
    /// The same place in the other graph.
    pub into: Door,
    pub through: bool,
    /// Worth a look far from both ends of a way: for those who drive, and
    /// for others.
    pub main: [bool; 2],
    class: u8,
    /// The data show a border checkpoint on this road.
    pub checkpoint: bool,
    pub open: [bool; 4],
}

/// Of one country, found when it is needed.
#[derive(Default)]
pub struct Border {
    edge: OnceLock<Edge>,
    ways: OnceLock<Vec<Way>>,
    /// Whoever looks first does it for all.
    busy: Mutex<()>,
}

/// Between bearings, degrees.
fn turn(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

/// Tells whether territories meet in a box.
struct Meets<'a> {
    partition: &'a Partition,
    /// By tile: boxes are many and lie side by side.
    known: HashMap<(u8, u32, u32), bool>,
}

impl<'a> Meets<'a> {
    const FIRST: u8 = 8;
    /// Finer tiles, about 5 km wide, are not worth their number.
    const DEEPEST: u8 = 12;

    fn new(partition: &'a Partition) -> Self {
        Self {
            partition,
            known: HashMap::new(),
        }
    }

    /// `aside`: so many metres around the box too.
    fn at(&mut self, b: &BBox, aside: f64) -> bool {
        let up = aside / 110_000.0;
        let lat = b.min.lat_deg().abs().max(b.max.lat_deg().abs()).min(85.0);
        let side = up / lat.to_radians().cos();
        let corner = |lon: f64, lat: f64| {
            let c = Coord::from_degrees(lon.clamp(-180.0, 180.0), lat.clamp(-90.0, 90.0));
            WorldPoint::from_coord(c)
        };
        let nw = corner(b.min.lon_deg() - side, b.max.lat_deg() + up);
        let se = corner(b.max.lon_deg() + side, b.min.lat_deg() - up);
        // Tiles not smaller than the box: at most four have to do with it.
        let size = (se.x - nw.x).max(se.y - nw.y);
        let z = (size.leading_zeros() as u8).min(Self::DEEPEST);
        let tile = |v: u32| if z == 0 { 0 } else { v >> (32 - z) };
        (tile(nw.x)..=tile(se.x))
            .any(|x| (tile(nw.y)..=tile(se.y)).any(|y| self.tile(TileId { z, x, y })))
    }

    fn tile(&mut self, t: TileId) -> bool {
        // So large a box is looked into without asking.
        if t.z < Self::FIRST {
            return true;
        }
        let key = (t.z, t.x, t.y);
        if let Some(k) = self.known.get(&key) {
            return *k;
        }
        let up = TileId {
            z: t.z - 1,
            x: t.x / 2,
            y: t.y / 2,
        };
        let meets = self.tile(up) && matches!(self.partition.cover(t), Cover::Seam(_));
        self.known.insert(key, meets);
        meets
    }
}

fn coord(c: [i32; 2]) -> Coord {
    Coord::new(c[0], c[1])
}

/// Is one of the places, sorted by latitude, so near?
fn within(sorted: &[[i32; 2]], at: Coord, metres: f64) -> bool {
    // Millionths of a degree or finer: never less than the real reach.
    let reach = (metres / 110_000.0 * geocore::coord::SCALE) as i32;
    let first = sorted.partition_point(|c| c[1] < at.lat.saturating_sub(reach));
    sorted[first..]
        .iter()
        .take_while(|c| c[1] <= at.lat.saturating_add(reach))
        .any(|c| geodesy::distance(coord(*c), at) <= metres)
}

/// The same crossing as the graph on the other side has it. Both have the
/// whole road, but it may be cut or drawn a little differently there.
fn same_road<'a>(e: &Exit, set: usize, others: &'a [Exit]) -> Option<&'a Exit> {
    let reach = (SAME_ROAD / 110_000.0 * geocore::coord::SCALE) as i32;
    let first = others.partition_point(|o| o.at[1] < e.at[1].saturating_sub(reach));
    others[first..]
        .iter()
        .take_while(|o| o.at[1] <= e.at[1].saturating_add(reach))
        // Both bearings are out of their own country.
        .filter(|o| o.to == set && turn(o.ahead + 180.0, e.ahead) < 45.0)
        .map(|o| (geodesy::distance(coord(o.at), coord(e.at)), o))
        .filter(|(d, _)| *d <= SAME_ROAD)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, o)| o)
}

/// Finds roads that have a better one nearby. Neighbours without controls
/// share hundreds of roads, and a long way looks at all borders around.
/// `ways` lead to one country and are sorted by latitude.
fn thin(ways: &mut [Way]) {
    const FERRY: u8 = 15;
    const SECONDARY: u8 = 3;
    let large = |w: &Way| w.class <= SECONDARY || w.class == FERRY;
    let as_open = |w: &Way, o: &Way, p: [Profile; 2]| {
        p.iter()
            .all(|p| o.open[*p as usize] || !w.open[*p as usize])
    };
    let near = |w: &Way, o: &Way, metres: f64| geodesy::distance(w.at, o.at) <= metres;
    let side = |metres: f64| (metres / 110_000.0 * geocore::coord::SCALE) as i32;
    for i in 0..ways.len() {
        let w = &ways[i];
        let from = w.at.lat.saturating_sub(side(ASIDE[0]));
        let to = w.at.lat.saturating_add(side(ASIDE[0]));
        let first = ways.partition_point(|o| o.at.lat < from);
        let better = !large(w)
            && ways[first..]
                .iter()
                .take_while(|o| o.at.lat <= to)
                .any(|o| {
                    large(o)
                        && as_open(w, o, [Profile::Car, Profile::Truck])
                        && near(w, o, ASIDE[0])
                });
        // Without wheels to care for any road is good: one of those that
        // stand together.
        let from = w.at.lat.saturating_sub(side(ASIDE[1]));
        let known = ways[..i]
            .iter()
            .rev()
            .take_while(|o| o.at.lat >= from)
            .any(|o| {
                o.main[1]
                    && as_open(w, o, [Profile::Foot, Profile::Bicycle])
                    && near(w, o, ASIDE[1])
            });
        ways[i].main = [!better, !known];
    }
}

impl World {
    pub fn joins(&self, set: usize) -> bool {
        let router = self.members[set].router.as_ref();
        router.is_some_and(|r| r.joins())
    }

    pub fn countries(&self, set: usize) -> &[String] {
        let t = self.members[set].territory.as_ref();
        t.map_or(&[], |t| &t.countries)
    }

    /// Do people pass between them wherever there is a road?
    fn free(&self, a: usize, b: usize) -> bool {
        let (a, b) = (self.countries(a), self.countries(b));
        // Datasets may have more: Gibraltar is in that of Spain, without a
        // fence since July 2026
        // (<https://www.ibanet.org/Brexit-EU-UK-treaty-ushers-in-new-era-for-Gibraltar-as-border-controls-lifted>),
        // San Marino and the Vatican, open too, in that of Italy.
        let of = |s: &[String], g: &[&str]| s.iter().any(|c| g.contains(&c.as_str()));
        // Parts of one country, or a group without controls.
        a.iter().any(|c| b.contains(c)) || OPEN.iter().any(|g| of(a, g) && of(b, g))
    }

    /// Finds all that routes will need. A route that comes earlier waits for
    /// its own countries only. `old`: is this world no longer in use?
    pub fn learn_borders(&self, old: impl Fn() -> bool) {
        let begun = Instant::now();
        for set in 0..self.members.len() {
            if old() {
                return;
            }
            // Damaged data are told of when a route meets them.
            let _ = self.ways(set, &Cancel::default());
        }
        tracing::info!(ms = begun.elapsed().as_millis(), "the borders are known");
        let dir = &self.kept;
        let used: HashSet<PathBuf> = (0..self.members.len())
            .map(|n| self.kept_name(n, dir))
            .collect();
        for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if !used.contains(&f.path()) {
                let _ = std::fs::remove_file(f.path());
            }
        }
    }

    /// The name tells of the country and all whose data come near: only they
    /// decide where its border is.
    fn kept_name(&self, set: usize, dir: &Path) -> PathBuf {
        let mut h = blake3::Hasher::new();
        h.update(&EDITION.to_le_bytes());
        h.update(self.members[set].signature().as_bytes());
        let boxes = |n: usize| {
            let t = self.members[n].territory.as_ref();
            let all = t.map_or(&[][..], |t| &t.limits);
            all.iter().map(|p| BBox::of(p.outer.iter().copied()))
        };
        let own: Vec<BBox> = boxes(set).collect();
        for (n, d) in self.members.iter().enumerate() {
            if n != set && boxes(n).any(|b| own.iter().any(|o| o.intersects(&b))) {
                h.update(d.manifest.id.as_bytes()).update(&[0]);
                h.update(d.signature().as_bytes());
            }
        }
        dir.join(format!("{}.edge", h.finalize().to_hex()))
    }

    /// Looks through the border of a country, once.
    fn edge(&self, set: usize, cancel: &Cancel) -> Result<&Edge, RouteError> {
        let border = &self.borders[set];
        // Somebody may be at it: wait, but not for ever.
        let _busy = loop {
            if let Some(e) = border.edge.get() {
                return Ok(e);
            }
            match border.busy.try_lock() {
                Ok(b) => break b,
                Err(TryLockError::Poisoned(b)) => break b.into_inner(),
                Err(TryLockError::WouldBlock) if cancel.is_cancelled() => {
                    return Err(RouteError::Timeout);
                }
                Err(TryLockError::WouldBlock) => std::thread::sleep(WAIT),
            }
        };
        if let Some(e) = border.edge.get() {
            return Ok(e);
        }
        if cancel.is_cancelled() {
            return Err(RouteError::Timeout);
        }
        let ids = |n: usize| self.members[n].manifest.id.as_str();
        let path = self.kept_name(set, &self.kept);
        let known = read(&path).and_then(|kept| {
            let number = |id: &String| self.members.iter().position(|d| d.manifest.id == *id);
            let numbers: Vec<usize> = kept.ids.iter().map(number).collect::<Option<_>>()?;
            let mut edge = kept.edge;
            for e in &mut edge.exits {
                e.to = *numbers.get(e.to)?;
            }
            Some(edge)
        });
        let edge = match known {
            Some(e) => e,
            None => {
                // Not stopped when time is out: the next request has it.
                let edge = self.find_edge(set)?;
                let mut kept = Kept {
                    ids: Vec::new(),
                    edge: edge.clone(),
                };
                for e in &mut kept.edge.exits {
                    let id = ids(e.to);
                    let known = kept.ids.iter().position(|i| i == id);
                    e.to = known.unwrap_or_else(|| {
                        kept.ids.push(id.to_owned());
                        kept.ids.len() - 1
                    });
                }
                if let Err(e) = write(&path, &kept) {
                    tracing::warn!(error = %e, "what is known of a border cannot be kept");
                }
                edge
            }
        };
        Ok(border.edge.get_or_init(|| edge))
    }

    fn find_edge(&self, set: usize) -> Result<Edge, RouteError> {
        let mut edge = Edge::default();
        let Some(router) = self.members[set].router.as_ref().filter(|r| r.joins()) else {
            return Ok(edge);
        };
        // Where the territories do not meet nothing has to be read. A
        // checkpoint may stand a little aside.
        let meets = RefCell::new(Meets::new(&self.partition));
        let border = |b: &BBox| meets.borrow_mut().at(b, CHECKPOINT);
        router.roads_in(border, |road| {
            for (guard, end) in road
                .checkpoint
                .iter()
                .zip([road.line.first(), road.line.last()])
            {
                let end = end.filter(|_| *guard);
                edge.checkpoints.extend(end.map(|c| [c.lon, c.lat]));
            }
            if !Profile::ALL
                .iter()
                .any(|p| road.passes(*p, false) || road.passes(*p, true))
            {
                return;
            }
            if !meets
                .borrow_mut()
                .at(&BBox::of(road.line.iter().copied()), 0.0)
            {
                return;
            }
            for (at, a, b) in compose::crossing(&self.partition, road.line) {
                let (to, against) = match (a == set, b == set) {
                    (true, _) => (b, false),
                    (_, true) => (a, true),
                    _ => continue,
                };
                if !self.joins(to) {
                    continue;
                }
                let spot = road.spot(at);
                let line = road.bearing(&spot);
                edge.exits.push(Exit {
                    at: [at.lon, at.lat],
                    to,
                    door: (spot, against),
                    ahead: if against { line + 180.0 } else { line },
                    class: road.class,
                    through: road.through(),
                    post: road.large(),
                    out: Profile::ALL.map(|p| road.passes(p, against)),
                    back: Profile::ALL.map(|p| road.passes(p, !against)),
                });
            }
        })?;
        edge.exits.sort_by_key(|e| (e.at[1], e.at[0]));
        edge.checkpoints.sort_unstable_by_key(|c| (c[1], c[0]));
        edge.checkpoints.dedup();
        for e in edge.exits.iter_mut().filter(|e| e.post) {
            e.post = within(&edge.checkpoints, coord(e.at), CHECKPOINT)
                || router.has_checkpoint(&e.door.0, POST)?;
        }
        Ok(edge)
    }

    /// The same as [`World::ways`], if it need not be found now.
    pub fn known_ways(&self, set: usize) -> Option<&[Way]> {
        self.borders[set].ways.get().map(Vec::as_slice)
    }

    /// Roads out of a country. Where a border is guarded and has checkpoints
    /// only roads with one count: the others are tracks nobody may use to
    /// pass.
    pub fn ways(&self, set: usize, cancel: &Cancel) -> Result<&[Way], RouteError> {
        let border = &self.borders[set];
        if let Some(w) = border.ways.get() {
            return Ok(w);
        }
        let own = self.edge(set, cancel)?;
        let mut out: Vec<Way> = Vec::new();
        for to in own.exits.iter().map(|e| e.to).collect::<HashSet<_>>() {
            let other = self.edge(to, cancel)?;
            let first = out.len();
            for e in own.exits.iter().filter(|e| e.to == to) {
                let Some(same) = same_road(e, set, &other.exits) else {
                    continue;
                };
                let open = [0, 1, 2, 3].map(|p| e.out[p] && same.back[p]);
                if !open.contains(&true) {
                    continue;
                }
                let at = coord(e.at);
                out.push(Way {
                    at,
                    to,
                    out: e.door,
                    into: (same.door.0, !same.door.1),
                    class: e.class,
                    through: e.through,
                    main: [true; 2],
                    checkpoint: e.post
                        || same.post
                        || within(&own.checkpoints, at, CHECKPOINT)
                        || within(&other.checkpoints, at, CHECKPOINT),
                    open,
                });
            }
            if !self.free(set, to) && out[first..].iter().any(|w| w.checkpoint) {
                let mut n = 0;
                out.retain(|w| {
                    n += 1;
                    n <= first || w.checkpoint
                });
            } else {
                thin(&mut out[first..]);
            }
        }
        Ok(border.ways.get_or_init(|| out))
    }
}
