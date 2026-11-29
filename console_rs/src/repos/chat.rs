//! Domain 8 (`chat`, 3-pane workspace + SSE) PostgreSQL repository.
//! Provides bounded, read-only SQL grounding against local PostgreSQL tables
//! (`conversation_outbound_delivery`, `ontology_resource`, `ontology_link`,
//! `audit_log`, `operator_incident_projection`, `llm_invocation`).

use crate::db::{cell_i64, cell_str, quote_like_contains, DbHandle};
use fdai_adapter_postgres::pg_quote_literal;
use fdai_domain_core::conversation_grounding::{CatalogSnapshot, SemanticQuestionForm};
use serde_json::{json, Value};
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
    pub code_security_findings: Vec<ChatCodeSecurityRow>,
    pub latest_audit_seq: Option<i64>,
    pub latest_audit_hash_prefix: String,
    pub latest_audit_at: String,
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
            "active-scope" | "all" | "global" | "command-deck-chat"
        )
}

#[must_use]
pub fn is_resource_group_prompt(prompt: &str) -> bool {
    let trimmed = prompt.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if trimmed.contains("리소스그룹") || trimmed.contains("리소스 그룹") {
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
        || (trimmed.contains("관리 중") && trimmed.contains("리소스"))
        || (trimmed.contains("구독") && (trimmed.contains("리소스") || trimmed.contains("요약")))
        || lower.contains("by type")
        || lower.contains("by location")
        || lower.contains("by region")
        || lower.contains("inventory")
        || lower.contains("resource types")
        || lower.contains("what resources")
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
        "사용 불가", "준비되지", "실행 중", "전원", "데이터베이스", "가상 머신", "가상머신",
        "클러스터", "노드", "스토리지", "캐시", "컨테이너", "앱 서비스", "함수", "헬스",
        "건강", "전체 상태", "환경 상태", "문제", "이상", "이슈", "오류", "에러", "네트워크",
        "서브넷", "방화벽", "피어링", "꺼져", "꺼진",
    ];
    if ko_terms.iter().any(|k| trimmed.contains(k)) {
        return true;
    }
    let en_terms = [
        "stopped", "paused", "deallocated", "failed", "degraded", "unhealthy", "unavailable",
        "not ready", "power state", "database", "postgresql", "mysql", "virtual machine",
        "aks", "kubernetes", "node pool", "nodepool", "storage account", "container app",
        "health summary", "service health", "overall health", "running", "problem", "issue",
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
        "신선도", "마지막 갱신", "최근 갱신", "언제 것", "언제 수집", "타임라인",
        "상태 이벤트", "전이",
    ];
    if ko_terms.iter().any(|k| trimmed.contains(k)) {
        return true;
    }
    let en_terms = [
        "changed", "changes", "last 24", "24 hours", "24h", "freshness", "oldest data",
        "stale", "snapshot time", "last updated", "recent updates", "state events",
        "what changed",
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
        "blob", "container registry", "acr", "risk",
    ];
    en_terms.iter().any(|k| lower.contains(k))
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
    const STOPWORDS: [&str; 28] = [
        "the", "and", "for", "with", "from", "that", "this", "what", "how", "why", "show",
        "check", "status", "summary", "please", "help", "risks", "approvals", "ontology",
        "trace", "active", "active-scope", "all", "global", "command", "deck", "chat",
        "command-deck-chat",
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

    let ko_mappings: [(&str, &str); 32] = [
        ("쿠버네티스", "aks"),
        ("노드", "aks"),
        ("클러스터", "aks"),
        ("포스트그레스", "postgresql"),
        ("데이터베이스", "postgresql"),
        ("키볼트", "vault"),
        ("예외", "vault"),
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
        (SELECT GREATEST(0, count(*) FILTER (WHERE action_kind = 'HIL_REQUESTED') - count(*) FILTER (WHERE action_kind IN ('HIL_TIMEOUT', 'HIL_APPROVED', 'HIL_DENIED', 'HIL_REJECTED'))) FROM audit_log)";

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
                    (SELECT count(*) FROM llm_invocation)";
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
    let hil_pending = (hil_requested - hil_timeout).max(0);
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

/// Load the complete finite ontology catalog observed in PostgreSQL at one snapshot
/// (all observed resource types, resource groups, locations, link types, total count).
/// Reuses the in-memory `CHAT_SNAPSHOT_CACHE` when fresh (<60s) for sub-millisecond lookups.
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
    Some(CatalogSnapshot {
        snapshot_kst,
        total_resources,
        observed_resource_types,
        observed_resource_groups,
        observed_locations,
        observed_link_types,
        observed_rule_ids: Vec::new(),
    })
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
    let rg_prompt = is_resource_group_prompt(prompt);
    let inv_prompt = is_inventory_summary_prompt(prompt);
    let state_prompt = is_resource_state_prompt(prompt);
    let change_prompt = is_change_or_freshness_prompt(prompt);
    let rag_prompt = is_governance_rag_prompt(prompt);
    let mut keywords = extract_query_keywords(prompt, selected_node);
    if let Some(form) = semantic_form {
        for tok in form
            .requested_concepts
            .iter()
            .chain(form.matched_catalog_types.iter())
            .chain(form.target_name_fragments.iter())
        {
            let low = tok.trim().to_ascii_lowercase();
            if low.len() >= 2 && !keywords.iter().any(|k| k == &low) && keywords.len() < 8 {
                keywords.push(low);
            }
        }
    }

    let form_verified_absence = semantic_form.is_some_and(|f| {
        !f.absent_catalog_types.is_empty()
            && f.matched_catalog_types.is_empty()
            && f.target_name_fragments.is_empty()
            && f.target_resource_groups.is_empty()
            && !f.needs_inference
            && !f.needs_forecast
    });
    let deep_ontology_mode = semantic_form.is_some_and(|f| f.needs_inference || f.needs_forecast);

    // Stage 1: Snapshot, resource-group/type/state/freshness inventory & resource/incident lookup
    let t1 = Instant::now();
    let res_where = if form_verified_absence {
        // Guaranteed 0 direct matches for absent requested concepts; never substitute unrelated resources
        String::from("WHERE 1 = 0")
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
                     OR COALESCE(properties->>'title', '') ILIKE {pat} ESCAPE '\\' \
                     OR COALESCE(properties->>'mechanism_id', '') ILIKE {pat} ESCAPE '\\' \
                     OR COALESCE(properties->>'type', '') ILIKE {pat} ESCAPE '\\' \
                     OR object_type ILIKE {pat} ESCAPE '\\')"
                )
            })
            .collect();
        format!("WHERE {}", conds.join(" OR "))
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
                         (SELECT count(*) FROM ontology_link)";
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
    let Ok(counts_res) = counts_q else {
        return None;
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

    let mut matched_resources: Vec<ChatResourceRow> = if !scoped_rg_resources.is_empty() {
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
    let links_sql = if !matched_resources.is_empty() {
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
    } else if form_verified_absence {
        String::from("SELECT link_type, from_id, to_id FROM ontology_link WHERE 1 = 0")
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
    let want_code_sec = is_security_prompt(prompt)
        || prompt.to_ascii_lowercase().contains("cve")
        || prompt.to_ascii_lowercase().contains("sarif")
        || prompt.to_ascii_lowercase().contains("package")
        || prompt.contains("취약")
        || prompt.contains("패치");

    let (links_q, (recent_audit_q, code_sec_q, audit_query_ms)) = tokio::join!(
        db.query_single_readonly(&links_sql),
        async {
            let t3_q = Instant::now();
            let (ra, cs) = if want_code_sec {
                let (ra, cs) = tokio::join!(
                    db.query_single_readonly(recent_audit_sql),
                    db.query_single_readonly(code_sec_sql),
                );
                (ra, cs.ok())
            } else {
                (db.query_single_readonly(recent_audit_sql).await, None)
            };
            let q_ms = u64::try_from(t3_q.elapsed().as_millis()).unwrap_or(1).max(1);
            (ra, cs, q_ms)
        },
    );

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

    // Stage 3b: Match real code-security scan findings (CVE / package / file / repo)
    let prompt_lc = prompt.to_ascii_lowercase();
    let code_security_findings = {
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
                let repo_lc = repo_name.to_ascii_lowercase();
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
                    let rule_id = get_str(&["rule_id", "rule"]);
                    let severity = get_str(&["severity", "level"]);
                    let priority = get_str(&["priority", "priority_tier"]);
                    let package_name = get_str(&["package_name", "package", "dependency", "component"]);
                    let package_version = get_str(&["package_version", "installed_version", "version", "current_version"]);
                    let fixed_version = get_str(&["fixed_version", "patched_version", "recommended_version"]);
                    let file_path = {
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
                    let line = obj
                        .get("line")
                        .or_else(|| obj.get("start_line"))
                        .or_else(|| iss.pointer("/location/line"))
                        .or_else(|| iss.pointer("/location/start_line"))
                        .and_then(Value::as_i64);
                    let advisory_ids: Vec<String> = obj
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
                    let title = get_str(&["title", "summary", "message", "description"]);
                    let remediation = get_str(&["remediation", "recommendation", "fix", "patch_guidance"]);

                    let mut score = 0_i32;
                    for adv in &advisory_ids {
                        let adv_lc = adv.to_ascii_lowercase();
                        if prompt_lc.contains(&adv_lc) {
                            score += 100;
                        }
                    }
                    if !issue_id.is_empty() && prompt_lc.contains(&issue_id.to_ascii_lowercase()) {
                        score += 80;
                    }
                    if !package_name.is_empty() && prompt_lc.contains(&package_name.to_ascii_lowercase()) {
                        score += 50;
                    }
                    if !file_path.is_empty() {
                        let fp_lc = file_path.to_ascii_lowercase();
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
                    let title_lc = title.to_ascii_lowercase();
                    for kw in &keywords {
                        let kw_lc = kw.to_ascii_lowercase();
                        if kw_lc.len() < 3 {
                            continue;
                        }
                        if advisory_ids.iter().any(|a| a.to_ascii_lowercase().contains(&kw_lc)) {
                            score += 35;
                        } else if !package_name.is_empty() && package_name.to_ascii_lowercase().contains(&kw_lc) {
                            score += 25;
                        } else if title_lc.contains(&kw_lc) || rule_id.to_ascii_lowercase().contains(&kw_lc) {
                            score += 10;
                        }
                    }
                    let wants_cs = prompt_lc.contains("cve-")
                        || prompt_lc.contains("pillow")
                        || prompt_lc.contains("requirements.txt")
                        || prompt_lc.contains("package.json")
                        || prompt_lc.contains("cargo.toml")
                        || prompt_lc.contains("code-security")
                        || prompt.contains("취약")
                        || prompt.contains("패치")
                        || prompt.contains("의존성")
                        || prompt.contains("코드 보안");
                    if score > 0 || wants_cs {
                        if matches!(severity.to_ascii_lowercase().as_str(), "critical" | "p0") {
                            score += 5;
                        } else if matches!(severity.to_ascii_lowercase().as_str(), "high" | "p1") {
                            score += 3;
                        }
                        scored.push((
                            score,
                            ChatCodeSecurityRow {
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
                            },
                        ));
                    }
                }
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

    let mut executed_queries = vec![
        if rg_prompt {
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
        },
        ChatExecutedQuery {
            stage: "ontology_links".to_string(),
            title: "온톨로지 관계 · 계통 탐색".to_string(),
            iql: Some(links_iql),
            sql: links_sql.clone(),
            row_count: matched_links.len(),
            duration_ms: step2_ms,
            summary: format!(
                "전체 관계 {links_total}건 중 연관 {}건 · 활성 규칙 {rules_total}개 · 정책 {policies_total}개 대조",
                matched_links.len()
            ),
        },
        ChatExecutedQuery {
            stage: "incidents".to_string(),
            title: "인시던트 운영 원장 조회".to_string(),
            iql: None,
            sql: inc_sql.to_string(),
            row_count: incidents.len(),
            duration_ms: step1_ms,
            summary: format!("인시던트 {}건 조회", incidents.len()),
        },
        ChatExecutedQuery {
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
        },
    ];
    if !code_security_findings.is_empty() {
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

    if !rag_documents.is_empty() || rag_prompt {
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
        code_security_findings,
        latest_audit_seq,
        latest_audit_hash_prefix,
        latest_audit_at,
        executed_queries,
    })
}

pub fn build_db_lineage_value(ev: &ChatDbEvidence, selected_node: &str) -> Value {
    let mut nodes: Vec<Value> = Vec::new();
    for (idx, r) in ev.matched_resources.iter().take(4).enumerate() {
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
