//! Groups of nearby points. From the closest zoom outwards every point takes
//! in the free ones within a radius, so the groups of a zoom are always made
//! of whole groups of the next one and nothing jumps while zooming.

use crate::camera::World;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clustering {
    /// CSS pixels.
    pub radius: f64,
    /// Above this zoom every point is alone.
    pub max_zoom: u8,
    /// Fewer points stay as they are.
    pub min_points: u32,
    pub text_color: [f32; 4],
}

/// A point or a group, and the whole zooms at which it is shown.
#[derive(Clone, Copy, Debug)]
pub struct Node {
    pub at: World,
    pub count: u32,
    /// Index of the point or ready group; otherwise of the first point.
    pub index: u32,
    pub from: u8,
    pub to: u8,
    /// Corners of the box around the points.
    pub min: World,
    pub max: World,
}

/// Shown at every zoom from its own `from`.
pub const ALONE: u8 = u8::MAX;

impl Node {
    pub fn is_group(&self) -> bool {
        self.count > 1
    }

    /// Made here, not given by the application.
    pub fn is_made(&self) -> bool {
        self.is_group() && self.to != ALONE
    }
}

/// `counts` tells how many objects each point already stands for; empty: one.
pub fn build(points: &[World], counts: &[u32], c: &Clustering) -> Vec<Node> {
    let mut nodes: Vec<Node> = points
        .iter()
        .zip(0..)
        .map(|(&at, index)| Node {
            at,
            count: counts.get(index as usize).map_or(1, |n| (*n).max(1)),
            index,
            from: 0,
            to: ALONE,
            min: at,
            max: at,
        })
        .collect();
    let mut active: Vec<u32> = (0..nodes.len() as u32).collect();
    let mut taken: Vec<bool> = Vec::new();
    let mut order: Vec<(u64, u32)> = Vec::new();
    let mut around: Vec<[[u32; 2]; 3]> = Vec::new();
    for zoom in (0..=c.max_zoom.min(24)).rev() {
        let r = c.radius / (512.0 * f64::from(zoom).exp2());
        // Column, then row; one more than the cell, so that neighbours of the
        // first ones exist.
        let cell = |w: World| {
            let [x, y] = [w.x, w.y].map(|v| (v / r) as u32 as u64 + 1);
            x << 32 | y
        };
        order.clear();
        order.extend(
            active
                .iter()
                .zip(0..)
                .map(|(&n, i)| (cell(nodes[n as usize].at), i)),
        );
        order.sort_unstable();
        // Neighbours of a cell are three runs of the sorted list. The runs
        // only move forward from cell to cell, so one pass finds them all.
        around.clear();
        around.resize(active.len(), [[0; 2]; 3]);
        let (mut run, mut last) = ([[0usize; 2]; 3], None);
        for &(key, i) in &order {
            if last != Some(key) {
                last = Some(key);
                for (k, [from, to]) in run.iter_mut().enumerate() {
                    let middle = key - (1 << 32) + ((k as u64) << 32);
                    while order.get(*from).is_some_and(|o| o.0 < middle - 1) {
                        *from += 1;
                    }
                    *to = (*to).max(*from);
                    while order.get(*to).is_some_and(|o| o.0 <= middle + 1) {
                        *to += 1;
                    }
                }
            }
            around[i as usize] = run.map(|r| r.map(|v| v as u32));
        }
        taken.clear();
        taken.resize(active.len(), false);
        let mut next = Vec::with_capacity(active.len());
        let mut near = Vec::new();
        for i in 0..active.len() {
            if taken[i] {
                continue;
            }
            taken[i] = true;
            let own = nodes[active[i] as usize];
            near.clear();
            let mut count = own.count;
            for [from, to] in around[i] {
                for &(_, j) in &order[from as usize..to as usize] {
                    if taken[j as usize] {
                        continue;
                    }
                    let o = &nodes[active[j as usize] as usize];
                    if (o.at.x - own.at.x).powi(2) + (o.at.y - own.at.y).powi(2) <= r * r {
                        near.push(j);
                        count = count.saturating_add(o.count);
                    }
                }
            }
            if near.is_empty() || count < c.min_points.max(2) {
                next.push(active[i]);
                continue;
            }
            let mut group = Node {
                count,
                to: zoom,
                ..own
            };
            let (mut x, mut y) = (0.0, 0.0);
            nodes[active[i] as usize].from = zoom + 1;
            let mut add = |n: &Node| {
                x += n.at.x * f64::from(n.count);
                y += n.at.y * f64::from(n.count);
                group.index = group.index.min(n.index);
                group.min.x = group.min.x.min(n.min.x);
                group.min.y = group.min.y.min(n.min.y);
                group.max.x = group.max.x.max(n.max.x);
                group.max.y = group.max.y.max(n.max.y);
            };
            add(&own);
            for &j in &near {
                taken[j as usize] = true;
                let n = &mut nodes[active[j as usize] as usize];
                n.from = zoom + 1;
                add(n);
            }
            group.at = World {
                x: x / f64::from(count),
                y: y / f64::from(count),
            };
            next.push(nodes.len() as u32);
            nodes.push(group);
        }
        active = next;
    }
    nodes
}

/// Zoom to compare with [`Node::from`] and [`Node::to`].
pub fn level(zoom: f64, c: &Clustering) -> u8 {
    if zoom >= f64::from(c.max_zoom) + 1.0 {
        ALONE
    } else {
        zoom.max(0.0) as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const C: Clustering = Clustering {
        radius: 48.0,
        max_zoom: 16,
        min_points: 2,
        text_color: [1.0; 4],
    };

    fn cloud(n: u32) -> Vec<World> {
        let mut x = 7u32;
        let mut random = || {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            f64::from(x >> 8) / f64::from(1u32 << 24)
        };
        (0..n)
            .map(|i| World {
                x: 0.7 + random() * if i % 3 == 0 { 0.05 } else { 0.001 },
                y: 0.35 + random() * if i % 3 == 0 { 0.03 } else { 0.001 },
            })
            .collect()
    }

    fn shown(nodes: &[Node], level: u8) -> Vec<Node> {
        nodes
            .iter()
            .filter(|n| (n.from..=n.to).contains(&level))
            .copied()
            .collect()
    }

    #[test]
    fn every_point_is_counted_once_at_every_zoom() {
        let points = cloud(3000);
        let nodes = build(&points, &[], &C);
        let mut before = 0;
        for z in 0..=17 {
            let now = shown(&nodes, if z == 17 { ALONE } else { z });
            assert_eq!(now.iter().map(|n| n.count).sum::<u32>(), 3000, "{z}");
            assert!(now.len() >= before, "groups only fall apart: {z}");
            before = now.len();
            for n in &now {
                assert!(n.min.x <= n.at.x && n.at.x <= n.max.x);
                assert!(n.min.y <= n.at.y && n.at.y <= n.max.y);
            }
        }
        assert_eq!(before, 3000);
        assert!(shown(&nodes, 0).len() < 5);
    }

    /// Nothing close by is missed: checked against every pair.
    #[test]
    fn groups_leave_no_neighbours_of_the_first_point() {
        let points = cloud(400);
        let one = Clustering { max_zoom: 6, ..C };
        let nodes = build(&points, &[], &one);
        let r = 48.0 / (512.0 * 64.0);
        let mut free = vec![true; points.len()];
        let mut want = Vec::new();
        for i in 0..points.len() {
            if std::mem::take(&mut free[i]) {
                let near = |p: &World| (p.x - points[i].x).hypot(p.y - points[i].y) <= r;
                let mut n = 1;
                for j in 0..points.len() {
                    if free[j] && near(&points[j]) {
                        free[j] = false;
                        n += 1;
                    }
                }
                want.push((i as u32, n));
            }
        }
        let mut got: Vec<_> = shown(&nodes, 6)
            .iter()
            .map(|n| (n.index, n.count))
            .collect();
        got.sort_unstable();
        assert_eq!(got, want);
    }

    #[test]
    fn equal_points_and_small_groups() {
        let at = World { x: 0.5, y: 0.5 };
        let same = build(&[at; 4], &[], &C);
        let top = shown(&same, 16);
        assert_eq!((top.len(), top[0].count, top[0].index), (1, 4, 0));
        assert_eq!(shown(&same, level(17.0, &C)).len(), 4);
        // Too few for a group.
        let few = Clustering { min_points: 5, ..C };
        assert_eq!(shown(&build(&[at; 4], &[], &few), 3).len(), 4);
        assert!(build(&[], &[], &C).is_empty());
        assert_eq!(level(16.99, &C), 16);
        assert_eq!(level(-3.0, &C), 0);
    }
}
