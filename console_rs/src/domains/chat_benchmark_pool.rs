//! Per-deployment 429 cooldown tracker for the dedicated benchmark channel (`/api/v4/chat/benchmark`).
//!
//! When one deployment in a multi-deployment pool returns HTTP 429, concurrent in-flight requests
//! immediately skip that deployment until its bounded `Retry-After` cooldown expires and route
//! directly to healthy pool deployments with zero wait. If every deployment is simultaneously cooled,
//! callers fall back to sticky weighted ordering so requests never starve.

use std::collections::BTreeMap;
use std::sync::{OnceLock, RwLock};

const MIN_DEPLOYMENT_429_COOLDOWN_MS: u64 = 1_500;
const MAX_DEPLOYMENT_429_COOLDOWN_MS: u64 = 15_000;

static DEPLOYMENT_429_COOLDOWN_UNTIL_MS: OnceLock<RwLock<BTreeMap<String, u64>>> = OnceLock::new();

fn cooldown_store() -> &'static RwLock<BTreeMap<String, u64>> {
    DEPLOYMENT_429_COOLDOWN_UNTIL_MS.get_or_init(|| RwLock::new(BTreeMap::new()))
}

pub(super) fn mark_deployment_429_cooldown(deployment: &str, retry_after_ms: Option<u64>, now_ms: u64) {
    let key = deployment.trim().to_ascii_lowercase();
    if key.is_empty() {
        return;
    }
    let dur_ms = retry_after_ms
        .unwrap_or(MIN_DEPLOYMENT_429_COOLDOWN_MS)
        .clamp(MIN_DEPLOYMENT_429_COOLDOWN_MS, MAX_DEPLOYMENT_429_COOLDOWN_MS);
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
    if len <= 1 { return 0; }
    key.bytes().fold(0_usize, |acc, b| acc.wrapping_mul(31).wrapping_add(usize::from(b))) % len
}

pub(super) fn sticky_weighted_target_start_index(key: &str, weights: &[u8]) -> usize {
    if weights.len() <= 1 { return 0; }
    let total: usize = weights.iter().map(|&w| usize::from(w.max(1))).sum();
    let mut slot = sticky_target_start_index(key, total.max(1));
    for (idx, &w) in weights.iter().enumerate() {
        let span = usize::from(w.max(1));
        if slot < span { return idx; }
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
    }
}
