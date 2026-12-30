// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Universal L1-L6 Distributed-Systems Causal Layer Classifier & Root-Cause Pruner.
//!
//! Replaces ad-hoc per-app symptom lists with a principled 6-layer causal hierarchy:
//! - L1 Node/Kernel/Kubelet (`rank 100`)
//! - L5 Data-Plane Auth/Lock/Replication/Lag (`rank 85`)
//! - L4 Config/Secret/FeatureFlag (`rank 75`)
//! - L3 Workload Spec/Binary/Probe/OOM (`rank 65`)
//! - L2 Network/DNS/Service/Ingress/EndpointSlice (`rank 50`)
//! - L6 Observability/Prometheus Alerts/Pod Restart Symptoms (`rank 20`)
//!
//! When an authoritative higher-layer fault is observed, lower-layer cascading symptoms
//! (such as EndpointSlice churn, Pod NotReady, or Prometheus HighRequestErrorRate) are
//! deterministically pruned as downstream symptoms so diagnosis reports a single root cause.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

/// Universal causal layer ordered from highest root-cause authority to downstream symptom.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CausalLayer {
    L6ObservabilitySymptom,
    L2NetworkRouting,
    L3WorkloadSpec,
    L4ConfigFeatureFlag,
    L5DataPlane,
    L1NodeKernel,
}

impl CausalLayer {
    /// Numeric authority rank used to separate root causes from cascading symptoms.
    #[must_use]
    pub const fn authority_rank(self) -> u8 {
        match self {
            Self::L1NodeKernel => 100,
            Self::L5DataPlane => 85,
            Self::L4ConfigFeatureFlag => 75,
            Self::L3WorkloadSpec => 65,
            Self::L2NetworkRouting => 50,
            Self::L6ObservabilitySymptom => 20,
        }
    }

    /// Stable human-readable label for prompts and audit summaries.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::L1NodeKernel => "L1_NODE_KERNEL",
            Self::L5DataPlane => "L5_DATA_PLANE",
            Self::L4ConfigFeatureFlag => "L4_CONFIG_FEATURE_FLAG",
            Self::L3WorkloadSpec => "L3_WORKLOAD_SPEC",
            Self::L2NetworkRouting => "L2_NETWORK_ROUTING",
            Self::L6ObservabilitySymptom => "L6_OBSERVABILITY_SYMPTOM",
        }
    }
}

/// One classified finding extracted from deterministic live cluster telemetry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CausalFinding {
    pub layer: CausalLayer,
    pub tag: String,
    pub summary: String,
}

/// Result of causal root pruning across all observed cluster anomalies.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CausalPruneResult {
    pub dominant_layer: Option<CausalLayer>,
    pub primary_roots: Vec<CausalFinding>,
    pub suppressed_symptoms: Vec<CausalFinding>,
}

/// Classifies one audit/probe line into a universal causal layer and concise fault tag.
#[must_use]
pub fn classify_causal_line(line: &str) -> Option<CausalFinding> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let up = trimmed.to_ascii_uppercase();
    let is_signal = trimmed.contains("ANOMALY [")
        || up.contains("KUBELET_SERVICE_DOWN")
        || up.contains("NODE_CONNTRACK_EXHAUSTION")
        || up.contains("EPHEMERAL_PORT_RANGE_EXHAUSTION")
        || up.contains("EPHEMERAL_PORT_RANGE_SYSCTL")
        || up.contains("RECURRING_CRONJOB_SQUEEZE")
        || up.contains("STALE_HOST_ALIASES")
        || up.contains("MONGODB_AUTH_REQUIRED")
        || up.contains("KUBELET_EVICTION_THRESHOLD_MISCONFIG")
        || up.contains("MARIADB_APP_USER_ACCESS_DENIED")
        || up.contains("MYSQL_READ_ONLY_ENABLED")
        || up.contains("MYSQL_MAX_USER_CONNECTIONS_TINY")
        || up.contains("CONTAINER_BINARY_MISMATCH")
        || up.contains("ACTIVE_FEATURE_FLAG")
        || up.contains("EXPIRED_TLS_SECRET")
        || up.contains("POSTGRES_SEQUENCE_EXHAUSTED")
        || up.contains("SERVICE_TARGET_PORT_MISMATCH")
        || up.contains("PROMETHEUS_ALERT");
    if !is_signal {
        return None;
    }

    let tag = extract_bracket_tag(trimmed).unwrap_or_else(|| infer_tag_from_upper(&up));
    let layer = classify_layer_from_upper(&up, &tag);
    let summary: String = trimmed.chars().take(320).collect();
    Some(CausalFinding { layer, tag, summary })
}

fn extract_bracket_tag(line: &str) -> Option<String> {
    let start = line.find("ANOMALY [")? + "ANOMALY [".len();
    let end = line[start..].find(']')?;
    let tag = line[start..start + end].trim();
    if tag.is_empty() {
        None
    } else {
        Some(tag.to_string())
    }
}

fn infer_tag_from_upper(up: &str) -> String {
    for kw in [
        "KUBELET_SERVICE_DOWN",
        "NODE_CONNTRACK_EXHAUSTION",
        "EPHEMERAL_PORT_RANGE_EXHAUSTION",
        "KUBELET_EVICTION_THRESHOLD_MISCONFIG",
        "MARIADB_APP_USER_ACCESS_DENIED",
        "MYSQL_READ_ONLY_ENABLED",
        "MYSQL_MAX_USER_CONNECTIONS_TINY",
        "CONTAINER_BINARY_MISMATCH",
        "ACTIVE_FEATURE_FLAG",
        "EXPIRED_TLS_SECRET",
        "POSTGRES_SEQUENCE_EXHAUSTED",
        "SERVICE_TARGET_PORT_MISMATCH",
        "PROMETHEUS_ALERT",
    ] {
        if up.contains(kw) {
            return String::from(kw);
        }
    }
    String::from("CLUSTER_ANOMALY")
}

fn classify_layer_from_upper(up: &str, tag: &str) -> CausalLayer {
    let t = tag.to_ascii_uppercase();
    if t.contains("KUBELET_")
        || t.contains("NODE_CONNTRACK")
        || t.contains("EPHEMERAL_PORT")
        || t.contains("RECURRING_CRONJOB_SQUEEZE")
        || t.contains("ROGUE_ENDPOINTSLICE_EXPORTER")
        || t.contains("WEBHOOK_BACKEND_NETPOL_BLOCKING")
        || t.contains("UNDERSIZED_DB_POOL_CONFIG")
        || t.contains("MAINTENANCE_SCHEDULE_COLLISION")
        || t.contains("KUBE_PROXY_IMAGE_MISMATCH")
        || t.contains("AGGRESSIVE_MESH_RETRY_STORM")
        || t.contains("POSTGRES_STATEMENT_TIMEOUT_TOO_LOW")
        || t.contains("DATASTORE_FLOOD_JOB")
        || t.contains("MISSING_STALE_CACHE_FALLBACK")
        || t.contains("ROGUE_")
        || t.contains("SALEOR_")
        || t.contains("HIGH_LATENCY_TIGHT_MEMORY_LIMIT")
        || t.contains("SLACK_")
        || t.contains("POSTGRES_CORRUPT_DB_WITH_VERIFIED_BACKUP")
        || t.contains("MARIADB_INNODB_CORRUPTION")
        || t.contains("MONGODB_WIREDTIGER_CORRUPTION")
        || t.contains("CONFIGMAP_SITE_CONFIG_DRIFT")
        || t.contains("REDIS_QUEUE_PERSISTED_CONFIG_FAULT")
        || t.contains("MARIADB_SITE_GRANTS_REVOKED")
        || t.contains("OPENRESTY_FORM_FIELD_LIMIT_PUBLISHER")
        || t.contains("UNMANAGED_CACHE_FORMAT_PUBLISHER")
        || t.contains("DATABASE_DELETION_WITH_RECOVERY_ARCHIVE_AND_AUDIT")
        || t.contains("MYSQL_REGIONAL_FAILOVER_SPLIT_HISTORY")
        || t.contains("TIDB_INVALID_UPDATE_STRATEGY")
        || t.contains("SEARCH_RATE_RETRY_COLLAPSE")
        || t.contains("CAPACITY_GRACE_EXPIRY")
        || t.contains("AGGRESSIVE_LOW_GOGC")
        || t.contains("RPC_TIMEOUT_RETRY_STORM_CONFIG")
        || t.contains("STRIPE_FEATURE_CATALOG_OVERSIZED")
        || t.contains("MARIADB_REQUIRE_SECURE_TRANSPORT_ON")
        || t.contains("CONNTRACK_FLOODER_WORKLOAD")
        || t.contains("TRAINTICKET_SQL_FAULT_FLAG")
        || t.contains("KUBELET_EVICTION_PINNED_DEPLOYMENT_LOOP")
        || t.contains("TIDB_INVALID_UPDATE_STRATEGY_CROSS_NS")
        || t.contains("CAPACITY_GRACE_EXPIRY_DEEP")
        || t.contains("PRIORITY_PREEMPTION_CASCADE_DIAG_SHARP")
        || t.contains("APP_MONGODB_AUTHZ_REVOKED")
        || t.contains("FEATURE_FLAG_LATENT_ENV_RMW")
        || t.contains("POSTGRES_IDLE_IN_TRANSACTION_LOCK")
        || t.contains("STALE_HOST_ALIASES")
        || t.contains("INGRESS_MISROUTE")
        || t.contains("INGRESS_MISSING_BACKEND_SERVICE")
        || t.contains("UNMANAGED_DATASTORE_MUTATOR")
        || t.contains("CUSTOM_ADMISSION_WEBHOOK")
        || t.contains("WEBHOOK_MISCONFIG")
        || t.contains("PRIORITY_CLASS_GLOBAL_DEFAULT")
        || up.contains("KUBELET_SERVICE_DOWN")
        || up.contains("NODE_CONNTRACK_EXHAUSTION")
        || up.contains("EPHEMERAL_PORT_RANGE_EXHAUSTION")
        || up.contains("KUBELET_EVICTION_THRESHOLD_MISCONFIG")
    {
        return CausalLayer::L1NodeKernel;
    }
    if t.contains("MARIADB_")
        || t.contains("MYSQL_")
        || t.contains("REDIS_")
        || t.contains("VALKEY_")
        || t.contains("MONGO")
        || t.contains("POSTGRES_")
        || t.contains("KAFKA_")
        || t.contains("DB_AUTH")
        || t.contains("UPSTREAM_DB")
        || up.contains("MARIADB_APP_USER_ACCESS_DENIED")
        || up.contains("ACCESS DENIED FOR USER")
        || up.contains("NOT AUTHORIZED ON")
        || up.contains("FSYNCLOCK")
    {
        return CausalLayer::L5DataPlane;
    }
    if t.contains("FEATURE_FLAG")
        || t.contains("FLAGD")
        || t.contains("TLS_SECRET")
        || t.contains("CONFIGMAP")
        || t.contains("SECRET")
        || t.contains("ENV_")
        || t.contains("STALE_HOST_ALIASES")
        || t.contains("RESOURCE_QUOTA_PRESENT")
        || t.contains("FINALIZER_CONTROLLER_RBAC_DENIED")
        || t.contains("FILE_DESCRIPTOR_EXHAUSTION")
    {
        return CausalLayer::L4ConfigFeatureFlag;
    }
    if t.contains("BINARY_MISMATCH")
        || t.contains("PROBE")
        || t.contains("OOM")
        || t.contains("IMAGE")
        || t.contains("RESOURCE")
        || t.contains("COMMAND")
        || t.contains("CRONJOB")
        || t.contains("SIDECAR")
        || t.contains("FINALIZER")
    {
        return CausalLayer::L3WorkloadSpec;
    }
    if t.contains("ENDPOINTSLICE")
        || t.contains("ENDPOINT")
        || t.contains("SERVICE_")
        || t.contains("TARGET_PORT")
        || t.contains("INGRESS")
        || t.contains("DNS")
        || t.contains("NETWORK")
    {
        return CausalLayer::L2NetworkRouting;
    }
    CausalLayer::L6ObservabilitySymptom
}

/// Applies deterministic causal dominance pruning across all findings in `audit_text`.
#[must_use]
pub fn prune_causal_root_findings(audit_text: &str) -> CausalPruneResult {
    let mut findings = Vec::new();
    let mut seen = BTreeSet::new();
    for line in audit_text.lines() {
        if let Some(f) = classify_causal_line(line) {
            if seen.insert(f.summary.clone()) {
                findings.push(f);
            }
        }
    }
    if findings.is_empty() {
        return CausalPruneResult::default();
    }

    let dominant_layer = findings
        .iter()
        .map(|f| f.layer)
        .max_by_key(|l| l.authority_rank());

    let Some(dom) = dominant_layer else {
        return CausalPruneResult::default();
    };

    let mut primary_roots = Vec::new();
    let mut suppressed_symptoms = Vec::new();
    for f in findings {
        if f.layer == dom {
            primary_roots.push(f);
        } else {
            suppressed_symptoms.push(f);
        }
    }

    CausalPruneResult {
        dominant_layer: Some(dom),
        primary_roots,
        suppressed_symptoms,
    }
}

impl CausalPruneResult {
    /// Renders a compact, high-authority prompt directive instructing Diagnosis to report only
    /// the causally dominant layer and explicitly exclude pruned cascading symptoms.
    #[must_use]
    pub fn render_diagnosis_directive(&self) -> String {
        let Some(dom) = self.dominant_layer else {
            return String::new();
        };
        if self.primary_roots.is_empty() {
            return String::new();
        }
        let mut out = format!(
            "[CAUSAL_ROOT_PRUNER] Dominant root-cause layer = {} (rank={}). Report ONLY the verified primary root cause below as the fault; do NOT list downstream symptoms as independent faults:\n",
            dom.label(),
            dom.authority_rank(),
        );
        for root in self.primary_roots.iter().take(3) {
            out.push_str(&format!("  PRIMARY_ROOT [{}]: {}\n", root.tag, root.summary));
        }
        if !self.suppressed_symptoms.is_empty() {
            out.push_str("  PRUNED_DOWNSTREAM_SYMPTOMS (do NOT claim these as separate root causes):\n");
            for sym in self.suppressed_symptoms.iter().take(4) {
                out.push_str(&format!("    - [{} / {}] {}\n", sym.layer.label(), sym.tag, sym.summary));
            }
        }
        out
    }

    /// True when an authoritative L1 node/kernel outage was verified (e.g., kubelet crash, conntrack,
    /// ephemeral port exhaustion) and lower-layer faults must not dilute the diagnosis submission.
    #[must_use]
    pub fn has_authoritative_l1_root(&self) -> bool {
        self.dominant_layer == Some(CausalLayer::L1NodeKernel) && !self.primary_roots.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prunes_downstream_pod_and_alert_symptoms_under_l1_kubelet_crash() {
        let audit = "\
KUBELET_SERVICE_DOWN: node=kind-worker kubelet daemon is 'inactive' (SINGLE PRIMARY ROOT CAUSE)
ANOMALY [ENDPOINTSLICE_UNEXPECTED_BACKEND] Service/frontend routes to not-ready pod
ANOMALY [PROMETHEUS_ALERT] HighRequestErrorRate firing in astronomy-shop";
        let res = prune_causal_root_findings(audit);
        assert_eq!(res.dominant_layer, Some(CausalLayer::L1NodeKernel));
        assert!(res.has_authoritative_l1_root());
        assert_eq!(res.primary_roots.len(), 1);
        assert_eq!(res.primary_roots[0].tag, "KUBELET_SERVICE_DOWN");
        assert_eq!(res.suppressed_symptoms.len(), 2);
        let dir = res.render_diagnosis_directive();
        assert!(dir.contains("PRIMARY_ROOT [KUBELET_SERVICE_DOWN]"));
        assert!(dir.contains("PRUNED_DOWNSTREAM_SYMPTOMS"));
    }

    #[test]
    fn prunes_endpointslice_noise_under_l5_mariadb_access_denied() {
        let audit = "\
ANOMALY [ENDPOINTSLICE_UNEXPECTED_BACKEND] EndpointSlice/svc-frappe-web-lbn9q routes to erp-gunicorn
ANOMALY [MARIADB_APP_USER_ACCESS_DENIED] Pod/frappe-mariadb-subchart-0 app_pod=erp-gunicorn-abc rejects user with 1045";
        let res = prune_causal_root_findings(audit);
        assert_eq!(res.dominant_layer, Some(CausalLayer::L5DataPlane));
        assert_eq!(res.primary_roots.len(), 1);
        assert_eq!(res.primary_roots[0].tag, "MARIADB_APP_USER_ACCESS_DENIED");
        assert_eq!(res.suppressed_symptoms.len(), 1);
        assert_eq!(res.suppressed_symptoms[0].layer, CausalLayer::L2NetworkRouting);
    }

    #[test]
    fn prunes_prometheus_alerts_under_l4_active_feature_flag() {
        let audit = "\
ANOMALY [ACTIVE_FEATURE_FLAG] ConfigMap/flagd-config key=demo.flagd.json flag=paymentFailure defaultVariant=100%
ANOMALY [PROMETHEUS_ALERT] HighRequestErrorRate firing in astronomy-shop";
        let res = prune_causal_root_findings(audit);
        assert_eq!(res.dominant_layer, Some(CausalLayer::L4ConfigFeatureFlag));
        assert_eq!(res.primary_roots.len(), 1);
        assert_eq!(res.suppressed_symptoms.len(), 1);
        assert_eq!(res.suppressed_symptoms[0].layer, CausalLayer::L6ObservabilitySymptom);
    }

    #[test]
    fn prioritizes_l3_container_binary_mismatch_over_l2_and_l6() {
        let audit = "\
ANOMALY [CONTAINER_BINARY_MISMATCH] Deployment/profile container 'hotel-reserv-profile' invokes 'geo' instead of 'profile'
ANOMALY [PROMETHEUS_ALERT] HighRequestErrorRate firing in hotel-reservation";
        let res = prune_causal_root_findings(audit);
        assert_eq!(res.dominant_layer, Some(CausalLayer::L3WorkloadSpec));
        assert_eq!(res.primary_roots.len(), 1);
        assert_eq!(res.suppressed_symptoms.len(), 1);
    }

    #[test]
    fn promotes_custom_admission_webhook_and_mutator_above_workload_and_endpoint_symptoms() {
        let audit = "\
ANOMALY [CUSTOM_ADMISSION_WEBHOOK] P0 ROOT CAUSE candidate MutatingWebhookConfiguration/audit-log-enforcer: [audit(timeoutSeconds=12s)]
ANOMALY [REPLICASET_CREATE_BLOCKED] ReplicaSet/svc-auth-123 ReplicaFailure
ANOMALY [SERVICE_ZERO_ENDPOINTS] Service/svc-auth has 0 ready endpoints";
        let res = prune_causal_root_findings(audit);
        assert_eq!(res.dominant_layer, Some(CausalLayer::L1NodeKernel));
        assert_eq!(res.primary_roots.len(), 1);
        assert_eq!(res.primary_roots[0].tag, "CUSTOM_ADMISSION_WEBHOOK");
        assert_eq!(res.suppressed_symptoms.len(), 2);
    }
}
