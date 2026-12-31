// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! All resources with their recorded links, for the relation picture of the ontology screen.

use super::lineage_flow::{area_name, snapshot};
use super::*;
use crate::repos::resource_kinds::{COUNTED_SQL, PART_SQL};

/// More resources than this are left out, and the answer says so.
const MAX_RESOURCES: usize = 40_000;
const MAX_CHANGES: usize = 500;
/// Records that point at a resource. They are counted on its card and listed on request.
const NOTES: &str = "'change_targets_resource', 'affects_scope'";

/// Resources, links as places in that list, and the open violations of each resource. The violations
/// come from the data lineage, so both pictures always tell the same number.
pub(crate) async fn fetch_relations(db: &DbHandle) -> Result<Value, String> {
    let resources = format!(
        "SELECT id, COALESCE(NULLIF(properties->>'type', ''), properties->>'resource_type', ''), \
           COALESCE(NULLIF(properties->>'name', ''), regexp_replace(id, '^.*/', '')), \
           COALESCE(properties->>'location', ''), {PART_SQL} AND NOT {COUNTED_SQL}, {COUNTED_SQL} \
         FROM ontology_resource WHERE object_type = 'Resource' ORDER BY id LIMIT {}",
        MAX_RESOURCES + 1
    );
    let notes = format!(
        "SELECT to_id, count(DISTINCT from_id) FILTER (WHERE link_type = 'change_targets_resource'), \
           count(DISTINCT from_id) FILTER (WHERE link_type = 'affects_scope') \
         FROM ontology_link WHERE link_type IN ({NOTES}) GROUP BY 1"
    );
    let links = "SELECT l.link_type, l.from_id, l.to_id FROM ontology_link l \
        JOIN ontology_resource a ON a.id = l.from_id AND a.object_type = 'Resource' \
        JOIN ontology_resource b ON b.id = l.to_id AND b.object_type = 'Resource' \
        WHERE l.from_id <> l.to_id";
    let (resources, links, notes, lineage) = tokio::try_join!(
        db.query_single_readonly(&resources),
        db.query_single_readonly(links),
        db.query_single_readonly(&notes),
        snapshot(db),
    )?;
    let mut rows = resources.rows;
    let truncated = rows.len() > MAX_RESOURCES;
    rows.truncate(MAX_RESOURCES);
    let place: HashMap<String, usize> = rows.iter().enumerate().map(|(i, r)| (cell_str(r, 0), i)).collect();
    let mut nodes: Vec<Value> = rows
        .iter()
        .map(|r| {
            let kind = cell_str(r, 1);
            let area = area_name(&kind);
            let mut node = json!({ "id": cell_str(r, 0), "type": kind, "name": cell_str(r, 2), "area": area });
            let location = cell_str(r, 3);
            if !location.is_empty() {
                node["location"] = json!(location);
            }
            // A part without a problem stays folded under what it belongs to.
            if is_true(&cell_str(r, 4)) {
                node["part"] = json!(true);
            }
            node
        })
        .collect();
    let counted = rows.iter().filter(|r| is_true(&cell_str(r, 5))).count();
    for row in &notes.rows {
        let Some(node) = place.get(&cell_str(row, 0)).and_then(|at| nodes.get_mut(*at)) else { continue };
        for (key, column) in [("changes", 1), ("notices", 2)] {
            if let Some(n) = cell_i64(row, column).filter(|n| *n > 0) {
                node[key] = json!(n);
            }
        }
    }
    let (open, rules) = lineage.open_violations();
    for (resource, list) in open {
        if let Some(node) = place.get(resource).and_then(|at| nodes.get_mut(*at)) {
            node["open"] = json!(list);
        }
    }
    let links: Vec<Value> = links
        .rows
        .iter()
        .filter_map(|r| {
            Some(json!([cell_str(r, 0), place.get(&cell_str(r, 1))?, place.get(&cell_str(r, 2))?]))
        })
        .collect();
    Ok(json!({
        "measurement_status": "measured", "nodes": nodes, "counted": counted, "links": links, "rules": rules, "truncated": truncated
    }))
}

fn is_true(cell: &str) -> bool {
    matches!(cell, "t" | "true")
}

/// The changes and Azure notices that point at one resource, the newest first.
pub(crate) async fn fetch_changes(db: &DbHandle, id: &str) -> Result<Value, String> {
    let sql = format!(
        "SELECT r.id, r.object_type, COALESCE(r.properties->>'display_name', r.properties->>'name', r.properties->>'title', ''), \
           COALESCE(r.properties->>'status', ''), \
           to_char(r.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), count(*) OVER () \
         FROM (SELECT DISTINCT from_id FROM ontology_link WHERE to_id = {} AND link_type IN ({NOTES})) l \
         JOIN ontology_resource r ON r.id = l.from_id ORDER BY r.updated_at DESC, r.id LIMIT {MAX_CHANGES}",
        pg_quote_literal(id)
    );
    let rows = db.query_single_readonly(&sql).await?.rows;
    let items: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": cell_str(r, 0), "object_type": cell_str(r, 1), "display_name": cell_str(r, 2),
                "status": cell_str(r, 3), "updated_at": cell_str(r, 4)
            })
        })
        .collect();
    let total = rows.first().and_then(|r| cell_i64(r, 5)).unwrap_or(0);
    Ok(json!({ "measurement_status": "measured", "total": total, "items": items }))
}
