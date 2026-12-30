// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Zero-Touch passive NVIDIA GPU driver observation bridge (`Tier 0` Defender ARG &
//! `Tier 1` Azure Monitor Log Analytics -> PostgreSQL `state_kv`).
//!
//! Strictly read-only (`vm_touched = false`, `read_only = true`). Never opens SSH,
//! never installs guest agents, and never performs driver patches or VM reboots.

#![deny(clippy::all)]

use fdai_contracts::aks_outbound_connector::sha256_hex;
use fdai_domain_core::gpu_driver_verification::{
    extract_gpu_driver_from_defender_arg_rows, extract_gpu_driver_from_log_analytics_tables,
    GpuDriverObservation, LOG_ANALYTICS_NVIDIA_DRIVER_KQL,
};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{json, Value};

/// Builds deterministic `state_kv` key/payload pairs for passive GPU driver observations.
#[must_use]
pub fn build_gpu_driver_state_kv_records(
    observations: &[GpuDriverObservation],
) -> Vec<(String, Value)> {
    let mut records = Vec::with_capacity(observations.len());
    for obs in observations {
        let Some(ref ver) = obs.driver_version else {
            continue;
        };
        let key_seed = format!(
            "{}:{}",
            obs.source_tier.as_str(),
            obs.resource_ref.to_ascii_lowercase()
        );
        let key = format!(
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
                "read_only": obs.read_only,
                "vm_touched": obs.vm_touched,
                "freshness_ttl_seconds": obs.freshness_ttl_seconds,
                "provenance_summary": obs.provenance_summary,
                "observed_at": obs.observed_at,
                "agent_path": ["Huginn", "Heimdall"]
            }
        });
        records.push((key, payload));
    }
    records
}

/// Builds the read-only Log Analytics HTTP JSON request body for Tier 1 NVIDIA driver KQL.
#[must_use]
pub fn build_log_analytics_gpu_driver_request_body() -> String {
    json!({
        "query": LOG_ANALYTICS_NVIDIA_DRIVER_KQL,
        "timespan": "P1D"
    })
    .to_string()
}

/// Upserts passive GPU driver observations into `state_kv`.
pub async fn persist_gpu_driver_observations_to_pg(
    client: &mut PgWireClient,
    observations: &[GpuDriverObservation],
) -> usize {
    let records = build_gpu_driver_state_kv_records(observations);
    let mut persisted = 0usize;
    for (key, payload) in records.into_iter().take(256) {
        let sql = format!(
            "INSERT INTO state_kv (key, value, updated_at) \
             VALUES ({}, {}::jsonb, NOW()) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
            pg_quote_literal(&key),
            pg_quote_literal(&payload.to_string()),
        );
        if client.simple_query(&sql).await.is_ok() {
            persisted += 1;
        }
    }
    persisted
}

/// Tier 0 entry point called directly from `azure_inventory_observer::delta_changes`
/// using already-fetched Defender for Cloud ARG `securityresources` rows (zero extra API calls).
pub async fn extract_and_persist_defender_gpu_drivers(
    client: &mut PgWireClient,
    defender_rows: &[Value],
    now_iso: &str,
) -> usize {
    let obs = extract_gpu_driver_from_defender_arg_rows(defender_rows, now_iso);
    if obs.is_empty() {
        return 0;
    }
    persist_gpu_driver_observations_to_pg(client, &obs).await
}

/// Tier 1 entry point called from `azure_log_observer` on Log Analytics KQL query results.
pub async fn extract_and_persist_log_analytics_gpu_drivers(
    dsn: &str,
    payload: &Value,
    now_iso: &str,
) -> usize {
    let obs = extract_gpu_driver_from_log_analytics_tables(payload, now_iso);
    if obs.is_empty() {
        return 0;
    }
    let Ok(pg_cfg) = PgConnectionConfig::from_dsn(dsn) else {
        return 0;
    };
    let Ok(mut client) = PgWireClient::checkout_pooled(&pg_cfg).await else {
        return 0;
    };
    let count = persist_gpu_driver_observations_to_pg(&mut client, &obs).await;
    PgWireClient::checkin_pooled(&pg_cfg, client).await;
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_domain_core::gpu_driver_verification::GpuDriverSourceTier;
    use fdai_http_runtime::serde_json;

    #[test]
    fn defender_rows_produce_zero_touch_state_kv_records() {
        let rows = vec![json!({
            "properties": {
                "displayName": "NVIDIA GPU Display Driver",
                "resourceDetails": {
                    "Id": "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-gpu/providers/Microsoft.Compute/virtualMachines/vm-h100-prod"
                },
                "additionalData": {
                    "softwareVendor": "NVIDIA",
                    "softwareName": "nvidia-driver-550",
                    "softwareVersion": "550.90.07"
                }
            }
        })];
        let obs = extract_gpu_driver_from_defender_arg_rows(&rows, "2026-12-17T01:00:00Z");
        let kv = build_gpu_driver_state_kv_records(&obs);
        assert_eq!(kv.len(), 1);
        assert!(kv[0].0.starts_with("runtime:gpu-observation:driver:tier0_defender_arg:"));
        let detail = kv[0].1.get("detail").expect("detail object required");
        assert_eq!(
            detail.get("driver_version").and_then(Value::as_str),
            Some("550.90.07")
        );
        assert_eq!(detail.get("read_only").and_then(Value::as_bool), Some(true));
        assert_eq!(detail.get("vm_touched").and_then(Value::as_bool), Some(false));
        assert_eq!(
            detail.get("source_tier").and_then(Value::as_str),
            Some(GpuDriverSourceTier::Tier0DefenderArg.as_str())
        );
    }

    #[test]
    fn log_analytics_request_body_uses_readonly_kql() {
        let body = build_log_analytics_gpu_driver_request_body();
        let val: Value = serde_json::from_str(&body).expect("valid json body");
        let query = val.get("query").and_then(Value::as_str).unwrap_or("");
        assert!(query.contains("ConfigurationData"));
        assert!(query.contains("NVRM: loading NVIDIA"));
        assert_eq!(val.get("timespan").and_then(Value::as_str), Some("P1D"));
    }
}
