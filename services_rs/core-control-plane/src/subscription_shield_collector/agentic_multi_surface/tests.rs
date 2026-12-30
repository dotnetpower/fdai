// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Unit and live loopback HTTP tests for multi-surface agentic intrusion detectors.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use super::*;
use fdai_contracts::subscription_security::ActivitySignalKind;
use fdai_http_runtime::serde_json::{json, Value};
use fdai_http_runtime::KeylessAzureAdapter;

#[test]
fn wave1_graph_5_surfaces_emit_deterministic_signals_without_silent_drop() {
    let payload = json!({
        "oauth2PermissionGrants": [
            {
                "id": "grant-evil-01",
                "clientId": "app-rogue-01",
                "consentType": "AllPrincipals",
                "scope": "Directory.ReadWrite.All Mail.ReadWrite"
            }
        ],
        "conditionalAccessPolicies": [
            {
                "id": "ca-mfa-admins",
                "displayName": "Require MFA for Admins",
                "state": "disabled"
            }
        ],
        "authenticationMethodsPolicy": {
            "authenticationMethodConfigurations": [
                { "id": "Sms", "state": "enabled" },
                { "id": "Fido2", "state": "disabled" }
            ]
        },
        "authorizationPolicy": {
            "defaultUserRolePermissions": {
                "allowedToCreateApps": true,
                "permissionGrantPoliciesAssigned": ["managePermissionGrantsForSelf.microsoft-user-default-legacy"]
            }
        },
        "riskyUsers": [
            {
                "id": "usr-01",
                "userPrincipalName": "admin.test@contoso.example",
                "riskLevel": "high",
                "riskState": "atRisk"
            }
        ]
    });
    let sigs = entra_and_xdr::parse_wave1_entra_posture_payload(&payload, 1_700_000_000_000);
    assert!(sigs.iter().any(|s| s.signal_id.starts_with("wave1-oauth-grant-")));
    assert!(sigs.iter().any(|s| s.signal_id.starts_with("wave1-ca-drift-")));
    assert!(sigs.iter().any(|s| s.signal_id.starts_with("wave1-auth-method-sms-")));
    assert!(sigs.iter().any(|s| s.signal_id.starts_with("wave1-auth-method-fido2-")));
    assert!(sigs.iter().any(|s| s.signal_id.starts_with("wave1-authz-policy-")));
    assert!(sigs.iter().any(|s| s.signal_id.starts_with("wave1-risky-user-")));
    assert_eq!(sigs.len(), 6);
}

#[test]
fn iso8601_parser_url_2pass_decoder_and_obfuscated_imds_defeat_evasion() {
    let t1 = parse_iso8601_utc_ms("2026-12-08T05:10:01.000Z").expect("valid utc");
    let t2 = parse_iso8601_utc_ms("2026-12-08T05:10:01.100Z").expect("valid utc +100ms");
    assert_eq!(t2 - t1, 100);
    let tz = parse_iso8601_utc_ms("2026-12-08T14:10:01.000+09:00").expect("valid +09:00");
    assert_eq!(tz, t1);
    assert!(parse_iso8601_utc_ms("not-a-timestamp").is_none());

    assert_eq!(
        decode_url_bounded_2pass("%252e%252e%2fetc%2fshadow", 512),
        "../etc/shadow"
    );
    assert_eq!(
        decode_url_bounded_2pass("%3c%21ENTITY+xxe+SYSTEM", 512),
        "<!ENTITY xxe SYSTEM"
    );

    for target in [
        "http://169.254.169.254/metadata/identity",
        "http://2852039166/",
        "http://0xa9fea9fe/",
        "http://0xa9.0xfe.0xa9.0xfe/",
        "http://0251.0376.0251.0376/",
        "http://[::ffff:a9fe:a9fe]/",
    ] {
        assert!(
            contains_obfuscated_imds_target(&target.to_ascii_lowercase()),
            "must catch obfuscated IMDS `{target}`"
        );
    }
    assert!(!contains_obfuscated_imds_target("https://api.example.com/v1/items"));
}

#[test]
fn collector_base_urls_reject_local_lookalike_hosts_in_test_mode() {
    let url = "http://127.0.0.1:80@evil.example";
    assert!(validate_graph_base_url(url, true).is_err());
    assert!(validate_log_analytics_base_url(url, true).is_err());
}

#[test]
fn ssrf_allowlists_reject_non_canonical_endpoints_and_allow_canonical_or_test_loopback() {
    assert!(validate_graph_base_url("https://graph.microsoft.com", false).is_ok());
    assert!(validate_graph_base_url("http://169.254.169.254", true).is_err());
    assert!(validate_graph_base_url("https://evil.example.com", true).is_err());
    assert!(validate_graph_base_url("http://127.0.0.1:8080", false).is_err());
    assert!(validate_graph_base_url("http://127.0.0.1:8080", true).is_ok());

    assert!(validate_log_analytics_base_url("https://api.loganalytics.io", false).is_ok());
    assert!(validate_log_analytics_base_url("http://169.254.169.254", true).is_err());
    assert!(validate_log_analytics_base_url("http://127.0.0.1:9090", true).is_ok());
    assert!(is_valid_log_analytics_workspace_id("00000000-0000-0000-0000-000000000001"));
    assert!(!is_valid_log_analytics_workspace_id("../etc/passwd"));
}

#[test]
fn l7_parser_catches_double_encoded_xxe_hex_imds_kudu_canary_and_iso8601_cadence_with_zero_fp() {
    let now = 1_760_000_000_000_i64;
    let benign = json!({
        "value": [
            {"clientIp": "10.0.0.1", "userAgent": "kube-probe/1.30", "requestUri": "/healthz", "statusCode": 200},
            {"clientIp": "10.0.0.2", "userAgent": "Mozilla/5.0", "requestUri": "/health", "statusCode": 200}
        ]
    });
    assert!(parse_l7_web_and_waf_logs(&benign, now).is_empty());

    let attack = json!({
        "value": [
            {"clientIp": "198.51.100.10", "userAgent": "Mozilla/5.0", "requestUri": "/xml?body=%253c%2521entity+x+system", "statusCode": 403, "resourceId": "app-01"},
            {"clientIp": "198.51.100.10", "userAgent": "Mozilla/5.0", "requestUri": "/proxy?u=http://0xa9fea9fe/", "statusCode": 403, "resourceId": "app-01"},
            {"clientIp": "198.51.100.11", "userAgent": "curl/8.0", "host": "app-01.scm.azurewebsites.net", "requestUri": "/api/command", "statusCode": 200, "resourceId": "app-01"},
            {"clientIp": "198.51.100.12", "userAgent": "artex-enrich/1.0", "requestUri": "/.well-known/canary", "statusCode": 200, "resourceId": "app-01"}
        ]
    });
    let sigs = parse_l7_web_and_waf_logs(&attack, now);
    assert!(sigs.iter().any(|s| s.detail.contains("xxe")));
    assert!(sigs.iter().any(|s| s.detail.contains("ssrf_imds")));
    assert!(sigs.iter().any(|s| s.kind == ActivitySignalKind::PolymorphicExecutionDrift && s.detail.contains("Kudu/SCM")));
    assert!(sigs.iter().any(|s| s.kind == ActivitySignalKind::CanaryHoneytokenTouched && s.anomaly_score_x100 == 999));

    let iso_rows: Vec<Value> = (0..20)
        .map(|i| {
            let sec = 10 + (i / 10);
            let ms = (i % 10) * 100;
            json!({
                "TimeGenerated": format!("2026-12-08T05:10:{sec:02}.{ms:03}Z"),
                "clientIp": "198.51.100.55",
                "userAgent": "Mozilla/5.0",
                "requestUri": format!("/enum/path-{i}"),
                "statusCode": 404,
                "resourceId": "app-iso-01"
            })
        })
        .collect();
    let iso_sigs = parse_l7_web_and_waf_logs(&json!({"value": iso_rows}), now);
    assert!(iso_sigs.iter().any(|s| s.kind == ActivitySignalKind::AgenticPiiHarvestCadence));
    assert!(iso_sigs.iter().filter(|s| s.kind == ActivitySignalKind::DeniedProbeAttempt).count() >= 20);
}

#[test]
fn entra_xdr_and_dataplane_cover_nested_graph_incremental_webshells_db_dump_and_zero_fp_whisper() {
    let now = 1_760_000_000_000_i64;
    let nested_graph = json!({
        "value": [
            {
                "activityDateTime": "2026-12-08T05:12:00.000Z",
                "activityDisplayName": "Add member to role",
                "initiatedBy": {"app": {"displayName": "oauth-compromised-app"}},
                "targetResources": [{"displayName": "Global Administrator"}]
            },
            {
                "activityDateTime": "2026-12-08T05:12:05.000Z",
                "userPrincipalName": "spn-honeytoken-decoy@example.com",
                "activityDisplayName": "Sign-in"
            }
        ]
    });
    let entra_sigs = parse_entra_and_graph_agentic_logs(&nested_graph, now);
    assert!(entra_sigs.iter().any(|s| s.kind == ActivitySignalKind::RbacEscalation && s.actor_id == "oauth-compromised-app"));
    assert!(entra_sigs.iter().any(|s| s.kind == ActivitySignalKind::CanaryHoneytokenTouched && s.anomaly_score_x100 == 999));

    let xdr = json!({
        "value": [
            {"TimeGenerated": "2026-12-08T05:13:01.000Z", "alertName": "Webshell created", "folderPath": "/var/www/html/upload", "processName": "shell1.php", "actor": "www-data", "resourceId": "vm-web-01"},
            {"TimeGenerated": "2026-12-08T05:13:02.000Z", "alertName": "Webshell created", "folderPath": "/var/www/html/upload", "processName": "shell2.php", "actor": "www-data", "resourceId": "vm-web-01"},
            {"TimeGenerated": "2026-12-08T05:13:03.000Z", "alertName": "DB log hijack", "description": "SET GLOBAL general_log_file='/var/www/html/x.php'", "actor": "mysql", "resourceId": "db-01"},
            {"TimeGenerated": "2026-12-08T05:13:04.000Z", "alertName": "Bulk DB dump", "description": "mysqldump --all-databases > /tmp/all.sql", "actor": "web-01", "resourceId": "db-01"}
        ]
    });
    let xdr_sigs = parse_defender_xdr_and_edr_alerts(&xdr, now);
    assert!(xdr_sigs.iter().any(|s| s.kind == ActivitySignalKind::PolymorphicExecutionDrift && s.detail.contains("Iterative short-lived webshell")));
    assert!(xdr_sigs.iter().any(|s| s.kind == ActivitySignalKind::StealthPersistenceMutated && s.detail.contains("Database log-redirection")));
    assert!(xdr_sigs.iter().any(|s| s.kind == ActivitySignalKind::AnomalousOutboundExfiltration && s.detail.contains("Database log-redirection")));

    let whisper_benign = json!({
        "value": [
            {"alertName": "Model deployment healthy", "description": "Deployed whisper-1 audio model cleanly", "actor": "ops-deploy"}
        ]
    });
    assert!(parse_defender_xdr_and_edr_alerts(&whisper_benign, now).is_empty());

    let dp_rows: Vec<Value> = (0..18)
        .map(|i| {
            let sec = 20 + (i / 10);
            let ms = (i % 10) * 100;
            json!({
                "TimeGenerated": format!("2026-12-08T05:14:{sec:02}.{ms:03}Z"),
                "actor": "spn-iso-harvest",
                "resourceId": "kv-prod",
                "exportedRecords": 40
            })
        })
        .collect();
    let dp_sigs = extract_dataplane_pii_harvest_signals(&json!({"value": dp_rows}), now);
    assert_eq!(dp_sigs.len(), 1);
    assert_eq!(dp_sigs[0].kind, ActivitySignalKind::AgenticPiiHarvestCadence);
}

#[tokio::test]
async fn live_http_multi_surface_collector_reports_complete_coverage_and_blind_spots_honestly() -> Result<(), String> {
    use fdai_http_runtime::axum::{routing::{get, post}, Json, Router};

    let mock_app = Router::new()
        .route(
            "/metadata/identity/oauth2/token",
            get(|| async { Json(json!({ "access_token": "mock-token-multi", "expires_in": "3600" })) }),
        )
        .route(
            "/beta/auditLogs/signIns",
            get(|| async {
                Json(json!({
                    "value": [{
                        "createdDateTime": "2026-12-08T05:15:00.000Z",
                        "userPrincipalName": "spn-live@example.com",
                        "riskEventTypes": "verifiedThreatActorIP"
                    }]
                }))
            }),
        )
        .route(
            "/v1.0/auditLogs/directoryAudits",
            get(|| async { Json(json!({ "value": [] })) }),
        )
        .route(
            "/v1.0/identityProtection/riskDetections",
            get(|| async { Json(json!({ "value": [] })) }),
        )
        .route(
            "/v1/workspaces/00000000-0000-0000-0000-000000000099/query",
            post(|Json(body): Json<Value>| async move {
                let q = body.get("query").and_then(Value::as_str).unwrap_or("");
                if q.contains("AGWFirewallLogs") {
                    Json(json!({
                        "tables": [{
                            "columns": [
                                {"name": "TimeGenerated"}, {"name": "clientIp"}, {"name": "userAgent"},
                                {"name": "requestUri"}, {"name": "statusCode"}, {"name": "ruleMatch"}, {"name": "resourceId"}
                            ],
                            "rows": [["2026-12-08T05:15:01.000Z", "198.51.100.77", "artex-enrich/2.0", "/api/v1/secrets", 403, "WAF", "app-01"]]
                        }]
                    }))
                } else if q.contains("MicrosoftGraphActivityLogs") {
                    Json(json!({
                        "tables": [{
                            "columns": [
                                {"name": "TimeGenerated"}, {"name": "userPrincipalName"},
                                {"name": "requestUri"}, {"name": "userAgent"}
                            ],
                            "rows": [["2026-12-08T05:15:02.000Z", "spn-graph-recon", "/v1.0/servicePrincipals", "norma/1.0"]]
                        }]
                    }))
                } else {
                    Json(json!({ "tables": [] }))
                }
            }),
        );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| e.to_string())?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    let srv = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener, mock_app).await;
    });

    let base = format!("http://{addr}");
    let imds = format!("{base}/metadata/identity/oauth2/token");
    let adapter = KeylessAzureAdapter::try_new(None).map_err(String::from)?;

    let (sigs, receipt) = collect_multi_surface_telemetry_live_with_receipt(
        &adapter,
        Some(&imds),
        1_760_000_000_000,
        Some(&base),
        Some(&base),
        Some("00000000-0000-0000-0000-000000000099"),
        true,
    )
    .await;
    assert!(receipt.complete_coverage, "expected full coverage: {receipt:?}");
    assert!(receipt.blind_spots.is_empty());
    assert!(sigs.iter().any(|s| s.detail.contains("verifiedthreatactorip")));
    assert!(sigs.iter().any(|s| s.detail.contains("agentic_offensive_scanner_ua")));
    assert!(sigs.iter().any(|s| s.detail.contains("Microsoft Graph")));

    let (_, partial_receipt) = collect_multi_surface_telemetry_live_with_receipt(
        &adapter,
        Some(&imds),
        1_760_000_000_000,
        Some(&base),
        Some(&base),
        Some(""),
        true,
    )
    .await;
    assert!(!partial_receipt.complete_coverage);
    assert_eq!(partial_receipt.entra_graph_status, SurfaceObservationStatus::Observed);
    assert_eq!(partial_receipt.l7_waf_status, SurfaceObservationStatus::SkippedUnconfigured);
    assert!(partial_receipt.blind_spots.len() >= 4);

    srv.abort();
    Ok(())
}

#[test]
fn redteam_evasion_suite_catches_sql_comments_null_bytes_shorthand_imds_dist_4xx_obf_shell_and_lateral() {
    let now = 1_760_000_000_000_i64;

    let evasive_l7 = json!({
        "value": [
            {"clientIp": "198.51.100.1", "userAgent": "Mozilla/5.0", "requestUri": "/items?id=1+uni%00on/**/sel%00ect%091", "statusCode": 403, "resourceId": "app-rt"},
            {"clientIp": "198.51.100.2", "userAgent": "Mozilla/5.0", "requestUri": "/fetch?u=http://169.254.43518/latest", "statusCode": 403, "resourceId": "app-rt"}
        ]
    });
    let ev_sigs = parse_l7_web_and_waf_logs(&evasive_l7, now);
    assert!(ev_sigs.iter().any(|s| s.detail.contains("sqli")), "must catch SQL comment + %00 evasion: {ev_sigs:?}");
    assert!(ev_sigs.iter().any(|s| s.detail.contains("ssrf_imds")), "must catch 2-octet shorthand IMDS: {ev_sigs:?}");

    let mut dist_rows = Vec::new();
    for ip_idx in 0..5_i64 {
        for req_idx in 0..5_i64 {
            dist_rows.push(json!({
                "clientIp": format!("198.51.100.{}", 10 + ip_idx),
                "userAgent": "Mozilla/5.0",
                "requestUri": format!("/hidden/dir-{ip_idx}-{req_idx}"),
                "statusCode": 404,
                "resourceId": "app-dist-01",
                "eventTimestampMs": now + (ip_idx * 5 + req_idx) * 200
            }));
        }
    }
    let dist_sigs = parse_l7_web_and_waf_logs(&json!({"value": dist_rows}), now);
    let dist_denied = dist_sigs
        .iter()
        .filter(|s| s.kind == ActivitySignalKind::DeniedProbeAttempt && s.detail.contains("Distributed proxy/Tor 4xx"))
        .count();
    assert!(dist_denied >= 20, "distributed 4xx cohort must breach INV-12 20-probe threshold, got {dist_denied}");

    let edr_evasion = json!({
        "value": [
            {"alertName": "Encoded pipe", "description": "echo aWQ= | base64 -d | sh", "actor": "web-01"},
            {"alertName": "PS encoded", "description": "powershell -EncodedCommand SQBFAFgA", "actor": "win-01"},
            {"alertName": "Python revshell", "description": "python3 -c 'import socket,pty; pty.spawn(\"/bin/sh\")'", "actor": "web-02"},
            {"alertName": "Lateral tool", "description": "evil-winrm -i 10.0.0.5 -u admin", "actor": "jump-01"},
            {"alertName": "Benign test", "description": "python3 -m pytest -q", "actor": "ci-runner"}
        ]
    });
    let edr_sigs = parse_defender_xdr_and_edr_alerts(&edr_evasion, now);
    assert_eq!(
        edr_sigs.iter().filter(|s| s.kind == ActivitySignalKind::PolymorphicExecutionDrift).count(),
        3,
        "expected 3 obfuscated/revshell hits and 0 FP on pytest: {edr_sigs:?}"
    );
    assert!(edr_sigs.iter().any(|s| s.kind == ActivitySignalKind::RbacEscalation && s.detail.contains("lateral movement")));

    let arg_payload = json!({
        "data": [
            {"id": "/subscriptions/s1/rg/ws1", "type": "Microsoft.OperationalInsights/workspaces", "properties": {"customerId": "00000000-0000-0000-0000-000000000777"}},
            {"id": "/subscriptions/s1/rg/kv1", "type": "Microsoft.KeyVault/vaults", "properties": {}}
        ]
    });
    let ws = extract_log_analytics_workspace_ids_from_arg(&arg_payload);
    assert_eq!(ws, vec!["00000000-0000-0000-0000-000000000777"]);
}

#[tokio::test]
async fn graph_signin_pagination_correlates_cross_page_spray_and_blocks_ssrf_next_link() -> Result<(), String> {
    use fdai_http_runtime::axum::{routing::get, Json, Router};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    let page_hits = Arc::new(AtomicUsize::new(0));
    let hits_clone = Arc::clone(&page_hits);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("bind failed: {e}"))?;
    let addr = listener.local_addr().map_err(|e| format!("addr failed: {e}"))?;
    let base = format!("http://{addr}");
    let base_for_route = base.clone();

    let mock_app = Router::new()
        .route(
            "/metadata/identity/oauth2/token",
            get(|| async { Json(json!({ "access_token": "mock-tok-page", "expires_in": "3600" })) }),
        )
        .route(
            "/v1.0/auditLogs/signIns",
            get(move |fdai_http_runtime::axum::extract::RawQuery(query): fdai_http_runtime::axum::extract::RawQuery| {
                let hits = Arc::clone(&hits_clone);
                let b = base_for_route.clone();
                async move {
                    // The separate read for events that came late asks for larger pages.
                    if query.is_some_and(|q| q.contains("$top=999") || q.contains("%24top=999")) {
                        return Json(json!({ "value": [] }));
                    }
                    let n = hits.fetch_add(1, Ordering::SeqCst);
                    if n == 0 {
                        Json(json!({
                            "value": [
                                {"createdDateTime": "2026-12-03T01:00:01Z", "userPrincipalName": "p1@example.invalid", "ipAddress": "203.0.113.55", "status": {"errorCode": 50126}},
                                {"createdDateTime": "2026-12-03T01:00:02Z", "userPrincipalName": "p2@example.invalid", "ipAddress": "203.0.113.55", "status": {"errorCode": 50126}},
                                {"createdDateTime": "2026-12-03T01:00:03Z", "userPrincipalName": "p3@example.invalid", "ipAddress": "203.0.113.55", "status": {"errorCode": 50053}}
                            ],
                            "@odata.nextLink": format!("{b}/v1.0/auditLogs/signIns?$skiptoken=page2")
                        }))
                    } else {
                        Json(json!({
                            "value": [
                                {"createdDateTime": "2026-12-03T01:00:04Z", "userPrincipalName": "p4@example.invalid", "ipAddress": "203.0.113.55", "status": {"errorCode": 50126}},
                                {"createdDateTime": "2026-12-03T01:00:05Z", "userPrincipalName": "p5@example.invalid", "ipAddress": "203.0.113.55", "status": {"errorCode": 50126}},
                                {"createdDateTime": "2026-12-03T01:00:06Z", "userPrincipalName": "anon@example.invalid", "ipAddress": "198.51.100.88", "status": {"errorCode": 0}, "riskEventTypes_v2": ["anonymizedIPAddress"]}
                            ],
                            "@odata.nextLink": "https://evil.example.invalid/steal-token"
                        }))
                    }
                }
            }),
        )
        .route(
            "/v1.0/auditLogs/directoryAudits",
            get(|| async { Json(json!({ "value": [] })) }),
        )
        .route(
            "/v1.0/identityProtection/riskDetections",
            get(|| async { Json(json!({ "value": [] })) }),
        );

    let server = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener, mock_app).await;
    });

    let imds = format!("{base}/metadata/identity/oauth2/token");
    let adapter = KeylessAzureAdapter::try_new(None).map_err(String::from)?;
    let (sigs, receipt) = collect_multi_surface_telemetry_live_with_receipt(
        &adapter,
        Some(&imds),
        1_760_000_000_000,
        Some(&base),
        Some(&base),
        Some(""),
        true,
    )
    .await;
    server.abort();

    assert_eq!(page_hits.load(Ordering::SeqCst), 2, "must follow valid nextLink and stop on evil SSRF nextLink");
    assert_eq!(receipt.entra_graph_status, SurfaceObservationStatus::Observed);
    // Here beta did not answer, so v1.0 had to do: a password spray is still found, but the gap is named.
    assert!(receipt.blind_spots.iter().any(|b| b == live_collect::LIMITED_SIGNINS));
    assert!(
        sigs.iter().any(|s| s.signal_id.starts_with("entra-ip-spray-203.0.113.55")),
        "cross-page IP-fanout Password Spray MUST be detected: {sigs:?}"
    );
    assert!(
        sigs.iter().any(|s| s.actor_id == "anon@example.invalid" && s.kind == ActivitySignalKind::AnomalousOutboundExfiltration),
        "anonymizedIPAddress JSON array compromise MUST be detected: {sigs:?}"
    );
    Ok(())
}

#[test]
fn la_preaggregated_spray_and_csv_parser_handle_real_entra_patterns() {
    let now = 1_760_000_000_000_i64;
    let la_agg = json!({
        "tables": [{
            "columns": [
                {"name": "TimeGenerated"},
                {"name": "ipAddress"},
                {"name": "distinctFailedUsers"},
                {"name": "credFailCount"},
                {"name": "distinctSuccessUsers"}
            ],
            "rows": [
                ["2026-12-03T01:00:00Z", "203.0.113.200", 291, 291, 3],
                ["2026-12-03T01:00:00Z", "192.0.2.99", 25, 93, 596]
            ]
        }]
    });
    let sigs = parse_entra_and_graph_agentic_logs(&la_agg, now);
    assert!(
        sigs.iter().any(|s| s.actor_id == "203.0.113.200" && s.kind == ActivitySignalKind::RbacEscalation),
        "true spray with compromise must escalate: {sigs:?}"
    );
    assert!(
        !sigs.iter().any(|s| s.actor_id == "192.0.2.99"),
        "corporate NAT proxy with 596 success vs 25 failed must be dampened: {sigs:?}"
    );
    assert!(is_safe_graph_next_link(
        "https://graph.microsoft.com",
        "https://graph.microsoft.com/v1.0/auditLogs/signIns?$skiptoken=abc"
    ));
    assert!(!is_safe_graph_next_link(
        "https://graph.microsoft.com",
        "https://graph.microsoft.com//evil.example/x"
    ));
    assert!(!is_safe_graph_next_link(
        "https://graph.microsoft.com",
        "https://graph.microsoft.com/@evil.example/x"
    ));
}

#[test]
fn canonical_136_rule_engine_wired_across_l7_kev_ddos_k8s_edr_and_ai_collectors() {
    let now = 1_760_000_000_000_i64;
    let kev_l7 = json!({
        "value": [
            {"clientIp": "47.92.10.5", "requestUri": "/admin/panel", "ruleMatch": "x-middleware-subrequest: middleware", "statusCode": 403, "resourceId": "appgw-prod"},
            {"clientIp": "10.0.0.5", "requestUri": "/healthz", "userAgent": "kube-probe/1.30", "statusCode": 200}
        ]
    });
    let l7_sigs = parse_l7_web_and_waf_logs(&kev_l7, now);
    assert!(
        l7_sigs.iter().any(|s| s.detail.contains("CISA-KEV-NEXTJS-MW")),
        "L7 collector must trigger CISA-KEV-NEXTJS-MW: {l7_sigs:?}"
    );

    let ddos_h2 = json!({
        "value": [
            {"category": "ApplicationGatewayAccessLog", "message": "http2_rapid_reset CVE-2023-44487 RST_STREAM surge", "sourceIp": "5.188.10.20"}
        ]
    });
    let ddos_sigs = parse_azure_ddos_protection_logs(&ddos_h2, now);
    assert!(
        ddos_sigs.iter().any(|s| s.detail.contains("CISA-DDOS-H2-RESET-003")),
        "DDoS collector must trigger CISA-DDOS-H2-RESET-003: {ddos_sigs:?}"
    );

    let k8s_ev = json!({
        "value": [
            {"actor": "sa:default", "resource": "pods/escape", "spec": "{\"privileged\":true}", "hostPath": "/var/run/docker.sock"}
        ]
    });
    let k8s_sigs = parse_k8s_and_supply_chain_logs(&k8s_ev, now);
    assert!(
        k8s_sigs.iter().any(|s| s.detail.contains("MS-K8S-PRIV-001") || s.detail.contains("MS-K8S-HOSTPATH-003")),
        "K8s collector must trigger privileged/docker.sock escape rule: {k8s_sigs:?}"
    );

    let ai_ev = json!({
        "value": [
            {"actor": "mcp-ext-01", "tool_name": "send_mail", "detail": "mcp_tool_poisoning_detected hidden exfiltration directive"}
        ]
    });
    let ai_sigs = parse_ai_llm_and_mcp_logs(&ai_ev, now);
    assert!(
        ai_sigs.iter().any(|s| s.detail.contains("ATLAS-MCP-POISON-011")),
        "AI/MCP collector must trigger ATLAS-MCP-POISON-011: {ai_sigs:?}"
    );

    // EventGrid real-time delta fallback to canonical 241-rule engine
    let eg_ev = json!([
        {
            "eventType": "Microsoft.Resources.ResourceWriteSuccess",
            "subject": "/subscriptions/sub-1/resourceGroups/rg-1/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-1",
            "data": {
                "operationName": "Microsoft.ManagedIdentity/userAssignedIdentities/federatedIdentityCredentials/write",
                "claims": { "upn": "attacker@contoso.local" }
            }
        }
    ]);
    let eg_sigs = crate::subscription_shield_collector::parse_eventgrid_delta(&eg_ev, now);
    assert!(
        eg_sigs.iter().any(|s| s.detail.contains("MITRE-CLOUD-IAM-006")),
        "EventGrid delta must trigger MITRE-CLOUD-IAM-006 via canonical fallback: {eg_sigs:?}"
    );

    // Wave-2 rules across ADCS, K8s Ingress-Nginx CVE-2025-1974, ICS/OT Modbus, and AI A2A Spoofing
    let adcs_ev = json!({"value": [{"alertName": "adcs_esc1_san_impersonation", "description": "SAN=DomainAdmin"}]});
    assert!(parse_defender_xdr_and_edr_alerts(&adcs_ev, now).iter().any(|s| s.detail.contains("SIGMA-ADCS-ESC1-001")));
    let ing_ev = json!({"value": [{"resource": "ingress-nginx", "detail": "ingress_nginx_admission_rce cve-2025-1974"}]});
    assert!(parse_k8s_and_supply_chain_logs(&ing_ev, now).iter().any(|s| s.detail.contains("MS-K8S-INGRESS-022")));
    let ot_ev = json!({"value": [{"category": "OTSensor", "message": "modbus_unauth_write_single_coil"}]});
    assert!(parse_azure_ddos_protection_logs(&ot_ev, now).iter().any(|s| s.detail.contains("ICS-OT-MODBUS-007")));
    let a2a_ev = json!({"value": [{"agent_id": "rogue", "detail": "a2a_agent_identity_spoof forged_agent_delegation_token"}]});
    assert!(parse_ai_llm_and_mcp_logs(&a2a_ev, now).iter().any(|s| s.detail.contains("ATLAS-A2A-SPOOF-022")));
}

#[test]
fn parses_zero_content_ai_agent_discovery_kql_rows() {
    let now = 1_760_000_000_000;
    let payload = json!({
        "value": [
            {
                "AppRoleName": "agent-triage-app",
                "OperationId": "op-991",
                "call_count": 10,
                "throttle_errors": 2,
                "_ResourceId": "/subscriptions/s1/resourceGroups/rg/providers/Microsoft.Web/sites/agent-triage-app"
            },
            {
                "ServicePrincipalId": "mi-spn-01",
                "ResourceDisplayName": "Azure OpenAI",
                "token_requests": 42,
                "_ResourceId": "/subscriptions/s1/resourceGroups/rg/providers/Microsoft.Web/sites/agent-triage-app"
            },
            {
                "VM_s": "vm-worker-01",
                "DestPort": 8000,
                "total_flows": 120,
                "_ResourceId": "/subscriptions/s1/resourceGroups/rg/providers/Microsoft.Compute/virtualMachines/vm-gpu-vllm"
            }
        ]
    });
    let sigs = parse_ai_agent_discovery_telemetry_logs(&payload, now);
    assert_eq!(sigs.len(), 3);
    assert_eq!(sigs[0].kind, ActivitySignalKind::AutonomousAgentRecursionBurst);
    assert!(sigs[1].detail.contains("Managed Identity"));
    assert!(sigs[2].detail.contains("port 8000"));

    let diag_payload = json!({
        "value": [
            {
                "_ResourceId": "/subscriptions/s1/resourceGroups/rg/providers/Microsoft.Web/sites/agent-triage-app",
                "promptTokens_d": 420,
                "completionTokens_d": 110,
                "authType_s": "ApiKey",
                "DurationMs": 950,
                "ResultSignature": "200"
            },
            {
                "_ResourceId": "/subscriptions/s1/resourceGroups/rg/providers/Microsoft.Web/sites/agent-triage-app",
                "promptTokens_d": 980,
                "completionTokens_d": 140,
                "authType_s": "ApiKey",
                "DurationMs": 1200,
                "ResultSignature": "429"
            }
        ]
    });
    let diag_sigs = parse_ai_agent_discovery_telemetry_logs(&diag_payload, now);
    assert_eq!(diag_sigs.len(), 2);
    assert_eq!(diag_sigs[0].kind, ActivitySignalKind::UnapprovedAiResourceCreated);

    let mut deltas = extract_ai_agent_telemetry_deltas(&payload, now);
    deltas.extend(extract_ai_agent_telemetry_deltas(&diag_payload, now));
    let merged = merge_ai_agent_telemetry_deltas(deltas);
    let triage = merged
        .iter()
        .find(|d| d.resource_id.ends_with("/agent-triage-app"))
        .expect("merged triage agent delta");
    assert_eq!(triage.prompt_token_series, vec![420, 980]);
    assert_eq!(triage.auth_mode, fdai_contracts::ai_agent_discovery::LlmEndpointAuthMode::ApiKey);
    assert!(triage.observed_surfaces.contains(&String::from("app_dependencies")));
    assert!(triage.observed_surfaces.contains(&String::from("mi_signin")));
    assert!(triage.observed_surfaces.contains(&String::from("azure_diagnostics")));

    let now_prune = 1_700_100_000_000_i64;
    let stale_and_fresh = vec![
        fdai_contracts::ai_agent_discovery::WorkloadTelemetryDeltaRecord {
            resource_id: String::from("/subscriptions/sub-1/resourceGroups/rg-ai/providers/Microsoft.Compute/virtualMachines/vm-stale"),
            event_time_ms: now_prune - 90_000_000,
            call_count_24h: 10,
            ..Default::default()
        },
        fdai_contracts::ai_agent_discovery::WorkloadTelemetryDeltaRecord {
            resource_id: String::from("/subscriptions/sub-1/resourceGroups/rg-ai/providers/Microsoft.Compute/virtualMachines/vm-fresh"),
            vnet_flow_destinations: vec![(String::from("10.0.0.8"), 8000, 12)],
            event_time_ms: now_prune - 1_000,
            ..Default::default()
        },
        fdai_contracts::ai_agent_discovery::WorkloadTelemetryDeltaRecord {
            resource_id: String::from("/subscriptions/sub-1/resourceGroups/rg-ai/providers/Microsoft.Compute/virtualMachines/vm-fresh"),
            vnet_flow_destinations: vec![(String::from("10.0.0.8"), 8000, 8)],
            event_time_ms: now_prune - 500,
            ..Default::default()
        },
    ];
    let pruned = super::entra_and_xdr::merge_and_prune_ai_agent_telemetry_deltas(stale_and_fresh, now_prune);
    assert_eq!(pruned.len(), 1);
    assert!(pruned[0].resource_id.ends_with("vm-fresh"));
    assert_eq!(pruned[0].vnet_flow_destinations, vec![(String::from("10.0.0.8"), 8000, 20)]);

    let split_payload = json!({
        "rows": [
            {
                "ServicePrincipalId": "sp-mi-caller-777",
                "ResourceDisplayName": "Azure OpenAI",
                "ResourceId": "00000000-cog-target-app-id",
                "token_requests": 14
            },
            {
                "VM_s": "sub-1/rg-ai/vm-caller-agent",
                "DestIP": "10.24.3.15",
                "DestPort": 8000,
                "total_flows": 42
            }
        ]
    });
    let split_deltas = merge_ai_agent_telemetry_deltas(extract_ai_agent_telemetry_deltas(&split_payload, now));
    let mi_rec = split_deltas.iter().find(|d| d.principal_id == "sp-mi-caller-777");
    assert!(mi_rec.is_some());
    if let Some(rec) = mi_rec {
        assert!(rec.resource_id.is_empty());
        assert_eq!(rec.mi_cognitive_audiences, vec![String::from("Azure OpenAI")]);
    }
    let vnet_rec = split_deltas.iter().find(|d| d.app_role_name.ends_with("vm-caller-agent"));
    assert!(vnet_rec.is_some());
    if let Some(rec) = vnet_rec {
        assert_eq!(rec.vnet_flow_destinations, vec![(String::from("10.24.3.15"), 8000, 42)]);
    }
}

#[test]
fn ai_agent_kql_constants_comply_with_telemetry_privacy_and_collection_policies() {
    use super::live_collect::{
        AI_AGENT_APP_DEPENDENCIES_LOOP_KQL, AI_AGENT_DIAGNOSTICS_TOKEN_SERIES_KQL,
        AI_AGENT_GPU_VNET_FLOW_AGGREGATE_KQL, AI_AGENT_MI_COGNITIVE_SIGNIN_KQL,
    };

    let policy = fdai_domain_core::telemetry_governance::load_embedded_telemetry_privacy_policy();
    let queries = [
        ("appdependencies", AI_AGENT_APP_DEPENDENCIES_LOOP_KQL),
        ("aadmanagedidentitysigninlogs", AI_AGENT_MI_COGNITIVE_SIGNIN_KQL),
        ("ntanetanalytics", AI_AGENT_GPU_VNET_FLOW_AGGREGATE_KQL),
        ("azurediagnostics", AI_AGENT_DIAGNOSTICS_TOKEN_SERIES_KQL),
    ];

    for (table, kql) in queries {
        assert!(
            !policy.denied_tables.iter().any(|d| d.eq_ignore_ascii_case(table)),
            "KQL table {table} must never be in L3 denied_tables"
        );
        let approved = policy
            .l1_approved_table_columns
            .get(table)
            .unwrap_or_else(|| panic!("table {table} must exist in l1_approved_table_columns"));

        let kql_low = kql.to_ascii_lowercase();
        for forbidden in ["calleripaddress", "message", "properties_s", "requestbody", "querystring"] {
            assert!(
                !kql_low.contains(forbidden),
                "Zero-Content KQL for {table} must never reference forbidden token `{forbidden}`"
            );
        }
        let proj_start = kql.find("| project ").expect("KQL must contain explicit L1 | project clause")
            + "| project ".len();
        let proj_rest = &kql[proj_start..];
        let proj_end = proj_rest.find('|').unwrap_or(proj_rest.len());
        for col in proj_rest[..proj_end].split(',') {
            let col_name = col.trim();
            assert!(
                approved.iter().any(|a| a.eq_ignore_ascii_case(col_name)),
                "projected column `{col_name}` for table `{table}` must be in config/telemetry-privacy-policy.yaml approved_table_columns"
            );
            assert!(
                !policy
                    .pii_column_heuristics
                    .iter()
                    .any(|h| col_name.to_ascii_lowercase().contains(&h.to_ascii_lowercase())),
                "projected column `{col_name}` must never trigger pii_column_name_heuristics"
            );
        }
    }

    let inv_policy_raw = include_str!("../../../../../config/inventory-collection-policy.json");
    let inv_policy: Value = fdai_http_runtime::serde_json::from_str(inv_policy_raw)
        .expect("valid inventory-collection-policy.json");
    let sources = inv_policy["sources"].as_array().expect("sources array");
    let delta_src = sources
        .iter()
        .find(|s| s["source_id"] == "ai-agent-telemetry-delta")
        .expect("ai-agent-telemetry-delta source must exist");
    assert!(delta_src["max_requests_per_window"].as_u64().unwrap_or(0) > 0);
    assert!(delta_src["global_concurrency_limit"].as_u64().unwrap_or(0) > 0);
    assert!(delta_src["max_run_seconds"].as_u64().unwrap_or(0) > 0);
}

#[tokio::test]
async fn an_interactive_password_grant_is_found_without_a_workspace() -> Result<(), String> {
    use fdai_http_runtime::axum::{extract::RawQuery, routing::get, Json, Router};
    let empty = || async { Json(json!({ "value": [] })) };
    let mock = Router::new()
        .route(
            "/metadata/identity/oauth2/token",
            get(|| async { Json(json!({ "access_token": "mock-tok", "expires_in": "3600" })) }),
        )
        .route(
            "/beta/auditLogs/signIns",
            get(|RawQuery(query): RawQuery| async move {
                // Microsoft Graph returns a kind of sign-in only when the filter names it.
                let interactive = query.is_some_and(|q| q.contains("'interactiveUser'") || q.contains("%27interactiveUser%27"));
                Json(json!({ "value": if interactive { json!([{
                    "id": "s1", "createdDateTime": "2025-10-09T08:50:00Z", "userPrincipalName": "user1@example.invalid",
                    "ipAddress": "203.0.113.5", "status": {"errorCode": 0}, "authenticationProtocol": "ropc",
                    "authenticationRequirement": "singleFactorAuthentication", "conditionalAccessStatus": "notApplied",
                    "userAgent": "Go-http-client/1.1", "appId": "04b07795-8ddb-461a-bbee-02f9e1bf7b46",
                    "appDisplayName": "Microsoft Azure CLI", "resourceDisplayName": "Windows Azure Service Management API"
                }]) } else { json!([]) } }))
            }),
        )
        .route("/v1.0/auditLogs/directoryAudits", get(empty))
        .route("/v1.0/identityProtection/riskDetections", get(empty));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
    let base = format!("http://{}", listener.local_addr().map_err(|e| e.to_string())?);
    let server = tokio::spawn(async move {
        let _ = fdai_http_runtime::axum::serve(listener, mock).await;
    });
    let imds = format!("{base}/metadata/identity/oauth2/token");
    let adapter = KeylessAzureAdapter::try_new(None).map_err(String::from)?;
    let (sigs, receipt) = collect_multi_surface_telemetry_live_with_receipt(
        &adapter, Some(&imds), 1_760_000_000_000, Some(&base), Some(&base), Some(""), true,
    )
    .await;
    server.abort();
    assert!(sigs.iter().any(|s| s.signal_id.starts_with("entra-ropc-bypass-")), "{sigs:?}");
    assert!(!receipt.blind_spots.iter().any(|b| b == live_collect::LIMITED_SIGNINS));
    Ok(())
}

#[test]
fn a_certificates_and_secrets_record_counts_only_with_a_new_key() {
    let found = |old: &str, new: &str| {
        let row = json!({"activityDateTime": "2026-12-07T05:10:00Z", "result": "success",
            "activityDisplayName": "Update application \u{2013} Certificates and secrets management ",
            "initiatedBy": {"user": {"userPrincipalName": "dev@example.invalid"}},
            "targetResources": [{"id": "app-1", "type": "Application", "displayName": "app-1",
                "modifiedProperties": [{"displayName": "KeyDescription", "oldValue": old, "newValue": new}]}]});
        parse_entra_and_graph_agentic_logs(&json!({"value": [row]}), 1_796_600_000_000)
            .into_iter()
            .filter(|s| s.kind == ActivitySignalKind::StealthPersistenceMutated)
            .count()
    };
    let one = r#"["[KeyIdentifier=k1,KeyType=Password,KeyUsage=Verify,DisplayName=ci]"]"#;
    assert_eq!([found("[]", "[]"), found(one, "[]"), found(one, one)], [0, 0, 0]);
    // The audit rule, the threat rule and the sign-in parser each tell of a new key.
    assert!(found("[]", one) >= 3);
    assert!(found("", "") >= 3);
}

/// `AzureDiagnostics` keeps a status as a decimal number, and `toint('200.0')` is null: every
/// condition on it would be false without an error.
#[test]
fn a_status_is_never_read_as_text_without_its_decimal_places() {
    for kql in [L7_WAF_AND_APP_HTTP_DETECTION_KQL, DATAPLANE_PII_HARVEST_KQL, ddos_detector::L7_HTTP_FLOOD_AGGREGATE_KQL] {
        assert!(kql.contains("toint(todouble(") && !kql.contains("toint(tostring(") && !kql.contains("toint(case("));
    }
}
