//! What changed on the resource of an incident in the hour before it began.
//!
//! Core records every change as a `Change` node. A change before an incident is a possible cause and
//! no proof of one, so the case keeps its verdict and shows the change as a candidate.

use super::{cell_str, pg_quote_literal, short_resource_name, DbHandle, Value};
use serde_json::json;
use std::collections::HashMap;

/// How many changes one case shows.
const SHOWN: usize = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ChangeBefore {
    title: String,
    at: String,
    who: String,
    source: String,
}

fn changes_sql(correlation_ids: &[String]) -> String {
    let ids: Vec<String> = correlation_ids.iter().map(|id| pg_quote_literal(id)).collect();
    format!(
        "WITH incident AS (SELECT DISTINCT ON (correlation_id) correlation_id, \
             left(canonical_opened_at, 19)::timestamp AS opened, \
             COALESCE(NULLIF(history->0->'entry'->>'resource_ref', ''), \
               NULLIF(history->0->'entry'->>'target_resource_ref', ''), \
               history->0->'entry'->>'target_ref', '') AS resource \
           FROM operator_incident_projection WHERE correlation_id IN ({}) \
             AND canonical_opened_at ~ '^\\d{{4}}-\\d\\d-\\d\\dT\\d\\d:\\d\\d:\\d\\d' \
           ORDER BY correlation_id, last_seq DESC) \
         SELECT incident.correlation_id, incident.resource, change.properties->>'change_type', \
             left(change.properties->>'occurred_at', 19) || 'Z' AS at, \
             COALESCE(change.properties->>'actor_ref', ''), \
             COALESCE((change.properties->'changed_properties')::text, '[]'), \
             COALESCE(change.properties->>'source', '') \
         FROM incident CROSS JOIN LATERAL (SELECT properties FROM ontology_resource \
             WHERE object_type = 'Change' AND incident.resource <> '' \
               AND properties @> jsonb_build_object('target_ref', incident.resource) \
               AND properties->>'change_kind' LIKE 'arm.%' \
               AND left(properties->>'occurred_at', 19) \
                 BETWEEN to_char(incident.opened - interval '1 hour', 'YYYY-MM-DD\"T\"HH24:MI:SS') \
                 AND to_char(incident.opened, 'YYYY-MM-DD\"T\"HH24:MI:SS') \
             ORDER BY properties->>'occurred_at' DESC LIMIT 40) change \
         ORDER BY incident.correlation_id, at DESC",
        ids.join(", ")
    )
}

/// The Korean word for a change, or `None` when Azure only refreshed what it reports about a resource.
fn what_changed(kind: &str, properties: &[String]) -> Option<&'static str> {
    let reported = |name: &String| {
        name.starts_with("properties.extended.instanceView.") || name == "properties.provisioningState"
    };
    match kind {
        "create" => Some("생성"),
        "delete" => Some("삭제"),
        _ if properties.iter().any(|name| name.contains(".instanceView.powerState.")) => Some("전원 상태 변경"),
        _ if !properties.is_empty() && properties.iter().all(reported) => None,
        _ => Some("설정 변경"),
    }
}

/// The changes before each incident, newest first. A failed lookup shows no candidates.
pub(super) async fn changes_before(
    db: &DbHandle,
    correlation_ids: &[String],
) -> HashMap<String, Vec<ChangeBefore>> {
    let mut found: HashMap<String, Vec<ChangeBefore>> = HashMap::new();
    if correlation_ids.is_empty() {
        return found;
    }
    let Ok(rows) = db.query_single_readonly(&changes_sql(correlation_ids)).await else {
        return found;
    };
    for row in &rows.rows {
        let properties: Vec<String> = serde_json::from_str(&cell_str(row, 5)).unwrap_or_default();
        let Some(what) = what_changed(&cell_str(row, 2), &properties) else { continue };
        let change = ChangeBefore {
            title: format!("{} {what}", short_resource_name(&cell_str(row, 1))),
            at: cell_str(row, 3),
            who: Some(cell_str(row, 4)).filter(|who| who != "unknown").unwrap_or_default(),
            source: cell_str(row, 6),
        };
        let list = found.entry(cell_str(row, 0)).or_default();
        // One change of the power state arrives as several records.
        let known = list.iter().any(|seen| (&seen.title, &seen.who) == (&change.title, &change.who));
        if !known && list.len() < SHOWN {
            list.push(change);
        }
    }
    found
}

impl ChangeBefore {
    pub(super) fn timeline_event(&self) -> Value {
        json!({
            "offset": "사건 전 변경", "kind": "change", "title": self.title,
            "source": if self.who.is_empty() { &self.source } else { &self.who },
            "timestamp": self.at, "is_causal": false
        })
    }

    pub(super) fn citation(&self) -> Value {
        json!({
            "source_tag": "사건 전 변경", "title": self.title, "summary": self.source,
            "timestamp": self.at, "tab": "trace"
        })
    }

    /// The candidate cause. Nothing proves yet that the change caused the incident.
    pub(super) fn candidate(&self, title: &str) -> Value {
        let who = if self.who.is_empty() { String::from("알 수 없음") } else { self.who.clone() };
        json!({
            "verdict": "abstained",
            "verdict_label": "확인할 후보",
            "title": format!("{title} — {}", self.title),
            "supporting": format!("사건 전 1시간 안에 같은 리소스에서 {} · 시각 {} · 변경한 주체 {who}", self.title, self.at),
            "missing_or_refuting": "이 변경이 원인이라는 증거는 아직 없습니다."
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refreshed_report_is_no_change() {
        let names = |list: &[&str]| list.iter().map(ToString::to_string).collect::<Vec<_>>();
        let power = names(&["properties.extended.instanceView.powerState.code", "properties.provisioningState"]);
        assert_eq!(what_changed("update", &power), Some("전원 상태 변경"));
        let report = names(&["properties.extended.instanceView.osName", "properties.provisioningState"]);
        assert_eq!(what_changed("update", &report), None);
        let size = names(&["properties.hardwareProfile.vmSize", "properties.provisioningState"]);
        assert_eq!(what_changed("update", &size), Some("설정 변경"));
        assert_eq!(what_changed("update", &[]), Some("설정 변경"));
        assert_eq!(what_changed("delete", &[]), Some("삭제"));
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn only_a_change_of_the_same_resource_in_the_hour_before_is_a_candidate() {
        let graph = crate::repos::test_graph::TestGraph::create("rca_changes", &[], &[]).await;
        let changes: Vec<String> = [
            ("a", "vm-1", "2026-12-28T15:49:58.100Z", "stopper"),
            ("b", "vm-1", "2026-12-28T15:49:50Z", "stopper"),
            ("c", "vm-1", "2026-12-28T14:30:00Z", "too-early"),
            ("d", "vm-1", "2026-12-28T15:53:00Z", "after"),
            ("e", "vm-2", "2026-12-28T15:50:00Z", "elsewhere"),
        ]
        .iter()
        .map(|(id, target, at, who)| {
            let node = json!({"target_ref": target, "change_kind": "arm.resourcechange.update",
                "change_type": "update", "occurred_at": at, "actor_ref": who, "source": "observer",
                "changed_properties": ["properties.extended.instanceView.powerState.code"]});
            format!("('{id}', 'Change', '{node}')")
        })
        .collect();
        graph.run(&format!(
            "CREATE TABLE operator_incident_projection (correlation_id text, canonical_opened_at text, \
               history jsonb, last_seq bigint); \
             INSERT INTO operator_incident_projection VALUES \
               ('inc-1', '2026-12-28T15:52:17Z', '[{{\"entry\": {{\"resource_ref\": \"vm-1\"}}}}]', 1), \
               ('inc-2', 'no time', '[{{\"entry\": {{\"resource_ref\": \"vm-1\"}}}}]', 2), \
               ('inc-3', '2026-12-28T15:52:17.553200+00:00', '[{{\"entry\": {{}}}}]', 3); \
             INSERT INTO ontology_resource (id, object_type, properties) VALUES {}",
            changes.join(", ")
        ))
        .await;
        let ids = ["inc-1", "inc-2", "inc-3"].map(String::from);
        let found = changes_before(&graph.db, &ids).await;
        graph.remove().await;
        assert_eq!(found.keys().collect::<Vec<_>>(), ["inc-1"]);
        let change = &found["inc-1"];
        assert_eq!((change.len(), change[0].who.as_str()), (1, "stopper"));
        assert_eq!(change[0].at, "2026-12-28T15:49:58Z");
        assert_eq!(change[0].candidate("x")["verdict"], "abstained");
        assert_eq!(change[0].timeline_event()["is_causal"], false);
    }
}
