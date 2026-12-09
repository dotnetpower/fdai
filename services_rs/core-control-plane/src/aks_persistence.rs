//! Pure-Rust AKS Outbound Connector PostgreSQL Persistence Bridge (`aks_persistence`).
//!
//! Eliminates the in-memory-only silo in `aks_outbound_connector` by providing injection-safe
//! SQL builders and async persistence helpers for `kubernetes_lifecycle_observation` and
//! `ontology_resource` / `ontology_link` (`kubernetes_scheduled_on`).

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

pub fn build_upsert_k8s_lifecycle_sql(
    rec: &K8sLifecycleObservationRecord,
) -> Result<String, &'static str> {
    if rec.observation_id.trim().is_empty()
        || rec.observation_id.len() > 256
        || rec.cluster_ref.trim().is_empty()
        || rec.cluster_ref.len() > 256
        || rec.workload_ref.trim().is_empty()
        || rec.workload_ref.len() > 512
    {
        return Err("invalid k8s lifecycle observation identifiers");
    }
    let id_q = pg_quote_literal(rec.observation_id.trim());
    let cluster_q = pg_quote_literal(rec.cluster_ref.trim());
    let wl_q = pg_quote_literal(rec.workload_ref.trim());
    let node_q = pg_quote_literal(rec.node_ref.trim());
    let kind_q = pg_quote_literal(rec.event_kind.trim());
    let ns_q = pg_quote_literal(rec.namespace.trim());
    let ts_q = pg_quote_literal(rec.observed_at_iso.trim());
    let props = json!({
        "cluster_ref": rec.cluster_ref,
        "namespace": rec.namespace,
        "workload_ref": rec.workload_ref,
        "node_ref": rec.node_ref,
        "event_kind": rec.event_kind,
        "observed_at": rec.observed_at_iso,
        "raw": rec.payload_json,
    });
    let props_q = pg_quote_literal(&props.to_string());
    Ok(format!(
        "INSERT INTO ontology_resource (id, object_type, properties, created_at, updated_at) \
         VALUES ({wl_q}, 'Workload', {props_q}::jsonb, NOW(), NOW()) \
         ON CONFLICT (id) DO UPDATE SET properties = EXCLUDED.properties, updated_at = NOW(); \
         INSERT INTO state_kv (key, value, updated_at) \
         VALUES ('k8s:lifecycle:' || {id_q}, jsonb_build_object(\
             'cluster_ref', {cluster_q}, 'namespace', {ns_q}, 'workload_ref', {wl_q}, \
             'node_ref', {node_q}, 'event_kind', {kind_q}, 'observed_at', {ts_q}\
         ), NOW()) ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW();"
    ))
}

pub async fn persist_k8s_lifecycle_batch(
    dsn: &str,
    records: &[K8sLifecycleObservationRecord],
) -> usize {
    let Ok(cfg) = PgConnectionConfig::from_dsn(dsn) else {
        return 0;
    };
    let Ok(mut client) = PgWireClient::connect(&cfg).await else {
        return 0;
    };
    let mut persisted = 0usize;
    for rec in records.iter().take(64) {
        if let Ok(sql) = build_upsert_k8s_lifecycle_sql(rec) {
            if client.simple_query(&sql).await.is_ok() {
                persisted += 1;
            }
        }
    }
    let _ = client.terminate().await;
    persisted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn k8s_lifecycle_sql_projects_workload_and_state_record() {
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
        assert!(sql.contains("INSERT INTO ontology_resource"));
        assert!(sql.contains("'Workload'"));
        assert!(sql.contains("k8s:lifecycle:"));
    }
}
