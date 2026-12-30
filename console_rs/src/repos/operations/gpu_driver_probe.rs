// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Safe Zero-Touch-First NVIDIA GPU driver provenance merger, passive observation ingest,
//! and Opt-In Tier 4 HITL read-only probe repository for `/api/v1/operations/gpu/*`.

use crate::db::{cell_str, DbHandle};
use fdai_contracts::aks_outbound_connector::sha256_hex;
use fdai_domain_core::gpu_driver_verification::{
    build_tier4_audit_record, build_tier4_dry_run_plan, evaluate_tier4_probe_guards,
    extract_gpu_driver_from_dcgm_metrics, extract_gpu_driver_from_defender_arg_rows,
    extract_gpu_driver_from_log_analytics_tables, extract_gpu_extension_signal_from_arm_doc,
    merge_gpu_driver_observations, parse_strict_nvidia_driver_version, parse_tier4_probe_stdout,
    GpuDriverEpistemicState, GpuDriverObservation, GpuDriverSourceTier, Tier4AuditPhase,
    Tier4GuardDecision, Tier4ProbeApprovalRequest, Tier4ProbePolicy, Tier4ProbeTarget,
    DEFAULT_OBSERVATION_TTL_SECS, TIER4_COOLDOWN_SECS, TIER4_LINUX_WHITELIST_CMD,
    TIER4_MAX_BLAST_RADIUS_VMS, TIER4_MAX_TIMEOUT_SECS, TIER4_WINDOWS_WHITELIST_CMD,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub const GPU_PROBE_POLICY_KV_KEY: &str = "settings:operations:gpu-driver-probe-policy:v1";

/// Parses a `state_kv` GPU observation row into a typed `GpuDriverObservation` when it carries
/// driver provenance metadata or a strictly valid kernel driver version.
#[must_use]
pub fn parse_gpu_driver_observation_from_kv_row(
    key: &str,
    parsed: &Value,
    updated_at: &str,
    age_secs: i64,
) -> Option<GpuDriverObservation> {
    let detail = parsed.get("detail").unwrap_or(parsed);
    let raw_tier = detail
        .get("source_tier")
        .and_then(Value::as_str)
        .or_else(|| detail.get("source").and_then(Value::as_str))
        .unwrap_or("");
    let source_tier = if !raw_tier.is_empty() {
        GpuDriverSourceTier::parse_lossy(raw_tier)
    } else if key.contains("tier0_defender_arg") {
        GpuDriverSourceTier::Tier0DefenderArg
    } else if key.contains("tier1_log_analytics") {
        GpuDriverSourceTier::Tier1LogAnalytics
    } else if key.contains("tier4_opt_in_hitl_probe") {
        GpuDriverSourceTier::Tier4OptInHitlProbe
    } else {
        GpuDriverSourceTier::Tier2DcgmPrometheus
    };

    let raw_driver = detail
        .get("driver_version")
        .or_else(|| detail.get("nvidia_driver_version"))
        .and_then(Value::as_str);
    let driver_version = if source_tier.is_authoritative_driver_source() {
        raw_driver.and_then(parse_strict_nvidia_driver_version)
    } else {
        None
    };
    let extension_version = detail
        .get("extension_version")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);

    if driver_version.is_none() && extension_version.is_none() {
        return None;
    }

    let resource_ref = detail
        .get("resource_ref")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let vm_name = detail
        .get("vm_name")
        .or_else(|| detail.get("gpu_id"))
        .and_then(Value::as_str)
        .unwrap_or(key)
        .trim()
        .to_string();
    let source_provider = detail
        .get("source_provider")
        .or_else(|| detail.get("source"))
        .and_then(Value::as_str)
        .unwrap_or(source_tier.as_str())
        .trim()
        .to_string();
    let observed_at = detail
        .get("observed_at")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(updated_at)
        .to_string();
    let ttl = detail
        .get("freshness_ttl_seconds")
        .and_then(Value::as_i64)
        .filter(|&v| v > 0)
        .unwrap_or(DEFAULT_OBSERVATION_TTL_SECS);
    let read_only = detail
        .get("read_only")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let vm_touched = detail
        .get("vm_touched")
        .and_then(Value::as_bool)
        .unwrap_or_else(|| source_tier.touches_vm());
    let provenance_summary = detail
        .get("provenance_summary")
        .and_then(Value::as_str)
        .unwrap_or(source_tier.display_label_en())
        .to_string();
    let cuda_version = detail
        .get("cuda_version")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let gpu_model = detail
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);

    Some(GpuDriverObservation {
        resource_ref,
        vm_name,
        driver_version,
        cuda_version,
        extension_version,
        gpu_model,
        source_tier,
        source_provider,
        observed_at,
        age_seconds: age_secs.max(0),
        freshness_ttl_seconds: ttl,
        read_only,
        vm_touched,
        provenance_summary,
    })
}

/// Enriches discovered GPU nodes with merged multi-source provenance (Tiers 0-4),
/// Tier 3 ARM extension auxiliary signals (never patched), freshness TTL, and
/// fail-closed `conflicting_evidence` protection.
pub fn enrich_gpu_nodes_with_driver_provenance(
    nodes: &mut [Value],
    observations: &[GpuDriverObservation],
    arm_docs_by_ref: &BTreeMap<String, Value>,
    opt_in_enabled: bool,
) {
    for node in nodes.iter_mut() {
        let Some(obj) = node.as_object_mut() else {
            continue;
        };
        let resource_ref = obj
            .get("resource_ref")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let resource_ref_low = resource_ref.to_ascii_lowercase();
        let gpu_id = obj
            .get("gpu_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let gpu_id_low = gpu_id.to_ascii_lowercase();
        let observed_at = obj
            .get("observed_at")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        let mut matching: Vec<GpuDriverObservation> = observations
            .iter()
            .filter(|obs| {
                let ref_match = !resource_ref_low.is_empty()
                    && !obs.resource_ref.is_empty()
                    && obs.resource_ref.eq_ignore_ascii_case(&resource_ref_low);
                let name_match = !gpu_id_low.is_empty()
                    && !obs.vm_name.is_empty()
                    && obs.vm_name.eq_ignore_ascii_case(&gpu_id_low);
                ref_match || name_match
            })
            .cloned()
            .collect();

        // Backfill ARM inventory metadata (power_state, vm_size, os_type, location, resource_group)
        // when a passive state_kv observation shadowed the ARM inventory row, so stopped/deallocated
        // VMs are NEVER misclassified as running by Tier 4 guards.
        if let Some(arm_doc) = arm_docs_by_ref.get(&resource_ref_low) {
            let needs_str = |m: &serde_json::Map<String, Value>, k: &str| {
                m.get(k)
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .is_none_or(str::is_empty)
            };
            let arm_sku = super::part1_parse_json_cell::extract_gpu_vm_sku(arm_doc);
            if needs_str(obj, "vm_size") && !arm_sku.is_empty() {
                obj.insert(String::from("vm_size"), json!(arm_sku));
                if let Some(arm_model) = super::part1_parse_json_cell::infer_azure_gpu_model(&arm_sku)
                {
                    let cur_model = obj.get("model").and_then(Value::as_str).unwrap_or("");
                    if cur_model.is_empty() || cur_model.eq_ignore_ascii_case("NVIDIA GPU") {
                        obj.insert(String::from("model"), json!(arm_model));
                    }
                }
            }
            let arm_power = super::part1_parse_json_cell::extract_vm_power_state(arm_doc);
            if needs_str(obj, "power_state") && !arm_power.is_empty() {
                if super::part1_parse_json_cell::is_vm_power_state_stopped(&arm_power) {
                    obj.insert(String::from("collector_status"), json!("stopped"));
                }
                obj.insert(String::from("power_state"), json!(arm_power));
            }
            if needs_str(obj, "os_type") {
                let o1 = super::part1_parse_json_cell::str_field(
                    arm_doc,
                    &["properties", "properties", "storageProfile", "osDisk", "osType"],
                );
                let os = if !o1.is_empty() {
                    o1
                } else {
                    super::part1_parse_json_cell::str_field(
                        arm_doc,
                        &["properties", "storageProfile", "osDisk", "osType"],
                    )
                };
                if !os.is_empty() {
                    obj.insert(String::from("os_type"), json!(os));
                }
            }
            if needs_str(obj, "location") {
                let loc = super::part1_parse_json_cell::str_field(arm_doc, &["location"]);
                if !loc.is_empty() {
                    obj.insert(String::from("location"), json!(loc));
                }
            }
            if needs_str(obj, "resource_group") {
                let rg = super::part1_parse_json_cell::str_field(arm_doc, &["properties", "resourceGroup"]);
                if !rg.is_empty() {
                    obj.insert(String::from("resource_group"), json!(rg));
                }
            }
            // Attach Tier 3 ARM VM Extension auxiliary signal when present (strictly signal-only).
            if let Some(ext_obs) = extract_gpu_extension_signal_from_arm_doc(
                arm_doc,
                &resource_ref,
                &gpu_id,
                &observed_at,
            ) {
                matching.push(ext_obs);
            }
        }

        let merged = merge_gpu_driver_observations(&matching, DEFAULT_OBSERVATION_TTL_SECS);

        // Enforce fail-closed driver_version: cleared on conflict, staleness, or Tier 3 only.
        match &merged.primary_driver_version {
            Some(ver) => {
                obj.insert(String::from("driver_version"), json!(ver));
            }
            None => {
                if matches!(
                    merged.epistemic_state,
                    GpuDriverEpistemicState::ConflictingEvidence
                        | GpuDriverEpistemicState::StaleEvidence
                ) || merged.extension_signal_only
                {
                    obj.insert(String::from("driver_version"), Value::Null);
                }
            }
        }
        if let Some(ref cuda) = merged.primary_cuda_version {
            obj.insert(String::from("cuda_version"), json!(cuda));
        }

        obj.insert(
            String::from("driver_provenance"),
            json!({
                "epistemic_state": merged.epistemic_state.as_str(),
                "source_tier": merged.primary_source_tier.map(GpuDriverSourceTier::as_str),
                "source_tier_label": merged.primary_source_tier.map(GpuDriverSourceTier::display_label_en),
                "source_provider": merged.primary_source_provider,
                "read_only": merged.read_only,
                "vm_touched": merged.vm_touched,
                "freshness_ttl_seconds": merged.freshness_ttl_seconds,
                "oldest_age_seconds": merged.oldest_age_seconds,
                "extension_signal_only": merged.extension_signal_only,
                "extension_version": merged.extension_version,
                "verified_sources": merged.verified_sources,
                "conflicting_sources": merged.conflicting_sources,
                "stale_sources": merged.stale_sources,
                "tier4_opt_in_enabled": opt_in_enabled,
                "auto_patch_disabled": true,
                "auto_reboot_disabled": true
            }),
        );
    }
}

/// Loads Tier 4 Opt-In probe policy from `state_kv`. Always defaults to `opt_in_enabled = false`.
pub async fn load_tier4_probe_policy(db: &DbHandle) -> Tier4ProbePolicy {
    if !db.is_configured() {
        return Tier4ProbePolicy::default();
    }
    let sql = format!(
        "SELECT value::text FROM state_kv WHERE key = '{}' LIMIT 1",
        GPU_PROBE_POLICY_KV_KEY
    );
    let Ok(res) = db.query_single_readonly(&sql).await else {
        return Tier4ProbePolicy::default();
    };
    let Some(row) = res.rows.first() else {
        return Tier4ProbePolicy::default();
    };
    let raw = cell_str(row, 0);
    serde_json::from_str::<Tier4ProbePolicy>(&raw)
        .map(|mut p| {
            p.max_blast_radius_vms = p.max_blast_radius_vms.clamp(1, TIER4_MAX_BLAST_RADIUS_VMS);
            p.cooldown_secs = p.cooldown_secs.max(TIER4_COOLDOWN_SECS);
            p.timeout_secs = p.timeout_secs.clamp(1, TIER4_MAX_TIMEOUT_SECS);
            p.require_distinct_approver = true;
            p.skip_stopped_vms = true;
            p
        })
        .unwrap_or_default()
}

/// Loads recent 2-phase Tier 4 probe audit records from `state_kv`.
pub async fn load_recent_tier4_audit_records(db: &DbHandle, limit: usize) -> Vec<Value> {
    if !db.is_configured() {
        return Vec::new();
    }
    let lim = limit.clamp(1, 50);
    let sql = format!(
        "SELECT value::text FROM state_kv WHERE key LIKE 'runtime:gpu-probe-audit:%' \
         ORDER BY updated_at DESC LIMIT {lim}"
    );
    let Ok(res) = db.query_single_readonly(&sql).await else {
        return Vec::new();
    };
    res.rows
        .iter()
        .filter_map(|row| serde_json::from_str::<Value>(&cell_str(row, 0)).ok())
        .collect()
}

/// Builds the read-only safety policy & 5-tier transparency contract for `/api/v1/operations/gpu/driver-policy`.
#[must_use]
pub fn build_gpu_driver_safety_policy_summary(
    policy: &Tier4ProbePolicy,
    recent_audits: &[Value],
) -> Value {
    json!({
        "schema_version": "fdai.operations.gpu_driver_safety_policy.v1",
        "zero_touch_first": true,
        "execution_authority": false,
        "auto_patch_disabled": true,
        "auto_reboot_disabled": true,
        "auto_agent_install_disabled": true,
        "freshness_ttl_seconds": DEFAULT_OBSERVATION_TTL_SECS,
        "collection_tiers": [
            {
                "tier": "tier0_defender_arg",
                "rank": 0,
                "name": "Defender for Cloud ARG (securityresources)",
                "vm_touched": false,
                "read_only": true,
                "authoritative_driver_version": true,
                "default_enabled": true
            },
            {
                "tier": "tier1_log_analytics",
                "rank": 1,
                "name": "Azure Monitor Log Analytics (ConfigurationData / Syslog)",
                "vm_touched": false,
                "read_only": true,
                "authoritative_driver_version": true,
                "default_enabled": true
            },
            {
                "tier": "tier2_dcgm_prometheus",
                "rank": 2,
                "name": "DCGM Exporter / Prometheus Telemetry",
                "vm_touched": false,
                "read_only": true,
                "authoritative_driver_version": true,
                "default_enabled": true
            },
            {
                "tier": "tier3_arm_extension_signal",
                "rank": 3,
                "name": "ARM VM Extension (NvidiaGpuDriverLinux/Windows)",
                "vm_touched": false,
                "read_only": true,
                "authoritative_driver_version": false,
                "default_enabled": true,
                "safety_note": "Extension handler version (1.x) != kernel driver version (550.x); never certifies patched state"
            },
            {
                "tier": "tier4_opt_in_hitl_probe",
                "rank": 4,
                "name": "Opt-In HITL Read-Only 1-Line Probe (nvidia-smi)",
                "vm_touched": true,
                "read_only": true,
                "authoritative_driver_version": true,
                "default_enabled": false,
                "opt_in_enabled": policy.opt_in_enabled
            }
        ],
        "tier4_policy": policy,
        "tier4_safety_guards": {
            "guard_1_opt_in_default_off": !policy.opt_in_enabled,
            "guard_2_whitelisted_commands": {
                "linux": TIER4_LINUX_WHITELIST_CMD,
                "windows": TIER4_WINDOWS_WHITELIST_CMD
            },
            "guard_3_dry_run_digest_required": true,
            "guard_4_distinct_approver_vs_executor": policy.require_distinct_approver,
            "guard_5_skip_stopped_vms": policy.skip_stopped_vms,
            "guard_6_caps": {
                "max_blast_radius_vms": policy.max_blast_radius_vms,
                "cooldown_secs": policy.cooldown_secs,
                "max_timeout_secs": policy.timeout_secs
            },
            "guard_7_strict_stdout_sanitization_and_two_phase_audit": true
        },
        "recent_audits": recent_audits
    })
}

fn collect_targets_from_gpu_nodes(
    nodes: &[Value],
    requested_vm_ids: &[String],
    last_probe_ages: &BTreeMap<String, i64>,
) -> Vec<Tier4ProbeTarget> {
    let filter_set: Vec<String> = requested_vm_ids
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    let mut targets = Vec::new();
    for node in nodes {
        let vendor = node.get("gpu_vendor").and_then(Value::as_str).unwrap_or("");
        let model = node.get("model").and_then(Value::as_str).unwrap_or("");
        if !vendor.eq_ignore_ascii_case("nvidia") && !model.to_ascii_lowercase().contains("nvidia")
        {
            continue;
        }
        let vm_name = node
            .get("gpu_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let resource_ref = node
            .get("resource_ref")
            .and_then(Value::as_str)
            .unwrap_or(&vm_name)
            .trim()
            .to_string();
        if vm_name.is_empty() {
            continue;
        }
        if !filter_set.is_empty()
            && !filter_set.iter().any(|f| {
                f == &vm_name.to_ascii_lowercase() || f == &resource_ref.to_ascii_lowercase()
            })
        {
            continue;
        }
        let os_type = node
            .get("os_type")
            .and_then(Value::as_str)
            .unwrap_or("Linux")
            .to_string();
        let power_state = node
            .get("power_state")
            .and_then(Value::as_str)
            .unwrap_or("PowerState/running")
            .to_string();
        let last_probe_age_secs = last_probe_ages
            .get(&resource_ref.to_ascii_lowercase())
            .or_else(|| last_probe_ages.get(&vm_name.to_ascii_lowercase()))
            .copied();

        targets.push(Tier4ProbeTarget {
            resource_ref,
            vm_name,
            os_type,
            power_state,
            last_probe_age_secs,
        });
    }
    targets
}

async fn load_tier4_last_probe_ages(db: &DbHandle) -> BTreeMap<String, i64> {
    let mut ages = BTreeMap::new();
    if !db.is_configured() {
        return ages;
    }
    let sql = "SELECT value::text, EXTRACT(EPOCH FROM (NOW() - updated_at))::bigint \
               FROM state_kv WHERE key LIKE 'runtime:gpu-observation:driver:tier4_opt_in_hitl_probe:%' \
               ORDER BY updated_at DESC LIMIT 100";
    let Ok(res) = db.query_single_readonly(sql).await else {
        return ages;
    };
    for row in &res.rows {
        let raw = cell_str(row, 0);
        let age = crate::db::cell_i64(row, 1).unwrap_or(0).max(0);
        if let Ok(val) = serde_json::from_str::<Value>(&raw) {
            let detail = val.get("detail").unwrap_or(&val);
            if let Some(r) = detail.get("resource_ref").and_then(Value::as_str) {
                ages.entry(r.to_ascii_lowercase()).or_insert(age);
            }
            if let Some(v) = detail.get("vm_name").and_then(Value::as_str) {
                ages.entry(v.to_ascii_lowercase()).or_insert(age);
            }
        }
    }
    ages
}

/// Generates a zero-execution Tier 4 Dry-Run preview for requested GPU VMs.
pub async fn run_tier4_dry_run_preview(
    db: &DbHandle,
    requested_vm_ids: &[String],
    requested_timeout_secs: Option<u64>,
) -> Value {
    let policy = load_tier4_probe_policy(db).await;
    let obs_val = super::fetch_gpu_observations(db).await;
    let nodes = obs_val
        .get("nodes")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let ages = load_tier4_last_probe_ages(db).await;
    let targets = collect_targets_from_gpu_nodes(nodes, requested_vm_ids, &ages);
    let plan = build_tier4_dry_run_plan(&policy, &targets, requested_timeout_secs);
    json!({
        "ok": true,
        "dry_run_only": true,
        "vm_touched": false,
        "execution_authority": false,
        "plan": plan,
        "safety_guarantees": {
            "read_only": true,
            "no_reboot": true,
            "no_driver_mutation": true,
            "raw_stdout_discarded": true,
            "two_phase_audit_required": true
        }
    })
}

/// Evaluates all 7 Tier 4 safety guards, persists 2-phase audit records, and when valid
/// sanitized `nvidia-smi` stdout is supplied by an authorized executor, persists verified
/// driver observations into `state_kv`.
pub async fn execute_tier4_probe_with_guards(
    db: &DbHandle,
    body: &Value,
    authenticated_actor: &str,
) -> (u16, Value) {
    let policy = load_tier4_probe_policy(db).await;
    let requested_vm_ids: Vec<String> = body
        .get("targets")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let timeout_secs = body
        .get("timeout_secs")
        .and_then(Value::as_u64)
        .unwrap_or(policy.timeout_secs);
    let obs_val = super::fetch_gpu_observations(db).await;
    let nodes = obs_val
        .get("nodes")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let ages = load_tier4_last_probe_ages(db).await;
    let targets = collect_targets_from_gpu_nodes(nodes, &requested_vm_ids, &ages);
    let plan = build_tier4_dry_run_plan(&policy, &targets, Some(timeout_secs));

    // Fail-closed identity binding: body `approved_by` MUST NOT spoof another human identity.
    if let Some(claimed_approver) = body
        .get("approved_by")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if !claimed_approver.eq_ignore_ascii_case(authenticated_actor.trim()) {
            return (
                403,
                json!({
                    "ok": false,
                    "fail_closed": true,
                    "code": "approver_identity_spoofing_blocked",
                    "reason": "approved_by must match the cryptographically authenticated operator identity"
                }),
            );
        }
    }
    let executor_identity = body
        .get("executor_identity")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.chars().any(char::is_control))
        .unwrap_or("fdai-gpu-probe-executor")
        .to_string();

    let approval = Tier4ProbeApprovalRequest {
        dry_run_digest: body
            .get("dry_run_digest")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        requested_by: body
            .get("requested_by")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(authenticated_actor)
            .to_string(),
        approved_by: authenticated_actor.trim().to_string(),
        executor_identity,
        approval_reason: body
            .get("approval_reason")
            .and_then(Value::as_str)
            .unwrap_or("NVIDIA GPU driver CVE verification")
            .to_string(),
        command_override: body
            .get("command_override")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        timeout_secs,
    };

    let now_iso = fdai_http_runtime::format_utc_rfc3339_now();
    let decision = evaluate_tier4_probe_guards(&policy, &plan, &approval);

    match decision {
        Tier4GuardDecision::Denied { code, reason } => {
            let audit = build_tier4_audit_record(
                Tier4AuditPhase::Phase2Denied,
                &plan,
                &approval,
                &code,
                BTreeMap::new(),
                &now_iso,
            );
            let audit_key = format!("runtime:gpu-probe-audit:{}:denied", audit.audit_id);
            let _ = db
                .upsert_threat_telemetry_kv(&audit_key, &json!(audit).to_string())
                .await;
            (
                403,
                json!({
                    "ok": false,
                    "fail_closed": true,
                    "code": code,
                    "reason": reason,
                    "audit": audit
                }),
            )
        }
        Tier4GuardDecision::SkippedAllStopped { skipped_vms } => {
            let audit = build_tier4_audit_record(
                Tier4AuditPhase::Phase2CompletedVerified,
                &plan,
                &approval,
                "skipped_all_stopped",
                BTreeMap::new(),
                &now_iso,
            );
            let audit_key = format!("runtime:gpu-probe-audit:{}:skipped", audit.audit_id);
            let _ = db
                .upsert_threat_telemetry_kv(&audit_key, &json!(audit).to_string())
                .await;
            (
                200,
                json!({
                    "ok": true,
                    "status": "skipped_all_stopped",
                    "vm_touched": false,
                    "skipped_stopped_vms": skipped_vms,
                    "audit": audit
                }),
            )
        }
        Tier4GuardDecision::Allowed {
            eligible_count,
            skipped_stopped_count,
        } => {
            // Phase 1 audit reservation BEFORE any stdout parsing or observation storage.
            let phase1 = build_tier4_audit_record(
                Tier4AuditPhase::Phase1PreExecutionReserved,
                &plan,
                &approval,
                "phase1_reserved",
                BTreeMap::new(),
                &now_iso,
            );
            let p1_key = format!("runtime:gpu-probe-audit:{}:phase1", phase1.audit_id);
            let _ = db
                .upsert_threat_telemetry_kv(&p1_key, &json!(phase1).to_string())
                .await;

            // Process strict sanitized stdout if supplied by the authorized executor bridge.
            let Some(stdout_map) = body.get("probe_stdout_by_vm").and_then(Value::as_object) else {
                return (
                    202,
                    json!({
                        "ok": true,
                        "status": "approved_awaiting_executor_dispatch",
                        "eligible_count": eligible_count,
                        "skipped_stopped_count": skipped_stopped_count,
                        "phase1_audit": phase1,
                        "whitelisted_commands": plan.whitelisted_commands
                    }),
                );
            };

            let mut observed_versions = BTreeMap::new();
            let mut parse_errors = BTreeMap::new();
            for target in &plan.eligible_targets {
                let Some(raw_out) = stdout_map
                    .get(&target.vm_name)
                    .or_else(|| stdout_map.get(&target.resource_ref))
                    .and_then(Value::as_str)
                else {
                    continue;
                };
                match parse_tier4_probe_stdout(raw_out) {
                    Ok(rows) => {
                        let (ver, gpu_model) = &rows[0];
                        observed_versions.insert(target.vm_name.clone(), ver.clone());
                        let key_seed = format!(
                            "{}:{}",
                            GpuDriverSourceTier::Tier4OptInHitlProbe.as_str(),
                            target.resource_ref.to_ascii_lowercase()
                        );
                        let kv_key = format!(
                            "runtime:gpu-observation:driver:tier4_opt_in_hitl_probe:{}",
                            &sha256_hex(key_seed.as_bytes())[..16]
                        );
                        let kv_payload = json!({
                            "schema_version": "fdai.gpu.driver_observation.v1",
                            "detail": {
                                "gpu_id": target.vm_name,
                                "vm_name": target.vm_name,
                                "model": gpu_model,
                                "driver_version": ver,
                                "source": "opt_in_hitl_readonly_probe",
                                "source_tier": GpuDriverSourceTier::Tier4OptInHitlProbe.as_str(),
                                "source_provider": "azure_vm_run_command_readonly_whitelist",
                                "resource_ref": target.resource_ref,
                                "collector_status": "ready",
                                "evidence_origin": "tier4_opt_in_hitl_probe",
                                "read_only": true,
                                "vm_touched": true,
                                "freshness_ttl_seconds": DEFAULT_OBSERVATION_TTL_SECS,
                                "provenance_summary": "Opt-In HITL approved 1-line read-only nvidia-smi query (raw stdout discarded)",
                                "observed_at": now_iso,
                                "audit_id": phase1.audit_id,
                                "approved_by": approval.approved_by,
                                "executor_identity": approval.executor_identity,
                                "agent_path": ["Huginn", "Heimdall", "Thor"]
                            }
                        });
                        let _ = db
                            .upsert_threat_telemetry_kv(&kv_key, &kv_payload.to_string())
                            .await;
                    }
                    Err(e) => {
                        parse_errors.insert(target.vm_name.clone(), e);
                    }
                }
            }

            let phase2_kind = if parse_errors.is_empty() && !observed_versions.is_empty() {
                Tier4AuditPhase::Phase2CompletedVerified
            } else {
                Tier4AuditPhase::Phase2Failed
            };
            let phase2 = build_tier4_audit_record(
                phase2_kind,
                &plan,
                &approval,
                if parse_errors.is_empty() {
                    "completed_verified"
                } else {
                    "stdout_sanitization_failed"
                },
                observed_versions.clone(),
                &now_iso,
            );
            let p2_key = format!("runtime:gpu-probe-audit:{}:phase2", phase2.audit_id);
            let _ = db
                .upsert_threat_telemetry_kv(&p2_key, &json!(phase2).to_string())
                .await;

            let status_code = if parse_errors.is_empty() { 200 } else { 422 };
            (
                status_code,
                json!({
                    "ok": parse_errors.is_empty(),
                    "observed_versions": observed_versions,
                    "parse_errors": parse_errors,
                    "raw_stdout_discarded": true,
                    "phase1_audit": phase1,
                    "phase2_audit": phase2
                }),
            )
        }
    }
}

/// Passive Zero-Touch observation ingest endpoint handler (Tier 0 Defender ARG, Tier 1 Log Analytics,
/// or Tier 2 DCGM / Prometheus text/JSON). Strictly validates driver versions and rejects invalid data.
pub async fn ingest_passive_gpu_driver_observation(db: &DbHandle, body: &Value) -> (u16, Value) {
    let source_kind = body
        .get("source_kind")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let now_iso = fdai_http_runtime::format_utc_rfc3339_now();

    let observations: Vec<GpuDriverObservation> = match source_kind.as_str() {
        "defender_arg" | "tier0_defender_arg" => {
            let rows = body
                .get("rows")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            extract_gpu_driver_from_defender_arg_rows(rows, &now_iso)
        }
        "log_analytics" | "tier1_log_analytics" => {
            extract_gpu_driver_from_log_analytics_tables(body, &now_iso)
        }
        "dcgm_prometheus" | "tier2_dcgm_prometheus" => {
            let resource_ref = body
                .get("resource_ref")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let vm_name = body
                .get("vm_name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let metrics_text = body
                .get("metrics_text")
                .and_then(Value::as_str)
                .unwrap_or("");
            if resource_ref.is_empty() || vm_name.is_empty() || metrics_text.is_empty() {
                return (
                    400,
                    json!({
                        "ok": false,
                        "error": "resource_ref, vm_name, and metrics_text are required for dcgm_prometheus ingest"
                    }),
                );
            }
            extract_gpu_driver_from_dcgm_metrics(metrics_text, resource_ref, vm_name, &now_iso)
        }
        _ => {
            return (
                400,
                json!({
                    "ok": false,
                    "error": "unsupported source_kind (allowed: defender_arg, log_analytics, dcgm_prometheus)"
                }),
            );
        }
    };

    if observations.is_empty() {
        return (
            422,
            json!({
                "ok": false,
                "accepted": 0,
                "error": "no strictly valid NVIDIA kernel driver versions found (1.x extension versions and malformed strings are rejected)"
            }),
        );
    }

    let mut stored = 0usize;
    for obs in &observations {
        let Some(ref ver) = obs.driver_version else {
            continue;
        };
        let key_seed = format!(
            "{}:{}",
            obs.source_tier.as_str(),
            obs.resource_ref.to_ascii_lowercase()
        );
        let kv_key = format!(
            "runtime:gpu-observation:driver:{}:{}",
            obs.source_tier.as_str(),
            &sha256_hex(key_seed.as_bytes())[..16]
        );
        let payload = json!({
            "schema_version": "fdai.gpu.driver_observation.v1",
            "detail": {
                "gpu_id": obs.vm_name,
                "vm_name": obs.vm_name,
                "model": obs.gpu_model.clone().unwrap_or_else(|| String::from("NVIDIA GPU")),
                "driver_version": ver,
                "cuda_version": obs.cuda_version,
                "source": obs.source_provider,
                "source_tier": obs.source_tier.as_str(),
                "source_provider": obs.source_provider,
                "resource_ref": obs.resource_ref,
                "collector_status": "ready",
                "evidence_origin": "zero_touch_passive_collector",
                "read_only": true,
                "vm_touched": false,
                "freshness_ttl_seconds": obs.freshness_ttl_seconds,
                "provenance_summary": obs.provenance_summary,
                "observed_at": obs.observed_at,
                "agent_path": ["Huginn", "Heimdall"]
            }
        });
        if db
            .upsert_threat_telemetry_kv(&kv_key, &payload.to_string())
            .await
            .is_ok()
        {
            stored += 1;
        }
    }

    (
        200,
        json!({
            "ok": true,
            "accepted": observations.len(),
            "stored": stored,
            "read_only": true,
            "vm_touched": false
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enrich_nodes_attaches_tier3_signal_only_and_detects_multi_source_conflict() {
        let vm_ref = "/subscriptions/sub-1/resourceGroups/rg-ai/providers/Microsoft.Compute/virtualMachines/vm-h100-a";
        let mut nodes = vec![
            json!({
                "gpu_id": "vm-h100-a",
                "resource_ref": vm_ref,
                "gpu_vendor": "NVIDIA",
                "driver_version": null,
                "observed_at": "2026-12-17T00:00:00Z"
            }),
            json!({
                "gpu_id": "vm-h100-b",
                "resource_ref": "/subscriptions/sub-1/resourceGroups/rg-ai/providers/Microsoft.Compute/virtualMachines/vm-h100-b",
                "gpu_vendor": "NVIDIA",
                "driver_version": "550.90.07",
                "observed_at": "2026-12-17T00:00:00Z"
            }),
        ];

        let mut arm_docs = BTreeMap::new();
        arm_docs.insert(
            vm_ref.to_ascii_lowercase(),
            json!({
                "name": "vm-h100-a",
                "resources": [{
                    "name": "NvidiaGpuDriverLinux",
                    "properties": { "type": "NvidiaGpuDriverLinux", "typeHandlerVersion": "1.12" }
                }]
            }),
        );

        let obs = vec![
            GpuDriverObservation {
                resource_ref: String::from("/subscriptions/sub-1/resourceGroups/rg-ai/providers/Microsoft.Compute/virtualMachines/vm-h100-b"),
                vm_name: String::from("vm-h100-b"),
                driver_version: Some(String::from("550.127.05")),
                cuda_version: None,
                extension_version: None,
                gpu_model: None,
                source_tier: GpuDriverSourceTier::Tier2DcgmPrometheus,
                source_provider: String::from("dcgm_exporter"),
                observed_at: String::from("2026-12-17T00:00:00Z"),
                age_seconds: 60,
                freshness_ttl_seconds: DEFAULT_OBSERVATION_TTL_SECS,
                read_only: true,
                vm_touched: false,
                provenance_summary: String::from("dcgm"),
            },
            GpuDriverObservation {
                resource_ref: String::from("/subscriptions/sub-1/resourceGroups/rg-ai/providers/Microsoft.Compute/virtualMachines/vm-h100-b"),
                vm_name: String::from("vm-h100-b"),
                driver_version: Some(String::from("550.54.15")),
                cuda_version: None,
                extension_version: None,
                gpu_model: None,
                source_tier: GpuDriverSourceTier::Tier0DefenderArg,
                source_provider: String::from("defender_for_cloud"),
                observed_at: String::from("2026-12-17T00:00:00Z"),
                age_seconds: 60,
                freshness_ttl_seconds: DEFAULT_OBSERVATION_TTL_SECS,
                read_only: true,
                vm_touched: false,
                provenance_summary: String::from("defender"),
            },
        ];

        enrich_gpu_nodes_with_driver_provenance(&mut nodes, &obs, &arm_docs, false);

        // Node A: Tier 3 extension only -> driver_version stays NULL, extension_signal_only = true
        assert!(nodes[0]["driver_version"].is_null());
        assert_eq!(nodes[0]["driver_provenance"]["extension_signal_only"], true);
        assert_eq!(nodes[0]["driver_provenance"]["extension_version"], "1.12");
        assert_eq!(nodes[0]["driver_provenance"]["epistemic_state"], "unmeasured");

        // Node B: Conflicting DCGM vs Defender versions -> fail closed, driver_version cleared!
        assert!(nodes[1]["driver_version"].is_null());
        assert_eq!(
            nodes[1]["driver_provenance"]["epistemic_state"],
            "conflicting_evidence"
        );
        assert_eq!(
            nodes[1]["driver_provenance"]["conflicting_sources"]
                .as_array()
                .map(Vec::len),
            Some(2)
        );
    }

    #[test]
    fn safety_policy_summary_declares_zero_touch_and_opt_in_default_off() {
        let policy = Tier4ProbePolicy::default();
        let summary = build_gpu_driver_safety_policy_summary(&policy, &[]);
        assert_eq!(summary["zero_touch_first"], true);
        assert_eq!(summary["auto_patch_disabled"], true);
        assert_eq!(summary["auto_reboot_disabled"], true);
        assert_eq!(summary["tier4_policy"]["opt_in_enabled"], false);
        assert_eq!(
            summary["tier4_safety_guards"]["guard_1_opt_in_default_off"],
            true
        );
    }

    #[test]
    fn arm_metadata_backfill_preserves_stopped_power_state_and_vm_sku_for_shadowed_nodes() {
        let vm_ref = "/subscriptions/sub-1/resourceGroups/rg-ai/providers/Microsoft.Compute/virtualMachines/vm-h100-stopped";
        let mut nodes = vec![json!({
            "gpu_id": "vm-h100-stopped",
            "resource_ref": vm_ref,
            "model": "NVIDIA GPU",
            "gpu_vendor": "NVIDIA",
            "driver_version": "550.90.07",
            "observed_at": "2026-12-17T00:00:00Z"
        })];
        let mut arm_docs = BTreeMap::new();
        arm_docs.insert(
            vm_ref.to_ascii_lowercase(),
            json!({
                "name": "vm-h100-stopped",
                "location": "eastus2",
                "properties": {
                    "resourceGroup": "rg-ai",
                    "hardwareProfile": { "vmSize": "Standard_ND96isr_H100_v5" },
                    "storageProfile": { "osDisk": { "osType": "Linux" } },
                    "extended": {
                        "instanceView": {
                            "powerState": { "code": "PowerState/deallocated" }
                        }
                    }
                }
            }),
        );
        enrich_gpu_nodes_with_driver_provenance(&mut nodes, &[], &arm_docs, false);
        assert_eq!(nodes[0]["vm_size"], "Standard_ND96isr_H100_v5");
        assert_eq!(nodes[0]["power_state"], "PowerState/deallocated");
        assert_eq!(nodes[0]["collector_status"], "stopped");
        assert_eq!(nodes[0]["os_type"], "Linux");
    }

    #[tokio::test]
    async fn tier4_execute_blocks_approver_identity_spoofing_fail_closed() {
        let db = DbHandle::from_dsn_opt(None, false);
        let body = json!({
            "approved_by": "spoofed-other-admin@example.com",
            "dry_run_digest": "sha256:0000"
        });
        let (status, resp) =
            execute_tier4_probe_with_guards(&db, &body, "real-operator@example.com").await;
        assert_eq!(status, 403);
        assert_eq!(resp["code"], "approver_identity_spoofing_blocked");
    }
}
