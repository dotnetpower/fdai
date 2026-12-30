// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Readiness behavior for tiers, direct Activity Log reads, alert intake, and optional allowlists.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use super::*;
use ReadinessAdvisorySeverity::{Blocker, Info, Warning};

const T0: i64 = 1_780_279_200_000;

/// Every core allowlist and baseline is filled; the new extended allowlists are left empty.
fn configured_policy() -> MandatoryMonitoringPolicy {
    let one = |v: &str| vec![String::from(v)];
    let map =
        |k: &str, v: &str| BTreeMap::from([(String::from(k), BTreeSet::from([String::from(v)]))]);
    MandatoryMonitoringPolicy {
        cicd_principals: one("sp-cicd"),
        allowed_key_callers: one("sp-ops"),
        allowed_observer_principals: one("mi-observer"),
        allowed_rbac_callers: one("admin"),
        approved_ai_subscriptions: one("sub-1"),
        approved_ai_regions: one("koreacentral"),
        approved_webjobs: one("nightly"),
        allowed_egress_destinations: one("example.invalid"),
        approved_aoai_model_max_capacity: BTreeMap::from([(String::from("gpt-4o"), 10)]),
        known_ips_by_actor: map("sp-ops", "10.0.0.5"),
        known_kv_callers: map("kv-1", "oid-1"),
        known_aoai_ips: map("aoai-1", "10.0.0.9"),
        break_glass_accounts: one("bg@example.invalid"),
        enable_kudu_artifact_probe: true,
        ..MandatoryMonitoringPolicy::default()
    }
}

fn compliant_report() -> MandatoryMonitoringReport {
    MandatoryMonitoringReport {
        evaluated_at_ms: T0,
        control_statuses: mandatory_control_ids()
            .into_iter()
            .map(|id| (String::from(id), MandatoryEvaluationStatus::Compliant))
            .collect(),
        ..MandatoryMonitoringReport::default()
    }
}

fn deployed_ctx() -> MandatoryMonitoringRuntimeContext {
    MandatoryMonitoringRuntimeContext {
        observer_enabled: true,
        scheduler_enabled: true,
        pg_persistence_configured: true,
        live_observer_connected: true,
        webhook_auth_configured: true,
        last_report: Some(compliant_report()),
        ..MandatoryMonitoringRuntimeContext::default()
    }
}

fn direct(ok: usize, total: usize) -> Option<ActivityLogDirectReadStatus> {
    Some(ActivityLogDirectReadStatus {
        subscriptions_total: total,
        subscriptions_ok: ok,
        subscriptions_scoped: 0,
        last_success_ms: (ok > 0).then_some(T0),
        last_error: (ok < total).then(|| String::from("http 403")),
    })
}

fn silent(table: &str) -> TelemetryTableHealth {
    TelemetryTableHealth {
        table_name: String::from(table),
        subscription_id: String::new(),
        row_count_24h: 0,
    }
}

fn eval(ctx: &MandatoryMonitoringRuntimeContext) -> MandatoryMonitoringReadinessReport {
    evaluate_mandatory_monitoring_readiness(&configured_policy(), ctx)
}

fn severity(
    r: &MandatoryMonitoringReadinessReport,
    code: &str,
) -> Option<ReadinessAdvisorySeverity> {
    r.advisories
        .iter()
        .find(|a| a.code == code)
        .map(|a| a.severity)
}

fn state(r: &MandatoryMonitoringReadinessReport, cid: &str) -> ControlOperationalState {
    r.controls
        .iter()
        .find(|c| c.control_id == format!("fdai.mon.{cid}"))
        .unwrap_or_else(|| panic!("{cid}"))
        .operational_state
}

#[test]
fn report_counts_tiers_and_tolerates_older_payloads() {
    let r = eval(&deployed_ctx());
    assert_eq!(r.total_controls_registered, MANDATORY_CONTROL_COUNT);
    assert_eq!(
        (r.core_controls_registered, r.extended_controls_registered),
        (35, 15)
    );
    let extended = r
        .controls
        .iter()
        .filter(|c| c.tier == MandatoryControlTier::Extended)
        .count();
    assert_eq!((r.controls.len(), extended), (50, 15));

    let mut old = serde_json::to_value(&r).expect("serialize");
    assert_eq!(old["controls"][49]["tier"], "extended");
    old.as_object_mut()
        .expect("object")
        .remove("core_controls_registered");
    old["controls"][0]
        .as_object_mut()
        .expect("object")
        .remove("tier");
    let back: MandatoryMonitoringReadinessReport =
        serde_json::from_value(old).expect("older payload");
    assert_eq!(back.controls[0].tier, MandatoryControlTier::Core);
}

#[test]
fn new_optional_allowlists_are_info_and_never_change_control_state() {
    let ctx = deployed_ctx();
    let without = eval(&ctx);
    let filled = MandatoryMonitoringPolicy {
        allowed_disk_export_callers: vec![String::from("sp-backup")],
        approved_high_cost_compute_callers: vec![String::from("gpu-team")],
        ..configured_policy()
    };
    let with = evaluate_mandatory_monitoring_readiness(&filled, &ctx);
    for code in [
        "empty_allowed_disk_export_callers",
        "empty_approved_high_cost_compute_callers",
    ] {
        assert_eq!(severity(&without, code), Some(Info), "{code}");
        assert_eq!(severity(&with, code), None, "{code}");
    }
    assert_eq!(without.needs_configuration_count, 0);
    assert_eq!(without.overall_status, with.overall_status);

    // With an entirely default policy the extended controls still work: none needs configuration.
    let bare = evaluate_mandatory_monitoring_readiness(&MandatoryMonitoringPolicy::default(), &ctx);
    for code in [
        "extended_controls_without_cicd_principals",
        "data_key_lookup_without_allowed_key_callers",
    ] {
        assert_eq!(severity(&bare, code), Some(Info), "{code}");
    }
    for c in bare
        .controls
        .iter()
        .filter(|c| c.tier == MandatoryControlTier::Extended)
    {
        assert_ne!(
            c.operational_state,
            ControlOperationalState::NeedsPolicyConfiguration,
            "{}",
            c.control_id
        );
    }
}

#[test]
fn extended_controls_go_silent_with_their_table() {
    let mut ctx = deployed_ctx();
    ctx.observed_tables = vec![silent("AzureActivity")];
    let r = eval(&ctx);
    assert_eq!(
        severity(&r, "telemetry_silence_azureactivity"),
        Some(Blocker)
    );
    for cid in ["al-22", "al-31", "al-32", "ex-12"] {
        assert_eq!(
            state(&r, cid),
            ControlOperationalState::DegradedTelemetrySilence,
            "{cid}"
        );
    }
    assert_ne!(
        state(&r, "ex-13"),
        ControlOperationalState::DegradedTelemetrySilence
    );

    ctx.observed_tables = vec![silent("AuditLogs")];
    let r = eval(&ctx);
    for cid in ["al-12", "ex-13", "ex-14", "ex-15"] {
        assert_eq!(
            state(&r, cid),
            ControlOperationalState::DegradedTelemetrySilence,
            "{cid}"
        );
    }
    assert_ne!(
        state(&r, "al-22"),
        ControlOperationalState::DegradedTelemetrySilence
    );
}

#[test]
fn full_direct_read_replaces_azure_activity_silence() {
    let mut ctx = deployed_ctx();
    ctx.observed_tables = vec![silent("azureactivity"), silent("AuditLogs")];
    ctx.activity_log_direct = direct(2, 2);
    let r = eval(&ctx);
    assert_eq!(severity(&r, "activity_log_direct_read"), Some(Info));
    assert_eq!(severity(&r, "telemetry_silence_azureactivity"), None);
    // AuditLogs is a separate source: still silent, still blocks al-12.
    assert_eq!(severity(&r, "telemetry_silence_auditlogs"), Some(Blocker));
    assert_eq!(
        state(&r, "al-12"),
        ControlOperationalState::DegradedTelemetrySilence
    );
    assert_ne!(
        state(&r, "al-01"),
        ControlOperationalState::DegradedTelemetrySilence
    );
    assert_eq!(r.blocker_count, 1);
}

#[test]
fn a_read_of_chosen_resource_groups_works_with_a_condition() {
    let mut ctx = deployed_ctx();
    ctx.observed_tables = vec![silent("AzureActivity")];
    ctx.activity_log_direct = Some(ActivityLogDirectReadStatus {
        subscriptions_scoped: 1,
        last_error: None,
        ..direct(0, 1).unwrap()
    });
    ctx.activity_log_coverage = Some(ActivityLogCoverageReport {
        evaluated_at_ms: T0,
        subscriptions: vec![ActivityLogSubscriptionCoverage {
            subscription_id: String::from("sub-1"),
            state: ActivityLogCoverageState::ScopedDirect,
            ..ActivityLogSubscriptionCoverage::default()
        }],
    });
    let r = eval(&ctx);
    assert_eq!(severity(&r, "activity_log_direct_read_scoped"), Some(Warning));
    for code in ["telemetry_silence_azureactivity", "activity_log_direct_read_failed", ACTIVITY_LOG_COVERAGE_GAP_ADVISORY] {
        assert_eq!(severity(&r, code), None, "{code}");
    }
    assert_eq!(state(&r, "al-22"), ControlOperationalState::ActiveWithCaveats);
}

#[test]
fn partial_direct_read_warns_and_zero_success_keeps_silence() {
    let mut ctx = deployed_ctx();
    ctx.observed_tables = vec![silent("AzureActivity")];
    ctx.activity_log_direct = direct(1, 3);
    let r = eval(&ctx);
    assert_eq!(
        severity(&r, "activity_log_direct_read_partial"),
        Some(Warning)
    );
    assert_eq!(severity(&r, "telemetry_silence_azureactivity"), None);
    assert_eq!((r.degraded_silence_count, r.blocker_count), (0, 0));
    assert_eq!(
        state(&r, "al-22"),
        ControlOperationalState::ActiveWithCaveats
    );

    ctx.activity_log_direct = direct(0, 3);
    let r = eval(&ctx);
    assert_eq!(
        severity(&r, "activity_log_direct_read_failed"),
        Some(Warning)
    );
    assert_eq!(
        severity(&r, "telemetry_silence_azureactivity"),
        Some(Blocker)
    );
    assert_eq!(
        state(&r, "al-22"),
        ControlOperationalState::DegradedTelemetrySilence
    );

    // No configured subscription proves nothing.
    ctx.activity_log_direct = direct(0, 0);
    let r = eval(&ctx);
    assert_eq!(
        severity(&r, "telemetry_silence_azureactivity"),
        Some(Blocker)
    );
    assert!(!r
        .advisories
        .iter()
        .any(|a| a.code.starts_with("activity_log_direct")));
}

#[test]
fn engine_silence_watchdog_skips_azure_activity_only_with_a_direct_read() {
    let run = |activity_log_direct_read: bool| {
        evaluate_mandatory_monitoring(
            &MandatoryMonitoringInput {
                now_ms: T0,
                telemetry_table_health: vec![silent("AzureActivity"), silent("AuditLogs")],
                activity_log_direct_read,
                ..MandatoryMonitoringInput::default()
            },
            &MandatoryMonitoringPolicy::default(),
        )
    };
    assert_eq!(run(false).abstained_count, 2);
    let r = run(true);
    assert_eq!(r.abstained_count, 1);
    assert_eq!(
        r.control_statuses["fdai.mon.al-14"],
        MandatoryEvaluationStatus::Unobserved
    );
}

#[test]
fn covered_direct_is_covered_and_partial_reads_keep_per_subscription_abstention() {
    let sub = |id: &str, state| ActivityLogSubscriptionCoverage {
        subscription_id: String::from(id),
        state,
        ..ActivityLogSubscriptionCoverage::default()
    };
    assert_eq!(
        serde_json::to_value(ActivityLogCoverageState::CoveredDirect).expect("json"),
        "covered_direct"
    );
    assert_eq!(
        ActivityLogCoverageState::CoveredDirect.as_str(),
        "covered_direct"
    );
    let mut cov = ActivityLogCoverageReport {
        evaluated_at_ms: T0,
        subscriptions: vec![sub("sub-a", ActivityLogCoverageState::CoveredDirect)],
    };
    assert!(!cov.has_gap());
    assert!(activity_log_coverage_gap_advisory(&cov).is_none());
    let mut report = compliant_report();
    apply_activity_log_coverage(&mut report, &cov);
    assert_eq!(report.abstained_count, 0);

    cov.subscriptions
        .push(sub("sub-b", ActivityLogCoverageState::Unrouted));
    apply_activity_log_coverage(&mut report, &cov);
    assert_eq!(report.abstained_count, 1);
    assert_eq!(report.findings[0].subscription_id, "sub-b");
    let adv = activity_log_coverage_gap_advisory(&cov).expect("gap");
    assert!(adv.summary_en.contains("(1 covered)") && adv.summary_en.contains("sub-b"));
    assert!(!adv.summary_en.contains("sub-a"));
}

fn intake_ctx(
    mode: AlertIntakeMode,
    local_venue: bool,
    connected: bool,
) -> MandatoryMonitoringRuntimeContext {
    MandatoryMonitoringRuntimeContext {
        webhook_auth_configured: false,
        alert_intake: AlertIntakeStatus {
            mode,
            local_venue,
            connected,
            ..AlertIntakeStatus::default()
        },
        ..deployed_ctx()
    }
}

#[test]
fn alert_intake_advisories_match_the_venue_and_mode() {
    let codes =
        |r: &MandatoryMonitoringReadinessReport| -> Vec<(String, ReadinessAdvisorySeverity)> {
            r.advisories
                .iter()
                .filter(|a| a.code.starts_with("alert_intake") || a.code.starts_with("webhook"))
                .map(|a| (a.code.clone(), a.severity))
                .collect()
        };
    let one = |code: &str, sev| vec![(String::from(code), sev)];

    let local = eval(&intake_ctx(AlertIntakeMode::None, true, false));
    assert_eq!(
        codes(&local),
        one("alert_intake_not_applicable_local", Info)
    );
    assert_eq!(local.blocker_count, 0);

    assert!(codes(&eval(&intake_ctx(AlertIntakeMode::EventHub, false, true))).is_empty());
    let down = eval(&intake_ctx(AlertIntakeMode::EventHub, false, false));
    assert_eq!(
        codes(&down),
        one("alert_intake_event_hub_disconnected", Warning)
    );
    assert_eq!(down.blocker_count, 0);

    // Deployed without any intake: today's Blocker, relaxed only by a complete direct read.
    let mut none = intake_ctx(AlertIntakeMode::None, false, false);
    assert_eq!(
        codes(&eval(&none)),
        one("webhook_auth_not_configured", Blocker)
    );
    none.activity_log_direct = direct(1, 2);
    assert_eq!(
        codes(&eval(&none)),
        one("webhook_auth_not_configured", Blocker)
    );
    none.activity_log_direct = direct(2, 2);
    let relaxed = eval(&none);
    assert_eq!(codes(&relaxed), one("webhook_auth_not_configured", Warning));
    assert_eq!(relaxed.blocker_count, 0);
    assert_ne!(
        state(&relaxed, "al-01"),
        ControlOperationalState::NeedsPolicyConfiguration
    );

    let mut entra = intake_ctx(AlertIntakeMode::Webhook, false, false);
    entra.webhook_entra_auth_available = true;
    assert_eq!(
        codes(&eval(&entra)),
        one("webhook_entra_aad_auth_only", Info)
    );
    assert_eq!(
        serde_json::to_value(AlertIntakeMode::EventHub).expect("json"),
        "event_hub"
    );
}

#[test]
fn advisory_text_is_bilingual_and_never_states_a_fixed_control_count() {
    let mut ctxs = vec![
        MandatoryMonitoringRuntimeContext::default(),
        intake_ctx(AlertIntakeMode::None, true, false),
        intake_ctx(AlertIntakeMode::EventHub, false, false),
    ];
    for d in [direct(3, 3), direct(1, 3), direct(0, 3)] {
        ctxs.push(MandatoryMonitoringRuntimeContext {
            activity_log_direct: d,
            ..deployed_ctx()
        });
    }
    for ctx in &ctxs {
        let r = evaluate_mandatory_monitoring_readiness(&MandatoryMonitoringPolicy::default(), ctx);
        for a in &r.advisories {
            for text in [
                &a.summary_en,
                &a.summary_ko,
                &a.remediation_en,
                &a.remediation_ko,
            ] {
                assert!(!text.trim().is_empty(), "{}", a.code);
                assert!(
                    !text.contains("35") && !text.contains("56"),
                    "{}: {text}",
                    a.code
                );
            }
            assert!(
                a.summary_ko.chars().any(|c| ('가'..='힣').contains(&c)),
                "{}",
                a.code
            );
        }
        for c in &r.controls {
            assert!(!c.external_prerequisites_en.is_empty(), "{}", c.control_id);
            assert!(!c.external_prerequisites_ko.is_empty(), "{}", c.control_id);
            assert!(
                !c.external_prerequisites_en.join(" ").contains("56"),
                "{}",
                c.control_id
            );
        }
    }
}
