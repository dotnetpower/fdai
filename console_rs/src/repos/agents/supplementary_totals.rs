// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Seven-day totals for activity recorded outside `audit_log`.
//!
//! `fetch_supplementary_activities` reads only the newest rows of each source, so counting those
//! rows would present the read limit as the total. This module counts every row of a source that
//! reached its limit and reuses the loaded rows for the others.

use super::{
    attribute_pantheon_agent, console_audit_mode, SupplementaryActivity, SUPP_ANALYZER_ROWS,
    SUPP_CONSOLE_AUDIT_ROWS, SUPP_FINDING_ROWS, SUPP_JOURNAL_ROWS, SUPP_ONTOLOGY_ROWS,
};
use crate::db::{cell_i64, cell_str, DbHandle};
use fdai_adapter_postgres::pg_quote_literal;

/// Rows of one source that share an actor, an action and a UTC hour.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SupplementaryGroup {
    pub(super) actor: String,
    pub(super) canonical_agent: &'static str,
    pub(super) action_kind: String,
    pub(super) mode: String,
    pub(super) hour_bucket_utc: String,
    /// ISO weekday and two-hour slot of the bucket, in UTC.
    pub(super) dow: i64,
    pub(super) slot: i64,
    pub(super) count: i64,
    pub(super) first_seen_ms: i64,
    pub(super) last_seen_ms: i64,
    pub(super) last_seen_at: String,
}

struct Source {
    label: &'static str,
    row_limit: usize,
    table: &'static str,
    time_column: &'static str,
    filter: &'static str,
    /// SQL for actor, action kind, mode and correlation id, matching the event mapping.
    actor: &'static str,
    action: &'static str,
    mode: &'static str,
    correlation: Option<&'static str>,
    default_agent: &'static str,
}

const SOURCES: [Source; 5] = [
    Source {
        label: "console-audit",
        row_limit: SUPP_CONSOLE_AUDIT_ROWS,
        table: "state_kv",
        time_column: "updated_at",
        filter: "key LIKE 'console-audit:%'",
        actor: "COALESCE(NULLIF(value->>'actor', ''), 'console-v1-operator')",
        action: "COALESCE(NULLIF(value->>'action_kind', ''), split_part(key, ':', 2))",
        mode: "''",
        correlation: None,
        default_agent: "Saga",
    },
    Source {
        label: "analyzer-finding",
        row_limit: SUPP_ANALYZER_ROWS,
        table: "state_kv",
        time_column: "updated_at",
        filter: concat!("key LIKE 'runtime:analyzer-finding-current:%' AND ", fdai_http_runtime::real_finding_sql!()),
        actor: "COALESCE(NULLIF(value->>'source', ''), NULLIF(value->>'assessed_by', ''), 'fdai.pantheon.forseti.t0_opa')",
        action: "'analyzer.finding.detected'",
        mode: "'shadow'",
        correlation: Some("'analyzer-t0:' || to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD')"),
        default_agent: "Forseti",
    },
    Source {
        label: "ontology-finding",
        row_limit: SUPP_FINDING_ROWS,
        table: "ontology_finding",
        time_column: "detected_at",
        filter: "TRUE",
        actor: "COALESCE(NULLIF(details->>'evaluator', ''), 'fdai.delivery.rule_evaluator')",
        action: "'ontology.finding.open'",
        mode: "'shadow'",
        correlation: Some(
            "'ontology-findings:' || to_char(detected_at AT TIME ZONE 'UTC', 'YYYY-MM-DD')",
        ),
        default_agent: "Mimir",
    },
    Source {
        label: "inventory-observation-journal",
        row_limit: SUPP_JOURNAL_ROWS,
        table: "inventory_observation_journal",
        time_column: "effective_at",
        filter: "TRUE",
        actor: "COALESCE(source_identity, 'fdai.delivery.azure_inventory_observer')",
        action: "COALESCE(operation, 'azure.resource_graph.observe')",
        mode: "COALESCE(NULLIF(projection_mode, ''), 'shadow')",
        correlation: Some(
            "COALESCE(NULLIF(source_revision, ''), 'inventory-journal:' || to_char(effective_at AT TIME ZONE 'UTC', 'YYYY-MM-DD'))",
        ),
        default_agent: "Huginn",
    },
    Source {
        label: "ontology-resource",
        row_limit: SUPP_ONTOLOGY_ROWS,
        table: "ontology_resource",
        time_column: "updated_at",
        filter: "TRUE",
        actor: "'fdai.delivery.ontology_projection'",
        action: "'ontology.resource.projected'",
        mode: "'shadow'",
        correlation: Some("'ontology-sync:' || to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD')"),
        default_agent: "Muninn",
    },
];

fn group_sql(source: &Source, correlation_id: Option<&str>) -> Option<String> {
    let scope = match (correlation_id, source.correlation) {
        (None, _) => String::new(),
        (Some(cid), Some(expr)) => format!(" AND {expr} = {}", pg_quote_literal(cid)),
        (Some(_), None) => return None,
    };
    let Source {
        table,
        time_column: at,
        filter,
        actor,
        action,
        mode,
        ..
    } = source;
    // fdai-ignore: fdai.rust.sql-format-string reason=columns come from the constant SOURCES table
    Some(format!(
        "SELECT {actor}, {action}, {mode}, \
         to_char(date_trunc('hour', {at} AT TIME ZONE 'UTC'), 'YYYY-MM-DD\"T\"HH24:00:00\"Z\"'), \
         count(*), \
         (EXTRACT(EPOCH FROM min({at})) * 1000)::bigint, \
         (EXTRACT(EPOCH FROM max({at})) * 1000)::bigint, \
         to_char(max({at}) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         EXTRACT(ISODOW FROM min({at}) AT TIME ZONE 'UTC')::int, \
         (EXTRACT(HOUR FROM min({at}) AT TIME ZONE 'UTC')::int / 2) \
         FROM {table} \
         WHERE {filter} AND {at} >= now() - interval '7 days'{scope} \
         GROUP BY 1, 2, 3, 4"
    ))
}

fn group_of_event(event: &SupplementaryActivity) -> SupplementaryGroup {
    SupplementaryGroup {
        actor: event.actor.clone(),
        canonical_agent: event.canonical_agent,
        action_kind: event.action_kind.clone(),
        mode: event.mode.clone(),
        hour_bucket_utc: event.hour_bucket_utc.clone(),
        dow: event.dow,
        slot: event.slot,
        count: 1,
        first_seen_ms: event.created_at_ms,
        last_seen_ms: event.created_at_ms,
        last_seen_at: event.created_at.clone(),
    }
}

/// Counts every supplementary row of the last seven days. `events` must come from
/// `fetch_supplementary_activities` without a time window.
pub(super) async fn fetch_supplementary_groups(
    db: &DbHandle,
    events: &[SupplementaryActivity],
    correlation_id: Option<&str>,
) -> Vec<SupplementaryGroup> {
    let mut counted: Vec<&'static str> = Vec::new();
    let mut groups: Vec<SupplementaryGroup> = Vec::new();
    for source in &SOURCES {
        let loaded = events.iter().filter(|e| e.source == source.label).count();
        if loaded < source.row_limit {
            continue;
        }
        let Some(sql) = group_sql(source, correlation_id) else {
            continue;
        };
        let Ok(res) = db.query_single_readonly(&sql).await else {
            continue;
        };
        counted.push(source.label);
        for row in &res.rows {
            let actor = cell_str(row, 0);
            let action_kind = cell_str(row, 1);
            let mode = cell_str(row, 2);
            groups.push(SupplementaryGroup {
                canonical_agent: attribute_pantheon_agent(&actor, &action_kind)
                    .unwrap_or(source.default_agent),
                mode: if mode.is_empty() {
                    console_audit_mode(&action_kind).to_string()
                } else {
                    mode
                },
                actor,
                action_kind,
                hour_bucket_utc: cell_str(row, 3),
                count: cell_i64(row, 4).unwrap_or(0),
                first_seen_ms: cell_i64(row, 5).unwrap_or(0),
                last_seen_ms: cell_i64(row, 6).unwrap_or(0),
                last_seen_at: cell_str(row, 7),
                dow: cell_i64(row, 8).unwrap_or(0),
                slot: cell_i64(row, 9).unwrap_or(-1),
            });
        }
    }
    groups.extend(
        events
            .iter()
            .filter(|e| !counted.contains(&e.source.as_str()))
            .filter(|e| correlation_id.is_none_or(|cid| e.correlation_id == cid))
            .map(group_of_event),
    );
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_source_at_its_limit_is_counted_without_a_limit() {
        for source in &SOURCES {
            let sql = group_sql(source, None).unwrap_or_default();
            assert!(sql.contains("count(*)"), "{}", source.label);
            assert!(sql.contains("interval '7 days'"), "{}", source.label);
            assert!(!sql.contains("LIMIT"), "{}", source.label);
        }
    }

    #[test]
    fn a_correlation_filter_is_quoted_and_skips_sources_without_one() {
        let journal = group_sql(&SOURCES[3], Some("arg'1")).unwrap_or_default();
        assert!(journal.contains("= 'arg''1'"), "{journal}");
        assert!(group_sql(&SOURCES[0], Some("x")).is_none());
    }
}
