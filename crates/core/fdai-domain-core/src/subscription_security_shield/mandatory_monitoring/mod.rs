//! Pure-Rust, zero-I/O Mandatory 35-Control Monitoring Engine (`fdai.mon.al-01`..`ex-11`).
//!
//! Deterministic-first (T0) evaluator covering all 35 mandatory FDAI monitoring controls:
//! - Section 1 (`al-01`..`al-21`): 21 Azure Activity Log controls
//! - Section 2 (`pq-01`..`pq-03`): 3 Periodic execution & query controls
//! - Section 3 (`ex-01`..`ex-11`): 11 Identity, network, cost, and Defender controls
//!
//! Customer-agnostic: all allowlists, approved regions/subscriptions/models/capacities,
//! KST business/off-hours boundaries, and dynamic thresholds are injected via
//! `MandatoryMonitoringPolicy`.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::subscription_security::AttackPathSeverity;
use serde::{Deserialize, Serialize};

pub mod activity_log_rules;
pub mod cost_containment_runbook;
pub mod periodic_and_extended_rules;
#[cfg(test)]
mod tests;

pub use activity_log_rules::{
    evaluate_mandatory_activity_log_rules, MandatoryArmEvent, CONTRIBUTOR_ROLE_DEF_GUID,
    OWNER_ROLE_DEF_GUID,
};
pub use cost_containment_runbook::{
    evaluate_cost_containment_gate, CostContainmentActionKind, CostContainmentAuthorization,
    CostContainmentGateDecision, CostContainmentProposal, CostContainmentSevenSafeguards,
    GovernedRunbookDispatchPayload, MAX_COST_CONTAINMENT_BLAST_RADIUS,
};
pub use periodic_and_extended_rules::{
    evaluate_extended_controls, evaluate_periodic_controls, is_suspicious_i5_filename,
    AoaiUsageWindowSample, AppDeploymentEvent, AppServiceConfigDriftSample,
    AppServiceTrafficSample, CostUsageSpikeSample, DefenderPlanPosture, EgressFlowSample,
    EntraSpAuditEvent, InfraDriftDelta, KeyVaultAccessSample, KuduArtifactProbeSnapshot,
    SpSignInSample,
};

pub const MANDATORY_CONTROL_COUNT: usize = 35;
pub const KST_OFFSET_MS: i64 = 9 * 3_600 * 1_000;
pub const TEN_MINUTES_MS: i64 = 10 * 60 * 1_000;
pub const ONE_HOUR_MS: i64 = 60 * 60 * 1_000;
pub const DEFAULT_BASELINE_MIN_DAYS: u16 = 14;
pub const DEFAULT_OFF_HOURS_SPIKE_MULTIPLIER_X100: u32 = 300; // 3.00x

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MandatoryPriority {
    High,
    Medium,
}

impl MandatoryPriority {
    #[must_use]
    pub const fn to_attack_path_severity(self) -> AttackPathSeverity {
        match self {
            Self::High => AttackPathSeverity::Critical,
            Self::Medium => AttackPathSeverity::High,
        }
    }

    #[must_use]
    pub const fn default_channel(self) -> MandatoryNotificationChannel {
        match self {
            Self::High => MandatoryNotificationChannel::TeamsSms,
            Self::Medium => MandatoryNotificationChannel::TeamsOnly,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MandatoryNotificationChannel {
    TeamsSms,
    TeamsOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MandatoryEvaluationStatus {
    Compliant,
    Violated,
    Abstained,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MandatoryControlFinding {
    pub control_id: String,
    pub priority: MandatoryPriority,
    pub severity: AttackPathSeverity,
    pub channel: MandatoryNotificationChannel,
    pub direct_azure_alert_sms: bool,
    pub status: MandatoryEvaluationStatus,
    pub actor: String,
    pub source_ip: String,
    pub target_resource: String,
    pub subscription_id: String,
    pub event_time_ms: i64,
    pub title_en: String,
    pub title_ko: String,
    pub evidence: Vec<String>,
    pub governance_proposal_hint: Option<String>,
}

/// Customer-agnostic externalized policy for evaluating the 35 mandatory controls.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MandatoryMonitoringPolicy {
    /// Approved CI/CD deployment pipeline service principal IDs / UPNs (case-insensitive).
    pub cicd_principals: Vec<String>,
    /// Allowed callers for credential/config/key lookups (case-insensitive).
    pub allowed_key_callers: Vec<String>,
    /// Allowed callers for RBAC role assignments during KST business hours.
    pub allowed_rbac_callers: Vec<String>,
    /// Approved Azure subscription IDs for AOAI / Cognitive Services creation.
    pub approved_ai_subscriptions: Vec<String>,
    /// Approved Azure regions for AOAI / Cognitive Services creation (e.g. `koreacentral`).
    pub approved_ai_regions: Vec<String>,
    /// Approved AOAI model -> max TPM/PTU capacity map (lowercased model names).
    pub approved_aoai_model_max_capacity: BTreeMap<String, u64>,
    /// Approved App Service slot names (lowercased, e.g. `staging`).
    pub approved_slot_names: Vec<String>,
    /// Approved WebJob names (lowercased).
    pub approved_webjobs: Vec<String>,
    /// Allowed outbound internet destinations (FQDN suffixes or IPs, lowercased).
    pub allowed_egress_destinations: Vec<String>,
    /// Large outbound transfer threshold in bytes per observation window.
    pub egress_high_volume_bytes: u64,
    /// Known baseline IPs per actor (lowercased actor -> set of observed IPs over 14 days).
    pub known_ips_by_actor: BTreeMap<String, BTreeSet<String>>,
    /// Known baseline callers per Key Vault resource ID (lowercased).
    pub known_kv_callers: BTreeMap<String, BTreeSet<String>>,
    /// Known baseline IPs per AOAI resource ID (lowercased).
    pub known_aoai_ips: BTreeMap<String, BTreeSet<String>>,
    /// KST off-hours start/end hour `[start, end)` — default `[0, 6)` (00:00..06:00 KST).
    pub kst_off_hours_start: u8,
    pub kst_off_hours_end: u8,
    /// KST business hours `[start, end)` — default `[9, 18)` (09:00..18:00 KST).
    pub kst_business_hours_start: u8,
    pub kst_business_hours_end: u8,
    /// Minimum baseline sample days before dynamic 3x evaluation activates (default 14).
    pub baseline_min_days: u16,
    /// Off-hours spike multiplier scaled by 100 (default 300 = 3.00x).
    pub off_hours_spike_multiplier_x100: u32,
    /// Repetition threshold within 10 minutes for `config/list`, `host/listkeys`, `listKeys`.
    pub repeat_call_threshold_10m: usize,
    /// Key Vault mass secret read threshold within one window.
    pub kv_mass_read_threshold: u64,
    /// AOAI 401/429 error burst threshold within one window.
    pub aoai_error_burst_threshold: u64,
    /// AOAI token spike multiplier scaled by 100 (default 300 = 3.00x baseline).
    pub aoai_spike_multiplier_x100: u32,
    /// Whether optional Kudu VFS/WebJobs/Process/Trace probing is enabled (Opt-in, default false).
    pub enable_kudu_artifact_probe: bool,
    /// Required Defender for Cloud resource types (default: AppServices, Arm, StorageAccounts, KeyVaults, AI).
    pub required_defender_plans: Vec<String>,
}

impl Default for MandatoryMonitoringPolicy {
    fn default() -> Self {
        Self {
            cicd_principals: Vec::new(),
            allowed_key_callers: Vec::new(),
            allowed_rbac_callers: Vec::new(),
            approved_ai_subscriptions: Vec::new(),
            approved_ai_regions: Vec::new(),
            approved_aoai_model_max_capacity: BTreeMap::new(),
            approved_slot_names: Vec::new(),
            approved_webjobs: Vec::new(),
            allowed_egress_destinations: Vec::new(),
            egress_high_volume_bytes: 500 * 1024 * 1024, // 500 MiB default window bound
            known_ips_by_actor: BTreeMap::new(),
            known_kv_callers: BTreeMap::new(),
            known_aoai_ips: BTreeMap::new(),
            kst_off_hours_start: 0,
            kst_off_hours_end: 6,
            kst_business_hours_start: 9,
            kst_business_hours_end: 18,
            baseline_min_days: DEFAULT_BASELINE_MIN_DAYS,
            off_hours_spike_multiplier_x100: DEFAULT_OFF_HOURS_SPIKE_MULTIPLIER_X100,
            repeat_call_threshold_10m: 3,
            kv_mass_read_threshold: 25,
            aoai_error_burst_threshold: 20,
            aoai_spike_multiplier_x100: 300,
            enable_kudu_artifact_probe: false,
            required_defender_plans: vec![
                String::from("AppServices"),
                String::from("Arm"),
                String::from("StorageAccounts"),
                String::from("KeyVaults"),
                String::from("AI"),
            ],
        }
    }
}

/// Complete telemetry input bundle for evaluating all 35 mandatory controls.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MandatoryMonitoringInput {
    pub now_ms: i64,
    pub arm_events: Vec<MandatoryArmEvent>,
    pub app_traffic_samples: Vec<AppServiceTrafficSample>,
    pub infra_drift_deltas: Vec<InfraDriftDelta>,
    pub app_deployments: Vec<AppDeploymentEvent>,
    pub weekly_app_config_samples: Vec<AppServiceConfigDriftSample>,
    pub kudu_artifact_snapshots: Vec<KuduArtifactProbeSnapshot>,
    pub entra_signins: Vec<super::entra_signin_detector::EntraSignInRecord>,
    pub sp_audit_events: Vec<EntraSpAuditEvent>,
    pub sp_signin_samples: Vec<SpSignInSample>,
    pub kv_access_samples: Vec<KeyVaultAccessSample>,
    pub aoai_usage_samples: Vec<AoaiUsageWindowSample>,
    pub egress_flow_samples: Vec<EgressFlowSample>,
    pub cost_usage_spikes: Vec<CostUsageSpikeSample>,
    pub defender_postures: Vec<DefenderPlanPosture>,
}

/// Aggregated deterministic evaluation report across all 35 controls.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MandatoryMonitoringReport {
    pub evaluated_at_ms: i64,
    pub total_controls_registered: usize,
    pub violated_count: usize,
    pub abstained_count: usize,
    pub high_priority_teams_sms_count: usize,
    pub medium_priority_teams_count: usize,
    pub weekly_drift_noncompliant_apps: Vec<String>,
    pub findings: Vec<MandatoryControlFinding>,
    pub control_statuses: BTreeMap<String, MandatoryEvaluationStatus>,
}

/// Evaluates all 35 mandatory controls deterministically with zero I/O.
#[must_use]
pub fn evaluate_mandatory_monitoring(
    input: &MandatoryMonitoringInput,
    policy: &MandatoryMonitoringPolicy,
) -> MandatoryMonitoringReport {
    let mut findings = Vec::new();
    let mut weekly_drift_apps = BTreeSet::new();

    // Section 1 (21 Activity Log controls) + Section 3 #3 (List key + RBAC correlation)
    evaluate_mandatory_activity_log_rules(&input.arm_events, policy, &mut findings);

    // Section 2 (3 periodic execution/query controls)
    evaluate_periodic_controls(input, policy, &mut findings, &mut weekly_drift_apps);

    // Section 3 (remaining Identity, Network, Cost, Defender controls)
    evaluate_extended_controls(input, policy, &mut findings);

    // Section 3 #5: Real-time High-priority Teams/SMS routing verification summary
    let high_al_hits: Vec<String> = findings
        .iter()
        .filter(|f| {
            f.status == MandatoryEvaluationStatus::Violated
                && f.control_id.starts_with("fdai.mon.al-")
                && f.priority == MandatoryPriority::High
        })
        .map(|f| f.control_id.clone())
        .collect();
    if !high_al_hits.is_empty() {
        let unique: BTreeSet<String> = high_al_hits.into_iter().collect();
        findings.push(MandatoryControlFinding {
            control_id: String::from("fdai.mon.ex-05"),
            priority: MandatoryPriority::High,
            severity: AttackPathSeverity::Critical,
            channel: MandatoryNotificationChannel::TeamsSms,
            direct_azure_alert_sms: true,
            status: MandatoryEvaluationStatus::Violated,
            actor: String::from("fdai-alert-router"),
            source_ip: String::new(),
            target_resource: String::from("action-group/security-critical-teams-sms"),
            subscription_id: String::new(),
            event_time_ms: input.now_ms,
            title_en: format!(
                "Real-time Teams+SMS dispatch triggered for {} High-priority Activity Log control(s)",
                unique.len()
            ),
            title_ko: format!(
                "표 1 고위험(상) 이벤트 {}건에 대해 Teams·SMS 실시간 알림 라우팅이 발동되었습니다.",
                unique.len()
            ),
            evidence: unique.into_iter().collect(),
            governance_proposal_hint: None,
        });
    }

    let mut control_statuses: BTreeMap<String, MandatoryEvaluationStatus> =
        mandatory_35_control_ids()
            .into_iter()
            .map(|id| (String::from(id), MandatoryEvaluationStatus::Compliant))
            .collect();

    for f in &findings {
        let entry = control_statuses
            .entry(f.control_id.clone())
            .or_insert(MandatoryEvaluationStatus::Compliant);
        match (*entry, f.status) {
            (_, MandatoryEvaluationStatus::Violated) => *entry = MandatoryEvaluationStatus::Violated,
            (MandatoryEvaluationStatus::Compliant, MandatoryEvaluationStatus::Abstained) => {
                *entry = MandatoryEvaluationStatus::Abstained;
            }
            _ => {}
        }
    }

    let violated_count = findings
        .iter()
        .filter(|f| f.status == MandatoryEvaluationStatus::Violated)
        .count();
    let abstained_count = findings
        .iter()
        .filter(|f| f.status == MandatoryEvaluationStatus::Abstained)
        .count();
    let high_priority_teams_sms_count = findings
        .iter()
        .filter(|f| {
            f.status == MandatoryEvaluationStatus::Violated
                && f.channel == MandatoryNotificationChannel::TeamsSms
        })
        .count();
    let medium_priority_teams_count = findings
        .iter()
        .filter(|f| {
            f.status == MandatoryEvaluationStatus::Violated
                && f.channel == MandatoryNotificationChannel::TeamsOnly
        })
        .count();

    MandatoryMonitoringReport {
        evaluated_at_ms: input.now_ms,
        total_controls_registered: MANDATORY_CONTROL_COUNT,
        violated_count,
        abstained_count,
        high_priority_teams_sms_count,
        medium_priority_teams_count,
        weekly_drift_noncompliant_apps: weekly_drift_apps.into_iter().collect(),
        findings,
        control_statuses,
    }
}

/// Returns the canonical 35 mandatory control IDs in deterministic order.
#[must_use]
pub fn mandatory_35_control_ids() -> Vec<&'static str> {
    vec![
        "fdai.mon.al-01", "fdai.mon.al-02", "fdai.mon.al-03", "fdai.mon.al-04", "fdai.mon.al-05",
        "fdai.mon.al-06", "fdai.mon.al-07", "fdai.mon.al-08", "fdai.mon.al-09", "fdai.mon.al-10",
        "fdai.mon.al-11", "fdai.mon.al-12", "fdai.mon.al-13", "fdai.mon.al-14", "fdai.mon.al-15",
        "fdai.mon.al-16", "fdai.mon.al-17", "fdai.mon.al-18", "fdai.mon.al-19", "fdai.mon.al-20",
        "fdai.mon.al-21",
        "fdai.mon.pq-01", "fdai.mon.pq-02", "fdai.mon.pq-03",
        "fdai.mon.ex-01", "fdai.mon.ex-02", "fdai.mon.ex-03", "fdai.mon.ex-04", "fdai.mon.ex-05",
        "fdai.mon.ex-06", "fdai.mon.ex-07", "fdai.mon.ex-08", "fdai.mon.ex-09", "fdai.mon.ex-10",
        "fdai.mon.ex-11",
    ]
}

/// Returns hour-of-day (0..23) in KST (UTC+09:00) for a UTC Unix epoch millisecond timestamp.
#[must_use]
pub fn kst_hour_of_day(utc_ms: i64) -> u8 {
    let kst_secs = (utc_ms.saturating_add(KST_OFFSET_MS)).div_euclid(1_000);
    let hour = kst_secs.div_euclid(3_600).rem_euclid(24);
    hour as u8
}

#[must_use]
pub fn is_kst_off_hours(utc_ms: i64, policy: &MandatoryMonitoringPolicy) -> bool {
    let h = kst_hour_of_day(utc_ms);
    if policy.kst_off_hours_start <= policy.kst_off_hours_end {
        h >= policy.kst_off_hours_start && h < policy.kst_off_hours_end
    } else {
        h >= policy.kst_off_hours_start || h < policy.kst_off_hours_end
    }
}

#[must_use]
pub fn is_kst_business_hours(utc_ms: i64, policy: &MandatoryMonitoringPolicy) -> bool {
    let h = kst_hour_of_day(utc_ms);
    h >= policy.kst_business_hours_start && h < policy.kst_business_hours_end
}

pub(crate) fn contains_ci(list: &[String], needle: &str) -> bool {
    let n = needle.trim();
    if n.is_empty() {
        return false;
    }
    list.iter().any(|item| item.trim().eq_ignore_ascii_case(n))
}

pub(crate) fn is_new_ip_for_actor(
    policy: &MandatoryMonitoringPolicy,
    actor: &str,
    ip: &str,
) -> bool {
    let ip_trim = ip.trim();
    if ip_trim.is_empty() {
        return false;
    }
    let key = actor.trim().to_ascii_lowercase();
    match policy.known_ips_by_actor.get(&key) {
        Some(known) => !known.iter().any(|k| k.eq_ignore_ascii_case(ip_trim)),
        None => !policy.known_ips_by_actor.is_empty(),
    }
}
