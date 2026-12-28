//! Work that mostly waits for the disk.

use crate::heap::Labels;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// Work that takes longer than this waits for the disk: in memory a whole
/// route is ready sooner.
const PATIENCE: Duration = Duration::from_millis(20);
/// Threads that wait for it together. More than there are cores: they do not
/// compute, and a disk answers many questions at once sooner than one by one.
const THREADS: usize = 16;

/// `f` of every item, in their order. Begins on this thread; what is not
/// ready soon is done on several. `S`: working memory of a thread.
pub fn spread<T: Sync, S: Default, R: Send, E: Send>(
    items: &[T],
    own: &mut S,
    f: impl Fn(&mut S, &T) -> Result<R, E> + Sync,
) -> Result<Vec<R>, E> {
    let began = Instant::now();
    let mut done = Vec::with_capacity(items.len());
    while done.len() < items.len() && (items.len() - done.len() < 2 || began.elapsed() < PATIENCE) {
        done.push(f(own, &items[done.len()])?);
    }
    let rest = &items[done.len()..];
    if !rest.is_empty() {
        done.extend(together(rest, own, f)?);
    }
    Ok(done)
}

/// The same, on several threads at once.
pub fn together<T: Sync, S: Default, R: Send, E: Send>(
    rest: &[T],
    own: &mut S,
    f: impl Fn(&mut S, &T) -> Result<R, E> + Sync,
) -> Result<Vec<R>, E> {
    let (next, failed) = (AtomicUsize::new(0), AtomicBool::new(false));
    let work = |s: &mut S| {
        let mut out = Vec::new();
        while !failed.load(Relaxed) {
            let i = next.fetch_add(1, Relaxed);
            let Some(item) = rest.get(i) else { break };
            let r = f(s, item);
            failed.fetch_or(r.is_err(), Relaxed);
            out.push((i, r));
        }
        out
    };
    let mut all = std::thread::scope(|scope| {
        // Without a thread its share is done by the others.
        let more: Vec<_> = (1..THREADS.min(rest.len()))
            .filter_map(|_| {
                std::thread::Builder::new()
                    .spawn_scoped(scope, || work(&mut S::default()))
                    .ok()
            })
            .collect();
        let mut all = work(own);
        for t in more {
            match t.join() {
                Ok(part) => all.extend(part),
                Err(p) => std::panic::resume_unwind(p),
            }
        }
        all
    });
    all.sort_unstable_by_key(|(i, _)| *i);
    all.into_iter().map(|(_, r)| r).collect()
}

/// Notices when a search waits for the disk, and says what to read at once.
pub struct Ahead {
    began: Instant,
    seen: HashSet<u32>,
}

impl Ahead {
    /// A step of a search in memory takes microseconds.
    const SLOW: Duration = Duration::from_millis(1);
    /// Places read at once. Nearly all of the nearest are needed soon.
    const PLACES: usize = 64;

    pub fn new() -> Self {
        Self {
            began: Instant::now(),
            seen: HashSet::new(),
        }
    }

    pub fn begin(&mut self) {
        self.began = Instant::now();
    }

    /// After a step: where the search goes next, if that step was slow.
    pub fn next(&mut self, labels: &Labels) -> Vec<u32> {
        if self.began.elapsed() < Self::SLOW {
            return Vec::new();
        }
        let mut next = labels.nearest(Self::PLACES);
        next.retain(|s| self.seen.insert(*s));
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_work_is_shared_and_stays_in_order() {
        let items: Vec<u64> = (0..200).collect();
        let slow = |seen: &mut u64, i: &u64| {
            *seen += 1;
            std::thread::sleep(Duration::from_millis(5));
            if *i == 1000 { Err(*i) } else { Ok(i * 2) }
        };
        let mut own = 0;
        let r = spread(&items, &mut own, slow).unwrap();
        assert!(r.iter().zip(&items).all(|(r, i)| *r == i * 2));
        assert_eq!(r.len(), 200);
        assert!(own < 200, "others have helped");

        let mut bad = items;
        bad[150] = 1000;
        assert_eq!(spread(&bad, &mut own, slow), Err(1000));
        assert_eq!(spread(&bad[..1], &mut own, slow), Ok(vec![0]));
        assert_eq!(spread(&bad[..0], &mut own, slow), Ok(vec![]));
    }
}
