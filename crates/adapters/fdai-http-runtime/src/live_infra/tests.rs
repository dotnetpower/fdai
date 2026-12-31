// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;

#[test]
fn normalizes_kafka_stage_and_change_events() {
    let stage_raw = br#"{"event_id":"e1","correlation_id":"c1","stage":"gate","phase":"done","ts":"2026-11-25T00:00:00Z"}"#;
    let out = normalize_kafka_record_to_stage_event("fdai.pipeline.stages", 0, 5, stage_raw);
    assert_eq!(out["stage"], "gate");
    assert_eq!(out["phase"], "done");
    assert_eq!(out["source"], "runtime-observed");

    let chg_raw = br#"{"id":"chg-1","action_kind":"rca.hypothesis"}"#;
    let out2 = normalize_kafka_record_to_stage_event("fdai.change.events", 1, 9, chg_raw);
    assert_eq!(out2["stage"], "verify");
    assert_eq!(out2["phase"], "done");
    assert_eq!(out2["source"], "runtime-observed");
}

#[test]
fn parses_query_params_safely() {
    let p = parse_query_params("limit=25&q=managed+identity&cursor=86200");
    assert_eq!(p.get("limit").map(String::as_str), Some("25"));
    assert_eq!(p.get("q").map(String::as_str), Some("managed identity"));
    assert_eq!(p.get("cursor").map(String::as_str), Some("86200"));
}

#[test]
fn builds_rules_catalog_snapshot_summary_and_filters() {
    let raw = r#"[
        {"id":"r-1","resource_type":"azure.storage","severity":"critical","category":"security","source":"mcsb","origin":"collected","title":"Storage TLS"},
        {"id":"r-2","resource_type":"azure.aks","severity":"medium","category":"reliability","source":"wara","origin":"active","title":"AKS Availability"},
        {"id":"r-3","resource_type":"azure.storage","severity":"low","category":"cost","source":"wara","origin":"collected","title":"Idle Blob"}
    ]"#;
    let snap = build_rules_catalog_snapshot("fdai|2026-11-29|100".to_string(), raw);
    assert_eq!(snap.summary.total, 3);
    assert_eq!(snap.summary.resource_type_count, 2);
    assert_eq!(snap.summary.by_origin.get("active").copied(), Some(1));
    assert_eq!(snap.summary.by_origin.get("collected").copied(), Some(2));
    assert_eq!(snap.severity_by_id.get("r-1").map(String::as_str), Some("critical"));

    let empty_ov = BTreeMap::new();
    // origin=active includes critical/high mandatory rules even when raw origin is collected
    let active_matches: Vec<&str> = snap
        .rules
        .iter()
        .zip(snap.search_blobs_lower.iter())
        .filter(|(r, blob)| {
            rule_matches_query_filters(
                r,
                blob,
                Some("active"),
                None,
                None,
                None,
                None,
                &empty_ov,
                None,
            )
        })
        .filter_map(|(r, _)| r.get("id").and_then(Value::as_str))
        .collect();
    assert_eq!(active_matches, vec!["r-1", "r-2"]);

    let search_matches: Vec<&str> = snap
        .rules
        .iter()
        .zip(snap.search_blobs_lower.iter())
        .filter(|(r, blob)| {
            rule_matches_query_filters(
                r,
                blob,
                None,
                None,
                None,
                None,
                None,
                &empty_ov,
                Some("storage"),
            )
        })
        .filter_map(|(r, _)| r.get("id").and_then(Value::as_str))
        .collect();
    assert_eq!(search_matches, vec!["r-1", "r-3"]);

    // activation_state=enabled honors overrides BEFORE pagination
    let mut ov = BTreeMap::new();
    ov.insert(
        String::from("r-3"),
        StoredRuleActivation {
            rule_id: String::from("r-3"),
            severity: String::from("low"),
            mandatory_active: false,
            enabled: true,
            mode: String::from("Shadow"),
            updated_at: String::from("2026-11-29T00:00:00Z"),
            updated_by: String::from("owner"),
            reason: String::from("test"),
        },
    );
    let enabled_matches: Vec<&str> = snap
        .rules
        .iter()
        .zip(snap.search_blobs_lower.iter())
        .filter(|(r, blob)| {
            rule_matches_query_filters(
                r,
                blob,
                None,
                None,
                None,
                None,
                Some("enabled"),
                &ov,
                None,
            )
        })
        .filter_map(|(r, _)| r.get("id").and_then(Value::as_str))
        .collect();
    assert_eq!(enabled_matches, vec!["r-1", "r-2", "r-3"]);
    assert_eq!(clamp_filter_query(&"a".repeat(200)).len(), MAX_ONTOLOGY_FILTER_LEN);
}

#[test]
fn a_counted_resource_is_not_reported_as_ready_for_detection() {
    let coverage = part2::detection_coverage_json(12, 3, &[], "2026-12-26T00:00:00Z");
    assert_eq!((&coverage["counts"]["ready"], &coverage["counts"]["unknown"]), (&json!(0), &json!(12)));
    assert_eq!(coverage["analyzer_coverage"]["status"], "unavailable");
    assert!(coverage["analyzer_run"].is_null());
}

#[test]
fn a_resource_that_heimdall_judged_tells_what_is_missing() {
    let judged = |id: &str, telemetry: bool, detector_binding: bool| part2::JudgedResource {
        id: id.into(),
        name: id.into(),
        kind: "compute.vm".into(),
        known: fdai_agents::readiness::Dimensions {
            discovery: true,
            collector_configuration: telemetry,
            telemetry,
            detector_binding,
            pipeline_coverage: true,
            action_governance: true,
        },
    };
    let known = [judged("quiet", false, true), judged("seen", true, true), judged("no-rule", true, false)];
    let coverage = part2::detection_coverage_json(5, 0, &known, "2026-12-26T00:00:00Z");
    let counts = &coverage["counts"];
    assert_eq!([&counts["ready"], &counts["partial"], &counts["blocked"], &counts["unknown"]], [1, 1, 1, 2]);
    let named: Vec<_> = coverage["targets"].as_array().unwrap().iter().map(|t| (&t["resource_ref"], &t["missing"])).collect();
    assert_eq!(named, [
        (&json!("no-rule"), &json!(["detector_binding"])),
        (&json!("quiet"), &json!(["collector_configuration", "telemetry"])),
    ]);
}
