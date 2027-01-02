// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part1_diagnostic_http_client` split from `settings`.

#[allow(unused_imports)]
use super::*;

#[cfg(test)]
pub(super) const TEMPLATE: &str = crate::template_loader::EMBEDDED_SETTINGS;

pub(super) const PANELS: [&str; 10] = [
    "settings-general",
    "settings-environment",
    "settings-provision",
    "settings-scope",
    "settings-models",
    "settings-runtime",
    "settings-iam",
    "settings-integrations",
    "settings-diagnostics",
    "settings-memory",
];

pub(super) const MAX_AUTH_HEADER_LEN: usize = 4096;
pub(super) const MAX_ID_LEN: usize = 128;
pub(super) const MAX_REASON_LEN: usize = 1000;
pub(super) const MAX_QUERY_LEN: usize = 256;
pub(super) const MAX_POLICY_DEPTH: usize = 4;
pub(super) const MAX_POLICY_KEYS: usize = 32;
pub(super) const MAX_POLICY_BYTES: usize = 4096;
pub(super) const MAX_CONCURRENT_DIAGNOSTIC_PROBES: usize = 8;

pub(super) const ALLOWED_LOCALES: [&str; 2] = ["ko", "en"];
pub(super) const ALLOWED_ANSWER_DETAILS: [&str; 3] = ["concise", "standard", "detailed"];
pub(super) const ALLOWED_ANSWER_FORMATS: [&str; 7] = [
    "mixed",
    "prose",
    "bullets",
    "steps",
    "checklist",
    "table",
    "executive",
];
pub(super) const ALLOWED_AUTONOMY_PROFILES: [&str; 6] = [
    "multi-operator-shadow",
    "standard-shadow",
    "single-operator-prod",
    "single-operator-dev",
    "strict-readonly",
    "enforced-guarded",
];
pub(super) const ALLOWED_MEMORY_SCOPES: [&str; 4] =
    ["all", "subscription", "resource-group", "resource"];
pub(super) const ALLOWED_IANA_AREAS: [&str; 11] = [
    "Africa",
    "America",
    "Antarctica",
    "Arctic",
    "Asia",
    "Atlantic",
    "Australia",
    "Etc",
    "Europe",
    "Indian",
    "Pacific",
];

pub(super) static DIAG_HTTP_CLIENT: OnceLock<Client<ServiceHttpConnector, Full<Bytes>>> =
    OnceLock::new();
pub(super) static DIAG_SEMAPHORE: OnceLock<Semaphore> = OnceLock::new();

pub(super) fn diagnostic_http_client() -> &'static Client<ServiceHttpConnector, Full<Bytes>> {
    DIAG_HTTP_CLIENT.get_or_init(|| {
        build_service_http_client(
            Duration::from_millis(1_500),
            16,
            Duration::from_secs(60),
        )
    })
}

pub(super) fn diagnostic_semaphore() -> &'static Semaphore {
    DIAG_SEMAPHORE.get_or_init(|| Semaphore::new(MAX_CONCURRENT_DIAGNOSTIC_PROBES))
}

pub(super) fn settings_persistence_failure(panel: &str, error: &str) -> Response {
    let reason = match error {
        "db_unconfigured"
        | "runtime_5432_write_guard"
        | "pg_mutation_timeout"
        | "db_semaphore_closed" => error,
        _ => "database_write_failed",
    };
    eprintln!("settings_persistence_failed panel={panel} reason={reason}");
    settings_json_response(
        StatusCode::SERVICE_UNAVAILABLE,
        json!({
            "domain": "settings",
            "panel": panel,
            "error": "settings_persistence_failed",
            "message": "Settings were not saved. Check database write guards and retry after recovery.",
            "reason": reason,
            "persisted": false
        }),
    )
}

pub(super) fn is_empty_for_enrichment(val: &Value, treat_zero_as_empty: bool) -> bool {
    match val {
        Value::Null => true,
        Value::String(s) => s.trim().is_empty(),
        Value::Array(arr) => arr.is_empty(),
        Value::Object(map) => map.is_empty(),
        Value::Number(n) if treat_zero_as_empty => {
            n.as_i64() == Some(0) || n.as_u64() == Some(0) || n.as_f64() == Some(0.0)
        }
        _ => false,
    }
}

/// Enriches `target` object with non-empty fields from `fallback` without overwriting
/// populated upstream values or booleans. Preserves array vs numeric types when filling
/// empty `[]` or `0` count fields from upstream responses.
pub(super) fn enrich_json_object(
    target: &mut Map<String, Value>,
    fallback: &Map<String, Value>,
) -> bool {
    let mut enriched = false;
    for (key, fb_val) in fallback {
        if is_empty_for_enrichment(fb_val, false) {
            continue;
        }
        match target.get_mut(key) {
            None => {
                target.insert(key.clone(), fb_val.clone());
                enriched = true;
            }
            Some(cur) => {
                if let (Some(cur_obj), Some(fb_obj)) = (cur.as_object_mut(), fb_val.as_object()) {
                    if cur_obj.is_empty() {
                        *cur = fb_val.clone();
                        enriched = true;
                    } else if enrich_json_object(cur_obj, fb_obj) {
                        enriched = true;
                    }
                } else if cur.is_array() {
                    if cur.as_array().is_some_and(Vec::is_empty)
                        && fb_val.as_array().is_some_and(|a| !a.is_empty())
                    {
                        *cur = fb_val.clone();
                        enriched = true;
                    }
                } else if cur.is_number() && is_empty_for_enrichment(cur, true) {
                    if fb_val.is_number() && !is_empty_for_enrichment(fb_val, true) {
                        *cur = fb_val.clone();
                        enriched = true;
                    } else if let Some(fb_arr) = fb_val.as_array() {
                        if !fb_arr.is_empty() {
                            *cur = json!(fb_arr.len());
                            enriched = true;
                        }
                    }
                } else if is_empty_for_enrichment(cur, false)
                    && !is_empty_for_enrichment(fb_val, true)
                {
                    *cur = fb_val.clone();
                    enriched = true;
                }
            }
        }
    }
    enriched
}

pub(super) fn enrich_json_value(target: &mut Value, fallback: &Value) -> bool {
    match (target.as_object_mut(), fallback.as_object()) {
        (Some(t), Some(f)) => enrich_json_object(t, f),
        _ => false,
    }
}

pub(super) fn models_needs_resolved_enrichment(val: &Value) -> bool {
    let Some(obj) = val.as_object() else {
        return true;
    };
    for key in ["capabilities", "endpoint_inventory", "model_routing"] {
        if obj
            .get(key)
            .map(|v| is_empty_for_enrichment(v, true))
            .unwrap_or(true)
        {
            return true;
        }
    }
    obj.get("region")
        .map(|v| is_empty_for_enrichment(v, false))
        .unwrap_or(true)
        || obj
            .get("narrator")
            .map(|v| is_empty_for_enrichment(v, false))
            .unwrap_or(true)
}

pub(super) fn settings_json_response(status: StatusCode, payload: Value) -> Response {
    (
        status,
        [
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
        ],
        Json(payload),
    )
        .into_response()
}

pub(super) fn has_control_chars(s: &str) -> bool {
    s.chars().any(char::is_control)
}

pub fn panel_ids() -> &'static [&'static str] {
    &PANELS
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/settings", get(page_settings))
        .route("/api/v1/settings/summary", get(api_settings_summary))
        .route("/api/v1/settings/overlay", get(api_settings_overlay))
        .route(
            "/api/v1/settings/general",
            get(api_settings_general_get).patch(api_settings_general_patch),
        )
        .route(
            "/api/v1/settings/environment",
            get(api_settings_environment),
        )
        .route(
            "/api/v1/settings/environment/variables",
            get(api_settings_environment_variables)
                .patch(api_settings_environment_variables_patch),
        )
        .route(
            "/api/v1/settings/models",
            get(api_settings_models).patch(api_settings_models_patch),
        )
        .route(
            "/api/v1/settings/models/validate-t2",
            post(api_settings_models_validate_t2),
        )
        .route(
            "/api/v1/settings/models/deployments",
            post(api_settings_models_deployment_create),
        )
        .route(
            "/api/v1/settings/models/deployments/delete",
            post(api_settings_models_deployment_delete),
        )
        .route(
            "/api/v1/settings/models/azure-deployments",
            get(api_settings_models_azure_deployments),
        )
        .route(
            "/api/v1/settings/models/arm-catalog",
            get(api_settings_models_arm_catalog),
        )
        .route(
            "/api/v1/settings/models/provision/plan",
            post(api_settings_models_provision_plan),
        )
        .route(
            "/api/v1/settings/models/provision/apply",
            post(api_settings_models_provision_apply),
        )
        .route(
            "/api/v1/settings/models/provision/jobs",
            get(api_settings_models_provision_jobs),
        )
        .route(
            "/api/v1/settings/models/provision/cancel",
            post(api_settings_models_provision_cancel),
        )
        .route(
            "/api/v1/settings/models/t1-probe",
            get(api_settings_models_t1_probe_get).patch(api_settings_models_t1_probe_patch),
        )
        .route(
            "/api/v1/settings/models/t1-probe/run",
            post(api_settings_models_t1_probe_run),
        )
        .route(
            "/api/v1/settings/runtime",
            get(api_settings_runtime_get).patch(api_settings_runtime_patch),
        )
        .route("/api/v1/settings/iam", get(api_settings_iam))
        .route(crate::directory_search::URL, get(crate::directory_search::api_search))
        .route(
            "/api/v1/settings/iam/azure-groups",
            get(api_settings_iam_azure_groups_get).patch(api_settings_iam_azure_groups_patch),
        )
        .route(
            "/api/v1/settings/iam/identities",
            get(api_settings_iam_identities_get),
        )
        .route(
            "/api/v1/settings/iam/identities/export",
            get(api_settings_iam_identities_export),
        )
        .route(
            "/api/v1/settings/iam/vm-forensic-danger-zone",
            get(api_settings_iam_vm_forensic_get).patch(api_settings_iam_vm_forensic_patch),
        )
        .route(
            "/api/v1/settings/iam/vm-forensic-danger-zone/evaluate",
            post(api_settings_iam_vm_forensic_evaluate),
        )
        .route(
            "/api/v1/settings/azure-scope",
            get(api_settings_azure_scope_get)
                .put(api_settings_azure_scope_put)
                .delete(api_settings_azure_scope_delete),
        )
        .route(
            "/api/v1/settings/azure-scope/subscriptions",
            get(api_settings_azure_scope_subscriptions),
        )
        .route(
            "/api/v1/settings/azure-scope/resource-groups",
            get(api_settings_azure_scope_resource_groups),
        )
        .route(
            "/api/v1/settings/discovery-readiness",
            get(api_settings_discovery_readiness),
        )
        .merge(super::part12_first_discovery::router())
        .merge(super::part13_self_observation::router())
        .merge(super::part15_log_setup::router())
        .merge(super::part14_self_health::router())
        .merge(super::part14e_own_backup::router())
        .merge(super::part15_diagnostic_file::router())
        .merge(super::part16_vulnerability_data::router())
        .merge(super::part17_firewall_needs::router())
        .merge(super::part18_mcp_connections::router())
        .merge(super::part19_alert_desks::router())
        .route(
            "/api/v1/settings/telemetry-governance",
            get(api_settings_telemetry_governance_get),
        )
        .route(
            "/api/v1/settings/iam/users",
            post(api_settings_iam_user_assign),
        )
        .route(
            "/api/v1/settings/iam/users/revoke",
            post(api_settings_iam_user_revoke),
        )
        .route(
            "/api/v1/settings/iam/requests",
            post(api_settings_iam_request_create),
        )
        .route(
            "/api/v1/settings/iam/assignments",
            post(api_settings_iam_assignment_upsert),
        )
        .route(
            "/api/v1/settings/iam/assignments/revoke",
            post(api_settings_iam_assignment_revoke),
        )
        .route(
            "/api/v1/settings/iam/decisions",
            post(api_settings_iam_decision),
        )
        .route(
            "/api/v1/settings/integrations",
            get(api_settings_integrations_get)
                .patch(api_settings_integrations_patch)
                .post(api_settings_integrations_test),
        )
        .route(
            "/api/v1/settings/integrations/test",
            post(api_settings_integrations_test),
        )
        .route(
            "/api/v1/settings/integrations/ocr-benchmark/samples",
            get(api_settings_integrations_ocr_samples),
        )
        .route(
            "/api/v1/settings/integrations/ocr-benchmark",
            post(api_settings_integrations_ocr_benchmark),
        )
        .route(
            "/api/v1/settings/integrations/a1-channel",
            get(api_settings_a1_channel_get).patch(api_settings_a1_channel_patch),
        )
        .route(
            "/api/v1/settings/integrations/a1-channel/slack-tokens",
            post(api_settings_a1_slack_tokens_post),
        )
        .route(
            "/api/v1/settings/integrations/a1-channel/slack-channels",
            get(api_settings_a1_slack_channels_get),
        )
        .route(
            "/api/v1/settings/integrations/a1-channel/slack-channel-select",
            post(api_settings_a1_slack_channel_select_post),
        )
        .route(
            "/api/v1/settings/integrations/a1-channel/slack-auto-map-self",
            post(api_settings_a1_slack_auto_map_self_post),
        )
        .route(
            "/api/v1/settings/integrations/a1-channel/slack-send-test",
            post(api_settings_a1_slack_send_test_post),
        )
        .route(
            "/api/v1/settings/integrations/a1-channel/teams-config",
            post(api_settings_a1_teams_config_post),
        )
        .route(
            "/api/v1/settings/integrations/a1-channel/teams-send-test",
            post(api_settings_a1_teams_send_test_post),
        )
        .route(
            "/api/v1/settings/integrations/a1-channel/teams-parse-link",
            post(api_settings_a1_teams_parse_link_post),
        )
        .route(
            "/api/v1/settings/integrations/a1-channel/telegram-config",
            post(api_settings_a1_telegram_config_post),
        )
        .route(
            "/api/v1/settings/integrations/a1-channel/telegram-chats",
            post(api_settings_a1_telegram_chats_post),
        )
        .route(
            "/api/v1/settings/integrations/a1-channel/telegram-send-test",
            post(api_settings_a1_telegram_send_test_post),
        )
        .route("/setup/mail-approval", get(page_graph_mail_approval))
        .route(
            "/api/v1/settings/integrations/graph-mail",
            get(api_settings_graph_mail_get).patch(api_settings_graph_mail_patch),
        )
        .route(
            "/api/v1/settings/integrations/graph-mail/check",
            post(api_settings_graph_mail_check),
        )
        .route(
            "/api/v1/settings/integrations/graph-mail/test-mail",
            post(api_settings_graph_mail_test),
        )
        .route(
            "/api/v1/settings/integrations/alert-mail-preview",
            get(api_settings_alert_mail_preview),
        )
        .route(
            "/api/v1/settings/integrations/mail-sign-in",
            get(api_settings_mail_sign_in_get).patch(api_settings_mail_sign_in_patch),
        )
        .route(
            "/api/v1/settings/integrations/mail-sign-in/live",
            get(api_settings_mail_sign_in_live),
        )
        .route(
            "/api/v1/settings/integrations/mail-sign-in/link",
            post(api_settings_mail_sign_in_link),
        )
        .route(
            "/api/v1/settings/integrations/mail-sign-in/check",
            post(api_settings_mail_sign_in_check),
        )
        .route(
            "/api/v1/settings/integrations/webhooks",
            post(api_settings_integrations_webhook_register),
        )
        .route(
            "/api/v1/settings/integrations/webhooks/delete",
            post(api_settings_integrations_webhook_delete),
        )
        .route(
            "/api/v1/settings/integrations/slack/oauth/config",
            get(api_settings_slack_oauth_config).patch(api_settings_slack_oauth_config_patch),
        )
        .route(
            "/api/v1/settings/integrations/slack/oauth/start",
            post(api_settings_slack_oauth_start),
        )
        .route(
            "/api/v1/settings/integrations/slack/oauth/callback",
            get(api_settings_slack_oauth_callback),
        )
        .route(
            "/api/v1/settings/diagnostics",
            get(api_settings_diagnostics),
        )
        .route(
            "/api/v1/settings/memory",
            get(api_settings_memory).post(api_settings_memory_create),
        )
        .route(
            "/api/v1/settings/memory/extend",
            post(api_settings_memory_extend),
        )
        .route(
            "/api/v1/settings/memory/delete",
            post(api_settings_memory_delete),
        )
}

pub(super) fn extract_auth(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= MAX_AUTH_HEADER_LEN && !has_control_chars(s))
}

pub(super) fn extract_idempotency_key(headers: &HeaderMap, prefix: &str) -> String {
    if let Some(raw) = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
    {
        if !raw.is_empty() && raw.len() <= MAX_ID_LEN && !has_control_chars(raw) {
            return raw.to_string();
        }
    }
    let epoch_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("{prefix}-{epoch_ms}")
}

pub(super) fn sanitize_kv_segment(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .take(96)
        .collect();
    if cleaned.is_empty() {
        "default".to_string()
    } else {
        cleaned
    }
}

pub(super) fn is_valid_email_addr(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 254 || has_control_chars(trimmed) {
        return false;
    }
    if trimmed.chars().any(char::is_whitespace) {
        return false;
    }
    let Some((local, domain)) = trimmed.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && !domain.contains('@')
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
}

pub(super) fn overlay_contract_json() -> Value {
    json!({
        "contract_version": "v4.1",
        "modal_id": "settings-overlay",
        "scrim_id": "fdaiSettingsOverlayScrim",
        "role": "dialog",
        "aria_modal": true,
        "shortcut": "Ctrl+,",
        "close_keys": ["Escape"],
        "focus_restore": true,
        "dirty_guard": true,
        "readable_form_max_width_px": 860,
        "full_page_route_template": "/settings/{panel_slug}",
        "labs_route_template": "/labs/{panel_id}",
        "groups": [
            {
                "id": "general-env",
                "title": "일반 · 실행 환경",
                "tabs": [
                    { "id": "settings-general", "label": "일반", "endpoint": "/api/v1/settings/general", "methods": ["GET", "PATCH"] },
                    { "id": "settings-environment", "label": "실행 환경 · 수집기", "endpoint": "/api/v1/settings/environment", "methods": ["GET"] },
                    { "id": "settings-provision", "label": "배포 · 초기 설정", "endpoint": "/api/v1/operations/provision", "methods": ["GET"] },
                    { "id": "settings-scope", "label": "관제 범위", "endpoint": "/api/v1/settings/azure-scope", "methods": ["GET", "PUT", "DELETE"] }
                ]
            },
            {
                "id": "models-runtime",
                "title": "AI 모델 · 운영 정책",
                "tabs": [
                    { "id": "settings-models", "label": "AI 모델", "endpoint": "/api/v1/settings/models", "methods": ["GET", "POST /validate-t2"] },
                    { "id": "settings-runtime", "label": "운영 정책", "endpoint": "/api/v1/settings/runtime", "methods": ["GET", "PATCH"] }
                ]
            },
            {
                "id": "iam",
                "title": "사용자 · 권한",
                "tabs": [
                    { "id": "settings-iam", "label": "사용자 · 권한", "endpoint": "/api/v1/settings/iam", "methods": ["GET", "POST /decisions"] }
                ]
            },
            {
                "id": "integrations",
                "title": "외부 연동",
                "tabs": [
                    { "id": "settings-integrations", "label": "외부 연동", "endpoint": "/api/v1/settings/integrations", "methods": ["GET", "POST /test"] }
                ]
            },
            {
                "id": "diagnostics-memory",
                "title": "상태 진단 · 운영 메모",
                "tabs": [
                    { "id": "settings-diagnostics", "label": "시스템 상태 진단", "endpoint": "/api/v1/settings/diagnostics", "methods": ["GET"], "read_only": true },
                    { "id": "settings-memory", "label": "저장된 운영 메모", "endpoint": "/api/v1/settings/memory", "methods": ["GET", "POST /extend", "POST /delete"] }
                ]
            }
        ]
    })
}

/// Validates an IANA timezone identifier strictly without external dependencies.
/// Rejects path traversal, whitespace, unknown areas, and (when `/usr/share/zoneinfo` is present)
/// nonexistent zone files.
pub fn is_valid_iana_timezone(raw: &str) -> bool {
    let tz = raw.trim();
    if tz.is_empty() || tz.len() > 64 {
        return false;
    }
    if tz.contains("..") || tz.starts_with('/') || tz.ends_with('/') || tz.contains('\\') {
        return false;
    }
    if tz == "UTC" || tz == "Etc/UTC" || tz == "Etc/GMT" {
        return true;
    }
    if let Some(offset) = tz
        .strip_prefix("Etc/GMT+")
        .or_else(|| tz.strip_prefix("Etc/GMT-"))
    {
        if let Ok(hours) = offset.parse::<u8>() {
            return (1..=14).contains(&hours);
        }
        return false;
    }

    let segments: Vec<&str> = tz.split('/').collect();
    if !(2..=3).contains(&segments.len()) {
        return false;
    }
    let area = segments[0];
    if !ALLOWED_IANA_AREAS.contains(&area) {
        return false;
    }
    for seg in &segments[1..] {
        if seg.is_empty() || seg.len() > 32 {
            return false;
        }
        let first_ok = seg
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphabetic() || b.is_ascii_digit());
        if !first_ok {
            return false;
        }
        if !seg
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'+'))
        {
            return false;
        }
    }

    let zoneinfo_root = Path::new("/usr/share/zoneinfo");
    if zoneinfo_root.is_dir() {
        let candidate = zoneinfo_root.join(tz);
        return candidate.is_file();
    }
    true
}

/// Masks a webhook URL so userinfo, secret path tokens, query parameters, and fragments
/// are never echoed in responses.
pub fn mask_webhook_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let without_frag = trimmed.split('#').next().unwrap_or(trimmed);
    let without_query = without_frag.split('?').next().unwrap_or(without_frag);
    let Some((scheme, rest)) = without_query.split_once("://") else {
        return "****".to_string();
    };
    let mut parts = rest.splitn(2, '/');
    let authority = parts.next().unwrap_or("");
    // Strip any userinfo (`user:pass@`) before masking so credentials never appear.
    let host = authority.rsplit('@').next().unwrap_or("");
    let path = parts.next().unwrap_or("");
    if host.is_empty() {
        return "****".to_string();
    }
    if path.is_empty() {
        return format!("{scheme}://{host}/****");
    }
    let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if segs.is_empty() {
        return format!("{scheme}://{host}/****");
    }
    let prefix = segs[0];
    let last = segs[segs.len() - 1];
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
    if segs.len() == 1 {
        format!("{scheme}://{host}/****{tail}")
    } else {
        format!("{scheme}://{host}/{prefix}/****{tail}")
    }
}

pub(super) fn is_blocked_ipv4(v4: Ipv4Addr) -> bool {
    let o = v4.octets();
    let is_cgnat = o[0] == 100 && (64..=127).contains(&o[1]);
    v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_broadcast()
        || v4.is_documentation()
        || v4.is_unspecified()
        || v4.is_multicast()
        || o[0] == 0
        || is_cgnat
}

/// Checks whether a webhook URL uses HTTPS, carries no userinfo, and targets a public host.
pub(super) fn is_safe_webhook_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 || has_control_chars(trimmed) {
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
    // Disallow embedded credentials (`user:pass@host`) which can mask SSRF targets.
    if authority.as_str().contains('@') {
        return false;
    }
    let host_raw = authority.host();
    if host_raw.is_empty() {
        return false;
    }
    let unbracketed = host_raw.trim_start_matches('[').trim_end_matches(']');
    let normalized = unbracketed.trim_end_matches('.');
    if normalized.is_empty()
        || normalized.contains("..")
        || normalized.chars().all(|c| c.is_ascii_digit())
    {
        return false;
    }
    // Block hex/octal IPv4 encodings (e.g. `0x7f000001`, `0177.0.0.1`) that bypass standard IpAddr parsing.
    let lower_pre = normalized.to_ascii_lowercase();
    if lower_pre.starts_with("0x") && lower_pre[2..].chars().all(|c| c.is_ascii_hexdigit()) {
        return false;
    }
    if lower_pre.split('.').all(|seg| {
        !seg.is_empty()
            && (seg.chars().all(|c| c.is_ascii_digit())
                || (seg.starts_with("0x")
                    && seg.len() > 2
                    && seg[2..].chars().all(|c| c.is_ascii_hexdigit())))
    }) {
        // Dotted numeric host that wasn't valid decimal IPv4 (e.g. octal `0177.0.0.1` or mixed hex).
        if let Ok(ip) = normalized.parse::<Ipv4Addr>() {
            return !is_blocked_ipv4(ip);
        }
        return false;
    }
    if let Ok(ip) = normalized.parse::<IpAddr>() {
        return match ip {
            IpAddr::V4(v4) => !is_blocked_ipv4(v4),
            IpAddr::V6(v6) => {
                if let Some(mapped) = v6.to_ipv4_mapped() {
                    if is_blocked_ipv4(mapped) {
                        return false;
                    }
                }
                let segs = v6.segments();
                if segs[0..6] == [0, 0, 0, 0, 0, 0] && (segs[6] != 0 || segs[7] > 1) {
                    let compat = Ipv4Addr::new(
                        (segs[6] >> 8) as u8,
                        (segs[6] & 0xff) as u8,
                        (segs[7] >> 8) as u8,
                        (segs[7] & 0xff) as u8,
                    );
                    if is_blocked_ipv4(compat) {
                        return false;
                    }
                }
                // Block NAT64 well-known prefix (64:ff9b::/96) and 6to4 (2002::/16) carrying blocked IPv4.
                if segs[0] == 0x0064 && segs[1] == 0xff9b && segs[2..6] == [0, 0, 0, 0] {
                    return false;
                }
                if segs[0] == 0x2002 {
                    let embedded = Ipv4Addr::new(
                        (segs[1] >> 8) as u8,
                        (segs[1] & 0xff) as u8,
                        (segs[2] >> 8) as u8,
                        (segs[2] & 0xff) as u8,
                    );
                    if is_blocked_ipv4(embedded) {
                        return false;
                    }
                }
                let seg0 = segs[0];
                let is_ula = (seg0 & 0xfe00) == 0xfc00;
                let is_link_local = (seg0 & 0xffc0) == 0xfe80;
                let is_site_local = (seg0 & 0xffc0) == 0xfec0;
                let is_doc = seg0 == 0x2001 && segs[1] == 0x0db8;
                !(v6.is_loopback()
                    || v6.is_unspecified()
                    || v6.is_multicast()
                    || is_ula
                    || is_link_local
                    || is_site_local
                    || is_doc)
            }
        };
    }

    let lower = lower_pre;
    if lower == "localhost" || lower.ends_with(".localhost") {
        return false;
    }
    let is_private_suffix = lower.ends_with(".local")
        || lower.ends_with(".internal")
        || lower.ends_with(".home.arpa")
        || lower.ends_with(".svc")
        || lower.ends_with(".lan")
        || lower.ends_with(".corp")
        || lower.ends_with(".intranet");
    if is_private_suffix {
        return fdai_contracts::runtime_settings::var("FDAI_PRIVATE_ALLOWED_DOMAINS")
            .ok()
            .is_some_and(|raw| {
                raw.split(',').any(|entry| {
                    let pat = entry.trim().trim_end_matches('.').to_ascii_lowercase();
                    if pat.is_empty() {
                        return false;
                    }
                    if let Some(sfx) = pat.strip_prefix('.') {
                        lower == sfx || lower.ends_with(&format!(".{sfx}"))
                    } else {
                        lower == pat || lower.ends_with(&format!(".{pat}"))
                    }
                })
            });
    }
    lower.contains('.')
}

pub(super) fn validate_policy_object(val: &Value) -> Result<(), &'static str> {
    if !val.is_object() {
        return Err("availability_policy must be a JSON object");
    }
    if val.to_string().len() > MAX_POLICY_BYTES {
        return Err("availability_policy exceeds 4096 byte size limit");
    }
    fn walk(v: &Value, depth: usize, keys_seen: &mut usize) -> Result<(), &'static str> {
        if depth > MAX_POLICY_DEPTH {
            return Err("availability_policy exceeds maximum nesting depth (4)");
        }
        match v {
            Value::Object(map) => {
                for (k, child) in map {
                    *keys_seen += 1;
                    if *keys_seen > MAX_POLICY_KEYS {
                        return Err("availability_policy exceeds maximum key count (32)");
                    }
                    if k == "__proto__" || k == "constructor" || k == "prototype" {
                        return Err("availability_policy contains prohibited prototype key");
                    }
                    if has_control_chars(k) {
                        return Err("availability_policy key contains control characters");
                    }
                    walk(child, depth + 1, keys_seen)?;
                }
            }
            Value::Array(items) => {
                if items.len() > MAX_POLICY_KEYS {
                    return Err("availability_policy array exceeds maximum length (32)");
                }
                for item in items {
                    walk(item, depth + 1, keys_seen)?;
                }
            }
            Value::String(s) if s.len() > 256 || has_control_chars(s) => {
                return Err("availability_policy string value is invalid");
            }
            _ => {}
        }
        Ok(())
    }
    let mut keys_seen = 0_usize;
    walk(val, 0, &mut keys_seen)
}

/// Validates that primary and secondary T2 model specs use distinct publishers (`provider:model` or `provider/model`).
pub fn has_distinct_t2_publishers(primary: &str, secondary: &str) -> bool {
    fn split_spec(raw: &str) -> Option<(&str, &str)> {
        let trimmed = raw.trim();
        let (pub_part, model_part) = trimmed
            .split_once(':')
            .or_else(|| trimmed.split_once('/'))?;
        let p = pub_part.trim();
        let m = model_part.trim();
        if p.is_empty() || m.is_empty() {
            None
        } else {
            Some((p, m))
        }
    }
    let (Some((p_pub, _)), Some((s_pub, _))) = (split_spec(primary), split_spec(secondary)) else {
        return false;
    };
    !p_pub.eq_ignore_ascii_case(s_pub)
}

pub(super) async fn page_settings(State(state): State<AppState>) -> Response {
    let tpl = crate::template_loader::domain_html("settings");
    let html = crate::shell::finalize_v1_html_with_stencil(
        &tpl,
        "settings",
        "settings-general",
        &state.operator_url,
        json!({
            "panels": PANELS,
            "overlaySupported": true,
            "apiBase": "/api/v1/settings",
            "readableFormWidthPx": 860,
            "labsRoute": "/labs"
        }),
        state.stencil_script_tag(),
    );
    crate::shell::html_response_with_stencil_injected(html)
}

pub(super) async fn api_settings_overlay(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let auth = extract_auth(&headers);
    let iam_up = state.upstream.get_json("/iam/self", auth).await;
    if iam_up.reachable && iam_up.status == 200 {
        return settings_json_response(
            StatusCode::OK,
            json!({
                "source": "operator-service",
                "domain": "settings",
                "panel": "settings-overlay",
                "measurement_status": "measured",
                "measurement_state": "measured",
                "overlay_contract": overlay_contract_json(),
                "principal": iam_up.payload.unwrap_or(Value::Null)
            }),
        );
    }

    if state.db.is_configured() {
        if let Some(db_data) = repos::settings::fetch_settings_overlay(&state.db).await {
            return settings_json_response(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "domain": "settings",
                    "panel": "settings-overlay",
                    "measurement_status": "measured",
                    "measurement_state": "measured",
                    "overlay_contract": overlay_contract_json(),
                    "principal": Value::Null,
                    "data": db_data
                }),
            );
        }
    }

    settings_json_response(
        StatusCode::OK,
        json!({
            "source": "console-v1-rust",
            "domain": "settings",
            "panel": "settings-overlay",
            "measurement_status": "not-measured",
            "measurement_state": "not-measured",
            "overlay_contract": overlay_contract_json(),
            "principal": Value::Null
        }),
    )
}

pub(super) async fn api_settings_summary(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let auth = extract_auth(&headers);
    let (iam_up, me_up, rt_up, ds_up) = tokio::join!(
        state.upstream.get_json("/iam/self", auth),
        state.upstream.get_json("/me/context", auth),
        state.upstream.get_json("/runtime/settings", auth),
        state.upstream.get_json("/system/data-sources", auth),
    );

    let measured = iam_up.reachable && iam_up.status == 200;
    if measured {
        let mut resp = json!({
            "source": "operator-service",
            "domain": "settings",
            "measurement_status": "measured",
            "measurement_state": "measured",
            "panels": PANELS,
            "overlay_contract": overlay_contract_json(),
            "data": {
                "iam_self": iam_up.payload.unwrap_or(Value::Null),
                "me_context": if me_up.reachable && me_up.status == 200 { me_up.payload.unwrap_or(Value::Null) } else { Value::Null },
                "runtime_settings": if rt_up.reachable && rt_up.status == 200 { rt_up.payload.unwrap_or(Value::Null) } else { Value::Null },
                "data_sources": if ds_up.reachable && ds_up.status == 200 { ds_up.payload.unwrap_or(Value::Null) } else { Value::Null }
            }
        });
        let db_configured = state.db.is_configured();
        let mut db_connected = false;
        if db_configured {
            let mut pg_sum = repos::settings::fetch_settings_summary(&state.db).await;
            let is_pg_measured =
                pg_sum.get("measurement_status").and_then(Value::as_str) == Some("measured");
            if is_pg_measured {
                db_connected = true;
                if let Some(pg_obj) = pg_sum.as_object_mut() {
                    pg_obj.remove("source");
                    pg_obj.remove("measurement_status");
                    pg_obj.remove("measurement_state");
                }
                let enriched = enrich_json_value(&mut resp, &pg_sum);
                if let Some(obj) = resp.as_object_mut() {
                    obj.insert(
                        "db_writes_allowed".to_string(),
                        json!(state.db.settings_mutations_allowed()),
                    );
                    if enriched {
                        obj.insert("source".to_string(), json!("operator-service+postgres"));
                    }
                }
            }
        }
        if let Some(obj) = resp.as_object_mut() {
            obj.insert("db_connected".to_string(), json!(db_connected));
            obj.insert(
                "db_degraded".to_string(),
                json!(db_configured && !db_connected),
            );
        }
        return settings_json_response(StatusCode::OK, resp);
    }

    if state.db.is_configured() {
        let mut pg_sum = repos::settings::fetch_settings_summary(&state.db).await;
        let is_pg_measured =
            pg_sum.get("measurement_status").and_then(Value::as_str) == Some("measured");
        if let Some(obj) = pg_sum.as_object_mut() {
            obj.insert("domain".to_string(), json!("settings"));
            obj.insert("panels".to_string(), json!(PANELS));
            obj.insert("overlay_contract".to_string(), overlay_contract_json());
            obj.insert(
                "measurement_state".to_string(),
                json!(if is_pg_measured {
                    "measured"
                } else {
                    "not-measured"
                }),
            );
            obj.insert(
                "db_writes_allowed".to_string(),
                json!(state.db.settings_mutations_allowed()),
            );
        }
        return settings_json_response(StatusCode::OK, pg_sum);
    }

    let mut env = state.upstream.not_measured_envelope(
        "settings",
        "/iam/self",
        "operator-service offline or unauthenticated",
    );
    if let Some(obj) = env.as_object_mut() {
        obj.insert("measurement_status".to_string(), json!("not-measured"));
        obj.insert("panels".to_string(), json!(PANELS));
        obj.insert("overlay_contract".to_string(), overlay_contract_json());
    }
    settings_json_response(StatusCode::OK, env)
}

pub(super) async fn api_settings_general_get(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let viewer = crate::access_gate::private_data_viewer(&state, &headers).await;
    let fact_owner = viewer.restriction().map(|(id, _)| id);
    let auth = extract_auth(&headers);
    let scopes = json!({
        "browser": ["theme", "locale", "reduced_motion", "collapse_chat_trace", "show_token_usage", "capture_model_trace"],
        "account": ["answer_detail", "answer_format", "timezone"]
    });
    let validation_rules = json!({
        "locales": ALLOWED_LOCALES,
        "answer_details": ALLOWED_ANSWER_DETAILS,
        "answer_formats": ALLOWED_ANSWER_FORMATS,
        "timezone_standard": "IANA"
    });
    let up = state.upstream.get_json("/me/context", auth).await;
    if up.reachable && up.status == 200 {
        if let Some(mut payload) = up.payload {
            let db_configured = state.db.is_configured();
            let mut db_connected = false;
            let mut db_enriched = false;
            if db_configured {
                if let Some(db_data) =
                    repos::settings::fetch_settings_general(&state.db, fact_owner).await
                {
                    db_connected = true;
                    db_enriched = enrich_json_value(&mut payload, &db_data);
                    // User-persisted console preferences (`settings:general:v1`) take precedence
                    // over upstream default values so saved settings survive reloads.
                    if db_data
                        .get("persisted_in_kv")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                    {
                        if let (Some(p_obj), Some(d_obj)) =
                            (payload.as_object_mut(), db_data.as_object())
                        {
                            for key in [
                                "locale",
                                "answer_detail",
                                "answer_format",
                                "timezone",
                                "browser_preferences",
                                "persisted_in_kv",
                                "has_persisted_preference",
                                "updated_at",
                            ] {
                                if let Some(v) = d_obj.get(key) {
                                    if !v.is_null() {
                                        p_obj.insert(key.to_string(), v.clone());
                                        db_enriched = true;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            let mut resp = json!({
                "source": if db_enriched { "operator-service+postgres" } else { "operator-service" },
                "domain": "settings",
                "panel": "settings-general",
                "measurement_status": "measured",
                "measurement_state": "measured",
                "db_connected": db_connected,
                "db_degraded": db_configured && !db_connected,
                "scopes": scopes,
                "validation_rules": validation_rules,
                "data": payload
            });
            if state.db.is_configured() {
                if let Some(obj) = resp.as_object_mut() {
                    obj.insert(
                        "db_writes_allowed".to_string(),
                        json!(state.db.settings_mutations_allowed()),
                    );
                }
            }
            return settings_json_response(StatusCode::OK, resp);
        }
    }

    if state.db.is_configured() {
        if let Some(db_data) = repos::settings::fetch_settings_general(&state.db, fact_owner).await
        {
            return settings_json_response(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "domain": "settings",
                    "panel": "settings-general",
                    "measurement_status": "measured",
                    "measurement_state": "measured",
                    "scopes": scopes,
                    "validation_rules": validation_rules,
                    "db_writes_allowed": state.db.settings_mutations_allowed(),
                    "data": db_data
                }),
            );
        }
    }

    let mut env = state.upstream.not_measured_envelope(
        "settings",
        "/me/context",
        "operator-service offline or unauthenticated",
    );
    if let Some(obj) = env.as_object_mut() {
        obj.insert("measurement_status".to_string(), json!("not-measured"));
        obj.insert("panel".to_string(), json!("settings-general"));
        obj.insert("scopes".to_string(), scopes);
        obj.insert("validation_rules".to_string(), validation_rules);
    }
    settings_json_response(StatusCode::OK, env)
}

#[derive(Debug, Deserialize)]
pub(super) struct GeneralPatchRequest {
    pub(super) locale: Option<String>,
    pub(super) answer_detail: Option<String>,
    pub(super) answer_format: Option<String>,
    pub(super) timezone: Option<String>,
    pub(super) reduced_motion: Option<bool>,
    pub(super) collapse_chat_trace: Option<bool>,
    pub(super) show_token_usage: Option<bool>,
    pub(super) capture_model_trace: Option<bool>,
}

pub(super) async fn api_settings_general_patch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<GeneralPatchRequest>,
) -> Response {
    let actor = match verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await {
        Ok(actor) => actor,
        Err((status, code)) => return settings_auth_error_response("general", status, code),
    };
    let any_field = req.locale.is_some()
        || req.answer_detail.is_some()
        || req.answer_format.is_some()
        || req.timezone.is_some()
        || req.reduced_motion.is_some()
        || req.collapse_chat_trace.is_some()
        || req.show_token_usage.is_some()
        || req.capture_model_trace.is_some();
    if !any_field {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "empty_general_patch",
                "message": "At least one general setting field must be provided"
            }),
        );
    }

    if let Some(ref loc) = req.locale {
        if !ALLOWED_LOCALES.contains(&loc.as_str()) {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_locale",
                    "message": "locale must be one of: ko, en"
                }),
            );
        }
    }
    if let Some(ref detail) = req.answer_detail {
        if !ALLOWED_ANSWER_DETAILS.contains(&detail.as_str()) {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_answer_detail",
                    "message": "answer_detail must be one of: concise, standard, detailed"
                }),
            );
        }
    }
    if let Some(ref fmt) = req.answer_format {
        if !ALLOWED_ANSWER_FORMATS.contains(&fmt.as_str()) {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_answer_format",
                    "message": "answer_format must be one of the 7 canonical formats"
                }),
            );
        }
    }
    if let Some(ref tz) = req.timezone {
        if !is_valid_iana_timezone(tz) {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_timezone",
                    "message": "timezone must be a valid IANA identifier (e.g. Asia/Seoul or UTC)"
                }),
            );
        }
    }
    let normalized = json!({
        "locale": req.locale,
        "answer_detail": req.answer_detail,
        "answer_format": req.answer_format,
        "timezone": req.timezone.as_deref().map(str::trim),
        "browser_preferences": {
            "reduced_motion": req.reduced_motion,
            "collapse_chat_trace": req.collapse_chat_trace,
            "show_token_usage": req.show_token_usage,
            "capture_model_trace": req.capture_model_trace
        }
    });

    let auth = extract_auth(&headers);
    let up = state
        .upstream
        .patch_json("/me/context", normalized.clone(), auth)
        .await;
    if up.reachable && (200..300).contains(&up.status) {
        return settings_json_response(
            StatusCode::OK,
            json!({
                "source": "operator-service",
                "domain": "settings",
                "panel": "settings-general",
                "measurement_status": "measured",
                "measurement_state": "measured",
                "validated": true,
                "persisted": true,
                "persisted_upstream": true,
                "data": up.payload.unwrap_or(normalized)
            }),
        );
    }

    if state.db.settings_mutations_allowed() {
        let idem = extract_idempotency_key(&headers, "settings-general-patch");
        match state
            .db
            .execute_audited_kv_mutation(
                "settings:general:v1",
                &normalized.to_string(),
                &actor,
                "settings.general.patch",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                return settings_json_response(
                    StatusCode::OK,
                    json!({
                        "source": "postgres-direct",
                        "domain": "settings",
                        "panel": "settings-general",
                        "measurement_status": "measured",
                        "measurement_state": "measured",
                        "validated": true,
                        "persisted": true,
                        "persisted_upstream": false,
                        "db_receipt": receipt,
                        "data": normalized
                    }),
                );
            }
            Err(err_code) => {
                return settings_persistence_failure("settings-general", &err_code);
            }
        }
    }

    let status_label = if state.db.is_configured() {
        "measured"
    } else {
        "not-measured"
    };
    let source_label = if state.db.is_configured() {
        "postgres-direct"
    } else {
        "console-v1-rust"
    };
    settings_json_response(
        StatusCode::OK,
        json!({
            "source": source_label,
            "domain": "settings",
            "panel": "settings-general",
            "measurement_status": status_label,
            "measurement_state": status_label,
            "validated": true,
            "persisted": false,
            "persisted_upstream": false,
            "upstream_status": if up.reachable { Value::from(up.status) } else { Value::Null },
            "reason": if state.db.is_configured() {
                "db_writes_disabled_readonly_mode"
            } else {
                "operator-service offline, unauthenticated, or PATCH /me/context not enabled"
            },
            "normalized": normalized
        }),
    )
}

/// Edition and deployed revision of this console. The binary carries no product version, so none is
/// reported.
fn installation_facts(state: &AppState) -> Value {
    let revision = std::env::var("CONTAINER_APP_REVISION").ok().filter(|v| !v.trim().is_empty());
    json!({ "edition": state.stencil.stencil_id, "revision": revision })
}

pub(super) async fn api_settings_environment(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let auth = extract_auth(&headers);
    let ds_up = state.upstream.get_json("/system/data-sources", auth).await;
    if ds_up.reachable && ds_up.status == 200 {
        let mut data = json!({
            "data_sources": ds_up.payload.unwrap_or(Value::Null)
        });
        let db_configured = state.db.is_configured();
        let mut db_connected = false;
        let mut db_enriched = false;
        if db_configured {
            if let Some(db_data) = repos::settings::fetch_settings_environment(&state.db).await {
                db_connected = true;
                db_enriched = enrich_json_value(&mut data, &db_data);
            }
        }
        return settings_json_response(
            StatusCode::OK,
            json!({
                "source": if db_enriched { "operator-service+postgres" } else { "operator-service" },
                "domain": "settings",
                "panel": "settings-environment",
                "measurement_status": "measured",
                "measurement_state": "measured",
                "db_connected": db_connected,
                "db_degraded": db_configured && !db_connected,
                "no_zero_for_unmeasured": true,
                "installation": installation_facts(&state),
                "data": data
            }),
        );
    }

    if state.db.is_configured() {
        if let Some(db_data) = repos::settings::fetch_settings_environment(&state.db).await {
            return settings_json_response(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "domain": "settings",
                    "panel": "settings-environment",
                    "measurement_status": "measured",
                    "measurement_state": "measured",
                    "no_zero_for_unmeasured": true,
                    "installation": installation_facts(&state),
                    "data": db_data
                }),
            );
        }
    }

    let mut env = state.upstream.not_measured_envelope(
        "settings",
        "/system/data-sources",
        "operator-service offline or unauthenticated",
    );
    if let Some(obj) = env.as_object_mut() {
        obj.insert("measurement_status".to_string(), json!("not-measured"));
        obj.insert("panel".to_string(), json!("settings-environment"));
        obj.insert("no_zero_for_unmeasured".to_string(), json!(true));
    }
    settings_json_response(StatusCode::OK, env)
}

pub(super) async fn api_settings_models(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let auth = extract_auth(&headers);
    let up = state.upstream.get_json("/models/settings", auth).await;
    let invariants = json!({
        "deterministic_first": true,
        "distinct_publisher_locked": true,
        "console_direct_activation_blocked": true,
        "t2_pr_draft_only": true
    });
    if up.reachable && up.status == 200 {
        if let Some(mut payload) = up.payload {
            let mut db_enriched = false;
            if state.db.is_configured() {
                if let Some(db_data) = repos::settings::fetch_settings_models(&state.db).await {
                    db_enriched = enrich_json_value(&mut payload, &db_data);
                }
            }
            let mut file_enriched = false;
            if models_needs_resolved_enrichment(&payload) {
                if let Some(local_models) =
                    repos::settings::load_local_resolved_models(&state.workspace_root)
                {
                    file_enriched = enrich_json_value(&mut payload, &local_models);
                }
            }
            merge_models_catalog_and_verifiers(&mut payload);
            super::part14d_limit_prices::add_limit_prices(&mut payload).await;
            let source = match (db_enriched, file_enriched) {
                (true, true) => "operator-service+postgres+local-models",
                (true, false) => "operator-service+postgres",
                (false, true) => "operator-service+local-models",
                (false, false) => "operator-service",
            };
            let mut resp = json!({
                "source": source,
                "domain": "settings",
                "panel": "settings-models",
                "measurement_status": "measured",
                "measurement_state": "measured",
                "invariants": invariants,
                "data": payload
            });
            if state.db.is_configured() {
                if let Some(obj) = resp.as_object_mut() {
                    obj.insert(
                        "db_writes_allowed".to_string(),
                        json!(state.db.settings_mutations_allowed()),
                    );
                }
            }
            return settings_json_response(StatusCode::OK, resp);
        }
    }

    if state.db.is_configured() {
        if let Some(mut db_data) = repos::settings::fetch_settings_models(&state.db).await {
            if models_needs_resolved_enrichment(&db_data) {
                if let Some(local_models) =
                    repos::settings::load_local_resolved_models(&state.workspace_root)
                {
                    enrich_json_value(&mut db_data, &local_models);
                }
            }
            merge_models_catalog_and_verifiers(&mut db_data);
            super::part14d_limit_prices::add_limit_prices(&mut db_data).await;
            return settings_json_response(
                StatusCode::OK,
                json!({
                    "source": "postgres-direct",
                    "domain": "settings",
                    "panel": "settings-models",
                    "measurement_status": "measured",
                    "measurement_state": "measured",
                    "invariants": invariants,
                    "db_writes_allowed": state.db.settings_mutations_allowed(),
                    "data": db_data
                }),
            );
        }
    }

    let mut env = state.upstream.not_measured_envelope(
        "settings",
        "/models/settings",
        "operator-service offline or unauthenticated",
    );
    if let Some(obj) = env.as_object_mut() {
        obj.insert("measurement_status".to_string(), json!("not-measured"));
        obj.insert("panel".to_string(), json!("settings-models"));
        obj.insert("invariants".to_string(), invariants);
    }
    settings_json_response(StatusCode::OK, env)
}

#[derive(Debug, Deserialize)]
pub(super) struct ModelsPatchRequest {
    pub(super) narrator_deployment: Option<String>,
    pub(super) t2_primary: Option<String>,
    pub(super) t2_secondary: Option<String>,
}

pub(super) async fn api_settings_models_patch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ModelsPatchRequest>,
) -> Response {
    let actor = match verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await {
        Ok(actor) => actor,
        Err((status, code)) => return settings_auth_error_response("models", status, code),
    };
    let mut changes = Map::new();

    if let Some(ref nar) = req.narrator_deployment {
        let trimmed = nar.trim();
        if trimmed.is_empty() || trimmed.len() > MAX_ID_LEN || has_control_chars(trimmed) {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_narrator_deployment",
                    "message": "narrator_deployment must be a non-empty identifier without control characters"
                }),
            );
        }
        changes.insert("narrator_deployment".to_string(), json!(trimmed));
    }

    if req.t2_primary.is_some() || req.t2_secondary.is_some() {
        let primary = req.t2_primary.as_deref().map(str::trim).unwrap_or("");
        let secondary = req.t2_secondary.as_deref().map(str::trim).unwrap_or("");
        if primary.is_empty()
            || secondary.is_empty()
            || primary.len() > MAX_ID_LEN
            || secondary.len() > MAX_ID_LEN
            || has_control_chars(primary)
            || has_control_chars(secondary)
        {
            return settings_json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "error": "invalid_t2_model_spec",
                    "message": "Both t2_primary and t2_secondary must be non-empty provider:model specs without control characters"
                }),
            );
        }
        if !has_distinct_t2_publishers(primary, secondary) {
            return settings_json_response(
                StatusCode::UNPROCESSABLE_ENTITY,
                json!({
                    "error": "t2_same_publisher_blocked",
                    "message": "T2 primary and verifier models must belong to distinct publishers",
                    "distinct_publisher": false,
                    "execution_authority": false
                }),
            );
        }
        changes.insert("t2_primary".to_string(), json!(primary));
        changes.insert("t2_secondary".to_string(), json!(secondary));
    }

    if changes.is_empty() {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "empty_models_patch",
                "message": "At least one model preference field must be provided"
            }),
        );
    }

    let payload = Value::Object(changes);
    if state.db.settings_mutations_allowed() {
        let idem = extract_idempotency_key(&headers, "settings-models-prefs");
        // Chat reads its model from the registered settings, so the choice must reach them.
        if let Some(choice) = payload.get("narrator_deployment").and_then(Value::as_str) {
            if let Err(response) = use_for_chat(&state, choice, None, &actor, &idem).await {
                return *response;
            }
        }
        for role in [&ANALYSIS, &CHECK] {
            if let Some(spec) = payload.get(role.choice).and_then(Value::as_str) {
                if let Err(response) = use_for_deep(&state, role, spec, &actor, &idem).await {
                    return *response;
                }
            }
        }
        match state
            .db
            .execute_audited_kv_mutation(
                "settings:models:prefs:v1",
                &payload.to_string(),
                &actor,
                "settings.models.patch",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                return settings_json_response(
                    StatusCode::OK,
                    json!({
                        "source": "postgres-direct",
                        "domain": "settings",
                        "panel": "settings-models",
                        "measurement_status": "measured",
                        "measurement_state": "measured",
                        "validated": true,
                        "persisted": true,
                        "execution_authority": false,
                        "console_direct_activation_blocked": true,
                        "db_receipt": receipt,
                        "changes": payload
                    }),
                )
            }
            Err(error) => return settings_persistence_failure("settings-models", &error),
        }
    }

    settings_json_response(
        StatusCode::OK,
        json!({
            "source": if state.db.is_configured() { "postgres-direct" } else { "console-v1-rust" },
            "domain": "settings",
            "panel": "settings-models",
            "measurement_status": if state.db.is_configured() { "measured" } else { "not-measured" },
            "measurement_state": if state.db.is_configured() { "measured" } else { "not-measured" },
            "validated": true,
            "persisted": false,
            "execution_authority": false,
            "console_direct_activation_blocked": true,
            "changes": payload
        }),
    )
}

#[derive(Debug, Deserialize)]
pub(super) struct ValidateT2Request {
    pub(super) primary: String,
    pub(super) secondary: String,
}

pub(super) async fn api_settings_models_validate_t2(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ValidateT2Request>,
) -> Response {
    let verified_actor = match verify_settings_mutation_auth(
        &headers,
        state.db.is_configured(),
        false,
    )
    .await
    {
        Ok(actor) => actor,
        Err((status, code)) => {
            return settings_json_response(
                status,
                json!({
                    "error": code,
                    "message": "Validating and persisting T2 model configuration requires verified operator credentials",
                    "execution_authority": false
                }),
            );
        }
    };
    let primary = req.primary.trim();
    let secondary = req.secondary.trim();
    if primary.is_empty()
        || secondary.is_empty()
        || primary.len() > MAX_ID_LEN
        || secondary.len() > MAX_ID_LEN
        || has_control_chars(primary)
        || has_control_chars(secondary)
    {
        return settings_json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "error": "invalid_t2_model_spec",
                "message": "primary and secondary model specs must be non-empty provider:model strings without control characters"
            }),
        );
    }

    if !has_distinct_t2_publishers(primary, secondary) {
        return settings_json_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            json!({
                "error": "t2_same_publisher_blocked",
                "message": "T2 primary and verifier models must belong to distinct publishers",
                "distinct_publisher": false,
                "execution_authority": false
            }),
        );
    }

    let draft_payload = json!({
        "t2_primary": primary,
        "t2_secondary": secondary,
        "distinct_publisher": true,
        "enforcement": "pr_artifact_only",
        "execution_authority": false
    });

    if state.db.settings_mutations_allowed() {
        let idem = extract_idempotency_key(&headers, "settings-models-t2-draft");
        match state
            .db
            .execute_audited_kv_mutation(
                "settings:models:t2-draft:v1",
                &draft_payload.to_string(),
                &verified_actor,
                "settings.models.validate_t2_draft",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                return settings_json_response(
                    StatusCode::OK,
                    json!({
                        "source": "postgres-direct",
                        "domain": "settings",
                        "panel": "settings-models",
                        "measurement_status": "measured",
                        "measurement_state": "measured",
                        "distinct_publisher": true,
                        "enforcement": "pr_artifact_only",
                        "execution_authority": false,
                        "persisted": true,
                        "db_receipt": receipt,
                        "t2_primary": primary,
                        "t2_secondary": secondary
                    }),
                )
            }
            Err(error) => return settings_persistence_failure("settings-models", &error),
        }
    }

    settings_json_response(
        StatusCode::OK,
        json!({
            "source": if state.db.is_configured() { "postgres-direct" } else { "console-v1-rust" },
            "domain": "settings",
            "panel": "settings-models",
            "measurement_status": if state.db.is_configured() { "measured" } else { "not-measured" },
            "measurement_state": if state.db.is_configured() { "measured" } else { "not-measured" },
            "distinct_publisher": true,
            "enforcement": "pr_artifact_only",
            "execution_authority": false,
            "persisted": false,
            "t2_primary": primary,
            "t2_secondary": secondary
        }),
    )
}

pub(super) const ALLOWED_MODEL_PUBLISHERS: [&str; 6] = [
    "OpenAI",
    "Anthropic",
    "Google",
    "xAI",
    "Mistral",
    "Azure-Foundry",
];
pub(super) const ALLOWED_MODEL_TIERS: [&str; 2] = ["T1", "T2"];
pub(super) const ALLOWED_MODEL_ROLES: [&str; 6] = [
    "t1.narrator",
    "t1.judge",
    "t1.embedding",
    "t1.vision",
    "t2.reasoner.primary",
    "t2.reasoner.verifier",
];
pub(super) const ALLOWED_MODEL_SKUS: [&str; 4] = [
    "GlobalStandard",
    "Standard",
    "ProvisionedManaged",
    "DataZoneStandard",
];
