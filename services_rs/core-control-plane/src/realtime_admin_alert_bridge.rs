//! Real-time Admin Alert Bridge for `core-control-plane`.
//!
//! Ensures autonomous background detectors (50+ subscription security shield scans,
//! unauthorized PostgreSQL direct-access intrusion guard, and Pantheon OPA control-loop
//! Critical/High rule violations) immediately notify operators without waiting for manual UI sync.
//!
//! Security & Reliability Invariants:
//! - Strictly `execution_authority = false` (notification only; never mutates cloud resources).
//! - Outbound SSRF guard: allows `https://` endpoints or explicit loopback HTTP (`127.0.0.1`,
//!   `[::1]`, `localhost`) for local operator-service / tests; rejects plaintext non-loopback URLs.
//! - Per-`dedup_key` 300s cooldown with bounded LRU-like eviction (`MAX_ADMIN_ALERT_COOLDOWN_KEYS`).
//! - Bounded async concurrency (`Semaphore(4)`) and 5s HTTP timeout so alerts never block control loops.
//! - Honest unconfigured telemetry (`skipped_unconfigured_total`); never fabricates delivery success
//!   and never logs or returns secrets.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_contracts::digest::now_unix_secs;
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::{body::Bytes, header, Method, Request};
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::{client::legacy::Client, rt::TokioExecutor};
use fdai_http_runtime::serde_json::{self, json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock, RwLock};
use std::time::Duration;
use tokio::sync::Semaphore;

pub const ADMIN_ALERT_COOLDOWN_SECS: u64 = 300;
pub const MAX_ADMIN_ALERT_COOLDOWN_KEYS: usize = 2_048;
pub const MAX_ADMIN_ALERTS_PER_CALL: usize = 16;
const ALERT_HTTP_TIMEOUT_SECS: u64 = 5;
const MAX_ALERT_RESPONSE_BYTES: usize = 64 * 1024;
const MAX_CONCURRENT_ALERT_DELIVERIES: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdminAlertSignal {
    pub dedup_key: String,
    pub source: String,
    pub severity: String,
    pub scope: String,
    pub title: String,
    pub body: String,
    pub recommended_action: String,
    pub requires_hil_approval: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AdminAlertDispatchOutcome {
    pub queued: usize,
    pub deduplicated: usize,
    pub skipped_low_severity: usize,
    pub skipped_unconfigured: usize,
    pub dropped_budget: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AdminAlertTarget {
    OperatorService {
        base_url: String,
        operator_token: Option<String>,
    },
    SlackBot {
        bot_token: String,
        channel_id: String,
    },
    Webhook {
        webhook_url: String,
    },
}

#[derive(Clone, Debug, Default)]
struct BridgeLedger {
    /// Maps `source:dedup_key` -> `(last_dispatched_unix_secs, severity_priority_rank)`.
    /// Storing the last severity rank enables 0s immediate re-delivery when an active
    /// `High` (1) alert escalates to `Critical` (0) within the cooldown window.
    cooldowns: BTreeMap<String, (u64, u8)>,
    dispatched_total: u64,
    deduplicated_total: u64,
    skipped_unconfigured_total: u64,
    delivery_failures_total: u64,
    dropped_budget_total: u64,
}

#[derive(Clone, Debug)]
pub struct AdminAlertBridge {
    target_override: Option<Vec<AdminAlertTarget>>,
    ledger: Arc<RwLock<BridgeLedger>>,
    inflight: Arc<Semaphore>,
}

impl Default for AdminAlertBridge {
    fn default() -> Self {
        Self::new_from_env()
    }
}

impl AdminAlertBridge {
    #[must_use]
    pub fn new_from_env() -> Self {
        Self {
            target_override: None,
            ledger: Arc::new(RwLock::new(BridgeLedger::default())),
            inflight: Arc::new(Semaphore::new(MAX_CONCURRENT_ALERT_DELIVERIES)),
        }
    }

    #[must_use]
    pub fn with_target(target: Option<AdminAlertTarget>) -> Self {
        Self {
            target_override: Some(target.into_iter().collect()),
            ledger: Arc::new(RwLock::new(BridgeLedger::default())),
            inflight: Arc::new(Semaphore::new(MAX_CONCURRENT_ALERT_DELIVERIES)),
        }
    }

    #[must_use]
    pub fn with_targets(targets: Vec<AdminAlertTarget>) -> Self {
        Self {
            target_override: Some(targets),
            ledger: Arc::new(RwLock::new(BridgeLedger::default())),
            inflight: Arc::new(Semaphore::new(MAX_CONCURRENT_ALERT_DELIVERIES)),
        }
    }

    #[must_use]
    pub fn resolve_targets(&self) -> Vec<AdminAlertTarget> {
        if let Some(ref ov) = self.target_override {
            return ov.iter().filter(|t| target_is_safe(t)).cloned().collect();
        }
        resolve_targets_from_env()
    }

    #[must_use]
    pub fn resolve_target(&self) -> Option<AdminAlertTarget> {
        self.resolve_targets().into_iter().next()
    }

    #[must_use]
    pub fn status_snapshot(&self) -> Value {
        let targets = self.resolve_targets();
        let target = targets.first();
        let target_kind = match target {
            Some(AdminAlertTarget::OperatorService { .. }) => "operator_service",
            Some(AdminAlertTarget::SlackBot { .. }) => "slack_bot",
            Some(AdminAlertTarget::Webhook { .. }) => "webhook",
            None => "unconfigured",
        };
        let (dispatched, dedup, unconf, failed, dropped_budget, tracked) = self.ledger.read().map_or(
            (0, 0, 0, 0, 0, 0),
            |g| {
                (
                    g.dispatched_total,
                    g.deduplicated_total,
                    g.skipped_unconfigured_total,
                    g.delivery_failures_total,
                    g.dropped_budget_total,
                    g.cooldowns.len(),
                )
            },
        );
        json!({
            "execution_authority": false,
            "secrets_exposed": false,
            "target_configured": target.is_some(),
            "target_kind": target_kind,
            "fallback_targets_count": targets.len().saturating_sub(1),
            "cooldown_secs": ADMIN_ALERT_COOLDOWN_SECS,
            "dispatched_total": dispatched,
            "deduplicated_total": dedup,
            "skipped_unconfigured_total": unconf,
            "delivery_failures_total": failed,
            "dropped_budget_total": dropped_budget,
            "tracked_cooldown_keys": tracked
        })
    }

    pub fn dispatch_at(&self, signals: &[AdminAlertSignal], now_secs: u64) -> AdminAlertDispatchOutcome {
        let mut out = AdminAlertDispatchOutcome::default();
        let mut prioritized: Vec<&AdminAlertSignal> = Vec::with_capacity(signals.len());
        for sig in signals {
            if !is_actionable_severity(&sig.severity) || sig.dedup_key.trim().is_empty() {
                out.skipped_low_severity += 1;
                continue;
            }
            prioritized.push(sig);
        }
        // Always prioritize Critical over High so burst alerts across 50+ subscriptions
        // never starve Critical alerts behind High alerts under MAX_ADMIN_ALERTS_PER_CALL.
        prioritized.sort_by_key(|sig| severity_priority_rank(&sig.severity));

        let targets = self.resolve_targets();
        let mut seen_in_batch = std::collections::BTreeSet::new();
        let mut eligible: Vec<AdminAlertSignal> = Vec::new();
        let mut eligible_keys: Vec<(String, u8)> = Vec::new();

        for sig in prioritized {
            let key = format!("{}:{}", sig.source.trim(), sig.dedup_key.trim());
            let rank = severity_priority_rank(&sig.severity);
            if !seen_in_batch.insert(key.clone()) {
                out.deduplicated += 1;
                if let Ok(mut g) = self.ledger.write() {
                    g.deduplicated_total = g.deduplicated_total.saturating_add(1);
                }
                continue;
            }
            let in_cooldown = self.ledger.read().ok().is_some_and(|g| {
                g.cooldowns.get(&key).is_some_and(|&(last_ts, last_rank)| {
                    // Immediate 0s bypass when severity escalates (e.g. High(1) -> Critical(0)).
                    now_secs.saturating_sub(last_ts) < ADMIN_ALERT_COOLDOWN_SECS
                        && rank >= last_rank
                })
            });
            if in_cooldown {
                out.deduplicated += 1;
                if let Ok(mut g) = self.ledger.write() {
                    g.deduplicated_total = g.deduplicated_total.saturating_add(1);
                }
                continue;
            }
            if eligible.len() >= MAX_ADMIN_ALERTS_PER_CALL {
                out.dropped_budget += 1;
                if let Ok(mut g) = self.ledger.write() {
                    g.dropped_budget_total = g.dropped_budget_total.saturating_add(1);
                }
                continue;
            }
            eligible.push(sig.clone());
            eligible_keys.push((key, rank));
        }

        if eligible.is_empty() {
            return out;
        }
        if targets.is_empty() {
            // Do NOT poison cooldowns when unconfigured so operators receive alerts
            // immediately once a delivery channel is configured.
            out.skipped_unconfigured = eligible.len();
            if let Ok(mut g) = self.ledger.write() {
                g.skipped_unconfigured_total = g
                    .skipped_unconfigured_total
                    .saturating_add(eligible.len() as u64);
            }
            return out;
        }

        if let Ok(mut g) = self.ledger.write() {
            for (key, rank) in &eligible_keys {
                if g.cooldowns.len() >= MAX_ADMIN_ALERT_COOLDOWN_KEYS
                    && !g.cooldowns.contains_key(key)
                {
                    if let Some(oldest) = g
                        .cooldowns
                        .iter()
                        .min_by_key(|(_, (ts, _))| *ts)
                        .map(|(k, _)| k.clone())
                    {
                        g.cooldowns.remove(&oldest);
                    }
                }
                g.cooldowns.insert(key.clone(), (now_secs, *rank));
            }
            g.dispatched_total = g.dispatched_total.saturating_add(eligible.len() as u64);
        }
        out.queued = eligible.len();

        if tokio::runtime::Handle::try_current().is_ok() {
            let ledger = Arc::clone(&self.ledger);
            let sem = Arc::clone(&self.inflight);
            tokio::spawn(async move {
                let Ok(_permit) = sem.acquire_owned().await else {
                    return;
                };
                let outcome = deliver_across_targets(&targets, &eligible).await;
                if outcome.all_targets_unconfigured {
                    if let Ok(mut g) = ledger.write() {
                        g.dispatched_total =
                            g.dispatched_total.saturating_sub(eligible.len() as u64);
                        g.skipped_unconfigured_total = g
                            .skipped_unconfigured_total
                            .saturating_add(eligible.len() as u64);
                        for (key, rank) in &eligible_keys {
                            if g.cooldowns.get(key).copied() == Some((now_secs, *rank)) {
                                g.cooldowns.remove(key);
                            }
                        }
                    }
                } else if !outcome.failed_indices.is_empty() {
                    if let Ok(mut g) = ledger.write() {
                        g.delivery_failures_total = g
                            .delivery_failures_total
                            .saturating_add(1);
                        // Roll back cooldown entries ONLY for signals that actually failed so
                        // already-delivered signals are not duplicated while failed ones retry.
                        for idx in outcome.failed_indices {
                            if let Some((key, rank)) = eligible_keys.get(idx) {
                                if g.cooldowns.get(key).copied() == Some((now_secs, *rank)) {
                                    g.cooldowns.remove(key);
                                }
                            }
                        }
                    }
                }
            });
        }
        out
    }

    pub fn dispatch(&self, signals: &[AdminAlertSignal]) -> AdminAlertDispatchOutcome {
        self.dispatch_at(signals, now_unix_secs())
    }
}

static GLOBAL_BRIDGE: OnceLock<AdminAlertBridge> = OnceLock::new();

#[must_use]
pub fn global_admin_alert_bridge() -> &'static AdminAlertBridge {
    GLOBAL_BRIDGE.get_or_init(AdminAlertBridge::new_from_env)
}

pub fn dispatch_realtime_admin_alerts(signals: &[AdminAlertSignal]) -> AdminAlertDispatchOutcome {
    global_admin_alert_bridge().dispatch(signals)
}

#[must_use]
pub fn is_actionable_severity(severity: &str) -> bool {
    matches!(
        severity.trim().to_ascii_lowercase().as_str(),
        "critical" | "high"
    )
}

fn severity_priority_rank(severity: &str) -> u8 {
    match severity.trim().to_ascii_lowercase().as_str() {
        "critical" => 0,
        "high" => 1,
        _ => 2,
    }
}

fn is_retryable_delivery_error(err: &str) -> bool {
    if matches!(
        err,
        "alert_delivery_timeout"
            | "alert_delivery_network_error"
            | "slack_delivery_timeout"
            | "slack_delivery_network_error"
            | "webhook_delivery_timeout"
            | "webhook_delivery_network_error"
            | "slack_api_ratelimited"
            | "slack_api_fatal_error"
            | "slack_api_internal_error"
            | "slack_api_service_unavailable"
    ) {
        return true;
    }
    for prefix in [
        "alert_delivery_http_",
        "slack_delivery_http_",
        "webhook_delivery_http_",
    ] {
        if let Some(code_str) = err.strip_prefix(prefix) {
            if let Ok(code) = code_str.parse::<u16>() {
                return code == 408 || code == 429 || (500..=599).contains(&code);
            }
        }
    }
    false
}

#[derive(Debug, Default)]
struct MultiTargetDeliveryOutcome {
    failed_indices: Vec<usize>,
    all_targets_unconfigured: bool,
}

async fn deliver_across_targets(
    targets: &[AdminAlertTarget],
    signals: &[AdminAlertSignal],
) -> MultiTargetDeliveryOutcome {
    let mut pending_indices: Vec<usize> = (0..signals.len()).collect();
    let mut any_configured_attempt = false;
    for target in targets {
        if pending_indices.is_empty() {
            break;
        }
        let batch: Vec<AdminAlertSignal> =
            pending_indices.iter().map(|&i| signals[i].clone()).collect();
        match deliver_target_with_retry(target, &batch).await {
            TargetBatchResult::DeliveredAll => {
                any_configured_attempt = true;
                pending_indices.clear();
                break;
            }
            TargetBatchResult::PartialOrFailed(local_failed) => {
                any_configured_attempt = true;
                pending_indices = local_failed
                    .into_iter()
                    .filter_map(|local_idx| pending_indices.get(local_idx).copied())
                    .collect();
            }
            TargetBatchResult::TargetUnconfigured => {
                // Fall through to the next configured target (e.g. OperatorService had no
                // Slack bot token, so immediately try SlackBot or Webhook/Teams fallback).
                continue;
            }
        }
    }
    MultiTargetDeliveryOutcome {
        all_targets_unconfigured: !any_configured_attempt && !pending_indices.is_empty(),
        failed_indices: pending_indices,
    }
}

enum TargetBatchResult {
    DeliveredAll,
    PartialOrFailed(Vec<usize>),
    TargetUnconfigured,
}

async fn deliver_target_with_retry(
    target: &AdminAlertTarget,
    signals: &[AdminAlertSignal],
) -> TargetBatchResult {
    match target {
        AdminAlertTarget::OperatorService { .. } => {
            match deliver_operator_service_batch(target, signals).await {
                Ok(()) => TargetBatchResult::DeliveredAll,
                Err(err) if err == "operator_target_unconfigured" => {
                    TargetBatchResult::TargetUnconfigured
                }
                Err(first_err) if is_retryable_delivery_error(&first_err) => {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    match deliver_operator_service_batch(target, signals).await {
                        Ok(()) => TargetBatchResult::DeliveredAll,
                        Err(err) if err == "operator_target_unconfigured" => {
                            TargetBatchResult::TargetUnconfigured
                        }
                        Err(_) => TargetBatchResult::PartialOrFailed((0..signals.len()).collect()),
                    }
                }
                Err(_) => TargetBatchResult::PartialOrFailed((0..signals.len()).collect()),
            }
        }
        AdminAlertTarget::SlackBot { .. } | AdminAlertTarget::Webhook { .. } => {
            let mut failed = Vec::new();
            for (idx, sig) in signals.iter().enumerate() {
                let single_res = match deliver_single_signal(target, sig).await {
                    Ok(()) => Ok(()),
                    Err(first_err) if is_retryable_delivery_error(&first_err) => {
                        tokio::time::sleep(Duration::from_millis(250)).await;
                        deliver_single_signal(target, sig).await
                    }
                    Err(perm) => Err(perm),
                };
                if single_res.is_err() {
                    failed.push(idx);
                }
            }
            if failed.is_empty() {
                TargetBatchResult::DeliveredAll
            } else {
                TargetBatchResult::PartialOrFailed(failed)
            }
        }
    }
}

fn is_cloud_metadata_or_link_local_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            let [a, b, _, _] = v4.octets();
            v4.is_link_local() || (a == 169 && b == 254) || a == 0
        }
        std::net::IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_cloud_metadata_or_link_local_ip(std::net::IpAddr::V4(mapped));
            }
            let segs = v6.segments();
            if segs[0] == 0x0064 && segs[1] == 0xff9b && segs[2..6] == [0, 0, 0, 0] {
                let embedded = std::net::Ipv4Addr::new(
                    (segs[6] >> 8) as u8,
                    (segs[6] & 0xff) as u8,
                    (segs[7] >> 8) as u8,
                    (segs[7] & 0xff) as u8,
                );
                return is_cloud_metadata_or_link_local_ip(std::net::IpAddr::V4(embedded));
            }
            if segs[0] == 0x2002 {
                let embedded = std::net::Ipv4Addr::new(
                    (segs[1] >> 8) as u8,
                    (segs[1] & 0xff) as u8,
                    (segs[2] >> 8) as u8,
                    (segs[2] & 0xff) as u8,
                );
                return is_cloud_metadata_or_link_local_ip(std::net::IpAddr::V4(embedded));
            }
            (segs[0] & 0xffc0) == 0xfe80 || v6.is_unspecified()
        }
    }
}

/// Validates outbound alert destination URL against plaintext non-loopback, userinfo (`@`),
/// invalid port (`:0`), and cloud metadata/link-local SSRF (`169.254.169.254`, `fe80::`, etc.).
#[must_use]
pub fn is_allowed_outbound_endpoint(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || trimmed.len() > 2048
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    let valid_port = |p: &str| {
        !p.is_empty()
            && p.chars().all(|c| c.is_ascii_digit())
            && p.parse::<u16>().is_ok_and(|n| n > 0)
    };
    if let Some(rest) = lower.strip_prefix("https://") {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        if authority.is_empty() || authority.contains('@') {
            return false;
        }
        let (host, port_opt) = if let Some(after_open) = authority.strip_prefix('[') {
            let Some((v6, rem)) = after_open.split_once(']') else {
                return false;
            };
            if rem.is_empty() {
                (v6, None)
            } else if let Some(p) = rem.strip_prefix(':') {
                (v6, Some(p))
            } else {
                return false;
            }
        } else if let Some((h, p)) = authority.rsplit_once(':') {
            (h, Some(p))
        } else {
            (authority, None)
        };
        if let Some(port) = port_opt {
            if !valid_port(port) {
                return false;
            }
        }
        let host_clean = host.trim_end_matches('.');
        if host_clean.is_empty()
            || host_clean == "metadata.google.internal"
            || host_clean.ends_with(".metadata.google.internal")
        {
            return false;
        }
        if let Ok(ip) = host_clean.parse::<std::net::IpAddr>() {
            return !is_cloud_metadata_or_link_local_ip(ip);
        }
        return host_clean
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.'));
    }
    if let Some(rest) = lower.strip_prefix("http://") {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        if authority.is_empty() || authority.contains('@') {
            return false;
        }
        if authority == "127.0.0.1" || authority == "localhost" || authority == "[::1]" {
            return true;
        }
        if let Some(port) = authority
            .strip_prefix("127.0.0.1:")
            .or_else(|| authority.strip_prefix("localhost:"))
            .or_else(|| authority.strip_prefix("[::1]:"))
        {
            return valid_port(port);
        }
    }
    false
}

fn is_non_public_ipv4(ip: std::net::Ipv4Addr) -> bool {
    let [a, b, _, _] = ip.octets();
    ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_unspecified()
        || ip.is_multicast()
        || (a == 100 && (64..=127).contains(&b))
        || a == 0
}

fn is_non_public_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => is_non_public_ipv4(v4),
        std::net::IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_non_public_ipv4(mapped);
            }
            let segs = v6.segments();
            if segs[0..6] == [0, 0, 0, 0, 0, 0] && (segs[6] != 0 || segs[7] > 1) {
                let compat = std::net::Ipv4Addr::new(
                    (segs[6] >> 8) as u8,
                    (segs[6] & 0xff) as u8,
                    (segs[7] >> 8) as u8,
                    (segs[7] & 0xff) as u8,
                );
                if is_non_public_ipv4(compat) {
                    return true;
                }
            }
            if segs[0] == 0x0064 && segs[1] == 0xff9b && segs[2..6] == [0, 0, 0, 0] {
                let embedded = std::net::Ipv4Addr::new(
                    (segs[6] >> 8) as u8,
                    (segs[6] & 0xff) as u8,
                    (segs[7] >> 8) as u8,
                    (segs[7] & 0xff) as u8,
                );
                if is_non_public_ipv4(embedded) {
                    return true;
                }
            }
            if segs[0] == 0x2002 {
                let embedded = std::net::Ipv4Addr::new(
                    (segs[1] >> 8) as u8,
                    (segs[1] & 0xff) as u8,
                    (segs[2] >> 8) as u8,
                    (segs[2] & 0xff) as u8,
                );
                if is_non_public_ipv4(embedded) {
                    return true;
                }
            }
            let seg0 = segs[0];
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (seg0 & 0xfe00) == 0xfc00
                || (seg0 & 0xffc0) == 0xfe80
        }
    }
}

/// Strict SSRF guard for external HTTPS incoming webhooks (`FDAI_SLACK_WEBHOOK_URL` / `FDAI_ALERT_WEBHOOK_URL`).
/// Requires `https://`, forbids userinfo (`@`), and blocks loopback, private, link-local,
/// cloud metadata (`169.254.169.254`), IPv4-mapped IPv6, and internal hostnames.
#[must_use]
pub fn is_allowed_webhook_endpoint(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || trimmed.len() > 2048
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let (host, port_opt) = if let Some(after_open) = authority.strip_prefix('[') {
        let Some((v6, rem)) = after_open.split_once(']') else {
            return false;
        };
        if rem.is_empty() {
            (v6, None)
        } else if let Some(p) = rem.strip_prefix(':') {
            (v6, Some(p))
        } else {
            return false;
        }
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        (h, Some(p))
    } else {
        (authority, None)
    };
    if let Some(port) = port_opt {
        if port.is_empty()
            || !port.chars().all(|c| c.is_ascii_digit())
            || !port.parse::<u16>().is_ok_and(|n| n > 0)
        {
            return false;
        }
    }
    let host_clean = host.trim_end_matches('.');
    if host_clean.is_empty()
        || host_clean == "localhost"
        || host_clean.ends_with(".localhost")
        || host_clean.ends_with(".local")
        || host_clean.ends_with(".internal")
    {
        return false;
    }
    if let Ok(ip) = host_clean.parse::<std::net::IpAddr>() {
        return !is_non_public_ip(ip);
    }
    let valid_public_tld = host_clean
        .rsplit('.')
        .next()
        .is_some_and(|tld| tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic()));
    valid_public_tld
        && host_clean.contains('.')
        && host_clean
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.'))
}

fn target_is_safe(target: &AdminAlertTarget) -> bool {
    match target {
        AdminAlertTarget::OperatorService { base_url, .. } => is_allowed_outbound_endpoint(base_url),
        AdminAlertTarget::SlackBot {
            bot_token,
            channel_id,
        } => !bot_token.trim().is_empty() && !channel_id.trim().is_empty(),
        AdminAlertTarget::Webhook { webhook_url } => is_allowed_webhook_endpoint(webhook_url),
    }
}

fn resolve_targets_from_lookup<F: Fn(&str) -> Option<String>>(lookup: F) -> Vec<AdminAlertTarget> {
    let mut targets = Vec::new();
    if let Some(raw_url) = lookup("FDAI_OPERATOR_SERVICE_URL") {
        let clean = raw_url.trim().trim_end_matches('/').to_string();
        if is_allowed_outbound_endpoint(&clean) {
            let token = lookup("FDAI_OPERATOR_CONTROL_TOKEN")
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            targets.push(AdminAlertTarget::OperatorService {
                base_url: clean,
                operator_token: token,
            });
        }
    }
    let bot = lookup("FDAI_SLACK_BOT_TOKEN")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let ch = ["FDAI_SLACK_DEFAULT_CHANNEL_ID", "FDAI_SLACK_OPS_CHANNEL_ID", "FDAI_SLACK_APPROVAL_CHANNEL_ID"]
        .iter()
        .find_map(|key| {
            lookup(key)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        });
    if let (Some(bot_token), Some(channel_id)) = (bot, ch) {
        targets.push(AdminAlertTarget::SlackBot {
            bot_token,
            channel_id,
        });
    }
    let mut seen_webhooks = std::collections::BTreeSet::new();
    for key in [
        "FDAI_SLACK_WEBHOOK_URL",
        "FDAI_ALERT_WEBHOOK_URL",
        "FDAI_SLACK_OPS_WEBHOOK_URL",
        "FDAI_TEAMS_OPS_ENDPOINT",
    ] {
        if let Some(raw_wh) = lookup(key) {
            let clean = raw_wh.trim().to_string();
            if is_allowed_webhook_endpoint(&clean) && seen_webhooks.insert(clean.clone()) {
                targets.push(AdminAlertTarget::Webhook { webhook_url: clean });
            }
        }
    }
    targets
}

fn resolve_targets_from_env() -> Vec<AdminAlertTarget> {
    resolve_targets_from_lookup(|k| std::env::var(k).ok())
}

fn validate_slack_api_response_body(body_bytes: &[u8]) -> Result<(), String> {
    let parsed: Value = serde_json::from_slice(body_bytes)
        .map_err(|_| String::from("slack_api_invalid_json"))?;
    if parsed.get("ok").and_then(Value::as_bool) == Some(true) {
        return Ok(());
    }
    let raw_err = parsed
        .get("error")
        .and_then(Value::as_str)
        .unwrap_or("unknown_error");
    let sanitized: String = raw_err
        .trim()
        .to_ascii_lowercase()
        .chars()
        .take(48)
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
        .collect();
    let code = if sanitized.is_empty() {
        String::from("unknown_error")
    } else {
        sanitized
    };
    Err(format!("slack_api_{code}"))
}

fn operator_dispatch_body_is_unconfigured(body_bytes: &[u8]) -> bool {
    let Ok(parsed) = serde_json::from_slice::<Value>(body_bytes) else {
        return false;
    };
    let queued = parsed.get("queued").and_then(Value::as_u64).unwrap_or(1);
    let skipped = parsed
        .get("skipped_unconfigured")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    queued == 0 && skipped > 0
}

async fn deliver_operator_service_batch(
    target: &AdminAlertTarget,
    signals: &[AdminAlertSignal],
) -> Result<(), String> {
    let AdminAlertTarget::OperatorService {
        base_url,
        operator_token,
    } = target
    else {
        return Err(String::from("invalid_operator_target"));
    };
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    let client = Client::builder(TokioExecutor::new()).build::<_, Full<Bytes>>(https);
    let url = format!(
        "{}/internal/integrations/slack/alerts/dispatch",
        base_url.trim_end_matches('/')
    );
    let alerts_json: Vec<Value> = signals
        .iter()
        .map(|s| {
            json!({
                "dedup_key": s.dedup_key,
                "source": s.source,
                "severity": s.severity,
                "scope": s.scope,
                "title": s.title,
                "body": s.body,
                "recommended_action": s.recommended_action,
                "requires_hil_approval": s.requires_hil_approval
            })
        })
        .collect();
    let payload = json!({ "alerts": alerts_json }).to_string();
    let mut builder = Request::builder()
        .method(Method::POST)
        .uri(&url)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(tok) = operator_token {
        builder = builder.header("x-fdai-operator-token", tok.as_str());
    }
    let req = builder
        .body(Full::new(Bytes::from(payload)))
        .map_err(|_| String::from("alert_request_build_failed"))?;
    let resp = tokio::time::timeout(
        Duration::from_secs(ALERT_HTTP_TIMEOUT_SECS),
        client.request(req),
    )
    .await
    .map_err(|_| String::from("alert_delivery_timeout"))?
    .map_err(|_| String::from("alert_delivery_network_error"))?;
    let status = resp.status();
    let body_bytes = Limited::new(resp.into_body(), MAX_ALERT_RESPONSE_BYTES)
        .collect()
        .await
        .map(|c| c.to_bytes())
        .unwrap_or_default();
    if !status.is_success() {
        return Err(format!("alert_delivery_http_{}", status.as_u16()));
    }
    if operator_dispatch_body_is_unconfigured(&body_bytes) {
        return Err(String::from("operator_target_unconfigured"));
    }
    Ok(())
}

async fn deliver_single_signal(
    target: &AdminAlertTarget,
    s: &AdminAlertSignal,
) -> Result<(), String> {
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    let client = Client::builder(TokioExecutor::new()).build::<_, Full<Bytes>>(https);
    let sev = s.severity.trim().to_ascii_uppercase();
    let text = format!(
        "[FDAI {sev}] ({}) {} — {}\n{}\nRecommended action: {} | HIL approval required: {}",
        s.source,
        s.scope,
        s.title,
        s.body,
        if s.recommended_action.trim().is_empty() {
            "inspect_and_contain"
        } else {
            s.recommended_action.trim()
        },
        s.requires_hil_approval
    );
    match target {
        AdminAlertTarget::SlackBot {
            bot_token,
            channel_id,
        } => {
            let payload = json!({ "channel": channel_id, "text": text }).to_string();
            let req = Request::builder()
                .method(Method::POST)
                .uri("https://slack.com/api/chat.postMessage")
                .header(header::AUTHORIZATION, format!("Bearer {bot_token}"))
                .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
                .body(Full::new(Bytes::from(payload)))
                .map_err(|_| String::from("slack_request_build_failed"))?;
            let resp = tokio::time::timeout(
                Duration::from_secs(ALERT_HTTP_TIMEOUT_SECS),
                client.request(req),
            )
            .await
            .map_err(|_| String::from("slack_delivery_timeout"))?
            .map_err(|_| String::from("slack_delivery_network_error"))?;
            let status = resp.status();
            let body_bytes = Limited::new(resp.into_body(), MAX_ALERT_RESPONSE_BYTES)
                .collect()
                .await
                .map(|c| c.to_bytes())
                .unwrap_or_default();
            if !status.is_success() {
                return Err(format!("slack_delivery_http_{}", status.as_u16()));
            }
            validate_slack_api_response_body(&body_bytes)
        }
        AdminAlertTarget::Webhook { webhook_url } => {
            let payload = build_webhook_alert_payload(webhook_url, s, &text).to_string();
            let req = Request::builder()
                .method(Method::POST)
                .uri(webhook_url.as_str())
                .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
                .body(Full::new(Bytes::from(payload)))
                .map_err(|_| String::from("webhook_request_build_failed"))?;
            let resp = tokio::time::timeout(
                Duration::from_secs(ALERT_HTTP_TIMEOUT_SECS),
                client.request(req),
            )
            .await
            .map_err(|_| String::from("webhook_delivery_timeout"))?
            .map_err(|_| String::from("webhook_delivery_network_error"))?;
            let status = resp.status();
            let _ = Limited::new(resp.into_body(), MAX_ALERT_RESPONSE_BYTES)
                .collect()
                .await;
            if !status.is_success() {
                return Err(format!("webhook_delivery_http_{}", status.as_u16()));
            }
            Ok(())
        }
        AdminAlertTarget::OperatorService { .. } => Err(String::from("unexpected_operator_single")),
    }
}

#[must_use]
pub fn is_teams_webhook_url(webhook_url: &str) -> bool {
    let lower = webhook_url.trim().to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority.split(':').next().unwrap_or("").trim_end_matches('.');
    host.ends_with(".logic.azure.com")
        || host.ends_with(".powerplatform.com")
        || host.ends_with(".webhook.office.com")
}

#[must_use]
pub fn build_webhook_alert_payload(webhook_url: &str, s: &AdminAlertSignal, text: &str) -> Value {
    if is_teams_webhook_url(webhook_url) {
        let sev_up = s.severity.trim().to_ascii_uppercase();
        let rec_action = if s.recommended_action.trim().is_empty() {
            "inspect_and_contain"
        } else {
            s.recommended_action.trim()
        };
        let summary = format!("[FDAI {sev_up}] {} — {}", s.scope, s.title);
        return json!({
            "type": "message",
            "summary": summary,
            "title": s.title,
            "text": text,
            "severity": s.severity,
            "source": s.source,
            "scope": s.scope,
            "dedup_key": s.dedup_key,
            "requires_hil_approval": s.requires_hil_approval,
            "attachments": [
                {
                    "contentType": "application/vnd.microsoft.card.adaptive",
                    "contentUrl": null,
                    "content": {
                        "$schema": "http://adaptivecards.io/schemas/adaptive-card.json",
                        "type": "AdaptiveCard",
                        "version": "1.4",
                        "body": [
                            {
                                "type": "TextBlock",
                                "size": "Medium",
                                "weight": "Bolder",
                                "text": format!("[FDAI {sev_up}] {}", s.title),
                                "wrap": true
                            },
                            {
                                "type": "FactSet",
                                "facts": [
                                    { "title": "Source", "value": s.source },
                                    { "title": "Scope", "value": s.scope },
                                    { "title": "Severity", "value": sev_up },
                                    { "title": "Action", "value": rec_action },
                                    { "title": "HIL Approval", "value": if s.requires_hil_approval { "Required" } else { "Not required" } }
                                ]
                            },
                            {
                                "type": "TextBlock",
                                "text": s.body,
                                "wrap": true
                            }
                        ]
                    }
                }
            ]
        });
    }
    json!({
        "text": text,
        "severity": s.severity,
        "source": s.source,
        "scope": s.scope,
        "dedup_key": s.dedup_key,
        "requires_hil_approval": s.requires_hil_approval
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_http_runtime::axum::{http::HeaderMap, routing::post, Json, Router};
    use std::sync::Mutex;

    fn sample_signal(key: &str, severity: &str) -> AdminAlertSignal {
        AdminAlertSignal {
            dedup_key: String::from(key),
            source: String::from("subscription_shield"),
            severity: String::from(severity),
            scope: String::from("sub-001"),
            title: String::from("Critical exposure detected"),
            body: String::from("Public endpoint attached to privileged identity"),
            recommended_action: String::from("restrict_network_and_review_rbac"),
            requires_hil_approval: true,
        }
    }

    #[test]
    fn filters_low_severity_deduplicates_within_cooldown_and_reports_unconfigured_honestly() {
        let bridge = AdminAlertBridge::with_target(None);
        let sigs = vec![
            sample_signal("k1", "low"),
            sample_signal("k2", "medium"),
            sample_signal("k3", "critical"),
            sample_signal("k3", "critical"),
        ];
        let r1 = bridge.dispatch_at(&sigs, 1_700_000_000);
        assert_eq!(r1.queued, 0);
        assert_eq!(r1.skipped_low_severity, 2);
        assert_eq!(r1.deduplicated, 1);
        assert_eq!(r1.skipped_unconfigured, 1);

        // After cooldown window expires, same dedup_key is eligible again.
        let r2 = bridge.dispatch_at(&[sample_signal("k3", "high")], 1_700_000_301);
        assert_eq!(r2.deduplicated, 0);
        assert_eq!(r2.skipped_unconfigured, 1);

        let snap = bridge.status_snapshot();
        assert_eq!(snap["target_configured"], json!(false));
        assert_eq!(snap["skipped_unconfigured_total"], json!(2));
        assert_eq!(snap["secrets_exposed"], json!(false));
    }

    #[test]
    fn outbound_ssrf_guard_blocks_plaintext_non_loopback_and_allows_https_or_loopback() {
        assert!(is_allowed_outbound_endpoint("https://operator.internal.example"));
        assert!(is_allowed_outbound_endpoint("http://127.0.0.1:8010"));
        assert!(is_allowed_outbound_endpoint("http://localhost:8010"));
        assert!(is_allowed_outbound_endpoint("http://[::1]:8010"));
        assert!(!is_allowed_outbound_endpoint("http://169.254.169.254/latest"));
        assert!(!is_allowed_outbound_endpoint("http://operator.example.com"));
        assert!(!is_allowed_outbound_endpoint("http://127.0.0.1:80@evil.com/x"));
        assert!(!is_allowed_outbound_endpoint("http://localhost@evil.com/x"));
        assert!(!is_allowed_outbound_endpoint("http://127.0.0.1.evil.com:8010"));
        assert!(!is_allowed_outbound_endpoint("http://127.0.0.1:0"));
        assert!(!is_allowed_outbound_endpoint("https://user:pass@evil.com"));
        assert!(!is_allowed_outbound_endpoint("file:///etc/passwd"));
        assert!(!is_allowed_outbound_endpoint("https://bad host/path"));
    }

    type CapturedBatch = (Option<String>, Value);

    #[tokio::test]
    async fn live_loopback_operator_service_receives_critical_alert_batch_with_token() -> Result<(), String> {
        let received: Arc<Mutex<Vec<CapturedBatch>>> = Arc::new(Mutex::new(Vec::new()));
        let rec_clone = Arc::clone(&received);
        let app = Router::new().route(
            "/internal/integrations/slack/alerts/dispatch",
            post(move |headers: HeaderMap, Json(body): Json<Value>| {
                let store = Arc::clone(&rec_clone);
                async move {
                    let tok = headers
                        .get("x-fdai-operator-token")
                        .and_then(|v| v.to_str().ok())
                        .map(String::from);
                    if let Ok(mut guard) = store.lock() {
                        guard.push((tok, body));
                    }
                    Json(json!({ "ok": true, "queued": 1 }))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| e.to_string())?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        let server = tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(listener, app).await;
        });

        let bridge = AdminAlertBridge::with_target(Some(AdminAlertTarget::OperatorService {
            base_url: format!("http://{addr}"),
            operator_token: Some(String::from("test-internal-tok")),
        }));
        let out = bridge.dispatch_at(&[sample_signal("k-live", "critical")], 1_700_000_000);
        assert_eq!(out.queued, 1);

        for _ in 0..30 {
            if received.lock().is_ok_and(|g| !g.is_empty()) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        server.abort();

        let captured = received.lock().map_err(|e| e.to_string())?;
        assert_eq!(captured.len(), 1);
        assert_eq!(captured[0].0.as_deref(), Some("test-internal-tok"));
        assert_eq!(captured[0].1["alerts"][0]["dedup_key"], json!("k-live"));
        assert_eq!(captured[0].1["alerts"][0]["severity"], json!("critical"));
        Ok(())
    }

    #[test]
    fn teams_webhook_payload_emits_adaptive_card_while_generic_webhook_stays_compact() {
        let sig = sample_signal("teams-cve-1", "critical");
        let text = "[FDAI CRITICAL] test";
        let teams_url = "https://prod-01.koreacentral.logic.azure.com/workflows/abc/triggers/manual/paths/invoke";
        assert!(is_teams_webhook_url(teams_url));
        let teams_payload = build_webhook_alert_payload(teams_url, &sig, text);
        assert_eq!(teams_payload["type"], "message");
        assert_eq!(
            teams_payload["attachments"][0]["contentType"],
            "application/vnd.microsoft.card.adaptive"
        );
        assert_eq!(
            teams_payload["attachments"][0]["content"]["type"],
            "AdaptiveCard"
        );
        assert_eq!(teams_payload["text"], text);

        let slack_url = "https://hooks.slack.com/services/T00/B00/XYZ";
        assert!(!is_teams_webhook_url(slack_url));
        let slack_payload = build_webhook_alert_payload(slack_url, &sig, text);
        assert!(slack_payload.get("attachments").is_none());
        assert_eq!(slack_payload["text"], text);
    }

    #[test]
    fn webhook_endpoint_ssrf_guard_allows_public_https_and_blocks_private_metadata_targets() {
        assert!(is_allowed_webhook_endpoint(
            "https://hooks.slack.com/services/T00/B00/XXXX"
        ));
        assert!(is_allowed_webhook_endpoint(
            "https://alerts.example.com:8443/webhook"
        ));
        assert!(!is_allowed_webhook_endpoint(
            "http://hooks.slack.com/services/T00/B00/XXXX"
        ));
        assert!(!is_allowed_webhook_endpoint(
            "https://user:pass@hooks.slack.com/services/T00/B00/XXXX"
        ));
        assert!(!is_allowed_webhook_endpoint(
            "https://169.254.169.254/latest/meta-data/"
        ));
        assert!(!is_allowed_webhook_endpoint("https://127.0.0.1/hook"));
        assert!(!is_allowed_webhook_endpoint("https://10.0.0.5/hook"));
        assert!(!is_allowed_webhook_endpoint("https://172.16.0.1/hook"));
        assert!(!is_allowed_webhook_endpoint("https://192.168.1.10/hook"));
        assert!(!is_allowed_webhook_endpoint("https://100.64.0.1/hook"));
        assert!(!is_allowed_webhook_endpoint("https://[::1]/hook"));
        assert!(!is_allowed_webhook_endpoint("https://[fe80::1]/hook"));
        assert!(!is_allowed_webhook_endpoint("https://[fd00::1]/hook"));
        assert!(!is_allowed_webhook_endpoint(
            "https://[::ffff:169.254.169.254]/latest/meta-data/"
        ));
        assert!(!is_allowed_webhook_endpoint("https://localhost/hook"));
        assert!(!is_allowed_webhook_endpoint("https://operator.internal/hook"));
        assert!(!is_allowed_webhook_endpoint("https://hooks.slack.com:0/hook"));
        assert!(!is_allowed_webhook_endpoint("https://0177.0.0.1/hook"));
        assert!(!is_allowed_webhook_endpoint("https://127.1/hook"));
        assert!(!is_allowed_webhook_endpoint("https://0x7f.0.0.1/hook"));
        assert!(!is_allowed_webhook_endpoint("https://[fe80::1%25eth0]/hook"));

        let safe_wh = AdminAlertBridge::with_target(Some(AdminAlertTarget::Webhook {
            webhook_url: String::from("https://hooks.slack.com/services/T00/B00/SAFE"),
        }));
        assert_eq!(safe_wh.status_snapshot()["target_kind"], json!("webhook"));
        assert_eq!(safe_wh.status_snapshot()["secrets_exposed"], json!(false));

        assert!(!is_allowed_webhook_endpoint(
            "https://[64:ff9b::169.254.169.254]/latest/meta-data/"
        ));
        assert!(!is_allowed_webhook_endpoint(
            "https://[2002:a9fe:a9fe::1]/hook"
        ));

        let unsafe_wh = AdminAlertBridge::with_target(Some(AdminAlertTarget::Webhook {
            webhook_url: String::from("https://169.254.169.254/latest/meta-data/"),
        }));
        assert_eq!(unsafe_wh.status_snapshot()["target_kind"], json!("unconfigured"));
    }

    #[tokio::test]
    async fn critical_alerts_preempt_high_under_batch_cap_and_unconfigured_never_poisons_cooldown() -> Result<(), String> {
        let received: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let rec_clone = Arc::clone(&received);
        let app = Router::new().route(
            "/internal/integrations/slack/alerts/dispatch",
            post(move |Json(body): Json<Value>| {
                let store = Arc::clone(&rec_clone);
                async move {
                    if let Ok(mut guard) = store.lock() {
                        guard.push(body);
                    }
                    Json(json!({ "ok": true }))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| e.to_string())?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        let server = tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(listener, app).await;
        });

        // 1) Unconfigured bridge must not insert into global cooldowns.
        let unconf = AdminAlertBridge::with_target(None);
        let u1 = unconf.dispatch_at(&[sample_signal("k-unconf", "critical")], 1_700_000_000);
        assert_eq!(u1.skipped_unconfigured, 1);
        assert_eq!(unconf.status_snapshot()["tracked_cooldown_keys"], json!(0));

        // 2) 16 High alerts followed by 2 Critical alerts -> both Critical MUST survive the 16-item cap.
        let bridge = AdminAlertBridge::with_target(Some(AdminAlertTarget::OperatorService {
            base_url: format!("http://{addr}"),
            operator_token: None,
        }));
        let mut burst = Vec::new();
        for i in 0..16 {
            burst.push(sample_signal(&format!("high-{i}"), "high"));
        }
        burst.push(sample_signal("crit-1", "critical"));
        burst.push(sample_signal("crit-2", "critical"));
        let res = bridge.dispatch_at(&burst, 1_700_000_000);
        assert_eq!(res.queued, MAX_ADMIN_ALERTS_PER_CALL);
        assert_eq!(res.dropped_budget, 2);
        assert_eq!(bridge.status_snapshot()["dropped_budget_total"], json!(2));

        for _ in 0..30 {
            if received.lock().is_ok_and(|g| !g.is_empty()) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        server.abort();

        let captured = received.lock().map_err(|e| e.to_string())?;
        assert_eq!(captured.len(), 1);
        let alerts = captured[0]["alerts"]
            .as_array()
            .ok_or_else(|| String::from("expected alerts array"))?;
        assert_eq!(alerts.len(), MAX_ADMIN_ALERTS_PER_CALL);
        assert_eq!(alerts[0]["dedup_key"], json!("crit-1"));
        assert_eq!(alerts[1]["dedup_key"], json!("crit-2"));
        Ok(())
    }

    #[tokio::test]
    async fn failed_delivery_retries_once_and_rolls_back_cooldown_on_final_failure() -> Result<(), String> {
        assert!(is_retryable_delivery_error("alert_delivery_timeout"));
        assert!(is_retryable_delivery_error("alert_delivery_network_error"));
        assert!(is_retryable_delivery_error("alert_delivery_http_429"));
        assert!(is_retryable_delivery_error("alert_delivery_http_503"));
        assert!(!is_retryable_delivery_error("alert_delivery_http_400"));
        assert!(!is_retryable_delivery_error("alert_delivery_http_401"));
        assert!(!is_retryable_delivery_error("alert_delivery_http_403"));

        let attempts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let att_clone = Arc::clone(&attempts);
        let app = Router::new().route(
            "/internal/integrations/slack/alerts/dispatch",
            post(move || {
                let c = Arc::clone(&att_clone);
                async move {
                    c.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    fdai_http_runtime::axum::http::StatusCode::SERVICE_UNAVAILABLE
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| e.to_string())?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        let server = tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(listener, app).await;
        });

        let bridge = AdminAlertBridge::with_target(Some(AdminAlertTarget::OperatorService {
            base_url: format!("http://{addr}"),
            operator_token: None,
        }));
        let out = bridge.dispatch_at(&[sample_signal("k-fail", "critical")], 1_700_000_000);
        assert_eq!(out.queued, 1);

        // Wait for initial attempt + 250ms retry + cooldown rollback.
        for _ in 0..40 {
            if bridge.status_snapshot()["delivery_failures_total"].as_u64() == Some(1) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        server.abort();

        assert_eq!(attempts.load(std::sync::atomic::Ordering::SeqCst), 2);
        assert_eq!(bridge.status_snapshot()["delivery_failures_total"], json!(1));
        assert_eq!(bridge.status_snapshot()["tracked_cooldown_keys"], json!(0));
        Ok(())
    }

    #[test]
    fn slack_webhook_retry_prefixes_ok_false_ssrf_and_env_parity_hold() {
        assert!(is_retryable_delivery_error("slack_delivery_timeout"));
        assert!(is_retryable_delivery_error("slack_delivery_network_error"));
        assert!(is_retryable_delivery_error("slack_delivery_http_429"));
        assert!(is_retryable_delivery_error("slack_delivery_http_503"));
        assert!(is_retryable_delivery_error("slack_api_ratelimited"));
        assert!(is_retryable_delivery_error("webhook_delivery_timeout"));
        assert!(is_retryable_delivery_error("webhook_delivery_http_502"));
        assert!(!is_retryable_delivery_error("slack_delivery_http_400"));
        assert!(!is_retryable_delivery_error("webhook_delivery_http_403"));
        assert!(!is_retryable_delivery_error("slack_api_channel_not_found"));

        assert!(validate_slack_api_response_body(br#"{"ok":true,"ts":"123.45"}"#).is_ok());
        assert_eq!(
            validate_slack_api_response_body(br#"{"ok":false,"error":"channel_not_found"}"#),
            Err(String::from("slack_api_channel_not_found"))
        );
        assert_eq!(
            validate_slack_api_response_body(br#"{"ok":false,"error":"ratelimited"}"#),
            Err(String::from("slack_api_ratelimited"))
        );

        assert!(!is_allowed_outbound_endpoint("https://169.254.169.254/latest/meta-data/"));
        assert!(!is_allowed_outbound_endpoint("https://[::ffff:169.254.169.254]/"));
        assert!(!is_allowed_outbound_endpoint("https://metadata.google.internal/computeMetadata/v1/"));
        assert!(!is_allowed_outbound_endpoint("https://operator.example.com:0/"));

        let resolved = resolve_targets_from_lookup(|k| match k {
            "FDAI_OPERATOR_SERVICE_URL" => Some(String::from("http://127.0.0.1:8010")),
            "FDAI_SLACK_BOT_TOKEN" => Some(String::from("xoxb-test-token-12345")),
            "FDAI_SLACK_OPS_CHANNEL_ID" => Some(String::from("C0123456789")),
            "FDAI_TEAMS_OPS_ENDPOINT" => Some(String::from("https://outlook.webhook.office.com/webhookb2/test")),
            _ => None,
        });
        assert_eq!(resolved.len(), 3);
        assert!(matches!(resolved[0], AdminAlertTarget::OperatorService { .. }));
        assert!(matches!(resolved[1], AdminAlertTarget::SlackBot { .. }));
        assert!(matches!(resolved[2], AdminAlertTarget::Webhook { .. }));
    }

    #[tokio::test]
    async fn severity_escalation_bypasses_cooldown_and_operator_unconfigured_falls_back() -> Result<(), String> {
        let primary_hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let p_clone = Arc::clone(&primary_hits);
        let fallback_hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let f_clone = Arc::clone(&fallback_hits);

        let primary_app = Router::new().route(
            "/internal/integrations/slack/alerts/dispatch",
            post(move || {
                let c = Arc::clone(&p_clone);
                async move {
                    c.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    Json(json!({ "ok": true, "queued": 0, "skipped_unconfigured": 1 }))
                }
            }),
        );
        let fallback_app = Router::new().route(
            "/internal/integrations/slack/alerts/dispatch",
            post(move || {
                let c = Arc::clone(&f_clone);
                async move {
                    c.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    Json(json!({ "ok": true, "queued": 1, "skipped_unconfigured": 0 }))
                }
            }),
        );
        let l1 = tokio::net::TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
        let a1 = l1.local_addr().map_err(|e| e.to_string())?;
        let s1 = tokio::spawn(async move { let _ = fdai_http_runtime::axum::serve(l1, primary_app).await; });

        let l2 = tokio::net::TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
        let a2 = l2.local_addr().map_err(|e| e.to_string())?;
        let s2 = tokio::spawn(async move { let _ = fdai_http_runtime::axum::serve(l2, fallback_app).await; });

        let bridge = AdminAlertBridge::with_targets(vec![
            AdminAlertTarget::OperatorService {
                base_url: format!("http://{a1}"),
                operator_token: None,
            },
            AdminAlertTarget::OperatorService {
                base_url: format!("http://{a2}"),
                operator_token: None,
            },
        ]);

        // 1) High fires at t=0 -> primary reports unconfigured -> fallback delivers!
        let r1 = bridge.dispatch_at(&[sample_signal("k-esc", "high")], 1_700_000_000);
        assert_eq!(r1.queued, 1);

        // 2) Duplicate High at t=10s is suppressed by cooldown.
        let r2 = bridge.dispatch_at(&[sample_signal("k-esc", "high")], 1_700_000_010);
        assert_eq!(r2.deduplicated, 1);
        assert_eq!(r2.queued, 0);

        // 3) Escalation High -> Critical at t=15s MUST bypass cooldown immediately (0s)!
        let r3 = bridge.dispatch_at(&[sample_signal("k-esc", "critical")], 1_700_000_015);
        assert_eq!(r3.deduplicated, 0);
        assert_eq!(r3.queued, 1);

        for _ in 0..40 {
            if fallback_hits.load(std::sync::atomic::Ordering::SeqCst) >= 2 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        s1.abort();
        s2.abort();

        assert_eq!(primary_hits.load(std::sync::atomic::Ordering::SeqCst), 2);
        assert_eq!(fallback_hits.load(std::sync::atomic::Ordering::SeqCst), 2);
        Ok(())
    }
}
