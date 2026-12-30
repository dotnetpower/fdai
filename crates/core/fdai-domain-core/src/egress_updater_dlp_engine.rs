// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Wave 3: Plane B Temporal C2/Beacon Egress, Third-Party Updater Supply Chain & DLP Exfiltration Guard (T05, T12, T15).

#![forbid(unsafe_code)]

use crate::threat_coverage_control_plane::{
    simulate_security_containment_twin, ActionExecutionPath, AutonomyClass, ContainmentTwinPreview,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EgressBeaconObservation {
    pub workload_id: String,
    pub destination_fqdn: String,
    pub inter_arrival_secs: Vec<f64>,
    pub domain_shannon_entropy: f64,
    pub mimics_k8s_api_path: bool,
    pub is_kubernetes_workload: bool,
    pub baseline_slo_burn_pct: f64,
    pub coupled_dependencies: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BeaconContainmentVerdict {
    pub beacon_detected: bool,
    pub interval_cv: f64,
    pub recommended_action: Option<&'static str>,
    pub autonomy_class: AutonomyClass,
    pub twin_preview: Option<ContainmentTwinPreview>,
}

const MIN_DLP_BULK_READ_SPIKE_BYTES: u64 = 10 * 1024 * 1024;
const COLD_START_DLP_BULK_READ_BYTES: u64 = 100 * 1024 * 1024;

fn normalize_fqdn(raw: &str) -> String {
    raw.trim().trim_end_matches('.').to_ascii_lowercase()
}

fn normalize_sha256_hex(raw: &str) -> String {
    let t = raw.trim();
    let stripped = if t.len() >= 7 && t[..7].eq_ignore_ascii_case("sha256:") {
        &t[7..]
    } else {
        t
    };
    stripped.trim().to_ascii_lowercase()
}

/// Returns `true` for canonical first-party Azure/Microsoft control-plane, telemetry, or
/// cluster-internal destinations whose fixed-interval heartbeats are benign unless combined
/// with K8s API path masquerading or high-entropy DGA subdomains.
#[must_use]
fn is_known_benign_periodic_destination(fqdn: &str) -> bool {
    let h = normalize_fqdn(fqdn);
    if h.is_empty() {
        return false;
    }
    if matches!(h.as_str(), "localhost" | "127.0.0.1" | "::1") {
        return true;
    }
    const BENIGN_SUFFIXES: &[&str] = &[
        "azure.com",
        "microsoft.com",
        "windows.net",
        "microsoftonline.com",
        "trafficmanager.net",
        "svc.cluster.local",
        "cluster.local",
    ];
    BENIGN_SUFFIXES
        .iter()
        .any(|sfx| h == *sfx || h.ends_with(&format!(".{sfx}")))
}

fn is_sensitive_purview_label(label: &str) -> bool {
    let norm: String = label
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c
            } else {
                '_'
            }
        })
        .collect();
    let collapsed = norm
        .split('_')
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>();
    if collapsed.is_empty() {
        return false;
    }
    let joined = collapsed.join("_");
    if matches!(
        joined.as_str(),
        "confidential"
            | "highly_confidential"
            | "restricted"
            | "pii"
            | "phi"
            | "pci"
            | "secret"
            | "top_secret"
    ) {
        return true;
    }
    collapsed.iter().any(|tok| {
        matches!(
            *tok,
            "confidential" | "restricted" | "pii" | "phi" | "pci" | "secret"
        )
    })
}

/// Analyze periodic C2 beacons and K8s-API-masquerading egress with Assurance Twin blast-radius preview (T05).
pub fn analyze_egress_beacon_causality(
    obs: &EgressBeaconObservation,
) -> Result<BeaconContainmentVerdict, &'static str> {
    if !obs.domain_shannon_entropy.is_finite() || obs.domain_shannon_entropy < 0.0 {
        return Err("domain_shannon_entropy must be finite and >= 0");
    }
    if obs.inter_arrival_secs.len() < 4 {
        return Ok(BeaconContainmentVerdict {
            beacon_detected: false,
            interval_cv: 1.0,
            recommended_action: None,
            autonomy_class: AutonomyClass::A0,
            twin_preview: None,
        });
    }
    if obs
        .inter_arrival_secs
        .iter()
        .any(|x| !x.is_finite() || *x <= 0.0)
    {
        return Err("inter_arrival_secs samples must all be finite and > 0");
    }
    let n = obs.inter_arrival_secs.len() as f64;
    let mean = obs.inter_arrival_secs.iter().sum::<f64>() / n;
    if !mean.is_finite() || mean <= 0.0 {
        return Err("inter_arrival_secs mean must be finite and > 0");
    }
    let variance = obs
        .inter_arrival_secs
        .iter()
        .map(|x| {
            let d = x - mean;
            d * d
        })
        .sum::<f64>()
        / n;
    let cv = variance.sqrt() / mean;
    let benign_periodic_dest = is_known_benign_periodic_destination(&obs.destination_fqdn);
    let periodic_beacon = cv <= 0.15 && mean >= 5.0 && !benign_periodic_dest;
    let high_entropy = obs.domain_shannon_entropy >= 3.8;
    let detected = periodic_beacon || obs.mimics_k8s_api_path || (cv <= 0.25 && high_entropy);

    if !detected {
        return Ok(BeaconContainmentVerdict {
            beacon_detected: false,
            interval_cv: cv,
            recommended_action: None,
            autonomy_class: AutonomyClass::A0,
            twin_preview: None,
        });
    }

    let action = if obs.is_kubernetes_workload {
        "remediate.kubernetes-network-policy"
    } else {
        "remediate.restrict-network-access"
    };
    let preview = simulate_security_containment_twin(
        action,
        1.5,
        obs.baseline_slo_burn_pct,
        obs.coupled_dependencies,
    )?;
    let autonomy = if preview.predicted_blast_radius <= 5 && preview.predicted_slo_burn_pct <= 5.0 {
        AutonomyClass::A3E
    } else {
        AutonomyClass::A3H
    };

    Ok(BeaconContainmentVerdict {
        beacon_detected: true,
        interval_cv: cv,
        recommended_action: Some(action),
        autonomy_class: autonomy,
        twin_preview: Some(preview),
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdaterSupplyChainObservation {
    pub updater_name: String,
    pub observed_fqdn: String,
    pub allowed_fqdns: Vec<String>,
    pub expected_sha256: String,
    pub observed_sha256: String,
    pub tamper_events_last_24h: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UpdaterDriftVerdict {
    pub anomalous: bool,
    pub reasons: Vec<&'static str>,
    pub recommended_action: Option<&'static str>,
    pub autonomy_class: AutonomyClass,
}

/// Evaluate third-party updater FQDN allowlist and artifact tamper-frequency drift (T12).
#[must_use]
pub fn evaluate_updater_supply_chain_drift(
    obs: &UpdaterSupplyChainObservation,
) -> UpdaterDriftVerdict {
    let mut reasons = Vec::new();
    let observed_fqdn = normalize_fqdn(&obs.observed_fqdn);
    let fqdn_allowed = !observed_fqdn.is_empty()
        && obs
            .allowed_fqdns
            .iter()
            .any(|f| normalize_fqdn(f) == observed_fqdn);
    if !fqdn_allowed {
        reasons.push("updater_fqdn_not_allowlisted");
    }
    let expected_hash = normalize_sha256_hex(&obs.expected_sha256);
    let observed_hash = normalize_sha256_hex(&obs.observed_sha256);
    if !expected_hash.is_empty() && expected_hash != observed_hash {
        reasons.push("updater_artifact_hash_mismatch");
    }
    if obs.tamper_events_last_24h >= 2 {
        reasons.push("updater_high_tamper_frequency");
    }

    if reasons.is_empty() {
        UpdaterDriftVerdict {
            anomalous: false,
            reasons,
            recommended_action: None,
            autonomy_class: AutonomyClass::A0,
        }
    } else {
        UpdaterDriftVerdict {
            anomalous: true,
            reasons,
            recommended_action: Some("remediate.restrict-network-access"),
            autonomy_class: AutonomyClass::A3E,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DlpExfiltrationObservation {
    pub resource_id: String,
    pub purview_sensitivity_label: String,
    pub dlp_policy_enabled: bool,
    pub read_volume_bytes_last_hour: u64,
    pub baseline_hourly_read_bytes: u64,
    pub public_or_sas_exposed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DlpContainmentVerdict {
    pub exfiltration_risk_high: bool,
    pub reasons: Vec<&'static str>,
    pub actions: Vec<(&'static str, ActionExecutionPath, AutonomyClass)>,
}

/// Correlate Purview sensitivity/DLP posture with Plane B read-volume spike for exfiltration containment (T15).
#[must_use]
pub fn evaluate_dlp_exfiltration_guard(obs: &DlpExfiltrationObservation) -> DlpContainmentVerdict {
    let mut reasons = Vec::new();
    let sensitive = is_sensitive_purview_label(&obs.purview_sensitivity_label);
    let relative_spike = obs.baseline_hourly_read_bytes > 0
        && obs.read_volume_bytes_last_hour >= MIN_DLP_BULK_READ_SPIKE_BYTES
        && obs.read_volume_bytes_last_hour >= obs.baseline_hourly_read_bytes.saturating_mul(5);
    let cold_start_bulk_spike = obs.baseline_hourly_read_bytes == 0
        && obs.read_volume_bytes_last_hour >= COLD_START_DLP_BULK_READ_BYTES;
    let spike = relative_spike || cold_start_bulk_spike;

    if sensitive && !obs.dlp_policy_enabled {
        reasons.push("purview_dlp_policy_disabled_on_sensitive_store");
    }
    if spike {
        reasons.push("anomalous_bulk_read_spike");
    }
    if sensitive && obs.public_or_sas_exposed {
        reasons.push("sensitive_store_public_or_sas_exposed");
    }

    let mut actions = Vec::new();
    if sensitive && (spike || obs.public_or_sas_exposed) {
        actions.push((
            "remediate.restrict-network-access",
            ActionExecutionPath::DirectApi,
            AutonomyClass::A3E,
        ));
    }
    if !reasons.is_empty() {
        actions.push((
            "tool.purview-dlp-alert",
            ActionExecutionPath::ToolCall,
            AutonomyClass::A1,
        ));
    }

    DlpContainmentVerdict {
        exfiltration_risk_high: !actions.is_empty() && (spike || obs.public_or_sas_exposed),
        reasons,
        actions,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn periodic_k8s_beacon_triggers_twin_preview_and_network_policy() -> Result<(), &'static str> {
        let verdict = analyze_egress_beacon_causality(&EgressBeaconObservation {
            workload_id: String::from("aks-payments-pod"),
            destination_fqdn: String::from("x9k2m8q7z1.example.invalid"),
            inter_arrival_secs: vec![60.0, 60.5, 59.8, 60.1, 60.2],
            domain_shannon_entropy: 4.1,
            mimics_k8s_api_path: true,
            is_kubernetes_workload: true,
            baseline_slo_burn_pct: 0.4,
            coupled_dependencies: 2,
        })?;
        assert!(verdict.beacon_detected);
        assert_eq!(
            verdict.recommended_action,
            Some("remediate.kubernetes-network-policy")
        );
        assert_eq!(verdict.autonomy_class, AutonomyClass::A3E);
        assert!(verdict.twin_preview.is_some());

        let bad = analyze_egress_beacon_causality(&EgressBeaconObservation {
            workload_id: String::from("aks-bad"),
            destination_fqdn: String::from("bad.example.invalid"),
            inter_arrival_secs: vec![10.0, f64::NAN, 10.0, 10.0],
            domain_shannon_entropy: 4.0,
            mimics_k8s_api_path: false,
            is_kubernetes_workload: false,
            baseline_slo_burn_pct: 0.1,
            coupled_dependencies: 1,
        });
        assert!(bad.is_err());
        Ok(())
    }

    #[test]
    fn updater_hash_mismatch_and_unlisted_fqdn_flagged() {
        let v = evaluate_updater_supply_chain_drift(&UpdaterSupplyChainObservation {
            updater_name: String::from("agent-updater"),
            observed_fqdn: String::from("cdn-rogue.example.invalid"),
            allowed_fqdns: vec![String::from("updates.vendor.example")],
            expected_sha256: String::from("aaaa"),
            observed_sha256: String::from("bbbb"),
            tamper_events_last_24h: 3,
        });
        assert!(v.anomalous);
        assert_eq!(v.reasons.len(), 3);
        assert_eq!(v.autonomy_class, AutonomyClass::A3E);
    }

    #[test]
    fn sensitive_store_bulk_read_triggers_a3e_block_and_dlp_tool() {
        let v = evaluate_dlp_exfiltration_guard(&DlpExfiltrationObservation {
            resource_id: String::from("st-cust-records"),
            purview_sensitivity_label: String::from("highly_confidential"),
            dlp_policy_enabled: false,
            read_volume_bytes_last_hour: 600_000_000,
            baseline_hourly_read_bytes: 50_000_000,
            public_or_sas_exposed: true,
        });
        assert!(v.exfiltration_risk_high);
        assert_eq!(v.actions.len(), 2);
        assert_eq!(v.actions[0].2, AutonomyClass::A3E);
    }

    #[test]
    fn precision_hardening_eliminates_benign_periodic_and_tiny_read_fps_and_catches_purview_cold_start_fns()
    -> Result<(), &'static str> {
        // FP fix: benign periodic Azure Monitor heartbeat must NOT trigger A3E C2 quarantine
        let benign_hb = analyze_egress_beacon_causality(&EgressBeaconObservation {
            workload_id: String::from("aks-otel-collector"),
            destination_fqdn: String::from("telemetry.monitor.azure.com."),
            inter_arrival_secs: vec![60.0, 60.1, 59.9, 60.0, 60.2],
            domain_shannon_entropy: 2.8,
            mimics_k8s_api_path: false,
            is_kubernetes_workload: true,
            baseline_slo_burn_pct: 0.2,
            coupled_dependencies: 1,
        })?;
        assert!(!benign_hb.beacon_detected);

        // FP fix: updater canonical trailing dot & sha256: prefix normalization
        let clean_updater = evaluate_updater_supply_chain_drift(&UpdaterSupplyChainObservation {
            updater_name: String::from("agent-updater"),
            observed_fqdn: String::from("updates.vendor.example."),
            allowed_fqdns: vec![String::from(" updates.vendor.example ")],
            expected_sha256: String::from("sha256:AAAA1111"),
            observed_sha256: String::from("aaaa1111"),
            tamper_events_last_24h: 0,
        });
        assert!(!clean_updater.anomalous);

        // FP fix: tiny 100B -> 600B read must NOT trigger bulk exfiltration spike
        let tiny_read = evaluate_dlp_exfiltration_guard(&DlpExfiltrationObservation {
            resource_id: String::from("st-small"),
            purview_sensitivity_label: String::from("Highly Confidential"),
            dlp_policy_enabled: true,
            read_volume_bytes_last_hour: 600,
            baseline_hourly_read_bytes: 100,
            public_or_sas_exposed: false,
        });
        assert!(!tiny_read.exfiltration_risk_high);

        // FN fix: Purview label with spaces/hierarchy + cold-start zero baseline 150 MiB dump MUST trigger
        let cold_dump = evaluate_dlp_exfiltration_guard(&DlpExfiltrationObservation {
            resource_id: String::from("st-archive-pii"),
            purview_sensitivity_label: String::from("Confidential\\All Employees"),
            dlp_policy_enabled: false,
            read_volume_bytes_last_hour: 150 * 1024 * 1024,
            baseline_hourly_read_bytes: 0,
            public_or_sas_exposed: false,
        });
        assert!(cold_dump.exfiltration_risk_high);
        assert!(cold_dump.reasons.contains(&"anomalous_bulk_read_spike"));
        assert!(cold_dump.reasons.contains(&"purview_dlp_policy_disabled_on_sensitive_store"));
        Ok(())
    }
}
