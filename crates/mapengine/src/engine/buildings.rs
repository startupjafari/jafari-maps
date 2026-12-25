//! Buildings that stand out: selected ones, and all of them by their height.

use super::Engine;
use super::tiles::Slot;
use crate::cover::Piece;
use crate::prepare::{Block, UNKNOWN};
use crate::style::{SELECTED, rgb};
use geocore::FeatureId;
use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};

/// Colours by height, `0xRRGGBB`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct HeightColors {
    /// From this height on, decimetres, ascending; lower than the first one
    /// is like the first one.
    pub steps: Vec<(u32, u32)>,
    /// The data says nothing about the height.
    pub unknown: u32,
}

impl HeightColors {
    fn of(&self, height: u32) -> u32 {
        if height == UNKNOWN {
            return self.unknown;
        }
        let i = self.steps.partition_point(|s| s.0 <= height);
        self.steps
            .get(i.saturating_sub(1))
            .map_or(self.unknown, |s| s.1)
    }
}

/// How much of the colour of a building gives way: walls and roofs stay
/// different in both.
const SHARE: [f32; 2] = [0.82, 0.78];

#[derive(Default)]
pub(super) struct Paints {
    selected: Vec<FeatureId>,
    heights: Option<HeightColors>,
    /// Selected ones together with the buildings of selected parts.
    whole: HashSet<u64>,
    /// [`Engine::edition`] that `whole` was found for.
    edition: u64,
    /// Of what is painted now; 0 = nothing.
    version: u64,
}

fn texel(color: u32, share: f32) -> [u8; 4] {
    let [r, g, b] = rgb(color).map(|v| (v * 255.0).round() as u8);
    [r, g, b, (share * 255.0) as u8]
}

impl Engine {
    /// Whole buildings with all their parts; objects that are no buildings
    /// are left alone. An organisation that is mapped as a building has its
    /// id.
    pub fn set_selected(&mut self, ids: Vec<FeatureId>) {
        if ids != self.paints.selected {
            self.paints.selected = ids;
            self.repaint_all();
        }
    }

    /// `None`: the colours of the style.
    pub fn set_height_colors(&mut self, c: Option<HeightColors>) {
        if c != self.paints.heights {
            self.paints.heights = c;
            self.repaint_all();
        }
    }

    fn repaint_all(&mut self) {
        self.edition += 1;
        self.dirty = true;
    }

    fn whole(&self) -> HashSet<u64> {
        let mut all: HashSet<u64> = self.paints.selected.iter().map(|i| i.0).collect();
        if all.is_empty() {
            return all;
        }
        // The outline of the building may lie in another tile than its part.
        let mut owners = Vec::new();
        for s in self.tiles.values() {
            if let Slot::Ready(t) = s {
                let own = t.blocks.iter().filter(|b| b.owner != 0);
                owners.extend(own.filter(|b| all.contains(&b.id)).map(|b| b.owner));
            }
        }
        all.extend(owners);
        all
    }

    /// Before the frame is put together: paints the tiles it shows.
    pub(super) fn paint(&mut self, pieces: &[Piece]) {
        let some = !self.paints.selected.is_empty() || self.paints.heights.is_some();
        if !some && self.paints.version == 0 {
            return;
        }
        if self.paints.edition != self.edition {
            self.paints.whole = self.whole();
            self.paints.edition = self.edition;
        }
        let theme = self.look.theme as usize;
        let version = if some {
            let mut h = DefaultHasher::new();
            let mut ids: Vec<_> = self.paints.whole.iter().collect();
            ids.sort_unstable();
            (ids, &self.paints.heights, theme).hash(&mut h);
            h.finish().max(1)
        } else {
            0
        };
        if version != self.paints.version {
            self.paints.version = version;
            // The slices show buildings as well while these are flat.
            self.edition += 1;
            self.paints.edition = self.edition;
        }
        let Paints { whole, heights, .. } = &self.paints;
        let color = |b: &Block| {
            if whole.contains(&b.id) || whole.contains(&b.owner) {
                Some(texel(SELECTED[theme], SHARE[0]))
            } else {
                heights.as_ref().map(|h| texel(h.of(b.height), SHARE[1]))
            }
        };
        // What is out of sight waits, unless there is only something to free.
        let ids: Vec<_> = if version == 0 {
            self.tiles.keys().copied().collect()
        } else {
            pieces.iter().map(|p| p.place.id).collect()
        };
        for id in ids {
            let Some(Slot::Ready(t)) = self.tiles.get_mut(&id) else {
                continue;
            };
            if t.painted == version {
                continue;
            }
            t.painted = version;
            let mut out: Vec<[u8; 4]> = Vec::new();
            for b in &t.blocks {
                if let Some(c) = color(b) {
                    if out.is_empty() {
                        let last = t.blocks.iter().map(|b| b.start + b.count).max();
                        out = vec![[0; 4]; last.unwrap_or(0) as usize];
                    }
                    out[b.start as usize..(b.start + b.count) as usize].fill(c);
                }
            }
            self.renderer
                .paint(&mut t.gpu, (!out.is_empty()).then_some(&out[..]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heights_have_their_colours() {
        let c = HeightColors {
            steps: vec![(0, 1), (100, 2), (300, 3)],
            unknown: 9,
        };
        let found = [0, 99, 100, 299, 300, 20_000, UNKNOWN].map(|h| c.of(h));
        assert_eq!(found, [1, 1, 2, 2, 3, 3, 9]);
        let none = HeightColors { steps: vec![], ..c };
        assert_eq!(none.of(5), 9);
    }
}
