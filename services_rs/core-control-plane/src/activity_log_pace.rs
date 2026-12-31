// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! How often FDAI reads the Activity Log of one subscription.
//!
//! Azure answers 50 reads in 30 seconds for each subscription and refuses the rest for 30 seconds
//! (`ActivityLogSubscriptionThrottledError`). No header of an answer shows this limit. Several readers of
//! this process share it, so all of them ask here first. Work about the past leaves room for the readers
//! of what happens now.

use std::collections::{HashMap, VecDeque};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::Duration;
use tokio::time::Instant;

const PERIOD: Duration = Duration::from_secs(30);
/// Of the 50, some stay for other programs with the same identity.
const FOR_ALL: usize = 45;
const FOR_THE_PAST: usize = 30;

#[derive(Default)]
struct Reads {
    at: VecDeque<Instant>,
    refused_until: Option<Instant>,
}

impl Reads {
    /// `None` when `limit` allows a read now, else the time to ask again.
    fn wait_until(&mut self, now: Instant, limit: usize) -> Option<Instant> {
        while self.at.front().is_some_and(|at| *at + PERIOD <= now) {
            self.at.pop_front();
        }
        if let Some(until) = self.refused_until.filter(|until| *until > now) {
            return Some(until);
        }
        self.at.len().checked_sub(limit).and_then(|over| self.at.get(over)).map(|at| *at + PERIOD)
    }
}

static READS: LazyLock<Mutex<HashMap<String, Reads>>> = LazyLock::new(Mutex::default);

/// The subscription whose Activity Log this URL or path reads.
fn subscription_of(url: &str) -> Option<String> {
    let path = url.split('?').next()?.to_ascii_lowercase();
    let (before, _) = path.split_once("/providers/microsoft.insights/eventtypes/management/values")?;
    let id = before.split_once("/subscriptions/")?.1;
    (!id.is_empty() && !id.contains('/')).then(|| id.to_string())
}

fn ask(subscription: &str, limit: usize, takes: bool) -> Option<Instant> {
    let mut reads = READS.lock().unwrap_or_else(PoisonError::into_inner);
    let of = reads.entry(subscription.to_string()).or_default();
    let now = Instant::now();
    let wait = of.wait_until(now, limit);
    if wait.is_none() && takes {
        of.at.push_back(now);
    }
    wait
}

/// Waits until this request is allowed and counts it. Any other request passes at once.
pub(crate) async fn take_turn(url: &str) {
    let Some(subscription) = subscription_of(url) else { return };
    while let Some(until) = ask(&subscription, FOR_ALL, true) {
        tokio::time::sleep_until(until).await;
    }
}

/// Waits until a read about the past leaves enough for the present. The request itself still takes its turn.
pub(crate) async fn wait_for_room(url: &str) {
    let Some(subscription) = subscription_of(url) else { return };
    while let Some(until) = ask(&subscription, FOR_THE_PAST, false) {
        tokio::time::sleep_until(until).await;
    }
}

/// Azure refused a request, so nobody asks for this subscription for a while.
pub(crate) fn was_refused(url: &str) {
    let Some(subscription) = subscription_of(url) else { return };
    let mut reads = READS.lock().unwrap_or_else(PoisonError::into_inner);
    reads.entry(subscription).or_default().refused_until = Some(Instant::now() + PERIOD);
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]
    use super::*;

    #[test]
    fn only_reads_of_the_activity_log_of_a_subscription_count() {
        let of = |url: &str| subscription_of(url);
        let log = "providers/Microsoft.Insights/eventtypes/management/values?api-version=2015-04-01";
        assert_eq!(of(&format!("https://management.azure.com/subscriptions/AB-1/{log}")).as_deref(), Some("ab-1"));
        assert_eq!(of(&format!("/subscriptions/ab-1/{log}&$skipToken=x")).as_deref(), Some("ab-1"));
        assert_eq!(of(&format!("https://management.azure.com/{log}")), None);
        assert_eq!(of("/subscriptions/ab-1/resources?x=/providers/microsoft.insights/eventtypes/management/values"), None);
    }

    #[test]
    fn the_present_has_room_while_the_past_waits() {
        let (mut reads, start) = (Reads::default(), Instant::now());
        for at in 0..FOR_THE_PAST {
            let now = start + Duration::from_millis(at as u64 * 100);
            assert_eq!(reads.wait_until(now, FOR_THE_PAST), None);
            reads.at.push_back(now);
        }
        let now = start + Duration::from_secs(5);
        assert_eq!(reads.wait_until(now, FOR_THE_PAST), Some(start + PERIOD), "until the first of them is old");
        for _ in FOR_THE_PAST..FOR_ALL {
            assert_eq!(reads.wait_until(now, FOR_ALL), None);
            reads.at.push_back(now);
        }
        assert_eq!(reads.wait_until(now, FOR_ALL), Some(start + PERIOD));
        // For the past, sixteen of them have to be old.
        assert_eq!(reads.wait_until(now, FOR_THE_PAST), Some(start + Duration::from_millis(1_500) + PERIOD));
        assert_eq!(reads.wait_until(start + PERIOD, FOR_ALL), None);
    }

    #[test]
    fn a_refusal_holds_everybody_back() {
        let now = Instant::now();
        let mut reads = Reads { refused_until: Some(now + PERIOD), ..Reads::default() };
        assert_eq!(reads.wait_until(now, FOR_ALL), Some(now + PERIOD));
        assert_eq!(reads.wait_until(now + PERIOD, FOR_ALL), None);
    }

    #[tokio::test]
    async fn one_subscription_never_waits_for_another() {
        let url = |id: &str| format!("/subscriptions/{id}/providers/Microsoft.Insights/eventtypes/management/values");
        was_refused(&url("pace-refused"));
        tokio::time::timeout(Duration::from_secs(1), take_turn(&url("pace-other"))).await.expect("at once");
        assert!(tokio::time::timeout(Duration::from_millis(50), take_turn(&url("pace-refused"))).await.is_err());
    }
}
