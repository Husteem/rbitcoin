//! Return freed mimalloc pages while the node is quiet.

use std::time::{Duration, Instant};

/// How often the node asks mimalloc to decommit pages that are already free.
pub const ALLOC_PURGE_EVERY: Duration = Duration::from_secs(30);

/// Clock for [`ALLOC_PURGE_EVERY`]. The first collect is one interval after
/// `from_now`, then one interval after each collect.
#[derive(Debug)]
pub struct AllocPurgeCadence {
    every: Duration,
    next: Instant,
}

impl AllocPurgeCadence {
    pub fn from_now(every: Duration, now: Instant) -> Self {
        Self {
            every,
            next: now + every,
        }
    }

    pub fn deadline(&self) -> Instant {
        self.next
    }

    /// True once `now` has reached the deadline. The next deadline is one
    /// interval after `now`, so a late wake does not collect twice.
    pub fn due(&mut self, now: Instant) -> bool {
        if now < self.next {
            return false;
        }
        self.next = now + self.every;
        true
    }
}

/// Decommit arena slices mimalloc has already freed.
///
/// `free` only schedules that work. It runs when some thread allocates, or
/// here. `force` does not wait out mimalloc's purge delay.
pub fn collect_allocator() {
    // SAFETY: `mi_collect` is the mimalloc process collect. It frees only
    // pages the allocator already owns, and it is safe to call from one
    // thread while others allocate.
    unsafe { mimalloc::sys::mi_collect(true) }
}
