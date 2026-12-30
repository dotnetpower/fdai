// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure zero-I/O VM Out-of-Band (Direct) Deployment Detection & Danger Zone Forensic Gate.
//!
//! Enforces FDAI constitutional boundaries for VM code vulnerability verification:
//! - IaC-Verified VMs (approved principal + matching attestation + 0 OOB signals + fresh heartbeat)
//!   stay zero-touch without VM access or disk snapshot overhead.
//! - Direct/out-of-band developer deployments are caught deterministically across 3 layers:
//!   1. Control plane (Activity Log / ARG non-IaC caller mutations)
//!   2. Data plane (SSH / Bastion / Serial Console / RDP sessions & AMA File Integrity Monitoring)
//!   3. Missing IaC attestation or AMA/FIM telemetry tampering (`telemetry_blind_spot_suspected`)
//! - Danger Zone forensic inspection requires Owner opt-in, explicit RG/VM allowlist (never `*`),
//!   Dual-Lock Azure RBAC verification, zero direct SSH, zero raw source retention, and Private
//!   Network safe transport (`allow_private_disk_access` or `isolated_scanner_data_disk_attach`).
#![deny(clippy::all)]

use serde_json::{json, Value};

pub const MIN_TTL_HOURS: u64 = 1;
pub const MAX_TTL_HOURS: u64 = 720;
pub const MIN_CONCURRENT_SNAPSHOTS: u64 = 1;
pub const MAX_CONCURRENT_SNAPSHOTS: u64 = 16;
pub const MIN_SNAPSHOT_RETENTION_MINUTES: u64 = 5;
pub const MAX_SNAPSHOT_RETENTION_MINUTES: u64 = 60;
pub const MAX_ALLOWLIST_ENTRIES: usize = 64;
pub const MAX_PRINCIPAL_ENTRIES: usize = 64;
pub const MAX_IDENTIFIER_LEN: usize = 256;

const ALLOWED_POLICY_FIELDS: [&str; 21] = [
    "schema_version",
    "enabled",
    "mode",
    "private_network_mode",
    "direct_ssh_allowed",
    "retain_raw_source",
    "owner_risk_acknowledged",
    "require_jit_hil_for_run_command",
    "require_dual_lock_rbac",
    "ttl_hours",
    "granted_at_epoch_s",
    "expires_at_epoch_s",
    "max_heartbeat_staleness_seconds",
    "max_concurrent_snapshots",
    "snapshot_max_retention_minutes",
    "mandatory_delete_on_finish",
    "approved_iac_principals",
    "scope_allowlist",
    "disk_access_resource_id",
    "execution_authority",
    "direct_infra_mutation_blocked",
];

const ALLOWED_MODES: [&str; 3] = [
    "off",
    "agentless_disk_snapshot",
    "snapshot_plus_signed_run_command",
];

const ALLOWED_PRIVATE_NETWORK_MODES: [&str; 2] = [
    "allow_private_disk_access",
    "isolated_scanner_data_disk_attach",
];

const CONTROL_PLANE_MUTATION_OPS: [&str; 7] = [
    "microsoft.compute/virtualmachines/write",
    "microsoft.compute/virtualmachines/extensions/write",
    "microsoft.compute/virtualmachines/runcommand/action",
    "microsoft.compute/virtualmachines/runcommands/write",
    "microsoft.compute/disks/write",
    "microsoft.compute/virtualmachinescalesets/write",
    "microsoft.compute/virtualmachinescalesets/extensions/write",
];

fn has_control_or_newline(s: &str) -> bool {
    s.chars().any(|c| c.is_control())
}

/// Validates that an identifier is safe for Terraform HCL `.tfvars` rendering and ARM paths.
/// Blocks `${...}`, `%{...}`, backslashes, quotes, shell metacharacters, and whitespace.
#[must_use]
pub fn is_safe_hcl_identifier(s: &str) -> bool {
    if s.is_empty()
        || s.len() > MAX_IDENTIFIER_LEN
        || has_control_or_newline(s)
        || s.contains("${")
        || s.contains("%{")
        || s.contains('\\')
        || s.contains('"')
        || s.contains('\'')
        || s.contains('`')
        || s.contains('$')
        || s.contains(';')
    {
        return false;
    }
    s.chars().all(|c| {
        c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/' | ':' | '@')
    })
}

/// Validates a canonical Azure Virtual Machine ARM resource ID.
#[must_use]
pub fn is_valid_arm_vm_resource_id(vm_id: &str) -> bool {
    let low = vm_id.trim().trim_end_matches('/').to_ascii_lowercase();
    if low.is_empty() || !is_safe_hcl_identifier(&low) || low.contains("..") || low.contains("//") {
        return false;
    }
    let parts: Vec<&str> = low.split('/').collect();
    parts.len() == 9
        && parts[0].is_empty()
        && parts[1] == "subscriptions"
        && !parts[2].is_empty()
        && parts[3] == "resourcegroups"
        && !parts[4].is_empty()
        && parts[5] == "providers"
        && parts[6] == "microsoft.compute"
        && parts[7] == "virtualmachines"
        && !parts[8].is_empty()
}

/// Validates a full 40-char SHA-1 or 64-char SHA-256 hex commit/script digest.
#[must_use]
pub fn is_valid_git_commit_sha(sha: &str) -> bool {
    let s = sha.trim();
    (s.len() == 40 || s.len() == 64) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

#[must_use]
fn is_valid_sha256_hex(digest: &str) -> bool {
    let s = digest.trim().strip_prefix("sha256:").unwrap_or(digest.trim());
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Deterministic FNV-1a 64-bit hex digest for tamper-evident policy reconciliation.
#[must_use]
pub fn compute_policy_digest_hex(canonical_json: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in canonical_json.as_bytes() {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("fnv1a64:{hash:016x}")
}

fn sanitize_string_list(
    arr: Option<&Vec<Value>>,
    max_items: usize,
    field_name: &str,
) -> Result<Vec<String>, String> {
    let Some(items) = arr else {
        return Ok(Vec::new());
    };
    if items.len() > max_items {
        return Err(format!("{field_name} exceeds maximum length of {max_items}"));
    }
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(raw) = item.as_str() else {
            return Err(format!("{field_name} entries must be strings"));
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if field_name == "scope_allowlist" && is_forbidden_broad_scope(trimmed) {
            return Err(format!(
                "forbidden_broad_scope: scope_allowlist entry '{trimmed}' must name a specific resource group or VM resource id (wildcards and subscription-wide scopes are blocked)"
            ));
        }
        if !is_safe_hcl_identifier(trimmed) {
            return Err(format!(
                "{field_name} contains unsafe or HCL-injectable identifier"
            ));
        }
        if !out
            .iter()
            .any(|existing: &String| existing.eq_ignore_ascii_case(trimmed))
        {
            out.push(trimmed.to_string());
        }
    }
    Ok(out)
}

fn is_forbidden_broad_scope(scope: &str) -> bool {
    let low = scope.trim().trim_end_matches('/').to_ascii_lowercase();
    if low.is_empty()
        || low == "*"
        || low == "all"
        || low == "subscription"
        || low.contains('*')
        || low.contains('?')
        || low.contains("..")
        || low.contains("//")
    {
        return true;
    }
    if low.starts_with("/subscriptions/") && !low.contains("/resourcegroups/") {
        return true;
    }
    if low.starts_with("/providers/microsoft.management/managementgroups") {
        return true;
    }
    false
}

/// Returns the canonical fail-closed default Danger Zone policy (disabled by default).
#[must_use]
pub fn default_vm_forensic_danger_zone_policy() -> Value {
    let mut pol = json!({
        "schema_version": "1.0.0",
        "enabled": false,
        "mode": "off",
        "private_network_mode": "allow_private_disk_access",
        "direct_ssh_allowed": false,
        "retain_raw_source": false,
        "owner_risk_acknowledged": false,
        "require_jit_hil_for_run_command": true,
        "require_dual_lock_rbac": true,
        "ttl_hours": 24,
        "granted_at_epoch_s": 0,
        "expires_at_epoch_s": 0,
        "max_heartbeat_staleness_seconds": 600,
        "max_concurrent_snapshots": 4,
        "snapshot_max_retention_minutes": 15,
        "mandatory_delete_on_finish": true,
        "approved_iac_principals": [],
        "scope_allowlist": [],
        "disk_access_resource_id": "",
        "execution_authority": false,
        "direct_infra_mutation_blocked": true
    });
    let digest = compute_policy_digest_hex(&pol.to_string());
    if let Some(obj) = pol.as_object_mut() {
        obj.insert(String::from("policy_digest"), json!(digest));
    }
    pol
}

/// Validates and normalizes a Danger Zone VM forensic inspection policy draft.
///
/// Rejects insecure configurations fail-closed:
/// - unknown/misspelled JSON keys (`unknown_policy_field`)
/// - `direct_ssh_allowed == true` (forbidden by FDAI security boundary)
/// - `retain_raw_source == true` (raw VM code/secrets must never be persisted)
/// - `private_network_mode == "allow_all_public_sas"` or any non-private transport
/// - wildcard (`*`), subscription-wide, or management-group scopes in `scope_allowlist`
/// - enabling Danger Zone without `owner_risk_acknowledged == true`, non-empty `scope_allowlist`,
///   non-empty `approved_iac_principals`, non-`off` mode, bounded `ttl_hours` (`1..=720`),
///   `max_concurrent_snapshots` (`1..=16`), and `snapshot_max_retention_minutes` (`5..=60`)
pub fn validate_vm_forensic_danger_zone_policy(policy: &Value) -> Result<Value, String> {
    let Some(obj) = policy.as_object() else {
        return Err(String::from("policy payload must be a JSON object"));
    };

    for key in obj.keys() {
        if key != "policy_digest" && !ALLOWED_POLICY_FIELDS.contains(&key.as_str()) {
            return Err(format!(
                "unknown_policy_field: unrecognized policy key '{key}' is rejected fail-closed"
            ));
        }
    }

    let enabled = obj.get("enabled").and_then(Value::as_bool).unwrap_or(false);
    let direct_ssh_allowed = obj
        .get("direct_ssh_allowed")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if direct_ssh_allowed {
        return Err(String::from(
            "direct_ssh_forbidden: direct SSH/WinRM VM access is prohibited; use agentless_disk_snapshot or signed_readonly_run_command",
        ));
    }

    let retain_raw_source = obj
        .get("retain_raw_source")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if retain_raw_source {
        return Err(String::from(
            "raw_source_retention_forbidden: VM source bytes and secrets must never be persisted; store drift hashes and bounded SARIF summaries only",
        ));
    }

    let mandatory_delete_on_finish = obj
        .get("mandatory_delete_on_finish")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    if !mandatory_delete_on_finish {
        return Err(String::from(
            "mandatory_snapshot_cleanup_required: temporary OS disk snapshots must always be deleted immediately on finish",
        ));
    }

    let mode = obj
        .get("mode")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_else(|| {
            if enabled {
                String::from("agentless_disk_snapshot")
            } else {
                String::from("off")
            }
        });
    if !ALLOWED_MODES.contains(&mode.as_str()) {
        return Err(format!(
            "invalid_mode: mode must be one of {}",
            ALLOWED_MODES.join(", ")
        ));
    }
    if enabled && mode == "off" {
        return Err(String::from(
            "invalid_enabled_mode: enabled Danger Zone requires mode agentless_disk_snapshot or snapshot_plus_signed_run_command",
        ));
    }
    if !enabled && mode != "off" {
        return Err(String::from(
            "invalid_disabled_mode: mode must be off when Danger Zone is disabled",
        ));
    }

    let private_network_mode = obj
        .get("private_network_mode")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_else(|| String::from("allow_private_disk_access"));
    if !ALLOWED_PRIVATE_NETWORK_MODES.contains(&private_network_mode.as_str()) {
        return Err(format!(
            "invalid_private_network_mode: public SAS is prohibited; use {}",
            ALLOWED_PRIVATE_NETWORK_MODES.join(" or ")
        ));
    }

    let ttl_hours = obj.get("ttl_hours").and_then(Value::as_u64).unwrap_or(24);
    if !(MIN_TTL_HOURS..=MAX_TTL_HOURS).contains(&ttl_hours) {
        return Err(format!(
            "invalid_ttl_hours: ttl_hours must be between {MIN_TTL_HOURS} and {MAX_TTL_HOURS}"
        ));
    }

    let max_concurrent_snapshots = obj
        .get("max_concurrent_snapshots")
        .and_then(Value::as_u64)
        .unwrap_or(4);
    if !(MIN_CONCURRENT_SNAPSHOTS..=MAX_CONCURRENT_SNAPSHOTS).contains(&max_concurrent_snapshots) {
        return Err(format!(
            "invalid_max_concurrent_snapshots: must be between {MIN_CONCURRENT_SNAPSHOTS} and {MAX_CONCURRENT_SNAPSHOTS}"
        ));
    }

    let snapshot_max_retention_minutes = obj
        .get("snapshot_max_retention_minutes")
        .and_then(Value::as_u64)
        .unwrap_or(15);
    if !(MIN_SNAPSHOT_RETENTION_MINUTES..=MAX_SNAPSHOT_RETENTION_MINUTES)
        .contains(&snapshot_max_retention_minutes)
    {
        return Err(format!(
            "invalid_snapshot_max_retention_minutes: must be between {MIN_SNAPSHOT_RETENTION_MINUTES} and {MAX_SNAPSHOT_RETENTION_MINUTES}"
        ));
    }

    let max_heartbeat_staleness_seconds = obj
        .get("max_heartbeat_staleness_seconds")
        .and_then(Value::as_u64)
        .unwrap_or(600);
    if !(60..=86_400).contains(&max_heartbeat_staleness_seconds) {
        return Err(String::from(
            "invalid_max_heartbeat_staleness_seconds: must be between 60 and 86400",
        ));
    }

    let granted_at_epoch_s = obj
        .get("granted_at_epoch_s")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let expires_at_epoch_s = obj
        .get("expires_at_epoch_s")
        .and_then(Value::as_u64)
        .unwrap_or_else(|| {
            if granted_at_epoch_s > 0 {
                granted_at_epoch_s.saturating_add(ttl_hours.saturating_mul(3_600))
            } else {
                0
            }
        });
    if granted_at_epoch_s > 0 && expires_at_epoch_s > granted_at_epoch_s.saturating_add(ttl_hours.saturating_mul(3_600)) {
        return Err(String::from(
            "invalid_grant_expiry: expires_at_epoch_s cannot exceed granted_at_epoch_s + ttl_hours",
        ));
    }

    let owner_risk_acknowledged = obj
        .get("owner_risk_acknowledged")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let approved_iac_principals = sanitize_string_list(
        obj.get("approved_iac_principals").and_then(Value::as_array),
        MAX_PRINCIPAL_ENTRIES,
        "approved_iac_principals",
    )?;

    let scope_allowlist = sanitize_string_list(
        obj.get("scope_allowlist").and_then(Value::as_array),
        MAX_ALLOWLIST_ENTRIES,
        "scope_allowlist",
    )?;
    for scope in &scope_allowlist {
        if is_forbidden_broad_scope(scope) {
            return Err(format!(
                "forbidden_broad_scope: scope_allowlist entry '{scope}' must name a specific resource group or VM resource id (wildcards and subscription-wide scopes are blocked)"
            ));
        }
    }

    let disk_access_resource_id = obj
        .get("disk_access_resource_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    if !disk_access_resource_id.is_empty() {
        let da_low = disk_access_resource_id.to_ascii_lowercase();
        if !is_safe_hcl_identifier(&disk_access_resource_id)
            || da_low.contains("..")
            || da_low.contains("//")
            || !da_low.starts_with("/subscriptions/")
            || !da_low.contains("/resourcegroups/")
            || !da_low.contains("/providers/microsoft.compute/diskaccesses/")
        {
            return Err(String::from(
                "invalid_disk_access_resource_id: must be a Microsoft.Compute/diskAccesses ARM resource id",
            ));
        }
    }

    if enabled {
        if !owner_risk_acknowledged {
            return Err(String::from(
                "owner_risk_acknowledgment_required: Owner must explicitly acknowledge Danger Zone forensic scope before enabling",
            ));
        }
        if scope_allowlist.is_empty() {
            return Err(String::from(
                "scope_allowlist_required: enabled Danger Zone requires at least one explicit resource group or VM resource id",
            ));
        }
        if approved_iac_principals.is_empty() {
            return Err(String::from(
                "approved_iac_principals_required_when_enabled: configure approved IaC principals so normal IaC VMs stay zero-touch",
            ));
        }
    }

    let mut normalized = json!({
        "schema_version": "1.0.0",
        "enabled": enabled,
        "mode": mode,
        "private_network_mode": private_network_mode,
        "direct_ssh_allowed": false,
        "retain_raw_source": false,
        "owner_risk_acknowledged": owner_risk_acknowledged,
        "require_jit_hil_for_run_command": true,
        "require_dual_lock_rbac": true,
        "ttl_hours": ttl_hours,
        "granted_at_epoch_s": if enabled { granted_at_epoch_s } else { 0 },
        "expires_at_epoch_s": if enabled { expires_at_epoch_s } else { 0 },
        "max_heartbeat_staleness_seconds": max_heartbeat_staleness_seconds,
        "max_concurrent_snapshots": max_concurrent_snapshots,
        "snapshot_max_retention_minutes": snapshot_max_retention_minutes,
        "mandatory_delete_on_finish": true,
        "approved_iac_principals": approved_iac_principals,
        "scope_allowlist": scope_allowlist,
        "disk_access_resource_id": disk_access_resource_id,
        "execution_authority": false,
        "direct_infra_mutation_blocked": true
    });
    let digest = compute_policy_digest_hex(&normalized.to_string());
    if let Some(m) = normalized.as_object_mut() {
        m.insert(String::from("policy_digest"), json!(digest));
    }
    Ok(normalized)
}

/// Evaluates whether a VM deployment is `iac_verified_zero_touch` or requires out-of-band
/// forensic inspection across all 3 detection layers (Control Plane, Data Plane FIM/SSH,
/// and Attestation / Telemetry Blind Spot).
#[must_use]
pub fn evaluate_vm_deployment_posture(signal: &Value) -> Value {
    let approved_principals: Vec<String> = signal
        .get("approved_iac_principals")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let last_caller = signal
        .get("last_control_plane_caller")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_default();

    let non_iac_ops: Vec<String> = signal
        .get("non_iac_control_plane_ops")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let has_known_mutation_op = non_iac_ops.iter().any(|op| {
        let low = op.to_ascii_lowercase();
        CONTROL_PLANE_MUTATION_OPS.iter().any(|m| low.contains(m)) || !low.is_empty()
    });

    let caller_is_approved = !last_caller.is_empty()
        && approved_principals.iter().any(|p| p == &last_caller);
    let layer1_control_plane_oob =
        has_known_mutation_op || (!last_caller.is_empty() && !approved_principals.is_empty() && !caller_is_approved);

    let ssh_or_bastion_sessions = signal
        .get("ssh_or_bastion_sessions_after_attestation")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let fim_changes = signal
        .get("fim_change_events_after_attestation")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let runtime_binary_drift = signal
        .get("unexpected_process_binary_drift_count")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let unsigned_unit_or_cron_changes = signal
        .get("unsigned_systemd_or_cron_changes")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let layer2_runtime_binary_oob =
        runtime_binary_drift > 0 || unsigned_unit_or_cron_changes > 0;
    let layer2_data_plane_oob = fim_changes > 0 || ssh_or_bastion_sessions > 0;

    let attestation_present = signal
        .get("attestation_present")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let attestation_digest_matches = signal
        .get("attestation_digest_matches")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let attestation_signature_verified = signal
        .get("attestation_signature_verified")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let attestation_age_seconds = signal
        .get("attestation_age_seconds")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let max_attestation_age_seconds = signal
        .get("max_attestation_age_seconds")
        .and_then(Value::as_u64)
        .unwrap_or(86_400 * 30);
    let commit_sha_valid = signal
        .get("attestation_commit_sha")
        .and_then(Value::as_str)
        .map(is_valid_git_commit_sha)
        .unwrap_or(true);
    let attestation_stale_or_unsigned = !attestation_signature_verified
        || !commit_sha_valid
        || attestation_age_seconds > max_attestation_age_seconds;
    let layer3_attestation_gap =
        !attestation_present || !attestation_digest_matches || attestation_stale_or_unsigned;

    let heartbeat_age = signal
        .get("ama_heartbeat_age_seconds")
        .and_then(Value::as_u64)
        .unwrap_or(u64::MAX);
    let max_staleness = signal
        .get("max_heartbeat_staleness_seconds")
        .and_then(Value::as_u64)
        .unwrap_or(600)
        .clamp(60, 86_400);
    let is_private_network = signal
        .get("is_private_network")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let ampls_connected = signal
        .get("ampls_connected")
        .and_then(Value::as_bool)
        .unwrap_or(!is_private_network);
    let layer3_telemetry_blind_spot =
        heartbeat_age > max_staleness || (is_private_network && !ampls_connected);

    let mut layers_triggered: Vec<&'static str> = Vec::new();
    if layer1_control_plane_oob {
        layers_triggered.push("layer1_control_plane_activity_log");
    }
    if layer2_runtime_binary_oob {
        layers_triggered.push("layer2_runtime_binary_and_cron_drift");
    }
    if layer2_data_plane_oob {
        layers_triggered.push("layer2_data_plane_session_and_fim");
    }
    if layer3_attestation_gap {
        layers_triggered.push("layer3_missing_or_mismatched_attestation");
    }
    if layer3_telemetry_blind_spot {
        layers_triggered.push("layer3_telemetry_blind_spot_or_ampls_gap");
    }

    let (disposition, severity, explanation_code, requires_vm_inspection) = if layer1_control_plane_oob
    {
        (
            "out_of_band_control_plane",
            "critical",
            "non_iac_control_plane_mutation_detected",
            true,
        )
    } else if layer2_runtime_binary_oob {
        (
            "out_of_band_runtime_binary_drift",
            "critical",
            if runtime_binary_drift > 0 {
                "unexpected_runtime_process_binary_hash_drift"
            } else {
                "unsigned_systemd_or_cron_unit_mutation"
            },
            true,
        )
    } else if layer2_data_plane_oob {
        (
            "out_of_band_data_plane_fim",
            if fim_changes > 0 { "critical" } else { "high" },
            if fim_changes > 0 {
                "direct_vm_file_integrity_drift_detected"
            } else {
                "interactive_vm_session_after_attestation"
            },
            true,
        )
    } else if layer3_attestation_gap {
        (
            "unmanaged_missing_attestation",
            "high",
            if !attestation_present {
                "missing_signed_iac_attestation"
            } else if !attestation_digest_matches {
                "attestation_digest_mismatch"
            } else {
                "stale_or_unsigned_attestation"
            },
            true,
        )
    } else if layer3_telemetry_blind_spot {
        (
            "telemetry_blind_spot_suspected",
            "high",
            if is_private_network && !ampls_connected {
                "private_vm_missing_ampls_telemetry_path"
            } else {
                "ama_fim_heartbeat_stale_or_stopped"
            },
            true,
        )
    } else if approved_principals.is_empty() || !caller_is_approved {
        (
            "unmanaged_missing_attestation",
            "high",
            if approved_principals.is_empty() {
                "approved_iac_principals_not_configured"
            } else {
                "unverified_control_plane_caller"
            },
            true,
        )
    } else {
        (
            "iac_verified_zero_touch",
            "none",
            "iac_principal_attestation_and_telemetry_verified",
            false,
        )
    };

    json!({
        "disposition": disposition,
        "requires_vm_inspection": requires_vm_inspection,
        "severity": severity,
        "explanation_code": explanation_code,
        "detection_layers_triggered": layers_triggered,
        "iac_caller_approved": caller_is_approved,
        "is_private_network": is_private_network,
        "ampls_connected": ampls_connected,
        "execution_authority": false
    })
}

fn scope_matches_vm(scope_allowlist: &[String], vm_resource_id: &str, resource_group: &str) -> Result<bool, &'static str> {
    let vm_low = vm_resource_id.trim().trim_end_matches('/').to_ascii_lowercase();
    let rg_low = resource_group.trim().to_ascii_lowercase();
    if !is_valid_arm_vm_resource_id(&vm_low) {
        return Err("invalid_vm_resource_id");
    }
    let extracted_rg = vm_low
        .split("/resourcegroups/")
        .nth(1)
        .and_then(|rest| rest.split('/').next())
        .unwrap_or("")
        .to_string();
    if extracted_rg.is_empty() {
        return Err("invalid_vm_resource_id");
    }
    if !rg_low.is_empty() && rg_low != extracted_rg {
        return Err("resource_group_mismatch");
    }

    for entry in scope_allowlist {
        let e = entry.trim().trim_end_matches('/').to_ascii_lowercase();
        if e.is_empty() || is_forbidden_broad_scope(&e) {
            continue;
        }
        if e == vm_low {
            return Ok(true);
        }
        if e == extracted_rg {
            return Ok(true);
        }
        if e.starts_with("/subscriptions/")
            && e.contains("/resourcegroups/")
            && !e.contains("/providers/")
            && vm_low.starts_with(&format!("{e}/"))
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Evaluates the Dual-Lock forensic inspection trigger gate for one target VM.
///
/// Honors Private Network VMs (no public IP, VNet-isolated, outbound-deny, deallocated),
/// TTL grant expiry, concurrency caps, CMK encryption pre-flight, cross-region attach guards,
/// Dual-Lock RBAC verification, and Approver != Requester != Executor JIT approval for Run Command.
#[must_use]
pub fn evaluate_vm_forensic_trigger_gate(
    posture: &Value,
    policy: &Value,
    vm_meta: &Value,
) -> Value {
    let requires_inspection = posture
        .get("requires_vm_inspection")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let disposition = posture
        .get("disposition")
        .and_then(Value::as_str)
        .unwrap_or("unmanaged_missing_attestation");

    if !requires_inspection && disposition == "iac_verified_zero_touch" {
        return json!({
            "action": "skip_iac_verified",
            "execution_authority": false,
            "private_network_transport": "none_required",
            "mandatory_delete_on_finish": true,
            "reasons": ["iac_verified_zero_touch: normal IaC deployment requires zero VM access"]
        });
    }

    let enabled = policy
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mode = policy.get("mode").and_then(Value::as_str).unwrap_or("off");
    let private_network_mode = policy
        .get("private_network_mode")
        .and_then(Value::as_str)
        .unwrap_or("allow_private_disk_access");
    let snapshot_max_retention_minutes = policy
        .get("snapshot_max_retention_minutes")
        .and_then(Value::as_u64)
        .unwrap_or(15);

    if !enabled || mode == "off" {
        return json!({
            "action": "alert_only_danger_zone_off",
            "execution_authority": false,
            "private_network_transport": "disabled",
            "mandatory_delete_on_finish": true,
            "reasons": ["danger_zone_disabled: escalate out-of-band deployment drift to human review without touching VM"]
        });
    }

    let expires_at_epoch_s = policy
        .get("expires_at_epoch_s")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let now_epoch_s = vm_meta.get("now_epoch_s").and_then(Value::as_u64);
    if let Some(now_s) = now_epoch_s {
        if expires_at_epoch_s == 0 || now_s >= expires_at_epoch_s {
            return json!({
                "action": "block_danger_zone_grant_expired",
                "execution_authority": false,
                "private_network_transport": private_network_mode,
                "mandatory_delete_on_finish": true,
                "reasons": ["danger_zone_grant_expired: Owner TTL grant expired or missing expires_at_epoch_s; re-authorize before inspecting VM"]
            });
        }
    }

    let allowlist: Vec<String> = policy
        .get("scope_allowlist")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default();

    let vm_resource_id = vm_meta
        .get("vm_resource_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    let resource_group = vm_meta
        .get("resource_group")
        .and_then(Value::as_str)
        .unwrap_or("");
    match scope_matches_vm(&allowlist, vm_resource_id, resource_group) {
        Ok(true) => {}
        Ok(false) => {
            return json!({
                "action": "block_out_of_allowlist",
                "execution_authority": false,
                "private_network_transport": private_network_mode,
                "mandatory_delete_on_finish": true,
                "reasons": ["target_vm_outside_scope_allowlist: VM is not inside the Owner-approved Danger Zone allowlist"]
            });
        }
        Err(reason_code) => {
            return json!({
                "action": "block_out_of_allowlist",
                "execution_authority": false,
                "private_network_transport": private_network_mode,
                "mandatory_delete_on_finish": true,
                "reasons": [format!("{reason_code}: target VM ARM resource id and resource group must match canonically")]
            });
        }
    }

    let dual_lock_rbac_verified = vm_meta
        .get("dual_lock_rbac_verified")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if !dual_lock_rbac_verified {
        return json!({
            "action": "block_missing_dual_lock_rbac",
            "execution_authority": false,
            "private_network_transport": private_network_mode,
            "mandatory_delete_on_finish": true,
            "reasons": ["dual_lock_rbac_not_verified: UI opt-in alone grants zero Azure authority; assign opt-in RBAC role to target scope"]
        });
    }

    let max_concurrent = policy
        .get("max_concurrent_snapshots")
        .and_then(Value::as_u64)
        .unwrap_or(4);
    let active_snapshot_count = vm_meta
        .get("active_snapshot_count")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if active_snapshot_count >= max_concurrent {
        return json!({
            "action": "block_snapshot_concurrency_cap_exceeded",
            "execution_authority": false,
            "private_network_transport": private_network_mode,
            "mandatory_delete_on_finish": true,
            "reasons": [format!("snapshot_concurrency_cap_exceeded: active_snapshot_count={active_snapshot_count} reached max_concurrent_snapshots={max_concurrent}")]
        });
    }

    let is_private_network = vm_meta
        .get("is_private_network")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let vm_deallocated = vm_meta
        .get("vm_deallocated")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let vm_agent_ready = vm_meta
        .get("vm_agent_ready")
        .and_then(Value::as_bool)
        .unwrap_or(!vm_deallocated);
    let cmk_encrypted = vm_meta
        .get("cmk_encrypted")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let cmk_decrypt_authorized = vm_meta
        .get("cmk_decrypt_authorized")
        .and_then(Value::as_bool)
        .unwrap_or(!cmk_encrypted);
    let disk_access_ready = vm_meta
        .get("disk_access_private_endpoint_ready")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let jit_hil_approved = vm_meta
        .get("jit_hil_approved")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let request_live_process_probe = vm_meta
        .get("request_live_process_probe")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    if mode == "snapshot_plus_signed_run_command"
        && request_live_process_probe
        && !vm_deallocated
        && vm_agent_ready
    {
        if !jit_hil_approved {
            return json!({
                "action": "block_missing_jit_hil_approval",
                "execution_authority": false,
                "private_network_transport": "wireserver_168_63_129_16_readonly_script",
                "mandatory_delete_on_finish": true,
                "reasons": ["jit_hil_approval_required: signed read-only Managed Run Command requires explicit Owner JIT approval"]
            });
        }
        let requester = vm_meta
            .get("jit_requester_id")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_ascii_lowercase())
            .unwrap_or_default();
        let approver = vm_meta
            .get("jit_approver_id")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_ascii_lowercase())
            .unwrap_or_default();
        let executor = vm_meta
            .get("executor_principal_id")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_ascii_lowercase())
            .unwrap_or_default();
        if approver.is_empty()
            || (!requester.is_empty() && requester == approver)
            || (!executor.is_empty() && executor == approver)
        {
            return json!({
                "action": "block_self_approval_violation",
                "execution_authority": false,
                "private_network_transport": "wireserver_168_63_129_16_readonly_script",
                "mandatory_delete_on_finish": true,
                "reasons": ["self_approval_forbidden: Approver must be distinct from Requester and Executor identities"]
            });
        }
        let collector_sha = vm_meta
            .get("signed_collector_sha256")
            .and_then(Value::as_str)
            .unwrap_or("");
        if !is_valid_sha256_hex(collector_sha) {
            return json!({
                "action": "block_unsigned_collector_script",
                "execution_authority": false,
                "private_network_transport": "wireserver_168_63_129_16_readonly_script",
                "mandatory_delete_on_finish": true,
                "reasons": ["unsigned_collector_rejected: Managed Run Command requires a pinned 64-hex SHA-256 read-only collector artifact"]
            });
        }
        return json!({
            "action": "trigger_signed_readonly_run_command",
            "execution_authority": false,
            "private_network_transport": "wireserver_168_63_129_16_readonly_script",
            "mandatory_delete_on_finish": true,
            "reasons": ["dual_lock_and_jit_hil_verified: execute signed read-only manifest/process collector without SSH or raw source retention"]
        });
    }

    if cmk_encrypted && !cmk_decrypt_authorized {
        return json!({
            "action": "block_cmk_access_denied",
            "execution_authority": false,
            "private_network_transport": private_network_mode,
            "mandatory_delete_on_finish": true,
            "reasons": ["cmk_decrypt_unauthorized: target OS disk uses Customer-Managed Key without scanner DiskEncryptionSet access"]
        });
    }

    if private_network_mode == "isolated_scanner_data_disk_attach" {
        let vm_region = vm_meta
            .get("vm_region")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_ascii_lowercase())
            .unwrap_or_default();
        let scanner_region = vm_meta
            .get("scanner_region")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_ascii_lowercase())
            .unwrap_or_default();
        if !vm_region.is_empty() && !scanner_region.is_empty() && vm_region != scanner_region {
            return json!({
                "action": "block_cross_region_disk_attach_unsupported",
                "execution_authority": false,
                "private_network_transport": private_network_mode,
                "mandatory_delete_on_finish": true,
                "reasons": [format!("cross_region_disk_attach_blocked: vm_region={vm_region} differs from scanner_region={scanner_region}")]
            });
        }
    }

    if is_private_network
        && private_network_mode == "allow_private_disk_access"
        && !disk_access_ready
    {
        return json!({
            "action": "block_private_disk_access_not_ready",
            "execution_authority": false,
            "private_network_transport": private_network_mode,
            "mandatory_delete_on_finish": true,
            "reasons": ["private_disk_access_endpoint_not_ready: AllowPrivate snapshot requires Microsoft.Compute/diskAccesses Private Endpoint (public SAS AllowAll is forbidden)"]
        });
    }

    let mut reasons = vec![format!(
        "dual_lock_verified: create temporary read-only OS disk snapshot (max retention {snapshot_max_retention_minutes}m, mandatory immediate delete), mount in isolated Kata scanner, emit drift hashes and bounded SARIF"
    )];
    if vm_deallocated {
        reasons.push(String::from(
            "deallocated_vm_supported: agentless disk snapshot inspects stopped VMs without powering them on",
        ));
    }
    if is_private_network {
        reasons.push(format!(
            "private_network_safe: zero VNet peering or inbound SSH required via {private_network_mode}"
        ));
    }

    json!({
        "action": "trigger_agentless_disk_snapshot",
        "execution_authority": false,
        "private_network_transport": private_network_mode,
        "snapshot_max_retention_minutes": snapshot_max_retention_minutes,
        "mandatory_delete_on_finish": true,
        "reasons": reasons
    })
}

/// Builds a bounded, authority-neutral Heimdall `object.drift` event preview for
/// out-of-band VM deployments. Never includes raw source code, secrets, or tenant credentials.
#[must_use]
pub fn build_heimdall_oob_drift_event(
    posture: &Value,
    gate: &Value,
    vm_resource_id: &str,
) -> Value {
    let disposition = posture
        .get("disposition")
        .and_then(Value::as_str)
        .unwrap_or("unmanaged_missing_attestation");
    let severity = posture
        .get("severity")
        .and_then(Value::as_str)
        .unwrap_or("high");
    let action = gate
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("alert_only_danger_zone_off");
    let requires_review = disposition != "iac_verified_zero_touch";
    let target_digest = compute_policy_digest_hex(vm_resource_id.trim());

    json!({
        "topic": "object.drift",
        "owner_agent": "Heimdall",
        "event_type": "code_security.out_of_band_deployment",
        "mode": "shadow",
        "review_required": requires_review,
        "grants_authority": false,
        "execution_authority": false,
        "disposition": disposition,
        "severity": severity,
        "recommended_gate_action": action,
        "target_resource_digest": target_digest,
        "raw_source_included": false
    })
}

/// Renders a read-only Terraform `.tfvars` snippet for opting a bounded scope into
/// `infra/modules/vm-forensic-snapshot-rbac`. Rejects/strips HCL interpolation & quotes.
#[must_use]
pub fn render_vm_forensic_optin_tfvars_preview(policy: &Value) -> String {
    let safe_hcl_lit = |raw: &str| -> String {
        raw.trim()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/' | ':' | '@'))
            .collect()
    };
    let enabled = policy
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mode = safe_hcl_lit(policy.get("mode").and_then(Value::as_str).unwrap_or("off"));
    let net_mode = safe_hcl_lit(
        policy
            .get("private_network_mode")
            .and_then(Value::as_str)
            .unwrap_or("allow_private_disk_access"),
    );
    let ttl = policy.get("ttl_hours").and_then(Value::as_u64).unwrap_or(24);
    let max_conc = policy
        .get("max_concurrent_snapshots")
        .and_then(Value::as_u64)
        .unwrap_or(4);
    let ret_min = policy
        .get("snapshot_max_retention_minutes")
        .and_then(Value::as_u64)
        .unwrap_or(15);
    let scopes: Vec<String> = policy
        .get("scope_allowlist")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(safe_hcl_lit)
                .filter(|s| !s.is_empty())
                .map(|s| format!("\"{s}\""))
                .collect()
        })
        .unwrap_or_default();
    let disk_access_id = safe_hcl_lit(
        policy
            .get("disk_access_resource_id")
            .and_then(Value::as_str)
            .unwrap_or(""),
    );

    let mut lines = vec![
        String::from("# Opt-in Dual-Lock module: infra/modules/vm-forensic-snapshot-rbac"),
        format!("enable_vm_forensic_danger_zone       = {enabled}"),
        format!("vm_forensic_inspection_mode          = \"{mode}\""),
        format!("vm_forensic_private_net_mode         = \"{net_mode}\""),
        format!("vm_forensic_grant_ttl_hours          = {ttl}"),
        format!("vm_forensic_max_concurrent_snapshots = {max_conc}"),
        format!("vm_forensic_snapshot_retention_mins  = {ret_min}"),
        format!("vm_forensic_scope_allowlist          = [{}]", scopes.join(", ")),
        String::from("allow_private_only                   = true # constitutional invariant"),
        String::from("vm_forensic_direct_ssh_allowed       = false # constitutional invariant"),
        String::from("vm_forensic_retain_raw_source        = false # constitutional invariant"),
    ];
    if !disk_access_id.is_empty() {
        lines.push(format!("disk_access_resource_id              = \"{disk_access_id}\""));
    } else {
        lines.push(String::from(
            "# disk_access_resource_id            = \"/subscriptions/<sub>/resourceGroups/<rg>/providers/Microsoft.Compute/diskAccesses/<name>\"",
        ));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_policy_is_fail_closed_and_valid() {
        let def = default_vm_forensic_danger_zone_policy();
        let validated = validate_vm_forensic_danger_zone_policy(&def).unwrap();
        assert_eq!(validated["enabled"], false);
        assert_eq!(validated["mode"], "off");
        assert_eq!(validated["direct_ssh_allowed"], false);
        assert_eq!(validated["retain_raw_source"], false);
    }

    #[test]
    fn rejects_direct_ssh_public_sas_raw_retention_and_wildcards() {
        let base = json!({
            "enabled": true,
            "mode": "agentless_disk_snapshot",
            "private_network_mode": "allow_private_disk_access",
            "direct_ssh_allowed": false,
            "retain_raw_source": false,
            "owner_risk_acknowledged": true,
            "ttl_hours": 24,
            "approved_iac_principals": ["spn-gh-oidc"],
            "scope_allowlist": ["rg-prod-app"]
        });
        let ok = validate_vm_forensic_danger_zone_policy(&base).unwrap();
        assert!(ok["policy_digest"].as_str().unwrap_or("").starts_with("fnv1a64:"));

        let mut ssh = base.clone();
        ssh["direct_ssh_allowed"] = json!(true);
        assert!(validate_vm_forensic_danger_zone_policy(&ssh).unwrap_err().contains("direct_ssh_forbidden"));

        let mut raw = base.clone();
        raw["retain_raw_source"] = json!(true);
        assert!(validate_vm_forensic_danger_zone_policy(&raw).unwrap_err().contains("raw_source_retention_forbidden"));

        let mut pub_sas = base.clone();
        pub_sas["private_network_mode"] = json!("allow_all_public_sas");
        assert!(validate_vm_forensic_danger_zone_policy(&pub_sas).unwrap_err().contains("invalid_private_network_mode"));

        let mut wild = base.clone();
        wild["scope_allowlist"] = json!(["*"]);
        assert!(validate_vm_forensic_danger_zone_policy(&wild).unwrap_err().contains("forbidden_broad_scope"));

        let mut sub_root = base.clone();
        sub_root["scope_allowlist"] = json!(["/subscriptions/00000000-0000-0000-0000-000000000000"]);
        assert!(validate_vm_forensic_danger_zone_policy(&sub_root).unwrap_err().contains("forbidden_broad_scope"));

        let mut hcl_inj = base.clone();
        hcl_inj["scope_allowlist"] = json!(["rg-prod-${file(\"/etc/passwd\")}"]);
        assert!(validate_vm_forensic_danger_zone_policy(&hcl_inj).is_err());

        let mut unknown_key = base.clone();
        unknown_key["direct_ssh"] = json!(true);
        assert!(validate_vm_forensic_danger_zone_policy(&unknown_key).unwrap_err().contains("unknown_policy_field"));

        let mut no_iac = base.clone();
        no_iac["approved_iac_principals"] = json!([]);
        assert!(validate_vm_forensic_danger_zone_policy(&no_iac).unwrap_err().contains("approved_iac_principals_required_when_enabled"));

        let mut no_ack = base.clone();
        no_ack["owner_risk_acknowledged"] = json!(false);
        assert!(validate_vm_forensic_danger_zone_policy(&no_ack).unwrap_err().contains("owner_risk_acknowledgment_required"));
    }

    #[test]
    fn iac_verified_zero_touch_skips_vm_inspection_completely() {
        let posture = evaluate_vm_deployment_posture(&json!({
            "approved_iac_principals": ["spn-gh-oidc"],
            "last_control_plane_caller": "spn-gh-oidc",
            "non_iac_control_plane_ops": [],
            "attestation_present": true,
            "attestation_digest_matches": true,
            "attestation_signature_verified": true,
            "attestation_commit_sha": "0123456789abcdef0123456789abcdef01234567",
            "attestation_age_seconds": 300,
            "ssh_or_bastion_sessions_after_attestation": 0,
            "fim_change_events_after_attestation": 0,
            "ama_heartbeat_age_seconds": 45,
            "max_heartbeat_staleness_seconds": 600,
            "is_private_network": true,
            "ampls_connected": true
        }));
        assert_eq!(posture["disposition"], "iac_verified_zero_touch");
        assert_eq!(posture["requires_vm_inspection"], false);

        let pol = validate_vm_forensic_danger_zone_policy(&json!({
            "enabled": true,
            "mode": "agentless_disk_snapshot",
            "private_network_mode": "allow_private_disk_access",
            "direct_ssh_allowed": false,
            "retain_raw_source": false,
            "owner_risk_acknowledged": true,
            "ttl_hours": 24,
            "approved_iac_principals": ["spn-gh-oidc"],
            "scope_allowlist": ["rg-prod-app"]
        }))
        .unwrap();
        let gate = evaluate_vm_forensic_trigger_gate(
            &posture,
            &pol,
            &json!({"vm_resource_id": "/subscriptions/s1/resourceGroups/rg-prod-app/providers/Microsoft.Compute/virtualMachines/vm-1", "resource_group": "rg-prod-app", "dual_lock_rbac_verified": true}),
        );
        assert_eq!(gate["action"], "skip_iac_verified");
    }

    #[test]
    fn detects_all_three_out_of_band_layers_and_enforces_private_network_dual_lock_gate() {
        // Layer 1: Control plane mutation by human developer
        let l1 = evaluate_vm_deployment_posture(&json!({
            "approved_iac_principals": ["spn-gh-oidc"],
            "last_control_plane_caller": "dev@example.com",
            "non_iac_control_plane_ops": ["Microsoft.Compute/virtualMachines/runCommand/action"],
            "attestation_present": true,
            "attestation_digest_matches": true,
            "ssh_or_bastion_sessions_after_attestation": 0,
            "fim_change_events_after_attestation": 0,
            "ama_heartbeat_age_seconds": 30,
            "max_heartbeat_staleness_seconds": 600,
            "is_private_network": true,
            "ampls_connected": true
        }));
        assert_eq!(l1["disposition"], "out_of_band_control_plane");
        assert_eq!(l1["requires_vm_inspection"], true);

        // Layer 2: SSH/Bastion + FIM drift (invisible to Activity Log)
        let l2 = evaluate_vm_deployment_posture(&json!({
            "approved_iac_principals": ["spn-gh-oidc"],
            "last_control_plane_caller": "spn-gh-oidc",
            "non_iac_control_plane_ops": [],
            "attestation_present": true,
            "attestation_digest_matches": true,
            "ssh_or_bastion_sessions_after_attestation": 1,
            "fim_change_events_after_attestation": 3,
            "ama_heartbeat_age_seconds": 20,
            "max_heartbeat_staleness_seconds": 600,
            "is_private_network": true,
            "ampls_connected": true
        }));
        assert_eq!(l2["disposition"], "out_of_band_data_plane_fim");
        assert_eq!(l2["severity"], "critical");

        // Layer 3: Private VM without AMPLS / stopped AMA heartbeat -> blind spot suspected
        let l3 = evaluate_vm_deployment_posture(&json!({
            "approved_iac_principals": ["spn-gh-oidc"],
            "last_control_plane_caller": "spn-gh-oidc",
            "non_iac_control_plane_ops": [],
            "attestation_present": true,
            "attestation_digest_matches": true,
            "ssh_or_bastion_sessions_after_attestation": 0,
            "fim_change_events_after_attestation": 0,
            "ama_heartbeat_age_seconds": 1800,
            "max_heartbeat_staleness_seconds": 600,
            "is_private_network": true,
            "ampls_connected": false
        }));
        assert_eq!(l3["disposition"], "telemetry_blind_spot_suspected");

        let pol = validate_vm_forensic_danger_zone_policy(&json!({
            "enabled": true,
            "mode": "agentless_disk_snapshot",
            "private_network_mode": "allow_private_disk_access",
            "direct_ssh_allowed": false,
            "retain_raw_source": false,
            "owner_risk_acknowledged": true,
            "ttl_hours": 24,
            "granted_at_epoch_s": 1_700_000_000,
            "approved_iac_principals": ["spn-gh-oidc"],
            "scope_allowlist": ["rg-prod-app"]
        }))
        .unwrap();

        // Missing Dual-Lock RBAC blocks execution
        let blocked_rbac = evaluate_vm_forensic_trigger_gate(
            &l3,
            &pol,
            &json!({
                "vm_resource_id": "/subscriptions/s1/resourceGroups/rg-prod-app/providers/Microsoft.Compute/virtualMachines/vm-priv",
                "resource_group": "rg-prod-app",
                "dual_lock_rbac_verified": false,
                "is_private_network": true,
                "disk_access_private_endpoint_ready": true
            }),
        );
        assert_eq!(blocked_rbac["action"], "block_missing_dual_lock_rbac");

        // Private VM without DiskAccess Private Endpoint fails closed
        let blocked_pe = evaluate_vm_forensic_trigger_gate(
            &l3,
            &pol,
            &json!({
                "vm_resource_id": "/subscriptions/s1/resourceGroups/rg-prod-app/providers/Microsoft.Compute/virtualMachines/vm-priv",
                "resource_group": "rg-prod-app",
                "dual_lock_rbac_verified": true,
                "is_private_network": true,
                "disk_access_private_endpoint_ready": false
            }),
        );
        assert_eq!(blocked_pe["action"], "block_private_disk_access_not_ready");

        // CMK encrypted VM without decrypt authorization fails closed
        let blocked_cmk = evaluate_vm_forensic_trigger_gate(
            &l3,
            &pol,
            &json!({
                "vm_resource_id": "/subscriptions/s1/resourceGroups/rg-prod-app/providers/Microsoft.Compute/virtualMachines/vm-priv",
                "resource_group": "rg-prod-app",
                "dual_lock_rbac_verified": true,
                "is_private_network": true,
                "cmk_encrypted": true,
                "cmk_decrypt_authorized": false,
                "disk_access_private_endpoint_ready": true
            }),
        );
        assert_eq!(blocked_cmk["action"], "block_cmk_access_denied");

        // Private Deallocated VM with Dual-Lock + DiskAccess PE -> triggers agentless snapshot
        let ok_gate = evaluate_vm_forensic_trigger_gate(
            &l3,
            &pol,
            &json!({
                "vm_resource_id": "/subscriptions/s1/resourceGroups/rg-prod-app/providers/Microsoft.Compute/virtualMachines/vm-priv",
                "resource_group": "rg-prod-app",
                "dual_lock_rbac_verified": true,
                "is_private_network": true,
                "vm_deallocated": true,
                "cmk_encrypted": false,
                "disk_access_private_endpoint_ready": true
            }),
        );
        assert_eq!(ok_gate["action"], "trigger_agentless_disk_snapshot");
    }

    #[test]
    fn signed_run_command_requires_jit_hil_approval_and_falls_back_when_deallocated() {
        let l2 = evaluate_vm_deployment_posture(&json!({
            "approved_iac_principals": ["spn-gh-oidc"],
            "last_control_plane_caller": "spn-gh-oidc",
            "non_iac_control_plane_ops": [],
            "attestation_present": true,
            "attestation_digest_matches": true,
            "ssh_or_bastion_sessions_after_attestation": 1,
            "fim_change_events_after_attestation": 1,
            "ama_heartbeat_age_seconds": 15,
            "max_heartbeat_staleness_seconds": 600,
            "is_private_network": true,
            "ampls_connected": true
        }));
        let pol = validate_vm_forensic_danger_zone_policy(&json!({
            "enabled": true,
            "mode": "snapshot_plus_signed_run_command",
            "private_network_mode": "isolated_scanner_data_disk_attach",
            "direct_ssh_allowed": false,
            "retain_raw_source": false,
            "owner_risk_acknowledged": true,
            "ttl_hours": 12,
            "granted_at_epoch_s": 1_700_000_000,
            "approved_iac_principals": ["spn-gh-oidc"],
            "scope_allowlist": ["rg-prod-app"]
        }))
        .unwrap();

        let no_jit = evaluate_vm_forensic_trigger_gate(
            &l2,
            &pol,
            &json!({
                "vm_resource_id": "/subscriptions/s1/resourceGroups/rg-prod-app/providers/Microsoft.Compute/virtualMachines/vm-1",
                "resource_group": "rg-prod-app",
                "dual_lock_rbac_verified": true,
                "is_private_network": true,
                "vm_deallocated": false,
                "request_live_process_probe": true,
                "jit_hil_approved": false
            }),
        );
        assert_eq!(no_jit["action"], "block_missing_jit_hil_approval");

        let self_approved = evaluate_vm_forensic_trigger_gate(
            &l2,
            &pol,
            &json!({
                "vm_resource_id": "/subscriptions/s1/resourceGroups/rg-prod-app/providers/Microsoft.Compute/virtualMachines/vm-1",
                "resource_group": "rg-prod-app",
                "dual_lock_rbac_verified": true,
                "is_private_network": true,
                "vm_deallocated": false,
                "request_live_process_probe": true,
                "jit_hil_approved": true,
                "jit_requester_id": "owner@example.com",
                "jit_approver_id": "owner@example.com",
                "executor_principal_id": "mi-thor",
                "signed_collector_sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
            }),
        );
        assert_eq!(self_approved["action"], "block_self_approval_violation");

        let unsigned_script = evaluate_vm_forensic_trigger_gate(
            &l2,
            &pol,
            &json!({
                "vm_resource_id": "/subscriptions/s1/resourceGroups/rg-prod-app/providers/Microsoft.Compute/virtualMachines/vm-1",
                "resource_group": "rg-prod-app",
                "dual_lock_rbac_verified": true,
                "is_private_network": true,
                "vm_deallocated": false,
                "request_live_process_probe": true,
                "jit_hil_approved": true,
                "jit_requester_id": "dev@example.com",
                "jit_approver_id": "owner@example.com",
                "executor_principal_id": "mi-thor",
                "signed_collector_sha256": "not-a-sha256"
            }),
        );
        assert_eq!(unsigned_script["action"], "block_unsigned_collector_script");

        let with_jit = evaluate_vm_forensic_trigger_gate(
            &l2,
            &pol,
            &json!({
                "vm_resource_id": "/subscriptions/s1/resourceGroups/rg-prod-app/providers/Microsoft.Compute/virtualMachines/vm-1",
                "resource_group": "rg-prod-app",
                "dual_lock_rbac_verified": true,
                "is_private_network": true,
                "vm_deallocated": false,
                "request_live_process_probe": true,
                "jit_hil_approved": true,
                "jit_requester_id": "dev@example.com",
                "jit_approver_id": "owner@example.com",
                "executor_principal_id": "mi-thor",
                "signed_collector_sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
            }),
        );
        assert_eq!(with_jit["action"], "trigger_signed_readonly_run_command");
    }

    #[test]
    fn empty_control_plane_caller_fails_closed_and_trailing_slash_rg_scope_matches() {
        let posture = evaluate_vm_deployment_posture(&json!({
            "approved_iac_principals": ["spn-gh-oidc"],
            "last_control_plane_caller": "",
            "non_iac_control_plane_ops": [],
            "attestation_present": true,
            "attestation_digest_matches": true,
            "ssh_or_bastion_sessions_after_attestation": 0,
            "fim_change_events_after_attestation": 0,
            "ama_heartbeat_age_seconds": 30,
            "max_heartbeat_staleness_seconds": 600,
            "is_private_network": true,
            "ampls_connected": true
        }));
        assert_eq!(posture["disposition"], "unmanaged_missing_attestation");
        assert_eq!(posture["explanation_code"], "unverified_control_plane_caller");
        assert_eq!(posture["requires_vm_inspection"], true);

        let pol = validate_vm_forensic_danger_zone_policy(&json!({
            "enabled": true,
            "mode": "agentless_disk_snapshot",
            "private_network_mode": "allow_private_disk_access",
            "direct_ssh_allowed": false,
            "retain_raw_source": false,
            "owner_risk_acknowledged": true,
            "ttl_hours": 24,
            "granted_at_epoch_s": 1_700_000_000,
            "approved_iac_principals": ["spn-gh-oidc"],
            "scope_allowlist": ["/subscriptions/s1/resourceGroups/rg-prod-app/"]
        }))
        .unwrap();
        let gate = evaluate_vm_forensic_trigger_gate(
            &posture,
            &pol,
            &json!({
                "vm_resource_id": "/subscriptions/s1/resourceGroups/rg-prod-app/providers/Microsoft.Compute/virtualMachines/vm-1",
                "dual_lock_rbac_verified": true,
                "is_private_network": true,
                "disk_access_private_endpoint_ready": true,
                "now_epoch_s": 1_700_000_100
            }),
        );
        assert_eq!(gate["action"], "trigger_agentless_disk_snapshot");
    }

    #[test]
    fn redteam24_adversarial_guards_block_spoofed_rg_expiry_concurrency_cross_region_and_runtime_drift() {
        // RT-VMOOB-06: Runtime binary / cron drift without SSH login
        let rt_drift = evaluate_vm_deployment_posture(&json!({
            "approved_iac_principals": ["spn-gh-oidc"],
            "last_control_plane_caller": "spn-gh-oidc",
            "non_iac_control_plane_ops": [],
            "attestation_present": true,
            "attestation_digest_matches": true,
            "ssh_or_bastion_sessions_after_attestation": 0,
            "fim_change_events_after_attestation": 0,
            "unexpected_process_binary_drift_count": 1,
            "ama_heartbeat_age_seconds": 10,
            "max_heartbeat_staleness_seconds": 600,
            "is_private_network": true,
            "ampls_connected": true
        }));
        assert_eq!(rt_drift["disposition"], "out_of_band_runtime_binary_drift");

        // RT-VMOOB-07: Unsigned / stale attestation
        let unsigned_att = evaluate_vm_deployment_posture(&json!({
            "approved_iac_principals": ["spn-gh-oidc"],
            "last_control_plane_caller": "spn-gh-oidc",
            "non_iac_control_plane_ops": [],
            "attestation_present": true,
            "attestation_digest_matches": true,
            "attestation_signature_verified": false,
            "ama_heartbeat_age_seconds": 10,
            "max_heartbeat_staleness_seconds": 600,
            "is_private_network": true,
            "ampls_connected": true
        }));
        assert_eq!(unsigned_att["explanation_code"], "stale_or_unsigned_attestation");

        let pol = validate_vm_forensic_danger_zone_policy(&json!({
            "enabled": true,
            "mode": "agentless_disk_snapshot",
            "private_network_mode": "isolated_scanner_data_disk_attach",
            "direct_ssh_allowed": false,
            "retain_raw_source": false,
            "owner_risk_acknowledged": true,
            "ttl_hours": 1,
            "granted_at_epoch_s": 1_700_000_000,
            "max_concurrent_snapshots": 2,
            "approved_iac_principals": ["spn-gh-oidc"],
            "scope_allowlist": ["rg-prod-app"]
        }))
        .unwrap();

        // RT-VMOOB-02: Spoofed resource_group disagreeing with vm_resource_id is blocked
        let rg_spoof = evaluate_vm_forensic_trigger_gate(
            &rt_drift,
            &pol,
            &json!({
                "vm_resource_id": "/subscriptions/s1/resourceGroups/rg-secret/providers/Microsoft.Compute/virtualMachines/vm-crown",
                "resource_group": "rg-prod-app",
                "dual_lock_rbac_verified": true,
                "now_epoch_s": 1_700_000_100
            }),
        );
        assert_eq!(rg_spoof["action"], "block_out_of_allowlist");

        // RT-VMOOB-03: Expired grant is blocked
        let expired = evaluate_vm_forensic_trigger_gate(
            &rt_drift,
            &pol,
            &json!({
                "vm_resource_id": "/subscriptions/s1/resourceGroups/rg-prod-app/providers/Microsoft.Compute/virtualMachines/vm-1",
                "resource_group": "rg-prod-app",
                "dual_lock_rbac_verified": true,
                "now_epoch_s": 1_700_010_000
            }),
        );
        assert_eq!(expired["action"], "block_danger_zone_grant_expired");

        // RT-VMOOB-10: Concurrency cap exceeded is blocked
        let capped = evaluate_vm_forensic_trigger_gate(
            &rt_drift,
            &pol,
            &json!({
                "vm_resource_id": "/subscriptions/s1/resourceGroups/rg-prod-app/providers/Microsoft.Compute/virtualMachines/vm-1",
                "resource_group": "rg-prod-app",
                "dual_lock_rbac_verified": true,
                "active_snapshot_count": 2,
                "now_epoch_s": 1_700_000_100
            }),
        );
        assert_eq!(capped["action"], "block_snapshot_concurrency_cap_exceeded");

        // RT-VMOOB-13: Cross-region disk attach is blocked
        let xreg = evaluate_vm_forensic_trigger_gate(
            &rt_drift,
            &pol,
            &json!({
                "vm_resource_id": "/subscriptions/s1/resourceGroups/rg-prod-app/providers/Microsoft.Compute/virtualMachines/vm-1",
                "resource_group": "rg-prod-app",
                "dual_lock_rbac_verified": true,
                "vm_region": "koreacentral",
                "scanner_region": "eastus2",
                "now_epoch_s": 1_700_000_100
            }),
        );
        assert_eq!(xreg["action"], "block_cross_region_disk_attach_unsupported");

        // RT-VMOOB-18: Heimdall drift event preview has zero authority and zero raw source
        let ev = build_heimdall_oob_drift_event(
            &rt_drift,
            &xreg,
            "/subscriptions/s1/resourceGroups/rg-prod-app/providers/Microsoft.Compute/virtualMachines/vm-1",
        );
        assert_eq!(ev["event_type"], "code_security.out_of_band_deployment");
        assert_eq!(ev["grants_authority"], false);
        assert_eq!(ev["raw_source_included"], false);
    }
}
