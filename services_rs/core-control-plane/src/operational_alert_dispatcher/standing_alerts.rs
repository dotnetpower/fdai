// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Problems that every check finds again. A message goes out when one begins, becomes worse, or comes back.
//! While it only stays, the daily summary lists it: a part of the mail digest, and one short message in every
//! chat channel. An hour in the settings, or none, holds for both.

use super::alert_mutes::{deleted, host, named};
use super::finding_delivery::enqueue_notice;
use super::incident_shares::rows;
use super::{alert_digest, current_unix_secs, graph_mail::recent_mail_settings, AlertSeverity, OperationalAlertEvent};
use fdai_adapter_cloud::alert_mail::chat::{policy_title, ChatAlert, Reach};
use fdai_adapter_cloud::alert_mail::{epoch_text, AlertMail, DailySummary, MailLang};
use fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs;
use fdai_domain_core::alert_mute::{group_name, neutral_path, LASTING_KINDS};
use fdai_domain_core::alert_words::listed_finding;
use fdai_http_runtime::axum_server::format_utc_rfc3339;
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgWireClient};
use fdai_http_runtime::serde_json::{self, json, Value};
use std::collections::BTreeMap;

/// A problem that no check found for this long is over.
const DAY: i64 = 86_400;
/// Every check tells these again, often with another measured value.
const CHECKED_KINDS: [&str; 6] = [
    "metric_stress_critical", "log_error_burst", "log_volume_growth", "resource_state_degraded", "shield_attack_path",
    "hot_calibration_drift",
];
const CHECKED_SOURCE: &str = "ai_agent_discovery";
pub(super) const SOURCE: &str = "daily_summary";
const KIND: &str = "problems_still_open";
const STATE_KEY: &str = "runtime:standing-summary:v1";
const HOUR: i64 = 3600;
const POLICY: &str = "Azure Policy NonCompliant: ";
/// Kinds of problems in one message.
const NAMED: usize = 5;
/// Chat channels get alerts of these severities only.
const CHAT_SEVERITIES: [&str; 2] = ["critical", "high"];

/// The Console page that the summary opens. It lists exactly what the summary counted.
pub(super) fn link_path(event: &OperationalAlertEvent) -> Option<String> {
    (event.source == SOURCE).then(|| "/operations/alert-quality?list=remaining".to_string())
}

/// Whether the summary of `slot` has still to leave, for a row of `state_kv` that holds `standing_at`.
pub(super) fn due_sql(slot: Option<i64>) -> String {
    let at = "COALESCE((state_kv.value->>'standing_at')::bigint, 0)";
    slot.map_or_else(|| "false".to_string(), |slot| format!("{at} < {slot}"))
}

pub(super) fn is_due(state: &Value, slot: Option<i64>) -> bool {
    let at = state["standing_at"].as_i64().unwrap_or(0);
    slot.is_some_and(|slot| at < slot)
}

/// Starts the count of days. An update, or a summary that somebody switches on, waits for its next hour.
pub(super) async fn prepare(client: &mut PgWireClient, summary: DailySummary, now: i64) -> Result<(), &'static str> {
    let passed = if summary.slot(now).is_none() {
        format!("OR (state_kv.value->>'standing_at')::bigint < {}", now - HOUR)
    } else {
        String::new()
    };
    let begin = format!("jsonb_build_object('standing_at', {now}::bigint)");
    rows(client, &format!(
        "INSERT INTO state_kv (key, value, updated_at) VALUES ('{STATE_KEY}', {begin}, now()), ('{}', {begin}, now()) \
         ON CONFLICT (key) DO UPDATE SET value = state_kv.value || EXCLUDED.value \
         WHERE state_kv.value->'standing_at' IS NULL {passed}",
        alert_digest::STATE_KEY
    )).await.map(|_| ())
}

pub(super) async fn tick(client: &mut PgWireClient) -> Result<(), &'static str> {
    let settings = recent_mail_settings().await;
    tick_at(client, current_unix_secs() as i64, settings.lang, settings.daily_summary).await
}

async fn tick_at(client: &mut PgWireClient, now: i64, lang: MailLang, summary: DailySummary) -> Result<(), &'static str> {
    prepare(client, summary, now).await?;
    let Some(slot) = summary.slot(now) else { return Ok(()) };
    rows(client, "BEGIN").await?;
    let done = send(client, now, lang, slot).await;
    rows(client, if done.is_ok() { "COMMIT" } else { "ROLLBACK" }).await?;
    done
}

/// Another Core waits for this row and then finds the summary sent.
async fn send(client: &mut PgWireClient, now: i64, lang: MailLang, slot: i64) -> Result<(), &'static str> {
    let claim = format!(
        "UPDATE state_kv SET value = value || jsonb_build_object('standing_at', {now}::bigint), updated_at = now() \
         WHERE key = '{STATE_KEY}' AND {} RETURNING '1'",
        due_sql(Some(slot))
    );
    if rows(client, &claim).await?.is_empty() {
        return Ok(());
    }
    let standing = load(client, &CHAT_SEVERITIES, now - HOUR, now, lang, 1000).await?;
    if let Some(event) = message(&standing, lang) {
        enqueue_notice(client, &format!("standing-{now}"), &event).await?;
    }
    let listed = pg_quote_literal(&json!({ "listed": listed(&standing, now) }).to_string());
    rows(client, &format!("UPDATE state_kv SET value = value || {listed}::jsonb WHERE key = '{STATE_KEY}' RETURNING '1'")).await.map(|_| ())
}

/// What the summary counted, for the Console: the alerts by their ID, and the findings of the subscription
/// checks as they were told, because those have no record of their own.
fn listed(standing: &[Value], now: i64) -> Value {
    let (findings, alerts): (Vec<&Value>, Vec<&Value>) = standing.iter().partition(|record| record["finding"].is_object());
    json!({
        "at": now,
        "alerts": alerts.iter().map(|record| &record["alert_id"]).collect::<Vec<_>>(),
        "findings": findings.iter().map(|record| &record["finding"]).collect::<Vec<_>>(),
    })
}

/// How many problems are left, and the most important ones. Nothing when none is left.
fn message(standing: &[Value], lang: MailLang) -> Option<OperationalAlertEvent> {
    struct Kind {
        rank: usize,
        title: String,
        since: i64,
        place: String,
        count: usize,
    }
    let mut kinds: Vec<Kind> = Vec::new();
    for alert in standing {
        let severity = alert["severity"].as_str().unwrap_or_default();
        let rank = CHAT_SEVERITIES.iter().position(|known| *known == severity)?;
        // Without a resource the name would be the title once more.
        let place = if let Some(place) = alert["place"].as_str() {
            place.to_string()
        } else if alert["resource"].as_str().is_some_and(|path| !path.is_empty()) { named(alert, lang) } else { String::new() };
        let title = ChatAlert::of_alert(&AlertMail::from_record(alert, lang, ""), None, Reach::Unknown).title().to_string();
        let since = alert["detected_at"].as_str().and_then(parse_rfc3339_epoch_secs).unwrap_or(i64::MAX);
        match kinds.iter_mut().find(|kind| kind.rank == rank && kind.title == title) {
            Some(kind) => {
                kind.count += 1;
                kind.since = kind.since.min(since);
            }
            None => kinds.push(Kind { rank, title, since, place, count: 1 }),
        }
    }
    kinds.sort_by_key(|kind| (kind.rank, kind.since));
    let total = standing.len();
    let critical: usize = kinds.iter().filter(|kind| kind.rank == 0).map(|kind| kind.count).sum();
    let (title, mut summary) = match lang {
        MailLang::Ko => (
            format!("아직 남아 있는 문제 {total}건"),
            format!("이미 알렸지만 아직 해결되지 않았습니다. 심각 {critical}건, 높음 {}건입니다.", total - critical),
        ),
        MailLang::En => (
            if total == 1 { "1 problem is still there".to_string() } else { format!("{total} problems are still there") },
            format!("You were told about these before, and they are not solved yet. Critical: {critical}, high: {}.", total - critical),
        ),
    };
    for kind in kinds.iter().take(NAMED) {
        let others = kind.count - 1;
        let place = match lang {
            _ if others == 0 => kind.place.clone(),
            _ if kind.place.is_empty() => match lang {
                MailLang::Ko => format!("{}건", kind.count),
                MailLang::En => format!("{} alerts", kind.count),
            },
            MailLang::Ko => format!("{} 외 {others}건", kind.place),
            MailLang::En => format!("{} and {others} more", kind.place),
        };
        let level = match (lang, kind.rank) {
            (MailLang::Ko, 0) => "심각",
            (MailLang::Ko, _) => "높음",
            (MailLang::En, 0) => "Critical",
            (MailLang::En, _) => "High",
        };
        let since = if kind.since == i64::MAX { "-".to_string() } else { epoch_text(kind.since, lang) };
        let clean = |text: &str| text.replace(['\t', '\n', '\r'], " ");
        summary.push_str(&format!("\n- {}\t{}\t{level}\t{since}", clean(&kind.title), clean(&place)));
    }
    let more: usize = kinds.iter().skip(NAMED).map(|kind| kind.count).sum();
    if more > 0 {
        summary.push_str(&format!("\n+{more}"));
    }
    (total > 0).then(|| OperationalAlertEvent {
        source: SOURCE.into(),
        alert_kind: KIND.into(),
        severity: if critical > 0 { AlertSeverity::Critical } else { AlertSeverity::High },
        subscription_id: String::new(),
        resource_id: String::new(),
        title,
        summary,
        recommended_guard: None,
        evidence_digest: "alerts".into(),
        observed_at: format_utc_rfc3339(current_unix_secs()),
    })
}

/// Whether a channel already took the message about this problem, which has stayed since and is not worse.
pub(super) async fn is_told(client: Option<&mut PgWireClient>, alert_id: &str, event: &OperationalAlertEvent) -> bool {
    let Some(client) = client else { return false };
    if !CHECKED_KINDS.contains(&event.alert_kind.as_str()) && event.source != CHECKED_SOURCE {
        return false;
    }
    let state = if event.alert_kind == "resource_state_degraded" {
        format!("AND value->>'evidence_digest' = {}", pg_quote_literal(&event.evidence_digest))
    } else {
        String::new()
    };
    let rank = |value: &str| format!("COALESCE(array_position(ARRAY['low', 'medium', 'high', 'critical'], {value}), 0)");
    let sql = format!(
        "SELECT '1' FROM state_kv alert WHERE key = {} AND COALESCE(value->>'state', 'open') IN ('open', 'acknowledged') \
           AND updated_at > now() - interval '1 day' {state} \
           AND {} <= {} \
           AND EXISTS (SELECT 1 FROM state_kv sent WHERE sent.key LIKE 'runtime:alert-delivery:%' \
             AND sent.value->>'alert_id' = {} AND sent.value->>'state' IN ('accepted', 'delivered') \
             AND sent.updated_at >= to_timestamp(COALESCE((alert.value->>'told_at')::bigint, 0)) - interval '5 seconds')",
        pg_quote_literal(&format!("runtime:operational-alert:{alert_id}")),
        rank(&format!("'{}'", event.severity.as_str())),
        rank("COALESCE(value->>'peak', value->>'severity')"),
        pg_quote_literal(alert_id),
    );
    client.simple_query(&sql).await.is_ok_and(|found| !found.rows.is_empty())
}

/// Notes that these alerts were found again. A failed write is made up for by the next check.
pub(crate) async fn note_lasting(client: &mut PgWireClient, alert_ids: &[String]) {
    let keys: Vec<String> = alert_ids.iter().map(|id| pg_quote_literal(&format!("runtime:operational-alert:{id}"))).collect();
    let now = current_unix_secs();
    let sql = format!(
        "UPDATE state_kv SET value = value || jsonb_build_object('last_seen', {now}::bigint) \
         WHERE key IN ({}) AND COALESCE((value->>'last_seen')::bigint, 0) < {now} - 3600",
        keys.join(", ")
    );
    let _ = client.simple_query(&sql).await;
}

/// Problems that were told before `since` and are still there, the oldest first.
pub(super) async fn load(client: &mut PgWireClient, severities: &[&str], since: i64, now: i64, lang: MailLang, limit: usize) -> Result<Vec<Value>, &'static str> {
    // These end by themselves when a check no longer finds them. The others are noted when they are found again.
    let ends = LASTING_KINDS.iter().filter(|kind| !kind.starts_with("fdai.mon.") && **kind != "k8s_workload_anomaly");
    let kinds: Vec<String> =
        ends.chain(&["log_error_burst", "log_volume_growth", "nsg_risky_port"]).map(|kind| format!("'{kind}'")).collect();
    let severities_sql = severities.join("', '");
    // fdai-ignore: fdai-ql/rust-sqli-format reason=the kinds and severities are constant names of this program, and the rest are numbers
    let sql = format!(
        "SELECT (value || jsonb_build_object('detected_at', COALESCE(value->'first_detected_at', value->'detected_at')))::text \
         FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' AND COALESCE(value->>'state', 'open') = 'open' \
           AND COALESCE(value->>'notification', '') <> 'muted' AND value->>'severity' IN ('{severities_sql}') \
           AND COALESCE((value->>'told_at')::bigint, extract(epoch FROM updated_at)) < {since} \
           AND (value->>'category' IN ({}) OR (value->>'last_seen')::bigint >= {}) \
         ORDER BY COALESCE((value->>'told_at')::bigint, 0), key LIMIT {limit}",
        kinds.join(", "),
        now - DAY,
    );
    let found = rows(client, &sql).await?;
    let mut out: Vec<Value> = found.iter().filter_map(|row| serde_json::from_str(row.first()?.as_deref()?).ok()).collect();
    // An installation without watched subscriptions has no such table. A failed read would end the transaction.
    let table = rows(client, "SELECT '1' WHERE to_regclass('mandatory_monitoring_state_blobs') IS NOT NULL").await?;
    // A record of a watched subscription is written every day.
    let shield = format!(
        "SELECT told.key, told.value::text, split_part(blob_key, ':', 2) FROM mandatory_monitoring_state_blobs, \
           LATERAL jsonb_each(blob_json->'told'->'alerts') told \
         WHERE starts_with(blob_key, 'shield_memory:') AND updated_at_ms >= {} AND (told.value->>'is_setting')::boolean \
         ORDER BY told.key LIMIT {limit}",
        (now - 2 * DAY) * 1000,
    );
    let told = if table.is_empty() { Vec::new() } else { rows(client, &shield).await? };
    for row in told {
        let [Some(key), Some(raw), Some(subscription)] = row.as_slice() else { continue };
        out.extend(serde_json::from_str(raw).ok().and_then(|told| shield_record((subscription, key), &told, severities, since, lang)));
    }
    // What stayed on a deleted resource is over.
    let hosts: Vec<String> = out.iter().map(host).filter(|path| !path.is_empty()).collect();
    let gone = deleted(client, &hosts).await?;
    out.retain(|alert| !gone.contains(&host(alert)));
    out.truncate(limit);
    name_policies(client, &mut out, lang).await?;
    Ok(out)
}

/// Gives the alerts about an Azure Policy its name when they were stored with its number only and the messages
/// have no title of their own for it.
async fn name_policies(client: &mut PgWireClient, alerts: &mut [Value], lang: MailLang) -> Result<(), &'static str> {
    let number = |alert: &Value| {
        let policy = alert["vector"].as_str()?.strip_prefix(POLICY)?.to_ascii_lowercase();
        (policy.len() == 36 && policy.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') && policy_title(&policy, lang).is_none()).then_some(policy)
    };
    let mut rules: Vec<String> = alerts.iter().filter_map(number).map(|policy| pg_quote_literal(&format!("azure-policy.{policy}"))).collect();
    rules.sort();
    rules.dedup();
    if rules.is_empty() {
        return Ok(());
    }
    let sql = format!(
        "SELECT rule_id, min(details->>'observation') FROM ontology_finding WHERE rule_id IN ({}) \
           AND starts_with(details->>'observation', '{POLICY}') \
           AND lower(details->>'observation') <> lower('{POLICY}' || substr(rule_id, 14)) GROUP BY rule_id",
        rules.join(", ")
    );
    let names: BTreeMap<String, String> =
        rows(client, &sql).await?.into_iter().filter_map(|row| Some((row.first()?.clone()?, row.get(1)?.clone()?))).collect();
    for alert in alerts {
        if let Some(name) = number(alert).and_then(|policy| names.get(&format!("azure-policy.{policy}"))) {
            alert["vector"] = json!(name);
        }
    }
    Ok(())
}

fn shield_record((subscription, key): (&str, &str), told: &Value, severities: &[&str], since: i64, lang: MailLang) -> Option<Value> {
    let text = |field: &str| told[field].as_str().unwrap_or_default();
    let severity = text("severity").to_ascii_lowercase();
    let at = told["told_at_ms"].as_i64()? / 1000;
    if at >= since || !severities.contains(&severity.as_str()) {
        return None;
    }
    let found = listed_finding(text("title"), text("title_ko"), text("target"));
    let of = |both: [String; 2]| { let [ko, en] = both; if lang == MailLang::Ko { ko } else { en } };
    let mut record = json!({
        "alert_id": key, "severity": severity, "category": "shield_finding", "source_table": "subscription_shield",
        "vector": of(found.title), "resource": found.resource, "detected_at": format_utc_rfc3339(at.unsigned_abs()),
        "finding": { "key": key, "subscription": subscription, "severity": severity, "told_at": at,
            "title": text("title"), "title_ko": text("title_ko"), "target": text("target") },
    });
    // A resource in a group is named with its group, like every other alert.
    if group_name(&neutral_path(&found.resource)).is_none() {
        let place = of(found.place);
        if found.resource.is_empty() {
            record["resource"] = json!(place);
        }
        record["place"] = json!(place);
    }
    Some(record)
}

#[cfg(test)]
mod tests {
    use super::super::{alert_id, build_operational_alert_persist_sql};
    use super::*;
    use crate::test_database::with_test_database;

    fn stress(severity: AlertSeverity, value: &str) -> OperationalAlertEvent {
        OperationalAlertEvent {
            source: String::from("azure_log_observer"),
            alert_kind: String::from("metric_stress_critical"),
            severity,
            subscription_id: String::from("s"),
            resource_id: String::from("r"),
            title: String::from("T"),
            summary: String::from("S"),
            recommended_guard: None,
            evidence_digest: String::from(value),
            observed_at: String::from("2026-12-25T00:00:00Z"),
        }
    }

    #[test]
    fn a_shield_finding_is_listed_without_its_marks_once_it_is_not_new() {
        let told = json!({ "title": "[FDAI HIGH][INV-04] Defender is off", "title_ko": "[FDAI HIGH][INV-04] Defender 꺼짐",
            "severity": "High", "told_at_ms": 5_000, "target": "subscription", "is_setting": true });
        let record = shield_record(("s", "k"), &told, &["high"], 6, MailLang::Ko).unwrap_or_default();
        assert_eq!((record["vector"].as_str(), record["severity"].as_str()), (Some("Defender 꺼짐"), Some("high")));
        assert_eq!((record["place"].as_str(), record["finding"]["subscription"].as_str()), (Some("구독 전체"), Some("s")));
        assert!(shield_record(("s", "k"), &told, &["high"], 5, MailLang::Ko).is_none(), "still new");
        assert!(shield_record(("s", "k"), &told, &["critical"], 6, MailLang::Ko).is_none());
    }

    #[test]
    fn the_same_finding_on_several_resources_is_one_kind_and_names_each_once() {
        let id = "11111111-2222-3333-4444-555555555555";
        let told = |name: &str, target: &str| {
            let told = json!({ "title": format!("[FDAI CRITICAL][AP-01] Subscription Attack Path Detected — Choke Point: {name}"),
                "severity": "critical", "told_at_ms": 5_000, "target": target, "is_setting": true });
            shield_record(("s", name), &told, &["critical"], 6, MailLang::Ko).expect("listed")
        };
        let vault = "/subscriptions/s/resourcegroups/rg-a/providers/microsoft.keyvault/vaults/kv-a";
        let all = [told("kv-a", vault), told("id-app", &format!("mi:{id}")), told(id, &format!("mi:{id}"))];
        let event = message(&all, MailLang::Ko).expect("a message");
        let lines: Vec<&str> = event.summary.lines().collect();
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[1].contains("\tkv-a (rg-a) 외 2건\t") && !lines[1].split('\t').next().unwrap_or_default().contains("kv-a"), "{lines:?}");
        assert_eq!([&all[1]["place"], &all[2]["place"]], ["id-app", "이름을 알 수 없는 관리 ID"]);
        let listed = listed(&all, 9);
        assert_eq!((listed["at"].as_i64(), listed["findings"].as_array().map(Vec::len), &listed["findings"][0]["target"]), (Some(9), Some(3), &json!(vault)));
        assert!(listed["alerts"].as_array().is_some_and(Vec::is_empty));
    }

    fn record(severity: &str, title: &str, resource: &str, at: &str) -> Value {
        json!({ "alert_id": resource, "severity": severity, "category": "test", "vector": title, "resource": resource, "detected_at": at })
    }

    #[test]
    fn the_message_counts_all_and_names_the_most_important_ones() {
        assert!(message(&[], MailLang::Ko).is_none());
        let mut all: Vec<Value> = (0..6).map(|n| record("high", &format!("문제 {n}이 있습니다"), &format!("r{n}"), "2026-12-25T00:00:00Z")).collect();
        all.push(record("critical", "서버가 멈췄습니다", "vm-1", "2026-12-26T00:00:00Z"));
        all.push(record("critical", "서버가 멈췄습니다", "vm-2", "2026-12-24T00:00:00Z"));
        let event = message(&all, MailLang::Ko).expect("a message");
        assert_eq!((event.title.as_str(), event.severity), ("아직 남아 있는 문제 8건", AlertSeverity::Critical));
        let lines: Vec<&str> = event.summary.lines().collect();
        assert!(lines[0].contains("심각 2건, 높음 6건"));
        assert_eq!(lines[1], "- 서버가 멈췄습니다\tvm-1 외 1건\t심각\t2026-12-24 09:00 KST");
        assert_eq!((lines.len(), lines[6]), (7, "+2"));
        let chat = fdai_adapter_cloud::alert_mail::chat::slack_message(&super::super::chat_alert(
            "standing-1", &event, "https://console.example.com/operations/alert-quality?list=remaining", &super::super::MailSettings::speaking(MailLang::Ko),
        )).to_string();
        for expected in ["아직 남아 있는 문제 8건", "vm-1 외 1건", "외 2건은 콘솔에서", "https://console.example.com/operations/alert-quality?list=remaining"] {
            assert!(chat.contains(expected), "{expected} in {chat}");
        }
        assert!(!chat.contains("발견 시각"), "{chat}");
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn the_chat_channels_get_one_summary_a_day_at_the_chosen_hour() {
        with_test_database(|db| async move {
            std::env::set_var("FDAI_ALERT_WEBHOOK_URL", "https://relay.example.com/standing");
            let mut client = PgWireClient::connect(&db.cfg).await.expect("connect");
            let sent = |rows: Vec<Vec<Option<String>>>| rows.first().and_then(|row| row.first()?.clone()).unwrap_or_default();
            let count = "SELECT count(*)::text FROM state_kv WHERE value::text LIKE '%standing-%' AND value::text LIKE '%problems_still_open%'";
            let day = (current_unix_secs() as i64 / 86_400 + 2) * 86_400;
            let at = |raw: &str| DailySummary::parse(raw).expect("valid");
            let (five, off) = (at("5"), at("off"));
            let mut run = Vec::new();
            for (hour, summary) in [(1, five), (4, five)] {
                tick_at(&mut client, day + hour * HOUR, MailLang::Ko, summary).await.expect("tick");
            }
            run.push(sent(client.simple_query(count).await.expect("count").rows));
            let high = OperationalAlertEvent { alert_kind: "resource_health_unavailable".into(), ..stress(AlertSeverity::High, "1") };
            client.simple_query(&build_operational_alert_persist_sql("stays", &high)).await.expect("stored");
            // The first hour comes, nothing twice, another hour on the same day, off, on again, the next hour.
            for (hour, summary) in [(5, five), (6, five), (9, at("8")), (32, off), (34, five), (53, five)] {
                tick_at(&mut client, day + (hour + 24) * HOUR, MailLang::Ko, summary).await.expect("tick");
                run.push(sent(client.simple_query(count).await.expect("count").rows));
            }
            std::env::remove_var("FDAI_ALERT_WEBHOOK_URL");
            assert_eq!(run, ["0", "1", "1", "2", "2", "2", "3"]);
            let kept = client.simple_query(&format!("SELECT value->'listed'->'alerts'->>0 FROM state_kv WHERE key = '{STATE_KEY}'")).await.expect("listed");
            assert_eq!(sent(kept.rows), "stays");
        })
        .await;
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_problem_that_stays_is_told_once_and_listed_until_it_ends() {
        with_test_database(|db| async move {
            let mut client = PgWireClient::connect(&db.cfg).await.expect("connect");
            let high = stress(AlertSeverity::High, "1");
            let id = alert_id(&high, "cpu");
            client.simple_query(&build_operational_alert_persist_sql(&id, &high)).await.expect("stored");
            assert!(!is_told(Some(&mut client), &id, &high).await, "no channel took it yet");
            let receipt = format!(
                "INSERT INTO state_kv (key, value) VALUES ('runtime:alert-delivery:one', '{{\"alert_id\": \"{id}\", \"state\": \"accepted\"}}')"
            );
            client.simple_query(&receipt).await.expect("receipt");
            assert!(is_told(Some(&mut client), &id, &stress(AlertSeverity::High, "2")).await);
            assert!(!is_told(Some(&mut client), &id, &stress(AlertSeverity::Critical, "2")).await, "worse");
            assert!(!is_told(Some(&mut client), &id, &OperationalAlertEvent { alert_kind: "an_act".into(), ..high.clone() }).await);

            let now = current_unix_secs() as i64;
            assert!(load(&mut client, &["high"], now - 10, now, MailLang::Ko, 10).await.expect("read").is_empty(), "still new");
            let listed = load(&mut client, &["high"], now + 10, now, MailLang::Ko, 10).await.expect("read");
            assert_eq!(listed.len(), 1);
            assert!(load(&mut client, &["critical"], now + 10, now, MailLang::Ko, 10).await.expect("read").is_empty());

            // An alert that was stored with the number of its policy gets the name that a finding knows.
            let policy = "11111111-2222-3333-4444-555555555555";
            let mut alerts = [json!({ "vector": format!("{POLICY}{policy}") }), json!({ "vector": "T" })];
            name_policies(&mut client, &mut alerts, MailLang::Ko).await.expect("read");
            assert_eq!(alerts[0]["vector"], format!("{POLICY}{policy}"));
            let finding = format!(
                "INSERT INTO ontology_resource (id, object_type, properties) VALUES ('r1', 'Resource', '{{}}'), ('r2', 'Resource', '{{}}'); \
                 INSERT INTO ontology_finding (rule_id, resource_ref, severity, state, detected_at, details) \
                 SELECT 'azure-policy.{policy}', id, 'high', 'open', now(), jsonb_build_object('observation', \
                   '{POLICY}' || CASE id WHEN 'r1' THEN '{policy}' ELSE 'Example policy' END) FROM ontology_resource WHERE id IN ('r1', 'r2')"
            );
            client.simple_query(&finding).await.expect("findings");
            name_policies(&mut client, &mut alerts, MailLang::Ko).await.expect("read");
            assert_eq!([&alerts[0]["vector"], &alerts[1]["vector"]], ["Azure Policy NonCompliant: Example policy", "T"]);

            // A check that does not end its alerts notes what it finds again.
            let posture = OperationalAlertEvent { alert_kind: "fdai.mon.ex-11".into(), ..high.clone() };
            let other = alert_id(&posture, "auditor");
            client.simple_query(&build_operational_alert_persist_sql(&other, &posture)).await.expect("stored");
            assert_eq!(load(&mut client, &["high"], now + 10, now, MailLang::Ko, 10).await.expect("read").len(), 1);
            note_lasting(&mut client, &[other]).await;
            assert_eq!(load(&mut client, &["high"], now + 10, now, MailLang::Ko, 10).await.expect("read").len(), 2);

            client.simple_query("UPDATE state_kv SET value = value || '{\"state\": \"resolved\"}' WHERE key LIKE 'runtime:operational-alert:%'").await.expect("ended");
            assert!(!is_told(Some(&mut client), &id, &high).await, "it came back");
            assert!(load(&mut client, &["high"], now + 10, now, MailLang::Ko, 10).await.expect("read").is_empty());
        })
        .await;
    }
}
