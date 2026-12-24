//! Several pieces of work at once, as many as memory and disks allow.
//!
//! What is started is chosen by estimates; what is running is watched. If the
//! estimates were too low, one of the works is broken off and done later, so
//! that the others go on.

use anyhow::Result;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// What a work is expected to take at its worst moment, bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Need {
    pub memory: u64,
    /// On the disk with the data.
    pub disk: u64,
    /// On the disk where results are kept, if that is another one.
    pub store: u64,
}

#[derive(Debug)]
pub enum End {
    Done,
    /// The work saw [`Slot::halted`] and left nothing behind.
    Halted,
    /// It could not be done now, and is to be tried after all others.
    Again,
    /// Nothing else can be done either.
    Stop(anyhow::Error),
}

const GO: u8 = 0;
const LATER: u8 = 1;
const STOP: u8 = 2;

/// Between a work and those who watch it.
#[derive(Default)]
pub struct Slot {
    memory: AtomicU64,
    order: AtomicU8,
}

impl Slot {
    /// Memory the work has now.
    pub fn uses(&self, bytes: u64) {
        self.memory.store(bytes, Ordering::Relaxed);
    }

    /// Has the work to be broken off?
    pub fn halted(&self) -> bool {
        self.order.load(Ordering::Relaxed) != GO
    }

    #[cfg(test)]
    pub fn halt(&self) {
        self.tell(STOP);
    }

    fn tell(&self, order: u8) {
        self.order.fetch_max(order, Ordering::Relaxed);
    }

    fn used(&self) -> u64 {
        self.memory.load(Ordering::Relaxed)
    }
}

/// The world around the works.
pub struct Host<'a, T> {
    pub jobs: usize,
    /// For all works together.
    pub memory: u64,
    /// For one: it breaks off itself when it needs more.
    pub each: u64,
    pub need: &'a dyn Fn(&T) -> Need,
    /// An error if there is no room for so much on the disks.
    pub room: &'a dyn Fn(Need) -> Result<()>,
    /// Memory that the system can still give, if it says so.
    pub spare: &'a dyn Fn() -> Option<u64>,
    /// Has somebody asked to stop?
    pub asked: &'a dyn Fn() -> Option<anyhow::Error>,
    /// Ends the program if works do not stop in time.
    pub leave: &'a dyn Fn(),
    pub later: &'a dyn Fn(&T),
}

struct Waiting<T> {
    item: T,
    /// How often it was broken off.
    tries: u8,
    /// Only when nothing else runs.
    alone: bool,
}

struct Running<T> {
    id: u64,
    work: Waiting<T>,
    need: Need,
    slot: std::sync::Arc<Slot>,
}

const TICK: Duration = Duration::from_millis(200);
const PATIENCE: Duration = Duration::from_secs(10);

/// Does all works: the first that fits is started first. With one job they
/// go strictly in their order.
pub fn drive<T: Clone + Send + Sync>(
    works: Vec<T>,
    host: &Host<T>,
    run: &(dyn Fn(&T, &Slot) -> End + Sync),
) -> Result<()> {
    let mut queue: Vec<Waiting<T>> = works
        .into_iter()
        .map(|item| Waiting {
            item,
            tries: 0,
            alone: false,
        })
        .collect();
    let mut running: Vec<Running<T>> = Vec::new();
    let mut failed: Option<anyhow::Error> = None;
    let mut until: Option<Instant> = None;
    let (send, ended) = mpsc::channel();
    std::thread::scope(|scope| {
        for id in 0u64.. {
            if until.is_none()
                && let Some(e) = (host.asked)()
            {
                until = Some(Instant::now() + PATIENCE);
                failed = failed.take().or(Some(e));
            }
            if failed.is_none() {
                failed = watch(&running, host);
            }
            if failed.is_some() {
                running.iter().for_each(|r| r.slot.tell(STOP));
                if running.is_empty() {
                    break;
                }
                if until.is_some_and(|u| Instant::now() > u) {
                    (host.leave)();
                }
            } else {
                match choose(&queue, &running, host) {
                    Ok(Some((i, need))) => {
                        let work = queue.remove(i);
                        let slot = std::sync::Arc::new(Slot::default());
                        let (send, own, item) = (send.clone(), slot.clone(), work.item.clone());
                        scope.spawn(move || {
                            // A panic must not leave the others waiting.
                            let call = std::panic::AssertUnwindSafe(|| run(&item, &own));
                            let end = std::panic::catch_unwind(call)
                                .unwrap_or_else(|_| End::Stop(anyhow::anyhow!("panic")));
                            send.send((id, end)).ok();
                        });
                        running.push(Running {
                            id,
                            work,
                            need,
                            slot,
                        });
                        continue;
                    }
                    Ok(None) if running.is_empty() => break,
                    Ok(None) => {}
                    Err(e) => {
                        failed = Some(e);
                        continue;
                    }
                }
            }
            let Ok((id, end)) = ended.recv_timeout(TICK) else {
                continue;
            };
            let Some(i) = running.iter().position(|r| r.id == id) else {
                continue;
            };
            let mut work = running.remove(i).work;
            match end {
                End::Done => {}
                End::Halted | End::Again if failed.is_some() => {}
                End::Again => queue.push(work),
                End::Halted => {
                    (host.later)(&work.item);
                    work.tries += 1;
                    work.alone |= work.tries > 1;
                    queue.push(work);
                }
                End::Stop(e) => failed = failed.take().or(Some(e)),
            }
        }
    });
    failed.map_or(Ok(()), Err)
}

/// Breaks off one of several works if together they need too much. An error
/// if only one is left and the disk is still short.
fn watch<T>(running: &[Running<T>], host: &Host<T>) -> Option<anyhow::Error> {
    // One at a time, and then see what it gave.
    if running.is_empty() || running.iter().any(|r| r.slot.halted()) {
        return None;
    }
    if let Err(e) = (host.room)(Need::default()) {
        let [.., _, last] = running else {
            return Some(e);
        };
        last.slot.tell(LATER);
        return None;
    }
    let used: u64 = running.iter().map(|r| r.slot.used()).sum();
    if used > host.memory && running.len() > 1 {
        let over = |r: &&Running<T>| r.slot.used().saturating_sub(r.need.memory);
        if let Some(r) = running.iter().max_by_key(over) {
            r.slot.tell(LATER);
        }
    }
    None
}

/// The next work to start and what it needs; an error if nothing runs and the
/// disks have no room for any.
fn choose<T>(
    queue: &[Waiting<T>],
    running: &[Running<T>],
    host: &Host<T>,
) -> Result<Option<(usize, Need)>> {
    let busy = |r: &Running<T>| r.work.alone || r.slot.halted();
    if running.len() >= host.jobs.max(1) || running.iter().any(busy) {
        return Ok(None);
    }
    let mut held = Need::default();
    let mut to_come = 0;
    for r in running {
        let used = r.slot.used();
        held.memory += r.need.memory.max(used);
        held.disk += r.need.disk;
        held.store += r.need.store;
        to_come += r.need.memory.saturating_sub(used);
    }
    let spare = if running.is_empty() {
        None
    } else {
        (host.spare)().map(|s| s.saturating_sub(to_come))
    };
    let window = if host.jobs > 1 { queue.len() } else { 1 };
    let mut short = None;
    for (i, w) in queue.iter().enumerate().take(window) {
        let mut need = (host.need)(&w.item);
        // The estimate was wrong once.
        need.memory = if w.tries > 0 {
            host.each
        } else {
            need.memory.min(host.each)
        };
        if !running.is_empty()
            && (w.alone
                || held.memory + need.memory > host.memory
                || spare.is_some_and(|s| need.memory > s))
        {
            continue;
        }
        let all = Need {
            memory: 0,
            disk: held.disk + need.disk,
            store: held.store + need.store,
        };
        match (host.room)(all) {
            Ok(()) => return Ok(Some((i, need))),
            Err(e) => short = short.or(Some(e)),
        }
    }
    match short {
        Some(e) if running.is_empty() => Err(e),
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::sync::atomic::AtomicBool;

    /// Name, estimated memory, memory it really takes.
    type Work = (&'static str, u64, u64);

    fn host<'a>(jobs: usize, memory: u64) -> Host<'a, Work> {
        Host {
            jobs,
            memory,
            each: 5,
            need: &|w| Need {
                memory: w.1,
                disk: w.1,
                store: 0,
            },
            room: &|_| Ok(()),
            spare: &|| None,
            asked: &|| None,
            leave: &|| panic!("a work did not stop"),
            later: &|_| {},
        }
    }

    #[derive(Default)]
    struct Seen {
        now: Vec<Work>,
        order: Vec<&'static str>,
        most: usize,
        memory: u64,
    }

    /// A work of a tenth of a second and what was there at once.
    fn work<'a>(seen: &'a Mutex<Seen>) -> impl Fn(&Work, &Slot) -> End + Sync + 'a {
        move |w, slot| {
            slot.uses(w.2);
            {
                let mut s = seen.lock().unwrap();
                s.now.push(*w);
                s.order.push(w.0);
                s.most = s.most.max(s.now.len());
                s.memory = s.memory.max(s.now.iter().map(|w| w.1).sum());
            }
            let end = Instant::now() + Duration::from_millis(500);
            let mut halted = false;
            while Instant::now() < end && !halted {
                std::thread::sleep(Duration::from_millis(5));
                halted = slot.halted();
            }
            seen.lock().unwrap().now.retain(|n| n.0 != w.0);
            if halted { End::Halted } else { End::Done }
        }
    }

    #[test]
    fn large_ones_go_first_and_small_ones_fill_the_rest() {
        let seen = Mutex::default();
        let works = vec![("a", 5, 5), ("b", 4, 4), ("c", 2, 2), ("d", 1, 1)];
        drive(works, &host(3, 8), &work(&seen)).unwrap();
        let s = seen.into_inner().unwrap();
        // `b` does not fit next to `a`.
        assert_eq!(s.order.last(), Some(&"b"));
        assert_eq!((s.most, s.memory, s.order.len()), (3, 8, 4));
    }

    #[test]
    fn one_job_keeps_the_order() {
        let seen = Mutex::default();
        let works = vec![("a", 1, 1), ("b", 9, 1), ("c", 2, 1)];
        drive(works, &host(1, 3), &work(&seen)).unwrap();
        let s = seen.into_inner().unwrap();
        assert_eq!((s.order, s.most), (vec!["a", "b", "c"], 1));
    }

    #[test]
    fn what_cannot_be_done_now_goes_to_the_end() {
        for jobs in [1, 3] {
            let order = Mutex::new(Vec::new());
            let run = |w: &Work, _: &Slot| {
                let mut o = order.lock().unwrap();
                o.push(w.0);
                let first = o.iter().filter(|n| **n == w.0).count() == 1;
                if w.0 == "a" && first {
                    End::Again
                } else {
                    End::Done
                }
            };
            let works = vec![("a", 1, 1), ("b", 1, 1), ("c", 1, 1)];
            drive(works, &host(jobs, 9), &run).unwrap();
            let o = order.into_inner().unwrap();
            assert_eq!((o.len(), o.iter().filter(|n| **n == "a").count()), (4, 2));
            assert!(jobs > 1 || o == ["a", "b", "c", "a"]);
        }
    }

    #[test]
    fn who_takes_more_than_estimated_is_done_again_later() {
        let seen = Mutex::default();
        let later = Mutex::new(Vec::new());
        let mut h = host(3, 8);
        let note = |w: &Work| later.lock().unwrap().push(w.0);
        h.later = &note;
        let works = vec![("a", 3, 3), ("b", 3, 3), ("liar", 1, 4)];
        drive(works, &h, &work(&seen)).unwrap();
        let s = seen.into_inner().unwrap();
        assert_eq!(*later.lock().unwrap(), ["liar"]);
        assert_eq!(s.order.iter().filter(|n| **n == "liar").count(), 2);
        assert_eq!(s.order.len(), 4);
    }

    #[test]
    fn the_disk_is_shared_by_all_that_run() {
        let seen = Mutex::default();
        let mut h = host(4, 100);
        let room = |n: Need| {
            anyhow::ensure!(n.disk <= 6, "full");
            Ok(())
        };
        h.room = &room;
        drive(
            vec![("a", 4, 1), ("b", 4, 1), ("c", 2, 1)],
            &h,
            &work(&seen),
        )
        .unwrap();
        let s = seen.into_inner().unwrap();
        assert_eq!((s.order.last(), s.most), (Some(&"b"), 2));
        // Nothing runs and it still does not fit.
        let seen = Mutex::default();
        let e = drive(vec![("a", 7, 1), ("b", 1, 1)], &h, &work(&seen)).unwrap_err();
        assert_eq!(e.to_string(), "full");
        assert_eq!(seen.into_inner().unwrap().order, ["b"]);
    }

    #[test]
    fn a_disk_that_fills_up_costs_the_youngest_and_then_all() {
        let seen = Mutex::<Seen>::default();
        let full = AtomicBool::new(false);
        let broken_off = AtomicBool::new(false);
        let mut h = host(2, 100);
        // Full after both have begun, until one of them is gone.
        let room = |n: Need| {
            let both = seen.lock().unwrap().now.len() == 2;
            let again = broken_off.load(Ordering::Relaxed);
            anyhow::ensure!(n != Need::default() || !both || again, "full");
            Ok(())
        };
        let later = |_: &Work| broken_off.store(true, Ordering::Relaxed);
        (h.room, h.later) = (&room, &later);
        drive(vec![("a", 1, 1), ("b", 1, 1)], &h, &work(&seen)).unwrap();
        let order = seen.into_inner().unwrap().order;
        assert_eq!((order.len(), order[2]), (3, "b"));
        let seen = Mutex::default();
        let mut h = host(1, 100);
        let room = |n: Need| {
            let first = n != Need::default() && !full.swap(true, Ordering::Relaxed);
            anyhow::ensure!(first, "full");
            Ok(())
        };
        h.room = &room;
        let e = drive(vec![("a", 1, 1), ("b", 1, 1)], &h, &work(&seen)).unwrap_err();
        assert_eq!(e.to_string(), "full");
        assert_eq!(seen.into_inner().unwrap().order, ["a"]);
    }

    #[test]
    fn a_stop_reaches_everything_that_runs() {
        let works = vec![("a", 1, 1), ("b", 1, 1), ("c", 1, 1)];
        // By a signal.
        let seen = Mutex::default();
        let started = Instant::now();
        let mut h = host(2, 100);
        let asked = || (started.elapsed().as_millis() > 100).then(|| anyhow::anyhow!("signal"));
        h.asked = &asked;
        let e = drive(works.clone(), &h, &work(&seen)).unwrap_err();
        assert_eq!(e.to_string(), "signal");
        assert!(started.elapsed() < Duration::from_millis(490));
        assert_eq!(seen.into_inner().unwrap().order.len(), 2);
        // By one of the works, also by a panic.
        for panics in [false, true] {
            let halted = AtomicU64::new(0);
            let run = |w: &Work, s: &Slot| {
                if w.0 == "b" {
                    assert!(!panics, "on purpose");
                    return End::Stop(anyhow::anyhow!("b"));
                }
                while !s.halted() {
                    std::thread::sleep(Duration::from_millis(5));
                }
                halted.fetch_add(1, Ordering::Relaxed);
                End::Halted
            };
            drive(works.clone(), &host(2, 100), &run).unwrap_err();
            assert_eq!(halted.into_inner(), 1);
        }
    }

    #[test]
    fn others_may_have_taken_the_memory() {
        let seen = Mutex::default();
        let mut h = host(3, 100);
        h.spare = &|| Some(3);
        drive(vec![("a", 4, 4), ("b", 4, 4)], &h, &work(&seen)).unwrap();
        assert_eq!(seen.into_inner().unwrap().most, 1);
    }
}
