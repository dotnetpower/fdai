// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Domain F: ARM Control Plane, Compute, Serverless & PaaS Lateral Movement (`DET-056`..`DET-066`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use fdai_contracts::subscription_security::AttackPathSeverity;

use super::types::{
    attr, attr_bool, is_in_list_ci, make_finding, ExtendedResourceSnapshot, ExtendedRuntimeEvent,
    ExtendedTelemetryBundle, ExtendedThreatDomain, ExtendedThreatFinding,
};

const DOM: ExtendedThreatDomain = ExtendedThreatDomain::DomainFArmCompute;
const ONE_HOUR_MS: i64 = 3_600 * 1_000;

#[must_use]
pub fn evaluate_domain_f(bundle: &ExtendedTelemetryBundle) -> Vec<ExtendedThreatFinding> {
    let mut out = Vec::new();
    detect_det_056_vm_runcommand(bundle, &mut out);
    detect_det_058_disk_snapshot_sas(bundle, &mut out);
    detect_det_059_kudu_scm(bundle, &mut out);
    detect_det_060_func_master_key(bundle, &mut out);
    for snap in &bundle.resource_snapshots {
        check_det_063_kv_bypass(bundle.now_ms, snap, &mut out);
    }
    for ev in &bundle.runtime_events {
        match ev.event_type.as_str() {
            "bastion_shareable_link_or_serial" => check_det_057(ev, &mut out),
            "logic_app_definition_updated" => check_det_061(ev, &mut out),
            "container_remote_exec" => check_det_062(ev, &mut out),
            "automation_runbook_secret_dump" => check_det_064(ev, &mut out),
            "arc_himds_cloud_pivot" => check_det_065(ev, &mut out),
            "self_hosted_runner_off_build_imds" => check_det_066(ev, &mut out),
            _ => {}
        }
    }
    out
}

fn detect_det_056_vm_runcommand(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for a in &b.arm_activities {
        let op = a.operation.to_ascii_lowercase();
        let risky = op.contains("virtualmachines/runcommand") || op.contains("customscript") || op.contains("hybridrunbookworker");
        if risky && !is_in_list_ci(&b.ci_principals, &a.caller) {
            out.push(make_finding("DET-056", DOM, AttackPathSeverity::Critical, &["T1059"], &a.caller, &a.resource_id, &a.subscription_id, a.timestamp_ms, None, false, "VM runCommand/CSE/Hybrid Worker executed bypassing NSG/SSH", "비승인 주체가 VM runCommand/CSE/Hybrid Worker로 방화벽 우회 명령을 실행했습니다.", vec![format!("op={}", a.operation)]));
        }
    }
}

fn check_det_057(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    if attr_bool(&ev.attributes, "enable_shareable_link") || attr_bool(&ev.attributes, "serial_console_unapproved") {
        out.push(make_finding("DET-057", DOM, AttackPathSeverity::High, &["T1021"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Azure Serial Console or Bastion Shareable Link enabled", "방화벽 우회형 Serial Console 또는 Bastion Shareable Link가 무단 활성화되었습니다.", vec![format!("resource={}", ev.target_resource)]));
    }
}

fn detect_det_058_disk_snapshot_sas(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    let mut snaps: BTreeMap<String, i64> = BTreeMap::new();
    for a in &b.arm_activities {
        let op = a.operation.to_ascii_lowercase();
        if op.contains("microsoft.compute/snapshots/write") {
            snaps.insert(a.caller.to_ascii_lowercase(), a.timestamp_ms);
        }
    }
    for a in &b.arm_activities {
        if a.operation.to_ascii_lowercase().contains("begingetaccess/action") {
            if let Some(&ts) = snaps.get(&a.caller.to_ascii_lowercase()) {
                if (0..=ONE_HOUR_MS).contains(&(a.timestamp_ms - ts)) {
                    out.push(make_finding("DET-058", DOM, AttackPathSeverity::Critical, &["T1537"], &a.caller, &a.resource_id, &a.subscription_id, ts, Some(a.timestamp_ms), false, "VM Disk Snapshot chained to beginGetAccess SAS export", "VM 디스크 스냅샷 생성 직후 beginGetAccess SAS 발급으로 외부 복사 징후가 탐지되었습니다.", vec![format!("disk={}", a.resource_id)]));
                }
            }
        }
    }
}

fn detect_det_059_kudu_scm(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for a in &b.arm_activities {
        if a.operation.to_ascii_lowercase().contains("listpublishingcredentials") && !is_in_list_ci(&b.ci_principals, &a.caller) {
            out.push(make_finding("DET-059", DOM, AttackPathSeverity::Critical, &["T1552.001"], &a.caller, &a.resource_id, &a.subscription_id, a.timestamp_ms, None, false, "Non-CI actor extracted App Service Kudu publishing credentials", "비CI 주체가 App Service/Functions Kudu 배포 자격증명을 추출했습니다.", vec![format!("site={}", a.resource_id)]));
        }
    }
}

fn detect_det_060_func_master_key(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for a in &b.arm_activities {
        if a.operation.to_ascii_lowercase().contains("sites/host/listkeys") && !is_in_list_ci(&b.ci_principals, &a.caller) {
            out.push(make_finding("DET-060", DOM, AttackPathSeverity::Critical, &["T1552.001"], &a.caller, &a.resource_id, &a.subscription_id, a.timestamp_ms, None, false, "Azure Functions _master host key extracted by non-CI principal", "비CI 주체가 Azure Functions _master 호스트 키(listkeys)를 추출했습니다.", vec![format!("func={}", a.resource_id)]));
        }
    }
}

fn check_det_061(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    if attr_bool(&ev.attributes, "external_http_post_added") && !attr_bool(&ev.attributes, "approved_egress_domain") {
        out.push(make_finding("DET-061", DOM, AttackPathSeverity::High, &["T1041"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Rogue external HTTP outbound action injected into Logic App", "Logic App 워크플로에 비승인 외부 도메인 향 HTTP Outbound 액션이 삽입되었습니다.", vec![format!("dst={}", attr(&ev.attributes, "outbound_url"))]));
    }
}

fn check_det_062(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    if attr_bool(&ev.attributes, "anomalous_ip_or_offhours") {
        out.push(make_finding("DET-062", DOM, AttackPathSeverity::Critical, &["T1609"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Anomalous remote containers/exec shell on production ACI/ACA", "비정상 IP 또는 비운영 시간대에 프로덕션 ACI/Container Apps 원격 exec 셸 침투가 감지되었습니다.", vec![format!("ip={}", ev.source_ip)]));
    }
}

fn check_det_063_kv_bypass(now_ms: i64, snap: &ExtendedResourceSnapshot, out: &mut Vec<ExtendedThreatFinding>) {
    if snap.resource_type.eq_ignore_ascii_case("Microsoft.KeyVault/vaults")
        && attr(&snap.properties, "networkAcls.bypass").eq_ignore_ascii_case("AzureServices")
        && attr_bool(&snap.properties, "unregistered_azure_service_access")
    {
        out.push(make_finding("DET-063", DOM, AttackPathSeverity::High, &["T1552.001"], "kv-bypass-caller", &snap.resource_id, &snap.subscription_id, now_ms, None, false, "Key Vault bypass=AzureServices abused from unregistered Azure workload", "Key Vault의 bypass=AzureServices 설정을 경유해 미등록 외부 Azure 서비스 접근이 발생했습니다.", vec![format!("vault={}", snap.resource_id)]));
    }
}

fn check_det_064(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    if attr_bool(&ev.attributes, "bulk_credential_cmdlets_observed") {
        out.push(make_finding("DET-064", DOM, AttackPathSeverity::Critical, &["T1552.001"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Azure Automation Runbook dumped encrypted variables/credentials", "악성 수정된 Automation Runbook이 암호화 변수·자격증명을 대량 평문 덤프했습니다.", vec![format!("runbook={}", ev.target_resource)]));
    }
}

fn check_det_065(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    if attr_bool(&ev.attributes, "first_seen_cloud_crown_jewel") {
        out.push(make_finding("DET-065", DOM, AttackPathSeverity::Critical, &["T1078.004"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Azure Arc on-prem server MI pivoted into cloud crown-jewel resource", "온프레미스 Azure Arc 서버의 Managed Identity가 평소 미접근 클라우드 핵심 자산에 역침투했습니다.", vec![format!("arc={}", ev.actor)]));
    }
}

fn check_det_066(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    if !attr_bool(&ev.attributes, "active_ci_job_running") && attr_bool(&ev.attributes, "imds_or_kv_accessed") {
        out.push(make_finding("DET-066", DOM, AttackPathSeverity::Critical, &["T1552.005"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Self-Hosted CI Runner VM accessed IMDS/Key Vault outside active build", "Self-Hosted CI/CD 러너 VM이 비빌드 시간대에 IMDS/Key Vault 자격증명에 접근했습니다.", vec![format!("runner={}", ev.actor)]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use crate::subscription_security_shield::ArmActivityRecord;

    fn ev(t: &str, pairs: &[(&str, &str)]) -> ExtendedRuntimeEvent {
        let mut attributes = BTreeMap::new();
        for (k, v) in pairs { attributes.insert((*k).to_string(), (*v).to_string()); }
        ExtendedRuntimeEvent { event_type: t.to_string(), actor: "u@example.invalid".to_string(), target_resource: "res-f".to_string(), timestamp_ms: 1_760_000_000_000, attributes, ..Default::default() }
    }

    #[test]
    fn domain_f_fires_all_11_detectors_and_stays_clean_on_empty() {
        assert!(evaluate_domain_f(&ExtendedTelemetryBundle::default()).is_empty());
        let base = 1_760_000_000_000_i64;
        let mut kv_props = BTreeMap::new();
        kv_props.insert("networkAcls.bypass".to_string(), "AzureServices".to_string());
        kv_props.insert("unregistered_azure_service_access".to_string(), "true".to_string());
        let b = ExtendedTelemetryBundle {
            now_ms: base + 10_000,
            arm_activities: vec![
                ArmActivityRecord { timestamp_ms: base, caller: "u@example.invalid".to_string(), operation: "Microsoft.Compute/virtualMachines/runCommand/action".to_string(), resource_id: "vm-56".to_string(), ..Default::default() },
                ArmActivityRecord { timestamp_ms: base, caller: "u@example.invalid".to_string(), operation: "Microsoft.Compute/snapshots/write".to_string(), resource_id: "snap-58".to_string(), ..Default::default() },
                ArmActivityRecord { timestamp_ms: base + 60_000, caller: "u@example.invalid".to_string(), operation: "Microsoft.Compute/disks/beginGetAccess/action".to_string(), resource_id: "snap-58".to_string(), ..Default::default() },
                ArmActivityRecord { timestamp_ms: base, caller: "u@example.invalid".to_string(), operation: "Microsoft.Web/sites/config/listpublishingcredentials/action".to_string(), resource_id: "app-59".to_string(), ..Default::default() },
                ArmActivityRecord { timestamp_ms: base, caller: "u@example.invalid".to_string(), operation: "Microsoft.Web/sites/host/listkeys/action".to_string(), resource_id: "func-60".to_string(), ..Default::default() },
            ],
            resource_snapshots: vec![ExtendedResourceSnapshot { resource_type: "Microsoft.KeyVault/vaults".to_string(), resource_id: "kv-63".to_string(), properties: kv_props, ..Default::default() }],
            runtime_events: vec![
                ev("bastion_shareable_link_or_serial", &[("enable_shareable_link", "true")]),
                ev("logic_app_definition_updated", &[("external_http_post_added", "true"), ("approved_egress_domain", "false"), ("outbound_url", "https://exfil.invalid")]),
                ev("container_remote_exec", &[("anomalous_ip_or_offhours", "true")]),
                ev("automation_runbook_secret_dump", &[("bulk_credential_cmdlets_observed", "true")]),
                ev("arc_himds_cloud_pivot", &[("first_seen_cloud_crown_jewel", "true")]),
                ev("self_hosted_runner_off_build_imds", &[("active_ci_job_running", "false"), ("imds_or_kv_accessed", "true")]),
            ],
            ..Default::default()
        };
        let ids: BTreeSet<String> = evaluate_domain_f(&b).into_iter().map(|f| f.detector_id).collect();
        for n in 56..=66 {
            assert!(ids.contains(&format!("DET-{n:03}")), "missing DET-{n:03}");
        }
    }
}
