// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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
        let run_from_pkg = props
            .pointer("/siteConfig/appSettings/WEBSITE_RUN_FROM_PACKAGE")
            .and_then(Value::as_str)
            .or_else(|| {
                props
                    .pointer("/siteConfig/appSettings")
                    .and_then(Value::as_array)
                    .and_then(|arr| {
                        arr.iter().find_map(|entry| {
                            let name = entry.get("name").and_then(Value::as_str)?;
                            if name.eq_ignore_ascii_case("WEBSITE_RUN_FROM_PACKAGE") {
                                entry.get("value").and_then(Value::as_str)
                            } else {
                                None
                            }
                        })
                    })
            });
        insert_if_str(out, "WEBSITE_RUN_FROM_PACKAGE", run_from_pkg);
        if let Some(rules) = props
            .pointer("/siteConfig/ipSecurityRestrictions")
            .and_then(Value::as_array)
        {
            let mut behind_fd = false;
            let mut has_fdid = false;
            for rule in rules {
                let ip = rule.get("ipAddress").and_then(Value::as_str).unwrap_or("");
                let action = rule.get("action").and_then(Value::as_str).unwrap_or("Allow");
                if action.eq_ignore_ascii_case("Allow")
                    && ip.eq_ignore_ascii_case("AzureFrontDoor.Backend")
                {
                    behind_fd = true;
                    if let Some(headers) = rule.get("headers").and_then(Value::as_object) {
                        for (hk, hv) in headers {
                            if hk.eq_ignore_ascii_case("x-azure-fdid")
                                && hv.as_array().is_some_and(|a| !a.is_empty())
                            {
                                has_fdid = true;
                            }
                        }
                    }
                }
            }
            let default_allow = props
                .pointer("/siteConfig/ipSecurityRestrictionsDefaultAction")
                .and_then(Value::as_str)
                .is_some_and(|a| a.eq_ignore_ascii_case("Allow"));
            if behind_fd {
                out.insert("behind_front_door".to_string(), "true".to_string());
                if has_fdid && !default_allow {
                    out.insert("enforces_x_azure_fdid".to_string(), "true".to_string());
                }
            }
        }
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

fn is_k8s_version_eol(ver: &str) -> bool {
    let mut parts = ver.trim().trim_start_matches(['v', 'V']).split('.');
    let major = parts.next().and_then(|s| s.parse::<u32>().ok());
    let minor = parts.next().and_then(|s| s.parse::<u32>().ok());
    matches!((major, minor), (Some(1), Some(m)) if m <= 28)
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
        if let Some(k8s_ver) = props.get("kubernetesVersion").and_then(Value::as_str) {
            if is_k8s_version_eol(k8s_ver) {
                out.insert("k8s_version_eol".to_string(), "true".to_string());
            }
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

fn populate_network_props(
    local_sub: &str,
    rtype_low: &str,
    props: &Value,
    tags: &BTreeMap<String, String>,
    out: &mut BTreeMap<String, String>,
) {
    if rtype_low.contains("network/privatednszones") {
        if let Some(n) = props.get("numberOfVirtualNetworkLinks").and_then(Value::as_u64) {
            out.insert("vnet_link_count".to_string(), n.to_string());
        }
    } else if rtype_low.contains("network/virtualnetworks") {
        if let Some(peerings) = props.get("virtualNetworkPeerings").and_then(Value::as_array) {
            for p in peerings {
                if let Some(rid) = p.pointer("/properties/remoteVirtualNetwork/id").and_then(Value::as_str) {
                    let remote_sub = extract_subscription_from_arm_id(rid);
                    if !remote_sub.is_empty() && !remote_sub.eq_ignore_ascii_case(local_sub) {
                        out.insert("remote_peering_subscription_id".to_string(), remote_sub);
                        break;
                    }
                }
            }
        }
        let is_prod_tag = tags
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("environment") && v.eq_ignore_ascii_case("prod"));
        if is_prod_tag {
            if let Some(subnets) = props.get("subnets").and_then(Value::as_array) {
                let any_workload_without_nat = subnets.iter().any(|sn| {
                    let sname = sn.get("name").and_then(Value::as_str).unwrap_or("");
                    let reserved = sname.eq_ignore_ascii_case("GatewaySubnet")
                        || sname.eq_ignore_ascii_case("AzureFirewallSubnet")
                        || sname.eq_ignore_ascii_case("AzureBastionSubnet");
                    if reserved {
                        return false;
                    }
                    let has_nat = sn
                        .pointer("/properties/natGateway/id")
                        .and_then(Value::as_str)
                        .is_some_and(|s| !s.trim().is_empty());
                    !has_nat
                });
                if any_workload_without_nat {
                    out.insert("default_outbound_without_nat_gw".to_string(), "true".to_string());
                    out.insert("is_production".to_string(), "true".to_string());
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

fn populate_ai_and_compute_props(
    rtype_low: &str,
    row: &Value,
    props: &Value,
    out: &mut BTreeMap<String, String>,
) {
    if let Some(sku_name) = row
        .pointer("/sku/name")
        .or_else(|| props.pointer("/sku/name"))
        .and_then(Value::as_str)
    {
        if !sku_name.trim().is_empty() {
            out.insert(String::from("sku_name"), sku_name.trim().to_string());
        }
    }
    if let Some(sku_cap) = row
        .pointer("/sku/capacity")
        .or_else(|| props.pointer("/sku/capacity"))
        .and_then(Value::as_u64)
    {
        out.insert(String::from("sku_capacity"), sku_cap.to_string());
    }
    if rtype_low.contains("cognitiveservices/accounts") {
        // Azure AOAI defaults: omitted disableLocalAuth -> false (enabled), omitted publicNetworkAccess -> Enabled
        let disable_local = props
            .get("disableLocalAuth")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        out.insert(String::from("disableLocalAuth"), disable_local.to_string());
        let pna = props
            .get("publicNetworkAccess")
            .and_then(Value::as_str)
            .unwrap_or("Enabled");
        out.insert(String::from("publicNetworkAccess"), pna.to_string());
        if let Some(da) = props
            .pointer("/networkAcls/defaultAction")
            .and_then(Value::as_str)
        {
            out.insert(String::from("networkAcls.defaultAction"), da.to_string());
        }
    } else if rtype_low.contains("compute/virtualmachines") {
        if let Some(vm_size) = props
            .pointer("/hardwareProfile/vmSize")
            .and_then(Value::as_str)
        {
            out.insert(String::from("vmSize"), vm_size.to_string());
        }
    } else if rtype_low.contains("containerservice/managedclusters") {
        if let Some(pools) = props.get("agentPoolProfiles").and_then(Value::as_array) {
            for pool in pools {
                if let Some(vm_size) = pool.get("vmSize").and_then(Value::as_str) {
                    if fdai_domain_core::subscription_security_shield::is_azure_gpu_sku_or_workload(
                        rtype_low,
                        vm_size,
                        "",
                    ) {
                        out.insert(String::from("vmSize"), vm_size.to_string());
                        break;
                    }
                }
            }
        }
    } else if rtype_low.contains("machinelearningservices/workspaces/computes") {
        if let Some(vm_size) = props
            .pointer("/properties/vmSize")
            .or_else(|| props.get("vmSize"))
            .and_then(Value::as_str)
        {
            out.insert(String::from("vmSize"), vm_size.to_string());
        }
        if let Some(pub_ip) = props
            .pointer("/properties/enableNodePublicIp")
            .or_else(|| props.get("enableNodePublicIp"))
            .and_then(Value::as_bool)
        {
            out.insert(String::from("enableNodePublicIp"), pub_ip.to_string());
        }
    } else if rtype_low.contains("apimanagement/service") {
        if let Some(svc_url) = props.get("serviceUrl").and_then(Value::as_str) {
            out.insert(String::from("serviceUrl"), svc_url.to_string());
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
        let mut properties = BTreeMap::new();
        if let Some(props) = row.get("properties") {
            populate_storage_and_web_props(&rtype_low, props, &mut properties);
            populate_aks_and_governance_props(&rtype_low, props, &mut properties);
            populate_network_props(&sub, &rtype_low, props, &tags, &mut properties);
            populate_ai_and_compute_props(&rtype_low, row, props, &mut properties);
        }
        if readonly_lock_scopes
            .iter()
            .any(|s| id_low == *s || id_low.strip_prefix(s.as_str()).is_some_and(|rest| rest.starts_with('/')))
        {
            properties.insert("has_readonly_lock".to_string(), "true".to_string());
        }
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

fn parse_csv_env(var_name: &str) -> Vec<String> {
    fdai_contracts::runtime_settings::var(var_name)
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
pub fn parse_approved_regions_env() -> Vec<String> {
    parse_csv_env("FDAI_APPROVED_AZURE_REGIONS")
}

#[must_use]
pub fn parse_prod_subscriptions_env() -> Vec<String> {
    parse_csv_env("FDAI_PROD_SUBSCRIPTIONS")
}

#[must_use]
pub fn parse_nonprod_subscriptions_env() -> Vec<String> {
    parse_csv_env("FDAI_NONPROD_SUBSCRIPTIONS")
}

#[must_use]
pub fn parse_approved_registries_env() -> Vec<String> {
    parse_csv_env("FDAI_APPROVED_REGISTRIES")
}

/// Converts live ARM `Microsoft.Authorization/policyExemptions` API rows into
/// `ExtendedResourceSnapshot` entries (real Azure ARG stores exemptions in `PolicyResources`,
/// not `Resources`, so direct ARM GET closes the DET-115 collection blindspot).
#[must_use]
pub fn extract_policy_exemption_snapshots_from_arm(
    subscription_id: &str,
    exemptions_json: &Value,
) -> Vec<ExtendedResourceSnapshot> {
    let Some(rows) = exemptions_json.get("value").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let id = row.get("id").and_then(Value::as_str).unwrap_or("").trim();
        if id.is_empty() {
            continue;
        }
        let mut properties = BTreeMap::new();
        if let Some(props) = row.get("properties") {
            let exp = props.get("expiresOn").and_then(Value::as_str).unwrap_or("");
            properties.insert("expiresOn".to_string(), exp.to_string());
            insert_if_str(
                &mut properties,
                "createdBy",
                props
                    .pointer("/metadata/createdBy")
                    .or_else(|| row.pointer("/systemData/createdBy"))
                    .and_then(Value::as_str),
            );
        }
        let parsed = extract_subscription_from_arm_id(id);
        let sub = if parsed.is_empty() {
            subscription_id.to_string()
        } else {
            parsed
        };
        out.push(ExtendedResourceSnapshot {
            resource_id: id.to_string(),
            resource_type: "microsoft.authorization/policyexemptions".to_string(),
            subscription_id: sub,
            location: "global".to_string(),
            properties,
            tags: BTreeMap::new(),
            diagnostics_enabled: true,
            diagnostic_categories: Vec::new(),
            last_heartbeat_ms: None,
        });
    }
    out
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
    build_live_extended_telemetry_bundle_full(
        subscription_id,
        now_ms,
        rg_json,
        act_json,
        locks_json,
        None,
        approved_regions,
        &[],
        &[],
        &[],
    )
}

#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn build_live_extended_telemetry_bundle_full(
    subscription_id: &str,
    now_ms: i64,
    rg_json: &Value,
    act_json: Option<&Value>,
    locks_json: Option<&Value>,
    policy_exemptions_json: Option<&Value>,
    approved_regions: &[String],
    prod_subscriptions: &[String],
    nonprod_subscriptions: &[String],
    approved_registries: &[String],
) -> ExtendedTelemetryBundle {
    build_live_extended_telemetry_bundle_with_surfaces(
        subscription_id,
        now_ms,
        rg_json,
        act_json,
        locks_json,
        policy_exemptions_json,
        approved_regions,
        prod_subscriptions,
        nonprod_subscriptions,
        approved_registries,
        Vec::new(),
        Vec::new(),
        Vec::new(),
    )
}

#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn build_live_extended_telemetry_bundle_with_surfaces(
    subscription_id: &str,
    now_ms: i64,
    rg_json: &Value,
    act_json: Option<&Value>,
    locks_json: Option<&Value>,
    policy_exemptions_json: Option<&Value>,
    approved_regions: &[String],
    prod_subscriptions: &[String],
    nonprod_subscriptions: &[String],
    approved_registries: &[String],
    entra_signins: Vec<fdai_domain_core::subscription_security_shield::EntraSignInRecord>,
    m365_audits: Vec<fdai_domain_core::subscription_security_shield::M365AuditRecord>,
    aoai_diagnostics: Vec<fdai_domain_core::subscription_security_shield::AoaiDiagnosticRecord>,
) -> ExtendedTelemetryBundle {
    let ro_scopes = locks_json
        .map(extract_readonly_lock_scopes)
        .unwrap_or_default();
    let mut resource_snapshots =
        extract_extended_snapshots_from_arg(subscription_id, rg_json, &ro_scopes);
    if let Some(ex_json) = policy_exemptions_json {
        let mut seen: BTreeSet<String> = resource_snapshots
            .iter()
            .map(|s| s.resource_id.to_ascii_lowercase())
            .collect();
        for snap in extract_policy_exemption_snapshots_from_arm(subscription_id, ex_json) {
            if seen.insert(snap.resource_id.to_ascii_lowercase()) {
                resource_snapshots.push(snap);
            }
        }
    }
    let arm_activities = act_json
        .map(|v| parse_arm_activity_records_from_json(v, now_ms))
        .unwrap_or_default();
    let mut runtime_events = act_json
        .map(|v| extract_ingestion_lag_events_from_activity(subscription_id, v, now_ms))
        .unwrap_or_default();
    // Synthesize Domain A/B/C/E/J runtime events from live Entra, Directory Audit, and ARM Activity logs
    runtime_events.extend(
        fdai_domain_core::subscription_security_shield::synthesize_extended_runtime_events(
            &entra_signins,
            &m365_audits,
            &arm_activities,
        ),
    );
    // Synthesize GPU compute runtime events from ARG GPU VMs / AKS GPU nodepools / AML GPU computes
    for snap in &resource_snapshots {
        let sku = snap
            .properties
            .get("vmSize")
            .or_else(|| snap.properties.get("sku_name"))
            .map(String::as_str)
            .unwrap_or("");
        if fdai_domain_core::subscription_security_shield::is_azure_gpu_sku_or_workload(
            &snap.resource_type,
            sku,
            &snap.resource_id,
        ) && !sku.is_empty()
        {
            let mut attrs = BTreeMap::new();
            attrs.insert(String::from("vm_sku"), sku.to_string());
            attrs.insert(String::from("location"), snap.location.clone());
            runtime_events.push(ExtendedRuntimeEvent {
                event_id: format!("arg-gpu-{}-{now_ms}", snap.resource_id),
                plane: String::from("control"),
                event_type: String::from("gpu_compute_created"),
                actor: snap
                    .properties
                    .get("createdBy")
                    .cloned()
                    .unwrap_or_else(|| String::from("arg-inventory-observed")),
                source_ip: String::new(),
                target_resource: snap.resource_id.clone(),
                subscription_id: snap.subscription_id.clone(),
                timestamp_ms: now_ms,
                status: String::from("Observed"),
                attributes: attrs,
            });
        }
    }
    ExtendedTelemetryBundle {
        now_ms,
        entra_signins,
        m365_audits,
        arm_activities,
        aoai_diagnostics,
        resource_snapshots,
        runtime_events,
        approved_regions: approved_regions.to_vec(),
        prod_subscriptions: prod_subscriptions.to_vec(),
        nonprod_subscriptions: nonprod_subscriptions.to_vec(),
        approved_registries: approved_registries.to_vec(),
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

    #[test]
    fn live_bridge_zero_gap_arm_policy_exemptions_array_appsettings_multipeering_and_aks_eol() {
        let sub_dev = "00000000-0000-0000-0000-000000000010";
        let sub_prod = "00000000-0000-0000-0000-000000000020";
        let now_ms = 1_760_000_000_000_i64;
        let rg = json!({
            "data": [
                {
                    "id": format!("/subscriptions/{sub_dev}/resourceGroups/rg-1/providers/Microsoft.Web/sites/app-array"),
                    "type": "microsoft.web/sites",
                    "location": "koreacentral",
                    "properties": {
                        "publicNetworkAccess": "Enabled",
                        "siteConfig": {
                            "appSettings": [
                                { "name": "WEBSITE_RUN_FROM_PACKAGE", "value": "HTTPS://rogue.example.invalid/drop.zip" }
                            ],
                            "ipSecurityRestrictions": [
                                { "ipAddress": "AzureFrontDoor.Backend", "action": "Allow" }
                            ]
                        }
                    }
                },
                {
                    "id": format!("/subscriptions/{sub_dev}/resourceGroups/rg-1/providers/Microsoft.Network/virtualNetworks/vnet-dev"),
                    "type": "microsoft.network/virtualnetworks",
                    "location": "koreacentral",
                    "tags": { "environment": "dev" },
                    "properties": {
                        "virtualNetworkPeerings": [
                            { "properties": { "remoteVirtualNetwork": { "id": format!("/subscriptions/{sub_dev}/resourceGroups/rg-2/providers/Microsoft.Network/virtualNetworks/vnet-same") } } },
                            { "properties": { "remoteVirtualNetwork": { "id": format!("/subscriptions/{sub_prod}/resourceGroups/rg-prod/providers/Microsoft.Network/virtualNetworks/vnet-prod") } } }
                        ]
                    }
                },
                {
                    "id": format!("/subscriptions/{sub_dev}/resourceGroups/rg-1/providers/Microsoft.Network/virtualNetworks/vnet-prod-nonat"),
                    "type": "microsoft.network/virtualnetworks",
                    "location": "koreacentral",
                    "tags": { "environment": "prod" },
                    "properties": {
                        "subnets": [
                            { "name": "GatewaySubnet", "properties": {} },
                            { "name": "app-subnet", "properties": {} }
                        ]
                    }
                },
                {
                    "id": format!("/subscriptions/{sub_dev}/resourceGroups/rg-1/providers/Microsoft.ContainerService/managedClusters/aks-eol"),
                    "type": "microsoft.containerservice/managedclusters",
                    "location": "koreacentral",
                    "properties": {
                        "kubernetesVersion": "1.28.5",
                        "apiServerAccessProfile": { "enablePrivateCluster": true }
                    }
                }
            ]
        });
        let arm_exemptions = json!({
            "value": [{
                "id": format!("/subscriptions/{sub_dev}/providers/Microsoft.Authorization/policyExemptions/ex-arm-forever"),
                "properties": { "expiresOn": null },
                "systemData": { "createdBy": "ops@example.invalid" }
            }]
        });
        let bundle = build_live_extended_telemetry_bundle_full(
            sub_dev,
            now_ms,
            &rg,
            None,
            None,
            Some(&arm_exemptions),
            &[],
            &[String::from(sub_prod)],
            &[String::from(sub_dev)],
            &[],
        );
        let (rep, _, _) = evaluate_live_extended_148(&bundle, now_ms);
        let ids: BTreeSet<&str> = rep.findings.iter().map(|f| f.detector_id.as_str()).collect();
        for expected in ["DET-113", "DET-115", "DET-124", "DET-129", "DET-133", "DET-136"] {
            assert!(ids.contains(expected), "missing {expected}: {ids:?}");
        }
        // Hardening: v-prefixed EOL version + FDID rule bypassed by DefaultAction=Allow must still fire
        let edge_rg = json!({
            "data": [
                {
                    "id": format!("/subscriptions/{sub_dev}/resourceGroups/rg-1/providers/Microsoft.Web/sites/app-fd-default-allow"),
                    "type": "microsoft.web/sites",
                    "location": "koreacentral",
                    "properties": {
                        "publicNetworkAccess": "Enabled",
                        "siteConfig": {
                            "ipSecurityRestrictionsDefaultAction": "Allow",
                            "ipSecurityRestrictions": [
                                {
                                    "ipAddress": "AzureFrontDoor.Backend",
                                    "action": "Allow",
                                    "headers": { "x-azure-fdid": ["fd-guid-1"] }
                                }
                            ]
                        }
                    }
                },
                {
                    "id": format!("/subscriptions/{sub_dev}/resourceGroups/rg-1/providers/Microsoft.ContainerService/managedClusters/aks-v-eol"),
                    "type": "microsoft.containerservice/managedclusters",
                    "location": "koreacentral",
                    "properties": {
                        "kubernetesVersion": "v1.28.9",
                        "apiServerAccessProfile": { "enablePrivateCluster": true }
                    }
                }
            ]
        });
        let edge_bundle = build_live_extended_telemetry_bundle(sub_dev, now_ms, &edge_rg, None, None, &[]);
        let (edge_rep, _, _) = evaluate_live_extended_148(&edge_bundle, now_ms);
        let edge_ids: BTreeSet<&str> = edge_rep.findings.iter().map(|f| f.detector_id.as_str()).collect();
        assert!(edge_ids.contains("DET-133"), "DefaultAction=Allow must still trigger DET-133");
        assert!(edge_ids.contains("DET-129"), "v1.28.9 must still trigger DET-129");
    }

    #[test]
    fn live_extended_bridge_with_surfaces_fires_entra_aoai_and_gpu_detectors() {
        let sub = "00000000-0000-0000-0000-000000000077";
        let now_ms = 1_770_000_000_000_i64;
        let rg = json!({
            "data": [{
                "id": format!("/subscriptions/{sub}/resourceGroups/rg-gpu/providers/Microsoft.Compute/virtualMachines/vm-h100"),
                "type": "microsoft.compute/virtualmachines",
                "location": "koreacentral",
                "properties": { "hardwareProfile": { "vmSize": "Standard_ND96isr_H100_v5" } }
            }]
        });
        let act = json!({
            "value": [
                {
                    "eventTimestamp": "2026-12-22T01:00:00Z",
                    "caller": "attacker@example.invalid",
                    "operationName": { "value": "Microsoft.CognitiveServices/accounts/raiPolicies/write" },
                    "resourceId": format!("/subscriptions/{sub}/resourceGroups/rg-ai/providers/Microsoft.CognitiveServices/accounts/aoai-prod/raiPolicies/default"),
                    "status": { "value": "Succeeded" }
                }
            ]
        });
        let m365_audits = vec![
            fdai_domain_core::subscription_security_shield::M365AuditRecord {
                timestamp_ms: now_ms - 60_000,
                actor: String::from("admin@example.invalid"),
                operation: String::from("Update named location"),
                target_hint: String::from("Trusted Corporate IPs"),
                modified_properties_summary: String::from("198.51.100.0/24"),
                ..Default::default()
            },
            fdai_domain_core::subscription_security_shield::M365AuditRecord {
                timestamp_ms: now_ms - 50_000,
                actor: String::from("admin@example.invalid"),
                operation: String::from("Update application"),
                target_app_id: String::from("app-prod-01"),
                modified_properties_summary: String::from("ReplyUrl=https://evil-callback.invalid/auth"),
                ..Default::default()
            },
        ];
        let bundle = build_live_extended_telemetry_bundle_with_surfaces(
            sub,
            now_ms,
            &rg,
            Some(&act),
            None,
            None,
            &[String::from("koreacentral")],
            &[],
            &[],
            &[],
            Vec::new(),
            m365_audits,
            Vec::new(),
        );
        let (rep, _, _) = evaluate_live_extended_148(&bundle, now_ms);
        let ids: BTreeSet<&str> = rep.findings.iter().map(|f| f.detector_id.as_str()).collect();
        for expected in ["DET-006", "DET-021", "DET-029", "DET-107"] {
            assert!(
                ids.contains(expected),
                "expected {expected} to fire in live_extended_bridge_with_surfaces, got: {ids:?}"
            );
        }
    }
}
