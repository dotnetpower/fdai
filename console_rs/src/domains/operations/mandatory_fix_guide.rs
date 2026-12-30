// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Where each mandatory-monitoring cause is fixed.
//!
//! One table keyed by engine advisory code. A cause points to exactly one place: a Console
//! screen, the rule definition, or (when only the environment or Azure can fix it) an exact
//! instruction to copy. Unknown codes fall back to the remediation text the engine sent.

use serde_json::{json, Value};

pub(super) const SCOPE_HREF: &str = "/settings/scope";
pub(super) const ALERT_INTAKE_HREF: &str = "/settings/integrations#slAzureAlertIntakeCard";
pub(super) const ENVIRONMENT_HREF: &str = "/settings/environment";
pub(super) const DEFINITIONS_HREF: &str = "/governance/rules?framework=mandatory-monitoring";

/// Console-only causes for controls that no engine advisory explains.
pub(super) const CAUSE_NO_EVIDENCE: &str = "no_evidence_yet";
pub(super) const CAUSE_ABSTAINED: &str = "evaluation_abstained";
pub(super) const CAUSE_NO_COST: &str = "no_budget_alert_yet";

const TELEMETRY_SILENCE_PREFIX: &str = "telemetry_silence_";

/// `(english, korean)`.
pub(super) type Bilingual = (&'static str, &'static str);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fix {
    /// Settings > monitoring scope: log collection and read permissions.
    Scope,
    /// Settings > integrations: the Azure alert intake card.
    AlertIntake,
    /// Operating rules > mandatory monitoring: the setting with this name, changed with clicks.
    Setup(&'static str),
    /// Settings > environment: a saved value that the services read when they start.
    Environment,
    /// FDAI fills it by itself as records arrive.
    Learned,
    /// The definition list.
    DefinitionList,
    /// Only the environment or Azure can fix it: where to apply, and the exact text to copy.
    Instruction {
        place: Bilingual,
        copy: &'static str,
    },
    /// Informational: nothing to fix.
    NothingToDo,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct CauseGuide {
    pub code: &'static str,
    pub title: Bilingual,
    pub fix: Fix,
}

const CORE_ENV: Bilingual = (
    "Set on core-control-plane, then restart it",
    "core-control-plane 환경 변수에 설정한 뒤 재시작",
);
const TERRAFORM: Bilingual = ("Add to your Terraform variables", "Terraform 변수에 추가");
const AZURE_CLI: Bilingual = ("Run with Azure CLI", "Azure CLI에서 실행");
const ENTRA_CENTER: Bilingual = (
    "Open in the Microsoft Entra admin center",
    "Microsoft Entra 관리 센터에서 열기",
);

const ENTRA_CENTER_HREF: &str = "https://entra.microsoft.com/";

const fn guide(code: &'static str, title: Bilingual, fix: Fix) -> CauseGuide {
    CauseGuide { code, title, fix }
}

const fn instruct(place: Bilingual, copy: &'static str) -> Fix {
    Fix::Instruction { place, copy }
}

const ENTRA_DIAGNOSTICS: Fix = instruct(
    ENTRA_CENTER,
    "Microsoft Entra ID > Monitoring > Diagnostic settings > Add diagnostic setting\n\
     Logs: AuditLogs, SignInLogs, NonInteractiveUserSignInLogs, ServicePrincipalSignInLogs, \
     ManagedIdentitySignInLogs, RiskyUsers, UserRiskEvents\n\
     Destination: Send to Log Analytics workspace",
);

const POSTGRES_ENV: Fix = instruct(
    CORE_ENV,
    "FDAI_DATABASE_URL=postgresql://<user>@<host>:5432/<database>",
);

pub(super) const CAUSE_GUIDES: &[CauseGuide] = &[
    // Runtime configuration
    guide(
        "observer_disabled_by_policy",
        ("Mandatory monitoring is turned off", "필수 관제가 꺼져 있음"),
        Fix::Environment,
    ),
    guide(
        "policy_file_load_failed",
        ("The policy file could not be read", "정책 파일을 읽지 못함"),
        instruct(CORE_ENV, "FDAI_MANDATORY_POLICY_PATH=<path-to-policy.json>"),
    ),
    guide(
        "background_scheduler_disabled_by_policy",
        ("Scheduled checks are turned off", "주기 점검이 꺼져 있음"),
        Fix::Environment,
    ),
    guide(
        "collector_feed_unobserved",
        ("The first check has not finished", "첫 점검 결과가 아직 없음"),
        Fix::Scope,
    ),
    guide(
        "pg_persistence_error",
        ("Saving to PostgreSQL failed", "PostgreSQL 저장 실패"),
        instruct(
            ("Check the connection from the core-control-plane host", "core-control-plane 호스트에서 연결 확인"),
            "psql \"$FDAI_DATABASE_URL\" -c \"select 1\"",
        ),
    ),
    guide(
        "pg_persistence_not_configured",
        ("No database is configured", "데이터베이스가 설정되지 않음"),
        POSTGRES_ENV,
    ),
    // Log collection and read permissions
    guide(
        "log_observer_query_error",
        ("Log Analytics could not be queried", "Log Analytics 조회 실패"),
        Fix::Scope,
    ),
    guide(
        "activity_log_coverage_gap",
        ("Some subscriptions' Activity Log is not readable", "일부 구독의 Activity Log를 읽을 수 없음"),
        Fix::Scope,
    ),
    guide(
        "activity_log_direct_read",
        ("Activity Log is read directly from Azure", "Activity Log를 Azure에서 직접 읽는 중"),
        Fix::NothingToDo,
    ),
    guide(
        "activity_log_direct_read_scoped",
        ("Only the chosen resource groups are visible", "고른 리소스 그룹의 작업만 보임"),
        Fix::Scope,
    ),
    guide(
        "activity_log_direct_read_partial",
        ("Activity Log was read for only some subscriptions", "일부 구독만 Activity Log 조회 성공"),
        Fix::Scope,
    ),
    guide(
        "activity_log_direct_read_failed",
        ("Activity Log could not be read", "Activity Log 조회 실패"),
        Fix::Scope,
    ),
    // Entra ID records
    guide(
        "identity_records_from_graph",
        ("Entra ID records are read from Microsoft Graph", "Entra ID 기록을 Microsoft Graph에서 읽는 중"),
        Fix::NothingToDo,
    ),
    guide(
        "identity_records_without_protocol",
        ("Sign-ins are only partly visible", "로그인 기록이 일부만 보임"),
        ENTRA_DIAGNOSTICS,
    ),
    guide(
        "identity_records_not_readable",
        ("Some Entra ID records cannot be read", "일부 Entra ID 기록을 읽을 수 없음"),
        ENTRA_DIAGNOSTICS,
    ),
    guide(
        "prereq_app_rbac_and_private_kudu_boundary",
        ("App settings cannot be read", "앱 설정 읽기 권한 필요"),
        Fix::Scope,
    ),
    guide(CAUSE_NO_EVIDENCE, ("No evidence collected yet", "아직 수집된 자료가 없음"), Fix::Scope),
    guide(CAUSE_NO_COST, ("No budget alert received yet", "예산 경보를 아직 받지 못함"), Fix::AlertIntake),
    guide(
        CAUSE_ABSTAINED,
        ("Not enough data to judge yet", "판단할 자료가 아직 부족함"),
        Fix::Scope,
    ),
    // Azure alert receipt
    guide(
        "webhook_auth_not_configured",
        ("Azure alerts cannot be received", "Azure 경보를 받을 수 없음"),
        Fix::AlertIntake,
    ),
    guide(
        "webhook_entra_aad_auth_only",
        ("Azure alerts use Entra sign-in only", "Azure 경보 수신이 Entra 인증만 사용"),
        Fix::AlertIntake,
    ),
    guide(
        "alert_intake_event_hub_disconnected",
        ("The alert Event Hub is not connected", "경보용 Event Hub 연결 끊김"),
        Fix::AlertIntake,
    ),
    guide(
        "alert_intake_not_applicable_local",
        ("Azure alert intake does not apply locally", "로컬에서는 Azure 경보 수신 해당 없음"),
        Fix::AlertIntake,
    ),
    // Allowlists, baselines and thresholds
    guide("empty_approved_webjobs", ("No approved WebJobs listed", "승인된 WebJob 목록이 비어 있음"), Fix::Setup("apps")),
    guide(
        "empty_cicd_principals_allowlist",
        ("No deployment identities listed", "배포 파이프라인 ID 목록이 비어 있음"),
        Fix::Setup("work"),
    ),
    guide("empty_allowed_key_callers", ("No approved key readers listed", "키 조회 허용 목록이 비어 있음"), Fix::Setup("work")),
    guide(
        "empty_allowed_observer_principals",
        ("FDAI's own identity is not listed", "FDAI 점검용 ID가 허용 목록에 없음"),
        Fix::Setup("work"),
    ),
    guide(
        "empty_allowed_rbac_callers",
        ("No approved role administrators listed", "역할 할당 허용 목록이 비어 있음"),
        Fix::Setup("work"),
    ),
    guide(
        "empty_approved_ai_scope",
        ("No approved AI subscriptions or regions", "승인된 AI 구독·리전이 비어 있음"),
        Fix::Setup("ai"),
    ),
    guide("empty_approved_aoai_models", ("No approved AI models listed", "승인된 AI 모델 목록이 비어 있음"), Fix::Setup("ai")),
    guide(
        "empty_allowed_egress_allowlist",
        ("No approved internet destinations listed", "허용된 인터넷 목적지가 비어 있음"),
        Fix::Setup("egress"),
    ),
    guide("empty_actor_ip_baseline", ("No usual IP addresses recorded", "평소 접속 IP 기준선이 없음"), Fix::Learned),
    guide(
        "empty_kv_caller_baseline",
        ("No usual Key Vault callers recorded", "평소 Key Vault 호출자 기준선이 없음"),
        Fix::Learned,
    ),
    guide(
        "empty_aoai_caller_ip_baseline",
        ("No usual Azure OpenAI callers recorded", "평소 Azure OpenAI 호출자 기준선이 없음"),
        Fix::Learned,
    ),
    guide("empty_break_glass_accounts", ("No emergency accounts listed", "비상 계정 목록이 비어 있음"), Fix::Setup("emergency")),
    guide(
        "extended_controls_without_cicd_principals",
        ("Deployment identities are reported like anyone else", "배포 파이프라인도 일반 호출자로 탐지됨"),
        Fix::Setup("work"),
    ),
    guide(
        "data_key_lookup_without_allowed_key_callers",
        ("Every data key lookup is reported", "모든 데이터 키 조회가 탐지됨"),
        Fix::Setup("work"),
    ),
    guide(
        "empty_allowed_disk_export_callers",
        ("Every disk export is reported", "모든 디스크 반출이 탐지됨"),
        Fix::Setup("work"),
    ),
    guide(
        "empty_approved_high_cost_compute_callers",
        ("Every high-cost VM request is reported", "모든 고비용 VM 요청이 탐지됨"),
        Fix::Setup("work"),
    ),
    guide(
        "fdai_layer_rollout_shadow_mode",
        ("Controls run in observe-only mode", "관찰 전용 모드로 동작 중"),
        Fix::DefinitionList,
    ),
    // Only the environment or Azure can fix these
    guide(
        "kudu_artifact_probe_disabled_by_policy",
        ("The optional app file check is off", "앱 파일 점검(선택)이 꺼져 있음"),
        Fix::Environment,
    ),
    guide(
        "prereq_entra_p2_identity_protection",
        ("Needs a Microsoft Entra ID P2 license", "Microsoft Entra ID P2 라이선스 필요"),
        instruct(
            ("Check the license with Azure CLI", "Azure CLI로 라이선스 확인"),
            "az rest --method get --url \"https://graph.microsoft.com/v1.0/subscribedSkus\" --query \"value[?servicePlans[?servicePlanName=='AAD_PREMIUM_P2']].skuPartNumber\"",
        ),
    ),
    guide(
        "prereq_entra_tenant_diagnostic_settings",
        ("Entra logs must be exported from the tenant", "Entra 로그를 테넌트에서 내보내야 함"),
        ENTRA_DIAGNOSTICS,
    ),
    guide(
        "prereq_entra_conditional_access_mfa",
        ("MFA must be enforced in Conditional Access", "조건부 액세스에서 MFA 적용 필요"),
        instruct(
            ENTRA_CENTER,
            "Microsoft Entra ID > Protection > Conditional Access > Create new policy from templates > Require multifactor authentication for all users",
        ),
    ),
    guide(
        "prereq_dine_existing_resource_remediation",
        ("Existing resources need a one-time policy task", "기존 리소스에 정책 수정 작업 1회 필요"),
        instruct(
            (
                "Run with Azure CLI, once for each policy in the initiative",
                "이니셔티브의 정책마다 Azure CLI에서 1회 실행",
            ),
            "az policy remediation create --name <task-name> --policy-assignment <assignment-name> --definition-reference-id <policy-reference-id>",
        ),
    ),
    guide(
        "prereq_azure_monitor_log_alert_p2d_limit",
        ("Azure alerts can only look back 48 hours", "Azure 경보는 최근 48시간만 조회 가능"),
        POSTGRES_ENV,
    ),
    guide(
        "prereq_network_egress_telemetry",
        ("Network flow logs are required", "네트워크 흐름 로그 필요"),
        instruct(
            AZURE_CLI,
            "az network watcher flow-log create --location <region> --name <name> --vnet <vnet-id> --storage-account <storage-account-id> --workspace <workspace-id> --traffic-analytics true",
        ),
    ),
    guide(
        "egress_paths_unwatched",
        ("Some networks reach the internet unrecorded", "인터넷 통신이 기록되지 않는 네트워크가 있음"),
        Fix::Setup("flow"),
    ),
    guide(
        "prereq_cost_runbook_shadow_and_billing_lag",
        ("Cost containment needs a role assignment", "비용 차단 런북에 역할 할당 필요"),
        instruct(TERRAFORM, "enable_mandatory_cost_runbook_rbac = true"),
    ),
    guide(
        "prereq_activity_log_100_rule_quota",
        ("Azure allows 100 alert rules per subscription", "Azure 경보 규칙은 구독당 100개까지"),
        instruct(
            ("Count the existing rules with Azure CLI", "Azure CLI로 기존 규칙 수 확인"),
            "az monitor activity-log alert list --subscription <subscription-id> --query \"length(@)\"",
        ),
    ),
    guide(
        "prereq_defender_cost_opt_in_plans",
        ("Defender plans are off (paid)", "Defender 플랜이 꺼져 있음(유료)"),
        instruct(
            TERRAFORM,
            "enable_mandatory_defender_baseline = true\nenable_defender_appservices_plan   = true\nenable_defender_ai_plan            = true\nenable_defender_alert_export       = true",
        ),
    ),
];

/// Entra tables are exported for the whole tenant, with one diagnostic setting.
const ENTRA_TABLES: [&str; 6] = [
    "auditlogs",
    "signinlogs",
    "aadnoninteractiveusersigninlogs",
    "aadserviceprincipalsigninlogs",
    "aadmanagedidentitysigninlogs",
    "aaduserriskevents",
];

/// The table entry for a code; `None` only for codes this Console version does not know.
pub(super) fn cause_guide(code: &str) -> Option<CauseGuide> {
    if let Some(table) = code.strip_prefix(TELEMETRY_SILENCE_PREFIX) {
        let fix = if ENTRA_TABLES.contains(&table) {
            Fix::Setup("entra")
        } else if table == "azureactivity" {
            Fix::Setup("activity")
        } else if ["appservice", "azurediagnostics", "azkv"].iter().any(|kind| table.starts_with(kind)) {
            Fix::Setup("resources")
        } else {
            Fix::Scope
        };
        return Some(guide(
            TELEMETRY_SILENCE_PREFIX,
            (
                "No logs arrived in the last 24 hours",
                "최근 24시간 동안 로그가 없음",
            ),
            fix,
        ));
    }
    CAUSE_GUIDES.iter().find(|g| g.code == code).copied()
}

fn text(advisory: &Value, key: &str) -> String {
    advisory
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn link(href: String, en: &str, ko: &str) -> Value {
    json!({ "kind": "link", "href": href, "label_en": en, "label_ko": ko })
}

/// `{title_en, title_ko, fix}` for one advisory.
pub(super) fn describe(code: &str, advisory: &Value) -> Value {
    let Some(g) = cause_guide(code) else {
        // Safe default: the engine's own instruction, copyable, never a link that goes nowhere.
        return json!({
            "title_en": code,
            "title_ko": code,
            "fix": {
                "kind": "instruction",
                "label_en": "Follow this instruction",
                "label_ko": "다음 안내에 따라 조치",
                "copy_en": text(advisory, "remediation_en"),
                "copy_ko": text(advisory, "remediation_ko"),
            }
        });
    };
    let fix = match g.fix {
        Fix::Scope => link(
            SCOPE_HREF.to_string(),
            "Open monitoring scope settings",
            "관제 범위 설정 열기",
        ),
        Fix::AlertIntake => link(
            ALERT_INTAKE_HREF.to_string(),
            "Open Azure alert intake",
            "Azure 경보 수신 설정 열기",
        ),
        Fix::Setup(id) => link(setup_href(id), "Open this setting", "설정 열기"),
        Fix::Environment => link(
            ENVIRONMENT_HREF.to_string(),
            "Open the environment settings",
            "환경 설정 열기",
        ),
        Fix::Learned => json!({
            "kind": "none",
            "label_en": "Learned from the records by itself",
            "label_ko": "기록이 쌓이면 저절로 익힘",
        }),
        Fix::DefinitionList => link(
            DEFINITIONS_HREF.to_string(),
            "Open the rule definitions",
            "규칙 정의 목록 열기",
        ),
        Fix::Instruction { place, copy } => json!({
            "kind": "instruction",
            "label_en": place.0,
            "label_ko": place.1,
            "href": if place == ENTRA_CENTER { ENTRA_CENTER_HREF } else { "" },
            "copy_en": copy,
            "copy_ko": copy,
        }),
        Fix::NothingToDo => json!({
            "kind": "none",
            "label_en": "No action needed",
            "label_ko": "조치 필요 없음",
        }),
    };
    let (mut title_en, mut title_ko) = (g.title.0.to_string(), g.title.1.to_string());
    if code.starts_with(TELEMETRY_SILENCE_PREFIX) {
        let table = text(advisory, "policy_key");
        if !table.is_empty() {
            title_en = format!("{title_en}: {table}");
            title_ko = format!("{title_ko}: {table}");
        }
    }
    let setup = if let Fix::Setup(id) = g.fix { id } else { "" };
    json!({ "title_en": title_en, "title_ko": title_ko, "fix": fix, "setup": setup })
}

fn setup_href(id: &str) -> String {
    format!("/governance/rules?tab=watch&item=setup:{id}")
}
