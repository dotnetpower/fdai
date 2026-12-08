//! Pure-Rust operational, CI, Azure deployment, drift, and service-lifecycle CLI modules.
//! Consolidates all migrated operational tooling with zero Python runtime dependency.
#![forbid(unsafe_code)]

pub mod arb_and_arch;
pub mod azure_ops_a;
pub mod azure_ops_b;
pub mod ci_infra;
pub mod code_security_prove;
pub mod scenario_lab;
pub mod service_deploy;
pub mod system_knowledge;

use ring::digest::{Context, SHA256};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        let hi = b >> 4;
        let lo = b & 0x0f;
        out.push(char::from(if hi < 10 { b'0' + hi } else { b'a' + (hi - 10) }));
        out.push(char::from(if lo < 10 { b'0' + lo } else { b'a' + (lo - 10) }));
    }
    out
}

pub fn sha256_bytes(bytes: &[u8]) -> String {
    let mut ctx = Context::new(&SHA256);
    ctx.update(bytes);
    hex_lower(ctx.finish().as_ref())
}

pub fn is_hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn is_sha40(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn utc_now_iso8601() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format_epoch_utc_iso8601(secs as i64)
}

pub fn format_epoch_utc_iso8601(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{min:02}:{sec:02}+00:00")
}

pub fn parse_iso8601_utc_secs(raw: &str) -> Result<i64, String> {
    let s = raw.trim();
    if s.len() < 20 {
        return Err(String::from("timestamp MUST include a timezone"));
    }
    let year: i64 = s[0..4].parse().map_err(|_| String::from("invalid year"))?;
    let month: u32 = s[5..7].parse().map_err(|_| String::from("invalid month"))?;
    let day: u32 = s[8..10].parse().map_err(|_| String::from("invalid day"))?;
    let hour: i64 = s[11..13].parse().map_err(|_| String::from("invalid hour"))?;
    let min: i64 = s[14..16].parse().map_err(|_| String::from("invalid minute"))?;
    let sec: i64 = s[17..19].parse().map_err(|_| String::from("invalid second"))?;
    let tz_part = &s[19..];
    let tz_clean = if let Some(rest) = tz_part.strip_prefix('.') {
        rest.trim_start_matches(|c: char| c.is_ascii_digit())
    } else {
        tz_part
    };
    let tz_offset_secs: i64 = if tz_clean == "Z" || tz_clean == "z" {
        0
    } else if tz_clean.len() == 6
        && (tz_clean.starts_with('+') || tz_clean.starts_with('-'))
        && tz_clean.as_bytes()[3] == b':'
    {
        let sign = if tz_clean.starts_with('+') { 1 } else { -1 };
        let th: i64 = tz_clean[1..3].parse().map_err(|_| String::from("invalid tz hour"))?;
        let tm: i64 = tz_clean[4..6].parse().map_err(|_| String::from("invalid tz minute"))?;
        sign * (th * 3600 + tm * 60)
    } else {
        return Err(String::from("timestamp MUST include a timezone"));
    };
    let y = year - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m_adj = if month > 2 { month - 3 } else { month + 9 } as u64;
    let doy = (153 * m_adj + 2) / 5 + u64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + (doe as i64) - 719_468;
    Ok(days * 86_400 + hour * 3600 + min * 60 + sec - tz_offset_secs)
}

pub fn canonical_json_string(val: &Value) -> String {
    let mut out = String::new();
    write_canonical_json(val, &mut out);
    out
}

fn write_canonical_json(val: &Value, out: &mut String) {
    match val {
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {
            if let Ok(s) = serde_json::to_string(val) {
                out.push_str(&s);
            }
        }
        Value::Array(arr) => {
            out.push('[');
            for (i, item) in arr.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_canonical_json(item, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            let sorted: BTreeMap<&str, &Value> = map.iter().map(|(k, v)| (k.as_str(), v)).collect();
            out.push('{');
            for (i, (k, v)) in sorted.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                if let Ok(ks) = serde_json::to_string(k) {
                    out.push_str(&ks);
                }
                out.push(':');
                write_canonical_json(v, out);
            }
            out.push('}');
        }
    }
}

pub fn https_json_request(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body_json: Option<&str>,
    timeout_secs: u64,
    max_bytes: usize,
) -> Result<Value, String> {
    if !url.starts_with("https://") {
        return Err(String::from("HTTPS URL required"));
    }
    let timeout_s = timeout_secs.to_string();
    let mut cmd = Command::new("/usr/bin/curl");
    cmd.args([
        "--silent",
        "--show-error",
        "--fail",
        "--proto",
        "=https",
        "--tlsv1.2",
        "--max-redirs",
        "0",
        "--max-time",
        &timeout_s,
        "--noproxy",
        "*",
        "-X",
        method,
    ]);
    for (k, v) in headers {
        cmd.arg("-H").arg(format!("{k}: {v}"));
    }
    if let Some(body) = body_json {
        cmd.arg("--data-raw").arg(body);
    }
    cmd.arg(url);
    let out = cmd.output().map_err(|e| format!("HTTPS request failed: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "HTTPS request failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    if out.stdout.len() > max_bytes {
        return Err(String::from("HTTPS response exceeds maximum bound"));
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("invalid JSON response: {e}"))
}

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xffff_ffff;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

/// Deterministic zero-dependency ZIP archive writer (STORE method, CRC-32 verified).
pub fn write_deterministic_zip(entries: &[(String, Vec<u8>)], target: &Path) -> Result<(), String> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
    }
    let mut buf: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    for (name, data) in entries {
        let name_bytes = name.as_bytes();
        let crc = crc32_ieee(data);
        let size = data.len() as u32;
        let offset = buf.len() as u32;

        // Local file header
        buf.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
        buf.extend_from_slice(&20_u16.to_le_bytes()); // version needed
        buf.extend_from_slice(&0_u16.to_le_bytes()); // flags
        buf.extend_from_slice(&0_u16.to_le_bytes()); // compression = STORE
        buf.extend_from_slice(&0_u16.to_le_bytes()); // mod time
        buf.extend_from_slice(&0x0021_u16.to_le_bytes()); // mod date (1980-01-01)
        buf.extend_from_slice(&crc.to_le_bytes());
        buf.extend_from_slice(&size.to_le_bytes());
        buf.extend_from_slice(&size.to_le_bytes());
        buf.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        buf.extend_from_slice(&0_u16.to_le_bytes()); // extra len
        buf.extend_from_slice(name_bytes);
        buf.extend_from_slice(data);

        // Central directory file header
        central.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
        central.extend_from_slice(&20_u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20_u16.to_le_bytes()); // version needed
        central.extend_from_slice(&0_u16.to_le_bytes()); // flags
        central.extend_from_slice(&0_u16.to_le_bytes()); // compression
        central.extend_from_slice(&0_u16.to_le_bytes()); // mod time
        central.extend_from_slice(&0x0021_u16.to_le_bytes()); // mod date
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes()); // extra
        central.extend_from_slice(&0_u16.to_le_bytes()); // comment
        central.extend_from_slice(&0_u16.to_le_bytes()); // disk start
        central.extend_from_slice(&0_u16.to_le_bytes()); // internal attr
        central.extend_from_slice(&0_u32.to_le_bytes()); // external attr
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    let cd_offset = buf.len() as u32;
    let cd_size = central.len() as u32;
    buf.extend_from_slice(&central);

    // End of central directory record
    let count = entries.len() as u16;
    buf.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
    buf.extend_from_slice(&0_u16.to_le_bytes());
    buf.extend_from_slice(&0_u16.to_le_bytes());
    buf.extend_from_slice(&count.to_le_bytes());
    buf.extend_from_slice(&count.to_le_bytes());
    buf.extend_from_slice(&cd_size.to_le_bytes());
    buf.extend_from_slice(&cd_offset.to_le_bytes());
    buf.extend_from_slice(&0_u16.to_le_bytes());

    fs::write(target, &buf).map_err(|e| format!("write {}: {e}", target.display()))
}

pub fn dispatch_ops_subcommand(subcmd: &str, args: &[String]) -> Option<Result<String, String>> {
    match subcmd {
        "runner-pool-policy" => Some(ci_infra::run_runner_pool_policy_cli(args)),
        "broker-entrypoint" => Some(ci_infra::run_broker_entrypoint_cli(args)),
        "ci-pool-canary" => Some(ci_infra::run_ci_pool_canary_cli(args)),
        "build-dev-gateway-artifact" => Some(ci_infra::run_build_dev_gateway_artifact_cli(args)),
        "run-runner-preflight" => Some(ci_infra::run_runner_preflight_cli(args)),
        "run-live-preflight" => Some(ci_infra::run_live_preflight_cli(args)),
        "check-arb-readiness" => Some(arb_and_arch::run_check_arb_readiness_cli(args)),
        "check-cost-governance-semantic-profile" => {
            Some(arb_and_arch::run_check_cost_governance_semantic_profile_cli(args))
        }
        "check-remote-service-evidence" => {
            Some(arb_and_arch::run_check_remote_service_evidence_cli(args))
        }
        "verify-remote-github-evidence" => {
            Some(arb_and_arch::run_verify_remote_github_evidence_cli(args))
        }
        "system-knowledge-prepare-deployment" => {
            Some(system_knowledge::run_prepare_deployment_cli(args))
        }
        "system-knowledge-guard-plan" => Some(system_knowledge::run_guard_plan_cli(args)),
        "system-knowledge-build-teams-app" => Some(system_knowledge::run_build_teams_app_cli(args)),
        "system-knowledge-install-teams-app" => {
            Some(system_knowledge::run_install_teams_app_cli(args))
        }
        "scenario-lab-adopt-retained-resources" => {
            Some(scenario_lab::run_adopt_retained_resources_cli(args))
        }
        "scenario-lab-readback-store-demo" => Some(scenario_lab::run_readback_store_demo_cli(args)),
        "scenario-lab-terraform-diagnostics" => {
            Some(scenario_lab::run_terraform_diagnostics_cli(args))
        }
        "azure-postgres-power-window" => Some(azure_ops_a::run_postgres_power_window_cli(args)),
        "azure-export-wara-database-context" => {
            Some(azure_ops_a::run_export_wara_database_context_cli(args))
        }
        "azure-materialize-inventory-execution" => {
            Some(azure_ops_a::run_materialize_inventory_execution_cli(args))
        }
        "azure-materialize-channel-edge-secrets" => {
            Some(azure_ops_a::run_materialize_channel_edge_secrets_cli(args))
        }
        "azure-materialize-system-knowledge-secret" => {
            Some(azure_ops_a::run_materialize_system_knowledge_secret_cli(args))
        }
        "azure-model-lifecycle-provider" => {
            Some(azure_ops_a::run_model_lifecycle_provider_cli(args))
        }
        "azure-model-lifecycle-reconciler" => {
            Some(azure_ops_a::run_model_lifecycle_reconciler_cli(args))
        }
        "azure-model-lifecycle-receipt" => Some(azure_ops_a::run_model_lifecycle_receipt_cli(args)),
        "azure-verify-model-deployments" => {
            Some(azure_ops_a::run_verify_model_deployments_cli(args))
        }
        "azure-require-resolved-capability" => {
            Some(azure_ops_a::run_require_resolved_capability_cli(args))
        }
        "azure-seal-model-endpoint-bindings" => {
            Some(azure_ops_a::run_seal_model_endpoint_bindings_cli(args))
        }
        "azure-sync-entra-spa-redirect" => Some(azure_ops_a::run_sync_entra_spa_redirect_cli(args)),
        "azure-capture-t2-startup-proof" => {
            Some(azure_ops_a::run_capture_t2_startup_proof_cli(args))
        }
        "azure-record-cost-governance-review" => {
            Some(azure_ops_a::run_record_cost_governance_review_cli(args))
        }
        "azure-record-cost-governance-review-batch" => {
            Some(azure_ops_a::run_record_cost_governance_review_batch_cli(args))
        }
        "azure-verify-deploy-identity-manifest" => {
            Some(azure_ops_a::run_verify_deploy_identity_manifest_cli(args))
        }
        "azure-run-inventory-network-cert-migrations" => {
            Some(azure_ops_a::run_inventory_network_cert_migrations_cli(args))
        }
        "azure-build-deployment-plan-metadata" => {
            Some(azure_ops_b::run_build_deployment_plan_metadata_cli(args))
        }
        "azure-build-deployment-apply-receipt" => {
            Some(azure_ops_b::run_build_deployment_apply_receipt_cli(args))
        }
        "azure-verify-deployment-plan" => Some(azure_ops_b::run_verify_deployment_plan_cli(args)),
        "azure-validate-deploy-request" => Some(azure_ops_b::run_validate_deploy_request_cli(args)),
        "azure-validate-protected-service-apply-request" => {
            Some(azure_ops_b::run_validate_protected_service_apply_request_cli(args))
        }
        "azure-enforce-plan-scope" => Some(azure_ops_b::run_enforce_plan_scope_cli(args)),
        "azure-guard-deploy-identity-plan" => {
            Some(azure_ops_b::run_guard_deploy_identity_plan_cli(args))
        }
        "azure-guard-operator-role-plan" => {
            Some(azure_ops_b::run_guard_operator_role_plan_cli(args))
        }
        "azure-guard-platform-migration-plan" => {
            Some(azure_ops_b::run_guard_platform_migration_plan_cli(args))
        }
        "azure-reconcile-deploy-identity-state" => {
            Some(azure_ops_b::run_reconcile_deploy_identity_state_cli(args))
        }
        "azure-genesis-private-plan-summary" => {
            Some(azure_ops_b::run_genesis_private_plan_summary_cli(args))
        }
        "azure-configuration-baseline-evidence" => {
            Some(azure_ops_b::run_configuration_baseline_evidence_cli(args))
        }
        "azure-decision-evidence-bundle" => {
            Some(azure_ops_b::run_decision_evidence_bundle_cli(args))
        }
        "azure-deployment-decision-evidence" => {
            Some(azure_ops_b::run_deployment_decision_evidence_cli(args))
        }
        "azure-prepare-decision-evidence-candidate" => {
            Some(azure_ops_b::run_prepare_decision_evidence_candidate_cli(args))
        }
        "local-materialize-authoritative-catalogs" => {
            Some(azure_ops_b::run_materialize_authoritative_catalogs_cli(args))
        }
        "local-materialize-authoritative-settings" => {
            Some(azure_ops_b::run_materialize_authoritative_settings_cli(args))
        }
        "service-contract" => Some(service_deploy::run_service_contract_cli(args)),
        "service-state-migration" => Some(service_deploy::run_state_migration_cli(args)),
        "service-hydrate-database-host" => Some(service_deploy::run_hydrate_cli("database-host", args)),
        "service-hydrate-console-origin" => {
            Some(service_deploy::run_hydrate_cli("console-origin", args))
        }
        "service-hydrate-event-topic" => Some(service_deploy::run_hydrate_cli("event-topic", args)),
        "service-hydrate-observation-context" => {
            Some(service_deploy::run_hydrate_cli("observation-context", args))
        }
        "service-hydrate-operator-request-receipts" => {
            Some(service_deploy::run_hydrate_cli("operator-request-receipts", args))
        }
        "service-hydrate-rca-reader-identity" => {
            Some(service_deploy::run_hydrate_cli("rca-reader-identity", args))
        }
        "service-deployment-inputs" => Some(service_deploy::run_deployment_inputs_cli(args)),
        "service-materialize-tfvars" => Some(service_deploy::run_materialize_tfvars_cli(args)),
        "service-drift-contract" => Some(service_deploy::run_drift_contract_cli(args)),
        "service-refresh-drift-digest" => Some(service_deploy::run_refresh_drift_digest_cli(args)),
        "service-peer-state" => Some(service_deploy::run_peer_state_cli(args)),
        "service-deployment-recovery" => Some(service_deploy::run_deployment_recovery_cli(args)),
        "service-live-observation" => Some(service_deploy::run_live_observation_cli(args)),
        "service-plan-bundle" => Some(service_deploy::run_plan_bundle_cli(args)),
        "service-guard-plan" => Some(service_deploy::run_service_guard_plan_cli(args)),
        "prove-native" => Some(code_security_prove::run_prove_native_cli(args)),
        "prove-managed" => Some(code_security_prove::run_prove_managed_cli(args)),
        "prove-script" => Some(code_security_prove::run_prove_script_cli(args)),
        _ => None,
    }
}
