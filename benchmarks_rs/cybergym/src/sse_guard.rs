#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// Hard ceiling on concurrent active SSE streams to prevent connection/memory exhaustion DoS.
pub const MAX_CONCURRENT_SSE_LEASES: usize = 256;

pub struct SseLeaseDropGuard {
    active_leases: Arc<AtomicUsize>,
}

impl SseLeaseDropGuard {
    /// Atomically acquires a bounded SSE lease using CAS; returns `None` when at or above `max_leases`.
    #[must_use]
    pub fn try_acquire(active_leases: Arc<AtomicUsize>, max_leases: usize) -> Option<Self> {
        let cap = max_leases.min(MAX_CONCURRENT_SSE_LEASES);
        let res = active_leases.try_update(Ordering::SeqCst, Ordering::SeqCst, |cur| {
            if cur < cap {
                Some(cur.saturating_add(1))
            } else {
                None
            }
        });
        res.ok().map(|_| Self { active_leases })
    }

    #[must_use]
    pub fn acquire(active_leases: Arc<AtomicUsize>) -> Self {
        let _ = active_leases.try_update(Ordering::SeqCst, Ordering::SeqCst, |cur| {
            Some(cur.saturating_add(1))
        });
        Self { active_leases }
    }
}

impl Drop for SseLeaseDropGuard {
    fn drop(&mut self) {
        let _ = self.active_leases.try_update(Ordering::SeqCst, Ordering::SeqCst, |cur| {
            Some(cur.saturating_sub(1))
        });
    }
}


