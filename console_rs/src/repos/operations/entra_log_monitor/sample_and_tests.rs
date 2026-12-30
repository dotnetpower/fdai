// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#[allow(unused_imports)]
use super::*;

/// Returns a realistic, Zero-PII sample snapshot clearly tagged as `measurement_state: "sample"`.
#[must_use]
pub fn sample_entra_log_analysis_snapshot(window: &str) -> Value {
    let win = normalize_window(window);
    let now_ms = unix_ms_now();
    let day_ms: i64 = 86_400_000;
    let d = |days_ago: i64| unix_ms_to_utc_date(now_ms - days_ago * day_ms);
    let ts = |hours_ago: i64| unix_ms_to_utc_rfc3339(now_ms - hours_ago * 3_600_000);

    json!({
        "schema_version": ENTRA_LOG_SCHEMA_VERSION,
        "measurement_state": "sample",
        "is_sample": true,
        "reason": "sample_dataset",
        "collected_at_utc": unix_ms_to_utc_rfc3339(now_ms),
        "poll_interval_secs": configured_poll_interval_secs(),
        "window": win,
        "execution_authority": false,
        "zero_pii_enforced": true,
        "source_surfaces": {
            "entra_graph_signins": { "status": "sample", "records": 418 },
            "entra_graph_directory_audits": { "status": "sample", "records": 94 },
            "log_analytics_entra": { "status": "sample", "records": 160 }
        },
        "summary": {
            "signins_evaluated": 578,
            "audit_events_evaluated": 94,
            "total_signals": 9,
            "critical_signals": 3,
            "high_signals": 4,
            "medium_signals": 2,
            "password_spray_hits": 2,
            "impossible_travel_hits": 1,
            "mfa_fatigue_hits": 1,
            "revoked_sp_secret_hits": 1,
            "legacy_auth_hits": 1,
            "privileged_role_changes": 1,
            "app_credential_changes": 1,
            "ca_policy_changes": 1,
            "consent_grant_changes": 0
        },
        "category_counts": {
            "password_spray": 2,
            "impossible_travel": 1,
            "mfa_fatigue": 1,
            "revoked_sp_secret": 1,
            "legacy_auth": 1,
            "privileged_role_change": 1,
            "app_credential_change": 1,
            "ca_policy_change": 1
        },
        "daily_summary": [
            { "date": d(6), "total_events": 72, "high_risk_events": 0, "audit_changes": 1, "spike_flag": false },
            { "date": d(5), "total_events": 81, "high_risk_events": 1, "audit_changes": 0, "spike_flag": false },
            { "date": d(4), "total_events": 76, "high_risk_events": 1, "audit_changes": 1, "spike_flag": false },
            { "date": d(3), "total_events": 168, "high_risk_events": 4, "audit_changes": 2, "spike_flag": true },
            { "date": d(2), "total_events": 89, "high_risk_events": 1, "audit_changes": 1, "spike_flag": false },
            { "date": d(1), "total_events": 94, "high_risk_events": 2, "audit_changes": 1, "spike_flag": false },
            { "date": d(0), "total_events": 92, "high_risk_events": 3, "audit_changes": 2, "spike_flag": true }
        ],
        "top_pseudonymized_actors": [
            { "actor_hmac": "actor_9a4c1e7b20f38d11", "hit_count": 3, "planes": ["entra_signin", "entra_audit"], "top_category": "impossible_travel" },
            { "actor_hmac": "actor_4d81b20e6f19c4a2", "hit_count": 2, "planes": ["entra_audit"], "top_category": "privileged_role_change" },
            { "actor_hmac": "app_7f3c91a044e8b5d0", "hit_count": 2, "planes": ["entra_signin", "entra_audit"], "top_category": "revoked_sp_secret" },
            { "actor_hmac": "actor_2b6e55c18a90f314", "hit_count": 2, "planes": ["entra_signin"], "top_category": "password_spray" }
        ],
        "sp_secret_tracking": [
            {
                "app_pseudonym": "app_7f3c91a044e8b5d0",
                "event_type": "invalid_client_secret",
                "error_code": 7000215,
                "count": 19,
                "severity": "high",
                "first_seen_utc": ts(28),
                "last_seen_utc": ts(2),
                "recommendation_ko": "폐기된 클라이언트 시크릿을 반복 전송하는 배치 잡을 식별해 관리 ID로 전환하세요.",
                "recommendation_en": "Identify the batch job replaying the revoked client secret and migrate it to Managed Identity."
            },
            {
                "app_pseudonym": "app_c190e44b71a2d883",
                "event_type": "audit_credential_added",
                "error_code": null,
                "count": 1,
                "severity": "critical",
                "first_seen_utc": ts(5),
                "last_seen_utc": ts(5),
                "recommendation_ko": "신규 등록된 앱 시크릿의 변경 승인 이력을 확인하고 미승인 키를 즉시 삭제하세요.",
                "recommendation_en": "Verify change approval for the newly registered app secret and delete unapproved keys immediately."
            }
        ],
        "recent_signals": [
            {
                "signal_id": "sample-entra-audit-privileged_role_change-1",
                "timestamp_utc": ts(1),
                "plane": "entra_audit",
                "category": "privileged_role_change",
                "severity": "critical",
                "mitre_technique": "T1098.003",
                "actor_hmac": "actor_4d81b20e6f19c4a2",
                "ip_hmac": "ip_6e2a90c14f88b310",
                "summary_ko": "전역 관리자 역할 멤버 추가 이벤트가 변경 창구 외 시간대에 감지되었습니다.",
                "summary_en": "Global Administrator role membership addition was detected outside a change window.",
                "recommended_action_ko": "PIM 승인 티켓 일치 여부를 즉시 확인하고 미승인 영구 할당을 회수하세요.",
                "recommended_action_en": "Verify PIM approval ticket immediately and revoke any unapproved permanent assignment."
            },
            {
                "signal_id": "sample-entra-signin-impossible_travel-2",
                "timestamp_utc": ts(2),
                "plane": "entra_signin",
                "category": "impossible_travel",
                "severity": "critical",
                "mitre_technique": "T1078",
                "actor_hmac": "actor_9a4c1e7b20f38d11",
                "ip_hmac": "ip_a410f39e8c12d7b5",
                "summary_ko": "35분 간격으로 원거리 두 지역에서 성공 로그인이 감지되었습니다.",
                "summary_en": "Successful sign-ins from two distant regions within 35 minutes were detected.",
                "recommended_action_ko": "대상 계정의 리프레시 토큰을 폐기하고 최근 MFA 수단 변경 여부를 점검하세요.",
                "recommended_action_en": "Revoke refresh tokens for the account and inspect recent MFA method changes."
            },
            {
                "signal_id": "sample-entra-audit-app_credential_change-3",
                "timestamp_utc": ts(5),
                "plane": "entra_audit",
                "category": "app_credential_change",
                "severity": "critical",
                "mitre_technique": "T1098.001",
                "actor_hmac": "actor_9a4c1e7b20f38d11",
                "ip_hmac": "ip_a410f39e8c12d7b5",
                "summary_ko": "서비스 주체에 신규 클라이언트 시크릿이 추가되었습니다.",
                "summary_en": "A new client secret was added to a service principal.",
                "recommended_action_ko": "앱 소유자 승인 여부를 확인하고 불필요한 자격 증명을 즉시 폐기하세요.",
                "recommended_action_en": "Confirm app owner approval and immediately revoke unauthorized credentials."
            },
            {
                "signal_id": "sample-entra-signin-password_spray-4",
                "timestamp_utc": ts(7),
                "plane": "entra_signin",
                "category": "password_spray",
                "severity": "high",
                "mitre_technique": "T1110.003",
                "actor_hmac": "actor_2b6e55c18a90f314",
                "ip_hmac": "ip_f13c7d8209a1e46b",
                "summary_ko": "단일 발신지에서 14개 계정 대상 반복 자격 증명 실패가 감지되었습니다.",
                "summary_en": "Repeated credential failures targeting 14 accounts from a single source were detected.",
                "recommended_action_ko": "발신 IP 대역을 명명된 위치에서 차단하고 스마트 잠금 임계값을 점검하세요.",
                "recommended_action_en": "Block the source IP range in Named Locations and verify Smart Lockout thresholds."
            },
            {
                "signal_id": "sample-entra-signin-mfa_fatigue-5",
                "timestamp_utc": ts(11),
                "plane": "entra_signin",
                "category": "mfa_fatigue",
                "severity": "high",
                "mitre_technique": "T1621",
                "actor_hmac": "actor_9a4c1e7b20f38d11",
                "ip_hmac": "ip_38d9a21f0c4b7712",
                "summary_ko": "10분 내 6회 연속 MFA 거부(MFA 피로 공격) 시도가 감지되었습니다.",
                "summary_en": "Six consecutive MFA denials within 10 minutes (MFA fatigue) were detected.",
                "recommended_action_ko": "계정 암호를 재설정하고 번호 일치 및 FIDO2 피싱 방지 MFA를 적용하세요.",
                "recommended_action_en": "Reset the password and enforce Number Matching and FIDO2 phishing-resistant MFA."
            },
            {
                "signal_id": "sample-entra-audit-ca_policy_change-6",
                "timestamp_utc": ts(16),
                "plane": "entra_audit",
                "category": "ca_policy_change",
                "severity": "high",
                "mitre_technique": "T1562.001",
                "actor_hmac": "actor_4d81b20e6f19c4a2",
                "ip_hmac": "ip_6e2a90c14f88b310",
                "summary_ko": "조건부 액세스 정책의 제외 목록 변경이 감지되었습니다.",
                "summary_en": "An exclusion list modification on a Conditional Access policy was detected.",
                "recommended_action_ko": "제외 대상 추가 사유와 만료 일정을 확인하고 기준 정책과 대조하세요.",
                "recommended_action_en": "Review the justification and expiry for newly excluded principals against baseline policy."
            },
            {
                "signal_id": "sample-entra-signin-revoked_sp_secret-7",
                "timestamp_utc": ts(2),
                "plane": "entra_signin",
                "category": "revoked_sp_secret",
                "severity": "high",
                "mitre_technique": "T1528",
                "actor_hmac": "app_7f3c91a044e8b5d0",
                "ip_hmac": "ip_unknown",
                "summary_ko": "무효화된 서비스 주체 클라이언트 시크릿(7000215) 재사용 시도 19회가 감지되었습니다.",
                "summary_en": "19 authentication attempts reusing a revoked service principal client secret (7000215) were detected.",
                "recommended_action_ko": "호출 워크로드의 잔존 시크릿을 제거하고 관리 ID로 전환하세요.",
                "recommended_action_en": "Remove the stale secret from the calling workload and migrate to Managed Identity."
            },
            {
                "signal_id": "sample-entra-signin-legacy_auth-8",
                "timestamp_utc": ts(21),
                "plane": "entra_signin",
                "category": "legacy_auth",
                "severity": "medium",
                "mitre_technique": "T1078",
                "actor_hmac": "actor_2b6e55c18a90f314",
                "ip_hmac": "ip_7c2e190b5d44a812",
                "summary_ko": "IMAP 레거시 인증 클라이언트를 통한 로그인 시도가 감지되었습니다.",
                "summary_en": "Sign-in attempt via legacy IMAP authentication client was detected.",
                "recommended_action_ko": "레거시 인증 차단 조건부 액세스 정책을 적용하고 최신 클라이언트로 전환하세요.",
                "recommended_action_en": "Enforce Conditional Access legacy authentication blocking and migrate the client."
            },
            {
                "signal_id": "sample-entra-signin-password_spray-9",
                "timestamp_utc": ts(74),
                "plane": "entra_signin",
                "category": "password_spray",
                "severity": "medium",
                "mitre_technique": "T1110.003",
                "actor_hmac": "actor_8e12b7c309d4a501",
                "ip_hmac": "ip_91f0c4a2e83b6d11",
                "summary_ko": "짧은 시간 내 다수 계정 로그인 실패 급증이 감지되었습니다.",
                "summary_en": "A brief spike of multi-account sign-in failures was detected.",
                "recommended_action_ko": "자동 잠금 로그와 방화벽 차단 목록을 점검하세요.",
                "recommended_action_en": "Review Smart Lockout telemetry and edge blocklists."
            }
        ],
        "remediation_checklist": [
            {
                "priority": "P1",
                "category": "privileged_role_change",
                "title_ko": "전역 관리자 역할 부여 PIM 승인 검증",
                "title_en": "Verify Global Administrator PIM Approval",
                "action_ko": "변경 창구 외 부여된 특권 역할의 승인 기록을 대조하고 미인가 할당을 회수하세요.",
                "action_en": "Verify approval tickets for out-of-window privileged role grants and revoke unauthorized assignments."
            },
            {
                "priority": "P1",
                "category": "app_credential_change",
                "title_ko": "서비스 주체 시크릿 추가·재사용 점검",
                "title_en": "Audit App Secret Additions & Revoked Replays",
                "action_ko": "신규 추가된 시크릿 승인 여부를 확인하고 폐기 시크릿 호출 워크로드를 관리 ID로 전환하세요.",
                "action_en": "Validate newly added secrets and migrate workloads replaying revoked secrets to Managed Identity."
            },
            {
                "priority": "P1",
                "category": "signin_anomaly",
                "title_ko": "불가능한 이동·MFA 피로 대상 세션 폐기",
                "title_en": "Revoke Sessions for Impossible Travel & MFA Fatigue",
                "action_ko": "고위험 로그인 계정의 리프레시 토큰을 폐기하고 피싱 방지 MFA를 적용하세요.",
                "action_en": "Revoke refresh tokens for affected accounts and enforce phishing-resistant MFA."
            },
            {
                "priority": "P2",
                "category": "legacy_auth",
                "title_ko": "레거시 인증 프로토콜 차단 강제",
                "title_en": "Enforce Block Legacy Authentication",
                "action_ko": "IMAP·SMTP·ROPC 트래픽을 최신 OAuth2로 전환하고 조건부 액세스 차단을 유지하세요.",
                "action_en": "Migrate IMAP, SMTP, and ROPC clients to modern OAuth2 and enforce Conditional Access blocking."
            }
        ],
        "setup_guidance": setup_guidance_value()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_hmac_key() -> hmac::Key {
        hmac::Key::new(hmac::HMAC_SHA256, b"unit-test-ephemeral-salt-2026")
    }

    #[test]
    fn analyzes_signin_and_directory_audit_events_with_zero_raw_pii() {
        let key = test_hmac_key();
        let now_ms = 1_760_000_000_000_i64;
        let raw_email_a = "alice.admin@contoso-example.com";
        let raw_email_b = "bob.ops@contoso-example.com";
        let raw_ip = "203.0.113.42";

        let signins = vec![
            json!({
                "createdDateTime": "2025-10-09T09:00:00Z",
                "userPrincipalName": raw_email_a,
                "ipAddress": raw_ip,
                "status": { "errorCode": 0 },
                "location": { "countryOrRegion": "KR", "geoCoordinates": { "latitude": 37.5665, "longitude": 126.9780 } },
                "riskLevelDuringSignIn": "high",
                "riskEventTypes_v2": ["unfamiliarFeatures"],
                "clientAppUsed": "Browser",
                "appDisplayName": "Azure Portal"
            }),
            json!({
                "createdDateTime": "2025-10-09T09:20:00Z",
                "userPrincipalName": raw_email_a,
                "ipAddress": "198.51.100.77",
                "status": { "errorCode": 0 },
                "location": { "countryOrRegion": "US", "geoCoordinates": { "latitude": 40.7128, "longitude": -74.0060 } },
                "clientAppUsed": "IMAP4",
                "appDisplayName": "Legacy Mail"
            }),
            json!({
                "createdDateTime": "2025-10-09T09:30:00Z",
                "userPrincipalName": raw_email_b,
                "ipAddress": raw_ip,
                "appId": "11111111-2222-3333-4444-555555555555",
                "status": { "errorCode": 7000215 }
            }),
        ];

        let audits = vec![
            json!({
                "activityDateTime": "2025-10-09T09:40:00Z",
                "activityDisplayName": "Add member to role",
                "initiatedBy": { "user": { "userPrincipalName": raw_email_a, "ipAddress": raw_ip } },
                "targetResources": [{ "displayName": "Global Administrator", "id": "role-ga-1" }]
            }),
            json!({
                "activityDateTime": "2025-10-09T09:45:00Z",
                "activityDisplayName": "Add service principal credentials",
                "initiatedBy": { "user": { "userPrincipalName": raw_email_b, "ipAddress": raw_ip } },
                "targetResources": [{ "displayName": "billing-sync-sp", "id": "sp-9999" }]
            }),
            json!({
                "activityDateTime": "2025-10-09T09:50:00Z",
                "activityDisplayName": "Update conditional access policy",
                "initiatedBy": { "user": { "userPrincipalName": raw_email_a, "ipAddress": raw_ip } },
                "targetResources": [{ "displayName": "Require MFA for Admins", "id": "ca-1" }]
            }),
            json!({
                "activityDateTime": "2025-10-09T09:55:00Z",
                "activityDisplayName": "Consent to application",
                "initiatedBy": { "user": { "userPrincipalName": raw_email_b, "ipAddress": raw_ip } },
                "targetResources": [{ "displayName": "OAuth Reader App", "id": "app-2" }]
            }),
        ];

        let meta = AnalysisEnvelopeMeta {
            window: "7d",
            measurement_state: "measured",
            reason: "ok",
            signins_status: "measured",
            audits_status: "measured",
            la_status: "not_configured",
            now_ms,
        };
        let snap = analyze_entra_payloads_with_key(&signins, &audits, &[], &meta, &key);

        assert_eq!(snap["schema_version"], ENTRA_LOG_SCHEMA_VERSION);
        assert_eq!(snap["measurement_state"], "measured");
        assert_eq!(snap["zero_pii_enforced"], true);
        assert_eq!(snap["summary"]["signins_evaluated"], 3);
        assert_eq!(snap["summary"]["audit_events_evaluated"], 4);
        assert_eq!(snap["summary"]["privileged_role_changes"], 1);
        assert_eq!(snap["summary"]["app_credential_changes"], 1);
        assert_eq!(snap["summary"]["ca_policy_changes"], 1);
        assert_eq!(snap["summary"]["consent_grant_changes"], 1);
        assert_eq!(snap["summary"]["revoked_sp_secret_hits"], 1);
        assert_eq!(snap["summary"]["legacy_auth_hits"], 1);

        let serialized = snap.to_string();
        assert!(!serialized.contains('@'), "raw email leaked into snapshot");
        assert!(!serialized.contains(raw_ip), "raw IPv4 leaked into snapshot");
        assert!(!serialized.contains("198.51.100.77"), "second raw IPv4 leaked");
        assert!(!serialized.contains("alice.admin"), "raw UPN prefix leaked");
        assert!(!serialized.contains('\u{2014}'), "em-dash is forbidden");

        let actor_a = pseudonymize_with_key(&key, "actor", raw_email_a);
        assert!(actor_a.starts_with("actor_"));
        assert_eq!(actor_a.len(), "actor_".len() + 16);
        assert!(serialized.contains(&actor_a));

        let ip_hash = pseudonymize_with_key(&key, "ip", raw_ip);
        assert!(ip_hash.starts_with("ip_"));
        assert_eq!(ip_hash.len(), "ip_".len() + 16);
        assert!(serialized.contains(&ip_hash));
    }

    #[test]
    fn filters_signals_by_plane_and_severity() {
        let sample = sample_entra_log_analysis_snapshot("7d");
        let audit_only = apply_filters_to_snapshot(sample.clone(), "7d", "entra_audit", "all");
        let audit_signals = audit_only["recent_signals"].as_array();
        assert!(audit_signals.is_some());
        if let Some(arr) = audit_signals {
            assert!(!arr.is_empty());
            for item in arr {
                assert_eq!(item["plane"], "entra_audit");
            }
        }

        let crit_signin = apply_filters_to_snapshot(sample, "24h", "entra_signin", "critical");
        assert_eq!(crit_signin["window"], "24h");
        if let Some(arr) = crit_signin["recent_signals"].as_array() {
            assert!(!arr.is_empty());
            for item in arr {
                assert_eq!(item["plane"], "entra_signin");
                assert_eq!(item["severity"], "critical");
            }
        }
    }

    #[test]
    fn sample_snapshot_conforms_to_zero_pii_and_schema_invariants() {
        let sample = sample_entra_log_analysis_snapshot("30d");
        assert_eq!(sample["schema_version"], ENTRA_LOG_SCHEMA_VERSION);
        assert_eq!(sample["measurement_state"], "sample");
        assert_eq!(sample["is_sample"], true);
        assert_eq!(sample["window"], "30d");
        assert_eq!(sample["execution_authority"], false);
        assert_eq!(sample["zero_pii_enforced"], true);

        let raw = sample.to_string();
        assert!(!raw.contains('@'), "sample snapshot must not contain raw emails");
        assert!(!raw.contains('\u{2014}'), "sample snapshot must not contain em-dash");
        assert!(sample["daily_summary"].as_array().is_some_and(|a| a.len() == 7));
        assert!(sample["top_pseudonymized_actors"]
            .as_array()
            .is_some_and(|a| !a.is_empty()));
        assert!(sample["sp_secret_tracking"]
            .as_array()
            .is_some_and(|a| !a.is_empty()));
        assert!(sample["remediation_checklist"]
            .as_array()
            .is_some_and(|a| !a.is_empty()));
    }

    #[test]
    fn not_measured_snapshot_never_fakes_healthy_status() {
        let snap = build_not_measured_snapshot(
            "7d",
            "graph_token_unavailable",
            "token_unavailable",
            "token_unavailable",
            "not_configured",
        );
        assert_eq!(snap["measurement_state"], "not-measured");
        assert_eq!(snap["reason"], "graph_token_unavailable");
        assert_eq!(snap["is_sample"], false);
        assert!(snap["setup_guidance"]["required_permissions"]
            .as_array()
            .is_some_and(|a| a.contains(&json!("Policy.Read.All"))));
    }

    #[test]
    fn legacy_auth_precision_blocks_substring_fp_aggregates_ca_blocks_and_catches_federation_fn() {
        let key = test_hmac_key();
        let now_ms = 1_760_000_000_000_i64;
        let signins = vec![
            // Benign clients whose names contain "pop" / "imap" as substrings -> must NOT fire
            json!({
                "createdDateTime": "2025-10-09T09:00:00Z",
                "userPrincipalName": "user1@contoso-example.com",
                "ipAddress": "203.0.113.10",
                "status": { "errorCode": 0 },
                "clientAppUsed": "Popup Browser"
            }),
            json!({
                "createdDateTime": "2025-10-09T09:01:00Z",
                "userPrincipalName": "user1@contoso-example.com",
                "ipAddress": "203.0.113.10",
                "status": { "errorCode": 0 },
                "clientAppUsed": "Bitmap Viewer"
            }),
            // 3 CA-blocked IMAP attempts -> must NOT inflate legacy_auth_hits or emit 3 high alerts
            json!({
                "createdDateTime": "2025-10-09T09:02:00Z",
                "userPrincipalName": "user2@contoso-example.com",
                "ipAddress": "203.0.113.20",
                "status": { "errorCode": 53003 },
                "clientAppUsed": "IMAP4"
            }),
            json!({
                "createdDateTime": "2025-10-09T09:03:00Z",
                "userPrincipalName": "user2@contoso-example.com",
                "ipAddress": "203.0.113.20",
                "status": { "errorCode": 53003 },
                "clientAppUsed": "IMAP4"
            }),
            json!({
                "createdDateTime": "2025-10-09T09:04:00Z",
                "userPrincipalName": "user2@contoso-example.com",
                "ipAddress": "203.0.113.20",
                "status": { "errorCode": 53003 },
                "clientAppUsed": "IMAP4"
            }),
        ];
        let audits = vec![
            json!({
                "activityDateTime": "2025-10-09T09:10:00Z",
                "activityDisplayName": "Add federated identity credential",
                "initiatedBy": { "user": { "userPrincipalName": "admin@contoso-example.com", "ipAddress": "203.0.113.30" } },
                "targetResources": [{ "displayName": "prod-deployer", "id": "app-1" }]
            }),
            json!({
                "activityDateTime": "2025-10-09T09:11:00Z",
                "activityDisplayName": "Set federation settings on domain",
                "initiatedBy": { "user": { "userPrincipalName": "admin@contoso-example.com", "ipAddress": "203.0.113.30" } },
                "targetResources": [{ "displayName": "contoso-example.com", "id": "dom-1" }]
            }),
            json!({
                "activityDateTime": "2025-10-09T09:12:00Z",
                "activityDisplayName": "Update named location",
                "initiatedBy": { "user": { "userPrincipalName": "admin@contoso-example.com", "ipAddress": "203.0.113.30" } },
                "targetResources": [{ "displayName": "Trusted Corporate IPs", "id": "loc-1" }]
            }),
        ];
        let meta = AnalysisEnvelopeMeta {
            window: "7d",
            measurement_state: "measured",
            reason: "ok",
            signins_status: "measured",
            audits_status: "measured",
            la_status: "not_configured",
            now_ms,
        };
        let snap = analyze_entra_payloads_with_key(&signins, &audits, &[], &meta, &key);
        assert_eq!(snap["summary"]["legacy_auth_hits"], 0, "blocked IMAP & substring clients must not count as succeeded legacy_auth_hits");
        let sigs = snap["recent_signals"].as_array().expect("recent_signals");
        let blocked: Vec<_> = sigs.iter().filter(|s| s["category"] == "legacy_auth_blocked").collect();
        assert_eq!(blocked.len(), 1, "3 CA-blocked IMAP retries must aggregate into 1 low signal");
        assert_eq!(blocked[0]["severity"], "low");
        assert_eq!(snap["summary"]["app_credential_changes"], 1, "OIDC federated identity credential must be detected");
        assert_eq!(snap["summary"]["ca_policy_changes"], 2, "domain federation & named location changes must be detected");
    }

    #[test]
    fn only_a_new_key_or_an_application_permission_is_listed_as_a_change_of_an_application() {
        let listed = |name: &str, old: &str, new: &str| {
            let row = json!({"activityDateTime": "2026-02-02T02:00:00Z", "activityDisplayName": name, "result": "success",
                "initiatedBy": {"user": {"userPrincipalName": "admin@contoso-example.com"}},
                "targetResources": [{"id": "a-1", "displayName": "app-1",
                    "modifiedProperties": [{"displayName": "KeyDescription", "oldValue": old, "newValue": new}]}]});
            classify_directory_audit_event(&row, 1_770_000_000_000, &test_hmac_key(), 0).map(|(signal, _)| signal.category)
        };
        let update = "Update application \u{2013} Certificates and secrets management ";
        let one = r#"["[KeyIdentifier=k1,KeyType=Password,KeyUsage=Verify,DisplayName=ci]"]"#;
        assert_eq!(listed(update, "[]", "[]"), None);
        assert_eq!(listed(update, one, "[]"), None);
        assert_eq!(listed(update, "[]", one), Some("app_credential_change"));
        assert_eq!(listed(update, "", ""), Some("app_credential_change"));
        assert_eq!(listed("Add app role assignment grant to user", "", ""), None);
        assert_eq!(listed("Add app role assignment to service principal", "", ""), Some("consent_grant_change"));
    }

    #[test]
    fn a_flood_of_credential_changes_keeps_the_rarer_categories_in_the_list() {
        let now_ms = 1_770_000_000_000_i64;
        let row = |i: i64, name: &str| {
            json!({
                "activityDateTime": unix_ms_to_utc_rfc3339(now_ms - 5_000_000 + i * 20_000),
                "activityDisplayName": name,
                "initiatedBy": { "user": { "userPrincipalName": "admin@contoso-example.com", "ipAddress": "198.51.100.5" } },
                "targetResources": [{ "displayName": format!("app-{i}"), "id": format!("a-{i}") }]
            })
        };
        let mut audits: Vec<Value> = (0..150).map(|i| row(i, "Add service principal credentials")).collect();
        audits.extend((0..3).map(|i| row(i, "User registered security info")));
        let meta = AnalysisEnvelopeMeta {
            window: "7d",
            measurement_state: "measured",
            reason: "ok",
            signins_status: "measured",
            audits_status: "measured",
            la_status: "not_configured",
            now_ms,
        };
        let snap = analyze_entra_payloads_with_key(&[], &audits, &[], &meta, &test_hmac_key());
        let listed = |category: &str| {
            snap["recent_signals"].as_array().expect("recent_signals").iter().filter(|s| s["category"] == category).count()
        };
        assert_eq!(snap["recent_signals"].as_array().map(Vec::len), Some(120));
        assert_eq!(listed("mfa_auth_method_change"), 3);
        assert!(listed("app_credential_change") > 100);
    }

    #[test]
    fn hardening_detects_account_creation_burst_and_preserves_critical_on_truncation_and_window_filter() {
        let key = test_hmac_key();
        let now_ms = 1_770_000_000_000_i64;
        // 6 Add user events in 2 minutes -> high-frequency account creation burst (Critical)
        let mut audits: Vec<Value> = (0..6)
            .map(|i| {
                json!({
                    "activityDateTime": unix_ms_to_utc_rfc3339(now_ms - 120_000 + i * 15_000),
                    "activityDisplayName": "Add user",
                    "initiatedBy": { "user": { "userPrincipalName": "hijacked@contoso-example.com", "ipAddress": "203.0.113.99" } },
                    "targetResources": [{ "userPrincipalName": format!("backdoor{i}@contoso-example.com"), "id": format!("u-{i}") }]
                })
            })
            .collect();
        // Add 130 newer medium MFA/auth method changes to test severity-first truncation
        for i in 0..130 {
            audits.push(json!({
                "activityDateTime": unix_ms_to_utc_rfc3339(now_ms - 5_000 + i * 10),
                "activityDisplayName": "User registered security info",
                "initiatedBy": { "user": { "userPrincipalName": format!("user{i}@contoso-example.com"), "ipAddress": "198.51.100.5" } },
                "targetResources": [{ "displayName": format!("user{i}") }]
            }));
        }
        let meta = AnalysisEnvelopeMeta {
            window: "7d",
            measurement_state: "measured",
            reason: "ok",
            signins_status: "measured",
            audits_status: "measured",
            la_status: "not_configured",
            now_ms,
        };
        let snap = analyze_entra_payloads_with_key(&[], &audits, &[], &meta, &key);
        let sigs = snap["recent_signals"].as_array().expect("recent_signals");
        assert_eq!(sigs.len(), 120);
        assert!(
            sigs.iter().any(|s| s["category"] == "account_creation_burst" && s["severity"] == "critical"),
            "Critical account_creation_burst must fire and survive 120-item truncation ahead of newer medium signals"
        );
        // Window filtering must drop signals older than 24h when window=24h is requested
        let mut aged_snap = snap.clone();
        if let Some(arr) = aged_snap.get_mut("recent_signals").and_then(Value::as_array_mut) {
            arr.push(json!({
                "signal_id": "old-signal",
                "timestamp_utc": unix_ms_to_utc_rfc3339(now_ms - 5 * 86_400 * 1_000),
                "plane": "entra_audit",
                "category": "account_creation_burst",
                "severity": "critical"
            }));
        }
        let filtered = apply_filters_to_snapshot(aged_snap, "24h", "all", "all");
        let filtered_sigs = filtered["recent_signals"].as_array().expect("filtered");
        assert!(
            !filtered_sigs.iter().any(|s| s["signal_id"] == "old-signal"),
            "apply_filters_to_snapshot(24h) must exclude signals older than 24h"
        );
    }

    #[test]
    fn routes_log_analytics_audit_rows_and_detects_cross_tenant_ropc_and_ir_bursts() {
        let key = test_hmac_key();
        let now_ms = 1_766_000_000_000_i64;
        let mut la_rows = vec![
            // SigninLogs: Cross-tenant ROPC CA notApplied
            json!({
                "TimeGenerated": "2026-12-19T10:00:00Z",
                "Type": "SigninLogs",
                "Id": "la-s-1",
                "UserPrincipalName": "alice@contoso.invalid",
                "IPAddress": "198.51.100.44",
                "ResultType": "0",
                "ConditionalAccessStatus": "notApplied",
                "AuthenticationProtocol": "ropc",
                "AuthenticationRequirement": "singleFactorAuthentication",
                "AppDisplayName": "Microsoft Azure CLI",
                "ResourceDisplayName": "Azure Resource Manager",
                "ResourceTenantId": "partner-tenant-22",
                "HomeTenantId": "home-tenant-11",
                "UserAgent": "Python-urllib/3.12"
            }),
            // AuditLogs: Partner cross-tenant setting change (PascalCase LA format)
            json!({
                "TimeGenerated": "2026-12-19T10:05:00Z",
                "Type": "AuditLogs",
                "OperationName": "Update a partner cross-tenant access setting",
                "InitiatedBy": { "user": { "userPrincipalName": "secadmin@contoso.invalid", "ipAddress": "198.51.100.99" } },
                "TargetResources": [{ "displayName": "CrossTenantAccessPolicy", "id": "partner-tenant-22" }]
            }),
            // AuditLogs: PIM permanent active Global Admin grant
            json!({
                "TimeGenerated": "2026-12-19T10:06:00Z",
                "Type": "AuditLogs",
                "OperationName": "Add member to role in PIM completed (permanent)",
                "InitiatedBy": { "user": { "userPrincipalName": "shared-ga@contoso.invalid", "ipAddress": "198.51.100.99" } },
                "TargetResources": [{ "displayName": "Global Administrator", "id": "role-ga" }]
            }),
        ];
        // AuditLogs: DismissUser burst (10 events)
        for i in 0..10 {
            la_rows.push(json!({
                "TimeGenerated": format!("2026-12-19T10:{:02}:00Z", 10 + i),
                "Type": "AuditLogs",
                "OperationName": "DismissUser",
                "InitiatedBy": { "app": { "displayName": "AutoDismissApp" } },
                "TargetResources": [{ "userPrincipalName": format!("risky-{i}@contoso.invalid"), "id": format!("u-{i}") }]
            }));
        }
        let meta = AnalysisEnvelopeMeta {
            window: "7d",
            measurement_state: "measured",
            reason: "ok",
            signins_status: "not_configured",
            audits_status: "not_configured",
            la_status: "measured",
            now_ms,
        };
        let snap = analyze_entra_payloads_with_key(&[], &[], &la_rows, &meta, &key);
        assert_eq!(snap["summary"]["signins_evaluated"], 1);
        assert_eq!(snap["summary"]["audit_events_evaluated"], 12);
        let sigs = snap["recent_signals"].as_array().expect("recent_signals");
        assert!(
            sigs.iter().any(|s| s["category"] == "cross_tenant_ropc_bypass"),
            "expected cross_tenant_ropc_bypass signal"
        );
        assert!(
            sigs.iter().any(|s| s["category"] == "ca_policy_change" && s["mitre_technique"] == "T1199"),
            "expected LA AuditLogs partner cross-tenant setting change"
        );
        assert!(
            sigs.iter().any(|s| s["category"] == "privileged_role_change" && s["severity"] == "critical"),
            "expected LA AuditLogs PIM permanent role grant"
        );
        assert!(
            sigs.iter().any(|s| s["category"] == "risk_dismissal_burst" && s["severity"] == "critical"),
            "expected LA AuditLogs DismissUser burst"
        );
        // Zero-PII boundary must hold strictly
        assert!(!snap.to_string().contains('@'), "raw email leaked into monitor snapshot");
    }

    #[test]
    fn signins_without_a_protocol_are_never_called_complete() {
        let read = |records: Vec<Value>| SurfaceCollectResult { status: "measured", records, reason: None };
        let v1 = read(vec![json!({ "id": "a", "clientAppUsed": "Mobile Apps and Desktop clients" })]);
        assert!(signins_limited(&v1, &read(Vec::new())));
        assert!(!signins_limited(&v1, &read(vec![json!({ "AuthenticationProtocol": "ropc" })])));
        let mut rows = v1.records;
        add_new_records(&mut rows, vec![json!({ "id": "a" }), json!({ "id": "b" })]);
        assert_eq!(rows.len(), 2);
    }
}
