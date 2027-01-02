// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::metrics::parse_azure_metric_sample;
use super::*;

#[test]
fn azure_url_allowlist_blocks_non_azure_hosts() {
    assert!(is_allowed_azure_url(
        "https://api.loganalytics.io/v1/workspaces/abc/query"
    ));
    assert!(is_allowed_azure_url(
        "https://management.azure.com/subscriptions/abc/providers/Microsoft.Insights/eventtypes/management/values"
    ));
    assert!(is_allowed_azure_url("https://amw-shop-abcd.koreacentral.prometheus.monitor.azure.com/api/v1/query_range?query=up"));
    assert!(!is_allowed_azure_url("https://evil.example.com/x.prometheus.monitor.azure.com/api/v1/query"));
    assert!(!is_allowed_azure_url("https://evil.example.com@x.prometheus.monitor.azure.com/api/v1/query"));
    assert!(!is_allowed_azure_url("http://169.254.169.254/metadata"));
    assert!(!is_allowed_azure_url("https://evil.example.com/v1/workspaces/abc/query"));
}

#[test]
fn parse_log_analytics_and_activity_payloads() {
    let log_json = json!({
        "tables": [{
            "name": "PrimaryResult",
            "rows": [
                ["AzureActivity", 12, 1],
                ["ContainerLogV2", 45, 0]
            ]
        }]
    });
    let (tot, errs, tables) = parse_log_analytics_summary(&log_json);
    assert_eq!(tot, 57);
    assert_eq!(errs, 1);
    assert_eq!(tables.len(), 2);

    let act_json = json!({
        "value": [{
            "eventDataId": "evt-001",
            "operationName": { "value": "Microsoft.Compute/virtualMachines/write" },
            "status": { "value": "Succeeded" },
            "resourceId": "/subscriptions/sub-1/resourceGroups/rg-demo/providers/Microsoft.Compute/virtualMachines/vm-1",
            "resourceType": { "value": "Microsoft.Compute/virtualMachines" },
            "eventTimestamp": "2026-11-29T00:10:00Z",
            "level": "Informational"
        }]
    });
    let events = parse_activity_log_events(&act_json, "sub-1", false);
    assert_eq!(events.len(), 1);
    assert!(events[0].resource_id.contains("/resource-group/rg-demo/"));
    assert_eq!(events[0].operation, "Microsoft.Compute/virtualMachines/write");

    let metric_json = json!({
        "value": [{
            "unit": "Percent",
            "timeseries": [{
                "data": [
                    { "timeStamp": "2026-11-29T00:40:00Z", "average": 14.5 },
                    { "timeStamp": "2026-11-29T00:45:00Z", "average": 22.25 }
                ]
            }]
        }]
    });
    let parsed = parse_azure_metric_sample("compute.vm", "Percentage CPU", &metric_json);
    assert_eq!(parsed.unit, "Percent");
    assert_eq!(parsed.points, 2);
    assert_eq!(parsed.latest_value, Some(22.25));
    assert_eq!(parsed.latest_timestamp, "2026-11-29T00:45:00Z");
}

#[test]
fn one_act_raises_one_alert_and_an_unread_subscription_still_raises_it() {
    let record = |operation: &str, status: &str| {
        json!({
            "eventDataId": format!("{operation}-{status}"), "operationName": { "value": operation },
            "status": { "value": status }, "level": "Informational", "eventTimestamp": "2026-12-26T00:01:00Z",
            "resourceId": "/subscriptions/s/resourceGroups/rg/providers/Microsoft.X/y/z"
        })
    };
    let hits = |operation: &str, controls_judge: bool| {
        let records = ["Started", "Accepted", "Succeeded", "Failed", "Canceled"].map(|s| record(operation, s));
        parse_activity_log_events(&json!({ "value": records }), "s", controls_judge)
            .iter()
            .filter(|ev| !ev.threat_hits().is_empty())
            .map(|ev| ev.operation_status.clone())
            .collect::<Vec<_>>()
    };
    let grant = "Microsoft.Authorization/roleAssignments/write";
    let peering = "Microsoft.Network/virtualNetworks/virtualNetworkPeerings/write";
    // A control reads the granted role, so the operation name adds nothing.
    assert!(hits(grant, true).is_empty());
    // No control reads this subscription, or no control knows the operation.
    assert_eq!(hits(grant, false), ["Succeeded"]);
    assert_eq!(hits(peering, true), ["Succeeded"]);
}

#[test]
fn an_outage_event_passes_while_controls_judge_the_subscription() {
    let event = json!({ "value": [{
        "eventDataId": "h", "operationName": { "value": "Microsoft.Resourcehealth/healthevent/Activated/action" },
        "status": { "value": "Active" }, "level": "Critical",
        "resourceId": "/subscriptions/s/resourceGroups/rg/providers/Microsoft.Compute/virtualMachines/vm"
    }] });
    assert!(parse_activity_log_events(&event, "s", true)[0].raises_alerts());
}

fn metric_response(unit: &str, sample: Value) -> Value {
    json!({ "value": [{ "unit": unit, "timeseries": [{ "data": [sample] }] }] })
}

#[test]
fn a_count_is_read_as_the_sum_and_a_level_as_the_average() {
    let time = "2026-12-26T00:00:00Z";
    let sample = json!({ "timeStamp": time, "average": 1.0, "maximum": 3.0, "total": 420.0, "count": 400.0 });
    for (kind, metric, expected) in [
        ("compute.web-app", "Http5xx", 420.0),
        ("object-storage", "Transactions", 420.0),
        ("network.application-gateway", "TotalRequests", 420.0),
        ("nosql-database", "TotalRequests", 400.0),
        ("secret-store", "ServiceApiHit", 400.0),
        ("cache", "errors", 3.0),
        ("postgresql-server", "active_connections", 1.0),
        ("service-bus-namespace", "DeadletteredMessages", 1.0),
    ] {
        let parsed = parse_azure_metric_sample(kind, metric, &metric_response("Count", sample.clone()));
        assert_eq!(parsed.latest_value, Some(expected), "{kind} {metric}");
        assert_eq!(parsed.series_points, [(time.to_string(), expected)]);
    }
    // The values of the backup health events are codes.
    let coded = json!({ "timeStamp": time, "average": 4_294_967_296.0_f64, "total": 8_589_934_592.0_f64, "count": 2.0 });
    let parsed = parse_azure_metric_sample("backup-vault", "BackupHealthEvent", &metric_response("Count", coded));
    assert_eq!(parsed.latest_value, Some(2.0));
    // A sum that Azure did not send is missing, not the size of one sample.
    let average_only = metric_response("Count", json!({ "timeStamp": time, "average": 1.0 }));
    assert_eq!(parse_azure_metric_sample("compute.web-app", "Requests", &average_only).latest_value, None);
}

#[test]
fn a_response_time_in_seconds_is_stored_in_milliseconds() {
    let read = |metric: &str, unit: &str| {
        let sample = json!({ "timeStamp": "2026-12-26T00:00:00Z", "average": 9.5 });
        let parsed = parse_azure_metric_sample("compute.web-app", metric, &metric_response(unit, sample));
        (parsed.latest_value, parsed.series_points[0].1, parsed.unit)
    };
    assert_eq!(read("AverageResponseTime", "Seconds"), (Some(9_500.0), 9_500.0, String::from("MilliSeconds")));
    assert_eq!(read("ServiceApiLatency", "MilliSeconds").0, Some(9.5));
    assert_eq!(read("WatermarkDelay", "Seconds"), (Some(9.5), 9.5, String::from("Seconds")));
    let stress = crate::telemetry_concept_map::normalize_metric_stress("AverageResponseTime", 9_500.0);
    assert!(stress >= 0.90, "{stress}");
}

#[test]
fn jwt_exp_parser_and_auth_error_classifier_prevent_stale_token_loops() {
    assert!(is_auth_token_error(
        r#"http 401: {"error":{"code":"ExpiredAuthenticationToken"}}"#
    ));
    assert!(is_auth_token_error(
        r#"http 403: {"error":{"code":"InvalidTokenError","message":"The provided authentication is not valid"}}"#
    ));
    assert!(!is_auth_token_error("http 429: too many requests"));
    assert!(!is_auth_token_error("http request timed out"));

    // {"exp":1800000600} -> base64url = eyJleHAiOjE4MDAwMDA2MDB9
    let jwt = "eyJhbGciOiJSUzI1NiJ9.eyJleHAiOjE4MDAwMDA2MDB9.sig";
    assert_eq!(parse_jwt_exp_unix_secs(jwt), Some(1_800_000_600));
    // 600s remaining minus 120s safety margin = 480s (< 25m cap)
    assert_eq!(
        compute_token_cache_ttl(jwt, 1_800_000_000),
        Duration::from_secs(480)
    );
    // Already within 120s of expiry -> do not cache
    assert_eq!(
        compute_token_cache_ttl(jwt, 1_800_000_500),
        Duration::ZERO
    );
    // Far-future exp -> capped at TOKEN_CACHE_TTL
    assert_eq!(
        compute_token_cache_ttl(jwt, 1_799_990_000),
        TOKEN_CACHE_TTL
    );
}
