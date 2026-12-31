// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::expect_used, clippy::panic)]

use super::*;

#[allow(dead_code)]
#[path = "../../crates/adapters/fdai-report-studio/tests/world.rs"]
mod world;

const NOW: i64 = 1_798_600_000;

fn choice(hide_names: bool) -> Choice {
    Choice { locale: Locale::Ko, audience: Audience::Security, period: Period::LastDays(30), subscriptions: BTreeSet::new(), hide_names, offset: (540, "KST") }
}

#[test]
fn two_days_make_a_period_and_a_wrong_day_none() {
    assert_eq!(day("1970-01-01"), None, "too long ago");
    assert_eq!(day("2000-01-01"), Some(10_957));
    assert_eq!(day("2028-02-29"), day("2028-03-01").map(|d| d - 1));
    assert_eq!(day("2026-02-29"), None);
    assert_eq!(Period::parse(None, Some("2026-12-02"), Some("2026-12-01")), Err("invalid_period"));
    assert_eq!(Period::parse(Some("5d"), None, None), Err("invalid_window"));
    let p = Period::parse(None, Some("2026-12-01"), Some("2026-12-02")).expect("a period");
    let (from, to) = p.bounds(NOW * 2, 9 * 3600);
    assert_eq!(to - from, 2 * DAY);
    assert_eq!((from + 9 * 3600).rem_euclid(DAY), 0, "a day begins at midnight of the reader");
}

#[tokio::test(flavor = "multi_thread")]
async fn preview_and_files_come_from_the_same_facts() {
    let found = world::investigation(NOW * 1000, 5);
    let made = Arc::new(build(&found, &choice(false), BTreeMap::new(), None, NOW).expect("a report"));
    let shown = made.preview();
    assert_eq!(shown["report"]["report_id"], made.id());
    let files = made.files().await.unwrap_or_else(|f| panic!("{f:?}"));
    assert!(files.pdf.starts_with(b"%PDF") && files.xlsx.starts_with(b"PK") && files.pptx.starts_with(b"PK"));
    let text = consistency::slides_text(&files.pptx).expect("text");
    for card in shown["report"]["cards"].as_array().expect("cards") {
        assert!(text.contains(card["value"].as_str().expect("value")), "{card}");
    }
    remember("a", &made);
    assert!(recall("a", &made.key).is_some());
    assert!(recall("b", &made.key).is_none(), "another sign-in asks Core itself");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_shared_edition_holds_no_name() {
    let found = world::investigation(NOW * 1000, 0);
    let made = Arc::new(build(&found, &choice(true), BTreeMap::new(), None, NOW).expect("a report"));
    let shown = made.preview().to_string();
    for name in ["contoso", "stexampleorders", "203.0.113.7"] {
        assert!(!shown.contains(name), "{name}");
    }
    assert!(made.files().await.is_ok());
}

#[test]
fn an_app_cannot_pass_for_a_person() {
    let id = "77777777-7777-7777-7777-777777777777";
    let named = |name: &str, sign_in: &str| Named { name: name.into(), sign_in: sign_in.into(), kind: String::new() };
    assert_eq!(shown_name(id, &named("Kim", "kim@example.com")).as_deref(), Some("kim@example.com"));
    assert_eq!(shown_name(id, &named(" kim@example.com\n", "")).as_deref(), Some("kim@example.com (77777777)"));
    assert_eq!(shown_name(id, &named(" ", "")), None);
}

#[tokio::test]
async fn names_that_are_hidden_again_are_not_looked_up() {
    let found = world::investigation(NOW * 1000, 0);
    assert_eq!(people(false, &found, &choice(true)).await, None);
    assert!(people(false, &found, &choice(false)).await.is_some_and(|p| p.is_empty()), "without a directory the IDs stay");
}

/// Builds the mail and sends nothing.
#[tokio::test(flavor = "multi_thread")]
async fn the_mail_says_what_the_files_say_and_carries_the_chosen_ones() {
    use crate::repos::evidence::report_schedules::{operations_report_mail, ReportEmailSchedule};
    let found = world::investigation(NOW * 1000, 0);
    for hide_names in [false, true] {
        let choice = choice(hide_names);
        let made = Arc::new(build(&found, &choice, BTreeMap::new(), None, NOW).expect("a report"));
        let files = made.files().await.unwrap_or_else(|f| panic!("{f:?}"));
        let schedule: ReportEmailSchedule = serde_json::from_value(serde_json::json!({
            "id": "s", "name": "weekly", "enabled": true, "report_id": REPORT_ID, "window": "30d", "scope": "all",
            "lang": "ko", "pdf_variant": "", "hide_names": hide_names, "attachments": ["pdf", "xlsx"], "recipients": ["team@example.com"],
            "cadence": "weekly", "weekday": 1, "day_of_month": 1, "hour": 9, "minute": 0, "timezone": "Asia/Seoul", "created_by": "a",
            "created_at_utc": "", "updated_at_utc": "", "next_run_epoch_s": 0, "next_run_at_utc": "", "last_run_at_utc": null,
            "last_run_status": "", "last_run_transport": null, "last_run_summary": null, "last_attachments": []
        }))
        .expect("a schedule");
        let mail = operations_report_mail(&schedule, &choice, &made, files, false);
        println!("{}\n{}\n{}", mail.subject, mail.text_body, mail.html_body);
        assert_eq!(mail.recipients, ["team@example.com"]);
        assert_eq!(mail.subject, format!("[FDAI] 운영·보안 보고서 ({})", made.id()));
        let sent: Vec<_> = mail.attachments.iter().map(|a| (a.filename.rsplit('.').next().unwrap_or(""), &a.bytes)).collect();
        assert_eq!(sent, [("xlsx", &files.xlsx), ("pdf", &files.pdf)], "only the chosen files");
        let shown = made.preview();
        for key in ["subtitle", "lead"] {
            let said = shown["report"][key].as_str().expect(key);
            assert!(!said.is_empty() && mail.text_body.contains(said), "{key}: {said}");
        }
        for a in &mail.attachments {
            assert!(mail.text_body.contains(&a.filename) && mail.html_body.contains(&a.filename));
        }
        if hide_names {
            for name in ["contoso", "stexampleorders", "203.0.113.7"] {
                assert!(!mail.text_body.contains(name) && !mail.html_body.contains(name), "{name}");
            }
        }
    }
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn another_console_makes_the_same_report_for_the_person_who_saw_it() {
    let graph = crate::repos::test_graph::TestGraph::create("report_sources", &[], &[]).await;
    graph
        .run("CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb NOT NULL, updated_at timestamptz NOT NULL DEFAULT now())")
        .await;
    let (one, two) = (graph.writable(), graph.writable());
    let from = Sources { found: world::investigation(NOW * 1000, 5), names: BTreeMap::new(), people: Some(BTreeMap::new()), made_at: NOW };
    let shown = build(&from.found, &choice(false), BTreeMap::new(), Some(BTreeMap::new()), NOW).expect("a report");
    share(&one, "shared-a", &shown, &from).await;

    let stored = two.query_single_readonly("SELECT string_agg(key || value::text, '') FROM state_kv").await.expect("rows");
    let stored = stored.rows[0][0].clone().expect("one row");
    for name in ["contoso", "stexampleorders", "shared-a", shown.key.as_str()] {
        assert!(!stored.contains(name), "{name}");
    }
    assert!(shared(&two, "shared-b", &shown.key, &choice(false)).await.is_none(), "another sign-in");
    assert!(shared(&two, "shared-a", &shown.key, &choice(true)).await.is_none(), "another edition");
    assert!(shared(&two, "shared-a", "unknown", &choice(false)).await.is_none());
    let again = shared(&two, "shared-a", &shown.key, &choice(false)).await.expect("the preview");
    assert_eq!((&again.key, again.id()), (&shown.key, shown.id()));
}
