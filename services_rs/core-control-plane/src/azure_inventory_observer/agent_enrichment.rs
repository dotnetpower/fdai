// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Deterministic (T0) AI Agent & Self-Hosted GPU Open-Weight LLM inventory enrichment
//! for the live Azure Inventory Observer (`Heimdall` -> PostgreSQL `ontology_resource`).
//!
//! Merges persisted Zero-Content L1 behavioral telemetry deltas (`AI_AGENT_TELEMETRY_DELTA_KV_KEY`)
//! and audited human overrides (`AI_AGENT_OVERRIDES_KV_KEY`), enriches projected host compute
//! resources in-place with `agent_profile` and `self_hosted_llm_profile` without inflating
//! physical `object_type = 'Resource'` KPI totals, and emits canonical `depends_on` ontology links.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::ai_agent_discovery::{
    AgentComputeKind, AgentDiscoveryOverride, AgentDiscoveryPolicyState, AgentGovernanceFinding,
    AgentRolloutMode, LlmEndpointAuthMode, WorkloadTelemetryDeltaRecord, AI_AGENT_CAMPAIGN_KV_KEY,
    AI_AGENT_COVERAGE_KV_KEY, AI_AGENT_OVERRIDES_KV_KEY, AI_AGENT_TELEMETRY_DELTA_KV_KEY,
};
use fdai_domain_core::ai_agent_discovery_engine::{
    build_agent_ontology_profile_json, build_self_hosted_gpu_ontology_profile_json,
    evaluate_tenant_ai_agents, is_gpu_compute_sku, ComputeInventoryCandidate,
    TenantAgentDiscoveryBatch, WorkloadTelemetryInput,
};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgWireClient};
use fdai_http_runtime::serde_json::{self, json, Map, Value};

use super::part1_resourcetyperule::{sha256_hex, ProjectedLink, ProjectedResource};
use super::part2_existing_row_fingerprint::existing_row_fingerprint;

fn map_compute_kind(neutral_type: &str, provider_type: &str) -> Option<AgentComputeKind> {
    let nt = neutral_type.to_ascii_lowercase();
    let pt = provider_type.to_ascii_lowercase();
    if nt.contains("function") || pt.contains("functionapp") {
        Some(AgentComputeKind::FunctionApp)
    } else if nt.contains("app-service") || pt.contains("microsoft.web/sites") {
        Some(AgentComputeKind::AppService)
    } else if nt.contains("container-app") || pt.contains("microsoft.app/containerapps") {
        Some(AgentComputeKind::ContainerApp)
    } else if nt.contains("kubernetes") || nt.contains("aks") || pt.contains("managedclusters") {
        Some(AgentComputeKind::Kubernetes)
    } else if nt.contains("vm-scale-set")
        || nt.contains("vmss")
        || pt.contains("virtualmachinescalesets")
    {
        Some(AgentComputeKind::VmScaleSet)
    } else if nt.contains("compute.vm")
        || nt.contains("virtual-machine")
        || pt.contains("virtualmachines")
    {
        Some(AgentComputeKind::Vm)
    } else if nt.contains("ml-online-endpoint")
        || pt.contains("machinelearningservices/workspaces/onlineendpoints")
        || pt.contains("onlineendpoints")
    {
        Some(AgentComputeKind::MlOnlineEndpoint)
    } else {
        None
    }
}

fn extract_tags(envelope: &Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let tags_obj = envelope
        .pointer("/properties/tags")
        .or_else(|| envelope.get("tags"))
        .and_then(Value::as_object);
    if let Some(map) = tags_obj {
        for (k, v) in map {
            if let Some(s) = v.as_str() {
                out.push((k.clone(), s.to_string()));
            }
        }
    }
    out
}

fn extract_str_array(val: Option<&Value>, max_items: usize) -> Vec<String> {
    let Some(arr) = val.and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .take(max_items)
        .collect()
}

fn extract_port_array(val: Option<&Value>) -> Vec<u16> {
    let Some(arr) = val.and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|v| v.as_u64().and_then(|p| u16::try_from(p).ok()))
        .take(32)
        .collect()
}

/// Extracts non-secret environment variable KEY NAMES only (never reads secret values).
fn extract_env_key_names(inner_props: &Value) -> Vec<String> {
    let mut keys = Vec::new();
    let mut push_env_array = |arr: &[Value]| {
        for item in arr.iter().take(64) {
            if let Some(k) = item.as_str() {
                if !k.trim().is_empty() {
                    keys.push(k.trim().to_string());
                }
            } else if let Some(k) = item.get("name").and_then(Value::as_str) {
                if !k.trim().is_empty() {
                    keys.push(k.trim().to_string());
                }
            }
        }
    };
    for ptr in ["/siteConfig/appSettings", "/appSettings", "/envKeyNames"] {
        if let Some(arr) = inner_props.pointer(ptr).and_then(Value::as_array) {
            push_env_array(arr);
        }
    }
    if let Some(containers) = inner_props
        .pointer("/template/containers")
        .and_then(Value::as_array)
    {
        for c in containers.iter().take(16) {
            if let Some(env_arr) = c.get("env").and_then(Value::as_array) {
                push_env_array(env_arr);
            }
        }
    }
    keys
}

fn extract_container_images(inner_props: &Value) -> Vec<String> {
    let mut images = extract_str_array(inner_props.get("containerImages"), 16);
    if let Some(containers) = inner_props
        .pointer("/template/containers")
        .and_then(Value::as_array)
    {
        for c in containers.iter().take(16) {
            if let Some(img) = c.get("image").and_then(Value::as_str) {
                if !img.trim().is_empty() {
                    images.push(img.trim().to_string());
                }
            }
        }
    }
    if let Some(fx) = inner_props
        .pointer("/siteConfig/linuxFxVersion")
        .and_then(Value::as_str)
    {
        if !fx.trim().is_empty() {
            images.push(fx.trim().to_string());
        }
    }
    images
}

fn extract_private_network_refs(envelope: &Value, inner_props: &Value) -> Vec<String> {
    let mut refs = extract_str_array(inner_props.get("privateNetworkRefs"), 16);
    for ptr in [
        "/defaultHostName",
        "/configuration/ingress/fqdn",
        "/fqdn",
        "/privateIpAddress",
        "/osProfile/computerName",
    ] {
        if let Some(s) = inner_props.pointer(ptr).and_then(Value::as_str) {
            if !s.trim().is_empty() {
                refs.push(s.trim().to_string());
            }
        }
    }
    if let Some(name) = envelope.get("name").and_then(Value::as_str) {
        if !name.trim().is_empty() {
            refs.push(name.trim().to_string());
        }
    }
    refs
}

fn extract_provider_sku(envelope: &Value, inner_props: &Value) -> String {
    if let Some(pools) = inner_props
        .pointer("/agentPoolProfiles")
        .and_then(Value::as_array)
    {
        for pool in pools.iter().take(32) {
            if let Some(sz) = pool.get("vmSize").and_then(Value::as_str) {
                let trimmed = sz.trim();
                if !trimmed.is_empty() && is_gpu_compute_sku(trimmed) {
                    return trimmed.to_string();
                }
            }
        }
    }
    for candidate in [
        inner_props.pointer("/hardwareProfile/vmSize"),
        inner_props.pointer("/workloadProfileName"),
        inner_props.pointer("/agentPoolProfiles/0/vmSize"),
        inner_props.pointer("/sku/name"),
        envelope.pointer("/properties/sku/name"),
        envelope.pointer("/properties/sku"),
    ] {
        if let Some(s) = candidate.and_then(Value::as_str) {
            if !s.trim().is_empty() {
                return s.trim().to_string();
            }
        }
    }
    String::new()
}

fn extract_instance_count(inner_props: &Value) -> u32 {
    if let Some(pools) = inner_props
        .pointer("/agentPoolProfiles")
        .and_then(Value::as_array)
    {
        for pool in pools.iter().take(32) {
            let is_gpu = pool
                .get("vmSize")
                .and_then(Value::as_str)
                .is_some_and(is_gpu_compute_sku);
            if is_gpu {
                if let Some(c) = pool
                    .get("count")
                    .and_then(Value::as_u64)
                    .and_then(|n| u32::try_from(n).ok())
                    .filter(|&n| n > 0)
                {
                    return c;
                }
            }
        }
    }
    inner_props
        .pointer("/agentPoolProfiles/0/count")
        .or_else(|| inner_props.pointer("/sku/capacity"))
        .and_then(Value::as_u64)
        .and_then(|c| u32::try_from(c).ok())
        .filter(|&c| c > 0)
        .unwrap_or(1)
}

fn norm_lookup_key(raw: &str) -> String {
    raw.trim().to_ascii_lowercase()
}

fn delta_matches_workload(
    d: &WorkloadTelemetryDeltaRecord,
    nid: &str,
    pref: &str,
    dname: &str,
    principal_id: &str,
    private_refs: &[String],
) -> bool {
    let dr = norm_lookup_key(&d.resource_id);
    let da = norm_lookup_key(&d.app_role_name);
    let dp = norm_lookup_key(&d.principal_id);
    if !principal_id.is_empty() && !dp.is_empty() && dp == principal_id {
        return true;
    }
    if !dr.is_empty() && (dr == nid || (!pref.is_empty() && dr == pref)) {
        return true;
    }
    if !dname.is_empty() {
        let suffix = format!("/{dname}");
        if (!da.is_empty() && (da == dname || da.ends_with(&suffix)))
            || (!dr.is_empty() && dr.ends_with(&suffix))
        {
            return true;
        }
    }
    if !dr.is_empty() || !da.is_empty() {
        for r in private_refs {
            let rn = norm_lookup_key(r);
            if !rn.is_empty() && (dr == rn || da == rn) {
                return true;
            }
        }
    }
    false
}

fn collect_and_merge_matching_deltas(
    deltas: &[WorkloadTelemetryDeltaRecord],
    neutral_id: &str,
    provider_ref: &str,
    display_name: &str,
    principal_id: &str,
    private_refs: &[String],
    now_ms: i64,
) -> (Option<WorkloadTelemetryDeltaRecord>, bool) {
    let nid = norm_lookup_key(neutral_id);
    let pref = norm_lookup_key(provider_ref);
    let dname = norm_lookup_key(display_name);
    let pid = norm_lookup_key(principal_id);

    let mut matched_any = false;
    let mut fresh_count = 0usize;
    let mut merged = WorkloadTelemetryDeltaRecord::default();

    for d in deltas {
        if !delta_matches_workload(d, &nid, &pref, &dname, &pid, private_refs) {
            continue;
        }
        matched_any = true;
        let is_stale = now_ms > 0
            && d.event_time_ms > 0
            && now_ms.saturating_sub(d.event_time_ms) > 86_400_000;
        if is_stale {
            continue;
        }
        fresh_count += 1;
        if merged.resource_id.is_empty() && !d.resource_id.is_empty() {
            merged.resource_id = d.resource_id.clone();
        }
        if merged.app_role_name.is_empty() && !d.app_role_name.is_empty() {
            merged.app_role_name = d.app_role_name.clone();
        }
        if merged.principal_id.is_empty() && !d.principal_id.is_empty() {
            merged.principal_id = d.principal_id.clone();
        }
        merge_unique_strings(&mut merged.mi_cognitive_audiences, &d.mi_cognitive_audiences, 32);
        merge_unique_strings(&mut merged.dependency_targets, &d.dependency_targets, 64);
        for &ld in &d.operation_loop_depths {
            if merged.operation_loop_depths.len() < 64 {
                merged.operation_loop_depths.push(ld);
            }
        }
        merged.tool_target_count = merged.tool_target_count.max(d.tool_target_count);
        for (dest, port, cnt) in &d.vnet_flow_destinations {
            if let Some(existing) = merged
                .vnet_flow_destinations
                .iter_mut()
                .find(|(ed, ep, _)| ed.eq_ignore_ascii_case(dest) && *ep == *port)
            {
                existing.2 = existing.2.saturating_add(*cnt);
            } else if merged.vnet_flow_destinations.len() < 32 {
                merged
                    .vnet_flow_destinations
                    .push((dest.clone(), *port, *cnt));
            }
        }
        for &pt in &d.prompt_token_series {
            if merged.prompt_token_series.len() < 64 {
                merged.prompt_token_series.push(pt);
            }
        }
        merged.call_count_24h = merged.call_count_24h.saturating_add(d.call_count_24h);
        merged.est_prompt_tokens_24h = merged
            .est_prompt_tokens_24h
            .saturating_add(d.est_prompt_tokens_24h);
        merged.est_completion_tokens_24h = merged
            .est_completion_tokens_24h
            .saturating_add(d.est_completion_tokens_24h);
        merged.error_429_503_count_24h = merged
            .error_429_503_count_24h
            .saturating_add(d.error_429_503_count_24h);
        merged.p95_duration_ms = merged.p95_duration_ms.max(d.p95_duration_ms);
        if d.auth_mode == LlmEndpointAuthMode::ApiKey
            || (merged.auth_mode == LlmEndpointAuthMode::Unknown
                && d.auth_mode != LlmEndpointAuthMode::Unknown)
        {
            merged.auth_mode = d.auth_mode;
        }
        merged.event_time_ms = merged.event_time_ms.max(d.event_time_ms);
        merge_unique_strings(&mut merged.observed_surfaces, &d.observed_surfaces, 16);
    }

    if fresh_count > 0 {
        (Some(merged), false)
    } else {
        (None, matched_any)
    }
}

fn merge_unique_strings(base: &mut Vec<String>, extra: &[String], cap: usize) {
    let mut seen: BTreeSet<String> = base.iter().map(|s| s.to_ascii_lowercase()).collect();
    for item in extra {
        let trimmed = item.trim();
        if trimmed.is_empty() || base.len() >= cap {
            continue;
        }
        let low = trimmed.to_ascii_lowercase();
        if seen.insert(low) {
            base.push(trimmed.to_string());
        }
    }
}

/// Loads persisted Zero-Content telemetry deltas and audited override/rollout policy from `state_kv`.
pub(super) async fn load_ai_agent_discovery_state(
    client: &mut PgWireClient,
) -> (Vec<WorkloadTelemetryDeltaRecord>, AgentDiscoveryPolicyState) {
    let delta_key_lit = pg_quote_literal(AI_AGENT_TELEMETRY_DELTA_KV_KEY);
    let deltas = match client
        .simple_query(&format!(
            "SELECT value::text FROM state_kv WHERE key = {delta_key_lit} LIMIT 1"
        ))
        .await
    {
        Ok(res) => res
            .rows
            .first()
            .and_then(|r| r.first())
            .and_then(|v| v.as_deref())
            .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
            .and_then(|val| {
                val.get("records")
                    .cloned()
                    .or(Some(val))
                    .and_then(|v| serde_json::from_value::<Vec<WorkloadTelemetryDeltaRecord>>(v).ok())
            })
            .unwrap_or_default(),
        Err(_) => Vec::new(),
    };

    let ov_key_lit = pg_quote_literal(AI_AGENT_OVERRIDES_KV_KEY);
    let policy_state = match client
        .simple_query(&format!(
            "SELECT value::text FROM state_kv WHERE key = {ov_key_lit} LIMIT 1"
        ))
        .await
    {
        Ok(res) => res
            .rows
            .first()
            .and_then(|r| r.first())
            .and_then(|v| v.as_deref())
            .and_then(|raw| serde_json::from_str::<AgentDiscoveryPolicyState>(raw).ok())
            .unwrap_or_default(),
        Err(_) => AgentDiscoveryPolicyState::default(),
    };

    (deltas, policy_state)
}

/// Validates and deterministically upserts an audited Human Override into `AgentDiscoveryPolicyState`.
pub(crate) fn apply_ai_agent_discovery_override_to_policy(
    state: &mut AgentDiscoveryPolicyState,
    mut override_rec: AgentDiscoveryOverride,
) -> Result<(), &'static str> {
    if override_rec.target_resource_id.trim().is_empty() {
        return Err("target_resource_id must be non-empty");
    }
    if override_rec.actor_id.trim().is_empty() {
        return Err("actor_id must be non-empty for audited human override");
    }
    if override_rec.reason.trim().is_empty() {
        return Err("reason must be non-empty for audited human override");
    }
    if override_rec.target_resource_id.len() > 512
        || override_rec.actor_id.len() > 128
        || override_rec.reason.len() > 512
    {
        return Err("override field exceeds maximum length");
    }
    if override_rec.override_id.trim().is_empty() {
        let seed = format!(
            "{}:{}:{}",
            override_rec.target_resource_id, override_rec.actor_id, override_rec.reason
        );
        override_rec.override_id = format!("ov-{}", &sha256_hex(seed.as_bytes())[..16]);
    }
    if let Some(existing) = state
        .overrides
        .iter_mut()
        .find(|ov| ov.target_resource_id.eq_ignore_ascii_case(&override_rec.target_resource_id))
    {
        *existing = override_rec;
        return Ok(());
    }
    if state.overrides.len() >= 512 {
        return Err("maximum active override limit (512) reached");
    }
    state.overrides.push(override_rec);
    Ok(())
}

/// Loads persisted coverage receipt (`AI_AGENT_COVERAGE_KV_KEY`) and override policy (`AI_AGENT_OVERRIDES_KV_KEY`).
pub(crate) async fn load_ai_agent_discovery_coverage_and_policy(
    client: &mut PgWireClient,
) -> (Value, AgentDiscoveryPolicyState) {
    let cov_key_lit = pg_quote_literal(AI_AGENT_COVERAGE_KV_KEY);
    let coverage = match client
        .simple_query(&format!(
            "SELECT value::text FROM state_kv WHERE key = {cov_key_lit} LIMIT 1"
        ))
        .await
    {
        Ok(res) => res
            .rows
            .first()
            .and_then(|r| r.first())
            .and_then(|v| v.as_deref())
            .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
            .filter(Value::is_object)
            .unwrap_or(Value::Null),
        Err(_) => Value::Null,
    };
    let (_, policy_state) = load_ai_agent_discovery_state(client).await;
    (coverage, policy_state)
}

/// Atomically loads, validates, merges, and persists an audited AI agent discovery Human Override into `state_kv`.
pub(crate) async fn persist_ai_agent_discovery_override(
    client: &mut PgWireClient,
    override_rec: AgentDiscoveryOverride,
    default_rollout_mode: Option<AgentRolloutMode>,
) -> Result<AgentDiscoveryPolicyState, String> {
    let (_, mut policy_state) = load_ai_agent_discovery_state(client).await;
    apply_ai_agent_discovery_override_to_policy(&mut policy_state, override_rec)
        .map_err(String::from)?;
    if let Some(mode) = default_rollout_mode {
        policy_state.default_rollout_mode = mode;
    }
    let ov_key_lit = pg_quote_literal(AI_AGENT_OVERRIDES_KV_KEY);
    let ov_json = serde_json::to_string(&policy_state).map_err(|e| e.to_string())?;
    let ov_val_lit = pg_quote_literal(&ov_json);
    client
        .simple_query(&format!(
            "INSERT INTO state_kv (key, value, updated_at) VALUES ({ov_key_lit}, {ov_val_lit}::jsonb, NOW()) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()"
        ))
        .await
        .map_err(|e| format!("state_kv upsert failed: {e}"))?;
    Ok(policy_state)
}

/// Persists AI Agent & Self-Hosted GPU discovery coverage receipt and observation campaign status
/// into `state_kv`, and dispatches operational alerts for promoted (`!shadow_only`) high/critical
/// three-axis governance findings.
pub(super) async fn persist_ai_agent_discovery_outcomes(
    client: &mut PgWireClient,
    batch: &TenantAgentDiscoveryBatch,
    now_iso: &str,
) {
    let mut all_findings: Vec<&AgentGovernanceFinding> = batch.gpu_findings.iter().collect();
    for agent in &batch.agents {
        all_findings.extend(agent.findings.iter());
    }

    let coverage_val = json!({
        "schema_version": fdai_contracts::ai_agent_discovery::AI_AGENT_DISCOVERY_SCHEMA_VERSION,
        "detector_version": fdai_contracts::ai_agent_discovery::AI_AGENT_DETECTOR_VERSION,
        "observed_at": now_iso,
        "coverage": batch.coverage,
        "self_hosted_gpu_endpoints_count": batch.self_hosted_gpu_endpoints.len(),
        "agents_total": batch.agents.len(),
        "findings_total": all_findings.len(),
        "gpu_findings": batch.gpu_findings,
    });
    let cov_key_lit = pg_quote_literal(AI_AGENT_COVERAGE_KV_KEY);
    let cov_val_lit = pg_quote_literal(&coverage_val.to_string());
    let _ = client
        .simple_query(&format!(
            "INSERT INTO state_kv (key, value, updated_at) VALUES ({cov_key_lit}, {cov_val_lit}::jsonb, NOW()) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()"
        ))
        .await;

    let campaign_val = json!({
        "source_id": "ai-agent-telemetry-delta",
        "domain": "inventory",
        "status": "healthy",
        "coverage": if batch.coverage.blind_spots.is_empty() { "ready" } else { "partial" },
        "freshness": "fresh",
        "owner_agent": "Heimdall",
        "rollout_mode": batch.coverage.rollout_mode,
        "agents_confirmed": batch.coverage.agents_confirmed,
        "agents_high": batch.coverage.agents_high,
        "agents_suspected": batch.coverage.agents_suspected,
        "self_hosted_gpu_endpoints_found": batch.coverage.self_hosted_gpu_endpoints_found,
        "l3_privacy_excluded_count": batch.coverage.l3_privacy_excluded_count,
        "blind_spots": batch.coverage.blind_spots,
        "observed_at": now_iso,
    });
    let camp_key_lit = pg_quote_literal(AI_AGENT_CAMPAIGN_KV_KEY);
    let camp_val_lit = pg_quote_literal(&campaign_val.to_string());
    let _ = client
        .simple_query(&format!(
            "INSERT INTO state_kv (key, value, updated_at) VALUES ({camp_key_lit}, {camp_val_lit}::jsonb, NOW()) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()"
        ))
        .await;

    let mut sub_by_resource: BTreeMap<String, String> = BTreeMap::new();
    for ep in &batch.self_hosted_gpu_endpoints {
        if !ep.subscription_id.trim().is_empty() {
            sub_by_resource.insert(ep.resource_id.clone(), ep.subscription_id.clone());
        }
    }
    for agent in &batch.agents {
        if !agent.subscription_id.trim().is_empty() {
            sub_by_resource.insert(agent.host_resource_id.clone(), agent.subscription_id.clone());
        }
    }

    // Shadow-First invariant: never dispatch paging operational alerts for shadow-only findings.
    for finding in all_findings.into_iter().take(64) {
        if finding.shadow_only {
            continue;
        }
        let sev_low = finding.severity.trim().to_ascii_lowercase();
        let severity = if sev_low == "critical" {
            crate::operational_alert_dispatcher::AlertSeverity::Critical
        } else if sev_low == "high" {
            crate::operational_alert_dispatcher::AlertSeverity::High
        } else {
            continue;
        };
        let resolved_sub = sub_by_resource
            .get(&finding.target_resource_id)
            .cloned()
            .unwrap_or_else(|| String::from("tenant"));
        let digest_input = format!("{}:{}", finding.code, finding.target_resource_id);
        let _ = crate::operational_alert_dispatcher::dispatch_operational_alert(
            Some(client),
            crate::operational_alert_dispatcher::OperationalAlertEvent {
                source: String::from("ai_agent_discovery"),
                alert_kind: finding.code.clone(),
                severity,
                subscription_id: resolved_sub,
                resource_id: finding.target_resource_id.clone(),
                title: format!("[AI Agent Governance] {}", finding.code),
                summary: finding.summary.clone(),
                recommended_guard: Some(finding.recommended_action_type.clone()),
                evidence_digest: format!(
                    "ai-agent:{}:{}",
                    finding.code,
                    &sha256_hex(digest_input.as_bytes())[..12]
                ),
                observed_at: now_iso.to_string(),
            },
        )
        .await;
    }
}

/// Deterministically enriches projected Azure inventory resources with AI Agent & Self-Hosted
/// GPU Open-Weight LLM profiles, merging Zero-Content behavioral telemetry deltas and audited
/// overrides while preserving physical `ontology_resource` row counts.
pub(super) fn enrich_projected_inventory_with_ai_agents_with_state(
    projected_by_id: &mut BTreeMap<String, ProjectedResource>,
    links_set: &mut BTreeMap<(String, String, String), ProjectedLink>,
    telemetry_deltas: &[WorkloadTelemetryDeltaRecord],
    policy_state: &AgentDiscoveryPolicyState,
    now_ms: i64,
) -> TenantAgentDiscoveryBatch {
    let mut gpu_candidates = Vec::new();
    let mut workload_inputs = Vec::new();

    for rec in projected_by_id.values() {
        let provider_type = rec
            .envelope_json
            .pointer("/properties/providerType")
            .and_then(Value::as_str)
            .unwrap_or("");
        let Some(compute_kind) = map_compute_kind(&rec.neutral_type, provider_type) else {
            continue;
        };

        let display_name = rec
            .envelope_json
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(&rec.neutral_id)
            .to_string();
        let subscription_id = rec
            .envelope_json
            .pointer("/properties/subscriptionId")
            .and_then(Value::as_str)
            .unwrap_or(&rec.scope_prefix)
            .to_string();
        let resource_group = rec
            .envelope_json
            .pointer("/properties/resourceGroup")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let tags = extract_tags(&rec.envelope_json);
        let inner_props = rec
            .envelope_json
            .pointer("/properties/properties")
            .unwrap_or(&Value::Null);
        let provider_sku = extract_provider_sku(&rec.envelope_json, inner_props);
        let container_images = extract_container_images(inner_props);
        let private_network_refs = extract_private_network_refs(&rec.envelope_json, inner_props);
        let exposed_ports = extract_port_array(inner_props.get("exposedPorts"));
        let approved_internal_endpoint = tags.iter().any(|(k, v)| {
            k.eq_ignore_ascii_case("fdai-approved-llm-endpoint")
                && matches!(v.to_ascii_lowercase().as_str(), "true" | "1" | "yes")
        });
        let instance_count = extract_instance_count(inner_props);

        gpu_candidates.push(ComputeInventoryCandidate {
            resource_id: rec.neutral_id.clone(),
            display_name: display_name.clone(),
            subscription_id: subscription_id.clone(),
            resource_group: resource_group.clone(),
            compute_kind,
            provider_sku,
            container_images,
            private_network_refs: private_network_refs.clone(),
            exposed_ports,
            tags: tags.clone(),
            instance_count,
            approved_internal_endpoint,
        });

        let env_key_names = extract_env_key_names(inner_props);
        let mut dependency_targets =
            extract_str_array(inner_props.get("observedDependencyTargets"), 32);
        let mut mi_cognitive_audiences =
            extract_str_array(inner_props.get("miCognitiveAudiences"), 16);
        let principal_id = rec
            .envelope_json
            .pointer("/properties/identity/principalId")
            .or_else(|| inner_props.pointer("/identity/principalId"))
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let has_managed_identity = !principal_id.is_empty();

        let has_agent_tag = tags.iter().any(|(k, v)| {
            let kl = k.to_ascii_lowercase();
            let vl = v.to_ascii_lowercase();
            kl.contains("agent") || vl.contains("ai-agent") || vl.contains("llm")
        });

        let (matched_delta, stale_delta_expired) = collect_and_merge_matching_deltas(
            telemetry_deltas,
            &rec.neutral_id,
            &rec.provider_ref,
            &display_name,
            principal_id,
            &private_network_refs,
            now_ms,
        );

        if !env_key_names.is_empty()
            || !dependency_targets.is_empty()
            || !mi_cognitive_audiences.is_empty()
            || has_agent_tag
            || matched_delta.is_some()
        {
            let (
                operation_loop_depths,
                tool_target_count,
                vnet_flow_destinations,
                prompt_token_series,
                call_count_24h,
                est_prompt_tokens_24h,
                est_completion_tokens_24h,
                error_429_503_count_24h,
                p95_duration_ms,
                auth_mode,
                event_time_ms,
                freshness_seconds,
                missing_surfaces,
            ) = if let Some(delta) = matched_delta {
                merge_unique_strings(&mut dependency_targets, &delta.dependency_targets, 64);
                merge_unique_strings(&mut mi_cognitive_audiences, &delta.mi_cognitive_audiences, 32);
                let eff_auth = if delta.auth_mode != LlmEndpointAuthMode::Unknown {
                    delta.auth_mode
                } else if has_managed_identity {
                    LlmEndpointAuthMode::ManagedIdentity
                } else {
                    LlmEndpointAuthMode::Unknown
                };
                let ev_ms = if delta.event_time_ms > 0 {
                    delta.event_time_ms
                } else {
                    now_ms
                };
                let fresh = u64::try_from(now_ms.saturating_sub(ev_ms).max(0) / 1000).unwrap_or(0);
                let mut missing = Vec::new();
                for req in [
                    "app_dependencies",
                    "mi_signin",
                    "vnet_flow",
                    "azure_diagnostics",
                ] {
                    if !delta
                        .observed_surfaces
                        .iter()
                        .any(|s| s.eq_ignore_ascii_case(req))
                    {
                        missing.push(format!("unobserved_surface:{req}"));
                    }
                }
                (
                    delta.operation_loop_depths.clone(),
                    delta.tool_target_count,
                    delta.vnet_flow_destinations.clone(),
                    delta.prompt_token_series.clone(),
                    delta.call_count_24h,
                    delta.est_prompt_tokens_24h,
                    delta.est_completion_tokens_24h,
                    delta.error_429_503_count_24h,
                    delta.p95_duration_ms,
                    eff_auth,
                    ev_ms,
                    fresh,
                    missing,
                )
            } else {
                (
                    Vec::new(),
                    0,
                    Vec::new(),
                    Vec::new(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    if has_managed_identity {
                        LlmEndpointAuthMode::ManagedIdentity
                    } else {
                        LlmEndpointAuthMode::Unknown
                    },
                    now_ms,
                    0,
                    if stale_delta_expired {
                        vec![String::from("stale_telemetry_delta_expired")]
                    } else {
                        vec![String::from("inventory_only_awaiting_log_analytics_delta")]
                    },
                )
            };

            workload_inputs.push(WorkloadTelemetryInput {
                host_resource_id: rec.neutral_id.clone(),
                display_name,
                subscription_id,
                resource_group,
                compute_kind,
                tags,
                mi_cognitive_audiences,
                env_key_names,
                dependency_targets,
                operation_loop_depths,
                tool_target_count,
                vnet_flow_destinations,
                prompt_token_series,
                call_count_24h,
                est_prompt_tokens_24h,
                est_completion_tokens_24h,
                error_429_503_count_24h,
                p95_duration_ms,
                auth_mode,
                effective_time_ms: now_ms,
                event_time_ms,
                recorded_time_ms: now_ms,
                freshness_seconds,
                missing_surfaces,
            });
        }
    }

    let batch = evaluate_tenant_ai_agents(
        &gpu_candidates,
        &workload_inputs,
        &policy_state.overrides,
        policy_state.default_rollout_mode,
        now_ms,
    );

    for gpu_ep in &batch.self_hosted_gpu_endpoints {
        if let Some(rec) = projected_by_id.get_mut(&gpu_ep.resource_id) {
            let gpu_profile =
                build_self_hosted_gpu_ontology_profile_json(gpu_ep, &batch.gpu_findings);
            if let Some(env_obj) = rec.envelope_json.as_object_mut() {
                env_obj.insert(String::from("self_hosted_llm_profile"), gpu_profile);
                let props_entry = env_obj
                    .entry(String::from("properties"))
                    .or_insert_with(|| Value::Object(Map::new()));
                if let Some(props_obj) = props_entry.as_object_mut() {
                    let inner_entry = props_obj
                        .entry(String::from("properties"))
                        .or_insert_with(|| Value::Object(Map::new()));
                    if let Some(inner_obj) = inner_entry.as_object_mut() {
                        inner_obj.insert(
                            String::from("self_hosted_llm_engine"),
                            Value::String(format!("{:?}", gpu_ep.serving_engine)),
                        );
                    }
                }
            }
            rec.compare_fingerprint = existing_row_fingerprint(&rec.envelope_json);
        }
    }

    let mut pending_edges: Vec<(String, String, String)> = Vec::new();
    for agent in &batch.agents {
        if agent.l3_privacy_excluded {
            continue;
        }
        for edge in &agent.ontology_edges {
            if edge.relation.eq_ignore_ascii_case("CALLS_LLM") {
                pending_edges.push((
                    agent.host_resource_id.clone(),
                    String::from("depends_on"),
                    edge.to_id.clone(),
                ));
            }
        }
        if let Some(rec) = projected_by_id.get_mut(&agent.host_resource_id) {
            let profile = build_agent_ontology_profile_json(agent);
            if let Some(env_obj) = rec.envelope_json.as_object_mut() {
                env_obj.insert(String::from("agent_profile"), profile);
                let props_entry = env_obj
                    .entry(String::from("properties"))
                    .or_insert_with(|| Value::Object(Map::new()));
                if let Some(props_obj) = props_entry.as_object_mut() {
                    let inner_entry = props_obj
                        .entry(String::from("properties"))
                        .or_insert_with(|| Value::Object(Map::new()));
                    if let Some(inner_obj) = inner_entry.as_object_mut() {
                        inner_obj.insert(
                            String::from("agent_profile_digest"),
                            Value::String(format!("{:016x}", agent.audit_digest_fnv1a)),
                        );
                    }
                }
            }
            rec.compare_fingerprint = existing_row_fingerprint(&rec.envelope_json);
        }
    }

    for (from_id, relation, to_id) in pending_edges {
        if from_id == to_id {
            continue;
        }
        if let (Some(src), Some(dst)) = (projected_by_id.get(&from_id), projected_by_id.get(&to_id))
        {
            links_set.insert(
                (from_id.clone(), relation.clone(), to_id.clone()),
                ProjectedLink {
                    from_id,
                    from_type: src.neutral_type.clone(),
                    link_type: relation,
                    to_id,
                    to_type: dst.neutral_type.clone(),
                },
            );
        }
    }

    batch
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_contracts::ai_agent_discovery::{
        AgentDetectionConfidence, AgentDiscoveryOverride, AgentRolloutMode,
    };
    use fdai_http_runtime::serde_json::json;

    #[test]
    fn enriches_host_resource_with_agent_and_gpu_profiles_without_inflating_count() {
        let mut projected = BTreeMap::new();
        let mut links = BTreeMap::new();

        let gpu_id = String::from("scope-abc/resource-group/rg-ai/compute.vm/vm-vllm-01");
        let gpu_env = json!({
            "name": "vm-vllm-01",
            "type": "compute.vm",
            "location": "koreacentral",
            "properties": {
                "subscriptionId": "sub-1",
                "resourceGroup": "rg-ai",
                "providerType": "microsoft.compute/virtualmachines",
                "tags": { "fdai-approved-llm-endpoint": "true" },
                "properties": {
                    "hardwareProfile": { "vmSize": "Standard_NC24ads_A100_v4" },
                    "containerImages": ["vllm/vllm-openai:v0.6.3-qwen2.5"],
                    "privateIpAddress": "10.24.3.15",
                    "exposedPorts": [8000]
                }
            }
        });
        projected.insert(
            gpu_id.clone(),
            ProjectedResource {
                neutral_id: gpu_id.clone(),
                neutral_type: String::from("compute.vm"),
                scope_prefix: String::from("scope-abc"),
                parent_id: None,
                provider_ref: gpu_id.clone(),
                compare_fingerprint: existing_row_fingerprint(&gpu_env),
                envelope_json: gpu_env,
            },
        );

        let app_id = String::from("scope-abc/resource-group/rg-ai/app-service/app-copilot-ops");
        let app_env = json!({
            "name": "app-copilot-ops",
            "type": "app-service",
            "location": "koreacentral",
            "properties": {
                "subscriptionId": "sub-1",
                "resourceGroup": "rg-ai",
                "providerType": "microsoft.web/sites",
                "identity": { "principalId": "mi-123" },
                "properties": {}
            }
        });
        let before_fp = existing_row_fingerprint(&app_env);
        projected.insert(
            app_id.clone(),
            ProjectedResource {
                neutral_id: app_id.clone(),
                neutral_type: String::from("app-service"),
                scope_prefix: String::from("scope-abc"),
                parent_id: None,
                provider_ref: app_id.clone(),
                compare_fingerprint: before_fp.clone(),
                envelope_json: app_env,
            },
        );

        let deltas = vec![WorkloadTelemetryDeltaRecord {
            resource_id: app_id.clone(),
            app_role_name: String::from("app-copilot-ops"),
            principal_id: String::new(),
            mi_cognitive_audiences: vec![String::from("https://cognitiveservices.azure.com")],
            dependency_targets: vec![String::from("10.24.3.15:8000")],
            operation_loop_depths: vec![4, 6],
            tool_target_count: 3,
            vnet_flow_destinations: vec![(String::from("10.24.3.15"), 8000, 120)],
            prompt_token_series: vec![400, 900, 1650, 2600],
            call_count_24h: 320,
            est_prompt_tokens_24h: 450_000,
            est_completion_tokens_24h: 95_000,
            error_429_503_count_24h: 0,
            p95_duration_ms: 820,
            auth_mode: LlmEndpointAuthMode::ManagedIdentity,
            event_time_ms: 1_700_000_000_000,
            observed_surfaces: vec![
                String::from("app_dependencies"),
                String::from("mi_signin"),
                String::from("vnet_flow"),
                String::from("azure_diagnostics"),
            ],
        }];

        let batch = enrich_projected_inventory_with_ai_agents_with_state(
            &mut projected,
            &mut links,
            &deltas,
            &AgentDiscoveryPolicyState::default(),
            1_700_000_005_000,
        );
        assert_eq!(projected.len(), 2, "must not inflate physical ontology_resource row count");
        assert_eq!(batch.self_hosted_gpu_endpoints.len(), 1);
        assert_eq!(batch.agents.len(), 1);
        assert_eq!(
            batch.agents[0].confidence,
            AgentDetectionConfidence::Confirmed,
            "behavioral telemetry delta must promote workload agent to Confirmed"
        );

        let gpu_rec = projected.get(&gpu_id).expect("gpu resource remains");
        assert!(
            gpu_rec.envelope_json.get("self_hosted_llm_profile").is_some(),
            "GPU open-weight host must receive self_hosted_llm_profile"
        );

        let app_rec = projected.get(&app_id).expect("app resource remains");
        assert!(app_rec.envelope_json.get("agent_profile").is_some());
        assert_ne!(app_rec.compare_fingerprint, before_fp);
        assert!(
            links.contains_key(&(app_id, String::from("depends_on"), gpu_id)),
            "must emit a depends_on ontology edge from host compute resource to GPU host"
        );
    }

    #[test]
    fn audited_override_and_l3_privacy_fail_closed_are_enforced() {
        let mut projected = BTreeMap::new();
        let mut links = BTreeMap::new();

        let restricted_id = String::from("scope-abc/resource-group/rg-sec/app-service/app-hr-bot");
        let env = json!({
            "name": "app-hr-bot",
            "type": "app-service",
            "location": "koreacentral",
            "properties": {
                "subscriptionId": "sub-1",
                "resourceGroup": "rg-sec",
                "providerType": "microsoft.web/sites",
                "tags": { "data-classification": "restricted", "workload": "ai-agent" },
                "properties": {
                    "envKeyNames": ["AZURE_OPENAI_ENDPOINT"],
                    "observedDependencyTargets": ["aoai.openai.azure.com:443"]
                }
            }
        });
        projected.insert(
            restricted_id.clone(),
            ProjectedResource {
                neutral_id: restricted_id.clone(),
                neutral_type: String::from("app-service"),
                scope_prefix: String::from("scope-abc"),
                parent_id: None,
                provider_ref: restricted_id.clone(),
                compare_fingerprint: existing_row_fingerprint(&env),
                envelope_json: env,
            },
        );

        let suppressed_id = String::from("scope-abc/resource-group/rg-ops/app-service/app-batch-etl");
        let etl_env = json!({
            "name": "app-batch-etl",
            "type": "app-service",
            "location": "koreacentral",
            "properties": {
                "subscriptionId": "sub-1",
                "resourceGroup": "rg-ops",
                "providerType": "microsoft.web/sites",
                "tags": { "workload": "ai-agent" },
                "properties": {
                    "envKeyNames": ["OPENAI_API_KEY"],
                    "observedDependencyTargets": ["api.openai.com:443"]
                }
            }
        });
        projected.insert(
            suppressed_id.clone(),
            ProjectedResource {
                neutral_id: suppressed_id.clone(),
                neutral_type: String::from("app-service"),
                scope_prefix: String::from("scope-abc"),
                parent_id: None,
                provider_ref: suppressed_id.clone(),
                compare_fingerprint: existing_row_fingerprint(&etl_env),
                envelope_json: etl_env,
            },
        );

        let policy_state = AgentDiscoveryPolicyState {
            default_rollout_mode: AgentRolloutMode::Promoted,
            overrides: vec![AgentDiscoveryOverride {
                override_id: String::from("ov-1"),
                target_resource_id: suppressed_id.clone(),
                disposition: AgentRolloutMode::OverriddenFalsePositive,
                actor_id: String::from("operator@example.com"),
                reason: String::from("Scheduled batch translation job"),
                expires_at_ms: 2_000_000_000_000,
            }],
        };

        let batch = enrich_projected_inventory_with_ai_agents_with_state(
            &mut projected,
            &mut links,
            &[],
            &policy_state,
            1_700_000_000_000,
        );
        let rec = projected.get(&restricted_id).expect("resource present");
        assert!(
            rec.envelope_json.get("agent_profile").is_none(),
            "L3 privacy-restricted workload must remain excluded fail-closed"
        );
        let etl_agent = batch
            .agents
            .iter()
            .find(|a| a.host_resource_id == suppressed_id)
            .expect("overridden workload preserved in audit batch");
        assert_eq!(
            etl_agent.rollout_mode,
            AgentRolloutMode::OverriddenFalsePositive
        );
        assert!(etl_agent.findings.iter().all(|f| f.shadow_only));
    }

    #[test]
    fn override_validation_is_fail_closed_and_generates_deterministic_id() {
        let mut policy = AgentDiscoveryPolicyState::default();
        assert!(apply_ai_agent_discovery_override_to_policy(
            &mut policy,
            AgentDiscoveryOverride {
                override_id: String::new(),
                target_resource_id: String::from("scope-abc/vm-1"),
                disposition: AgentRolloutMode::ApprovedInternalEndpoint,
                actor_id: String::new(),
                reason: String::from("missing actor"),
                expires_at_ms: 0,
            }
        )
        .is_err());
        assert!(apply_ai_agent_discovery_override_to_policy(
            &mut policy,
            AgentDiscoveryOverride {
                override_id: String::new(),
                target_resource_id: String::from("scope-abc/vm-1"),
                disposition: AgentRolloutMode::ApprovedInternalEndpoint,
                actor_id: String::from("owner@contoso.test"),
                reason: String::from("Approved GPU server"),
                expires_at_ms: 0,
            }
        )
        .is_ok());
        assert_eq!(policy.overrides.len(), 1);
        assert!(policy.overrides[0].override_id.starts_with("ov-"));
    }

    #[test]
    fn merges_multi_surface_deltas_by_principal_id_and_dest_ip_and_detects_aks_second_gpu_pool() {
        let mut projected = BTreeMap::new();
        let mut links = BTreeMap::new();
        let now_ms = 1_700_000_000_000_i64;

        let aks_gpu_id = String::from("scope-sub2/resource-group/rg-ml/kubernetes/aks-multi-pool");
        let aks_env = json!({
            "name": "aks-multi-pool",
            "type": "kubernetes",
            "location": "koreacentral",
            "properties": {
                "subscriptionId": "sub-2",
                "resourceGroup": "rg-ml",
                "providerType": "microsoft.containerservice/managedclusters",
                "properties": {
                    "agentPoolProfiles": [
                        { "name": "system", "vmSize": "Standard_D4s_v5", "count": 3 },
                        { "name": "gpupool", "vmSize": "Standard_NC24ads_A100_v4", "count": 2 }
                    ],
                    "privateIpAddress": "10.30.1.9",
                    "exposedPorts": [8000]
                }
            }
        });
        projected.insert(
            aks_gpu_id.clone(),
            ProjectedResource {
                neutral_id: aks_gpu_id.clone(),
                neutral_type: String::from("kubernetes"),
                scope_prefix: String::from("scope-sub2"),
                parent_id: None,
                provider_ref: aks_gpu_id.clone(),
                compare_fingerprint: existing_row_fingerprint(&aks_env),
                envelope_json: aks_env,
            },
        );

        let ca_id = String::from("scope-sub2/resource-group/rg-ml/container-app/ca-orchestrator");
        let ca_env = json!({
            "name": "ca-orchestrator",
            "type": "container-app",
            "location": "koreacentral",
            "properties": {
                "subscriptionId": "sub-2",
                "resourceGroup": "rg-ml",
                "providerType": "microsoft.app/containerapps",
                "identity": { "principalId": "mi-caller-sub2-999" },
                "properties": {
                    "template": {
                        "containers": [
                            { "name": "proxy", "image": "nginx:1.27", "env": [{ "name": "PORT" }] },
                            { "name": "agent", "image": "contoso/agent:1.0", "env": [{ "name": "VLLM_BASE_URL" }] }
                        ]
                    }
                }
            }
        });
        projected.insert(
            ca_id.clone(),
            ProjectedResource {
                neutral_id: ca_id.clone(),
                neutral_type: String::from("container-app"),
                scope_prefix: String::from("scope-sub2"),
                parent_id: None,
                provider_ref: ca_id.clone(),
                compare_fingerprint: existing_row_fingerprint(&ca_env),
                envelope_json: ca_env,
            },
        );

        let deltas = vec![
            WorkloadTelemetryDeltaRecord {
                principal_id: String::from("mi-caller-sub2-999"),
                mi_cognitive_audiences: vec![String::from("Azure OpenAI")],
                auth_mode: LlmEndpointAuthMode::ManagedIdentity,
                event_time_ms: now_ms - 5_000,
                observed_surfaces: vec![String::from("mi_signin")],
                ..Default::default()
            },
            WorkloadTelemetryDeltaRecord {
                app_role_name: String::from("sub-2/rg-ml/ca-orchestrator"),
                vnet_flow_destinations: vec![(String::from("10.30.1.9"), 8000, 35)],
                event_time_ms: now_ms - 4_000,
                observed_surfaces: vec![String::from("vnet_flow")],
                ..Default::default()
            },
            WorkloadTelemetryDeltaRecord {
                app_role_name: String::from("ca-orchestrator"),
                operation_loop_depths: vec![3, 4],
                tool_target_count: 2,
                call_count_24h: 88,
                event_time_ms: now_ms - 3_000,
                observed_surfaces: vec![String::from("app_dependencies")],
                ..Default::default()
            },
        ];

        let batch = enrich_projected_inventory_with_ai_agents_with_state(
            &mut projected,
            &mut links,
            &deltas,
            &AgentDiscoveryPolicyState::default(),
            now_ms,
        );
        assert_eq!(batch.self_hosted_gpu_endpoints.len(), 1);
        assert_eq!(batch.self_hosted_gpu_endpoints[0].provider_sku, "Standard_NC24ads_A100_v4");
        assert!(!batch.self_hosted_gpu_endpoints[0].is_single_instance);
        let agent = batch.agents.iter().find(|a| a.host_resource_id == ca_id);
        assert!(agent.is_some());
        if let Some(a) = agent {
            assert_eq!(a.confidence, AgentDetectionConfidence::Confirmed);
            assert!(a.evidence.iter().any(|e| e.signal_kind == "mi_cognitive_token_signin"));
            assert!(a.evidence.iter().any(|e| e.signal_kind == "vnet_flow_to_self_hosted_gpu"));
            assert!(a.evidence.iter().any(|e| e.signal_kind == "llm_env_key_names"));
        }
        assert!(links.contains_key(&(ca_id, String::from("depends_on"), aks_gpu_id)));
    }
}
