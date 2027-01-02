// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What PagerDuty, ServiceNow and Azure Monitor say about the alerts that Core told them
//! (`operational_alert_dispatcher/alert_desks.rs` writes these rows).

use super::*;
use fdai_adapter_postgres::pg_quote_literal;
use std::collections::HashMap;

const ROW: &str = "runtime:alert-desk:";
const PLACE: &str = "runtime:alert-desk-state:";
pub(crate) const PLACES: [&str; 3] = ["pagerduty", "servicenow", "azure"];

/// The last round of Core for each place, and how many alerts are going there now.
pub(crate) async fn places(db: &DbHandle) -> Result<HashMap<String, Value>, String> {
    let sql = format!(
        "SELECT substr(key, {}), (value || jsonb_build_object('going', (SELECT count(*) FROM state_kv own \
           WHERE starts_with(own.key, '{ROW}' || substr(state_kv.key, {}) || ':') AND own.value->>'stage' IN ('open', 'acknowledged'))))::text \
         FROM state_kv WHERE starts_with(key, '{PLACE}')",
        PLACE.len() + 1,
        PLACE.len() + 1,
    );
    let found = db.query_single_readonly(&sql).await?;
    Ok(found.rows.iter().map(|row| (cell_str(row, 0), parse_json_cell(row, 1))).collect())
}

/// A connection that was changed is good until Core says otherwise. One that was ended starts afresh later.
pub(crate) async fn changed(db: &DbHandle, place: &str, ended: bool) -> Result<(), String> {
    let key = pg_quote_literal(&format!("{PLACE}{place}"));
    let sql = if ended {
        format!("DELETE FROM state_kv WHERE key = {key}")
    } else {
        format!("UPDATE state_kv SET value = value - 'problem' - 'status' - 'principal' - 'scope' WHERE key = {key}")
    };
    db.change_shared_chat_state(&sql).await.map(|_| ())
}

/// Adds to each alert where else people handle it.
pub(crate) async fn attach(db: &DbHandle, alerts: &mut [Value]) {
    let keys: Vec<String> = alerts
        .iter()
        .filter_map(|alert| alert["alert_id"].as_str())
        .flat_map(|id| PLACES.map(|place| pg_quote_literal(&format!("{ROW}{place}:{id}"))))
        .collect();
    if keys.is_empty() {
        return;
    }
    let sql = format!("SELECT key, value::text FROM state_kv WHERE key IN ({})", keys.join(", "));
    let Ok(found) = db.query_single_readonly(&sql).await else { return };
    let rows: HashMap<String, Value> = found.rows.iter().map(|row| (cell_str(row, 0), parse_json_cell(row, 1))).collect();
    if rows.is_empty() {
        return;
    }
    for alert in alerts {
        let id = alert["alert_id"].as_str().unwrap_or_default().to_string();
        let places: Vec<Value> = PLACES.iter().filter_map(|place| Some(shown(place, rows.get(&format!("{ROW}{place}:{id}"))?))).collect();
        if !places.is_empty() {
            alert["desks"] = json!(places);
        }
    }
}

fn shown(place: &str, row: &Value) -> Value {
    json!({
        "place": place, "state": row["outside"], "who": row["who"], "note": row["note"], "number": row["number"],
        "link": row["link"].as_str().filter(|link| link.starts_with("https://")),
        "problem": row["problem"], "told_at": row["told_at"],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repos::test_graph::TestGraph;

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn an_alert_shows_its_record_at_the_other_places() {
        let graph = TestGraph::create("alert_desks", &[], &[]).await;
        graph.run(
            "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb NOT NULL, updated_at timestamptz NOT NULL DEFAULT now()); \
             INSERT INTO state_kv (key, value) VALUES \
             ('runtime:alert-desk:servicenow:a', '{\"stage\":\"acknowledged\",\"outside\":\"acknowledged\",\"number\":\"INC1\",\"link\":\"https://x.example.com\"}'), \
             ('runtime:alert-desk:azure:a', '{\"stage\":\"resolved\",\"outside\":\"resolved\",\"link\":\"javascript:x\"}'), \
             ('runtime:alert-desk-state:servicenow', '{\"since\":1,\"problem\":\"desk_busy\"}')",
        ).await;
        let mut alerts = vec![json!({"alert_id": "a"}), json!({"alert_id": "b"}), json!({"finding": true})];
        attach(&graph.db, &mut alerts).await;
        assert_eq!(alerts[0]["desks"][0]["number"], "INC1");
        assert_eq!((&alerts[0]["desks"][1]["place"], &alerts[0]["desks"][1]["link"]), (&json!("azure"), &Value::Null));
        assert!(alerts[1].get("desks").is_none());

        let found = places(&graph.db).await.expect("places");
        assert_eq!((&found["servicenow"]["going"], &found["servicenow"]["problem"]), (&json!(1), &json!("desk_busy")));
        changed(&graph.writable(), "servicenow", false).await.expect("changed");
        let found = places(&graph.db).await.expect("places");
        assert_eq!((found["servicenow"].get("problem"), &found["servicenow"]["since"]), (None, &json!(1)));
        changed(&graph.writable(), "servicenow", true).await.expect("ended");
        assert!(places(&graph.db).await.expect("places").is_empty());
        graph.remove().await;
    }
}
