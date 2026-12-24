//! Roads for those who join several graphs: which of them pass a line on the
//! map, and where border checkpoints stand.

use crate::format::{TREE, class, node, tree_levels};
use crate::route::{RouteError, Router};
use crate::Profile;
use geocore::{BBox, Coord};
use std::collections::BTreeSet;

/// A road as [`Router::roads_in`] shows it.
pub struct Road<'a> {
    pub line: &'a [Coord],
    /// From 0, a motorway, to 15, a ferry; paths come after streets.
    pub class: u8,
    /// Kilometres per hour or the like by profile, along the line and
    /// against it; 0: closed.
    speed: [u8; 8],
}

impl Road<'_> {
    pub fn open(&self, p: Profile, against: bool) -> bool {
        self.speed[p as usize * 2 + usize::from(against)] > 0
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
                show(&Road {
                    line: &line,
                    class: seg.class,
                    speed: seg.speed,
                });
            }
        }
        Ok(())
    }

    /// Junctions where the data show a border checkpoint.
    pub fn checkpoints(&self) -> Result<Vec<Coord>, RouteError> {
        let v = self.view()?;
        let mut found = BTreeSet::new();
        for d in (0..v.segs.len() as u32).map(|s| s * 2) {
            // Numbers that are not used have no ends.
            let Ok((a, b)) = v.ends(d) else { continue };
            for n in [a, b] {
                if v.flags(n).is_ok_and(|f| f & node::BORDER != 0) {
                    found.insert(n);
                }
            }
        }
        found
            .into_iter()
            .map(|n| Ok(v.node(n)?))
            .collect::<Result<_, RouteError>>()
    }
}
