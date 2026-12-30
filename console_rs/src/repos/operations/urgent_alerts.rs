// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Open alerts for the work list of the dashboard and for the state of mandatory monitoring: every
//! critical one, and the high ones of a mandatory check. Reads only.
//!
//! An alert about an act or an attack stays in the list when its resource was deleted, because an
//! intruder can delete the machine after using it. It carries `target_deleted` then. Left out are
//! other alerts of deleted resources, which the alert screen lists apart, and alerts of an incident
//! that is still open, because the incident stands for them.

use super::deleted_resource_alerts::{read_deleted_alerts, DeletedAlerts};
use super::observability_closed_loop::incidents_by_alert;
use super::part2_derive_package_from_code_con::operational_alert_item;
use super::*;
use fdai_domain_core::subscription_security_shield::mandatory_monitoring::mandatory_control_ids;

const LISTED: usize = 1000;

/// The mandatory checks that an alert is about. One act that breaks several of them is one alert, and
/// its text names the others, such as `[…; also_controls=pq-02,al-08]`.
pub(crate) fn alert_controls(alert: &Value) -> Vec<String> {
    let observation = alert["observation"].as_str().unwrap_or("");
    let named = observation.rsplit_once("also_controls=").map_or("", |(_, rest)| rest);
    let named = named.split([';', ']']).next().unwrap_or("").split(',').map(|name| format!("fdai.mon.{}", name.trim()));
    let mut all: Vec<String> = Vec::new();
    for control in std::iter::once(alert["category"].as_str().unwrap_or("").to_string()).chain(named) {
        if mandatory_control_ids().contains(&control.as_str()) && !all.contains(&control) {
            all.push(control);
        }
    }
    all
}

fn open_sql(which: &str) -> String {
    format!(
        "SELECT key, value::text, to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' \
           AND lower(COALESCE(NULLIF(value->>'state', ''), 'open')) = 'open' \
           AND {which} \
         ORDER BY updated_at DESC, key LIMIT {}",
        LISTED + 1
    )
}

pub async fn fetch_urgent_alerts(db: &DbHandle) -> Value {
    let critical = open_sql("lower(value->>'severity') = 'critical'");
    let high = open_sql("lower(value->>'severity') = 'high' AND value->>'category' LIKE 'fdai.mon.%'");
    let (critical, high, deleted, incidents) = tokio::join!(
        db.query_single_readonly(&critical),
        db.query_single_readonly(&high),
        read_deleted_alerts(db),
        incidents_by_alert(db)
    );
    let (Ok(critical), Ok(high)) = (critical, high) else {
        return json!({ "measurement_status": "not-measured", "reason": "postgres_unreachable", "alerts": [], "watch_alerts": [] });
    };
    let ids = |alerts: fn(&DeletedAlerts) -> &Vec<Value>| -> std::collections::HashSet<&str> {
        deleted.iter().flat_map(alerts).filter_map(|alert| alert["alert_id"].as_str()).collect()
    };
    let (closable, security) = (ids(|found| &found.closable), ids(|found| &found.security));
    let listed = |rows: &[Vec<Option<String>>]| -> Vec<Value> {
        rows.iter()
            .take(LISTED)
            .map(|row| operational_alert_item(&cell_str(row, 0), &parse_json_cell(row, 1), "open", &cell_str(row, 2)))
            .filter(|alert| {
                let id = alert["alert_id"].as_str().unwrap_or_default();
                !closable.contains(id) && !incidents.get(id).is_some_and(|(_, is_open)| *is_open)
            })
            .map(|mut alert| {
                alert["controls"] = json!(alert_controls(&alert));
                alert["target_deleted"] = json!(alert["alert_id"].as_str().is_some_and(|id| security.contains(id)));
                alert
            })
            .collect()
    };
    let (mut alerts, mut watch_alerts) = (listed(&critical.rows), listed(&high.rows));
    readable_refs::name_azure_policies(db, &mut alerts).await;
    readable_refs::name_azure_policies(db, &mut watch_alerts).await;
    let shown = alerts.iter().chain(&watch_alerts).filter(|alert| alert["target_deleted"] == true).count();
    json!({
        "measurement_status": "measured",
        "alerts": alerts,
        // High alerts of mandatory checks. They are not urgent, but nobody has checked them yet.
        "watch_alerts": watch_alerts,
        // More alerts are open than these lists were read from.
        "more": critical.rows.len() > LISTED || high.rows.len() > LISTED,
        // What the lists above do not hold. Null when the inventory cannot tell which resources are gone.
        "deleted": deleted.as_ref().ok().map(|found| json!({
            "closable": found.closable.len(),
            "security": found.security.len().saturating_sub(shown),
        })),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCOPE: &str = "scope-0123456789abcdef/resource-group/rg/providers/microsoft.web/sites";

    #[tokio::test]
    async fn without_a_database_nothing_is_claimed() {
        let db = DbHandle::from_dsn_opt(None, Default::default());
        let answer = fetch_urgent_alerts(&db).await;
        assert_eq!(answer["measurement_status"], "not-measured");
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn an_unchecked_alert_about_an_act_stays_when_its_resource_is_deleted() {
        let graph = crate::repos::test_graph::TestGraph::create("urgent_alerts", &[], &[]).await;
        let mut sql = format!(
            "DROP TABLE IF EXISTS ontology_resource, state_kv; \
             CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
             CREATE TABLE ontology_resource (id text, object_type text, properties jsonb, updated_at timestamptz DEFAULT now()); \
             INSERT INTO ontology_resource VALUES ('{SCOPE}/here', 'Resource', '{{}}'); \
             INSERT INTO ontology_resource VALUES ('c', 'Change', '{{\"type\": \"arm.resourcechange.delete\", \"target_resource_id\": \"{SCOPE}/gone\"}}');"
        );
        for (id, severity, state, target) in [
            ("a", "critical", "open", "here"),
            ("b", "Critical", "", "never-seen"),
            ("high", "high", "open", "here"),
            ("high-gone", "high", "open", "gone"),
            ("high-done", "High", "resolved", "here"),
            ("done", "critical", "acknowledged", "here"),
            ("gone", "critical", "open", "gone"),
        ] {
            sql.push_str(&format!(
                "INSERT INTO state_kv VALUES ('runtime:operational-alert:{id}', '{{\"category\": \"fdai.mon.al-14\", \"severity\": \"{severity}\", \"state\": \"{state}\", \"resource\": \"{SCOPE}/{target}\"}}');"
            ));
        }
        sql.push_str(&format!(
            "INSERT INTO state_kv VALUES ('runtime:operational-alert:service', '{{\"category\": \"agent_verdict\", \"severity\": \"critical\", \"state\": \"open\", \"resource\": \"{SCOPE}/gone\"}}');"
        ));
        graph.run(&sql).await;
        let db = graph.writable();
        let ids = |answer: &Value| -> Vec<String> {
            let mut ids: Vec<String> = answer["alerts"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|alert| alert["alert_id"].as_str().unwrap_or_default().to_string())
                .collect();
            ids.sort();
            ids
        };
        let fresh = fetch_urgent_alerts(&db).await;
        graph.run("UPDATE ontology_resource SET updated_at = now() - interval '2 days'").await;
        let stale = fetch_urgent_alerts(&db).await;
        graph.remove().await;

        assert_eq!(ids(&fresh), ["a", "b", "gone"], "a service alert of a deleted resource is left out");
        let marked = |list: &str| -> Vec<&str> {
            let all = fresh[list].as_array().into_iter().flatten();
            all.filter(|a| a["target_deleted"] == true).filter_map(|a| a["alert_id"].as_str()).collect()
        };
        assert_eq!((marked("alerts"), marked("watch_alerts")), (vec!["gone"], vec!["high-gone"]));
        assert_eq!(fresh["watch_alerts"].as_array().map(Vec::len), Some(2), "{fresh}");
        assert_eq!(fresh["watch_alerts"][0]["controls"], json!(["fdai.mon.al-14"]));
        assert_eq!(fresh["deleted"], json!({ "closable": 1, "security": 0 }));
        assert_eq!(fresh["more"], false);
        assert_eq!(ids(&stale), ["a", "b", "gone", "service"], "an old inventory leaves nothing out");
        assert_eq!(stale["deleted"], Value::Null);
    }
}
