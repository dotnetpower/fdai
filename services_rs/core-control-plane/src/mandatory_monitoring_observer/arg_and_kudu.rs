// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Periodic ARG / Read-Only ARM App-Settings / Opt-in Read-Only Kudu SCM Probe Builders.
//!
//! Strictly read-only (`execution_authority = false`):
//! - Canonical ARG KQL queries for periodic security drift (Table 2 #1, #2, #3)
//! - Deterministic generation-to-generation ARG snapshot diffing with Activity Log caller join
//! - Weekly `WEBSITE_RUN_FROM_PACKAGE != 1` (via Read-Only ARM `config/appsettings/list`, retaining
//!   ONLY the boolean match without storing any secret values) and `scm_basic_auth == true` inventory
//! - Opt-in Read-Only Kudu VFS / WebJobs / Process / Trace metadata parser supporting Linux & Windows
//!   (enforces HTTPS + Entra Bearer Token only; explicitly rejects Basic Auth and file bodies)
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use super::database_firewalls;
use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    periodic_and_extended_rules::InfraDriftKind, AppServiceConfigDriftSample, InfraDriftDelta,
    KuduArtifactProbeSnapshot,
};
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::Value;

/// ARG query for App Services & Deployment Slots (Table 2 #1, #2, #3).
/// Note: Azure Resource Graph strips `properties.siteConfig.appSettings` for security;
/// `WEBSITE_RUN_FROM_PACKAGE` MUST be queried separately via Read-Only ARM `config/appsettings/list`.
/// Likewise, SCM/FTP Basic Auth policies are NOT on `properties.siteConfig.{scm,ftp}BasicAuthEnabled`;
/// query `ARG_BASIC_AUTH_POLICIES_KQL` and join via `extract_basic_auth_map_from_arg_rows` (P5-01).
pub const ARG_WEB_SITES_AND_SLOTS_KQL: &str = "\
Resources \
| where type in~ ('microsoft.web/sites', 'microsoft.web/sites/slots') \
| project id, name, type, subscriptionId, location, \
    state = tostring(properties.state), \
    vnetRouteAll = tobool(properties.siteConfig.vnetRouteAllEnabled)";

/// ARG query for App Service & Deployment Slot SCM/FTP Basic Auth policies (Table 2 #2 ③, #3 ②).
/// In Azure ARM/ARG, Basic Auth policies live on child resources
/// `microsoft.web/sites/basicpublishingcredentialspolicies` and
/// `microsoft.web/sites/slots/basicpublishingcredentialspolicies` (`properties.allow`).
pub const ARG_BASIC_AUTH_POLICIES_KQL: &str = "\
Resources \
| where type in~ ( \
    'microsoft.web/sites/basicpublishingcredentialspolicies', \
    'microsoft.web/sites/slots/basicpublishingcredentialspolicies' \
  ) \
| extend channel = tolower(tostring(split(id, '/')[-1])) \
| where channel in ('scm', 'ftp') \
| project id, name, type, subscriptionId, channel, \
    parentSiteId = tolower(substring(id, 0, indexof(tolower(id), '/basicpublishingcredentialspolicies/'))), \
    allow = tobool(properties.allow)";

/// ARG query for VNet Subnets carrying `Microsoft.Web/serverFarms` delegation (Table 2 #2 ②).
pub const ARG_SUBNET_DELEGATIONS_KQL: &str = "\
Resources \
| where type =~ 'microsoft.network/virtualnetworks' \
| mv-expand subnet = properties.subnets \
| mv-expand delegation = subnet.properties.delegations \
| where tostring(delegation.properties.serviceName) =~ 'Microsoft.Web/serverFarms' \
| project vnetId = id, subscriptionId, subnetName = tostring(subnet.name), \
    serviceName = tostring(delegation.properties.serviceName)";

/// ARG query for NSG internet-open rules (Table 2 #2 ④). The firewall rules of databases are not in
/// Azure Resource Graph; see [`super::database_firewalls`].
pub const ARG_NSG_KQL: &str = "\
Resources \
| where type =~ 'microsoft.network/networksecuritygroups' \
| project id, type, subscriptionId, properties";

/// ARG query for Public IP Addresses (Table 2 #2 ⑤).
pub const ARG_PUBLIC_IPS_KQL: &str = "\
Resources \
| where type =~ 'microsoft.network/publicipaddresses' \
| project id, name, subscriptionId, location, ipAddress = tostring(properties.ipAddress)";

/// ARG query for PaaS data/AI services open to public networks (P1-5). Azure treats a missing
/// `publicNetworkAccess` as enabled.
pub const ARG_PAAS_PUBLIC_ACCESS_KQL: &str = "\
Resources \
| where type in~ ( \
    'microsoft.storage/storageaccounts', \
    'microsoft.keyvault/vaults', \
    'microsoft.cognitiveservices/accounts', \
    'microsoft.documentdb/databaseaccounts', \
    'microsoft.cache/redisenterprise', \
    'microsoft.sql/servers', \
    'microsoft.dbforpostgresql/flexibleservers', \
    'microsoft.dbformysql/flexibleservers', \
    'microsoft.containerregistry/registries', \
    'microsoft.servicebus/namespaces', \
    'microsoft.eventhub/namespaces' \
  ) \
| extend access = tolower(coalesce(tostring(properties.publicNetworkAccess), tostring(properties.network.publicNetworkAccess))) \
| where access == 'enabled' or (isempty(access) and tostring(properties.networkAcls.defaultAction) !~ 'Deny') \
| project id, type, subscriptionId, location";

/// Raised whenever the PaaS query finds more than before. Results of two generations are not compared,
/// otherwise every resource the old query overlooked would be reported as opened just now.
pub const PAAS_QUERY_GENERATION: u32 = 2;

/// Compact, deterministic ARG security snapshot used for generation-to-generation diffing
/// and long-stopped App Service tracking (`pq-01a` / `al-05` enrichment).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ArgSecuritySnapshot {
    pub subscription_id: String,
    pub slots: BTreeMap<String, String>,                          // resource_id -> slot_name
    pub stopped_app_ids: BTreeSet<String>,                        // lowercased resource IDs currently Stopped
    pub serverfarms_delegated_subnets: BTreeSet<String>,          // "<vnet_id>/subnets/<name>"
    pub webapp_scm_basic_auth: BTreeMap<String, bool>,            // resource_id -> allow
    pub webapp_ftp_basic_auth: BTreeMap<String, bool>,            // resource_id -> allow
    pub nsg_internet_allow_rules: BTreeMap<String, String>,       // "<nsg_id>/<rule>" -> source_prefix
    pub sql_open_firewall_rules: BTreeMap<String, (String, String)>, // rule_id -> (start, end)
    pub public_ip_ids: BTreeSet<String>,
    pub paas_public_access_resources: BTreeMap<String, String>,   // resource_id -> resource_type
    /// Generation of the query behind `paas_public_access_resources`; see [`PAAS_QUERY_GENERATION`].
    pub paas_query: u32,
    /// Which databases `sql_open_firewall_rules` covers; see [`super::database_firewalls::GENERATION`].
    pub firewall_query: u32,
    /// Database servers, in lower case, whose firewall was never read so far.
    pub unread_firewalls: BTreeSet<String>,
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

    // ④ Newly added NSG internet-allow or SQL/PG/MySQL open firewall rules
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
        if database_firewalls::was_known(prev, rule_id) && !prev.sql_open_firewall_rules.contains_key(rule_id) {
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

    // ⑥ Newly enabled PaaS publicNetworkAccess (P1-5)
    for (res_id, res_type) in &curr.paas_public_access_resources {
        if prev.paas_query == curr.paas_query && !prev.paas_public_access_resources.contains_key(res_id) {
            let (caller, caller_ip) = lookup_caller(res_id);
            deltas.push(InfraDriftDelta {
                resource_id: res_id.clone(),
                subscription_id: curr.subscription_id.clone(),
                timestamp_ms: now_ms,
                caller,
                caller_ip,
                kind: InfraDriftKind::PaasPublicAccessEnabled {
                    resource_type: res_type.clone(),
                },
            });
        }
    }

    deltas
}

/// Builds the Read-Only ARM `POST .../config/appsettings/list` URL for an App Service or slot (P0-2).
/// Validates the ARM resource ID strictly to prevent SSRF or path traversal.
pub fn build_arm_appsettings_list_url(resource_id: &str) -> Result<String, &'static str> {
    let trimmed = resource_id.trim();
    let lower = trimmed.to_ascii_lowercase();
    if !lower.starts_with("/subscriptions/")
        || !lower.contains("/providers/microsoft.web/sites/")
        || trimmed.contains("..")
        || trimmed.contains('?')
        || trimmed.contains('#')
        || trimmed.chars().any(char::is_whitespace)
    {
        return Err("invalid_app_service_arm_resource_id");
    }
    Ok(format!(
        "https://management.azure.com{}/config/appsettings/list?api-version=2023-12-01",
        trimmed.trim_end_matches('/')
    ))
}

/// Extracts ONLY the normalized `WEBSITE_RUN_FROM_PACKAGE` compliance flag (`"1"` vs `"0"` / `""`)
/// from an ARM `config/appsettings/list` JSON response and immediately discards all other app
/// setting keys and secret values (zero secret retention, P0-2).
/// Note: Ensure the FDAI Observer Managed Identity is allowlisted in `AL-03` (`allowed_key_callers`).
#[must_use]
pub fn extract_run_from_package_flag_from_arm_appsettings(arm_response: &Value) -> String {
    let props = arm_response
        .get("properties")
        .and_then(Value::as_object)
        .or_else(|| arm_response.as_object());
    let Some(map) = props else {
        return String::new();
    };
    for (k, v) in map {
        if k.eq_ignore_ascii_case("WEBSITE_RUN_FROM_PACKAGE") {
            let raw = v.as_str().unwrap_or("").trim();
            return if raw == "1" {
                String::from("1")
            } else if raw.is_empty() {
                String::new()
            } else {
                // Never echo external SAS URLs or secret-bearing values into audit logs.
                String::from("non_1_or_url")
            };
        }
    }
    String::new()
}

/// Extracts `(scm_allow_by_parent_id_lc, ftp_allow_by_parent_id_lc)` maps from ARG rows returned by
/// `ARG_BASIC_AUTH_POLICIES_KQL` (`basicPublishingCredentialsPolicies` child resources, P5-01).
#[must_use]
pub fn extract_basic_auth_map_from_arg_rows(
    policy_rows: &[Value],
) -> (BTreeMap<String, bool>, BTreeMap<String, bool>) {
    const MARKER: &str = "/basicpublishingcredentialspolicies/";
    let mut scm_map = BTreeMap::new();
    let mut ftp_map = BTreeMap::new();

    for row in policy_rows {
        let raw_id = row
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let id_lc = raw_id.trim_end_matches('/').to_ascii_lowercase();

        let parent_id_lc = row
            .get("parentSiteId")
            .and_then(Value::as_str)
            .map(|s| s.trim().trim_end_matches('/').to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                id_lc
                    .find(MARKER)
                    .map(|idx| id_lc[..idx].trim_end_matches('/').to_string())
                    .filter(|s| !s.is_empty())
            });
        let Some(parent_id) = parent_id_lc else {
            continue;
        };

        let channel = row
            .get("channel")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                id_lc
                    .rsplit('/')
                    .next()
                    .map(str::to_string)
                    .filter(|s| s == "scm" || s == "ftp")
            })
            .or_else(|| {
                row.get("name")
                    .and_then(Value::as_str)
                    .and_then(|s| s.trim().rsplit('/').next())
                    .map(str::to_ascii_lowercase)
            })
            .unwrap_or_default();

        let allow = row
            .get("allow")
            .or_else(|| row.pointer("/properties/allow"))
            .and_then(Value::as_bool)
            .unwrap_or(false);

        match channel.as_str() {
            "scm" => {
                scm_map.insert(parent_id, allow);
            }
            "ftp" => {
                ftp_map.insert(parent_id, allow);
            }
            _ => {}
        }
    }

    (scm_map, ftp_map)
}

/// Extracts Table 2 #3 ② weekly App Service drift samples (`WEBSITE_RUN_FROM_PACKAGE`, SCM Basic Auth).
/// Prefer `merge_weekly_app_config_drift_with_basic_auth` when child `basicPublishingCredentialsPolicies`
/// and ARM `appsettings/list` responses are collected.
#[must_use]
pub fn extract_weekly_app_config_drift(arg_rows: &[Value]) -> Vec<AppServiceConfigDriftSample> {
    merge_weekly_app_config_drift(arg_rows, &BTreeMap::new())
}

/// Merges ARG App Service rows with Read-Only ARM `appsettings/list` boolean flags
/// (`resource_id_lowercase -> "1" | "non_1_or_url" | ""`) for weekly `pq-03 ②` drift checks.
/// Prefer `merge_weekly_app_config_drift_with_basic_auth` to join child `basicPublishingCredentialsPolicies`.
#[must_use]
pub fn merge_weekly_app_config_drift(
    arg_rows: &[Value],
    arm_run_from_package_by_id_lc: &BTreeMap<String, String>,
) -> Vec<AppServiceConfigDriftSample> {
    merge_weekly_app_config_drift_with_basic_auth(
        arg_rows,
        arm_run_from_package_by_id_lc,
        &BTreeMap::new(),
    )
}

/// Merges ARG App Service/Slot rows with Read-Only ARM `appsettings/list` boolean flags AND
/// child `basicPublishingCredentialsPolicies/scm` (`properties.allow`) results (P5-01).
#[must_use]
pub fn merge_weekly_app_config_drift_with_basic_auth(
    arg_rows: &[Value],
    arm_run_from_package_by_id_lc: &BTreeMap<String, String>,
    scm_basic_auth_by_id_lc: &BTreeMap<String, bool>,
) -> Vec<AppServiceConfigDriftSample> {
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
        let key_lc = resource_id.trim_end_matches('/').to_ascii_lowercase();
        let website_run_from_package = arm_run_from_package_by_id_lc
            .get(&key_lc)
            .cloned()
            .unwrap_or_else(|| {
                row.get("websiteRunFromPackage")
                    .or_else(|| row.pointer("/properties/WEBSITE_RUN_FROM_PACKAGE"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string()
            });
        let scm_basic_auth_enabled = scm_basic_auth_by_id_lc
            .get(&key_lc)
            .copied()
            .unwrap_or_else(|| {
                row.get("scmBasicAuth")
                    .or_else(|| row.pointer("/properties/scmBasicAuthEnabled"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            });
        out.push(AppServiceConfigDriftSample {
            resource_id,
            subscription_id,
            website_run_from_package,
            scm_basic_auth_enabled,
        });
    }
    out
}

/// OS-aware Kudu Read-Only VFS paths for Linux vs Windows App Service plans (P2-5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KuduProbePaths {
    pub wwwroot_vfs_path: &'static str,
    pub webjobs_vfs_path: &'static str,
    pub trace_logs_vfs_path: &'static str,
}

impl KuduProbePaths {
    #[must_use]
    pub const fn for_os(is_linux: bool) -> Self {
        if is_linux {
            Self {
                wwwroot_vfs_path: "/api/vfs/home/site/wwwroot/",
                webjobs_vfs_path: "/api/vfs/home/site/wwwroot/App_Data/jobs/",
                trace_logs_vfs_path: "/api/vfs/home/LogFiles/",
            }
        } else {
            Self {
                wwwroot_vfs_path: "/api/vfs/site/wwwroot/",
                webjobs_vfs_path: "/api/vfs/site/wwwroot/App_Data/jobs/",
                trace_logs_vfs_path: "/api/vfs/LogFiles/",
            }
        }
    }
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
