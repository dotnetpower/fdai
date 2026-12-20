//! Regression tests for the false-positive / false-negative hardening of the ontology engine.
use super::*;
use crate::model::{AdAccessPatternRow, LogDomain};

const T0: i64 = 1_765_800_000_000;
const HOUR: i64 = 3_600_000;

struct Spec<'a> {
    ts: i64,
    sev: Severity,
    domain: LogDomain,
    rule_id: &'a str,
    mitre_id: &'a str,
    host: &'a str,
    actor: &'a str,
    source_ip: &'a str,
    outcome: &'a str,
    status: &'a str,
}

fn finding(s: Spec<'_>) -> ForensicFinding {
    ForensicFinding {
        timestamp_ms: s.ts,
        timestamp_utc: String::from("2026-12-15T01:00:00Z"),
        severity: s.sev,
        domain: s.domain,
        rule_id: s.rule_id.to_string(),
        mitre_id: s.mitre_id.to_string(),
        mitre_tactic: String::new(),
        host: s.host.to_string(),
        event_or_status: s.status.to_string(),
        actor: s.actor.to_string(),
        target_account: String::new(),
        source_ip: s.source_ip.to_string(),
        source_host: String::new(),
        proxy_ip: String::new(),
        method: String::new(),
        outcome: s.outcome.to_string(),
        target: String::from("/"),
        evidence_summary_en: String::new(),
        evidence_summary_ko: String::new(),
        source_file: String::from("sample.log"),
        source_pointer: String::from("line 1"),
        sample_evidence: None,
    }
}

fn web(ts: i64, ip: &str, outcome: &str, status: &str, sev: Severity) -> ForensicFinding {
    finding(Spec {
        ts,
        sev,
        domain: LogDomain::IisW3c,
        rule_id: "OWASP-CRS-942100",
        mitre_id: "T1190",
        host: "198.51.100.20",
        actor: "",
        source_ip: ip,
        outcome,
        status,
    })
}

#[test]
fn ransomware_stage_summary_across_unrelated_hosts_does_not_confirm_an_incident() {
    let findings: Vec<_> = [
        ("AD-SPRAY-006", "dc.example.test", "audit"),
        ("RANSOM-PRE-BACKUP-STOP-002", "backup.example.test", "maintenance"),
        ("AD-GPO-TASK-DEPLOY-036", "member.example.test", "deployment"),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (rule_id, host, actor))| finding(Spec {
        ts: T0 + i as i64 * 48 * HOUR,
        sev: Severity::Medium,
        domain: LogDomain::WindowsEvent,
        rule_id,
        mitre_id: "",
        host,
        actor,
        source_ip: "",
        outcome: "Observed",
        status: "",
    }))
    .collect();
    let report = run(&findings, &AdOperationalStats::default(), false);
    assert!(report.cross_layer_inferences.iter().any(|i| i.inference_id == "CHAIN-010"));
    assert_eq!(report.calibrated_verdict, Some(BreachVerdict::HighRiskIndicators));
    assert_eq!(report.confirmed_intrusion_episodes, 0);
}

#[test]
fn report_wide_signal_combinations_do_not_confirm_unrelated_episodes() {
    let findings: Vec<_> = [
        (LogDomain::IisW3c, "OWASP-CRS-942100", "T1190", "web.example.test", "Server Error (HTTP 500)"),
        (LogDomain::WindowsEvent, "WIN-CREDENTIAL-OBSERVATION", "T1003", "member.example.test", "Observed"),
        (LogDomain::WindowsEvent, "WIN-REMOTE-ACTIVITY", "T1021", "other.example.test", "Observed"),
        (LogDomain::WindowsEvent, "WIN-DEFENSE-CONFIG", "T1562", "av.example.test", "Observed"),
        (LogDomain::VirtualizationBackup, "BACKUP-ACTIVITY", "T1490", "backup.example.test", "Observed"),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (domain, rule_id, mitre_id, host, outcome))| finding(Spec {
        ts: T0 + i as i64 * 48 * HOUR,
        sev: Severity::High,
        domain,
        rule_id,
        mitre_id,
        host,
        actor: "",
        source_ip: "",
        outcome,
        status: "",
    }))
    .collect();
    let report = run(&findings, &AdOperationalStats::default(), true);
    for id in ["CHAIN-004", "CHAIN-005", "CHAIN-007", "CHAIN-008"] {
        assert!(report.cross_layer_inferences.iter().any(|i|
            i.inference_id == id && i.severity == Severity::High && i.confidence == "LOW"
        ), "missing review lead: {id}");
    }
    assert_eq!(report.calibrated_verdict, Some(BreachVerdict::HighRiskIndicators));
    assert_eq!(report.confirmed_intrusion_episodes, 0);
}

#[test]
fn matching_account_names_across_servers_only_warrant_investigation() {
    let findings: Vec<_> = [
        (T0, "dc.example.test"),
        (T0 + 48 * HOUR, "member.example.test"),
    ]
    .into_iter()
    .map(|(ts, host)| {
        finding(Spec {
            ts,
            sev: Severity::Medium,
            domain: LogDomain::WindowsEvent,
            rule_id: "WIN-REMOTE-ACTIVITY",
            mitre_id: "T1021",
            host,
            actor: "maintenance",
            source_ip: "",
            outcome: "Observed",
            status: "",
        })
    })
    .collect();
    let report = run(&findings, &AdOperationalStats::default(), false);
    assert!(has_chain(&report, "CHAIN-003"));
    assert_eq!(report.confirmed_intrusion_episodes, 0);
    assert_eq!(
        report.calibrated_verdict,
        Some(BreachVerdict::HighRiskIndicators)
    );
    assert!(
        report
            .priority_remediations
            .iter()
            .any(|item| item.priority == "P1")
    );
    assert!(
        report
            .priority_remediations
            .iter()
            .all(|item| item.priority != "P0")
    );
}

fn run(
    findings: &[ForensicFinding],
    ad: &AdOperationalStats,
    anti: bool,
) -> OntologyInferenceReport {
    let web = WebOperationalStats::default();
    let err = HttpErrStats::default();
    run_ontology_inference(&OntologyInput {
        findings,
        kill_chains: &[],
        geo_anomalies: &[],
        behavioral_anomalies: &[],
        missing_log_requests: &[],
        file_coverage: &[],
        detected_log_gaps: &[],
        ad_stats: ad,
        web_stats: &web,
        httperr_stats: &err,
        anti_forensics_detected: anti,
        tz_offset_min: 0,
        base_verdict: BreachVerdict::NoMajorIndicators,
    })
}

fn has_chain(onto: &OntologyInferenceReport, id: &str) -> bool {
    onto.cross_layer_inferences
        .iter()
        .any(|c| c.inference_id == id)
}

#[test]
fn probe_chain_requires_deflected_probe_before_effect() {
    let ip = "203.0.113.9";
    let ad = AdOperationalStats::default();
    let reversed = [
        web(T0, ip, "Success (HTTP 200)", "HTTP 200", Severity::Medium),
        web(
            T0 + HOUR,
            ip,
            "Not Found (HTTP 404)",
            "HTTP 404",
            Severity::Low,
        ),
    ];
    assert!(!has_chain(&run(&reversed, &ad, false), "CHAIN-001"));

    let ordered = [
        web(T0, ip, "Not Found (HTTP 404)", "HTTP 404", Severity::Low),
        web(
            T0 + HOUR,
            ip,
            "Success (HTTP 200)",
            "HTTP 200",
            Severity::Medium,
        ),
    ];
    assert!(has_chain(&run(&ordered, &ad, false), "CHAIN-001"));

    let stale = [
        web(T0, ip, "Not Found (HTTP 404)", "HTTP 404", Severity::Low),
        web(
            T0 + 30 * HOUR,
            ip,
            "Success (HTTP 200)",
            "HTTP 200",
            Severity::Medium,
        ),
    ];
    assert!(!has_chain(&run(&stale, &ad, false), "CHAIN-001"));

    let untimed = [
        web(0, ip, "Not Found (HTTP 404)", "HTTP 404", Severity::Low),
        web(0, ip, "Success (HTTP 200)", "HTTP 200", Severity::Medium),
    ];
    assert!(!has_chain(&run(&untimed, &ad, false), "CHAIN-001"));
}

fn spray_row(first_failure: i64, last_success: i64) -> AdAccessPatternRow {
    AdAccessPatternRow {
        actor: String::from("alice"),
        source_ip: String::from("10.1.1.5"),
        target_server: String::from("DC01"),
        is_dc_target: true,
        success_count: 1,
        failure_count: 5,
        privileged_4672_count: 1,
        first_failure_ms: first_failure,
        last_success_ms: last_success,
        ..AdAccessPatternRow::default()
    }
}

#[test]
fn password_guess_chain_requires_success_after_failures_within_window() {
    let mut ad = AdOperationalStats::default();
    ad.dc_access_matrix.push(spray_row(T0, T0 + HOUR));
    assert!(has_chain(&run(&[], &ad, false), "CHAIN-002"));

    ad.dc_access_matrix[0] = spray_row(T0 + HOUR, T0);
    assert!(
        !has_chain(&run(&[], &ad, false), "CHAIN-002"),
        "success before failures is a typo, not a guess"
    );

    ad.dc_access_matrix[0] = spray_row(T0, T0 + 24 * HOUR);
    assert!(!has_chain(&run(&[], &ad, false), "CHAIN-002"));

    ad.dc_access_matrix[0] = spray_row(0, 0);
    assert!(!has_chain(&run(&[], &ad, false), "CHAIN-002"));

    let mut typo = spray_row(T0, T0 + HOUR);
    typo.failure_count = 3;
    ad.dc_access_matrix[0] = typo;
    assert!(
        !has_chain(&run(&[], &ad, false), "CHAIN-002"),
        "three typos then success is routine"
    );

    let mut unprivileged = spray_row(T0, T0 + HOUR);
    unprivileged.privileged_4672_count = 0;
    ad.dc_access_matrix[0] = unprivileged;
    let onto = run(&[], &ad, false);
    assert_eq!(onto.cross_layer_inferences[0].severity, Severity::High);
    assert_eq!(onto.confirmed_intrusion_episodes, 0);
}

#[test]
fn cross_layer_episode_lists_only_evidence_tied_to_its_pivot() {
    let mut ad = AdOperationalStats::default();
    ad.dc_access_matrix.push(spray_row(T0, T0 + HOUR));
    let unrelated = finding(Spec {
        ts: T0,
        sev: Severity::High,
        domain: LogDomain::ActiveDirectory,
        rule_id: "AD-DC-ACCESS-001",
        mitre_id: "T1078",
        host: "dc9.corp.example",
        actor: "mallory",
        source_ip: "203.0.113.77",
        outcome: "Success",
        status: "Event",
    });
    let onto = run(&[unrelated], &ad, false);
    let eps: Vec<&OntologyEpisode> = onto
        .episodes
        .iter()
        .filter(|e| e.rule_ids.iter().any(|r| r == "CHAIN-002"))
        .collect();
    assert_eq!(eps.len(), 1, "{:?}", onto.episodes);
    for ep in eps {
        assert!(ep.affected_hosts.is_empty(), "{:?}", ep.affected_hosts);
        assert!(ep.source_ips.is_empty(), "{:?}", ep.source_ips);
        assert!(!ep.involved_actors.iter().any(|a| a == "mallory"));
        assert_eq!(ep.raw_alert_count, 0);
    }
}

#[test]
fn single_high_rule_on_a_domain_controller_is_suspected_not_confirmed() {
    let f = finding(Spec {
        ts: T0,
        sev: Severity::High,
        domain: LogDomain::ActiveDirectory,
        rule_id: "AD-DC-ACCESS-001",
        mitre_id: "T1078",
        host: "dc01",
        actor: "alice",
        source_ip: "10.1.1.5",
        outcome: "Success",
        status: "Event",
    });
    let onto = run(&[f], &AdOperationalStats::default(), false);
    assert_eq!(onto.confirmed_intrusion_episodes, 0);
    assert_eq!(onto.suspected_compromise_episodes, 1);
}

#[test]
fn log_clear_alone_is_high_risk_but_not_proof_of_compromise() {
    let onto = run(&[], &AdOperationalStats::default(), true);
    assert_eq!(
        onto.calibrated_verdict,
        Some(BreachVerdict::HighRiskIndicators)
    );
}

#[test]
fn shared_actor_does_not_merge_untimed_or_distant_groups() {
    let mk = |ts: i64, ip: &str| {
        finding(Spec {
            ts,
            sev: Severity::Medium,
            domain: LogDomain::WindowsEvent,
            rule_id: "WIN-LOGON-001",
            mitre_id: "T1078",
            host: "srv1",
            actor: "bob",
            source_ip: ip,
            outcome: "Success",
            status: "Event",
        })
    };
    let ad = AdOperationalStats::default();
    let untimed = run(&[mk(0, "203.0.113.1"), mk(0, "203.0.113.2")], &ad, false);
    assert_eq!(untimed.deduplicated_episode_count, 2);
    let distant = run(
        &[mk(T0, "203.0.113.1"), mk(T0 + 200 * HOUR, "203.0.113.2")],
        &ad,
        false,
    );
    assert_eq!(distant.deduplicated_episode_count, 2);
    let close = run(
        &[mk(T0, "203.0.113.1"), mk(T0 + HOUR, "203.0.113.2")],
        &ad,
        false,
    );
    assert_eq!(close.deduplicated_episode_count, 1);
}

#[test]
fn exchange_exploit_responses_are_never_treated_as_deflected() {
    let mut f = finding(Spec {
        ts: T0,
        sev: Severity::High,
        domain: LogDomain::ExchangeServer,
        rule_id: "EXCH-PROXYLOGON-001",
        mitre_id: "T1190",
        host: "exch01",
        actor: "",
        source_ip: "203.0.113.5",
        outcome: "Redirected / Unconfirmed (HTTP 302)",
        status: "HTTP 302",
    });
    assert!(!graph::is_deflected_http_finding(&f));
    f.rule_id = String::from("EXCH-SPRAY-HARVEST-006");
    assert!(graph::is_deflected_http_finding(&f));
}

#[test]
fn asset_kind_uses_name_tokens_and_anonymous_logon_is_not_a_builtin_baseline() {
    let none = BTreeSet::new();
    let kind = |h: &str| graph::infer_asset_kind(h, &none, &BTreeSet::new(), false);
    assert_eq!(
        kind("EXCH-MAIL01.corp.example"),
        OntologyNodeKind::ExchangeServer
    );
    assert_eq!(kind("mailer-proxy"), OntologyNodeKind::ServerAsset);
    assert_eq!(kind("webmail-gw"), OntologyNodeKind::ServerAsset);
    assert_eq!(kind("DC01"), OntologyNodeKind::DomainController);
    assert_eq!(kind("pdc-02"), OntologyNodeKind::DomainController);
    assert_eq!(kind("adcache"), OntologyNodeKind::ServerAsset);
    assert!(!graph::is_builtin_or_machine_account("ANONYMOUS LOGON"));
    assert!(graph::is_builtin_or_machine_account("NT AUTHORITY\\SYSTEM"));
}
