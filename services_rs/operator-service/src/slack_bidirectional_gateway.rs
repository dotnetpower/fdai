//! Pure-Rust Bidirectional Slack Gateway for `fdai-operator-service`.
//!
//! Supports all four FDAI notification & ChatOps trust tiers:
//! - A1 (Bidirectional HIL Approval): `POST /webhooks/slack/interactions` + Socket Mode `interactive`
//!   with mandatory HMAC-SHA256 signature verification (HTTP) and strict `FDAI_SLACK_PRINCIPAL_MAP_JSON`
//!   userId -> Entra/FDAI principal verification (unmapped actors are denied fail-closed).
//! - A3 (Bidirectional Chat): `POST /webhooks/slack/events` (`app_mention`, `message.im`),
//!   `POST /webhooks/slack/commands` (`/fdai`), and Socket Mode `events_api` / `slash_commands`
//!   replying in-thread via `https://slack.com/api/chat.postMessage`.
//! - A2/A4 (One-Way Alerts & OAuth Exchange): `POST /runtime/integrations/slack/oauth/exchange`,
//!   `POST /runtime/integrations/slack/send-test`, and `GET /runtime/integrations/slack/status`.
//!
//! Zero secrets are ever returned in API responses (`secrets_exposed: false`).
#![deny(clippy::all)]

use fdai_http_runtime::axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::hub_security::constant_time_eq_str;
use fdai_http_runtime::{AuthError, OperatorAuthenticator, OperatorRole};
use fdai_http_runtime::base64::{engine::general_purpose::STANDARD as B64_STD, Engine as _};
use fdai_http_runtime::http_body_util::{BodyExt, Full};
use fdai_http_runtime::hyper::{self, Method, Request};
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::client::legacy::Client;
use fdai_http_runtime::hyper_util::rt::{TokioExecutor, TokioIo};
use fdai_http_runtime::ring::{hmac, rand as ring_rand};
use fdai_http_runtime::serde_json::{self, json, Value};
use fdai_http_runtime::subtle::ConstantTimeEq;
use fdai_http_runtime::tokio::{
    self,
    io::{AsyncReadExt, AsyncWriteExt},
    time::{timeout, Duration},
};
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

const MAX_SLACK_BODY_BYTES: usize = 512 * 1024;
const SLACK_REPLAY_WINDOW_SECS: i64 = 300;
const MAX_SEEN_EVENT_IDS: usize = 256;
const MAX_AUDIT_DECISIONS: usize = 128;
const SECURITY_ALERT_COOLDOWN_SECS: i64 = 300;
const MAX_ALERT_COOLDOWN_KEYS: usize = 512;
const MAX_ALERTS_PER_SYNC_DISPATCH: usize = 8;
const SLACK_API_TIMEOUT: Duration = Duration::from_secs(10);
const LOCAL_CHAT_TIMEOUT: Duration = Duration::from_secs(90);

#[derive(Clone, Debug, Default)]
pub struct SlackRuntimeConfig {
    pub bot_token: Option<String>,
    pub signing_secret: Option<String>,
    pub app_token: Option<String>,
    pub oauth_client_secret: Option<String>,
    pub default_channel_id: Option<String>,
    pub console_chat_url: String,
    pub console_public_url: String,
    pub console_url_is_local: bool,
    pub principal_map: BTreeMap<String, String>,
}

fn parse_env_file_value(path: &Path, key: &str) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > 65_536 {
        return None;
    }
    let raw = std::fs::read_to_string(path).ok()?;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((k, v)) = trimmed.split_once('=') else {
            continue;
        };
        if k.trim() == key {
            let cleaned = v.trim().trim_matches(|c| c == '"' || c == '\'').trim();
            if !cleaned.is_empty() {
                return Some(cleaned.to_string());
            }
        }
    }
    None
}

fn resolve_workspace_root() -> PathBuf {
    if let Ok(explicit) = std::env::var("FDAI_WORKSPACE_ROOT") {
        let p = PathBuf::from(explicit.trim());
        if p.is_dir() {
            return p;
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        if cwd.join(".fdai").is_dir() {
            return cwd;
        }
        if let Some(parent) = cwd.parent() {
            if parent.join(".fdai").is_dir() {
                return parent.to_path_buf();
            }
        }
    }
    PathBuf::from(".")
}

fn parse_principal_map(raw: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let trimmed = raw.trim();
    let parsed = serde_json::from_str::<Value>(trimmed).or_else(|_| {
        let unescaped = trimmed
            .replace("\\{", "{")
            .replace("\\}", "}")
            .replace("\\\"", "\"")
            .replace("\\:", ":")
            .replace("\\,", ",");
        serde_json::from_str::<Value>(unescaped.trim())
    });
    if let Ok(Value::Object(obj)) = parsed {
        for (k, v) in obj {
            let kt = k.trim();
            if let Some(vs) = v.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                if !kt.is_empty() {
                    map.insert(kt.to_string(), vs.to_string());
                }
            }
        }
    }
    map
}

impl SlackRuntimeConfig {
    #[must_use]
    pub fn from_env_and_local_files() -> Self {
        let root = resolve_workspace_root();
        let fdai_dir = root.join(".fdai");
        let runtime_env = fdai_dir.join("local-runtime.env");
        let edge_env = fdai_dir.join("local-channel-edge.env");

        let lookup = |key: &str| -> Option<String> {
            if let Ok(v) = std::env::var(key) {
                let t = v.trim();
                if !t.is_empty() {
                    return Some(t.to_string());
                }
            }
            parse_env_file_value(&runtime_env, key)
                .or_else(|| parse_env_file_value(&edge_env, key))
        };

        let bot_token = lookup("FDAI_SLACK_BOT_TOKEN").filter(|v| v.starts_with("xoxb-"));
        let signing_secret = lookup("FDAI_SLACK_SIGNING_SECRET");
        let app_token = lookup("FDAI_SLACK_APP_TOKEN").filter(|v| v.starts_with("xapp-"));
        let oauth_client_secret = lookup("FDAI_SLACK_OAUTH_CLIENT_SECRET");
        let default_channel_id = lookup("FDAI_SLACK_APPROVAL_CHANNEL_ID")
            .or_else(|| lookup("FDAI_SLACK_OPS_CHANNEL_ID"))
            .or_else(|| lookup("FDAI_SLACK_DEFAULT_CHANNEL_ID"))
            .or_else(|| {
                std::fs::read_to_string(fdai_dir.join("slack-public-channel"))
                    .ok()
                    .map(|s| s.trim().to_string())
            })
            .or_else(|| {
                std::fs::read_to_string(fdai_dir.join("slack-test-channel"))
                    .ok()
                    .map(|s| s.trim().to_string())
            })
            .filter(|s| !s.is_empty());
        let principal_map = lookup("FDAI_SLACK_PRINCIPAL_MAP_JSON")
            .map_or_else(BTreeMap::new, |raw| parse_principal_map(&raw));
        let console_chat_url = std::env::var("FDAI_CONSOLE_CHAT_URL")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| String::from("http://127.0.0.1:5290/api/v4/chat/messages"));
        let public_url_raw = lookup("FDAI_CONSOLE_PUBLIC_URL");
        let (console_public_url, console_url_is_local) =
            crate::slack_channel_formatter::resolve_console_public_base_url(
                public_url_raw.as_deref(),
                &console_chat_url,
            );

        Self {
            bot_token,
            signing_secret,
            app_token,
            oauth_client_secret,
            default_channel_id,
            console_chat_url,
            console_public_url,
            console_url_is_local,
            principal_map,
        }
    }
}

#[derive(Default)]
struct GatewayLedger {
    seen_event_ids: VecDeque<String>,
    seen_msg_keys: VecDeque<String>,
    active_threads: VecDeque<String>,
    a1_decisions: VecDeque<Value>,
    recent_chat_turns: VecDeque<Value>,
    /// Maps `dedup_key` -> `(last_dispatched_unix_secs, severity_rank)` where `0 = critical`, `1 = high`.
    alert_cooldowns: BTreeMap<String, (i64, u8)>,
    security_alerts_dispatched: u64,
    security_alerts_skipped_unconfigured: u64,
    security_alerts_delivery_failures: u64,
}

const MAX_ACTIVE_THREADS: usize = 256;

#[derive(Clone)]
pub struct SlackBidirectionalState {
    pub config: Arc<SlackRuntimeConfig>,
    ledger: Arc<RwLock<GatewayLedger>>,
    socket_mode_connected: Arc<AtomicBool>,
    projection_sink:
        Option<Arc<crate::subscription_shield_projection::SubscriptionShieldProjectionState>>,
    reload_notify: Arc<tokio::sync::Notify>,
}

impl SlackBidirectionalState {
    #[must_use]
    pub fn from_env() -> Self {
        Self::new(SlackRuntimeConfig::from_env_and_local_files())
    }

    #[must_use]
    pub fn new(config: SlackRuntimeConfig) -> Self {
        Self {
            config: Arc::new(config),
            ledger: Arc::new(RwLock::new(GatewayLedger::default())),
            socket_mode_connected: Arc::new(AtomicBool::new(false)),
            projection_sink: None,
            reload_notify: Arc::new(tokio::sync::Notify::new()),
        }
    }

    #[must_use]
    pub fn with_projection_sink(
        mut self,
        sink: crate::subscription_shield_projection::SubscriptionShieldProjectionState,
    ) -> Self {
        self.projection_sink = Some(Arc::new(sink));
        self
    }

    fn mark_event_seen(&self, event_id: &str) -> bool {
        if event_id.is_empty() {
            return true;
        }
        let Ok(mut guard) = self.ledger.write() else {
            return true;
        };
        if guard.seen_event_ids.iter().any(|e| e == event_id) {
            return false;
        }
        if guard.seen_event_ids.len() >= MAX_SEEN_EVENT_IDS {
            guard.seen_event_ids.pop_front();
        }
        guard.seen_event_ids.push_back(event_id.to_string());
        true
    }

    /// Deduplicates `app_mention` and `message.channels` events emitted simultaneously for the same Slack message.
    fn mark_message_seen(&self, channel_id: &str, msg_ts: &str) -> bool {
        if channel_id.is_empty() || msg_ts.is_empty() {
            return true;
        }
        let key = format!("{channel_id}:{msg_ts}");
        let Ok(mut guard) = self.ledger.write() else {
            return true;
        };
        if guard.seen_msg_keys.iter().any(|k| k == &key) {
            return false;
        }
        if guard.seen_msg_keys.len() >= MAX_SEEN_EVENT_IDS {
            guard.seen_msg_keys.pop_front();
        }
        guard.seen_msg_keys.push_back(key);
        true
    }

    fn mark_thread_active(&self, channel_id: &str, thread_ts: &str) {
        if channel_id.is_empty() || thread_ts.is_empty() {
            return;
        }
        let key = format!("{channel_id}:{thread_ts}");
        if let Ok(mut guard) = self.ledger.write() {
            if guard.active_threads.iter().any(|k| k == &key) {
                return;
            }
            if guard.active_threads.len() >= MAX_ACTIVE_THREADS {
                guard.active_threads.pop_front();
            }
            guard.active_threads.push_back(key);
        }
    }

    fn is_thread_active(&self, channel_id: &str, thread_ts: &str) -> bool {
        if channel_id.is_empty() || thread_ts.is_empty() {
            return false;
        }
        let key = format!("{channel_id}:{thread_ts}");
        self.ledger
            .read()
            .is_ok_and(|g| g.active_threads.iter().any(|k| k == &key))
    }

    pub fn trigger_reload(&self) {
        self.reload_notify.notify_waiters();
    }

    fn record_a1_decision(&self, record: Value) {
        if let Ok(mut guard) = self.ledger.write() {
            if guard.a1_decisions.len() >= MAX_AUDIT_DECISIONS {
                guard.a1_decisions.pop_front();
            }
            guard.a1_decisions.push_back(record);
        }
    }

    fn record_chat_turn(&self, record: Value) {
        if let Ok(mut guard) = self.ledger.write() {
            if guard.recent_chat_turns.len() >= MAX_AUDIT_DECISIONS {
                guard.recent_chat_turns.pop_front();
            }
            guard.recent_chat_turns.push_back(record);
        }
    }

    /// Immediately dispatches actionable Critical/High subscription security alerts to the
    /// configured Slack operations channel with Critical-first priority, `High -> Critical`
    /// 0s escalation bypass, zero cooldown poisoning when unconfigured, and 1x transient retry
    /// with per-alert cooldown rollback on final failure. Never exposes secrets.
    pub fn dispatch_security_alerts(
        &self,
        subscription_id: &str,
        alerts: &[fdai_contracts::subscription_security::SecurityAlertNotification],
    ) -> (usize, usize) {
        use fdai_contracts::subscription_security::AttackPathSeverity;
        let now = now_unix_secs();
        let mut prioritized: Vec<&fdai_contracts::subscription_security::SecurityAlertNotification> =
            Vec::with_capacity(alerts.len());
        let mut suppressed = 0usize;
        for alert in alerts {
            if !alert.should_deliver_now
                || !matches!(
                    alert.severity,
                    AttackPathSeverity::Critical | AttackPathSeverity::High
                )
            {
                suppressed += 1;
                continue;
            }
            prioritized.push(alert);
        }
        prioritized.sort_by_key(|a| match a.severity {
            AttackPathSeverity::Critical => 0u8,
            AttackPathSeverity::High => 1u8,
            _ => 2u8,
        });

        let mut seen_in_batch = std::collections::BTreeSet::new();
        let mut eligible: Vec<(
            String,
            u8,
            fdai_contracts::subscription_security::SecurityAlertNotification,
        )> = Vec::new();
        for alert in prioritized {
            let dedup = format!("{subscription_id}:{}", alert.dedup_key);
            let rank = match alert.severity {
                AttackPathSeverity::Critical => 0u8,
                AttackPathSeverity::High => 1u8,
                _ => 2u8,
            };
            if !seen_in_batch.insert(dedup.clone()) {
                suppressed += 1;
                continue;
            }
            let within_cooldown = self.ledger.read().ok().is_some_and(|g| {
                g.alert_cooldowns
                    .get(&dedup)
                    .is_some_and(|&(last_ts, last_rank)| {
                        now.saturating_sub(last_ts) < SECURITY_ALERT_COOLDOWN_SECS
                            && rank >= last_rank
                    })
            });
            if within_cooldown {
                suppressed += 1;
                continue;
            }
            if eligible.len() >= MAX_ALERTS_PER_SYNC_DISPATCH {
                suppressed += 1;
                continue;
            }
            eligible.push((dedup, rank, alert.clone()));
        }
        if eligible.is_empty() {
            return (0, suppressed);
        }
        let (Some(bot_tok), Some(channel)) = (
            self.config.bot_token.clone(),
            self.config.default_channel_id.clone(),
        ) else {
            // Do NOT poison cooldowns when unconfigured so alerts fire immediately once configured.
            if let Ok(mut g) = self.ledger.write() {
                g.security_alerts_skipped_unconfigured = g
                    .security_alerts_skipped_unconfigured
                    .saturating_add(eligible.len() as u64);
            }
            return (0, suppressed + eligible.len());
        };
        let queued = eligible.len();
        if let Ok(mut g) = self.ledger.write() {
            for (dedup, rank, _) in &eligible {
                if g.alert_cooldowns.len() >= MAX_ALERT_COOLDOWN_KEYS
                    && !g.alert_cooldowns.contains_key(dedup)
                {
                    if let Some(oldest) = g
                        .alert_cooldowns
                        .iter()
                        .min_by_key(|(_, (ts, _))| *ts)
                        .map(|(k, _)| k.clone())
                    {
                        g.alert_cooldowns.remove(&oldest);
                    }
                }
                g.alert_cooldowns.insert(dedup.clone(), (now, *rank));
            }
            g.security_alerts_dispatched =
                g.security_alerts_dispatched.saturating_add(queued as u64);
        }
        let sub = subscription_id.to_string();
        let ledger = Arc::clone(&self.ledger);
        if tokio::runtime::Handle::try_current().is_ok() {
            tokio::spawn(async move {
                for (dedup, rank, alert) in eligible {
                    let sev = match alert.severity {
                        AttackPathSeverity::Critical => "CRITICAL",
                        AttackPathSeverity::High => "HIGH",
                        AttackPathSeverity::Medium => "MEDIUM",
                        AttackPathSeverity::Low => "LOW",
                    };
                    let summary = format!(
                        "[FDAI {sev}] {sub} — {}\n{}\nRecommended action: {} | HIL approval required: {}",
                        alert.title_en,
                        alert.body_en,
                        if alert.proposed_action_types.is_empty() {
                            String::from("inspect_and_contain")
                        } else {
                            alert.proposed_action_types.join(", ")
                        },
                        alert.requires_hil_approval
                    );
                    let body = json!({
                        "channel": channel,
                        "text": summary,
                    });
                    if post_slack_alert_with_retry(&bot_tok, &body).await.is_err() {
                        if let Ok(mut g) = ledger.write() {
                            g.security_alerts_delivery_failures =
                                g.security_alerts_delivery_failures.saturating_add(1);
                            if g.alert_cooldowns.get(&dedup).copied() == Some((now, rank)) {
                                g.alert_cooldowns.remove(&dedup);
                            }
                        }
                    }
                }
            });
        }
        (queued, suppressed)
    }
}

fn now_unix_secs() -> i64 {
    i64::try_from(fdai_contracts::digest::now_unix_secs()).unwrap_or(0)
}

/// Verifies Slack HTTP webhook signature (`X-Slack-Signature: v0=<hex>`) with constant-time
/// HMAC-SHA256 comparison and a strict 5-minute replay window.
#[must_use]
pub fn verify_slack_signature(
    signing_secret: &str,
    timestamp_hdr: &str,
    signature_hdr: &str,
    raw_body: &[u8],
    now_secs: i64,
) -> bool {
    let secret = signing_secret.trim();
    if secret.is_empty() {
        return false;
    }
    let Ok(ts) = timestamp_hdr.trim().parse::<i64>() else {
        return false;
    };
    if (now_secs - ts).abs() > SLACK_REPLAY_WINDOW_SECS {
        return false;
    }
    let Some(sig_hex) = signature_hdr.trim().strip_prefix("v0=") else {
        return false;
    };
    if sig_hex.len() != 64 || !sig_hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return false;
    }

    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    let mut ctx = hmac::Context::with_key(&key);
    ctx.update(b"v0:");
    ctx.update(timestamp_hdr.trim().as_bytes());
    ctx.update(b":");
    ctx.update(raw_body);
    let tag = ctx.sign();

    let mut expected_hex = String::with_capacity(64);
    for b in tag.as_ref() {
        use std::fmt::Write;
        let _ = write!(&mut expected_hex, "{b:02x}");
    }
    let provided_lower = sig_hex.to_ascii_lowercase();
    bool::from(expected_hex.as_bytes().ct_eq(provided_lower.as_bytes()))
}

fn verify_request_headers(
    state: &SlackBidirectionalState,
    headers: &HeaderMap,
    raw_body: &[u8],
) -> bool {
    let Some(secret) = state.config.signing_secret.as_deref() else {
        return false;
    };
    let ts = headers
        .get("x-slack-request-timestamp")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let sig = headers
        .get("x-slack-signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    verify_slack_signature(secret, ts, sig, raw_body, now_unix_secs())
}

fn percent_decode_form(input: &str) -> String {
    let mut out = Vec::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex_str = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                if let Ok(v) = u8::from_str_radix(hex_str, 16) {
                    out.push(v);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_form_urlencoded(raw: &[u8]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let s = String::from_utf8_lossy(raw);
    for pair in s.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            out.insert(percent_decode_form(k), percent_decode_form(v));
        }
    }
    out
}

fn percent_encode_form(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + input.len() / 3);
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            use std::fmt::Write;
            let _ = write!(&mut out, "%{b:02X}");
        }
    }
    out
}

fn mask_webhook_url_safe(raw: &str) -> String {
    let trimmed = raw.trim();
    let without_q = trimmed.split(['?', '#']).next().unwrap_or(trimmed);
    let Some((scheme, rest)) = without_q.split_once("://") else {
        return String::from("****");
    };
    let mut parts = rest.splitn(2, '/');
    let host = parts.next().unwrap_or("").rsplit('@').next().unwrap_or("");
    let path = parts.next().unwrap_or("");
    if host.is_empty() {
        return String::from("****");
    }
    let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    let Some(first) = segs.first() else {
        return format!("{scheme}://{host}/****");
    };
    let last = segs.last().copied().unwrap_or("");
    let tail: String = if last.len() >= 4 {
        last.chars()
            .rev()
            .take(4)
            .collect::<String>()
            .chars()
            .rev()
            .collect()
    } else {
        String::new()
    };
    format!("{scheme}://{host}/{first}/****{tail}")
}

fn strip_slack_mention(text: &str) -> String {
    let mut remaining = text.trim();
    while remaining.starts_with("<@") {
        if let Some(idx) = remaining.find('>') {
            remaining = remaining[idx + 1..].trim();
        } else {
            break;
        }
    }
    remaining.to_string()
}

fn is_retryable_slack_error(err: &str) -> bool {
    if matches!(
        err,
        "slack api request timed out"
            | "slack api network error"
            | "slack api body timeout"
            | "slack api body read error"
            | "slack_api_ratelimited"
            | "slack_api_fatal_error"
            | "slack_api_internal_error"
            | "slack_api_service_unavailable"
    ) {
        return true;
    }
    if let Some(code_str) = err.strip_prefix("slack_http_") {
        if let Ok(code) = code_str.parse::<u16>() {
            return code == 408 || code == 429 || (500..=599).contains(&code);
        }
    }
    false
}

fn validate_slack_post_response(val: &Value) -> Result<(), String> {
    if val.get("ok").and_then(Value::as_bool) == Some(true) {
        return Ok(());
    }
    let raw_err = val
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

async fn post_slack_alert_with_retry(token: &str, payload: &Value) -> Result<(), String> {
    let attempt = || async {
        let val = post_slack_json(token, "chat.postMessage", payload).await?;
        validate_slack_post_response(&val)
    };
    match attempt().await {
        Ok(()) => Ok(()),
        Err(first_err) if is_retryable_slack_error(&first_err) => {
            tokio::time::sleep(Duration::from_millis(250)).await;
            attempt().await
        }
        Err(perm) => Err(perm),
    }
}

async fn post_slack_json(token: &str, method: &str, payload: &Value) -> Result<Value, String> {
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_only()
        .enable_http1()
        .build();
    let client = Client::builder(TokioExecutor::new()).build::<_, Full<Bytes>>(https);
    let uri = format!("https://slack.com/api/{method}");
    let req = Request::builder()
        .method(Method::POST)
        .uri(&uri)
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json; charset=utf-8")
        .body(Full::new(Bytes::from(payload.to_string())))
        .map_err(|_| String::from("failed to build slack api request"))?;
    let resp = timeout(SLACK_API_TIMEOUT, client.request(req))
        .await
        .map_err(|_| String::from("slack api request timed out"))?
        .map_err(|_| String::from("slack api network error"))?;
    let status = resp.status();
    let collected = timeout(SLACK_API_TIMEOUT, resp.into_body().collect())
        .await
        .map_err(|_| String::from("slack api body timeout"))?
        .map_err(|_| String::from("slack api body read error"))?;
    if !status.is_success() {
        return Err(format!("slack_http_{}", status.as_u16()));
    }
    serde_json::from_slice::<Value>(&collected.to_bytes())
        .map_err(|_| String::from("slack api invalid json"))
}

async fn post_slack_oauth_v2_access(
    client_id: &str,
    client_secret: &str,
    code: &str,
    redirect_uri: &str,
) -> Result<Value, String> {
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_only()
        .enable_http1()
        .build();
    let client = Client::builder(TokioExecutor::new()).build::<_, Full<Bytes>>(https);
    let form = format!(
        "client_id={}&client_secret={}&code={}&redirect_uri={}",
        percent_encode_form(client_id),
        percent_encode_form(client_secret),
        percent_encode_form(code),
        percent_encode_form(redirect_uri),
    );
    let req = Request::builder()
        .method(Method::POST)
        .uri("https://slack.com/api/oauth.v2.access")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(Full::new(Bytes::from(form)))
        .map_err(|_| String::from("failed to build slack oauth request"))?;
    let resp = timeout(SLACK_API_TIMEOUT, client.request(req))
        .await
        .map_err(|_| String::from("slack oauth exchange timed out"))?
        .map_err(|_| String::from("slack oauth network error"))?;
    let collected = timeout(SLACK_API_TIMEOUT, resp.into_body().collect())
        .await
        .map_err(|_| String::from("slack oauth body timeout"))?
        .map_err(|_| String::from("slack oauth body read error"))?;
    serde_json::from_slice::<Value>(&collected.to_bytes())
        .map_err(|_| String::from("slack oauth invalid json"))
}

async fn query_fdai_console_chat(
    chat_url: &str,
    question: &str,
    channel_id: &str,
    session_id: &str,
) -> String {
    let trimmed_q = question.trim();
    if trimmed_q.is_empty() || trimmed_q.eq_ignore_ascii_case("help") || trimmed_q == "도움말" {
        return String::from(
            "FDAI 운영 어시스턴트(A3 채팅 · A1 승인)입니다.\n• `@봇이름 <질문>` 또는 DM으로 리소스·인시던트·비용·보안 상태를 질문하세요.\n• 봇이 응답한 스레드에서는 멘션 없이 이어서 질문할 수 있습니다.\n• 승인 요청 카드의 버튼은 매핑된 승인자(`FDAI_SLACK_PRINCIPAL_MAP_JSON`)만 처리할 수 있습니다.",
        );
    }

    let http = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    let client = Client::builder(TokioExecutor::new()).build::<_, Full<Bytes>>(http);
    let body = json!({
        "message": trimmed_q,
        "session_id": session_id,
        "source": "slack_a3_chat",
        "channel_id": channel_id,
        "locale": "ko"
    });
    if let Ok(req) = Request::builder()
        .method(Method::POST)
        .uri(chat_url)
        .header("content-type", "application/json")
        .body(Full::new(Bytes::from(body.to_string())))
    {
        if let Ok(Ok(resp)) = timeout(LOCAL_CHAT_TIMEOUT, client.request(req)).await {
            if resp.status().is_success() {
                if let Ok(Ok(collected)) =
                    timeout(LOCAL_CHAT_TIMEOUT, resp.into_body().collect()).await
                {
                    if let Ok(val) = serde_json::from_slice::<Value>(&collected.to_bytes()) {
                        for ptr in ["/answer", "/reply", "/message", "/data/answer", "/data/reply"]
                        {
                            if let Some(txt) = val.pointer(ptr).and_then(Value::as_str) {
                                let cleaned = txt.trim();
                                if !cleaned.is_empty() {
                                    return cleaned.chars().take(2800).collect();
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    format!(
        "[FDAI A3 응답] 질문을 수신했습니다: \"{}\"\n• 현재 로컬 콘솔 채팅 엔진이 대기 상태이거나 오프라인입니다. 운영 콘솔(http://127.0.0.1:5290) 또는 `operator-service` 상태를 확인해 주세요.\n• (신뢰 경계: A3 조회 전용 · 실행 권한 없음)",
        trimmed_q.chars().take(180).collect::<String>()
    )
}

async fn post_slack_reaction(bot_token: &str, method: &str, channel: &str, ts: &str, emoji: &str) {
    if channel.is_empty() || ts.is_empty() {
        return;
    }
    let _ = post_slack_json(
        bot_token,
        method,
        &json!({
            "channel": channel,
            "timestamp": ts,
            "name": emoji
        }),
    )
    .await;
}

pub(crate) async fn process_slack_event_payload(
    state: &SlackBidirectionalState,
    payload: &Value,
) -> Value {
    let event_type = payload.get("type").and_then(Value::as_str).unwrap_or("");
    if event_type == "url_verification" {
        let challenge = payload
            .get("challenge")
            .and_then(Value::as_str)
            .unwrap_or("");
        return json!({ "challenge": challenge });
    }
    if event_type != "event_callback" {
        return json!({ "ok": true, "ignored": true });
    }

    let event_id = payload
        .get("event_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !state.mark_event_seen(event_id) {
        return json!({ "ok": true, "duplicate": true });
    }

    let Some(ev) = payload.get("event") else {
        return json!({ "ok": true, "ignored": true });
    };
    if ev.get("bot_id").is_some()
        || ev.get("subtype").and_then(Value::as_str) == Some("bot_message")
    {
        return json!({ "ok": true, "ignored_bot_message": true });
    }

    let ev_kind = ev.get("type").and_then(Value::as_str).unwrap_or("");
    let channel_type = ev.get("channel_type").and_then(Value::as_str).unwrap_or("");
    let channel_id = ev.get("channel").and_then(Value::as_str).unwrap_or("");
    let msg_ts = ev.get("ts").and_then(Value::as_str).unwrap_or("");
    let explicit_thread_ts = ev.get("thread_ts").and_then(Value::as_str).unwrap_or("");
    let thread_ts = if !explicit_thread_ts.is_empty() {
        explicit_thread_ts
    } else {
        msg_ts
    };
    let is_active_thread_followup = ev_kind == "message"
        && matches!(channel_type, "channel" | "group" | "")
        && !explicit_thread_ts.is_empty()
        && ev.get("subtype").is_none()
        && state.is_thread_active(channel_id, explicit_thread_ts);
    let is_chat_trigger = ev_kind == "app_mention"
        || (ev_kind == "message" && channel_type == "im" && ev.get("subtype").is_none())
        || is_active_thread_followup;
    if !is_chat_trigger {
        return json!({ "ok": true, "ignored_event_kind": ev_kind });
    }
    if !state.mark_message_seen(channel_id, msg_ts) {
        return json!({ "ok": true, "duplicate_message": true });
    }

    let user_id = ev.get("user").and_then(Value::as_str).unwrap_or("");
    let raw_text = ev.get("text").and_then(Value::as_str).unwrap_or("");
    let question = strip_slack_mention(raw_text);
    if channel_id.is_empty() || question.is_empty() {
        return json!({ "ok": true, "ignored_empty": true });
    }
    if ev_kind == "app_mention" && !thread_ts.is_empty() {
        state.mark_thread_active(channel_id, thread_ts);
    }

    state.record_chat_turn(json!({
        "event_id": event_id,
        "event_kind": ev_kind,
        "channel_id": channel_id,
        "slack_user_id": user_id,
        "recorded_at_unix": now_unix_secs(),
        "boundary": "a3_chat_command"
    }));

    if let Some(bot_tok) = state.config.bot_token.clone() {
        let chat_url = state.config.console_chat_url.clone();
        let console_base = state.config.console_public_url.clone();
        let console_is_local = state.config.console_url_is_local;
        let ch = channel_id.to_string();
        let tts = thread_ts.to_string();
        let user_msg_ts = msg_ts.to_string();
        let sess_id = if tts.is_empty() {
            format!("slack-{ch}")
        } else {
            format!("slack-{ch}-{tts}")
        };
        tokio::spawn(async move {
            // 1. Immediate acknowledgement (<200ms): add 👀 reaction (if reactions:write granted)
            //    AND post a lightweight progress reply that will be replaced via chat.update.
            let mut ack_body = json!({
                "channel": ch,
                "text": "👀 질문을 확인했습니다. 운영 데이터를 조회하고 답변을 준비 중입니다..."
            });
            if !tts.is_empty() {
                if let Some(obj) = ack_body.as_object_mut() {
                    obj.insert(String::from("thread_ts"), json!(tts));
                }
            }
            let (_, ack_res) = tokio::join!(
                post_slack_reaction(&bot_tok, "reactions.add", &ch, &user_msg_ts, "eyes"),
                post_slack_json(&bot_tok, "chat.postMessage", &ack_body),
            );
            let placeholder_ts = ack_res
                .ok()
                .filter(|v| v.get("ok").and_then(Value::as_bool) == Some(true))
                .and_then(|v| v.get("ts").and_then(Value::as_str).map(ToString::to_string));

            // 2. Query FDAI Console chat engine (90s timeout for ontology + LLM synthesis).
            let raw_reply = query_fdai_console_chat(&chat_url, &question, &ch, &sess_id).await;
            let reply = crate::slack_channel_formatter::format_slack_reply(
                &raw_reply,
                &console_base,
                console_is_local,
            );
            let blocks = crate::slack_channel_formatter::build_slack_route_action_blocks(
                &reply,
                &raw_reply,
                &console_base,
                console_is_local,
            );

            // 3. Replace placeholder cleanly via chat.update (fallback to chat.postMessage).
            let mut updated = false;
            if let Some(ref p_ts) = placeholder_ts {
                if let Ok(upd) = post_slack_json(
                    &bot_tok,
                    "chat.update",
                    &json!({
                        "channel": ch,
                        "ts": p_ts,
                        "text": reply,
                        "blocks": blocks
                    }),
                )
                .await
                {
                    if upd.get("ok").and_then(Value::as_bool) == Some(true) {
                        updated = true;
                    }
                }
            }
            if !updated {
                let mut post_body = json!({
                    "channel": ch,
                    "text": reply,
                    "blocks": blocks
                });
                if !tts.is_empty() {
                    if let Some(obj) = post_body.as_object_mut() {
                        obj.insert(String::from("thread_ts"), json!(tts));
                    }
                }
                let _ = post_slack_json(&bot_tok, "chat.postMessage", &post_body).await;
            }

            // 4. Swap 👀 -> ✅ on the user's original message (best-effort).
            let _ = tokio::join!(
                post_slack_reaction(&bot_tok, "reactions.remove", &ch, &user_msg_ts, "eyes"),
                post_slack_reaction(&bot_tok, "reactions.add", &ch, &user_msg_ts, "white_check_mark"),
            );
        });
    }

    json!({ "ok": true, "accepted": true, "boundary": "a3_chat_command" })
}

pub(crate) async fn process_slack_interaction_payload(
    state: &SlackBidirectionalState,
    payload: &Value,
) -> (StatusCode, Value) {
    let slack_user_id = payload
        .pointer("/user/id")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    let channel_id = payload
        .pointer("/channel/id")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    let thread_ts = payload
        .pointer("/message/ts")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    let action_id = payload
        .pointer("/actions/0/action_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    let approval_id = payload
        .pointer("/actions/0/value")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");

    if slack_user_id.is_empty() || approval_id.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            json!({
                "ok": false,
                "error": "missing_interaction_fields",
                "message": "Slack interaction payload requires user.id and actions[0].value (approval_id)."
            }),
        );
    }

    let (decision, is_alert_lifecycle) = match action_id {
        "fdai_approve" | "approve" => ("approved", false),
        "fdai_reject" | "reject" => ("rejected", false),
        "fdai_alert_ack" | "alert_ack" => ("acknowledged", true),
        "fdai_alert_snooze" | "alert_snooze" => ("snoozed", true),
        _ => ("unsupported_action", false),
    };
    if decision == "unsupported_action" {
        return (
            StatusCode::BAD_REQUEST,
            json!({
                "ok": false,
                "error": "unsupported_action_id",
                "message": "Supported Slack actions are fdai_approve, fdai_reject, fdai_alert_ack, and fdai_alert_snooze."
            }),
        );
    }

    // Fail-closed A1 invariant: Slack user MUST be explicitly mapped in FDAI_SLACK_PRINCIPAL_MAP_JSON.
    let Some(mapped_principal) = state.config.principal_map.get(slack_user_id).cloned() else {
        let denied = json!({
            "approval_id": approval_id,
            "slack_user_id": slack_user_id,
            "decision": "denied_unmapped_principal",
            "boundary": "a1_hil_approval",
            "recorded_at_unix": now_unix_secs()
        });
        state.record_a1_decision(denied.clone());
        if let (Some(bot_tok), false) = (state.config.bot_token.clone(), channel_id.is_empty()) {
            let ch = channel_id.to_string();
            let tts = thread_ts.to_string();
            let aid = approval_id.to_string();
            tokio::spawn(async move {
                let mut msg = json!({
                    "channel": ch,
                    "text": format!("[FDAI A1 승인 차단] 승인 ID `{aid}`: 응답한 Slack 사용자가 승인자 신원 매핑(`FDAI_SLACK_PRINCIPAL_MAP_JSON`)에 등록되어 있지 않아 승인 대기 상태를 유지합니다.")
                });
                if !tts.is_empty() {
                    if let Some(obj) = msg.as_object_mut() {
                        obj.insert(String::from("thread_ts"), json!(tts));
                    }
                }
                let _ = post_slack_json(&bot_tok, "chat.postMessage", &msg).await;
            });
        }
        return (
            StatusCode::FORBIDDEN,
            json!({
                "ok": false,
                "error": "unmapped_slack_principal",
                "decision": "denied_unmapped_principal",
                "approval_id": approval_id,
                "secrets_exposed": false
            }),
        );
    };

    if is_alert_lifecycle {
        let (scope, dedup_key) = approval_id
            .split_once("::")
            .unwrap_or(("global", approval_id));
        let act = if decision == "snoozed" { "snooze" } else { "ack" };
        if let Some(ref sink) = state.projection_sink {
            if let Err((err_status, err_body)) = sink.apply_alert_disposition(
                scope,
                dedup_key,
                act,
                &mapped_principal,
                "slack_interactive_action",
                Some(3_600),
                now_unix_secs().try_into().unwrap(),
            ) {
                return (err_status, err_body);
            }
        }
        return (
            StatusCode::OK,
            json!({
                "ok": true,
                "decision": decision,
                "subscription_id": scope,
                "dedup_key": dedup_key,
                "fdai_principal": mapped_principal,
                "boundary": "a2_alert_lifecycle",
                "execution_authority": false,
                "secrets_exposed": false
            }),
        );
    }

    let record = json!({
        "approval_id": approval_id,
        "slack_user_id": slack_user_id,
        "fdai_principal": mapped_principal,
        "decision": decision,
        "boundary": "a1_hil_approval",
        "execution_authority": false,
        "recorded_at_unix": now_unix_secs()
    });
    state.record_a1_decision(record.clone());

    if let (Some(bot_tok), false) = (state.config.bot_token.clone(), channel_id.is_empty()) {
        let ch = channel_id.to_string();
        let tts = thread_ts.to_string();
        let aid = approval_id.to_string();
        let dec_ko = if decision == "approved" {
            "승인 기록됨"
        } else {
            "반려 기록됨"
        };
        tokio::spawn(async move {
            let mut msg = json!({
                "channel": ch,
                "text": format!("[FDAI A1 {dec_ko}] 승인 ID `{aid}` · 매핑 신원 확인 완료 (서명 검증 통과 · 실행기 분리 유지)")
            });
            if !tts.is_empty() {
                if let Some(obj) = msg.as_object_mut() {
                    obj.insert(String::from("thread_ts"), json!(tts));
                }
            }
            let _ = post_slack_json(&bot_tok, "chat.postMessage", &msg).await;
        });
    }

    (
        StatusCode::OK,
        json!({
            "ok": true,
            "decision": decision,
            "approval_id": approval_id,
            "boundary": "a1_hil_approval",
            "secrets_exposed": false
        }),
    )
}

async fn handle_slack_events(
    State(state): State<SlackBidirectionalState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !verify_request_headers(&state, &headers, &body) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({
                "ok": false,
                "error": "invalid_slack_signature",
                "message": "Missing or invalid X-Slack-Signature / timestamp replay guard."
            })),
        )
            .into_response();
    }
    let Ok(payload) = serde_json::from_slice::<Value>(&body) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "invalid_json_payload" })),
        )
            .into_response();
    };
    let res = process_slack_event_payload(&state, &payload).await;
    (StatusCode::OK, Json(res)).into_response()
}

async fn handle_slack_interactions(
    State(state): State<SlackBidirectionalState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !verify_request_headers(&state, &headers, &body) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({
                "ok": false,
                "error": "invalid_slack_signature"
            })),
        )
            .into_response();
    }
    let form = parse_form_urlencoded(&body);
    let payload_val = if let Some(raw_payload) = form.get("payload") {
        serde_json::from_str::<Value>(raw_payload).ok()
    } else {
        serde_json::from_slice::<Value>(&body).ok()
    };
    let Some(payload) = payload_val else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "invalid_interaction_payload" })),
        )
            .into_response();
    };
    let (status, res) = process_slack_interaction_payload(&state, &payload).await;
    (status, Json(res)).into_response()
}

async fn handle_slack_commands(
    State(state): State<SlackBidirectionalState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !verify_request_headers(&state, &headers, &body) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "ok": false, "error": "invalid_slack_signature" })),
        )
            .into_response();
    }
    let form = parse_form_urlencoded(&body);
    let text = form.get("text").map(String::as_str).unwrap_or("").trim();
    let channel_id = form
        .get("channel_id")
        .map(String::as_str)
        .unwrap_or("")
        .trim();
    let sess_id = format!("slack-cmd-{channel_id}");
    let raw_reply =
        query_fdai_console_chat(&state.config.console_chat_url, text, channel_id, &sess_id).await;
    let reply = crate::slack_channel_formatter::format_slack_reply(
        &raw_reply,
        &state.config.console_public_url,
        state.config.console_url_is_local,
    );
    (
        StatusCode::OK,
        Json(json!({
            "response_type": "ephemeral",
            "text": reply
        })),
    )
        .into_response()
}

async fn require_slack_admin_operator(
    headers: &HeaderMap,
    required_roles: &[OperatorRole],
) -> Result<(), Response> {
    if let Ok(expected) = std::env::var("FDAI_OPERATOR_CONTROL_TOKEN") {
        let trimmed = expected.trim();
        if !trimmed.is_empty() {
            if let Some(provided) = headers
                .get("x-fdai-operator-token")
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
            {
                if constant_time_eq_str(provided, trimmed) {
                    return Ok(());
                }
                return Err(fdai_http_runtime::json_no_store(
                    StatusCode::FORBIDDEN,
                    json!({
                        "ok": false,
                        "error": "invalid_operator_control_token",
                        "secrets_exposed": false
                    }),
                ));
            }
        }
    }
    let auth = OperatorAuthenticator::from_env().map_err(|err| {
        fdai_http_runtime::json_no_store(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({
                "ok": false,
                "error": err,
                "secrets_exposed": false
            }),
        )
    })?;
    let auth_header = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    auth.require_any(auth_header, required_roles)
        .await
        .map(|_| ())
        .map_err(|err| {
            let status = match err {
                AuthError::Unauthenticated(_) => StatusCode::UNAUTHORIZED,
                AuthError::Forbidden(_) => StatusCode::FORBIDDEN,
            };
            fdai_http_runtime::json_no_store(
                status,
                json!({
                    "ok": false,
                    "error": err.message(),
                    "secrets_exposed": false
                }),
            )
        })
}

async fn handle_slack_oauth_exchange(
    State(state): State<SlackBidirectionalState>,
    headers: HeaderMap,
    Json(req): Json<Value>,
) -> Response {
    const OAUTH_ROLES: &[OperatorRole] = &[OperatorRole::Approver, OperatorRole::Owner];
    if let Err(resp) = require_slack_admin_operator(&headers, OAUTH_ROLES).await {
        return resp;
    }
    let Some(secret) = state.config.oauth_client_secret.as_deref() else {
        return fdai_http_runtime::json_no_store(
            StatusCode::CONFLICT,
            json!({
                "ok": false,
                "error": "missing_slack_oauth_client_secret",
                "secrets_exposed": false
            }),
        );
    };
    let code = req.get("code").and_then(Value::as_str).map(str::trim).unwrap_or("");
    let client_id = req.get("client_id").and_then(Value::as_str).map(str::trim).unwrap_or("");
    let redirect_uri = req
        .get("redirect_uri")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if code.is_empty() || client_id.is_empty() || redirect_uri.is_empty() {
        return fdai_http_runtime::json_no_store(
            StatusCode::BAD_REQUEST,
            json!({
                "ok": false,
                "error": "missing_oauth_exchange_fields",
                "secrets_exposed": false
            }),
        );
    }
    match post_slack_oauth_v2_access(client_id, secret, code, redirect_uri).await {
        Ok(val) if val.get("ok").and_then(Value::as_bool) == Some(true) => {
            let team_name = val
                .pointer("/team/name")
                .and_then(Value::as_str)
                .unwrap_or("Slack Workspace");
            let channel = val
                .pointer("/incoming_webhook/channel")
                .and_then(Value::as_str)
                .unwrap_or("#alerts");
            let channel_id = val
                .pointer("/incoming_webhook/channel_id")
                .and_then(Value::as_str)
                .unwrap_or("");
            let raw_url = val
                .pointer("/incoming_webhook/url")
                .and_then(Value::as_str)
                .unwrap_or("");
            let url_masked = if raw_url.is_empty() {
                String::from("https://hooks.slack.com/services/****")
            } else {
                mask_webhook_url_safe(raw_url)
            };
            fdai_http_runtime::json_no_store(
                StatusCode::OK,
                json!({
                    "ok": true,
                    "team_name": team_name,
                    "channel": channel,
                    "channel_id": channel_id,
                    "url_masked": url_masked,
                    "secrets_exposed": false
                }),
            )
        }
        Ok(val) => {
            let err = val
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("oauth_exchange_rejected");
            fdai_http_runtime::json_no_store(
                StatusCode::BAD_GATEWAY,
                json!({
                    "ok": false,
                    "error": err,
                    "secrets_exposed": false
                }),
            )
        }
        Err(msg) => fdai_http_runtime::json_no_store(
            StatusCode::BAD_GATEWAY,
            json!({
                "ok": false,
                "error": "slack_oauth_exchange_failed",
                "message": msg,
                "secrets_exposed": false
            }),
        ),
    }
}

async fn handle_slack_send_test(
    State(state): State<SlackBidirectionalState>,
    headers: HeaderMap,
    payload: Option<Json<Value>>,
) -> Response {
    const SEND_ROLES: &[OperatorRole] = &[
        OperatorRole::Contributor,
        OperatorRole::Approver,
        OperatorRole::Owner,
    ];
    if let Err(resp) = require_slack_admin_operator(&headers, SEND_ROLES).await {
        return resp;
    }
    let Some(bot_tok) = state.config.bot_token.as_deref() else {
        return fdai_http_runtime::json_no_store(
            StatusCode::CONFLICT,
            json!({
                "ok": false,
                "error": "missing_slack_bot_token",
                "secrets_exposed": false
            }),
        );
    };
    let req = payload.map(|Json(v)| v).unwrap_or(Value::Null);
    let Some(ch) = req
        .get("channel_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(state.config.default_channel_id.as_deref())
    else {
        return fdai_http_runtime::json_no_store(
            StatusCode::BAD_REQUEST,
            json!({
                "ok": false,
                "error": "missing_channel_id",
                "secrets_exposed": false
            }),
        );
    };

    let is_a1_preview = req.get("mode").and_then(Value::as_str) == Some("a1_approval_preview");
    let body = if is_a1_preview {
        let synthetic_id = format!("test-approval-{}", now_unix_secs());
        json!({
            "channel": ch,
            "text": "[FDAI A1 양방향 승인 테스트 카드] 매핑된 승인자만 승인/반려 응답 가능",
            "blocks": [
                {
                    "type": "header",
                    "text": { "type": "plain_text", "text": "FDAI A1 양방향 승인 테스트" }
                },
                {
                    "type": "section",
                    "text": { "type": "mrkdwn", "text": format!("*승인 ID:* `{synthetic_id}`\n*경계:* 서명 검증 + 신원 매핑 필수 (실제 인프라 변경 없음)") }
                },
                {
                    "type": "actions",
                    "elements": [
                        {
                            "type": "button",
                            "text": { "type": "plain_text", "text": "승인 테스트" },
                            "style": "primary",
                            "action_id": "fdai_approve",
                            "value": synthetic_id
                        },
                        {
                            "type": "button",
                            "text": { "type": "plain_text", "text": "반려 테스트" },
                            "style": "danger",
                            "action_id": "fdai_reject",
                            "value": synthetic_id
                        }
                    ]
                }
            ]
        })
    } else {
        json!({
            "channel": ch,
            "text": "[FDAI A2 단방향 테스트 알림] Slack 봇 연결 및 발신 경계가 정상 동작 중입니다 (승인 권한 없음)."
        })
    };

    match post_slack_json(bot_tok, "chat.postMessage", &body).await {
        Ok(val) if val.get("ok").and_then(Value::as_bool) == Some(true) => fdai_http_runtime::json_no_store(
            StatusCode::OK,
            json!({
                "ok": true,
                "channel": val.get("channel").cloned().unwrap_or_else(|| json!(ch)),
                "ts": val.get("ts").cloned().unwrap_or(Value::Null),
                "mode": if is_a1_preview { "a1_approval_preview" } else { "a2_notification" },
                "secrets_exposed": false
            }),
        ),
        Ok(val) => fdai_http_runtime::json_no_store(
            StatusCode::BAD_GATEWAY,
            json!({
                "ok": false,
                "error": val.get("error").cloned().unwrap_or_else(|| json!("slack_post_failed")),
                "secrets_exposed": false
            }),
        ),
        Err(msg) => fdai_http_runtime::json_no_store(
            StatusCode::BAD_GATEWAY,
            json!({
                "ok": false,
                "error": "slack_post_network_error",
                "message": msg,
                "secrets_exposed": false
            }),
        ),
    }
}

async fn handle_internal_alert_dispatch(
    State(state): State<SlackBidirectionalState>,
    headers: HeaderMap,
    Json(req): Json<Value>,
) -> Response {
    const DISPATCH_ROLES: &[OperatorRole] = &[
        OperatorRole::Contributor,
        OperatorRole::Approver,
        OperatorRole::Owner,
    ];
    if let Err(resp) = require_slack_admin_operator(&headers, DISPATCH_ROLES).await {
        return resp;
    }
    let Some(items) = req.get("alerts").and_then(Value::as_array) else {
        return fdai_http_runtime::json_no_store(
            StatusCode::BAD_REQUEST,
            json!({
                "ok": false,
                "error": "missing_alerts_array",
                "secrets_exposed": false
            }),
        );
    };
    let now = now_unix_secs();
    let mut suppressed = 0usize;
    let mut prioritized: Vec<(u8, String, String, String)> = Vec::new();
    let mut inbox_records: Vec<(
        String,
        fdai_contracts::subscription_security::SecurityAlertNotification,
    )> = Vec::new();
    let mut resolved_records: Vec<(String, String)> = Vec::new();
    for item in items.iter().take(MAX_ALERTS_PER_SYNC_DISPATCH * 4) {
        let sev = item
            .get("severity")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_ascii_lowercase();
        let (rank, maybe_contract_sev) = match sev.as_str() {
            "critical" => (0u8, Some(fdai_contracts::subscription_security::AttackPathSeverity::Critical)),
            "high" => (1u8, Some(fdai_contracts::subscription_security::AttackPathSeverity::High)),
            "resolved" => (2u8, None),
            _ => { suppressed += 1; continue; }
        };
        let dedup_raw = item
            .get("dedup_key")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if dedup_raw.is_empty() {
            suppressed += 1;
            continue;
        }
        let source = item
            .get("source")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("core-control-plane");
        let dedup = format!("internal:{source}:{dedup_raw}");
        let scope = item.get("scope").and_then(Value::as_str).unwrap_or("global");
        let title = item
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("Critical operational alert");
        let body = item.get("body").and_then(Value::as_str).unwrap_or("");
        let action = item
            .get("recommended_action")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("inspect_and_contain");
        let hil = item
            .get("requires_hil_approval")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let sev_up = sev.to_ascii_uppercase();
        let text = format!(
            "[FDAI {sev_up}] ({source}) {scope} — {title}\n{body}\nRecommended action: {action} | HIL approval required: {hil}"
        );
        if let Some(contract_sev) = maybe_contract_sev {
            inbox_records.push(
                crate::subscription_shield_projection::SubscriptionShieldProjectionState::build_internal_inbox_alert(
                    source, scope, dedup_raw, contract_sev, title, body, action, hil,
                ),
            );
        } else {
            resolved_records.push((scope.to_string(), dedup_raw.to_string()));
        }
        prioritized.push((rank, dedup, sev_up, text));
    }
    if let Some(ref sink) = state.projection_sink {
        if !inbox_records.is_empty() {
            sink.record_internal_alerts(inbox_records);
        }
        for (scope, resolved_key) in resolved_records {
            let _ = sink.auto_resolve_internal_alert(&scope, &resolved_key);
        }
    }
    // Always prioritize Critical ahead of High before applying dispatch batch caps.
    prioritized.sort_by_key(|(rank, _, _, _)| *rank);

    let mut seen_in_batch = std::collections::BTreeSet::new();
    let mut eligible: Vec<(String, u8, String)> = Vec::new();
    for (rank, dedup, _sev_up, text) in prioritized {
        if !seen_in_batch.insert(dedup.clone()) {
            suppressed += 1;
            continue;
        }
        let within_cooldown = state.ledger.read().ok().is_some_and(|g| {
            g.alert_cooldowns
                .get(&dedup)
                .is_some_and(|&(last_ts, last_rank)| {
                    now.saturating_sub(last_ts) < SECURITY_ALERT_COOLDOWN_SECS && rank >= last_rank
                })
        });
        if within_cooldown {
            suppressed += 1;
            continue;
        }
        if eligible.len() >= MAX_ALERTS_PER_SYNC_DISPATCH {
            suppressed += 1;
            continue;
        }
        eligible.push((dedup, rank, text));
    }
    if eligible.is_empty() {
        return fdai_http_runtime::json_no_store(
            StatusCode::OK,
            json!({
                "ok": true,
                "queued": 0,
                "suppressed": suppressed,
                "skipped_unconfigured": 0,
                "secrets_exposed": false
            }),
        );
    }
    let (Some(bot_tok), Some(channel)) = (
        state.config.bot_token.clone(),
        state.config.default_channel_id.clone(),
    ) else {
        // Never poison cooldowns when Slack is unconfigured.
        let skipped = eligible.len();
        if let Ok(mut g) = state.ledger.write() {
            g.security_alerts_skipped_unconfigured = g
                .security_alerts_skipped_unconfigured
                .saturating_add(skipped as u64);
        }
        return fdai_http_runtime::json_no_store(
            StatusCode::OK,
            json!({
                "ok": true,
                "queued": 0,
                "suppressed": suppressed,
                "skipped_unconfigured": skipped,
                "secrets_exposed": false
            }),
        );
    };
    let queued = eligible.len();
    if let Ok(mut g) = state.ledger.write() {
        for (dedup, rank, _) in &eligible {
            if g.alert_cooldowns.len() >= MAX_ALERT_COOLDOWN_KEYS
                && !g.alert_cooldowns.contains_key(dedup)
            {
                if let Some(oldest) = g
                    .alert_cooldowns
                    .iter()
                    .min_by_key(|(_, (ts, _))| *ts)
                    .map(|(k, _)| k.clone())
                {
                    g.alert_cooldowns.remove(&oldest);
                }
            }
            g.alert_cooldowns.insert(dedup.clone(), (now, *rank));
        }
        g.security_alerts_dispatched = g.security_alerts_dispatched.saturating_add(queued as u64);
    }
    let ledger = Arc::clone(&state.ledger);
    if tokio::runtime::Handle::try_current().is_ok() {
        tokio::spawn(async move {
            for (dedup, rank, text) in eligible {
                let body = json!({ "channel": channel, "text": text });
                if post_slack_alert_with_retry(&bot_tok, &body).await.is_err() {
                    if let Ok(mut g) = ledger.write() {
                        g.security_alerts_delivery_failures =
                            g.security_alerts_delivery_failures.saturating_add(1);
                        if g.alert_cooldowns.get(&dedup).copied() == Some((now, rank)) {
                            g.alert_cooldowns.remove(&dedup);
                        }
                    }
                }
            }
        });
    }
    fdai_http_runtime::json_no_store(
        StatusCode::OK,
        json!({
            "ok": true,
            "queued": queued,
            "suppressed": suppressed,
            "skipped_unconfigured": 0,
            "secrets_exposed": false
        }),
    )
}

async fn handle_slack_status(State(state): State<SlackBidirectionalState>) -> Response {
    let (a1_cnt, chat_cnt, alerts_sent, alerts_unconf, alerts_failed) = state.ledger.read().map_or(
        (0, 0, 0, 0, 0),
        |g| {
            (
                g.a1_decisions.len(),
                g.recent_chat_turns.len(),
                g.security_alerts_dispatched,
                g.security_alerts_skipped_unconfigured,
                g.security_alerts_delivery_failures,
            )
        },
    );
    fdai_http_runtime::json_no_store(
        StatusCode::OK,
        json!({
            "ok": true,
            "secrets_exposed": false,
            "bot_token_configured": state.config.bot_token.is_some(),
            "signing_secret_configured": state.config.signing_secret.is_some(),
            "app_token_configured": state.config.app_token.is_some(),
            "oauth_client_secret_configured": state.config.oauth_client_secret.is_some(),
            "principal_map_count": state.config.principal_map.len(),
            "default_channel_id": state.config.default_channel_id,
            "socket_mode_connected": state.socket_mode_connected.load(Ordering::Relaxed),
            "recent_a1_decisions_count": a1_cnt,
            "recent_chat_turns_count": chat_cnt,
            "security_alerts_dispatched": alerts_sent,
            "security_alerts_skipped_unconfigured": alerts_unconf,
            "security_alerts_delivery_failures": alerts_failed
        }),
    )
}

async fn handle_slack_reload(State(state): State<SlackBidirectionalState>) -> Response {
    state.trigger_reload();
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "reloading": true,
            "secrets_exposed": false
        })),
    )
        .into_response()
}

pub fn build_slack_bidirectional_routes(state: SlackBidirectionalState) -> Router {
    Router::new()
        .route("/webhooks/slack/events", post(handle_slack_events))
        .route("/webhooks/slack/interactions", post(handle_slack_interactions))
        .route("/webhooks/slack/commands", post(handle_slack_commands))
        .route(
            "/runtime/integrations/slack/oauth/exchange",
            post(handle_slack_oauth_exchange),
        )
        .route(
            "/runtime/integrations/slack/send-test",
            post(handle_slack_send_test),
        )
        .route(
            "/internal/integrations/slack/alerts/dispatch",
            post(handle_internal_alert_dispatch),
        )
        .route("/runtime/integrations/slack/reload", post(handle_slack_reload))
        .route("/runtime/integrations/slack/status", get(handle_slack_status))
        .layer(DefaultBodyLimit::max(MAX_SLACK_BODY_BYTES))
        .with_state(state)
}

fn build_ws_client_frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
    let mut mask = [0u8; 4];
    let rng = ring_rand::SystemRandom::new();
    let _ = ring_rand::SecureRandom::fill(&rng, &mut mask);
    let mut frame = Vec::with_capacity(14 + payload.len());
    frame.push(0x80 | (opcode & 0x0F));
    let len = payload.len();
    if len <= 125 {
        frame.push(0x80 | (len as u8));
    } else if len <= 65_535 {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        frame.push(0x80 | 127);
        frame.extend_from_slice(&(len as u64).to_be_bytes());
    }
    frame.extend_from_slice(&mask);
    for (i, &b) in payload.iter().enumerate() {
        frame.push(b ^ mask[i % 4]);
    }
    frame
}

async fn read_ws_frame<S: tokio::io::AsyncRead + Unpin>(
    stream: &mut S,
) -> Result<(u8, Vec<u8>), String> {
    let mut hdr = [0u8; 2];
    stream
        .read_exact(&mut hdr)
        .await
        .map_err(|_| String::from("ws_eof"))?;
    let opcode = hdr[0] & 0x0F;
    let masked = (hdr[1] & 0x80) != 0;
    let len_byte = hdr[1] & 0x7F;
    let payload_len: usize = if len_byte <= 125 {
        usize::from(len_byte)
    } else if len_byte == 126 {
        let mut ext = [0u8; 2];
        stream
            .read_exact(&mut ext)
            .await
            .map_err(|_| String::from("ws_len16_err"))?;
        usize::from(u16::from_be_bytes(ext))
    } else {
        let mut ext = [0u8; 8];
        stream
            .read_exact(&mut ext)
            .await
            .map_err(|_| String::from("ws_len64_err"))?;
        let raw_len = u64::from_be_bytes(ext);
        if raw_len > (MAX_SLACK_BODY_BYTES as u64) {
            return Err(String::from("ws_frame_too_large"));
        }
        usize::try_from(raw_len).map_err(|_| String::from("ws_len_overflow"))?
    };
    if payload_len > MAX_SLACK_BODY_BYTES {
        return Err(String::from("ws_frame_too_large"));
    }
    let mut mask_key = [0u8; 4];
    if masked {
        stream
            .read_exact(&mut mask_key)
            .await
            .map_err(|_| String::from("ws_mask_err"))?;
    }
    let mut data = vec![0u8; payload_len];
    if payload_len > 0 {
        stream
            .read_exact(&mut data)
            .await
            .map_err(|_| String::from("ws_payload_err"))?;
    }
    if masked {
        for (i, b) in data.iter_mut().enumerate() {
            *b ^= mask_key[i % 4];
        }
    }
    Ok((opcode, data))
}

async fn run_socket_mode_session(state: &SlackBidirectionalState, app_token: &str) -> Result<(), String> {
    let open = post_slack_json(app_token, "apps.connections.open", &json!({})).await?;
    if open.get("ok").and_then(Value::as_bool) != Some(true) {
        let err = open
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("apps_connections_open_failed");
        return Err(err.to_string());
    }
    let wss_url = open
        .get("url")
        .and_then(Value::as_str)
        .ok_or_else(|| String::from("missing_wss_url"))?;
    let https_url = wss_url
        .strip_prefix("wss://")
        .map(|rest| format!("https://{rest}"))
        .ok_or_else(|| String::from("invalid_wss_scheme"))?;

    let mut ws_key_bytes = [0u8; 16];
    let rng = ring_rand::SystemRandom::new();
    let _ = ring_rand::SecureRandom::fill(&rng, &mut ws_key_bytes);
    let ws_key = B64_STD.encode(ws_key_bytes);

    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_only()
        .enable_http1()
        .build();
    let client = Client::builder(TokioExecutor::new()).build::<_, Full<Bytes>>(https);
    let req = Request::builder()
        .method(Method::GET)
        .uri(&https_url)
        .header("connection", "Upgrade")
        .header("upgrade", "websocket")
        .header("sec-websocket-version", "13")
        .header("sec-websocket-key", &ws_key)
        .body(Full::new(Bytes::new()))
        .map_err(|_| String::from("ws_req_build_failed"))?;
    let resp = timeout(SLACK_API_TIMEOUT, client.request(req))
        .await
        .map_err(|_| String::from("ws_connect_timeout"))?
        .map_err(|_| String::from("ws_connect_failed"))?;
    if resp.status() != StatusCode::SWITCHING_PROTOCOLS {
        return Err(format!("ws_unexpected_status_{}", resp.status().as_u16()));
    }
    let upgraded = hyper::upgrade::on(resp)
        .await
        .map_err(|_| String::from("ws_upgrade_failed"))?;
    let mut io = TokioIo::new(upgraded);
    state.socket_mode_connected.store(true, Ordering::Relaxed);

    loop {
        let frame_res = tokio::select! {
            res = read_ws_frame(&mut io) => res,
            () = state.reload_notify.notified() => {
                state.socket_mode_connected.store(false, Ordering::Relaxed);
                return Ok(());
            }
            () = tokio::time::sleep(Duration::from_secs(5)) => {
                let latest = SlackRuntimeConfig::from_env_and_local_files();
                if latest.app_token.as_deref() != Some(app_token)
                    || latest.bot_token != state.config.bot_token
                {
                    state.socket_mode_connected.store(false, Ordering::Relaxed);
                    return Ok(());
                }
                continue;
            }
        };
        let (opcode, payload) = match frame_res {
            Ok(v) => v,
            Err(e) => {
                state.socket_mode_connected.store(false, Ordering::Relaxed);
                return Err(e);
            }
        };
        match opcode {
            0x09 => {
                let pong = build_ws_client_frame(0x0A, &payload);
                if io.write_all(&pong).await.is_err() {
                    state.socket_mode_connected.store(false, Ordering::Relaxed);
                    return Err(String::from("ws_pong_write_failed"));
                }
            }
            0x08 => {
                state.socket_mode_connected.store(false, Ordering::Relaxed);
                return Ok(());
            }
            0x01 => {
                if let Ok(env) = serde_json::from_slice::<Value>(&payload) {
                    if let Some(env_id) = env.get("envelope_id").and_then(Value::as_str) {
                        let ack = json!({ "envelope_id": env_id }).to_string();
                        let frame = build_ws_client_frame(0x01, ack.as_bytes());
                        let _ = io.write_all(&frame).await;
                    }
                    let env_type = env.get("type").and_then(Value::as_str).unwrap_or("");
                    if env_type == "disconnect" {
                        state.socket_mode_connected.store(false, Ordering::Relaxed);
                        return Ok(());
                    }
                    if let Some(inner) = env.get("payload") {
                        if env_type == "events_api" {
                            let _ = process_slack_event_payload(state, inner).await;
                        } else if env_type == "interactive" {
                            let _ = process_slack_interaction_payload(state, inner).await;
                        } else if env_type == "slash_commands" {
                            let ch = inner
                                .get("channel_id")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            let txt = inner.get("text").and_then(Value::as_str).unwrap_or("");
                            if let (Some(bot_tok), false) =
                                (state.config.bot_token.clone(), ch.is_empty())
                            {
                                let chat_url = state.config.console_chat_url.clone();
                                let console_base = state.config.console_public_url.clone();
                                let console_is_local = state.config.console_url_is_local;
                                let ch_owned = ch.to_string();
                                let q_owned = txt.to_string();
                                tokio::spawn(async move {
                                    let sess_id = format!("slack-cmd-{ch_owned}");
                                    let raw_reply = query_fdai_console_chat(
                                        &chat_url,
                                        &q_owned,
                                        &ch_owned,
                                        &sess_id,
                                    )
                                    .await;
                                    let reply = crate::slack_channel_formatter::format_slack_reply(
                                        &raw_reply,
                                        &console_base,
                                        console_is_local,
                                    );
                                    let blocks = crate::slack_channel_formatter::build_slack_route_action_blocks(
                                        &reply,
                                        &raw_reply,
                                        &console_base,
                                        console_is_local,
                                    );
                                    let _ = post_slack_json(
                                        &bot_tok,
                                        "chat.postMessage",
                                        &json!({
                                            "channel": ch_owned,
                                            "text": reply,
                                            "blocks": blocks
                                        }),
                                    )
                                    .await;
                                });
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// Spawns the Slack Socket Mode inbound worker.
///
/// Even when `FDAI_SLACK_APP_TOKEN` is absent at startup (for example, before an operator pastes
/// the token in Console Settings -> External Integrations), this worker watches
/// `.fdai/local-channel-edge.env` / `.fdai/local-runtime.env` every few seconds and connects
/// automatically as soon as a valid `xapp-...` token is saved.
pub fn spawn_slack_socket_mode_worker(state: SlackBidirectionalState) {
    let Ok(handle) = tokio::runtime::Handle::try_current() else {
        return;
    };
    handle.spawn(async move {
        let mut backoff_secs = 2u64;
        loop {
            let fresh_cfg = SlackRuntimeConfig::from_env_and_local_files();
            let app_token = fresh_cfg
                .app_token
                .clone()
                .or_else(|| state.config.app_token.clone());
            let Some(app_token) = app_token else {
                state.socket_mode_connected.store(false, Ordering::Relaxed);
                tokio::time::sleep(Duration::from_secs(5)).await;
                continue;
            };
            let runtime_state = if fresh_cfg.app_token.is_some()
                || fresh_cfg.bot_token.is_some()
                || fresh_cfg.signing_secret.is_some()
            {
                SlackBidirectionalState {
                    config: Arc::new(fresh_cfg),
                    ledger: state.ledger.clone(),
                    socket_mode_connected: state.socket_mode_connected.clone(),
                    projection_sink: state.projection_sink.clone(),
                    reload_notify: state.reload_notify.clone(),
                }
            } else {
                state.clone()
            };
            match run_socket_mode_session(&runtime_state, &app_token).await {
                Ok(()) => backoff_secs = 2,
                Err(_) => {
                    tokio::time::sleep(Duration::from_secs(backoff_secs)).await;
                    backoff_secs = (backoff_secs * 2).min(30);
                }
            }
        }
    });
}

#[cfg(test)]
#[path = "slack_bidirectional_gateway_tests.rs"]
mod tests;
