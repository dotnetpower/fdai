// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Database name lookup that does not wait out one lost DNS packet.
//!
//! The system resolver waits 5 seconds before it asks again. When the first lookup is slow, a
//! second one starts and the first answer wins.

use std::future::Future;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

const SECOND_LOOKUP_AFTER: Duration = Duration::from_millis(700);
const SLOW_CONNECT: Duration = Duration::from_secs(1);

pub(crate) async fn lookup(host: &str, port: u16) -> Result<Vec<SocketAddr>, String> {
    first_answer(SECOND_LOOKUP_AFTER, || {
        let host = host.to_string();
        async move {
            tokio::net::lookup_host((host.as_str(), port))
                .await
                .map(Iterator::collect)
                .map_err(|e| e.to_string())
        }
    })
    .await
}

async fn first_answer<T, F, Fut>(wait: Duration, ask: F) -> Result<T, String>
where
    F: Fn() -> Fut,
    Fut: Future<Output = Result<T, String>>,
{
    let first = ask();
    tokio::pin!(first);
    if let Ok(answer) = tokio::time::timeout(wait, &mut first).await {
        return answer;
    }
    let second = ask();
    tokio::pin!(second);
    tokio::select! {
        answer = &mut first => match answer { Ok(v) => Ok(v), Err(_) => second.await },
        answer = &mut second => match answer { Ok(v) => Ok(v), Err(_) => first.await },
    }
}

/// Where a slow connection spent its time. Host names and errors stay out of the log.
pub(crate) fn log_if_slow(started: Instant, lookup_took: Duration, tcp_took: Duration) {
    let total = started.elapsed();
    if total >= SLOW_CONNECT {
        eprintln!(
            r#"{{"event":"postgres_connect_slow","total_ms":{},"name_lookup_ms":{},"tcp_ms":{}}}"#,
            total.as_millis(),
            lookup_took.as_millis(),
            tcp_took.as_millis()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const SHORT: Duration = Duration::from_millis(20);

    #[tokio::test]
    async fn a_lost_first_lookup_does_not_delay_the_connection() {
        let asked = AtomicUsize::new(0);
        let started = Instant::now();
        let answer = first_answer(SHORT, || {
            let n = asked.fetch_add(1, Ordering::SeqCst);
            async move {
                if n == 0 {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
                Ok(n)
            }
        })
        .await;
        assert_eq!(answer, Ok(1));
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[tokio::test]
    async fn a_quick_answer_or_error_asks_once() {
        for expected in [Ok(7), Err(String::from("not found"))] {
            let asked = AtomicUsize::new(0);
            let answer = first_answer(SHORT, || {
                asked.fetch_add(1, Ordering::SeqCst);
                let value: Result<i32, String> = expected.clone();
                async move { value }
            })
            .await;
            assert_eq!(answer, expected);
            assert_eq!(asked.load(Ordering::SeqCst), 1);
        }
    }

    #[tokio::test]
    async fn a_failed_second_lookup_still_waits_for_the_first() {
        let asked = AtomicUsize::new(0);
        let answer = first_answer(SHORT, || {
            let n = asked.fetch_add(1, Ordering::SeqCst);
            async move {
                if n == 0 {
                    tokio::time::sleep(SHORT * 4).await;
                    Ok(n)
                } else {
                    Err(String::from("refused"))
                }
            }
        })
        .await;
        assert_eq!(answer, Ok(0));
    }
}
