// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part5_slack_oauth_and_webhooks`: Tenant-owned Slack App
//! (Manifest 1-Click + OAuth v2 `scope=incoming-webhook`) and non-secret
//! one-way A2/A4 notification webhook channel management.
//!
//! Security boundary invariants:
//! - Strictly `scope=incoming-webhook` (A2/A4 one-way notifications only; NEVER A1 approval).
//! - `secrets_exposed: false`: `client_secret`, OAuth `code`, and raw webhook URLs are NEVER
//!   persisted in PostgreSQL KV or echoed in API responses.
//! - CSRF `state` tokens are single-use, bounded in memory, and expire after 10 minutes.
//! - OAuth `redirect_uri` requires HTTPS without userinfo, wildcards, or fragments.

#[allow(unused_imports)]
use super::*;

use axum::response::Redirect;
use std::collections::HashMap;
use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) const SLACK_OAUTH_KV_KEY: &str = "settings:integrations:slack-oauth:v1";
pub(super) const A1_BIDIRECTIONAL_KV_KEY: &str = "settings:integrations:a1-bidirectional:v1";
pub(super) const WEBHOOKS_KV_KEY: &str = "settings:integrations:webhooks:v1";
pub(super) const SLACK_OAUTH_CALLBACK_PATH: &str =
    "/api/v1/settings/integrations/slack/oauth/callback";
pub(super) const SLACK_OAUTH_SCOPE: &str = "incoming-webhook";
const SLACK_OAUTH_STATE_TTL: Duration = Duration::from_secs(600);
const MAX_PENDING_OAUTH_STATES: usize = 128;
const MAX_REGISTERED_WEBHOOKS: usize = 16;

#[derive(Clone, Debug)]
struct PendingOauthState {
    created_at: Instant,
    redirect_uri: String,
    client_id: String,
}

static SLACK_OAUTH_STATES: OnceLock<Mutex<HashMap<String, PendingOauthState>>> = OnceLock::new();
static OAUTH_FALLBACK_SEQ: AtomicU64 = AtomicU64::new(1);

fn oauth_state_store() -> &'static Mutex<HashMap<String, PendingOauthState>> {
    SLACK_OAUTH_STATES.get_or_init(|| Mutex::new(HashMap::new()))
}

fn generate_oauth_state_token() -> String {
    let mut bytes = [0u8; 24];
    let urandom_ok = std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .is_ok();
    if !urandom_ok {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0u128, |d| d.as_nanos());
        let seq = OAUTH_FALLBACK_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = u64::from(std::process::id());
        let seed_a = (nanos as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ seq.rotate_left(17);
        let seed_b = ((nanos >> 64) as u64).wrapping_add(pid.wrapping_mul(0xBF58_476D_1CE4_E5B9))
            ^ seq.rotate_right(11);
        let seed_c = seed_a.rotate_left(29) ^ seed_b.wrapping_mul(0x94D0_49BB_1331_11EB);
        bytes[..8].copy_from_slice(&seed_a.to_le_bytes());
        bytes[8..16].copy_from_slice(&seed_b.to_le_bytes());
        bytes[16..24].copy_from_slice(&seed_c.to_le_bytes());
    }
    let mut hex = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

fn insert_oauth_state(token: String, entry: PendingOauthState) {
    if let Ok(mut guard) = oauth_state_store().lock() {
        let now = Instant::now();
        guard.retain(|_, v| now.duration_since(v.created_at) < SLACK_OAUTH_STATE_TTL);
        if guard.len() >= MAX_PENDING_OAUTH_STATES {
            if let Some(oldest_key) = guard
                .iter()
                .min_by_key(|(_, v)| v.created_at)
                .map(|(k, _)| k.clone())
            {
                guard.remove(&oldest_key);
            }
        }
        guard.insert(token, entry);
    }
}

fn take_oauth_state(token: &str) -> Option<PendingOauthState> {
    let mut guard = oauth_state_store().lock().ok()?;
    let now = Instant::now();
    guard.retain(|_, v| now.duration_since(v.created_at) < SLACK_OAUTH_STATE_TTL);
    guard.remove(token)
}

pub(super) fn percent_encode_rfc3986(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + input.len() / 3);
    for &b in input.as_bytes() {
        let unreserved = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~');
        if unreserved {
            out.push(b as char);
        } else {
            use std::fmt::Write;
            let _ = write!(&mut out, "%{b:02X}");
        }
    }
    out
}

pub(super) fn sanitize_manifest_app_name(raw: Option<&str>) -> String {
    let cleaned: String = raw
        .unwrap_or("FDAI Alerts")
        .trim()
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '"' | '\'' | '\\' | '\n' | '\r' | ':'))
        .take(35)
        .collect();
    // The Azure CLI reads a value that starts with `@` from a file and one with `-` as an option.
    let trimmed = cleaned.trim_start_matches(['@', '-', ' ']).trim();
    if trimmed.is_empty() {
        "FDAI Alerts".to_string()
    } else {
        trimmed.to_string()
    }
}

pub(super) fn is_safe_https_oauth_redirect_uri(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 512
        || has_control_chars(trimmed)
        || trimmed.contains('*')
        || trimmed.contains('#')
        || trimmed.contains('?')
    {
        return false;
    }
    let Ok(uri) = trimmed.parse::<Uri>() else {
        return false;
    };
    if uri.scheme_str() != Some("https") {
        return false;
    }
    let Some(authority) = uri.authority() else {
        return false;
    };
    if authority.as_str().contains('@') {
        return false;
    }
    let host = authority.host().trim_end_matches('.');
    if host.is_empty() || host.contains("..") {
        return false;
    }
    // Allow HTTPS public domains and HTTPS localhost (for local TLS dev proxies),
    // while still blocking raw private/metadata IP literals.
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    is_safe_webhook_url(trimmed)
}

pub(super) fn is_valid_slack_client_id(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.len() < 6 || trimmed.len() > 64 || has_control_chars(trimmed) {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if [
        "xoxb-", "xoxp-", "xapp-", "xoxa-", "xoxr-", "xoxe-", "xoxs-", "xoxo-",
    ]
    .iter()
    .any(|p| lower.starts_with(p))
        || contains_secret_pattern(trimmed)
    {
        return false;
    }
    trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

pub(super) fn mask_client_id(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() <= 8 {
        return "****".to_string();
    }
    let prefix: String = trimmed.chars().take(4).collect();
    let suffix: String = trimmed
        .chars()
        .rev()
        .take(4)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    format!("{prefix}****{suffix}")
}

pub(super) fn build_slack_manifest_yaml(app_name: &str, redirect_uri: Option<&str>) -> String {
    let safe_name = sanitize_manifest_app_name(Some(app_name));
    let mut yaml = String::from("display_information:\n");
    yaml.push_str(&format!("  name: {safe_name}\n"));
    yaml.push_str("  description: One-way A2/A4 operational alert notifications from FDAI\n");
    yaml.push_str("  background_color: \"#334155\"\n");
    yaml.push_str("features:\n");
    yaml.push_str("  bot_user:\n");
    yaml.push_str(&format!("    display_name: {safe_name}\n"));
    yaml.push_str("    always_online: false\n");
    yaml.push_str("oauth_config:\n");
    if let Some(uri) = redirect_uri.map(str::trim).filter(|s| !s.is_empty()) {
        yaml.push_str("  redirect_urls:\n");
        yaml.push_str(&format!("    - {uri}\n"));
    }
    yaml.push_str("  scopes:\n");
    yaml.push_str("    bot:\n");
    yaml.push_str("      - incoming-webhook\n");
    yaml.push_str("settings:\n");
    yaml.push_str("  org_deploy_enabled: false\n");
    yaml.push_str("  socket_mode_enabled: false\n");
    yaml.push_str("  token_rotation_enabled: false\n");
    yaml
}

pub(super) fn build_slack_manifest_create_url(manifest_yaml: &str) -> String {
    format!(
        "https://api.slack.com/apps?new_app=1&manifest_yaml={}",
        percent_encode_rfc3986(manifest_yaml)
    )
}

fn infer_https_redirect_from_headers(headers: &HeaderMap) -> Option<String> {
    let proto = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .unwrap_or("");
    if !proto.eq_ignore_ascii_case("https") {
        return None;
    }
    let host = headers
        .get("x-forwarded-host")
        .or_else(|| headers.get(header::HOST))
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|h| !h.is_empty() && !has_control_chars(h))?;
    let candidate = format!("https://{host}{SLACK_OAUTH_CALLBACK_PATH}");
    if is_safe_https_oauth_redirect_uri(&candidate) {
        Some(candidate)
    } else {
        None
    }
}

pub(super) fn resolve_slack_oauth_state(
    headers: &HeaderMap,
    saved_kv: Option<&Value>,
) -> (Option<String>, Option<String>, String, bool, bool) {
    let env_client_id = fdai_contracts::runtime_settings::var("FDAI_SLACK_OAUTH_CLIENT_ID")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| is_valid_slack_client_id(s));
    let kv_client_id = saved_kv
        .and_then(|v| v.get("client_id"))
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| is_valid_slack_client_id(s));
    let client_id = env_client_id.or(kv_client_id);

    let env_redirect = fdai_contracts::runtime_settings::var("FDAI_SLACK_OAUTH_REDIRECT_URI")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| is_safe_https_oauth_redirect_uri(s));
    let public_base_redirect = fdai_contracts::runtime_settings::var("FDAI_CONSOLE_PUBLIC_URL")
        .ok()
        .map(|s| {
            format!(
                "{}{SLACK_OAUTH_CALLBACK_PATH}",
                s.trim().trim_end_matches('/')
            )
        })
        .filter(|s| is_safe_https_oauth_redirect_uri(s));
    let kv_redirect = saved_kv
        .and_then(|v| v.get("redirect_uri"))
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| is_safe_https_oauth_redirect_uri(s));
    let header_redirect = infer_https_redirect_from_headers(headers);
    let redirect_uri = env_redirect
        .or(kv_redirect)
        .or(public_base_redirect)
        .or(header_redirect);

    let app_name = sanitize_manifest_app_name(
        saved_kv
            .and_then(|v| v.get("app_display_name"))
            .and_then(Value::as_str),
    );
    let client_secret_configured = fdai_contracts::runtime_settings::var("FDAI_SLACK_OAUTH_CLIENT_SECRET")
        .ok()
        .is_some_and(|s| !s.trim().is_empty());
    let https_redirect_ready = redirect_uri.is_some();

    (
        client_id,
        redirect_uri,
        app_name,
        client_secret_configured,
        https_redirect_ready,
    )
}

pub(super) fn build_slack_oauth_summary(headers: &HeaderMap, saved_kv: Option<&Value>) -> Value {
    let (client_id, redirect_uri, app_name, client_secret_configured, https_redirect_ready) =
        resolve_slack_oauth_state(headers, saved_kv);
    let client_id_configured = client_id.is_some();
    let oauth_ready = client_id_configured && client_secret_configured && https_redirect_ready;
    // Omit `redirect_urls` completely when no valid HTTPS redirect URI is configured yet
    // so Slack's "Create from a manifest" screen never rejects placeholder URLs.
    let manifest_yaml = build_slack_manifest_yaml(&app_name, redirect_uri.as_deref());
    let manifest_create_url = build_slack_manifest_create_url(&manifest_yaml);

    let mut missing_requirements: Vec<&'static str> = Vec::new();
    if !client_id_configured {
        missing_requirements.push("client_id");
    }
    if !client_secret_configured {
        missing_requirements.push("client_secret_env");
    }
    if !https_redirect_ready {
        missing_requirements.push("https_redirect_uri");
    }

    json!({
        "mode": "tenant_self_owned_app",
        "scope": SLACK_OAUTH_SCOPE,
        "trust_boundary": "notification_only",
        "execution_authority": false,
        "secrets_exposed": false,
        "app_display_name": app_name,
        "client_id_configured": client_id_configured,
        "client_id_masked": client_id.as_deref().map(mask_client_id),
        "client_secret_configured": client_secret_configured,
        "client_secret_env_name": "FDAI_SLACK_OAUTH_CLIENT_SECRET",
        "redirect_uri": redirect_uri,
        "https_redirect_ready": https_redirect_ready,
        "oauth_ready": oauth_ready,
        "missing_requirements": missing_requirements,
        "manifest_yaml": manifest_yaml,
        "manifest_create_url": manifest_create_url
    })
}

pub(super) fn detect_provider_from_url(raw: &str) -> &'static str {
    let lower = raw.trim().to_ascii_lowercase();
    let Ok(uri) = lower.parse::<Uri>() else {
        return "webhook";
    };
    let host = uri
        .authority()
        .map_or("", |a| a.host())
        .trim_end_matches('.');
    if host == "hooks.slack.com" || host == "hooks.slack-gov.com" {
        "slack"
    } else if host.ends_with(".logic.azure.com")
        || host.ends_with(".webhook.office.com")
        || host.ends_with(".powerplatform.com")
    {
        "teams"
    } else {
        "webhook"
    }
}

pub(super) fn env_var_name_for_provider(provider: &str) -> &'static str {
    match provider {
        "slack" => "FDAI_SLACK_OPS_WEBHOOK_URL",
        "teams" => "FDAI_TEAMS_OPS_ENDPOINT",
        _ => "FDAI_ALERT_WEBHOOK_URL",
    }
}

pub(super) fn detect_env_notification_webhooks() -> Vec<Value> {
    let mut items = Vec::new();
    if let Ok(slack_url) = fdai_contracts::runtime_settings::var("FDAI_SLACK_OPS_WEBHOOK_URL") {
        let trimmed = slack_url.trim();
        if !trimmed.is_empty() && is_safe_webhook_url(trimmed) {
            items.push(json!({
                "id": "slack-ops-prd",
                "label": "Slack 운영 알림 웹훅 (환경변수 자동 감지 · A2 경보)",
                "provider": "slack",
                "trust_tier": "a2_operational_alert",
                "boundary": "notification_only",
                "source": "env",
                "env_var_name": "FDAI_SLACK_OPS_WEBHOOK_URL",
                "url_masked": mask_webhook_url(trimmed),
                "secrets_exposed": false
            }));
        }
    }
    if let (Ok(bot_tok), Ok(ch_id)) = (
        fdai_contracts::runtime_settings::var("FDAI_SLACK_BOT_TOKEN"),
        fdai_contracts::runtime_settings::var("FDAI_SLACK_OPS_CHANNEL_ID"),
    ) {
        let tok_t = bot_tok.trim();
        let ch_t = ch_id.trim();
        let valid_ch = ch_t.len() >= 9
            && ch_t.len() <= 15
            && ch_t.starts_with(['C', 'D', 'G'])
            && ch_t
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
        if !tok_t.is_empty() && valid_ch {
            items.push(json!({
                "id": "slack-bot-ops-prd",
                "label": format!("Slack Bot API 알림 (환경변수 자동 감지 · 채널 {ch_t} · A2 경보)"),
                "provider": "slack",
                "channel_name": ch_t,
                "trust_tier": "a2_operational_alert",
                "boundary": "notification_only",
                "source": "env_bot_token",
                "env_var_name": "FDAI_SLACK_BOT_TOKEN + FDAI_SLACK_OPS_CHANNEL_ID",
                "probe_url": "https://slack.com/api/chat.postMessage",
                "managed_by_primary_channel": true,
                "url_masked": format!("https://slack.com/api/chat.postMessage (channel: {ch_t} · token masked)"),
                "secrets_exposed": false
            }));
        }
    }
    if let Ok(teams_url) = fdai_contracts::runtime_settings::var("FDAI_TEAMS_OPS_ENDPOINT") {
        let trimmed = teams_url.trim();
        if !trimmed.is_empty() && is_safe_webhook_url(trimmed) {
            items.push(json!({
                "id": "teams-ops-prd",
                "label": "Teams 운영 알림 웹훅 (환경변수 자동 감지 · A2/A4)",
                "provider": "teams",
                "trust_tier": "a2_operational_alert",
                "boundary": "notification_only",
                "source": "env",
                "env_var_name": "FDAI_TEAMS_OPS_ENDPOINT",
                "url_masked": mask_webhook_url(trimmed),
                "secrets_exposed": false
            }));
        }
    }
    if let Ok(raw_json) = fdai_contracts::runtime_settings::var("FDAI_NOTIFICATION_BINDINGS_JSON") {
        if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(raw_json.trim()) {
            for (binding_id, spec) in map.into_iter().take(MAX_REGISTERED_WEBHOOKS) {
                let kind = spec
                    .get("kind")
                    .and_then(Value::as_str)
                    .unwrap_or("webhook");
                let enabled = spec.get("enabled").and_then(Value::as_bool).unwrap_or(true);
                if !enabled {
                    continue;
                }
                let endpoint_env = spec
                    .get("endpoint_env")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let masked = if !endpoint_env.is_empty() {
                    fdai_contracts::runtime_settings::var(endpoint_env)
                        .ok()
                        .filter(|u| is_safe_webhook_url(u))
                        .map_or_else(
                            || format!("env:${endpoint_env} (masked)"),
                            |u| mask_webhook_url(&u),
                        )
                } else {
                    "bound-via-runtime-config".to_string()
                };
                if items
                    .iter()
                    .any(|it| it.get("id").and_then(Value::as_str) == Some(binding_id.as_str()))
                {
                    continue;
                }
                let provider = if kind.contains("slack") {
                    "slack"
                } else if kind.contains("teams") {
                    "teams"
                } else {
                    "webhook"
                };
                items.push(json!({
                    "id": binding_id,
                    "label": format!("{} 알림 연결 ({kind})", provider.to_ascii_uppercase()),
                    "provider": provider,
                    "trust_tier": "a2_operational_alert",
                    "boundary": "notification_only",
                    "source": "env_bindings_json",
                    "env_var_name": endpoint_env,
                    "url_masked": masked,
                    "secrets_exposed": false
                }));
            }
        }
    }
    items
}

pub(super) fn parse_env_file_value(path: &Path, key: &str) -> Option<String> {
    if fdai_contracts::runtime_settings::is_channel_off(key) {
        return None;
    }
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

pub(super) fn is_valid_slack_channel_id(raw: &str) -> bool {
    let t = raw.trim();
    t.len() >= 9
        && t.len() <= 15
        && t.starts_with(['C', 'D', 'G'])
        && t.chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

pub(super) fn detect_local_fdai_notification_webhooks(workspace_root: &Path) -> Vec<Value> {
    let fdai_dir = workspace_root.join(".fdai");
    if !fdai_dir.is_dir() {
        return Vec::new();
    }
    let runtime_env = fdai_dir.join("local-runtime.env");
    let edge_env = fdai_dir.join("local-channel-edge.env");
    let mut items = Vec::new();

    if let Some(slack_url) = parse_env_file_value(&runtime_env, "FDAI_SLACK_OPS_WEBHOOK_URL") {
        if is_safe_webhook_url(&slack_url) {
            items.push(json!({
                "id": "slack-ops-prd",
                "label": "Slack 운영 알림 웹훅 (로컬 .fdai 구성 감지 · A2 경보)",
                "provider": "slack",
                "trust_tier": "a2_operational_alert",
                "boundary": "notification_only",
                "source": "local_fdai_env",
                "env_var_name": "FDAI_SLACK_OPS_WEBHOOK_URL (.fdai/local-runtime.env)",
                "url_masked": mask_webhook_url(&slack_url),
                "secrets_exposed": false
            }));
        }
    }

    if let Some(teams_url) = parse_env_file_value(&runtime_env, "FDAI_TEAMS_OPS_ENDPOINT") {
        if is_safe_webhook_url(&teams_url) {
            items.push(json!({
                "id": "teams-ops-prd",
                "label": "Teams 운영 알림 웹훅 (로컬 .fdai 구성 감지 · A2/A4)",
                "provider": "teams",
                "trust_tier": "a2_operational_alert",
                "boundary": "notification_only",
                "source": "local_fdai_env",
                "env_var_name": "FDAI_TEAMS_OPS_ENDPOINT (.fdai/local-runtime.env)",
                "url_masked": mask_webhook_url(&teams_url),
                "secrets_exposed": false
            }));
        }
    }

    let has_bot_token = parse_env_file_value(&runtime_env, "FDAI_SLACK_BOT_TOKEN")
        .or_else(|| parse_env_file_value(&edge_env, "FDAI_SLACK_BOT_TOKEN"))
        .is_some_and(|tok| tok.starts_with("xoxb-"));
    if has_bot_token {
        let ch_id = parse_env_file_value(&runtime_env, "FDAI_SLACK_OPS_CHANNEL_ID")
            .or_else(|| parse_env_file_value(&edge_env, "FDAI_SLACK_OPS_CHANNEL_ID"))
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
            .filter(|ch| is_valid_slack_channel_id(ch));
        if let Some(ch) = ch_id {
            items.push(json!({
                "id": "slack-bot-ops-prd",
                "label": format!("Slack 봇 알림 채널 (로컬 .fdai 구성 감지 · {ch} · A2 경보)"),
                "provider": "slack",
                "channel_name": ch,
                "trust_tier": "a2_operational_alert",
                "boundary": "notification_only",
                "source": "local_fdai_env",
                "env_var_name": "FDAI_SLACK_BOT_TOKEN (.fdai/local-channel-edge.env)",
                "probe_url": "https://slack.com/api/chat.postMessage",
                "managed_by_primary_channel": true,
                "url_masked": format!("https://slack.com/api/chat.postMessage (channel: {ch} · token masked)"),
                "secrets_exposed": false
            }));
        }
    }

    items
}

pub(super) fn merge_configured_webhooks(
    db_webhooks: Option<&Value>,
    workspace_root: Option<&Path>,
) -> Vec<Value> {
    let mut merged = detect_env_notification_webhooks();
    if let Some(root) = workspace_root {
        for entry in detect_local_fdai_notification_webhooks(root) {
            let Some(id) = entry.get("id").and_then(Value::as_str) else {
                continue;
            };
            if merged
                .iter()
                .any(|m| m.get("id").and_then(Value::as_str) == Some(id))
            {
                continue;
            }
            merged.push(entry);
            if merged.len() >= MAX_REGISTERED_WEBHOOKS {
                break;
            }
        }
    }
    if let Some(Value::Array(arr)) = db_webhooks {
        for entry in arr {
            let Some(id) = entry.get("id").and_then(Value::as_str) else {
                continue;
            };
            if merged
                .iter()
                .any(|m| m.get("id").and_then(Value::as_str) == Some(id))
            {
                continue;
            }
            merged.push(entry.clone());
            if merged.len() >= MAX_REGISTERED_WEBHOOKS {
                break;
            }
        }
    }
    merged
}

pub(super) async fn api_settings_slack_oauth_config(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let saved_kv = if state.db.is_configured() {
        repos::settings::fetch_kv_exact(&state.db, SLACK_OAUTH_KV_KEY)
            .await
            .ok()
            .flatten()
            .map(|(v, _)| v)
    } else {
        None
    };
    let summary = build_slack_oauth_summary(&headers, saved_kv.as_ref());
    settings_json_response(
        StatusCode::OK,
        json!({
            "source": if saved_kv.is_some() { "postgres-direct" } else { "console-v1-rust" },
            "domain": "settings",
            "panel": "settings-integrations",
            "measurement_status": "measured",
            "measurement_state": "measured",
            "secrets_exposed": false,
            "db_writes_allowed": state.db.settings_mutations_allowed(),
            "slack_oauth": summary
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct SlackOauthConfigPatchRequest {
    pub(super) client_id: Option<String>,
    pub(super) redirect_uri: Option<String>,
    pub(super) app_display_name: Option<String>,
}

pub(super) async fn api_settings_slack_oauth_config_patch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<SlackOauthConfigPatchRequest>,
) -> Response {
    let verified_actor = match verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await {
        Ok(actor) => actor,
        Err((status, code)) => {
            return settings_auth_error_response("settings-integrations", status, code);
        }
    };
    if req.client_id.is_none() && req.redirect_uri.is_none() && req.app_display_name.is_none() {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "empty_slack_oauth_patch",
                "message": "Provide at least one non-secret Slack OAuth field (client_id, redirect_uri, or app_display_name)."
            }),
        );
    }

    let existing = if state.db.is_configured() {
        repos::settings::fetch_kv_exact(&state.db, SLACK_OAUTH_KV_KEY)
            .await
            .ok()
            .flatten()
            .map(|(v, _)| v)
    } else {
        None
    };

    let client_id = match req.client_id.as_deref().map(str::trim) {
        Some("") => None,
        Some(cid) => {
            if !is_valid_slack_client_id(cid) {
                return settings_json_response(
                    StatusCode::BAD_REQUEST,
                    json!({
                        "error": "invalid_slack_client_id",
                        "message": "client_id must be 6-64 ASCII characters (letters, digits, '.', '_', '-') and must not contain secret tokens."
                    }),
                );
            }
            Some(cid.to_string())
        }
        None => existing
            .as_ref()
            .and_then(|v| v.get("client_id"))
            .and_then(Value::as_str)
            .map(ToString::to_string),
    };

    let redirect_uri = match req.redirect_uri.as_deref().map(str::trim) {
        Some("") => None,
        Some(uri) => {
            if !is_safe_https_oauth_redirect_uri(uri) {
                return settings_json_response(
                    StatusCode::BAD_REQUEST,
                    json!({
                        "error": "invalid_oauth_redirect_uri",
                        "message": "redirect_uri must be a valid HTTPS URL without userinfo, wildcards, query strings, or private/metadata IP addresses."
                    }),
                );
            }
            Some(uri.to_string())
        }
        None => existing
            .as_ref()
            .and_then(|v| v.get("redirect_uri"))
            .and_then(Value::as_str)
            .map(ToString::to_string),
    };

    let app_display_name =
        sanitize_manifest_app_name(req.app_display_name.as_deref().or_else(|| {
            existing
                .as_ref()
                .and_then(|v| v.get("app_display_name"))
                .and_then(Value::as_str)
        }));

    let normalized = json!({
        "client_id": client_id,
        "redirect_uri": redirect_uri,
        "app_display_name": app_display_name,
        "scope": SLACK_OAUTH_SCOPE,
        "trust_boundary": "notification_only",
        "secrets_exposed": false,
        "execution_authority": false
    });

    if state.db.settings_mutations_allowed() {
        let idem = extract_idempotency_key(&headers, "settings-slack-oauth-patch");
        match state
            .db
            .execute_audited_kv_mutation(
                SLACK_OAUTH_KV_KEY,
                &normalized.to_string(),
                &verified_actor,
                "settings.integrations.slack_oauth.patch",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                let summary = build_slack_oauth_summary(&headers, Some(&normalized));
                return settings_json_response(
                    StatusCode::OK,
                    json!({
                        "source": "postgres-direct",
                        "domain": "settings",
                        "panel": "settings-integrations",
                        "measurement_status": "measured",
                        "measurement_state": "measured",
                        "validated": true,
                        "persisted": true,
                        "secrets_exposed": false,
                        "db_receipt": receipt,
                        "slack_oauth": summary
                    }),
                );
            }
            Err(err_code) => {
                return settings_persistence_failure("settings-integrations", &err_code)
            }
        }
    }

    let summary = build_slack_oauth_summary(&headers, Some(&normalized));
    settings_json_response(
        StatusCode::OK,
        json!({
            "source": if state.db.is_configured() { "postgres-direct" } else { "console-v1-rust" },
            "domain": "settings",
            "panel": "settings-integrations",
            "measurement_status": if state.db.is_configured() { "measured" } else { "not-measured" },
            "measurement_state": if state.db.is_configured() { "measured" } else { "not-measured" },
            "validated": true,
            "persisted": false,
            "secrets_exposed": false,
            "reason": if state.db.is_configured() {
                "db_writes_disabled_readonly_mode"
            } else {
                "operator-service offline or unauthenticated"
            },
            "slack_oauth": summary
        }),
    )
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct SlackOauthStartRequest {
    pub(super) client_id: Option<String>,
    pub(super) redirect_uri: Option<String>,
}

pub(super) async fn api_settings_slack_oauth_start(
    State(state): State<AppState>,
    headers: HeaderMap,
    payload: Option<Json<SlackOauthStartRequest>>,
) -> Response {
    if let Err((status, code)) = verify_settings_mutation_auth(&headers, state.db.is_configured(), true).await {
        return settings_json_response(
            status,
            json!({
                "error": code,
                "message": "Starting Slack OAuth requires verified operator credentials",
                "execution_authority": false
            }),
        );
    }
    let saved_kv = if state.db.is_configured() {
        repos::settings::fetch_kv_exact(&state.db, SLACK_OAUTH_KV_KEY)
            .await
            .ok()
            .flatten()
            .map(|(v, _)| v)
    } else {
        None
    };
    let req = payload.map(|Json(v)| v).unwrap_or_default();
    let (resolved_cid, resolved_redir, _, secret_ready, _) =
        resolve_slack_oauth_state(&headers, saved_kv.as_ref());

    let client_id = req
        .client_id
        .as_deref()
        .map(str::trim)
        .filter(|s| is_valid_slack_client_id(s))
        .map(ToString::to_string)
        .or(resolved_cid);
    let redirect_uri = req
        .redirect_uri
        .as_deref()
        .map(str::trim)
        .filter(|s| is_safe_https_oauth_redirect_uri(s))
        .map(ToString::to_string)
        .or(resolved_redir);

    let Some(cid) = client_id else {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "missing_slack_oauth_client_id",
                "message": "Configure your tenant Slack App Client ID (or FDAI_SLACK_OAUTH_CLIENT_ID) before starting OAuth."
            }),
        );
    };
    let Some(redir) = redirect_uri else {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "https_redirect_uri_required",
                "message": "Slack OAuth v2 requires an HTTPS redirect_uri (set FDAI_SLACK_OAUTH_REDIRECT_URI or save your HTTPS Console callback URL)."
            }),
        );
    };
    if !secret_ready {
        return settings_json_response(
            StatusCode::CONFLICT,
            json!({
                "error": "missing_slack_oauth_client_secret",
                "message": "Set FDAI_SLACK_OAUTH_CLIENT_SECRET in your runtime secret store or .fdai/local-runtime.env before starting OAuth token exchange."
            }),
        );
    }

    let state_token = generate_oauth_state_token();
    insert_oauth_state(
        state_token.clone(),
        PendingOauthState {
            created_at: Instant::now(),
            redirect_uri: redir.clone(),
            client_id: cid.clone(),
        },
    );

    let authorize_url = format!(
        "https://slack.com/oauth/v2/authorize?client_id={}&scope={}&redirect_uri={}&state={}",
        percent_encode_rfc3986(&cid),
        percent_encode_rfc3986(SLACK_OAUTH_SCOPE),
        percent_encode_rfc3986(&redir),
        percent_encode_rfc3986(&state_token)
    );

    settings_json_response(
        StatusCode::OK,
        json!({
            "domain": "settings",
            "panel": "settings-integrations",
            "scope": SLACK_OAUTH_SCOPE,
            "trust_boundary": "notification_only",
            "secrets_exposed": false,
            "authorize_url": authorize_url,
            "state_expires_in_seconds": SLACK_OAUTH_STATE_TTL.as_secs()
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct SlackOauthCallbackQuery {
    pub(super) code: Option<String>,
    pub(super) state: Option<String>,
    pub(super) error: Option<String>,
}

pub(super) async fn api_settings_slack_oauth_callback(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<SlackOauthCallbackQuery>,
) -> Response {
    if let Some(err) = query
        .error
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let safe_err = sanitize_kv_segment(err);
        return Redirect::to(&format!(
            "/settings/integrations?slack_oauth=cancelled&reason={safe_err}"
        ))
        .into_response();
    }

    let state_param = query.state.as_deref().map(str::trim).unwrap_or("");
    let Some(pending) = take_oauth_state(state_param) else {
        return Redirect::to(
            "/settings/integrations?slack_oauth=error&reason=invalid_or_expired_state",
        )
        .into_response();
    };

    let code = query.code.as_deref().map(str::trim).unwrap_or("");
    let valid_code = code.len() >= 8
        && code.len() <= 512
        && !has_control_chars(code)
        && code
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if !valid_code {
        return Redirect::to("/settings/integrations?slack_oauth=error&reason=invalid_oauth_code")
            .into_response();
    }

    // Forward code exchange to operator-service so client_secret and the resulting
    // incoming_webhook.url stay outside the Console layer.
    let auth = extract_auth(&headers);
    let exchange_body = json!({
        "code": code,
        "client_id": pending.client_id,
        "redirect_uri": pending.redirect_uri,
        "scope": SLACK_OAUTH_SCOPE,
        "boundary": "notification_only"
    });
    let up = state
        .upstream
        .post_json(
            "/runtime/integrations/slack/oauth/exchange",
            exchange_body,
            auth,
        )
        .await;

    if up.reachable && up.status == 200 {
        if let Some(payload) = up.payload {
            let team_name = payload
                .get("team_name")
                .and_then(Value::as_str)
                .unwrap_or("Slack Workspace");
            let channel_name = payload
                .get("channel")
                .and_then(Value::as_str)
                .unwrap_or("#alerts");
            let url_masked = payload
                .get("url_masked")
                .and_then(Value::as_str)
                .map(ToString::to_string)
                .unwrap_or_else(|| "https://hooks.slack.com/services/****".to_string());
            let ch_id = format!("slack-oauth-{}", sanitize_kv_segment(channel_name));
            let record = json!({
                "id": ch_id,
                "label": format!("Slack OAuth · {team_name} ({channel_name})"),
                "provider": "slack",
                "channel_name": channel_name,
                "team_name": team_name,
                "trust_tier": "a2_operational_alert",
                "boundary": "notification_only",
                "source": "slack_oauth",
                "env_var_name": "FDAI_SLACK_OPS_WEBHOOK_URL",
                "url_masked": url_masked,
                "secrets_exposed": false
            });
            // The operator service stored the address. Without this row, services ignore it.
            let store = payload.get("secret_store").and_then(Value::as_str);
            let recorded = match store {
                Some(store) => record_stored_secret(&state, "FDAI_SLACK_OPS_WEBHOOK_URL", store, &headers).await,
                None => Err(String::from("secret_store_not_reported")),
            };
            if recorded.is_err()
                || !matches!(
                    upsert_webhook_metadata_record(&state, &headers, record).await,
                    Ok(Some(_))
                )
            {
                return Redirect::to(
                    "/settings/integrations?slack_oauth=error&reason=address_not_saved",
                )
                .into_response();
            }
            return Redirect::to(&format!(
                "/settings/integrations?slack_oauth=connected&channel={}",
                percent_encode_rfc3986(channel_name)
            ))
            .into_response();
        }
    }

    Redirect::to(
        "/settings/integrations?slack_oauth=pending_exchange&reason=operator_exchange_unavailable",
    )
    .into_response()
}

/// Marks a secret as configured when another FDAI service already put it in the shared secret store.
async fn record_stored_secret(
    state: &AppState,
    name: &str,
    store: &str,
    headers: &HeaderMap,
) -> Result<Value, String> {
    let idem = extract_idempotency_key(headers, "settings-integrations-slack-oauth-address");
    let receipt = state
        .db
        .execute_audited_kv_mutation(
            &format!("{}{name}", fdai_contracts::runtime_settings::SETTING_KEY_PREFIX),
            &json!({"configured": true, "store": sanitize_kv_segment(store)}).to_string(),
            "console-v1-operator",
            "settings.environment.set",
            &idem,
        )
        .await?;
    let _ = state.db.reload_saved_settings().await;
    Ok(receipt)
}

async fn upsert_webhook_metadata_record(
    state: &AppState,
    headers: &HeaderMap,
    record: Value,
) -> Result<Option<Value>, String> {
    if !state.db.settings_mutations_allowed() {
        return Ok(None);
    }
    let existing_list = repos::settings::fetch_kv_exact(&state.db, WEBHOOKS_KV_KEY)
        .await
        .ok()
        .flatten()
        .and_then(|(v, _)| v.get("channels").and_then(Value::as_array).cloned())
        .unwrap_or_default();

    let new_id = record
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("webhook-1");
    let mut updated: Vec<Value> = existing_list
        .into_iter()
        // One address exists per variable, so a new channel replaces the one that used it before.
        .filter(|it| {
            it.get("id").and_then(Value::as_str) != Some(new_id)
                && it.get("env_var_name") != record.get("env_var_name")
        })
        .take(MAX_REGISTERED_WEBHOOKS - 1)
        .collect();
    updated.insert(0, record);

    let payload = json!({
        "channels": updated,
        "secrets_exposed": false,
        "execution_authority": false
    });
    let idem = extract_idempotency_key(headers, "settings-integrations-webhook-upsert");
    state
        .db
        .execute_audited_kv_mutation(
            WEBHOOKS_KV_KEY,
            &payload.to_string(),
            "console-v1-operator",
            "settings.integrations.webhooks.upsert",
            &idem,
        )
        .await
        .map(Some)
}

#[derive(Debug, Deserialize)]
pub(super) struct WebhookRegisterRequest {
    pub(super) label: Option<String>,
    pub(super) provider: Option<String>,
    pub(super) webhook_url: String,
    pub(super) trust_tier: Option<String>,
    pub(super) channel_name: Option<String>,
}

pub(super) async fn api_settings_integrations_webhook_register(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<WebhookRegisterRequest>,
) -> Response {
    let verified_actor = match verify_settings_mutation_auth(&headers, state.db.is_configured(), true).await {
        Ok(actor) => actor,
        Err((status, code)) => {
            return settings_auth_error_response("settings-integrations", status, code);
        }
    };
    let raw_url = req.webhook_url.trim();
    if !is_safe_webhook_url(raw_url) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "unsafe_webhook_url",
                "message": "webhook_url must use HTTPS without userinfo and cannot target private, loopback, link-local, or internal addresses."
            }),
        );
    }

    let detected_provider = detect_provider_from_url(raw_url);
    let requested_provider = req
        .provider
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    let provider = match requested_provider.as_deref() {
        Some("slack") => {
            if detected_provider != "slack" {
                return settings_json_response(
                    StatusCode::BAD_REQUEST,
                    json!({
                        "error": "invalid_slack_webhook_host",
                        "message": "Slack incoming webhook URLs must target hooks.slack.com or hooks.slack-gov.com."
                    }),
                );
            }
            "slack"
        }
        Some("teams") => {
            if detected_provider != "teams" {
                return settings_json_response(
                    StatusCode::BAD_REQUEST,
                    json!({
                        "error": "invalid_teams_webhook_host",
                        "message": "Teams workflow webhook URLs must target *.logic.azure.com, *.webhook.office.com, or *.powerplatform.com."
                    }),
                );
            }
            "teams"
        }
        Some("webhook") => "webhook",
        _ => detected_provider,
    };

    let trust_tier = match req.trust_tier.as_deref().map(str::trim) {
        Some("a4_digest") => "a4_digest",
        Some("a2_a4") => "a2_a4",
        _ => "a2_operational_alert",
    };

    let channel_name = req
        .channel_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 64 && !has_control_chars(s))
        .map(ToString::to_string);

    let default_label = match provider {
        "slack" => channel_name.as_deref().map_or_else(
            || "Slack 장애 알림 웹훅 (A2 경보)".to_string(),
            |ch| format!("Slack 알림 웹훅 ({ch})"),
        ),
        "teams" => "Teams 운영 알림 웹훅 (A2/A4)".to_string(),
        _ => "사용자 지정 알림 웹훅 (A2 경보)".to_string(),
    };

    let label = req
        .label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= MAX_ID_LEN && !has_control_chars(s))
        .map_or(default_label, ToString::to_string);

    // Only the secret store gets raw_url. The record and the response get the masked form.
    let masked = mask_webhook_url(raw_url);
    let tail_seg: String = masked
        .chars()
        .rev()
        .take(4)
        .collect::<String>()
        .chars()
        .rev()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    let ch_id = format!(
        "{provider}-{}",
        sanitize_kv_segment(&format!(
            "{}-{}",
            channel_name.as_deref().unwrap_or("ops"),
            if tail_seg.is_empty() { "ch" } else { &tail_seg }
        ))
    );
    let env_var_name = env_var_name_for_provider(provider);

    let record = json!({
        "id": ch_id,
        "label": label,
        "provider": provider,
        "channel_name": channel_name,
        "trust_tier": trust_tier,
        "boundary": "notification_only",
        "source": "console_masked_registry",
        "env_var_name": env_var_name,
        "url_masked": masked,
        "secrets_exposed": false
    });

    if state.db.settings_mutations_allowed() {
        let idem = extract_idempotency_key(&headers, "settings-integrations-webhook-url");
        if let Err(response) =
            save_environment_setting(&state, env_var_name, Some(raw_url), &verified_actor, &idem).await
        {
            return *response;
        }
    }

    match upsert_webhook_metadata_record(&state, &headers, record.clone()).await {
        Ok(Some(receipt)) => settings_json_response(
            StatusCode::OK,
            json!({
                "source": "postgres-direct",
                "domain": "settings",
                "panel": "settings-integrations",
                "measurement_status": "measured",
                "measurement_state": "measured",
                "validated": true,
                "persisted": true,
                "secrets_exposed": false,
                "db_receipt": receipt,
                "webhook": record
            }),
        ),
        Ok(None) => settings_json_response(
            StatusCode::OK,
            json!({
                "source": if state.db.is_configured() { "postgres-direct" } else { "console-v1-rust" },
                "domain": "settings",
                "panel": "settings-integrations",
                "measurement_status": if state.db.is_configured() { "measured" } else { "not-measured" },
                "measurement_state": if state.db.is_configured() { "measured" } else { "not-measured" },
                "validated": true,
                "persisted": false,
                "secrets_exposed": false,
                "reason": if state.db.is_configured() {
                    "db_writes_disabled_readonly_mode"
                } else {
                    "operator-service offline or unauthenticated"
                },
                "webhook": record
            }),
        ),
        Err(err_code) => settings_persistence_failure("settings-integrations", &err_code),
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct WebhookDeleteRequest {
    pub(super) id: String,
}

pub(super) async fn api_settings_integrations_webhook_delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<WebhookDeleteRequest>,
) -> Response {
    let verified_actor = match verify_settings_mutation_auth(&headers, state.db.is_configured(), true).await {
        Ok(actor) => actor,
        Err((status, code)) => {
            return settings_auth_error_response("settings-integrations", status, code);
        }
    };
    let target_id = req.id.trim();
    if target_id.is_empty() || target_id.len() > MAX_ID_LEN || has_control_chars(target_id) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_webhook_id",
                "message": "A valid webhook channel id is required."
            }),
        );
    }

    if !state.db.settings_mutations_allowed() {
        return settings_json_response(
            StatusCode::OK,
            json!({
                "source": if state.db.is_configured() { "postgres-direct" } else { "console-v1-rust" },
                "domain": "settings",
                "panel": "settings-integrations",
                "validated": true,
                "persisted": false,
                "secrets_exposed": false,
                "reason": if state.db.is_configured() {
                    "db_writes_disabled_readonly_mode"
                } else {
                    "operator-service offline or unauthenticated"
                }
            }),
        );
    }

    let existing_list = repos::settings::fetch_kv_exact(&state.db, WEBHOOKS_KV_KEY)
        .await
        .ok()
        .flatten()
        .and_then(|(v, _)| v.get("channels").and_then(Value::as_array).cloned())
        .unwrap_or_default();
    let (deleted, remaining): (Vec<Value>, Vec<Value>) = existing_list
        .into_iter()
        .partition(|it| it.get("id").and_then(Value::as_str) == Some(target_id));
    let removed = deleted.len();
    // Clear the address first. If that fails, the channel must stay visible because it still sends.
    for name in deleted.iter().filter_map(|it| it.get("env_var_name").and_then(Value::as_str)) {
        let shared = remaining.iter().any(|it| it.get("env_var_name").and_then(Value::as_str) == Some(name));
        let editable = fdai_contracts::runtime_settings::catalog()
            .get(name)
            .is_some_and(fdai_contracts::runtime_settings::SettingSpec::is_editable);
        if shared || !editable {
            continue;
        }
        let idem = extract_idempotency_key(&headers, "settings-integrations-webhook-url-clear");
        if let Err(response) =
            save_environment_setting(&state, name, None, &verified_actor, &idem).await
        {
            return *response;
        }
    }

    let payload = json!({
        "channels": remaining,
        "secrets_exposed": false,
        "execution_authority": false
    });
    let idem = extract_idempotency_key(&headers, "settings-integrations-webhook-delete");
    match state
        .db
        .execute_audited_kv_mutation(
            WEBHOOKS_KV_KEY,
            &payload.to_string(),
            &verified_actor,
            "settings.integrations.webhooks.delete",
            &idem,
        )
        .await
    {
        Ok(receipt) => settings_json_response(
            StatusCode::OK,
            json!({
                "source": "postgres-direct",
                "domain": "settings",
                "panel": "settings-integrations",
                "validated": true,
                "persisted": true,
                "removed": removed,
                "secrets_exposed": false,
                "db_receipt": receipt
            }),
        ),
        Err(err_code) => settings_persistence_failure("settings-integrations", &err_code),
    }
}

fn count_principal_map_entries(raw_json: &str) -> usize {
    let trimmed = raw_json.trim();
    if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(trimmed) {
        return map.len();
    }
    // Support shell-escaped env values (`printf %q` style: `\{\"U...\":\"...\"\}`)
    let unescaped = trimmed
        .replace("\\{", "{")
        .replace("\\}", "}")
        .replace("\\\"", "\"")
        .replace("\\:", ":")
        .replace("\\,", ",");
    match serde_json::from_str::<Value>(unescaped.trim()) {
        Ok(Value::Object(map)) => map.len(),
        _ => 0,
    }
}

pub(super) fn build_slack_bidirectional_manifest_yaml(
    app_name: &str,
    inbound_mode: &str,
    https_base_url: Option<&str>,
) -> String {
    let safe_name = sanitize_manifest_app_name(Some(app_name));
    let use_https_events = inbound_mode == "https_events"
        && https_base_url
            .map(str::trim)
            .is_some_and(is_safe_https_oauth_redirect_uri);
    let use_socket_mode = !use_https_events && inbound_mode != "console_handoff";
    let base_trimmed = https_base_url
        .map(|s| s.trim().trim_end_matches('/'))
        .unwrap_or("");

    let mut yaml = String::from("display_information:\n");
    yaml.push_str(&format!("  name: {safe_name}\n"));
    yaml.push_str(
        "  description: FDAI chat (A3) and operational alerts (A2/A4)\n",
    );
    yaml.push_str("  background_color: \"#334155\"\n");
    yaml.push_str("features:\n");
    yaml.push_str("  app_home:\n");
    yaml.push_str("    home_tab_enabled: false\n");
    yaml.push_str("    messages_tab_enabled: true\n");
    yaml.push_str("    messages_tab_read_only_enabled: false\n");
    yaml.push_str("  bot_user:\n");
    yaml.push_str(&format!("    display_name: {safe_name}\n"));
    yaml.push_str("    always_online: true\n");
    if use_socket_mode || use_https_events {
        yaml.push_str("  slash_commands:\n");
        yaml.push_str("    - command: /fdai\n");
        yaml.push_str("      description: Ask FDAI operations assistant or inspect status\n");
        yaml.push_str("      usage_hint: status | ask <question>\n");
        if use_https_events {
            yaml.push_str(&format!(
                "      url: {base_trimmed}/webhooks/slack/commands\n"
            ));
        }
        yaml.push_str("      should_escape: false\n");
    }
    yaml.push_str("oauth_config:\n");
    if use_https_events {
        yaml.push_str("  redirect_urls:\n");
        yaml.push_str(&format!(
            "    - {base_trimmed}{SLACK_OAUTH_CALLBACK_PATH}\n"
        ));
    }
    yaml.push_str("  scopes:\n");
    yaml.push_str("    bot:\n");
    for scope in [
        "incoming-webhook",
        "chat:write",
        "reactions:write",
        "app_mentions:read",
        "im:history",
        "im:read",
        "im:write",
        "channels:history",
        "groups:history",
        "channels:read",
        "groups:read",
        "channels:join",
        "users:read",
        "users:read.email",
        "commands",
    ] {
        yaml.push_str(&format!("      - {scope}\n"));
    }
    yaml.push_str("settings:\n");
    yaml.push_str("  event_subscriptions:\n");
    if use_https_events {
        yaml.push_str(&format!(
            "    request_url: {base_trimmed}/webhooks/slack/events\n"
        ));
    }
    yaml.push_str("    bot_events:\n");
    yaml.push_str("      - app_mention\n");
    yaml.push_str("      - message.im\n");
    yaml.push_str("      - message.channels\n");
    yaml.push_str("      - message.groups\n");
    yaml.push_str("  interactivity:\n");
    yaml.push_str("    is_enabled: true\n");
    if use_https_events {
        yaml.push_str(&format!(
            "    request_url: {base_trimmed}/webhooks/slack/interactions\n"
        ));
    }
    yaml.push_str("  org_deploy_enabled: false\n");
    yaml.push_str(&format!(
        "  socket_mode_enabled: {}\n",
        if use_socket_mode { "true" } else { "false" }
    ));
    yaml.push_str("  token_rotation_enabled: false\n");
    yaml
}

pub(super) fn build_a1_bidirectional_summary(
    headers: &HeaderMap,
    saved_kv: Option<&Value>,
    workspace_root: Option<&Path>,
) -> Value {
    let fdai_dir = workspace_root.map(|r| r.join(".fdai"));
    let runtime_env = fdai_dir.as_ref().map(|d| d.join("local-runtime.env"));
    let edge_env = fdai_dir.as_ref().map(|d| d.join("local-channel-edge.env"));

    let lookup_local = |key: &str| -> Option<String> {
        if let Ok(v) = fdai_contracts::runtime_settings::var(key) {
            let t = v.trim();
            if !t.is_empty() {
                return Some(t.to_string());
            }
        }
        if let Some(ref p) = runtime_env {
            if let Some(v) = parse_env_file_value(p, key) {
                return Some(v);
            }
        }
        if let Some(ref p) = edge_env {
            if let Some(v) = parse_env_file_value(p, key) {
                return Some(v);
            }
        }
        None
    };

    let bot_token_val = lookup_local("FDAI_SLACK_BOT_TOKEN").filter(|v| v.starts_with("xoxb-"));
    let bot_token_configured = bot_token_val.is_some();
    let bot_token_masked = bot_token_val.as_deref().map(mask_slack_secret_token);
    let signing_secret_configured = lookup_local("FDAI_SLACK_SIGNING_SECRET").is_some();
    let app_token_val = lookup_local("FDAI_SLACK_APP_TOKEN").filter(|v| v.starts_with("xapp-"));
    let app_token_configured = app_token_val.is_some();
    let app_token_masked = app_token_val.as_deref().map(mask_slack_secret_token);
    let detected_team_id = lookup_local("FDAI_SLACK_TEAM_ID").filter(|s| is_valid_slack_team_id(s));
    let team_id_configured = detected_team_id.is_some();
    let principal_map_count = lookup_local("FDAI_SLACK_PRINCIPAL_MAP_JSON")
        .map_or(0, |raw| count_principal_map_entries(&raw));
    let principal_map_configured = principal_map_count > 0;

    let xapp_embedded_app_id = app_token_val
        .as_deref()
        .and_then(extract_app_id_from_xapp_token);
    let saved_app_id = saved_kv
        .and_then(|v| v.get("slack_app_id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| is_valid_slack_app_id(s))
        .map(ToString::to_string);
    let detected_app_id = saved_app_id
        .or_else(|| lookup_local("FDAI_SLACK_APP_ID"))
        .or_else(|| {
            fdai_dir
                .as_ref()
                .and_then(|d| std::fs::read_to_string(d.join("slack-app-id")).ok())
                .map(|s| s.trim().to_string())
        })
        .filter(|s| is_valid_slack_app_id(s))
        .or_else(|| xapp_embedded_app_id.clone());
    let app_id_mismatch = detected_app_id
        .as_deref()
        .zip(xapp_embedded_app_id.as_deref())
        .is_some_and(|(a, b)| a != b);
    let (socket_mode_url, app_level_tokens_url, oauth_tokens_url) =
        build_slack_app_settings_urls(detected_team_id.as_deref(), detected_app_id.as_deref());

    let saved_channel_id = saved_kv
        .and_then(|v| v.get("slack_approval_channel_id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| is_valid_slack_channel_id(s))
        .map(ToString::to_string);
    let detected_channel_id = saved_channel_id
        .or_else(|| lookup_local("FDAI_SLACK_APPROVAL_CHANNEL_ID"))
        .or_else(|| lookup_local("FDAI_SLACK_OPS_CHANNEL_ID"))
        .or_else(|| {
            fdai_dir
                .as_ref()
                .and_then(|d| std::fs::read_to_string(d.join("slack-public-channel")).ok())
                .map(|s| s.trim().to_string())
        })
        .or_else(|| {
            fdai_dir
                .as_ref()
                .and_then(|d| std::fs::read_to_string(d.join("slack-test-channel")).ok())
                .map(|s| s.trim().to_string())
        })
        .filter(|s| is_valid_slack_channel_id(s));

    let saved_provider = saved_kv
        .and_then(|v| v.get("provider"))
        .and_then(Value::as_str)
        .map(str::trim);
    let active_provider = match saved_provider {
        Some("slack") => "slack",
        Some("teams") => "teams",
        _ => {
            if bot_token_configured && signing_secret_configured {
                "slack"
            } else {
                "teams"
            }
        }
    };

    let (_, redirect_uri, _, _, https_redirect_ready) = resolve_slack_oauth_state(headers, None);
    let https_base = redirect_uri
        .as_deref()
        .and_then(|u| u.strip_suffix(SLACK_OAUTH_CALLBACK_PATH))
        .filter(|s| is_safe_https_oauth_redirect_uri(s));

    let saved_mode = saved_kv
        .and_then(|v| v.get("slack_inbound_mode"))
        .and_then(Value::as_str)
        .map(str::trim);
    let slack_inbound_mode = match saved_mode {
        Some("https_events") => "https_events",
        Some("console_handoff") => "console_handoff",
        Some("socket_mode") => "socket_mode",
        _ => {
            if https_redirect_ready {
                "https_events"
            } else {
                "socket_mode"
            }
        }
    };

    let app_display_name = sanitize_manifest_app_name(
        saved_kv
            .and_then(|v| v.get("app_display_name"))
            .and_then(Value::as_str)
            .or(Some("FDAI Operations")),
    );

    let manifest_yaml =
        build_slack_bidirectional_manifest_yaml(&app_display_name, slack_inbound_mode, https_base);
    let manifest_create_url = build_slack_manifest_create_url(&manifest_yaml);

    let socket_mode_ready = bot_token_configured && app_token_configured;
    let https_events_ready =
        bot_token_configured && signing_secret_configured && https_redirect_ready;
    let console_handoff_ready = bot_token_configured && detected_channel_id.is_some();
    let a3_chat_ready = socket_mode_ready || https_events_ready;
    let a1_approval_ready =
        bot_token_configured && signing_secret_configured && principal_map_configured;

    let teams_summary = build_teams_summary(saved_kv, workspace_root);
    json!({
        "active_provider": active_provider,
        "mutual_exclusion_enforced": true,
        "magic_link_approval_prohibited": true,
        "secrets_exposed": false,
        "teams": teams_summary,
        "telegram": build_telegram_summary(saved_kv, workspace_root),
        "slack": {
            "team_id": detected_team_id,
            "app_id": detected_app_id,
            "xapp_embedded_app_id": xapp_embedded_app_id,
            "app_id_mismatch": app_id_mismatch,
            "app_display_name": app_display_name,
            "inbound_mode": slack_inbound_mode,
            "bot_token_configured": bot_token_configured,
            "bot_token_masked": bot_token_masked,
            "signing_secret_configured": signing_secret_configured,
            "app_token_configured": app_token_configured,
            "app_token_masked": app_token_masked,
            "team_id_configured": team_id_configured,
            "principal_map_configured": principal_map_configured,
            "principal_map_count": principal_map_count,
            "channel_id": detected_channel_id,
            "channel_url": build_slack_channel_url(detected_team_id.as_deref(), detected_channel_id.as_deref()),
            "socket_mode_url": socket_mode_url,
            "app_level_tokens_url": app_level_tokens_url,
            "oauth_tokens_url": oauth_tokens_url,
            "https_events_available": https_base.is_some(),
            "socket_mode_ready": socket_mode_ready,
            "https_events_ready": https_events_ready,
            "console_handoff_ready": console_handoff_ready,
            "a3_chat_ready": a3_chat_ready,
            "a1_approval_ready": a1_approval_ready,
            "supported_tiers": ["a1_hil_approval", "a2_operational_alert", "a3_chat_command", "a4_digest"],
            "manifest_yaml": manifest_yaml,
            "manifest_create_url": manifest_create_url
        }
    })
}

pub(super) async fn api_settings_a1_channel_get(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let saved_kv = if state.db.is_configured() {
        repos::settings::fetch_kv_exact(&state.db, A1_BIDIRECTIONAL_KV_KEY)
            .await
            .ok()
            .flatten()
            .map(|(v, _)| v)
    } else {
        None
    };
    let root_opt = if state.db.is_configured() {
        Some(state.workspace_root.as_path())
    } else {
        None
    };
    let mut summary = build_a1_bidirectional_summary(&headers, saved_kv.as_ref(), root_opt);
    enrich_a1_bidirectional_live(&mut summary, &state, &headers, root_opt).await;
    settings_json_response(
        StatusCode::OK,
        json!({
            "source": if saved_kv.is_some() { "postgres-direct" } else { "console-v1-rust" },
            "domain": "settings",
            "panel": "settings-integrations",
            "measurement_status": "measured",
            "measurement_state": "measured",
            "secrets_exposed": false,
            "db_writes_allowed": state.db.settings_mutations_allowed(),
            "a1_bidirectional": summary
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct A1ChannelPatchRequest {
    pub(super) provider: Option<String>,
    pub(super) slack_inbound_mode: Option<String>,
    pub(super) slack_approval_channel_id: Option<String>,
    pub(super) slack_app_id: Option<String>,
    pub(super) app_display_name: Option<String>,
}

pub(super) async fn api_settings_a1_channel_patch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<A1ChannelPatchRequest>,
) -> Response {
    let verified_actor = match verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await {
        Ok(actor) => actor,
        Err((status, code)) => {
            return settings_auth_error_response("settings-integrations", status, code);
        }
    };
    if req.provider.is_none()
        && req.slack_inbound_mode.is_none()
        && req.slack_approval_channel_id.is_none()
        && req.slack_app_id.is_none()
        && req.app_display_name.is_none()
    {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "empty_a1_channel_patch",
                "message": "Provide at least one non-secret A1/A3 bidirectional channel setting."
            }),
        );
    }

    let existing = if state.db.is_configured() {
        repos::settings::fetch_kv_exact(&state.db, A1_BIDIRECTIONAL_KV_KEY)
            .await
            .ok()
            .flatten()
            .map(|(v, _)| v)
    } else {
        None
    };

    let provider = match req.provider.as_deref().map(str::trim) {
        Some("teams") => "teams",
        Some("slack") => "slack",
        Some(_) => {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_a1_provider",
                    "message": "provider must be 'teams' or 'slack' (mutual exclusion enforced)."
                }),
            );
        }
        None => existing
            .as_ref()
            .and_then(|v| v.get("provider"))
            .and_then(Value::as_str)
            .unwrap_or("teams"),
    };

    let slack_inbound_mode = match req.slack_inbound_mode.as_deref().map(str::trim) {
        Some("socket_mode") => "socket_mode",
        Some("https_events") => "https_events",
        Some("console_handoff") => "console_handoff",
        Some(_) => {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_slack_inbound_mode",
                    "message": "slack_inbound_mode must be 'socket_mode', 'https_events', or 'console_handoff'."
                }),
            );
        }
        None => existing
            .as_ref()
            .and_then(|v| v.get("slack_inbound_mode"))
            .and_then(Value::as_str)
            .unwrap_or("socket_mode"),
    };

    let slack_approval_channel_id = match req.slack_approval_channel_id.as_deref().map(str::trim) {
        Some("") => None,
        Some(ch) => {
            if !is_valid_slack_channel_id(ch) {
                return settings_json_response(
                    StatusCode::BAD_REQUEST,
                    json!({
                        "error": "invalid_slack_channel_id",
                        "message": "slack_approval_channel_id must match ^[CDG][A-Z0-9]{8,14}$."
                    }),
                );
            }
            Some(ch.to_string())
        }
        None => existing
            .as_ref()
            .and_then(|v| v.get("slack_approval_channel_id"))
            .and_then(Value::as_str)
            .map(ToString::to_string),
    };

    let slack_app_id = match req.slack_app_id.as_deref().map(str::trim) {
        Some("") => None,
        Some(id) => {
            if !is_valid_slack_app_id(id) {
                return settings_json_response(
                    StatusCode::BAD_REQUEST,
                    json!({
                        "error": "invalid_slack_app_id",
                        "message": "slack_app_id must match ^A[A-Z0-9]{7,15}$."
                    }),
                );
            }
            Some(id.to_string())
        }
        None => existing
            .as_ref()
            .and_then(|v| v.get("slack_app_id"))
            .and_then(Value::as_str)
            .map(ToString::to_string),
    };

    let app_display_name =
        sanitize_manifest_app_name(req.app_display_name.as_deref().or_else(|| {
            existing
                .as_ref()
                .and_then(|v| v.get("app_display_name"))
                .and_then(Value::as_str)
        }));

    // The record also holds what the Teams and Telegram forms saved.
    let mut normalized = existing
        .clone()
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    for (key, value) in [
        ("provider", json!(provider)),
        ("slack_inbound_mode", json!(slack_inbound_mode)),
        ("slack_approval_channel_id", json!(slack_approval_channel_id)),
        ("slack_app_id", json!(slack_app_id)),
        ("app_display_name", json!(app_display_name)),
        ("secrets_exposed", json!(false)),
        ("execution_authority", json!(false)),
    ] {
        normalized[key] = value;
    }

    let root_opt = if state.db.is_configured() {
        Some(state.workspace_root.as_path())
    } else {
        None
    };

    if state.db.settings_mutations_allowed() {
        let idem = extract_idempotency_key(&headers, "settings-a1-channel-patch");
        match state
            .db
            .execute_audited_kv_mutation(
                A1_BIDIRECTIONAL_KV_KEY,
                &normalized.to_string(),
                &verified_actor,
                "settings.integrations.a1_channel.patch",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                let mut summary =
                    build_a1_bidirectional_summary(&headers, Some(&normalized), root_opt);
                enrich_a1_bidirectional_live(&mut summary, &state, &headers, root_opt).await;
                return settings_json_response(
                    StatusCode::OK,
                    json!({
                        "source": "postgres-direct",
                        "domain": "settings",
                        "panel": "settings-integrations",
                        "measurement_status": "measured",
                        "measurement_state": "measured",
                        "validated": true,
                        "persisted": true,
                        "secrets_exposed": false,
                        "db_receipt": receipt,
                        "a1_bidirectional": summary
                    }),
                );
            }
            Err(err_code) => {
                return settings_persistence_failure("settings-integrations", &err_code)
            }
        }
    }

    let mut summary = build_a1_bidirectional_summary(&headers, Some(&normalized), root_opt);
    enrich_a1_bidirectional_live(&mut summary, &state, &headers, root_opt).await;
    settings_json_response(
        StatusCode::OK,
        json!({
            "source": if state.db.is_configured() { "postgres-direct" } else { "console-v1-rust" },
            "domain": "settings",
            "panel": "settings-integrations",
            "measurement_status": if state.db.is_configured() { "measured" } else { "not-measured" },
            "measurement_state": if state.db.is_configured() { "measured" } else { "not-measured" },
            "validated": true,
            "persisted": false,
            "secrets_exposed": false,
            "reason": if state.db.is_configured() {
                "db_writes_disabled_readonly_mode"
            } else {
                "operator-service offline or unauthenticated"
            },
            "a1_bidirectional": summary
        }),
    )
}
