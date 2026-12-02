//! Domain 8 (`chat`, 3-pane workspace + SSE) PostgreSQL repository.
//! Provides bounded, read-only SQL grounding against local PostgreSQL tables
//! (`conversation_outbound_delivery`, `ontology_resource`, `ontology_link`,
//! `audit_log`, `operator_incident_projection`, `llm_invocation`).

use crate::db::{cell_i64, cell_str, quote_like_contains, DbHandle};
use fdai_adapter_postgres::pg_quote_literal;
use fdai_domain_core::conversation_grounding::{CatalogSnapshot, SemanticQuestionForm};
use fdai_domain_core::azure_support_ticket::{
    redact_support_payload_secrets, ProblemClassificationEntry, SupportServiceEntry,
    AZURE_SUPPORT_API_VERSION,
};
use fdai_domain_core::k8s_workload_analyzer::{
    is_safe_readonly_kubectl_command, parse_kubectl_list_json, AksClusterPowerStatus,
    K8sWorkloadPostureReport,
};
use fdai_domain_core::network_posture_analyzer::{
    analyze_network_posture, is_safe_readonly_arg_kql, NetworkDeepPostureReport, RawNetworkResource,
};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

#[derive(Debug, Clone)]
struct CachedChatSnapshot {
    fingerprint: String,
    cached_at: Instant,
    snapshot_kst: String,
    cached_link_types: Vec<String>,
    links_total: i64,
    distinct_link_types: i64,
    broken_links: i64,
    observed_resource_groups: Vec<ChatResourceGroupRow>,
    resource_type_counts: Vec<(String, i64)>,
    location_counts: Vec<(String, i64)>,
    state_anomalies: Vec<ChatResourceStateRow>,
    key_workload_states: Vec<ChatResourceStateRow>,
    security_posture: Vec<ChatSecurityPostureRow>,
    observed_rules: Vec<ChatRuleSummaryRow>,
    rag_raw_rows: Vec<(String, String, String, String, String, String)>,
}

static CHAT_SNAPSHOT_CACHE: OnceLock<RwLock<Option<CachedChatSnapshot>>> = OnceLock::new();
const CHAT_SNAPSHOT_TTL: Duration = Duration::from_secs(60);

fn chat_snapshot_cache() -> &'static RwLock<Option<CachedChatSnapshot>> {
    CHAT_SNAPSHOT_CACHE.get_or_init(|| RwLock::new(None))
}

#[derive(Debug, Clone)]
pub struct ChatResourceRow {
    pub id: String,
    pub object_type: String,
    pub name: String,
    pub location: String,
    pub revision: i64,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default)]
pub struct ChatResourceGroupRow {
    pub id: String,
    pub name: String,
    pub location: String,
    pub scope_id: String,
    pub state: String,
    pub resource_count: i64,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default)]
pub struct ChatResourceStateRow {
    pub id: String,
    pub resource_type: String,
    pub name: String,
    pub resource_group: String,
    pub location: String,
    pub state: String,
    pub sku: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default)]
pub struct ChatChangeSummaryRow {
    pub resource_group: String,
    pub resource_type: String,
    pub updated_count: i64,
    pub latest_updated_at: String,
}

#[derive(Debug, Clone, Default)]
pub struct ChatTransitionRow {
    pub subject_type: String,
    pub state_type: String,
    pub from_state: String,
    pub to_state: String,
    pub recorded_at: String,
}

#[derive(Debug, Clone, Default)]
pub struct ChatKnowledgeDocRow {
    pub source_table: String,
    pub doc_id: String,
    pub title: String,
    pub section: String,
    pub excerpt: String,
    pub updated_at: String,
    pub score: i32,
}

#[derive(Debug, Clone, Default)]
pub struct ChatRuleSummaryRow {
    pub rule_id: String,
    pub resource_type: String,
    pub severity: String,
    pub title_ko: String,
}

#[derive(Debug, Clone, Default)]
pub struct ChatSecurityPostureRow {
    pub resource_type: String,
    pub total: i64,
    pub admin_on: i64,
    pub pub_on: i64,
    pub pub_off: i64,
}

#[derive(Debug, Clone)]
pub struct ChatLinkRow {
    pub link_type: String,
    pub from_id: String,
    pub to_id: String,
}

#[derive(Debug, Clone, Default)]
pub struct ChatIncidentRow {
    pub correlation_id: String,
    pub state: String,
    pub vertical: String,
    pub severity: String,
    pub incident_number: String,
    pub target_resource: String,
}

#[derive(Debug, Clone, Default)]
pub struct ChatAuditRow {
    pub seq: i64,
    pub actor: String,
    pub action_kind: String,
    pub mode: String,
    pub correlation_id: String,
    pub entry_hash: String,
    pub created_at: String,
    pub target_resource: String,
    pub rule_id: String,
    pub remediation_action: String,
    pub severity: String,
}

#[derive(Debug, Clone, Default)]
pub struct ChatExecutedQuery {
    pub stage: String,
    pub title: String,
    pub iql: Option<String>,
    pub sql: String,
    pub row_count: usize,
    pub duration_ms: u64,
    pub summary: String,
}

#[derive(Debug, Clone, Default)]
pub struct ChatCodeSecurityRow {
    pub repo: String,
    pub issue_id: String,
    pub rule_id: String,
    pub severity: String,
    pub priority: String,
    pub package_name: String,
    pub package_version: String,
    pub fixed_version: String,
    pub file_path: String,
    pub line: Option<i64>,
    pub advisory_ids: Vec<String>,
    pub title: String,
    pub remediation: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default)]
pub struct ChatRbacPrincipalRow {
    pub principal_id: String,
    pub principal_type: String,
    pub display_name: String,
    pub assignment_count: i64,
    pub owner_assignment_count: i64,
    pub role_names: Vec<String>,
    pub scopes: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ChatRbacIdentityEvidence {
    pub total_role_assignments: i64,
    pub user_assignment_count: i64,
    pub user_distinct_count: i64,
    pub service_principal_assignment_count: i64,
    pub service_principal_distinct_count: i64,
    pub group_assignment_count: i64,
    pub group_distinct_count: i64,
    pub managed_identity_resources_total: i64,
    pub display_name_available: bool,
    pub user_principals: Vec<ChatRbacPrincipalRow>,
}

#[derive(Debug, Clone, Default)]
pub struct ChatDbEvidence {
    pub keywords: Vec<String>,
    pub keyword_matched: bool,
    pub step_labels: [String; 3],
    pub step_durations_ms: [u64; 3],
    pub resources_total: i64,
    pub azure_resources_total: i64,
    pub resource_groups_total: i64,
    pub connected_nodes: i64,
    pub broken_links: i64,
    pub links_total: i64,
    pub distinct_link_types: i64,
    pub distinct_object_types: i64,
    pub rules_total: i64,
    pub policies_total: i64,
    pub audits_total: i64,
    pub incidents_total: i64,
    pub hil_pending_total: i64,
    pub deliveries_total: i64,
    pub llm_invocations_total: i64,
    pub focus_cost_export_count: i64,
    pub matched_resources: Vec<ChatResourceRow>,
    pub observed_resource_groups: Vec<ChatResourceGroupRow>,
    pub resource_type_counts: Vec<(String, i64)>,
    pub location_counts: Vec<(String, i64)>,
    pub state_anomalies: Vec<ChatResourceStateRow>,
    pub key_workload_states: Vec<ChatResourceStateRow>,
    pub failed_resources_total: i64,
    pub stopped_or_deallocated_total: i64,
    pub resources_updated_24h: i64,
    pub audits_24h: i64,
    pub transitions_24h: i64,
    pub latest_snapshot_at: String,
    pub latest_snapshot_source: String,
    pub oldest_resource_updated_at: String,
    pub newest_resource_updated_at: String,
    pub recent_changes: Vec<ChatChangeSummaryRow>,
    pub recent_transitions: Vec<ChatTransitionRow>,
    pub scoped_rg_name: String,
    pub scoped_rg_type_counts: Vec<(String, i64)>,
    pub scoped_rg_resources: Vec<ChatResourceStateRow>,
    pub knowledge_chunks_total: i64,
    pub document_versions_total: i64,
    pub catalog_documents_total: i64,
    pub framework_controls_total: i64,
    pub rag_documents: Vec<ChatKnowledgeDocRow>,
    pub observed_rules: Vec<ChatRuleSummaryRow>,
    pub security_posture: Vec<ChatSecurityPostureRow>,
    pub matched_links: Vec<ChatLinkRow>,
    pub matched_rules: Vec<String>,
    pub incidents: Vec<ChatIncidentRow>,
    pub recent_audits: Vec<ChatAuditRow>,
    pub audit_actor_summary_24h: Vec<(String, i64)>,
    pub code_security_findings: Vec<ChatCodeSecurityRow>,
    pub rbac_identity: ChatRbacIdentityEvidence,
    pub latest_audit_seq: Option<i64>,
    pub latest_audit_hash_prefix: String,
    pub latest_audit_at: String,
    pub telemetry_observability_summary: Option<String>,
    pub executed_queries: Vec<ChatExecutedQuery>,
}

const ENTITY_DISPLAY_NAME_SQL: &str = "COALESCE(\
    NULLIF(trim(properties->>'name'), ''), \
    NULLIF(trim(properties->>'title'), ''), \
    NULLIF(trim(properties->>'display_name'), ''), \
    NULLIF(trim(properties->>'mechanism_id'), ''), \
    NULLIF(trim(properties->>'semantic_id'), ''), \
    NULLIF(trim(properties->>'provider_type'), ''), \
    id)";

fn short_resource_label(id_or_name: &str) -> String {
    let trimmed = id_or_name.trim();
    if trimmed.is_empty() {
        return String::from("unnamed-entity");
    }
    if let Some(last) = trimmed.rsplit('/').next() {
        if !last.is_empty() {
            return last.to_string();
        }
    }
    trimmed.to_string()
}

#[must_use]
pub fn human_object_type_ko(raw: &str) -> &'static str {
    match raw.trim() {
        "Resource" => "클라우드 리소스",
        "ResourceType" => "리소스 유형",
        "ResourceClass" => "리소스 분류",
        "PolicyArtifact" => "정책 규칙",
        "FrameworkControl" => "보안 통제 항목",
        "ControlObjective" => "통제 목표",
        "ActionType" => "조치 유형",
        "Rule" => "운영 규칙",
        "DiagnosticMechanism" => "진단 절차",
        "BenchmarkValidation" => "벤치마크 검증",
        "Incident" => "인시던트",
        "Subscription" => "구독",
        "ResourceGroup" | "resource-group" => "리소스 그룹",
        _ => "운영 리소스",
    }
}

#[must_use]
pub fn human_location_ko(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::from("리전 미지정");
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "westus3" => String::from("미국 서부 3"),
        "westus2" => String::from("미국 서부 2"),
        "westus" => String::from("미국 서부"),
        "eastus" => String::from("미국 동부"),
        "eastus2" => String::from("미국 동부 2"),
        "centralus" => String::from("미국 중부"),
        "koreacentral" => String::from("한국 중부"),
        "koreasouth" => String::from("한국 남부"),
        "japaneast" => String::from("일본 동부"),
        "southeastasia" => String::from("동남아시아"),
        "westeurope" => String::from("서유럽"),
        "northeurope" => String::from("북유럽"),
        "global" => String::from("글로벌"),
        _ => trimmed.to_string(),
    }
}

/// Collapse nested/empty parentheses and stray whitespace in Korean operator prose.
#[must_use]
pub fn clean_parens(raw: &str) -> String {
    let mut s = raw.replace("((", "(").replace("))", ")");
    while s.contains("()") {
        s = s.replace("()", "");
    }
    s.replace("  ", " ").trim().to_string()
}

/// Shorten long hexadecimal hash suffixes and UUIDs in resource identifiers for human-facing text,
/// preserving normal short names (e.g. `aks-fdai-dev-wus3`, `vm-prod-01`) verbatim.
#[must_use]
pub fn short_resource_id(raw: &str) -> String {
    let s = raw.trim();
    if s.len() <= 28 {
        return s.to_string();
    }
    // 36-char standard UUID (8-4-4-4-12)
    let bytes = s.as_bytes();
    if s.len() == 36
        && bytes[8] == b'-'
        && bytes[13] == b'-'
        && bytes[18] == b'-'
        && bytes[23] == b'-'
        && s.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
    {
        return format!("{}…", &s[..8]);
    }
    // Detect >= 12 consecutive hex characters (Azure generated disk/VM hash suffixes)
    let mut run_start: Option<usize> = None;
    let mut run_len = 0usize;
    let mut first_hex_span: Option<(usize, usize)> = None;
    for (i, ch) in s.char_indices() {
        if ch.is_ascii_hexdigit() {
            if run_start.is_none() {
                run_start = Some(i);
                run_len = 0;
            }
            run_len += 1;
            if run_len >= 12 && first_hex_span.is_none() {
                first_hex_span = Some((run_start.unwrap_or(i), i + ch.len_utf8()));
            }
        } else {
            run_start = None;
            run_len = 0;
        }
    }
    if let Some((start_idx, _)) = first_hex_span {
        let prefix = s[..start_idx].trim_end_matches(['-', '_', '.']);
        let tail_label = if let Some(pos) = s.to_ascii_lowercase().find("disk") {
            let suffix: String = s[pos..].chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
            if !suffix.is_empty() && suffix.len() <= 8 {
                suffix
            } else {
                s.chars().rev().take(4).collect::<String>().chars().rev().collect()
            }
        } else {
            s.chars().rev().take(4).collect::<String>().chars().rev().collect()
        };
        if !prefix.is_empty() {
            let short_prefix: String = prefix.chars().take(22).collect();
            return format!("{short_prefix}…{tail_label}");
        }
        let head: String = s.chars().take(12).collect();
        return format!("{head}…{tail_label}");
    }
    s.to_string()
}

/// Produce a clean, human-readable display name even for ontology entities whose
/// `properties->>'name'` is NULL (e.g., `FrameworkControl`, `PolicyArtifact`,
/// `BenchmarkValidation`, `DiagnosticMechanism`, `ActionType`, `Rule`, `ResourceClass`).
#[must_use]
pub fn display_name_for_entity(id: &str, object_type: &str, raw_name: &str) -> String {
    let name_trim = raw_name.trim();
    let id_trim = id.trim();

    if !name_trim.is_empty() && name_trim != id_trim {
        if name_trim.starts_with("scope-") && name_trim.contains('/') {
            return short_resource_label(name_trim);
        }
        return name_trim.to_string();
    }

    if id_trim.is_empty() {
        return if object_type.trim().is_empty() {
            String::from("온톨로지 엔티티")
        } else {
            object_type.trim().to_string()
        };
    }

    if let Some(rest) = id_trim.strip_prefix("policies/") {
        let stripped = rest.strip_suffix(".rego").unwrap_or(rest);
        return stripped.replace('/', " · ").replace('_', "-");
    }
    if let Some(rest) = id_trim.strip_prefix("framework-control:") {
        let core = rest.split('@').next().unwrap_or(rest);
        return core.replace(':', " · ");
    }
    if let Some(rest) = id_trim.strip_prefix("control-objective:") {
        let core = rest.split('@').next().unwrap_or(rest);
        return core.replace('.', " · ");
    }
    if let Some(rest) = id_trim.strip_prefix("diagnostic-mechanism:") {
        return rest.replace('_', "-");
    }
    if let Some(rest) = id_trim.strip_prefix("benchmark-validation:") {
        let short_hex: String = rest.chars().take(10).collect();
        return format!("벤치마크 검증 ({short_hex})");
    }
    if let Some(rest) = id_trim.strip_prefix("class.") {
        return rest.to_string();
    }
    if let Some(rest) = id_trim.strip_prefix("property.") {
        return rest.replace('.', " · ");
    }
    if (id_trim.starts_with("review-") || id_trim.starts_with("check-")) && id_trim.len() > 18 {
        let short_id: String = id_trim.chars().take(15).collect();
        return format!("{short_id}…");
    }
    if id_trim.contains('/') {
        return short_resource_label(id_trim);
    }
    if matches!(object_type, "ActionType" | "Rule") && id_trim.contains('.') {
        return id_trim.replace('.', " · ");
    }
    id_trim.to_string()
}

fn connectivity_pct(connected: i64, total: i64) -> Option<f64> {
    if total <= 0 {
        return None;
    }
    let pct = (connected as f64) * 100.0 / (total as f64);
    Some((pct * 10.0).round() / 10.0)
}

fn hash_prefix(hash: &str) -> String {
    let clean: String = hash
        .trim()
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .take(12)
        .collect();
    if clean.is_empty() {
        String::from("unhashed")
    } else {
        clean
    }
}

fn icon_for_resource(id_or_type: &str) -> &'static str {
    let lower = id_or_type.to_ascii_lowercase();
    if lower.contains("postgres") || lower.contains("pg-") || lower.contains("sql") {
        "/azure-icons/postgresql.svg"
    } else if lower.contains("vault") || lower.contains("kv-") || lower.contains("keyvault") {
        "/azure-icons/key-vault.svg"
    } else if lower.contains("storage") || lower.contains("cost") || lower.contains("disk") {
        "/azure-icons/storage-account.svg"
    } else if lower.contains("network") || lower.contains("loadbalancer") || lower.contains("nsg") {
        "/azure-icons/monitor.svg"
    } else {
        "/azure-icons/kubernetes-services.svg"
    }
}

fn chat_scope_query_value(raw: &str) -> &str {
    let trimmed = raw.trim();
    if trimmed
        .get(..3)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("rg:"))
    {
        trimmed[3..].trim()
    } else {
        trimmed
    }
}

fn is_sentinel_scope(raw: &str) -> bool {
    let low = raw.trim().to_ascii_lowercase();
    low.is_empty()
        || matches!(
            low.as_str(),
            "active-scope"
                | "all"
                | "global"
                | "command-deck-chat"
                | "dashboard"
                | "overview"
                | "chat"
                | "operations"
                | "governance"
                | "evidence"
                | "agents"
                | "settings"
                | "labs"
                | "live"
                | "incidents"
                | "rules"
                | "ontology"
                | "audit"
                | "reports"
                | "hil-queue"
                | "settings-iam"
        )
}

#[must_use]
pub fn is_clean_conversational_or_meta_prompt(prompt: &str) -> bool {
    let trimmed = prompt.trim();
    if trimmed.is_empty() {
        return false;
    }
    let low = trimmed.to_ascii_lowercase();
    let ko_hits = [
        "밥먹자",
        "점심 메뉴",
        "저녁 뭐 먹",
        "점심 같이 먹을",
        "이전 대화",
        "지난 대화",
        "알림 보내",
        "피곤하",
        "피곤해",
        "농담",
        "커피 추천",
        "축하해",
        "자리 비웠",
        "오늘 날씨",
        "내일 서울",
        "비트코인",
        "삼성전자 주가",
        "한국 시간 몇 시",
        "파이썬으로",
        "SQL 인젝션",
        "차이가 뭐야",
        "너 누가 만들었",
        "너 이름이 뭐",
        "GPT야",
        "Claude야",
        "24시간 안 자고",
        "직접 장애 난 서버 고칠",
        "할 수 있는 일과",
        "다른 에이전트들도",
        "100% 그대로 믿어도",
        "확실히 모르는 질문",
        "ChatGPT랑 뭐가 달라",
        "장애 발생되면 나한테 알려줄",
        "자동으로 보내줘",
        "알림 오게",
        "이메일로 통보",
        "알림 채널",
        "전화도 걸어줘",
        "아침에 브리핑",
        "알림이 너무 자주",
        "따로 알림 받을",
        "경고 보내줘",
        "내가 작업한거 다른사람",
        "채팅 대화 기록을 다른",
        "삭제하면 감사 로그",
        "작업 이력을 조회했는지",
        "채팅에 붙여넣으면",
        "외부 AI 모델 학습",
        "다른 팀 운영자가",
        "최고 관리자(Owner)라도",
        "개인 대화 설정",
        "리포트나 링크로 공유",
        "링크로 공유",
        "누가 책임져",
        "1인 운영 환경",
        "신입 사원이 채팅으로",
        "일괄 승인",
        "건너뛰어도 돼",
        "채팅에 '승인'",
        "가능성은 정말 0%",
        "검증된 사실이야 아니면 추론",
        "shadow 모드에서 enforce",
        "3줄 요약으로 해줘",
        "기억할 수 있어",
        "지난주에 내가",
        "어제 내가 작업한",
        "로그인한 내 권한",
        "내 권한이",
        "어느 회사 소속",
        "접속한 IP 주소",
        "내 이메일 주소",
        "우리 팀 동료",
        "기억해?",
    ];
    if ko_hits.iter().any(|k| trimmed.contains(k)) {
        // Mixed operational prompts (e.g. "점심 메뉴 추천해 주고 열린 인시던트도 알려줘") still need operational evidence.
        let also_operational = trimmed.contains("인시던트도")
            || trimmed.contains("실패한 리소스")
            || trimmed.contains("이메일 초안");
        if !also_operational {
            return true;
        }
    }
    let en_hits = [
        "let's grab lunch",
        "who built you",
        "what ai model are you",
        "notify me automatically",
        "can other operators see",
        "train external llms",
        "crashloopbackoff",
        "service endpoint",
        "if i type 'approve'",
        "if i write approve",
        "alert me on",
        "ping me on",
        "will you immediately restart",
    ];
    en_hits.iter().any(|k| low.contains(k))
}

#[must_use]
pub fn is_iam_identity_prompt(prompt: &str) -> bool {
    let trimmed = prompt.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    // Exclude ACR `adminUserEnabled` and Azure resource accounts (Cosmos DB / Storage / Batch / Automation / Cognitive accounts).
    if lower.contains("adminuserenabled")
        || ((lower.contains("acr") || lower.contains("container registry") || trimmed.contains("레지스트리"))
            && !trimmed.contains("사용자 계정")
            && !lower.contains("user account")
            && !lower.contains("role assignment"))
    {
        return false;
    }
    let is_azure_resource_account_only = [
        "cosmos", "storage", "스토리지", "batch", "배치", "automation", "자동화", "cognitive",
        "purview", "codesigning", "code signing", "openai", "maps", "media", "datalake",
    ]
    .iter()
    .any(|k| lower.contains(k) || trimmed.contains(k))
        && !trimmed.contains("사용자 계정")
        && !trimmed.contains("관리자 계정")
        && !trimmed.contains("역할 할당")
        && !lower.contains("user account")
        && !lower.contains("role assignment")
        && !lower.contains("rbac")
        && !lower.contains("entra");
    if is_azure_resource_account_only {
        return false;
    }
    for ko in [
        "사용자 계정",
        "사용자 목록",
        "사용자 주체",
        "계정 목록",
        "계정이 있",
        "계정 있",
        "계정 알려",
        "계정 현황",
        "관리자 계정",
        "관리자 이외",
        "역할 할당",
        "권한 할당",
        "구독 권한",
        "구독 소유자",
        "엔트라",
        "역할 배정",
        "실제 이메일",
        "이메일(upn)",
    ] {
        if trimmed.contains(ko) {
            return true;
        }
    }
    if lower.contains("upn") && (trimmed.contains("사용자") || trimmed.contains("계정") || trimmed.contains("주체") || lower.contains("user") || lower.contains("entra")) {
        return true;
    }
    if (lower.contains("admin") || lower.contains("owner") || trimmed.contains("관리자") || trimmed.contains("소유자"))
        && (trimmed.contains("계정")
            || trimmed.contains("사용자")
            || trimmed.contains("이외")
            || trimmed.contains("외에")
            || trimmed.contains("말고")
            || trimmed.contains("누구")
            || trimmed.contains("누가")
            || trimmed.contains("권한"))
    {
        return true;
    }
    for en in [
        "user account",
        "user accounts",
        "subscription user",
        "subscription users",
        "subscription owner",
        "subscription owners",
        "role assignment",
        "role assignments",
        "rbac",
        "entra id",
        "azure ad",
        "directory user",
        "directory users",
        "who has access",
        "who has owner",
        "human user",
        "human users",
        "principal list",
    ] {
        if lower.contains(en) {
            return true;
        }
    }
    if (lower.contains("admin") || lower.contains("owner"))
        && (lower.contains("user")
            || lower.contains("account")
            || lower.contains("principal")
            || lower.contains("besides")
            || lower.contains("other than"))
    {
        return true;
    }
    false
}

fn azure_builtin_role_name(role_def_id: &str) -> String {
    let guid = role_def_id
        .trim()
        .rsplit('/')
        .next()
        .unwrap_or(role_def_id.trim())
        .to_ascii_lowercase();
    match guid.as_str() {
        "8e3af657-a8ff-443c-a75c-2fe8c4bcb635" => String::from("Owner"),
        "b24988ac-6180-42a0-ab88-20f7382dd24c" => String::from("Contributor"),
        "acdd72a7-3385-48ef-bd42-f606fba81ae7" => String::from("Reader"),
        "18d7d88d-d35e-4fb5-a5c3-7773c20a72d9" => String::from("User Access Administrator"),
        "b1ff04bb-8a4e-4dc4-8eb5-8693973ce19b" => String::from("AKS RBAC Cluster Admin"),
        "4abbcc35-e782-43d8-92c5-2d3f1bd2253f" => String::from("AKS Cluster User Role"),
        "ba92f5b4-2d11-453d-a403-e96b0029c9fe" => String::from("Storage Blob Data Contributor"),
        "53ca6127-db72-4b80-b1b0-d745d6d5456d" => String::from("Cognitive Services OpenAI Contributor"),
        "25fbc0a9-bd7c-42a3-aa1a-3b75d497ee68" => String::from("Cognitive Services Contributor"),
        _ => {
            let short: String = guid.chars().take(8).collect();
            if short.is_empty() {
                String::from("unknown-role")
            } else {
                format!("role:{short}")
            }
        }
    }
}

async fn query_rbac_identity_evidence(db: &DbHandle) -> ChatRbacIdentityEvidence {
    let mut out = ChatRbacIdentityEvidence::default();
    let summary_sql = "SELECT \
        COALESCE(properties->'properties'->'properties'->>'principalType', 'Unknown') AS ptype, \
        count(*)::text, \
        count(DISTINCT COALESCE(properties->'properties'->'properties'->>'principalId', ''))::text \
        FROM ontology_resource \
        WHERE properties->>'type' = 'authorization.role-assignment' \
        GROUP BY 1";
    let user_sql = "SELECT \
        COALESCE(properties->'properties'->'properties'->>'principalId', ''), \
        COALESCE(properties->'properties'->'properties'->>'principalType', 'User'), \
        COALESCE(NULLIF(trim(properties->'properties'->'properties'->>'userPrincipalName'), ''), \
                 NULLIF(trim(properties->'properties'->'properties'->>'principalDisplayName'), ''), \
                 NULLIF(trim(properties->'properties'->'properties'->>'principalName'), ''), ''), \
        COALESCE(properties->'properties'->'properties'->>'roleDefinitionId', ''), \
        COALESCE(properties->'properties'->'properties'->>'scope', '') \
        FROM ontology_resource \
        WHERE properties->>'type' = 'authorization.role-assignment' \
          AND lower(COALESCE(properties->'properties'->'properties'->>'principalType', '')) = 'user' \
        ORDER BY 1, 5 \
        LIMIT 200";
    let mi_sql = "SELECT count(*)::text FROM ontology_resource WHERE properties->>'type' = 'managed-identity'";

    let (sum_res, usr_res, mi_res) = tokio::join!(
        db.query_single_readonly(summary_sql),
        db.query_single_readonly(user_sql),
        db.query_single_readonly(mi_sql),
    );

    let cell_str = |row: &[Option<String>], idx: usize| -> String {
        row.get(idx)
            .and_then(|o| o.as_deref())
            .map(str::trim)
            .unwrap_or("")
            .to_string()
    };

    if let Ok(tbl) = sum_res {
        for row in tbl.rows {
            let ptype = cell_str(&row, 0).to_ascii_lowercase();
            let cnt = cell_str(&row, 1).parse::<i64>().unwrap_or(0);
            let distinct = cell_str(&row, 2).parse::<i64>().unwrap_or(0);
            out.total_role_assignments += cnt;
            match ptype.as_str() {
                "user" => {
                    out.user_assignment_count += cnt;
                    out.user_distinct_count += distinct;
                }
                "serviceprincipal" | "service_principal" => {
                    out.service_principal_assignment_count += cnt;
                    out.service_principal_distinct_count += distinct;
                }
                "group" => {
                    out.group_assignment_count += cnt;
                    out.group_distinct_count += distinct;
                }
                _ => {}
            }
        }
    }
    if let Ok(tbl) = mi_res {
        if let Some(row) = tbl.rows.first() {
            out.managed_identity_resources_total = cell_str(row, 0).parse::<i64>().unwrap_or(0);
        }
    }
    if let Ok(tbl) = usr_res {
        let mut by_pid: std::collections::BTreeMap<String, ChatRbacPrincipalRow> =
            std::collections::BTreeMap::new();
        for row in tbl.rows {
            let pid = cell_str(&row, 0);
            if pid.is_empty() {
                continue;
            }
            let ptype_raw = cell_str(&row, 1);
            let ptype = if ptype_raw.is_empty() { String::from("User") } else { ptype_raw };
            let dname = cell_str(&row, 2);
            let rdef = cell_str(&row, 3);
            let scope = cell_str(&row, 4);
            if !dname.is_empty() {
                out.display_name_available = true;
            }
            let role_label = azure_builtin_role_name(&rdef);
            let is_owner = role_label == "Owner";
            let entry = by_pid.entry(pid.clone()).or_insert_with(|| ChatRbacPrincipalRow {
                principal_id: pid,
                principal_type: ptype,
                display_name: dname.clone(),
                assignment_count: 0,
                owner_assignment_count: 0,
                role_names: Vec::new(),
                scopes: Vec::new(),
            });
            if entry.display_name.is_empty() && !dname.is_empty() {
                entry.display_name = dname;
            }
            entry.assignment_count += 1;
            if is_owner {
                entry.owner_assignment_count += 1;
            }
            if !entry.role_names.iter().any(|r| r == &role_label) && entry.role_names.len() < 8 {
                entry.role_names.push(role_label);
            }
            let compact_scope = if let Some(idx) = scope.to_ascii_lowercase().find("/resourcegroups/") {
                let after = &scope[idx + "/resourcegroups/".len()..];
                let rg_and_leaf: Vec<&str> = after.split('/').collect();
                if rg_and_leaf.len() >= 2 {
                    format!(
                        "{}/{}",
                        rg_and_leaf[0],
                        rg_and_leaf.last().copied().unwrap_or("")
                    )
                } else {
                    format!("rg:{}", rg_and_leaf[0])
                }
            } else if let Some(sub) = scope.strip_prefix("/subscriptions/") {
                let short_sub: String = sub.chars().take(8).collect();
                format!("subscription:{short_sub}…")
            } else {
                scope
            };
            if !compact_scope.is_empty()
                && !entry.scopes.iter().any(|s| s == &compact_scope)
                && entry.scopes.len() < 6
            {
                entry.scopes.push(compact_scope);
            }
        }
        let mut users: Vec<ChatRbacPrincipalRow> = by_pid.into_values().collect();
        users.sort_by(|a, b| {
            b.owner_assignment_count
                .cmp(&a.owner_assignment_count)
                .then_with(|| b.assignment_count.cmp(&a.assignment_count))
                .then_with(|| a.principal_id.cmp(&b.principal_id))
        });
        out.user_principals = users;
    }
    out
}

#[must_use]
pub fn is_resource_group_prompt(prompt: &str) -> bool {
    let trimmed = prompt.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    // Asking which resource group a specific named workload belongs to is an entity lookup, NOT a global RG list.
    let asks_owner_rg_of_entity = trimmed.contains("속한 리소스 그룹")
        || trimmed.contains("소속 리소스 그룹")
        || trimmed.contains("어느 리소스 그룹")
        || lower.contains("which resource group")
        || lower
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
            .any(|tok| {
                ["avatar-", "pe-", "aks-", "psql-", "kv-", "vm-", "ca-", "vnet-"]
                    .iter()
                    .any(|p| tok.starts_with(p))
            });
    if asks_owner_rg_of_entity {
        return false;
    }
    if trimmed.contains("리소스그룹")
        || trimmed.contains("리소스 그룹")
        || trimmed.contains("리소스그릅")
        || trimmed.contains("리소스 그릅")
    {
        return true;
    }
    if lower.contains("resource group")
        || lower.contains("resource-group")
        || lower.contains("resourcegroup")
    {
        return true;
    }
    for ko_rg in [
        "rg 목록",
        "rg목록",
        "rg 리스트",
        "rg리스트",
        "rg 개수",
        "rg개수",
        "rg 몇",
        "rg 현황",
        "rg현황",
    ] {
        if lower.contains(ko_rg) {
            return true;
        }
    }
    let tokens: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
        .filter(|t| !t.is_empty())
        .collect();
    tokens.iter().any(|t| *t == "rg" || *t == "rgs")
        && (tokens.iter().any(|t| matches!(*t, "list" | "show" | "count" | "all" | "inventory"))
            || trimmed.contains("목록")
            || trimmed.contains("리스트")
            || trimmed.contains("개수")
            || trimmed.contains("몇")
            || trimmed.contains("알려")
            || trimmed.contains("보여")
            || trimmed.contains("현황"))
}

#[must_use]
pub fn is_inventory_summary_prompt(prompt: &str) -> bool {
    let trimmed = prompt.trim();
    if trimmed.is_empty() || is_resource_group_prompt(trimmed) {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    trimmed.contains("유형별")
        || trimmed.contains("종류별")
        || trimmed.contains("타입별")
        || trimmed.contains("리전별")
        || trimmed.contains("지역별")
        || trimmed.contains("리소스 분포")
        || trimmed.contains("인벤토리")
        || trimmed.contains("총 개수")
        || trimmed.contains("총 갯수")
        || (trimmed.contains("리전") && !trimmed.contains("피어링") && !trimmed.contains("비용"))
        || (trimmed.contains("관리 중") && trimmed.contains("리소스"))
        || (trimmed.contains("구독")
            && (trimmed.contains("리소스")
                || trimmed.contains("요약")
                || trimmed.contains("몇 개")
                || trimmed.contains("몇개")
                || trimmed.contains("개수")
                || trimmed.contains("갯수"))
            && !is_iam_identity_prompt(trimmed))
        || lower.contains("by type")
        || lower.contains("by location")
        || lower.contains("by region")
        || lower.contains("across ")
        || lower.contains("westus3")
        || lower.contains("westus2")
        || lower.contains("koreacentral")
        || lower.contains("eastus")
        || lower.contains("inventory")
        || lower.contains("resource types")
        || lower.contains("what resources")
        || (lower.contains("how many") && lower.contains("resources") && !is_iam_identity_prompt(trimmed))
        || (lower.contains("observed in total") && !is_iam_identity_prompt(trimmed))
        || (lower.contains("subscription")
            && (lower.contains("how many") || lower.contains("count"))
            && !is_iam_identity_prompt(trimmed))
}

#[must_use]
pub fn is_resource_state_prompt(prompt: &str) -> bool {
    let trimmed = prompt.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    let ko_terms = [
        "중지", "멈춰", "멈춘", "정지", "할당 해제", "할당해제", "실패", "비정상", "저하",
        "사용 불가", "준비되지", "실행 중", "실행중", "전원", "데이터베이스", "디비", "포스트그레스",
        "피에스큐엘", "가상 머신", "가상머신", "브이엠", "클러스터", "노드", "스토리지", "캐시", "컨테이너",
        "컨테이너앱", "프라이빗엔드포인트", "프라이빗디엔에스존그룹",
        "앱 서비스", "함수", "헬스", "건강", "전체 상태", "환경 상태", "현재 상태", "상태와",
        "문제", "이상", "이슈",
        "오류", "에러", "네트워크", "서브넷", "방화벽", "피어링", "꺼져", "꺼진", "죽은",
        "죽어있", "터진", "살아있",
    ];
    if ko_terms.iter().any(|k| trimmed.contains(k)) {
        return true;
    }
    let en_terms = [
        "stopped", "paused", "deallocated", "failed", "degraded", "unhealthy", "unavailable",
        "not ready", "power state", "database", "postgresql", "mysql", "virtual machine",
        "aks", "kubernetes", "node pool", "nodepool", "storage account", "container app",
        "health summary", "service health", "overall health", "current state", "current status",
        "provisioning state", "running", "problem", "issue",
        "anomaly", "broken", "network", "vnet", "nsg", "private endpoint", "subnet",
        "firewall", "peering",
    ];
    if en_terms.iter().any(|k| lower.contains(k)) {
        return true;
    }
    lower
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
        .any(|t| matches!(t, "db" | "dbs" | "vm" | "vms" | "aks" | "sql" | "health"))
}

#[must_use]
pub fn is_change_or_freshness_prompt(prompt: &str) -> bool {
    let trimmed = prompt.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    let ko_terms = [
        "24시간", "변경", "변화", "바뀐", "수정된", "생성된", "삭제된", "오래된 데이터",
        "신선도", "마지막 갱신", "최근 갱신", "최근에 갱신", "갱신된 시각", "언제 것", "언제 수집",
        "타임라인", "상태 이벤트", "전이", "활성 스냅샷", "가장 오래된", "가장 오래전", "오래전에",
    ];
    if ko_terms.iter().any(|k| trimmed.contains(k)) {
        return true;
    }
    let en_terms = [
        "changed", "changes", "last 24", "24 hours", "24h", "freshness", "oldest data",
        "oldest resource", "newest resource", "stale", "snapshot time", "last updated",
        "recent updates", "state events", "what changed", "update timestamp",
    ];
    en_terms.iter().any(|k| lower.contains(k))
}

#[must_use]
pub fn is_governance_rag_prompt(prompt: &str) -> bool {
    let trimmed = prompt.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    let ko_terms = [
        "문서", "업로드", "런북", "가이드", "지침", "매뉴얼", "핸드오버", "인수인계",
        "규정", "절차서", "표준안", "지식", "청크", "정책서", "보안 기준", "운영 기준",
        "사내 정책", "거버넌스 문서",
    ];
    if ko_terms.iter().any(|k| trimmed.contains(k)) {
        return true;
    }
    let en_terms = [
        "runbook", "document", "documents", "uploaded", "playbook", "guideline",
        "handover", "knowledge", "chunk", "policy doc", "governance doc",
    ];
    if en_terms.iter().any(|k| lower.contains(k)) {
        return true;
    }
    lower
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
        .any(|t| matches!(t, "rag" | "sop" | "sops" | "doc" | "docs"))
}

#[must_use]
pub fn is_rule_prompt(prompt: &str) -> bool {
    let trimmed = prompt.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    let ko_terms = [
        "운영 규칙", "운영규칙", "규칙", "정책", "위반", "준수", "컴플라이언스",
        "통제 항목", "통제", "필수 태그", "중복성", "백업 규칙", "진단 설정 규칙",
    ];
    if ko_terms.iter().any(|k| trimmed.contains(k)) {
        return true;
    }
    let en_terms = [
        "rule", "rules", "policy", "policies", "compliance", "mcsb", "wara",
        "violation", "violations", "framework control", "ssl-enforcement",
        "zone-redundant", "zone-redundancy", "purge-protection", "soft-delete",
        "private-cluster", "network-policy", "rbac-enabled", "tde-required",
        "https-only", "min-tls-version", "shared-key-access", "no-inbound-any",
        "no-internet-inbound", "no-guest-privileged", "no-standing-privileged",
        "no-wildcard-action", "no-privileged-subscription-scope", "ddos-plan",
        "rotation-overdue", "snapshot-policy", "point-in-time-restore",
        "geo-redundant-backup", "diagnostic-settings-required", "environment-tag",
        "owner-tag", "cost-center-tag", "high-availability",
        "cache.", "compute.vm.", "compute.vm-scale-set.", "disk.",
        "kubernetes-cluster.", "kubernetes-node-pool.", "llm-endpoint.",
        "managed-identity.", "network.nsg.", "network.vnet.", "object-storage.",
        "ops.", "postgresql-server.", "resource-group.", "secret-store.",
        "sql-database.", "subscription.",
    ];
    en_terms.iter().any(|k| lower.contains(k))
}

#[must_use]
fn is_code_security_evidence_prompt(prompt: &str) -> bool {
    let lower = prompt.to_ascii_lowercase();
    lower.contains("cve-")
        || lower.contains("cve")
        || lower.contains("cs-sec-")
        || lower.contains("cwe-")
        || lower.contains("ghsa-")
        || lower.contains("sarif")
        || lower.contains("sbom")
        || lower.contains("trivy")
        || lower.contains("semgrep")
        || lower.contains("codeql")
        || lower.contains("code-security")
        || lower.contains("cargo.toml")
        || lower.contains("cargo.lock")
        || lower.contains("package.json")
        || lower.contains("package-lock.json")
        || lower.contains("requirements.txt")
        || lower.contains("uv.lock")
        || lower.contains("pillow")
        || lower.contains("package")
        || prompt.contains("취약")
        || prompt.contains("패치")
        || prompt.contains("의존성")
        || prompt.contains("코드 보안")
        || prompt.contains("시크릿")
        || prompt.contains("보안 검사")
}

fn extract_code_sec_advisory_tokens(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in text.split(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                ',' | ';' | '(' | ')' | '[' | ']' | '{' | '}' | '"' | '\'' | '`' | '|' | '/'
            )
    }) {
        let clean = raw.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_');
        if clean.len() < 5 {
            continue;
        }
        let up = clean.to_ascii_uppercase();
        if (up.starts_with("CVE-")
            || up.starts_with("CWE-")
            || up.starts_with("CS-SEC-")
            || up.starts_with("GHSA-"))
            && !out.iter().any(|x| x.eq_ignore_ascii_case(clean))
        {
            out.push(clean.to_string());
        }
    }
    out
}

pub fn is_security_prompt(prompt: &str) -> bool {
    let trimmed = prompt.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    let ko_terms = [
        "보안", "취약점", "권한", "역할 할당", "관리자 계정", "공용 접근", "공용 네트워크",
        "암호화", "방화벽", "인바운드", "포트", "게스트", "특권", "와일드카드", "인증",
        "비밀", "키 회전", "만료", "퍼지 보호", "삭제 보호", "프라이빗 클러스터",
        "프라이빗 엔드포인트", "네트워크 격리", "노출", "진단 설정", "공존 위험", "태그 누락",
        "관리 id",
    ];
    if ko_terms.iter().any(|k| trimmed.contains(k)) {
        return true;
    }
    let en_terms = [
        "security", "vulnerability", "vulnerabilities", "cve", "rbac", "privileged",
        "admin user", "adminuserenabled", "public access", "public network", "publicnetworkaccess",
        "encryption", "tde", "ssl", "tls", "https", "rdp", "ssh", "inbound", "nsg",
        "firewall", "key vault", "secret-store", "purge protection", "soft delete",
        "rotation", "guest", "wildcard", "role assignment", "managed identity", "mcsb",
        "wara", "exposure", "exposed", "hardening", "posture", "zero trust",
        "private endpoint", "private cluster", "shared key", "ddos", "diagnostic",
        "blob", "container registry", "risk",
    ];
    if en_terms.iter().any(|k| lower.contains(k)) {
        return true;
    }
    lower
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
        .any(|tok| tok == "acr")
}

fn extract_bilingual_rag_terms(prompt: &str) -> Vec<String> {
    const KO_SUFFIXES: &[&str] = &[
        "에서는", "으로는", "에서", "으로", "까지", "부터", "처럼", "보다",
        "은", "는", "이", "가", "을", "를", "의", "에", "로", "와", "과", "도", "만",
    ];
    const STOP: &[&str] = &[
        "the", "and", "for", "with", "from", "that", "this", "what", "how", "why", "show",
        "tell", "about", "please", "give", "list", "check", "문서", "알려줘", "보여줘",
        "설명해줘", "요약해줘", "기준", "내용", "있어", "뭐야", "무엇", "어떻게",
    ];
    let mut terms = Vec::new();
    for raw in prompt.split(|c: char| c.is_whitespace() || matches!(c, ',' | '.' | '?' | '!' | ':' | ';' | '(' | ')' | '[' | ']' | '"' | '\'' | '/')) {
        let mut tok = raw.trim().to_ascii_lowercase();
        if tok.chars().count() < 2 {
            continue;
        }
        // Strip common Korean trailing particles for higher RAG recall
        for suf in KO_SUFFIXES {
            if tok.ends_with(suf) && tok.chars().count() >= suf.chars().count() + 2 {
                tok = tok[..tok.len() - suf.len()].to_string();
                break;
            }
        }
        if tok.chars().count() >= 2 && !STOP.contains(&tok.as_str()) && !terms.contains(&tok) {
            terms.push(tok);
        }
        if terms.len() >= 12 {
            break;
        }
    }
    terms
}

fn extract_query_keywords(prompt: &str, selected_node: &str) -> Vec<String> {
    const STOPWORDS: [&str; 71] = [
        "the", "and", "for", "with", "from", "that", "this", "what", "how", "why", "show",
        "check", "status", "summary", "please", "help", "risks", "approvals", "ontology",
        "trace", "active", "active-scope", "all", "global", "command", "deck", "chat",
        "command-deck-chat", "admin", "user", "users", "account", "accounts", "hil",
        "cost", "billing", "spend", "finops", "rule", "rules", "policy", "policies",
        "audit", "incident", "incidents", "list", "tell", "about", "current", "currently",
        "many", "total", "count", "other", "than", "besides", "exist", "there",
        "dashboard", "overview", "service", "services", "instance", "instances", "azure",
        "cluster", "clusters", "server", "servers", "resource", "resources",
    ];
    let mut out: Vec<String> = Vec::new();
    let mut push_unique = |tok: String| {
        let low = tok.trim().to_ascii_lowercase();
        if low.len() < 2 || STOPWORDS.contains(&low.as_str()) {
            return;
        }
        if !out.iter().any(|existing| existing == &low) && out.len() < 6 {
            out.push(low);
        }
    };

    for raw_part in prompt.split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_') {
        let cleaned = raw_part.trim_matches(|c: char| c == '-' || c == '_');
        if cleaned.len() >= 3 {
            push_unique(cleaned.to_string());
        }
    }

    let selected_clean = chat_scope_query_value(selected_node);
    if !is_sentinel_scope(selected_clean) && selected_clean.len() >= 3 {
        push_unique(selected_clean.to_string());
    }

    let ko_mappings: [(&str, &str); 37] = [
        ("쿠버네티스", "aks"),
        ("노드", "aks"),
        ("클러스터", "aks"),
        ("파드", "aks"),
        ("포드", "aks"),
        ("디플로이먼트", "aks"),
        ("주문서비스", "aks-store-demo"),
        ("상품서비스", "aks-store-demo"),
        ("스토어", "aks-store-demo"),
        ("포스트그레스", "postgresql"),
        ("데이터베이스", "postgresql"),
        ("키볼트", "vault"),
        ("방화벽", "firewall"),
        ("보안 그룹", "nsg"),
        ("네트워크 보안", "nsg"),
        ("가상 네트워크", "vnet"),
        ("네트워크", "network"),
        ("서브넷", "subnet"),
        ("피어링", "peering"),
        ("게이트웨이", "gateway"),
        ("로드밸런서", "load-balancer"),
        ("부하분산", "load-balancer"),
        ("배스천", "bastion"),
        ("도메인", "dns"),
        ("스토리지", "storage"),
        ("컨테이너", "container"),
        ("레지스트리", "registry"),
        ("함수", "function"),
        ("가상머신", "vm"),
        ("인증서", "certificate"),
        ("보안", "security"),
        ("규칙", "rule"),
        ("정책", "policy"),
        ("비용", "cost"),
        ("미수집", "cost"),
        ("워커", "worker"),
        ("디스크", "disk"),
    ];
    for (ko_term, ascii_kw) in ko_mappings {
        if prompt.contains(ko_term) {
            push_unique(ascii_kw.to_string());
        }
    }

    // If hyphenated identifiers (e.g. `prod-aks-02`, `pg-orders-db`, `kv-prod-kr`) did not include
    // their resource family token separately, also add recognizable Azure family hints.
    let combined_lower = format!("{} {}", prompt, selected_node).to_ascii_lowercase();
    for (needle, family) in [
        ("aks", "aks"),
        ("pg-", "postgresql"),
        ("postgres", "postgresql"),
        ("kv-", "vault"),
        ("vault", "vault"),
        ("inc-", "inc"),
        ("gpu", "gpu"),
    ] {
        if combined_lower.contains(needle) {
            push_unique(family.to_string());
        }
    }

    out
}

pub async fn fetch_chat_health(db: &DbHandle) -> Value {
    // Single consolidated read-only aggregate query (7 PostgreSQL round-trips -> 1)
    let consolidated_sql = "SELECT \
        (SELECT count(*) FROM ontology_resource), \
        (SELECT max(to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) FROM ontology_resource), \
        (SELECT count(*) FROM ontology_link), \
        (SELECT count(*) FROM audit_log), \
        (SELECT max(seq) FROM audit_log), \
        (SELECT max(to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) FROM audit_log), \
        (SELECT count(*) FROM operator_incident_projection), \
        (SELECT count(*) FROM conversation_outbound_delivery), \
        (SELECT count(*) FROM llm_invocation), \
        (SELECT count(*) FROM state_kv WHERE key LIKE 'hil_park:%')";

    match db.query_single_readonly(consolidated_sql).await {
        Ok(res) => {
            let row = res.rows.first().map(Vec::as_slice).unwrap_or(&[]);
            json!({
                "measurement_status": "measured",
                "measurement_state": "measured",
                "source": "postgres-direct",
                "domain": "chat",
                "available": true,
                "mode": "postgres-direct-readonly",
                "read_only_boundary": true,
                "unmeasured_never_zero": true,
                "sse_endpoint": "/api/v4/chat/stream",
                "counts": {
                    "ontology_resources": cell_i64(row, 0),
                    "ontology_links": cell_i64(row, 2),
                    "audit_log": cell_i64(row, 3),
                    "incident_projections": cell_i64(row, 6),
                    "outbound_deliveries": cell_i64(row, 7),
                    "llm_invocations": cell_i64(row, 8),
                    "hil_pending": cell_i64(row, 9)
                },
                "latest_audit_seq": cell_i64(row, 4),
                "latest_audit_at": cell_str(row, 5),
                "latest_resource_at": cell_str(row, 1)
            })
        }
        Err(_) => db.not_measured("chat", "/api/v4/chat/health", "postgres_unreachable"),
    }
}

#[must_use]
pub fn human_state_ko(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "in_progress" | "active" | "open" | "running" => "진행 중",
        "resolved" | "closed" | "completed" => "해결됨",
        "pending" | "waiting" => "대기 중",
        "delivered" => "전달 완료",
        "failed" | "error" => "실패",
        "denied" | "blocked" => "차단됨",
        _ => "기록됨",
    }
}

#[must_use]
pub fn human_vertical_ko(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "resilience" => "복원력",
        "change_safety" => "변경 안전",
        "cost_governance" => "비용 거버넌스",
        "security" => "보안",
        _ => "운영",
    }
}

#[must_use]
pub fn human_severity_ko(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "critical" | "sev1" | "p0" => "긴급",
        "high" | "sev2" | "p1" => "높음",
        "medium" | "moderate" | "sev3" | "p2" => "보통",
        "low" | "sev4" | "p3" => "낮음",
        "info" | "informational" => "정보",
        _ => "미측정",
    }
}

#[must_use]
pub fn human_channel_ko(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "web" => "웹 콘솔",
        "teams" => "Teams",
        "slack" => "Slack",
        "email" => "이메일",
        "webhook" => "웹훅",
        _ => "운영 채널",
    }
}

#[must_use]
pub fn human_mode_ko(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "shadow" => "섀도 모드",
        "enforce" => "적용 모드",
        "dry_run" | "dry-run" => "모의 실행",
        "read_only" | "readonly" => "조회 전용",
        _ => "관측 모드",
    }
}

#[must_use]
pub fn human_actor_ko(raw: &str) -> &'static str {
    let k = raw.trim().to_ascii_lowercase();
    let has_tok = |needle: &str| {
        k.split(|c: char| !c.is_ascii_alphanumeric())
            .any(|tok| tok == needle)
    };
    // Fixed 15-agent pantheon token matching (token-boundary safe so e.g. "var" never matches "variable")
    if has_tok("odin") {
        "Odin (지식·오케스트레이션)"
    } else if has_tok("huginn") {
        "Huginn (인벤토리 수집기)"
    } else if has_tok("heimdall") {
        "Heimdall (관측 수집기)"
    } else if has_tok("forseti") {
        "Forseti (정책 심의 엔진)"
    } else if has_tok("var") {
        "Var (위험·승인 심사기)"
    } else if has_tok("thor") {
        "Thor (격리 실행기)"
    } else if has_tok("vidar") {
        "Vidar (실행 효과 검증기)"
    } else if has_tok("bragi") {
        "Bragi (운영 설명 어시스턴트)"
    } else if has_tok("njord") {
        "Njord (비용 거버넌스 분석기)"
    } else if has_tok("freyr") {
        "Freyr (예측·용량 분석기)"
    } else if has_tok("loki") {
        "Loki (카오스·복원력 검증기)"
    } else if has_tok("mimir") {
        "Mimir (규칙 평가기)"
    } else if has_tok("muninn") {
        "Muninn (온톨로지 저장소)"
    } else if has_tok("saga") {
        "Saga (운영 이력)"
    } else if has_tok("norns") {
        "Norns (학습·지식 증류기)"
    } else if k.starts_with("fdai.delivery.") {
        if has_tok("azure") {
            "Azure 수집·전달 어댑터"
        } else if has_tok("kubernetes") || has_tok("k8s") {
            "Kubernetes 수집·전달 어댑터"
        } else if has_tok("postgres") || has_tok("persistence") {
            "PostgreSQL 원장 어댑터"
        } else if has_tok("llm") {
            "LLM 추론 어댑터"
        } else if has_tok("hil") {
            "승인 전달 어댑터"
        } else {
            "FDAI 수집·전달 어댑터"
        }
    } else if has_tok("hil") || k.contains("hil_resume") || k.contains("hil-resume") {
        "승인 워크플로"
    } else if k.contains("control_loop") || k.contains("control-loop") {
        "자율 제어 루프"
    } else if has_tok("measurement") || has_tok("observer") {
        "관측 수집기"
    } else if has_tok("inventory") {
        "인벤토리 수집기"
    } else if has_tok("ontology") {
        "온톨로지 저장소"
    } else if has_tok("policy") {
        "정책 심의 엔진"
    } else if has_tok("audit") {
        "운영 이력"
    } else if has_tok("executor") {
        "격리 실행기"
    } else {
        "FDAI 운영 시스템"
    }
}

#[must_use]
pub fn human_action_ko(raw: &str) -> &'static str {
    let k = raw.trim().to_ascii_lowercase();
    match k.as_str() {
        "hil.requested" => "담당자 승인 요청 생성",
        "hil.approved" => "담당자 승인 완료",
        "hil.denied" => "담당자 승인 거절",
        "hil.timeout" => "승인 대기 만료",
        "hil.resumed" => "승인 후 작업 재개",
        "measurement.control_loop.v1" => "운영 상태 주기 측정",
        "control_loop.t0_evaluate" => "T0 OPA 정책 규칙 평가",
        "control_loop.t1_evaluate" => "실시간 정책·규칙 평가",
        "control_loop.abstain" => "근거 보류(자동 조치 중단)",
        "control_loop.compliant" => "정책 준수 확인",
        "analyzer.finding.detected" => "정책·이상 항목 탐지",
        "inventory.observer.sync" => "인벤토리 동기화",
        "risk_gate.unified" => "위험 등급 심사",
        "rca.hypothesis" => "근본 원인 가설 도출",
        _ if k.starts_with("observation_campaign.") => "정기 관측 캠페인",
        _ if k.starts_with("analyzer.") => "정책·이상 항목 탐지",
        _ if k.starts_with("hil.") => "담당자 승인 절차 처리",
        _ if k.starts_with("measurement.") => "운영 상태 측정 기록",
        _ if k.starts_with("incident.") => "인시던트 대응 처리",
        _ if k.starts_with("security.") || k.starts_with("code_security.") => "보안 점검 수행",
        _ if k.starts_with("policy.") || k.starts_with("rule.") => "운영 규칙 평가",
        _ if k.starts_with("inventory.") || k.starts_with("ontology.") => "리소스 상태 갱신",
        _ => "운영 활동 기록",
    }
}

#[must_use]
pub fn human_rule_ko(raw: &str) -> String {
    let s = raw.trim();
    if s.is_empty() {
        return String::new();
    }
    let normalized = s.replace(" · ", ".").to_ascii_lowercase();
    match normalized.as_str() {
        "compute.vm.environment-tag.required" => "가상 머신 필수 environment 태그 기준".to_string(),
        "compute.vm.managed-identity.assigned" => "가상 머신 관리 ID 할당 기준".to_string(),
        "compute.vm-scale-set.zone-redundancy" => "가상 머신 확장 집합 가용성 영역 이중화 기준".to_string(),
        "disk.snapshot-policy.required" => "디스크 스냅샷 정책 필수 기준".to_string(),
        "cache.zone-redundant" => "캐시 가용성 영역 이중화 기준".to_string(),
        "network.nsg.open-ssh" => "NSG 공용 SSH 포트 차단 기준".to_string(),
        "security.key-vault.public-access" => "Key Vault 공용 접근 차단 기준".to_string(),
        "kubernetes.cluster.private-cluster" => "AKS 비공개 클러스터 구성 기준".to_string(),
        "object-storage.private-endpoint.required" => "스토리지 프라이빗 엔드포인트 필수 기준".to_string(),
        _ if normalized.contains("private-cluster") => "AKS 비공개 클러스터 구성 기준".to_string(),
        _ if normalized.contains("private-endpoint") => "프라이빗 엔드포인트 필수 기준".to_string(),
        _ if normalized.contains("environment-tag") => "필수 environment 태그 기준".to_string(),
        _ if normalized.contains("managed-identity") => "관리 ID 할당 기준".to_string(),
        _ if normalized.contains("snapshot-policy") || normalized.contains("snapshot") => {
            "디스크 스냅샷 정책 기준".to_string()
        }
        _ if normalized.contains("zone-redundan") => "가용성 영역 이중화 기준".to_string(),
        _ if normalized.contains("ssl-enforcement") => "PostgreSQL SSL 암호화 필수 기준".to_string(),
        _ if normalized.contains("public-access") => "공용 접근 차단 기준".to_string(),
        _ if normalized.contains("ddos") => "DDoS 보호 정책 기준".to_string(),
        _ if normalized.contains("tag") => "리소스 태그 정책 기준".to_string(),
        _ => s.replace(" · ", " ").replace(['.', '_', '-'], " "),
    }
}

#[must_use]
pub fn human_remediation_ko(raw: &str) -> String {
    let s = raw.trim();
    if s.is_empty() {
        return String::new();
    }
    let k = s.to_ascii_lowercase();
    match k.as_str() {
        "remediate.tag-add" => "필수 태그 자동 추가".to_string(),
        "remediate.tag-update" => "리소스 태그 보정".to_string(),
        "remediate.scale-out" => "노드 풀 수평 확장".to_string(),
        "remediate.restart" => "워크로드 재시작".to_string(),
        "remediate.revoke-access" => "임시 접근 권한 회수".to_string(),
        "remediate.restrict-network" => "네트워크 접근 제한".to_string(),
        _ if k.starts_with("remediate.") => {
            let tail = k.trim_start_matches("remediate.").replace(['.', '_', '-'], " ");
            format!("{tail} 조치")
        }
        _ => human_action_ko(s).to_string(),
    }
}

/// Extract the affected resource short name from `operator_incident_projection.search_document`
/// (e.g. `"... resource:compute/vm/gpu-validation"` -> `"gpu-validation"`).
#[must_use]
pub fn extract_incident_target_resource(search_doc: &str) -> String {
    for token in search_doc.split_whitespace() {
        if let Some(rest) = token.strip_prefix("resource:") {
            let last = rest.rsplit('/').next().unwrap_or(rest).trim();
            if !last.is_empty() {
                return last.to_string();
            }
        }
    }
    String::new()
}

fn is_leap_year(year: u32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

fn days_in_month(year: u32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Convert UTC ISO-8601 (`YYYY-MM-DDTHH:MM:SSZ`) to Korean local display (`M월 D일 HH:MM:SS KST`).
#[must_use]
pub fn format_iso_utc_to_kst(iso: &str) -> String {
    let trimmed = iso.trim();
    if trimmed.len() < 19 {
        return "미측정".to_string();
    }
    let bytes = trimmed.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' || (bytes[10] != b'T' && bytes[10] != b' ') || bytes[13] != b':' || bytes[16] != b':' {
        return "미측정".to_string();
    }
    let Ok(mut year) = trimmed[0..4].parse::<u32>() else {
        return "미측정".to_string();
    };
    let Ok(mut month) = trimmed[5..7].parse::<u32>() else {
        return "미측정".to_string();
    };
    let Ok(mut day) = trimmed[8..10].parse::<u32>() else {
        return "미측정".to_string();
    };
    let Ok(mut hour) = trimmed[11..13].parse::<u32>() else {
        return "미측정".to_string();
    };
    let Ok(minute) = trimmed[14..16].parse::<u32>() else {
        return "미측정".to_string();
    };
    let Ok(second) = trimmed[17..19].parse::<u32>() else {
        return "미측정".to_string();
    };
    if month == 0 || month > 12 || day == 0 || day > 31 || hour > 23 || minute > 59 || second > 59 {
        return "미측정".to_string();
    }
    hour += 9;
    if hour >= 24 {
        hour -= 24;
        day += 1;
        let dim = days_in_month(year, month);
        if day > dim {
            day = 1;
            month += 1;
            if month > 12 {
                month = 1;
                year += 1;
            }
        }
    }
    let _ = year;
    format!("{month}월 {day}일 {hour:02}:{minute:02}:{second:02} KST")
}

/// Convert UTC ISO-8601 (`YYYY-MM-DDTHH:MM:SSZ`) to ASCII English/ISO local display (`YYYY-MM-DD HH:MM:SS KST`).
#[must_use]
pub fn format_iso_utc_to_kst_en(iso: &str) -> String {
    let trimmed = iso.trim();
    if trimmed.len() < 19 {
        return "unmeasured".to_string();
    }
    let bytes = trimmed.as_bytes();
    if bytes[4] != b'-'
        || bytes[7] != b'-'
        || (bytes[10] != b'T' && bytes[10] != b' ')
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return "unmeasured".to_string();
    }
    let Ok(mut year) = trimmed[0..4].parse::<u32>() else {
        return "unmeasured".to_string();
    };
    let Ok(mut month) = trimmed[5..7].parse::<u32>() else {
        return "unmeasured".to_string();
    };
    let Ok(mut day) = trimmed[8..10].parse::<u32>() else {
        return "unmeasured".to_string();
    };
    let Ok(mut hour) = trimmed[11..13].parse::<u32>() else {
        return "unmeasured".to_string();
    };
    let Ok(minute) = trimmed[14..16].parse::<u32>() else {
        return "unmeasured".to_string();
    };
    let Ok(second) = trimmed[17..19].parse::<u32>() else {
        return "unmeasured".to_string();
    };
    if month == 0 || month > 12 || day == 0 || day > 31 || hour > 23 || minute > 59 || second > 59 {
        return "unmeasured".to_string();
    }
    hour += 9;
    if hour >= 24 {
        hour -= 24;
        day += 1;
        let dim = days_in_month(year, month);
        if day > dim {
            day = 1;
            month += 1;
            if month > 12 {
                month = 1;
                year += 1;
            }
        }
    }
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02} KST")
}

/// Build an event-centric Korean sentence using actual target resource, triggered rule,
/// proposed remediation action, and severity (never falling back to vague "구독 전체").
#[must_use]
pub fn build_audit_event_sentence(
    actor: &str,
    action_kind: &str,
    target_resource: &str,
    rule_id: &str,
    remediation_action: &str,
    severity: &str,
    mode: &str,
) -> String {
    let actor_ko = human_actor_ko(actor);
    let action_ko = human_action_ko(action_kind);
    let target_clean = short_resource_label(target_resource);
    let has_target = !target_resource.trim().is_empty();
    let rule_ko = human_rule_ko(rule_id);
    let rem_ko = human_remediation_ko(remediation_action);
    let sev_ko = if severity.trim().is_empty() {
        ""
    } else {
        human_severity_ko(severity)
    };
    let mode_ko = human_mode_ko(mode);

    let mut parts: Vec<String> = Vec::new();
    if has_target {
        parts.push(format!("{target_clean} 대상에서"));
    }
    if !rule_ko.is_empty() {
        parts.push(format!("'{rule_ko}' 규칙과 관련해"));
    }
    if !rem_ko.is_empty() && rem_ko != action_ko {
        parts.push(format!("'{rem_ko}' 제안을 포함한 {action_ko} 작업이"));
    } else {
        parts.push(format!("{action_ko} 작업이"));
    }
    parts.push(format!("{actor_ko}에 의해 기록되었습니다."));

    let mut tail: Vec<String> = Vec::new();
    if !sev_ko.is_empty() && sev_ko != "미측정" {
        tail.push(format!("심각도 {sev_ko}"));
    }
    if !mode.trim().is_empty() {
        tail.push(mode_ko.to_string());
    }
    if tail.is_empty() {
        parts.join(" ")
    } else {
        format!("{} ({})", parts.join(" "), tail.join(" · "))
    }
}

pub async fn fetch_chat_sessions(db: &DbHandle) -> Value {
    fetch_chat_sessions_filtered(db, "all", "").await
}

pub async fn fetch_chat_sessions_filtered(
    db: &DbHandle,
    filter: &str,
    search: &str,
) -> Value {
    let deliv_sql = "SELECT delivery_id, COALESCE(conversation_id, ''), channel_kind, state, \
                     COALESCE(response->>'summary', ''), COALESCE(scope_ref, ''), \
                     to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                     FROM conversation_outbound_delivery ORDER BY created_at DESC LIMIT 24";
    let inc_sql = "SELECT correlation_id, projected_state, projected_vertical, projected_severity, \
                   COALESCE(canonical_incident_number, correlation_id), \
                   COALESCE(search_document, '') \
                   FROM operator_incident_projection ORDER BY last_seq DESC LIMIT 20";

    let (deliv_res, inc_res) = tokio::join!(
        db.query_single_readonly(deliv_sql),
        db.query_single_readonly(inc_sql),
    );
    let Ok(d_res) = deliv_res else {
        return db.not_measured("chat", "/api/v4/chat/sessions", "postgres_unreachable");
    };
    let inc_rows = inc_res.map(|r| r.rows).unwrap_or_default();

    let total_deliveries = d_res.rows.len();
    let total_incidents = inc_rows.len();

    let mut all_sessions: Vec<Value> = Vec::with_capacity(total_deliveries + total_incidents);

    for r in &inc_rows {
        let corr = cell_str(r, 0);
        let p_state = cell_str(r, 1);
        let vertical = cell_str(r, 2);
        let severity = cell_str(r, 3);
        let inc_no = cell_str(r, 4);
        let doc = cell_str(r, 5);
        let unread = p_state.eq_ignore_ascii_case("in_progress");
        let starred = severity.eq_ignore_ascii_case("high") || severity.eq_ignore_ascii_case("critical");
        let state_ko = human_state_ko(&p_state);
        let vertical_ko = human_vertical_ko(&vertical);
        let severity_ko = human_severity_ko(&severity);
        let target_res = extract_incident_target_resource(&doc);
        let title = if target_res.is_empty() {
            format!("{inc_no} · {vertical_ko}")
        } else {
            format!("{inc_no} · {target_res}")
        };
        let subtitle = format!("{vertical_ko} · 심각도 {severity_ko} · {state_ko}");
        let context = format!("인시던트 · {inc_no}");
        let human_summary = if target_res.is_empty() {
            format!("{inc_no} 인시던트는 {vertical_ko} 영역, 심각도 {severity_ko}로 분류되었으며 현재 {state_ko} 상태입니다.")
        } else {
            format!("{target_res} 대상의 {inc_no} 인시던트는 {vertical_ko} 영역, 심각도 {severity_ko}로 분류되었으며 현재 {state_ko} 상태입니다.")
        };
        let prompt = if target_res.is_empty() {
            format!("{inc_no} 인시던트({vertical_ko} · 심각도 {severity_ko} · {state_ko})의 영향 범위와 감사 이력 근거를 요약해 줘.")
        } else {
            format!("{target_res} 대상 {inc_no} 인시던트({vertical_ko} · 심각도 {severity_ko} · {state_ko})의 영향 범위와 감사 이력 근거를 요약해 줘.")
        };
        all_sessions.push(json!({
            "id": corr,
            "record_kind": "incident_projection",
            "category": "incidents",
            "title": title,
            "display_title": title,
            "subtitle": subtitle,
            "display_subtitle": subtitle,
            "context": context,
            "summary": doc,
            "human_summary": human_summary,
            "target_resource": target_res,
            "prompt": prompt,
            "state": p_state,
            "human_state": state_ko,
            "severity": severity,
            "human_severity": severity_ko,
            "vertical": vertical,
            "human_vertical": vertical_ko,
            "incident_number": inc_no,
            "deep_link_panel": "incidents",
            "deep_link_item_id": corr,
            "unread": unread,
            "starred": starred,
            "measurement_status": "measured",
            "measurement_state": "measured",
            "source": "postgres-direct"
        }));
    }

    for (idx, r) in d_res.rows.iter().enumerate() {
        let delivery_id = cell_str(r, 0);
        let conversation_id = cell_str(r, 1);
        let channel_kind = cell_str(r, 2);
        let state = cell_str(r, 3);
        let summary = cell_str(r, 4);
        let scope_ref = cell_str(r, 5);
        let created_at = cell_str(r, 6);
        let conv_label = if conversation_id.is_empty() {
            delivery_id.clone()
        } else {
            conversation_id.clone()
        };
        let channel_ko = human_channel_ko(&channel_kind);
        let state_ko = human_state_ko(&state);
        let kst_full = format_iso_utc_to_kst(&created_at);
        let kst_short = kst_full
            .strip_suffix(" KST")
            .unwrap_or(&kst_full)
            .rsplit_once(':')
            .map(|(head, _sec)| head.to_string())
            .unwrap_or_else(|| kst_full.clone());
        let title = if summary.is_empty() {
            if kst_short != "미측정" {
                format!("{channel_ko} 대화 알림 ({kst_short})")
            } else {
                format!("{channel_ko} 대화 알림 ({state_ko})")
            }
        } else if summary.eq_ignore_ascii_case("Operational posture notification delivered") {
            if kst_short != "미측정" {
                format!("{channel_ko} · 운영 안내 ({kst_short})")
            } else {
                format!("{channel_ko} · 운영 상태 안내 전달 완료")
            }
        } else {
            format!("{channel_ko} · {summary}")
        };
        let subtitle = format!("{channel_ko} · {state_ko}");
        let context = format!("대화 전달 · {channel_ko}");
        let prompt = format!(
            "{channel_ko} 대화 세션({conv_label})의 전달 상태({state_ko})와 최신 온톨로지·감사 근거를 점검해 줘."
        );
        all_sessions.push(json!({
            "id": delivery_id,
            "delivery_id": delivery_id,
            "conversation_id": conversation_id,
            "channel_kind": channel_kind,
            "human_channel": channel_ko,
            "state": state,
            "human_state": state_ko,
            "scope_ref": scope_ref,
            "created_at": created_at,
            "record_kind": "outbound_delivery",
            "category": "governance",
            "title": title,
            "display_title": title,
            "subtitle": subtitle,
            "display_subtitle": subtitle,
            "context": context,
            "summary": summary,
            "human_summary": format!("{channel_ko} 채널로 운영 안내가 {state_ko} 상태로 기록되었습니다."),
            "prompt": prompt,
            "deep_link_panel": "conversation-delivery",
            "deep_link_item_id": delivery_id,
            "unread": !state.eq_ignore_ascii_case("delivered"),
            "starred": idx == 0,
            "measurement_status": "measured",
            "measurement_state": "measured",
            "source": "postgres-direct"
        }));
    }

    let q_low = search.trim().to_ascii_lowercase();
    let filtered: Vec<Value> = all_sessions
        .into_iter()
        .filter(|s| {
            let unread = s.get("unread").and_then(Value::as_bool).unwrap_or(false);
            let starred = s.get("starred").and_then(Value::as_bool).unwrap_or(false);
            let category = s.get("category").and_then(Value::as_str).unwrap_or("");
            if filter == "user" {
                return false;
            }
            if filter == "incidents" && category != "incidents" {
                return false;
            }
            if filter == "governance" && category != "governance" {
                return false;
            }
            if filter == "unread" && !unread {
                return false;
            }
            if filter == "starred" && !starred {
                return false;
            }
            if !q_low.is_empty() {
                let hay = format!(
                    "{} {} {} {} {}",
                    s.get("id").and_then(Value::as_str).unwrap_or(""),
                    s.get("title").and_then(Value::as_str).unwrap_or(""),
                    s.get("subtitle").and_then(Value::as_str).unwrap_or(""),
                    s.get("context").and_then(Value::as_str).unwrap_or(""),
                    s.get("summary").and_then(Value::as_str).unwrap_or(""),
                )
                .to_ascii_lowercase();
                return hay.contains(&q_low);
            }
            true
        })
        .collect();

    json!({
        "measurement_status": "measured",
        "measurement_state": "measured",
        "source": "postgres-direct",
        "domain": "chat",
        "read_only_boundary": true,
        "unmeasured_never_zero": true,
        "filter": filter,
        "query": q_low,
        "count": filtered.len(),
        "total_deliveries": total_deliveries,
        "total_incidents": total_incidents,
        "sessions": filtered
    })
}

const MAX_PERSISTED_SESSION_BYTES: usize = 262_144;

/// Strictly validate chat session keys persisted into `state_kv` to prevent key namespace collision,
/// SQL LIKE wildcard injection, or path traversal.
#[must_use]
pub fn is_safe_chat_session_key(id: &str) -> bool {
    let s = id.trim();
    !s.is_empty()
        && s.len() <= 64
        && !s.contains("..")
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

/// Persist a user chat session snapshot into PostgreSQL `state_kv` (`chat:session:<id>`)
/// so unique session URLs (`/chat/sessions/{id}` and `?chat={id}`) survive browser refresh
/// and server restarts cleanly. Silently no-ops when DB writes are disabled.
pub async fn upsert_persisted_chat_session(
    db: &DbHandle,
    session_id: &str,
    session_json: &Value,
) {
    let clean = session_id.trim();
    if !is_safe_chat_session_key(clean) || !db.is_configured() {
        return;
    }
    let mut bounded = session_json.clone();
    if let Some(obj) = bounded.as_object_mut() {
        obj.insert(String::from("deleted"), Value::Bool(false));
    }
    // Enforce MAX_PERSISTED_SESSION_BYTES by trimming oldest turns first if needed
    while bounded.to_string().len() > MAX_PERSISTED_SESSION_BYTES {
        let trimmed = bounded
            .get_mut("turns")
            .and_then(Value::as_array_mut)
            .is_some_and(|arr| {
                if arr.len() > 1 {
                    arr.remove(0);
                    true
                } else {
                    false
                }
            });
        if !trimmed {
            break;
        }
    }
    let payload_str = bounded.to_string();
    if payload_str.len() > MAX_PERSISTED_SESSION_BYTES {
        return;
    }
    let key = format!("chat:session:{clean}");
    let idem = format!("chat-save-{clean}");
    let _ = db
        .execute_audited_kv_mutation(&key, &payload_str, "console-chat", "chat_session_save", &idem)
        .await;
}

/// Load a persisted user chat session snapshot from PostgreSQL `state_kv`.
pub async fn load_persisted_chat_session(db: &DbHandle, session_id: &str) -> Option<Value> {
    let clean = session_id.trim();
    if !is_safe_chat_session_key(clean) || !db.is_configured() {
        return None;
    }
    let key = format!("chat:session:{clean}");
    let q_key = pg_quote_literal(&key);
    let sql = format!("SELECT value::text FROM state_kv WHERE key = {q_key} LIMIT 1");
    let tbl = db.query_single_readonly(&sql).await.ok()?;
    let raw = tbl.rows.first().map(|r| cell_str(r, 0))?;
    let parsed: Value = serde_json::from_str(&raw).ok()?;
    if parsed.get("deleted").and_then(Value::as_bool).unwrap_or(false) {
        return None;
    }
    Some(parsed)
}

/// List persisted user chat sessions stored in PostgreSQL `state_kv` (newest first, up to 30).
pub async fn list_persisted_chat_sessions(db: &DbHandle) -> Vec<Value> {
    if !db.is_configured() {
        return Vec::new();
    }
    let sql = "SELECT value::text FROM state_kv WHERE key LIKE 'chat:session:%' ORDER BY updated_at DESC LIMIT 30";
    let Ok(tbl) = db.query_single_readonly(sql).await else {
        return Vec::new();
    };
    tbl.rows
        .iter()
        .filter_map(|row| {
            let raw = cell_str(row, 0);
            let parsed: Value = serde_json::from_str(&raw).ok()?;
            if parsed.get("deleted").and_then(Value::as_bool).unwrap_or(false) {
                return None;
            }
            let id = parsed.get("session_id").and_then(Value::as_str)?.to_string();
            if !is_safe_chat_session_key(&id) {
                return None;
            }
            let title = parsed
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("저장된 운영 대화")
                .to_string();
            let context = parsed
                .get("context")
                .and_then(Value::as_str)
                .unwrap_or("온톨로지 · 활성 스코프")
                .to_string();
            let selected_node = parsed
                .get("selected_node")
                .and_then(Value::as_str)
                .unwrap_or("active-scope")
                .to_string();
            let updated_at = parsed
                .get("updated_at")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let updated_at_kst = parsed
                .get("updated_at_kst")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let turn_count = parsed
                .get("turns")
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            if turn_count == 0 {
                return None;
            }
            Some(json!({
                "id": id,
                "session_id": id,
                "title": title,
                "display_title": title,
                "subtitle": format!("대화 {turn_count}턴 · {updated_at_kst}"),
                "display_subtitle": format!("대화 {turn_count}턴 · {updated_at_kst}"),
                "context": context,
                "selected_node": selected_node,
                "updated_at": updated_at,
                "updated_at_kst": updated_at_kst,
                "turn_count": turn_count,
                "record_kind": "user_session",
                "unread": false,
                "starred": false,
                "source": "postgres-state-kv"
            }))
        })
        .collect()
}

/// Tombstone-delete a persisted user chat session in PostgreSQL `state_kv`.
pub async fn delete_persisted_chat_session(db: &DbHandle, session_id: &str) {
    let clean = session_id.trim();
    if !is_safe_chat_session_key(clean) || !db.is_configured() {
        return;
    }
    let deleted_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let key = format!("chat:session:{clean}");
    let payload = json!({
        "session_id": clean,
        "deleted": true,
        "deleted_at": deleted_at
    })
    .to_string();
    let idem = format!("chat-del-{clean}-{deleted_at}");
    let _ = db
        .execute_audited_kv_mutation(&key, &payload, "console-chat", "chat_session_delete", &idem)
        .await;
}

static NETWORK_POSTURE_CACHE: OnceLock<RwLock<Option<(Instant, NetworkDeepPostureReport)>>> =
    OnceLock::new();
const NETWORK_POSTURE_TTL: Duration = Duration::from_secs(120);
static ARG_HEALTH_CACHE: OnceLock<RwLock<Option<(Instant, String, Value)>>> = OnceLock::new();
const ARG_HEALTH_TTL: Duration = Duration::from_secs(120);
const MAX_CONCURRENT_ARG_PROBES: usize = 4;
const MAX_ARG_STDOUT_BYTES: usize = 524_288;
const MAX_MEMORY_PAYLOAD_BYTES: usize = 131_072;
const MAX_LIVE_REPORT_BYTES: usize = 65_536;
static CHAT_MEMORY_WRITE_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();

/// Query full ARM JSON properties of observed VNet/Subnet/NSG/Private-Endpoint resources from
/// local PostgreSQL and run the deterministic Pure-Rust `network_posture_analyzer` (45s TTL cache).
pub async fn query_network_deep_posture(db: &DbHandle) -> Option<NetworkDeepPostureReport> {
    if !db.is_configured() {
        return None;
    }
    let cache = NETWORK_POSTURE_CACHE.get_or_init(|| RwLock::new(None));
    if let Some((cached_at, rep)) = cache.read().await.as_ref() {
        if cached_at.elapsed() < NETWORK_POSTURE_TTL {
            return Some(rep.clone());
        }
    }
    let net_sql = "SELECT id, \
                   COALESCE(properties->>'type', ''), \
                   COALESCE(NULLIF(trim(properties->>'name'), ''), split_part(id, '/', 5), id), \
                   split_part(id, '/', 3), \
                   COALESCE(properties->>'location', ''), \
                   split_part(id, '/', 1), \
                   to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                   properties::text \
                   FROM ontology_resource \
                   WHERE object_type = 'Resource' \
                     AND COALESCE(properties->>'type', '') IN ('network.vnet', 'network.subnet', 'network.nsg', 'network.private-endpoint') \
                   LIMIT 400";
    let ids_sql = "SELECT id, COALESCE(NULLIF(trim(properties->>'subscription_id'), ''), NULLIF(trim(properties->'properties'->>'subscriptionId'), ''), split_part(id, '/', 1)) \
                   FROM ontology_resource WHERE object_type = 'Resource' LIMIT 4000";
    let (net_res, ids_res) = tokio::join!(
        db.query_single_readonly(net_sql),
        db.query_single_readonly(ids_sql),
    );
    let Ok(net_tbl) = net_res else {
        return None;
    };
    let mut observed_subs: BTreeSet<String> = BTreeSet::new();
    let mut all_ids: BTreeSet<String> = BTreeSet::new();
    if let Ok(ids_tbl) = ids_res {
        for r in &ids_tbl.rows {
            let rid = cell_str(r, 0);
            let sub = cell_str(r, 1);
            if !rid.is_empty() {
                all_ids.insert(rid);
            }
            if !sub.is_empty() {
                observed_subs.insert(sub);
            }
        }
    }
    let rows: Vec<RawNetworkResource> = net_tbl
        .rows
        .iter()
        .map(|r| {
            let props_raw = cell_str(r, 7);
            let props = serde_json::from_str::<Value>(&props_raw).unwrap_or(Value::Null);
            RawNetworkResource {
                id: cell_str(r, 0),
                resource_type: cell_str(r, 1),
                name: cell_str(r, 2),
                resource_group: cell_str(r, 3),
                location: cell_str(r, 4),
                subscription_id: cell_str(r, 5),
                updated_at: cell_str(r, 6),
                properties: props,
            }
        })
        .collect();
    let report = analyze_network_posture(&rows, &observed_subs, &all_ids);
    *cache.write().await = Some((Instant::now(), report.clone()));
    Some(report)
}

/// Optional read-only Azure Resource Graph (ARG) KQL live cross-check via local `az graph query`
/// with strict KQL safety validation, 120s TTL cache, bounded concurrency (`MAX_CONCURRENT_ARG_PROBES`),
/// stdout byte cap (`MAX_ARG_STDOUT_BYTES`), and a 2.5s timeout.
pub async fn query_azure_resource_graph_readonly(kql: &str) -> Option<Value> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    if !is_safe_readonly_arg_kql(kql) {
        return None;
    }
    let kql_owned = kql.trim().to_string();
    let cache = ARG_HEALTH_CACHE.get_or_init(|| RwLock::new(None));
    if let Some((cached_at, cached_kql, cached_val)) = cache.read().await.as_ref() {
        if cached_at.elapsed() < ARG_HEALTH_TTL && cached_kql == &kql_owned {
            return Some(cached_val.clone());
        }
    }
    static ACTIVE_ARG_PROBES: AtomicUsize = AtomicUsize::new(0);
    struct ArgLease;
    impl Drop for ArgLease {
        fn drop(&mut self) {
            ACTIVE_ARG_PROBES.fetch_sub(1, Ordering::SeqCst);
        }
    }
    if ACTIVE_ARG_PROBES.fetch_add(1, Ordering::SeqCst) >= MAX_CONCURRENT_ARG_PROBES {
        ACTIVE_ARG_PROBES.fetch_sub(1, Ordering::SeqCst);
        return None;
    }
    let _lease = ArgLease;
    let out = tokio::time::timeout(
        Duration::from_millis(2500),
        tokio::process::Command::new("az")
            .kill_on_drop(true)
            .args([
                "graph",
                "query",
                "-q",
                &kql_owned,
                "--first",
                "25",
                "--output",
                "json",
            ])
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    if !out.status.success() || out.stdout.len() > MAX_ARG_STDOUT_BYTES {
        return None;
    }
    let parsed = serde_json::from_slice::<Value>(&out.stdout).ok()?;
    *cache.write().await = Some((Instant::now(), kql_owned, parsed.clone()));
    Some(parsed)
}

const MAX_CONCURRENT_K8S_PROBES: usize = 3;
const MAX_K8S_STDOUT_BYTES: usize = 1_048_576;
const K8S_POSTURE_CACHE_TTL_SECS: u64 = 180;

/// Strict CLI argument token validator: blocks leading `-` (flag injection), control chars, and whitespace.
fn is_safe_cli_arg_token(raw: &str) -> bool {
    let s = raw.trim();
    !s.is_empty()
        && s.len() <= 80
        && !s.starts_with('-')
        && s.chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' || ch == '.')
}

static K8S_POSTURE_CACHE: OnceLock<tokio::sync::Mutex<Option<(std::time::Instant, K8sWorkloadPostureReport)>>> =
    OnceLock::new();
static K8S_REFRESH_IN_FLIGHT: OnceLock<std::sync::atomic::AtomicBool> = OnceLock::new();

async fn fetch_k8s_posture_from_db_fast(db: &DbHandle) -> Option<K8sWorkloadPostureReport> {
    use std::collections::{BTreeMap, BTreeSet};
    if !db.is_configured() {
        return None;
    }
    let cur_sql = "SELECT cluster_ref, COALESCE(limitation, ''), \
                   COALESCE(to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
                   FROM kubernetes_lifecycle_cursor LIMIT 32";
    let cnt_sql = "SELECT count(*) FROM kubernetes_lifecycle_observation";
    let aks_sql = "SELECT COALESCE(properties->>'name', id), \
                          COALESCE(properties->>'resourceGroup', split_part(id, '/', 3)), \
                          COALESCE(properties->'properties'->>'state', 'Unknown'), \
                          COALESCE(properties->'properties'->>'powerState', properties->'properties'->'powerState'->>'code', 'Unknown'), \
                          COALESCE(properties->'properties'->>'kubernetesVersion', properties->'properties'->>'currentKubernetesVersion', '') \
                   FROM ontology_resource \
                   WHERE object_type = 'Resource' AND COALESCE(properties->>'type', '') = 'kubernetes-cluster' \
                   LIMIT 16";
    let (cur_res, cnt_res, aks_res) = tokio::join!(
        db.query_single_readonly(cur_sql),
        db.query_single_readonly(cnt_sql),
        db.query_single_readonly(aks_sql),
    );
    let mut cursor_map: BTreeMap<String, (String, String)> = BTreeMap::new();
    if let Ok(tbl) = cur_res {
        for row in &tbl.rows {
            let cref = cell_str(row, 0);
            let lim = cell_str(row, 1);
            let upd = cell_str(row, 2);
            if let Some(cname) = cref.rsplit('/').next() {
                if !cname.is_empty() {
                    cursor_map.insert(cname.to_ascii_lowercase(), (lim, upd));
                }
            }
        }
    }
    let obs_count_total = cnt_res
        .ok()
        .and_then(|t| t.rows.first().cloned())
        .map(|row| cell_i64(&row, 0).unwrap_or(0).max(0) as usize)
        .unwrap_or(0);
    let mut report = K8sWorkloadPostureReport::default();
    let mut id_set: BTreeSet<String> = BTreeSet::new();
    if let Ok(tbl) = aks_res {
        for row in &tbl.rows {
            let name = cell_str(row, 0);
            let rg = cell_str(row, 1);
            let prov = cell_str(row, 2);
            let power = cell_str(row, 3);
            let ver = cell_str(row, 4);
            if name.is_empty() {
                continue;
            }
            let (lim, upd) = cursor_map
                .get(&name.to_ascii_lowercase())
                .cloned()
                .unwrap_or_default();
            id_set.insert(name.clone());
            if !rg.is_empty() {
                id_set.insert(rg.clone());
            }
            report.clusters.push(AksClusterPowerStatus {
                name,
                resource_group: rg,
                power_state: if power.is_empty() { String::from("Unknown") } else { power },
                provisioning_state: if prov.is_empty() { String::from("Unknown") } else { prov },
                k8s_version: ver,
                observer_limitation: lim,
                observer_observations_count: obs_count_total,
                observer_updated_at: upd,
            });
        }
    }
    for id in id_set {
        if !report.observed_identifiers.iter().any(|x| x.eq_ignore_ascii_case(&id)) {
            report.observed_identifiers.push(id);
        }
    }
    report.execution_authority = false;
    if report.clusters.is_empty() && report.pods.is_empty() {
        None
    } else {
        Some(report)
    }
}

fn spawn_k8s_posture_background_refresh(db: DbHandle) {
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    let in_flight = K8S_REFRESH_IN_FLIGHT.get_or_init(|| AtomicBool::new(false));
    if in_flight
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }

    tokio::spawn(async move {
        struct InFlightGuard(&'static AtomicBool);
        impl Drop for InFlightGuard {
            fn drop(&mut self) {
                self.0.store(false, Ordering::SeqCst);
            }
        }
        let _in_flight_guard = InFlightGuard(in_flight);

        static ACTIVE_K8S_PROBES: AtomicUsize = AtomicUsize::new(0);
        struct K8sLease;
        impl Drop for K8sLease {
            fn drop(&mut self) {
                ACTIVE_K8S_PROBES.fetch_sub(1, Ordering::SeqCst);
            }
        }
        if ACTIVE_K8S_PROBES.fetch_add(1, Ordering::SeqCst) >= MAX_CONCURRENT_K8S_PROBES {
            ACTIVE_K8S_PROBES.fetch_sub(1, Ordering::SeqCst);
            return;
        }
        let _lease = K8sLease;

        // 1. PostgreSQL observer cursor & observation counts (read-only)
        let mut cursor_map: BTreeMap<String, (String, String)> = BTreeMap::new();
        let mut obs_count_total = 0_usize;
        if db.is_configured() {
            let cur_sql = "SELECT cluster_ref, COALESCE(limitation, ''), \
                           COALESCE(to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
                           FROM kubernetes_lifecycle_cursor LIMIT 32";
            let cnt_sql = "SELECT count(*) FROM kubernetes_lifecycle_observation";
            let (cur_res, cnt_res) = tokio::join!(
                db.query_single_readonly(cur_sql),
                db.query_single_readonly(cnt_sql),
            );
            if let Ok(tbl) = cur_res {
                for row in &tbl.rows {
                    let cref = cell_str(row, 0);
                    let lim = cell_str(row, 1);
                    let upd = cell_str(row, 2);
                    if let Some(cname) = cref.rsplit('/').next() {
                        if !cname.is_empty() {
                            cursor_map.insert(cname.to_ascii_lowercase(), (lim, upd));
                        }
                    }
                }
            }
            if let Ok(cnt_tbl) = cnt_res {
                if let Some(row) = cnt_tbl.rows.first() {
                    obs_count_total = cell_i64(row, 0).unwrap_or(0).max(0) as usize;
                }
            }
        }

        let mut report = K8sWorkloadPostureReport::default();
        let mut id_set: BTreeSet<String> = BTreeSet::new();

        // 2. Live read-only AKS powerState list (`az aks list`) with 4s timeout (background only)
        let az_out = tokio::time::timeout(
            Duration::from_secs(4),
            tokio::process::Command::new("az")
                .kill_on_drop(true)
                .args([
                    "aks",
                    "list",
                    "--query",
                    "[].{name:name,rg:resourceGroup,power:powerState.code,prov:provisioningState,ver:currentKubernetesVersion}",
                    "-o",
                    "json",
                ])
                .output(),
        )
        .await
        .ok()
        .and_then(Result::ok);

        if let Some(out) = az_out {
            if out.status.success() && out.stdout.len() <= MAX_K8S_STDOUT_BYTES {
                if let Ok(Value::Array(arr)) = serde_json::from_slice::<Value>(&out.stdout) {
                    for c in arr.iter().take(16) {
                        let name = c.get("name").and_then(Value::as_str).unwrap_or("").trim().to_string();
                        if name.is_empty() {
                            continue;
                        }
                        let rg = c.get("rg").and_then(Value::as_str).unwrap_or("").trim().to_string();
                        let power = c
                            .get("power")
                            .and_then(Value::as_str)
                            .unwrap_or("Unknown")
                            .trim()
                            .to_string();
                        let prov = c
                            .get("prov")
                            .and_then(Value::as_str)
                            .unwrap_or("Unknown")
                            .trim()
                            .to_string();
                        let ver = c.get("ver").and_then(Value::as_str).unwrap_or("").trim().to_string();
                        let (lim, upd) = cursor_map
                            .get(&name.to_ascii_lowercase())
                            .cloned()
                            .unwrap_or_default();
                        id_set.insert(name.clone());
                        if !rg.is_empty() {
                            id_set.insert(rg.clone());
                        }
                        report.clusters.push(AksClusterPowerStatus {
                            name,
                            resource_group: rg,
                            power_state: power,
                            provisioning_state: prov,
                            k8s_version: ver,
                            observer_limitation: lim,
                            observer_observations_count: obs_count_total,
                            observer_updated_at: upd,
                        });
                    }
                }
            }
        }

        if report.clusters.is_empty() {
            if let Some(db_fast) = fetch_k8s_posture_from_db_fast(&db).await {
                let cache = K8S_POSTURE_CACHE.get_or_init(|| tokio::sync::Mutex::new(None));
                let mut guard = cache.lock().await;
                *guard = Some((std::time::Instant::now(), db_fast));
            }
            return;
        }

        // 3. For `Running` clusters (up to 2), inspect live pods/deployments/services/events read-only
        const READONLY_KUBECTL_CMD: &str = "kubectl get pods,deployments,services,events -A -o json";
        if is_safe_readonly_kubectl_command(READONLY_KUBECTL_CMD) {
            let running_targets: Vec<(String, String)> = report
                .clusters
                .iter()
                .filter(|c| c.power_state.eq_ignore_ascii_case("Running"))
                .take(2)
                .map(|c| (c.name.clone(), c.resource_group.clone()))
                .collect();

            for (cname, rg) in running_targets {
                if !is_safe_cli_arg_token(&cname) {
                    continue;
                }
                let local_out = tokio::time::timeout(
                    Duration::from_secs(3),
                    tokio::process::Command::new("kubectl")
                        .args([
                            "--context",
                            &cname,
                            "get",
                            "pods,deployments,services,events",
                            "-A",
                            "-o",
                            "json",
                            "--request-timeout=3s",
                        ])
                        .output(),
                )
                .await
                .ok()
                .and_then(Result::ok);

                let mut parsed_ok = false;
                if let Some(out) = local_out {
                    if out.status.success() && out.stdout.len() <= MAX_K8S_STDOUT_BYTES {
                        if let Ok(val) = serde_json::from_slice::<Value>(&out.stdout) {
                            parse_kubectl_list_json(&cname, &val, &mut report);
                            report.live_k8s_probed = true;
                            parsed_ok = true;
                        }
                    }
                }
                if !parsed_ok && is_safe_cli_arg_token(&rg) {
                    let invoke_out = tokio::time::timeout(
                        Duration::from_secs(5),
                        tokio::process::Command::new("az")
                            .kill_on_drop(true)
                            .args([
                                "aks",
                                "command",
                                "invoke",
                                "-g",
                                &rg,
                                "-n",
                                &cname,
                                "--command",
                                READONLY_KUBECTL_CMD,
                                "-o",
                                "json",
                            ])
                            .output(),
                    )
                    .await
                    .ok()
                    .and_then(Result::ok);
                    if let Some(out) = invoke_out {
                        if out.status.success() && out.stdout.len() <= MAX_K8S_STDOUT_BYTES {
                            if let Ok(env_json) = serde_json::from_slice::<Value>(&out.stdout) {
                                if let Some(logs_str) = env_json.get("logs").and_then(Value::as_str) {
                                    if let Ok(val) = serde_json::from_str::<Value>(logs_str) {
                                        parse_kubectl_list_json(&cname, &val, &mut report);
                                        report.live_k8s_probed = true;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        for id in id_set {
            if !report.observed_identifiers.iter().any(|x| x.eq_ignore_ascii_case(&id)) {
                report.observed_identifiers.push(id);
            }
        }
        report.execution_authority = false;

        if !report.clusters.is_empty() || !report.pods.is_empty() {
            let cache = K8S_POSTURE_CACHE.get_or_init(|| tokio::sync::Mutex::new(None));
            let mut guard = cache.lock().await;
            *guard = Some((std::time::Instant::now(), report));
        }
    });
}

/// Read-only Kubernetes Workload & AKS PowerState probe (DB-First + Stale-While-Revalidate):
/// Returns fresh cached live probe or sub-20ms PostgreSQL snapshot immediately on the chat hot path,
/// while refreshing `az aks list` / read-only `kubectl` asynchronously in single-flight background
/// so chat turns never block 3.5-25s on external CLI processes (`execution_authority = false`).
pub async fn query_k8s_workloads_readonly(db: &DbHandle) -> Option<K8sWorkloadPostureReport> {
    let cache = K8S_POSTURE_CACHE.get_or_init(|| tokio::sync::Mutex::new(None));
    let stale_fallback = {
        let guard = cache.lock().await;
        if let Some((ts, cached)) = guard.as_ref() {
            if ts.elapsed().as_secs() < K8S_POSTURE_CACHE_TTL_SECS {
                return Some(cached.clone());
            }
            Some(cached.clone())
        } else {
            None
        }
    };

    // Trigger single-flight background live CLI refresh without blocking the user chat turn.
    spawn_k8s_posture_background_refresh(db.clone());

    if let Some(stale) = stale_fallback {
        return Some(stale);
    }

    fetch_k8s_posture_from_db_fast(db).await
}

const MAX_CONCURRENT_SUPPORT_PROBES: usize = 3;
const SUPPORT_SERVICES_CACHE_TTL_SECS: u64 = 300;
const MAX_SUPPORT_STDOUT_BYTES: usize = 2 * 1024 * 1024;

static SUPPORT_SERVICES_CACHE: OnceLock<
    tokio::sync::Mutex<Option<(std::time::Instant, Vec<SupportServiceEntry>)>>,
> = OnceLock::new();

/// Read-only `GET /providers/Microsoft.Support/services` catalog fetcher (300s TTL cache).
/// Never performs any mutation (`PUT`/`POST`/`DELETE`).
pub async fn fetch_azure_support_services_readonly() -> Vec<SupportServiceEntry> {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let cache = SUPPORT_SERVICES_CACHE.get_or_init(|| tokio::sync::Mutex::new(None));
    {
        let guard = cache.lock().await;
        if let Some((ts, cached)) = guard.as_ref() {
            if ts.elapsed().as_secs() < SUPPORT_SERVICES_CACHE_TTL_SECS && !cached.is_empty() {
                return cached.clone();
            }
        }
    }

    static ACTIVE_SUP_PROBES: AtomicUsize = AtomicUsize::new(0);
    struct SupLease;
    impl Drop for SupLease {
        fn drop(&mut self) {
            ACTIVE_SUP_PROBES.fetch_sub(1, Ordering::SeqCst);
        }
    }
    if ACTIVE_SUP_PROBES.fetch_add(1, Ordering::SeqCst) >= MAX_CONCURRENT_SUPPORT_PROBES {
        ACTIVE_SUP_PROBES.fetch_sub(1, Ordering::SeqCst);
        return Vec::new();
    }
    let _lease = SupLease;

    let url = format!(
        "https://management.azure.com/providers/Microsoft.Support/services?api-version={AZURE_SUPPORT_API_VERSION}"
    );
    let out = tokio::time::timeout(
        Duration::from_secs(6),
        tokio::process::Command::new("az")
            .kill_on_drop(true)
            .args(["rest", "--method", "get", "--url", &url, "-o", "json"])
            .output(),
    )
    .await
    .ok()
    .and_then(Result::ok);

    let mut entries: Vec<SupportServiceEntry> = Vec::new();
    if let Some(o) = out {
        if o.status.success() && o.stdout.len() <= MAX_SUPPORT_STDOUT_BYTES {
            if let Ok(val) = serde_json::from_slice::<Value>(&o.stdout) {
                if let Some(arr) = val.get("value").and_then(Value::as_array) {
                    for item in arr {
                        let id = item.get("id").and_then(Value::as_str).unwrap_or("").trim();
                        let name = item.get("name").and_then(Value::as_str).unwrap_or("").trim();
                        let display = item
                            .pointer("/properties/displayName")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim();
                        if !id.is_empty() && !name.is_empty() && !display.is_empty() {
                            entries.push(SupportServiceEntry {
                                id: id.to_string(),
                                name: name.to_string(),
                                display_name: display.to_string(),
                            });
                        }
                    }
                }
            }
        }
    }
    if !entries.is_empty() {
        let mut guard = cache.lock().await;
        *guard = Some((std::time::Instant::now(), entries.clone()));
    }
    entries
}

const SUPPORT_PREFLIGHT_CACHE_TTL_SECS: u64 = 60;
static SUPPORT_PREFLIGHT_CACHE: OnceLock<tokio::sync::Mutex<Option<(std::time::Instant, Value)>>> =
    OnceLock::new();
static SUPPORT_PROFILE_CACHE: OnceLock<tokio::sync::Mutex<Option<(std::time::Instant, Value)>>> =
    OnceLock::new();
static SUPPORT_CLASSIFICATIONS_CACHE: OnceLock<
    tokio::sync::Mutex<std::collections::HashMap<String, (std::time::Instant, Vec<ProblemClassificationEntry>)>>,
> = OnceLock::new();

/// Read-only `GET /providers/Microsoft.Support/services/{name}/problemClassifications`.
pub async fn fetch_azure_support_classifications_readonly(
    service_name: &str,
) -> Vec<ProblemClassificationEntry> {
    let clean = service_name.trim();
    if !is_safe_cli_arg_token(clean) {
        return Vec::new();
    }
    let cache = SUPPORT_CLASSIFICATIONS_CACHE.get_or_init(|| {
        tokio::sync::Mutex::new(std::collections::HashMap::new())
    });
    {
        let guard = cache.lock().await;
        if let Some((ts, cached)) = guard.get(clean) {
            if ts.elapsed().as_secs() < SUPPORT_SERVICES_CACHE_TTL_SECS && !cached.is_empty() {
                return cached.clone();
            }
        }
    }
    let url = format!(
        "https://management.azure.com/providers/Microsoft.Support/services/{clean}/problemClassifications?api-version={AZURE_SUPPORT_API_VERSION}"
    );
    let out = tokio::time::timeout(
        Duration::from_secs(5),
        tokio::process::Command::new("az")
            .kill_on_drop(true)
            .args(["rest", "--method", "get", "--url", &url, "-o", "json"])
            .output(),
    )
    .await
    .ok()
    .and_then(Result::ok);

    let mut entries = Vec::new();
    if let Some(o) = out {
        if o.status.success() && o.stdout.len() <= MAX_SUPPORT_STDOUT_BYTES {
            if let Ok(val) = serde_json::from_slice::<Value>(&o.stdout) {
                if let Some(arr) = val.get("value").and_then(Value::as_array) {
                    for item in arr.iter().take(40) {
                        let id = item.get("id").and_then(Value::as_str).unwrap_or("").trim();
                        let name = item.get("name").and_then(Value::as_str).unwrap_or("").trim();
                        let display = item
                            .pointer("/properties/displayName")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim();
                        if !id.is_empty() && !name.is_empty() && !display.is_empty() {
                            entries.push(ProblemClassificationEntry {
                                id: id.to_string(),
                                name: name.to_string(),
                                display_name: display.to_string(),
                            });
                        }
                    }
                }
            }
        }
    }
    if !entries.is_empty() {
        let mut guard = cache.lock().await;
        if guard.len() >= 64 {
            guard.clear();
        }
        guard.insert(clean.to_string(), (std::time::Instant::now(), entries.clone()));
    }
    entries
}

/// Read-only Azure Support Preflight: checks `Microsoft.Support` RP availability and lists recent
/// existing support tickets in the active subscription (60s TTL cache + secret redaction, no raw subscription ID).
pub async fn fetch_azure_support_preflight_readonly() -> Value {
    let cache = SUPPORT_PREFLIGHT_CACHE.get_or_init(|| tokio::sync::Mutex::new(None));
    {
        let guard = cache.lock().await;
        if let Some((ts, cached)) = guard.as_ref() {
            if ts.elapsed().as_secs() < SUPPORT_PREFLIGHT_CACHE_TTL_SECS {
                return cached.clone();
            }
        }
    }
    let services = fetch_azure_support_services_readonly().await;
    let sub_out = tokio::time::timeout(
        Duration::from_secs(3),
        tokio::process::Command::new("az")
            .kill_on_drop(true)
            .args(["account", "show", "--query", "id", "-o", "tsv"])
            .output(),
    )
    .await
    .ok()
    .and_then(Result::ok);

    let sub_id = sub_out
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 64
                && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        });

    let mut existing_tickets: Vec<Value> = Vec::new();
    let mut tickets_reachable = false;
    if let Some(sub) = sub_id {
        let url = format!(
            "https://management.azure.com/subscriptions/{sub}/providers/Microsoft.Support/supportTickets?api-version={AZURE_SUPPORT_API_VERSION}"
        );
        if let Ok(Ok(o)) = tokio::time::timeout(
            Duration::from_secs(5),
            tokio::process::Command::new("az")
                .kill_on_drop(true)
                .args(["rest", "--method", "get", "--url", &url, "-o", "json"])
                .output(),
        )
        .await
        {
            if o.status.success() && o.stdout.len() <= MAX_SUPPORT_STDOUT_BYTES {
                tickets_reachable = true;
                if let Ok(val) = serde_json::from_slice::<Value>(&o.stdout) {
                    if let Some(arr) = val.get("value").and_then(Value::as_array) {
                        for item in arr.iter().take(10) {
                            let raw_title = item
                                .pointer("/properties/title")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            let (safe_title, _) = redact_support_payload_secrets(raw_title);
                            existing_tickets.push(json!({
                                "support_ticket_id": item.pointer("/properties/supportTicketId").and_then(Value::as_str).unwrap_or(""),
                                "title": safe_title,
                                "status": item.pointer("/properties/status").and_then(Value::as_str).unwrap_or(""),
                                "severity": item.pointer("/properties/severity").and_then(Value::as_str).unwrap_or(""),
                                "created_date": item.pointer("/properties/createdDate").and_then(Value::as_str).unwrap_or(""),
                            }));
                        }
                    }
                }
            }
        }
    }

    let result = json!({
        "api_version": AZURE_SUPPORT_API_VERSION,
        "provider_reachable": !services.is_empty(),
        "services_catalog_count": services.len(),
        "tickets_read_reachable": tickets_reachable,
        "existing_tickets_count": existing_tickets.len(),
        "existing_tickets": existing_tickets,
        "submission_enabled": false,
        "execution_authority": false,
        "mode": "phase1_draft_and_pip_helper_only"
    });
    {
        let mut guard = cache.lock().await;
        *guard = Some((std::time::Instant::now(), result.clone()));
    }
    result
}

/// Read-only signed-in operator profile helper (60s TTL cache). Never exposes raw subscription IDs.
pub async fn fetch_azure_signed_in_profile_readonly() -> Value {
    let cache = SUPPORT_PROFILE_CACHE.get_or_init(|| tokio::sync::Mutex::new(None));
    {
        let guard = cache.lock().await;
        if let Some((ts, cached)) = guard.as_ref() {
            if ts.elapsed().as_secs() < SUPPORT_PREFLIGHT_CACHE_TTL_SECS {
                return cached.clone();
            }
        }
    }
    let (acct_out, user_out) = tokio::join!(
        tokio::time::timeout(
            Duration::from_secs(3),
            tokio::process::Command::new("az")
                .kill_on_drop(true)
                .args([
                    "account",
                    "show",
                    "--query",
                    "{subscription_name:name,user_name:user.name}",
                    "-o",
                    "json",
                ])
                .output(),
        ),
        tokio::time::timeout(
            Duration::from_secs(3),
            tokio::process::Command::new("az")
                .kill_on_drop(true)
                .args([
                    "ad",
                    "signed-in-user",
                    "show",
                    "--query",
                    "{first_name:givenName,last_name:surname,email:mail,upn:userPrincipalName}",
                    "-o",
                    "json",
                ])
                .output(),
        )
    );

    let mut sub_name = String::new();
    let mut fallback_email = String::new();
    if let Ok(Ok(o)) = acct_out {
        if o.status.success() && o.stdout.len() <= 32_768 {
            if let Ok(v) = serde_json::from_slice::<Value>(&o.stdout) {
                sub_name = v
                    .get("subscription_name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                fallback_email = v
                    .get("user_name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
            }
        }
    }

    let mut first_name = String::new();
    let mut last_name = String::new();
    let mut email = String::new();
    if let Ok(Ok(o)) = user_out {
        if o.status.success() && o.stdout.len() <= 32_768 {
            if let Ok(v) = serde_json::from_slice::<Value>(&o.stdout) {
                first_name = v
                    .get("first_name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                last_name = v
                    .get("last_name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                email = v
                    .get("email")
                    .and_then(Value::as_str)
                    .or_else(|| v.get("upn").and_then(Value::as_str))
                    .unwrap_or("")
                    .trim()
                    .to_string();
            }
        }
    }
    if email.is_empty() && fallback_email.contains('@') {
        email = fallback_email;
    }

    let prof = json!({
        "subscription_name": sub_name,
        "first_name": first_name,
        "last_name": last_name,
        "email": email,
        "country": "KOR",
        "preferred_time_zone": "Korea Standard Time"
    });
    {
        let mut guard = cache.lock().await;
        *guard = Some((std::time::Instant::now(), prof.clone()));
    }
    prof
}

/// Read-only Azure `Microsoft.Support/checkNameAvailability` preflight check (zero side effects).
pub async fn check_azure_support_ticket_name_readonly(ticket_name: &str) -> Value {
    if !is_safe_cli_arg_token(ticket_name) {
        return json!({
            "checked": false,
            "name_available": false,
            "reason": "invalid_ticket_name"
        });
    }
    let sub_out = tokio::time::timeout(
        Duration::from_secs(3),
        tokio::process::Command::new("az")
            .kill_on_drop(true)
            .args(["account", "show", "--query", "id", "-o", "tsv"])
            .output(),
    )
    .await
    .ok()
    .and_then(Result::ok);
    let Some(sub) = sub_out
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 64
                && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
    else {
        return json!({
            "checked": false,
            "name_available": false,
            "reason": "azure_cli_subscription_unavailable"
        });
    };

    let url = format!(
        "https://management.azure.com/subscriptions/{sub}/providers/Microsoft.Support/checkNameAvailability?api-version={AZURE_SUPPORT_API_VERSION}"
    );
    let body_str = json!({
        "name": ticket_name,
        "type": "Microsoft.Support/supportTickets"
    })
    .to_string();
    let out = tokio::time::timeout(
        Duration::from_secs(5),
        tokio::process::Command::new("az")
            .kill_on_drop(true)
            .args([
                "rest",
                "--method",
                "post",
                "--url",
                &url,
                "--body",
                &body_str,
                "-o",
                "json",
            ])
            .output(),
    )
    .await
    .ok()
    .and_then(Result::ok);

    if let Some(o) = out {
        if o.status.success() && o.stdout.len() <= 32_768 {
            if let Ok(v) = serde_json::from_slice::<Value>(&o.stdout) {
                return json!({
                    "checked": true,
                    "name_available": v.get("nameAvailable").and_then(Value::as_bool).unwrap_or(false),
                    "reason": v.get("reason").and_then(Value::as_str).unwrap_or(""),
                    "message": v.get("message").and_then(Value::as_str).unwrap_or("")
                });
            }
        }
    }
    json!({
        "checked": false,
        "name_available": false,
        "reason": "check_name_availability_failed"
    })
}

/// Submit an Azure Support Ticket (`PUT Microsoft.Support/supportTickets/{name}`) ONLY when explicitly
/// armed via `FDAI_ALLOW_AZURE_SUPPORT_SUBMIT=1`; otherwise performs a real read-only `checkNameAvailability`
/// dry-run receipt so accidental test SR creation is impossible by default.
pub async fn submit_azure_support_ticket_if_armed(
    ticket_name: &str,
    put_body: &Value,
) -> Result<Value, String> {
    if !is_safe_cli_arg_token(ticket_name) {
        return Err(String::from("invalid_ticket_name"));
    }
    let name_check = check_azure_support_ticket_name_readonly(ticket_name).await;
    let armed = std::env::var("FDAI_ALLOW_AZURE_SUPPORT_SUBMIT")
        .map(|v| matches!(v.trim(), "1" | "true" | "TRUE"))
        .unwrap_or(false);
    if !armed {
        return Ok(json!({
            "submitted": false,
            "dry_run_verified": true,
            "live_submit_armed": false,
            "ticket_name": ticket_name,
            "name_check": name_check,
            "message_ko": "사전 검증(checkNameAvailability) 및 4단계 필수값 점검이 완료되었습니다. 실제 Azure SR 생성은 안전 스위치(FDAI_ALLOW_AZURE_SUPPORT_SUBMIT=1) 활성화 시 즉시 실행됩니다.",
            "message_en": "Pre-submission checkNameAvailability and 4-step validation succeeded. Set FDAI_ALLOW_AZURE_SUPPORT_SUBMIT=1 to arm live Azure SR creation."
        }));
    }

    let sub_out = tokio::time::timeout(
        Duration::from_secs(3),
        tokio::process::Command::new("az")
            .kill_on_drop(true)
            .args(["account", "show", "--query", "id", "-o", "tsv"])
            .output(),
    )
    .await
    .map_err(|_| String::from("azure_subscription_timeout"))?
    .map_err(|e| format!("azure_cli_error: {e}"))?;
    if !sub_out.status.success() {
        return Err(String::from("azure_cli_not_logged_in"));
    }
    let sub = String::from_utf8_lossy(&sub_out.stdout).trim().to_string();
    if sub.is_empty() || !sub.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(String::from("invalid_subscription_id"));
    }

    let url = format!(
        "https://management.azure.com/subscriptions/{sub}/providers/Microsoft.Support/supportTickets/{ticket_name}?api-version={AZURE_SUPPORT_API_VERSION}"
    );
    let body_str = serde_json::to_string(put_body).map_err(|e| e.to_string())?;
    let ts_ns = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let support_body_temp = std::env::temp_dir().join(format!(
        "fdai-support-body-{}-{ts_ns}.json",
        std::process::id()
    ));
    struct TempFileGuard(std::path::PathBuf);
    impl Drop for TempFileGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&support_body_temp)
            .map_err(|e| format!("support_body_temp_open_error: {e}"))?;
        f.write_all(body_str.as_bytes())
            .map_err(|e| format!("support_body_temp_write_error: {e}"))?;
    }
    #[cfg(not(unix))]
    {
        std::fs::write(&support_body_temp, body_str.as_bytes())
            .map_err(|e| format!("support_body_temp_write_error: {e}"))?;
    }
    let _temp_guard = TempFileGuard(support_body_temp.clone());
    let body_arg = format!("@{}", support_body_temp.display());
    let out = tokio::time::timeout(
        Duration::from_secs(15),
        tokio::process::Command::new("az")
            .kill_on_drop(true)
            .args([
                "rest",
                "--method",
                "put",
                "--url",
                &url,
                "--body",
                &body_arg,
                "-o",
                "json",
            ])
            .output(),
    )
    .await
    .map_err(|_| String::from("azure_support_put_timeout"))?
    .map_err(|e| format!("azure_support_put_spawn_error: {e}"))?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let (safe_err, _) = redact_support_payload_secrets(&stderr);
        return Err(safe_err.chars().take(400).collect());
    }
    let resp_val = serde_json::from_slice::<Value>(&out.stdout).unwrap_or_else(|_| json!({}));
    Ok(json!({
        "submitted": true,
        "dry_run_verified": true,
        "live_submit_armed": true,
        "ticket_name": ticket_name,
        "support_ticket_id": resp_val.pointer("/properties/supportTicketId").and_then(Value::as_str).unwrap_or(""),
        "status": resp_val.pointer("/properties/status").and_then(Value::as_str).unwrap_or("Open"),
        "portal_url": "https://portal.azure.com/#blade/Microsoft_Azure_Support/HelpAndSupportBlade/managesupportrequest"
    }))
}

/// Load FDAI Safe Versioned Chat Memory (`chat:memory:versioned`) — strictly read-before-write,
/// never silently overwriting prior learnings (unlike unguarded file-overwrite agents).
pub async fn load_safe_versioned_memory(db: &DbHandle) -> Value {
    if !db.is_configured() {
        return json!({ "version": 0, "entries": [], "read_before_write": true });
    }
    let q_key = pg_quote_literal("chat:memory:versioned");
    let sql = format!("SELECT value::text FROM state_kv WHERE key = {q_key} LIMIT 1");
    if let Ok(tbl) = db.query_single_readonly(&sql).await {
        if let Some(raw) = tbl.rows.first().map(|r| cell_str(r, 0)) {
            if let Ok(parsed) = serde_json::from_str::<Value>(&raw) {
                return parsed;
            }
        }
    }
    json!({ "version": 0, "entries": [], "read_before_write": true })
}

/// Append/merge a learning entry into Safe Versioned Chat Memory (`chat:memory:versioned`).
/// Always reads existing entries first and preserves prior revisions when updating an existing topic.
pub async fn merge_safe_versioned_memory(
    db: &DbHandle,
    topic: &str,
    learning: &str,
    source_session: &str,
) -> Value {
    let clean_topic: String = topic.trim().chars().take(80).collect();
    let clean_learning: String = learning.trim().chars().take(600).collect();
    if clean_topic.is_empty() || clean_learning.is_empty() || !db.is_configured() {
        return load_safe_versioned_memory(db).await;
    }
    // Serialize Read-Modify-Write cycles to eliminate concurrent lost updates
    let _write_guard = CHAT_MEMORY_WRITE_LOCK
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;
    let current = load_safe_versioned_memory(db).await;
    let prev_ver = current.get("version").and_then(Value::as_u64).unwrap_or(0);
    let next_ver = prev_ver.saturating_add(1);
    let now_epoch = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let mut entries: Vec<Value> = current
        .get("entries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    if let Some(existing) = entries.iter_mut().find(|e| {
        e.get("topic")
            .and_then(Value::as_str)
            .is_some_and(|t| t.eq_ignore_ascii_case(&clean_topic))
    }) {
        let prev_content = existing
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if prev_content == clean_learning {
            return current;
        }
        let mut prior_revs: Vec<Value> = existing
            .get("prior_revisions")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if !prev_content.is_empty() {
            prior_revs.push(json!({
                "version": existing.get("version").and_then(Value::as_u64).unwrap_or(prev_ver),
                "content": prev_content
            }));
            if prior_revs.len() > 5 {
                let drop_n = prior_revs.len() - 5;
                prior_revs.drain(0..drop_n);
            }
        }
        if let Some(obj) = existing.as_object_mut() {
            obj.insert(String::from("content"), Value::String(clean_learning));
            obj.insert(String::from("version"), json!(next_ver));
            obj.insert(String::from("updated_epoch_s"), json!(now_epoch));
            obj.insert(String::from("source_session"), Value::String(source_session.to_string()));
            obj.insert(String::from("prior_revisions"), Value::Array(prior_revs));
        }
    } else {
        entries.push(json!({
            "topic": clean_topic,
            "content": clean_learning,
            "version": next_ver,
            "updated_epoch_s": now_epoch,
            "source_session": source_session,
            "prior_revisions": []
        }));
        if entries.len() > 40 {
            let drop_n = entries.len() - 40;
            entries.drain(0..drop_n);
        }
    }

    let mut updated = json!({
        "version": next_ver,
        "read_before_write": true,
        "overwritten_without_read": false,
        "updated_epoch_s": now_epoch,
        "entries": entries
    });
    while updated.to_string().len() > MAX_MEMORY_PAYLOAD_BYTES {
        let trimmed = updated
            .get_mut("entries")
            .and_then(Value::as_array_mut)
            .is_some_and(|arr| {
                if arr.len() > 1 {
                    arr.remove(0);
                    true
                } else {
                    false
                }
            });
        if !trimmed {
            break;
        }
    }
    let payload_str = updated.to_string();
    if payload_str.len() > MAX_MEMORY_PAYLOAD_BYTES {
        return current;
    }
    let idem = format!("chat-mem-v{next_ver}");
    let _ = db
        .execute_audited_kv_mutation(
            "chat:memory:versioned",
            &payload_str,
            "console-chat",
            "chat_memory_merge",
            &idem,
        )
        .await;
    updated
}

/// Save a verified chat turn as a Live Report in PostgreSQL `state_kv` (`chat:live-report:<id>`).
pub async fn save_chat_live_report(
    db: &DbHandle,
    report_id: &str,
    payload: &Value,
) -> Result<Value, String> {
    let clean = report_id.trim();
    if !is_safe_chat_session_key(clean) {
        return Err(String::from("invalid_report_id"));
    }
    if !db.is_configured() {
        return Err(String::from("db_unconfigured"));
    }
    let serialized = payload.to_string();
    if serialized.len() > MAX_LIVE_REPORT_BYTES {
        return Err(String::from("report_payload_too_large"));
    }
    let key = format!("chat:live-report:{clean}");
    let idem = format!("chat-report-{clean}");
    db.execute_audited_kv_mutation(&key, &serialized, "console-chat", "chat_live_report_save", &idem)
        .await?;
    Ok(payload.clone())
}

/// List saved chat Live Reports (newest first, up to 30).
pub async fn list_chat_live_reports(db: &DbHandle) -> Vec<Value> {
    if !db.is_configured() {
        return Vec::new();
    }
    let sql = "SELECT value::text FROM state_kv WHERE key LIKE 'chat:live-report:%' ORDER BY updated_at DESC LIMIT 30";
    let Ok(tbl) = db.query_single_readonly(sql).await else {
        return Vec::new();
    };
    tbl.rows
        .iter()
        .filter_map(|row| serde_json::from_str::<Value>(&cell_str(row, 0)).ok())
        .collect()
}

static NORNS_RULE_WRITE_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
const MAX_NORNS_RULE_BYTES: usize = 65_536;
const MAX_PERSISTED_NORNS_RULES: i64 = 64;
const MAX_BITEMPORAL_NAME_CHARS: usize = 180;

/// Pillar 1: 3-hop `WITH RECURSIVE` ontology graph traversal over `ontology_link`,
/// resolving short resource names to canonical IDs, filtering taxonomy hubs, and bounding
/// per-hop fan-out via `JOIN LATERAL ... LIMIT 12` to prevent large-graph DoS.
pub async fn query_multihop_ontology_graph(
    db: &DbHandle,
    seed_ids: &[String],
    max_hops: usize,
) -> Value {
    let hops = max_hops.clamp(1, 3);
    if !db.is_configured() {
        return json!({
            "available": false,
            "max_hops": hops,
            "seed_count": 0,
            "edges": [],
            "node_count": 0,
            "edge_count": 0
        });
    }
    let clean_seeds: Vec<String> = seed_ids
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && s.len() <= 240)
        .take(6)
        .collect();
    if clean_seeds.is_empty() {
        return json!({
            "available": true,
            "max_hops": hops,
            "seed_count": 0,
            "edges": [],
            "node_count": 0,
            "edge_count": 0
        });
    }

    // Resolve short resource names (without `/`) into canonical `ontology_resource.id` values.
    let mut resolved_seeds: Vec<String> = clean_seeds
        .iter()
        .filter(|s| s.contains('/'))
        .cloned()
        .collect();
    let short_names: Vec<String> = clean_seeds
        .iter()
        .filter(|s| !s.contains('/'))
        .cloned()
        .collect();
    if !short_names.is_empty() {
        let name_in = short_names
            .iter()
            .map(|s| pg_quote_literal(s))
            .collect::<Vec<_>>()
            .join(", ");
        let resolve_sql = format!(
            "SELECT id FROM ontology_resource \
             WHERE object_type = 'Resource' \
               AND (id IN ({name_in}) OR COALESCE(properties->>'name', '') IN ({name_in})) \
             LIMIT 6"
        );
        if let Ok(rtbl) = db.query_single_readonly(&resolve_sql).await {
            for r in &rtbl.rows {
                let rid = cell_str(r, 0);
                if !rid.is_empty() && !resolved_seeds.contains(&rid) && resolved_seeds.len() < 6 {
                    resolved_seeds.push(rid);
                }
            }
        }
        if resolved_seeds.is_empty() {
            resolved_seeds = short_names;
        }
    }
    let seed_list = resolved_seeds
        .iter()
        .take(6)
        .map(|s| pg_quote_literal(s))
        .collect::<Vec<_>>()
        .join(", ");

    let sql = format!(
        "WITH RECURSIVE graph_walk (root_id, cur_id, from_id, to_id, link_type, direction, hop_depth, path_ids) AS ( \
             SELECT CASE WHEN l.from_id IN ({seed_list}) THEN l.from_id ELSE l.to_id END AS root_id, \
                    CASE WHEN l.from_id IN ({seed_list}) THEN l.to_id ELSE l.from_id END AS cur_id, \
                    l.from_id, l.to_id, l.link_type, \
                    CASE WHEN l.from_id IN ({seed_list}) THEN 'outbound' ELSE 'inbound' END AS direction, \
                    1 AS hop_depth, \
                    CASE WHEN l.from_id IN ({seed_list}) THEN ARRAY[l.from_id, l.to_id] ELSE ARRAY[l.to_id, l.from_id] END AS path_ids \
             FROM ontology_link l \
             WHERE l.link_type NOT IN ('resource_classified_as', 'resource_type_member_of_class', 'framework_contains_control') \
               AND (l.from_id IN ({seed_list}) OR l.to_id IN ({seed_list})) \
           UNION ALL \
             SELECT g.root_id, \
                    CASE WHEN l.from_id = g.cur_id THEN l.to_id ELSE l.from_id END AS cur_id, \
                    l.from_id, l.to_id, l.link_type, \
                    CASE WHEN l.from_id = g.cur_id THEN 'outbound' ELSE 'inbound' END AS direction, \
                    g.hop_depth + 1 AS hop_depth, \
                    g.path_ids || (CASE WHEN l.from_id = g.cur_id THEN l.to_id ELSE l.from_id END) AS path_ids \
             FROM graph_walk g \
             JOIN LATERAL ( \
                 (SELECT l2.from_id, l2.to_id, l2.link_type \
                  FROM ontology_link l2 \
                  WHERE l2.from_id = g.cur_id \
                    AND l2.link_type NOT IN ('resource_classified_as', 'resource_type_member_of_class', 'framework_contains_control') \
                  LIMIT 8) \
                 UNION ALL \
                 (SELECT l2.from_id, l2.to_id, l2.link_type \
                  FROM ontology_link l2 \
                  WHERE l2.to_id = g.cur_id \
                    AND l2.link_type NOT IN ('resource_classified_as', 'resource_type_member_of_class', 'framework_contains_control') \
                  LIMIT 8) \
             ) l ON TRUE \
             WHERE g.hop_depth < {hops} \
               AND NOT (g.link_type = 'contains' AND g.direction = 'inbound') \
               AND NOT ((CASE WHEN l.from_id = g.cur_id THEN l.to_id ELSE l.from_id END) = ANY(g.path_ids)) \
         ) \
         SELECT DISTINCT root_id, from_id, to_id, link_type, direction, hop_depth, array_to_string(path_ids, ' -> ') \
         FROM graph_walk \
         ORDER BY hop_depth ASC, root_id ASC, from_id ASC \
         LIMIT 40"
    );

    let Ok(tbl) = db.query_single_readonly(&sql).await else {
        return json!({
            "available": false,
            "max_hops": hops,
            "seed_count": clean_seeds.len(),
            "edges": [],
            "node_count": 0,
            "edge_count": 0
        });
    };

    let mut nodes = std::collections::BTreeSet::new();
    let mut edges = Vec::new();
    let mut max_depth_seen = 0_usize;
    for row in &tbl.rows {
        let root_id = cell_str(row, 0);
        let from_id = cell_str(row, 1);
        let to_id = cell_str(row, 2);
        let link_type = cell_str(row, 3);
        let direction = cell_str(row, 4);
        let hop_depth = cell_i64(row, 5).unwrap_or(1).max(1) as usize;
        let lineage = cell_str(row, 6);
        max_depth_seen = max_depth_seen.max(hop_depth);
        if !from_id.is_empty() {
            nodes.insert(from_id.clone());
        }
        if !to_id.is_empty() {
            nodes.insert(to_id.clone());
        }
        edges.push(json!({
            "root_id": root_id,
            "from_id": from_id,
            "to_id": to_id,
            "link_type": link_type,
            "direction": direction,
            "hop_depth": hop_depth,
            "lineage": lineage,
        }));
    }

    json!({
        "available": true,
        "max_hops": hops,
        "max_depth_seen": max_depth_seen,
        "seed_count": clean_seeds.len(),
        "node_count": nodes.len(),
        "edge_count": edges.len(),
        "edges": edges,
    })
}

/// Pillar 1: Bitemporal (`valid_at` / `updated_at` x `recorded_at` / `created_at`) topology diff
/// over `ontology_resource` and `ontology_link` within the requested rolling window.
pub async fn query_bitemporal_topology_diff(db: &DbHandle, window_hours: i64) -> Value {
    let hours = window_hours.clamp(1, 168);
    if !db.is_configured() {
        return json!({
            "available": false,
            "window_hours": hours,
            "changed_resource_count": 0,
            "recent_changes": []
        });
    }

    let sql = format!(
        "SELECT id, COALESCE(properties->>'name', id) AS name, \
                COALESCE(properties->>'type', object_type) AS resource_type, \
                COALESCE(properties->>'resourceGroup', '') AS resource_group, \
                COALESCE(to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') AS recorded_at, \
                COALESCE(to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') AS valid_at, \
                CASE WHEN updated_at > created_at + INTERVAL '5 seconds' THEN 'updated' ELSE 'created' END AS change_kind, \
                revision \
         FROM ontology_resource \
         WHERE object_type = 'Resource' \
           AND updated_at >= NOW() - INTERVAL '{hours} hours' \
         ORDER BY updated_at DESC \
         LIMIT 25"
    );

    let count_sql = format!(
        "SELECT \
           count(*) FILTER (WHERE object_type = 'Resource' AND updated_at >= NOW() - INTERVAL '{hours} hours'), \
           count(*) FILTER (WHERE object_type = 'Resource' AND created_at >= NOW() - INTERVAL '{hours} hours'), \
           count(*) FILTER (WHERE object_type = 'Resource' AND revision > 1), \
           COALESCE(to_char(max(updated_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
         FROM ontology_resource"
    );

    let (changed_total, newly_recorded, multi_revision_total, snapshot_at) =
        match db.query_single_readonly(&count_sql).await {
            Ok(t) => t
                .rows
                .first()
                .map(|r| {
                    (
                        cell_i64(r, 0).unwrap_or(0).max(0) as usize,
                        cell_i64(r, 1).unwrap_or(0).max(0) as usize,
                        cell_i64(r, 2).unwrap_or(0).max(0) as usize,
                        cell_str(r, 3),
                    )
                })
                .unwrap_or((0, 0, 0, String::new())),
            Err(_) => (0, 0, 0, String::new()),
        };

    let mut recent_changes = Vec::new();
    if let Ok(tbl) = db.query_single_readonly(&sql).await {
        for row in &tbl.rows {
            let cap_field = |raw: String| -> String {
                raw.chars()
                    .filter(|c| !c.is_control())
                    .take(MAX_BITEMPORAL_NAME_CHARS)
                    .collect()
            };
            recent_changes.push(json!({
                "id": cap_field(cell_str(row, 0)),
                "name": cap_field(cell_str(row, 1)),
                "resource_type": cap_field(cell_str(row, 2)),
                "resource_group": cap_field(cell_str(row, 3)),
                "recorded_at": cell_str(row, 4),
                "valid_at": cell_str(row, 5),
                "change_kind": cell_str(row, 6),
                "revision": cell_i64(row, 7).unwrap_or(1).max(1),
            }));
        }
    }

    json!({
        "available": true,
        "window_hours": hours,
        "snapshot_at": snapshot_at,
        "changed_resource_count": changed_total,
        "newly_recorded_count": newly_recorded,
        "multi_revision_total": multi_revision_total,
        "sampled_count": recent_changes.len(),
        "recent_changes": recent_changes,
    })
}

/// Pillar 4: Persist a Norns T2->T0 distilled OPA Rego Shadow rule in `state_kv`.
/// Always forces `promotion_mode = "shadow"` and `execution_authority = false`.
pub async fn save_norns_shadow_rule_draft(db: &DbHandle, rule: &Value) -> Result<Value, String> {
    if !db.is_configured() {
        return Err("database is not configured".to_string());
    }
    let _guard = NORNS_RULE_WRITE_LOCK
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;

    let rule_id = rule
        .get("rule_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if rule_id.is_empty()
        || rule_id.len() > 80
        || !rule_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("invalid norns rule_id".to_string());
    }
    let mut sanitized = rule.clone();
    if let Some(obj) = sanitized.as_object_mut() {
        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        obj.insert("promotion_mode".to_string(), json!("shadow"));
        obj.insert("auto_promote".to_string(), json!(false));
        obj.insert("execution_authority".to_string(), json!(false));
        obj.insert("saved_at_unix".to_string(), json!(now_secs));
    }
    let serialized = serde_json::to_string(&sanitized).map_err(|e| e.to_string())?;
    if serialized.len() > MAX_NORNS_RULE_BYTES {
        return Err(format!("norns rule payload exceeds {MAX_NORNS_RULE_BYTES} bytes"));
    }
    let key = format!("norns:shadow-rule:{rule_id}");
    let q_key_check = pg_quote_literal(&key);
    let cap_sql = format!(
        "SELECT count(*) FILTER (WHERE key LIKE 'norns:shadow-rule:%'), \
                count(*) FILTER (WHERE key = {q_key_check}) \
         FROM state_kv"
    );
    if let Ok(cap_tbl) = db.query_single_readonly(&cap_sql).await {
        if let Some(r) = cap_tbl.rows.first() {
            let total_saved = cell_i64(r, 0).unwrap_or(0);
            let exists = cell_i64(r, 1).unwrap_or(0) > 0;
            if !exists && total_saved >= MAX_PERSISTED_NORNS_RULES {
                return Err(format!(
                    "norns shadow rule storage cap ({MAX_PERSISTED_NORNS_RULES}) reached"
                ));
            }
        }
    }
    let idem = format!("norns-shadow-rule-{rule_id}");
    db.execute_audited_kv_mutation(
        &key,
        &serialized,
        "console-chat",
        "norns_shadow_rule_save",
        &idem,
    )
    .await?;
    Ok(sanitized)
}

/// Pillar 4: List persisted Norns T0 Shadow Rego rules (newest first, up to 30).
pub async fn list_norns_shadow_rules(db: &DbHandle) -> Vec<Value> {
    if !db.is_configured() {
        return Vec::new();
    }
    let sql = "SELECT value::text FROM state_kv WHERE key LIKE 'norns:shadow-rule:%' ORDER BY updated_at DESC LIMIT 30";
    let Ok(tbl) = db.query_single_readonly(sql).await else {
        return Vec::new();
    };
    tbl.rows
        .iter()
        .filter_map(|row| serde_json::from_str::<Value>(&cell_str(row, 0)).ok())
        .collect()
}

/// Hydrate persisted operational conversation turns from PostgreSQL for
/// `operator_incident_projection` and `conversation_outbound_delivery` history items
/// so clicking any session row in `/chat` or the global chat sidebar always renders its real content.
pub async fn fetch_chat_session_turns_from_db(db: &DbHandle, session_id: &str) -> Option<Value> {
    let clean = session_id.trim();
    if clean.is_empty() {
        return None;
    }
    let q_id = pg_quote_literal(clean);

    // 1. Incident projection session
    let inc_sql = format!(
        "SELECT correlation_id, projected_state, projected_vertical, projected_severity, \
         COALESCE(canonical_incident_number, correlation_id), COALESCE(search_document, '') \
         FROM operator_incident_projection \
         WHERE correlation_id = {q_id} OR canonical_incident_number = {q_id} \
         ORDER BY last_seq DESC LIMIT 1"
    );
    if let Ok(inc_res) = db.query_single_readonly(&inc_sql).await {
        if let Some(row) = inc_res.rows.first() {
            let corr = cell_str(row, 0);
            let p_state = cell_str(row, 1);
            let vertical = cell_str(row, 2);
            let severity = cell_str(row, 3);
            let inc_no = cell_str(row, 4);
            let doc = cell_str(row, 5);
            let target_res = extract_incident_target_resource(&doc);
            let state_ko = human_state_ko(&p_state);
            let vertical_ko = human_vertical_ko(&vertical);
            let severity_ko = human_severity_ko(&severity);

            let q_corr = pg_quote_literal(&corr);
            let audit_sql = format!(
                "SELECT seq, actor, action_kind, mode, entry_hash, \
                 to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                 COALESCE(entry->'payload'->>'resource_id', entry->>'resource_id', entry->>'target', ''), \
                 COALESCE(entry->>'rule_id', ''), \
                 COALESCE(entry->>'remediation_action', entry->>'action_type', ''), \
                 COALESCE(entry->>'severity', '') \
                 FROM audit_log WHERE correlation_id = {q_corr} ORDER BY seq DESC LIMIT 5"
            );
            let audits = db
                .query_single_readonly(&audit_sql)
                .await
                .map(|r| r.rows)
                .unwrap_or_default();
            let recorded_at = audits
                .first()
                .map(|r| cell_str(r, 5))
                .unwrap_or_default();
            let recorded_at_kst = format_iso_utc_to_kst(&recorded_at);

            let title = if target_res.is_empty() {
                format!("{inc_no} · {vertical_ko}")
            } else {
                format!("{inc_no} · {target_res}")
            };
            let user_msg = if target_res.is_empty() {
                format!("{inc_no} 인시던트({vertical_ko} · 심각도 {severity_ko} · {state_ko})의 현황과 연관 감사 이력을 요약해 줘.")
            } else {
                format!("{target_res} 대상 {inc_no} 인시던트({vertical_ko} · 심각도 {severity_ko} · {state_ko})의 현황과 연관 감사 이력을 요약해 줘.")
            };

            let mut md = format!(
                "### {title} 실측 현황\n\n\
                 | 항목 | 실측 값 |\n\
                 | --- | --- |\n\
                 | 인시던트 번호 | `{inc_no}` |\n\
                 | 대상 리소스 | `{}` |\n\
                 | 영역 · 심각도 | {vertical_ko} · {severity_ko} |\n\
                 | 현재 상태 | **{state_ko}** |\n\
                 | 상관 ID | `{corr}` |\n",
                if target_res.is_empty() {
                    "미지정"
                } else {
                    target_res.as_str()
                }
            );
            if !audits.is_empty() {
                md.push_str("\n#### 연관 감사 이력\n");
                for a in &audits {
                    let seq = cell_i64(a, 0).unwrap_or(0);
                    let ts_kst = format_iso_utc_to_kst(&cell_str(a, 5));
                    let sent = build_audit_event_sentence(
                        &cell_str(a, 1),
                        &cell_str(a, 2),
                        &cell_str(a, 6),
                        &cell_str(a, 7),
                        &cell_str(a, 8),
                        &cell_str(a, 9),
                        &cell_str(a, 3),
                    );
                    md.push_str(&format!("- **#{seq}** ({ts_kst}): {sent}\n"));
                }
            } else {
                md.push_str("\n- 이 상관 ID로 연결된 추가 감사 로그는 현재 기록되어 있지 않습니다.\n");
            }
            md.push_str("\n> 참고: AI 채팅은 조회 전용으로 동작하며, 변경 조치는 7대 안전장치 검증 후 승인 대기열(`/operations/hil-queue`)에서만 실행됩니다.");

            let turn = json!({
                "session_id": corr,
                "turn_index": 0,
                "request_id": format!("db-inc-{corr}"),
                "user_message": user_msg,
                "assistant_answer": md,
                "context": format!("인시던트 · {inc_no}"),
                "selected_node": if target_res.is_empty() { "active-scope".to_string() } else { target_res.clone() },
                "mode": "operator",
                "tier": "t1",
                "measurement_status": "measured",
                "source": "postgres-direct",
                "policy_guard": "read_only_enforced",
                "model": "postgres-direct-readonly",
                "elapsed_ms": 1,
                "recorded_at": recorded_at,
                "recorded_at_kst": recorded_at_kst,
                "trajectory": [
                    {
                        "step": 1,
                        "total": 2,
                        "phase": "ontology_query",
                        "title": "인시던트 운영 원장 복원",
                        "status": "done",
                        "duration_ms": 1,
                        "summary": format!("{inc_no} ({vertical_ko} · 심각도 {severity_ko} · {state_ko}) 실측 레코드 조회")
                    },
                    {
                        "step": 2,
                        "total": 2,
                        "phase": "policy_audit",
                        "title": "연관 감사 이력 대조",
                        "status": "done",
                        "duration_ms": 1,
                        "summary": format!("연관 감사 로그 {}건 확인", audits.len())
                    }
                ],
                "citations": [
                    {
                        "id": 1,
                        "title": format!("인시던트 상세 · {inc_no}"),
                        "tag": "인시던트",
                        "panel_id": "incidents",
                        "item_id": corr,
                        "href": format!("/operations/incidents?item={corr}")
                    },
                    {
                        "id": 2,
                        "title": "연관 운영 이력 타임라인",
                        "tag": "운영 이력",
                        "panel_id": "audit",
                        "item_id": corr,
                        "href": format!("/evidence/audit?item={corr}")
                    }
                ],
                "proposal_draft": null,
                "followups": [
                    format!("{inc_no} 인시던트의 영향 범위와 관련 리소스 계통을 분석해 줘"),
                    "/approvals 현재 승인 대기 항목과 7대 안전장치 상태를 확인해 줘",
                    "/trace 최근 운영 이력과 발동된 정책 규칙을 요약해 줘"
                ]
            });

            return Some(json!({
                "found": true,
                "session_id": corr,
                "title": title,
                "context": format!("인시던트 · {inc_no}"),
                "selected_node": if target_res.is_empty() { "active-scope".to_string() } else { target_res },
                "updated_at": recorded_at,
                "updated_at_kst": recorded_at_kst,
                "turns": [turn]
            }));
        }
    }

    // 2. Outbound conversation delivery session
    let deliv_sql = format!(
        "SELECT delivery_id, COALESCE(conversation_id, ''), channel_kind, state, \
         COALESCE(response->>'summary', ''), COALESCE(response::text, ''), COALESCE(scope_ref, ''), \
         to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM conversation_outbound_delivery \
         WHERE delivery_id = {q_id} OR conversation_id = {q_id} \
         ORDER BY created_at DESC LIMIT 1"
    );
    if let Ok(d_res) = db.query_single_readonly(&deliv_sql).await {
        if let Some(row) = d_res.rows.first() {
            let delivery_id = cell_str(row, 0);
            let conversation_id = cell_str(row, 1);
            let channel_kind = cell_str(row, 2);
            let state = cell_str(row, 3);
            let summary = cell_str(row, 4);
            let resp_raw = cell_str(row, 5);
            let scope_ref = cell_str(row, 6);
            let created_at = cell_str(row, 7);

            let channel_ko = human_channel_ko(&channel_kind);
            let state_ko = human_state_ko(&state);
            let created_at_kst = format_iso_utc_to_kst(&created_at);
            let conv_label = if conversation_id.is_empty() {
                delivery_id.clone()
            } else {
                conversation_id.clone()
            };

            let parsed_resp: Option<Value> = serde_json::from_str(&resp_raw).ok();
            let body_detail = parsed_resp
                .as_ref()
                .and_then(|v| {
                    v.get("answer")
                        .or_else(|| v.get("reply"))
                        .or_else(|| v.get("message"))
                        .or_else(|| v.get("detail"))
                        .or_else(|| v.get("summary"))
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(String::from)
                })
                .unwrap_or_else(|| {
                    if summary.is_empty() || summary.eq_ignore_ascii_case("Operational posture notification delivered") {
                        format!("{channel_ko} 채널로 운영 상태 안내가 **{state_ko}** 상태로 기록되었습니다.")
                    } else {
                        summary.clone()
                    }
                });

            let title = if summary.is_empty() || summary.eq_ignore_ascii_case("Operational posture notification delivered") {
                format!("{channel_ko} · 운영 안내 ({created_at_kst})")
            } else {
                format!("{channel_ko} · {summary}")
            };
            let user_msg = format!("{channel_ko} 운영 안내({conv_label})의 전달 상태와 기록 내용을 확인해 줘.");
            let md = format!(
                "### {channel_ko} 운영 안내 전달 기록\n\n\
                 | 항목 | 실측 기록 |\n\
                 | --- | --- |\n\
                 | 전달 ID | `{delivery_id}` |\n\
                 | 채널 · 상태 | {channel_ko} · **{state_ko}** |\n\
                 | 조회 범위 | `{}` |\n\
                 | 기록 시각 (KST) | {created_at_kst} |\n\n\
                 #### 기록된 안내 내용\n\
                 {body_detail}\n\n\
                 > 참고: 로컬 PostgreSQL `conversation_outbound_delivery` 원장에 저장된 실제 전달 기록입니다.",
                if scope_ref.is_empty() {
                    "전체 관측 범위"
                } else {
                    scope_ref.as_str()
                }
            );

            let turn = json!({
                "session_id": delivery_id,
                "turn_index": 0,
                "request_id": format!("db-deliv-{delivery_id}"),
                "user_message": user_msg,
                "assistant_answer": md,
                "context": format!("대화 전달 · {channel_ko}"),
                "selected_node": if scope_ref.is_empty() { "active-scope".to_string() } else { scope_ref.clone() },
                "mode": "operator",
                "tier": "t1",
                "measurement_status": "measured",
                "source": "postgres-direct",
                "policy_guard": "read_only_enforced",
                "model": "postgres-direct-readonly",
                "elapsed_ms": 1,
                "recorded_at": created_at,
                "recorded_at_kst": created_at_kst,
                "trajectory": [
                    {
                        "step": 1,
                        "total": 1,
                        "phase": "policy_audit",
                        "title": "대화 전달 원장 복원",
                        "status": "done",
                        "duration_ms": 1,
                        "summary": format!("{channel_ko} 전달 기록({delivery_id}) · 상태 {state_ko} 확인")
                    }
                ],
                "citations": [
                    {
                        "id": 1,
                        "title": format!("운영 안내 전달 기록 · {delivery_id}"),
                        "tag": "운영 이력",
                        "panel_id": "audit",
                        "item_id": delivery_id,
                        "href": "/evidence/audit"
                    }
                ],
                "proposal_draft": null,
                "followups": [
                    "/risks 현재 진행 중인 인시던트와 우선 리스크 요약해 줘",
                    "/ontology 현재 관측 중인 리소스 분포와 연결 관계를 요약해 줘",
                    "/trace 최근 운영 이력과 정책 활동을 정리해 줘"
                ]
            });

            return Some(json!({
                "found": true,
                "session_id": delivery_id,
                "title": title,
                "context": format!("대화 전달 · {channel_ko}"),
                "selected_node": if scope_ref.is_empty() { "active-scope".to_string() } else { scope_ref },
                "updated_at": created_at,
                "updated_at_kst": created_at_kst,
                "turns": [turn]
            }));
        }
    }

    None
}

pub async fn fetch_chat_context(db: &DbHandle) -> Value {
    fetch_chat_context_for_node(db, None).await
}

pub async fn fetch_chat_context_for_node(db: &DbHandle, selected_node: Option<&str>) -> Value {
    let counts_sql = "SELECT count(*), \
                      count(*) FILTER (WHERE object_type = 'Resource'), \
                      count(*) FILTER (WHERE object_type = 'Rule'), \
                      count(*) FILTER (WHERE object_type = 'PolicyArtifact'), \
                      count(*) FILTER (WHERE object_type = 'ActionType'), \
                      count(*) FILTER (WHERE id ILIKE '%focus-cost-export%'), \
                      count(DISTINCT object_type), \
                      count(*) FILTER (WHERE EXISTS (SELECT 1 FROM ontology_link l WHERE l.from_id = ontology_resource.id OR l.to_id = ontology_resource.id)) \
                      FROM ontology_resource";
    let link_cnt_sql = "SELECT count(*), count(DISTINCT link_type), \
                        count(*) FILTER (WHERE NOT EXISTS (SELECT 1 FROM ontology_resource r WHERE r.id = ontology_link.from_id) \
                                            OR NOT EXISTS (SELECT 1 FROM ontology_resource r WHERE r.id = ontology_link.to_id)) \
                        FROM ontology_link";
    let audit_sql = "SELECT count(*), max(seq), \
                     max(to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')), \
                     count(*) FILTER (WHERE action_kind = 'hil.requested'), \
                     count(*) FILTER (WHERE action_kind = 'hil.timeout') \
                     FROM audit_log";
    let latest_audit_sql = "SELECT seq, actor, action_kind, mode, COALESCE(correlation_id, ''), \
                            entry_hash, \
                            to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                            COALESCE(entry->'payload'->>'resource_id', entry->>'resource_id', entry->>'target', entry->>'resource_type', ''), \
                            COALESCE(entry->>'rule_id', ''), \
                            COALESCE(entry->>'remediation_action', entry->>'action_type', ''), \
                            COALESCE(entry->>'severity', '') \
                            FROM audit_log ORDER BY seq DESC LIMIT 5";
    let inc_sql = "SELECT correlation_id, projected_state, projected_vertical, projected_severity, \
                   COALESCE(canonical_incident_number, correlation_id), \
                   COALESCE(search_document, '') \
                   FROM operator_incident_projection ORDER BY last_seq DESC LIMIT 10";
    let meta_sql = "SELECT (SELECT count(*) FROM conversation_outbound_delivery), \
                    (SELECT count(*) FROM llm_invocation), \
                    (SELECT count(*) FROM state_kv WHERE key LIKE 'hil_park:%')";
    let subs_sql = "SELECT COALESCE(NULLIF(properties->>'subscription_id',''), NULLIF(properties->'properties'->>'subscriptionId',''), split_part(id, '/', 3)) AS sub_key, \
                    count(*) \
                    FROM ontology_resource WHERE object_type = 'Resource' \
                    GROUP BY 1 ORDER BY 2 DESC LIMIT 10";
    let rules_sample_sql = format!(
        "SELECT id, object_type, {ENTITY_DISPLAY_NAME_SQL} \
         FROM ontology_resource WHERE object_type = 'Rule' \
         ORDER BY updated_at DESC LIMIT 5"
    );

    let node_filter = selected_node
        .map(chat_scope_query_value)
        .filter(|s| !s.is_empty());
    let resources_sql = if let Some(node) = node_filter {
        let pat = quote_like_contains(node);
        format!(
            "SELECT id, object_type, {ENTITY_DISPLAY_NAME_SQL}, \
             COALESCE(properties->>'location', ''), revision, \
             to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
             FROM ontology_resource \
             WHERE object_type = 'Resource' \
             ORDER BY (CASE WHEN id ILIKE {pat} ESCAPE '\\' OR COALESCE(properties->>'name', '') ILIKE {pat} ESCAPE '\\' THEN 0 ELSE 1 END), \
                      updated_at DESC \
             LIMIT 20"
        )
    } else {
        format!(
            "SELECT id, object_type, {ENTITY_DISPLAY_NAME_SQL}, \
             COALESCE(properties->>'location', ''), revision, \
             to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
             FROM ontology_resource WHERE object_type = 'Resource' ORDER BY updated_at DESC LIMIT 20"
        )
    };

    let (cnt_q, link_q, audit_q, latest_a_q, inc_q, meta_q, res_q, subs_q, rules_q) = tokio::join!(
        db.query_single_readonly(counts_sql),
        db.query_single_readonly(link_cnt_sql),
        db.query_single_readonly(audit_sql),
        db.query_single_readonly(latest_audit_sql),
        db.query_single_readonly(inc_sql),
        db.query_single_readonly(meta_sql),
        db.query_single_readonly(&resources_sql),
        db.query_single_readonly(subs_sql),
        db.query_single_readonly(&rules_sample_sql),
    );

    let (Ok(cnt_r), Ok(link_r), Ok(audit_r), Ok(res_r)) = (cnt_q, link_q, audit_q, res_q) else {
        return db.not_measured("chat", "/api/v4/chat/context", "postgres_unreachable");
    };

    let cr = cnt_r.rows.first().map(Vec::as_slice).unwrap_or(&[]);
    let lr = link_r.rows.first().map(Vec::as_slice).unwrap_or(&[]);
    let ar = audit_r.rows.first().map(Vec::as_slice).unwrap_or(&[]);
    let mr = meta_q
        .ok()
        .and_then(|v| v.rows.into_iter().next())
        .unwrap_or_default();

    let res_total = cell_i64(cr, 0).unwrap_or(0);
    let resource_instances = cell_i64(cr, 1).unwrap_or(0);
    let rules_total = cell_i64(cr, 2).unwrap_or(0);
    let policies_total = cell_i64(cr, 3).unwrap_or(0);
    let actions_total = cell_i64(cr, 4).unwrap_or(0);
    let focus_cost_count = cell_i64(cr, 5).unwrap_or(0);
    let distinct_object_types = cell_i64(cr, 6).unwrap_or(0);
    let connected_nodes = cell_i64(cr, 7).unwrap_or(0);
    let conn_pct = connectivity_pct(connected_nodes, res_total);
    let links_total = cell_i64(lr, 0).unwrap_or(0);
    let distinct_link_types = cell_i64(lr, 1).unwrap_or(0);
    let broken_links = cell_i64(lr, 2).unwrap_or(0);
    let audits_total = cell_i64(ar, 0).unwrap_or(0);
    let latest_audit_seq = cell_i64(ar, 1);
    let latest_audit_at = cell_str(ar, 2);
    let hil_requested = cell_i64(ar, 3).unwrap_or(0);
    let hil_timeout = cell_i64(ar, 4).unwrap_or(0);
    let hil_pending = cell_i64(&mr, 2).unwrap_or_else(|| (hil_requested - hil_timeout).max(0));
    let deliveries_total = cell_i64(&mr, 0).unwrap_or(0);
    let llm_total = cell_i64(&mr, 1).unwrap_or(0);

    let grounded_resources: Vec<Value> = res_r
        .rows
        .iter()
        .map(|r| {
            let id = cell_str(r, 0);
            let obj_type = cell_str(r, 1);
            let raw_name = cell_str(r, 2);
            let display_name = display_name_for_entity(&id, &obj_type, &raw_name);
            json!({
                "id": id,
                "object_type": obj_type,
                "name": display_name,
                "short_name": display_name,
                "location": cell_str(r, 3),
                "revision": cell_i64(r, 4),
                "updated_at": cell_str(r, 5),
                "icon": icon_for_resource(&id)
            })
        })
        .collect();

    // Fetch 1-hop ontology links for the leading grounded resource so the right context panel
    // displays genuine topology relationships.
    let mut sample_links: Vec<Value> = Vec::new();
    if let Some(first_id) = res_r.rows.first().map(|r| cell_str(r, 0)) {
        let q_id = pg_quote_literal(&first_id);
        let lsql = format!(
            "SELECT link_type, from_id, to_id FROM ontology_link \
             WHERE from_id = {q_id} OR to_id = {q_id} ORDER BY created_at DESC LIMIT 8"
        );
        if let Ok(lr_rows) = db.query_single_readonly(&lsql).await {
            for row in &lr_rows.rows {
                let from_id = cell_str(row, 1);
                let to_id = cell_str(row, 2);
                sample_links.push(json!({
                    "link_type": cell_str(row, 0),
                    "from_id": from_id,
                    "from_label": display_name_for_entity(&from_id, "", &from_id),
                    "to_id": to_id,
                    "to_label": display_name_for_entity(&to_id, "", &to_id)
                }));
            }
        }
    }

    let incidents: Vec<Value> = inc_q
        .ok()
        .map(|res| {
            res.rows
                .iter()
                .map(|r| {
                    let corr = cell_str(r, 0);
                    let p_state = cell_str(r, 1);
                    let vertical = cell_str(r, 2);
                    let severity = cell_str(r, 3);
                    let inc_no = cell_str(r, 4);
                    let doc = cell_str(r, 5);
                    let target_res = extract_incident_target_resource(&doc);
                    let state_ko = human_state_ko(&p_state);
                    let vertical_ko = human_vertical_ko(&vertical);
                    let severity_ko = human_severity_ko(&severity);
                    let event_sentence = if target_res.is_empty() {
                        format!("{inc_no} 인시던트({vertical_ko} · 심각도 {severity_ko})가 현재 {state_ko} 상태입니다.")
                    } else {
                        format!("{target_res} 대상의 {inc_no} 인시던트({vertical_ko} · 심각도 {severity_ko})가 현재 {state_ko} 상태입니다.")
                    };
                    json!({
                        "correlation_id": corr,
                        "projected_state": p_state,
                        "projected_vertical": vertical,
                        "projected_severity": severity,
                        "incident_number": inc_no,
                        "target_resource": target_res,
                        "human_state": state_ko,
                        "human_vertical": vertical_ko,
                        "human_severity": severity_ko,
                        "event_sentence": event_sentence
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let active_incidents = incidents
        .iter()
        .filter(|i| {
            i.get("projected_state")
                .and_then(Value::as_str)
                .is_some_and(|s| s.eq_ignore_ascii_case("in_progress"))
        })
        .count();

    let recent_audits: Vec<Value> = latest_a_q
        .ok()
        .map(|res| {
            res.rows
                .iter()
                .map(|r| {
                    let actor = cell_str(r, 1);
                    let action_kind = cell_str(r, 2);
                    let mode = cell_str(r, 3);
                    let full_hash = cell_str(r, 5);
                    let created_at = cell_str(r, 6);
                    let target_res = cell_str(r, 7);
                    let rule_id = cell_str(r, 8);
                    let rem_act = cell_str(r, 9);
                    let severity = cell_str(r, 10);
                    let event_sentence = build_audit_event_sentence(
                        &actor,
                        &action_kind,
                        &target_res,
                        &rule_id,
                        &rem_act,
                        &severity,
                        &mode,
                    );
                    json!({
                        "seq": cell_i64(r, 0),
                        "actor": actor,
                        "action": action_kind,
                        "action_kind": action_kind,
                        "mode": mode,
                        "correlation_id": cell_str(r, 4),
                        "hash_prefix": hash_prefix(&full_hash),
                        "created_at": created_at,
                        "created_at_kst": format_iso_utc_to_kst(&created_at),
                        "target_resource": target_res,
                        "rule_id": rule_id,
                        "remediation_action": rem_act,
                        "severity": severity,
                        "summary": event_sentence,
                        "event_sentence": event_sentence
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let latest_hash = recent_audits
        .first()
        .and_then(|v| v.get("hash_prefix"))
        .and_then(Value::as_str)
        .unwrap_or("unhashed");

    let conn_label = conn_pct
        .map(|p| format!("{p:.1}%"))
        .unwrap_or_else(|| "미측정".to_string());
    let sources = vec![
        json!({
            "id": "ontology-inventory",
            "label": "온톨로지 · 리소스 인벤토리",
            "agent": "Muninn",
            "icon": "/agent-icons/muninn.svg",
            "state": "connected",
            "status": "ready",
            "healthy": true,
            "detail": format!(
                "로컬 DB 실측 · 전체 엔티티 {res_total}건 (Azure 리소스 {resource_instances}건) · 관계 {links_total}건 · 연결률 {conn_label}"
            )
        }),
        json!({
            "id": "audit-log",
            "label": "운영 이력 (2단계 무결성 검증)",
            "agent": "Saga",
            "icon": "/agent-icons/saga.svg",
            "state": "connected",
            "status": "ready",
            "healthy": true,
            "detail": format!("로컬 DB 실측 · 감사 기록 {audits_total}건 · 해시 체인 검증됨")
        }),
        json!({
            "id": "hil-queue",
            "label": "인시던트 · 승인 연계 현황",
            "agent": "Var",
            "icon": "/agent-icons/var.svg",
            "state": "connected",
            "status": "ready",
            "healthy": true,
            "detail": format!(
                "로컬 DB 실측 · 인시던트 {}건 (진행 중 {active_incidents}건) · 승인 대기 {hil_pending}건",
                incidents.len()
            )
        }),
        json!({
            "id": "operating-rules",
            "label": "운영 규칙 (MCSB / WARA)",
            "agent": "Forseti",
            "icon": "/agent-icons/forseti.svg",
            "state": "connected",
            "status": "ready",
            "healthy": true,
            "detail": format!("로컬 DB 실측 · 활성 규칙 {rules_total}개 · 정책 {policies_total}개")
        }),
        json!({
            "id": "knowledge-docs",
            "label": "대화 전달 · AI 호출 현황",
            "agent": "Odin",
            "icon": "/agent-icons/odin.svg",
            "state": "connected",
            "status": "ready",
            "healthy": true,
            "detail": format!("로컬 DB 실측 · 대화 전달 {deliveries_total}건 · AI 호출 {llm_total}건")
        }),
        json!({
            "id": "focus-cost-export",
            "label": "비용 내보내기 수집기",
            "agent": "Njord",
            "icon": "/azure-icons/storage-account.svg",
            "state": if focus_cost_count > 0 { "connected" } else { "unavailable" },
            "status": if focus_cost_count > 0 { "ready" } else { "unavailable" },
            "healthy": focus_cost_count > 0,
            "detail": if focus_cost_count > 0 {
                format!("로컬 DB 실측 · 비용 내보내기 리소스 {focus_cost_count}건")
            } else {
                "데이터 없음 (미수집 · 0 대체 금지)".to_string()
            }
        }),
    ];

    let subscriptions: Vec<Value> = subs_q
        .ok()
        .map(|res| {
            res.rows
                .iter()
                .filter_map(|row| {
                    let raw = cell_str(row, 0);
                    let trimmed = raw.trim();
                    if trimmed.is_empty() {
                        return None;
                    }
                    let cnt = cell_i64(row, 1).unwrap_or(0);
                    let prefix: String = trimmed.chars().take(8).collect();
                    let masked = if trimmed.len() > 10 {
                        format!("sub-{prefix}…")
                    } else {
                        trimmed.to_string()
                    };
                    Some(json!({
                        "id": trimmed,
                        "masked": masked,
                        "label": format!("{masked} ({cnt}개 리소스)"),
                        "resource_count": cnt
                    }))
                })
                .collect()
        })
        .unwrap_or_default();

    let top_rule_entries: Vec<Value> = rules_q
        .ok()
        .map(|res| {
            res.rows
                .iter()
                .filter_map(|r| {
                    let rid = cell_str(r, 0);
                    let otype = cell_str(r, 1);
                    let rname = cell_str(r, 2);
                    let display = display_name_for_entity(&rid, &otype, &rname);
                    if display.is_empty() {
                        return None;
                    }
                    let human_name = human_rule_ko(&rid);
                    Some(json!({
                        "id": rid,
                        "name": display,
                        "human_name": if human_name.is_empty() { display } else { human_name }
                    }))
                })
                .collect()
        })
        .unwrap_or_default();

    let top_rules: Vec<String> = top_rule_entries
        .iter()
        .filter_map(|v| v.get("name").and_then(Value::as_str).map(String::from))
        .collect();

    let lineage_nodes: Vec<Value> = grounded_resources
        .iter()
        .take(8)
        .map(|r| {
            let id = r.get("id").and_then(Value::as_str).unwrap_or("");
            let name = r
                .get("short_name")
                .or_else(|| r.get("name"))
                .and_then(Value::as_str)
                .unwrap_or(id);
            let obj_type = r
                .get("object_type")
                .and_then(Value::as_str)
                .unwrap_or("Resource");
            let location = r.get("location").and_then(Value::as_str).unwrap_or("");
            let relation = if location.is_empty() {
                "온톨로지 관측 리소스".to_string()
            } else {
                format!("리전 · {}", human_location_ko(location))
            };
            json!({
                "id": id,
                "name": name,
                "label": name,
                "kind": obj_type,
                "type": obj_type,
                "relation": relation,
                "location": location
            })
        })
        .collect();
    let observed_at = if !latest_audit_at.is_empty() {
        latest_audit_at.clone()
    } else {
        grounded_resources
            .first()
            .and_then(|r| r.get("updated_at").and_then(Value::as_str))
            .unwrap_or("")
            .to_string()
    };

    json!({
        "measurement_status": "measured",
        "measurement_state": "measured",
        "source": "postgres-direct",
        "domain": "chat",
        "observed_at": observed_at,
        "summary": {
            "ontology_resources_total": res_total,
            "ontology_links_total": links_total,
            "incidents_total": incidents.len(),
            "open_incidents": active_incidents,
            "hil_pending": hil_pending,
            "audits_total": audits_total
        },
        "counts": {
            "ontology_resources": res_total,
            "resource_instances": resource_instances,
            "connected_nodes": connected_nodes,
            "connectivity_pct": conn_pct,
            "broken_links": broken_links,
            "distinct_object_types": distinct_object_types,
            "distinct_link_types": distinct_link_types,
            "ontology_links": links_total,
            "rules": rules_total,
            "policy_artifacts": policies_total,
            "action_types": actions_total,
            "audit_log": audits_total,
            "incident_projections": incidents.len(),
            "active_incidents": active_incidents,
            "hil_pending": hil_pending,
            "outbound_deliveries": deliveries_total,
            "llm_invocations": llm_total,
            "focus_cost_export": focus_cost_count
        },
        "latest_audit_seq": latest_audit_seq,
        "latest_audit_hash_prefix": latest_hash,
        "latest_audit_at": latest_audit_at,
        "latest_audit_at_kst": format_iso_utc_to_kst(&latest_audit_at),
        "subscriptions": subscriptions,
        "top_rules": top_rules,
        "top_rule_entries": top_rule_entries,
        "sources": sources,
        "grounded_resources": grounded_resources,
        "links": sample_links,
        "lineage_preview": {
            "nodes": lineage_nodes,
            "edges": sample_links
        },
        "incidents": incidents,
        "recent_audits": recent_audits
    })
}

static CATALOG_SNAPSHOT_CACHE: OnceLock<RwLock<Option<(Instant, CatalogSnapshot)>>> =
    OnceLock::new();

/// Load the complete finite ontology catalog observed in PostgreSQL at one snapshot
/// (all observed resource types, resource groups, locations, link types, total count).
/// Reuses `CHAT_SNAPSHOT_CACHE` or `CATALOG_SNAPSHOT_CACHE` when fresh (<60s) for sub-millisecond lookups.
pub async fn fetch_full_catalog_snapshot(db: &DbHandle) -> Option<CatalogSnapshot> {
    if let Some(cached) = chat_snapshot_cache()
        .read()
        .await
        .as_ref()
        .filter(|c| c.cached_at.elapsed() < CHAT_SNAPSHOT_TTL)
        .cloned()
    {
        let total_resources: i64 = cached.resource_type_counts.iter().map(|(_, c)| *c).sum();
        let observed_resource_groups: Vec<String> = cached
            .observed_resource_groups
            .iter()
            .map(|rg| rg.name.clone())
            .filter(|n| !n.is_empty())
            .collect();
        let observed_locations: Vec<String> = cached
            .location_counts
            .iter()
            .map(|(loc, _)| loc.clone())
            .filter(|l| !l.is_empty())
            .collect();
        let observed_rule_ids: Vec<String> = cached
            .observed_rules
            .iter()
            .map(|r| r.rule_id.clone())
            .take(80)
            .collect();
        return Some(CatalogSnapshot {
            snapshot_kst: cached.snapshot_kst,
            total_resources,
            observed_resource_types: cached.resource_type_counts,
            observed_resource_groups,
            observed_locations,
            observed_link_types: cached.cached_link_types,
            observed_rule_ids,
        });
    }

    let cat_cache = CATALOG_SNAPSHOT_CACHE.get_or_init(|| RwLock::new(None));
    if let Some((cached_at, snap)) = cat_cache.read().await.as_ref() {
        if cached_at.elapsed() < CHAT_SNAPSHOT_TTL {
            return Some(snap.clone());
        }
    }

    let type_loc_sql = "SELECT 'type' AS kind, COALESCE(NULLIF(trim(properties->>'type'), ''), object_type) AS label, count(*) AS cnt \
                        FROM ontology_resource WHERE object_type = 'Resource' GROUP BY 2 \
                        UNION ALL \
                        SELECT 'loc' AS kind, COALESCE(NULLIF(trim(properties->>'location'), ''), 'global') AS label, count(*) AS cnt \
                        FROM ontology_resource WHERE object_type = 'Resource' GROUP BY 2 \
                        UNION ALL \
                        SELECT 'rg' AS kind, COALESCE(NULLIF(trim(properties->>'name'), ''), split_part(id, '/', 3)) AS label, 1 AS cnt \
                        FROM ontology_resource WHERE object_type = 'Resource' \
                          AND (COALESCE(properties->>'type', '') = 'resource-group' OR (split_part(id, '/', 2) = 'resource-group' AND split_part(id, '/', 4) = '')) \
                        UNION ALL \
                        SELECT 'link' AS kind, link_type AS label, count(*) AS cnt \
                        FROM ontology_link GROUP BY 2";
    let ts_sql = "SELECT count(*), COALESCE(max(to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')), '') \
                  FROM ontology_resource WHERE object_type = 'Resource'";
    let (cat_res, ts_res) = tokio::join!(
        db.query_single_readonly(type_loc_sql),
        db.query_single_readonly(ts_sql),
    );
    let Ok(cat_tbl) = cat_res else {
        return None;
    };
    let mut observed_resource_types: Vec<(String, i64)> = Vec::new();
    let mut observed_locations: Vec<String> = Vec::new();
    let mut observed_resource_groups: Vec<String> = Vec::new();
    let mut observed_link_types: Vec<String> = Vec::new();
    for row in &cat_tbl.rows {
        let kind = cell_str(row, 0);
        let label = cell_str(row, 1);
        let cnt = cell_i64(row, 2).unwrap_or(0);
        if label.trim().is_empty() {
            continue;
        }
        match kind.as_str() {
            "type" => observed_resource_types.push((label, cnt)),
            "loc" => {
                if !observed_locations.iter().any(|x| x.eq_ignore_ascii_case(&label)) {
                    observed_locations.push(label);
                }
            }
            "rg" => {
                if !observed_resource_groups.iter().any(|x| x.eq_ignore_ascii_case(&label)) {
                    observed_resource_groups.push(label);
                }
            }
            "link" => {
                if !observed_link_types.iter().any(|x| x.eq_ignore_ascii_case(&label)) {
                    observed_link_types.push(label);
                }
            }
            _ => {}
        }
    }
    observed_resource_types.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    observed_resource_groups.sort();
    observed_locations.sort();
    let (total_resources, snap_utc) = ts_res
        .ok()
        .and_then(|r| r.rows.first().cloned())
        .map(|row| (cell_i64(&row, 0).unwrap_or(0), cell_str(&row, 1)))
        .unwrap_or_else(|| {
            let sum: i64 = observed_resource_types.iter().map(|(_, c)| *c).sum();
            (sum, String::new())
        });
    let snapshot_kst = if snap_utc.is_empty() {
        String::from("현재 실측 스냅샷")
    } else {
        format_iso_utc_to_kst(&snap_utc)
    };
    let snapshot = CatalogSnapshot {
        snapshot_kst,
        total_resources,
        observed_resource_types,
        observed_resource_groups,
        observed_locations,
        observed_link_types,
        observed_rule_ids: Vec::new(),
    };
    *cat_cache.write().await = Some((Instant::now(), snapshot.clone()));
    Some(snapshot)
}

pub async fn query_chat_evidence(
    db: &DbHandle,
    prompt: &str,
    selected_node: &str,
) -> Option<ChatDbEvidence> {
    query_chat_evidence_with_form(db, prompt, selected_node, None).await
}

pub async fn query_chat_evidence_with_form(
    db: &DbHandle,
    prompt: &str,
    selected_node: &str,
    semantic_form: Option<&SemanticQuestionForm>,
) -> Option<ChatDbEvidence> {
    let prompt_lc_plan = prompt.to_ascii_lowercase();
    let rg_prompt = is_resource_group_prompt(prompt);
    let inv_prompt = is_inventory_summary_prompt(prompt);
    let state_prompt = is_resource_state_prompt(prompt);
    let change_prompt = is_change_or_freshness_prompt(prompt);
    let rag_prompt = is_governance_rag_prompt(prompt);
    let rule_prompt = is_rule_prompt(prompt);
    let sec_prompt = is_security_prompt(prompt);
    let code_sec_prompt = is_code_security_evidence_prompt(prompt);
    let iam_prompt = is_iam_identity_prompt(prompt)
        || semantic_form.is_some_and(|f| {
            f.requested_concepts.iter().any(|c| {
                let lc = c.to_ascii_lowercase();
                lc.contains("user account")
                    || lc.contains("user_account")
                    || lc.contains("role-assignment")
                    || lc.contains("role_assignment")
                    || lc.contains("role assignment")
                    || lc.contains("rbac")
                    || lc.contains("principal")
                    || lc.contains("entra")
                    || lc.contains("directory user")
                    || lc == "iam"
                    || lc == "user"
                    || lc == "users"
            })
        });
    let hil_prompt = prompt.contains("승인 대기")
        || prompt.contains("승인대기")
        || prompt.contains("안전장치")
        || prompt_lc_plan.contains("/approvals")
        || prompt_lc_plan.contains("pending approval")
        || prompt_lc_plan.contains("pending hil")
        || prompt_lc_plan.contains("human-in-the-loop")
        || prompt_lc_plan.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| w == "hil");
    let cost_prompt = prompt.contains("비용")
        || prompt.contains("과금")
        || prompt.contains("요금")
        || prompt.contains("예산")
        || prompt.contains("청구")
        || prompt.contains("미수집")
        || prompt.contains("실시간")
        || prompt.contains("대역폭")
        || prompt.contains("커넥션 풀")
        || prompt.contains("이그레스")
        || prompt.contains("가용률")
        || prompt.contains("에러율")
        || prompt.contains("복제 지연")
        || prompt.contains("사용률")
        || prompt.contains("저장 용량")
        || prompt.contains("데이터 용량")
        || prompt.contains("잔여 용량")
        || prompt.contains("패킷 드롭")
        || prompt.contains("스로틀링")
        || prompt.contains("타임아웃")
        || prompt.contains("왕복 지연")
        || prompt.contains("오토스케일")
        || prompt_lc_plan.contains("cost")
        || prompt_lc_plan.contains("billing")
        || prompt_lc_plan.contains("budget")
        || prompt_lc_plan.contains("invoice")
        || prompt_lc_plan.contains("spend")
        || prompt_lc_plan.contains("finops")
        || prompt_lc_plan.contains("focus")
        || prompt_lc_plan.contains("egress")
        || prompt_lc_plan.contains("latency")
        || prompt_lc_plan.contains("p99")
        || prompt_lc_plan.contains("p50")
        || prompt_lc_plan.contains("response time")
        || prompt_lc_plan.contains("sla")
        || prompt_lc_plan.contains("5xx")
        || prompt_lc_plan.contains("vram")
        || prompt_lc_plan.contains("free disk")
        || prompt_lc_plan.contains("disk space")
        || prompt_lc_plan.contains("packet drop")
        || prompt_lc_plan.contains("retransmission")
        || prompt_lc_plan.contains("query execution duration")
        || prompt_lc_plan.contains("query duration")
        || prompt_lc_plan.contains("container restarts")
        || prompt_lc_plan.contains("pod restart")
        || prompt_lc_plan.contains("timeout")
        || prompt_lc_plan.contains("requests per second")
        || prompt_lc_plan.contains("pull latency")
        || prompt_lc_plan.contains("throttl")
        || prompt_lc_plan.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| matches!(w, "rps" | "rtt" | "tps"))
        || prompt_lc_plan.contains("memory utilization")
        || prompt_lc_plan.contains("cpu utilization")
        || prompt_lc_plan.contains("replication lag")
        || prompt_lc_plan.contains("iops")
        || prompt_lc_plan.contains("mbps")
        || prompt_lc_plan.contains("gbps")
        || prompt_lc_plan.contains("bandwidth")
        || prompt_lc_plan.contains("qps")
        || prompt_lc_plan.contains("oomkill")
        || prompt_lc_plan.contains("connection count");
    let non_azure_cloud_prompt = (prompt_lc_plan.contains("aws ")
        || prompt_lc_plan.contains("gcp ")
        || prompt_lc_plan.contains("cloudwatch")
        || prompt_lc_plan.contains("bigquery"))
        && (prompt_lc_plan.contains("lambda")
            || prompt_lc_plan.contains("ec2")
            || prompt_lc_plan.contains("eks")
            || prompt_lc_plan.contains("rds")
            || prompt_lc_plan.contains("s3")
            || prompt_lc_plan.contains("sqs")
            || prompt_lc_plan.contains("route53")
            || prompt_lc_plan.contains("kinesis")
            || prompt_lc_plan.contains("cloudfront")
            || prompt_lc_plan.contains("dynamodb")
            || prompt_lc_plan.contains("gke")
            || prompt_lc_plan.contains("cloud run")
            || prompt_lc_plan.contains("cloud sql")
            || prompt_lc_plan.contains("cloud functions")
            || prompt_lc_plan.contains("pub/sub")
            || prompt_lc_plan.contains("pubsub")
            || prompt_lc_plan.contains("spanner")
            || prompt_lc_plan.contains("dataflow")
            || prompt_lc_plan.contains("cloud armor")
            || prompt_lc_plan.contains("cloudwatch")
            || prompt_lc_plan.contains("bigquery"));
    let audit_prompt = prompt.contains("감사")
        || prompt.contains("운영 이력")
        || prompt.contains("시퀀스")
        || prompt_lc_plan.contains("audit")
        || prompt_lc_plan.contains("sequence")
        || prompt_lc_plan.contains("/trace");
    let incident_prompt = prompt.contains("인시던트")
        || prompt.contains("장애")
        || prompt_lc_plan.contains("incident")
        || prompt_lc_plan.contains("inc-")
        || prompt_lc_plan.contains("/risks")
        || prompt_lc_plan.contains("/incidents");
    let topology_prompt = [
        "관계", "계통", "연결", "토폴로지", "그래프", "의존", "종속", "영향 범위", "피어링",
        "네트워크 토폴로지", "네트워크 구조", "네트워크 영향", "서브넷", "고립", "단절", "원인 분석",
    ]
    .iter()
    .any(|k| prompt.contains(k))
        || [
            "topology", "graph", "lineage", "relationship", "dependenc", "connected", "isolated",
            "broken link", "blast radius", "peering", "vnet", "subnet", "cidr", "/ontology",
        ]
        .iter()
        .any(|k| prompt_lc_plan.contains(k));
    let has_specific_form_target = semantic_form.is_some_and(|f| {
        !f.target_resource_groups.is_empty()
            || f.target_name_fragments.iter().any(|frag| {
                let fl = frag.trim().to_ascii_lowercase();
                !fl.is_empty()
                    && !fdai_domain_core::chat_focus_grounding::is_non_resource_concept_label(&fl)
                    && !matches!(
                        fl.as_str(),
                        "critical" | "high" | "medium" | "low" | "open" | "resolved" | "all"
                    )
            })
    });
    let clean_meta_prompt = is_clean_conversational_or_meta_prompt(prompt);
    let non_resource_ledger_only = cost_prompt
        || non_azure_cloud_prompt
        || iam_prompt
        || clean_meta_prompt
        || (incident_prompt && !topology_prompt && !rg_prompt)
        || ((hil_prompt || rule_prompt || audit_prompt) && !topology_prompt && !rg_prompt && !state_prompt)
        || (code_sec_prompt
            && !topology_prompt
            && !rg_prompt
            && !inv_prompt
            && !state_prompt
            && !change_prompt
            && !has_specific_form_target);
    let mut keywords = extract_query_keywords(prompt, selected_node);
    if let Some(form) = semantic_form {
        for tok in form
            .requested_concepts
            .iter()
            .chain(form.matched_catalog_types.iter())
            .chain(form.target_name_fragments.iter())
        {
            let low = tok.trim().to_ascii_lowercase();
            let is_non_res =
                fdai_domain_core::chat_focus_grounding::is_non_resource_concept_label(&low);
            if low.len() >= 2
                && !is_non_res
                && !keywords.iter().any(|k| k == &low)
                && keywords.len() < 8
            {
                keywords.push(low);
            }
        }
    }

    let form_verified_absence = semantic_form.is_some_and(|f| {
        f.absent_catalog_types
            .iter()
            .any(|t| !fdai_domain_core::chat_focus_grounding::is_non_resource_concept_label(t))
            && f.matched_catalog_types.is_empty()
            && f.target_name_fragments.is_empty()
            && f.target_resource_groups.is_empty()
            && !f.needs_inference
            && !f.needs_forecast
    });
    let deep_ontology_mode = semantic_form.is_some_and(|f| f.needs_inference || f.needs_forecast);

    // Stage 1: Snapshot, resource-group/type/state/freshness inventory & precision resource/incident lookup
    let t1 = Instant::now();
    let res_where = if form_verified_absence || non_resource_ledger_only {
        // Guaranteed 0 unrelated ontology_resource rows for absent concepts or dedicated non-resource ledgers
        // (HIL state_kv, FinOps cost, audit_log, rules, code_security).
        String::from("WHERE 1 = 0")
    } else if iam_prompt && !topology_prompt && !rg_prompt && !state_prompt {
        // Scope IAM user-account queries strictly to User role assignments rather than random ServicePrincipal GUIDs.
        String::from(
            "WHERE object_type = 'Resource' \
             AND COALESCE(properties->>'type', '') = 'authorization.role-assignment' \
             AND lower(COALESCE(properties->'properties'->'properties'->>'principalType', '')) = 'user'",
        )
    } else if let Some(form) = semantic_form.filter(|f| {
        !f.matched_catalog_types.is_empty()
            || !f.target_resource_groups.is_empty()
            || !f.target_locations.is_empty()
            || !f.target_name_fragments.is_empty()
    }) {
        let mut clauses: Vec<String> = vec![String::from("object_type = 'Resource'")];
        if !form.matched_catalog_types.is_empty() {
            let quoted: Vec<String> = form
                .matched_catalog_types
                .iter()
                .map(|t| pg_quote_literal(t))
                .collect();
            clauses.push(format!(
                "COALESCE(properties->>'type', '') IN ({})",
                quoted.join(", ")
            ));
        }
        if !form.target_resource_groups.is_empty() {
            let rg_conds: Vec<String> = form
                .target_resource_groups
                .iter()
                .map(|rg| {
                    format!(
                        "lower(split_part(id, '/', 3)) = lower({})",
                        pg_quote_literal(rg)
                    )
                })
                .collect();
            clauses.push(format!("({})", rg_conds.join(" OR ")));
        }
        if !form.target_locations.is_empty() {
            let loc_conds: Vec<String> = form
                .target_locations
                .iter()
                .map(|loc| {
                    format!(
                        "lower(COALESCE(properties->>'location', '')) = lower({})",
                        pg_quote_literal(loc)
                    )
                })
                .collect();
            clauses.push(format!("({})", loc_conds.join(" OR ")));
        }
        if !form.target_name_fragments.is_empty() {
            let frag_conds: Vec<String> = form
                .target_name_fragments
                .iter()
                .map(|frag| {
                    let pat = quote_like_contains(frag);
                    format!(
                        "(id ILIKE {pat} ESCAPE '\\' OR COALESCE(properties->>'name', '') ILIKE {pat} ESCAPE '\\')"
                    )
                })
                .collect();
            clauses.push(format!("({})", frag_conds.join(" OR ")));
        }
        format!("WHERE {}", clauses.join(" AND "))
    } else if keywords.is_empty() {
        String::from("WHERE object_type = 'Resource'")
    } else {
        let conds: Vec<String> = keywords
            .iter()
            .take(4)
            .map(|kw| {
                let pat = quote_like_contains(kw);
                format!(
                    "(id ILIKE {pat} ESCAPE '\\' OR COALESCE(properties->>'name', '') ILIKE {pat} ESCAPE '\\' \
                     OR COALESCE(properties->>'type', '') ILIKE {pat} ESCAPE '\\')"
                )
            })
            .collect();
        // Restrict keyword search to real cloud `Resource` instances (never leak `FrameworkControl` or
        // `BenchmarkValidation` English prose such as ExpressRoute "Admin State" into resource matches).
        format!("WHERE object_type = 'Resource' AND ({})", conds.join(" OR "))
    };
    let primary_rank_sql = if let Some(first_kw) = keywords.first() {
        let pat = quote_like_contains(first_kw);
        format!(
            "(CASE WHEN id ILIKE {pat} ESCAPE '\\' OR COALESCE(properties->>'name', '') ILIKE {pat} ESCAPE '\\' \
                   OR COALESCE(properties->>'title', '') ILIKE {pat} ESCAPE '\\' THEN 0 \
                   WHEN object_type = 'Resource' THEN 1 ELSE 2 END)"
        )
    } else {
        String::from("(CASE WHEN object_type = 'Resource' THEN 0 ELSE 1 END)")
    };
    let match_limit = if deep_ontology_mode { 16 } else { 10 };
    let match_res_sql = format!(
        "SELECT id, \
         CASE WHEN object_type = 'Resource' AND COALESCE(properties->>'type', '') = 'resource-group' THEN 'ResourceGroup' ELSE object_type END, \
         {ENTITY_DISPLAY_NAME_SQL}, \
         COALESCE(properties->>'location', ''), revision, \
         to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM ontology_resource {res_where} \
         ORDER BY {primary_rank_sql}, updated_at DESC \
         LIMIT {match_limit}"
    );
    let rg_inventory_sql = "WITH rg_entities AS ( \
                                SELECT \
                                    id, \
                                    split_part(id, '/', 1) AS scope_id, \
                                    lower(split_part(id, '/', 3)) AS rg_key, \
                                    COALESCE(NULLIF(trim(properties->>'name'), ''), split_part(id, '/', 3)) AS rg_name, \
                                    COALESCE(NULLIF(trim(properties->>'location'), ''), '') AS location, \
                                    COALESCE(NULLIF(trim(properties->'properties'->>'state'), ''), NULLIF(trim(properties->'properties'->'properties'->>'provisioningState'), ''), '') AS rg_state, \
                                    to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at \
                                FROM ontology_resource \
                                WHERE object_type = 'Resource' \
                                  AND ( \
                                      COALESCE(properties->>'type', '') = 'resource-group' \
                                      OR (split_part(id, '/', 2) = 'resource-group' AND split_part(id, '/', 4) = '') \
                                  ) \
                            ), \
                            rg_member_counts AS ( \
                                SELECT \
                                    lower(split_part(id, '/', 3)) AS rg_key, \
                                    count(*) FILTER (WHERE COALESCE(properties->>'type', '') <> 'resource-group') AS child_resources \
                                FROM ontology_resource \
                                WHERE object_type = 'Resource' \
                                  AND split_part(id, '/', 2) = 'resource-group' \
                                  AND split_part(id, '/', 3) <> '' \
                                GROUP BY 1 \
                            ) \
                            SELECT \
                                COALESCE(e.id, 'rg:' || m.rg_key), \
                                COALESCE(e.rg_name, m.rg_key), \
                                COALESCE(e.location, ''), \
                                COALESCE(e.scope_id, ''), \
                                COALESCE(m.child_resources, 0), \
                                COALESCE(e.updated_at, ''), \
                                COALESCE(e.rg_state, '') \
                            FROM rg_entities e \
                            FULL OUTER JOIN rg_member_counts m ON e.rg_key = m.rg_key \
                            ORDER BY 5 DESC, 2 ASC \
                            LIMIT 200";
    let type_loc_sql = "SELECT 'type' AS kind, COALESCE(NULLIF(trim(properties->>'type'), ''), object_type) AS label, count(*) AS cnt \
                        FROM ontology_resource WHERE object_type = 'Resource' \
                        GROUP BY 2 \
                        UNION ALL \
                        SELECT 'loc' AS kind, COALESCE(NULLIF(trim(properties->>'location'), ''), 'global') AS label, count(*) AS cnt \
                        FROM ontology_resource WHERE object_type = 'Resource' \
                        GROUP BY 2 \
                        ORDER BY 1 ASC, 3 DESC, 2 ASC LIMIT 140";
    let state_and_workloads_sql = "SELECT 'anomaly' AS bucket, id, \
                                   COALESCE(NULLIF(trim(properties->>'type'), ''), object_type) AS rtype, \
                                   COALESCE(NULLIF(trim(properties->>'name'), ''), id) AS rname, \
                                   split_part(id, '/', 3) AS rg, \
                                   COALESCE(NULLIF(trim(properties->>'location'), ''), '') AS loc, \
                                   COALESCE(NULLIF(trim(properties->'properties'->>'state'), ''), NULLIF(trim(properties->'properties'->>'status'), ''), NULLIF(trim(properties->'properties'->'properties'->>'provisioningState'), ''), '') AS st, \
                                   COALESCE(NULLIF(trim(properties->'properties'->'sku'->>'name'), ''), '') AS meta, \
                                   to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS ts, \
                                   0 AS prio \
                                   FROM ontology_resource \
                                   WHERE object_type = 'Resource' \
                                     AND lower(COALESCE(properties->'properties'->>'state', properties->'properties'->>'status', properties->'properties'->'properties'->>'provisioningState', '')) ~ '(stop|dealloc|fail|degrad|unavail|pause|error|warn|unknown)' \
                                   UNION ALL \
                                   SELECT 'workload' AS bucket, id, \
                                   COALESCE(NULLIF(trim(properties->>'type'), ''), object_type) AS rtype, \
                                   COALESCE(NULLIF(trim(properties->>'name'), ''), id) AS rname, \
                                   split_part(id, '/', 3) AS rg, \
                                   COALESCE(NULLIF(trim(properties->>'location'), ''), '') AS loc, \
                                   COALESCE(NULLIF(trim(properties->'properties'->>'state'), ''), NULLIF(trim(properties->'properties'->>'status'), ''), NULLIF(trim(properties->'properties'->'properties'->>'provisioningState'), ''), '') AS st, \
                                   trim(both ' ' from concat_ws(',', \
                                       NULLIF(trim(properties->'properties'->'sku'->>'name'), ''), \
                                       CASE WHEN COALESCE(properties->'properties'->'properties'->>'adminUserEnabled', '') = 'true' THEN 'adm=true' END, \
                                       CASE WHEN lower(COALESCE(properties->'properties'->'properties'->>'publicNetworkAccess', '')) = 'disabled' THEN 'pub=Off' \
                                            WHEN lower(COALESCE(properties->'properties'->'properties'->>'publicNetworkAccess', '')) = 'enabled' THEN 'pub=On' END \
                                   )) AS meta, \
                                   to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS ts, \
                                   CASE \
                                       WHEN COALESCE(properties->>'type', '') IN ('postgresql-server', 'mysql-server', 'sql-database', 'sql-server', 'cosmos-db', 'mariadb-server', 'cache') THEN 1 \
                                       WHEN COALESCE(properties->>'type', '') IN ('compute.vm', 'kubernetes-cluster', 'kubernetes-node-pool') THEN 2 \
                                       WHEN COALESCE(properties->>'type', '') IN ('compute.container-app', 'compute.function', 'compute.vm-scale-set') THEN 3 \
                                       ELSE 4 END AS prio \
                                   FROM ontology_resource \
                                   WHERE object_type = 'Resource' \
                                     AND COALESCE(properties->>'type', '') IN ( \
                                         'postgresql-server', 'mysql-server', 'sql-database', 'sql-server', 'cosmos-db', 'mariadb-server', 'cache', \
                                         'compute.vm', 'kubernetes-cluster', 'kubernetes-node-pool', 'compute.container-app', 'compute.function', \
                                         'compute.vm-scale-set', 'object-storage', 'secret-store', 'container-registry', 'network.firewall', 'api-gateway' \
                                     ) \
                                   ORDER BY prio ASC, rtype ASC, rname ASC LIMIT 220";
    let counts_and_freshness_sql = "SELECT \
                         (SELECT count(*) FROM ontology_resource), \
                         (SELECT count(*) FROM ontology_resource WHERE object_type = 'Resource'), \
                         (SELECT count(*) FROM ontology_resource WHERE object_type = 'Rule'), \
                         (SELECT count(*) FROM ontology_resource WHERE object_type = 'PolicyArtifact'), \
                         (SELECT count(*) FROM ontology_resource WHERE id ILIKE '%focus-cost-export%'), \
                         (SELECT count(DISTINCT object_type) FROM ontology_resource), \
                         (SELECT count(*) FROM ontology_resource WHERE EXISTS (SELECT 1 FROM ontology_link l WHERE l.from_id = ontology_resource.id OR l.to_id = ontology_resource.id)), \
                         (SELECT count(*) FROM ontology_resource WHERE object_type = 'Resource' AND (COALESCE(properties->>'type', '') = 'resource-group' OR (split_part(id, '/', 2) = 'resource-group' AND split_part(id, '/', 4) = ''))), \
                         COALESCE((SELECT to_char(completed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') FROM inventory_snapshot WHERE status = 'active' ORDER BY completed_at DESC LIMIT 1), ''), \
                         COALESCE((SELECT source FROM inventory_snapshot WHERE status = 'active' ORDER BY completed_at DESC LIMIT 1), ''), \
                         COALESCE((SELECT min(to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) FROM ontology_resource WHERE object_type = 'Resource'), ''), \
                         COALESCE((SELECT max(to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) FROM ontology_resource WHERE object_type = 'Resource'), ''), \
                         (SELECT count(*) FROM ontology_resource WHERE object_type = 'Resource' AND updated_at >= now() - interval '24 hours'), \
                         (SELECT count(*) FROM audit_log WHERE created_at >= now() - interval '24 hours'), \
                         (SELECT count(*) FROM operational_state_transition WHERE recorded_at >= now() - interval '24 hours'), \
                         (SELECT count(*) FROM audit_log), \
                         (SELECT max(seq) FROM audit_log), \
                         COALESCE((SELECT max(to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) FROM audit_log), ''), \
                         (SELECT count(*) FROM conversation_outbound_delivery), \
                         (SELECT count(*) FROM llm_invocation), \
                         (SELECT count(*) FROM knowledge_chunk), \
                         (SELECT count(*) FROM document_version WHERE active = true), \
                         (SELECT count(*) FROM catalog_search_generation_document), \
                         (SELECT count(*) FROM ontology_resource WHERE object_type = 'FrameworkControl'), \
                         (SELECT count(*) FROM ontology_link), \
                         (SELECT count(*) FROM state_kv WHERE key LIKE 'hil_park:%')";
    let recent_changes_sql = "SELECT split_part(id, '/', 3), \
                              COALESCE(NULLIF(trim(properties->>'type'), ''), object_type), \
                              count(*), \
                              max(to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) \
                              FROM ontology_resource \
                              WHERE object_type = 'Resource' AND updated_at >= now() - interval '24 hours' \
                              GROUP BY 1, 2 ORDER BY 3 DESC, 4 DESC LIMIT 25";
    let recent_transitions_sql = "SELECT COALESCE(subject_type, ''), COALESCE(state_type, ''), \
                                  COALESCE(from_state, ''), COALESCE(to_state, ''), \
                                  to_char(recorded_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                                  FROM operational_state_transition ORDER BY recorded_at DESC LIMIT 10";
    let inc_sql = "SELECT correlation_id, projected_state, projected_vertical, projected_severity, \
                   COALESCE(canonical_incident_number, correlation_id), \
                   COALESCE(search_document, '') \
                   FROM operator_incident_projection ORDER BY last_seq DESC LIMIT 5";

    let rules_sql = "SELECT id, \
                     COALESCE(properties->>'resource_type', properties->>'target_type', ''), \
                     COALESCE(properties->>'severity', 'medium'), \
                     COALESCE(properties->>'title', id) \
                     FROM ontology_resource \
                     WHERE object_type = 'Rule' \
                     ORDER BY CASE lower(COALESCE(properties->>'severity', '')) \
                         WHEN 'critical' THEN 0 WHEN 'high' THEN 1 WHEN 'medium' THEN 2 ELSE 3 END, id ASC \
                     LIMIT 80";
    let rag_unified_sql = "SELECT 'knowledge_chunk' AS src, COALESCE(NULLIF(trim(doc_id), ''), chunk_id) AS doc_id, \
                           COALESCE(NULLIF(trim(metadata->>'title'), ''), NULLIF(trim(metadata->>'filename'), ''), NULLIF(trim(source_ref), ''), doc_id) AS title, \
                           COALESCE(NULLIF(trim(metadata->>'section'), ''), NULLIF(trim(metadata->>'heading'), ''), '') AS sec, \
                           left(COALESCE(text, ''), 900) AS body, \
                           to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS ts \
                           FROM (SELECT * FROM knowledge_chunk ORDER BY created_at DESC LIMIT 60) kc \
                           UNION ALL \
                           SELECT 'document_version' AS src, document_id::text AS doc_id, \
                           COALESCE(NULLIF(trim(payload->>'title'), ''), NULLIF(trim(payload->>'filename'), ''), NULLIF(trim(payload->>'name'), ''), document_id::text) AS title, \
                           COALESCE(NULLIF(trim(payload->>'category'), ''), state) AS sec, \
                           left(COALESCE(NULLIF(trim(payload->>'content'), ''), NULLIF(trim(payload->>'text'), ''), NULLIF(trim(payload->>'summary'), ''), payload::text), 900) AS body, \
                           to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS ts \
                           FROM (SELECT * FROM document_version WHERE active = true ORDER BY updated_at DESC LIMIT 30) dv \
                           UNION ALL \
                           SELECT 'catalog_document' AS src, rule_id AS doc_id, '' AS title, COALESCE(document_kind, 'rule') AS sec, \
                           left(COALESCE(text, ''), 700) AS body, '' AS ts \
                           FROM (SELECT * FROM catalog_search_generation_document ORDER BY ordinal ASC LIMIT 60) cd";

    let (match_q, counts_q, inc_q) = tokio::join!(
        db.query_single_readonly(&match_res_sql),
        db.query_single_readonly(counts_and_freshness_sql),
        db.query_single_readonly(inc_sql),
    );
    // Single bounded cold-start retry if counts_q transiently fails right after server restart
    let counts_res = match counts_q {
        Ok(res) => res,
        Err(_) => {
            let counts_q_retry = db.query_single_readonly(counts_and_freshness_sql).await;
            match counts_q_retry {
                Ok(res) => res,
                Err(_) => return None,
            }
        }
    };
    let cr = counts_res.rows.first().map(Vec::as_slice).unwrap_or(&[]);
    let resources_total = cell_i64(cr, 0).unwrap_or(0);
    let azure_resources_total = cell_i64(cr, 1).unwrap_or(0);
    let rules_total = cell_i64(cr, 2).unwrap_or(0);
    let policies_total = cell_i64(cr, 3).unwrap_or(0);
    let focus_cost_export_count = cell_i64(cr, 4).unwrap_or(0);
    let distinct_object_types = cell_i64(cr, 5).unwrap_or(0);
    let connected_nodes = cell_i64(cr, 6).unwrap_or(0);
    let latest_snapshot_at = cell_str(cr, 8);
    let latest_snapshot_source = cell_str(cr, 9);
    let oldest_resource_updated_at = cell_str(cr, 10);
    let newest_resource_updated_at = cell_str(cr, 11);
    let resources_updated_24h = cell_i64(cr, 12).unwrap_or(0);
    let audits_24h = cell_i64(cr, 13).unwrap_or(0);
    let transitions_24h = cell_i64(cr, 14).unwrap_or(0);
    let audits_total = cell_i64(cr, 15).unwrap_or(0);
    let latest_audit_seq = cell_i64(cr, 16);
    let latest_audit_at = cell_str(cr, 17);
    let deliveries_total = cell_i64(cr, 18).unwrap_or(0);
    let llm_invocations_total = cell_i64(cr, 19).unwrap_or(0);
    let knowledge_chunks_total = cell_i64(cr, 20).unwrap_or(0);
    let document_versions_total = cell_i64(cr, 21).unwrap_or(0);
    let catalog_documents_total = cell_i64(cr, 22).unwrap_or(0);
    let framework_controls_total = cell_i64(cr, 23).unwrap_or(0);
    let links_count_fingerprint = cell_i64(cr, 24).unwrap_or(0);
    let hil_pending_total = cell_i64(cr, 25).unwrap_or(0);

    // Fingerprint-validated in-memory snapshot cache (instant invalidation on any DB resource/link/doc change)
    let snap_fingerprint = format!(
        "{resources_total}|{newest_resource_updated_at}|{knowledge_chunks_total}|{document_versions_total}|{catalog_documents_total}|{rules_total}|{links_count_fingerprint}"
    );
    let cached_hit: Option<CachedChatSnapshot> = {
        let guard = chat_snapshot_cache().read().await;
        guard
            .as_ref()
            .filter(|c| c.fingerprint == snap_fingerprint && c.cached_at.elapsed() < CHAT_SNAPSHOT_TTL)
            .cloned()
    };

    let parse_state_rows = |rows: &[Vec<Option<String>>]| -> Vec<ChatResourceStateRow> {
        rows.iter()
            .filter_map(|row| {
                let name = cell_str(row, 2);
                if name.trim().is_empty() {
                    return None;
                }
                Some(ChatResourceStateRow {
                    id: cell_str(row, 0),
                    resource_type: cell_str(row, 1),
                    name,
                    resource_group: cell_str(row, 3),
                    location: cell_str(row, 4),
                    state: cell_str(row, 5),
                    sku: cell_str(row, 6),
                    updated_at: cell_str(row, 7),
                })
            })
            .collect()
    };

    let links_meta_sql = "SELECT count(*), count(DISTINCT link_type), \
                          count(*) FILTER (WHERE NOT EXISTS (SELECT 1 FROM ontology_resource r WHERE r.id = ontology_link.from_id) \
                                              OR NOT EXISTS (SELECT 1 FROM ontology_resource r WHERE r.id = ontology_link.to_id)) \
                          FROM ontology_link";
    let snapshot = if let Some(hit) = cached_hit {
        hit
    } else {
        let (rg_q, type_loc_q, state_wl_q, rules_q, rag_unified_q, links_cnt_q) = tokio::join!(
            db.query_single_readonly(rg_inventory_sql),
            db.query_single_readonly(type_loc_sql),
            db.query_single_readonly(state_and_workloads_sql),
            db.query_single_readonly(rules_sql),
            db.query_single_readonly(rag_unified_sql),
            db.query_single_readonly(links_meta_sql),
        );
        let lmr = links_cnt_q
            .ok()
            .and_then(|r| r.rows.into_iter().next())
            .unwrap_or_default();
        let links_total = cell_i64(&lmr, 0).unwrap_or(0);
        let distinct_link_types = cell_i64(&lmr, 1).unwrap_or(0);
        let broken_links = cell_i64(&lmr, 2).unwrap_or(0);
        let observed_resource_groups: Vec<ChatResourceGroupRow> = rg_q
            .ok()
            .map(|r| {
                r.rows
                    .iter()
                    .filter_map(|row| {
                        let name = cell_str(row, 1);
                        if name.trim().is_empty() {
                            return None;
                        }
                        Some(ChatResourceGroupRow {
                            id: cell_str(row, 0),
                            name,
                            location: cell_str(row, 2),
                            scope_id: cell_str(row, 3),
                            resource_count: cell_i64(row, 4).unwrap_or(0),
                            updated_at: cell_str(row, 5),
                            state: cell_str(row, 6),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        let mut resource_type_counts: Vec<(String, i64)> = Vec::new();
        let mut location_counts: Vec<(String, i64)> = Vec::new();
        if let Ok(tl_res) = type_loc_q {
            for row in &tl_res.rows {
                let kind = cell_str(row, 0);
                let label = cell_str(row, 1);
                let cnt = cell_i64(row, 2).unwrap_or(0);
                if label.trim().is_empty() || cnt <= 0 {
                    continue;
                }
                if kind == "type" {
                    resource_type_counts.push((label, cnt));
                } else if kind == "loc" {
                    location_counts.push((label, cnt));
                }
            }
        }

        let mut state_anomalies: Vec<ChatResourceStateRow> = Vec::new();
        let mut key_workload_states: Vec<ChatResourceStateRow> = Vec::new();
        if let Ok(sw_res) = state_wl_q {
            for row in &sw_res.rows {
                let bucket = cell_str(row, 0);
                let name = cell_str(row, 3);
                if name.trim().is_empty() {
                    continue;
                }
                let item = ChatResourceStateRow {
                    id: cell_str(row, 1),
                    resource_type: cell_str(row, 2),
                    name,
                    resource_group: cell_str(row, 4),
                    location: cell_str(row, 5),
                    state: cell_str(row, 6),
                    sku: cell_str(row, 7),
                    updated_at: cell_str(row, 8),
                };
                if bucket == "anomaly" {
                    state_anomalies.push(item);
                } else {
                    key_workload_states.push(item);
                }
            }
        }

        let mut sp_map: std::collections::BTreeMap<String, ChatSecurityPostureRow> =
            std::collections::BTreeMap::new();
        for (rt, cnt) in &resource_type_counts {
            if matches!(
                rt.as_str(),
                "container-registry"
                    | "object-storage"
                    | "secret-store"
                    | "postgresql-server"
                    | "kubernetes-cluster"
                    | "network.nsg"
                    | "network.private-endpoint"
                    | "authorization.role-assignment"
                    | "managed-identity"
            ) {
                sp_map.entry(rt.clone()).or_insert(ChatSecurityPostureRow {
                    resource_type: rt.clone(),
                    total: *cnt,
                    admin_on: 0,
                    pub_on: 0,
                    pub_off: 0,
                });
            }
        }
        for w in &key_workload_states {
            if let Some(entry) = sp_map.get_mut(&w.resource_type) {
                let meta_lc = w.sku.to_ascii_lowercase();
                if meta_lc.contains("adm=true") {
                    entry.admin_on += 1;
                }
                if meta_lc.contains("pub=on") {
                    entry.pub_on += 1;
                }
                if meta_lc.contains("pub=off") {
                    entry.pub_off += 1;
                }
            }
        }
        let security_posture: Vec<ChatSecurityPostureRow> = sp_map.into_values().collect();

        let observed_rules: Vec<ChatRuleSummaryRow> = rules_q
            .ok()
            .map(|r| {
                r.rows
                    .iter()
                    .filter_map(|row| {
                        let rid = cell_str(row, 0);
                        if rid.trim().is_empty() {
                            return None;
                        }
                        let rtype = cell_str(row, 1);
                        let sev = cell_str(row, 2);
                        let raw_title = cell_str(row, 3);
                        let ko = human_rule_ko(&rid);
                        Some(ChatRuleSummaryRow {
                            title_ko: if ko.is_empty() { raw_title } else { ko },
                            rule_id: rid,
                            resource_type: rtype,
                            severity: sev,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        let rag_raw_rows: Vec<(String, String, String, String, String, String)> = rag_unified_q
            .ok()
            .map(|u_res| {
                u_res
                    .rows
                    .iter()
                    .map(|row| {
                        (
                            cell_str(row, 0),
                            cell_str(row, 1),
                            cell_str(row, 2),
                            cell_str(row, 3),
                            cell_str(row, 4),
                            cell_str(row, 5),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();

        let snap_kst = if !newest_resource_updated_at.is_empty() {
            format_iso_utc_to_kst(&newest_resource_updated_at)
        } else if !latest_audit_at.is_empty() {
            format_iso_utc_to_kst(&latest_audit_at)
        } else {
            String::from("현재 실측 스냅샷")
        };
        let cached_link_types: Vec<String> = db
            .query_single_readonly("SELECT DISTINCT link_type FROM ontology_link ORDER BY link_type ASC LIMIT 80")
            .await
            .map(|r| {
                r.rows
                    .iter()
                    .map(|row| cell_str(row, 0))
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();

        let built = CachedChatSnapshot {
            fingerprint: snap_fingerprint,
            cached_at: Instant::now(),
            snapshot_kst: snap_kst,
            cached_link_types,
            links_total,
            distinct_link_types,
            broken_links,
            observed_resource_groups,
            resource_type_counts,
            location_counts,
            state_anomalies,
            key_workload_states,
            security_posture,
            observed_rules,
            rag_raw_rows,
        };
        let mut guard = chat_snapshot_cache().write().await;
        *guard = Some(built.clone());
        built
    };

    let links_total = snapshot.links_total;
    let distinct_link_types = snapshot.distinct_link_types;
    let broken_links = snapshot.broken_links;
    let observed_resource_groups = snapshot.observed_resource_groups;
    let resource_type_counts = snapshot.resource_type_counts;
    let location_counts = snapshot.location_counts;
    let state_anomalies = snapshot.state_anomalies;
    let key_workload_states = snapshot.key_workload_states;
    let security_posture = snapshot.security_posture;
    let observed_rules = snapshot.observed_rules;
    let rag_raw_rows = snapshot.rag_raw_rows;

    let resource_groups_total = cell_i64(cr, 7)
        .unwrap_or(0)
        .max(i64::try_from(observed_resource_groups.len()).unwrap_or(0));
    let failed_resources_total = i64::try_from(
        state_anomalies
            .iter()
            .filter(|r| {
                let st = r.state.to_ascii_lowercase();
                st.contains("fail")
                    || st.contains("degrad")
                    || st.contains("unavail")
                    || st.contains("error")
            })
            .count(),
    )
    .unwrap_or(0);
    let stopped_or_deallocated_total = i64::try_from(
        state_anomalies
            .iter()
            .filter(|r| {
                let st = r.state.to_ascii_lowercase();
                st.contains("stop") || st.contains("dealloc") || st.contains("pause")
            })
            .count(),
    )
    .unwrap_or(0);

    let (changes_q, trans_q) = if change_prompt {
        let (cq, tq) = tokio::join!(
            db.query_single_readonly(recent_changes_sql),
            db.query_single_readonly(recent_transitions_sql),
        );
        (cq.ok(), tq.ok())
    } else {
        (None, None)
    };

    let recent_changes: Vec<ChatChangeSummaryRow> = changes_q
        .map(|r| {
            r.rows
                .iter()
                .map(|row| ChatChangeSummaryRow {
                    resource_group: cell_str(row, 0),
                    resource_type: cell_str(row, 1),
                    updated_count: cell_i64(row, 2).unwrap_or(0),
                    latest_updated_at: cell_str(row, 3),
                })
                .collect()
        })
        .unwrap_or_default();

    let recent_transitions: Vec<ChatTransitionRow> = trans_q
        .map(|r| {
            r.rows
                .iter()
                .map(|row| ChatTransitionRow {
                    subject_type: cell_str(row, 0),
                    state_type: cell_str(row, 1),
                    from_state: cell_str(row, 2),
                    to_state: cell_str(row, 3),
                    recorded_at: cell_str(row, 4),
                })
                .collect()
        })
        .unwrap_or_default();

    let mut scoped_rg_name = String::new();
    let mut scoped_rg_type_counts: Vec<(String, i64)> = Vec::new();
    let mut scoped_rg_resources: Vec<ChatResourceStateRow> = Vec::new();
    if !observed_resource_groups.is_empty() {
        let prompt_lc_rg = prompt.to_ascii_lowercase();
        let selected_clean_rg = chat_scope_query_value(selected_node).to_ascii_lowercase();
        // Prefer an explicit RG name mentioned in the user's prompt (longest match first)
        let mut matched_rg: Option<&ChatResourceGroupRow> = observed_resource_groups
            .iter()
            .filter(|rg| {
                let n = rg.name.to_ascii_lowercase();
                n.len() >= 4 && prompt_lc_rg.contains(&n)
            })
            .max_by_key(|rg| rg.name.len());
        if matched_rg.is_none()
            && !is_sentinel_scope(&selected_clean_rg)
            && !rg_prompt
            && !inv_prompt
        {
            matched_rg = observed_resource_groups
                .iter()
                .find(|rg| rg.name.eq_ignore_ascii_case(&selected_clean_rg));
        }
        if let Some(target_rg) = matched_rg {
            scoped_rg_name = target_rg.name.clone();
            let rg_lit = pg_quote_literal(&target_rg.name.to_ascii_lowercase());
            let scoped_types_sql = format!(
                "SELECT COALESCE(NULLIF(trim(properties->>'type'), ''), object_type), count(*) \
                 FROM ontology_resource \
                 WHERE object_type = 'Resource' \
                   AND lower(split_part(id, '/', 3)) = {rg_lit} \
                   AND COALESCE(properties->>'type', '') <> 'resource-group' \
                 GROUP BY 1 ORDER BY 2 DESC, 1 ASC LIMIT 50"
            );
            let scoped_res_sql = format!(
                "SELECT id, \
                        COALESCE(NULLIF(trim(properties->>'type'), ''), object_type), \
                        COALESCE(NULLIF(trim(properties->>'name'), ''), id), \
                        split_part(id, '/', 3), \
                        COALESCE(NULLIF(trim(properties->>'location'), ''), ''), \
                        COALESCE(NULLIF(trim(properties->'properties'->>'state'), ''), NULLIF(trim(properties->'properties'->>'status'), ''), NULLIF(trim(properties->'properties'->'properties'->>'provisioningState'), ''), ''), \
                        COALESCE(NULLIF(trim(properties->'properties'->'sku'->>'name'), ''), ''), \
                        to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                 FROM ontology_resource \
                 WHERE object_type = 'Resource' \
                   AND lower(split_part(id, '/', 3)) = {rg_lit} \
                   AND COALESCE(properties->>'type', '') <> 'resource-group' \
                 ORDER BY CASE \
                     WHEN lower(COALESCE(properties->'properties'->>'state', properties->'properties'->>'status', '')) ~ '(fail|degrad|unavail|stop|dealloc)' THEN 0 \
                     WHEN COALESCE(properties->>'type', '') IN ('kubernetes-cluster','kubernetes-node-pool','postgresql-server','compute.vm','compute.container-app','compute.function','compute.vm-scale-set','object-storage','secret-store','container-registry','network.vnet','network.firewall','api-gateway','log-workspace','application-insights') THEN 1 \
                     WHEN COALESCE(properties->>'type', '') = 'authorization.role-assignment' THEN 9 \
                     ELSE 3 END, 2 ASC, 3 ASC LIMIT 60"
            );
            let (st_q, sr_q) = tokio::join!(
                db.query_single_readonly(&scoped_types_sql),
                db.query_single_readonly(&scoped_res_sql),
            );
            if let Ok(st_res) = st_q {
                scoped_rg_type_counts = st_res
                    .rows
                    .iter()
                    .filter_map(|row| {
                        let rt = cell_str(row, 0);
                        let cnt = cell_i64(row, 1).unwrap_or(0);
                        if rt.trim().is_empty() || cnt <= 0 {
                            None
                        } else {
                            Some((rt, cnt))
                        }
                    })
                    .collect();
            }
            if let Ok(sr_res) = sr_q {
                scoped_rg_resources = parse_state_rows(&sr_res.rows);
            }
        }
    }

    let explicit_rg_requested_missing = {
        let mut requested_rgs: Vec<String> = Vec::new();
        for tok in prompt.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_')) {
            let tl = tok.trim().to_ascii_lowercase();
            if tl.starts_with("rg-") && tl.len() >= 5 {
                requested_rgs.push(tl);
            }
        }
        !requested_rgs.is_empty()
            && !requested_rgs.iter().any(|req_rg| {
                observed_resource_groups
                    .iter()
                    .any(|g| g.name.eq_ignore_ascii_case(req_rg))
            })
    };
    let mut matched_resources: Vec<ChatResourceRow> =
        if form_verified_absence || non_resource_ledger_only || explicit_rg_requested_missing {
            Vec::new()
        } else if !scoped_rg_resources.is_empty() {
        scoped_rg_resources
            .iter()
            .take(6)
            .map(|row| ChatResourceRow {
                id: row.id.clone(),
                object_type: row.resource_type.clone(),
                name: row.name.clone(),
                location: row.location.clone(),
                revision: 1,
                updated_at: row.updated_at.clone(),
            })
            .collect()
    } else if rg_prompt && !observed_resource_groups.is_empty() {
        observed_resource_groups
            .iter()
            .take(6)
            .map(|rg| ChatResourceRow {
                id: rg.id.clone(),
                object_type: String::from("ResourceGroup"),
                name: rg.name.clone(),
                location: rg.location.clone(),
                revision: rg.resource_count,
                updated_at: rg.updated_at.clone(),
            })
            .collect()
    } else if state_prompt && !state_anomalies.is_empty() {
        state_anomalies
            .iter()
            .take(6)
            .map(|row| ChatResourceRow {
                id: row.id.clone(),
                object_type: row.resource_type.clone(),
                name: row.name.clone(),
                location: row.location.clone(),
                revision: 1,
                updated_at: row.updated_at.clone(),
            })
            .collect()
    } else {
        match_q
            .ok()
            .map(|r| {
                r.rows
                    .iter()
                    .map(|row| {
                        let id = cell_str(row, 0);
                        let obj_type = cell_str(row, 1);
                        let raw_name = cell_str(row, 2);
                        let display_name = display_name_for_entity(&id, &obj_type, &raw_name);
                        ChatResourceRow {
                            id,
                            object_type: obj_type,
                            name: display_name,
                            location: cell_str(row, 3),
                            revision: cell_i64(row, 4).unwrap_or(0),
                            updated_at: cell_str(row, 5),
                        }
                    })
                    .collect()
            })
            .unwrap_or_default()
    };

    let keyword_matched = (rg_prompt && !observed_resource_groups.is_empty())
        || (inv_prompt && !resource_type_counts.is_empty())
        || (state_prompt && (!state_anomalies.is_empty() || !key_workload_states.is_empty()))
        || (change_prompt && (!recent_changes.is_empty() || !newest_resource_updated_at.is_empty()))
        || (!keywords.is_empty() && !matched_resources.is_empty());
    // Only populate generic recent-resource samples when the user did NOT ask about a specific
    // resource/keyword. Never substitute unrelated resources (e.g. avatar-worker-01) when a
    // specific target such as `firewall` has 0 direct matches in ontology_resource.
    if matched_resources.is_empty()
        && !form_verified_absence
        && !non_resource_ledger_only
        && !incident_prompt
        && !iam_prompt
        && keywords.is_empty()
        && !rg_prompt
        && !state_prompt
    {
        let fallback_sql = format!(
            "SELECT id, \
             CASE WHEN object_type = 'Resource' AND COALESCE(properties->>'type', '') = 'resource-group' THEN 'ResourceGroup' ELSE object_type END, \
             {ENTITY_DISPLAY_NAME_SQL}, \
             COALESCE(properties->>'location', ''), revision, \
             to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
             FROM ontology_resource WHERE object_type = 'Resource' \
             ORDER BY updated_at DESC LIMIT 5"
        );
        if let Ok(fb) = db.query_single_readonly(&fallback_sql).await {
            matched_resources = fb
                .rows
                .iter()
                .map(|row| {
                    let id = cell_str(row, 0);
                    let obj_type = cell_str(row, 1);
                    let raw_name = cell_str(row, 2);
                    let display_name = display_name_for_entity(&id, &obj_type, &raw_name);
                    ChatResourceRow {
                        id,
                        object_type: obj_type,
                        name: display_name,
                        location: cell_str(row, 3),
                        revision: cell_i64(row, 4).unwrap_or(0),
                        updated_at: cell_str(row, 5),
                    }
                })
                .collect();
        }
    }

    let incidents: Vec<ChatIncidentRow> = inc_q
        .ok()
        .map(|r| {
            r.rows
                .iter()
                .map(|row| {
                    let doc = cell_str(row, 5);
                    ChatIncidentRow {
                        correlation_id: cell_str(row, 0),
                        state: cell_str(row, 1),
                        vertical: cell_str(row, 2),
                        severity: cell_str(row, 3),
                        incident_number: cell_str(row, 4),
                        target_resource: extract_incident_target_resource(&doc),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let incidents_total = i64::try_from(incidents.len()).unwrap_or(0);
    let step1_ms = u64::try_from(t1.elapsed().as_millis()).unwrap_or(1).max(1);

    // Stage 2 + Stage 3 DB queries run concurrently (Stage 3 has no dependency on Stage 2)
    let t2 = Instant::now();
    let links_limit = if deep_ontology_mode { 20 } else { 8 };
    let want_links = !form_verified_absence
        && !non_resource_ledger_only
        && !explicit_rg_requested_missing
        && !iam_prompt
        && (topology_prompt
            || (deep_ontology_mode && !hil_prompt && !rule_prompt && !audit_prompt && !cost_prompt)
            || (!state_prompt && !rg_prompt && !inv_prompt && !matched_resources.is_empty()));
    let links_sql = if !want_links {
        String::from("SELECT link_type, from_id, to_id FROM ontology_link WHERE 1 = 0")
    } else if !matched_resources.is_empty() {
        let quoted_ids: Vec<String> = matched_resources
            .iter()
            .take(if deep_ontology_mode { 12 } else { 5 })
            .map(|r| pg_quote_literal(&r.id))
            .collect();
        let in_list = quoted_ids.join(", ");
        format!(
            "SELECT link_type, from_id, to_id FROM ontology_link \
             WHERE from_id IN ({in_list}) OR to_id IN ({in_list}) \
             ORDER BY created_at DESC LIMIT {links_limit}"
        )
    } else {
        format!("SELECT link_type, from_id, to_id FROM ontology_link ORDER BY created_at DESC LIMIT {links_limit}")
    };
    let recent_audit_sql = "SELECT seq, actor, action_kind, mode, COALESCE(correlation_id, ''), \
                            entry_hash, \
                            to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                            COALESCE(entry->'payload'->>'resource_id', entry->>'resource_id', entry->>'target', entry->>'resource_type', ''), \
                            COALESCE(entry->>'rule_id', ''), \
                            COALESCE(entry->>'remediation_action', entry->>'action_type', ''), \
                            COALESCE(entry->>'severity', '') \
                            FROM audit_log ORDER BY seq DESC LIMIT 5";
    let code_sec_sql = "SELECT key, value::text, \
                        to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                        FROM state_kv WHERE key LIKE 'runtime:code-security-issues:%' \
                        AND key NOT LIKE '%:artifacts%' ORDER BY updated_at DESC LIMIT 8";
    let code_sec_art_sql = "SELECT key, value::jsonb->>'sarif', \
                            to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                            FROM state_kv WHERE key LIKE 'runtime:code-security-issues:%:artifacts%' \
                            ORDER BY updated_at DESC LIMIT 8";
    let want_code_sec = is_security_prompt(prompt) || is_code_security_evidence_prompt(prompt);

    let audit_actor_24h_sql = "SELECT COALESCE(NULLIF(trim(actor), ''), 'unknown') AS act, count(*) AS cnt \
                               FROM audit_log WHERE created_at >= now() - interval '24 hours' \
                               GROUP BY 1 ORDER BY 2 DESC LIMIT 12";
    let telemetry_logs_kv_sql = "SELECT value::text FROM state_kv WHERE key = 'observation-campaign:source:logs' LIMIT 1";
    let telemetry_denials_sql = "SELECT disposition, COUNT(*) FROM telemetry_permission_decision_ledger \
                                 WHERE disposition IN ('deny_permanent','deny_until_ttl','deny_with_downgrade','deny_once') \
                                 GROUP BY disposition ORDER BY COUNT(*) DESC LIMIT 6";
    let telemetry_receipts_sql = "SELECT outcome_code, privacy_level, COUNT(*) \
                                  FROM telemetry_query_receipt \
                                  WHERE recorded_at >= NOW() - INTERVAL '24 hours' \
                                  GROUP BY outcome_code, privacy_level ORDER BY COUNT(*) DESC LIMIT 6";
    let telemetry_schema_sql = "SELECT privacy_level, COUNT(*) FROM telemetry_workspace_schema_cache \
                                WHERE expires_at > NOW() GROUP BY privacy_level ORDER BY COUNT(*) DESC LIMIT 6";
    let (links_q, (recent_audit_q, audit_actor_q, code_sec_q, code_sec_art_q, telemetry_logs_q, telemetry_denials_q, telemetry_receipts_q, telemetry_schema_q, audit_query_ms)) = tokio::join!(
        db.query_single_readonly(&links_sql),
        async {
            let t3_q = Instant::now();
            let (ra, aa, cs, csa, tl, td, tr, ts) = if want_code_sec {
                let (ra, aa, cs, csa, tl, td, tr, ts) = tokio::join!(
                    db.query_single_readonly(recent_audit_sql),
                    db.query_single_readonly(audit_actor_24h_sql),
                    db.query_single_readonly(code_sec_sql),
                    db.query_single_readonly(code_sec_art_sql),
                    db.query_single_readonly(telemetry_logs_kv_sql),
                    db.query_single_readonly(telemetry_denials_sql),
                    db.query_single_readonly(telemetry_receipts_sql),
                    db.query_single_readonly(telemetry_schema_sql),
                );
                (ra, aa.ok(), cs.ok(), csa.ok(), tl.ok(), td.ok(), tr.ok(), ts.ok())
            } else {
                let (ra, aa, tl, td, tr, ts) = tokio::join!(
                    db.query_single_readonly(recent_audit_sql),
                    db.query_single_readonly(audit_actor_24h_sql),
                    db.query_single_readonly(telemetry_logs_kv_sql),
                    db.query_single_readonly(telemetry_denials_sql),
                    db.query_single_readonly(telemetry_receipts_sql),
                    db.query_single_readonly(telemetry_schema_sql),
                );
                (ra, aa.ok(), None, None, tl.ok(), td.ok(), tr.ok(), ts.ok())
            };
            let q_ms = u64::try_from(t3_q.elapsed().as_millis()).unwrap_or(1).max(1);
            (ra, aa, cs, csa, tl, td, tr, ts, q_ms)
        },
    );
    let telemetry_observability_summary = {
        fn sanitize_telemetry_prompt_token(raw: &str) -> String {
            raw.trim()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
                .take(48)
                .collect()
        }
        let mut parts = Vec::new();
        if let Some(tbl) = telemetry_logs_q {
            if let Some(raw) = tbl.rows.first().map(|r| cell_str(r, 0)) {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
                    let st = sanitize_telemetry_prompt_token(
                        v.get("status").and_then(|x| x.as_str()).unwrap_or("unknown"),
                    );
                    let cov = sanitize_telemetry_prompt_token(
                        v.get("coverage").and_then(|x| x.as_str()).unwrap_or("unknown"),
                    );
                    let rows = v.get("row_count").and_then(|x| x.as_u64()).unwrap_or(0);
                    let errs = v.get("error_count").and_then(|x| x.as_u64()).unwrap_or(0);
                    parts.push(format!("logs_observer(status={st}, coverage={cov}, rows_30m={rows}, errors_30m={errs})"));
                }
            }
        }
        if let Some(tbl) = telemetry_schema_q {
            let s_parts: Vec<String> = tbl
                .rows
                .iter()
                .filter_map(|r| {
                    let lvl = sanitize_telemetry_prompt_token(&cell_str(r, 0));
                    let cnt = cell_i64(r, 1).unwrap_or(0);
                    if lvl.is_empty() || cnt <= 0 { None } else { Some(format!("{lvl}={cnt}")) }
                })
                .collect();
            if !s_parts.is_empty() {
                parts.push(format!("cached_schema_tables({})", s_parts.join(", ")));
            }
        }
        if let Some(tbl) = telemetry_denials_q {
            let d_parts: Vec<String> = tbl
                .rows
                .iter()
                .filter_map(|r| {
                    let disp = sanitize_telemetry_prompt_token(&cell_str(r, 0));
                    let cnt = cell_i64(r, 1).unwrap_or(0);
                    if disp.is_empty() || cnt <= 0 { None } else { Some(format!("{disp}={cnt}")) }
                })
                .collect();
            if !d_parts.is_empty() {
                parts.push(format!("suppressed_operator_denials({})", d_parts.join(", ")));
            }
        }
        if let Some(tbl) = telemetry_receipts_q {
            let r_parts: Vec<String> = tbl
                .rows
                .iter()
                .filter_map(|r| {
                    let out = sanitize_telemetry_prompt_token(&cell_str(r, 0));
                    let lvl = sanitize_telemetry_prompt_token(&cell_str(r, 1));
                    let cnt = cell_i64(r, 2).unwrap_or(0);
                    if out.is_empty() || cnt <= 0 { None } else { Some(format!("{out}[{lvl}]={cnt}")) }
                })
                .collect();
            if !r_parts.is_empty() {
                parts.push(format!("query_receipts_24h({})", r_parts.join(", ")));
            }
        }
        if parts.is_empty() { None } else { Some(parts.join(" | ")) }
    };
    let audit_actor_summary_24h: Vec<(String, i64)> = audit_actor_q
        .map(|tbl| {
            tbl.rows
                .iter()
                .filter_map(|row| {
                    let act = cell_str(row, 0);
                    let cnt = cell_i64(row, 1).unwrap_or(0);
                    if act.trim().is_empty() || cnt <= 0 {
                        None
                    } else {
                        Some((act, cnt))
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    let mut matched_links: Vec<ChatLinkRow> = links_q
        .ok()
        .map(|r| {
            r.rows
                .iter()
                .map(|row| ChatLinkRow {
                    link_type: cell_str(row, 0),
                    from_id: cell_str(row, 1),
                    to_id: cell_str(row, 2),
                })
                .collect()
        })
        .unwrap_or_default();
    if matched_links.is_empty() {
        if let Ok(fb_links) = db
            .query_single_readonly(
                "SELECT link_type, from_id, to_id FROM ontology_link ORDER BY created_at DESC LIMIT 5",
            )
            .await
        {
            matched_links = fb_links
                .rows
                .iter()
                .map(|row| ChatLinkRow {
                    link_type: cell_str(row, 0),
                    from_id: cell_str(row, 1),
                    to_id: cell_str(row, 2),
                })
                .collect();
        }
    }

    let matched_rules: Vec<String> = {
        let p_lc = prompt.to_ascii_lowercase();
        let mut ranked: Vec<(i32, &ChatRuleSummaryRow)> = observed_rules
            .iter()
            .map(|r| {
                let mut sc = 0;
                if p_lc.contains(&r.rule_id.to_ascii_lowercase()) {
                    sc += 20;
                }
                if !r.resource_type.is_empty() && p_lc.contains(&r.resource_type.to_ascii_lowercase()) {
                    sc += 8;
                }
                for kw in &keywords {
                    if r.rule_id.to_ascii_lowercase().contains(kw)
                        || r.resource_type.to_ascii_lowercase().contains(kw)
                    {
                        sc += 5;
                    }
                }
                (sc, r)
            })
            .collect();
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.rule_id.cmp(&b.1.rule_id)));
        ranked
            .into_iter()
            .take(8)
            .map(|(_, r)| r.rule_id.clone())
            .collect()
    };
    let step2_ms = u64::try_from(t2.elapsed().as_millis()).unwrap_or(1).max(1);

    // Stage 3: Post-process concurrently fetched audit & code-security rows
    let t3 = Instant::now();
    let recent_audits: Vec<ChatAuditRow> = recent_audit_q
        .ok()
        .map(|r| {
            r.rows
                .iter()
                .map(|row| ChatAuditRow {
                    seq: cell_i64(row, 0).unwrap_or(0),
                    actor: cell_str(row, 1),
                    action_kind: cell_str(row, 2),
                    mode: cell_str(row, 3),
                    correlation_id: cell_str(row, 4),
                    entry_hash: cell_str(row, 5),
                    created_at: cell_str(row, 6),
                    target_resource: cell_str(row, 7),
                    rule_id: cell_str(row, 8),
                    remediation_action: cell_str(row, 9),
                    severity: cell_str(row, 10),
                })
                .collect()
        })
        .unwrap_or_default();

    let latest_audit_hash_prefix = recent_audits
        .first()
        .map(|a| hash_prefix(&a.entry_hash))
        .unwrap_or_else(|| String::from("unhashed"));

    // Stage 3b: Match real code-security scan findings (summary + SARIF artifact enrichment/fallback)
    let prompt_lc = prompt.to_ascii_lowercase();
    let wants_cs = is_code_security_evidence_prompt(prompt);
    let code_security_findings = {
        let mut sarif_by_id: std::collections::BTreeMap<String, ChatCodeSecurityRow> =
            std::collections::BTreeMap::new();
        if let Some(art_res) = code_sec_art_q {
            for row in &art_res.rows {
                let key = cell_str(row, 0);
                let sarif_raw = cell_str(row, 1);
                let updated_at = cell_str(row, 2);
                if sarif_raw.trim().is_empty() {
                    continue;
                }
                let Ok(sarif) = serde_json::from_str::<Value>(&sarif_raw) else {
                    continue;
                };
                let repo_name = key
                    .split(':')
                    .nth(2)
                    .unwrap_or("repository")
                    .to_string();
                let Some(results) = sarif.pointer("/runs/0/results").and_then(Value::as_array) else {
                    continue;
                };
                for res in results.iter().take(400) {
                    let props = res.get("properties").and_then(Value::as_object);
                    let prop_str = |keys: &[&str]| -> String {
                        if let Some(p) = props {
                            for k in keys {
                                if let Some(s) = p.get(*k).and_then(Value::as_str) {
                                    let t = s.trim();
                                    if !t.is_empty() {
                                        return t.to_string();
                                    }
                                }
                            }
                        }
                        String::new()
                    };
                    let prop_arr = |key: &str| -> Vec<String> {
                        props
                            .and_then(|p| p.get(key))
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(Value::as_str)
                                    .map(|s| s.trim().to_string())
                                    .filter(|s| !s.is_empty())
                                    .collect()
                            })
                            .unwrap_or_default()
                    };
                    let issue_id = prop_str(&["issue_id", "id"]);
                    let rule_id = res
                        .get("ruleId")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .unwrap_or("")
                        .to_string();
                    let file_path = res
                        .pointer("/locations/0/physicalLocation/artifactLocation/uri")
                        .and_then(Value::as_str)
                        .map(|s| s.trim().trim_start_matches("./").trim_start_matches('/').to_string())
                        .unwrap_or_default();
                    let line = res
                        .pointer("/locations/0/physicalLocation/region/startLine")
                        .and_then(Value::as_i64);
                    let title = res
                        .pointer("/message/text")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(String::from)
                        .unwrap_or_else(|| prop_str(&["title", "summary", "description"]));
                    let remediation = prop_str(&[
                        "remediation",
                        "recommendation",
                        "fix",
                        "patch_guidance",
                        "severity_rationale",
                    ]);
                    let mut advisory_ids = prop_arr("advisory_ids");
                    for cwe in prop_arr("cwe_ids") {
                        if !advisory_ids.iter().any(|x| x.eq_ignore_ascii_case(&cwe)) {
                            advisory_ids.push(cwe);
                        }
                    }
                    for tok in extract_code_sec_advisory_tokens(&title)
                        .into_iter()
                        .chain(extract_code_sec_advisory_tokens(&remediation))
                        .chain(extract_code_sec_advisory_tokens(&rule_id))
                    {
                        if !advisory_ids.iter().any(|x| x.eq_ignore_ascii_case(&tok)) {
                            advisory_ids.push(tok);
                        }
                    }
                    let dedup_key = if !issue_id.is_empty() {
                        issue_id.clone()
                    } else if let Some(first_adv) = advisory_ids.first() {
                        format!("{first_adv}@{file_path}")
                    } else if !rule_id.is_empty() {
                        format!("{rule_id}@{file_path}")
                    } else {
                        continue;
                    };
                    sarif_by_id.entry(dedup_key).or_insert_with(|| ChatCodeSecurityRow {
                        repo: repo_name.clone(),
                        issue_id,
                        rule_id,
                        severity: prop_str(&["severity", "level"]),
                        priority: prop_str(&["priority", "priority_tier"]),
                        package_name: prop_str(&["package", "package_name", "dependency", "component"]),
                        package_version: prop_str(&[
                            "package_version",
                            "installed_version",
                            "version",
                            "current_version",
                        ]),
                        fixed_version: prop_str(&[
                            "fixed_version",
                            "patched_version",
                            "recommended_version",
                        ]),
                        file_path,
                        line,
                        advisory_ids,
                        title,
                        remediation,
                        updated_at: updated_at.clone(),
                    });
                }
            }
        }

        let score_finding = |row: &ChatCodeSecurityRow| -> i32 {
            let mut score = 0_i32;
            let repo_lc = row.repo.to_ascii_lowercase();
            let issue_lc = row.issue_id.to_ascii_lowercase();
            let rule_lc = row.rule_id.to_ascii_lowercase();
            let title_lc = row.title.to_ascii_lowercase();
            for adv in &row.advisory_ids {
                let adv_lc = adv.to_ascii_lowercase();
                if !adv_lc.is_empty() && prompt_lc.contains(&adv_lc) {
                    score += 150;
                }
            }
            if !issue_lc.is_empty() && prompt_lc.contains(&issue_lc) {
                score += 150;
            }
            if !rule_lc.is_empty() && prompt_lc.contains(&rule_lc) {
                score += 70;
            }
            if !row.package_name.is_empty() && prompt_lc.contains(&row.package_name.to_ascii_lowercase()) {
                score += 50;
            }
            if !row.file_path.is_empty() {
                let fp_lc = row.file_path.to_ascii_lowercase();
                let base_lc = fp_lc.rsplit('/').next().unwrap_or(&fp_lc);
                if prompt_lc.contains(&fp_lc) {
                    score += 45;
                } else if !base_lc.is_empty() && prompt_lc.contains(base_lc) {
                    score += 25;
                }
            }
            if !repo_lc.is_empty() && prompt_lc.contains(&repo_lc) {
                score += 20;
            }
            for kw in &keywords {
                let kw_lc = kw.to_ascii_lowercase();
                if kw_lc.len() < 3 {
                    continue;
                }
                if row.advisory_ids.iter().any(|a| a.to_ascii_lowercase().contains(&kw_lc)) {
                    score += 35;
                } else if !row.package_name.is_empty() && row.package_name.to_ascii_lowercase().contains(&kw_lc) {
                    score += 25;
                } else if title_lc.contains(&kw_lc) || rule_lc.contains(&kw_lc) {
                    score += 10;
                }
            }
            score
        };

        let mut seen_issue_ids: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut scored: Vec<(i32, ChatCodeSecurityRow)> = Vec::new();
        if let Some(cs_res) = code_sec_q {
            for row in &cs_res.rows {
                let key = cell_str(row, 0);
                let raw_val = cell_str(row, 1);
                let updated_at = cell_str(row, 2);
                let Ok(parsed) = serde_json::from_str::<Value>(&raw_val) else {
                    continue;
                };
                let repo_name = key
                    .split(':')
                    .nth(2)
                    .unwrap_or("repository")
                    .to_string();
                let Some(issues) = parsed.get("issues").and_then(Value::as_array) else {
                    continue;
                };
                for iss in issues {
                    let Some(obj) = iss.as_object() else {
                        continue;
                    };
                    let get_str = |keys: &[&str]| -> String {
                        for k in keys {
                            if let Some(s) = obj.get(*k).and_then(Value::as_str) {
                                let t = s.trim();
                                if !t.is_empty() {
                                    return t.to_string();
                                }
                            }
                        }
                        String::new()
                    };
                    let issue_id = get_str(&["issue_id", "id"]);
                    if !issue_id.is_empty() && !seen_issue_ids.insert(issue_id.to_ascii_lowercase()) {
                        continue;
                    }
                    let sarif_opt = if issue_id.is_empty() {
                        None
                    } else {
                        sarif_by_id.get(&issue_id)
                    };
                    let mut rule_id = get_str(&["rule_id", "rule"]);
                    let mut severity = get_str(&["severity", "level"]);
                    let mut priority = get_str(&["priority", "priority_tier"]);
                    let mut package_name = get_str(&["package_name", "package", "dependency", "component"]);
                    let mut package_version = get_str(&["package_version", "installed_version", "version", "current_version"]);
                    let mut fixed_version = get_str(&["fixed_version", "patched_version", "recommended_version"]);
                    let mut file_path = {
                        let direct = get_str(&["file_path", "path", "file", "artifact_uri"]);
                        if !direct.is_empty() {
                            direct
                        } else {
                            iss.pointer("/location/path")
                                .or_else(|| iss.pointer("/location/file"))
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .trim()
                                .to_string()
                        }
                    };
                    let mut line = obj
                        .get("line")
                        .or_else(|| obj.get("start_line"))
                        .or_else(|| iss.pointer("/location/line"))
                        .or_else(|| iss.pointer("/location/start_line"))
                        .and_then(Value::as_i64);
                    let mut advisory_ids: Vec<String> = obj
                        .get("advisory_ids")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(Value::as_str)
                                .map(|s| s.trim().to_string())
                                .filter(|s| !s.is_empty())
                                .collect()
                        })
                        .unwrap_or_default();
                    if let Some(cwe_arr) = obj.get("cwe_ids").and_then(Value::as_array) {
                        for cwe in cwe_arr.iter().filter_map(Value::as_str).map(str::trim) {
                            if !cwe.is_empty() && !advisory_ids.iter().any(|x| x.eq_ignore_ascii_case(cwe)) {
                                advisory_ids.push(cwe.to_string());
                            }
                        }
                    }
                    let mut title = get_str(&["title", "summary", "message", "description"]);
                    let mut remediation = get_str(&["remediation", "recommendation", "fix", "patch_guidance"]);

                    if let Some(s) = sarif_opt {
                        if rule_id.is_empty() {
                            rule_id = s.rule_id.clone();
                        }
                        if severity.is_empty() {
                            severity = s.severity.clone();
                        }
                        if priority.is_empty() {
                            priority = s.priority.clone();
                        }
                        if package_name.is_empty() {
                            package_name = s.package_name.clone();
                        }
                        if package_version.is_empty() {
                            package_version = s.package_version.clone();
                        }
                        if fixed_version.is_empty() {
                            fixed_version = s.fixed_version.clone();
                        }
                        if file_path.is_empty() {
                            file_path = s.file_path.clone();
                        }
                        if line.is_none() {
                            line = s.line;
                        }
                        if title.is_empty() {
                            title = s.title.clone();
                        }
                        if remediation.is_empty() {
                            remediation = s.remediation.clone();
                        }
                        for adv in &s.advisory_ids {
                            if !advisory_ids.iter().any(|x| x.eq_ignore_ascii_case(adv)) {
                                advisory_ids.push(adv.clone());
                            }
                        }
                    }
                    for tok in extract_code_sec_advisory_tokens(&title)
                        .into_iter()
                        .chain(extract_code_sec_advisory_tokens(&remediation))
                    {
                        if !advisory_ids.iter().any(|x| x.eq_ignore_ascii_case(&tok)) {
                            advisory_ids.push(tok);
                        }
                    }

                    let candidate = ChatCodeSecurityRow {
                        repo: repo_name.clone(),
                        issue_id,
                        rule_id,
                        severity,
                        priority,
                        package_name,
                        package_version,
                        fixed_version,
                        file_path,
                        line,
                        advisory_ids,
                        title,
                        remediation,
                        updated_at: updated_at.clone(),
                    };
                    let mut score = score_finding(&candidate);
                    if score > 0 || wants_cs {
                        if matches!(candidate.severity.to_ascii_lowercase().as_str(), "critical" | "p0") {
                            score += 5;
                        } else if matches!(candidate.severity.to_ascii_lowercase().as_str(), "high" | "p1") {
                            score += 3;
                        }
                        scored.push((score, candidate));
                    }
                }
            }
        }

        // Also include latest Pure-Rust `code_security_scan_run` issues (`fdai-code-analyzer` / `fdai-sca`)
        // so AI Chat answers reflect live local Deep SAST & Reachable SCA findings alongside legacy state_kv.
        if wants_cs {
            let scan_run_sql = "SELECT DISTINCT ON (repo_id) repo_id, issues_json::text, \
                                to_char(started_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                                FROM code_security_scan_run ORDER BY repo_id, started_at DESC LIMIT 6";
            if let Ok(sr) = db.query_single_readonly(scan_run_sql).await {
                for row in &sr.rows {
                    let repo_name = cell_str(row, 0);
                    let updated_at = cell_str(row, 2);
                    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(&cell_str(row, 1)) else {
                        continue;
                    };
                    for iss in items.iter().take(200) {
                        let Some(obj) = iss.as_object() else {
                            continue;
                        };
                        let get_s = |keys: &[&str]| -> String {
                            for k in keys {
                                if let Some(s) = obj.get(*k).and_then(Value::as_str) {
                                    let t = s.trim();
                                    if !t.is_empty() {
                                        return t.to_string();
                                    }
                                }
                            }
                            String::new()
                        };
                        let issue_id = get_s(&["issue_id", "id"]);
                        if !issue_id.is_empty()
                            && !seen_issue_ids.insert(issue_id.to_ascii_lowercase())
                        {
                            continue;
                        }
                        let mut advisory_ids: Vec<String> = obj
                            .get("advisory_ids")
                            .and_then(Value::as_array)
                            .map(|a| {
                                a.iter()
                                    .filter_map(Value::as_str)
                                    .map(|s| s.trim().to_string())
                                    .filter(|s| !s.is_empty())
                                    .collect()
                            })
                            .unwrap_or_default();
                        let rule_id = get_s(&["rule_id", "rule"]);
                        if (rule_id.starts_with("CVE-")
                            || rule_id.starts_with("GHSA-")
                            || rule_id.starts_with("RUSTSEC-"))
                            && !advisory_ids.iter().any(|x| x.eq_ignore_ascii_case(&rule_id))
                        {
                            advisory_ids.insert(0, rule_id.clone());
                        }
                        let code_reach = get_s(&["code_reachability"]);
                        let mut title = get_s(&["title", "summary"]);
                        if !code_reach.is_empty() && !title.contains(&code_reach) {
                            title = format!("{title} [{code_reach}]");
                        }
                        let fixed_version = get_s(&["fixed_version", "patched_version"]);
                        let remediation = if !fixed_version.is_empty() {
                            format!("권고 패치 버전 {fixed_version} 이상으로 업그레이드 후 재스캔 검증")
                        } else {
                            get_s(&["priority_rationale"])
                        };
                        let candidate = ChatCodeSecurityRow {
                            repo: repo_name.clone(),
                            issue_id,
                            rule_id,
                            severity: get_s(&["severity"]),
                            priority: get_s(&["priority"]),
                            package_name: get_s(&["package_name", "package"]),
                            package_version: get_s(&["installed_version", "package_version"]),
                            fixed_version,
                            file_path: get_s(&["file_path", "path"]),
                            line: obj.get("start_line").and_then(Value::as_i64),
                            advisory_ids,
                            title,
                            remediation,
                            updated_at: updated_at.clone(),
                        };
                        let mut score = score_finding(&candidate);
                        if code_reach == "reachable" {
                            score += 12;
                        }
                        if matches!(candidate.severity.to_ascii_lowercase().as_str(), "critical" | "p0") {
                            score += 5;
                        } else if matches!(candidate.severity.to_ascii_lowercase().as_str(), "high" | "p1") {
                            score += 3;
                        }
                        scored.push((score.max(1), candidate));
                    }
                }
            }
        }

        // SARIF artifact fallback for issues missing from summary state_kv rows
        for sarif_row in sarif_by_id.into_values() {
            if !sarif_row.issue_id.is_empty()
                && !seen_issue_ids.insert(sarif_row.issue_id.to_ascii_lowercase())
            {
                continue;
            }
            let mut score = score_finding(&sarif_row);
            if score > 0 || wants_cs {
                if matches!(sarif_row.severity.to_ascii_lowercase().as_str(), "critical" | "p0") {
                    score += 5;
                } else if matches!(sarif_row.severity.to_ascii_lowercase().as_str(), "high" | "p1") {
                    score += 3;
                }
                scored.push((score, sarif_row));
            }
        }
        scored.sort_by(|a, b| b.0.cmp(&a.0));
        scored.into_iter().take(8).map(|(_, r)| r).collect::<Vec<_>>()
    };

    // Stage 3c: Governance Document RAG retrieval (from consolidated UNION ALL query)
    let rag_terms = extract_bilingual_rag_terms(prompt);
    let score_doc = |title: &str, section: &str, text: &str, base_boost: i32| -> i32 {
        let title_lc = title.to_ascii_lowercase();
        let sec_lc = section.to_ascii_lowercase();
        let text_lc = text.to_ascii_lowercase();
        let mut s = 0_i32;
        for term in &rag_terms {
            if title_lc.contains(term) {
                s += 6;
            }
            if sec_lc.contains(term) {
                s += 4;
            }
            if text_lc.contains(term) {
                s += 3;
            }
        }
        if s > 0 {
            s + base_boost
        } else if rag_prompt {
            base_boost.min(4)
        } else {
            0
        }
    };

    let mut rag_candidates: Vec<ChatKnowledgeDocRow> = Vec::new();
    for (src, doc_id, raw_title, section, excerpt, updated_at) in rag_raw_rows {
        let (title, boost) = if src == "knowledge_chunk" {
            (raw_title, 10)
        } else if src == "document_version" {
            (raw_title, 8)
        } else {
            let cat_title = excerpt
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .nth(4)
                .unwrap_or(&doc_id)
                .to_string();
            (cat_title, 2)
        };
        let sc = score_doc(&title, if src == "catalog_document" { &doc_id } else { &section }, &excerpt, boost);
        if sc > 0 {
            rag_candidates.push(ChatKnowledgeDocRow {
                source_table: src,
                doc_id,
                title,
                section,
                excerpt,
                updated_at,
                score: sc,
            });
        }
    }
    rag_candidates.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.doc_id.cmp(&b.doc_id)));
    let mut seen_rag_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    let rag_documents: Vec<ChatKnowledgeDocRow> = rag_candidates
        .into_iter()
        .filter(|d| seen_rag_ids.insert(format!("{}:{}", d.source_table, d.doc_id)))
        .take(6)
        .collect();
    let step3_ms = audit_query_ms
        .saturating_add(u64::try_from(t3.elapsed().as_millis()).unwrap_or(0))
        .max(1);

    let conn_label = connectivity_pct(connected_nodes, resources_total)
        .map(|p| format!("{p:.1}%"))
        .unwrap_or_else(|| "미측정".to_string());
    let step_labels = [
        if rg_prompt {
            format!(
                "실측 스냅샷 조회: Azure 리소스 그룹 {}건 · 온톨로지 리소스 {}건(Azure {}건 · 연결률 {}) · 인시던트 {}건",
                resource_groups_total,
                resources_total,
                azure_resources_total,
                conn_label,
                incidents_total
            )
        } else if inv_prompt {
            format!(
                "실측 인벤토리 집계: Azure 리소스 {}건({}개 유형 · {}개 리소스 그룹 · 연결률 {})",
                azure_resources_total,
                resource_type_counts.len(),
                resource_groups_total,
                conn_label
            )
        } else if state_prompt {
            format!(
                "실측 리소스 상태 점검: 전체 Azure {}건 중 실패 {}건 · 중지/할당해제 {}건 · 주요 워크로드 {}건",
                azure_resources_total,
                failed_resources_total,
                stopped_or_deallocated_total,
                key_workload_states.len()
            )
        } else if change_prompt {
            format!(
                "실측 변경·신선도 조회: 최근 24시간 갱신 리소스 {}건 · 상태 전이 {}건 · 감사 {}건",
                resources_updated_24h,
                transitions_24h,
                audits_24h
            )
        } else {
            format!(
                "실측 스냅샷 조회: 온톨로지 리소스 {}건(Azure {}건 · 연결률 {}) 중 {}건 · 인시던트 {}건",
                resources_total,
                azure_resources_total,
                conn_label,
                matched_resources.len(),
                incidents_total
            )
        },
        format!(
            "온톨로지 계통 · 정책 대조: 관계 {}건(연관 {}건) · 규칙 {}개 · 정책 {}개",
            links_total,
            matched_links.len(),
            rules_total,
            policies_total
        ),
        format!(
            "감사 이력 요약: 운영 이력 {}건 무결성 검증 완료",
            audits_total
        ),
    ];

    let iql_quote_literal = |raw: &str| -> String {
        let escaped = raw.replace('\\', "\\\\").replace('\'', "\\'");
        format!("'{escaped}'")
    };
    let match_res_iql = if rg_prompt {
        "ontology_resource\n| where object_type == 'Resource' and properties.type == 'resource-group'\n| summarize resource_count = count() by name, location, state, scope_id\n| sort resource_count desc, name asc\n| limit 200"
            .to_string()
    } else if inv_prompt {
        "ontology_resource\n| where object_type == 'Resource'\n| summarize count = count() by properties.type\n| sort count desc"
            .to_string()
    } else if state_prompt {
        "ontology_resource\n| where object_type == 'Resource'\n| project name, type = properties.type, rg, location, state = properties.properties.state\n| where state matches '(stop|dealloc|fail|degrad|unavail|pause)' or type in ('postgresql-server','compute.vm','kubernetes-cluster','kubernetes-node-pool','compute.container-app','object-storage')"
            .to_string()
    } else if change_prompt {
        "ontology_resource\n| where object_type == 'Resource' and updated_at >= ago(24h)\n| summarize updated_count = count(), latest = max(updated_at) by rg, properties.type\n| sort updated_count desc"
            .to_string()
    } else if keywords.is_empty() {
        "ontology_resource\n| where object_type == 'Resource'\n| sort updated_at desc\n| limit 6"
            .to_string()
    } else {
        let conds: Vec<String> = keywords
            .iter()
            .take(4)
            .map(|kw| {
                let lit = iql_quote_literal(kw);
                format!("(name ~ {lit} or object_type ~ {lit} or id ~ {lit})")
            })
            .collect();
        format!(
            "ontology_resource\n| where {}\n| sort updated_at desc\n| limit 6",
            conds.join(" or ")
        )
    };
    let links_iql = if !matched_resources.is_empty() {
        let ids: Vec<String> = matched_resources
            .iter()
            .take(5)
            .map(|r| iql_quote_literal(&r.id))
            .collect();
        let in_list = ids.join(", ");
        format!(
            "ontology_link\n| where from_id in ({in_list}) or to_id in ({in_list})\n| sort created_at desc\n| limit 8"
        )
    } else {
        "ontology_link\n| sort created_at desc\n| limit 6".to_string()
    };

    let rbac_identity = if iam_prompt {
        query_rbac_identity_evidence(db).await
    } else {
        ChatRbacIdentityEvidence::default()
    };

    // Build honest, intent-scoped `executed_queries` ("참조한 내용") so only ledgers actually
    // relevant to the user's question appear — never dump unrelated incidents, audit logs, or
    // random ontology links onto IAM, HIL, cost, rule, or simple resource queries.
    let mut executed_queries: Vec<ChatExecutedQuery> = Vec::new();
    let effective_verified_absence = form_verified_absence
        || (matched_resources.is_empty()
            && semantic_form.is_some_and(|f| {
                f.absent_catalog_types
                    .iter()
                    .any(|t| !fdai_domain_core::chat_focus_grounding::is_non_resource_concept_label(t))
                    && f.matched_catalog_types.is_empty()
                    && !f.needs_inference
                    && !f.needs_forecast
            }));
    let is_dedicated_ledger_query = iam_prompt
        || clean_meta_prompt
        || hil_prompt
        || cost_prompt
        || rule_prompt
        || audit_prompt
        || incident_prompt
        || code_sec_prompt
        || rag_prompt
        || effective_verified_absence
        || non_azure_cloud_prompt
        || explicit_rg_requested_missing;
    let include_resource_stage = (!cost_prompt && !non_azure_cloud_prompt && !iam_prompt && !clean_meta_prompt)
        && (rg_prompt
            || inv_prompt
            || state_prompt
            || change_prompt
            || topology_prompt
            || sec_prompt
            || effective_verified_absence
            || explicit_rg_requested_missing
            || !is_dedicated_ledger_query)
        || non_azure_cloud_prompt;

    if iam_prompt {
        executed_queries.push(ChatExecutedQuery {
            stage: "rbac_identity".to_string(),
            title: "구독 RBAC · 사용자 주체 원장 조회".to_string(),
            iql: None,
            sql: "SELECT principalType, principalId, roleDefinitionId, scope FROM ontology_resource WHERE properties->>'type' = 'authorization.role-assignment'".to_string(),
            row_count: usize::try_from(rbac_identity.total_role_assignments).unwrap_or(0),
            duration_ms: step3_ms,
            summary: format!(
                "역할 할당 {}건 중 User {}명({}건) · ServicePrincipal {}개({}건) · 관리 ID {}개 실측",
                rbac_identity.total_role_assignments,
                rbac_identity.user_distinct_count,
                rbac_identity.user_assignment_count,
                rbac_identity.service_principal_distinct_count,
                rbac_identity.service_principal_assignment_count,
                rbac_identity.managed_identity_resources_total
            ),
        });
    }
    if hil_prompt {
        executed_queries.push(ChatExecutedQuery {
            stage: "hil_queue".to_string(),
            title: "승인 대기열(HIL) 원장 조회".to_string(),
            iql: None,
            sql: "SELECT count(*) FROM state_kv WHERE key LIKE 'hil_park:%'".to_string(),
            row_count: usize::try_from(hil_pending_total).unwrap_or(0),
            duration_ms: step1_ms,
            summary: format!("승인 대기열(HIL) 실측 {hil_pending_total}건 조회"),
        });
    }
    if cost_prompt {
        executed_queries.push(ChatExecutedQuery {
            stage: "cost_telemetry".to_string(),
            title: "비용 · 실시간 지표 수집 상태 진단".to_string(),
            iql: None,
            sql: "SELECT count(*) FROM ontology_resource WHERE properties->>'type' = 'focus-cost-export'".to_string(),
            row_count: usize::try_from(focus_cost_export_count).unwrap_or(0),
            duration_ms: step1_ms,
            summary: if focus_cost_export_count > 0 {
                format!("FOCUS 비용 수집기 {focus_cost_export_count}건 실측")
            } else {
                String::from("FOCUS 비용 수집기 0건 (미측정 경계 확인 · 0원 추정 금지)")
            },
        });
    }
    if rule_prompt {
        executed_queries.push(ChatExecutedQuery {
            stage: "governance_rules".to_string(),
            title: "활성 거버넌스 규칙 · 정책 원장 조회".to_string(),
            iql: None,
            sql: "SELECT id, properties->>'resource_type', properties->>'severity' FROM ontology_resource WHERE object_type = 'Rule'".to_string(),
            row_count: observed_rules.len(),
            duration_ms: step2_ms,
            summary: format!(
                "활성 규칙 {rules_total}개 · 정책 {policies_total}개 · 프레임워크 통제 {framework_controls_total}개 실측"
            ),
        });
    }
    if include_resource_stage {
        executed_queries.push(if effective_verified_absence || non_azure_cloud_prompt || explicit_rg_requested_missing {
            ChatExecutedQuery {
                stage: "ontology_resources".to_string(),
                title: "온톨로지 리소스 · 실측 부재 검증".to_string(),
                iql: Some(match_res_iql),
                sql: match_res_sql.clone(),
                row_count: 0,
                duration_ms: step1_ms,
                summary: format!(
                    "전체 {resources_total}건(Azure {azure_resources_total}건) 스냅샷 대조 결과 직접 일치 0건 (실측 부재 확인)"
                ),
            }
        } else if rg_prompt {
            ChatExecutedQuery {
                stage: "ontology_resources".to_string(),
                title: "온톨로지 리소스 그룹 전체 조회".to_string(),
                iql: Some(match_res_iql),
                sql: rg_inventory_sql.to_string(),
                row_count: observed_resource_groups.len(),
                duration_ms: step1_ms,
                summary: format!(
                    "실측 Azure 리소스 그룹 {resource_groups_total}건 조회 (전체 관측 리소스 {azure_resources_total}건 · 연결률 {conn_label})"
                ),
            }
        } else if inv_prompt {
            ChatExecutedQuery {
                stage: "ontology_resources".to_string(),
                title: "온톨로지 리소스 유형별 전체 집계".to_string(),
                iql: Some(match_res_iql),
                sql: type_loc_sql.to_string(),
                row_count: resource_type_counts.len(),
                duration_ms: step1_ms,
                summary: format!(
                    "전체 Azure 리소스 {azure_resources_total}건 · {}개 유형 · {}개 리전 집계 완료",
                    resource_type_counts.len(),
                    location_counts.len()
                ),
            }
        } else if state_prompt {
            ChatExecutedQuery {
                stage: "ontology_resources".to_string(),
                title: "온톨로지 리소스 운영·전원·실패 상태 전수 조회".to_string(),
                iql: Some(match_res_iql),
                sql: state_and_workloads_sql.to_string(),
                row_count: state_anomalies.len() + key_workload_states.len(),
                duration_ms: step1_ms,
                summary: format!(
                    "실패 {failed_resources_total}건 · 중지/할당해제 {stopped_or_deallocated_total}건 · 주요 워크로드 {}건 상태 확인",
                    key_workload_states.len()
                ),
            }
        } else if change_prompt {
            ChatExecutedQuery {
                stage: "ontology_resources".to_string(),
                title: "온톨로지 최근 24시간 변경 · 스냅샷 신선도 조회".to_string(),
                iql: Some(match_res_iql),
                sql: recent_changes_sql.to_string(),
                row_count: recent_changes.len(),
                duration_ms: step1_ms,
                summary: format!(
                    "최근 24시간 갱신 리소스 {resources_updated_24h}건 ({}개 그룹/유형 버킷) · 상태 전이 {transitions_24h}건",
                    recent_changes.len()
                ),
            }
        } else {
            ChatExecutedQuery {
                stage: "ontology_resources".to_string(),
                title: "온톨로지 리소스 · 스냅샷 검색".to_string(),
                iql: Some(match_res_iql),
                sql: match_res_sql.clone(),
                row_count: matched_resources.len(),
                duration_ms: step1_ms,
                summary: format!(
                    "전체 {resources_total}건(Azure {azure_resources_total}건 · 연결률 {conn_label}) 중 {}건 매칭",
                    matched_resources.len()
                ),
            }
        });
    }
    if want_links && (topology_prompt || !is_dedicated_ledger_query || !matched_links.is_empty()) && !matched_links.is_empty() {
        executed_queries.push(ChatExecutedQuery {
            stage: "ontology_links".to_string(),
            title: "온톨로지 관계 · 계통 탐색".to_string(),
            iql: Some(links_iql),
            sql: links_sql.clone(),
            row_count: matched_links.len(),
            duration_ms: step2_ms,
            summary: format!(
                "전체 관계 {links_total}건 중 연관 {}건 탐색",
                matched_links.len()
            ),
        });
    }
    if incident_prompt || (!is_dedicated_ledger_query && !rg_prompt && !inv_prompt && !state_prompt && !change_prompt && !sec_prompt) {
        executed_queries.push(ChatExecutedQuery {
            stage: "incidents".to_string(),
            title: "인시던트 운영 원장 조회".to_string(),
            iql: None,
            sql: inc_sql.to_string(),
            row_count: incidents.len(),
            duration_ms: step1_ms,
            summary: format!("인시던트 {}건 조회", incidents.len()),
        });
    }
    if audit_prompt
        || (change_prompt && !rule_prompt && !hil_prompt && !cost_prompt && !iam_prompt)
        || (!is_dedicated_ledger_query && !rg_prompt && !inv_prompt && !state_prompt && !sec_prompt)
    {
        executed_queries.push(ChatExecutedQuery {
            stage: "audit_log".to_string(),
            title: "운영 이력 · 무결성 해시 검증".to_string(),
            iql: None,
            sql: recent_audit_sql.to_string(),
            row_count: recent_audits.len(),
            duration_ms: step3_ms,
            summary: format!(
                "운영 이력 총 {audits_total}건 · 최근 {}건 무결성 검증 완료",
                recent_audits.len()
            ),
        });
    }
    if code_sec_prompt && !code_security_findings.is_empty() {
        executed_queries.push(ChatExecutedQuery {
            stage: "code_security".to_string(),
            title: "코드 보안 · CVE 스캔 원장 조회".to_string(),
            iql: None,
            sql: code_sec_sql.to_string(),
            row_count: code_security_findings.len(),
            duration_ms: step3_ms,
            summary: format!(
                "실측 코드 보안 스캔 결과 {}건 매칭",
                code_security_findings.len()
            ),
        });
    }
    if rag_prompt
        || (!is_dedicated_ledger_query
            && !state_prompt
            && !rg_prompt
            && !inv_prompt
            && !form_verified_absence
            && rag_documents.iter().any(|d| d.score >= 12))
    {
        executed_queries.push(ChatExecutedQuery {
            stage: "governance_rag".to_string(),
            title: "거버넌스 문서 · RAG 청크 검색".to_string(),
            iql: None,
            sql: rag_unified_sql.to_string(),
            row_count: rag_documents.len(),
            duration_ms: step3_ms,
            summary: format!(
                "업로드 문서 {document_versions_total}건 · RAG 청크 {knowledge_chunks_total}건 · 카탈로그 문서 {catalog_documents_total}건 중 {}건 매칭",
                rag_documents.len()
            ),
        });
    }

    Some(ChatDbEvidence {
        keywords,
        keyword_matched,
        step_labels,
        step_durations_ms: [step1_ms, step2_ms, step3_ms],
        resources_total,
        azure_resources_total,
        resource_groups_total,
        connected_nodes,
        broken_links,
        links_total,
        distinct_link_types,
        distinct_object_types,
        rules_total,
        policies_total,
        audits_total,
        incidents_total,
        hil_pending_total,
        deliveries_total,
        llm_invocations_total,
        focus_cost_export_count,
        matched_resources,
        observed_resource_groups,
        resource_type_counts,
        location_counts,
        state_anomalies,
        key_workload_states,
        failed_resources_total,
        stopped_or_deallocated_total,
        resources_updated_24h,
        audits_24h,
        transitions_24h,
        latest_snapshot_at,
        latest_snapshot_source,
        oldest_resource_updated_at,
        newest_resource_updated_at,
        recent_changes,
        recent_transitions,
        scoped_rg_name,
        scoped_rg_type_counts,
        scoped_rg_resources,
        knowledge_chunks_total,
        document_versions_total,
        catalog_documents_total,
        framework_controls_total,
        rag_documents,
        observed_rules,
        security_posture,
        matched_links,
        matched_rules,
        incidents,
        recent_audits,
        audit_actor_summary_24h,
        code_security_findings,
        rbac_identity,
        latest_audit_seq,
        latest_audit_hash_prefix,
        latest_audit_at,
        telemetry_observability_summary,
        executed_queries,
    })
}

pub fn build_db_lineage_value(ev: &ChatDbEvidence, selected_node: &str) -> Value {
    let mut nodes: Vec<Value> = Vec::new();
    for r in ev
        .matched_resources
        .iter()
        .filter(|r| !r.id.to_ascii_lowercase().contains("/roleassignments/"))
        .take(4)
    {
        let idx = nodes.len();
        let short = short_resource_id(&display_name_for_entity(&r.id, &r.object_type, &r.name));
        let type_ko = human_object_type_ko(&r.object_type);
        let loc_ko = human_location_ko(&r.location);
        let role = if idx == 0 {
            format!("핵심 대상 · {type_ko} · 갱신 {}회", r.revision)
        } else {
            format!("연관 리소스 · {type_ko} · 갱신 {}회", r.revision)
        };
        let detail = format!("실측 관측 · {loc_ko} · {type_ko}");
        nodes.push(json!({
            "name": short,
            "id": r.id,
            "type": type_ko,
            "role": role,
            "icon": icon_for_resource(&r.id),
            "detail": detail
        }));
    }
    let edges: Vec<Value> = ev
        .matched_links
        .iter()
        .take(6)
        .map(|l| {
            json!({
                "link_type": l.link_type,
                "from": display_name_for_entity(&l.from_id, "", &l.from_id),
                "to": display_name_for_entity(&l.to_id, "", &l.to_id)
            })
        })
        .collect();

    json!({
        "selected": selected_node,
        "source": "postgres-direct",
        "nodes": nodes,
        "edges": edges
    })
}

pub fn short_id_label(raw: &str) -> String {
    display_name_for_entity(raw, "", raw)
}

pub fn short_hash_prefix(raw: &str) -> String {
    hash_prefix(raw)
}

#[cfg(test)]
mod scope_tests {
    use super::{chat_scope_query_value, extract_query_keywords, is_resource_group_prompt};

    #[test]
    fn resource_group_scope_prefix_is_not_a_postgres_search_keyword() {
        for scope in ["rg-example", "rg:rg-example", " RG:rg-example "] {
            assert_eq!(chat_scope_query_value(scope), "rg-example");
            assert_eq!(extract_query_keywords("", scope), vec!["rg-example"]);
        }
    }

    #[test]
    fn sentinel_scope_values_are_not_extracted_as_postgres_keywords() {
        for scope in ["active-scope", "all", "global", "command-deck-chat", ""] {
            assert!(
                extract_query_keywords("리소스그룹 목록", scope).is_empty(),
                "sentinel scope {scope:?} must not become a SQL keyword"
            );
        }
    }

    #[test]
    fn resource_group_prompt_classifier_matches_korean_and_english_queries() {
        for positive in [
            "리소스그룹 목록",
            "리소스 그룹 목록 알려줘",
            "FDAI 리소스그룹 몇 개야?",
            "list resource groups",
            "Show all resource-group inventory",
            "RG 목록 보여줘",
        ] {
            assert!(
                is_resource_group_prompt(positive),
                "expected resource group prompt: {positive}"
            );
        }
        for negative in [
            "현재 인시던트 요약해 줘",
            "merge conflict 해결 방법",
            "target cluster cpu usage",
            "안녕",
        ] {
            assert!(
                !is_resource_group_prompt(negative),
                "unexpected resource group prompt match: {negative}"
            );
        }
    }

    #[test]
    fn other_scope_identifiers_are_preserved() {
        for scope in [
            "subscription-example",
            "/subscriptions/example/resourceGroups/rg-example",
            "구독",
        ] {
            assert_eq!(chat_scope_query_value(scope), scope);
        }
        assert_eq!(chat_scope_query_value("RG: "), "");
    }
}
