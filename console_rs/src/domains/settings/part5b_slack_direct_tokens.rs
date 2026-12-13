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

use std::fs::{self, OpenOptions};
use std::io::Write;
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
    s.bytes().all(|b| {
        (0x21..=0x7E).contains(&b) && !matches!(b, b'"' | b'\'' | b'$' | b'`' | b'\\')
    })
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

pub(super) fn normalize_and_validate_slack_signing_secret(raw: &str) -> Result<String, &'static str> {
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
    if let Err(e) = file.write_all(content.as_bytes()).and_then(|()| file.sync_all()) {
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
                "message": "Direct token writes require FDAI_CONSOLE_V4_ALLOW_DB_WRITES=1 (write-enabled console mode).",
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
    if let Some(ref app_id) = validated_app_id {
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
                "console-v4-operator",
                "settings.integrations.a1_channel.slack_app_id",
                &idem,
            )
            .await;
        effective_kv = Some(next_val);
    }

    let summary = build_a1_bidirectional_summary(
        &headers,
        effective_kv.as_ref(),
        Some(state.workspace_root.as_path()),
    );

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
