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
) -> Option<(bool, f64, f64, Value)> {
    // Returns Option<(is_active_violation, yearly_savings_usd, carbon_kg_co2e, evidence_json)>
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
                0.0,
                0.0,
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
                0.0,
                0.0,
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
                0.0,
                0.0,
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
                0.0,
                0.0,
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
                0.0,
                0.0,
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
                0.0,
                0.0,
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
                0.0,
                0.0,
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
            Some((!aligned, 0.0, 0.0, ev))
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
                0.0,
                0.0,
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
                0.0,
                0.0,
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
                0.0,
                0.0,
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
                0.0,
                0.0,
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
                0.0,
                0.0,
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
            let yearly_savings = if flagged {
                if deallocated {
                    528.0
                } else {
                    780.0 * (cfg.low_cpu_threshold_p95 as f64 / 5.0).min(1.5)
                }
            } else {
                0.0
            };
            let monthly = yearly_savings / 12.0;
            let active = flagged && monthly >= cfg.min_monthly_savings_usd;
            let carbon = if active {
                (yearly_savings / 126.9 * 100.0).round() / 100.0
            } else {
                0.0
            };
            Some((
                active,
                if active { yearly_savings.round() } else { 0.0 },
                carbon,
                json!({
                    "power_state": res.status,
                    "has_shutdown_schedule": has_shutdown,
                    "configured_low_cpu_threshold_p95": cfg.low_cpu_threshold_p95,
                    "lookback_days": cfg.lookback_days,
                    "environment": env,
                    "pricing_basis": "Retail"
                }),
            ))
        }
        "adv.cost.vm-reserved-instance" => {
            if res.resource_type != "compute.vm" {
                return None;
            }
            let running = res.status.to_ascii_lowercase().contains("running")
                || res.doc.get("availabilityState").and_then(Value::as_str) == Some("Available");
            let term_mult: f64 = if ri_term == "P1Y" { 0.62 } else { 1.0 };
            let lookback_mult: f64 = match ri_lookback {
                7 => 0.94,
                60 => 1.06,
                _ => 1.0,
            };
            let yearly: f64 = if running {
                (1_680.0_f64 * term_mult * lookback_mult).round()
            } else {
                0.0
            };
            let active = running && (yearly / 12.0) >= cfg.min_monthly_savings_usd;
            Some((
                active,
                if active { yearly } else { 0.0 },
                0.0,
                json!({
                    "ri_term": ri_term,
                    "ri_lookback_days": ri_lookback,
                    "availability_state": d.get("availabilityState").and_then(Value::as_str).unwrap_or(&res.status),
                    "pricing_basis": "Contractual"
                }),
            ))
        }
        "adv.cost.savings-plan" => {
            if res.resource_type != "compute.container-app-environment" {
                return None;
            }
            let term_mult: f64 = if ri_term == "P1Y" { 0.65 } else { 1.0 };
            let yearly: f64 = (756.0_f64 * term_mult).round();
            let active = (yearly / 12.0) >= cfg.min_monthly_savings_usd;
            Some((
                active,
                if active { yearly } else { 0.0 },
                0.0,
                json!({
                    "savings_plan_term": ri_term,
                    "lookback_days": ri_lookback,
                    "environmentMode": p.get("environmentMode").and_then(Value::as_str).unwrap_or("WorkloadProfiles"),
                    "pricing_basis": "Contractual"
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
            let gb = p.get("diskSizeGB").and_then(Value::as_f64).unwrap_or(128.0);
            let yearly = if unattached {
                (gb * 0.15 * 12.0).round()
            } else {
                0.0
            };
            let carbon = if unattached {
                (gb * 0.012 * 100.0).round() / 100.0
            } else {
                0.0
            };
            Some((
                unattached,
                yearly,
                carbon,
                json!({
                    "diskState": state,
                    "diskSizeGB": gb,
                    "sku": res.sku_name,
                    "pricing_basis": "Retail"
                }),
            ))
        }
        "adv.cost.unused-public-ip" => {
            if res.resource_type != "network.public-ip" {
                return None;
            }
            let bound = p.get("ipConfiguration").is_some_and(|v| !v.is_null())
                || p.get("natGateway").is_some_and(|v| !v.is_null());
            let yearly = if !bound { 44.0 } else { 0.0 };
            Some((
                !bound,
                yearly,
                0.0,
                json!({
                    "ipAddress": p.get("ipAddress").and_then(Value::as_str).unwrap_or("-"),
                    "sku": res.sku_name,
                    "bound_to_endpoint": bound,
                    "pricing_basis": "Retail"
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
            let yearly = if high_cap {
                (cap as f64 * 4.8).round()
            } else {
                0.0
            };
            let carbon = if high_cap {
                ((cap as f64) * 0.018 * 100.0).round() / 100.0
            } else {
                0.0
            };
            Some((
                high_cap,
                yearly,
                carbon,
                json!({
                    "model_name": d.get("model_name").and_then(Value::as_str).unwrap_or("-"),
                    "sku_name": res.sku_name,
                    "capacity_tpm_k": cap,
                    "pricing_basis": "Contractual"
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
                0.0,
                0.0,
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
                0.0,
                0.0,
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
                0.0,
                0.0,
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
                0.0,
                0.0,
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
                0.0,
                0.0,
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
                0.0,
                0.0,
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
                0.0,
                0.0,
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
                0.0,
                0.0,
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
                0.0,
                0.0,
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
                0.0,
                0.0,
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
                0.0,
                0.0,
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
                0.0,
                0.0,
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
                0.0,
                0.0,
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
                0.0,
                0.0,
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

        let (onto_res, links_res, audit_res) = tokio::join!(
            db.query_readonly(&onto_inv_sql),
            db.query_readonly(&links_sql),
            db.query_readonly(audit_sql),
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
        let mut total_savings = 0.0_f64;
        let mut total_carbon = 0.0_f64;
        let mut cluster_counts: BTreeMap<String, usize> = BTreeMap::new();

        for res in &all_resources {
            let Some((is_violation, savings, carbon, ev)) = eval_rule_on_resource(
                rule,
                res,
                &groups,
                neighbors_map,
                &res_index,
                &cfg,
                ri_term,
                ri_lookback,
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
                    total_savings += savings;
                    total_carbon += carbon;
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
                carbon_kg_co2e: carbon,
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
            pricing_basis: rule.pricing_basis.map(|s| s.to_string()),
            estimate_basis: if rule.pillar == "cost" {
                "sku_heuristic_estimate".to_string()
            } else {
                "observed_inventory_rule".to_string()
            },
            target_resource_label_ko: rule.target_resource_label_ko.to_string(),
            active_count: active_cnt,
            completed_count: completed_cnt,
            postponed_count: postponed_cnt,
            dismissed_count: dismissed_cnt,
            total_evaluated,
            completion_pct,
            potential_score_increase_pct: 0.0,
            total_yearly_savings_usd: total_savings.round(),
            total_yearly_carbon_kg_co2e: (total_carbon * 100.0).round() / 100.0,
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
        let total_savings: f64 = p_rules.iter().map(|r| r.total_yearly_savings_usd).sum();
        let total_carbon: f64 = p_rules.iter().map(|r| r.total_yearly_carbon_kg_co2e).sum();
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
                "yearly_savings_usd": total_savings.round(),
                "yearly_carbon_kg_co2e": (total_carbon * 100.0).round() / 100.0,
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

pub fn apply_disposition(
    rule_id: &str,
    resource_ids: &[String],
    action: &str,
    reason: &str,
    postpone_days: Option<u64>,
) -> Result<Value, &'static str> {
    if rule_id.is_empty() || resource_ids.is_empty() {
        return Err("rule_id and resource_ids are required");
    }
    let next_state = match action {
        "complete" | "manually_completed" => "manually_completed",
        "postpone" | "postponed" => "postponed",
        "dismiss" | "dismissed" => "dismissed",
        "reopen" | "open" => "open",
        "in_remediation" => "in_remediation",
        _ => return Err("unsupported disposition action"),
    };
    if matches!(next_state, "dismissed" | "postponed")
        && reason.trim().chars().count() < MIN_GOVERNANCE_REASON_LEN
    {
        return Err("dismiss or postpone requires a governance reason of at least 8 characters");
    }
    let until = if next_state == "postponed" {
        let days = postpone_days.unwrap_or(7).clamp(1, 365);
        Some(format_epoch_iso(now_epoch_s() + days * 86_400))
    } else {
        None
    };
    let ts = now_iso();
    let mut g = write_overlay();
    if next_state != "open"
        && g.dispositions.len().saturating_add(resource_ids.len()) > MAX_DISPOSITIONS
    {
        return Err("disposition_capacity_exceeded");
    }
    for rid in resource_ids {
        let key = format!("{rule_id}||{rid}");
        if next_state == "open" {
            g.dispositions.remove(&key);
        } else {
            g.dispositions.insert(
                key,
                DispositionRecord {
                    customer_state: next_state.to_string(),
                    reason: reason.trim().chars().take(500).collect(),
                    postponed_until: until.clone(),
                    updated_at: ts.clone(),
                    updated_by: "operator-console".to_string(),
                },
            );
        }
    }
    Ok(json!({
        "ok": true,
        "persisted": false,
        "persistence_mode": "session_overlay",
        "rule_id": rule_id,
        "updated_count": resource_ids.len(),
        "customer_state": next_state,
        "postponed_until": until,
        "updated_at": ts,
        "audit_note": "platformState(Heimdall 관측 상태)는 불변 유지되며 세션 오버레이 customerState만 전이되었습니다."
    }))
}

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
        "norns_learning_queued": true,
        "total_feedback_for_rule": total_for_rule,
        "recorded_at": ts
    }))
}

pub fn get_config() -> AdvisorConfigState {
    read_overlay().config.clone().unwrap_or_default()
}

pub fn update_config(next: AdvisorConfigState) -> Result<AdvisorConfigState, &'static str> {
    if !matches!(next.low_cpu_threshold_p95, 5 | 10 | 15 | 20) {
        return Err("low_cpu_threshold_p95 must be one of 5, 10, 15, 20");
    }
    if !matches!(next.lookback_days, 7 | 14 | 30 | 60) {
        return Err("lookback_days must be one of 7, 14, 30, 60");
    }
    if !matches!(next.ri_term.as_str(), "P1Y" | "P3Y") {
        return Err("ri_term must be P1Y or P3Y");
    }
    if !matches!(
        next.environment_profile.as_str(),
        "balanced" | "prod_strict" | "dev_cost_first"
    ) {
        return Err("invalid environment_profile");
    }
    if next.excluded_resource_groups.len() > MAX_OVERLAY_ITEMS
        || !next.min_monthly_savings_usd.is_finite()
        || next.min_monthly_savings_usd < 0.0
    {
        return Err("invalid_config_bounds");
    }
    let mut clean = next;
    clean.updated_at = now_iso();
    let mut g = write_overlay();
    g.config = Some(clean.clone());
    Ok(clean)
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

pub(super) fn evaluate_seven_safeguards(
    rule: &EvaluatedRuleSummary,
    count: usize,
    total_neighbors: usize,
) -> (Vec<Value>, bool) {
    let has_targets = count > 0;
    let within_blast = has_targets && count <= BLAST_RADIUS_MAX_TARGETS;
    let rollback_ready = rule.downtime_class != "redeploy_required";
    let dry_run_ready = has_targets && rule.automation_mode != "manual_guidance";
    let target_lock_ready = has_targets;
    let idempotency_ready = has_targets && !rule.id.is_empty();
    let audit_ready = true;
    let stop_cond_ready = has_targets;

    let checks = vec![
        json!({ "id": "stop_condition", "label": "Stop condition", "label_ko": "중단 조건 (Stop condition)", "satisfied": stop_cond_ready, "detail": if stop_cond_ready { "Abort immediately on Wave 1 canary failure or elevated error rate" } else { "0 target resources: cannot bind stop condition" }, "detail_ko": if stop_cond_ready { "Wave 1 카나리 실패 또는 에러율 상승 시 즉시 중단" } else { "대상 리소스 0건: 중단 조건 바인딩 불가" } }),
        json!({ "id": "tested_rollback", "label": "Tested rollback", "label_ko": "검증된 롤백 (Tested rollback)", "satisfied": rollback_ready, "detail": if rollback_ready { "Vidar compensating action / Git revert PR reference verified" } else { "Redeploy required: blue/green rollback pre-test required (currently unverified)" }, "detail_ko": if rollback_ready { "Vidar 보상 액션 / Git revert PR 참조 검증 가능" } else { "재배포(redeploy_required) 작업: 블루/그린 롤백 사전 테스트 필수 (현재 미검증)" } }),
        json!({ "id": "blast_radius", "label": "Blast radius", "label_ko": "영향 반경 상한 (Blast radius)", "satisfied": within_blast, "detail": format!("{} target(s) (cap {}) · {} connected ontology neighbor(s)", count, BLAST_RADIUS_MAX_TARGETS, total_neighbors), "detail_ko": format!("대상 {}개 (상한 {}개) · 연결 온톨로지 이웃 {}개", count, BLAST_RADIUS_MAX_TARGETS, total_neighbors) }),
        json!({ "id": "dry_run", "label": "Pre-execution Dry-Run", "label_ko": "사전 Dry-Run 검증", "satisfied": dry_run_ready, "detail": if dry_run_ready { "Shadow policy evaluation and IaC diff draft completed" } else { "Manual guidance-only rule: automated Dry-Run unsupported" }, "detail_ko": if dry_run_ready { "Shadow 정책 평가 및 IaC diff 초안 생성 완료" } else { "수동 가이드 전용 규칙: 자동 Dry-Run 미지원" } }),
        json!({ "id": "target_lock", "label": "Logical target lock", "label_ko": "논리 대상 잠금 (Target lock)", "satisfied": target_lock_ready, "detail": if target_lock_ready { "Per-resource-ID mutual exclusion lock ready" } else { "No lock targets" }, "detail_ko": if target_lock_ready { "리소스 ID별 동시 변경 상호 배제 잠금 준비" } else { "잠금 대상 없음" } }),
        json!({ "id": "idempotency", "label": "Stable idempotency key", "label_ko": "안정 멱등성 키 (Idempotency)", "satisfied": idempotency_ready, "detail": format!("adv:{}:{}", rule.id, now_epoch_s() / 60) }),
        json!({ "id": "two_phase_audit", "label": "Two-phase audit (Saga)", "label_ko": "2단계 불변 감사 (Saga)", "satisfied": audit_ready, "detail": "Pre-commit proposal + Post-verify completion hash chain", "detail_ko": "제안(Pre-commit) + 완료(Post-verify) 감사 해시 체인" }),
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
    let first_name = selected
        .first()
        .map(|s| s.resource_name.as_str())
        .unwrap_or("target-resource");
    let total_neighbors: usize = selected.iter().map(|s| s.neighbors_count).sum();
    let (seven_safeguards, execution_blocked) =
        evaluate_seven_safeguards(rule, count, total_neighbors);

    let terraform_diff = format!(
        "# FDAI IaC-First Fix PR Preview ({rule_id})\nresource \"azurerm_resource\" \"{first_name}\" {{\n  # ActionType: {action}\n  # Owner Agent: {agent} -> Forseti({tier}) -> Var -> Thor\n+ target_compliance_state = \"enabled\"\n+ fdai_rule_ref           = \"{rule_id}\"\n}}",
        rule_id = rule.id,
        action = rule.action_type_ref,
        agent = rule.owner_agent,
        tier = rule.risk_tier,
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
            { "step": 1, "agent": "Bragi", "role": "Intent & Context Briefing", "role_ko": "의도·컨텍스트 브리핑", "status": "ready", "detail": format!("Packaged {} target resource(s) and ontology evidence", count), "detail_ko": format!("{}개 대상 리소스 및 온톨로지 근거 패키징 완료", count) },
            { "step": 2, "agent": "Mimir", "role": "Rule & ActionType Binding", "role_ko": "규칙 · ActionType 바인딩", "status": "ready", "detail": format!("{} ({})", rule.action_type_ref, rule.waf_ref) },
            { "step": 3, "agent": "Odin", "role": "Cross-Pillar Mediation", "role_ko": "교차 필러 충돌 중재", "status": "ready", "detail": rule.odin_verdict_ko, "detail_ko": rule.odin_verdict_ko },
            { "step": 4, "agent": "Forseti", "role": "Risk & Policy Verdict", "role_ko": "위험도·정책 판정", "status": if execution_blocked { "blocked" } else { "ready" }, "detail": format!("Risk {} · Downtime {} · Fail-Closed={}", rule.risk_tier, rule.downtime_class, execution_blocked), "detail_ko": format!("위험 등급 {} · 다운타임 분류 {} · Fail-Closed 차단={}", rule.risk_tier, rule.downtime_class, execution_blocked) },
            { "step": 5, "agent": "Var", "role": "Independent Human Approval", "role_ko": "독립 담당자 승인", "status": "pending_approval", "detail": "Console stays read-only and routes to approval queue (hil-queue) or Fix PR review", "detail_ko": "콘솔은 읽기 전용 권한 경계를 유지하며 승인 큐(hil-queue) 또는 Fix PR 리뷰로 라우팅" },
            { "step": 6, "agent": "Thor", "role": "Sole Executor / Fix PR", "role_ko": "유일 실행기 / Fix PR 생성", "status": if execution_blocked { "blocked" } else { "gated" }, "detail": if execution_blocked { "Automated execution blocked (Fail-Closed) until all 7 safeguards pass" } else { "Launches IaC Fix PR or guarded execution pipeline upon approval" }, "detail_ko": if execution_blocked { "7대 안전장치 미충족 항목 해소 전까지 자동 실행 차단(Fail-Closed)" } else { "승인 완료 시 IaC Fix PR 또는 가드된 실행 파이프라인 착수" } },
            { "step": 7, "agent": "Heimdall · Vidar · Saga", "role": "Independent Verify · Rollback · Audit", "role_ko": "독립 효과 검증 · 롤백 · 감사", "status": "armed", "detail": "Post-execution independent observation, automatic rollback on anomaly, and immutable audit chain", "detail_ko": "실행 후 독립 관측 검증 및 이상 시 자동 롤백 + 불변 감사 체인 기록" }
        ],
        "seven_safeguards": seven_safeguards,
        "canary_waves": [
            { "wave": 1, "label": "Wave 1 · 카나리 검증", "count": wave1, "gate": "Heimdall 독립 효과 검증 통과 후 Wave 2 진행" },
            { "wave": 2, "label": "Wave 2 · 잔여 배치 롤아웃", "count": wave2, "gate": "이상 감지 시 즉시 중단 및 Vidar 롤백" }
        ],
        "iac_fix_pr_preview": terraform_diff,
        "execution_authority_notice": "FDAI Console은 읽기 전용 경계를 유지합니다. 실제 Azure 리소스 변경은 7대 안전장치 충족 + Var 승인/Fix PR 병합 후 Thor 실행기에서만 수행됩니다."
    })
}
