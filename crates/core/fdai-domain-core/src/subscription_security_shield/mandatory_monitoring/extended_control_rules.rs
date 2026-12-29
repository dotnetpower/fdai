//! Extended-tier Activity Log evaluators: `fdai.mon.al-22`..`al-32` and `ex-12`.
//!
//! Two kinds of Activity Log rule live here:
//!
//! - **Always** rules: the operation itself is the violation unless the caller is on the stated
//!   allowlist. Backup, purge, Lighthouse, WAF, and log-store deletions have no allowlist on
//!   purpose: a compromised pipeline is the main threat for them.
//! - **Conditional** rules: a write is a violation only when a whitelisted request-body scalar
//!   (`REQ_*`) says so. When the scalar is missing or has an unknown value the rule never guesses:
//!   it emits one `Abstained` finding per control so the control cannot look `Compliant`.
//!
//! `pq-02` gap (documented on purpose, no stub): the collected ARG snapshot holds no VNet peering
//! or route-table default-route evidence, so those two drifts are not evaluated yet. They need new
//! snapshot fields in the observer before a rule can be written.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::subscription_security::AttackPathSeverity;
use serde_json::Value;

use super::activity_log_rules::{
    is_failed_status, is_non_terminal_status, needs_request_body_marker, push_violation, resolve_sub,
};
use super::{
    contains_ci, MandatoryArmEvent, MandatoryControlFinding, MandatoryEvaluationStatus,
    MandatoryMonitoringPolicy, MandatoryNotificationChannel, MandatoryPriority,
    DEFAULT_MASS_DELETE_THRESHOLD_10M, DEFAULT_MIN_LOG_RETENTION_DAYS, TEN_MINUTES_MS,
};

/// Soft-delete state of a Recovery Services / Backup vault (`al-24`).
pub const REQ_SOFT_DELETE_STATE: &str = "soft_delete_state";
/// Issuer of a federated identity credential (`al-26` evidence).
pub const REQ_FEDERATED_ISSUER: &str = "federated_issuer";
/// Subject of a federated identity credential (`al-26` evidence).
pub const REQ_FEDERATED_SUBJECT: &str = "federated_subject";
/// WAF policy mode, `Prevention` or `Detection` (`al-30`).
pub const REQ_WAF_MODE: &str = "waf_mode";
/// WAF policy state, `Enabled` or `Disabled` (`al-30`).
pub const REQ_WAF_STATE: &str = "waf_state";
/// Azure Firewall policy threat intelligence mode, `Off` / `Alert` / `Deny` (`al-30`).
pub const REQ_THREAT_INTEL_MODE: &str = "threat_intel_mode";
/// VM, scale set, or AKS node pool size (`al-31`).
pub const REQ_VM_SIZE: &str = "vm_size";
/// Log Analytics workspace or table `retentionInDays` (`al-32`).
pub const REQ_RETENTION_IN_DAYS: &str = "retention_in_days";
/// Storage account `allowBlobPublicAccess` (`al-10`).
pub const REQ_ALLOW_BLOB_PUBLIC_ACCESS: &str = "allow_blob_public_access";
/// Policy assignment `enforcementMode`, `Default` or `DoNotEnforce` (`al-15`).
pub const REQ_ENFORCEMENT_MODE: &str = "enforcement_mode";
/// Set to `true` when the record carried a request body at all, so `al-10` can tell a benign write
/// from one whose body Azure left out. Only network and PaaS writes carry it.
pub const REQ_BODY_PRESENT: &str = "request_body_present";
/// Marks values read from the resource after the write because Azure recorded no request body.
pub const REQ_READ_FROM_RESOURCE: &str = "read_from_resource";
/// Digest of the whole request, for writes that are judged by more than single values.
pub const REQ_SETTINGS_DIGEST: &str = "settings_digest";
/// Set when the write left the settings as an earlier, already judged write had made them.
pub const REQ_SETTINGS_UNCHANGED: &str = "settings_unchanged";
/// Container registry `adminUserEnabled`. Collected as evidence; no rule reads it yet.
pub const REQ_ACR_ADMIN_ENABLED: &str = "acr_admin_enabled";

/// Request-body JSON pointers per whitelisted scalar, first non-empty wins. This is the only place
/// that decides which request-body values may leave the raw Activity Log record.
const REQUEST_SCALAR_POINTERS: &[(&str, &[&str])] = &[
    (
        REQ_SOFT_DELETE_STATE,
        &[
            "/properties/softDeleteFeatureState",
            "/properties/securitySettings/softDeleteSettings/softDeleteState",
            "/properties/securitySettings/softDeleteSettings/state",
        ],
    ),
    (REQ_FEDERATED_ISSUER, &["/properties/issuer"]),
    (REQ_FEDERATED_SUBJECT, &["/properties/subject"]),
    (REQ_WAF_MODE, &["/properties/policySettings/mode"]),
    (
        REQ_WAF_STATE,
        &[
            "/properties/policySettings/state",
            "/properties/policySettings/enabledState",
        ],
    ),
    (REQ_THREAT_INTEL_MODE, &["/properties/threatIntelMode"]),
    (
        REQ_VM_SIZE,
        &["/properties/hardwareProfile/vmSize", "/properties/vmSize"],
    ),
    (REQ_RETENTION_IN_DAYS, &["/properties/retentionInDays"]),
    (
        REQ_ALLOW_BLOB_PUBLIC_ACCESS,
        &["/properties/allowBlobPublicAccess"],
    ),
    (REQ_ENFORCEMENT_MODE, &["/properties/enforcementMode"]),
    (REQ_ACR_ADMIN_ENABLED, &["/properties/adminUserEnabled"]),
];

const MAX_SCALAR_LEN: usize = 256;
const MAX_EVIDENCE_SAMPLES: usize = 5;

const OP_VMSS_WRITE: &str = "microsoft.compute/virtualmachinescalesets/write";

/// Extracts the whitelisted `REQ_*` scalars from a parsed ARM request body. Everything else in the
/// body (secrets, tags, scripts) is dropped. Missing keys stay absent so rules can abstain.
#[must_use]
pub fn request_scalars_from_body(operation: &str, body: &Value) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for (key, pointers) in REQUEST_SCALAR_POINTERS {
        if let Some(v) = pointers.iter().find_map(|p| scalar_text(body.pointer(p))) {
            out.insert((*key).to_string(), v);
        }
    }
    let op = operation.trim().to_ascii_lowercase();
    if needs_request_body_marker(&op) && body.as_object().is_some_and(|o| !o.is_empty()) {
        out.insert(String::from(REQ_BODY_PRESENT), String::from("true"));
    }
    // Scale sets carry the VM size in `sku.name`; elsewhere `sku.name` means something different.
    if !out.contains_key(REQ_VM_SIZE) && op_is(&op, OP_VMSS_WRITE) {
        if let Some(v) = scalar_text(body.pointer("/sku/name")) {
            out.insert(String::from(REQ_VM_SIZE), v);
        }
    }
    out
}

fn scalar_text(v: Option<&Value>) -> Option<String> {
    let text = match v? {
        Value::String(s) => s.trim().chars().take(MAX_SCALAR_LEN).collect::<String>(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    (!text.is_empty()).then_some(text)
}

pub(super) fn request_scalar<'a>(ev: &'a MandatoryArmEvent, key: &str) -> Option<&'a str> {
    ev.request_scalars
        .get(key)
        .map(|v| v.trim())
        .filter(|v| !v.is_empty())
}

/// Who may run an always-rule operation without a finding.
#[derive(Clone, Copy)]
enum CallerExemption {
    None,
    Cicd,
    DiskExport,
    KeyCallersAndCicd,
}

impl CallerExemption {
    fn allows(self, caller: &str, policy: &MandatoryMonitoringPolicy) -> bool {
        match self {
            Self::None => false,
            Self::Cicd => contains_ci(&policy.cicd_principals, caller),
            Self::DiskExport => contains_ci(&policy.allowed_disk_export_callers, caller),
            Self::KeyCallersAndCicd => {
                contains_ci(&policy.allowed_key_callers, caller)
                    || contains_ci(&policy.cicd_principals, caller)
            }
        }
    }
}

struct AlwaysRule {
    control_id: &'static str,
    priority: MandatoryPriority,
    exempt: CallerExemption,
    /// The native Azure alert may page Teams and SMS directly (no caller context needed).
    direct_sms: bool,
    /// Repeated denied attempts count as reconnaissance.
    recon: bool,
    operations: &'static [&'static str],
    title_en: &'static str,
    title_ko: &'static str,
}

const ALWAYS_RULES: &[AlwaysRule] = &[
    AlwaysRule {
        control_id: "fdai.mon.al-22",
        priority: MandatoryPriority::High,
        exempt: CallerExemption::DiskExport,
        direct_sms: false,
        recon: true,
        operations: &[
            "microsoft.compute/disks/begingetaccess/action",
            "microsoft.compute/snapshots/begingetaccess/action",
            "microsoft.compute/restorepointcollections/restorepoints/retrievesasuris/action",
        ],
        title_en: "Disk or snapshot export link issued by a non-approved caller",
        title_ko: "허용되지 않은 호출자가 디스크·스냅샷 외부 반출 링크를 발급했습니다",
    },
    AlwaysRule {
        control_id: "fdai.mon.al-23",
        priority: MandatoryPriority::High,
        exempt: CallerExemption::Cicd,
        direct_sms: false,
        recon: true,
        operations: &[
            "microsoft.containerservice/managedclusters/listclusteradmincredential/action",
            "microsoft.containerservice/managedclusters/accessprofiles/listcredential/action",
            "microsoft.containerservice/managedclusters/runcommand/action",
            "microsoft.containerinstance/containergroups/containers/exec/action",
        ],
        title_en: "AKS admin credential listed or remote container command run",
        title_ko: "AKS 관리자 자격 증명 조회 또는 컨테이너 원격 명령 실행이 탐지되었습니다",
    },
    AlwaysRule {
        control_id: "fdai.mon.al-24",
        priority: MandatoryPriority::High,
        exempt: CallerExemption::None,
        direct_sms: true,
        recon: true,
        operations: &[
            "microsoft.recoveryservices/vaults/delete",
            "microsoft.recoveryservices/vaults/backupfabrics/protectioncontainers/protecteditems/delete",
            "microsoft.dataprotection/backupvaults/delete",
            "microsoft.dataprotection/backupvaults/backupinstances/delete",
        ],
        title_en: "Backup vault or protected backup item deleted",
        title_ko: "백업 저장소 또는 백업 보호 항목이 삭제되었습니다",
    },
    AlwaysRule {
        control_id: "fdai.mon.al-25",
        priority: MandatoryPriority::High,
        exempt: CallerExemption::None,
        direct_sms: true,
        recon: true,
        operations: &[
            "microsoft.keyvault/vaults/delete",
            "microsoft.keyvault/locations/deletedvaults/purge/action",
            "microsoft.keyvault/managedhsms/delete",
        ],
        title_en: "Key Vault or managed HSM deleted or purged",
        title_ko: "Key Vault 또는 관리형 HSM이 삭제·영구 삭제되었습니다",
    },
    AlwaysRule {
        control_id: "fdai.mon.al-25",
        priority: MandatoryPriority::High,
        exempt: CallerExemption::Cicd,
        direct_sms: false,
        recon: true,
        operations: &["microsoft.keyvault/vaults/accesspolicies/write"],
        title_en: "Key Vault access policy changed by a non-CI/CD caller",
        title_ko: "배포 파이프라인 외 호출자가 Key Vault 접근 정책을 변경했습니다",
    },
    AlwaysRule {
        control_id: "fdai.mon.al-26",
        priority: MandatoryPriority::High,
        exempt: CallerExemption::Cicd,
        direct_sms: false,
        recon: true,
        operations: &[
            "microsoft.managedidentity/userassignedidentities/federatedidentitycredentials/write",
        ],
        title_en: "Federated credential added to a managed identity",
        title_ko: "관리 ID에 외부 연동(페더레이션) 자격 증명이 추가되었습니다",
    },
    AlwaysRule {
        control_id: "fdai.mon.al-27",
        priority: MandatoryPriority::High,
        exempt: CallerExemption::None,
        direct_sms: true,
        recon: true,
        operations: &[
            "microsoft.managedservices/registrationassignments/write",
            "microsoft.managedservices/registrationdefinitions/write",
        ],
        title_en: "Subscription management delegated to another tenant (Azure Lighthouse)",
        title_ko: "외부 테넌트에 구독 관리 권한이 위임되었습니다(Azure Lighthouse)",
    },
    AlwaysRule {
        control_id: "fdai.mon.al-28",
        priority: MandatoryPriority::Medium,
        exempt: CallerExemption::Cicd,
        direct_sms: false,
        recon: false,
        operations: &[
            "microsoft.automation/automationaccounts/runbooks/write",
            "microsoft.automation/automationaccounts/runbooks/publish/action",
            "microsoft.automation/automationaccounts/webhooks/write",
            "microsoft.resources/deploymentscripts/write",
        ],
        title_en: "Automation runbook, webhook, or deployment script changed by a non-CI/CD caller",
        title_ko: "배포 파이프라인 외 호출자가 Automation 런북·웹훅·배포 스크립트를 변경했습니다",
    },
    AlwaysRule {
        control_id: "fdai.mon.al-29",
        priority: MandatoryPriority::Medium,
        exempt: CallerExemption::KeyCallersAndCicd,
        direct_sms: false,
        recon: true,
        operations: &[
            "microsoft.documentdb/databaseaccounts/listkeys/action",
            "microsoft.documentdb/databaseaccounts/regeneratekey/action",
            "microsoft.cache/redis/listkeys/action",
            "microsoft.servicebus/namespaces/authorizationrules/listkeys/action",
            "microsoft.eventhub/namespaces/authorizationrules/listkeys/action",
            "microsoft.containerregistry/registries/listcredentials/action",
        ],
        title_en: "Data store, messaging, or registry key listed by a non-allowed caller",
        title_ko: "허용 호출자 외 주체가 데이터·메시징·레지스트리 키를 조회했습니다",
    },
    AlwaysRule {
        control_id: "fdai.mon.al-30",
        priority: MandatoryPriority::High,
        exempt: CallerExemption::None,
        direct_sms: true,
        recon: true,
        operations: &[
            "microsoft.network/applicationgatewaywebapplicationfirewallpolicies/delete",
            "microsoft.network/frontdoorwebapplicationfirewallpolicies/delete",
            "microsoft.network/azurefirewalls/delete",
            "microsoft.network/firewallpolicies/delete",
        ],
        title_en: "WAF policy, Azure Firewall, or firewall policy deleted",
        title_ko: "WAF 정책 또는 Azure Firewall·방화벽 정책이 삭제되었습니다",
    },
    AlwaysRule {
        control_id: "fdai.mon.al-32",
        priority: MandatoryPriority::High,
        exempt: CallerExemption::None,
        direct_sms: true,
        recon: true,
        operations: &[
            "microsoft.operationalinsights/workspaces/delete",
            "microsoft.operationalinsights/workspaces/purge/action",
            "microsoft.insights/datacollectionrules/delete",
            "microsoft.insights/datacollectionruleassociations/delete",
        ],
        title_en: "Log store or data collection rule deleted or purged",
        title_ko: "로그 저장소 또는 데이터 수집 규칙이 삭제·제거되었습니다",
    },
];

/// Writes that are a violation only when a request-body scalar proves it.
#[derive(Clone, Copy)]
enum ConditionalRule {
    BackupSoftDelete,
    WafPolicy,
    FirewallThreatIntel,
    HighCostCompute,
    LogRetention,
}

const CONDITIONAL_OPERATIONS: &[(&str, ConditionalRule)] = &[
    (
        "microsoft.recoveryservices/vaults/backupconfig/write",
        ConditionalRule::BackupSoftDelete,
    ),
    (
        "microsoft.recoveryservices/vaults/write",
        ConditionalRule::BackupSoftDelete,
    ),
    (
        "microsoft.dataprotection/backupvaults/write",
        ConditionalRule::BackupSoftDelete,
    ),
    (
        "microsoft.network/applicationgatewaywebapplicationfirewallpolicies/write",
        ConditionalRule::WafPolicy,
    ),
    (
        "microsoft.network/frontdoorwebapplicationfirewallpolicies/write",
        ConditionalRule::WafPolicy,
    ),
    (
        "microsoft.network/firewallpolicies/write",
        ConditionalRule::FirewallThreatIntel,
    ),
    (
        "microsoft.compute/virtualmachines/write",
        ConditionalRule::HighCostCompute,
    ),
    (OP_VMSS_WRITE, ConditionalRule::HighCostCompute),
    (
        "microsoft.containerservice/managedclusters/agentpools/write",
        ConditionalRule::HighCostCompute,
    ),
    (
        "microsoft.operationalinsights/workspaces/write",
        ConditionalRule::LogRetention,
    ),
    (
        "microsoft.operationalinsights/workspaces/tables/write",
        ConditionalRule::LogRetention,
    ),
];

enum ScalarVerdict {
    /// The request body proves the violation; holds the decisive `key=value` evidence.
    Violation(String),
    Benign,
    /// The deciding scalar is missing or has a value this rule does not know.
    Unproven(&'static str),
}

impl ConditionalRule {
    const fn control_id(self) -> &'static str {
        match self {
            Self::BackupSoftDelete => "fdai.mon.al-24",
            Self::WafPolicy | Self::FirewallThreatIntel => "fdai.mon.al-30",
            Self::HighCostCompute => "fdai.mon.al-31",
            Self::LogRetention => "fdai.mon.al-32",
        }
    }

    const fn titles(self) -> (&'static str, &'static str) {
        match self {
            Self::BackupSoftDelete => (
                "Backup vault soft delete turned off",
                "백업 저장소의 일시 삭제(soft delete) 보호가 해제되었습니다",
            ),
            Self::WafPolicy => (
                "WAF policy switched to Detection mode or disabled",
                "WAF 정책이 탐지(Detection) 모드로 바뀌었거나 비활성화되었습니다",
            ),
            Self::FirewallThreatIntel => (
                "Azure Firewall threat intelligence turned off",
                "Azure Firewall 위협 인텔리전스가 꺼졌습니다",
            ),
            Self::HighCostCompute => (
                "Unapproved GPU or high-cost compute requested",
                "승인되지 않은 GPU·고비용 컴퓨팅이 요청되었습니다",
            ),
            Self::LogRetention => (
                "Log retention shortened below the required minimum",
                "로그 보존 기간이 필수 최소 기준보다 짧게 설정되었습니다",
            ),
        }
    }

    fn judge(self, ev: &MandatoryArmEvent, policy: &MandatoryMonitoringPolicy) -> ScalarVerdict {
        match self {
            Self::BackupSoftDelete => judge_values(
                ev,
                &[(
                    REQ_SOFT_DELETE_STATE,
                    &["disabled", "off", "false"],
                    &["enabled", "on", "alwayson", "true"],
                )],
                "request_scalar_missing:soft_delete_state",
            ),
            Self::WafPolicy => judge_values(
                ev,
                &[
                    (REQ_WAF_MODE, &["detection"], &["prevention"]),
                    (REQ_WAF_STATE, &["disabled"], &["enabled"]),
                ],
                "request_scalar_missing:waf_mode,waf_state",
            ),
            Self::FirewallThreatIntel => judge_values(
                ev,
                &[(REQ_THREAT_INTEL_MODE, &["off"], &["alert", "deny"])],
                "request_scalar_missing:threat_intel_mode",
            ),
            Self::HighCostCompute => judge_vm_size(ev, policy),
            Self::LogRetention => judge_retention(ev, policy),
        }
    }
}

/// `(scalar key, violating values, benign values)`, all lowercase.
type ScalarValueRule = (
    &'static str,
    &'static [&'static str],
    &'static [&'static str],
);

fn judge_values(
    ev: &MandatoryArmEvent,
    rules: &[ScalarValueRule],
    missing_reason: &'static str,
) -> ScalarVerdict {
    let mut any_known_benign = false;
    let mut any_unknown = false;
    for (key, bad, good) in rules {
        let Some(raw) = request_scalar(ev, key) else {
            continue;
        };
        let v = raw.to_ascii_lowercase();
        if bad.contains(&v.as_str()) {
            return ScalarVerdict::Violation(format!("{key}={raw}"));
        }
        if good.contains(&v.as_str()) {
            any_known_benign = true;
        } else {
            any_unknown = true;
        }
    }
    if any_unknown {
        ScalarVerdict::Unproven("request_scalar_unrecognized")
    } else if any_known_benign {
        ScalarVerdict::Benign
    } else {
        ScalarVerdict::Unproven(missing_reason)
    }
}

fn judge_vm_size(ev: &MandatoryArmEvent, policy: &MandatoryMonitoringPolicy) -> ScalarVerdict {
    // An approved caller cannot violate this control, so a missing size is irrelevant for it.
    if contains_ci(&policy.approved_high_cost_compute_callers, &ev.caller) {
        return ScalarVerdict::Benign;
    }
    let Some(size) = request_scalar(ev, REQ_VM_SIZE) else {
        return ScalarVerdict::Unproven("request_scalar_missing:vm_size");
    };
    let size_lc = size.to_ascii_lowercase();
    if policy
        .effective_high_cost_vm_size_prefixes()
        .iter()
        .any(|p| size_lc.starts_with(p.as_str()))
    {
        ScalarVerdict::Violation(format!("{REQ_VM_SIZE}={size}"))
    } else {
        ScalarVerdict::Benign
    }
}

fn judge_retention(ev: &MandatoryArmEvent, policy: &MandatoryMonitoringPolicy) -> ScalarVerdict {
    let Some(raw) = request_scalar(ev, REQ_RETENTION_IN_DAYS) else {
        return ScalarVerdict::Unproven("request_scalar_missing:retention_in_days");
    };
    let Ok(days) = raw.parse::<i64>() else {
        return ScalarVerdict::Unproven("request_scalar_unrecognized");
    };
    let min_days = match policy.min_log_retention_days {
        0 => DEFAULT_MIN_LOG_RETENTION_DAYS,
        d => d,
    };
    // 0 and -1 mean "use the workspace / platform default", not a shortened retention.
    if days > 0 && days < i64::from(min_days) {
        ScalarVerdict::Violation(format!(
            "{REQ_RETENTION_IN_DAYS}={days} (min_log_retention_days={min_days})"
        ))
    } else {
        ScalarVerdict::Benign
    }
}

/// `true` when lowercase `op` is `name`, or `name` recorded below a parent resource provider path
/// (`<parent>/providers/<name>`), as extension resources sometimes are.
fn op_is(op: &str, name: &str) -> bool {
    op.strip_suffix(name)
        .is_some_and(|prefix| prefix.is_empty() || prefix.ends_with('/'))
}

/// Queue, topic, and event hub scoped `listKeys` (`namespaces/<child>/authorizationRules`) return
/// the same class of secret as the namespace-level operation.
fn is_messaging_child_listkeys(op: &str) -> bool {
    op.ends_with("/authorizationrules/listkeys/action")
        && (op.starts_with("microsoft.servicebus/namespaces/")
            || op.starts_with("microsoft.eventhub/namespaces/"))
}

fn always_rule_for(op: &str) -> Option<&'static AlwaysRule> {
    ALWAYS_RULES.iter().find(|r| {
        r.operations.iter().any(|name| op_is(op, name))
            || (r.control_id == "fdai.mon.al-29" && is_messaging_child_listkeys(op))
    })
}

fn conditional_rule_for(op: &str) -> Option<ConditionalRule> {
    CONDITIONAL_OPERATIONS
        .iter()
        .find(|(name, _)| op_is(op, name))
        .map(|(_, rule)| *rule)
}

/// Control credited with repeated failed or denied attempts on an extended high-risk operation.
/// Conditional writes and `al-28` authoring stay out: they fail for ordinary reasons all day.
pub(super) fn extended_failed_recon_control_id(op: &str) -> Option<&'static str> {
    always_rule_for(op)
        .filter(|r| r.recon)
        .map(|r| r.control_id)
}

pub(super) fn is_canceled_status(status: &str) -> bool {
    let s = status.trim();
    s.eq_ignore_ascii_case("canceled") || s.eq_ignore_ascii_case("cancelled")
}

/// `true` when a repeated write changed nothing that a rule judges. Automation writes the same
/// settings again and again; only the first write is news.
pub(super) fn is_unchanged_write(ev: &MandatoryArmEvent) -> bool {
    request_scalar(ev, REQ_SETTINGS_UNCHANGED).is_some()
}

/// Writes whose verdict depends only on the settings they leave behind, not on the act itself.
#[must_use]
pub fn is_settings_write(operation: &str) -> bool {
    let op = operation.trim().to_ascii_lowercase();
    is_whole_request_write(&op)
        || conditional_rule_for(&op).is_some()
        || super::activity_log_rules::needs_request_body_marker(&op)
        || op.ends_with("/basicpublishingcredentialspolicies/write")
        || op_is(&op, "microsoft.cognitiveservices/accounts/deployments/write")
        || op_is(&op, "microsoft.security/pricings/write")
}

/// Settings writes that every change of matters for, not only a change of single values.
#[must_use]
pub fn is_whole_request_write(operation: &str) -> bool {
    let op = operation.trim().to_ascii_lowercase();
    op_is(&op, "microsoft.network/networksecuritygroups/write")
        || op_is(&op, "microsoft.authorization/policyassignments/write")
        || op_is(&op, "microsoft.network/publicipaddresses/write")
        || (op.ends_with("/write") && super::activity_log_rules::is_defense_evasion_monitor_op(&op))
}

fn is_success_status(status: &str) -> bool {
    matches!(
        status.trim().to_ascii_lowercase().as_str(),
        "succeeded" | "success" | "completed" | "ok"
    )
}

/// Unproven conditional writes collapsed into one `Abstained` finding per control, so a busy
/// subscription does not produce one finding per VM or workspace update.
#[derive(Default)]
pub(super) struct UnprovenWrites<'a> {
    count: usize,
    latest: Option<&'a MandatoryArmEvent>,
    reasons: BTreeSet<&'static str>,
    resources: BTreeSet<String>,
}

impl<'a> UnprovenWrites<'a> {
    pub(super) fn record(&mut self, ev: &'a MandatoryArmEvent, reason: &'static str) {
        self.count += 1;
        self.reasons.insert(reason);
        self.resources.insert(resource_key(&ev.resource_id));
        if self.latest.is_none_or(|l| ev.timestamp_ms >= l.timestamp_ms) {
            self.latest = Some(ev);
        }
    }
}

/// Evaluates `al-22`..`al-32` and `ex-12` on enriched Activity Log events.
pub fn evaluate_extended_activity_log_rules(
    events: &[MandatoryArmEvent],
    policy: &MandatoryMonitoringPolicy,
    out: &mut Vec<MandatoryControlFinding>,
) {
    let mut unproven: BTreeMap<&'static str, UnprovenWrites<'_>> = BTreeMap::new();

    for ev in events {
        if is_non_terminal_status(&ev.status)
            || is_failed_status(&ev.status)
            || is_canceled_status(&ev.status)
        {
            continue;
        }
        if is_unchanged_write(ev) {
            continue;
        }
        let op = ev.operation.trim().to_ascii_lowercase();
        if let Some(rule) = always_rule_for(&op) {
            if !rule.exempt.allows(&ev.caller, policy) {
                push_always_violation(rule, ev, out);
            }
            continue;
        }
        let Some(rule) = conditional_rule_for(&op) else {
            continue;
        };
        match rule.judge(ev, policy) {
            ScalarVerdict::Benign => {}
            ScalarVerdict::Violation(proof) => {
                let (en, ko) = rule.titles();
                push_violation(
                    out,
                    rule.control_id(),
                    MandatoryPriority::High,
                    false,
                    ev,
                    format!("{en} ({proof})"),
                    format!("{ko} ({proof})."),
                    vec![
                        format!("op={}", ev.operation),
                        proof,
                        format!("caller={}", ev.caller),
                    ],
                );
            }
            ScalarVerdict::Unproven(reason) => {
                unproven.entry(rule.control_id()).or_default().record(ev, reason);
            }
        }
    }

    for (control_id, writes) in unproven {
        push_unproven_abstention(control_id, &writes, out);
    }
    evaluate_mass_deletion(events, policy, out);
}

fn push_always_violation(
    rule: &AlwaysRule,
    ev: &MandatoryArmEvent,
    out: &mut Vec<MandatoryControlFinding>,
) {
    let mut evidence = vec![
        format!("op={}", ev.operation),
        format!("caller={}", ev.caller),
    ];
    if rule.control_id == "fdai.mon.al-26" {
        for key in [REQ_FEDERATED_ISSUER, REQ_FEDERATED_SUBJECT] {
            if let Some(v) = request_scalar(ev, key) {
                evidence.push(format!("{key}={v}"));
            }
        }
    }
    push_violation(
        out,
        rule.control_id,
        rule.priority,
        rule.direct_sms,
        ev,
        format!("{} (`{}`)", rule.title_en, ev.operation),
        format!("{} (`{}`).", rule.title_ko, ev.operation),
        evidence,
    );
}

pub(super) fn push_unproven_abstention(
    control_id: &str,
    writes: &UnprovenWrites<'_>,
    out: &mut Vec<MandatoryControlFinding>,
) {
    let Some(ev) = writes.latest else {
        return;
    };
    let mut evidence: Vec<String> = writes
        .reasons
        .iter()
        .map(|r| format!("abstain_reason={r}"))
        .collect();
    evidence.push(format!("op={}", ev.operation));
    evidence.push(format!("unproven_writes={}", writes.count));
    evidence.push(format!(
        "sample_resources={}",
        join_samples(&writes.resources)
    ));
    out.push(abstained_finding(
        control_id,
        ev,
        format!(
            "{} write(s) could not be judged: the Activity Log record does not carry a usable request-body value",
            writes.count
        ),
        format!(
            "변경 {}건은 Activity Log 기록에 판단에 필요한 요청 본문 값이 없어 판단을 보류합니다.",
            writes.count
        ),
        evidence,
    ));
}

fn abstained_finding(
    control_id: &str,
    ev: &MandatoryArmEvent,
    title_en: String,
    title_ko: String,
    evidence: Vec<String>,
) -> MandatoryControlFinding {
    MandatoryControlFinding {
        control_id: control_id.to_string(),
        priority: MandatoryPriority::Medium,
        severity: AttackPathSeverity::Medium,
        channel: MandatoryNotificationChannel::TeamsOnly,
        direct_azure_alert_sms: false,
        status: MandatoryEvaluationStatus::Abstained,
        actor: ev.caller.clone(),
        source_ip: ev.caller_ip.clone(),
        target_resource: ev.resource_id.clone(),
        subscription_id: resolve_sub(ev),
        event_time_ms: ev.timestamp_ms,
        title_en,
        title_ko,
        evidence,
        governance_proposal_hint: None,
    }
}

fn resource_key(resource_id: &str) -> String {
    resource_id
        .trim()
        .trim_end_matches('/')
        .to_ascii_lowercase()
}

fn join_samples<S: AsRef<str>>(items: &BTreeSet<S>) -> String {
    let mut text = items
        .iter()
        .take(MAX_EVIDENCE_SAMPLES)
        .map(AsRef::as_ref)
        .collect::<Vec<&str>>()
        .join(",");
    if items.len() > MAX_EVIDENCE_SAMPLES {
        text.push_str(&format!(" (+{})", items.len() - MAX_EVIDENCE_SAMPLES));
    }
    text
}

/// `ex-12`: one caller deletes at least `mass_delete_threshold_10m` distinct resources within any
/// rolling 10 minutes (both edges inclusive). Only terminal success counts. The finding describes
/// the most recent qualifying window, so an ongoing burst keeps its newest event as `event_time_ms`.
fn evaluate_mass_deletion(
    events: &[MandatoryArmEvent],
    policy: &MandatoryMonitoringPolicy,
    out: &mut Vec<MandatoryControlFinding>,
) {
    let threshold = match policy.mass_delete_threshold_10m {
        0 => DEFAULT_MASS_DELETE_THRESHOLD_10M,
        n => n,
    };
    let mut by_caller: BTreeMap<String, Vec<(&MandatoryArmEvent, String)>> = BTreeMap::new();
    // Deletes without a caller, a resource, or a clear outcome cannot be attributed or counted.
    let mut unusable: Vec<(&MandatoryArmEvent, String)> = Vec::new();
    for (idx, ev) in events.iter().enumerate() {
        if !ev
            .operation
            .trim()
            .to_ascii_lowercase()
            .ends_with("/delete")
            || is_non_terminal_status(&ev.status)
            || is_failed_status(&ev.status)
            || is_canceled_status(&ev.status)
        {
            continue;
        }
        let caller = ev.caller.trim().to_ascii_lowercase();
        let resource = resource_key(&ev.resource_id);
        if caller.is_empty() || resource.is_empty() || !is_success_status(&ev.status) {
            let key = if resource.is_empty() {
                format!("unknown-{idx}")
            } else {
                resource
            };
            unusable.push((ev, key));
        } else {
            by_caller.entry(caller).or_default().push((ev, resource));
        }
    }

    for deletes in by_caller.values_mut() {
        let Some(burst) = latest_burst(deletes, threshold) else {
            continue;
        };
        let ev = burst.last;
        let count = burst.resources.len();
        push_violation(
            out,
            "fdai.mon.ex-12",
            MandatoryPriority::High,
            false,
            ev,
            format!("One caller deleted {count} distinct resources within 10 minutes"),
            format!("한 호출자가 10분 안에 서로 다른 리소스 {count}개를 삭제했습니다."),
            vec![
                format!("caller={}", ev.caller),
                format!("distinct_deletes_10m={count}"),
                format!("mass_delete_threshold_10m={threshold}"),
                format!("window_start_ms={}", burst.start_ms),
                format!("sample_resources={}", join_samples(&burst.resources)),
            ],
        );
    }

    if let Some(burst) = latest_burst(&mut unusable, threshold) {
        out.push(abstained_finding(
            "fdai.mon.ex-12",
            burst.last,
            format!(
                "{} deletions within 10 minutes lack a caller, resource, or final status and cannot be attributed",
                burst.resources.len()
            ),
            format!(
                "10분 안에 발생한 삭제 {}건에 호출자·리소스·최종 상태 정보가 없어 판단을 보류합니다.",
                burst.resources.len()
            ),
            vec![
                String::from("abstain_reason=delete_attribution_missing"),
                format!("unattributed_deletes_10m={}", burst.resources.len()),
            ],
        ));
    }
}

struct DeleteBurst<'a> {
    last: &'a MandatoryArmEvent,
    start_ms: i64,
    resources: BTreeSet<String>,
}

/// Newest rolling 10-minute window holding at least `threshold` distinct resources.
fn latest_burst<'a>(
    deletes: &mut [(&'a MandatoryArmEvent, String)],
    threshold: usize,
) -> Option<DeleteBurst<'a>> {
    deletes.sort_by(|a, b| (a.0.timestamp_ms, &a.1).cmp(&(b.0.timestamp_ms, &b.1)));
    let mut in_window: BTreeMap<&str, usize> = BTreeMap::new();
    let mut start = 0_usize;
    let mut best: Option<(usize, usize)> = None;
    for end in 0..deletes.len() {
        *in_window.entry(deletes[end].1.as_str()).or_insert(0) += 1;
        while deletes[end]
            .0
            .timestamp_ms
            .saturating_sub(deletes[start].0.timestamp_ms)
            > TEN_MINUTES_MS
        {
            let key = deletes[start].1.as_str();
            if let Some(n) = in_window.get_mut(key) {
                *n -= 1;
                if *n == 0 {
                    in_window.remove(key);
                }
            }
            start += 1;
        }
        if in_window.len() >= threshold {
            best = Some((start, end));
        }
    }
    let (start, end) = best?;
    Some(DeleteBurst {
        last: deletes[end].0,
        start_ms: deletes[start].0.timestamp_ms,
        resources: deletes[start..=end]
            .iter()
            .map(|(_, r)| r.clone())
            .collect(),
    })
}
