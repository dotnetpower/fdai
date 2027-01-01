// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Ten minutes after a change that a conversation asked for, the measured values before and after it come into
//! that conversation by themselves. The values are compared here by fixed limits. No model takes part, and a
//! comparison never changes anything.

use super::*;
use crate::repos::chat::after_changes::{self as records, Compared, MadeChange};
use crate::repos::chat::LookupResult;
use futures_util::StreamExt as _;

const LOOK_EVERY: Duration = Duration::from_secs(60);
const AT_ONCE: usize = 2;
/// How long after the change a read that failed is tried again, in seconds.
const AGAIN_UNTIL: i64 = 30 * 60;
const MOST_CHARTS: usize = 3;
const FAILED_SHARE: [&str; 2] = ["Requests with 5xx", "Http5xx"];

#[derive(Clone, Copy, PartialEq)]
enum About {
    Errors,
    Latency,
    Other,
}

/// What a metric is about, and its name in Korean and English.
fn about(metric: &str) -> (About, &'static str, &'static str) {
    match metric.to_ascii_lowercase().as_str() {
        "http5xx" | "requests with 5xx" => (About::Errors, "실패한 요청(5xx)", "Failed requests (5xx)"),
        "failedrequests" => (About::Errors, "실패한 요청", "Failed requests"),
        "restartcount" => (About::Errors, "재시작 횟수", "Restarts"),
        "unhealthyhostcount" => (About::Errors, "비정상 서버", "Unhealthy servers"),
        "connections_failed" | "connection_failed" => (About::Errors, "실패한 연결", "Failed connections"),
        "responsetime" | "httpresponsetime" | "applicationgatewaytotaltime" | "totallatency" => (About::Latency, "응답 시간", "Response time"),
        "successe2elatency" => (About::Latency, "처리 시간", "Processing time"),
        "requests" | "totalrequests" | "requestcount" => (About::Other, "요청", "Requests"),
        "http4xx" => (About::Other, "잘못된 요청(4xx)", "Bad requests (4xx)"),
        "replicas" => (About::Other, "복제본", "Replicas"),
        "cpupercentage" | "percentage cpu" | "cpu_percent" | "node_cpu_usage_percentage" => (About::Other, "CPU 사용률", "CPU usage"),
        "memorypercentage" | "memory_percent" | "usedmemorypercentage" | "node_memory_working_set_percentage" => (About::Other, "메모리 사용률", "Memory usage"),
        "available memory percentage" => (About::Other, "남은 메모리", "Free memory"),
        "workingsetbytes" | "memoryworkingset" => (About::Other, "메모리 사용량", "Memory in use"),
        "storage_percent" => (About::Other, "디스크 사용률", "Disk usage"),
        "active_connections" => (About::Other, "연결 수", "Connections"),
        "availability" => (About::Other, "가용성", "Availability"),
        "transactions" => (About::Other, "작업 수", "Transactions"),
        _ => (About::Other, "", ""),
    }
}

struct Values<'a> {
    metric: &'a str,
    unit: &'a str,
    before: Option<f64>,
    after: Option<f64>,
}

fn values_of(found: &Value) -> Vec<Values<'_>> {
    let all = found["values"].as_array().into_iter().flatten();
    all.map(|one| Values { metric: one["metric"].as_str().unwrap_or(""), unit: one["unit"].as_str().unwrap_or(""), before: one["before"].as_f64(), after: one["after"].as_f64() })
        .filter(|one| one.before.is_some() || one.after.is_some())
        .collect()
}

/// -1 better, 1 worse, 0 no clear difference. A few single errors or some milliseconds say nothing.
fn change_of(one: &Values<'_>, requests: Option<(f64, f64)>) -> i8 {
    let (Some(mut before), Some(mut after)) = (one.before, one.after) else { return 0 };
    let least = match about(one.metric).0 {
        About::Errors if FAILED_SHARE.contains(&one.metric) => 5.0,
        About::Errors => 1.0,
        About::Latency => if one.unit == "Seconds" { 0.05 } else { 50.0 },
        About::Other => return 0,
    };
    if (after - before).abs() < least {
        return 0;
    }
    // Fewer failures with fewer requests are no improvement, so the shares are compared.
    if let Some((asked_before, asked_after)) = requests.filter(|_| FAILED_SHARE.contains(&one.metric)) {
        if asked_before <= 0.0 || asked_after <= 0.0 {
            return 0;
        }
        (before, after) = (before / asked_before, after / asked_after);
    }
    if after > before * 1.25 { 1 } else if after < before * 0.8 { -1 } else { 0 }
}

fn result_of(values: &[Values<'_>]) -> &'static str {
    let requests = values.iter().find(|one| one.metric == "Requests").and_then(|one| one.before.zip(one.after));
    let told: Vec<_> = values.iter().filter(|one| about(one.metric).0 != About::Other && one.before.is_some() && one.after.is_some()).collect();
    let changes: Vec<i8> = told.iter().map(|one| change_of(one, requests)).collect();
    if values.is_empty() {
        "not_measured"
    } else if changes.contains(&1) {
        "worse"
    } else if changes.contains(&-1) {
        "better"
    } else if told.is_empty() {
        "no_errors_measured"
    } else if values.iter().any(|one| about(one.metric).1 == "요청" && one.after == Some(0.0)) {
        "no_requests"
    } else {
        "same"
    }
}

fn summary(result: &str) -> (&'static str, &'static str) {
    match result {
        "worse" => ("오류나 응답 시간이 나빠졌습니다.", "Errors or response times got worse."),
        "better" => ("오류나 응답 시간이 좋아졌습니다.", "Errors or response times got better."),
        "same" => ("오류와 응답 시간에 뚜렷한 차이가 없습니다.", "Errors and response times show no clear difference."),
        "no_requests" => ("변경 뒤에 들어온 요청이 없어 나아졌는지 아직 알 수 없습니다.", "No request came in after the change, so it is not known yet whether it helped."),
        _ => ("이 리소스는 오류나 응답 시간을 재지 않아 사용량만 비교했습니다.", "This resource measures no errors or response times, so only its usage was compared."),
    }
}

fn number(value: f64) -> String {
    let (digits, text) = if value.abs() >= 100.0 || value.fract().abs() < 1e-9 { (0, format!("{value:.0}")) } else { (2, format!("{value:.2}")) };
    if digits == 0 { text } else { text.trim_end_matches('0').trim_end_matches('.').to_string() }
}

fn shown(value: Option<f64>, unit: &str, english: bool) -> String {
    let Some(value) = value else { return String::from(if english { "no value" } else { "값 없음" }) };
    match unit {
        "Percent" => format!("{}%", number(value)),
        "MilliSeconds" => format!("{} ms", number(value)),
        "Seconds" if value.abs() < 1.0 => format!("{} ms", number(value * 1000.0)),
        "Seconds" => format!("{} s", number(value)),
        "Bytes" => format!("{} MiB", number(value / 1_048_576.0)),
        _ => number(value),
    }
}

/// The text that comes into the conversation.
fn report(change: &MadeChange, values: &[Values<'_>], minutes: u64, result: &str, english: bool) -> String {
    let (ko, en) = planned_orders::action_name(&change.action_type);
    let name = change.resource_ref.rsplit('/').next().unwrap_or("").replace(['`', '|'], "");
    let (sum_ko, sum_en) = summary(result);
    let rows: String = values
        .iter()
        .map(|one| {
            let (_, name_ko, name_en) = about(one.metric);
            let known = if english { name_en } else { name_ko };
            let name = if known.is_empty() { one.metric.replace('|', "/") } else { known.to_string() };
            format!("\n| {name} | {} | {} |", shown(one.before, one.unit, english), shown(one.after, one.unit, english))
        })
        .collect();
    if english {
        format!("**{sum_en}**\n\nFor `{name}`, the {minutes} minutes after \"{en}\" are compared with the {minutes} minutes before it.\n\n| Value | Before | After |\n|---|---|---|{rows}\n\nA short time can also differ by chance. Ask \"compare 6 hours before and after\" later for a surer answer.")
    } else {
        format!("**{sum_ko}**\n\n`{name}`에 \"{ko}\"를 실행한 뒤 {minutes}분을 실행 전 {minutes}분과 비교했습니다.\n\n| 값 | 실행 전 | 실행 후 |\n|---|---|---|{rows}\n\n짧은 시간이라 우연한 차이일 수도 있습니다. 나중에 \"앞뒤 6시간을 비교해줘\"라고 물으면 더 확실한 답을 얻습니다.")
    }
}

/// The charts of what was compared, the values that decide first.
fn charts(found: &Value, at: &str) -> Vec<Value> {
    let mut series: Vec<_> = found["series"].as_array().into_iter().flatten().map(azure_investigation::series_of).collect();
    series.sort_by_key(|one| about(&one.metric).0 == About::Other);
    let result = LookupResult { source: String::from("azure"), series, ..LookupResult::default() };
    let mut charts = planned_surfaces::metric_lines(&result, 0, at);
    charts.truncate(MOST_CHARTS);
    charts
}

/// Compares one change and writes the answer down. A Core that does not answer is asked again a minute later.
async fn compare(state: &AppState, store: &SharedChatStore, change: &MadeChange) -> Result<(), String> {
    let auth = SafeAuthHeaders { repeated: true, ..SafeAuthHeaders::default() };
    let made_at = crate::repos::evidence::report_schedules::format_utc_rfc3339(change.made_at);
    let read = json!({ "kind": "before_after", "title": "values before and after the change", "target": change.resource_ref, "at": made_at, "hours": 1 });
    let answer = application_log_lines::ask_core(state, &auth, "/internal/azure/read", &json!({ "reads": [read] })).await.ok_or("core_did_not_answer")?;
    let now = i64::try_from(fdai_contracts::digest::now_unix_secs()).unwrap_or(0);
    conclude(&state.db, store, change, &answer["results"][0], now).await
}

async fn conclude(db: &crate::db::DbHandle, store: &SharedChatStore, change: &MadeChange, found: &Value, now: i64) -> Result<(), String> {
    if found["ok"] != true && now < change.made_at + AGAIN_UNTIL {
        return Err(found["error"].as_str().unwrap_or("azure_did_not_answer").chars().take(200).collect());
    }
    let values = values_of(found);
    let result = result_of(&values);
    let (ko, en) = summary(result);
    if result != "not_measured" {
        let english = is_english_dominant_prompt(&change.question);
        let asked = if english { "Values before and after the change" } else { "변경 앞뒤의 값 비교" };
        let mut req = parse_stream_request(&json!({ "message": asked, "session_id": change.session_id, "locale": if english { "en" } else { "ko" } }));
        req.viewer = PrivateDataViewer::of_record(&change.owner);
        let minutes = found["values"][0]["minutes"].as_u64().unwrap_or(10);
        let text = report(change, &values, minutes, result, english);
        let drawn = charts(found, &format_iso_utc_to_kst(&now_utc_iso()));
        let (_, _, saved) =
            persist_chat_turn(store, Some(db), &req, &text, "measured", "azure-monitor", "read_only_enforced", None, 0, &[], &[], &None, &[], None, None, drawn, None).await;
        if !saved {
            return Err(String::from("conversation_not_saved"));
        }
    }
    let compared = Compared {
        run_id: change.run_id.clone(),
        session_id: change.session_id.clone(),
        owner: change.owner.clone(),
        resource: change.resource_ref.rsplit('/').next().unwrap_or("").to_string(),
        result: result.to_string(),
        summary_ko: ko.to_string(),
        summary_en: en.to_string(),
        at: now,
    };
    records::save(db, &compared).await
}

/// Looks for changes whose ten minutes are over. With several Consoles one of them does.
pub fn spawn_after_changes(state: AppState) {
    let store: SharedChatStore = Arc::new(RwLock::new(ChatMemoryStore::default()));
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(LOOK_EVERY).await;
            if !state.db.is_configured() || !state.db.mutations_allowed() || !crate::shared_work::is_mine() {
                continue;
            }
            // fdai-ignore: fdai-ql/rust-log-injection reason=line breaks and control characters of the error are escaped
            let failed = |what: &str, reason: &str| eprintln!("[fdai-console] {what}: {}", reason.escape_debug());
            match records::due(&state.db).await {
                Ok(due) => {
                    let (state, store) = (&state, &store);
                    stream::iter(due)
                        .for_each_concurrent(AT_ONCE, |change| async move {
                            if let Err(reason) = compare(state, store, &change).await {
                                failed("a change was not compared", &reason);
                            }
                        })
                        .await;
                }
                Err(reason) => failed("the changes to compare were not read", &reason),
            }
        }
    });
}

#[cfg(test)]
#[path = "after_change_tests.rs"]
mod tests;
