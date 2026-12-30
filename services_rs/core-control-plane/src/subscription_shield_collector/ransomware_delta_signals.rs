// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Agentic Ransomware Cloud Backup/CMK Delta Extractor, Signature-Free Polymorphic Drift
//! Screener, and Automated PII Harvesting Cadence Detector (`INV-13`, `INV-14`).
//!
//! Kept in a dedicated SRP submodule so `open_world_delta.rs` stays strictly under the 1,500-line ceiling.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_contracts::subscription_security::{ActivitySignalKind, SecurityActivitySignal};
use fdai_http_runtime::serde_json::Value;

/// Extracts cloud-native ransomware backup/CMK sabotage and polymorphic runtime drift signals
/// from ARG `ResourceChanges` JSON rows (`Create`/`Update`/`Delete`).
#[must_use]
pub fn extract_ransomware_and_polymorphic_delta_signals(
    payload: &Value,
    default_actor: &str,
    observed_ts_ms: i64,
) -> Vec<SecurityActivitySignal> {
    let rows = payload
        .get("data")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut signals = Vec::new();

    for (idx, row) in rows.iter().enumerate() {
        let rid = row.get("targetId").and_then(Value::as_str).unwrap_or("").trim();
        let rtype = row
            .get("targetType")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let ctype = row.get("changeType").and_then(Value::as_str).unwrap_or("").trim();
        if rid.is_empty() || rtype.is_empty() {
            continue;
        }
        let actor = row
            .get("changedBy")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(default_actor);
        let changes_low = row
            .get("changes")
            .map(|c| c.to_string().to_ascii_lowercase())
            .unwrap_or_default();
        let is_delete = ctype.eq_ignore_ascii_case("Delete");

        // 1. Recovery Services Vault backup deletion / retention weakening / Storage Soft-Delete disable
        let backup_sabotage = (rtype.contains("recoveryservices/vaults")
            && (is_delete
                || rtype.contains("protecteditems")
                || rtype.contains("backuppolicies")
                || changes_low.contains("retention")
                || changes_low.contains("softdelete")))
            || (rtype.contains("storageaccounts/blobservices")
                && (changes_low.contains("\"enabled\":false")
                    || changes_low.contains("isversioningenabled")));
        if backup_sabotage {
            signals.push(SecurityActivitySignal {
                signal_id: format!("rw-bak-{idx}-{observed_ts_ms}"),
                event_time_ms: observed_ts_ms,
                actor_id: String::from(actor),
                target_node_id: String::from(rid),
                kind: ActivitySignalKind::BackupOrRecoveryNeutralized,
                anomaly_score_x100: 495,
                detail: format!(
                    "ARG delta detected backup/recovery sabotage {ctype} `{rtype}` on `{rid}`"
                ),
            });
        }

        // 2. Cloud BYOK/CMK ransomware tampering or Key Vault key destruction
        let cmk_tamper = (rtype.contains("keyvault/vaults/keys") && is_delete)
            || changes_low.contains("keyvaultproperties")
            || (changes_low.contains("keysource") && changes_low.contains("microsoft.keyvault"));
        if cmk_tamper {
            signals.push(SecurityActivitySignal {
                signal_id: format!("rw-cmk-{idx}-{observed_ts_ms}"),
                event_time_ms: observed_ts_ms,
                actor_id: String::from(actor),
                target_node_id: String::from(rid),
                kind: ActivitySignalKind::CloudCmkOrCryptoTampered,
                anomaly_score_x100: 515,
                detail: format!(
                    "ARG delta detected CMK/crypto tampering {ctype} `{rtype}` on `{rid}`"
                ),
            });
        }

        // 3. Signature-free polymorphic / fileless execution drift (VM extensions, RunCommand, Function slots)
        let poly_exec = rtype.contains("virtualmachines/extensions")
            || rtype.contains("hybridcompute/machines/extensions")
            || rtype.contains("virtualmachines/runcommands")
            || (rtype.contains("microsoft.web/sites") && changes_low.contains("zipdeploy"));
        if poly_exec && !is_delete {
            signals.push(SecurityActivitySignal {
                signal_id: format!("poly-exec-{idx}-{observed_ts_ms}"),
                event_time_ms: observed_ts_ms,
                actor_id: String::from(actor),
                target_node_id: String::from(rid),
                kind: ActivitySignalKind::PolymorphicExecutionDrift,
                anomaly_score_x100: 465,
                detail: format!(
                    "ARG delta detected unsigned/fileless execution drift {ctype} `{rtype}` on `{rid}`"
                ),
            });
        }
    }

    signals
}

/// Detects automated penetration-tool PII harvesting via human-impossible low-jitter cadence
/// and bulk record/byte egress velocity (independent of tool name or payload signature).
#[must_use]
pub fn detect_agentic_pii_harvest_cadence(
    actor_id: &str,
    target_resource_id: &str,
    inter_arrival_ms: &[u64],
    exported_pii_records: u64,
    observed_ts_ms: i64,
) -> Option<SecurityActivitySignal> {
    let gaps = (!inter_arrival_ms.is_empty()).then(|| {
        let n = inter_arrival_ms.len() as f64;
        let mean = inter_arrival_ms.iter().map(|&v| v as f64).sum::<f64>() / n;
        let var = inter_arrival_ms.iter().map(|&v| (v as f64 - mean).powi(2)).sum::<f64>() / n;
        (mean, var.sqrt())
    });
    judge_harvest_cadence(actor_id, target_resource_id, inter_arrival_ms.len(), gaps, exported_pii_records, observed_ts_ms)
}

/// The same judgement from counts: `gaps` is the mean and the deviation of the time between two requests.
#[must_use]
pub(super) fn judge_harvest_cadence(
    actor_id: &str,
    target_resource_id: &str,
    samples: usize,
    gaps: Option<(f64, f64)>,
    exported_pii_records: u64,
    observed_ts_ms: i64,
) -> Option<SecurityActivitySignal> {
    let (mean_ms, jitter_ms) = gaps.unwrap_or_default();
    let mechanical_cadence = gaps.is_some() && samples >= 15 && mean_ms <= 500.0 && jitter_ms <= 80.0;
    let bulk_pii = exported_pii_records >= 500;
    if !mechanical_cadence && !bulk_pii {
        return None;
    }
    Some(SecurityActivitySignal {
        signal_id: format!("pii-cadence-{observed_ts_ms}"),
        event_time_ms: observed_ts_ms,
        actor_id: String::from(actor_id),
        target_node_id: String::from(target_resource_id),
        kind: ActivitySignalKind::AgenticPiiHarvestCadence,
        anomaly_score_x100: if mechanical_cadence && bulk_pii { 510 } else { 460 },
        detail: format!(
            "automated PII harvesting cadence: samples={samples}, mean_iat_ms={mean_ms:.1}, jitter_ms={jitter_ms:.1}, exported_records={exported_pii_records}"
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_http_runtime::serde_json::json;

    #[test]
    fn extracts_cloud_backup_sabotage_cmk_tamper_polymorphic_drift_and_mechanical_pii_cadence() {
        let payload = json!({
            "data": [
                {
                    "targetId": "/subscriptions/sub-1/resourceGroups/rg-1/providers/Microsoft.RecoveryServices/vaults/rsv-1/backupFabrics/Azure/protectionContainers/c1/protectedItems/vm1",
                    "targetType": "microsoft.recoveryservices/vaults/backupfabrics/protectioncontainers/protecteditems",
                    "changeType": "Delete",
                    "changedBy": "spn-ransom"
                },
                {
                    "targetId": "/subscriptions/sub-1/resourceGroups/rg-1/providers/Microsoft.Storage/storageAccounts/st1",
                    "targetType": "microsoft.storage/storageaccounts",
                    "changeType": "Update",
                    "changedBy": "spn-ransom",
                    "changes": { "properties.encryption.keySource": { "newValue": "Microsoft.KeyVault" }, "properties.encryption.keyVaultProperties.keyName": { "newValue": "ext-key" } }
                },
                {
                    "targetId": "/subscriptions/sub-1/resourceGroups/rg-1/providers/Microsoft.Compute/virtualMachines/vm1/extensions/customScript",
                    "targetType": "microsoft.compute/virtualmachines/extensions",
                    "changeType": "Create",
                    "changedBy": "spn-poly"
                }
            ]
        });
        let sigs = extract_ransomware_and_polymorphic_delta_signals(&payload, "fallback", 1_760_000_000_000);
        assert!(sigs.iter().any(|s| s.kind == ActivitySignalKind::BackupOrRecoveryNeutralized));
        assert!(sigs.iter().any(|s| s.kind == ActivitySignalKind::CloudCmkOrCryptoTampered));
        assert!(sigs.iter().any(|s| s.kind == ActivitySignalKind::PolymorphicExecutionDrift));

        // Mechanical low-jitter enumeration (20 requests at ~120ms +-5ms) + 2,500 PII records
        let iat = vec![120, 122, 118, 121, 119, 120, 123, 117, 120, 121, 119, 120, 122, 118, 120, 121];
        let pii_sig = detect_agentic_pii_harvest_cadence("spn-bot", "api-users", &iat, 2_500, 1_760_000_000_000);
        assert!(pii_sig.is_some_and(|s| s.kind == ActivitySignalKind::AgenticPiiHarvestCadence && s.anomaly_score_x100 == 510));

        // Human irregular browsing (small count, high jitter) -> None (0 FP)
        let human_iat = vec![1_200, 4_500, 800, 9_100, 2_300];
        assert!(detect_agentic_pii_harvest_cadence("user-human", "api-users", &human_iat, 10, 1_760_000_000_000).is_none());
    }
}
