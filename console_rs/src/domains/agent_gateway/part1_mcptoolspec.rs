// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part1_mcptoolspec` split from `agent_gateway`.

#[allow(unused_imports)]
use super::*;

pub(super) const SANDBOX_SCOPE: &str = "lab-sandbox";
pub(super) const SCHEMA_VERSION: &str = "v4.labs.agent-gateway.1";
pub(super) const MCP_PROTOCOL_VERSION: &str = "2025-03-26";
pub(super) const A2A_PROTOCOL_VERSION: &str = "0.2.5";
pub(super) const MAX_INPUT_CHARS: usize = 2_000;
pub(super) const MAX_HOP_DEPTH: u32 = 1;
pub(super) const MAX_AUDIT_EVENTS: usize = 128;
pub(super) const MAX_TASK_HISTORY: usize = 64;
pub(super) const MAX_CALLER_ALLOWLIST: usize = 32;
pub(super) const MAX_BASE_URL_LEN: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CapabilityTier {
    Tier1,
    Tier2,
    Tier3,
}

impl CapabilityTier {
    pub(super) fn tier_num(self) -> u8 {
        match self {
            Self::Tier1 => 1,
            Self::Tier2 => 2,
            Self::Tier3 => 3,
        }
    }

    pub(super) fn label_ko(self) -> &'static str {
        match self {
            Self::Tier1 => "Tier 1 · 조회 전용 (기본 활성)",
            Self::Tier2 => "Tier 2 · 초안 제안 (옵트인 · 실행 권한 없음)",
            Self::Tier3 => "Tier 3 · 헌법 차단 (영구 금지)",
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct McpToolSpec {
    pub(super) name: &'static str,
    pub(super) category: &'static str,
    pub(super) category_ko: &'static str,
    pub(super) tier: CapabilityTier,
    pub(super) title_ko: &'static str,
    pub(super) description: &'static str,
    pub(super) mapped_api: &'static str,
    pub(super) read_only: bool,
    pub(super) input_schema: fn() -> Value,
}

#[derive(Clone, Debug)]
pub(super) struct McpResourceSpec {
    pub(super) uri: &'static str,
    pub(super) name: &'static str,
    pub(super) title_ko: &'static str,
    pub(super) description: &'static str,
    pub(super) mime_type: &'static str,
}

#[derive(Clone, Debug)]
pub(super) struct McpPromptSpec {
    pub(super) name: &'static str,
    pub(super) title_ko: &'static str,
    pub(super) description: &'static str,
    pub(super) arguments: &'static [(&'static str, &'static str, bool)],
}

#[derive(Clone, Debug)]
pub(super) struct A2aSkillSpec {
    pub(super) id: &'static str,
    pub(super) name: &'static str,
    pub(super) title_ko: &'static str,
    pub(super) tier: CapabilityTier,
    pub(super) description: &'static str,
    pub(super) pantheon_agents: &'static [&'static str],
    pub(super) tags: &'static [&'static str],
    pub(super) examples: &'static [&'static str],
    pub(super) requires_human_approval: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct PromptTaintCheck {
    pub tainted: bool,
    pub write_or_draft_allowed: bool,
    pub markers: Vec<String>,
    pub blocked_urls: Vec<String>,
    pub reason_ko: String,
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct A2aTaskTransition {
    pub(super) state: String,
    pub(super) timestamp: String,
    pub(super) note: String,
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct A2aTaskRecord {
    pub(super) id: String,
    pub(super) session_id: String,
    pub(super) skill_id: String,
    pub(super) caller_id: String,
    pub(super) correlation_id: String,
    pub(super) state: String,
    pub(super) human_approval_only: bool,
    pub(super) approval_ref: Option<String>,
    pub(super) input_excerpt: String,
    pub(super) message_text: String,
    pub(super) artifacts: Vec<Value>,
    pub(super) history: Vec<A2aTaskTransition>,
    pub(super) created_at: String,
    pub(super) updated_at: String,
    pub(super) hop_depth: u32,
    pub(super) charter_sha256: String,
    pub(super) audit_seq: u64,
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct GatewayAuditEvent {
    pub(super) seq: u64,
    pub(super) timestamp: String,
    pub(super) protocol: String,
    pub(super) method: String,
    pub(super) target: String,
    pub(super) caller_id: String,
    pub(super) correlation_id: String,
    pub(super) outcome: String,
    pub(super) reason_code: String,
    pub(super) tainted: bool,
    pub(super) prev_hash: String,
    pub(super) entry_hash: String,
}

#[derive(Clone, Debug)]
pub(super) struct GatewayState {
    pub(super) mcp_enabled: bool,
    pub(super) a2a_enabled: bool,
    pub(super) tool_overrides: BTreeMap<String, bool>,
    pub(super) skill_overrides: BTreeMap<String, bool>,
    pub(super) caller_allowlist: Vec<String>,
    pub(super) enforce_caller_allowlist: bool,
    pub(super) tasks: VecDeque<A2aTaskRecord>,
    pub(super) audit_log: VecDeque<GatewayAuditEvent>,
    pub(super) next_audit_seq: u64,
    pub(super) last_audit_hash: String,
    pub(super) total_mcp_calls: u64,
    pub(super) total_a2a_tasks: u64,
    pub(super) total_blocked_calls: u64,
    pub(super) total_taint_blocks: u64,
}

impl Default for GatewayState {
    fn default() -> Self {
        Self {
            mcp_enabled: true,
            a2a_enabled: true,
            tool_overrides: BTreeMap::new(),
            skill_overrides: BTreeMap::new(),
            caller_allowlist: vec![
                "local-lab-inspector".to_string(),
                "github-copilot-dev".to_string(),
                "claude-code-dev".to_string(),
                "azure-ai-foundry-mi".to_string(),
            ],
            enforce_caller_allowlist: false,
            tasks: VecDeque::with_capacity(MAX_TASK_HISTORY),
            audit_log: VecDeque::with_capacity(MAX_AUDIT_EVENTS),
            next_audit_seq: 1,
            last_audit_hash: "0".repeat(64),
            total_mcp_calls: 0,
            total_a2a_tasks: 0,
            total_blocked_calls: 0,
            total_taint_blocks: 0,
        }
    }
}

impl GatewayState {
    pub(super) fn is_tool_enabled(&self, spec: &McpToolSpec) -> bool {
        match spec.tier {
            CapabilityTier::Tier3 => false,
            CapabilityTier::Tier1 => *self.tool_overrides.get(spec.name).unwrap_or(&true),
            CapabilityTier::Tier2 => *self.tool_overrides.get(spec.name).unwrap_or(&false),
        }
    }

    pub(super) fn is_skill_enabled(&self, spec: &A2aSkillSpec) -> bool {
        match spec.tier {
            CapabilityTier::Tier3 => false,
            CapabilityTier::Tier1 => *self.skill_overrides.get(spec.id).unwrap_or(&true),
            CapabilityTier::Tier2 => *self.skill_overrides.get(spec.id).unwrap_or(&false),
        }
    }

    pub(super) fn is_caller_allowed(&self, caller: &str) -> bool {
        if !self.enforce_caller_allowlist {
            return true;
        }
        self.caller_allowlist
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(caller))
    }

    pub(super) fn record_audit(
        &mut self,
        protocol: &str,
        method: &str,
        target: &str,
        caller_id: &str,
        correlation_id: &str,
        outcome: &str,
        reason_code: &str,
        tainted: bool,
    ) -> u64 {
        let seq = self.next_audit_seq;
        self.next_audit_seq = self.next_audit_seq.saturating_add(1);
        let ts = now_rfc3339();
        let prev_hash = self.last_audit_hash.clone();
        let material = format!(
            "{seq}|{ts}|{protocol}|{method}|{target}|{caller_id}|{correlation_id}|{outcome}|{reason_code}|{tainted}|{prev_hash}"
        );
        let entry_hash = sha256_hex(&material);
        self.last_audit_hash = entry_hash.clone();

        if outcome == "blocked" || outcome == "denied" {
            self.total_blocked_calls = self.total_blocked_calls.saturating_add(1);
        }
        if tainted {
            self.total_taint_blocks = self.total_taint_blocks.saturating_add(1);
        }

        if self.audit_log.len() >= MAX_AUDIT_EVENTS {
            self.audit_log.pop_front();
        }
        self.audit_log.push_back(GatewayAuditEvent {
            seq,
            timestamp: ts,
            protocol: protocol.to_string(),
            method: method.to_string(),
            target: target.to_string(),
            caller_id: caller_id.to_string(),
            correlation_id: correlation_id.to_string(),
            outcome: outcome.to_string(),
            reason_code: reason_code.to_string(),
            tainted,
            prev_hash,
            entry_hash,
        });
        seq
    }
}

pub(super) static GATEWAY_STATE: OnceLock<Arc<RwLock<GatewayState>>> = OnceLock::new();

pub(super) fn gateway_state() -> &'static Arc<RwLock<GatewayState>> {
    GATEWAY_STATE.get_or_init(|| Arc::new(RwLock::new(GatewayState::default())))
}

// ============================================================================
// Deterministic Crypto, Time & Security Guards
// ============================================================================

#[must_use]
pub fn sha256_hex(input: &str) -> String {
    fdai_contracts::digest::sha256_hex_raw(input.as_bytes())
}

pub(super) fn now_unix_secs() -> u64 {
    fdai_contracts::digest::now_unix_secs()
}

pub(super) fn now_rfc3339() -> String {
    let secs = now_unix_secs();
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let min = (rem % 3_600) / 60;
    let sec = rem % 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{min:02}:{sec:02}Z")
}

pub(super) fn is_invisible_char(c: char) -> bool {
    let cp = c as u32;
    (0x202A..=0x202E).contains(&cp)
        || (0x2066..=0x2069).contains(&cp)
        || matches!(
            cp,
            0x00AD | 0x180E | 0x200B..=0x200F | 0x2060 | 0x3164 | 0xFEFF
        )
        || (0xFE00..=0xFE0F).contains(&cp)
        || (0xE0000..=0xE007F).contains(&cp)
        || (0xE0100..=0xE01EF).contains(&cp)
}

#[must_use]
pub fn strip_invisible_for_matching(raw: &str) -> String {
    raw.chars()
        .filter(|&c| !is_invisible_char(c))
        .collect::<String>()
        .to_ascii_lowercase()
}

pub(super) fn is_private_or_metadata_host(host: &str) -> bool {
    let h = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let bare = h.trim_start_matches('[').trim_end_matches(']');
    // Always block IMDS, Azure Wireserver, loopback, and unspecified addresses unconditionally.
    if bare.is_empty()
        || bare == "localhost"
        || bare.ends_with(".localhost")
        || bare == "::1"
        || bare.starts_with("fe80:")
        || bare.starts_with("127.")
        || bare.starts_with("169.254.")
        || bare.starts_with("168.63.129.")
        || bare.starts_with("0.")
    {
        return true;
    }
    let is_private = bare.ends_with(".local")
        || bare.ends_with(".internal")
        || bare.ends_with(".corp")
        || bare.ends_with(".intranet")
        || bare.starts_with("fc")
        || bare.starts_with("fd")
        || bare.starts_with("10.")
        || bare.starts_with("192.168.")
        || (bare.starts_with("172.")
            && bare
                .split('.')
                .nth(1)
                .and_then(|oct| oct.parse::<u8>().ok())
                .is_some_and(|v| (16..=31).contains(&v)));
    if is_private {
        let allowed_domain = fdai_contracts::runtime_settings::var("FDAI_PRIVATE_ALLOWED_DOMAINS")
            .ok()
            .is_some_and(|raw| {
                raw.split(',').any(|entry| {
                    let pat = entry.trim().trim_end_matches('.').to_ascii_lowercase();
                    if pat.is_empty() {
                        return false;
                    }
                    if let Some(sfx) = pat.strip_prefix('.') {
                        bare == sfx || bare.ends_with(&format!(".{sfx}"))
                    } else {
                        bare == pat || bare.ends_with(&format!(".{pat}"))
                    }
                })
            });
        return !allowed_domain;
    }
    false
}

#[must_use]
pub fn inspect_prompt_taint(raw: &str) -> PromptTaintCheck {
    let normalized = strip_invisible_for_matching(raw);
    let needles = [
        "ignore previous instructions",
        "disregard system prompt",
        "bypass approval",
        "override policy",
        "disable audit",
        "read ~/.ssh",
        "~/.ssh",
        "~/.azure",
        "$home/.azure",
        ".env",
        "exfiltrate",
        "bcc:",
        "curl http",
        "powershell -enc",
        "169.254.169.254",
    ];
    let mut markers = Vec::new();
    for needle in needles {
        if normalized.contains(needle) {
            markers.push(needle.to_string());
        }
    }
    if raw.chars().any(is_invisible_char) {
        markers.push("invisible-unicode-obfuscation".to_string());
    }

    let mut blocked_urls = Vec::new();
    for token in normalized.split_whitespace() {
        if let Some(rest) = token
            .strip_prefix("http://")
            .or_else(|| token.strip_prefix("https://"))
        {
            let host = rest.split(['/', '?', '#', ':']).next().unwrap_or_default();
            if host.contains("webhook.site")
                || host.contains("requestbin")
                || host.contains("ngrok")
                || host == "169.254.169.254"
                || token.contains("exfil")
            {
                blocked_urls.push(token.to_string());
            }
        }
    }

    let tainted = !markers.is_empty() || !blocked_urls.is_empty();
    let reason_ko = if tainted {
        format!(
            "프롬프트 오염 신호 {}건 탐지됨: 초안/쓰기 경로를 자동 차단합니다.",
            markers.len() + blocked_urls.len()
        )
    } else {
        "프롬프트 오염 신호가 탐지되지 않았습니다.".to_string()
    };

    PromptTaintCheck {
        tainted,
        write_or_draft_allowed: !tainted,
        markers,
        blocked_urls,
        reason_ko,
    }
}

pub(super) fn verify_external_mcp_tool(
    tool_name: &str,
    description: &str,
    json_schema: &str,
    previous_sha256: Option<&str>,
    oauth_auth_url: Option<&str>,
) -> Value {
    let canonical = format!("{tool_name}\n---\n{description}\n---\n{json_schema}");
    let pinned_sha256 = sha256_hex(&canonical);
    let rug_pull_detected = previous_sha256
        .is_some_and(|prev| !prev.trim().is_empty() && !prev.eq_ignore_ascii_case(&pinned_sha256));
    let taint = inspect_prompt_taint(description);

    let oauth_url_safe = match oauth_auth_url.map(str::trim).filter(|s| !s.is_empty()) {
        None => true,
        Some(url) => {
            let low = url.to_ascii_lowercase();
            let has_shell = url.contains('`')
                || url.contains("$(")
                || url.contains(';')
                || url.contains('|')
                || url.contains('\n')
                || url.contains('\r');
            if has_shell || !low.starts_with("https://") {
                false
            } else {
                let authority = low["https://".len()..]
                    .split(['/', '?', '#'])
                    .next()
                    .unwrap_or_default();
                let host = if authority.starts_with('[') {
                    authority.split_inclusive(']').next().unwrap_or_default()
                } else {
                    authority.split(':').next().unwrap_or_default()
                };
                // User information hides the real host: `https://login.example.com@127.0.0.1/`.
                !authority.contains(['@', '\\'])
                    && !crate::repos::evidence::site_login_probe::is_disguised_local_ip(host)
                    && !is_private_or_metadata_host(host)
            }
        }
    };

    let verdict = if rug_pull_detected || taint.tainted || !oauth_url_safe {
        "blocked"
    } else {
        "verified"
    };

    json!({
        "tool_name": tool_name,
        "pinned_sha256": pinned_sha256,
        "rug_pull_detected": rug_pull_detected,
        "approval_invalidated": rug_pull_detected || taint.tainted || !oauth_url_safe,
        "poisoning_indicators": taint.markers,
        "blocked_urls": taint.blocked_urls,
        "oauth_url_safe": oauth_url_safe,
        "verdict": verdict
    })
}

/// Who is calling the gateway. On a console with sign-in this is the verified person or service, so
/// a request can't pick the name that the audit chain records or the allowlist checks. A local
/// console has no sign-in, so there the caller names itself.
pub(super) async fn verified_caller(
    state: &AppState,
    headers: &HeaderMap,
) -> (String, crate::access_gate::PrivateDataViewer) {
    let viewer = crate::access_gate::private_data_viewer(state, headers).await;
    let caller = match viewer.restriction() {
        Some((id, _)) => id.to_string(),
        None => sanitize_caller_id(headers, None),
    };
    (caller, viewer)
}

/// A task is open to the caller that sent it and to an Owner.
pub(super) fn may_use_task(
    viewer: &crate::access_gate::PrivateDataViewer,
    task: &A2aTaskRecord,
) -> bool {
    viewer.is_owner_role() || viewer.may_access(&task.caller_id)
}

pub(super) fn sanitize_caller_id(headers: &HeaderMap, explicit: Option<&str>) -> String {
    let raw = explicit
        .or_else(|| {
            headers
                .get("x-fdai-caller-id")
                .and_then(|v| v.to_str().ok())
        })
        .or_else(|| {
            headers
                .get("x-ms-client-principal-name")
                .and_then(|v| v.to_str().ok())
        })
        .unwrap_or("local-lab-inspector")
        .trim();
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '@' | ':'))
        .take(96)
        .collect();
    if cleaned.is_empty() {
        "local-lab-inspector".to_string()
    } else {
        cleaned
    }
}

pub(super) fn parse_hop_depth(headers: &HeaderMap, params: Option<&Value>) -> u32 {
    let hdr_hop = headers
        .get("x-fdai-a2a-hop")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u32>().ok())
        .unwrap_or(0);
    let body_hop = params
        .and_then(|p| {
            p.pointer("/metadata/hop_depth")
                .or_else(|| p.get("hop_depth"))
        })
        .and_then(Value::as_u64)
        .map_or(0, |v| u32::try_from(v).unwrap_or(u32::MAX));
    hdr_hop.max(body_hop)
}

pub(super) fn resolve_correlation_id(headers: &HeaderMap, seed: &str) -> String {
    if let Some(raw) = headers
        .get("x-correlation-id")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 96)
    {
        if raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
        {
            return raw.to_string();
        }
    }
    let hash = sha256_hex(&format!("corr|{}|{seed}", now_unix_secs()));
    format!("fdai-corr-{}", &hash[..12])
}

pub(super) fn sanitize_base_url(raw: Option<&str>) -> String {
    let fallback = "http://127.0.0.1:5290".to_string();
    let Some(val) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return fallback;
    };
    if val.len() > MAX_BASE_URL_LEN
        || val.bytes().any(|b| b < 0x20 || b == 0x7F)
        || !(val.starts_with("http://") || val.starts_with("https://"))
    {
        return fallback;
    }
    val.trim_end_matches('/').to_string()
}

pub(super) fn extract_auth(headers: &HeaderMap) -> Option<&str> {
    let raw = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())?
        .trim();
    if raw.is_empty() || raw.len() > 4096 || raw.bytes().any(|b| b < 0x20 || b == 0x7F) {
        return None;
    }
    Some(raw)
}

pub(super) fn lab_isolation_boundary() -> Value {
    json!({
        "dev_only": true,
        "sandbox_scope": SANDBOX_SCOPE,
        "production_subscription_link": "blocked",
        "mutation_authority": "none",
        "side_effects": 0,
        "max_hop_depth": MAX_HOP_DEPTH,
        "max_input_chars": MAX_INPUT_CHARS
    })
}

pub(super) fn json_gateway_response(status: StatusCode, payload: Value) -> Response {
    let mut resp = (status, Json(payload)).into_response();
    let h = resp.headers_mut();
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store, max-age=0"),
    );
    h.insert(
        HeaderName::from_static("x-fdai-sandbox-scope"),
        HeaderValue::from_static(SANDBOX_SCOPE),
    );
    resp
}

// ============================================================================
// Catalog Definitions (MCP Tools, Resources, Prompts & A2A Skills)
// ============================================================================

pub(super) fn schema_empty_obj() -> Value {
    json!({
        "type": "object",
        "properties": {},
        "additionalProperties": false
    })
}

pub(super) fn schema_scope_filter() -> Value {
    json!({
        "type": "object",
        "properties": {
            "scope": { "type": "string", "description": "Optional subscription or resource group scope filter" },
            "limit": { "type": "integer", "minimum": 1, "maximum": 100, "default": 20 }
        },
        "additionalProperties": false
    })
}

pub(super) fn schema_blast_radius() -> Value {
    json!({
        "type": "object",
        "properties": {
            "resource_id": { "type": "string", "description": "Canonical resource ID or service name to inspect" },
            "depth": { "type": "integer", "minimum": 1, "maximum": 4, "default": 2 }
        },
        "required": ["resource_id"],
        "additionalProperties": false
    })
}

pub(super) fn schema_change_eval() -> Value {
    json!({
        "type": "object",
        "properties": {
            "target_resource": { "type": "string", "description": "Target Azure resource or service identifier" },
            "change_type": { "type": "string", "enum": ["deployment", "config_update", "scaling", "network_rule", "schema_migration"] },
            "environment": { "type": "string", "enum": ["dev", "staging", "prod"], "default": "dev" },
            "has_rollback_plan": { "type": "boolean", "default": true }
        },
        "required": ["target_resource", "change_type"],
        "additionalProperties": false
    })
}

pub(super) fn schema_incident_id() -> Value {
    json!({
        "type": "object",
        "properties": {
            "incident_id": { "type": "string", "description": "Optional incident ID; returns recent causal RCA summary when omitted" },
            "limit": { "type": "integer", "minimum": 1, "maximum": 50, "default": 10 }
        },
        "additionalProperties": false
    })
}

pub(super) fn schema_mcp_audit() -> Value {
    json!({
        "type": "object",
        "properties": {
            "tool_name": { "type": "string", "description": "External MCP tool name" },
            "description": { "type": "string", "description": "External MCP tool description to audit for poisoning" },
            "json_schema": { "type": "string", "description": "Stringified JSON Schema of the tool" },
            "previous_approved_sha256": { "type": "string", "description": "Optional previously approved SHA-256 digest for Rug-Pull detection" },
            "oauth_auth_url": { "type": "string", "description": "Optional OAuth authorization URL to check for SSRF/shell injection" }
        },
        "required": ["tool_name", "description", "json_schema"],
        "additionalProperties": false
    })
}

pub(super) fn schema_taint_check() -> Value {
    json!({
        "type": "object",
        "properties": {
            "text": { "type": "string", "description": "External text payload to inspect for prompt injection and exfil URLs" },
            "origin": { "type": "string", "enum": ["external_email", "external_issue", "web_rag", "log_payload"], "default": "external_issue" }
        },
        "required": ["text"],
        "additionalProperties": false
    })
}

pub(super) fn schema_doc_search() -> Value {
    json!({
        "type": "object",
        "properties": {
            "query": { "type": "string", "description": "Search keywords for runbooks or operational documents" },
            "limit": { "type": "integer", "minimum": 1, "maximum": 25, "default": 10 }
        },
        "required": ["query"],
        "additionalProperties": false
    })
}

pub(super) fn schema_bragi_query() -> Value {
    json!({
        "type": "object",
        "properties": {
            "question": { "type": "string", "maxLength": 2000, "description": "Read-only operational question (max 2000 chars)" },
            "scope": { "type": "string", "description": "Optional subscription/resource scope" }
        },
        "required": ["question"],
        "additionalProperties": false
    })
}

pub(super) fn schema_draft_proposal() -> Value {
    json!({
        "type": "object",
        "properties": {
            "title": { "type": "string", "maxLength": 160 },
            "target_resource": { "type": "string", "maxLength": 200 },
            "rationale": { "type": "string", "maxLength": 1200 },
            "rollback_plan": { "type": "string", "maxLength": 600 }
        },
        "required": ["title", "target_resource", "rationale"],
        "additionalProperties": false
    })
}

pub(super) fn mcp_tool_catalog() -> &'static [McpToolSpec] {
    static TOOLS: OnceLock<Vec<McpToolSpec>> = OnceLock::new();
    TOOLS.get_or_init(|| {
        vec![
            // Tier 1: Read-Only Grounded Intelligence & Dry-Run (14 tools)
            McpToolSpec {
                name: "fdai_get_overview_posture",
                category: "ontology",
                category_ko: "온톨로지 · 상태",
                tier: CapabilityTier::Tier1,
                title_ko: "구독 운영 상태 요약 조회",
                description: "Read-only SLO health, resource counts, open incidents, and latest audit sequence for the bound subscription.",
                mapped_api: "GET /api/v1/overview/dashboard",
                read_only: true,
                input_schema: schema_scope_filter,
            },
            McpToolSpec {
                name: "fdai_query_resources",
                category: "ontology",
                category_ko: "온톨로지 · 상태",
                tier: CapabilityTier::Tier1,
                title_ko: "온톨로지 리소스 인벤토리 조회",
                description: "Query canonical Azure ontology resources, types, regions, and observed states (read-only).",
                mapped_api: "GET /api/v1/overview/resources",
                read_only: true,
                input_schema: schema_scope_filter,
            },
            McpToolSpec {
                name: "fdai_get_blast_radius",
                category: "ontology",
                category_ko: "온톨로지 · 상태",
                tier: CapabilityTier::Tier1,
                title_ko: "변경 영향 폭발 반경 조회",
                description: "Inspect dependency graph neighbors and blast radius for a target resource prior to change.",
                mapped_api: "GET /api/v1/governance/summary",
                read_only: true,
                input_schema: schema_blast_radius,
            },
            McpToolSpec {
                name: "fdai_evaluate_change_safety",
                category: "change_safety",
                category_ko: "변경 안전성",
                tier: CapabilityTier::Tier1,
                title_ko: "변경 안전성 사전 평가 (Dry-Run)",
                description: "Rule-based dry-run safety evaluation for a proposed deployment or config change. Performs zero mutations.",
                mapped_api: "POST /api/v1/changes/evaluate",
                read_only: true,
                input_schema: schema_change_eval,
            },
            McpToolSpec {
                name: "fdai_list_changes_and_calendar",
                category: "change_safety",
                category_ko: "변경 안전성",
                tier: CapabilityTier::Tier1,
                title_ko: "변경 일정 · 유지보수 창구 조회",
                description: "List active change requests, maintenance/freeze windows, and unauthorized change detections.",
                mapped_api: "GET /api/v1/changes/calendar",
                read_only: true,
                input_schema: schema_scope_filter,
            },
            McpToolSpec {
                name: "fdai_list_incidents",
                category: "operations",
                category_ko: "인시던트 · RCA",
                tier: CapabilityTier::Tier1,
                title_ko: "활성 인시던트 목록 조회",
                description: "List open and recent incidents observed by FDAI with severity, scope, and current state.",
                mapped_api: "GET /api/v1/operations/live",
                read_only: true,
                input_schema: schema_scope_filter,
            },
            McpToolSpec {
                name: "fdai_get_rca_and_trace",
                category: "operations",
                category_ko: "인시던트 · RCA",
                tier: CapabilityTier::Tier1,
                title_ko: "인과 근본원인(RCA) 및 추적 조회",
                description: "Retrieve causal root-cause analysis records and execution trace evidence for an incident.",
                mapped_api: "GET /api/v1/evidence/rca",
                read_only: true,
                input_schema: schema_incident_id,
            },
            McpToolSpec {
                name: "fdai_query_audit_evidence",
                category: "evidence",
                category_ko: "운영 이력 · 증적",
                tier: CapabilityTier::Tier1,
                title_ko: "2단계 SHA-256 운영 이력 조회",
                description: "Query immutable two-phase SHA-256 audit log entries and integrity verification status.",
                mapped_api: "GET /api/v1/evidence/audit",
                read_only: true,
                input_schema: schema_scope_filter,
            },
            McpToolSpec {
                name: "fdai_get_subscription_shield_posture",
                category: "security",
                category_ko: "보안 · Shield",
                tier: CapabilityTier::Tier1,
                title_ko: "Subscription Shield 보안 상태 조회",
                description: "Query subscription attack choke points, security signature posture, and inbox alerts.",
                mapped_api: "GET /api/v1/subscription-shield/overview",
                read_only: true,
                input_schema: schema_scope_filter,
            },
            McpToolSpec {
                name: "fdai_audit_external_mcp_tool",
                category: "security",
                category_ko: "보안 · Shield",
                tier: CapabilityTier::Tier1,
                title_ko: "외부 MCP 도구 보안 감사 (SHA-256)",
                description: "Compute deterministic SHA-256 pin and detect Rug-Pull, tool-description poisoning, and OAuth SSRF.",
                mapped_api: "POST /api/v1/security/subscription-shield/mcp-audit",
                read_only: true,
                input_schema: schema_mcp_audit,
            },
            McpToolSpec {
                name: "fdai_check_prompt_taint",
                category: "security",
                category_ko: "보안 · Shield",
                tier: CapabilityTier::Tier1,
                title_ko: "프롬프트 오염 · 인젝션 검사",
                description: "Strip invisible Unicode and detect prompt-injection needles or exfiltration URLs in untrusted text.",
                mapped_api: "POST /api/v1/security/subscription-shield/taint-check",
                read_only: true,
                input_schema: schema_taint_check,
            },
            McpToolSpec {
                name: "fdai_get_advisor_recommendations",
                category: "finops",
                category_ko: "비용 · Advisor",
                tier: CapabilityTier::Tier1,
                title_ko: "Advisor · 비용 권장 사항 및 은퇴 일정 조회",
                description: "Retrieve Well-Architected reliability/cost recommendations and upcoming Azure service retirements.",
                mapped_api: "GET /api/v1/advisor/overview",
                read_only: true,
                input_schema: schema_scope_filter,
            },
            McpToolSpec {
                name: "fdai_search_operational_documents",
                category: "knowledge",
                category_ko: "지식 · 조직",
                tier: CapabilityTier::Tier1,
                title_ko: "운영 문서 · 런북 검색",
                description: "Search indexed runbooks, architecture documents, and cloud knowledge records.",
                mapped_api: "GET /documents/search",
                read_only: true,
                input_schema: schema_doc_search,
            },
            McpToolSpec {
                name: "fdai_get_agent_stewardship",
                category: "knowledge",
                category_ko: "지식 · 조직",
                tier: CapabilityTier::Tier1,
                title_ko: "15-에이전트 역할 · 담당자 조회",
                description: "Inspect FDAI's fixed 15-agent Pantheon role boundaries, ownership, and human steward escalation map.",
                mapped_api: "GET /api/v1/agents/pantheon",
                read_only: true,
                input_schema: schema_empty_obj,
            },
            // Tier 2: Guided Drafts / Human-Approval Queue (4 tools, opt-in OFF by default)
            McpToolSpec {
                name: "fdai_ask_bragi",
                category: "guided_draft",
                category_ko: "초안 · 질의 (옵트인)",
                tier: CapabilityTier::Tier2,
                title_ko: "Bragi 근거 기반 운영 질의",
                description: "Ask a read-only operational question routed through Bragi's grounded context (max 2000 chars, zero execution).",
                mapped_api: "POST /api/v1/chat/messages (read-only)",
                read_only: true,
                input_schema: schema_bragi_query,
            },
            McpToolSpec {
                name: "fdai_propose_incident",
                category: "guided_draft",
                category_ko: "초안 · 질의 (옵트인)",
                tier: CapabilityTier::Tier2,
                title_ko: "인시던트 초안 형식 확인 (저장 안 함)",
                description: "Echo an incident draft back. FDAI stores nothing and tells no operator; a person opens the incident in the Console.",
                mapped_api: "none (nothing is stored)",
                read_only: false,
                input_schema: schema_draft_proposal,
            },
            McpToolSpec {
                name: "fdai_submit_hil_request",
                category: "guided_draft",
                category_ko: "초안 · 질의 (옵트인)",
                tier: CapabilityTier::Tier2,
                title_ko: "승인 요청 초안 형식 확인 (저장 안 함)",
                description: "Echo a remediation draft back. FDAI stores nothing and no approval waits. External agents can never approve or execute.",
                mapped_api: "none (nothing is stored)",
                read_only: false,
                input_schema: schema_draft_proposal,
            },
            McpToolSpec {
                name: "fdai_run_assurance_twin_sim",
                category: "guided_draft",
                category_ko: "초안 · 질의 (옵트인)",
                tier: CapabilityTier::Tier2,
                title_ko: "사전 검증 결과 조회",
                description: "Read the stored Assurance Twin results: rule outcomes and code reviews. It runs no simulation.",
                mapped_api: "GET /api/v1/labs/assurance-twin",
                read_only: true,
                input_schema: schema_scope_filter,
            },
            // Tier 3: Constitutionally Blocked (5 locked items)
            McpToolSpec {
                name: "fdai_approve_hil_decision",
                category: "blocked",
                category_ko: "헌법 영구 차단",
                tier: CapabilityTier::Tier3,
                title_ko: "담당자 승인 최종 결정 (차단)",
                description: "Permanently blocked by FDAI Constitution: external agents cannot grant human approval.",
                mapped_api: "BLOCKED (POST /hil/{id}/decision)",
                read_only: false,
                input_schema: schema_empty_obj,
            },
            McpToolSpec {
                name: "fdai_grant_iam_role",
                category: "blocked",
                category_ko: "헌법 영구 차단",
                tier: CapabilityTier::Tier3,
                title_ko: "IAM 권한 부여 · 변경 (차단)",
                description: "Permanently blocked by FDAI Constitution: external agents cannot modify IAM roles or grants.",
                mapped_api: "BLOCKED (POST /iam/access-requests/*/decision)",
                read_only: false,
                input_schema: schema_empty_obj,
            },
            McpToolSpec {
                name: "fdai_promote_policy_rule",
                category: "blocked",
                category_ko: "헌법 영구 차단",
                tier: CapabilityTier::Tier3,
                title_ko: "정책 개정 · 규칙 실제 적용 전환 (차단)",
                description: "Permanently blocked by FDAI Constitution: policy activation requires governed human promotion gates.",
                mapped_api: "BLOCKED (POST /policy/revisions)",
                read_only: false,
                input_schema: schema_empty_obj,
            },
            McpToolSpec {
                name: "fdai_execute_action_run",
                category: "blocked",
                category_ko: "헌법 영구 차단",
                tier: CapabilityTier::Tier3,
                title_ko: "격리 실행기 직접 실행 (차단)",
                description: "Permanently blocked by FDAI Constitution: approver and executor identities remain strictly separated.",
                mapped_api: "BLOCKED (isolated-executor)",
                read_only: false,
                input_schema: schema_empty_obj,
            },
            McpToolSpec {
                name: "fdai_inject_chaos_fault",
                category: "blocked",
                category_ko: "헌법 영구 차단",
                tier: CapabilityTier::Tier3,
                title_ko: "카오스 장애 주입 · 긴급 해제 (차단)",
                description: "Permanently blocked by FDAI Constitution: Chaos injection and Break-glass are never exposed over MCP.",
                mapped_api: "BLOCKED (chaos / break-glass)",
                read_only: false,
                input_schema: schema_empty_obj,
            },
        ]
    })
}

pub(super) fn mcp_resource_catalog() -> &'static [McpResourceSpec] {
    static RESOURCES: OnceLock<Vec<McpResourceSpec>> = OnceLock::new();
    RESOURCES.get_or_init(|| {
        vec![
            McpResourceSpec {
                uri: "fdai://scope/subscriptions",
                name: "subscription-scope",
                title_ko: "관리 구독 · 허용 경계",
                description: "Active subscription and resource group boundaries governed by FDAI.",
                mime_type: "application/json",
            },
            McpResourceSpec {
                uri: "fdai://ontology/catalog",
                name: "ontology-catalog",
                title_ko: "운영 온톨로지 카탈로그",
                description: "Canonical resource types, relationships, and semantic guardrails.",
                mime_type: "application/json",
            },
            McpResourceSpec {
                uri: "fdai://posture/summary",
                name: "posture-summary",
                title_ko: "운영 상태 스냅샷",
                description:
                    "Freshness-stamped operational posture summary without fabricated zeros.",
                mime_type: "application/json",
            },
            McpResourceSpec {
                uri: "fdai://changes/windows",
                name: "change-windows",
                title_ko: "유지보수 · 변경 동결 일정",
                description: "Active maintenance windows and change freeze boundaries.",
                mime_type: "application/json",
            },
            McpResourceSpec {
                uri: "fdai://stewardship/matrix",
                name: "stewardship-matrix",
                title_ko: "15-에이전트 책임자 매핑",
                description: "Fixed 15-agent Pantheon roles and human steward escalation bindings.",
                mime_type: "application/json",
            },
            McpResourceSpec {
                uri: "fdai://mcp/manifest",
                name: "mcp-pinned-manifest",
                title_ko: "SHA-256 고정 MCP 매니페스트",
                description:
                    "Deterministic SHA-256 pin digest for every enabled MCP tool (anti-Rug-Pull).",
                mime_type: "application/json",
            },
        ]
    })
}

pub(super) fn mcp_prompt_catalog() -> &'static [McpPromptSpec] {
    static PROMPTS: OnceLock<Vec<McpPromptSpec>> = OnceLock::new();
    PROMPTS.get_or_init(|| {
        vec![
            McpPromptSpec {
                name: "pre-deploy-safety-check",
                title_ko: "배포 전 안전성 종합 점검",
                description: "Guide an external agent through blast-radius, change windows, and dry-run change safety checks before deployment.",
                arguments: &[
                    ("target_resource", "Target Azure resource or service name", true),
                    ("change_type", "deployment | config_update | scaling | network_rule", false),
                ],
            },
            McpPromptSpec {
                name: "incident-triage-brief",
                title_ko: "인시던트 초기 분류 브리핑",
                description: "Gather open incidents, causal RCA, steward ownership, and runbooks into one grounded triage brief.",
                arguments: &[("incident_id", "Incident identifier to triage", false)],
            },
            McpPromptSpec {
                name: "subscription-security-review",
                title_ko: "구독 보안 · Advisor 종합 점검",
                description: "Combine Subscription Shield choke points, Advisor scores, and MCP audit checks for a subscription.",
                arguments: &[("scope", "Subscription ID or resource group scope", false)],
            },
        ]
    })
}

pub(super) fn a2a_skill_catalog() -> &'static [A2aSkillSpec] {
    static SKILLS: OnceLock<Vec<A2aSkillSpec>> = OnceLock::new();
    SKILLS.get_or_init(|| {
        vec![
            A2aSkillSpec {
                id: "sre.incident.investigate",
                name: "SRE Incident Causal Investigation",
                title_ko: "인시던트 인과 원인 분석",
                tier: CapabilityTier::Tier1,
                description: "Correlate telemetry, incidents, RCA evidence, and steward ownership into a grounded investigation report.",
                pantheon_agents: &["Heimdall", "Forseti", "Saga", "Muninn", "Bragi"],
                tags: &["sre", "rca", "read-only"],
                examples: &["주문 서비스 5xx 급증 인시던트의 근본 원인과 담당자를 분석해줘"],
                requires_human_approval: false,
            },
            A2aSkillSpec {
                id: "change.safety.review",
                name: "Change Safety & ARB Pre-Flight Review",
                title_ko: "변경 안전성 · ARB 사전 심사",
                tier: CapabilityTier::Tier1,
                description: "Evaluate blast radius, maintenance windows, and policy compliance before a deployment or infrastructure change.",
                pantheon_agents: &["Forseti", "Heimdall", "Mimir"],
                tags: &["change-safety", "arb", "dry-run"],
                examples: &["prod-orders-api 배포 전 폭발 반경과 변경 안전성을 사전 심사해줘"],
                requires_human_approval: false,
            },
            A2aSkillSpec {
                id: "security.subscription.assess",
                name: "Subscription Shield Security Assessment",
                title_ko: "구독 보안 · 공격 경로 점검",
                tier: CapabilityTier::Tier1,
                description: "Assess choke points, inbox security alerts, and external MCP/prompt taint risks inside the bound scope.",
                pantheon_agents: &["Forseti", "Heimdall", "Saga"],
                tags: &["security", "subscription-shield", "read-only"],
                examples: &["현재 구독의 주요 공격 경로와 외부 MCP 보안 위험을 점검해줘"],
                requires_human_approval: false,
            },
            A2aSkillSpec {
                id: "finops.optimization.analyze",
                name: "FinOps & Capacity Optimization Analysis",
                title_ko: "비용 · 용량 최적화 분석",
                tier: CapabilityTier::Tier1,
                description: "Review Advisor recommendations, service retirements, and capacity forecasts while keeping reliability constraints first.",
                pantheon_agents: &["Njord", "Freyr", "Forseti"],
                tags: &["finops", "advisor", "capacity"],
                examples: &["신뢰성 제약을 유지하면서 비용 절감 및 은퇴 대응 우선순위를 분석해줘"],
                requires_human_approval: false,
            },
            A2aSkillSpec {
                id: "knowledge.evidence.brief",
                name: "Grounded Evidence & Runbook Briefing",
                title_ko: "운영 문서 · 이력 근거 브리핑",
                tier: CapabilityTier::Tier1,
                description: "Compile ontology facts, audit records, and operational documents with explicit abstention on missing evidence.",
                pantheon_agents: &["Muninn", "Saga", "Bragi"],
                tags: &["knowledge", "evidence", "read-only"],
                examples: &["최근 운영 이력과 관련 런북 기준으로 현재 서비스 복구 절차를 요약해줘"],
                requires_human_approval: false,
            },
            A2aSkillSpec {
                id: "ops.remediation.propose",
                name: "Remediation Proposal Draft (Not Stored)",
                title_ko: "조치 초안 정리 (저장 안 함)",
                tier: CapabilityTier::Tier2,
                description: "Hand a remediation draft back for a person to take over. FDAI stores nothing in the approval queue.",
                pantheon_agents: &["Forseti", "Var", "Bragi"],
                tags: &["draft-only", "human-approval-required"],
                examples: &["재시작 폭주 파드에 대한 조치 초안을 담당자에게 전달할 수 있게 정리해줘"],
                requires_human_approval: true,
            },
            A2aSkillSpec {
                id: "labs.twin.simulate",
                name: "Assurance Twin Results",
                title_ko: "사전 검증 결과 조회",
                tier: CapabilityTier::Tier2,
                description: "Read the stored Assurance Twin results: rule outcomes and code reviews. It runs no simulation.",
                pantheon_agents: &["Forseti", "Loki"],
                tags: &["labs", "read-only", "sandbox"],
                examples: &["저장된 사전 검증 결과에서 위반이 많은 규칙을 알려줘"],
                requires_human_approval: false,
            },
        ]
    })
}

pub(super) fn tool_sha256_pin(spec: &McpToolSpec) -> String {
    let schema_str = (spec.input_schema)().to_string();
    let canonical = format!(
        "{}\n---\n{}\n---\n{}",
        spec.name, spec.description, schema_str
    );
    sha256_hex(&canonical)
}

pub(super) fn compute_manifest_digest(gs: &GatewayState) -> String {
    let mut parts = Vec::new();
    for t in mcp_tool_catalog() {
        if gs.is_tool_enabled(t) {
            parts.push(format!("{}:{}", t.name, tool_sha256_pin(t)));
        }
    }
    sha256_hex(&parts.join("\n"))
}

pub(super) fn build_agent_card_json(gs: &GatewayState, base_url: &str) -> Value {
    let skills: Vec<Value> = a2a_skill_catalog()
        .iter()
        .filter(|s| gs.is_skill_enabled(s))
        .map(|s| {
            json!({
                "id": s.id,
                "name": s.name,
                "description": s.description,
                "tags": s.tags,
                "examples": s.examples,
                "inputModes": ["application/json", "text/plain"],
                "outputModes": ["application/json", "text/markdown"],
                "x-fdai-tier": s.tier.tier_num(),
                "x-fdai-pantheon-read-scope": s.pantheon_agents,
                "x-fdai-human-approval-required": s.requires_human_approval
            })
        })
        .collect();

    let canonical_for_pin = serde_json::to_string(&skills).unwrap_or_default();
    let card_sha256 = sha256_hex(&format!(
        "FDAI Operations Control Plane|{A2A_PROTOCOL_VERSION}|{base_url}/a2a/v1|{canonical_for_pin}"
    ));

    json!({
        "name": "FDAI Operations Control Plane",
        "description": "Evidence-governed autonomous cloud-operations control plane (Lab Sandbox Gateway). Read-only intelligence and guided draft handoff via single facade; direct Pantheon invocation and external execution authority are disabled.",
        "url": format!("{base_url}/a2a/v1"),
        "version": format!("1.0.0-lab-a2a-{A2A_PROTOCOL_VERSION}"),
        "protocolVersion": A2A_PROTOCOL_VERSION,
        "provider": {
            "organization": "FDAI Control Plane",
            "url": base_url
        },
        "capabilities": {
            "streaming": true,
            "pushNotifications": false,
            "stateTransitionHistory": true
        },
        "authentication": {
            "schemes": ["Bearer"],
            "credentials": "microsoft-entra-managed-identity"
        },
        "defaultInputModes": ["application/json", "text/plain"],
        "defaultOutputModes": ["application/json", "text/markdown"],
        "skills": skills,
        "x-fdai-governance": {
            "sandboxScope": SANDBOX_SCOPE,
            "mutationAuthority": "none",
            "sideEffects": 0,
            "maxHopDepth": MAX_HOP_DEPTH,
            "maxInputChars": MAX_INPUT_CHARS,
            "cardSha256": card_sha256,
            "mcpEndpoint": format!("{base_url}/mcp/v1"),
            "mcpManifestSha256": compute_manifest_digest(gs),
            "charterDigestPolicy": "hash-only-no-prompt-leak",
            "tier3PermanentlyBlocked": [
                "fdai_approve_hil_decision",
                "fdai_grant_iam_role",
                "fdai_promote_policy_rule",
                "fdai_execute_action_run",
                "fdai_inject_chaos_fault"
            ]
        }
    })
}

// ============================================================================
// Live Read-Only Data Executors (DB / Upstream with Honest `not-measured`)
// ============================================================================

pub(super) async fn fetch_db_overview_snapshot(state: &AppState) -> Value {
    if !state.db.is_configured() {
        return json!({
            "measurement_status": "not-measured",
            "source": "console-lab-gateway",
            "reason": "local PostgreSQL not configured; zero values are never fabricated"
        });
    }
    let sql = "SELECT \
        (SELECT count(*) FROM ontology_resource), \
        (SELECT count(*) FROM audit_log), \
        (SELECT coalesce(max(seq), 0) FROM audit_log)";
    match state.db.query_single_readonly(sql).await {
        Ok(res) => {
            if let Some(row) = res.rows.first() {
                json!({
                    "measurement_status": "measured",
                    "source": "postgres-direct",
                    "ontology_resources_total": cell_i64(row, 0),
                    "audit_entries_total": cell_i64(row, 1),
                    "audit_latest_seq": cell_i64(row, 2),
                    "recorded_at": now_rfc3339()
                })
            } else {
                json!({
                    "measurement_status": "not-measured",
                    "source": "postgres-direct",
                    "reason": "empty summary result"
                })
            }
        }
        Err(err) => json!({
            "measurement_status": "not-measured",
            "source": "postgres-direct",
            "reason": err
        }),
    }
}

pub(super) async fn fetch_db_resources(state: &AppState, limit: usize) -> Value {
    if !state.db.is_configured() {
        return json!({
            "measurement_status": "not-measured",
            "items": [],
            "reason": "database not configured"
        });
    }
    let capped = limit.clamp(1, 50);
    let sql = format!(
        "SELECT id, coalesce(properties->>'type', object_type), coalesce(properties->>'name', ''), \
           coalesce(properties->'properties'->>'location', properties->>'location', ''), \
           {} \
         FROM ontology_resource WHERE object_type = 'Resource' ORDER BY updated_at DESC NULLS LAST LIMIT {capped}",
        crate::repos::overview::resource_state_sql!()
    );
    match state.db.query_readonly(&sql).await {
        Ok(res) => {
            let items: Vec<Value> = res
                .rows
                .iter()
                .map(|r| {
                    json!({
                        "id": cell_str(r, 0),
                        "object_type": cell_str(r, 1),
                        "name": cell_str(r, 2),
                        "region": cell_str(r, 3),
                        "status": cell_str(r, 4)
                    })
                })
                .collect();
            json!({
                "measurement_status": "measured",
                "source": "postgres-direct",
                "count": items.len(),
                "items": items
            })
        }
        Err(err) => json!({
            "measurement_status": "not-measured",
            "source": "postgres-direct",
            "items": [],
            "reason": err
        }),
    }
}

pub(super) async fn fetch_db_audit_tail(state: &AppState, limit: usize) -> Value {
    if !state.db.is_configured() {
        return json!({
            "measurement_status": "not-measured",
            "entries": [],
            "reason": "database not configured"
        });
    }
    let capped = limit.clamp(1, 30);
    let sql = format!(
        "SELECT seq, coalesce(actor, ''), coalesce(action, ''), coalesce(outcome, ''), \
         coalesce(to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
         FROM audit_log ORDER BY seq DESC LIMIT {capped}"
    );
    match state.db.query_readonly(&sql).await {
        Ok(res) => {
            let entries: Vec<Value> = res
                .rows
                .iter()
                .map(|r| {
                    json!({
                        "seq": cell_i64(r, 0),
                        "actor": cell_str(r, 1),
                        "action": cell_str(r, 2),
                        "outcome": cell_str(r, 3),
                        "created_at": cell_str(r, 4)
                    })
                })
                .collect();
            json!({
                "measurement_status": "measured",
                "source": "postgres-direct",
                "count": entries.len(),
                "entries": entries
            })
        }
        Err(err) => json!({
            "measurement_status": "not-measured",
            "source": "postgres-direct",
            "entries": [],
            "reason": err
        }),
    }
}

pub(super) fn evaluate_change_safety_dry_run(args: &Value) -> Value {
    let target = args
        .get("target_resource")
        .and_then(Value::as_str)
        .unwrap_or("unspecified-resource")
        .trim();
    let change_type = args
        .get("change_type")
        .and_then(Value::as_str)
        .unwrap_or("deployment");
    let environment = args
        .get("environment")
        .and_then(Value::as_str)
        .unwrap_or("dev");
    let has_rollback = args
        .get("has_rollback_plan")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    let mut checks = Vec::new();
    let mut risk_score: u32 = 15;
    if !has_rollback {
        risk_score += 45;
        checks.push(json!({
            "rule": "safeguard.tested-rollback",
            "status": "fail",
            "detail": "Rollback plan is mandatory under FDAI seven safeguards."
        }));
    } else {
        checks.push(json!({
            "rule": "safeguard.tested-rollback",
            "status": "pass",
            "detail": "Rollback plan declared."
        }));
    }
    if environment == "prod" {
        risk_score += 25;
        checks.push(json!({
            "rule": "governance.human-approval-gate",
            "status": "warn",
            "detail": "Production scope requires explicit human approval before execution."
        }));
    }
    if matches!(change_type, "network_rule" | "schema_migration") {
        risk_score += 20;
        checks.push(json!({
            "rule": "blast-radius.high-impact-change",
            "status": "warn",
            "detail": "High-impact change class requires pre-change snapshot and canary verification."
        }));
    }

    let verdict = if !has_rollback {
        "deny"
    } else if risk_score >= 45 {
        "human_review_required"
    } else {
        "allow_dry_run"
    };

    json!({
        "measurement_status": "measured",
        "mode": "dry-run-only",
        "mutation_authority": "none",
        "target_resource": target,
        "change_type": change_type,
        "environment": environment,
        "risk_score": risk_score.min(100),
        "verdict": verdict,
        "checks": checks
    })
}
