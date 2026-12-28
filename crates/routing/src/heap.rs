//! Working memory of one Dijkstra search: labels of the visited vertices,
//! found through a small hash table, and a priority queue. Memory depends on
//! the size of the search, not of the graph, and is reused.

use crate::format::NONE;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

#[derive(Clone, Copy, Debug)]
pub struct Label {
    pub node: u32,
    pub dist: u32,
    /// Previous label, or [`NONE`] at the start.
    pub parent: u32,
    /// Whatever the search needs to restore the path.
    pub via: u32,
    slot: u32,
}

#[derive(Default)]
pub struct Labels {
    /// Label numbers by hash of the vertex; the size is a power of two.
    table: Vec<u32>,
    labels: Vec<Label>,
    heap: BinaryHeap<Reverse<(u32, u32)>>,
}

impl Labels {
    pub fn clear(&mut self) {
        for l in &self.labels {
            self.table[l.slot as usize] = NONE;
        }
        self.labels.clear();
        self.heap.clear();
    }

    /// Slot of a vertex, or the free slot where it belongs.
    fn slot(&self, node: u32) -> usize {
        let mask = self.table.len() - 1;
        let mut i = (node.wrapping_mul(0x9e37_79b9) >> 7) as usize & mask;
        loop {
            match self.table[i] {
                NONE => return i,
                l if self.labels[l as usize].node == node => return i,
                _ => i = (i + 1) & mask,
            }
        }
    }

    pub fn find(&self, node: u32) -> Option<u32> {
        if self.table.is_empty() {
            return None;
        }
        match self.table[self.slot(node)] {
            NONE => None,
            l => Some(l),
        }
    }

    /// Distance of a vertex, `u32::MAX` when it was not reached.
    pub fn dist(&self, node: u32) -> u32 {
        self.find(node)
            .map_or(u32::MAX, |l| self.labels[l as usize].dist)
    }

    pub fn get(&self, label: u32) -> Label {
        self.labels[label as usize]
    }

    pub fn all(&self) -> &[Label] {
        &self.labels
    }

    /// Queues the vertex if the distance is an improvement.
    pub fn improve(&mut self, node: u32, dist: u32, parent: u32, via: u32) {
        if (self.labels.len() + 1) * 2 > self.table.len() {
            let size = (self.table.len() * 2).max(256);
            self.table.clear();
            self.table.resize(size, NONE);
            for i in 0..self.labels.len() {
                let s = self.slot(self.labels[i].node);
                self.table[s] = i as u32;
                self.labels[i].slot = s as u32;
            }
        }
        let slot = self.slot(node);
        let label = match self.table[slot] {
            NONE => {
                let l = self.labels.len() as u32;
                self.table[slot] = l;
                self.labels.push(Label {
                    node,
                    dist,
                    parent,
                    via,
                    slot: slot as u32,
                });
                l
            }
            l => {
                let old = &mut self.labels[l as usize];
                if old.dist <= dist {
                    return;
                }
                (old.dist, old.parent, old.via) = (dist, parent, via);
                l
            }
        };
        self.heap.push(Reverse((dist, label)));
    }

    /// The nearest queued vertices, so many, in no order.
    pub fn nearest(&self, count: usize) -> Vec<u32> {
        let queued = self.heap.iter().map(|r| r.0);
        let mut all: Vec<(u32, u32)> = queued
            .filter(|(d, l)| self.labels[*l as usize].dist == *d)
            .collect();
        if all.len() > count {
            all.select_nth_unstable(count);
            all.truncate(count);
        }
        let node = |(_, l): (u32, u32)| self.labels[l as usize].node;
        all.into_iter().map(node).collect()
    }

    /// Smallest queued distance, without outdated entries.
    pub fn peek(&mut self) -> Option<u32> {
        while let Some(&Reverse((d, l))) = self.heap.peek() {
            if self.labels[l as usize].dist == d {
                return Some(d);
            }
            self.heap.pop();
        }
        None
    }

    pub fn pop(&mut self) -> Option<(u32, u32)> {
        self.peek()?;
        self.heap.pop().map(|Reverse((d, l))| (l, d))
    }
}
