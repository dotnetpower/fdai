//! SRP submodule `part5b_slack_direct_tokens`: Write-only direct Slack token
//! ingestion (`xapp-`, `xoxb-`, Signing Secret) into `.fdai/local-channel-edge.env`
//! with strict validation, Unix `0600` atomic rename, and zero secret echo.
//!
//! Security boundary invariants:
//! - Write-only: raw token values are NEVER returned in responses, logs, or KV storage.
//! - Requires `state.db.settings_mutations_allowed() == true` (`403 Forbidden` otherwise).
//! - Rejects control chars, quotes, shell metacharacters (`$`, `` ` ``, `\`), and wrong prefixes.
//! - Preserves unrelated lines/comments in `.fdai/local-channel-edge.env` atomically.

#[allow(unused_imports)]
use super::*;

use fdai_http_runtime::http_body_util::{Full as HrFull, Limited as HrLimited};
use fdai_http_runtime::hyper::{body::Bytes as HrBytes, Method as HrMethod, Request as HrRequest};
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::{
    client::legacy::Client as HrClient, rt::TokioExecutor as HrTokioExecutor,
};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

pub(super) fn is_valid_slack_app_id(raw: &str) -> bool {
    let t = raw.trim();
    t.len() >= 8
        && t.len() <= 16
        && t.starts_with('A')
        && t.chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

pub(super) fn is_valid_slack_team_id(raw: &str) -> bool {
    let t = raw.trim();
    t.len() >= 8
        && t.len() <= 16
        && t.starts_with('T')
        && t.chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

pub(super) fn mask_slack_secret_token(raw: &str) -> String {
    let t = raw.trim();
    if t.len() < 12 {
        return String::from("****");
    }
    let prefix: String = t.chars().take(6).collect();
    let suffix: String = t
        .chars()
        .rev()
        .take(4)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    format!("{prefix}****...{suffix}")
}

/// Builds a direct Slack channel deep-link (`https://app.slack.com/client/{team_id}/{channel_id}`)
/// only when both `team_id` and `channel_id` pass strict Slack ID validation.
#[must_use]
pub(super) fn build_slack_channel_url(
    team_id: Option<&str>,
    channel_id: Option<&str>,
) -> Option<String> {
    let valid_team = team_id.map(str::trim).filter(|s| is_valid_slack_team_id(s))?;
    let valid_ch = channel_id
        .map(str::trim)
        .filter(|s| is_valid_slack_channel_id(s))?;
    Some(format!("https://app.slack.com/client/{valid_team}/{valid_ch}"))
}

/// Normalizes server-generated masked Slack Bot API display labels
/// (`"https://slack.com/api/chat.postMessage (channel: ... · token masked)"`) back to the
/// canonical HTTPS endpoint before SSRF/URL validation. All other inputs pass through unchanged
/// so `is_safe_webhook_url` remains strictly fail-closed.
#[must_use]
pub(super) fn normalize_test_webhook_url(raw: &str) -> &str {
    let trimmed = raw.trim();
    const SLACK_POST_MSG: &str = "https://slack.com/api/chat.postMessage";
    if let Some(rest) = trimmed.strip_prefix(SLACK_POST_MSG) {
        let rest_t = rest.trim_start();
        if rest_t.starts_with("(channel:") && rest_t.ends_with(')') && !rest_t.contains("://") {
            return SLACK_POST_MSG;
        }
    }
    trimmed
}

/// Extracts the non-secret Slack App ID (`A...`) embedded inside an App-Level Token
/// (`xapp-<version>-<APP_ID>-...`).
#[must_use]
pub(super) fn extract_app_id_from_xapp_token(raw: &str) -> Option<String> {
    let t = raw.trim();
    if !t.starts_with("xapp-") {
        return None;
    }
    let candidate = t.split('-').nth(2)?;
    if is_valid_slack_app_id(candidate) {
        Some(candidate.to_string())
    } else {
        None
    }
}

/// Computes missing required (chat/mention) and optional (channel name/dropdown/auto-join/self-map)
/// Slack Bot OAuth scopes from the `x-oauth-scopes` response header.
#[must_use]
pub(super) fn compute_missing_slack_scopes(granted: &[String]) -> (Vec<String>, Vec<String>) {
    const REQUIRED: &[&str] = &["chat:write", "app_mentions:read"];
    const OPTIONAL: &[&str] = &["channels:read", "groups:read", "channels:join", "users:read.email"];
    let missing_req = REQUIRED
        .iter()
        .filter(|s| !granted.iter().any(|g| g == *s))
        .map(|s| (*s).to_string())
        .collect();
    let missing_opt = OPTIONAL
        .iter()
        .filter(|s| !granted.iter().any(|g| g == *s))
        .map(|s| (*s).to_string())
        .collect();
    (missing_req, missing_opt)
}

#[derive(Clone, Debug, Default)]
pub(super) struct SlackLiveChannelMeta {
    pub(super) channel_name: Option<String>,
    pub(super) channel_is_private: Option<bool>,
    pub(super) team_id: Option<String>,
    pub(super) team_name: Option<String>,
    pub(super) bot_user_name: Option<String>,
    pub(super) granted_scopes: Vec<String>,
    pub(super) missing_required_scopes: Vec<String>,
    pub(super) missing_optional_scopes: Vec<String>,
    pub(super) lookup_status: String,
    pub(super) lookup_error: Option<String>,
}

const SLACK_META_CACHE_TTL_SECS: u64 = 60;
const SLACK_META_CACHE_MAX_ENTRIES: usize = 32;
const SLACK_META_HTTP_TIMEOUT_MS: u64 = 2000;
const SLACK_META_MAX_BODY_BYTES: usize = 64 * 1024;

static SLACK_CHANNEL_META_CACHE: OnceLock<Mutex<HashMap<String, (Instant, SlackLiveChannelMeta)>>> =
    OnceLock::new();

fn slack_meta_cache() -> &'static Mutex<HashMap<String, (Instant, SlackLiveChannelMeta)>> {
    SLACK_CHANNEL_META_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn sanitize_slack_display_name(raw: &str, max_len: usize) -> Option<String> {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(max_len)
        .collect();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

fn token_cache_fingerprint(token: &str) -> String {
    let masked = mask_slack_secret_token(token);
    format!("{}:{}", token.len(), masked)
}

pub(super) fn lookup_local_slack_bot_token(workspace_root: Option<&Path>) -> Option<String> {
    if let Ok(v) = std::env::var("FDAI_SLACK_BOT_TOKEN") {
        let t = v.trim();
        if t.starts_with("xoxb-") {
            return Some(t.to_string());
        }
    }
    if let Some(root) = workspace_root {
        let fdai_dir = root.join(".fdai");
        for file_name in ["local-runtime.env", "local-channel-edge.env"] {
            if let Some(val) = parse_env_file_value(&fdai_dir.join(file_name), "FDAI_SLACK_BOT_TOKEN")
            {
                if val.starts_with("xoxb-") {
                    return Some(val);
                }
            }
        }
    }
    None
}

async fn fetch_slack_web_api_with_scopes(
    url: &str,
    bot_token: &str,
) -> Result<(Value, Vec<String>), String> {
    if cfg!(test) {
        return Err(String::from("slack_live_lookup_skipped_in_unit_test"));
    }
    if !url.starts_with("https://slack.com/api/") || has_control_chars(url) {
        return Err(String::from("slack_api_host_not_allowlisted"));
    }
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_only()
        .enable_http1()
        .build();
    let client: HrClient<_, HrFull<HrBytes>> = HrClient::builder(HrTokioExecutor::new()).build(https);
    let auth_header = format!("Bearer {}", bot_token.trim());
    let req = HrRequest::builder()
        .method(HrMethod::GET)
        .uri(url)
        .header("authorization", auth_header)
        .header("accept", "application/json")
        .header("user-agent", "fdai-console-slack-meta/1.0")
        .body(HrFull::new(HrBytes::new()))
        .map_err(|_| String::from("slack_req_build_failed"))?;
    let resp = timeout(
        Duration::from_millis(SLACK_META_HTTP_TIMEOUT_MS),
        client.request(req),
    )
    .await
    .map_err(|_| String::from("slack_request_timeout"))?
    .map_err(|_| String::from("slack_transport_error"))?;
    if resp.status().is_redirection() {
        return Err(String::from("slack_redirect_blocked"));
    }
    if !resp.status().is_success() {
        return Err(format!("slack_http_status_{}", resp.status().as_u16()));
    }
    let scopes: Vec<String> = resp
        .headers()
        .get("x-oauth-scopes")
        .and_then(|v| v.to_str().ok())
        .map(|s| {
            s.split(',')
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default();
    let limited = HrLimited::new(resp.into_body(), SLACK_META_MAX_BODY_BYTES);
    let collected = timeout(
        Duration::from_millis(SLACK_META_HTTP_TIMEOUT_MS),
        limited.collect(),
    )
    .await
    .map_err(|_| String::from("slack_body_timeout"))?
    .map_err(|_| String::from("slack_body_read_failed"))?;
    let body = serde_json::from_slice::<Value>(&collected.to_bytes())
        .map_err(|_| String::from("slack_invalid_json"))?;
    Ok((body, scopes))
}

async fn fetch_slack_web_api_json(url: &str, bot_token: &str) -> Result<Value, String> {
    fetch_slack_web_api_with_scopes(url, bot_token)
        .await
        .map(|(v, _)| v)
}

async fn post_slack_web_api_json(
    url: &str,
    bot_token: &str,
    payload: &Value,
) -> Result<Value, String> {
    if cfg!(test) {
        return Err(String::from("slack_live_lookup_skipped_in_unit_test"));
    }
    if !url.starts_with("https://slack.com/api/") || has_control_chars(url) {
        return Err(String::from("slack_api_host_not_allowlisted"));
    }
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_only()
        .enable_http1()
        .build();
    let client: HrClient<_, HrFull<HrBytes>> = HrClient::builder(HrTokioExecutor::new()).build(https);
    let auth_header = format!("Bearer {}", bot_token.trim());
    let req = HrRequest::builder()
        .method(HrMethod::POST)
        .uri(url)
        .header("authorization", auth_header)
        .header("content-type", "application/json; charset=utf-8")
        .header("accept", "application/json")
        .header("user-agent", "fdai-console-slack-meta/1.0")
        .body(HrFull::new(HrBytes::from(payload.to_string())))
        .map_err(|_| String::from("slack_req_build_failed"))?;
    let resp = timeout(
        Duration::from_millis(SLACK_META_HTTP_TIMEOUT_MS),
        client.request(req),
    )
    .await
    .map_err(|_| String::from("slack_request_timeout"))?
    .map_err(|_| String::from("slack_transport_error"))?;
    if resp.status().is_redirection() {
        return Err(String::from("slack_redirect_blocked"));
    }
    if !resp.status().is_success() {
        return Err(format!("slack_http_status_{}", resp.status().as_u16()));
    }
    let limited = HrLimited::new(resp.into_body(), SLACK_META_MAX_BODY_BYTES);
    let collected = timeout(
        Duration::from_millis(SLACK_META_HTTP_TIMEOUT_MS),
        limited.collect(),
    )
    .await
    .map_err(|_| String::from("slack_body_timeout"))?
    .map_err(|_| String::from("slack_body_read_failed"))?;
    serde_json::from_slice::<Value>(&collected.to_bytes())
        .map_err(|_| String::from("slack_invalid_json"))
}

pub(super) async fn lookup_slack_live_channel_meta(
    bot_token: Option<&str>,
    channel_id: Option<&str>,
    known_team_id: Option<&str>,
) -> SlackLiveChannelMeta {
    let Some(tok) = bot_token.map(str::trim).filter(|t| t.starts_with("xoxb-")) else {
        return SlackLiveChannelMeta {
            lookup_status: String::from("unconfigured"),
            ..SlackLiveChannelMeta::default()
        };
    };
    let valid_ch = channel_id
        .map(str::trim)
        .filter(|s| is_valid_slack_channel_id(s));
    let cache_key = format!(
        "{}:{}",
        token_cache_fingerprint(tok),
        valid_ch.unwrap_or("none")
    );
    if let Ok(guard) = slack_meta_cache().lock() {
        if let Some((stored_at, cached)) = guard.get(&cache_key) {
            if stored_at.elapsed() < Duration::from_secs(SLACK_META_CACHE_TTL_SECS) {
                return cached.clone();
            }
        }
    }

    let info_fut = async {
        match valid_ch {
            Some(cid) => {
                let url = format!("https://slack.com/api/conversations.info?channel={cid}");
                Some(fetch_slack_web_api_json(&url, tok).await)
            }
            None => None,
        }
    };
    let auth_fut = fetch_slack_web_api_with_scopes("https://slack.com/api/auth.test", tok);
    let (info_res, auth_res) = tokio::join!(info_fut, auth_fut);

    let mut meta = SlackLiveChannelMeta {
        team_id: known_team_id
            .map(str::trim)
            .filter(|s| is_valid_slack_team_id(s))
            .map(ToString::to_string),
        lookup_status: String::from("unreachable"),
        ..SlackLiveChannelMeta::default()
    };

    if let Ok((auth_json, scopes)) = auth_res {
        if !scopes.is_empty() {
            let (miss_req, miss_opt) = compute_missing_slack_scopes(&scopes);
            meta.granted_scopes = scopes;
            meta.missing_required_scopes = miss_req;
            meta.missing_optional_scopes = miss_opt;
        }
        if auth_json.get("ok").and_then(Value::as_bool) == Some(true) {
            if meta.team_id.is_none() {
                meta.team_id = auth_json
                    .get("team_id")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| is_valid_slack_team_id(s))
                    .map(ToString::to_string);
            }
            meta.team_name = auth_json
                .get("team")
                .and_then(Value::as_str)
                .and_then(|s| sanitize_slack_display_name(s, 80));
            meta.bot_user_name = auth_json
                .get("user")
                .and_then(Value::as_str)
                .and_then(|s| sanitize_slack_display_name(s, 64));
        } else if let Some(err) = auth_json.get("error").and_then(Value::as_str) {
            meta.lookup_status = String::from("auth_failed");
            meta.lookup_error = sanitize_slack_display_name(err, 64);
        }
    }

    match info_res {
        Some(Ok(info_json)) => {
            if info_json.get("ok").and_then(Value::as_bool) == Some(true) {
                meta.channel_name = info_json
                    .pointer("/channel/name")
                    .and_then(Value::as_str)
                    .and_then(|s| sanitize_slack_display_name(s, 80));
                meta.channel_is_private = info_json
                    .pointer("/channel/is_private")
                    .and_then(Value::as_bool);
                meta.lookup_status = if meta.channel_name.is_some() {
                    String::from("resolved")
                } else {
                    String::from("not_found")
                };
                meta.lookup_error = None;
            } else {
                let err_code = info_json
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown_error");
                meta.lookup_status = match err_code {
                    "missing_scope" => String::from("missing_scope"),
                    "channel_not_found" => String::from("not_found"),
                    "invalid_auth" | "token_revoked" | "not_authed" | "account_inactive" => {
                        String::from("auth_failed")
                    }
                    _ => String::from("unreachable"),
                };
                meta.lookup_error = sanitize_slack_display_name(err_code, 64);
            }
        }
        Some(Err(err)) => {
            if meta.lookup_status != "auth_failed" {
                meta.lookup_status = String::from("unreachable");
                meta.lookup_error = sanitize_slack_display_name(&err, 64);
            }
        }
        None => {
            if meta.team_name.is_some() {
                meta.lookup_status = String::from("resolved");
            }
        }
    }

    if let Ok(mut guard) = slack_meta_cache().lock() {
        if guard.len() >= SLACK_META_CACHE_MAX_ENTRIES {
            guard.retain(|_, (ts, _)| ts.elapsed() < Duration::from_secs(SLACK_META_CACHE_TTL_SECS));
            if guard.len() >= SLACK_META_CACHE_MAX_ENTRIES {
                guard.clear();
            }
        }
        guard.insert(cache_key, (Instant::now(), meta.clone()));
    }
    meta
}

pub(super) async fn enrich_a1_bidirectional_live(
    summary: &mut Value,
    state: &AppState,
    headers: &HeaderMap,
    workspace_root: Option<&Path>,
) {
    let Some(sl) = summary.get("slack").cloned() else {
        return;
    };
    let bot_configured = sl
        .get("bot_token_configured")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let inbound_mode = sl
        .get("inbound_mode")
        .and_then(Value::as_str)
        .unwrap_or("socket_mode")
        .to_string();
    let known_team_id = sl
        .get("team_id")
        .and_then(Value::as_str)
        .map(ToString::to_string);
    let known_app_id = sl
        .get("app_id")
        .and_then(Value::as_str)
        .map(ToString::to_string);
    let known_channel_id = sl
        .get("channel_id")
        .and_then(Value::as_str)
        .map(ToString::to_string);

    let bot_tok = if bot_configured {
        lookup_local_slack_bot_token(workspace_root)
    } else {
        None
    };
    let auth = extract_auth(headers);

    let (meta, op_res) = tokio::join!(
        lookup_slack_live_channel_meta(
            bot_tok.as_deref(),
            known_channel_id.as_deref(),
            known_team_id.as_deref(),
        ),
        state
            .upstream
            .get_json("/runtime/integrations/slack/status", auth),
    );

    let op_reachable = op_res.reachable && op_res.status == 200;
    let op_payload = op_res.payload.as_ref();
    let socket_mode_connected = if op_reachable {
        op_payload
            .and_then(|p| p.get("socket_mode_connected"))
            .and_then(Value::as_bool)
    } else {
        None
    };
    let recent_chat_turns = op_payload
        .and_then(|p| p.get("recent_chat_turns_count"))
        .and_then(Value::as_u64);
    let recent_a1_decisions = op_payload
        .and_then(|p| p.get("recent_a1_decisions_count"))
        .and_then(Value::as_u64);

    let live_connection_state = if !bot_configured {
        "unconfigured"
    } else if !op_reachable {
        "operator_offline"
    } else if inbound_mode == "socket_mode" {
        if socket_mode_connected == Some(true) {
            "connected"
        } else {
            "socket_disconnected"
        }
    } else {
        "configured_only"
    };

    let eff_team_id = known_team_id.or_else(|| meta.team_id.clone());
    let channel_url = build_slack_channel_url(eff_team_id.as_deref(), known_channel_id.as_deref());

    if let Some(sl_obj) = summary.get_mut("slack").and_then(Value::as_object_mut) {
        if let Some(ref tid) = eff_team_id {
            sl_obj.insert("team_id".to_string(), json!(tid));
            sl_obj.insert("team_id_configured".to_string(), json!(true));
            let (sm_url, app_url, oauth_url) =
                build_slack_app_settings_urls(Some(tid.as_str()), known_app_id.as_deref());
            sl_obj.insert("socket_mode_url".to_string(), json!(sm_url));
            sl_obj.insert("app_level_tokens_url".to_string(), json!(app_url));
            sl_obj.insert("oauth_tokens_url".to_string(), json!(oauth_url));
        }
        sl_obj.insert("team_name".to_string(), json!(meta.team_name));
        sl_obj.insert("bot_user_name".to_string(), json!(meta.bot_user_name));
        sl_obj.insert("channel_name".to_string(), json!(meta.channel_name));
        sl_obj.insert(
            "channel_is_private".to_string(),
            json!(meta.channel_is_private),
        );
        sl_obj.insert("channel_url".to_string(), json!(channel_url));
        sl_obj.insert(
            "channel_lookup_status".to_string(),
            json!(meta.lookup_status),
        );
        sl_obj.insert("channel_lookup_error".to_string(), json!(meta.lookup_error));
        sl_obj.insert("granted_scopes".to_string(), json!(meta.granted_scopes));
        sl_obj.insert(
            "missing_required_scopes".to_string(),
            json!(meta.missing_required_scopes),
        );
        sl_obj.insert(
            "missing_optional_scopes".to_string(),
            json!(meta.missing_optional_scopes),
        );
        sl_obj.insert(
            "gateway_status".to_string(),
            json!({
                "operator_service_reachable": op_reachable,
                "socket_mode_connected": socket_mode_connected,
                "live_connection_state": live_connection_state,
                "recent_chat_turns_count": recent_chat_turns,
                "recent_a1_decisions_count": recent_a1_decisions
            }),
        );
    }
}

/// Builds Slack App settings URLs while preventing legacy 404 `/apps/{app_id}/socket-mode` URLs.
pub(super) fn build_slack_app_settings_urls(
    team_id: Option<&str>,
    app_id: Option<&str>,
) -> (String, String, String) {
    let valid_team = team_id.map(str::trim).filter(|s| is_valid_slack_team_id(s));
    let valid_app = app_id.map(str::trim).filter(|s| is_valid_slack_app_id(s));
    match (valid_team, valid_app) {
        (Some(tid), Some(aid)) => (
            format!("https://app.slack.com/app-settings/{tid}/{aid}/socket-mode"),
            format!("https://app.slack.com/app-settings/{tid}/{aid}/general"),
            format!("https://app.slack.com/app-settings/{tid}/{aid}/oauth"),
        ),
        (None, Some(aid)) => (
            // Avoid 404 on legacy api.slack.com/apps/{aid}/socket-mode; /general redirects cleanly.
            format!("https://api.slack.com/apps/{aid}/general"),
            format!("https://api.slack.com/apps/{aid}/general"),
            format!("https://api.slack.com/apps/{aid}/oauth"),
        ),
        _ => {
            let base = String::from("https://api.slack.com/apps");
            (base.clone(), base.clone(), base)
        }
    }
}

fn strip_env_assignment_prefix<'a>(raw: &'a str, env_key: &str) -> &'a str {
    let mut s = raw.trim();
    if let Some(rest) = s.strip_prefix("export ") {
        s = rest.trim();
    }
    if let Some((k, v)) = s.split_once('=') {
        if k.trim().eq_ignore_ascii_case(env_key) {
            s = v.trim();
        }
    }
    s.trim_matches(|c| c == '"' || c == '\'').trim()
}

fn is_safe_env_secret_chars(s: &str) -> bool {
    s.bytes()
        .all(|b| (0x21..=0x7E).contains(&b) && !matches!(b, b'"' | b'\'' | b'$' | b'`' | b'\\'))
}

/// The file is also sourced by a shell. The identity map holds quotes, which leave its text unquoted
/// there, so a value with quotes may contain only characters that no shell acts on.
fn is_safe_env_file_value(value: &str) -> bool {
    if value.contains('"') {
        value
            .bytes()
            .all(|b| is_principal_id_byte(b) || matches!(b, b'"' | b'{' | b'}' | b','))
    } else {
        is_safe_env_secret_chars(value)
    }
}

const fn is_principal_id_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'@' | b':' | b'+')
}

pub(super) fn normalize_and_validate_slack_app_token(raw: &str) -> Result<String, &'static str> {
    let cleaned = strip_env_assignment_prefix(raw, "FDAI_SLACK_APP_TOKEN");
    if cleaned.len() < 20 || cleaned.len() > 256 {
        return Err("app_token must be between 20 and 256 characters");
    }
    if !cleaned.starts_with("xapp-") {
        return Err("app_token must start with 'xapp-' (Socket Mode App-Level Token)");
    }
    if !is_safe_env_secret_chars(cleaned) {
        return Err("app_token contains forbidden whitespace, control, or shell characters");
    }
    Ok(cleaned.to_string())
}

pub(super) fn normalize_and_validate_slack_bot_token(raw: &str) -> Result<String, &'static str> {
    let cleaned = strip_env_assignment_prefix(raw, "FDAI_SLACK_BOT_TOKEN");
    if cleaned.len() < 20 || cleaned.len() > 256 {
        return Err("bot_token must be between 20 and 256 characters");
    }
    if !cleaned.starts_with("xoxb-") {
        return Err("bot_token must start with 'xoxb-' (Bot User OAuth Token)");
    }
    if !is_safe_env_secret_chars(cleaned) {
        return Err("bot_token contains forbidden whitespace, control, or shell characters");
    }
    Ok(cleaned.to_string())
}

pub(super) fn normalize_and_validate_slack_signing_secret(
    raw: &str,
) -> Result<String, &'static str> {
    let cleaned = strip_env_assignment_prefix(raw, "FDAI_SLACK_SIGNING_SECRET");
    if cleaned.len() < 16 || cleaned.len() > 128 {
        return Err("signing_secret must be between 16 and 128 characters");
    }
    if !cleaned
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        return Err("signing_secret must contain only ASCII letters, digits, '-', or '_'");
    }
    Ok(cleaned.to_string())
}

/// Atomically upserts key=value pairs into `<workspace_root>/.fdai/local-channel-edge.env`
/// preserving all unrelated lines and comments, with Unix `0600` permissions.
pub(super) fn upsert_local_channel_edge_env_vars(
    workspace_root: &Path,
    updates: &[(&str, &str)],
) -> Result<Vec<String>, String> {
    if updates.is_empty() {
        return Ok(Vec::new());
    }
    if updates.iter().any(|(_, value)| !is_safe_env_file_value(value)) {
        return Err(String::from("unsafe_env_value_chars"));
    }
    let fdai_dir = workspace_root.join(".fdai");
    fs::create_dir_all(&fdai_dir).map_err(|e| format!("create_fdai_dir_failed: {e}"))?;
    let target_path = fdai_dir.join("local-channel-edge.env");

    let existing = fs::read_to_string(&target_path).unwrap_or_default();
    let mut replaced = vec![false; updates.len()];
    let mut out_lines: Vec<String> = Vec::new();

    for raw_line in existing.lines() {
        let trimmed = raw_line.trim();
        let mut matched_idx = None;
        if !trimmed.is_empty() && !trimmed.starts_with('#') {
            let candidate = trimmed.strip_prefix("export ").map_or(trimmed, str::trim);
            if let Some((k, _)) = candidate.split_once('=') {
                let key_trimmed = k.trim();
                for (idx, (uk, _)) in updates.iter().enumerate() {
                    if key_trimmed == *uk {
                        matched_idx = Some(idx);
                        break;
                    }
                }
            }
        }
        if let Some(idx) = matched_idx {
            let (uk, uv) = updates[idx];
            out_lines.push(format!("{uk}=\"{uv}\""));
            replaced[idx] = true;
        } else {
            out_lines.push(raw_line.to_string());
        }
    }

    for (idx, (uk, uv)) in updates.iter().enumerate() {
        if !replaced[idx] {
            out_lines.push(format!("{uk}=\"{uv}\""));
        }
    }

    let mut content = out_lines.join("\n");
    if !content.ends_with('\n') {
        content.push('\n');
    }

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0u128, |d| d.as_nanos());
    let tmp_name = format!(".local-channel-edge.env.tmp.{}.{nanos}", std::process::id());
    let tmp_path = fdai_dir.join(tmp_name);

    let mut open_opts = OpenOptions::new();
    open_opts.write(true).create_new(true);
    #[cfg(unix)]
    open_opts.mode(0o600);

    let mut file = open_opts
        .open(&tmp_path)
        .map_err(|e| format!("open_tmp_env_failed: {e}"))?;
    if let Err(e) = file
        .write_all(content.as_bytes())
        .and_then(|()| file.sync_all())
    {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("write_tmp_env_failed: {e}"));
    }
    drop(file);

    #[cfg(unix)]
    {
        if let Err(e) = fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600)) {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!("chmod_tmp_env_failed: {e}"));
        }
    }

    if let Err(e) = fs::rename(&tmp_path, &target_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("rename_env_failed: {e}"));
    }

    Ok(updates.iter().map(|(k, _)| (*k).to_string()).collect())
}

#[derive(Debug, Deserialize)]
pub(super) struct SlackDirectTokensRequest {
    pub(super) app_token: Option<String>,
    pub(super) bot_token: Option<String>,
    pub(super) signing_secret: Option<String>,
    pub(super) slack_app_id: Option<String>,
}

fn constant_time_eq_secret(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    let mut diff = 0_u8;
    for (x, y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Fail-closed Approver/Owner authentication before persisting live Slack secret tokens.
async fn verify_slack_secret_write_auth(
    headers: &HeaderMap,
    expected_control_token: Option<&str>,
) -> Result<(), (StatusCode, &'static str)> {
    let valid_expected = expected_control_token.filter(|t| t.len() >= 16);
    if let Some(provided) = headers
        .get("x-fdai-operator-token")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if let Some(expected) = valid_expected {
            if constant_time_eq_secret(provided, expected) {
                return Ok(());
            }
            return Err((StatusCode::FORBIDDEN, "invalid_operator_control_token"));
        }
    }
    if let Ok(auth) = fdai_http_runtime::OperatorAuthenticator::from_env() {
        let auth_hdr = headers
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok());
        return match auth
            .require_any(
                auth_hdr,
                &[
                    fdai_http_runtime::OperatorRole::Approver,
                    fdai_http_runtime::OperatorRole::Owner,
                ],
            )
            .await
        {
            Ok(_) => Ok(()),
            Err(fdai_http_runtime::AuthError::Unauthenticated(_)) => {
                Err((StatusCode::UNAUTHORIZED, "operator_authentication_required"))
            }
            Err(fdai_http_runtime::AuthError::Forbidden(_)) => {
                Err((StatusCode::FORBIDDEN, "approver_or_owner_role_required"))
            }
        };
    }
    if valid_expected.is_some() {
        return Err((StatusCode::UNAUTHORIZED, "operator_authentication_required"));
    }
    Err((
        StatusCode::SERVICE_UNAVAILABLE,
        "operator_authenticator_unconfigured",
    ))
}

pub(super) async fn api_settings_a1_slack_tokens_post(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<SlackDirectTokensRequest>,
) -> Response {
    if !state.db.settings_mutations_allowed() {
        return settings_json_response(
            StatusCode::FORBIDDEN,
            json!({
                "error": "settings_writes_disabled",
                "message": "Direct token writes require FDAI_CONSOLE_V1_ALLOW_DB_WRITES=1 (write-enabled console mode).",
                "secrets_exposed": false,
                "persisted": false
            }),
        );
    }

    let expected_tok = std::env::var("FDAI_OPERATOR_CONTROL_TOKEN")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| s.len() >= 16);
    if let Err((status, code)) = verify_slack_secret_write_auth(&headers, expected_tok.as_deref()).await {
        return settings_json_response(
            status,
            json!({
                "error": code,
                "message": "Persisting Slack credentials requires verified Approver or Owner credentials.",
                "secrets_exposed": false,
                "persisted": false
            }),
        );
    }

    let raw_app = req
        .app_token
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let raw_bot = req
        .bot_token
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let raw_sign = req
        .signing_secret
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let raw_app_id = req
        .slack_app_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if raw_app.is_none() && raw_bot.is_none() && raw_sign.is_none() {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "missing_slack_tokens",
                "message": "Provide at least one Slack token (app_token, bot_token, or signing_secret).",
                "secrets_exposed": false
            }),
        );
    }

    let validated_app = match raw_app {
        Some(v) => match normalize_and_validate_slack_app_token(v) {
            Ok(tok) => Some(tok),
            Err(msg) => {
                return settings_json_response(
                    StatusCode::BAD_REQUEST,
                    json!({
                        "error": "invalid_slack_app_token",
                        "message": msg,
                        "secrets_exposed": false
                    }),
                );
            }
        },
        None => None,
    };

    let validated_bot = match raw_bot {
        Some(v) => match normalize_and_validate_slack_bot_token(v) {
            Ok(tok) => Some(tok),
            Err(msg) => {
                return settings_json_response(
                    StatusCode::BAD_REQUEST,
                    json!({
                        "error": "invalid_slack_bot_token",
                        "message": msg,
                        "secrets_exposed": false
                    }),
                );
            }
        },
        None => None,
    };

    let validated_sign = match raw_sign {
        Some(v) => match normalize_and_validate_slack_signing_secret(v) {
            Ok(sec) => Some(sec),
            Err(msg) => {
                return settings_json_response(
                    StatusCode::BAD_REQUEST,
                    json!({
                        "error": "invalid_slack_signing_secret",
                        "message": msg,
                        "secrets_exposed": false
                    }),
                );
            }
        },
        None => None,
    };

    let validated_app_id = match raw_app_id {
        Some(id) => {
            if !is_valid_slack_app_id(id) {
                return settings_json_response(
                    StatusCode::BAD_REQUEST,
                    json!({
                        "error": "invalid_slack_app_id",
                        "message": "slack_app_id must match ^A[A-Z0-9]{7,15}$.",
                        "secrets_exposed": false
                    }),
                );
            }
            Some(id.to_string())
        }
        None => None,
    };

    let mut env_updates: Vec<(&str, &str)> = Vec::new();
    if let Some(ref tok) = validated_app {
        env_updates.push(("FDAI_SLACK_APP_TOKEN", tok.as_str()));
    }
    if let Some(ref tok) = validated_bot {
        env_updates.push(("FDAI_SLACK_BOT_TOKEN", tok.as_str()));
    }
    if let Some(ref sec) = validated_sign {
        env_updates.push(("FDAI_SLACK_SIGNING_SECRET", sec.as_str()));
    }

    let auto_app_id = validated_app
        .as_deref()
        .and_then(extract_app_id_from_xapp_token)
        .or_else(|| validated_app_id.clone());

    // When a Bot Token is provided, auto-discover Team ID via auth.test so users never look it up manually.
    let mut discovered_team_id: Option<String> = None;
    if let Some(ref bot_tok) = validated_bot {
        if let Ok((auth_json, _)) =
            fetch_slack_web_api_with_scopes("https://slack.com/api/auth.test", bot_tok).await
        {
            if auth_json.get("ok").and_then(Value::as_bool) == Some(true) {
                discovered_team_id = auth_json
                    .get("team_id")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| is_valid_slack_team_id(s))
                    .map(ToString::to_string);
            }
        }
    }
    if let Some(ref tid) = discovered_team_id {
        env_updates.push(("FDAI_SLACK_TEAM_ID", tid.as_str()));
    }
    if let Some(ref aid) = auto_app_id {
        env_updates.push(("FDAI_SLACK_APP_ID", aid.as_str()));
    }

    let saved_keys = match upsert_local_channel_edge_env_vars(&state.workspace_root, &env_updates) {
        Ok(keys) => keys,
        Err(_) => {
            return settings_json_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({
                    "error": "slack_token_file_write_failed",
                    "message": "Failed to persist Slack tokens to local secure env file.",
                    "secrets_exposed": false,
                    "persisted": false
                }),
            );
        }
    };

    if let Ok(mut guard) = slack_meta_cache().lock() {
        guard.clear();
    }

    let existing_kv = if state.db.is_configured() {
        repos::settings::fetch_kv_exact(&state.db, A1_BIDIRECTIONAL_KV_KEY)
            .await
            .ok()
            .flatten()
            .map(|(v, _)| v)
    } else {
        None
    };

    let mut effective_kv = existing_kv.clone();
    if let Some(ref app_id) = auto_app_id {
        let mut obj = existing_kv
            .as_ref()
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        obj.insert("provider".to_string(), json!("slack"));
        obj.insert("slack_app_id".to_string(), json!(app_id));
        obj.insert("secrets_exposed".to_string(), json!(false));
        obj.insert("execution_authority".to_string(), json!(false));
        let next_val = Value::Object(obj);
        let idem = extract_idempotency_key(&headers, "settings-a1-slack-app-id");
        let _ = state
            .db
            .execute_audited_kv_mutation(
                A1_BIDIRECTIONAL_KV_KEY,
                &next_val.to_string(),
                "console-v1-operator",
                "settings.integrations.a1_channel.slack_app_id",
                &idem,
            )
            .await;
        effective_kv = Some(next_val);
    }

    let auth = extract_auth(&headers);
    let _ = state
        .upstream
        .post_json("/runtime/integrations/slack/reload", json!({}), auth)
        .await;

    let mut summary = build_a1_bidirectional_summary(
        &headers,
        effective_kv.as_ref(),
        Some(state.workspace_root.as_path()),
    );
    enrich_a1_bidirectional_live(
        &mut summary,
        &state,
        &headers,
        Some(state.workspace_root.as_path()),
    )
    .await;

    settings_json_response(
        StatusCode::OK,
        json!({
            "source": "local-env-0600",
            "domain": "settings",
            "panel": "settings-integrations",
            "measurement_status": "measured",
            "measurement_state": "measured",
            "validated": true,
            "persisted": true,
            "secrets_exposed": false,
            "saved_keys": saved_keys,
            "auto_app_id": auto_app_id,
            "discovered_team_id": discovered_team_id,
            "app_token_masked": validated_app.as_deref().map(mask_slack_secret_token),
            "bot_token_masked": validated_bot.as_deref().map(mask_slack_secret_token),
            "signing_secret_configured": validated_sign.is_some()
                || summary
                    .pointer("/slack/signing_secret_configured")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            "a1_bidirectional": summary
        }),
    )
}

/// `GET /api/v1/settings/integrations/a1-channel/slack-channels`:
/// Lists workspace Slack channels via `conversations.list` using the server-side Bot Token
/// so operators can pick a channel from a dropdown without copying raw Channel IDs.
pub(super) async fn api_settings_a1_slack_channels_get(
    State(state): State<AppState>,
) -> Response {
    let Some(bot_tok) = lookup_local_slack_bot_token(Some(state.workspace_root.as_path())) else {
        return settings_json_response(
            StatusCode::OK,
            json!({
                "ok": false,
                "reason": "bot_token_not_configured",
                "channels": [],
                "secrets_exposed": false
            }),
        );
    };
    let url = "https://slack.com/api/conversations.list?types=public_channel,private_channel&exclude_archived=true&limit=100";
    match fetch_slack_web_api_json(url, &bot_tok).await {
        Ok(payload) => {
            if payload.get("ok").and_then(Value::as_bool) == Some(true) {
                let channels: Vec<Value> = payload
                    .get("channels")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|ch| {
                                let id = ch.get("id").and_then(Value::as_str)?.trim();
                                if !is_valid_slack_channel_id(id) {
                                    return None;
                                }
                                let name = ch
                                    .get("name")
                                    .and_then(Value::as_str)
                                    .and_then(|s| sanitize_slack_display_name(s, 80))?;
                                Some(json!({
                                    "id": id,
                                    "name": name,
                                    "is_private": ch.get("is_private").and_then(Value::as_bool).unwrap_or(false),
                                    "is_member": ch.get("is_member").and_then(Value::as_bool).unwrap_or(false)
                                }))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                settings_json_response(
                    StatusCode::OK,
                    json!({
                        "ok": true,
                        "channels": channels,
                        "secrets_exposed": false
                    }),
                )
            } else {
                let err_code = payload
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("conversations_list_failed");
                settings_json_response(
                    StatusCode::OK,
                    json!({
                        "ok": false,
                        "reason": err_code,
                        "missing_scope": err_code == "missing_scope",
                        "channels": [],
                        "secrets_exposed": false
                    }),
                )
            }
        }
        Err(err) => settings_json_response(
            StatusCode::OK,
            json!({
                "ok": false,
                "reason": err,
                "channels": [],
                "secrets_exposed": false
            }),
        ),
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct SlackChannelSelectRequest {
    pub(super) channel_id: String,
    pub(super) auto_join: Option<bool>,
}

/// `POST /api/v1/settings/integrations/a1-channel/slack-channel-select`:
/// Persists the selected Slack channel ID and optionally calls `conversations.join`
/// so the bot joins public channels automatically without manual `/invite`.
pub(super) async fn api_settings_a1_slack_channel_select_post(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<SlackChannelSelectRequest>,
) -> Response {
    if let Err((status, code)) = verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await
    {
        return settings_auth_error_response("settings-integrations", status, code);
    }
    if !state.db.settings_mutations_allowed() {
        return settings_json_response(
            StatusCode::FORBIDDEN,
            json!({
                "error": "settings_writes_disabled",
                "message": "Channel selection writes require FDAI_CONSOLE_V1_ALLOW_DB_WRITES=1.",
                "secrets_exposed": false
            }),
        );
    }
    let ch_id = req.channel_id.trim();
    if !is_valid_slack_channel_id(ch_id) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_slack_channel_id",
                "message": "channel_id must match ^[CDG][A-Z0-9]{8,14}$.",
                "secrets_exposed": false
            }),
        );
    }

    let _ = upsert_local_channel_edge_env_vars(
        &state.workspace_root,
        &[("FDAI_SLACK_APPROVAL_CHANNEL_ID", ch_id)],
    );

    let existing_kv = if state.db.is_configured() {
        repos::settings::fetch_kv_exact(&state.db, A1_BIDIRECTIONAL_KV_KEY)
            .await
            .ok()
            .flatten()
            .map(|(v, _)| v)
    } else {
        None
    };
    let mut obj = existing_kv
        .as_ref()
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    obj.insert("provider".to_string(), json!("slack"));
    obj.insert("slack_approval_channel_id".to_string(), json!(ch_id));
    obj.insert("secrets_exposed".to_string(), json!(false));
    obj.insert("execution_authority".to_string(), json!(false));
    let next_val = Value::Object(obj);
    let idem = extract_idempotency_key(&headers, "settings-a1-slack-channel-select");
    let _ = state
        .db
        .execute_audited_kv_mutation(
            A1_BIDIRECTIONAL_KV_KEY,
            &next_val.to_string(),
            "console-v1-operator",
            "settings.integrations.a1_channel.slack_channel_select",
            &idem,
        )
        .await;

    let mut joined = false;
    let mut join_note = String::from("not_attempted");
    if req.auto_join.unwrap_or(true) {
        if let Some(bot_tok) = lookup_local_slack_bot_token(Some(state.workspace_root.as_path())) {
            match post_slack_web_api_json(
                "https://slack.com/api/conversations.join",
                &bot_tok,
                &json!({ "channel": ch_id }),
            )
            .await
            {
                Ok(v) if v.get("ok").and_then(Value::as_bool) == Some(true) => {
                    joined = true;
                    join_note = String::from("joined");
                }
                Ok(v) => {
                    join_note = v
                        .get("error")
                        .and_then(Value::as_str)
                        .unwrap_or("join_declined")
                        .to_string();
                }
                Err(e) => {
                    join_note = e;
                }
            }
        }
    }

    if let Ok(mut guard) = slack_meta_cache().lock() {
        guard.clear();
    }

    let mut summary = build_a1_bidirectional_summary(
        &headers,
        Some(&next_val),
        Some(state.workspace_root.as_path()),
    );
    enrich_a1_bidirectional_live(
        &mut summary,
        &state,
        &headers,
        Some(state.workspace_root.as_path()),
    )
    .await;

    settings_json_response(
        StatusCode::OK,
        json!({
            "ok": true,
            "persisted": true,
            "channel_id": ch_id,
            "auto_joined": joined,
            "join_status": join_note,
            "secrets_exposed": false,
            "a1_bidirectional": summary
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct SlackAutoMapSelfRequest {
    pub(super) email: Option<String>,
    pub(super) owner_id: Option<String>,
}

/// `POST /api/v1/settings/integrations/a1-channel/slack-auto-map-self`:
/// Looks up the operator's Slack member ID (`U...`) via `users.lookupByEmail`
/// and atomically merges it into `FDAI_SLACK_PRINCIPAL_MAP_JSON` (`0600`).
pub(super) async fn api_settings_a1_slack_auto_map_self_post(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<SlackAutoMapSelfRequest>,
) -> Response {
    if let Err((status, code)) = verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await
    {
        return settings_auth_error_response("settings-integrations", status, code);
    }
    if !state.db.settings_mutations_allowed() {
        return settings_json_response(
            StatusCode::FORBIDDEN,
            json!({
                "error": "settings_writes_disabled",
                "message": "Principal mapping writes require FDAI_CONSOLE_V1_ALLOW_DB_WRITES=1.",
                "secrets_exposed": false
            }),
        );
    }
    let email = req
        .email
        .as_deref()
        .map(str::trim)
        .filter(|e| is_valid_email_addr(e));
    let Some(valid_email) = email else {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_email",
                "message": "Provide a valid email address matching your Slack profile.",
                "secrets_exposed": false
            }),
        );
    };
    let Some(bot_tok) = lookup_local_slack_bot_token(Some(state.workspace_root.as_path())) else {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "bot_token_not_configured",
                "message": "Save a valid Slack Bot Token (xoxb-...) first.",
                "secrets_exposed": false
            }),
        );
    };

    let lookup_url = format!(
        "https://slack.com/api/users.lookupByEmail?email={}",
        percent_encode_rfc3986(valid_email)
    );
    let slack_user_id = match fetch_slack_web_api_json(&lookup_url, &bot_tok).await {
        Ok(v) if v.get("ok").and_then(Value::as_bool) == Some(true) => v
            .pointer("/user/id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|id| {
                id.len() >= 8
                    && id.len() <= 16
                    && id.starts_with(['U', 'W'])
                    && id.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
            })
            .map(ToString::to_string),
        Ok(v) => {
            let err_code = v
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("users_lookup_failed");
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": err_code,
                    "missing_scope": err_code == "missing_scope",
                    "message": if err_code == "missing_scope" {
                        "Slack app needs users:read and users:read.email Bot Token Scopes for automatic email lookup."
                    } else {
                        "Could not find a Slack user for that email address."
                    },
                    "secrets_exposed": false
                }),
            );
        }
        Err(err) => {
            return settings_json_response(
                StatusCode::BAD_GATEWAY,
                json!({
                    "error": err,
                    "message": "Slack API unreachable during email lookup.",
                    "secrets_exposed": false
                }),
            );
        }
    };
    let Some(uid) = slack_user_id else {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "slack_user_not_found",
                "message": "No valid Slack member ID returned for that email.",
                "secrets_exposed": false
            }),
        );
    };

    let owner_principal = req
        .owner_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(valid_email);
    if owner_principal.len() > 128 || !owner_principal.bytes().all(is_principal_id_byte) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_owner_id",
                "message": "owner_id may contain only ASCII letters, digits, and . _ - @ : +",
                "secrets_exposed": false
            }),
        );
    }

    let edge_env = state.workspace_root.join(".fdai/local-channel-edge.env");
    let mut map_obj = parse_env_file_value(&edge_env, "FDAI_SLACK_PRINCIPAL_MAP_JSON")
        .and_then(|raw| serde_json::from_str::<Map<String, Value>>(&raw).ok())
        .unwrap_or_default();
    map_obj.insert(uid.clone(), json!(owner_principal));
    let serialized = Value::Object(map_obj).to_string();

    if upsert_local_channel_edge_env_vars(
        &state.workspace_root,
        &[("FDAI_SLACK_PRINCIPAL_MAP_JSON", serialized.as_str())],
    )
    .is_err()
    {
        return settings_json_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({
                "error": "principal_map_write_failed",
                "message": "Failed to persist FDAI_SLACK_PRINCIPAL_MAP_JSON.",
                "secrets_exposed": false
            }),
        );
    }

    let saved_kv = if state.db.is_configured() {
        repos::settings::fetch_kv_exact(&state.db, A1_BIDIRECTIONAL_KV_KEY)
            .await
            .ok()
            .flatten()
            .map(|(v, _)| v)
    } else {
        None
    };
    let mut summary = build_a1_bidirectional_summary(
        &headers,
        saved_kv.as_ref(),
        Some(state.workspace_root.as_path()),
    );
    enrich_a1_bidirectional_live(
        &mut summary,
        &state,
        &headers,
        Some(state.workspace_root.as_path()),
    )
    .await;

    settings_json_response(
        StatusCode::OK,
        json!({
            "ok": true,
            "persisted": true,
            "slack_user_id": uid,
            "secrets_exposed": false,
            "a1_bidirectional": summary
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct SlackSendTestRequest {
    pub(super) channel_id: Option<String>,
    pub(super) text: Option<String>,
}

/// `POST /api/v1/settings/integrations/a1-channel/slack-send-test`:
/// Sends a real test message to the configured Slack channel via `operator-service`
/// (with direct Slack `chat.postMessage` fallback when operator-service is offline)
/// so operators can verify end-to-end delivery directly inside Slack.
pub(super) async fn api_settings_a1_slack_send_test_post(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<SlackSendTestRequest>,
) -> Response {
    if let Err((status, code)) = verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await
    {
        return settings_auth_error_response("settings-integrations", status, code);
    }
    let saved_kv = if state.db.is_configured() {
        repos::settings::fetch_kv_exact(&state.db, A1_BIDIRECTIONAL_KV_KEY)
            .await
            .ok()
            .flatten()
            .map(|(v, _)| v)
    } else {
        None
    };
    let summary = build_a1_bidirectional_summary(
        &headers,
        saved_kv.as_ref(),
        Some(state.workspace_root.as_path()),
    );
    let ch_id = req
        .channel_id
        .as_deref()
        .map(str::trim)
        .filter(|s| is_valid_slack_channel_id(s))
        .map(ToString::to_string)
        .or_else(|| {
            summary
                .pointer("/slack/channel_id")
                .and_then(Value::as_str)
                .map(ToString::to_string)
        });
    let Some(target_ch) = ch_id else {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "ok": false,
                "error": "missing_channel_id",
                "message": "Select or save a target Slack channel first.",
                "secrets_exposed": false
            }),
        );
    };
    let text = req
        .text
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 500 && !has_control_chars(s))
        .unwrap_or("[FDAI 연결 테스트] Slack 채널 연동이 정상 동작합니다. 이 스레드에서 @봇이름 안녕 으로 대화를 시작해 보세요.");

    let started = std::time::Instant::now();
    let auth = extract_auth(&headers);
    let op_res = state
        .upstream
        .post_json(
            "/runtime/integrations/slack/send-test",
            json!({ "channel_id": target_ch, "text": text }),
            auth,
        )
        .await;
    if op_res.reachable && op_res.status == 200 {
        if let Some(payload) = op_res.payload {
            if payload.get("ok").and_then(Value::as_bool) == Some(true) {
                let latency_ms = started.elapsed().as_millis() as u64;
                if state.db.is_configured() && state.db.mutations_allowed() {
                    let now_unix = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_or(0, |d| d.as_secs());
                    let now_iso = fdai_http_runtime::format_utc_rfc3339_now();
                    let dlv_id = format!("dlv-slack-test-{now_unix}");
                    let dlv_payload = json!({
                        "delivery_id": dlv_id,
                        "channel_kind": "slack",
                        "state": "delivered",
                        "attempt_count": 1,
                        "scope_ref": format!("slack:{target_ch}"),
                        "conversation_id": format!("test:slack:{target_ch}"),
                        "http_status": 200,
                        "last_error_code": "",
                        "latency_ms": latency_ms,
                        "duplicate_risk": false,
                        "created_at": now_iso,
                        "terminal_at": now_iso,
                        "execution_authority": false,
                        "secrets_exposed": false
                    });
                    let _ = state
                        .db
                        .execute_audited_kv_mutation(
                            &format!("runtime:alert-delivery:{dlv_id}"),
                            &dlv_payload.to_string(),
                            "console-operator",
                            "settings.integrations.slack_test_delivery",
                            &format!("slack-test-dlv:{now_unix}"),
                        )
                        .await;
                    let breaker_payload = json!({
                        "adapter_id": "adapter:slack-primary",
                        "channel_kind": "slack",
                        "mode": "closed",
                        "reason": "healthy",
                        "updated_at": now_iso,
                        "execution_authority": false,
                        "secrets_exposed": false
                    });
                    let _ = state
                        .db
                        .execute_audited_kv_mutation(
                            "runtime:alert-channel-breaker:slack",
                            &breaker_payload.to_string(),
                            "console-operator",
                            "settings.integrations.slack_breaker_update",
                            &format!("slack-test-brk:{now_unix}"),
                        )
                        .await;
                }
                return settings_json_response(
                    StatusCode::OK,
                    json!({
                        "ok": true,
                        "source": "operator-service",
                        "channel_id": target_ch,
                        "ts": payload.get("ts"),
                        "latency_ms": latency_ms,
                        "secrets_exposed": false
                    }),
                );
            }
        }
    }

    let Some(bot_tok) = lookup_local_slack_bot_token(Some(state.workspace_root.as_path())) else {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "ok": false,
                "error": "bot_token_not_configured",
                "message": "Save a valid Slack Bot Token (xoxb-...) first.",
                "secrets_exposed": false
            }),
        );
    };
    let direct_started = std::time::Instant::now();
    match post_slack_web_api_json(
        "https://slack.com/api/chat.postMessage",
        &bot_tok,
        &json!({ "channel": target_ch, "text": text }),
    )
    .await
    {
        Ok(v) if v.get("ok").and_then(Value::as_bool) == Some(true) => {
            let latency_ms = direct_started.elapsed().as_millis() as u64;
            if state.db.is_configured() && state.db.mutations_allowed() {
                let now_unix = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs());
                let now_iso = fdai_http_runtime::format_utc_rfc3339_now();
                let dlv_id = format!("dlv-slack-test-{now_unix}");
                let dlv_payload = json!({
                    "delivery_id": dlv_id,
                    "channel_kind": "slack",
                    "state": "delivered",
                    "attempt_count": 1,
                    "scope_ref": format!("slack:{target_ch}"),
                    "conversation_id": format!("test:slack:{target_ch}"),
                    "http_status": 200,
                    "last_error_code": "",
                    "latency_ms": latency_ms,
                    "duplicate_risk": false,
                    "created_at": now_iso,
                    "terminal_at": now_iso,
                    "execution_authority": false,
                    "secrets_exposed": false
                });
                let _ = state
                    .db
                    .execute_audited_kv_mutation(
                        &format!("runtime:alert-delivery:{dlv_id}"),
                        &dlv_payload.to_string(),
                        "console-operator",
                        "settings.integrations.slack_test_delivery",
                        &format!("slack-test-dlv:{now_unix}"),
                    )
                    .await;
                let breaker_payload = json!({
                    "adapter_id": "adapter:slack-primary",
                    "channel_kind": "slack",
                    "mode": "closed",
                    "reason": "healthy",
                    "updated_at": now_iso,
                    "execution_authority": false,
                    "secrets_exposed": false
                });
                let _ = state
                    .db
                    .execute_audited_kv_mutation(
                        "runtime:alert-channel-breaker:slack",
                        &breaker_payload.to_string(),
                        "console-operator",
                        "settings.integrations.slack_breaker_update",
                        &format!("slack-test-brk:{now_unix}"),
                    )
                    .await;
            }
            settings_json_response(
                StatusCode::OK,
                json!({
                    "ok": true,
                    "source": "console-direct",
                    "channel_id": target_ch,
                    "ts": v.get("ts"),
                    "latency_ms": latency_ms,
                    "secrets_exposed": false
                }),
            )
        }
        Ok(v) => settings_json_response(
            StatusCode::BAD_GATEWAY,
            json!({
                "ok": false,
                "error": v.get("error").and_then(Value::as_str).unwrap_or("slack_post_failed"),
                "message": "Slack rejected chat.postMessage (verify bot is invited to the channel and has chat:write scope).",
                "secrets_exposed": false
            }),
        ),
        Err(err) => settings_json_response(
            StatusCode::BAD_GATEWAY,
            json!({
                "ok": false,
                "error": err,
                "message": "Slack API unreachable during test message delivery.",
                "secrets_exposed": false
            }),
        ),
    }
}

#[cfg(test)]
mod slack_direct_token_auth_tests {
    use super::*;

    #[tokio::test]
    async fn slack_secret_write_auth_fails_closed_without_valid_credentials() {
        let empty = HeaderMap::new();
        let expected = "slack-secret-write-control-token-99";
        assert_eq!(
            verify_slack_secret_write_auth(&empty, Some(expected)).await,
            Err((StatusCode::UNAUTHORIZED, "operator_authentication_required"))
        );

        let mut wrong = HeaderMap::new();
        wrong.insert(
            "x-fdai-operator-token",
            axum::http::HeaderValue::from_static("wrong-control-token-00"),
        );
        assert_eq!(
            verify_slack_secret_write_auth(&wrong, Some(expected)).await,
            Err((StatusCode::FORBIDDEN, "invalid_operator_control_token"))
        );

        let mut ok = HeaderMap::new();
        ok.insert(
            "x-fdai-operator-token",
            axum::http::HeaderValue::from_static(expected),
        );
        assert_eq!(verify_slack_secret_write_auth(&ok, Some(expected)).await, Ok(()));
    }
}
