//! An independent answer to compare with: plain Dijkstra on the graph made
//! straight from the network. Not part of the API; used by tests and `examples/verify.rs`.

use crate::build::Numbering;
use crate::cancel::Cancel;
use crate::format::{NONE, STATE_MASK};
use crate::import::{self, Network};
use crate::query::Space;
use crate::route::{RouteError, Router};
use crate::states::{self, Base};
use crate::vehicle::Vehicle;
use crate::{Profile, cost, cut};
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::path::Path;

const SMALL: cut::Sizes = cut::Sizes {
    smallest: 5,
    growth: 3,
};

/// Like [`crate::build`], but with tiny cells: small maps then have several
/// levels of them.
pub fn build_small(pbf: &Path, terrain: Option<&Path>, out: &Path) -> anyhow::Result<crate::Stats> {
    crate::build::build_with(pbf, terrain, out, "{}", SMALL, false, &|_, _| {})
}

pub struct Roads(Network);

impl Roads {
    /// `terrain` must be the file the graph was built with; `small`: see
    /// [`build_small`].
    pub fn read(pbf: &Path, terrain: Option<&Path>, small: bool) -> anyhow::Result<Self> {
        let sizes = if small { SMALL } else { cut::SIZES };
        Ok(Self(import::read(pbf, terrain, sizes, false, &|_, _| {})?))
    }
}

pub struct Reference {
    base: Base,
    /// What the file calls the keys.
    keys: Vec<u32>,
}

/// Shortest costs from one key to everything.
pub struct Tree {
    dist: Vec<u32>,
    /// Best cost of coming back to the first state.
    cycle: u32,
    start: u32,
}

impl Reference {
    pub fn new(roads: &Roads, profile: Profile) -> Self {
        let of = Numbering::new(&roads.0);
        let base = states::build(&roads.0, profile as usize);
        let keys = (0..base.map.len() as u32).map(|k| match profile {
            Profile::Foot => of.nodes.file(k),
            _ => of.directed(k),
        });
        Self {
            keys: keys.collect(),
            base,
        }
    }

    fn own(&self, key: u32) -> u32 {
        self.keys.binary_search(&key).expect("a key of this graph") as u32
    }

    /// Keys are directed segments, or junctions on foot.
    pub fn keys(&self) -> Vec<u32> {
        (0..self.base.map.len() as u32)
            .filter(|k| self.base.map[*k as usize] != NONE)
            .map(|k| self.keys[k as usize])
            .collect()
    }

    /// Keys that some trucks cannot reach directly.
    pub fn limited(&self) -> Vec<u32> {
        let arcs = self.base.arcs.items().filter(|a| a.limit != 0);
        let mut keys: Vec<u32> = arcs.map(|a| self.keys[a.segment as usize]).collect();
        keys.sort_unstable();
        keys.dedup();
        keys
    }

    /// `vehicle` matters only for trucks.
    pub fn tree(&self, key: u32, avoid: u32, vehicle: Vehicle) -> Tree {
        let load = vehicle.load();
        let fits = |limit: u32| {
            load.is_some_and(|v| self.base.limits[limit as usize].lets(&v)) || limit == 0
        };
        let start = self.base.map[self.own(key) as usize] & STATE_MASK;
        let mut t = Tree {
            dist: vec![u32::MAX; self.base.arcs.count()],
            cycle: u32::MAX,
            start,
        };
        t.dist[start as usize] = 0;
        let mut queue = BinaryHeap::from([Reverse((0u32, start))]);
        while let Some(Reverse((d, v))) = queue.pop() {
            if d > t.dist[v as usize] {
                continue;
            }
            for a in self.base.arcs.row(v) {
                if a.kinds & avoid != 0 || !fits(a.limit) {
                    continue;
                }
                let n = d + a.weight;
                if a.to == start {
                    t.cycle = t.cycle.min(n);
                }
                if n < t.dist[a.to as usize] {
                    t.dist[a.to as usize] = n;
                    queue.push(Reverse((n, a.to)));
                }
            }
        }
        t
    }

    /// Cost of reaching a key after leaving the start of the tree.
    pub fn cost(&self, t: &Tree, key: u32) -> Option<u32> {
        let key = self.own(key);
        let first = self.base.map[key as usize];
        let from = self.base.extra.partition_point(|e| e[0] < key);
        let more = self.base.extra[from..]
            .iter()
            .take_while(|e| e[0] == key)
            .map(|e| e[1]);
        std::iter::once(first)
            .filter(|v| *v != NONE)
            .chain(more)
            .map(|v| match v & STATE_MASK {
                s if s == t.start => t.cycle,
                s => t.dist[s as usize],
            })
            .min()
            .filter(|c| *c != u32::MAX)
    }
}

/// The same cost found in the finished file. Also checks that the expanded
/// path is continuous and adds up to that cost.
pub fn file_cost(
    router: &Router,
    profile: Profile,
    (avoid, vehicle): (u32, Vehicle),
    from: u32,
    to: u32,
) -> Result<Option<u32>, RouteError> {
    thread_local! {
        static SPACE: std::cell::RefCell<Space> = std::cell::RefCell::default();
    }
    let e = router.engine(profile, Some(vehicle))?;
    let cancel = Cancel::default();
    let search = e.search(avoid, &cancel);
    let Some((_, start)) = e.states(from)?.first().copied() else {
        return Ok(None);
    };
    let mut best = None;
    for (_, goal) in e.states(to)? {
        let cycle = (goal == start).then_some(start);
        // On foot nobody needs to come back to the same junction.
        if cycle.is_some() && profile as usize == cost::FOOT {
            continue;
        }
        let found = SPACE
            .with_borrow_mut(|space| search.shortest(space, &[(start, 0)], &[(goal, 0)], cycle))?;
        let Some(p) = found else { continue };
        let sum: u32 = p.hops.iter().map(|h| h.weight).sum();
        let joined = p.hops.windows(2).all(|w| w[0].to == w[1].from);
        let ends = p.hops.first().is_some_and(|h| h.from == start)
            && p.hops.last().is_some_and(|h| h.to == goal);
        if sum != p.cost || !joined || !ends {
            return Err(crate::format::Damaged.into());
        }
        best = Some(best.map_or(p.cost, |b: u32| b.min(p.cost)));
    }
    Ok(best)
}

/// Lines of the segments as they are in the file, in its order.
pub fn lines(graph: &Path) -> anyhow::Result<Vec<Vec<geocore::Coord>>> {
    let file = geoformat::Container::open(graph, geoformat::FileKind::Graph)?;
    let view = crate::format::View::new(&file)?;
    // Some rows are no segments: they fill up their page.
    let line = |i| {
        let mut out = Vec::new();
        view.points(i, &mut out).is_ok().then_some(out)
    };
    Ok((0..view.segs.len() as u32).filter_map(line).collect())
}
