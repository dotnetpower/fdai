// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! One whole pass of the causal worker against PostgreSQL.
#![allow(clippy::expect_used, clippy::panic)]

use crate::catalog_materializer::resolve_repo_root;
use crate::catalog_sync::synchronize;
use crate::ontology_writes_pg_tests::WRONG_ENDS;
use crate::temporal_causal_worker::{run_worker_pass, WorkerPassStats};
use crate::test_database::{with_test_database, TestDatabase};
use fdai_http_runtime::serde_json::Value;

const STEPS: usize = 280;

/// Repeatable random numbers in `0..1`.
struct Random(u64);

impl Random {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1_u64 << 53) as f64
    }

    fn series(&mut self, low: f64, high: f64) -> Vec<f64> {
        (0..STEPS).map(|_| low + (high - low) * self.next()).collect()
    }
}

/// The value of the step before, or the first value.
fn before(series: &[f64], step: usize) -> f64 {
    series[step.saturating_sub(1)]
}

/// The time of a test in seconds. A test reads it once and uses it for its values and its passes,
/// so a new 5-minute step that starts while the test runs changes nothing.
async fn test_time(db: &TestDatabase) -> i64 {
    db.scalar("SELECT floor(EXTRACT(EPOCH FROM NOW()))::bigint::text").await.parse().expect("time")
}

async fn measure(db: &TestDatabase, now: i64, resource: &str, metric: &str, values: &[f64]) {
    // The last value belongs to the current step.
    let current = now.div_euclid(300) * 300;
    let rows: Vec<String> = values
        .iter()
        .enumerate()
        .map(|(step, value)| {
            let ago = STEPS - 1 - step;
            format!(
                "('sub-1', '{resource}', 't', '{metric}', \
                  to_timestamp({current}) - {ago} * INTERVAL '5 minutes', {value})"
            )
        })
        .collect();
    db.query(&format!(
        "INSERT INTO azure_telemetry_series \
           (subscription_id, resource_id, resource_type, metric_or_change_concept, valid_at, value) VALUES {}",
        rows.join(", ")
    ))
    .await;
}

async fn pass(db: &TestDatabase, now: i64) -> WorkerPassStats {
    let iso = db
        .scalar(&format!(
            "SELECT to_char(to_timestamp({now}) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')"
        ))
        .await;
    let stats = run_worker_pass(&db.cfg, &iso, u64::try_from(now * 1_000).expect("time")).await;
    assert_eq!(stats.err_opt, None);
    stats
}

async fn supported(db: &TestDatabase) -> Vec<String> {
    let rows = db
        .query(
            "SELECT relation_type || ': ' || cause_concept || ' -> ' || effect_concept || ' ' || optimal_lag_seconds \
             FROM causal_edge_evidence WHERE evidence_grade = 'temporal_granger_supported' \
               AND relation_type LIKE '%temporal_causes' ORDER BY 1",
        )
        .await;
    rows.into_iter().map(|mut row| row.remove(0)).collect()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_pass_finds_real_causes_and_replaces_what_it_no_longer_finds() {
    with_test_database(|db| async move {
        synchronize(&resolve_repo_root(), &db.cfg, false).await.expect("sync");
        let now = test_time(&db).await;
        let mut random = Random(11);

        // Requests load the CPU of the application, and a loaded CPU answers late one step after.
        let requests = random.series(100.0, 9_000.0);
        let mut cpu = random.series(30.0, 40.0);
        cpu.iter_mut().rev().take(4).for_each(|value| *value = 95.0);
        let latency: Vec<f64> =
            (0..STEPS).map(|t| 100.0 + 8.0 * before(&cpu, t) + 10.0 * random.next()).collect();
        // Its database answers late, and the application fails one step after.
        let database = random.series(50.0, 2_000.0);
        let errors: Vec<f64> =
            (0..STEPS).map(|t| (before(&database, t) / 40.0 + 3.0 * random.next()).round()).collect();
        for (resource, metric, values) in [
            ("/s/App", "requests_total", &requests),
            ("/s/App", "percentage_cpu", &cpu),
            ("/s/App", "latency_ms", &latency),
            ("/s/App", "http5xx", &errors),
            ("/s/db", "latency_ms", &database),
        ] {
            measure(&db, now, resource, metric, values).await;
        }
        // Nothing connects the values of these resources.
        for index in 0..30 {
            let resource = format!("/s/other-{index}");
            for metric in ["requests_total", "percentage_cpu", "latency_ms", "http5xx"] {
                measure(&db, now, &resource, metric, &random.series(1.0, 100.0)).await;
            }
        }
        // A second application behaves like the first one, and its telemetry has two spellings.
        let cpu2 = random.series(30.0, 40.0);
        let latency2: Vec<f64> =
            (0..STEPS).map(|t| 100.0 + 8.0 * before(&cpu2, t) + 10.0 * random.next()).collect();
        for name in ["/s/App2", "/s/app2"] {
            measure(&db, now, name, "requests_total", &random.series(100.0, 9_000.0)).await;
            measure(&db, now, name, "percentage_cpu", &cpu2).await;
            measure(&db, now, name, "latency_ms", &latency2).await;
        }
        db.query(
            "INSERT INTO ontology_resource (id, object_type, properties) VALUES \
               ('/s/app', 'Resource', '{\"type\": \"app-service\"}'), ('/s/db', 'Resource', '{}'), \
               ('/s/app2', 'Resource', '{}'), \
               ('hyp:causal:old', 'CausalHypothesis', '{}'), ('rca:two-layer:old', 'CausalHypothesis', '{}')",
        )
        .await;
        db.query(
            "INSERT INTO ontology_link (link_type, from_id, to_id) VALUES \
               ('evidence_supports_hypothesis', '/s/app', 'hyp:causal:old'), \
               ('evidence_supports_hypothesis', '/s/app', 'rca:two-layer:old')",
        )
        .await;
        db.query(
            "INSERT INTO ontology_topology_bitemporal \
               (subscription_id, source_ref, relation_type, target_ref, weight, valid_from) VALUES \
               ('sub-1', '/s/app', 'depends_on', '/s/db', 0.7, NOW() - INTERVAL '2 days')",
        )
        .await;
        db.query(
            "INSERT INTO causal_edge_evidence (subscription_id, cause_concept, relation_type, effect_concept, \
               evidence_grade, optimal_lag_seconds, granger_r2_gain, confounder_controlled, \
               counterfactual_verified, evidence_cutoff, graph_digest) \
             SELECT 'sub-1', 'gone', relation, 'gone-too', 'temporal_granger_supported', 0, 0.5, true, false, NOW(), 'd' \
             FROM unnest(ARRAY['temporal_causes', 'topology_temporal_causes', 'causes']) relation",
        )
        .await;

        let stats = pass(&db, now).await;
        assert!(stats.evaluated > 150, "{}", stats.evaluated);
        let expected = [
            "temporal_causes: cpu_saturation -> latency_degradation 300",
            "topology_temporal_causes: db -> app 300",
        ];
        assert_eq!(supported(&db).await, expected);
        // Evidence that another part of the product stored stays.
        assert_eq!(db.scalar("SELECT count(*)::text FROM causal_edge_evidence WHERE relation_type = 'causes'").await, "1");

        // Each resource has its own hypothesis and measurement, and the old ones are gone.
        let hypotheses = "SELECT count(*)::text FROM ontology_resource WHERE object_type = 'CausalHypothesis'";
        assert_eq!(db.scalar(hypotheses).await, "3");
        assert_eq!(db.scalar(WRONG_ENDS).await, "0");
        let about = db
            .query(
                "SELECT h.properties->>'cause_ref', h.properties->>'effect_ref', string_agg(c.to_id, ',' ORDER BY c.to_id) \
                 FROM ontology_resource h \
                 JOIN ontology_link s ON s.to_id = h.id AND s.link_type = 'evidence_supports_hypothesis' \
                 JOIN ontology_link c ON c.from_id = s.from_id AND c.link_type = 'evidence_concerns_resource' \
                 GROUP BY 1, 2 ORDER BY 1",
            )
            .await;
        assert_eq!(about, [["/s/app", "/s/app", "/s/app"], ["/s/app2", "/s/app2", "/s/app2"], ["/s/db", "/s/app", "/s/app,/s/db"]]);
        for kind in ["CausalHypothesis", "EvidenceArtifact"] {
            let missing = format!(
                "SELECT count(*)::text FROM ontology_resource r, ontology_object_type t, \
                   jsonb_each(t.properties) p \
                 WHERE r.object_type = '{kind}' AND t.name = r.object_type \
                   AND (p.value->>'required')::boolean AND NOT r.properties ? p.key"
            );
            assert_eq!(db.scalar(&missing).await, "0", "{kind}");
        }

        // The current rise of latency is explained by the CPU.
        let read_rca = "SELECT coalesce((SELECT value::text FROM state_kv WHERE key = 'temporal-causal:latest-rca'), 'null')";
        let rca: Value = fdai_http_runtime::serde_json::from_str(&db.scalar(read_rca).await).expect("json");
        assert!(!stats.rca_abstained);
        assert_eq!(rca["resource_id"], "/s/App");
        assert_eq!(rca["symptom_concept"], "latency_degradation");
        assert_eq!(rca["physical_root_cause"], "cpu_saturation");
        assert_eq!(rca["why_missed_code"].as_str().and_then(|code| code.split(':').next()), Some("preventive_guard_not_measured"));
        assert_eq!(db.scalar("SELECT count(*)::text FROM state_kv WHERE key LIKE 'runtime:operational-alert:%'").await, "0");
        assert_eq!(db.scalar("SELECT count(*)::text FROM hot_forecast_ticket").await, "0");

        // A later rerun changes no node and keeps the time of the first finding.
        let first = "SELECT string_agg(id || (properties->>'created_at'), ',' ORDER BY id) \
                     FROM ontology_resource WHERE object_type = 'CausalHypothesis'";
        let made = db.scalar(first).await;
        pass(&db, now + 1).await;
        assert_eq!(db.scalar(first).await, made);
        let again: Value = fdai_http_runtime::serde_json::from_str(&db.scalar(read_rca).await).expect("json");
        assert_eq!(again["detected_ms"], rca["detected_ms"]);

        // Without the telemetry nothing supports the findings any more.
        db.query("DELETE FROM azure_telemetry_series WHERE lower(resource_id) LIKE '/s/app%'").await;
        assert!(pass(&db, now + 2).await.rca_abstained);
        assert_eq!(supported(&db).await, Vec::<String>::new());
        assert_eq!(db.scalar(hypotheses).await, "0");
        assert_eq!(db.scalar(read_rca).await, "null");
        assert_eq!(db.scalar("SELECT count(*)::text FROM ontology_link WHERE from_id LIKE 'ev:causal:%'").await, "0");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_step_without_a_change_counts_as_no_change() {
    with_test_database(|db| async move {
        let now = test_time(&db).await;
        let mut random = Random(5);
        let changed: Vec<bool> = (0..STEPS).map(|_| random.next() < 0.12).collect();
        let errors: Vec<f64> = (0..STEPS)
            .map(|t| if t > 0 && changed[t - 1] { 60.0 } else { 0.0 } + (10.0 * random.next()).round())
            .collect();
        measure(&db, now, "/s/web", "http5xx", &errors).await;
        // Only a change is recorded, never the absence of one.
        for (step, _) in changed.iter().enumerate().filter(|(_, changed)| **changed) {
            db.query(&format!(
                "INSERT INTO azure_telemetry_series \
                   (subscription_id, resource_id, resource_type, metric_or_change_concept, valid_at, value) VALUES \
                   ('sub-1', '/s/web', 't', 'arm_change_update', \
                    to_timestamp({}) - {} * INTERVAL '5 minutes', 1)",
                now.div_euclid(300) * 300,
                STEPS - 1 - step
            ))
            .await;
        }
        pass(&db, now).await;
        assert_eq!(
            supported(&db).await,
            [
                "cross_domain_temporal_causes: config_change_event -> error_rate_spike 300",
                "temporal_causes: config_change_event -> error_rate_spike 300",
            ]
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn stored_activity_that_changed_nothing_is_no_cause() {
    with_test_database(|db| async move {
        // An older version stored every event of the Activity Log.
        for (index, (concept, status, value)) in [
            ("activity_microsoft.storage_storageaccounts_listkeys_action", "succeeded", 1),
            ("activity_microsoft.resourcehealth_healthevent_updated_action", "succeeded", 1),
            ("activity_microsoft.authorization_policies_audit_action", "succeeded", 1),
            ("activity_microsoft.insights_autoscalesettings_scaleup_action", "succeeded", 1),
            ("activity_microsoft.compute_virtualmachines_write", "started", 1),
            ("activity_microsoft.compute_virtualmachines_write", "failed", -1),
            ("activity_microsoft.compute_virtualmachines_write", "succeeded", 1),
            ("activity_microsoft.compute_virtualmachines_restart_action", "succeeded", 1),
            ("arm_change_delete", "ok", -1),
        ]
        .into_iter()
        .enumerate()
        {
            db.query(&format!(
                "INSERT INTO azure_telemetry_series \
                   (subscription_id, resource_id, resource_type, metric_or_change_concept, valid_at, value, status_tag) \
                 VALUES ('sub-1', 'r{index}', 't', '{concept}', NOW() - INTERVAL '1 hour', {value}, '{status}')"
            ))
            .await;
        }
        let now = db.scalar("SELECT (EXTRACT(EPOCH FROM NOW()) * 1000)::bigint::text").await.parse().expect("time");
        let mut client = fdai_http_runtime::pg_adapter::PgWireClient::connect(&db.cfg).await.expect("connection");
        let telemetry = crate::temporal_causal_pairs::read_telemetry(&mut client, now).await.expect("read");
        let changed: Vec<&str> = telemetry
            .resources
            .iter()
            .filter(|(_, series)| series["config_change_event"].iter().any(|point| point.value > 0.0))
            .map(|((_, resource), _)| resource.as_str())
            .collect();
        assert_eq!(changed, ["r6", "r7", "r8"]);
        assert_eq!(telemetry.resources.len(), 3);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn only_a_guard_that_is_off_is_a_gap() {
    with_test_database(|db| async move {
        db.query(
            "INSERT INTO ontology_resource (id, object_type, properties) VALUES \
               ('/s/fixed', 'Resource', '{\"type\": \"kubernetes-cluster\", \"properties\": {\"agentPoolProfiles\": [{\"enableAutoScaling\": false}]}}'), \
               ('/s/scales', 'Resource', '{\"type\": \"kubernetes-cluster\", \"properties\": {\"agentPoolProfiles\": [{\"enableAutoScaling\": true}]}}'), \
               ('/s/vm', 'Resource', '{\"type\": \"compute.vm\", \"properties\": {}}'), \
               ('/s/vault', 'Resource', '{\"type\": \"secret-store\", \"properties\": {}}')",
        )
        .await;
        // An older version called every guard that it could not read a gap.
        db.query(
            "INSERT INTO preventive_guard_gaps (subscription_id, resource_id, resource_type, failure_class, missing_guard, reason) VALUES \
               ('default', '/s/vm', 'compute.vm', 'compute_liveness_failure', 'azure_health_probe_and_availability_alert', \
                'resource shares failure_class=compute_liveness_failure without required guard azure_health_probe_and_availability_alert'), \
               ('sub', '/s/vm', 'compute.vm', 'compute_liveness_failure', 'azure_health_probe_and_availability_alert', 'change_risk_prediction:vm_power_off')",
        )
        .await;
        pass(&db, test_time(&db).await).await;
        let open = "SELECT string_agg(resource_id || ' ' || split_part(reason, ':', 1), ', ' ORDER BY resource_id) \
                    FROM preventive_guard_gaps WHERE resolved_at IS NULL";
        assert_eq!(
            db.scalar(open).await,
            "/s/fixed resource has failure_class=capacity_exhaustion_failure and its settings show that guard \
             azure_capacity_watermark_and_autoscale_guard is off, /s/vm change_risk_prediction"
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn many_recorded_changes_leave_room_for_measured_values() {
    with_test_database(|db| async move {
        let now = test_time(&db).await;
        let mut random = Random(7);
        let cpu = random.series(30.0, 95.0);
        let latency: Vec<f64> =
            (0..STEPS).map(|t| 100.0 + 8.0 * before(&cpu, t) + 10.0 * random.next()).collect();
        measure(&db, now, "/s/app", "requests_total", &random.series(100.0, 9_000.0)).await;
        measure(&db, now, "/s/app", "percentage_cpu", &cpu).await;
        measure(&db, now, "/s/app", "latency_ms", &latency).await;
        // More series of changes than the limit for measured values.
        db.query(
            "INSERT INTO azure_telemetry_series \
               (subscription_id, resource_id, resource_type, metric_or_change_concept, valid_at, value, status_tag) \
             SELECT 'sub-1', '/s/changed-' || n, 't', 'activity_microsoft.compute_availabilitysets_write', \
                    NOW() - INTERVAL '1 hour', 1, 'succeeded' FROM generate_series(1, 2000) n",
        )
        .await;
        let stats = pass(&db, now).await;
        assert_eq!((stats.series_omitted, stats.pairs_omitted), (0, 0));
        assert_eq!(
            supported(&db).await,
            [
                "cross_domain_temporal_causes: cpu_saturation -> latency_degradation 300",
                "temporal_causes: cpu_saturation -> latency_degradation 300",
            ]
        );
        // The change of an availability set is a change, not a drop of availability.
        let concepts = "SELECT coalesce(string_agg(DISTINCT cause_concept, ' '), '') FROM causal_edge_evidence \
                        WHERE cause_concept IN ('availability_drop', 'config_change_event')";
        assert_eq!(db.scalar(concepts).await, "config_change_event");
    })
    .await;
}
