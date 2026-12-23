//! An independent answer to compare with: plain Dijkstra on the graph before
//! contraction. Not part of the API; used by tests and `examples/verify.rs`.

use crate::format::{NONE, STATE_MASK};
use crate::import::{self, Network};
use crate::query::{Search, Space};
use crate::route::{RouteError, Router};
use crate::states::{self, Base};
use crate::{Profile, cost};
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::path::Path;

pub struct Roads(Network);

impl Roads {
    /// `terrain` must be the file the graph was built with.
    pub fn read(pbf: &Path, terrain: Option<&Path>) -> anyhow::Result<Self> {
        Ok(Self(import::read(pbf, terrain, &|_, _| {})?))
    }
}

pub struct Reference {
    base: Base,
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
        Self {
            base: states::build(&roads.0, profile as usize),
        }
    }

    /// Keys are directed segments, or junctions on foot.
    pub fn keys(&self) -> Vec<u32> {
        (0..self.base.map.len() as u32)
            .filter(|k| self.base.map[*k as usize] != NONE)
            .collect()
    }

    pub fn tree(&self, key: u32, avoid: u32) -> Tree {
        let start = self.base.map[key as usize] & STATE_MASK;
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
                if a.kinds & avoid != 0 {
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
    avoid: u32,
    from: u32,
    to: u32,
) -> Result<Option<u32>, RouteError> {
    thread_local! {
        static SPACE: std::cell::RefCell<Space> = std::cell::RefCell::default();
    }
    let e = router.engine(profile)?;
    let search = Search {
        graph: e.graph,
        avoid,
    };
    let Some((_, start)) = e.graph.states(from).next() else {
        return Ok(None);
    };
    let mut best = None;
    for (_, goal) in e.graph.states(to) {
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
