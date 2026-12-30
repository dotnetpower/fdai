// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Domain G: Data Plane, Storage, DB, Messaging & Secrets Theft Detectors (`DET-067`..`DET-077`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use fdai_contracts::subscription_security::AttackPathSeverity;

use super::types::{
    attr, attr_bool, attr_i64, attr_u64, is_in_list_ci, make_finding, ExtendedResourceSnapshot,
    ExtendedRuntimeEvent, ExtendedTelemetryBundle, ExtendedThreatDomain, ExtendedThreatFinding,
};

const DOM: ExtendedThreatDomain = ExtendedThreatDomain::DomainGDataplaneStorage;
const THIRTY_MIN_MS: i64 = 30 * 60 * 1_000;

#[must_use]
pub fn evaluate_domain_g(bundle: &ExtendedTelemetryBundle) -> Vec<ExtendedThreatFinding> {
    let mut out = Vec::new();
    detect_det_068_flash_public_blob(bundle, &mut out);
    for snap in &bundle.resource_snapshots {
        check_det_070_sql_all_azure(bundle.now_ms, snap, &mut out);
        check_det_074_redis_exposure(bundle.now_ms, snap, &mut out);
    }
    for ev in &bundle.runtime_events {
        match ev.event_type.as_str() {
            "storage_sas_issued" => check_det_067(ev, &mut out),
            "cmk_key_disabled_or_revoked" => check_det_069(ev, &mut out),
            "sql_auth_or_admin_changed" => check_det_071(ev, &mut out),
            "cosmos_local_key_dump" => check_det_072(ev, &mut out),
            "messaging_root_key_abuse" => check_det_073(ev, &mut out),
            "recovery_vault_soft_delete_disabled" => check_det_075(ev, &mut out),
            "adf_synapse_external_copy" => check_det_076(ev, &mut out),
            "acr_admin_or_tag_overwrite" => check_det_077(bundle, ev, &mut out),
            _ => {}
        }
    }
    out
}

fn check_det_067(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    let ttl_h = attr_i64(&ev.attributes, "sas_ttl_hours").unwrap_or(0);
    let cnt = attr_u64(&ev.attributes, "issued_count").unwrap_or(1);
    if ttl_h > 24 || cnt >= 10 {
        out.push(make_finding("DET-067", DOM, AttackPathSeverity::Critical, &["T1528"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Bulk or long-lived Storage SAS/User Delegation token issued", "Storage User Delegation/Account SAS가 장기(>24h) 또는 대량 발급되었습니다.", vec![format!("ttl_h={ttl_h}"), format!("count={cnt}")]));
    }
}

fn detect_det_068_flash_public_blob(b: &ExtendedTelemetryBundle, out: &mut Vec<ExtendedThreatFinding>) {
    let mut opened: BTreeMap<String, (i64, String, String)> = BTreeMap::new();
    for ev in &b.runtime_events {
        if ev.event_type == "storage_public_access_toggle" && attr_bool(&ev.attributes, "allow_blob_public_access") {
            opened.insert(ev.target_resource.to_ascii_lowercase(), (ev.timestamp_ms, ev.actor.clone(), ev.subscription_id.clone()));
        }
    }
    for ev in &b.runtime_events {
        if ev.event_type == "storage_public_access_toggle" && !attr_bool(&ev.attributes, "allow_blob_public_access") {
            if let Some(&(ts, ref actor, ref sub)) = opened.get(&ev.target_resource.to_ascii_lowercase()) {
                let dt = ev.timestamp_ms - ts;
                if (0..=THIRTY_MIN_MS).contains(&dt) {
                    out.push(make_finding("DET-068", DOM, AttackPathSeverity::Critical, &["T1530"], actor, &ev.target_resource, sub, ts, Some(ev.timestamp_ms), false, "Flash Public Blob Exposure toggled on and off within 30 minutes", "30분 이내 allowBlobPublicAccess를 일시 개방 후 원복한 Flash Public Exposure가 탐지되었습니다.", vec![format!("open_secs={}", dt / 1_000)]));
                }
            }
        }
    }
}

fn check_det_069(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    if attr_bool(&ev.attributes, "protects_production_data") {
        out.push(make_finding("DET-069", DOM, AttackPathSeverity::Critical, &["T1486"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "CMK Key Vault key disabled/revoked risking Cloud Crypto-Shredding", "데이터 암호화 CMK 키가 비활성화·회수되어 Cloud Crypto-Shredding 랜섬웨어 징후가 탐지되었습니다.", vec![format!("key={}", ev.target_resource)]));
    }
}

fn check_det_070_sql_all_azure(now_ms: i64, snap: &ExtendedResourceSnapshot, out: &mut Vec<ExtendedThreatFinding>) {
    let rt = snap.resource_type.to_ascii_lowercase();
    if (rt.contains("sql/servers/firewallrules") || rt.contains("dbforpostgresql/flexibleservers/firewallrules"))
        && attr(&snap.properties, "startIpAddress") == "0.0.0.0"
        && attr(&snap.properties, "endIpAddress") == "0.0.0.0"
    {
        out.push(make_finding("DET-070", DOM, AttackPathSeverity::High, &["T1190"], "db-firewall-rule", &snap.resource_id, &snap.subscription_id, now_ms, None, false, "SQL/PostgreSQL firewall allows 0.0.0.0 (all Azure tenants/services)", "SQL/PostgreSQL 방화벽에 모든 Azure 리소스를 허용하는 0.0.0.0 규칙이 추가되었습니다.", vec![format!("rule={}", snap.resource_id)]));
    }
}

fn check_det_071(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    if attr_bool(&ev.attributes, "entra_admin_swapped") || attr(&ev.attributes, "azure_ad_only_auth").eq_ignore_ascii_case("false") {
        out.push(make_finding("DET-071", DOM, AttackPathSeverity::Critical, &["T1098"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Azure SQL Entra Admin swapped or local SQL authentication re-enabled", "Azure SQL Entra Admin이 교체되거나 로컬 SQL 인증 백도어가 재활성화되었습니다.", vec![format!("server={}", ev.target_resource)]));
    }
}

fn check_det_072(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    if !attr_bool(&ev.attributes, "disable_local_auth") && attr_bool(&ev.attributes, "list_keys_and_bulk_read") {
        out.push(make_finding("DET-072", DOM, AttackPathSeverity::Critical, &["T1530"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Cosmos DB disableLocalAuth=false paired with listKeys and bulk read", "로컬키가 열린 Cosmos DB에서 listKeys 직후 전 파티션 대량 덤프가 탐지되었습니다.", vec![format!("account={}", ev.target_resource)]));
    }
}

fn check_det_073(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    if attr_bool(&ev.attributes, "root_sas_listed") && (attr_bool(&ev.attributes, "new_consumer_group") || attr_bool(&ev.attributes, "anomalous_ip_consume")) {
        out.push(make_finding("DET-073", DOM, AttackPathSeverity::Critical, &["T1552.001"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Service Bus / Event Hubs RootManageSharedAccessKey theft & stream tap", "Service Bus/Event Hubs 루트 공유키 탈취 후 신규 컨슈머 그룹 도청이 탐지되었습니다.", vec![format!("ns={}", ev.target_resource)]));
    }
}

fn check_det_074_redis_exposure(now_ms: i64, snap: &ExtendedResourceSnapshot, out: &mut Vec<ExtendedThreatFinding>) {
    if snap.resource_type.eq_ignore_ascii_case("Microsoft.Cache/Redis")
        && (attr_bool(&snap.properties, "enableNonSslPort")
            || attr(&snap.properties, "disableAccessKeyAuthentication").eq_ignore_ascii_case("false"))
    {
        out.push(make_finding("DET-074", DOM, AttackPathSeverity::High, &["T1040"], "redis-posture", &snap.resource_id, &snap.subscription_id, now_ms, None, false, "Azure Redis exposes non-TLS port 6379 or static access keys", "Azure Redis Cache에 비TLS 포트(6379) 또는 정적 액세스 키가 노출되어 있습니다.", vec![format!("redis={}", snap.resource_id)]));
    }
}

fn check_det_075(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    if attr(&ev.attributes, "soft_delete_state").eq_ignore_ascii_case("Disabled") {
        out.push(make_finding("DET-075", DOM, AttackPathSeverity::Critical, &["T1490"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Recovery Services Vault Soft Delete disabled risking backup wipe", "Recovery Services Vault의 Soft Delete가 해제되어 백업 파괴 위험이 감지되었습니다.", vec![format!("vault={}", ev.target_resource)]));
    }
}

fn check_det_076(ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    if attr_bool(&ev.attributes, "via_shir") && attr_bool(&ev.attributes, "external_sink_unapproved") {
        out.push(make_finding("DET-076", DOM, AttackPathSeverity::Critical, &["T1567"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "Data Factory / Synapse SHIR pipeline exfiltrating to external sink", "ADF/Synapse Self-Hosted IR 파이프라인이 내부 DB 데이터를 비승인 외부 싱크로 복사했습니다.", vec![format!("pipeline={}", ev.target_resource)]));
    }
}

fn check_det_077(b: &ExtendedTelemetryBundle, ev: &ExtendedRuntimeEvent, out: &mut Vec<ExtendedThreatFinding>) {
    let admin = attr_bool(&ev.attributes, "admin_user_enabled");
    let tag_overwrite = attr_bool(&ev.attributes, "mutable_tag_overwritten") && !is_in_list_ci(&b.ci_principals, &ev.actor);
    if admin || tag_overwrite {
        out.push(make_finding("DET-077", DOM, AttackPathSeverity::Critical, &["T1525"], &ev.actor, &ev.target_resource, &ev.subscription_id, ev.timestamp_ms, None, false, "ACR adminUserEnabled or non-CI mutable tag (:latest) overwrite", "ACR 관리자 계정 활성화 또는 비CI 주체의 가변 이미지 태그 덮어쓰기 백도어가 탐지되었습니다.", vec![format!("admin={admin}"), format!("overwrite={tag_overwrite}")]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn ev(t: &str, ts: i64, pairs: &[(&str, &str)]) -> ExtendedRuntimeEvent {
        let mut attributes = BTreeMap::new();
        for (k, v) in pairs { attributes.insert((*k).to_string(), (*v).to_string()); }
        ExtendedRuntimeEvent { event_type: t.to_string(), actor: "u@example.invalid".to_string(), target_resource: "data-g".to_string(), timestamp_ms: ts, attributes, ..Default::default() }
    }

    #[test]
    fn domain_g_fires_all_11_detectors_and_stays_clean_on_empty() {
        assert!(evaluate_domain_g(&ExtendedTelemetryBundle::default()).is_empty());
        let base = 1_760_000_000_000_i64;
        let mut sql_p = BTreeMap::new();
        sql_p.insert("startIpAddress".to_string(), "0.0.0.0".to_string());
        sql_p.insert("endIpAddress".to_string(), "0.0.0.0".to_string());
        let mut redis_p = BTreeMap::new();
        redis_p.insert("enableNonSslPort".to_string(), "true".to_string());
        let b = ExtendedTelemetryBundle {
            now_ms: base + 10_000,
            resource_snapshots: vec![
                ExtendedResourceSnapshot { resource_type: "Microsoft.Sql/servers/firewallRules".to_string(), resource_id: "fw-70".to_string(), properties: sql_p, ..Default::default() },
                ExtendedResourceSnapshot { resource_type: "Microsoft.Cache/Redis".to_string(), resource_id: "redis-74".to_string(), properties: redis_p, ..Default::default() },
            ],
            runtime_events: vec![
                ev("storage_sas_issued", base, &[("sas_ttl_hours", "168")]),
                ev("storage_public_access_toggle", base, &[("allow_blob_public_access", "true")]),
                ev("storage_public_access_toggle", base + 600_000, &[("allow_blob_public_access", "false")]),
                ev("cmk_key_disabled_or_revoked", base, &[("protects_production_data", "true")]),
                ev("sql_auth_or_admin_changed", base, &[("entra_admin_swapped", "true")]),
                ev("cosmos_local_key_dump", base, &[("disable_local_auth", "false"), ("list_keys_and_bulk_read", "true")]),
                ev("messaging_root_key_abuse", base, &[("root_sas_listed", "true"), ("new_consumer_group", "true")]),
                ev("recovery_vault_soft_delete_disabled", base, &[("soft_delete_state", "Disabled")]),
                ev("adf_synapse_external_copy", base, &[("via_shir", "true"), ("external_sink_unapproved", "true")]),
                ev("acr_admin_or_tag_overwrite", base, &[("mutable_tag_overwritten", "true")]),
            ],
            ..Default::default()
        };
        let ids: BTreeSet<String> = evaluate_domain_g(&b).into_iter().map(|f| f.detector_id).collect();
        for n in 67..=77 {
            assert!(ids.contains(&format!("DET-{n:03}")), "missing DET-{n:03}");
        }
    }
}
