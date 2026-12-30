// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Suggests who made a change that Azure Resource Graph reports without a person or app.
//!
//! The suggestion comes from the time and the resource alone. It is stored as `probable_actor_*` and
//! never as `actor_ref`, so that no rule can take it for the account that Azure reports.
//!
//! The Activity Log is read anyway, so this needs no permission or request of its own.

use super::ActivityLogEventItem;
use crate::telemetry_concept_map::is_config_change_activity;
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgWireClient};

/// What Resource Graph writes when it does not know who made a change, or when Azure itself did.
const NOBODY: &str = "'', 'unknown', 'unspecified', 'system'";

/// Whether the text is an account name or an app ID. The log is untrusted, so nothing else is stored.
fn is_account(caller: &str) -> bool {
    (3..=200).contains(&caller.len())
        && caller.chars().all(|c| c.is_ascii_alphanumeric() || "@._-+#".contains(c))
        && (caller.contains('@') || caller.len() == 36 && caller.matches('-').count() == 4)
}

fn is_time(text: &str) -> bool {
    text.len() >= 20 && text.ends_with('Z') && text.chars().all(|c| c.is_ascii_digit() || "-:.TZ".contains(c))
}

/// One row for each operation that can have changed a resource. A long operation is logged as started
/// long before it succeeds, so every result counts but a failure.
fn requests(events: &[ActivityLogEventItem]) -> Vec<String> {
    events
        .iter()
        .filter(|ev| is_config_change_activity(&ev.operation, "Succeeded", &ev.category))
        .filter(|ev| !ev.operation_status.eq_ignore_ascii_case("failed"))
        .filter(|ev| is_account(&ev.caller) && is_time(&ev.timestamp))
        .map(|ev| {
            let cells = [&ev.resource_id, &ev.caller, &ev.caller_name, &ev.operation, &ev.event_id];
            let cells: Vec<String> = cells.iter().map(|text| pg_quote_literal(text)).collect();
            format!("({}, {}::timestamptz)", cells.join(", "), pg_quote_literal(&ev.timestamp))
        })
        .collect()
}

/// Adds the probable actor to recent changes. A change gets none when nobody or more than one
/// account worked on that resource in the ten minutes before it.
fn name_actors_sql(rows: &[String]) -> String {
    format!(
        "WITH request (target, caller, caller_name, operation, event_id, at) AS (VALUES {}), \
         change AS ( \
             SELECT id, properties->>'target_ref' AS target, \
                    CASE WHEN properties->>'occurred_at' ~ '^\\d{{4}}-\\d\\d-\\d\\dT\\d\\d:\\d\\d:\\d\\d' \
                         THEN (properties->>'occurred_at')::timestamptz END AS at \
             FROM ontology_resource \
             WHERE object_type = 'Change' AND updated_at > NOW() - INTERVAL '2 hours' \
               AND properties->>'change_kind' LIKE 'arm.%' \
               AND lower(COALESCE(properties->>'actor_ref', '')) IN ({NOBODY}) \
               AND NOT properties ? 'probable_actor_ref' \
         ), found AS ( \
             SELECT change.id, (array_agg(request.caller ORDER BY request.at DESC))[1] AS caller, \
                    max(request.caller_name) AS caller_name, \
                    (array_agg(request.operation ORDER BY request.at DESC))[1] AS operation, \
                    (array_agg(request.event_id ORDER BY request.at DESC))[1] AS event_id, max(request.at) AS at \
             FROM change JOIN request ON request.target = change.target \
              AND request.at BETWEEN change.at - INTERVAL '10 minutes' AND change.at + INTERVAL '2 minutes' \
             GROUP BY change.id HAVING count(DISTINCT lower(request.caller)) = 1 \
         ) \
         UPDATE ontology_resource node SET properties = node.properties || jsonb_strip_nulls(jsonb_build_object( \
             'probable_actor_ref', found.caller, 'probable_actor_name', NULLIF(found.caller_name, ''), \
             'probable_actor_at', to_char(found.at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
             'probable_actor_operation', found.operation, \
             'probable_actor_evidence_ref', 'azure-activity-log:' || found.event_id)) \
         FROM found WHERE node.id = found.id",
        rows.join(", ")
    )
}

/// Adds the name of a managed identity that the inventory knows to the account in `{prefix}_ref`.
fn name_identities_sql(prefix: &str) -> String {
    format!(
        "UPDATE ontology_resource node \
         SET properties = node.properties || jsonb_build_object('{prefix}_name', identity.properties->>'name') \
         FROM ontology_resource identity \
         WHERE node.object_type = 'Change' AND node.updated_at > NOW() - INTERVAL '2 hours' \
           AND NOT node.properties ? '{prefix}_name' \
           AND identity.object_type = 'Resource' AND identity.properties->>'type' = 'managed-identity' \
           AND COALESCE(identity.properties->>'name', '') <> '' \
           AND node.properties->>'{prefix}_ref' IN (identity.properties #>> '{{properties,properties,principalId}}', \
               identity.properties #>> '{{properties,properties,clientId}}')"
    )
}

pub(super) async fn name_change_actors(client: &mut PgWireClient, events: &[ActivityLogEventItem]) -> Result<(), String> {
    let rows = requests(events);
    if !rows.is_empty() {
        client.simple_query(&name_actors_sql(&rows)).await.map_err(|e| format!("change actors not stored: {e}"))?;
    }
    for prefix in ["actor", "probable_actor"] {
        let sql = name_identities_sql(prefix);
        client.simple_query(&sql).await.map_err(|e| format!("identity names not stored: {e}"))?;
    }
    Ok(())
}
