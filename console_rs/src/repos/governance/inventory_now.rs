// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The resource inventory as it is now, in the form of one inventory snapshot.
//!
//! The Core keeps the inventory in `ontology_resource`. `inventory_snapshot` belongs to the version
//! before it, so its last row can be weeks old. It counts only while the current tables are empty.
//! Access rights and parts of a resource are not counted, as on every screen (`resource_kinds`).

/// Columns: id, status, source, resource count, link count, time of the last change.
pub const CURRENT_INVENTORY_SQL: &str = concat!("WITH live AS ( \
    SELECT count(*) AS stored, count(*) FILTER (WHERE ", crate::repos::resource_kinds::counted_resource_sql!(), ") AS resources, max(updated_at) AS changed_at \
    FROM ontology_resource WHERE object_type = 'Resource') \
    SELECT 'ontology-live' AS id, 'active' AS status, 'ontology_resource' AS source, resources AS resource_count, \
        (SELECT count(*) FROM ontology_link) AS link_count, \
        to_char(changed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS completed_at \
    FROM live WHERE stored > 0 \
    UNION ALL \
    (SELECT s.id::text, s.status, s.source, s.resource_count, s.link_count, \
        to_char(s.completed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
     FROM inventory_snapshot s, live WHERE live.stored = 0 AND s.status = 'active' \
     ORDER BY s.started_at DESC LIMIT 1)");
