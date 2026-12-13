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
use fdai_http_runtime::serde_json::{json, Value};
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
    cooldowns: BTreeMap<String, u64>,
    dispatched_total: u64,
    deduplicated_total: u64,
    skipped_unconfigured_total: u64,
    delivery_failures_total: u64,
    dropped_budget_total: u64,
}

#[derive(Clone, Debug)]
pub struct AdminAlertBridge {
    target_override: Option<Option<AdminAlertTarget>>,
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
            target_override: Some(target),
            ledger: Arc::new(RwLock::new(BridgeLedger::default())),
            inflight: Arc::new(Semaphore::new(MAX_CONCURRENT_ALERT_DELIVERIES)),
        }
    }

    #[must_use]
    pub fn resolve_target(&self) -> Option<AdminAlertTarget> {
        if let Some(ref ov) = self.target_override {
            return ov.clone().filter(target_is_safe);
        }
        resolve_target_from_env()
    }

    #[must_use]
    pub fn status_snapshot(&self) -> Value {
        let target = self.resolve_target();
        let target_kind = match &target {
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

        let target = self.resolve_target();
        let mut seen_in_batch = std::collections::BTreeSet::new();
        let mut eligible: Vec<AdminAlertSignal> = Vec::new();
        let mut eligible_keys: Vec<String> = Vec::new();

        for sig in prioritized {
            let key = format!("{}:{}", sig.source.trim(), sig.dedup_key.trim());
            if !seen_in_batch.insert(key.clone()) {
                out.deduplicated += 1;
                if let Ok(mut g) = self.ledger.write() {
                    g.deduplicated_total = g.deduplicated_total.saturating_add(1);
                }
                continue;
            }
            let in_cooldown = self.ledger.read().ok().is_some_and(|g| {
                g.cooldowns
                    .get(&key)
                    .is_some_and(|&last_ts| now_secs.saturating_sub(last_ts) < ADMIN_ALERT_COOLDOWN_SECS)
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
            eligible_keys.push(key);
        }

        if eligible.is_empty() {
            return out;
        }
        let Some(target) = target else {
            // Do NOT poison cooldowns when unconfigured so operators receive alerts
            // immediately once a delivery channel is configured.
            out.skipped_unconfigured = eligible.len();
            if let Ok(mut g) = self.ledger.write() {
                g.skipped_unconfigured_total = g
                    .skipped_unconfigured_total
                    .saturating_add(eligible.len() as u64);
            }
            return out;
        };

        if let Ok(mut g) = self.ledger.write() {
            for key in &eligible_keys {
                if g.cooldowns.len() >= MAX_ADMIN_ALERT_COOLDOWN_KEYS {
                    if let Some(oldest) = g
                        .cooldowns
                        .iter()
                        .min_by_key(|(_, ts)| *ts)
                        .map(|(k, _)| k.clone())
                    {
                        g.cooldowns.remove(&oldest);
                    }
                }
                g.cooldowns.insert(key.clone(), now_secs);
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
                if deliver_batch_with_retry(&target, &eligible).await.is_err() {
                    if let Ok(mut g) = ledger.write() {
                        g.delivery_failures_total = g.delivery_failures_total.saturating_add(1);
                        // Roll back cooldown entries from this failed attempt so the next
                        // observation cycle can retry delivery instead of blackholing for 5m.
                        for key in &eligible_keys {
                            if g.cooldowns.get(key).copied() == Some(now_secs) {
                                g.cooldowns.remove(key);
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
    if err == "alert_delivery_timeout" || err == "alert_delivery_network_error" {
        return true;
    }
    if let Some(code_str) = err.strip_prefix("alert_delivery_http_") {
        if let Ok(code) = code_str.parse::<u16>() {
            return code == 408 || code == 429 || (500..=599).contains(&code);
        }
    }
    false
}

async fn deliver_batch_with_retry(
    target: &AdminAlertTarget,
    signals: &[AdminAlertSignal],
) -> Result<(), String> {
    match deliver_batch(target, signals).await {
        Ok(()) => Ok(()),
        Err(first_err) if is_retryable_delivery_error(&first_err) => {
            tokio::time::sleep(Duration::from_millis(250)).await;
            deliver_batch(target, signals).await
        }
        Err(permanent_err) => Err(permanent_err),
    }
}

/// Validates outbound alert destination URL against plaintext non-loopback and userinfo (`@`) SSRF.
#[must_use]
pub fn is_allowed_outbound_endpoint(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    let valid_port = |p: &str| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) && p.parse::<u16>().is_ok_and(|n| n > 0);
    if let Some(rest) = lower.strip_prefix("https://") {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        return !authority.is_empty() && !authority.contains('@');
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

fn resolve_target_from_env() -> Option<AdminAlertTarget> {
    if let Ok(raw_url) = std::env::var("FDAI_OPERATOR_SERVICE_URL") {
        let clean = raw_url.trim().trim_end_matches('/').to_string();
        if is_allowed_outbound_endpoint(&clean) {
            let token = std::env::var("FDAI_OPERATOR_CONTROL_TOKEN")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            return Some(AdminAlertTarget::OperatorService {
                base_url: clean,
                operator_token: token,
            });
        }
    }
    let bot = std::env::var("FDAI_SLACK_BOT_TOKEN")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let ch = std::env::var("FDAI_SLACK_DEFAULT_CHANNEL_ID")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if let (Some(bot_token), Some(channel_id)) = (bot, ch) {
        return Some(AdminAlertTarget::SlackBot {
            bot_token,
            channel_id,
        });
    }
    for key in ["FDAI_SLACK_WEBHOOK_URL", "FDAI_ALERT_WEBHOOK_URL"] {
        if let Ok(raw_wh) = std::env::var(key) {
            let clean = raw_wh.trim().to_string();
            if is_allowed_webhook_endpoint(&clean) {
                return Some(AdminAlertTarget::Webhook { webhook_url: clean });
            }
        }
    }
    None
}

async fn deliver_batch(target: &AdminAlertTarget, signals: &[AdminAlertSignal]) -> Result<(), String> {
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    let client = Client::builder(TokioExecutor::new()).build::<_, Full<Bytes>>(https);
    match target {
        AdminAlertTarget::OperatorService {
            base_url,
            operator_token,
        } => {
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
            let _ = Limited::new(resp.into_body(), MAX_ALERT_RESPONSE_BYTES).collect().await;
            if status.is_success() {
                Ok(())
            } else {
                Err(format!("alert_delivery_http_{}", status.as_u16()))
            }
        }
        AdminAlertTarget::SlackBot {
            bot_token,
            channel_id,
        } => {
            for s in signals {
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
                let _ = Limited::new(resp.into_body(), MAX_ALERT_RESPONSE_BYTES).collect().await;
                if !status.is_success() {
                    return Err(format!("slack_delivery_http_{}", status.as_u16()));
                }
            }
            Ok(())
        }
        AdminAlertTarget::Webhook { webhook_url } => {
            for s in signals {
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
                let payload = json!({
                    "text": text,
                    "severity": s.severity,
                    "source": s.source,
                    "scope": s.scope,
                    "dedup_key": s.dedup_key,
                    "requires_hil_approval": s.requires_hil_approval
                })
                .to_string();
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
                let _ = Limited::new(resp.into_body(), MAX_ALERT_RESPONSE_BYTES).collect().await;
                if !status.is_success() {
                    return Err(format!("webhook_delivery_http_{}", status.as_u16()));
                }
            }
            Ok(())
        }
    }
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
}
