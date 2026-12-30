// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Tells a model that cannot be reached from one that is slow. A blocked network drops every packet, so a
//! call to the model hangs until its own time limit. A connection test next to the call finds that out in
//! seconds, and every later question gets its records at once until the address answers again.

use super::patient_model::ModelFailure;
use crate::outbound_paths::{connects, tls_connector, Cause};
use std::collections::HashMap;
use std::future::Future;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// How long nothing may answer before the address counts as unreachable. A lost packet is sent again
/// after one second, and the plan of a question has seven seconds in all.
const UNREACHABLE_AFTER: Duration = Duration::from_secs(3);
/// A call to a model that answered a moment ago is slow rather than cut off, so its test waits and takes longer.
const ANSWERED_LATELY: Duration = Duration::from_secs(60);
const SLOW_CALL: Duration = Duration::from_secs(5);
const UNREACHABLE_AFTER_AN_ANSWER: Duration = Duration::from_secs(15);
/// One connection can hang while the next one opens, and it once ended a look into Azure of 100 seconds.
const ONE_TRY: Duration = Duration::from_millis(2500);
const TRY_AGAIN: Duration = Duration::from_millis(400);
/// While the address is unreachable it is tested in the background, so no question waits for that.
const RECHECK_EVERY: Duration = Duration::from_secs(3);
/// Nobody may ask for hours. The next question after that tests the address itself again.
const RECHECK_FOR: Duration = Duration::from_secs(600);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Address {
    host: String,
    port: u16,
}

impl Address {
    /// Only `https` addresses are tested. Plain ones are local stand-ins.
    fn of(endpoint: &str) -> Option<Self> {
        let uri = endpoint.trim().parse::<axum::http::Uri>().ok()?;
        (uri.scheme_str() == Some("https")).then_some(())?;
        Some(Self { host: uri.host()?.to_string(), port: uri.port_u16().unwrap_or(443) })
    }
}

enum Known {
    Answered(Instant),
    Unreachable(Cause),
}

fn known() -> &'static Mutex<HashMap<Address, Known>> {
    static KNOWN: OnceLock<Mutex<HashMap<Address, Known>>> = OnceLock::new();
    KNOWN.get_or_init(Mutex::default)
}

fn remember(address: &Address, state: Option<Known>) {
    let mut known = known().lock().unwrap_or_else(PoisonError::into_inner);
    match state {
        Some(state) => known.insert(address.clone(), state),
        None => known.remove(address),
    };
}

fn failure(address: &Address, cause: Cause) -> ModelFailure {
    let cause = match cause {
        Cause::NameNotFound => "its name has no address",
        Cause::NoAnswer => "nothing answers",
        Cause::Refused => "the connection was refused",
        Cause::CutOff => "the connection was cut off",
        Cause::ForeignCertificate => "another server answers in its place",
    };
    ModelFailure::unreachable(format!("cannot connect to {}:{}: {cause}", address.host, address.port))
}

/// Tries to connect until `limit` is over. `None` when the address answers.
async fn cause_after(address: &Address, limit: Duration) -> Option<Cause> {
    let tls = tls_connector()?;
    cause_of_tries(limit, || connects(&address.host, address.port, &tls)).await
}

async fn cause_of_tries<R>(limit: Duration, open: impl Fn() -> R) -> Option<Cause>
where
    R: Future<Output = Result<(), Cause>>,
{
    let until = Instant::now() + limit;
    loop {
        let left = until.saturating_duration_since(Instant::now());
        let cause = match tokio::time::timeout(left.min(ONE_TRY), open()).await {
            Ok(Ok(())) => return None,
            Ok(Err(cause)) => cause,
            Err(_) => Cause::NoAnswer,
        };
        if until.saturating_duration_since(Instant::now()) <= TRY_AGAIN {
            return Some(cause);
        }
        tokio::time::sleep(TRY_AGAIN).await;
    }
}

/// Runs `call`, and gives it up as soon as it is clear that the model behind `endpoint` cannot be reached.
pub(super) async fn while_reachable<T>(
    endpoint: &str,
    call: impl Future<Output = Result<T, ModelFailure>>,
) -> Result<T, ModelFailure> {
    let Some(address) = Address::of(endpoint) else { return call.await };
    let lately = match known().lock().unwrap_or_else(PoisonError::into_inner).get(&address) {
        Some(Known::Unreachable(cause)) => return Err(failure(&address, *cause)),
        Some(Known::Answered(at)) => at.elapsed() < ANSWERED_LATELY,
        None => false,
    };
    let test = async {
        let limit = if lately {
            tokio::time::sleep(SLOW_CALL).await;
            UNREACHABLE_AFTER_AN_ANSWER
        } else {
            UNREACHABLE_AFTER
        };
        match cause_after(&address, limit).await {
            Some(cause) => cause,
            None => std::future::pending().await,
        }
    };
    tokio::select! {
        biased;
        answer = call => {
            if answer.is_ok() {
                remember(&address, Some(Known::Answered(Instant::now())));
            }
            answer
        }
        cause = test => {
            eprintln!("chat model: {}", failure(&address, cause).message);
            remember(&address, Some(Known::Unreachable(cause)));
            let test = address.clone();
            tokio::spawn(async move {
                watch(&test, RECHECK_EVERY, || cause_after(&test, UNREACHABLE_AFTER)).await;
            });
            Err(failure(&address, cause))
        }
    }
}

/// Tests an unreachable address until it answers.
async fn watch<F, R>(address: &Address, every: Duration, cause: F)
where
    F: Fn() -> R,
    R: Future<Output = Option<Cause>>,
{
    let until = Instant::now() + RECHECK_FOR;
    while Instant::now() < until {
        tokio::time::sleep(every).await;
        match cause().await {
            Some(cause) => remember(address, Some(Known::Unreachable(cause))),
            None => {
                eprintln!("chat model: {}:{} answers again", address.host, address.port);
                break;
            }
        }
    }
    remember(address, None);
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn slow_answer() -> Result<u8, ModelFailure> {
        tokio::time::sleep(Duration::from_secs(30)).await;
        Ok(1)
    }

    #[tokio::test]
    async fn a_model_that_cannot_be_reached_is_found_out_fast_and_then_at_once() {
        // A port that was free a moment ago refuses the connection.
        let port = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("port").local_addr().expect("address").port();
        let endpoint = format!("https://127.0.0.1:{port}/openai");
        let started = Instant::now();
        let first = while_reachable(&endpoint, slow_answer()).await.expect_err("unreachable");
        assert_eq!((first.code, first.status), ("model_unreachable", 503));
        assert!(started.elapsed() < Duration::from_secs(5));
        let started = Instant::now();
        let second = while_reachable(&endpoint, slow_answer()).await.expect_err("still unreachable");
        assert_eq!(second.code, "model_unreachable");
        assert!(started.elapsed() < Duration::from_millis(200));
    }

    #[tokio::test]
    async fn a_silent_address_counts_as_unreachable() {
        // It takes the connection and never says a word, as a firewall that inspects names does.
        let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("port");
        let endpoint = format!("https://127.0.0.1:{}", silent.local_addr().expect("address").port());
        let started = Instant::now();
        let failed = while_reachable(&endpoint, slow_answer()).await.expect_err("unreachable");
        assert!(failed.message.ends_with("nothing answers"), "{}", failed.message);
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[tokio::test]
    async fn one_connection_that_hangs_does_not_decide() {
        let tries = std::cell::Cell::new(0);
        let open = || {
            tries.set(tries.get() + 1);
            let hangs = tries.get() == 1;
            async move { if hangs { std::future::pending().await } else { Ok(()) } }
        };
        assert_eq!(cause_of_tries(UNREACHABLE_AFTER_AN_ANSWER, open).await, None);
        assert_eq!(tries.get(), 2);
    }

    #[tokio::test]
    async fn the_model_is_asked_again_once_the_address_answers() {
        let endpoint = "https://recovering.example";
        let address = Address::of(endpoint).expect("address");
        remember(&address, Some(Known::Unreachable(Cause::NoAnswer)));
        assert!(while_reachable(endpoint, async { Ok(1) }).await.is_err());
        let tests = std::cell::Cell::new(0);
        watch(&address, Duration::from_millis(5), || {
            tests.set(tests.get() + 1);
            std::future::ready((tests.get() < 3).then_some(Cause::NoAnswer))
        })
        .await;
        assert_eq!(tests.get(), 3);
        assert_eq!(while_reachable(endpoint, async { Ok(1) }).await, Ok(1));
    }

    #[tokio::test]
    async fn an_answer_and_a_plain_address_are_left_alone() {
        assert_eq!(while_reachable("https://127.0.0.1:9", async { Ok(7) }).await, Ok(7));
        assert_eq!(while_reachable("http://127.0.0.1:9", async { Ok(7) }).await, Ok(7));
        assert_eq!(Address::of("https://a.example/openai/"), Some(Address { host: String::from("a.example"), port: 443 }));
    }
}
