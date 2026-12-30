// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Open-World 5-Second ARG Delta Tier-1 Risk Screener & Tier-2 Parallel Multi-Service
//! Azure Monitor Metrics + Activity Log `caller` Correlator.
//!
//! Removes the static 15-type whitelist bottleneck by screening EVERY `Create`/`Update`/`Delete`
//! record from `ARG_RESOURCE_CHANGES_DELTA_KQL` in O(N) pure Rust (zero extra API calls in Tier-1),
//! then dispatching bounded priority targets via `tokio::task::JoinSet` round-robin across up to
//! 20 Hub UAMIs with strict partial-failure isolation and SSRF protection.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::subscription_security::{ActivitySignalKind, SecurityActivitySignal};
use fdai_http_runtime::serde_json::Value;


pub const DEFAULT_MAX_TIER2_FANOUT_TARGETS: usize = 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenWorldDeltaRecord {
    pub subscription_id: String,
    pub resource_id: String,
    pub resource_type: String,
    pub change_type: String,
    pub change_timestamp_iso: String,
    pub correlation_id: String,
    pub changed_by: String,
    pub location: String,
    pub sku_name: String,
    pub sku_capacity: u64,
    pub estimated_hourly_cost_cents: u64,
    pub has_marketplace_plan: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorFanoutTarget {
    pub resource_id: String,
    pub resource_type: String,
    pub actor_id: String,
    pub priority_score: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenWorldScreeningResult {
    pub records: Vec<OpenWorldDeltaRecord>,
    pub signals: Vec<SecurityActivitySignal>,
    pub priority_targets: Vec<MonitorFanoutTarget>,
    pub skip_token: Option<String>,
}

/// Deterministic conservative hourly cost estimator (in USD cents/hour) for high-cost Azure SKUs,
/// PTU deployments, GPU VMs, AKS nodepool bursts, Cosmos RU/s, Ultra Disks, and Marketplace SaaS.
#[must_use]
pub fn estimate_hourly_cost_cents(
    resource_type: &str,
    sku_name: &str,
    capacity: u64,
    has_marketplace_plan: bool,
) -> u64 {
    let rtype = resource_type.trim().to_ascii_lowercase();
    let sku = sku_name.trim().to_ascii_lowercase();
    let eff_cap = capacity.max(1);

    if has_marketplace_plan || rtype == "microsoft.saas/resources" {
        return 60_000_u64.saturating_mul(eff_cap.min(100));
    }
    if sku.contains("provisionedmanaged") || (rtype.contains("cognitiveservices") && sku.contains("ptu")) {
        // AOAI PTU: ~$2/hr per PTU -> 200 cents/PTU/hr
        return 200_u64.saturating_mul(eff_cap);
    }
    if rtype == "microsoft.cognitiveservices/accounts/deployments" && capacity >= 1_000 {
        // High-capacity GlobalStandard/Standard TPM deployments (e.g. >= 5,000 capacity = >= 5M TPM)
        // carry severe hourly peak-spend exposure when abused for quota-splitting / LLMjacking.
        return 8_u64.saturating_mul(capacity);
    }
    if sku.contains("gb200") || sku.contains("b200") {
        return 160_000_u64.saturating_mul(eff_cap);
    }
    if sku.contains("h200") || sku.contains("h100") || sku.contains("mi300") || sku.contains("nd96") {
        return 98_000_u64.saturating_mul(eff_cap);
    }
    if sku.contains("consumption-gpu") || sku.contains("dedicated-gpu") {
        return 45_000_u64.saturating_mul(eff_cap);
    }
    if sku.contains("a100") || sku.contains("standard_nd") || sku.contains("standard_nc") {
        return 32_000_u64.saturating_mul(eff_cap);
    }
    if sku.contains("standard_nv") {
        return 15_000_u64.saturating_mul(eff_cap);
    }
    if rtype.contains("managedclusters/agentpools") || rtype.contains("virtualmachinescalesets") {
        if capacity >= 20 {
            return 2_500_u64.saturating_mul(capacity);
        }
    }
    if rtype.contains("documentdb/databaseaccounts") && capacity >= 20_000 {
        // Cosmos DB RU/s: ~$0.008/hr per 100 RU/s -> ~0.8 cents per 100 RU/s
        return (capacity / 100).saturating_mul(1).saturating_mul(100);
    }
    if sku.contains("ultrassd_lrs") {
        return 35_000_u64.saturating_mul(eff_cap);
    }
    if rtype == "microsoft.network/natgateways" {
        return 5_000;
    }
    0
}

fn extract_str_from_changes(changes: Option<&Value>, keys: &[&str]) -> String {
    let Some(obj) = changes.and_then(Value::as_object) else {
        return String::new();
    };
    for (k, v) in obj {
        let kl = k.to_ascii_lowercase();
        if keys.iter().any(|needle| kl.contains(needle)) {
            if let Some(s) = v.get("newValue").and_then(Value::as_str).or_else(|| v.as_str()) {
                let t = s.trim();
                if !t.is_empty() {
                    return String::from(t);
                }
            }
            // Also inspect array/object diffs (e.g. AKS `agentPoolProfiles`, Container Apps `workloadProfiles`)
            if let Some(nv) = v.get("newValue") {
                if let Some(found) = extract_nested_str_by_keys(nv, keys) {
                    return found;
                }
            }
        }
    }
    String::new()
}

fn extract_nested_str_by_keys(val: &Value, keys: &[&str]) -> Option<String> {
    match val {
        Value::Object(map) => {
            for (k, v) in map {
                let kl = k.to_ascii_lowercase();
                if keys.iter().any(|needle| kl.contains(needle)) {
                    if let Some(s) = v.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                        return Some(s.to_string());
                    }
                }
                if let Some(found) = extract_nested_str_by_keys(v, keys) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(arr) => {
            for item in arr {
                if let Some(found) = extract_nested_str_by_keys(item, keys) {
                    return Some(found);
                }
            }
            None
        }
        _ => None,
    }
}

fn extract_prev_u64_from_changes(changes: Option<&Value>, keys: &[&str]) -> Option<u64> {
    let obj = changes.and_then(Value::as_object)?;
    for (k, v) in obj {
        let kl = k.to_ascii_lowercase();
        if keys.iter().any(|needle| kl.contains(needle)) {
            if let Some(n) = v
                .get("previousValue")
                .and_then(Value::as_u64)
                .or_else(|| {
                    v.get("previousValue")
                        .and_then(Value::as_str)
                        .and_then(|s| s.trim().parse::<u64>().ok())
                })
            {
                return Some(n);
            }
        }
    }
    None
}

fn extract_prev_str_from_changes(changes: Option<&Value>, keys: &[&str]) -> String {
    let Some(obj) = changes.and_then(Value::as_object) else {
        return String::new();
    };
    for (k, v) in obj {
        let kl = k.to_ascii_lowercase();
        if keys.iter().any(|needle| kl.contains(needle)) {
            if let Some(s) = v.get("previousValue").and_then(Value::as_str) {
                let t = s.trim();
                if !t.is_empty() {
                    return String::from(t);
                }
            }
        }
    }
    String::new()
}

fn extract_ai_parent_account_arm_id(resource_id: &str) -> Option<String> {
    let lower = resource_id.to_ascii_lowercase();
    let needle = "/deployments/";
    let idx = lower.find(needle)?;
    Some(resource_id[..idx].to_string())
}

/// Extracts the parent CognitiveServices account name from either an account or deployment ARM ID.
fn extract_ai_parent_account_name(resource_id: &str) -> Option<String> {
    let parts: Vec<&str> = resource_id.split('/').collect();
    for i in 0..parts.len().saturating_sub(2) {
        if parts[i].eq_ignore_ascii_case("microsoft.cognitiveservices")
            && parts[i + 1].eq_ignore_ascii_case("accounts")
        {
            let acct = parts[i + 2].trim();
            if !acct.is_empty() {
                return Some(acct.to_ascii_lowercase());
            }
        }
    }
    None
}

/// Generic entropy heuristic detecting script-generated random alphanumeric/hex segments
/// (e.g., hyphen-separated >= 6-char mixed alpha+digit tokens) without hardcoding any prefixes.
fn has_automated_random_segment(name: &str) -> bool {
    name.split('-').any(|seg| {
        let s = seg.trim();
        if s.len() < 6 {
            return false;
        }
        let has_alpha = s.bytes().any(|b| b.is_ascii_alphabetic());
        let has_digit = s.bytes().any(|b| b.is_ascii_digit());
        let all_alnum = s.bytes().all(|b| b.is_ascii_alphanumeric());
        all_alnum && has_alpha && has_digit
    })
}

fn extract_u64_from_changes(changes: Option<&Value>, keys: &[&str]) -> u64 {
    let Some(obj) = changes.and_then(Value::as_object) else {
        return 0;
    };
    for (k, v) in obj {
        let kl = k.to_ascii_lowercase();
        if keys.iter().any(|needle| kl.contains(needle)) {
            if let Some(n) = v
                .get("newValue")
                .and_then(Value::as_u64)
                .or_else(|| v.as_u64())
                .or_else(|| {
                    v.get("newValue")
                        .and_then(Value::as_str)
                        .and_then(|s| s.trim().parse::<u64>().ok())
                })
            {
                return n;
            }
        }
    }
    0
}

/// Identifies GPU VM SKUs, serverless/dedicated GPU pools, and ML/Batch GPU computes across Azure
/// using FDAI's canonical unified domain-core GPU classifier.
#[must_use]
pub fn is_gpu_sku_or_pool(resource_type: &str, sku_name: &str, changes_text: &str) -> bool {
    fdai_domain_core::subscription_security_shield::is_azure_gpu_sku_or_workload(
        resource_type,
        sku_name,
        changes_text,
    )
}

/// Infers lowercase ARM resource type (`microsoft.<provider>/<type>`) from a canonical ARM resource ID.
#[must_use]
pub fn infer_resource_type_from_arm_id(resource_id: &str) -> Option<String> {
    let parts: Vec<&str> = resource_id.trim().split('/').collect();
    let idx = parts.iter().position(|p| p.eq_ignore_ascii_case("providers"))?;
    let provider = parts.get(idx + 1)?.trim();
    let kind1 = parts.get(idx + 2)?.trim();
    if provider.is_empty() || kind1.is_empty() {
        return None;
    }
    if let Some(sub_kind) = parts.get(idx + 4).map(|s| s.trim()).filter(|s| !s.is_empty()) {
        return Some(format!(
            "{}/{}/{}",
            provider.to_ascii_lowercase(),
            kind1.to_ascii_lowercase(),
            sub_kind.to_ascii_lowercase()
        ));
    }
    Some(format!(
        "{}/{}",
        provider.to_ascii_lowercase(),
        kind1.to_ascii_lowercase()
    ))
}

/// Maps any Azure resource type to its read-only Azure Monitor Metrics specification
/// (`(url_encoded_metricnames, aggregation)`) for Tier-2 Data-Plane consumption surge probing.
#[must_use]
pub fn metrics_spec_for_resource_type(resource_type: &str) -> Option<(&'static str, &'static str)> {
    let low = resource_type.trim().to_ascii_lowercase();
    if low == "microsoft.cognitiveservices/accounts" {
        Some((
            "ProcessedPromptTokens,GeneratedTokens,AzureOpenAIRequests,TotalCalls",
            "Total",
        ))
    } else if low == "microsoft.compute/virtualmachines"
        || low == "microsoft.compute/virtualmachinescalesets"
    {
        Some(("Percentage%20CPU,Network%20Out%20Total", "Average"))
    } else if low == "microsoft.containerservice/managedclusters"
        || low == "microsoft.containerservice/managedclusters/agentpools"
    {
        Some(("node_cpu_usage_percentage,kube_node_status_allocatable_cpu_cores", "Average"))
    } else if low == "microsoft.machinelearningservices/workspaces/computes"
        || low == "microsoft.batch/batchaccounts/pools"
    {
        Some(("GpuUtilization,CpuUtilization", "Average"))
    } else if low == "microsoft.app/containerapps" {
        Some(("UsageNanoCores,WorkingSetBytes,Requests", "Average"))
    } else if low == "microsoft.documentdb/databaseaccounts" {
        Some(("NormalizedRUConsumption,TotalRequestUnits", "Maximum"))
    } else if low == "microsoft.operationalinsights/workspaces" {
        Some(("IngestedDataVolume", "Total"))
    } else if low == "microsoft.network/natgateways" {
        Some(("ByteCount,SNATConnectionCount", "Total"))
    } else if low == "microsoft.logic/workflows" {
        Some(("RunsStarted,BillableActionExecutions", "Total"))
    } else if low == "microsoft.web/sites" {
        Some(("FunctionExecutionCount,Requests", "Total"))
    } else if low == "microsoft.storage/storageaccounts" {
        Some(("Egress,Transactions", "Total"))
    } else {
        None
    }
}

/// Secondary non-fatal AMA/DCGM GPU utilization metric probe specification for compute/GPU planes
/// so pure-CUDA cryptojacking or unauthorized inference with low host CPU is still detected.
#[must_use]
pub fn gpu_dcgm_metrics_spec_for_resource_type(
    resource_type: &str,
) -> Option<(&'static str, &'static str, &'static str)> {
    let low = resource_type.trim().to_ascii_lowercase();
    if low == "microsoft.compute/virtualmachines"
        || low == "microsoft.compute/virtualmachinescalesets"
    {
        Some(("GPUUtilization,DCGM_FI_DEV_GPU_UTIL", "Average", "Insights.VM%2Fgpu"))
    } else if low == "microsoft.containerservice/managedclusters"
        || low == "microsoft.containerservice/managedclusters/agentpools"
    {
        Some(("DCGM_FI_DEV_GPU_UTIL,gpu_utilization_percentage", "Average", "Insights.Container%2Fnodes"))
    } else if low == "microsoft.app/containerapps" {
        Some(("GpuUtilization,GpuMemoryUtilization", "Average", "Microsoft.App%2FcontainerApps"))
    } else {
        None
    }
}

/// Pure-Rust O(N) Tier-1 Open-World screener over `ARG_RESOURCE_CHANGES_DELTA_KQL` rows.
/// Evaluates EVERY Azure resource type across `Create`, `Update`, and `Delete` with zero whitelist.
#[must_use]
pub fn screen_open_world_arg_deltas(
    payload: &Value,
    default_actor: &str,
    allowed_regions: &[String],
    observed_ts_ms: i64,
    max_tier2_targets: usize,
) -> OpenWorldScreeningResult {
    let skip_token = payload
        .get("$skipToken")
        .and_then(Value::as_str)
        .map(String::from);
    let rows = payload
        .get("data")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let allowed_set: BTreeSet<String> = allowed_regions
        .iter()
        .map(|r| r.trim().to_ascii_lowercase())
        .filter(|r| !r.is_empty())
        .collect();

    let mut records = Vec::with_capacity(rows.len());
    let mut signals = Vec::new();
    let mut target_map: BTreeMap<String, MonitorFanoutTarget> = BTreeMap::new();
    let mut ai_batch_accounts: BTreeSet<String> = BTreeSet::new();
    let mut ai_batch_deployments: usize = 0;
    let mut ai_batch_total_capacity: u64 = 0;
    let mut ai_batch_random_named: usize = 0;
    let mut ai_batch_first_actor = String::from(default_actor);
    let mut ai_batch_first_target = String::new();

    for (idx, row) in rows.iter().enumerate() {
        let rid = row.get("targetId").and_then(Value::as_str).unwrap_or("").trim();
        let rtype = row
            .get("targetType")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let ctype = row.get("changeType").and_then(Value::as_str).unwrap_or("").trim();
        let sub = row
            .get("subscriptionId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let cts = row.get("changeTime").and_then(Value::as_str).unwrap_or("").trim();
        if rid.is_empty() || rtype.is_empty() {
            continue;
        }

        let correlation_id = row
            .get("correlationId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let changed_by = row
            .get("changedBy")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(default_actor);
        let changes = row.get("changes");

        let location = row
            .get("location")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| extract_str_from_changes(changes, &["location"]));
        let sku_name = row
            .get("sku")
            .and_then(|s| s.get("name").and_then(Value::as_str).or_else(|| s.as_str()))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| {
                extract_str_from_changes(
                    changes,
                    &[
                        "sku.name",
                        "vmsize",
                        "tier",
                        "workloadprofiletype",
                        "workloadprofilename",
                        "agentpoolprofiles",
                        "workloadprofiles",
                    ],
                )
            });
        let prev_sku_name = extract_prev_str_from_changes(changes, &["sku.name", "vmsize", "tier"]);
        let sku_capacity = row
            .get("sku")
            .and_then(|s| s.get("capacity").and_then(Value::as_u64))
            .unwrap_or_else(|| {
                extract_u64_from_changes(
                    changes,
                    &["sku.capacity", "maxcount", "count", "throughput", "maxthroughput"],
                )
            });
        let prev_sku_capacity = extract_prev_u64_from_changes(
            changes,
            &["sku.capacity", "maxcount", "count", "throughput", "maxthroughput"],
        );
        let has_plan = row.get("plan").is_some_and(|p| !p.is_null())
            || rtype == "microsoft.saas/resources"
            || !extract_str_from_changes(changes, &["plan.name", "plan.product"]).is_empty();
        let est_cost = estimate_hourly_cost_cents(&rtype, &sku_name, sku_capacity, has_plan);
        let changes_text = changes
            .map(|c| c.to_string().to_ascii_lowercase())
            .unwrap_or_default();

        let is_create = ctype.eq_ignore_ascii_case("Create");
        let is_update = ctype.eq_ignore_ascii_case("Update");
        let is_delete = ctype.eq_ignore_ascii_case("Delete");

        let mut priority: u16 = 0;

        // 1. Delete of guardrails, locks, diagnostic settings, Defender, or Private Endpoints (INV-10)
        if is_delete
            && (rtype.contains("authorization/locks")
                || rtype.contains("authorization/policyassignments")
                || rtype.contains("insights/diagnosticsettings")
                || rtype.contains("security/pricings")
                || rtype.contains("network/privateendpoints"))
        {
            signals.push(SecurityActivitySignal {
                signal_id: format!("ow-del-{idx}-{observed_ts_ms}"),
                event_time_ms: observed_ts_ms,
                actor_id: String::from(changed_by),
                target_node_id: String::from(rid),
                kind: ActivitySignalKind::GuardrailOrResourceDeleted,
                anomaly_score_x100: 490,
                detail: format!("ARG 5s delta detected guardrail Delete `{rtype}` on `{rid}` (corr={correlation_id})"),
            });
            priority = priority.max(95);
        }

        // 2. Policy Exemptions / DoNotEnforce bypass & Quota increase requests (INV-10)
        if (is_create || is_update)
            && (rtype.contains("authorization/policyexemptions")
                || (rtype.contains("authorization/policyassignments")
                    && changes_text.contains("donotenforce")))
        {
            signals.push(SecurityActivitySignal {
                signal_id: format!("ow-exemp-{idx}-{observed_ts_ms}"),
                event_time_ms: observed_ts_ms,
                actor_id: String::from(changed_by),
                target_node_id: String::from(rid),
                kind: ActivitySignalKind::PolicyExemptionOrBypassRegistered,
                anomaly_score_x100: 485,
                detail: format!("ARG 5s delta detected policy bypass `{rtype}` on `{rid}` (corr={correlation_id})"),
            });
            priority = priority.max(95);
        }
        if (is_create || is_update)
            && (rtype.contains("microsoft.quota/quotas")
                || rtype.contains("microsoft.support/supporttickets"))
        {
            signals.push(SecurityActivitySignal {
                signal_id: format!("ow-quota-{idx}-{observed_ts_ms}"),
                event_time_ms: observed_ts_ms,
                actor_id: String::from(changed_by),
                target_node_id: String::from(rid),
                kind: ActivitySignalKind::QuotaIncreaseRequested,
                anomaly_score_x100: 430,
                detail: format!("ARG 5s delta detected quota request `{rtype}` on `{rid}` (corr={correlation_id})"),
            });
            priority = priority.max(85);
        }

        // 3. Stealth Persistence: Custom Role, Runbook/Hybrid Worker, Cross-Tenant Peering, FIC, Slots (INV-09)
        if (is_create || is_update)
            && (rtype.contains("authorization/roledefinitions")
                || rtype.contains("automationaccounts/runbooks")
                || rtype.contains("hybridrunbookworkergroups")
                || rtype.contains("virtualnetworkpeerings")
                || rtype.contains("privateendpointconnections")
                || rtype.contains("federatedidentitycredentials")
                || rtype.contains("microsoft.web/sites/slots")
                || rtype.contains("codesigning/codesigningaccounts")
                || rtype.contains("purview/accounts")
                || rtype.contains("awsconnector/s3bucketpolicies")
                || rtype.contains("hybridconnectivity/publiccloudconnectors")
                || rtype.contains("webapplicationfirewallpolicies")
                || rtype.contains("azurearcdata/sqlserverinstances"))
        {
            signals.push(SecurityActivitySignal {
                signal_id: format!("ow-stealth-{idx}-{observed_ts_ms}"),
                event_time_ms: observed_ts_ms,
                actor_id: String::from(changed_by),
                target_node_id: String::from(rid),
                kind: ActivitySignalKind::StealthPersistenceMutated,
                anomaly_score_x100: 460,
                detail: format!("ARG 5s delta detected stealth persistence `{rtype}` on `{rid}` (corr={correlation_id})"),
            });
            priority = priority.max(90);
        }

        // 4. Rare Region Deployment (T1535 -> INV-09)
        if (is_create || is_update)
            && !allowed_set.is_empty()
            && !location.is_empty()
            && !allowed_set.contains(&location.to_ascii_lowercase())
        {
            signals.push(SecurityActivitySignal {
                signal_id: format!("ow-region-{idx}-{observed_ts_ms}"),
                event_time_ms: observed_ts_ms,
                actor_id: String::from(changed_by),
                target_node_id: String::from(rid),
                kind: ActivitySignalKind::RareRegionDeployment,
                anomaly_score_x100: 440,
                detail: format!("ARG 5s delta detected rare region `{location}` for `{rtype}` on `{rid}` (corr={correlation_id})"),
            });
            priority = priority.max(88);
        }

        // 5. Shadow-AI AOAI Create & Update (TPM/PTU spikes, SKU tier upgrades, auth/network weakening, RAI/Defender)
        let is_aoai_deployment = rtype == "microsoft.cognitiveservices/accounts/deployments";
        let is_aoai_account = rtype == "microsoft.cognitiveservices/accounts";
        let is_aoai_guardrail = rtype.contains("cognitiveservices/accounts/raipolicies")
            || rtype.contains("cognitiveservices/accounts/raiblocklists")
            || rtype.contains("cognitiveservices/accounts/defenderforaisettings");

        if (is_create || is_update) && is_aoai_deployment {
            let cap_increased = prev_sku_capacity.is_some_and(|prev| sku_capacity > prev)
                || (is_update && sku_capacity >= 250);
            let sku_upgraded = is_update
                && !sku_name.is_empty()
                && !sku_name.eq_ignore_ascii_case(&prev_sku_name)
                && (sku_name.to_ascii_lowercase().contains("global")
                    || sku_name.to_ascii_lowercase().contains("provisioned"));
            if is_create || cap_increased || sku_upgraded {
                ai_batch_deployments += 1;
                ai_batch_total_capacity = ai_batch_total_capacity.saturating_add(sku_capacity);
                if let Some(acct) = extract_ai_parent_account_name(rid) {
                    if has_automated_random_segment(&acct) {
                        ai_batch_random_named += 1;
                    }
                    ai_batch_accounts.insert(acct);
                }
                if let Some(dep_name) = rid.rsplit('/').next() {
                    if has_automated_random_segment(dep_name) {
                        ai_batch_random_named += 1;
                    }
                }
                if ai_batch_first_target.is_empty() {
                    ai_batch_first_target = String::from(rid);
                    ai_batch_first_actor = String::from(changed_by);
                }
                signals.push(SecurityActivitySignal {
                    signal_id: format!("arg-delta-dep-{idx}-{observed_ts_ms}"),
                    event_time_ms: observed_ts_ms,
                    actor_id: String::from(changed_by),
                    target_node_id: String::from(rid),
                    kind: ActivitySignalKind::UnauthorizedModelDeploymentBurst,
                    anomaly_score_x100: if sku_capacity >= 1_000 || sku_upgraded { 490 } else { 445 },
                    detail: format!(
                        "ARG 5s delta detected AOAI deployment {ctype} `{rid}` (sku=`{prev_sku_name}`->`{sku_name}`, cap={:?}->{sku_capacity}, corr={correlation_id})",
                        prev_sku_capacity
                    ),
                });
                priority = priority.max(97);
                // Map deployment delta to parent AOAI account for Tier-2 Monitor token-spike probing
                if let Some(parent_acct_id) = extract_ai_parent_account_arm_id(rid) {
                    target_map
                        .entry(parent_acct_id.to_ascii_lowercase())
                        .and_modify(|e| {
                            if 97 > e.priority_score {
                                e.priority_score = 97;
                            }
                        })
                        .or_insert_with(|| MonitorFanoutTarget {
                            resource_id: parent_acct_id,
                            resource_type: String::from("microsoft.cognitiveservices/accounts"),
                            actor_id: String::from(changed_by),
                            priority_score: 97,
                        });
                }
            }
        } else if is_create && is_aoai_account {
            if let Some(acct) = extract_ai_parent_account_name(rid) {
                if has_automated_random_segment(&acct) {
                    ai_batch_random_named += 1;
                }
                ai_batch_accounts.insert(acct);
            }
            if ai_batch_first_target.is_empty() {
                ai_batch_first_target = String::from(rid);
                ai_batch_first_actor = String::from(changed_by);
            }
            signals.push(SecurityActivitySignal {
                signal_id: format!("arg-delta-aoai-{idx}-{observed_ts_ms}"),
                event_time_ms: observed_ts_ms,
                actor_id: String::from(changed_by),
                target_node_id: String::from(rid),
                kind: ActivitySignalKind::UnapprovedAiResourceCreated,
                anomaly_score_x100: 430,
                detail: format!("ARG 5s delta detected new AOAI account `{rid}` (corr={correlation_id})"),
            });
            priority = priority.max(95);
        } else if is_update && is_aoai_account {
            let local_auth_re_enabled = changes_text.contains("disablelocalauth")
                && changes_text.contains("\"newvalue\":false");
            let public_access_enabled = changes_text.contains("publicnetworkaccess")
                && changes_text.contains("enabled");
            let net_acl_opened = changes_text.contains("networkacls")
                && changes_text.contains("defaultaction")
                && changes_text.contains("allow");
            if local_auth_re_enabled || public_access_enabled || net_acl_opened {
                signals.push(SecurityActivitySignal {
                    signal_id: format!("arg-delta-aoai-expose-{idx}-{observed_ts_ms}"),
                    event_time_ms: observed_ts_ms,
                    actor_id: String::from(changed_by),
                    target_node_id: String::from(rid),
                    kind: ActivitySignalKind::PublicAccessEnabled,
                    anomaly_score_x100: 515,
                    detail: format!(
                        "ARG 5s delta detected AOAI account security weakening `{rid}` (local_auth_re_enabled={local_auth_re_enabled}, public_enabled={public_access_enabled}, net_acl_allow={net_acl_opened}, corr={correlation_id})"
                    ),
                });
                priority = priority.max(96);
            }
        } else if (is_create || is_update || is_delete) && is_aoai_guardrail {
            signals.push(SecurityActivitySignal {
                signal_id: format!("arg-delta-aoai-guardrail-{idx}-{observed_ts_ms}"),
                event_time_ms: observed_ts_ms,
                actor_id: String::from(changed_by),
                target_node_id: String::from(rid),
                kind: ActivitySignalKind::PolicyAssignmentDeleted,
                anomaly_score_x100: 525,
                detail: format!("ARG 5s delta detected AOAI RAI/Defender guardrail {ctype} `{rtype}` on `{rid}` (corr={correlation_id})"),
            });
            priority = priority.max(97);
        }

        let gpu_resource = is_gpu_sku_or_pool(&rtype, &sku_name, &changes_text);
        let gpu_resized_from_cpu = is_update
            && gpu_resource
            && !prev_sku_name.is_empty()
            && !is_gpu_sku_or_pool(&rtype, &prev_sku_name, "");
        let capacity_cost_bomb = (rtype.contains("documentdb/databaseaccounts") && sku_capacity >= 20_000)
            || ((rtype.contains("managedclusters/agentpools")
                || rtype.contains("virtualmachinescalesets"))
                && sku_capacity >= 20)
            || gpu_resource;
        if (is_create || is_update) && (est_cost >= 25_000 || has_plan || capacity_cost_bomb) {
            signals.push(SecurityActivitySignal {
                signal_id: format!("ow-cost-{idx}-{observed_ts_ms}"),
                event_time_ms: observed_ts_ms,
                actor_id: String::from(changed_by),
                target_node_id: String::from(rid),
                kind: ActivitySignalKind::HighCostResourceProvisioned,
                anomaly_score_x100: if est_cost >= 100_000 || gpu_resized_from_cpu || gpu_resource || capacity_cost_bomb {
                    520
                } else {
                    425
                },
                detail: format!(
                    "ARG 5s delta detected high-cost {ctype} `{rtype}` sku=`{prev_sku_name}`->`{sku_name}` cap={:?}->{sku_capacity} est_hourly_cents={est_cost} gpu={gpu_resource} gpu_resize={gpu_resized_from_cpu} (corr={correlation_id})",
                    prev_sku_capacity
                ),
            });
            priority = priority.max(97);
        }

        // 6. Enqueue Tier-2 Monitor Metrics target if resource type supports consumption metrics
        if !is_delete && metrics_spec_for_resource_type(&rtype).is_some() {
            let eff_prio = priority.max(60);
            target_map
                .entry(rid.to_ascii_lowercase())
                .and_modify(|e| {
                    if eff_prio > e.priority_score {
                        e.priority_score = eff_prio;
                    }
                })
                .or_insert_with(|| MonitorFanoutTarget {
                    resource_id: String::from(rid),
                    resource_type: rtype.clone(),
                    actor_id: String::from(changed_by),
                    priority_score: eff_prio,
                });
        }

        records.push(OpenWorldDeltaRecord {
            subscription_id: String::from(sub),
            resource_id: String::from(rid),
            resource_type: rtype,
            change_type: String::from(ctype),
            change_timestamp_iso: String::from(cts),
            correlation_id: String::from(correlation_id),
            changed_by: String::from(changed_by),
            location,
            sku_name,
            sku_capacity,
            estimated_hourly_cost_cents: est_cost,
            has_marketplace_plan: has_plan,
        });
    }

    // Batch-level Account-Sprawl / Quota-Splitting detection across multiple distinct AI accounts
    if ai_batch_accounts.len() >= 3
        || ai_batch_total_capacity >= 10_000
        || (ai_batch_random_named >= 3 && (ai_batch_accounts.len() >= 2 || ai_batch_deployments >= 3))
    {
        signals.push(SecurityActivitySignal {
            signal_id: format!("ow-sprawl-{observed_ts_ms}"),
            event_time_ms: observed_ts_ms,
            actor_id: ai_batch_first_actor,
            target_node_id: ai_batch_first_target,
            kind: ActivitySignalKind::OffHoursMassProvisioningBurst,
            anomaly_score_x100: 495,
            detail: format!(
                "ARG 5s delta detected AI account-sprawl/quota-splitting burst: distinct_accounts={}, deployments={}, aggregate_capacity={}, automated_random_segments={}",
                ai_batch_accounts.len(),
                ai_batch_deployments,
                ai_batch_total_capacity,
                ai_batch_random_named
            ),
        });
    }
    signals.extend(super::extract_ransomware_and_polymorphic_delta_signals(payload, default_actor, observed_ts_ms));
    let mut priority_targets: Vec<MonitorFanoutTarget> = target_map.into_values().collect();
    priority_targets.sort_by(|a, b| {
        b.priority_score
            .cmp(&a.priority_score)
            .then_with(|| a.resource_id.cmp(&b.resource_id))
    });
    let cap = max_tier2_targets.clamp(1, 64);
    priority_targets.truncate(cap);

    OpenWorldScreeningResult {
        records,
        signals,
        priority_targets,
        skip_token,
    }
}

/// Correlates ARG delta signals with ARM Activity Log events to replace fallback actors with
/// exact authenticated `caller` identities (matched via `correlationId` or target resource ID).
pub fn correlate_activity_log_callers(
    signals: &mut [SecurityActivitySignal],
    activity_rows: &[Value],
) -> usize {
    let mut by_corr: BTreeMap<String, String> = BTreeMap::new();
    let mut by_target: BTreeMap<String, String> = BTreeMap::new();
    for row in activity_rows {
        let caller = row
            .get("caller")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if caller.is_empty() {
            continue;
        }
        if let Some(corr) = row
            .get("correlationId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            by_corr.insert(corr.to_ascii_lowercase(), String::from(caller));
        }
        if let Some(res_id) = row
            .get("resourceId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            by_target.insert(res_id.to_ascii_lowercase(), String::from(caller));
        }
    }

    let mut updated = 0_usize;
    for sig in signals.iter_mut() {
        let corr_match = sig
            .detail
            .split("corr=")
            .nth(1)
            .and_then(|tail| tail.split([')', ' ', ',']).next())
            .map(|c| c.trim().to_ascii_lowercase())
            .filter(|c| !c.is_empty())
            .and_then(|c| by_corr.get(&c));
        if let Some(caller) = corr_match.or_else(|| by_target.get(&sig.target_node_id.to_ascii_lowercase())) {
            if sig.actor_id != *caller {
                sig.actor_id = caller.clone();
                updated += 1;
            }
        }
    }
    updated
}

pub use super::open_world_tier2_fanout::*;

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_contracts::subscription_security::ArgUamiIdentitySpec;
    use fdai_http_runtime::hyper::Request;
    use fdai_http_runtime::axum::{
        extract::Query,
        http::StatusCode,
        response::IntoResponse,
        routing::get,
        Json, Router,
    };
    use fdai_http_runtime::serde_json::json;

    #[test]
    fn open_world_screener_captures_cost_stealth_bypass_delete_rare_region_and_correlates_caller() {
        let payload = json!({
            "data": [
                {
                    "subscriptionId": "sub-01",
                    "targetId": "/subscriptions/sub-01/resourceGroups/rg-ai/providers/Microsoft.CognitiveServices/accounts/aoai-1/deployments/gpt4o-ptu",
                    "targetType": "microsoft.cognitiveservices/accounts/deployments",
                    "changeType": "Update",
                    "changeTime": "2026-12-07T13:00:00Z",
                    "correlationId": "corr-ptu-1",
                    "location": "brazilsouth",
                    "sku": { "name": "ProvisionedManaged", "capacity": 500 }
                },
                {
                    "subscriptionId": "sub-01",
                    "targetId": "/subscriptions/sub-01/providers/Microsoft.Authorization/policyExemptions/ex-rogue",
                    "targetType": "microsoft.authorization/policyexemptions",
                    "changeType": "Create",
                    "changeTime": "2026-12-07T13:00:01Z",
                    "correlationId": "corr-ex-1"
                },
                {
                    "subscriptionId": "sub-01",
                    "targetId": "/subscriptions/sub-01/providers/Microsoft.Authorization/locks/lock-kv",
                    "targetType": "microsoft.authorization/locks",
                    "changeType": "Delete",
                    "changeTime": "2026-12-07T13:00:02Z",
                    "correlationId": "corr-del-1"
                },
                {
                    "subscriptionId": "sub-01",
                    "targetId": "/subscriptions/sub-01/resourceGroups/rg-net/providers/Microsoft.Network/virtualNetworks/vnet-1/virtualNetworkPeerings/peer-ext",
                    "targetType": "microsoft.network/virtualnetworks/virtualnetworkpeerings",
                    "changeType": "Create",
                    "changeTime": "2026-12-07T13:00:03Z",
                    "correlationId": "corr-peer-1"
                },
                {
                    "subscriptionId": "sub-01",
                    "targetId": "/subscriptions/sub-01/providers/Microsoft.Quota/quotas/StandardNDSv5",
                    "targetType": "microsoft.quota/quotas",
                    "changeType": "Create",
                    "changeTime": "2026-12-07T13:00:04Z",
                    "correlationId": "corr-quota-1"
                }
            ]
        });

        let mut screened = screen_open_world_arg_deltas(
            &payload,
            "fallback-actor",
            &[String::from("koreacentral"), String::from("eastus")],
            1_750_000_000_000,
            20,
        );
        assert_eq!(screened.records.len(), 5);
        assert!(screened
            .signals
            .iter()
            .any(|s| s.kind == ActivitySignalKind::HighCostResourceProvisioned));
        assert!(screened
            .signals
            .iter()
            .any(|s| s.kind == ActivitySignalKind::RareRegionDeployment));
        assert!(screened
            .signals
            .iter()
            .any(|s| s.kind == ActivitySignalKind::PolicyExemptionOrBypassRegistered));
        assert!(screened
            .signals
            .iter()
            .any(|s| s.kind == ActivitySignalKind::GuardrailOrResourceDeleted));
        assert!(screened
            .signals
            .iter()
            .any(|s| s.kind == ActivitySignalKind::StealthPersistenceMutated));
        assert!(screened
            .signals
            .iter()
            .any(|s| s.kind == ActivitySignalKind::QuotaIncreaseRequested));

        let activity_rows = vec![
            json!({ "correlationId": "corr-ptu-1", "caller": "spn-malicious-agent@corp" }),
            json!({ "correlationId": "corr-ex-1", "caller": "spn-malicious-agent@corp" }),
        ];
        let matched = correlate_activity_log_callers(&mut screened.signals, &activity_rows);
        assert!(matched >= 2);
        assert!(screened
            .signals
            .iter()
            .any(|s| s.actor_id == "spn-malicious-agent@corp"));
    }

    #[test]
    fn open_world_screener_detects_global_standard_high_capacity_multi_account_quota_splitting() {
        let payload = json!({
            "data": [
                {
                    "subscriptionId": "sub-synth-01",
                    "targetId": "/subscriptions/sub-synth-01/resourceGroups/rg-ai/providers/Microsoft.CognitiveServices/accounts/synth-acct-a1b2c3d4/deployments/synth-dep-11aa22",
                    "targetType": "microsoft.cognitiveservices/accounts/deployments",
                    "changeType": "Create",
                    "changeTime": "2026-10-01T16:10:00Z",
                    "sku": { "name": "GlobalStandard", "capacity": 10000 }
                },
                {
                    "subscriptionId": "sub-synth-01",
                    "targetId": "/subscriptions/sub-synth-01/resourceGroups/rg-ai/providers/Microsoft.CognitiveServices/accounts/synth-acct-e5f6a7b8/deployments/synth-dep-33bb44",
                    "targetType": "microsoft.cognitiveservices/accounts/deployments",
                    "changeType": "Create",
                    "changeTime": "2026-10-01T16:10:02Z",
                    "sku": { "name": "GlobalStandard", "capacity": 10000 }
                },
                {
                    "subscriptionId": "sub-synth-01",
                    "targetId": "/subscriptions/sub-synth-01/resourceGroups/rg-ai/providers/Microsoft.CognitiveServices/accounts/synth-acct-99cc00dd/deployments/synth-dep-55cc66",
                    "targetType": "microsoft.cognitiveservices/accounts/deployments",
                    "changeType": "Create",
                    "changeTime": "2026-10-01T16:10:04Z",
                    "sku": { "name": "GlobalStandard", "capacity": 15000 }
                }
            ]
        });
        let screened = screen_open_world_arg_deltas(
            &payload,
            "spn-synth-deployer",
            &[],
            1_790_871_000_000,
            20,
        );
        assert!(screened
            .signals
            .iter()
            .any(|s| s.kind == ActivitySignalKind::HighCostResourceProvisioned));
        assert!(screened
            .signals
            .iter()
            .any(|s| s.kind == ActivitySignalKind::OffHoursMassProvisioningBurst));
    }

    #[tokio::test]
    async fn parallel_tier2_multiservice_fanout_isolates_partial_failures_across_uamis() {
        let imds_app = Router::new().route(
            "/metadata/identity/oauth2/token",
            get(|Query(q): Query<BTreeMap<String, String>>| async move {
                let cid = q.get("client_id").cloned().unwrap_or_default();
                Json(json!({ "access_token": format!("tok-{cid}"), "expires_in": "3600" }))
            }),
        );
        let imds_listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind imds");
        let imds_addr = imds_listener.local_addr().expect("imds addr");
        tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(imds_listener, imds_app).await;
        });

        let arm_app = Router::new().fallback(|req: Request<fdai_http_runtime::axum::body::Body>| async move {
            let path = req.uri().path().to_string();
            if path.contains("vm-fail-500") {
                return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": "transient" })))
                    .into_response();
            }
            let metric_name = if path.contains("documentdb") {
                "NormalizedRUConsumption"
            } else if path.contains("natgateways") {
                "ByteCount"
            } else if path.contains("cognitiveservices") {
                "ProcessedPromptTokens"
            } else {
                "Percentage CPU"
            };
            let body = json!({
                "value": [{
                    "name": { "value": metric_name },
                    "timeseries": [{
                        "data": [
                            { "total": 10.0, "average": 10.0, "maximum": 10.0 },
                            { "total": 11.0, "average": 11.0, "maximum": 11.0 },
                            { "total": 10.5, "average": 10.5, "maximum": 10.5 },
                            { "total": 9.8, "average": 9.8, "maximum": 9.8 },
                            { "total": 10.2, "average": 10.2, "maximum": 10.2 },
                            { "total": 980.0, "average": 98.0, "maximum": 100.0 }
                        ]
                    }]
                }]
            });
            (StatusCode::OK, Json(body)).into_response()
        });
        let arm_listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind arm");
        let arm_addr = arm_listener.local_addr().expect("arm addr");
        tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(arm_listener, arm_app).await;
        });

        let identities: Vec<ArgUamiIdentitySpec> = (1..=4)
            .map(|i| ArgUamiIdentitySpec {
                name: format!("uami-{i}"),
                client_id: format!("cid-{i}"),
                hub_subscription_id: String::from("sub-hub"),
            })
            .collect();
        let targets = vec![
            MonitorFanoutTarget {
                resource_id: String::from("/subscriptions/sub-01/resourceGroups/rg-1/providers/Microsoft.CognitiveServices/accounts/aoai-1"),
                resource_type: String::from("microsoft.cognitiveservices/accounts"),
                actor_id: String::from("spn-a"),
                priority_score: 96,
            },
            MonitorFanoutTarget {
                resource_id: String::from("/subscriptions/sub-01/resourceGroups/rg-1/providers/Microsoft.DocumentDB/databaseAccounts/cosmos-1"),
                resource_type: String::from("microsoft.documentdb/databaseaccounts"),
                actor_id: String::from("spn-a"),
                priority_score: 95,
            },
            MonitorFanoutTarget {
                resource_id: String::from("/subscriptions/sub-01/resourceGroups/rg-1/providers/Microsoft.Network/natGateways/nat-1"),
                resource_type: String::from("microsoft.network/natgateways"),
                actor_id: String::from("spn-a"),
                priority_score: 90,
            },
            MonitorFanoutTarget {
                resource_id: String::from("/subscriptions/sub-01/resourceGroups/rg-1/providers/Microsoft.Compute/virtualMachines/vm-fail-500"),
                resource_type: String::from("microsoft.compute/virtualmachines"),
                actor_id: String::from("spn-a"),
                priority_score: 85,
            },
        ];

        let summary = run_parallel_tier2_monitor_fanout(
            &identities,
            &targets,
            &format!("http://{arm_addr}"),
            Some(&format!("http://{imds_addr}/metadata/identity/oauth2/token")),
            1_750_000_000_000,
            true,
        )
        .await;
        assert_eq!(summary.targets_probed, 4);
        assert_eq!(summary.failed_targets, 1, "partial failure must be isolated");
        assert_eq!(summary.uamis_used.len(), 3);
        assert!(summary
            .signals
            .iter()
            .any(|s| s.kind == ActivitySignalKind::AiEndpointUsageSpike));
        assert_eq!(
            summary
                .signals
                .iter()
                .filter(|s| s.kind == ActivitySignalKind::DataPlaneConsumptionSurge)
                .count(),
            2
        );
    }

    #[tokio::test]
    async fn detects_next_gen_gpu_pools_single_nv_and_pure_cuda_dcgm_surge_on_unchanged_gpu_vm() {
        // 1. Tier-1 screening catches single NV, H200/GB200, Container Apps GPU, and Batch GPU Pool
        let delta_payload = json!({
            "data": [
                {
                    "subscriptionId": "sub-gpu-01",
                    "targetId": "/subscriptions/sub-gpu-01/resourceGroups/rg-gpu/providers/Microsoft.Compute/virtualMachines/vm-nv-single",
                    "targetType": "microsoft.compute/virtualmachines",
                    "changeType": "Create",
                    "changeTime": "2026-12-07T14:00:00Z",
                    "sku": { "name": "Standard_NV12ads_A10_v5", "capacity": 1 }
                },
                {
                    "subscriptionId": "sub-gpu-01",
                    "targetId": "/subscriptions/sub-gpu-01/resourceGroups/rg-gpu/providers/Microsoft.App/containerApps/ca-gpu-rogue",
                    "targetType": "microsoft.app/containerapps",
                    "changeType": "Create",
                    "changeTime": "2026-12-07T14:00:01Z",
                    "changes": { "properties.workloadProfileName": { "newValue": "Consumption-GPU-NC24-A100" } }
                },
                {
                    "subscriptionId": "sub-gpu-01",
                    "targetId": "/subscriptions/sub-gpu-01/resourceGroups/rg-gpu/providers/Microsoft.Batch/batchAccounts/batch1/pools/gpu-pool-b200",
                    "targetType": "microsoft.batch/batchaccounts/pools",
                    "changeType": "Create",
                    "changeTime": "2026-12-07T14:00:02Z",
                    "changes": { "properties.vmSize": { "newValue": "Standard_ND96isr_B200_v6" } }
                }
            ]
        });
        let screened = screen_open_world_arg_deltas(&delta_payload, "spn-gpu", &[], 1_750_000_000_000, 20);
        let cost_hits = screened
            .signals
            .iter()
            .filter(|s| s.kind == ActivitySignalKind::HighCostResourceProvisioned)
            .count();
        assert_eq!(cost_hits, 3, "all 3 GPU resource patterns must trigger HighCostResourceProvisioned");

        // 2. Existing unchanged GPU VM with flat CPU (12%) but 98% pure-CUDA DCGM GPUUtilization!
        let imds_app = Router::new().route(
            "/metadata/identity/oauth2/token",
            get(|Query(q): Query<BTreeMap<String, String>>| async move {
                let cid = q.get("client_id").cloned().unwrap_or_default();
                Json(json!({ "access_token": format!("tok-{cid}"), "expires_in": "3600" }))
            }),
        );
        let imds_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind imds");
        let imds_addr = imds_listener.local_addr().expect("imds addr");
        tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(imds_listener, imds_app).await;
        });

        let arm_app = Router::new().fallback(|req: Request<fdai_http_runtime::axum::body::Body>| async move {
            let query = req.uri().query().unwrap_or("");
            let body = if query.contains("GPUUtilization") {
                json!({
                    "value": [{
                        "name": { "value": "GPUUtilization" },
                        "timeseries": [{
                            "data": [
                                { "average": 4.0 }, { "average": 5.0 }, { "average": 4.5 },
                                { "average": 5.2 }, { "average": 4.8 }, { "average": 98.5 }
                            ]
                        }]
                    }]
                })
            } else {
                // Host CPU remains flat (no spike!)
                json!({
                    "value": [{
                        "name": { "value": "Percentage CPU" },
                        "timeseries": [{
                            "data": [
                                { "average": 12.0 }, { "average": 12.1 }, { "average": 11.9 },
                                { "average": 12.2 }, { "average": 12.0 }, { "average": 12.3 }
                            ]
                        }]
                    }]
                })
            };
            (StatusCode::OK, Json(body)).into_response()
        });
        let arm_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind arm");
        let arm_addr = arm_listener.local_addr().expect("arm addr");
        tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(arm_listener, arm_app).await;
        });

        let identities = vec![ArgUamiIdentitySpec {
            name: String::from("uami-gpu-1"),
            client_id: String::from("cid-gpu-1"),
            hub_subscription_id: String::from("sub-hub"),
        }];
        let targets = vec![MonitorFanoutTarget {
            resource_id: String::from("/subscriptions/sub-gpu-01/resourceGroups/rg-gpu/providers/Microsoft.Compute/virtualMachines/vm-approved-h100"),
            resource_type: String::from("microsoft.compute/virtualmachines"),
            actor_id: String::from("existing-gpu-periodic-monitor"),
            priority_score: 94,
        }];
        let summary = run_parallel_tier2_monitor_fanout(
            &identities,
            &targets,
            &format!("http://{arm_addr}"),
            Some(&format!("http://{imds_addr}/metadata/identity/oauth2/token")),
            1_750_000_000_000,
            true,
        )
        .await;
        assert!(
            summary.signals.iter().any(|s| {
                s.kind == ActivitySignalKind::DataPlaneConsumptionSurge
                    && s.detail.contains("GPUUtilization")
            }),
            "pure-CUDA DCGM GPUUtilization surge must be detected even with flat host CPU"
        );
    }

    #[test]
    fn hardening_detects_aoai_updates_gpu_array_diffs_and_maps_parent_aoai_tier2_target() {
        let payload = json!({
            "data": [
                {
                    "subscriptionId": "sub-ai-01",
                    "targetId": "/subscriptions/sub-ai-01/resourceGroups/rg-ai/providers/Microsoft.CognitiveServices/accounts/aoai-prod/deployments/gpt5",
                    "targetType": "microsoft.cognitiveservices/accounts/deployments",
                    "changeType": "Update",
                    "changeTime": "2026-12-22T01:05:00Z",
                    "changedBy": "attacker@example.invalid",
                    "changes": {
                        "sku.capacity": { "previousValue": 10, "newValue": 500 },
                        "sku.name": { "previousValue": "Standard", "newValue": "GlobalStandard" }
                    }
                },
                {
                    "subscriptionId": "sub-ai-01",
                    "targetId": "/subscriptions/sub-ai-01/resourceGroups/rg-ai/providers/Microsoft.CognitiveServices/accounts/aoai-prod",
                    "targetType": "microsoft.cognitiveservices/accounts",
                    "changeType": "Update",
                    "changeTime": "2026-12-22T01:05:30Z",
                    "changedBy": "attacker@example.invalid",
                    "changes": {
                        "properties.disableLocalAuth": { "previousValue": true, "newValue": false }
                    }
                },
                {
                    "subscriptionId": "sub-ai-01",
                    "targetId": "/subscriptions/sub-ai-01/resourceGroups/rg-aks/providers/Microsoft.ContainerService/managedClusters/aks-prod",
                    "targetType": "microsoft.containerservice/managedclusters",
                    "changeType": "Update",
                    "changeTime": "2026-12-22T01:06:00Z",
                    "changedBy": "attacker@example.invalid",
                    "changes": {
                        "properties.agentPoolProfiles": {
                            "newValue": [{ "name": "gpupool", "vmSize": "Standard_NG32ads_V620_v1", "count": 4 }]
                        }
                    }
                },
                {
                    "subscriptionId": "sub-ai-01",
                    "targetId": "/subscriptions/sub-ai-01/resourceGroups/rg-ml/providers/Microsoft.MachineLearningServices/workspaces/ml-ws/computes/cpu-box",
                    "targetType": "microsoft.machinelearningservices/workspaces/computes",
                    "changeType": "Create",
                    "changeTime": "2026-12-22T01:06:10Z",
                    "changedBy": "dev@example.invalid",
                    "sku": { "name": "Standard_DS3_v2" },
                    "changes": {}
                }
            ]
        });
        let res = screen_open_world_arg_deltas(&payload, "fallback", &[], 1_770_000_000_000, 20);
        assert!(
            res.signals.iter().any(|s| s.kind == ActivitySignalKind::UnauthorizedModelDeploymentBurst),
            "AOAI deployment TPM/SKU Update must fire UnauthorizedModelDeploymentBurst: {:?}",
            res.signals
        );
        assert!(
            res.signals.iter().any(|s| s.kind == ActivitySignalKind::PublicAccessEnabled),
            "AOAI disableLocalAuth=false Update must fire PublicAccessEnabled: {:?}",
            res.signals
        );
        assert!(
            res.signals.iter().any(|s| s.kind == ActivitySignalKind::HighCostResourceProvisioned && s.detail.contains("Standard_NG32ads_V620_v1")),
            "AKS array-diff NG-series GPU must fire HighCostResourceProvisioned: {:?}",
            res.signals
        );
        assert!(
            !res.signals.iter().any(|s| s.target_node_id.contains("cpu-box") && s.kind == ActivitySignalKind::HighCostResourceProvisioned),
            "Plain CPU AML compute Standard_DS3_v2 must NOT false-positive as GPU"
        );
        assert!(
            res.priority_targets.iter().any(|t| t.resource_id.ends_with("/accounts/aoai-prod")),
            "AOAI deployment update must enqueue parent AOAI account for Tier-2 Monitor token probing"
        );
    }
}
