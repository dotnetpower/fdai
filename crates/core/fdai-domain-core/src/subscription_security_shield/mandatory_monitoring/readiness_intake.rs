// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Readiness inputs and advisories for how evidence and alerts reach FDAI: direct ARM Activity Log
//! reads, the Azure Monitor alert intake path, and the optional allowlists of extended controls.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use serde::{Deserialize, Serialize};

use super::activity_log_coverage::{
    AZURE_ACTIVITY_DEPENDENT_CONTROLS, TELEMETRY_COVERAGE_CATEGORY,
};
use super::readiness::{
    s, vec_s, MandatoryMonitoringRuntimeContext, PolicyReadinessAdvisory, ReadinessAdvisorySeverity,
};
use super::MandatoryMonitoringPolicy;

/// Result of reading subscription Activity Logs directly from the ARM management API.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ActivityLogDirectReadStatus {
    pub subscriptions_total: usize,
    pub subscriptions_ok: usize,
    /// Read, but only for the resource groups that FDAI may see.
    pub subscriptions_scoped: usize,
    pub last_success_ms: Option<i64>,
    pub last_error: Option<String>,
}

impl ActivityLogDirectReadStatus {
    /// Every configured subscription was read (`false` when none is configured).
    #[must_use]
    pub fn all_ok(&self) -> bool {
        self.subscriptions_total > 0 && self.subscriptions_ok >= self.subscriptions_total
    }

    /// Subscriptions that were read, completely or for the resource groups that FDAI may see.
    #[must_use]
    pub fn read(&self) -> usize {
        self.subscriptions_ok + self.subscriptions_scoped
    }

    /// At least one subscription was read.
    #[must_use]
    pub fn any_ok(&self) -> bool {
        self.subscriptions_total > 0 && self.read() > 0
    }
}

/// Path Azure Monitor alerts use to reach FDAI.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertIntakeMode {
    #[default]
    None,
    Webhook,
    EventHub,
}

/// State of the Azure Monitor alert intake.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AlertIntakeStatus {
    pub mode: AlertIntakeMode,
    /// Core runs on an operator machine that Azure cannot call.
    pub local_venue: bool,
    pub connected: bool,
    pub last_alert_ms: Option<i64>,
    pub last_error: Option<String>,
}

const ALERT_INTAKE_CATEGORY: &str = "alert_intake";
const TELEMETRY_SOURCE_CATEGORY: &str = "telemetry_source";
/// Optional allowlists: an empty list is a safe default that only means more findings, so unlike
/// `allowlist_config` this category never moves a control to `needs_policy_configuration`.
const ALLOWLIST_OPTIONAL_CATEGORY: &str = "allowlist_optional";
const MAX_ERROR_CHARS: usize = 200;

/// Controls that use the Azure Monitor alert path for faster delivery than polling.
const ALERT_INTAKE_CONTROLS: [&str; 22] = [
    "fdai.mon.al-01",
    "fdai.mon.al-02",
    "fdai.mon.al-03",
    "fdai.mon.al-04",
    "fdai.mon.al-05",
    "fdai.mon.al-06",
    "fdai.mon.al-08",
    "fdai.mon.al-10",
    "fdai.mon.al-14",
    "fdai.mon.al-19",
    "fdai.mon.al-20",
    "fdai.mon.ex-05",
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
];

fn error_suffix(err: Option<&str>) -> String {
    match err.map(str::trim).filter(|e| !e.is_empty()) {
        Some(e) => format!(" ({})", e.chars().take(MAX_ERROR_CHARS).collect::<String>()),
        None => String::new(),
    }
}

/// Source advisory for the direct ARM Activity Log read (`None` when it is not configured).
pub(super) fn activity_log_direct_advisory(
    direct: &ActivityLogDirectReadStatus,
) -> Option<PolicyReadinessAdvisory> {
    if direct.subscriptions_total == 0 {
        return None;
    }
    let (ok, total) = (direct.read(), direct.subscriptions_total);
    let affected_controls = vec_s(AZURE_ACTIVITY_DEPENDENT_CONTROLS);
    if direct.all_ok() {
        return Some(PolicyReadinessAdvisory {
            code: s("activity_log_direct_read"),
            severity: ReadinessAdvisorySeverity::Info,
            category: s(TELEMETRY_SOURCE_CATEGORY),
            policy_key: s("activity_log_direct"),
            auto_detectable: true,
            affected_controls,
            summary_en: format!("FDAI reads the Activity Log of all {total} subscription(s) directly from the Azure management API, so an empty AzureActivity table does not interrupt these controls."),
            summary_ko: format!("FDAI가 구독 {total}개의 Activity Log를 Azure 관리 API에서 직접 읽고 있어 AzureActivity 테이블이 비어 있어도 관제가 중단되지 않습니다."),
            remediation_en: s("No action needed. Add a subscription diagnostic setting to Log Analytics only if you also want long-term history in a workspace."),
            remediation_ko: s("별도 조치가 필요하지 않습니다. 작업 영역에 장기 이력을 보관하려는 경우에만 구독 진단 설정(Log Analytics)을 추가하세요."),
        });
    }
    if ok >= total {
        let scoped = direct.subscriptions_scoped;
        return Some(PolicyReadinessAdvisory {
            code: s("activity_log_direct_read_scoped"),
            severity: ReadinessAdvisorySeverity::Warning,
            category: s(TELEMETRY_COVERAGE_CATEGORY),
            policy_key: s("activity_log_direct"),
            auto_detectable: true,
            affected_controls,
            summary_en: format!("In {scoped} of {total} subscription(s) FDAI sees only the operations of the chosen resource groups. Role grants and policy changes on the whole subscription are not seen."),
            summary_ko: format!("구독 {total}개 중 {scoped}개는 고른 리소스 그룹의 작업만 보입니다. 구독 전체에 준 역할과 정책 변경은 보이지 않습니다."),
            remediation_en: s("Send the Activity Log of the subscription to the workspace that FDAI reads, or monitor the whole subscription and grant the FDAI identity Reader on it."),
            remediation_ko: s("구독 활동 로그를 FDAI가 읽는 작업 영역으로 보내거나, 구독 전체를 관제 범위로 정하고 FDAI ID에 구독의 Reader 권한을 주세요."),
        });
    }
    let error = error_suffix(direct.last_error.as_deref());
    let any_ok = direct.any_ok();
    Some(PolicyReadinessAdvisory {
        code: s(if any_ok {
            "activity_log_direct_read_partial"
        } else {
            "activity_log_direct_read_failed"
        }),
        severity: ReadinessAdvisorySeverity::Warning,
        // A partial read is a coverage caveat. A failed read adds nothing by itself: the workspace
        // path, if healthy, still covers the controls, and its silence is reported separately.
        category: s(if any_ok { TELEMETRY_COVERAGE_CATEGORY } else { TELEMETRY_SOURCE_CATEGORY }),
        policy_key: s("activity_log_direct"),
        auto_detectable: true,
        affected_controls,
        summary_en: format!("The direct Activity Log read succeeded for {ok} of {total} subscription(s){error}. Subscriptions without a readable Activity Log abstain."),
        summary_ko: format!("Activity Log 직접 조회가 구독 {total}개 중 {ok}개만 성공했습니다{error}. Activity Log를 읽을 수 없는 구독은 판단을 보류합니다."),
        remediation_en: s("Grant the FDAI identity Reader (or Monitoring Reader) on every monitored subscription and check outbound access to management.azure.com."),
        remediation_ko: s("관제 대상 모든 구독에 FDAI ID의 Reader(또는 Monitoring Reader) 권한을 부여하고 management.azure.com 아웃바운드 연결을 확인하세요."),
    })
}

/// At most one advisory describing the Azure Monitor alert intake path.
pub(super) fn alert_intake_advisory(
    ctx: &MandatoryMonitoringRuntimeContext,
) -> Option<PolicyReadinessAdvisory> {
    let intake = &ctx.alert_intake;
    match intake.mode {
        AlertIntakeMode::EventHub if intake.connected => None,
        AlertIntakeMode::EventHub => Some(event_hub_disconnected_advisory(intake)),
        AlertIntakeMode::None if intake.local_venue => Some(not_applicable_local_advisory()),
        AlertIntakeMode::None | AlertIntakeMode::Webhook => webhook_auth_advisory(ctx),
    }
}

fn event_hub_disconnected_advisory(intake: &AlertIntakeStatus) -> PolicyReadinessAdvisory {
    let error = error_suffix(intake.last_error.as_deref());
    PolicyReadinessAdvisory {
        code: s("alert_intake_event_hub_disconnected"),
        severity: ReadinessAdvisorySeverity::Warning,
        category: s(ALERT_INTAKE_CATEGORY),
        policy_key: s("FDAI_MANDATORY_ALERT_EVENTHUB_BOOTSTRAP"),
        auto_detectable: true,
        affected_controls: vec_s(&ALERT_INTAKE_CONTROLS),
        summary_en: format!("Azure Monitor alerts are routed to an Event Hub, but Core is not connected to it{error}. Alerts wait in the Event Hub until the connection returns; polling is not affected."),
        summary_ko: format!("Azure Monitor 알림이 Event Hub로 전달되도록 구성되었지만 Core가 연결되어 있지 않습니다{error}. 연결이 복구될 때까지 알림은 Event Hub에 대기하며, 주기 조회에는 영향이 없습니다."),
        remediation_en: s("Check FDAI_MANDATORY_ALERT_EVENTHUB_BOOTSTRAP and FDAI_MANDATORY_ALERT_EVENTHUB_TOPIC, the Azure Event Hubs Data Receiver role of the Core identity on that hub, and network access to port 9093."),
        remediation_ko: s("FDAI_MANDATORY_ALERT_EVENTHUB_BOOTSTRAP·FDAI_MANDATORY_ALERT_EVENTHUB_TOPIC 값, 해당 Event Hub에 대한 Core ID의 Azure Event Hubs Data Receiver 역할, 9093 포트 연결을 확인하세요."),
    }
}

fn not_applicable_local_advisory() -> PolicyReadinessAdvisory {
    PolicyReadinessAdvisory {
        code: s("alert_intake_not_applicable_local"),
        severity: ReadinessAdvisorySeverity::Info,
        category: s(ALERT_INTAKE_CATEGORY),
        policy_key: s("alert_intake"),
        auto_detectable: true,
        affected_controls: vec_s(&ALERT_INTAKE_CONTROLS),
        summary_en: s("Core runs locally, so Azure Monitor cannot deliver alerts to it. Findings come from polling instead."),
        summary_ko: s("Core가 로컬에서 실행 중이어서 Azure Monitor가 알림을 직접 전달할 수 없습니다. 탐지 결과는 주기 조회로 생성됩니다."),
        remediation_en: s("No action needed for local use. In a deployed environment, alerts arrive through the Event Hub intake."),
        remediation_ko: s("로컬 환경에서는 조치가 필요하지 않습니다. 배포 환경에서는 Event Hub 경로로 알림을 수신합니다."),
    }
}

fn webhook_auth_advisory(
    ctx: &MandatoryMonitoringRuntimeContext,
) -> Option<PolicyReadinessAdvisory> {
    if ctx.webhook_auth_configured {
        return None;
    }
    let affected_controls = vec_s(&ALERT_INTAKE_CONTROLS);
    if ctx.live_observer_connected && !ctx.webhook_entra_auth_available {
        let polling_covers = ctx
            .activity_log_direct
            .as_ref()
            .is_some_and(ActivityLogDirectReadStatus::all_ok);
        let (severity, impact_en, impact_ko) = if polling_covers {
            (
                ReadinessAdvisorySeverity::Warning,
                " Findings are still produced by polling the Activity Log directly, only later than a pushed alert.",
                " Activity Log 직접 조회로 탐지는 계속되지만 푸시 알림보다 늦게 발송됩니다.",
            )
        } else {
            (ReadinessAdvisorySeverity::Blocker, "", "")
        };
        return Some(PolicyReadinessAdvisory {
            code: s("webhook_auth_not_configured"),
            severity,
            category: s("durability_security"),
            policy_key: s("FDAI_MANDATORY_WEBHOOK_TOKEN"),
            auto_detectable: true,
            affected_controls,
            summary_en: format!("Neither FDAI_MANDATORY_WEBHOOK_TOKEN nor Entra OperatorAuthenticator JWT is configured; Azure Monitor webhook POSTs will fail with HTTP 503 auth_unavailable.{impact_en}"),
            summary_ko: format!("FDAI_MANDATORY_WEBHOOK_TOKEN과 Entra JWT 인증(OperatorAuthenticator)이 모두 미설정 상태입니다. Azure Monitor 웹훅 요청이 HTTP 503으로 모두 거부됩니다.{impact_ko}"),
            remediation_en: s("Set FDAI_MANDATORY_WEBHOOK_TOKEN (via Key Vault secret in infra/services/core-control-plane + ?code=<secret> on HTTPS Action Group URI) or configure Entra JWT OperatorAuthenticator + mandatory_webhook_aad_object_id."),
            remediation_ko: s("infra/services/core-control-plane에 FDAI_MANDATORY_WEBHOOK_TOKEN(?code=<시크릿> HTTPS URI) 또는 Entra JWT 인증 + mandatory_webhook_aad_object_id를 구성하세요."),
        });
    }
    Some(if ctx.webhook_entra_auth_available {
        PolicyReadinessAdvisory {
            code: s("webhook_entra_aad_auth_only"),
            severity: ReadinessAdvisorySeverity::Info,
            category: s("durability_security"),
            policy_key: s("mandatory_webhook_aad_object_id"),
            auto_detectable: true,
            affected_controls,
            summary_en: s("FDAI_MANDATORY_WEBHOOK_TOKEN is unset and webhook ingress relies on Entra aad_auth Bearer JWT; verify mandatory_webhook_aad_object_id is configured on Action Groups."),
            summary_ko: s("공유 웹훅 토큰 대신 Entra aad_auth Bearer JWT 인증으로 동작 중입니다. Action Group에 mandatory_webhook_aad_object_id가 설정되어 있는지 확인하세요."),
            remediation_en: s("Verify mandatory_webhook_aad_object_id, mandatory_webhook_aad_identifier_uri, and mandatory_webhook_aad_tenant_id on Azure Monitor Action Groups."),
            remediation_ko: s("Azure Monitor Action Group의 aad_auth 설정(object_id, identifier_uri, tenant_id)을 확인하세요."),
        }
    } else {
        PolicyReadinessAdvisory {
            code: s("webhook_auth_not_configured"),
            severity: ReadinessAdvisorySeverity::Warning,
            category: s("durability_security"),
            policy_key: s("FDAI_MANDATORY_WEBHOOK_TOKEN"),
            auto_detectable: true,
            affected_controls,
            summary_en: s("Dedicated FDAI_MANDATORY_WEBHOOK_TOKEN is not set; Azure Monitor Action Group webhooks cannot send custom headers and must either pass ?code= with FDAI_MANDATORY_WEBHOOK_TOKEN or use Entra aad_auth Bearer JWT."),
            summary_ko: s("전용 웹훅 인증 토큰(FDAI_MANDATORY_WEBHOOK_TOKEN)이 미설정 상태입니다. Azure Monitor Action Group 웹훅은 커스텀 헤더를 지원하지 않으므로 ?code= 공유 토큰 또는 Entra aad_auth Bearer JWT 인증을 구성해야 합니다."),
            remediation_en: s("Set FDAI_MANDATORY_WEBHOOK_TOKEN (with ?code=<secret> on the HTTPS Action Group webhook URI) or configure mandatory_webhook_aad_object_id (Entra aad_auth)."),
            remediation_ko: s("FDAI_MANDATORY_WEBHOOK_TOKEN(?code=<시크릿> HTTPS URI 연동) 또는 mandatory_webhook_aad_object_id(Entra aad_auth)를 구성하세요."),
        }
    })
}

fn optional_allowlist_advisory(
    code: &str,
    policy_key: &str,
    controls: &[&str],
    summary: (&str, &str),
    remediation: (&str, &str),
) -> PolicyReadinessAdvisory {
    PolicyReadinessAdvisory {
        code: s(code),
        severity: ReadinessAdvisorySeverity::Info,
        category: s(ALLOWLIST_OPTIONAL_CATEGORY),
        policy_key: s(policy_key),
        auto_detectable: true,
        affected_controls: vec_s(controls),
        summary_en: s(summary.0),
        summary_ko: s(summary.1),
        remediation_en: s(remediation.0),
        remediation_ko: s(remediation.1),
    }
}

/// Informational advisories for the empty allowlists of extended controls.
pub(super) fn extended_policy_advisories(
    policy: &MandatoryMonitoringPolicy,
) -> Vec<PolicyReadinessAdvisory> {
    let mut out = Vec::new();
    if policy.cicd_principals.is_empty() && !policy.normal_work_reviewed {
        out.push(optional_allowlist_advisory(
            "extended_controls_without_cicd_principals",
            "cicd_principals",
            &[
                "fdai.mon.al-23",
                "fdai.mon.al-25",
                "fdai.mon.al-26",
                "fdai.mon.al-28",
                "fdai.mon.al-29",
            ],
            (
                "No deployment identity is listed, so pipelines that change AKS, Key Vault access policies, federated credentials or runbooks, or read data keys, are reported like anyone else.",
                "배포용 ID가 등록되지 않아 배포 파이프라인이 AKS, Key Vault 접근 정책, 페더레이션 자격 증명, 런북을 바꾸거나 데이터 키를 조회해도 일반 호출자처럼 알립니다.",
            ),
            (
                "If these are normal deployments, list your deployment service principals in the policy JSON (cicd_principals).",
                "정상 배포라면 배포에 쓰는 서비스 주체를 정책 JSON에 등록하세요 (cicd_principals).",
            ),
        ));
    }
    if policy.allowed_key_callers.is_empty() && !policy.normal_work_reviewed {
        out.push(optional_allowlist_advisory(
            "data_key_lookup_without_allowed_key_callers",
            "allowed_key_callers",
            &["fdai.mon.al-29"],
            (
                "Nobody is approved to read data keys, so every key read of Cosmos DB, Redis, Service Bus, Event Hubs or a container registry outside your deployments is reported.",
                "데이터 키를 조회해도 되는 ID가 등록되지 않아 배포용 ID가 아닌 호출자의 Cosmos DB, Redis, Service Bus, Event Hubs, 컨테이너 레지스트리 키 조회를 모두 알립니다.",
            ),
            (
                "List the identities that may read these keys (allowed_key_callers), or move them to Entra ID sign-in.",
                "키를 조회해도 되는 ID를 등록하거나 (allowed_key_callers) Entra ID 인증으로 바꾸세요.",
            ),
        ));
    }
    if policy.allowed_disk_export_callers.is_empty() && !policy.normal_work_reviewed {
        out.push(optional_allowlist_advisory(
            "empty_allowed_disk_export_callers",
            "allowed_disk_export_callers",
            &["fdai.mon.al-22"],
            (
                "Nobody is approved to export disks, so every export link of a disk, snapshot or restore point is reported, even one from a backup tool.",
                "디스크를 내보내도 되는 ID가 등록되지 않아 백업 도구가 만든 것까지 디스크, 스냅샷, 복원 지점의 내보내기 링크를 모두 알립니다.",
            ),
            (
                "If a backup or migration tool exports disks on purpose, list its identity in the policy JSON (allowed_disk_export_callers).",
                "백업이나 이전 도구가 디스크를 내보내는 것이 정상이라면 그 ID를 정책 JSON에 등록하세요 (allowed_disk_export_callers).",
            ),
        ));
    }
    if policy.approved_high_cost_compute_callers.is_empty() && !policy.normal_work_reviewed {
        out.push(optional_allowlist_advisory(
            "empty_approved_high_cost_compute_callers",
            "approved_high_cost_compute_callers",
            &["fdai.mon.al-31"],
            (
                "Nobody is approved to create expensive compute, so every request for a GPU or high-cost VM, scale set or AKS node pool is reported.",
                "비싼 컴퓨팅을 만들어도 되는 ID가 등록되지 않아 GPU나 고비용 VM, 확장 집합, AKS 노드 풀 요청을 모두 알립니다.",
            ),
            (
                "List the identities that may create GPU or high-cost compute (approved_high_cost_compute_callers), or change which VM sizes count as expensive (high_cost_vm_size_prefixes).",
                "GPU나 고비용 컴퓨팅을 만들어도 되는 ID를 등록하거나 (approved_high_cost_compute_callers), 고비용으로 볼 VM 크기를 정책 JSON에서 바꾸세요 (high_cost_vm_size_prefixes).",
            ),
        ));
    }
    out
}
