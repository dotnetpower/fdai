// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Policy-Dependent Operational Readiness & Non-Operating Visibility Engine.
//!
//! Guarantees that no mandatory security control ever silently reports false-green
//! (`Compliant`) when disabled by policy, missing allowlists/baselines, warming up, experiencing
//! 24-hour telemetry silence, or blocked by external Azure tenant/license/RBAC/network policies.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::activity_log_coverage::{
    ActivityLogCoverageReport, ActivityLogCoverageState, ACTIVITY_LOG_COVERAGE_AFFECTED_CONTROLS,
    ACTIVITY_LOG_COVERAGE_GAP_ADVISORY, AZURE_ACTIVITY_DEPENDENT_CONTROLS,
    TELEMETRY_COVERAGE_CATEGORY,
};
use super::network_egress::{egress_path_advisory, EgressPath, UnreadLog};
use super::identity_sources::{identity_source_advisories, IdentitySourceStatus};
use super::readiness_intake::{
    activity_log_direct_advisory, alert_intake_advisory, extended_policy_advisories,
};
pub use super::readiness_intake::{
    ActivityLogDirectReadStatus, AlertIntakeMode, AlertIntakeStatus,
};
use super::{
    mandatory_control_ids, mandatory_control_tier, MandatoryControlTier, MandatoryEvaluationStatus,
    MandatoryMonitoringPolicy, MandatoryMonitoringReport, MandatoryRolloutMode,
    TelemetryTableHealth, MANDATORY_CONTROL_COUNT, MANDATORY_CORE_CONTROL_IDS,
    MANDATORY_EXTENDED_CONTROL_IDS,
};

/// Explicit operational state for each mandatory control (never false-green).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlOperationalState {
    Active,
    ActiveWithCaveats,
    WarmingUp,
    NeedsPolicyConfiguration,
    DegradedTelemetrySilence,
    DisabledByPolicy,
    Unobserved,
}

/// Severity of a policy or environment readiness advisory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadinessAdvisorySeverity {
    Blocker,
    Warning,
    Info,
}

/// Bilingual advisory explaining WHY one or more controls may not operate under current policy/env.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyReadinessAdvisory {
    pub code: String,
    pub severity: ReadinessAdvisorySeverity,
    /// `"runtime_policy" | "allowlist_config" | "baseline_warmup" | "telemetry_silence" | "external_azure_prerequisite" | "opt_in_feature" | "durability_security" | "rollout_shadow" | "telemetry_coverage" | "telemetry_source" | "alert_intake" | "allowlist_optional"`
    pub category: String,
    pub policy_key: String,
    pub auto_detectable: bool,
    pub affected_controls: Vec<String>,
    pub summary_en: String,
    pub summary_ko: String,
    pub remediation_en: String,
    pub remediation_ko: String,
}

/// Per-control operational readiness entry returned to operators and Console UI.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlReadinessEntry {
    pub control_id: String,
    #[serde(default)]
    pub tier: MandatoryControlTier,
    pub operational_state: ControlOperationalState,
    pub evaluation_status: MandatoryEvaluationStatus,
    /// Abstained because no record could be read at all, so nothing is watched.
    #[serde(default)]
    pub nothing_read: bool,
    pub advisory_codes: Vec<String>,
    pub external_prerequisites_en: Vec<String>,
    pub external_prerequisites_ko: Vec<String>,
}

/// Runtime context supplied by `core-control-plane` (or offline Console catalog fallback).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MandatoryMonitoringRuntimeContext {
    pub observer_enabled: bool,
    pub scheduler_enabled: bool,
    pub pg_persistence_configured: bool,
    pub pg_persistence_error: Option<String>,
    pub policy_source: String,
    pub policy_load_error: Option<String>,
    pub webhook_auth_configured: bool,
    pub webhook_entra_auth_available: bool,
    pub live_observer_connected: bool,
    /// The service started a moment ago and has not finished every check once.
    pub first_check_running: bool,
    pub log_observer_error: Option<String>,
    pub observed_tables: Vec<TelemetryTableHealth>,
    pub last_report: Option<MandatoryMonitoringReport>,
    /// Latest per-subscription Activity Log workspace coverage (multi-workspace read-in-place).
    pub activity_log_coverage: Option<ActivityLogCoverageReport>,
    /// Direct ARM Activity Log read result of the latest cycle (`None` when not attempted).
    pub activity_log_direct: Option<ActivityLogDirectReadStatus>,
    /// Where the Entra records of the latest cycle came from.
    pub identity_sources: IdentitySourceStatus,
    /// Every way from a network to the internet, and whether its traffic is recorded.
    pub egress_paths: Vec<EgressPath>,
    pub egress_unread_logs: Vec<UnreadLog>,
    /// How Azure Monitor alerts reach FDAI, separate from polling.
    pub alert_intake: AlertIntakeStatus,
}

/// Complete operational readiness report surfaced via `/readiness` and Console API.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MandatoryMonitoringReadinessReport {
    pub schema_version: String,
    pub overall_status: String,
    pub false_healthy_blocked: bool,
    pub execution_authority: bool,
    pub live_observer_connected: bool,
    /// While this is `true`, an unobserved control is still being checked. It is not a failed one.
    #[serde(default)]
    pub first_check_running: bool,
    pub total_controls_registered: usize,
    #[serde(default)]
    pub core_controls_registered: usize,
    #[serde(default)]
    pub extended_controls_registered: usize,
    pub active_count: usize,
    pub active_with_caveats_count: usize,
    pub warming_up_count: usize,
    pub needs_configuration_count: usize,
    pub degraded_silence_count: usize,
    pub disabled_by_policy_count: usize,
    pub unobserved_count: usize,
    pub blocker_count: usize,
    pub warning_count: usize,
    #[serde(default)]
    pub egress_paths: Vec<EgressPath>,
    pub egress_unread_logs: Vec<UnreadLog>,
    pub advisories: Vec<PolicyReadinessAdvisory>,
    pub controls: Vec<ControlReadinessEntry>,
}

pub(super) fn s(val: &str) -> String {
    val.to_string()
}

pub(super) fn vec_s(items: &[&str]) -> Vec<String> {
    items.iter().map(|i| (*i).to_string()).collect()
}

/// Computes policy-level advisories directly from `MandatoryMonitoringPolicy` (zero runtime I/O).
#[must_use]
pub fn collect_policy_advisories(policy: &MandatoryMonitoringPolicy) -> Vec<PolicyReadinessAdvisory> {
    let mut advisories = Vec::new();
    let reviewed = |group: &str| policy.reviewed_groups.contains(group);

    if !policy.enable_kudu_artifact_probe {
        advisories.push(PolicyReadinessAdvisory {
            code: s("kudu_artifact_probe_disabled_by_policy"),
            severity: ReadinessAdvisorySeverity::Warning,
            category: s("opt_in_feature"),
            policy_key: s("enable_kudu_artifact_probe"),
            auto_detectable: true,
            affected_controls: vec_s(&["fdai.mon.pq-03"]),
            summary_en: s("PQ-03 sub-check (3) Kudu artifact/WebJobs/process/stopped-trace probe is disabled by policy (Opt-in default = false)."),
            summary_ko: s("PQ-03 (3) 선택 항목(신규 .py/.ps1/.sh, i<5자리>, 비인가 WebJobs, 실행 중 프로세스, Stopped trace)은 정책상 기본 비활성화(Opt-in) 상태입니다."),
            remediation_en: s("Set FDAI_MANDATORY_KUDU_PROBE_ENABLED=true (or enable_kudu_artifact_probe=true) and ensure Entra Bearer SCM access without Private Endpoint blockage."),
            remediation_ko: s("필요 시 FDAI_MANDATORY_KUDU_PROBE_ENABLED=true로 활성화하고, SCM Entra Bearer 권한 및 Private Endpoint 접근 경로를 확인하세요."),
        });
    } else if policy.approved_webjobs.is_empty() && !reviewed("apps") {
        advisories.push(PolicyReadinessAdvisory {
            code: s("empty_approved_webjobs"),
            severity: ReadinessAdvisorySeverity::Info,
            category: s("allowlist_config"),
            policy_key: s("approved_webjobs"),
            auto_detectable: true,
            affected_controls: vec_s(&["fdai.mon.pq-03"]),
            summary_en: s("No WebJob is approved yet, so every WebJob is reported."),
            summary_ko: s("승인된 WebJob이 하나도 등록되지 않아 모든 WebJob을 알립니다."),
            remediation_en: s("Pick the approved WebJobs in the Console: Operating rules, Mandatory monitoring, Settings that monitoring needs."),
            remediation_ko: s("콘솔의 운영 규칙, 필수 관제, 감시에 필요한 설정에서 승인된 WebJob을 고르세요."),
        });
    }

    if policy.cicd_principals.is_empty() && !policy.normal_work_reviewed {
        advisories.push(PolicyReadinessAdvisory {
            code: s("empty_cicd_principals_allowlist"),
            severity: ReadinessAdvisorySeverity::Warning,
            category: s("allowlist_config"),
            policy_key: s("cicd_principals"),
            auto_detectable: true,
            affected_controls: vec_s(&[
                "fdai.mon.al-01",
                "fdai.mon.al-08",
                "fdai.mon.al-09",
                "fdai.mon.al-10",
                "fdai.mon.al-14",
                "fdai.mon.pq-02",
                "fdai.mon.pq-03",
            ]),
            summary_en: s("No deployment identity is listed, so normal deployments and Terraform runs are reported too."),
            summary_ko: s("배포용 ID가 등록되지 않아 정상 배포와 Terraform 적용도 알립니다."),
            remediation_en: s("List your deployment service principals in the policy JSON (cicd_principals) and in Terraform (mandatory_cicd_caller_allowlist)."),
            remediation_ko: s("배포에 쓰는 서비스 주체를 정책 JSON (cicd_principals)과 Terraform (mandatory_cicd_caller_allowlist)에 등록하세요."),
        });
    }

    if policy.allowed_key_callers.is_empty() && !policy.normal_work_reviewed {
        advisories.push(PolicyReadinessAdvisory {
            code: s("empty_allowed_key_callers"),
            severity: ReadinessAdvisorySeverity::Warning,
            category: s("allowlist_config"),
            policy_key: s("allowed_key_callers"),
            auto_detectable: true,
            affected_controls: vec_s(&[
                "fdai.mon.al-02",
                "fdai.mon.al-03",
                "fdai.mon.al-04",
                "fdai.mon.al-19",
                "fdai.mon.al-21",
                "fdai.mon.ex-03",
            ]),
            summary_en: s("Nobody is approved to read keys, so normal key reads by operators and automation are reported too."),
            summary_ko: s("키를 조회해도 되는 ID가 등록되지 않아 운영자와 자동화의 정상 조회도 알립니다."),
            remediation_en: s("List the identities that may read keys in the policy JSON (allowed_key_callers), and FDAI's own identity (allowed_observer_principals)."),
            remediation_ko: s("키를 조회해도 되는 ID (allowed_key_callers)와 FDAI 점검용 ID (allowed_observer_principals)를 정책 JSON에 등록하세요."),
        });
    }

    if policy.allowed_observer_principals.is_empty() && !policy.normal_work_reviewed {
        advisories.push(PolicyReadinessAdvisory {
            code: s("empty_allowed_observer_principals"),
            severity: ReadinessAdvisorySeverity::Info,
            category: s("allowlist_config"),
            policy_key: s("allowed_observer_principals"),
            auto_detectable: true,
            affected_controls: vec_s(&["fdai.mon.al-03", "fdai.mon.pq-03"]),
            summary_en: s("FDAI's own identity is not listed, so its weekly check of app settings can be reported as a suspicious read."),
            summary_ko: s("FDAI 점검용 ID가 등록되지 않아 FDAI가 매주 하는 앱 설정 점검도 의심스러운 조회로 알릴 수 있습니다."),
            remediation_en: s("List the managed identity of FDAI in the policy JSON (allowed_observer_principals) together with its fixed IP address (known_ips_by_actor)."),
            remediation_ko: s("FDAI의 관리 ID (allowed_observer_principals)와 고정 IP 주소 (known_ips_by_actor)를 정책 JSON에 등록하세요."),
        });
    }

    if policy.allowed_rbac_callers.is_empty() && !policy.normal_work_reviewed {
        advisories.push(PolicyReadinessAdvisory {
            code: s("empty_allowed_rbac_callers"),
            severity: ReadinessAdvisorySeverity::Warning,
            category: s("allowlist_config"),
            policy_key: s("allowed_rbac_callers"),
            auto_detectable: true,
            affected_controls: vec_s(&["fdai.mon.al-06"]),
            summary_en: s("Nobody is approved to assign roles, so every role assignment is reported, even a normal one in working hours."),
            summary_ko: s("역할을 부여해도 되는 ID가 등록되지 않아 업무 시간의 일반 역할 할당까지 모두 알립니다."),
            remediation_en: s("List the identities that may assign roles in working hours in the policy JSON (allowed_rbac_callers). Privileged roles such as Owner and Contributor are always reported."),
            remediation_ko: s("업무 시간에 역할을 부여해도 되는 ID를 정책 JSON에 등록하세요 (allowed_rbac_callers). 소유자, 기여자 같은 특권 역할은 항상 알립니다."),
        });
    }

    if (policy.approved_ai_subscriptions.is_empty() || policy.approved_ai_regions.is_empty()) && !reviewed("ai") {
        advisories.push(PolicyReadinessAdvisory {
            code: s("empty_approved_ai_scope"),
            severity: ReadinessAdvisorySeverity::Warning,
            category: s("allowlist_config"),
            policy_key: s("approved_ai_subscriptions,approved_ai_regions"),
            auto_detectable: true,
            affected_controls: vec_s(&["fdai.mon.al-08"]),
            summary_en: s("The approved subscriptions or regions for AI are not listed, so every new or changed AI service is reported as unapproved."),
            summary_ko: s("AI를 써도 되는 구독이나 리전이 등록되지 않아 AI 서비스를 만들거나 바꾸면 모두 미승인으로 알립니다."),
            remediation_en: s("Pick the approved subscriptions and regions in the Console: Operating rules, Mandatory monitoring, Settings that monitoring needs."),
            remediation_ko: s("콘솔의 운영 규칙, 필수 관제, 감시에 필요한 설정에서 승인된 구독과 리전을 고르세요."),
        });
    }

    if policy.approved_aoai_model_max_capacity.is_empty() && !reviewed("ai") {
        advisories.push(PolicyReadinessAdvisory {
            code: s("empty_approved_aoai_models"),
            severity: ReadinessAdvisorySeverity::Warning,
            category: s("allowlist_config"),
            policy_key: s("approved_aoai_model_max_capacity"),
            auto_detectable: true,
            affected_controls: vec_s(&["fdai.mon.al-20"]),
            summary_en: s("No approved AI model is listed, so every model deployment is reported as unapproved."),
            summary_ko: s("승인된 AI 모델이 등록되지 않아 모든 모델 배포를 미승인으로 알립니다."),
            remediation_en: s("Pick the approved models and their largest capacity in the Console: Operating rules, Mandatory monitoring, Settings that monitoring needs."),
            remediation_ko: s("콘솔의 운영 규칙, 필수 관제, 감시에 필요한 설정에서 승인된 모델과 최대 용량을 고르세요."),
        });
    }

    if policy.allowed_egress_destinations.is_empty() && policy.allowed_egress_cidrs.is_empty() && !reviewed("egress") {
        advisories.push(PolicyReadinessAdvisory {
            code: s("empty_allowed_egress_allowlist"),
            severity: ReadinessAdvisorySeverity::Warning,
            category: s("allowlist_config"),
            policy_key: s("allowed_egress_destinations,allowed_egress_cidrs"),
            auto_detectable: true,
            affected_controls: vec_s(&["fdai.mon.ex-04"]),
            summary_en: s("No allowed internet destination is listed, so all outbound traffic is reported, except normal calls to basic Microsoft services such as sign-in and Azure management."),
            summary_ko: s("허용된 인터넷 주소가 등록되지 않아, 로그인과 Azure 관리 같은 Microsoft 기본 서비스를 쓰는 평소 통신을 뺀 나머지 외부 통신을 모두 알립니다."),
            remediation_en: s("Pick the allowed addresses from the observed ones in the Console: Operating rules, Mandatory monitoring, Settings that monitoring needs."),
            remediation_ko: s("콘솔의 운영 규칙, 필수 관제, 감시에 필요한 설정에서 관찰된 주소 중 허용할 것을 고르세요."),
        });
    }

    if policy.known_ips_by_actor.is_empty() {
        advisories.push(PolicyReadinessAdvisory {
            code: s("empty_actor_ip_baseline"),
            severity: ReadinessAdvisorySeverity::Warning,
            category: s("baseline_warmup"),
            policy_key: s("known_ips_by_actor"),
            auto_detectable: true,
            affected_controls: vec_s(&[
                "fdai.mon.al-04",
                "fdai.mon.al-19",
                "fdai.mon.ex-03",
                "fdai.mon.ex-08",
            ]),
            summary_en: s("The usual IP addresses of each account are not known yet, so FDAI itself cannot find access from a new IP. The Log Analytics rules find it once they have 14 days of logs."),
            summary_ko: s("계정별로 평소 쓰는 IP 기록이 없어 FDAI가 새 IP의 접근을 직접 찾지 못합니다. Log Analytics 규칙은 로그가 14일 쌓이면 찾습니다."),
            remediation_en: s("Nothing has to be done. FDAI learns the usual addresses by itself and uses them after 14 days of records."),
            remediation_ko: s("따로 할 일은 없습니다. 기록이 14일 쌓이면 FDAI가 평소 쓰는 IP를 스스로 익혀 사용합니다."),
        });
    }

    if policy.known_kv_callers.is_empty() {
        advisories.push(PolicyReadinessAdvisory {
            code: s("empty_kv_caller_baseline"),
            severity: ReadinessAdvisorySeverity::Warning,
            category: s("baseline_warmup"),
            policy_key: s("known_kv_callers"),
            auto_detectable: true,
            affected_controls: vec_s(&["fdai.mon.ex-09"]),
            summary_en: s("The usual callers of each Key Vault are not known yet, so a new caller is not found. Reading many secrets at once is still found."),
            summary_ko: s("Key Vault를 평소 쓰는 ID 기록이 없어 새로 접근한 ID를 찾지 못합니다. 한꺼번에 많이 조회하는 경우는 찾습니다."),
            remediation_en: s("FDAI learns the callers from the Key Vault logs by itself. Turn on the logs of the Key Vaults if they are off."),
            remediation_ko: s("Key Vault 로그가 들어오면 FDAI가 평소 쓰는 ID를 스스로 익힙니다. 로그가 꺼져 있으면 켜세요."),
        });
    }

    if policy.known_aoai_ips.is_empty() && policy.known_aoai_callers.is_empty() {
        advisories.push(PolicyReadinessAdvisory {
            code: s("empty_aoai_caller_ip_baseline"),
            severity: ReadinessAdvisorySeverity::Warning,
            category: s("baseline_warmup"),
            policy_key: s("known_aoai_ips,known_aoai_callers"),
            auto_detectable: true,
            affected_controls: vec_s(&["fdai.mon.ex-10"]),
            summary_en: s("The usual callers of Azure OpenAI are not known yet, so a new IP address or caller is not found. A jump in tokens or errors is still found."),
            summary_ko: s("Azure OpenAI를 평소 쓰는 IP와 ID 기록이 없어 새 IP나 새 호출자를 찾지 못합니다. 토큰이나 오류가 갑자기 늘어나는 경우는 찾습니다."),
            remediation_en: s("FDAI learns the usual addresses and callers from the Azure OpenAI logs by itself. Turn on the logs if they are off."),
            remediation_ko: s("Azure OpenAI 로그가 들어오면 FDAI가 평소 쓰는 IP와 ID를 스스로 익힙니다. 로그가 꺼져 있으면 켜세요."),
        });
    }

    let shadow_controls: Vec<String> = mandatory_control_ids()
        .into_iter()
        .filter(|cid| policy.rollout_mode_for(cid) == MandatoryRolloutMode::Shadow)
        .map(String::from)
        .collect();
    if !shadow_controls.is_empty() {
        // Informational only: shadow mode is the constitution-mandated starting state, not an
        // unhealthy configuration, so it never downgrades operational state or overall status.
        advisories.push(PolicyReadinessAdvisory {
            code: s("fdai_layer_rollout_shadow_mode"),
            severity: ReadinessAdvisorySeverity::Info,
            category: s("rollout_shadow"),
            policy_key: s("default_rollout_mode,control_rollout_modes"),
            auto_detectable: true,
            affected_controls: shadow_controls,
            summary_en: s("FDAI-layer controls in shadow mode: findings are evaluated, recorded, and still paged at full priority with a `[shadow]` title tag; promote to active once the false-positive review is done (the Azure-native Activity Log alert path stays independent)."),
            summary_ko: s("FDAI 계층 통제가 섀도 모드입니다: 탐지 결과는 평가·기록되고 원래 우선순위로 `[shadow]` 제목 표시와 함께 계속 발송됩니다. 오탐 검토 후 active로 전환하세요(Azure 네이티브 Activity Log 알람 경로는 독립적으로 유지됩니다)."),
            remediation_en: s("Promote individual controls to `active` via control_rollout_modes (or default_rollout_mode) after shadow-period false-positive review."),
            remediation_ko: s("섀도 기간 오탐 검토 후 control_rollout_modes(또는 default_rollout_mode)로 개별 항목을 active로 전환하세요."),
        });
    }

    if policy.break_glass_accounts.is_empty() && !reviewed("emergency") {
        advisories.push(PolicyReadinessAdvisory {
            code: s("empty_break_glass_accounts"),
            severity: ReadinessAdvisorySeverity::Info,
            category: s("allowlist_config"),
            policy_key: s("break_glass_accounts"),
            auto_detectable: true,
            affected_controls: vec_s(&["fdai.mon.ex-02"]),
            summary_en: s("No emergency account is listed, so a sign-in with one does not send its own immediate SMS."),
            summary_ko: s("비상 계정이 등록되지 않아 비상 계정으로 로그인해도 전용 문자 알림을 바로 보내지 않습니다."),
            remediation_en: s("Register the emergency accounts in the Console: Operating rules, Mandatory monitoring, Settings that monitoring needs."),
            remediation_ko: s("콘솔의 운영 규칙, 필수 관제, 감시에 필요한 설정에서 비상 계정을 등록하세요."),
        });
    }

    advisories.extend(extended_policy_advisories(policy));
    advisories
}

/// Static catalog of external Azure tenant, license, RBAC, and network policies that can prevent
/// controls from firing even when FDAI code and subscription IaC are deployed.
#[must_use]
pub fn external_azure_policy_advisories() -> Vec<PolicyReadinessAdvisory> {
    vec![
        PolicyReadinessAdvisory {
            code: s("prereq_entra_p2_identity_protection"),
            severity: ReadinessAdvisorySeverity::Info,
            category: s("external_azure_prerequisite"),
            policy_key: s("entra_id_p2_license"),
            auto_detectable: false,
            affected_controls: vec_s(&["fdai.mon.ex-01"]),
            summary_en: s("EX-01 Identity Protection (AADUserRiskEvents / impossible travel) requires Microsoft Entra ID P2 licensing and Tenant Diagnostic Settings export."),
            summary_ko: s("EX-01 Identity Protection(AADUserRiskEvents·불가능한 이동)은 Entra ID P2 라이선스와 테넌트 진단 설정 연동이 없으면 동작하지 않습니다."),
            remediation_en: s("Verify Entra ID P2 license and export RiskyUsers + UserRiskEvents from Entra ID Diagnostic Settings to the central Log Analytics workspace."),
            remediation_ko: s("Entra ID P2 라이선스 보유 여부와 Entra ID 진단 설정(RiskyUsers, UserRiskEvents -> Log Analytics)을 확인하세요."),
        },
        PolicyReadinessAdvisory {
            code: s("prereq_entra_tenant_diagnostic_settings"),
            severity: ReadinessAdvisorySeverity::Info,
            category: s("external_azure_prerequisite"),
            policy_key: s("entra_tenant_diagnostics"),
            auto_detectable: false,
            affected_controls: vec_s(&[
                "fdai.mon.al-12",
                "fdai.mon.ex-01",
                "fdai.mon.ex-02",
                "fdai.mon.ex-07",
                "fdai.mon.ex-08",
                "fdai.mon.ex-13",
                "fdai.mon.ex-14",
                "fdai.mon.ex-15",
            ]),
            summary_en: s("Entra ID logs (SigninLogs, AuditLogs including tenant-root elevateAccess, AADNonInteractiveUserSignInLogs, AADServicePrincipalSignInLogs, AADManagedIdentitySignInLogs) are tenant-scoped and cannot be enabled via subscription Azure Policy. Without them EX-01/02/07/08/13/14/15 are read directly from Microsoft Graph (needs AuditLog.Read.All and Entra ID P1), or not detected if that is not possible either."),
            summary_ko: s("Entra ID 로그(SigninLogs, 테넌트 루트 elevateAccess가 기록되는 AuditLogs, SP/MI 로그인 로그)는 테넌트 수준 설정이므로 구독 Azure Policy로 자동 배포되지 않습니다. 연동하지 않으면 EX-01/02/07/08/13/14/15는 Microsoft Graph(AuditLog.Read.All 권한과 Entra ID P1 필요)에서 직접 읽고, 그것도 안 되면 탐지되지 않습니다."),
            remediation_en: s("Configure Entra ID -> Monitoring -> Diagnostic settings at the Tenant level to stream all Sign-In and Audit log categories to Log Analytics."),
            remediation_ko: s("Entra ID 테넌트 진단 설정에서 SigninLogs, NonInteractive, ServicePrincipal, ManagedIdentity, AuditLogs를 중앙 Log Analytics로 전송하도록 구성하세요."),
        },
        PolicyReadinessAdvisory {
            code: s("prereq_entra_conditional_access_mfa"),
            severity: ReadinessAdvisorySeverity::Info,
            category: s("external_azure_prerequisite"),
            policy_key: s("entra_conditional_access_mfa"),
            auto_detectable: false,
            affected_controls: vec_s(&["fdai.mon.ex-02"]),
            summary_en: s("EX-02 alerts on single-factor sign-in exceptions and CA tampering, but preventive MFA enforcement requires an enabled Entra Conditional Access policy."),
            summary_ko: s("EX-02는 MFA 없는 예외 로그인·CA 변조를 탐지하지만, 실제 MFA 강제 차단은 테넌트 Entra 조건부 액세스(CA) 정책 활성화가 필요합니다."),
            remediation_en: s("Enable an Entra Conditional Access policy requiring MFA for all admin and user sign-ins (excluding Break-Glass accounts with separate monitoring)."),
            remediation_ko: s("Entra 조건부 액세스에서 전체 사용자·관리자 MFA 필수 정책을 적용하고 Break-Glass 계정만 별도 예외·즉시 경보로 관리하세요."),
        },
        PolicyReadinessAdvisory {
            code: s("prereq_dine_existing_resource_remediation"),
            severity: ReadinessAdvisorySeverity::Info,
            category: s("external_azure_prerequisite"),
            policy_key: s("azure_policy_dine_remediation"),
            auto_detectable: false,
            affected_controls: vec_s(&[
                "fdai.mon.pq-01",
                "fdai.mon.pq-03",
                "fdai.mon.ex-09",
                "fdai.mon.ex-10",
            ]),
            summary_en: s("Azure Policy DeployIfNotExists (DINE) only auto-configures diagnostic settings on newly created resources; pre-existing App Services, Deployment Slots, Function Apps, Key Vaults, and AOAI accounts require a one-time Policy Remediation Task."),
            summary_ko: s("Azure Policy DINE 정책은 신규 리소스에만 자동 적용되며, 기존 App Service·배포 슬롯·Function App·Key Vault·AOAI 리소스는 정책 Remediation Task를 1회 실행해야 진단 로그가 수집됩니다."),
            remediation_en: s("Run Azure Policy Remediation Tasks for all 6 fdai-mon-baseline DINE policies (DineActivityLogExport, DineAppServiceDiagnostics, DineAppServiceSlotDiagnostics, DineFunctionAppDiagnostics, DineKeyVaultDiagnostics, DineAoaiDiagnostics) after terraform apply."),
            remediation_ko: s("terraform apply 후 fdai-mon-baseline 이니셔티브의 6개 DINE 정책(Activity Log, App Service, App Service Slot, Function App, Key Vault, AOAI)에 대해 기존 리소스 Remediation Task를 실행하세요."),
        },
        PolicyReadinessAdvisory {
            code: s("prereq_azure_monitor_log_alert_p2d_limit"),
            severity: ReadinessAdvisorySeverity::Info,
            category: s("external_azure_prerequisite"),
            policy_key: s("azure_monitor_query_time_range_p2d"),
            auto_detectable: false,
            affected_controls: vec_s(&[
                "fdai.mon.pq-01",
                "fdai.mon.ex-03",
                "fdai.mon.ex-08",
                "fdai.mon.ex-09",
                "fdai.mon.ex-10",
            ]),
            summary_en: s("Azure Monitor Scheduled Query Rules v2 enforce a hard P2D (48h) query_time_range_override limit; native Azure Monitor KQL alerts run on a 48h baseline, while full 14-day baselines and >48h stopped-app state require FDAI PostgreSQL observer (/evaluate) or Microsoft Sentinel (P14D)."),
            summary_ko: s("Azure Monitor Scheduled Query Rules v2는 플랫폼 상한이 P2D(48시간)이므로 네이티브 KQL 알람은 48시간 기준선으로 동작하며, 완전한 14일 기준선 및 48시간 초과 정지 앱 추적은 FDAI PostgreSQL 옵저버(/evaluate) 또는 Microsoft Sentinel(P14D) 연동이 필요합니다."),
            remediation_en: s("Wire mandatory_monitoring_core_service_config into infra/services/core-control-plane with PostgreSQL persistence and feed ARG/metric baselines, or mirror 14d rules in Microsoft Sentinel."),
            remediation_ko: s("infra/services/core-control-plane에 mandatory_monitoring_core_service_config와 PostgreSQL을 연결해 14일 기준선·ARG 스냅샷을 유지하거나 Microsoft Sentinel(P14D)을 병행하세요."),
        },
        PolicyReadinessAdvisory {
            code: s("prereq_network_egress_telemetry"),
            severity: ReadinessAdvisorySeverity::Info,
            category: s("external_azure_prerequisite"),
            policy_key: s("azure_firewall_or_vnet_flow_logs"),
            auto_detectable: false,
            affected_controls: vec_s(&["fdai.mon.ex-04"]),
            summary_en: s("EX-04 outbound internet detection requires Azure Firewall logs (AZFWApplicationRule/AZFWDnsQuery or AzureDiagnostics) and/or VNet Flow Logs with Traffic Analytics (NTANetAnalytics)."),
            summary_ko: s("EX-04 인터넷 방향 통신 탐지는 Azure Firewall 진단 로그 또는 VNet Flow Logs(Traffic Analytics / NTANetAnalytics)가 활성화되어 있지 않으면 동작하지 않습니다."),
            remediation_en: s("Enable VNet Flow Logs, or send the allowed internet traffic of Azure Firewall or another vendor's firewall (CEF, CommonSecurityLog) to Log Analytics, and verify App Service vnetRouteAllEnabled=true."),
            remediation_ko: s("VNet Flow Logs를 켜거나, Azure Firewall 또는 다른 회사 방화벽이 허용한 인터넷 통신 로그(CEF, CommonSecurityLog)를 Log Analytics로 보내고 App Service vnetRouteAllEnabled=true를 적용하세요."),
        },
        PolicyReadinessAdvisory {
            code: s("prereq_app_rbac_and_private_kudu_boundary"),
            severity: ReadinessAdvisorySeverity::Info,
            category: s("external_azure_prerequisite"),
            policy_key: s("app_appsettings_rbac_and_scm_network"),
            auto_detectable: false,
            affected_controls: vec_s(&["fdai.mon.pq-03"]),
            summary_en: s("PQ-03 (2) WEBSITE_RUN_FROM_PACKAGE inspection requires Read-Only ARM Microsoft.Web/sites/config/list/action RBAC; PQ-03 (3) Kudu probing fails if SCM publicNetworkAccess is Disabled without VNet-integrated observer routing."),
            summary_ko: s("PQ-03 (2) WEBSITE_RUN_FROM_PACKAGE 점검은 ARM Microsoft.Web/sites/config/list/action RBAC 권한이 필요하며, PQ-03 (3) Kudu 프로브는 SCM 퍼블릭 차단(Private Endpoint) 시 VNet 내부 경로 없이는 동작하지 않습니다."),
            remediation_en: s("Grant a custom read-only appsettings/list role to FDAI Observer MI and deploy the observer inside the VNet if opt-in Kudu probing is required."),
            remediation_ko: s("FDAI Observer MI에 appsettings/list 전용 최소 권한을 부여하고, Opt-in Kudu 프로브 사용 시 VNet 통합 경로를 확보하세요."),
        },
        PolicyReadinessAdvisory {
            code: s("prereq_cost_runbook_shadow_and_billing_lag"),
            severity: ReadinessAdvisorySeverity::Info,
            category: s("external_azure_prerequisite"),
            policy_key: s("ex06_riskgate_and_runbook_rbac"),
            auto_detectable: false,
            affected_controls: vec_s(&["fdai.mon.ex-06"]),
            summary_en: s("EX-06 containment runbook defaults to Shadow/DryRun and requires RiskGate Human or Standing A3-E approval plus opt-in least-privilege Custom RBAC (enable_mandatory_cost_runbook_rbac=true). Automation Account disables public network access, so live invocation requires Private Endpoints (Webhook + DSCAndHybridWorker) or a Hybrid Worker. Billing budget alerts lag hours behind usage metrics."),
            summary_ko: s("EX-06 고비용 차단 런북은 기본 Shadow/DryRun 모드이며 실제 차단에는 RiskGate 승인(Human/A3-E), 최소권한 RBAC(enable_mandatory_cost_runbook_rbac=true), 그리고 폐쇄망 Private Endpoint(Webhook·DSCAndHybridWorker) 또는 Hybrid Worker 경로가 필요합니다. 또한 비용 데이터는 수 시간 지연 반영됩니다."),
            remediation_en: s("Configure short-term usage metric targets (AOAI/App Plan/LA) in Terraform, review Custom RBAC before enabling, and keep DryRun tested."),
            remediation_ko: s("Terraform에 단시간 사용량 알람 대상(AOAI·App Plan·LA)을 등록하고, Custom RBAC 검토 후 활성화하며 DryRun을 사전 검증하세요."),
        },
        PolicyReadinessAdvisory {
            code: s("prereq_activity_log_100_rule_quota"),
            severity: ReadinessAdvisorySeverity::Info,
            category: s("external_azure_prerequisite"),
            policy_key: s("azure_activity_log_alert_quota"),
            auto_detectable: false,
            affected_controls: vec_s(&[
                "fdai.mon.al-01",
                "fdai.mon.al-02",
                "fdai.mon.al-03",
                "fdai.mon.al-04",
                "fdai.mon.al-05",
                "fdai.mon.al-06",
                "fdai.mon.al-07",
                "fdai.mon.al-08",
                "fdai.mon.al-09",
                "fdai.mon.al-10",
                "fdai.mon.al-11",
                "fdai.mon.al-12",
                "fdai.mon.al-13",
                "fdai.mon.al-14",
                "fdai.mon.al-15",
                "fdai.mon.al-16",
                "fdai.mon.al-17",
                "fdai.mon.al-18",
                "fdai.mon.al-19",
                "fdai.mon.al-20",
                "fdai.mon.al-21",
                "fdai.mon.al-22",
                "fdai.mon.al-23",
                "fdai.mon.al-24",
                "fdai.mon.al-25",
                "fdai.mon.al-26",
                "fdai.mon.al-27",
                "fdai.mon.al-28",
                "fdai.mon.al-29",
                "fdai.mon.al-30",
                "fdai.mon.al-32",
            ]),
            summary_en: s("Azure allows at most 100 Activity Log Alert rules per subscription and the limit cannot be raised. FDAI groups operations into one rule per control and route, but existing alert rules in the subscription count toward the same limit, and terraform apply fails with QuotaExceeded when the total goes over 100."),
            summary_ko: s("Azure는 구독당 Activity Log Alert 규칙을 최대 100개로 제한하며 이 한도는 늘릴 수 없습니다. FDAI는 관제 항목과 알림 경로별로 규칙을 묶어 배포하지만 기존 규칙도 같은 한도에 포함되므로, 합계가 100개를 넘으면 terraform apply가 QuotaExceeded로 실패합니다."),
            remediation_en: s("Before applying, count existing rules with `az monitor activity-log alert list --subscription <sub_id> --query \"length(@)\"`, add the FDAI rule count shown in the terraform plan (activity_log_alert_count), and retire redundant legacy rules if the total would exceed 100."),
            remediation_ko: s("배포 전 `az monitor activity-log alert list --subscription <sub_id> --query \"length(@)\"`로 기존 규칙 수를 확인하고, terraform plan에 표시되는 FDAI 규칙 수(activity_log_alert_count)를 더해 100개를 넘으면 중복·노후 규칙을 먼저 정리하세요."),
        },
        PolicyReadinessAdvisory {
            code: s("prereq_defender_cost_opt_in_plans"),
            severity: ReadinessAdvisorySeverity::Info,
            category: s("external_azure_prerequisite"),
            policy_key: s("enable_defender_appservices_and_ai_plans"),
            auto_detectable: false,
            affected_controls: vec_s(&["fdai.mon.ex-11", "fdai.mon.al-17"]),
            summary_en: s("Defender for Cloud AppServices and AI Standard plans (plus Continuous Export to Log Analytics) are opt-in in Terraform pending cost review; native Defender detections for App Service/AI will not fire until enabled."),
            summary_ko: s("Defender for Cloud의 AppServices·AI 플랜과 Log Analytics Continuous Export는 비용 확인을 위해 Terraform 기본값이 false입니다. 미활성화 시 해당 기본 탐지가 동작하지 않습니다."),
            remediation_en: s("Review per-instance (AppServices) and consumption (AI) pricing, then enable enable_mandatory_defender_baseline, enable_defender_appservices_plan, enable_defender_ai_plan, and enable_defender_alert_export."),
            remediation_ko: s("인스턴스/토큰 기반 비용을 확인한 뒤 Terraform에서 Defender AppServices·AI 플랜 및 Continuous Export를 활성화하세요."),
        },
    ]
}

fn control_external_prereqs(control_id: &str) -> (Vec<String>, Vec<String>) {
    match control_id {
        "fdai.mon.al-05" => (
            vec_s(&[
                "Subscription Activity Log Alert deployed (counts toward the Azure limit of 100 rules per subscription) and Teams Action Group webhook configured",
                "Periodic ARG collector (with PostgreSQL persistence) required to enrich pre-start Stopped state when ARM omits it",
            ]),
            vec_s(&[
                "구독별 Activity Log Alert 배포(구독당 규칙 100개 한도에 포함) 및 Teams Action Group 웹훅 연동 필요",
                "ARM 이벤트에 직전 상태가 누락되므로 Stopped 앱 보강을 위해 주기 ARG 스냅샷(PostgreSQL 영속화) 필요",
            ]),
        ),
        "fdai.mon.al-12" => (
            vec_s(&[
                "Tenant-root Microsoft.Authorization/elevateAccess/action is logged in Entra Directory AuditLogs (not subscription Activity Log); ensure Tenant AuditLogs -> Log Analytics is enabled for al-12-elevate-access-audit",
                "Subscription Activity Log Alerts count toward the Azure limit of 100 rules per subscription",
            ]),
            vec_s(&[
                "전역 관리자 권한 상승(elevateAccess)은 구독 Activity Log가 아닌 Entra 테넌트 AuditLogs에 기록되므로 AuditLogs -> Log Analytics 연동 필요",
                "구독 Activity Log Alert 규칙은 구독당 100개 한도에 포함됨",
            ]),
        ),
        "fdai.mon.al-01"
        | "fdai.mon.al-02"
        | "fdai.mon.al-04"
        | "fdai.mon.al-06"
        | "fdai.mon.al-07"
        | "fdai.mon.al-08"
        | "fdai.mon.al-10"
        | "fdai.mon.al-14"
        | "fdai.mon.al-15"
        | "fdai.mon.al-17"
        | "fdai.mon.al-18"
        | "fdai.mon.al-19"
        | "fdai.mon.al-20"
        | "fdai.mon.al-22"
        | "fdai.mon.al-23"
        | "fdai.mon.al-25"
        | "fdai.mon.al-26"
        | "fdai.mon.al-27" => (
            vec_s(&[
                "Subscription Activity Log Alert deployed (counts toward the Azure limit of 100 rules per subscription) and Teams/SMS Action Group webhook configured",
            ]),
            vec_s(&[
                "구독별 Activity Log Alert 배포(구독당 규칙 100개 한도에 포함) 및 Teams·SMS Action Group 웹훅 연동 필요",
            ]),
        ),
        "fdai.mon.al-03"
        | "fdai.mon.al-09"
        | "fdai.mon.al-11"
        | "fdai.mon.al-13"
        | "fdai.mon.al-16"
        | "fdai.mon.al-21"
        | "fdai.mon.al-28"
        | "fdai.mon.al-29" => (
            vec_s(&[
                "Subscription Activity Log Alert deployed (counts toward the Azure limit of 100 rules per subscription) and Teams Action Group webhook configured",
            ]),
            vec_s(&[
                "구독별 Activity Log Alert 배포(구독당 규칙 100개 한도에 포함) 및 Teams Action Group 웹훅 연동 필요",
            ]),
        ),
        "fdai.mon.al-24" | "fdai.mon.al-30" | "fdai.mon.al-32" => (
            vec_s(&[
                "Subscription Activity Log Alert deployed (counts toward the Azure limit of 100 rules per subscription) and Teams/SMS Action Group webhook configured",
                "Setting changes are judged from the request body in the Activity Log record; when Azure omits it the control abstains",
            ]),
            vec_s(&[
                "구독별 Activity Log Alert 배포(구독당 규칙 100개 한도에 포함) 및 Teams·SMS Action Group 웹훅 연동 필요",
                "설정 변경은 Activity Log의 요청 본문으로 판단하며, Azure가 본문을 남기지 않으면 판단을 보류함",
            ]),
        ),
        "fdai.mon.al-31" | "fdai.mon.ex-12" => (
            vec_s(&[
                "FDAI Activity Log polling (AzureActivity export or direct ARM read with Reader on the subscription); no native Azure alert rule exists for this control",
            ]),
            vec_s(&[
                "FDAI의 Activity Log 주기 조회 필요(AzureActivity 내보내기 또는 구독 Reader 권한으로 ARM 직접 조회). 이 항목은 Azure 네이티브 알람 규칙이 없음",
            ]),
        ),
        "fdai.mon.ex-13" | "fdai.mon.ex-14" | "fdai.mon.ex-15" => (
            vec_s(&[
                "Tenant-level Entra ID Diagnostic Settings exporting AuditLogs to a Log Analytics workspace FDAI reads",
            ]),
            vec_s(&[
                "FDAI가 읽는 Log Analytics 작업 영역으로 AuditLogs를 내보내는 테넌트 수준 Entra ID 진단 설정 필요",
            ]),
        ),
        "fdai.mon.pq-01" => (
            vec_s(&[
                "App Service Diagnostic Settings (AppServiceHTTPLogs + AllMetrics) remediated for existing apps",
                "14-day historical baseline required for dynamic 3x nighttime spike (absolute floor active during warmup)",
            ]),
            vec_s(&[
                "기존 App Service 진단 설정(AppServiceHTTPLogs + AllMetrics) Remediation 필요",
                "심야 3배 동적 임계치는 14일 기준선 수집 필요(수집 중에는 절대 하한선만 동작)",
            ]),
        ),
        "fdai.mon.pq-02" => (
            vec_s(&[
                "Periodic ARG collector posting arg_snapshot (including child basicPublishingCredentialsPolicies) to /api/v1/mandatory-monitoring/evaluate with PostgreSQL persistence across restarts",
                "Subscription Activity Log export (AzureActivity) required for caller attribution and real-time fallback",
            ]),
            vec_s(&[
                "주기 ARG 수집기(하위 basicPublishingCredentialsPolicies 포함)가 /evaluate로 스냅샷을 전송하고 PostgreSQL에 영속화되어야 함",
                "변경 주체(caller) 매핑 및 실시간 보완을 위해 AzureActivity 진단 내보내기 필요",
            ]),
        ),
        "fdai.mon.pq-03" => (
            vec_s(&[
                "App Service Diagnostic Settings (AppServiceAuditLogs) required for non-CI/CD deploy detection",
                "ARM config/appsettings/list RBAC required for weekly WEBSITE_RUN_FROM_PACKAGE check",
                "Optional Kudu artifact/process probe requires Opt-in flag + Entra Bearer SCM reachability",
            ]),
            vec_s(&[
                "비-CI/CD 배포 탐지를 위해 AppServiceAuditLogs 진단 설정 필요",
                "주간 WEBSITE_RUN_FROM_PACKAGE 점검을 위해 ARM appsettings/list 읽기 권한 필요",
                "Kudu 파일·WebJobs·프로세스·trace 점검은 Opt-in 활성화 및 SCM 네트워크 접근 필요",
            ]),
        ),
        "fdai.mon.ex-01" => (
            vec_s(&[
                "Tenant-level Entra ID Diagnostic Settings (SigninLogs, AADNonInteractiveUserSignInLogs)",
                "Entra ID P2 license + UserRiskEvents export required for Identity Protection / impossible travel",
            ]),
            vec_s(&[
                "테넌트 수준 Entra ID 진단 설정(SigninLogs, NonInteractive) 필요",
                "Identity Protection(불가능한 이동·위험 사용자)은 Entra ID P2 라이선스 필요",
            ]),
        ),
        "fdai.mon.ex-02" => (
            vec_s(&[
                "Tenant-level Entra ID Diagnostic Settings (SigninLogs, AuditLogs)",
                "Active Entra Conditional Access policy enforcing MFA for preventive blocking",
            ]),
            vec_s(&[
                "테넌트 수준 Entra ID 진단 설정(SigninLogs, AuditLogs) 필요",
                "실제 MFA 강제는 Entra 조건부 액세스(CA) 정책 활성화 필요",
            ]),
        ),
        "fdai.mon.ex-03" => (
            vec_s(&[
                "Subscription Activity Log export (AzureActivity -> Log Analytics) required for 48h P2D KQL correlation; rolling 65m webhook/evaluate correlation runs in FDAI observer",
            ]),
            vec_s(&[
                "48시간(P2D) KQL 상관 분석을 위해 구독 Activity Log(AzureActivity -> Log Analytics) 연동 필요(실시간 65분 상관은 FDAI 옵저버에서 수행)",
            ]),
        ),
        "fdai.mon.ex-04" => (
            vec_s(&[
                "Azure Firewall diagnostic logs and/or VNet Flow Logs + Traffic Analytics (NTANetAnalytics)",
                "App Service vnetRouteAllEnabled=true required to prevent direct internet egress bypass",
            ]),
            vec_s(&[
                "Azure Firewall 진단 로그 또는 VNet Flow Logs(NTANetAnalytics) 활성화 필요",
                "App Service 직접 인터넷 우회 방지를 위해 vnetRouteAllEnabled=true 필요",
            ]),
        ),
        "fdai.mon.ex-05" => (
            vec_s(&[
                "Teams Workflows webhook URL and SMS receivers must be configured on security_critical Action Group",
            ]),
            vec_s(&[
                "security_critical Action Group에 Teams 웹훅 URL 및 SMS 수신자 등록 필요",
            ]),
        ),
        "fdai.mon.ex-06" => (
            vec_s(&[
                "Governed runbook defaults to Shadow/DryRun; live containment requires RiskGate approval + Custom RBAC",
                "Subscription budget alerts lag hours; monitor AOAI/App Plan/LA short-term usage metrics",
            ]),
            vec_s(&[
                "런북은 기본 Shadow/DryRun이며 실제 차단에는 RiskGate 승인 및 최소권한 RBAC 활성화 필요",
                "비용 데이터는 수 시간 지연되므로 AOAI·App Plan·LA 단시간 사용량 메트릭 등록 필요",
            ]),
        ),
        "fdai.mon.ex-07" | "fdai.mon.ex-08" => (
            vec_s(&[
                "Tenant-level Entra ID Diagnostic Settings (AuditLogs, AADServicePrincipalSignInLogs, AADManagedIdentitySignInLogs)",
            ]),
            vec_s(&[
                "테넌트 수준 Entra ID 진단 설정(AuditLogs, SP/MI 로그인 로그) 필요",
            ]),
        ),
        "fdai.mon.ex-09" => (
            vec_s(&[
                "Key Vault Diagnostic Settings (AuditEvent -> Log Analytics) remediated for existing vaults",
            ]),
            vec_s(&[
                "기존 Key Vault 진단 설정(AuditEvent -> Log Analytics) Remediation 필요",
            ]),
        ),
        "fdai.mon.ex-10" => (
            vec_s(&[
                "AOAI Diagnostic Settings (Audit, RequestResponse, AllMetrics) remediated for existing accounts",
                "Register AOAI resource IDs in Terraform for Azure Monitor Dynamic Threshold metric alerts",
            ]),
            vec_s(&[
                "기존 AOAI 진단 설정(Audit, RequestResponse, AllMetrics) Remediation 필요",
                "동적 임계치 메트릭 알람 생성을 위해 Terraform에 AOAI 리소스 ID 등록 필요",
            ]),
        ),
        "fdai.mon.ex-11" => (
            vec_s(&[
                "Opt-in Defender Standard plans (AppServices, AI) and Continuous Export after cost review",
            ]),
            vec_s(&[
                "비용 확인 후 Defender AppServices·AI 플랜 및 Continuous Export 활성화 필요",
            ]),
        ),
        _ => (Vec::new(), Vec::new()),
    }
}

/// Maximum subscription / workspace identifiers listed inline in the coverage advisory text.
const MAX_COVERAGE_IDS_IN_ADVISORY: usize = 10;

fn join_capped<'a>(items: impl Iterator<Item = &'a str>) -> String {
    let all: Vec<&str> = items.collect();
    let more = all.len().saturating_sub(MAX_COVERAGE_IDS_IN_ADVISORY);
    let mut out = all[..all.len().min(MAX_COVERAGE_IDS_IN_ADVISORY)].join(", ");
    if more > 0 {
        out.push_str(&format!(" (+{more})"));
    }
    out
}

/// Warning advisory for subscriptions whose Activity Log FDAI cannot read in place (`None` when
/// every configured subscription is covered).
#[must_use]
pub fn activity_log_coverage_gap_advisory(coverage: &ActivityLogCoverageReport) -> Option<PolicyReadinessAdvisory> {
    let unreadable = coverage.count(ActivityLogCoverageState::Unreadable);
    let unrouted = coverage.count(ActivityLogCoverageState::Unrouted);
    // A log read for some resource groups has its own advisory.
    if unreadable + unrouted == 0 {
        return None;
    }
    let covered = coverage.count(ActivityLogCoverageState::Covered)
        + coverage.count(ActivityLogCoverageState::CoveredDirect);
    let gaps = coverage.non_covered().filter(|s| s.state != ActivityLogCoverageState::ScopedDirect);
    let subs = join_capped(gaps.map(|s| s.subscription_id.as_str()));
    let ws_set = coverage.unreadable_workspaces();
    let workspaces = join_capped(ws_set.iter().map(String::as_str));
    let ws_en = if workspaces.is_empty() {
        String::from("the destination workspace")
    } else {
        format!("workspace(s) {workspaces}")
    };
    let ws_ko = if workspaces.is_empty() {
        String::from("대상 작업 영역")
    } else {
        format!("작업 영역 {workspaces}")
    };
    Some(PolicyReadinessAdvisory {
        code: s(ACTIVITY_LOG_COVERAGE_GAP_ADVISORY),
        severity: ReadinessAdvisorySeverity::Warning,
        category: s(TELEMETRY_COVERAGE_CATEGORY),
        policy_key: s("FDAI_MANDATORY_WORKSPACE_IDS"),
        auto_detectable: true,
        affected_controls: ACTIVITY_LOG_COVERAGE_AFFECTED_CONTROLS
            .iter()
            .map(|c| (*c).to_string())
            .collect(),
        summary_en: format!(
            "Activity Log coverage gap: {unreadable} subscription(s) route Activity Log to a Log Analytics workspace FDAI cannot read and {unrouted} subscription(s) have no Log Analytics destination ({covered} covered). Activity Log controls abstain for: {subs}."
        ),
        summary_ko: format!(
            "Activity Log 수집 범위 공백: {unreadable}개 구독은 FDAI가 읽을 수 없는 Log Analytics 작업 영역으로, {unrouted}개 구독은 Log Analytics 대상 없이 Activity Log를 전송하고 있습니다(정상 {covered}개). 다음 구독의 Activity Log 관제는 판단 보류됩니다: {subs}."
        ),
        remediation_en: format!(
            "Read in place, never copy: grant the FDAI identity Log Analytics Reader on {ws_en} and add its customerId to FDAI_MANDATORY_WORKSPACE_IDS, or add a subscription diagnostic setting that sends Administrative/Security/Policy logs to an existing central workspace FDAI already reads."
        ),
        remediation_ko: format!(
            "데이터 복사 없이 원위치에서 읽습니다: FDAI ID에 {ws_ko}의 Log Analytics Reader 권한을 부여하고 customerId를 FDAI_MANDATORY_WORKSPACE_IDS에 추가하거나, 구독 진단 설정을 추가해 Administrative/Security/Policy 로그를 FDAI가 이미 읽는 기존 중앙 작업 영역으로 전송하세요."
        ),
    })
}

fn silent_table_affected_controls(table_name: &str) -> Vec<&'static str> {
    match table_name.trim().to_ascii_lowercase().as_str() {
        "azureactivity" => AZURE_ACTIVITY_DEPENDENT_CONTROLS.to_vec(),
        "appservicehttplogs" | "azuremetrics" => vec!["fdai.mon.pq-01"],
        "appserviceauditlogs" => vec!["fdai.mon.pq-03"],
        "signinlogs" | "aadnoninteractiveusersigninlogs" => vec!["fdai.mon.ex-01", "fdai.mon.ex-02"],
        "aaduserriskevents" => vec!["fdai.mon.ex-01"],
        "auditlogs" => vec![
            "fdai.mon.al-12", "fdai.mon.ex-02", "fdai.mon.ex-07", "fdai.mon.ex-13",
            "fdai.mon.ex-14", "fdai.mon.ex-15",
        ],
        "aadserviceprincipalsigninlogs" | "aadmanagedidentitysigninlogs" => vec!["fdai.mon.ex-08"],
        "azurediagnostics" => vec!["fdai.mon.ex-09", "fdai.mon.ex-10"],
        "azfwapplicationrule" | "azfwdnsquery" | "ntanetanalytics" => vec!["fdai.mon.ex-04"],
        "securityalert" => vec!["fdai.mon.ex-11"],
        _ => vec!["fdai.mon.al-14"],
    }
}

/// Evaluates end-to-end operational readiness across all mandatory controls, surfacing every
/// policy, runtime, configuration, silence, warmup, and external Azure prerequisite condition.
#[must_use]
pub fn evaluate_mandatory_monitoring_readiness(
    policy: &MandatoryMonitoringPolicy,
    ctx: &MandatoryMonitoringRuntimeContext,
) -> MandatoryMonitoringReadinessReport {
    let mut advisories = Vec::new();
    let all_controls: Vec<String> = mandatory_control_ids()
        .into_iter()
        .map(String::from)
        .collect();

    if !ctx.observer_enabled {
        advisories.push(PolicyReadinessAdvisory {
            code: s("observer_disabled_by_policy"),
            severity: ReadinessAdvisorySeverity::Blocker,
            category: s("runtime_policy"),
            policy_key: s("FDAI_MANDATORY_MONITORING_ENABLED"),
            auto_detectable: true,
            affected_controls: all_controls.clone(),
            summary_en: s("The mandatory monitoring observer is disabled by configuration (FDAI_MANDATORY_MONITORING_ENABLED=false)."),
            summary_ko: s("필수 관제 옵저버가 설정(FDAI_MANDATORY_MONITORING_ENABLED=false)에 의해 비활성화되어 있습니다."),
            remediation_en: s("Set FDAI_MANDATORY_MONITORING_ENABLED=true on core-control-plane."),
            remediation_ko: s("core-control-plane 환경변수 FDAI_MANDATORY_MONITORING_ENABLED=true로 활성화하세요."),
        });
    }

    if let Some(err) = ctx.policy_load_error.as_deref().filter(|e| !e.trim().is_empty()) {
        advisories.push(PolicyReadinessAdvisory {
            code: s("policy_file_load_failed"),
            severity: ReadinessAdvisorySeverity::Blocker,
            category: s("runtime_policy"),
            policy_key: s("FDAI_MANDATORY_POLICY_PATH / FDAI_MANDATORY_POLICY_JSON"),
            auto_detectable: true,
            affected_controls: all_controls.clone(),
            summary_en: format!("Failed to load mandatory monitoring policy ({err}); fell back to empty default policy."),
            summary_ko: format!("필수 관제 정책(FDAI_MANDATORY_POLICY_PATH / FDAI_MANDATORY_POLICY_JSON) 로드에 실패하여({err}) 빈 기본 정책으로 동작 중입니다."),
            remediation_en: s("Fix the file path or JSON syntax in FDAI_MANDATORY_POLICY_PATH / FDAI_MANDATORY_POLICY_JSON and restart core-control-plane."),
            remediation_ko: s("FDAI_MANDATORY_POLICY_PATH 또는 FDAI_MANDATORY_POLICY_JSON의 경로·JSON 형식을 수정한 뒤 재시작하세요."),
        });
    }

    if ctx.observer_enabled && !ctx.scheduler_enabled {
        advisories.push(PolicyReadinessAdvisory {
            code: s("background_scheduler_disabled_by_policy"),
            severity: ReadinessAdvisorySeverity::Warning,
            category: s("runtime_policy"),
            policy_key: s("FDAI_MANDATORY_SCHEDULER_ENABLED"),
            auto_detectable: true,
            affected_controls: vec_s(&[
                "fdai.mon.pq-01",
                "fdai.mon.pq-02",
                "fdai.mon.pq-03",
                "fdai.mon.ex-01",
                "fdai.mon.ex-02",
                "fdai.mon.ex-04",
                "fdai.mon.ex-06",
                "fdai.mon.ex-07",
                "fdai.mon.ex-08",
                "fdai.mon.ex-09",
                "fdai.mon.ex-10",
                "fdai.mon.ex-11",
                "fdai.mon.al-31",
                "fdai.mon.ex-12",
                "fdai.mon.ex-13",
                "fdai.mon.ex-14",
                "fdai.mon.ex-15",
            ]),
            summary_en: s("Background 3-lane observer scheduler is disabled (FDAI_MANDATORY_SCHEDULER_ENABLED=false); PG azure_log_observer table-health sync and heartbeats are paused, and only external webhooks or /evaluate posts feed data."),
            summary_ko: s("백그라운드 3-Lane 스케줄러가 비활성화(FDAI_MANDATORY_SCHEDULER_ENABLED=false)되어 PostgreSQL azure_log_observer 테이블 상태 동기화 및 하트비트가 중지되었습니다. 외부 웹훅 또는 /evaluate 호출로만 데이터가 유입됩니다."),
            remediation_en: s("Set FDAI_MANDATORY_SCHEDULER_ENABLED=true when live PG table-health sync and heartbeats should run, and verify collector jobs post ARG/metric/Entra telemetry to /evaluate."),
            remediation_ko: s("PostgreSQL 테이블 상태 동기화·하트비트를 실행하려면 FDAI_MANDATORY_SCHEDULER_ENABLED=true를 설정하고, ARG·메트릭·Entra 수집기가 /evaluate로 데이터를 전송하는지 확인하세요."),
        });
    } else if ctx.observer_enabled && ctx.scheduler_enabled && ctx.last_report.is_none() && !ctx.first_check_running {
        advisories.push(PolicyReadinessAdvisory {
            code: s("collector_feed_unobserved"),
            severity: ReadinessAdvisorySeverity::Warning,
            category: s("runtime_policy"),
            policy_key: s("mandatory_monitoring_collector_feed"),
            auto_detectable: true,
            affected_controls: all_controls.clone(),
            summary_en: s("In-process scheduler is active (running heartbeats and PG azure_log_observer table-health sync), but no external collector /evaluate bundle (ARG, metrics, Entra) has arrived yet."),
            summary_ko: s("내부 3-Lane 스케줄러(하트비트 및 PostgreSQL azure_log_observer 테이블 상태 동기화)는 가동 중이나, 외부 수집기의 주기 평가(/evaluate: ARG·메트릭·Entra) 데이터가 아직 수신되지 않았습니다."),
            remediation_en: s("Confirm Azure Monitor webhooks, Scheduled Query Rules, or collector jobs are posting telemetry to /api/v1/mandatory-monitoring/evaluate and /webhook/azure-alert."),
            remediation_ko: s("Azure Monitor 웹훅, Scheduled Query Rule 또는 수집기 파이프라인이 /api/v1/mandatory-monitoring/evaluate 및 /webhook/azure-alert로 데이터를 전송하는지 확인하세요."),
        });
    }

    if let Some(err) = ctx.pg_persistence_error.as_deref().filter(|e| !e.trim().is_empty()) {
        advisories.push(PolicyReadinessAdvisory {
            code: s("pg_persistence_error"),
            severity: ReadinessAdvisorySeverity::Warning,
            category: s("durability_security"),
            policy_key: s("FDAI_DATABASE_URL"),
            auto_detectable: true,
            affected_controls: vec_s(&["fdai.mon.al-05", "fdai.mon.pq-01", "fdai.mon.pq-02"]),
            summary_en: format!("PostgreSQL snapshot/baseline persistence failed ({err}); operating on volatile in-memory cache."),
            summary_ko: format!("PostgreSQL 스냅샷·기준선 저장/설정 오류가 발생하여({err}) 메모리 캐시로만 동작 중입니다."),
            remediation_en: s("Verify PostgreSQL DSN syntax, connectivity, credentials, and DDL permissions for mandatory_monitoring_* tables."),
            remediation_ko: s("PostgreSQL DSN 형식, 연결 상태 및 mandatory_monitoring_* 테이블 DDL/쓰기 권한을 확인하세요."),
        });
    } else if !ctx.pg_persistence_configured {
        advisories.push(PolicyReadinessAdvisory {
            code: s("pg_persistence_not_configured"),
            severity: ReadinessAdvisorySeverity::Warning,
            category: s("durability_security"),
            policy_key: s("FDAI_DATABASE_URL"),
            auto_detectable: true,
            affected_controls: vec_s(&["fdai.mon.al-05", "fdai.mon.pq-01", "fdai.mon.pq-02"]),
            summary_en: s("PostgreSQL persistence is not configured; ARG snapshots (pq-02 diff, al-05 stopped apps) and 14-day baselines live only in RAM and reset on restart."),
            summary_ko: s("PostgreSQL 영속 저장소가 미설정 상태입니다. 컨테이너 재시작 시 ARG 스냅샷(pq-02 변경 비교, al-05 Stopped 앱 목록)과 14일 기준선이 초기화됩니다."),
            remediation_en: s("Configure FDAI_MANDATORY_OBSERVER_PG_DSN, FDAI_STATE_STORE_DSN, or FDAI_DATABASE_URL."),
            remediation_ko: s("FDAI_MANDATORY_OBSERVER_PG_DSN, FDAI_STATE_STORE_DSN 또는 FDAI_DATABASE_URL을 설정하세요."),
        });
    }

    if let Some(adv) = alert_intake_advisory(ctx) {
        advisories.push(adv);
    }
    if let Some(adv) = ctx
        .activity_log_direct
        .as_ref()
        .and_then(activity_log_direct_advisory)
    {
        advisories.push(adv);
    }

    advisories.extend(identity_source_advisories(&ctx.identity_sources));
    advisories.extend(egress_path_advisory(&ctx.egress_paths, &ctx.egress_unread_logs));

    if let Some(err) = ctx.log_observer_error.as_deref().filter(|e| !e.trim().is_empty()) {
        advisories.push(PolicyReadinessAdvisory {
            code: s("log_observer_query_error"),
            severity: ReadinessAdvisorySeverity::Warning,
            category: s("telemetry_silence"),
            policy_key: s("azure_log_observer"),
            auto_detectable: true,
            affected_controls: vec_s(&[
                "fdai.mon.pq-01",
                "fdai.mon.pq-03",
                "fdai.mon.ex-01",
                "fdai.mon.ex-02",
                "fdai.mon.ex-04",
                "fdai.mon.ex-07",
                "fdai.mon.ex-08",
                "fdai.mon.ex-09",
                "fdai.mon.ex-10",
                "fdai.mon.ex-11",
                "fdai.mon.ex-13",
                "fdai.mon.ex-14",
                "fdai.mon.ex-15",
            ]),
            summary_en: format!("Live Log Analytics observer reported an error ({err}); automated table-health telemetry may be stale."),
            summary_ko: format!("실시간 Log Analytics 옵저버(azure_log_observer) 조회 오류가 감지되어({err}) 테이블 수집 상태 확인이 지연될 수 있습니다."),
            remediation_en: s("Verify Log Analytics Reader RBAC, FDAI_MONITOR_WORKSPACE_ID, and network connectivity for azure_log_observer."),
            remediation_ko: s("azure_log_observer의 Log Analytics Reader 권한, FDAI_MONITOR_WORKSPACE_ID, 네트워크 연결을 확인하세요."),
        });
    }

    if let Some(adv) = ctx
        .activity_log_coverage
        .as_ref()
        .and_then(activity_log_coverage_gap_advisory)
    {
        advisories.push(adv);
    }

    // Policy configuration advisories
    advisories.extend(collect_policy_advisories(policy));

    // 24h telemetry silence checks
    let mut silent_controls: BTreeSet<String> = BTreeSet::new();
    let activity_log_read_directly = ctx
        .activity_log_direct
        .as_ref()
        .is_some_and(ActivityLogDirectReadStatus::any_ok);
    for th in &ctx.observed_tables {
        // A silent `AzureActivity` table loses no evidence while the ARM API is read directly; the
        // direct-read advisory above reports the source, and partial reads stay a Warning there.
        if activity_log_read_directly
            && th.table_name.trim().eq_ignore_ascii_case("AzureActivity")
        {
            continue;
        }
        if ctx.identity_sources.replaces_table(&th.table_name) {
            continue;
        }
        if th.row_count_24h == 0 {
            let affected: Vec<String> = silent_table_affected_controls(&th.table_name)
                .into_iter()
                .map(String::from)
                .collect();
            for cid in &affected {
                silent_controls.insert(cid.clone());
            }
            advisories.push(PolicyReadinessAdvisory {
                code: format!("telemetry_silence_{}", th.table_name.trim().to_ascii_lowercase()),
                severity: ReadinessAdvisorySeverity::Blocker,
                category: s("telemetry_silence"),
                policy_key: th.table_name.clone(),
                auto_detectable: true,
                affected_controls: affected,
                summary_en: format!("Required Log Analytics table `{}` had 0 rows in the last 24h.", th.table_name),
                summary_ko: format!("필수 Log Analytics 테이블(`{}`)에 최근 24시간 적재 로그가 0건입니다(수집 단절).", th.table_name),
                remediation_en: s("Verify Azure Diagnostic Settings, DINE Remediation Tasks, and Entra Tenant Diagnostics for this table."),
                remediation_ko: s("해당 테이블의 Azure 진단 설정, DINE Remediation Task, Entra 테넌트 진단 설정을 점검하세요."),
            });
        }
    }

    // External Azure prerequisites (always visible so users recognize policy/license dependencies)
    advisories.extend(external_azure_policy_advisories());

    // Map advisories to each control
    let mut adv_by_ctrl: BTreeMap<String, Vec<&PolicyReadinessAdvisory>> = BTreeMap::new();
    for adv in &advisories {
        for cid in &adv.affected_controls {
            adv_by_ctrl.entry(cid.clone()).or_default().push(adv);
        }
    }

    let mut controls = Vec::with_capacity(MANDATORY_CONTROL_COUNT);
    let mut active_count = 0_usize;
    let mut active_with_caveats_count = 0_usize;
    let mut warming_up_count = 0_usize;
    let mut needs_configuration_count = 0_usize;
    let mut degraded_silence_count = 0_usize;
    let mut disabled_by_policy_count = 0_usize;
    let mut unobserved_count = 0_usize;

    for cid in mandatory_control_ids() {
        let eval_status = ctx
            .last_report
            .as_ref()
            .and_then(|r| r.control_statuses.get(cid).copied())
            .unwrap_or(MandatoryEvaluationStatus::Unobserved);

        let ctrl_advs = adv_by_ctrl.get(cid).cloned().unwrap_or_default();
        let has_blocker_advisory = ctrl_advs
            .iter()
            .any(|a| a.severity == ReadinessAdvisorySeverity::Blocker);
        let has_config_gap = ctrl_advs.iter().any(|a| a.category == "allowlist_config");
        let has_warmup_gap = ctrl_advs.iter().any(|a| a.category == "baseline_warmup")
            || eval_status == MandatoryEvaluationStatus::Abstained;
        let has_opt_in_disabled = ctrl_advs.iter().any(|a| a.category == "opt_in_feature");
        let has_coverage_gap = ctrl_advs
            .iter()
            .any(|a| a.category == TELEMETRY_COVERAGE_CATEGORY);
        let has_external_prereq = ctrl_advs
            .iter()
            .any(|a| a.category == "external_azure_prerequisite");

        let policy_load_failed = ctx
            .policy_load_error
            .as_deref()
            .is_some_and(|e| !e.trim().is_empty());

        let operational_state = if !ctx.observer_enabled {
            disabled_by_policy_count += 1;
            ControlOperationalState::DisabledByPolicy
        } else if silent_controls.contains(cid) {
            degraded_silence_count += 1;
            ControlOperationalState::DegradedTelemetrySilence
        } else if policy_load_failed || has_blocker_advisory {
            needs_configuration_count += 1;
            ControlOperationalState::NeedsPolicyConfiguration
        } else if eval_status == MandatoryEvaluationStatus::Unobserved {
            if has_config_gap {
                needs_configuration_count += 1;
                ControlOperationalState::NeedsPolicyConfiguration
            } else {
                unobserved_count += 1;
                ControlOperationalState::Unobserved
            }
        } else if has_config_gap {
            needs_configuration_count += 1;
            ControlOperationalState::NeedsPolicyConfiguration
        } else if has_coverage_gap {
            // Partial subscription coverage: never `Active` (and the carrier abstention is not a
            // baseline warm-up).
            active_with_caveats_count += 1;
            ControlOperationalState::ActiveWithCaveats
        } else if has_warmup_gap {
            warming_up_count += 1;
            ControlOperationalState::WarmingUp
        } else if has_opt_in_disabled || has_external_prereq || !ctx.scheduler_enabled {
            active_with_caveats_count += 1;
            ControlOperationalState::ActiveWithCaveats
        } else {
            active_count += 1;
            ControlOperationalState::Active
        };

        let (prereq_en, prereq_ko) = control_external_prereqs(cid);
        controls.push(ControlReadinessEntry {
            control_id: cid.to_string(),
            tier: mandatory_control_tier(cid).unwrap_or_default(),
            operational_state,
            evaluation_status: eval_status,
            nothing_read: eval_status == MandatoryEvaluationStatus::Abstained
                && ctx.last_report.as_ref().is_some_and(|r| r.unread_controls.contains(cid)),
            advisory_codes: ctrl_advs.iter().map(|a| a.code.clone()).collect(),
            external_prerequisites_en: prereq_en,
            external_prerequisites_ko: prereq_ko,
        });
    }

    let blocker_count = advisories
        .iter()
        .filter(|a| a.severity == ReadinessAdvisorySeverity::Blocker)
        .count();
    let warning_count = advisories
        .iter()
        .filter(|a| a.severity == ReadinessAdvisorySeverity::Warning)
        .count();

    let overall_status = if !ctx.observer_enabled {
        "disabled_by_policy"
    } else if ctx
        .policy_load_error
        .as_deref()
        .is_some_and(|e| !e.trim().is_empty())
    {
        "policy_load_failed"
    } else if degraded_silence_count > 0 {
        "degraded_telemetry_silence"
    } else if ctx
        .pg_persistence_error
        .as_deref()
        .is_some_and(|e| !e.trim().is_empty())
    {
        "degraded_persistence"
    } else if ctx.first_check_running {
        "first_check_running"
    } else if !ctx.live_observer_connected {
        "offline_catalog_only"
    } else if blocker_count > 0 {
        "blocked_by_configuration"
    } else if needs_configuration_count > 0 || warning_count > 0 {
        "needs_configuration"
    } else if unobserved_count == MANDATORY_CONTROL_COUNT {
        "unobserved"
    } else if warming_up_count > 0 || unobserved_count > 0 {
        "warming_up_or_partial"
    } else {
        "healthy_with_prerequisites_verified"
    };

    MandatoryMonitoringReadinessReport {
        schema_version: s("fdai.mandatory_monitoring.readiness.v1"),
        overall_status: s(overall_status),
        false_healthy_blocked: true,
        execution_authority: false,
        live_observer_connected: ctx.live_observer_connected,
        first_check_running: ctx.first_check_running,
        egress_paths: ctx.egress_paths.clone(),
        egress_unread_logs: ctx.egress_unread_logs.clone(),
        total_controls_registered: MANDATORY_CONTROL_COUNT,
        core_controls_registered: MANDATORY_CORE_CONTROL_IDS.len(),
        extended_controls_registered: MANDATORY_EXTENDED_CONTROL_IDS.len(),
        active_count,
        active_with_caveats_count,
        warming_up_count,
        needs_configuration_count,
        degraded_silence_count,
        disabled_by_policy_count,
        unobserved_count,
        blocker_count,
        warning_count,
        advisories,
        controls,
    }
}
