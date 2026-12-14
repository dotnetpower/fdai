//! Live ARM / Resource Graph / Activity Log / Locks -> 148-Detector Extended Security Shield Bridge.
//!
//! Converts live read-only Azure telemetry payloads collected by `subscription_shield_collector`
//! into `ExtendedTelemetryBundle`, runs `evaluate_extended_148_threats`, and yields both
//! `SecurityActivitySignal` records and `BitemporalSecurityEdge` records with zero external I/O.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::subscription_security::SecurityActivitySignal;
use fdai_domain_core::subscription_security_shield::{
    evaluate_extended_148_threats, extended_findings_to_activity_signals,
    extract_subscription_from_arm_id, parse_arm_activity_records_from_json, parse_iso8601_utc_ms,
    promote_extended_findings_to_bitemporal_edges, BitemporalSecurityEdge,
    ExtendedResourceSnapshot, ExtendedRuntimeEvent, ExtendedTelemetryBundle,
    ExtendedThreatEvaluationReport,
};
use fdai_http_runtime::serde_json::Value;

const THIRTY_MIN_MS: i64 = 30 * 60 * 1_000;

#[must_use]
pub fn extract_readonly_lock_scopes(locks_json: &Value) -> BTreeSet<String> {
    let mut scopes = BTreeSet::new();
    let Some(vals) = locks_json.get("value").and_then(Value::as_array) else {
        return scopes;
    };
    for item in vals {
        let level = item
            .pointer("/properties/level")
            .and_then(Value::as_str)
            .unwrap_or("");
        if level.eq_ignore_ascii_case("ReadOnly") {
            if let Some(lock_id) = item.get("id").and_then(Value::as_str) {
                if let Some((scope, _)) = lock_id.split_once("/providers/Microsoft.Authorization/locks") {
                    scopes.insert(scope.to_ascii_lowercase());
                }
            }
        }
    }
    scopes
}

fn insert_if_bool(out: &mut BTreeMap<String, String>, key: &str, v: Option<bool>) {
    if let Some(flag) = v {
        out.insert(key.to_string(), if flag { "true" } else { "false" }.to_string());
    }
}

fn insert_if_str(out: &mut BTreeMap<String, String>, key: &str, v: Option<&str>) {
    if let Some(s) = v {
        let trimmed = s.trim();
        if !trimmed.is_empty() {
            out.insert(key.to_string(), trimmed.to_string());
        }
    }
}

fn populate_storage_and_web_props(rtype_low: &str, props: &Value, out: &mut BTreeMap<String, String>) {
    if rtype_low.contains("storage/storageaccounts") {
        insert_if_bool(out, "isSftpEnabled", props.get("isSftpEnabled").and_then(Value::as_bool));
        insert_if_bool(out, "isLocalUserEnabled", props.get("isLocalUserEnabled").and_then(Value::as_bool));
        insert_if_bool(out, "staticWebsiteEnabled", props.pointer("/staticWebsite/enabled").and_then(Value::as_bool));
        insert_if_bool(out, "allowBlobPublicAccess", props.get("allowBlobPublicAccess").and_then(Value::as_bool));
    } else if rtype_low.contains("web/sites") {
        let scm_allow = props
            .pointer("/siteConfig/scmBasicAuthEnabled")
            .or_else(|| props.pointer("/basicPublishingCredentialsPolicies/scm/allow"))
            .and_then(Value::as_bool);
        insert_if_bool(out, "scm_basic_auth_enabled", scm_allow);
        insert_if_str(out, "ftpsState", props.pointer("/siteConfig/ftpsState").and_then(Value::as_str));
        insert_if_str(
            out,
            "WEBSITE_RUN_FROM_PACKAGE",
            props.pointer("/siteConfig/appSettings/WEBSITE_RUN_FROM_PACKAGE").and_then(Value::as_str),
        );
        if props
            .get("publicNetworkAccess")
            .and_then(Value::as_str)
            .unwrap_or("")
            .eq_ignore_ascii_case("Enabled")
        {
            out.insert("public_network_access_enabled".to_string(), "true".to_string());
        }
    }
}

fn populate_aks_and_governance_props(rtype_low: &str, props: &Value, out: &mut BTreeMap<String, String>) {
    if rtype_low.contains("containerservice/managedclusters") {
        let is_priv = props
            .pointer("/apiServerAccessProfile/enablePrivateCluster")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        out.insert("enablePrivateCluster".to_string(), if is_priv { "true" } else { "false" }.to_string());
        let joined: Vec<&str> = props
            .pointer("/apiServerAccessProfile/authorizedIpRanges")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).collect())
            .unwrap_or_default();
        if !joined.is_empty() {
            out.insert("authorizedIpRanges".to_string(), joined.join(","));
        } else if !is_priv {
            out.insert("authorizedIpRanges".to_string(), "unrestricted".to_string());
        }
    } else if rtype_low.contains("authorization/policyexemptions") {
        let exp = props.get("expiresOn").and_then(Value::as_str).unwrap_or("");
        out.insert("expiresOn".to_string(), exp.to_string());
        insert_if_str(out, "createdBy", props.pointer("/metadata/createdBy").and_then(Value::as_str));
    } else if rtype_low.contains("eventgrid/") {
        insert_if_str(
            out,
            "webhook_endpoint_url",
            props.pointer("/destination/properties/endpointUrl").and_then(Value::as_str),
        );
    }
}

fn populate_network_props(rtype_low: &str, props: &Value, out: &mut BTreeMap<String, String>) {
    if rtype_low.contains("network/privatednszones") {
        if let Some(n) = props.get("numberOfVirtualNetworkLinks").and_then(Value::as_u64) {
            out.insert("vnet_link_count".to_string(), n.to_string());
        }
    } else if rtype_low.contains("network/virtualnetworks") {
        if let Some(peerings) = props.get("virtualNetworkPeerings").and_then(Value::as_array) {
            for p in peerings {
                if let Some(rid) = p.pointer("/properties/remoteVirtualNetwork/id").and_then(Value::as_str) {
                    let remote_sub = extract_subscription_from_arm_id(rid);
                    if !remote_sub.is_empty() {
                        out.insert("remote_peering_subscription_id".to_string(), remote_sub);
                        break;
                    }
                }
            }
        }
    } else if rtype_low.contains("network/networksecuritygroups") {
        if let Some(rules) = props.get("securityRules").and_then(Value::as_array) {
            for r in rules {
                let rp = r.get("properties").unwrap_or(r);
                let inbound = rp.get("direction").and_then(Value::as_str).unwrap_or("Inbound").eq_ignore_ascii_case("Inbound");
                let deny = rp.get("access").and_then(Value::as_str).unwrap_or("").eq_ignore_ascii_case("Deny");
                let src = rp.get("sourceAddressPrefix").and_then(Value::as_str).unwrap_or("");
                if inbound && deny && (src.eq_ignore_ascii_case("AzureLoadBalancer") || src.contains("168.63.129.16")) {
                    out.insert("blocks_azure_loadbalancer_probe".to_string(), "true".to_string());
                }
            }
        }
    }
}

#[must_use]
pub fn extract_extended_snapshots_from_arg(
    subscription_id: &str,
    rg_json: &Value,
    readonly_lock_scopes: &BTreeSet<String>,
) -> Vec<ExtendedResourceSnapshot> {
    let Some(rows) = rg_json.get("data").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut snapshots = Vec::with_capacity(rows.len());
    for row in rows {
        let id = row.get("id").and_then(Value::as_str).unwrap_or("").trim();
        let rtype = row.get("type").and_then(Value::as_str).unwrap_or("").trim();
        if id.is_empty() || rtype.is_empty() {
            continue;
        }
        let rtype_low = rtype.to_ascii_lowercase();
        let id_low = id.to_ascii_lowercase();
        let location = row.get("location").and_then(Value::as_str).unwrap_or("").trim().to_string();
        let mut properties = BTreeMap::new();
        if let Some(props) = row.get("properties") {
            populate_storage_and_web_props(&rtype_low, props, &mut properties);
            populate_aks_and_governance_props(&rtype_low, props, &mut properties);
            populate_network_props(&rtype_low, props, &mut properties);
        }
        if readonly_lock_scopes
            .iter()
            .any(|s| id_low == *s || id_low.strip_prefix(s.as_str()).is_some_and(|rest| rest.starts_with('/')))
        {
            properties.insert("has_readonly_lock".to_string(), "true".to_string());
        }
        let mut tags = BTreeMap::new();
        if let Some(obj) = row.get("tags").and_then(Value::as_object) {
            for (k, v) in obj {
                if let Some(s) = v.as_str() {
                    tags.insert(k.clone(), s.to_string());
                }
            }
        }
        let parsed = extract_subscription_from_arm_id(id);
        let sub = if parsed.is_empty() { subscription_id.to_string() } else { parsed };
        snapshots.push(ExtendedResourceSnapshot {
            resource_id: id.to_string(),
            resource_type: rtype.to_string(),
            subscription_id: sub,
            location,
            properties,
            tags,
            diagnostics_enabled: true,
            diagnostic_categories: Vec::new(),
            last_heartbeat_ms: None,
        });
    }
    snapshots
}

#[must_use]
pub fn extract_ingestion_lag_events_from_activity(
    subscription_id: &str,
    act_json: &Value,
    now_ms: i64,
) -> Vec<ExtendedRuntimeEvent> {
    let Some(rows) = act_json.get("value").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut worst: Option<(i64, i64, i64, String)> = None;
    for item in rows {
        let ev_ts = item.get("eventTimestamp").and_then(Value::as_str).and_then(parse_iso8601_utc_ms);
        let sub_ts = item.get("submissionTimestamp").and_then(Value::as_str).and_then(parse_iso8601_utc_ms);
        if let (Some(e), Some(s)) = (ev_ts, sub_ts) {
            let lag_ms = s.saturating_sub(e);
            if lag_ms >= THIRTY_MIN_MS && worst.as_ref().map_or(true, |w| lag_ms > w.0) {
                let target = item
                    .get("resourceId")
                    .and_then(Value::as_str)
                    .unwrap_or("activity-log-pipeline")
                    .to_string();
                worst = Some((lag_ms, e, s, target));
            }
        }
    }
    let Some((lag_ms, e, s, target)) = worst else {
        return Vec::new();
    };
    let mut attributes = BTreeMap::new();
    attributes.insert("recorded_minus_event_ms".to_string(), lag_ms.to_string());
    vec![ExtendedRuntimeEvent {
        event_id: format!("lag-{e}-{s}"),
        plane: "control".to_string(),
        event_type: "telemetry_ingestion_lag".to_string(),
        actor: "activity-log-collector".to_string(),
        source_ip: String::new(),
        target_resource: target,
        subscription_id: subscription_id.to_string(),
        timestamp_ms: if e > 0 { e } else { now_ms },
        status: "Observed".to_string(),
        attributes,
    }]
}

#[must_use]
pub fn parse_approved_regions_env() -> Vec<String> {
    std::env::var("FDAI_APPROVED_AZURE_REGIONS")
        .ok()
        .map(|raw| {
            raw.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

#[must_use]
pub fn build_live_extended_telemetry_bundle(
    subscription_id: &str,
    now_ms: i64,
    rg_json: &Value,
    act_json: Option<&Value>,
    locks_json: Option<&Value>,
    approved_regions: &[String],
) -> ExtendedTelemetryBundle {
    let ro_scopes = locks_json
        .map(extract_readonly_lock_scopes)
        .unwrap_or_default();
    let resource_snapshots = extract_extended_snapshots_from_arg(subscription_id, rg_json, &ro_scopes);
    let arm_activities = act_json
        .map(|v| parse_arm_activity_records_from_json(v, now_ms))
        .unwrap_or_default();
    let runtime_events = act_json
        .map(|v| extract_ingestion_lag_events_from_activity(subscription_id, v, now_ms))
        .unwrap_or_default();
    ExtendedTelemetryBundle {
        now_ms,
        arm_activities,
        resource_snapshots,
        runtime_events,
        approved_regions: approved_regions.to_vec(),
        owned_subscriptions: vec![subscription_id.to_string()],
        ..Default::default()
    }
}

#[must_use]
pub fn evaluate_live_extended_148(
    bundle: &ExtendedTelemetryBundle,
    recorded_at_ms: i64,
) -> (
    ExtendedThreatEvaluationReport,
    Vec<SecurityActivitySignal>,
    Vec<BitemporalSecurityEdge>,
) {
    let report = evaluate_extended_148_threats(bundle);
    let signals = extended_findings_to_activity_signals(&report);
    let edges = promote_extended_findings_to_bitemporal_edges(&report, recorded_at_ms);
    (report, signals, edges)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_http_runtime::serde_json::json;

    #[test]
    fn live_extended_bridge_detects_real_arg_activity_and_locks_with_zero_fp_on_benign() {
        let sub = "00000000-0000-0000-0000-000000000099";
        let now_ms = 1_760_000_000_000_i64;
        let benign_rg = json!({
            "data": [{
                "id": format!("/subscriptions/{sub}/resourceGroups/rg-ok/providers/Microsoft.Storage/storageAccounts/stok"),
                "type": "microsoft.storage/storageaccounts",
                "location": "koreacentral",
                "properties": { "isSftpEnabled": false, "isLocalUserEnabled": false, "allowBlobPublicAccess": false }
            }]
        });
        let clean_bundle = build_live_extended_telemetry_bundle(
            sub,
            now_ms,
            &benign_rg,
            None,
            None,
            &[String::from("koreacentral")],
        );
        let (clean_rep, clean_sigs, clean_edges) = evaluate_live_extended_148(&clean_bundle, now_ms);
        assert_eq!(clean_rep.detectors_evaluated, 148);
        assert!(clean_rep.findings.is_empty(), "benign live ARG had FP: {:?}", clean_rep.findings);
        assert!(clean_sigs.is_empty());
        assert!(clean_edges.is_empty());

        let risky_rg = json!({
            "data": [
                {
                    "id": format!("/subscriptions/{sub}/resourceGroups/rg-1/providers/Microsoft.Storage/storageAccounts/stbad"),
                    "type": "microsoft.storage/storageaccounts",
                    "location": "brazilsouth",
                    "properties": { "isSftpEnabled": true, "staticWebsite": { "enabled": true } }
                },
                {
                    "id": format!("/subscriptions/{sub}/providers/Microsoft.Authorization/policyExemptions/ex-forever"),
                    "type": "microsoft.authorization/policyexemptions",
                    "location": "global",
                    "properties": { "expiresOn": null }
                },
                {
                    "id": format!("/subscriptions/{sub}/resourceGroups/rg-1/providers/Microsoft.ContainerService/managedClusters/aks-open"),
                    "type": "microsoft.containerservice/managedclusters",
                    "location": "koreacentral",
                    "properties": { "apiServerAccessProfile": { "enablePrivateCluster": false, "authorizedIpRanges": ["0.0.0.0/0"] } }
                },
                {
                    "id": format!("/subscriptions/{sub}/resourceGroups/rg-1/providers/Microsoft.Web/sites/app-kudu"),
                    "type": "microsoft.web/sites",
                    "location": "koreacentral",
                    "properties": { "siteConfig": { "scmBasicAuthEnabled": true, "ftpsState": "AllAllowed" } }
                }
            ]
        });
        let locks_json = json!({
            "value": [{
                "id": format!("/subscriptions/{sub}/resourceGroups/rg-1/providers/Microsoft.Storage/storageAccounts/stbad/providers/Microsoft.Authorization/locks/ro-lock"),
                "properties": { "level": "ReadOnly" }
            }]
        });
        let act_json = json!({
            "value": [{
                "eventTimestamp": "2026-10-01T00:00:00Z",
                "submissionTimestamp": "2026-10-01T00:45:00Z",
                "caller": "rogue@example.invalid",
                "operationName": { "value": "Microsoft.Compute/virtualMachines/runCommand/action" },
                "resourceId": format!("/subscriptions/{sub}/resourceGroups/rg-1/providers/Microsoft.Compute/virtualMachines/vm-1"),
                "status": { "value": "Succeeded" }
            }]
        });
        let risky_bundle = build_live_extended_telemetry_bundle(
            sub,
            now_ms,
            &risky_rg,
            Some(&act_json),
            Some(&locks_json),
            &[String::from("koreacentral")],
        );
        let (rep, sigs, edges) = evaluate_live_extended_148(&risky_bundle, now_ms);
        let ids: BTreeSet<&str> = rep.findings.iter().map(|f| f.detector_id.as_str()).collect();
        for expected in ["DET-056", "DET-115", "DET-117", "DET-130", "DET-135", "DET-138", "DET-139", "DET-143", "DET-148"] {
            assert!(ids.contains(expected), "missing {expected} from live bridge: {ids:?}");
        }
        assert_eq!(sigs.len(), rep.findings.len());
        assert_eq!(edges.len(), rep.findings.len());
        assert!(edges.iter().any(|e| e.evidence_grade == "incomplete_unverified_empty"));
    }

    #[test]
    fn live_bridge_hardening_lock_prefix_collision_empty_aks_cidr_and_worst_lag() {
        let sub = "00000000-0000-0000-0000-000000000088";
        let now_ms = 1_760_000_000_000_i64;
        let rg = json!({
            "data": [
                {
                    "id": format!("/subscriptions/{sub}/resourceGroups/rg-app2/providers/Microsoft.Storage/storageAccounts/st2"),
                    "type": "microsoft.storage/storageaccounts",
                    "location": "koreacentral",
                    "properties": {}
                },
                {
                    "id": format!("/subscriptions/{sub}/resourceGroups/rg-app2/providers/Microsoft.ContainerService/managedClusters/aks-default-open"),
                    "type": "microsoft.containerservice/managedclusters",
                    "location": "koreacentral",
                    "properties": { "apiServerAccessProfile": { "enablePrivateCluster": false } }
                }
            ]
        });
        // Lock on rg-app must NOT bleed into rg-app2
        let locks = json!({
            "value": [{
                "id": format!("/subscriptions/{sub}/resourceGroups/rg-app/providers/Microsoft.Authorization/locks/ro"),
                "properties": { "level": "ReadOnly" }
            }]
        });
        let act = json!({
            "value": [
                { "eventTimestamp": "2026-10-01T00:00:00Z", "submissionTimestamp": "2026-10-01T00:35:00Z", "resourceId": "r-35m" },
                { "eventTimestamp": "2026-10-01T00:00:00Z", "submissionTimestamp": "2026-10-01T02:00:00Z", "resourceId": "r-120m" }
            ]
        });
        let bundle = build_live_extended_telemetry_bundle(sub, now_ms, &rg, Some(&act), Some(&locks), &[]);
        let (rep, _, _) = evaluate_live_extended_148(&bundle, now_ms);
        assert!(!rep.findings.iter().any(|f| f.detector_id == "DET-130"), "rg-app lock must not false-positive on rg-app2");
        assert!(rep.findings.iter().any(|f| f.detector_id == "DET-143"), "public AKS without authorizedIpRanges must trigger DET-143");
        let lag = rep.findings.iter().find(|f| f.detector_id == "DET-148").expect("expected DET-148");
        assert_eq!(lag.target_resource, "r-120m", "must select worst ingestion lag");
    }
}
