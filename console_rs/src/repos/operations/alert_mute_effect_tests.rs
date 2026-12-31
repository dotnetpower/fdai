// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;

const NOW: i64 = 1_800_000_000;
const KEY_VAULT: &str = "fdai.mon.al-25";
const PORT: &str = "fdai.mon.al-10";

fn seen(account: &str, kind: &str, group: &str, at: i64) -> Seen {
    Seen {
        kind: kind.into(),
        severity: "high".into(),
        account: account.into(),
        path: format!("scope-1/resource-group/{group}/providers/a/b/c"),
        at,
        ..Seen::default()
    }
}

fn records(alerts: Vec<Seen>, mutes: Vec<Value>) -> Records {
    Records {
        alerts,
        since: NOW - 20 * DAY,
        production: BTreeSet::from(["scope-1/resource-group/rg-shop".to_string()]),
        mutes,
        reopened: Vec::new(),
        hidden: BTreeSet::new(),
        now: NOW,
    }
}

fn mute(from: i64, until: i64) -> Value {
    json!({
        "id": "0123456789abcdef01234567", "account": "ann", "account_label": "ann", "by": "person", "kinds": [KEY_VAULT],
        "places": ["scope-1/resource-group/rg-test-1"], "name_start": "", "from": from, "until": until, "ended_at": null,
    })
}

fn many(n: i64, make: impl Fn(i64) -> Seen) -> Vec<Seen> {
    (0..n).map(make).collect()
}

fn kept(alert: Seen) -> Seen {
    Seen { mute_id: "0123456789abcdef01234567".into(), ..alert }
}

#[test]
fn a_mute_is_compared_with_the_week_before_and_with_what_it_left_alone() {
    let from = NOW - DAY;
    let mut alerts = many(70, |i| seen("ann", KEY_VAULT, "rg-test-1", from - 1 - i * 3600));
    alerts.extend(many(14, |i| seen("ann", PORT, "rg-test-1", from - 1 - i * 3600)));
    alerts.extend(many(25, |i| kept(seen("ann", KEY_VAULT, "rg-test-1", from + i))));
    alerts.extend(many(3, |i| seen("bob", KEY_VAULT, "rg-test-1", from + i)));
    let effect = records(alerts.clone(), vec![]).effect(&mute(from, NOW + 60)).unwrap_or_default();
    assert_eq!(effect["before"], json!({ "n": 70, "a_day": 10.0, "outside_a_day": 2.0 }));
    assert_eq!(effect["during"], json!({ "n": 0, "a_day": 0.0, "outside_a_day": 3.0 }));
    assert_eq!((effect["kept_back"].as_u64(), effect["verdict"].as_str()), (Some(25), Some("better")));

    // One incident outweighs every alert that stayed away.
    alerts.push(Seen { is_incident: true, ..kept(seen("ann", KEY_VAULT, "rg-test-1", from + 90)) });
    let with_incident = records(alerts, vec![mute(from, NOW + 60)]);
    assert_eq!(with_incident.effect(&with_incident.mutes[0]).unwrap_or_default()["verdict"], "missed");
    assert_eq!(with_incident.suggestions()[0]["what"], "turn_on");

    // More alerts may come while fewer are told, so the comparison shows both.
    let overall = with_incident.overall();
    assert_eq!((overall["before"]["found_a_day"].as_f64(), overall["before"]["told_a_day"].as_f64()), (Some(12.0), Some(12.0)));
    assert_eq!((overall["after"]["found_a_day"].as_f64(), overall["after"]["told_a_day"].as_f64()), (Some(29.0), Some(3.0)));
}

#[test]
fn few_alerts_or_a_short_history_prove_nothing() {
    let from = NOW - DAY;
    let few = many(19, |i| seen("ann", KEY_VAULT, "rg-test-1", from - 1 - i)).into_iter();
    let few: Vec<Seen> = few.chain(many(30, |i| kept(seen("ann", KEY_VAULT, "rg-test-1", from + i)))).collect();
    assert_eq!(records(few, vec![]).effect(&mute(from, NOW)).unwrap_or_default()["verdict"], "unclear");

    let mut young = records(many(40, |i| seen("ann", KEY_VAULT, "rg-test-1", from + i - 20)), vec![mute(from, NOW)]);
    young.since = from - 3600;
    assert_eq!(young.effect(&young.mutes[0]).unwrap_or_default()["verdict"], "unclear");
    assert!(young.overall().is_null());

    let mut taken_back = mute(from, NOW);
    taken_back["ended_at"] = json!(from + 5);
    assert!(young.effect(&taken_back).is_none());
}

#[test]
fn test_work_is_suggested_and_production_dangerous_kinds_and_hidden_ones_are_not() {
    let work = |kind: &'static str, start: &'static str| {
        many(60, move |i| seen("ann", kind, &format!("{start}{}", i % 3), NOW - 10 - i * 3600))
    };
    let mut alerts = work(KEY_VAULT, "rg-test-");
    alerts.extend(work("fdai.mon.al-14", "rg-test-"));
    let mut found = records(alerts, vec![]);
    let suggested = found.suggestions();
    let one = &suggested[0];
    assert_eq!((suggested.len(), one["what"].as_str(), one["name_start"].as_str()), (1, Some("test_work"), Some("rg-test-")));
    assert_eq!((one["n"].as_u64(), one["off"].as_u64(), one["days"].as_u64()), (Some(120), Some(60), Some(3)));

    let ended = |minutes: i64| {
        let mut mute = mute(NOW - 2 * DAY - minutes, NOW);
        mute["ended_at"] = json!(NOW - 2 * DAY + 60);
        mute
    };
    found.mutes = vec![ended(1), ended(2)];
    assert_eq!(found.suggestions()[0]["narrow"], true);
    found.mutes = vec![mute(NOW - 60, NOW + DAY)];
    assert!(found.suggestions().is_empty(), "the account is muted already");
    found.mutes.clear();
    found.hidden.insert(one["id"].as_str().unwrap_or_default().to_string());
    assert!(found.suggestions().is_empty());

    for alerts in [work(KEY_VAULT, "rg-shop-"), work("fdai.mon.al-14", "rg-test-"), work("brand_new_kind", "rg-test-")] {
        assert!(records(alerts, vec![]).suggestions().is_empty());
    }
    let mut young = records(work(KEY_VAULT, "rg-test-"), vec![]);
    young.since = NOW - 13 * DAY;
    assert!(young.suggestions().is_empty());
}

#[test]
fn a_kind_that_is_only_checked_is_suggested_unless_it_became_an_incident() {
    let checked = |i: i64| Seen { checked: Some((NOW - i * DAY + 100, "ann".into())), ..seen("", "cloud_security_posture_drift", "rg-a", NOW - i * DAY) };
    let mut found = records(many(6, |i| checked(i + 1)), vec![]);
    let one = found.suggestions()[0].clone();
    assert_eq!((one["what"].as_str(), one["times"].as_u64(), one["days"].as_u64()), (Some("only_checked"), Some(6), Some(6)));
    found.alerts[5].is_incident = true;
    assert!(found.suggestions().is_empty());

    // Six alerts checked with one press are one time.
    let together = many(6, |i| Seen { checked: Some((NOW - 100 + i, "ann".into())), ..checked(i + 1) });
    let together = records(together, vec![]);
    assert!(together.suggestions().is_empty());
    let handling = together.handling(NOW - WEEK, NOW);
    assert_eq!((handling["checked"].as_u64(), handling["alerts_a_press"].as_f64()), (Some(6), Some(6.0)));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn stored_alerts_are_read_and_a_suggestion_can_be_hidden_and_shown_again() {
    let graph = crate::repos::test_graph::TestGraph::create("alert_mute_effect", &[], &[]).await;
    let sql = format!(
        "DROP TABLE IF EXISTS ontology_resource, state_kv, operator_incident_projection; \
         CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
         CREATE TABLE ontology_resource (id text, object_type text, properties jsonb, updated_at timestamptz DEFAULT now()); \
         CREATE TABLE operator_incident_projection (correlation_id text, history jsonb); \
         INSERT INTO operator_incident_projection VALUES ('inc-evi-1', '[{{\"entry\": {{\"source_alert_ids\": [\"a1\"]}}}}]'), ('x', '[]'); \
         INSERT INTO state_kv SELECT 'runtime:operational-alert:a' || n, jsonb_build_object('state', 'open', 'category', '{KEY_VAULT}', \
           'severity', 'High', 'resource', 'scope-0000000000000001/resource-group/rg-test-' || n % 3 || '/providers/a/b/c', \
           'observation', 'o [actor=Ann@example.com; x=1]', \
           'first_detected_at', to_char((now() - n * interval '6 hours') AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) \
         FROM generate_series(1, 60) n; \
         INSERT INTO state_kv SELECT replace(key, ':a', ':b'), value FROM state_kv; \
         INSERT INTO state_kv SELECT replace(key, ':a', ':c'), value FROM state_kv WHERE key LIKE '%:a%';"
    );
    graph.run(&sql).await;
    let db = graph.writable();
    let read_back = read(&db).await.map(|found| (found.alerts.len(), found.alerts.iter().filter(|alert| alert.is_incident).count()));
    let shown = fetch_alert_mute_effect(&db).await;
    let one = shown["suggestions"][0].clone();
    let id = one["id"].as_str().unwrap_or_default().to_string();
    let refused = hide_alert_suggestion(&db, "0123456789abcdef01234567", true, "ann").await.0;
    let read_only = hide_alert_suggestion(&graph.db, &id, true, "ann").await.0;
    let hidden = hide_alert_suggestion(&db, &id, true, "ann").await.0;
    let after = fetch_alert_mute_effect(&db).await["suggestions"].as_array().map(Vec::len);
    let back = hide_alert_suggestion(&db, &id, false, "ann").await.0;
    let again = fetch_alert_mute_effect(&db).await["suggestions"].as_array().map(Vec::len);
    let row = db.query_single_readonly("SELECT value::text FROM state_kv WHERE key LIKE 'runtime:alert-suggestion:%'").await;
    graph.run("DROP TABLE operator_incident_projection").await;
    let without_incidents = fetch_alert_mute_effect(&db).await;
    graph.remove().await;
    assert_eq!(read_back.ok(), Some((180, 1)));
    assert_eq!((one["what"].as_str(), one["account"].as_str()), (Some("test_work"), Some("ann@example.com")), "{shown}");
    assert_eq!((refused, read_only, hidden, after, back, again), (409, 403, 200, Some(0), 200, Some(1)));
    assert_eq!(row.map(|read| cell_str(&read.rows[0], 0)), Ok("{\"until\": 0}".to_string()));
    assert_eq!(without_incidents["measurement_status"], "not-measured");
}
