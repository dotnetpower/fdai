// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust, zero-I/O mandatory monitoring engine.
//!
//! Deterministic-first (T0) evaluator for every mandatory FDAI monitoring control.
//!
//! Core tier ([`MANDATORY_CORE_CONTROL_IDS`]):
//! - Section 1 (`al-01`..`al-21`): Azure Activity Log controls
//! - Section 2 (`pq-01`..`pq-03`): periodic execution & query controls
//! - Section 3 (`ex-01`..`ex-11`): identity, network, cost, and Defender controls
//!
//! Extended tier ([`MANDATORY_EXTENDED_CONTROL_IDS`]):
//! - `al-22`..`al-32`: further Activity Log controls (`extended_control_rules`)
//! - `ex-12`: mass deletion (`mass_deletion`)
//! - `ex-13`..`ex-15`: Entra directory audit controls (`entra_directory_rules`)
//!
//! Customer-agnostic: all allowlists, approved regions/subscriptions/models/capacities,
//! KST business/off-hours boundaries, and dynamic thresholds are injected via
//! `MandatoryMonitoringPolicy`.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::subscription_security::AttackPathSeverity;
use serde::{Deserialize, Serialize};

pub mod activity_log_coverage;
pub mod activity_log_rules;
pub mod attack_stage_chain;
pub mod cost_containment_runbook;
pub mod entra_directory_rules;
pub mod extended_control_rules;
pub mod identity_sources;
mod managed_extensions;
mod mass_deletion;
pub mod network_egress;
pub mod periodic_and_extended_rules;
pub mod readiness;
mod protection_agents;
mod readiness_intake;
#[cfg(test)]
mod boundary_tests;
#[cfg(test)]
mod coverage_tests;
#[cfg(test)]
mod control_matrix_tests;
#[cfg(test)]
mod extended_control_tests;
#[cfg(test)]
mod extended_readiness_tests;
#[cfg(test)]
mod hardening_tests;
#[cfg(test)]
mod tests;

pub use activity_log_coverage::{
    apply_activity_log_coverage, ActivityLogCoverageReport, ActivityLogCoverageState,
    ActivityLogSubscriptionCoverage, ABSTAIN_ACTIVITY_LOG_NOT_ROUTED,
    ABSTAIN_ACTIVITY_LOG_WORKSPACE_UNREADABLE, ABSTAIN_LA_RESULT_TRUNCATED,
    ACTIVITY_LOG_COVERAGE_ACTOR, ACTIVITY_LOG_COVERAGE_AFFECTED_CONTROLS,
    ACTIVITY_LOG_COVERAGE_CARRIER_CONTROL, ACTIVITY_LOG_COVERAGE_GAP_ADVISORY,
    AZURE_ACTIVITY_DEPENDENT_CONTROLS, TELEMETRY_COVERAGE_CATEGORY,
};
pub use activity_log_rules::{
    is_vm_extension_write,
    is_internet_open_nsg_prefix,
    diagnostic_logs_enabled, evaluate_mandatory_activity_log_rules, failed_recon_control_id, is_failed_activity,
    internet_open_nsg_source, is_internet_open_sql_fw,
    is_mandatory_activity_log_operation, ipv4_in_cidr, needs_request_body_marker, MandatoryArmEvent,
    activity_took_effect, is_judged_activity_operation, role_label, roles_without_admin_rights,
    MANDATORY_ACTIVITY_LOG_OPERATIONS, MANDATORY_ACTIVITY_LOG_OPERATION_SUFFIXES,
    AOAI_CONTRIBUTOR_ROLE_DEF_GUID, CONTRIBUTOR_ROLE_DEF_GUID,
    KEY_VAULT_ADMIN_ROLE_DEF_GUID, OWNER_ROLE_DEF_GUID, RBAC_ADMIN_ROLE_DEF_GUID,
    STORAGE_KEY_OPERATOR_ROLE_DEF_GUID, USER_ACCESS_ADMIN_ROLE_DEF_GUID,
    WEBSITE_CONTRIBUTOR_ROLE_DEF_GUID,
};
pub use cost_containment_runbook::{
    evaluate_cost_containment_gate, CostContainmentActionKind, CostContainmentAuthorization,
    CostContainmentGateDecision, CostContainmentProposal, CostContainmentSevenSafeguards,
    GovernedRunbookDispatchPayload, MAX_COST_CONTAINMENT_BLAST_RADIUS,
};
pub use entra_directory_rules::{evaluate_entra_directory_rules, EntraDirectoryAuditEvent};
pub use extended_control_rules::{
    evaluate_extended_activity_log_rules, request_scalars_from_body, REQ_ACR_ADMIN_ENABLED,
    REQ_ALLOW_BLOB_PUBLIC_ACCESS, REQ_BODY_PRESENT, REQ_READ_FROM_RESOURCE, REQ_ENFORCEMENT_MODE,
    REQ_ACCESS_SECONDS, REQ_ERROR_CODE, REQ_KEY_NAME, REQ_LOCAL_AUTH_OFF, REQ_POLICY_EFFECT, REQ_FEDERATED_ISSUER,
    REQ_SETTINGS_DIGEST, REQ_SETTINGS_UNCHANGED, REQ_ALSO_CHANGED_BY, REQ_DEFENDER_ON, REQ_DEFENDER_OWN_SETTING,
    REQ_REPLACED_BEFORE_READ, REQ_PROTECTION_STATE, is_replacing_write, is_resource_protection_write, is_settings_write, is_whole_request_write,
    REQ_FEDERATED_SUBJECT,
    REQ_RETENTION_IN_DAYS, REQ_SOFT_DELETE_STATE, REQ_THREAT_INTEL_MODE, REQ_VM_SIZE, REQ_WAF_MODE,
    REQ_WAF_STATE,
};
pub use identity_sources::{
    IdentityKindStatus, IdentityRecordKind, IdentityRecordSource, IdentitySourceStatus,
};
pub use managed_extensions::{
    is_aks_cluster_id, is_managed_extension_install, keeps_installer, may_be_managed_extension_install, REQ_EXTENSION_PUBLISHER,
    REQ_EXTENSION_TYPE, REQ_INSTALLER_APP_ID, REQ_INSTALLER_RESOURCE,
};
pub use network_egress::{
    AzureEgressSample, EgressBypass, EgressEvidence, EgressPath, EgressWatch, FirewallThreatSample, UnreadLog, WayOut,
};
pub use protection_agents::is_vm_extension_delete;
pub use periodic_and_extended_rules::{
    evaluate_extended_controls, evaluate_periodic_controls, is_suspicious_i5_filename,
    aoai_usage_jump, is_allowed_egress_target, is_posture_finding, is_suspicious_i5_filename_with_options, AoaiUsageJump, AoaiUsageWindowSample, AppDeploymentEvent,
    AppServiceConfigDriftSample, AppServiceTrafficSample, CostUsageSpikeSample,
    DefenderPlanPosture, EgressFlowSample, EntraCaPolicyAuditEvent, EntraRiskEventSample,
    EntraSpAuditEvent, InfraDriftDelta, KeyVaultAccessSample, KuduArtifactProbeSnapshot,
    SpSignInSample, TelemetryTableHealth,
};
pub use readiness::{
    activity_log_coverage_gap_advisory, collect_policy_advisories, evaluate_mandatory_monitoring_readiness,
    external_azure_policy_advisories, ActivityLogDirectReadStatus, AlertIntakeMode,
    AlertIntakeStatus, ControlOperationalState, ControlReadinessEntry,
    MandatoryMonitoringReadinessReport, MandatoryMonitoringRuntimeContext,
    PolicyReadinessAdvisory, ReadinessAdvisorySeverity,
};

/// Core-tier control IDs in canonical order. These IDs never change.
#[rustfmt::skip]
pub const MANDATORY_CORE_CONTROL_IDS: [&str; 35] = [
    "fdai.mon.al-01", "fdai.mon.al-02", "fdai.mon.al-03", "fdai.mon.al-04", "fdai.mon.al-05",
    "fdai.mon.al-06", "fdai.mon.al-07", "fdai.mon.al-08", "fdai.mon.al-09", "fdai.mon.al-10",
    "fdai.mon.al-11", "fdai.mon.al-12", "fdai.mon.al-13", "fdai.mon.al-14", "fdai.mon.al-15",
    "fdai.mon.al-16", "fdai.mon.al-17", "fdai.mon.al-18", "fdai.mon.al-19", "fdai.mon.al-20",
    "fdai.mon.al-21",
    "fdai.mon.pq-01", "fdai.mon.pq-02", "fdai.mon.pq-03",
    "fdai.mon.ex-01", "fdai.mon.ex-02", "fdai.mon.ex-03", "fdai.mon.ex-04", "fdai.mon.ex-05",
    "fdai.mon.ex-06", "fdai.mon.ex-07", "fdai.mon.ex-08", "fdai.mon.ex-09", "fdai.mon.ex-10",
    "fdai.mon.ex-11",
];
/// Extended-tier control IDs in canonical order (evaluated and listed after the core tier).
#[rustfmt::skip]
pub const MANDATORY_EXTENDED_CONTROL_IDS: [&str; 15] = [
    "fdai.mon.al-22", "fdai.mon.al-23", "fdai.mon.al-24", "fdai.mon.al-25", "fdai.mon.al-26",
    "fdai.mon.al-27", "fdai.mon.al-28", "fdai.mon.al-29", "fdai.mon.al-30", "fdai.mon.al-31",
    "fdai.mon.al-32",
    "fdai.mon.ex-12", "fdai.mon.ex-13", "fdai.mon.ex-14", "fdai.mon.ex-15",
];
pub const MANDATORY_CONTROL_COUNT: usize =
    MANDATORY_CORE_CONTROL_IDS.len() + MANDATORY_EXTENDED_CONTROL_IDS.len();
pub const KST_OFFSET_MS: i64 = 9 * 3_600 * 1_000;
pub const TEN_MINUTES_MS: i64 = 10 * 60 * 1_000;
pub const ONE_HOUR_MS: i64 = 60 * 60 * 1_000;
pub const DEFAULT_BASELINE_MIN_DAYS: u16 = 14;
pub const DEFAULT_OFF_HOURS_SPIKE_MULTIPLIER_X100: u32 = 300; // 3.00x
/// Shortest accepted Log Analytics retention for `al-32`.
pub const DEFAULT_MIN_LOG_RETENTION_DAYS: u32 = 30;
/// Distinct deletions by one caller within 10 minutes that count as mass deletion for `ex-12`.
pub const DEFAULT_MASS_DELETE_THRESHOLD_10M: usize = 20;
/// VM size prefixes treated as GPU or high-cost for `al-31` (case-insensitive).
pub const DEFAULT_HIGH_COST_VM_SIZE_PREFIXES: [&str; 5] =
    ["standard_n", "standard_m", "standard_hb", "standard_hc", "standard_hx"];
/// Entra directory roles whose assignment is always reviewed by `ex-13` (case-insensitive).
pub const DEFAULT_PRIVILEGED_DIRECTORY_ROLES: [&str; 14] = [
    "Global Administrator",
    "Privileged Role Administrator",
    "Privileged Authentication Administrator",
    "Security Administrator",
    "Application Administrator",
    "Cloud Application Administrator",
    "Conditional Access Administrator",
    "Authentication Administrator",
    "Hybrid Identity Administrator",
    "User Administrator",
    "Exchange Administrator",
    "SharePoint Administrator",
    "Intune Administrator",
    "Partner Tier2 Support",
];

/// Catalog tier of a mandatory control. Both tiers are evaluated and reported the same way.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum MandatoryControlTier {
    #[default]
    Core,
    Extended,
}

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
    Unobserved,
}

/// Promotion state of an FDAI-layer mandatory control (Constitution principle 7: new
/// capabilities start in shadow mode and change mode only through the promotion registry or an
/// attributed operator override).
///
/// - `Shadow`: findings are evaluated, recorded, surfaced (Console / report / audit), and still
///   notified at their full priority with a `[shadow]` title tag, so operators can review false
///   positives. Shadow mode does not silence notifications. The Azure-native Activity Log Alert
///   path stays independent.
/// - `Active`: findings are dispatched the same way without the `[shadow]` tag.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MandatoryRolloutMode {
    #[default]
    Shadow,
    Active,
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

/// Customer-agnostic externalized policy for evaluating the mandatory controls.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MandatoryMonitoringPolicy {
    /// Approved CI/CD deployment pipeline service principal IDs / UPNs (case-insensitive).
    pub cicd_principals: Vec<String>,
    /// Allowed callers for credential/config/key lookups (case-insensitive).
    pub allowed_key_callers: Vec<String>,
    /// Allowed read-only security observer principals (e.g. FDAI weekly `appsettings/list` scanner)
    /// exempt from `al-03` repeat self-alerting when calling from a known IP.
    pub allowed_observer_principals: Vec<String>,
    /// Allowed callers for RBAC role assignments during KST business hours.
    pub allowed_rbac_callers: Vec<String>,
    /// Optional additional custom privileged role GUIDs or names for `al-06`.
    pub extra_privileged_role_definitions: Vec<String>,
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
    /// Allowed outbound IPv4 CIDRs (e.g. `10.0.0.0/8`, `20.0.0.0/8`) for VNet Flow Log filtering.
    pub allowed_egress_cidrs: Vec<String>,
    /// Large outbound transfer threshold in bytes per observation window.
    pub egress_high_volume_bytes: u64,
    /// Known baseline IPs per actor (lowercased actor -> set of observed IPs over 14 days).
    pub known_ips_by_actor: BTreeMap<String, BTreeSet<String>>,
    /// Known baseline callers per Key Vault resource ID (lowercased).
    pub known_kv_callers: BTreeMap<String, BTreeSet<String>>,
    /// Known safe platform/service callers exempt from `ex-09` new-caller alerts (still subject to mass-read).
    pub allowed_kv_service_callers: Vec<String>,
    /// Known baseline IPs per AOAI resource ID (lowercased).
    pub known_aoai_ips: BTreeMap<String, BTreeSet<String>>,
    /// Known baseline caller identities (OID/SP) per AOAI resource ID for Private Endpoint deployments.
    pub known_aoai_callers: BTreeMap<String, BTreeSet<String>>,
    /// Designated Break-Glass emergency UPNs separated into highest-priority alerts on `ex-02`.
    pub break_glass_accounts: Vec<String>,
    /// Known Azure/corporate IPv4 CIDRs considered internal for `ex-08` warmup external-IP checks.
    pub azure_internal_ip_cidrs: Vec<String>,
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
    /// Zero-baseline absolute floor for off-hours `BytesSent` per 15m window (default 10 MiB).
    pub off_hours_bytes_sent_zero_floor: u64,
    /// Minimum non-zero signal floor for `BytesSent` to suppress tiny healthcheck jitter FPs (default 1 KiB).
    pub off_hours_bytes_sent_min_signal: u64,
    /// Zero-baseline absolute floor for off-hours `CpuTime` in ms per 15m window (default 30,000 ms).
    pub off_hours_cpu_time_zero_floor_ms: u64,
    /// Minimum non-zero signal floor for `CpuTime` in ms to suppress micro-jitter FPs (default 500 ms).
    pub off_hours_cpu_time_min_signal_ms: u64,
    /// Zero-baseline absolute floor for off-hours `AppConnections` per 15m window (default 20).
    pub off_hours_connections_zero_floor: u64,
    /// Minimum non-zero signal floor for `AppConnections` to suppress 1->3 jitter FPs (default 5).
    pub off_hours_connections_min_signal: u64,
    /// Repetition threshold within 10 minutes for `config/list`, `host/listkeys`, `listKeys`.
    pub repeat_call_threshold_10m: usize,
    /// Repeated `Failed`/`Denied` high-risk recon threshold within 10 minutes (default 3).
    pub failed_recon_threshold_10m: usize,
    /// Key Vault mass secret/key/cert read threshold within one window.
    pub kv_mass_read_threshold: u64,
    /// AOAI 401/429 error burst threshold within one window.
    pub aoai_error_burst_threshold: u64,
    /// AOAI token spike multiplier scaled by 100 (default 300 = 3.00x baseline).
    pub aoai_spike_multiplier_x100: u32,
    /// Zero-baseline floor for AOAI token surge per window (default 50,000 tokens).
    pub aoai_tokens_zero_floor: u64,
    /// Minimum non-zero signal floor for AOAI token spike to suppress tiny test FPs (default 50,000 tokens, as for an idle account).
    pub aoai_tokens_min_signal: u64,
    /// Zero-baseline floor for AOAI request surge per window (default 50 requests).
    pub aoai_requests_zero_floor: u64,
    /// Minimum non-zero signal floor for AOAI request spike (default 50 requests, as for an idle account).
    pub aoai_requests_min_signal: u64,
    /// Whether optional Kudu VFS/WebJobs/Process/Trace probing is enabled (Opt-in, default false).
    pub enable_kudu_artifact_probe: bool,
    /// Whether `^i[0-9a-z]{5}\b` filename matching is case-insensitive (default false for exact spec).
    pub i5_filename_case_insensitive: bool,
    /// Required Defender for Cloud resource types (default: AppServices, Arm, StorageAccounts, KeyVaults, AI).
    pub required_defender_plans: Vec<String>,
    /// Required plans still waiting for a cost decision. While one is off, `ex-11` abstains instead
    /// of reporting a violation. Remove a plan here to enforce it (default: AppServices, AI).
    pub cost_review_defender_plans: Vec<String>,
    /// Required Log Analytics tables monitored for 24h telemetry silence (`Abstained`).
    pub required_telemetry_tables: Vec<String>,
    /// Deduplication window in ms to prevent over-alerting storms on identical `(control_id, target, actor)`.
    pub dedup_window_ms: i64,
    /// Approved AOAI deployment SKU names for `al-20` (case-insensitive). Empty = SKU not enforced.
    pub approved_aoai_skus: Vec<String>,
    /// When true, KST business hours additionally require Monday..Friday (default true).
    pub business_hours_weekdays_only: bool,
    /// When true, `al-06` also raises a Medium finding for non-privileged role assignments by
    /// callers outside `allowed_rbac_callers` (default false to avoid Reader-grant noise).
    pub al06_alert_non_privileged_unallowlisted: bool,
    /// Budget alert percent thresholds evaluated by `ex-06` (default `[50, 80, 100]`).
    pub budget_alert_percent_thresholds: Vec<u32>,
    /// Default FDAI-layer rollout mode for every control (default `shadow`).
    pub default_rollout_mode: MandatoryRolloutMode,
    /// Per-control rollout overrides keyed by control ID (e.g. `fdai.mon.al-04` -> `active`).
    pub control_rollout_modes: BTreeMap<String, MandatoryRolloutMode>,
    /// Callers (e.g. backup automation) allowed to issue disk / snapshot export links (`al-22`).
    pub allowed_disk_export_callers: Vec<String>,
    /// VM size prefixes `al-31` treats as GPU or high-cost. Empty falls back to
    /// [`DEFAULT_HIGH_COST_VM_SIZE_PREFIXES`] so a blank setting cannot switch the control off.
    pub high_cost_vm_size_prefixes: Vec<String>,
    /// Callers allowed to create GPU or high-cost compute (`al-31`).
    pub approved_high_cost_compute_callers: Vec<String>,
    /// Shortest accepted Log Analytics retention in days (`al-32`); `0` uses the default of 30.
    pub min_log_retention_days: u32,
    /// Distinct deletions by one caller within 10 minutes for `ex-12`; `0` uses the default of 20.
    pub mass_delete_threshold_10m: usize,
    /// Entra directory roles reviewed by `ex-13`. Empty falls back to
    /// [`DEFAULT_PRIVILEGED_DIRECTORY_ROLES`].
    pub privileged_directory_roles: Vec<String>,
    /// A person went through the lists of normal work, so an empty one means that nobody does it.
    pub normal_work_reviewed: bool,
    /// Groups of the monitoring settings that a person went through (`egress`, `ai`, `apps`), so an
    /// empty list means that nothing is allowed and not that somebody forgot it.
    pub reviewed_groups: BTreeSet<String>,
}

/// Lowercased non-blank entries of `configured`, or `defaults` when nothing usable is configured.
fn normalized_or_default(configured: &[String], defaults: &[&str]) -> Vec<String> {
    let out: Vec<String> = configured
        .iter()
        .map(|v| v.trim().to_ascii_lowercase())
        .filter(|v| !v.is_empty())
        .collect();
    if out.is_empty() {
        defaults.iter().map(|v| v.to_ascii_lowercase()).collect()
    } else {
        out
    }
}

impl MandatoryMonitoringPolicy {
    /// Lowercase VM size prefixes `al-31` matches against.
    #[must_use]
    pub fn effective_high_cost_vm_size_prefixes(&self) -> Vec<String> {
        normalized_or_default(&self.high_cost_vm_size_prefixes, &DEFAULT_HIGH_COST_VM_SIZE_PREFIXES)
    }

    /// Lowercase directory role names `ex-13` matches against.
    #[must_use]
    pub fn effective_privileged_directory_roles(&self) -> Vec<String> {
        normalized_or_default(&self.privileged_directory_roles, &DEFAULT_PRIVILEGED_DIRECTORY_ROLES)
    }

    /// Resolves the effective FDAI-layer rollout mode for `control_id`.
    #[must_use]
    pub fn rollout_mode_for(&self, control_id: &str) -> MandatoryRolloutMode {
        let key = control_id.trim();
        self.control_rollout_modes
            .get(key)
            .or_else(|| {
                self.control_rollout_modes
                    .iter()
                    .find(|(k, _)| k.trim().eq_ignore_ascii_case(key))
                    .map(|(_, v)| v)
            })
            .copied()
            .unwrap_or(self.default_rollout_mode)
    }
}

impl Default for MandatoryMonitoringPolicy {
    fn default() -> Self {
        Self {
            cicd_principals: Vec::new(),
            allowed_key_callers: Vec::new(),
            allowed_observer_principals: Vec::new(),
            allowed_rbac_callers: Vec::new(),
            extra_privileged_role_definitions: Vec::new(),
            approved_ai_subscriptions: Vec::new(),
            approved_ai_regions: Vec::new(),
            approved_aoai_model_max_capacity: BTreeMap::new(),
            approved_slot_names: Vec::new(),
            approved_webjobs: Vec::new(),
            allowed_egress_destinations: Vec::new(),
            allowed_egress_cidrs: Vec::new(),
            egress_high_volume_bytes: 500 * 1024 * 1024, // 500 MiB default window bound
            known_ips_by_actor: BTreeMap::new(),
            known_kv_callers: BTreeMap::new(),
            allowed_kv_service_callers: Vec::new(),
            known_aoai_ips: BTreeMap::new(),
            known_aoai_callers: BTreeMap::new(),
            break_glass_accounts: Vec::new(),
            azure_internal_ip_cidrs: vec![
                String::from("10.0.0.0/8"),
                String::from("172.16.0.0/12"),
                String::from("192.168.0.0/16"),
            ],
            kst_off_hours_start: 0,
            kst_off_hours_end: 6,
            kst_business_hours_start: 9,
            kst_business_hours_end: 18,
            baseline_min_days: DEFAULT_BASELINE_MIN_DAYS,
            off_hours_spike_multiplier_x100: DEFAULT_OFF_HOURS_SPIKE_MULTIPLIER_X100,
            off_hours_bytes_sent_zero_floor: 10 * 1024 * 1024,
            off_hours_bytes_sent_min_signal: 1_024,
            off_hours_cpu_time_zero_floor_ms: 30_000,
            off_hours_cpu_time_min_signal_ms: 500,
            off_hours_connections_zero_floor: 20,
            off_hours_connections_min_signal: 5,
            repeat_call_threshold_10m: 3,
            failed_recon_threshold_10m: 3,
            kv_mass_read_threshold: 25,
            aoai_error_burst_threshold: 20,
            aoai_spike_multiplier_x100: 300,
            aoai_tokens_zero_floor: 50_000,
            aoai_tokens_min_signal: 50_000,
            aoai_requests_zero_floor: 50,
            aoai_requests_min_signal: 50,
            enable_kudu_artifact_probe: false,
            i5_filename_case_insensitive: false,
            required_defender_plans: vec![
                String::from("AppServices"),
                String::from("Arm"),
                String::from("StorageAccounts"),
                String::from("KeyVaults"),
                String::from("AI"),
            ],
            cost_review_defender_plans: vec![String::from("AppServices"), String::from("AI")],
            required_telemetry_tables: vec![
                String::from("AzureActivity"),
                String::from("AppServiceHTTPLogs"),
                String::from("AppServiceAuditLogs"),
                String::from("AzureMetrics"),
                String::from("SigninLogs"),
                String::from("AuditLogs"),
                String::from("AADServicePrincipalSignInLogs"),
                String::from("AzureDiagnostics"),
            ],
            dedup_window_ms: TEN_MINUTES_MS,
            approved_aoai_skus: Vec::new(),
            business_hours_weekdays_only: true,
            al06_alert_non_privileged_unallowlisted: false,
            budget_alert_percent_thresholds: vec![50, 80, 100],
            default_rollout_mode: MandatoryRolloutMode::Shadow,
            control_rollout_modes: BTreeMap::new(),
            allowed_disk_export_callers: Vec::new(),
            high_cost_vm_size_prefixes: DEFAULT_HIGH_COST_VM_SIZE_PREFIXES
                .map(String::from)
                .to_vec(),
            approved_high_cost_compute_callers: Vec::new(),
            min_log_retention_days: DEFAULT_MIN_LOG_RETENTION_DAYS,
            mass_delete_threshold_10m: DEFAULT_MASS_DELETE_THRESHOLD_10M,
            privileged_directory_roles: DEFAULT_PRIVILEGED_DIRECTORY_ROLES
                .map(String::from)
                .to_vec(),
            normal_work_reviewed: false,
            reviewed_groups: BTreeSet::new(),
        }
    }
}

/// Complete telemetry input bundle for evaluating every mandatory control.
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
    pub entra_risk_events: Vec<EntraRiskEventSample>,
    pub entra_ca_policy_events: Vec<EntraCaPolicyAuditEvent>,
    pub sp_audit_events: Vec<EntraSpAuditEvent>,
    pub sp_signin_samples: Vec<SpSignInSample>,
    pub kv_access_samples: Vec<KeyVaultAccessSample>,
    pub aoai_usage_samples: Vec<AoaiUsageWindowSample>,
    pub egress_flow_samples: Vec<EgressFlowSample>,
    /// Firewall threats, transfers to Azure addresses, and changes of the way to the internet.
    pub egress_evidence: EgressEvidence,
    pub cost_usage_spikes: Vec<CostUsageSpikeSample>,
    pub defender_postures: Vec<DefenderPlanPosture>,
    pub telemetry_table_health: Vec<TelemetryTableHealth>,
    /// Entra `AuditLogs` directory events for `ex-13`..`ex-15`.
    pub entra_directory_events: Vec<EntraDirectoryAuditEvent>,
    /// At least one subscription's Activity Log was read directly from the ARM management API this
    /// cycle, so a silent `AzureActivity` table is not a loss of Activity Log evidence.
    pub activity_log_direct_read: bool,
    /// Kinds of Entra records that are read from Microsoft Graph, so their empty tables lose nothing.
    pub identity_sources: IdentitySourceStatus,
    /// The whole Activity Log window of every monitored subscription was read this cycle, so an
    /// empty event list means "nothing happened" rather than "nothing was observed".
    pub activity_log_observed: bool,
    /// Every resource snapshot of this cycle was compared with an earlier one, so an empty delta
    /// list means "nothing changed".
    pub infra_drift_observed: bool,
    /// Controls whose log sources were read completely and are known to deliver. When set, a control
    /// that depends on such a source is `Compliant` only if it is listed here.
    pub observed_controls: Option<BTreeSet<String>>,
    /// `(time, caller, resource)` of the events under evaluation, in lowercase. The other events are
    /// there for correlation only and were judged before. `None` means that every event is new.
    pub current_arm_event_keys: Option<BTreeSet<(i64, String, String)>>,
}

/// Aggregated deterministic evaluation report across every mandatory control.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MandatoryMonitoringReport {
    pub evaluated_at_ms: i64,
    pub total_controls_registered: usize,
    pub violated_count: usize,
    pub abstained_count: usize,
    #[serde(default)]
    pub unobserved_count: usize,
    #[serde(default)]
    pub suppressed_duplicate_count: usize,
    pub high_priority_teams_sms_count: usize,
    pub medium_priority_teams_count: usize,
    pub weekly_drift_noncompliant_apps: Vec<String>,
    pub findings: Vec<MandatoryControlFinding>,
    pub control_statuses: BTreeMap<String, MandatoryEvaluationStatus>,
    #[serde(default)]
    pub policy_advisories: Vec<PolicyReadinessAdvisory>,
    /// Effective FDAI-layer rollout mode per control (`shadow` = record only, `active` = dispatch).
    #[serde(default)]
    pub control_rollout_modes: BTreeMap<String, MandatoryRolloutMode>,
    /// Number of `Violated` findings whose control is in shadow mode (notified with `[shadow]`).
    #[serde(default)]
    pub shadow_violation_count: usize,
    /// Abstained controls of which no record at all could be read, unlike those with a few undecided records.
    #[serde(default)]
    pub unread_controls: std::collections::BTreeSet<String>,
}

/// Evaluates every mandatory control deterministically with zero I/O.
#[must_use]
pub fn evaluate_mandatory_monitoring(
    input: &MandatoryMonitoringInput,
    policy: &MandatoryMonitoringPolicy,
) -> MandatoryMonitoringReport {
    let mut findings = Vec::new();
    let mut weekly_drift_apps = BTreeSet::new();

    // Section 1 (21 Activity Log controls) + Section 3 #3 (List key + RBAC correlation)
    // Extended tier: al-22..al-32, ex-12 (Activity Log) and ex-13..ex-15 (Entra directory audit)
    evaluate_activity_events(&input.arm_events, policy, &mut findings);
    evaluate_entra_directory_rules(&input.entra_directory_events, policy, &mut findings);

    // Section 2 (3 periodic execution/query controls)
    evaluate_periodic_controls(input, policy, &mut findings, &mut weekly_drift_apps);

    // Section 3 (remaining Identity, Network, Cost, Defender, Telemetry health controls)
    evaluate_extended_controls(input, policy, &mut findings);
    network_egress::evaluate_network_egress(
        &input.egress_evidence,
        &input.arm_events,
        policy.egress_high_volume_bytes,
        &mut findings,
    );

    // Before duplicates are merged: a late event would otherwise vanish in a newer, already judged one.
    if let Some(current) = &input.current_arm_event_keys {
        let before = findings_before(&input.arm_events, current, policy);
        findings.retain(|f| {
            concerns_current_event(f, current) || before.as_ref().is_some_and(|before| is_made_by_late_event(f, before))
        });
    }

    // Deterministic anti-over-alerting deduplication within policy.dedup_window_ms.
    let (mut findings, suppressed_duplicate_count) =
        deduplicate_findings(findings, policy.dedup_window_ms);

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
        mandatory_control_ids()
            .into_iter()
            .map(|id| {
                let initial = if is_control_input_observed(id, input) {
                    MandatoryEvaluationStatus::Compliant
                } else {
                    MandatoryEvaluationStatus::Unobserved
                };
                (String::from(id), initial)
            })
            .collect();

    for f in &findings {
        let entry = control_statuses
            .entry(f.control_id.clone())
            .or_insert(MandatoryEvaluationStatus::Unobserved);
        match (*entry, f.status) {
            (_, MandatoryEvaluationStatus::Violated) => *entry = MandatoryEvaluationStatus::Violated,
            (
                MandatoryEvaluationStatus::Compliant | MandatoryEvaluationStatus::Unobserved,
                MandatoryEvaluationStatus::Abstained,
            ) => {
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
    let unobserved_count = control_statuses
        .values()
        .filter(|&&s| s == MandatoryEvaluationStatus::Unobserved)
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

    let policy_advisories = collect_policy_advisories(policy);
    let control_rollout_modes: BTreeMap<String, MandatoryRolloutMode> = mandatory_control_ids()
        .into_iter()
        .map(|id| (String::from(id), policy.rollout_mode_for(id)))
        .collect();
    let shadow_violation_count = findings
        .iter()
        .filter(|f| {
            f.status == MandatoryEvaluationStatus::Violated
                && policy.rollout_mode_for(&f.control_id) == MandatoryRolloutMode::Shadow
        })
        .count();

    MandatoryMonitoringReport {
        evaluated_at_ms: input.now_ms,
        total_controls_registered: MANDATORY_CONTROL_COUNT,
        violated_count,
        abstained_count,
        unobserved_count,
        suppressed_duplicate_count,
        high_priority_teams_sms_count,
        medium_priority_teams_count,
        weekly_drift_noncompliant_apps: weekly_drift_apps.into_iter().collect(),
        findings,
        control_statuses,
        policy_advisories,
        control_rollout_modes,
        shadow_violation_count,
        unread_controls: std::collections::BTreeSet::new(),
    }
}

/// Returns `true` when telemetry relevant to `control_id` was actually supplied in `input`.
/// Prevents zero-input controls from silently appearing `Compliant` (false green).
fn is_control_input_observed(control_id: &str, input: &MandatoryMonitoringInput) -> bool {
    if control_id.starts_with("fdai.mon.al-")
        || control_id == "fdai.mon.ex-03"
        || control_id == "fdai.mon.ex-05"
        || control_id == "fdai.mon.ex-12"
    {
        return input.activity_log_observed || !input.arm_events.is_empty();
    }
    if let Some(observed) = &input.observed_controls {
        if LOG_SOURCE_CONTROLS.contains(&control_id) {
            return observed.contains(control_id);
        }
    }
    match control_id {
        "fdai.mon.pq-01" => !input.app_traffic_samples.is_empty(),
        "fdai.mon.pq-02" => input.infra_drift_observed || !input.infra_drift_deltas.is_empty(),
        "fdai.mon.pq-03" => {
            // A deployment says nothing about the settings and files this control also checks.
            !input.weekly_app_config_samples.is_empty()
                || !input.kudu_artifact_snapshots.is_empty()
        }
        "fdai.mon.ex-01" => !input.entra_signins.is_empty() || !input.entra_risk_events.is_empty(),
        "fdai.mon.ex-02" => {
            !input.entra_signins.is_empty() || !input.entra_ca_policy_events.is_empty()
        }
        "fdai.mon.ex-04" => !input.egress_flow_samples.is_empty(),
        "fdai.mon.ex-06" => !input.cost_usage_spikes.is_empty(),
        "fdai.mon.ex-07" => !input.sp_audit_events.is_empty(),
        "fdai.mon.ex-08" => !input.sp_signin_samples.is_empty(),
        "fdai.mon.ex-09" => !input.kv_access_samples.is_empty(),
        "fdai.mon.ex-10" => !input.aoai_usage_samples.is_empty(),
        "fdai.mon.ex-11" => !input.defender_postures.is_empty(),
        "fdai.mon.ex-13" | "fdai.mon.ex-14" | "fdai.mon.ex-15" => {
            !input.entra_directory_events.is_empty()
        }
        _ => false,
    }
}

/// Controls that are judged from Log Analytics tables alone.
pub const LOG_SOURCE_CONTROLS: [&str; 10] = [
    "fdai.mon.ex-01",
    "fdai.mon.ex-02",
    "fdai.mon.ex-04",
    "fdai.mon.ex-07",
    "fdai.mon.ex-08",
    "fdai.mon.ex-09",
    "fdai.mon.ex-10",
    "fdai.mon.ex-13",
    "fdai.mon.ex-14",
    "fdai.mon.ex-15",
];

fn evaluate_activity_events(events: &[MandatoryArmEvent], policy: &MandatoryMonitoringPolicy, out: &mut Vec<MandatoryControlFinding>) {
    evaluate_mandatory_activity_log_rules(events, policy, out);
    evaluate_extended_activity_log_rules(events, policy, out);
}

/// What the events that were judged before say without the current ones. `None` when every current event
/// is newer, because then it cannot change what an earlier one meant.
fn findings_before(
    events: &[MandatoryArmEvent],
    current: &BTreeSet<(i64, String, String)>,
    policy: &MandatoryMonitoringPolicy,
) -> Option<Vec<MandatoryControlFinding>> {
    let is_current = |ev: &MandatoryArmEvent| {
        let resource = ev.resource_id.trim().trim_end_matches('/').to_ascii_lowercase();
        current.contains(&(ev.timestamp_ms, ev.caller.trim().to_ascii_lowercase(), resource))
    };
    let oldest = current.first()?.0;
    let judged: Vec<MandatoryArmEvent> = events.iter().filter(|ev| !is_current(ev)).cloned().collect();
    if judged.iter().all(|ev| ev.timestamp_ms < oldest) {
        return None;
    }
    let mut before = Vec::new();
    evaluate_activity_events(&judged, policy, &mut before);
    Some(before)
}

/// Rules that count or join events look back from the newest one. When an older event is read later, a
/// newer one that was judged already can turn out to be a part of something. Nobody was told of that.
fn is_made_by_late_event(f: &MandatoryControlFinding, before: &[MandatoryControlFinding]) -> bool {
    f.status == MandatoryEvaluationStatus::Violated
        && !before.iter().any(|told| {
            told.control_id == f.control_id
                && told.status == f.status
                && told.event_time_ms == f.event_time_ms
                && told.priority <= f.priority
                && told.target_resource.eq_ignore_ascii_case(&f.target_resource)
                && told.actor.eq_ignore_ascii_case(&f.actor)
                // A run of deletions that turns out to be longer completes its alert.
                && (f.control_id != "fdai.mon.ex-12" || told.evidence == f.evidence)
        })
}

/// Whether a finding is about an event under evaluation, not about one that was judged before.
fn concerns_current_event(f: &MandatoryControlFinding, current: &BTreeSet<(i64, String, String)>) -> bool {
    // An event that could not be judged stays open. It is never alerted, and dropping it would turn
    // missing evidence into `Compliant`.
    if f.status == MandatoryEvaluationStatus::Abstained {
        return true;
    }
    let actor = f.actor.trim().to_ascii_lowercase();
    // Mass deletion is about a 10-minute window, not one event: any current event of the same
    // caller inside that window (records can arrive out of order) makes it current.
    if f.control_id == "fdai.mon.ex-12" {
        let window = f.event_time_ms.saturating_sub(TEN_MINUTES_MS)..=f.event_time_ms;
        let deleted_for = mass_deletion::deleted_for(f);
        return current
            .iter()
            .any(|(at, caller, _)| window.contains(at) && (*caller == actor || deleted_for.contains(&caller.as_str())));
    }
    if !f.control_id.starts_with("fdai.mon.al-") && f.control_id != "fdai.mon.ex-03" {
        return true;
    }
    let resource = f.target_resource.trim().trim_end_matches('/').to_ascii_lowercase();
    current
        .iter()
        .any(|(at, caller, r)| *at == f.event_time_ms && *caller == actor && (r.is_empty() || *r == resource))
}

/// Evidence lines a finding may hold before later duplicates only raise `suppressed_duplicates`.
const MAX_MERGED_EVIDENCE: usize = 24;

/// Consolidates repeated identical `(control_id, status, target_resource, actor)` findings within
/// `dedup_window_ms` so bursty telemetry never creates alert storms (over-alerting) while preserving
/// highest priority/severity and recording `suppressed_duplicates=N` in evidence.
fn deduplicate_findings(
    findings: Vec<MandatoryControlFinding>,
    dedup_window_ms: i64,
) -> (Vec<MandatoryControlFinding>, usize) {
    if dedup_window_ms <= 0 || findings.len() <= 1 {
        return (findings, 0);
    }
    let mut out: Vec<MandatoryControlFinding> = Vec::with_capacity(findings.len());
    let mut index_by_key: BTreeMap<(String, MandatoryEvaluationStatus, String, String), Vec<usize>> =
        BTreeMap::new();
    let mut dup_counts: BTreeMap<usize, usize> = BTreeMap::new();
    let mut total_suppressed = 0_usize;

    for finding in findings {
        let key = (
            finding.control_id.clone(),
            finding.status,
            finding.target_resource.trim().to_ascii_lowercase(),
            finding.actor.trim().to_ascii_lowercase(),
        );
        let merged_idx = index_by_key.get(&key).and_then(|indices| {
            indices.iter().copied().find(|&idx| {
                let prev_ts = out[idx].event_time_ms;
                finding.event_time_ms.abs_diff(prev_ts) <= dedup_window_ms as u64
            })
        });
        if let Some(idx) = merged_idx {
            total_suppressed += 1;
            *dup_counts.entry(idx).or_insert(0) += 1;
            // Preserve the highest priority / direct SMS escalation and newest timestamp.
            if finding.priority < out[idx].priority {
                out[idx].priority = finding.priority;
                out[idx].severity = finding.severity;
                out[idx].channel = finding.channel;
            }
            if finding.direct_azure_alert_sms {
                out[idx].direct_azure_alert_sms = true;
            }
            if finding.event_time_ms > out[idx].event_time_ms {
                out[idx].event_time_ms = finding.event_time_ms;
            }
            // Different operations on one target (e.g. purge then delete) and different egress
            // destinations stay visible, up to a readable amount.
            for item in finding.evidence {
                if ["op=", "destination="].iter().any(|p| item.starts_with(p))
                    && out[idx].evidence.len() < MAX_MERGED_EVIDENCE
                    && !out[idx].evidence.contains(&item)
                {
                    out[idx].evidence.push(item);
                }
            }
        } else {
            let idx = out.len();
            out.push(finding);
            index_by_key.entry(key).or_default().push(idx);
        }
    }

    for (idx, count) in dup_counts {
        out[idx]
            .evidence
            .push(format!("suppressed_duplicates={count}"));
    }

    (out, total_suppressed)
}

/// Returns every mandatory control ID in canonical order: core first, then extended.
#[must_use]
pub fn mandatory_control_ids() -> Vec<&'static str> {
    MANDATORY_CORE_CONTROL_IDS
        .iter()
        .chain(MANDATORY_EXTENDED_CONTROL_IDS.iter())
        .copied()
        .collect()
}

/// Tier of a mandatory control, or `None` for an unknown ID (exact, lowercase).
#[must_use]
pub fn mandatory_control_tier(control_id: &str) -> Option<MandatoryControlTier> {
    if MANDATORY_CORE_CONTROL_IDS.contains(&control_id) {
        Some(MandatoryControlTier::Core)
    } else if MANDATORY_EXTENDED_CONTROL_IDS.contains(&control_id) {
        Some(MandatoryControlTier::Extended)
    } else {
        None
    }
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
    let in_hours = h >= policy.kst_business_hours_start && h < policy.kst_business_hours_end;
    in_hours && (!policy.business_hours_weekdays_only || kst_weekday(utc_ms) < 5)
}

/// Returns the KST (UTC+09:00) weekday for a UTC epoch-ms timestamp: `0` = Monday .. `6` = Sunday.
#[must_use]
pub fn kst_weekday(utc_ms: i64) -> u8 {
    let days = utc_ms.saturating_add(KST_OFFSET_MS).div_euclid(86_400_000);
    // 1970-01-01 was a Thursday (index 3 when Monday = 0).
    (days + 3).rem_euclid(7) as u8
}

pub(crate) fn contains_ci(list: &[String], needle: &str) -> bool {
    let n = needle.trim();
    if n.is_empty() {
        return false;
    }
    list.iter().any(|item| item.trim().eq_ignore_ascii_case(n))
}

pub(crate) fn lookup_ci_set<'a>(
    map: &'a BTreeMap<String, BTreeSet<String>>,
    key: &str,
) -> Option<&'a BTreeSet<String>> {
    let k = key.trim();
    if k.is_empty() {
        return None;
    }
    let lower = k.to_ascii_lowercase();
    if let Some(found) = map.get(&lower) {
        return Some(found);
    }
    map.iter()
        .find(|(mk, _)| mk.trim().eq_ignore_ascii_case(k))
        .map(|(_, v)| v)
}

pub(crate) fn lookup_ci_u64(map: &BTreeMap<String, u64>, key: &str) -> Option<u64> {
    let k = key.trim();
    if k.is_empty() {
        return None;
    }
    let lower = k.to_ascii_lowercase();
    if let Some(&v) = map.get(&lower) {
        return Some(v);
    }
    map.iter()
        .find(|(mk, _)| mk.trim().eq_ignore_ascii_case(k))
        .map(|(_, &v)| v)
}

/// Actor-IP novelty for `al-04` / `al-19` / `ex-03` / `ex-08`.
///
/// Semantics (unchanged): an empty / unspecified IP is never new; an actor with a baseline entry
/// is new only when the IP is absent from it; an actor WITHOUT an entry counts as new only when
/// `known_ips_by_actor` is populated for someone (i.e. baselines exist but this actor is unseen).
/// When the whole map is empty the signal is inactive (readiness advisory
/// `empty_actor_ip_baseline`), unlike `ex-09` / `ex-10`, which emit explicit `Abstained`
/// findings with `abstain_reason=baseline_warmup` for missing per-resource baselines.
pub(crate) fn is_new_ip_for_actor(
    policy: &MandatoryMonitoringPolicy,
    actor: &str,
    ip: &str,
) -> bool {
    let ip_trim = ip.trim();
    if ip_trim.is_empty() || ip_trim == "0.0.0.0" || ip_trim == "::" {
        return false;
    }
    match lookup_ci_set(&policy.known_ips_by_actor, actor) {
        Some(known) => !known.iter().any(|k| k.eq_ignore_ascii_case(ip_trim)),
        None => !policy.known_ips_by_actor.is_empty(),
    }
}
