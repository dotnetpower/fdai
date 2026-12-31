// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Runs the live Core path over invented Entra ID attacks and normal work, poll by poll, in the shape of
//! Microsoft Graph and of Log Analytics, up to the alerts people receive.
#![forbid(unsafe_code)]

use super::identity_watch::{IdentityWatch, LookBack};
use super::{parse_entra_and_graph_agentic_logs, time_and_decode::normalize_telemetry_rows};
use crate::subscription_shield_gateway::alerts_of_signals_for_test;
use fdai_contracts::subscription_security::{AttackPathSeverity, SecurityActivitySignal};
use fdai_domain_core::subscription_security_shield::{
    parse_entra_signin_record_from_json, parse_m365_audit_record_from_json,
};
use fdai_http_runtime::serde_json::{self, json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[path = "../../../../../crates/core/fdai-domain-core/src/subscription_security_shield/identity_attack_scenarios.rs"]
mod scenarios;
use scenarios::{log_analytics_answer, Event, Table};

const DAY: i64 = 86_400_000;

fn watch() -> IdentityWatch {
    let mut w = IdentityWatch::default();
    w.set_context(
        Some(&[
            json!({"id": "office", "isTrusted": true, "ipRanges": [{"cidrAddress": "192.0.2.0/26"}]}),
            json!({"id": "bad", "ipRanges": [{"cidrAddress": "203.0.113.66/32"}]}),
        ]),
        Some(&[json!({"state": "enabled", "grantControls": {"builtInControls": ["block"]}, "conditions": {
            "users": {"includeUsers": ["All"]}, "applications": {"includeApplications": ["All"]}, "locations": {"includeLocations": ["bad"]}}})]),
    );
    w
}

/// All polls of a scenario. Returns the findings and the alerts that were delivered.
fn run(events: &[Event], la: bool) -> (BTreeMap<String, SecurityActivitySignal>, Vec<(AttackPathSeverity, String)>) {
    let mut w = watch();
    let mut found = BTreeMap::new();
    let mut polls = Vec::new();
    let ends: BTreeSet<i64> = events.iter().map(|e| e.at_ms + 60_000).collect();
    let last = ends.iter().max().copied().unwrap_or(0);
    for now in ends {
        let seen: Vec<&Event> = events.iter().filter(|e| e.at_ms <= now && e.at_ms > now - 45 * 60_000).collect();
        let payloads: Vec<Value> = if la {
            vec![log_analytics_answer(&seen)]
        } else {
            [false, true].iter().map(|audit| {
                let mut rows: Vec<&&Event> = seen.iter().filter(|e| (e.table == Table::Audit) == *audit).collect();
                rows.sort_by_key(|e| std::cmp::Reverse(e.at_ms));
                json!({"value": rows.iter().map(|e| e.row.clone()).collect::<Vec<_>>()})
            }).collect()
        };
        let (mut signals, mut signins, mut audits) = (Vec::new(), Vec::new(), Vec::new());
        for p in &payloads {
            signals.extend(parse_entra_and_graph_agentic_logs(p, now));
            for row in normalize_telemetry_rows(p) {
                let audit = row.get("SourceTable").and_then(Value::as_str) == Some("AuditLogs") || row.get("activityDateTime").is_some();
                if audit {
                    audits.push(parse_m365_audit_record_from_json(&row, now));
                } else {
                    signins.push(parse_entra_signin_record_from_json(&row, now));
                }
            }
        }
        w.complete(&mut signals, &[] as &[LookBack], &signins, &audits, now);
        // Daily work needs some days until it is known; only its last day counts here.
        if last - now < DAY {
            found.extend(signals.iter().map(|s| (s.signal_id.clone(), s.clone())));
            polls.push((now, signals));
        }
    }
    (found, alerts_of_signals_for_test(polls))
}

#[test]
fn every_kind_of_step_is_found_and_the_grave_ones_raise_an_alert() {
    let mut missed = Vec::new();
    for s in scenarios::attacks().into_iter().chain(scenarios::neighbouring_steps()) {
        for la in [false, true] {
            let (found, alerts) = run(&s.events, la);
            let hit = s.expect.iter().any(|p| found.keys().any(|id| id.starts_with(p)));
            let alert = alerts.iter().any(|(sev, _)| *sev <= AttackPathSeverity::High);
            println!("{}|{}|{}|{}|{:?}", s.id, if la { "la" } else { "graph" }, hit, alerts.len(), alerts.iter().map(|(s, _)| format!("{s:?}")).collect::<BTreeSet<_>>());
            for t in alerts.iter().map(|(_, t)| t.split(" | ").next().unwrap_or("").to_owned()).collect::<BTreeSet<_>>() {
                println!("   {t}");
            }
            if !hit || !alert {
                missed.push(format!("{} (log analytics: {la}) hit {hit}, alerts {alerts:?}, found {:?}", s.id, found.keys().collect::<Vec<_>>()));
            }
        }
    }
    assert!(missed.is_empty(), "{}", missed.join("\n"));
}

#[test]
fn normal_work_raises_no_alert() {
    let mut noisy = Vec::new();
    for s in scenarios::normal_work() {
        for la in [false, true] {
            let (_, alerts) = run(&s.events, la);
            if !alerts.is_empty() {
                noisy.push(format!("{} (log analytics: {la}) raised {alerts:?}", s.id));
            }
        }
    }
    assert!(noisy.is_empty(), "{}", noisy.join("\n"));
}

#[test]
fn the_last_part_of_a_whole_attack_raises_one_critical_alert_that_tells_the_story() {
    for la in [false, true] {
        let (_, alerts) = run(&scenarios::whole_attack(), la);
        let critical: Vec<_> = alerts.iter().filter(|(s, t)| *s == AttackPathSeverity::Critical && t.contains("Attack on an account in progress")).collect();
        assert!(!critical.is_empty(), "{alerts:?}");
        println!("whole attack, log analytics {la}: {} alerts\n{}", alerts.len(), alerts.iter().map(|(s, t)| format!("{s:?} {}", t.chars().take(260).collect::<String>())).collect::<Vec<_>>().join("\n"));
    }
}
