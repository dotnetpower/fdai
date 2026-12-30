// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Section 2 (`fdai.mon.pq-01`..`pq-03`) Periodic Execution/Query evaluators &
//! Section 3 (`fdai.mon.ex-01`..`ex-11`) Identity, Network, Cost, Telemetry Health, and Defender evaluators.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::subscription_security_shield::account_alerts::{ALERT_SCORE, CRITICAL_SCORE};
use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::subscription_security::AttackPathSeverity;
use serde::{Deserialize, Serialize};

use super::super::entra_advanced_detectors::is_single_factor_auth;
use super::super::entra_signin_detector::evaluate_entra_signin_records;
use super::activity_log_rules::{
    ipv4_in_cidr, is_internet_open_nsg_prefix, is_internet_open_sql_fw, parse_ipv4_u32,
};
use super::{
    contains_ci, is_kst_off_hours, is_new_ip_for_actor, lookup_ci_set, MandatoryControlFinding,
    MandatoryEvaluationStatus, MandatoryMonitoringInput, MandatoryMonitoringPolicy,
    MandatoryNotificationChannel, MandatoryPriority,
};

/// Benign 6-character web/code words starting with `i` that otherwise collide with `^i[0-9a-z]{5}\b`.
const BENIGN_I5_WEB_WORDS: [&str; 16] = [
    "images", "import", "inline", "insert", "iframe", "ignore", "inputs", "issuer", "italic",
    "indent", "inform", "invite", "invoke", "intent", "impact", "income",
];

/// Section 2 #1: App Service / Slot traffic & resource telemetry sample with 14-day same-hour baseline.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppServiceTrafficSample {
    pub resource_id: String,
    pub subscription_id: String,
    pub is_slot_or_staging: bool,
    pub is_stopped: bool,
    pub timestamp_ms: i64,
    pub requests_count: u64,
    pub http_log_count: u64,
    pub bytes_sent: u64,
    pub bytes_sent_14d_avg: u64,
    pub cpu_time_ms: u64,
    pub cpu_time_14d_avg_ms: u64,
    pub app_connections: u64,
    pub app_connections_14d_avg: u64,
    pub baseline_sample_days: u16,
}

/// Section 2 #2: Periodic infrastructure/configuration drift delta detected from ARG + Activity Log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InfraDriftKind {
    SlotCreated { slot_name: String },
    ServerFarmsSubnetDelegationAdded { subnet_name: String },
    BasicAuthEnabled { channel: String }, // "scm" or "ftp"
    NsgInternetAllowAdded { source_prefix: String },
    SqlFirewallOpenAdded { start_ip: String, end_ip: String },
    /// Open before the firewall was read for the first time.
    DatabaseAlreadyOpen { start_ip: String, end_ip: String },
    PublicIpCreated,
    PaasPublicAccessEnabled { resource_type: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfraDriftDelta {
    pub resource_id: String,
    pub subscription_id: String,
    pub timestamp_ms: i64,
    pub caller: String,
    pub caller_ip: String,
    pub kind: InfraDriftKind,
}

/// Section 2 #3 ①: App deployment event (zip deploy, Kudu deploy, VFS file write).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppDeploymentEvent {
    pub resource_id: String,
    pub subscription_id: String,
    pub timestamp_ms: i64,
    pub caller: String,
    pub caller_ip: String,
    pub method: String, // "zip_deploy", "kudu_deploy", "vfs_file_write"
}

/// Section 2 #3 ②: Weekly App Service configuration drift check sample.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppServiceConfigDriftSample {
    pub resource_id: String,
    pub subscription_id: String,
    pub website_run_from_package: String,
    pub scm_basic_auth_enabled: bool,
}

/// Section 2 #3 ③: Optional Read-Only Kudu VFS/WebJobs/Processes/Trace probe snapshot.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KuduArtifactProbeSnapshot {
    pub resource_id: String,
    pub subscription_id: String,
    pub timestamp_ms: i64,
    pub is_stopped: bool,
    pub new_wwwroot_or_webjobs_files: Vec<String>,
    pub observed_webjobs: Vec<String>,
    pub running_processes: Vec<String>,
    pub new_trace_files: Vec<String>,
}

/// Section 3 #1 (P2-2): Entra Identity Protection P2 (`AADUserRiskEvents`) risk event sample.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntraRiskEventSample {
    pub timestamp_ms: i64,
    pub user_principal_name: String,
    pub ip_address: String,
    pub risk_event_type: String, // e.g. "impossibleTravel", "unfamiliarFeatures", "leakedCredentials", "anonymousIPAddress"
    pub risk_level: String,      // "high", "medium", "low"
    pub risk_state: String,      // "atRisk", "confirmedCompromised", "dismissed", "remediated"
}

/// Section 3 #2 (P2-2): Entra Directory Audit event for Conditional Access policy tampering.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntraCaPolicyAuditEvent {
    pub timestamp_ms: i64,
    pub actor: String,
    pub source_ip: String,
    pub policy_name: String,
    pub operation: String, // e.g. "Update conditional access policy", "Delete conditional access policy"
    #[serde(default)]
    pub result_status: String,
}

/// Section 3 #7: Entra Directory Audit event for Service Principal credential/owner/consent changes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntraSpAuditEvent {
    pub timestamp_ms: i64,
    pub actor: String,
    pub source_ip: String,
    pub target_sp_id: String,
    pub operation: String,
    #[serde(default)]
    pub result_status: String,
    /// The record lists the keys before and after, and none was added.
    #[serde(default)]
    pub no_key_added: bool,
}

/// Section 3 #8: Entra Service Principal / Managed Identity sign-in log row.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpSignInSample {
    pub timestamp_ms: i64,
    pub sp_id: String,
    pub source_ip: String,
    pub resource_name: String,
    pub baseline_sample_days: u16,
    #[serde(default)]
    pub is_managed_identity: bool,
    /// Set when the sign-in used a token of another issuer (OIDC federation) instead of a secret.
    #[serde(default)]
    pub federated_credential_id: String,
    /// This identity signed in from this address before.
    #[serde(default)]
    pub address_seen_before: bool,
    /// This identity comes from ever new addresses, as hosted build machines do.
    #[serde(default)]
    pub addresses_change: bool,
}

/// Section 3 #9: Key Vault diagnostic secret/key/certificate access window sample.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyVaultAccessSample {
    pub timestamp_ms: i64,
    pub vault_id: String,
    pub subscription_id: String,
    pub caller: String,
    /// Entra object ID of the caller when the log carries it. The service allowlist holds object IDs,
    /// while `caller` prefers the user or application name.
    #[serde(default)]
    pub caller_object_id: String,
    pub source_ip: String,
    pub secret_read_count: u64,
    #[serde(default)]
    pub operation_name: String,
    /// Days of caller history collected for this vault's baseline. `None` = unknown (treated as
    /// established when `known_kv_callers` has an entry for the vault).
    #[serde(default)]
    pub baseline_sample_days: Option<u32>,
}

/// Section 3 #10: Azure OpenAI usage/error/new-IP/new-caller sample.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AoaiUsageWindowSample {
    pub timestamp_ms: i64,
    pub resource_id: String,
    pub subscription_id: String,
    pub caller_ip: String,
    #[serde(default)]
    pub caller_identity: String,
    pub total_tokens: u64,
    pub baseline_tokens_avg: u64,
    pub total_requests: u64,
    pub baseline_requests_avg: u64,
    pub http_401_count: u64,
    pub http_429_count: u64,
    pub baseline_sample_days: u16,
    /// Highest token count of the last hours that was a jump by itself (`0` = none). The jump was
    /// reported then, so it is reported again only when it doubles.
    #[serde(default)]
    pub jump_tokens_before: u64,
    /// Like `jump_tokens_before`, for requests.
    #[serde(default)]
    pub jump_requests_before: u64,
    /// Like `jump_tokens_before`, for 401 and 429 answers together.
    #[serde(default)]
    pub error_burst_before: u64,
}

/// What stands out in one window of Azure OpenAI use, compared with the same hour of earlier days.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AoaiUsageJump {
    pub tokens: bool,
    pub requests: bool,
    pub errors: bool,
}

/// Judges one window alone, whether or not the jump was reported before.
#[must_use]
pub fn aoai_usage_jump(sample: &AoaiUsageWindowSample, policy: &MandatoryMonitoringPolicy) -> AoaiUsageJump {
    let known = sample.baseline_sample_days >= policy.baseline_min_days;
    AoaiUsageJump {
        tokens: known
            && exceeds_multiplier_or_floor(
                sample.total_tokens,
                sample.baseline_tokens_avg,
                policy.aoai_spike_multiplier_x100,
                policy.aoai_tokens_zero_floor,
                policy.aoai_tokens_min_signal,
            ),
        requests: known
            && exceeds_multiplier_or_floor(
                sample.total_requests,
                sample.baseline_requests_avg,
                policy.aoai_spike_multiplier_x100,
                policy.aoai_requests_zero_floor,
                policy.aoai_requests_min_signal,
            ),
        errors: sample.http_401_count.saturating_add(sample.http_429_count) >= policy.aoai_error_burst_threshold,
    }
}

/// Section 3 #4: Outbound internet egress sample (Firewall / VNet Flow Logs / DNS / NAT / App VNet Route).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EgressFlowSample {
    pub timestamp_ms: i64,
    pub source_resource_id: String,
    pub subscription_id: String,
    pub destination: String,
    pub bytes_sent: u64,
    pub vnet_route_all_disabled: bool,
    pub telemetry_source: String, // "azure_firewall", "vnet_flow_log", "dns_analytics", "nat_gateway", "app_vnet_audit"
}

/// Section 3 #6: Short-term high-cost usage/budget spike sample.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CostUsageSpikeSample {
    pub timestamp_ms: i64,
    pub resource_id: String,
    pub subscription_id: String,
    pub metric_name: String,
    pub current_value: u64,
    pub threshold_value: u64,
    pub budget_percent_used: Option<u32>,
}

/// Actor of `ex-11` plan posture findings.
pub const DEFENDER_PLAN_AUDITOR_ACTOR: &str = "defender-plan-auditor";
/// Actor of `pq-03` weekly configuration drift findings.
pub const WEEKLY_CONFIG_DRIFT_ACTOR: &str = "weekly-config-drift-auditor";

/// `true` for a finding that describes a current state, not an event. Its `event_time_ms` is the
/// evaluation time, so it must not make an unchanged state look new on every run.
#[must_use]
pub fn is_posture_finding(finding: &MandatoryControlFinding) -> bool {
    matches!(
        finding.actor.as_str(),
        DEFENDER_PLAN_AUDITOR_ACTOR | WEEKLY_CONFIG_DRIFT_ACTOR
    )
}

/// Section 3 #11: Defender for Cloud plan posture snapshot per subscription.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefenderPlanPosture {
    pub subscription_id: String,
    pub enabled_standard_plans: Vec<String>,
}

/// P2-1 Telemetry Healthcheck: 24-hour row count for a required Log Analytics table.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelemetryTableHealth {
    pub table_name: String,
    pub subscription_id: String,
    pub row_count_24h: u64,
}

/// Pure-Rust zero-dependency matcher for exact lowercase regex `^i[0-9a-z]{5}\b` on the file basename.
#[must_use]
pub fn is_suspicious_i5_filename(path_or_name: &str) -> bool {
    is_suspicious_i5_filename_with_options(path_or_name, false)
}

/// Configurable matcher for `^i[0-9a-z]{5}\b` (with optional case-insensitive matching and
/// benign common web-word FP exclusion such as `images.png`, `import.py`, `inline.css`).
#[must_use]
pub fn is_suspicious_i5_filename_with_options(path_or_name: &str, case_insensitive: bool) -> bool {
    let base = path_or_name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path_or_name)
        .trim();
    let bytes = base.as_bytes();
    if bytes.len() < 6 {
        return false;
    }
    let first_ok = if case_insensitive {
        bytes[0] == b'i' || bytes[0] == b'I'
    } else {
        bytes[0] == b'i'
    };
    if !first_ok {
        return false;
    }
    let body_ok = if case_insensitive {
        bytes[1..6].iter().all(|b| b.is_ascii_alphanumeric())
    } else {
        bytes[1..6]
            .iter()
            .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase())
    };
    if !body_ok {
        return false;
    }
    // Word boundary `\b`: end of string or next byte is not ASCII alphanumeric or `_`
    if bytes.len() > 6 {
        let next = bytes[6];
        if next.is_ascii_alphanumeric() || next == b'_' {
            return false;
        }
    }
    // Suppress benign 6-character English/web asset basenames (e.g. `images.png`, `import.py`)
    let prefix6 = base[..6].to_ascii_lowercase();
    !BENIGN_I5_WEB_WORDS.contains(&prefix6.as_str())
}

fn has_suspicious_script_ext(path_or_name: &str) -> bool {
    let lower = path_or_name.trim().to_ascii_lowercase();
    lower.ends_with(".py") || lower.ends_with(".ps1") || lower.ends_with(".sh")
}

/// Exact-token/basename suspicious process matcher avoiding substring FPs (e.g. `ssh-agent` != `sh`).
fn is_suspicious_kudu_process(proc_name: &str) -> bool {
    let base = proc_name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(proc_name)
        .trim()
        .to_ascii_lowercase();
    let stem = base.strip_suffix(".exe").unwrap_or(&base);
    if stem.is_empty() {
        return false;
    }
    // Prefix family matches for versioned interpreters (`python`, `python3`, `python3.11`, `powershell`, `pwsh`)
    if stem == "python"
        || stem.starts_with("python2")
        || stem.starts_with("python3")
        || stem == "bash"
        || stem == "powershell"
        || stem == "pwsh"
    {
        return true;
    }
    matches!(
        stem,
        "sh" | "dash" | "zsh" | "curl" | "wget" | "nc" | "ncat" | "netcat" | "socat" | "xmrig" | "kdevtmpfsi"
    )
}

/// Dynamic spike evaluator closing BOTH zero-baseline FN (`baseline == 0 && current >= zero_floor`)
/// and micro-traffic FP (`baseline > 0 && current < min_signal`).
pub(crate) fn exceeds_multiplier_or_floor(
    current: u64,
    baseline: u64,
    multiplier_x100: u32,
    zero_floor: u64,
    min_signal: u64,
) -> bool {
    if current == 0 {
        return false;
    }
    if baseline == 0 {
        return zero_floor > 0 && current >= zero_floor;
    }
    if current < min_signal {
        return false;
    }
    let lhs = u128::from(current).saturating_mul(100);
    let rhs = u128::from(baseline).saturating_mul(u128::from(multiplier_x100));
    lhs >= rhs
}

fn is_audit_failure(result_status: &str) -> bool {
    let s = result_status.trim().to_ascii_lowercase();
    !s.is_empty() && (s == "failure" || s == "failed" || s == "timeout")
}

/// Microsoft services that every Azure workload calls: sign-in, resource management, the public image
/// registry, package and price lists, log queries, and the platform's own agents. One host serves all customers, so nobody can
/// keep data of their own there. Hosts that can belong to a customer (storage, apps, Microsoft Graph,
/// Application Insights) stay out on purpose. The same list is in the `ex-04` query in Terraform.
pub(crate) const MICROSOFT_PLATFORM_HOSTS: &[&str] = &[
    "login.microsoftonline.com",
    "login.microsoft.com",
    "login.windows.net",
    "sts.windows.net",
    "management.azure.com",
    "mcr.microsoft.com",
    "prices.azure.com",
    "learn.microsoft.com",
    "api.msrc.microsoft.com",
    "packages.microsoft.com",
    "packages.aks.azure.com",
    "identity.azure.net",
    "api.loganalytics.io",
    "prod.warm.ingest.monitor.core.windows.net",
    "gcs.prod.monitoring.core.windows.net",
];

/// Whether the policy, or the list of Microsoft platform addresses, allows traffic to `dest`.
#[must_use]
pub fn is_allowed_egress_target(dest: &str, policy: &MandatoryMonitoringPolicy) -> bool {
    let d = dest.trim().to_ascii_lowercase();
    if d.is_empty() {
        return true;
    }
    // Strip optional `:port` suffix from NTANetAnalytics / Firewall destination tokens.
    let host = d.split(':').next().unwrap_or(&d).trim();
    if host.is_empty() {
        return true;
    }
    let configured = policy.allowed_egress_destinations.iter().map(String::as_str);
    let domain_allowed = configured.chain(MICROSOFT_PLATFORM_HOSTS.iter().copied()).any(|allow| {
        let a = allow.trim().to_ascii_lowercase();
        !a.is_empty() && (host == a || host.ends_with(&format!(".{a}")))
    });
    if domain_allowed {
        return true;
    }
    if parse_ipv4_u32(host).is_some() {
        return policy
            .allowed_egress_cidrs
            .iter()
            .any(|cidr| ipv4_in_cidr(host, cidr));
    }
    false
}

/// `true` for a public IPv4 address outside the configured internal ranges, or an IPv6 address that is
/// not loopback, unique local, or link local. Text that is not an address is never external.
fn is_external_ip(ip: &str, policy: &MandatoryMonitoringPolicy) -> bool {
    match ip.trim().parse::<core::net::IpAddr>() {
        Ok(core::net::IpAddr::V4(_)) => !is_internal_or_azure_ip(ip, policy),
        Ok(core::net::IpAddr::V6(v6)) => match v6.to_ipv4_mapped() {
            Some(v4) => !is_internal_or_azure_ip(&v4.to_string(), policy),
            None => {
                let first = v6.segments()[0];
                !(v6.is_loopback()
                    || v6.is_unspecified()
                    || first & 0xfe00 == 0xfc00
                    || first & 0xffc0 == 0xfe80)
            }
        },
        Err(_) => false,
    }
}

fn is_internal_or_azure_ip(ip: &str, policy: &MandatoryMonitoringPolicy) -> bool {
    let trimmed = ip.trim();
    if trimmed.is_empty() {
        return true;
    }
    policy
        .azure_internal_ip_cidrs
        .iter()
        .any(|cidr| ipv4_in_cidr(trimmed, cidr))
}

/// Controls that lose their input when `table_name` stops receiving rows.
fn telemetry_table_control_ids(table_name: &str) -> &'static [&'static str] {
    match table_name.trim().to_ascii_lowercase().as_str() {
        "appservicehttplogs" | "azuremetrics" => &["fdai.mon.pq-01"],
        "appserviceauditlogs" => &["fdai.mon.pq-03"],
        "signinlogs" | "aadnoninteractiveusersigninlogs" | "aaduserriskevents" => &["fdai.mon.ex-01"],
        "auditlogs" => &["fdai.mon.ex-07"],
        "aadserviceprincipalsigninlogs" | "aadmanagedidentitysigninlogs" => &["fdai.mon.ex-08"],
        "azurediagnostics" => &["fdai.mon.ex-09", "fdai.mon.ex-10"],
        "azfwapplicationrule" | "ntanetanalytics" => &["fdai.mon.ex-04"],
        _ => &["fdai.mon.al-14"],
    }
}

/// Evaluates Section 2 (`fdai.mon.pq-01`, `pq-02`, `pq-03`).
pub fn evaluate_periodic_controls(
    input: &MandatoryMonitoringInput,
    policy: &MandatoryMonitoringPolicy,
    out: &mut Vec<MandatoryControlFinding>,
    weekly_drift_apps: &mut BTreeSet<String>,
) {
    // PQ-01: Stopped app traffic/CPU & KST 00:00~06:00 3x spike (including slots & staging)
    let mut pq01_warmup_abstained: BTreeSet<String> = BTreeSet::new();
    for sample in &input.app_traffic_samples {
        let stopped_activity = sample.requests_count >= 1
            || sample.http_log_count >= 1
            || sample.cpu_time_ms >= 1_000;
        if sample.is_stopped && stopped_activity {
            out.push(MandatoryControlFinding {
                control_id: String::from("fdai.mon.pq-01"),
                priority: MandatoryPriority::High,
                severity: AttackPathSeverity::Critical,
                channel: MandatoryNotificationChannel::TeamsSms,
                direct_azure_alert_sms: false,
                status: MandatoryEvaluationStatus::Violated,
                actor: String::from("stopped-app-watchdog"),
                source_ip: String::new(),
                target_resource: sample.resource_id.clone(),
                subscription_id: sample.subscription_id.clone(),
                event_time_ms: sample.timestamp_ms,
                title_en: format!(
                    "Stopped App Service/slot observed traffic or CPU (requests={}, http_logs={}, cpu_ms={}, slot={})",
                    sample.requests_count, sample.http_log_count, sample.cpu_time_ms, sample.is_slot_or_staging
                ),
                title_ko: format!(
                    "Stopped 상태 앱(슬롯={})에서 요청 또는 CPU가 발생했습니다 (Requests={}, HTTP로그={}, CPU={}ms).",
                    sample.is_slot_or_staging, sample.requests_count, sample.http_log_count, sample.cpu_time_ms
                ),
                evidence: vec![
                    format!("requests={}", sample.requests_count),
                    format!("http_logs={}", sample.http_log_count),
                    format!("cpu_ms={}", sample.cpu_time_ms),
                    format!("is_slot={}", sample.is_slot_or_staging),
                ],
                governance_proposal_hint: None,
            });
        }

        let off_hours = is_kst_off_hours(sample.timestamp_ms, policy);
        if sample.baseline_sample_days < policy.baseline_min_days {
            // During <14d warmup the ② dynamic same-hour baseline cannot be evaluated at ANY hour.
            // Off-hours absolute floor breaches still fire; otherwise emit ONE abstained finding
            // per app/slot (`abstain_reason=baseline_warmup`) instead of a silent compliant.
            let mut warmup_floor_hits = Vec::new();
            if off_hours {
                // Avoid FP storms on normal busy apps by triggering only on zero-baseline apps
                // breaching the floor OR non-zero apps surging >= max(5x floor, 5x partial avg) (BUG-08).
                if policy.off_hours_bytes_sent_zero_floor > 0
                    && ((sample.bytes_sent_14d_avg == 0
                        && sample.bytes_sent >= policy.off_hours_bytes_sent_zero_floor)
                        || (sample.bytes_sent_14d_avg > 0
                            && sample.bytes_sent
                                >= policy
                                    .off_hours_bytes_sent_zero_floor
                                    .saturating_mul(5)
                                    .max(sample.bytes_sent_14d_avg.saturating_mul(5))))
                {
                    warmup_floor_hits.push(format!("BytesSent={} (warmup_floor)", sample.bytes_sent));
                }
                if policy.off_hours_cpu_time_zero_floor_ms > 0
                    && ((sample.cpu_time_14d_avg_ms == 0
                        && sample.cpu_time_ms >= policy.off_hours_cpu_time_zero_floor_ms)
                        || (sample.cpu_time_14d_avg_ms > 0
                            && sample.cpu_time_ms
                                >= policy
                                    .off_hours_cpu_time_zero_floor_ms
                                    .saturating_mul(5)
                                    .max(sample.cpu_time_14d_avg_ms.saturating_mul(5))))
                {
                    warmup_floor_hits.push(format!("CpuTime={}ms (warmup_floor)", sample.cpu_time_ms));
                }
                if policy.off_hours_connections_zero_floor > 0
                    && ((sample.app_connections_14d_avg == 0
                        && sample.app_connections >= policy.off_hours_connections_zero_floor)
                        || (sample.app_connections_14d_avg > 0
                            && sample.app_connections
                                >= policy
                                    .off_hours_connections_zero_floor
                                    .saturating_mul(5)
                                    .max(sample.app_connections_14d_avg.saturating_mul(5))))
                {
                    warmup_floor_hits.push(format!("AppConnections={} (warmup_floor)", sample.app_connections));
                }
            }
            if !warmup_floor_hits.is_empty() {
                out.push(MandatoryControlFinding {
                    control_id: String::from("fdai.mon.pq-01"),
                    priority: MandatoryPriority::High,
                    severity: AttackPathSeverity::Critical,
                    channel: MandatoryNotificationChannel::TeamsSms,
                    direct_azure_alert_sms: false,
                    status: MandatoryEvaluationStatus::Violated,
                    actor: String::from("off-hours-anomaly-detector"),
                    source_ip: String::new(),
                    target_resource: sample.resource_id.clone(),
                    subscription_id: sample.subscription_id.clone(),
                    event_time_ms: sample.timestamp_ms,
                    title_en: format!(
                        "Off-hours (00:00-06:00 KST) absolute surge during baseline warmup (slot={})",
                        sample.is_slot_or_staging
                    ),
                    title_ko: format!(
                        "심야(00:00~06:00 KST) 기준선 수집 중 절대 하한선 초과 급증이 탐지되었습니다 (slot={}).",
                        sample.is_slot_or_staging
                    ),
                    evidence: warmup_floor_hits,
                    governance_proposal_hint: None,
                });
            } else if pq01_warmup_abstained.insert(sample.resource_id.trim().to_ascii_lowercase()) {
                out.push(MandatoryControlFinding {
                    control_id: String::from("fdai.mon.pq-01"),
                    priority: MandatoryPriority::Medium,
                    severity: AttackPathSeverity::Medium,
                    channel: MandatoryNotificationChannel::TeamsOnly,
                    direct_azure_alert_sms: false,
                    status: MandatoryEvaluationStatus::Abstained,
                    actor: String::from("baseline-collector"),
                    source_ip: String::new(),
                    target_resource: sample.resource_id.clone(),
                    subscription_id: sample.subscription_id.clone(),
                    event_time_ms: sample.timestamp_ms,
                    title_en: format!(
                        "PQ-01 (2) same-hour baseline still warming up ({}/{} days); dynamic spike evaluation abstained",
                        sample.baseline_sample_days, policy.baseline_min_days
                    ),
                    title_ko: format!(
                        "심야 동시간대 2주 기준선 수집 중 ({}/{}일)으로 평가를 보류(abstained)합니다.",
                        sample.baseline_sample_days, policy.baseline_min_days
                    ),
                    evidence: vec![
                        String::from("abstain_reason=baseline_warmup"),
                        format!("baseline_days={}", sample.baseline_sample_days),
                        format!("baseline_min_days={}", policy.baseline_min_days),
                        format!("kst_off_hours={off_hours}"),
                    ],
                    governance_proposal_hint: None,
                });
            }
        } else if off_hours {
            let mut spiked_metrics = Vec::new();
            if exceeds_multiplier_or_floor(
                sample.bytes_sent,
                sample.bytes_sent_14d_avg,
                policy.off_hours_spike_multiplier_x100,
                policy.off_hours_bytes_sent_zero_floor,
                policy.off_hours_bytes_sent_min_signal,
            ) {
                spiked_metrics.push(format!(
                    "BytesSent={} (avg={})",
                    sample.bytes_sent, sample.bytes_sent_14d_avg
                ));
            }
            if exceeds_multiplier_or_floor(
                sample.cpu_time_ms,
                sample.cpu_time_14d_avg_ms,
                policy.off_hours_spike_multiplier_x100,
                policy.off_hours_cpu_time_zero_floor_ms,
                policy.off_hours_cpu_time_min_signal_ms,
            ) {
                spiked_metrics.push(format!(
                    "CpuTime={}ms (avg={}ms)",
                    sample.cpu_time_ms, sample.cpu_time_14d_avg_ms
                ));
            }
            if exceeds_multiplier_or_floor(
                sample.app_connections,
                sample.app_connections_14d_avg,
                policy.off_hours_spike_multiplier_x100,
                policy.off_hours_connections_zero_floor,
                policy.off_hours_connections_min_signal,
            ) {
                spiked_metrics.push(format!(
                    "AppConnections={} (avg={})",
                    sample.app_connections, sample.app_connections_14d_avg
                ));
            }
            if !spiked_metrics.is_empty() {
                out.push(MandatoryControlFinding {
                    control_id: String::from("fdai.mon.pq-01"),
                    priority: MandatoryPriority::High,
                    severity: AttackPathSeverity::Critical,
                    channel: MandatoryNotificationChannel::TeamsSms,
                    direct_azure_alert_sms: false,
                    status: MandatoryEvaluationStatus::Violated,
                    actor: String::from("off-hours-anomaly-detector"),
                    source_ip: String::new(),
                    target_resource: sample.resource_id.clone(),
                    subscription_id: sample.subscription_id.clone(),
                    event_time_ms: sample.timestamp_ms,
                    title_en: format!(
                        "Off-hours (00:00-06:00 KST) >=3x or floor-breach spike on App Service/slot (slot={})",
                        sample.is_slot_or_staging
                    ),
                    title_ko: format!(
                        "심야(00:00~06:00 KST) App Service/슬롯(slot={}) 메트릭이 2주 동시간대 평균 3배 이상(또는 무트래픽 하한선 초과) 급증했습니다.",
                        sample.is_slot_or_staging
                    ),
                    evidence: spiked_metrics,
                    governance_proposal_hint: None,
                });
            }
        }
    }

    // PQ-02: Periodic config/network/slot/PaaS-public drift + caller CI/CD elevation
    for delta in &input.infra_drift_deltas {
        let is_ci = contains_ci(&policy.cicd_principals, &delta.caller);
        let priority = if !is_ci {
            MandatoryPriority::High
        } else {
            MandatoryPriority::Medium
        };
        let (triggered, en, ko, ev) = match &delta.kind {
            InfraDriftKind::SlotCreated { slot_name } => {
                let is_restore = slot_name.to_ascii_lowercase().starts_with("restore-");
                let approved = contains_ci(&policy.approved_slot_names, slot_name);
                (
                    is_restore || !approved,
                    format!("Unapproved or restore-* deployment slot `{slot_name}` created"),
                    format!("비승인 또는 restore-* 배포 슬롯(`{slot_name}`)이 생성되었습니다."),
                    vec![format!("slot={slot_name}"), format!("is_ci={is_ci}")],
                )
            }
            InfraDriftKind::ServerFarmsSubnetDelegationAdded { subnet_name } => (
                true,
                format!("New Microsoft.Web/serverFarms subnet delegation added on `{subnet_name}`"),
                format!("서브넷(`{subnet_name}`)에 Microsoft.Web/serverFarms 위임이 새로 추가되었습니다."),
                vec![format!("subnet={subnet_name}"), format!("is_ci={is_ci}")],
            ),
            InfraDriftKind::BasicAuthEnabled { channel } => (
                true,
                format!("App Service {channel} Basic Auth switched from false to true"),
                format!("App Service {channel} Basic Auth가 false에서 true로 전환되었습니다."),
                vec![format!("channel={channel}"), format!("is_ci={is_ci}")],
            ),
            InfraDriftKind::NsgInternetAllowAdded { source_prefix } => (
                is_internet_open_nsg_prefix(source_prefix),
                format!("NSG internet-open allow rule added (source=`{source_prefix}`)"),
                format!("NSG 인터넷 허용 규칙(`{source_prefix}`)이 추가되었습니다."),
                vec![format!("source={source_prefix}"), format!("is_ci={is_ci}")],
            ),
            InfraDriftKind::DatabaseAlreadyOpen { start_ip, end_ip } => (
                is_internet_open_sql_fw(start_ip, end_ip),
                format!("DB firewall is already open to the internet ({start_ip}..{end_ip})"),
                format!("DB 방화벽이 이미 인터넷에 열려 있습니다({start_ip}~{end_ip})."),
                vec![format!("range={start_ip}..{end_ip}")],
            ),
            // A cache without any rule lets every address in.
            InfraDriftKind::SqlFirewallOpenAdded { start_ip, end_ip }
                if !delta.resource_id.to_ascii_lowercase().contains("/firewallrules/") =>
            (
                is_internet_open_sql_fw(start_ip, end_ip),
                String::from("Database without a firewall rule is open to every internet address"),
                String::from("방화벽 규칙이 없어 모든 인터넷 주소에서 접속할 수 있습니다."),
                vec![format!("range={start_ip}..{end_ip}"), format!("is_ci={is_ci}")],
            ),
            InfraDriftKind::SqlFirewallOpenAdded { start_ip, end_ip } => (
                is_internet_open_sql_fw(start_ip, end_ip),
                format!("DB firewall internet-open rule added ({start_ip}..{end_ip})"),
                format!("DB 방화벽 인터넷 개방 규칙({start_ip}~{end_ip})이 추가되었습니다."),
                vec![format!("range={start_ip}..{end_ip}"), format!("is_ci={is_ci}")],
            ),
            InfraDriftKind::PublicIpCreated => (
                true,
                String::from("New Public IP address provisioned"),
                String::from("신규 Public IP가 생성되었습니다."),
                vec![format!("is_ci={is_ci}")],
            ),
            InfraDriftKind::PaasPublicAccessEnabled { resource_type } => (
                true,
                format!("PaaS publicNetworkAccess enabled on `{resource_type}`"),
                format!("PaaS 리소스(`{resource_type}`)의 퍼블릭 네트워크 액세스가 활성화되었습니다."),
                vec![format!("resource_type={resource_type}"), format!("is_ci={is_ci}")],
            ),
        };
        if triggered {
            out.push(MandatoryControlFinding {
                control_id: String::from("fdai.mon.pq-02"),
                priority,
                severity: priority.to_attack_path_severity(),
                channel: priority.default_channel(),
                direct_azure_alert_sms: false,
                status: MandatoryEvaluationStatus::Violated,
                actor: delta.caller.clone(),
                source_ip: delta.caller_ip.clone(),
                target_resource: delta.resource_id.clone(),
                subscription_id: delta.subscription_id.clone(),
                event_time_ms: delta.timestamp_ms,
                title_en: en,
                title_ko: ko,
                evidence: ev,
                governance_proposal_hint: None,
            });
        }
    }

    // PQ-03 ①: Non-CI/CD deployment (zip deploy, Kudu deploy, VFS file write)
    for dep in &input.app_deployments {
        if !contains_ci(&policy.cicd_principals, &dep.caller) {
            out.push(MandatoryControlFinding {
                control_id: String::from("fdai.mon.pq-03"),
                priority: MandatoryPriority::High,
                severity: AttackPathSeverity::Critical,
                channel: MandatoryNotificationChannel::TeamsSms,
                direct_azure_alert_sms: false,
                status: MandatoryEvaluationStatus::Violated,
                actor: dep.caller.clone(),
                source_ip: dep.caller_ip.clone(),
                target_resource: dep.resource_id.clone(),
                subscription_id: dep.subscription_id.clone(),
                event_time_ms: dep.timestamp_ms,
                title_en: format!("Non-CI/CD deployment (`{}`) executed on App Service", dep.method),
                title_ko: format!("비-CI/CD 호출자의 앱 배포(`{}`)가 탐지되었습니다.", dep.method),
                evidence: vec![format!("method={}", dep.method), format!("caller={}", dep.caller)],
                governance_proposal_hint: None,
            });
        }
    }

    // PQ-03 ②: Weekly config drift inventory (WEBSITE_RUN_FROM_PACKAGE != 1 or SCM Basic Auth == true)
    for cfg in &input.weekly_app_config_samples {
        let pkg_drift = cfg.website_run_from_package.trim() != "1";
        if pkg_drift || cfg.scm_basic_auth_enabled {
            weekly_drift_apps.insert(cfg.resource_id.clone());
            out.push(MandatoryControlFinding {
                control_id: String::from("fdai.mon.pq-03"),
                priority: MandatoryPriority::Medium,
                severity: AttackPathSeverity::High,
                channel: MandatoryNotificationChannel::TeamsOnly,
                direct_azure_alert_sms: false,
                status: MandatoryEvaluationStatus::Violated,
                actor: String::from(WEEKLY_CONFIG_DRIFT_ACTOR),
                source_ip: String::new(),
                target_resource: cfg.resource_id.clone(),
                subscription_id: cfg.subscription_id.clone(),
                event_time_ms: input.now_ms,
                title_en: format!(
                    "Weekly App Service settings check found a change (WEBSITE_RUN_FROM_PACKAGE=`{}`, scm_basic_auth={})",
                    cfg.website_run_from_package, cfg.scm_basic_auth_enabled
                ),
                title_ko: format!(
                    "주간 설정 이탈 점검: WEBSITE_RUN_FROM_PACKAGE!=1(`{}`) 또는 SCM Basic Auth=true({}) 앱입니다.",
                    cfg.website_run_from_package, cfg.scm_basic_auth_enabled
                ),
                evidence: vec![
                    format!("WEBSITE_RUN_FROM_PACKAGE={}", cfg.website_run_from_package),
                    format!("scm_basic_auth={}", cfg.scm_basic_auth_enabled),
                ],
                governance_proposal_hint: None,
            });
        }
    }

    // PQ-03 ③: Optional Kudu artifact / WebJobs / Process / Stopped trace scan (Opt-in)
    let pq03_evaluated = !input.app_deployments.is_empty()
        || !input.weekly_app_config_samples.is_empty()
        || !input.kudu_artifact_snapshots.is_empty();
    if !policy.enable_kudu_artifact_probe {
        // Never a silent compliant: whenever PQ-03 is evaluated, the disabled ③ sub-check is
        // surfaced as an explicit abstention.
        if pq03_evaluated {
            out.push(MandatoryControlFinding {
                control_id: String::from("fdai.mon.pq-03"),
                priority: MandatoryPriority::Medium,
                severity: AttackPathSeverity::Low,
                channel: MandatoryNotificationChannel::TeamsOnly,
                direct_azure_alert_sms: false,
                status: MandatoryEvaluationStatus::Abstained,
                actor: String::from("kudu-artifact-probe"),
                source_ip: String::new(),
                target_resource: String::from("kudu-probe-opt-in"),
                subscription_id: String::new(),
                event_time_ms: input.now_ms,
                title_en: String::from("Optional Kudu artifact/process probe disabled by policy (Opt-in)"),
                title_ko: String::from("선택 항목(Kudu 파일·WebJobs·프로세스·trace) 프로브가 정책상 비활성화(Opt-in) 상태입니다."),
                evidence: vec![
                    String::from("abstain_reason=kudu_probe_disabled"),
                    String::from("sub_check=pq-03(3)"),
                    String::from("enable_kudu_artifact_probe=false"),
                ],
                governance_proposal_hint: None,
            });
        }
    } else {
        for snap in &input.kudu_artifact_snapshots {
            let mut hits = Vec::new();
            for f in &snap.new_wwwroot_or_webjobs_files {
                if has_suspicious_script_ext(f) {
                    hits.push(format!("new_script_file={f}"));
                }
                if is_suspicious_i5_filename_with_options(f, policy.i5_filename_case_insensitive) {
                    hits.push(format!("suspicious_i5_filename={f}"));
                }
            }
            for job in &snap.observed_webjobs {
                if !contains_ci(&policy.approved_webjobs, job) {
                    hits.push(format!("unapproved_webjob={job}"));
                }
            }
            for proc_name in &snap.running_processes {
                if is_suspicious_kudu_process(proc_name) {
                    hits.push(format!("suspicious_process={proc_name}"));
                }
            }
            if snap.is_stopped && !snap.new_trace_files.is_empty() {
                hits.push(format!("stopped_app_new_traces={}", snap.new_trace_files.join(",")));
            }
            if !hits.is_empty() {
                out.push(MandatoryControlFinding {
                    control_id: String::from("fdai.mon.pq-03"),
                    priority: MandatoryPriority::High,
                    severity: AttackPathSeverity::Critical,
                    channel: MandatoryNotificationChannel::TeamsSms,
                    direct_azure_alert_sms: false,
                    status: MandatoryEvaluationStatus::Violated,
                    actor: String::from("kudu-artifact-probe"),
                    source_ip: String::new(),
                    target_resource: snap.resource_id.clone(),
                    subscription_id: snap.subscription_id.clone(),
                    event_time_ms: snap.timestamp_ms,
                    title_en: format!(
                        "Suspicious App Service runtime artifact/process detected ({} indicator(s))",
                        hits.len()
                    ),
                    title_ko: format!(
                        "App Service 내부 의심 파일·WebJobs·프로세스·trace 징후 {}건이 탐지되었습니다.",
                        hits.len()
                    ),
                    evidence: hits,
                    governance_proposal_hint: None,
                });
            }
        }
    }
}

/// Evaluates Section 3 (`ex-01`, `ex-02`, `ex-04`, `ex-06`..`ex-11`) & telemetry silence healthcheck.
pub fn evaluate_extended_controls(
    input: &MandatoryMonitoringInput,
    policy: &MandatoryMonitoringPolicy,
    out: &mut Vec<MandatoryControlFinding>,
) {
    // P2-1: Telemetry table silence healthcheck -> mark silent pipelines `Abstained` instead of false green.
    for th in &input.telemetry_table_health {
        if input.activity_log_direct_read
            && th.table_name.trim().eq_ignore_ascii_case("AzureActivity")
        {
            continue;
        }
        if input.identity_sources.replaces_table(&th.table_name) {
            continue;
        }
        if th.row_count_24h != 0 || !contains_ci(&policy.required_telemetry_tables, &th.table_name) {
            continue;
        }
        for &cid in telemetry_table_control_ids(&th.table_name) {
            out.push(MandatoryControlFinding {
                control_id: String::from(cid),
                priority: MandatoryPriority::Medium,
                severity: AttackPathSeverity::Medium,
                channel: MandatoryNotificationChannel::TeamsOnly,
                direct_azure_alert_sms: false,
                status: MandatoryEvaluationStatus::Abstained,
                actor: String::from("telemetry-silence-watchdog"),
                source_ip: String::new(),
                target_resource: format!("log-analytics/table/{}", th.table_name),
                subscription_id: th.subscription_id.clone(),
                event_time_ms: input.now_ms,
                title_en: format!(
                    "Required telemetry table `{}` had 0 rows in last 24h (diagnostic silence)",
                    th.table_name
                ),
                title_ko: format!(
                    "필수 텔레메트리 테이블(`{}`)에 최근 24시간 적재 로그가 0건입니다 — 진단 설정·수집 단절 점검이 필요합니다.",
                    th.table_name
                ),
                evidence: vec![
                    format!("telemetry_silence_table={}", th.table_name),
                    String::from("row_count_24h=0"),
                ],
                governance_proposal_hint: Some(String::from("observability.verify_diagnostic_settings")),
            });
        }
    }

    // EX-01: Entra Sign-in anomaly (interactive/non-interactive + Identity Protection P2 risk events)
    if !input.entra_signins.is_empty() {
        let report = evaluate_entra_signin_records(&input.entra_signins, input.now_ms);
        for sig in report.signals {
            // A proven compromise, a grave sign, and a sign that needs others are not equally urgent.
            let (priority, severity, channel) = if sig.anomaly_score_x100 >= CRITICAL_SCORE {
                (MandatoryPriority::High, AttackPathSeverity::Critical, MandatoryNotificationChannel::TeamsSms)
            } else if sig.anomaly_score_x100 >= ALERT_SCORE {
                (MandatoryPriority::High, AttackPathSeverity::High, MandatoryNotificationChannel::TeamsSms)
            } else {
                (MandatoryPriority::Medium, AttackPathSeverity::Medium, MandatoryNotificationChannel::TeamsOnly)
            };
            out.push(MandatoryControlFinding {
                control_id: String::from("fdai.mon.ex-01"),
                priority,
                severity,
                channel,
                direct_azure_alert_sms: false,
                status: MandatoryEvaluationStatus::Violated,
                actor: sig.actor_id,
                source_ip: String::new(),
                target_resource: sig.target_node_id,
                subscription_id: String::new(),
                event_time_ms: sig.event_time_ms,
                title_en: format!("Entra sign-in anomaly detected ({})", sig.signal_id),
                title_ko: format!("Entra 로그인 이상 탐지 ({})", sig.detail),
                evidence: vec![sig.detail],
                governance_proposal_hint: None,
            });
        }

        // EX-02: Successful single-factor sign-in without MFA + Break-Glass emergency separation
        for rec in input.entra_signins.iter().filter(|r| !r.is_context()) {
            let upn = rec.user_principal_name.trim();
            if upn.is_empty() {
                continue;
            }
            let succeeded = rec.error_code == Some(0);
            // Nobody uses a break-glass account in normal work, so a failed attempt matters as well.
            if contains_ci(&policy.break_glass_accounts, upn) {
                let (did_en, did_ko) = if succeeded {
                    ("sign-in", "로그인이")
                } else {
                    ("failed sign-in attempt", "실패한 로그인 시도가")
                };
                out.push(MandatoryControlFinding {
                    control_id: String::from("fdai.mon.ex-02"),
                    priority: MandatoryPriority::High,
                    severity: AttackPathSeverity::Critical,
                    channel: MandatoryNotificationChannel::TeamsSms,
                    direct_azure_alert_sms: true,
                    status: MandatoryEvaluationStatus::Violated,
                    actor: rec.user_principal_name.clone(),
                    source_ip: rec.ip_address.clone(),
                    target_resource: rec.app_display_name.clone(),
                    subscription_id: String::new(),
                    event_time_ms: rec.timestamp_ms,
                    title_en: format!("Emergency Break-Glass account {did_en} observed"),
                    title_ko: format!("비상(Break-Glass) 계정의 {did_ko} 즉시 탐지되었습니다."),
                    evidence: vec![
                        String::from("break_glass=true"),
                        format!("succeeded={succeeded}"),
                        format!("auth_req={}", rec.authentication_requirement),
                    ],
                    governance_proposal_hint: None,
                });
                continue;
            }
            if succeeded && is_single_factor_auth(rec) {
                // Exclude benign OS/device broker apps from single-factor FP noise (Break-Glass handled above).
                let app_lc = rec.app_display_name.trim().to_ascii_lowercase();
                if matches!(
                    app_lc.as_str(),
                    "windows sign in"
                        | "microsoft authentication broker"
                        | "device registration service"
                ) {
                    continue;
                }
                out.push(MandatoryControlFinding {
                    control_id: String::from("fdai.mon.ex-02"),
                    priority: MandatoryPriority::High,
                    severity: AttackPathSeverity::Critical,
                    channel: MandatoryNotificationChannel::TeamsSms,
                    direct_azure_alert_sms: false,
                    status: MandatoryEvaluationStatus::Violated,
                    actor: rec.user_principal_name.clone(),
                    source_ip: rec.ip_address.clone(),
                    target_resource: rec.app_display_name.clone(),
                    subscription_id: String::new(),
                    event_time_ms: rec.timestamp_ms,
                    title_en: String::from("Successful Entra sign-in without MFA (single-factor exception)"),
                    title_ko: String::from("MFA 없이 성공한 단일 인증 로그인 예외가 탐지되었습니다."),
                    evidence: vec![format!("auth_req={}", rec.authentication_requirement)],
                    governance_proposal_hint: None,
                });
            }
        }
    }

    // EX-01 (P2-2): AADUserRiskEvents (Identity Protection P2), excluding dismissed/remediated FPs.
    for risk in &input.entra_risk_events {
        let state = risk.risk_state.trim().to_ascii_lowercase();
        if state == "dismissed" || state == "remediated" {
            continue;
        }
        let level = risk.risk_level.trim().to_ascii_lowercase();
        let rtype = risk.risk_event_type.trim().to_ascii_lowercase();
        let high_signal = level == "high"
            || level == "medium"
            || rtype.contains("impossibletravel")
            || rtype.contains("unfamiliarfeatures")
            || rtype.contains("leakedcredentials")
            || rtype.contains("anonymousipaddress")
            || rtype.contains("maliciousipaddress");
        if high_signal {
            out.push(MandatoryControlFinding {
                control_id: String::from("fdai.mon.ex-01"),
                priority: MandatoryPriority::High,
                severity: AttackPathSeverity::Critical,
                channel: MandatoryNotificationChannel::TeamsSms,
                direct_azure_alert_sms: false,
                status: MandatoryEvaluationStatus::Violated,
                actor: risk.user_principal_name.clone(),
                source_ip: risk.ip_address.clone(),
                target_resource: String::from("entra-id/identity-protection"),
                subscription_id: String::new(),
                event_time_ms: risk.timestamp_ms,
                title_en: format!(
                    "Entra Identity Protection risk event (`{}`, level={}, state={})",
                    risk.risk_event_type, risk.risk_level, risk.risk_state
                ),
                title_ko: format!(
                    "Entra Identity Protection 위험 이벤트 탐지 (`{}`, 위험도={}, 상태={}).",
                    risk.risk_event_type, risk.risk_level, risk.risk_state
                ),
                evidence: vec![
                    format!("risk_event={}", risk.risk_event_type),
                    format!("risk_level={}", risk.risk_level),
                    format!("risk_state={}", risk.risk_state),
                ],
                governance_proposal_hint: None,
            });
        }
    }

    // EX-02 (P2-2): Conditional Access policy tamper/delete/disable (Immediate High)
    for ca in &input.entra_ca_policy_events {
        if is_audit_failure(&ca.result_status) {
            continue;
        }
        let op = ca.operation.trim().to_ascii_lowercase();
        if op.contains("conditional access policy")
            && (op.contains("update") || op.contains("delete") || op.contains("disable"))
        {
            out.push(MandatoryControlFinding {
                control_id: String::from("fdai.mon.ex-02"),
                priority: MandatoryPriority::High,
                severity: AttackPathSeverity::Critical,
                channel: MandatoryNotificationChannel::TeamsSms,
                direct_azure_alert_sms: true,
                status: MandatoryEvaluationStatus::Violated,
                actor: ca.actor.clone(),
                source_ip: ca.source_ip.clone(),
                target_resource: ca.policy_name.clone(),
                subscription_id: String::new(),
                event_time_ms: ca.timestamp_ms,
                title_en: format!(
                    "Conditional Access policy modified or deleted (`{}` on `{}`)",
                    ca.operation, ca.policy_name
                ),
                title_ko: format!(
                    "조건부 액세스(CA) 정책 변경·삭제가 발생 즉시 탐지되었습니다 (`{}`, 정책=`{}`).",
                    ca.operation, ca.policy_name
                ),
                evidence: vec![
                    format!("operation={}", ca.operation),
                    format!("policy={}", ca.policy_name),
                ],
                governance_proposal_hint: None,
            });
        }
    }

    // EX-04: Outbound internet egress (supports both NTANetAnalytics "ip|stats ip2|stats" & "ip1|ip2",
    // FQDN+CIDR allowlist, high volume, App vnetRouteAll=false)
    for flow in &input.egress_flow_samples {
        let mut dest_tokens: Vec<&str> = Vec::new();
        for space_part in flow.destination.split_whitespace() {
            let trimmed = space_part.trim();
            if trimmed.is_empty() {
                continue;
            }
            if trimmed.contains('|') {
                // NTANetAnalytics format: "203.0.113.5|1|0|0|0|100|200" OR simple "ip1|ip2"
                for piece in trimmed.split('|') {
                    let p = piece.trim();
                    if p.is_empty() || p.chars().all(|c| c.is_ascii_digit()) {
                        continue;
                    }
                    dest_tokens.push(p);
                }
            } else {
                dest_tokens.push(trimmed);
            }
        }
        let unapproved_dests: Vec<&str> = dest_tokens
            .iter()
            .copied()
            .filter(|d| !is_allowed_egress_target(d, policy))
            .collect();
        let high_vol = flow.bytes_sent >= policy.egress_high_volume_bytes;
        if !unapproved_dests.is_empty() || high_vol || flow.vnet_route_all_disabled {
            let unapproved_summary = if unapproved_dests.is_empty() {
                flow.destination.clone()
            } else {
                unapproved_dests.join(",")
            };
            out.push(MandatoryControlFinding {
                control_id: String::from("fdai.mon.ex-04"),
                priority: MandatoryPriority::Medium,
                severity: AttackPathSeverity::High,
                channel: MandatoryNotificationChannel::TeamsOnly,
                direct_azure_alert_sms: false,
                status: MandatoryEvaluationStatus::Violated,
                actor: flow.telemetry_source.clone(),
                source_ip: String::new(),
                target_resource: flow.source_resource_id.clone(),
                subscription_id: flow.subscription_id.clone(),
                event_time_ms: flow.timestamp_ms,
                title_en: format!(
                    "Outbound internet egress anomaly (dest=`{unapproved_summary}`, bytes={}, vnet_route_all_disabled={})",
                    flow.bytes_sent, flow.vnet_route_all_disabled
                ),
                title_ko: format!(
                    "인터넷 방향 통신 이상 탐지 (목적지=`{unapproved_summary}`, 전송량={}B, VNet강제해제={}).",
                    flow.bytes_sent, flow.vnet_route_all_disabled
                ),
                evidence: vec![
                    format!("source={}", flow.telemetry_source),
                    format!("destination={unapproved_summary}"),
                    format!("bytes_sent={}", flow.bytes_sent),
                ],
                governance_proposal_hint: Some(String::from("network.egress_block_review")),
            });
        }
    }

    // EX-06: Short-term high-cost usage/budget spike -> governed containment proposal hint
    for spike in &input.cost_usage_spikes {
        let metric_breach = spike.threshold_value > 0 && spike.current_value >= spike.threshold_value;
        // Highest configured budget tier (default 50/80/100%) crossed by the observed percentage.
        let crossed_tier = spike.budget_percent_used.and_then(|p| {
            policy
                .budget_alert_percent_thresholds
                .iter()
                .copied()
                .filter(|&t| t > 0 && p >= t)
                .max()
        });
        let budget_breach = crossed_tier.is_some();
        if metric_breach || budget_breach {
            // Catalog priority is Medium; only the >=100% (budget exhausted) tier escalates to High.
            let priority = if crossed_tier.is_some_and(|t| t >= 100) {
                MandatoryPriority::High
            } else {
                MandatoryPriority::Medium
            };
            let tier_label = crossed_tier.map_or_else(|| String::from("none"), |t| format!("{t}"));
            out.push(MandatoryControlFinding {
                control_id: String::from("fdai.mon.ex-06"),
                priority,
                severity: priority.to_attack_path_severity(),
                channel: priority.default_channel(),
                direct_azure_alert_sms: false,
                status: MandatoryEvaluationStatus::Violated,
                actor: String::from("finops-usage-guard"),
                source_ip: String::new(),
                target_resource: spike.resource_id.clone(),
                subscription_id: spike.subscription_id.clone(),
                event_time_ms: spike.timestamp_ms,
                title_en: format!(
                    "Short-term high-cost usage/budget breach (`{}`={} vs threshold={})",
                    spike.metric_name, spike.current_value, spike.threshold_value
                ),
                title_ko: format!(
                    "단시간 고비용·사용량 임계 초과 (`{}`={}, 임계치={}, 예산={:?}%) — RiskGate 차단 검토가 필요합니다.",
                    spike.metric_name, spike.current_value, spike.threshold_value, spike.budget_percent_used
                ),
                evidence: vec![
                    format!("metric={}", spike.metric_name),
                    format!("current={}", spike.current_value),
                    format!("threshold={}", spike.threshold_value),
                    format!("metric_breach={metric_breach}"),
                    format!(
                        "budget_percent_used={}",
                        spike.budget_percent_used.map_or_else(|| String::from("none"), |p| p.to_string())
                    ),
                    format!("budget_tier_crossed={tier_label}"),
                ],
                governance_proposal_hint: Some(String::from("cost.governed_runbook_disable_proposal")),
            });
        }
    }

    // EX-07: Service Principal credential, Federated Identity Credential (OIDC), owner, & consent changes
    for ev in &input.sp_audit_events {
        if is_audit_failure(&ev.result_status) {
            continue;
        }
        let op = ev.operation.trim().to_ascii_lowercase();
        let risky = op.contains("add service principal credentials")
            // Entra writes `Update application – Certificates and secrets management` with an en dash.
            // It writes the same record for every new application, also without any key.
            || (op.contains("certificates and secrets") && !ev.no_key_added)
            || op.contains("add federated identity credential")
            || op.contains("update federated identity credential")
            || op.contains("add owner to service principal")
            || op.contains("add owner to application")
            || op.contains("consent to application")
            || op.contains("add delegated permission grant")
            // Letting a person or group use an app gives the app itself no new right.
            || (op.contains("add app role assignment") && !op.contains("to user") && !op.contains("to group"));
        if risky {
            out.push(MandatoryControlFinding {
                control_id: String::from("fdai.mon.ex-07"),
                priority: MandatoryPriority::High,
                severity: AttackPathSeverity::Critical,
                channel: MandatoryNotificationChannel::TeamsSms,
                direct_azure_alert_sms: false,
                status: MandatoryEvaluationStatus::Violated,
                actor: ev.actor.clone(),
                source_ip: ev.source_ip.clone(),
                target_resource: ev.target_sp_id.clone(),
                subscription_id: String::new(),
                event_time_ms: ev.timestamp_ms,
                title_en: format!("Service Principal credential/OIDC/owner/consent modified (`{}`)", ev.operation),
                title_ko: format!(
                    "서비스 주체 자격 증명·OIDC 페더레이션·소유자·앱 동의 변경(`{}`)이 탐지되었습니다.",
                    ev.operation
                ),
                evidence: vec![format!("operation={}", ev.operation)],
                governance_proposal_hint: None,
            });
        }
    }

    // EX-08: Service Principal & Managed Identity sign-in from non-baseline IP (plus warmup external IP for SPs)
    // One sign-in session asks for several resources; that is one thing to look at.
    let mut sp_signins: BTreeMap<(String, String), SpSignInSample> = BTreeMap::new();
    for sp in &input.sp_signin_samples {
        let key = (sp.sp_id.to_ascii_lowercase(), sp.source_ip.to_ascii_lowercase());
        sp_signins
            .entry(key)
            .and_modify(|s| {
                if !s.resource_name.split(", ").any(|r| r == sp.resource_name) && !sp.resource_name.is_empty() {
                    s.resource_name = format!("{}, {}", s.resource_name, sp.resource_name);
                }
                s.timestamp_ms = s.timestamp_ms.max(sp.timestamp_ms);
            })
            .or_insert_with(|| sp.clone());
    }
    for sp in sp_signins.values() {
        // A federated token is issued for one run and leaves no secret behind that could be used from
        // elsewhere. Where every run has another address, the address says nothing; who may issue
        // the token does, and EX-07 watches that.
        let federated = !sp.federated_credential_id.trim().is_empty();
        if federated && sp.addresses_change {
            continue;
        }
        if sp.baseline_sample_days < policy.baseline_min_days {
            // Managed identities sign in from Azure regional addresses, so only other principals count.
            if !sp.is_managed_identity && !federated && !sp.address_seen_before && is_external_ip(&sp.source_ip, policy) {
                out.push(MandatoryControlFinding {
                    control_id: String::from("fdai.mon.ex-08"),
                    priority: MandatoryPriority::Medium,
                    severity: AttackPathSeverity::High,
                    channel: MandatoryNotificationChannel::TeamsOnly,
                    direct_azure_alert_sms: false,
                    status: MandatoryEvaluationStatus::Violated,
                    actor: sp.sp_id.clone(),
                    source_ip: sp.source_ip.clone(),
                    target_resource: sp.resource_name.clone(),
                    subscription_id: String::new(),
                    event_time_ms: sp.timestamp_ms,
                    title_en: format!(
                        "New/warming Service Principal signed in from external IP `{}` (managed_identity={})",
                        sp.source_ip, sp.is_managed_identity
                    ),
                    title_ko: format!(
                        "기준선 수집 중 신규 서비스 주체가 비허용 외부 IP(`{}`)로 로그인했습니다 (MI={}).",
                        sp.source_ip, sp.is_managed_identity
                    ),
                    evidence: vec![
                        format!("ip={}", sp.source_ip),
                        format!("baseline_days={}", sp.baseline_sample_days),
                        format!("managed_identity={}", sp.is_managed_identity),
                    ],
                    governance_proposal_hint: None,
                });
            } else {
                out.push(MandatoryControlFinding {
                    control_id: String::from("fdai.mon.ex-08"),
                    priority: MandatoryPriority::Medium,
                    severity: AttackPathSeverity::Low,
                    channel: MandatoryNotificationChannel::TeamsOnly,
                    direct_azure_alert_sms: false,
                    status: MandatoryEvaluationStatus::Abstained,
                    actor: sp.sp_id.clone(),
                    source_ip: sp.source_ip.clone(),
                    target_resource: sp.resource_name.clone(),
                    subscription_id: String::new(),
                    event_time_ms: sp.timestamp_ms,
                    title_en: String::from("Service Principal IP baseline warming up"),
                    title_ko: String::from("서비스 주체 IP 기준선 수집 중으로 평가를 보류(abstained)합니다."),
                    evidence: vec![format!("baseline_days={}", sp.baseline_sample_days)],
                    governance_proposal_hint: None,
                });
            }
        } else if is_new_ip_for_actor(policy, &sp.sp_id, &sp.source_ip) {
            out.push(MandatoryControlFinding {
                control_id: String::from("fdai.mon.ex-08"),
                priority: MandatoryPriority::Medium,
                severity: AttackPathSeverity::High,
                channel: MandatoryNotificationChannel::TeamsOnly,
                direct_azure_alert_sms: false,
                status: MandatoryEvaluationStatus::Violated,
                actor: sp.sp_id.clone(),
                source_ip: sp.source_ip.clone(),
                target_resource: sp.resource_name.clone(),
                subscription_id: String::new(),
                event_time_ms: sp.timestamp_ms,
                title_en: format!(
                    "Service Principal signed in from non-baseline IP `{}` (managed_identity={})",
                    sp.source_ip, sp.is_managed_identity
                ),
                title_ko: format!(
                    "서비스 주체가 기준선에 없는 신규 IP(`{}`)로 로그인했습니다 (MI={}).",
                    sp.source_ip, sp.is_managed_identity
                ),
                evidence: vec![
                    format!("ip={}", sp.source_ip),
                    format!("managed_identity={}", sp.is_managed_identity),
                ],
                governance_proposal_hint: None,
            });
        }
    }

    // EX-09: Key Vault secret/key/cert/backup access anomaly (new caller or mass read)
    for kv in &input.kv_access_samples {
        let op_lc = kv.operation_name.trim().to_ascii_lowercase();
        let tracked_op = op_lc.is_empty()
            || matches!(
                op_lc.as_str(),
                "secretget"
                    | "secretlist"
                    | "keysign"
                    | "keydecrypt"
                    | "keyget"
                    | "certificateget"
                    | "keylist"
                    | "certificatelist"
                    | "secretbackup"
                    | "keybackup"
            );
        if !tracked_op {
            continue;
        }
        let is_service_allowlisted = [&kv.caller, &kv.caller_object_id]
            .into_iter()
            .any(|c| !c.trim().is_empty() && contains_ci(&policy.allowed_kv_service_callers, c));
        let vault_baseline = lookup_ci_set(&policy.known_kv_callers, &kv.vault_id);
        // New-caller novelty is only evaluable on an established 14-day baseline; a missing vault
        // baseline or a short sample window abstains instead of silently reporting "not new".
        let baseline_warmup = vault_baseline.is_none()
            || kv
                .baseline_sample_days
                .is_some_and(|d| d < u32::from(policy.baseline_min_days));
        let new_caller = !is_service_allowlisted
            && !baseline_warmup
            && vault_baseline
                .is_some_and(|known| !known.iter().any(|c| c.eq_ignore_ascii_case(kv.caller.trim())));
        let mass_read = kv.secret_read_count >= policy.kv_mass_read_threshold;
        if !new_caller && !mass_read && baseline_warmup && !is_service_allowlisted {
            out.push(MandatoryControlFinding {
                control_id: String::from("fdai.mon.ex-09"),
                priority: MandatoryPriority::Medium,
                severity: AttackPathSeverity::Low,
                channel: MandatoryNotificationChannel::TeamsOnly,
                direct_azure_alert_sms: false,
                status: MandatoryEvaluationStatus::Abstained,
                actor: kv.caller.clone(),
                source_ip: kv.source_ip.clone(),
                target_resource: kv.vault_id.clone(),
                subscription_id: kv.subscription_id.clone(),
                event_time_ms: kv.timestamp_ms,
                title_en: String::from("Key Vault caller baseline warming up; new-caller check abstained"),
                title_ko: String::from("Key Vault 호출자 기준선 수집 중으로 새 호출자 평가를 보류(abstained)합니다(대량 조회 탐지는 동작)."),
                evidence: vec![
                    String::from("abstain_reason=baseline_warmup"),
                    format!("vault_baseline_present={}", vault_baseline.is_some()),
                    format!(
                        "baseline_days={}",
                        kv.baseline_sample_days.map_or_else(|| String::from("unknown"), |d| d.to_string())
                    ),
                ],
                governance_proposal_hint: None,
            });
            continue;
        }
        if new_caller || mass_read {
            out.push(MandatoryControlFinding {
                control_id: String::from("fdai.mon.ex-09"),
                priority: MandatoryPriority::Medium,
                severity: AttackPathSeverity::High,
                channel: MandatoryNotificationChannel::TeamsOnly,
                direct_azure_alert_sms: false,
                status: MandatoryEvaluationStatus::Violated,
                actor: kv.caller.clone(),
                source_ip: kv.source_ip.clone(),
                target_resource: kv.vault_id.clone(),
                subscription_id: kv.subscription_id.clone(),
                event_time_ms: kv.timestamp_ms,
                title_en: format!(
                    "Key Vault access anomaly (op=`{}`, new_caller={new_caller}, reads={})",
                    if kv.operation_name.is_empty() { "SecretAccess" } else { &kv.operation_name },
                    kv.secret_read_count
                ),
                title_ko: format!(
                    "Key Vault 비밀·키·인증서 조회 이상 탐지 (작업=`{}`, 새호출자={new_caller}, 조회건수={}).",
                    if kv.operation_name.is_empty() { "SecretAccess" } else { &kv.operation_name },
                    kv.secret_read_count
                ),
                evidence: vec![
                    format!("operation={}", kv.operation_name),
                    format!("new_caller={new_caller}"),
                    format!("secret_reads={}", kv.secret_read_count),
                    format!("baseline_warmup={baseline_warmup}"),
                ],
                governance_proposal_hint: None,
            });
        }
    }

    // EX-10: AOAI usage anomaly (tokens/requests spike + floor, 401/429 burst, new IP or new PE caller identity)
    for aoai in &input.aoai_usage_samples {
        let ip_trim = aoai.caller_ip.trim();
        let ip_baseline = lookup_ci_set(&policy.known_aoai_ips, &aoai.resource_id);
        let caller_baseline = lookup_ci_set(&policy.known_aoai_callers, &aoai.resource_id);
        // Same rule as EX-09: novelty (new IP / new PE caller) needs an established baseline for
        // this resource; otherwise abstain. Token/request spikes and 401/429 bursts still fire.
        let baseline_warmup = aoai.baseline_sample_days < policy.baseline_min_days
            || (ip_baseline.is_none() && caller_baseline.is_none());
        let new_ip = !baseline_warmup
            && !ip_trim.is_empty()
            && ip_trim != "0.0.0.0"
            && ip_trim != "::"
            && ip_baseline
                .is_some_and(|known| !known.iter().any(|ip| ip.eq_ignore_ascii_case(ip_trim)));
        let new_caller_id = !baseline_warmup
            && !aoai.caller_identity.trim().is_empty()
            && caller_baseline.is_some_and(|known| {
                !known
                    .iter()
                    .any(|c| c.eq_ignore_ascii_case(aoai.caller_identity.trim()))
            });
        let jump = aoai_usage_jump(aoai, policy);
        // A jump that goes on was reported when it began. Only a doubling is news.
        let is_news = |now: u64, before: u64| before == 0 || now >= before.saturating_mul(2);
        let token_spike = jump.tokens && is_news(aoai.total_tokens, aoai.jump_tokens_before);
        let req_spike = jump.requests && is_news(aoai.total_requests, aoai.jump_requests_before);
        let error_burst = jump.errors
            && is_news(aoai.http_401_count.saturating_add(aoai.http_429_count), aoai.error_burst_before);
        let fired = token_spike || req_spike || error_burst || new_ip || new_caller_id;
        if !fired && baseline_warmup {
            out.push(MandatoryControlFinding {
                control_id: String::from("fdai.mon.ex-10"),
                priority: MandatoryPriority::Medium,
                severity: AttackPathSeverity::Low,
                channel: MandatoryNotificationChannel::TeamsOnly,
                direct_azure_alert_sms: false,
                status: MandatoryEvaluationStatus::Abstained,
                actor: if aoai.caller_identity.trim().is_empty() {
                    String::from("aoai-usage-guard")
                } else {
                    aoai.caller_identity.clone()
                },
                source_ip: aoai.caller_ip.clone(),
                target_resource: aoai.resource_id.clone(),
                subscription_id: aoai.subscription_id.clone(),
                event_time_ms: aoai.timestamp_ms,
                title_en: String::from("AOAI caller/IP baseline warming up; novelty checks abstained"),
                title_ko: String::from("AOAI 호출자·IP 기준선 수집 중으로 새 IP·새 호출자 평가를 보류(abstained)합니다(급증·401/429 탐지는 동작)."),
                evidence: vec![
                    String::from("abstain_reason=baseline_warmup"),
                    format!("baseline_days={}", aoai.baseline_sample_days),
                    format!("ip_baseline_present={}", ip_baseline.is_some()),
                    format!("caller_baseline_present={}", caller_baseline.is_some()),
                ],
                governance_proposal_hint: None,
            });
            continue;
        }
        if fired {
            out.push(MandatoryControlFinding {
                control_id: String::from("fdai.mon.ex-10"),
                priority: MandatoryPriority::High,
                severity: AttackPathSeverity::Critical,
                channel: MandatoryNotificationChannel::TeamsSms,
                direct_azure_alert_sms: false,
                status: MandatoryEvaluationStatus::Violated,
                actor: if aoai.caller_identity.trim().is_empty() {
                    String::from("aoai-usage-guard")
                } else {
                    aoai.caller_identity.clone()
                },
                source_ip: aoai.caller_ip.clone(),
                target_resource: aoai.resource_id.clone(),
                subscription_id: aoai.subscription_id.clone(),
                event_time_ms: aoai.timestamp_ms,
                title_en: format!(
                    "AOAI usage anomaly (token_spike={token_spike}, req_spike={req_spike}, 401/429={}/{}, new_ip={new_ip}, new_caller={new_caller_id})",
                    aoai.http_401_count, aoai.http_429_count
                ),
                title_ko: format!(
                    "AOAI 사용량 이상 탐지 (토큰급증={token_spike}, 요청급증={req_spike}, 401/429={}/{}, 새IP={new_ip}, 새호출자={new_caller_id}).",
                    aoai.http_401_count, aoai.http_429_count
                ),
                evidence: vec![
                    format!("tokens={}", aoai.total_tokens),
                    format!("requests={}", aoai.total_requests),
                    format!("http_401={}", aoai.http_401_count),
                    format!("http_429={}", aoai.http_429_count),
                    format!("new_ip={new_ip}"),
                    format!("new_caller={new_caller_id}"),
                    format!("baseline_warmup={baseline_warmup}"),
                ],
                governance_proposal_hint: None,
            });
        }
    }

    // EX-11: Defender for Cloud required plans active (AppServices, Arm, StorageAccounts, KeyVaults, AI).
    // A missing plan that still waits for a cost decision abstains: never compliant, never paged.
    for posture in &input.defender_postures {
        let (pending, missing): (Vec<String>, Vec<String>) = policy
            .required_defender_plans
            .iter()
            .filter(|req| !contains_ci(&posture.enabled_standard_plans, req))
            .cloned()
            .partition(|plan| contains_ci(&policy.cost_review_defender_plans, plan));
        if missing.is_empty() && pending.is_empty() {
            continue;
        }
        let pending_list = pending.join(", ");
        let mut finding = MandatoryControlFinding {
            control_id: String::from("fdai.mon.ex-11"),
            priority: MandatoryPriority::High,
            severity: AttackPathSeverity::Critical,
            channel: MandatoryNotificationChannel::TeamsSms,
            direct_azure_alert_sms: false,
            status: MandatoryEvaluationStatus::Violated,
            actor: String::from(DEFENDER_PLAN_AUDITOR_ACTOR),
            source_ip: String::new(),
            target_resource: format!("/subscriptions/{}", posture.subscription_id),
            subscription_id: posture.subscription_id.clone(),
            event_time_ms: input.now_ms,
            title_en: format!(
                "Required Defender for Cloud Standard plans missing: {}",
                missing.join(", ")
            ),
            title_ko: format!(
                "필수 Defender for Cloud 플랜이 미활성화 상태입니다 (누락: {}, 비용 확인 후 활성화 필요).",
                missing.join(", ")
            ),
            evidence: missing,
            governance_proposal_hint: Some(String::from("defender.enable_plans_cost_review")),
        };
        if finding.evidence.is_empty() {
            finding.priority = MandatoryPriority::Medium;
            finding.severity = AttackPathSeverity::Low;
            finding.channel = MandatoryNotificationChannel::TeamsOnly;
            finding.status = MandatoryEvaluationStatus::Abstained;
            finding.title_en =
                format!("Defender for Cloud plans are off pending a cost decision: {pending_list}");
            finding.title_ko = format!(
                "Defender for Cloud 플랜이 비용 검토 대기로 꺼져 있어 판단을 보류합니다 ({pending_list})."
            );
            finding
                .evidence
                .push(String::from("abstain_reason=defender_plan_cost_review_pending"));
        }
        if !pending.is_empty() {
            finding
                .evidence
                .push(format!("cost_review_pending={}", pending.join(",")));
        }
        out.push(finding);
    }
}

#[cfg(test)]
mod sign_in_severity_tests {
    use super::*;
    use crate::subscription_security_shield::EntraSignInRecord;

    #[test]
    fn a_sign_in_finding_is_as_urgent_as_what_it_proves() {
        let now_ms = 1_773_132_000_000;
        let refused = |i: i64| EntraSignInRecord {
            timestamp_ms: now_ms - 600_000 + i * 10_000,
            user_principal_name: format!("user{i}@contoso.example"),
            ip_address: String::from("203.0.113.7"),
            error_code: Some(50126),
            ..EntraSignInRecord::default()
        };
        let input = MandatoryMonitoringInput { now_ms, entra_signins: (0..12).map(refused).collect(), ..MandatoryMonitoringInput::default() };
        let mut out = Vec::new();
        evaluate_extended_controls(&input, &MandatoryMonitoringPolicy::default(), &mut out);
        let found: Vec<_> = out.iter().filter(|f| f.control_id == "fdai.mon.ex-01").collect();
        assert!(!found.is_empty());
        assert!(found.iter().all(|f| f.severity != AttackPathSeverity::Critical), "only failed attempts: {found:?}");
    }
}
