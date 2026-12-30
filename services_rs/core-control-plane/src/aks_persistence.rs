// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust AKS Outbound Connector PostgreSQL Persistence Bridge (`aks_persistence`).
//!
//! Eliminates the in-memory-only silo in `aks_outbound_connector` by persisting directly into:
//! 1. `kubernetes_lifecycle_cursor` (satisfying foreign-key & time-order invariants)
//! 2. `kubernetes_lifecycle_observation` (enforcing `sha256:<64-hex>` observation_id,
//!    canonical `action IN ('added','modified','deleted')`, and `recorded_at >= occurred_at`)
//! 3. `ontology_resource` (`Workload`) + `ontology_link` (`workload_runs_on`)

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::json;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct K8sLifecycleObservationRecord {
    pub observation_id: String,
    pub cluster_ref: String,
    pub namespace: String,
    pub workload_ref: String,
    pub node_ref: String,
    pub event_kind: String,
    pub observed_at_iso: String,
    pub payload_json: String,
}

fn sha256_prefixed(seed: &str) -> String {
    fdai_contracts::digest::sha256_prefixed_hex(seed.as_bytes())
}

fn normalize_k8s_action(event_kind: &str) -> &'static str {
    let low = event_kind.to_ascii_lowercase();
    if low.contains("delete") || low.contains("evict") || low.contains("terminat") {
        "deleted"
    } else if low.contains("create") || low.contains("add") || low.contains("schedul") {
        "added"
    } else {
        "modified"
    }
}

pub fn build_upsert_k8s_lifecycle_sql(
    rec: &K8sLifecycleObservationRecord,
) -> Result<String, &'static str> {
    let ts_tr = rec.observed_at_iso.trim();
    if rec.observation_id.trim().is_empty()
        || rec.observation_id.len() > 256
        || rec.cluster_ref.trim().is_empty()
        || rec.cluster_ref.len() > 256
        || rec.workload_ref.trim().is_empty()
        || rec.workload_ref.len() > 512
        || ts_tr.len() < 19
        || ts_tr.len() > 40
        || ts_tr.as_bytes()[4] != b'-'
        || ts_tr.as_bytes()[7] != b'-'
        || ts_tr.chars().any(|c| c.is_control() || matches!(c, '\'' | ';' | '\\'))
    {
        return Err("invalid k8s lifecycle observation identifiers or timestamp");
    }
    let obs_sha = sha256_prefixed(&format!(
        "{}|{}|{}|{}",
        rec.cluster_ref.trim(),
        rec.observation_id.trim(),
        rec.workload_ref.trim(),
        rec.observed_at_iso.trim()
    ));
    let ev_ref: String = format!("k8s-ev:{}:{}", rec.cluster_ref.trim(), rec.observation_id.trim())
        .chars()
        .take(500)
        .collect();
    let id_q = pg_quote_literal(rec.observation_id.trim());
    let obs_sha_q = pg_quote_literal(&obs_sha);
    let ev_ref_q = pg_quote_literal(&ev_ref);
    let cluster_q = pg_quote_literal(rec.cluster_ref.trim());
    let wl_q = pg_quote_literal(rec.workload_ref.trim());
    let node_q = pg_quote_literal(if rec.node_ref.trim().is_empty() {
        "unknown-node"
    } else {
        rec.node_ref.trim()
    });
    let kind_clean = if rec.event_kind.trim().is_empty() {
        "LifecycleEvent"
    } else {
        rec.event_kind.trim()
    };
    let kind_q = pg_quote_literal(kind_clean);
    let action_q = pg_quote_literal(normalize_k8s_action(kind_clean));
    let ns_sql = if rec.namespace.trim().is_empty() {
        String::from("NULL")
    } else {
        pg_quote_literal(rec.namespace.trim())
    };
    let ts_q = pg_quote_literal(rec.observed_at_iso.trim());
    let name = rec.workload_ref.trim().rsplit('/').next().unwrap_or_default();
    let props = json!({
        "id": rec.workload_ref.trim(),
        "name": name,
        "workload_kind": "kubernetes",
        "effective_from": rec.observed_at_iso,
        "source_ref": rec.observation_id,
        "cluster_ref": rec.cluster_ref,
        "namespace": rec.namespace,
        "workload_ref": rec.workload_ref,
        "node_ref": rec.node_ref,
        "event_kind": kind_clean,
        "observed_at": rec.observed_at_iso,
        "raw": rec.payload_json,
    });
    let props_q = pg_quote_literal(&props.to_string());
    Ok(format!(
        "INSERT INTO kubernetes_lifecycle_cursor (\
             cluster_ref, sequence, coverage_started_at, coverage_through_at, retention_floor_at, updated_at\
         ) VALUES (\
             {cluster_q}, 1, LEAST({ts_q}::timestamptz, NOW()), LEAST({ts_q}::timestamptz, NOW()), LEAST({ts_q}::timestamptz, NOW()), NOW()\
         ) ON CONFLICT (cluster_ref) DO UPDATE SET \
             sequence = kubernetes_lifecycle_cursor.sequence + 1, \
             coverage_through_at = GREATEST(kubernetes_lifecycle_cursor.coverage_through_at, LEAST({ts_q}::timestamptz, NOW())), \
             updated_at = NOW(); \
         INSERT INTO kubernetes_lifecycle_observation (\
             observation_id, cluster_ref, event_uid, object_uid, object_kind, namespace, owner_uid, \
             reason, event_type, lifecycle_kind, action, occurred_at, recorded_at, source_revision, \
             occurrence_count, evidence_ref\
         ) VALUES (\
             {obs_sha_q}, {cluster_q}, {id_q}, {wl_q}, 'Workload', {ns_sql}, {node_q}, \
             {kind_q}, 'Normal', {kind_q}, {action_q}, LEAST({ts_q}::timestamptz, NOW()), NOW(), 'outbound-connector-v1', \
             1, {ev_ref_q}\
         ) ON CONFLICT DO NOTHING; \
         INSERT INTO ontology_resource (id, object_type, properties, created_at, updated_at) \
         VALUES ({wl_q}, 'Workload', {props_q}::jsonb, NOW(), NOW()) \
         ON CONFLICT (id) DO UPDATE SET updated_at = NOW(), properties = EXCLUDED.properties \
           || jsonb_strip_nulls(jsonb_build_object('effective_from', ontology_resource.properties->'effective_from')); \
         DELETE FROM ontology_link WHERE link_type = 'workload_runs_on' AND from_id = {wl_q} \
           AND ({action_q} = 'deleted' OR EXISTS ( \
             SELECT 1 FROM ontology_resource n WHERE n.id = {node_q} AND n.object_type = 'Resource')); \
         INSERT INTO ontology_link (link_type, from_id, to_id, properties) \
         SELECT 'workload_runs_on', {wl_q}, r.id, '{{}}'::jsonb \
         FROM ontology_resource r \
         WHERE {action_q} <> 'deleted' AND r.object_type = 'Resource' AND (r.id IN ({node_q}, {cluster_q}) \
           OR r.id = (SELECT min(c.id) FROM ontology_resource c WHERE c.object_type = 'Resource' \
                 AND c.properties->>'type' = 'kubernetes-cluster' AND c.properties->>'name' = {cluster_q} \
               HAVING count(*) = 1)) \
         ON CONFLICT (from_id, link_type, to_id) DO NOTHING;"
    ))
}

pub async fn persist_k8s_lifecycle_batch(
    dsn: &str,
    records: &[K8sLifecycleObservationRecord],
) -> usize {
    let Ok(cfg) = PgConnectionConfig::from_dsn(dsn) else {
        return 0;
    };
    let Ok(mut client) = PgWireClient::checkout_pooled(&cfg).await else {
        return 0;
    };
    let mut persisted = 0usize;
    for rec in records.iter().take(64) {
        if let Ok(sql) = build_upsert_k8s_lifecycle_sql(rec) {
            if let Err(err) = client.simple_query(&sql).await {
                eprintln!("[aks-persistence] observation not stored: {err}");
            } else {
                persisted += 1;
                let low = rec.event_kind.to_ascii_lowercase();
                if low.contains("oom")
                    || low.contains("evict")
                    || low.contains("crash")
                    || low.contains("backoff")
                    || low.contains("fail")
                    || low.contains("delete")
                {
                    let scope = format!("scope-k8s-{}", &sha256_prefixed(&rec.cluster_ref)[7..19]);
                    crate::azure_log_observer_telemetry::persist_telemetry_series_point(
                        &mut client,
                        &scope,
                        &rec.workload_ref,
                        "kubernetes.workload",
                        "k8s_workload_anomaly",
                        &rec.observed_at_iso,
                        1.0,
                        "warning",
                        Some(&rec.observation_id),
                    )
                    .await;
                    let _ = crate::operational_alert_dispatcher::dispatch_operational_alert(
                        Some(&mut client),
                        crate::operational_alert_dispatcher::OperationalAlertEvent {
                            source: String::from("aks_outbound_connector"),
                            alert_kind: String::from("k8s_workload_anomaly"),
                            severity: if low.contains("oom") || low.contains("crash") {
                                crate::operational_alert_dispatcher::AlertSeverity::High
                            } else {
                                crate::operational_alert_dispatcher::AlertSeverity::Medium
                            },
                            subscription_id: scope,
                            resource_id: rec.workload_ref.clone(),
                            title: format!("AKS workload anomaly: {}", rec.event_kind),
                            summary: format!(
                                "Cluster {} namespace {} workload {} reported {}",
                                rec.cluster_ref, rec.namespace, rec.workload_ref, rec.event_kind
                            ),
                            recommended_guard: Some(String::from("azure_capacity_watermark_and_autoscale_guard")),
                            evidence_digest: rec.observation_id.clone(),
                            observed_at: rec.observed_at_iso.clone(),
                        },
                    )
                    .await;
                }
            }
        }
    }
    PgWireClient::checkin_pooled(&cfg, client).await;
    persisted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn k8s_lifecycle_sql_satisfies_cursor_observation_and_ontology_link_constraints() {
        let sql = build_upsert_k8s_lifecycle_sql(&K8sLifecycleObservationRecord {
            observation_id: String::from("obs-k8s-1"),
            cluster_ref: String::from("aks-prod-01"),
            namespace: String::from("payments"),
            workload_ref: String::from("k8s://aks-prod-01/payments/checkout"),
            node_ref: String::from("aks-nodepool1-01"),
            event_kind: String::from("PodOOMKilled"),
            observed_at_iso: String::from("2026-12-09T00:00:00Z"),
            payload_json: String::from("{}"),
        })
        .unwrap();
        assert!(sql.contains("INSERT INTO kubernetes_lifecycle_cursor"));
        assert!(sql.contains("INSERT INTO kubernetes_lifecycle_observation"));
        assert!(sql.contains("'sha256:"));
        assert!(sql.contains("'modified'"));
        assert!(sql.contains("INSERT INTO ontology_resource"));
        assert!(sql.contains("'workload_runs_on'"));
    }
}
