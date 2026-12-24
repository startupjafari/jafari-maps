//! One search over all countries: first what the user looks at and the places
//! the text names, then the others while there is time.

use super::World;
use crate::data::Dataset;
use geobuild::territory::BASE;
use geocore::{BBox, Coord, geodesy};
use geosearch::{Hit, SearchQuery};
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// For asking everybody else. What is near and what is named is searched
/// whatever it takes.
const TIME: Duration = Duration::from_millis(900);
/// With such a hit nobody else is asked.
const GOOD: f64 = 0.8;
/// Countries this near the point the user looks at, metres.
const NEAR: f64 = 150_000.0;
/// Countries that a text can name.
const NAMED: usize = 6;
/// The overview only knows large places: this much of a match is a name.
const NAME: f64 = 0.6;

#[derive(Debug, Serialize)]
pub struct Placed {
    #[serde(flatten)]
    pub hit: Hit,
    /// Which dataset it comes from: only in answers of the world.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dataset: Option<String>,
}

#[derive(Debug, Default, Serialize)]
pub struct Found {
    pub hits: Vec<Placed>,
    /// Not every country was asked: there was no time.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub partial: bool,
}

impl From<Vec<Hit>> for Found {
    fn from(hits: Vec<Hit>) -> Self {
        let own = |hit| Placed { hit, dataset: None };
        Self {
            hits: hits.into_iter().map(own).collect(),
            partial: false,
        }
    }
}

type Result<T> = std::result::Result<T, super::tiles::Damage>;

struct Asking<'a> {
    world: &'a World,
    query: &'a SearchQuery,
    asked: HashSet<usize>,
    found: Vec<(Option<usize>, Hit)>,
}

impl Asking<'_> {
    fn ask(&mut self, n: usize) -> Result<()> {
        if !self.asked.insert(n) {
            return Ok(());
        }
        let hits = search(&self.world.members[n], self.query)?;
        self.found.extend(hits.into_iter().map(|h| (Some(n), h)));
        Ok(())
    }

    fn best(&self) -> f64 {
        self.found.iter().map(|f| f.1.score).fold(0.0, f64::max)
    }
}

fn search(d: &Arc<Dataset>, q: &SearchQuery) -> Result<Vec<Hit>> {
    let Some(index) = &d.search else {
        return Ok(Vec::new());
    };
    index.search(q).map_err(super::tiles::damage(d))
}

/// A box that holds everything within so many metres.
fn around(c: Coord, metres: f64) -> BBox {
    let dy = metres / 110_574.0;
    let dx = (dy / c.lat_deg().to_radians().cos().max(0.05)).min(180.0);
    let (lon, lat) = (c.lon_deg(), c.lat_deg());
    BBox {
        min: Coord::from_degrees((lon - dx).max(-180.0), (lat - dy).max(-90.0)),
        max: Coord::from_degrees((lon + dx).min(180.0), (lat + dy).min(90.0)),
    }
}

fn at(h: &Hit) -> Coord {
    Coord::from_degrees(h.position[0], h.position[1])
}

/// The parts of a text that may name a town: all of it, what is between
/// commas, single words.
fn names(q: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![q.trim().to_owned()];
    out.extend(q.split(',').map(|p| p.trim().to_owned()));
    out.extend(q.split([',', ' ']).map(|p| p.trim().to_owned()));
    let mut seen = HashSet::new();
    out.retain(|p| p.chars().count() > 2 && seen.insert(p.clone()));
    out.truncate(8);
    out
}

impl World {
    pub fn find(&self, q: &SearchQuery) -> Result<Found> {
        let limit = q.limit.unwrap_or(10);
        if let Some(c) = geosearch::parse_coordinates(&q.q) {
            return self.find_at(q, c.at, c.swapped);
        }
        let mut a = Asking {
            world: self,
            query: q,
            asked: HashSet::new(),
            found: Vec::new(),
        };
        let from = match (q.lat, q.lon) {
            (Some(lat), Some(lon)) => Some(Coord::from_degrees(lon, lat)),
            _ => None,
        };
        if let Some(c) = from {
            for n in self.partition.sets_in(&around(c, NEAR)) {
                a.ask(n)?;
            }
        }
        // Where the places are that the overview knows by these names. Those
        // far from here must not lose to small places nearby.
        let mut named = Vec::new();
        for (i, text) in names(&q.q).into_iter().enumerate() {
            let whole = i == 0;
            let part = SearchQuery {
                q: text,
                limit: Some(if whole { limit.max(5) } else { 4 }),
                lat: q.lat.filter(|_| whole),
                lon: q.lon.filter(|_| whole),
                ..q.clone()
            };
            for h in search(&self.base, &part)? {
                if h.score >= NAME
                    && let Some(n) = self.partition.owner(at(&h))
                    && !named.contains(&n)
                {
                    named.push(n);
                }
                if whole {
                    a.found.push((None, h));
                }
            }
        }
        for n in named.into_iter().take(NAMED) {
            a.ask(n)?;
        }
        let mut partial = false;
        if a.best() < GOOD || q.bbox.is_some() {
            let until = Instant::now() + TIME;
            let area = q.bbox.map(|b| BBox {
                min: Coord::from_degrees(b[0], b[1]),
                max: Coord::from_degrees(b[2], b[3]),
            });
            let mut rest: Vec<usize> = match area {
                Some(b) => self.partition.sets_in(&b),
                None => (0..self.members.len()).collect(),
            };
            let far = |n: &usize| {
                let b = self.members[*n].bbox;
                from.map_or(0.0, |c| geodesy::distance(c, b.center()))
            };
            rest.sort_by(|a, b| far(a).total_cmp(&far(b)));
            for n in rest {
                if Instant::now() > until {
                    partial = true;
                    break;
                }
                a.ask(n)?;
                if a.best() >= GOOD && area.is_none() {
                    break;
                }
            }
        }
        Ok(Found {
            hits: self.choose(a, limit),
            partial,
        })
    }

    /// Neighbours have the same objects near a border: the one who answers
    /// for the place tells about it, if it was asked.
    fn choose(&self, a: Asking, limit: usize) -> Vec<Placed> {
        let asked = |n: &usize| a.asked.contains(n) && self.members[*n].search.is_some();
        let has_country = |h: &Hit| {
            let mut own = a.found.iter().filter(|f| f.0.is_some());
            own.any(|f| f.1.class == h.class && f.1.name == h.name)
        };
        let mut list: Vec<_> = a
            .found
            .iter()
            .filter(
                |(from, h)| match self.partition.owner(at(h)).filter(asked) {
                    // The overview has the names of countries.
                    Some(_) if from.is_none() => h.class == "country" && !has_country(h),
                    Some(n) => *from == Some(n),
                    None => true,
                },
            )
            .collect();
        list.sort_by(|a, b| b.1.score.total_cmp(&a.1.score));
        let mut seen = HashSet::new();
        list.retain(|(_, h)| seen.insert(h.id.clone()));
        list.into_iter()
            .take(limit)
            .map(|(from, h)| self.placed(*from, h.clone()))
            .collect()
    }

    fn placed(&self, from: Option<usize>, hit: Hit) -> Placed {
        let id = from.map_or(BASE, |n| self.members[n].manifest.id.as_str());
        Placed {
            hit,
            dataset: Some(id.to_owned()),
        }
    }

    /// A written point goes to its country. When the order of the numbers is
    /// not clear, a country that is installed decides.
    fn find_at(&self, q: &SearchQuery, c: Coord, swapped: Option<Coord>) -> Result<Found> {
        let mut c = c;
        if let Some(s) = swapped
            && self.partition.owner(c).is_none()
            && self.partition.owner(s).is_some()
        {
            c = s;
        }
        // Said so that it can be read in one way only.
        let q = SearchQuery {
            q: format!("N{:.7}, E{:.7}", c.lat_deg(), c.lon_deg())
                .replace("N-", "S")
                .replace("E-", "W"),
            ..q.clone()
        };
        let from = self.partition.owner(c);
        let d = from.map_or(&self.base, |n| &self.members[n]);
        let mut hits = search(d, &q)?;
        let mut source = from;
        if hits.is_empty() {
            hits = search(&self.base, &q)?;
            source = None;
        }
        Ok(Found {
            hits: hits.into_iter().map(|h| self.placed(source, h)).collect(),
            partial: false,
        })
    }

    /// The country of a place by the overview; `None` at sea.
    pub fn country(&self, c: Coord) -> Option<&BTreeMap<String, String>> {
        self.base.lands.as_ref()?.at(c)
    }

    pub fn reverse(&self, c: Coord, lang: &str, limit: usize) -> Result<Found> {
        let sets = self.partition.sets_at(c).into_iter().map(Some);
        for n in sets.chain([None]) {
            let d = n.map_or(&self.base, |n| &self.members[n]);
            let Some(index) = &d.search else { continue };
            let hits = index
                .reverse(c, lang, limit)
                .map_err(super::tiles::damage(d))?;
            if !hits.is_empty() {
                return Ok(Found {
                    hits: hits.into_iter().map(|h| self.placed(n, h)).collect(),
                    partial: false,
                });
            }
        }
        Ok(Found::default())
    }

    /// The settlement whose centre is nearest, of any country.
    pub fn nearest_settlement(&self, c: Coord, lang: &str) -> Result<Found> {
        // The overview knows only cities, but no country further away than
        // its nearest one has to be asked.
        let far = self.settlement_of(None, c, lang)?;
        let around = |metres: f64| {
            let lat = (metres / 111_000.0).min(90.0);
            let lon = lat / c.lat_deg().to_radians().cos().max(0.01);
            BBox {
                min: Coord::from_degrees(
                    (c.lon_deg() - lon).max(-180.0),
                    (c.lat_deg() - lat).max(-90.0),
                ),
                max: Coord::from_degrees(
                    (c.lon_deg() + lon).min(180.0),
                    (c.lat_deg() + lat).min(90.0),
                ),
            }
        };
        let mut asked = HashSet::new();
        let mut best: Option<(f64, bool, usize, Hit)> = None;
        // Those here first: what they know makes the circle small.
        for here in [true, false] {
            let sets = if here {
                self.partition.sets_at(c)
            } else {
                // Cities of the overview are some kilometres off.
                let known = best.as_ref().map(|b| b.0);
                let limit = known.or(far.as_ref().and_then(|h| h.distance).map(|d| d + 20_000.0));
                match limit {
                    Some(m) => self.partition.sets_in(&around(m)),
                    None => (0..self.members.len()).collect(),
                }
            };
            for n in sets {
                if !asked.insert(n) {
                    continue;
                }
                let Some(h) = self.settlement_of(Some(n), c, lang)? else {
                    continue;
                };
                let Some(d) = h.distance else { continue };
                // Of a village in the strip both have its own country speaks.
                let guest = self.owner_of(&h) != Some(n);
                if best.as_ref().is_none_or(|b| (d, guest) < (b.0, b.1)) {
                    best = Some((d, guest, n, h));
                }
            }
        }
        // A country knows its own cities better than the overview.
        let far = far.filter(|h| self.owner_of(h).is_none());
        let hit = match (best, far) {
            (Some(b), Some(f)) if f.distance.is_some_and(|d| d < b.0) => Some(self.placed(None, f)),
            (Some(b), _) => Some(self.placed(Some(b.2), b.3)),
            (None, Some(f)) => Some(self.placed(None, f)),
            (None, None) => None,
        };
        Ok(Found {
            hits: hit.into_iter().collect(),
            partial: false,
        })
    }

    fn owner_of(&self, h: &Hit) -> Option<usize> {
        let [lon, lat] = h.position;
        self.partition.owner(Coord::from_degrees(lon, lat))
    }

    fn settlement_of(&self, n: Option<usize>, c: Coord, lang: &str) -> Result<Option<Hit>> {
        let d = n.map_or(&self.base, |n| &self.members[n]);
        let Some(index) = &d.search else {
            return Ok(None);
        };
        index
            .nearest_settlement(c, lang)
            .map_err(super::tiles::damage(d))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_text_is_cut_into_names() {
        assert_eq!(super::names("Париж"), ["Париж"]);
        let all = super::names("улица Абая 10, Бишкек");
        assert_eq!(
            all,
            [
                "улица Абая 10, Бишкек",
                "улица Абая 10",
                "Бишкек",
                "улица",
                "Абая"
            ]
        );
        assert!(super::names("a, b").len() <= 1);
        assert!(super::names(&"слово разное ".repeat(50)).len() <= 8);
    }
}
