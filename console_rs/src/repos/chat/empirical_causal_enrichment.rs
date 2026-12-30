// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP Submodule `repos::chat::empirical_causal_enrichment`:
//! Enriches 3-hop `ontology_link` graphs with live bitemporal `unless_inhibitors`,
//! verified `causal_edge_evidence` (`granger_r2_gain`, `evidence_grade`), and
//! recent `azure_telemetry_series` node measurements (`node_telemetry`) so
//! `chat_ontology_cognitive_bridge` performs grounded empirical causal inference.

use super::{cell_str, pg_quote_literal, BTreeSet, DbHandle};
use serde_json::{json, Map, Value};
use fdai_domain_core::telemetry_readings::{guard_states, is_stress_series, link_guard, normalize_metric_stress};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default)]
pub(super) struct EmpiricalGraphEnrichment {
    pub node_telemetry: Map<String, Value>,
    pub node_telemetry_metrics: Map<String, Value>,
    pub observed_inhibitor_states: Map<String, Value>,
    pub hot_calibration_brier_ema: Option<f64>,
    pub open_preventive_guard_gaps: i64,
    pub active_operational_alerts: i64,
    pub unauthorized_changes_open: i64,
}

fn short_label(raw: &str) -> String {
    raw.trim()
        .rsplit('/')
        .next()
        .unwrap_or(raw.trim())
        .trim()
        .chars()
        .take(64)
        .collect()
}

/// Enriches `edges` in-place with live `unless_inhibitors` + `causal_weight` + `granger_r2_gain`
/// + `evidence_grade`, and returns node telemetry vectors, live inhibitor states, Postgres HOT
/// domain calibration Brier EMA, and open preventive guard gaps count.
pub(super) async fn enrich_multihop_graph_with_empirical_evidence(
    db: &DbHandle,
    nodes: &BTreeSet<String>,
    edges: &mut [Value],
) -> EmpiricalGraphEnrichment {
    let mut out = EmpiricalGraphEnrichment::default();
    if !db.is_configured() || nodes.is_empty() {
        return out;
    }

    let node_list: Vec<String> = nodes.iter().take(48).cloned().collect();
    let quoted_nodes: Vec<String> = node_list.iter().map(|n| pg_quote_literal(n)).collect();
    let in_clause = quoted_nodes.join(", ");

    // Build all 5 independent empirical enrichment queries up front and run them concurrently
    // via `tokio::join!` instead of 5 sequential PostgreSQL round-trips.
    let bitemp_sql = format!(
        "SELECT source_ref, target_ref, weight, COALESCE(unless_inhibitors::text, '[]') \
         FROM ontology_topology_bitemporal \
         WHERE valid_to IS NULL \
           AND (source_ref IN ({in_clause}) OR target_ref IN ({in_clause})) \
         ORDER BY recorded_at DESC LIMIT 64"
    );
    let causal_sql = "SELECT cause_concept, effect_concept, evidence_grade, granger_r2_gain, \
                             optimal_lag_seconds, confounder_controlled \
                      FROM causal_edge_evidence \
                      WHERE subscription_id <> 'code-security' \
                        AND evidence_grade IN ('temporal_granger_supported', 'quasi_experimental', 'interventional_verified') \
                      ORDER BY granger_r2_gain DESC LIMIT 64";
    let tel_sql_opt =
        fdai_adapter_postgres::temporal_causal_pg::build_fetch_latest_telemetry_by_resources_sql(
            &node_list, 1_440, 128,
        )
        .ok();
    let prop_sql = format!(
        "SELECT COALESCE(properties::text, '{{}}'), id, COALESCE(properties->>'type', '') \
         FROM ontology_resource WHERE id IN ({in_clause}) LIMIT 48"
    );
    let hot_sql = "SELECT \
        (SELECT AVG(rolling_brier_ema)::text FROM hot_domain_calibration_state WHERE total_settlements > 0), \
        (SELECT count(*)::text FROM preventive_guard_gaps WHERE resolved_at IS NULL), \
        (SELECT count(*)::text FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' AND COALESCE(value->>'state', 'open') = 'open'), \
        (SELECT count(*)::text FROM unauthorized_change_finding WHERE matched_change_id IS NULL)";

    let (bitemp_res, causal_res, tel_res, prop_res, hot_res) = tokio::join!(
        db.query_single_readonly(&bitemp_sql),
        db.query_single_readonly(causal_sql),
        async {
            if let Some(ref sql) = tel_sql_opt {
                db.query_single_readonly(sql).await.ok()
            } else {
                None
            }
        },
        db.query_single_readonly(&prop_sql),
        db.query_single_readonly(hot_sql),
    );

    // 1. Live bitemporal weights & unless_inhibitors for edges in this subgraph
    let mut bitemp_map: BTreeMap<(String, String), (f64, Vec<String>)> = BTreeMap::new();
    if let Ok(qr) = bitemp_res {
        for r in &qr.rows {
            let s = cell_str(r, 0);
            let t = cell_str(r, 1);
            let w = cell_str(r, 2).parse::<f64>().unwrap_or(1.0);
            let inh: Vec<String> = serde_json::from_str::<Value>(&cell_str(r, 3))
                .ok()
                .and_then(|v| {
                    v.as_array().map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .map(String::from)
                            .collect()
                    })
                })
                .unwrap_or_default();
            if !s.is_empty() && !t.is_empty() && w.is_finite() {
                bitemp_map.entry((s, t)).or_insert((w, inh));
            }
        }
    }

    // 2. Live empirical causal_edge_evidence (strictly operational, excluding static code-security)
    let mut causal_map: BTreeMap<(String, String), (String, f64, i64, bool)> = BTreeMap::new();
    if let Ok(qr) = causal_res {
        for r in &qr.rows {
            let c = cell_str(r, 0).to_ascii_lowercase();
            let e = cell_str(r, 1).to_ascii_lowercase();
            let g = cell_str(r, 2);
            let r2 = cell_str(r, 3).parse::<f64>().unwrap_or(0.0);
            let lag = cell_str(r, 4).parse::<i64>().unwrap_or(0);
            let conf = matches!(cell_str(r, 5).as_str(), "t" | "true");
            if !c.is_empty() && !e.is_empty() && r2.is_finite() {
                causal_map.entry((c, e)).or_insert((g, r2, lag, conf));
            }
        }
    }

    let guards: BTreeMap<String, BTreeMap<String, Option<bool>>> = prop_res
        .map(|qr| qr.rows)
        .unwrap_or_default()
        .iter()
        .filter_map(|r| {
            let properties = serde_json::from_str::<Value>(&cell_str(r, 0)).ok()?;
            Some((cell_str(r, 1).to_ascii_lowercase(), guard_states(&cell_str(r, 2), &properties)))
        })
        .collect();

    for edge in edges.iter_mut() {
        let from_id = edge
            .get("from_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let to_id = edge
            .get("to_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let link_type = edge.get("link_type").and_then(Value::as_str).unwrap_or("");
        // The evidence names the cause first, and a link names the holder of the reference first.
        let (cause, effect) = if crate::repos::governance::impact_runs_to_holder(link_type) {
            (to_id.clone(), from_id.clone())
        } else {
            (from_id.clone(), to_id.clone())
        };
        let fk = short_label(&cause).to_ascii_lowercase();
        let tk = short_label(&effect).to_ascii_lowercase();
        let ends = [from_id.clone(), to_id.clone()];
        if let Some(obj) = edge.as_object_mut() {
            let weighed = bitemp_map.get(&(cause, effect)).or_else(|| bitemp_map.get(&(from_id, to_id)));
            if let Some((w, inh)) = weighed {
                obj.insert(String::from("causal_weight"), json!(w));
                // The graph looks up a guard by its name alone, so every edge has names of its own.
                let mut names = Vec::with_capacity(inh.len());
                for guard in inh {
                    let ends = [&ends[0], &ends[1]].map(|id| guards.get(&id.to_ascii_lowercase()));
                    let name = format!("{guard} of {fk} -> {tk}");
                    out.observed_inhibitor_states.insert(name.clone(), json!(link_guard(ends, guard)));
                    names.push(name);
                }
                if !names.is_empty() {
                    obj.insert(String::from("unless_inhibitors"), json!(names));
                }
            }
            if let Some((grade, r2, lag, conf)) = causal_map.get(&(fk, tk)) {
                obj.insert(String::from("evidence_grade"), json!(grade));
                obj.insert(String::from("granger_r2_gain"), json!(r2));
                obj.insert(String::from("optimal_lag_seconds"), json!(lag));
                obj.insert(String::from("confounder_controlled"), json!(conf));
            }
        }
    }

    // 3. Live latest azure_telemetry_series values per node (preserving multi-metric vectors + peak stress)
    let mut node_metrics_acc: BTreeMap<String, BTreeMap<String, f64>> = BTreeMap::new();
    if let Some(qr) = tel_res {
        for r in &qr.rows {
            let rid = cell_str(r, 0);
            let concept = cell_str(r, 1);
            if !is_stress_series(&concept) {
                continue;
            }
            if let Ok(raw_val) = cell_str(r, 2).parse::<f64>() {
                if raw_val.is_finite() {
                    let lbl = short_label(&rid);
                    if !lbl.is_empty() {
                        let norm = normalize_metric_stress(&concept, raw_val);
                        node_metrics_acc
                            .entry(lbl)
                            .or_default()
                            .entry(concept)
                            .or_insert(norm);
                    }
                }
            }
        }
    }
    for (lbl, metrics) in node_metrics_acc {
        let peak = metrics.values().copied().fold(0.0_f64, f64::max);
        out.node_telemetry.insert(lbl.clone(), json!(peak));
        let mut m_obj = Map::new();
        for (k, v) in metrics {
            m_obj.insert(k, json!(v));
        }
        out.node_telemetry_metrics.insert(lbl, Value::Object(m_obj));
    }

    // 4. Live Postgres HOT domain calibration Brier EMA + open preventive guard gaps + alerts + unauthorized changes
    if let Ok(qr) = hot_res {
        if let Some(r) = qr.rows.first() {
            out.hot_calibration_brier_ema = cell_str(r, 0)
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && (0.0..=1.0).contains(v));
            out.open_preventive_guard_gaps = cell_str(r, 1).parse::<i64>().unwrap_or(0).max(0);
            out.active_operational_alerts = cell_str(r, 2).parse::<i64>().unwrap_or(0).max(0);
            out.unauthorized_changes_open = cell_str(r, 3).parse::<i64>().unwrap_or(0).max(0);
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repos::test_graph::TestGraph;

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_link_has_the_guards_of_its_own_ends_and_changes_are_no_stress() {
        let graph = TestGraph::create(
            "chat_evidence",
            &["open postgresql-server", "closed postgresql-server", "app-a compute.web-app", "app-b compute.web-app"],
            &["app-a depends_on open", "app-b depends_on closed"],
        )
        .await;
        graph
            .run(
                "ALTER TABLE ontology_topology_bitemporal ADD COLUMN weight float8 DEFAULT 1; \
                 UPDATE ontology_resource SET properties = properties || jsonb_build_object('properties', jsonb_build_object(\
                   'publicNetworkAccess', CASE id WHEN 'scope-1/open' THEN 'Enabled' ELSE 'Disabled' END, \
                   'backup', '{\"backupRetentionDays\": 7}'::jsonb)) WHERE id IN ('scope-1/open', 'scope-1/closed'); \
                 INSERT INTO ontology_topology_bitemporal (source_ref, target_ref, relation_type, unless_inhibitors, recorded_at) \
                   SELECT from_id, to_id, link_type, '[\"public_network_disabled\", \"geo_backup_enabled\"]', now() FROM ontology_link; \
                 CREATE TABLE azure_telemetry_series (resource_id text, resource_type text, metric_or_change_concept text, \
                   valid_at timestamptz, ingested_at timestamptz DEFAULT now(), value float8, status_tag text, \
                   subscription_id text, change_digest text); \
                 INSERT INTO azure_telemetry_series (resource_id, resource_type, metric_or_change_concept, valid_at, value, status_tag) VALUES \
                   ('scope-1/open', 'postgresql-server', 'cpu_percent', now(), 20, 'ok'), \
                   ('scope-1/open', 'postgresql-server', 'activity_write', now(), 1, 'ok')",
            )
            .await;
        let nodes = ["open", "closed", "app-a", "app-b"].map(|name| format!("scope-1/{name}")).into();
        let mut edges = [("app-a", "open"), ("app-b", "closed")].map(|(from, to)| {
            json!({ "from_id": format!("scope-1/{from}"), "to_id": format!("scope-1/{to}"), "link_type": "depends_on" })
        });
        let found = enrich_multihop_graph_with_empirical_evidence(&graph.db, &nodes, &mut edges).await;
        graph.remove().await;

        let state = |edge: &Value, place: usize| {
            found.observed_inhibitor_states[edge["unless_inhibitors"][place].as_str().expect("guard")].clone()
        };
        assert_eq!([state(&edges[0], 0), state(&edges[1], 0)], [json!(false), json!(true)]);
        // Seven days of backups do not tell whether a copy exists in another region.
        assert_eq!(state(&edges[1], 1), Value::Null);
        assert_eq!(found.node_telemetry["open"], json!(0.2));
    }
}
