// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Per-deployment 429 cooldown + 10-second sliding token-bucket pacer for `/api/v1/chat/benchmark`.
//!
//! Azure OpenAI enforces TPM limits over tight ~10-second sliding windows and reserves
//! `prompt_tokens + max_completion_tokens` up front. Without per-deployment pacing, a 44-way
//! global pool bursts 5-8 concurrent requests onto 333K-TPM deployments (whose 10s allowance is
//! only ~55K tokens), causing cascading HTTP 429s even when the 60s average TPM is <50%.
//! This module bounds each deployment's 10-second token reservation and active concurrency
//! proportionally to its weight (`w=3 -> 1000K TPM`, `w=1 -> 333K TPM`) so 429s drop to ~0.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{OnceLock, RwLock};

const MIN_DEPLOYMENT_429_COOLDOWN_MS: u64 = 1_500;
const MAX_DEPLOYMENT_429_COOLDOWN_MS: u64 = 15_000;
const TOKEN_BUCKET_WINDOW_MS: u64 = 10_000;
/// 10-second safe token reservation ceiling per weight unit (w=1 -> 333K TPM -> ~42K/10s;
/// w=3 -> 1000K TPM -> ~126K/10s; keeps ~24% headroom below Azure's 10s admission cliff).
const TOKENS_PER_10S_PER_WEIGHT: u64 = 42_000;
const MAX_INFLIGHT_PER_WEIGHT: usize = 4;

static DEPLOYMENT_429_COOLDOWN_UNTIL_MS: OnceLock<RwLock<BTreeMap<String, u64>>> = OnceLock::new();
static DEPLOYMENT_PACER_STATE: OnceLock<RwLock<BTreeMap<String, DeploymentPacer>>> =
    OnceLock::new();

#[derive(Default)]
struct DeploymentPacer {
    inflight: usize,
    window: VecDeque<(u64, u64)>,
    window_tokens: u64,
}

fn cooldown_store() -> &'static RwLock<BTreeMap<String, u64>> {
    DEPLOYMENT_429_COOLDOWN_UNTIL_MS.get_or_init(|| RwLock::new(BTreeMap::new()))
}

fn pacer_store() -> &'static RwLock<BTreeMap<String, DeploymentPacer>> {
    DEPLOYMENT_PACER_STATE.get_or_init(|| RwLock::new(BTreeMap::new()))
}

pub(super) struct DeploymentLease {
    key: String,
}

impl Drop for DeploymentLease {
    fn drop(&mut self) {
        if let Ok(mut map) = pacer_store().write() {
            if let Some(st) = map.get_mut(&self.key) {
                st.inflight = st.inflight.saturating_sub(1);
            }
        }
    }
}

/// Attempts to acquire an admission lease for `deployment` respecting both per-deployment
/// concurrency (`weight * 4`, capped at 14) and 10-second sliding token reservation
/// (`weight * 42_000`). Returns `None` immediately (zero blocking!) when that deployment is
/// at its 10s cliff so the caller can route to another deployment or sleep outside the semaphore.
pub(super) fn try_acquire_deployment_lease(
    deployment: &str,
    weight: u8,
    estimated_tokens: u64,
    now_ms: u64,
) -> Option<DeploymentLease> {
    let key = deployment.trim().to_ascii_lowercase();
    if key.is_empty() {
        return None;
    }
    let w = u64::from(weight.max(1));
    let max_inflight = (usize::from(weight.max(1)).saturating_mul(MAX_INFLIGHT_PER_WEIGHT)).min(14);
    let max_10s_tokens = w.saturating_mul(TOKENS_PER_10S_PER_WEIGHT);
    let reserve = estimated_tokens.clamp(1_000, max_10s_tokens);
    let mut map = pacer_store().write().ok()?;
    let st = map.entry(key.clone()).or_default();
    let cutoff = now_ms.saturating_sub(TOKEN_BUCKET_WINDOW_MS);
    while let Some(&(ts, tok)) = st.window.front() {
        if ts < cutoff {
            st.window.pop_front();
            st.window_tokens = st.window_tokens.saturating_sub(tok);
        } else {
            break;
        }
    }
    if st.inflight >= max_inflight {
        return None;
    }
    if st.window_tokens > 0 && st.window_tokens.saturating_add(reserve) > max_10s_tokens {
        return None;
    }
    st.inflight = st.inflight.saturating_add(1);
    st.window.push_back((now_ms, reserve));
    st.window_tokens = st.window_tokens.saturating_add(reserve);
    Some(DeploymentLease { key })
}

#[must_use]
pub(super) fn parse_retry_after_ms(err: &str) -> Option<u64> {
    let low = err.to_ascii_lowercase();
    for needle in ["retry-after-ms=", "x-ms-retry-after-ms: "] {
        if let Some(pos) = low.find(needle) {
            let digits: String = low[pos + needle.len()..]
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            if let Ok(ms) = digits.parse::<u64>() {
                if ms > 0 {
                    return Some(ms.min(60_000));
                }
            }
        }
    }
    for needle in ["retry after ", "retry-after: ", "retry_after="] {
        if let Some(pos) = low.find(needle) {
            let digits: String = low[pos + needle.len()..]
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            if let Ok(sec) = digits.parse::<u64>() {
                if sec > 0 {
                    return Some(sec.min(60) * 1000);
                }
            }
        }
    }
    None
}

#[must_use]
pub(super) fn estimate_request_tokens(
    system_len: usize,
    history_len: usize,
    user_len: usize,
) -> u64 {
    let approx_prompt = (system_len
        .saturating_add(history_len)
        .saturating_add(user_len) as u64)
        / 4;
    // Account for ~55% prompt cache discount on repeated prefixes plus 2048 completion reservation
    (approx_prompt / 2).saturating_add(2_048)
}

pub(super) fn mark_deployment_429_cooldown(
    deployment: &str,
    retry_after_ms: Option<u64>,
    now_ms: u64,
) {
    let key = deployment.trim().to_ascii_lowercase();
    if key.is_empty() {
        return;
    }
    let dur_ms = retry_after_ms
        .unwrap_or(MIN_DEPLOYMENT_429_COOLDOWN_MS)
        .clamp(
            MIN_DEPLOYMENT_429_COOLDOWN_MS,
            MAX_DEPLOYMENT_429_COOLDOWN_MS,
        );
    let until = now_ms.saturating_add(dur_ms);
    if let Ok(mut map) = cooldown_store().write() {
        let cur = map.get(&key).copied().unwrap_or(0);
        map.insert(key, cur.max(until));
    }
}

pub(super) fn is_deployment_cooled_down(deployment: &str, now_ms: u64) -> bool {
    let key = deployment.trim().to_ascii_lowercase();
    cooldown_store()
        .read()
        .ok()
        .and_then(|map| map.get(&key).copied())
        .is_some_and(|until| now_ms < until)
}

pub(super) fn clear_deployment_cooldown(deployment: &str) {
    let key = deployment.trim().to_ascii_lowercase();
    if let Ok(mut map) = cooldown_store().write() {
        map.remove(&key);
    }
}

pub(super) fn sticky_target_start_index(key: &str, len: usize) -> usize {
    if len <= 1 {
        return 0;
    }
    key.bytes().fold(0_usize, |acc, b| {
        acc.wrapping_mul(31).wrapping_add(usize::from(b))
    }) % len
}

pub(super) fn sticky_weighted_target_start_index(key: &str, weights: &[u8]) -> usize {
    if weights.len() <= 1 {
        return 0;
    }
    let total: usize = weights.iter().map(|&w| usize::from(w.max(1))).sum();
    let mut slot = sticky_target_start_index(key, total.max(1));
    for (idx, &w) in weights.iter().enumerate() {
        let span = usize::from(w.max(1));
        if slot < span {
            return idx;
        }
        slot -= span;
    }
    0
}

pub(super) fn active_cooled_deployments_count(now_ms: u64) -> usize {
    cooldown_store()
        .read()
        .map(|map| map.values().filter(|&&until| now_ms < until).count())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn per_deployment_cooldown_skips_active_window_and_recovers_on_expiry_or_success() {
        let dep = "test-unit-gpt-6-luna-dz-krc";
        clear_deployment_cooldown(dep);
        assert!(!is_deployment_cooled_down(dep, 10_000));
        mark_deployment_429_cooldown(dep, Some(3_000), 10_000);
        assert!(is_deployment_cooled_down(dep, 11_000));
        assert!(!is_deployment_cooled_down(dep, 13_001));
        mark_deployment_429_cooldown(dep, Some(99_000), 20_000);
        assert!(is_deployment_cooled_down(dep, 34_999));
        assert!(!is_deployment_cooled_down(dep, 35_001));
        clear_deployment_cooldown(dep);
        assert!(!is_deployment_cooled_down(dep, 20_500));

        // Per-deployment 10s token bucket & concurrency cap (w=1 -> max 4 inflight, 42K tok/10s)
        let d = "test-pacer-333k-dep";
        let l1 = try_acquire_deployment_lease(d, 1, 20_000, 100_000);
        assert!(l1.is_some());
        let l2 = try_acquire_deployment_lease(d, 1, 20_000, 100_100);
        assert!(l2.is_some());
        // 40K + 10K > 42K ceiling in same 10s window -> must reject without blocking
        assert!(try_acquire_deployment_lease(d, 1, 10_000, 100_200).is_none());
        drop(l1);
        drop(l2);
        // After 10s window slides past, budget fully replenishes
        let l3 = try_acquire_deployment_lease(d, 1, 25_000, 111_000);
        assert!(l3.is_some());
        drop(l3);
    }
}
