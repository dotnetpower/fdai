// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The changes of Azure resources that the Core records as `Change` nodes.
//!
//! The older `operational_state_transition` table has had no writer since the move to Rust, so a
//! screen that reads it reports old records or none.

use crate::db::cell_str;

/// A change that Azure reported. The inventory's own note of the same change has no `change_type`.
macro_rules! recorded_change_where_sql {
    () => {
        "object_type = 'Change' AND COALESCE(properties->>'change_type', '') <> ''"
    };
}
pub(crate) use recorded_change_where_sql;

/// Who made a change, for reading only. The first argument is the column with the properties. An account
/// that the Core only inferred from the activity log says so, with the time of the log entry. Azure writes
/// "Unspecified" when it does not know who it was.
macro_rules! change_actor_sql {
    ($p:literal) => {
        concat!(
            "COALESCE(NULLIF(CASE WHEN COALESCE(", $p, "->>'probable_actor_ref', '') <> '' \
             THEN COALESCE(", $p, "->>'probable_actor_name', ", $p, "->>'probable_actor_ref') \
               || ' (활동 로그로 추정, ' || to_char((", $p, "->>'probable_actor_at')::timestamptz \
                  AT TIME ZONE 'Asia/Seoul', 'YYYY-MM-DD HH24:MI:SS') || ' KST)' \
             ELSE COALESCE(", $p, "->>'actor_name', NULLIF(", $p, "->>'actor_ref', 'unknown'), ",
            $p, "->>'changed_by', '') END, 'Unspecified'), '')"
        )
    };
}
pub(crate) use change_actor_sql;

/// Every recorded change.
pub(crate) const COUNT_SQL: &str =
    concat!("SELECT count(*) FROM ontology_resource WHERE ", recorded_change_where_sql!());

/// The time of the latest recorded change, empty when there is none.
pub(crate) const LATEST_AT_SQL: &str = concat!(
    "SELECT COALESCE(left(NULLIF(max(COALESCE(properties->>'effective_at', '')), ''), 19) || 'Z', '') FROM ontology_resource WHERE ",
    recorded_change_where_sql!()
);

/// The latest changes, newest first, with the reports that [`latest`] leaves out.
pub(crate) const LATEST_SQL: &str = concat!(
    "SELECT id, COALESCE(properties->>'target_resource_id', ''), properties->>'change_type', \
     left(COALESCE(properties->>'effective_at', ''), 19) || 'Z', \
     ",
    change_actor_sql!("properties"),
    ", \
     COALESCE((properties->'changed_properties')::text, '[]') \
     FROM ontology_resource WHERE ",
    recorded_change_where_sql!(),
    " ORDER BY COALESCE(properties->>'effective_at', '') DESC LIMIT 120"
);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RecordedChange {
    pub(crate) id: String,
    pub(crate) target_ref: String,
    /// What changed, in Korean.
    pub(crate) what: &'static str,
    pub(crate) at: String,
    /// Empty when nobody is known. An inferred account carries "활동 로그로 추정" and the log time.
    pub(crate) who: String,
}

/// The Korean word for a change, or `None` when Azure only refreshed what it reports about a resource.
pub(crate) fn what_changed(kind: &str, properties: &[String]) -> Option<&'static str> {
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

/// The changes in the rows of [`LATEST_SQL`], at most `limit`.
pub(crate) fn latest(rows: &[Vec<Option<String>>], limit: usize) -> Vec<RecordedChange> {
    rows.iter()
        .filter_map(|row| {
            let properties: Vec<String> = serde_json::from_str(&cell_str(row, 5)).unwrap_or_default();
            Some(RecordedChange {
                what: what_changed(&cell_str(row, 2), &properties)?,
                id: cell_str(row, 0),
                target_ref: cell_str(row, 1),
                at: cell_str(row, 3),
                who: cell_str(row, 4),
            })
        })
        .take(limit)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
    async fn every_azure_change_counts_and_the_latest_come_first() {
        let graph = crate::repos::test_graph::TestGraph::create("recorded_changes", &[], &[]).await;
        let nodes = [
            ("old", json!({"change_type": "create", "effective_at": "2026-12-20T01:00:00Z",
                "target_resource_id": "vm-1", "changed_by": "maker-id", "actor_ref": "maker-id", "actor_name": "maker"})),
            ("new", json!({"change_type": "update", "change_kind": "arm.resourcechange.update",
                "effective_at": "2026-12-28T01:00:00.123Z", "target_resource_id": "vm-1",
                "actor_ref": "System", "changed_by": "System", "changed_properties": ["sku.name"],
                "probable_actor_ref": "a-1", "probable_actor_name": "id-deploy",
                "probable_actor_at": "2026-12-28T00:58:00Z"})),
            ("report", json!({"change_type": "update", "effective_at": "2026-12-28T02:00:00Z",
                "target_resource_id": "vm-1", "changed_properties": ["properties.provisioningState"]})),
            // The inventory notes the same change a second time, without its type.
            ("again", json!({"change_kind": "inventory.delta", "effective_at": "2026-12-28T01:00:01Z",
                "target_resource_id": "vm-1"})),
        ];
        for (id, node) in &nodes {
            graph
                .run(&format!(
                    "INSERT INTO ontology_resource (id, object_type, properties) VALUES ('{id}', 'Change', '{node}')"
                ))
                .await;
        }
        let total = graph.db.query_single_readonly(COUNT_SQL).await;
        let rows = graph.db.query_single_readonly(LATEST_SQL).await;
        let at = graph.db.query_single_readonly(LATEST_AT_SQL).await;
        graph.remove().await;
        assert_eq!(cell_str(&total.expect("count").rows[0], 0), "3");
        assert_eq!(cell_str(&at.expect("time").rows[0], 0), "2026-12-28T02:00:00Z");
        let list = latest(&rows.expect("list").rows, 10);
        let shown: Vec<_> = list.iter().map(|c| (c.id.as_str(), c.what, c.at.as_str(), c.who.as_str())).collect();
        assert_eq!(
            shown,
            [("new", "설정 변경", "2026-12-28T01:00:00Z", "id-deploy (활동 로그로 추정, 2026-12-28 09:58:00 KST)"), ("old", "생성", "2026-12-20T01:00:00Z", "maker")]
        );
    }
}
