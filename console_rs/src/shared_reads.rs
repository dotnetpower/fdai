// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Runs an identical database question once for everyone who asks it at the same time, and keeps the
//! answer of an expensive one for a short while.
//!
//! Several open browser tabs poll the same numbers. In a large installation one such question can take
//! seconds, so without this module the polls pile up until the database answers nobody. A cheap answer
//! is never kept, and every change made through this Console discards all kept answers.

use fdai_adapter_postgres::PgQueryResult;
use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

type Answer = Result<Vec<PgQueryResult>, String>;

/// A question that takes less time than this is asked again every time.
const EXPENSIVE: Duration = Duration::from_millis(500);
/// An answer is kept ten times as long as it took, so one question uses at most a tenth of a connection.
const KEEP_FACTOR: u32 = 10;
const KEEP_AT_MOST: Duration = Duration::from_secs(30);
/// A question that failed after a long time is not repeated at once either.
const KEEP_FAILURE: Duration = Duration::from_secs(5);
const MAX_KEPT: usize = 256;
const MAX_KEPT_BYTES: usize = 1024 * 1024;

struct Kept {
    finished: Instant,
    until: Instant,
    answer: Answer,
}

type Slot = Arc<tokio::sync::Mutex<Option<Kept>>>;

#[derive(Default)]
pub(crate) struct SharedReads {
    slots: Mutex<HashMap<String, Slot>>,
}

impl SharedReads {
    /// Discards every kept answer. A question that is running now is not shared with later callers.
    pub(crate) fn forget(&self) {
        self.slots.lock().unwrap_or_else(PoisonError::into_inner).clear();
    }

    fn slot(&self, question: &str) -> Slot {
        let mut slots = self.slots.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(slot) = slots.get(question) {
            return Arc::clone(slot);
        }
        if slots.len() >= MAX_KEPT {
            let now = Instant::now();
            // A locked slot belongs to a running question.
            slots.retain(|_, slot| {
                slot.try_lock().map_or(true, |kept| kept.as_ref().is_some_and(|kept| kept.until > now))
            });
        }
        let slot = Slot::default();
        if slots.len() < MAX_KEPT {
            slots.insert(question.to_string(), Arc::clone(&slot));
        }
        slot
    }

    pub(crate) async fn ask<F>(&self, question: &str, run: F) -> Answer
    where
        F: Future<Output = Answer>,
    {
        let asked = Instant::now();
        let slot = self.slot(question);
        // When the caller that runs the question goes away, the lock opens and the next one runs it.
        let mut kept = slot.lock().await;
        if let Some(kept) = kept.as_ref() {
            if kept.finished >= asked || kept.until > asked {
                return kept.answer.clone();
            }
        }
        let started = Instant::now();
        let answer = run.await;
        let finished = Instant::now();
        let took = finished.saturating_duration_since(started);
        let keep = match &answer {
            _ if took < EXPENSIVE => Duration::ZERO,
            Ok(results) if bytes(results) > MAX_KEPT_BYTES => Duration::ZERO,
            Ok(_) => (took * KEEP_FACTOR).min(KEEP_AT_MOST),
            Err(_) => KEEP_FAILURE,
        };
        // Also without a time to keep it, the callers that wait right now use this answer.
        let shared = keep > Duration::ZERO || Arc::strong_count(&slot) > 2;
        *kept = shared.then(|| Kept { finished, until: finished + keep, answer: answer.clone() });
        drop(kept);
        if keep.is_zero() {
            let mut slots = self.slots.lock().unwrap_or_else(PoisonError::into_inner);
            if slots.get(question).is_some_and(|held| Arc::ptr_eq(held, &slot)) {
                slots.remove(question);
            }
        }
        answer
    }
}

fn bytes(results: &[PgQueryResult]) -> usize {
    results.iter().flat_map(|r| &r.rows).flatten().map(|cell| 24 + cell.as_ref().map_or(0, String::len)).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    async fn ask(reads: &SharedReads, runs: &AtomicUsize, takes: Duration, fails: bool) -> Answer {
        reads
            .ask("SELECT 1", async {
                let run = runs.fetch_add(1, Ordering::SeqCst);
                tokio::time::sleep(takes).await;
                if fails {
                    return Err(String::from("pg_query_timeout"));
                }
                let mut result = PgQueryResult::default();
                result.rows.push(vec![Some(run.to_string())]);
                Ok(vec![result])
            })
            .await
    }

    #[tokio::test]
    async fn callers_at_the_same_time_share_one_run_and_a_cheap_answer_is_not_kept() {
        let (reads, runs) = (SharedReads::default(), AtomicUsize::new(0));
        let quick = Duration::from_millis(50);
        let (a, b, c) = tokio::join!(
            ask(&reads, &runs, quick, false),
            ask(&reads, &runs, quick, false),
            ask(&reads, &runs, quick, false)
        );
        assert_eq!(runs.load(Ordering::SeqCst), 1);
        assert!(a.is_ok() && b.is_ok() && c.is_ok());
        ask(&reads, &runs, quick, false).await.expect("answer");
        assert_eq!(runs.load(Ordering::SeqCst), 2);
        assert!(reads.slots.lock().expect("slots").is_empty());
    }

    #[tokio::test]
    async fn an_expensive_answer_is_kept_until_something_changes() {
        let (reads, runs) = (SharedReads::default(), AtomicUsize::new(0));
        for _ in 0..3 {
            ask(&reads, &runs, EXPENSIVE, false).await.expect("answer");
        }
        assert_eq!(runs.load(Ordering::SeqCst), 1);
        reads.forget();
        ask(&reads, &runs, EXPENSIVE, false).await.expect("answer");
        assert_eq!(runs.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_change_is_not_answered_by_a_question_that_started_before_it() {
        let (reads, runs) = (SharedReads::default(), AtomicUsize::new(0));
        let quick = Duration::from_millis(50);
        let after_change = async {
            tokio::time::sleep(quick / 5).await;
            reads.forget();
            ask(&reads, &runs, quick, false).await
        };
        let (_, _) = tokio::join!(ask(&reads, &runs, quick, false), after_change);
        assert_eq!(runs.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_caller_that_leaves_does_not_block_the_next_one() {
        let (reads, runs) = (SharedReads::default(), AtomicUsize::new(0));
        let left = tokio::time::timeout(Duration::from_millis(10), ask(&reads, &runs, EXPENSIVE, false)).await;
        assert!(left.is_err());
        ask(&reads, &runs, Duration::ZERO, false).await.expect("answer");
        assert_eq!(runs.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_slow_failure_is_not_repeated_at_once() {
        let (reads, runs) = (SharedReads::default(), AtomicUsize::new(0));
        for _ in 0..2 {
            assert!(ask(&reads, &runs, EXPENSIVE, true).await.is_err());
        }
        assert_eq!(runs.load(Ordering::SeqCst), 1);
    }
}
