// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Conditions that leave out the invented records of a removed local setup script.
//!
//! The script filled empty screens of a local database, so old databases still hold a waiting
//! process, a finished inventory run or a passed setup check that never happened. Each condition
//! matches the fixed identifiers of that script and never a name pattern alone, so a real record
//! stays visible. Nothing is deleted. `fdai_http_runtime` holds the two conditions that the Core
//! also needs: `real_incident_sql` and `real_finding_sql`.

/// For `process_runtime` and `process_event`.
macro_rules! real_process_sql {
    () => {
        "((process_id, correlation_id) IN (('proc-arch-review-001', 'corr-arch-review-001'), \
         ('proc-arch-review-002', 'corr-arch-review-002'))) IS NOT TRUE"
    };
}

/// For `automation_blueprint_candidate`. The script made the key from the name of the candidate.
macro_rules! real_blueprint_sql {
    () => {
        "(candidate_id IN ('blueprint-inventory-drift-daily', 'blueprint-aks-readiness-check') \
         AND dedup_key = encode(sha256(convert_to('dedup:' || substr(candidate_id, 11), 'UTF8')), 'hex')) \
         IS NOT TRUE"
    };
}

/// For `scheduled_conversation_anchor`.
macro_rules! real_anchor_sql {
    () => {
        "(anchor_id ~ '^anchor-ops-continuity-[0-9]+$' AND run_id = 'run-inv-sync-latest') IS NOT TRUE"
    };
}

/// For `conversation_adapter_breaker`. A real delivery changes the writer and the revision.
macro_rules! real_breaker_sql {
    () => {
        "(adapter_id IN ('adapter:slack-primary', 'adapter:teams-primary') AND revision = 1 \
         AND updated_by = 'system' AND reason = 'healthy') IS NOT TRUE"
    };
}

/// For `inventory_progress_event`. The invented run is complete with its first record and has the
/// page and type counts that the script wrote for every run.
macro_rules! real_progress_sql {
    () => {
        "(sequence = 1 AND stage = 'complete' AND payload->>'pages_expected' = '135' \
         AND payload->>'provider_types_total' = '134') IS NOT TRUE"
    };
}

/// For the setup check in `state_kv`. The revision is the digest of the fixed result that the
/// script wrote without a check.
macro_rules! real_onboarding_sql {
    () => {
        "value->>'_revision' IS DISTINCT FROM \
         'sha256:029cc0b09ed2cc4d316e0de91f06afe2430ac12dbb01b90a29e853c5912ad5bc'"
    };
}

/// `real_process_sql` for queries that are built with `format!`.
pub(crate) const REAL_PROCESS_SQL: &str = real_process_sql!();

pub(crate) use {
    real_anchor_sql, real_blueprint_sql, real_breaker_sql, real_onboarding_sql, real_process_sql,
    real_progress_sql,
};

#[cfg(test)]
mod tests {
    use crate::db::cell_str;
    use crate::repos::test_graph::TestGraph;

    /// Each table holds the samples (`s...`) and real records (`r...`) that differ from a sample in
    /// one point or lack a value.
    const RECORDS: &str = "\
        CREATE TABLE incident (row_name text, correlation_id text, canonical_incident_id text); \
        INSERT INTO incident VALUES ('s1', 'corr-local-incident-001', 'inc-local-001'), \
          ('s2', 'corr-local-incident-002', 'inc-local-002'), \
          ('r1', 'corr-local-incident-001', 'inc-0001'), ('r2', 'corr-1', 'inc-local-001'), \
          ('r3', 'corr-local-incident-001', NULL), ('r4', NULL, NULL), \
          ('r5', 'corr-local-incident-003', 'inc-local-003'); \
        CREATE TABLE finding (row_name text, value jsonb); \
        INSERT INTO finding SELECT n, jsonb_build_object('signal', signal, 'resource_ref', resource, 'observation_digest', \
            'sha256:' || encode(sha256(convert_to(covered, 'UTF8')), 'hex')) FROM (VALUES \
          ('s1', 'container_restart', 'pod-1', 'pod-1:restart'), \
          ('r1', 'container_restart', 'pod-1', 'pod-1:restart:9'), \
          ('r2', 'container_restart', 'pod-1', 'pod-2:restart'), \
          ('r3', 'storage.public', 'pod-1', 'pod-1:restart')) f(n, signal, resource, covered); \
        INSERT INTO finding VALUES ('r4', '{\"signal\": \"container_restart\"}'), ('r5', '{}'); \
        CREATE TABLE process (row_name text, process_id text, correlation_id text); \
        INSERT INTO process VALUES ('s1', 'proc-arch-review-001', 'corr-arch-review-001'), \
          ('s2', 'proc-arch-review-002', 'corr-arch-review-002'), \
          ('r1', 'proc-arch-review-001', 'corr-1'), ('r2', 'proc-arch-review-003', 'corr-arch-review-003'), \
          ('r3', 'proc-arch-review-001', NULL); \
        CREATE TABLE blueprint (row_name text, candidate_id text, dedup_key text); \
        INSERT INTO blueprint SELECT n, id, encode(sha256(convert_to(k, 'UTF8')), 'hex') FROM (VALUES \
          ('s1', 'blueprint-inventory-drift-daily', 'dedup:inventory-drift-daily'), \
          ('s2', 'blueprint-aks-readiness-check', 'dedup:aks-readiness-check'), \
          ('r1', 'blueprint-aks-readiness-check', 'other'), \
          ('r2', 'blueprint-cost-report', 'dedup:cost-report')) b(n, id, k); \
        CREATE TABLE anchor (row_name text, anchor_id text, run_id text); \
        INSERT INTO anchor VALUES ('s1', 'anchor-ops-continuity-1', 'run-inv-sync-latest'), \
          ('r1', 'anchor-ops-continuity-1', 'run-7'), ('r2', 'anchor-9', 'run-inv-sync-latest'), \
          ('r3', 'anchor-ops-continuity-new', 'run-inv-sync-latest'); \
        CREATE TABLE breaker (row_name text, adapter_id text, revision int, updated_by text, reason text); \
        INSERT INTO breaker VALUES ('s1', 'adapter:slack-primary', 1, 'system', 'healthy'), \
          ('r1', 'adapter:slack-primary', 2, 'core-alert-dispatcher', 'healthy'), \
          ('r2', 'adapter:teams-primary', 1, 'core-alert-dispatcher', 'healthy'), \
          ('r3', 'adapter:teams-primary', 1, 'system', NULL), ('r4', 'adapter:mail', 1, 'system', 'healthy'); \
        CREATE TABLE progress (row_name text, sequence int, stage text, payload jsonb); \
        INSERT INTO progress VALUES \
          ('s1', 1, 'complete', '{\"pages_expected\": 135, \"provider_types_total\": 134}'), \
          ('r1', 9, 'complete', '{\"pages_expected\": 135, \"provider_types_total\": 134}'), \
          ('r2', 1, 'complete', '{\"pages_expected\": 136, \"provider_types_total\": 134}'), \
          ('r3', 1, 'started', '{\"pages_expected\": 135, \"provider_types_total\": 134}'), \
          ('r4', 1, 'complete', '{}'); \
        CREATE TABLE setup (row_name text, value jsonb); \
        INSERT INTO setup VALUES \
          ('s1', '{\"_revision\": \"sha256:029cc0b09ed2cc4d316e0de91f06afe2430ac12dbb01b90a29e853c5912ad5bc\", \"ready\": true}'), \
          ('r1', '{\"_revision\": \"sha256:00\", \"ready\": true}'), ('r2', '{\"ready\": true}')";

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn only_samples_are_left_out_and_every_real_record_stays() {
        let graph = TestGraph::create("sample_records", &[], &[]).await;
        graph.run(RECORDS).await;
        let mut kept = Vec::new();
        for (table, condition) in [
            ("incident", fdai_http_runtime::real_incident_sql!()),
            ("finding", fdai_http_runtime::real_finding_sql!()),
            ("process", real_process_sql!()),
            ("blueprint", real_blueprint_sql!()),
            ("anchor", real_anchor_sql!()),
            ("breaker", real_breaker_sql!()),
            ("progress", real_progress_sql!()),
            ("setup", real_onboarding_sql!()),
        ] {
            let sql = format!(
                "SELECT COALESCE(string_agg(row_name, ' ' ORDER BY row_name), '') FROM {table} WHERE {condition}"
            );
            let read = graph.db.query_single_readonly(&sql).await;
            kept.push((table, read.map(|r| cell_str(&r.rows[0], 0)).unwrap_or_default()));
        }
        graph.remove().await;

        let expected = [
            ("incident", "r1 r2 r3 r4 r5"),
            ("finding", "r1 r2 r3 r4 r5"),
            ("process", "r1 r2 r3"),
            ("blueprint", "r1 r2"),
            ("anchor", "r1 r2 r3"),
            ("breaker", "r1 r2 r3 r4"),
            ("progress", "r1 r2 r3 r4"),
            ("setup", "r1 r2"),
        ];
        assert_eq!(kept, expected.map(|(table, rows)| (table, String::from(rows))));
    }
}
