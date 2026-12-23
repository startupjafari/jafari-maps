//! Stopping a calculation nobody waits for any more.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// A flag and a deadline. Clones share the flag: keep one and give the other
/// to [`crate::Router::route_with`]. The default value never stops anything.
#[derive(Clone, Debug, Default)]
pub struct Cancel {
    flag: Arc<AtomicBool>,
    deadline: Option<Instant>,
}

impl Cancel {
    /// Stops by the flag only.
    pub fn new() -> Self {
        Self::default()
    }

    /// Stops after this much time from now, or by the flag.
    pub fn after(limit: Duration) -> Self {
        Self {
            // A limit beyond the range of the clock is no limit.
            deadline: Instant::now().checked_add(limit),
            ..Self::default()
        }
    }

    pub fn until(deadline: Instant) -> Self {
        Self {
            deadline: Some(deadline),
            ..Self::default()
        }
    }

    /// Asks the calculation to stop; it does within a fraction of a
    /// millisecond.
    pub fn cancel(&self) {
        self.flag.store(true, Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Relaxed) || self.deadline.is_some_and(|d| Instant::now() >= d)
    }
}
