//! Reading mapped pages ahead of their use. A search touches thousands of
//! scattered pages; from a disk that is one wait after another, and a cold
//! country took seconds. Several threads let the disk serve them together.

use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const PAGE: usize = 4096;
/// Waiting longer than this for the first pages means that they come from
/// the disk.
const COLD: Duration = Duration::from_millis(2);
const THREADS: usize = 8;

/// One byte of every page that will be read.
#[derive(Default)]
pub(crate) struct Pages<'a>(Vec<&'a u8>);

impl<'a> Pages<'a> {
    pub fn add(&mut self, part: &'a [u8]) {
        self.0.extend(part.iter().step_by(PAGE));
        self.0.extend(part.last());
    }

    /// The beginning of something whose length is not known yet.
    pub fn start(&mut self, at: &'a [u8]) {
        self.0.extend(at.first());
    }

    /// Items of an array by number, in any order.
    pub fn items<T: bytemuck::Pod>(&mut self, all: &'a [T], which: impl Iterator<Item = usize>) {
        let bytes: &[u8] = bytemuck::cast_slice(all);
        let mut seen = vec![false; bytes.len() / PAGE + 1];
        for i in which {
            let at = i.saturating_mul(size_of::<T>());
            if let Some(byte) = bytes.get(at)
                && !std::mem::replace(&mut seen[at / PAGE], true)
            {
                self.0.push(byte);
            }
        }
    }

    /// Returns when all of them are in memory. What is there already costs
    /// a few nanoseconds.
    pub fn read(mut self) {
        // Neighbours are read by the system in one go.
        self.0.sort_unstable_by_key(|b| std::ptr::from_ref(*b));
        self.0
            .dedup_by_key(|b| std::ptr::from_ref(*b) as usize / PAGE);
        let start = Instant::now();
        let mut rest = &self.0[..];
        while !rest.is_empty() && start.elapsed() < COLD {
            let (now, later) = rest.split_at(rest.len().min(8));
            now.iter().for_each(|b| _ = black_box(**b));
            rest = later;
        }
        if rest.is_empty() {
            return;
        }
        let next = AtomicUsize::new(0);
        let work = || {
            while let Some(b) = rest.get(next.fetch_add(1, Ordering::Relaxed)) {
                black_box(**b);
            }
        };
        std::thread::scope(|s| {
            for _ in 1..THREADS.min(rest.len()) {
                // Without a thread the others do its part.
                let _ = std::thread::Builder::new().spawn_scoped(s, work);
            }
            work();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_once() {
        let data = vec![1u32; 10_000];
        let mut p = Pages::default();
        p.items(&data, [0, 1, 5000, 9999, 10_000, usize::MAX].into_iter());
        assert_eq!(p.0.len(), 3);
        p.add(&bytemuck::cast_slice(&data)[100..9000]);
        p.add(&[]);
        p.start(&[]);
        assert_eq!(p.0.len(), 7);
        p.read();
    }
}
