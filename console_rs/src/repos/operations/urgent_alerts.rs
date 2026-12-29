//! Critical open alerts for the work list of the dashboard. Reads only.
//!
//! Left out are alerts whose resource Azure reported as deleted, which the alert screen lists apart,
//! and alerts of an incident that is still open, because the incident stands for them.

use super::deleted_resource_alerts::read_deleted_alerts;
use super::observability_closed_loop::incidents_by_alert;
use super::part2_derive_package_from_code_con::operational_alert_item;
use super::*;

const LISTED: usize = 1000;

pub async fn fetch_urgent_alerts(db: &DbHandle) -> Value {
    let sql = format!(
        "SELECT key, value::text, to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' \
           AND lower(COALESCE(NULLIF(value->>'state', ''), 'open')) = 'open' \
           AND lower(value->>'severity') = 'critical' \
         ORDER BY updated_at DESC, key LIMIT {}",
        LISTED + 1
    );
    let (rows, deleted, incidents) =
        tokio::join!(db.query_single_readonly(&sql), read_deleted_alerts(db), incidents_by_alert(db));
    let Ok(rows) = rows else {
        return json!({ "measurement_status": "not-measured", "reason": "postgres_unreachable", "alerts": [] });
    };
    let gone: std::collections::HashSet<&str> = deleted
        .iter()
        .flat_map(|found| found.closable.iter().chain(&found.security))
        .filter_map(|alert| alert["alert_id"].as_str())
        .collect();
    let mut alerts: Vec<Value> = rows
        .rows
        .iter()
        .take(LISTED)
        .map(|row| operational_alert_item(&cell_str(row, 0), &parse_json_cell(row, 1), "open", &cell_str(row, 2)))
        .filter(|alert| {
            let id = alert["alert_id"].as_str().unwrap_or_default();
            !gone.contains(id) && !incidents.get(id).is_some_and(|(_, is_open)| *is_open)
        })
        .collect();
    readable_refs::name_azure_policies(db, &mut alerts).await;
    json!({
        "measurement_status": "measured",
        "alerts": alerts,
        // More critical alerts are open than this list was read from.
        "more": rows.rows.len() > LISTED,
        // Null when the inventory cannot tell which resources are gone; then nothing was left out for it.
        "deleted": deleted.as_ref().ok().map(|found| json!({
            "closable": found.closable.len(),
            "security": found.security.len(),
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
    async fn only_critical_open_alerts_of_existing_resources_are_listed() {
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
            ("done", "critical", "acknowledged", "here"),
            ("gone", "critical", "open", "gone"),
        ] {
            sql.push_str(&format!(
                "INSERT INTO state_kv VALUES ('runtime:operational-alert:{id}', '{{\"category\": \"fdai.mon.al-14\", \"severity\": \"{severity}\", \"state\": \"{state}\", \"resource\": \"{SCOPE}/{target}\"}}');"
            ));
        }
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

        assert_eq!(ids(&fresh), ["a", "b"]);
        assert_eq!(fresh["deleted"], json!({ "closable": 0, "security": 1 }));
        assert_eq!(fresh["more"], false);
        assert_eq!(ids(&stale), ["a", "b", "gone"], "an old inventory leaves nothing out");
        assert_eq!(stale["deleted"], Value::Null);
    }
}
