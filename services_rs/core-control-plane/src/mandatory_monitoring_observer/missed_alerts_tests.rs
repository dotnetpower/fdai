// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::expect_used)]

use super::*;
use fdai_http_runtime::serde_json::json;

const T0: i64 = 1_767_225_600_000;
const VAULT: &str = "/subscriptions/sub-1/resourcegroups/rg/providers/microsoft.keyvault/vaults/kv-shop";

fn finding(control: &str, target: &str, at: i64) -> MandatoryControlFinding {
    serde_json::from_value(json!({
        "control_id": format!("fdai.mon.{control}"), "priority": "medium", "severity": "high", "channel": "teams_only",
        "direct_azure_alert_sms": false, "status": "violated", "actor": "Someone@example.invalid", "source_ip": "", "target_resource": target,
        "subscription_id": "sub-1", "event_time_ms": at, "title_en": "x", "title_ko": "x", "evidence": [], "governance_proposal_hint": null
    }))
    .expect("a finding")
}

fn told(kind: &str, resource: &str, text: &str, last_ms: i64) -> Told {
    Told { kind: format!("fdai.mon.{kind}"), resource: resource.into(), text: text.into(), last_ms }
}

#[test]
fn only_a_stretch_that_one_read_could_cover_is_crowded() {
    let spread: Vec<i64> = (0..10).map(|n| T0 + n * HOUR_MS).collect();
    assert_eq!(crowded(spread.clone(), 8), []);
    // Seven records in six hours, wherever the stretch begins.
    assert_eq!(crowded(spread, 7), [(T0, T0 + 9 * HOUR_MS)]);
    let two = [0, 1, 2, 600, 601, 602, 1_400].map(|minutes| T0 + minutes * MINUTE_MS).to_vec();
    assert_eq!(crowded(two, 3), [(T0, T0 + 2 * MINUTE_MS), (T0 + 600 * MINUTE_MS, T0 + 602 * MINUTE_MS)]);
    assert_eq!(crowded(Vec::new(), 3), []);
}

#[test]
fn an_act_that_an_alert_tells_about_is_not_told_again() {
    let act = finding("al-25", VAULT, T0);
    assert!(told("al-25", VAULT, "", T0 + HOUR_MS).covers(&act));
    assert!(!told("al-25", VAULT, "", T0 - HOUR_MS).covers(&act), "an alert from before the act");
    assert!(!told("al-25", &VAULT.replace("shop", "other"), "", T0 + HOUR_MS).covers(&act));
    assert!(!told("al-32", VAULT, "", T0 + HOUR_MS).covers(&act), "another danger");
    // The act is part of an alert about something else.
    assert!(told("ex-03", VAULT, "[actor=x; also_controls=al-06,al-25]", T0 + HOUR_MS).covers(&act));
    assert!(!told("ex-03", VAULT, "[actor=x; also_controls=al-06,al-2]", T0 + HOUR_MS).covers(&act));
    // One alert about refused attempts at several places.
    let text = "[actor=someone@example.invalid; also_attempted_on=kv-other,kv-shop; total_calls=9]";
    let elsewhere = VAULT.replace("shop", "first");
    assert!(told("al-25", &elsewhere, text, T0 + HOUR_MS).covers(&act));
    assert!(!told("al-25", &elsewhere, &text.replace("someone", "another"), T0 + HOUR_MS).covers(&act));
    assert!(!told("al-25", &elsewhere, &text.replace("kv-shop", "kv-shop-2"), T0 + HOUR_MS).covers(&act));
    // The same name elsewhere is another resource.
    let sample = "[actor=someone@example.invalid; sample_resources=kv-shop]";
    assert!(!told("al-25", &VAULT.replace("/rg/", "/rg2/"), sample, T0 + HOUR_MS).covers(&act));
    // The comparison of two states said it.
    assert!(told("pq-02", "/nsg", "", T0 + HOUR_MS).covers(&finding("al-10", "/nsg", T0)));
}

#[test]
fn the_alert_counts_everything_and_names_the_gravest_first() {
    let mut missed: Vec<_> = (0..30).map(|n| finding("al-25", &format!("{VAULT}-{n}"), T0 + n * MINUTE_MS)).collect();
    let mut grave = finding("al-32", "/logs|[a],b;", T0 - HOUR_MS);
    grave.priority = MandatoryPriority::High;
    missed.push(grave);
    let alert = alert_about("sub-1", &mut missed);
    assert_eq!((alert.severity, alert.resource_id.as_str()), (AlertSeverity::High, "/subscriptions/sub-1"));
    assert!(alert.summary.contains(&format!("[missed=31; from_ms={}; to_ms={}; checks=al-25:30,al-32:1; items=al-32|", T0 - HOUR_MS, T0 + 29 * MINUTE_MS)));
    let items: Vec<&str> = alert.summary.split("items=").nth(1).expect("items").trim_end_matches(']').split(',').collect();
    assert_eq!(items.len(), NAMED);
    assert_eq!(items[0], format!("al-32|{}|Someone@example.invalid|/logsab", T0 - HOUR_MS));
    assert!(items[1].ends_with("kv-shop-29"));
    assert_eq!(alert_about("sub-1", &mut missed[1..].to_vec()).severity, AlertSeverity::Medium);
}

#[test]
fn deletions_are_the_same_when_their_times_meet_whatever_resource_is_named() {
    let many = |group: &str, who: &str, from: i64, to: i64| {
        let mut f = finding("ex-12", &format!("/subscriptions/sub-1/resourcegroups/{group}"), to);
        f.evidence = vec![format!("caller={who}"), format!("window_start_ms={}", to - MINUTE_MS), format!("run_start_ms={from}")];
        f
    };
    let who = "Someone@example.invalid";
    let run = many("rg-last", who, T0, T0 + HOUR_MS);
    assert!(is_same_act(&run, &many("rg-first", who, T0 + 5 * MINUTE_MS, T0 + 20 * MINUTE_MS)));
    assert!(!is_same_act(&run, &many("rg-last", who, T0 + 2 * HOUR_MS, T0 + 3 * HOUR_MS)), "after a pause");
    assert!(!is_same_act(&run, &many("rg-last", "another@example.invalid", T0, T0 + HOUR_MS)));
    // An alert keeps the begin of the first ten minutes that it told about.
    let alert = |caller: &str, began: i64, at| told("ex-12", "/subscriptions/sub-1/resourcegroups/rg-first", &format!("[actor={caller}; caller={caller}; window_start_ms={began}]"), at);
    assert!(alert("someone@example.invalid", T0 + 5 * MINUTE_MS, T0 + 20 * MINUTE_MS).covers(&run), "told while it went on");
    assert!(!alert("someone@example.invalid", T0 - 2 * HOUR_MS, T0 + 24 * HOUR_MS).covers(&run), "earlier deletions");
    assert!(!alert("another@example.invalid", T0 + 5 * MINUTE_MS, T0 + 24 * HOUR_MS).covers(&run));
}
