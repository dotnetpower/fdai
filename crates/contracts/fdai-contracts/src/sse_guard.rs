// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// Hard ceiling on concurrent active SSE streams to prevent connection/memory exhaustion DoS.
pub const MAX_CONCURRENT_SSE_LEASES: usize = 256;

/// RAII drop guard tracking active SSE stream leases with saturating CAS updates.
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

    /// Acquires an SSE lease, incrementing the active counter with saturation.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn try_acquire_enforces_cap_and_drop_releases_without_underflow() {
        let counter = Arc::new(AtomicUsize::new(0));
        let g1 = SseLeaseDropGuard::try_acquire(Arc::clone(&counter), 2);
        let g2 = SseLeaseDropGuard::try_acquire(Arc::clone(&counter), 2);
        let g3 = SseLeaseDropGuard::try_acquire(Arc::clone(&counter), 2);
        assert!(g1.is_some());
        assert!(g2.is_some());
        assert!(g3.is_none());
        assert_eq!(counter.load(Ordering::SeqCst), 2);
        drop(g1);
        drop(g2);
        assert_eq!(counter.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn acquire_and_drop_never_underflow_at_zero() {
        let counter = Arc::new(AtomicUsize::new(0));
        let g = SseLeaseDropGuard::acquire(Arc::clone(&counter));
        assert_eq!(counter.load(Ordering::SeqCst), 1);
        counter.store(0, Ordering::SeqCst);
        drop(g);
        assert_eq!(counter.load(Ordering::SeqCst), 0);
    }
}
