//! Exact shapes for the layers, out of the blocks of the feature file. Read
//! once, a block stays for a while: the next window is beside this one.

use super::table::drawn;
use geocore::Geometry;
use geoformat::features::FeatureFile;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Shapes of a block by the numbers of its objects; only what a layer draws.
pub type Block = Vec<Option<Geometry>>;

pub struct Shapes {
    room: usize,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// By index and block; when it was used, how much it takes.
    map: HashMap<(u64, u32), (Arc<Block>, u64, usize)>,
    clock: u64,
    bytes: usize,
}

fn weigh(b: &Block) -> usize {
    let of = |g: &Geometry| match g {
        Geometry::Points(_) => 0,
        Geometry::Lines(l) => l.iter().map(|l| 24 + l.len() * 8).sum(),
        Geometry::Polygons(p) => (p.iter())
            .flat_map(|p| std::iter::once(&p.outer).chain(&p.holes))
            .map(|r| 24 + r.len() * 8)
            .sum::<usize>(),
    };
    b.iter().flatten().map(of).sum::<usize>() + b.len() * size_of::<Option<Geometry>>()
}

impl Shapes {
    pub fn new(room: usize) -> Self {
        Self {
            room,
            state: Mutex::default(),
        }
    }

    pub fn block(&self, index: u64, file: &FeatureFile, n: u32) -> geoformat::Result<Arc<Block>> {
        let lock = || self.state.lock().unwrap_or_else(|e| e.into_inner());
        let key = (index, n);
        {
            let mut s = lock();
            s.clock += 1;
            let now = s.clock;
            if let Some(b) = s.map.get_mut(&key) {
                b.1 = now;
                return Ok(b.0.clone());
            }
        }
        let list = file.block(n as usize)?.into_iter();
        let shape = |f: geocore::Feature| match f.geometry {
            Geometry::Points(_) => None,
            g => drawn(f.class).then_some(g),
        };
        let block: Arc<Block> = Arc::new(list.map(shape).collect());
        let size = weigh(&block);
        let mut s = lock();
        let now = s.clock;
        if let Some(old) = s.map.insert(key, (block.clone(), now, size)) {
            s.bytes -= old.2;
        }
        s.bytes += size;
        while s.bytes > self.room && s.map.len() > 1 {
            let Some(k) = s.map.iter().min_by_key(|(_, v)| v.1).map(|(k, _)| *k) else {
                break;
            };
            if let Some(old) = s.map.remove(&k) {
                s.bytes -= old.2;
            }
        }
        Ok(block)
    }
}
