// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use serde_json::json;

#[test]
fn error_code_classifier_separates_benign_device_noise_from_attacks() {
    assert_eq!(classify_entra_error_code(0), EntraSignInErrorClass::Success);
    assert_eq!(
        classify_entra_error_code(50155),
        EntraSignInErrorClass::BenignDeviceOrSessionNoise
    );
    assert_eq!(
        classify_entra_error_code(70044),
        EntraSignInErrorClass::BenignDeviceOrSessionNoise
    );
    assert_eq!(
        classify_entra_error_code(50074),
        EntraSignInErrorClass::MfaChallengeRequired
    );
    assert_eq!(
        classify_entra_error_code(50126),
        EntraSignInErrorClass::CredentialOrLockout
    );
    assert_eq!(
        classify_entra_error_code(50053),
        EntraSignInErrorClass::CredentialOrLockout
    );
    assert_eq!(classify_entra_error_code(500121), EntraSignInErrorClass::MfaDenied);
    assert_eq!(
        classify_entra_error_code(53003),
        EntraSignInErrorClass::ConditionalAccessBlocked
    );
    assert_eq!(
        classify_entra_error_code(53011),
        EntraSignInErrorClass::ConditionalAccessBlocked
    );
}

#[test]
fn suppresses_benign_50155_flood_while_detecting_low_and_slow_ip_spray_and_nat_control() {
    let mut records = Vec::new();
    // 100 benign 50155 device-auth retries -> MUST emit 0 signals
    for i in 0..100 {
        records.push(EntraSignInRecord {
            timestamp_ms: 1_760_000_000_000 + i * 1_000,
            user_principal_name: format!("benign{i}@example.invalid"),
            ip_address: String::from("198.51.100.10"),
            error_code: Some(50155),
            ..EntraSignInRecord::default()
        });
    }
    // True Password Spray: 1 IP tries 6 distinct users once each (50126) + 1 compromise success
    for i in 0..6 {
        records.push(EntraSignInRecord {
            timestamp_ms: 1_760_000_100_000 + i * 5_000,
            user_principal_name: format!("victim{i}@example.invalid"),
            ip_address: String::from("203.0.113.77"),
            error_code: Some(50126),
            ..EntraSignInRecord::default()
        });
    }
    records.push(EntraSignInRecord {
        timestamp_ms: 1_760_000_140_000,
        user_principal_name: String::from("victim5@example.invalid"),
        ip_address: String::from("203.0.113.77"),
        error_code: Some(0),
        ..EntraSignInRecord::default()
    });
    // Corporate NAT proxy: 60 distinct successful users + 6 credential fails -> dampened
    for i in 0..60 {
        records.push(EntraSignInRecord {
            timestamp_ms: 1_760_000_200_000 + i * 1_000,
            user_principal_name: format!("corp_ok{i}@example.invalid"),
            ip_address: String::from("192.0.2.50"),
            error_code: Some(0),
            ..EntraSignInRecord::default()
        });
    }
    for i in 0..6 {
        records.push(EntraSignInRecord {
            timestamp_ms: 1_760_000_260_000 + i * 1_000,
            user_principal_name: format!("corp_typo{i}@example.invalid"),
            ip_address: String::from("192.0.2.50"),
            error_code: Some(50126),
            ..EntraSignInRecord::default()
        });
    }

    let report = evaluate_entra_signin_records(&records, 1_760_000_000_000);
    assert_eq!(report.summary.benign_noise_suppressed, 100);
    assert_eq!(report.summary.spray_ips_detected, 1);
    assert_eq!(report.summary.spray_ips_compromised, 1);
    assert_eq!(report.summary.nat_proxy_dampened_ips, 1);
    assert!(report
        .signals
        .iter()
        .any(|s| s.actor_id == "203.0.113.77" && s.kind == ActivitySignalKind::RbacEscalation));
    assert!(!report.signals.iter().any(|s| s.actor_id == "192.0.2.50"));
}

#[test]
fn parses_csv_with_quoted_json_arrays_and_detects_risk_travel_mfa_and_breakout() {
    let csv = concat!(
        "\u{feff}createdDateTime,userPrincipalName,ipAddress,status.errorCode,riskState,riskLevelDuringSignIn,riskEventTypes_v2,location.countryOrRegion,location.geoCoordinates.latitude,location.geoCoordinates.longitude\n",
        "2026-12-03T01:00:00Z,alice@example.invalid,203.0.113.1,0,atRisk,high,\"[\"\"unfamiliarFeatures\"\", \"\"maliciousIPAddress\"\"]\",KR,37.5665,126.9780\n",
        "2026-12-03T02:00:00Z,alice@example.invalid,198.51.100.99,0,none,none,\"[]\",US,40.7128,-74.0060\n",
        "2026-12-03T03:00:00Z,bob@example.invalid,198.51.100.20,500121,none,none,\"[]\",KR,37.5665,126.9780\n",
        "2026-12-03T03:02:00Z,bob@example.invalid,198.51.100.20,500121,none,none,\"[]\",KR,37.5665,126.9780\n",
        "2026-12-03T03:04:00Z,bob@example.invalid,198.51.100.20,500121,none,none,\"[]\",KR,37.5665,126.9780\n",
        "2026-12-03T03:06:00Z,bob@example.invalid,198.51.100.20,0,none,none,\"[]\",KR,37.5665,126.9780\n",
        "2026-12-03T04:00:00Z,carol@example.invalid,198.51.100.30,50126,none,none,\"[]\",KR,37.5665,126.9780\n",
        "2026-12-03T04:01:00Z,carol@example.invalid,198.51.100.30,50126,none,none,\"[]\",KR,37.5665,126.9780\n",
        "2026-12-03T04:02:00Z,carol@example.invalid,198.51.100.30,50053,none,none,\"[]\",KR,37.5665,126.9780\n",
        "2026-12-03T04:03:00Z,carol@example.invalid,198.51.100.30,50126,none,none,\"[]\",KR,37.5665,126.9780\n",
        "2026-12-03T04:04:00Z,carol@example.invalid,198.51.100.30,50126,none,none,\"[]\",KR,37.5665,126.9780\n",
        "2026-12-03T04:05:00Z,carol@example.invalid,198.51.100.30,0,none,none,\"[]\",KR,37.5665,126.9780\n"
    );
    let report = evaluate_entra_signin_csv(csv, 1_760_000_000_000);
    assert_eq!(report.summary.records_evaluated, 12);
    assert_eq!(report.summary.high_risk_compromises, 1);
    assert_eq!(report.summary.impossible_travel_users, 1);
    assert_eq!(report.summary.mfa_fatigue_users, 1);
    assert_eq!(report.summary.post_denial_breakout_users, 1);
    assert!(report
        .signals
        .iter()
        .any(|s| s.signal_id.starts_with("entra-impossible-travel-alice@example.invalid")));
    assert!(report
        .signals
        .iter()
        .any(|s| s.signal_id.starts_with("entra-mfa-fatigue-compromise-bob@example.invalid")));
    assert!(report
        .signals
        .iter()
        .any(|s| s.signal_id.starts_with("entra-breakout-carol@example.invalid")));
}

#[test]
fn parses_graph_json_array_risk_event_types_v2_and_anonymized_ip() {
    let row = json!({
        "createdDateTime": "2026-12-03T05:00:00Z",
        "userPrincipalName": "dave@example.invalid",
        "ipAddress": "203.0.113.88",
        "status": { "errorCode": 0 },
        "riskState": "atRisk",
        "riskLevelDuringSignIn": "high",
        "riskEventTypes_v2": ["anonymizedIPAddress", "unlikelyTravel"]
    });
    let rec = parse_entra_signin_record_from_json(&row, 1_760_000_000_000);
    assert_eq!(rec.error_code, Some(0));
    assert!(rec.risk_event_types.contains(&String::from("anonymizedipaddress")));
    assert!(rec.risk_event_types.contains(&String::from("unlikelytravel")));
    let report = evaluate_entra_signin_records(&[rec], 1_760_000_000_000);
    assert_eq!(report.summary.high_risk_compromises, 1);
    assert_eq!(
        report.signals[0].kind,
        ActivitySignalKind::AnomalousOutboundExfiltration
    );
}

#[test]
fn hardening_multiline_csv_simultaneous_distant_travel_dismissed_suppression_and_score_tiering() {
    let csv = concat!(
        "\u{feff}createdDateTime,userPrincipalName,ipAddress,status.errorCode,status.failureReason,riskState,riskLevelDuringSignIn,riskEventTypes_v2,location.countryOrRegion,location.geoCoordinates.latitude,location.geoCoordinates.longitude\n",
        "2026-12-03T10:00:00Z,simul@example.invalid,203.0.113.10,0,\"Line1\nLine2\",none,none,\"[]\",KR,37.5665,126.9780\n",
        "2026-12-03T10:00:00Z,simul@example.invalid,198.51.100.44,0,\"OK\",none,none,\"[]\",US,40.7128,-74.0060\n",
        "2026-12-03T10:05:00Z,dismissed@example.invalid,203.0.113.11,50126,\"Admin cleared\",dismissed,high,\"[\"\"maliciousIPAddress\"\"]\",US,40.7128,-74.0060\n",
        "2026-12-03T10:06:00Z,unfam@example.invalid,203.0.113.12,50126,\"Fail\",none,none,\"[\"\"unfamiliarFeatures\"\"]\",KR,37.5665,126.9780\n",
        "2026-12-03T10:07:00Z,malip@example.invalid,203.0.113.13,50126,\"Fail\",none,none,\"[\"\"maliciousIPAddress\"\"]\",US,40.7128,-74.0060\n"
    );
    let report = evaluate_entra_signin_csv(csv, 1_760_000_000_000);
    assert_eq!(report.summary.records_evaluated, 5);
    assert_eq!(report.summary.impossible_travel_users, 1);
    assert!(!report.signals.iter().any(|s| s.actor_id == "dismissed@example.invalid"));
    let unfam = report
        .signals
        .iter()
        .find(|s| s.actor_id == "unfam@example.invalid")
        .expect("unfamiliarFeatures signal");
    let malip = report
        .signals
        .iter()
        .find(|s| s.actor_id == "malip@example.invalid")
        .expect("maliciousIPAddress signal");
    assert!(malip.anomaly_score_x100 > unfam.anomaly_score_x100);
}

#[test]
fn parses_defender_advanced_hunting_entra_signin_events_with_numeric_enums() {
    let row = serde_json::json!({
        "Timestamp": "2026-12-07T05:00:12.345Z",
        "AccountUpn": "hunting.user@example.invalid",
        "IPAddress": "198.51.100.42",
        "ErrorCode": 53003,
        "ConditionalAccessStatus": 1,
        "RiskState": 4,
        "RiskLevelAggregated": 3,
        "IsManaged": 0,
        "IsCompliant": 1,
        "Country": "KR",
        "Latitude": 37.5665,
        "Longitude": 126.9780,
        "Application": "Graph Explorer",
        "ApplicationId": "00000003-0000-0000-c000-000000000000",
        "ResourceDisplayName": "Microsoft Graph",
        "AuthenticationRequirement": "singleFactorAuthentication",
        "LogonType": "[\"nonInteractiveUser\"]"
    });
    let rec = parse_entra_signin_record_from_json(&row, 0);
    assert!(rec.timestamp_ms > 1_700_000_000_000);
    assert_eq!(rec.user_principal_name, "hunting.user@example.invalid");
    assert_eq!(rec.ip_address, "198.51.100.42");
    assert_eq!(rec.error_code, Some(53003));
    assert_eq!(rec.conditional_access_status, "failure");
    assert_eq!(rec.risk_state, "atrisk");
    assert_eq!(rec.risk_level_during_signin, "high");
    assert_eq!(rec.is_managed, Some(false));
    assert_eq!(rec.is_compliant, Some(true));
    assert_eq!(rec.country_or_region, "KR");
    assert_eq!(rec.app_display_name, "Graph Explorer");
    assert_eq!(rec.app_id, "00000003-0000-0000-c000-000000000000");
    assert!(rec.latitude.is_some() && rec.longitude.is_some());
}

/// Records seen in a real tenant on 2026-12-29, all of ordinary work.
#[test]
fn azure_cli_and_build_machines_are_no_attack() {
    let cli = |minute: i64, resource: &str| EntraSignInRecord {
        timestamp_ms: 1_760_000_000_000 + minute * 60_000,
        user_principal_name: String::from("admin@example.invalid"),
        app_id: String::from("04b07795-8ddb-461a-bbee-02f9e1bf7b46"),
        service_principal_id: String::from("cli-sp"),
        resource_display_name: String::from(resource),
        user_agent: String::from("python-requests/2.33.0"),
        ip_address: String::from("203.0.113.9"),
        authentication_requirement: String::from("multiFactorAuthentication"),
        error_code: Some(0),
        ..EntraSignInRecord::default()
    };
    let runner = |minute: i64, ip: &str, lat: f64, lon: f64| EntraSignInRecord {
        timestamp_ms: 1_760_000_000_000 + minute * 60_000,
        user_principal_name: String::from("release-publisher"),
        service_principal_id: String::from("runner-sp"),
        sp_credential_key_id: String::from("00000000-0000-0000-0000-000000000000"),
        resource_display_name: String::from("Azure Resource Manager"),
        user_agent: String::from("python-requests/2.33.0"),
        ip_address: String::from(ip),
        latitude: Some(lat),
        longitude: Some(lon),
        error_code: Some(0),
        ..EntraSignInRecord::default()
    };
    let ordinary = [
        cli(0, "Azure Resource Manager"),
        cli(1, "Microsoft Cognitive Services"),
        runner(2, "198.51.100.1", 41.6, -93.6),
        runner(4, "198.51.100.2", 52.3, 4.9),
    ];
    let found = evaluate_entra_signin_records(&ordinary, 0).signals;
    assert!(found.is_empty(), "{found:?}");

    // The same tool with a password alone, and the same build account with a copied secret, still count.
    let password_only = EntraSignInRecord { authentication_requirement: String::from("singleFactorAuthentication"), ..cli(0, "Azure Resource Manager") };
    let secret = EntraSignInRecord { sp_credential_key_id: String::from("00000000-0000-0000-0000-000000000001"), ..runner(0, "198.51.100.1", 41.6, -93.6) };
    let found: Vec<String> = evaluate_entra_signin_records(&[password_only, secret], 0).signals.into_iter().map(|s| s.signal_id).collect();
    for rule in ["entra-script-ua-", "entra-sp-script-access-"] {
        assert!(found.iter().any(|id| id.starts_with(rule)), "{rule}: {found:?}");
    }
}
