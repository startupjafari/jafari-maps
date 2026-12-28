//! What can be reached in a given time, also over borders: the search of a
//! country goes on in its neighbours, all of them on one field.

use super::World;
use super::border::Way;
use super::route::Trouble;
use geocore::Coord;
use routing::{Cancel, Door, Field, Profile, Start, Waypoint, ZoneRequest};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Metres per second: hardly any way goes so far from its start faster.
const FAR: f64 = 25.0;

/// Roads into a country and when one is on them; `None`: it began here.
type Entries = Option<Vec<(Door, u32)>>;

pub struct Reached {
    pub field: Field,
    pub waypoint: Option<Waypoint>,
    /// Datasets whose roads were used, the first is that of the start.
    pub sets: Vec<usize>,
}

impl World {
    /// Could a way of this length come to another dataset? Finding the roads
    /// over all borders of a country takes longer than the answer itself.
    fn near_others(&self, set: usize, r: &ZoneRequest) -> bool {
        let minutes = r.minutes.iter().max().copied().unwrap_or(0);
        let far = match r.profile {
            Profile::Car | Profile::Truck => FAR,
            Profile::Bicycle => 8.0,
            Profile::Foot => 2.0,
        } * f64::from(minutes)
            * 60.0;
        let (rows, north) = (12, 111_000.0);
        let east = north * r.point[1].to_radians().cos().max(0.05);
        (-rows..=rows).any(|y| {
            (-rows..=rows).any(|x| {
                let [dx, dy] = [x, y].map(|v| f64::from(v) / f64::from(rows) * far);
                let lat = r.point[1] + dy / north;
                let lon = (r.point[0] + dx / east + 540.0).rem_euclid(360.0) - 180.0;
                let here = Coord::from_degrees(lon, lat);
                dx.hypot(dy) <= far && self.roads_at(here).is_some_and(|s| s != set)
            })
        })
    }

    fn zone(&self, r: &ZoneRequest, set: usize, cancel: &Cancel) -> Result<Reached, Trouble> {
        let mut field = Field::new(r);
        let mut waypoint = None;
        let mut used = vec![set];
        // By country: the roads into it, and when one is on them.
        let mut waiting: BTreeMap<usize, Vec<(Door, u32)>> = BTreeMap::new();
        let mut best: HashMap<(usize, usize), u32> = HashMap::new();
        let mut now: Option<(usize, Entries)> = Some((set, None));
        let near = self.near_others(set, r);
        while let Some((set, entries)) = now.take() {
            let failed = |e| Trouble::Route(Some(set), e);
            let router = self.members[set].router.as_ref();
            let router = router.ok_or(Trouble::NoRoads(0))?;
            let drives = matches!(r.profile, Profile::Car | Profile::Truck);
            let ways: Vec<&Way> = if near && self.joins(set) {
                let all = self.ways(set, cancel).map_err(failed)?.iter();
                all.filter(|w| w.open[r.profile as usize])
                    .filter(|w| w.checkpoint || w.through || !drives)
                    .collect()
            } else {
                Vec::new()
            };
            let doors: Vec<Door> = ways.iter().map(|w| w.out).collect();
            let start = match &entries {
                None => Start::Point,
                Some(all) => Start::Doors(all),
            };
            let (passed, on) = router
                .flood(r, &start, &doors, &mut field, cancel)
                .map_err(failed)?;
            waypoint = waypoint.or(on);
            for (n, (w, cost)) in ways.iter().zip(passed).enumerate() {
                let before = best.get(&(set, n)).copied().unwrap_or(u32::MAX);
                // Times only fall, so this comes to an end.
                if cost < before && self.joins(w.to) {
                    best.insert((set, n), cost);
                    waiting.entry(w.to).or_default().push((w.into, cost));
                }
            }
            // First where it is earliest: then little is done twice.
            let first = |all: &[(Door, u32)]| all.iter().map(|d| d.1).min();
            let next = waiting
                .iter()
                .min_by_key(|(_, all)| first(all))
                .map(|n| *n.0);
            if let Some(n) = next {
                used.push(n);
                now = Some((n, waiting.remove(&n)));
            }
        }
        let mut seen = BTreeSet::new();
        used.retain(|s| seen.insert(*s));
        Ok(Reached {
            field,
            waypoint,
            sets: used,
        })
    }

    pub fn zone_at(&self, r: &ZoneRequest, cancel: &Cancel) -> Result<Reached, Trouble> {
        r.check().map_err(|e| Trouble::Route(None, e))?;
        let at = Coord::from_degrees(r.point[0], r.point[1]);
        let set = self.roads_at(at).ok_or(Trouble::NoRoads(0))?;
        self.zone(r, set, cancel)
    }
}
