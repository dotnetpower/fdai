// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Background work that must not end while the process runs.
//!
//! A collector or an alert sender lives in its own task. When one unexpected value makes it panic, Tokio
//! ends only that task. The process still looks healthy, and nobody collects or alerts any more. So the
//! task starts again, later each time, and says so in the log.

use std::future::Future;
use std::time::{Duration, Instant};

const FIRST_PAUSE: Duration = Duration::from_secs(5);
const LONGEST_PAUSE: Duration = Duration::from_secs(300);

/// Runs `work` and starts it again after a panic. Work that ends by itself stays ended.
pub(crate) fn keep_running<F, Fut>(name: &'static str, work: F)
where
    F: Fn() -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    tokio::spawn(run_again(name, FIRST_PAUSE, work));
}

async fn run_again<F, Fut>(name: &'static str, first_pause: Duration, work: F)
where
    F: Fn() -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    let mut pause = first_pause;
    loop {
        let started = Instant::now();
        match tokio::spawn(work()).await {
            Err(end) if end.is_panic() => {}
            _ => return,
        }
        if started.elapsed() > LONGEST_PAUSE {
            pause = first_pause;
        }
        eprintln!("[{name}] stopped by an unexpected error, starts again in {} seconds", pause.as_secs());
        tokio::time::sleep(pause).await;
        pause = (pause * 2).min(LONGEST_PAUSE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Arc;

    #[tokio::test]
    async fn work_that_panics_starts_again_and_finished_work_stays_finished() {
        let runs = Arc::new(AtomicU32::new(0));
        let seen = runs.clone();
        run_again("test-work", Duration::from_millis(1), move || {
            let run = seen.fetch_add(1, Ordering::SeqCst);
            async move { assert!(run >= 2, "an unexpected value") }
        })
        .await;
        assert_eq!(runs.load(Ordering::SeqCst), 3);
    }
}
