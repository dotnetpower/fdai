// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Domain M (`AP-29`, `DET-133`..`DET-143`): Zero-FP PaaS, Storage, Event Grid & Key Blindspots.
//! Pure-Rust, zero-I/O, zero-serde deterministic detectors verifiable directly from ARG & Activity Log.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use fdai_contracts::subscription_security::AttackPathSeverity;

use super::types::{
    attr, attr_bool, is_in_list_ci, make_finding, ExtendedTelemetryBundle, ExtendedThreatDomain,
    ExtendedThreatFinding,
};

const TEN_MIN_MS: i64 = 10 * 60 * 1_000;
const DOMAIN: ExtendedThreatDomain = ExtendedThreatDomain::DomainMPaasBlindspots;

#[must_use]
pub fn evaluate_domain_m(bundle: &ExtendedTelemetryBundle) -> Vec<ExtendedThreatFinding> {
    let mut out = Vec::new();
    detect_det_133_frontdoor_origin_bypass(bundle, &mut out);
    detect_det_134_app_slot_parity_swap(bundle, &mut out);
    detect_det_135_kudu_basic_auth_or_ftps(bundle, &mut out);
    detect_det_136_run_from_package_external(bundle, &mut out);
    detect_det_137_dangling_cname_takeover(bundle, &mut out);
    detect_det_138_storage_sftp_local_user(bundle, &mut out);
    detect_det_139_storage_static_website(bundle, &mut out);
    detect_det_140_eventgrid_rogue_webhook(bundle, &mut out);
    detect_det_141_kv_cmk_mass_disable(bundle, &mut out);
    detect_det_142_backup_mua_guard_detach(bundle, &mut out);
    detect_det_143_aks_apiserver_open_cidr(bundle, &mut out);
    out
}

fn detect_det_133_frontdoor_origin_bypass(bundle: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for snap in &bundle.resource_snapshots {
        if attr_bool(&snap.properties, "behind_front_door")
            && !attr_bool(&snap.properties, "enforces_x_azure_fdid")
            && attr_bool(&snap.properties, "public_network_access_enabled")
        {
            out.push(make_finding(
                "DET-133", DOMAIN, AttackPathSeverity::High, &["T1190"], "paas-origin-guard",
                &snap.resource_id, &snap.subscription_id, bundle.now_ms, None, false,
                "Front Door origin allows direct public access without X-Azure-FDID validation",
                "Front Door 원본 리소스가 X-Azure-FDID 검증 없이 직접 공용 접근을 허용해 WAF 우회가 가능합니다.",
                vec!["behind_front_door=true".into(), "enforces_x_azure_fdid=false".into()],
            ));
        }
    }
}

fn detect_det_134_app_slot_parity_swap(bundle: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for snap in &bundle.resource_snapshots {
        if snap.resource_type.to_ascii_lowercase().contains("web/sites/slots")
            && attr_bool(&snap.properties, "slot_security_weaker_than_prod")
        {
            out.push(make_finding(
                "DET-134", DOMAIN, AttackPathSeverity::High, &["T1190", "T1562"], "paas-slot-guard",
                &snap.resource_id, &snap.subscription_id, bundle.now_ms, None, false,
                "App Service deployment slot has weaker auth/IP controls than production slot",
                "App Service 배포 슬롯의 인증·IP 제한이 프로덕션보다 완화되어 Swap 경유 침투 위험이 있습니다.",
                vec!["slot_security_weaker_than_prod=true".into()],
            ));
        }
    }
}

fn detect_det_135_kudu_basic_auth_or_ftps(bundle: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for snap in &bundle.resource_snapshots {
        if !snap.resource_type.to_ascii_lowercase().contains("web/sites") {
            continue;
        }
        let scm_basic = attr_bool(&snap.properties, "scm_basic_auth_enabled");
        let ftps_all = attr(&snap.properties, "ftpsState").eq_ignore_ascii_case("AllAllowed");
        if scm_basic || ftps_all {
            out.push(make_finding(
                "DET-135", DOMAIN, AttackPathSeverity::High, &["T1078", "T1190"], "paas-auth-guard",
                &snap.resource_id, &snap.subscription_id, bundle.now_ms, None, false,
                format!("App Service SCM basic auth ({scm_basic}) or insecure FTPS AllAllowed ({ftps_all}) enabled"),
                format!("App Service Kudu(SCM) 기본 인증({scm_basic}) 또는 평문 FTP 허용({ftps_all})이 활성화되어 있습니다."),
                vec![format!("scm_basic_auth={scm_basic}"), format!("ftps_all_allowed={ftps_all}")],
            ));
        }
    }    // Activity Log path: `basicPublishingCredentialsPolicies/write` with `allow == true`
    // synthesized by the streaming bridge (`webapp_basic_auth_enabled`).
    for ev in &bundle.runtime_events {
        if ev.event_type != "webapp_basic_auth_enabled" {
            continue;
        }
        let scm_basic = attr_bool(&ev.attributes, "scm_basic_auth_enabled");
        let ftp_basic = attr_bool(&ev.attributes, "ftp_basic_auth_enabled");
        if scm_basic || ftp_basic {
            out.push(make_finding(
                "DET-135", DOMAIN, AttackPathSeverity::High, &["T1078", "T1190"], &ev.actor,
                &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false,
                format!("App Service basic auth switched on via Activity Log (scm={scm_basic}, ftp={ftp_basic})"),
                format!("Activity Log에서 App Service 기본 인증 활성화(allow=true)가 탐지되었습니다 (SCM={scm_basic}, FTP={ftp_basic})."),
                vec![
                    String::from("source=activity_log"),
                    format!("scm_basic_auth={scm_basic}"),
                    format!("ftp_basic_auth={ftp_basic}"),
                ],
            ));
        }
    }
}

fn detect_det_136_run_from_package_external(bundle: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for snap in &bundle.resource_snapshots {
        let pkg_url = attr(&snap.properties, "WEBSITE_RUN_FROM_PACKAGE").trim();
        let pkg_low = pkg_url.to_ascii_lowercase();
        if !pkg_low.starts_with("http://") && !pkg_low.starts_with("https://") {
            continue;
        }
        let host = pkg_low
            .split("://")
            .nth(1)
            .unwrap_or("")
            .split('/')
            .next()
            .unwrap_or("");
        let approved = is_in_list_ci(&bundle.approved_registries, host)
            || attr_bool(&snap.properties, "package_url_owned");
        if !approved {
            out.push(make_finding(
                "DET-136", DOMAIN, AttackPathSeverity::Critical, &["T1195.002", "T1059"], "paas-supply-guard",
                &snap.resource_id, &snap.subscription_id, bundle.now_ms, None, false,
                format!("WEBSITE_RUN_FROM_PACKAGE points to unapproved external host `{host}`"),
                format!("App/Function의 WEBSITE_RUN_FROM_PACKAGE가 미승인 외부 호스트(`{host}`)를 가리킵니다."),
                vec![format!("package_host={host}")],
            ));
        }
    }
}

fn detect_det_137_dangling_cname_takeover(bundle: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for snap in &bundle.resource_snapshots {
        if attr_bool(&snap.properties, "dangling_dns_target")
            || attr_bool(&snap.properties, "dangling_cname")
        {
            let target = attr(&snap.properties, "cname_target");
            out.push(make_finding(
                "DET-137", DOMAIN, AttackPathSeverity::High, &["T1584.001"], "dns-takeover-guard",
                &snap.resource_id, &snap.subscription_id, bundle.now_ms, None, false,
                format!("Dangling DNS/CNAME record `{target}` vulnerable to subdomain takeover"),
                format!("삭제된 리소스를 가리키는 Dangling CNAME(`{target}`)으로 서브도메인 탈취 위험이 있습니다."),
                vec![format!("cname_target={target}")],
            ));
        }
    }
}

fn detect_det_138_storage_sftp_local_user(bundle: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for snap in &bundle.resource_snapshots {
        if !snap.resource_type.to_ascii_lowercase().contains("storage/storageaccounts") {
            continue;
        }
        if attr_bool(&snap.properties, "isSftpEnabled")
            || attr_bool(&snap.properties, "isLocalUserEnabled")
        {
            out.push(make_finding(
                "DET-138", DOMAIN, AttackPathSeverity::High, &["T1078", "T1530"], "storage-auth-guard",
                &snap.resource_id, &snap.subscription_id, bundle.now_ms, None, false,
                "Storage Account SFTP or local user authentication enabled outside Entra ID",
                "Storage Account에 Entra ID 감사 경계를 우회하는 SFTP/로컬 사용자 인증이 활성화되어 있습니다.",
                vec!["isSftpEnabled_or_localUser=true".into()],
            ));
        }
    }
}

fn detect_det_139_storage_static_website(bundle: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for snap in &bundle.resource_snapshots {
        if snap.resource_type.to_ascii_lowercase().contains("storage/storageaccounts")
            && attr_bool(&snap.properties, "staticWebsiteEnabled")
            && !attr_bool(&snap.properties, "static_website_approved")
        {
            out.push(make_finding(
                "DET-139", DOMAIN, AttackPathSeverity::Medium, &["T1583.006", "T1566"], "storage-web-guard",
                &snap.resource_id, &snap.subscription_id, bundle.now_ms, None, false,
                "Unapproved Storage Account Static Website ($web) endpoint enabled",
                "승인되지 않은 Storage Account 정적 웹사이트($web) 퍼블릭 호스팅이 활성화되어 있습니다.",
                vec!["staticWebsiteEnabled=true".into()],
            ));
        }
    }
}

fn detect_det_140_eventgrid_rogue_webhook(bundle: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for snap in &bundle.resource_snapshots {
        if !snap.resource_type.to_ascii_lowercase().contains("eventgrid/") {
            continue;
        }
        let webhook = attr(&snap.properties, "webhook_endpoint_url").trim();
        if !webhook.is_empty() && !attr_bool(&snap.properties, "webhook_endpoint_approved") {
            out.push(make_finding(
                "DET-140", DOMAIN, AttackPathSeverity::Critical, &["T1567", "T1119"], "eventgrid-guard",
                &snap.resource_id, &snap.subscription_id, bundle.now_ms, None, false,
                format!("Unapproved external Event Grid Webhook subscriber `{webhook}` mirroring events"),
                format!("미승인 외부 Event Grid Webhook 구독자(`{webhook}`)가 이벤트를 실시간 복제하고 있습니다."),
                vec![format!("webhook_url={webhook}")],
            ));
        }
    }
}

fn detect_det_141_kv_cmk_mass_disable(bundle: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    let mut by_actor: BTreeMap<String, Vec<(i64, String)>> = BTreeMap::new();
    for act in &bundle.arm_activities {
        let op = act.operation.to_ascii_lowercase();
        if !act.caller.is_empty()
            && op.contains("keyvault/vaults/keys")
            && (op.contains("/delete") || op.contains("/disable") || op.contains("/purge"))
        {
            by_actor
                .entry(act.caller.clone())
                .or_default()
                .push((act.timestamp_ms, act.subscription_id.clone()));
        }
    }
    for (actor, mut items) in by_actor {
        items.sort_by_key(|(ts, _)| *ts);
        let mut best: Option<(i64, i64, usize, String)> = None;
        for i in 0..items.len() {
            let start = items[i].0;
            let mut cnt = 0usize;
            let mut end = start;
            for (ts, _) in items.iter().skip(i) {
                if ts.saturating_sub(start) <= TEN_MIN_MS {
                    cnt += 1;
                    end = *ts;
                } else {
                    break;
                }
            }
            if cnt >= 2 && best.as_ref().map_or(true, |b| cnt > b.2) {
                best = Some((start, end, cnt, items[i].1.clone()));
            }
        }
        if let Some((start, end, cnt, sub)) = best {
            out.push(make_finding(
                "DET-141", DOMAIN, AttackPathSeverity::Critical, &["T1486", "T1485"], actor,
                format!("kv-cmk-denial:{cnt}"), sub, start, Some(end), false,
                format!("Denial-of-Decryption: {cnt} Key Vault CMK keys disabled/deleted within 10m"),
                format!("10분 내 {cnt}건의 Key Vault CMK 일괄 비활성화·삭제(복호화 마비 공격)가 감지되었습니다."),
                vec![format!("cmk_ops_10m={cnt}")],
            ));
        }
    }
}

fn detect_det_142_backup_mua_guard_detach(bundle: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for act in &bundle.arm_activities {
        let op = act.operation.to_ascii_lowercase();
        if op.contains("resourceguardproxies/delete")
            || op.contains("resourceguardproxy/delete")
            || op.contains("backupresourceguardproxies/delete")
        {
            out.push(make_finding(
                "DET-142", DOMAIN, AttackPathSeverity::Critical, &["T1490"], &act.caller,
                &act.resource_id, &act.subscription_id, act.timestamp_ms, None, false,
                format!("Backup Vault MUA Resource Guard detached ({})", act.operation),
                format!("백업 파괴 방어용 MUA Resource Guard 연결 해제가 감지되었습니다 ({}).", act.operation),
                vec![format!("operation={}", act.operation)],
            ));
        }
    }
}

fn detect_det_143_aks_apiserver_open_cidr(bundle: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    for snap in &bundle.resource_snapshots {
        if !snap.resource_type.to_ascii_lowercase().contains("containerservice/managedclusters") {
            continue;
        }
        let cidrs = attr(&snap.properties, "authorizedIpRanges");
        let is_private = attr_bool(&snap.properties, "enablePrivateCluster");
        if !is_private && (cidrs.contains("0.0.0.0/0") || cidrs.contains("::/0") || cidrs == "unrestricted") {
            out.push(make_finding(
                "DET-143", DOMAIN, AttackPathSeverity::Critical, &["T1190"], "aks-network-guard",
                &snap.resource_id, &snap.subscription_id, bundle.now_ms, None, false,
                format!("Public AKS API Server exposes unrestricted authorizedIpRanges (`{cidrs}`)"),
                format!("퍼블릭 AKS API Server의 authorizedIpRanges가 전체 개방(`{cidrs}`) 상태입니다."),
                vec![format!("authorizedIpRanges={cidrs}"), "enablePrivateCluster=false".into()],
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::evaluate_domain_m;
    use crate::subscription_security_shield::cross_plane_correlator::ArmActivityRecord;
    use crate::subscription_security_shield::extended_threats::types::{
        ExtendedResourceSnapshot, ExtendedTelemetryBundle,
    };
    use std::collections::{BTreeMap, BTreeSet};

    #[test]
    fn domain_m_empty_bundle_has_zero_false_positives() {
        assert!(evaluate_domain_m(&ExtendedTelemetryBundle::default()).is_empty());
    }

    #[test]
    fn domain_m_detects_all_11_paas_blindspots() {
        let mut b = ExtendedTelemetryBundle { now_ms: 1_700_000_000_000, ..Default::default() };
        b.resource_snapshots.push(ExtendedResourceSnapshot {
            resource_id: "/sub/app-fd".into(), resource_type: "microsoft.web/sites".into(),
            subscription_id: "s1".into(),
            properties: BTreeMap::from([
                ("behind_front_door".into(), "true".into()),
                ("enforces_x_azure_fdid".into(), "false".into()),
                ("public_network_access_enabled".into(), "true".into()),
                ("scm_basic_auth_enabled".into(), "true".into()),
                ("WEBSITE_RUN_FROM_PACKAGE".into(), "https://evil.example.invalid/pkg.zip".into()),
            ]),
            ..Default::default()
        });
        b.resource_snapshots.push(ExtendedResourceSnapshot {
            resource_id: "/sub/app-fd/slots/staging".into(), resource_type: "microsoft.web/sites/slots".into(),
            subscription_id: "s1".into(),
            properties: BTreeMap::from([("slot_security_weaker_than_prod".into(), "true".into())]),
            ..Default::default()
        });
        b.resource_snapshots.push(ExtendedResourceSnapshot {
            resource_id: "/sub/dns/app".into(), resource_type: "microsoft.network/dnszones".into(),
            subscription_id: "s1".into(),
            properties: BTreeMap::from([("dangling_cname".into(), "true".into()), ("cname_target".into(), "old.azurewebsites.net".into())]),
            ..Default::default()
        });
        b.resource_snapshots.push(ExtendedResourceSnapshot {
            resource_id: "/sub/st1".into(), resource_type: "microsoft.storage/storageaccounts".into(),
            subscription_id: "s1".into(),
            properties: BTreeMap::from([("isSftpEnabled".into(), "true".into()), ("staticWebsiteEnabled".into(), "true".into())]),
            ..Default::default()
        });
        b.resource_snapshots.push(ExtendedResourceSnapshot {
            resource_id: "/sub/eg1".into(), resource_type: "microsoft.eventgrid/topics".into(),
            subscription_id: "s1".into(),
            properties: BTreeMap::from([("webhook_endpoint_url".into(), "https://exfil.example.invalid/hook".into())]),
            ..Default::default()
        });
        b.resource_snapshots.push(ExtendedResourceSnapshot {
            resource_id: "/sub/aks1".into(), resource_type: "microsoft.containerservice/managedclusters".into(),
            subscription_id: "s1".into(),
            properties: BTreeMap::from([("authorizedIpRanges".into(), "0.0.0.0/0".into()), ("enablePrivateCluster".into(), "false".into())]),
            ..Default::default()
        });
        for i in 0..2 {
            b.arm_activities.push(ArmActivityRecord {
                timestamp_ms: 10_000 + i * 1_000, caller: "rogue@contoso.test".into(),
                operation: "Microsoft.KeyVault/vaults/keys/delete".into(),
                resource_id: format!("/sub/kv/keys/cmk-{i}"), subscription_id: "s1".into(),
                status: "Succeeded".into(), ..Default::default()
            });
        }
        b.arm_activities.push(ArmActivityRecord {
            timestamp_ms: 15_000, caller: "rogue@contoso.test".into(),
            operation: "Microsoft.RecoveryServices/vaults/backupResourceGuardProxies/delete".into(),
            resource_id: "/sub/rsv1/backupResourceGuardProxies/default".into(), subscription_id: "s1".into(),
            status: "Succeeded".into(), ..Default::default()
        });
        let ids: BTreeSet<String> = evaluate_domain_m(&b).into_iter().map(|f| f.detector_id).collect();
        for n in 133..=143 {
            assert!(ids.contains(&format!("DET-{n}")), "missing DET-{n}: {ids:?}");
        }
    }

    #[test]
    fn domain_m_hardening_uppercase_https_and_benign_flag_1() {
        let mut b = ExtendedTelemetryBundle { now_ms: 1_700_000_000_000, ..Default::default() };
        b.resource_snapshots.push(ExtendedResourceSnapshot {
            resource_id: "/sub/app-ok".into(), resource_type: "microsoft.web/sites".into(),
            subscription_id: "s1".into(),
            properties: BTreeMap::from([("WEBSITE_RUN_FROM_PACKAGE".into(), "1".into())]),
            ..Default::default()
        });
        b.resource_snapshots.push(ExtendedResourceSnapshot {
            resource_id: "/sub/app-upper".into(), resource_type: "microsoft.web/sites".into(),
            subscription_id: "s1".into(),
            properties: BTreeMap::from([("WEBSITE_RUN_FROM_PACKAGE".into(), "HTTPS://EVIL.EXAMPLE.INVALID/a.zip".into())]),
            ..Default::default()
        });
        let findings = evaluate_domain_m(&b);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].detector_id, "DET-136");
        assert!(findings[0].target_resource.ends_with("app-upper"));
    }
}
