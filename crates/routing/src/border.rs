//! Roads for those who join several graphs: which of them pass a line on the
//! map, and where border checkpoints stand.

use crate::Profile;
use crate::format::{TREE, class, node, tree_levels};
use crate::reach::Spot;
use crate::route::{RouteError, Router};
use crate::snap;
use geocore::{BBox, Coord, geodesy};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

/// A road as [`Router::roads_in`] shows it.
pub struct Road<'a> {
    pub line: &'a [Coord],
    /// From 0, a motorway, to 15, a ferry; paths come after streets.
    pub class: u8,
    /// Kilometres per hour or the like by profile, along the line and
    /// against it; 0: closed.
    speed: [u8; 8],
    pub(crate) segment: u32,
    pub(crate) ends: [u32; 2],
    /// No through traffic, by profile.
    closed: [bool; 4],
    /// Whether the data show a border checkpoint at the first and the last
    /// point.
    pub checkpoint: [bool; 2],
}

impl Road<'_> {
    pub fn open(&self, p: Profile, against: bool) -> bool {
        self.speed[p as usize * 2 + usize::from(against)] > 0
    }

    /// Open to those who only pass through.
    pub fn passes(&self, p: Profile, against: bool) -> bool {
        self.open(p, against) && !self.closed[p as usize]
    }

    /// The place of the road nearest to a point.
    pub fn spot(&self, at: Coord) -> Spot {
        Spot {
            snap: snap::on_line(self.segment, self.line, at),
            ends: self.ends,
        }
    }

    /// Where the line goes at a place, degrees clockwise from north.
    pub fn bearing(&self, at: &Spot) -> f64 {
        let v = at.snap.vertex;
        geodesy::bearing(self.line[v], self.line[v + 1]).rem_euclid(360.0)
    }

    /// A motorway, a trunk or a primary road.
    pub fn large(&self) -> bool {
        self.class <= class::PRIMARY
    }

    /// Meant for driving from one place to another, unlike yards and tracks.
    pub fn through(&self) -> bool {
        self.class <= class::UNCLASSIFIED || self.class == class::FERRY
    }
}

impl Router {
    /// Shows all roads in those parts of the map that `look` agrees to. It is
    /// asked about boxes from large to small, so little is read in vain.
    pub fn roads_in(
        &self,
        look: impl Fn(&BBox) -> bool,
        mut show: impl FnMut(&Road),
    ) -> Result<(), RouteError> {
        let v = self.view()?;
        let levels = tree_levels(v.segs.len());
        let mut starts = Vec::with_capacity(levels.len());
        let mut sum = 0;
        for n in &levels {
            starts.push(sum);
            sum += n;
        }
        let mut line = Vec::new();
        let mut stack: Vec<(usize, usize)> = (0..levels.last().copied().unwrap_or(0))
            .map(|i| (levels.len() - 1, i))
            .collect();
        while let Some((level, i)) = stack.pop() {
            // A number that is not used has no box.
            let Some(b) = v.tree_box(starts[level] + i) else {
                continue;
            };
            let b = BBox {
                min: Coord::new(b[0], b[1]),
                max: Coord::new(b[2], b[3]),
            };
            if !look(&b) {
                continue;
            }
            if level > 0 {
                let below = i * TREE..((i + 1) * TREE).min(levels[level - 1]);
                stack.extend(below.map(|c| (level - 1, c)));
                continue;
            }
            for s in i * TREE..((i + 1) * TREE).min(v.segs.len()) {
                let Ok(seg) = v.segs.get(s) else {
                    continue;
                };
                v.points(s as u32, &mut line)?;
                let guard = |n| v.flags(n).is_ok_and(|f| f & node::BORDER != 0);
                show(&Road {
                    line: &line,
                    class: seg.class,
                    speed: seg.speed,
                    segment: s as u32,
                    ends: [seg.from, seg.to],
                    closed: Profile::ALL.map(|p| seg.restricted(p as usize)),
                    checkpoint: [guard(seg.from), guard(seg.to)],
                });
            }
        }
        Ok(())
    }

    /// Does a large road, followed from a place on it to both sides, come to
    /// a border checkpoint within so many metres? Checkpoints often stand on
    /// service roads beside it, so these are followed too, whatever their
    /// direction.
    pub fn has_checkpoint(&self, at: &Spot, metres: f64) -> Result<bool, RouteError> {
        let v = self.view()?;
        let mut queue = BinaryHeap::new();
        let mut known: HashMap<u32, u32> = HashMap::new();
        let whole = v.seg(at.snap.segment * 2)?.metres();
        for (n, share) in at
            .ends
            .into_iter()
            .zip([at.snap.share, 1.0 - at.snap.share])
        {
            queue.push(Reverse(((whole * share) as u32, n)));
        }
        while let Some(Reverse((gone, n))) = queue.pop() {
            if f64::from(gone) > metres {
                break;
            }
            if known.get(&n).is_some_and(|k| *k <= gone) {
                continue;
            }
            known.insert(n, gone);
            if v.flags(n)? & node::BORDER != 0 {
                return Ok(true);
            }
            for d in v.leaving(n)? {
                let seg = v.seg(d)?;
                if seg.class <= class::PRIMARY || seg.class == class::SERVICE {
                    let next = gone.saturating_add(seg.metres() as u32 + 1);
                    queue.push(Reverse((next, v.ends(d)?.1)));
                }
            }
        }
        Ok(false)
    }
}
