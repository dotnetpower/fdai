// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What the dashboard lists besides incidents: findings and signs.
//!
//! A finding is a violated rule or a vulnerability without evidence of harm. A sign is an alert
//! whose effect nobody confirmed. Neither is an incident until evidence or a person says so.

use super::incident_facts::incident_facts;
use super::{cell_i64, cell_str, resource_icon_for, severity_label_ko};
use serde_json::{json, Value};

const MAX_FINDING_ROWS: usize = 8;
const MAX_SIGN_ROWS_PER_CLASS: usize = 4;

/// Alert kind of a stored alert record. Older records name it `alert_kind`.
const ALERT_KIND_SQL: &str =
    "lower(COALESCE(NULLIF(value->>'category', ''), value->>'alert_kind', ''))";

/// Class of an open alert. Alerts that open an incident by themselves, and alerts that repeat a
/// finding or a notice, are no signs.
const SIGN_CLASS_CASES: &str = "\
    WHEN kind IN ('service_health_outage', 'resource_health_outage', 'defender_security_alert', \
      'honeytoken_touched', 'attack_stage_chain') THEN 'incident' \
    WHEN kind IN ('cloud_security_posture_drift', 'defender_cve_confirmed', \
      'forseti_opa_violation', 'nsg_risky_port', 'fdai.mon.ex-11', 'fdai.mon.pq-03', \
      'fdai.mon.activity_log_coverage_gap') THEN 'finding' \
    WHEN kind IN ('service_health_advisory', 'hot_calibration_drift', 'fdai_installation_acts', 'fdai_installation_changes', \
      'fdai_installation_roles', 'fdai_installation_update') THEN 'notice' \
    WHEN kind LIKE 'fdai.mon.%' OR kind LIKE '%security%' OR kind IN ('activity_threat_hit', \
      'unauthorized_change', 'shield_attack_path', 'access_denied', 'fdai_installation_downgrade', 'fdai_other_installation', 'fdai_missed_alerts') THEN 'security_sign' \
    ELSE 'anomaly'";

/// Predicate for a stored alert about security that repeats no finding. Capacity and health alerts
/// are left out.
pub(crate) fn security_alert_sql() -> String {
    // fdai-ignore: fdai.rust.sql-format-string reason=only constants of this module are inserted
    format!(
        "(SELECT CASE {SIGN_CLASS_CASES} END = 'security_sign' \
           OR kind IN ('defender_security_alert', 'honeytoken_touched', 'attack_stage_chain') \
         FROM (SELECT {ALERT_KIND_SQL} AS kind) k)"
    )
}

const SEVERITY_ORDER_SQL: &str = "CASE lower(severity) WHEN 'critical' THEN 0 WHEN 'high' THEN 1 \
     WHEN 'medium' THEN 2 ELSE 3 END";

/// A violated rule that lets an attacker in: a known CVE, too much privilege, or public exposure.
/// Other violated rules, such as a missing diagnostic setting, are no vulnerabilities.
pub(crate) const VULNERABLE_SQL: &str = "(rule_id LIKE 'defender.cve.%' \
     OR rule_id ~ '(role-assignment|wildcard|public|exposed|inbound|private-cluster|anonymous)' \
     OR COALESCE(details->'cve_ids', '[]'::jsonb) NOT IN ('[]'::jsonb, 'null'::jsonb))";

/// Open findings, one row per rule. The last two columns count every open finding and every open
/// vulnerability. `scope_sql` is empty or starts with `AND`.
pub(super) fn findings_sql(scope_sql: &str) -> String {
    // fdai-ignore: fdai.rust.sql-format-string reason=scope_sql is a predicate built from quoted literals
    format!(
        "SELECT rule_id, severity, per_rule, vulnerable::text, observation, resource_ref, \
                to_char(detected_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                rated::text, total, vulnerabilities \
         FROM (SELECT f.*, count(*) OVER (PARTITION BY rule_id) AS per_rule, \
                      count(*) OVER () AS total, \
                      count(*) FILTER (WHERE vulnerable) OVER () AS vulnerabilities, \
                      row_number() OVER (PARTITION BY rule_id \
                        ORDER BY {SEVERITY_ORDER_SQL}, detected_at DESC, resource_ref) AS rn \
               FROM (SELECT rule_id, severity, resource_ref, detected_at, \
                            COALESCE(details->>'observation', '') AS observation, \
                            COALESCE(details->>'severity_rated', 'true') <> 'false' AS rated, \
                            {VULNERABLE_SQL} AS vulnerable \
                     FROM ontology_finding WHERE state = 'open' {scope_sql}) f) r \
         WHERE rn = 1 \
         ORDER BY {SEVERITY_ORDER_SQL}, vulnerable DESC, per_rule DESC, rule_id LIMIT {MAX_FINDING_ROWS}"
    )
}

/// Open alerts that are signs, one row per kind and title. The last column counts the open alerts
/// of the class. `scope_sql` is empty or starts with `AND`.
pub(super) fn signs_sql(scope_sql: &str) -> String {
    // fdai-ignore: fdai.rust.sql-format-string reason=scope_sql is a predicate built from quoted literals
    format!(
        "SELECT class, alert_id, kind, severity, title, observation, resource, detected_at, \
                same, class_total \
         FROM (SELECT g.*, row_number() OVER (PARTITION BY class \
                        ORDER BY {SEVERITY_ORDER_SQL}, detected_at DESC, alert_id) AS class_rn \
               FROM (SELECT c.*, count(*) OVER (PARTITION BY class) AS class_total, \
                            count(*) OVER (PARTITION BY class, kind, title) AS same, \
                            row_number() OVER (PARTITION BY class, kind, title \
                              ORDER BY detected_at DESC, alert_id) AS rn \
                     FROM (SELECT a.*, CASE {SIGN_CLASS_CASES} END AS class \
                           FROM (SELECT replace(key, 'runtime:operational-alert:', '') AS alert_id, \
                                        {ALERT_KIND_SQL} AS kind, \
                                        lower(COALESCE(value->>'severity', '')) AS severity, \
                                        COALESCE(NULLIF(value->>'vector', ''), value->>'title', '') AS title, \
                                        COALESCE(value->>'observation', '') AS observation, \
                                        COALESCE(NULLIF(value->>'resource', ''), value->>'resource_ref', '') AS resource, \
                                        COALESCE(value->>'detected_at', '') AS detected_at \
                                 FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' \
                                   AND lower(COALESCE(NULLIF(value->>'state', ''), 'open')) = 'open' \
                                   {scope_sql}) a) c \
                     WHERE class IN ('security_sign', 'anomaly')) g \
               WHERE rn = 1) r \
         WHERE class_rn <= {MAX_SIGN_ROWS_PER_CLASS} ORDER BY class DESC, class_rn"
    )
}

/// Rows of the dashboard list, and the complete counts next to them.
#[derive(Default)]
pub(super) struct ObservationRows {
    pub rows: Vec<Value>,
    pub counts: Vec<(&'static str, i64)>,
}

pub(super) fn finding_rows(cells: &[Vec<Option<String>>]) -> ObservationRows {
    let first = cells.first().map(Vec::as_slice).unwrap_or(&[]);
    let counts = vec![
        ("open_findings", cell_i64(first, 8).unwrap_or(0)),
        ("open_vulnerabilities", cell_i64(first, 9).unwrap_or(0)),
    ];
    let rows = cells
        .iter()
        .map(|row| {
            let (rule_id, severity) = (cell_str(row, 0), cell_str(row, 1));
            let affected = cell_i64(row, 2).unwrap_or(1);
            let vulnerable = cell_str(row, 3) == "true";
            let target_ref = cell_str(row, 5);
            let name = target_ref.trim_end_matches('/').rsplit('/').next().unwrap_or("");
            let rating =
                if cell_str(row, 7) == "false" { "미분류" } else { severity_label_ko(&severity) };
            let kind = if vulnerable { "취약점" } else { "기준 미준수" };
            let mut finding = json!({
                "observation_class": "finding",
                "is_vulnerability": vulnerable,
                "id": rule_id,
                "target": name,
                "raw_severity": severity,
                "raw_status": "open",
                "category": if vulnerable { "발견 사항 · 취약점" } else { "발견 사항" },
                "status": kind,
                "badge_label": format!("{kind} · {rating}"),
                "tone": "human",
                "observed_at": cell_str(row, 6),
                "deep_link_panel": "rules",
                "deep_link_item": rule_id,
            });
            if let Some(fields) = finding.as_object_mut() {
                fields.extend(incident_facts(&json!({
                    "title": cell_str(row, 4),
                    "rule_id": rule_id,
                    "target_ref": target_ref,
                    "affected_resource_count": affected,
                })));
            }
            finding
        })
        .collect();
    ObservationRows { rows, counts }
}

pub(super) fn sign_rows(cells: &[Vec<Option<String>>]) -> ObservationRows {
    let total = |class: &str| {
        cells
            .iter()
            .find(|row| cell_str(row, 0) == class)
            .and_then(|row| cell_i64(row, 9))
            .unwrap_or(0)
    };
    let counts = vec![
        ("open_security_signs", total("security_sign")),
        ("open_anomalies", total("anomaly")),
    ];
    let rows = cells
        .iter()
        .map(|row| {
            let class = cell_str(row, 0);
            let is_security = class == "security_sign";
            let alert_id = cell_str(row, 1);
            let resource = cell_str(row, 6);
            let name = resource.trim_end_matches('/').rsplit('/').next().unwrap_or("");
            json!({
                "observation_class": class,
                "id": alert_id,
                "target": name,
                "target_ref": resource,
                "same_kind_count": cell_i64(row, 8).unwrap_or(1),
                "raw_severity": cell_str(row, 3),
                "raw_status": "open",
                "alert": {
                    "alert_id": alert_id,
                    "category": cell_str(row, 2),
                    "title": cell_str(row, 4),
                    "observation": cell_str(row, 5),
                    "resource": resource,
                },
                "category": if is_security { "보안 의심 징후" } else { "이상 징후" },
                "status": "확인 필요",
                "badge_label": if is_security { "의심 징후 · 확인 필요" } else { "이상 징후 · 확인 필요" },
                "tone": if is_security { "sec" } else { "sre" },
                "icon": resource_icon_for("", &resource, "Resource"),
                "observed_at": cell_str(row, 7),
                "deep_link_panel": "alert-quality",
                "deep_link_item": alert_id,
            })
        })
        .collect();
    ObservationRows { rows, counts }
}

/// Order of the list: what is open comes before what is over, and an incident before a sign.
pub(super) fn rank(row: &Value) -> u8 {
    let text = |key: &str| row.get(key).and_then(Value::as_str).unwrap_or("");
    match (text("observation_class"), text("raw_status").to_ascii_lowercase().as_str()) {
        ("incident", "resolved" | "closed") => 5,
        ("incident", _) => 0,
        ("security_sign", _) => 1,
        ("anomaly", _) => 2,
        ("finding", _) => 3,
        _ => 4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(cells: &[&str]) -> Vec<Option<String>> {
        cells.iter().map(|cell| Some((*cell).to_string())).collect()
    }

    #[test]
    fn a_violated_rule_is_a_finding_and_never_an_incident() {
        let at = "2026-12-20T00:00:00Z";
        let found = finding_rows(&[
            row(&["defender.cve.cve-1", "critical", "3", "true", "CVE", "scope-a/vm-1", at, "true", "90", "30"]),
            row(&["azure-policy.x", "medium", "1", "false", "Policy", "scope-a/db", at, "false", "90", "30"]),
        ]);
        assert_eq!(found.counts, [("open_findings", 90), ("open_vulnerabilities", 30)]);
        assert_eq!(found.rows[0]["badge_label"], "취약점 · 긴급");
        assert_eq!(found.rows[0]["affected_resource"], "vm-1");
        // Azure Policy gives no severity, so an unrated rule must not look rated.
        assert_eq!(found.rows[1]["badge_label"], "기준 미준수 · 미분류");
        assert!(found.rows.iter().all(|row| row["deep_link_panel"] == "rules"));
    }

    #[test]
    fn open_incidents_come_first_and_closed_ones_last() {
        let ranked = |class: &str, status: &str| {
            rank(&json!({"observation_class": class, "raw_status": status}))
        };
        let order = [
            ranked("incident", "open"),
            ranked("security_sign", "open"),
            ranked("anomaly", "open"),
            ranked("finding", "open"),
            ranked("", ""),
            ranked("incident", "Resolved"),
        ];
        assert!(order.is_sorted() && order[0] < order[5]);
    }

    #[test]
    fn empty_results_count_as_zero() {
        assert_eq!(sign_rows(&[]).counts, [("open_security_signs", 0), ("open_anomalies", 0)]);
        assert!(finding_rows(&[]).rows.is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn rows_and_counts_come_from_open_records_only() {
        let graph = crate::repos::test_graph::TestGraph::create("observed", &[], &[]).await;
        graph
            .run(
                "ALTER TABLE ontology_finding ADD COLUMN details jsonb; \
                 CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
                 INSERT INTO ontology_finding (rule_id, resource_ref, severity, state, detected_at, details) VALUES \
                   ('storage.tls', 'scope-a/st-1', 'high', 'open', now(), '{}'), \
                   ('storage.tls', 'scope-a/st-2', 'high', 'open', now(), '{}'), \
                   ('storage.public-access.deny', 'scope-a/st-1', 'high', 'open', now(), '{\"cve_ids\": null}'), \
                   ('azure-policy.x', 'scope-a/db', 'medium', 'open', now(), '{\"severity_rated\": false}'), \
                   ('storage.old', 'scope-a/st-1', 'critical', 'resolved', now(), '{}'); \
                 INSERT INTO state_kv SELECT 'runtime:operational-alert:' || id, jsonb_build_object( \
                   'category', kind, 'state', state, 'vector', 'T', 'severity', 'high', 'resource', 'scope-a/vm-1') \
                   FROM (VALUES ('a1', 'fdai.mon.al-14', 'open'), ('a2', 'fdai.mon.al-14', 'open'), \
                     ('a3', 'metric_stress_critical', 'open'), ('a4', 'honeytoken_touched', 'open'), \
                     ('a5', 'cloud_security_posture_drift', 'open'), ('a6', 'activity_threat_hit', 'resolved')) \
                     AS alerts(id, kind, state)",
            )
            .await;
        let read = |sql: String| {
            let db = &graph.db;
            async move { db.query_single_readonly(&sql).await.map(|result| result.rows) }
        };
        let findings = read(findings_sql("")).await;
        let signs = read(signs_sql("")).await;
        graph.remove().await;

        let findings = finding_rows(&findings.expect("findings"));
        assert_eq!(findings.counts, [("open_findings", 4), ("open_vulnerabilities", 1)]);
        let badges: Vec<_> = findings.rows.iter().map(|row| row["badge_label"].clone()).collect();
        assert_eq!(badges, ["취약점 · 높음", "기준 미준수 · 높음", "기준 미준수 · 미분류"]);
        assert_eq!(findings.rows[1]["affected_count"], 2);

        // Evidence of harm is an incident, and a repeated finding is a finding: neither is a sign.
        let signs = sign_rows(&signs.expect("signs"));
        assert_eq!(signs.counts, [("open_security_signs", 2), ("open_anomalies", 1)]);
        assert_eq!(signs.rows.len(), 2);
        assert_eq!(signs.rows[0]["observation_class"], "security_sign");
        assert_eq!(signs.rows[0]["same_kind_count"], 2);
    }
}
