// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use crate::domains::operations::mandatory_alert_intake_api::{
    fetch_core_alert_intake, intake_payload, TF_EVENT_HUB, TF_EVENT_HUB_VERIFIED, TF_WEBHOOK,
};
use crate::domains::operations::mandatory_fix_guide::{
    cause_guide, describe, Fix, ALERT_INTAKE_HREF, CAUSE_GUIDES, SCOPE_HREF,
};
use crate::domains::operations::mandatory_readiness_api::{
    add_open_alerts, array_of, checking_count, console_summary, fetch_core_readiness, live_response, watch_of, Watch,
    offline_response, CoreServiceTokens, CoreUnavailable,
};
use crate::upstream::UpstreamClient;
use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    evaluate_mandatory_monitoring_readiness, mandatory_control_ids, MandatoryMonitoringPolicy,
    MandatoryMonitoringRuntimeContext, MANDATORY_CONTROL_COUNT,
};
use std::collections::BTreeSet;
use std::path::Path;

const TEST_TOKEN: &str = "readiness-proxy-test-token";

fn tokens(operator: Option<&str>) -> CoreServiceTokens {
    CoreServiceTokens {
        internal: None,
        operator: operator.map(String::from),
    }
}

fn repo_file(path: &str) -> Result<String, String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    std::fs::read_to_string(root.join(path)).map_err(|e| format!("{path}: {e}"))
}

async fn spawn_stub_core(path: &'static str, body: Value) -> Result<String, String> {
    let app = Router::new().route(
        path,
        get(move |headers: HeaderMap| {
            let body = body.clone();
            async move {
                let ok = headers
                    .get("x-fdai-operator-token")
                    .and_then(|v| v.to_str().ok())
                    == Some(TEST_TOKEN);
                if ok {
                    (StatusCode::OK, Json(body))
                } else {
                    // A denied body must never be mistaken for a live report.
                    (
                        StatusCode::UNAUTHORIZED,
                        Json(json!({"total_controls_registered": MANDATORY_CONTROL_COUNT})),
                    )
                }
            }
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| e.to_string())?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Ok(format!("http://{addr}"))
}

const READINESS: &str = "/api/v1/mandatory-monitoring/readiness";
const INTAKE: &str = "/api/v1/mandatory-monitoring/alert-intake";

#[tokio::test]
async fn core_readiness_returns_live_report_when_service_token_matches() -> Result<(), String> {
    let base = spawn_stub_core(
        READINESS,
        json!({
            "total_controls_registered": MANDATORY_CONTROL_COUNT,
            "live_observer_connected": true
        }),
    )
    .await?;
    let live = fetch_core_readiness(&UpstreamClient::new(base), None, &tokens(Some(TEST_TOKEN)))
        .await
        .map_err(|e| e.code().to_string())?;
    assert_eq!(live["live_observer_connected"], true);
    Ok(())
}

#[tokio::test]
async fn core_failures_are_distinguished_and_never_look_live() -> Result<(), String> {
    let ok = tokens(Some(TEST_TOKEN));
    let base = spawn_stub_core(READINESS, json!({"error": "not a readiness report"})).await?;
    let core = UpstreamClient::new(base);
    let denied = fetch_core_readiness(&core, None, &tokens(None)).await;
    assert_eq!(denied.err(), Some(CoreUnavailable::Refused));
    let malformed = fetch_core_readiness(&core, None, &ok).await;
    assert_eq!(malformed.err(), Some(CoreUnavailable::InvalidResponse));
    // This stub has no intake route, like a Core that predates it.
    let older = fetch_core_alert_intake(&core, None, &ok).await;
    assert_eq!(older.err(), Some(CoreUnavailable::Unsupported));
    let down = UpstreamClient::new(String::from("http://127.0.0.1:1"));
    let unreachable = fetch_core_readiness(&down, None, &ok).await;
    assert_eq!(unreachable.err(), Some(CoreUnavailable::Unreachable));
    Ok(())
}

/// The Core client is process-wide, so test order decides which of the two reasons is reported.
const NO_CORE: [&str; 2] = ["core_unreachable", "core_not_configured"];

fn reason_is_no_core(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|reason| NO_CORE.contains(&reason))
}

async fn get_api(uri: &str) -> Result<Value, String> {
    let mut state = state_for_url(String::from("http://127.0.0.1:1"));
    state.db = crate::db::DbHandle::from_dsn_opt(None, false);
    let req = Request::builder()
        .uri(uri)
        .body(Body::empty())
        .map_err(|e| e.to_string())?;
    let resp = send_oneshot(build_router(state), req).await;
    assert_eq!(resp.status(), StatusCode::OK);
    read_json(resp).await
}

#[tokio::test]
async fn offline_answer_is_labelled_and_carries_no_live_numbers() -> Result<(), String> {
    let body = get_api("/api/v1/operations/mandatory-monitoring-readiness").await?;
    assert_eq!(body["snapshot_kind"], "offline_catalog");
    assert!(
        reason_is_no_core(&body["unavailable_reason"]),
        "{}",
        body["unavailable_reason"]
    );
    assert_eq!(body["false_healthy_blocked"], true);
    assert_eq!(body["live_observer_connected"], false);
    assert_eq!(body["overall_status"], "offline_catalog_only");
    assert!(body["console_summary"].is_null());
    let map = body.as_object().ok_or("not an object")?;
    for (key, value) in map.iter().filter(|(k, _)| k.ends_with("_count")) {
        assert!(
            value.is_null(),
            "{key} is shown as a current number: {value}"
        );
    }
    assert_eq!(map.keys().filter(|k| k.ends_with("_count")).count(), 9);
    let controls = body["controls"].as_array().ok_or("missing controls")?;
    assert_eq!(controls.len(), MANDATORY_CONTROL_COUNT);
    assert!(controls
        .iter()
        .all(|c| c["operational_state"] == "unobserved"));
    // Gaps computed from an empty default policy are not claims about the real one.
    let advisories = body["advisories"].as_array().ok_or("missing advisories")?;
    assert!(!advisories.is_empty() && advisories.iter().all(|a| a["auto_detectable"] == false));
    Ok(())
}

#[test]
fn a_control_carries_its_unchecked_alerts_only_when_they_were_read() {
    let controls = json!({ "controls": [{ "control_id": "fdai.mon.al-14" }, { "control_id": "fdai.mon.al-01" }] });
    let alerts = json!([{ "category": "fdai.mon.al-14" }, { "category": "fdai.mon.al-14", "observation": "x [actor=a; also_controls=al-01,zz]" }, { "category": "other" }]);
    let mut body = controls.clone();
    let high = json!([{ "category": "fdai.mon.al-01", "target_deleted": true }]);
    add_open_alerts(&mut body, &json!({ "measurement_status": "measured", "alerts": alerts, "watch_alerts": high }));
    assert_eq!((&body["controls"][0]["open_high_alerts"], &body["controls"][1]["open_high_alerts"]), (&json!(0), &json!(1)));
    assert_eq!((&body["controls"][0]["open_deleted_target_alerts"], &body["controls"][1]["open_deleted_target_alerts"]), (&json!(0), &json!(1)));
    assert_eq!(body["controls"][0]["open_critical_alerts"], 2);
    assert_eq!(body["controls"][1]["open_critical_alerts"], 1, "named by the alert of another control");
    let mut unread = controls.clone();
    add_open_alerts(&mut unread, &json!({ "measurement_status": "not-measured", "alerts": [] }));
    assert_eq!(unread, controls);
}

/// Every advisory code in the engine source, resolving `const` names.
fn engine_codes() -> Result<BTreeSet<String>, String> {
    const DIR: &str =
        "crates/core/fdai-domain-core/src/subscription_security_shield/mandatory_monitoring";
    let sources = [
        "readiness.rs",
        "readiness_intake.rs",
        "activity_log_coverage.rs",
        "identity_sources.rs",
        "network_egress.rs",
    ]
    .iter()
    .map(|f| repo_file(&format!("{DIR}/{f}")))
    .collect::<Result<Vec<_>, _>>()?;
    let all = sources.concat();
    let literals = |text: &str| -> Vec<String> {
        text.split('"')
            .skip(1)
            .step_by(2)
            .map(String::from)
            .collect()
    };
    let mut codes = BTreeSet::new();
    let mut sites = 0;
    // `code: <expression>,` directly before `severity`, in every advisory constructor.
    for chunk in all.split("PolicyReadinessAdvisory {").skip(1) {
        let Some((_, rest)) = chunk.split_once("code: ") else {
            continue;
        };
        let Some((expr, _)) = rest.split_once("severity") else {
            continue;
        };
        if expr.trim_start().starts_with("String") {
            continue; // the struct definition
        }
        sites += 1;
        let found = literals(expr);
        if !found.is_empty() {
            codes.extend(found);
        } else if !expr.starts_with("s(code)") {
            let name = expr
                .trim_start_matches("s(")
                .split(')')
                .next()
                .unwrap_or_default();
            let value = all
                .split_once(&format!("const {name}: &str = \""))
                .and_then(|(_, r)| r.split('"').next())
                .ok_or(format!("cannot resolve advisory code {name}"))?;
            codes.insert(value.to_string());
        }
    }
    for call in all.split("optional_allowlist_advisory(").skip(1).chain(all.split("(advisory(").skip(1)) {
        if let Some(first) = call.trim_start().strip_prefix('"') {
            codes.insert(first.split('"').next().unwrap_or_default().to_string());
        }
    }
    assert!(sites >= 30, "advisory scan found only {sites} constructors");
    Ok(codes)
}

#[test]
fn every_engine_advisory_code_has_a_place_to_fix_it() -> Result<(), String> {
    let codes = engine_codes()?;
    assert!(
        codes.len() >= 40,
        "advisory scan found only {} codes",
        codes.len()
    );
    let missing: Vec<_> = codes.iter().filter(|c| cause_guide(c).is_none()).collect();
    assert!(
        missing.is_empty(),
        "codes without a fix target: {missing:?}"
    );
    // The scan itself must see what the engine really emits.
    let report = evaluate_mandatory_monitoring_readiness(
        &MandatoryMonitoringPolicy::default(),
        &MandatoryMonitoringRuntimeContext::default(),
    );
    for advisory in &report.advisories {
        assert!(
            codes.contains(&advisory.code),
            "scan missed {}",
            advisory.code
        );
    }
    // No stale rows, apart from the causes that only the Console knows.
    for guide in CAUSE_GUIDES {
        assert!(
            codes.contains(guide.code)
                || ["no_evidence_yet", "evaluation_abstained", "no_budget_alert_yet"].contains(&guide.code),
            "{} is no longer emitted",
            guide.code
        );
    }
    Ok(())
}

#[test]
fn fixes_follow_the_agreed_destinations() {
    for (code, fix) in [
        ("activity_log_coverage_gap", Fix::Scope),
        ("telemetry_silence_azureactivity", Fix::Setup("activity")),
        ("webhook_auth_not_configured", Fix::AlertIntake),
        ("alert_intake_event_hub_disconnected", Fix::AlertIntake),
        ("empty_allowed_key_callers", Fix::Setup("work")),
        ("empty_allowed_egress_allowlist", Fix::Setup("egress")),
        ("kudu_artifact_probe_disabled_by_policy", Fix::Environment),
        ("empty_kv_caller_baseline", Fix::Learned),
    ] {
        assert_eq!(cause_guide(code).map(|g| g.fix), Some(fix), "{code}");
    }
    for code in [
        "policy_file_load_failed",
        "prereq_entra_p2_identity_protection",
    ] {
        assert!(
            matches!(
                cause_guide(code).map(|g| g.fix),
                Some(Fix::Instruction { .. })
            ),
            "{code}"
        );
    }
    let unknown = describe(
        "brand_new_code",
        &json!({"remediation_en": "Do X", "remediation_ko": "X 하기"}),
    );
    assert_eq!(unknown["fix"]["kind"], "instruction");
    assert_eq!(unknown["fix"]["copy_ko"], "X 하기");
    assert!(unknown["fix"]["href"]
        .as_str()
        .unwrap_or_default()
        .is_empty());
    for (code, setup) in [
        ("telemetry_silence_auditlogs", "entra"),
        ("telemetry_silence_appservicehttplogs", "resources"),
        ("telemetry_silence_azureactivity", "activity"),
        ("egress_paths_unwatched", "flow"),
        ("telemetry_silence_unknowntable", ""),
    ] {
        assert_eq!(describe(code, &json!({}))["setup"], setup, "{code}");
    }
    // Each link names a setting that the rules screen has.
    let setups = include_str!("../../../../templates/shared/monitoring-setup.js");
    for guide in CAUSE_GUIDES {
        if let Fix::Setup(id) = guide.fix {
            assert!(setups.contains(&format!("{{ id: \"{id}\"")), "{}", guide.code);
        }
    }
}

#[test]
fn link_targets_exist_in_the_console() {
    use crate::template_loader::{EMBEDDED_GOVERNANCE, EMBEDDED_SETTINGS};
    let anchor = ALERT_INTAKE_HREF.split('#').nth(1).unwrap_or_default();
    assert!(!anchor.is_empty() && EMBEDDED_SETTINGS.contains(&format!("id=\"{anchor}\"")));
    assert!(EMBEDDED_SETTINGS.contains("data-panel-id=\"settings-integrations\""));
    assert_eq!(SCOPE_HREF, "/settings/scope");
    assert!(EMBEDDED_SETTINGS.contains("data-panel-id=\"settings-scope\""));
    assert!(EMBEDDED_GOVERNANCE.contains("standard === \"mandatory-monitoring\""));
}

#[test]
fn terraform_settings_use_real_variables() -> Result<(), String> {
    let variables = repo_file("infra/variables.tf")?;
    let mut snippets = vec![TF_EVENT_HUB, TF_EVENT_HUB_VERIFIED, TF_WEBHOOK];
    snippets.extend(CAUSE_GUIDES.iter().filter_map(|g| match g.fix {
        Fix::Instruction { copy, .. } if copy.contains(" = ") => Some(copy),
        _ => None,
    }));
    let mut checked = 0;
    for line in snippets
        .iter()
        .flat_map(|s| s.lines())
        .filter(|l| !l.starts_with('#'))
    {
        let Some((name, _)) = line.split_once('=') else {
            continue;
        };
        let name = name.trim();
        assert!(
            variables.contains(&format!("variable \"{name}\"")),
            "unknown variable {name}"
        );
        checked += 1;
    }
    assert!(checked >= 13, "only {checked} assignments checked");
    // The one sensitive variable is named, never assigned.
    assert!(variables.contains("variable \"alert_webhook_url\""));
    assert!(!TF_WEBHOOK
        .lines()
        .any(|l| l.starts_with("alert_webhook_url")));
    Ok(())
}

#[test]
fn summary_counts_working_controls_and_ranks_causes_by_impact() {
    let control = |id: &str, tier: &str, state: &str| json!({"control_id": id, "tier": tier, "operational_state": state});
    let report = json!({
        "controls": [
            control("fdai.mon.al-01", "core", "active"),
            control("fdai.mon.al-02", "core", "active_with_caveats"),
            control("fdai.mon.al-03", "core", "needs_policy_configuration"),
            control("fdai.mon.ex-13", "extended", "degraded_telemetry_silence"),
            control("fdai.mon.ex-14", "extended", "degraded_telemetry_silence"),
            control("fdai.mon.ex-15", "extended", "unobserved"),
            control("fdai.mon.ex-08", "core", "warming_up"),
        ],
        "advisories": [
            {"code": "empty_allowed_key_callers", "category": "allowlist_config", "severity": "warning",
             "affected_controls": ["fdai.mon.al-02", "fdai.mon.al-03"]},
            {"code": "telemetry_silence_auditlogs", "category": "telemetry_silence", "severity": "blocker",
             "policy_key": "AuditLogs", "affected_controls": ["fdai.mon.ex-13", "fdai.mon.ex-14"]},
            {"code": "prereq_activity_log_100_rule_quota", "category": "external_azure_prerequisite",
             "severity": "info", "affected_controls": ["fdai.mon.al-01", "fdai.mon.al-03"]},
        ]
    });
    let summary = console_summary(&report);
    assert_eq!(
        summary["tiers"],
        json!([
            {"tier": "core", "registered": 4, "working": 4, "with_conditions": 2},
            {"tier": "extended", "registered": 3, "working": 0, "with_conditions": 0},
        ])
    );
    let causes = summary["causes"].as_array().cloned().unwrap_or_default();
    let seen: Vec<_> = causes
        .iter()
        .map(|c| {
            (
                c["code"].as_str().unwrap_or_default(),
                c["controls"].as_array().map_or(0, Vec::len),
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("telemetry_silence_auditlogs", 2),
            ("empty_allowed_key_callers", 1),
            ("no_evidence_yet", 1),
            ("evaluation_abstained", 1),
        ]
    );
    assert_eq!(
        causes[0]["title_en"],
        "No logs arrived in the last 24 hours: AuditLogs"
    );
    assert_eq!(causes[1]["fix"]["href"], "/governance/rules?tab=watch&item=setup:work");
    let gaps: Vec<_> = causes.iter().map(|c| c["gaps"].as_array().map_or(0, Vec::len)).collect();
    assert_eq!(gaps, [2, 0, 1, 0], "only missing records keep a control from seeing something");
    // A prerequisite that stops nothing is a note, not a cause.
    assert_eq!(summary["notes"].as_array().map(Vec::len), Some(1));
}

/// Every row is a state that a running service reported, and what it means for the operator.
#[test]
fn a_control_counts_as_detecting_whenever_it_can_find_something() {
    let advisory = |code: &str, category: &str, severity: &str| json!({"code": code, "category": category, "severity": severity, "affected_controls": ["fdai.mon.al-01"]});
    let list = advisory("empty_cicd_principals_allowlist", "allowlist_config", "warning");
    let paths = advisory("egress_paths_unwatched", "telemetry_coverage", "warning");
    let baseline = advisory("empty_actor_ip_baseline", "baseline_warmup", "warning");
    let blocker = advisory("webhook_auth_not_configured", "alert_intake", "blocker");
    for (state, judged, nothing_read, advisories, expected) in [
        ("active", "compliant", false, vec![], Watch::On),
        ("active_with_caveats", "violated", false, vec![], Watch::On),
        ("needs_policy_configuration", "compliant", false, vec![&list], Watch::Tune),
        ("needs_policy_configuration", "unobserved", false, vec![&list, &paths], Watch::Gap),
        ("needs_policy_configuration", "compliant", false, vec![&list, &blocker], Watch::Gap),
        ("warming_up", "compliant", false, vec![&baseline], Watch::Part),
        ("warming_up", "abstained", false, vec![], Watch::Part),
        ("warming_up", "abstained", true, vec![], Watch::Gap),
        ("active_with_caveats", "abstained", false, vec![&paths], Watch::Part),
        ("degraded_telemetry_silence", "compliant", false, vec![], Watch::Gap),
        ("disabled_by_policy", "compliant", false, vec![], Watch::Gap),
        ("unobserved", "unobserved", false, vec![], Watch::Gap),
    ] {
        let control = json!({"control_id": "fdai.mon.al-01", "tier": "core", "operational_state": state, "evaluation_status": judged, "nothing_read": nothing_read});
        let report = json!({"controls": [control.clone()], "advisories": advisories});
        assert_eq!(watch_of(&report, &control), expected, "{state} {judged} {nothing_read}");
        let summary = console_summary(&report);
        let gaps = array_of(&summary, "causes").iter().filter(|c| !array_of(c, "gaps").is_empty()).count();
        assert_eq!(gaps > 0, expected == Watch::Gap, "each gap says why: {state} {judged} {summary}");
        assert_eq!(live_response(report)["controls"][0]["watch"].is_string(), true);
    }
}

#[test]
fn the_cost_control_says_what_it_waits_for() {
    let report = json!({"controls": [{"control_id": "fdai.mon.ex-06", "tier": "core", "operational_state": "unobserved", "evaluation_status": "unobserved"}], "advisories": []});
    let summary = console_summary(&report);
    assert_eq!(summary["causes"][0]["code"], "no_budget_alert_yet");
    assert_eq!(summary["causes"][0]["fix"]["href"], ALERT_INTAKE_HREF);
}

#[test]
fn a_service_that_just_started_reads_as_checking_and_not_as_stopped() -> Result<(), String> {
    let report = |first_check_running| {
        let context = MandatoryMonitoringRuntimeContext {
            observer_enabled: true,
            scheduler_enabled: true,
            first_check_running,
            ..MandatoryMonitoringRuntimeContext::default()
        };
        serde_json::to_value(evaluate_mandatory_monitoring_readiness(&MandatoryMonitoringPolicy::default(), &context))
            .map_err(|e| e.to_string())
    };
    let waiting = |code: &Value| code == "no_evidence_yet" || code == "collector_feed_unobserved";
    let started = live_response(report(true)?);
    let states = |body: &Value, state: &str| array_of(body, "controls").iter().filter(|c| c["operational_state"] == state).count();
    let checking = states(&started, "first_check");
    assert!(checking > 0 && states(&started, "unobserved") == 0, "{checking}");
    let waits = array_of(&started, "controls").iter().filter(|c| c["watch"] == "check").count();
    assert!(waits >= checking && waits == checking_count(&report(true)?), "{waits}");
    assert!(!array_of(&started, "controls").iter().any(|c| c["watch"] == "gap"), "nothing is missing before the first check");
    for list in ["causes", "notes"] {
        assert!(!array_of(&started["console_summary"], list).iter().any(|c| waiting(&c["code"])), "{list}");
    }
    let settled = live_response(report(false)?);
    assert_eq!((states(&settled, "first_check"), checking_count(&report(false)?)), (0, 0));
    assert!(array_of(&settled["console_summary"], "causes").iter().any(|c| waiting(&c["code"])));
    Ok(())
}

#[test]
fn every_stopped_control_has_a_cause_in_a_real_report() -> Result<(), String> {
    let report = evaluate_mandatory_monitoring_readiness(
        &MandatoryMonitoringPolicy::default(),
        &MandatoryMonitoringRuntimeContext {
            observer_enabled: true,
            scheduler_enabled: true,
            live_observer_connected: true,
            ..MandatoryMonitoringRuntimeContext::default()
        },
    );
    let report = serde_json::to_value(report).map_err(|e| e.to_string())?;
    let summary = console_summary(&report);
    let working: u64 = summary["tiers"]
        .as_array()
        .ok_or("tiers")?
        .iter()
        .filter_map(|t| t["working"].as_u64())
        .sum();
    assert_eq!(
        working, 0,
        "nothing was observed, so nothing may count as working"
    );
    let explained: BTreeSet<&str> = summary["causes"]
        .as_array()
        .ok_or("causes")?
        .iter()
        .flat_map(|c| c["controls"].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(explained, mandatory_control_ids().into_iter().collect());
    Ok(())
}

#[tokio::test]
async fn alert_intake_forwards_only_known_fields() -> Result<(), String> {
    let base = spawn_stub_core(
        INTAKE,
        json!({
            "mode": "event_hub", "local_venue": false, "connected": true, "topic": "mandatory-alerts",
            "last_alert_ms": 1_790_000_000_000_i64, "last_alert_rule": "fdai-mon-al-24",
            "alerts_received": 3, "alerts_dispatched": 2,
            "last_error": "denied: SharedAccessKey=abc", "webhook_auth_configured": false,
            "activity_log_direct": null, "bootstrap": "ns.example.invalid:9093"
        }),
    )
    .await?;
    let raw =
        fetch_core_alert_intake(&UpstreamClient::new(base), None, &tokens(Some(TEST_TOKEN))).await;
    let body = intake_payload(raw);
    assert_eq!(body["availability"], "live");
    assert_eq!(body["status"]["alerts_received"], 3);
    let text = body.to_string();
    assert!(
        !text.contains("example.invalid") && !text.contains("SharedAccessKey"),
        "{text}"
    );
    Ok(())
}

#[test]
fn verified_setting_is_offered_only_after_an_event_hub_receipt() {
    let status = |mode: &str, last: Value, received: u64| {
        Ok(json!({
            "mode": mode, "connected": true, "last_alert_ms": last, "alerts_received": received
        }))
    };
    let offered = |body: Value| body["terraform"]["event_hub_verified"].clone();
    assert_eq!(
        offered(intake_payload(status(
            "event_hub",
            json!(1_790_000_000_000_i64),
            1
        ))),
        json!(TF_EVENT_HUB_VERIFIED)
    );
    assert!(offered(intake_payload(status("event_hub", Value::Null, 0))).is_null());
    assert!(offered(intake_payload(status(
        "webhook",
        json!(1_790_000_000_000_i64),
        1
    )))
    .is_null());
    assert!(offered(intake_payload(Err(CoreUnavailable::Unreachable))).is_null());
}

#[tokio::test]
async fn alert_intake_says_when_core_cannot_answer() -> Result<(), String> {
    let body = get_api("/api/v1/operations/mandatory-monitoring-alert-intake").await?;
    assert!(
        reason_is_no_core(&body["availability"]),
        "{}",
        body["availability"]
    );
    assert!(body["status"].is_null());
    assert_eq!(body["terraform"]["event_hub"], TF_EVENT_HUB);
    assert_eq!(
        intake_payload(Err(CoreUnavailable::Unsupported))["availability"],
        "core_unsupported"
    );
    Ok(())
}

#[test]
fn readiness_card_is_wired_and_free_of_a_fixed_count() -> Result<(), String> {
    for token in [
        "id=\"mandatoryReadinessCard\"",
        "id=\"mandatoryReadinessBody\"",
        "/api/v1/operations/mandatory-monitoring-readiness",
    ] {
        assert!(
            TEMPLATE.contains(token),
            "operations template is missing {token}"
        );
    }
    assert!(!TEMPLATE.contains("mandatory35") && !TEMPLATE.contains("필수 35"));
    let offline = offline_response(CoreUnavailable::NotConfigured);
    assert_eq!(offline["unavailable_reason"], "core_not_configured");
    for file in [
        "components/mandatory-monitoring.js",
        "operations/scripts/15-mandatory-readiness.js",
        "settings/scripts/12-azure-alert-intake.js",
        "settings/scripts/13-graph-mail.js",
        "settings/scripts/14-mail-sign-in.js",
        "settings/scripts/15-alert-mail-preview.js",
    ] {
        let source = repo_file(&format!("console_rs/templates/{file}"))?;
        for banned in ["innerHTML", "insertAdjacentHTML", "35", "style:"] {
            assert!(!source.contains(banned), "{file} contains {banned}");
        }
    }
    Ok(())
}
