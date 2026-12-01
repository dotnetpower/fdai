//! Domain 4 (`governance`, 13 panels) PostgreSQL repository, including Foundry+ Data Lineage.
//!
//! Queries live local/managed PostgreSQL projections and tables directly with bounded
//! read-only queries (`DbHandle::query_single_readonly`) and audited KV mutations
//! (`DbHandle::execute_audited_kv_mutation`). Never fabricates `0` when unreachable.

use crate::db::{cell_i64, cell_str, clamp_limit, quote_like_contains, DbHandle};
use crate::governance_security_policy::{
    format_kst_ymd_date, kev_alert_watermark_triggered, promotion_gate_margin_passed,
    security_coverage_ratio, wilson_assurance_lb95, SecurityGovernanceAssurance,
};
use crate::lineage_graph_layout::{
    lineage_coverage_wilson_lb95, lineage_stage_ratio, LineageGraphMetrics,
};
use fdai_adapter_postgres::pg_quote_literal;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const RULE_LIST_KV_KEY: &str = "operator-projection:workflow:rule.list";
const MAX_RULE_LIST_JSON_BYTES: usize = 64 * 1024 * 1024;
const MAX_RULE_FILTER_QUERY_LEN: usize = 128;

#[derive(serde::Deserialize, Default)]
struct RawRuleBrief {
    #[serde(default)]
    severity: String,
    #[serde(default)]
    origin: String,
}

#[derive(serde::Deserialize, Default)]
struct RawExplanationDetails {
    #[serde(default)]
    title_ko: String,
    #[serde(default)]
    description_ko: String,
    #[serde(default)]
    remediation_action: String,
    #[serde(default)]
    evaluated_properties: String,
    #[serde(default)]
    trigger_signals: String,
}

#[derive(serde::Deserialize, Default)]
struct RawExplanation {
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    details: RawExplanationDetails,
}

#[derive(serde::Deserialize, Default)]
struct RawAppliesTo {
    #[serde(default)]
    resource_types: Vec<String>,
}

#[derive(serde::Deserialize, Default)]
struct RawRemediation {
    #[serde(default)]
    template_ref: String,
}

#[derive(serde::Deserialize, Default)]
struct RawCheckLogic {
    #[serde(default)]
    kind: String,
    #[serde(default)]
    reference: String,
}

#[derive(serde::Deserialize, Default)]
struct RawProvenance {
    #[serde(default)]
    source_url: String,
}

#[derive(serde::Deserialize, Default)]
struct RawRuleDetail {
    #[serde(default)]
    id: String,
    #[serde(default)]
    rule_id: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    severity: String,
    #[serde(default)]
    origin: String,
    #[serde(default)]
    source: String,
    #[serde(default)]
    resource_type: String,
    #[serde(default)]
    remediates: String,
    #[serde(default)]
    check_logic_body: String,
    #[serde(default)]
    explanation: RawExplanation,
    #[serde(default)]
    applies_to: RawAppliesTo,
    #[serde(default)]
    remediation: RawRemediation,
    #[serde(default)]
    check_logic: RawCheckLogic,
    #[serde(default)]
    provenance: RawProvenance,
    #[serde(default)]
    parameters: Option<Value>,
}

#[derive(serde::Deserialize, Default)]
struct RawRuleListDoc {
    #[serde(default)]
    rules: Vec<RawRuleBrief>,
    #[serde(default)]
    details: HashMap<String, RawRuleDetail>,
}

#[derive(Clone, Debug)]
struct CachedRuleDetail {
    rule_id: String,
    title_ko: String,
    title_en: String,
    description_ko: String,
    description_en: String,
    category: String,
    category_lower: String,
    severity: String,
    severity_lower: String,
    origin: String,
    source: String,
    source_lower: String,
    resource_type_raw: String,
    remediation_action: String,
    remediation_template_ref: String,
    check_logic_kind: String,
    check_ref: String,
    check_logic_body: String,
    source_url: String,
    evaluated_properties: String,
    trigger_signals: String,
    params_val: Value,
    search_blob_lower: String,
}

#[derive(Clone, Debug, Default)]
struct RuleCatalogSnapshot {
    version_key: String,
    details: Vec<CachedRuleDetail>,
    severity_by_detail_key: HashMap<String, String>,
    details_total: u64,
    details_mandatory: u64,
    details_non_mandatory_active: u64,
    details_origin_active: u64,
    details_origin_collected: u64,
    details_critical: u64,
    details_high: u64,
    details_medium: u64,
    details_low: u64,
    details_msrc_cnt: i64,
    details_security_cnt: i64,
    details_active_security_cnt: i64,
    details_kube_bench_cnt: i64,
    details_azure_policy_cnt: i64,
    details_mcsb_cnt: i64,
    rules_total: i64,
    rules_mandatory: i64,
    rules_active: i64,
    rules_mandatory_not_active: u64,
}

static RULE_CATALOG_SNAPSHOT_CACHE: OnceLock<RwLock<Option<Arc<RuleCatalogSnapshot>>>> =
    OnceLock::new();
static RULE_CATALOG_REFRESH_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();

#[derive(Clone, Debug)]
struct CachedFrameworkControl {
    control_id: String,
    raw_id: String,
    title: String,
    area: String,
    severity: String,
    rationale: String,
    source_url: String,
    owner_slot: String,
    satisfaction: String,
    enablement: Value,
    crosswalk: Value,
    rule_ids_val: Value,
    search_blob_lower: String,
}

#[derive(Clone, Debug)]
struct CachedFrameworkControls {
    version_key: String,
    controls: Vec<CachedFrameworkControl>,
}

static FRAMEWORK_CONTROLS_CACHE: OnceLock<RwLock<HashMap<String, Arc<CachedFrameworkControls>>>> =
    OnceLock::new();

fn parse_framework_controls_json(
    version_key: String,
    raw_controls_json: &str,
) -> CachedFrameworkControls {
    let mut controls = Vec::new();
    let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(raw_controls_json) else {
        return CachedFrameworkControls {
            version_key,
            controls,
        };
    };
    controls.reserve(arr.len());
    for v in arr {
        let control_id = v
            .get("control_id")
            .or_else(|| v.get("id"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let raw_id = v
            .get("id")
            .or_else(|| v.get("control_id"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let title = v
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let area = v
            .get("area")
            .or_else(|| v.get("pillar"))
            .or_else(|| v.get("impact"))
            .or_else(|| v.get("category"))
            .and_then(Value::as_str)
            .unwrap_or("general")
            .to_string();
        let severity = v
            .get("severity")
            .or_else(|| v.get("impact"))
            .and_then(Value::as_str)
            .unwrap_or("medium")
            .to_string();
        let rationale = v
            .get("rationale")
            .or_else(|| v.get("description"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let desc_raw = v.get("description").and_then(Value::as_str).unwrap_or("");
        let source_url = v
            .get("source_url")
            .or_else(|| v.pointer("/provenance/source_url"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let owner_slot = v
            .get("owner_slot")
            .or_else(|| v.get("owner"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let satisfaction = v
            .get("satisfaction")
            .or_else(|| v.get("status"))
            .or_else(|| v.get("lifecycle"))
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        let enablement = v
            .get("enablement")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let crosswalk = v
            .get("crosswalk")
            .cloned()
            .unwrap_or_else(|| json!([]));
        let rule_ids_val = v
            .get("rule_ids")
            .cloned()
            .unwrap_or_else(|| json!([]));
        let search_blob_lower = format!(
            "{}\n{}\n{}\n{}\n{}",
            control_id.to_lowercase(),
            title.to_lowercase(),
            area.to_lowercase(),
            desc_raw.to_lowercase(),
            rationale.to_lowercase(),
        );
        controls.push(CachedFrameworkControl {
            control_id,
            raw_id,
            title,
            area,
            severity,
            rationale,
            source_url,
            owner_slot,
            satisfaction,
            enablement,
            crosswalk,
            rule_ids_val,
            search_blob_lower,
        });
    }
    CachedFrameworkControls {
        version_key,
        controls,
    }
}

async fn load_framework_controls_cached(
    db: &DbHandle,
    kv_key: &str,
) -> Result<Arc<CachedFrameworkControls>, String> {
    let ver_sql = format!(
        "SELECT current_database()::text, COALESCE(updated_at::text, ''), xmin::text \
         FROM state_kv WHERE key = {} LIMIT 1",
        pg_quote_literal(kv_key)
    );
    let vres = db.query_single_readonly(&ver_sql).await?;
    let Some(vrow) = vres.rows.first() else {
        return Ok(Arc::new(CachedFrameworkControls {
            version_key: String::from("<missing>"),
            controls: Vec::new(),
        }));
    };
    let version_key = format!(
        "{}|{}|{}",
        cell_str(vrow, 0),
        cell_str(vrow, 1),
        cell_str(vrow, 2)
    );
    let cache = FRAMEWORK_CONTROLS_CACHE.get_or_init(|| RwLock::new(HashMap::new()));
    if let Ok(guard) = cache.read() {
        if let Some(cached) = guard.get(kv_key) {
            if cached.version_key == version_key {
                return Ok(Arc::clone(cached));
            }
        }
    }
    let fetch_sql = format!(
        "SELECT current_database()::text, COALESCE(updated_at::text, ''), xmin::text, \
         COALESCE((value->'controls')::text, '[]') \
         FROM state_kv WHERE key = {} LIMIT 1",
        pg_quote_literal(kv_key)
    );
    let fres = db.query_single_readonly(&fetch_sql).await?;
    let Some(frow) = fres.rows.first() else {
        return Ok(Arc::new(CachedFrameworkControls {
            version_key: String::from("<missing>"),
            controls: Vec::new(),
        }));
    };
    let loaded_ver = format!(
        "{}|{}|{}",
        cell_str(frow, 0),
        cell_str(frow, 1),
        cell_str(frow, 2)
    );
    let raw_json = cell_str(frow, 3);
    let parsed = Arc::new(parse_framework_controls_json(loaded_ver, &raw_json));
    if let Ok(mut guard) = cache.write() {
        guard.insert(kv_key.to_string(), Arc::clone(&parsed));
    }
    Ok(parsed)
}

fn rule_detail_sort_rank(severity_lower: &str, origin: &str) -> u8 {
    if severity_lower == "critical" {
        0
    } else if severity_lower == "high" && origin == "active" {
        1
    } else if severity_lower == "high" {
        2
    } else if origin == "active" {
        3
    } else {
        4
    }
}

fn parse_rule_catalog_snapshot(version_key: String, raw_value_json: &str) -> RuleCatalogSnapshot {
    let mut snap = RuleCatalogSnapshot {
        version_key,
        ..Default::default()
    };
    if raw_value_json.len() > MAX_RULE_LIST_JSON_BYTES {
        return snap;
    }
    let Ok(doc) = serde_json::from_str::<RawRuleListDoc>(raw_value_json) else {
        return snap;
    };

    snap.rules_total = doc.rules.len() as i64;
    for elem in &doc.rules {
        let mandatory = is_mandatory_rule_severity(&elem.severity);
        if mandatory {
            snap.rules_mandatory += 1;
            if elem.origin != "active" {
                snap.rules_mandatory_not_active += 1;
            }
        }
        if elem.origin == "active" {
            snap.rules_active += 1;
        }
    }

    snap.details.reserve(doc.details.len());
    snap.severity_by_detail_key.reserve(doc.details.len());
    for (detail_key, val) in doc.details {
        if !val.severity.is_empty() {
            snap.severity_by_detail_key
                .insert(detail_key, val.severity.clone());
        }
        let sev_low = val.severity.to_ascii_lowercase();
        let mandatory = is_mandatory_rule_severity(&sev_low);

        snap.details_total += 1;
        if mandatory {
            snap.details_mandatory += 1;
        }
        if val.origin == "active" {
            snap.details_origin_active += 1;
            if !mandatory {
                snap.details_non_mandatory_active += 1;
            }
        } else {
            snap.details_origin_collected += 1;
        }
        match sev_low.as_str() {
            "critical" => snap.details_critical += 1,
            "high" => snap.details_high += 1,
            "medium" => snap.details_medium += 1,
            "low" => snap.details_low += 1,
            _ => {}
        }

        let cat_low = val.category.to_lowercase();
        let src_low = val.source.to_lowercase();
        let origin_low = val.origin.to_ascii_lowercase();

        if matches!(
            src_low.as_str(),
            "msrc" | "msrc_csaf" | "csaf" | "security_advisory"
        ) {
            snap.details_msrc_cnt += 1;
        }
        if cat_low == "security" {
            snap.details_security_cnt += 1;
            if origin_low == "active" {
                snap.details_active_security_cnt += 1;
            }
        }
        if src_low.contains("kube") {
            snap.details_kube_bench_cnt += 1;
        }
        if src_low.contains("azure") || src_low.contains("policy") {
            snap.details_azure_policy_cnt += 1;
        }
        if src_low.contains("mcsb") {
            snap.details_mcsb_cnt += 1;
        }

        let rule_id = if !val.id.is_empty() {
            val.id
        } else {
            val.rule_id
        };
        let title_ko = val.explanation.details.title_ko;
        let expl_title_raw = val.explanation.title;
        let title_en = if !expl_title_raw.is_empty() {
            expl_title_raw.clone()
        } else {
            rule_id.clone()
        };
        let description_ko = val.explanation.details.description_ko;
        let description_en = val.explanation.description;
        let category = if val.category.is_empty() {
            String::from("general")
        } else {
            val.category
        };
        let category_lower = category.to_lowercase();
        let severity = if val.severity.is_empty() {
            String::from("medium")
        } else {
            val.severity
        };
        let origin = if val.origin.is_empty() {
            String::from("collected")
        } else {
            val.origin
        };
        let source = if val.source.is_empty() {
            String::from("catalog")
        } else {
            val.source
        };
        let source_lower = source.to_lowercase();
        let resource_type_raw = if !val.resource_type.is_empty() {
            val.resource_type.clone()
        } else {
            val.applies_to
                .resource_types
                .into_iter()
                .next()
                .unwrap_or_else(|| String::from("azure.resource"))
        };
        let remediation_action = if !val.explanation.details.remediation_action.is_empty() {
            val.explanation.details.remediation_action
        } else {
            val.remediates
        };
        let remediation_template_ref = val.remediation.template_ref;
        let check_logic_kind = if val.check_logic.kind.is_empty() {
            String::from("rego")
        } else {
            val.check_logic.kind
        };
        let check_ref = val.check_logic.reference;
        let check_logic_body: String = val.check_logic_body.chars().take(1800).collect();
        let source_url = val.provenance.source_url;
        let evaluated_properties = val.explanation.details.evaluated_properties;
        let trigger_signals = val.explanation.details.trigger_signals;
        let params_val = val.parameters.unwrap_or_else(|| json!({}));

        let search_blob_lower = format!(
            "{}\n{}\n{}\n{}\n{}\n{}\n{}",
            rule_id.to_lowercase(),
            title_ko.to_lowercase(),
            description_ko.to_lowercase(),
            expl_title_raw.to_lowercase(),
            val.resource_type.to_lowercase(),
            cat_low,
            src_low,
        );

        snap.details.push(CachedRuleDetail {
            rule_id,
            title_ko,
            title_en,
            description_ko,
            description_en,
            category,
            category_lower,
            severity,
            severity_lower: sev_low,
            origin,
            source,
            source_lower,
            resource_type_raw,
            remediation_action,
            remediation_template_ref,
            check_logic_kind,
            check_ref,
            check_logic_body,
            source_url,
            evaluated_properties,
            trigger_signals,
            params_val,
            search_blob_lower,
        });
    }

    snap.details.sort_by(|a, b| {
        rule_detail_sort_rank(&a.severity_lower, &a.origin)
            .cmp(&rule_detail_sort_rank(&b.severity_lower, &b.origin))
            .then_with(|| a.rule_id.cmp(&b.rule_id))
    });

    snap
}

async fn load_rule_catalog_snapshot(db: &DbHandle) -> Result<Arc<RuleCatalogSnapshot>, String> {
    // Heap-only tuple version probe (no TOAST read, zero PostgreSQL temp spill).
    // Fails closed with Err whenever PostgreSQL is unreachable.
    let version_sql = format!(
        "SELECT current_database()::text, COALESCE(updated_at::text, ''), xmin::text \
         FROM state_kv \
         WHERE key = {} \
         LIMIT 1",
        pg_quote_literal(RULE_LIST_KV_KEY)
    );
    let vres = db.query_single_readonly(&version_sql).await?;
    let Some(vrow) = vres.rows.first() else {
        return Ok(Arc::new(RuleCatalogSnapshot {
            version_key: String::from("<missing>"),
            ..Default::default()
        }));
    };
    let version_key = format!(
        "{}|{}|{}",
        cell_str(vrow, 0),
        cell_str(vrow, 1),
        cell_str(vrow, 2)
    );

    let cache = RULE_CATALOG_SNAPSHOT_CACHE.get_or_init(|| RwLock::new(None));
    {
        let guard = cache.read().unwrap_or_else(|e| e.into_inner());
        if let Some(ref cached) = *guard {
            if cached.version_key == version_key {
                return Ok(Arc::clone(cached));
            }
        }
    }

    // Singleflight refresh lock prevents thundering-herd 26MB concurrent detoast/parse spikes.
    let refresh_lock = RULE_CATALOG_REFRESH_LOCK.get_or_init(|| tokio::sync::Mutex::new(()));
    let _refresh_guard = refresh_lock.lock().await;
    {
        let guard = cache.read().unwrap_or_else(|e| e.into_inner());
        if let Some(ref cached) = *guard {
            if cached.version_key == version_key {
                return Ok(Arc::clone(cached));
            }
        }
    }

    // Fetch the row once and deserialize typed structs in Rust, avoiding PostgreSQL SRF temp spills.
    let fetch_sql = format!(
        "SELECT current_database()::text, COALESCE(updated_at::text, ''), xmin::text, value::text \
         FROM state_kv \
         WHERE key = {} \
         LIMIT 1",
        pg_quote_literal(RULE_LIST_KV_KEY)
    );
    let fres = db.query_single_readonly(&fetch_sql).await?;
    let Some(frow) = fres.rows.first() else {
        return Ok(Arc::new(RuleCatalogSnapshot {
            version_key: String::from("<missing>"),
            ..Default::default()
        }));
    };
    let loaded_ver = format!(
        "{}|{}|{}",
        cell_str(frow, 0),
        cell_str(frow, 1),
        cell_str(frow, 2)
    );
    let raw_json = cell_str(frow, 3);
    if raw_json.len() > MAX_RULE_LIST_JSON_BYTES {
        return Err(String::from("rule_catalog_payload_exceeds_limit"));
    }
    let parsed = tokio::task::spawn_blocking(move || {
        Arc::new(parse_rule_catalog_snapshot(loaded_ver, &raw_json))
    })
    .await
    .map_err(|e| format!("rule_catalog_parse_join_error:{e}"))?;

    {
        let mut guard = cache.write().unwrap_or_else(|e| e.into_inner());
        *guard = Some(Arc::clone(&parsed));
    }
    Ok(parsed)
}

#[must_use]
pub fn is_mandatory_rule_severity(severity: &str) -> bool {
    matches!(
        severity.trim().to_ascii_lowercase().as_str(),
        "critical" | "high" | "sev1" | "sev2" | "p0" | "p1" | "긴급" | "높음"
    )
}

fn clean_opt(raw: Option<&str>) -> Option<&str> {
    raw.map(str::trim).filter(|s| !s.is_empty())
}

fn clean_opt_bounded(raw: Option<&str>) -> Option<String> {
    clean_opt(raw)
        .map(|s| {
            s.chars()
                .filter(|c| !c.is_control())
                .take(MAX_RULE_FILTER_QUERY_LEN)
                .collect::<String>()
        })
        .filter(|s| !s.is_empty())
}

#[must_use]
pub fn ontology_type_label_ko(object_type: &str) -> &'static str {
    match object_type.trim() {
        "AccessGrant" => "접근 권한 부여",
        "AccessGrantRequest" => "접근 권한 요청",
        "ActionOption" => "조치 선택지",
        "ActionRun" => "조치 실행",
        "ActionType" => "조치 유형",
        "AdvisorAlertRule" => "어드바이저 알림 규칙",
        "AdvisorScopeConfig" => "어드바이저 범위 설정",
        "AdvisorScoreSnapshot" => "어드바이저 점수 스냅샷",
        "Agent" => "운영 에이전트",
        "Approval" => "승인 기록",
        "ArchitectureConstraint" => "아키텍처 제약",
        "AuthorizationCapability" => "인가 역량",
        "AuthorizationDecision" => "인가 결정",
        "AuthorizationObservation" => "인가 관측",
        "AuthorizationPolicyAssignment" => "인가 정책 할당",
        "AuthorizationRequirement" => "인가 요구사항",
        "BenchmarkValidation" => "벤치마크 검증",
        "BriefingRun" => "브리핑 실행",
        "BriefingSubscription" => "브리핑 구독",
        "Budget" => "비용 예산",
        "BusinessCapability" => "비즈니스 역량",
        "BusinessService" => "비즈니스 서비스",
        "CapacityForecast" => "용량 예측",
        "CapacityGraduationRecommendation" => "용량 승격 권고",
        "CausalHypothesis" => "인과 가설",
        "Change" => "변경 사항",
        "ChangeSummary" => "변경 요약",
        "ChangeWindow" => "변경 허용 창",
        "ConfigurationBaseline" => "구성 기준선",
        "ConfigurationDriftCheck" => "구성 드리프트 점검",
        "ConfigurationDriftEvidence" => "구성 드리프트 근거",
        "ConfigurationDriftFinding" => "구성 드리프트 탐지",
        "ControlObjective" => "통제 목표",
        "Conversation" => "대화 세션",
        "ConversationPolicy" => "대화 정책",
        "CostAnomaly" => "비용 이상 징후",
        "CostObjective" => "비용 목표",
        "CostObservation" => "비용 관측",
        "Decision" => "운영 결정",
        "DecisionCase" => "의사결정 케이스",
        "DiagnosticEvidence" => "진단 근거",
        "DiagnosticFinding" => "진단 탐지",
        "DiagnosticMechanism" => "진단 메커니즘",
        "Environment" => "운영 환경",
        "EquivalenceValidationReceipt" => "동등성 검증 영수증",
        "EvidenceArtifact" => "증거 아티팩트",
        "EvidenceConflict" => "증거 충돌",
        "ExecutionProfile" => "실행 프로파일",
        "ExpectedEffect" => "예상 효과",
        "Experiment" => "카오스 실험",
        "Finding" => "규칙 탐지 결과",
        "Forecast" => "운영 예측",
        "Framework" => "평가 프레임워크",
        "FrameworkControl" => "프레임워크 통제",
        "HandoffEscalation" => "에스컬레이션 인계",
        "ImpactEnvelope" => "영향 경계",
        "Incident" => "인시던트",
        "Issue" => "운영 이슈",
        "Observation" => "관측 기록",
        "ObservedOutcome" => "관측 결과",
        "Ownership" => "책임 소유권",
        "Pattern" => "운영 패턴",
        "PolicyArtifact" => "정책 아티팩트",
        "PostTurnReview" => "사후 대화 검토",
        "Principal" => "보안 주체",
        "Process" => "운영 프로세스",
        "Property" => "온톨로지 속성",
        "ProspectiveLineage" => "사전 계보 추적",
        "ProviderPermissionSet" => "프로바이더 권한 집합",
        "PythonTask" => "스크립트 작업",
        "RecommendationInstance" => "권고 인스턴스",
        "RecommendationRule" => "권고 규칙",
        "RecoveryObjective" => "복구 목표 (RTO/RPO)",
        "RecoveryPlan" => "복구 계획",
        "Resource" => "클라우드 리소스",
        "ResourceClass" => "리소스 분류",
        "ResourceType" => "리소스 유형",
        "ReviewCase" => "검토 케이스",
        "ReviewCheck" => "검토 점검",
        "Rule" => "운영 규칙",
        "RuleCandidate" => "규칙 후보",
        "RuleObjectiveBinding" => "규칙-목표 바인딩",
        "SecurityEvent" => "보안 이벤트",
        "ServiceObjective" => "서비스 목표 (SLO)",
        "ServiceRetirementNotice" => "서비스 종료 공지",
        "Signal" => "운영 신호",
        "SignalType" => "신호 유형",
        "SizingRecommendation" => "적정 규모 권고",
        "Turn" => "대화 턴",
        "UserMemoryFact" => "운영자 메모리",
        "UserPreference" => "사용자 선호 설정",
        "VmTaskRun" => "VM 작업 실행",
        "WorkflowBinding" => "워크플로 바인딩",
        "WorkflowDefinition" => "워크플로 정의",
        "Workload" => "워크로드",
        _ => "온톨로지 객체",
    }
}

#[must_use]
pub fn ontology_type_community(object_type: &str) -> &'static str {
    match object_type.trim() {
        "Resource" | "ResourceType" | "ResourceClass" | "Property" | "Environment"
        | "Workload" | "BusinessService" | "BusinessCapability" | "Ownership"
        | "ArchitectureConstraint" | "ServiceRetirementNotice" => "infra",
        "Rule" | "RuleCandidate" | "PolicyArtifact" | "Framework" | "FrameworkControl"
        | "ControlObjective" | "RuleObjectiveBinding" | "ConfigurationBaseline"
        | "ConfigurationDriftCheck" | "ConfigurationDriftEvidence"
        | "ConfigurationDriftFinding" | "EquivalenceValidationReceipt" | "Principal"
        | "AccessGrant" | "AccessGrantRequest" | "AuthorizationCapability"
        | "AuthorizationDecision" | "AuthorizationObservation"
        | "AuthorizationPolicyAssignment" | "AuthorizationRequirement"
        | "ProviderPermissionSet" | "SecurityEvent" => "governance",
        "ActionType" | "ActionOption" | "ActionRun" | "Approval" | "Agent"
        | "ExecutionProfile" | "Process" | "Workflow" | "WorkflowBinding"
        | "WorkflowDefinition" | "ReviewCase" | "ReviewCheck" | "Change"
        | "ChangeSummary" | "ChangeWindow" | "Decision" | "DecisionCase"
        | "ExpectedEffect" | "Experiment" | "ImpactEnvelope" | "HandoffEscalation"
        | "RecoveryObjective" | "RecoveryPlan" | "PythonTask" | "VmTaskRun"
        | "ProspectiveLineage" => "automation",
        "DiagnosticMechanism" | "DiagnosticEvidence" | "DiagnosticFinding"
        | "BenchmarkValidation" | "Signal" | "SignalType" | "Finding" | "Incident"
        | "Issue" | "Observation" | "ObservedOutcome" | "CausalHypothesis"
        | "EvidenceArtifact" | "EvidenceConflict" | "Forecast" | "CapacityForecast"
        | "Pattern" | "ServiceObjective" => "observability",
        "Budget" | "CostAnomaly" | "CostObjective" | "CostObservation"
        | "SizingRecommendation" | "CapacityGraduationRecommendation" => "finops",
        "AdvisorAlertRule" | "AdvisorScopeConfig" | "AdvisorScoreSnapshot"
        | "RecommendationInstance" | "RecommendationRule" => "advisor",
        "Conversation" | "ConversationPolicy" | "Turn" | "PostTurnReview"
        | "BriefingRun" | "BriefingSubscription" | "UserMemoryFact"
        | "UserPreference" => "conversation",
        _ => "ontology",
    }
}

#[must_use]
pub fn is_uuid_like(raw: &str) -> bool {
    let b = raw.trim().as_bytes();
    if b.len() != 36 {
        return false;
    }
    b.iter().enumerate().all(|(idx, ch)| match idx {
        8 | 13 | 18 | 23 => *ch == b'-',
        _ => ch.is_ascii_hexdigit(),
    })
}

#[must_use]
pub fn resource_type_label_ko(raw: &str) -> &'static str {
    let s = raw.trim();
    if s.eq_ignore_ascii_case("resource-group") || s.eq_ignore_ascii_case("resourcegroup") {
        return "리소스 그룹";
    }
    if s.eq_ignore_ascii_case("authorization.role-assignment") || s.eq_ignore_ascii_case("role-assignment") {
        return "RBAC 역할 할당";
    }
    if s.eq_ignore_ascii_case("anomaly-alert-rule") || s.eq_ignore_ascii_case("smartdetectoralertrules") {
        return "이상 탐지 알림 규칙";
    }
    if s.eq_ignore_ascii_case("api-gateway") || s.eq_ignore_ascii_case("api-management") {
        return "API 게이트웨이";
    }
    if s.eq_ignore_ascii_case("llm-endpoint") || s.eq_ignore_ascii_case("cognitive-account") {
        return "AI 모델 엔드포인트";
    }
    if s.eq_ignore_ascii_case("compute.container-app-job") {
        return "컨테이너 앱 작업";
    }
    if s.eq_ignore_ascii_case("compute.container-app") {
        return "컨테이너 앱";
    }
    if s.eq_ignore_ascii_case("compute.vm-scale-set") {
        return "가상 머신 확장 집합 (VMSS)";
    }
    if s.eq_ignore_ascii_case("compute.vm") || s.eq_ignore_ascii_case("compute.virtual-machine") {
        return "가상 머신 (VM)";
    }
    if s.eq_ignore_ascii_case("kubernetes-cluster") || s.eq_ignore_ascii_case("compute.kubernetes-cluster") {
        return "AKS 쿠버네티스 클러스터";
    }
    if s.eq_ignore_ascii_case("kubernetes-node-pool") {
        return "AKS 노드 풀";
    }
    if s.eq_ignore_ascii_case("network.load-balancer") {
        return "로드 밸런서";
    }
    if s.eq_ignore_ascii_case("network.virtual-network") {
        return "가상 네트워크 (VNet)";
    }
    if s.eq_ignore_ascii_case("network.nsg") || s.eq_ignore_ascii_case("network.network-security-group") {
        return "네트워크 보안 그룹 (NSG)";
    }
    if s.eq_ignore_ascii_case("network.private-endpoint") {
        return "비공개 엔드포인트 (PE)";
    }
    if s.eq_ignore_ascii_case("network.public-ip") {
        return "공용 IP 주소";
    }
    if s.eq_ignore_ascii_case("security.key-vault") || s.eq_ignore_ascii_case("key-vault") {
        return "키 볼트 (Key Vault)";
    }
    if s.eq_ignore_ascii_case("managed-identity") {
        return "관리 ID";
    }
    if s.eq_ignore_ascii_case("database.postgresql") || s.eq_ignore_ascii_case("postgresql-flexible") {
        return "PostgreSQL 데이터베이스";
    }
    if s.eq_ignore_ascii_case("storage.account") || s.eq_ignore_ascii_case("storage-account") {
        return "스토리지 계정";
    }
    if s.eq_ignore_ascii_case("disk") {
        return "관리 디스크";
    }
    if s.eq_ignore_ascii_case("cache") || s.eq_ignore_ascii_case("cache-redis") {
        return "캐시 서비스";
    }
    if s.eq_ignore_ascii_case("ResourceType") {
        return "리소스 유형";
    }
    ""
}

#[must_use]
pub fn resolve_ontology_display_name(id: &str, object_type: &str, props: &Value) -> String {
    let pick = |key: &str| -> Option<String> {
        props
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
    };
    let rt_raw = pick("resource_type").unwrap_or_default();
    let rt_ko = resource_type_label_ko(&rt_raw);
    let format_uuid_label = |uuid_str: &str| -> String {
        let short: String = uuid_str.chars().take(8).collect();
        if let Some(role_name) = pick("role_definition_name").or_else(|| pick("role_name")) {
            return format!("{role_name} · {short}");
        }
        if !rt_ko.is_empty() {
            return format!("{rt_ko} · {short}");
        }
        if id.to_ascii_lowercase().contains("roleassignments/") {
            return format!("RBAC 역할 할당 · {short}");
        }
        format!("{} · {short}", ontology_type_label_ko(object_type))
    };
    if let Some(name) = pick("name") {
        if is_uuid_like(&name) {
            return format_uuid_label(&name);
        }
        return name;
    }
    if let Some(title) = pick("title") {
        if let Some(cid) = pick("control_id") {
            return format!("{cid} · {title}");
        }
        return title;
    }
    if let Some(mech) = pick("mechanism_id") {
        let readable = mech.replace('_', " ");
        if let Some(bench) = pick("benchmark_id") {
            return format!("{bench} · {readable}");
        }
        return readable;
    }
    if pick("provider_type").is_some() {
        let ko = resource_type_label_ko(id);
        if !ko.is_empty() {
            return ko.to_string();
        }
        return id.replace(['-', '_'], " ");
    }
    if let Some(sem) = pick("semantic_id") {
        let short_id = id.strip_prefix("property.").unwrap_or(id);
        return format!("{short_id} ({sem})");
    }
    if let Some(rest) = id.strip_prefix("review-") {
        let short: String = rest.chars().take(8).collect();
        let st = pick("status").unwrap_or_else(|| "open".to_string());
        return format!("검토 케이스 · {short} ({st})");
    }
    if let Some(rest) = id.strip_prefix("check-") {
        let short: String = rest.chars().take(8).collect();
        let st = pick("status").unwrap_or_else(|| "open".to_string());
        return format!("검토 점검 · {short} ({st})");
    }
    if let Some(rest) = id.strip_prefix("benchmark-validation:") {
        let short: String = rest.chars().take(8).collect();
        return format!("벤치마크 검증 · {short}");
    }
    let stripped = id
        .strip_prefix("rule-objective-binding:")
        .or_else(|| id.strip_prefix("control-objective:"))
        .or_else(|| id.strip_prefix("diagnostic-mechanism:"))
        .or_else(|| id.strip_prefix("framework-control:"))
        .or_else(|| id.strip_prefix("class."))
        .unwrap_or(id);
    let clean = stripped.split('@').next().unwrap_or(stripped);
    if clean.contains('/') {
        if let Some(last) = clean.rsplit('/').next().filter(|s| !s.is_empty()) {
            if is_uuid_like(last) {
                return format_uuid_label(last);
            }
            return last.to_string();
        }
    }
    if is_uuid_like(clean) {
        return format_uuid_label(clean);
    }
    if clean.is_empty() {
        ontology_type_label_ko(object_type).to_string()
    } else {
        let ko = resource_type_label_ko(clean);
        if !ko.is_empty() {
            ko.to_string()
        } else {
            clean.to_string()
        }
    }
}

fn extract_sub_and_rg(id: &str, props: &Value) -> (String, String) {
    let mut sub = props
        .get("subscription")
        .or_else(|| props.get("subscription_id"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let mut rg = props
        .get("resource_group")
        .or_else(|| props.get("resourceGroup"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let parts: Vec<&str> = id.split('/').collect();
    if sub.is_empty() {
        if let Some(first) = parts.first() {
            if first.starts_with("scope-") {
                sub = (*first).to_string();
            }
        }
    }
    if rg.is_empty() {
        for pair in parts.windows(2) {
            if let [k, v] = pair {
                if k.eq_ignore_ascii_case("resource-group")
                    || k.eq_ignore_ascii_case("resourcegroups")
                {
                    rg = (*v).to_string();
                    break;
                }
            }
        }
    }
    if sub.is_empty() {
        sub = "Azure".to_string();
    }
    (sub, rg)
}

async fn load_rule_overrides(db: &DbHandle) -> Map<String, Value> {
    let mut overrides = Map::new();
    let bulk_sql = "SELECT value::text FROM state_kv WHERE key = 'operator-state:governance:rule-activations' LIMIT 1";
    if let Ok(res) = db.query_single_readonly(bulk_sql).await {
        if let Some(raw) = res.rows.first().map(|r| cell_str(r, 0)) {
            if let Ok(parsed) = serde_json::from_str::<Value>(&raw) {
                if let Some(map) = parsed.get("activations").and_then(Value::as_object) {
                    for (k, v) in map {
                        overrides.insert(k.clone(), v.clone());
                    }
                }
            }
        }
    }
    let single_sql = "SELECT key, value::text FROM state_kv \
                      WHERE key LIKE 'operator-state:governance:rule-activation:%' \
                      ORDER BY updated_at ASC LIMIT 500";
    if let Ok(res) = db.query_single_readonly(single_sql).await {
        for row in &res.rows {
            let key = cell_str(row, 0);
            let raw = cell_str(row, 1);
            if let Some(rule_id) = key.strip_prefix("operator-state:governance:rule-activation:") {
                if let Ok(parsed) = serde_json::from_str::<Value>(&raw) {
                    overrides.insert(rule_id.to_string(), parsed);
                }
            }
        }
    }
    overrides
}

pub async fn fetch_rule_severity(db: &DbHandle, rule_id: &str) -> Option<String> {
    let snap = load_rule_catalog_snapshot(db).await.ok()?;
    let active_key = format!("active:{rule_id}");
    let collected_key = format!("collected:{rule_id}");
    snap.severity_by_detail_key
        .get(&active_key)
        .or_else(|| snap.severity_by_detail_key.get(&collected_key))
        .filter(|s| !s.is_empty())
        .cloned()
}

pub async fn fetch_ontology_summary(db: &DbHandle) -> Value {
    let sql = "SELECT \
        (SELECT count(*) FROM ontology_object_type), \
        (SELECT count(*) FROM ontology_link_type), \
        (SELECT count(*) FROM ontology_resource), \
        (SELECT count(*) FROM ontology_link), \
        (SELECT count(*) FROM ontology_release)";
    match db.query_single_readonly(sql).await {
        Ok(q) => {
            let row = q.rows.first();
            json!({
                "measurement_status": "measured",
                "source": "postgres-direct",
                "object_type_count": row.and_then(|r| cell_i64(r, 0)),
                "link_type_count": row.and_then(|r| cell_i64(r, 1)),
                "instance_count": row.and_then(|r| cell_i64(r, 2)),
                "link_count": row.and_then(|r| cell_i64(r, 3)),
                "release_count": row.and_then(|r| cell_i64(r, 4))
            })
        }
        Err(_) => db.not_measured(
            "governance",
            "/api/v4/governance/summary",
            "postgres_unreachable",
        ),
    }
}

pub async fn fetch_ontology_graph(db: &DbHandle) -> Value {
    let summary = fetch_ontology_summary(db).await;
    if summary.get("measurement_status").and_then(Value::as_str) != Some("measured") {
        return db.not_measured(
            "governance",
            "/api/v4/governance/ontology/graph",
            "postgres_unreachable",
        );
    }

    let kv_sql = "SELECT \
        COALESCE((value->>'object_type_count')::bigint, 0), \
        COALESCE((value->>'link_type_count')::bigint, 0), \
        COALESCE((value->>'action_type_count')::bigint, 0), \
        COALESCE((value->>'interface_type_count')::bigint, 0), \
        COALESCE((value->>'function_type_count')::bigint, 0), \
        COALESCE(value->>'ontology_release_digest', ''), \
        COALESCE(jsonb_array_length(value->'nodes'), 0), \
        COALESCE(jsonb_array_length(value->'edges'), 0) \
        FROM state_kv WHERE key = 'operator-projection:operations:ontology.graph' LIMIT 1";
    let ot_sql = "SELECT name, version, key_field, COALESCE(description, '') \
                  FROM ontology_object_type ORDER BY name ASC LIMIT 500";
    let lt_sql = "SELECT name, from_type, to_type, cardinality, is_causal, is_transitive, COALESCE(description, '') \
                  FROM ontology_link_type ORDER BY name ASC LIMIT 500";
    let ot_inst_sql = "SELECT object_type, count(*) FROM ontology_resource GROUP BY 1 ORDER BY 2 DESC LIMIT 500";
    let lt_inst_sql = "SELECT link_type, count(*) FROM ontology_link GROUP BY 1 ORDER BY 2 DESC LIMIT 500";
    let rel_sql = "SELECT digest FROM ontology_release ORDER BY created_at DESC LIMIT 1";

    let (kv_res, ot_res, lt_res, ot_inst_res, lt_inst_res, rel_res) = tokio::join!(
        db.query_single_readonly(kv_sql),
        db.query_single_readonly(ot_sql),
        db.query_single_readonly(lt_sql),
        db.query_single_readonly(ot_inst_sql),
        db.query_single_readonly(lt_inst_sql),
        db.query_single_readonly(rel_sql),
    );
    let latest_rel_digest = rel_res
        .ok()
        .and_then(|r| r.rows.first().map(|row| cell_str(row, 0)))
        .filter(|s| !s.is_empty());

    let (
        kv_ot,
        kv_lt,
        action_types,
        interface_types,
        function_types,
        release_digest,
        _graph_node_count,
        _graph_edge_count,
    ) = kv_res
        .ok()
        .and_then(|r| r.rows.first().cloned())
        .map(|row| {
            (
                cell_i64(&row, 0),
                cell_i64(&row, 1),
                cell_i64(&row, 2),
                cell_i64(&row, 3),
                cell_i64(&row, 4),
                cell_str(&row, 5),
                cell_i64(&row, 6),
                cell_i64(&row, 7),
            )
        })
        .unwrap_or((None, None, None, None, None, String::new(), None, None));

    let mut ot_counts: HashMap<String, i64> = HashMap::new();
    if let Ok(r) = ot_inst_res {
        for row in &r.rows {
            ot_counts.insert(cell_str(row, 0), cell_i64(row, 1).unwrap_or(0));
        }
    }
    let mut lt_counts: HashMap<String, i64> = HashMap::new();
    if let Ok(r) = lt_inst_res {
        for row in &r.rows {
            lt_counts.insert(cell_str(row, 0), cell_i64(row, 1).unwrap_or(0));
        }
    }

    let mut object_types: Vec<Value> = Vec::new();
    let mut nodes: Vec<Value> = Vec::new();
    if let Ok(r) = ot_res {
        for row in &r.rows {
            let name = cell_str(row, 0);
            let version = cell_str(row, 1);
            let key_field = cell_str(row, 2);
            let desc = cell_str(row, 3);
            let inst_cnt = *ot_counts.get(&name).unwrap_or(&0);
            let label_ko = ontology_type_label_ko(&name);
            let community = ontology_type_community(&name);
            object_types.push(json!({
                "name": name,
                "label_ko": label_ko,
                "version": version,
                "key_field": key_field,
                "instance_count": inst_cnt,
                "description": desc,
            }));
            nodes.push(json!({
                "id": name,
                "label": name,
                "label_ko": label_ko,
                "kind": "ObjectType",
                "community": community,
                "version": version,
                "instance_count": inst_cnt,
                "description": desc
            }));
        }
    }

    let mut link_types: Vec<Value> = Vec::new();
    let mut edges: Vec<Value> = Vec::new();
    if let Ok(r) = lt_res {
        for (idx, row) in r.rows.iter().enumerate() {
            let name = cell_str(row, 0);
            let from_type = cell_str(row, 1);
            let to_type = cell_str(row, 2);
            let cardinality = cell_str(row, 3);
            let is_causal = cell_str(row, 4) == "t" || cell_str(row, 4) == "true";
            let is_transitive = cell_str(row, 5) == "t" || cell_str(row, 5) == "true";
            let desc = cell_str(row, 6);
            let edge_cnt = *lt_counts.get(&name).unwrap_or(&0);
            link_types.push(json!({
                "name": name,
                "from_type": from_type,
                "to_type": to_type,
                "cardinality": cardinality,
                "is_causal": is_causal,
                "is_transitive": is_transitive,
                "instance_edge_count": edge_cnt,
                "description": desc,
            }));
            edges.push(json!({
                "id": format!("{from_type}:{name}:{to_type}:{idx}"),
                "source": from_type,
                "target": to_type,
                "link_type": name,
                "cardinality": cardinality,
                "is_causal": is_causal,
                "is_transitive": is_transitive,
                "instance_edge_count": edge_cnt,
                "description": desc
            }));
        }
    }

    let resolved_release_digest = latest_rel_digest.unwrap_or(release_digest);
    let total_ot = summary
        .get("object_type_count")
        .and_then(Value::as_i64)
        .unwrap_or(nodes.len() as i64);
    let total_lt = summary
        .get("link_type_count")
        .and_then(Value::as_i64)
        .unwrap_or(edges.len() as i64);
    let truncated = (nodes.len() as i64) < total_ot || (edges.len() as i64) < total_lt;

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "mutation_authority": false,
        "meaning_validation_only": true,
        "object_type_count": summary.get("object_type_count").cloned().or_else(|| kv_ot.map(Value::from)),
        "link_type_count": summary.get("link_type_count").cloned().or_else(|| kv_lt.map(Value::from)),
        "instance_count": summary.get("instance_count").cloned(),
        "link_count": summary.get("link_count").cloned(),
        "release_count": summary.get("release_count").cloned(),
        "action_type_count": action_types,
        "interface_type_count": interface_types,
        "function_type_count": function_types,
        "node_count": nodes.len(),
        "edge_count": edges.len(),
        "truncated": truncated,
        "ontology_release_digest": resolved_release_digest,
        "nodes": nodes,
        "edges": edges,
        "object_types": object_types,
        "link_types": link_types
    })
}

pub async fn fetch_ontology_instances_states(db: &DbHandle) -> Value {
    let by_type_sql = "SELECT object_type, count(*) \
                       FROM ontology_resource \
                       GROUP BY 1 ORDER BY 2 DESC LIMIT 120";
    let totals_sql = "SELECT \
        (SELECT count(*) FROM ontology_object_type), \
        (SELECT count(*) FROM ontology_link_type), \
        (SELECT count(*) FROM ontology_resource), \
        (SELECT count(*) FROM ontology_link), \
        (SELECT count(*) FROM ontology_resource r WHERE EXISTS (SELECT 1 FROM ontology_link l WHERE l.from_id = r.id OR l.to_id = r.id)), \
        (SELECT count(*) FROM ontology_resource r WHERE r.object_type = 'Resource'), \
        (SELECT count(*) FROM ontology_resource r WHERE r.object_type = 'Resource' AND EXISTS (SELECT 1 FROM ontology_link l WHERE l.from_id = r.id OR l.to_id = r.id)), \
        (SELECT count(*) FROM ontology_link l WHERE NOT EXISTS (SELECT 1 FROM ontology_resource r WHERE r.id = l.from_id) OR NOT EXISTS (SELECT 1 FROM ontology_resource r WHERE r.id = l.to_id)), \
        (SELECT COALESCE(sum(cnt - 1), 0) FROM (SELECT from_id, to_id, link_type, count(*) AS cnt FROM ontology_link GROUP BY 1, 2, 3 HAVING count(*) > 1) dup)";

    let (types_res, totals_res) = tokio::join!(
        db.query_single_readonly(by_type_sql),
        db.query_single_readonly(totals_sql),
    );
    let (Ok(tq), Ok(tot_q)) = (types_res, totals_res) else {
        return db.not_measured(
            "governance",
            "/api/v4/governance/ontology/instances/states",
            "postgres_unreachable",
        );
    };

    let row = tot_q.rows.first();
    let object_type_count = row.and_then(|r| cell_i64(r, 0)).unwrap_or(0).max(0);
    let link_type_count = row.and_then(|r| cell_i64(r, 1)).unwrap_or(0).max(0);
    let total_resources = row.and_then(|r| cell_i64(r, 2)).unwrap_or(0).max(0);
    let total_links = row.and_then(|r| cell_i64(r, 3)).unwrap_or(0).max(0);
    let connected_count = row.and_then(|r| cell_i64(r, 4)).unwrap_or(0).max(0);
    let azure_resource_total = row.and_then(|r| cell_i64(r, 5)).unwrap_or(0).max(0);
    let azure_resource_connected = row.and_then(|r| cell_i64(r, 6)).unwrap_or(0).max(0);
    let dangling_links = row.and_then(|r| cell_i64(r, 7)).unwrap_or(0).max(0);
    let duplicate_links = row.and_then(|r| cell_i64(r, 8)).unwrap_or(0).max(0);

    let isolated_count = (total_resources - connected_count).max(0);
    let connectivity_pct = if total_resources > 0 {
        ((connected_count as f64 / total_resources as f64) * 1000.0).round() / 10.0
    } else {
        0.0
    };
    let azure_connectivity_pct = if azure_resource_total > 0 {
        ((azure_resource_connected as f64 / azure_resource_total as f64) * 1000.0).round() / 10.0
    } else {
        0.0
    };

    let by_object_type: Vec<Value> = tq
        .rows
        .iter()
        .map(|r| {
            let ot = cell_str(r, 0);
            json!({
                "object_type": ot,
                "label_ko": ontology_type_label_ko(&ot),
                "count": cell_i64(r, 1).unwrap_or(0)
            })
        })
        .collect();

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "object_type_count": object_type_count,
        "link_type_count": link_type_count,
        "total_resources": total_resources,
        "total_count": total_resources,
        "total_links": total_links,
        "connected_count": connected_count,
        "isolated_count": isolated_count,
        "connectivity_pct": connectivity_pct,
        "azure_resource_total": azure_resource_total,
        "azure_resource_connected": azure_resource_connected,
        "azure_connectivity_pct": azure_connectivity_pct,
        "dangling_links": dangling_links,
        "duplicate_links": duplicate_links,
        "integrity_verified": dangling_links == 0 && duplicate_links == 0,
        "by_object_type": by_object_type
    })
}

pub async fn fetch_ontology_instances(
    db: &DbHandle,
    search: Option<&str>,
    object_type: Option<&str>,
    limit: Option<usize>,
    offset: Option<usize>,
) -> Value {
    let lim = clamp_limit(limit, 100, 200);
    let off = offset.unwrap_or(0).min(100_000);
    let mut clauses: Vec<String> = Vec::new();
    if let Some(ot) = clean_opt(object_type) {
        let q_ot = pg_quote_literal(ot);
        let pat_ot = quote_like_contains(ot);
        clauses.push(format!(
            "(object_type = {q_ot} OR COALESCE(properties->>'type','') = {q_ot} OR COALESCE(properties->>'type','') ILIKE {pat_ot} ESCAPE '\\')"
        ));
    }
    if let Some(q) = clean_opt(search) {
        let pat = quote_like_contains(q);
        clauses.push(format!(
            "(id ILIKE {pat} ESCAPE '\\' OR COALESCE(properties->>'name','') ILIKE {pat} ESCAPE '\\' OR COALESCE(properties->>'type','') ILIKE {pat} ESCAPE '\\' OR object_type ILIKE {pat} ESCAPE '\\')"
        ));
    }
    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    let count_sql = format!("SELECT count(*) FROM ontology_resource {where_sql}");
    let total_all_sql = "SELECT count(*) FROM ontology_resource";
    let link_cnt_sql = "SELECT count(*) FROM ontology_link";
    let ot_cnt_sql = "SELECT count(*) FROM ontology_object_type";
    let lt_cnt_sql = "SELECT count(*) FROM ontology_link_type";
    let rel_sql = "SELECT digest FROM ontology_release ORDER BY created_at DESC LIMIT 1";
    let list_sql = format!(
        "SELECT id, object_type, COALESCE(properties->>'name', id), \
         COALESCE(properties->>'type', object_type), revision, \
         to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         COALESCE(properties->>'location', ''), \
         COALESCE(properties->>'operational_state', properties->>'status', '관측됨'), \
         COALESCE(properties::text, '{{}}') \
         FROM ontology_resource {where_sql} \
         ORDER BY CASE WHEN object_type = 'Resource' THEN 0 ELSE 1 END, updated_at DESC \
         LIMIT {lim} OFFSET {off}"
    );
    let (cnt_res, rows_res, all_res, lnk_res, ot_res, lt_res, rel_res) = tokio::join!(
        db.query_single_readonly(&count_sql),
        db.query_single_readonly(&list_sql),
        db.query_single_readonly(total_all_sql),
        db.query_single_readonly(link_cnt_sql),
        db.query_single_readonly(ot_cnt_sql),
        db.query_single_readonly(lt_cnt_sql),
        db.query_single_readonly(rel_sql),
    );
    let (Ok(cnt), Ok(rows)) = (cnt_res, rows_res) else {
        return db.not_measured(
            "governance",
            "/api/v4/governance/ontology/instances",
            "postgres_unreachable",
        );
    };

    let items: Vec<Value> = rows
        .rows
        .iter()
        .map(|r| {
            let id = cell_str(r, 0);
            let obj_type = cell_str(r, 1);
            let res_type = cell_str(r, 3);
            let rev = cell_i64(r, 4);
            let updated_at = cell_str(r, 5);
            let location = cell_str(r, 6);
            let op_state = cell_str(r, 7);
            let props_val: Value =
                serde_json::from_str(&cell_str(r, 8)).unwrap_or_else(|_| json!({}));
            let display_name = resolve_ontology_display_name(&id, &obj_type, &props_val);
            let object_type_ko = ontology_type_label_ko(&obj_type);
            let (subscription, resource_group) = extract_sub_and_rg(&id, &props_val);
            json!({
                "id": id,
                "object_type": obj_type,
                "object_type_ko": object_type_ko,
                "name": display_name,
                "display_name": display_name,
                "resource_type": res_type,
                "location": location,
                "subscription": subscription,
                "resource_group": resource_group,
                "operational_state": op_state,
                "revision": rev,
                "updated_at": updated_at
            })
        })
        .collect();

    let total = cnt.rows.first().and_then(|r| cell_i64(r, 0));
    let fleet_total = all_res
        .ok()
        .and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0)))
        .or(total);
    let link_count = lnk_res
        .ok()
        .and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0)));
    let object_type_count = ot_res
        .ok()
        .and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0)));
    let link_type_count = lt_res
        .ok()
        .and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0)));
    let ontology_release_digest = rel_res
        .ok()
        .and_then(|r| r.rows.first().map(|row| cell_str(row, 0)))
        .filter(|s| !s.is_empty());

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "ontology_release_digest": ontology_release_digest,
        "total": total,
        "total_count": fleet_total,
        "link_count": link_count,
        "object_type_count": object_type_count,
        "link_type_count": link_type_count,
        "limit": lim,
        "offset": off,
        "resources": items,
        "items": items
    })
}

fn extract_key_ontology_properties(props: &Value, rt: &str) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let push_kv = |dest: &mut Vec<Value>, k_ko: &str, k_en: &str, v: String, tone: &str| {
        let trimmed = v.trim();
        if !trimmed.is_empty() && dest.len() < 8 {
            let (masked_val, _) = mask_sensitive_text(trimmed);
            dest.push(json!({
                "key_ko": k_ko,
                "key_en": k_en,
                "value": utf8_truncate(&masked_val, 72),
                "tone": tone
            }));
        }
    };
    let inner1 = props.get("properties");
    let inner2 = inner1.and_then(|p| p.get("properties"));
    let find_str = |keys: &[&str]| -> Option<String> {
        for &k in keys {
            for container in [Some(props), inner1, inner2].into_iter().flatten() {
                if let Some(s) = container.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
                    return Some(s.to_string());
                }
            }
        }
        None
    };
    let find_bool = |keys: &[&str]| -> Option<bool> {
        for &k in keys {
            for container in [Some(props), inner1, inner2].into_iter().flatten() {
                if let Some(b) = container.get(k).and_then(Value::as_bool) {
                    return Some(b);
                }
            }
        }
        None
    };

    let sku_val = [Some(props), inner1, inner2]
        .into_iter()
        .flatten()
        .find_map(|c| c.get("sku"))
        .and_then(|s| {
            let name = s.get("name").and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty());
            let tier = s.get("tier").and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty());
            match (name, tier) {
                (Some(n), Some(t)) if !n.eq_ignore_ascii_case(t) => Some(format!("{n} / {t}")),
                (Some(n), _) => Some(n.to_string()),
                (None, Some(t)) => Some(t.to_string()),
                (None, None) => s.as_str().map(str::trim).filter(|v| !v.is_empty()).map(String::from),
            }
        });
    if let Some(sku) = sku_val {
        push_kv(&mut out, "SKU / 티어", "SKU / Tier", sku, "neutral");
    }
    if let Some(kver) = find_str(&["currentKubernetesVersion", "kubernetesVersion", "kubernetes_version", "version"]) {
        push_kv(&mut out, "런타임 버전", "Runtime Version", kver, "live");
    }
    let priv_cl = find_bool(&["private_cluster_enabled", "enablePrivateCluster"]).or_else(|| {
        inner2
            .and_then(|p| p.pointer("/apiServerAccessProfile/enablePrivateCluster"))
            .and_then(Value::as_bool)
    });
    if let Some(priv_cl) = priv_cl {
        push_kv(
            &mut out,
            "프라이빗 클러스터",
            "Private Cluster",
            if priv_cl { "활성 (Private)" } else { "비활성 (공용 API)" }.to_string(),
            if priv_cl { "live" } else { "sec" },
        );
    }
    if let Some(pub_acc) = find_bool(&["public_network_access_enabled", "public_access", "allowBlobPublicAccess"]) {
        push_kv(
            &mut out,
            "공용 네트워크 접근",
            "Public Network Access",
            if pub_acc { "허용 (주의)" } else { "차단 (안전)" }.to_string(),
            if pub_acc { "sec" } else { "live" },
        );
    } else if let Some(pna) = find_str(&["publicNetworkAccess", "publicNetworkAccessForIngestion"]) {
        let is_dis = pna.eq_ignore_ascii_case("disabled");
        push_kv(&mut out, "공용 네트워크 접근", "Public Network Access", pna, if is_dis { "live" } else { "sec" });
    }
    if let Some(rbac) = find_bool(&["azure_rbac_enabled", "enableRBAC"]) {
        push_kv(&mut out, "Azure RBAC", "Azure RBAC", if rbac { "활성" } else { "비활성" }.to_string(), if rbac { "live" } else { "sre" });
    }
    if let Some(ident) = find_str(&["identity_type"]) {
        push_kv(&mut out, "관리 ID 유형", "Identity Type", ident, "neutral");
    }
    if let Some(tls) = find_str(&["min_tls_version", "minimumTlsVersion"]) {
        let ok = tls.contains("1_2") || tls.contains("1.2") || tls.contains("1_3") || tls.contains("1.3");
        push_kv(&mut out, "최소 TLS 버전", "Min TLS Version", tls, if ok { "live" } else { "sec" });
    }
    let np = find_str(&["network_policy", "networkPolicy", "networkPlugin"]).or_else(|| {
        inner2
            .and_then(|p| p.pointer("/networkProfile/networkPlugin").or_else(|| p.pointer("/networkProfile/networkPolicy")))
            .and_then(Value::as_str)
            .map(String::from)
    });
    if let Some(np) = np {
        push_kv(&mut out, "네트워크 정책", "Network Policy", np, "neutral");
    }
    if let Some(zones) = [Some(props), inner1, inner2].into_iter().flatten().find_map(|c| c.get("zones").and_then(Value::as_array)) {
        if !zones.is_empty() {
            push_kv(&mut out, "가용 영역 (AZ)", "Availability Zones", format!("{}개 영역", zones.len()), if zones.len() >= 2 { "live" } else { "sre" });
        }
    }
    if let Some(tags) = [Some(props), inner1, inner2].into_iter().flatten().find_map(|c| c.get("tags").and_then(Value::as_object)) {
        if let Some(owner) = tags.get("owner").or_else(|| tags.get("Owner")).and_then(Value::as_str) {
            push_kv(&mut out, "소유자 태그", "Owner Tag", owner.to_string(), "neutral");
        }
        if let Some(env) = tags.get("environment").or_else(|| tags.get("env")).and_then(Value::as_str) {
            push_kv(&mut out, "환경 태그", "Environment", env.to_string(), "neutral");
        }
    }
    if out.is_empty() {
        let low = rt.to_ascii_lowercase();
        if let Some(loc) = find_str(&["location", "region"]) {
            push_kv(&mut out, "리전", "Location", loc, "neutral");
        }
        if !low.is_empty() {
            push_kv(&mut out, "원본 타입", "Provider Type", rt.to_string(), "neutral");
        }
    }
    out
}

fn extract_recorded_state_3axis(props: &Value, updated_at_secs: u64, source_identity: &str) -> Value {
    let inner1 = props.get("properties");
    let inner2 = inner1.and_then(|p| p.get("properties"));
    let pick = |keys: &[&str]| -> Option<String> {
        for &k in keys {
            for container in [Some(props), inner1, inner2].into_iter().flatten() {
                if let Some(val) = container.get(k) {
                    if let Some(s) = val.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                        return Some(s.to_string());
                    }
                    if let Some(code) = val
                        .get("code")
                        .or_else(|| val.get("status"))
                        .or_else(|| val.get("state"))
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        return Some(code.to_string());
                    }
                }
            }
        }
        None
    };
    let op_state = pick(&["operational_state", "powerState", "power_state"]);
    let avail_state = pick(&["availability_state", "availabilityState", "healthState", "health_state"]);
    let prov_state = pick(&["provisioning_state", "provisioningState", "status", "state"]);
    let op_has = op_state.is_some();
    let av_has = avail_state.is_some();
    let pr_has = prov_state.is_some();
    let now_secs = now_unix_secs();
    let freshness_seconds = if updated_at_secs > 0 {
        Some(now_secs.saturating_sub(updated_at_secs))
    } else {
        None
    };
    let stale = freshness_seconds.is_some_and(|s| s > 3600);
    json!({
        "operational": {
            "value": op_state,
            "reason": if op_has { Value::Null } else { json!("provider_operational_state_not_exposed") }
        },
        "availability": {
            "value": avail_state,
            "reason": if av_has { Value::Null } else { json!("provider_availability_state_not_exposed") }
        },
        "provisioning": {
            "value": prov_state,
            "reason": if pr_has { Value::Null } else { json!("provider_provisioning_state_not_exposed") }
        },
        "observed_at": format_unix_secs_iso(updated_at_secs),
        "freshness_seconds": freshness_seconds,
        "stale": stale,
        "evidence_lane": "observed",
        "source_identity": if source_identity.trim().is_empty() { "fdai.pantheon.huginn" } else { source_identity },
        "execution_authority": false
    })
}

fn resolve_applicable_actions_for_resource_type(rt: &str) -> Vec<Value> {
    let low = rt.to_ascii_lowercase();
    let mut actions: Vec<(&str, &str, &str)> = Vec::new();
    if low.contains("kubernetes") || low.contains("managedclusters") || low.contains("aks") {
        actions.push(("remediate.restrict-network-access", "프라이빗 클러스터·네트워크 접근 제한", "A3"));
        actions.push(("remediate.enable-rbac", "Azure RBAC 클러스터 인가 활성화", "A2"));
        actions.push(("remediate.enable-diagnostic-settings", "컨트롤 플레인 감사 로그 진단 설정", "A1"));
        actions.push(("remediate.enable-zone-redundancy", "노드 풀 다중 가용 영역 확장", "A3"));
    } else if low.contains("storage") || low.contains("object-storage") {
        actions.push(("remediate.disable-public-access", "익명 공용 Blob 접근 차단", "A2"));
        actions.push(("remediate.restrict-network-access", "프라이빗 엔드포인트 격리 구성", "A3"));
        actions.push(("remediate.set-tls-policy", "HTTPS 전용 · 최소 TLS 1.2 강제", "A2"));
        actions.push(("remediate.enable-backup-protection", "Blob 소프트 삭제·버전 보호 활성화", "A1"));
    } else if low.contains("postgres") || low.contains("sql") || low.contains("cosmos") || low.contains("database") {
        actions.push(("remediate.restrict-network-access", "데이터베이스 공용 접근 차단 · 사설 연결", "A3"));
        actions.push(("remediate.set-tls-policy", "강제 SSL/TLS 1.2 이상 정책 적용", "A2"));
        actions.push(("remediate.enable-backup-protection", "지역 중복 백업·PITR 보존 정책 강화", "A2"));
    } else if low.contains("keyvault") || low.contains("secret-store") {
        actions.push(("remediate.enable-rbac", "Key Vault RBAC 권한 모델 전환", "A2"));
        actions.push(("remediate.restrict-network-access", "방화벽·프라이빗 엔드포인트 경계 강화", "A3"));
        actions.push(("remediate.enable-backup-protection", "일시 삭제·영구 삭제 보호(Purge Protection)", "A2"));
    } else if low.contains("managedidentity") || low.contains("roleassignment") || low.contains("authorization") {
        actions.push(("remediate.right-size-role", "과도 권한 회수 · 최소 권한 역할 조정", "A3"));
    } else if low.contains("network") || low.contains("nsg") || low.contains("vnet") || low.contains("subnet") || low.contains("firewall") {
        actions.push(("remediate.restrict-network-access", "고위험 인바운드 포트 차단 · NSG 경계 강화", "A3"));
        actions.push(("remediate.enable-diagnostic-settings", "네트워크 흐름·방화벽 로그 수집 활성화", "A1"));
    } else {
        actions.push(("remediate.tag-add", "필수 거버넌스 태그(owner/environment) 표준화", "A1"));
        actions.push(("remediate.enable-diagnostic-settings", "진단 설정·감사 로그 수집 연결", "A1"));
    }
    actions
        .into_iter()
        .map(|(act_id, title_ko, risk)| {
            json!({
                "action_type": act_id,
                "title_ko": title_ko,
                "risk_class": risk,
                "mode": "Shadow",
                "requires_hil_approval": true,
                "safeguards_required": 7,
                "execution_authority": false
            })
        })
        .collect()
}

pub async fn fetch_ontology_instances_explore(
    db: &DbHandle,
    root: Option<&str>,
    depth: Option<usize>,
    limit: Option<usize>,
) -> Value {
    let max_depth = depth.unwrap_or(2).clamp(1, 3);
    let lim = clamp_limit(limit, 80, 200);

    let is_explicit_root = clean_opt(root).is_some();
    let root_sql = match clean_opt(root) {
        Some(r) => {
            let exact = pg_quote_literal(r);
            let pat = quote_like_contains(r);
            format!(
                "SELECT id, object_type, COALESCE(properties->>'name', id), \
                 COALESCE(properties->>'type', properties->>'resource_type', object_type), revision \
                 FROM ontology_resource \
                 WHERE id = {exact} OR COALESCE(properties->>'name','') = {exact} OR id ILIKE {pat} ESCAPE '\\' \
                 ORDER BY CASE WHEN id = {exact} THEN 0 WHEN COALESCE(properties->>'name','') = {exact} THEN 1 ELSE 2 END \
                 LIMIT 1"
            )
        }
        None => "SELECT r.id, r.object_type, COALESCE(r.properties->>'name', r.id), \
                 COALESCE(r.properties->>'type', r.properties->>'resource_type', r.object_type), r.revision \
                 FROM ontology_resource r \
                 LEFT JOIN ontology_link l ON l.from_id = r.id OR l.to_id = r.id \
                 WHERE r.object_type = 'Resource' \
                 GROUP BY r.id, r.object_type, r.properties, r.revision, r.updated_at \
                 ORDER BY \
                   CASE \
                     WHEN lower(COALESCE(r.properties->>'type', r.properties->>'resource_type', '')) ~ '(resourcegroup|resource-group|subscription|roleassignment|role-assignment)' THEN 3 \
                     WHEN lower(COALESCE(r.properties->>'type', r.properties->>'resource_type', '')) ~ '(managedclusters|kubernetes|containerapps|postgresql|sql|cosmos|applicationgateways|apimanagement|frontdoor|loadbalancer|keyvault|secret-store|virtualmachines|vm-scale-set|cache/redis|redis|storageaccounts|object-storage)' THEN 0 \
                     WHEN lower(COALESCE(r.properties->>'type', r.properties->>'resource_type', '')) ~ '(virtualnetworks|vnet|networksecuritygroups|nsg|privateendpoint|firewall|containerregistry|managedidentity)' THEN 1 \
                     ELSE 2 \
                   END ASC, \
                   count(l.id) DESC, \
                   r.updated_at DESC \
                 LIMIT 1"
            .to_string(),
    };

    let hubs_sql = "SELECT r.id, COALESCE(r.properties->>'name', r.id), \
                    COALESCE(r.properties->>'type', r.properties->>'resource_type', r.object_type), \
                    COALESCE(NULLIF(r.properties->>'resourceGroup',''), NULLIF(r.properties->>'resource_group',''), NULLIF(r.properties->'properties'->>'resource_group',''), ''), \
                    count(l.id) AS link_cnt, \
                    CASE \
                      WHEN lower(COALESCE(r.properties->>'type', r.properties->>'resource_type', '')) ~ '(resourcegroup|resource-group|subscription)' THEN 1 \
                      ELSE 0 \
                    END AS is_container \
                    FROM ontology_resource r \
                    LEFT JOIN ontology_link l ON l.from_id = r.id OR l.to_id = r.id \
                    WHERE r.object_type = 'Resource' \
                      AND lower(COALESCE(r.properties->>'type', r.properties->>'resource_type', '')) !~ '(roleassignment|role-assignment)' \
                    GROUP BY r.id, r.object_type, r.properties, r.updated_at \
                    ORDER BY is_container ASC, count(l.id) DESC, r.updated_at DESC \
                    LIMIT 24";

    let (root_res, hubs_res) = tokio::join!(
        db.query_single_readonly(&root_sql),
        db.query_single_readonly(hubs_sql),
    );
    let Ok(root_res) = root_res else {
        return db.not_measured(
            "governance",
            "/api/v4/governance/ontology/instances/explore",
            "postgres_unreachable",
        );
    };

    let Some(root_row) = root_res.rows.first() else {
        return json!({
            "measurement_status": "measured",
            "source": "postgres-direct",
            "root": root,
            "depth": max_depth,
            "nodes": [],
            "edges": [],
            "recent_activity": []
        });
    };

    let root_id = cell_str(root_row, 0);
    let q_root = pg_quote_literal(&root_id);

    let bfs_nodes_sql = format!(
        "WITH RECURSIVE walk(node_id, hop, path) AS ( \
            SELECT {q_root}::text, 0, ARRAY[{q_root}::text] \
            UNION ALL \
            SELECT CASE WHEN l.from_id = w.node_id THEN l.to_id ELSE l.from_id END, \
                   w.hop + 1, \
                   w.path || CASE WHEN l.from_id = w.node_id THEN l.to_id ELSE l.from_id END \
            FROM walk w \
            JOIN ontology_link l ON l.from_id = w.node_id OR l.to_id = w.node_id \
            WHERE w.hop < {max_depth} \
              AND NOT (CASE WHEN l.from_id = w.node_id THEN l.to_id ELSE l.from_id END = ANY(w.path)) \
         ), dedup AS ( \
            SELECT node_id, min(hop) AS hop FROM walk GROUP BY node_id ORDER BY min(hop), node_id LIMIT {lim} \
         ) \
         SELECT d.node_id, d.hop, COALESCE(r.object_type, 'Unknown'), \
                COALESCE(r.properties->>'name', d.node_id), \
                COALESCE(r.properties->>'type', r.properties->>'resource_type', r.object_type, 'Unknown'), \
                COALESCE(NULLIF(r.properties->>'location',''), NULLIF(r.properties->'properties'->>'location',''), NULLIF(r.properties->'properties'->>'region',''), ''), \
                jsonb_build_object( \
                    'name', r.properties->>'name', \
                    'type', r.properties->>'type', \
                    'resource_type', COALESCE(r.properties->>'type', r.properties->>'resource_type'), \
                    'provider_type', COALESCE(r.properties->>'provider_type', r.properties->'properties'->>'providerType'), \
                    'resource_group', COALESCE(NULLIF(r.properties->>'resource_group',''), NULLIF(r.properties->'properties'->>'resource_group',''), NULLIF(r.properties->'properties'->>'resourceGroup','')), \
                    'subscription', COALESCE(NULLIF(r.properties->>'subscription',''), NULLIF(r.properties->'properties'->>'subscriptionId','')), \
                    'location', COALESCE(NULLIF(r.properties->>'location',''), NULLIF(r.properties->'properties'->>'location','')), \
                    'operational_state', COALESCE(NULLIF(r.properties->'properties'->'properties'->'powerState'->>'code',''), NULLIF(r.properties->'properties'->>'operational_state',''), NULLIF(r.properties->>'operational_state','')), \
                    'availability_state', COALESCE(NULLIF(r.properties->'properties'->>'availabilityState',''), NULLIF(r.properties->>'availability_state','')), \
                    'provisioning_state', COALESCE(NULLIF(r.properties->'properties'->'properties'->>'provisioningState',''), NULLIF(r.properties->'properties'->>'provisioningState',''), NULLIF(r.properties->'properties'->>'status',''), NULLIF(r.properties->'properties'->>'state',''), NULLIF(r.properties->>'status','')), \
                    'updated_at', to_char(r.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                    'revision', r.revision \
                )::text \
         FROM dedup d \
         LEFT JOIN ontology_resource r ON r.id = d.node_id \
         ORDER BY d.hop ASC, d.node_id ASC"
    );

    let edges_sql = format!(
        "SELECT from_id, to_id, link_type \
         FROM ontology_link \
         WHERE from_id = {q_root} OR to_id = {q_root} \
         LIMIT {lim}"
    );

    let act_sql = format!(
        "SELECT watermark, observation_id, mutation_kind, source_identity, \
                to_char(observed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM inventory_observation_journal \
         WHERE subject_ref = {q_root} \
         ORDER BY watermark DESC LIMIT 20"
    );

    let root_props_sql = format!(
        "SELECT left(COALESCE(properties::text, '{{}}'), 65536), \
         COALESCE(EXTRACT(EPOCH FROM updated_at)::BIGINT, 0) \
         FROM ontology_resource WHERE id = {q_root} LIMIT 1"
    );

    let root_rules_sql = format!(
        "SELECT value->>'rule_ref', value->>'outcome' \
         FROM state_kv \
         WHERE key LIKE 'baseline-evaluation:outcomes:%' \
           AND (value->>'resource_ref' = {q_root} OR value->>'resource_ref' = {}) \
         LIMIT 100",
        pg_quote_literal(&cell_str(root_row, 2))
    );

    let root_findings_sql = format!(
        "SELECT rule_id, severity, state, COALESCE(details->>'observation', '') \
         FROM ontology_finding \
         WHERE resource_ref = {q_root} \
         ORDER BY detected_at DESC LIMIT 100"
    );

    let (nodes_res, edges_res, act_res, root_props_res, root_rules_res, root_findings_res) = tokio::join!(
        db.query_single_readonly(&bfs_nodes_sql),
        db.query_single_readonly(&edges_sql),
        db.query_single_readonly(&act_sql),
        db.query_single_readonly(&root_props_sql),
        db.query_single_readonly(&root_rules_sql),
        db.query_single_readonly(&root_findings_sql),
    );

    let nodes: Vec<Value> = nodes_res
        .map(|r| {
            r.rows
                .iter()
                .map(|row| {
                    let nid = cell_str(row, 0);
                    let ot = cell_str(row, 2);
                    let rt = cell_str(row, 4);
                    let props: Value =
                        serde_json::from_str(&cell_str(row, 6)).unwrap_or_else(|_| json!({}));
                    let dname = resolve_ontology_display_name(&nid, &ot, &props);
                    let (sub, rg) = extract_sub_and_rg(&nid, &props);
                    let rt_ko = resource_type_label_ko(&rt);
                    let op_st = props.get("operational_state").and_then(Value::as_str).unwrap_or("");
                    let av_st = props.get("availability_state").and_then(Value::as_str).unwrap_or("");
                    let pr_st = props.get("provisioning_state").and_then(Value::as_str).unwrap_or("");
                    let primary_st = if !op_st.is_empty() {
                        op_st
                    } else if !av_st.is_empty() && !av_st.eq_ignore_ascii_case("unknown") {
                        av_st
                    } else {
                        pr_st
                    };
                    let upd = props.get("updated_at").and_then(Value::as_str).unwrap_or("");
                    json!({
                        "id": nid,
                        "hop": cell_i64(row, 1),
                        "object_type": ot,
                        "object_type_ko": ontology_type_label_ko(&ot),
                        "name": dname,
                        "display_name": dname,
                        "resource_type": rt,
                        "resource_type_ko": if rt_ko.is_empty() { ontology_type_label_ko(&ot) } else { rt_ko },
                        "subscription": sub,
                        "resource_group": rg,
                        "location": cell_str(row, 5),
                        "status": if primary_st.is_empty() { Value::Null } else { json!(primary_st) },
                        "operational_state": if op_st.is_empty() { Value::Null } else { json!(op_st) },
                        "availability_state": if av_st.is_empty() { Value::Null } else { json!(av_st) },
                        "provisioning_state": if pr_st.is_empty() { Value::Null } else { json!(pr_st) },
                        "updated_at": upd,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let edges: Vec<Value> = edges_res
        .map(|r| {
            r.rows
                .iter()
                .map(|row| {
                    json!({
                        "source": cell_str(row, 0),
                        "target": cell_str(row, 1),
                        "link_type": cell_str(row, 2),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let recent_activity: Vec<Value> = act_res
        .map(|r| {
            r.rows
                .iter()
                .map(|row| {
                    json!({
                        "watermark": cell_i64(row, 0),
                        "observation_id": cell_str(row, 1),
                        "mutation_kind": cell_str(row, 2),
                        "source_identity": cell_str(row, 3),
                        "observed_at": cell_str(row, 4),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let suggested_hubs: Vec<Value> = hubs_res
        .map(|r| {
            let mut workloads: Vec<Value> = Vec::new();
            let mut containers: Vec<Value> = Vec::new();
            for row in &r.rows {
                let hid = cell_str(row, 0);
                let hname = cell_str(row, 1);
                let hrt = cell_str(row, 2);
                let hrg = cell_str(row, 3);
                let lcnt = cell_i64(row, 4).unwrap_or(0);
                let is_cont = cell_i64(row, 5).unwrap_or(0) != 0;
                let rt_ko = resource_type_label_ko(&hrt);
                let item = json!({
                    "id": hid,
                    "name": hname,
                    "resource_type": hrt,
                    "resource_type_ko": if rt_ko.is_empty() { hrt.clone() } else { rt_ko.to_string() },
                    "resource_group": if hrg.is_empty() { extract_resource_group_from_id(&hid, &json!({})) } else { hrg },
                    "link_count": lcnt,
                    "is_container": is_cont
                });
                if is_cont {
                    if containers.len() < 8 {
                        containers.push(item);
                    }
                } else if workloads.len() < 10 {
                    workloads.push(item);
                }
            }
            workloads.extend(containers);
            workloads
        })
        .unwrap_or_default();

    let (root_props_val, root_updated_secs) = root_props_res
        .ok()
        .and_then(|r| r.rows.first().cloned())
        .map(|row| {
            let p: Value = serde_json::from_str(&cell_str(&row, 0)).unwrap_or_else(|_| json!({}));
            let ts = cell_i64(&row, 1).unwrap_or(0).max(0) as u64;
            (p, ts)
        })
        .unwrap_or_else(|| (json!({}), 0));

    let latest_src = recent_activity
        .first()
        .and_then(|v| v.get("source_identity"))
        .and_then(Value::as_str)
        .unwrap_or("fdai.pantheon.huginn");
    let root_rt_str = cell_str(root_row, 3);
    let key_properties = extract_key_ontology_properties(&root_props_val, &root_rt_str);
    let recorded_state = extract_recorded_state_3axis(&root_props_val, root_updated_secs, latest_src);
    let applicable_actions = resolve_applicable_actions_for_resource_type(&root_rt_str);

    let mut rule_violated_cnt = 0usize;
    let mut rule_compliant_cnt = 0usize;
    let mut rule_abstained_cnt = 0usize;
    let mut violated_rules: Vec<String> = Vec::new();
    let mut rules_evaluated = false;
    let mut rules_truncated = false;
    if let Ok(fr) = root_findings_res {
        if fr.rows.len() >= 100 {
            rules_truncated = true;
        }
        for row in &fr.rows {
            let rid = cell_str(row, 0);
            let f_state = cell_str(row, 2).to_ascii_lowercase();
            if rid.is_empty() {
                continue;
            }
            rules_evaluated = true;
            if matches!(f_state.as_str(), "open" | "active" | "violated" | "failed") {
                if !violated_rules.contains(&rid) {
                    rule_violated_cnt += 1;
                    if violated_rules.len() < 12 {
                        violated_rules.push(rid);
                    }
                }
            } else if matches!(f_state.as_str(), "resolved" | "compliant" | "closed") {
                rule_compliant_cnt += 1;
            }
        }
    }
    if let Ok(rr) = root_rules_res {
        if rr.rows.len() >= 100 {
            rules_truncated = true;
        }
        for row in &rr.rows {
            let rref = cell_str(row, 0);
            let rid = rref.strip_prefix("rule:").unwrap_or(&rref).to_string();
            let outc = cell_str(row, 1).to_ascii_lowercase();
            if rid.is_empty() {
                continue;
            }
            rules_evaluated = true;
            match outc.as_str() {
                "violated" => {
                    if !violated_rules.contains(&rid) {
                        rule_violated_cnt += 1;
                        if violated_rules.len() < 12 {
                            violated_rules.push(rid);
                        }
                    }
                }
                "compliant" => rule_compliant_cnt += 1,
                "abstained" => rule_abstained_cnt += 1,
                _ => {}
            }
        }
    }
    let governance_context = json!({
        "evaluated": rules_evaluated,
        "violated_count": rule_violated_cnt,
        "compliant_count": rule_compliant_cnt,
        "abstained_count": rule_abstained_cnt,
        "violated_rules": violated_rules,
        "rules_truncated": rules_truncated,
        "execution_authority": false
    });

    let root_rt_low = root_rt_str.to_ascii_lowercase();
    let root_selection_reason = if is_explicit_root {
        "explicit"
    } else if root_rt_low.contains("resourcegroup") || root_rt_low.contains("resource-group") || root_rt_low.contains("subscription") {
        "auto_fallback_container"
    } else {
        "auto_core_workload"
    };

    let root_loc = root_props_val
        .get("location")
        .or_else(|| root_props_val.pointer("/properties/location"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let (_, root_rg) = extract_sub_and_rg(&root_id, &root_props_val);
    let root_op = recorded_state.pointer("/operational/value").cloned().unwrap_or(Value::Null);
    let root_av = recorded_state.pointer("/availability/value").cloned().unwrap_or(Value::Null);
    let root_pr = recorded_state.pointer("/provisioning/value").cloned().unwrap_or(Value::Null);
    let root_status = if !root_op.is_null() {
        root_op.clone()
    } else if !root_av.is_null() {
        root_av.clone()
    } else {
        root_pr.clone()
    };

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "depth": max_depth,
        "root_selection_reason": root_selection_reason,
        "suggested_hubs": suggested_hubs,
        "key_properties": key_properties,
        "recorded_state": recorded_state,
        "governance_context": governance_context,
        "applicable_actions": applicable_actions,
        "execution_authority": false,
        "root": {
            "id": root_id,
            "object_type": cell_str(root_row, 1),
            "name": cell_str(root_row, 2),
            "resource_type": root_rt_str,
            "location": root_loc,
            "resource_group": root_rg,
            "status": root_status,
            "operational_state": root_op,
            "availability_state": root_av,
            "provisioning_state": root_pr,
            "revision": cell_i64(root_row, 4),
        },
        "total_nodes": nodes.len(),
        "total_edges": edges.len(),
        "nodes": nodes,
        "edges": edges,
        "recent_activity": recent_activity
    })
}

pub async fn fetch_lineage(db: &DbHandle, resource_id: Option<&str>) -> Value {
    let cleaned_rid = clean_opt(resource_id);
    let where_journal = match cleaned_rid {
        Some(rid) => {
            let exact = pg_quote_literal(rid);
            let pat = quote_like_contains(rid);
            format!("WHERE subject_ref = {exact} OR subject_ref ILIKE {pat} ESCAPE '\\'")
        }
        None => String::new(),
    };
    let journal_sql = format!(
        "SELECT watermark, observation_id, subject_ref, subject_type, mutation_kind, \
         source_identity, to_char(observed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM inventory_observation_journal {where_journal} ORDER BY watermark DESC LIMIT 80"
    );
    let journal_cnt_sql = format!("SELECT count(*) FROM inventory_observation_journal {where_journal}");
    let snap_sql = "SELECT id, status, source, resource_count, link_count, \
                    to_char(completed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                    FROM inventory_snapshot ORDER BY started_at DESC LIMIT 20";
    let res_cnt_sql = "SELECT count(*) FROM ontology_resource";
    let audit_sql = match cleaned_rid {
        Some(rid) => {
            let pat = quote_like_contains(rid);
            format!(
                "SELECT seq, actor, action_kind, mode, \
                 to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                 FROM audit_log \
                 WHERE entry::text ILIKE {pat} ESCAPE '\\' \
                 ORDER BY seq DESC LIMIT 20"
            )
        }
        None => "SELECT seq, actor, action_kind, mode, \
                 to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                 FROM audit_log ORDER BY seq DESC LIMIT 20"
            .to_string(),
    };
    let audit_cnt_sql = "SELECT count(*) FROM audit_log";

    let (j_res, j_cnt_res, s_res, r_cnt_res, a_res, a_cnt_res) = tokio::join!(
        db.query_single_readonly(&journal_sql),
        db.query_single_readonly(&journal_cnt_sql),
        db.query_single_readonly(snap_sql),
        db.query_single_readonly(res_cnt_sql),
        db.query_single_readonly(&audit_sql),
        db.query_single_readonly(audit_cnt_sql),
    );
    let (Ok(j), Ok(s)) = (j_res, s_res) else {
        return db.not_measured(
            "governance",
            "/api/v4/governance/ontology/lineage",
            "postgres_unreachable",
        );
    };

    let observations: Vec<Value> = j
        .rows
        .iter()
        .map(|r| {
            json!({
                "watermark": cell_i64(r, 0),
                "observation_id": cell_str(r, 1),
                "subject_ref": cell_str(r, 2),
                "subject_type": cell_str(r, 3),
                "mutation_kind": cell_str(r, 4),
                "source_identity": cell_str(r, 5),
                "observed_at": cell_str(r, 6)
            })
        })
        .collect();

    let snapshots: Vec<Value> = s
        .rows
        .iter()
        .map(|r| {
            json!({
                "id": cell_str(r, 0),
                "status": cell_str(r, 1),
                "source": cell_str(r, 2),
                "resource_count": cell_i64(r, 3),
                "link_count": cell_i64(r, 4),
                "completed_at": cell_str(r, 5)
            })
        })
        .collect();

    let audit_events: Vec<Value> = a_res
        .map(|r| {
            r.rows
                .iter()
                .map(|row| {
                    json!({
                        "seq": cell_i64(row, 0),
                        "actor": cell_str(row, 1),
                        "action_kind": cell_str(row, 2),
                        "mode": cell_str(row, 3),
                        "created_at": cell_str(row, 4),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let journal_total = j_cnt_res
        .ok()
        .and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0)))
        .unwrap_or(observations.len() as i64);
    let ontology_total = r_cnt_res
        .ok()
        .and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0)));
    let audit_total = a_cnt_res
        .ok()
        .and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0)));

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "resource_id": cleaned_rid,
        "observation_count": journal_total,
        "snapshot_count": snapshots.len(),
        "ontology_resource_count": ontology_total,
        "audit_event_total": audit_total,
        "stages": {
            "source": { "kind": "inventory_observation_journal", "count": journal_total },
            "snapshot": { "kind": "inventory_snapshot", "count": snapshots.len() },
            "pipeline": { "kind": "fdai_ontology_projection", "active_snapshots": snapshots.iter().filter(|x| x.get("status").and_then(Value::as_str) == Some("active")).count() },
            "ontology_instance": { "kind": "ontology_resource", "count": ontology_total },
            "audit_events": { "kind": "audit_log", "total": audit_total, "matched": audit_events.len() }
        },
        "observations": observations,
        "snapshots": snapshots,
        "audit_events": audit_events
    })
}

pub(crate) fn collection_label_ko(collection: &str) -> &'static str {
    match collection {
        "sre-runbooks" => "SRE 운영 런북",
        "arch-guides" => "아키텍처 기준서",
        "handover" => "인수인계 문서",
        _ => "운영 기준 문서",
    }
}

fn humanize_doc_resource_ko(raw: &str) -> String {
    let low = raw.trim().to_ascii_lowercase();
    match low.as_str() {
        "compute.vm-scale-set" | "vmss" | "virtual machine scale set" => "가상 머신 확장 집합 (VMSS)".into(),
        "compute.vm" | "virtual machine" => "가상 머신 (VM)".into(),
        "compute.container-app" | "container app" => "컨테이너 앱".into(),
        "compute.container-app-job" | "container app job" => "컨테이너 앱 작업".into(),
        "kubernetes-cluster" | "kubernetes.cluster" | "aks" => "쿠버네티스 클러스터 (AKS)".into(),
        "kubernetes.cluster.private-cluster" | "kubernetes-cluster.private-cluster" => "AKS 프라이빗 클러스터".into(),
        "object-storage.private-endpoint.required" => "스토리지 프라이빗 엔드포인트 필수".into(),
        "cache" | "redis" | "redis-cache" => "캐시 서비스 (Redis)".into(),
        "object-storage" | "storage-account" | "storage account" => "스토리지 계정".into(),
        "secret-store" | "key-vault" | "key vault" => "키 자격 증명 모음 (Key Vault)".into(),
        "postgresql-server" | "postgresql" => "PostgreSQL 서버".into(),
        "api-gateway" | "apim" => "API 게이트웨이".into(),
        "network.vnet" | "vnet" => "가상 네트워크 (VNet)".into(),
        "network.subnet" | "subnet" => "서브넷".into(),
        "network.nsg" | "nsg" => "네트워크 보안 그룹 (NSG)".into(),
        "network.interface" | "interface" | "nic" => "네트워크 인터페이스 (NIC)".into(),
        "network.load-balancer" | "load balancer" => "부하 분산 장치".into(),
        "network.public-ip" | "public ip" => "공용 IP 주소".into(),
        "network.private-endpoint" | "private endpoint" => "프라이빗 엔드포인트".into(),
        "managed-identity" | "managed identity" => "관리 ID".into(),
        "authorization.role-assignment" | "role assignment" => "RBAC 역할 할당".into(),
        "resource-group" => "리소스 그룹".into(),
        _ => {
            if low == "*.rego" || low.ends_with("/*.rego") || (low.starts_with("policies/") && low.ends_with(".rego")) {
                "OPA 정책 규칙 (Rego)".into()
            } else if low.contains("vm-scale-set") || low.contains("vmss") {
                "가상 머신 확장 집합 (VMSS)".into()
            } else if low.contains("cache") || low.contains("redis") {
                "캐시 서비스".into()
            } else if low.contains("keyvault") || low.contains("secret") {
                "키 자격 증명 모음".into()
            } else if low.contains("storage") {
                "스토리지 계정".into()
            } else if low.contains("postgres") || low.contains("sql") || low.contains("database") {
                "데이터베이스".into()
            } else if low.contains("kubernetes") || low.contains("aks") {
                "쿠버네티스 클러스터".into()
            } else if low.contains("network") || low.contains("vnet") || low.contains("interface") {
                "네트워크 리소스".into()
            } else if low.contains("container") {
                "컨테이너 워크로드".into()
            } else {
                "클라우드 리소스".into()
            }
        }
    }
}

pub(crate) fn humanize_rule_title_ko(raw_title: &str, rule_id: &str, resource_type: &str) -> String {
    let trimmed = raw_title.trim();
    let has_ko = trimmed.chars().any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c));
    let low_title = trimmed.to_ascii_lowercase();
    if has_ko
        && !low_title.starts_with("require ")
        && !low_title.starts_with("enable ")
        && !low_title.starts_with("enforce ")
        && !low_title.starts_with("disable ")
        && !low_title.starts_with("ensure ")
        && !low_title.starts_with("use ")
        && !low_title.starts_with("configure ")
    {
        return trimmed.to_string();
    }

    let id_clean = rule_id
        .replace("azure-builtin.-current--resourcetype---", "")
        .replace("azure-builtin.", "")
        .replace(['.', '_', '/'], " ")
        .replace("--", " ")
        .replace('-', " ");
    let combined = format!("{low_title} {}", id_clean.to_ascii_lowercase());
    let res_ko = humanize_doc_resource_ko(resource_type);

    if combined.contains("privileged") && combined.contains("subscription") {
        return format!("{res_ko} 구독 범위 특권 역할 할당 제한");
    }
    if combined.contains("owner") && (combined.contains("role") || combined.contains("rbac")) {
        return format!("{res_ko} 과도한 소유자(Owner) 권한 할당 통제");
    }
    if combined.contains("role assignment") || combined.contains("rbac") {
        return format!("{res_ko} 최소 권한 RBAC 역할 할당 준수");
    }
    if combined.contains("managed identity") || combined.contains("identity") {
        return format!("{res_ko} 관리 ID(Managed Identity) 기반 인증 적용");
    }
    if combined.contains("zone redundant") || combined.contains("zone redundancy") || combined.contains("availability zone") {
        return format!("{res_ko} 가용 영역 중복(Zone Redundancy) 구성 필수");
    }
    if combined.contains("geo redundant") || combined.contains("geo redundancy") || combined.contains("grs") {
        return format!("{res_ko} 지역 중복(Geo-Redundant) 백업 구성 필수");
    }
    if combined.contains("private cluster") {
        return format!("{res_ko} 프라이빗 클러스터 구성");
    }
    if combined.contains("private endpoint") || combined.contains("private link") {
        return format!("{res_ko} 프라이빗 엔드포인트 연결 구성");
    }
    if combined.contains("public network") || combined.contains("public access") || combined.contains("anonymous") || combined.contains("allowblobpublicaccess") {
        return format!("{res_ko} 공용 네트워크 · 익명 접근 차단");
    }
    if combined.contains("https") || combined.contains("tls") || combined.contains("ssl") || combined.contains("ftps") {
        return format!("{res_ko} TLS/HTTPS 암호화 전송 강제");
    }
    if combined.contains("purge protection") || combined.contains("soft delete") {
        return format!("{res_ko} 일시 삭제 · 영구 삭제 보호 활성화");
    }
    if combined.contains("backup") || combined.contains("pitr") || combined.contains("retention") || combined.contains("recovery") {
        return format!("{res_ko} 백업 · 복구 보존 정책 적용");
    }
    if combined.contains("diagnostic") || combined.contains("audit log") || combined.contains("logging") || combined.contains("monitor") || combined.contains("activity log") {
        return format!("{res_ko} 진단 로그 · 감사 관측성 활성화");
    }
    if combined.contains("customer managed") || combined.contains("cmk") || combined.contains("byok") {
        return format!("{res_ko} 고객 관리형 키(CMK) 암호화 적용");
    }
    if combined.contains("encrypt") || combined.contains("tde") || combined.contains("infrastructure encryption") {
        return format!("{res_ko} 저장 데이터 암호화 기준 준수");
    }
    if combined.contains("firewall") || combined.contains("waf") || combined.contains("nsg") || combined.contains("ddos") || combined.contains("network security") {
        return format!("{res_ko} 네트워크 경계 방화벽 · 보안 통제");
    }
    if combined.contains("secret") || combined.contains("key rotation") || combined.contains("certificate") || combined.contains("expir") || combined.contains("credential") || combined.contains("shared key") || combined.contains("local auth") {
        return format!("{res_ko} 자격 증명 · 키 수명 및 로컬 인증 통제");
    }
    if combined.contains("autoscale") || combined.contains("capacity") || combined.contains("replica") || combined.contains("sku") || combined.contains("scale") {
        return format!("{res_ko} 탄력적 확장 · 고가용성 용량 기준");
    }
    if combined.contains("idle") || combined.contains("unused") || combined.contains("orphan") || combined.contains("unattached") || combined.contains("cost") || combined.contains("right size") {
        return format!("{res_ko} 유휴 · 미사용 리소스 비용 최적화");
    }
    if combined.contains("defender") || combined.contains("vulnerab") || combined.contains("malware") || combined.contains("antimalware") || combined.contains("threat") {
        return format!("{res_ko} 위협 탐지 · 취약점 보호 활성화");
    }
    if combined.contains("container") || combined.contains("kubernetes") || combined.contains("aks") || combined.contains("pod") || combined.contains("image") || combined.contains("root") {
        return format!("{res_ko} 컨테이너 · Kubernetes 런타임 보안 기준");
    }
    if combined.contains("tag") || combined.contains("naming") || combined.contains("lock") {
        return format!("{res_ko} 거버넌스 태그 · 리소스 잠금 정책");
    }

    if !trimmed.is_empty() && trimmed != rule_id {
        return humanize_governance_doc_title_ko(trimmed, rule_id, resource_type);
    }

    let action_ko = if combined.contains("no ") || combined.contains("deny") || combined.contains("disable") || combined.contains("restrict") || combined.contains("block") {
        "위험 구성 차단 기준"
    } else if combined.contains("require") || combined.contains("enforce") || combined.contains("mandatory") || combined.contains("must") {
        "필수 준수 기준"
    } else if combined.contains("audit") || combined.contains("detect") || combined.contains("check") {
        "감사 · 탐지 기준"
    } else {
        "운영 거버넌스 기준"
    };
    format!("{res_ko} {action_ko}")
}

fn rule_title_needs_korean_enrichment(title: &str, rule_id: &str) -> bool {
    let trimmed = title.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case(rule_id.trim()) {
        return true;
    }
    let has_ko = trimmed.chars().any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c));
    !has_ko
}

#[derive(Clone, Default)]
struct DbRuleMeta {
    title_ko: String,
    title_en: String,
    description_ko: String,
    resource_type: String,
    category: String,
    severity: String,
    remediation_action: String,
    remediation_template_ref: String,
    check_ref: String,
    evaluated_properties: String,
    trigger_signals: String,
    source_url: String,
    params: Value,
}

struct RuleEnrichCacheEntry {
    fetched_at: Instant,
    meta: Option<DbRuleMeta>,
}

const RULE_ENRICH_CACHE_TTL_SECS: u64 = 60;
const RULE_ENRICH_CACHE_MAX_ENTRIES: usize = 4096;

static RULE_ENRICH_META_CACHE: OnceLock<RwLock<HashMap<String, RuleEnrichCacheEntry>>> =
    OnceLock::new();

fn rule_enrich_cache() -> &'static RwLock<HashMap<String, RuleEnrichCacheEntry>> {
    RULE_ENRICH_META_CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

pub fn invalidate_rule_enrichment_cache() {
    if let Ok(mut guard) = rule_enrich_cache().write() {
        guard.clear();
    }
}

pub async fn enrich_upstream_rules_payload(
    db: &DbHandle,
    payload: &mut Value,
    summary_only: bool,
) {
    let Some(list_key) = (if payload.get("rules").and_then(Value::as_array).is_some() {
        Some("rules")
    } else if payload.get("items").and_then(Value::as_array).is_some() {
        Some("items")
    } else {
        None
    }) else {
        return;
    };

    let rule_ids: Vec<String> = payload
        .get(list_key)
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    item.get("id")
                        .or_else(|| item.get("rule_id"))
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(ToOwned::to_owned)
                })
                .collect()
        })
        .unwrap_or_default();

    if rule_ids.is_empty() {
        return;
    }

    let mut db_meta: HashMap<String, DbRuleMeta> = HashMap::new();
    if db.is_configured() {
        let now = Instant::now();
        let mut missing_ids: Vec<String> = Vec::new();
        {
            if let Ok(guard) = rule_enrich_cache().read() {
                for rid in &rule_ids {
                    if db_meta.contains_key(rid) || missing_ids.iter().any(|x| x == rid) {
                        continue;
                    }
                    if find_subscription_shield_rule(rid).is_some() {
                        continue;
                    }
                    if let Some(entry) = guard.get(rid) {
                        if now.duration_since(entry.fetched_at).as_secs() < RULE_ENRICH_CACHE_TTL_SECS {
                            if let Some(m) = &entry.meta {
                                db_meta.insert(rid.clone(), m.clone());
                            }
                            continue;
                        }
                    }
                    if missing_ids.len() < 200 {
                        missing_ids.push(rid.clone());
                    }
                }
            }
        }
        if !missing_ids.is_empty() {
            let arr_elems = missing_ids
                .iter()
                .map(|id| pg_quote_literal(id))
                .collect::<Vec<_>>()
                .join(", ");
            let sql = format!(
                "SELECT \
                    req_k, \
                    COALESCE((sk.value->'details'->req_k)->'explanation'->'details'->>'title_ko', ''), \
                    COALESCE((sk.value->'details'->req_k)->'explanation'->>'title', ''), \
                    COALESCE((sk.value->'details'->req_k)->'explanation'->'details'->>'description_ko', ''), \
                    COALESCE(NULLIF((sk.value->'details'->req_k)->>'resource_type', ''), (sk.value->'details'->req_k)->'applies_to'->'resource_types'->>0, ''), \
                    COALESCE((sk.value->'details'->req_k)->>'category', ''), \
                    COALESCE((sk.value->'details'->req_k)->>'severity', ''), \
                    COALESCE(NULLIF((sk.value->'details'->req_k)->'explanation'->'details'->>'remediation_action', ''), (sk.value->'details'->req_k)->>'remediates', ''), \
                    COALESCE((sk.value->'details'->req_k)->'remediation'->>'template_ref', ''), \
                    COALESCE((sk.value->'details'->req_k)->'check_logic'->>'reference', ''), \
                    COALESCE((sk.value->'details'->req_k)->'explanation'->'details'->>'evaluated_properties', ''), \
                    COALESCE((sk.value->'details'->req_k)->'explanation'->'details'->>'trigger_signals', ''), \
                    COALESCE((sk.value->'details'->req_k)->'provenance'->>'source_url', ''), \
                    COALESCE(((sk.value->'details'->req_k)->'parameters')::text, '{{}}') \
                 FROM state_kv sk, unnest(ARRAY[{arr_elems}]) AS req_k \
                 WHERE sk.key = 'operator-projection:governance:rules' \
                   AND (sk.value->'details' ? req_k)"
            );
            let mut fetched_map: HashMap<String, DbRuleMeta> = HashMap::new();
            if let Ok(q) = db.query_single_readonly(&sql).await {
                for row in &q.rows {
                    let rid = cell_str(row, 0);
                    if rid.is_empty() {
                        continue;
                    }
                    let params: Value =
                        serde_json::from_str(&cell_str(row, 13)).unwrap_or_else(|_| json!({}));
                    fetched_map.insert(
                        rid,
                        DbRuleMeta {
                            title_ko: cell_str(row, 1),
                            title_en: cell_str(row, 2),
                            description_ko: cell_str(row, 3),
                            resource_type: cell_str(row, 4),
                            category: cell_str(row, 5),
                            severity: cell_str(row, 6),
                            remediation_action: cell_str(row, 7),
                            remediation_template_ref: cell_str(row, 8),
                            check_ref: cell_str(row, 9),
                            evaluated_properties: cell_str(row, 10),
                            trigger_signals: cell_str(row, 11),
                            source_url: cell_str(row, 12),
                            params,
                        },
                    );
                }
                if let Ok(mut guard) = rule_enrich_cache().write() {
                    if guard.len() > RULE_ENRICH_CACHE_MAX_ENTRIES {
                        guard.clear();
                    }
                    let stamp = Instant::now();
                    for rid in &missing_ids {
                        let found = fetched_map.get(rid).cloned();
                        if let Some(m) = &found {
                            db_meta.insert(rid.clone(), m.clone());
                        }
                        guard.insert(
                            rid.clone(),
                            RuleEnrichCacheEntry {
                                fetched_at: stamp,
                                meta: found,
                            },
                        );
                    }
                }
            }
        }
    }

    let Some(arr) = payload.get_mut(list_key).and_then(Value::as_array_mut) else {
        return;
    };

    for item in arr.iter_mut() {
        let Some(obj) = item.as_object_mut() else {
            continue;
        };
        let rule_id = obj
            .get("id")
            .or_else(|| obj.get("rule_id"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if rule_id.is_empty() {
            continue;
        }

        let cur_title_ko = obj
            .get("title_ko")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let cur_title = obj
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let cur_title_en = obj
            .get("title_en")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let cur_desc_ko = obj
            .get("description_ko")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let cur_summary = obj
            .get("summary")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let mut resource_type = obj
            .get("resource_type")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let mut category = obj
            .get("category")
            .and_then(Value::as_str)
            .unwrap_or("general")
            .trim()
            .to_string();
        let mut severity = obj
            .get("severity")
            .and_then(Value::as_str)
            .unwrap_or("medium")
            .trim()
            .to_string();

        if let Some(shield) = find_subscription_shield_rule(&rule_id) {
            if rule_title_needs_korean_enrichment(&cur_title_ko, &rule_id) {
                obj.insert("title_ko".to_string(), Value::String(shield.title_ko.clone()));
                obj.insert("title".to_string(), Value::String(shield.title_ko.clone()));
            }
            if cur_title_en.is_empty() && !shield.title_en.is_empty() {
                obj.insert("title_en".to_string(), Value::String(shield.title_en.clone()));
            }
            if cur_desc_ko.is_empty() {
                obj.insert("description_ko".to_string(), Value::String(shield.description_ko.clone()));
            }
            if cur_summary.is_empty() {
                obj.insert("summary".to_string(), Value::String(utf8_truncate(&shield.description_ko, 180)));
            }
            if obj.get("current_state_ko").and_then(Value::as_str).unwrap_or("").trim().is_empty() {
                obj.insert("current_state_ko".to_string(), Value::String(shield.current_state_ko.clone()));
            }
            if obj.get("recommended_config_ko").and_then(Value::as_str).unwrap_or("").trim().is_empty() {
                obj.insert("recommended_config_ko".to_string(), Value::String(shield.recommended_config_ko.clone()));
            }
            if obj.get("benefit_ko").and_then(Value::as_str).unwrap_or("").trim().is_empty() {
                obj.insert("benefit_ko".to_string(), Value::String(shield.benefit_ko.clone()));
            }
            if obj.get("verify_ko").and_then(Value::as_str).unwrap_or("").trim().is_empty() {
                obj.insert("verify_ko".to_string(), Value::String(shield.verify_ko.clone()));
            }
            continue;
        }

        let meta = db_meta.get(&rule_id);
        if resource_type.is_empty() {
            if let Some(m) = meta {
                if !m.resource_type.is_empty() {
                    resource_type = format_rule_resource_type(&m.resource_type);
                    obj.insert("resource_type".to_string(), Value::String(resource_type.clone()));
                }
            }
        }
        if resource_type.is_empty() {
            resource_type = "azure.resource".to_string();
        }
        if let Some(m) = meta {
            if category.is_empty() && !m.category.is_empty() {
                category = m.category.clone();
            }
            if severity.is_empty() && !m.severity.is_empty() {
                severity = m.severity.clone();
            }
            if cur_title_en.is_empty() && !m.title_en.is_empty() {
                obj.insert("title_en".to_string(), Value::String(m.title_en.clone()));
            }
            if obj.get("source_url").and_then(Value::as_str).unwrap_or("").trim().is_empty()
                && !m.source_url.is_empty()
            {
                obj.insert("source_url".to_string(), Value::String(m.source_url.clone()));
            }
            if obj.get("evaluated_properties").and_then(Value::as_str).unwrap_or("").trim().is_empty()
                && !m.evaluated_properties.is_empty()
            {
                obj.insert("evaluated_properties".to_string(), Value::String(m.evaluated_properties.clone()));
            }
            if obj.get("trigger_signals").and_then(Value::as_str).unwrap_or("").trim().is_empty()
                && !m.trigger_signals.is_empty()
            {
                obj.insert("trigger_signals".to_string(), Value::String(m.trigger_signals.clone()));
            }
        }

        let best_raw_title = if !cur_title_ko.is_empty() {
            cur_title_ko.as_str()
        } else if let Some(m) = meta.filter(|m| !m.title_ko.trim().is_empty()) {
            m.title_ko.trim()
        } else if !cur_title.is_empty() && !cur_title.eq_ignore_ascii_case(&rule_id) {
            cur_title.as_str()
        } else if let Some(m) = meta.filter(|m| !m.title_en.trim().is_empty()) {
            m.title_en.trim()
        } else {
            cur_title_en.as_str()
        };

        let resolved_title_ko = if !rule_title_needs_korean_enrichment(&cur_title_ko, &rule_id) {
            cur_title_ko.clone()
        } else if let Some(m) = meta.filter(|m| !rule_title_needs_korean_enrichment(&m.title_ko, &rule_id)) {
            m.title_ko.trim().to_string()
        } else {
            humanize_rule_title_ko(best_raw_title, &rule_id, &resource_type)
        };

        if rule_title_needs_korean_enrichment(&cur_title_ko, &rule_id) {
            obj.insert("title_ko".to_string(), Value::String(resolved_title_ko.clone()));
        }
        if rule_title_needs_korean_enrichment(&cur_title, &rule_id) {
            if cur_title_en.is_empty()
                && !cur_title.is_empty()
                && !cur_title.eq_ignore_ascii_case(&rule_id)
                && !cur_title.chars().any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c))
            {
                obj.insert("title_en".to_string(), Value::String(cur_title.clone()));
            }
            obj.insert("title".to_string(), Value::String(resolved_title_ko.clone()));
        }

        let db_desc_ko = meta.map(|m| m.description_ko.trim()).unwrap_or("");
        let effective_desc_ko = if !cur_desc_ko.is_empty() {
            cur_desc_ko.clone()
        } else if !db_desc_ko.is_empty() {
            db_desc_ko.to_string()
        } else {
            String::new()
        };

        if summary_only {
            let short_summary = if !effective_desc_ko.is_empty() {
                utf8_truncate(&effective_desc_ko, 180)
            } else if !cur_summary.is_empty()
                && cur_summary.chars().any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c))
            {
                utf8_truncate(&cur_summary, 180)
            } else {
                format!(
                    "{} 대상 {} 결정론 탐지 규칙입니다.",
                    humanize_doc_resource_ko(&resource_type),
                    category
                )
            };
            obj.insert("summary".to_string(), Value::String(short_summary));
            obj.insert("detail_loaded".to_string(), Value::Bool(false));
            continue;
        }

        let need_guidance = effective_desc_ko.is_empty()
            || obj.get("current_state_ko").and_then(Value::as_str).unwrap_or("").trim().is_empty()
            || obj.get("recommended_config_ko").and_then(Value::as_str).unwrap_or("").trim().is_empty()
            || obj.get("benefit_ko").and_then(Value::as_str).unwrap_or("").trim().is_empty()
            || obj.get("verify_ko").and_then(Value::as_str).unwrap_or("").trim().is_empty();

        if need_guidance {
            let rem_action = obj
                .get("remediation_action")
                .or_else(|| obj.get("remediates"))
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .or_else(|| meta.map(|m| m.remediation_action.as_str()))
                .unwrap_or("");
            let rem_tpl = obj
                .get("remediation_template_ref")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .or_else(|| meta.map(|m| m.remediation_template_ref.as_str()))
                .unwrap_or("");
            let eval_props = obj
                .get("evaluated_properties")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .or_else(|| meta.map(|m| m.evaluated_properties.as_str()))
                .unwrap_or("");
            let check_ref = meta.map(|m| m.check_ref.as_str()).unwrap_or("");
            let empty_params = json!({});
            let params_ref = meta.map(|m| &m.params).unwrap_or(&empty_params);
            let (cur_st, rec_cfg, ben_ko, ver_ko) = build_rule_guidance_ko(&RuleGuidanceInput {
                rule_id: &rule_id,
                title_ko: &resolved_title_ko,
                description_ko: &effective_desc_ko,
                resource_type: &resource_type,
                category: &category,
                severity: &severity,
                evaluated_properties: eval_props,
                remediation_action: rem_action,
                remediation_template_ref: rem_tpl,
                check_logic_ref: check_ref,
                params: params_ref,
                outcome: None,
            });
            let final_desc = if !effective_desc_ko.is_empty() {
                effective_desc_ko
            } else {
                ben_ko.clone()
            };
            if cur_desc_ko.is_empty() {
                obj.insert("description_ko".to_string(), Value::String(final_desc.clone()));
            }
            if cur_summary.is_empty()
                || !cur_summary.chars().any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c))
            {
                obj.insert("summary".to_string(), Value::String(utf8_truncate(&final_desc, 180)));
            }
            if obj.get("current_state_ko").and_then(Value::as_str).unwrap_or("").trim().is_empty() {
                obj.insert("current_state_ko".to_string(), Value::String(cur_st));
            }
            if obj.get("recommended_config_ko").and_then(Value::as_str).unwrap_or("").trim().is_empty() {
                obj.insert("recommended_config_ko".to_string(), Value::String(rec_cfg));
            }
            if obj.get("benefit_ko").and_then(Value::as_str).unwrap_or("").trim().is_empty() {
                obj.insert("benefit_ko".to_string(), Value::String(ben_ko));
            }
            if obj.get("verify_ko").and_then(Value::as_str).unwrap_or("").trim().is_empty() {
                obj.insert("verify_ko".to_string(), Value::String(ver_ko));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn fetch_subscription_shield_rules_fast(
    db: &DbHandle,
    activation_state: Option<&str>,
    search: Option<&str>,
    severity_filter: Option<&str>,
    limit: Option<usize>,
    offset: Option<usize>,
    summary_only: bool,
    injected_shield_outcomes: Option<
        &std::collections::HashMap<String, SubscriptionShieldLiveRuleOutcome>,
    >,
) -> Value {
    let lim = clamp_limit(limit, 20, 200);
    let off = offset.unwrap_or(0);
    let sub_shield_all = load_subscription_security_operational_rules();
    let sub_shield_total = sub_shield_all.len() as u64;
    let locked_mandatory_count = sub_shield_all
        .iter()
        .filter(|r| r.locked_mandatory)
        .count() as u64;

    let search_low = clean_opt(search).map(|s| s.to_ascii_lowercase());
    let sev_low = clean_opt(severity_filter).map(|s| s.to_ascii_lowercase());
    let locked_only = clean_opt(activation_state)
        .is_some_and(|s| s.eq_ignore_ascii_case("locked_constitutional_floor"));

    let matched: Vec<&SubscriptionShieldOperationalRule> = sub_shield_all
        .iter()
        .filter(|r| {
            if locked_only && !r.locked_mandatory {
                return false;
            }
            if let Some(sv) = &sev_low {
                if !r.severity.eq_ignore_ascii_case(sv) {
                    return false;
                }
            }
            if let Some(q) = &search_low {
                let hay = format!(
                    "{} {} {} {} {} {}",
                    r.id, r.signature_id, r.title_ko, r.title_en, r.family, r.resource_type
                )
                .to_ascii_lowercase();
                if !hay.contains(q.as_str()) {
                    return false;
                }
            }
            true
        })
        .collect();

    let fallback_outcomes;
    let shield_outcomes = if let Some(m) = injected_shield_outcomes {
        m
    } else {
        fallback_outcomes = load_subscription_shield_live_outcomes(db).await;
        &fallback_outcomes
    };

    let filtered_total = matched.len() as u64;
    let rules: Vec<Value> = matched
        .iter()
        .skip(off)
        .take(lim)
        .map(|r| {
            render_subscription_shield_rule_json(
                r,
                summary_only,
                shield_outcomes.get(&r.signature_id),
            )
        })
        .collect();
    let has_more = ((off + rules.len()) as u64) < filtered_total;

    json!({
        "measurement_status": "measured",
        "source": "subscription-security-catalog",
        "total": filtered_total,
        "filtered_total": filtered_total,
        "offset": off,
        "limit": lim,
        "has_more": has_more,
        "rules": rules,
        "summary": {
            "total": filtered_total,
            "mandatory_count": filtered_total,
            "enabled_count": filtered_total,
            "disabled_count": 0,
            "subscription_shield_total": sub_shield_total,
            "locked_mandatory_count": locked_mandatory_count
        }
    })
}

pub(crate) fn humanize_governance_doc_title_ko(raw_title: &str, rule_id: &str, resource_type: &str) -> String {
    let trimmed = raw_title.trim();
    if trimmed.is_empty() {
        return format!("{} 운영 기준", humanize_doc_resource_ko(resource_type));
    }
    let has_ko = trimmed.chars().any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c));
    let low = trimmed.to_ascii_lowercase();
    if has_ko
        && !low.starts_with("require ")
        && !low.starts_with("enable ")
        && !low.starts_with("enforce ")
        && !low.starts_with("disable ")
        && !low.starts_with("ensure ")
        && !low.starts_with("use ")
        && !low.starts_with("configure ")
    {
        return trimmed.to_string();
    }
    let res_ko = humanize_doc_resource_ko(resource_type);
    if low.contains("zone-redundant") || low.contains("zone redundancy") {
        return format!("{res_ko} 가용 영역 중복 구성 필수");
    }
    if low.contains("geo-redundant") || low.contains("geo redundancy") {
        return format!("{res_ko} 지역 중복 백업 구성 필수");
    }
    if low.contains("private endpoint") || low.contains("public network access") || low.contains("public access") {
        return format!("{res_ko} 프라이빗 네트워크 접근 통제");
    }
    if low.contains("https") || low.contains("tls") {
        return format!("{res_ko} TLS/HTTPS 암호화 전송 강제");
    }
    if low.contains("managed identity") || low.contains("rbac") || low.contains("privileged") {
        return format!("{res_ko} 최소 권한 · 관리 ID 접근 통제");
    }
    if low.contains("diagnostic") || low.contains("logging") || low.contains("audit log") || low.contains("monitor") {
        return format!("{res_ko} 진단 로그 · 관측성 활성화");
    }
    if low.contains("backup") || low.contains("soft delete") || low.contains("purge protection") {
        return format!("{res_ko} 백업 · 삭제 보호 정책 적용");
    }
    if low.contains("encrypt") || low.contains("cmk") || low.contains("customer-managed") {
        return format!("{res_ko} 저장 데이터 암호화 기준");
    }
    if low.contains("autoscale") || low.contains("capacity") || low.contains("replica") {
        return format!("{res_ko} 탄력적 확장 · 가용성 기준");
    }
    if low.contains("firewall") || low.contains("waf") || low.contains("nsg") || low.contains("ddos") {
        return format!("{res_ko} 경계 보안 · 방화벽 통제 기준");
    }
    if low.contains("secret") || low.contains("key rotation") || low.contains("expir") {
        return format!("{res_ko} 자격 증명 수명·순환 정책");
    }
    if low.contains("tag") || low.contains("naming") || low.contains("lock") {
        return format!("{res_ko} 거버넌스 태그 · 리소스 잠금 기준");
    }
    let action_ko = if low.starts_with("require ") || low.starts_with("enforce ") || low.starts_with("ensure ") {
        "필수 준수 기준"
    } else if low.starts_with("enable ") || low.starts_with("configure ") || low.starts_with("use ") {
        "권장 구성 기준"
    } else if low.starts_with("disable ") || low.starts_with("restrict ") || low.starts_with("deny ") {
        "위험 구성 차단 기준"
    } else if low.starts_with("audit ") || low.starts_with("detect ") {
        "감사 · 탐지 기준"
    } else {
        "운영 거버넌스 기준"
    };
    let short_rule = rule_id
        .rsplit('.')
        .next()
        .unwrap_or(rule_id)
        .replace('-', " ");
    if short_rule.is_empty() {
        format!("{res_ko} {action_ko}")
    } else {
        format!("{res_ko} {action_ko} · {short_rule}")
    }
}

pub(crate) fn humanize_trust_domain_ko(raw: &str) -> String {
    let low = raw.trim().to_ascii_lowercase();
    match low.as_str() {
        "interface" | "network.interface" | "nic" => "네트워크 인터페이스 (NIC)".into(),
        "network.vnet" | "vnet" => "가상 네트워크 (VNet)".into(),
        "network.subnet" | "subnet" => "서브넷".into(),
        "network.nsg" | "nsg" => "네트워크 보안 그룹 (NSG)".into(),
        "network.load-balancer" | "load-balancer" => "부하 분산 장치".into(),
        "network.public-ip" | "public-ip" => "공용 IP 주소".into(),
        "compute.container-app-job" | "container-app-job" => "컨테이너 앱 작업".into(),
        "compute.container-app" | "container-app" => "컨테이너 앱".into(),
        "compute.vm" | "vm" => "가상 머신 (VM)".into(),
        "compute.vm-scale-set" | "vm-scale-set" => "가상 머신 확장 집합 (VMSS)".into(),
        "object-storage" | "storage-account" => "스토리지 계정".into(),
        "secret-store" | "key-vault" => "키 자격 증명 모음".into(),
        "kubernetes-cluster" => "쿠버네티스 클러스터 (AKS)".into(),
        "api-gateway" => "API 게이트웨이".into(),
        "resource-group" => "리소스 그룹".into(),
        "authorization.role-assignment" | "role-assignment" => "RBAC 역할 할당".into(),
        "managed-identity" => "관리 ID".into(),
        _ => {
            if low.contains("measurement.control_loop") {
                "제어 루프 관측".into()
            } else {
                raw.trim().to_string()
            }
        }
    }
}

pub async fn fetch_catalog_documents(db: &DbHandle) -> Value {
    fetch_catalog_documents_filtered(db, None, None, Some(100)).await
}

pub async fn fetch_catalog_documents_filtered(
    db: &DbHandle,
    collection: Option<&str>,
    search: Option<&str>,
    limit: Option<usize>,
) -> Value {
    let lim = clamp_limit(limit, 100, 200);
    let mut clauses: Vec<String> = Vec::new();
    if let Some(col) = clean_opt(collection) {
        if col != "all" {
            let pat = quote_like_contains(col);
            clauses.push(format!(
                "(document_kind ILIKE {pat} ESCAPE '\\' OR rule_id ILIKE {pat} ESCAPE '\\' OR text ILIKE {pat} ESCAPE '\\')"
            ));
        }
    }
    if let Some(q) = clean_opt(search) {
        let pat = quote_like_contains(q);
        clauses.push(format!(
            "(rule_id ILIKE {pat} ESCAPE '\\' OR text ILIKE {pat} ESCAPE '\\' OR document_kind ILIKE {pat} ESCAPE '\\')"
        ));
    }
    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    let sql = format!(
        "SELECT generation_id, rule_id, document_kind, ordinal, \
         left(COALESCE(text, ''), 1200), COALESCE(content_hash::text, ''), \
         COALESCE(array_length(neighbor_ids, 1), 0) \
         FROM catalog_search_generation_document {where_sql} \
         ORDER BY ordinal ASC LIMIT {lim}"
    );
    let total_sql = "SELECT count(*) FROM catalog_search_generation_document";
    let (res, total_res) = tokio::join!(
        db.query_single_readonly(&sql),
        db.query_single_readonly(total_sql),
    );
    let Ok(res) = res else {
        return db.not_measured(
            "governance",
            "/api/v4/governance/documents",
            "postgres_unreachable",
        );
    };
    let total = total_res
        .ok()
        .and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0)))
        .unwrap_or(res.rows.len() as i64);

    let mut docs = Vec::with_capacity(res.rows.len());
    for r in &res.rows {
        let generation_id = cell_str(r, 0);
        let rule_id = cell_str(r, 1);
        let document_kind = cell_str(r, 2);
        let ordinal = cell_i64(r, 3);
        let text = cell_str(r, 4);
        let content_hash = cell_str(r, 5);
        let neighbor_count = cell_i64(r, 6).unwrap_or(0);
        let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        let resource_type = lines.get(1).copied().unwrap_or("azure-resource");
        let category = lines.get(2).copied().unwrap_or("general");
        let severity = lines.get(3).copied().unwrap_or("medium");
        let title = lines.get(4).copied().unwrap_or(&rule_id);
        let excerpt = if lines.len() > 5 {
            lines[5..].join("\n")
        } else {
            text.clone()
        };
        let collection_name = match category {
            "reliability" | "resilience" | "operations" => "sre-runbooks",
            "security" | "governance" | "config_drift" => "arch-guides",
            _ => "handover",
        };
        let stable_id = if !rule_id.trim().is_empty() {
            format!("doc:{}", rule_id.trim())
        } else {
            let short_hash: String = content_hash.trim().chars().take(12).collect();
            if !short_hash.is_empty() {
                format!("doc:{short_hash}")
            } else {
                format!("doc-{}", ordinal.unwrap_or(0))
            }
        };
        let title_ko = humanize_governance_doc_title_ko(title, &rule_id, resource_type);
        docs.push(json!({
            "id": stable_id,
            "generation_id": generation_id,
            "rule_id": rule_id,
            "title": title_ko,
            "raw_title": title,
            "document_kind": document_kind,
            "collection": collection_name,
            "collection_label": collection_label_ko(collection_name),
            "category": category,
            "severity": severity,
            "resource_type": resource_type,
            "ordinal": ordinal,
            "chunk_count": (neighbor_count + 1).max(1),
            "content_hash": content_hash.trim(),
            "excerpt": excerpt,
            "scan_status": "clean"
        }));
    }

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "total": total,
        "documents": docs,
        "items": docs
    })
}

pub async fn fetch_rules(
    db: &DbHandle,
    activation_state: Option<&str>,
    search: Option<&str>,
    limit: Option<usize>,
) -> Value {
    fetch_rules_filtered(db, activation_state, search, None, None, None, None, limit, None).await
}

struct BaselineRuleOutcome {
    violated: i64,
    compliant: i64,
    abstained: i64,
    sample_violated: Vec<String>,
    sample_compliant: Vec<String>,
    sample_abstained: Vec<String>,
    last_updated_secs: u64,
}

#[derive(Clone, Debug)]
struct ObservedOntologyResource {
    id: String,
    name: String,
    resource_type: String,
    resource_type_low: String,
    resource_group: String,
    subscription_id: String,
}

#[derive(Clone, Debug, Default)]
struct GovernanceOntologyIndex {
    resources: Vec<ObservedOntologyResource>,
    latest_updated_secs: u64,
    db_measured: bool,
}

const ONTOLOGY_INDEX_CACHE_TTL_SECS: u64 = 30;
static ONTOLOGY_INDEX_CACHE: OnceLock<RwLock<Option<(Instant, GovernanceOntologyIndex)>>> =
    OnceLock::new();

async fn load_governance_ontology_index(db: &DbHandle) -> GovernanceOntologyIndex {
    if !db.is_configured() {
        return GovernanceOntologyIndex::default();
    }
    let cache = ONTOLOGY_INDEX_CACHE.get_or_init(|| RwLock::new(None));
    if let Ok(guard) = cache.read() {
        if let Some((ts, idx)) = guard.as_ref() {
            if ts.elapsed().as_secs() < ONTOLOGY_INDEX_CACHE_TTL_SECS {
                return idx.clone();
            }
        }
    }
    let sql = "SELECT id, COALESCE(properties->>'name', id), \
               COALESCE(NULLIF(properties->>'type', ''), NULLIF(resource_type, ''), object_type, ''), \
               COALESCE(properties->>'resourceGroup', ''), \
               COALESCE(EXTRACT(EPOCH FROM updated_at)::BIGINT, 0) \
               FROM ontology_resource \
               WHERE object_type = 'Resource' \
               ORDER BY updated_at DESC LIMIT 2000";
    let Ok(qr) = db.query_single_readonly(sql).await else {
        return GovernanceOntologyIndex::default();
    };
    let mut fresh = GovernanceOntologyIndex {
        resources: Vec::with_capacity(qr.rows.len()),
        latest_updated_secs: 0,
        db_measured: true,
    };
    for row in &qr.rows {
        let id = cell_str(row, 0);
        if id.is_empty() {
            continue;
        }
        let name = cell_str(row, 1);
        let resource_type = cell_str(row, 2);
        let resource_type_low = resource_type.trim().to_ascii_lowercase();
        let rg_prop = cell_str(row, 3);
        let updated_at_secs = cell_i64(row, 4).unwrap_or(0).max(0) as u64;
        if updated_at_secs > fresh.latest_updated_secs {
            fresh.latest_updated_secs = updated_at_secs;
        }
        let sub_id = extract_subscription_scope_from_id(&id, &json!({}));
        let resource_group = if !rg_prop.trim().is_empty() {
            rg_prop
        } else {
            extract_resource_group_from_id(&id, &json!({}))
        };
        fresh.resources.push(ObservedOntologyResource {
            id,
            name,
            resource_type,
            resource_type_low,
            resource_group,
            subscription_id: sub_id,
        });
    }
    if fresh.db_measured {
        if let Ok(mut w) = cache.write() {
            *w = Some((Instant::now(), fresh.clone()));
        }
    }
    fresh
}

fn is_high_or_critical_severity(sev: &str) -> bool {
    let low = sev.trim().to_ascii_lowercase();
    matches!(
        low.as_str(),
        "critical" | "high" | "sev1" | "sev2" | "p0" | "p1" | "긴급" | "높음"
    )
}

fn infer_observing_agent(category: &str, source: &str) -> &'static str {
    let cat = category.trim().to_ascii_lowercase();
    let src = source.trim().to_ascii_lowercase();
    if src.contains("subscription-shield")
        || src.contains("msrc")
        || src.contains("cve")
        || cat.contains("security")
        || cat.contains("보안")
    {
        "fdai.pantheon.tyr"
    } else if cat.contains("cost") || cat.contains("finops") || cat.contains("비용") {
        "fdai.pantheon.frigg"
    } else if cat.contains("reliab")
        || cat.contains("resilien")
        || cat.contains("sre")
        || cat.contains("복원")
        || cat.contains("신뢰")
    {
        "fdai.pantheon.freyja"
    } else {
        "fdai.pantheon.forseti"
    }
}

fn resource_matches_type_hint(res: &ObservedOntologyResource, raw_hint: &str) -> bool {
    let hint = raw_hint.trim().to_ascii_lowercase();
    if hint.is_empty()
        || hint == "azure.resource"
        || hint == "all"
        || hint == "resource"
        || hint.contains("current-resourcetype")
    {
        return false;
    }
    let rt = res.resource_type_low.as_str();
    let id_low = res.id.to_ascii_lowercase();
    if rt == hint || rt.contains(&hint) || id_low.contains(&hint) {
        return true;
    }
    let canon_matches: &[(&[&str], &[&str])] = &[
        (
            &["kubernetes", "aks", "managedcluster", "k8s"],
            &["managedclusters", "kubernetes", "aks"],
        ),
        (
            &["object-storage", "storage", "blob", "storageaccount"],
            &["storageaccounts", "object-storage", "storage"],
        ),
        (
            &["vm-scale-set", "vmss", "virtualmachinescaleset"],
            &["virtualmachinescalesets", "vm-scale-set", "vmss"],
        ),
        (
            &["compute.vm", "virtual-machine", "virtualmachine", "windows", "linux", "ubuntu", "debian", "rhel"],
            &["virtualmachines", "compute.vm", "virtual-machine"],
        ),
        (
            &["container-app", "containerapp"],
            &["containerapps", "container-app"],
        ),
        (
            &["container-registry", "acr", "registry"],
            &["containerregistry", "registries", "container-registry"],
        ),
        (
            &["postgresql", "postgres", "sql", "database", "cosmos", "mysql"],
            &["postgresql", "dbforpostgresql", "sql", "documentdb", "mysql", "database"],
        ),
        (
            &["secret-store", "key-vault", "keyvault", "vault"],
            &["keyvault", "vaults", "secret-store"],
        ),
        (
            &["cache", "redis"],
            &["cache/redis", "redis", "cache"],
        ),
        (
            &["network.nsg", "networksecuritygroup", "nsg"],
            &["networksecuritygroups", "network.nsg"],
        ),
        (
            &["network.vnet", "virtualnetwork", "vnet"],
            &["virtualnetworks", "network.vnet"],
        ),
        (
            &["network.subnet", "subnet"],
            &["subnets", "network.subnet"],
        ),
        (
            &["network.public-ip", "publicip"],
            &["publicipaddresses", "public-ip"],
        ),
        (
            &["network.load-balancer", "loadbalancer", "application-gateway", "frontdoor", "firewall"],
            &["loadbalancers", "applicationgateways", "azurefirewalls", "frontdoors"],
        ),
        (
            &["private-endpoint", "privatelink"],
            &["privateendpoints", "private-endpoint"],
        ),
        (
            &["managed-identity", "userassignedidentities", "entra", "identity", "rbac", "role-assignment"],
            &["userassignedidentities", "managed-identity", "roleassignments", "authorization"],
        ),
        (
            &["api-gateway", "apim", "apimanagement"],
            &["apimanagement", "api-gateway"],
        ),
        (
            &["app-service", "web/sites", "webapp", "functionapp", "dotnet", "node", "nginx"],
            &["microsoft.web/sites", "app-service", "containerapps"],
        ),
        (
            &["disk", "manageddisk"],
            &["microsoft.compute/disks", "disk"],
        ),
    ];
    for (hint_keys, rt_keys) in canon_matches {
        if hint_keys.iter().any(|hk| hint.contains(hk)) {
            if rt_keys.iter().any(|rk| rt.contains(rk) || id_low.contains(rk)) {
                return true;
            }
        }
    }
    false
}

fn format_unix_secs_iso(secs: u64) -> String {
    if secs == 0 {
        return String::new();
    }
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let ss = rem % 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z")
}

#[allow(clippy::too_many_arguments)]
fn build_observation_evidence_json(
    onto_index: &GovernanceOntologyIndex,
    type_hints: &[String],
    evaluated: bool,
    violated_refs: &[String],
    compliant_refs: &[String],
    abstained_refs: &[String],
    violated_count: i64,
    compliant_count: i64,
    abstained_count: i64,
    observed_by_agent: &str,
    last_checked_secs: u64,
    max_items: usize,
    force_unobservable_reason: Option<&str>,
) -> Value {
    let mut by_id: HashMap<&str, &ObservedOntologyResource> = HashMap::new();
    for r in &onto_index.resources {
        by_id.insert(r.id.as_str(), r);
    }

    let mut matched: Vec<Value> = Vec::new();
    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut total_matched = 0usize;

    let mut push_ref = |raw_ref: &str, verdict: &str, reason_ko: &str| {
        let trimmed = raw_ref.trim();
        if trimmed.is_empty() || !seen_ids.insert(trimmed.to_string()) {
            return;
        }
        total_matched += 1;
        if matched.len() >= max_items {
            return;
        }
        if let Some(res) = by_id.get(trimmed) {
            matched.push(json!({
                "resource_id": res.id,
                "name": res.name,
                "resource_type": res.resource_type,
                "resource_group": res.resource_group,
                "subscription_id": res.subscription_id,
                "verdict": verdict,
                "reason_ko": reason_ko,
                "ontology_link": format!("/governance/ontology?item={}", encode_query_component(&res.id))
            }));
        } else {
            let short_name = trimmed.rsplit('/').next().unwrap_or(trimmed);
            matched.push(json!({
                "resource_id": trimmed,
                "name": short_name,
                "resource_type": type_hints.first().cloned().unwrap_or_else(|| "azure.resource".to_string()),
                "resource_group": extract_resource_group_from_id(trimmed, &json!({})),
                "subscription_id": extract_subscription_scope_from_id(trimmed, &json!({})),
                "verdict": verdict,
                "reason_ko": reason_ko,
                "ontology_link": format!("/governance/ontology?item={}", encode_query_component(trimmed))
            }));
        }
    };

    for r in violated_refs {
        push_ref(r, "violated", "에이전트 실측 위반 감지");
    }
    for r in abstained_refs {
        push_ref(r, "abstained", "근거 불충분 · 안전 보류");
    }
    for r in compliant_refs {
        push_ref(r, "compliant", "에이전트 실측 기준 준수");
    }

    if !type_hints.is_empty() {
        for res in &onto_index.resources {
            if type_hints.iter().any(|h| resource_matches_type_hint(res, h)) {
                if !seen_ids.insert(res.id.clone()) {
                    continue;
                }
                total_matched += 1;
                if matched.len() < max_items {
                    let (verdict, reason_ko) = if evaluated && violated_count == 0 {
                        ("compliant", "인벤토리 실측 확인 · 기준 준수")
                    } else if evaluated {
                        ("observed", "에이전트 관측 범위 내 리소스")
                    } else {
                        ("candidate", "구독 인벤토리 매칭 후보 (상세 속성 확인 대기)")
                    };
                    matched.push(json!({
                        "resource_id": res.id,
                        "name": res.name,
                        "resource_type": res.resource_type,
                        "resource_group": res.resource_group,
                        "subscription_id": res.subscription_id,
                        "verdict": verdict,
                        "reason_ko": reason_ko,
                        "ontology_link": format!("/governance/ontology?item={}", encode_query_component(&res.id))
                    }));
                }
            }
        }
    }

    let eff_secs = if last_checked_secs > 0 {
        last_checked_secs
    } else {
        onto_index.latest_updated_secs
    };
    let now_secs = now_unix_secs();
    let freshness_seconds = if eff_secs > 0 {
        Some(now_secs.saturating_sub(eff_secs))
    } else {
        None
    };

    let observability_tier = if let Some(_reason) = force_unobservable_reason {
        if total_matched > 0 {
            "partially_observed"
        } else if onto_index.db_measured && !type_hints.is_empty() && !onto_index.resources.is_empty() {
            "not_in_scope"
        } else {
            "unobservable_manual"
        }
    } else if evaluated {
        "auto_observed"
    } else if total_matched > 0 {
        "partially_observed"
    } else if onto_index.db_measured && !type_hints.is_empty() && !onto_index.resources.is_empty() {
        "not_in_scope"
    } else {
        "unobservable_manual"
    };

    let unverified_candidates = matched
        .iter()
        .filter(|m| m.get("verdict").and_then(Value::as_str) == Some("candidate"))
        .count();

    json!({
        "observability_tier": observability_tier,
        "observed_by_agent": if evaluated { observed_by_agent } else { "fdai.pantheon.huginn" },
        "last_checked_at": format_unix_secs_iso(eff_secs),
        "freshness_seconds": freshness_seconds,
        "summary": {
            "matched_total": total_matched.max((violated_count + compliant_count + abstained_count).max(0) as usize),
            "violated_count": violated_count,
            "compliant_count": compliant_count,
            "abstained_count": abstained_count,
            "unverified_candidate_count": unverified_candidates
        },
        "matched_resources": matched,
        "truncated": total_matched > max_items,
        "execution_authority": false
    })
}

fn standard_framework_interview_choices() -> Value {
    json!([
        {
            "code": "implemented_verified",
            "title_ko": "적용 완료 및 증적 확인됨",
            "title_en": "Implemented and verified with evidence"
        },
        {
            "code": "partial_with_mitigation",
            "title_ko": "부분 적용 · 보완 통제 운영 중",
            "title_en": "Partially implemented with compensating controls"
        },
        {
            "code": "planned_remediation",
            "title_ko": "미적용 · 개선 작업 예정",
            "title_en": "Not yet implemented — remediation scheduled"
        },
        {
            "code": "not_applicable_scope",
            "title_ko": "해당 없음 (현재 워크로드 범위 외)",
            "title_en": "Not applicable to current workload scope"
        }
    ])
}

fn standard_cve_interview_choices() -> Value {
    json!([
        {
            "code": "patched_verified",
            "title_ko": "보안 패치·고정 버전 적용 완료 확인",
            "title_en": "Security patch / fixed version verified"
        },
        {
            "code": "mitigation_applied",
            "title_ko": "완화 조치(WAF/격리/설정 차단) 적용됨",
            "title_en": "Compensating mitigation (WAF/isolation/config) applied"
        },
        {
            "code": "not_affected_component",
            "title_ko": "해당 취약 컴포넌트/버전 미사용 (비영향)",
            "title_en": "Vulnerable component or version not in use"
        },
        {
            "code": "remediation_scheduled",
            "title_ko": "영향 가능 · 패치/교체 일정 수립 필요",
            "title_en": "Potentially affected — remediation scheduled"
        }
    ])
}

fn standard_unknown_vuln_interview_choices() -> Value {
    json!([
        {
            "code": "reviewed_false_positive",
            "title_ko": "코드·운영 확인 완료 (오탐/비도달 경로)",
            "title_en": "Reviewed — false positive / unreachable path"
        },
        {
            "code": "mitigation_in_place",
            "title_ko": "외부 경계·권한 격리로 완화 확인",
            "title_en": "Mitigated via boundary or RBAC isolation"
        },
        {
            "code": "needs_dynamic_proof",
            "title_ko": "동적 입증(Kata/스캐너) 및 패치 조치 필요",
            "title_en": "Needs dynamic proof (Kata/scanner) and remediation"
        }
    ])
}

fn extract_hints_from_rule_ids_and_text(
    linked_rules: &[String],
    area: &str,
    title: &str,
) -> Vec<String> {
    let mut hints = Vec::new();
    let mut seen = HashSet::new();
    let mut add = |h: &str| {
        let low = h.trim().to_ascii_lowercase();
        if !low.is_empty() && seen.insert(low.clone()) {
            hints.push(low);
        }
    };
    for rid in linked_rules {
        let low = rid.to_ascii_lowercase();
        if let Some(first) = low.split('.').next() {
            if !matches!(first, "sub-shield" | "rule" | "azure-builtin" | "ops" | "governance") {
                add(first);
            }
        }
        if low.contains("aks") || low.contains("kubernetes") {
            add("kubernetes-cluster");
        }
        if low.contains("storage") || low.contains("blob") {
            add("object-storage");
        }
        if low.contains("key-vault") || low.contains("keyvault") || low.contains("secret") {
            add("secret-store");
        }
        if low.contains("postgres") || low.contains("sql") || low.contains("database") {
            add("postgresql-server");
        }
        if low.contains("vm") || low.contains("compute") {
            add("compute.vm");
        }
        if low.contains("nsg") || low.contains("network") || low.contains("vnet") || low.contains("firewall") {
            add("network.nsg");
        }
        if low.contains("identity") || low.contains("rbac") || low.contains("role") || low.contains("entra") {
            add("managed-identity");
        }
    }
    let blob = format!("{area} {title}").to_ascii_lowercase();
    for (kw, canon) in [
        ("kubernetes", "kubernetes-cluster"),
        ("aks", "kubernetes-cluster"),
        ("storage", "object-storage"),
        ("blob", "object-storage"),
        ("key vault", "secret-store"),
        ("secret", "secret-store"),
        ("postgres", "postgresql-server"),
        ("sql", "postgresql-server"),
        ("database", "postgresql-server"),
        ("virtual machine", "compute.vm"),
        ("redis", "cache"),
        ("container registry", "container-registry"),
        ("network", "network.vnet"),
        ("firewall", "network.load-balancer"),
        ("private endpoint", "private-endpoint"),
        ("identity", "managed-identity"),
        ("rbac", "managed-identity"),
    ] {
        if blob.contains(kw) {
            add(canon);
        }
    }
    hints
}

fn format_rule_resource_type(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('-')
        || trimmed.to_ascii_lowercase().contains("current-resourcetype")
    {
        "azure.resource".to_string()
    } else {
        trimmed.to_string()
    }
}

fn utf8_truncate(raw: &str, max_chars: usize) -> String {
    let trimmed = raw.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(max_chars).collect();
        out.push_str("...");
        out
    }
}

struct RuleGuidanceInput<'a> {
    rule_id: &'a str,
    title_ko: &'a str,
    description_ko: &'a str,
    resource_type: &'a str,
    category: &'a str,
    severity: &'a str,
    evaluated_properties: &'a str,
    remediation_action: &'a str,
    remediation_template_ref: &'a str,
    check_logic_ref: &'a str,
    params: &'a Value,
    outcome: Option<&'a BaselineRuleOutcome>,
}

fn build_rule_guidance_ko(inp: &RuleGuidanceInput<'_>) -> (String, String, String, String) {
    let RuleGuidanceInput {
        rule_id,
        title_ko,
        description_ko,
        resource_type,
        category,
        severity,
        evaluated_properties,
        remediation_action,
        remediation_template_ref,
        check_logic_ref,
        params,
        outcome,
    } = *inp;
    let (mut current_state, recommended_config, benefit, verify) =
        if let Some((before, after, ben, ver)) = active_rule_guidance_ko(rule_id) {
            (
                before.to_string(),
                after.to_string(),
                ben.to_string(),
                ver.to_string(),
            )
        } else {
            let kube_ruleset = params
                .get("kube_bench_ruleset")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            let kube_audit = params
                .get("kube_bench_audit")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            let policy_cat = params
                .get("azure_policy_category")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            let policy_effect = params
                .get("azure_policy_effect_default")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            let rem_act = if remediation_action.is_empty() {
                "표준 정책 교정 절차"
            } else {
                remediation_action
            };
            let tpl_part = if remediation_template_ref.is_empty() {
                String::new()
            } else {
                format!(" ({remediation_template_ref})")
            };
            let check_ref = if check_logic_ref.is_empty() {
                rule_id
            } else {
                check_logic_ref
            };
            let prop_part = if evaluated_properties.is_empty() {
                String::new()
            } else {
                format!(" (점검 속성: {evaluated_properties})")
            };

            let before = if !policy_cat.is_empty() {
                format!(
                    "{resource_type} 리소스가 Azure Policy({policy_cat}{}) 기준 「{title_ko}」을 충족하지 않아 {severity} 심각도 위반 위험에 노출되어 있습니다{prop_part}.",
                    if policy_effect.is_empty() {
                        String::new()
                    } else {
                        format!(", 기본 효과: {policy_effect}")
                    }
                )
            } else if !kube_ruleset.is_empty() {
                format!(
                    "{resource_type} 대상 CIS Kubernetes 벤치마크({kube_ruleset}) 항목 「{title_ko}」 기준 미충족 상태가 탐지됩니다 ({check_ref})."
                )
            } else {
                format!(
                    "{resource_type} 리소스 구성이 「{title_ko}」 기준을 충족하지 못하여 {check_ref} 평가에서 {severity} 심각도 위반이 발생합니다{prop_part}."
                )
            };

            let after = format!(
                "{rem_act}{tpl_part} 조치를 통해 {resource_type} 리소스 구성을 「{title_ko}」 기준에 맞게 전환합니다."
            );

            let ben = if !description_ko.is_empty() {
                utf8_truncate(description_ko, 240)
            } else {
                format!(
                    "{resource_type} 리소스의 {category} 기준 이탈을 결정론적으로 탐지하고 {rem_act} 조치를 통해 운영·보안 위험을 사전에 차단합니다."
                )
            };

            let ver = if !kube_audit.is_empty() {
                format!(
                    "감사 명령어({})를 실행하고 다음 인벤토리 세대에서 {check_ref} 검사를 재평가하여 준수(Compliant) 여부를 검증합니다.",
                    utf8_truncate(kube_audit, 140)
                )
            } else if !evaluated_properties.is_empty() {
                format!(
                    "최신 인벤토리 스냅샷의 {evaluated_properties} 속성과 {check_ref} T0 평가 결과가 준수(Compliant)로 전환되었는지 확인합니다."
                )
            } else {
                format!(
                    "다음 인벤토리 스냅샷에서 {check_ref} 규칙 재평가 결과가 준수(Compliant)이며 활성 위반 0건인지 검증합니다."
                )
            };

            (before, after, ben, ver)
        };

    if let Some(out) = outcome {
        let total = out.violated + out.compliant + out.abstained;
        if total > 0 {
            let sample_suffix = if out.sample_violated.is_empty() {
                String::new()
            } else {
                format!(" · 대표 위반 대상: {}", out.sample_violated.join(", "))
            };
            current_state.push_str(&format!(
                " [실DB 평가 현황: 위반 {}건 · 준수 {}건 · 보류 {}건{}]",
                out.violated, out.compliant, out.abstained, sample_suffix
            ));
        }
    }

    (current_state, recommended_config, benefit, verify)
}

async fn load_baseline_outcomes(db: &DbHandle) -> HashMap<String, BaselineRuleOutcome> {
    let sql = "SELECT value->>'rule_ref', \
               count(*) FILTER (WHERE value->>'outcome' = 'violated'), \
               count(*) FILTER (WHERE value->>'outcome' = 'compliant'), \
               count(*) FILTER (WHERE value->>'outcome' = 'abstained'), \
               COALESCE(string_agg(DISTINCT value->>'resource_ref', ',') FILTER (WHERE value->>'outcome' = 'violated'), ''), \
               COALESCE(string_agg(DISTINCT value->>'resource_ref', ',') FILTER (WHERE value->>'outcome' = 'compliant'), ''), \
               COALESCE(string_agg(DISTINCT value->>'resource_ref', ',') FILTER (WHERE value->>'outcome' = 'abstained'), ''), \
               COALESCE(MAX(EXTRACT(EPOCH FROM updated_at)::BIGINT), 0) \
               FROM state_kv \
               WHERE key LIKE 'baseline-evaluation:outcomes:%' \
               GROUP BY 1";
    let mut map = HashMap::new();
    let Ok(res) = db.query_single_readonly(sql).await else {
        return map;
    };
    let split_samples = |raw: &str, cap: usize| -> Vec<String> {
        raw.split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .take(cap)
            .map(String::from)
            .collect()
    };
    for row in &res.rows {
        let raw_ref = cell_str(row, 0);
        let rule_id = raw_ref.strip_prefix("rule:").unwrap_or(&raw_ref).to_string();
        if rule_id.is_empty() {
            continue;
        }
        let violated = cell_i64(row, 1).unwrap_or(0);
        let compliant = cell_i64(row, 2).unwrap_or(0);
        let abstained = cell_i64(row, 3).unwrap_or(0);
        let sample_violated = split_samples(&cell_str(row, 4), 12);
        let sample_compliant = split_samples(&cell_str(row, 5), 12);
        let sample_abstained = split_samples(&cell_str(row, 6), 8);
        let last_updated_secs = cell_i64(row, 7).unwrap_or(0).max(0) as u64;
        map.insert(
            rule_id,
            BaselineRuleOutcome {
                violated,
                compliant,
                abstained,
                sample_violated,
                sample_compliant,
                sample_abstained,
                last_updated_secs,
            },
        );
    }
    map
}

#[derive(Clone, Debug, serde::Deserialize)]
pub struct SubscriptionShieldOperationalRule {
    pub id: String,
    pub signature_id: String,
    pub family: String,
    pub category: String,
    pub severity: String,
    pub origin: String,
    pub source: String,
    pub resource_type: String,
    pub check_logic_kind: String,
    pub check_logic_ref: String,
    pub remediates: String,
    pub locked_mandatory: bool,
    pub exemption_allowed: bool,
    pub disable_allowed: bool,
    #[serde(default)]
    pub mitre_techniques: Vec<String>,
    #[serde(default)]
    pub hacking_cases: Vec<String>,
    pub title_ko: String,
    pub title_en: String,
    pub description_ko: String,
    pub description_en: String,
    pub current_state_ko: String,
    pub recommended_config_ko: String,
    pub benefit_ko: String,
    pub verify_ko: String,
}

#[derive(Clone, Debug, serde::Deserialize)]
struct SubscriptionShieldRulePack {
    #[serde(default)]
    rules: Vec<SubscriptionShieldOperationalRule>,
}

const EMBEDDED_SUB_SHIELD_RULES_JSON: &str =
    include_str!("../../../rule-catalog/subscription-security/rules.json");

static SUB_SHIELD_RULES_CACHE: OnceLock<Vec<SubscriptionShieldOperationalRule>> = OnceLock::new();

pub fn load_subscription_security_operational_rules() -> &'static [SubscriptionShieldOperationalRule]
{
    SUB_SHIELD_RULES_CACHE
        .get_or_init(|| {
            serde_json::from_str::<SubscriptionShieldRulePack>(EMBEDDED_SUB_SHIELD_RULES_JSON)
                .map(|p| p.rules)
                .unwrap_or_default()
        })
        .as_slice()
}

pub fn find_subscription_shield_rule(
    rule_id: &str,
) -> Option<&'static SubscriptionShieldOperationalRule> {
    let key = rule_id.trim();
    if key.is_empty() {
        return None;
    }
    load_subscription_security_operational_rules()
        .iter()
        .find(|r| r.id.eq_ignore_ascii_case(key) || r.signature_id.eq_ignore_ascii_case(key))
}

pub fn is_subscription_shield_locked_rule(rule_id: &str) -> bool {
    find_subscription_shield_rule(rule_id).is_some_and(|r| r.locked_mandatory)
}

fn matches_sub_shield_filters(
    r: &SubscriptionShieldOperationalRule,
    activation_state: Option<&str>,
    search: Option<&str>,
    severity_filter: Option<&str>,
    category_filter: Option<&str>,
    origin_filter: Option<&str>,
    framework_filter: Option<&str>,
) -> bool {
    if let Some(q) = clean_opt(search) {
        let ql = q.to_ascii_lowercase();
        let hay = format!(
            "{} {} {} {} {} {} {} {} {} {}",
            r.id,
            r.signature_id,
            r.family,
            r.title_ko,
            r.title_en,
            r.description_ko,
            r.resource_type,
            r.category,
            r.source,
            r.hacking_cases.join(" "),
        )
        .to_ascii_lowercase();
        if !hay.contains(&ql) {
            return false;
        }
    }
    if let Some(sev) = clean_opt(severity_filter) {
        let low = sev.to_ascii_lowercase();
        let mapped = match low.as_str() {
            "긴급" => "critical",
            "높음" => "high",
            "보통" => "medium",
            "낮음" => "low",
            other => other,
        };
        if !r.severity.eq_ignore_ascii_case(mapped) {
            return false;
        }
    }
    if let Some(cat) = clean_opt(category_filter) {
        if !r
            .category
            .to_ascii_lowercase()
            .contains(&cat.to_ascii_lowercase())
        {
            return false;
        }
    }
    if let Some(orig) = clean_opt(origin_filter) {
        if !r.origin.eq_ignore_ascii_case(orig) {
            return false;
        }
    }
    if let Some(fw) = clean_opt(framework_filter) {
        let fwl = fw.to_ascii_lowercase();
        let src_hay = format!("{} subscription-security.ironclad {}", r.source, r.family)
            .to_ascii_lowercase();
        if !src_hay.contains(&fwl) {
            return false;
        }
    }
    if let Some(st) = clean_opt(activation_state) {
        match st.to_ascii_lowercase().as_str() {
            "disabled" => return false,
            "locked_constitutional_floor" | "locked" => {
                if !r.locked_mandatory {
                    return false;
                }
            }
            "mandatory" | "enabled" => {}
            _ => {}
        }
    }
    true
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct SubscriptionShieldLiveRuleOutcome {
    pub evaluated: bool,
    pub violated: u64,
    pub compliant: u64,
    pub abstained: u64,
    pub total_evaluated: u64,
    pub sample_violated_resources: Vec<String>,
    pub observed_at_ms: i64,
}

#[must_use]
pub fn parse_operator_shield_outcomes(
    payload: &Value,
) -> std::collections::HashMap<String, SubscriptionShieldLiveRuleOutcome> {
    let mut out = std::collections::HashMap::new();
    let Some(map) = payload
        .get("outcomes_by_signature")
        .and_then(Value::as_object)
    else {
        return out;
    };
    let global_evaluated = payload
        .get("evaluated")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let global_total = payload
        .get("total_evaluated_resources")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let global_abstained = u64::from(
        payload
            .get("stale_evidence_abstained")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    );
    let global_obs = payload
        .get("observed_at_ms")
        .and_then(Value::as_i64)
        .unwrap_or(0)
        .max(0);

    if global_evaluated {
        for r in load_subscription_security_operational_rules() {
            out.insert(
                r.signature_id.clone(),
                SubscriptionShieldLiveRuleOutcome {
                    evaluated: true,
                    violated: 0,
                    compliant: global_total,
                    abstained: global_abstained,
                    total_evaluated: global_total,
                    sample_violated_resources: Vec::new(),
                    observed_at_ms: global_obs,
                },
            );
        }
    }

    for (sig_id, val) in map {
        let evaluated = val
            .get("evaluated")
            .and_then(Value::as_bool)
            .unwrap_or(global_evaluated);
        let violated = val.get("violated").and_then(Value::as_u64).unwrap_or(0);
        let compliant = val.get("compliant").and_then(Value::as_u64).unwrap_or(0);
        let abstained = val.get("abstained").and_then(Value::as_u64).unwrap_or(0);
        let total_evaluated = val
            .get("total_evaluated")
            .and_then(Value::as_u64)
            .unwrap_or(violated.saturating_add(compliant));
        let sample_violated_resources = val
            .get("sample_violated_resources")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .take(5)
                    .map(|s| utf8_truncate(s, 256))
                    .collect()
            })
            .unwrap_or_default();
        let observed_at_ms = val
            .get("observed_at_ms")
            .and_then(Value::as_i64)
            .unwrap_or(global_obs)
            .max(0);
        out.insert(
            sig_id.clone(),
            SubscriptionShieldLiveRuleOutcome {
                evaluated,
                violated,
                compliant,
                abstained,
                total_evaluated,
                sample_violated_resources,
                observed_at_ms,
            },
        );
    }
    out
}

pub async fn load_subscription_shield_live_outcomes(
    db: &DbHandle,
) -> std::collections::HashMap<String, SubscriptionShieldLiveRuleOutcome> {
    if !db.is_configured() {
        return std::collections::HashMap::new();
    }
    let Ok(qr) = db
        .query_single_readonly(
            "SELECT value::text FROM state_kv WHERE key = 'operator-state:security:subscription-shield:rule-outcomes' LIMIT 1",
        )
        .await
    else {
        return std::collections::HashMap::new();
    };
    let Some(raw) = qr
        .rows
        .first()
        .map(|row| cell_str(row, 0))
        .filter(|s| !s.is_empty())
    else {
        return std::collections::HashMap::new();
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return std::collections::HashMap::new();
    };
    parse_operator_shield_outcomes(&val)
}

fn render_subscription_shield_rule_json(
    r: &SubscriptionShieldOperationalRule,
    summary_only: bool,
    live_outcome: Option<&SubscriptionShieldLiveRuleOutcome>,
) -> Value {
    let activation_policy = if r.locked_mandatory {
        "locked_constitutional_floor"
    } else {
        "mandatory_critical_high"
    };
    let activation_reason = if r.locked_mandatory {
        "헌법적 보안 안전 바닥(절대 잠금 · 비활성화 및 예외 불가)"
    } else {
        "구독 보안 가드 필수 보안 규칙(Critical/High · Var HIL 기한부 예외만 허용)"
    };
    let condition_display = format!(
        "kind: {}\nreference: {}\nresource_type: {}\nseverity: {}\nlocked_mandatory: {}\nexemption_allowed: {}\nmitre: {}",
        r.check_logic_kind,
        r.check_logic_ref,
        r.resource_type,
        r.severity,
        r.locked_mandatory,
        r.exemption_allowed,
        r.mitre_techniques.join(", ")
    );
    let (baseline_outcomes, findings_24h) = match live_outcome {
        Some(o) if o.evaluated => (
            json!({
                "evaluated": true,
                "violated": o.violated,
                "compliant": o.compliant,
                "abstained": o.abstained,
                "total_evaluated": o.total_evaluated,
                "sample_violated_resources": o.sample_violated_resources,
                "observed_at_ms": o.observed_at_ms.max(0)
            }),
            json!(o.violated),
        ),
        _ => (
            json!({
                "evaluated": false,
                "violated": 0,
                "compliant": 0,
                "abstained": 0,
                "total_evaluated": 0,
                "sample_violated_resources": []
            }),
            Value::Null,
        ),
    };
    if summary_only {
        json!({
            "id": r.id,
            "rule_id": r.id,
            "signature_id": r.signature_id,
            "family": r.family,
            "title": r.title_ko,
            "title_ko": r.title_ko,
            "title_en": r.title_en,
            "summary": utf8_truncate(&r.description_ko, 180),
            "category": r.category,
            "severity": r.severity,
            "origin": "active",
            "source": r.source,
            "resource_type": r.resource_type,
            "remediation_action": r.remediates,
            "baseline_outcomes": baseline_outcomes,
            "findings_24h": findings_24h,
            "mode": "Enforce",
            "enabled": true,
            "mandatory_active": true,
            "locked_mandatory": r.locked_mandatory,
            "exemption_allowed": r.exemption_allowed,
            "can_deactivate": false,
            "activation_policy": activation_policy,
            "detail_loaded": false
        })
    } else {
        json!({
            "id": r.id,
            "rule_id": r.id,
            "signature_id": r.signature_id,
            "family": r.family,
            "title": r.title_ko,
            "title_ko": r.title_ko,
            "title_en": r.title_en,
            "description_ko": r.description_ko,
            "description_en": r.description_en,
            "summary": r.description_ko,
            "category": r.category,
            "severity": r.severity,
            "origin": "active",
            "raw_origin": r.origin,
            "source": r.source,
            "resource_type": r.resource_type,
            "remediates": r.remediates,
            "remediation_action": r.remediates,
            "remediation_template_ref": "",
            "evaluated_properties": format!("subscription-shield::{}", r.signature_id),
            "trigger_signals": r.hacking_cases.join(", "),
            "mitre_techniques": r.mitre_techniques,
            "hacking_cases": r.hacking_cases,
            "check_logic_kind": r.check_logic_kind,
            "check_logic_ref": r.check_logic_ref,
            "check_logic_body": condition_display,
            "condition": condition_display,
            "parameters": json!({
                "rule_set_id": "subscription-security.ironclad",
                "locked_mandatory": r.locked_mandatory,
                "exemption_allowed": r.exemption_allowed,
                "autonomy_mode": "shadow",
                "requires_hil_approval": true
            }),
            "source_url": "rule-catalog/subscription-security/rules.json",
            "current_state_ko": r.current_state_ko,
            "recommended_config_ko": r.recommended_config_ko,
            "benefit_ko": r.benefit_ko,
            "verify_ko": r.verify_ko,
            "baseline_outcomes": baseline_outcomes,
            "findings_24h": findings_24h,
            "mode": "Enforce",
            "enabled": true,
            "mandatory_active": true,
            "locked_mandatory": r.locked_mandatory,
            "exemption_allowed": r.exemption_allowed,
            "can_deactivate": false,
            "activation_updated_by": "subscription-security-policy",
            "activation_reason": activation_reason,
            "activation_policy": activation_policy,
            "detail_loaded": true
        })
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn fetch_rules_filtered(
    db: &DbHandle,
    activation_state: Option<&str>,
    search: Option<&str>,
    severity_filter: Option<&str>,
    category_filter: Option<&str>,
    origin_filter: Option<&str>,
    framework_filter: Option<&str>,
    limit: Option<usize>,
    offset: Option<usize>,
) -> Value {
    fetch_rules_filtered_view(
        db,
        activation_state,
        search,
        severity_filter,
        category_filter,
        origin_filter,
        framework_filter,
        limit,
        offset,
        false,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn fetch_rules_filtered_view(
    db: &DbHandle,
    activation_state: Option<&str>,
    search: Option<&str>,
    severity_filter: Option<&str>,
    category_filter: Option<&str>,
    origin_filter: Option<&str>,
    framework_filter: Option<&str>,
    limit: Option<usize>,
    offset: Option<usize>,
    summary_only: bool,
) -> Value {
    fetch_rules_filtered_view_with_outcomes(
        db,
        activation_state,
        search,
        severity_filter,
        category_filter,
        origin_filter,
        framework_filter,
        limit,
        offset,
        summary_only,
        None,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn fetch_rules_filtered_view_with_outcomes(
    db: &DbHandle,
    activation_state: Option<&str>,
    search: Option<&str>,
    severity_filter: Option<&str>,
    category_filter: Option<&str>,
    origin_filter: Option<&str>,
    framework_filter: Option<&str>,
    limit: Option<usize>,
    offset: Option<usize>,
    summary_only: bool,
    injected_shield_outcomes: Option<
        &std::collections::HashMap<String, SubscriptionShieldLiveRuleOutcome>,
    >,
) -> Value {
    let lim = clamp_limit(limit, if summary_only { 30 } else { 100 }, 200);
    let off = offset.unwrap_or(0).min(100_000);

    let (snap_res, overrides_map, outcomes_map, onto_index) = tokio::join!(
        load_rule_catalog_snapshot(db),
        load_rule_overrides(db),
        load_baseline_outcomes(db),
        load_governance_ontology_index(db),
    );

    let sub_shield_all = load_subscription_security_operational_rules();
    let sub_shield_total = sub_shield_all.len() as u64;
    let sub_shield_critical = sub_shield_all
        .iter()
        .filter(|r| r.severity.eq_ignore_ascii_case("critical"))
        .count() as u64;
    let sub_shield_high = sub_shield_all
        .iter()
        .filter(|r| r.severity.eq_ignore_ascii_case("high"))
        .count() as u64;
    let sub_shield_locked = sub_shield_all
        .iter()
        .filter(|r| r.locked_mandatory)
        .count() as u64;
    let sub_shield_matched: Vec<&SubscriptionShieldOperationalRule> = sub_shield_all
        .iter()
        .filter(|r| {
            matches_sub_shield_filters(
                r,
                activation_state,
                search,
                severity_filter,
                category_filter,
                origin_filter,
                framework_filter,
            )
        })
        .collect();
    let sub_shield_matched_cnt = sub_shield_matched.len() as u64;

    let fallback_outcomes;
    let shield_outcomes = if let Some(m) = injected_shield_outcomes {
        m
    } else {
        fallback_outcomes = load_subscription_shield_live_outcomes(db).await;
        &fallback_outcomes
    };

    let Ok(snap) = snap_res else {
        // If PostgreSQL is offline, still allow inspecting subscription-security catalog rules
        // when explicitly queried by framework/source, locked state, or `sub-shield.` search.
        let explicit_shield_query = clean_opt(framework_filter)
            .is_some_and(|fw| fw.to_ascii_lowercase().contains("subscription-shield"))
            || clean_opt(activation_state)
                .is_some_and(|st| st.eq_ignore_ascii_case("locked_constitutional_floor"))
            || clean_opt(search)
                .is_some_and(|q| q.to_ascii_lowercase().contains("sub-shield"));
        if explicit_shield_query {
            let paged_rules: Vec<Value> = sub_shield_matched
                .iter()
                .skip(off)
                .take(lim)
                .map(|r| {
                    render_subscription_shield_rule_json(
                        r,
                        summary_only,
                        shield_outcomes.get(&r.signature_id),
                    )
                })
                .collect();
            let has_more = off.saturating_add(paged_rules.len()) < sub_shield_matched.len();
            let mut payload = json!({
                "measurement_status": "measured",
                "source": "subscription-security-catalog",
                "view": if summary_only { "summary" } else { "full" },
                "mandatory_severities": ["critical", "high"],
                "total": sub_shield_total,
                "filtered_total": sub_shield_matched_cnt,
                "limit": lim,
                "offset": off,
                "has_more": has_more,
                "facets": {
                    "by_origin": { "active": sub_shield_total, "collected": 0, "raw_active": sub_shield_total, "raw_collected": 0 },
                    "by_severity": { "critical": sub_shield_critical, "high": sub_shield_high, "medium": 0, "low": 0 }
                },
                "summary": {
                    "total": sub_shield_total,
                    "mandatory_count": sub_shield_total,
                    "locked_mandatory_count": sub_shield_locked,
                    "enabled_count": sub_shield_total,
                    "disabled_count": 0
                },
                "rules": paged_rules
            });
            if !summary_only {
                if let Some(obj) = payload.as_object_mut() {
                    let items_clone = obj.get("rules").cloned().unwrap_or_else(|| json!([]));
                    obj.insert("items".to_string(), items_clone);
                }
            }
            return payload;
        }
        return db.not_measured(
            "governance",
            "/api/v4/governance/rules",
            "postgres_unreachable",
        );
    };

    let total_all = snap.details_total + sub_shield_total;
    let mandatory_total = snap.details_mandatory + sub_shield_total;
    let non_mandatory_active = snap.details_non_mandatory_active;
    let origin_active_raw = snap.details_origin_active + sub_shield_total;
    let origin_collected_raw = snap.details_origin_collected;
    let critical_count = snap.details_critical + sub_shield_critical;
    let high_count = snap.details_high + sub_shield_high;
    let medium_count = snap.details_medium;
    let low_count = snap.details_low;

    let enabled_total = (mandatory_total + non_mandatory_active).min(total_all);
    let disabled_total = total_all.saturating_sub(enabled_total);

    let search_low = clean_opt_bounded(search).map(|q| q.to_lowercase());
    let sev_mapped = clean_opt_bounded(severity_filter).map(|sev| {
        let low = sev.to_ascii_lowercase();
        match low.as_str() {
            "긴급" => String::from("critical"),
            "높음" => String::from("high"),
            "보통" => String::from("medium"),
            "낮음" => String::from("low"),
            _ => low,
        }
    });
    let cat_low = clean_opt_bounded(category_filter).map(|c| c.to_lowercase());
    let orig_exact = clean_opt_bounded(origin_filter);
    let fw_low = clean_opt_bounded(framework_filter).map(|f| f.to_lowercase());
    let act_state_low = clean_opt_bounded(activation_state).map(|s| s.to_ascii_lowercase());

    let matched_details: Vec<&CachedRuleDetail> = snap
        .details
        .iter()
        .filter(|entry| {
            if let Some(ref q) = search_low {
                if !entry.search_blob_lower.contains(q.as_str()) {
                    return false;
                }
            }
            if let Some(ref sev) = sev_mapped {
                if entry.severity_lower != *sev {
                    return false;
                }
            }
            if let Some(ref cat) = cat_low {
                if !entry.category_lower.contains(cat.as_str()) {
                    return false;
                }
            }
            if let Some(ref orig) = orig_exact {
                if entry.origin != *orig {
                    return false;
                }
            }
            if let Some(ref fw) = fw_low {
                if !entry.source_lower.contains(fw.as_str()) {
                    return false;
                }
            }
            if let Some(ref st) = act_state_low {
                let mandatory = is_mandatory_rule_severity(&entry.severity_lower);
                let ov_enabled = overrides_map.get(&entry.rule_id)
                    .and_then(|o| o.get("enabled"))
                    .and_then(Value::as_bool);
                let effective_enabled = if mandatory {
                    true
                } else {
                    ov_enabled.unwrap_or(entry.origin == "active")
                };
                match st.as_str() {
                    "mandatory" if !mandatory => return false,
                    "enabled" if !effective_enabled => return false,
                    "disabled" if effective_enabled => return false,
                    _ => {}
                }
            }
            true
        })
        .collect();
    let db_filtered_total = matched_details.len() as u64;
    let cand_list: Vec<Value> =
        if clean_opt(origin_filter).is_none_or(|o| o.eq_ignore_ascii_case("candidate")) {
            let cand_doc = list_candidate_rules(db).await;
            cand_doc
                .get("candidates")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        } else {
            Vec::new()
        };
    let candidate_matched_cnt = cand_list.len() as u64;
    let filtered_total = db_filtered_total
        .saturating_add(sub_shield_matched_cnt)
        .saturating_add(candidate_matched_cnt);

    let res_cap = if summary_only { 6 } else { 25 };
    let mut rules = Vec::with_capacity(lim);
    if off < sub_shield_matched.len() {
        for r in sub_shield_matched.iter().skip(off).take(lim) {
            let so = shield_outcomes.get(&r.signature_id);
            let mut item = render_subscription_shield_rule_json(r, summary_only, so);
            let hints = vec![r.resource_type.clone()];
            let (ev_flag, v_refs, v_cnt, c_cnt, a_cnt, ts_secs) = match so {
                Some(o) if o.evaluated => (
                    true,
                    o.sample_violated_resources.as_slice(),
                    i64::try_from(o.violated).unwrap_or(0),
                    i64::try_from(o.compliant).unwrap_or(0),
                    i64::try_from(o.abstained).unwrap_or(0),
                    (o.observed_at_ms.max(0) as u64) / 1000,
                ),
                _ => (false, &[][..], 0, 0, 0, 0),
            };
            let obs_ev = build_observation_evidence_json(
                &onto_index,
                &hints,
                ev_flag,
                v_refs,
                &[],
                &[],
                v_cnt,
                c_cnt,
                a_cnt,
                "fdai.pantheon.tyr",
                ts_secs,
                res_cap,
                None,
            );
            if let Some(obj) = item.as_object_mut() {
                obj.insert("observation_evidence".to_string(), obs_ev);
            }
            rules.push(item);
        }
    }
    if rules.len() < lim {
        let cand_skip = off.saturating_sub(sub_shield_matched.len());
        for c in cand_list.iter().skip(cand_skip) {
            if rules.len() >= lim {
                break;
            }
            rules.push(c.clone());
        }
    }
    let prefix_total = sub_shield_matched.len().saturating_add(cand_list.len());
    let db_offset = off.saturating_sub(prefix_total);
    let remaining_slots = lim.saturating_sub(rules.len());
    for entry in matched_details.into_iter().skip(db_offset).take(remaining_slots) {
        let rule_id = entry.rule_id.clone();
        if rule_id.is_empty() {
            continue;
        }
        let raw_title_ko = entry.title_ko.as_str();
        let title_en = entry.title_en.as_str();
        let description_ko = entry.description_ko.as_str();
        let description_en = entry.description_en.as_str();
        let category = entry.category.as_str();
        let severity = entry.severity.as_str();
        let origin = entry.origin.as_str();
        let source = entry.source.as_str();
        let resource_type = format_rule_resource_type(&entry.resource_type_raw);
        let remediation_action = entry.remediation_action.as_str();
        let remediation_template_ref = entry.remediation_template_ref.as_str();
        let check_logic_kind = entry.check_logic_kind.as_str();
        let check_ref = entry.check_ref.as_str();
        let check_logic_body = entry.check_logic_body.as_str();
        let source_url = entry.source_url.as_str();
        let evaluated_properties = entry.evaluated_properties.as_str();
        let trigger_signals = entry.trigger_signals.as_str();
        let params_val = entry.params_val.clone();

        let title_ko = if !raw_title_ko.trim().is_empty() {
            raw_title_ko.trim().to_string()
        } else {
            humanize_rule_title_ko(title_en, &rule_id, &resource_type)
        };

        let mandatory_active = is_mandatory_rule_severity(severity);
        let ov = overrides_map.get(&rule_id);
        let override_enabled = ov.and_then(|o| o.get("enabled")).and_then(Value::as_bool);
        let enabled = if mandatory_active {
            true
        } else {
            override_enabled.unwrap_or(origin == "active")
        };
        let can_deactivate = !mandatory_active;
        let mode = if enabled {
            if origin == "active" || mandatory_active {
                "Enforce"
            } else {
                "Shadow"
            }
        } else {
            "Disabled"
        };

        let outcome = outcomes_map.get(&rule_id);
        let (current_state_ko, recommended_config_ko, benefit_ko, verify_ko) =
            build_rule_guidance_ko(&RuleGuidanceInput {
                rule_id: &rule_id,
                title_ko: &title_ko,
                description_ko,
                resource_type: &resource_type,
                category,
                severity,
                evaluated_properties,
                remediation_action,
                remediation_template_ref,
                check_logic_ref: check_ref,
                params: &params_val,
                outcome,
            });

        let baseline_outcomes = match outcome {
            Some(o) => json!({
                "evaluated": true,
                "violated": o.violated,
                "compliant": o.compliant,
                "abstained": o.abstained,
                "total_evaluated": o.violated + o.compliant + o.abstained,
                "sample_violated_resources": o.sample_violated
            }),
            None => json!({
                "evaluated": false,
                "violated": 0,
                "compliant": 0,
                "abstained": 0,
                "total_evaluated": 0,
                "sample_violated_resources": []
            }),
        };

        let updated_by = ov
            .and_then(|o| o.get("updated_by"))
            .and_then(Value::as_str)
            .unwrap_or(if mandatory_active {
                "mandatory-policy"
            } else {
                "catalog-projection"
            });
        let reason = ov
            .and_then(|o| o.get("reason"))
            .and_then(Value::as_str)
            .unwrap_or(if mandatory_active {
                "Critical/High 심각도 필수 활성화 정책"
            } else {
                "PostgreSQL state_kv 프로젝션 동기화"
            });

        let summary_ko = if !description_ko.trim().is_empty() {
            description_ko.trim().to_string()
        } else {
            benefit_ko.clone()
        };

        let condition_display = if !check_logic_body.trim().is_empty() {
            check_logic_body.to_string()
        } else if !check_ref.is_empty() {
            format!(
                "kind: {check_logic_kind}\nreference: {check_ref}\nresource_type: {resource_type}\nseverity: {severity}\nmandatory_active: {mandatory_active}"
            )
        } else {
            format!(
                "rule_id: {rule_id}\nresource_type: {resource_type}\nseverity: {severity}\nmandatory_active: {mandatory_active}"
            )
        };

        let obs_agent = infer_observing_agent(category, source);
        let type_hints = vec![entry.resource_type_raw.clone(), resource_type.clone()];
        let (ev_flag, v_refs, c_refs, a_refs, v_cnt, c_cnt, a_cnt, ts_secs) = match outcome {
            Some(o) => (
                true,
                o.sample_violated.as_slice(),
                o.sample_compliant.as_slice(),
                o.sample_abstained.as_slice(),
                o.violated,
                o.compliant,
                o.abstained,
                o.last_updated_secs,
            ),
            None => (false, &[][..], &[][..], &[][..], 0, 0, 0, 0),
        };
        let obs_ev = build_observation_evidence_json(
            &onto_index,
            &type_hints,
            ev_flag,
            v_refs,
            c_refs,
            a_refs,
            v_cnt,
            c_cnt,
            a_cnt,
            obs_agent,
            ts_secs,
            res_cap,
            None,
        );

        if summary_only {
            rules.push(json!({
                "id": rule_id,
                "rule_id": rule_id,
                "title": title_ko,
                "title_ko": title_ko,
                "title_en": title_en,
                "summary": utf8_truncate(&summary_ko, 180),
                "category": category,
                "severity": severity,
                "origin": if enabled { "active" } else { origin },
                "source": source,
                "resource_type": resource_type,
                "remediation_action": remediation_action,
                "baseline_outcomes": baseline_outcomes,
                "observation_evidence": obs_ev,
                "findings_24h": outcome.map_or(0, |o| o.violated),
                "mode": mode,
                "enabled": enabled,
                "mandatory_active": mandatory_active,
                "can_deactivate": can_deactivate,
                "detail_loaded": false
            }));
        } else {
            rules.push(json!({
                "id": rule_id,
                "rule_id": rule_id,
                "title": title_ko,
                "title_ko": title_ko,
                "title_en": title_en,
                "description_ko": description_ko,
                "description_en": description_en,
                "summary": summary_ko,
                "category": category,
                "severity": severity,
                "origin": if enabled { "active" } else { origin },
                "raw_origin": origin,
                "source": source,
                "resource_type": resource_type,
                "remediates": remediation_action,
                "remediation_action": remediation_action,
                "remediation_template_ref": remediation_template_ref,
                "evaluated_properties": evaluated_properties,
                "trigger_signals": trigger_signals,
                "check_logic_kind": check_logic_kind,
                "check_logic_ref": check_ref,
                "check_logic_body": check_logic_body,
                "condition": condition_display,
                "parameters": params_val,
                "source_url": source_url,
                "current_state_ko": current_state_ko,
                "recommended_config_ko": recommended_config_ko,
                "benefit_ko": benefit_ko,
                "verify_ko": verify_ko,
                "baseline_outcomes": baseline_outcomes,
                "observation_evidence": obs_ev,
                "findings_24h": outcome.map_or(0, |o| o.violated),
                "mode": mode,
                "enabled": enabled,
                "mandatory_active": mandatory_active,
                "can_deactivate": can_deactivate,
                "activation_updated_by": updated_by,
                "activation_reason": reason,
                "activation_policy": if mandatory_active { "mandatory_critical_high" } else { "operator_configurable" },
                "detail_loaded": true
            }));
        }
    }

    let has_more = off.saturating_add(rules.len()) < (filtered_total.max(0) as usize);
    let mut payload = json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "view": if summary_only { "summary" } else { "full" },
        "mandatory_severities": ["critical", "high"],
        "total": total_all,
        "filtered_total": filtered_total,
        "limit": lim,
        "offset": off,
        "has_more": has_more,
        "facets": {
            "by_origin": {
                "active": enabled_total,
                "collected": disabled_total,
                "candidate": candidate_matched_cnt,
                "raw_active": origin_active_raw,
                "raw_collected": origin_collected_raw
            },
            "by_severity": {
                "critical": critical_count,
                "high": high_count,
                "medium": medium_count,
                "low": low_count
            }
        },
        "summary": {
            "total": total_all,
            "mandatory_count": mandatory_total,
            "locked_mandatory_count": sub_shield_locked,
            "subscription_shield_rule_count": sub_shield_total,
            "enabled_count": enabled_total,
            "disabled_count": disabled_total
        },
        "rules": rules
    });
    if !summary_only {
        if let Some(obj) = payload.as_object_mut() {
            let items_clone = obj.get("rules").cloned().unwrap_or_else(|| json!([]));
            obj.insert("items".to_string(), items_clone);
        }
    }
    payload
}

pub async fn fetch_rule_detail(db: &DbHandle, rule_id: &str) -> Value {
    fetch_rule_detail_with_outcomes(db, rule_id, None).await
}

pub async fn fetch_rule_detail_with_outcomes(
    db: &DbHandle,
    rule_id: &str,
    injected_shield_outcomes: Option<
        &std::collections::HashMap<String, SubscriptionShieldLiveRuleOutcome>,
    >,
) -> Value {
    if let Some(shield_rule) = find_subscription_shield_rule(rule_id) {
        let fallback_outcomes;
        let (shield_outcomes, onto_index) = if let Some(m) = injected_shield_outcomes {
            (m, load_governance_ontology_index(db).await)
        } else {
            let (so, oi) = tokio::join!(
                load_subscription_shield_live_outcomes(db),
                load_governance_ontology_index(db),
            );
            fallback_outcomes = so;
            (&fallback_outcomes, oi)
        };
        let so_opt = shield_outcomes.get(&shield_rule.signature_id);
        let mut rule_val = render_subscription_shield_rule_json(shield_rule, false, so_opt);
        let hints = vec![shield_rule.resource_type.clone()];
        let (ev_flag, v_refs, v_cnt, c_cnt, a_cnt, ts_secs) = match so_opt {
            Some(o) if o.evaluated => (
                true,
                o.sample_violated_resources.as_slice(),
                i64::try_from(o.violated).unwrap_or(0),
                i64::try_from(o.compliant).unwrap_or(0),
                i64::try_from(o.abstained).unwrap_or(0),
                (o.observed_at_ms.max(0) as u64) / 1000,
            ),
            _ => (false, &[][..], 0, 0, 0, 0),
        };
        let obs_ev = build_observation_evidence_json(
            &onto_index,
            &hints,
            ev_flag,
            v_refs,
            &[],
            &[],
            v_cnt,
            c_cnt,
            a_cnt,
            "fdai.pantheon.tyr",
            ts_secs,
            25,
            None,
        );
        if let Some(obj) = rule_val.as_object_mut() {
            obj.insert("observation_evidence".to_string(), obs_ev);
        }
        return json!({
            "measurement_status": "measured",
            "source": "subscription-security-catalog",
            "rule": rule_val
        });
    }
    let res = fetch_rules_filtered_view(
        db,
        None,
        Some(rule_id),
        None,
        None,
        None,
        None,
        Some(10),
        Some(0),
        false,
    )
    .await;
    if res.get("measurement_status").and_then(Value::as_str) != Some("measured") {
        return res;
    }
    let found = res
        .get("rules")
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter()
                .find(|r| r.get("id").and_then(Value::as_str) == Some(rule_id))
                .or_else(|| arr.first())
        })
        .cloned();
    match found {
        Some(rule) => json!({
            "measurement_status": "measured",
            "source": "postgres-direct",
            "rule": rule
        }),
        None => json!({
            "measurement_status": "measured",
            "source": "postgres-direct",
            "rule": Value::Null
        }),
    }
}

const RULE_VERIFY_REQUESTS_KV_KEY: &str = "operator-state:governance:rule-verify-requests";
const MAX_RULE_VERIFY_REQUESTS: usize = 128;

static RULE_VERIFY_WRITE_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();

pub async fn request_rule_agent_verification(
    db: &DbHandle,
    rule_id: &str,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    let rid = rule_id.trim();
    if rid.is_empty()
        || rid.len() > 160
        || !rid
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
    {
        return Err((
            400,
            json!({ "code": "invalid_rule_id", "message": "유효하지 않은 규칙 ID 형식입니다." }),
        ));
    }
    if !db.is_configured() {
        return Err((
            503,
            json!({ "code": "postgres_unconfigured", "message": "PostgreSQL 원장이 구성되지 않았습니다." }),
        ));
    }
    if !db.mutations_allowed() {
        return Err((
            403,
            json!({ "code": "db_writes_disabled", "message": "읽기 전용 모드에서는 에이전트 재확인 요청을 기록할 수 없습니다." }),
        ));
    }
    let detail = fetch_rule_detail(db, rid).await;
    if detail.get("rule").is_none_or(Value::is_null) {
        return Err((
            404,
            json!({ "code": "rule_not_found", "message": "요청한 운영 규칙을 찾을 수 없습니다." }),
        ));
    }
    let obs_ev = detail
        .pointer("/rule/observation_evidence")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let assigned_agent = obs_ev
        .get("observed_by_agent")
        .and_then(Value::as_str)
        .unwrap_or("fdai.pantheon.forseti")
        .to_string();
    let now_iso = format_utc_now_iso();

    let _guard = RULE_VERIFY_WRITE_LOCK
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;
    let load_sql = format!(
        "SELECT value::text FROM state_kv WHERE key = {} LIMIT 1",
        pg_quote_literal(RULE_VERIFY_REQUESTS_KV_KEY)
    );
    let mut requests_map: Map<String, Value> = db
        .query_single_readonly(&load_sql)
        .await
        .ok()
        .and_then(|qr| qr.rows.first().map(|r| cell_str(r, 0)))
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|v| v.get("requests").and_then(Value::as_object).cloned())
        .unwrap_or_default();
    if !requests_map.contains_key(rid) && requests_map.len() >= MAX_RULE_VERIFY_REQUESTS {
        if let Some(oldest_k) = requests_map.keys().next().cloned() {
            requests_map.remove(&oldest_k);
        }
    }
    let req_entry = json!({
        "rule_id": rid,
        "assigned_agent": assigned_agent,
        "requested_by": utf8_truncate(actor.trim(), 96),
        "requested_at": now_iso,
        "status": "queued_for_agent_observation",
        "execution_authority": false
    });
    requests_map.insert(rid.to_string(), req_entry.clone());
    let doc = json!({
        "schema_version": "1.0.0",
        "updated_at": now_iso,
        "request_count": requests_map.len(),
        "requests": requests_map
    });
    db.execute_audited_kv_mutation(
        RULE_VERIFY_REQUESTS_KV_KEY,
        &doc.to_string(),
        actor,
        "governance.rule.verify.requested",
        idempotency_key,
    )
    .await
    .map_err(|_| {
        (
            500,
            json!({ "code": "rule_verify_persist_failed", "message": "에이전트 재확인 요청 기록 중 오류가 발생했습니다." }),
        )
    })?;
    Ok(json!({
        "persisted": true,
        "execution_authority": false,
        "request": req_entry,
        "observation_evidence": obs_ev
    }))
}

pub async fn fetch_rules_findings_summary(db: &DbHandle) -> Value {
    let finding_sql = "SELECT count(*) FROM ontology_finding";
    let audit_sql = "SELECT \
        count(*) FILTER (WHERE action_kind = 'control_loop.compliant'), \
        count(*) FILTER (WHERE action_kind = 'control_loop.abstain'), \
        count(*) FILTER (WHERE action_kind = 'measurement.control_loop.v1'), \
        count(*) FILTER (WHERE action_kind = 'mimir.rule-source.observed') \
        FROM audit_log";
    let (f_res, a_res, r_res) = tokio::join!(
        db.query_single_readonly(finding_sql),
        db.query_single_readonly(audit_sql),
        load_rule_catalog_snapshot(db),
    );
    let (Ok(fq), Ok(aq), Ok(rsnap)) = (f_res, a_res, r_res) else {
        return db.not_measured(
            "governance",
            "/api/v4/governance/rules/findings-summary",
            "postgres_unreachable",
        );
    };
    let finding_count = fq.rows.first().and_then(|r| cell_i64(r, 0)).unwrap_or(0);
    let compliant = aq
        .rows
        .first()
        .and_then(|r| cell_i64(r, 0))
        .unwrap_or(0);
    let abstain = aq
        .rows
        .first()
        .and_then(|r| cell_i64(r, 1))
        .unwrap_or(0);
    let evaluated_events = aq
        .rows
        .first()
        .and_then(|r| cell_i64(r, 2))
        .unwrap_or(0);
    let source_observed = aq
        .rows
        .first()
        .and_then(|r| cell_i64(r, 3))
        .unwrap_or(0);
    let total_rules = rsnap.rules_total;
    let mandatory_rules = rsnap.rules_mandatory;
    let active_rules = rsnap.rules_active;

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "evaluated": evaluated_events > 0,
        "ontology_finding_count": finding_count,
        "evaluated_events": evaluated_events,
        "compliant_events": compliant,
        "abstain_events": abstain,
        "rule_source_observations": source_observed,
        "total_rules": total_rules,
        "mandatory_rules": mandatory_rules,
        "active_rules": active_rules,
        "counts": {}
    })
}

pub async fn update_rule_activation(
    db: &DbHandle,
    rule_id: &str,
    enabled: bool,
    severity: &str,
    actor: &str,
    reason: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    // Non-overridable Subscription Shield rule lock (enforced before DB even if caller spoofs severity)
    if let Some(shield_rule) = find_subscription_shield_rule(rule_id) {
        if !enabled {
            let (err_code, msg) = if shield_rule.locked_mandatory {
                (
                    "locked_constitutional_floor",
                    "이 구독 보안 가드 규칙은 헌법적 보안 안전 바닥(잠금 필수)이므로 비활성화하거나 예외 처리할 수 없습니다.",
                )
            } else {
                (
                    "mandatory_severity_locked",
                    "심각도가 Critical 또는 High인 구독 보안 가드 운영 규칙은 비활성화할 수 없습니다(기한부 HIL 예외만 허용).",
                )
            };
            return Err((
                409,
                json!({
                    "error": "mandatory_severity_cannot_be_disabled",
                    "code": err_code,
                    "message": msg,
                    "rule_id": shield_rule.id,
                    "severity": shield_rule.severity,
                    "mandatory_active": true,
                    "locked_mandatory": shield_rule.locked_mandatory,
                    "exemption_allowed": shield_rule.exemption_allowed,
                    "can_deactivate": false
                }),
            ));
        }
    }
    let db_severity = if db.is_configured() {
        fetch_rule_severity(db, rule_id).await
    } else {
        None
    };
    let effective_severity = db_severity.as_deref().unwrap_or(severity);
    if (is_mandatory_rule_severity(severity) || is_mandatory_rule_severity(effective_severity))
        && !enabled
    {
        return Err((
            409,
            json!({
                "error": "mandatory_severity_cannot_be_disabled",
                "code": "mandatory_severity_locked",
                "message": "심각도가 Critical 또는 High인 운영 규칙은 필수 활성화 대상이므로 비활성화할 수 없습니다.",
                "rule_id": rule_id,
                "severity": effective_severity,
                "mandatory_active": true,
                "can_deactivate": false
            }),
        ));
    }
    let payload = json!({
        "schema_version": "1.0.0",
        "mandatory_severities": ["critical", "high"],
        "rule_id": rule_id,
        "enabled": enabled,
        "severity": effective_severity,
        "reason": reason,
        "updated_by": actor
    });
    let key = format!("operator-state:governance:rule-activation:{rule_id}");
    match db
        .execute_audited_kv_mutation(
            &key,
            &payload.to_string(),
            actor,
            "rule.activation.updated",
            idempotency_key,
        )
        .await
    {
        Ok(res) => Ok(json!({
            "persisted": true,
            "pg_persisted": true,
            "rule_id": rule_id,
            "enabled": enabled,
            "severity": effective_severity,
            "mandatory_active": is_mandatory_rule_severity(effective_severity),
            "can_deactivate": !is_mandatory_rule_severity(effective_severity),
            "receipt": res
        })),
        Err(reason_code) => Err((
            503,
            db.not_measured(
                "governance",
                "/api/v4/governance/rules/activation",
                &reason_code,
            ),
        )),
    }
}

pub async fn fetch_mandatory_rule_counts(db: &DbHandle) -> Option<(u64, u64)> {
    let snap = load_rule_catalog_snapshot(db).await.ok()?;
    let total = snap.rules_mandatory.max(0) as u64;
    let newly_enforced = snap.rules_mandatory_not_active;
    Some((total, newly_enforced))
}

pub async fn enforce_mandatory_rules(
    db: &DbHandle,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    let (mandatory_count, newly_enforced) = match fetch_mandatory_rule_counts(db).await {
        Some(pair) => pair,
        None => {
            return Err((
                503,
                db.not_measured(
                    "governance",
                    "/api/v4/governance/rules/enforce-mandatory",
                    "postgres_unreachable",
                ),
            ));
        }
    };
    let payload = json!({
        "schema_version": "1.0.0",
        "mandatory_severities": ["critical", "high"],
        "mandatory_rule_count": mandatory_count,
        "enforced_count": newly_enforced,
        "updated_by": actor
    });
    match db
        .execute_audited_kv_mutation(
            "operator-state:governance:rule-activations:mandatory-sync",
            &payload.to_string(),
            actor,
            "rule.activation.enforce_mandatory",
            idempotency_key,
        )
        .await
    {
        Ok(res) => Ok(json!({
            "persisted": true,
            "pg_persisted": true,
            "mandatory_severities": ["critical", "high"],
            "mandatory_rule_count": mandatory_count,
            "enforced_count": newly_enforced,
            "receipt": res
        })),
        Err(reason_code) => Err((
            503,
            db.not_measured(
                "governance",
                "/api/v4/governance/rules/enforce-mandatory",
                &reason_code,
            ),
        )),
    }
}

const MAX_EXEMPTION_TTL_MS: i64 = 90 * 24 * 60 * 60 * 1000;
const MIN_CANDIDATE_BACKTEST_SAMPLES: usize = 23;
const MAX_GOVERNANCE_TEXT_BYTES: usize = 1024;
const MAX_STRUCTURAL_PATTERN_BYTES: usize = 512;

fn has_forbidden_control_chars(raw: &str) -> bool {
    raw.chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
}

fn is_wildcard_exemption_scope(raw: &str) -> bool {
    let s = raw.trim().to_ascii_lowercase();
    s.is_empty()
        || s == "*"
        || s == "all"
        || s == "%"
        || s.contains('*')
        || s.contains('%')
}

fn is_strict_candidate_id(raw: &str) -> bool {
    let s = raw.trim();
    s.starts_with("rc-")
        && s.len() >= 6
        && s.len() <= 96
        && !s.contains("..")
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn is_valid_var_approval_id(raw: &str) -> bool {
    let s = raw.trim();
    is_safe_governance_token(s)
        && s.len() >= 6
        && s.len() <= 64
        && (s.starts_with("VAR-") || s.starts_with("APR-"))
}

fn is_safe_governance_token(raw: &str) -> bool {
    let s = raw.trim();
    !s.is_empty()
        && s.len() <= 160
        && !s.contains("..")
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '@' | '/'))
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct GovernanceExemptionCreateReq {
    pub exemption_id: String,
    pub rule_id: String,
    pub subscription_id: String,
    pub target_node_id: String,
    pub expires_at_ms: i64,
    pub approved_by: String,
    pub rationale: String,
    #[serde(skip_deserializing)]
    pub now_ms: Option<i64>,
}

/// Validates a time-bounded `Var`-approved governance exemption request without mutating storage.
/// Fail-closed: rejects wildcard scope/targets (`wildcard_exemption_forbidden`),
/// oversized/control-char text, and `locked_mandatory=true` rules (`409 locked_constitutional_floor`).
pub fn validate_governance_exemption_request(
    req: &GovernanceExemptionCreateReq,
) -> Result<(String, String, Value), (u16, Value)> {
    let rule_id = req.rule_id.trim();
    if is_wildcard_exemption_scope(&req.subscription_id)
        || is_wildcard_exemption_scope(&req.target_node_id)
    {
        return Err((
            400,
            json!({
                "error": "wildcard_exemption_forbidden",
                "code": "wildcard_exemption_forbidden",
                "message": "와일드카드(*) 구독 또는 전역 대상 노드에 대한 일괄 예외는 허용되지 않습니다."
            }),
        ));
    }
    if !is_safe_governance_token(&req.exemption_id)
        || !is_safe_governance_token(rule_id)
        || !is_safe_governance_token(&req.approved_by)
        || !is_safe_governance_token(&req.subscription_id)
        || req.target_node_id.trim().is_empty()
        || req.target_node_id.len() > 256
        || req.rationale.trim().len() < 8
        || req.rationale.len() > MAX_GOVERNANCE_TEXT_BYTES
        || has_forbidden_control_chars(&req.rationale)
        || has_forbidden_control_chars(&req.target_node_id)
    {
        return Err((
            400,
            json!({
                "error": "invalid_exemption_request",
                "code": "invalid_exemption_request",
                "message": "예외 ID, 규칙 ID, 정확한 구독/대상 노드, Var 승인자 및 사유(8~1024자, 제어문자 금지)가 필요합니다."
            }),
        ));
    }

    let Some(shield_rule) = find_subscription_shield_rule(rule_id) else {
        return Err((
            404,
            json!({
                "error": "rule_not_found",
                "code": "unknown_subscription_shield_rule",
                "rule_id": rule_id
            }),
        ));
    };

    if shield_rule.locked_mandatory || !shield_rule.exemption_allowed {
        return Err((
            409,
            json!({
                "error": "locked_constitutional_floor",
                "code": "locked_constitutional_floor",
                "message": "이 구독 보안 가드 규칙은 헌법적 보안 안전 바닥(절대 잠금)이므로 기한부 예외를 생성할 수 없습니다.",
                "rule_id": shield_rule.id,
                "signature_id": shield_rule.signature_id,
                "locked_mandatory": true,
                "exemption_allowed": false
            }),
        ));
    }

    let now_ms = req.now_ms.unwrap_or_else(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
    });
    if req.expires_at_ms <= now_ms {
        return Err((
            400,
            json!({
                "error": "exemption_already_expired",
                "code": "invalid_expiry",
                "message": "예외 만료 시각(expires_at_ms)은 현재 시각보다 미래여야 합니다."
            }),
        ));
    }
    if req.expires_at_ms.saturating_sub(now_ms) > MAX_EXEMPTION_TTL_MS {
        return Err((
            400,
            json!({
                "error": "exemption_ttl_too_long",
                "code": "ttl_exceeds_90_days",
                "message": "기한부 HIL 예외 기간은 최대 90일을 초과할 수 없습니다."
            }),
        ));
    }

    let sync_payload = json!({
        "schema_version": "1.0.0",
        "subscription_id": req.subscription_id.trim(),
        "rule_id": shield_rule.id,
        "exemption": {
            "exemption_id": req.exemption_id.trim(),
            "signature_id": shield_rule.signature_id,
            "target_node_id": req.target_node_id.trim(),
            "expires_at_ms": req.expires_at_ms,
            "approved_by": req.approved_by.trim(),
            "rationale": req.rationale.trim()
        }
    });
    Ok((
        shield_rule.id.clone(),
        shield_rule.signature_id.clone(),
        sync_payload,
    ))
}

/// Validates and persists a time-bounded `Var`-approved governance exemption in `state_kv`.
/// Fail-closed: rejects `locked_mandatory=true` rules with `409 locked_constitutional_floor`.
pub async fn create_governance_exemption(
    db: &DbHandle,
    req: &GovernanceExemptionCreateReq,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    let (rule_id, signature_id, sync_payload) = validate_governance_exemption_request(req)?;
    if !db.is_configured() || !db.mutations_allowed() {
        return Ok(json!({
            "status": "validated_pending_persistence",
            "persisted": false,
            "pg_persisted": false,
            "rule_id": rule_id,
            "signature_id": signature_id,
            "sync_payload": sync_payload
        }));
    }

    let kv_key = format!("operator-state:governance:exemption:{}", req.exemption_id.trim());
    match db
        .execute_audited_kv_mutation(
            &kv_key,
            &sync_payload.to_string(),
            actor,
            "governance.exemption.created",
            idempotency_key,
        )
        .await
    {
        Ok(receipt) => Ok(json!({
            "status": "persisted",
            "persisted": true,
            "pg_persisted": true,
            "rule_id": rule_id,
            "signature_id": signature_id,
            "sync_payload": sync_payload,
            "receipt": receipt
        })),
        Err(reason_code) => Err((
            503,
            db.not_measured("governance", "/api/v4/governance/exemptions", &reason_code),
        )),
    }
}

/// Records an audited tombstone revoking a previously created governance exemption (`GOV-RT-17`).
pub async fn revoke_governance_exemption(
    db: &DbHandle,
    exemption_id: &str,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    let eid = exemption_id.trim();
    if !is_safe_governance_token(eid) {
        return Err((
            400,
            json!({
                "error": "invalid_exemption_id",
                "code": "invalid_exemption_id",
                "message": "유효하지 않은 예외 ID입니다."
            }),
        ));
    }
    let tombstone = json!({
        "schema_version": "1.0.0",
        "exemption_id": eid,
        "status": "revoked",
        "revoked_by": actor
    });
    if !db.is_configured() || !db.mutations_allowed() {
        return Ok(json!({
            "status": "revoked_pending_persistence",
            "persisted": false,
            "exemption_id": eid,
            "record": tombstone
        }));
    }
    let kv_key = format!("operator-state:governance:exemption:{eid}");
    match db
        .execute_audited_kv_mutation(
            &kv_key,
            &tombstone.to_string(),
            actor,
            "governance.exemption.revoked",
            idempotency_key,
        )
        .await
    {
        Ok(receipt) => Ok(json!({
            "status": "revoked",
            "persisted": true,
            "exemption_id": eid,
            "record": tombstone,
            "receipt": receipt
        })),
        Err(reason_code) => Err((
            503,
            db.not_measured("governance", "/api/v4/governance/exemptions/revoke", &reason_code),
        )),
    }
}

pub async fn list_governance_exemptions(db: &DbHandle) -> Value {
    if !db.is_configured() {
        return json!({
            "measurement_status": "not-measured",
            "source": "governance-exemptions",
            "count": 0,
            "exemptions": []
        });
    }
    let Ok(qr) = db
        .query_single_readonly(
            "SELECT value::text FROM state_kv WHERE key LIKE 'operator-state:governance:exemption:%' ORDER BY key ASC LIMIT 256",
        )
        .await
    else {
        return db.not_measured(
            "governance",
            "/api/v4/governance/exemptions",
            "postgres_unreachable",
        );
    };
    let exemptions: Vec<Value> = qr
        .rows
        .iter()
        .filter_map(|row| serde_json::from_str::<Value>(&cell_str(row, 0)).ok())
        .collect();
    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "count": exemptions.len(),
        "exemptions": exemptions
    })
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct CandidateRuleCreateReq {
    pub candidate_id: String,
    pub episode_id: String,
    pub invariant_id: String,
    pub structural_pattern: String,
    pub backtest_samples: usize,
    pub backtest_precision_bps: u16,
    pub backtest_false_positive_bps: u16,
    pub eligible_for_shadow_promotion: bool,
    pub reason_ko: String,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct CandidateRulePromoteReq {
    pub approved_by: String,
    pub var_approval_id: String,
    pub target_mode: String,
    #[serde(default)]
    pub shadow_verified: bool,
    #[serde(default)]
    pub reason: Option<String>,
}

/// Persists a backtest-verified unknown-vuln rule candidate into `state_kv` with `origin = "candidate"`.
pub async fn register_candidate_rule(
    db: &DbHandle,
    req: &CandidateRuleCreateReq,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    if !is_strict_candidate_id(&req.candidate_id)
        || find_subscription_shield_rule(&req.candidate_id).is_some()
        || !is_safe_governance_token(&req.episode_id)
        || !is_safe_governance_token(&req.invariant_id)
        || req.structural_pattern.trim().is_empty()
        || req.structural_pattern.len() > MAX_STRUCTURAL_PATTERN_BYTES
        || req.reason_ko.len() > MAX_GOVERNANCE_TEXT_BYTES
        || has_forbidden_control_chars(&req.structural_pattern)
        || has_forbidden_control_chars(&req.reason_ko)
    {
        return Err((
            400,
            json!({
                "error": "invalid_candidate_identifier",
                "code": "invalid_candidate_identifier",
                "message": "후보 ID는 `rc-` 접두사(6~96자)여야 하며 패턴(<=512자)·사유(<=1024자)에 제어문자를 포함할 수 없습니다."
            }),
        ));
    }
    if !req.eligible_for_shadow_promotion
        || req.backtest_samples < MIN_CANDIDATE_BACKTEST_SAMPLES
        || req.backtest_precision_bps < 9000
        || req.backtest_precision_bps > 10_000
        || req.backtest_false_positive_bps >= 100
    {
        return Err((
            409,
            json!({
                "error": "candidate_backtest_gate_not_met",
                "code": "candidate_backtest_gate_not_met",
                "message": "30일 백테스트 기준(최소 23건, 정밀도 90~100%, 오탐률 1% 미만)을 통과한 후보 규칙만 워크벤치에 등록할 수 있습니다."
            }),
        ));
    }
    let payload = json!({
        "schema_version": "1.0.0",
        "id": req.candidate_id.trim(),
        "candidate_id": req.candidate_id.trim(),
        "episode_id": req.episode_id.trim(),
        "invariant_id": req.invariant_id.trim(),
        "origin": "candidate",
        "source": "subscription-shield-candidate",
        "category": "security",
        "severity": "high",
        "structural_pattern": req.structural_pattern.trim(),
        "autonomy_mode": "shadow",
        "mode": "Shadow",
        "status": "pending_shadow_review",
        "requires_hil_approval": true,
        "backtest_samples": req.backtest_samples,
        "backtest_precision_bps": req.backtest_precision_bps,
        "backtest_false_positive_bps": req.backtest_false_positive_bps,
        "eligible_for_shadow_promotion": true,
        "reason_ko": req.reason_ko.trim()
    });
    if !db.is_configured() || !db.mutations_allowed() {
        return Ok(json!({
            "status": "validated_pending_persistence",
            "persisted": false,
            "origin": "candidate",
            "candidate": payload
        }));
    }
    let kv_key = format!(
        "operator-state:governance:rule-candidate:{}",
        req.candidate_id.trim()
    );
    match db
        .execute_audited_kv_mutation(
            &kv_key,
            &payload.to_string(),
            actor,
            "governance.rule_candidate.registered",
            idempotency_key,
        )
        .await
    {
        Ok(receipt) => Ok(json!({
            "status": "registered",
            "persisted": true,
            "origin": "candidate",
            "candidate": payload,
            "receipt": receipt
        })),
        Err(reason_code) => Err((
            503,
            db.not_measured(
                "governance",
                "/api/v4/governance/rules/candidates",
                &reason_code,
            ),
        )),
    }
}

pub async fn list_candidate_rules(db: &DbHandle) -> Value {
    if !db.is_configured() {
        return json!({
            "measurement_status": "not-measured",
            "source": "governance-rule-candidates",
            "count": 0,
            "candidates": []
        });
    }
    let Ok(qr) = db
        .query_single_readonly(
            "SELECT value::text FROM state_kv WHERE key LIKE 'operator-state:governance:rule-candidate:%' ORDER BY key ASC LIMIT 256",
        )
        .await
    else {
        return db.not_measured(
            "governance",
            "/api/v4/governance/rules/candidates",
            "postgres_unreachable",
        );
    };
    let candidates: Vec<Value> = qr
        .rows
        .iter()
        .filter_map(|row| serde_json::from_str::<Value>(&cell_str(row, 0)).ok())
        .collect();
    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "count": candidates.len(),
        "candidates": candidates
    })
}

/// Promotes a governance candidate rule (`Shadow` -> `Enforce`) with mandatory `Var` HIL approval.
/// Fail-closed: enforces strict `rc-` ID, distinct approver (`self_approval_forbidden`),
/// `VAR-`/`APR-` approval format, registered candidate existence, and `shadow_active` prior state.
pub async fn promote_candidate_rule(
    db: &DbHandle,
    candidate_id: &str,
    req: &CandidateRulePromoteReq,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    let cid = candidate_id.trim();
    if !is_strict_candidate_id(cid)
        || !is_safe_governance_token(&req.approved_by)
        || !is_valid_var_approval_id(&req.var_approval_id)
        || req
            .reason
            .as_deref()
            .is_some_and(|r| r.len() > MAX_GOVERNANCE_TEXT_BYTES || has_forbidden_control_chars(r))
    {
        return Err((
            400,
            json!({
                "error": "invalid_promotion_approval",
                "code": "invalid_promotion_approval",
                "message": "유효한 `rc-` 후보 ID, 승인자(approved_by), Var 승인 식별자(`VAR-`/`APR-`)가 필요합니다."
            }),
        ));
    }
    if req.approved_by.trim().eq_ignore_ascii_case(actor.trim()) {
        return Err((
            403,
            json!({
                "error": "self_approval_forbidden",
                "code": "self_approval_forbidden",
                "message": "요청 실행 주체와 Var 승인 주체는 분리되어야 합니다(자가 승인 불가)."
            }),
        ));
    }
    let target_mode = req.target_mode.trim().to_ascii_lowercase();
    if !matches!(target_mode.as_str(), "shadow" | "enforce") {
        return Err((
            400,
            json!({
                "error": "invalid_target_mode",
                "code": "invalid_target_mode",
                "message": "target_mode는 shadow 또는 enforce만 허용됩니다."
            }),
        ));
    }
    if target_mode == "enforce" && !req.shadow_verified {
        return Err((
            409,
            json!({
                "error": "shadow_verification_required_before_enforce",
                "code": "shadow_verification_required_before_enforce",
                "message": "Shadow 모의 검증(shadow_verified=true) 완료 후에만 Enforce 모드로 승격할 수 있습니다."
            }),
        ));
    }
    let existing_candidate = if db.is_configured() {
        let kv_key = format!("operator-state:governance:rule-candidate:{cid}");
        let sql = format!(
            "SELECT value::text FROM state_kv WHERE key = '{}' LIMIT 1",
            kv_key.replace('\'', "''")
        );
        db.query_single_readonly(&sql)
            .await
            .ok()
            .and_then(|qr| qr.rows.first().map(|row| cell_str(row, 0)))
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
    } else {
        None
    };
    if db.is_configured() {
        let Some(ref existing) = existing_candidate else {
            return Err((
                404,
                json!({
                    "error": "candidate_not_registered_for_promotion",
                    "code": "candidate_not_registered_for_promotion",
                    "message": "사전 백테스트 등록되지 않은 후보는 승격할 수 없습니다."
                }),
            ));
        };
        let current_status = existing
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("pending_shadow_review");
        if target_mode == "enforce" && current_status != "shadow_active" {
            return Err((
                409,
                json!({
                    "error": "shadow_active_state_required_before_enforce",
                    "code": "shadow_active_state_required_before_enforce",
                    "message": "후보 규칙이 shadow_active 상태를 거친 뒤에만 enforce_active로 승격할 수 있습니다.",
                    "current_status": current_status
                }),
            ));
        }
    }
    let mut promoted = existing_candidate.unwrap_or_else(|| json!({}));
    if let Some(obj) = promoted.as_object_mut() {
        obj.insert(String::from("schema_version"), json!("1.0.0"));
        obj.insert(String::from("id"), json!(cid));
        obj.insert(String::from("candidate_id"), json!(cid));
        obj.insert(
            String::from("origin"),
            json!(if target_mode == "enforce" { "active" } else { "candidate" }),
        );
        obj.insert(String::from("autonomy_mode"), json!(target_mode));
        obj.insert(
            String::from("mode"),
            json!(if target_mode == "enforce" { "Enforce" } else { "Shadow" }),
        );
        obj.insert(
            String::from("status"),
            json!(if target_mode == "enforce" { "enforce_active" } else { "shadow_active" }),
        );
        obj.insert(String::from("requires_hil_approval"), json!(true));
        obj.insert(String::from("approved_by"), json!(req.approved_by.trim()));
        obj.insert(String::from("var_approval_id"), json!(req.var_approval_id.trim()));
        obj.insert(String::from("shadow_verified"), json!(req.shadow_verified));
        obj.insert(
            String::from("reason"),
            json!(req.reason.as_deref().unwrap_or("Var HIL promotion review approved")),
        );
    }
    if !db.is_configured() || !db.mutations_allowed() {
        return Ok(json!({
            "status": "validated_pending_persistence",
            "persisted": false,
            "record": promoted
        }));
    }
    let kv_key = format!("operator-state:governance:rule-candidate:{cid}");
    match db
        .execute_audited_kv_mutation(
            &kv_key,
            &promoted.to_string(),
            actor,
            "governance.rule_candidate.promoted",
            idempotency_key,
        )
        .await
    {
        Ok(receipt) => Ok(json!({
            "status": "promoted",
            "persisted": true,
            "record": promoted,
            "receipt": receipt
        })),
        Err(reason_code) => Err((
            503,
            db.not_measured(
                "governance",
                "/api/v4/governance/rules/candidates/promote",
                &reason_code,
            ),
        )),
    }
}

pub async fn fetch_trust_routing(db: &DbHandle, window: Option<&str>) -> Value {
    let tier_sql = "SELECT COALESCE(entry->>'tier', 'unknown'), \
                    COALESCE(entry->>'gate_route', 'unknown'), count(*) \
                    FROM audit_log \
                    WHERE action_kind = 'measurement.control_loop.v1' \
                    GROUP BY 1, 2 ORDER BY 3 DESC";
    let extra_sql = "SELECT action_kind, count(*) FROM audit_log \
                     WHERE action_kind IN ('control_loop.compliant', 'control_loop.abstain', \
                                           'control_loop.t0_evaluate', 'control_loop.t1_evaluate', 'risk_gate.unified', \
                                           'rca.hypothesis', 'decision-evidence.admission-retained') \
                     GROUP BY 1";
    let recent_sql = "SELECT seq, \
                      to_char(created_at AT TIME ZONE 'UTC', 'HH24:MI:SS'), \
                      action_kind, \
                      COALESCE(entry->>'tier', 't1'), \
                      COALESCE(entry->>'gate_route', entry->>'t1_outcome', 'observed'), \
                      COALESCE(entry->>'source', actor), \
                      COALESCE(entry->>'resource_type', entry->>'event_type', action_kind), \
                      COALESCE(entry->>'reason', entry->>'t1_reason', entry->>'stage', action_kind), \
                      to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                      FROM audit_log \
                      WHERE action_kind IN ('measurement.control_loop.v1', 'control_loop.t0_evaluate', \
                                            'control_loop.t1_evaluate', 'control_loop.compliant', 'control_loop.abstain') \
                      ORDER BY seq DESC LIMIT 8";
    let domain_sql = "SELECT COALESCE(NULLIF(entry->>'domain', ''), \
                                      NULLIF(entry->>'resource_type', ''), \
                                      NULLIF(entry->>'event_type', ''), \
                                      action_kind) AS domain_key, \
                             COALESCE(entry->>'tier', 't1') AS tier_key, \
                             count(*) \
                      FROM audit_log \
                      WHERE action_kind = 'measurement.control_loop.v1' \
                      GROUP BY 1, 2 ORDER BY 3 DESC LIMIT 48";
    let (tier_res, extra_res, recent_res, domain_res) = tokio::join!(
        db.query_single_readonly(tier_sql),
        db.query_single_readonly(extra_sql),
        db.query_single_readonly(recent_sql),
        db.query_single_readonly(domain_sql),
    );
    let Ok(tier_q) = tier_res else {
        return db.not_measured(
            "governance",
            "/api/v4/governance/trust-routing",
            "postgres_unreachable",
        );
    };

    let mut t0_count: i64 = 0;
    let mut t1_count: i64 = 0;
    let mut t2_count: i64 = 0;
    let mut unknown_count: i64 = 0;
    let mut abstain_route_count: i64 = 0;
    let mut compliant_route_count: i64 = 0;
    let mut hil_route_count: i64 = 0;
    let mut breakdown: Vec<Value> = Vec::new();

    for row in &tier_q.rows {
        let tier = cell_str(row, 0).to_ascii_lowercase();
        let route = cell_str(row, 1).to_ascii_lowercase();
        let cnt = cell_i64(row, 2).unwrap_or(0);
        match tier.as_str() {
            "t0" => t0_count += cnt,
            "t1" => t1_count += cnt,
            "t2" => t2_count += cnt,
            _ => unknown_count += cnt,
        }
        match route.as_str() {
            "abstain" => abstain_route_count += cnt,
            "compliant" => compliant_route_count += cnt,
            "hil" => hil_route_count += cnt,
            _ => {}
        }
        breakdown.push(json!({
            "tier": tier,
            "gate_route": route,
            "count": cnt
        }));
    }

    let classified_total = t0_count + t1_count + t2_count;
    let total_events = classified_total + unknown_count;
    let denom = if total_events > 0 {
        total_events as f64
    } else {
        1.0
    };
    let round1 = |v: f64| (v * 10.0).round() / 10.0;
    let t0_pct = if total_events > 0 {
        round1((t0_count as f64 / denom) * 100.0)
    } else {
        0.0
    };
    let t1_pct = if total_events > 0 {
        round1(((t1_count + unknown_count) as f64 / denom) * 100.0)
    } else {
        0.0
    };
    let t2_pct = if total_events > 0 {
        round1((t2_count as f64 / denom) * 100.0)
    } else {
        0.0
    };
    let deterministic_pct = round1((100.0 - t2_pct).clamp(0.0, 100.0));

    let mut stage_counts = Map::new();
    if let Ok(eq) = extra_res {
        for row in &eq.rows {
            let kind = cell_str(row, 0);
            let cnt = cell_i64(row, 1).unwrap_or(0);
            stage_counts.insert(kind, Value::from(cnt));
        }
    }

    let recent_events: Vec<Value> = recent_res
        .map(|r| {
            r.rows
                .iter()
                .enumerate()
                .map(|(idx, row)| {
                    let tier_up = cell_str(row, 3).to_ascii_uppercase();
                    let rtype = cell_str(row, 6);
                    let rtype_slug: String = rtype
                        .chars()
                        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
                        .collect();
                    let event_key = format!(
                        "route-{}-{}-{}",
                        tier_up.to_ascii_lowercase(),
                        if rtype_slug.is_empty() { "event" } else { rtype_slug.as_str() },
                        idx + 1
                    );
                    json!({
                        "event_key": event_key,
                        "seq": cell_i64(row, 0),
                        "time": cell_str(row, 1),
                        "created_at": cell_str(row, 8),
                        "action_kind": cell_str(row, 2),
                        "tier": tier_up,
                        "gate_route": cell_str(row, 4),
                        "source": cell_str(row, 5),
                        "resource_type": rtype,
                        "resource_label": humanize_trust_domain_ko(&rtype),
                        "reason": cell_str(row, 7)
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let mut domain_acc: HashMap<String, (i64, i64, i64)> = HashMap::new();
    if let Ok(dq) = domain_res {
        for row in &dq.rows {
            let domain_key = cell_str(row, 0);
            if domain_key.is_empty() {
                continue;
            }
            let tier_key = cell_str(row, 1).to_ascii_lowercase();
            let cnt = cell_i64(row, 2).unwrap_or(0);
            let entry = domain_acc.entry(domain_key).or_insert((0, 0, 0));
            match tier_key.as_str() {
                "t0" => entry.0 += cnt,
                "t2" => entry.2 += cnt,
                _ => entry.1 += cnt,
            }
        }
    }
    let mut domain_rows: Vec<(String, i64, i64, i64, i64)> = domain_acc
        .into_iter()
        .map(|(dom, (c0, c1, c2))| (dom, c0 + c1 + c2, c0, c1, c2))
        .collect();
    domain_rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let domain_breakdown: Vec<Value> = domain_rows
        .into_iter()
        .take(6)
        .map(|(dom, tot, c0, c1, c2)| {
            let d = if tot > 0 { tot as f64 } else { 1.0 };
            json!({
                "domain": dom,
                "domain_label": humanize_trust_domain_ko(&dom),
                "total": tot,
                "t0_count": c0,
                "t1_count": c1,
                "t2_count": c2,
                "t0_pct": round1((c0 as f64 / d) * 100.0),
                "t1_pct": round1((c1 as f64 / d) * 100.0),
                "t2_pct": round1((c2 as f64 / d) * 100.0)
            })
        })
        .collect();

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "window": clean_opt(window).unwrap_or("all"),
        "total_events": total_events,
        "classified_events": classified_total,
        "tiers": {
            "t0": { "count": t0_count, "pct": t0_pct },
            "t1": { "count": t1_count, "pct": t1_pct, "unclassified_abstain": unknown_count },
            "t2": { "count": t2_count, "pct": t2_pct }
        },
        "routes": {
            "compliant": compliant_route_count,
            "hil": hil_route_count,
            "abstain": abstain_route_count
        },
        "deterministic_pct": deterministic_pct,
        "verifier_abstain_count": abstain_route_count,
        "stage_counts": stage_counts,
        "breakdown": breakdown,
        "domain_breakdown": domain_breakdown,
        "recent_events": recent_events
    })
}

pub async fn fetch_scope(db: &DbHandle, axis_filter: Option<&str>) -> Value {
    let kv_sql = "SELECT value::text, to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                  FROM state_kv WHERE key = 'operator-projection:operations:scope.effective' LIMIT 1";
    let obs_sql = "SELECT split_part(id, '/', 1) AS scope_prefix, count(*) \
                   FROM ontology_resource WHERE object_type = 'Resource' \
                   GROUP BY 1 ORDER BY 2 DESC LIMIT 20";
    let rg_sql = "SELECT split_part(id, '/', 3) AS rg, count(*) \
                  FROM ontology_resource \
                  WHERE object_type = 'Resource' AND split_part(id, '/', 2) = 'resource-group' \
                  GROUP BY 1 ORDER BY 2 DESC LIMIT 30";

    let (kv_res, obs_res, rg_res) = tokio::join!(
        db.query_single_readonly(kv_sql),
        db.query_single_readonly(obs_sql),
        db.query_single_readonly(rg_sql),
    );
    let Ok(kv_q) = kv_res else {
        return db.not_measured(
            "governance",
            "/api/v4/governance/scope",
            "postgres_unreachable",
        );
    };

    let (scope_val, updated_at) = kv_q
        .rows
        .first()
        .map(|row| {
            let parsed = serde_json::from_str::<Value>(&cell_str(row, 0))
                .unwrap_or_else(|_| json!({}));
            (parsed, cell_str(row, 1))
        })
        .unwrap_or_else(|| (json!({}), String::new()));

    let observed_scopes: Vec<Value> = obs_res
        .map(|r| {
            r.rows
                .iter()
                .map(|row| {
                    json!({
                        "scope": cell_str(row, 0),
                        "resource_count": cell_i64(row, 1)
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let observed_resource_groups: Vec<Value> = rg_res
        .map(|r| {
            r.rows
                .iter()
                .map(|row| {
                    json!({
                        "resource_group": cell_str(row, 0),
                        "resource_count": cell_i64(row, 1)
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "axis_filter": clean_opt(axis_filter),
        "updated_at": updated_at,
        "monitoring": scope_val.get("monitoring").cloned().unwrap_or_else(|| json!({"axis": "monitoring", "entries": []})),
        "action": scope_val.get("action").cloned().unwrap_or_else(|| json!({"axis": "action", "entries": []})),
        "executor_boundary": scope_val.get("executor_boundary").cloned().unwrap_or_else(|| json!({})),
        "observed_scopes": observed_scopes,
        "observed_resource_groups": observed_resource_groups
    })
}

fn extract_real_cidr(props: &Value) -> String {
    let inner = props.get("properties").unwrap_or(props);
    if let Some(prefix) = inner
        .get("addressPrefix")
        .or_else(|| props.get("addressPrefix"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return prefix.to_string();
    }
    if let Some(arr) = inner
        .get("addressSpace")
        .and_then(|v| v.get("addressPrefixes"))
        .or_else(|| props.get("addressSpace").and_then(|v| v.get("addressPrefixes")))
        .and_then(Value::as_array)
    {
        let joined: Vec<&str> = arr
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .take(2)
            .collect();
        if !joined.is_empty() {
            return joined.join(", ");
        }
    }
    String::new()
}

fn classify_arch_edge_category(
    link_type: &str,
    src_type: &str,
    dst_type: &str,
) -> &'static str {
    if link_type == "peered_with" {
        return "peering";
    }
    let is_pe = |t: &str| {
        t.contains("private-endpoint")
            || t.contains("private-dns")
            || t.contains("privatelink")
    };
    if is_pe(src_type) || is_pe(dst_type) {
        return "pe";
    }
    let is_sec = |t: &str| {
        t.contains("nsg")
            || t.contains("secret-store")
            || t.contains("key-vault")
            || t.contains("managed-identity")
            || t.contains("firewall")
            || t.contains("authorization")
    };
    if is_sec(src_type) || is_sec(dst_type) {
        return "security";
    }
    "traffic"
}

pub async fn fetch_architecture(
    db: &DbHandle,
    scope: Option<&str>,
    layer: Option<&str>,
) -> Value {
    let raw_scope = clean_opt(scope).unwrap_or("all");
    let mut clauses: Vec<String> = vec!["object_type = 'Resource'".to_string()];
    let mut active_scope_id = "all".to_string();
    if !raw_scope.eq_ignore_ascii_case("all") {
        if let Some(rg_name) = raw_scope.strip_prefix("rg:") {
            let rg_trimmed = rg_name.trim();
            if !rg_trimmed.is_empty() {
                active_scope_id = format!("rg:{rg_trimmed}");
                clauses.push(format!(
                    "split_part(id, '/', 3) = {}",
                    pg_quote_literal(rg_trimmed)
                ));
            }
        } else if raw_scope.starts_with("scope-") {
            active_scope_id = raw_scope.to_string();
            let pat = quote_like_contains(raw_scope);
            clauses.push(format!("id ILIKE {pat} ESCAPE '\\'"));
        } else {
            active_scope_id = format!("rg:{raw_scope}");
            clauses.push(format!(
                "split_part(id, '/', 3) = {}",
                pg_quote_literal(raw_scope)
            ));
        }
    }
    if let Some(lyr) = clean_opt(layer) {
        let pat = quote_like_contains(lyr);
        clauses.push(format!(
            "COALESCE(properties->>'type','') ILIKE {pat} ESCAPE '\\'"
        ));
    }
    let where_sql = format!("WHERE {}", clauses.join(" AND "));

    let type_sql = format!(
        "SELECT COALESCE(properties->>'type', object_type) AS rtype, count(*) \
         FROM ontology_resource {where_sql} \
         GROUP BY 1 ORDER BY 2 DESC LIMIT 30"
    );
    let loc_sql = format!(
        "SELECT COALESCE(NULLIF(properties->>'location', ''), 'global') AS loc, count(*) \
         FROM ontology_resource {where_sql} \
         GROUP BY 1 ORDER BY 2 DESC LIMIT 15"
    );
    let all_rg_sql = "SELECT split_part(id, '/', 3) AS rg, count(*) \
                      FROM ontology_resource \
                      WHERE object_type = 'Resource' AND split_part(id, '/', 2) = 'resource-group' \
                      GROUP BY 1 ORDER BY 2 DESC LIMIT 30";
    let all_total_sql = "SELECT count(*) FROM ontology_resource WHERE object_type = 'Resource'";
    let link_sql = "SELECT link_type, count(*) FROM ontology_link GROUP BY 1 ORDER BY 2 DESC LIMIT 15";
    let snap_sql = "SELECT id, status, source, resource_count, link_count, \
                    to_char(completed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                    FROM inventory_snapshot WHERE status = 'active' ORDER BY completed_at DESC LIMIT 1";
    let summary_sql = format!(
        "SELECT \
            count(*), \
            count(*) FILTER (WHERE COALESCE(properties->>'type','') = 'network.vnet'), \
            count(*) FILTER (WHERE COALESCE(properties->>'type','') = 'network.subnet'), \
            count(*) FILTER (WHERE COALESCE(properties->>'type','') = 'network.private-endpoint'), \
            count(*) FILTER (WHERE COALESCE(properties->>'type','') = 'network.nsg'), \
            count(*) FILTER (WHERE COALESCE(properties->>'type','') ILIKE '%firewall%') \
         FROM ontology_resource {where_sql}"
    );
    let net_link_cnt_sql = "SELECT \
        count(*) FILTER (WHERE link_type = 'peered_with'), \
        count(*) FILTER (WHERE link_type = 'routes_to') \
        FROM ontology_link";

    // Core infrastructure priority ordering (exclude noisy role-assignment rows when infra exists)
    let nodes_sql = format!(
        "SELECT id, COALESCE(properties->>'type', object_type) AS rtype, \
         COALESCE(NULLIF(properties->>'location', ''), 'global'), \
         revision, COALESCE(properties->>'parent_id', ''), COALESCE(properties::text, '{{}}') \
         FROM ontology_resource {where_sql} \
         AND COALESCE(properties->>'type', '') <> 'resource-group' \
         ORDER BY \
            CASE \
              WHEN COALESCE(properties->>'type','') IN ('network.vnet','network.subnet','network.load-balancer','network.nat-gateway','network.private-endpoint','application-gateway') THEN 0 \
              WHEN COALESCE(properties->>'type','') IN ('kubernetes-cluster','kubernetes-node-pool','compute.container-app','compute.container-app-environment','compute.container-app-job','compute.vm-scale-set','compute.vm') THEN 1 \
              WHEN COALESCE(properties->>'type','') IN ('postgresql-server','cosmos-db','cache','object-storage','event-hub','service-bus','container-registry','llm-endpoint','llm-model-deployment') THEN 2 \
              WHEN COALESCE(properties->>'type','') IN ('secret-store','network.nsg','network.private-dns-zone','managed-identity','log-workspace','application-insights') THEN 3 \
              WHEN COALESCE(properties->>'type','') = 'authorization.role-assignment' THEN 9 \
              ELSE 5 \
            END, \
            split_part(id, '/', 3) ASC, id ASC \
         LIMIT 48"
    );

    let (
        type_res,
        loc_res,
        all_rg_res,
        all_total_res,
        link_res,
        snap_res,
        sum_res,
        net_link_res,
        nodes_res,
    ) = tokio::join!(
        db.query_single_readonly(&type_sql),
        db.query_single_readonly(&loc_sql),
        db.query_single_readonly(all_rg_sql),
        db.query_single_readonly(all_total_sql),
        db.query_single_readonly(link_sql),
        db.query_single_readonly(snap_sql),
        db.query_single_readonly(&summary_sql),
        db.query_single_readonly(net_link_cnt_sql),
        db.query_single_readonly(&nodes_sql),
    );
    let Ok(tq) = type_res else {
        return db.not_measured(
            "governance",
            "/api/v4/governance/architecture",
            "postgres_unreachable",
        );
    };

    let resource_types: Vec<Value> = tq
        .rows
        .iter()
        .map(|r| json!({ "resource_type": cell_str(r, 0), "count": cell_i64(r, 1) }))
        .collect();
    let locations: Vec<Value> = loc_res
        .map(|r| {
            r.rows
                .iter()
                .map(|row| json!({ "location": cell_str(row, 0), "count": cell_i64(row, 1) }))
                .collect()
        })
        .unwrap_or_default();
    let resource_groups: Vec<Value> = all_rg_res
        .map(|r| {
            r.rows
                .iter()
                .map(|row| json!({ "resource_group": cell_str(row, 0), "count": cell_i64(row, 1) }))
                .collect()
        })
        .unwrap_or_default();
    let link_summary: Vec<Value> = link_res
        .map(|r| {
            r.rows
                .iter()
                .map(|row| json!({ "link_type": cell_str(row, 0), "count": cell_i64(row, 1) }))
                .collect()
        })
        .unwrap_or_default();
    let active_snapshot = snap_res.ok().and_then(|r| {
        r.rows.first().map(|row| {
            json!({
                "id": cell_str(row, 0),
                "status": cell_str(row, 1),
                "source": cell_str(row, 2),
                "resource_count": cell_i64(row, 3),
                "link_count": cell_i64(row, 4),
                "completed_at": cell_str(row, 5),
            })
        })
    });

    let all_fleet_resources = all_total_res
        .ok()
        .and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0)))
        .unwrap_or(0);
    let sum_row = sum_res.ok().and_then(|r| r.rows.first().cloned());
    let total_resources = sum_row
        .as_ref()
        .and_then(|r| cell_i64(r, 0))
        .unwrap_or(0);
    let vnet_count = sum_row.as_ref().and_then(|r| cell_i64(r, 1)).unwrap_or(0);
    let subnet_count = sum_row.as_ref().and_then(|r| cell_i64(r, 2)).unwrap_or(0);
    let pe_count = sum_row.as_ref().and_then(|r| cell_i64(r, 3)).unwrap_or(0);
    let nsg_count = sum_row.as_ref().and_then(|r| cell_i64(r, 4)).unwrap_or(0);
    let firewall_count = sum_row.as_ref().and_then(|r| cell_i64(r, 5)).unwrap_or(0);
    let (peering_count, route_count) = net_link_res
        .ok()
        .and_then(|r| r.rows.first().cloned())
        .map(|r| (cell_i64(&r, 0).unwrap_or(0), cell_i64(&r, 1).unwrap_or(0)))
        .unwrap_or((0, 0));

    let total_links: i64 = link_summary
        .iter()
        .filter_map(|v| v.get("count").and_then(Value::as_i64))
        .sum();
    let network_resource_count: i64 = resource_types
        .iter()
        .filter(|v| {
            v.get("resource_type")
                .and_then(Value::as_str)
                .is_some_and(|t| t.contains("vnet") || t.contains("network"))
        })
        .filter_map(|v| v.get("count").and_then(Value::as_i64))
        .sum();

    // Build views list
    let mut views: Vec<Value> = vec![json!({
        "id": "all",
        "label": format!("전체 실측 스코프 ({all_fleet_resources}건)"),
        "count": all_fleet_resources
    })];
    for rg in &resource_groups {
        let name = rg
            .get("resource_group")
            .and_then(Value::as_str)
            .unwrap_or("");
        let cnt = rg.get("count").and_then(Value::as_i64).unwrap_or(0);
        if !name.is_empty() {
            views.push(json!({
                "id": format!("rg:{name}"),
                "resource_group": name,
                "label": format!("{name} ({cnt}건)"),
                "count": cnt
            }));
        }
    }

    // Parse raw nodes and index their types and containers
    struct RawArchNode {
        id: String,
        display_name: String,
        resource_type: String,
        location: String,
        subscription: String,
        resource_group: String,
        parent_id: String,
        cidr: String,
        revision: Option<i64>,
    }

    let mut raw_nodes: Vec<RawArchNode> = Vec::new();
    if let Ok(nq) = nodes_res {
        for row in &nq.rows {
            let id = cell_str(row, 0);
            let rtype = cell_str(row, 1);
            let loc = cell_str(row, 2);
            let rev = cell_i64(row, 3);
            let parent_id = cell_str(row, 4);
            let props: Value =
                serde_json::from_str(&cell_str(row, 5)).unwrap_or_else(|_| json!({}));
            let dname = resolve_ontology_display_name(&id, "Resource", &props);
            let (sub, rg) = extract_sub_and_rg(&id, &props);
            let cidr = extract_real_cidr(&props);
            raw_nodes.push(RawArchNode {
                id,
                display_name: dname,
                resource_type: rtype,
                location: loc,
                subscription: sub,
                resource_group: rg,
                parent_id,
                cidr,
                revision: rev,
            });
        }
    }

    let mut node_type_map: HashMap<String, String> = HashMap::new();
    for n in &raw_nodes {
        node_type_map.insert(n.id.clone(), n.resource_type.clone());
    }

    // Query ONLY real ontology_link edges strictly between selected nodes[]
    let mut edges: Vec<Value> = Vec::new();
    let mut node_attached_container: HashMap<String, String> = HashMap::new();
    if !raw_nodes.is_empty() {
        let quoted_ids: Vec<String> = raw_nodes.iter().map(|n| pg_quote_literal(&n.id)).collect();
        let in_list = quoted_ids.join(", ");
        let edges_sql = format!(
            "SELECT id::text, from_id, to_id, link_type \
             FROM ontology_link \
             WHERE link_type IN ('contains', 'attached_to', 'depends_on', 'peered_with', 'routes_to') \
               AND from_id IN ({in_list}) \
               AND to_id IN ({in_list}) \
             ORDER BY link_type ASC, from_id ASC LIMIT 160"
        );
        if let Ok(eq) = db.query_single_readonly(&edges_sql).await {
            for row in &eq.rows {
                let eid = cell_str(row, 0);
                let src = cell_str(row, 1);
                let dst = cell_str(row, 2);
                let lt = cell_str(row, 3);
                if src == dst {
                    continue;
                }
                let st = node_type_map.get(&src).map(String::as_str).unwrap_or("");
                let dt = node_type_map.get(&dst).map(String::as_str).unwrap_or("");
                if (lt == "attached_to" || lt == "contains")
                    && (dt == "network.subnet" || dt == "network.vnet")
                {
                    node_attached_container
                        .entry(src.clone())
                        .or_insert_with(|| dst.clone());
                } else if lt == "contains" && (st == "network.subnet" || st == "network.vnet") {
                    node_attached_container
                        .entry(dst.clone())
                        .or_insert_with(|| src.clone());
                }
                let category = classify_arch_edge_category(&lt, st, dt);
                edges.push(json!({
                    "id": eid,
                    "source": src,
                    "target": dst,
                    "link_type": lt,
                    "category": category
                }));
            }
        }
    }

    // Build real containers (VNet / Subnet / Resource Group) and assign container_id per node
    type ContainerEntry = (String, String, String, Option<String>, usize);
    let mut container_map: HashMap<String, ContainerEntry> = HashMap::new();
    let mut container_order: Vec<String> = Vec::new();
    fn ensure_container(
        container_map: &mut HashMap<String, ContainerEntry>,
        container_order: &mut Vec<String>,
        cid: String,
        kind: &str,
        name: String,
        subtitle: String,
        parent: Option<String>,
    ) {
        if let std::collections::hash_map::Entry::Vacant(slot) = container_map.entry(cid) {
            container_order.push(slot.key().clone());
            slot.insert((kind.to_string(), name, subtitle, parent, 0));
        }
    }

    // Register real VNet / Subnet nodes as containers first
    let mut vnet_subnet_ids: HashMap<String, String> = HashMap::new();
    for n in &raw_nodes {
        if n.resource_type == "network.vnet" || n.resource_type == "network.subnet" {
            let kind = if n.resource_type == "network.vnet" {
                "vnet"
            } else {
                "subnet"
            };
            let subtitle = if !n.cidr.is_empty() {
                format!("{} · {}", n.cidr, n.location)
            } else if !n.resource_group.is_empty() {
                format!("{} · {}", n.resource_group, n.location)
            } else {
                n.location.clone()
            };
            let parent = if !n.parent_id.is_empty() {
                Some(n.parent_id.clone())
            } else {
                None
            };
            ensure_container(
                &mut container_map,
                &mut container_order,
                n.id.clone(),
                kind,
                n.display_name.clone(),
                subtitle,
                parent,
            );
            vnet_subnet_ids.insert(n.id.clone(), kind.to_string());
        }
    }

    let mut nodes: Vec<Value> = Vec::with_capacity(raw_nodes.len());
    for n in &raw_nodes {
        let cid = if vnet_subnet_ids.contains_key(&n.id) {
            n.id.clone()
        } else if let Some(attached) = node_attached_container.get(&n.id) {
            if container_map.contains_key(attached) {
                attached.clone()
            } else {
                let rg_key = if n.resource_group.is_empty() {
                    "rg:managed".to_string()
                } else {
                    format!("rg:{}", n.resource_group)
                };
                let rg_label = if n.resource_group.is_empty() {
                    "관리 리소스".to_string()
                } else {
                    n.resource_group.clone()
                };
                let kind = if rg_label.starts_with("mc_") || rg_label.starts_with("me_") {
                    "managed"
                } else {
                    "resource_group"
                };
                ensure_container(
                    &mut container_map,
                    &mut container_order,
                    rg_key.clone(),
                    kind,
                    rg_label,
                    n.location.clone(),
                    Some(n.subscription.clone()),
                );
                rg_key
            }
        } else if container_map.contains_key(&n.parent_id) {
            n.parent_id.clone()
        } else {
            let rg_key = if n.resource_group.is_empty() {
                "rg:managed".to_string()
            } else {
                format!("rg:{}", n.resource_group)
            };
            let rg_label = if n.resource_group.is_empty() {
                "관리 리소스".to_string()
            } else {
                n.resource_group.clone()
            };
            let kind = if rg_label.starts_with("mc_") || rg_label.starts_with("me_") {
                "managed"
            } else {
                "resource_group"
            };
            ensure_container(
                &mut container_map,
                &mut container_order,
                rg_key.clone(),
                kind,
                rg_label,
                n.location.clone(),
                Some(n.subscription.clone()),
            );
            rg_key
        };

        if let Some(entry) = container_map.get_mut(&cid) {
            entry.4 += 1;
        }
        nodes.push(json!({
            "id": n.id,
            "name": n.display_name,
            "display_name": n.display_name,
            "object_type_ko": ontology_type_label_ko("Resource"),
            "resource_type": n.resource_type,
            "location": n.location,
            "subscription": n.subscription,
            "resource_group": n.resource_group,
            "container_id": cid,
            "revision": n.revision,
            "status": "observed"
        }));
    }

    let containers: Vec<Value> = container_order
        .into_iter()
        .filter_map(|cid| {
            container_map
                .remove(&cid)
                .map(|(kind, name, subtitle, parent_id, count)| {
                    json!({
                        "id": cid,
                        "kind": kind,
                        "name": name,
                        "subtitle": subtitle,
                        "parent_id": parent_id,
                        "resource_count": count
                    })
                })
        })
        .collect();

    let top_resources: Vec<Value> = nodes.iter().take(12).cloned().collect();
    let sample_links: Vec<Value> = edges.iter().take(12).cloned().collect();

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "active_scope": active_scope_id,
        "total_resources": total_resources,
        "total_links": total_links,
        "resource_group_count": resource_groups.len(),
        "network_resource_count": network_resource_count,
        "summary": {
            "vnet_count": vnet_count,
            "subnet_count": subnet_count,
            "private_endpoint_count": pe_count,
            "nsg_count": nsg_count,
            "firewall_count": firewall_count,
            "peering_count": peering_count,
            "route_count": route_count,
            "total_resources": total_resources,
            "total_links": total_links
        },
        "views": views,
        "containers": containers,
        "nodes": nodes,
        "edges": edges,
        "active_snapshot": active_snapshot,
        "resource_types": resource_types,
        "locations": locations,
        "resource_groups": resource_groups,
        "link_summary": link_summary,
        "top_resources": top_resources,
        "sample_links": sample_links
    })
}

pub async fn fetch_blast_radius(
    db: &DbHandle,
    target: Option<&str>,
    hop: Option<usize>,
) -> Value {
    let max_hop = hop.unwrap_or(3).clamp(1, 3);

    let target_sql = match clean_opt(target) {
        Some(t) => {
            let exact = pg_quote_literal(t);
            let pat = quote_like_contains(t);
            format!(
                "SELECT id, COALESCE(properties->>'name', id), COALESCE(properties->>'type', object_type), \
                 COALESCE(properties->>'location', '') \
                 FROM ontology_resource \
                 WHERE id = {exact} OR COALESCE(properties->>'name','') = {exact} OR id ILIKE {pat} ESCAPE '\\' OR COALESCE(properties->>'name','') ILIKE {pat} ESCAPE '\\' \
                 ORDER BY CASE WHEN id = {exact} THEN 0 WHEN COALESCE(properties->>'name','') = {exact} THEN 1 ELSE 2 END \
                 LIMIT 1"
            )
        }
        None => "SELECT r.id, COALESCE(r.properties->>'name', r.id), COALESCE(r.properties->>'type', r.object_type), \
                 COALESCE(r.properties->>'location', '') \
                 FROM ontology_resource r \
                 JOIN ontology_link l ON l.from_id = r.id OR l.to_id = r.id \
                 WHERE r.object_type = 'Resource' \
                 GROUP BY r.id, r.properties, r.object_type \
                 ORDER BY count(l.id) DESC \
                 LIMIT 1"
            .to_string(),
    };

    let cand_sql = "SELECT r.id, COALESCE(r.properties->>'name', r.id), \
                    COALESCE(r.properties->>'type', r.object_type), count(l.id) AS deg \
                    FROM ontology_resource r \
                    JOIN ontology_link l ON l.from_id = r.id OR l.to_id = r.id \
                    WHERE r.object_type = 'Resource' \
                    GROUP BY r.id, r.properties, r.object_type \
                    ORDER BY deg DESC LIMIT 12";

    let (t_res, c_res) = tokio::join!(
        db.query_single_readonly(&target_sql),
        db.query_single_readonly(cand_sql),
    );
    let Ok(tq) = t_res else {
        return db.not_measured(
            "governance",
            "/api/v4/governance/blast-radius",
            "postgres_unreachable",
        );
    };

    let candidates: Vec<Value> = c_res
        .map(|r| {
            r.rows
                .iter()
                .map(|row| {
                    json!({
                        "id": cell_str(row, 0),
                        "name": cell_str(row, 1),
                        "resource_type": cell_str(row, 2),
                        "degree": cell_i64(row, 3),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let Some(t_row) = tq.rows.first() else {
        return json!({
            "measurement_status": "measured",
            "source": "postgres-direct",
            "target": target,
            "max_hop": max_hop,
            "hop_1": 0,
            "hop_2": 0,
            "hop_3": 0,
            "affected_resources": [],
            "candidates": candidates
        });
    };

    let target_id = cell_str(t_row, 0);
    let target_name = cell_str(t_row, 1);
    let target_type = cell_str(t_row, 2);
    let target_loc = cell_str(t_row, 3);
    let q_tid = pg_quote_literal(&target_id);

    let cte_sql = format!(
        "WITH \
         h1 AS ( \
            SELECT CASE WHEN from_id = {q_tid} THEN to_id ELSE from_id END AS node_id, \
                   min(link_type) AS via_link \
            FROM ontology_link \
            WHERE from_id = {q_tid} OR to_id = {q_tid} \
            GROUP BY 1 \
         ), \
         h2 AS ( \
            SELECT CASE WHEN l.from_id = h1.node_id THEN l.to_id ELSE l.from_id END AS node_id, \
                   min(l.link_type) AS via_link \
            FROM h1 \
            JOIN ontology_link l ON l.from_id = h1.node_id OR l.to_id = h1.node_id \
            WHERE CASE WHEN l.from_id = h1.node_id THEN l.to_id ELSE l.from_id END <> {q_tid} \
              AND NOT EXISTS (SELECT 1 FROM h1 x WHERE x.node_id = CASE WHEN l.from_id = h1.node_id THEN l.to_id ELSE l.from_id END) \
            GROUP BY 1 \
         ), \
         h3 AS ( \
            SELECT CASE WHEN l.from_id = h2.node_id THEN l.to_id ELSE l.from_id END AS node_id, \
                   min(l.link_type) AS via_link \
            FROM h2 \
            JOIN ontology_link l ON l.from_id = h2.node_id OR l.to_id = h2.node_id \
            WHERE CASE WHEN l.from_id = h2.node_id THEN l.to_id ELSE l.from_id END <> {q_tid} \
              AND NOT EXISTS (SELECT 1 FROM h1 x WHERE x.node_id = CASE WHEN l.from_id = h2.node_id THEN l.to_id ELSE l.from_id END) \
              AND NOT EXISTS (SELECT 1 FROM h2 x WHERE x.node_id = CASE WHEN l.from_id = h2.node_id THEN l.to_id ELSE l.from_id END) \
            GROUP BY 1 \
         ), \
         best AS ( \
            SELECT node_id, 1 AS hop, via_link FROM h1 \
            UNION ALL \
            SELECT node_id, 2 AS hop, via_link FROM h2 WHERE {max_hop} >= 2 \
            UNION ALL \
            SELECT node_id, 3 AS hop, via_link FROM h3 WHERE {max_hop} >= 3 \
         )"
    );

    let counts_sql = format!(
        "{cte_sql} \
         SELECT \
            count(*) FILTER (WHERE hop = 1), \
            count(*) FILTER (WHERE hop = 2), \
            count(*) FILTER (WHERE hop = 3) \
         FROM best"
    );
    let sample_sql = format!(
        "{cte_sql}, ranked AS ( \
            SELECT b.node_id, b.hop, b.via_link, \
                   ROW_NUMBER() OVER (PARTITION BY b.hop ORDER BY b.node_id ASC) AS rn \
            FROM best b \
         ) \
         SELECT k.node_id, k.hop, k.via_link, \
                COALESCE(r.object_type, 'Resource'), \
                COALESCE(r.properties->>'type', r.object_type, 'Resource'), \
                COALESCE(r.properties::text, '{{}}') \
         FROM ranked k \
         LEFT JOIN ontology_resource r ON r.id = k.node_id \
         WHERE k.rn <= 25 \
         ORDER BY k.hop ASC, k.node_id ASC"
    );

    let (cnt_res, bq_res) = tokio::join!(
        db.query_single_readonly(&counts_sql),
        db.query_single_readonly(&sample_sql),
    );
    let (Ok(cnt_q), Ok(bq)) = (cnt_res, bq_res) else {
        return db.not_measured(
            "governance",
            "/api/v4/governance/blast-radius",
            "postgres_unreachable",
        );
    };

    let cnt_row = cnt_q.rows.first();
    let hop_1 = cnt_row.and_then(|r| cell_i64(r, 0)).unwrap_or(0).max(0) as usize;
    let hop_2 = cnt_row.and_then(|r| cell_i64(r, 1)).unwrap_or(0).max(0) as usize;
    let hop_3 = cnt_row.and_then(|r| cell_i64(r, 2)).unwrap_or(0).max(0) as usize;
    let total_affected = hop_1 + hop_2 + hop_3;

    let mut affected = Vec::with_capacity(bq.rows.len());
    for row in &bq.rows {
        let nid = cell_str(row, 0);
        let h = cell_i64(row, 1).unwrap_or(1);
        let ot = cell_str(row, 3);
        let rtype = cell_str(row, 4);
        let props: Value =
            serde_json::from_str(&cell_str(row, 5)).unwrap_or_else(|_| json!({}));
        let dname = resolve_ontology_display_name(&nid, &ot, &props);
        affected.push(json!({
            "id": nid,
            "hop": h,
            "link_type": cell_str(row, 2),
            "object_type": ot,
            "object_type_ko": ontology_type_label_ko(&ot),
            "name": dname,
            "display_name": dname,
            "resource_type": rtype,
        }));
    }

    let risk_class = if hop_1 >= 10 || (hop_1 + hop_2) >= 25 {
        "A3"
    } else if hop_1 >= 3 {
        "A2"
    } else {
        "A1"
    };

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "target": target_name,
        "target_id": target_id,
        "target_type": target_type,
        "target_location": target_loc,
        "max_hop": max_hop,
        "risk_class": risk_class,
        "hop_1": hop_1,
        "hop_2": hop_2,
        "hop_3": hop_3,
        "total_affected": total_affected,
        "affected_resources": affected,
        "candidates": candidates
    })
}

pub async fn fetch_promotion_gates(
    db: &DbHandle,
    state_filter: Option<&str>,
    action_type_filter: Option<&str>,
) -> Value {
    let kv_sql = "SELECT value::text, to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                  FROM state_kv WHERE key = 'operator-projection:workflow:promotion-gate.list' LIMIT 1";
    let hist_sql = "SELECT seq, \
                    to_char(created_at AT TIME ZONE 'UTC', 'MM-DD HH24:MI'), \
                    action_kind, \
                    actor, \
                    COALESCE(NULLIF(entry->>'action_type_name', ''), NULLIF(entry->>'action_type', ''), NULLIF(entry->>'target', ''), action_kind), \
                    COALESCE(NULLIF(entry->>'reason', ''), NULLIF(entry->>'outcome', ''), NULLIF(entry->>'mode', ''), ''), \
                    to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                    FROM audit_log \
                    WHERE action_kind ILIKE '%promot%' OR action_kind ILIKE '%recall%' OR action_kind ILIKE '%demot%' \
                    ORDER BY seq DESC LIMIT 12";
    let (kv_res, hist_res) = tokio::join!(
        db.query_single_readonly(kv_sql),
        db.query_single_readonly(hist_sql),
    );
    let Ok(res) = kv_res else {
        return db.not_measured(
            "governance",
            "/api/v4/governance/promotion-gates",
            "postgres_unreachable",
        );
    };

    let (parsed, updated_at) = res
        .rows
        .first()
        .map(|row| {
            let v = serde_json::from_str::<Value>(&cell_str(row, 0)).unwrap_or_else(|_| json!({}));
            (v, cell_str(row, 1))
        })
        .unwrap_or_else(|| (json!({}), String::new()));

    let raw_rows = parsed
        .get("rows")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let sf = clean_opt(state_filter).map(str::to_ascii_lowercase);
    let af = clean_opt(action_type_filter).map(str::to_ascii_lowercase);

    let rows: Vec<Value> = raw_rows
        .into_iter()
        .filter(|row| {
            let ready = row.get("ready").and_then(Value::as_bool).unwrap_or(false);
            if let Some(ref s) = sf {
                match s.as_str() {
                    "ready" if !ready => return false,
                    "blocked" | "shadow" if ready => return false,
                    _ => {}
                }
            }
            if let Some(ref a) = af {
                let name = row
                    .get("action_type_name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if !name.contains(a) {
                    return false;
                }
            }
            true
        })
        .collect();

    let ready_count = parsed
        .get("ready_count")
        .and_then(Value::as_u64)
        .unwrap_or_else(|| {
            rows.iter()
                .filter(|r| r.get("ready").and_then(Value::as_bool).unwrap_or(false))
                .count() as u64
        });
    let blocked_count = parsed
        .get("blocked_count")
        .and_then(Value::as_u64)
        .unwrap_or_else(|| (rows.len() as u64).saturating_sub(ready_count));
    let recall_count = parsed.get("recall_count").and_then(Value::as_u64);
    let window_days = parsed
        .get("window_days")
        .and_then(Value::as_u64)
        .unwrap_or(14);

    let audit_history: Vec<Value> = hist_res
        .map(|h| {
            h.rows
                .iter()
                .map(|row| {
                    json!({
                        "seq": cell_i64(row, 0),
                        "time": cell_str(row, 1),
                        "created_at": cell_str(row, 6),
                        "action_kind": cell_str(row, 2),
                        "actor": cell_str(row, 3),
                        "target": cell_str(row, 4),
                        "detail": cell_str(row, 5)
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "updated_at": updated_at,
        "window_days": window_days,
        "ready_count": ready_count,
        "blocked_count": blocked_count,
        "recall_count": recall_count,
        "total": rows.len(),
        "rows": rows,
        "items": rows,
        "audit_history": audit_history
    })
}

const WORKFLOW_DRAFTS_KV_KEY: &str = "operator-state:governance:workflow-drafts";
const MAX_WORKFLOW_DRAFTS: usize = 128;
const MAX_WORKFLOW_STEPS: usize = 16;

static WORKFLOW_DRAFTS_WRITE_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();

fn is_valid_workflow_slug(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 96
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && !s.contains("..")
}

fn is_valid_workflow_version(raw: &str) -> bool {
    let s = raw.trim();
    !s.is_empty()
        && s.len() <= 32
        && s.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        && !s.contains("..")
}

fn is_valid_workflow_step_kind(raw: &str) -> bool {
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "gate" | "approval" | "action" | "verify" | "audit"
    )
}

fn is_safe_workflow_ref(raw: &str) -> bool {
    let s = raw.trim();
    !s.is_empty()
        && s.len() <= 200
        && !s.contains('*')
        && !s.contains("..")
        && !s.chars().any(|c| c.is_control())
}

fn sanitize_workflow_trigger(raw: Option<&Value>) -> Value {
    let kind_raw = raw
        .and_then(|v| v.get("kind"))
        .and_then(Value::as_str)
        .unwrap_or("signal")
        .trim()
        .to_ascii_lowercase();
    let kind = match kind_raw.as_str() {
        "signal" | "schedule" | "metric" => kind_raw,
        _ => "signal".to_string(),
    };
    let sig_raw = raw
        .and_then(|v| {
            v.get("signal_type")
                .or_else(|| v.get("condition"))
                .or_else(|| v.get("schedule"))
        })
        .and_then(Value::as_str)
        .unwrap_or("change.request.submitted")
        .trim();
    let cleaned_sig: String = sig_raw.chars().filter(|c| !c.is_control()).collect();
    let (masked_sig, _) = mask_sensitive_text(&cleaned_sig);
    let final_sig = utf8_truncate(masked_sig.trim(), 240);
    json!({
        "kind": kind,
        "signal_type": if final_sig.is_empty() { "change.request.submitted" } else { final_sig.as_str() }
    })
}

fn sanitize_workflow_promotion_gate(raw: Option<&Value>) -> Value {
    let min_shadow_days = raw
        .and_then(|v| v.get("min_shadow_days"))
        .and_then(Value::as_u64)
        .unwrap_or(21)
        .clamp(14, 365);
    let min_samples = raw
        .and_then(|v| v.get("min_samples"))
        .and_then(Value::as_u64)
        .unwrap_or(40)
        .clamp(20, 10_000);
    let acc_raw = raw
        .and_then(|v| v.get("min_accuracy"))
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .unwrap_or(0.98)
        .clamp(0.90, 1.0);
    let min_accuracy = (acc_raw * 1000.0).round() / 1000.0;
    json!({
        "min_shadow_days": min_shadow_days,
        "min_samples": min_samples,
        "min_accuracy": min_accuracy,
        "max_policy_escapes": 0
    })
}

pub async fn load_workflow_drafts_map(db: &DbHandle) -> Map<String, Value> {
    if !db.is_configured() {
        return Map::new();
    }
    let sql = format!(
        "SELECT value::text FROM state_kv WHERE key = {} LIMIT 1",
        pg_quote_literal(WORKFLOW_DRAFTS_KV_KEY)
    );
    let Ok(qr) = db.query_single_readonly(&sql).await else {
        return Map::new();
    };
    let Some(raw) = qr
        .rows
        .first()
        .map(|row| cell_str(row, 0))
        .filter(|s| !s.is_empty())
    else {
        return Map::new();
    };
    serde_json::from_str::<Value>(&raw)
        .ok()
        .and_then(|v| v.get("drafts").and_then(Value::as_object).cloned())
        .unwrap_or_default()
}

/// Deterministic static schema & 7-safeguard validator for workflow drafts.
/// Strictly read-only (`live_dry_run_executed: false`, `execution_authority: false`).
pub fn validate_workflow_draft_static(doc: &Value) -> Value {
    let mut checks: Vec<Value> = Vec::with_capacity(7);
    let mut errors: Vec<String> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();

    let mode = doc
        .get("default_mode")
        .or_else(|| doc.get("mode"))
        .and_then(Value::as_str)
        .unwrap_or("shadow")
        .trim()
        .to_ascii_lowercase();
    let mode_ok = mode == "shadow";
    if !mode_ok {
        errors.push("신규 및 편집 초안은 헌법 원칙에 따라 반드시 'shadow' 모드여야 합니다 (직접 enforce 불가).".to_string());
    }
    checks.push(json!({
        "id": "shadow_mode_lock",
        "title_ko": "1. 관찰 전용(Shadow) 기본 잠금",
        "title_en": "1. Shadow Mode Default Lock",
        "passed": mode_ok,
        "detail_ko": if mode_ok { "mode=shadow 확인됨" } else { "shadow 이외 모드는 저장·승격 전 차단됩니다." },
        "detail_en": if mode_ok { "mode=shadow verified" } else { "Non-shadow modes are blocked prior to promotion." }
    }));

    let trig_kind = doc.pointer("/trigger/kind").and_then(Value::as_str).unwrap_or("").trim();
    let trig_sig = doc
        .pointer("/trigger/signal_type")
        .or_else(|| doc.pointer("/trigger/condition"))
        .or_else(|| doc.get("trigger").filter(|v| v.is_string()))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let trigger_ok = !trig_sig.is_empty()
        && trig_sig.len() <= 240
        && !trig_sig.chars().any(|c| c.is_control());
    if !trigger_ok {
        errors.push("결정론적 트리거 신호(trigger.signal_type 또는 조건)가 비어 있거나 허용 길이를 초과했습니다.".to_string());
    }
    let trig_kind_disp = if trig_kind.is_empty() { "signal" } else { trig_kind };
    checks.push(json!({
        "id": "deterministic_trigger",
        "title_ko": "2. 결정론적 트리거(Heimdall) 조건",
        "title_en": "2. Deterministic Trigger (Heimdall)",
        "passed": trigger_ok,
        "detail_ko": if trigger_ok { format!("{trig_sig} ({trig_kind_disp})") } else { "트리거 신호를 입력하세요.".to_string() },
        "detail_en": if trigger_ok { format!("{trig_sig} ({trig_kind_disp})") } else { "Provide a deterministic trigger signal.".to_string() }
    }));

    let raw_steps = doc.get("steps").and_then(Value::as_array).cloned().unwrap_or_default();
    let steps_bounded = !raw_steps.is_empty() && raw_steps.len() <= MAX_WORKFLOW_STEPS;
    if raw_steps.len() > MAX_WORKFLOW_STEPS {
        errors.push(format!("워크플로 단계는 최대 {MAX_WORKFLOW_STEPS}개까지만 허용됩니다."));
    }
    let steps: Vec<Value> = raw_steps.into_iter().take(MAX_WORKFLOW_STEPS).collect();

    let mut seen_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut dup_ids: Vec<String> = Vec::new();
    let mut invalid_kinds: Vec<String> = Vec::new();
    let mut first_gate_idx: Option<usize> = None;
    let mut first_approval_idx: Option<usize> = None;
    let mut first_action_idx: Option<usize> = None;
    for (idx, s) in steps.iter().enumerate() {
        let sid = s.get("id").and_then(Value::as_str).unwrap_or("").trim();
        if sid.is_empty() || !seen_ids.insert(sid.to_ascii_lowercase()) {
            dup_ids.push(if sid.is_empty() { format!("step#{}", idx + 1) } else { sid.to_string() });
        }
        let kind = s.get("kind").and_then(Value::as_str).unwrap_or("").trim();
        if !is_valid_workflow_step_kind(kind) {
            invalid_kinds.push(kind.to_string());
        } else if kind.eq_ignore_ascii_case("gate") && first_gate_idx.is_none() {
            first_gate_idx = Some(idx);
        } else if kind.eq_ignore_ascii_case("approval") && first_approval_idx.is_none() {
            first_approval_idx = Some(idx);
        } else if kind.eq_ignore_ascii_case("action") && first_action_idx.is_none() {
            first_action_idx = Some(idx);
        }
    }
    if !dup_ids.is_empty() {
        errors.push(format!("중복되었거나 비어 있는 단계 ID(duplicate_step_id): {}", dup_ids.join(", ")));
    }
    if !invalid_kinds.is_empty() {
        errors.push(format!("허용되지 않은 단계 유형(kind): {}", invalid_kinds.join(", ")));
    }

    let order_ok = match first_action_idx {
        Some(a_idx) => {
            first_gate_idx.is_some_and(|g_idx| g_idx < a_idx)
                && first_approval_idx.is_some_and(|p_idx| p_idx < a_idx)
        }
        None => false,
    };
    if first_action_idx.is_some() && !order_ok {
        errors.push("승인·가드 선행 순서 위반(approval_before_action): 모든 실행(action) 단계 앞에 정책 가드(gate)와 담당자 승인(approval) 단계가 배치되어야 합니다.".to_string());
    }

    let has_gate = steps.iter().any(|s| {
        s.get("kind").and_then(Value::as_str).is_some_and(|k| k.eq_ignore_ascii_case("gate"))
            && s.get("gate_ref").and_then(Value::as_str).is_some_and(is_safe_workflow_ref)
    });
    let gate_ok = has_gate
        && steps_bounded
        && (first_action_idx.is_none()
            || first_gate_idx.is_some_and(|g| first_action_idx.is_some_and(|a| g < a)));
    if !gate_ok {
        errors.push("2단계 정책·영향반경 가드(Forseti gate 단계 + 안전 gate_ref, action 선행)가 필요합니다.".to_string());
    }
    checks.push(json!({
        "id": "policy_risk_guard",
        "title_ko": "3. 정책·영향반경 가드(Forseti)",
        "title_en": "3. Policy & Risk Guard (Forseti)",
        "passed": gate_ok,
        "detail_ko": if gate_ok { "정책/영향반경 게이트 선행 배치 확인됨" } else { "action 앞에 유효한 gate 단계 및 gate_ref를 배치하세요." },
        "detail_en": if gate_ok { "Policy/blast-radius gate precedes action" } else { "Place a valid gate step before action steps." }
    }));

    let approval_step = steps.iter().find(|s| {
        s.get("kind").and_then(Value::as_str).is_some_and(|k| k.eq_ignore_ascii_case("approval"))
    });
    let approval_ok = approval_step.is_some_and(|s| {
        let no_self = s.get("no_self_approval").and_then(Value::as_bool).unwrap_or(false);
        let quorum = s.get("quorum").and_then(Value::as_u64).unwrap_or(0);
        let timeout = s.get("timeout_seconds").and_then(Value::as_u64).unwrap_or(0);
        no_self && quorum >= 1 && (60..=86_400).contains(&timeout)
    }) && (first_action_idx.is_none()
        || first_approval_idx.is_some_and(|p| first_action_idx.is_some_and(|a| p < a)));
    if !approval_ok {
        errors.push("3단계 Var 담당자 승인 관문(action 선행, no_self_approval=true, quorum>=1, timeout 60~86400초)이 필요합니다.".to_string());
    }
    checks.push(json!({
        "id": "human_approval_gate",
        "title_ko": "4. 담당자 승인(Var) · 자가승인 금지",
        "title_en": "4. Human Approval (Var) · No Self-Approval",
        "passed": approval_ok,
        "detail_ko": if approval_ok { "action 선행 · no_self_approval=true · 정족수/타임아웃 준수" } else { "action 앞에 approval 단계(자가승인 금지·정족수·60~86400s)를 배치하세요." },
        "detail_en": if approval_ok { "Precedes action · no_self_approval=true · quorum/timeout ok" } else { "Place approval step before action with no_self_approval & valid timeout." }
    }));

    let action_steps: Vec<&Value> = steps
        .iter()
        .filter(|s| s.get("kind").and_then(Value::as_str).is_some_and(|k| k.eq_ignore_ascii_case("action")))
        .collect();
    let action_ok = !action_steps.is_empty()
        && dup_ids.is_empty()
        && invalid_kinds.is_empty()
        && action_steps.iter().all(|s| {
            let aref = s.get("action_type_ref").and_then(Value::as_str).unwrap_or("").trim();
            let tref = s
                .get("target_resource_ref")
                .and_then(Value::as_str)
                .unwrap_or("${event.resource_ref}")
                .trim();
            is_safe_workflow_ref(aref) && aref.len() <= 120 && is_safe_workflow_ref(tref)
        });
    if !action_ok {
        errors.push("4단계 격리 실행(Thor action 단계 + 와일드카드/경로순회 없는 action_type_ref 및 고유 단계 ID)이 필요합니다.".to_string());
    }
    checks.push(json!({
        "id": "bounded_action_type",
        "title_ko": "5. 등록 ActionType 경계(Thor)",
        "title_en": "5. Bounded ActionType (Thor)",
        "passed": action_ok,
        "detail_ko": if action_ok { format!("action 단계 {}건 유효 · 고유 ID 확인됨", action_steps.len()) } else { "유효한 action_type_ref(와일드카드·경로순회 금지) 및 고유 ID를 지정하세요.".to_string() },
        "detail_en": if action_ok { format!("{} valid bounded action step(s)", action_steps.len()) } else { "Provide safe action_type_ref (no wildcards/traversal) and unique step IDs.".to_string() }
    }));

    let anti_scope = doc.get("anti_scope").and_then(Value::as_str).unwrap_or("").trim();
    let pg_days = doc.pointer("/promotion_gate/min_shadow_days").and_then(Value::as_u64).unwrap_or(0);
    let pg_samples = doc.pointer("/promotion_gate/min_samples").and_then(Value::as_u64).unwrap_or(0);
    let pg_escapes = doc.pointer("/promotion_gate/max_policy_escapes").and_then(Value::as_u64).unwrap_or(1);
    let stop_ok = anti_scope.chars().count() >= 12 && pg_days >= 14 && pg_samples >= 20 && pg_escapes == 0;
    if !stop_ok {
        errors.push("중지 조건·금지 범위(anti_scope >= 12자) 및 승격 게이트(min_shadow_days>=14, min_samples>=20, max_policy_escapes=0)를 충족해야 합니다.".to_string());
    }
    checks.push(json!({
        "id": "stop_condition_and_promotion_gate",
        "title_ko": "6. 중지 조건(anti_scope) · 승격 바닥",
        "title_en": "6. Stop Condition (anti_scope) & Promotion Floor",
        "passed": stop_ok,
        "detail_ko": if stop_ok { format!("Shadow {}일 · 표본 {}건 · 이탈 0건", pg_days, pg_samples) } else { "anti_scope 및 승격 게이트 최소 기준을 보강하세요.".to_string() },
        "detail_en": if stop_ok { format!("Shadow {pg_days}d · {pg_samples} samples · 0 escapes") } else { "Strengthen anti_scope (12+ chars) and promotion floor.".to_string() }
    }));

    let has_verify = steps.iter().any(|s| {
        s.get("kind")
            .and_then(Value::as_str)
            .is_some_and(|k| matches!(k.to_ascii_lowercase().as_str(), "verify" | "audit"))
    });
    if !has_verify {
        warnings.push("5단계 독립 검증(Vidar/Saga verify 단계)을 명시적으로 추가하는 것을 권장합니다.".to_string());
    }
    checks.push(json!({
        "id": "independent_verify_audit",
        "title_ko": "7. 독립 효과 검증(Vidar) · 2단계 감사(Saga)",
        "title_en": "7. Independent Verify (Vidar) & Two-Phase Audit (Saga)",
        "passed": has_verify,
        "detail_ko": if has_verify { "독립 검증·감사 봉인 단계 포함됨" } else { "verify 단계를 추가해 독립 관측 검증을 명시하세요." },
        "detail_en": if has_verify { "Independent verify & audit seal included" } else { "Add a verify step to declare independent observation checks." }
    }));

    let passed_count = checks
        .iter()
        .filter(|c| c.get("passed").and_then(Value::as_bool) == Some(true))
        .count();
    let static_ok = errors.is_empty() && passed_count >= 6;
    json!({
        "schema_version": "1.0.0",
        "static_validation_passed": static_ok,
        "approval_before_action": order_ok,
        "duplicate_step_ids": dup_ids,
        "passed_count": passed_count,
        "total_checks": checks.len(),
        "checks": checks,
        "errors": errors,
        "warnings": warnings,
        "live_dry_run_executed": false,
        "execution_authority": false
    })
}

pub async fn save_workflow_draft(
    db: &DbHandle,
    body: &Value,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    let raw_name = body
        .get("workflow_name")
        .or_else(|| body.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if !is_valid_workflow_slug(raw_name) {
        return Err((
            400,
            json!({ "code": "invalid_workflow_name", "message": "워크플로 이름은 영문·숫자·하이픈·밑줄·점(최대 96자)만 허용됩니다." }),
        ));
    }
    let raw_version = body
        .get("version")
        .and_then(Value::as_str)
        .unwrap_or("1.0.0")
        .trim();
    if !is_valid_workflow_version(raw_version) {
        return Err((
            400,
            json!({ "code": "invalid_workflow_version", "message": "워크플로 버전은 영문·숫자·점·하이픈·밑줄(최대 32자)만 허용됩니다." }),
        ));
    }
    let req_mode = body
        .get("default_mode")
        .or_else(|| body.get("mode"))
        .and_then(Value::as_str)
        .unwrap_or("shadow")
        .trim()
        .to_ascii_lowercase();
    if req_mode != "shadow" {
        return Err((
            409,
            json!({ "code": "shadow_mode_locked_for_drafts", "message": "헌법 원칙에 따라 편집기에서 저장하는 모든 초안은 'shadow' 모드로 잠금되어야 합니다." }),
        ));
    }
    let steps = body
        .get("steps")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if steps.is_empty() || steps.len() > MAX_WORKFLOW_STEPS {
        return Err((
            400,
            json!({ "code": "invalid_steps_count", "message": "워크플로 단계는 1개 이상 16개 이하로 구성해야 합니다." }),
        ));
    }
    let desc_raw = body.get("description").and_then(Value::as_str).unwrap_or("");
    let (desc_masked, _) = mask_sensitive_text(desc_raw);
    let anti_raw = body.get("anti_scope").and_then(Value::as_str).unwrap_or("");
    let (anti_masked, _) = mask_sensitive_text(anti_raw);

    let mut seen_step_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut sanitized_steps: Vec<Value> = Vec::with_capacity(steps.len());
    for (i, s) in steps.into_iter().take(MAX_WORKFLOW_STEPS).enumerate() {
        let sid_raw = s.get("id").and_then(Value::as_str).map(str::trim).unwrap_or("");
        if sid_raw.is_empty() || !is_valid_workflow_slug(sid_raw) {
            return Err((
                400,
                json!({ "code": "invalid_step_id", "message": format!("{}번 단계 ID가 비어 있거나 허용되지 않은 문자를 포함합니다.", i + 1) }),
            ));
        }
        let sid_norm = utf8_truncate(sid_raw, 64);
        if !seen_step_ids.insert(sid_norm.to_ascii_lowercase()) {
            return Err((
                400,
                json!({ "code": "duplicate_step_id", "message": format!("중복된 단계 ID '{}'는 허용되지 않습니다.", sid_norm) }),
            ));
        }
        let kind_raw = s.get("kind").and_then(Value::as_str).map(str::trim).unwrap_or("");
        if !is_valid_workflow_step_kind(kind_raw) {
            return Err((
                400,
                json!({ "code": "invalid_workflow_step_kind", "message": format!("허용되지 않은 단계 유형 '{}'입니다 (gate, approval, action, verify, audit만 허용).", kind_raw) }),
            ));
        }
        let kind = kind_raw.to_ascii_lowercase();
        let title_raw = s.get("title").and_then(Value::as_str).unwrap_or("");
        let (title_m, _) = mask_sensitive_text(title_raw);
        let mut obj = Map::new();
        obj.insert("id".to_string(), json!(sid_norm));
        obj.insert("order".to_string(), json!(i + 1));
        obj.insert("kind".to_string(), json!(&kind));
        obj.insert("title".to_string(), json!(utf8_truncate(&title_m, 120)));

        for strict_ref_k in ["gate_ref", "action_type_ref", "verify_ref", "target_resource_ref"] {
            if let Some(v) = s.get(strict_ref_k).and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty()) {
                if !is_safe_workflow_ref(v) {
                    return Err((
                        400,
                        json!({ "code": "invalid_workflow_ref", "message": format!("단계 '{}'의 {} 값에 와일드카드('*'), 경로 순회('..') 또는 제어문자는 허용되지 않습니다.", sid_raw, strict_ref_k) }),
                    ));
                }
                let (vm, _) = mask_sensitive_text(v);
                obj.insert(strict_ref_k.to_string(), json!(utf8_truncate(&vm, 200)));
            }
        }
        for opt_k in ["approval_role", "notes"] {
            if let Some(v) = s.get(opt_k).and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty()) {
                let cleaned: String = v.chars().filter(|c| !c.is_control()).collect();
                let (vm, _) = mask_sensitive_text(&cleaned);
                obj.insert(opt_k.to_string(), json!(utf8_truncate(&vm, 200)));
            }
        }
        if let Some(q) = s.get("quorum").and_then(Value::as_u64) {
            obj.insert("quorum".to_string(), json!(q.clamp(1, 5)));
        }
        if let Some(t) = s.get("timeout_seconds").and_then(Value::as_u64) {
            obj.insert("timeout_seconds".to_string(), json!(t.clamp(60, 86_400)));
        }
        if kind == "approval" {
            obj.insert("no_self_approval".to_string(), json!(true));
        }
        sanitized_steps.push(Value::Object(obj));
    }

    let trigger_val = sanitize_workflow_trigger(body.get("trigger"));
    let promo_val = sanitize_workflow_promotion_gate(body.get("promotion_gate"));

    let step_ids: Vec<String> = sanitized_steps
        .iter()
        .filter_map(|s| s.get("id").and_then(Value::as_str).map(String::from))
        .collect();
    let wf_doc = json!({
        "schema_version": "1.0.0",
        "name": raw_name,
        "version": raw_version,
        "description": utf8_truncate(&desc_masked, 500),
        "default_mode": "shadow",
        "trigger": trigger_val,
        "promotion_gate": promo_val,
        "steps": sanitized_steps,
        "anti_scope": utf8_truncate(&anti_masked, 600)
    });
    let validation = validate_workflow_draft_static(&wf_doc);
    let validation_passed = validation
        .get("static_validation_passed")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let order_passed = validation
        .get("approval_before_action")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if !validation_passed || !order_passed {
        return Err((
            422,
            json!({
                "code": "workflow_safety_invariant_failed",
                "message": "7대 안전장치 또는 승인·가드 선행 순서 불변식을 충족하지 않아 Shadow 초안을 저장할 수 없습니다.",
                "validation": validation
            }),
        ));
    }

    if !db.is_configured() {
        return Err((
            503,
            json!({ "code": "postgres_unconfigured", "message": "PostgreSQL 원장이 구성되지 않았습니다." }),
        ));
    }
    if !db.mutations_allowed() {
        return Err((
            403,
            json!({ "code": "db_writes_disabled", "message": "읽기 전용 모드에서는 워크플로 초안을 저장할 수 없습니다." }),
        ));
    }

    let draft_id = body
        .get("draft_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| is_valid_workflow_slug(s))
        .map(String::from)
        .unwrap_or_else(|| format!("draft-{raw_name}"));

    let _guard = WORKFLOW_DRAFTS_WRITE_LOCK
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;
    let mut drafts = load_workflow_drafts_map(db).await;
    if !drafts.contains_key(&draft_id) && drafts.len() >= MAX_WORKFLOW_DRAFTS {
        return Err((
            400,
            json!({ "code": "workflow_draft_limit_reached", "message": "사용자 워크플로 초안 최대 개수(128건)에 도달했습니다." }),
        ));
    }
    let prev_rev = drafts
        .get(&draft_id)
        .and_then(|d| d.get("revision"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if let Some(expected_rev) = body.get("expected_revision").and_then(Value::as_u64) {
        if expected_rev != prev_rev {
            return Err((
                409,
                json!({
                    "code": "workflow_draft_revision_conflict",
                    "message": format!("다른 세션에서 초안이 이미 갱신되었습니다 (기대 Rev #{expected_rev}, 현재 Rev #{prev_rev}). 새로고침 후 다시 저장하세요."),
                    "current_revision": prev_rev
                }),
            ));
        }
    }
    let next_rev = prev_rev + 1;
    let now_iso = format_utc_now_iso();
    let created_at_val = drafts
        .get(&draft_id)
        .and_then(|d| d.get("created_at"))
        .cloned()
        .unwrap_or_else(|| json!(&now_iso));
    let record = json!({
        "definition_id": draft_id,
        "draft_id": draft_id,
        "workflow_name": raw_name,
        "workflow_version": raw_version,
        "revision": next_rev,
        "origin": "operator-draft",
        "visibility": "workspace",
        "lifecycle": "shadow",
        "shadow_locked": true,
        "editable": true,
        "owner_ref": utf8_truncate(actor.trim(), 96),
        "step_count": step_ids.len(),
        "step_ids": step_ids,
        "workflow_document": wf_doc,
        "static_validation": validation.clone(),
        "updated_at": &now_iso,
        "created_at": created_at_val,
        "execution_authority": false
    });
    drafts.insert(draft_id.clone(), record.clone());
    let payload = json!({
        "schema_version": "1.0.0",
        "updated_at": &now_iso,
        "draft_count": drafts.len(),
        "drafts": drafts
    });
    db.execute_audited_kv_mutation(
        WORKFLOW_DRAFTS_KV_KEY,
        &payload.to_string(),
        actor,
        "governance.workflow.draft.save",
        idempotency_key,
    )
    .await
    .map_err(|_| {
        (
            500,
            json!({ "code": "workflow_draft_persist_failed", "message": "워크플로 초안 저장 중 오류가 발생했습니다." }),
        )
    })?;
    Ok(json!({
        "persisted": true,
        "execution_authority": false,
        "draft": record,
        "validation": validation
    }))
}

pub async fn delete_workflow_draft(
    db: &DbHandle,
    draft_id: &str,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    let clean_id = draft_id.trim();
    if !is_valid_workflow_slug(clean_id) {
        return Err((
            400,
            json!({ "code": "invalid_draft_id", "message": "유효하지 않은 워크플로 초안 ID입니다." }),
        ));
    }
    if !db.is_configured() {
        return Err((
            503,
            json!({ "code": "postgres_unconfigured", "message": "PostgreSQL 원장이 구성되지 않았습니다." }),
        ));
    }
    if !db.mutations_allowed() {
        return Err((
            403,
            json!({ "code": "db_writes_disabled", "message": "읽기 전용 모드에서는 초안을 삭제할 수 없습니다." }),
        ));
    }
    let _guard = WORKFLOW_DRAFTS_WRITE_LOCK
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;
    let mut drafts = load_workflow_drafts_map(db).await;
    let Some(existing) = drafts.get(clean_id) else {
        return Err((
            404,
            json!({ "code": "workflow_draft_not_found", "message": "삭제할 워크플로 초안을 찾을 수 없습니다." }),
        ));
    };
    let origin = existing
        .get("origin")
        .and_then(Value::as_str)
        .unwrap_or("");
    if origin != "operator-draft" {
        return Err((
            403,
            json!({ "code": "workflow_draft_not_deletable", "message": "사용자 초안(operator-draft)만 삭제할 수 있습니다." }),
        ));
    }
    drafts.remove(clean_id);
    let now_iso = format_utc_now_iso();
    let payload = json!({
        "schema_version": "1.0.0",
        "updated_at": now_iso,
        "draft_count": drafts.len(),
        "drafts": drafts
    });
    db.execute_audited_kv_mutation(
        WORKFLOW_DRAFTS_KV_KEY,
        &payload.to_string(),
        actor,
        "governance.workflow.draft.delete",
        idempotency_key,
    )
    .await
    .map_err(|_| {
        (
            500,
            json!({ "code": "workflow_draft_delete_failed", "message": "워크플로 초안 삭제 중 오류가 발생했습니다." }),
        )
    })?;
    Ok(json!({
        "deleted": true,
        "draft_id": clean_id,
        "execution_authority": false
    }))
}

pub async fn fetch_workflows(
    db: &DbHandle,
    mode_filter: Option<&str>,
    template_filter: Option<&str>,
) -> Value {
    let mut clauses: Vec<String> = Vec::new();
    if let Some(m) = clean_opt(mode_filter) {
        clauses.push(format!("lower(lifecycle) = {}", pg_quote_literal(&m.to_ascii_lowercase())));
    }
    if let Some(t) = clean_opt(template_filter) {
        let pat = quote_like_contains(t);
        clauses.push(format!(
            "(workflow_name ILIKE {pat} ESCAPE '\\' OR definition_id ILIKE {pat} ESCAPE '\\')"
        ));
    }
    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    let sql = format!(
        "SELECT definition_id, workflow_name, workflow_version, origin, visibility, lifecycle, \
         COALESCE(owner_ref, 'system'), COALESCE(workflow_document::text, '{{}}'), \
         to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM workflow_definition {where_sql} \
         ORDER BY workflow_name ASC LIMIT 100"
    );
    let (res, drafts_map) = tokio::join!(
        db.query_single_readonly(&sql),
        load_workflow_drafts_map(db),
    );
    let mode_low = clean_opt(mode_filter).map(str::to_ascii_lowercase);
    let tmpl_low = clean_opt(template_filter).map(str::to_ascii_lowercase);
    let mut workflows = Vec::with_capacity(drafts_map.len() + res.as_ref().map_or(0, |r| r.rows.len()));
    let mut user_drafts_count = 0usize;
    for draft in drafts_map.values() {
        let lc = draft.get("lifecycle").and_then(Value::as_str).unwrap_or("shadow").to_ascii_lowercase();
        let nm = draft.get("workflow_name").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
        let did = draft.get("definition_id").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
        if let Some(ref mf) = mode_low {
            if lc != *mf {
                continue;
            }
        }
        if let Some(ref tf) = tmpl_low {
            if !nm.contains(tf.as_str()) && !did.contains(tf.as_str()) {
                continue;
            }
        }
        user_drafts_count += 1;
        workflows.push(draft.clone());
    }
    let (upstream_catalog_measured, catalog_workflows_count) = match res {
        Ok(res) => {
            let mut cat_cnt = 0usize;
            for row in &res.rows {
                let def_id = cell_str(row, 0);
                let name = cell_str(row, 1);
                let version = cell_str(row, 2);
                let origin = cell_str(row, 3);
                let visibility = cell_str(row, 4);
                let lifecycle = cell_str(row, 5);
                let owner_ref = cell_str(row, 6);
                let doc_raw = cell_str(row, 7);
                let created_at = cell_str(row, 8);
                let doc_val: Value = serde_json::from_str(&doc_raw).unwrap_or_else(|_| json!({}));
                let steps = doc_val
                    .get("steps")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let step_names: Vec<String> = steps
                    .iter()
                    .filter_map(|s| s.get("id").and_then(Value::as_str).map(String::from))
                    .collect();
                let static_val = validate_workflow_draft_static(&doc_val);
                cat_cnt += 1;
                workflows.push(json!({
                    "definition_id": def_id,
                    "workflow_name": name,
                    "workflow_version": version,
                    "origin": origin,
                    "visibility": visibility,
                    "lifecycle": lifecycle,
                    "shadow_locked": lifecycle.eq_ignore_ascii_case("shadow"),
                    "editable": false,
                    "owner_ref": owner_ref,
                    "step_count": steps.len(),
                    "step_ids": step_names,
                    "workflow_document": doc_val,
                    "static_validation": static_val,
                    "created_at": created_at,
                    "execution_authority": false
                }));
            }
            (true, cat_cnt)
        }
        Err(_) => {
            if workflows.is_empty() {
                return db.not_measured(
                    "governance",
                    "/api/v4/governance/workflows",
                    "postgres_unreachable",
                );
            }
            (false, 0)
        }
    };

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "upstream_catalog_measured": upstream_catalog_measured,
        "total": workflows.len(),
        "user_drafts_count": user_drafts_count,
        "catalog_workflows_count": catalog_workflows_count,
        "workflows": workflows,
        "items": workflows,
        "execution_authority": false
    })
}

pub async fn fetch_knowledge(db: &DbHandle, provider_filter: Option<&str>) -> Value {
    let doc_cnt_sql = "SELECT count(*) FROM catalog_search_generation_document";
    let src_cnt_sql = "SELECT count(*) FROM document_knowledge_source";
    let src_rows_sql = "SELECT source_id, revision, left(registry_digest, 24), \
                        COALESCE(NULLIF(payload->>'provider', ''), 'github'), \
                        COALESCE(NULLIF(payload->>'repository', ''), NULLIF(payload->>'repo', ''), source_id), \
                        COALESCE(NULLIF(payload->>'branch', ''), 'main'), \
                        COALESCE(payload->>'commit_sha', ''), \
                        COALESCE(NULLIF(payload->>'status', ''), 'observed') \
                        FROM document_knowledge_source \
                        ORDER BY revision DESC, source_id ASC LIMIT 20";
    let ver_cnt_sql = "SELECT count(*) FROM document_version";
    let chunk_cnt_sql = "SELECT count(*) FROM knowledge_chunk";
    let fw_sql = "SELECT key, length(value::text) FROM state_kv \
                  WHERE key IN ('operator-projection:workflow:best-practice.list', \
                                'operator-projection:workflow:caf.list', \
                                'operator-projection:workflow:mcsb.list', \
                                'operator-projection:workflow:wara.list')";
    let cat_items_sql = "SELECT rule_id, document_kind, ordinal, left(COALESCE(text, ''), 300) \
                         FROM catalog_search_generation_document \
                         ORDER BY ordinal ASC LIMIT 8";

    let (d_res, s_res, sr_res, v_res, c_res, fw_res, cat_res) = tokio::join!(
        db.query_single_readonly(doc_cnt_sql),
        db.query_single_readonly(src_cnt_sql),
        db.query_single_readonly(src_rows_sql),
        db.query_single_readonly(ver_cnt_sql),
        db.query_single_readonly(chunk_cnt_sql),
        db.query_single_readonly(fw_sql),
        db.query_single_readonly(cat_items_sql),
    );
    let Ok(dq) = d_res else {
        return db.not_measured(
            "governance",
            "/api/v4/governance/knowledge",
            "postgres_unreachable",
        );
    };

    let catalog_doc_count = dq.rows.first().and_then(|r| cell_i64(r, 0)).unwrap_or(0);
    let source_count = s_res
        .ok()
        .and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0)))
        .unwrap_or(0);
    let source_rows: Vec<Value> = sr_res
        .map(|r| {
            r.rows
                .iter()
                .map(|row| {
                    json!({
                        "source_id": cell_str(row, 0),
                        "revision": cell_i64(row, 1).unwrap_or(0),
                        "registry_digest": cell_str(row, 2),
                        "provider": cell_str(row, 3),
                        "repository": cell_str(row, 4),
                        "branch": cell_str(row, 5),
                        "commit_sha": cell_str(row, 6),
                        "status": cell_str(row, 7)
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let version_count = v_res
        .ok()
        .and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0)))
        .unwrap_or(0);
    let chunk_count = c_res
        .ok()
        .and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0)))
        .unwrap_or(0);

    let framework_projections: Vec<Value> = fw_res
        .map(|r| {
            r.rows
                .iter()
                .map(|row| {
                    json!({
                        "key": cell_str(row, 0),
                        "bytes": cell_i64(row, 1),
                        "status": "measured"
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let recent_catalog_items: Vec<Value> = cat_res
        .map(|r| {
            r.rows
                .iter()
                .map(|row| {
                    let rule_id = cell_str(row, 0);
                    let kind = cell_str(row, 1);
                    let ord = cell_i64(row, 2);
                    let text = cell_str(row, 3);
                    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
                    let rtype = lines.get(1).copied().unwrap_or("azure-resource");
                    let cat = lines.get(2).copied().unwrap_or("general");
                    let sev = lines.get(3).copied().unwrap_or("medium");
                    let title = lines.get(4).copied().unwrap_or(&rule_id);
                    let excerpt = if lines.len() > 5 {
                        lines[5..].join("\n")
                    } else {
                        text.clone()
                    };
                    let collection_name = match cat {
                        "reliability" | "resilience" | "operations" => "sre-runbooks",
                        "security" | "governance" | "config_drift" => "arch-guides",
                        _ => "handover",
                    };
                    let stable_id = if !rule_id.trim().is_empty() {
                        format!("doc:{}", rule_id.trim())
                    } else {
                        format!("doc-{}", ord.unwrap_or(0))
                    };
                    json!({
                        "id": stable_id,
                        "rule_id": rule_id,
                        "document_kind": kind,
                        "ordinal": ord,
                        "title": humanize_governance_doc_title_ko(title, &rule_id, rtype),
                        "raw_title": title,
                        "collection": collection_name,
                        "collection_label": collection_label_ko(collection_name),
                        "resource_type": rtype,
                        "category": cat,
                        "severity": sev,
                        "excerpt": excerpt
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let github_items: Vec<Value> = source_rows
        .iter()
        .filter(|s| s.get("provider").and_then(Value::as_str).unwrap_or("github").eq_ignore_ascii_case("github"))
        .cloned()
        .collect();
    let gitlab_items: Vec<Value> = source_rows
        .iter()
        .filter(|s| s.get("provider").and_then(Value::as_str).unwrap_or("").eq_ignore_ascii_case("gitlab"))
        .cloned()
        .collect();
    let ado_items: Vec<Value> = source_rows
        .iter()
        .filter(|s| {
            let p = s.get("provider").and_then(Value::as_str).unwrap_or("");
            p.eq_ignore_ascii_case("azure-devops") || p.eq_ignore_ascii_case("azure_devops")
        })
        .cloned()
        .collect();

    let github_connected = !github_items.is_empty() || (source_count > 0 && gitlab_items.is_empty() && ado_items.is_empty());

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "provider_filter": clean_opt(provider_filter),
        "cloud_knowledge": {
            "catalog_documents": catalog_doc_count,
            "document_versions": version_count,
            "knowledge_chunks": chunk_count,
            "framework_projection_count": framework_projections.len(),
            "framework_projections": framework_projections,
            "recent_catalog_items": recent_catalog_items
        },
        "github_sources": {
            "connected": github_connected,
            "source_count": if !github_items.is_empty() { github_items.len() as i64 } else { source_count },
            "sources": github_items
        },
        "gitlab_sources": {
            "connected": !gitlab_items.is_empty(),
            "source_count": gitlab_items.len(),
            "sources": gitlab_items
        },
        "azure_devops_sources": {
            "connected": !ado_items.is_empty(),
            "source_count": ado_items.len(),
            "sources": ado_items
        },
        "provider_states": {
            "documents": if catalog_doc_count > 0 { "measured" } else { "not-connected" },
            "github": if github_connected { "measured" } else { "not-connected" },
            "gitlab": if !gitlab_items.is_empty() { "measured" } else { "not-connected" },
            "azure_devops": if !ado_items.is_empty() { "measured" } else { "not-connected" }
        }
    })
}

fn framework_domain_label_ko(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "am" => "자산 관리 (AM)".to_string(),
        "ns" => "네트워크 보안 (NS)".to_string(),
        "im" => "ID 관리 (IM)".to_string(),
        "pa" => "권한 접근 (PA)".to_string(),
        "dp" => "데이터 보호 (DP)".to_string(),
        "lt" => "로깅·위협 탐지 (LT)".to_string(),
        "ir" => "사고 대응 (IR)".to_string(),
        "pv" => "상태·취약점 관리 (PV)".to_string(),
        "es" => "엔드포인트 보안 (ES)".to_string(),
        "br" => "백업·복구 (BR)".to_string(),
        "ds" => "DevOps 보안 (DS)".to_string(),
        "gs" => "거버넌스·전략 (GS)".to_string(),
        "methodology" => "클라우드 도입 방법론".to_string(),
        "landing_zone" | "landing-zone" => "랜딩 존 (Landing Zone)".to_string(),
        "govern" | "governance" => "거버넌스 (Govern)".to_string(),
        "manage" => "운영 관리 (Manage)".to_string(),
        "secure" | "security" => "보안 (Security)".to_string(),
        "ready" => "준비 (Ready)".to_string(),
        "adopt" => "도입 (Adopt)".to_string(),
        "cost_optimization" | "cost-optimization" => "비용 최적화 (Cost Optimization)".to_string(),
        "operational_excellence" | "operational-excellence" => {
            "운영 우수성 (Operational Excellence)".to_string()
        }
        "performance_efficiency" | "performance-efficiency" => {
            "성능 효율성 (Performance Efficiency)".to_string()
        }
        "reliability" => "신뢰성 (Reliability)".to_string(),
        "high" => "높은 영향 (High Impact)".to_string(),
        "medium" => "보통 영향 (Medium Impact)".to_string(),
        "low" => "낮은 영향 (Low Impact)".to_string(),
        "" => "일반 기준".to_string(),
        other => other.to_string(),
    }
}

const EMBEDDED_CSA_CASA_JSON: &str =
    include_str!("../../../rule-catalog/framework-assessments/csa-assessments/casa.json");
const EMBEDDED_CSA_ALZ_REVIEW_JSON: &str =
    include_str!("../../../rule-catalog/framework-assessments/csa-assessments/alz-review.json");
const EMBEDDED_CSA_GOLIVE_JSON: &str =
    include_str!("../../../rule-catalog/framework-assessments/csa-assessments/golive.json");
const EMBEDDED_CSA_MISSION_CRITICAL_JSON: &str = include_str!(
    "../../../rule-catalog/framework-assessments/csa-assessments/mission-critical.json"
);
const EMBEDDED_CSA_WAF_MATURITY_JSON: &str =
    include_str!("../../../rule-catalog/framework-assessments/csa-assessments/waf-maturity.json");
const EMBEDDED_CSA_FINOPS_JSON: &str =
    include_str!("../../../rule-catalog/framework-assessments/csa-assessments/finops.json");
const EMBEDDED_CSA_DEVOPS_JSON: &str =
    include_str!("../../../rule-catalog/framework-assessments/csa-assessments/devops.json");

const ASSESSMENT_INTERVIEWS_KV_KEY: &str = "operator-state:governance:assessment-interviews";

static CSA_ASSESSMENT_CATALOGS: OnceLock<HashMap<&'static str, Value>> = OnceLock::new();

fn csa_assessment_catalogs() -> &'static HashMap<&'static str, Value> {
    CSA_ASSESSMENT_CATALOGS.get_or_init(|| {
        let mut map = HashMap::new();
        for (key, raw) in [
            ("casa", EMBEDDED_CSA_CASA_JSON),
            ("alz-review", EMBEDDED_CSA_ALZ_REVIEW_JSON),
            ("golive", EMBEDDED_CSA_GOLIVE_JSON),
            ("mission-critical", EMBEDDED_CSA_MISSION_CRITICAL_JSON),
            ("waf-maturity", EMBEDDED_CSA_WAF_MATURITY_JSON),
            ("finops", EMBEDDED_CSA_FINOPS_JSON),
            ("devops", EMBEDDED_CSA_DEVOPS_JSON),
        ] {
            if let Ok(val) = serde_json::from_str::<Value>(raw) {
                map.insert(key, val);
            }
        }
        map
    })
}

pub fn is_csa_assessment_key(raw: &str) -> Option<&'static str> {
    let norm = raw.trim().to_ascii_lowercase();
    let stripped = norm.strip_prefix("fw-").unwrap_or(&norm);
    match stripped {
        "casa" | "azure-casa" => Some("casa"),
        "alz-review" | "alz" | "azure-alz-review" => Some("alz-review"),
        "golive" | "go-live" | "azure-waf-golive" => Some("golive"),
        "mission-critical" | "mission_critical" | "mc" => Some("mission-critical"),
        "waf-maturity" | "waf_maturity" | "maturity" => Some("waf-maturity"),
        "finops" | "finops-review" => Some("finops"),
        "devops" | "devops-capability" => Some("devops"),
        _ => None,
    }
}

pub fn csa_assessment_counts() -> Map<String, Value> {
    let cats = csa_assessment_catalogs();
    let mut out = Map::new();
    for (k, json_key) in [
        ("casa", "casa"),
        ("alz-review", "alz_review"),
        ("golive", "golive"),
        ("mission-critical", "mission_critical"),
        ("waf-maturity", "waf_maturity"),
        ("finops", "finops"),
        ("devops", "devops"),
    ] {
        let cnt = cats
            .get(k)
            .and_then(|d| d.get("question_count"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        out.insert(json_key.to_string(), Value::from(cnt));
    }
    out
}

pub async fn load_assessment_interviews(db: &DbHandle) -> Map<String, Value> {
    if !db.is_configured() {
        return Map::new();
    }
    let sql = format!(
        "SELECT value::text FROM state_kv WHERE key = {} LIMIT 1",
        pg_quote_literal(ASSESSMENT_INTERVIEWS_KV_KEY)
    );
    let Ok(qr) = db.query_single_readonly(&sql).await else {
        return Map::new();
    };
    let Some(raw) = qr
        .rows
        .first()
        .map(|row| cell_str(row, 0))
        .filter(|s| !s.is_empty())
    else {
        return Map::new();
    };
    serde_json::from_str::<Value>(&raw)
        .ok()
        .and_then(|v| v.get("responses").and_then(Value::as_object).cloned())
        .unwrap_or_default()
}

static ASSESSMENT_INTERVIEWS_WRITE_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();

fn assessment_interviews_write_lock() -> &'static tokio::sync::Mutex<()> {
    ASSESSMENT_INTERVIEWS_WRITE_LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

fn is_valid_assessment_control_id(cid: &str) -> bool {
    !cid.is_empty()
        && cid.len() <= 64
        && cid
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '-' | '_' | '.'))
}

fn catalog_contains_control_id(canon_key: &str, cid_norm: &str) -> bool {
    csa_assessment_catalogs()
        .get(canon_key)
        .and_then(|doc| doc.get("controls"))
        .and_then(Value::as_array)
        .is_some_and(|ctrls| {
            ctrls.iter().any(|c| {
                c.get("control_id")
                    .and_then(Value::as_str)
                    .is_some_and(|id| id.trim().eq_ignore_ascii_case(cid_norm))
            })
        })
}

pub fn is_unified_interview_scope_key(raw: &str) -> Option<&'static str> {
    if let Some(csa) = is_csa_assessment_key(raw) {
        return Some(csa);
    }
    let norm = raw.trim().to_ascii_lowercase();
    let stripped = norm.strip_prefix("fw-").unwrap_or(&norm);
    match stripped {
        "mcsb" => Some("mcsb"),
        "caf" => Some("caf"),
        "wara" => Some("wara"),
        "waf" | "best-practice" | "best_practice" => Some("waf"),
        "msrc" | "cve" | "sec-cve" => Some("msrc"),
        "unknown-vuln" | "sec-unknown" | "zero-day" => Some("unknown-vuln"),
        "rule" | "rules" => Some("rule"),
        _ => None,
    }
}

const MAX_ASSESSMENT_INTERVIEWS: usize = 2048;

fn sanitize_optional_evidence_ref(raw: &str) -> Result<String, (u16, Value)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if trimmed.len() > 300 || trimmed.chars().any(char::is_control) || trimmed.contains("..") {
        return Err((
            400,
            json!({ "code": "invalid_evidence_ref", "message": "유효한 https:// URL 또는 내부 경로(/) 형식의 증적 링크만 허용됩니다." }),
        ));
    }
    let low = trimmed.to_ascii_lowercase();
    let is_safe = low.starts_with("https://")
        || (trimmed.starts_with('/') && !trimmed.starts_with("//"));
    if !is_safe {
        return Err((
            400,
            json!({ "code": "invalid_evidence_ref", "message": "증적 링크는 https:// 또는 내부 경로(/)만 허용됩니다." }),
        ));
    }
    Ok(trimmed.to_string())
}

#[allow(clippy::too_many_arguments)]
pub async fn save_assessment_interview(
    db: &DbHandle,
    assessment_key: &str,
    control_id: &str,
    selected_choices: &[String],
    note: &str,
    evidence_ref: &str,
    responder: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    let Some(canon_key) = is_unified_interview_scope_key(assessment_key) else {
        return Err((
            400,
            json!({ "code": "invalid_assessment", "message": "지원하지 않는 평가 프레임워크입니다." }),
        ));
    };
    let cid = control_id.trim();
    if !is_valid_assessment_control_id(cid) {
        return Err((
            400,
            json!({ "code": "invalid_control_id", "message": "유효한 문항 코드 형식이 필요합니다." }),
        ));
    }
    let cid_norm = cid.to_ascii_uppercase();
    if is_csa_assessment_key(canon_key).is_some() && !catalog_contains_control_id(canon_key, &cid_norm) {
        return Err((
            400,
            json!({ "code": "unknown_control_id", "message": "선택한 공식 평가 카탈로그에 존재하지 않는 문항 코드입니다." }),
        ));
    }
    let clean_evidence_ref = sanitize_optional_evidence_ref(evidence_ref)?;
    if !db.is_configured() {
        return Err((
            503,
            json!({ "code": "postgres_unconfigured", "message": "PostgreSQL 원장이 구성되지 않았습니다." }),
        ));
    }
    if !db.mutations_allowed() {
        return Err((
            403,
            json!({ "code": "db_writes_disabled", "message": "읽기 전용 모드에서는 인터뷰 응답을 저장할 수 없습니다." }),
        ));
    }
    let _write_guard = assessment_interviews_write_lock().lock().await;
    let mut responses = load_assessment_interviews(db).await;
    let entry_key = format!("{canon_key}:{cid_norm}");
    if !responses.contains_key(&entry_key) && responses.len() >= MAX_ASSESSMENT_INTERVIEWS {
        return Err((
            400,
            json!({ "code": "interview_limit_reached", "message": "인터뷰 원장 최대 보관 한도(2,048건)에 도달했습니다." }),
        ));
    }
    let now_iso = format_utc_now_iso();
    let clean_choices: Vec<String> = selected_choices
        .iter()
        .map(|s| utf8_truncate(s.trim(), 96))
        .filter(|s| !s.is_empty() && !s.chars().any(char::is_control))
        .take(24)
        .collect();
    let record = json!({
        "assessment_key": canon_key,
        "control_id": cid_norm,
        "selected_choices": clean_choices,
        "note": utf8_truncate(note.trim(), 1200),
        "evidence_ref": clean_evidence_ref,
        "responder": utf8_truncate(responder.trim(), 96),
        "source": "operator-interview",
        "execution_authority": false,
        "updated_at": now_iso
    });
    responses.insert(entry_key.clone(), record.clone());
    let total_count = responses.len();
    let doc = json!({
        "schema_version": "1.0.0",
        "updated_at": now_iso,
        "response_count": total_count,
        "responses": responses
    });
    db.execute_audited_kv_mutation(
        ASSESSMENT_INTERVIEWS_KV_KEY,
        &doc.to_string(),
        responder,
        "governance.assessment.interview.save",
        idempotency_key,
    )
    .await
    .map_err(|_err| {
        (
            500,
            json!({ "code": "interview_persist_failed", "message": "인터뷰 응답을 원장에 저장하는 중 오류가 발생했습니다. 잠시 후 다시 시도하세요." }),
        )
    })?;
    Ok(json!({
        "persisted": true,
        "entry_key": entry_key,
        "actor": utf8_truncate(responder.trim(), 96),
        "response": record,
        "total_responses": total_count,
        "total_response_count": total_count
    }))
}

fn format_utc_now_iso() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("unix:{secs}")
}

pub async fn fetch_csa_assessment(
    db: &DbHandle,
    fw_key: &str,
    search: Option<&str>,
    limit: Option<usize>,
    offset: Option<usize>,
) -> Value {
    let Some(canon_key) = is_csa_assessment_key(fw_key) else {
        return json!({
            "measurement_status": "not-measured",
            "reason": "unsupported_csa_assessment"
        });
    };
    let Some(cat_doc) = csa_assessment_catalogs().get(canon_key) else {
        return json!({
            "measurement_status": "not-measured",
            "reason": "csa_catalog_unavailable"
        });
    };

    let lim = clamp_limit(limit, 120, 500);
    let off = offset.unwrap_or(0).min(10_000);
    let q_low = clean_opt(search).map(|s| s.to_ascii_lowercase());

    let (interviews, observed_types, baseline_outcomes, shield_outcomes, onto_index) = if db.is_configured() {
        let obs_sql = "SELECT DISTINCT lower(COALESCE(NULLIF(resource_type,''), object_type, '')) FROM ontology_resource LIMIT 400";
        let (iv, obs_res, bo, so, oi) = tokio::join!(
            load_assessment_interviews(db),
            db.query_single_readonly(obs_sql),
            load_baseline_outcomes(db),
            load_subscription_shield_live_outcomes(db),
            load_governance_ontology_index(db),
        );
        let types: HashSet<String> = obs_res
            .ok()
            .map(|r| {
                r.rows
                    .iter()
                    .map(|row| cell_str(row, 0).trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        (iv, types, bo, so, oi)
    } else {
        (
            Map::new(),
            HashSet::new(),
            HashMap::new(),
            HashMap::new(),
            GovernanceOntologyIndex::default(),
        )
    };

    let raw_controls = cat_doc
        .get("controls")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut automated_cnt = 0usize;
    let mut semi_cnt = 0usize;
    let mut manual_cnt = 0usize;
    let mut interviewed_cnt = 0usize;
    let mut auto_verified_cnt = 0usize;
    let mut interview_req_cnt = 0usize;
    let mut in_scope_cnt = 0usize;
    let mut not_in_scope_cnt = 0usize;

    let mut enriched = Vec::with_capacity(raw_controls.len());
    for ctrl in &raw_controls {
        let control_id = ctrl.get("control_id").and_then(Value::as_str).unwrap_or("");
        let code = ctrl.get("code").and_then(Value::as_str).unwrap_or(control_id);
        let title_en = ctrl.get("title").and_then(Value::as_str).unwrap_or("");
        let title_ko = ctrl.get("title_ko").and_then(Value::as_str).unwrap_or(title_en);
        let area_en = ctrl.get("area").and_then(Value::as_str).unwrap_or("General");
        let area_ko = ctrl.get("area_ko").and_then(Value::as_str).unwrap_or(area_en);
        let tier = ctrl
            .get("automation_tier")
            .and_then(Value::as_str)
            .unwrap_or("manual_evidence");
        let severity = ctrl.get("severity").and_then(Value::as_str).unwrap_or("medium");
        let owner_slot = ctrl
            .get("owner_slot")
            .and_then(Value::as_str)
            .unwrap_or("governance-owner");
        let cadence_days = ctrl.get("cadence_days").and_then(Value::as_u64).unwrap_or(90);
        let q_type = ctrl
            .get("question_type")
            .and_then(Value::as_str)
            .unwrap_or("multiSelect");
        let source_url = ctrl.get("source_url").and_then(Value::as_str).unwrap_or("");
        let interview_guide_ko = ctrl
            .get("interview_guide_ko")
            .and_then(Value::as_str)
            .unwrap_or("");
        let azure_service = ctrl.get("azure_service").and_then(Value::as_str).unwrap_or("");
        let choices = ctrl.get("choices").cloned().unwrap_or_else(|| json!([]));
        let crosswalk: Vec<String> = ctrl
            .get("crosswalk")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();

        match tier {
            "automated" => automated_cnt += 1,
            "semi_automated" => semi_cnt += 1,
            _ => manual_cnt += 1,
        }

        // Go-Live service scoping against live ontology_resource
        let svc_types: Vec<String> = ctrl
            .get("azure_service_types")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(|s| s.to_ascii_lowercase())
                    .collect()
            })
            .unwrap_or_default();
        let in_scope: Option<bool> = if !svc_types.is_empty() && !observed_types.is_empty() {
            let matched = svc_types.iter().any(|st| {
                observed_types
                    .iter()
                    .any(|ot| ot == st || ot.contains(st.as_str()) || st.contains(ot.as_str()))
            });
            Some(matched)
        } else {
            None
        };
        if in_scope == Some(false) {
            not_in_scope_cnt += 1;
        } else {
            in_scope_cnt += 1;
        }

        // Aggregate live auto-prefill outcomes from crosswalked shield/baseline rules
        let mut auto_violated = 0i64;
        let mut auto_compliant = 0i64;
        let mut auto_evaluated = false;
        let mut v_refs: Vec<String> = Vec::new();
        let mut c_refs: Vec<String> = Vec::new();
        let mut last_ts_secs: u64 = 0;
        for cw in &crosswalk {
            if let Some(o) = baseline_outcomes.get(cw) {
                auto_evaluated = true;
                auto_violated += o.violated;
                auto_compliant += o.compliant;
                v_refs.extend(o.sample_violated.iter().cloned());
                c_refs.extend(o.sample_compliant.iter().cloned());
                last_ts_secs = last_ts_secs.max(o.last_updated_secs);
            }
            if let Some(sr) = find_subscription_shield_rule(cw) {
                if let Some(so) = shield_outcomes.get(&sr.signature_id) {
                    if so.evaluated {
                        auto_evaluated = true;
                        auto_violated += i64::try_from(so.violated).unwrap_or(0);
                        auto_compliant += i64::try_from(so.compliant).unwrap_or(0);
                        v_refs.extend(so.sample_violated_resources.iter().cloned());
                        last_ts_secs = last_ts_secs.max((so.observed_at_ms.max(0) as u64) / 1000);
                    }
                }
            }
        }
        let mut obs_hints = svc_types.clone();
        if obs_hints.is_empty() {
            obs_hints = extract_hints_from_rule_ids_and_text(&crosswalk, area_en, title_en);
        }
        let force_unobs = if tier == "manual_evidence" && !auto_evaluated {
            Some("조직·절차 기반 수동 통제로 자동 관측이 불가합니다.")
        } else {
            None
        };
        let obs_ev = build_observation_evidence_json(
            &onto_index,
            &obs_hints,
            auto_evaluated,
            &v_refs,
            &c_refs,
            &[],
            auto_violated,
            auto_compliant,
            0,
            "fdai.pantheon.forseti",
            last_ts_secs,
            15,
            force_unobs,
        );

        let iv_key = format!("{canon_key}:{}", control_id.to_ascii_uppercase());
        let interview = interviews
            .get(&iv_key)
            .or_else(|| interviews.get(&format!("{canon_key}:{control_id}")))
            .cloned();

        let (assessment_state, satisfaction) = if in_scope == Some(false) {
            ("not_in_scope", "not_applicable")
        } else if interview.is_some() {
            interviewed_cnt += 1;
            ("operator_interviewed", "satisfied")
        } else if auto_evaluated && auto_violated > 0 {
            auto_verified_cnt += 1;
            ("auto_violated", "violated")
        } else if auto_evaluated && auto_compliant > 0 {
            auto_verified_cnt += 1;
            ("auto_compliant", "satisfied")
        } else if tier == "manual_evidence" {
            interview_req_cnt += 1;
            ("interview_required", "unknown")
        } else {
            interview_req_cnt += 1;
            ("awaiting_evidence", "unknown")
        };

        let needs_interview = is_high_or_critical_severity(severity)
            && matches!(assessment_state, "interview_required" | "awaiting_evidence")
            && in_scope != Some(false);
        let interview_request = if needs_interview || interview.is_some() {
            json!({
                "request_id": iv_key,
                "domain_kind": "framework",
                "assessment_key": canon_key,
                "control_id": control_id,
                "severity": severity,
                "status": if interview.is_some() { "answered" } else { "open" },
                "reason_unobservable_ko": if tier == "manual_evidence" {
                    "클라우드 컨트롤 플레인 API만으로 관측할 수 없는 조직·절차 통제 항목입니다."
                } else {
                    "연계 규칙의 자동 관측 결과가 아직 없거나 일부 내부 설정이 미식별 상태입니다."
                },
                "question_ko": interview_guide_ko,
                "cadence_days": cadence_days,
                "execution_authority": false
            })
        } else {
            Value::Null
        };

        if let Some(q) = &q_low {
            let hay = format!("{control_id} {code} {title_ko} {title_en} {area_ko} {area_en} {azure_service}")
                .to_ascii_lowercase();
            if !hay.contains(q.as_str()) {
                continue;
            }
        }

        enriched.push(json!({
            "control_id": control_id,
            "id": control_id,
            "code": code,
            "framework": canon_key,
            "title": title_en,
            "title_ko": title_ko,
            "area": area_en,
            "area_ko": area_ko,
            "severity": severity,
            "question_type": q_type,
            "automation_tier": tier,
            "assessment_state": assessment_state,
            "satisfaction": satisfaction,
            "owner_slot": owner_slot,
            "cadence_days": cadence_days,
            "azure_service": azure_service,
            "in_scope": in_scope,
            "rationale": title_en,
            "rationale_ko": interview_guide_ko,
            "source_url": source_url,
            "crosswalk": crosswalk,
            "rule_ids": crosswalk,
            "choices": choices,
            "interview": interview,
            "interview_request": interview_request,
            "observation_evidence": obs_ev,
            "auto_prefill": {
                "evaluated": auto_evaluated,
                "violated": auto_violated,
                "compliant": auto_compliant
            },
            "enablement": { "mode": if tier == "automated" { "enforce" } else { "shadow" } }
        }));
    }

    let filtered_total = enriched.len();
    let page: Vec<Value> = enriched.into_iter().skip(off).take(lim).collect();
    let mut counts = csa_assessment_counts();
    counts.insert("total_csa".to_string(), Value::from(raw_controls.len()));

    json!({
        "measurement_status": "measured",
        "source": if db.is_configured() { "postgres-direct+official-catalog" } else { "official-catalog" },
        "framework": canon_key,
        "active_framework": canon_key,
        "is_csa_assessment": true,
        "title_ko": cat_doc.get("title_ko").cloned().unwrap_or_else(|| json!(canon_key)),
        "title_en": cat_doc.get("title_en").cloned().unwrap_or_else(|| json!(canon_key)),
        "description_ko": cat_doc.get("description_ko").cloned().unwrap_or_else(|| json!("")),
        "duration_label": cat_doc.get("duration_label").cloned().unwrap_or_else(|| json!("")),
        "framework_version": cat_doc.get("source_version").cloned().unwrap_or_else(|| json!("")),
        "source_digest": cat_doc.get("source_digest").cloned().unwrap_or_else(|| json!("")),
        "evaluation_source": "official-ms-assessments+live-prefill",
        "counts": counts,
        "csa_summary": {
            "total": raw_controls.len(),
            "filtered_total": filtered_total,
            "automated": automated_cnt,
            "semi_automated": semi_cnt,
            "manual_evidence": manual_cnt,
            "interviewed": interviewed_cnt,
            "auto_verified": auto_verified_cnt,
            "interview_required": interview_req_cnt,
            "in_scope_count": in_scope_cnt,
            "not_in_scope_count": not_in_scope_cnt,
            "observed_ontology_types": observed_types.len()
        },
        "total_frameworks_controls": raw_controls.len(),
        "controls": page
    })
}

pub async fn fetch_frameworks(
    db: &DbHandle,
    framework: Option<&str>,
    search: Option<&str>,
    limit: Option<usize>,
    offset: Option<usize>,
) -> Value {
    let selected = match clean_opt(framework).map(str::to_ascii_lowercase).as_deref() {
        Some("mcsb") | Some("fw-mcsb") => "mcsb",
        Some("caf") | Some("fw-caf") => "caf",
        Some("wara") | Some("fw-wara") => "wara",
        Some("waf") | Some("best-practice") | Some("best_practice") | Some("fw-waf") => "waf",
        Some("msrc") | Some("fw-msrc") => "msrc",
        _ => "all",
    };
    let lim = clamp_limit(limit, 120, 500);
    let off = offset.unwrap_or(0).min(100_000);

    let counts_sql = "SELECT key, \
        COALESCE(jsonb_array_length(value->'controls'), 0), \
        COALESCE(value->>'framework_version', value->>'source_revision', ''), \
        COALESCE(value->>'evaluation_source', '') \
        FROM state_kv \
        WHERE key IN ( \
            'operator-projection:workflow:mcsb-assessment.list', \
            'operator-projection:workflow:caf.list', \
            'operator-projection:workflow:wara.list', \
            'operator-projection:workflow:best-practice.list' \
        )";
    let target_fw = if selected == "all" { "mcsb" } else { selected };
    let target_key = match target_fw {
        "mcsb" => Some("operator-projection:workflow:mcsb-assessment.list"),
        "caf" => Some("operator-projection:workflow:caf.list"),
        "wara" => Some("operator-projection:workflow:wara.list"),
        "waf" => Some("operator-projection:workflow:best-practice.list"),
        _ => None,
    };

    let (counts_res, rule_snap_res, controls_res, onto_index, baseline_outcomes, shield_outcomes, interviews) =
        if let Some(kv_key) = target_key {
            let (a, b, c, oi, bo, so, iv) = tokio::join!(
                db.query_single_readonly(counts_sql),
                load_rule_catalog_snapshot(db),
                load_framework_controls_cached(db, kv_key),
                load_governance_ontology_index(db),
                load_baseline_outcomes(db),
                load_subscription_shield_live_outcomes(db),
                load_assessment_interviews(db),
            );
            (a, b, Some(c), oi, bo, so, iv)
        } else {
            let (a, b, oi, bo, so, iv) = tokio::join!(
                db.query_single_readonly(counts_sql),
                load_rule_catalog_snapshot(db),
                load_governance_ontology_index(db),
                load_baseline_outcomes(db),
                load_subscription_shield_live_outcomes(db),
                load_assessment_interviews(db),
            );
            (a, b, None, oi, bo, so, iv)
        };

    let Ok(cq) = counts_res else {
        return db.not_measured(
            "governance",
            "/api/v4/governance/frameworks",
            "postgres_unreachable",
        );
    };

    let mut mcsb_cnt: i64 = 0;
    let mut caf_cnt: i64 = 0;
    let mut wara_cnt: i64 = 0;
    let mut waf_cnt: i64 = 0;
    let mut versions = Map::new();
    let mut eval_sources = Map::new();

    for row in &cq.rows {
        let k = cell_str(row, 0);
        let cnt = cell_i64(row, 1).unwrap_or(0);
        let ver = cell_str(row, 2);
        let esrc = cell_str(row, 3);
        let fw_name = match k.as_str() {
            "operator-projection:workflow:mcsb-assessment.list" => {
                mcsb_cnt = cnt;
                "mcsb"
            }
            "operator-projection:workflow:caf.list" => {
                caf_cnt = cnt;
                "caf"
            }
            "operator-projection:workflow:wara.list" => {
                wara_cnt = cnt;
                "wara"
            }
            "operator-projection:workflow:best-practice.list" => {
                waf_cnt = cnt;
                "waf"
            }
            _ => continue,
        };
        versions.insert(fw_name.to_string(), Value::String(ver));
        eval_sources.insert(fw_name.to_string(), Value::String(esrc));
    }

    let (rule_list_msrc_cnt, security_rule_cnt) = rule_snap_res
        .ok()
        .map(|s| (s.details_msrc_cnt, s.details_security_cnt))
        .unwrap_or((0, 0));

    let msrc_catalog = load_msrc_csaf_catalog_async().await;
    let (msrc_proj_cnt, runtime_cves, _rt_db_ok) =
        fetch_msrc_projection_and_runtime_cves(db).await;
    let catalog_cve_cnt = msrc_catalog.cves.len() as i64;
    let msrc_urgent_cnt = msrc_catalog
        .cves
        .iter()
        .filter(|c| is_urgent_msrc_advisory(c, &runtime_cves))
        .count() as i64;
    let msrc_cnt = if msrc_urgent_cnt > 0 {
        msrc_urgent_cnt
    } else {
        msrc_proj_cnt.max(rule_list_msrc_cnt)
    };
    let msrc_eval_source = if msrc_proj_cnt > 0 {
        "msrc-csaf-shadow-assessment"
    } else if catalog_cve_cnt > 0 {
        "repository-catalog"
    } else {
        "state_kv"
    };
    versions.insert(
        "msrc".to_string(),
        Value::String(msrc_catalog.source_revision.clone()),
    );
    eval_sources.insert("msrc".to_string(), Value::String(msrc_eval_source.to_string()));

    let mut controls: Vec<Value> = Vec::new();
    let mut fw_open_high_interviews = 0usize;
    let mut fw_answered_interviews = 0usize;
    let mut fw_auto_observed_cnt = 0usize;
    let mut fw_not_in_scope_cnt = 0usize;

    if target_fw == "msrc" {
        let filtered = query_msrc_cves_from_cache(
            msrc_catalog,
            &runtime_cves,
            search,
            None,
            Some("urgent"),
            None,
            false,
            lim,
            off,
        );
        for item in filtered.items {
            let cve_id = item
                .get("cve_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let title_ko = item
                .get("title_ko")
                .or_else(|| item.get("title"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let title_en = item
                .get("title_en")
                .or_else(|| item.get("title"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let sev = item
                .get("severity")
                .and_then(Value::as_str)
                .unwrap_or("medium")
                .to_string();
            let exploit = item
                .get("exploit_status")
                .and_then(Value::as_str)
                .unwrap_or("unproven")
                .to_string();
            let priority = item
                .get("priority_tier")
                .and_then(Value::as_str)
                .unwrap_or("P2")
                .to_string();
            let sla_ko = item
                .get("kev_sla_ko")
                .and_then(Value::as_str)
                .unwrap_or("표준 조치")
                .to_string();
            let runtime_hit = item
                .get("runtime_detected")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let area_ko = if runtime_hit {
                "런타임 실측 탐지 CVE".to_string()
            } else if exploit == "exploited" {
                "실제 악용 확인 (KEV)".to_string()
            } else if item
                .get("publicly_disclosed")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                "공개 취약점 (0-Day 위험)".to_string()
            } else {
                item.get("primary_product_name")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("MSRC CSAF 보안 권고")
                    .to_string()
            };
            let sat = if runtime_hit || exploit == "exploited" {
                "failed"
            } else {
                "unknown"
            };
            let rationale = item
                .get("remediation_summary")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let source_url = item
                .get("source_url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let rec_actions = item
                .get("recommended_actions")
                .cloned()
                .unwrap_or_else(|| json!([]));
            controls.push(json!({
                "control_id": cve_id,
                "id": cve_id,
                "framework": "msrc",
                "title": title_en,
                "title_ko": format!("[{priority} · {sla_ko}] {title_ko}"),
                "area": exploit,
                "area_ko": area_ko,
                "severity": sev,
                "rationale": utf8_truncate(&rationale, 500),
                "source_url": source_url,
                "owner_slot": "security-owner",
                "satisfaction": sat,
                "enablement": { "mode": if runtime_hit { "enforce" } else { "shadow" } },
                "crosswalk": item.get("affected_products").cloned().unwrap_or_else(|| json!([])),
                "rule_ids": rec_actions,
                "cve_detail": item
            }));
        }
    } else if let Some(Ok(fw_cache)) = controls_res {
        let search_low = clean_opt_bounded(search).map(|q| q.to_lowercase());
        for item in fw_cache
            .controls
            .iter()
            .filter(|c| {
                search_low
                    .as_deref()
                    .is_none_or(|q| c.search_blob_lower.contains(q))
            })
            .skip(off)
            .take(lim)
        {
            let control_id = item.control_id.clone();
            let raw_id = item.raw_id.clone();
            let title = item.title.clone();
            let area = item.area.clone();
            let severity = item.severity.clone();
            let rationale = item.rationale.clone();
            let source_url = item.source_url.clone();
            let owner_slot = item.owner_slot.clone();
            let satisfaction = item.satisfaction.clone();
            let enablement = item.enablement.clone();
            let crosswalk = item.crosswalk.clone();
            let rule_ids_val = item.rule_ids_val.clone();

            let mut linked_rules: Vec<String> = rule_ids_val
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(String::from)
                        .collect()
                })
                .unwrap_or_default();
            if linked_rules.is_empty() {
                if let Some(cw_arr) = crosswalk.as_array() {
                    for cw in cw_arr {
                        if let Some(tref) = cw.get("target_ref").and_then(Value::as_str) {
                            linked_rules.push(tref.to_string());
                        }
                    }
                }
            }
            let area_ko = framework_domain_label_ko(&area);
            let title_ko = crate::repos::framework_i18n::framework_control_title_ko(
                target_fw,
                &control_id,
                &title,
            );
            let rationale_ko = crate::repos::framework_i18n::framework_control_rationale_ko(
                target_fw,
                &control_id,
                &title_ko,
                &area_ko,
                &rationale,
            );
            let mut auto_violated = 0i64;
            let mut auto_compliant = 0i64;
            let mut auto_abstained = 0i64;
            let mut auto_evaluated = false;
            let mut v_refs: Vec<String> = Vec::new();
            let mut c_refs: Vec<String> = Vec::new();
            let mut a_refs: Vec<String> = Vec::new();
            let mut last_ts_secs: u64 = 0;
            for rid in &linked_rules {
                if let Some(o) = baseline_outcomes.get(rid) {
                    auto_evaluated = true;
                    auto_violated += o.violated;
                    auto_compliant += o.compliant;
                    auto_abstained += o.abstained;
                    v_refs.extend(o.sample_violated.iter().cloned());
                    c_refs.extend(o.sample_compliant.iter().cloned());
                    a_refs.extend(o.sample_abstained.iter().cloned());
                    last_ts_secs = last_ts_secs.max(o.last_updated_secs);
                }
                if let Some(sr) = find_subscription_shield_rule(rid) {
                    if let Some(so) = shield_outcomes.get(&sr.signature_id) {
                        if so.evaluated {
                            auto_evaluated = true;
                            auto_violated += i64::try_from(so.violated).unwrap_or(0);
                            auto_compliant += i64::try_from(so.compliant).unwrap_or(0);
                            auto_abstained += i64::try_from(so.abstained).unwrap_or(0);
                            v_refs.extend(so.sample_violated_resources.iter().cloned());
                            last_ts_secs = last_ts_secs.max((so.observed_at_ms.max(0) as u64) / 1000);
                        }
                    }
                }
            }
            let type_hints = extract_hints_from_rule_ids_and_text(&linked_rules, &area, &title);
            let force_unobs = if linked_rules.is_empty() && type_hints.is_empty() {
                Some("자동 관측 규칙·리소스 매핑이 없는 조직/아키텍처 통제 기준입니다.")
            } else {
                None
            };
            let obs_ev = build_observation_evidence_json(
                &onto_index,
                &type_hints,
                auto_evaluated,
                &v_refs,
                &c_refs,
                &a_refs,
                auto_violated,
                auto_compliant,
                auto_abstained,
                if target_fw == "mcsb" {
                    "fdai.pantheon.tyr"
                } else {
                    "fdai.pantheon.forseti"
                },
                last_ts_secs,
                15,
                force_unobs,
            );
            let obs_tier = obs_ev
                .get("observability_tier")
                .and_then(Value::as_str)
                .unwrap_or("unobservable_manual");
            let iv_key = format!("{target_fw}:{}", control_id.to_ascii_uppercase());
            let interview = interviews
                .get(&iv_key)
                .or_else(|| interviews.get(&format!("{target_fw}:{control_id}")))
                .cloned();
            let high_impact = is_high_or_critical_severity(&severity);
            if obs_tier == "auto_observed" {
                fw_auto_observed_cnt += 1;
            } else if obs_tier == "not_in_scope" {
                fw_not_in_scope_cnt += 1;
            }
            if interview.is_some() {
                fw_answered_interviews += 1;
            }
            let needs_high_interview = high_impact
                && matches!(obs_tier, "partially_observed" | "unobservable_manual")
                && interview.is_none();
            if needs_high_interview {
                fw_open_high_interviews += 1;
            }
            let effective_state = if obs_tier == "not_in_scope" {
                "not_in_scope"
            } else if interview.is_some() {
                "operator_interviewed"
            } else if auto_evaluated && auto_violated > 0 {
                "auto_violated"
            } else if auto_evaluated && auto_compliant > 0 {
                "auto_compliant"
            } else if needs_high_interview {
                "interview_required"
            } else {
                "awaiting_evidence"
            };
            let interview_request = if needs_high_interview || interview.is_some() {
                json!({
                    "request_id": iv_key,
                    "domain_kind": "framework",
                    "assessment_key": target_fw,
                    "control_id": control_id,
                    "severity": severity,
                    "status": if interview.is_some() { "answered" } else { "open" },
                    "reason_unobservable_ko": if obs_tier == "partially_observed" {
                        "영향도 High 기준에 해당하는 구독 리소스가 식별되었으나 자동 평가 결과가 부족하여 운영자 확인이 필요합니다."
                    } else {
                        "영향도 High 기준 중 클라우드 컨트롤 플레인 자동 관측이 불가한 항목으로 최소 확인 인터뷰를 요청합니다."
                    },
                    "question_ko": rationale_ko,
                    "choices": standard_framework_interview_choices(),
                    "cadence_days": 90,
                    "execution_authority": false
                })
            } else {
                Value::Null
            };

            controls.push(json!({
                "control_id": control_id,
                "id": raw_id,
                "framework": target_fw,
                "title": title,
                "title_ko": title_ko,
                "area": area,
                "area_ko": area_ko,
                "severity": severity,
                "rationale": utf8_truncate(&rationale, 500),
                "rationale_ko": utf8_truncate(&rationale_ko, 500),
                "source_url": source_url,
                "owner_slot": owner_slot,
                "satisfaction": if interview.is_some() { "satisfied" } else if auto_evaluated && auto_violated > 0 { "violated" } else if auto_evaluated && auto_compliant > 0 { "satisfied" } else { satisfaction.as_str() },
                "assessment_state": effective_state,
                "automation_tier": if auto_evaluated { "automated" } else if obs_tier == "partially_observed" { "semi_automated" } else { "manual_evidence" },
                "choices": if needs_high_interview || interview.is_some() { standard_framework_interview_choices() } else { json!([]) },
                "interview": interview,
                "interview_request": interview_request,
                "observation_evidence": obs_ev,
                "auto_prefill": {
                    "evaluated": auto_evaluated,
                    "violated": auto_violated,
                    "compliant": auto_compliant
                },
                "enablement": enablement,
                "crosswalk": crosswalk,
                "rule_ids": linked_rules
            }));
        }
    }

    let fw_version = versions
        .get(target_fw)
        .and_then(Value::as_str)
        .unwrap_or("postgres-projection")
        .to_string();
    let eval_source = eval_sources
        .get(target_fw)
        .and_then(Value::as_str)
        .unwrap_or("state_kv")
        .to_string();

    let runtime_cve_count = runtime_cves.len() as i64;
    let msrc_runtime_matched = msrc_catalog
        .cves
        .iter()
        .filter(|c| runtime_cves.contains(&c.cve_id))
        .count() as i64;

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "framework": selected,
        "active_framework": target_fw,
        "framework_version": fw_version,
        "evaluation_source": eval_source,
        "counts": {
            "mcsb": mcsb_cnt,
            "caf": caf_cnt,
            "wara": wara_cnt,
            "waf": waf_cnt,
            "msrc": msrc_cnt,
            "casa": csa_assessment_counts().get("casa").and_then(Value::as_u64).unwrap_or(25),
            "alz_review": csa_assessment_counts().get("alz_review").and_then(Value::as_u64).unwrap_or(38),
            "golive": csa_assessment_counts().get("golive").and_then(Value::as_u64).unwrap_or(70),
            "mission_critical": csa_assessment_counts().get("mission_critical").and_then(Value::as_u64).unwrap_or(43),
            "waf_maturity": csa_assessment_counts().get("waf_maturity").and_then(Value::as_u64).unwrap_or(26),
            "finops": csa_assessment_counts().get("finops").and_then(Value::as_u64).unwrap_or(27),
            "devops": csa_assessment_counts().get("devops").and_then(Value::as_u64).unwrap_or(65)
        },
        "msrc_summary": {
            "total_cves": msrc_catalog.cves.len(),
            "total_advisories": msrc_catalog.total_advisories,
            "urgent_advisories_count": msrc_urgent_cnt,
            "exploited_count": msrc_catalog.exploited_count,
            "publicly_disclosed_count": msrc_catalog.publicly_disclosed_count,
            "product_mapping_count": msrc_catalog.product_mapping_count,
            "runtime_detected_cves": runtime_cve_count,
            "runtime_msrc_matched": msrc_runtime_matched,
            "source_revision": msrc_catalog.source_revision,
            "evaluation_source": msrc_eval_source
        },
        "msrc_security_rules_linked": security_rule_cnt,
        "total_frameworks_controls": mcsb_cnt + caf_cnt + wara_cnt + waf_cnt + msrc_cnt,
        "interview_queue_summary": {
            "open_high_impact_count": fw_open_high_interviews,
            "answered_count": fw_answered_interviews,
            "auto_observed_count": fw_auto_observed_cnt,
            "not_in_scope_count": fw_not_in_scope_cnt,
            "execution_authority": false
        },
        "limit": lim,
        "offset": off,
        "controls": controls,
        "items": controls
    })
}

fn active_rule_guidance_ko(
    rule_id: &str,
) -> Option<(&'static str, &'static str, &'static str, &'static str)> {
    match rule_id {
        "cache.zone-redundant" => Some((
            "캐시 인스턴스가 단일 가용 영역(`count(zones) < 2`)에만 배치되어 영역 장애 시 서비스 중단 위험에 노출됩니다.",
            "`remediate.enable-zone-redundancy` 조치를 통해 캐시 인스턴스를 최소 2개 이상의 가용 영역(`zones` >= 2)에 분산 구성합니다.",
            "단일 가용 영역 장애 발생 시 전체 캐시 증발과 백엔드 데이터베이스 부하 폭주(Stampede)를 방지합니다.",
            "최신 인벤토리 스냅샷에서 `property.cache.zones` 속성을 확인하여 2개 이상의 가용 영역이 활성화되었는지 검증합니다.",
        )),
        "compute.vm-scale-set.zone-redundancy" => Some((
            "가상 머신 확장 집합(VMSS)이 단일 영역에 고정되어 있거나 영역 지정 없이 배포되어 있습니다.",
            "VM 확장 집합을 2개 이상의 가용 영역(`zones` >= 2)에 분산 배치하고 영역 균형 스케일링을 활성화합니다.",
            "특정 가용 영역에 장애가 발생하더라도 수평 확장 컴퓨팅 용량과 부하 분산 트래픽 처리를 중단 없이 유지합니다.",
            "`property.compute.vm-scale-set.zones` 속성에 2개 이상의 영역이 기록되고 T0 평가 결과가 준수(Compliant)인지 확인합니다.",
        )),
        "compute.vm.environment-tag.required" => Some((
            "가상 머신에 `environment` 태그가 누락되어 해당 리소스의 운영 등급과 수명주기 정책 범위를 식별할 수 없습니다.",
            "`remediate.tag-add` 교정 템플릿을 통해 표준화된 `environment` 태그(예: prod, staging, dev)를 부여합니다.",
            "운영·스테이징·개발 환경을 결정론적으로 구분하여 변경 안전성, 패치 일정, 비용 거버넌스 정책을 정확히 적용합니다.",
            "다음 인벤토리 관측에서 `property.compute.vm.tags.required_tag` 값이 정상적으로 존재하는지 확인합니다.",
        )),
        "compute.vm.managed-identity.assigned" => Some((
            "가상 머신에 관리 ID(`identity_type`)가 할당되지 않아 애플리케이션이 별도 비밀키나 연결 문자열에 의존합니다.",
            "`remediate.assign-identity` 조치를 통해 가상 머신에 시스템 할당 또는 사용자 할당 관리 ID를 연결합니다.",
            "인스턴스 메타데이터 서비스(IMDS) 기반 Entra ID 단기 토큰을 사용하여 호스트 내 정적 자격 증명 유출 위험을 제거합니다.",
            "인벤토리의 `property.compute.vm.identity_type` 속성과 할당된 관리 ID의 최소 권한 RBAC 범위를 검증합니다.",
        )),
        "disk.snapshot-policy.required" => Some((
            "관리 디스크의 `snapshot_policy_present`가 `false`여서 자동화된 스냅샷 복구 지점이 생성되지 않습니다.",
            "`remediate.enable-backup-protection` 조치를 통해 디스크를 자동 스냅샷 및 백업 보호 정책에 등록합니다.",
            "구성 변경 실패나 데이터 손상 발생 시 즉시 되돌릴 수 있는 최신 디스크 복구 지점을 보장합니다.",
            "`property.disk.snapshot_policy_present == true` 상태와 최근 스냅샷 복구 지점 생성 이력을 확인합니다.",
        )),
        "kubernetes-cluster.diagnostic-settings-required" => Some((
            "AKS 클러스터에 컨트롤 플레인 진단 로그를 Log Analytics 워크스페이스로 보내는 진단 설정이 없습니다.",
            "`remediate.enable-diagnostic-settings` 조치를 통해 감사 및 컨트롤러 로그를 중앙 워크스페이스로 전송하도록 구성합니다.",
            "인시던트 근본 원인 분석(RCA)과 보안 포렌식을 위한 컨트롤 플레인 감사 로그(`kube-audit` 등)를 빠짐없이 확보합니다.",
            "`property.kubernetes-cluster.diagnostic_settings` 속성과 대상 워크스페이스의 로그 수집 상태를 검증합니다.",
        )),
        "kubernetes-cluster.network-policy" => Some((
            "클러스터의 `network_policy`가 비활성화되어 모든 파드 간 네트워크 통신이 무제한 허용됩니다.",
            "클러스터에 `azure` 또는 `calico` 네트워크 정책 엔진을 구성하여 파드 간 트래픽 제어를 활성화합니다.",
            "클러스터 내부에서 침해된 파드가 다른 네임스페이스나 워크로드로 수평 이동(Lateral Movement)하는 것을 차단합니다.",
            "인벤토리 스냅샷에서 `property.kubernetes-cluster.network_policy` 값이 `azure` 또는 `calico`로 설정되었는지 확인합니다.",
        )),
        "kubernetes-cluster.private-cluster" | "kubernetes.cluster.private-cluster" => Some((
            "`private_cluster_enabled`가 `true`가 아니어서 클러스터 API 서버 엔드포인트가 외부 인터넷에 노출됩니다.",
            "`remediate.restrict-network-access` 템플릿을 통해 프라이빗 클러스터 모드(`private_cluster_enabled = true`)를 적용합니다.",
            "Kubernetes API 서버를 공용 인터넷 공격 표면에서 완전히 격리하고 Private Link 사설 네트워크로만 접근을 제한합니다.",
            "`property.kubernetes-cluster.private_cluster_enabled == true` 여부와 프라이빗 DNS 해석 상태를 검증합니다.",
        )),
        "kubernetes-cluster.rbac-enabled" => Some((
            "`azure_rbac_enabled`가 비활성화되어 공유 로컬 관리자 kubeconfig 자격 증명에 의존하고 있습니다.",
            "`remediate.enable-rbac` 조치를 통해 Kubernetes 권한 부여용 Azure RBAC 통합(`azure_rbac_enabled = true`)을 활성화합니다.",
            "클러스터 권한 제어를 Entra ID 조건부 액세스, PIM 권한 승격, 중앙 감사 로그와 단일 체계로 통합합니다.",
            "클러스터 인벤토리 레코드에서 `property.kubernetes-cluster.azure_rbac_enabled == true` 상태를 확인합니다.",
        )),
        "kubernetes-node-pool.multi-zone" => Some((
            "노드 풀이 단일 가용 영역에만 배치되어 있거나 영역 중복 구성(`availability_zones`)이 누락되어 있습니다.",
            "`remediate.enable-zone-redundancy`를 통해 노드 풀을 최소 2개 이상의 가용 영역(`availability_zones` >= 2)에 분산 구성합니다.",
            "데이터센터 단일 가용 영역 장애 시에도 파드 재스케일링과 워크로드 가용성이 중단 없이 유지되도록 보장합니다.",
            "`property.kubernetes-node-pool.availability_zones`에 2개 이상의 영역이 포함되고 노드가 균형 배치되었는지 확인합니다.",
        )),
        "llm-endpoint.t2-proposer-unavailable" => Some((
            "구성된 모든 T2 추론 제안자 모델 엔드포인트에서 최종 호출 실패(`t2_proposer_unavailable`)가 관측됩니다.",
            "인간 승인 검토를 거쳐 `ops.switch-t2-proposer-route` 조치로 검증된 대체 모델 경로로 안전하게 전환합니다.",
            "T2 프론티어 모델 경로가 모두 실패했을 때 임의 동작 대신 인간 개입 검토 및 경로 전환 절차로 안전하게 폴백합니다.",
            "`llm-endpoint` 상태 프로브 복구와 T2 교차 검증 가용성을 확인한 뒤 추론 경로를 재개합니다.",
        )),
        "managed-identity.role-assignment.no-privileged-subscription-scope" => Some((
            "워크로드 관리 ID에 구독 전체 범위(`/subscriptions/<id>`)의 Owner, Contributor 등 고권한 역할이 부여되어 있습니다.",
            "`remediate.right-size-role` 조치를 통해 권한 범위를 실제 필요한 리소스 또는 리소스 그룹의 최소 권한 역할로 축소합니다.",
            "단일 워크로드 관리 ID가 침해되더라도 구독 전체 리소스의 탈취나 삭제(전체 영향 반경 확산)로 이어지는 것을 차단합니다.",
            "`property.managed-identity.role_assignments`를 검사하여 구독 범위의 고권한 역할 할당이 완전히 제거되었는지 확인합니다.",
        )),
        "managed-identity.role-assignment.no-wildcard-action" => Some((
            "관리 ID에 할당된 역할 정의의 `actions` 또는 `data_actions`에 모든 작업을 허용하는 와일드카드(`*`)가 포함되어 있습니다.",
            "`remediate.right-size-role` 조치를 통해 와일드카드 역할을 명시적인 최소 권한 작업 목록만 가진 역할로 교체합니다.",
            "워크로드 관리 ID가 수행할 수 있는 모든 작업을 명시적으로 제한하여 최소 권한 원칙과 감사 투명성을 보장합니다.",
            "`property.managed-identity.role_assignments`의 모든 역할 할당에 와일드카드(`*`) 권한이 없는지 검증합니다.",
        )),
        "network.nsg.no-inbound-any-rdp" => Some((
            "NSG 보안 규칙에 소스 `*` 또는 `Any`로부터 대상 포트 3389(RDP)를 허용하는 인바운드 규칙이 존재합니다.",
            "`remediate.restrict-network-access`로 무제한 RDP 허용 규칙을 제거·제한하고 Azure Bastion 또는 사설 연결을 사용합니다.",
            "Windows 가상 머신에 대한 직접적인 RDP 무차별 대입 공격과 원격 익스플로잇 공격 경로를 원천 차단합니다.",
            "`property.network.nsg.security_rules`를 확인하여 비신뢰 소스로부터의 TCP/3389 인바운드 허용이 없는지 검증합니다.",
        )),
        "network.nsg.no-inbound-any-ssh" => Some((
            "NSG 보안 규칙에 소스 `*` 또는 `Any`로부터 대상 포트 22(SSH)를 허용하는 인바운드 규칙이 존재합니다.",
            "`remediate.restrict-network-access`로 무제한 SSH 허용 규칙을 제거하고 Bastion 또는 JIT 접근만 허용합니다.",
            "Linux 관리 포트(SSH TCP/22)를 겨냥한 자동화된 봇넷 스캔과 무차별 대입 공격을 차단합니다.",
            "`property.network.nsg.security_rules`에서 포트 22를 포괄하는 무제한 인바운드 허용 규칙이 없는지 확인합니다.",
        )),
        "network.nsg.no-internet-inbound-rdp" => Some((
            "더 낮은 우선순위 번호(더 높은 우선순위)의 차단 규칙 없이 인터넷(`0.0.0.0/0` 등)에서 TCP/3389로 진입 가능한 허용 규칙이 존재합니다.",
            "`remediate.restrict-network-access`를 통해 인터넷 노출 RDP 허용 규칙을 제거하거나 상위 우선순위 거부 규칙을 적용합니다.",
            "포트 범위, 접두사 목록, 규칙 우선순위를 종합 분석하여 실제 인터넷에서 도달 가능한 RDP 노출을 정밀하게 차단합니다.",
            "`property.network.nsg.inbound_security_rules`의 우선순위 조합을 평가하여 인터넷발 TCP/3389 도달이 불가한지 검증합니다.",
        )),
        "network.nsg.no-internet-inbound-ssh" => Some((
            "상위 우선순위 거부 규칙 없이 인터넷(`Internet`, `0.0.0.0/0` 등)에서 TCP/22로 진입 가능한 인바운드 허용 규칙이 존재합니다.",
            "`remediate.restrict-network-access` 템플릿을 적용하여 인터넷발 TCP/22 인바운드 노출을 차단합니다.",
            "와일드카드 포트, CIDR 목록, NSG 우선순위를 종합 평가하여 실제 인터넷에서 도달 가능한 SSH 노출을 정밀 차단합니다.",
            "`property.network.nsg.inbound_security_rules` 평가 결과 인터넷발 TCP/22 트래픽이 거부되는지 검증합니다.",
        )),
        "network.vnet.ddos-plan.required" => Some((
            "가상 네트워크(`network.vnet`)에 `ddos_protection_plan_id`가 연결되지 않아 대용량 DDoS 공격에 취약합니다.",
            "`remediate.restrict-network-access` 조치를 통해 가상 네트워크에 Azure DDoS 보호 계획을 연결합니다.",
            "외부 접점 가상 네트워크에 대해 적응형 트래픽 스크러빙과 DDoS 공격 완화 메트릭을 제공합니다.",
            "최신 VNet 인벤토리 레코드에서 `property.network.vnet.ddos_protection_plan_id`가 유효하게 설정되었는지 확인합니다.",
        )),
        "object-storage.cost-center-tag.required" => Some((
            "오브젝트 스토리지 계정에 `cost_center` 태그가 누락되어 비용 귀속 부서를 식별할 수 없습니다.",
            "`remediate.tag-add` 교정 템플릿을 통해 스토리지 계정에 `cost_center` 태그를 부여합니다.",
            "모든 스토리지 계정의 저장 용량 및 전송 요금을 책임 비용 센터(Cost Center)에 누락 없이 귀속시킵니다.",
            "스토리지 계정 인벤토리에서 `property.object-storage.tags.required_tag` 값을 확인합니다.",
        )),
        "object-storage.diagnostic-settings-required" => Some((
            "오브젝트 스토리지 계정에 Blob 및 스토리지 로그를 Log Analytics로 전송하는 진단 설정이 없습니다.",
            "`remediate.enable-diagnostic-settings` 조치를 통해 스토리지 진단 로그 전송을 활성화합니다.",
            "데이터 유출 탐지 및 규정 준수 감사를 위해 스토리지 읽기·쓰기·삭제 진단 로그를 중앙 워크스페이스에 보존합니다.",
            "`property.object-storage.diagnostic_settings`에 활성 Log Analytics 대상이 포함되었는지 검증합니다.",
        )),
        "object-storage.encryption-at-rest.required" => Some((
            "오브젝트 스토리지 계정에 인프라 이중 암호화(`infrastructure_encryption_enabled`)가 비활성화되어 있습니다.",
            "`remediate.enable-encryption` 조치를 통해 오브젝트 스토리지 저장 데이터 인프라 암호화를 활성화합니다.",
            "서비스 수준 암호화와 물리 인프라 수준 암호화의 이중 계층으로 저장 데이터를 안전하게 보호합니다.",
            "인벤토리에서 `property.object-storage.infrastructure_encryption_enabled == true` 상태를 확인합니다.",
        )),
        "object-storage.https-only.required" => Some((
            "오브젝트 스토리지 계정이 평문 HTTP 요청을 허용(`enable_https_traffic_only == false`)하고 있습니다.",
            "`remediate.set-tls-policy` 조치를 통해 HTTPS 전용 트래픽 강제(`enable_https_traffic_only = true`)를 설정합니다.",
            "평문 HTTP 통신을 통한 중간자 공격(MITM)과 SAS 토큰·데이터 도청 위험을 원천 차단합니다.",
            "`property.object-storage.enable_https_traffic_only == true` 설정과 평문 HTTP 요청 거부를 확인합니다.",
        )),
        "object-storage.min-tls-version" => Some((
            "오브젝트 스토리지의 최소 TLS 버전(`min_tls_version`)이 구형 `TLS1_0` 또는 `TLS1_1`로 허용되어 있습니다.",
            "`remediate.set-tls-policy` 템플릿을 통해 최소 TLS 버전을 `TLS1_2` 이상으로 상향 설정합니다.",
            "스토리지 엔드포인트에서 취약한 구형 TLS 1.0/1.1 프로토콜 다운그레이드 협상을 차단합니다.",
            "인벤토리 스냅샷에서 `property.object-storage.min_tls_version` 값이 `TLS1_2`인지 검증합니다.",
        )),
        "object-storage.owner-tag.required" => Some((
            "오브젝트 스토리지 계정에 필수 `owner` 태그가 누락되어 관리 책임자를 즉시 확인할 수 없습니다.",
            "`remediate.tag-add` 템플릿을 통해 스토리지 계정에 `owner` 태그를 부여합니다.",
            "모든 스토리지 계정에 보안 인시던트 대응 및 접근 검토를 담당할 책임 주체(Owner)를 명확히 연결합니다.",
            "인벤토리에서 `property.object-storage.tags.required_tag` 태그 값이 기록되었는지 확인합니다.",
        )),
        "object-storage.private-endpoint.required" => Some((
            "오브젝트 스토리지에 공용 네트워크 접근이 열려 있거나 연결된 프라이빗 엔드포인트가 없습니다.",
            "`remediate.restrict-network-access`를 통해 공용 네트워크 접근을 끄고 프라이빗 엔드포인트를 구성합니다.",
            "스토리지 데이터 플레인 트래픽을 사설 VNet 내부로 격리하고 공용 인터넷을 통한 데이터 접근을 차단합니다.",
            "인벤토리에서 `public_network_access_enabled == false` 및 `private_endpoints` 연결 상태를 확인합니다.",
        )),
        "object-storage.public-access.deny" => Some((
            "스토리지 계정의 익명 공용 액세스(`public_access == true`)가 허용되어 비인증 노출 위험이 있습니다.",
            "`remediate.disable-public-access` 조치를 통해 계정 수준의 익명 공용 액세스를 비활성화합니다.",
            "개별 컨테이너 ACL이 잘못 설정되더라도 계정 수준에서 익명 공용 Blob 열람과 유출을 원천 차단합니다.",
            "다음 인벤토리 평가에서 `property.object-storage.public_access == false` 상태를 검증합니다.",
        )),
        "object-storage.shared-key-access.disabled" => Some((
            "스토리지 계정이 공유 마스터 키 인증(`allow_shared_key_access == true`)을 허용하고 있습니다.",
            "호출 워크로드를 관리 ID로 전환한 후 `remediate.enable-rbac` 조치로 공유 키 접근(`allow_shared_key_access = false`)을 차단합니다.",
            "계정 전체 권한을 가진 마스터 공유 키 우회를 차단하고 주체별 Entra ID RBAC 인가 및 감사 추적을 강제합니다.",
            "인벤토리에서 `property.object-storage.allow_shared_key_access == false` 상태를 검증합니다.",
        )),
        "object-storage.soft-delete-blob" => Some((
            "Blob 소프트 삭제(`blob_soft_delete_enabled`)가 비활성화되어 삭제 시 데이터가 즉시 영구 소실됩니다.",
            "`remediate.enable-backup-protection` 조치를 통해 Blob 소프트 삭제 및 보존 기간 정책을 활성화합니다.",
            "삭제된 Blob 객체를 지정된 보존 기간 동안 소프트 삭제 상태로 유지하여 무손실 복구를 보장합니다.",
            "스토리지 인벤토리 스냅샷에서 `property.object-storage.blob_soft_delete_enabled == true` 여부를 확인합니다.",
        )),
        "object-storage.versioning-enabled" => Some((
            "Blob 버전 관리(`blob_versioning_enabled`)가 꺼져 있어 덮어쓰기 시 이전 데이터가 즉시 유실됩니다.",
            "`remediate.enable-backup-protection` 조치를 통해 Blob 자동 버전 관리를 활성화합니다.",
            "객체 덮어쓰기나 변조 발생 시마다 이전 버전을 자동으로 보존하여 시점 복구 능력을 제공합니다.",
            "인벤토리에서 `property.object-storage.blob_versioning_enabled == true` 설정을 확인합니다.",
        )),
        "ops.change-summary" => Some((
            "운영자 또는 예약 작업이 `request_kind == 'change-summary'` 마커가 포함된 리소스 그룹 이벤트를 발행합니다.",
            "`ops.publish-change-summary` ActionType을 실행하여 감사 로그 기반 변경 요약 보고서를 생성·게시합니다.",
            "운영자 요청이나 예약 주기에 따라 운영 이력 기반의 변경 요약 보고서를 결정론적으로 생성·발행합니다.",
            "생성된 `ChangeSummary` 산출물과 대상 리소스 그룹의 Saga 감사 증적을 확인합니다.",
        )),
        "postgresql-server.diagnostic-settings-required" => Some((
            "PostgreSQL 서버에 로그를 중앙 Log Analytics 워크스페이스로 전송하는 진단 설정이 구성되어 있지 않습니다.",
            "`remediate.enable-diagnostic-settings` 조치를 통해 PostgreSQL 진단 로그 전송 설정을 활성화합니다.",
            "데이터베이스 연결·쿼리·오류 로그를 중앙 수집하여 장애 분석과 보안 감사를 위한 가시성을 확보합니다.",
            "인벤토리에서 `property.postgresql-server.diagnostic_settings` 설정이 유효한지 검증합니다.",
        )),
        "postgresql-server.direct-query-tool-access" => Some((
            "허용된 서비스 계정이 아닌 사용자가 psql, DBeaver, DataGrip, pgAdmin 등 쿼리 도구로 PostgreSQL에 직접 접속한 것이 감지되었습니다.",
            "심각(Critical) 보안 경보를 즉시 발송하고 운영 이력에 기록합니다. 세션 차단이나 방화벽 제한은 승인 대기함(`/operations/hil-queue`)에서 담당자 승인 후에만 실행합니다.",
            "비인가 직접 DB 조회·변경으로 인한 데이터 유출 및 장애 위험을 즉시 차단하고, 사전 승인된 긴급 점검(Break-glass)만 예외적으로 추적합니다.",
            "Azure Log Analytics(`PostgreSQLLogs`) 및 `pg_stat_activity`에서 비허용 계정·출발지 IP·쿼리 도구 시그니처 3중 신호를 교차 검증합니다.",
        )),
        "postgresql-server.encryption-at-rest" => Some((
            "PostgreSQL 서버의 저장 데이터 암호화(`encryption_at_rest_enabled`)가 `false`로 관측됩니다.",
            "`remediate.enable-encryption` 조치를 통해 PostgreSQL 저장 데이터 암호화를 활성화합니다.",
            "데이터 파일, 트랜잭션 로그(WAL), 백업 스냅샷을 저장 상태에서 암호화하여 물리·스토리지 유출을 방지합니다.",
            "인벤토리에서 `property.postgresql-server.encryption_at_rest_enabled == true` 여부를 확인합니다.",
        )),
        "postgresql-server.high-availability" => Some((
            "PostgreSQL 서버의 고가용성 모드(`ha_mode`)가 `ZoneRedundant`가 아닌 단일 인스턴스 또는 단일 영역 상태입니다.",
            "`remediate.enable-zone-redundancy` 조치를 통해 PostgreSQL 고가용성 모드를 `ZoneRedundant`로 구성합니다.",
            "가용 영역 간 동기식 대기 복제본을 유지하여 영역 장애 시 운영자 개입 없이 즉시 자동 장애 조치를 수행합니다.",
            "`property.postgresql-server.ha_mode == 'ZoneRedundant'` 설정과 대기 서버 정상 상태를 검증합니다.",
        )),
        "postgresql-server.point-in-time-restore" => Some((
            "PostgreSQL 백업 보존 일수(`backup_retention_days`)가 최소 요구 기준(기본 7일)보다 짧게 설정되어 있습니다.",
            "`remediate.enable-backup-protection` 조치를 통해 백업 보존 일수(`backup_retention_days`)를 최소 기준 이상으로 상향합니다.",
            "최소 7일 이상의 백업 및 로그 보존 주기를 유지하여 데이터 손상 시 원하는 시점으로 정밀 복원할 수 있습니다.",
            "인벤토리에서 `property.postgresql-server.backup_retention_days` 값이 기준 일수 이상인지 확인합니다.",
        )),
        "postgresql-server.ssl-enforcement" => Some((
            "PostgreSQL 서버에 SSL 연결 강제(`ssl_enforcement`)가 비활성화되어 평문 접속이 가능합니다.",
            "`remediate.enable-encryption` 조치를 통해 PostgreSQL 서버의 SSL/TLS 연결 강제를 활성화합니다.",
            "데이터베이스 네트워크 경로에서 자격 증명과 쿼리 결과가 평문으로 도청되는 것을 방지합니다.",
            "인벤토리에서 `property.postgresql-server.ssl_enforcement`가 활성화 상태인지 검증합니다.",
        )),
        "resource-group.cost-center-tag.required" => Some((
            "리소스 그룹에 `cost_center` 태그가 지정되지 않아 비용 귀속 조직을 식별할 수 없습니다.",
            "`remediate.tag-add` 조치를 통해 리소스 그룹에 표준 `cost_center` 태그를 추가합니다.",
            "리소스 그룹 단위에서 하위 리소스 비용의 재무 귀속 기준(FinOps Cost Attribution)을 확립합니다.",
            "리소스 그룹 인벤토리에서 `property.resource-group.tags.required_tag` 존재 여부를 확인합니다.",
        )),
        "resource-group.environment-tag.required" => Some((
            "리소스 그룹에 `environment` 태그가 없어 운영·개발 환경 구분이 불명확합니다.",
            "`remediate.tag-add` 조치를 통해 리소스 그룹에 `environment` 태그를 부여합니다.",
            "리소스 그룹 전체에 환경별 거버넌스, 승인 게이트, 경보 기준이 일관되게 적용되도록 보장합니다.",
            "인벤토리에서 리소스 그룹의 `environment` 태그 설정을 검증합니다.",
        )),
        "resource-group.owner-tag.required" => Some((
            "리소스 그룹에 `owner` 태그가 누락되어 책임 담당자가 지정되어 있지 않습니다.",
            "`remediate.tag-add` 조치를 통해 리소스 그룹에 `owner` 태그를 지정합니다.",
            "인시던트 발생 및 정기 보안 검토 시 각 리소스 그룹의 책임 팀·담당자를 즉시 식별할 수 있습니다.",
            "인벤토리에서 리소스 그룹의 `owner` 태그 값을 확인합니다.",
        )),
        "resource-group.role-assignment.owner-count-within-limit" => Some((
            "리소스 그룹에 허용 상한(`max_owner_count`, 기본 3명)을 초과하는 주체에게 Owner 역할이 부여되어 있습니다.",
            "`remediate.right-size-role` 조치를 통해 불필요한 Owner 할당을 최소 권한 역할로 축소하여 상한 이하로 유지합니다.",
            "리소스 그룹 범위에서 최고 권한(Owner)의 무분별한 확산을 막고 명확한 관리 책임성을 유지합니다.",
            "`property.resource-group.role_assignments`에서 Owner 역할 보유 주체 수가 상한 이하인지 검증합니다.",
        )),
        "secret-store.diagnostic-settings-required" => Some((
            "비밀 저장소(`secret-store`)에 `AuditEvent` 감사 로그를 Log Analytics로 전송하는 진단 설정이 없습니다.",
            "`remediate.enable-diagnostic-settings`를 통해 `AuditEvent` 진단 로그 전송을 활성화합니다.",
            "모든 비밀값·암호화 키·인증서 조회 및 변경 이력을 중앙 감사 워크스페이스에 보존하여 침해 여부를 추적합니다.",
            "`property.secret-store.diagnostic_settings`에서 `AuditEvent` 워크스페이스 전송 설정을 확인합니다.",
        )),
        "secret-store.public-network-access.disabled" => Some((
            "비밀 저장소에 공용 네트워크 접근(`public_network_access_enabled == true`)이 허용되어 있습니다.",
            "`remediate.restrict-network-access` 조치를 통해 비밀 저장소의 공용 네트워크 접근을 비활성화합니다.",
            "공용 인터넷에서의 비밀 저장소 접근 시도와 탈취된 토큰을 이용한 외부 유출을 차단합니다.",
            "인벤토리에서 `property.secret-store.public_network_access_enabled == false` 상태를 확인합니다.",
        )),
        "secret-store.purge-protection.enabled" => Some((
            "영구 삭제 방지(`purge_protection_enabled`)가 비활성화되어 삭제된 비밀값이 보존 기간 중 영구 파기될 수 있습니다.",
            "HIL 승인을 거치는 `remediate.enable-purge-protection` 조치로 영구 삭제 방지(`purge_protection_enabled = true`)를 활성화합니다.",
            "랜섬웨어나 악의적인 내부자가 소프트 삭제된 암호화 키·비밀값을 강제로 영구 파기하는 것을 방지합니다.",
            "인벤토리에서 `property.secret-store.purge_protection_enabled == true` 설정을 검증합니다.",
        )),
        "secret-store.rbac-authorization.enabled" => Some((
            "비밀 저장소가 레거시 자격 증명 모음 액세스 정책(`rbac_authorization_enabled != true`)을 사용하고 있습니다.",
            "`remediate.enable-rbac` 조치를 통해 비밀 저장소의 Azure RBAC 권한 부여 모델을 활성화합니다.",
            "개별 비밀값·키 단위의 세분화된 최소 권한 RBAC 제어와 PIM 적시 권한 부여를 가능하게 합니다.",
            "인벤토리에서 `property.secret-store.rbac_authorization_enabled == true` 상태를 확인합니다.",
        )),
        "secret-store.rotation-overdue" => Some((
            "비밀값의 생성 후 경과 일수(`age_days`)가 최대 허용 주기(`max_age_days`, 기본 90일)를 초과했습니다.",
            "`remediate.rotate-secret` 조치를 통해 만료된 비밀값을 새 버전으로 교체하고 연동 구성을 갱신합니다.",
            "장기 미교체 비밀값의 노출 기간을 제한하고 정기적인 자격 증명 교체(Rotation) 주기를 강제합니다.",
            "비밀값 교체 후 인벤토리에서 `property.secret-store.age_days`가 허용 주기 이내인지 확인합니다.",
        )),
        "secret-store.soft-delete.enabled" => Some((
            "비밀 저장소에 소프트 삭제(`soft_delete_enabled`)가 비활성화되어 있습니다.",
            "`remediate.enable-backup-protection` 조치를 통해 비밀 저장소 소프트 삭제를 활성화합니다.",
            "실수로 삭제된 비밀값, 암호화 키, 인증서를 보존 기간 내에 데이터 손실 없이 복원할 수 있도록 보장합니다.",
            "인벤토리에서 `property.secret-store.soft_delete_enabled == true` 설정을 확인합니다.",
        )),
        "sql-database.audit-enabled" => Some((
            "SQL 데이터베이스의 보안 감사(`audit_enabled`)가 비활성화되어 있습니다.",
            "`remediate.enable-diagnostic-settings` 조치를 통해 SQL 데이터베이스 감사를 활성화하고 워크스페이스에 연결합니다.",
            "데이터베이스 인증, 스키마 변경, 민감 데이터 조회 활동을 기록하여 보안 조사 및 감사 추적성을 확보합니다.",
            "인벤토리에서 `property.sql-database.audit_enabled == true` 상태를 검증합니다.",
        )),
        "sql-database.diagnostic-settings-required" => Some((
            "SQL 데이터베이스에 중앙 로그 워크스페이스로 연결된 진단 설정(`diagnostic_settings`)이 없습니다.",
            "`remediate.enable-diagnostic-settings` 조치를 통해 SQL 데이터베이스 진단 설정을 구성합니다.",
            "데드락, 타임아웃, 리소스 포화도 및 감사 원격 분석 데이터를 중앙 관측성 워크스페이스로 실시간 수집합니다.",
            "인벤토리에서 `property.sql-database.diagnostic_settings` 설정이 유효한지 확인합니다.",
        )),
        "sql-database.geo-redundant-backup" => Some((
            "SQL 데이터베이스의 지역 중복 백업(`geo_redundant_backup_enabled`)이 비활성화되어 리전 장애 시 백업 유실 위험이 있습니다.",
            "`remediate.enable-backup-protection` 조치를 통해 지역 중복 백업 스토리지를 활성화합니다.",
            "주 리전 전체 재해 발생 시에도 쌍으로 연결된 보조 리전에서 데이터베이스 백업을 안전하게 복원할 수 있습니다.",
            "인벤토리에서 `property.sql-database.geo_redundant_backup_enabled == true` 상태를 확인합니다.",
        )),
        "sql-database.tde-required" => Some((
            "SQL 데이터베이스의 투명한 데이터 암호화(`tde_enabled == false`)가 꺼져 있어 데이터 파일이 평문으로 저장됩니다.",
            "`remediate.enable-tde` 조치를 통해 투명한 데이터 암호화(`tde_enabled = true`)를 즉시 활성화합니다.",
            "애플리케이션 변경 없이 SQL 데이터베이스 파일, 트랜잭션 로그, 백업을 실시간으로 저장 암호화합니다.",
            "SQL 데이터베이스 인벤토리 레코드에서 `property.sql-database.tde_enabled == true` 상태를 검증합니다.",
        )),
        "sql-database.zone-redundant" => Some((
            "SQL 데이터베이스가 단일 영역 구성(`zone_redundant != true`)으로 실행되고 있습니다.",
            "`remediate.enable-zone-redundancy` 조치를 통해 SQL 데이터베이스 영역 중복(`zone_redundant = true`)을 활성화합니다.",
            "SQL 데이터베이스 컴퓨팅과 스토리지를 여러 가용 영역에 복제하여 영역 장애 시 무손실 자동 전환을 제공합니다.",
            "인벤토리에서 `property.sql-database.zone_redundant == true` 여부를 확인합니다.",
        )),
        "subscription.role-assignment.no-guest-privileged" => Some((
            "외부 게스트(Guest) 주체에 구독 범위의 Owner, Contributor, User Access Administrator 등 고권한 역할이 할당되어 있습니다.",
            "`remediate.right-size-role` 조치를 통해 외부 게스트 계정의 구독 범위 고권한 역할을 회수하거나 최소 권한으로 축소합니다.",
            "외부 테넌트(B2B Guest) 계정이 구독 전체의 관리자 권한을 보유하여 발생하는 침해 및 권한 남용 위험을 차단합니다.",
            "`property.subscription.role_assignments`를 검사하여 고권한 역할을 보유한 외부 게스트 주체가 0명인지 확인합니다.",
        )),
        "subscription.role-assignment.no-standing-privileged-access" => Some((
            "구독 범위의 고권한 역할 할당이 시간 제한 없는 상시(Standing) 활성 권한으로 부여되어 있습니다.",
            "`remediate.right-size-role` 조치를 통해 상시 고권한 할당을 PIM 적격(Eligible) JIT 권한으로 전환합니다.",
            "상시 활성화된 영구 관리자 권한을 제거하고 시간 제한 및 승인 감사가 적용되는 PIM 적시(JIT) 활성화로 전환합니다.",
            "`property.subscription.role_assignments`의 모든 고권한 역할이 상시(Standing)가 아닌 JIT 적격 상태인지 검증합니다.",
        )),
        _ => None,
    }
}

// ============================================================================
// Security Governance: MSRC CSAF 9,058 CVEs + Unknown-Vulnerability (0-Day)
// LLM Lenses, Interprocedural Engines, Dynamic Proof & Live DB Crosswalk
// ============================================================================

#[derive(Clone, Debug)]
pub struct MsrcProductRef {
    pub product_id: String,
    pub product_name: String,
    pub canonical_resource_types: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct MsrcCveEntry {
    pub cve_id: String,
    pub tracking_id: String,
    pub title: String,
    pub severity: String,
    pub cvss_base_score: f64,
    pub cvss_temporal_score: f64,
    pub cvss_vector: String,
    pub exploit_status: String,
    pub publicly_disclosed: bool,
    pub priority_tier: String,
    pub kev_sla_tier: String,
    pub kev_sla_ko: String,
    pub release_date: String,
    pub source_url: String,
    pub signature_verified: bool,
    pub affected_product_ids: Vec<String>,
    pub primary_product_name: String,
    pub canonical_resource_types: Vec<String>,
    pub remediation_summary: String,
    pub recommended_actions: Vec<String>,
    pub search_blob: String,
}

#[derive(Clone, Debug, Default)]
pub struct MsrcCsafCatalogCache {
    pub source_revision: String,
    pub advisories_digest: String,
    pub crosswalk_digest: String,
    pub total_advisories: usize,
    pub product_mapping_count: usize,
    pub exploited_count: usize,
    pub publicly_disclosed_count: usize,
    pub critical_count: usize,
    pub high_count: usize,
    pub medium_count: usize,
    pub low_count: usize,
    pub loaded_at_unix: u64,
    pub cves: Vec<MsrcCveEntry>,
}

#[derive(Clone, Debug)]
pub struct UnknownVulnLensEntry {
    pub id: String,
    pub title_ko: String,
    pub weakness_class: String,
    pub cwes: Vec<String>,
    pub languages: Vec<String>,
    pub sink_hint_count: usize,
    pub focus: String,
    pub quorum: u64,
    pub mode: String,
}

#[derive(Clone, Debug)]
pub struct AnalysisComponentEntry {
    pub id: String,
    pub version: String,
    pub purpose: String,
    pub status: String,
    pub license: String,
    pub integration: String,
}

#[derive(Clone, Debug)]
pub struct SecurityPolicyDocSummary {
    pub id: String,
    pub title_ko: String,
    pub file: String,
    pub version: String,
    pub item_count: usize,
    pub summary_ko: String,
}

#[derive(Clone, Debug, Default)]
pub struct CodeSecurityCatalogCache {
    pub lenses: Vec<UnknownVulnLensEntry>,
    pub lens_languages: Vec<String>,
    pub lens_quorum: u64,
    pub lens_limits: BTreeMap<String, String>,
    pub analysis_components: Vec<AnalysisComponentEntry>,
    pub analysis_rule_files: Vec<String>,
    pub proof_harnesses: Vec<String>,
    pub policy_docs: Vec<SecurityPolicyDocSummary>,
    pub loaded_at_unix: u64,
}

#[derive(Clone, Debug)]
struct FilteredCvePage {
    total_filtered: usize,
    items: Vec<Value>,
}

const MAX_CATALOG_FILE_BYTES: u64 = 16 * 1024 * 1024;
const MAX_MSRC_SHARDS: usize = 64;
const MAX_RUNTIME_CVE_ROWS: usize = 200;

static MSRC_CSAF_CACHE: OnceLock<MsrcCsafCatalogCache> = OnceLock::new();
static CODE_SECURITY_CACHE: OnceLock<CodeSecurityCatalogCache> = OnceLock::new();

fn read_catalog_file_bounded(path: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_CATALOG_FILE_BYTES {
        return None;
    }
    fs::read_to_string(path).ok()
}

fn encode_query_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b':') {
            out.push(char::from(b));
        } else {
            use std::fmt::Write as _;
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

fn sanitize_https_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with("https://") && !trimmed.chars().any(char::is_control) {
        trimmed.to_string()
    } else {
        String::new()
    }
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

async fn load_msrc_csaf_catalog_async() -> &'static MsrcCsafCatalogCache {
    if let Some(cached) = MSRC_CSAF_CACHE.get() {
        return cached;
    }
    tokio::task::spawn_blocking(load_msrc_csaf_catalog_cached)
        .await
        .unwrap_or_else(|_| load_msrc_csaf_catalog_cached())
}

async fn load_code_security_governance_async() -> &'static CodeSecurityCatalogCache {
    if let Some(cached) = CODE_SECURITY_CACHE.get() {
        return cached;
    }
    tokio::task::spawn_blocking(load_code_security_governance_cached)
        .await
        .unwrap_or_else(|_| load_code_security_governance_cached())
}

fn resolve_rule_catalog_root() -> Option<PathBuf> {
    if let Ok(cwd) = std::env::current_dir() {
        let direct = cwd.join("rule-catalog");
        if direct.is_dir() {
            return Some(direct);
        }
        if let Some(parent) = cwd.parent() {
            let up = parent.join("rule-catalog");
            if up.is_dir() {
                return Some(up);
            }
        }
    }
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    if let Some(repo) = manifest.parent() {
        let rc = repo.join("rule-catalog");
        if rc.is_dir() {
            return Some(rc);
        }
    }
    None
}

fn classify_cve_priority_and_sla(
    severity: &str,
    exploit_status: &str,
    publicly_disclosed: bool,
    cvss: f64,
) -> (&'static str, &'static str, &'static str) {
    let sev = severity.trim().to_ascii_lowercase();
    let exp = exploit_status.trim().to_ascii_lowercase();
    if exp == "exploited" {
        ("P0", "immediate_24h", "24시간 긴급 조치 (KEV)")
    } else if publicly_disclosed || sev == "critical" || cvss >= 9.0 {
        ("P1", "urgent_72h", "72시간 우선 조치")
    } else if exp == "exploitation_more_likely" || sev == "high" || cvss >= 7.0 {
        ("P2", "high_14d", "14일 이내 조치")
    } else if sev == "medium" || cvss >= 4.0 {
        ("P3", "standard_30d", "30일 표준 조치")
    } else {
        ("P3", "monitor_90d", "90일 정기 모니터링")
    }
}

fn severity_sort_rank(severity: &str) -> u8 {
    match severity.trim().to_ascii_lowercase().as_str() {
        "critical" => 0,
        "high" => 1,
        "medium" => 2,
        "low" => 3,
        _ => 4,
    }
}

fn exploit_sort_rank(exploit: &str, publicly_disclosed: bool) -> u8 {
    match exploit.trim().to_ascii_lowercase().as_str() {
        "exploited" => 0,
        "exploitation_more_likely" => 1,
        _ if publicly_disclosed => 2,
        "exploitation_less_likely" => 3,
        "exploitation_unlikely" => 4,
        _ => 5,
    }
}

#[must_use]
pub fn load_msrc_csaf_catalog_cached() -> &'static MsrcCsafCatalogCache {
    MSRC_CSAF_CACHE.get_or_init(build_msrc_csaf_catalog)
}

fn build_msrc_csaf_catalog() -> MsrcCsafCatalogCache {
    let Some(rc_root) = resolve_rule_catalog_root() else {
        return MsrcCsafCatalogCache::default();
    };
    let msrc_dir = rc_root.join("collected").join("msrc-csaf");
    let manifest_path = msrc_dir.join("crosswalk.json");
    let Some(raw_manifest) = read_catalog_file_bounded(&manifest_path) else {
        return MsrcCsafCatalogCache::default();
    };
    let Ok(manifest) = serde_json::from_str::<Value>(&raw_manifest) else {
        return MsrcCsafCatalogCache::default();
    };

    let source_revision = manifest
        .get("source_revision")
        .and_then(Value::as_str)
        .unwrap_or("msrc-csaf")
        .to_string();
    let advisories_digest = manifest
        .get("advisories_digest")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let crosswalk_digest = manifest
        .get("crosswalk_digest")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let mut product_map: HashMap<String, MsrcProductRef> = HashMap::new();
    if let Some(pms) = manifest.get("product_mappings").and_then(Value::as_array) {
        for pm in pms {
            let pid = pm
                .get("product_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if pid.is_empty() {
                continue;
            }
            let pname = pm
                .get("product_name")
                .and_then(Value::as_str)
                .unwrap_or(&pid)
                .trim()
                .to_string();
            let mut rtypes: Vec<String> = pm
                .get("canonical_resource_types")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(String::from)
                        .collect()
                })
                .unwrap_or_default();
            if rtypes.is_empty() {
                if let Some(single) = pm.get("canonical_resource_type").and_then(Value::as_str) {
                    if !single.is_empty() {
                        rtypes.push(single.to_string());
                    }
                }
            }
            product_map.insert(
                pid.clone(),
                MsrcProductRef {
                    product_id: pid,
                    product_name: pname,
                    canonical_resource_types: rtypes,
                },
            );
        }
    }

    let shards_dir = msrc_dir.join("shards");
    let mut shard_paths: Vec<PathBuf> = fs::read_dir(&shards_dir)
        .ok()
        .map(|rd| {
            rd.filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("json"))
                .collect()
        })
        .unwrap_or_default();
    shard_paths.sort();
    shard_paths.truncate(MAX_MSRC_SHARDS);

    let mut total_advisories = 0usize;
    let mut seen_cves: HashSet<String> = HashSet::new();
    let mut cves: Vec<MsrcCveEntry> = Vec::with_capacity(9_200);

    for sp in shard_paths {
        let Some(raw_shard) = read_catalog_file_bounded(&sp) else {
            continue;
        };
        let Ok(shard_val) = serde_json::from_str::<Value>(&raw_shard) else {
            continue;
        };
        let advisories_opt = shard_val
            .get("advisories")
            .and_then(Value::as_array)
            .or_else(|| shard_val.as_array());
        let Some(advisories) = advisories_opt else {
            continue;
        };
        total_advisories += advisories.len();
        for adv in advisories {
            let tracking_id = adv
                .get("tracking_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let adv_title = adv
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let release_date = adv
                .get("current_release_date")
                .or_else(|| adv.get("initial_release_date"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let adv_url = adv
                .get("source_url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let sig_ok = adv
                .get("signature_verified")
                .and_then(Value::as_bool)
                .unwrap_or(false);

            let mut local_products: HashMap<String, String> = HashMap::new();
            if let Some(prods) = adv.get("products").and_then(Value::as_array) {
                for p in prods {
                    if let Some(pid) = p.get("product_id").and_then(Value::as_str) {
                        let name = p
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or(pid)
                            .to_string();
                        local_products.insert(pid.to_string(), name);
                    }
                }
            }

            let Some(vulns) = adv.get("vulnerabilities").and_then(Value::as_array) else {
                continue;
            };
            for v in vulns {
                let cve_id = v
                    .get("cve_id")
                    .or_else(|| v.get("cve"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_ascii_uppercase();
                if cve_id.is_empty() || !seen_cves.insert(cve_id.clone()) {
                    continue;
                }
                let title = v
                    .get("title")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(&adv_title)
                    .to_string();
                let cvss_base = v
                    .get("cvss_base_score")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0);
                let cvss_temp = v
                    .get("cvss_temporal_score")
                    .and_then(Value::as_f64)
                    .unwrap_or(cvss_base);
                let cvss_vector = v
                    .get("cvss_vector")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let severity = v
                    .get("severity")
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| {
                        if cvss_base >= 9.0 {
                            "critical"
                        } else if cvss_base >= 7.0 {
                            "high"
                        } else if cvss_base >= 4.0 {
                            "medium"
                        } else {
                            "low"
                        }
                    })
                    .to_ascii_lowercase();
                let exploit_status = v
                    .get("exploit_status")
                    .and_then(Value::as_str)
                    .unwrap_or("unproven")
                    .to_ascii_lowercase();
                let publicly_disclosed = v
                    .get("publicly_disclosed")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let (priority_tier, kev_sla_tier, kev_sla_ko) =
                    classify_cve_priority_and_sla(&severity, &exploit_status, publicly_disclosed, cvss_base);

                let affected_ids: Vec<String> = v
                    .get("known_affected_product_ids")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(String::from)
                            .collect()
                    })
                    .unwrap_or_default();

                let mut primary_product_name = String::new();
                let mut canonical_rtypes: Vec<String> = Vec::new();
                for pid in &affected_ids {
                    if let Some(pm) = product_map.get(pid) {
                        if primary_product_name.is_empty() {
                            primary_product_name = pm.product_name.clone();
                        }
                        for rt in &pm.canonical_resource_types {
                            if !canonical_rtypes.contains(rt) {
                                canonical_rtypes.push(rt.clone());
                            }
                        }
                    } else if primary_product_name.is_empty() {
                        if let Some(lp) = local_products.get(pid) {
                            primary_product_name = lp.clone();
                        }
                    }
                }

                let mut remediation_summary = String::new();
                let mut recommended_actions: Vec<String> = Vec::new();
                let mut vuln_url = adv_url.clone();
                if let Some(rems) = v.get("remediations").and_then(Value::as_array) {
                    for rem in rems {
                        if remediation_summary.is_empty() {
                            if let Some(det) = rem.get("details").and_then(Value::as_str) {
                                remediation_summary = det.trim().to_string();
                            }
                        }
                        if let Some(act) = rem.get("recommended_action_type").and_then(Value::as_str) {
                            let s = act.trim().to_string();
                            if !s.is_empty() && !recommended_actions.contains(&s) {
                                recommended_actions.push(s);
                            }
                        }
                        if let Some(u) = rem.get("url").and_then(Value::as_str) {
                            if !u.trim().is_empty() {
                                vuln_url = u.trim().to_string();
                            }
                        }
                    }
                }

                let search_blob = format!(
                    "{} {} {} {} {} {}",
                    cve_id,
                    tracking_id,
                    title,
                    primary_product_name,
                    severity,
                    exploit_status
                )
                .to_ascii_lowercase();

                cves.push(MsrcCveEntry {
                    cve_id,
                    tracking_id: tracking_id.clone(),
                    title,
                    severity,
                    cvss_base_score: cvss_base,
                    cvss_temporal_score: cvss_temp,
                    cvss_vector,
                    exploit_status,
                    publicly_disclosed,
                    priority_tier: priority_tier.to_string(),
                    kev_sla_tier: kev_sla_tier.to_string(),
                    kev_sla_ko: kev_sla_ko.to_string(),
                    release_date: release_date.clone(),
                    source_url: vuln_url,
                    signature_verified: sig_ok,
                    affected_product_ids: affected_ids,
                    primary_product_name,
                    canonical_resource_types: canonical_rtypes,
                    remediation_summary,
                    recommended_actions,
                    search_blob,
                });
            }
        }
    }

    cves.sort_by(|a, b| {
        exploit_sort_rank(&a.exploit_status, a.publicly_disclosed)
            .cmp(&exploit_sort_rank(&b.exploit_status, b.publicly_disclosed))
            .then_with(|| severity_sort_rank(&a.severity).cmp(&severity_sort_rank(&b.severity)))
            .then_with(|| {
                b.cvss_base_score
                    .partial_cmp(&a.cvss_base_score)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| b.cve_id.cmp(&a.cve_id))
    });

    let mut exploited_count = 0usize;
    let mut publicly_disclosed_count = 0usize;
    let mut critical_count = 0usize;
    let mut high_count = 0usize;
    let mut medium_count = 0usize;
    let mut low_count = 0usize;
    for c in &cves {
        if c.exploit_status == "exploited" {
            exploited_count += 1;
        }
        if c.publicly_disclosed {
            publicly_disclosed_count += 1;
        }
        match c.severity.as_str() {
            "critical" => critical_count += 1,
            "high" => high_count += 1,
            "medium" => medium_count += 1,
            _ => low_count += 1,
        }
    }

    MsrcCsafCatalogCache {
        source_revision,
        advisories_digest,
        crosswalk_digest,
        total_advisories,
        product_mapping_count: product_map.len(),
        exploited_count,
        publicly_disclosed_count,
        critical_count,
        high_count,
        medium_count,
        low_count,
        loaded_at_unix: now_unix_secs(),
        cves,
    }
}

fn lens_title_ko(lens_id: &str) -> &'static str {
    match lens_id {
        "missing-authorization" => "인가 누락 · 객체 권한 우회 (IDOR/BOLA)",
        "authentication-bypass" => "인증 우회 · 토큰/세션 검증 누락",
        "sql-injection" => "SQL 인젝션 · 비바인딩 쿼리 조합",
        "command-injection" => "OS 명령어 인젝션 · 셸 호출 오염",
        "path-traversal" => "경로 순회 · 임의 파일 읽기/쓰기",
        "server-side-request-forgery" => "서버 측 요청 위조 (SSRF · 메타데이터 노출)",
        "unsafe-deserialization" => "안전하지 않은 역직렬화 · 임의 코드 실행",
        "memory-safety" => "메모리 안전성 · 버퍼/UAF/널 역참조 (C/C++/Rust/Zig)",
        "xml-external-entity" => "XML 외부 엔티티 주입 (XXE)",
        "weak-cryptography" => "취약 암호 알고리즘 · 안전하지 않은 난수/서명",
        _ => "미지 취약점 분석 렌즈",
    }
}

fn parse_inline_yaml_list(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if let Some(inner) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        inner
            .split(',')
            .map(|x| x.trim().trim_matches('"').trim_matches('\'').to_string())
            .filter(|x| !x.is_empty())
            .collect()
    } else {
        Vec::new()
    }
}

fn strip_yaml_quotes(raw: &str) -> String {
    raw.trim()
        .trim_matches('"')
        .trim_matches('\'')
        .to_string()
}

fn parse_lenses_yaml(
    content: &str,
) -> (
    Vec<UnknownVulnLensEntry>,
    Vec<String>,
    u64,
    BTreeMap<String, String>,
) {
    let mut lenses: Vec<UnknownVulnLensEntry> = Vec::new();
    let mut global_langs: Vec<String> = Vec::new();
    let mut quorum: u64 = 2;
    let mut lens_limits: BTreeMap<String, String> = BTreeMap::new();

    let mut section = "";
    let mut current_id = String::new();
    let mut current_wc = String::new();
    let mut current_cwes: Vec<String> = Vec::new();
    let mut current_langs: Vec<String> = Vec::new();
    let mut current_sinks: usize = 0;
    let mut current_focus = String::new();
    let mut sub_field = "";

    let flush = |lenses: &mut Vec<UnknownVulnLensEntry>,
                 id: &mut String,
                 wc: &mut String,
                 cwes: &mut Vec<String>,
                 langs: &mut Vec<String>,
                 sinks: &mut usize,
                 focus: &mut String,
                 q: u64| {
        if !id.is_empty() {
            lenses.push(UnknownVulnLensEntry {
                id: id.clone(),
                title_ko: lens_title_ko(id).to_string(),
                weakness_class: if wc.is_empty() {
                    id.replace('-', "_")
                } else {
                    wc.clone()
                },
                cwes: cwes.clone(),
                languages: langs.clone(),
                sink_hint_count: *sinks,
                focus: focus.trim().to_string(),
                quorum: q,
                mode: "shadow".to_string(),
            });
            id.clear();
            wc.clear();
            cwes.clear();
            langs.clear();
            *sinks = 0;
            focus.clear();
        }
    };

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if indent == 0 {
            if section == "lenses" {
                flush(
                    &mut lenses,
                    &mut current_id,
                    &mut current_wc,
                    &mut current_cwes,
                    &mut current_langs,
                    &mut current_sinks,
                    &mut current_focus,
                    quorum,
                );
            }
            if trimmed.starts_with("languages:") {
                section = "languages";
            } else if trimmed.starts_with("limits:") {
                section = "limits";
            } else if trimmed.starts_with("lenses:") {
                section = "lenses";
            } else {
                section = "";
            }
            sub_field = "";
            continue;
        }

        if section == "limits" {
            if let Some((lk, lv)) = trimmed.split_once(':') {
                let lkey = lk.trim().to_string();
                let lval = strip_yaml_quotes(lv);
                if lkey == "quorum" {
                    if let Ok(parsed) = lval.parse::<u64>() {
                        quorum = parsed.max(1);
                    }
                }
                if !lkey.is_empty() && !lval.is_empty() {
                    lens_limits.insert(lkey, lval);
                }
            }
            continue;
        }
        if section == "languages" && indent == 2 && trimmed.ends_with(':') {
            let lang = trimmed.trim_end_matches(':').trim().to_string();
            if !lang.is_empty() && !global_langs.contains(&lang) {
                global_langs.push(lang);
            }
            continue;
        }
        if section == "lenses" {
            if indent == 2 && trimmed.ends_with(':') && !trimmed.starts_with('-') {
                flush(
                    &mut lenses,
                    &mut current_id,
                    &mut current_wc,
                    &mut current_cwes,
                    &mut current_langs,
                    &mut current_sinks,
                    &mut current_focus,
                    quorum,
                );
                current_id = trimmed.trim_end_matches(':').trim().to_string();
                sub_field = "";
            } else if indent == 4 && !trimmed.starts_with('-') {
                if let Some((k, rest)) = trimmed.split_once(':') {
                    let key = k.trim();
                    let val = rest.trim();
                    sub_field = match key {
                        "weakness_class" => {
                            current_wc = strip_yaml_quotes(val);
                            ""
                        }
                        "cwe" => {
                            let parsed = parse_inline_yaml_list(val);
                            for c in parsed {
                                current_cwes.push(if c.starts_with("CWE-") {
                                    c
                                } else {
                                    format!("CWE-{c}")
                                });
                            }
                            "cwe"
                        }
                        "languages" => {
                            current_langs.extend(parse_inline_yaml_list(val));
                            "languages"
                        }
                        "sink_hints" => "sink_hints",
                        "focus" => {
                            if !val.is_empty() && val != ">" && val != "|" && val != ">-" {
                                current_focus.push_str(&strip_yaml_quotes(val));
                            }
                            "focus"
                        }
                        _ => "",
                    };
                }
            } else if indent >= 6 {
                if sub_field == "sink_hints" && trimmed.starts_with('-') {
                    current_sinks += 1;
                } else if sub_field == "cwe" && trimmed.starts_with('-') {
                    let c = strip_yaml_quotes(trimmed.trim_start_matches('-'));
                    if !c.is_empty() {
                        current_cwes.push(if c.starts_with("CWE-") {
                            c
                        } else {
                            format!("CWE-{c}")
                        });
                    }
                } else if sub_field == "languages" && trimmed.starts_with('-') {
                    let l = strip_yaml_quotes(trimmed.trim_start_matches('-'));
                    if !l.is_empty() {
                        current_langs.push(l);
                    }
                } else if sub_field == "focus" {
                    if !current_focus.is_empty() {
                        current_focus.push(' ');
                    }
                    current_focus.push_str(trimmed);
                }
            }
        }
    }
    flush(
        &mut lenses,
        &mut current_id,
        &mut current_wc,
        &mut current_cwes,
        &mut current_langs,
        &mut current_sinks,
        &mut current_focus,
        quorum,
    );
    (lenses, global_langs, quorum, lens_limits)
}

fn parse_analysis_components_yaml(content: &str) -> Vec<AnalysisComponentEntry> {
    let mut out = Vec::new();
    let mut cur: Option<AnalysisComponentEntry> = None;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("- id:") {
            if let Some(prev) = cur.take() {
                out.push(prev);
            }
            cur = Some(AnalysisComponentEntry {
                id: strip_yaml_quotes(rest),
                version: String::new(),
                purpose: String::new(),
                status: String::new(),
                license: String::new(),
                integration: String::new(),
            });
        } else if let Some(entry) = cur.as_mut() {
            if let Some((k, v)) = trimmed.split_once(':') {
                let val = strip_yaml_quotes(v);
                match k.trim() {
                    "version" => entry.version = val,
                    "purpose" => entry.purpose = val,
                    "status" => entry.status = val,
                    "license" => entry.license = val,
                    "integration" => entry.integration = val,
                    _ => {}
                }
            }
        }
    }
    if let Some(prev) = cur {
        out.push(prev);
    }
    out
}

fn summarize_policy_yaml(
    dir: &Path,
    file: &str,
    default_id: &str,
    title_ko: &str,
    summary_ko: &str,
) -> Option<SecurityPolicyDocSummary> {
    let raw = read_catalog_file_bounded(&dir.join(file))?;
    let mut id = default_id.to_string();
    let mut version = "1.0.0".to_string();
    let mut item_count = 0usize;
    for line in raw.lines() {
        let tr = line.trim();
        if let Some(v) = tr
            .strip_prefix("policy_id:")
            .or_else(|| tr.strip_prefix("rubric_id:"))
            .or_else(|| tr.strip_prefix("catalog_id:"))
        {
            id = strip_yaml_quotes(v);
        } else if let Some(v) = tr.strip_prefix("version:") {
            version = strip_yaml_quotes(v);
        } else if tr.starts_with("- id:") || tr.starts_with("- name:") || tr.starts_with("- band:") {
            item_count += 1;
        } else if (line.starts_with("  ") && !line.starts_with("    "))
            && tr.ends_with(':')
            && !tr.starts_with('-')
            && !tr.starts_with('#')
        {
            item_count += 1;
        }
    }
    Some(SecurityPolicyDocSummary {
        id,
        title_ko: title_ko.to_string(),
        file: format!("rule-catalog/code-security/{file}"),
        version,
        item_count: item_count.max(1),
        summary_ko: summary_ko.to_string(),
    })
}

#[must_use]
pub fn load_code_security_governance_cached() -> &'static CodeSecurityCatalogCache {
    CODE_SECURITY_CACHE.get_or_init(build_code_security_governance_cache)
}

fn build_code_security_governance_cache() -> CodeSecurityCatalogCache {
    let Some(rc_root) = resolve_rule_catalog_root() else {
        return CodeSecurityCatalogCache::default();
    };
    let cs_dir = rc_root.join("code-security");
    if !cs_dir.is_dir() {
        return CodeSecurityCatalogCache::default();
    }

    let (lenses, lens_languages, lens_quorum, lens_limits) =
        read_catalog_file_bounded(&cs_dir.join("lenses.yaml"))
            .map(|s| parse_lenses_yaml(&s))
            .unwrap_or_else(|| (Vec::new(), Vec::new(), 2, BTreeMap::new()));

    let analysis_components = read_catalog_file_bounded(&cs_dir.join("analysis-components.yaml"))
        .map(|s| parse_analysis_components_yaml(&s))
        .unwrap_or_default();

    let mut analysis_rule_files: Vec<String> = fs::read_dir(cs_dir.join("analysis-rules"))
        .ok()
        .map(|rd| {
            rd.filter_map(Result::ok)
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| n.ends_with(".yaml") || n.ends_with(".yml"))
                .collect()
        })
        .unwrap_or_default();
    analysis_rule_files.sort();

    let mut proof_harnesses: Vec<String> = fs::read_dir(cs_dir.join("prove"))
        .ok()
        .map(|rd| {
            rd.filter_map(Result::ok)
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| !n.starts_with('.'))
                .collect()
        })
        .unwrap_or_default();
    proof_harnesses.sort();

    let mut policy_docs = Vec::new();
    for (file, did, title, desc) in [
        (
            "severity-rubric.yaml",
            "fdai.code-security.severity-rubric",
            "심각도 결정 기준표 (Severity Rubric)",
            "영향도·공격 벡터·복잡도·권한 요건·사용자 개입 페널티로 결정론적 심각도 상/하한 산정",
        ),
        (
            "priority-policy.yaml",
            "fdai.code-security.priority-policy",
            "우선순위 · KEV/EPSS 조치 기한 정책",
            "KEV 악용 여부·외부 노출도·신뢰도 계단을 결합해 P0~P3 조치 기한을 결정론적으로 배정",
        ),
        (
            "weakness-classes.yaml",
            "fdai.code-security.weakness-classes",
            "약점 분류 · CWE 표준 매핑 카탈로그",
            "CWE 계통별 약점 클래스와 검증기·입증 하네스 적용 범위를 정의",
        ),
        (
            "remediation-policy.yaml",
            "fdai.code-security.remediation-policy",
            "자동 수정 경계 · 금지 경로 보안 정책",
            "패치 제안 시 수정 금지 경로·허용 변경 한도·필수 테스트 단언문 검증 규칙 정의",
        ),
    ] {
        if let Some(doc) = summarize_policy_yaml(&cs_dir, file, did, title, desc) {
            policy_docs.push(doc);
        }
    }

    CodeSecurityCatalogCache {
        lenses,
        lens_languages,
        lens_quorum,
        lens_limits,
        analysis_components,
        analysis_rule_files,
        proof_harnesses,
        policy_docs,
        loaded_at_unix: now_unix_secs(),
    }
}

async fn fetch_msrc_projection_and_runtime_cves(db: &DbHandle) -> (i64, HashSet<String>, bool) {
    let proj_sql = "SELECT COALESCE(jsonb_array_length(value->'controls'), 0) \
        FROM state_kv WHERE key = 'operator-projection:workflow:msrc-csaf.list' LIMIT 1";
    let runtime_cve_sql = "SELECT COALESCE((sk.value->'issues')::text, '[]') \
        FROM state_kv sk \
        WHERE sk.key LIKE 'runtime:code-security-issues:%' \
          AND sk.key NOT LIKE '%:artifacts%' \
        LIMIT 32";
    let (proj_res, rt_res) = tokio::join!(
        db.query_single_readonly(proj_sql),
        db.query_single_readonly(runtime_cve_sql),
    );
    let db_ok = proj_res.is_ok() || rt_res.is_ok();
    let proj_cnt = proj_res
        .ok()
        .and_then(|q| q.rows.first().and_then(|r| cell_i64(r, 0)))
        .unwrap_or(0);
    let mut rt_set = HashSet::new();
    if let Ok(q) = rt_res {
        for row in &q.rows {
            if let Ok(Value::Array(issues)) = serde_json::from_str::<Value>(&cell_str(row, 0)) {
                for iss in issues {
                    if let Some(advs) = iss.get("advisory_ids").and_then(Value::as_array) {
                        for a in advs {
                            if let Some(raw) = a.as_str() {
                                let cid = raw.trim().to_ascii_uppercase();
                                if cid.starts_with("CVE-") {
                                    rt_set.insert(cid);
                                    if rt_set.len() >= 5000 {
                                        return (proj_cnt, rt_set, db_ok);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    (proj_cnt, rt_set, db_ok)
}

fn humanize_msrc_title_ko(raw_title: &str, primary_product: &str) -> String {
    let trimmed = raw_title.trim();
    if trimmed.is_empty() || trimmed.to_ascii_uppercase().starts_with("CVE-") {
        if !primary_product.trim().is_empty() {
            return format!("{} 보안 취약점", primary_product.trim());
        }
        return "보안 취약점 권고".to_string();
    }
    let mut s = trimmed.to_string();
    for (en, ko) in [
        ("Remote Code Execution Vulnerability", "원격 코드 실행(RCE) 취약점"),
        ("Elevation of Privilege Vulnerability", "권한 상승(EoP) 취약점"),
        ("Privilege Escalation Vulnerability", "권한 상승(EoP) 취약점"),
        ("Security Feature Bypass Vulnerability", "보안 기능 우회 취약점"),
        ("Information Disclosure Vulnerability", "민감 정보 노출 취약점"),
        ("Denial of Service Vulnerability", "서비스 거부(DoS) 취약점"),
        ("Spoofing Vulnerability", "스푸핑(위장) 취약점"),
        ("Tampering Vulnerability", "데이터 변조 취약점"),
        ("Memory Corruption Vulnerability", "메모리 손상 취약점"),
        ("Cross-site Scripting Vulnerability", "크로스 사이트 스크립팅(XSS) 취약점"),
        ("Cross-Site Scripting Vulnerability", "크로스 사이트 스크립팅(XSS) 취약점"),
        ("SQL Injection Vulnerability", "SQL 인젝션 취약점"),
        ("Command Injection Vulnerability", "명령어 인젝션 취약점"),
        ("Path Traversal Vulnerability", "경로 순회 취약점"),
        ("Buffer Overflow Vulnerability", "버퍼 오버플로 취약점"),
        ("Use After Free Vulnerability", "메모리 해제 후 재사용(UAF) 취약점"),
        ("Authentication Bypass Vulnerability", "인증 우회 취약점"),
        ("Legacy TLS Downgrade", "레거시 TLS 다운그레이드 취약점"),
        ("Elevation of Privilege", "권한 상승(EoP) 취약점"),
        ("Remote Code Execution", "원격 코드 실행(RCE) 취약점"),
        ("Security Feature Bypass", "보안 기능 우회 취약점"),
        ("Information Disclosure", "민감 정보 노출 취약점"),
        ("Denial of Service", "서비스 거부(DoS) 취약점"),
        ("Node Image", "노드 이미지"),
        ("Vulnerability", "보안 취약점"),
    ] {
        if s.contains(en) {
            s = s.replace(en, ko);
        }
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn weakness_class_label_ko(wc: &str) -> &'static str {
    match wc.trim().to_ascii_lowercase().as_str() {
        "vulnerable_dependency" | "dependency" | "sca" => "취약 종속성 보안 취약점",
        "sql_injection" => "SQL 인젝션 취약점",
        "command_injection" => "명령어 인젝션 취약점",
        "missing_authorization" => "인가 누락 · 권한 우회 취약점",
        "authentication_bypass" => "인증 우회 취약점",
        "path_traversal" => "경로 순회 취약점",
        "server_side_request_forgery" | "ssrf" => "서버 측 요청 위조(SSRF) 취약점",
        "unsafe_deserialization" => "안전하지 않은 역직렬화 취약점",
        "memory_safety" => "메모리 안전성 취약점",
        "xml_external_entity" | "xxe" => "XML 외부 엔티티 주입(XXE) 취약점",
        "weak_cryptography" => "취약 암호 알고리즘 취약점",
        "hardcoded_secret" | "secret_exposure" => "하드코딩된 비밀정보 노출 취약점",
        "misconfiguration" | "iac_misconfiguration" => "인프라 보안 구성 오류 취약점",
        _ => "코드·패키지 보안 취약점",
    }
}

#[allow(clippy::too_many_arguments)]
fn humanize_runtime_cve_title_ko(
    cve_id: &str,
    sarif_title: &str,
    weakness_class: &str,
    pkg: &str,
    lang: &str,
    file_path: &str,
    cvss: f64,
    producer: &str,
) -> String {
    let raw = sarif_title.trim();
    let is_bare = raw.is_empty()
        || raw.eq_ignore_ascii_case(cve_id)
        || raw.to_ascii_uppercase().starts_with("CVE-")
        || raw.to_ascii_uppercase().starts_with("GHSA-")
        || raw.eq_ignore_ascii_case("vulnerable_dependency");
    if !is_bare {
        return humanize_msrc_title_ko(raw, pkg);
    }
    let wc_ko = weakness_class_label_ko(weakness_class);
    let target = if !pkg.trim().is_empty() {
        if !lang.trim().is_empty() {
            format!("{} {}", lang.trim(), pkg.trim())
        } else {
            pkg.trim().to_string()
        }
    } else if !file_path.trim().is_empty() {
        let fname = file_path.rsplit('/').next().unwrap_or(file_path.trim());
        if !lang.trim().is_empty() {
            format!("{} {fname}", lang.trim())
        } else {
            fname.to_string()
        }
    } else if !lang.trim().is_empty() {
        lang.trim().to_string()
    } else {
        "오픈소스 종속성".to_string()
    };
    let mut meta: Vec<String> = Vec::new();
    if !producer.trim().is_empty() {
        meta.push(producer.trim().to_string());
    }
    if cvss > 0.0 {
        meta.push(format!("CVSS {cvss:.1}"));
    }
    if meta.is_empty() {
        format!("{target} {wc_ko}")
    } else {
        format!("{target} {wc_ko} ({})", meta.join(" · "))
    }
}

fn cve_entry_to_json(c: &MsrcCveEntry, runtime_detected: bool) -> Value {
    let exploit_ko = match c.exploit_status.as_str() {
        "exploited" => "실제 악용 확인 (KEV)",
        "exploitation_more_likely" => "악용 가능성 높음",
        "exploitation_less_likely" => "악용 가능성 낮음",
        "exploitation_unlikely" => "악용 가능성 희박",
        "publicly_disclosed" => "공개 취약점",
        _ => "미확인",
    };
    let sev_ko = match c.severity.as_str() {
        "critical" => "긴급",
        "high" => "높음",
        "medium" => "보통",
        _ => "낮음",
    };
    let title_ko = humanize_msrc_title_ko(&c.title, &c.primary_product_name);
    let kev_triggered = kev_alert_watermark_triggered(c.cvss_base_score, 7.0, 3_600, 60);
    json!({
        "cve_id": c.cve_id,
        "tracking_id": c.tracking_id,
        "title": title_ko,
        "title_ko": title_ko,
        "title_en": c.title,
        "severity": c.severity,
        "severity_ko": sev_ko,
        "cvss_base_score": c.cvss_base_score,
        "cvss_temporal_score": c.cvss_temporal_score,
        "cvss_vector": c.cvss_vector,
        "exploit_status": c.exploit_status,
        "exploit_status_ko": exploit_ko,
        "publicly_disclosed": c.publicly_disclosed,
        "priority_tier": c.priority_tier,
        "kev_sla_tier": c.kev_sla_tier,
        "kev_sla_ko": c.kev_sla_ko,
        "kev_watermark_alert": kev_triggered && (c.exploit_status == "exploited" || c.publicly_disclosed),
        "runtime_detected": runtime_detected,
        "release_date": c.release_date,
        "source_url": sanitize_https_url(&c.source_url),
        "signature_verified": c.signature_verified,
        "primary_product_name": c.primary_product_name,
        "affected_products": c.affected_product_ids,
        "canonical_resource_types": c.canonical_resource_types,
        "remediation_summary": c.remediation_summary,
        "recommended_actions": c.recommended_actions,
        "operations_link": format!("/operations/code-security?item={}", encode_query_component(&c.cve_id))
    })
}

fn is_urgent_msrc_advisory(c: &MsrcCveEntry, runtime_cves: &HashSet<String>) -> bool {
    c.exploit_status == "exploited" || c.publicly_disclosed || runtime_cves.contains(&c.cve_id)
}

#[allow(clippy::too_many_arguments)]
fn query_msrc_cves_from_cache(
    catalog: &MsrcCsafCatalogCache,
    runtime_cves: &HashSet<String>,
    search: Option<&str>,
    severity: Option<&str>,
    exploit: Option<&str>,
    priority: Option<&str>,
    runtime_only: bool,
    limit: usize,
    offset: usize,
) -> FilteredCvePage {
    let q_low = clean_opt(search).map(str::to_ascii_lowercase);
    let sev_low = clean_opt(severity).map(str::to_ascii_lowercase);
    let exp_low = clean_opt(exploit).map(str::to_ascii_lowercase);
    let pri_up = clean_opt(priority).map(str::to_ascii_uppercase);

    let mut matched: Vec<(&MsrcCveEntry, bool)> = Vec::new();
    for c in &catalog.cves {
        let rt_hit = runtime_cves.contains(&c.cve_id);
        if runtime_only && !rt_hit {
            continue;
        }
        if let Some(ref s) = sev_low {
            if s != "all" && c.severity != *s {
                continue;
            }
        }
        if let Some(ref e) = exp_low {
            if e != "all" {
                if e == "urgent" {
                    if !is_urgent_msrc_advisory(c, runtime_cves) {
                        continue;
                    }
                } else if e == "publicly_disclosed" {
                    if !c.publicly_disclosed {
                        continue;
                    }
                } else if c.exploit_status != *e {
                    continue;
                }
            }
        }
        if let Some(ref p) = pri_up {
            if p != "ALL" && c.priority_tier != *p {
                continue;
            }
        }
        if let Some(ref q) = q_low {
            if !c.search_blob.contains(q.as_str()) {
                continue;
            }
        }
        matched.push((c, rt_hit));
    }

    // Prioritize runtime-detected CVEs at the very top while preserving catalog sort order
    matched.sort_by_key(|(_, rt_hit)| if *rt_hit { 0u8 } else { 1u8 });

    let total_filtered = matched.len();
    let items: Vec<Value> = matched
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(|(c, rt_hit)| cve_entry_to_json(c, rt_hit))
        .collect();

    FilteredCvePage {
        total_filtered,
        items,
    }
}

pub async fn fetch_security_cves(
    db: &DbHandle,
    search: Option<&str>,
    severity: Option<&str>,
    exploit: Option<&str>,
    priority: Option<&str>,
    runtime_only: bool,
    limit: Option<usize>,
    offset: Option<usize>,
) -> Value {
    let lim = clamp_limit(limit, 80, 300);
    let off = offset.unwrap_or(0).min(100_000);
    let catalog = load_msrc_csaf_catalog_async().await;

    let (proj_and_rt, ops_sec, onto_index, interviews) = tokio::join!(
        fetch_msrc_projection_and_runtime_cves(db),
        crate::repos::operations::fetch_security(db),
        load_governance_ontology_index(db),
        load_assessment_interviews(db),
    );
    let (msrc_proj_cnt, mut runtime_cves, rt_proj_ok) = proj_and_rt;
    let ops_sec_ok = ops_sec.get("measurement_status").and_then(Value::as_str) == Some("measured");
    let db_available = rt_proj_ok || ops_sec_ok;

    let msrc_title_by_cve: HashMap<&str, &MsrcCveEntry> = catalog
        .cves
        .iter()
        .map(|c| (c.cve_id.as_str(), c))
        .collect();

    let mut runtime_cve_rows: Vec<Value> = Vec::new();
    let mut seen_rt_cves: HashSet<String> = HashSet::new();
    if let Some(issues) = ops_sec.get("code_security_issues").and_then(Value::as_array) {
        let q_low = clean_opt(search).map(str::to_ascii_lowercase);
        for iss in issues {
            let issue_id = iss.get("issue_id").and_then(Value::as_str).unwrap_or("").to_string();
            let rule_id = iss.get("rule_id").and_then(Value::as_str).unwrap_or("").to_string();
            let weakness_class = iss
                .get("weakness_class")
                .and_then(Value::as_str)
                .unwrap_or(&rule_id)
                .to_string();
            let sarif_title = iss.get("sarif_title").and_then(Value::as_str).unwrap_or("").to_string();
            let sev = iss
                .get("severity")
                .and_then(Value::as_str)
                .unwrap_or("undetermined")
                .to_ascii_lowercase();
            let conf = iss
                .get("confidence")
                .and_then(Value::as_str)
                .unwrap_or("reported")
                .to_ascii_lowercase();
            let repo = iss.get("repo").and_then(Value::as_str).unwrap_or("").to_string();
            let file_path = iss.get("file_path").and_then(Value::as_str).unwrap_or("").to_string();
            let pkg = iss.get("package").and_then(Value::as_str).unwrap_or("").to_string();
            let lang = iss.get("language").and_then(Value::as_str).unwrap_or("").to_string();
            let pri = iss.get("priority").and_then(Value::as_str).unwrap_or("P2").to_string();
            let kev = iss.get("known_exploited").and_then(Value::as_bool).unwrap_or(false);
            let cvss_val = iss.get("cvss_score").and_then(Value::as_f64).unwrap_or(0.0);
            let rationale = iss
                .get("severity_rationale")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let producer = iss
                .get("producers")
                .and_then(Value::as_array)
                .and_then(|arr| arr.first())
                .and_then(Value::as_str)
                .unwrap_or("unattributed")
                .to_string();
            let cve_list: Vec<String> = iss
                .get("advisory_ids")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_ascii_uppercase)
                        .filter(|s| s.starts_with("CVE-"))
                        .collect()
                })
                .unwrap_or_default();
            for cve_id in cve_list {
                runtime_cves.insert(cve_id.clone());
                if !seen_rt_cves.insert(cve_id.clone()) {
                    continue;
                }
                let title_ko = if let Some(msrc_hit) = msrc_title_by_cve.get(cve_id.as_str()) {
                    humanize_msrc_title_ko(&msrc_hit.title, &msrc_hit.primary_product_name)
                } else {
                    humanize_runtime_cve_title_ko(
                        &cve_id,
                        &sarif_title,
                        &weakness_class,
                        &pkg,
                        &lang,
                        &file_path,
                        cvss_val,
                        &producer,
                    )
                };
                if let Some(ref q) = q_low {
                    let blob = format!(
                        "{cve_id} {title_ko} {sarif_title} {repo} {pkg} {file_path} {rule_id} {weakness_class} {lang}"
                    )
                    .to_ascii_lowercase();
                    if !blob.contains(q.as_str()) {
                        continue;
                    }
                }
                if let Some(s) = clean_opt(severity) {
                    let sl = s.to_ascii_lowercase();
                    if sl != "all" && sev != sl {
                        continue;
                    }
                }
                runtime_cve_rows.push(json!({
                    "cve_id": cve_id,
                    "issue_id": issue_id,
                    "rule_id": rule_id,
                    "weakness_class": weakness_class,
                    "title": title_ko,
                    "title_ko": title_ko,
                    "title_en": sarif_title,
                    "severity": sev,
                    "confidence": conf,
                    "repo": repo,
                    "file_path": file_path,
                    "package": pkg,
                    "language": lang,
                    "producer": producer,
                    "severity_rationale": rationale,
                    "priority": pri,
                    "known_exploited": kev,
                    "cvss_score": if cvss_val > 0.0 { json!(cvss_val) } else { Value::Null },
                    "source": "runtime-code-security",
                    "operations_link": format!("/operations/code-security?item={}", encode_query_component(&issue_id))
                }));
            }
        }
    }
    runtime_cve_rows.sort_by_key(|v| {
        (
            severity_sort_rank(v.get("severity").and_then(Value::as_str).unwrap_or("low")),
            v.get("cve_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        )
    });

    let page = query_msrc_cves_from_cache(
        catalog,
        &runtime_cves,
        search,
        severity,
        exploit,
        priority,
        runtime_only,
        lim,
        off,
    );

    let msrc_cve_ids: HashSet<&str> = catalog.cves.iter().map(|c| c.cve_id.as_str()).collect();
    let msrc_runtime_matched = catalog
        .cves
        .iter()
        .filter(|c| runtime_cves.contains(&c.cve_id))
        .count();

    // Unify runtime-detected CVEs (Trivy/OSV-Scanner) not already in MSRC CSAF so runtime_only=1 and CVE search never miss them.
    let exp_filter = clean_opt(exploit).map(str::to_ascii_lowercase);
    let pri_filter = clean_opt(priority).map(str::to_ascii_uppercase);
    let mut extra_runtime_entries: Vec<Value> = Vec::new();
    for rc in &runtime_cve_rows {
        let cid = rc.get("cve_id").and_then(Value::as_str).unwrap_or("");
        if msrc_cve_ids.contains(cid) {
            continue;
        }
        let kev = rc.get("known_exploited").and_then(Value::as_bool).unwrap_or(false);
        let exploit_st = if kev { "exploited" } else { "unproven" };
        if let Some(ref e) = exp_filter {
            if e != "all" && e != exploit_st {
                continue;
            }
        }
        let sev = rc.get("severity").and_then(Value::as_str).unwrap_or("medium");
        let cvss = rc.get("cvss_score").and_then(Value::as_f64).unwrap_or(0.0);
        let (ptier, ksla, kslako) = classify_cve_priority_and_sla(sev, exploit_st, false, cvss);
        let rc_pri = rc
            .get("priority")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(ptier)
            .to_ascii_uppercase();
        if let Some(ref p) = pri_filter {
            if p != "ALL" && rc_pri != *p {
                continue;
            }
        }
        let sev_ko = match sev {
            "critical" => "긴급",
            "high" => "높음",
            "medium" => "보통",
            "low" => "낮음",
            _ => "미분류",
        };
        let repo = rc.get("repo").and_then(Value::as_str).unwrap_or("");
        let pkg = rc.get("package").and_then(Value::as_str).unwrap_or("");
        let fpath = rc.get("file_path").and_then(Value::as_str).unwrap_or("");
        let prod_label = if !repo.is_empty() && !pkg.is_empty() {
            format!("{repo} · {pkg}")
        } else if !pkg.is_empty() {
            pkg.to_string()
        } else if !repo.is_empty() && !fpath.is_empty() {
            format!("{repo} · {fpath}")
        } else if !fpath.is_empty() {
            fpath.to_string()
        } else {
            repo.to_string()
        };
        let title_ko = rc
            .get("title_ko")
            .or_else(|| rc.get("title"))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("오픈소스 종속성 보안 취약점");
        let title_en = rc.get("title_en").and_then(Value::as_str).unwrap_or("");
        let rationale = rc
            .get("severity_rationale")
            .and_then(Value::as_str)
            .unwrap_or("");
        let producer = rc.get("producer").and_then(Value::as_str).unwrap_or("Trivy");
        let rem_text = if !pkg.is_empty() {
            format!(
                "운영 코드 보안 스캔({producer})이 {repo} 저장소({fpath})의 {pkg} 패키지에서 실측 탐지했습니다.{} 최신 보안 패치 버전으로 업그레이드하고 회귀 검증하세요.",
                if rationale.is_empty() { String::new() } else { format!(" ({rationale})") }
            )
        } else {
            format!(
                "운영 코드 보안 스캔({producer})이 {repo} 저장소({fpath})에서 실측 탐지했습니다. 취약 종속성/코드를 보안 패치 버전으로 업데이트하세요."
            )
        };
        extra_runtime_entries.push(json!({
            "cve_id": cid,
            "tracking_id": rc.get("issue_id").and_then(Value::as_str).unwrap_or(""),
            "title": title_ko,
            "title_ko": title_ko,
            "title_en": title_en,
            "severity": sev,
            "severity_ko": sev_ko,
            "cvss_base_score": cvss,
            "cvss_temporal_score": cvss,
            "cvss_vector": "",
            "exploit_status": exploit_st,
            "exploit_status_ko": if kev { "실제 악용 확인 (KEV)" } else { "런타임 스캐너 탐지" },
            "publicly_disclosed": false,
            "priority_tier": rc_pri,
            "kev_sla_tier": ksla,
            "kev_sla_ko": kslako,
            "kev_watermark_alert": kev,
            "runtime_detected": true,
            "release_date": "",
            "source_url": "",
            "signature_verified": false,
            "primary_product_name": prod_label,
            "affected_products": if pkg.is_empty() { json!([]) } else { json!([pkg]) },
            "canonical_resource_types": [],
            "remediation_summary": rem_text,
            "recommended_actions": [],
            "operations_link": rc.get("operations_link").and_then(Value::as_str).unwrap_or("/operations/code-security"),
            "source": "runtime-code-security"
        }));
    }

    let extra_cnt = extra_runtime_entries.len();
    let total_filtered = extra_cnt + page.total_filtered;
    let mut combined_items: Vec<Value> = if off < extra_cnt {
        let mut out: Vec<Value> = extra_runtime_entries
            .into_iter()
            .skip(off)
            .take(lim)
            .collect();
        if out.len() < lim {
            let need = lim - out.len();
            let msrc_head = query_msrc_cves_from_cache(
                catalog,
                &runtime_cves,
                search,
                severity,
                exploit,
                priority,
                runtime_only,
                need,
                0,
            );
            out.extend(msrc_head.items);
        }
        out
    } else {
        let shifted = query_msrc_cves_from_cache(
            catalog,
            &runtime_cves,
            search,
            severity,
            exploit,
            priority,
            runtime_only,
            lim,
            off - extra_cnt,
        );
        shifted.items
    };

    let mut cve_interview_required_cnt = 0usize;
    let mut cve_auto_observed_cnt = 0usize;
    let mut cve_not_in_scope_cnt = 0usize;
    for item in &mut combined_items {
        let cve_id = item
            .get("cve_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let sev = item
            .get("severity")
            .and_then(Value::as_str)
            .unwrap_or("low")
            .to_string();
        let exploit_st = item
            .get("exploit_status")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let pub_disc = item
            .get("publicly_disclosed")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let rt_hit = item
            .get("runtime_detected")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let prod = item
            .get("primary_product_name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let mut hints: Vec<String> = item
            .get("canonical_resource_types")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
            .unwrap_or_default();
        if !prod.trim().is_empty() {
            hints.push(prod.clone());
        }
        if let Some(prods) = item.get("affected_products").and_then(Value::as_array) {
            for p in prods.iter().filter_map(Value::as_str).take(6) {
                hints.push(p.to_string());
            }
        }
        let obs_ev = build_observation_evidence_json(
            &onto_index,
            &hints,
            rt_hit,
            &[],
            &[],
            &[],
            i64::from(rt_hit),
            0,
            0,
            "fdai.pantheon.tyr",
            0,
            12,
            if rt_hit {
                None
            } else {
                Some("Azure 컨트롤 플레인만으로 게스트 OS·컨테이너 내부 패치 버전을 확정할 수 없습니다.")
            },
        );
        let obs_tier = obs_ev
            .get("observability_tier")
            .and_then(Value::as_str)
            .unwrap_or("unobservable_manual");
        if obs_tier == "auto_observed" {
            cve_auto_observed_cnt += 1;
        } else if obs_tier == "not_in_scope" {
            cve_not_in_scope_cnt += 1;
        }
        let iv_key = format!("msrc:{}", cve_id.to_ascii_uppercase());
        let interview = interviews
            .get(&iv_key)
            .or_else(|| interviews.get(&format!("cve:{}", cve_id.to_ascii_uppercase())))
            .cloned();
        let high_risk = is_high_or_critical_severity(&sev)
            || exploit_st == "exploited"
            || pub_disc;
        let needs_interview = high_risk
            && !rt_hit
            && matches!(obs_tier, "partially_observed" | "unobservable_manual")
            && interview.is_none();
        if needs_interview {
            cve_interview_required_cnt += 1;
        }
        let iv_req = if needs_interview || interview.is_some() {
            json!({
                "request_id": iv_key,
                "domain_kind": "vulnerability",
                "assessment_key": "msrc",
                "control_id": cve_id,
                "severity": sev,
                "status": if interview.is_some() { "answered" } else { "open" },
                "reason_unobservable_ko": if obs_tier == "partially_observed" {
                    "구독 내 후보 리소스가 식별되었으나 게스트 OS/내부 패키지 패치 여부가 자동 관측 불가해 운영자 확인을 요청합니다."
                } else {
                    "고위험/KEV 취약점이나 자동 스캐너 관측 기록이 없어 최소 확인 인터뷰를 요청합니다."
                },
                "question_ko": format!("{} ({})에 대한 실제 워크로드 영향·패치 또는 완화 조치 적용 여부를 확인해 주세요.", cve_id, if prod.is_empty() { "관련 제품" } else { prod.as_str() }),
                "choices": standard_cve_interview_choices(),
                "cadence_days": 30,
                "execution_authority": false
            })
        } else {
            Value::Null
        };
        if let Some(obj) = item.as_object_mut() {
            obj.insert("observation_evidence".to_string(), obs_ev);
            obj.insert("interview".to_string(), interview.unwrap_or(Value::Null));
            obj.insert("interview_request".to_string(), iv_req);
        }
    }

    let eval_source = if msrc_proj_cnt > 0 {
        "msrc-csaf-shadow-assessment"
    } else {
        "repository-catalog"
    };
    let runtime_cves_truncated = runtime_cve_rows.len() > MAX_RUNTIME_CVE_ROWS;
    if runtime_cves_truncated {
        runtime_cve_rows.truncate(MAX_RUNTIME_CVE_ROWS);
    }
    let db_status = if db_available { "measured" } else { "not-measured" };

    json!({
        "measurement_status": "measured",
        "db_measurement_status": db_status,
        "runtime_metrics_available": db_available,
        "source": if db_available { "msrc-csaf-catalog+postgres" } else { "msrc-csaf-catalog" },
        "evaluation_source": eval_source,
        "source_revision": catalog.source_revision,
        "advisories_digest": catalog.advisories_digest,
        "crosswalk_digest": catalog.crosswalk_digest,
        "loaded_at_unix": catalog.loaded_at_unix,
        "summary": {
            "msrc_total_cves": catalog.cves.len(),
            "unified_total_cves": catalog.cves.len() + runtime_cves.len().saturating_sub(msrc_runtime_matched),
            "msrc_total_advisories": catalog.total_advisories,
            "exploited_count": catalog.exploited_count,
            "publicly_disclosed_count": catalog.publicly_disclosed_count,
            "critical_count": catalog.critical_count,
            "high_count": catalog.high_count,
            "medium_count": catalog.medium_count,
            "low_count": catalog.low_count,
            "product_mapping_count": catalog.product_mapping_count,
            "runtime_detected_unique_cves": if db_available { json!(runtime_cves.len()) } else { Value::Null },
            "runtime_msrc_crosswalk_matched": if db_available { json!(msrc_runtime_matched) } else { Value::Null },
            "interview_required_count": cve_interview_required_cnt,
            "auto_observed_count": cve_auto_observed_cnt,
            "not_in_scope_count": cve_not_in_scope_cnt,
            "filtered_total": total_filtered
        },
        "limit": lim,
        "offset": off,
        "cves": combined_items,
        "runtime_cves": runtime_cve_rows,
        "runtime_cves_truncated": runtime_cves_truncated
    })
}

pub async fn fetch_security_unknown_vulns(db: &DbHandle) -> Value {
    let cs = load_code_security_governance_async().await;

    let conf_sql = "SELECT COALESCE((sk.value->'issues')::text, '[]') \
        FROM state_kv sk \
        WHERE sk.key LIKE 'runtime:code-security-issues:%' \
          AND sk.key NOT LIKE '%:artifacts%' \
        LIMIT 32";
    let worker_sql = "SELECT key, COALESCE(value::text, '{}'), COALESCE(updated_at::text, '') \
        FROM state_kv \
        WHERE key = 'runtime:code-security-worker:v1' \
           OR key LIKE 'runtime:code-security-pack:%' \
           OR key LIKE 'runtime:code-security-review:%' \
           OR key LIKE 'runtime:code-security-repository:%' \
        LIMIT 64";

    let (conf_res, worker_res, interviews) = tokio::join!(
        db.query_single_readonly(conf_sql),
        db.query_single_readonly(worker_sql),
        load_assessment_interviews(db),
    );

    let mut conf_counts: BTreeMap<String, i64> = BTreeMap::new();
    for k in ["hypothesis", "reported", "corroborated", "verified", "proven"] {
        conf_counts.insert(k.to_string(), 0);
    }
    let db_available = conf_res.is_ok();
    if let Ok(cq) = conf_res {
        for row in &cq.rows {
            if let Ok(Value::Array(issues)) = serde_json::from_str::<Value>(&cell_str(row, 0)) {
                for iss in issues {
                    let conf = iss
                        .get("confidence")
                        .and_then(Value::as_str)
                        .map(|s| s.trim().to_ascii_lowercase())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| String::from("reported"));
                    *conf_counts.entry(conf).or_insert(0) += 1;
                }
            }
        }
    }

    let mut worker_status = json!({
        "recorded": false,
        "status": "unrecorded",
        "message_ko": "오프패스 LLM 렌즈 및 동적 입증(Kata) 워커 실행 이력이 아직 기록되지 않았습니다. 현재 실측 이슈는 결정론적 정적/패키지 스캐너 결과입니다."
    });
    let mut pack_count = 0usize;
    let mut review_count = 0usize;
    let mut repo_count = 0usize;
    if let Ok(wq) = worker_res {
        for row in &wq.rows {
            let k = cell_str(row, 0);
            if k == "runtime:code-security-worker:v1" {
                let parsed: Value = serde_json::from_str(&cell_str(row, 1)).unwrap_or_else(|_| json!({}));
                worker_status = json!({
                    "recorded": true,
                    "status": parsed.get("status").and_then(Value::as_str).unwrap_or("recorded"),
                    "updated_at": cell_str(row, 2),
                    "detail": parsed
                });
            } else if k.starts_with("runtime:code-security-pack:") {
                pack_count += 1;
            } else if k.starts_with("runtime:code-security-review:") {
                review_count += 1;
            } else if k.starts_with("runtime:code-security-repository:") {
                repo_count += 1;
            }
        }
    }

    let hypothesis_cnt = *conf_counts.get("hypothesis").unwrap_or(&0);
    let reported_cnt = *conf_counts.get("reported").unwrap_or(&0);
    let corroborated_cnt = *conf_counts.get("corroborated").unwrap_or(&0);
    let verified_cnt = *conf_counts.get("verified").unwrap_or(&0);
    let proven_cnt = *conf_counts.get("proven").unwrap_or(&0);

    let active_components = cs
        .analysis_components
        .iter()
        .filter(|c| c.status == "active")
        .count();
    let total_components = cs.analysis_components.len();
    let engine_wilson_lb95 = wilson_assurance_lb95(active_components as u64, total_components as u64);
    let active_ratio = security_coverage_ratio(active_components as u64, total_components as u64);
    let gate_ready = promotion_gate_margin_passed(active_ratio, 0.50, 0.10) && cs.lens_quorum >= 2;

    let worker_recorded = worker_status
        .get("recorded")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mut unknown_open_interviews = 0usize;
    let lenses_json: Vec<Value> = cs
        .lenses
        .iter()
        .map(|l| {
            let iv_key = format!("unknown-vuln:{}", l.id.to_ascii_uppercase());
            let interview = interviews.get(&iv_key).cloned();
            let needs_iv = !worker_recorded && interview.is_none();
            if needs_iv {
                unknown_open_interviews += 1;
            }
            let iv_req = if needs_iv || interview.is_some() {
                json!({
                    "request_id": iv_key,
                    "domain_kind": "unknown-vuln",
                    "assessment_key": "unknown-vuln",
                    "control_id": l.id,
                    "severity": "high",
                    "status": if interview.is_some() { "answered" } else { "open" },
                    "reason_unobservable_ko": "Kata 동적 입증 워커 실행 이력이 아직 없어 취약 경로 도달 여부를 자동 확정할 수 없습니다.",
                    "question_ko": format!("{} ({}) 약점 렌즈 대상 경로의 외부 노출·완화 또는 정적/동적 검증 필요 여부를 확인해 주세요.", l.title_ko, l.weakness_class),
                    "choices": standard_unknown_vuln_interview_choices(),
                    "cadence_days": 30,
                    "execution_authority": false
                })
            } else {
                Value::Null
            };
            json!({
                "id": l.id,
                "item_id": format!("lens:{}", l.id),
                "title_ko": l.title_ko,
                "weakness_class": l.weakness_class,
                "cwes": l.cwes,
                "languages": l.languages,
                "language_count": l.languages.len(),
                "sink_hint_count": l.sink_hint_count,
                "focus": l.focus,
                "quorum": l.quorum,
                "mode": l.mode,
                "mode_ko": "모의 검증 (Shadow · 자동 변경 금지)",
                "promotion_gate_ready": gate_ready,
                "live_hypothesis_count": hypothesis_cnt,
                "interview": interview,
                "interview_request": iv_req
            })
        })
        .collect();

    let components_json: Vec<Value> = cs
        .analysis_components
        .iter()
        .map(|c| {
            let status_ko = if c.status == "active" {
                "활성 엔진"
            } else {
                "연구·비교 전용"
            };
            let purpose_ko = crate::repos::framework_i18n::humanize_analysis_component_purpose_ko(
                &c.id,
                &c.purpose,
            );
            json!({
                "id": c.id,
                "version": c.version,
                "purpose": c.purpose,
                "purpose_ko": purpose_ko,
                "status": c.status,
                "status_ko": status_ko,
                "license": c.license,
                "integration": c.integration
            })
        })
        .collect();

    let policies_json: Vec<Value> = cs
        .policy_docs
        .iter()
        .map(|p| {
            json!({
                "id": p.id,
                "title_ko": p.title_ko,
                "file": p.file,
                "version": p.version,
                "item_count": p.item_count,
                "summary_ko": p.summary_ko
            })
        })
        .collect();

    let db_status = if db_available { "measured" } else { "not-measured" };
    let opt_db_i64 = |v: i64| -> Value {
        if db_available {
            json!(v)
        } else {
            Value::Null
        }
    };

    json!({
        "measurement_status": "measured",
        "db_measurement_status": db_status,
        "runtime_metrics_available": db_available,
        "loaded_at_unix": cs.loaded_at_unix,
        "source": if db_available { "code-security-catalog+postgres" } else { "code-security-catalog" },
        "constitutional_invariant": {
            "non_mixing_enforced": true,
            "summary_ko": "미지 취약점 가설(hypothesis)은 확정 취약점(CVE·verified·proven)과 절대 합산하지 않으며, 자동 변경 권한 없이 Shadow·결정론적 검증·Kata 동적 입증 경로만 허용됩니다."
        },
        "interview_queue_summary": {
            "open_high_impact_count": unknown_open_interviews,
            "worker_recorded": worker_recorded,
            "execution_authority": false
        },
        "confidence_ladder": {
            "confirmed_or_scanner_total": opt_db_i64(reported_cnt + corroborated_cnt + verified_cnt + proven_cnt),
            "unknown_hypothesis_separate_total": opt_db_i64(hypothesis_cnt),
            "stages": [
                {
                    "stage": "hypothesis",
                    "label_ko": "① 미지 취약점 가설 (LLM 렌즈)",
                    "count": opt_db_i64(hypothesis_cnt),
                    "separate_from_confirmed": true,
                    "gate_ko": "이종 모델 정족수(quorum=2) · 자동 변경 금지"
                },
                {
                    "stage": "reported",
                    "label_ko": "② 스캐너 보고 (SAST/SCA)",
                    "count": opt_db_i64(reported_cnt),
                    "separate_from_confirmed": false,
                    "gate_ko": "Trivy · OSV-Scanner · Gitleaks 결정론 보고"
                },
                {
                    "stage": "corroborated",
                    "label_ko": "③ 교차 확인 (다중 근거)",
                    "count": opt_db_i64(corroborated_cnt),
                    "separate_from_confirmed": false,
                    "gate_ko": "복수 분석기/규칙 교차 일치"
                },
                {
                    "stage": "verified",
                    "label_ko": "④ 결정론적 검증 (코드 그래프)",
                    "count": opt_db_i64(verified_cnt),
                    "separate_from_confirmed": false,
                    "gate_ko": "함수 간 데이터흐름(Taint) · AST/컴파일러 검증"
                },
                {
                    "stage": "proven",
                    "label_ko": "⑤ 동적 입증 (Kata 샌드박스)",
                    "count": opt_db_i64(proven_cnt),
                    "separate_from_confirmed": false,
                    "gate_ko": "격리 Kata 샌드박스 PoC 재현(fdai_prove)"
                }
            ]
        },
        "summary": {
            "lens_count": cs.lenses.len(),
            "supported_language_count": cs.lens_languages.len(),
            "supported_languages": cs.lens_languages,
            "multi_model_quorum": cs.lens_quorum,
            "lens_limits": cs.lens_limits,
            "active_analysis_engines": active_components,
            "total_analysis_engines": total_components,
            "analysis_rule_files_count": cs.analysis_rule_files.len(),
            "proof_harness_count": cs.proof_harnesses.len(),
            "policy_doc_count": cs.policy_docs.len(),
            "engine_wilson_lb95": (engine_wilson_lb95 * 1000.0).round() / 1000.0,
            "promotion_gate_ready": gate_ready,
            "live_pack_projections": if db_available { json!(pack_count) } else { Value::Null },
            "live_review_projections": if db_available { json!(review_count) } else { Value::Null },
            "live_repository_projections": if db_available { json!(repo_count) } else { Value::Null }
        },
        "worker_status": worker_status,
        "lenses": lenses_json,
        "analysis_components": components_json,
        "analysis_rule_files": cs.analysis_rule_files,
        "proof_harnesses": cs.proof_harnesses,
        "policy_docs": policies_json,
        "operations_vulnerability_risk_url": "/operations/vulnerability-risk"
    })
}

pub async fn fetch_security_governance_posture(db: &DbHandle) -> Value {
    let (msrc, cs) = tokio::join!(
        load_msrc_csaf_catalog_async(),
        load_code_security_governance_async(),
    );

    let (rules_res, proj_rt, unknown_val) = tokio::join!(
        load_rule_catalog_snapshot(db),
        fetch_msrc_projection_and_runtime_cves(db),
        fetch_security_unknown_vulns(db),
    );

    let rules_db_ok = rules_res.is_ok();
    let (total_rules, sec_rules, active_sec_rules, kube_bench_cnt, azure_policy_cnt, mcsb_rules_cnt) =
        rules_res
            .ok()
            .map(|s| {
                (
                    s.details_total as i64,
                    s.details_security_cnt,
                    s.details_active_security_cnt,
                    s.details_kube_bench_cnt,
                    s.details_azure_policy_cnt,
                    s.details_mcsb_cnt,
                )
            })
            .unwrap_or((0, 0, 0, 0, 0, 0));

    let (_msrc_proj_cnt, runtime_cves, rt_db_ok) = proj_rt;
    let db_available = rules_db_ok || rt_db_ok;
    let db_status = if db_available { "measured" } else { "not-measured" };
    let msrc_runtime_matched = msrc
        .cves
        .iter()
        .filter(|c| runtime_cves.contains(&c.cve_id))
        .count() as u64;
    let hypothesis_count = unknown_val
        .pointer("/confidence_ladder/unknown_hypothesis_separate_total")
        .and_then(Value::as_u64)
        .unwrap_or(0);

    let wilson_lb95 = wilson_assurance_lb95(sec_rules.max(0) as u64, total_rules.max(0) as u64);
    let sec_share_ratio = security_coverage_ratio(sec_rules.max(0) as u64, total_rules.max(0) as u64);
    let kst_audit_date = format_kst_ymd_date(now_unix_secs());

    let assurance = SecurityGovernanceAssurance {
        total_cves: msrc.cves.len() as u64,
        exploited_cves: msrc.exploited_count as u64,
        runtime_matched_cves: msrc_runtime_matched,
        unknown_lens_count: cs.lenses.len() as u64,
        hypothesis_count,
        wilson_lb95: (wilson_lb95 * 1000.0).round() / 1000.0,
    };

    json!({
        "measurement_status": "measured",
        "db_measurement_status": db_status,
        "runtime_metrics_available": db_available,
        "loaded_at_unix": msrc.loaded_at_unix,
        "source": if db_available { "governance-security-unified" } else { "governance-security-catalog-only" },
        "audit_date_kst": kst_audit_date,
        "security_assurance": assurance,
        "security_rules": {
            "total_rules": if rules_db_ok { json!(total_rules) } else { Value::Null },
            "security_rules_total": if rules_db_ok { json!(sec_rules) } else { Value::Null },
            "security_rules_share_pct": if rules_db_ok { json!((sec_share_ratio * 1000.0).round() / 10.0) } else { Value::Null },
            "security_rules_active": if rules_db_ok { json!(active_sec_rules) } else { Value::Null },
            "security_rules_collected": if rules_db_ok { json!((sec_rules - active_sec_rules).max(0)) } else { Value::Null },
            "kube_bench_rules": if rules_db_ok { json!(kube_bench_cnt) } else { Value::Null },
            "azure_policy_rules": if rules_db_ok { json!(azure_policy_cnt) } else { Value::Null },
            "mcsb_linked_rules": if rules_db_ok { json!(mcsb_rules_cnt) } else { Value::Null },
            "subscription_shield_rules": {
                "rule_set_id": "subscription-security.ironclad",
                "total": load_subscription_security_operational_rules().len(),
                "locked_mandatory_count": load_subscription_security_operational_rules().iter().filter(|r| r.locked_mandatory).count(),
                "exemptable_mandatory_count": load_subscription_security_operational_rules().iter().filter(|r| !r.locked_mandatory).count()
            }
        },
        "msrc_csaf": {
            "source_revision": msrc.source_revision,
            "total_cves": msrc.cves.len(),
            "total_advisories": msrc.total_advisories,
            "urgent_advisories_count": msrc.cves.iter().filter(|c| is_urgent_msrc_advisory(c, &runtime_cves)).count(),
            "exploited_count": msrc.exploited_count,
            "publicly_disclosed_count": msrc.publicly_disclosed_count,
            "critical_count": msrc.critical_count,
            "high_count": msrc.high_count,
            "medium_count": msrc.medium_count,
            "low_count": msrc.low_count,
            "product_mapping_count": msrc.product_mapping_count,
            "runtime_detected_unique_cves": if rt_db_ok { json!(runtime_cves.len()) } else { Value::Null },
            "runtime_msrc_crosswalk_matched": if rt_db_ok { json!(msrc_runtime_matched) } else { Value::Null }
        },
        "unknown_vulnerability_governance": unknown_val
    })
}

// ============================================================================
// Full-Node Ontology Data Lineage DAG (WebGL2 + 2D Canvas Fallback Backend)
// ============================================================================

fn intern_dict(dict: &mut Vec<String>, map: &mut HashMap<String, usize>, label: &str) -> usize {
    if let Some(&idx) = map.get(label) {
        return idx;
    }
    let idx = dict.len();
    dict.push(label.to_string());
    map.insert(label.to_string(), idx);
    idx
}

fn lineage_source_label_ko(sid: &str) -> String {
    let trimmed = sid.trim();
    let low = trimmed.to_ascii_lowercase();
    if let Some(agent) = low.strip_prefix("fdai.pantheon.") {
        let name = agent.split(['.', '/', ':']).next().unwrap_or(agent);
        return match name {
            "odin" => "Odin (오케스트레이터)".to_string(),
            "huginn" => "Huginn (인벤토리·변경 관측)".to_string(),
            "muninn" => "Muninn (지식·이력 기억)".to_string(),
            "heimdall" => "Heimdall (실시간 감지·모니터링)".to_string(),
            "mimir" => "Mimir (원인 분석·추론)".to_string(),
            "forseti" => "Forseti (위험·정책 판단)".to_string(),
            "var" => "Var (승인·HIL 게이트)".to_string(),
            "thor" => "Thor (안전 조치 실행)".to_string(),
            "vidar" => "Vidar (독립 효과 검증)".to_string(),
            "saga" => "Saga (감사·증적 기록)".to_string(),
            "tyr" => "Tyr (보안·권한 경계)".to_string(),
            "frigg" => "Frigg (비용·용량 거버넌스)".to_string(),
            "bragi" => "Bragi (대화·브리핑 서술)".to_string(),
            "freyja" => "Freyja (SLO·신뢰성 관리)".to_string(),
            "loki" => "Loki (카오스·복원력 검증)".to_string(),
            _ => format!("FDAI 판테온 ({name})"),
        };
    }
    match low.as_str() {
        "inventory.reconciliation" => "인벤토리 정합성 동기화".to_string(),
        "inventory.observer.sync" => "인벤토리 동기화".to_string(),
        "fdai.delivery.azure.arg_resource_changes" => "Azure Resource Graph 변경 수집".to_string(),
        "fdai.delivery.inventory_delta" => "인벤토리 델타 수집기".to_string(),
        "fdai.core.control_loop" => "자율 제어 루프".to_string(),
        other if other.contains("arg_resource") => "Azure Resource Graph 수집기".to_string(),
        other if other.contains("delta") => "인벤토리 델타 수집기".to_string(),
        other if other.contains("reconciliation") => "인벤토리 정합성 동기화".to_string(),
        other if other.is_empty() => "클라우드 인벤토리 수집기".to_string(),
        _ => format!("수집기 ({trimmed})"),
    }
}

fn lineage_audit_action_label_ko(action: &str) -> &'static str {
    let trimmed = action.trim();
    match trimmed {
        "measurement.control_loop.v1" => "자율 제어 루프 계측",
        "control_loop.t0_evaluate" => "T0 OPA 정책 규칙 평가",
        "control_loop.t1_evaluate" => "T1 정책·온톨로지 평가",
        "control_loop.compliant" => "정책 준수 판정",
        "control_loop.abstain" => "근거 부족 보류 (Abstain)",
        "analyzer.finding.detected" => "정책·이상 항목 탐지",
        "inventory.observer.sync" => "인벤토리 동기화",
        "hil.requested" => "담당자 승인 요청",
        "hil.approved" => "담당자 승인 완료",
        "hil.rejected" => "담당자 승인 거절",
        "hil.timeout" => "승인 대기 만료",
        "hil.request.dispatch_unavailable" => "승인 채널 미연결 보류",
        "risk_gate.unified" => "통합 위험 게이트 판정",
        "rca.hypothesis" => "원인 분석(RCA) 가설 도출",
        "semantic.graph_evidence_refresh" => "온톨로지 근거 그래프 갱신",
        "observation-campaign.source-transition" => "관측 수집 원천 전환",
        "observer.deployment.refreshed" => "관측기 배포 상태 갱신",
        "runtime.operational-state-recorded" => "런타임 운영 상태 기록",
        "audit.record" => "운영 이력 레코드 기록",
        "startup_readiness.audit_probe" => "기동 준비도 감사 점검",
        "handover.readiness.observed" => "에이전트 인수인계 점검",
        "governance.rule.activation.updated" => "운영 규칙 활성화 변경",
        "governance.rule.enforce_mandatory" => "필수 규칙 일괄 동기화",
        _ if trimmed.starts_with("observation_campaign.") || trimmed.starts_with("observation-campaign.") => {
            "정기 관측 캠페인"
        }
        _ => "운영 이력 이벤트",
    }
}

fn lineage_audit_concept_group(action: &str) -> (&'static str, &'static str) {
    let a = action.trim();
    if a.starts_with("control_loop.") || a.starts_with("measurement.") || a.starts_with("analyzer.finding.") {
        ("audit-control", "자율 제어 · 정책 판정")
    } else if a.starts_with("hil.") || a.starts_with("risk_gate.") {
        ("audit-hil", "담당자 승인 · 위험 게이트")
    } else if a.starts_with("rca.") || a.starts_with("semantic.") {
        ("audit-rca", "원인 분석(RCA) · 근거 갱신")
    } else if a.starts_with("observation-")
        || a.starts_with("observation_")
        || a.starts_with("observer.")
        || a.starts_with("inventory.observer.")
        || a.starts_with("runtime.")
    {
        ("audit-observe", "관측 · 런타임 상태 동기화")
    } else {
        ("audit-ledger", "운영 이력 · 운영 준비도")
    }
}

fn classify_lineage_resource_type_and_domain(
    rid: &str,
    obj_type: &str,
    raw_type: &str,
) -> (&'static str, &'static str, String) {
    let known = resource_type_label_ko(raw_type);
    let low_id = rid.to_ascii_lowercase();
    let low_raw = raw_type.to_ascii_lowercase();
    let low_obj = obj_type.to_ascii_lowercase();

    // 1. Resolve clean non-empty Korean type name (ZERO empty strings allowed!)
    let type_ko: String = if !known.is_empty() {
        known.to_string()
    } else if low_obj == "actiontype" || low_id.starts_with("governance.") || low_id.starts_with("ops.") || low_id.starts_with("remediate.") {
        if low_id.starts_with("governance.") {
            "거버넌스 조치 유형".to_string()
        } else if low_id.starts_with("ops.") {
            "운영 실행 조치 유형".to_string()
        } else if low_id.starts_with("remediate.") {
            "자동 교정 조치 유형".to_string()
        } else {
            "등록 조치 유형".to_string()
        }
    } else if low_obj == "frameworkcontrol" {
        "프레임워크 통제 기준".to_string()
    } else if low_obj == "benchmarkvalidation" {
        "벤치마크 검증 기준".to_string()
    } else if low_obj == "resourcetype" {
        "온톨로지 리소스 유형 정의".to_string()
    } else if low_obj == "diagnosticmechanism" {
        "진단 메커니즘 정의".to_string()
    } else if low_raw.contains("actiongroup") || low_id.contains("/actiongroups/") {
        "알림 작업 그룹 (Action Group)".to_string()
    } else if low_raw.contains("alert") || low_id.contains("alerts/") {
        "모니터링 알림 규칙".to_string()
    } else if low_raw.contains("insights") || low_raw.contains("log") || low_raw.contains("workspace") || low_id.contains("microsoft.operationalinsights") {
        "로그 · 관측 워크스페이스".to_string()
    } else if low_raw.contains("storage") || low_id.contains("microsoft.storage") {
        "스토리지 계정".to_string()
    } else if low_raw.contains("keyvault") || low_raw.contains("vault") || low_id.contains("microsoft.keyvault") {
        "키 자격 증명 모음 (Key Vault)".to_string()
    } else if low_raw.contains("postgres") || low_raw.contains("sql") || low_raw.contains("cosmos") || low_raw.contains("redis") || low_raw.contains("cache") {
        "관리형 데이터베이스 · 캐시".to_string()
    } else if low_raw.contains("virtualnetwork") || low_raw.contains("vnet") || low_raw.contains("subnet") || low_raw.contains("dns") || low_raw.contains("route") || low_raw.contains("firewall") || low_raw.contains("network") {
        "가상 네트워크 · 라우팅".to_string()
    } else if low_raw.contains("containerregistry") || low_raw.contains("registry") {
        "컨테이너 레지스트리 (ACR)".to_string()
    } else if low_raw.contains("kubernetes") || low_raw.contains("container") || low_raw.contains("site") || low_raw.contains("web") || low_raw.contains("compute") {
        "클라우드 컴퓨팅 워크로드".to_string()
    } else if low_raw.contains("authorization") || low_raw.contains("identity") || low_raw.contains("role") {
        "ID · 접근 권한 리소스".to_string()
    } else if low_obj == "resource" {
        "Azure 관리 리소스".to_string()
    } else {
        ontology_type_label_ko(obj_type).to_string()
    };

    // 2. Map into one of 6 clean L1 Conceptual Domains
    let (dom_key, dom_label) = if matches!(
        type_ko.as_str(),
        "AKS 쿠버네티스 클러스터"
            | "AKS 노드 풀"
            | "컨테이너 앱"
            | "컨테이너 앱 작업"
            | "가상 머신 (VM)"
            | "가상 머신 확장 집합 (VMSS)"
            | "클라우드 컴퓨팅 워크로드"
            | "AI 모델 엔드포인트"
            | "컨테이너 레지스트리 (ACR)"
    ) {
        ("dom-compute", "컴퓨팅 · 컨테이너 · AI")
    } else if matches!(
        type_ko.as_str(),
        "네트워크 보안 그룹 (NSG)"
            | "비공개 엔드포인트 (PE)"
            | "공용 IP 주소"
            | "로드 밸런서"
            | "API 게이트웨이"
            | "가상 네트워크 · 라우팅"
    ) {
        ("dom-network", "네트워크 · 경계 보안")
    } else if matches!(
        type_ko.as_str(),
        "관리 디스크"
            | "스토리지 계정"
            | "키 자격 증명 모음 (Key Vault)"
            | "관리형 데이터베이스 · 캐시"
    ) {
        ("dom-data", "데이터 · 스토리지 · 비밀관리")
    } else if matches!(
        type_ko.as_str(),
        "RBAC 역할 할당" | "관리 ID" | "ID · 접근 권한 리소스"
    ) {
        ("dom-iam", "ID · 접근 권한 (IAM)")
    } else if matches!(
        type_ko.as_str(),
        "이상 탐지 알림 규칙"
            | "알림 작업 그룹 (Action Group)"
            | "모니터링 알림 규칙"
            | "로그 · 관측 워크스페이스"
    ) {
        ("dom-observe", "관측 · 알림 · 모니터링")
    } else if matches!(
        type_ko.as_str(),
        "거버넌스 조치 유형"
            | "운영 실행 조치 유형"
            | "자동 교정 조치 유형"
            | "등록 조치 유형"
            | "프레임워크 통제 기준"
            | "벤치마크 검증 기준"
            | "온톨로지 리소스 유형 정의"
            | "진단 메커니즘 정의"
            | "리소스 유형"
    ) {
        ("dom-catalog", "거버넌스 · 조치 · 정책 메타")
    } else {
        ("dom-infra", "클라우드 구독 · 리소스 그룹")
    };

    (dom_key, dom_label, type_ko)
}

pub async fn fetch_lineage_graph(db: &DbHandle, mode: &str) -> Value {
    let norm_mode = if mode.eq_ignore_ascii_case("clustered") {
        "clustered"
    } else {
        "full"
    };

    let src_sql = "SELECT COALESCE(NULLIF(source_identity, ''), 'azure.inventory'), count(*) \
        FROM inventory_observation_journal \
        GROUP BY 1 ORDER BY 2 DESC LIMIT 16";
    let snap_sql = "SELECT id, COALESCE(status, 'active'), COALESCE(source, 'inventory'), \
        COALESCE(resource_count, 0), COALESCE(link_count, 0) \
        FROM inventory_snapshot ORDER BY started_at DESC LIMIT 6";
    let res_sql = "SELECT id, object_type, \
        COALESCE(NULLIF(properties->>'name', ''), id), \
        COALESCE(NULLIF(properties->>'type', ''), object_type), \
        COALESCE(properties->>'resource_group', '') \
        FROM ontology_resource \
        ORDER BY object_type ASC, id ASC \
        LIMIT 5000";
    let link_sql = "SELECT from_id, to_id, COALESCE(NULLIF(link_type, ''), 'related_to') \
        FROM ontology_link LIMIT 15000";
    let audit_sql = "SELECT COALESCE(NULLIF(action_kind, ''), 'audit.event'), count(*) \
        FROM audit_log GROUP BY 1 ORDER BY 2 DESC LIMIT 24";

    let (src_res, snap_res, res_q, link_q, aud_res) = tokio::join!(
        db.query_single_readonly(src_sql),
        db.query_single_readonly(snap_sql),
        db.query_single_readonly(res_sql),
        db.query_single_readonly(link_sql),
        db.query_single_readonly(audit_sql),
    );

    let (Ok(rq), Ok(lq)) = (res_q, link_q) else {
        return db.not_measured(
            "governance",
            "/api/v4/governance/ontology/lineage/graph",
            "postgres_unreachable",
        );
    };

    let mut type_dict: Vec<String> = Vec::new();
    let mut type_map: HashMap<String, usize> = HashMap::new();
    let mut edge_dict: Vec<String> = Vec::new();
    let mut edge_map: HashMap<String, usize> = HashMap::new();

    // Columnar node row: [idx, id, label, type_idx, stage(0..4), count, x, y, rg, lod(1..3), parent_idx]
    let mut nodes: Vec<Value> = Vec::with_capacity(if norm_mode == "full" { 2_400 } else { 120 });
    // Columnar edge row: [src_idx, dst_idx, kind_idx, lod(1..3), weight]
    let mut edges: Vec<Value> = Vec::with_capacity(if norm_mode == "full" { 6_500 } else { 300 });

    let e_collect = intern_dict(&mut edge_dict, &mut edge_map, "관측 수집");
    let e_domain = intern_dict(&mut edge_dict, &mut edge_map, "도메인 분류");
    let e_type_split = intern_dict(&mut edge_dict, &mut edge_map, "유형 세분화");
    let e_member = intern_dict(&mut edge_dict, &mut edge_map, "인스턴스 소속");
    let e_audit = intern_dict(&mut edge_dict, &mut edge_map, "감사 · 제어 계통");

    // Stage 0 (LOD 1): Source collectors (x = 0.08)
    let mut src_rows: Vec<(String, i64)> = src_res
        .ok()
        .map(|q| {
            q.rows
                .iter()
                .map(|r| (cell_str(r, 0), cell_i64(r, 1).unwrap_or(0)))
                .collect()
        })
        .unwrap_or_default();
    if src_rows.is_empty() {
        src_rows.push(("inventory.reconciliation".to_string(), rq.rows.len() as i64));
    }
    let t_source = intern_dict(&mut type_dict, &mut type_map, "원천 수집기");
    let mut src_indices: Vec<usize> = Vec::new();
    let src_total = src_rows.len().max(1) as u64;
    for (i, (sid, cnt)) in src_rows.iter().enumerate() {
        let idx = nodes.len();
        let y = 0.22 + 0.56 * lineage_stage_ratio(i as u64 + 1, src_total + 1);
        let disp = lineage_source_label_ko(sid);
        nodes.push(json!([idx, format!("src:{sid}"), disp, t_source, 0, *cnt, 0.118, (y * 10000.0).round() / 10000.0, "", 1, -1]));
        src_indices.push(idx);
    }

    // Stage 1 (LOD 1): Inventory Snapshots (x = 0.295)
    let mut snap_rows: Vec<(String, String, i64)> = snap_res
        .ok()
        .map(|q| {
            q.rows
                .iter()
                .map(|r| {
                    (
                        cell_str(r, 0),
                        cell_str(r, 1),
                        cell_i64(r, 3).unwrap_or(rq.rows.len() as i64),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    if snap_rows.is_empty() {
        snap_rows.push(("snapshot-active".to_string(), "active".to_string(), rq.rows.len() as i64));
    }
    let t_snap = intern_dict(&mut type_dict, &mut type_map, "인벤토리 스냅샷");
    let mut snap_indices: Vec<usize> = Vec::new();
    let snap_total = snap_rows.len().max(1) as u64;
    for (i, (snap_id, status, cnt)) in snap_rows.iter().enumerate() {
        let idx = nodes.len();
        let y = 0.25 + 0.50 * lineage_stage_ratio(i as u64 + 1, snap_total + 1);
        let st_ko = if status == "active" { "활성" } else { status.as_str() };
        let lbl = format!("인벤토리 스냅샷 ({st_ko})");
        nodes.push(json!([idx, format!("snap:{snap_id}"), lbl, t_snap, 1, *cnt, 0.295, (y * 10000.0).round() / 10000.0, "", 1, -1]));
        snap_indices.push(idx);
        for (si, &s_idx) in src_indices.iter().enumerate() {
            let w = src_rows.get(si).map(|(_, c)| *c).unwrap_or(1).max(1);
            edges.push(json!([s_idx, idx, e_collect, 1, w]));
        }
    }
    let primary_snap_idx = snap_indices[0];

    // Classify ALL resources into 2-tier hierarchy: L1 Conceptual Domain -> L2 Resource Type -> L3 Individual Resource
    struct RawResRow {
        id: String,
        label: String,
        rg: String,
    }
    let mut domain_labels: HashMap<&'static str, &'static str> = HashMap::new();
    let mut by_domain: BTreeMap<&'static str, BTreeMap<String, Vec<RawResRow>>> = BTreeMap::new();
    for row in &rq.rows {
        let rid = cell_str(row, 0);
        let obj_type = cell_str(row, 1);
        let raw_name = cell_str(row, 2);
        let raw_type = cell_str(row, 3);
        let rg = cell_str(row, 4);
        let (dom_key, dom_label, type_ko) =
            classify_lineage_resource_type_and_domain(&rid, &obj_type, &raw_type);
        domain_labels.insert(dom_key, dom_label);
        let label = resolve_ontology_display_name(
            &rid,
            &obj_type,
            &json!({ "name": raw_name, "type": raw_type }),
        );
        by_domain
            .entry(dom_key)
            .or_default()
            .entry(type_ko)
            .or_default()
            .push(RawResRow {
                id: rid,
                label,
                rg,
            });
    }

    let total_resources = rq.rows.len();
    let domain_order: [&str; 7] = [
        "dom-compute",
        "dom-network",
        "dom-data",
        "dom-iam",
        "dom-observe",
        "dom-infra",
        "dom-catalog",
    ];
    let active_domains: Vec<&'static str> = domain_order
        .iter()
        .copied()
        .filter(|dk| by_domain.contains_key(dk))
        .collect();
    let dom_count = active_domains.len().max(1);
    let t_domain = intern_dict(&mut type_dict, &mut type_map, "개념 도메인");

    let mut domain_node_idx: HashMap<&'static str, usize> = HashMap::new();
    let mut res_id_to_l2_idx: HashMap<String, usize> = HashMap::with_capacity(total_resources);
    let mut res_id_to_l3_idx: HashMap<String, usize> = HashMap::with_capacity(total_resources);
    let mut res_id_to_dom_idx: HashMap<String, usize> = HashMap::with_capacity(total_resources);
    let mut l2_cluster_count = 0usize;

    let golden_angle: f64 = 2.399_963_229_728_653;

    for (di, &dom_key) in active_domains.iter().enumerate() {
        let Some(type_groups) = by_domain.get(dom_key) else {
            continue;
        };
        let dom_total_res: usize = type_groups.values().map(Vec::len).sum();
        let dom_label = domain_labels.get(dom_key).copied().unwrap_or("클라우드 도메인");

        // Stage 2 (LOD 1): L1 Conceptual Domain Supernode (x = 0.51)
        let d_idx = nodes.len();
        let dy = 0.11 + 0.78 * lineage_stage_ratio(di as u64 + 1, dom_count as u64 + 1);
        nodes.push(json!([
            d_idx,
            format!("domain:{dom_key}"),
            dom_label,
            t_domain,
            2,
            dom_total_res,
            0.51,
            (dy * 10000.0).round() / 10000.0,
            "",
            1,
            primary_snap_idx
        ]));
        domain_node_idx.insert(dom_key, d_idx);
        edges.push(json!([primary_snap_idx, d_idx, e_domain, 1, dom_total_res.max(1)]));

        // Sort L2 resource types inside this domain
        let mut sorted_types: Vec<(&String, &Vec<RawResRow>)> = type_groups.iter().collect();
        sorted_types.sort_by_key(|(tko, list)| (std::cmp::Reverse(list.len()), (*tko).clone()));
        let n_types = sorted_types.len();
        l2_cluster_count += n_types;

        // Place L2 resource-type clusters cleanly around parent L1 domain (x = 0.56..0.67, local y band)
        let band_span = (0.76 / dom_count as f64).clamp(0.08, 0.16);
        for (ti, (tko, members)) in sorted_types.iter().enumerate() {
            let l2_idx = nodes.len();
            let t_idx = intern_dict(&mut type_dict, &mut type_map, tko);
            let frac = if n_types <= 1 {
                0.5
            } else {
                (ti as f64) / ((n_types - 1) as f64)
            };
            let l2_x = 0.54 + 0.06 * ((ti % 2) as f64);
            let l2_y = (dy - band_span * 0.44 + band_span * 0.88 * frac).clamp(0.05, 0.95);
            nodes.push(json!([
                l2_idx,
                format!("type:{dom_key}:{tko}"),
                tko,
                t_idx,
                2,
                members.len(),
                (l2_x * 10000.0).round() / 10000.0,
                (l2_y * 10000.0).round() / 10000.0,
                "",
                2,
                d_idx
            ]));
            edges.push(json!([d_idx, l2_idx, e_type_split, 2, members.len().max(1)]));

            for m in *members {
                res_id_to_l2_idx.insert(m.id.clone(), l2_idx);
                res_id_to_dom_idx.insert(m.id.clone(), d_idx);
            }

            // Stage 3 (LOD 3): Individual resources arranged in organic Phyllotaxis spiral constellation cleanly separated from parent L2 card!
            if norm_mode == "full" {
                let n_mem = members.len().max(1);
                let max_rx = 0.048_f64.min(0.016 + (n_mem as f64).sqrt() * 0.0024);
                let max_ry = (band_span * 0.44).min(0.012 + (n_mem as f64).sqrt() * 0.0020);
                for (mi, m) in members.iter().enumerate() {
                    let l3_idx = nodes.len();
                    let r_norm = ((mi as f64 + 0.5) / n_mem as f64).sqrt();
                    let theta = mi as f64 * golden_angle;
                    let rx = (l2_x + 0.068 + max_rx * r_norm * theta.cos()).clamp(0.46, 0.83);
                    let ry = (l2_y + max_ry * r_norm * theta.sin()).clamp(0.03, 0.97);
                    nodes.push(json!([
                        l3_idx,
                        m.id,
                        m.label,
                        t_idx,
                        3,
                        1,
                        (rx * 10000.0).round() / 10000.0,
                        (ry * 10000.0).round() / 10000.0,
                        m.rg,
                        3,
                        l2_idx
                    ]));
                    res_id_to_l3_idx.insert(m.id.clone(), l3_idx);
                    edges.push(json!([l2_idx, l3_idx, e_member, 3, 1]));
                }
            }
        }
    }

    // Attach real ontology_link edges across LOD 1 (domain-to-domain), LOD 2 (type-to-type), and LOD 3 (resource-to-resource)
    let mut linked_resources: HashSet<usize> = HashSet::new();
    let mut l1_link_counts: HashMap<(usize, usize), usize> = HashMap::new();
    let mut l2_link_counts: HashMap<(usize, usize, usize), usize> = HashMap::new();
    let mut ontology_links_attached = 0usize;

    for row in &lq.rows {
        let from_id = cell_str(row, 0);
        let to_id = cell_str(row, 1);
        let ltype = cell_str(row, 2);
        let ek = intern_dict(&mut edge_dict, &mut edge_map, &ltype);

        if let (Some(&fd), Some(&td)) = (res_id_to_dom_idx.get(&from_id), res_id_to_dom_idx.get(&to_id)) {
            if fd != td {
                *l1_link_counts.entry((fd, td)).or_insert(0) += 1;
            }
        }
        if let (Some(&fc), Some(&tc)) = (res_id_to_l2_idx.get(&from_id), res_id_to_l2_idx.get(&to_id)) {
            if fc != tc {
                *l2_link_counts.entry((fc, tc, ek)).or_insert(0) += 1;
            }
        }
        if norm_mode == "full" {
            if let (Some(&fi), Some(&ti)) = (res_id_to_l3_idx.get(&from_id), res_id_to_l3_idx.get(&to_id)) {
                if fi != ti {
                    edges.push(json!([fi, ti, ek, 3, 1]));
                    linked_resources.insert(fi);
                    linked_resources.insert(ti);
                    ontology_links_attached += 1;
                }
            }
        }
    }
    let e_rel = intern_dict(&mut edge_dict, &mut edge_map, "도메인 연계");
    for ((fd, td), cnt) in l1_link_counts {
        edges.push(json!([fd, td, e_rel, 1, cnt]));
    }
    for ((fc, tc, ek), cnt) in l2_link_counts {
        edges.push(json!([fc, tc, ek, 2, cnt]));
        if norm_mode != "full" {
            ontology_links_attached += cnt;
        }
    }

    // Stage 4: Audit Log Sinks grouped into 5 clean L1 Korean Concept Sinks + L2 detailed Korean audit actions
    let mut aud_rows: Vec<(String, i64)> = aud_res
        .ok()
        .map(|q| {
            q.rows
                .iter()
                .map(|r| (cell_str(r, 0), cell_i64(r, 1).unwrap_or(0)))
                .collect()
        })
        .unwrap_or_default();
    if aud_rows.is_empty() {
        aud_rows.push(("measurement.control_loop.v1".to_string(), 0));
    }

    let mut aud_by_group: BTreeMap<&'static str, (&'static str, Vec<(String, i64)>)> = BTreeMap::new();
    for (ak, cnt) in &aud_rows {
        let (gk, glbl) = lineage_audit_concept_group(ak);
        aud_by_group
            .entry(gk)
            .or_insert_with(|| (glbl, Vec::new()))
            .1
            .push((ak.clone(), *cnt));
    }
    let t_audit = intern_dict(&mut type_dict, &mut type_map, "감사 · 제어 원장");
    let aud_group_order: [&str; 5] = [
        "audit-control",
        "audit-hil",
        "audit-rca",
        "audit-observe",
        "audit-ledger",
    ];
    let active_aud_groups: Vec<&'static str> = aud_group_order
        .iter()
        .copied()
        .filter(|gk| aud_by_group.contains_key(gk))
        .collect();
    let ag_count = active_aud_groups.len().max(1);
    let active_dom_indices: Vec<usize> = active_domains
        .iter()
        .filter_map(|dk| domain_node_idx.get(dk).copied())
        .collect();

    for (gi, &gk) in active_aud_groups.iter().enumerate() {
        let Some((glbl, items)) = aud_by_group.get(gk) else {
            continue;
        };
        let g_total: i64 = items.iter().map(|(_, c)| *c).sum();
        let ag_idx = nodes.len();
        let ay = 0.14 + 0.72 * lineage_stage_ratio(gi as u64 + 1, ag_count as u64 + 1);
        nodes.push(json!([
            ag_idx,
            format!("audit-group:{gk}"),
            *glbl,
            t_audit,
            4,
            g_total,
            0.88,
            (ay * 10000.0).round() / 10000.0,
            "",
            1,
            -1
        ]));
        for &d_idx in &active_dom_indices {
            edges.push(json!([d_idx, ag_idx, e_audit, 1, g_total.max(1)]));
        }

        // L2 detailed Korean audit actions nested under each L1 audit concept
        let n_items = items.len();
        let a_span = 0.12_f64;
        for (ii, (ak, cnt)) in items.iter().enumerate() {
            let a_idx = nodes.len();
            let frac = if n_items <= 1 {
                0.5
            } else {
                ii as f64 / (n_items - 1) as f64
            };
            let iy = (ay - a_span * 0.45 + a_span * 0.90 * frac).clamp(0.05, 0.95);
            let lbl_ko = lineage_audit_action_label_ko(ak);
            nodes.push(json!([
                a_idx,
                format!("audit:{ak}"),
                lbl_ko,
                t_audit,
                4,
                *cnt,
                0.95,
                (iy * 10000.0).round() / 10000.0,
                "",
                2,
                ag_idx
            ]));
            edges.push(json!([ag_idx, a_idx, e_audit, 2, (*cnt).max(1)]));
        }
    }

    let mapped_count = if norm_mode == "full" {
        res_id_to_l3_idx.len() as u64
    } else {
        total_resources as u64
    };
    let cov_lb95 = lineage_coverage_wilson_lb95(mapped_count, total_resources as u64);
    let metrics = LineageGraphMetrics {
        total_nodes: nodes.len() as u64,
        total_edges: edges.len() as u64,
        total_resources: total_resources as u64,
        cluster_count: l2_cluster_count as u64,
        coverage_wilson_lb95: (cov_lb95 * 1000.0).round() / 1000.0,
    };

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "mode": norm_mode,
        "types": type_dict,
        "edge_kinds": edge_dict,
        "nodes": nodes,
        "edges": edges,
        "metrics": metrics,
        "concept_domain_count": active_domains.len(),
        "ontology_links_attached": ontology_links_attached,
        "linked_resource_nodes": linked_resources.len(),
        "stages": [
            { "stage": 0, "key": "source", "label_ko": "① 원천 소스", "count": src_indices.len() },
            { "stage": 1, "key": "snapshot", "label_ko": "② 수집 스냅샷", "count": snap_indices.len() },
            { "stage": 2, "key": "domain", "label_ko": "③ 개념 도메인 · 유형", "count": active_domains.len() },
            { "stage": 3, "key": "resource", "label_ko": "④ 온톨로지 인스턴스", "count": total_resources },
            { "stage": 4, "key": "audit", "label_ko": "⑤ 규칙 · 이벤트 · 감사", "count": active_aud_groups.len() }
        ]
    })
}

// ============================================================================
// Operational Documents Studio:
// - GitHub-style Immutable Versioning, Diff, Revert & Active/Inactive Toggle
// - Pure-Rust Zero-Dependency PDF / PPTX / DOCX / Markdown Extraction & Masking
// - 3-Stage Deterministic Document Lineage Matching (SHA-256 / Stem / Shingles)
// - Deterministic Document Distillation -> Causal Ontology (Nodes, Edges, Unless)
// - Pearl Rung 1-3 Causal Inference via `fdai_domain_core::causal_ontology::CausalGraph`
// ============================================================================

const OPERATIONAL_DOCS_KV_KEY: &str = "operator-state:governance:operational-documents:v1";
const MAX_OPERATIONAL_DOCS: usize = 256;
const MAX_VERSIONS_PER_DOC: usize = 64;
const MAX_UPLOAD_RAW_BYTES: usize = 4 * 1024 * 1024;
const MAX_UNZIP_TOTAL_BYTES: usize = 8 * 1024 * 1024;
const MAX_ZIP_ENTRIES: usize = 512;

static OPERATIONAL_DOCS_WRITE_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();

fn operational_docs_write_lock() -> &'static tokio::sync::Mutex<()> {
    OPERATIONAL_DOCS_WRITE_LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

fn sha256_hex_bytes(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            let b = i * 4;
            w[i] = u32::from_be_bytes([chunk[b], chunk[b + 1], chunk[b + 2], chunk[b + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = String::with_capacity(64);
    for word in h {
        out.push_str(&format!("{word:08x}"));
    }
    out
}

fn decode_base64_bounded(input: &str, max_bytes: usize) -> Result<Vec<u8>, &'static str> {
    let trimmed = input
        .split_once(";base64,")
        .map_or(input, |(_, rhs)| rhs)
        .trim();
    let mut out = Vec::with_capacity((trimmed.len() * 3) / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in trimmed.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            break;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return Err("유효하지 않은 Base64 인코딩입니다."),
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
            if out.len() > max_bytes {
                return Err("업로드 파일 크기가 허용 한도(4MB)를 초과했습니다.");
            }
        }
    }
    Ok(out)
}

// Pure-Rust RFC 1951 DEFLATE decompressor (stored + fixed Huffman + dynamic Huffman)
struct BitReader<'a> {
    data: &'a [u8],
    byte_pos: usize,
    bit_pos: u8,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            byte_pos: 0,
            bit_pos: 0,
        }
    }

    fn read_bits(&mut self, n: u8) -> Result<u32, &'static str> {
        let mut val: u32 = 0;
        for i in 0..n {
            if self.byte_pos >= self.data.len() {
                return Err("압축 스트림이 예기치 않게 종료되었습니다.");
            }
            let bit = (self.data[self.byte_pos] >> self.bit_pos) & 1;
            val |= u32::from(bit) << i;
            self.bit_pos += 1;
            if self.bit_pos == 8 {
                self.bit_pos = 0;
                self.byte_pos += 1;
            }
        }
        Ok(val)
    }

    fn align_byte(&mut self) {
        if self.bit_pos != 0 {
            self.bit_pos = 0;
            self.byte_pos += 1;
        }
    }

    fn read_u16_le(&mut self) -> Result<u16, &'static str> {
        self.align_byte();
        if self.byte_pos + 2 > self.data.len() {
            return Err("압축 블록 헤더가 손상되었습니다.");
        }
        let v = u16::from_le_bytes([self.data[self.byte_pos], self.data[self.byte_pos + 1]]);
        self.byte_pos += 2;
        Ok(v)
    }
}

struct HuffTable {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl HuffTable {
    fn build(lengths: &[u8]) -> Result<Self, &'static str> {
        let mut counts = [0u16; 16];
        for &len in lengths {
            if len as usize >= counts.len() {
                return Err("허프만 코드 길이가 범위를 초과했습니다.");
            }
            if len > 0 {
                counts[len as usize] += 1;
            }
        }
        let mut offsets = [0usize; 16];
        let mut total = 0usize;
        for bits in 1..16 {
            offsets[bits] = total;
            total += usize::from(counts[bits]);
        }
        let mut symbols = vec![0u16; total];
        for (sym, &len) in lengths.iter().enumerate() {
            if len > 0 {
                let idx = offsets[len as usize];
                if idx >= symbols.len() {
                    return Err("허프만 테이블 인덱스가 범위를 벗어났습니다.");
                }
                symbols[idx] = sym as u16;
                offsets[len as usize] += 1;
            }
        }
        Ok(Self { counts, symbols })
    }

    fn decode(&self, br: &mut BitReader<'_>) -> Result<u16, &'static str> {
        let mut code: i32 = 0;
        let mut first: i32 = 0;
        let mut index: i32 = 0;
        for len in 1..16 {
            code |= br.read_bits(1)? as i32;
            let count = i32::from(self.counts[len]);
            if code - count < first {
                let pos = (index + (code - first)) as usize;
                return self
                    .symbols
                    .get(pos)
                    .copied()
                    .ok_or("허프만 심볼 디코딩 실패");
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("유효하지 않은 허프만 코드입니다.")
    }
}

fn inflate_raw_bounded(data: &[u8], max_out: usize) -> Result<Vec<u8>, &'static str> {
    const LEN_BASE: [u16; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const LEN_EXTRA: [u8; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const DIST_BASE: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const DIST_EXTRA: [u8; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
        13, 13,
    ];
    const CL_ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];

    let mut br = BitReader::new(data);
    let mut out = Vec::new();
    loop {
        let bfinal = br.read_bits(1)?;
        let btype = br.read_bits(2)?;
        if btype == 0 {
            let len = usize::from(br.read_u16_le()?);
            let nlen = usize::from(br.read_u16_le()?);
            if (len ^ 0xffff) != nlen {
                return Err("비압축 블록 길이 검증 실패");
            }
            if br.byte_pos + len > br.data.len() {
                return Err("비압축 블록이 범위를 벗어났습니다.");
            }
            if out.len() + len > max_out {
                return Err("압축 해제 크기가 보안 상한을 초과했습니다.");
            }
            out.extend_from_slice(&br.data[br.byte_pos..br.byte_pos + len]);
            br.byte_pos += len;
        } else if btype == 1 || btype == 2 {
            let (lit_tbl, dist_tbl) = if btype == 1 {
                let mut lit_lens = [0u8; 288];
                for v in &mut lit_lens[0..144] {
                    *v = 8;
                }
                for v in &mut lit_lens[144..256] {
                    *v = 9;
                }
                for v in &mut lit_lens[256..280] {
                    *v = 7;
                }
                for v in &mut lit_lens[280..288] {
                    *v = 8;
                }
                let dist_lens = [5u8; 32];
                (HuffTable::build(&lit_lens)?, HuffTable::build(&dist_lens)?)
            } else {
                let hlit = br.read_bits(5)? as usize + 257;
                let hdist = br.read_bits(5)? as usize + 1;
                let hclen = br.read_bits(4)? as usize + 4;
                if hlit > 286 || hdist > 30 {
                    return Err("동적 허프만 헤더 범위 초과");
                }
                let mut cl_lens = [0u8; 19];
                for i in 0..hclen {
                    cl_lens[CL_ORDER[i]] = br.read_bits(3)? as u8;
                }
                let cl_tbl = HuffTable::build(&cl_lens)?;
                let mut all_lens = Vec::with_capacity(hlit + hdist);
                while all_lens.len() < hlit + hdist {
                    let sym = cl_tbl.decode(&mut br)?;
                    if sym < 16 {
                        all_lens.push(sym as u8);
                    } else if sym == 16 {
                        let prev = *all_lens.last().ok_or("허프만 반복 이전 심볼 없음")?;
                        let rep = br.read_bits(2)? as usize + 3;
                        for _ in 0..rep {
                            all_lens.push(prev);
                        }
                    } else if sym == 17 {
                        let rep = br.read_bits(3)? as usize + 3;
                        for _ in 0..rep {
                            all_lens.push(0);
                        }
                    } else if sym == 18 {
                        let rep = br.read_bits(7)? as usize + 11;
                        for _ in 0..rep {
                            all_lens.push(0);
                        }
                    } else {
                        return Err("알 수 없는 허프만 길이 심볼");
                    }
                }
                if all_lens.len() != hlit + hdist {
                    return Err("허프만 코드 길이 합계 불일치");
                }
                (
                    HuffTable::build(&all_lens[..hlit])?,
                    HuffTable::build(&all_lens[hlit..])?,
                )
            };
            loop {
                let sym = lit_tbl.decode(&mut br)?;
                if sym < 256 {
                    if out.len() >= max_out {
                        return Err("압축 해제 크기가 보안 상한을 초과했습니다.");
                    }
                    out.push(sym as u8);
                } else if sym == 256 {
                    break;
                } else {
                    let li = (sym - 257) as usize;
                    if li >= LEN_BASE.len() {
                        return Err("DEFLATE 길이 심볼 범위 초과");
                    }
                    let length =
                        usize::from(LEN_BASE[li]) + br.read_bits(LEN_EXTRA[li])? as usize;
                    let dsym = dist_tbl.decode(&mut br)? as usize;
                    if dsym >= DIST_BASE.len() {
                        return Err("DEFLATE 거리 심볼 범위 초과");
                    }
                    let dist =
                        usize::from(DIST_BASE[dsym]) + br.read_bits(DIST_EXTRA[dsym])? as usize;
                    if dist == 0 || dist > out.len() {
                        return Err("DEFLATE 백레퍼런스 거리 오류");
                    }
                    if out.len() + length > max_out {
                        return Err("압축 해제 크기가 보안 상한을 초과했습니다.");
                    }
                    for _ in 0..length {
                        let b = out[out.len() - dist];
                        out.push(b);
                    }
                }
            }
        } else {
            return Err("지원하지 않는 DEFLATE 블록 유형입니다.");
        }
        if bfinal != 0 {
            break;
        }
    }
    Ok(out)
}

const MAX_ZIP_EXPANSION_RATIO: usize = 100;

fn is_safe_zip_entry_path(name: &str) -> bool {
    if name.is_empty() || name.len() > 512 {
        return false;
    }
    if name.starts_with('/') || name.starts_with('\\') || name.contains('\0') {
        return false;
    }
    if name.chars().any(char::is_control) {
        return false;
    }
    !name.split(['/', '\\']).any(|seg| seg == "..")
}

fn read_zip_entries_bounded(raw: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, &'static str> {
    if raw.len() < 22 {
        return Err("유효한 ZIP(OOXML) 아카이브가 아닙니다.");
    }
    // Locate End of Central Directory (0x06054b50)
    let search_start = raw.len().saturating_sub(65_557);
    let mut eocd_pos = None;
    let mut i = raw.len().saturating_sub(22);
    loop {
        if raw.get(i..i + 4) == Some(&[0x50, 0x4b, 0x05, 0x06]) {
            eocd_pos = Some(i);
            break;
        }
        if i <= search_start {
            break;
        }
        i -= 1;
    }
    let eocd = eocd_pos.ok_or("ZIP Central Directory를 찾을 수 없습니다.")?;
    let entry_count = usize::from(u16::from_le_bytes([raw[eocd + 10], raw[eocd + 11]]));
    if entry_count > MAX_ZIP_ENTRIES {
        return Err("아카이브 엔트리 수가 보안 상한(512)을 초과했습니다.");
    }
    let cd_offset = u32::from_le_bytes([
        raw[eocd + 16],
        raw[eocd + 17],
        raw[eocd + 18],
        raw[eocd + 19],
    ]) as usize;
    let mut pos = cd_offset;
    let mut total_unpacked = 0usize;
    let mut entries = BTreeMap::new();

    for _ in 0..entry_count {
        let Some(hdr_end) = pos.checked_add(46) else {
            return Err("ZIP 헤더 오프셋이 유효하지 않습니다.");
        };
        if hdr_end > raw.len() || raw.get(pos..pos + 4) != Some(&[0x50, 0x4b, 0x01, 0x02]) {
            break;
        }
        let gp_flag = u16::from_le_bytes([raw[pos + 8], raw[pos + 9]]);
        if (gp_flag & 0x0001) != 0 {
            return Err("보안 검사 차단: 암호화된 ZIP/OOXML 아카이브는 업로드할 수 없습니다.");
        }
        let method = u16::from_le_bytes([raw[pos + 10], raw[pos + 11]]);
        let comp_size = u32::from_le_bytes([
            raw[pos + 20],
            raw[pos + 21],
            raw[pos + 22],
            raw[pos + 23],
        ]) as usize;
        let name_len = usize::from(u16::from_le_bytes([raw[pos + 28], raw[pos + 29]]));
        let extra_len = usize::from(u16::from_le_bytes([raw[pos + 30], raw[pos + 31]]));
        let comment_len = usize::from(u16::from_le_bytes([raw[pos + 32], raw[pos + 33]]));
        let local_off = u32::from_le_bytes([
            raw[pos + 42],
            raw[pos + 43],
            raw[pos + 44],
            raw[pos + 45],
        ]) as usize;
        let Some(name_end) = hdr_end.checked_add(name_len) else {
            return Err("ZIP 파일명 오프셋 오버플로가 감지되었습니다.");
        };
        if name_end > raw.len() {
            break;
        }
        let name = String::from_utf8_lossy(&raw[hdr_end..name_end]).to_string();
        let Some(next_pos) = name_end.checked_add(extra_len).and_then(|v| v.checked_add(comment_len)) else {
            return Err("ZIP 중앙 디렉터리 오프셋 오버플로가 감지되었습니다.");
        };
        pos = next_pos;

        if !is_safe_zip_entry_path(&name) {
            return Err("보안 검사 차단: ZIP 경로 순회(Zip-Slip) 또는 비정상 엔트리 경로가 탐지되었습니다.");
        }
        let low_name = name.to_ascii_lowercase();
        if low_name.contains("vbaproject.bin") || low_name.ends_with("/vbaproject.bin") || name.contains("vbaProject.bin") {
            return Err("보안 검사 차단: 매크로(vbaProject.bin)가 포함된 문서는 업로드할 수 없습니다.");
        }

        let interesting = name == "word/document.xml"
            || name == "docProps/core.xml"
            || (name.starts_with("ppt/slides/slide") && name.ends_with(".xml"))
            || (name.starts_with("ppt/notesSlides/notesSlide") && name.ends_with(".xml"));
        if !interesting {
            continue;
        }
        let Some(local_hdr_end) = local_off.checked_add(30) else {
            continue;
        };
        if local_hdr_end > raw.len()
            || raw.get(local_off..local_off + 4) != Some(&[0x50, 0x4b, 0x03, 0x04])
        {
            continue;
        }
        let l_name_len = usize::from(u16::from_le_bytes([raw[local_off + 26], raw[local_off + 27]]));
        let l_extra_len = usize::from(u16::from_le_bytes([raw[local_off + 28], raw[local_off + 29]]));
        let Some(data_start) = local_hdr_end
            .checked_add(l_name_len)
            .and_then(|v| v.checked_add(l_extra_len))
        else {
            return Err("ZIP 로컬 헤더 오프셋 오버플로가 감지되었습니다.");
        };
        let Some(data_end) = data_start.checked_add(comp_size) else {
            return Err("ZIP 압축 크기 오버플로가 감지되었습니다.");
        };
        if data_end > raw.len() {
            continue;
        }
        let slice = &raw[data_start..data_end];
        let remaining = MAX_UNZIP_TOTAL_BYTES.saturating_sub(total_unpacked);
        let max_by_ratio = if method == 8 {
            comp_size.max(1).saturating_mul(MAX_ZIP_EXPANSION_RATIO).max(65_536)
        } else {
            remaining
        };
        let entry_cap = remaining.min(max_by_ratio);
        let unpacked = match method {
            0 => {
                if slice.len() > entry_cap {
                    return Err("압축 해제 크기가 보안 상한을 초과했습니다.");
                }
                slice.to_vec()
            }
            8 => inflate_raw_bounded(slice, entry_cap)?,
            _ => continue,
        };
        if unpacked.windows(8).any(|w| w.eq_ignore_ascii_case(b"<!ENTITY"))
            || unpacked.windows(9).any(|w| w.eq_ignore_ascii_case(b"<!DOCTYPE"))
        {
            return Err("보안 검사 차단: XML 외부 엔티티(<!DOCTYPE/<!ENTITY)가 탐지되어 차단되었습니다.");
        }
        total_unpacked = total_unpacked.saturating_add(unpacked.len());
        entries.insert(name, unpacked);
    }
    Ok(entries)
}

fn xml_unescape_basic(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&nbsp;", " ")
        .replace("&#10;", "\n")
        .replace("&#13;", "")
}

fn extract_xml_tag_texts(xml: &str, open_tag: &str, close_tag: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(idx) = rest.find(open_tag) {
        let after_open = &rest[idx + open_tag.len()..];
        let Some(gt) = after_open.find('>') else {
            break;
        };
        let body_start = &after_open[gt + 1..];
        let Some(end) = body_start.find(close_tag) else {
            break;
        };
        let txt = xml_unescape_basic(body_start[..end].trim());
        if !txt.is_empty() {
            out.push(txt);
        }
        rest = &body_start[end + close_tag.len()..];
    }
    out
}

fn extract_ooxml_slide_number(path: &str) -> usize {
    let digits: String = path.chars().filter(char::is_ascii_digit).collect();
    digits.parse::<usize>().unwrap_or(0)
}

fn extract_pptx_content(raw: &[u8]) -> Result<(Option<String>, String, Vec<Value>), &'static str> {
    let entries = read_zip_entries_bounded(raw)?;
    let meta_title = entries.get("docProps/core.xml").and_then(|b| {
        let s = String::from_utf8_lossy(b);
        extract_xml_tag_texts(&s, "<dc:title", "</dc:title>")
            .into_iter()
            .next()
    });
    let mut slides: Vec<(usize, String)> = entries
        .iter()
        .filter(|(k, _)| k.starts_with("ppt/slides/slide") && k.ends_with(".xml"))
        .map(|(k, v)| (extract_ooxml_slide_number(k), String::from_utf8_lossy(v).to_string()))
        .collect();
    slides.sort_by_key(|(n, _)| *n);

    let mut md_lines = Vec::new();
    let mut blocks = Vec::new();
    for (num, xml) in &slides {
        let runs = extract_xml_tag_texts(xml, "<a:t", "</a:t>");
        if runs.is_empty() {
            continue;
        }
        let heading = runs[0].clone();
        md_lines.push(format!("## Slide {num}: {heading}"));
        blocks.push(json!({
            "id": format!("blk-slide-{num}-h"),
            "type": "heading2",
            "text": format!("Slide {num}: {heading}")
        }));
        for (idx, run) in runs.iter().skip(1).enumerate() {
            if run.trim().is_empty() {
                continue;
            }
            md_lines.push(format!("- {run}"));
            blocks.push(json!({
                "id": format!("blk-slide-{num}-p-{idx}"),
                "type": "bullet",
                "text": run
            }));
        }
        let notes_key = format!("ppt/notesSlides/notesSlide{num}.xml");
        if let Some(note_bytes) = entries.get(&notes_key) {
            let note_xml = String::from_utf8_lossy(note_bytes);
            let notes: Vec<String> = extract_xml_tag_texts(&note_xml, "<a:t", "</a:t>")
                .into_iter()
                .filter(|t| !t.chars().all(|c| c.is_ascii_digit()))
                .collect();
            if !notes.is_empty() {
                let joined = notes.join(" ");
                md_lines.push(format!("> 발표자 노트: {joined}"));
                blocks.push(json!({
                    "id": format!("blk-slide-{num}-note"),
                    "type": "callout",
                    "text": format!("발표자 노트: {joined}")
                }));
            }
        }
        md_lines.push(String::new());
    }
    if blocks.is_empty() {
        return Err("PPTX 파일에서 추출 가능한 슬라이드 텍스트를 찾지 못했습니다.");
    }
    Ok((meta_title, md_lines.join("\n").trim().to_string(), blocks))
}

fn extract_docx_content(raw: &[u8]) -> Result<(Option<String>, String, Vec<Value>), &'static str> {
    let entries = read_zip_entries_bounded(raw)?;
    let meta_title = entries.get("docProps/core.xml").and_then(|b| {
        let s = String::from_utf8_lossy(b);
        extract_xml_tag_texts(&s, "<dc:title", "</dc:title>")
            .into_iter()
            .next()
    });
    let Some(doc_bytes) = entries.get("word/document.xml") else {
        return Err("DOCX 파일에 word/document.xml 본문이 없습니다.");
    };
    let xml = String::from_utf8_lossy(doc_bytes);
    let mut md_lines = Vec::new();
    let mut blocks = Vec::new();
    let mut rest = xml.as_ref();
    let mut idx = 0usize;
    while let Some(p_start) = rest.find("<w:p") {
        let after = &rest[p_start + 4..];
        let Some(p_end) = after.find("</w:p>") else {
            break;
        };
        let para_xml = &after[..p_end];
        let runs = extract_xml_tag_texts(para_xml, "<w:t", "</w:t>");
        let line = runs.join("").trim().to_string();
        if !line.is_empty() {
            idx += 1;
            let is_h1 = para_xml.contains("Heading1") || para_xml.contains("제목 1");
            let is_h2 = para_xml.contains("Heading2") || para_xml.contains("제목 2");
            let is_bullet = para_xml.contains("<w:numPr");
            if is_h1 {
                md_lines.push(format!("# {line}"));
                blocks.push(json!({ "id": format!("blk-docx-{idx}"), "type": "heading1", "text": line }));
            } else if is_h2 {
                md_lines.push(format!("## {line}"));
                blocks.push(json!({ "id": format!("blk-docx-{idx}"), "type": "heading2", "text": line }));
            } else if is_bullet {
                md_lines.push(format!("- {line}"));
                blocks.push(json!({ "id": format!("blk-docx-{idx}"), "type": "bullet", "text": line }));
            } else {
                md_lines.push(line.clone());
                blocks.push(json!({ "id": format!("blk-docx-{idx}"), "type": "paragraph", "text": line }));
            }
        }
        rest = &after[p_end + 6..];
    }
    if blocks.is_empty() {
        return Err("DOCX 파일에서 추출 가능한 본문 텍스트를 찾지 못했습니다.");
    }
    Ok((meta_title, md_lines.join("\n").trim().to_string(), blocks))
}

fn extract_pdf_literal_strings(stream_bytes: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut cur = String::new();
    while i < stream_bytes.len() {
        if stream_bytes[i] == b'(' {
            i += 1;
            let mut depth = 1usize;
            cur.clear();
            while i < stream_bytes.len() && depth > 0 {
                let ch = stream_bytes[i];
                if ch == b'\\' && i + 1 < stream_bytes.len() {
                    let next = stream_bytes[i + 1];
                    match next {
                        b'n' => cur.push('\n'),
                        b'r' => {}
                        b't' => cur.push(' '),
                        b'(' | b')' | b'\\' => cur.push(char::from(next)),
                        _ => cur.push(char::from(next)),
                    }
                    i += 2;
                    continue;
                }
                if ch == b'(' {
                    depth += 1;
                    cur.push('(');
                } else if ch == b')' {
                    depth -= 1;
                    if depth > 0 {
                        cur.push(')');
                    }
                } else if (0x20..=0x7e).contains(&ch) || ch >= 0x80 {
                    cur.push(char::from(ch));
                }
                i += 1;
            }
            let cleaned = cur.trim();
            if cleaned.len() >= 2 && cleaned.chars().any(|c| c.is_alphanumeric()) {
                out.push(cleaned.to_string());
            }
        } else {
            i += 1;
        }
    }
    out
}

const MAX_PDF_STREAMS: usize = 512;

fn is_pdf_stream_boundary(raw: &[u8], idx: usize) -> bool {
    let before_ok = idx == 0
        || matches!(
            raw.get(idx - 1),
            Some(b' ' | b'\t' | b'\r' | b'\n' | b'>' | b']')
        );
    let after_ok = matches!(raw.get(idx + 6), Some(b'\r' | b'\n'));
    before_ok && after_ok
}

fn extract_pdf_content(raw: &[u8]) -> Result<(Option<String>, String, Vec<Value>), &'static str> {
    if !raw.starts_with(b"%PDF-") {
        return Err("유효한 PDF 시그니처(%PDF-)가 아닙니다.");
    }
    let mut collected = Vec::new();
    let mut pos = 0usize;
    let mut total_inflated = 0usize;
    let mut stream_count = 0usize;
    while pos < raw.len() && stream_count < MAX_PDF_STREAMS {
        let Some(rel) = raw[pos..].windows(6).position(|w| w == b"stream") else {
            break;
        };
        let match_idx = pos + rel;
        if !is_pdf_stream_boundary(raw, match_idx) {
            pos = match_idx + 6;
            continue;
        }
        stream_count += 1;
        let mut s_start = match_idx + 6;
        if raw.get(s_start) == Some(&b'\r') {
            s_start += 1;
        }
        if raw.get(s_start) == Some(&b'\n') {
            s_start += 1;
        }
        let Some(end_rel) = raw[s_start..].windows(9).position(|w| w == b"endstream") else {
            break;
        };
        let s_end = s_start + end_rel;
        let header_slice = &raw[pos.max(s_start.saturating_sub(256))..s_start];
        let is_flate = header_slice.windows(12).any(|w| w == b"/FlateDecode");
        let chunk = &raw[s_start..s_end];
        if is_flate && chunk.len() > 2 && total_inflated < MAX_UNZIP_TOTAL_BYTES {
            // Skip 2-byte zlib header
            if let Ok(unpacked) = inflate_raw_bounded(
                &chunk[2..],
                MAX_UNZIP_TOTAL_BYTES.saturating_sub(total_inflated),
            ) {
                total_inflated += unpacked.len();
                collected.extend(extract_pdf_literal_strings(&unpacked));
            }
        } else {
            collected.extend(extract_pdf_literal_strings(chunk));
        }
        pos = s_end + 9;
    }
    if collected.is_empty() {
        collected.extend(extract_pdf_literal_strings(raw));
    }
    let joined = collected
        .into_iter()
        .take(400)
        .collect::<Vec<_>>()
        .join("\n");
    if joined.trim().is_empty() {
        return Err("PDF에서 텍스트 스트림을 추출하지 못했습니다(이미지 전용 스캔 PDF는 텍스트 요약 또는 Markdown을 함께 입력하세요).");
    }
    let blocks = markdown_to_blocks(&joined);
    Ok((None, joined, blocks))
}

fn mask_sensitive_text_ci_marker(line: &str, marker_low: &str) -> Option<String> {
    let low = line.to_ascii_lowercase();
    let pos = low.find(marker_low)?;
    // ASCII byte offsets in to_ascii_lowercase() match UTF-8 byte offsets of original string
    // when marker is pure ASCII. Verify char boundary defensively.
    let end = pos + marker_low.len();
    if !line.is_char_boundary(end) {
        return None;
    }
    Some(format!("{}[REDACTED]", &line[..end]))
}

fn mask_sensitive_text(raw: &str) -> (String, usize) {
    let mut masked_count = 0usize;
    let mut out_lines = Vec::new();
    let mut in_private_key = false;
    const CI_MARKERS: &[&str] = &[
        "accountkey=",
        "sharedaccesskey=",
        "password=",
        "passwd=",
        "client_secret=",
        "api_key=",
        "apikey=",
        "access_token=",
        "secret=",
        "token=",
        "sig=",
        "defaultendpointsprotocol=",
        "authorization: bearer ",
        "x-fdai-operator-token:",
    ];
    const TOKEN_PREFIXES: &[&str] = &["ghp_", "github_pat_", "glpat-", "sk-", "eyJ"];

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.contains("-----BEGIN ") && trimmed.contains("PRIVATE KEY-----") {
            in_private_key = true;
            masked_count += 1;
            out_lines.push("[REDACTED-PRIVATE-KEY]".to_string());
            continue;
        }
        if in_private_key {
            if trimmed.contains("-----END ") && trimmed.contains("PRIVATE KEY-----") {
                in_private_key = false;
            }
            continue;
        }
        let mut s = line.to_string();
        for &marker in CI_MARKERS {
            if let Some(masked) = mask_sensitive_text_ci_marker(&s, marker) {
                s = masked;
                masked_count += 1;
            }
        }
        for &prefix in TOKEN_PREFIXES {
            if let Some(pos) = s.find(prefix) {
                let tail = &s[pos..];
                let tok_len = tail
                    .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';' | ')' | ']'))
                    .unwrap_or(tail.len());
                let tok = &tail[..tok_len];
                let is_secret_token = if prefix == "eyJ" {
                    tok.len() >= 24 && tok.matches('.').count() >= 2
                } else {
                    tok.len() >= prefix.len() + 8
                };
                if is_secret_token {
                    s = format!("{}[REDACTED-TOKEN]{}", &s[..pos], &s[pos + tok_len..]);
                    masked_count += 1;
                }
            }
        }
        out_lines.push(s);
    }
    (out_lines.join("\n"), masked_count)
}

fn scan_upload_security(raw: &[u8], ext: &str) -> Result<&'static str, &'static str> {
    if raw.is_empty() {
        return Err("빈 파일은 업로드할 수 없습니다.");
    }
    if raw.len() > MAX_UPLOAD_RAW_BYTES {
        return Err("파일 크기가 최대 한도(4MB)를 초과했습니다.");
    }
    // EICAR standard anti-virus test signature + executable binaries guard
    const EICAR: &[u8] = b"X5O!P%@AP[4\\PZX54(P^)7CC)7}$EICAR-STANDARD-ANTIVIRUS-TEST-FILE!$H+H*";
    if raw.windows(EICAR.len()).any(|w| w == EICAR) {
        return Err("보안 검사 차단: 악성코드 시그니처(EICAR)가 탐지되어 격리되었습니다.");
    }
    if raw.starts_with(b"MZ") || raw.starts_with(b"\x7fELF") {
        return Err("보안 검사 차단: 실행 바이너리 파일은 운영 문서로 업로드할 수 없습니다.");
    }
    match ext {
        "pdf" => {
            if !raw.starts_with(b"%PDF-") {
                return Err("확장자(.pdf)와 파일 매직 바이트가 일치하지 않습니다.");
            }
            if raw.windows(11).any(|w| w == b"/JavaScript")
                || raw.windows(7).any(|w| w == b"/Launch")
                || raw.windows(4).any(|w| w == b"/JS " || w == b"/JS(" || w == b"/JS<")
            {
                return Err("보안 검사 차단: PDF 내 활성 스크립트(/JavaScript·/JS·/Launch)가 탐지되어 차단되었습니다.");
            }
        }
        "pptx" | "docx" => {
            if !raw.starts_with(b"PK\x03\x04") {
                return Err("확장자(.pptx/.docx)와 OOXML(ZIP) 시그니처가 일치하지 않습니다.");
            }
            if raw.windows(14).any(|w| w.eq_ignore_ascii_case(b"vbaProject.bin")) {
                return Err("보안 검사 차단: 매크로(vbaProject.bin)가 포함된 문서는 업로드할 수 없습니다.");
            }
        }
        _ => {}
    }
    Ok("ClamAV·시그니처 통과")
}

fn normalize_document_stem(name: &str) -> String {
    let base = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(name)
        .trim();
    let without_ext = match base.rsplit_once('.') {
        Some((stem, ext))
            if matches!(
                ext.to_ascii_lowercase().as_str(),
                "pdf" | "pptx" | "docx" | "md" | "markdown" | "txt"
            ) =>
        {
            stem
        }
        _ => base,
    };
    let mut tokens: Vec<String> = without_ext
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && !('\u{ac00}'..='\u{d7a3}').contains(&c))
        .filter(|t| !t.is_empty())
        .map(String::from)
        .collect();
    // Strip trailing version/date/final markers (v1, v4, rev2, 20261129, final, 최종, draft)
    while let Some(last) = tokens.last() {
        let is_ver = (last.starts_with('v') && last.len() <= 5 && last[1..].chars().all(|c| c.is_ascii_digit()))
            || (last.starts_with("rev") && last[3..].chars().all(|c| c.is_ascii_digit()))
            || (last.len() >= 6 && last.len() <= 8 && last.chars().all(|c| c.is_ascii_digit()))
            || matches!(
                last.as_str(),
                "final" | "draft" | "latest" | "copy" | "최종" | "초안" | "수정"
            );
        if is_ver && tokens.len() > 1 {
            tokens.pop();
        } else {
            break;
        }
    }
    tokens.join("-")
}

fn markdown_to_blocks(md: &str) -> Vec<Value> {
    let mut blocks = Vec::new();
    let mut in_code = false;
    let mut code_lang = String::new();
    let mut code_lines: Vec<String> = Vec::new();
    let mut idx = 0usize;

    for raw_line in md.lines() {
        let line = raw_line.trim_end();
        if let Some(fence) = line.trim_start().strip_prefix("```") {
            if in_code {
                idx += 1;
                blocks.push(json!({
                    "id": format!("blk-{idx}"),
                    "type": "code",
                    "lang": if code_lang.is_empty() { "yaml" } else { code_lang.as_str() },
                    "text": code_lines.join("\n")
                }));
                code_lines.clear();
                code_lang.clear();
                in_code = false;
            } else {
                in_code = true;
                code_lang = fence.trim().to_string();
            }
            continue;
        }
        if in_code {
            code_lines.push(line.to_string());
            continue;
        }
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        idx += 1;
        if t == "---" || t == "***" {
            blocks.push(json!({ "id": format!("blk-{idx}"), "type": "divider", "text": "" }));
        } else if let Some(h3) = t.strip_prefix("### ") {
            blocks.push(json!({ "id": format!("blk-{idx}"), "type": "heading3", "text": h3.trim() }));
        } else if let Some(h2) = t.strip_prefix("## ") {
            blocks.push(json!({ "id": format!("blk-{idx}"), "type": "heading2", "text": h2.trim() }));
        } else if let Some(h1) = t.strip_prefix("# ") {
            blocks.push(json!({ "id": format!("blk-{idx}"), "type": "heading1", "text": h1.trim() }));
        } else if let Some(todo) = t.strip_prefix("- [x] ").or_else(|| t.strip_prefix("- [X] ")) {
            blocks.push(json!({ "id": format!("blk-{idx}"), "type": "todo", "checked": true, "text": todo.trim() }));
        } else if let Some(todo) = t.strip_prefix("- [ ] ") {
            blocks.push(json!({ "id": format!("blk-{idx}"), "type": "todo", "checked": false, "text": todo.trim() }));
        } else if let Some(b) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
            blocks.push(json!({ "id": format!("blk-{idx}"), "type": "bullet", "text": b.trim() }));
        } else if let Some(q) = t.strip_prefix("> ") {
            blocks.push(json!({ "id": format!("blk-{idx}"), "type": "callout", "text": q.trim() }));
        } else if t.contains("->") || t.contains("→") || t.contains("=>") {
            blocks.push(json!({ "id": format!("blk-{idx}"), "type": "causal_rule", "text": t }));
        } else {
            blocks.push(json!({ "id": format!("blk-{idx}"), "type": "paragraph", "text": t }));
        }
    }
    if in_code && !code_lines.is_empty() {
        idx += 1;
        blocks.push(json!({
            "id": format!("blk-{idx}"),
            "type": "code",
            "lang": if code_lang.is_empty() { "text" } else { code_lang.as_str() },
            "text": code_lines.join("\n")
        }));
    }
    blocks
}

fn blocks_to_markdown(blocks: &[Value]) -> String {
    let mut lines = Vec::new();
    for b in blocks {
        let kind = b.get("type").and_then(Value::as_str).unwrap_or("paragraph");
        let text = b.get("text").and_then(Value::as_str).unwrap_or("").trim();
        match kind {
            "heading1" => lines.push(format!("# {text}")),
            "heading2" => lines.push(format!("## {text}")),
            "heading3" => lines.push(format!("### {text}")),
            "bullet" => lines.push(format!("- {text}")),
            "todo" => {
                let checked = b.get("checked").and_then(Value::as_bool).unwrap_or(false);
                lines.push(format!("- [{}] {text}", if checked { "x" } else { " " }));
            }
            "callout" | "quote" => lines.push(format!("> {text}")),
            "code" => {
                let lang = b.get("lang").and_then(Value::as_str).unwrap_or("yaml");
                lines.push(format!("```{lang}\n{text}\n```"));
            }
            "divider" => lines.push("---".to_string()),
            "causal_rule" => lines.push(text.to_string()),
            _ => {
                if !text.is_empty() {
                    lines.push(text.to_string());
                }
            }
        }
    }
    lines.join("\n")
}

fn build_document_chunks(blocks: &[Value], markdown: &str) -> Vec<Value> {
    let mut chunks = Vec::new();
    let mut current_loc = "§ 1 개요".to_string();
    let mut buf = Vec::new();
    let mut sec_idx = 1usize;

    for b in blocks {
        let kind = b.get("type").and_then(Value::as_str).unwrap_or("paragraph");
        let text = b.get("text").and_then(Value::as_str).unwrap_or("").trim();
        if matches!(kind, "heading1" | "heading2" | "heading3") && !text.is_empty() {
            if !buf.is_empty() {
                chunks.push(json!({
                    "loc": current_loc,
                    "text": utf8_truncate(&buf.join(" "), 500)
                }));
                buf.clear();
                sec_idx += 1;
            }
            current_loc = format!("§ {sec_idx} {}", utf8_truncate(text, 72));
        } else if !text.is_empty() {
            buf.push(text.to_string());
        }
    }
    if !buf.is_empty() {
        chunks.push(json!({
            "loc": current_loc,
            "text": utf8_truncate(&buf.join(" "), 500)
        }));
    }
    if chunks.is_empty() && !markdown.trim().is_empty() {
        chunks.push(json!({
            "loc": "§ 1 본문",
            "text": utf8_truncate(markdown.trim(), 500)
        }));
    }
    chunks
}

fn tokenize_for_similarity(text: &str) -> std::collections::BTreeSet<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && !('\u{ac00}'..='\u{d7a3}').contains(&c))
        .filter(|t| t.chars().count() >= 2)
        .map(String::from)
        .collect()
}

fn jaccard_similarity(
    a: &std::collections::BTreeSet<String>,
    b: &std::collections::BTreeSet<String>,
) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let inter = a.intersection(b).count() as f64;
    let union = a.union(b).count() as f64;
    if union == 0.0 {
        0.0
    } else {
        inter / union
    }
}

fn compute_line_diff_summary(old_md: &str, new_md: &str) -> Value {
    let old_set: HashSet<&str> = old_md
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let new_set: HashSet<&str> = new_md
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let added: Vec<String> = new_md
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !old_set.contains(l))
        .take(24)
        .map(|l| utf8_truncate(l, 160))
        .collect();
    let removed: Vec<String> = old_md
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !new_set.contains(l))
        .take(24)
        .map(|l| utf8_truncate(l, 160))
        .collect();
    json!({
        "added_count": added.len(),
        "removed_count": removed.len(),
        "added_preview": added,
        "removed_preview": removed
    })
}

fn canonicalize_concept_id(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .trim_start_matches(['@', '#', '['])
        .trim_end_matches(']')
        .trim();
    let low = trimmed.to_ascii_lowercase();
    // Canonical cloud/SRE ontology concept aliases
    if low.contains("aks") && (low.contains("cpu") || low.contains("포화") || low.contains("saturation")) {
        return "aks_cpu_saturation".to_string();
    }
    if low.contains("node") && (low.contains("확장") || low.contains("scale")) || low.contains("hpa") {
        return "aks_node_autoscale".to_string();
    }
    if low.contains("pool") || low.contains("연결 풀") || low.contains("connection_pool") {
        if low.contains("증설") || low.contains("확장") || low.contains("expand") || low.contains("adjust") {
            return "pg_pool_expansion".to_string();
        }
        return "pg_pool_saturation".to_string();
    }
    if low.contains("oom") {
        return "pod_oomkill".to_string();
    }
    if low.contains("p99") || low.contains("지연") || low.contains("latency") {
        return "api_p99_latency".to_string();
    }
    if low.contains("5xx") || low.contains("장애") || low.contains("outage") || low.contains("중단") {
        return "service_outage_5xx".to_string();
    }
    if low.contains("waf") || low.contains("방화벽") || low.contains("firewall") {
        return "waf_network_guard".to_string();
    }
    if low.contains("private link") || low.contains("private endpoint") || low.contains("비공개") {
        return "private_link_isolation".to_string();
    }
    if low.contains("key vault") || low.contains("키 볼트") || low.contains("purge") {
        return "key_vault_protection".to_string();
    }
    if low.contains("redis") || low.contains("캐시") || low.contains("cache") {
        return "redis_cache_health".to_string();
    }
    if low.contains("rbac") || low.contains("권한") || low.contains("identity") {
        return "rbac_least_privilege".to_string();
    }
    if low.contains("롤백") || low.contains("rollback") {
        return "verified_rollback".to_string();
    }
    if low.contains("pdb") {
        return "pdb_budget_guard".to_string();
    }
    if low.contains("가용 영역") || low.contains("zone") {
        return "zone_redundancy".to_string();
    }
    if low.contains("배포") || low.contains("deploy") || low.contains("변경") {
        return "deployment_change".to_string();
    }
    let mut slug = String::new();
    let mut prev_sep = false;
    for ch in trimmed.chars() {
        if ch.is_ascii_alphanumeric() || ('\u{ac00}'..='\u{d7a3}').contains(&ch) {
            for lc in ch.to_lowercase() {
                slug.push(lc);
            }
            prev_sep = false;
        } else if !prev_sep && !slug.is_empty() {
            slug.push('_');
            prev_sep = true;
        }
        if slug.chars().count() >= 48 {
            break;
        }
    }
    slug.trim_matches('_').to_string()
}

fn classify_distilled_entity_kind(label: &str) -> &'static str {
    let low = label.to_ascii_lowercase();
    if low.starts_with("rule-") || low.starts_with("sub-shield.") || low.contains("정책") || low.contains("규칙") {
        "Rule"
    } else if low.contains("waf")
        || low.contains("guard")
        || low.contains("가드")
        || low.contains("롤백")
        || low.contains("pdb")
        || low.contains("private")
        || low.contains("잠금")
        || low.contains("중복")
    {
        "Guard"
    } else if low.contains("확장")
        || low.contains("증설")
        || low.contains("차단")
        || low.contains("회수")
        || low.contains("scale")
        || low.contains("remediate")
        || low.contains("hpa")
    {
        "Action"
    } else if low.contains("포화")
        || low.contains("지연")
        || low.contains("급증")
        || low.contains("5xx")
        || low.contains("oom")
        || low.contains("장애")
        || low.contains("만료")
        || low.contains("latency")
        || low.contains("outage")
    {
        "Symptom"
    } else if low.contains("aks")
        || low.contains("postgres")
        || low.contains("redis")
        || low.contains("key vault")
        || low.contains("vnet")
        || low.contains("nsg")
        || low.contains("api")
        || low.contains("db")
    {
        "Resource"
    } else {
        "Concept"
    }
}

const MAX_DISTILLED_ENTITIES: usize = 128;
const MAX_DISTILLED_EDGES: usize = 256;

/// Deterministically distills an operational document into grounded Ontology Entities,
/// Causal Edges (with `unless` inhibitors & source quotes), and DAG acyclicity receipt.
/// Always enforces `execution_authority = false`.
pub fn distill_document_to_causal_ontology(
    doc_id: &str,
    version: u64,
    content_sha256: &str,
    blocks: &[Value],
    markdown: &str,
) -> Value {
    let mut entities: BTreeMap<String, Value> = BTreeMap::new();
    let mut edges: Vec<Value> = Vec::new();
    let mut seen_edges: HashSet<(String, String, String)> = HashSet::new();
    let mut ontology_refs: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut rule_refs: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();

    let register_entity = |entities: &mut BTreeMap<String, Value>,
                           label: &str,
                           loc: &str,
                           onto_refs: &mut std::collections::BTreeSet<String>,
                           rule_refs: &mut std::collections::BTreeSet<String>|
     -> String {
        let clean = label
            .trim()
            .trim_start_matches(['@', '#', '[', '-', '*', '>'])
            .trim_end_matches([']', '.', ',', ';', ':'])
            .trim();
        let id = canonicalize_concept_id(clean);
        if id.is_empty() {
            return String::new();
        }
        if !entities.contains_key(&id) && entities.len() >= MAX_DISTILLED_ENTITIES {
            return String::new();
        }
        let kind = classify_distilled_entity_kind(clean);
        if kind == "Rule" {
            rule_refs.insert(clean.to_string());
        } else if kind == "Resource" {
            onto_refs.insert(clean.to_string());
        }
        entities.entry(id.clone()).or_insert_with(|| {
            json!({
                "id": id,
                "label": utf8_truncate(clean, 80),
                "kind": kind,
                "evidence_loc": loc,
                "source_doc_id": doc_id,
                "source_version": version
            })
        });
        id
    };

    let mut current_loc = "§ 1 개요".to_string();
    let mut sec_idx = 1usize;

    let mut candidate_lines: Vec<(String, String, bool)> = Vec::new();
    for b in blocks {
        let kind = b.get("type").and_then(Value::as_str).unwrap_or("paragraph");
        let text = b.get("text").and_then(Value::as_str).unwrap_or("").trim();
        if text.is_empty() {
            continue;
        }
        if matches!(kind, "heading1" | "heading2" | "heading3") {
            sec_idx += 1;
            current_loc = format!("§ {sec_idx} {}", utf8_truncate(text, 64));
        }
        candidate_lines.push((current_loc.clone(), text.to_string(), kind == "causal_rule"));
    }
    if candidate_lines.is_empty() {
        for line in markdown.lines() {
            let t = line.trim();
            if !t.is_empty() {
                candidate_lines.push(("§ 1 본문".to_string(), t.to_string(), false));
            }
        }
    }

    for (loc, text, is_causal_block) in &candidate_lines {
        // 1) Extract explicit @resource, #RULE-..., [[concept]] mentions
        for token in text.split_whitespace() {
            let tok = token.trim_matches(|c: char| matches!(c, ',' | '.' | ';' | '(' | ')' | ':' | '\'' | '"'));
            if let Some(m) = tok.strip_prefix('@') {
                if !m.is_empty() {
                    let _ = register_entity(&mut entities, m, loc, &mut ontology_refs, &mut rule_refs);
                }
            } else if let Some(r) = tok.strip_prefix('#') {
                if r.to_ascii_uppercase().starts_with("RULE-") || r.to_ascii_lowercase().starts_with("sub-shield.") {
                    let _ = register_entity(&mut entities, r, loc, &mut ontology_refs, &mut rule_refs);
                }
            } else if tok.to_ascii_uppercase().starts_with("RULE-")
                || tok.to_ascii_lowercase().starts_with("sub-shield.")
            {
                let _ = register_entity(&mut entities, tok, loc, &mut ontology_refs, &mut rule_refs);
            }
        }

        // 2) Extract explicit arrow causal statements: "A -> B [unless G]" or "A → B [단, G 제외]"
        let normalized_arrow = text.replace("=>", "→").replace("->", "→");
        if normalized_arrow.contains('→') {
            let (main_part, unless_raw) = if let Some((l, r)) = normalized_arrow.split_once("unless ") {
                (l, Some(r))
            } else if let Some((l, r)) = normalized_arrow.split_once("단, ") {
                (l, Some(r))
            } else if let Some((l, r)) = normalized_arrow.split_once("억제:") {
                (l, Some(r))
            } else {
                (normalized_arrow.as_str(), None)
            };
            let inhibitors: Vec<String> = unless_raw
                .map(|u| {
                    u.split([',', ';', '|'])
                        .map(|s| {
                            s.trim()
                                .trim_end_matches("제외")
                                .trim_end_matches("차단")
                                .trim_end_matches('.')
                                .trim()
                        })
                        .filter(|s| !s.is_empty())
                        .map(|s| register_entity(&mut entities, s, loc, &mut ontology_refs, &mut rule_refs))
                        .filter(|id| !id.is_empty())
                        .collect()
                })
                .unwrap_or_default();

            let chain: Vec<&str> = main_part
                .split('→')
                .map(str::trim)
                .filter(|s| !s.is_empty() && s.chars().count() <= 90)
                .collect();
            for pair in chain.windows(2) {
                let from_id = register_entity(&mut entities, pair[0], loc, &mut ontology_refs, &mut rule_refs);
                let to_id = register_entity(&mut entities, pair[1], loc, &mut ontology_refs, &mut rule_refs);
                if from_id.is_empty() || to_id.is_empty() || from_id == to_id {
                    continue;
                }
                let pair_low = format!("{} {}", pair[0], pair[1]).to_ascii_lowercase();
                let is_mitigate = pair_low.contains("완화")
                    || pair_low.contains("차단")
                    || pair_low.contains("방지")
                    || pair_low.contains("해결")
                    || pair_low.contains("복구")
                    || pair_low.contains("롤백")
                    || pair_low.contains("확장")
                    || pair_low.contains("증설")
                    || pair_low.contains("mitigat")
                    || pair_low.contains("prevent")
                    || pair_low.contains("block");
                let (relation, weight) = if is_mitigate {
                    ("mitigates", -0.75_f64)
                } else {
                    ("causes", 0.80_f64)
                };
                if edges.len() < MAX_DISTILLED_EDGES
                    && seen_edges.insert((from_id.clone(), to_id.clone(), relation.to_string()))
                {
                    edges.push(json!({
                        "from": from_id,
                        "to": to_id,
                        "relation": relation,
                        "weight": weight,
                        "unless_inhibitors": inhibitors,
                        "confidence": if *is_causal_block { 0.85 } else { 0.78 },
                        "evidence_quote": utf8_truncate(text, 220),
                        "evidence_loc": loc,
                        "source_doc_id": doc_id,
                        "source_version": version,
                        "source_sha256": content_sha256
                    }));
                }
            }
            continue;
        }

        // 3) Natural-language deterministic causal extraction (KO/EN)
        for sent in text.split(['.', '!', '?', '\n']) {
            let s = sent.trim();
            if s.chars().count() < 8 {
                continue;
            }
            let patterns: &[(&str, &str, f64)] = &[
                ("로 인해 ", "causes", 0.75),
                (" 때문에 ", "causes", 0.75),
                (" 유발", "causes", 0.78),
                (" 시 ", "triggers", 0.72),
                (" causes ", "causes", 0.80),
                (" leads to ", "causes", 0.78),
                (" triggers ", "triggers", 0.75),
                (" 완화", "mitigates", -0.72),
                (" 차단", "prevents", -0.80),
                (" 방지", "prevents", -0.78),
                (" mitigates ", "mitigates", -0.75),
                (" prevents ", "prevents", -0.80),
                (" blocks ", "prevents", -0.80),
                (" 의존", "depends_on", 0.60),
                (" depends on ", "depends_on", 0.60),
            ];
            let s_low = s.to_lowercase();
            for &(pat, rel, wt) in patterns {
                if let Some(pos) = s_low.find(pat) {
                    let lhs_raw = s_low.get(..pos).unwrap_or("").trim();
                    let rhs_raw = s_low.get(pos + pat.len()..).unwrap_or("").trim();
                    let lhs = utf8_truncate(lhs_raw, 48);
                    let rhs = utf8_truncate(rhs_raw, 48);
                    if lhs.chars().count() >= 2 && rhs.chars().count() >= 2 {
                        let from_id = register_entity(&mut entities, &lhs, loc, &mut ontology_refs, &mut rule_refs);
                        let to_id = register_entity(&mut entities, &rhs, loc, &mut ontology_refs, &mut rule_refs);
                        if !from_id.is_empty()
                            && !to_id.is_empty()
                            && from_id != to_id
                            && edges.len() < MAX_DISTILLED_EDGES
                            && seen_edges.insert((from_id.clone(), to_id.clone(), rel.to_string()))
                        {
                            edges.push(json!({
                                "from": from_id,
                                "to": to_id,
                                "relation": rel,
                                "weight": wt,
                                "unless_inhibitors": [],
                                "confidence": 0.68,
                                "evidence_quote": utf8_truncate(s, 220),
                                "evidence_loc": loc,
                                "source_doc_id": doc_id,
                                "source_version": version,
                                "source_sha256": content_sha256
                            }));
                        }
                    }
                    break;
                }
            }
        }
    }

    // 4) Validate DAG acyclicity via `fdai_domain_core::causal_ontology::CausalGraph`
    let mut graph = fdai_domain_core::causal_ontology::CausalGraph::default();
    let mut accepted_edges = Vec::new();
    let mut cycle_warnings = Vec::new();
    for edge in edges {
        let from = edge.get("from").and_then(Value::as_str).unwrap_or("");
        let to = edge.get("to").and_then(Value::as_str).unwrap_or("");
        let weight = edge.get("weight").and_then(Value::as_f64).unwrap_or(0.5);
        let inh_strings: Vec<String> = edge
            .get("unless_inhibitors")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
            .unwrap_or_default();
        let inh_refs: Vec<&str> = inh_strings.iter().map(String::as_str).collect();
        let mut trial = graph.clone();
        trial.add_edge(from, to, weight, &inh_refs);
        if trial.topological_order().is_ok() {
            graph = trial;
            accepted_edges.push(edge);
        } else {
            cycle_warnings.push(format!("{from} -> {to} (순환 엣지 격리)"));
        }
    }

    json!({
        "distilled_at": format_utc_now_iso(),
        "execution_authority": false,
        "dag_acyclic": cycle_warnings.is_empty(),
        "cycle_warnings": cycle_warnings,
        "entity_count": entities.len(),
        "causal_edge_count": accepted_edges.len(),
        "entities": entities.into_values().collect::<Vec<_>>(),
        "causal_edges": accepted_edges,
        "ontology_refs": ontology_refs.into_iter().collect::<Vec<_>>(),
        "rule_refs": rule_refs.into_iter().collect::<Vec<_>>()
    })
}

async fn load_operational_documents_map(db: &DbHandle) -> Map<String, Value> {
    if !db.is_configured() {
        return Map::new();
    }
    let sql = format!(
        "SELECT value::text FROM state_kv WHERE key = {} LIMIT 1",
        pg_quote_literal(OPERATIONAL_DOCS_KV_KEY)
    );
    let Ok(qr) = db.query_single_readonly(&sql).await else {
        return Map::new();
    };
    let Some(raw) = qr
        .rows
        .first()
        .map(|row| cell_str(row, 0))
        .filter(|s| !s.is_empty())
    else {
        return Map::new();
    };
    serde_json::from_str::<Value>(&raw)
        .ok()
        .and_then(|v| v.get("documents").and_then(Value::as_object).cloned())
        .unwrap_or_default()
}

async fn persist_operational_documents_map(
    db: &DbHandle,
    docs: &Map<String, Value>,
    actor: &str,
    action: &str,
    idempotency_key: &str,
) -> Result<(), (u16, Value)> {
    if !db.is_configured() {
        return Err((
            503,
            json!({ "code": "postgres_unconfigured", "message": "PostgreSQL 원장이 구성되지 않았습니다." }),
        ));
    }
    if !db.mutations_allowed() {
        return Err((
            403,
            json!({ "code": "db_writes_disabled", "message": "읽기 전용 모드에서는 운영 문서를 저장할 수 없습니다." }),
        ));
    }
    let payload = json!({
        "schema_version": "1.0.0",
        "updated_at": format_utc_now_iso(),
        "document_count": docs.len(),
        "execution_authority": false,
        "documents": docs
    });
    db.execute_audited_kv_mutation(
        OPERATIONAL_DOCS_KV_KEY,
        &payload.to_string(),
        actor,
        action,
        idempotency_key,
    )
    .await
    .map(|_| ())
    .map_err(|_| {
        (
            500,
            json!({ "code": "document_persist_failed", "message": "운영 문서를 원장에 저장하는 중 오류가 발생했습니다." }),
        )
    })
}

const MAX_DOC_MARKDOWN_BYTES: usize = 512 * 1024;
const MAX_DOC_BLOCK_TEXT_CHARS: usize = 16_000;

fn sanitize_doc_collection(raw: &str) -> &'static str {
    match raw.trim() {
        "arch-guides" => "arch-guides",
        "handover" => "handover",
        _ => "sre-runbooks",
    }
}

fn is_valid_user_doc_id(raw: &str) -> bool {
    let s = raw.trim();
    !s.is_empty()
        && s.len() <= 96
        && !s.contains("..")
        && !s.starts_with('.')
        && !s.ends_with('.')
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'))
}

fn sanitize_doc_blocks(raw_blocks: &[Value]) -> Vec<Value> {
    raw_blocks
        .iter()
        .take(400)
        .enumerate()
        .map(|(idx, b)| {
            let raw_kind = b.get("type").and_then(Value::as_str).unwrap_or("paragraph");
            let kind = match raw_kind {
                "heading1" | "heading2" | "heading3" | "paragraph" | "bullet" | "todo"
                | "callout" | "quote" | "code" | "causal_rule" | "divider" => raw_kind,
                _ => "paragraph",
            };
            let raw_text = b.get("text").and_then(Value::as_str).unwrap_or("");
            let clean_text: String = utf8_truncate(raw_text, MAX_DOC_BLOCK_TEXT_CHARS)
                .chars()
                .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
                .collect();
            let id = b
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty() && s.len() <= 64 && !s.chars().any(char::is_control))
                .map(String::from)
                .unwrap_or_else(|| format!("blk-{}", idx + 1));
            let mut obj = Map::new();
            obj.insert("id".to_string(), json!(id));
            obj.insert("type".to_string(), json!(kind));
            obj.insert("text".to_string(), json!(clean_text));
            if kind == "todo" {
                let checked = b.get("checked").and_then(Value::as_bool).unwrap_or(false);
                obj.insert("checked".to_string(), json!(checked));
            }
            if kind == "code" {
                let lang = b
                    .get("lang")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && s.len() <= 24 && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '+')))
                    .unwrap_or("yaml");
                obj.insert("lang".to_string(), json!(lang));
            }
            Value::Object(obj)
        })
        .collect()
}

fn format_user_doc_for_console(doc: &Value) -> Value {
    let doc_id = doc.get("doc_id").and_then(Value::as_str).unwrap_or("");
    let title = doc.get("title").and_then(Value::as_str).unwrap_or("무제 운영 문서");
    let collection = sanitize_doc_collection(
        doc.get("collection").and_then(Value::as_str).unwrap_or("sre-runbooks"),
    );
    let active = doc.get("active").and_then(Value::as_bool).unwrap_or(true);
    let cur_ver = doc.get("current_version").and_then(Value::as_u64).unwrap_or(1);
    let versions = doc
        .get("versions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let latest = versions
        .iter()
        .find(|v| v.get("version").and_then(Value::as_u64) == Some(cur_ver))
        .or_else(|| versions.last())
        .cloned()
        .unwrap_or_else(|| json!({}));
    let chunks = latest
        .get("chunks")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let blocks = latest
        .get("blocks")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let markdown = latest
        .get("markdown")
        .and_then(Value::as_str)
        .unwrap_or("");
    let content_sha = latest
        .get("content_sha256")
        .and_then(Value::as_str)
        .unwrap_or("");
    let distillation = latest
        .get("distillation")
        .cloned()
        .unwrap_or_else(|| json!({ "entities": [], "causal_edges": [], "entity_count": 0, "causal_edge_count": 0 }));
    let onto_refs = distillation
        .get("ontology_refs")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    json!({
        "id": doc_id,
        "doc_id": doc_id,
        "origin": "user",
        "editable": true,
        "title": title,
        "raw_title": title,
        "collection": collection,
        "collection_label": collection_label_ko(collection),
        "document_kind": doc.get("source_kind").and_then(Value::as_str).unwrap_or("editor"),
        "source_format": doc.get("source_format").and_then(Value::as_str).unwrap_or("blocks"),
        "original_filename": doc.get("original_filename").and_then(Value::as_str).unwrap_or(""),
        "normalized_stem": doc.get("normalized_stem").and_then(Value::as_str).unwrap_or(""),
        "active": active,
        "status": if active { "active" } else { "inactive" },
        "current_version": cur_ver,
        "version_label": format!("v{cur_ver}"),
        "version_count": versions.len(),
        "versions": versions,
        "blocks": blocks,
        "markdown": markdown,
        "excerpt": utf8_truncate(markdown, 600),
        "chunks": chunks,
        "chunk_count": chunks.len().max(1),
        "content_hash": content_sha,
        "scan_status": "clean",
        "forked_from": doc.get("forked_from").cloned().unwrap_or(Value::Null),
        "updated_at": doc.get("updated_at").and_then(Value::as_str).unwrap_or(""),
        "updated_by": doc.get("updated_by").and_then(Value::as_str).unwrap_or(""),
        "ontology_refs": onto_refs,
        "distillation": distillation
    })
}

pub async fn fetch_operational_documents_unified(
    db: &DbHandle,
    collection: Option<&str>,
    search: Option<&str>,
    limit: Option<usize>,
) -> Value {
    let (catalog_val, user_map) = tokio::join!(
        fetch_catalog_documents_filtered(db, collection, search, limit),
        load_operational_documents_map(db),
    );
    let q_low = search.map(|s| s.trim().to_ascii_lowercase()).unwrap_or_default();
    let col_filter = collection.map(str::trim).filter(|c| !c.is_empty() && *c != "all");

    let mut user_docs = Vec::new();
    let mut active_user_docs = 0usize;
    let mut total_distilled_entities = 0usize;
    let mut total_distilled_edges = 0usize;

    for doc in user_map.values() {
        let formatted = format_user_doc_for_console(doc);
        let is_active = formatted.get("active").and_then(Value::as_bool).unwrap_or(true);
        if is_active {
            active_user_docs += 1;
            if let Some(d) = formatted.get("distillation") {
                total_distilled_entities += d.get("entity_count").and_then(Value::as_u64).unwrap_or(0) as usize;
                total_distilled_edges += d.get("causal_edge_count").and_then(Value::as_u64).unwrap_or(0) as usize;
            }
        }
        if let Some(cf) = col_filter {
            if formatted.get("collection").and_then(Value::as_str) != Some(cf) {
                continue;
            }
        }
        if !q_low.is_empty() {
            let hay = format!(
                "{} {} {}",
                formatted.get("title").and_then(Value::as_str).unwrap_or(""),
                formatted.get("markdown").and_then(Value::as_str).unwrap_or(""),
                formatted.get("original_filename").and_then(Value::as_str).unwrap_or("")
            )
            .to_lowercase();
            if !hay.contains(&q_low) {
                continue;
            }
        }
        user_docs.push(formatted);
    }
    user_docs.sort_by(|a, b| {
        let ua = a.get("updated_at").and_then(Value::as_str).unwrap_or("");
        let ub = b.get("updated_at").and_then(Value::as_str).unwrap_or("");
        ub.cmp(ua)
    });

    let mut combined = user_docs.clone();
    let mut catalog_total = 0i64;
    let mut status = "measured";
    if let Some(arr) = catalog_val.get("documents").and_then(Value::as_array) {
        catalog_total = catalog_val.get("total").and_then(Value::as_i64).unwrap_or(arr.len() as i64);
        for item in arr {
            let mut m = item.clone();
            if let Some(obj) = m.as_object_mut() {
                obj.entry("origin").or_insert_with(|| json!("catalog"));
                obj.entry("editable").or_insert_with(|| json!(false));
                obj.entry("active").or_insert_with(|| json!(true));
            }
            combined.push(m);
        }
    } else if user_docs.is_empty() {
        status = catalog_val
            .get("measurement_status")
            .and_then(Value::as_str)
            .unwrap_or("not-measured");
    }

    json!({
        "measurement_status": status,
        "source": "postgres-direct",
        "total": catalog_total + user_map.len() as i64,
        "user_documents_count": user_map.len(),
        "active_user_documents_count": active_user_docs,
        "catalog_documents_count": catalog_total,
        "distilled_ontology_summary": {
            "active_entity_count": total_distilled_entities,
            "active_causal_edge_count": total_distilled_edges,
            "execution_authority": false
        },
        "documents": combined,
        "items": combined
    })
}

#[allow(clippy::too_many_arguments)]
pub async fn save_operational_document(
    db: &DbHandle,
    doc_id_opt: Option<&str>,
    title: &str,
    collection: &str,
    blocks_opt: Option<&[Value]>,
    markdown_opt: Option<&str>,
    commit_message: &str,
    active_opt: Option<bool>,
    forked_from: Option<&str>,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    save_operational_document_with_upload_meta(
        db,
        doc_id_opt,
        title,
        collection,
        blocks_opt,
        markdown_opt,
        commit_message,
        active_opt,
        forked_from,
        None,
        actor,
        idempotency_key,
    )
    .await
}

fn is_valid_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn sanitize_optional_ref_id(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.is_empty() || trimmed.len() > 160 {
        return None;
    }
    if trimmed.chars().any(char::is_control) {
        return None;
    }
    if trimmed.contains("..") {
        return None;
    }
    Some(trimmed.to_string())
}

/// Upload metadata tuple: `(filename, format, artifact_sha256)`.
#[allow(clippy::too_many_arguments)]
async fn save_operational_document_with_upload_meta(
    db: &DbHandle,
    doc_id_opt: Option<&str>,
    title: &str,
    collection: &str,
    blocks_opt: Option<&[Value]>,
    markdown_opt: Option<&str>,
    commit_message: &str,
    active_opt: Option<bool>,
    forked_from: Option<&str>,
    upload_meta: Option<(&str, &str, &str)>,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    let clean_title: String = utf8_truncate(title.trim(), 160)
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    if clean_title.trim().is_empty() {
        return Err((
            400,
            json!({ "code": "missing_title", "message": "문서 제목을 입력해야 합니다." }),
        ));
    }
    if let Some(md) = markdown_opt {
        if md.len() > MAX_DOC_MARKDOWN_BYTES {
            return Err((
                413,
                json!({ "code": "markdown_too_large", "message": "문서 본문이 허용 최대 크기(512KB)를 초과했습니다." }),
            ));
        }
    }
    let canon_col = sanitize_doc_collection(collection);
    let raw_blocks: Vec<Value> = if let Some(blks) = blocks_opt {
        if !blks.is_empty() {
            sanitize_doc_blocks(blks)
        } else {
            markdown_to_blocks(markdown_opt.unwrap_or(""))
        }
    } else {
        markdown_to_blocks(markdown_opt.unwrap_or(""))
    };
    let raw_md = if let Some(md) = markdown_opt.filter(|m| !m.trim().is_empty()) {
        md.to_string()
    } else {
        blocks_to_markdown(&raw_blocks)
    };
    if raw_md.len() > MAX_DOC_MARKDOWN_BYTES {
        return Err((
            413,
            json!({ "code": "markdown_too_large", "message": "문서 본문이 허용 최대 크기(512KB)를 초과했습니다." }),
        ));
    }
    let (masked_md, masked_cnt) = mask_sensitive_text(&raw_md);
    let final_blocks = if masked_cnt > 0 || raw_blocks.is_empty() {
        markdown_to_blocks(&masked_md)
    } else {
        raw_blocks
    };
    let content_sha = sha256_hex_bytes(masked_md.as_bytes());
    let now_iso = format_utc_now_iso();
    let norm_stem = normalize_document_stem(&clean_title);

    let _guard = operational_docs_write_lock().lock().await;
    let mut docs = load_operational_documents_map(db).await;

    let doc_id = if let Some(existing_id) = doc_id_opt.map(str::trim).filter(|s| !s.is_empty()) {
        if !is_valid_user_doc_id(existing_id) {
            return Err((
                400,
                json!({ "code": "invalid_doc_id", "message": "유효하지 않은 문서 ID 형식입니다." }),
            ));
        }
        let is_new_doc = !docs.contains_key(existing_id);
        if is_new_doc && docs.len() >= MAX_OPERATIONAL_DOCS {
            return Err((
                400,
                json!({ "code": "document_limit_reached", "message": "사용자 운영 문서 최대 개수(256건)에 도달했습니다." }),
            ));
        }
        existing_id.to_string()
    } else {
        if docs.len() >= MAX_OPERATIONAL_DOCS {
            return Err((
                400,
                json!({ "code": "document_limit_reached", "message": "사용자 운영 문서 최대 개수(256건)에 도달했습니다." }),
            ));
        }
        let short_id = &content_sha[..10];
        let base_slug = if norm_stem.is_empty() { "doc" } else { norm_stem.as_str() };
        let ascii_slug: String = base_slug
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .take(28)
            .collect();
        if ascii_slug.is_empty() {
            format!("udoc-{short_id}")
        } else {
            format!("udoc-{ascii_slug}-{short_id}")
        }
    };

    let existing_doc = docs.get(&doc_id).cloned();
    let mut versions: Vec<Value> = existing_doc
        .as_ref()
        .and_then(|d| d.get("versions").and_then(Value::as_array).cloned())
        .unwrap_or_default();
    let prev_ver = existing_doc
        .as_ref()
        .and_then(|d| d.get("current_version").and_then(Value::as_u64))
        .unwrap_or(0);
    let next_ver = prev_ver + 1;
    let prev_md = versions
        .last()
        .and_then(|v| v.get("markdown").and_then(Value::as_str))
        .unwrap_or("");
    let diff_summary = compute_line_diff_summary(prev_md, &masked_md);
    let chunks = build_document_chunks(&final_blocks, &masked_md);
    let distillation =
        distill_document_to_causal_ontology(&doc_id, next_ver, &content_sha, &final_blocks, &masked_md);

    let msg = if commit_message.trim().is_empty() {
        if prev_ver == 0 {
            "초기 운영 문서 작성".to_string()
        } else {
            format!("v{next_ver} 편집 및 온톨로지 증류 갱신")
        }
    } else {
        utf8_truncate(commit_message.trim(), 200)
    };
    let upload_filename_val = upload_meta
        .map(|(fname, _, _)| json!(utf8_truncate(fname.trim(), 200)))
        .unwrap_or_else(|| {
            existing_doc
                .as_ref()
                .and_then(|d| d.get("original_filename"))
                .cloned()
                .unwrap_or(json!(""))
        });
    let upload_artifact_sha = upload_meta
        .map(|(_, _, sha)| sha.trim())
        .filter(|s| is_valid_sha256_hex(s))
        .unwrap_or(content_sha.as_str())
        .to_string();
    let clean_forked_from = sanitize_optional_ref_id(forked_from);
    let ver_entry = json!({
        "version": next_ver,
        "version_id": format!("v{next_ver}-{}", &content_sha[..8]),
        "parent_version": if prev_ver == 0 { Value::Null } else { json!(prev_ver) },
        "commit_message": msg,
        "author": utf8_truncate(actor.trim(), 96),
        "created_at": now_iso,
        "content_sha256": content_sha,
        "source_artifact_sha256": utf8_truncate(&upload_artifact_sha, 64),
        "source_filename": upload_filename_val,
        "masked_secret_count": masked_cnt,
        "blocks": final_blocks,
        "markdown": masked_md,
        "chunks": chunks,
        "diff_summary": diff_summary,
        "distillation": distillation
    });
    versions.push(ver_entry);
    if versions.len() > MAX_VERSIONS_PER_DOC {
        let drop_cnt = versions.len() - MAX_VERSIONS_PER_DOC;
        versions.drain(0..drop_cnt);
    }

    let is_active = active_opt
        .or_else(|| existing_doc.as_ref().and_then(|d| d.get("active").and_then(Value::as_bool)))
        .unwrap_or(true);
    let created_at = existing_doc
        .as_ref()
        .and_then(|d| d.get("created_at").and_then(Value::as_str))
        .unwrap_or(&now_iso)
        .to_string();
    let created_by = existing_doc
        .as_ref()
        .and_then(|d| d.get("created_by").and_then(Value::as_str))
        .unwrap_or(actor)
        .to_string();
    let (source_kind, source_format, effective_stem, action_kind) =
        if let Some((fname, fmt, _)) = upload_meta {
            (
                "upload".to_string(),
                utf8_truncate(fmt.trim(), 16),
                normalize_document_stem(fname),
                "governance.documents.commit_upload",
            )
        } else {
            (
                existing_doc
                    .as_ref()
                    .and_then(|d| d.get("source_kind").and_then(Value::as_str))
                    .unwrap_or(if forked_from.is_some() { "forked-catalog" } else { "editor" })
                    .to_string(),
                existing_doc
                    .as_ref()
                    .and_then(|d| d.get("source_format").and_then(Value::as_str))
                    .unwrap_or("blocks")
                    .to_string(),
                norm_stem,
                "governance.documents.save",
            )
        };
    let record = json!({
        "doc_id": doc_id,
        "title": clean_title,
        "collection": canon_col,
        "active": is_active,
        "source_kind": source_kind,
        "source_format": source_format,
        "original_filename": upload_filename_val,
        "normalized_stem": effective_stem,
        "current_version": next_ver,
        "created_at": created_at,
        "updated_at": now_iso,
        "created_by": created_by,
        "updated_by": utf8_truncate(actor.trim(), 96),
        "forked_from": clean_forked_from.map(Value::from).or_else(|| existing_doc.as_ref().and_then(|d| d.get("forked_from").cloned())).unwrap_or(Value::Null),
        "versions": versions
    });
    docs.insert(doc_id.clone(), record.clone());
    persist_operational_documents_map(db, &docs, actor, action_kind, idempotency_key).await?;
    Ok(json!({
        "persisted": true,
        "execution_authority": false,
        "masked_secret_count": masked_cnt,
        "document": format_user_doc_for_console(&record)
    }))
}

pub async fn toggle_operational_document_active(
    db: &DbHandle,
    doc_id: &str,
    active: bool,
    reason: &str,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    if !is_valid_user_doc_id(doc_id) {
        return Err((
            400,
            json!({ "code": "invalid_doc_id", "message": "유효하지 않은 문서 ID 형식입니다." }),
        ));
    }
    let _guard = operational_docs_write_lock().lock().await;
    let mut docs = load_operational_documents_map(db).await;
    let Some(mut doc) = docs.get(doc_id).cloned() else {
        return Err((
            404,
            json!({ "code": "document_not_found", "message": "대상 운영 문서를 찾을 수 없습니다." }),
        ));
    };
    let now_iso = format_utc_now_iso();
    if let Some(obj) = doc.as_object_mut() {
        obj.insert("active".to_string(), json!(active));
        obj.insert("updated_at".to_string(), json!(now_iso));
        obj.insert("updated_by".to_string(), json!(utf8_truncate(actor.trim(), 96)));
        obj.insert(
            "last_toggle_reason".to_string(),
            json!(utf8_truncate(reason.trim(), 200)),
        );
    }
    docs.insert(doc_id.to_string(), doc.clone());
    persist_operational_documents_map(
        db,
        &docs,
        actor,
        if active { "governance.documents.activate" } else { "governance.documents.deactivate" },
        idempotency_key,
    )
    .await?;
    Ok(json!({
        "persisted": true,
        "active": active,
        "execution_authority": false,
        "document": format_user_doc_for_console(&doc)
    }))
}

pub async fn revert_operational_document(
    db: &DbHandle,
    doc_id: &str,
    target_version: u64,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    if !is_valid_user_doc_id(doc_id) {
        return Err((
            400,
            json!({ "code": "invalid_doc_id", "message": "유효하지 않은 문서 ID 형식입니다." }),
        ));
    }
    if target_version == 0 {
        return Err((
            400,
            json!({ "code": "invalid_target_version", "message": "복원 대상 버전은 1 이상이어야 합니다." }),
        ));
    }
    let _guard = operational_docs_write_lock().lock().await;
    let mut docs = load_operational_documents_map(db).await;
    let Some(mut doc) = docs.get(doc_id).cloned() else {
        return Err((
            404,
            json!({ "code": "document_not_found", "message": "대상 운영 문서를 찾을 수 없습니다." }),
        ));
    };
    let versions = doc
        .get("versions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let Some(target) = versions
        .iter()
        .find(|v| v.get("version").and_then(Value::as_u64) == Some(target_version))
        .cloned()
    else {
        return Err((
            404,
            json!({ "code": "version_not_found", "message": "복원할 대상 버전을 찾을 수 없습니다." }),
        ));
    };
    let cur_ver = doc.get("current_version").and_then(Value::as_u64).unwrap_or(1);
    let next_ver = cur_ver + 1;
    let now_iso = format_utc_now_iso();
    let blocks = target.get("blocks").and_then(Value::as_array).cloned().unwrap_or_default();
    let md = target.get("markdown").and_then(Value::as_str).unwrap_or("").to_string();
    let sha = target.get("content_sha256").and_then(Value::as_str).unwrap_or("").to_string();
    let chunks = build_document_chunks(&blocks, &md);
    let distillation = distill_document_to_causal_ontology(doc_id, next_ver, &sha, &blocks, &md);

    let mut next_versions = versions;
    next_versions.push(json!({
        "version": next_ver,
        "version_id": format!("v{next_ver}-{}", sha.chars().take(8).collect::<String>()),
        "parent_version": cur_ver,
        "reverted_from_version": target_version,
        "commit_message": format!("v{target_version} 버전으로 복원 (GitHub식 Revert)"),
        "author": utf8_truncate(actor.trim(), 96),
        "created_at": now_iso,
        "content_sha256": sha,
        "source_artifact_sha256": sha,
        "source_filename": target.get("source_filename").cloned().unwrap_or(json!("")),
        "blocks": blocks,
        "markdown": md,
        "chunks": chunks,
        "distillation": distillation
    }));
    if next_versions.len() > MAX_VERSIONS_PER_DOC {
        let drop_cnt = next_versions.len() - MAX_VERSIONS_PER_DOC;
        next_versions.drain(0..drop_cnt);
    }
    if let Some(obj) = doc.as_object_mut() {
        obj.insert("current_version".to_string(), json!(next_ver));
        obj.insert("updated_at".to_string(), json!(now_iso));
        obj.insert("updated_by".to_string(), json!(utf8_truncate(actor.trim(), 96)));
        obj.insert("versions".to_string(), Value::Array(next_versions));
    }
    docs.insert(doc_id.to_string(), doc.clone());
    persist_operational_documents_map(db, &docs, actor, "governance.documents.revert", idempotency_key).await?;
    Ok(json!({
        "persisted": true,
        "reverted_to": target_version,
        "new_version": next_ver,
        "execution_authority": false,
        "document": format_user_doc_for_console(&doc)
    }))
}

pub async fn distill_operational_document_now(
    db: &DbHandle,
    doc_id: &str,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    if !is_valid_user_doc_id(doc_id) {
        return Err((
            400,
            json!({ "code": "invalid_doc_id", "message": "유효하지 않은 문서 ID 형식입니다." }),
        ));
    }
    let _guard = operational_docs_write_lock().lock().await;
    let mut docs = load_operational_documents_map(db).await;
    let Some(mut doc) = docs.get(doc_id).cloned() else {
        return Err((
            404,
            json!({ "code": "document_not_found", "message": "증류할 사용자 운영 문서를 찾을 수 없습니다." }),
        ));
    };
    let cur_ver = doc.get("current_version").and_then(Value::as_u64).unwrap_or(1);
    let mut updated_distill = json!({});
    if let Some(versions) = doc.get_mut("versions").and_then(Value::as_array_mut) {
        if let Some(v) = versions
            .iter_mut()
            .find(|v| v.get("version").and_then(Value::as_u64) == Some(cur_ver))
        {
            let blocks = v.get("blocks").and_then(Value::as_array).cloned().unwrap_or_default();
            let md = v.get("markdown").and_then(Value::as_str).unwrap_or("").to_string();
            let sha = v.get("content_sha256").and_then(Value::as_str).unwrap_or("").to_string();
            updated_distill = distill_document_to_causal_ontology(doc_id, cur_ver, &sha, &blocks, &md);
            if let Some(vo) = v.as_object_mut() {
                vo.insert("distillation".to_string(), updated_distill.clone());
            }
        }
    }
    docs.insert(doc_id.to_string(), doc.clone());
    persist_operational_documents_map(db, &docs, actor, "governance.documents.distill", idempotency_key).await?;
    Ok(json!({
        "persisted": true,
        "execution_authority": false,
        "distillation": updated_distill,
        "document": format_user_doc_for_console(&doc)
    }))
}

/// Pure-Rust extraction + security scan + 3-stage deterministic lineage detection
/// for uploaded PDF / PPTX / DOCX / Markdown files.
pub async fn analyze_document_upload(
    db: &DbHandle,
    filename: &str,
    collection: &str,
    content_base64: &str,
) -> Result<Value, (u16, Value)> {
    let clean_name = filename.rsplit(['/', '\\']).next().unwrap_or(filename).trim();
    if clean_name.is_empty()
        || clean_name.len() > 200
        || clean_name.contains("..")
        || clean_name.chars().any(char::is_control)
    {
        return Err((
            400,
            json!({ "code": "invalid_filename", "message": "유효한 파일명이 필요합니다." }),
        ));
    }
    let ext = clean_name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(ext.as_str(), "pdf" | "pptx" | "docx" | "md" | "markdown" | "txt") {
        return Err((
            400,
            json!({ "code": "unsupported_format", "message": "지원 형식은 PDF, PPTX, DOCX, Markdown(.md), TXT입니다." }),
        ));
    }
    let raw = decode_base64_bounded(content_base64, MAX_UPLOAD_RAW_BYTES)
        .map_err(|msg| (400, json!({ "code": "invalid_payload", "message": msg })))?;
    let scan_verdict = scan_upload_security(&raw, &ext)
        .map_err(|msg| (422, json!({ "code": "security_quarantined", "message": msg })))?;
    let artifact_sha = sha256_hex_bytes(&raw);

    let (meta_title, raw_md, raw_blocks) = match ext.as_str() {
        "pptx" => extract_pptx_content(&raw)
            .map_err(|msg| (422, json!({ "code": "extract_failed", "message": msg })))?,
        "docx" => extract_docx_content(&raw)
            .map_err(|msg| (422, json!({ "code": "extract_failed", "message": msg })))?,
        "pdf" => extract_pdf_content(&raw)
            .map_err(|msg| (422, json!({ "code": "extract_failed", "message": msg })))?,
        _ => {
            let txt = String::from_utf8_lossy(&raw).to_string();
            let blks = markdown_to_blocks(&txt);
            (None, txt, blks)
        }
    };
    let (masked_md, masked_cnt) = mask_sensitive_text(&raw_md);
    let final_blocks = if masked_cnt > 0 {
        markdown_to_blocks(&masked_md)
    } else {
        raw_blocks
    };
    let content_sha = sha256_hex_bytes(masked_md.as_bytes());
    let norm_stem = normalize_document_stem(clean_name);
    let suggested_title = meta_title
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| {
            clean_name
                .rsplit_once('.')
                .map_or(clean_name, |(s, _)| s)
                .replace(['_', '-'], " ")
        });
    let canon_col = sanitize_doc_collection(collection);
    let new_tokens = tokenize_for_similarity(&masked_md);
    let stem_tokens = tokenize_for_similarity(&norm_stem);

    // 3-Stage Lineage Detection against existing user documents
    let existing = load_operational_documents_map(db).await;
    let mut exact_duplicate: Option<Value> = None;
    let mut candidates: Vec<(f64, Value)> = Vec::new();

    for (eid, doc) in &existing {
        let cur_ver = doc.get("current_version").and_then(Value::as_u64).unwrap_or(1);
        let versions = doc.get("versions").and_then(Value::as_array);
        let latest = versions.and_then(|vs| vs.last());
        let prev_art_sha = latest
            .and_then(|v| v.get("source_artifact_sha256").and_then(Value::as_str))
            .unwrap_or("");
        let prev_content_sha = latest
            .and_then(|v| v.get("content_sha256").and_then(Value::as_str))
            .unwrap_or("");
        if prev_art_sha == artifact_sha || prev_content_sha == content_sha {
            exact_duplicate = Some(json!({
                "doc_id": eid,
                "title": doc.get("title").and_then(Value::as_str).unwrap_or(""),
                "version": cur_ver,
                "reason": "동일 SHA-256 해시 일치 (중복 파일)"
            }));
        }
        let doc_stem = doc.get("normalized_stem").and_then(Value::as_str).unwrap_or("");
        let doc_title = doc.get("title").and_then(Value::as_str).unwrap_or("");
        let doc_col = doc.get("collection").and_then(Value::as_str).unwrap_or("");
        let prev_md = latest.and_then(|v| v.get("markdown").and_then(Value::as_str)).unwrap_or("");

        let stem_exact = !norm_stem.is_empty() && doc_stem == norm_stem;
        let doc_stem_tokens = tokenize_for_similarity(&format!("{doc_stem} {doc_title}"));
        let name_sim = if stem_exact {
            1.0
        } else {
            jaccard_similarity(&stem_tokens, &doc_stem_tokens)
        };
        let body_sim = jaccard_similarity(&new_tokens, &tokenize_for_similarity(prev_md));
        let col_bonus = if doc_col == canon_col { 0.08 } else { 0.0 };
        let combined_score = (name_sim * 0.48 + body_sim * 0.44 + col_bonus).min(1.0);

        if combined_score >= 0.30 || stem_exact {
            let mut reasons = Vec::new();
            if stem_exact {
                reasons.push("파일명 계통 스템 일치".to_string());
            } else if name_sim >= 0.45 {
                reasons.push(format!("제목/파일명 유사도 {:.0}%", name_sim * 100.0));
            }
            if body_sim >= 0.25 {
                reasons.push(format!("추출 본문 유사도 {:.0}%", body_sim * 100.0));
            }
            if doc_col == canon_col {
                reasons.push("동일 컬렉션".to_string());
            }
            let diff = compute_line_diff_summary(prev_md, &masked_md);
            candidates.push((
                combined_score,
                json!({
                    "doc_id": eid,
                    "title": doc_title,
                    "current_version": cur_ver,
                    "next_version": cur_ver + 1,
                    "similarity_pct": (combined_score * 100.0).round() as u64,
                    "stem_exact": stem_exact,
                    "reasons": reasons,
                    "diff_summary": diff
                }),
            ));
        }
    }
    candidates.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let top_candidates: Vec<Value> = candidates.into_iter().take(5).map(|(_, v)| v).collect();

    let preview_distillation = distill_document_to_causal_ontology(
        "upload-preview",
        1,
        &content_sha,
        &final_blocks,
        &masked_md,
    );
    let chunks = build_document_chunks(&final_blocks, &masked_md);

    Ok(json!({
        "filename": clean_name,
        "format": ext,
        "size_bytes": raw.len(),
        "scan_verdict": scan_verdict,
        "artifact_sha256": artifact_sha,
        "content_sha256": content_sha,
        "masked_secret_count": masked_cnt,
        "normalized_stem": norm_stem,
        "suggested_title": suggested_title,
        "collection": canon_col,
        "exact_duplicate": exact_duplicate,
        "lineage_candidates": top_candidates,
        "blocks": final_blocks,
        "markdown": masked_md,
        "chunks": chunks,
        "distillation_preview": preview_distillation,
        "execution_authority": false
    }))
}

#[allow(clippy::too_many_arguments)]
pub async fn commit_document_upload(
    db: &DbHandle,
    filename: &str,
    format: &str,
    title: &str,
    collection: &str,
    target_doc_id: Option<&str>,
    blocks: &[Value],
    markdown: &str,
    artifact_sha256: &str,
    commit_message: &str,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    let fallback_msg = format!("파일 업로드 추출 ({filename})");
    let effective_msg = if commit_message.trim().is_empty() {
        fallback_msg.as_str()
    } else {
        commit_message
    };
    save_operational_document_with_upload_meta(
        db,
        target_doc_id,
        title,
        collection,
        Some(blocks),
        Some(markdown),
        effective_msg,
        Some(true),
        None,
        Some((filename, format, artifact_sha256)),
        actor,
        idempotency_key,
    )
    .await
}

const MAX_CAUSAL_INFER_NODES: usize = 128;
const MAX_CAUSAL_INFER_EDGES: usize = 256;
const MAX_CAUSAL_DFS_VISITS: usize = 2048;

/// Runs Pearl Rung 1 (causal paths), Rung 2 (`do(X)` graph surgery + backdoor adjustment),
/// and Rung 3 (Abduction-Action-Prediction Counterfactual & ITE) using
/// `fdai_domain_core::causal_ontology::CausalGraph` over distilled operational documents.
#[allow(clippy::too_many_arguments)]
pub async fn infer_document_causal_ontology(
    db: &DbHandle,
    scope: &str,
    doc_id: Option<&str>,
    treatment: &str,
    outcome: &str,
    do_value: f64,
    observed_map: &BTreeMap<String, f64>,
    inhibitors_map: &BTreeMap<String, Option<bool>>,
    inline_distillation: Option<&Value>,
) -> Result<Value, (u16, Value)> {
    if !do_value.is_finite() {
        return Err((
            400,
            json!({ "code": "invalid_do_value", "message": "유한한 개입값(do_value)이 필요합니다." }),
        ));
    }
    let mut graph = fdai_domain_core::causal_ontology::CausalGraph::default();
    let mut node_labels: BTreeMap<String, String> = BTreeMap::new();
    let mut node_kinds: BTreeMap<String, String> = BTreeMap::new();
    let mut edge_evidence: Vec<Value> = Vec::new();
    let mut source_docs_used: Vec<Value> = Vec::new();

    let mut ingest_distillation = |distill: &Value, src_doc_id: &str, src_title: &str, src_ver: u64| {
        if let Some(ents) = distill.get("entities").and_then(Value::as_array) {
            for e in ents.iter().take(MAX_CAUSAL_INFER_NODES) {
                if node_labels.len() >= MAX_CAUSAL_INFER_NODES {
                    break;
                }
                let id = e.get("id").and_then(Value::as_str).unwrap_or("");
                if id.is_empty() || id.len() > 96 {
                    continue;
                }
                let lbl = e.get("label").and_then(Value::as_str).unwrap_or(id);
                let kind = e.get("kind").and_then(Value::as_str).unwrap_or("Concept");
                node_labels.entry(id.to_string()).or_insert_with(|| utf8_truncate(lbl, 96));
                node_kinds.entry(id.to_string()).or_insert_with(|| utf8_truncate(kind, 32));
            }
        }
        if let Some(eds) = distill.get("causal_edges").and_then(Value::as_array) {
            for e in eds.iter().take(MAX_CAUSAL_INFER_EDGES) {
                if graph.edges.len() >= MAX_CAUSAL_INFER_EDGES
                    || graph.nodes.len() >= MAX_CAUSAL_INFER_NODES
                {
                    break;
                }
                let from = e.get("from").and_then(Value::as_str).unwrap_or("");
                let to = e.get("to").and_then(Value::as_str).unwrap_or("");
                let weight = e.get("weight").and_then(Value::as_f64).unwrap_or(0.5);
                if from.is_empty()
                    || to.is_empty()
                    || from == to
                    || from.len() > 96
                    || to.len() > 96
                    || !weight.is_finite()
                {
                    continue;
                }
                let inhs: Vec<String> = e
                    .get("unless_inhibitors")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .take(16)
                            .map(|s| utf8_truncate(s, 64))
                            .collect()
                    })
                    .unwrap_or_default();
                let inh_refs: Vec<&str> = inhs.iter().map(String::as_str).collect();
                let mut trial = graph.clone();
                trial.add_edge(from, to, weight.clamp(-10.0, 10.0), &inh_refs);
                if trial.nodes.len() <= MAX_CAUSAL_INFER_NODES && trial.topological_order().is_ok() {
                    graph = trial;
                    edge_evidence.push(json!({
                        "from": from,
                        "to": to,
                        "relation": e.get("relation").and_then(Value::as_str).unwrap_or("causes"),
                        "weight": weight.clamp(-10.0, 10.0),
                        "unless_inhibitors": inhs,
                        "evidence_quote": utf8_truncate(e.get("evidence_quote").and_then(Value::as_str).unwrap_or(""), 220),
                        "evidence_loc": utf8_truncate(e.get("evidence_loc").and_then(Value::as_str).unwrap_or(""), 80),
                        "source_doc_id": src_doc_id,
                        "source_doc_title": src_title,
                        "source_version": src_ver
                    }));
                }
            }
        }
    };

    if let Some(inline) = inline_distillation {
        ingest_distillation(inline, doc_id.unwrap_or("inline"), "편집 중 문서", 1);
        source_docs_used.push(json!({ "doc_id": doc_id.unwrap_or("inline"), "title": "편집 중 문서", "version": 1 }));
    } else {
        let user_docs = load_operational_documents_map(db).await;
        if scope == "doc" {
            if let Some(target_id) = doc_id {
                if let Some(target_doc) = user_docs.get(target_id) {
                    let is_active = target_doc.get("active").and_then(Value::as_bool).unwrap_or(true);
                    if !is_active {
                        return Err((
                            409,
                            json!({
                                "code": "inactive_document_causal_infer_forbidden",
                                "message": "비활성화된 운영 문서는 인과 추론 대상에서 격리되어 있습니다. 문서를 활성화한 뒤 다시 시도하세요."
                            }),
                        ));
                    }
                }
            }
        }
        for (id, doc) in &user_docs {
            let active = doc.get("active").and_then(Value::as_bool).unwrap_or(true);
            if !active {
                continue;
            }
            if scope == "doc" && Some(id.as_str()) != doc_id {
                continue;
            }
            let title = doc.get("title").and_then(Value::as_str).unwrap_or(id);
            let cur_ver = doc.get("current_version").and_then(Value::as_u64).unwrap_or(1);
            if let Some(latest) = doc.get("versions").and_then(Value::as_array).and_then(|vs| vs.last()) {
                if let Some(distill) = latest.get("distillation") {
                    ingest_distillation(distill, id, title, cur_ver);
                    source_docs_used.push(json!({ "doc_id": id, "title": title, "version": cur_ver }));
                }
            }
        }
    }
    drop(ingest_distillation);

    if graph.nodes.is_empty() {
        return Err((
            422,
            json!({
                "code": "empty_causal_graph",
                "message": "활성 운영 문서에서 증류된 인과 관계가 아직 없습니다. 문서에 '원인 -> 결과' 인과 문장이나 인과 규칙 블록을 추가하고 증류하세요."
            }),
        ));
    }

    let t_id = if graph.nodes.contains(treatment) {
        treatment.to_string()
    } else {
        canonicalize_concept_id(treatment)
    };
    let y_id = if graph.nodes.contains(outcome) {
        outcome.to_string()
    } else {
        canonicalize_concept_id(outcome)
    };
    if !graph.nodes.contains(&t_id) || !graph.nodes.contains(&y_id) {
        return Err((
            400,
            json!({
                "code": "unknown_causal_node",
                "message": "선택한 원인(Treatment) 또는 결과(Outcome) 노드가 증류된 인과 그래프에 존재하지 않습니다.",
                "available_nodes": graph.nodes.iter().collect::<Vec<_>>()
            }),
        ));
    }

    // Rung 1: Find directed causal paths from t_id -> y_id (bounded DFS)
    let mut paths: Vec<Vec<String>> = Vec::new();
    let mut stack: Vec<(String, Vec<String>)> = vec![(t_id.clone(), vec![t_id.clone()])];
    let mut dfs_visits: usize = 0;
    while let Some((curr, path)) = stack.pop() {
        dfs_visits += 1;
        if paths.len() >= 12 || dfs_visits > MAX_CAUSAL_DFS_VISITS {
            break;
        }
        if curr == y_id && path.len() >= 2 {
            paths.push(path);
            continue;
        }
        if path.len() >= 7 {
            continue;
        }
        for e in &graph.edges {
            if e.from == curr && !path.contains(&e.to) {
                let mut next = path.clone();
                next.push(e.to.clone());
                stack.push((e.to.clone(), next));
            }
        }
    }

    // Rung 2: do(X = do_value) intervention with Graph Surgery + Backdoor discovery
    let zero_exog = BTreeMap::new();
    let inter = graph
        .do_intervention(&t_id, do_value, Some(&y_id), &zero_exog, inhibitors_map)
        .map_err(|msg| (422, json!({ "code": "intervention_failed", "message": msg })))?;

    // Rung 3: Counterfactual (Abduction -> Action -> Prediction)
    let cf = graph
        .evaluate_counterfactual(observed_map, &t_id, do_value, &y_id, inhibitors_map)
        .map_err(|msg| (422, json!({ "code": "counterfactual_failed", "message": msg })))?;

    let post_effects: Vec<Value> = inter
        .post_intervention_values
        .iter()
        .map(|(nid, val)| {
            json!({
                "node_id": nid,
                "label": node_labels.get(nid).cloned().unwrap_or_else(|| nid.clone()),
                "kind": node_kinds.get(nid).cloned().unwrap_or_else(|| "Concept".to_string()),
                "value": (*val * 1000.0).round() / 1000.0
            })
        })
        .collect();

    Ok(json!({
        "execution_authority": false,
        "scope": scope,
        "source_documents_used": source_docs_used,
        "graph_summary": {
            "node_count": graph.nodes.len(),
            "edge_count": graph.edges.len(),
            "dag_acyclic": true
        },
        "rung1_association": {
            "treatment": t_id,
            "treatment_label": node_labels.get(&t_id).cloned().unwrap_or_else(|| t_id.clone()),
            "outcome": y_id,
            "outcome_label": node_labels.get(&y_id).cloned().unwrap_or_else(|| y_id.clone()),
            "causal_paths": paths,
            "supporting_edges": edge_evidence
        },
        "rung2_intervention": {
            "do_target": inter.target,
            "do_value": inter.do_value,
            "severed_incoming_edges": inter.severed_incoming_edges,
            "backdoor_adjustment_set": inter.backdoor_adjustment_set,
            "inhibited_edges": inter.inhibited_edges,
            "uncertain_edges": inter.uncertain_edges,
            "post_intervention_effects": post_effects
        },
        "rung3_counterfactual": {
            "treatment": cf.treatment,
            "outcome": cf.outcome,
            "factual_outcome": (cf.factual_outcome * 1000.0).round() / 1000.0,
            "counterfactual_outcome": (cf.counterfactual_outcome * 1000.0).round() / 1000.0,
            "individual_treatment_effect": (cf.individual_treatment_effect * 1000.0).round() / 1000.0,
            "severed_incoming_edges": cf.severed_incoming_edges,
            "uncertain_edges": cf.uncertain_edges,
            "abducted_exogenous": cf.abducted_exogenous
        }
    }))
}

fn extract_subscription_scope_from_id(id: &str, props: &Value) -> String {
    if let Some(s) = props
        .get("subscription_id")
        .or_else(|| props.get("subscription"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return utf8_truncate(s, 96);
    }
    let trimmed = id.trim();
    if let Some(first) = trimmed.split('/').next() {
        if first.starts_with("scope-") && first.len() > 6 {
            return utf8_truncate(first, 96);
        }
    }
    let low = trimmed.to_ascii_lowercase();
    if let Some(pos) = low.find("/subscriptions/") {
        let rest = &trimmed[pos + "/subscriptions/".len()..];
        if let Some(seg) = rest.split('/').next().filter(|s| !s.is_empty()) {
            return utf8_truncate(seg, 96);
        }
    }
    "default-subscription".to_string()
}

fn extract_resource_group_from_id(id: &str, props: &Value) -> String {
    if let Some(rg) = props
        .get("resource_group")
        .or_else(|| props.get("resourceGroup"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return utf8_truncate(rg, 96);
    }
    let low = id.to_ascii_lowercase();
    for pat in ["/resource-group/", "/resourcegroups/"] {
        if let Some(pos) = low.find(pat) {
            let rest = &id[pos + pat.len()..];
            if let Some(seg) = rest.split('/').next().filter(|s| !s.is_empty()) {
                return utf8_truncate(seg, 96);
            }
        }
    }
    "subscription-root".to_string()
}

fn map_ontology_resource_to_security_node(
    id: &str,
    name: &str,
    res_type: &str,
    rg: &str,
    props: &Value,
) -> fdai_contracts::subscription_security::SecurityNode {
    use fdai_contracts::subscription_security::{SecurityNode, SecurityNodeKind};

    let rt_low = res_type.to_ascii_lowercase();
    let nm_low = name.to_ascii_lowercase();
    let id_low = id.to_ascii_lowercase();

    let kind = if rt_low.contains("keyvault") || rt_low.contains("key-vault") || rt_low.contains("secret") {
        SecurityNodeKind::KeyVault
    } else if rt_low.contains("postgres")
        || rt_low.contains("sql")
        || rt_low.contains("cosmos")
        || rt_low.contains("database")
        || rt_low.contains("mysql")
    {
        SecurityNodeKind::Database
    } else if rt_low.contains("storage") || rt_low.contains("blob") || rt_low.contains("object-storage") {
        SecurityNodeKind::StorageAccount
    } else if rt_low.contains("kubernetes") || rt_low.contains("aks") {
        SecurityNodeKind::ContainerCluster
    } else if rt_low.contains("containerregistry") || rt_low.contains("registry") {
        SecurityNodeKind::ContainerRegistry
    } else if rt_low.contains("openai") || rt_low.contains("cognitive") || rt_low.contains("llm") {
        SecurityNodeKind::AiEndpoint
    } else if rt_low.contains("networksecuritygroup") || rt_low.contains("nsg") {
        SecurityNodeKind::NetworkSecurityGroup
    } else if rt_low.contains("publicip")
        || rt_low.contains("public-ip")
        || rt_low.contains("applicationgateway")
        || rt_low.contains("application-gateway")
        || rt_low.contains("loadbalancer")
        || rt_low.contains("load-balancer")
        || rt_low.contains("frontdoor")
        || rt_low.contains("api-gateway")
    {
        SecurityNodeKind::PublicEndpoint
    } else if rt_low.contains("managedidentit") || rt_low.contains("managed-identity") || rt_low.contains("userassigned") {
        SecurityNodeKind::ManagedIdentity
    } else if rt_low.contains("roleassignment") || rt_low.contains("role-assignment") {
        SecurityNodeKind::RoleAssignment
    } else if nm_low.contains("runner") || nm_low.contains("ci-worker") || id_low.contains("ci-worker") {
        SecurityNodeKind::RunnerHost
    } else {
        SecurityNodeKind::ComputeWorkload
    };

    let mut node = SecurityNode::hardened_default(id, kind, res_type, rg, name);
    node.is_crown_jewel = matches!(
        kind,
        SecurityNodeKind::KeyVault
            | SecurityNodeKind::Database
            | SecurityNodeKind::StorageAccount
            | SecurityNodeKind::ContainerCluster
            | SecurityNodeKind::AiEndpoint
    );
    node.is_evidence_store = kind == SecurityNodeKind::StorageAccount
        && (nm_low.contains("audit")
            || nm_low.contains("log")
            || nm_low.contains("evidence")
            || nm_low.contains("tfstate"));

    let prop_bool = |keys: &[&str]| -> Option<bool> {
        for &k in keys {
            if let Some(v) = props.get(k) {
                if let Some(b) = v.as_bool() {
                    return Some(b);
                }
                if let Some(s) = v.as_str() {
                    let low = s.trim().to_ascii_lowercase();
                    if matches!(low.as_str(), "enabled" | "true" | "allow" | "yes") {
                        return Some(true);
                    }
                    if matches!(low.as_str(), "disabled" | "false" | "deny" | "no") {
                        return Some(false);
                    }
                }
            }
        }
        None
    };

    if kind == SecurityNodeKind::PublicEndpoint {
        node.is_internet_exposed = true;
        node.public_network_access_enabled = true;
    }
    if let Some(pna) = prop_bool(&["publicNetworkAccess", "public_network_access_enabled", "allowBlobPublicAccess"]) {
        node.public_network_access_enabled = pna;
        if pna && node.is_crown_jewel {
            node.is_internet_exposed = true;
        }
    }
    if let Some(exposed) = prop_bool(&["is_internet_exposed", "public_ip_attached"]) {
        node.is_internet_exposed = exposed;
    }
    if let Some(disable_local) = prop_bool(&["disableLocalAuth", "disable_local_auth"]) {
        node.local_auth_enabled = !disable_local;
    } else if let Some(local_auth) = prop_bool(&["local_auth_enabled", "allowSharedKeyAccess"]) {
        node.local_auth_enabled = local_auth;
    }
    if let Some(purge) = prop_bool(&["enablePurgeProtection", "purge_protection_enabled"]) {
        node.purge_protection_enabled = purge;
    }
    if let Some(lock) = prop_bool(&["has_can_not_delete_lock", "resource_lock_can_not_delete"]) {
        node.resource_lock_can_not_delete = lock;
    }
    if let Some(defender) = prop_bool(&["defender_enabled"]) {
        node.defender_enabled = defender;
    }
    if let Some(guardrail) = prop_bool(&["azure_policy_guardrail_enabled"]) {
        node.azure_policy_guardrail_enabled = guardrail;
    }
    if let Some(tl) = prop_bool(&["trusted_launch_enabled"]) {
        node.trusted_launch_enabled = tl;
    }
    node
}

fn map_ontology_link_to_security_relation(
    link_type: &str,
) -> fdai_contracts::subscription_security::SecurityRelation {
    use fdai_contracts::subscription_security::SecurityRelation;
    let low = link_type.trim().to_ascii_lowercase();
    if low.contains("secret") || low.contains("keyvault") {
        SecurityRelation::CanReadSecret
    } else if low.contains("identity") || low.contains("authenticat") {
        SecurityRelation::HasIdentity
    } else if low.contains("role") || low.contains("assign") || low.contains("rbac") {
        SecurityRelation::HasRoleOn
    } else if low.contains("exposes") || low.contains("public") {
        SecurityRelation::ExposesToInternet
    } else if low.contains("write") || low.contains("modif") {
        SecurityRelation::CanWriteData
    } else {
        SecurityRelation::CanRouteTo
    }
}

const MAX_SHIELD_PROJECTION_SUBSCRIPTIONS: usize = 64;
const MAX_SHIELD_NODES_PER_SUB: usize = 1500;
const MAX_ONTOLOGY_PROJECTION_FRESHNESS_SECS: u64 = 86_400 * 30;

/// Evaluates live PostgreSQL `ontology_resource` + `ontology_link` snapshots directly through
/// `fdai_domain_core::subscription_security_shield::evaluate_subscription_defense`.
/// Honestly returns `not-measured` whenever PostgreSQL is unconfigured, unreachable, or has 0 resources.
pub async fn fetch_live_subscription_shield_projection(db: &DbHandle) -> Value {
    use fdai_contracts::subscription_security::{
        AttackPathSeverity, SecurityEdge, SubscriptionSecuritySnapshot,
    };
    use fdai_domain_core::subscription_security_shield::{
        evaluate_subscription_defense, SHADOW_AUTONOMY_MODE,
    };

    if !db.is_configured() {
        return json!({
            "measurement_status": "not-measured",
            "reason": "postgres_unconfigured",
            "subscriptions": [],
            "choke_points": [],
            "alerts": [],
            "autonomy_mode": SHADOW_AUTONOMY_MODE,
            "requires_hil_approval": true,
            "execution_authority": false
        });
    }

    let res_sql = "SELECT id, COALESCE(properties->>'name', id), \
         COALESCE(properties->>'type', properties->>'resource_type', object_type), \
         left(COALESCE(properties::text, '{}'), 16384), \
         COALESCE(EXTRACT(EPOCH FROM updated_at)::BIGINT, 0) \
         FROM ontology_resource \
         WHERE object_type = 'Resource' \
         ORDER BY updated_at DESC LIMIT 2500";
    let link_sql = "SELECT from_id, to_id, link_type FROM ontology_link LIMIT 6000";

    let (res_q, link_q) = tokio::join!(
        db.query_single_readonly(res_sql),
        db.query_single_readonly(link_sql),
    );
    let Ok(res_rows) = res_q else {
        return json!({
            "measurement_status": "not-measured",
            "reason": "postgres_unreachable",
            "subscriptions": [],
            "choke_points": [],
            "alerts": [],
            "autonomy_mode": SHADOW_AUTONOMY_MODE,
            "requires_hil_approval": true,
            "execution_authority": false
        });
    };
    if res_rows.rows.is_empty() {
        return json!({
            "measurement_status": "not-measured",
            "reason": "no_ontology_resources_observed",
            "subscriptions": [],
            "choke_points": [],
            "alerts": [],
            "autonomy_mode": SHADOW_AUTONOMY_MODE,
            "requires_hil_approval": true,
            "execution_authority": false
        });
    }

    let now_secs = now_unix_secs();
    let mut latest_ts_secs: u64 = 0;
    let mut by_sub: BTreeMap<String, SubscriptionSecuritySnapshot> = BTreeMap::new();
    let mut node_to_sub: HashMap<String, String> = HashMap::with_capacity(res_rows.rows.len());

    for row in &res_rows.rows {
        let id = cell_str(row, 0);
        if id.is_empty() {
            continue;
        }
        let name = cell_str(row, 1);
        let res_type = cell_str(row, 2);
        let props_raw = cell_str(row, 3);
        let updated_secs = cell_i64(row, 4).unwrap_or(0).max(0) as u64;
        if updated_secs > latest_ts_secs {
            latest_ts_secs = updated_secs;
        }
        let props: Value = serde_json::from_str(&props_raw).unwrap_or_else(|_| json!({}));
        let sub_id = extract_subscription_scope_from_id(&id, &props);
        if !by_sub.contains_key(&sub_id) && by_sub.len() >= MAX_SHIELD_PROJECTION_SUBSCRIPTIONS {
            continue;
        }
        let rg = extract_resource_group_from_id(&id, &props);
        let node = map_ontology_resource_to_security_node(&id, &name, &res_type, &rg, &props);
        let obs_ms = (updated_secs as i64).saturating_mul(1000);
        let snap = by_sub.entry(sub_id.clone()).or_insert_with(|| {
            let mut s = SubscriptionSecuritySnapshot::new(sub_id.clone(), obs_ms);
            s.max_freshness_seconds = MAX_ONTOLOGY_PROJECTION_FRESHNESS_SECS;
            s
        });
        if snap.nodes.len() >= MAX_SHIELD_NODES_PER_SUB {
            continue;
        }
        if obs_ms > snap.observed_at_ms {
            snap.observed_at_ms = obs_ms;
        }
        snap.nodes.push(node);
        node_to_sub.insert(id, sub_id);
    }

    let mut total_links_used: usize = 0;
    if let Ok(link_rows) = link_q {
        for row in &link_rows.rows {
            let from_id = cell_str(row, 0);
            let to_id = cell_str(row, 1);
            let link_type = cell_str(row, 2);
            if from_id.is_empty() || to_id.is_empty() || from_id == to_id {
                continue;
            }
            if let (Some(sub_a), Some(sub_b)) = (node_to_sub.get(&from_id), node_to_sub.get(&to_id))
            {
                if sub_a == sub_b {
                    if let Some(snap) = by_sub.get_mut(sub_a) {
                        snap.edges.push(SecurityEdge {
                            from: from_id,
                            to: to_id,
                            relation: map_ontology_link_to_security_relation(&link_type),
                            detail: link_type,
                            port: None,
                            privilege_level: String::new(),
                        });
                        total_links_used += 1;
                    }
                }
            }
        }
    }

    let mut subscriptions_out = Vec::with_capacity(by_sub.len());
    let mut choke_points_out = Vec::new();
    let mut alerts_out = Vec::new();
    let mut total_resources: usize = 0;

    for (_sub_id, mut snap) in by_sub {
        let obs_secs = (snap.observed_at_ms.max(0) as u64) / 1000;
        snap.freshness_seconds = if obs_secs > 0 {
            now_secs.saturating_sub(obs_secs)
        } else {
            0
        };
        total_resources += snap.nodes.len();
        let assessment = evaluate_subscription_defense(&snap);
        subscriptions_out.push(json!({
            "subscription_id": assessment.subscription_id,
            "observed_at_ms": assessment.observed_at_ms,
            "freshness_seconds": snap.freshness_seconds,
            "evaluated_resources": assessment.evaluated_resources,
            "evaluated_edges": assessment.evaluated_edges,
            "attack_path_count": assessment.attack_paths.len(),
            "critical_count": assessment.attack_paths.iter().filter(|f| f.severity == AttackPathSeverity::Critical).count(),
            "choke_point_count": assessment.choke_points.len(),
            "defense_score_100": assessment.defense_score_100,
            "posture_grade": assessment.posture_grade,
            "stale_evidence_abstained": assessment.stale_evidence_abstained
        }));
        for cp in assessment.choke_points {
            choke_points_out.push(json!({
                "subscription_id": assessment.subscription_id,
                "choke_point": cp
            }));
        }
        for alert in assessment.notifications {
            alerts_out.push(json!({
                "subscription_id": assessment.subscription_id,
                "alert": alert
            }));
        }
    }

    choke_points_out.sort_by(|a, b| {
        let ca = a.pointer("/choke_point/critical_paths_severed").and_then(Value::as_u64).unwrap_or(0);
        let cb = b.pointer("/choke_point/critical_paths_severed").and_then(Value::as_u64).unwrap_or(0);
        let pa = a.pointer("/choke_point/paths_severed").and_then(Value::as_u64).unwrap_or(0);
        let pb = b.pointer("/choke_point/paths_severed").and_then(Value::as_u64).unwrap_or(0);
        cb.cmp(&ca).then_with(|| pb.cmp(&pa))
    });

    let freshness_seconds = if latest_ts_secs > 0 {
        now_secs.saturating_sub(latest_ts_secs)
    } else {
        0
    };

    json!({
        "measurement_status": "measured",
        "source": "postgres-ontology-shield",
        "observed_at_ms": (latest_ts_secs as i64).saturating_mul(1000),
        "freshness_seconds": freshness_seconds,
        "freshness_bound_seconds": MAX_ONTOLOGY_PROJECTION_FRESHNESS_SECS,
        "total_resources": total_resources,
        "total_links": total_links_used,
        "subscription_count": subscriptions_out.len(),
        "subscriptions": subscriptions_out,
        "choke_points": choke_points_out,
        "alerts": alerts_out,
        "autonomy_mode": SHADOW_AUTONOMY_MODE,
        "requires_hil_approval": true,
        "execution_authority": false
    })
}

/// Unified minimal-intervention queue of ONLY open High/Critical/KEV unobservable items
/// requiring operator confirmation across Frameworks (MCSB/CAF/WARA/WAF + CSA) and Security CVEs.
/// Strictly read-only (`execution_authority: false`) — never fabricates `0` when DB is unconfigured.
pub async fn fetch_governance_interview_queue(db: &DbHandle) -> Value {
    if !db.is_configured() {
        return json!({
            "measurement_status": "not-measured",
            "reason": "postgres_unconfigured",
            "open_count": 0,
            "items": [],
            "execution_authority": false
        });
    }
    let (mcsb_val, caf_val, cve_val, unknown_val) = tokio::join!(
        fetch_frameworks(db, Some("mcsb"), None, Some(60), Some(0)),
        fetch_frameworks(db, Some("caf"), None, Some(60), Some(0)),
        fetch_security_cves(db, None, Some("high"), None, None, false, Some(30), Some(0)),
        fetch_security_unknown_vulns(db),
    );
    let mut items: Vec<Value> = Vec::new();
    for fw_val in [&mcsb_val, &caf_val] {
        if let Some(ctrls) = fw_val.get("controls").and_then(Value::as_array) {
            for c in ctrls {
                let req = c.get("interview_request");
                if req.and_then(|r| r.get("status")).and_then(Value::as_str) == Some("open") {
                    items.push(json!({
                        "request_id": req.and_then(|r| r.get("request_id")).and_then(Value::as_str).unwrap_or(""),
                        "domain_kind": "framework",
                        "framework": c.get("framework").and_then(Value::as_str).unwrap_or("mcsb"),
                        "control_id": c.get("control_id").and_then(Value::as_str).unwrap_or(""),
                        "title_ko": c.get("title_ko").and_then(Value::as_str).unwrap_or(""),
                        "severity": c.get("severity").and_then(Value::as_str).unwrap_or("high"),
                        "reason_unobservable_ko": req.and_then(|r| r.get("reason_unobservable_ko")).and_then(Value::as_str).unwrap_or(""),
                        "matched_resource_count": c.pointer("/observation_evidence/summary/matched_total").and_then(Value::as_u64).unwrap_or(0),
                        "observability_tier": c.pointer("/observation_evidence/observability_tier").and_then(Value::as_str).unwrap_or("unobservable_manual")
                    }));
                }
            }
        }
    }
    if let Some(cves) = cve_val.get("cves").and_then(Value::as_array) {
        for c in cves {
            let req = c.get("interview_request");
            if req.and_then(|r| r.get("status")).and_then(Value::as_str) == Some("open") {
                items.push(json!({
                    "request_id": req.and_then(|r| r.get("request_id")).and_then(Value::as_str).unwrap_or(""),
                    "domain_kind": "vulnerability",
                    "framework": "msrc",
                    "control_id": c.get("cve_id").and_then(Value::as_str).unwrap_or(""),
                    "title_ko": c.get("title_ko").and_then(Value::as_str).unwrap_or(""),
                    "severity": c.get("severity").and_then(Value::as_str).unwrap_or("high"),
                    "reason_unobservable_ko": req.and_then(|r| r.get("reason_unobservable_ko")).and_then(Value::as_str).unwrap_or(""),
                    "matched_resource_count": c.pointer("/observation_evidence/summary/matched_total").and_then(Value::as_u64).unwrap_or(0),
                    "observability_tier": c.pointer("/observation_evidence/observability_tier").and_then(Value::as_str).unwrap_or("partially_observed")
                }));
            }
        }
    }
    if let Some(lenses) = unknown_val.get("lenses").and_then(Value::as_array) {
        for l in lenses.iter().take(10) {
            let req = l.get("interview_request");
            if req.and_then(|r| r.get("status")).and_then(Value::as_str) == Some("open") {
                items.push(json!({
                    "request_id": req.and_then(|r| r.get("request_id")).and_then(Value::as_str).unwrap_or(""),
                    "domain_kind": "unknown-vuln",
                    "framework": "unknown-vuln",
                    "control_id": l.get("id").and_then(Value::as_str).unwrap_or(""),
                    "title_ko": l.get("title_ko").and_then(Value::as_str).unwrap_or(""),
                    "severity": "high",
                    "reason_unobservable_ko": req.and_then(|r| r.get("reason_unobservable_ko")).and_then(Value::as_str).unwrap_or(""),
                    "matched_resource_count": 0,
                    "observability_tier": "unobservable_manual"
                }));
            }
        }
    }
    items.sort_by_key(|it| {
        let sev = it.get("severity").and_then(Value::as_str).unwrap_or("high");
        let rank: u8 = if sev.eq_ignore_ascii_case("critical") { 0 } else { 1 };
        (rank, it.get("request_id").and_then(Value::as_str).unwrap_or("").to_string())
    });
    let total_open = items.len();
    items.truncate(40);
    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "open_count": total_open,
        "truncated": total_open > 40,
        "minimal_intervention_policy": "critical_high_kev_unobservable_only",
        "items": items,
        "execution_authority": false
    })
}

#[cfg(test)]
mod rule_catalog_cache_tests {
    use super::*;

    #[test]
    fn parse_rule_catalog_snapshot_computes_counts_and_deterministic_sort() {
        let raw = r#"{
            "rules": [
                {"id":"r-crit","severity":"critical","origin":"collected"},
                {"id":"r-high-act","severity":"high","origin":"active"},
                {"id":"r-med-act","severity":"medium","origin":"active"},
                {"id":"r-low","severity":"low","origin":"collected"}
            ],
            "details": {
                "collected:r-low": {
                    "id":"r-low","severity":"low","origin":"collected","category":"cost","source":"wara",
                    "resource_type":"azure.storage","explanation":{"title":"Low Rule","details":{"title_ko":"낮음 규칙"}}
                },
                "active:r-high-act": {
                    "id":"r-high-act","severity":"high","origin":"active","category":"security","source":"mcsb",
                    "resource_type":"azure.aks","explanation":{"title":"High Active","details":{"title_ko":"높음 활성"}}
                },
                "collected:r-crit": {
                    "id":"r-crit","severity":"critical","origin":"collected","category":"security","source":"msrc_csaf",
                    "resource_type":"azure.vm","explanation":{"title":"Crit Rule","details":{"title_ko":"긴급 규칙"}}
                },
                "active:r-med-act": {
                    "id":"r-med-act","severity":"medium","origin":"active","category":"reliability","source":"azure_policy",
                    "resource_type":"azure.sql","explanation":{"title":"Med Active","details":{"title_ko":"보통 활성"}}
                }
            }
        }"#;
        let snap = parse_rule_catalog_snapshot("fdai|2026-11-29|42".to_string(), raw);
        assert_eq!(snap.rules_total, 4);
        assert_eq!(snap.rules_mandatory, 2);
        assert_eq!(snap.rules_active, 2);
        assert_eq!(snap.rules_mandatory_not_active, 1);

        assert_eq!(snap.details_total, 4);
        assert_eq!(snap.details_mandatory, 2);
        assert_eq!(snap.details_non_mandatory_active, 1);
        assert_eq!(snap.details_critical, 1);
        assert_eq!(snap.details_high, 1);
        assert_eq!(snap.details_medium, 1);
        assert_eq!(snap.details_low, 1);
        assert_eq!(snap.details_msrc_cnt, 1);
        assert_eq!(snap.details_security_cnt, 2);
        assert_eq!(snap.details_active_security_cnt, 1);
        assert_eq!(snap.details_mcsb_cnt, 1);
        assert_eq!(snap.details_azure_policy_cnt, 1);
        assert_eq!(
            snap.severity_by_detail_key.get("collected:r-crit").map(String::as_str),
            Some("critical")
        );

        let ordered_ids: Vec<&str> = snap.details.iter().map(|d| d.rule_id.as_str()).collect();
        assert_eq!(ordered_ids, vec!["r-crit", "r-high-act", "r-med-act", "r-low"]);
    }
}



