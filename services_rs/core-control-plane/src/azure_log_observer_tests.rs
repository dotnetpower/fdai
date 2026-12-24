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
    let events = parse_activity_log_events(&act_json, "sub-1");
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
    let parsed = parse_azure_metric_sample(&metric_json);
    assert_eq!(parsed.unit, "Percent");
    assert_eq!(parsed.points, 2);
    assert_eq!(parsed.latest_value, Some(22.25));
    assert_eq!(parsed.latest_timestamp, "2026-11-29T00:45:00Z");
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
