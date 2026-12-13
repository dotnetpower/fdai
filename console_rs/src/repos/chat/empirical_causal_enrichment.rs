//! SRP Submodule `repos::chat::empirical_causal_enrichment`:
//! Enriches 3-hop `ontology_link` graphs with live bitemporal `unless_inhibitors`,
//! verified `causal_edge_evidence` (`granger_r2_gain`, `evidence_grade`), and
//! recent `azure_telemetry_series` node measurements (`node_telemetry`) so
//! `chat_ontology_cognitive_bridge` performs grounded empirical causal inference.

use super::{cell_str, pg_quote_literal, BTreeSet, DbHandle};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

#[must_use]
pub fn normalize_telemetry_value_unit(concept: &str, raw: f64) -> f64 {
    if !raw.is_finite() {
        return 0.0;
    }
    let low = concept.to_ascii_lowercase();
    if low.contains("percent") || low.contains("cpu") || low.contains("availability") {
        (raw / 100.0).clamp(0.0, 1.0)
    } else if raw >= 0.0 && raw <= 1.0 {
        raw
    } else {
        (raw.abs() / (1.0 + raw.abs())).clamp(0.0, 1.0)
    }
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
/// + `evidence_grade`, and returns a `node_telemetry` map keyed by short node label.
pub(super) async fn enrich_multihop_graph_with_empirical_evidence(
    db: &DbHandle,
    nodes: &BTreeSet<String>,
    edges: &mut [Value],
) -> Map<String, Value> {
    let mut node_telemetry = Map::new();
    if !db.is_configured() || nodes.is_empty() {
        return node_telemetry;
    }

    let node_list: Vec<String> = nodes.iter().take(48).cloned().collect();
    let quoted_nodes: Vec<String> = node_list.iter().map(|n| pg_quote_literal(n)).collect();
    let in_clause = quoted_nodes.join(", ");

    // 1. Live bitemporal weights & unless_inhibitors for edges in this subgraph
    let bitemp_sql = format!(
        "SELECT source_ref, target_ref, weight, COALESCE(unless_inhibitors::text, '[]') \
         FROM ontology_topology_bitemporal \
         WHERE valid_to IS NULL \
           AND (source_ref IN ({in_clause}) OR target_ref IN ({in_clause})) \
         ORDER BY recorded_at DESC LIMIT 64"
    );
    let mut bitemp_map: BTreeMap<(String, String), (f64, Vec<String>)> = BTreeMap::new();
    if let Ok(qr) = db.query_single_readonly(&bitemp_sql).await {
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

    // 2. Live empirical causal_edge_evidence (Granger R2 gain + verified evidence grade)
    let causal_sql = "SELECT cause_concept, effect_concept, evidence_grade, granger_r2_gain, \
                             optimal_lag_seconds, confounder_controlled \
                      FROM causal_edge_evidence \
                      WHERE evidence_grade IN ('temporal_granger_supported', 'quasi_experimental', 'interventional_verified') \
                      ORDER BY granger_r2_gain DESC LIMIT 64";
    let mut causal_map: BTreeMap<(String, String), (String, f64, i64, bool)> = BTreeMap::new();
    if let Ok(qr) = db.query_single_readonly(causal_sql).await {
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

    for edge in edges.iter_mut() {
        let from_id = edge.get("from_id").and_then(Value::as_str).unwrap_or("").to_string();
        let to_id = edge.get("to_id").and_then(Value::as_str).unwrap_or("").to_string();
        if let Some(obj) = edge.as_object_mut() {
            if let Some((w, inh)) = bitemp_map.get(&(from_id.clone(), to_id.clone())) {
                obj.insert(String::from("causal_weight"), json!(w));
                if !inh.is_empty() {
                    obj.insert(String::from("unless_inhibitors"), json!(inh));
                }
            }
            let fk = short_label(&from_id).to_ascii_lowercase();
            let tk = short_label(&to_id).to_ascii_lowercase();
            if let Some((grade, r2, lag, conf)) = causal_map.get(&(fk, tk)) {
                obj.insert(String::from("evidence_grade"), json!(grade));
                obj.insert(String::from("granger_r2_gain"), json!(r2));
                obj.insert(String::from("optimal_lag_seconds"), json!(lag));
                obj.insert(String::from("confounder_controlled"), json!(conf));
            }
        }
    }

    // 3. Live latest azure_telemetry_series values per node (last 24h)
    if let Ok(tel_sql) =
        fdai_adapter_postgres::temporal_causal_pg::build_fetch_latest_telemetry_by_resources_sql(
            &node_list,
            1_440,
            128,
        )
    {
        if let Ok(qr) = db.query_single_readonly(&tel_sql).await {
            for r in &qr.rows {
                let rid = cell_str(r, 0);
                let concept = cell_str(r, 1);
                if let Ok(raw_val) = cell_str(r, 2).parse::<f64>() {
                    if raw_val.is_finite() {
                        let lbl = short_label(&rid);
                        if !lbl.is_empty() {
                            let norm = normalize_telemetry_value_unit(&concept, raw_val);
                            node_telemetry.entry(lbl).or_insert_with(|| json!(norm));
                        }
                    }
                }
            }
        }
    }

    node_telemetry
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_telemetry_value_handles_percentages_ratios_and_unbounded_counts() {
        assert!((normalize_telemetry_value_unit("Percentage CPU", 82.0) - 0.82).abs() < 1e-6);
        assert!((normalize_telemetry_value_unit("log_error_rate", 0.35) - 0.35).abs() < 1e-6);
        let unbounded = normalize_telemetry_value_unit("active_connections", 99.0);
        assert!((0.98..=1.0).contains(&unbounded));
        assert_eq!(normalize_telemetry_value_unit("cpu", f64::NAN), 0.0);
    }
}
