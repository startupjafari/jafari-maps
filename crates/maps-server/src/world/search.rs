//! One search over all countries: what the user looks at, the places the text
//! names, and those whose dictionaries know the words; the others only when
//! nothing good was found.

use super::World;
use super::tiles::{Damage, damage};
use crate::data::Dataset;
use geobuild::territory::BASE;
use geocore::{BBox, Coord};
use geosearch::{Hit, Promise, SearchQuery};
use serde::Serialize;
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, LazyLock, Mutex};
use std::time::{Duration, Instant};

/// For all of it. What has not answered by then is still being read from a
/// slow disk: better to say what is known than to fail at the deadline of
/// the request, which is later.
const LIMIT: Duration = Duration::from_millis(3500);
/// For asking the countries that only may know something.
const TIME: Duration = Duration::from_millis(900);
/// With such a hit countries that do not know the words are not asked.
const GOOD: f64 = 0.8;
/// Countries this near the point the user looks at, metres.
const NEAR: f64 = 150_000.0;
/// Countries that a text can name.
const NAMED: usize = 6;
/// The overview only knows large places: this much of a match is a name.
const NAME: f64 = 0.6;
/// Countries that know the words are asked up to this many when a good hit is
/// there already.
const ENOUGH: usize = 24;
/// Asked at once: fewer than the crew, for the best ones to answer sooner.
const AHEAD: usize = 3;
/// A hit may be this much better than its promise, which knows nothing of
/// names in many languages.
const FAME: f64 = 0.06;
/// What a hit far from the user loses to the promise, which has no distance.
const FAR: f64 = 0.12;
/// Hits hardly reach more: 0.95–0.96 is a capital asked by its name.
const TOP: f64 = 0.96;
/// The longest wait between two pieces of the dictionaries.
const REST: Duration = Duration::from_millis(500);
/// Threads that search in countries, for all requests together.
const CREW: usize = 8;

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

type Result<T> = std::result::Result<T, Damage>;
type Job = Box<dyn FnOnce() + Send>;
type Ask = fn(&Arc<Dataset>, &SearchQuery) -> Result<Vec<Hit>>;

/// The queues are not bounded: a request has at most two jobs for a country,
/// and the number of requests is limited before.
#[derive(Default)]
struct Jobs {
    /// Taken and not done yet.
    running: usize,
    searches: VecDeque<Job>,
    promises: VecDeque<Job>,
}

struct Crew {
    jobs: Mutex<Jobs>,
    more: Condvar,
}

impl Crew {
    fn give(&self, promise: bool, job: Job) {
        let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        if promise {
            jobs.promises.push_back(job);
        } else {
            jobs.searches.push_back(job);
        }
        drop(jobs);
        self.more.notify_one();
    }

    fn done(&self) {
        let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        jobs.running -= 1;
    }

    fn busy(&self) -> bool {
        let jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        jobs.running > 0 || !jobs.searches.is_empty() || !jobs.promises.is_empty()
    }

    /// Searches go first: with many clients the promises of two hundred
    /// countries for one of them would keep all the others waiting.
    fn take(&self) -> Job {
        let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            let j = &mut *jobs;
            if let Some(job) = j.searches.pop_front().or_else(|| j.promises.pop_front()) {
                j.running += 1;
                return job;
            }
            jobs = self.more.wait(jobs).unwrap_or_else(|e| e.into_inner());
        }
    }
}

static JOBS: LazyLock<Arc<Crew>> = LazyLock::new(|| {
    let crew = Arc::new(Crew {
        jobs: Mutex::default(),
        more: Condvar::new(),
    });
    for i in 0..CREW {
        let own = crew.clone();
        let work = move || {
            loop {
                let job = own.take();
                // One bad country must not cost a thread.
                let _ = catch_unwind(AssertUnwindSafe(job));
                own.done();
            }
        };
        let name = format!("countries-{i}");
        if let Err(e) = std::thread::Builder::new().name(name).spawn(work) {
            tracing::error!(error = %e, "no thread for the search in countries");
        }
    }
    crew
});

/// Questions to several countries at once.
struct Answers<T> {
    tx: Sender<(usize, Result<T>)>,
    rx: Receiver<(usize, Result<T>)>,
    left: usize,
}

impl<T> Default for Answers<T> {
    fn default() -> Self {
        let (tx, rx) = channel();
        Answers { tx, rx, left: 0 }
    }
}

impl<T> Answers<T> {
    /// The next one in the order of their arrival; `None` when all are here
    /// or it is too late.
    fn next(&mut self, until: Instant) -> Option<(usize, Result<T>)> {
        if self.left == 0 {
            return None;
        }
        let wait = until.saturating_duration_since(Instant::now());
        let a = self.rx.recv_timeout(wait).ok()?;
        self.left -= 1;
        Some(a)
    }
}

/// The countries that a text names.
struct Named {
    sets: Vec<usize>,
    /// Those of a country whose own name is in the text, with what is left.
    of_country: Vec<(usize, Arc<SearchQuery>)>,
}

struct Asking<'a> {
    world: &'a World,
    query: Arc<SearchQuery>,
    asked: HashSet<usize>,
    /// Those that did answer.
    answered: HashSet<usize>,
    found: Vec<(Option<usize>, Hit)>,
    /// Nobody waits any more.
    stop: Arc<AtomicBool>,
}

impl Drop for Asking<'_> {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Asking<'_> {
    /// One question more.
    fn more<T: Send + 'static>(
        &self,
        answers: &mut Answers<T>,
        n: usize,
        query: &Arc<SearchQuery>,
        ask: fn(&Arc<Dataset>, &SearchQuery) -> Result<T>,
    ) {
        JOBS.give(false, self.job(answers, n, query, ask));
    }

    fn job<T: Send + 'static>(
        &self,
        answers: &mut Answers<T>,
        n: usize,
        query: &Arc<SearchQuery>,
        ask: fn(&Arc<Dataset>, &SearchQuery) -> Result<T>,
    ) -> Job {
        let (tx, stop) = (answers.tx.clone(), self.stop.clone());
        let (query, d) = (query.clone(), self.world.members[n].clone());
        answers.left += 1;
        Box::new(move || {
            if !stop.load(Ordering::Relaxed) {
                let _ = tx.send((n, ask(&d, &query)));
            }
        })
    }

    fn promises(&self, sets: &[usize]) -> Answers<Promise> {
        let mut answers = Answers::default();
        for n in sets {
            JOBS.give(true, self.job(&mut answers, *n, &self.query, promise));
        }
        answers
    }

    /// Begins the search in those that were not asked yet.
    fn search(&mut self, mut sets: Vec<usize>, ask: Ask) -> Answers<Vec<Hit>> {
        sets.retain(|n| self.asked.insert(*n));
        let mut answers = Answers::default();
        for n in sets {
            self.more(&mut answers, n, &self.query, ask);
        }
        answers
    }

    fn add(&mut self, n: usize, hits: Result<Vec<Hit>>) -> Result<()> {
        self.answered.insert(n);
        self.found.extend(hits?.into_iter().map(|h| (Some(n), h)));
        Ok(())
    }

    fn collect(&mut self, mut answers: Answers<Vec<Hit>>, until: Instant) -> Result<()> {
        while let Some((n, hits)) = answers.next(until) {
            self.add(n, hits)?;
        }
        Ok(())
    }

    /// Asks those that know all the words, the best promise first, until none
    /// of the others can have anything better than what is found. Was there
    /// too little time?
    fn ask_known(
        &mut self,
        sets: &[usize],
        promised: &[Promise],
        far: bool,
        limit_at: Instant,
    ) -> Result<bool> {
        let less = if far { FAR } else { 0.0 };
        let hope = |n: usize| f64::from(promised[n].score) + FAME - less;
        let enough = limit_at.min(Instant::now() + TIME);
        let mut answers = Answers::default();
        let mut waiting: Vec<usize> = Vec::new();
        let mut next = 0;
        loop {
            let best = self.best();
            let good = best >= GOOD;
            let worth = |n: usize| !good || hope(n) >= best;
            waiting.retain(|n| worth(*n));
            let more = sets.get(next).copied();
            let more = more.filter(|n| worth(*n) && (!good || next < ENOUGH));
            if waiting.len() < AHEAD
                && let Some(n) = more
            {
                next += 1;
                waiting.push(n);
                self.more(&mut answers, n, &self.query, search_known);
                continue;
            }
            if waiting.is_empty() {
                return Ok(false);
            }
            // The one that promises more than all found is worth the wait.
            let better = |n: &usize| f64::from(promised[*n].score) - less > best + 0.01;
            let until = if good && !waiting.iter().any(better) {
                enough
            } else {
                limit_at
            };
            let Some((n, hits)) = answers.next(until) else {
                return Ok(true);
            };
            waiting.retain(|w| *w != n);
            self.asked.insert(n);
            self.add(n, hits)?;
        }
    }

    fn best(&self) -> f64 {
        self.found.iter().map(|f| f.1.score).fold(0.0, f64::max)
    }
}

fn search(d: &Arc<Dataset>, q: &SearchQuery) -> Result<Vec<Hit>> {
    let Some(index) = &d.search else {
        return Ok(Vec::new());
    };
    index.search(q).map_err(damage(d))
}

/// In those that promise to know every word.
fn search_known(d: &Arc<Dataset>, q: &SearchQuery) -> Result<Vec<Hit>> {
    let Some(index) = &d.search else {
        return Ok(Vec::new());
    };
    index.search_known(q).map_err(damage(d))
}

/// Without the name of the country: what is left may have mistakes.
fn search_named(d: &Arc<Dataset>, q: &SearchQuery) -> Result<Vec<Hit>> {
    match promise(d, q)?.complete {
        true => search_known(d, q),
        false => search(d, q),
    }
}

fn promise(d: &Arc<Dataset>, q: &SearchQuery) -> Result<Promise> {
    let Some(index) = &d.search else {
        return Ok(Promise::default());
    };
    index.promise(q).map_err(damage(d))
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

/// The text without the name of its country at the beginning or the end: the
/// addresses of a country do not repeat it.
fn without(text: &str, country: &BTreeMap<String, String>) -> Option<String> {
    let text = text.to_lowercase();
    let sep = |c: char| c == ',' || c.is_whitespace();
    let mut names: Vec<_> = country.values().map(|n| n.to_lowercase()).collect();
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    for name in names.iter().filter(|n| !n.is_empty()) {
        let last = text.strip_suffix(name).filter(|t| t.ends_with(sep));
        let first = || text.strip_prefix(name).filter(|t| t.starts_with(sep));
        if let Some(rest) = last.or_else(first) {
            let rest = rest.trim_matches(sep);
            return (!rest.is_empty()).then(|| rest.to_owned());
        }
    }
    None
}

impl World {
    pub fn find(&self, q: &SearchQuery) -> Result<Found> {
        let limit = q.limit.unwrap_or(10);
        if let Some(c) = geosearch::parse_coordinates(&q.q) {
            return self.find_at(q, c.at, c.swapped);
        }
        let limit_at = Instant::now() + LIMIT;
        let mut a = Asking {
            world: self,
            query: Arc::new(q.clone()),
            asked: HashSet::new(),
            answered: HashSet::new(),
            found: Vec::new(),
            stop: Arc::default(),
        };
        let from = match (q.lat, q.lon) {
            (Some(lat), Some(lon)) => Some(Coord::from_degrees(lon, lat)),
            _ => None,
        };
        let near = from.map_or(Vec::new(), |c| self.partition.sets_around(c, NEAR));
        let near = a.search(near, search);
        let Named {
            sets: named,
            of_country,
        } = self.named(&mut a, limit)?;
        let mut country = Answers::default();
        for (n, query) in of_country {
            if a.asked.insert(n) {
                a.more(&mut country, n, &query, search_named);
            }
        }
        let all = 0..self.members.len();
        let mut rest: Vec<usize> = match q.bbox {
            Some(b) => self.partition.sets_in(&BBox {
                min: Coord::from_degrees(b[0], b[1]),
                max: Coord::from_degrees(b[2], b[3]),
            }),
            None => all.collect(),
        };
        rest.retain(|n| !a.asked.contains(n));
        // In a box everybody is asked anyway; the nearest pharmacy is not in
        // another country.
        let here = from.is_some() && geosearch::is_category(&q.q);
        let sets = if q.bbox.is_some() || here {
            &[][..]
        } else {
            &rest
        };
        // With a position the best promise may be worth less than what is
        // found here: then nobody has to be asked for one.
        let mut promises = Answers::default();
        if from.is_none() {
            promises = a.promises(sets);
        }
        a.collect(near, limit_at)?;
        a.collect(country, limit_at)?;
        if from.is_some() {
            if a.best() >= TOP + FAME - FAR && q.bbox.is_none() {
                rest.retain(|n| named.contains(n));
            }
            if !(q.bbox.is_some() || here) {
                promises = a.promises(&rest);
            }
        }
        if here && a.found.iter().any(|f| f.0.is_some()) {
            rest.clear();
        }

        // Good hits do not wait long for better ones.
        let enough = limit_at.min(Instant::now() + TIME);
        let until = if a.best() < GOOD { limit_at } else { enough };
        let mut promised = vec![Promise::default(); self.members.len()];
        let mut partial = false;
        while let Some((n, p)) = promises.next(until) {
            promised[n] = p?;
        }
        partial |= promises.left > 0;
        let far = |n: usize| from.map_or(0.0, |c| self.partition.distance(n, c));
        rest.sort_by(|&x, &y| {
            let (p, r) = (&promised[x], &promised[y]);
            r.complete
                .cmp(&p.complete)
                .then_with(|| match p.complete {
                    true => r.score.total_cmp(&p.score),
                    false => (named.contains(&y).cmp(&named.contains(&x)))
                        .then_with(|| far(x).total_cmp(&far(y))),
                })
                .then_with(|| r.score.total_cmp(&p.score))
        });
        let known = rest.partition_point(|n| promised[*n].complete);
        let (known, others) = rest.split_at(known);
        partial |= a.ask_known(known, &promised, from.is_some(), limit_at)?;
        let until = limit_at.min(Instant::now() + TIME);
        // The names in the text may have mistakes: those countries are asked
        // in any case, but this search is long and goes after the short ones.
        let named = others.iter().take_while(|n| named.contains(n)).count();
        let (named, others) = others.split_at(named);
        let answers = a.search(named.to_vec(), search);
        a.collect(answers, if a.best() < GOOD { limit_at } else { until })?;
        let until = limit_at.min(Instant::now() + TIME);
        for sets in others.chunks(CREW) {
            if a.best() >= GOOD && q.bbox.is_none() {
                break;
            }
            if Instant::now() > until {
                partial = true;
                break;
            }
            let answers = a.search(sets.to_vec(), search);
            a.collect(answers, until)?;
        }
        partial |= a.asked.len() > a.answered.len();
        Ok(Found {
            hits: self.choose(&a, limit),
            partial,
        })
    }

    /// Reads the dictionaries of all countries into the memory of the system,
    /// where it may drop them again: from a slow disk a promise is a dozen of
    /// waits otherwise. Half of the time the disk is left to others, and all
    /// of it while somebody searches. `old` tells that nobody needs it now.
    pub fn warm_search(&self, old: impl Fn() -> bool) {
        let start = Instant::now();
        let mut more = |took: Duration| {
            std::thread::sleep(took.min(REST));
            // Somebody always searches on a busy server: not for ever.
            let until = Instant::now() + REST;
            while JOBS.busy() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(20));
            }
            !old()
        };
        for index in self.members.iter().filter_map(|d| d.search.as_ref()) {
            // Damage is reported by the search that meets it.
            let _ = index.warm(&mut more);
            if old() {
                return;
            }
        }
        let ms = start.elapsed().as_millis() as u64;
        tracing::info!(version = %self.version, ms, "dictionaries of the world are read");
    }

    /// Where the places are that the overview knows by the names in the text.
    /// Those far from here must not lose to small places nearby.
    fn named(&self, a: &mut Asking, limit: usize) -> Result<Named> {
        let q = a.query.clone();
        let mut named = Vec::new();
        let mut of_country: Vec<(usize, Arc<SearchQuery>)> = Vec::new();
        for (i, text) in names(&q.q).into_iter().enumerate() {
            let whole = i == 0;
            let part = SearchQuery {
                q: text,
                limit: Some(if whole { limit.max(5) } else { 4 }),
                lat: q.lat.filter(|_| whole),
                lon: q.lon.filter(|_| whole),
                ..(*q).clone()
            };
            for h in search(&self.base, &part)? {
                if h.score >= NAME
                    && let Some(n) = self.partition.owner(at(&h))
                    && !named.contains(&n)
                    && !of_country.iter().any(|o| o.0 == n)
                {
                    match self.country(at(&h)).and_then(|c| without(&q.q, c)) {
                        Some(text) => {
                            let q = SearchQuery {
                                q: text,
                                ..(*q).clone()
                            };
                            of_country.push((n, Arc::new(q)));
                        }
                        None => named.push(n),
                    }
                }
                if whole {
                    a.found.push((None, h));
                }
            }
        }
        named.truncate(NAMED);
        of_country.truncate(NAMED);
        Ok(Named {
            sets: named,
            of_country,
        })
    }

    /// Neighbours have the same objects near a border: the one who answers
    /// for the place tells about it, if it was asked.
    fn choose(&self, a: &Asking, limit: usize) -> Vec<Placed> {
        let asked = |n: &usize| a.answered.contains(n) && self.members[*n].search.is_some();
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
        // Equal ones not by who was faster; the order of one country stays.
        list.sort_by(|a, b| b.1.score.total_cmp(&a.1.score).then(a.0.cmp(&b.0)));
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
            let hits = index.reverse(c, lang, limit).map_err(damage(d))?;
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
                    Some(m) => self.partition.sets_around(c, m),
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
        index.nearest_settlement(c, lang).map_err(damage(d))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_cut_into_names() {
        assert_eq!(names("Париж"), ["Париж"]);
        let all = names("улица Абая 10, Бишкек");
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
        assert!(names("a, b").len() <= 1);
        assert!(names(&"слово разное ".repeat(50)).len() <= 8);
    }

    #[test]
    fn the_country_is_taken_out_of_the_text() {
        let names = [("en", "France"), ("ru", "Франция")];
        let names = names.map(|(l, n)| (l.to_owned(), n.to_owned()));
        let names = BTreeMap::from(names);
        for (text, left) in [
            ("Париж, Франция", Some("париж")),
            ("france Paris", Some("paris")),
            ("Лувр Париж Франция", Some("лувр париж")),
            ("Франция", None),
            ("Paris", None),
            ("Île-de-France", None),
        ] {
            assert_eq!(without(text, &names).as_deref(), left, "{text}");
        }
    }
}
