// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;

fn message(source: &str, key: &str, severity: &str, title: &str, told: i64, last: i64) -> Value {
    json!({ "source": source, "dedup_key": key, "severity": severity, "title": title, "body": "b", "news_at_s": told, "recorded_at_s": last })
}

#[test]
fn messages_of_one_check_are_one_line_and_one_that_ended_is_left_out() {
    let mut korean = message("shield", "inv-03:b", "critical", "[FDAI CRITICAL][INV-03] Open `22` on b", 50, 90);
    korean["title_ko"] = json!("[FDAI CRITICAL][INV-03] b의 22 포트 열림");
    let rows = message_rows(&[
        message("shield", "inv-03:a", "high", "[FDAI HIGH][INV-03] Open 22 on a", 60, 80),
        korean,
        message("shield", "ended", "high", "[INV-04] Ended", 10, 20),
        message("shield", "ended:resolved", "resolved", "[INV-04] No longer found", 30, 30),
        message("shield", "back", "high", "[INV-05] Back", 10, 40),
        message("shield", "back:resolved", "resolved", "[INV-05] No longer found", 30, 30),
        message("observer", "exposure:x", "high", "Open to the internet: x", 5, 5),
    ]);
    let read: Vec<(&str, usize, i64, u8)> =
        rows.iter().map(|row| (row.shown["title"]["en"].as_str().unwrap_or(""), row.news.len(), row.told(), row.rank)).collect();
    assert_eq!(read, [("Open to the internet: x", 1, 5, 1), ("Open 22 on b", 2, 60, 0), ("Back", 1, 31, 1)]);
    assert_eq!(rows[1].shown["title"]["ko"], "b의 22 포트 열림");
    assert_eq!(rows[1].shown["items"].as_array().map(Vec::len), Some(2));
}

#[test]
fn only_what_was_shown_counts_as_read() {
    let now = alert_mutes::now();
    let row = |key: &str, kind: &'static str, news: &[(i64, i64)]| Row { key: key.into(), kind, news: news.to_vec(), rank: 1, shown: json!({}) };
    let mark = |key: &str, from, to, until| Mark { key: key.into(), from, to, until };
    let mut reading = Reading::default();
    reading.add(&BTreeMap::new(), &[mark("work:a", 10, 20, now - 50)]);
    let inbox = Inbox {
        rows: vec![
            // One alert was told after the reading, and one belongs to other work of the same account.
            row("work:a", "work", &[(10, now - 60), (20, now - 40)]),
            row("work:a", "work", &[(5, now - 60)]),
            row("work:a", "work", &[(20, now - 50)]),
            row("message:m", "message", &[(0, now - READ_MESSAGE_SECS - 9)]),
        ],
        counts: json!({}),
    };
    let told = |reading: &Reading| -> Vec<(u64, u64)> {
        let shown = inbox_of(&inbox, reading);
        shown["rows"].as_array().into_iter().flatten().map(|row| (row["unread"].as_u64().unwrap_or(9), row["count"].as_u64().unwrap_or(9))).collect()
    };
    assert_eq!(told(&reading), [(1, 2), (1, 1), (1, 1), (0, 1)]);
    // Everything that this list held is read now. The old message leaves, and the open alerts stay.
    let until: BTreeMap<String, i64> = serde_json::from_value(inbox_of(&inbox, &reading)["until"].clone()).expect("times");
    reading.add(&until, &[]);
    assert_eq!(told(&reading), [(0, 2), (0, 1), (0, 1)]);
    assert!(reading.marks.is_empty(), "the time says it all");
    assert_eq!(inbox_of(&inbox, &reading)["unread"], 0);
}

#[test]
fn a_full_record_drops_the_oldest_reading() {
    let mut reading = Reading::default();
    let marks: Vec<Mark> = (1..=MOST_MARKS as i64 + 5).map(|n| Mark { key: format!("work:{n}"), from: 0, to: 0, until: n }).collect();
    reading.add(&BTreeMap::from([("other".to_string(), 9)]), &marks);
    assert!(reading.all.is_empty() && reading.marks.len() == MOST_MARKS && reading.marks.iter().all(|mark| mark.until > 5));
    assert!(!Mark { key: "work:'x".into(), from: 0, to: 0, until: 1 }.is_valid());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn the_inbox_lists_what_nobody_muted_and_each_person_reads_alone() {
    let graph = crate::repos::test_graph::TestGraph::create("inbox", &[], &[]).await;
    let mut sql = String::from(
        "DROP TABLE IF EXISTS ontology_resource, state_kv; \
         CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
         CREATE TABLE ontology_resource (id text, object_type text, properties jsonb, updated_at timestamptz DEFAULT now());",
    );
    for (id, state, severity, more) in [
        ("a", "open", "critical", "{}"),
        ("b", "open", "high", "{}"),
        ("c", "open", "medium", "{}"),
        ("d", "open", "critical", r#"{"notification": "muted"}"#),
        ("e", "acknowledged", "critical", "{}"),
        ("f", "resolved", "high", "{}"),
    ] {
        sql.push_str(&format!(
            "INSERT INTO state_kv VALUES ('runtime:operational-alert:{id}', '{{\"state\": \"{state}\", \"severity\": \"{severity}\", \
             \"category\": \"nsg_risky_port\", \"resource\": \"scope-1/resource-group/rg-shop/providers/a/b/c\", \"told_at\": 1000, \
             \"observation\": \"o [actor=ann@example.com; x=1]\", \"first_detected_at\": \"1970-01-01T00:10:00Z\"}}'::jsonb || '{more}');"
        ));
    }
    let record = |has_alert: Value| {
        let mut record = message("shield", &format!("k-{has_alert}"), "high", "[AP-01] Path", 2000, 2000);
        record["has_alert"] = has_alert;
        record.to_string()
    };
    sql.push_str(&format!(
        "INSERT INTO state_kv VALUES ('operator-state:realtime-alert:1', '{}'), ('operator-state:realtime-alert:2', '{}'), \
           ('operator-state:realtime-alert:3', '{}'), \
           ('hil_park:waits', '{{\"status\": \"pending\", \"parked_at\": \"1970-01-01T01:00:00Z\"}}'), ('hil_park:done', '{{\"status\": \"approved\"}}'), \
           ('{PREFIX}gone', '{{}}');\
         UPDATE state_kv SET updated_at = now() - interval '200 days' WHERE key = '{PREFIX}gone';",
        record(json!(false)), record(json!(true)), record(Value::Null),
    ));
    graph.run(&sql).await;
    let db = graph.writable();
    let inbox = read_inbox(&db, |_| async { Asked::default() }).await.expect("inbox");
    let of = |shown: &Value| -> Vec<(String, u64, u64)> {
        let rows = shown["rows"].as_array().into_iter().flatten();
        rows.map(|row| (row["kind"].as_str().unwrap_or("").to_string(), row["unread"].as_u64().unwrap_or(9), row["count"].as_u64().unwrap_or(9))).collect()
    };
    let shown = inbox_of(&inbox, &read_reading(&db, "ann").await.expect("nothing read"));
    let mark: Mark = serde_json::from_value(shown["rows"][0]["mark"].clone()).expect("mark");
    mark_read(&db, "ann", &BTreeMap::new(), &[mark]).await.expect("saved");
    let after = inbox_of(&inbox, &read_reading(&db, "ann").await.expect("reading"));
    let other = inbox_of(&inbox, &read_reading(&db, "bob").await.expect("reading"));
    let left = db.query_single_readonly(&format!("SELECT count(*) FROM state_kv WHERE key LIKE '{PREFIX}%'")).await.map(|read| cell_i64(&read.rows[0], 0));
    graph.remove().await;

    assert_eq!(shown["counts"], json!({ "muted": 1, "lower": 1, "more": false }));
    assert!(mark_is_clean(&shown));
    let row = |kind: &str, unread, count| (kind.to_string(), unread, count);
    // The message is too old to stay after it was read, and it was not read here.
    assert_eq!(of(&shown), [row("work", 2, 2), row("approval", 1, 1), row("message", 1, 1)]);
    assert_eq!(of(&after), [row("approval", 1, 1), row("message", 1, 1), row("work", 0, 2)]);
    assert_eq!((of(&other), left), (of(&shown), Ok(Some(1))));
    let work = &shown["rows"][0];
    assert_eq!((&work["title"]["ko"], &work["account"], &work["critical"]), (&json!("위험 포트 인터넷 개방"), &json!("ann"), &json!(1)));
    assert_eq!((&work["places"][0]["name"], &work["told_at"]), (&json!("rg-shop"), &json!(1000)));
}

/// The key of a row names no account.
fn mark_is_clean(shown: &Value) -> bool {
    shown["rows"].as_array().into_iter().flatten().all(|row| !row["mark"].to_string().contains("ann"))
}
