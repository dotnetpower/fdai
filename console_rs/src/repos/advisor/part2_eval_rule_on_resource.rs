// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part2_eval_rule_on_resource` split from `advisor`.

#[allow(unused_imports)]
use super::*;
use crate::resource_index::CLUSTER_OBJECTS_LAST;

/// Resource groups that hold a resource which covers the others in the group.
#[derive(Default)]
pub(super) struct CoveredGroups<'a> {
    with_collection_rule: BTreeSet<&'a str>,
    with_shutdown_schedule: BTreeSet<&'a str>,
    with_alert: BTreeSet<&'a str>,
}

impl<'a> CoveredGroups<'a> {
    fn of(resources: impl Iterator<Item = &'a LiveResource>) -> Self {
        let mut groups = Self::default();
        for res in resources {
            let covered = match res.resource_type.as_str() {
                "data-collection-rule" => &mut groups.with_collection_rule,
                "compute.vm-shutdown-schedule" => &mut groups.with_shutdown_schedule,
                "anomaly-alert-rule" | "action-group" => &mut groups.with_alert,
                _ => continue,
            };
            covered.insert(res.resource_group.as_str());
        }
        groups
    }
}

const SAVINGS_NOT_MEASURED: &str = "not_measured";
const SAVINGS_FROM_MEASURED_COST: &str = "measured_resource_cost";
/// A billed day older than this no longer says what a resource costs now.
const MAX_COST_AGE_DAYS: u32 = 7;

/// What removing a resource saves in a year, when every day costs what its newest billed day did.
fn yearly_cost(cost: &DailyCost) -> f64 {
    (cost.usd * 365.0 * 100.0).round() / 100.0
}

/// An unmeasured saving is not a small one, so the threshold hides measured savings only.
fn saving_reaches_threshold(cost: Option<&DailyCost>, cfg: &AdvisorConfigState) -> bool {
    cost.is_none_or(|cost| yearly_cost(cost) / 12.0 >= cfg.min_monthly_savings_usd)
}

fn savings_basis(cost: Option<&DailyCost>) -> String {
    cost.map_or_else(
        || SAVINGS_NOT_MEASURED.to_string(),
        |cost| format!("{SAVINGS_FROM_MEASURED_COST}: {:.4} USD on {} x 365 days", cost.usd, cost.day),
    )
}

/// The sum of the measured savings, or `None` when none was measured.
pub fn sum_measured_savings(savings: impl Iterator<Item = Option<f64>>) -> Option<f64> {
    savings.flatten().fold(None, |sum, usd| Some(sum.unwrap_or(0.0) + usd))
}

/// Resources and links read for one evaluation. An environment beyond these is evaluated in part.
const MAX_ADVISOR_RESOURCES: usize = 20_000;
const MAX_ADVISOR_LINKS: usize = 100_000;

pub(super) fn eval_rule_on_resource(
    rule: &RuleMeta,
    res: &LiveResource,
    groups: &CoveredGroups<'_>,
    neighbors_map: &HashMap<String, Vec<Value>>,
    res_index: &HashMap<&str, &LiveResource>,
    cfg: &AdvisorConfigState,
    ri_term: &str,
    ri_lookback: u32,
    daily_costs: &HashMap<String, DailyCost>,
) -> Option<(bool, Option<f64>, Value)> {
    // Returns Option<(is_active_violation, measured_yearly_savings_usd, evidence_json)>
    // None means this resource is not applicable to this rule.
    let p = &res.props;
    let d = &res.doc;
    let env = extract_env(&res.tags, &res.resource_group, &res.name);
    let dev_relaxed = cfg.environment_profile == "dev_cost_first" && (env == "dev" || env == "lab");

    match rule.id {
        "adv.rel.vm-availability-zones" => {
            if res.resource_type != "compute.vm" {
                return None;
            }
            let active = res.zones.is_empty() && !dev_relaxed;
            Some((
                active,
                None,
                json!({
                    "zones": res.zones,
                    "location": res.location,
                    "status": res.status,
                    "environment_profile": cfg.environment_profile,
                    "expected": "zones >= 1 (zonal or Flex VMSS)"
                }),
            ))
        }
        "adv.rel.vmss-zone-resiliency" => {
            if res.resource_type != "compute.vm-scale-set" {
                return None;
            }
            let zone_ok = res.zones.len() >= 2;
            let has_probe = p.get("healthProbe").is_some()
                || p.pointer("/virtualMachineProfile/networkProfile/healthProbe")
                    .is_some();
            let active = (!zone_ok || !has_probe) && !dev_relaxed;
            Some((
                active,
                None,
                json!({
                    "zones": res.zones,
                    "health_probe_detected": has_probe,
                    "expected": "zones >= 2 and healthProbe configured"
                }),
            ))
        }
        "adv.rel.nat-gateway-zones" => {
            if res.resource_type != "network.nat-gateway" {
                return None;
            }
            let active = res.zones.len() < 2;
            Some((
                active,
                None,
                json!({
                    "zones": res.zones,
                    "sku": res.sku_name,
                    "expected": "zone-redundant or multi-zone NAT"
                }),
            ))
        }
        "adv.rel.storage-zone-redundancy" => {
            if res.resource_type != "object-storage" {
                return None;
            }
            let sku_up = res.sku_name.to_ascii_uppercase();
            let is_zr = sku_up.contains("ZRS") || sku_up.contains("GRS") || sku_up.contains("GZRS");
            Some((
                !is_zr,
                None,
                json!({
                    "sku_name": res.sku_name,
                    "sku_tier": res.sku_tier,
                    "zone_redundant": is_zr,
                    "expected": "Standard_ZRS / Standard_GRS / Standard_GZRS"
                }),
            ))
        }
        "adv.rel.storage-soft-delete" => {
            if res.resource_type != "object-storage" {
                return None;
            }
            let soft = p
                .pointer("/deleteRetentionPolicy/enabled")
                .and_then(Value::as_bool)
                .or_else(|| d.get("blob_soft_delete_enabled").and_then(Value::as_bool))
                .unwrap_or(false);
            Some((
                !soft,
                None,
                json!({
                    "blob_soft_delete_enabled": soft,
                    "access_tier": p.get("accessTier").and_then(Value::as_str).unwrap_or("Hot"),
                    "expected": "deleteRetentionPolicy.enabled == true"
                }),
            ))
        }
        "adv.rel.cae-zone-redundancy" => {
            if res.resource_type != "compute.container-app-environment" {
                return None;
            }
            let zr = p
                .get("zoneRedundant")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            Some((
                !zr,
                None,
                json!({
                    "zoneRedundant": zr,
                    "environmentMode": p.get("environmentMode").and_then(Value::as_str).unwrap_or("unknown"),
                    "expected": "properties.zoneRedundant == true"
                }),
            ))
        }
        "adv.rel.aks-availability-zones" => {
            if res.resource_type != "kubernetes-cluster" {
                return None;
            }
            let tier = res.sku_tier.to_ascii_lowercase();
            let is_std = tier == "standard" || tier == "premium";
            Some((
                !is_std,
                None,
                json!({
                    "sku_tier": res.sku_tier,
                    "status": res.status,
                    "zones": res.zones,
                    "expected": "sku.tier == Standard and multi-zone node pools"
                }),
            ))
        }
        "adv.rel.disk-zone-alignment" => {
            if res.resource_type != "disk" {
                return None;
            }
            let (aligned, ev) = check_disk_vm_zone_alignment(res, neighbors_map, res_index);
            Some((!aligned, None, ev))
        }
        "adv.rel.vnet-nat-gateway" => {
            if res.resource_type != "network.subnet" {
                return None;
            }
            let purpose = p
                .get("purpose")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            let low_name = res.name.to_ascii_lowercase();
            if purpose.contains("privateendpoint")
                || low_name.contains("bastion")
                || low_name.contains("gateway")
                || low_name.contains("firewall")
                || low_name.ends_with("-pe")
            {
                return None;
            }
            let has_nat = p.get("natGateway").is_some_and(|v| !v.is_null());
            Some((
                !has_nat,
                None,
                json!({
                    "addressPrefix": p.get("addressPrefix").and_then(Value::as_str).unwrap_or("-"),
                    "has_nat_gateway": has_nat,
                    "expected": "properties.natGateway attached"
                }),
            ))
        }
        "adv.rel.app-service-zone" => {
            if res.resource_type != "app-service-plan" {
                return None;
            }
            let zr = p
                .get("zoneRedundant")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            Some((
                !zr,
                None,
                json!({
                    "sku_name": res.sku_name,
                    "sku_tier": res.sku_tier,
                    "zoneRedundant": zr,
                    "expected": "zoneRedundant == true"
                }),
            ))
        }
        // ── RETIREMENTS ──
        "adv.ret.keyvault-api-2026" => {
            if res.resource_type != "secret-store" {
                return None;
            }
            // All Key Vaults must verify client API >= 2026-02-01 unless attested via tag
            let attested = res
                .tags
                .get("fdai:kv-api-verified")
                .and_then(Value::as_str)
                .is_some_and(|v| v >= "2026-02-01");
            Some((
                !attested,
                None,
                json!({
                    "vault_uri": p.get("vaultUri").and_then(Value::as_str).unwrap_or("-"),
                    "api_verified_tag": res.tags.get("fdai:kv-api-verified").and_then(Value::as_str).unwrap_or("unverified"),
                    "retirement_date": "2026-12-31",
                    "replacement": "Key Vault API 2026-02-01+"
                }),
            ))
        }
        "adv.ret.logs-ingestion-api" => {
            if res.resource_type != "log-workspace" {
                return None;
            }
            let has_dcr = groups.with_collection_rule.contains(res.resource_group.as_str());
            Some((
                !has_dcr,
                None,
                json!({
                    "workspace_rg": res.resource_group,
                    "dcr_in_same_rg": has_dcr,
                    "retention_days": p.get("retentionInDays").and_then(Value::as_i64).unwrap_or(30),
                    "retirement_date": "2026-12-15",
                    "replacement": "Logs Ingestion API (DCR)"
                }),
            ))
        }
        "adv.ret.basic-network-sku" => {
            if !matches!(
                res.resource_type.as_str(),
                "network.public-ip" | "network.load-balancer"
            ) {
                return None;
            }
            let is_basic = res.sku_name.eq_ignore_ascii_case("basic");
            Some((
                is_basic,
                None,
                json!({
                    "sku_name": res.sku_name,
                    "sku_tier": res.sku_tier,
                    "retirement_date": "2027-03-31",
                    "expected": "Standard SKU"
                }),
            ))
        }
        // ── COST ──
        "adv.cost.vm-rightsizing" => {
            if res.resource_type != "compute.vm" {
                return None;
            }
            let has_shutdown = groups.with_shutdown_schedule.contains(res.resource_group.as_str());
            let low_status = res.status.to_ascii_lowercase();
            let deallocated = low_status.contains("deallocated") || low_status.contains("stopped");
            // Sensitive to low_cpu_threshold_p95: higher threshold flags more dev/CI VMs without shutdown schedules
            let flagged = !has_shutdown
                && (deallocated || cfg.low_cpu_threshold_p95 >= 10 || env == "dev" || env == "lab");
            // A smaller size or a shutdown schedule saves an amount nobody has measured.
            Some((
                flagged,
                None,
                json!({
                    "power_state": res.status,
                    "has_shutdown_schedule": has_shutdown,
                    "configured_low_cpu_threshold_p95": cfg.low_cpu_threshold_p95,
                    "lookback_days": cfg.lookback_days,
                    "environment": env,
                    "savings_basis": SAVINGS_NOT_MEASURED
                }),
            ))
        }
        "adv.cost.vm-reserved-instance" => {
            if res.resource_type != "compute.vm" {
                return None;
            }
            let running = res.status.to_ascii_lowercase().contains("running")
                || res.doc.get("availabilityState").and_then(Value::as_str) == Some("Available");
            Some((
                running,
                None,
                json!({
                    "ri_term": ri_term,
                    "ri_lookback_days": ri_lookback,
                    "availability_state": d.get("availabilityState").and_then(Value::as_str).unwrap_or(&res.status),
                    "savings_basis": SAVINGS_NOT_MEASURED
                }),
            ))
        }
        "adv.cost.savings-plan" => {
            if res.resource_type != "compute.container-app-environment" {
                return None;
            }
            Some((
                true,
                None,
                json!({
                    "savings_plan_term": ri_term,
                    "lookback_days": ri_lookback,
                    "environmentMode": p.get("environmentMode").and_then(Value::as_str).unwrap_or("WorkloadProfiles"),
                    "savings_basis": SAVINGS_NOT_MEASURED
                }),
            ))
        }
        "adv.cost.unattached-disks" => {
            if res.resource_type != "disk" {
                return None;
            }
            let state = p
                .get("diskState")
                .and_then(Value::as_str)
                .unwrap_or(&res.status);
            let unattached = state.eq_ignore_ascii_case("Unattached");
            let cost = daily_costs.get(&res.resource_id.to_ascii_lowercase());
            Some((
                unattached && saving_reaches_threshold(cost, cfg),
                cost.filter(|_| unattached).map(yearly_cost),
                json!({
                    "diskState": state,
                    "diskSizeGB": p.get("diskSizeGB").and_then(Value::as_f64),
                    "sku": res.sku_name,
                    "savings_basis": savings_basis(cost)
                }),
            ))
        }
        "adv.cost.unused-public-ip" => {
            if res.resource_type != "network.public-ip" {
                return None;
            }
            let bound = p.get("ipConfiguration").is_some_and(|v| !v.is_null())
                || p.get("natGateway").is_some_and(|v| !v.is_null());
            let cost = daily_costs.get(&res.resource_id.to_ascii_lowercase());
            Some((
                !bound && saving_reaches_threshold(cost, cfg),
                cost.filter(|_| !bound).map(yearly_cost),
                json!({
                    "ipAddress": p.get("ipAddress").and_then(Value::as_str).unwrap_or("-"),
                    "sku": res.sku_name,
                    "bound_to_endpoint": bound,
                    "savings_basis": savings_basis(cost)
                }),
            ))
        }
        "adv.cost.llm-capacity-opt" => {
            if res.resource_type != "llm-model-deployment" {
                return None;
            }
            let cap = d
                .pointer("/sku/capacity")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let high_cap = cap >= 200;
            Some((
                high_cap,
                None,
                json!({
                    "model_name": d.get("model_name").and_then(Value::as_str).unwrap_or("-"),
                    "sku_name": res.sku_name,
                    "capacity_tpm_k": cap,
                    "savings_basis": SAVINGS_NOT_MEASURED
                }),
            ))
        }
        // ── SECURITY ──
        "adv.sec.keyvault-hardening" => {
            if res.resource_type != "secret-store" {
                return None;
            }
            let purge = p
                .get("enablePurgeProtection")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let rbac = p
                .get("enableRbacAuthorization")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let pub_net = p
                .get("publicNetworkAccess")
                .and_then(Value::as_str)
                .unwrap_or("Enabled");
            let active = !purge || !rbac || !pub_net.eq_ignore_ascii_case("Disabled");
            Some((
                active,
                None,
                json!({
                    "enablePurgeProtection": purge,
                    "enableRbacAuthorization": rbac,
                    "publicNetworkAccess": pub_net,
                    "enableSoftDelete": p.get("enableSoftDelete").and_then(Value::as_bool).unwrap_or(false)
                }),
            ))
        }
        "adv.sec.storage-public-tls" => {
            if res.resource_type != "object-storage" {
                return None;
            }
            let pub_blob = p
                .get("allowBlobPublicAccess")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let tls = p
                .get("minimumTlsVersion")
                .and_then(Value::as_str)
                .unwrap_or("TLS1_0");
            let pub_net = p
                .get("publicNetworkAccess")
                .and_then(Value::as_str)
                .unwrap_or("Enabled");
            let active = pub_blob
                || super::part3_extended_security_rules::is_weak_tls_version(tls)
                || !pub_net.eq_ignore_ascii_case("Disabled");
            Some((
                active,
                None,
                json!({
                    "allowBlobPublicAccess": pub_blob,
                    "minimumTlsVersion": tls,
                    "publicNetworkAccess": pub_net
                }),
            ))
        }
        "adv.sec.vm-host-encryption-id" => {
            if res.resource_type != "compute.vm" {
                return None;
            }
            let host_enc = d
                .get("encryption_at_host_enabled")
                .and_then(Value::as_bool)
                .or_else(|| {
                    p.pointer("/securityProfile/encryptionAtHost")
                        .and_then(Value::as_bool)
                })
                .unwrap_or(false);
            let id_type = d
                .pointer("/identity/type")
                .and_then(Value::as_str)
                .or_else(|| d.get("identity_type").and_then(Value::as_str))
                .unwrap_or("None");
            let has_id = !id_type.eq_ignore_ascii_case("None") && !id_type.is_empty();
            Some((
                !host_enc || !has_id,
                None,
                json!({
                    "encryption_at_host_enabled": host_enc,
                    "identity_type": id_type,
                    "expected": "encryption_at_host_enabled == true and Managed Identity assigned"
                }),
            ))
        }
        "adv.sec.acr-hardening" => {
            if res.resource_type != "container-registry" {
                return None;
            }
            let admin = p
                .get("adminUserEnabled")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let pub_net = p
                .get("publicNetworkAccess")
                .and_then(Value::as_str)
                .unwrap_or("Enabled");
            Some((
                admin || !pub_net.eq_ignore_ascii_case("Disabled"),
                None,
                json!({
                    "adminUserEnabled": admin,
                    "publicNetworkAccess": pub_net,
                    "sku": res.sku_name
                }),
            ))
        }
        "adv.sec.subnet-nsg" => {
            if res.resource_type != "network.subnet" {
                return None;
            }
            let low = res.name.to_ascii_lowercase();
            if low.contains("gatewaysubnet")
                || low.contains("azurefirewall")
                || low.contains("routeserversubnet")
            {
                return None;
            }
            let has_nsg = p.get("networkSecurityGroup").is_some_and(|v| !v.is_null());
            Some((
                !has_nsg,
                None,
                json!({
                    "addressPrefix": p.get("addressPrefix").and_then(Value::as_str).unwrap_or("-"),
                    "has_nsg": has_nsg
                }),
            ))
        }
        "adv.sec.ai-cognitive-hardening" => {
            let rt_low = res.resource_type.to_ascii_lowercase();
            if !(rt_low.contains("cognitive")
                || rt_low.contains("openai")
                || rt_low == "ai.endpoint"
                || rt_low == "llm-endpoint"
                || rt_low == "ai-project"
                || rt_low == "ml-workspace"
                || rt_low.contains("machinelearning"))
            {
                return None;
            }
            let disable_local_auth = p
                .get("disableLocalAuth")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let pna_disabled = p
                .get("publicNetworkAccess")
                .and_then(Value::as_str)
                .is_some_and(|s| s.eq_ignore_ascii_case("Disabled"));
            let has_private_endpoint = p
                .get("privateEndpointConnections")
                .and_then(Value::as_array)
                .is_some_and(|arr| !arr.is_empty());
            let has_diag_logs = p
                .get("diagnosticSettingsEnabled")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let non_compliant = !disable_local_auth || !pna_disabled || !has_diag_logs;
            Some((
                non_compliant,
                None,
                json!({
                    "disableLocalAuth": disable_local_auth,
                    "publicNetworkAccessDisabled": pna_disabled,
                    "hasPrivateEndpoint": has_private_endpoint,
                    "diagnosticSettingsEnabled": has_diag_logs,
                    "expected": "disableLocalAuth == true && publicNetworkAccess == Disabled && diagnosticSettingsEnabled == true"
                }),
            ))
        }
        // ── OPERATIONAL EXCELLENCE ──
        "adv.oe.mandatory-tags" => {
            if !matches!(
                res.resource_type.as_str(),
                "compute.vm"
                    | "object-storage"
                    | "secret-store"
                    | "kubernetes-cluster"
                    | "log-workspace"
            ) {
                return None;
            }
            let has_env = res.tags.get("fdai:env").is_some()
                || res.tags.get("env").is_some()
                || res.tags.get("environment").is_some();
            let has_wl = res.tags.get("fdai:workload").is_some()
                || res.tags.get("workload").is_some()
                || res.tags.get("purpose").is_some();
            Some((
                !has_env || !has_wl,
                None,
                json!({
                    "has_env_tag": has_env,
                    "has_workload_tag": has_wl,
                    "tag_count": res.tags.as_object().map(|m| m.len()).unwrap_or(0)
                }),
            ))
        }
        "adv.oe.cae-app-insights" => {
            if res.resource_type != "compute.container-app-environment" {
                return None;
            }
            let has_ai = p
                .get("appInsightsConfiguration")
                .is_some_and(|v| !v.is_null());
            Some((
                !has_ai,
                None,
                json!({
                    "appInsightsConfiguration_present": has_ai,
                    "log_destination": p.pointer("/appLogsConfiguration/destination").and_then(Value::as_str).unwrap_or("none")
                }),
            ))
        }
        "adv.oe.alert-coverage" => {
            if res.resource_type != "resource-group" {
                return None;
            }
            let covered = groups.with_alert.contains(res.name.as_str())
                || groups.with_alert.contains(res.resource_group.as_str());
            Some((
                !covered,
                None,
                json!({
                    "resource_group": res.name,
                    "has_alert_or_action_group": covered
                }),
            ))
        }
        "adv.oe.log-retention-auth" => {
            if res.resource_type != "log-workspace" {
                return None;
            }
            let retention = p
                .get("retentionInDays")
                .and_then(Value::as_i64)
                .unwrap_or(30);
            let local_disabled = p
                .pointer("/features/disableLocalAuth")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            Some((
                retention < 90 || !local_disabled,
                None,
                json!({
                    "retentionInDays": retention,
                    "disableLocalAuth": local_disabled,
                    "expected": "retentionInDays >= 90 and disableLocalAuth == true"
                }),
            ))
        }
        // ── PERFORMANCE ──
        "adv.perf.nic-accelerated-net" => {
            if res.resource_type != "network.interface" {
                return None;
            }
            if p.get("privateEndpoint").is_some_and(|v| !v.is_null()) {
                return None;
            }
            let accel = p
                .get("enableAcceleratedNetworking")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            Some((
                !accel,
                None,
                json!({
                    "enableAcceleratedNetworking": accel,
                    "nicType": p.get("nicType").and_then(Value::as_str).unwrap_or("Standard")
                }),
            ))
        }
        "adv.perf.acr-sku-retention" => {
            if res.resource_type != "container-registry" {
                return None;
            }
            let is_basic = res.sku_name.eq_ignore_ascii_case("basic");
            let ret_on = p
                .pointer("/policies/retentionPolicy/status")
                .and_then(Value::as_str)
                == Some("enabled");
            Some((
                is_basic || !ret_on,
                None,
                json!({
                    "sku_name": res.sku_name,
                    "retention_policy_enabled": ret_on
                }),
            ))
        }
        "adv.perf.aks-nodepool-scale" => {
            if res.resource_type != "kubernetes-node-pool" {
                return None;
            }
            let autoscale = p
                .get("enableAutoScaling")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            Some((
                !autoscale,
                None,
                json!({
                    "enableAutoScaling": autoscale,
                    "count": p.get("count").and_then(Value::as_i64).unwrap_or(0),
                    "vmSize": p.get("vmSize").and_then(Value::as_str).unwrap_or("-")
                }),
            ))
        }
        "adv.perf.lb-health-probes" => {
            if res.resource_type != "network.load-balancer" {
                return None;
            }
            let probe_cnt = p
                .get("probes")
                .and_then(Value::as_array)
                .map(|a| a.len())
                .unwrap_or(0);
            Some((
                probe_cnt == 0,
                None,
                json!({
                    "sku": res.sku_name,
                    "probes_count": probe_cnt,
                    "expected": "probes.length >= 1"
                }),
            ))
        }
        _ => super::part3_extended_security_rules::eval_extended_security_rule(rule.id, res),
    }
}

pub async fn evaluate_live(
    db: &DbHandle,
    rg_filter: Option<&str>,
    ri_term_override: Option<&str>,
    ri_lookback_override: Option<u32>,
    force_refresh: bool,
) -> EvaluationSnapshot {
    load_operator_state(db).await;
    let (cfg, dispositions) = {
        let g = read_overlay();
        (g.config.clone().unwrap_or_default(), g.dispositions.clone())
    };
    let ri_term = ri_term_override
        .filter(|s| matches!(*s, "P1Y" | "P3Y"))
        .unwrap_or(cfg.ri_term.as_str())
        .to_string();
    let ri_lookback = ri_lookback_override
        .filter(|d| matches!(*d, 7 | 14 | 30 | 60))
        .unwrap_or(cfg.lookback_days);

    if !db.is_configured() {
        return unmeasured_snapshot("db_unconfigured", cfg);
    }

    let cached = if force_refresh {
        None
    } else {
        let guard = db_raw_cache().read().await;
        guard.as_ref().filter(|c| c.fetched_at.elapsed() < DB_CACHE_TTL).cloned()
    };
    let inventory = if let Some(hit) = cached {
        hit
    } else {
        let onto_inv_sql = format!("SELECT 'ontology-live:' || COALESCE(revision, 1)::text AS snapshot_id, \
                                id AS resource_id, \
                                COALESCE(NULLIF(properties->>'type', ''), NULLIF(properties->'properties'->>'providerType', ''), object_type) AS resource_type, \
                                COALESCE(to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') AS last_seen_iso, \
                                CASE \
                                  WHEN jsonb_typeof(properties->'properties') = 'object' THEN \
                                    (properties->'properties') || jsonb_strip_nulls(jsonb_build_object( \
                                      'name', NULLIF(properties->>'name', ''), \
                                      'location', NULLIF(properties->>'location', ''), \
                                      'parent_id', NULLIF(properties->>'parent_id', '') \
                                    )) \
                                  ELSE properties \
                                END::text AS doc_json \
                                FROM ontology_resource \
                                WHERE object_type = 'Resource' \
                                ORDER BY {CLUSTER_OBJECTS_LAST}, updated_at DESC NULLS LAST, id \
                                LIMIT {MAX_ADVISOR_RESOURCES}");
        let snap_inv_sql = format!("SELECT r.snapshot_id, r.resource_id, r.resource_type, \
                                COALESCE(to_char(r.last_seen AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') AS last_seen_iso, \
                                COALESCE(p.body, r.props::text, '{{}}') AS doc_json \
                                FROM ( \
                                  SELECT DISTINCT ON (resource_id) snapshot_id, resource_id, resource_type, props, props_digest, last_seen \
                                  FROM inventory_snapshot_resource_row \
                                  ORDER BY resource_id, last_seen DESC NULLS LAST \
                                ) r \
                                LEFT JOIN inventory_snapshot_properties p ON p.digest = r.props_digest \
                                LIMIT {MAX_ADVISOR_RESOURCES}");

        // Containment tells no rule anything, so it is what a very large environment loses first.
        let links_sql = format!(
            "SELECT from_id, link_type, to_id FROM ontology_link \
             ORDER BY link_type = 'contains', from_id, link_type, to_id LIMIT {MAX_ADVISOR_LINKS}"
        );
        let audit_sql = "SELECT seq, action_kind, mode, COALESCE(NULLIF(entry->>'outcome', ''), mode) AS outcome, \
                             COALESCE(to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') AS ts \
                             FROM audit_log ORDER BY seq DESC LIMIT 30";

        // Core stores a daily cost only for the most expensive resources, so most have none here.
        let cost_sql = format!(
            "SELECT DISTINCT ON (target) lower(properties->>'target_ref') AS target, \
                    properties->>'cost_usd', properties->>'period_start' \
             FROM ontology_resource \
             WHERE object_type = 'CostObservation' AND properties->>'complete' = 'true' \
               AND jsonb_typeof(properties->'cost_usd') = 'number' \
               AND left(properties->>'period_start', 10) \
                   >= to_char(now() AT TIME ZONE 'UTC' - interval '{MAX_COST_AGE_DAYS} days', 'YYYY-MM-DD') \
             ORDER BY target, properties->>'period_start' DESC LIMIT {MAX_ADVISOR_RESOURCES}"
        );

        let (onto_res, links_res, audit_res, cost_res) = tokio::join!(
            db.query_readonly(&onto_inv_sql),
            db.query_readonly(&links_sql),
            db.query_readonly(audit_sql),
            db.query_readonly(&cost_sql),
        );

        let inv_rows = match onto_res {
            Ok(r) if !r.rows.is_empty() => r.rows,
            Ok(_) => match db.query_readonly(&snap_inv_sql).await {
                Ok(sr) => sr.rows,
                Err(_) => Vec::new(),
            },
            Err(_) => match db.query_readonly(&snap_inv_sql).await {
                Ok(sr) => sr.rows,
                Err(e) => return unmeasured_snapshot(&e, cfg),
            },
        };

        let mut neighbors_map: HashMap<String, Vec<Value>> = HashMap::new();
        if let Ok(lr) = links_res {
            for row in lr.rows {
                let from_id = cell_str(&row, 0);
                let link_type = cell_str(&row, 1);
                let to_id = cell_str(&row, 2);
                if !from_id.is_empty() && !to_id.is_empty() {
                    neighbors_map.entry(from_id.clone()).or_default().push(
                        json!({ "direction": "out", "link_type": link_type, "target": to_id }),
                    );
                    neighbors_map.entry(to_id).or_default().push(
                        json!({ "direction": "in", "link_type": link_type, "target": from_id }),
                    );
                }
            }
        }

        let mut audit_changes: Vec<Value> = Vec::new();
        if let Ok(ar) = audit_res {
            for row in ar.rows {
                audit_changes.push(json!({
                    "seq": cell_i64(&row, 0),
                    "action_kind": cell_str(&row, 1),
                    "mode": cell_str(&row, 2),
                    "outcome": cell_str(&row, 3),
                    "timestamp": cell_str(&row, 4),
                }));
            }
        }

        let mut daily_costs: HashMap<String, DailyCost> = HashMap::new();
        if let Ok(cost_rows) = cost_res {
            for row in cost_rows.rows {
                let usd = cell_str(&row, 1).parse::<f64>().ok();
                if let Some(usd) = usd.filter(|usd| usd.is_finite() && *usd >= 0.0) {
                    let day = cell_str(&row, 2).chars().take(10).collect();
                    daily_costs.insert(cell_str(&row, 0), DailyCost { usd, day });
                }
            }
        }

        let mut snapshot_id: Option<String> = None;
        let mut latest_seen = String::new();
        let mut raw_resources: Vec<LiveResource> = Vec::with_capacity(inv_rows.len());
        let mut rg_counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut rtype_set: BTreeSet<String> = BTreeSet::new();

        for row in inv_rows {
            let snap = cell_str(&row, 0);
            if snapshot_id.is_none() && !snap.is_empty() {
                snapshot_id = Some(snap);
            }
            let resource_id = cell_str(&row, 1);
            let resource_type = cell_str(&row, 2);
            let last_seen = cell_str(&row, 3);
            if last_seen > latest_seen {
                latest_seen = last_seen.clone();
            }
            let doc_raw = cell_str(&row, 4);
            let doc: Value = serde_json::from_str(&doc_raw).unwrap_or_else(|_| json!({}));
            let props = doc.get("properties").cloned().unwrap_or_else(|| json!({}));
            let parent_id = doc.get("parent_id").and_then(Value::as_str).unwrap_or("");
            let rg = extract_rg(&resource_id, parent_id);
            let name = doc
                .get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .unwrap_or_else(|| {
                    resource_id
                        .rsplit('/')
                        .next()
                        .unwrap_or(&resource_id)
                        .to_string()
                });
            let location = doc
                .get("location")
                .or_else(|| doc.get("region"))
                .and_then(Value::as_str)
                .unwrap_or("global")
                .to_string();
            let tags = doc.get("tags").cloned().unwrap_or_else(|| json!({}));
            let sku_name = doc
                .pointer("/sku/name")
                .or_else(|| doc.get("sku_name"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let sku_tier = doc
                .pointer("/sku/tier")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let status = doc
                .get("status")
                .or_else(|| doc.get("availabilityState"))
                .and_then(Value::as_str)
                .unwrap_or("Observed")
                .to_string();
            let zones = parse_zones(&doc, &props);

            *rg_counts.entry(rg.clone()).or_insert(0) += 1;
            rtype_set.insert(resource_type.clone());
            raw_resources.push(LiveResource {
                resource_id,
                resource_type,
                name,
                resource_group: rg,
                location,
                last_seen,
                doc,
                props,
                tags,
                sku_name,
                sku_tier,
                status,
                zones,
            });
        }

        let inventory = Arc::new(CachedDbRaw {
            fetched_at: Instant::now(),
            snapshot_id,
            latest_seen,
            resources: raw_resources,
            rg_counts,
            rtype_set,
            neighbors_map,
            audit_changes,
            daily_costs,
        });
        *db_raw_cache().write().await = Some(Arc::clone(&inventory));
        inventory
    };

    // Many resources take long enough to hold up other requests on this thread.
    let rg_filter = rg_filter.map(str::to_string);
    let evaluate = tokio::task::spawn_blocking(move || {
        evaluate_inventory(&inventory, cfg, &dispositions, rg_filter.as_deref(), &ri_term, ri_lookback)
    });
    match evaluate.await {
        Ok(snapshot) => snapshot,
        Err(error) => std::panic::resume_unwind(error.into_panic()),
    }
}

fn evaluate_inventory(
    inventory: &CachedDbRaw,
    cfg: AdvisorConfigState,
    dispositions: &HashMap<String, DispositionRecord>,
    rg_filter: Option<&str>,
    ri_term: &str,
    ri_lookback: u32,
) -> EvaluationSnapshot {
    let neighbors_map = &inventory.neighbors_map;
    let excluded_set: BTreeSet<String> = cfg
        .excluded_resource_groups
        .iter()
        .map(|s| s.to_ascii_lowercase())
        .collect();

    let mut excluded_resources_count = 0_usize;
    let mut all_resources: Vec<&LiveResource> = Vec::with_capacity(inventory.resources.len());
    for res in &inventory.resources {
        if excluded_set.contains(&res.resource_group.to_ascii_lowercase()) {
            excluded_resources_count += 1;
            continue;
        }
        if let Some(rgf) = rg_filter {
            let trimmed = rgf.trim();
            if !trimmed.is_empty()
                && !trimmed.eq_ignore_ascii_case("all")
                && !res.resource_group.eq_ignore_ascii_case(trimmed)
            {
                continue;
            }
        }
        all_resources.push(res);
    }

    let observed_at = if inventory.latest_seen.is_empty() {
        now_iso()
    } else {
        inventory.latest_seen.clone()
    };

    let mut evaluated_rules: Vec<EvaluatedRuleSummary> = Vec::new();
    let pillars = [
        "cost",
        "security",
        "reliability",
        "operational_excellence",
        "performance",
    ];
    let mut pillar_weighted_total: HashMap<&str, f64> = HashMap::new();
    let mut pillar_weighted_compliant: HashMap<&str, f64> = HashMap::new();
    let res_index: HashMap<&str, &LiveResource> = all_resources
        .iter()
        .map(|r| (r.resource_id.as_str(), *r))
        .collect();
    let groups = CoveredGroups::of(all_resources.iter().copied());
    let now_utc = now_iso();

    for rule in rule_catalog() {
        let mut instances: Vec<EvaluatedResourceInstance> = Vec::new();
        let mut active_cnt = 0_usize;
        let mut completed_cnt = 0_usize;
        let mut postponed_cnt = 0_usize;
        let mut dismissed_cnt = 0_usize;
        let mut active_savings: Vec<Option<f64>> = Vec::new();
        let mut cluster_counts: BTreeMap<String, usize> = BTreeMap::new();

        for res in &all_resources {
            let Some((is_violation, savings, ev)) = eval_rule_on_resource(
                rule,
                res,
                &groups,
                neighbors_map,
                &res_index,
                &cfg,
                ri_term,
                ri_lookback,
                &inventory.daily_costs,
            ) else {
                continue;
            };
            let platform_state = if is_violation { "active" } else { "compliant" };
            let disp_key = format!("{}||{}", rule.id, res.resource_id);
            let disp = dispositions.get(&disp_key);
            let (customer_state, effective_bucket, reason, postponed_until, updated_at) =
                if let Some(drec) = disp {
                    if drec.customer_state == "postponed"
                        && !is_postponement_active(drec.postponed_until.as_deref(), &now_utc)
                    {
                        (
                            "postponement_expired".to_string(),
                            if is_violation { "active" } else { "completed" }.to_string(),
                            Some(format!("연기 만료 자동 복귀 (원 사유: {})", drec.reason)),
                            drec.postponed_until.clone(),
                            now_utc.clone(),
                        )
                    } else {
                        let bucket = match drec.customer_state.as_str() {
                            "postponed" => "postponed",
                            "dismissed" => "dismissed",
                            "manually_completed" | "effect_verified" => "completed",
                            _ => {
                                if is_violation {
                                    "active"
                                } else {
                                    "completed"
                                }
                            }
                        };
                        (
                            drec.customer_state.clone(),
                            bucket.to_string(),
                            Some(drec.reason.clone()),
                            drec.postponed_until.clone(),
                            drec.updated_at.clone(),
                        )
                    }
                } else if is_violation {
                    (
                        "open".to_string(),
                        "active".to_string(),
                        None,
                        None,
                        if res.last_seen.is_empty() {
                            observed_at.clone()
                        } else {
                            res.last_seen.clone()
                        },
                    )
                } else {
                    (
                        "originally_compliant".to_string(),
                        "completed".to_string(),
                        None,
                        None,
                        if res.last_seen.is_empty() {
                            observed_at.clone()
                        } else {
                            res.last_seen.clone()
                        },
                    )
                };

            match effective_bucket.as_str() {
                "active" => {
                    active_cnt += 1;
                    active_savings.push(savings);
                }
                "completed" => completed_cnt += 1,
                "postponed" => postponed_cnt += 1,
                "dismissed" => dismissed_cnt += 1,
                _ => {}
            }

            let cluster_key = detect_cluster_key(&res.name);
            if effective_bucket == "active" {
                if let Some(ck) = &cluster_key {
                    *cluster_counts.entry(ck.clone()).or_insert(0) += 1;
                }
            }

            let neigh_list = neighbors_map
                .get(&res.resource_id)
                .map(|v| v.iter().take(8).cloned().collect::<Vec<_>>())
                .unwrap_or_default();
            let neigh_total = neighbors_map
                .get(&res.resource_id)
                .map(|v| v.len())
                .unwrap_or(0);

            instances.push(EvaluatedResourceInstance {
                resource_id: res.resource_id.clone(),
                resource_name: res.name.clone(),
                resource_type: res.resource_type.clone(),
                resource_group: res.resource_group.clone(),
                location: res.location.clone(),
                environment: extract_env(&res.tags, &res.resource_group, &res.name),
                workload: extract_workload(&res.tags, &res.resource_group),
                cluster_key,
                platform_state: platform_state.to_string(),
                customer_state,
                effective_bucket,
                disposition_reason: reason,
                postponed_until,
                yearly_savings_usd: savings,
                created_at: if res.last_seen.is_empty() {
                    observed_at.clone()
                } else {
                    res.last_seen.clone()
                },
                last_updated: updated_at,
                evidence: ev,
                neighbors_count: neigh_total,
                neighbors: neigh_list,
            });
        }

        let total_evaluated = active_cnt + completed_cnt + postponed_cnt;
        let completion_pct = if total_evaluated == 0 {
            100.0
        } else {
            ((completed_cnt as f64 / total_evaluated as f64) * 1000.0).round() / 10.0
        };

        let w = impact_weight(rule.impact);
        if total_evaluated > 0 {
            *pillar_weighted_total.entry(rule.pillar).or_insert(0.0) +=
                w * (total_evaluated as f64);
            *pillar_weighted_compliant.entry(rule.pillar).or_insert(0.0) +=
                w * (completed_cnt as f64);
        }

        let is_cost_rule = rule.pillar == "cost";
        let total_savings = sum_measured_savings(active_savings.iter().copied());
        let (estimate_basis, pricing_basis) = match total_savings {
            _ if !is_cost_rule => ("observed_inventory_rule", None),
            Some(_) => (SAVINGS_FROM_MEASURED_COST, Some("실제 비용 기준".to_string())),
            None => (SAVINGS_NOT_MEASURED, Some("절감액 미측정".to_string())),
        };

        let cluster_hints: Vec<Value> = cluster_counts
            .into_iter()
            .filter(|(_, c)| *c >= 2)
            .map(|(k, c)| {
                json!({
                    "pattern": k,
                    "count": c,
                    "suggestion": format!("동일 패턴 리소스 {c}개를 개별 수정하는 대신 상위 IaC 모듈/프로비저너 템플릿 1곳을 수정하세요.")
                })
            })
            .collect();

        evaluated_rules.push(EvaluatedRuleSummary {
            id: rule.id.to_string(),
            pillar: rule.pillar.to_string(),
            subcategory: rule.subcategory.to_string(),
            title_ko: rule.title_ko.to_string(),
            title_en: rule.title_en.to_string(),
            description_ko: rule.description_ko.to_string(),
            benefits_ko: rule.benefits_ko.to_string(),
            remediation_ko: rule.remediation_ko.to_string(),
            learn_more_url: rule.learn_more_url.to_string(),
            impact: rule.impact.to_string(),
            owner_agent: rule.owner_agent.to_string(),
            action_type_ref: rule.action_type_ref.to_string(),
            action_label_ko: rule.action_label_ko.to_string(),
            automation_mode: rule.automation_mode.to_string(),
            risk_tier: rule.risk_tier.to_string(),
            downtime_class: rule.downtime_class.to_string(),
            waf_ref: rule.waf_ref.to_string(),
            cost_implication_tier: rule.cost_implication_tier.to_string(),
            cost_factors: rule.cost_factors.iter().map(|s| s.to_string()).collect(),
            reliability_tradeoff_ko: rule.reliability_tradeoff_ko.to_string(),
            odin_verdict_ko: rule.odin_verdict_ko.to_string(),
            retirement_date: rule.retirement_date.map(|s| s.to_string()),
            retirement_days_left: rule
                .retirement_date
                .and_then(days_until_iso_date)
                .or(rule.retirement_days_left),
            replacement_target: rule.replacement_target.map(|s| s.to_string()),
            pricing_basis,
            estimate_basis: estimate_basis.to_string(),
            target_resource_label_ko: rule.target_resource_label_ko.to_string(),
            active_count: active_cnt,
            completed_count: completed_cnt,
            postponed_count: postponed_cnt,
            dismissed_count: dismissed_cnt,
            total_evaluated,
            completion_pct,
            potential_score_increase_pct: 0.0,
            total_yearly_savings_usd: total_savings,
            savings_unmeasured_count: if is_cost_rule {
                active_savings.iter().filter(|saving| saving.is_none()).count()
            } else {
                0
            },
            last_refreshed_at: observed_at.clone(),
            cluster_hints,
            instances,
        });
    }

    // Backfill exact Potential Score Increase (+%p) for every rule
    for rule in &mut evaluated_rules {
        let denom = pillar_weighted_total
            .get(rule.pillar.as_str())
            .copied()
            .unwrap_or(0.0);
        if denom > 0.0 && rule.active_count > 0 {
            let gain = (impact_weight(&rule.impact) * (rule.active_count as f64) / denom) * 100.0;
            rule.potential_score_increase_pct = (gain * 10.0).round() / 10.0;
        }
    }

    let mut pillar_scores: BTreeMap<String, Value> = BTreeMap::new();
    let mut measured_scores: Vec<f64> = Vec::new();
    for p in pillars {
        let p_rules: Vec<&EvaluatedRuleSummary> =
            evaluated_rules.iter().filter(|r| r.pillar == p).collect();
        let active_recs = p_rules.iter().filter(|r| r.active_count > 0).count();
        let active_res: usize = p_rules.iter().map(|r| r.active_count).sum();
        let total_res: usize = p_rules.iter().map(|r| r.total_evaluated).sum();
        let total_savings =
            sum_measured_savings(p_rules.iter().map(|r| r.total_yearly_savings_usd));
        let denom = pillar_weighted_total.get(p).copied().unwrap_or(0.0);
        let num = pillar_weighted_compliant.get(p).copied().unwrap_or(0.0);
        let score = if denom > 0.0 {
            let s = ((num / denom) * 1000.0).round() / 10.0;
            measured_scores.push(s);
            Some(s)
        } else {
            None
        };
        let (label_ko, agent) = pillar_meta(p);
        pillar_scores.insert(
            p.to_string(),
            json!({
                "pillar": p,
                "label_ko": label_ko,
                "owner_agent": agent,
                "measured": score.is_some(),
                "score_pct": score,
                "active_recommendations": active_recs,
                "total_rules": p_rules.len(),
                "active_resources": active_res,
                "total_evaluated_resources": total_res,
                "yearly_savings_usd": total_savings,
                "yearly_carbon_kg_co2e": Value::Null,
            }),
        );
    }

    let overall_score_pct = if measured_scores.is_empty() {
        None
    } else {
        let avg = measured_scores.iter().sum::<f64>() / (measured_scores.len() as f64);
        Some((avg * 10.0).round() / 10.0)
    };

    let resource_groups: Vec<Value> = inventory
        .rg_counts
        .iter()
        .map(|(rg, count)| {
            let excluded = excluded_set.contains(&rg.to_ascii_lowercase());
            json!({ "name": rg, "resource_count": count, "included": !excluded })
        })
        .collect();

    EvaluationSnapshot {
        measured: true,
        reason: None,
        snapshot_id: inventory.snapshot_id.clone(),
        observed_at,
        cache_age_seconds: inventory.fetched_at.elapsed().as_secs(),
        total_inventory_resources: all_resources.len(),
        excluded_resources_count,
        resource_groups,
        resource_types: inventory.rtype_set.iter().cloned().collect(),
        rules: evaluated_rules,
        overall_score_pct,
        pillar_scores,
        audit_changes: inventory.audit_changes.clone(),
        config: cfg,
    }
}

pub(super) fn unmeasured_snapshot(reason: &str, cfg: AdvisorConfigState) -> EvaluationSnapshot {
    let mut pillar_scores = BTreeMap::new();
    for p in [
        "cost",
        "security",
        "reliability",
        "operational_excellence",
        "performance",
    ] {
        let (label_ko, agent) = pillar_meta(p);
        pillar_scores.insert(
            p.to_string(),
            json!({
                "pillar": p,
                "label_ko": label_ko,
                "owner_agent": agent,
                "measured": false,
                "score_pct": Value::Null,
                "active_recommendations": Value::Null,
                "total_rules": rule_catalog().iter().filter(|r| r.pillar == p).count(),
                "active_resources": Value::Null,
                "total_evaluated_resources": Value::Null,
                "yearly_savings_usd": Value::Null,
                "yearly_carbon_kg_co2e": Value::Null,
            }),
        );
    }
    EvaluationSnapshot {
        measured: false,
        reason: Some(reason.to_string()),
        snapshot_id: None,
        observed_at: now_iso(),
        cache_age_seconds: 0,
        total_inventory_resources: 0,
        excluded_resources_count: 0,
        resource_groups: Vec::new(),
        resource_types: Vec::new(),
        rules: Vec::new(),
        overall_score_pct: None,
        pillar_scores,
        audit_changes: Vec::new(),
        config: cfg,
    }
}

pub fn pillar_meta(pillar: &str) -> (&'static str, &'static str) {
    match pillar {
        "cost" => ("비용 최적화", "Njord"),
        "security" => ("보안", "Forseti"),
        "reliability" => ("신뢰성", "Heimdall"),
        "operational_excellence" => ("운영 우수성", "Mimir"),
        "performance" => ("성능", "Freyr"),
        _ => ("전체", "Odin"),
    }
}

// ── State Mutation Helpers (Overlay-backed, safe read-only to Azure) ──

pub fn record_feedback(rule_id: &str, helpful: bool, reason: &str) -> Result<Value, &'static str> {
    let ts = now_iso();
    let mut g = write_overlay();
    if g.feedback.len() >= MAX_FEEDBACK_ITEMS {
        g.feedback.remove(0);
    }
    g.feedback.push(FeedbackItem {
        rule_id: rule_id.to_string(),
        helpful,
        reason: reason.trim().chars().take(500).collect(),
        recorded_at: ts.clone(),
    });
    let total_for_rule = g.feedback.iter().filter(|f| f.rule_id == rule_id).count();
    Ok(json!({
        "ok": true,
        "persisted": false,
        "persistence_mode": "session_overlay",
        "rule_id": rule_id,
        "helpful": helpful,
        "total_feedback_for_rule": total_for_rule,
        "recorded_at": ts
    }))
}

pub fn get_config() -> AdvisorConfigState {
    read_overlay().config.clone().unwrap_or_default()
}

pub fn list_alerts() -> Vec<AdvisorAlertItem> {
    read_overlay().alerts.clone()
}

pub fn upsert_alert(item: AdvisorAlertItem) -> Result<AdvisorAlertItem, &'static str> {
    let mut g = write_overlay();
    if let Some(pos) = g.alerts.iter().position(|a| a.id == item.id) {
        g.alerts[pos] = item.clone();
        return Ok(item);
    }
    if g.alerts.len() >= MAX_OVERLAY_ITEMS {
        return Err("alert_capacity_exceeded");
    }
    g.alerts.insert(0, item.clone());
    Ok(item)
}

pub fn mutate_alerts(ids: &[String], op: &str) -> usize {
    let mut g = write_overlay();
    let set: BTreeSet<&str> = ids.iter().map(|s| s.as_str()).collect();
    match op {
        "delete" => {
            let before = g.alerts.len();
            g.alerts.retain(|a| !set.contains(a.id.as_str()));
            before - g.alerts.len()
        }
        "enable" => {
            let mut n = 0;
            for a in &mut g.alerts {
                if set.contains(a.id.as_str()) {
                    a.enabled = true;
                    n += 1;
                }
            }
            n
        }
        "disable" => {
            let mut n = 0;
            for a in &mut g.alerts {
                if set.contains(a.id.as_str()) {
                    a.enabled = false;
                    n += 1;
                }
            }
            n
        }
        _ => 0,
    }
}

pub fn list_digests() -> Vec<AdvisorDigestItem> {
    read_overlay().digests.clone()
}

pub fn upsert_digest(item: AdvisorDigestItem) -> Result<AdvisorDigestItem, &'static str> {
    let mut g = write_overlay();
    if let Some(pos) = g.digests.iter().position(|d| d.id == item.id) {
        g.digests[pos] = item.clone();
        return Ok(item);
    }
    if g.digests.len() >= MAX_OVERLAY_ITEMS {
        return Err("digest_capacity_exceeded");
    }
    g.digests.insert(0, item.clone());
    Ok(item)
}

pub fn mutate_digests(ids: &[String], op: &str) -> usize {
    let mut g = write_overlay();
    let set: BTreeSet<&str> = ids.iter().map(|s| s.as_str()).collect();
    match op {
        "delete" => {
            let before = g.digests.len();
            g.digests.retain(|d| !set.contains(d.id.as_str()));
            before - g.digests.len()
        }
        "enable" => {
            let mut n = 0;
            for d in &mut g.digests {
                if set.contains(d.id.as_str()) {
                    d.enabled = true;
                    n += 1;
                }
            }
            n
        }
        "disable" => {
            let mut n = 0;
            for d in &mut g.digests {
                if set.contains(d.id.as_str()) {
                    d.enabled = false;
                    n += 1;
                }
            }
            n
        }
        _ => 0,
    }
}

pub fn list_assessments() -> Vec<AdvisorAssessmentItem> {
    read_overlay().assessments.clone()
}

pub fn create_assessment(
    name: String,
    framework: String,
    workload: String,
    snap: &EvaluationSnapshot,
) -> Result<AdvisorAssessmentItem, &'static str> {
    let mut g = write_overlay();
    if g.assessments.len() >= MAX_OVERLAY_ITEMS {
        return Err("assessment_capacity_exceeded");
    }
    let active_recs = snap.rules.iter().filter(|r| r.active_count > 0).count();
    let item = AdvisorAssessmentItem {
        id: format!("assess-{}", now_epoch_s()),
        name,
        framework,
        workload,
        status: "in_progress".to_string(),
        auto_checked: if snap.measured { snap.rules.len() } else { 0 },
        manual_receipts: 0,
        recommendations_found: active_recs,
        score_pct: snap.overall_score_pct,
        last_refreshed_at: now_iso(),
    };
    g.assessments.insert(0, item.clone());
    Ok(item)
}

/// What a preview can say about each safeguard. Only the target count is known here: nothing has
/// been prepared, tested, simulated, locked or recorded, so the plan cannot be applied yet.
pub(super) fn evaluate_seven_safeguards(count: usize, total_neighbors: usize) -> (Vec<Value>, bool) {
    let within_blast = count > 0 && count <= BLAST_RADIUS_MAX_TARGETS;
    let check = |id: &str, label: &str, label_ko: &str, detail: &str, detail_ko: &str| {
        json!({ "id": id, "label": label, "label_ko": label_ko, "satisfied": false, "detail": detail, "detail_ko": detail_ko })
    };
    let checks = vec![
        check("stop_condition", "Stop condition", "중단 조건", "Not set yet. It must be set before the run.", "아직 정하지 않았습니다. 실행 전에 정해야 합니다."),
        check("tested_rollback", "Tested rollback", "시험을 마친 되돌리기", "None yet. It must be prepared and tested before the run.", "아직 없습니다. 실행 전에 준비하고 시험해야 합니다."),
        json!({ "id": "blast_radius", "label": "Affected resources", "label_ko": "영향 범위", "satisfied": within_blast, "detail": format!("{count} target(s), limit {BLAST_RADIUS_MAX_TARGETS}, {total_neighbors} connected resource(s)"), "detail_ko": format!("대상 {count}개 (한도 {BLAST_RADIUS_MAX_TARGETS}개) · 연결된 리소스 {total_neighbors}개") }),
        check("dry_run", "Dry run", "모의 실행", "Not run yet.", "아직 하지 않았습니다."),
        check("target_lock", "Target lock", "대상 잠금", "No lock now. The target is locked when the run is requested.", "지금은 잠금이 없습니다. 실행을 요청할 때 잡습니다."),
        check("idempotency", "Repeated run protection", "중복 실행 방지", "No key now. It is made when the run is requested.", "지금은 키가 없습니다. 실행을 요청할 때 만듭니다."),
        check("two_phase_audit", "Audit record", "감사 기록", "No record yet. One is written before and after the run.", "아직 기록이 없습니다. 실행 전과 후에 남깁니다."),
    ];
    let blocked = checks
        .iter()
        .any(|c| c.get("satisfied").and_then(Value::as_bool) != Some(true));
    (checks, blocked)
}

pub fn build_review_fix_plan(rule: &EvaluatedRuleSummary, target_resource_ids: &[String]) -> Value {
    let selected: Vec<&EvaluatedResourceInstance> = if target_resource_ids.is_empty() {
        rule.instances
            .iter()
            .filter(|i| i.effective_bucket == "active")
            .take(5)
            .collect()
    } else {
        let set: BTreeSet<&str> = target_resource_ids.iter().map(|s| s.as_str()).collect();
        rule.instances
            .iter()
            .filter(|i| set.contains(i.resource_id.as_str()))
            .collect()
    };
    let count = selected.len();
    let wave1 = count.min(1);
    let wave2 = count.saturating_sub(wave1);
    let total_neighbors: usize = selected.iter().map(|s| s.neighbors_count).sum();
    let (seven_safeguards, execution_blocked) =
        evaluate_seven_safeguards(count, total_neighbors);

    // No generator reads the repository that owns these resources, so there is no code to show.
    let fix_guidance = format!(
        "수정 코드는 아직 만들지 않았습니다. 아래 권장 조치를 코드 저장소에서 직접 반영하세요.\n\n{}",
        rule.remediation_ko
    );

    json!({
        "rule_id": rule.id,
        "title_ko": rule.title_ko,
        "target_count": count,
        "execution_blocked": execution_blocked,
        "selected_resources": selected.iter().map(|s| json!({
            "resource_id": s.resource_id,
            "resource_name": s.resource_name,
            "resource_group": s.resource_group,
            "location": s.location,
            "neighbors_count": s.neighbors_count
        })).collect::<Vec<_>>(),
        "pantheon_pipeline": [
            { "step": 1, "agent": "Bragi", "role": "Intent & Context Briefing", "role_ko": "의도·컨텍스트 브리핑", "status": "ready", "detail": format!("Packaged {} target resource(s) and ontology evidence", count), "detail_ko": format!("대상 리소스 {}개와 확인된 설정을 모았습니다", count) },
            { "step": 2, "agent": "Mimir", "role": "Rule & ActionType Binding", "role_ko": "규칙 · ActionType 연결", "status": "ready", "detail": format!("{} ({})", rule.action_type_ref, rule.waf_ref) },
            { "step": 3, "agent": "Odin", "role": "Cross-Pillar Mediation", "role_ko": "교차 필러 충돌 중재", "status": "ready", "detail": rule.odin_verdict_ko, "detail_ko": rule.odin_verdict_ko },
            { "step": 4, "agent": "Forseti", "role": "Risk & Policy Verdict", "role_ko": "위험도·정책 판정", "status": if execution_blocked { "blocked" } else { "ready" }, "detail": format!("Risk {} · Downtime {} · Fail-Closed={}", rule.risk_tier, rule.downtime_class, execution_blocked), "detail_ko": format!("위험 등급 {} · 다운타임 분류 {} · Fail-Closed 차단={}", rule.risk_tier, rule.downtime_class, execution_blocked) },
            { "step": 5, "agent": "Var", "role": "Independent Human Approval", "role_ko": "독립 담당자 승인", "status": if execution_blocked { "blocked" } else { "pending_approval" }, "detail": "Console stays read-only and routes to approval queue (hil-queue) or Fix PR review", "detail_ko": "콘솔은 읽기 전용 권한 경계를 유지하며 승인 큐(hil-queue) 또는 Fix PR 리뷰로 라우팅" },
            { "step": 6, "agent": "Thor", "role": "Sole Executor / Fix PR", "role_ko": "유일 실행기 / Fix PR 생성", "status": if execution_blocked { "blocked" } else { "gated" }, "detail": if execution_blocked { "Automated execution blocked (Fail-Closed) until all 7 safeguards pass" } else { "Launches IaC Fix PR or guarded execution pipeline upon approval" }, "detail_ko": if execution_blocked { "7대 안전장치 미충족 항목 해소 전까지 자동 실행 차단(Fail-Closed)" } else { "승인 완료 시 IaC Fix PR 또는 가드된 실행 파이프라인 착수" } },
            { "step": 7, "agent": "Heimdall · Vidar · Saga", "role": "Independent Verify · Rollback · Audit", "role_ko": "독립 효과 검증 · 롤백 · 감사", "status": "armed", "detail": "Post-execution independent observation, automatic rollback on anomaly, and immutable audit chain", "detail_ko": "실행 후 독립 관측 검증 및 이상 시 자동 롤백 + 불변 감사 체인 기록" }
        ],
        "seven_safeguards": seven_safeguards,
        "canary_waves": [
            { "wave": 1, "label": "Wave 1 · 카나리 검증", "count": wave1, "gate": "Heimdall 독립 효과 검증 통과 후 Wave 2 진행" },
            { "wave": 2, "label": "Wave 2 · 잔여 배치 롤아웃", "count": wave2, "gate": "이상 감지 시 즉시 중단 및 Vidar 롤백" }
        ],
        "iac_fix_pr_preview": fix_guidance,
        "execution_authority_notice": "FDAI Console은 읽기 전용 경계를 유지합니다. 실제 Azure 리소스 변경은 7대 안전장치 충족 + Var 승인/Fix PR 병합 후 Thor 실행기에서만 수행됩니다."
    })
}

#[cfg(test)]
mod savings_tests {
    use super::*;

    fn resource(resource_type: &str, name: &str, status: &str, doc: Value) -> LiveResource {
        LiveResource {
            resource_id: format!("resource:{name}"),
            resource_type: resource_type.to_string(),
            name: name.to_string(),
            resource_group: "rg-app".to_string(),
            location: "koreacentral".to_string(),
            last_seen: "2026-12-26T00:00:00Z".to_string(),
            props: doc.get("properties").cloned().unwrap_or_else(|| json!({})),
            doc,
            tags: json!({}),
            sku_name: "Standard".to_string(),
            sku_tier: "Standard".to_string(),
            status: status.to_string(),
            zones: Vec::new(),
        }
    }

    fn evaluate(costs: &[(&str, f64)], cfg: AdvisorConfigState) -> EvaluationSnapshot {
        let inventory = CachedDbRaw {
            fetched_at: Instant::now(),
            snapshot_id: None,
            latest_seen: "2026-12-26T00:00:00Z".to_string(),
            resources: vec![
                resource("compute.vm", "Vm-1", "VM running", json!({})),
                resource("compute.vm", "Vm-2", "VM deallocated", json!({})),
                resource("compute.container-app-environment", "Cae-1", "Observed", json!({})),
                resource("disk", "Disk-1", "Unattached", json!({})),
                resource("disk", "Disk-2", "Unattached", json!({})),
                resource("network.public-ip", "Ip-1", "Observed", json!({})),
                resource(
                    "llm-model-deployment",
                    "Llm-1",
                    "Observed",
                    json!({ "sku": { "capacity": 500 } }),
                ),
            ],
            rg_counts: BTreeMap::new(),
            rtype_set: BTreeSet::new(),
            neighbors_map: HashMap::new(),
            audit_changes: Vec::new(),
            daily_costs: costs
                .iter()
                .map(|(id, usd)| {
                    let day = "2026-12-25".to_string();
                    ((*id).to_string(), DailyCost { usd: *usd, day })
                })
                .collect(),
        };
        evaluate_inventory(&inventory, cfg, &HashMap::new(), None, "P1Y", 30)
    }

    fn rule<'a>(snapshot: &'a EvaluationSnapshot, id: &str) -> &'a EvaluatedRuleSummary {
        snapshot
            .rules
            .iter()
            .find(|rule| rule.id == id)
            .unwrap_or_else(|| panic!("{id} is missing"))
    }

    #[test]
    fn a_cost_recommendation_without_a_measured_cost_promises_no_amount() {
        // A threshold must not hide a finding whose saving nobody knows.
        let cfg = AdvisorConfigState {
            min_monthly_savings_usd: 1_000.0,
            ..AdvisorConfigState::default()
        };
        let snapshot = evaluate(&[], cfg);
        let mut seen = 0;
        for rule in snapshot.rules.iter().filter(|rule| rule.pillar == "cost") {
            assert!(rule.active_count > 0, "{} lost its recommendation", rule.id);
            assert_eq!(rule.total_yearly_savings_usd, None, "{}", rule.id);
            assert_eq!(rule.savings_unmeasured_count, rule.active_count, "{}", rule.id);
            assert_eq!(rule.estimate_basis, SAVINGS_NOT_MEASURED, "{}", rule.id);
            assert_eq!(rule.pricing_basis.as_deref(), Some("절감액 미측정"), "{}", rule.id);
            assert!(!rule.cost_factors.iter().any(|text| text.contains('$')), "{}", rule.id);
            seen += 1;
        }
        assert_eq!(seen, 6);
        assert_eq!(snapshot.pillar_scores["cost"]["yearly_savings_usd"], Value::Null);
        assert_eq!(snapshot.pillar_scores["cost"]["yearly_carbon_kg_co2e"], Value::Null);
    }

    #[test]
    fn a_measured_daily_cost_gives_the_saving_and_its_source() {
        let costs = [("resource:disk-1", 0.5), ("resource:vm-1", 9.0)];
        let snapshot = evaluate(&costs, AdvisorConfigState::default());
        let disks = rule(&snapshot, "adv.cost.unattached-disks");
        assert_eq!(disks.active_count, 2);
        assert_eq!(disks.total_yearly_savings_usd, Some(182.5));
        assert_eq!(disks.savings_unmeasured_count, 1, "the second disk has no billed day");
        assert_eq!(disks.pricing_basis.as_deref(), Some("실제 비용 기준"));
        let basis = &disks.instances[0].evidence["savings_basis"];
        assert_eq!(basis, "measured_resource_cost: 0.5000 USD on 2026-12-25 x 365 days");
        // What a VM costs does not say what a smaller size or a reservation would save.
        let vm = rule(&snapshot, "adv.cost.vm-reserved-instance");
        assert_eq!((vm.active_count, vm.total_yearly_savings_usd), (1, None));
        assert_eq!(snapshot.pillar_scores["cost"]["yearly_savings_usd"], 182.5);
    }

    #[test]
    fn the_threshold_hides_only_a_saving_that_is_measured_and_too_small() {
        let cfg = AdvisorConfigState {
            min_monthly_savings_usd: 10.0,
            ..AdvisorConfigState::default()
        };
        let costs = [("resource:disk-1", 0.01), ("resource:disk-2", 1.0)];
        let snapshot = evaluate(&costs, cfg);
        let disks = rule(&snapshot, "adv.cost.unattached-disks");
        assert_eq!(disks.active_count, 1);
        assert_eq!(disks.total_yearly_savings_usd, Some(365.0));
        assert_eq!(rule(&snapshot, "adv.cost.unused-public-ip").active_count, 1);
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn the_saving_comes_from_the_newest_billed_day_that_is_recent_and_in_dollars() {
        let disks = ["disk-1 disk", "disk-2 disk", "disk-3 disk"];
        let graph = crate::repos::test_graph::TestGraph::create("advisor_cost", &disks, &[]).await;
        graph
            .run(
                "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz); \
                 CREATE TABLE audit_log (seq bigint, action_kind text, mode text, entry jsonb, \
                   created_at timestamptz); \
                 UPDATE ontology_resource SET properties = properties || \
                   '{\"status\": \"Unattached\"}'; \
                 INSERT INTO ontology_resource \
                 SELECT 'cost-obs:' || target || age, 'CostObservation', jsonb_build_object( \
                   'target_ref', 'scope-1/' || target, 'cost_usd', usd, 'complete', true, \
                   'period_start', to_char(now() AT TIME ZONE 'UTC' - make_interval(days => age), \
                     'YYYY-MM-DD\"T\"00:00:00\"Z\"')) \
                 FROM (VALUES ('disk-1', 1, 2.0), ('disk-1', 2, 9.0), ('disk-2', 40, 5.0), \
                   ('disk-3', 1, NULL)) AS billed(target, age, usd)",
            )
            .await;
        let snapshot = evaluate_live(&graph.db, None, None, None, true).await;
        graph.remove().await;

        let disks = rule(&snapshot, "adv.cost.unattached-disks");
        assert_eq!(disks.active_count, 3);
        assert_eq!(disks.total_yearly_savings_usd, Some(730.0));
        assert_eq!(disks.savings_unmeasured_count, 2);
    }

    #[test]
    fn an_unmeasured_saving_is_not_a_zero_in_a_sum() {
        assert_eq!(sum_measured_savings([None, None].into_iter()), None);
        assert_eq!(sum_measured_savings([None, Some(0.0)].into_iter()), Some(0.0));
        assert_eq!(sum_measured_savings([Some(2.0), None, Some(3.0)].into_iter()), Some(5.0));
    }
}
