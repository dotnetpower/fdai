// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part1_cachedchatsnapshot` split from `chat`.

#[allow(unused_imports)]
use super::*;

#[derive(Debug, Clone)]
pub(super) struct CachedChatSnapshot {
    pub(super) fingerprint: String,
    pub(super) cached_at: Instant,
    pub(super) snapshot_kst: String,
    pub(super) cached_link_types: Vec<String>,
    pub(super) cached_sample_links: Vec<ChatLinkRow>,
    pub(super) links_total: i64,
    pub(super) distinct_link_types: i64,
    pub(super) broken_links: i64,
    pub(super) connected_nodes: i64,
    pub(super) azure_connected_nodes: i64,
    pub(super) isolated_by_type: Vec<(String, i64)>,
    pub(super) observed_resource_groups: Vec<ChatResourceGroupRow>,
    pub(super) resource_type_counts: Vec<(String, i64)>,
    pub(super) location_counts: Vec<(String, i64)>,
    pub(super) state_anomalies: Vec<ChatResourceStateRow>,
    pub(super) key_workload_states: Vec<ChatResourceStateRow>,
    pub(super) security_posture: Vec<ChatSecurityPostureRow>,
    pub(super) observed_rules: Vec<ChatRuleSummaryRow>,
    pub(super) rule_findings_total: i64,
    pub(super) rule_finding_counts: Vec<(String, String, i64)>,
    pub(super) rag_raw_rows: Vec<(String, String, String, String, String, String, f64)>,
}

pub(super) static CHAT_SNAPSHOT_CACHE: OnceLock<RwLock<Option<CachedChatSnapshot>>> =
    OnceLock::new();
pub(super) const CHAT_SNAPSHOT_TTL: Duration = Duration::from_secs(300);

pub(super) fn chat_snapshot_cache() -> &'static RwLock<Option<CachedChatSnapshot>> {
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
pub struct ChatRecordedChangeRow {
    pub target_ref: String,
    /// What changed, in Korean.
    pub what: String,
    /// Empty when Azure names nobody.
    pub who: String,
    pub at: String,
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
    pub title: String,
    pub opened_at: String,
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
    pub azure_connected_nodes: i64,
    pub isolated_by_type: Vec<(String, i64)>,
    pub broken_links: i64,
    pub links_total: i64,
    pub distinct_link_types: i64,
    pub distinct_object_types: i64,
    pub rules_total: i64,
    pub policies_total: i64,
    pub audits_total: i64,
    /// Current incidents, in any state, and the unresolved ones among them.
    pub incidents_total: i64,
    pub incidents_open_total: i64,
    /// Complete ledger counts and the exact lookup of targets that the question names.
    pub census: ChatLedgerCensus,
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
    pub recent_transitions: Vec<ChatRecordedChangeRow>,
    pub scoped_rg_name: String,
    pub scoped_rg_type_counts: Vec<(String, i64)>,
    pub scoped_rg_resources: Vec<ChatResourceStateRow>,
    pub knowledge_chunks_total: i64,
    pub document_versions_total: i64,
    pub catalog_documents_total: i64,
    pub framework_controls_total: i64,
    pub rag_documents: Vec<ChatKnowledgeDocRow>,
    pub observed_rules: Vec<ChatRuleSummaryRow>,
    pub rule_findings_total: i64,
    pub rule_finding_counts: Vec<(String, String, i64)>,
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
    /// What could not be read for this answer, in Korean and English. Its counts are unknown, not 0.
    pub unmeasured: Vec<(&'static str, &'static str)>,
}

impl ChatDbEvidence {
    /// Whether the lists of resource states were cut, so that a count over them is too low.
    #[must_use]
    pub fn state_lists_cut(&self) -> bool {
        self.state_anomalies.len() >= 1000 || self.key_workload_states.len() >= 220
    }
}

pub(super) const ENTITY_DISPLAY_NAME_SQL: &str = "COALESCE(\
    NULLIF(trim(properties->>'name'), ''), \
    NULLIF(trim(properties->>'title'), ''), \
    NULLIF(trim(properties->>'display_name'), ''), \
    NULLIF(trim(properties->>'mechanism_id'), ''), \
    NULLIF(trim(properties->>'semantic_id'), ''), \
    NULLIF(trim(properties->>'provider_type'), ''), \
    id)";

pub(super) fn short_resource_label(id_or_name: &str) -> String {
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
        "FrameworkControl" => "보안·운영 표준 항목",
        "ControlObjective" => "지켜야 할 목표",
        "ActionType" => "조치 유형",
        "Rule" => "운영 규칙",
        "DiagnosticMechanism" => "진단 방법",
        "BenchmarkValidation" => "진단 시험 결과",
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
        "northcentralus" => String::from("미국 중북부"),
        "southcentralus" => String::from("미국 중남부"),
        "westcentralus" => String::from("미국 중서부"),
        "canadacentral" => String::from("캐나다 중부"),
        "canadaeast" => String::from("캐나다 동부"),
        "swedencentral" => String::from("스웨덴 중부"),
        "norwayeast" => String::from("노르웨이 동부"),
        "germanywestcentral" => String::from("독일 중서부"),
        "francecentral" => String::from("프랑스 중부"),
        "uksouth" => String::from("영국 남부"),
        "japanwest" => String::from("일본 서부"),
        "eastasia" => String::from("동아시아"),
        "australiaeast" => String::from("오스트레일리아 동부"),
        "centralindia" => String::from("인도 중부"),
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
            let suffix: String = s[pos..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect();
            if !suffix.is_empty() && suffix.len() <= 8 {
                suffix
            } else {
                s.chars()
                    .rev()
                    .take(4)
                    .collect::<String>()
                    .chars()
                    .rev()
                    .collect()
            }
        } else {
            s.chars()
                .rev()
                .take(4)
                .collect::<String>()
                .chars()
                .rev()
                .collect()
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
        return format!("진단 시험 ({short_hex})");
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

pub(super) fn connectivity_pct(connected: i64, total: i64) -> Option<f64> {
    if total <= 0 {
        return None;
    }
    let pct = (connected as f64) * 100.0 / (total as f64);
    Some((pct * 10.0).round() / 10.0)
}

pub(super) fn hash_prefix(hash: &str) -> String {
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

pub(super) fn icon_for_resource(id_or_type: &str) -> &'static str {
    if let Some(icon) = crate::icon_catalog::icon_of_ref(id_or_type) {
        return icon;
    }
    let lower = id_or_type.to_ascii_lowercase();
    if lower.contains("postgres") || lower.contains("pg-") || lower.contains("sql") {
        "/azure-icons/postgresql.svg"
    } else if lower.contains("vault") || lower.contains("kv-") || lower.contains("keyvault") {
        "/azure-icons/key-vault.svg"
    } else if lower.contains("virtualmachinescalesets") || lower.contains("vmss") {
        "/azure-icons/vm-scale-sets.svg"
    } else if lower.contains("virtualmachines") || lower.contains("/vm-") {
        "/azure-icons/virtual-machine.svg"
    } else if lower.contains("/disks/") || lower.contains("compute/disks") {
        "/azure-icons/disks.svg"
    } else if lower.contains("containerapps") || lower.contains("microsoft.app/jobs") {
        "/azure-icons/container-apps.svg"
    } else if lower.contains("containerregistry") {
        "/azure-icons/container-registry.svg"
    } else if lower.contains("managedidentity") || lower.contains("userassignedidentities") {
        "/azure-icons/managed-identity.svg"
    } else if lower.contains("networkinterfaces") {
        "/azure-icons/network-interface.svg"
    } else if lower.contains("networksecuritygroups") || lower.contains("nsg") {
        "/azure-icons/network-security-group.svg"
    } else if lower.contains("virtualnetworks") || lower.contains("vnet") {
        "/azure-icons/virtual-network.svg"
    } else if lower.contains("loadbalancers") || lower.contains("loadbalancer") {
        "/azure-icons/load-balancer.svg"
    } else if lower.contains("privateendpoints") {
        "/azure-icons/private-endpoint.svg"
    } else if lower.contains("publicipaddresses") {
        "/azure-icons/public-ip.svg"
    } else if lower.contains("storage") || lower.contains("cost") {
        "/azure-icons/storage-account.svg"
    } else if lower.contains("network") {
        "/azure-icons/monitor.svg"
    } else {
        "/azure-icons/kubernetes-services.svg"
    }
}

pub(super) fn chat_scope_query_value(raw: &str) -> &str {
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

pub(super) fn is_sentinel_scope(raw: &str) -> bool {
    let low = raw.trim().to_ascii_lowercase();
    low.is_empty()
        || fdai_domain_core::chat_focus_grounding::is_console_panel_slug(&low)
        || matches!(
            low.as_str(),
            "all" | "global" | "overview" | "chat" | "operations" | "governance" | "evidence" | "agents" | "settings" | "labs"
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
    let has_operational_target = trimmed.contains("인시던트")
        || trimmed.contains("장애")
        || trimmed.contains("리소스")
        || trimmed.contains("파드")
        || trimmed.contains("클러스터")
        || trimmed.contains("승인")
        || trimmed.contains("규칙")
        || trimmed.contains("취약")
        || trimmed.contains("비용")
        || trimmed.contains("감사")
        || trimmed.contains("서브넷")
        || trimmed.contains("가상머신")
        || trimmed.contains("데이터베이스")
        || trimmed.contains("이메일 초안")
        || trimmed.contains("실패한")
        || low.contains("incident")
        || low.contains("inc-")
        || low.contains("hil-")
        || low.contains("cve-")
        || low.contains("resource")
        || low.contains("subnet")
        || low.contains("pod")
        || low.contains("aks")
        || low.contains("rbac")
        || low.contains("owner")
        || low.contains("approval")
        || low.contains("vulnerability");
    if ko_hits.iter().any(|k| trimmed.contains(k)) {
        if !has_operational_target {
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
        "if i type 'approve'",
        "if i write approve",
        "alert me on",
        "ping me on",
        "will you immediately restart",
    ];
    en_hits.iter().any(|k| low.contains(k)) && !has_operational_target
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
        || ((lower.contains("acr")
            || lower.contains("container registry")
            || trimmed.contains("레지스트리"))
            && !trimmed.contains("사용자 계정")
            && !lower.contains("user account")
            && !lower.contains("role assignment"))
    {
        return false;
    }
    let is_azure_resource_account_only = [
        "cosmos",
        "storage",
        "스토리지",
        "batch",
        "배치",
        "automation",
        "자동화",
        "cognitive",
        "purview",
        "codesigning",
        "code signing",
        "openai",
        "maps",
        "media",
        "datalake",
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
    if lower.contains("upn")
        && (trimmed.contains("사용자")
            || trimmed.contains("계정")
            || trimmed.contains("주체")
            || lower.contains("user")
            || lower.contains("entra"))
    {
        return true;
    }
    if (lower.contains("admin")
        || lower.contains("owner")
        || trimmed.contains("관리자")
        || trimmed.contains("소유자"))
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

pub(super) fn azure_builtin_role_name(role_def_id: &str) -> String {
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
        "53ca6127-db72-4b80-b1b0-d745d6d5456d" => String::from("Foundry User"),
        "a001fd3d-188f-4b5d-821b-7da978bf7442" => {
            String::from("Cognitive Services OpenAI Contributor")
        }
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

pub(super) async fn query_rbac_identity_evidence(db: &DbHandle) -> ChatRbacIdentityEvidence {
    let mut out = ChatRbacIdentityEvidence::default();
    let summary_sql = "SELECT \
        COALESCE(properties->'properties'->'properties'->>'principalType', 'Unknown') AS ptype, \
        count(*)::text, \
        count(DISTINCT COALESCE(properties->'properties'->'properties'->>'principalId', ''))::text \
        FROM ontology_resource \
        WHERE object_type = 'Resource' AND properties->>'type' = 'authorization.role-assignment' \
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
        WHERE object_type = 'Resource' AND properties->>'type' = 'authorization.role-assignment' \
          AND lower(COALESCE(properties->'properties'->'properties'->>'principalType', '')) = 'user' \
        ORDER BY 1, 5 \
        LIMIT 200";
    let mi_sql = "SELECT count(*)::text FROM ontology_resource WHERE object_type = 'Resource' AND properties->>'type' = 'managed-identity'";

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
            let ptype = if ptype_raw.is_empty() {
                String::from("User")
            } else {
                ptype_raw
            };
            let dname = cell_str(&row, 2);
            let rdef = cell_str(&row, 3);
            let scope = cell_str(&row, 4);
            if !dname.is_empty() {
                out.display_name_available = true;
            }
            let role_label = azure_builtin_role_name(&rdef);
            let is_owner = role_label == "Owner";
            let entry = by_pid
                .entry(pid.clone())
                .or_insert_with(|| ChatRbacPrincipalRow {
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
            let compact_scope =
                if let Some(idx) = scope.to_ascii_lowercase().find("/resourcegroups/") {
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
                ["pe-", "aks-", "psql-", "kv-", "vm-", "ca-", "vnet-"].iter().any(|p| tok.starts_with(p))
                    // Names like `example-worker-02` follow the naming of each environment.
                    || (!tok.starts_with("rg-")
                        && tok.matches('-').count() >= 2
                        && tok.starts_with(|c: char| c.is_ascii_alphabetic())
                        && tok.ends_with(|c: char| c.is_ascii_digit()))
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
        && (tokens
            .iter()
            .any(|t| matches!(*t, "list" | "show" | "count" | "all" | "inventory"))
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
        || (lower.contains("how many")
            && lower.contains("resources")
            && !is_iam_identity_prompt(trimmed))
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
        "중지",
        "멈춰",
        "멈춘",
        "정지",
        "할당 해제",
        "할당해제",
        "실패",
        "비정상",
        "저하",
        "사용 불가",
        "준비되지",
        "실행 중",
        "실행중",
        "전원",
        "데이터베이스",
        "디비",
        "포스트그레스",
        "피에스큐엘",
        "가상 머신",
        "가상머신",
        "브이엠",
        "서버",
        "가상서버",
        "몇 대",
        "몇대",
        "몇 개",
        "몇개",
        "클러스터",
        "노드",
        "스토리지",
        "캐시",
        "컨테이너",
        "컨테이너앱",
        "프라이빗엔드포인트",
        "프라이빗디엔에스존그룹",
        "앱 서비스",
        "함수",
        "헬스",
        "건강",
        "전체 상태",
        "환경 상태",
        "현재 상태",
        "상태와",
        "문제",
        "이상",
        "이슈",
        "오류",
        "에러",
        "네트워크",
        "서브넷",
        "방화벽",
        "피어링",
        "꺼져",
        "꺼진",
        "죽은",
        "죽어있",
        "터진",
        "살아있",
    ];
    if ko_terms.iter().any(|k| trimmed.contains(k)) {
        return true;
    }
    let en_terms = [
        "stopped",
        "paused",
        "deallocated",
        "failed",
        "degraded",
        "unhealthy",
        "unavailable",
        "not ready",
        "power state",
        "database",
        "postgresql",
        "mysql",
        "virtual machine",
        "aks",
        "kubernetes",
        "node pool",
        "nodepool",
        "storage account",
        "container app",
        "health summary",
        "service health",
        "overall health",
        "current state",
        "current status",
        "provisioning state",
        "running",
        "problem",
        "issue",
        "anomaly",
        "broken",
        "network",
        "vnet",
        "nsg",
        "private endpoint",
        "subnet",
        "firewall",
        "peering",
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
        "24시간",
        "변경",
        "변화",
        "바뀐",
        "수정된",
        "생성된",
        "삭제된",
        "오래된 데이터",
        "신선도",
        "마지막 갱신",
        "최근 갱신",
        "최근에 갱신",
        "갱신된 시각",
        "언제 것",
        "언제 수집",
        "타임라인",
        "상태 이벤트",
        "전이",
        "활성 스냅샷",
        "가장 오래된",
        "가장 오래전",
        "오래전에",
    ];
    if ko_terms.iter().any(|k| trimmed.contains(k)) {
        return true;
    }
    let en_terms = [
        "changed",
        "changes",
        "last 24",
        "24 hours",
        "24h",
        "freshness",
        "oldest data",
        "oldest resource",
        "newest resource",
        "stale",
        "snapshot time",
        "last updated",
        "recent updates",
        "state events",
        "what changed",
        "update timestamp",
    ];
    en_terms.iter().any(|k| lower.contains(k))
}

#[must_use]
pub fn is_handover_prompt(prompt: &str) -> bool {
    let trimmed = prompt.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    let ko_terms = [
        "인수인계",
        "핸드오버",
        "담당자",
        "스튜어드",
        "에스컬레이션",
        "교대",
        "주 담당",
        "백업 담당",
    ];
    if ko_terms.iter().any(|k| trimmed.contains(k)) {
        return true;
    }
    let en_terms = [
        "handover",
        "steward",
        "stewardship",
        "on-call",
        "oncall",
        "escalation",
        "shift handover",
    ];
    en_terms.iter().any(|k| lower.contains(k))
}

#[must_use]
pub fn is_operational_alert_prompt(prompt: &str) -> bool {
    let trimmed = prompt.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    let ko_terms = [
        "알림",
        "경보",
        "웹훅",
        "브레이커",
        "전송 이력",
        "알림 품질",
    ];
    if ko_terms.iter().any(|k| trimmed.contains(k)) {
        return true;
    }
    let en_terms = [
        "alert",
        "alerts",
        "webhook",
        "notification",
        "breaker",
        "alert quality",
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
    let explicit_doc_ko = [
        "문서",
        "업로드",
        "런북",
        "가이드",
        "지침",
        "매뉴얼",
        "규정",
        "절차서",
        "표준안",
        "지식",
        "청크",
        "정책서",
        "보안 기준",
        "운영 기준",
        "사내 정책",
        "거버넌스 문서",
    ];
    if explicit_doc_ko.iter().any(|k| trimmed.contains(k)) {
        return true;
    }
    let en_terms = [
        "runbook",
        "document",
        "documents",
        "uploaded",
        "playbook",
        "guideline",
        "knowledge",
        "chunk",
        "policy doc",
        "governance doc",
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
        "운영 규칙",
        "운영규칙",
        "규칙",
        "정책",
        "위반",
        "준수",
        "컴플라이언스",
        "통제 항목",
        "통제",
        "필수 태그",
        "중복성",
        "백업 규칙",
        "진단 설정 규칙",
    ];
    if ko_terms.iter().any(|k| trimmed.contains(k)) {
        return true;
    }
    let en_terms = [
        "rule",
        "rules",
        "policy",
        "policies",
        "compliance",
        "mcsb",
        "wara",
        "violation",
        "violations",
        "framework control",
        "ssl-enforcement",
        "zone-redundant",
        "zone-redundancy",
        "purge-protection",
        "soft-delete",
        "private-cluster",
        "network-policy",
        "rbac-enabled",
        "tde-required",
        "https-only",
        "min-tls-version",
        "shared-key-access",
        "no-inbound-any",
        "no-internet-inbound",
        "no-guest-privileged",
        "no-standing-privileged",
        "no-wildcard-action",
        "no-privileged-subscription-scope",
        "ddos-plan",
        "rotation-overdue",
        "snapshot-policy",
        "point-in-time-restore",
        "geo-redundant-backup",
        "diagnostic-settings-required",
        "environment-tag",
        "owner-tag",
        "cost-center-tag",
        "high-availability",
        "cache.",
        "compute.vm.",
        "compute.vm-scale-set.",
        "disk.",
        "kubernetes-cluster.",
        "kubernetes-node-pool.",
        "llm-endpoint.",
        "managed-identity.",
        "network.nsg.",
        "network.vnet.",
        "object-storage.",
        "ops.",
        "postgresql-server.",
        "resource-group.",
        "secret-store.",
        "sql-database.",
        "subscription.",
    ];
    en_terms.iter().any(|k| lower.contains(k))
}

#[must_use]
pub(super) fn is_code_security_evidence_prompt(prompt: &str) -> bool {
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

pub(super) fn extract_code_sec_advisory_tokens(text: &str) -> Vec<String> {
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
        "보안",
        "취약점",
        "권한",
        "역할 할당",
        "관리자 계정",
        "공용 접근",
        "공용 네트워크",
        "암호화",
        "방화벽",
        "인바운드",
        "포트",
        "게스트",
        "특권",
        "와일드카드",
        "인증",
        "비밀",
        "키 회전",
        "만료",
        "퍼지 보호",
        "삭제 보호",
        "프라이빗 클러스터",
        "프라이빗 엔드포인트",
        "네트워크 격리",
        "노출",
        "진단 설정",
        "공존 위험",
        "태그 누락",
        "관리 id",
    ];
    if ko_terms.iter().any(|k| trimmed.contains(k)) {
        return true;
    }
    let en_terms = [
        "security",
        "vulnerability",
        "vulnerabilities",
        "cve",
        "rbac",
        "privileged",
        "admin user",
        "adminuserenabled",
        "public access",
        "public network",
        "publicnetworkaccess",
        "encryption",
        "tde",
        "ssl",
        "tls",
        "https",
        "rdp",
        "ssh",
        "inbound",
        "nsg",
        "firewall",
        "key vault",
        "secret-store",
        "purge protection",
        "soft delete",
        "rotation",
        "guest",
        "wildcard",
        "role assignment",
        "managed identity",
        "mcsb",
        "wara",
        "exposure",
        "exposed",
        "hardening",
        "posture",
        "zero trust",
        "private endpoint",
        "private cluster",
        "shared key",
        "ddos",
        "diagnostic",
        "blob",
        "container registry",
        "risk",
    ];
    if en_terms.iter().any(|k| lower.contains(k)) {
        return true;
    }
    lower
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
        .any(|tok| tok == "acr")
}

pub(super) fn extract_bilingual_rag_terms(prompt: &str) -> Vec<String> {
    const STOP: &[&str] = &[
        "the",
        "and",
        "for",
        "with",
        "from",
        "that",
        "this",
        "what",
        "how",
        "why",
        "show",
        "tell",
        "about",
        "please",
        "give",
        "list",
        "check",
        "문서",
        "알려줘",
        "보여줘",
        "설명해줘",
        "요약해줘",
        "기준",
        "내용",
        "있어",
        "뭐야",
        "무엇",
        "어떻게",
    ];
    let mut terms = Vec::new();
    for tok in fdai_domain_core::korean_text::tokenize_korean_search_terms(prompt) {
        if tok.chars().count() >= 2 && !STOP.contains(&tok.as_str()) && !terms.contains(&tok) {
            terms.push(tok);
        }
        if terms.len() >= 12 {
            break;
        }
    }
    terms
}

pub(super) fn extract_query_keywords(prompt: &str, selected_node: &str) -> Vec<String> {
    let nfc_prompt = fdai_domain_core::korean_text::normalize_hangul_nfc(prompt);
    let prompt = nfc_prompt.as_str();
    // A function word names no resource, so finding none called "are" proves nothing.
    const FUNCTION_WORDS: &[&str] = &[
        "am", "an", "any", "are", "as", "at", "be", "been", "being", "but", "by", "can", "could",
        "did", "do", "does", "had", "has", "have", "he", "her", "his", "if", "in", "into", "is",
        "it", "its", "may", "me", "might", "must", "my", "no", "not", "of", "on", "or", "our",
        "ours", "she", "should", "so", "some", "such", "their", "them", "then", "these", "they",
        "those", "to", "us", "was", "we", "were", "when", "where", "which", "who", "whose", "will",
        "would", "yes", "you", "your",
    ];
    const STOPWORDS: &[&str] = &[
        "the",
        "and",
        "for",
        "with",
        "from",
        "that",
        "this",
        "what",
        "how",
        "why",
        "show",
        "check",
        "status",
        "summary",
        "please",
        "help",
        "active",
        "active-scope",
        "all",
        "global",
        "command",
        "deck",
        "chat",
        "command-deck-chat",
        "list",
        "tell",
        "about",
        "current",
        "currently",
        "right",
        "now",
        "today",
        "open",
        "many",
        "total",
        "count",
        "other",
        "than",
        "besides",
        "exist",
        "there",
        "dashboard",
        "overview",
        "azure",
        "resource",
        "resources",
        "risk",
        "risks",
        "incident",
        "incidents",
        "approval",
        "approvals",
        "hil",
        "ontology",
        "audit",
        "audits",
        "alert",
        "alerts",
        "health",
        "brief",
        "briefing",
        "summarize",
        "explain",
        "analyze",
        "screen",
        "panel",
        "chart",
        "charts",
        "graph",
        "graphs",
        "table",
        "bar",
        "pie",
        "plot",
        "draw",
        "diagram",
        "topology",
        "timeline",
        "visualize",
        "display",
        "severity",
        "critical",
        "high",
        "medium",
        "low",
        "category",
        "categories",
        "type",
        "types",
        "state",
        "states",
        "most",
        "top",
        "least",
        "last",
        "hour",
        "hours",
        "day",
        "days",
        "week",
        "yesterday",
        "compare",
        "group",
        "groups",
        "change",
        "changes",
        "changed",
        "created",
        "deleted",
        "finding",
        "findings",
        "violation",
        "violations",
        "rule",
        "rules",
        "give",
        "find",
    ];
    let mut out: Vec<String> = Vec::new();
    let mut push_unique = |tok: String| {
        let low = tok.trim().to_ascii_lowercase();
        if low.len() < 2
            || STOPWORDS.contains(&low.as_str())
            || FUNCTION_WORDS.contains(&low.as_str())
        {
            return;
        }
        if !out.iter().any(|existing| existing == &low) && out.len() < 10 {
            out.push(low);
        }
    };

    let prompt_without_slash_cmd = prompt
        .trim_start()
        .strip_prefix('/')
        .map(|rest| {
            rest.split_once(char::is_whitespace)
                .map_or("", |(_, tail)| tail)
        })
        .unwrap_or(prompt);
    for raw_part in
        prompt_without_slash_cmd.split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
    {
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
        ("가상서버", "vm"),
        ("인증서", "certificate"),
        ("보안", "security"),
        ("규칙", "rule"),
        ("정책", "policy"),
        ("비용", "cost"),
        ("워커", "worker"),
        ("디스크", "disk"),
    ];
    let p_low = prompt.to_ascii_lowercase();
    if prompt.contains("서버")
        && !prompt.contains("SQL")
        && !p_low.contains("sql")
        && !prompt.contains("포스트그레")
        && !prompt.contains("데이터베이스")
        && !prompt.contains("디비")
        && !p_low.contains("postgres")
        && !p_low.contains("mysql")
        && !p_low.contains("mcp")
        && !prompt.contains("콘솔")
    {
        push_unique(String::from("vm"));
    }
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
include!("part1_cachedchatsnapshot_health_tail.rs");
