//! Section 2 (`fdai.mon.pq-01`..`pq-03`) Periodic Execution/Query evaluators &
//! Section 3 (`fdai.mon.ex-01`..`ex-11`) Identity, Network, Cost, and Defender evaluators.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeSet;

use fdai_contracts::subscription_security::AttackPathSeverity;
use serde::{Deserialize, Serialize};

use super::super::entra_advanced_detectors::is_single_factor_auth;
use super::super::entra_signin_detector::evaluate_entra_signin_records;
use super::activity_log_rules::is_internet_open_sql_fw;
use super::{
    contains_ci, is_kst_off_hours, is_new_ip_for_actor, MandatoryControlFinding,
    MandatoryEvaluationStatus, MandatoryMonitoringInput, MandatoryMonitoringPolicy,
    MandatoryNotificationChannel, MandatoryPriority,
};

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
    PublicIpCreated,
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

/// Section 3 #7: Entra Directory Audit event for Service Principal credential/owner/consent changes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntraSpAuditEvent {
    pub timestamp_ms: i64,
    pub actor: String,
    pub source_ip: String,
    pub target_sp_id: String,
    pub operation: String,
}

/// Section 3 #8: Entra Service Principal sign-in log row.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpSignInSample {
    pub timestamp_ms: i64,
    pub sp_id: String,
    pub source_ip: String,
    pub resource_name: String,
    pub baseline_sample_days: u16,
}

/// Section 3 #9: Key Vault diagnostic secret access window sample.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyVaultAccessSample {
    pub timestamp_ms: i64,
    pub vault_id: String,
    pub subscription_id: String,
    pub caller: String,
    pub source_ip: String,
    pub secret_read_count: u64,
}

/// Section 3 #10: Azure OpenAI usage/error/new-IP sample.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AoaiUsageWindowSample {
    pub timestamp_ms: i64,
    pub resource_id: String,
    pub subscription_id: String,
    pub caller_ip: String,
    pub total_tokens: u64,
    pub baseline_tokens_avg: u64,
    pub total_requests: u64,
    pub baseline_requests_avg: u64,
    pub http_401_count: u64,
    pub http_429_count: u64,
    pub baseline_sample_days: u16,
}

/// Section 3 #4: Outbound internet egress sample (Firewall / VNet Flow Logs / App VNet Route).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EgressFlowSample {
    pub timestamp_ms: i64,
    pub source_resource_id: String,
    pub subscription_id: String,
    pub destination: String,
    pub bytes_sent: u64,
    pub vnet_route_all_disabled: bool,
    pub telemetry_source: String, // "azure_firewall", "vnet_flow_log", "dns_analytics", "app_vnet_audit"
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

/// Section 3 #11: Defender for Cloud plan posture snapshot per subscription.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefenderPlanPosture {
    pub subscription_id: String,
    pub enabled_standard_plans: Vec<String>,
}

/// Pure-Rust zero-dependency matcher for regex `^i[0-9a-z]{5}\b` on the file basename.
#[must_use]
pub fn is_suspicious_i5_filename(path_or_name: &str) -> bool {
    let base = path_or_name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path_or_name)
        .trim();
    let bytes = base.as_bytes();
    if bytes.len() < 6 {
        return false;
    }
    if bytes[0] != b'i' {
        return false;
    }
    if !bytes[1..6]
        .iter()
        .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase())
    {
        return false;
    }
    // Word boundary `\b`: end of string or next byte is not ASCII alphanumeric or `_`
    if bytes.len() == 6 {
        return true;
    }
    let next = bytes[6];
    !(next.is_ascii_alphanumeric() || next == b'_')
}

fn has_suspicious_script_ext(path_or_name: &str) -> bool {
    let lower = path_or_name.trim().to_ascii_lowercase();
    lower.ends_with(".py") || lower.ends_with(".ps1") || lower.ends_with(".sh")
}

fn exceeds_multiplier_x100(current: u64, baseline: u64, multiplier_x100: u32) -> bool {
    if baseline == 0 || current == 0 {
        return false;
    }
    let lhs = u128::from(current).saturating_mul(100);
    let rhs = u128::from(baseline).saturating_mul(u128::from(multiplier_x100));
    lhs >= rhs
}

/// Evaluates Section 2 (`fdai.mon.pq-01`, `pq-02`, `pq-03`).
pub fn evaluate_periodic_controls(
    input: &MandatoryMonitoringInput,
    policy: &MandatoryMonitoringPolicy,
    out: &mut Vec<MandatoryControlFinding>,
    weekly_drift_apps: &mut BTreeSet<String>,
) {
    // PQ-01: Stopped app traffic & KST 00:00~06:00 3x spike (including slots & staging)
    for sample in &input.app_traffic_samples {
        if sample.is_stopped && (sample.requests_count >= 1 || sample.http_log_count >= 1) {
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
                    "Stopped App Service/slot observed traffic (requests={}, http_logs={}, slot={})",
                    sample.requests_count, sample.http_log_count, sample.is_slot_or_staging
                ),
                title_ko: format!(
                    "Stopped 상태 앱(슬롯={})에서 요청이 발생했습니다 (Requests={}, HTTP로그={}).",
                    sample.is_slot_or_staging, sample.requests_count, sample.http_log_count
                ),
                evidence: vec![
                    format!("requests={}", sample.requests_count),
                    format!("http_logs={}", sample.http_log_count),
                    format!("is_slot={}", sample.is_slot_or_staging),
                ],
                governance_proposal_hint: None,
            });
        }

        if is_kst_off_hours(sample.timestamp_ms, policy) {
            if sample.baseline_sample_days < policy.baseline_min_days {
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
                        "Off-hours baseline still warming up ({}/{} days)",
                        sample.baseline_sample_days, policy.baseline_min_days
                    ),
                    title_ko: format!(
                        "심야 동시간대 2주 기준선 수집 중 ({}/{}일)으로 평가를 보류(abstained)합니다.",
                        sample.baseline_sample_days, policy.baseline_min_days
                    ),
                    evidence: vec![format!("baseline_days={}", sample.baseline_sample_days)],
                    governance_proposal_hint: None,
                });
            } else {
                let mut spiked_metrics = Vec::new();
                if exceeds_multiplier_x100(
                    sample.bytes_sent,
                    sample.bytes_sent_14d_avg,
                    policy.off_hours_spike_multiplier_x100,
                ) {
                    spiked_metrics.push(format!(
                        "BytesSent={} (avg={})",
                        sample.bytes_sent, sample.bytes_sent_14d_avg
                    ));
                }
                if exceeds_multiplier_x100(
                    sample.cpu_time_ms,
                    sample.cpu_time_14d_avg_ms,
                    policy.off_hours_spike_multiplier_x100,
                ) {
                    spiked_metrics.push(format!(
                        "CpuTime={}ms (avg={}ms)",
                        sample.cpu_time_ms, sample.cpu_time_14d_avg_ms
                    ));
                }
                if exceeds_multiplier_x100(
                    sample.app_connections,
                    sample.app_connections_14d_avg,
                    policy.off_hours_spike_multiplier_x100,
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
                            "Off-hours (00:00-06:00 KST) >=3x spike on App Service/slot (slot={})",
                            sample.is_slot_or_staging
                        ),
                        title_ko: format!(
                            "심야(00:00~06:00 KST) App Service/슬롯(slot={}) 메트릭이 2주 동시간대 평균 대비 3배 이상 급증했습니다.",
                            sample.is_slot_or_staging
                        ),
                        evidence: spiked_metrics,
                        governance_proposal_hint: None,
                    });
                }
            }
        }
    }

    // PQ-02: Periodic config/network/slot drift + caller CI/CD elevation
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
            InfraDriftKind::NsgInternetAllowAdded { source_prefix } => {
                let p = source_prefix.trim().to_ascii_lowercase();
                let open = matches!(p.as_str(), "*" | "any" | "internet" | "0.0.0.0/0" | "::/0");
                (
                    open,
                    format!("NSG internet-open allow rule added (source=`{source_prefix}`)"),
                    format!("NSG 인터넷 허용 규칙(`{source_prefix}`)이 추가되었습니다."),
                    vec![format!("source={source_prefix}"), format!("is_ci={is_ci}")],
                )
            }
            InfraDriftKind::SqlFirewallOpenAdded { start_ip, end_ip } => (
                is_internet_open_sql_fw(start_ip, end_ip),
                format!("SQL firewall internet-open rule added ({start_ip}..{end_ip})"),
                format!("SQL 방화벽 인터넷 개방 규칙({start_ip}~{end_ip})이 추가되었습니다."),
                vec![format!("range={start_ip}..{end_ip}"), format!("is_ci={is_ci}")],
            ),
            InfraDriftKind::PublicIpCreated => (
                true,
                String::from("New Public IP address provisioned"),
                String::from("신규 Public IP가 생성되었습니다."),
                vec![format!("is_ci={is_ci}")],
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
                actor: String::from("weekly-config-drift-auditor"),
                source_ip: String::new(),
                target_resource: cfg.resource_id.clone(),
                subscription_id: cfg.subscription_id.clone(),
                event_time_ms: input.now_ms,
                title_en: format!(
                    "Weekly App Service config drift (WEBSITE_RUN_FROM_PACKAGE=`{}`, scm_basic_auth={})",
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
    if !policy.enable_kudu_artifact_probe {
        if !input.kudu_artifact_snapshots.is_empty() {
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
                evidence: vec![String::from("enable_kudu_artifact_probe=false")],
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
                if is_suspicious_i5_filename(f) {
                    hits.push(format!("suspicious_i5_filename={f}"));
                }
            }
            for job in &snap.observed_webjobs {
                if !contains_ci(&policy.approved_webjobs, job) {
                    hits.push(format!("unapproved_webjob={job}"));
                }
            }
            for proc_name in &snap.running_processes {
                let p = proc_name.trim().to_ascii_lowercase();
                if p.contains("python") || p.contains("bash") || p.contains("powershell") || p == "pwsh" {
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
                    title_en: format!("Suspicious App Service runtime artifact/process detected ({} indicator(s))", hits.len()),
                    title_ko: format!("App Service 내부 의심 파일·WebJobs·프로세스·trace 징후 {}건이 탐지되었습니다.", hits.len()),
                    evidence: hits,
                    governance_proposal_hint: None,
                });
            }
        }
    }
}

/// Evaluates Section 3 (`ex-01`, `ex-02`, `ex-04`, `ex-06`..`ex-11`). (`ex-03` & `ex-05` run in `activity_log_rules`/`mod.rs`.)
pub fn evaluate_extended_controls(
    input: &MandatoryMonitoringInput,
    policy: &MandatoryMonitoringPolicy,
    out: &mut Vec<MandatoryControlFinding>,
) {
    // EX-01: Entra Sign-in anomaly (impossible travel, multi-IP/geo burst, fail-then-success)
    if !input.entra_signins.is_empty() {
        let report = evaluate_entra_signin_records(&input.entra_signins, input.now_ms);
        if !report.signals.is_empty() {
            for sig in report.signals {
                out.push(MandatoryControlFinding {
                    control_id: String::from("fdai.mon.ex-01"),
                    priority: MandatoryPriority::High,
                    severity: AttackPathSeverity::Critical,
                    channel: MandatoryNotificationChannel::TeamsSms,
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
        }

        // EX-02: Successful single-factor sign-in without MFA
        for rec in &input.entra_signins {
            if rec.error_code == Some(0) && is_single_factor_auth(rec) {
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

    // EX-04: Outbound internet egress (unapproved destination, high volume, or App vnetRouteAll=false)
    for flow in &input.egress_flow_samples {
        let dest_lc = flow.destination.trim().to_ascii_lowercase();
        let allowed_dest = !dest_lc.is_empty()
            && policy.allowed_egress_destinations.iter().any(|allow| {
                let a = allow.trim().to_ascii_lowercase();
                !a.is_empty() && (dest_lc == a || dest_lc.ends_with(&format!(".{a}")))
            });
        let unapproved_dest = !dest_lc.is_empty() && !allowed_dest;
        let high_vol = flow.bytes_sent >= policy.egress_high_volume_bytes;
        if unapproved_dest || high_vol || flow.vnet_route_all_disabled {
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
                    "Outbound internet egress anomaly (dest=`{}`, bytes={}, vnet_route_all_disabled={})",
                    flow.destination, flow.bytes_sent, flow.vnet_route_all_disabled
                ),
                title_ko: format!(
                    "인터넷 방향 통신 이상 탐지 (목적지=`{}`, 전송량={}B, VNet강제해제={}).",
                    flow.destination, flow.bytes_sent, flow.vnet_route_all_disabled
                ),
                evidence: vec![
                    format!("source={}", flow.telemetry_source),
                    format!("destination={}", flow.destination),
                    format!("bytes_sent={}", flow.bytes_sent),
                ],
                governance_proposal_hint: Some(String::from("network.egress_block_review")),
            });
        }
    }

    // EX-06: Short-term high-cost usage/budget spike -> governed containment proposal hint
    for spike in &input.cost_usage_spikes {
        let metric_breach = spike.threshold_value > 0 && spike.current_value >= spike.threshold_value;
        let budget_breach = spike.budget_percent_used.is_some_and(|p| p >= 80);
        if metric_breach || budget_breach {
            out.push(MandatoryControlFinding {
                control_id: String::from("fdai.mon.ex-06"),
                priority: MandatoryPriority::Medium,
                severity: AttackPathSeverity::High,
                channel: MandatoryNotificationChannel::TeamsOnly,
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
                ],
                governance_proposal_hint: Some(String::from("cost.governed_runbook_disable_proposal")),
            });
        }
    }

    // EX-07: Service Principal credential/owner/consent changes (Entra Audit logs)
    for ev in &input.sp_audit_events {
        let op = ev.operation.trim().to_ascii_lowercase();
        let risky = op.contains("add service principal credentials")
            || op.contains("update application - certificates and secrets")
            || op.contains("add owner to service principal")
            || op.contains("add owner to application")
            || op.contains("consent to application")
            || op.contains("add app role assignment");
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
                title_en: format!("Service Principal credential/owner/consent modified (`{}`)", ev.operation),
                title_ko: format!("서비스 주체 자격 증명·소유자·앱 동의 변경(`{}`)이 탐지되었습니다.", ev.operation),
                evidence: vec![format!("operation={}", ev.operation)],
                governance_proposal_hint: None,
            });
        }
    }

    // EX-08: Service Principal sign-in from non-baseline IP
    for sp in &input.sp_signin_samples {
        if sp.baseline_sample_days < policy.baseline_min_days {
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
                title_en: format!("Service Principal signed in from non-baseline IP `{}`", sp.source_ip),
                title_ko: format!("서비스 주체가 기준선에 없는 신규 IP(`{}`)로 로그인했습니다.", sp.source_ip),
                evidence: vec![format!("ip={}", sp.source_ip)],
                governance_proposal_hint: None,
            });
        }
    }

    // EX-09: Key Vault secret access anomaly (new caller or mass read)
    for kv in &input.kv_access_samples {
        let vault_key = kv.vault_id.trim().to_ascii_lowercase();
        let new_caller = policy
            .known_kv_callers
            .get(&vault_key)
            .is_some_and(|known| !known.iter().any(|c| c.eq_ignore_ascii_case(kv.caller.trim())));
        let mass_read = kv.secret_read_count >= policy.kv_mass_read_threshold;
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
                    "Key Vault secret access anomaly (new_caller={new_caller}, reads={})",
                    kv.secret_read_count
                ),
                title_ko: format!(
                    "Key Vault 비밀 조회 이상 탐지 (새호출자={new_caller}, 조회건수={}).",
                    kv.secret_read_count
                ),
                evidence: vec![
                    format!("new_caller={new_caller}"),
                    format!("secret_reads={}", kv.secret_read_count),
                ],
                governance_proposal_hint: None,
            });
        }
    }

    // EX-10: AOAI usage anomaly (tokens/requests spike, 401/429 burst, new IP)
    for aoai in &input.aoai_usage_samples {
        let res_key = aoai.resource_id.trim().to_ascii_lowercase();
        let new_ip = !aoai.caller_ip.trim().is_empty()
            && policy
                .known_aoai_ips
                .get(&res_key)
                .is_some_and(|known| !known.iter().any(|ip| ip.eq_ignore_ascii_case(aoai.caller_ip.trim())));
        let token_spike = aoai.baseline_sample_days >= policy.baseline_min_days
            && exceeds_multiplier_x100(
                aoai.total_tokens,
                aoai.baseline_tokens_avg,
                policy.aoai_spike_multiplier_x100,
            );
        let req_spike = aoai.baseline_sample_days >= policy.baseline_min_days
            && exceeds_multiplier_x100(
                aoai.total_requests,
                aoai.baseline_requests_avg,
                policy.aoai_spike_multiplier_x100,
            );
        let error_burst = aoai.http_401_count.saturating_add(aoai.http_429_count)
            >= policy.aoai_error_burst_threshold;
        if token_spike || req_spike || error_burst || new_ip {
            out.push(MandatoryControlFinding {
                control_id: String::from("fdai.mon.ex-10"),
                priority: MandatoryPriority::High,
                severity: AttackPathSeverity::Critical,
                channel: MandatoryNotificationChannel::TeamsSms,
                direct_azure_alert_sms: false,
                status: MandatoryEvaluationStatus::Violated,
                actor: String::from("aoai-usage-guard"),
                source_ip: aoai.caller_ip.clone(),
                target_resource: aoai.resource_id.clone(),
                subscription_id: aoai.subscription_id.clone(),
                event_time_ms: aoai.timestamp_ms,
                title_en: format!(
                    "AOAI usage anomaly (token_spike={token_spike}, req_spike={req_spike}, 401/429={}/{}, new_ip={new_ip})",
                    aoai.http_401_count, aoai.http_429_count
                ),
                title_ko: format!(
                    "AOAI 사용량 이상 탐지 (토큰급증={token_spike}, 요청급증={req_spike}, 401/429={}/{}, 새IP={new_ip}).",
                    aoai.http_401_count, aoai.http_429_count
                ),
                evidence: vec![
                    format!("tokens={}", aoai.total_tokens),
                    format!("requests={}", aoai.total_requests),
                    format!("http_401={}", aoai.http_401_count),
                    format!("http_429={}", aoai.http_429_count),
                    format!("new_ip={new_ip}"),
                ],
                governance_proposal_hint: None,
            });
        }
    }

    // EX-11: Defender for Cloud required plans active (AppServices, Arm, StorageAccounts, KeyVaults, AI)
    for posture in &input.defender_postures {
        let missing: Vec<String> = policy
            .required_defender_plans
            .iter()
            .filter(|req| !contains_ci(&posture.enabled_standard_plans, req))
            .cloned()
            .collect();
        if !missing.is_empty() {
            out.push(MandatoryControlFinding {
                control_id: String::from("fdai.mon.ex-11"),
                priority: MandatoryPriority::High,
                severity: AttackPathSeverity::Critical,
                channel: MandatoryNotificationChannel::TeamsSms,
                direct_azure_alert_sms: false,
                status: MandatoryEvaluationStatus::Violated,
                actor: String::from("defender-plan-auditor"),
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
            });
        }
    }
}
