// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Release Hub Stencils, FDAI Console v1 (8 domains) alignment, feature flags, and decisions.

use crate::hub_state::{
    canonical_json_bytes, is_hex_len, is_valid_semver, is_valid_sha256_digest, sha256_hex,
    CatalogError, ReleaseHubState, SYNCED_COMPONENT_DIGESTS,
};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

pub const STENCIL_DEFINITION_SCHEMA: &str = "fdai.stencil-definition.v1";
pub const STENCIL_FEATURE_FLAGS_SCHEMA: &str = "fdai.stencil-feature-flags.v1";
pub const CONSOLE_V1_GROUPS: &[&str] = &[
    "overview",
    "operations",
    "agents",
    "governance",
    "evidence",
    "chat",
    "labs",
    "settings",
];

pub const LOCKED_WORKLOADS: &[&str] = &["core-control-plane", "operator-service"];
pub const ALL_WORKLOADS: &[&str] = &[
    "core-control-plane",
    "document-ingestion-api",
    "document-processing-worker",
    "isolated-executor",
    "operator-service",
];
pub const LOCKED_JOBS: &[&str] = &["analyzer", "inventory"];
pub const ALL_JOBS: &[&str] = &["analyzer", "canary", "cost-collector", "inventory"];
pub const LOCKED_LOOPS: &[&str] = &[
    "anomaly-analyzer",
    "inventory-reconciliation",
    "notification-dispatch",
    "saga-audit",
];
pub const ALL_LOOPS: &[&str] = &[
    "anomaly-analyzer",
    "assurance-twin",
    "code-security",
    "cost-governance",
    "document-ingestion",
    "inventory-reconciliation",
    "notification-dispatch",
    "remediation-execution",
    "saga-audit",
];
pub const LOCKED_ADDONS: &[&str] = &["notifications", "read-only-console"];
pub const ALL_ADDONS: &[&str] = &[
    "enterprise-identity-governance",
    "governed-execution",
    "notifications",
    "policy-administration",
    "read-only-console",
];
/// Add-ons of the Lite preset: identity governance ships in every edition, governed execution does not.
pub const LITE_ADDONS: &[&str] = &[
    "enterprise-identity-governance",
    "notifications",
    "read-only-console",
];
pub const LOCKED_PANELS: &[&str] = &["audit", "dashboard", "settings-general"];

struct PanelSpec {
    id: &'static str,
    path: &'static str,
    group: &'static str,
    label: &'static str,
    label_ko: &'static str,
    locked: bool,
    workloads: &'static [&'static str],
    loops: &'static [&'static str],
    addons: &'static [&'static str],
    features: &'static [&'static str],
}

const PANELS: &[PanelSpec] = &[
    // 1. Overview (전체 현황 — 7 panels)
    PanelSpec { id: "dashboard", path: "/overview/dashboard", group: "overview", label: "Dashboard", label_ko: "대시보드", locked: true, workloads: &[], loops: &[], addons: &[], features: &["F01.1", "F02.1", "F03.1"] },
    PanelSpec { id: "resources", path: "/overview/resources", group: "overview", label: "Resource overview", label_ko: "리소스 현황", locked: false, workloads: &[], loops: &["inventory-reconciliation"], addons: &[], features: &["F02.1", "F03.1"] },
    PanelSpec { id: "operating-outcomes", path: "/overview/operating-outcomes", group: "overview", label: "Operating outcomes", label_ko: "운영 성과", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F03.2"] },
    PanelSpec { id: "control-assurance", path: "/overview/control-assurance", group: "overview", label: "Control assurance", label_ko: "안전 통제 현황", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F03.2", "F12.1"] },
    PanelSpec { id: "verticals", path: "/overview/verticals", group: "overview", label: "Vertical outcomes", label_ko: "영역별 성과", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F03.2"] },
    PanelSpec { id: "cost-governance", path: "/overview/cost-governance", group: "overview", label: "Cost governance", label_ko: "비용 거버넌스", locked: false, workloads: &[], loops: &["cost-governance"], addons: &[], features: &["F09.1", "F09.2"] },
    PanelSpec { id: "llm-cost", path: "/overview/llm-cost", group: "overview", label: "AI model cost", label_ko: "AI 모델 비용", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F09.1"] },
    // 2. Operations (운영 — 16 panels: 7 primary hubs + 9 internal subtabs)
    PanelSpec { id: "live", path: "/operations/live", group: "operations", label: "Live monitoring", label_ko: "실시간 모니터링", locked: false, workloads: &[], loops: &["inventory-reconciliation"], addons: &[], features: &["F02.1", "F03.1"] },
    PanelSpec { id: "change-history", path: "/operations/change-history", group: "operations", label: "Change history", label_ko: "변경 기록", locked: false, workloads: &[], loops: &["inventory-reconciliation"], addons: &[], features: &["F02.1"] },
    PanelSpec { id: "gpu", path: "/operations/gpu", group: "operations", label: "GPU status", label_ko: "GPU 현황", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F03.3"] },
    PanelSpec { id: "incidents", path: "/operations/incidents", group: "operations", label: "Incident response", label_ko: "장애 대응", locked: false, workloads: &[], loops: &["anomaly-analyzer", "notification-dispatch"], addons: &[], features: &["F04.1", "F08.1"] },
    PanelSpec { id: "code-security", path: "/operations/code-security", group: "operations", label: "Code security", label_ko: "코드 보안", locked: false, workloads: &[], loops: &["code-security"], addons: &[], features: &["F14.1"] },
    PanelSpec { id: "vulnerability-risk", path: "/operations/vulnerability-risk", group: "operations", label: "Vulnerability & exposure risk", label_ko: "취약점 · 노출 위험", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F14.1"] },
    PanelSpec { id: "configuration-baselines", path: "/operations/configuration-baselines", group: "operations", label: "Configuration baselines", label_ko: "기준 설정", locked: false, workloads: &[], loops: &["inventory-reconciliation"], addons: &[], features: &["F02.1", "F02.3"] },
    PanelSpec { id: "hil-queue", path: "/operations/hil-queue", group: "operations", label: "Approval requests (HIL)", label_ko: "승인 요청", locked: false, workloads: &["isolated-executor"], loops: &["remediation-execution"], addons: &["enterprise-identity-governance", "governed-execution"], features: &["F06.1", "F07.1"] },
    PanelSpec { id: "alert-quality", path: "/operations/alert-quality", group: "operations", label: "Alert & detection quality", label_ko: "알림 · 탐지 품질", locked: false, workloads: &[], loops: &["anomaly-analyzer", "notification-dispatch"], addons: &[], features: &["F04.2", "F08.1"] },
    PanelSpec { id: "detection-readiness", path: "/operations/detection-readiness", group: "operations", label: "Detection coverage", label_ko: "탐지 커버리지", locked: false, workloads: &[], loops: &["anomaly-analyzer", "inventory-reconciliation"], addons: &[], features: &["F03.1", "F04.1"] },
    PanelSpec { id: "workflow-apps", path: "/operations/workflow-apps", group: "operations", label: "Automation execution", label_ko: "자동화 실행", locked: false, workloads: &["isolated-executor"], loops: &["remediation-execution"], addons: &[], features: &["F07.2"] },
    PanelSpec { id: "processes", path: "/operations/processes", group: "operations", label: "Running processes", label_ko: "실행 중인 작업", locked: false, workloads: &["isolated-executor"], loops: &["remediation-execution"], addons: &[], features: &["F07.1"] },
    PanelSpec { id: "scheduler-runs", path: "/operations/scheduler-runs", group: "operations", label: "Scheduled run history", label_ko: "정기 작업 이력", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F03.1"] },
    PanelSpec { id: "background-tasks", path: "/operations/background-tasks", group: "operations", label: "Background tasks", label_ko: "백그라운드 작업", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F03.1"] },
    PanelSpec { id: "change-requests", path: "/operations/change-requests", group: "operations", label: "Change management", label_ko: "변경 관리", locked: false, workloads: &["isolated-executor"], loops: &["remediation-execution"], addons: &[], features: &["F06.1", "F07.1"] },
    PanelSpec { id: "change-calendar", path: "/operations/change-calendar", group: "operations", label: "Change calendar & freeze", label_ko: "변경 캘린더 · 프리즈", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F06.1"] },
    // 3. Agents (에이전트 — 6 panels)
    PanelSpec { id: "agents", path: "/agents", group: "agents", label: "Agent fleet", label_ko: "에이전트 현황", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F01.1"] },
    PanelSpec { id: "pantheon", path: "/agents/pantheon", group: "agents", label: "Roles & ownership", label_ko: "역할 · 담당 영역", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F01.1"] },
    PanelSpec { id: "handover", path: "/agents/handover", group: "agents", label: "Stewards & handover", label_ko: "담당자 · 인수인계", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F01.3"] },
    PanelSpec { id: "agent-activity", path: "/agents/agent-activity", group: "agents", label: "Agent activity log", label_ko: "에이전트 작업 이력", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F03.1"] },
    PanelSpec { id: "skills", path: "/agents/skills", group: "agents", label: "Agent tools (Skills)", label_ko: "에이전트 도구(스킬)", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F07.1"] },
    PanelSpec { id: "capabilities", path: "/agents/capabilities", group: "agents", label: "Supported capabilities", label_ko: "지원 기능 목록", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F07.1"] },
    // 4. Governance & Knowledge (거버넌스 · 지식 — 12 panels)
    PanelSpec { id: "rules", path: "/governance/rules", group: "governance", label: "Operating rules", label_ko: "운영 규칙", locked: false, workloads: &[], loops: &["anomaly-analyzer"], addons: &[], features: &["F04.1"] },
    PanelSpec { id: "trust-routing", path: "/governance/trust-routing", group: "governance", label: "Auto & AI routing ratio", label_ko: "자동 · AI 처리 비율", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F05.1"] },
    PanelSpec { id: "ontology", path: "/governance/ontology", group: "governance", label: "Ontology", label_ko: "온톨로지", locked: false, workloads: &[], loops: &["inventory-reconciliation"], addons: &[], features: &["F02.2"] },
    PanelSpec { id: "scope", path: "/governance/scope", group: "governance", label: "Managed scope", label_ko: "관리 대상 범위", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F01.1"] },
    PanelSpec { id: "architecture", path: "/governance/architecture", group: "governance", label: "System architecture", label_ko: "시스템 구성도", locked: false, workloads: &[], loops: &["inventory-reconciliation"], addons: &[], features: &["F02.2"] },
    PanelSpec { id: "blast-radius", path: "/governance/blast-radius", group: "governance", label: "Change impact analysis", label_ko: "변경 영향 분석", locked: false, workloads: &[], loops: &["inventory-reconciliation"], addons: &[], features: &["F06.1"] },
    PanelSpec { id: "promotion-gates", path: "/governance/promotion-gates", group: "governance", label: "Automation promotion gates", label_ko: "자동화 적용 심사", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F06.2"] },
    PanelSpec { id: "change-policies", path: "/governance/change-policies", group: "governance", label: "Change policies & catalog", label_ko: "변경 정책 · 표준 카탈로그", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F06.1", "F06.2"] },
    PanelSpec { id: "workflow-builder", path: "/governance/workflow-builder", group: "labs", label: "Automation editor", label_ko: "자동화 편집기", locked: false, workloads: &["isolated-executor"], loops: &["remediation-execution"], addons: &[], features: &["F07.2"] },
    PanelSpec { id: "automation-blueprints", path: "/governance/automation-blueprints", group: "labs", label: "Automation blueprints", label_ko: "자동화 템플릿", locked: false, workloads: &["isolated-executor"], loops: &["remediation-execution"], addons: &[], features: &["F07.2"] },
    PanelSpec { id: "knowledge", path: "/governance/knowledge", group: "governance", label: "Knowledge management", label_ko: "지식 관리", locked: false, workloads: &["document-ingestion-api", "document-processing-worker"], loops: &["document-ingestion"], addons: &[], features: &["F11.1"] },
    PanelSpec { id: "repositories", path: "/governance/repositories", group: "governance", label: "Code repositories", label_ko: "코드 저장소", locked: false, workloads: &["document-ingestion-api", "document-processing-worker"], loops: &["document-ingestion"], addons: &[], features: &["F11.1"] },
    PanelSpec { id: "documents", path: "/governance/documents", group: "governance", label: "Operating documents", label_ko: "운영 문서", locked: false, workloads: &["document-ingestion-api", "document-processing-worker"], loops: &["document-ingestion"], addons: &[], features: &["F11.1"] },
    // 5. Evidence (감사 · 이력 — 6 panels)
    PanelSpec { id: "audit", path: "/evidence/audit", group: "evidence", label: "Audit log", label_ko: "감사 로그", locked: true, workloads: &[], loops: &["saga-audit"], addons: &[], features: &["F10.1"] },
    PanelSpec { id: "trace", path: "/evidence/trace", group: "evidence", label: "Execution trace", label_ko: "실행 추적", locked: false, workloads: &[], loops: &["anomaly-analyzer"], addons: &[], features: &["F04.1", "F10.1"] },
    PanelSpec { id: "rca", path: "/evidence/rca", group: "evidence", label: "Root cause analysis (RCA)", label_ko: "원인 분석(RCA)", locked: false, workloads: &[], loops: &["anomaly-analyzer"], addons: &[], features: &["F04.3"] },
    PanelSpec { id: "browser-evidence", path: "/evidence/browser-evidence", group: "evidence", label: "Browser evidence", label_ko: "웹 수집 기록", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F10.2"] },
    PanelSpec { id: "conversation-search", path: "/evidence/conversation-search", group: "evidence", label: "Conversation search", label_ko: "대화 이력 검색", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F08.2"] },
    PanelSpec { id: "reports", path: "/evidence/reports", group: "evidence", label: "Operational reports", label_ko: "운영 보고서", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F10.3"] },
    // 6. AI Chat (AI 채팅 — 1 panel)
    PanelSpec { id: "command-deck-chat", path: "/chat", group: "chat", label: "AI Chat (Command Deck)", label_ko: "AI 채팅", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F08.2"] },
    // 7. Labs (실험실 — 7 panels)
    PanelSpec { id: "labs", path: "/labs", group: "labs", label: "Labs overview", label_ko: "실험실 개요", locked: false, workloads: &[], loops: &[], addons: &[], features: &[] },
    PanelSpec { id: "aks-commerce", path: "/labs/aks-commerce", group: "labs", label: "AKS commerce demo", label_ko: "AKS 데모 환경", locked: false, workloads: &[], loops: &["cost-governance"], addons: &[], features: &["F09.2"] },
    PanelSpec { id: "assurance-twin", path: "/labs/assurance-twin", group: "labs", label: "Assurance twin simulation", label_ko: "사전 검증 시뮬레이션", locked: false, workloads: &[], loops: &["assurance-twin"], addons: &[], features: &["F12.3"] },
    PanelSpec { id: "forecast-learning", path: "/labs/forecast-learning", group: "labs", label: "Forecast model learning", label_ko: "예측 모델 학습", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F03.4", "F13.1"] },
    PanelSpec { id: "conversation-assurance", path: "/labs/conversation-assurance", group: "labs", label: "Conversation quality check", label_ko: "대화 품질 점검", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F08.3"] },
    PanelSpec { id: "context-selection-comparisons", path: "/labs/context-selection-comparisons", group: "labs", label: "Context comparison", label_ko: "참조 정보 비교", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F08.3"] },
    PanelSpec { id: "agent-gateway", path: "/labs/agent-gateway", group: "labs", label: "MCP & A2A agent gateway", label_ko: "MCP · A2A 에이전트 연동", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F08.3"] },
    PanelSpec { id: "threat-map", path: "/labs/threat-map", group: "labs", label: "Live threat detection", label_ko: "실시간 해킹 탐지", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F14.1"] },
    PanelSpec { id: "components-overview", path: "/labs/components-overview", group: "labs", label: "Component catalog", label_ko: "컴포넌트 카탈로그", locked: false, workloads: &[], loops: &[], addons: &[], features: &[] },
    PanelSpec { id: "components-drawer", path: "/labs/components-drawer", group: "labs", label: "Right sidebar (1:1)", label_ko: "우측 사이드바 (1:1)", locked: false, workloads: &[], loops: &[], addons: &[], features: &[] },
    PanelSpec { id: "components-actions", path: "/labs/components-actions", group: "labs", label: "Buttons & action previews", label_ko: "버튼 · 액션 예고", locked: false, workloads: &[], loops: &[], addons: &[], features: &[] },
    PanelSpec { id: "components-data", path: "/labs/components-data", group: "labs", label: "Cards & tables", label_ko: "카드 · 테이블", locked: false, workloads: &[], loops: &[], addons: &[], features: &[] },
    PanelSpec { id: "components-chat", path: "/labs/components-chat", group: "labs", label: "Chat & code blocks", label_ko: "채팅 · 코드블록", locked: false, workloads: &[], loops: &[], addons: &[], features: &[] },
    PanelSpec { id: "components-visuals", path: "/labs/components-visuals", group: "labs", label: "Monitoring & visualization", label_ko: "모니터링 · 시각화", locked: false, workloads: &[], loops: &[], addons: &[], features: &[] },
    // 8. Settings (설정 — 10 panels)
    PanelSpec { id: "settings-general", path: "/settings/general", group: "settings", label: "General", label_ko: "일반", locked: true, workloads: &[], loops: &[], addons: &[], features: &["F01.1"] },
    PanelSpec { id: "settings-environment", path: "/settings/environment", group: "settings", label: "Environment & collectors", label_ko: "실행 환경 · 수집기", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F01.1", "F15.1"] },
    PanelSpec { id: "settings-provision", path: "/settings/provision", group: "settings", label: "Deployment & onboarding", label_ko: "배포 · 초기 설정", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F01.1", "F15.1"] },
    PanelSpec { id: "settings-scope", path: "/settings/scope", group: "settings", label: "Monitoring scope", label_ko: "관제 범위", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F01.1", "F15.1"] },
    PanelSpec { id: "settings-models", path: "/settings/models", group: "settings", label: "AI models", label_ko: "AI 모델", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F05.1"] },
    PanelSpec { id: "settings-runtime", path: "/settings/runtime", group: "settings", label: "Runtime policies", label_ko: "운영 정책", locked: false, workloads: &[], loops: &[], addons: &["enterprise-identity-governance", "policy-administration"], features: &["F01.2"] },
    PanelSpec { id: "settings-iam", path: "/settings/iam", group: "settings", label: "Users & permissions", label_ko: "사용자 · 권한", locked: false, workloads: &[], loops: &[], addons: &["enterprise-identity-governance"], features: &["F01.3"] },
    PanelSpec { id: "settings-integrations", path: "/settings/integrations", group: "settings", label: "External integrations", label_ko: "외부 연동", locked: false, workloads: &[], loops: &["notification-dispatch"], addons: &[], features: &["F08.1"] },
    PanelSpec { id: "settings-diagnostics", path: "/settings/diagnostics", group: "settings", label: "System diagnostics", label_ko: "시스템 상태 진단", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F15.2"] },
    PanelSpec { id: "settings-memory", path: "/settings/memory", group: "settings", label: "Saved operator memory", label_ko: "저장된 운영 메모", locked: false, workloads: &[], loops: &[], addons: &[], features: &["F13.1"] },
];

struct FootprintInput<'a> {
    stencil_id: &'a str,
    stencil_digest: &'a str,
    topology_profile: &'a str,
    workloads: &'a [String],
    jobs: &'a [String],
    loops: &'a [String],
    addons: &'a [String],
    panels: &'a [String],
}

fn build_axis_flags(all: &[&str], enabled: &[String]) -> (Vec<String>, Map<String, Value>) {
    let en_set: BTreeSet<&str> = enabled.iter().map(String::as_str).collect();
    let mut disabled = Vec::new();
    let mut flags = Map::new();
    let mut sorted_all: Vec<&str> = all.to_vec();
    sorted_all.sort_unstable();
    for item in sorted_all {
        let on = en_set.contains(item);
        if !on {
            disabled.push(item.to_string());
        }
        flags.insert(item.to_string(), Value::Bool(on));
    }
    (disabled, flags)
}

#[must_use]
fn compile_feature_flags(inp: &FootprintInput<'_>) -> Value {
    let all_panel_ids: Vec<&str> = PANELS.iter().map(|p| p.id).collect();
    let (dis_panels, panel_flags) = build_axis_flags(&all_panel_ids, inp.panels);
    let (dis_loops, loop_flags) = build_axis_flags(ALL_LOOPS, inp.loops);
    let (dis_workloads, workload_flags) = build_axis_flags(ALL_WORKLOADS, inp.workloads);
    let (dis_jobs, job_flags) = build_axis_flags(ALL_JOBS, inp.jobs);
    let (dis_addons, addon_flags) = build_axis_flags(ALL_ADDONS, inp.addons);
    let runtime_env = json!({
        "FDAI_STENCIL_ID": inp.stencil_id,
        "FDAI_STENCIL_ENABLED_PANELS": inp.panels.join(","),
        "FDAI_STENCIL_DISABLED_PANELS": dis_panels.join(","),
        "FDAI_STENCIL_ENABLED_LOOPS": inp.loops.join(","),
        "FDAI_STENCIL_DISABLED_LOOPS": dis_loops.join(","),
        "FDAI_STENCIL_ENABLED_WORKLOADS": inp.workloads.join(","),
        "FDAI_STENCIL_DISABLED_WORKLOADS": dis_workloads.join(","),
        "FDAI_STENCIL_ENABLED_JOBS": inp.jobs.join(","),
        "FDAI_STENCIL_DISABLED_JOBS": dis_jobs.join(","),
        "FDAI_STENCIL_ENABLED_ADDONS": inp.addons.join(","),
        "FDAI_STENCIL_DISABLED_ADDONS": dis_addons.join(","),
        "FDAI_STENCIL_ENFORCE_INACTIVE_MENUS": "1",
    });
    let digest_seed = json!({
        "stencil_id": inp.stencil_id,
        "stencil_digest": inp.stencil_digest,
        "enforcement_mode": "fail-closed",
        "panel_flags": panel_flags,
        "loop_flags": loop_flags,
        "workload_flags": workload_flags,
        "scheduled_job_flags": job_flags,
        "addon_flags": addon_flags,
    });
    let ff_digest = format!("sha256:{}", sha256_hex(&canonical_json_bytes(&digest_seed)));
    json!({
        "schema_version": STENCIL_FEATURE_FLAGS_SCHEMA,
        "stencil_id": inp.stencil_id,
        "stencil_digest": inp.stencil_digest,
        "feature_flags_digest": ff_digest,
        "enforcement_mode": "fail-closed",
        "enabled_panel_ids": inp.panels,
        "disabled_panel_ids": dis_panels,
        "enabled_loops": inp.loops,
        "disabled_loops": dis_loops,
        "enabled_workloads": inp.workloads,
        "disabled_workloads": dis_workloads,
        "enabled_scheduled_jobs": inp.jobs,
        "disabled_scheduled_jobs": dis_jobs,
        "enabled_addons": inp.addons,
        "disabled_addons": dis_addons,
        "panel_flags": panel_flags,
        "loop_flags": loop_flags,
        "workload_flags": workload_flags,
        "scheduled_job_flags": job_flags,
        "addon_flags": addon_flags,
        "runtime_env": runtime_env,
    })
}

#[must_use]
fn evaluate_footprint(inp: &FootprintInput<'_>) -> Value {
    let all_panel_ids: Vec<&str> = PANELS.iter().map(|p| p.id).collect();
    let (omitted_workloads, _) = build_axis_flags(ALL_WORKLOADS, inp.workloads);
    let (omitted_jobs, _) = build_axis_flags(ALL_JOBS, inp.jobs);
    let (omitted_loops, _) = build_axis_flags(ALL_LOOPS, inp.loops);
    let (omitted_panels, _) = build_axis_flags(&all_panel_ids, inp.panels);
    let includes_clamav = inp.workloads.iter().any(|w| w == "document-ingestion-api");
    let includes_exec = inp.workloads.iter().any(|w| w == "isolated-executor");
    let rbac_posture = if includes_exec { "governed-execution" } else { "read-only-observation" };
    let mut rbac_roles = vec!["Reader", "Monitoring Reader", "Log Analytics Reader"];
    if inp.loops.iter().any(|l| l == "cost-governance") {
        rbac_roles.push("Cost Management Reader");
    }
    if includes_exec && inp.addons.iter().any(|a| a == "governed-execution") {
        rbac_roles.push("Scoped Executor Action Role (privileged mutation)");
    }
    let mut active_groups = BTreeSet::new();
    let mut enabled_features = BTreeSet::new();
    let mut w_reasons: BTreeMap<String, Vec<String>> = inp
        .workloads
        .iter()
        .map(|w| (w.clone(), if LOCKED_WORKLOADS.contains(&w.as_str()) { vec![String::from("locked-core")] } else { Vec::new() }))
        .collect();
    let mut l_reasons: BTreeMap<String, Vec<String>> = inp
        .loops
        .iter()
        .map(|l| (l.clone(), if LOCKED_LOOPS.contains(&l.as_str()) { vec![String::from("locked-core")] } else { Vec::new() }))
        .collect();
    for pid in inp.panels {
        if let Some(spec) = PANELS.iter().find(|p| p.id == pid) {
            active_groups.insert(spec.group.to_string());
            for f in spec.features { enabled_features.insert((*f).to_string()); }
            let tag = format!("menu:{pid}");
            for rw in spec.workloads {
                if let Some(list) = w_reasons.get_mut(*rw) {
                    if !list.contains(&tag) { list.push(tag.clone()); }
                }
            }
            for rl in spec.loops {
                if let Some(list) = l_reasons.get_mut(*rl) {
                    if !list.contains(&tag) { list.push(tag.clone()); }
                }
            }
        }
    }
    let feature_flags = compile_feature_flags(inp);
    let removed_sidecars: Vec<&str> = if includes_clamav { Vec::new() } else { vec!["clamav"] };
    let release_labels = vec![
        format!("stencil:{}", inp.stencil_id),
        format!("profile:{}", inp.topology_profile),
        format!("rbac:{rbac_posture}"),
        format!("clamav:{}", if includes_clamav { "included" } else { "omitted" }),
        format!("executor:{}", if includes_exec { "included" } else { "omitted" }),
        format!("workloads:{}", inp.workloads.len()),
        format!("menus:{}", inp.panels.len()),
    ];
    json!({
        "stencil_id": inp.stencil_id,
        "stencil_digest": inp.stencil_digest,
        "topology_profile": inp.topology_profile,
        "workload_count": inp.workloads.len(),
        "total_workloads": ALL_WORKLOADS.len(),
        "omitted_workloads": omitted_workloads,
        "scheduled_job_count": inp.jobs.len(),
        "omitted_scheduled_jobs": omitted_jobs,
        "omitted_loops": omitted_loops,
        "includes_clamav_sidecar": includes_clamav,
        "includes_privileged_executor": includes_exec,
        "enabled_panel_count": inp.panels.len(),
        "total_panel_count": PANELS.len(),
        "omitted_panel_count": omitted_panels.len(),
        "disabled_panel_ids": omitted_panels,
        "disabled_loops": omitted_loops,
        "active_navigation_groups": active_groups.into_iter().collect::<Vec<_>>(),
        "enabled_feature_ids": enabled_features.into_iter().collect::<Vec<_>>(),
        "azure_rbac_posture": rbac_posture,
        "required_azure_roles": rbac_roles,
        "release_labels": release_labels,
        "feature_flags": feature_flags,
        "dependency_reasons": { "workloads": w_reasons, "loops": l_reasons },
        "apollo_diff_vs_full": {
            "retained_workloads": inp.workloads,
            "removed_workloads": omitted_workloads,
            "removed_sidecars": removed_sidecars,
            "retained_scheduled_jobs": inp.jobs,
            "removed_scheduled_jobs": omitted_jobs,
            "retained_loops": inp.loops,
            "removed_loops": omitted_loops,
            "retained_panel_count": inp.panels.len(),
            "removed_panel_count": omitted_panels.len(),
        },
        "terraform_flags": {
            "enable_document_ingestion_workloads": includes_clamav,
            "enable_isolated_executor": includes_exec,
            "product_profile_mode": "observation-first",
        },
        "console_build_command": format!("FDAI_STENCIL_ENABLED_PANELS='{}' cargo build -p fdai-console-v1", inp.panels.join(",")),
    })
}

struct PresetSpec<'a> {
    id: &'a str,
    title: &'a str,
    title_ko: &'a str,
    desc: &'a str,
    desc_ko: &'a str,
    topo: &'a str,
    workloads: &'a [&'a str],
    jobs: &'a [&'a str],
    loops: &'a [&'a str],
    addons: &'a [&'a str],
    panels: &'a [&'a str],
}

fn sorted_unique(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| String::from(*s)).collect::<BTreeSet<_>>().into_iter().collect()
}

fn build_preset(spec: &PresetSpec<'_>) -> Value {
    let ws = sorted_unique(spec.workloads);
    let js = sorted_unique(spec.jobs);
    let ls = sorted_unique(spec.loops);
    let ads = sorted_unique(spec.addons);
    let ps = sorted_unique(spec.panels);
    let stencil = json!({
        "schema_version": STENCIL_DEFINITION_SCHEMA,
        "stencil_id": spec.id,
        "title": spec.title,
        "title_ko": spec.title_ko,
        "description": spec.desc,
        "description_ko": spec.desc_ko,
        "topology_profile": spec.topo,
        "enabled_workloads": ws,
        "enabled_scheduled_jobs": js,
        "enabled_loops": ls,
        "enabled_addons": ads,
        "enabled_panel_ids": ps,
        "authority_granted": false,
    });
    let digest = format!("sha256:{}", sha256_hex(&canonical_json_bytes(&stencil)));
    let fp = evaluate_footprint(&FootprintInput {
        stencil_id: spec.id,
        stencil_digest: &digest,
        topology_profile: spec.topo,
        workloads: &ws,
        jobs: &js,
        loops: &ls,
        addons: &ads,
        panels: &ps,
    });
    json!({ "stencil": stencil, "footprint": fp })
}

#[must_use]
pub fn stencil_catalog_payload(state: &ReleaseHubState) -> Value {
    let lite_panels = fdai_contracts::console_menu_catalog::panel_ids_for_edition(
        fdai_contracts::console_menu_catalog::EDITION_LITE_ID,
    )
    .unwrap_or_default();
    let std_panels = fdai_contracts::console_menu_catalog::panel_ids_for_edition(
        fdai_contracts::console_menu_catalog::EDITION_STANDARD_ID,
    )
    .unwrap_or_default();
    let all_panel_ids = fdai_contracts::console_menu_catalog::panel_ids_for_edition(
        fdai_contracts::console_menu_catalog::EDITION_ENTERPRISE_ID,
    )
    .unwrap_or_else(|| PANELS.iter().map(|p| p.id).collect());
    let mut presets = vec![
        build_preset(&PresetSpec {
            id: "lite-observe-alert",
            title: "Lite: Agent-Driven Observe, Check Settings & Alert",
            title_ko: "경량 에디션: 에이전트 주도 변경·장애 감지 및 알림",
            desc: "Minimal Azure resource footprint running Core 15-agent pantheon and Operator API only, with RCA, exposure risk, and AI model cost in view.",
            desc_ko: "최소한의 Azure 리소스로 Core FDAI 에이전트 15종과 Operator API만 실행하며, 원인 분석·노출 위험·AI 모델 비용까지 확인하는 경량 버전입니다.",
            topo: "lite-observe-alert",
            workloads: LOCKED_WORKLOADS,
            jobs: LOCKED_JOBS,
            loops: LOCKED_LOOPS,
            addons: LITE_ADDONS,
            panels: &lite_panels,
        }),
        build_preset(&PresetSpec {
            id: "standard-sre",
            title: "Standard: SRE Detection, RCA & Governed Execution",
            title_ko: "표준 에디션: SRE 감지·근본원인 분석 및 승인 기반 조치",
            desc: "Adds topology workbench, human approval queue (HIL), runtime policies, and isolated executor.",
            desc_ko: "토폴로지 워크벤치, 인간 승인 대기열(HIL), 운영 정책, 격리 실행기를 포함한 표준 에디션입니다.",
            topo: "standard-sre",
            workloads: &["core-control-plane", "isolated-executor", "operator-service"],
            jobs: &["analyzer", "canary", "inventory"],
            loops: &["anomaly-analyzer", "inventory-reconciliation", "notification-dispatch", "remediation-execution", "saga-audit"],
            addons: &["enterprise-identity-governance", "governed-execution", "notifications", "policy-administration", "read-only-console"],
            panels: &std_panels,
        }),
        build_preset(&PresetSpec {
            id: "full-enterprise",
            title: "Full Enterprise: Complete Platform, Knowledge & FinOps",
            title_ko: "엔터프라이즈 에디션: 지식베이스·FinOps·코드보안 전체 통합",
            desc: "Enables all workloads, document ingestion, cost governance, code security, and assurance twin.",
            desc_ko: "문서 지식 수집, 비용 거버넌스, 코드 보안, 보증 트윈 등 Console v1의 모든 업무 메뉴를 활성화합니다.",
            topo: "full-enterprise",
            workloads: ALL_WORKLOADS,
            jobs: ALL_JOBS,
            loops: ALL_LOOPS,
            addons: ALL_ADDONS,
            panels: &all_panel_ids,
        }),
    ];
    for tpl in fdai_contracts::console_menu_catalog::edition_templates() {
        let w_refs: Vec<&str> = tpl.workloads.iter().map(String::as_str).collect();
        let j_refs: Vec<&str> = tpl.jobs.iter().map(String::as_str).collect();
        let l_refs: Vec<&str> = tpl.loops.iter().map(String::as_str).collect();
        let a_refs: Vec<&str> = tpl.addons.iter().map(String::as_str).collect();
        let p_refs: Vec<&str> = tpl.panels.iter().map(String::as_str).collect();
        presets.push(build_preset(&PresetSpec {
            id: &tpl.id,
            title: &tpl.title,
            title_ko: &tpl.title_ko,
            desc: &tpl.description,
            desc_ko: &tpl.description_ko,
            topo: &tpl.topology_profile,
            workloads: &w_refs,
            jobs: &j_refs,
            loops: &l_refs,
            addons: &a_refs,
            panels: &p_refs,
        }));
    }

    let panels_json: Vec<Value> = PANELS
        .iter()
        .map(|p| {
            json!({
                "id": p.id,
                "path": p.path,
                "group": p.group,
                "label": p.label,
                "label_ko": p.label_ko,
                "locked": p.locked,
                "required_workloads": p.workloads,
                "required_loops": p.loops,
                "required_addons": p.addons,
                "required_panels": fdai_contracts::console_menu_catalog::directly_required_panels(p.id),
                "feature_ids": p.features,
            })
        })
        .collect();

    let commit_sha = detect_git_head_sha().unwrap_or_else(|| "0".repeat(40));
    json!({
        "detected_source_commit": commit_sha,
        "detected_source_ref": "HEAD",
        "navigation_groups": CONSOLE_V1_GROUPS,
        "registry": state.registry_inventory_payload(),
        "presets": presets,
        "panels": panels_json,
        "workloads": ALL_WORKLOADS,
        "locked_workloads": LOCKED_WORKLOADS,
        "workloads_catalog": [
            {"id": "core-control-plane", "label": "Core Control Plane (15-Agent Pantheon)", "label_ko": "코어 컨트롤 플레인 (FDAI 에이전트 15종)", "summary": "In-process event bus running all 15 Pantheon agents and Saga audit.", "summary_ko": "FDAI 에이전트 15종, T0/T1/T2 신뢰 라우팅, 해시 체인 감사를 구동합니다.", "agents": ["Huginn", "Heimdall", "Tyr", "Mimir", "Odin", "Forseti", "Bragi", "Saga"], "locked": true},
            {"id": "operator-service", "label": "Operator API & Console Read Service", "label_ko": "운영자 API 및 Console 프로젝션 서비스", "summary": "Non-privileged API serving Console projections, alerts, and bounded requests.", "summary_ko": "Console 화면 조회, 인시던트/알림 피드 및 권한 검증 요청을 처리합니다.", "agents": ["Bragi", "Var", "Saga"], "locked": true},
            {"id": "isolated-executor", "label": "Isolated Action Executor", "label_ko": "격리된 조치 실행기 (Isolated Executor)", "summary": "Holds scoped Azure mutation identity to execute approved remediation plans.", "summary_ko": "인간 승인(HIL)을 거친 리소스 변경 및 복구 조치를 수행합니다.", "agents": ["Thor", "Vidar", "Idunn"], "locked": false},
            {"id": "document-ingestion-api", "label": "Document Ingestion Gateway API", "label_ko": "문서 지식 수집 게이트웨이 API", "summary": "Receives uploaded runbooks and architecture documents for knowledge indexing.", "summary_ko": "업로드된 런북 및 아키텍처 문서를 수신하는 수집 게이트웨이입니다.", "agents": ["Huginn", "Heimdall", "Muninn"], "locked": false},
            {"id": "document-processing-worker", "label": "Document Processing Worker (+ ClamAV)", "label_ko": "문서 처리 워커 (+ ClamAV 백신 사이드카)", "summary": "Scans documents with ClamAV and extracts embeddings into pgvector.", "summary_ko": "ClamAV 악성코드 검사 및 문서 파싱·임베딩을 수행합니다.", "agents": ["Muninn", "Norns", "Saga"], "locked": false},
        ],
        "scheduled_jobs": ALL_JOBS,
        "locked_scheduled_jobs": LOCKED_JOBS,
        "scheduled_jobs_catalog": [
            {"id": "inventory", "label": "Inventory Reconciler CronJob", "label_ko": "인벤토리 변경 감지 스케줄러", "summary": "Scheduled Azure Resource Graph & Kubernetes topology discovery tick.", "summary_ko": "주기적으로 리소스 인벤토리와 토폴로지 변경 사항을 동기화합니다.", "agents": ["Huginn", "Tyr"], "locked": true},
            {"id": "analyzer", "label": "Anomaly & Health Analyzer CronJob", "label_ko": "장애 및 헬스 분석 스케줄러", "summary": "Scheduled metric, SLO, and Resource Health deterministic evaluation tick.", "summary_ko": "주기적으로 메트릭·SLO·리소스 헬스를 검사해 이상 징후를 판정합니다.", "agents": ["Heimdall", "Mimir", "Odin"], "locked": true},
            {"id": "canary", "label": "Synthetic Canary Observer CronJob", "label_ko": "카나리 자가 진단 스케줄러", "summary": "Verifies end-to-end control-plane liveness and post-upgrade canary health.", "summary_ko": "컨트롤 플레인의 종단간 응답성과 업그레이드 후 카나리 상태를 검증합니다.", "agents": ["Vidar", "Heimdall"], "locked": false},
            {"id": "cost-collector", "label": "Cost Telemetry Collector CronJob", "label_ko": "비용 텔레메트리 수집 스케줄러", "summary": "Scheduled retail price and billing meter synchronization job.", "summary_ko": "클라우드 과금 데이터 및 소매 요금표를 주기적으로 수집합니다.", "agents": ["Huginn", "Norns"], "locked": false},
        ],
        "loops": ALL_LOOPS,
        "locked_loops": LOCKED_LOOPS,
        "loops_catalog": [
            {"id": "inventory-reconciliation", "label": "Resource Change & Changed Setting Detection", "label_ko": "리소스 변경과 달라진 설정 감지", "summary": "Observes Azure Resource Graph snapshots and detects changed settings.", "summary_ko": "리소스 스냅샷을 수집해 변경·이탈을 감지합니다.", "agents": ["Huginn", "Tyr", "Heimdall"], "locked": true},
            {"id": "anomaly-analyzer", "label": "Failure & Anomaly Detection", "label_ko": "장애 및 이상 징후 감지", "summary": "Evaluates metrics, health, and deterministic T0 rules to open incidents.", "summary_ko": "규칙 기반(T0) 규칙으로 장애 인시던트를 생성합니다.", "agents": ["Heimdall", "Mimir", "Odin", "Forseti"], "locked": true},
            {"id": "notification-dispatch", "label": "Alert & Briefing Notification Dispatch", "label_ko": "알림 및 브리핑 발송", "summary": "Composes localized incident briefings and dispatches alerts.", "summary_ko": "한국어/영어 장애 브리핑을 작성해 알림을 발송합니다.", "agents": ["Bragi", "Var"], "locked": true},
            {"id": "saga-audit", "label": "Hash-Chained Audit Ledger", "label_ko": "해시 체인 불변 감사 원장", "summary": "Records every observation, detection, and notification in a tamper-evident chain.", "summary_ko": "모든 감지 결과와 알림 증적을 해시 체인 원장에 기록합니다.", "agents": ["Saga"], "locked": true},
            {"id": "remediation-execution", "label": "Governed Remediation & Rollback Loop", "label_ko": "승인 기반 자동 조치 및 롤백 루프", "summary": "Routes high-risk actions through HIL approval, dry-run, and verification.", "summary_ko": "위험 게이트, 인간 승인(HIL), 사전 검증, 실행 및 효과 검증을 수행합니다.", "agents": ["Forseti", "Var", "Thor", "Vidar", "Idunn"], "locked": false},
            {"id": "document-ingestion", "label": "Document Knowledge Ingestion Loop", "label_ko": "문서 및 외부 지식베이스 수집 루프", "summary": "Ingests, scans, and indexes operational documents and Git knowledge sources.", "summary_ko": "운영 문서와 Git 지식 소스를 수집·검증·인덱싱합니다.", "agents": ["Huginn", "Muninn", "Norns"], "locked": false},
            {"id": "cost-governance", "label": "Cloud Cost Governance & FinOps Loop", "label_ko": "클라우드 비용 거버넌스 및 이상 감지", "summary": "Collects billing telemetry, detects spend anomalies, and evaluates SKU sizing.", "summary_ko": "클라우드 비용 급증을 감지하고 SKU 최적화 권장안을 도출합니다.", "agents": ["Mimir", "Odin", "Norns"], "locked": false},
            {"id": "code-security", "label": "Repository Code Security Scanning Loop", "label_ko": "저장소 코드 보안 취약점 스캔 루프", "summary": "Scans connected repositories and surfaces SARIF/dataflow findings.", "summary_ko": "연결된 소스 저장소의 보안 취약점을 정적 분석합니다.", "agents": ["Heimdall", "Forseti", "Saga"], "locked": false},
            {"id": "assurance-twin", "label": "Digital Assurance Twin Loop", "label_ko": "보증 디지털 트윈 시뮬레이션 루프", "summary": "Evaluates change impact and resilience posture against twin state projections.", "summary_ko": "디지털 트윈 투영으로 변경 영향도와 복원력을 사전 검증합니다.", "agents": ["Loki", "Tyr", "Vidar"], "locked": false},
        ],
        "addons": ALL_ADDONS,
        "locked_addons": LOCKED_ADDONS,
        "locked_panels": LOCKED_PANELS,
    })
}

pub fn compose_stencil_response(
    state: &ReleaseHubState,
    body: &Map<String, Value>,
) -> Result<Value, CatalogError> {
    let stencil_id = body
        .get("stencil_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 63 && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
        .ok_or_else(|| CatalogError::unprocessable("Invalid Stencil compose fields: stencil_id."))?;
    let release_version = body
        .get("release_version")
        .and_then(Value::as_str)
        .unwrap_or("1.0.0");
    if !is_valid_semver(release_version) {
        return Err(CatalogError::unprocessable("release_version must be canonical SemVer."));
    }
    let title = body.get("title").and_then(Value::as_str).unwrap_or(stencil_id);
    let title_ko = body.get("title_ko").and_then(Value::as_str).unwrap_or(title);
    let description = body.get("description").and_then(Value::as_str).unwrap_or("Custom FDAI Stencil");
    let description_ko = body.get("description_ko").and_then(Value::as_str).unwrap_or(description);
    let auto_resolve = body.get("auto_resolve_dependencies").and_then(Value::as_bool).unwrap_or(true);
    let mut topology = body
        .get("topology_profile")
        .and_then(Value::as_str)
        .unwrap_or("lite-observe-alert")
        .to_string();
    if !matches!(topology.as_str(), "lite-observe-alert" | "standard-sre" | "full-enterprise") {
        return Err(CatalogError::unprocessable("Unsupported topology_profile."));
    }

    let mut panels: BTreeSet<String> = LOCKED_PANELS.iter().map(|s| String::from(*s)).collect();
    if let Some(arr) = body.get("requested_panel_ids").and_then(Value::as_array) {
        for item in arr {
            let pid = item.as_str().ok_or_else(|| CatalogError::unprocessable("Invalid panel id."))?;
            if !PANELS.iter().any(|p| p.id == pid) {
                return Err(CatalogError::unprocessable(format!("Unknown panel id: {pid}")));
            }
            panels.insert(pid.to_string());
        }
    }
    let mut workloads: BTreeSet<String> = LOCKED_WORKLOADS.iter().map(|s| String::from(*s)).collect();
    if let Some(arr) = body.get("requested_workloads").and_then(Value::as_array) {
        for item in arr {
            let w = item.as_str().ok_or_else(|| CatalogError::unprocessable("Invalid workload."))?;
            if !ALL_WORKLOADS.contains(&w) { return Err(CatalogError::unprocessable(format!("Unknown workload: {w}"))); }
            workloads.insert(w.to_string());
        }
    }
    let mut jobs: BTreeSet<String> = LOCKED_JOBS.iter().map(|s| String::from(*s)).collect();
    if let Some(arr) = body.get("requested_scheduled_jobs").and_then(Value::as_array) {
        for item in arr {
            let j = item.as_str().ok_or_else(|| CatalogError::unprocessable("Invalid job."))?;
            if !ALL_JOBS.contains(&j) { return Err(CatalogError::unprocessable(format!("Unknown scheduled job: {j}"))); }
            jobs.insert(j.to_string());
        }
    }
    let mut loops: BTreeSet<String> = LOCKED_LOOPS.iter().map(|s| String::from(*s)).collect();
    if let Some(arr) = body.get("requested_loops").and_then(Value::as_array) {
        for item in arr {
            let l = item.as_str().ok_or_else(|| CatalogError::unprocessable("Invalid loop."))?;
            if !ALL_LOOPS.contains(&l) { return Err(CatalogError::unprocessable(format!("Unknown loop: {l}"))); }
            loops.insert(l.to_string());
        }
    }
    let mut addons: BTreeSet<String> = LOCKED_ADDONS.iter().map(|s| String::from(*s)).collect();
    if let Some(arr) = body.get("requested_addons").and_then(Value::as_array) {
        for item in arr {
            let a = item.as_str().ok_or_else(|| CatalogError::unprocessable("Invalid addon."))?;
            if !ALL_ADDONS.contains(&a) { return Err(CatalogError::unprocessable(format!("Unknown addon: {a}"))); }
            addons.insert(a.to_string());
        }
    }

    if auto_resolve {
        panels = fdai_contracts::console_menu_catalog::resolve_required_panels(&panels);
        for pid in &panels {
            if let Some(spec) = PANELS.iter().find(|p| p.id == pid) {
                for w in spec.workloads { workloads.insert((*w).to_string()); }
                for l in spec.loops { loops.insert((*l).to_string()); }
                for a in spec.addons { addons.insert((*a).to_string()); }
            }
        }
        if loops.contains("document-ingestion") || workloads.contains("document-ingestion-api") || workloads.contains("document-processing-worker") {
            loops.insert(String::from("document-ingestion"));
            workloads.insert(String::from("document-ingestion-api"));
            workloads.insert(String::from("document-processing-worker"));
        }
        if loops.contains("remediation-execution") || workloads.contains("isolated-executor") {
            loops.insert(String::from("remediation-execution"));
            workloads.insert(String::from("isolated-executor"));
            addons.insert(String::from("enterprise-identity-governance"));
            addons.insert(String::from("governed-execution"));
        }
        if loops.contains("cost-governance") || jobs.contains("cost-collector") {
            loops.insert(String::from("cost-governance"));
            jobs.insert(String::from("cost-collector"));
        }
        if addons.contains("governed-execution") || addons.contains("policy-administration") {
            addons.insert(String::from("enterprise-identity-governance"));
        }
        if loops.contains("document-ingestion") {
            topology = String::from("full-enterprise");
        } else if topology == "lite-observe-alert"
            && (workloads.len() > LOCKED_WORKLOADS.len() || addons.contains("governed-execution") || loops.contains("remediation-execution"))
        {
            topology = String::from("standard-sre");
        }
    } else {
        for pid in &panels {
            for r in fdai_contracts::console_menu_catalog::directly_required_panels(pid) {
                if !panels.contains(r) {
                    return Err(CatalogError::unprocessable(format!("Panel '{pid}' requires panel '{r}'.")));
                }
            }
            if let Some(spec) = PANELS.iter().find(|p| p.id == pid) {
                for w in spec.workloads {
                    if !workloads.contains(*w) {
                        return Err(CatalogError::unprocessable(format!("Panel '{pid}' requires workload '{w}'.")));
                    }
                }
                for l in spec.loops {
                    if !loops.contains(*l) {
                        return Err(CatalogError::unprocessable(format!("Panel '{pid}' requires loop '{l}'.")));
                    }
                }
                for a in spec.addons {
                    if !addons.contains(*a) {
                        return Err(CatalogError::unprocessable(format!("Panel '{pid}' requires add-on '{a}'.")));
                    }
                }
            }
        }
        if topology == "lite-observe-alert"
            && (workloads.iter().any(|w| !LOCKED_WORKLOADS.contains(&w.as_str())) || loops.contains("remediation-execution"))
        {
            return Err(CatalogError::unprocessable(
                "topology_profile 'lite-observe-alert' is observation-only and allows only core workloads.",
            ));
        }
    }

    let ws_vec: Vec<String> = workloads.into_iter().collect();
    let js_vec: Vec<String> = jobs.into_iter().collect();
    let ls_vec: Vec<String> = loops.into_iter().collect();
    let ads_vec: Vec<String> = addons.into_iter().collect();
    let ps_vec: Vec<String> = panels.into_iter().collect();
    let stencil_obj = json!({
        "schema_version": STENCIL_DEFINITION_SCHEMA,
        "stencil_id": stencil_id,
        "title": title,
        "title_ko": title_ko,
        "description": description,
        "description_ko": description_ko,
        "topology_profile": topology,
        "enabled_workloads": ws_vec,
        "enabled_scheduled_jobs": js_vec,
        "enabled_loops": ls_vec,
        "enabled_addons": ads_vec,
        "enabled_panel_ids": ps_vec,
        "authority_granted": false,
    });
    let stencil_digest = format!("sha256:{}", sha256_hex(&canonical_json_bytes(&stencil_obj)));

    let raw_commit = body.get("source_commit").and_then(Value::as_str).unwrap_or("auto").trim();
    let (source_commit, provenance_mode) = if raw_commit.is_empty() || raw_commit == "auto" {
        if let Some(sha) = detect_git_head_sha() {
            (sha, "workspace-git-head (HEAD)")
        } else {
            (sha256_hex(format!("{stencil_digest}:{release_version}").as_bytes())[..40].to_string(), "derived-from-stencil-digest")
        }
    } else if raw_commit == "derived" {
        (sha256_hex(format!("{stencil_digest}:{release_version}").as_bytes())[..40].to_string(), "derived-from-stencil-digest")
    } else if is_hex_len(raw_commit, 40) {
        (raw_commit.to_string(), "explicit-commit-sha")
    } else {
        return Err(CatalogError::unprocessable("source_commit must be 'auto', 'derived', or a 40-char hex SHA."));
    };

    let fp_inp = FootprintInput {
        stencil_id,
        stencil_digest: &stencil_digest,
        topology_profile: &topology,
        workloads: &ws_vec,
        jobs: &js_vec,
        loops: &ls_vec,
        addons: &ads_vec,
        panels: &ps_vec,
    };
    let mut footprint = evaluate_footprint(&fp_inp);
    let feature_flags = footprint.get("feature_flags").cloned().unwrap_or_else(|| compile_feature_flags(&fp_inp));

    let mut explicit_digests: BTreeMap<String, String> = BTreeMap::new();
    if let Some(raw_digests) = body.get("image_digests") {
        let Some(obj) = raw_digests.as_object() else {
            return Err(CatalogError::unprocessable("image_digests must be a JSON object mapping component -> sha256 digest."));
        };
        for (comp, val) in obj {
            let known = ALL_WORKLOADS.contains(&comp.as_str())
                || SYNCED_COMPONENT_DIGESTS.iter().any(|&(c, _)| c == comp.as_str());
            if !known {
                return Err(CatalogError::unprocessable(format!("Unknown workload in image_digests: {comp}")));
            }
            let Some(dg) = val.as_str().map(str::trim).filter(|s| is_valid_sha256_digest(s)) else {
                return Err(CatalogError::unprocessable(format!("Invalid sha256 digest for workload '{comp}'.")));
            };
            explicit_digests.insert(comp.clone(), dg.to_string());
        }
    }

    let mut image_components = ws_vec.clone();
    if !image_components.iter().any(|c| c == "console-v1") {
        image_components.insert(0, String::from("console-v1"));
    }
    let mut images = Map::new();
    let mut image_provenance = Map::new();
    let mut real_digest_count: usize = 0;
    for w in &image_components {
        if let Some(dg) = explicit_digests.get(w) {
            images.insert(w.clone(), Value::String(dg.clone()));
            image_provenance.insert(w.clone(), Value::String(String::from("explicit-image-digest")));
            real_digest_count += 1;
        } else if let Some((dg, prov)) = state.resolve_component_digest(w, Some(release_version)) {
            images.insert(w.clone(), Value::String(dg));
            image_provenance.insert(w.clone(), Value::String(String::from(prov)));
            if prov == "uploaded-oci-manifest" {
                real_digest_count += 1;
            }
        } else if let Some(&(_, dg)) = SYNCED_COMPONENT_DIGESTS.iter().find(|&&(c, _)| c == w.as_str()) {
            images.insert(w.clone(), Value::String(dg.to_string()));
            image_provenance.insert(w.clone(), Value::String(String::from("synchronized-seed-fallback")));
        }
    }
    let all_real_digests_bound = !image_components.is_empty() && real_digest_count == image_components.len();
    let manifest = json!({
        "schema_version": "fdai.application-release.v2",
        "release_id": release_version,
        "source_commit": source_commit,
        "platform_tag": format!("v{release_version}-{stencil_id}"),
        "stencil": {
            "stencil_id": stencil_id,
            "stencil_digest": stencil_digest,
            "topology_profile": topology,
            "enabled_workloads": ws_vec,
            "enabled_scheduled_jobs": js_vec,
            "enabled_loops": ls_vec,
            "enabled_panel_ids": ps_vec,
            "feature_flags": feature_flags,
        },
        "feature_flags": feature_flags,
        "images": Value::Object(images),
    });

    if let Some(obj) = footprint.as_object_mut() {
        obj.insert(String::from("source_commit"), Value::String(source_commit));
        obj.insert(String::from("source_provenance_mode"), Value::String(String::from(provenance_mode)));
        obj.insert(String::from("image_provenance"), Value::Object(image_provenance));
        obj.insert(String::from("all_real_digests_bound"), Value::Bool(all_real_digests_bound));
        obj.insert(String::from("registry_pipeline"), state.registry_inventory_payload());
    }

    Ok(json!({
        "stencil": stencil_obj,
        "footprint": footprint,
        "release_manifest": manifest,
    }))
}

#[must_use]
pub fn stencil_decisions_payload() -> Value {
    json!({
        "product_decision_register": [
            {"id": "PD-01", "decision": "Fixed 15-agent pantheon is immutable across all Stencils."},
            {"id": "PD-02", "decision": "Saga hash-chained audit and Trial watermark cannot be disabled."},
            {"id": "PD-03", "decision": "Inactive menus and loops fail closed at build and runtime."},
        ],
        "reviewed_drafts": {
            "lite-observe-alert": { "topology_profile": "lite-observe-alert", "locked_workloads": LOCKED_WORKLOADS },
            "standard-sre": { "topology_profile": "standard-sre", "workloads": ["core-control-plane", "isolated-executor", "operator-service"] },
            "full-enterprise": { "topology_profile": "full-enterprise", "workloads": ALL_WORKLOADS },
        },
        "feature_mappings": {
            "F01": {"title": "Core Identity & Scope", "panels": ["dashboard", "scope", "settings-general", "settings-iam", "settings-scope"]},
            "F02": {"title": "Ontology & Changed Settings", "panels": ["live", "architecture", "ontology", "configuration-baselines"]},
            "F04": {"title": "Anomaly Detection & RCA", "panels": ["incidents", "rules", "trace", "rca"]},
            "F06": {"title": "Governed Autonomy & HIL", "panels": ["hil-queue", "blast-radius", "promotion-gates"]},
            "F09": {"title": "Cost Governance", "panels": ["llm-cost", "cost-governance"]},
            "F10": {"title": "Audit & Evidence", "panels": ["audit", "reports", "trace"]},
        },
    })
}

fn detect_git_head_sha() -> Option<String> {
    for base in [Path::new("."), Path::new(".."), Path::new("../..")] {
        let head = base.join(".git/HEAD");
        if let Ok(content) = fs::read_to_string(&head) {
            let trimmed = content.trim();
            if is_hex_len(trimmed, 40) {
                return Some(trimmed.to_string());
            }
            if let Some(ref_path) = trimmed.strip_prefix("ref: ") {
                if let Ok(sha) = fs::read_to_string(base.join(".git").join(ref_path)) {
                    let s = sha.trim();
                    if is_hex_len(s, 40) {
                        return Some(s.to_string());
                    }
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn repo_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .expect("workspace root")
    }

    fn extract_rust_panels_const(source: &str) -> Vec<String> {
        let marker = "const PANELS:";
        let start = source.find(marker).expect("const PANELS declaration");
        let after = &source[start..];
        let lb = after.find('[').expect("panels array start");
        let rest = &after[lb + 1..];
        let body_start = rest.find('=').expect("panels assignment");
        let after_eq = &rest[body_start..];
        let arr_l = after_eq.find('[').expect("panels literal start");
        let arr_r = after_eq.find("];").expect("panels literal end");
        let mut ids = Vec::new();
        let mut cursor = &after_eq[arr_l + 1..arr_r];
        while let Some(q1) = cursor.find('"') {
            let after_q1 = &cursor[q1 + 1..];
            let Some(q2) = after_q1.find('"') else { break };
            ids.push(after_q1[..q2].to_string());
            cursor = &after_q1[q2 + 1..];
        }
        ids
    }

    /// Screens that the lab menu lists while their page and address stay in governance.
    const LISTED_IN_LABS: &[&str] = &["workflow-builder", "automation-blueprints"];

    fn expected_console_v1_canonical_path(group: &str, panel_id: &str) -> String {
        if panel_id == "command-deck-chat" {
            return String::from("/chat");
        }
        if panel_id == "agents" {
            return String::from("/agents");
        }
        if panel_id == "labs" {
            return String::from("/labs");
        }
        if let Some(suffix) = panel_id.strip_prefix("settings-") {
            return format!("/settings/{suffix}");
        }
        format!("/{group}/{panel_id}")
    }

    fn extract_shell_js_labels(source: &str) -> BTreeMap<String, String> {
        let start = source
            .find("const NAV_DOMAINS = [")
            .expect("NAV_DOMAINS in fdai-console-shell.js");
        let end = source[start..]
            .find("\n  ];")
            .expect("end of NAV_DOMAINS");
        let block = &source[start..start + end];
        let mut labels = BTreeMap::new();
        for line in block.lines() {
            let Some(id_pos) = line.find("id: \"") else { continue };
            let Some(lbl_pos) = line.find("label: \"") else { continue };
            if !line.trim_start().starts_with("{ id:") {
                continue;
            }
            let id_tail = &line[id_pos + 5..];
            let Some(id_end) = id_tail.find('"') else { continue };
            let id = &id_tail[..id_end];
            let lbl_tail = &line[lbl_pos + 8..];
            let Some(lbl_end) = lbl_tail.find('"') else { continue };
            let lbl = &lbl_tail[..lbl_end];
            labels.insert(id.to_string(), lbl.to_string());
        }
        labels.insert(String::from("command-deck-chat"), String::from("AI 채팅"));
        labels
    }

    #[test]
    fn stencil_panels_match_console_v1_domains_paths_and_labels() {
        let root = repo_root();
        let domain_files = [
            ("overview", "console_rs/src/domains/overview.rs"),
            ("operations", "console_rs/src/domains/operations.rs"),
            ("agents", "console_rs/src/domains/agents.rs"),
            ("governance", "console_rs/src/domains/governance.rs"),
            ("evidence", "console_rs/src/domains/evidence.rs"),
            ("chat", "console_rs/src/domains/chat.rs"),
            ("labs", "console_rs/src/domains/labs.rs"),
            ("settings", "console_rs/src/domains/settings.rs"),
        ];
        let read_domain_src = |rel_path: &str| -> String {
            let single = root.join(rel_path);
            if single.is_file() {
                return fs::read_to_string(&single).expect(rel_path);
            }
            let dir = single.with_extension("");
            let mut files: Vec<_> = fs::read_dir(&dir)
                .unwrap_or_else(|e| panic!("{rel_path} (or dir {}): {e}", dir.display()))
                .filter_map(|e| e.ok().map(|x| x.path()))
                .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("rs"))
                .collect();
            files.sort();
            let mut combined = String::new();
            for p in files {
                combined.push_str(&fs::read_to_string(&p).expect("domain submodule"));
                combined.push('\n');
            }
            combined
        };
        let mut expected_pairs: Vec<(&str, String)> = Vec::new();
        for (group, rel_path) in domain_files {
            let src = read_domain_src(rel_path);
            for pid in extract_rust_panels_const(&src) {
                let listed = if LISTED_IN_LABS.contains(&pid.as_str()) { "labs" } else { group };
                expected_pairs.push((listed, pid));
            }
        }
        let actual_pairs: Vec<(&str, String)> = PANELS
            .iter()
            .map(|p| (p.group, p.id.to_string()))
            .collect();
        assert_eq!(actual_pairs, expected_pairs, "Release Hub PANELS must match the Console v1 domain panels");

        let shell_js_raw = fs::read_to_string(root.join("console_rs/assets/js/fdai-console-shell.js"))
            .expect("fdai-console-shell.js");
        let mut shell_js = String::new();
        for line in shell_js_raw.lines() {
            let tr = line.trim();
            if let Some(rest) = tr.strip_prefix("/* @include:") {
                if let Some(inc) = rest.strip_suffix("*/") {
                    let inc_path = root.join("console_rs/assets").join(inc.trim());
                    shell_js.push_str(&fs::read_to_string(&inc_path).expect("shell include"));
                    shell_js.push('\n');
                    continue;
                }
            }
            shell_js.push_str(line);
            shell_js.push('\n');
        }
        let mut shell_labels = extract_shell_js_labels(&shell_js);
        // Subtab-only panels (not duplicated in left explorer) declare their canonical Korean title in domain templates
        for tpl_rel in [
            "console_rs/templates/operations.html",
            "console_rs/templates/governance.html",
        ] {
            let tpl = fs::read_to_string(root.join(tpl_rel)).expect(tpl_rel);
            let mut cur = tpl.as_str();
            while let Some(pos) = cur.find("data-panel-tab=\"") {
                let after_tab = &cur[pos + 16..];
                let Some(tab_end) = after_tab.find('"') else { break };
                let pid = &after_tab[..tab_end];
                let rest = &after_tab[tab_end + 1..];
                let line_end = rest.find('\n').unwrap_or(rest.len());
                let line_slice = &rest[..line_end];
                if let Some(tpos) = line_slice.find("data-panel-title=\"") {
                    let after_t = &line_slice[tpos + 18..];
                    if let Some(tend) = after_t.find('"') {
                        shell_labels
                            .entry(pid.to_string())
                            .or_insert_with(|| after_t[..tend].to_string());
                    }
                }
                cur = rest;
            }
        }

        let unlisted = shell_js
            .lines()
            .find(|line| line.contains("const UNLISTED_PANELS"))
            .unwrap_or("");
        let mut seen_paths = BTreeSet::new();
        for panel in PANELS {
            let page = if LISTED_IN_LABS.contains(&panel.id) { "governance" } else { panel.group };
            let expected_path = expected_console_v1_canonical_path(page, panel.id);
            assert_eq!(
                panel.path, expected_path,
                "panel '{}' path must match Console v1 canonical_panel_path",
                panel.id
            );
            assert!(
                seen_paths.insert(panel.path),
                "duplicate canonical path '{}'",
                panel.path
            );
            // A panel the shell names as unlisted has no menu entry, so no label to compare.
            if !shell_labels.contains_key(panel.id)
                && unlisted.contains(&format!("[\"{}\", ", panel.id))
            {
                continue;
            }
            let expected_ko = shell_labels
                .get(panel.id)
                .unwrap_or_else(|| panic!("missing panel '{}' in fdai-console-shell.js", panel.id));
            assert_eq!(
                panel.label_ko, expected_ko,
                "panel '{}' Korean label must match Console v1 shell navigation",
                panel.id
            );
        }
    }

    #[test]
    fn stencil_presets_and_console_build_command_align_with_console_v1() {
        let st = ReleaseHubState::open_ephemeral();
        let catalog = stencil_catalog_payload(&st);
        let panels = catalog["panels"].as_array().expect("panels array");
        assert_eq!(panels.len(), 73);
        let presets = catalog["presets"].as_array().expect("presets array");
        let counts: Vec<(&str, usize)> = presets
            .iter()
            .map(|entry| {
                let id = entry["stencil"]["stencil_id"].as_str().unwrap_or("");
                let n = entry["stencil"]["enabled_panel_ids"]
                    .as_array()
                    .map_or(0, Vec::len);
                let cmd = entry["footprint"]["console_build_command"]
                    .as_str()
                    .unwrap_or("");
                assert!(
                    cmd.contains("cargo build -p fdai-console-v1"),
                    "preset '{id}' build command must target fdai-console-v1"
                );
                (id, n)
            })
            .collect();
        assert_eq!(
            counts,
            vec![
                ("lite-observe-alert", 27),
                ("standard-sre", 52),
                ("full-enterprise", 67),
                ("role-sre-agent", 30),
                ("role-change-management", 24),
                ("role-security-watch", 23),
                ("role-finops-cost", 18),
            ]
        );
    }

    fn compose(body: Value) -> Result<Value, CatalogError> {
        let st = ReleaseHubState::open_ephemeral();
        compose_stencil_response(&st, body.as_object().expect("object body"))
    }

    fn string_set(value: &Value) -> BTreeSet<String> {
        value.as_array().expect("array").iter().filter_map(Value::as_str).map(String::from).collect()
    }

    #[test]
    fn hub_panel_table_matches_the_shared_menu_catalog() {
        let shared = &fdai_contracts::console_menu_catalog::console_menu_catalog().panels;
        assert_eq!(PANELS.len(), shared.len());
        for (hub, cat) in PANELS.iter().zip(shared) {
            assert_eq!(
                (hub.id, hub.path, hub.group, hub.label, hub.label_ko, hub.locked),
                (cat.id.as_str(), cat.path.as_str(), cat.group.as_str(), cat.label.as_str(), cat.label_ko.as_str(), cat.locked)
            );
            assert_eq!(hub.workloads, cat.workloads, "{} workloads", hub.id);
            assert_eq!(hub.loops, cat.loops, "{} loops", hub.id);
            assert_eq!(hub.addons, cat.addons, "{} addons", hub.id);
            assert_eq!(hub.features, cat.features, "{} features", hub.id);
        }
    }

    #[test]
    fn stencil_feature_mappings_reference_active_panels_only() {
        let decisions = stencil_decisions_payload();
        for (feature, entry) in decisions["feature_mappings"].as_object().expect("mappings") {
            for pid in string_set(&entry["panels"]) {
                assert!(PANELS.iter().any(|p| p.id == pid), "{feature} references inactive panel '{pid}'");
            }
        }
    }

    #[test]
    fn composing_a_preset_releases_exactly_the_menus_its_card_shows() {
        let catalog = stencil_catalog_payload(&ReleaseHubState::open_ephemeral());
        for preset in catalog["presets"].as_array().expect("presets") {
            let shown = &preset["stencil"];
            let id = shown["stencil_id"].as_str().expect("id");
            let composed = compose(json!({
                "stencil_id": id,
                "topology_profile": shown["topology_profile"],
                "requested_panel_ids": shown["enabled_panel_ids"],
                "requested_workloads": shown["enabled_workloads"],
                "requested_scheduled_jobs": shown["enabled_scheduled_jobs"],
                "requested_loops": shown["enabled_loops"],
                "requested_addons": shown["enabled_addons"],
            }))
            .unwrap_or_else(|_| panic!("preset '{id}' must compose"));
            for axis in ["enabled_panel_ids", "enabled_workloads", "enabled_scheduled_jobs", "enabled_loops", "enabled_addons"] {
                assert_eq!(composed["stencil"][axis], shown[axis], "preset '{id}' {axis}");
            }
        }
    }

    #[test]
    fn composing_change_management_brings_or_demands_its_policy_menu() {
        let request = |auto: bool| json!({
            "stencil_id": "custom-change",
            "topology_profile": "standard-sre",
            "requested_panel_ids": ["change-requests"],
            "requested_workloads": ["isolated-executor"],
            "requested_loops": ["remediation-execution"],
            "requested_addons": ["enterprise-identity-governance", "governed-execution"],
            "auto_resolve_dependencies": auto,
        });
        let composed = compose(request(true)).ok().expect("auto-resolved compose");
        assert!(string_set(&composed["stencil"]["enabled_panel_ids"]).contains("change-policies"));
        assert!(compose(request(false)).is_err());
    }
}
