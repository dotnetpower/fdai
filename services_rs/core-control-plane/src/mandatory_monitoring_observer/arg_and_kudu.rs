//! Periodic ARG / App Service Config Drift & Opt-in Read-Only Kudu SCM Probe Builders.
//!
//! Strictly read-only (`execution_authority = false`):
//! - Canonical ARG KQL queries for periodic security drift (Table 2 #2, #3)
//! - Deterministic generation-to-generation ARG snapshot diffing with Activity Log caller join
//! - Weekly `WEBSITE_RUN_FROM_PACKAGE != 1` and `scm_basic_auth == true` inventory extraction
//! - Opt-in Read-Only Kudu VFS / WebJobs / Process / Trace metadata parser
//!   (enforces HTTPS + Entra Bearer Token only; explicitly rejects Basic Auth and file bodies)
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    periodic_and_extended_rules::InfraDriftKind, AppServiceConfigDriftSample, InfraDriftDelta,
    KuduArtifactProbeSnapshot,
};
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::Value;

/// ARG query for App Services & Deployment Slots (Table 2 #1, #2, #3).
pub const ARG_WEB_SITES_AND_SLOTS_KQL: &str = "\
Resources \
| where type in~ ('microsoft.web/sites', 'microsoft.web/sites/slots') \
| project id, name, type, subscriptionId, location, \
    state = tostring(properties.state), \
    scmBasicAuth = tobool(properties.siteConfig.scmBasicAuthEnabled), \
    ftpBasicAuth = tobool(properties.siteConfig.ftpBasicAuthEnabled), \
    vnetRouteAll = tobool(properties.siteConfig.vnetRouteAllEnabled), \
    runFromPackage = tostring(properties.siteConfig.appSettings)";

/// ARG query for VNet Subnets carrying `Microsoft.Web/serverFarms` delegation (Table 2 #2 ②).
pub const ARG_SUBNET_DELEGATIONS_KQL: &str = "\
Resources \
| where type =~ 'microsoft.network/virtualnetworks' \
| mv-expand subnet = properties.subnets \
| mv-expand delegation = subnet.properties.delegations \
| where tostring(delegation.properties.serviceName) =~ 'Microsoft.Web/serverFarms' \
| project vnetId = id, subscriptionId, subnetName = tostring(subnet.name), \
    serviceName = tostring(delegation.properties.serviceName)";

/// ARG query for NSG internet-open rules and SQL firewall rules (Table 2 #2 ④).
pub const ARG_NSG_AND_SQL_FW_KQL: &str = "\
Resources \
| where type in~ ('microsoft.network/networksecuritygroups', 'microsoft.sql/servers/firewallrules', 'microsoft.dbforpostgresql/flexibleservers/firewallrules') \
| project id, type, subscriptionId, properties";

/// ARG query for Public IP Addresses (Table 2 #2 ⑤).
pub const ARG_PUBLIC_IPS_KQL: &str = "\
Resources \
| where type =~ 'microsoft.network/publicipaddresses' \
| project id, name, subscriptionId, location, ipAddress = tostring(properties.ipAddress)";

/// Compact, deterministic ARG security snapshot used for generation-to-generation diffing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArgSecuritySnapshot {
    pub subscription_id: String,
    pub slots: BTreeMap<String, String>,                  // resource_id -> slot_name
    pub serverfarms_delegated_subnets: BTreeSet<String>,  // "<vnet_id>/subnets/<name>"
    pub webapp_scm_basic_auth: BTreeMap<String, bool>,    // resource_id -> allow
    pub webapp_ftp_basic_auth: BTreeMap<String, bool>,    // resource_id -> allow
    pub nsg_internet_allow_rules: BTreeMap<String, String>, // "<nsg_id>/<rule>" -> source_prefix
    pub sql_open_firewall_rules: BTreeMap<String, (String, String)>, // rule_id -> (start, end)
    pub public_ip_ids: BTreeSet<String>,
}

/// Caller identity resolved from recent Activity Log events for a target ARM resource ID.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceCallerAttribution {
    pub caller: String,
    pub caller_ip: String,
}

/// Computes Table 2 #2 infrastructure drift deltas between consecutive ARG generations.
#[must_use]
pub fn diff_arg_snapshots_to_infra_deltas(
    prev: &ArgSecuritySnapshot,
    curr: &ArgSecuritySnapshot,
    caller_by_resource_lc: &BTreeMap<String, ResourceCallerAttribution>,
    now_ms: i64,
) -> Vec<InfraDriftDelta> {
    let mut deltas = Vec::new();
    let lookup_caller = |res_id: &str| -> (String, String) {
        let key = res_id.trim().to_ascii_lowercase();
        caller_by_resource_lc
            .get(&key)
            .map(|c| (c.caller.clone(), c.caller_ip.clone()))
            .unwrap_or_else(|| (String::from("unknown-caller"), String::new()))
    };

    // ① Newly created deployment slots (restore-* or unapproved)
    for (res_id, slot_name) in &curr.slots {
        if !prev.slots.contains_key(res_id) {
            let (caller, caller_ip) = lookup_caller(res_id);
            deltas.push(InfraDriftDelta {
                resource_id: res_id.clone(),
                subscription_id: curr.subscription_id.clone(),
                timestamp_ms: now_ms,
                caller,
                caller_ip,
                kind: InfraDriftKind::SlotCreated {
                    slot_name: slot_name.clone(),
                },
            });
        }
    }

    // ② Newly added Microsoft.Web/serverFarms subnet delegations
    for subnet_id in &curr.serverfarms_delegated_subnets {
        if !prev.serverfarms_delegated_subnets.contains(subnet_id) {
            let subnet_name = subnet_id
                .rsplit('/')
                .next()
                .unwrap_or(subnet_id)
                .to_string();
            let (caller, caller_ip) = lookup_caller(subnet_id);
            deltas.push(InfraDriftDelta {
                resource_id: subnet_id.clone(),
                subscription_id: curr.subscription_id.clone(),
                timestamp_ms: now_ms,
                caller,
                caller_ip,
                kind: InfraDriftKind::ServerFarmsSubnetDelegationAdded { subnet_name },
            });
        }
    }

    // ③ SCM / FTP Basic Auth transitioned false -> true
    for (res_id, &allow_now) in &curr.webapp_scm_basic_auth {
        let allow_prev = prev.webapp_scm_basic_auth.get(res_id).copied().unwrap_or(false);
        if allow_now && !allow_prev {
            let (caller, caller_ip) = lookup_caller(res_id);
            deltas.push(InfraDriftDelta {
                resource_id: res_id.clone(),
                subscription_id: curr.subscription_id.clone(),
                timestamp_ms: now_ms,
                caller,
                caller_ip,
                kind: InfraDriftKind::BasicAuthEnabled {
                    channel: String::from("scm"),
                },
            });
        }
    }
    for (res_id, &allow_now) in &curr.webapp_ftp_basic_auth {
        let allow_prev = prev.webapp_ftp_basic_auth.get(res_id).copied().unwrap_or(false);
        if allow_now && !allow_prev {
            let (caller, caller_ip) = lookup_caller(res_id);
            deltas.push(InfraDriftDelta {
                resource_id: res_id.clone(),
                subscription_id: curr.subscription_id.clone(),
                timestamp_ms: now_ms,
                caller,
                caller_ip,
                kind: InfraDriftKind::BasicAuthEnabled {
                    channel: String::from("ftp"),
                },
            });
        }
    }

    // ④ Newly added NSG internet-allow or SQL open firewall rules
    for (rule_id, source_prefix) in &curr.nsg_internet_allow_rules {
        if !prev.nsg_internet_allow_rules.contains_key(rule_id) {
            let (caller, caller_ip) = lookup_caller(rule_id);
            deltas.push(InfraDriftDelta {
                resource_id: rule_id.clone(),
                subscription_id: curr.subscription_id.clone(),
                timestamp_ms: now_ms,
                caller,
                caller_ip,
                kind: InfraDriftKind::NsgInternetAllowAdded {
                    source_prefix: source_prefix.clone(),
                },
            });
        }
    }
    for (rule_id, (start_ip, end_ip)) in &curr.sql_open_firewall_rules {
        if !prev.sql_open_firewall_rules.contains_key(rule_id) {
            let (caller, caller_ip) = lookup_caller(rule_id);
            deltas.push(InfraDriftDelta {
                resource_id: rule_id.clone(),
                subscription_id: curr.subscription_id.clone(),
                timestamp_ms: now_ms,
                caller,
                caller_ip,
                kind: InfraDriftKind::SqlFirewallOpenAdded {
                    start_ip: start_ip.clone(),
                    end_ip: end_ip.clone(),
                },
            });
        }
    }

    // ⑤ Brand-new Public IPs (always alert)
    for pip_id in &curr.public_ip_ids {
        if !prev.public_ip_ids.contains(pip_id) {
            let (caller, caller_ip) = lookup_caller(pip_id);
            deltas.push(InfraDriftDelta {
                resource_id: pip_id.clone(),
                subscription_id: curr.subscription_id.clone(),
                timestamp_ms: now_ms,
                caller,
                caller_ip,
                kind: InfraDriftKind::PublicIpCreated,
            });
        }
    }

    deltas
}

/// Extracts Table 2 #3 ② weekly App Service drift samples (`WEBSITE_RUN_FROM_PACKAGE`, SCM Basic Auth).
#[must_use]
pub fn extract_weekly_app_config_drift(arg_rows: &[Value]) -> Vec<AppServiceConfigDriftSample> {
    let mut out = Vec::with_capacity(arg_rows.len());
    for row in arg_rows {
        let resource_id = row
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if resource_id.is_empty() {
            continue;
        }
        let subscription_id = row
            .get("subscriptionId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let website_run_from_package = row
            .get("websiteRunFromPackage")
            .or_else(|| row.pointer("/properties/WEBSITE_RUN_FROM_PACKAGE"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let scm_basic_auth_enabled = row
            .get("scmBasicAuth")
            .or_else(|| row.pointer("/properties/scmBasicAuthEnabled"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        out.push(AppServiceConfigDriftSample {
            resource_id,
            subscription_id,
            website_run_from_package,
            scm_basic_auth_enabled,
        });
    }
    out
}

/// Security-boundary validation for Opt-in Read-Only Kudu SCM probe targets.
/// Enforces HTTPS `.scm.azurewebsites.net` host and rejects Basic Auth credentials.
pub fn validate_kudu_readonly_probe_target(
    scm_base_url: &str,
    auth_scheme: &str,
) -> Result<String, &'static str> {
    let trimmed = scm_base_url.trim().trim_end_matches('/');
    let lower = trimmed.to_ascii_lowercase();
    if !lower.starts_with("https://") {
        return Err("kudu_probe_requires_https");
    }
    let host_part = lower
        .trim_start_matches("https://")
        .split('/')
        .next()
        .unwrap_or("");
    if host_part.contains('@') {
        return Err("kudu_probe_forbids_embedded_credentials");
    }
    if !host_part.ends_with(".scm.azurewebsites.net") {
        return Err("kudu_probe_host_must_be_azure_scm_endpoint");
    }
    if !auth_scheme.trim().eq_ignore_ascii_case("bearer") {
        return Err("kudu_probe_requires_entra_bearer_auth_only");
    }
    Ok(trimmed.to_string())
}

/// Parses Kudu Read-Only metadata JSON responses (VFS listings, `/api/webjobs`, `/api/processes`)
/// into a `KuduArtifactProbeSnapshot`, diffing filenames against previously observed baselines.
/// Never ingests file bodies — strictly names/paths/metadata only.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn parse_kudu_readonly_probe_metadata(
    resource_id: &str,
    subscription_id: &str,
    timestamp_ms: i64,
    is_stopped: bool,
    prev_known_files: &BTreeSet<String>,
    prev_known_traces: &BTreeSet<String>,
    vfs_entries_json: &[Value],
    webjobs_json: &[Value],
    processes_json: &[Value],
    trace_entries_json: &[Value],
) -> KuduArtifactProbeSnapshot {
    let mut new_wwwroot_or_webjobs_files = Vec::new();
    for entry in vfs_entries_json {
        if let Some(name) = entry
            .get("path")
            .or_else(|| entry.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if !prev_known_files.contains(name) {
                new_wwwroot_or_webjobs_files.push(name.to_string());
            }
        }
    }

    let mut observed_webjobs = Vec::new();
    for job in webjobs_json {
        if let Some(name) = job
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            observed_webjobs.push(name.to_string());
        }
    }

    let mut running_processes = Vec::new();
    for proc_row in processes_json {
        if let Some(name) = proc_row
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            running_processes.push(name.to_string());
        }
    }

    let mut new_trace_files = Vec::new();
    for trace in trace_entries_json {
        if let Some(name) = trace
            .get("path")
            .or_else(|| trace.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if !prev_known_traces.contains(name) {
                new_trace_files.push(name.to_string());
            }
        }
    }

    KuduArtifactProbeSnapshot {
        resource_id: resource_id.to_string(),
        subscription_id: subscription_id.to_string(),
        timestamp_ms,
        is_stopped,
        new_wwwroot_or_webjobs_files,
        observed_webjobs,
        running_processes,
        new_trace_files,
    }
}
