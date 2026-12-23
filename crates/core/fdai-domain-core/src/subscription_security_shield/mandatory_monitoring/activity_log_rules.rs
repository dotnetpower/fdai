//! Section 1 (`fdai.mon.al-01`..`al-21`) Activity Log evaluators & Section 3 #3 (`ex-03`)
//! correlated List-Key + prior RBAC Role Assignment detector.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::super::cross_plane_correlator::{
    extract_subscription_from_arm_id, ArmActivityRecord,
};
use super::{
    contains_ci, is_kst_business_hours, is_kst_off_hours, is_new_ip_for_actor,
    MandatoryControlFinding, MandatoryEvaluationStatus, MandatoryMonitoringPolicy,
    MandatoryPriority, ONE_HOUR_MS, TEN_MINUTES_MS,
};

/// Built-in Azure Owner role definition GUID.
pub const OWNER_ROLE_DEF_GUID: &str = "8e3af657-a8ff-443c-a75c-2fe8c4bcb635";
/// Built-in Azure Contributor role definition GUID.
pub const CONTRIBUTOR_ROLE_DEF_GUID: &str = "b24988ac-6180-42a0-ab88-20f7382dd24c";

/// Enriched ARM Activity Log event carrying contextual attributes needed by the 21 rules.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MandatoryArmEvent {
    pub timestamp_ms: i64,
    pub subscription_id: String,
    pub caller: String,
    pub caller_ip: String,
    pub operation: String,
    pub resource_id: String,
    pub status: String,
    /// Optional resource region (for `al-08` AOAI/Cognitive creation).
    #[serde(default)]
    pub location: String,
    /// Optional role definition GUID or role name (for `al-06`).
    #[serde(default)]
    pub role_definition: String,
    /// Optional prior App Service state such as `Stopped` (for `al-05`).
    #[serde(default)]
    pub site_state_before: String,
    /// True when the write created a brand-new resource (for `al-09`, `al-10`).
    #[serde(default)]
    pub is_new_resource: bool,
    /// Optional Defender pricing tier written by `pricings/write` (for `al-17`).
    #[serde(default)]
    pub pricing_tier: String,
    /// Optional `allow` boolean written by `basicPublishingCredentialsPolicies/write` (for `al-18`).
    #[serde(default)]
    pub allow_basic_auth: Option<bool>,
    /// Optional AOAI model name written by `deployments/write` (for `al-20`).
    #[serde(default)]
    pub deployment_model: String,
    /// Optional AOAI deployment capacity (TPM/PTU) (for `al-20`).
    #[serde(default)]
    pub deployment_capacity: Option<u64>,
    /// Optional NSG source address prefix (`*`, `Any`, `Internet`, `0.0.0.0/0`) and access (`Allow`).
    #[serde(default)]
    pub nsg_source_prefix: String,
    #[serde(default)]
    pub nsg_access: String,
    /// Optional SQL firewall start/end IPv4 range (`0.0.0.0` .. `255.255.255.255`).
    #[serde(default)]
    pub sql_fw_start_ip: String,
    #[serde(default)]
    pub sql_fw_end_ip: String,
}

impl From<&ArmActivityRecord> for MandatoryArmEvent {
    fn from(r: &ArmActivityRecord) -> Self {
        Self {
            timestamp_ms: r.timestamp_ms,
            subscription_id: r.subscription_id.clone(),
            caller: r.caller.clone(),
            caller_ip: r.caller_ip.clone(),
            operation: r.operation.clone(),
            resource_id: r.resource_id.clone(),
            status: r.status.clone(),
            ..Self::default()
        }
    }
}

fn is_failed_status(status: &str) -> bool {
    let s = status.trim().to_ascii_lowercase();
    s == "failed" || s == "failure" || s == "denied"
}

fn resolve_sub(ev: &MandatoryArmEvent) -> String {
    if !ev.subscription_id.trim().is_empty() {
        ev.subscription_id.trim().to_string()
    } else {
        extract_subscription_from_arm_id(&ev.resource_id)
    }
}

#[allow(clippy::too_many_arguments)]
fn push_violation(
    out: &mut Vec<MandatoryControlFinding>,
    control_id: &str,
    priority: MandatoryPriority,
    direct_sms: bool,
    ev: &MandatoryArmEvent,
    title_en: String,
    title_ko: String,
    evidence: Vec<String>,
) {
    out.push(MandatoryControlFinding {
        control_id: control_id.to_string(),
        priority,
        severity: priority.to_attack_path_severity(),
        channel: priority.default_channel(),
        direct_azure_alert_sms: direct_sms,
        status: MandatoryEvaluationStatus::Violated,
        actor: ev.caller.clone(),
        source_ip: ev.caller_ip.clone(),
        target_resource: ev.resource_id.clone(),
        subscription_id: resolve_sub(ev),
        event_time_ms: ev.timestamp_ms,
        title_en,
        title_ko,
        evidence,
        governance_proposal_hint: None,
    });
}

fn is_internet_open_nsg(prefix: &str, access: &str) -> bool {
    let p = prefix.trim().to_ascii_lowercase();
    let acc = access.trim().to_ascii_lowercase();
    let access_allow = acc.is_empty() || acc == "allow";
    access_allow
        && matches!(
            p.as_str(),
            "*" | "any" | "internet" | "0.0.0.0/0" | "::/0"
        )
}

pub(crate) fn is_internet_open_sql_fw(start_ip: &str, end_ip: &str) -> bool {
    let s = start_ip.trim();
    let e = end_ip.trim();
    if s.is_empty() && e.is_empty() {
        return false;
    }
    // 0.0.0.0 - 0.0.0.0 (Allow Azure services) or 0.0.0.0 - 255.255.255.255 (Allow all internet)
    s == "0.0.0.0" && (e == "255.255.255.255" || e == "0.0.0.0" || e.is_empty())
}

fn extract_slot_name(resource_id: &str) -> Option<&str> {
    let lower = resource_id.to_ascii_lowercase();
    let marker = "/slots/";
    let idx = lower.find(marker)?;
    let tail = &resource_id[idx + marker.len()..];
    let name = tail.split('/').next().unwrap_or("").trim();
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

fn is_owner_or_contributor(role_def: &str) -> bool {
    let r = role_def.trim().to_ascii_lowercase();
    r.contains(OWNER_ROLE_DEF_GUID)
        || r.contains(CONTRIBUTOR_ROLE_DEF_GUID)
        || r == "owner"
        || r == "contributor"
        || r.contains("소유자")
        || r.contains("기여자")
}

fn count_events_in_window(timestamps: &[i64], ts: i64, window_ms: i64) -> usize {
    timestamps
        .iter()
        .filter(|&&t| t <= ts && ts.saturating_sub(t) <= window_ms)
        .count()
}

/// Evaluates Section 1 (`al-01`..`al-21`) and Section 3 #3 (`ex-03`).
pub fn evaluate_mandatory_activity_log_rules(
    events: &[MandatoryArmEvent],
    policy: &MandatoryMonitoringPolicy,
    out: &mut Vec<MandatoryControlFinding>,
) {
    // Pre-index rolling timestamps for 10m repetition and 60m prior RBAC role assignment correlation.
    let mut config_list_ts: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    let mut func_listkeys_ts: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    let mut aoai_keys_ts: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    let mut any_listkeys_ts: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    let mut rbac_write_ts: BTreeMap<String, Vec<i64>> = BTreeMap::new();

    for ev in events {
        if is_failed_status(&ev.status) {
            continue;
        }
        let op = ev.operation.trim().to_ascii_lowercase();
        let actor_key = ev.caller.trim().to_ascii_lowercase();
        if op.contains("microsoft.web/sites/config/list/action") {
            config_list_ts.entry(actor_key.clone()).or_default().push(ev.timestamp_ms);
        }
        if op.contains("microsoft.web/sites/host/listkeys/action")
            || op.contains("microsoft.web/sites/host/default/listkeys/action")
        {
            func_listkeys_ts.entry(actor_key.clone()).or_default().push(ev.timestamp_ms);
            any_listkeys_ts.entry(actor_key.clone()).or_default().push(ev.timestamp_ms);
        }
        if op.contains("microsoft.cognitiveservices/accounts/listkeys")
            || op.contains("microsoft.cognitiveservices/accounts/regeneratekey")
        {
            aoai_keys_ts.entry(actor_key.clone()).or_default().push(ev.timestamp_ms);
            any_listkeys_ts.entry(actor_key.clone()).or_default().push(ev.timestamp_ms);
        }
        if op.contains("microsoft.storage/storageaccounts/listkeys")
            || op.contains("microsoft.web/sites/listpublishingcredentials/action")
        {
            any_listkeys_ts.entry(actor_key.clone()).or_default().push(ev.timestamp_ms);
        }
        if op.contains("microsoft.authorization/roleassignments/write") {
            rbac_write_ts.entry(actor_key).or_default().push(ev.timestamp_ms);
        }
    }

    for ev in events {
        if is_failed_status(&ev.status) {
            continue;
        }
        let op = ev.operation.trim().to_ascii_lowercase();
        let actor_key = ev.caller.trim().to_ascii_lowercase();
        let is_ci = contains_ci(&policy.cicd_principals, &ev.caller);
        let is_allowed_key = is_ci || contains_ci(&policy.allowed_key_callers, &ev.caller);
        let new_ip = is_new_ip_for_actor(policy, &ev.caller, &ev.caller_ip);

        // AL-01: Microsoft.Web/sites/publishxml/action (non-CI/CD caller)
        if op.contains("microsoft.web/sites/publishxml/action") && !is_ci {
            push_violation(
                out,
                "fdai.mon.al-01",
                MandatoryPriority::High,
                false,
                ev,
                String::from("App Service publish profile downloaded by non-CI/CD principal"),
                String::from("배포 파이프라인 외 호출자가 App Service 게시 프로필(publishxml)을 다운로드했습니다."),
                vec![format!("op={}", ev.operation), format!("caller={}", ev.caller)],
            );
        }

        // AL-02: Microsoft.Web/sites/listpublishingcredentials/action (non-allowed caller)
        if op.contains("microsoft.web/sites/listpublishingcredentials/action") && !is_allowed_key {
            push_violation(
                out,
                "fdai.mon.al-02",
                MandatoryPriority::High,
                false,
                ev,
                String::from("App Service publishing credentials listed by non-allowed caller"),
                String::from("허용 호출자 외 주체가 게시 자격 증명(listpublishingcredentials)을 조회했습니다."),
                vec![format!("op={}", ev.operation), format!("caller={}", ev.caller)],
            );
        }

        // AL-03: Microsoft.Web/sites/config/list/action (non-allowed caller or repeated calls)
        if op.contains("microsoft.web/sites/config/list/action") {
            let count_10m = config_list_ts
                .get(&actor_key)
                .map_or(1, |v| count_events_in_window(v, ev.timestamp_ms, TEN_MINUTES_MS));
            let repeated = count_10m >= policy.repeat_call_threshold_10m;
            if !is_allowed_key || repeated {
                push_violation(
                    out,
                    "fdai.mon.al-03",
                    MandatoryPriority::Medium,
                    false,
                    ev,
                    format!("App Service config/settings listed (non_allowed={}, count_10m={count_10m})", !is_allowed_key),
                    format!("앱 구성·설정 조회(config/list) 탐지 (비허용호출자={}, 10분내호출={count_10m}회).", !is_allowed_key),
                    vec![format!("count_10m={count_10m}"), format!("non_allowed={}", !is_allowed_key)],
                );
            }
        }

        // AL-04: Microsoft.Web/sites/host/listkeys/action (non-allowed, new IP, 10m repeat)
        if op.contains("microsoft.web/sites/host/listkeys/action")
            || op.contains("microsoft.web/sites/host/default/listkeys/action")
        {
            let count_10m = func_listkeys_ts
                .get(&actor_key)
                .map_or(1, |v| count_events_in_window(v, ev.timestamp_ms, TEN_MINUTES_MS));
            let repeated = count_10m >= policy.repeat_call_threshold_10m;
            if !is_allowed_key || new_ip || repeated {
                push_violation(
                    out,
                    "fdai.mon.al-04",
                    MandatoryPriority::High,
                    false,
                    ev,
                    format!("Function host keys listed (non_allowed={}, new_ip={new_ip}, count_10m={count_10m})", !is_allowed_key),
                    format!("Function 호스트 키 조회 탐지 (비허용={}, 새IP={new_ip}, 10분내={count_10m}회).", !is_allowed_key),
                    vec![format!("new_ip={new_ip}"), format!("count_10m={count_10m}")],
                );
            }
        }

        // AL-05: Microsoft.Web/sites/start/action (Stopped app start or off-hours 00~06 KST)
        if op.contains("microsoft.web/sites/start/action") {
            let was_stopped = ev.site_state_before.trim().eq_ignore_ascii_case("stopped");
            let off_hours = is_kst_off_hours(ev.timestamp_ms, policy);
            if was_stopped || off_hours {
                push_violation(
                    out,
                    "fdai.mon.al-05",
                    MandatoryPriority::Medium,
                    false,
                    ev,
                    format!("App Service started (was_stopped={was_stopped}, kst_off_hours={off_hours})"),
                    format!("앱 시작(sites/start) 탐지 (Stopped앱={was_stopped}, 심야00~06KST={off_hours})."),
                    vec![
                        format!("site_state_before={}", ev.site_state_before),
                        format!("kst_off_hours={off_hours}"),
                    ],
                );
            }
        }

        // AL-06: Microsoft.Authorization/roleAssignments/write (Owner/Contributor or outside allowed caller business hours)
        if op.contains("microsoft.authorization/roleassignments/write") {
            let privileged = is_owner_or_contributor(&ev.role_definition);
            let allowed_rbac = contains_ci(&policy.allowed_rbac_callers, &ev.caller)
                && is_kst_business_hours(ev.timestamp_ms, policy);
            if privileged || !allowed_rbac {
                push_violation(
                    out,
                    "fdai.mon.al-06",
                    MandatoryPriority::High,
                    false,
                    ev,
                    format!("RBAC role assignment written (privileged_role={privileged}, allowed_business_caller={allowed_rbac})"),
                    format!("역할 할당 변경 탐지 (소유자·기여자={privileged}, 주간허용호출자={allowed_rbac})."),
                    vec![
                        format!("role={}", ev.role_definition),
                        format!("allowed_business_caller={allowed_rbac}"),
                    ],
                );
            }
        }

        // AL-07: Microsoft.Compute/virtualMachines/runCommand/action (Immediate)
        if op.contains("microsoft.compute/virtualmachines/runcommand/action") {
            push_violation(
                out,
                "fdai.mon.al-07",
                MandatoryPriority::High,
                true,
                ev,
                String::from("VM Run Command executed (immediate high-priority alert)"),
                String::from("VM 원격 실행(runCommand/action)이 발생 즉시 탐지되었습니다."),
                vec![format!("op={}", ev.operation)],
            );
        }

        // AL-08: Microsoft.CognitiveServices/accounts/write (Unapproved subscription or region)
        if op.contains("microsoft.cognitiveServices/accounts/write")
            || op.contains("microsoft.cognitiveservices/accounts/write")
        {
            let sub = resolve_sub(ev);
            let sub_ok = !policy.approved_ai_subscriptions.is_empty()
                && contains_ci(&policy.approved_ai_subscriptions, &sub);
            let region_ok = !policy.approved_ai_regions.is_empty()
                && !ev.location.trim().is_empty()
                && contains_ci(&policy.approved_ai_regions, &ev.location);
            if !sub_ok || !region_ok {
                push_violation(
                    out,
                    "fdai.mon.al-08",
                    MandatoryPriority::High,
                    false,
                    ev,
                    format!("New AOAI/Cognitive Services created in unapproved subscription/region (sub_ok={sub_ok}, region_ok={region_ok})"),
                    format!("미승인 구독·리전에 신규 AOAI·Cognitive Services 계정이 생성되었습니다 (구독승인={sub_ok}, 리전승인={region_ok})."),
                    vec![format!("sub={sub}"), format!("location={}", ev.location)],
                );
            }
        }

        // AL-09: Microsoft.Web/sites/write, sites/slots/write (New creation, restore-* slot)
        if op.contains("microsoft.web/sites/slots/write") || op.contains("microsoft.web/sites/write") {
            let slot_name = extract_slot_name(&ev.resource_id).unwrap_or("");
            let is_restore_slot = slot_name.to_ascii_lowercase().starts_with("restore-");
            if ev.is_new_resource || is_restore_slot {
                push_violation(
                    out,
                    "fdai.mon.al-09",
                    if is_restore_slot && !is_ci {
                        MandatoryPriority::High
                    } else {
                        MandatoryPriority::Medium
                    },
                    false,
                    ev,
                    format!("New App Service or deployment slot created (is_new={}, slot={slot_name})", ev.is_new_resource),
                    format!("신규 App Service 또는 배포 슬롯 생성 탐지 (신규={}, 슬롯={slot_name}).", ev.is_new_resource),
                    vec![format!("slot={slot_name}"), format!("is_restore_slot={is_restore_slot}")],
                );
            }
        }

        // AL-10: Network exposure change (NSG rules, SQL firewall rules, Public IP write)
        if op.contains("networksecuritygroups/securityrules/write")
            || op.contains("networksecuritygroups/write")
        {
            if is_internet_open_nsg(&ev.nsg_source_prefix, &ev.nsg_access) {
                push_violation(
                    out,
                    "fdai.mon.al-10",
                    MandatoryPriority::High,
                    false,
                    ev,
                    format!("Internet-exposed NSG allow rule written (source={})", ev.nsg_source_prefix),
                    format!("인터넷 허용 NSG 규칙이 추가/변경되었습니다 (source={}).", ev.nsg_source_prefix),
                    vec![format!("source={}", ev.nsg_source_prefix), format!("access={}", ev.nsg_access)],
                );
            }
        } else if op.contains("firewallrules/write") {
            if is_internet_open_sql_fw(&ev.sql_fw_start_ip, &ev.sql_fw_end_ip) {
                push_violation(
                    out,
                    "fdai.mon.al-10",
                    MandatoryPriority::High,
                    false,
                    ev,
                    format!("Internet-exposed SQL firewall rule written ({}..{})", ev.sql_fw_start_ip, ev.sql_fw_end_ip),
                    format!("인터넷 허용 SQL 방화벽 규칙이 추가되었습니다 ({}..{}).", ev.sql_fw_start_ip, ev.sql_fw_end_ip),
                    vec![format!("range={}..{}", ev.sql_fw_start_ip, ev.sql_fw_end_ip)],
                );
            }
        } else if op.contains("microsoft.network/publicipaddresses/write") {
            push_violation(
                out,
                "fdai.mon.al-10",
                MandatoryPriority::High,
                false,
                ev,
                String::from("Public IP address created or modified"),
                String::from("신규 Public IP 생성·변경이 탐지되었습니다."),
                vec![format!("op={}", ev.operation), format!("is_new={}", ev.is_new_resource)],
            );
        }

        // AL-11: Microsoft.Compute/virtualMachines/runCommands/write (Immediate)
        if op.contains("microsoft.compute/virtualmachines/runcommands/write") {
            push_violation(
                out,
                "fdai.mon.al-11",
                MandatoryPriority::Medium,
                false,
                ev,
                String::from("VM Run Command resource created (immediate alert)"),
                String::from("VM Run Command 리소스 생성(runCommands/write)이 발생 즉시 탐지되었습니다."),
                vec![format!("op={}", ev.operation)],
            );
        }

        // AL-12: Microsoft.Authorization/elevateAccess/action (Immediate)
        if op.contains("microsoft.authorization/elevateaccess/action") {
            push_violation(
                out,
                "fdai.mon.al-12",
                MandatoryPriority::High,
                true,
                ev,
                String::from("Global Admin root privilege elevation (elevateAccess) invoked"),
                String::from("권한 상승(elevateAccess/action)이 발생 즉시 탐지되었습니다."),
                vec![format!("op={}", ev.operation)],
            );
        }

        // AL-13: Microsoft.Authorization/roleDefinitions/write (Immediate)
        if op.contains("microsoft.authorization/roledefinitions/write") {
            push_violation(
                out,
                "fdai.mon.al-13",
                MandatoryPriority::Medium,
                false,
                ev,
                String::from("Custom RBAC role definition created or modified"),
                String::from("사용자 지정 역할 변경(roleDefinitions/write)이 발생 즉시 탐지되었습니다."),
                vec![format!("op={}", ev.operation)],
            );
        }

        // AL-14: Microsoft.Insights/diagnosticSettings/delete (Immediate - defense evasion)
        if op.contains("microsoft.insights/diagnosticsettings/delete") {
            push_violation(
                out,
                "fdai.mon.al-14",
                MandatoryPriority::High,
                true,
                ev,
                String::from("Diagnostic settings deleted (potential defense evasion)"),
                String::from("진단 설정 삭제(diagnosticSettings/delete) — 탐지 회피 시도가 발생 즉시 탐지되었습니다."),
                vec![format!("op={}", ev.operation)],
            );
        }

        // AL-15: Microsoft.Authorization/policyAssignments/delete (Immediate)
        if op.contains("microsoft.authorization/policyassignments/delete") {
            push_violation(
                out,
                "fdai.mon.al-15",
                MandatoryPriority::High,
                true,
                ev,
                String::from("Azure Policy assignment deleted"),
                String::from("정책 할당 삭제(policyAssignments/delete)가 발생 즉시 탐지되었습니다."),
                vec![format!("op={}", ev.operation)],
            );
        }

        // AL-16: Microsoft.Authorization/locks/delete (Immediate)
        if op.contains("microsoft.authorization/locks/delete") {
            push_violation(
                out,
                "fdai.mon.al-16",
                MandatoryPriority::Medium,
                false,
                ev,
                String::from("Azure resource lock deleted"),
                String::from("리소스 잠금 삭제(locks/delete)가 발생 즉시 탐지되었습니다."),
                vec![format!("op={}", ev.operation)],
            );
        }

        // AL-17: Microsoft.Security/pricings/write (Free tier downgrade)
        if op.contains("microsoft.security/pricings/write")
            && (ev.pricing_tier.trim().eq_ignore_ascii_case("free") || ev.pricing_tier.trim().is_empty())
        {
            push_violation(
                out,
                "fdai.mon.al-17",
                MandatoryPriority::High,
                true,
                ev,
                format!("Defender for Cloud pricing changed to `{}`", ev.pricing_tier),
                format!("Defender for Cloud 플랜이 Free(또는 미확인 티어 `{}`)로 변경되었습니다.", ev.pricing_tier),
                vec![format!("pricing_tier={}", ev.pricing_tier)],
            );
        }

        // AL-18: Microsoft.Web/sites/basicPublishingCredentialsPolicies/write (allow=true)
        if op.contains("microsoft.web/sites/basicpublishingcredentialspolicies/write")
            && ev.allow_basic_auth.unwrap_or(true)
        {
            push_violation(
                out,
                "fdai.mon.al-18",
                MandatoryPriority::High,
                true,
                ev,
                String::from("App Service SCM/FTP Basic Auth switched to allow=true"),
                String::from("App Service SCM·FTP Basic Auth가 allow=true로 전환되었습니다."),
                vec![format!("allow={:?}", ev.allow_basic_auth)],
            );
        }

        // AL-19: Microsoft.CognitiveServices/accounts/listKeys & regenerateKey/action
        if op.contains("microsoft.cognitiveservices/accounts/listkeys")
            || op.contains("microsoft.cognitiveservices/accounts/regeneratekey")
        {
            let count_10m = aoai_keys_ts
                .get(&actor_key)
                .map_or(1, |v| count_events_in_window(v, ev.timestamp_ms, TEN_MINUTES_MS));
            let repeated = count_10m >= policy.repeat_call_threshold_10m;
            if !is_allowed_key || new_ip || repeated {
                push_violation(
                    out,
                    "fdai.mon.al-19",
                    MandatoryPriority::High,
                    false,
                    ev,
                    format!("AOAI key listed/regenerated (non_allowed={}, new_ip={new_ip}, count_10m={count_10m})", !is_allowed_key),
                    format!("AOAI 키 조회·재발급 탐지 (비허용={}, 새IP={new_ip}, 10분내={count_10m}회).", !is_allowed_key),
                    vec![format!("op={}", ev.operation), format!("new_ip={new_ip}"), format!("count_10m={count_10m}")],
                );
            }
        }

        // AL-20: Microsoft.CognitiveServices/accounts/deployments/write (unapproved model/capacity)
        if op.contains("microsoft.cognitiveservices/accounts/deployments/write") {
            let model_lc = ev.deployment_model.trim().to_ascii_lowercase();
            let cap = ev.deployment_capacity.unwrap_or(0);
            let approved = if model_lc.is_empty() {
                false
            } else if let Some(&max_cap) = policy.approved_aoai_model_max_capacity.get(&model_lc) {
                cap <= max_cap
            } else {
                false
            };
            if !approved {
                push_violation(
                    out,
                    "fdai.mon.al-20",
                    MandatoryPriority::High,
                    false,
                    ev,
                    format!("Unapproved AOAI model or capacity deployed (model=`{}`, capacity={cap})", ev.deployment_model),
                    format!("승인 없는 AOAI 모델·용량 배포가 탐지되었습니다 (모델=`{}`, 용량={cap}).", ev.deployment_model),
                    vec![format!("model={}", ev.deployment_model), format!("capacity={cap}")],
                );
            }
        }

        // AL-21: Microsoft.Storage/storageAccounts/listKeys/action (non-allowed caller)
        if op.contains("microsoft.storage/storageaccounts/listkeys") && !is_allowed_key {
            push_violation(
                out,
                "fdai.mon.al-21",
                MandatoryPriority::Medium,
                false,
                ev,
                String::from("Storage account keys listed by non-allowed caller"),
                String::from("허용 호출자 외 주체가 Storage 계정 키(listKeys)를 조회했습니다."),
                vec![format!("op={}", ev.operation), format!("caller={}", ev.caller)],
            );
        }

        // EX-03: Correlated listKeys lookup (non-allowed, new IP, 10m repeat, prior RBAC role assignment within 60m)
        let is_any_key_op = op.contains("listkeys") || op.contains("listpublishingcredentials");
        if is_any_key_op {
            let count_10m = any_listkeys_ts
                .get(&actor_key)
                .map_or(1, |v| count_events_in_window(v, ev.timestamp_ms, TEN_MINUTES_MS));
            let repeated = count_10m >= policy.repeat_call_threshold_10m;
            let prior_rbac = rbac_write_ts
                .get(&actor_key)
                .is_some_and(|v| count_events_in_window(v, ev.timestamp_ms, ONE_HOUR_MS) > 0);
            if prior_rbac || (!is_allowed_key && (new_ip || repeated)) {
                push_violation(
                    out,
                    "fdai.mon.ex-03",
                    MandatoryPriority::High,
                    false,
                    ev,
                    format!(
                        "Correlated high-risk key enumeration (prior_rbac={prior_rbac}, new_ip={new_ip}, count_10m={count_10m})"
                    ),
                    format!(
                        "상관 List key 조회 이상 탐지 (직전역할할당={prior_rbac}, 새IP={new_ip}, 10분내반복={count_10m}회)."
                    ),
                    vec![
                        format!("prior_rbac_60m={prior_rbac}"),
                        format!("new_ip={new_ip}"),
                        format!("count_10m={count_10m}"),
                    ],
                );
            }
        }
    }
}
