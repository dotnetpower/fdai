// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Domain J: AKS, Containers, CI/CD, Supply Chain & Billing Abuse Detectors (`DET-100`..`DET-110`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::subscription_security::AttackPathSeverity;

use super::types::{
    attr, attr_bool, attr_u64, is_in_list_ci, make_finding, ExtendedRuntimeEvent,
    ExtendedTelemetryBundle, ExtendedThreatDomain, ExtendedThreatFinding,
};

const DOM: ExtendedThreatDomain = ExtendedThreatDomain::DomainJAksSupplyChainBilling;
const DAY_MS: i64 = 24 * 3_600 * 1_000;

#[must_use]
pub fn evaluate_domain_j(bundle: &ExtendedTelemetryBundle) -> Vec<ExtendedThreatFinding> {
    let mut out = Vec::new();
    detect_det_100_aks_local_admin(bundle, &mut out);
    detect_det_107_gpu_sprawl(bundle, &mut out);
    for ev in &bundle.runtime_events {
        match ev.event_type.as_str() {
            "aks_pod_created" => {
                check_det_101(bundle, ev, &mut out);
                check_det_103(ev, &mut out);
            }
            "k8s_admission_webhook_created" => check_det_102(ev, &mut out),
            "tfstate_blob_accessed" => check_det_104(bundle, ev, &mut out),
            "cicd_env_protection_updated" => check_det_105(ev, &mut out),
            "artifact_package_downloaded" => check_det_106(ev, &mut out),
            "acs_or_exchange_mass_send" => check_det_108(ev, &mut out),
            "marketplace_saas_purchase" => check_det_109(bundle, ev, &mut out),
            "gitops_source_url_updated" => check_det_110(bundle, ev, &mut out),
            _ => {}
        }
    }
    out
}

fn detect_det_100_aks_local_admin(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for a in &b.arm_activities {
        if a.operation.to_ascii_lowercase().contains("listclusteradmincredential") {
            out.push(make_finding("DET-100", DOM, AttackPathSeverity::Critical, &["T1552.001"], &a.caller, &a.resource_id, &a.subscription_id, a.timestamp_ms, None, false, "AKS local clusterAdmin kubeconfig credential extracted", "AKS 클러스터의 로컬 clusterAdmin 자격증명(listClusterAdminCredential)이 추출되었습니다.", vec![format!("aks={}", a.resource_id)]));
        }
    }
}

fn check_det_101(b: &ExtendedTelemetryBundle, ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    let img = attr(&ev.attributes, "image_registry");
    if attr_bool(&ev.attributes, "binds_high_priv_workload_identity") && !is_in_list_ci(&b.approved_registries, img) {
        out.push(make_finding("DET-101", DOM, AttackPathSeverity::Critical, &["T1528"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Unapproved image Pod bound to high-privilege AKS Workload Identity SA", "비승인 이미지 Pod가 고권한 AKS Workload Identity ServiceAccount 어노테이션에 연결되었습니다.", vec![format!("registry={img}")]));
    }
}

fn check_det_102(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    if attr_bool(&ev.attributes, "external_webhook_endpoint") {
        out.push(make_finding("DET-102", DOM, AttackPathSeverity::Critical, &["T1610"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "External Kubernetes Mutating/Validating Admission Webhook registered", "외부 엔드포인트를 향하는 악성 Kubernetes Admission Webhook이 등록되었습니다.", vec![format!("url={}", attr(&ev.attributes, "webhook_url"))]));
    }
}

fn is_dangerous_host_path(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    let norm = trimmed.trim_end_matches('/').to_ascii_lowercase();
    if norm.is_empty() {
        // Root filesystem mount `/` exposes all node secrets and kubelet state.
        return true;
    }
    matches!(
        norm.as_str(),
        "/var"
            | "/var/lib"
            | "/var/lib/kubelet"
            | "/etc"
            | "/proc"
            | "/sys"
            | "/root"
            | "/var/run/docker.sock"
            | "/run/containerd/containerd.sock"
            | "/var/run/crio/crio.sock"
            | "/var/run/secrets"
    ) || norm.starts_with("/var/lib/kubelet/pods")
        || norm.starts_with("/etc/kubernetes")
        || norm.starts_with("/var/run/secrets/")
}

fn check_det_103(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    let host_path = attr(&ev.attributes, "host_path");
    let host_csi = is_dangerous_host_path(host_path);
    if attr_bool(&ev.attributes, "privileged") || host_csi {
        out.push(make_finding("DET-103", DOM, AttackPathSeverity::Critical, &["T1611"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Privileged or sensitive hostPath Pod risks node escape / KV CSI secret harvest", "privileged 또는 민감 hostPath 마운트 Pod가 생성되어 노드 탈출 및 KV CSI 시크릿 수확 위험이 있습니다.", vec![format!("host_path={host_path}")]));
    }
}

fn check_det_104(b: &ExtendedTelemetryBundle, ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    if !is_in_list_ci(&b.ci_principals, &ev.actor) {
        out.push(make_finding("DET-104", DOM, AttackPathSeverity::Critical, &["T1552.001"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Non-CI principal downloaded Terraform/Bicep tfstate Blob", "CI/CD 주체가 아닌 계정이 terraform.tfstate Blob을 열람하여 평문 시크릿 탈취 위험이 감지되었습니다.", vec![format!("blob={}", ev.target_resource)]));
    }
}

fn check_det_105(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    if attr_bool(&ev.attributes, "required_reviewers_removed") {
        out.push(make_finding("DET-105", DOM, AttackPathSeverity::Critical, &["T1556"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "CI/CD production Environment required-reviewers protection removed", "CI/CD 프로덕션 배포 환경의 필수 승인자 보호 규칙이 해제되었습니다.", vec![format!("env={}", ev.target_resource)]));
    }
}

fn check_det_106(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    if attr_bool(&ev.attributes, "internal_scope_shadowed_by_public_upstream") {
        out.push(make_finding("DET-106", DOM, AttackPathSeverity::Critical, &["T1195.001"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Dependency Confusion pull of public upstream shadowing internal package", "내부 스코프 패키지명과 동일한 외부 고버전 패키지가 업스트림에서 다운로드되었습니다.", vec![format!("pkg={}", ev.target_resource)]));
    }
}

fn detect_det_107_gpu_sprawl(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    let mut by_actor: BTreeMap<String, Vec<(i64, String, String, bool)>> = BTreeMap::new();
    for ev in &b.runtime_events {
        let sku = attr(&ev.attributes, "vm_sku");
        let is_gpu = super::super::is_azure_gpu_sku_or_workload(
            &ev.target_resource,
            sku,
            &ev.target_resource,
        );
        if ev.event_type == "gpu_compute_created" && is_gpu {
            let ultra = super::super::is_ultra_high_cost_gpu_sku(sku, &ev.target_resource);
            by_actor
                .entry(ev.actor.to_ascii_lowercase())
                .or_default()
                .push((ev.timestamp_ms, ev.subscription_id.clone(), sku.to_string(), ultra));
        }
    }
    for (actor, mut rows) in by_actor {
        rows.sort_by_key(|r| r.0);
        let mut left = 0usize;
        for right in 0..rows.len() {
            while rows[right].0 - rows[left].0 > DAY_MS { left += 1; }
            let subs: BTreeSet<&str> = rows[left..=right].iter().map(|r| r.1.as_str()).filter(|s| !s.is_empty()).collect();
            let has_ultra = rows[left..=right].iter().any(|r| r.3);
            let count = right - left + 1;
            if subs.len() >= 2 || count >= 3 || (has_ultra && count >= 1) {
                out.push(make_finding("DET-107", DOM, AttackPathSeverity::Critical, &["T1496"], actor.clone(), format!("gpu_nodes:{count}"), &rows[right].1, rows[left].0, Some(rows[right].0), false, "24h GPU VM/AKS/AML nodepool hijacking or ultra-high-cost GPU provisioning", "24시간 슬라이딩 윈도우 내 다중 구독·대규모 또는 초고가 GPU SKU(H100/H200/A100/GB200/MI300 등) 프로비저닝이 탐지되었습니다.", vec![format!("subs={}", subs.len()), format!("count={count}"), format!("sku={}", rows[right].2)]));
                break;
            }
        }
    }
}

fn check_det_108(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    let msgs = attr_u64(&ev.attributes, "messages_sent").unwrap_or(0);
    if msgs >= 500 && attr_bool(&ev.attributes, "anomalous_ip_correlated") {
        out.push(make_finding("DET-108", DOM, AttackPathSeverity::High, &["T1566"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Azure Communication Services / Exchange mass-send hijack (BEC)", "비정상 IP 로그인과 상관된 ACS/Exchange 대량 발송(BEC·피싱)이 탐지되었습니다.", vec![format!("messages={msgs}")]));
    }
}

fn check_det_109(b: &ExtendedTelemetryBundle, ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    if !is_in_list_ci(&b.finance_principals, &ev.actor) && attr_u64(&ev.attributes, "estimated_monthly_usd").unwrap_or(0) >= 1_000 {
        out.push(make_finding("DET-109", DOM, AttackPathSeverity::High, &["T1496"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Non-finance principal purchased high-cost Azure Marketplace SaaS offer", "비재무 주체가 Azure Marketplace 제3자 고액 SaaS 구독을 무단 구매했습니다.", vec![format!("usd={}", attr(&ev.attributes, "estimated_monthly_usd"))]));
    }
}

fn check_det_110(b: &ExtendedTelemetryBundle, ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    let org = attr(&ev.attributes, "git_org");
    if !org.is_empty() && !is_in_list_ci(&b.approved_git_orgs, org) {
        out.push(make_finding("DET-110", DOM, AttackPathSeverity::Critical, &["T1195.002"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "GitOps (ArgoCD/Flux) source repository redirected to unapproved org", "ArgoCD/Flux GitOps 리포지토리 소스 URL이 미승인 외부 조직으로 변조되었습니다.", vec![format!("git_org={org}")]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subscription_security_shield::ArmActivityRecord;

    fn ev(t: &str, sub: &str, ts: i64, pairs: &[(&str, &str)]) -> ExtendedRuntimeEvent {
        let mut attributes = BTreeMap::new();
        for (k, v) in pairs { attributes.insert((*k).to_string(), (*v).to_string()); }
        ExtendedRuntimeEvent { event_type: t.to_string(), actor: "u@example.invalid".to_string(), target_resource: "aks-j".to_string(), subscription_id: sub.to_string(), timestamp_ms: ts, attributes, ..Default::default() }
    }

    #[test]
    fn domain_j_fires_all_11_detectors_and_stays_clean_on_empty() {
        assert!(evaluate_domain_j(&ExtendedTelemetryBundle::default()).is_empty());
        let base = 1_760_000_000_000_i64;
        let b = ExtendedTelemetryBundle {
            approved_registries: vec!["corp.azurecr.io".to_string()],
            approved_git_orgs: vec!["corp-org".to_string()],
            ci_principals: vec!["ci-sp@example.invalid".to_string()],
            finance_principals: vec!["fin@example.invalid".to_string()],
            arm_activities: vec![ArmActivityRecord { timestamp_ms: base, caller: "u@example.invalid".to_string(), operation: "Microsoft.ContainerService/managedClusters/listClusterAdminCredential/action".to_string(), resource_id: "aks-100".to_string(), ..Default::default() }],
            runtime_events: vec![
                ev("aks_pod_created", "sub-1", base, &[("binds_high_priv_workload_identity", "true"), ("image_registry", "rogue.invalid"), ("privileged", "true")]),
                ev("k8s_admission_webhook_created", "sub-1", base, &[("external_webhook_endpoint", "true"), ("webhook_url", "https://exfil.invalid/wh")]),
                ev("tfstate_blob_accessed", "sub-1", base, &[]),
                ev("cicd_env_protection_updated", "sub-1", base, &[("required_reviewers_removed", "true")]),
                ev("artifact_package_downloaded", "sub-1", base, &[("internal_scope_shadowed_by_public_upstream", "true")]),
                ev("gpu_compute_created", "sub-1", base, &[("vm_sku", "Standard_ND96isr_H100_v5")]),
                ev("gpu_compute_created", "sub-2", base + 60_000, &[("vm_sku", "Standard_NC24ads_A100_v4")]),
                ev("acs_or_exchange_mass_send", "sub-1", base, &[("messages_sent", "1200"), ("anomalous_ip_correlated", "true")]),
                ev("marketplace_saas_purchase", "sub-1", base, &[("estimated_monthly_usd", "9500")]),
                ev("gitops_source_url_updated", "sub-1", base, &[("git_org", "evil-org")]),
            ],
            ..Default::default()
        };
        let ids: BTreeSet<String> = evaluate_domain_j(&b).into_iter().map(|f| f.detector_id).collect();
        for n in 100..=110 {
            assert!(ids.contains(&format!("DET-{n:03}")), "missing DET-{n:03}");
        }

        // Round 4: root, parent kubelet, and container runtime socket hostPaths must trigger DET-103,
        // while ordinary application data hostPaths must stay clean.
        for dangerous in ["/", "/var/lib/kubelet", "/etc/kubernetes", "/var/run/docker.sock", "/run/containerd/containerd.sock"] {
            assert!(is_dangerous_host_path(dangerous), "expected dangerous host_path `{dangerous}`");
        }
        for benign in ["", "/mnt/app-cache", "/var/log/app"] {
            assert!(!is_dangerous_host_path(benign), "benign host_path `{benign}` must not FP");
        }
    }
}
