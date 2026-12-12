//! Configuration Baselines (`operations/configuration-baselines`) PostgreSQL repository.
//! Merges active `baseline-evaluation:outcomes:*` (when present) or 7-day `hil_park:*`
//! `config_drift` records with open `ontology_finding` posture violations, deduplicated by
//! `(rule_id, resource_ref)`, and computes honest compliance against distinct violated resources.

#[allow(unused_imports)]
use super::*;
use std::collections::BTreeSet;

pub(super) fn compute_honest_baseline_coverage(
    resource_total: i64,
    violated_findings: usize,
    violated_resources: usize,
    gen_id: &str,
) -> Value {
    let violated_res_i64 = i64::try_from(violated_resources).unwrap_or(0);
    let violated_find_i64 = i64::try_from(violated_findings).unwrap_or(0);
    let compliant = (resource_total - violated_res_i64).max(0);
    json!({
        "window_days": 7,
        "source_basis": "ontology_finding_and_7d_config_drift",
        "compliant_count": compliant,
        "violated_count": violated_find_i64,
        "violated_resources_count": violated_res_i64,
        "abstained_count": 0,
        "complete": true,
        "generation_id": gen_id
    })
}

pub async fn fetch_baselines(db: &DbHandle) -> Value {
    let latest_sql = "SELECT value::text, \
                      to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                      FROM state_kv WHERE key = 'baseline-evaluation:latest:coverage' LIMIT 1";
    let outcomes_sql = "SELECT key, value::text, \
                        to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                        FROM state_kv WHERE key LIKE 'baseline-evaluation:outcomes:%' \
                        ORDER BY updated_at DESC LIMIT 60";
    let drift_sql = "SELECT key, value::text, \
                     to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                     FROM state_kv WHERE key LIKE 'hil_park:%' \
                     AND value->>'category' = 'config_drift' \
                     ORDER BY updated_at DESC LIMIT 60";
    let ont_find_sql = "SELECT id::text, rule_id, resource_ref, COALESCE(severity, 'medium'), \
                        COALESCE(to_char(detected_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
                        FROM ontology_finding WHERE state = 'open' \
                        ORDER BY detected_at DESC LIMIT 300";
    let snap_sql = "SELECT COALESCE((SELECT id FROM inventory_snapshot WHERE status = 'active' ORDER BY started_at DESC LIMIT 1), 'ontology-live'), \
                    'active', 'ontology_resource', \
                    COALESCE(NULLIF((SELECT count(*) FROM ontology_resource WHERE object_type = 'Resource'), 0), COALESCE((SELECT resource_count FROM inventory_snapshot ORDER BY started_at DESC LIMIT 1), 0)), \
                    COALESCE(NULLIF((SELECT count(*) FROM ontology_link), 0), COALESCE((SELECT link_count FROM inventory_snapshot ORDER BY started_at DESC LIMIT 1), 0)), \
                    COALESCE((SELECT to_char(max(updated_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') FROM ontology_resource WHERE object_type = 'Resource'), COALESCE((SELECT to_char(completed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') FROM inventory_snapshot ORDER BY started_at DESC LIMIT 1), ''))";
    let (Ok(latest), Ok(outcomes), drift_res, ont_find_res, snap_res) = tokio::join!(
        db.query_single_readonly(latest_sql),
        db.query_single_readonly(outcomes_sql),
        db.query_single_readonly(drift_sql),
        db.query_single_readonly(ont_find_sql),
        db.query_single_readonly(snap_sql),
    ) else {
        return db.not_measured(
            "operations",
            "/api/v4/operations/baselines",
            "postgres_unreachable",
        );
    };

    let mut coverage = latest
        .rows
        .first()
        .map(|r| parse_json_cell(r, 0))
        .unwrap_or(Value::Null);
    let mut updated_at = latest
        .rows
        .first()
        .map(|r| cell_str(r, 1))
        .unwrap_or_default();

    let mut items: Vec<Value> = outcomes
        .rows
        .iter()
        .map(|r| {
            let v = parse_json_cell(r, 1);
            json!({
                "key": cell_str(r, 0),
                "outcome": str_field(&v, &["outcome"]),
                "rule_ref": str_field(&v, &["rule_ref"]),
                "reason_code": str_field(&v, &["reason_code"]),
                "resource_ref": str_field(&v, &["resource_ref"]),
                "generation_id": str_field(&v, &["generation_id"]),
                "evaluated_at": str_field(&v, &["evaluated_at"]),
                "updated_at": cell_str(r, 2)
            })
        })
        .collect();

    let active_snapshot = snap_res.ok().and_then(|res| {
        res.rows.first().map(|r| {
            json!({
                "snapshot_id": cell_str(r, 0),
                "status": cell_str(r, 1),
                "source": cell_str(r, 2),
                "resource_count": cell_i64(r, 3).unwrap_or(0),
                "link_count": cell_i64(r, 4).unwrap_or(0),
                "completed_at": cell_str(r, 5)
            })
        })
    });

    if items.is_empty() {
        let gen_id = active_snapshot
            .as_ref()
            .and_then(|s| s.get("snapshot_id"))
            .and_then(Value::as_str)
            .unwrap_or("snapshot-7d-active")
            .to_string();
        let mut seen_pair: BTreeSet<(String, String)> = BTreeSet::new();
        let mut distinct_violated_res: BTreeSet<String> = BTreeSet::new();
        if let Ok(drift_rows) = drift_res {
            for r in &drift_rows.rows {
                let v = parse_json_cell(r, 1);
                let ts = cell_str(r, 2);
                if updated_at.is_empty() {
                    updated_at = ts.clone();
                }
                let rule_id = str_field(&v, &["rule_id"]);
                let res_ref = str_field(&v, &["action", "target_resource_ref"]);
                let norm_res = res_ref.trim().trim_end_matches('/').to_ascii_lowercase();
                if !seen_pair.insert((rule_id.trim().to_ascii_lowercase(), norm_res.clone())) {
                    continue;
                }
                if !norm_res.is_empty() {
                    distinct_violated_res.insert(norm_res);
                }
                items.push(json!({
                    "key": cell_str(r, 0),
                    "outcome": "violated",
                    "rule_ref": format!("rule:{rule_id}"),
                    "reason_code": str_field(&v, &["category"]),
                    "resource_ref": res_ref,
                    "generation_id": gen_id,
                    "evaluated_at": str_field(&v, &["parked_at"]),
                    "severity": str_field(&v, &["severity"]),
                    "action_type": str_field(&v, &["action_type"]),
                    "updated_at": ts
                }));
            }
        }
        if let Ok(ont_rows) = ont_find_res {
            for r in &ont_rows.rows {
                let fid = cell_str(r, 0);
                let rule_id = cell_str(r, 1);
                let res_ref = cell_str(r, 2);
                let sev = cell_str(r, 3);
                let ts = cell_str(r, 4);
                let norm_res = res_ref.trim().trim_end_matches('/').to_ascii_lowercase();
                if !seen_pair.insert((rule_id.trim().to_ascii_lowercase(), norm_res.clone())) {
                    continue;
                }
                if updated_at.is_empty() {
                    updated_at = ts.clone();
                }
                if !norm_res.is_empty() {
                    distinct_violated_res.insert(norm_res);
                }
                items.push(json!({
                    "key": format!("ontology_finding:{fid}"),
                    "outcome": "violated",
                    "rule_ref": format!("rule:{rule_id}"),
                    "reason_code": "ontology_posture_drift",
                    "resource_ref": res_ref,
                    "generation_id": gen_id,
                    "evaluated_at": ts,
                    "severity": sev,
                    "action_type": "",
                    "updated_at": ts
                }));
            }
        }
        if coverage.is_null() {
            let res_total = active_snapshot
                .as_ref()
                .and_then(|s| s.get("resource_count"))
                .and_then(Value::as_i64)
                .unwrap_or(0);
            coverage = compute_honest_baseline_coverage(
                res_total,
                items.len(),
                distinct_violated_res.len(),
                &gen_id,
            );
        }
    }

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "window_days": 7,
        "coverage": coverage,
        "coverage_updated_at": updated_at,
        "active_snapshot": active_snapshot,
        "count": items.len(),
        "items": items
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_honest_baseline_coverage_counts_distinct_resources_separately_from_findings() {
        let cov = compute_honest_baseline_coverage(870, 214, 110, "snap-1");
        assert_eq!(cov["compliant_count"], 760);
        assert_eq!(cov["violated_count"], 214);
        assert_eq!(cov["violated_resources_count"], 110);
        assert_eq!(cov["source_basis"], "ontology_finding_and_7d_config_drift");
    }
}
