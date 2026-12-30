// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Runs the detection over invented attacks and normal work, poll by poll, in the shape of Microsoft
//! Graph and of Log Analytics.

use super::super::{
    evaluate_entra_signin_records, evaluate_m365_audit_records, parse_entra_signin_record_from_json,
    parse_m365_audit_record_from_json,
};
use super::*;
use ::serde_json::{self, json};

#[path = "identity_attack_scenarios.rs"]
mod scenarios;
use scenarios::{Event, Scenario, Table, NOW_MS};

const FRESH: i64 = 45 * MINUTE;

fn context() -> IdentityContext {
    IdentityContext::from_graph(
        &[
            json!({"id": "office", "isTrusted": true, "ipRanges": [{"cidrAddress": "192.0.2.0/26"}, {"cidrAddress": "2001:db8:1::/48"}]}),
            json!({"id": "bad", "isTrusted": false, "ipRanges": [{"cidrAddress": "203.0.113.66/32"}]}),
            json!({"id": "far", "countriesAndRegions": ["AQ"]}),
            json!({"id": "draft", "ipRanges": [{"cidrAddress": "198.51.100.0/24"}]}),
        ],
        &[
            json!({"state": "enabled", "grantControls": {"builtInControls": ["block"]}, "conditions": {
                "users": {"includeUsers": ["All"]}, "applications": {"includeApplications": ["All"]}, "locations": {"includeLocations": ["bad", "far"]}}}),
            json!({"state": "disabled", "grantControls": {"builtInControls": ["block"]}, "conditions": {
                "users": {"includeUsers": ["All"]}, "applications": {"includeApplications": ["All"]}, "locations": {"includeLocations": ["draft"]}}}),
        ],
    )
}

fn parse(events: &[&Event], la: bool) -> (Vec<EntraSignInRecord>, Vec<M365AuditRecord>) {
    let row = |e: &Event| if la { scenarios::to_log_analytics(e) } else { e.row.clone() };
    let mut newest_first = events.to_vec();
    newest_first.sort_by_key(|e| std::cmp::Reverse(e.at_ms));
    let (a, s): (Vec<&Event>, Vec<&Event>) = newest_first.into_iter().partition(|e| e.table == Table::Audit);
    (
        s.iter().map(|e| parse_entra_signin_record_from_json(&row(e), NOW_MS)).collect(),
        a.iter().map(|e| parse_m365_audit_record_from_json(&row(e), NOW_MS)).collect(),
    )
}

/// What Core does at each poll, from the first event to the last.
fn run(ctx: &IdentityContext, events: &[Event], la: bool) -> Vec<SecurityActivitySignal> {
    let mut history = IdentityHistory::default();
    let mut all: BTreeMap<String, SecurityActivitySignal> = BTreeMap::new();
    let polls: BTreeSet<i64> = events.iter().map(|e| e.at_ms + MINUTE).collect();
    let last = polls.iter().max().copied().unwrap_or(NOW_MS);
    for now in polls {
        let window: Vec<&Event> = events.iter().filter(|e| e.at_ms <= now && e.at_ms > now - FRESH).collect();
        let (signins, audits) = parse(&window, la);
        history.ingest(&signins, &audits, Some(now), now);
        let mut signals = evaluate_entra_signin_records(&signins, now).signals;
        signals.extend(evaluate_m365_audit_records(&audits, now).signals);
        history.refine(ctx, &mut signals, now, FRESH);
        // Daily work needs some days until it is known; only its last day counts here.
        if last - now < DAY {
            all.extend(signals.into_iter().map(|s| (s.signal_id.clone(), s)));
        }
    }
    all.into_values().collect()
}

fn ids(s: &[SecurityActivitySignal]) -> Vec<String> {
    s.iter().map(|x| format!("{}={} [{}]", x.signal_id, x.anomaly_score_x100, x.detail)).collect()
}

#[test]
fn every_kind_of_step_is_found_in_both_log_shapes() {
    let ctx = context();
    let mut missed = Vec::new();
    for s in scenarios::attacks().into_iter().chain(scenarios::neighbouring_steps()) {
        for la in [false, true] {
            let got = run(&ctx, &s.events, la);
            // Rules 2, 6 and so on name the main rule first; every scenario needs at least one of them.
            if !s.expect.iter().any(|p| got.iter().any(|g| g.signal_id.starts_with(p))) {
                missed.push(format!("{} (log analytics: {la}) got {:?}", s.id, ids(&got)));
            }
        }
    }
    assert!(missed.is_empty(), "{}", missed.join("\n"));
}

#[test]
fn normal_work_stays_quiet_in_both_log_shapes() {
    let ctx = context();
    let mut noisy = Vec::new();
    for Scenario { id, events, .. } in scenarios::normal_work() {
        for (la, ctx) in [(false, &ctx), (true, &ctx), (false, &IdentityContext::default())] {
            let got: Vec<_> = run(ctx, &events, la).into_iter().filter(|s| s.anomaly_score_x100 >= super::super::account_alerts::ALERT_SCORE && !accepted(id, &s.signal_id)).collect();
            if !got.is_empty() {
                noisy.push(format!("{id} (log analytics: {la}) raised {:?}", ids(&got)));
            }
        }
    }
    assert!(noisy.is_empty(), "{}", noisy.join("\n"));
}

/// The removal of a user's sign-in method by a help desk is a weak sign, it raises no alert of its own.
fn accepted(scenario: &str, id: &str) -> bool {
    scenario.starts_with("Q11") && id.starts_with("entra-mfa-delete-")
}

#[test]
fn a_whole_attack_is_one_incident_with_its_steps_in_order() {
    let ctx = context();
    for la in [false, true] {
        let got = run(&ctx, &scenarios::whole_attack(), la);
        let incidents: BTreeSet<&str> = got.iter().filter(|s| s.signal_id.starts_with("entra-identity-incident-")).map(|s| s.signal_id.as_str()).collect();
        assert_eq!(incidents.len(), 1, "{:?}", ids(&got));
        let text = &got.iter().find(|s| s.signal_id.starts_with("entra-identity-incident-")).unwrap().detail;
        let steps = [
            "wrong passwords for 30 accounts", "stopped by MFA", "password-only sign-in", "secret added to an application",
            "application signed in from a new address", "administrator role given", "user risk dismissed x15", "accounts or applications deleted x25",
        ];
        let at: Vec<usize> = steps.iter().map(|s| text.find(s).unwrap_or_else(|| panic!("`{s}` is not in {text}"))).collect();
        assert!(at.windows(2).all(|w| w[0] < w[1]), "wrong order: {text}");
        // The deletion of the last day belongs to the same case.
        let deletion = got.iter().find(|s| s.signal_id.starts_with("entra-mass-user-delete-")).expect("deletion");
        assert!(deletion.target_node_id.starts_with(IDENTITY_INCIDENT_NODE_PREFIX), "{deletion:?}");
    }
}

#[test]
fn late_repeated_and_unordered_events_give_the_same_incident() {
    let ctx = context();
    let events = scenarios::whole_attack();
    let (signins, audits) = parse(&events.iter().collect::<Vec<_>>(), false);
    let incident = |h: &IdentityHistory| h.evaluate(&ctx, NOW_MS, FRESH).signals.into_iter()
        .find(|s| s.signal_id.starts_with("entra-identity-incident-")).expect("incident");

    let mut plain = IdentityHistory::default();
    plain.ingest(&signins, &audits, Some(NOW_MS), NOW_MS);
    let expected = incident(&plain);

    // Everything twice, the directory changes first, in reverse order.
    let mut mixed = IdentityHistory::default();
    let (mut s2, mut a2) = (signins.clone(), audits.clone());
    s2.reverse();
    a2.reverse();
    mixed.ingest(&[], &a2, Some(NOW_MS), NOW_MS);
    mixed.ingest(&s2, &audits, Some(NOW_MS), NOW_MS);
    mixed.ingest(&signins, &[], Some(NOW_MS), NOW_MS);
    assert_eq!(mixed.len(), plain.len());
    assert_eq!(incident(&mixed), expected);

    // The first sign-in arrives hours after everything that followed it.
    let (late, rest): (Vec<_>, Vec<_>) = signins.into_iter().partition(|r| r.error_code == Some(0) && r.user_principal_name.contains('@'));
    let mut h = IdentityHistory::default();
    h.ingest(&rest, &audits, Some(NOW_MS - 3 * HOUR), NOW_MS);
    h.ingest(&late, &[], Some(NOW_MS), NOW_MS);
    assert_eq!(incident(&h).detail, expected.detail);
}

#[test]
fn a_missing_step_does_not_break_the_chain() {
    let ctx = context();
    let events = scenarios::whole_attack();
    // Without the application sign-ins, and without the attempts before the entry.
    let without: Vec<Event> = events.into_iter().filter(|e| e.table != Table::ServicePrincipal && !e.row["id"].as_str().is_some_and(|i| i.contains("-50126-"))).collect();
    let got = run(&ctx, &without, false);
    let text = &got.iter().find(|s| s.signal_id.starts_with("entra-identity-incident-")).expect("incident").detail;
    assert!(text.contains("password-only sign-in") && text.contains("accounts or applications deleted"), "{text}");
}

#[test]
fn an_old_finding_is_not_reported_again_and_a_look_back_is_no_news() {
    let ctx = context();
    let events = scenarios::whole_attack();
    let (signins, audits) = parse(&events.iter().collect::<Vec<_>>(), false);
    let mut h = IdentityHistory::default();
    h.ingest(&signins, &audits, None, NOW_MS);
    assert!(h.evaluate(&ctx, NOW_MS + 2 * HOUR, FRESH).signals.is_empty());
}

#[test]
fn near_misses_stay_quiet() {
    let ctx = context();
    let of = |id: &str| scenarios::attacks().into_iter().find(|s| s.id.starts_with(id)).unwrap().events;
    let has = |events: &[Event], p: &str| run(&ctx, events, false).iter().any(|s| s.signal_id.starts_with(p));
    // Two accounts instead of three.
    assert!(!has(&of("03")[..2], "entra-account-cluster-"));
    // Nine accounts switched on, four users without sign-in methods.
    assert!(!has(&of("17b")[..9], "entra-mass-account-enable-"));
    assert!(!has(&of("17c")[..2], "entra-mfa-removal-burst-"));
    // The password was reset before the account was switched on again.
    let mut events = of("19");
    let mut reset = events[1].clone();
    reset.at_ms += HOUR;
    reset.row["id"] = json!("reset");
    reset.row["activityDateTime"] = json!(scenarios::iso(reset.at_ms));
    reset.row["activityDisplayName"] = json!("Reset user password");
    events.push(reset);
    assert!(!has(&events, "entra-contained-account-enabled-"));
    // The new owner created the application.
    let mut events = of("30");
    let mut create = events[0].clone();
    create.row["id"] = json!("create");
    create.row["activityDisplayName"] = json!("Add application");
    events.push(create);
    assert!(!has(&events, "entra-owner-then-secret-"));
    // Five sign-ins of a build agent that has a new address every day.
    let rotating: Vec<Event> = of("07").into_iter().enumerate().map(|(n, mut e)| {
        if n < 5 { e.row["ipAddress"] = json!(format!("198.51.100.{n}")); }
        e
    }).collect();
    assert!(!has(&rotating, "entra-sp-new-source-"));
    // The change of sign-in method comes from the office, days after the sign-in.
    let mut events = of("32");
    events[0].at_ms -= 2 * DAY;
    events[0].row["createdDateTime"] = json!(scenarios::iso(events[0].at_ms));
    assert!(!has(&events, "entra-persistence-after-signin-"));
}

#[test]
fn addresses_and_policies_are_read_as_the_tenant_means_them() {
    let ctx = context();
    assert!(ctx.is_trusted("192.0.2.10") && ctx.is_trusted("192.0.2.10:4711") && ctx.is_trusted("2001:db8:1::5") && ctx.is_trusted("10.1.2.3"));
    assert!(!ctx.is_trusted("192.0.2.70") && !ctx.is_trusted("") && !ctx.is_trusted("unknown"));
    assert_eq!(ctx.blocked, ["203.0.113.66/32"], "a policy that is switched off blocks nothing");
    assert_eq!(ctx.blocked_countries, ["AQ"]);
}

#[test]
fn a_busy_tenant_stays_within_its_limits() {
    let mut h = IdentityHistory::default();
    let mut signins: Vec<EntraSignInRecord> = (0..MAX_SIGNINS + 5_000).map(|n| EntraSignInRecord {
        timestamp_ms: NOW_MS - 1_000 * n as i64,
        event_id: format!("e{n}"),
        user_principal_name: format!("user{}@contoso.example", n % 900),
        ip_address: format!("198.51.{}.{}", n % 90, n % 250),
        error_code: Some(if n % 10 == 0 { 50126 } else { 0 }),
        user_agent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36".into(),
        ..EntraSignInRecord::default()
    }).collect();
    signins.push(EntraSignInRecord {
        timestamp_ms: NOW_MS - 7 * DAY, event_id: "attack".into(), user_principal_name: "ada@contoso.example".into(), ip_address: "203.0.113.5".into(),
        error_code: Some(0), authentication_protocol: "ropc".into(), ..EntraSignInRecord::default()
    });
    h.ingest(&signins, &[], Some(NOW_MS), NOW_MS);
    assert_eq!(h.signins.len(), MAX_SIGNINS);
    assert!(h.signins.values().any(|s| s.rec.event_id == "attack"), "ordinary sign-ins are forgotten first");
    let started = std::time::Instant::now();
    let _ = h.evaluate(&context(), NOW_MS, FRESH);
    assert!(started.elapsed().as_secs() < 20, "took {:?}", started.elapsed());
}

fn signin(id: &str, at: i64, who: &str, ip: &str, code: i64, proto: &str) -> EntraSignInRecord {
    EntraSignInRecord {
        timestamp_ms: at, event_id: id.into(), user_principal_name: who.into(), ip_address: ip.into(), error_code: Some(code),
        authentication_protocol: proto.into(), user_agent: "python-requests/2.32.3".into(), ..EntraSignInRecord::default()
    }
}

#[test]
fn a_flood_of_wrong_passwords_does_not_push_out_the_sign_in_that_worked() {
    let mut h = IdentityHistory::default();
    let mut rows = vec![signin("worked", NOW_MS - 6 * HOUR, "ada@contoso.example", "203.0.113.5", 0, "ropc")];
    rows.extend((0..MAX_SIGNINS as i64 + 5_000).map(|n| signin(&format!("f{n}"), NOW_MS - 5 * HOUR + n * 100, &format!("user{}@contoso.example", n % 900), "203.0.113.6", 50126, "ropc")));
    h.ingest(&rows, &[], Some(NOW_MS), NOW_MS);
    assert_eq!(h.signins.len(), MAX_SIGNINS);
    assert!(h.signins.values().any(|s| s.rec.event_id == "worked"));
}

#[test]
fn an_attacker_who_stays_for_days_does_not_become_usual() {
    let mut h = IdentityHistory::default();
    let ip = "203.0.113.5";
    let mut rows: Vec<EntraSignInRecord> = (0..8).map(|n| signin(&format!("f{n}"), NOW_MS - 6 * DAY + n, &format!("user{n}@contoso.example"), ip, 50126, "ropc")).collect();
    rows.extend((0..6).map(|d| signin(&format!("d{d}"), NOW_MS - d * DAY - MINUTE, "ada@contoso.example", ip, 0, "ropc")));
    h.ingest(&rows, &[], Some(NOW_MS), NOW_MS);
    assert!(!h.is_routine("ada@contoso.example", ip, NOW_MS));
    assert_eq!(h.daily_work(&rows[8]), None);
    // An office where many people mistype their password but also get in stays usual.
    let mut office = IdentityHistory::default();
    let mut rows: Vec<EntraSignInRecord> = Vec::new();
    for n in 0..8 {
        let who = format!("user{n}@contoso.example");
        rows.push(signin(&format!("f{n}"), NOW_MS - 6 * DAY + n, &who, ip, 50126, ""));
        rows.extend((0..6).map(|d| signin(&format!("{n}-{d}"), NOW_MS - d * DAY - MINUTE, &who, ip, 0, "")));
    }
    office.ingest(&rows, &[], Some(NOW_MS), NOW_MS);
    assert!(office.is_routine("user3@contoso.example", ip, NOW_MS));
}

#[test]
fn what_is_remembered_has_a_limit() {
    let mut h = IdentityHistory::default();
    for poll in 0..6 {
        let rows: Vec<EntraSignInRecord> = (0..40_000).map(|n| {
            signin(&format!("{poll}-{n}"), NOW_MS - 7 * DAY + (poll * 40_000 + n) * 1_000, "ada@contoso.example", &format!("198.51.{}.{}", n / 250, n % 250), 0, "")
        }).collect();
        h.ingest(&rows, &[], Some(NOW_MS), NOW_MS);
    }
    assert!(h.signin_ids.len() <= MAX_IDS && h.signins.len() <= MAX_SIGNINS);
    assert!(h.success_days["ada@contoso.example"].len() <= MAX_SOURCES_OF_ONE);
    assert!(h.signin_ids.contains_key("5-39999"), "the newest are kept");
}

#[test]
fn a_chosen_name_cannot_break_out_of_its_quotes() {
    let bad = M365AuditRecord {
        timestamp_ms: NOW_MS, event_id: "x".into(), actor: "eve@contoso.example".into(), operation: "Set domain authentication".into(),
        target_hint: format!("a`b\n[link](https://contoso.example)\u{202e}{}", "z".repeat(5_000)), result_status: "success".into(),
        ..M365AuditRecord::default()
    };
    let mut h = IdentityHistory::default();
    h.ingest(&[], &[bad], Some(NOW_MS), NOW_MS);
    let report = h.evaluate(&context(), NOW_MS, FRESH);
    assert!(!report.signals.is_empty());
    for s in &report.signals {
        assert!(s.detail.matches('`').count() % 2 == 0 && !s.detail.contains(['\n', '\u{202e}']) && s.detail.chars().count() < 600, "{}", s.detail);
    }
}

#[test]
fn many_changes_beside_many_sign_ins_are_judged_in_time() {
    let mut h = IdentityHistory::default();
    let signins: Vec<EntraSignInRecord> = (0..MAX_SIGNINS as i64).map(|n| signin(&format!("s{n}"), NOW_MS - n * 1_000, &format!("user{}@contoso.example", n % 900), &format!("203.0.{}.{}", n % 90, n % 250), 0, "ropc")).collect();
    let audits: Vec<M365AuditRecord> = (0..MAX_AUDITS as i64).map(|n| M365AuditRecord {
        timestamp_ms: NOW_MS - n * 2_000, event_id: format!("a{n}"), actor: format!("user{}@contoso.example", n % 900), operation: "User registered security info".into(),
        result_status: "success".into(), client_ip: format!("203.0.{}.{}", n % 90, n % 250), ..M365AuditRecord::default()
    }).collect();
    h.ingest(&signins, &audits, Some(NOW_MS), NOW_MS);
    let started = std::time::Instant::now();
    let _ = h.evaluate(&context(), NOW_MS, FRESH);
    println!("WORST {:?}", started.elapsed());
    assert!(started.elapsed().as_secs() < 20, "took {:?}", started.elapsed());
}
