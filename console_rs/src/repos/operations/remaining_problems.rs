// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The problems that the last daily summary counted, each with its state of now. Core writes down what it
//! counted, so the page that the summary opens never shows another number than the message.

use super::part2_derive_package_from_code_con::operational_alert_item;
use super::*;
use fdai_adapter_postgres::pg_quote_literal;
use fdai_domain_core::alert_words::listed_finding;
use crate::repos::evidence::report_schedules::format_utc_rfc3339;
use std::collections::HashMap;

const SUMMARY_KEY: &str = "runtime:standing-summary:v1";
const ALERT: &str = "runtime:operational-alert:";

pub(crate) async fn fetch_remaining_problems(db: &DbHandle) -> Value {
    let unread = |reason: &str| json!({ "measurement_status": "not-measured", "reason": reason });
    if !db.is_configured() {
        return unread("postgres_unconfigured");
    }
    let sql = format!("SELECT (value->'listed')::text FROM state_kv WHERE key = '{SUMMARY_KEY}'");
    let Ok(read) = db.query_single_readonly(&sql).await else { return unread("postgres_unreachable") };
    let listed = read.rows.first().map(|row| parse_json_cell(row, 0)).unwrap_or(Value::Null);
    let Some(at) = listed["at"].as_i64() else {
        return json!({ "measurement_status": "measured", "at": Value::Null, "items": [], "gone": 0 });
    };
    let keys: Vec<String> = list(&listed["alerts"]).iter().filter_map(Value::as_str).map(|id| pg_quote_literal(&format!("{ALERT}{id}"))).collect();
    let mut items = Vec::new();
    if !keys.is_empty() {
        let sql = format!(
            "SELECT key, value::text, to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') FROM state_kv WHERE key IN ({})",
            keys.join(", ")
        );
        let Ok(read) = db.query_single_readonly(&sql).await else { return unread("postgres_unreachable") };
        items.extend(read.rows.iter().map(|row| {
            let record = parse_json_cell(row, 1);
            let state = record["state"].as_str().filter(|state| !state.is_empty()).unwrap_or("open").to_string();
            operational_alert_item(&cell_str(row, 0), &record, &state, &cell_str(row, 2))
        }));
    }
    let gone = keys.len().saturating_sub(items.len());
    let findings = list(&listed["findings"]);
    if !findings.is_empty() {
        // An installation that watches no subscription has no such table, but then it has no finding either.
        let sql = "SELECT split_part(blob_key, ':', 2) || '|' || told.key, COALESCE(told.value->>'last_seen_ms', '0') \
            FROM mandatory_monitoring_state_blobs, LATERAL jsonb_each(blob_json->'told'->'alerts') told WHERE starts_with(blob_key, 'shield_memory:')";
        let there = db.query_single_readonly(sql).await.ok()
            .map(|read| read.rows.iter().map(|row| (cell_str(row, 0), cell_i64(row, 1).unwrap_or(0) / 1000)).collect::<HashMap<_, _>>());
        items.extend(findings.iter().map(|finding| finding_item(finding, there.as_ref())));
    }
    json!({ "measurement_status": "measured", "at": at, "items": items, "gone": gone })
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

/// A finding of the subscription checks in the form of an alert. `there` holds the findings of now with the time
/// of the last check that saw them, or nothing when they could not be read.
fn finding_item(finding: &Value, there: Option<&HashMap<String, i64>>) -> Value {
    let text = |field: &str| finding[field].as_str().unwrap_or_default();
    let words = listed_finding(text("title"), text("title_ko"), text("target"));
    let seen = there.map(|there| there.get(&format!("{}|{}", text("subscription"), text("key"))).copied());
    let time = |at: i64| if at > 0 { format_utc_rfc3339(at) } else { String::new() };
    let pair = |[ko, en]: [String; 2]| json!([ko, en]);
    // The page shows the subscription by its name also for an account, which has no address of its own.
    let within = if words.resource.is_empty() { format!("/subscriptions/{}", text("subscription")) } else { words.resource };
    json!({
        "alert_id": text("key"), "category": "shield_finding", "severity": text("severity"),
        "state": if matches!(seen, Some(None)) { "resolved" } else { "open" },
        "title": words.title[1], "resource": within, "detected_at": time(finding["told_at"].as_i64().unwrap_or(0)),
        "finding": {
            "title": pair(words.title), "place": pair(words.place), "what": pair(words.what), "next": pair(words.next),
            "is_identity": text("target").starts_with("mi:"), "state_read": seen.is_some(), "last_seen": time(seen.flatten().unwrap_or(0)),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finding_has_its_words_and_its_state_of_now() {
        let id = "11111111-2222-3333-4444-555555555555";
        let finding = json!({ "key": "ap:AP-01:1", "subscription": "s", "severity": "critical", "told_at": 60, "target": format!("mi:{id}"),
            "title": "[FDAI CRITICAL][AP-01] Subscription Attack Path Detected — Choke Point: id-app" });
        let there = HashMap::from([(String::from("s|ap:AP-01:1"), 120)]);
        let item = finding_item(&finding, Some(&there));
        assert_eq!((&item["state"], &item["finding"]["place"][0], &item["resource"]), (&json!("open"), &json!("id-app"), &json!("/subscriptions/s")));
        assert_eq!(item["finding"]["last_seen"], "1970-01-01T00:02:00Z");
        assert!(!item.to_string().contains(id), "{item}");
        assert_eq!(finding_item(&finding, Some(&HashMap::new()))["state"], "resolved");
        let unread = finding_item(&finding, None);
        assert_eq!((&unread["state"], &unread["finding"]["state_read"]), (&json!("open"), &json!(false)));
    }
}
