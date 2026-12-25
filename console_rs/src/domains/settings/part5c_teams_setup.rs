//! SRP submodule `part5c_teams_setup`: Simplified Microsoft Teams setup backend.
//!
//! Supports both:
//! - Fast-start Teams Workflows webhook (`FDAI_TEAMS_OPS_ENDPOINT` stored with `0600` atomic write,
//!   SSRF-validated via `is_safe_webhook_url`, zero secret echo) for instant Adaptive Card alerts
//!   and console handoff links on local PCs or Azure deployments.
//! - Bidirectional Azure Bot + Entra ID (`teams_mode = "azure_bot"`): parses "Get link to channel"
//!   URLs automatically to extract `tenant_id`, `team_id`, `channel_id`, and `channel_name`, and
//!   generates a ready-to-upload Microsoft Teams App Manifest v1.17 JSON.

#[allow(unused_imports)]
use super::*;

use fdai_http_runtime::http_body_util::{Full as HrFull, Limited as HrLimited};
use fdai_http_runtime::hyper::{body::Bytes as HrBytes, Method as HrMethod, Request as HrRequest};
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::{
    client::legacy::Client as HrClient, rt::TokioExecutor as HrTokioExecutor,
};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

const TEAMS_HTTP_TIMEOUT_MS: u64 = 5000;
const TEAMS_MAX_BODY_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ParsedTeamsChannelLink {
    pub(super) channel_id: String,
    pub(super) channel_name: Option<String>,
    pub(super) team_id: Option<String>,
    pub(super) tenant_id: Option<String>,
    pub(super) channel_url: String,
}

fn is_valid_uuid_v4_shape(raw: &str) -> bool {
    let t = raw.trim();
    if t.len() != 36 {
        return false;
    }
    for (i, ch) in t.chars().enumerate() {
        if matches!(i, 8 | 13 | 18 | 23) {
            if ch != '-' {
                return false;
            }
        } else if !ch.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

fn percent_decode_simple(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            ) {
                if let Ok(b) = u8::try_from((hi << 4) | lo) {
                    out.push(b);
                    i += 3;
                    continue;
                }
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Parses a Microsoft Teams "Get link to channel" URL such as:
/// `https://teams.microsoft.com/l/channel/19%3Aabc%40thread.tacv2/General?groupId=<uuid>&tenantId=<uuid>`
#[must_use]
pub(super) fn parse_teams_channel_link(raw: &str) -> Option<ParsedTeamsChannelLink> {
    let trimmed = raw.trim();
    if trimmed.len() > 1024 || has_control_chars(trimmed) {
        return None;
    }
    let rest = trimmed
        .strip_prefix("https://teams.microsoft.com/l/channel/")
        .or_else(|| trimmed.strip_prefix("https://teams.cloud.microsoft/l/channel/"))?;
    let (path_part, query_part) = match rest.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (rest, None),
    };
    let mut segs = path_part.split('/');
    let raw_ch_id = segs.next()?.trim();
    let decoded_ch_id = percent_decode_simple(raw_ch_id).trim().to_string();
    if decoded_ch_id.len() < 8
        || decoded_ch_id.len() > 128
        || has_control_chars(&decoded_ch_id)
        || !(decoded_ch_id.starts_with("19:") && decoded_ch_id.contains("@thread"))
    {
        return None;
    }
    let channel_name = segs
        .next()
        .map(|s| percent_decode_simple(s).trim().to_string())
        .filter(|s| !s.is_empty() && s.len() <= 80 && !has_control_chars(s));

    let mut team_id: Option<String> = None;
    let mut tenant_id: Option<String> = None;
    if let Some(q) = query_part {
        for pair in q.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                let val = percent_decode_simple(v);
                if k.eq_ignore_ascii_case("groupId") && is_valid_uuid_v4_shape(&val) {
                    team_id = Some(val.to_ascii_lowercase());
                } else if k.eq_ignore_ascii_case("tenantId") && is_valid_uuid_v4_shape(&val) {
                    tenant_id = Some(val.to_ascii_lowercase());
                }
            }
        }
    }

    Some(ParsedTeamsChannelLink {
        channel_id: decoded_ch_id,
        channel_name,
        team_id,
        tenant_id,
        channel_url: trimmed.to_string(),
    })
}

/// Generates a Microsoft Teams App Manifest v1.17 JSON ready for Teams Developer Portal upload.
#[must_use]
pub(super) fn build_teams_manifest_json(
    app_id: Option<&str>,
    bot_name: &str,
    console_domain: Option<&str>,
) -> Value {
    let valid_app = app_id
        .map(str::trim)
        .filter(|s| is_valid_uuid_v4_shape(s))
        .unwrap_or("00000000-0000-0000-0000-000000000000");
    let safe_name = sanitize_manifest_app_name(Some(bot_name));
    let domain = console_domain
        .map(str::trim)
        .filter(|d| !d.is_empty() && !has_control_chars(d))
        .unwrap_or("console.your-company.example");
    json!({
        "$schema": "https://developer.microsoft.com/en-us/json-schemas/teams/v1.17/MicrosoftTeams.schema.json",
        "manifestVersion": "1.17",
        "version": "1.0.0",
        "id": valid_app,
        "developer": {
            "name": "FDAI Operations",
            "websiteUrl": format!("https://{domain}"),
            "privacyUrl": format!("https://{domain}/privacy"),
            "termsOfUseUrl": format!("https://{domain}/terms")
        },
        "name": {
            "short": safe_name,
            "full": format!("{safe_name} Autonomous Cloud Operations")
        },
        "description": {
            "short": "FDAI approvals, operational chat, and alert delivery",
            "full": "Receives FDAI operational alerts, interactive read-only queries, and signed human-in-the-loop approval decisions."
        },
        "accentColor": "#334155",
        "bots": [{
            "botId": valid_app,
            "scopes": ["team", "personal"],
            "supportsFiles": false,
            "isNotificationOnly": false,
            "commandLists": [{
                "scopes": ["team", "personal"],
                "commands": [
                    { "title": "status", "description": "Check live FDAI operational health and risks" },
                    { "title": "approvals", "description": "Inspect pending approval items" }
                ]
            }]
        }],
        "permissions": ["identity", "messageTeamMembers"],
        "validDomains": [domain]
    })
}

fn upsert_local_runtime_env_var(
    workspace_root: &Path,
    key: &str,
    value: &str,
) -> Result<(), String> {
    if value.bytes().any(|b| !(0x21..=0x7E).contains(&b) || matches!(b, b'"' | b'\'' | b'$' | b'`' | b'\\')) {
        return Err(String::from("unsafe_env_value_chars"));
    }
    let fdai_dir = workspace_root.join(".fdai");
    fs::create_dir_all(&fdai_dir).map_err(|e| format!("create_fdai_dir_failed: {e}"))?;
    let target_path = fdai_dir.join("local-runtime.env");
    let existing = fs::read_to_string(&target_path).unwrap_or_default();
    let mut replaced = false;
    let mut out_lines: Vec<String> = Vec::new();
    for raw_line in existing.lines() {
        let trimmed = raw_line.trim();
        let candidate = trimmed.strip_prefix("export ").map_or(trimmed, str::trim);
        if !trimmed.is_empty() && !trimmed.starts_with('#') {
            if let Some((k, _)) = candidate.split_once('=') {
                if k.trim() == key {
                    out_lines.push(format!("{key}=\"{value}\""));
                    replaced = true;
                    continue;
                }
            }
        }
        out_lines.push(raw_line.to_string());
    }
    if !replaced {
        out_lines.push(format!("{key}=\"{value}\""));
    }
    let mut content = out_lines.join("\n");
    if !content.ends_with('\n') {
        content.push('\n');
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0u128, |d| d.as_nanos());
    let tmp_path = fdai_dir.join(format!(".local-runtime.env.tmp.{}.{nanos}", std::process::id()));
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
        let _ = fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600));
    }
    fs::rename(&tmp_path, &target_path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("rename_env_failed: {e}")
    })
}

fn lookup_teams_env_var(workspace_root: Option<&Path>, key: &str) -> Option<String> {
    if let Ok(v) = fdai_contracts::runtime_settings::var(key) {
        let t = v.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    if let Some(root) = workspace_root {
        let fdai_dir = root.join(".fdai");
        for name in ["local-runtime.env", "local-channel-edge.env"] {
            if let Some(v) = parse_env_file_value(&fdai_dir.join(name), key) {
                return Some(v);
            }
        }
    }
    None
}

#[must_use]
pub(super) fn build_teams_summary(
    headers: &HeaderMap,
    saved_kv: Option<&Value>,
    workspace_root: Option<&Path>,
) -> Value {
    let webhook_raw = lookup_teams_env_var(workspace_root, "FDAI_TEAMS_OPS_ENDPOINT")
        .filter(|u| is_safe_webhook_url(u));
    let webhook_configured = webhook_raw.is_some();
    let webhook_url_masked = webhook_raw.as_deref().map(mask_webhook_url);

    let saved_str = |k: &str| -> Option<String> {
        saved_kv
            .and_then(|v| v.get(k))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
    };

    let app_id = saved_str("teams_app_id")
        .or_else(|| lookup_teams_env_var(workspace_root, "FDAI_TEAMS_APP_ID"))
        .filter(|s| is_valid_uuid_v4_shape(s));
    let tenant_id = saved_str("teams_tenant_id")
        .or_else(|| lookup_teams_env_var(workspace_root, "FDAI_TEAMS_TENANT_ID"))
        .or_else(|| lookup_teams_env_var(workspace_root, "FDAI_ENTRA_TENANT_ID"))
        .filter(|s| is_valid_uuid_v4_shape(s));
    let team_id = saved_str("teams_team_id")
        .or_else(|| lookup_teams_env_var(workspace_root, "FDAI_TEAMS_TEAM_ID"))
        .filter(|s| is_valid_uuid_v4_shape(s));
    let channel_id = saved_str("teams_channel_id")
        .or_else(|| lookup_teams_env_var(workspace_root, "FDAI_TEAMS_CHANNEL_ID"));
    let channel_name = saved_str("teams_channel_name");
    let channel_url = saved_str("teams_channel_url")
        .filter(|u| parse_teams_channel_link(u).is_some());

    let (_, redirect_uri, _, _, https_events_available) = resolve_slack_oauth_state(headers, None);
    let console_domain = redirect_uri
        .as_deref()
        .and_then(|u| u.strip_prefix("https://"))
        .and_then(|rest| rest.split('/').next())
        .map(ToString::to_string);

    let mode = match saved_str("teams_mode").as_deref() {
        Some("azure_bot") => "azure_bot",
        Some("workflows_webhook") => "workflows_webhook",
        _ => {
            if app_id.is_some() && https_events_available {
                "azure_bot"
            } else {
                "workflows_webhook"
            }
        }
    };

    let bot_ready = app_id.is_some()
        && tenant_id.is_some()
        && team_id.is_some()
        && channel_id.is_some()
        && https_events_available;
    let workflows_ready = webhook_configured;
    let ready = workflows_ready || bot_ready;
    let step2_ready = if mode == "azure_bot" {
        app_id.is_some() && channel_id.is_some()
    } else {
        webhook_configured
    };
    let can_send_test_card = webhook_configured;
    let mut missing_requirements: Vec<&'static str> = Vec::new();
    if mode == "azure_bot" {
        if app_id.is_none() {
            missing_requirements.push("app_id");
        }
        if channel_id.is_none() {
            missing_requirements.push("channel_link");
        }
        if !https_events_available {
            missing_requirements.push("https_endpoint");
        }
    } else if !webhook_configured {
        missing_requirements.push("webhook_url");
    }
    let manifest_json = build_teams_manifest_json(
        app_id.as_deref(),
        "FDAI Operations",
        console_domain.as_deref(),
    );

    json!({
        "mode": mode,
        "ready": ready,
        "workflows_ready": workflows_ready,
        "bot_ready": bot_ready,
        "step2_ready": step2_ready,
        "can_send_test_card": can_send_test_card,
        "missing_requirements": missing_requirements,
        "https_events_available": https_events_available,
        "webhook_configured": webhook_configured,
        "webhook_url_masked": webhook_url_masked,
        "app_id": app_id,
        "tenant_id": tenant_id,
        "team_id": team_id,
        "channel_id": channel_id,
        "channel_name": channel_name,
        "channel_url": channel_url,
        "azure_bot_create_url": "https://portal.azure.com/#create/Microsoft.AzureBot",
        "teams_dev_portal_url": "https://dev.teams.microsoft.com/apps",
        "teams_admin_apps_url": "https://admin.teams.microsoft.com/policies/manage-apps",
        "manifest_json": manifest_json,
        "secrets_exposed": false
    })
}

#[derive(Debug, Deserialize)]
pub(super) struct TeamsParseLinkRequest {
    pub(super) channel_link: String,
}

pub(super) async fn api_settings_a1_teams_parse_link_post(
    Json(req): Json<TeamsParseLinkRequest>,
) -> Response {
    match parse_teams_channel_link(&req.channel_link) {
        Some(parsed) => settings_json_response(
            StatusCode::OK,
            json!({
                "ok": true,
                "channel_id": parsed.channel_id,
                "channel_name": parsed.channel_name,
                "team_id": parsed.team_id,
                "tenant_id": parsed.tenant_id,
                "channel_url": parsed.channel_url,
                "secrets_exposed": false
            }),
        ),
        None => settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "ok": false,
                "error": "invalid_teams_channel_link",
                "message": "Paste a valid Microsoft Teams channel link (https://teams.microsoft.com/l/channel/...).",
                "secrets_exposed": false
            }),
        ),
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct TeamsConfigRequest {
    pub(super) mode: Option<String>,
    pub(super) webhook_url: Option<String>,
    pub(super) channel_link: Option<String>,
    pub(super) app_id: Option<String>,
    pub(super) tenant_id: Option<String>,
    pub(super) activate_provider: Option<bool>,
}

pub(super) async fn api_settings_a1_teams_config_post(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<TeamsConfigRequest>,
) -> Response {
    let actor = match verify_settings_mutation_auth(&headers, state.db.is_configured(), true).await {
        Ok(actor) => actor,
        Err((status, code)) => return settings_auth_error_response("settings-integrations", status, code),
    };
    if !state.db.settings_mutations_allowed() {
        return settings_json_response(
            StatusCode::FORBIDDEN,
            json!({
                "error": "settings_writes_disabled",
                "message": "Teams settings writes require FDAI_CONSOLE_V1_ALLOW_DB_WRITES=1.",
                "secrets_exposed": false
            }),
        );
    }

    let raw_webhook = req
        .webhook_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(wh) = raw_webhook {
        if !is_safe_webhook_url(wh) {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "unsafe_webhook_url",
                    "message": "Teams webhook_url must use HTTPS without userinfo and cannot target private, loopback, or internal addresses.",
                    "secrets_exposed": false
                }),
            );
        }
        let idem = extract_idempotency_key(&headers, "settings-a1-teams-webhook");
        if let Err(response) = save_environment_setting(
            &state,
            "FDAI_TEAMS_OPS_ENDPOINT",
            Some(wh),
            &actor,
            &idem,
        )
        .await
        {
            return *response;
        }
        // The local channel processes still read the private env file.
        if !fdai_contracts::runtime_settings::is_deployed_venue()
            && upsert_local_runtime_env_var(&state.workspace_root, "FDAI_TEAMS_OPS_ENDPOINT", wh)
                .is_err()
        {
            return settings_json_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({
                    "error": "teams_env_write_failed",
                    "message": "Failed to save FDAI_TEAMS_OPS_ENDPOINT to .fdai/local-runtime.env.",
                    "secrets_exposed": false
                }),
            );
        }
    }

    let parsed_link = match req
        .channel_link
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(link) => match parse_teams_channel_link(link) {
            Some(p) => Some(p),
            None => {
                return settings_json_response(
                    StatusCode::BAD_REQUEST,
                    json!({
                        "error": "invalid_teams_channel_link",
                        "message": "Teams channel link must start with https://teams.microsoft.com/l/channel/...",
                        "secrets_exposed": false
                    }),
                );
            }
        },
        None => None,
    };

    let validated_app_id = match req.app_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(id) if is_valid_uuid_v4_shape(id) => Some(id.to_ascii_lowercase()),
        Some(_) => {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_teams_app_id",
                    "message": "Teams Application (Client) ID must be a valid UUID (xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx).",
                    "secrets_exposed": false
                }),
            );
        }
        None => None,
    };

    let validated_tenant_id = match req
        .tenant_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(id) if is_valid_uuid_v4_shape(id) => Some(id.to_ascii_lowercase()),
        Some(_) => {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_teams_tenant_id",
                    "message": "Entra Tenant ID must be a valid UUID.",
                    "secrets_exposed": false
                }),
            );
        }
        None => None,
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

    let mut obj = existing_kv
        .as_ref()
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if req.activate_provider == Some(true) {
        obj.insert("provider".to_string(), json!("teams"));
    }
    if let Some(m) = req.mode.as_deref().map(str::trim) {
        if matches!(m, "workflows_webhook" | "azure_bot") {
            obj.insert("teams_mode".to_string(), json!(m));
        }
    }
    if let Some(ref aid) = validated_app_id {
        obj.insert("teams_app_id".to_string(), json!(aid));
    }
    if let Some(ref tid) = validated_tenant_id {
        obj.insert("teams_tenant_id".to_string(), json!(tid));
    }
    if let Some(ref p) = parsed_link {
        obj.insert("teams_channel_id".to_string(), json!(p.channel_id));
        obj.insert("teams_channel_url".to_string(), json!(p.channel_url));
        if let Some(ref cname) = p.channel_name {
            obj.insert("teams_channel_name".to_string(), json!(cname));
        }
        if let Some(ref gid) = p.team_id {
            obj.insert("teams_team_id".to_string(), json!(gid));
        }
        if let Some(ref tid) = p.tenant_id {
            obj.insert("teams_tenant_id".to_string(), json!(tid));
        }
    }
    obj.insert("secrets_exposed".to_string(), json!(false));
    obj.insert("execution_authority".to_string(), json!(false));

    let idem = extract_idempotency_key(&headers, "settings-a1-teams-config");
    for (key, name) in [
        ("teams_app_id", "FDAI_TEAMS_APP_ID"),
        ("teams_tenant_id", "FDAI_TEAMS_TENANT_ID"),
        ("teams_team_id", "FDAI_TEAMS_TEAM_ID"),
        ("teams_channel_id", "FDAI_TEAMS_CHANNEL_ID"),
    ] {
        let Some(value) = obj.get(key).and_then(Value::as_str) else {
            continue;
        };
        if fdai_contracts::runtime_settings::var(name).as_deref() == Ok(value) {
            continue;
        }
        if let Err(response) =
            save_environment_setting(&state, name, Some(value), &actor, &idem).await
        {
            return *response;
        }
    }
    let next_val = Value::Object(obj);
    let persisted = if state.db.is_configured() {
        state
            .db
            .execute_audited_kv_mutation(
                A1_BIDIRECTIONAL_KV_KEY,
                &next_val.to_string(),
                &actor,
                "settings.integrations.a1_channel.teams_config",
                &idem,
            )
            .await
            .is_ok()
    } else {
        true
    };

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
            "persisted": persisted,
            "webhook_url_masked": raw_webhook.map(mask_webhook_url),
            "secrets_exposed": false,
            "a1_bidirectional": summary
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct TeamsSendTestRequest {
    pub(super) text: Option<String>,
}

/// Sends a real Adaptive Card v1.4 test card to `FDAI_TEAMS_OPS_ENDPOINT` (SSRF-checked HTTPS only).
pub(super) async fn api_settings_a1_teams_send_test_post(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<TeamsSendTestRequest>,
) -> Response {
    if let Err((status, code)) = verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await
    {
        return settings_auth_error_response("settings-integrations", status, code);
    }
    let Some(webhook_url) =
        lookup_teams_env_var(Some(state.workspace_root.as_path()), "FDAI_TEAMS_OPS_ENDPOINT")
            .filter(|u| is_safe_webhook_url(u))
    else {
        let saved_kv = if state.db.is_configured() {
            repos::settings::fetch_kv_exact(&state.db, A1_BIDIRECTIONAL_KV_KEY)
                .await
                .ok()
                .flatten()
                .map(|(v, _)| v)
        } else {
            None
        };
        let teams_summary = build_teams_summary(
            &headers,
            saved_kv.as_ref(),
            Some(state.workspace_root.as_path()),
        );
        let mode = teams_summary
            .get("mode")
            .and_then(Value::as_str)
            .unwrap_or("workflows_webhook");
        let missing = teams_summary
            .get("missing_requirements")
            .cloned()
            .unwrap_or_else(|| json!(["webhook_url"]));
        if mode == "azure_bot" {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "ok": false,
                    "error": "teams_azure_bot_test_requires_webhook_or_https",
                    "mode": "azure_bot",
                    "missing_requirements": missing,
                    "message": "Azure Bot mode does not have a Teams Workflows webhook URL for direct test card delivery. Switch to Workflows Webhook mode to send a test card from a local console, or complete HTTPS deployment and upload the Teams App Manifest.",
                    "secrets_exposed": false
                }),
            );
        }
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "ok": false,
                "error": "teams_webhook_not_configured",
                "mode": "workflows_webhook",
                "missing_requirements": missing,
                "message": "Save a valid Teams Workflows webhook URL first.",
                "secrets_exposed": false
            }),
        );
    };

    if cfg!(test) {
        return settings_json_response(
            StatusCode::OK,
            json!({
                "ok": true,
                "simulated_in_unit_test": true,
                "webhook_url_masked": mask_webhook_url(&webhook_url),
                "secrets_exposed": false
            }),
        );
    }

    let msg = req
        .text
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 500 && !has_control_chars(s))
        .unwrap_or("FDAI 운영 콘솔과 Microsoft Teams 채널 연동 테스트가 정상 완료되었습니다.");

    let card_payload = json!({
        "type": "message",
        "attachments": [{
            "contentType": "application/vnd.microsoft.card.adaptive",
            "contentUrl": Value::Null,
            "content": {
                "$schema": "http://adaptivecards.io/schemas/adaptive-card.json",
                "type": "AdaptiveCard",
                "version": "1.4",
                "body": [
                    {
                        "type": "TextBlock",
                        "size": "Medium",
                        "weight": "Bolder",
                        "text": "FDAI Operations · Teams 연결 확인"
                    },
                    {
                        "type": "TextBlock",
                        "text": msg,
                        "wrap": true
                    }
                ]
            }
        }]
    });

    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_only()
        .enable_http1()
        .build();
    let client: HrClient<_, HrFull<HrBytes>> = HrClient::builder(HrTokioExecutor::new()).build(https);
    let Ok(http_req) = HrRequest::builder()
        .method(HrMethod::POST)
        .uri(&webhook_url)
        .header("content-type", "application/json; charset=utf-8")
        .header("user-agent", "fdai-console-teams-probe/1.0")
        .body(HrFull::new(HrBytes::from(card_payload.to_string())))
    else {
        return settings_json_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({
                "ok": false,
                "error": "teams_req_build_failed",
                "secrets_exposed": false
            }),
        );
    };

    let started = std::time::Instant::now();
    match timeout(
        Duration::from_millis(TEAMS_HTTP_TIMEOUT_MS),
        client.request(http_req),
    )
    .await
    {
        Ok(Ok(resp)) => {
            let status_code = resp.status().as_u16();
            let ok = resp.status().is_success();
            let body_text = match timeout(
                Duration::from_millis(1500),
                HrLimited::new(resp.into_body(), TEAMS_MAX_BODY_BYTES).collect(),
            )
            .await
            {
                Ok(Ok(collected)) => String::from_utf8_lossy(&collected.to_bytes()).to_string(),
                _ => String::new(),
            };
            let latency_ms = started.elapsed().as_millis() as u64;
            let parsed_body = serde_json::from_str::<Value>(body_text.trim()).ok();
            let upstream_code = parsed_body
                .as_ref()
                .and_then(|v| v.pointer("/error/code").or_else(|| v.get("code")).and_then(Value::as_str))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.chars().take(64).collect::<String>());
            let upstream_msg = parsed_body
                .as_ref()
                .and_then(|v| v.pointer("/error/message").or_else(|| v.get("message")).and_then(Value::as_str))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.chars().filter(|c| !c.is_control() || *c == ' ').take(240).collect::<String>());
            let now_unix = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let now_iso = fdai_http_runtime::format_utc_rfc3339_now();
            let err_code = if ok {
                String::new()
            } else {
                upstream_code
                    .clone()
                    .unwrap_or_else(|| format!("http_{status_code}"))
            };
            let human_msg = if ok {
                String::from("Teams Adaptive Card test delivered.")
            } else if err_code.eq_ignore_ascii_case("WorkflowTriggerIsNotEnabled") {
                String::from(
                    "Teams Power Automate Workflow trigger is Suspended (WorkflowTriggerIsNotEnabled, HTTP 400). Enable the workflow in Power Automate or recreate the Teams Workflows webhook URL.",
                )
            } else if let Some(ref detail) = upstream_msg {
                format!("Teams webhook returned HTTP {status_code} ({err_code}): {detail}")
            } else {
                format!("Teams webhook returned HTTP {status_code} ({err_code}).")
            };
            if state.db.is_configured() && state.db.mutations_allowed() {
                let dlv_id = format!("dlv-teams-test-{now_unix}");
                let dlv_payload = json!({
                    "delivery_id": dlv_id,
                    "channel_kind": "teams",
                    "state": if ok { "delivered" } else { "failed" },
                    "attempt_count": 1,
                    "scope_ref": "settings:integrations:test",
                    "conversation_id": "test:teams-webhook",
                    "http_status": status_code,
                    "last_error_code": err_code,
                    "error_detail": upstream_msg.clone().unwrap_or_default(),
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
                        "settings.integrations.teams_test_delivery",
                        &format!("teams-test-dlv:{now_unix}"),
                    )
                    .await;
                let breaker_payload = json!({
                    "adapter_id": "adapter:teams-primary",
                    "channel_kind": "teams",
                    "mode": if ok { "closed" } else { "open" },
                    "reason": if ok {
                        String::from("healthy")
                    } else {
                        format!("{err_code} (HTTP {status_code})")
                    },
                    "updated_at": now_iso,
                    "execution_authority": false,
                    "secrets_exposed": false
                });
                let _ = state
                    .db
                    .execute_audited_kv_mutation(
                        "runtime:alert-channel-breaker:teams",
                        &breaker_payload.to_string(),
                        "console-operator",
                        "settings.integrations.teams_breaker_update",
                        &format!("teams-test-brk:{now_unix}"),
                    )
                    .await;
            }
            settings_json_response(
                if ok { StatusCode::OK } else { StatusCode::BAD_GATEWAY },
                json!({
                    "ok": ok,
                    "http_status": status_code,
                    "latency_ms": latency_ms,
                    "error": if ok { Value::Null } else { json!(err_code) },
                    "error_code": if ok { Value::Null } else { json!(err_code) },
                    "error_detail": if ok { Value::Null } else { json!(upstream_msg) },
                    "message": human_msg,
                    "webhook_url_masked": mask_webhook_url(&webhook_url),
                    "secrets_exposed": false
                }),
            )
        }
        Ok(Err(_)) => settings_json_response(
            StatusCode::BAD_GATEWAY,
            json!({
                "ok": false,
                "error": "teams_transport_error",
                "message": "Failed to reach Teams webhook endpoint.",
                "secrets_exposed": false
            }),
        ),
        Err(_) => settings_json_response(
            StatusCode::GATEWAY_TIMEOUT,
            json!({
                "ok": false,
                "error": "teams_request_timeout",
                "message": "Teams webhook request timed out.",
                "secrets_exposed": false
            }),
        ),
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct TeamsBotProvisionPlanRequest {
    pub(super) bot_display_name: Option<String>,
    pub(super) resource_group: Option<String>,
}

fn sanitize_az_bot_name(raw: &str) -> String {
    fdai_contracts::azure_naming::sanitize_caf_bot_name(raw)
}

fn is_safe_az_rg_name(raw: &str) -> bool {
    let t = raw.trim();
    !t.is_empty()
        && t.len() <= 90
        && t.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '(' | ')'))
}

async fn run_az_json(args: &[&str], timeout_secs: u64) -> Result<Value, String> {
    if cfg!(test) {
        return Err(String::from("az_cli_skipped_in_unit_test"));
    }
    let out = timeout(
        Duration::from_secs(timeout_secs),
        tokio::process::Command::new("az").args(args).output(),
    )
    .await
    .map_err(|_| String::from("az_cli_timeout"))?
    .map_err(|_| String::from("az_cli_unavailable"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let first_line = stderr
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("az_command_failed")
            .trim()
            .chars()
            .take(180)
            .collect::<String>();
        return Err(first_line);
    }
    serde_json::from_slice::<Value>(&out.stdout).map_err(|_| String::from("az_invalid_json"))
}

/// `POST /api/v1/settings/integrations/a1-channel/teams-bot-provision/plan`:
/// Read-only dry-run preflight that inspects the logged-in `az` Azure account, checks whether
/// the FDAI Teams Entra App Registration already exists, and returns an explicit provision plan.
pub(super) async fn api_settings_a1_teams_bot_provision_plan_post(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<TeamsBotProvisionPlanRequest>,
) -> Response {
    if let Err((status, code)) = verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await
    {
        return settings_auth_error_response("settings-integrations", status, code);
    }
    let display_name = sanitize_manifest_app_name(req.bot_display_name.as_deref());
    let bot_slug = sanitize_az_bot_name(&display_name.replace(' ', "-"));
    let requested_rg = req
        .resource_group
        .as_deref()
        .map(str::trim)
        .filter(|s| is_safe_az_rg_name(s))
        .map(ToString::to_string);

    let account = match run_az_json(&["account", "show", "--output", "json"], 10).await {
        Ok(v) => v,
        Err(reason) => {
            return settings_json_response(
                StatusCode::OK,
                json!({
                    "ok": false,
                    "can_auto_provision": false,
                    "reason": reason,
                    "message": "Azure CLI login (`az login`) is required for automatic Entra App / Azure Bot creation.",
                    "secrets_exposed": false
                }),
            );
        }
    };

    let tenant_id = account
        .get("tenantId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let subscription_name = account
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let subscription_id = account
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let user_name = account
        .pointer("/user/name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let existing_apps = run_az_json(
        &[
            "ad",
            "app",
            "list",
            "--display-name",
            &display_name,
            "--output",
            "json",
        ],
        12,
    )
    .await
    .ok();
    let existing_app_id = existing_apps
        .as_ref()
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|a| a.get("appId"))
        .and_then(Value::as_str)
        .filter(|s| is_valid_uuid_v4_shape(s))
        .map(ToString::to_string);

    let resolved_rg = if requested_rg.is_some() {
        requested_rg
    } else {
        run_az_json(&["group", "list", "--query", "[0].name", "--output", "json"], 10)
            .await
            .ok()
            .and_then(|v| v.as_str().map(ToString::to_string))
            .filter(|s| is_safe_az_rg_name(s))
    };

    let (_, redirect_uri, _, _, https_ready) = resolve_slack_oauth_state(&headers, None);
    let callback_endpoint = redirect_uri
        .as_deref()
        .and_then(|u| u.strip_suffix(SLACK_OAUTH_CALLBACK_PATH))
        .map(|b| format!("{b}/webhooks/teams/messages"));

    let mut actions: Vec<String> = Vec::new();
    if let Some(ref aid) = existing_app_id {
        actions.push(format!(
            "기존 Entra 앱({display_name} · {aid})을 재사용하고 콘솔에 자동 연결합니다."
        ));
    } else {
        actions.push(format!(
            "Entra ID에 단일 테넌트 앱 등록({display_name}) 및 서비스 주체(Service Principal)를 생성합니다."
        ));
    }
    if let Some(ref rg) = resolved_rg {
        actions.push(format!(
            "리소스 그룹({rg})에 Azure Bot({bot_slug}, F0 무료 티어) 및 Microsoft Teams 채널 연결을 구성합니다."
        ));
    }
    actions.push("생성된 Application (Client) ID와 Tenant ID를 콘솔과 Teams Manifest v1.17에 자동 반영합니다.".to_string());

    let _ = state.workspace_root.as_path();
    settings_json_response(
        StatusCode::OK,
        json!({
            "ok": true,
            "can_auto_provision": true,
            "dry_run": true,
            "bot_display_name": display_name,
            "bot_slug": bot_slug,
            "tenant_id": tenant_id,
            "subscription_id": subscription_id,
            "subscription_name": subscription_name,
            "signed_in_user": user_name,
            "existing_app_id": existing_app_id,
            "resource_group": resolved_rg,
            "https_callback_ready": https_ready,
            "callback_endpoint": callback_endpoint,
            "estimated_cost": "Entra App Registration (무료) + Azure Bot F0 (무료 티어)",
            "actions": actions,
            "secrets_exposed": false
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct TeamsBotProvisionApplyRequest {
    pub(super) confirmed: Option<bool>,
    pub(super) bot_display_name: Option<String>,
    pub(super) resource_group: Option<String>,
}

/// `POST /api/v1/settings/integrations/a1-channel/teams-bot-provision/apply`:
/// Requires explicit `confirmed: true` approval. Creates (or reuses idempotently) the Entra ID
/// App Registration + Service Principal and attempts Azure Bot F0 + Teams channel registration,
/// then persists the resulting `app_id` and `tenant_id` into Console settings KV.
pub(super) async fn api_settings_a1_teams_bot_provision_apply_post(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<TeamsBotProvisionApplyRequest>,
) -> Response {
    if let Err((status, code)) = verify_settings_mutation_auth(&headers, state.db.is_configured(), true).await
    {
        return settings_auth_error_response("settings-integrations", status, code);
    }
    if !state.db.settings_mutations_allowed() {
        return settings_json_response(
            StatusCode::FORBIDDEN,
            json!({
                "ok": false,
                "error": "settings_writes_disabled",
                "message": "Automatic bot provisioning requires FDAI_CONSOLE_V1_ALLOW_DB_WRITES=1.",
                "secrets_exposed": false
            }),
        );
    }
    if req.confirmed != Some(true) {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "ok": false,
                "error": "confirmation_required",
                "message": "Explicit operator confirmation (`confirmed: true`) is required before provisioning Azure resources.",
                "secrets_exposed": false
            }),
        );
    }

    let display_name = sanitize_manifest_app_name(req.bot_display_name.as_deref());
    let bot_slug = sanitize_az_bot_name(&display_name.replace(' ', "-"));

    let account = match run_az_json(&["account", "show", "--output", "json"], 10).await {
        Ok(v) => v,
        Err(reason) => {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "ok": false,
                    "error": "az_not_logged_in",
                    "message": format!("Azure CLI login required: {reason}"),
                    "secrets_exposed": false
                }),
            );
        }
    };
    let tenant_id = account
        .get("tenantId")
        .and_then(Value::as_str)
        .filter(|s| is_valid_uuid_v4_shape(s))
        .map(|s| s.to_ascii_lowercase());

    // 1. Reuse existing Entra App Registration if already present; otherwise create idempotently.
    let existing_id = run_az_json(
        &[
            "ad",
            "app",
            "list",
            "--display-name",
            &display_name,
            "--output",
            "json",
        ],
        12,
    )
    .await
    .ok()
    .and_then(|v| {
        v.as_array()?
            .first()?
            .get("appId")?
            .as_str()
            .filter(|s| is_valid_uuid_v4_shape(s))
            .map(|s| s.to_ascii_lowercase())
    });

    let (app_id, reused_existing) = match existing_id {
        Some(id) => (id, true),
        None => match run_az_json(
            &[
                "ad",
                "app",
                "create",
                "--display-name",
                &display_name,
                "--sign-in-audience",
                "AzureADMyOrg",
                "--output",
                "json",
            ],
            20,
        )
        .await
        {
            Ok(created) => match created
                .get("appId")
                .and_then(Value::as_str)
                .filter(|s| is_valid_uuid_v4_shape(s))
            {
                Some(id) => (id.to_ascii_lowercase(), false),
                None => {
                    return settings_json_response(
                        StatusCode::BAD_GATEWAY,
                        json!({
                            "ok": false,
                            "error": "entra_app_id_missing",
                            "message": "Entra app creation succeeded without returning a valid appId.",
                            "secrets_exposed": false
                        }),
                    );
                }
            },
            Err(err) => {
                return settings_json_response(
                    StatusCode::FORBIDDEN,
                    json!({
                        "ok": false,
                        "error": "entra_app_create_failed",
                        "message": format!("Entra 앱 자동 생성 권한이 없거나 실패했습니다: {err}"),
                        "secrets_exposed": false
                    }),
                );
            }
        },
    };

    // 2. Best-effort Service Principal creation (idempotent; succeeds or already exists).
    let _ = run_az_json(&["ad", "sp", "create", "--id", &app_id, "--output", "json"], 15).await;

    // 3. Best-effort Azure Bot F0 + Teams channel creation if a resource group is available.
    let rg_opt = req
        .resource_group
        .as_deref()
        .map(str::trim)
        .filter(|s| is_safe_az_rg_name(s))
        .map(ToString::to_string)
        .or_else(|| None);
    let mut bot_service_status = String::from("entra_app_ready_bot_optional");
    if let (Some(ref rg), Some(ref tid)) = (&rg_opt, &tenant_id) {
        let (_, redirect_uri, _, _, _) = resolve_slack_oauth_state(&headers, None);
        let endpoint = redirect_uri
            .as_deref()
            .and_then(|u| u.strip_suffix(SLACK_OAUTH_CALLBACK_PATH))
            .map(|b| format!("{b}/webhooks/teams/messages"))
            .unwrap_or_else(|| String::from("https://console.your-company.example/webhooks/teams/messages"));
        match run_az_json(
            &[
                "bot",
                "create",
                "--appid",
                &app_id,
                "--kind",
                "registration",
                "--name",
                &bot_slug,
                "--resource-group",
                rg,
                "--sku",
                "F0",
                "--app-type",
                "SingleTenant",
                "--tenant-id",
                tid,
                "--endpoint",
                &endpoint,
                "--output",
                "json",
            ],
            30,
        )
        .await
        {
            Ok(_) => {
                let _ = run_az_json(
                    &[
                        "bot",
                        "msteams",
                        "create",
                        "--name",
                        &bot_slug,
                        "--resource-group",
                        rg,
                        "--output",
                        "json",
                    ],
                    20,
                )
                .await;
                bot_service_status = format!("azure_bot_created:{rg}/{bot_slug}");
            }
            Err(err) => {
                bot_service_status = format!("entra_app_ready_bot_deferred:{err}");
            }
        }
    }

    // 4. Persist app_id & tenant_id into Console KV with two-phase audit record.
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
    obj.insert("teams_mode".to_string(), json!("azure_bot"));
    obj.insert("teams_app_id".to_string(), json!(app_id));
    if let Some(ref tid) = tenant_id {
        obj.insert("teams_tenant_id".to_string(), json!(tid));
    }
    obj.insert("secrets_exposed".to_string(), json!(false));
    obj.insert("execution_authority".to_string(), json!(false));
    let next_val = Value::Object(obj);
    let idem = extract_idempotency_key(&headers, "settings-a1-teams-bot-provision");
    let persisted = if state.db.is_configured() {
        state
            .db
            .execute_audited_kv_mutation(
                A1_BIDIRECTIONAL_KV_KEY,
                &next_val.to_string(),
                "console-v1-operator",
                "settings.integrations.a1_channel.teams_bot_provision",
                &idem,
            )
            .await
            .is_ok()
    } else {
        true
    };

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
            "persisted": persisted,
            "app_id": app_id,
            "tenant_id": tenant_id,
            "reused_existing": reused_existing,
            "bot_service_status": bot_service_status,
            "secrets_exposed": false,
            "a1_bidirectional": summary
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_teams_channel_link_and_rejects_invalid_urls() {
        let link = "https://teams.microsoft.com/l/channel/19%3Aabcdef123456%40thread.tacv2/Ops%20Alerts?groupId=11111111-2222-3333-4444-555555555555&tenantId=aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";
        let parsed = parse_teams_channel_link(link);
        assert!(parsed.is_some());
        if let Some(p) = parsed {
            assert_eq!(p.channel_id, "19:abcdef123456@thread.tacv2");
            assert_eq!(p.channel_name.as_deref(), Some("Ops Alerts"));
            assert_eq!(p.team_id.as_deref(), Some("11111111-2222-3333-4444-555555555555"));
            assert_eq!(p.tenant_id.as_deref(), Some("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"));
        }
        assert!(parse_teams_channel_link("http://127.0.0.1/l/channel/19:x@thread.tacv2").is_none());
        assert!(parse_teams_channel_link("https://evil.example.com/l/channel/19:x@thread.tacv2").is_none());
    }

    #[test]
    fn builds_valid_teams_manifest_v117() {
        let m = build_teams_manifest_json(
            Some("11111111-2222-3333-4444-555555555555"),
            "FDAI Operations",
            Some("console.example.com"),
        );
        assert_eq!(m.get("manifestVersion").and_then(Value::as_str), Some("1.17"));
        assert_eq!(
            m.get("id").and_then(Value::as_str),
            Some("11111111-2222-3333-4444-555555555555")
        );
    }

    #[test]
    fn sanitize_az_bot_name_enforces_microsoft_caf_bot_prefix() {
        assert_eq!(sanitize_az_bot_name("FDAI Approval Bot"), "bot-fdai-approval-bot");
        assert_eq!(sanitize_az_bot_name("bot-fdai-custom"), "bot-fdai-custom");
        assert_eq!(sanitize_az_bot_name("  "), "bot-fdai-ops-teams");
    }

    #[test]
    fn build_teams_summary_tracks_mode_specific_step2_and_missing_requirements() {
        let headers = HeaderMap::new();
        let saved_bot_only = json!({
            "teams_mode": "azure_bot",
            "teams_app_id": "11111111-2222-3333-4444-555555555555",
            "teams_tenant_id": "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"
        });
        let bot_summary = build_teams_summary(&headers, Some(&saved_bot_only), None);
        assert_eq!(bot_summary.get("mode").and_then(Value::as_str), Some("azure_bot"));
        assert_eq!(bot_summary.get("step2_ready").and_then(Value::as_bool), Some(false));
        assert_eq!(bot_summary.get("bot_ready").and_then(Value::as_bool), Some(false));
        assert_eq!(
            bot_summary.get("can_send_test_card").and_then(Value::as_bool),
            Some(false)
        );
        let missing = bot_summary
            .get("missing_requirements")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert!(missing.iter().any(|v| v.as_str() == Some("channel_link")));
        assert!(missing.iter().any(|v| v.as_str() == Some("https_endpoint")));

        let saved_bot_with_channel = json!({
            "teams_mode": "azure_bot",
            "teams_app_id": "11111111-2222-3333-4444-555555555555",
            "teams_tenant_id": "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
            "teams_team_id": "22222222-3333-4444-5555-666666666666",
            "teams_channel_id": "19:abcdef123456@thread.tacv2"
        });
        let bot_ch_summary = build_teams_summary(&headers, Some(&saved_bot_with_channel), None);
        assert_eq!(bot_ch_summary.get("step2_ready").and_then(Value::as_bool), Some(true));
        assert_eq!(bot_ch_summary.get("bot_ready").and_then(Value::as_bool), Some(false));
    }
}
