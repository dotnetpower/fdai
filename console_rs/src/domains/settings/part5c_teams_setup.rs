// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part5c_teams_setup`: Simplified Microsoft Teams setup backend.
//!
//! A Teams Workflows webhook (`FDAI_TEAMS_OPS_ENDPOINT`, stored with a `0600` atomic write and
//! checked by `is_safe_webhook_url`) delivers alerts and links to the console. A channel link
//! supplies the channel name and ids.
//!
//! Teams is one-way. No FDAI service receives messages from a Teams bot, so this module neither
//! creates an Azure Bot nor reports one as connected. Approvals are given in the console.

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

pub(super) fn lookup_teams_env_var(workspace_root: Option<&Path>, key: &str) -> Option<String> {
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

    let missing_requirements: Vec<&str> = if webhook_configured { Vec::new() } else { vec!["webhook_url"] };

    json!({
        "mode": "workflows_webhook",
        "ready": webhook_configured,
        "two_way_available": false,
        "can_send_test_card": webhook_configured,
        "missing_requirements": missing_requirements,
        "webhook_configured": webhook_configured,
        "webhook_url_masked": webhook_url_masked,
        "app_id": app_id,
        "tenant_id": tenant_id,
        "team_id": team_id,
        "channel_id": channel_id,
        "channel_name": channel_name,
        "channel_url": channel_url,
        "secrets_exposed": false
    })
}

const CHANNEL_KEYS: [&str; 4] = ["teams_team_id", "teams_channel_id", "teams_channel_name", "teams_channel_url"];

/// A new webhook address can belong to another channel, so the name of the earlier one must go.
fn forget_channel(saved: &mut serde_json::Map<String, Value>) {
    for key in CHANNEL_KEYS {
        saved.remove(key);
    }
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
    super::part5f_alert_mail::remember_console_address(&state, &headers, &actor).await;

    let raw_webhook = req
        .webhook_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let other_address = raw_webhook.is_some_and(|wh| {
        lookup_teams_env_var(Some(state.workspace_root.as_path()), "FDAI_TEAMS_OPS_ENDPOINT").as_deref() != Some(wh)
    });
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
    // An earlier version could save the two-way bot mode, which no service supports.
    obj.remove("teams_mode");
    if let Some(ref aid) = validated_app_id {
        obj.insert("teams_app_id".to_string(), json!(aid));
    }
    if let Some(ref tid) = validated_tenant_id {
        obj.insert("teams_tenant_id".to_string(), json!(tid));
    }
    if other_address || parsed_link.is_some() {
        forget_channel(&mut obj);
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
        let value = obj.get(key).and_then(Value::as_str);
        let saved = fdai_contracts::runtime_settings::var(name).ok();
        // A channel that was forgotten is cleared here, too. The other values only change.
        let forgotten = other_address && CHANNEL_KEYS.contains(&key) && saved.is_some();
        if saved.as_deref() == value || (value.is_none() && !forgotten) {
            continue;
        }
        if let Err(response) = save_environment_setting(&state, name, value, &actor, &idem).await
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
pub(super) struct TeamsSendTestRequest {}

/// Sends a real Adaptive Card v1.4 test card to `FDAI_TEAMS_OPS_ENDPOINT` (SSRF-checked HTTPS only).
pub(super) async fn api_settings_a1_teams_send_test_post(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(_): Json<TeamsSendTestRequest>,
) -> Response {
    let actor = match verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await {
        Ok(actor) => actor,
        Err((status, code)) => {
            return settings_auth_error_response("settings-integrations", status, code);
        }
    };
    super::part5f_alert_mail::remember_console_address(&state, &headers, &actor).await;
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
            saved_kv.as_ref(),
            Some(state.workspace_root.as_path()),
        );
        let missing = teams_summary
            .get("missing_requirements")
            .cloned()
            .unwrap_or_else(|| json!(["webhook_url"]));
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

    // The test looks like the alerts that follow, so that nobody waits for a different message.
    let saved = repos::settings::fetch_kv_exact(&state.db, "settings:integrations:v1").await.ok().flatten().map(|(value, _)| value);
    let card_payload = fdai_adapter_cloud::alert_mail::chat::teams_card(&super::part5g_telegram_setup::example_chat_alert(saved.as_ref()));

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
            record_teams_test(&state, &actor, &TeamsTest {
                ok,
                http_status: Some(status_code),
                code: &err_code,
                detail: upstream_msg.as_deref().unwrap_or_default(),
                latency_ms,
            })
            .await;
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
        Ok(Err(_)) => {
            not_reached(&state, &actor, &webhook_url, "teams_transport_error", "webhook_transport_error", started).await
        }
        Err(_) => {
            not_reached(&state, &actor, &webhook_url, "teams_request_timeout", "webhook_timeout", started).await
        }
    }
}

fn teams_address(state: &AppState) -> Option<String> {
    lookup_teams_env_var(Some(state.workspace_root.as_path()), "FDAI_TEAMS_OPS_ENDPOINT").filter(|url| is_safe_webhook_url(url))
}

pub(crate) fn has_teams_address(state: &AppState) -> bool {
    teams_address(state).is_some()
}

/// Posts one card to the channel that the alerts go to. The address stays here, because it is a secret.
pub(crate) async fn send_teams_card(state: &AppState, card: &Value) -> Result<(), &'static str> {
    let address = teams_address(state).ok_or("teams_not_configured")?;
    let request = HrRequest::builder()
        .method(HrMethod::POST)
        .uri(&address)
        .header("content-type", "application/json; charset=utf-8")
        .header("user-agent", "fdai-console/1.0")
        .body(HrFull::new(HrBytes::from(card.to_string())))
        .map_err(|_| "teams_not_configured")?;
    if cfg!(test) {
        return Ok(());
    }
    let https = HttpsConnectorBuilder::new().with_webpki_roots().https_only().enable_http1().build();
    let client: HrClient<_, HrFull<HrBytes>> = HrClient::builder(HrTokioExecutor::new()).build(https);
    match timeout(Duration::from_millis(TEAMS_HTTP_TIMEOUT_MS), client.request(request)).await {
        Ok(Ok(answer)) if answer.status().is_success() => Ok(()),
        Ok(Ok(_)) => Err("teams_refused"),
        _ => Err("teams_not_reached"),
    }
}

/// The message did not get to the address. One plain connection tells whether the network is the reason.
async fn not_reached(
    state: &AppState,
    actor: &str,
    webhook_url: &str,
    error: &str,
    code: &str,
    started: std::time::Instant,
) -> Response {
    let latency_ms = started.elapsed().as_millis() as u64;
    let (host, port) = fdai_contracts::outbound_addresses::host_and_port(webhook_url).unwrap_or_default();
    let cause = fdai_http_runtime::outbound_paths::check_once(&host, port).await.err();
    record_teams_test(state, actor, &TeamsTest { ok: false, http_status: None, code, detail: &host, latency_ms }).await;
    settings_json_response(
        StatusCode::BAD_GATEWAY,
        json!({
            "ok": false,
            "error": error,
            "error_code": code,
            "error_detail": host,
            "blocked": cause.map(|cause| json!({ "host": host, "port": port, "cause": cause })),
            "latency_ms": latency_ms,
            "message": "The Teams address could not be reached.",
            "secrets_exposed": false
        }),
    )
}

struct TeamsTest<'a> {
    ok: bool,
    http_status: Option<u16>,
    code: &'a str,
    detail: &'a str,
    latency_ms: u64,
}

/// Keeps the result in the sent alerts, so that the screen shows a broken connection until a message gets through.
async fn record_teams_test(state: &AppState, actor: &str, test: &TeamsTest<'_>) {
    if !state.db.is_configured() || !state.db.mutations_allowed() {
        return;
    }
    let now_unix = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let now_iso = fdai_http_runtime::format_utc_rfc3339_now();
    let id = format!("dlv-teams-test-{now_unix}");
    let delivery = json!({
        "delivery_id": id,
        "channel_kind": "teams",
        "state": if test.ok { "delivered" } else { "failed" },
        "attempt_count": 1,
        "scope_ref": "settings:integrations:test",
        "conversation_id": "test:teams-webhook",
        "http_status": test.http_status,
        "last_error_code": test.code,
        "error_detail": test.detail,
        "latency_ms": test.latency_ms,
        "duplicate_risk": false,
        "created_at": now_iso,
        "terminal_at": now_iso,
        "execution_authority": false,
        "secrets_exposed": false
    });
    let reason = match test.http_status {
        _ if test.ok => String::from("healthy"),
        Some(status) => format!("{} (HTTP {status})", test.code),
        None => test.code.to_string(),
    };
    let breaker = json!({
        "adapter_id": "adapter:teams-primary",
        "channel_kind": "teams",
        "mode": if test.ok { "closed" } else { "open" },
        "reason": reason,
        "updated_at": now_iso,
        "execution_authority": false,
        "secrets_exposed": false
    });
    for (key, value, action, idem) in [
        (format!("runtime:alert-delivery:{id}"), delivery, "settings.integrations.teams_test_delivery", format!("teams-test-dlv:{now_unix}")),
        (String::from("runtime:alert-channel-breaker:teams"), breaker, "settings.integrations.teams_breaker_update", format!("teams-test-brk:{now_unix}")),
    ] {
        let _ = state.db.execute_audited_kv_mutation(&key, &value.to_string(), actor, action, &idem).await;
    }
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
    fn a_new_address_does_not_keep_the_name_of_the_earlier_channel() {
        let mut saved = json!({
            "provider": "slack",
            "teams_tenant_id": "00000000-0000-4000-8000-000000000001",
            "teams_team_id": "00000000-0000-4000-8000-000000000002",
            "teams_channel_id": "19:abc@thread.tacv2",
            "teams_channel_name": "Ops Alerts",
            "teams_channel_url": "https://teams.microsoft.com/l/channel/x"
        });
        forget_channel(saved.as_object_mut().expect("object"));
        assert_eq!(
            saved,
            json!({"provider": "slack", "teams_tenant_id": "00000000-0000-4000-8000-000000000001"})
        );
    }

    #[test]
    fn a_saved_bot_is_never_reported_as_connected() {
        let saved_bot = json!({
            "teams_mode": "azure_bot",
            "teams_app_id": "11111111-2222-3333-4444-555555555555",
            "teams_tenant_id": "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
            "teams_team_id": "22222222-3333-4444-5555-666666666666",
            "teams_channel_id": "19:abcdef123456@thread.tacv2"
        });
        let summary = build_teams_summary(Some(&saved_bot), None);
        assert_eq!(summary["mode"], "workflows_webhook");
        assert_eq!(summary["ready"], false);
        assert_eq!(summary["two_way_available"], false);
        assert_eq!(summary["can_send_test_card"], false);
        assert_eq!(summary["missing_requirements"], json!(["webhook_url"]));
    }

    #[test]
    fn no_service_is_told_to_send_teams_messages_to_an_address_that_nothing_serves() {
        let this_file = include_str!("part5c_teams_setup.rs");
        let path = ["/webhooks/teams", "/messages"].concat();
        assert!(!this_file.contains(&path));
    }
}
