//! SRP Submodule `repos::chat::empirical_causal_enrichment`:
//! Enriches 3-hop `ontology_link` graphs with live bitemporal `unless_inhibitors`,
//! verified `causal_edge_evidence` (`granger_r2_gain`, `evidence_grade`), and
//! recent `azure_telemetry_series` node measurements (`node_telemetry`) so
//! `chat_ontology_cognitive_bridge` performs grounded empirical causal inference.

use super::{cell_str, pg_quote_literal, BTreeSet, DbHandle};
use serde_json::{json, Map, Value};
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

/// Directional, domain-aware stress normalization in `[0.0, 1.0]` avoiding `x/(1+x)` saturation.
#[must_use]
pub fn normalize_telemetry_value_unit(concept: &str, raw: f64) -> f64 {
    if !raw.is_finite() {
        return 0.0;
    }
    let low = concept.trim().to_ascii_lowercase();
    if low.contains("availability") {
        let avail_pct = if (0.0..=1.0).contains(&raw) {
            raw * 100.0
        } else {
            raw.clamp(0.0, 100.0)
        };
        return ((100.0 - avail_pct) / 100.0).clamp(0.0, 1.0);
    }
    if low.contains("available_memory") || low.contains("available memory") {
        let gib = raw.max(0.0) / (1024.0 * 1024.0 * 1024.0);
        return (1.0 / (1.0 + gib)).clamp(0.0, 1.0);
    }
    if low.contains("percent")
        || low.contains("cpu")
        || low.contains("dtu")
        || low.contains("ruconsumption")
        || low.contains("memory")
    {
        return if raw >= 0.0 && raw <= 1.0 && !low.contains("percent") {
            raw
        } else {
            (raw / 100.0).clamp(0.0, 1.0)
        };
    }
    if low.contains("error_rate") {
        return raw.clamp(0.0, 1.0);
    }
    if low.contains("latency") || low.contains("responsetime") {
        let ms = raw.max(0.0);
        return (ms / (ms + 1000.0)).clamp(0.0, 1.0);
    }
    if low.contains("http5xx")
        || low.contains("failed")
        || low.contains("errors")
        || low.contains("degraded")
        || low.contains("anomaly")
    {
        let c = raw.max(0.0);
        return ((1.0 + c).ln() / (1.0 + 150.0_f64).ln()).clamp(0.0, 1.0);
    }
    if (0.0..=1.0).contains(&raw) {
        return raw;
    }
    ((1.0 + raw.abs()).log10() / 6.0).clamp(0.0, 1.0)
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

fn merge_guard_flag(map: &mut BTreeMap<String, Option<bool>>, key: &str, state: Option<bool>) {
    map.entry(key.to_string())
        .and_modify(|cur| {
            if *cur == Some(false) || state == Some(false) {
                *cur = Some(false);
            } else if state == Some(true) {
                *cur = Some(true);
            }
        })
        .or_insert(state);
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
        "SELECT COALESCE(properties::text, '{{}}') FROM ontology_resource WHERE id IN ({in_clause}) LIMIT 48"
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
        if let Some(obj) = edge.as_object_mut() {
            let weighed = bitemp_map.get(&(cause, effect)).or_else(|| bitemp_map.get(&(from_id, to_id)));
            if let Some((w, inh)) = weighed {
                obj.insert(String::from("causal_weight"), json!(w));
                if !inh.is_empty() {
                    obj.insert(String::from("unless_inhibitors"), json!(inh));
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
            if let Ok(raw_val) = cell_str(r, 2).parse::<f64>() {
                if raw_val.is_finite() {
                    let lbl = short_label(&rid);
                    if !lbl.is_empty() {
                        let norm = normalize_telemetry_value_unit(&concept, raw_val);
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

    // 4. Live observed `unless_inhibitors` states from subgraph resource JSON properties
    let mut guard_states: BTreeMap<String, Option<bool>> = BTreeMap::new();
    if let Ok(qr) = prop_res {
        for r in &qr.rows {
            if let Ok(v) = serde_json::from_str::<Value>(&cell_str(r, 0)) {
                let inner = v.get("properties").unwrap_or(&v);
                if let Some(pna) = inner.get("publicNetworkAccess").and_then(Value::as_str) {
                    merge_guard_flag(
                        &mut guard_states,
                        "zero_trust_nsg_guard",
                        Some(pna.eq_ignore_ascii_case("Disabled")),
                    );
                }
                if let Some(pools) = inner.get("agentPoolProfiles").and_then(Value::as_array) {
                    let auto = pools
                        .iter()
                        .any(|p| p.get("enableAutoScaling").and_then(Value::as_bool) == Some(true));
                    merge_guard_flag(&mut guard_states, "autoscale_enabled", Some(auto));
                }
                if let Some(ha) = inner
                    .pointer("/highAvailability/mode")
                    .and_then(Value::as_str)
                {
                    merge_guard_flag(
                        &mut guard_states,
                        "zone_redundant",
                        Some(!ha.eq_ignore_ascii_case("Disabled") && !ha.is_empty()),
                    );
                }
                if let Some(days) = inner
                    .pointer("/backup/backupRetentionDays")
                    .and_then(Value::as_u64)
                {
                    merge_guard_flag(&mut guard_states, "geo_backup_enabled", Some(days >= 7));
                }
            }
        }
    }
    for (k, st) in guard_states {
        out.observed_inhibitor_states.insert(
            k,
            match st {
                Some(b) => json!(b),
                None => Value::Null,
            },
        );
    }

    // 5. Live Postgres HOT domain calibration Brier EMA + open preventive guard gaps + alerts + unauthorized changes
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

    #[test]
    fn normalize_telemetry_value_handles_directional_stress_without_saturation() {
        assert!((normalize_telemetry_value_unit("Percentage CPU", 82.0) - 0.82).abs() < 1e-6);
        assert!((normalize_telemetry_value_unit("log_error_rate", 0.35) - 0.35).abs() < 1e-6);
        let healthy_8gb = normalize_telemetry_value_unit(
            "Available Memory Bytes",
            8.0 * 1024.0 * 1024.0 * 1024.0,
        );
        assert!(
            healthy_8gb < 0.15,
            "8 GiB free RAM must not saturate to ~1.0: {healthy_8gb}"
        );
        let unbounded = normalize_telemetry_value_unit("active_connections", 99.0);
        assert!((0.0..=1.0).contains(&unbounded) && unbounded < 0.80);
        assert_eq!(normalize_telemetry_value_unit("cpu", f64::NAN), 0.0);
    }
}
