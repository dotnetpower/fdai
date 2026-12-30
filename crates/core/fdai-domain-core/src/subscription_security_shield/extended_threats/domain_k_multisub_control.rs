// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Domain K (`AP-27`, `DET-111`..`DET-121`): Multi-Subscription Lateral & Control-Plane Integrity.
//! Pure-Rust, zero-I/O, zero-serde deterministic detectors for 50+ Azure subscription governance.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::subscription_security::AttackPathSeverity;

use super::types::{
    attr, attr_bool, attr_i64, attr_u64, is_in_list_ci, make_finding, ExtendedTelemetryBundle,
    ExtendedThreatDomain, ExtendedThreatFinding,
};

const FIFTEEN_MIN_MS: i64 = 15 * 60 * 1_000;
const TEN_MIN_MS: i64 = 10 * 60 * 1_000;
const DOMAIN: ExtendedThreatDomain = ExtendedThreatDomain::DomainKMultiSubControl;

#[must_use]
pub fn evaluate_domain_k(bundle: &ExtendedTelemetryBundle) -> Vec<ExtendedThreatFinding> {
    let mut out = Vec::new();
    detect_det_111_multisub_lateral_blast(bundle, &mut out);
    detect_det_112_subscription_transfer(bundle, &mut out);
    detect_det_113_nonprod_to_prod_peering(bundle, &mut out);
    detect_det_114_multisub_policy_drift_surge(bundle, &mut out);
    detect_det_115_unbounded_policy_exemptions(bundle, &mut out);
    detect_det_116_cross_service_listkeys_sweep(bundle, &mut out);
    detect_det_117_forbidden_region_sprawl(bundle, &mut out);
    detect_det_118_anti_containment_rollback(bundle, &mut out);
    detect_det_119_blast_radius_anomaly(bundle, &mut out);
    detect_det_120_break_glass_unauthorized_use(bundle, &mut out);
    detect_det_121_disabled_account_active_usage(bundle, &mut out);
    out
}

fn is_within_change_window(bundle: &ExtendedTelemetryBundle, actor: &str, ts_ms: i64) -> bool {
    bundle.change_windows.iter().any(|w| {
        ts_ms >= w.start_ms
            && ts_ms <= w.end_ms
            && (w.allowed_actors.is_empty() || is_in_list_ci(&w.allowed_actors, actor))
    })
}

fn best_distinct_window(items: &[(i64, String)], window_ms: i64, min_distinct: usize) -> Option<(i64, i64, usize)> {
    let mut best: Option<(i64, i64, usize)> = None;
    for i in 0..items.len() {
        let start = items[i].0;
        let mut set = BTreeSet::new();
        let mut end = start;
        for (ts, val) in items.iter().skip(i) {
            if ts.saturating_sub(start) <= window_ms {
                set.insert(val.as_str());
                end = *ts;
            } else {
                break;
            }
        }
        if set.len() >= min_distinct && best.map_or(true, |b| set.len() > b.2) {
            best = Some((start, end, set.len()));
        }
    }
    best
}

fn detect_det_111_multisub_lateral_blast(
    bundle: &ExtendedTelemetryBundle,
    out: &mut Vec<ExtendedThreatFinding>,
) {
    let mut by_actor: BTreeMap<String, Vec<(i64, String)>> = BTreeMap::new();
    for act in &bundle.arm_activities {
        let op = act.operation.to_ascii_lowercase();
        if act.caller.is_empty()
            || act.subscription_id.is_empty()
            || (!op.contains("/write") && !op.contains("/delete") && !op.contains("/list"))
        {
            continue;
        }
        by_actor
            .entry(act.caller.clone())
            .or_default()
            .push((act.timestamp_ms, act.subscription_id.clone()));
    }
    for (actor, mut items) in by_actor {
        if is_in_list_ci(&bundle.ci_principals, &actor) {
            continue;
        }
        items.sort_by_key(|(ts, _)| *ts);
        if let Some((start, end, count)) = best_distinct_window(&items, FIFTEEN_MIN_MS, 3) {
            out.push(make_finding(
                "DET-111",
                DOMAIN,
                AttackPathSeverity::Critical,
                &["T1078.004", "T1021"],
                actor,
                format!("multi-subscription:{count}"),
                "multi-subscription",
                start,
                Some(end),
                false,
                format!("Multi-subscription lateral blast across {count} subscriptions within 15m"),
                format!("15분 이내 {count}개 구독에 걸친 다중 구독 횡적 확산 활동이 감지되었습니다."),
                vec![format!("subscriptions_touched={count}")],
            ));
        }
    }
}

fn detect_det_112_subscription_transfer(
    bundle: &ExtendedTelemetryBundle,
    out: &mut Vec<ExtendedThreatFinding>,
) {
    for act in &bundle.arm_activities {
        let op = act.operation.to_ascii_lowercase();
        if op.contains("microsoft.subscription/subscriptions/transfer")
            || op.contains("microsoft.billing/billingaccounts/transfers")
            || op.contains("changedirectory")
            || (op.contains("microsoft.subscription/aliases/write")
                && act.resource_id.to_ascii_lowercase().contains("transfer"))
        {
            out.push(make_finding(
                "DET-112",
                DOMAIN,
                AttackPathSeverity::Critical,
                &["T1098", "T1578"],
                &act.caller,
                &act.resource_id,
                &act.subscription_id,
                act.timestamp_ms,
                None,
                false,
                format!("Cross-tenant subscription transfer attempted ({})", act.operation),
                format!("구독 타 테넌트 이전 또는 디렉터리 변경 시도가 감지되었습니다 ({}).", act.operation),
                vec![format!("operation={}", act.operation)],
            ));
        }
    }
}

fn detect_det_113_nonprod_to_prod_peering(
    bundle: &ExtendedTelemetryBundle,
    out: &mut Vec<ExtendedThreatFinding>,
) {
    for snap in &bundle.resource_snapshots {
        let remote_sub = attr(&snap.properties, "remote_peering_subscription_id");
        if remote_sub.is_empty() || remote_sub.eq_ignore_ascii_case(&snap.subscription_id) {
            continue;
        }
        let local_prod = is_in_list_ci(&bundle.prod_subscriptions, &snap.subscription_id)
            || attr(&snap.tags, "environment").eq_ignore_ascii_case("prod");
        let local_nonprod = is_in_list_ci(&bundle.nonprod_subscriptions, &snap.subscription_id)
            || matches!(
                attr(&snap.tags, "environment").to_ascii_lowercase().as_str(),
                "dev" | "sandbox" | "test" | "nonprod"
            );
        let remote_prod = is_in_list_ci(&bundle.prod_subscriptions, remote_sub);
        let remote_nonprod = is_in_list_ci(&bundle.nonprod_subscriptions, remote_sub);
        if (local_prod && remote_nonprod) || (local_nonprod && remote_prod) {
            out.push(make_finding(
                "DET-113",
                DOMAIN,
                AttackPathSeverity::Critical,
                &["T1133", "T1021"],
                "network-peering-control",
                &snap.resource_id,
                &snap.subscription_id,
                bundle.now_ms,
                None,
                false,
                format!("Unauthorized non-prod to prod VNet peering ({} <-> {remote_sub})", snap.subscription_id),
                format!("비프로덕션·프로덕션 구독 간 무단 VNet/vWAN Peering 연결이 감지되었습니다 ({} <-> {remote_sub}).", snap.subscription_id),
                vec![format!("remote_subscription={remote_sub}")],
            ));
        }
    }
}

fn detect_det_114_multisub_policy_drift_surge(
    bundle: &ExtendedTelemetryBundle,
    out: &mut Vec<ExtendedThreatFinding>,
) {
    let mut by_key: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for ev in &bundle.runtime_events {
        if ev.event_type == "policy_drift" && !ev.subscription_id.is_empty() {
            let drift_key = attr(&ev.attributes, "drift_signature");
            if !drift_key.is_empty() {
                by_key
                    .entry(drift_key.to_string())
                    .or_default()
                    .insert(ev.subscription_id.clone());
            }
        }
    }
    for (sig, subs) in by_key {
        if subs.len() >= 3 {
            out.push(make_finding(
                "DET-114",
                DOMAIN,
                AttackPathSeverity::High,
                &["T1562"],
                "multi-subscription-drift",
                format!("policy-drift:{sig}"),
                "multi-subscription",
                bundle.now_ms,
                None,
                false,
                format!("The same policy change `{sig}` spread across {} subscriptions", subs.len()),
                format!("같은 정책 변경(`{sig}`)이 {}개 구독에 동시 확산되었습니다.", subs.len()),
                vec![format!("affected_subscriptions={}", subs.len())],
            ));
        }
    }
}

fn detect_det_115_unbounded_policy_exemptions(
    bundle: &ExtendedTelemetryBundle,
    out: &mut Vec<ExtendedThreatFinding>,
) {
    for snap in &bundle.resource_snapshots {
        if !snap
            .resource_type
            .to_ascii_lowercase()
            .contains("authorization/policyexemptions")
        {
            continue;
        }
        let expires = attr(&snap.properties, "expiresOn").trim();
        let computed_days = crate::subscription_security_shield::entra_signin_detector::parse_iso8601_utc_ms(expires)
            .filter(|&exp_ms| bundle.now_ms > 0 && exp_ms > bundle.now_ms)
            .map(|exp_ms| ((exp_ms - bundle.now_ms) / 86_400_000) as u64)
            .unwrap_or(0);
        let ttl_days = attr_u64(&snap.properties, "exemption_ttl_days")
            .unwrap_or(0)
            .max(computed_days);
        if expires.is_empty()
            || expires.eq_ignore_ascii_case("null")
            || expires.eq_ignore_ascii_case("none")
            || ttl_days >= 365
        {
            out.push(make_finding(
                "DET-115",
                DOMAIN,
                AttackPathSeverity::High,
                &["T1562"],
                attr(&snap.properties, "createdBy"),
                &snap.resource_id,
                &snap.subscription_id,
                bundle.now_ms,
                None,
                false,
                format!("Unbounded or >=365d Azure Policy Exemption `{}`", snap.resource_id),
                format!("만료 기한이 없거나 1년 이상인 장기 Azure Policy 예외가 감지되었습니다 ({}).", snap.resource_id),
                vec![format!("expiresOn={expires}"), format!("ttl_days={ttl_days}")],
            ));
        }
    }
}

fn detect_det_116_cross_service_listkeys_sweep(
    bundle: &ExtendedTelemetryBundle,
    out: &mut Vec<ExtendedThreatFinding>,
) {
    let mut by_actor: BTreeMap<String, Vec<(i64, String)>> = BTreeMap::new();
    let mut actor_sub: BTreeMap<String, String> = BTreeMap::new();
    for act in &bundle.arm_activities {
        let op = act.operation.to_ascii_lowercase();
        if act.caller.is_empty()
            || (!op.contains("/listkeys")
                && !op.contains("/listsecrets")
                && !op.contains("/listcredentials")
                && !op.contains("/listadmincredentials"))
        {
            continue;
        }
        let prov = op.split('/').next().unwrap_or("unknown").to_string();
        by_actor.entry(act.caller.clone()).or_default().push((act.timestamp_ms, prov));
        actor_sub.entry(act.caller.clone()).or_insert_with(|| act.subscription_id.clone());
    }
    for (actor, mut items) in by_actor {
        items.sort_by_key(|(ts, _)| *ts);
        if let Some((start, end, count)) = best_distinct_window(&items, TEN_MIN_MS, 5) {
            let sub = actor_sub.remove(&actor).unwrap_or_default();
            out.push(make_finding(
                "DET-116",
                DOMAIN,
                AttackPathSeverity::Critical,
                &["T1552.001", "T1528"],
                actor,
                format!("cross-service-keys:{count}"),
                sub,
                start,
                Some(end),
                false,
                format!("Cross-service listKeys/listSecrets sweep across {count} providers in 10m"),
                format!("10분 내 {count}종 Azure 서비스의 마스터 키/시크릿 연속 스위핑이 감지되었습니다."),
                vec![format!("providers_swept={count}")],
            ));
        }
    }
}

fn detect_det_117_forbidden_region_sprawl(
    bundle: &ExtendedTelemetryBundle,
    out: &mut Vec<ExtendedThreatFinding>,
) {
    if bundle.approved_regions.is_empty() {
        return;
    }
    for snap in &bundle.resource_snapshots {
        let loc = snap.location.trim();
        if loc.is_empty() || loc.eq_ignore_ascii_case("global") {
            continue;
        }
        if !is_in_list_ci(&bundle.approved_regions, loc) {
            out.push(make_finding(
                "DET-117",
                DOMAIN,
                AttackPathSeverity::High,
                &["T1535", "T1496"],
                "region-governance",
                &snap.resource_id,
                &snap.subscription_id,
                bundle.now_ms,
                None,
                false,
                format!("Resource deployed in unapproved region `{loc}`"),
                format!("승인되지 않은 해외 리전(`{loc}`)에 리소스가 생성되었습니다."),
                vec![format!("location={loc}"), format!("type={}", snap.resource_type)],
            ));
        }
    }
}

fn detect_det_118_anti_containment_rollback(
    bundle: &ExtendedTelemetryBundle,
    out: &mut Vec<ExtendedThreatFinding>,
) {
    let blocks: Vec<(i64, &str, &str)> = bundle
        .runtime_events
        .iter()
        .filter(|e| e.event_type == "containment_applied")
        .map(|e| (e.timestamp_ms, e.target_resource.as_str(), e.subscription_id.as_str()))
        .collect();
    for ev in bundle.runtime_events.iter().filter(|e| e.event_type == "containment_reverted") {
        let matched = blocks.iter().find(|(ts, target, _)| {
            target.eq_ignore_ascii_case(&ev.target_resource)
                && ev.timestamp_ms >= *ts
                && ev.timestamp_ms.saturating_sub(*ts) <= FIFTEEN_MIN_MS
        });
        if let Some((start, _, sub)) = matched {
            let sub_id = if ev.subscription_id.is_empty() { *sub } else { ev.subscription_id.as_str() };
            out.push(make_finding(
                "DET-118",
                DOMAIN,
                AttackPathSeverity::Critical,
                &["T1562.001", "T1098"],
                &ev.actor,
                &ev.target_resource,
                sub_id,
                *start,
                Some(ev.timestamp_ms),
                false,
                "Anti-containment backdoor reverted isolation/NSG block within 15m",
                "격리·차단 조치 직후 15분 내 자동 롤백(침해 대응 방해) 백도어가 감지되었습니다.",
                vec![format!("revert_delta_ms={}", ev.timestamp_ms.saturating_sub(*start))],
            ));
        }
    }
}

fn detect_det_119_blast_radius_anomaly(
    bundle: &ExtendedTelemetryBundle,
    out: &mut Vec<ExtendedThreatFinding>,
) {
    let mut by_actor: BTreeMap<String, Vec<(i64, String)>> = BTreeMap::new();
    for act in &bundle.arm_activities {
        let op = act.operation.to_ascii_lowercase();
        if !act.caller.is_empty() && (op.ends_with("/delete") || op.contains("/delete/")) {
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
            let mut count = 0usize;
            let mut end = start;
            for (ts, _) in items.iter().skip(i) {
                if ts.saturating_sub(start) <= TEN_MIN_MS {
                    count += 1;
                    end = *ts;
                } else {
                    break;
                }
            }
            if count >= 20 && best.as_ref().map_or(true, |b| count > b.2) {
                best = Some((start, end, count, items[i].1.clone()));
            }
        }
        if let Some((start, end, count, sub)) = best {
            out.push(make_finding(
                "DET-119",
                DOMAIN,
                AttackPathSeverity::Critical,
                &["T1485", "T1490"],
                actor,
                format!("mass-delete:{count}"),
                sub,
                start,
                Some(end),
                false,
                format!("Blast radius anomaly: {count} destructive ARM delete calls within 10m"),
                format!("10분 이내 {count}건의 대규모 ARM 리소스 삭제(Blast Radius 이상)가 감지되었습니다."),
                vec![format!("delete_count_10m={count}")],
            ));
        }
    }
}

fn detect_det_120_break_glass_unauthorized_use(
    bundle: &ExtendedTelemetryBundle,
    out: &mut Vec<ExtendedThreatFinding>,
) {
    for si in &bundle.entra_signins {
        let upn_low = si.user_principal_name.to_ascii_lowercase();
        let is_bg = is_in_list_ci(&bundle.break_glass_accounts, &si.user_principal_name)
            || upn_low.contains("breakglass")
            || upn_low.contains("emergency-admin");
        if is_bg && !is_within_change_window(bundle, &si.user_principal_name, si.timestamp_ms) {
            out.push(make_finding(
                "DET-120",
                DOMAIN,
                AttackPathSeverity::Critical,
                &["T1078.004"],
                &si.user_principal_name,
                format!("entra:break-glass:{}", si.user_principal_name),
                "tenant",
                si.timestamp_ms,
                None,
                false,
                format!("Unauthorized Break-Glass emergency account sign-in from {}", si.ip_address),
                format!("승인된 변경 창 밖에서 Break-Glass 긴급 액세스 계정 로그인이 감지되었습니다 ({}).", si.ip_address),
                vec![format!("ip={}", si.ip_address), format!("app={}", si.app_display_name)],
            ));
        }
    }
}

fn detect_det_121_disabled_account_active_usage(
    bundle: &ExtendedTelemetryBundle,
    out: &mut Vec<ExtendedThreatFinding>,
) {
    for ev in &bundle.runtime_events {
        if ev.event_type == "identity_api_activity"
            && attr_bool(&ev.attributes, "account_disabled")
            && attr_i64(&ev.attributes, "active_calls").unwrap_or(1) > 0
        {
            out.push(make_finding(
                "DET-121",
                DOMAIN,
                AttackPathSeverity::High,
                &["T1078.004", "T1528"],
                &ev.actor,
                &ev.target_resource,
                &ev.subscription_id,
                ev.timestamp_ms,
                None,
                false,
                format!("Disabled account `{}` still has active residual RBAC/token calls", ev.actor),
                format!("비활성화된 계정(`{}`)의 잔존 RBAC·토큰 API 호출이 감지되었습니다.", ev.actor),
                vec![format!("actor={}", ev.actor), format!("target={}", ev.target_resource)],
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::evaluate_domain_k;
    use crate::subscription_security_shield::cross_plane_correlator::ArmActivityRecord;
    use crate::subscription_security_shield::entra_signin_detector::EntraSignInRecord;
    use crate::subscription_security_shield::extended_threats::types::{
        ExtendedResourceSnapshot, ExtendedRuntimeEvent, ExtendedTelemetryBundle,
    };
    use std::collections::{BTreeMap, BTreeSet};

    #[test]
    fn domain_k_empty_bundle_has_zero_false_positives() {
        assert!(evaluate_domain_k(&ExtendedTelemetryBundle::default()).is_empty());
    }

    #[test]
    fn domain_k_detects_all_11_multisub_control_threats() {
        let mut b = ExtendedTelemetryBundle {
            now_ms: 1_700_000_000_000,
            approved_regions: vec!["koreacentral".into(), "eastus2".into()],
            prod_subscriptions: vec!["sub-prod-1".into()],
            nonprod_subscriptions: vec!["sub-dev-1".into()],
            break_glass_accounts: vec!["bg01@contoso.test".into()],
            ..Default::default()
        };
        for (idx, sub) in ["sub-1", "sub-2", "sub-3"].iter().enumerate() {
            b.arm_activities.push(ArmActivityRecord {
                timestamp_ms: 1_000 + (idx as i64) * 1_000,
                caller: "alice@contoso.test".into(),
                operation: "Microsoft.Compute/virtualMachines/write".into(),
                resource_id: format!("/subscriptions/{sub}/vm1"),
                subscription_id: (*sub).into(),
                status: "Succeeded".into(),
                ..Default::default()
            });
        }
        b.arm_activities.push(ArmActivityRecord {
            timestamp_ms: 2_000,
            caller: "rogue@contoso.test".into(),
            operation: "Microsoft.Subscription/subscriptions/transfer/action".into(),
            resource_id: "/subscriptions/sub-prod-1".into(),
            subscription_id: "sub-prod-1".into(),
            status: "Succeeded".into(),
            ..Default::default()
        });
        for (i, prov) in ["Microsoft.Storage", "Microsoft.DocumentDB", "Microsoft.CognitiveServices", "Microsoft.ServiceBus", "Microsoft.Cache"].iter().enumerate() {
            b.arm_activities.push(ArmActivityRecord {
                timestamp_ms: 10_000 + (i as i64) * 500,
                caller: "sweeper@contoso.test".into(),
                operation: format!("{prov}/accounts/listKeys/action"),
                resource_id: format!("/subscriptions/sub-prod-1/{prov}/a"),
                subscription_id: "sub-prod-1".into(),
                status: "Succeeded".into(),
                ..Default::default()
            });
        }
        for i in 0..20 {
            b.arm_activities.push(ArmActivityRecord {
                timestamp_ms: 20_000 + (i as i64) * 100,
                caller: "wiper@contoso.test".into(),
                operation: "Microsoft.Compute/virtualMachines/delete".into(),
                resource_id: format!("/subscriptions/sub-prod-1/vm-{i}"),
                subscription_id: "sub-prod-1".into(),
                status: "Succeeded".into(),
                ..Default::default()
            });
        }
        b.resource_snapshots.push(ExtendedResourceSnapshot {
            resource_id: "/subscriptions/sub-prod-1/vnet-prod".into(),
            resource_type: "microsoft.network/virtualnetworks".into(),
            subscription_id: "sub-prod-1".into(),
            location: "koreacentral".into(),
            properties: BTreeMap::from([("remote_peering_subscription_id".into(), "sub-dev-1".into())]),
            ..Default::default()
        });
        b.resource_snapshots.push(ExtendedResourceSnapshot {
            resource_id: "/subscriptions/sub-prod-1/providers/Microsoft.Authorization/policyExemptions/ex1".into(),
            resource_type: "microsoft.authorization/policyexemptions".into(),
            subscription_id: "sub-prod-1".into(),
            location: "global".into(),
            properties: BTreeMap::from([("expiresOn".into(), String::new())]),
            ..Default::default()
        });
        b.resource_snapshots.push(ExtendedResourceSnapshot {
            resource_id: "/subscriptions/sub-prod-1/vm-rogue-region".into(),
            resource_type: "microsoft.compute/virtualmachines".into(),
            subscription_id: "sub-prod-1".into(),
            location: "brazilsouth".into(),
            ..Default::default()
        });
        for sub in ["sub-a", "sub-b", "sub-c"] {
            b.runtime_events.push(ExtendedRuntimeEvent {
                event_type: "policy_drift".into(),
                subscription_id: sub.into(),
                attributes: BTreeMap::from([("drift_signature".into(), "kv-public-enabled".into())]),
                ..Default::default()
            });
        }
        b.runtime_events.push(ExtendedRuntimeEvent {
            event_type: "containment_applied".into(),
            target_resource: "/subscriptions/sub-prod-1/nsg-1".into(),
            subscription_id: "sub-prod-1".into(),
            timestamp_ms: 50_000,
            ..Default::default()
        });
        b.runtime_events.push(ExtendedRuntimeEvent {
            event_type: "containment_reverted".into(),
            actor: "backdoor-sp".into(),
            target_resource: "/subscriptions/sub-prod-1/nsg-1".into(),
            subscription_id: "sub-prod-1".into(),
            timestamp_ms: 55_000,
            ..Default::default()
        });
        b.runtime_events.push(ExtendedRuntimeEvent {
            event_type: "identity_api_activity".into(),
            actor: "departed@contoso.test".into(),
            target_resource: "/subscriptions/sub-prod-1/kv1".into(),
            subscription_id: "sub-prod-1".into(),
            timestamp_ms: 60_000,
            attributes: BTreeMap::from([("account_disabled".into(), "true".into())]),
            ..Default::default()
        });
        b.entra_signins.push(EntraSignInRecord {
            user_principal_name: "bg01@contoso.test".into(),
            ip_address: "203.0.113.9".into(),
            timestamp_ms: 70_000,
            ..Default::default()
        });

        let ids: BTreeSet<String> = evaluate_domain_k(&b).into_iter().map(|f| f.detector_id).collect();
        for n in 111..=121 {
            assert!(ids.contains(&format!("DET-{n}")), "missing DET-{n}: {ids:?}");
        }
    }

    #[test]
    fn domain_k_hardening_iso_exemption_ttl_and_same_sub_peering_zero_fp() {
        let now_ms = 1_760_000_000_000_i64; // 2025-10-09
        let mut b = ExtendedTelemetryBundle {
            now_ms,
            prod_subscriptions: vec!["sub-prod-1".into()],
            nonprod_subscriptions: vec!["sub-dev-1".into()],
            ..Default::default()
        };
        // Same-subscription peering must NOT trigger DET-113
        b.resource_snapshots.push(ExtendedResourceSnapshot {
            resource_id: "/subscriptions/sub-prod-1/vnet-a".into(),
            resource_type: "microsoft.network/virtualnetworks".into(),
            subscription_id: "sub-prod-1".into(),
            properties: BTreeMap::from([("remote_peering_subscription_id".into(), "sub-prod-1".into())]),
            ..Default::default()
        });
        // Short 30-day ISO exemption must NOT trigger DET-115; 2030 ISO exemption MUST trigger DET-115
        b.resource_snapshots.push(ExtendedResourceSnapshot {
            resource_id: "/subscriptions/sub-prod-1/ex-short".into(),
            resource_type: "microsoft.authorization/policyexemptions".into(),
            subscription_id: "sub-prod-1".into(),
            properties: BTreeMap::from([("expiresOn".into(), "2025-11-01T00:00:00Z".into())]),
            ..Default::default()
        });
        b.resource_snapshots.push(ExtendedResourceSnapshot {
            resource_id: "/subscriptions/sub-prod-1/ex-long".into(),
            resource_type: "microsoft.authorization/policyexemptions".into(),
            subscription_id: "sub-prod-1".into(),
            properties: BTreeMap::from([("expiresOn".into(), "2030-01-01T00:00:00Z".into())]),
            ..Default::default()
        });
        let findings = evaluate_domain_k(&b);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].detector_id, "DET-115");
        assert!(findings[0].target_resource.ends_with("ex-long"));
    }
}
