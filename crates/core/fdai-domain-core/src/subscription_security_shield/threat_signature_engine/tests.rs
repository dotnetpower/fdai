// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Exhaustive positive (every rule fires) and negative (0% false-positive benign calibration)
//! unit tests for the 136-rule Authoritative Pure-Rust Threat Signature Engine.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeSet;

use super::*;

#[test]
fn catalog_exceeds_100_unique_authoritative_rules_and_all_fire_on_realistic_telemetry() {
    let total = total_threat_rule_count();
    assert!(
        total >= 240,
        "expected >= 240 authoritative threat rules (136 base + >=100 wave-2), got {total}"
    );

    let mut seen_ids = BTreeSet::new();
    let mut fired_count = 0_usize;

    for bank in all_rule_banks() {
        for rule in bank {
            assert!(
                seen_ids.insert(rule.id),
                "duplicate rule_id detected: {}",
                rule.id
            );
            assert!(rule.id.is_ascii() && !rule.id.is_empty());
            assert!(!rule.title.is_empty());
            assert!(!rule.standard_ref.is_empty());
            assert!(!rule.mitre.is_empty());
            assert!(!rule.sample_trigger.is_empty());
            assert!(matches!(rule.owner_agent, "Heimdall" | "Vidar" | "Forseti"));

            let matches_scoped = evaluate_threat_text(rule.surface, rule.sample_trigger);
            assert!(
                matches_scoped.iter().any(|m| m.rule.id == rule.id),
                "rule {} failed to trigger on its scoped surface {:?} with payload: {}",
                rule.id,
                rule.surface,
                rule.sample_trigger
            );

            let matches_any = evaluate_threat_text(ThreatSurface::Any, rule.sample_trigger);
            assert!(
                matches_any.iter().any(|m| m.rule.id == rule.id),
                "rule {} failed to trigger on ThreatSurface::Any",
                rule.id
            );

            let first = &matches_scoped[0];
            let sig = first.to_activity_signal(
                format!("sig-{}", rule.id),
                1_700_000_000_000,
                "actor-test",
                "target-test",
            );
            assert!(sig.detail.contains(first.rule.id));
            assert!(!sig.detail.contains('\u{2014}'));
            fired_count += 1;
        }
    }

    assert_eq!(fired_count, total);

    let summary = threat_catalog_summary_json();
    assert_eq!(summary["total_rules"], total);
    assert_eq!(summary["air_gapped_ready"], true);
    assert_eq!(summary["external_dependencies"], 0);
}

#[test]
fn evasion_normalizer_catches_url_encoded_and_sql_comment_obfuscation() {
    let obf_sqli = "GET /items?id=1%20UNION/**/SELECT%20password%20FROM%20users";
    let m1 = evaluate_threat_text(ThreatSurface::L7WafHttp, obf_sqli);
    assert!(
        m1.iter().any(|m| m.rule.id == "OWASP-CRS-942100"),
        "obfuscated SQLi must trigger OWASP-CRS-942100, got: {:?}",
        m1.iter().map(|m| m.rule.id).collect::<Vec<_>>()
    );

    let double_encoded_lfi = "GET /file?name=%252e%252e%252f%252e%252e%252fetc%252fpasswd";
    let m2 = evaluate_threat_text(ThreatSurface::L7WafHttp, double_encoded_lfi);
    assert!(
        m2.iter().any(|m| m.rule.id == "OWASP-CRS-930100"),
        "double-encoded path traversal must trigger OWASP-CRS-930100"
    );
}

#[test]
fn real_raw_production_logs_trigger_canonical_rules_without_synthetic_labels() {
    let raw_cases: &[(ThreatSurface, &str, &str)] = &[
        (ThreatSurface::EndpointEdrXdr, "EDR ProcessCreate: tool.exe sekurlsa::logonpasswords", "SIGMA-EDR-CRED-003"),
        (ThreatSurface::EndpointEdrXdr, "EDR ProcessCreate: C:\\Temp\\mimikatz.exe", "SIGMA-EDR-CRED-003"),
        (ThreatSurface::EndpointEdrXdr, "EDR ProcessCreate: lsadump::dcsync /user:krbtgt", "SIGMA-EDR-CRED-004"),
        (ThreatSurface::EndpointEdrXdr, "PowerShell ScriptBlock: [Ref].Assembly AmsiInitFailed = true", "SIGMA-EDR-PS-011"),
        (ThreatSurface::EndpointEdrXdr, "ProcessCreate cmdline=\"reg save HKLM\\SAM C:\\temp\\s.hiv\"", "SIGMA-AD-SAM-005"),
        (ThreatSurface::EndpointEdrXdr, "PowerShell ScriptBlock: Add-MpPreference -ExclusionPath C:\\Users\\Public", "SIGMA-WIN-DEFEXCL-016"),
        (ThreatSurface::EndpointEdrXdr, "auditd execve: chmod u+s /tmp/runner", "SIGMA-LIN-SUID-021"),
        (ThreatSurface::EndpointEdrXdr, "auditd execve: setcap cap_setuid+ep /usr/local/bin/py", "SIGMA-LIN-CAP-022"),
        (ThreatSurface::EndpointEdrXdr, "bash audit: unset HISTFILE && history -c", "SIGMA-LIN-HIST-026"),
        (ThreatSurface::EndpointEdrXdr, "macOS ESF exec: xattr -d com.apple.quarantine /tmp/app", "SIGMA-MAC-GATEKEEPER-030"),
        (ThreatSurface::EndpointEdrXdr, "Sysmon ImageLoad: C:\\ProgramData\\GodPotato-NET4.exe", "SIGMA-WIN-POTATO-015"),
        (ThreatSurface::L7WafHttp, "POST /clients/MyCRL HTTP/1.1 status=200", "CISA-KEV-CHECKPOINT-GW"),
        (ThreatSurface::L7WafHttp, "POST /mgmt/tm/util/bash X-F5-Auth-Token: abc", "CISA-KEV-F5-BIGIP"),
        (ThreatSurface::L7WafHttp, "REDIS TCP cmd: CONFIG SET dir /root/.ssh", "OWASP-DB-REDIS-UNAUTH"),
        (ThreatSurface::CloudIam, "Snowflake Query: COPY INTO @ext_s3_stage FROM customers", "MITRE-SAAS-SNOW-005"),
        (ThreatSurface::CloudIam, "CloudTrail eventName=ModifyInstanceMetadataOptions HttpTokens=optional", "MITRE-CLOUD-EC2-008"),
        (ThreatSurface::CloudIam, "CloudTrail eventName=ModifyDBSnapshotAttribute all", "MITRE-CLOUD-SQL-010"),
        (ThreatSurface::KubernetesSupplyChain, "K8s Ingress annotation nginx.ingress.kubernetes.io/auth-url=http://127.0.0.1", "MS-K8S-INGRESS-022"),
    ];

    for (surface, raw_log, expected_rule) in raw_cases {
        let hits = evaluate_threat_text(*surface, raw_log);
        assert!(
            hits.iter().any(|m| m.rule.id == *expected_rule),
            "raw production log `{raw_log}` failed to trigger expected rule {expected_rule}; got: {:?}",
            hits.iter().map(|m| m.rule.id).collect::<Vec<_>>()
        );
    }
}

#[test]
fn benign_production_telemetry_produces_zero_false_positives_across_all_surfaces() {
    let benign_cases: &[(ThreatSurface, &str)] = &[
        (ThreatSurface::L7WafHttp, "GET /api/v1/operations/threat-map HTTP/2 200 OK user_agent=Mozilla/5.0"),
        (ThreatSurface::L7WafHttp, "GET /healthz HTTP/1.1 200 OK user_agent=kube-probe/1.30"),
        (ThreatSurface::L7WafHttp, "POST /api/v1/orders body={\"sku\":\"A100\",\"qty\":2,\"currency\":\"KRW\"}"),
        (ThreatSurface::CloudIam, "Entra SignIn user=operator@contoso.com status=0 mfa=satisfied country=KR"),
        (ThreatSurface::CloudIam, "Azure Activity operation=Microsoft.Resources/subscriptions/read status=Succeeded"),
        (ThreatSurface::KubernetesSupplyChain, "K8s Audit verb=create kind=Deployment namespace=prod image=acr.company.internal/api:v2.4.1"),
        (ThreatSurface::KubernetesSupplyChain, "K8s Audit verb=get resource=pods namespace=monitoring actor=prometheus"),
        (ThreatSurface::EndpointEdrXdr, "EDR ProcessCreate: /usr/bin/systemd-journald pid=412 uid=0"),
        (ThreatSurface::EndpointEdrXdr, "DB Host Audit: scheduled-nightly-backup completed in 42s"),
        (ThreatSurface::DdosVolumetric, "NetFlow Summary: normal steady traffic 180 pps 1.4 Mbps status=healthy"),
        (ThreatSurface::AiLlmMcp, "AI Assistant: summarize last 24h incident response SLA metrics for Korea Central"),
        (ThreatSurface::Any, "Standard console read-only status refresh for operations dashboard"),
    ];

    for (surface, payload) in benign_cases {
        let matches = evaluate_threat_text(*surface, payload);
        assert!(
            matches.is_empty(),
            "false positive on benign {:?} payload `{payload}`: {:?}",
            surface,
            matches.iter().map(|m| m.rule.id).collect::<Vec<_>>()
        );
    }
}

#[test]
fn round4_rule_catalog_invariants_evasion_and_fp_precision() {
    // 1. Every rule token across all banks must be lowercase, non-empty, and free of `/*` or
    //    double-spaces so no dead/unmatchable pattern can silently enter the catalog.
    for bank in all_rule_banks() {
        for rule in bank {
            for pat in rule
                .all_of
                .iter()
                .chain(rule.any_of.iter())
                .chain(rule.exclude_any.iter())
            {
                assert!(
                    !pat.is_empty(),
                    "rule {} contains an empty matcher token",
                    rule.id
                );
                assert!(
                    !pat.bytes().any(|b| b.is_ascii_uppercase()),
                    "rule {} contains uppercase dead token `{pat}` (normalizer lowercases input)",
                    rule.id
                );
                assert!(
                    !pat.contains("/*"),
                    "rule {} contains unmatchable `/*` token `{pat}`",
                    rule.id
                );
                assert!(
                    !pat.contains("  "),
                    "rule {} contains unmatchable double-space token `{pat}`",
                    rule.id
                );
            }
        }
    }

    // 2. JWT alg:none base64url header (previously dead due to uppercase G/O/J in rule) must fire.
    let jwt_hits = evaluate_threat_text(
        ThreatSurface::L7WafHttp,
        "GET /api/v1/admin Authorization: Bearer eyJhbGciOiJub25lIiwidHlwIjoiSldUIn0.eyJzdWIiOiJhZG1pbiJ9.",
    );
    assert!(
        jwt_hits.iter().any(|m| m.rule.id == "OWASP-API2-JWT-NONE"),
        "base64url JWT alg:none token must trigger OWASP-API2-JWT-NONE"
    );

    // 3. >8KiB padded payload must still detect trailing SQLi (head+tail scan).
    let padded_sqli = format!(
        "GET /search?padding={} UNION SELECT password FROM users",
        "a".repeat(MAX_NORMALIZE_BYTES + 256)
    );
    let padded_hits = evaluate_threat_text(ThreatSurface::L7WafHttp, &padded_sqli);
    assert!(
        padded_hits.iter().any(|m| m.rule.id == "OWASP-CRS-942100"),
        "trailing SQLi past 8KiB padding must not bypass detection"
    );

    // 4. MySQL versioned executable comment `/*!50000UNION*/` must unwrap and trigger SQLi.
    let mysql_ver = evaluate_threat_text(
        ThreatSurface::L7WafHttp,
        "GET /items?id=1 /*!50000UNION*/ /*!50000SELECT*/ password FROM users",
    );
    assert!(
        mysql_ver.iter().any(|m| m.rule.id == "OWASP-CRS-942100"),
        "MySQL versioned comment SQLi must trigger OWASP-CRS-942100"
    );

    // 5. Bare digits `500121` in epoch timestamps or transaction IDs must NOT FP as MFA Fatigue,
    //    while explicit Entra errorCode=500121 must still trigger.
    let ts_benign = evaluate_threat_text(
        ThreatSurface::CloudIam,
        "Entra SignIn user=ops@contoso.com ts=1750012100000 tx_id=500121 status=0 mfa=satisfied",
    );
    assert!(
        ts_benign.is_empty(),
        "bare timestamp/tx digits containing 500121 must not FP: {:?}",
        ts_benign.iter().map(|m| m.rule.id).collect::<Vec<_>>()
    );
    let mfa_err = evaluate_threat_text(
        ThreatSurface::CloudIam,
        "Entra SignIn user=ops@contoso.com errorCode=500121 status=Failure",
    );
    assert!(mfa_err.iter().any(|m| m.rule.id == "MITRE-CLOUD-IAM-002"));

    // 6. Benign PHP/ASPX upload endpoints & image uploads must NOT FP as WebShell upload,
    //    while executable script filename uploads must trigger.
    for benign_upload in [
        "GET /upload.php HTTP/1.1 200 OK",
        "GET /forms/upload.aspx HTTP/1.1 200 OK",
        "POST /upload.php filename=avatar.png HTTP/1.1 200 OK",
    ] {
        let hits = evaluate_threat_text(ThreatSurface::L7WafHttp, benign_upload);
        assert!(
            !hits.iter().any(|m| m.rule.id == "OWASP-A04-WEBSHELL-UP"),
            "benign upload `{benign_upload}` must not FP as webshell"
        );
    }
    let evil_upload = evaluate_threat_text(
        ThreatSurface::L7WafHttp,
        "POST /api/upload filename=diagnostics.php HTTP/1.1 200 OK",
    );
    assert!(
        evil_upload
            .iter()
            .any(|m| m.rule.id == "OWASP-A04-WEBSHELL-UP"),
        "executable .php filename upload must trigger OWASP-A04-WEBSHELL-UP"
    );
}

#[test]
fn every_rule_that_fires_has_a_filter_word_in_its_text() {
    for surface in [ThreatSurface::KubernetesSupplyChain, ThreatSurface::AiLlmMcp, ThreatSurface::L7WafHttp] {
        let words = threat_filter_words(surface);
        println!("{surface:?} {} {words:?}", words.len());
        for rule in all_rule_banks().into_iter().flatten().filter(|r| r.surface == surface) {
            let text = rule.sample_trigger.to_ascii_lowercase();
            assert!(words.iter().any(|w| text.contains(w.as_str())), "{}: {text}", rule.id);
        }
    }
}
