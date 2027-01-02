// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The inbox of the Console: what a person who has no chat channel and no mail must not miss.
//!
//! It holds nothing of its own. The rows come from the open alerts, from the messages of the live checks
//! that no alert stands for, and from the approvals that wait. A mute of the alert messages counts here too.
//! Critical and high alerts are listed by the work that caused them. The answer counts what is left out.
//!
//! What a person has read is one small record for each person. It never changes an alert. When the record is
//! full, the oldest entries are dropped, so something is unread again and nothing gets lost.

use super::alert_works::{open_works_where, OpenWorks};
use super::*;
use crate::{directory_search::Asked, domains::chat::question_labels::alert_category_names};
use crate::repos::chat::{after_changes::Compared, regular_checks::{Check, Progress}};
use fdai_adapter_postgres::pg_quote_literal;
use fdai_contracts::digest::sha256_hex_raw;
use fdai_domain_core::{alert_mute::group_name, alert_words::{split_body, words_of_stored}, anti_hallucination::parse_rfc3339_epoch_secs};
use std::{collections::{BTreeMap, HashMap}, future::Future};

const LISTED: usize = 100;
/// The items of one row that the panel shows.
const LISTED_ITEMS: usize = 10;
const LISTED_PLACES: usize = 3;
const MESSAGES: usize = 2_000;
/// A message has no state that ends, so one that was read leaves after a while.
const READ_MESSAGE_SECS: i64 = 7 * 86_400;
const MOST_MARKS: usize = 200;
const PREFIX: &str = "runtime:inbox-read:";
/// The record of a person who does not come back is removed.
const FORGOTTEN_AFTER: &str = "180 days";

const URGENT: &str = "lower(COALESCE(value->>'severity', '')) IN ('critical', 'high')";
const MUTED: &str = "COALESCE(value->>'notification', '') = 'muted'";

/// One line. `news` holds for each thing in it when it happened and when it was told, in seconds.
#[derive(Clone, Debug)]
pub(crate) struct Row {
    /// What stays the same when the line grows: the account, the kind, or the check.
    key: String,
    kind: &'static str,
    news: Vec<(i64, i64)>,
    rank: u8,
    shown: Value,
}

impl Row {
    fn told(&self) -> i64 {
        self.news.iter().map(|(_, told)| *told).max().unwrap_or(0)
    }
}

/// The same for every person.
#[derive(Clone, Debug, Default)]
pub(crate) struct Inbox {
    rows: Vec<Row>,
    counts: Value,
}

/// A person read what `key` holds from `from` to `to`, as far as it was told until `until`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Mark {
    key: String,
    from: i64,
    to: i64,
    until: i64,
}

impl Mark {
    pub(crate) fn is_valid(&self) -> bool {
        self.from <= self.to && self.until > 0 && !self.key.is_empty() && self.key.len() <= 40
            && self.key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b':')
    }

    fn covers(&self, key: &str, (at, told): (i64, i64)) -> bool {
        self.key == key && self.from <= at && at <= self.to && told <= self.until
    }
}

/// What one person has read. `all` holds a time for each kind of row.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Reading {
    #[serde(default)]
    all: BTreeMap<String, i64>,
    #[serde(default)]
    marks: Vec<Mark>,
}

impl Reading {
    fn has_read(&self, row: &Row, news: (i64, i64)) -> bool {
        self.all.get(row.kind).is_some_and(|until| news.1 <= *until) || self.marks.iter().any(|mark| mark.covers(&row.key, news))
    }

    fn add(&mut self, all: &BTreeMap<String, i64>, marks: &[Mark]) {
        for (kind, until) in all.iter().filter(|(kind, _)| ["work", "message", "approval", "check"].contains(&kind.as_str())) {
            let known = self.all.entry(kind.clone()).or_default();
            *known = (*known).max(*until);
        }
        self.marks.retain(|old| !marks.iter().any(|new| new.key == old.key && new.from <= old.from && old.to <= new.to && old.until <= new.until));
        self.marks.extend(marks.iter().cloned());
        let all = &self.all;
        self.marks.retain(|mark| mark.key.split(':').next().and_then(|kind| all.get(kind)).is_none_or(|until| mark.until > *until));
        self.marks.sort_by_key(|mark| std::cmp::Reverse(mark.until));
        self.marks.truncate(MOST_MARKS);
    }
}

/// No name of an account goes into the record of a person.
fn key_of(kind: &str, what: &str) -> String {
    format!("{kind}:{}", &sha256_hex_raw(what.as_bytes())[..16])
}

fn rank(severity: &str) -> u8 {
    u8::from(!severity.eq_ignore_ascii_case("critical"))
}

fn work_rows(read: &OpenWorks, now: i64) -> Vec<Row> {
    let text = |value: &Value, key: &str| value[key].as_str().unwrap_or("").to_string();
    read.works
        .iter()
        .map(|work| {
            let alerts: Vec<&Value> = work["alerts"].as_array().into_iter().flatten().filter_map(|at| read.alerts.get(at.as_u64()? as usize)).collect();
            let news: Vec<(i64, i64)> = alerts
                .iter()
                .map(|alert| {
                    let at = alert["at"].as_i64().unwrap_or(0);
                    // A clock that is ahead must not keep an alert unread for ever.
                    (at, alert["news_at"].as_i64().unwrap_or(at).max(at).min(now))
                })
                .collect();
            // The kinds of the worst severity first, and then the one with the most alerts.
            let mut kinds: BTreeMap<String, (u8, usize)> = BTreeMap::new();
            for alert in &alerts {
                let kind = Some(text(work, "category")).filter(|kind| !kind.is_empty()).unwrap_or_else(|| text(alert, "category"));
                let known = kinds.entry(kind).or_insert((1, 0));
                *known = (known.0.min(rank(&text(alert, "severity"))), known.1 + 1);
            }
            let mut kinds: Vec<(String, (u8, usize))> = kinds.into_iter().collect();
            kinds.sort_by_key(|(_, (rank, count))| (*rank, std::cmp::Reverse(*count)));
            let first = kinds.first().map(|(kind, _)| kind.as_str()).unwrap_or_default();
            let (ko, en) = alert_category_names(first);
            let mut places: Vec<(String, usize)> = Vec::new();
            for alert in &alerts {
                let place = text(alert, "place");
                if group_name(&place).is_none() {
                    continue;
                }
                match places.iter_mut().find(|(known, _)| *known == place) {
                    Some(known) => known.1 += 1,
                    None => places.push((place, 1)),
                }
            }
            places.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
            let critical = alerts.iter().filter(|alert| rank(&text(alert, "severity")) == 0).count();
            let id = text(work, "id");
            let who = text(work, "account_key");
            let key = if who.is_empty() { format!("kind {}", text(work, "category")) } else { who };
            Row {
                key: key_of("work", &key),
                kind: "work",
                news,
                rank: u8::from(critical == 0),
                shown: json!({
                    "title": { "ko": ko, "en": en }, "more_kinds": kinds.len().saturating_sub(1), "critical": critical,
                    "by": work["by"], "account": work["account"], "account_id": work["account_id"],
                    "account_named": work["account_named"], "account_gone": work["account_gone"],
                    "places": places.iter().take(LISTED_PLACES).map(|(place, _)| json!({ "name": group_name(place), "ref": place })).collect::<Vec<_>>(),
                    "more_places": places.len().saturating_sub(LISTED_PLACES),
                    "href": format!("/operations/alert-quality?item={}{id}", if alerts.len() == 1 { "" } else { "work:" }),
                }),
            }
        })
        .collect()
}

/// The title without the marks at its start, and the code of the check among them: `[FDAI HIGH][AP-01] …`.
fn title_and_code(raw: &str) -> (String, Option<&str>) {
    let (mut title, mut code) = (raw.trim(), None);
    while let Some((mark, rest)) = title.strip_prefix('[').and_then(|rest| rest.split_once(']')) {
        if !mark.starts_with("FDAI") {
            code = code.or(Some(mark));
        }
        title = rest.trim_start();
    }
    (title.replace('`', ""), code)
}

/// One message as the panel shows it. The records of an earlier version get the words of today.
fn message_item(record: &Value, told: i64, last: i64) -> Value {
    let text = |key: &str| record[key].as_str().unwrap_or("").to_string();
    let rewritten = words_of_stored(&text("title"), &text("body"));
    let mut target = text("target");
    let (title, body) = if let Some((words, address)) = rewritten {
        target = if target.is_empty() { address } else { target };
        ([words.title_ko, words.title_en], [words.body_ko, words.body_en])
    } else {
        let both = |field: &str| {
            let en = title_and_code(&text(field)).0;
            let ko = title_and_code(&text(&format!("{field}_ko"))).0;
            [if ko.is_empty() { en.clone() } else { ko }, en]
        };
        (both("title"), both("body"))
    };
    let [(body_ko, next_ko), (body_en, next_en)] = body.map(|body| split_body(&body, !target.is_empty()));
    json!({
        "title": { "ko": title[0], "en": title[1] }, "body": { "ko": body_ko, "en": body_en },
        "next": next_ko.zip(next_en).map(|(ko, en)| json!({ "ko": ko, "en": en })),
        "target": target, "name": target.rsplit('/').next(), "severity": record["severity"], "scope": record["scope"], "at": told, "last": last,
        // A lost role of FDAI is given back in the list of missing permissions.
        "fix": (record["recommended_action"] == "give_own_right_back").then_some("access"),
    })
}

/// The messages of the live checks by the check that sent them. One whose end was reported is left out.
fn message_rows(records: &[Value]) -> Vec<Row> {
    let text = |value: &Value, key: &str| value[key].as_str().unwrap_or("").to_string();
    let ends: HashMap<(String, String), i64> = records
        .iter()
        .filter(|record| text(record, "severity").eq_ignore_ascii_case("resolved"))
        .filter_map(|record| {
            let key = text(record, "dedup_key");
            Some(((text(record, "source"), key.strip_suffix(":resolved")?.to_string()), record["recorded_at_s"].as_i64()?))
        })
        .collect();
    let mut groups: BTreeMap<String, Vec<(i64, i64, &Value)>> = BTreeMap::new();
    for record in records {
        let (source, dedup) = (text(record, "source"), text(record, "dedup_key"));
        let Some(last) = record["recorded_at_s"].as_i64() else { continue };
        if text(record, "severity").eq_ignore_ascii_case("resolved") {
            continue;
        }
        let mut told = record["news_at_s"].as_i64().unwrap_or(last);
        match ends.get(&(source.clone(), dedup.clone())) {
            Some(end) if *end >= last => continue,
            // It came back after its end.
            Some(end) => told = told.max(*end + 1),
            None => {}
        }
        let title = text(record, "title");
        let check = title_and_code(&title).1.unwrap_or_else(|| dedup.split(':').next().unwrap_or_default()).to_string();
        groups.entry(format!("{source} {check}")).or_default().push((told, last, record));
    }
    groups
        .into_iter()
        .map(|(key, mut group)| {
            group.sort_by_key(|(told, _, record)| (rank(&text(record, "severity")), std::cmp::Reverse(*told)));
            let critical = group.iter().filter(|(_, _, record)| rank(&text(record, "severity")) == 0).count();
            let items: Vec<Value> = group
                .iter()
                .take(LISTED_ITEMS)
                .map(|(told, last, record)| message_item(record, *told, *last))
                .collect();
            Row {
                key: key_of("message", &key),
                kind: "message",
                // Everything of one check is one line, so the time of the event has no part in it.
                news: group.iter().map(|(told, _, _)| (0, *told)).collect(),
                rank: u8::from(critical == 0),
                shown: json!({ "title": items.first().map(|item| item["title"].clone()), "critical": critical, "items": items }),
            }
        })
        .collect()
}

fn approval_row(parked: &[Vec<Option<String>>], now: i64) -> Option<Row> {
    let news: Vec<(i64, i64)> = parked.iter().map(|row| (0, parse_rfc3339_epoch_secs(&cell_str(row, 0)).unwrap_or(1).min(now))).collect();
    (!news.is_empty()).then(|| Row {
        key: key_of("approval", ""),
        kind: "approval",
        news,
        rank: 1,
        shown: json!({
            "title": { "ko": "승인을 기다리는 요청", "en": "Requests that wait for an approval" }, "critical": 0, "href": "/operations/hil-queue",
        }),
    })
}

/// Why a run failed or a check was stopped, in Korean and in English.
fn check_words(reason: &str) -> (&'static str, &'static str) {
    match reason {
        "finished" => ("정한 끝에 도달해 점검을 껐습니다.", "The check reached its end and is off now."),
        "no_access" => ("만든 사람에게 FDAI를 볼 권한이 없어 점검을 껐습니다.", "The check is off, because its person may not use FDAI any more."),
        "unseen" => ("60일 동안 FDAI를 열지 않아 점검을 껐습니다.", "The check is off, because you did not open FDAI for 60 days."),
        "no_model" => ("AI 모델이 답하지 않아 점검하지 못했습니다.", "The check failed, because the AI model did not answer."),
        "asks_for_a_change" => ("질문이 조회가 아니라 작업 요청으로 읽혀 점검하지 못했습니다.", "The check failed, because the question reads as a request to do something."),
        "time_limit" => ("10분 안에 끝나지 않아 멈췄습니다.", "The check was stopped after 10 minutes."),
        _ => ("점검하지 못했습니다.", "The check failed."),
    }
}

/// The regular checks of one person, one line for each. The shared inbox does not hold them.
pub(crate) fn check_rows(checks: &[(Check, Progress)]) -> Vec<Row> {
    checks
        .iter()
        .filter_map(|(check, progress)| {
            let mut news: Vec<(i64, i64)> = progress.runs.iter().filter(|run| run.told).map(|run| (0, run.ended_at)).collect();
            let latest = progress.runs.iter().find(|run| run.told);
            let (mut ko, mut en) = match latest {
                Some(run) if run.status == "failed" => {
                    let (ko, en) = check_words(&run.reason);
                    (ko.to_string(), en.to_string())
                }
                Some(run) => (run.summary.clone(), run.summary.clone()),
                None => Default::default(),
            };
            if !progress.paused.is_empty() {
                let (why_ko, why_en) = check_words(&progress.paused);
                news.push((0, progress.paused_at));
                (ko, en) = (format!("{ko} {why_ko}").trim().to_string(), format!("{en} {why_en}").trim().to_string());
            }
            (!news.is_empty()).then(|| Row {
                key: key_of("check", &check.id),
                kind: "check",
                news,
                rank: 2,
                shown: json!({
                    "title": { "ko": check.name, "en": check.name }, "critical": 0, "body": { "ko": ko, "en": en },
                    "href": format!("/chat/sessions/{}", check.session_id()),
                }),
            })
        })
        .collect()
}

/// What came into a conversation by itself after a change that it had asked for.
pub(crate) fn after_change_rows(compared: &[Compared]) -> Vec<Row> {
    compared
        .iter()
        .map(|one| Row {
            key: key_of("check", &one.run_id),
            kind: "check",
            news: vec![(0, one.at)],
            rank: 2,
            shown: json!({
                "title": { "ko": format!("변경 앞뒤 비교: {}", one.resource), "en": format!("Before and after the change: {}", one.resource) }, "critical": 0,
                "body": { "ko": one.summary_ko, "en": one.summary_en }, "href": format!("/chat/sessions/{}", one.session_id),
            }),
        })
        .collect()
}

/// Something about a permission of FDAI: a request that waits for an Owner, or its answer.
pub(crate) struct AccessNews<'a> {
    pub(crate) key: &'a str,
    pub(crate) at_ms: u64,
    /// It stays until somebody handled it. Otherwise it leaves some days after it was read.
    pub(crate) waits: bool,
    pub(crate) title: (String, String),
    pub(crate) body: (String, String),
    pub(crate) href: String,
}

pub(crate) fn access_row(news: AccessNews<'_>) -> Row {
    let kind = if news.waits { "approval" } else { "check" };
    Row {
        key: key_of(kind, &format!("access:{}", news.key)),
        kind,
        news: vec![(0, i64::try_from(news.at_ms / 1000).unwrap_or(0))],
        rank: 1,
        shown: json!({
            "title": { "ko": news.title.0, "en": news.title.1 }, "body": { "ko": news.body.0, "en": news.body.1 }, "critical": 0, "href": news.href,
            "label": { "ko": "권한", "en": "Permission" }, "access": if news.waits { news.key } else { "" },
        }),
    }
}

/// An outside connection that stopped working. It leaves when the connection works again.
pub(crate) fn connection_row(key: &str, since_ms: u64, title: (String, String), body: (String, String), href: &str) -> Row {
    Row {
        key: key_of("check", &format!("connection:{key}")),
        kind: "check",
        news: vec![(0, i64::try_from(since_ms / 1000).unwrap_or(0))],
        rank: 1,
        shown: json!({
            "title": { "ko": title.0, "en": title.1 }, "body": { "ko": body.0, "en": body.1 }, "critical": 0, "href": href,
            "label": { "ko": "연결", "en": "Connection" },
        }),
    }
}

/// Reads what the inbox holds. A failed read is an error, so nobody takes it for an empty inbox.
pub(crate) async fn read_inbox<F, R>(db: &DbHandle, names_of: F) -> Result<Inbox, &'static str>
where
    F: FnOnce(Vec<(String, String)>) -> R,
    R: Future<Output = Asked>,
{
    let which = format!("AND {URGENT} AND NOT {MUTED}");
    let counts = format!(
        "SELECT count(*) FILTER (WHERE {MUTED}), count(*) FILTER (WHERE NOT {MUTED} AND NOT {URGENT}) \
         FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' \
           AND lower(COALESCE(value->>'state', '')) NOT IN ('acknowledged', 'resolved')"
    );
    // Only a record that Core marked can say that no alert stands for it.
    let messages = format!(
        "SELECT value::text FROM state_kv WHERE key LIKE 'operator-state:realtime-alert:%' AND value->>'has_alert' = 'false' \
         ORDER BY updated_at DESC, key LIMIT {MESSAGES}"
    );
    let parked = concat!(
        "SELECT COALESCE(kv.value->>'parked_at', '') FROM state_kv kv WHERE ",
        crate::repos::overview::hil_park_pending_predicate_sql!(),
        " LIMIT 1000"
    );
    let (works, counts, messages, parked) = tokio::join!(
        open_works_where(db, &which, names_of),
        db.query_single_readonly(&counts),
        db.query_single_readonly(&messages),
        db.query_single_readonly(parked),
    );
    let works = works?;
    let (Ok(counts), Ok(messages), Ok(parked)) = (counts, messages, parked) else { return Err("postgres_unreachable") };
    let now = alert_mutes::now();
    let records: Vec<Value> = messages.rows.iter().map(|row| parse_json_cell(row, 0)).collect();
    let mut rows = work_rows(&works, now);
    rows.extend(message_rows(&records));
    rows.extend(approval_row(&parked.rows, now));
    let count = |at: usize| counts.rows.first().and_then(|row| cell_i64(row, at)).unwrap_or(0);
    Ok(Inbox { rows, counts: json!({ "muted": count(0), "lower": count(1), "more": works.more || records.len() >= MESSAGES }) })
}

/// The inbox as one person sees it: unread first, then the worst, then the newest.
pub(crate) fn inbox_of(inbox: &Inbox, own: &[Row], reading: &Reading) -> Value {
    let now = alert_mutes::now();
    let mut seen: Vec<(usize, &Row)> = inbox
        .rows
        .iter()
        .chain(own)
        .map(|row| (row.news.iter().filter(|news| !reading.has_read(row, **news)).count(), row))
        .filter(|(unread, row)| *unread > 0 || !matches!(row.kind, "message" | "check") || row.told() + READ_MESSAGE_SECS > now)
        .collect();
    seen.sort_by_key(|(unread, row)| (*unread == 0, row.rank, std::cmp::Reverse(row.told()), row.key.clone()));
    let mut until: BTreeMap<&str, i64> = BTreeMap::new();
    for row in inbox.rows.iter().chain(own) {
        let known = until.entry(row.kind).or_default();
        *known = (*known).max(row.told());
    }
    let rows: Vec<Value> = seen
        .iter()
        .take(LISTED)
        .map(|(unread, row)| {
            let times = || row.news.iter().map(|(at, _)| *at);
            let mut shown = row.shown.clone();
            for (key, value) in [
                ("kind", json!(row.kind)),
                ("severity", json!(if matches!(row.kind, "approval" | "check") { "" } else if row.rank == 0 { "critical" } else { "high" })),
                ("count", json!(row.news.len())),
                ("unread", json!(unread)),
                ("told_at", json!(row.told())),
                ("mark", json!(Mark { key: row.key.clone(), from: times().min().unwrap_or(0), to: times().max().unwrap_or(0), until: row.told() })),
            ] {
                shown[key] = value;
            }
            shown
        })
        .collect();
    json!({
        "measurement_status": "measured",
        "unread": seen.iter().filter(|(unread, _)| *unread > 0).count(),
        "rows": rows,
        "rows_left": seen.len().saturating_sub(LISTED),
        "until": until,
        "counts": inbox.counts,
    })
}

fn reading_key(subject: &str) -> String {
    format!("{PREFIX}{}", &sha256_hex_raw(subject.as_bytes())[..32])
}

/// What this person has read. Without a readable record everything is unread.
pub(crate) async fn read_reading(db: &DbHandle, subject: &str) -> Result<Reading, &'static str> {
    let sql = format!("SELECT value::text FROM state_kv WHERE key = {}", pg_quote_literal(&reading_key(subject)));
    let read = db.query_single_readonly(&sql).await.map_err(|_| "postgres_unreachable")?;
    Ok(read.rows.first().and_then(|row| serde_json::from_value(parse_json_cell(row, 0)).ok()).unwrap_or_default())
}

/// Remembers that this person read some rows. No alert changes.
pub(crate) async fn mark_read(db: &DbHandle, subject: &str, all: &BTreeMap<String, i64>, marks: &[Mark]) -> Result<Reading, &'static str> {
    if !db.mutations_allowed() {
        return Err("db_writes_disabled");
    }
    let mut reading = read_reading(db, subject).await?;
    reading.add(all, marks);
    let value = serde_json::to_string(&reading).map_err(|_| "not_saved")?;
    let sql = format!(
        "WITH old AS (DELETE FROM state_kv WHERE starts_with(key, '{PREFIX}') AND key <> {key} AND updated_at < now() - interval '{FORGOTTEN_AFTER}') \
         INSERT INTO state_kv (key, value, updated_at) VALUES ({key}, {}::jsonb, now()) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = now()",
        pg_quote_literal(&value),
        key = pg_quote_literal(&reading_key(subject)),
    );
    db.change_shared_chat_state(&sql).await.map_err(|_| "not_saved")?;
    Ok(reading)
}

#[cfg(test)]
#[path = "inbox_tests.rs"]
mod tests;
