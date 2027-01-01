// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;

fn found(values: &[(&str, &str, Option<f64>, Option<f64>)]) -> Value {
    json!({ "values": values.iter().map(|(metric, unit, before, after)| json!({ "metric": metric, "unit": unit, "before": before, "after": after, "minutes": 10 })).collect::<Vec<_>>() })
}

fn result(values: &[(&str, &str, Option<f64>, Option<f64>)]) -> &'static str {
    result_of(&values_of(&found(values)))
}

#[test]
fn errors_and_latency_decide_and_small_differences_do_not() {
    assert_eq!(result(&[("Requests", "Count", Some(1000.0), Some(1000.0)), ("Requests with 5xx", "Count", Some(200.0), Some(3.0))]), "better");
    assert_eq!(result(&[("Requests", "Count", Some(1000.0), Some(100.0)), ("Requests with 5xx", "Count", Some(200.0), Some(20.0))]), "same", "the same share with fewer requests");
    assert_eq!(result(&[("Requests", "Count", Some(1000.0), Some(0.0)), ("Requests with 5xx", "Count", Some(200.0), Some(0.0))]), "no_requests", "no requests prove nothing");
    assert_eq!(result(&[("Http5xx", "Count", Some(0.0), Some(3.0))]), "same", "a few single errors");
    assert_eq!(result(&[("ResponseTime", "MilliSeconds", Some(100.0), Some(900.0)), ("Http5xx", "Count", Some(50.0), Some(0.0))]), "worse", "what got worse is told first");
    assert_eq!(result(&[("HttpResponseTime", "Seconds", Some(0.9), Some(0.1))]), "better");
    assert_eq!(result(&[("Percentage CPU", "Percent", Some(90.0), Some(10.0))]), "no_errors_measured", "usage is neither good nor bad");
    assert_eq!(result(&[("Http5xx", "Count", None, None)]), "not_measured");
}

#[test]
fn the_report_names_the_change_and_shows_both_sides() {
    let change = MadeChange { resource_ref: String::from("/subscriptions/x/providers/Microsoft.App/containerApps/shop"), action_type: String::from("ops.restart-service"), ..MadeChange::default() };
    let found = found(&[("Requests with 5xx", "Count", Some(200.0), Some(3.0)), ("WorkingSetBytes", "Bytes", Some(104_857_600.0), None)]);
    let korean = report(&change, &values_of(&found), 10, "better", false);
    assert!(korean.contains("`shop`") && korean.contains("| 실패한 요청(5xx) | 200 | 3 |") && korean.contains("| 메모리 사용량 | 100 MiB | 값 없음 |"), "{korean}");
    let english = report(&change, &values_of(&found), 10, "better", true);
    assert!(english.contains("| Failed requests (5xx) | 200 | 3 |") && !english.chars().any(|c| ('가'..='힣').contains(&c)), "{english}");
    assert_eq!((shown(Some(0.125), "Seconds", false), shown(Some(12.5), "Percent", false)), (String::from("125 ms"), String::from("12.5%")));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn the_comparison_joins_the_conversation_of_its_person() {
    let graph = crate::repos::test_graph::TestGraph::create("after_change", &[], &[]).await;
    graph
        .run(
            "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
             INSERT INTO state_kv VALUES ('chat:session:s1', '{\"session_id\": \"s1\", \"owner\": \"ann\", \"title\": \"t\", \"updated_at\": \"2027-01-01T00:00:00Z\", \
               \"turns\": [{\"turn_index\": 0, \"user_message\": \"q\", \"assistant_answer\": \"a\"}]}')",
        )
        .await;
    let db = graph.writable();
    let store: SharedChatStore = Arc::new(RwLock::new(ChatMemoryStore::default()));
    let change = MadeChange { run_id: String::from("r1"), resource_ref: String::from("/x/shop"), made_at: 1000, session_id: String::from("s1"), owner: String::from("ann"), question: String::from("다시 시작해줘"), ..MadeChange::default() };
    let mut read = found(&[("Http5xx", "Count", Some(200.0), Some(3.0))]);
    let failed = json!({ "ok": false, "error": "too many requests" });
    let again = conclude(&db, &store, &change, &failed, 1000 + AGAIN_UNTIL - 1).await;
    read["ok"] = json!(true);
    read["series"] = json!([{ "resource": "shop", "metric": "Http5xx", "unit": "Count", "of": 1, "points": [["2027-01-01T00:00", 1.0], ["2027-01-01T00:01", 2.0], ["2027-01-01T00:02", 0.0]] }]);
    conclude(&db, &store, &change, &read, 2000).await.expect("written");
    let nothing = MadeChange { run_id: String::from("r2"), ..change.clone() };
    conclude(&db, &store, &nothing, &failed, 1000 + AGAIN_UNTIL).await.expect("given up");
    let session = crate::repos::chat::load_persisted_chat_session(&db, "s1").await.expect("session");
    let told = records::told_to(&db, &PrivateDataViewer::signed_in("ann", false)).await.expect("told");
    graph.remove().await;

    assert!(again.is_err(), "a read that failed is tried again");
    let turns = session["turns"].as_array().expect("turns");
    assert_eq!((turns.len(), session["owner"].as_str()), (2, Some("ann")), "a resource without values adds nothing");
    assert!(turns[1]["assistant_answer"].as_str().is_some_and(|text| text.contains("좋아졌습니다")), "{session}");
    assert_eq!(turns[1]["surfaces"][0]["kind"], "metric_line_chart", "{session}");
    assert_eq!(told.iter().map(|one| (one.run_id.as_str(), one.result.as_str())).collect::<Vec<_>>(), [("r1", "better")]);
}
