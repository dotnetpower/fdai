// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Domain L (`AP-28`, `DET-122`..`DET-132`): Proactive Outage Prevention & Resilience Drift.
//! Pure-Rust, zero-I/O, zero-serde deterministic detectors preventing top Azure operational outages.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_contracts::subscription_security::AttackPathSeverity;

use super::types::{
    attr, attr_bool, attr_i64, attr_u64, make_finding, ExtendedTelemetryBundle,
    ExtendedThreatDomain, ExtendedThreatFinding,
};

const DOMAIN: ExtendedThreatDomain = ExtendedThreatDomain::DomainLResilienceOutage;

#[must_use]
pub fn evaluate_domain_l(bundle: &ExtendedTelemetryBundle) -> Vec<ExtendedThreatFinding> {
    let mut out = Vec::new();
    detect_det_122_cert_secret_expiry(bundle, &mut out);
    detect_det_123_quota_subnet_exhaustion(bundle, &mut out);
    detect_det_124_snat_port_exhaustion(bundle, &mut out);
    detect_det_125_azure_health_probe_blocked(bundle, &mut out);
    detect_det_126_kv_firewall_dependency_break(bundle, &mut out);
    detect_det_127_private_dns_link_missing(bundle, &mut out);
    detect_det_128_geo_dr_config_parity_gap(bundle, &mut out);
    detect_det_129_aks_eol_or_pdb_deadlock(bundle, &mut out);
    detect_det_130_readonly_lock_self_outage(bundle, &mut out);
    detect_det_131_spending_limit_suspension_risk(bundle, &mut out);
    detect_det_132_dataplane_429_throttling_storm(bundle, &mut out);
    out
}

fn detect_det_122_cert_secret_expiry(bundle: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for ev in bundle.runtime_events.iter().filter(|e| e.event_type == "credential_expiry_check") {
        let days = attr_i64(&ev.attributes, "days_until_expiry").unwrap_or(999);
        if days <= 30 && !attr_bool(&ev.attributes, "auto_rotate_healthy") {
            let sev = if days <= 7 { AttackPathSeverity::Critical } else { AttackPathSeverity::High };
            out.push(make_finding(
                "DET-122", DOMAIN, sev, &["T1499"], "resilience-watch", &ev.target_resource,
                &ev.subscription_id, ev.timestamp_ms, None, false,
                format!("Production TLS cert/secret/key expires in {days}d without healthy auto-rotation"),
                format!("자동 갱신이 비정상인 프로덕션 TLS 인증서·시크릿·키가 {days}일 내 만료됩니다."),
                vec![format!("days_until_expiry={days}"), "auto_rotate_healthy=false".into()],
            ));
        }
    }
}

fn detect_det_123_quota_subnet_exhaustion(bundle: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for ev in bundle.runtime_events.iter().filter(|e| e.event_type == "capacity_utilization") {
        let pct = attr_u64(&ev.attributes, "utilization_pct").unwrap_or(0);
        if pct >= 85 {
            let sev = if pct >= 95 { AttackPathSeverity::Critical } else { AttackPathSeverity::High };
            let metric = attr(&ev.attributes, "resource_metric");
            out.push(make_finding(
                "DET-123", DOMAIN, sev, &["T1499"], "capacity-guard", &ev.target_resource,
                &ev.subscription_id, ev.timestamp_ms, None, false,
                format!("Subscription quota or subnet IP saturation at {pct}% ({metric})"),
                format!("구독 쿼터 또는 서브넷 IP 사용률이 {pct}%에 도달해 스케일아웃 실패가 임박했습니다 ({metric})."),
                vec![format!("utilization_pct={pct}"), format!("metric={metric}")],
            ));
        }
    }
}

fn detect_det_124_snat_port_exhaustion(bundle: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for snap in &bundle.resource_snapshots {
        let failed = attr_u64(&snap.properties, "snat_failed_connections").unwrap_or(0);
        let default_outbound = attr_bool(&snap.properties, "default_outbound_without_nat_gw");
        if failed >= 50 || (default_outbound && attr_bool(&snap.properties, "is_production")) {
            out.push(make_finding(
                "DET-124", DOMAIN, AttackPathSeverity::High, &["T1499"], "network-resilience",
                &snap.resource_id, &snap.subscription_id, bundle.now_ms, None, false,
                format!("SNAT port exhaustion risk (failed={failed}, no_nat_gw={default_outbound})"),
                format!("NAT Gateway 미연결 또는 SNAT 실패 급증(failed={failed})으로 간헐적 아웃바운드 장애 위험이 높습니다."),
                vec![format!("snat_failed={failed}"), format!("default_outbound_no_nat={default_outbound}")],
            ));
        }
    }
}

fn detect_det_125_azure_health_probe_blocked(bundle: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for snap in &bundle.resource_snapshots {
        if attr_bool(&snap.properties, "blocks_azure_loadbalancer_probe")
            || attr(&snap.properties, "denied_ips").contains("168.63.129.16")
        {
            out.push(make_finding(
                "DET-125", DOMAIN, AttackPathSeverity::Critical, &["T1562.004"], "network-resilience",
                &snap.resource_id, &snap.subscription_id, bundle.now_ms, None, false,
                "NSG/Firewall denies Azure platform health probe (168.63.129.16 / AzureLoadBalancer)",
                "NSG 또는 방화벽 규칙이 Azure 헬스프로브(168.63.129.16)를 차단해 백엔드 전체 다운 위험이 있습니다.",
                vec!["blocked_probe=168.63.129.16".into()],
            ));
        }
    }
}

fn detect_det_126_kv_firewall_dependency_break(bundle: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for ev in bundle.runtime_events.iter().filter(|e| e.event_type == "kv_firewall_change") {
        let broken = attr_u64(&ev.attributes, "unallowlisted_dependent_workloads").unwrap_or(0);
        if broken > 0 {
            out.push(make_finding(
                "DET-126", DOMAIN, AttackPathSeverity::Critical, &["T1489"], &ev.actor,
                &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false,
                format!("Key Vault firewall restriction disconnects {broken} dependent workloads"),
                format!("Key Vault 방화벽 강화로 의존 워크로드 {broken}개의 비밀·키 접근이 단절될 위험이 감지되었습니다."),
                vec![format!("disconnected_workloads={broken}")],
            ));
        }
    }
}

fn detect_det_127_private_dns_link_missing(bundle: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for snap in &bundle.resource_snapshots {
        if !snap.resource_type.to_ascii_lowercase().contains("network/privatednszones") {
            continue;
        }
        let vnet_links = attr_u64(&snap.properties, "vnet_link_count").unwrap_or(1);
        let spof_dns = attr_bool(&snap.properties, "single_custom_dns_vm_spof");
        if vnet_links == 0 || spof_dns {
            out.push(make_finding(
                "DET-127", DOMAIN, AttackPathSeverity::High, &["T1499"], "dns-resilience",
                &snap.resource_id, &snap.subscription_id, bundle.now_ms, None, false,
                format!("Private DNS Zone missing VNet links ({vnet_links}) or single custom DNS SPOF"),
                format!("Private DNS Zone의 VNet 링크 누락({vnet_links}개) 또는 단일 커스텀 DNS 장애점이 감지되었습니다."),
                vec![format!("vnet_link_count={vnet_links}"), format!("spof_dns={spof_dns}")],
            ));
        }
    }
}

fn detect_det_128_geo_dr_config_parity_gap(bundle: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for ev in bundle.runtime_events.iter().filter(|e| e.event_type == "geo_dr_parity_check") {
        let missing = attr_u64(&ev.attributes, "missing_secondary_controls").unwrap_or(0);
        if missing > 0 {
            out.push(make_finding(
                "DET-128", DOMAIN, AttackPathSeverity::High, &["T1499"], "dr-resilience",
                &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false,
                format!("Geo-DR Secondary missing {missing} Primary RBAC/NSG/Secret/DNS parity items"),
                format!("Geo-DR 보조 리전에 Primary 대비 {missing}건의 RBAC·NSG·시크릿·DNS 구성 누락이 감지되었습니다."),
                vec![format!("missing_secondary_controls={missing}")],
            ));
        }
    }
}

fn detect_det_129_aks_eol_or_pdb_deadlock(bundle: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for snap in &bundle.resource_snapshots {
        if !snap.resource_type.to_ascii_lowercase().contains("containerservice/managedclusters") {
            continue;
        }
        let eol = attr_bool(&snap.properties, "k8s_version_eol");
        let pdb = attr_bool(&snap.properties, "pdb_100pct_min_available");
        if eol || pdb {
            out.push(make_finding(
                "DET-129", DOMAIN, AttackPathSeverity::High, &["T1499"], "aks-resilience",
                &snap.resource_id, &snap.subscription_id, bundle.now_ms, None, false,
                format!("AKS cluster EOL={eol} or 100% minAvailable PDB drain deadlock={pdb}"),
                format!("AKS 지원 종료 버전(EOL={eol}) 또는 PDB 100% 교착 위험({pdb})이 감지되었습니다."),
                vec![format!("eol={eol}"), format!("pdb_deadlock={pdb}")],
            ));
        }
    }
}

fn detect_det_130_readonly_lock_self_outage(bundle: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for snap in &bundle.resource_snapshots {
        if !attr_bool(&snap.properties, "has_readonly_lock") {
            continue;
        }
        let rt = snap.resource_type.to_ascii_lowercase();
        let needs_write = rt.contains("storage/storageaccounts")
            || rt.contains("containerservice/managedclusters")
            || rt.contains("compute/virtualmachinescalesets")
            || attr_bool(&snap.properties, "requires_runtime_control_write");
        if needs_write {
            out.push(make_finding(
                "DET-130", DOMAIN, AttackPathSeverity::High, &["T1489"], "lock-governance",
                &snap.resource_id, &snap.subscription_id, bundle.now_ms, None, false,
                "ReadOnly resource lock blocks autoscaling, key listing, or runtime state writes",
                "상태 쓰기가 필요한 리소스에 ReadOnly 락이 잘못 적용되어 자동 갱신·오토스케일링 자가 장애 위험이 있습니다.",
                vec![format!("resource_type={}", snap.resource_type)],
            ));
        }
    }
}

fn detect_det_131_spending_limit_suspension_risk(bundle: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for ev in bundle.runtime_events.iter().filter(|e| e.event_type == "billing_credit_check") {
        let days = attr_i64(&ev.attributes, "days_to_exhaustion").unwrap_or(999);
        if attr_bool(&ev.attributes, "spending_limit_enabled") && days <= 7 {
            out.push(make_finding(
                "DET-131", DOMAIN, AttackPathSeverity::Critical, &["T1496"], "finops-resilience",
                &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false,
                format!("Subscription spending limit will auto-disable all resources in {days}d"),
                format!("구독 Spending Limit·크레딧 소진으로 {days}일 내 전체 리소스가 자동 정지될 위험이 있습니다."),
                vec![format!("days_to_exhaustion={days}")],
            ));
        }
    }
}

fn detect_det_132_dataplane_429_throttling_storm(bundle: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for ev in bundle.runtime_events.iter().filter(|e| e.event_type == "dataplane_throttle_metric") {
        let count_429 = attr_u64(&ev.attributes, "http_429_count_5m").unwrap_or(0);
        let ratio = attr_u64(&ev.attributes, "throttle_ratio_pct").unwrap_or(0);
        if count_429 >= 100 || ratio >= 10 {
            out.push(make_finding(
                "DET-132", DOMAIN, AttackPathSeverity::High, &["T1499"], "dataplane-resilience",
                &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false,
                format!("Data-plane 429 throttling storm (429s/5m={count_429}, ratio={ratio}%)"),
                format!("데이터 계층 429 쓰로틀링 폭주(5분 {count_429}건, 비율 {ratio}%)로 연쇄 장애 전조가 감지되었습니다."),
                vec![format!("http_429_count_5m={count_429}"), format!("throttle_ratio_pct={ratio}")],
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::evaluate_domain_l;
    use crate::subscription_security_shield::extended_threats::types::{
        ExtendedResourceSnapshot, ExtendedRuntimeEvent, ExtendedTelemetryBundle,
    };
    use std::collections::{BTreeMap, BTreeSet};

    #[test]
    fn domain_l_empty_bundle_has_zero_false_positives() {
        assert!(evaluate_domain_l(&ExtendedTelemetryBundle::default()).is_empty());
    }

    #[test]
    fn domain_l_detects_all_11_resilience_outage_risks() {
        let mut b = ExtendedTelemetryBundle { now_ms: 1_700_000_000_000, ..Default::default() };
        b.runtime_events.push(ExtendedRuntimeEvent {
            event_type: "credential_expiry_check".into(), target_resource: "/sub/kv/cert".into(),
            subscription_id: "s1".into(), timestamp_ms: 1_000,
            attributes: BTreeMap::from([("days_until_expiry".into(), "5".into()), ("auto_rotate_healthy".into(), "false".into())]),
            ..Default::default()
        });
        b.runtime_events.push(ExtendedRuntimeEvent {
            event_type: "capacity_utilization".into(), target_resource: "/sub/vnet/snet".into(),
            subscription_id: "s1".into(), timestamp_ms: 2_000,
            attributes: BTreeMap::from([("utilization_pct".into(), "91".into()), ("resource_metric".into(), "subnet_ipv4".into())]),
            ..Default::default()
        });
        b.resource_snapshots.push(ExtendedResourceSnapshot {
            resource_id: "/sub/lb".into(), resource_type: "microsoft.network/loadbalancers".into(),
            subscription_id: "s1".into(),
            properties: BTreeMap::from([("snat_failed_connections".into(), "120".into())]), ..Default::default()
        });
        b.resource_snapshots.push(ExtendedResourceSnapshot {
            resource_id: "/sub/nsg".into(), resource_type: "microsoft.network/networksecuritygroups".into(),
            subscription_id: "s1".into(),
            properties: BTreeMap::from([("denied_ips".into(), "168.63.129.16".into())]), ..Default::default()
        });
        b.runtime_events.push(ExtendedRuntimeEvent {
            event_type: "kv_firewall_change".into(), actor: "ops@contoso.test".into(),
            target_resource: "/sub/kv".into(), subscription_id: "s1".into(), timestamp_ms: 3_000,
            attributes: BTreeMap::from([("unallowlisted_dependent_workloads".into(), "3".into())]), ..Default::default()
        });
        b.resource_snapshots.push(ExtendedResourceSnapshot {
            resource_id: "/sub/pdns".into(), resource_type: "microsoft.network/privatednszones".into(),
            subscription_id: "s1".into(),
            properties: BTreeMap::from([("vnet_link_count".into(), "0".into())]), ..Default::default()
        });
        b.runtime_events.push(ExtendedRuntimeEvent {
            event_type: "geo_dr_parity_check".into(), target_resource: "/sub/dr".into(),
            subscription_id: "s1".into(), timestamp_ms: 4_000,
            attributes: BTreeMap::from([("missing_secondary_controls".into(), "2".into())]), ..Default::default()
        });
        b.resource_snapshots.push(ExtendedResourceSnapshot {
            resource_id: "/sub/aks".into(), resource_type: "microsoft.containerservice/managedclusters".into(),
            subscription_id: "s1".into(),
            properties: BTreeMap::from([("k8s_version_eol".into(), "true".into())]), ..Default::default()
        });
        b.resource_snapshots.push(ExtendedResourceSnapshot {
            resource_id: "/sub/st".into(), resource_type: "microsoft.storage/storageaccounts".into(),
            subscription_id: "s1".into(),
            properties: BTreeMap::from([("has_readonly_lock".into(), "true".into())]), ..Default::default()
        });
        b.runtime_events.push(ExtendedRuntimeEvent {
            event_type: "billing_credit_check".into(), target_resource: "/sub".into(),
            subscription_id: "s1".into(), timestamp_ms: 5_000,
            attributes: BTreeMap::from([("days_to_exhaustion".into(), "3".into()), ("spending_limit_enabled".into(), "true".into())]),
            ..Default::default()
        });
        b.runtime_events.push(ExtendedRuntimeEvent {
            event_type: "dataplane_throttle_metric".into(), target_resource: "/sub/cosmos".into(),
            subscription_id: "s1".into(), timestamp_ms: 6_000,
            attributes: BTreeMap::from([("http_429_count_5m".into(), "240".into())]), ..Default::default()
        });
        let ids: BTreeSet<String> = evaluate_domain_l(&b).into_iter().map(|f| f.detector_id).collect();
        for n in 122..=132 {
            assert!(ids.contains(&format!("DET-{n}")), "missing DET-{n}: {ids:?}");
        }
    }
}
