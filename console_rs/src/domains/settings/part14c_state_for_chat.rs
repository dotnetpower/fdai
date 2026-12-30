// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! How well FDAI sees the environment right now, in sentences for the chat: the connection to the
//! subscriptions, the required monitoring and the addresses outside. A part that does not answer is said to
//! be unknown, so a new installation with few records still gets a true picture.

use super::part13_self_observation::{now_ms, outbound_paths_now};
use super::part14_self_health::{scopes, CORE_TIMEOUT};
use super::part14b_self_health_checks::Scope;
use crate::domains::operations::mandatory_readiness_api::{checking_count, console_summary, core_client, fetch_core_readiness, CoreServiceTokens};
use crate::repos::chat::format_iso_utc_to_kst;
use crate::AppState;
use fdai_http_runtime::format_utc_rfc3339;
use serde_json::Value;

/// One sentence in both languages.
type Line = (String, String);

/// What the chat may say about the state of FDAI itself, in the language of the question.
pub(crate) async fn state_for_chat(state: &AppState, auth: Option<&str>, english: bool) -> Vec<String> {
    let monitoring = async {
        let tokens = CoreServiceTokens::from_env();
        let asked = fetch_core_readiness(core_client(&state.operator_url)?, auth, &tokens);
        tokio::time::timeout(CORE_TIMEOUT, asked).await.ok()?.ok()
    };
    let (scopes, monitoring, outside) = tokio::join!(scopes(&state.db), monitoring, outbound_paths_now(state));
    let mut lines = connection(scopes.as_ref(), now_ms() / 1_000);
    lines.extend(required_monitoring(monitoring.as_ref()));
    lines.extend(addresses(&outside));
    lines.into_iter().map(|(ko, en)| if english { en } else { ko }).collect()
}

fn connection(scopes: Option<&(Vec<Scope>, u64)>, now: u64) -> Vec<Line> {
    let same = |ko: &str, en: &str| vec![(ko.to_string(), en.to_string())];
    let Some((scopes, interval)) = scopes else {
        return same(
            "Azure 연결: 구독에서 수집한 기록이 아직 없어 연결 상태를 알 수 없음",
            "Connection to Azure: unknown, because no collection from a subscription is recorded yet",
        );
    };
    if scopes.is_empty() {
        return same("Azure 연결: 관측할 구독을 아직 고르지 않음", "Connection to Azure: no subscription has been chosen yet");
    }
    let at = |secs: u64| format_iso_utc_to_kst(&format_utc_rfc3339(secs));
    let late_after = (interval * 5).max(900);
    let late: Vec<&Scope> = scopes.iter().filter(|s| s.read_at.is_none_or(|read| now.saturating_sub(read) > late_after)).collect();
    let last = scopes.iter().filter_map(|s| s.read_at).max();
    let total = scopes.len();
    if late.is_empty() {
        let last = last.map(at).unwrap_or_default();
        return vec![(
            format!("Azure 연결: 구독 {total}개를 모두 정상으로 수집하고 있음, 마지막 수집 {last}"),
            format!("Connection to Azure: all {total} subscriptions are being collected, last collection {last}"),
        )];
    }
    let mut lines = vec![(
        format!("Azure 연결: 구독 {total}개 중 {}개의 수집이 멈췄거나 늦음", late.len()),
        format!("Connection to Azure: collection has stopped or is late for {} of {total} subscriptions", late.len()),
    )];
    lines.extend(late.iter().take(5).map(|s| match s.read_at {
        Some(read) => (format!("수집이 늦은 구독 {}: 마지막 수집 {}", s.name, at(read)), format!("Late subscription {}: last collection {}", s.name, at(read))),
        None => (format!("구독 {}: 아직 한 번도 수집하지 못함", s.name), format!("Subscription {}: never collected yet", s.name)),
    }));
    lines
}

fn required_monitoring(report: Option<&Value>) -> Vec<Line> {
    let Some(summary) = report.map(console_summary) else {
        return vec![(
            String::from("필수 관제: 관제 서비스가 답하지 않아 지금은 알 수 없음"),
            String::from("Required monitoring: unknown, because the monitoring service does not answer now"),
        )];
    };
    let sum = |key: &str| summary["tiers"].as_array().into_iter().flatten().filter_map(|t| t[key].as_u64()).sum::<u64>();
    let (total, working) = (sum("registered"), sum("working"));
    let checking = report.map_or(0, checking_count);
    let mut lines = if checking > 0 {
        vec![(
            format!("필수 관제: 관제 서비스가 방금 다시 시작해 {total}개 항목 중 {checking}개를 아직 확인하는 중. 고장이 아니며 보통 몇 분 안에 끝남. 지금까지 작동을 확인한 항목 {working}개"),
            format!("Required monitoring: the monitoring service has just started, so {checking} of {total} controls are still being checked. This is no failure and usually takes a few minutes. {working} controls are confirmed to work so far"),
        )]
    } else {
        vec![(
            format!("필수 관제: {total}개 항목 중 {working}개 작동"),
            format!("Required monitoring: {working} of {total} controls work"),
        )]
    };
    // All of them: a reason that is left out reads as if nobody knew it.
    lines.extend(summary["causes"].as_array().into_iter().flatten().map(|cause| {
        let count = cause["controls"].as_array().map_or(0, Vec::len);
        let title = |key: &str| cause[key].as_str().unwrap_or_default().to_string();
        (
            format!("작동하지 않는 필수 관제 {count}개의 이유: {}", title("title_ko")),
            format!("Why {count} required controls do not work: {}", title("title_en")),
        )
    }));
    lines
}

/// Host names stay out, because not everybody who asks may see them.
fn addresses(paths: &Value) -> Vec<Line> {
    let known: Vec<&Value> = paths["items"].as_array().into_iter().flatten().filter(|p| p["state"] != "unknown").collect();
    let failing: Vec<&&Value> = known.iter().filter(|p| p["state"] == "blocked" || p["state"] == "checking").collect();
    if known.is_empty() {
        return Vec::new();
    }
    if failing.is_empty() {
        let all = known.len();
        return vec![(
            format!("외부 연결: 확인한 외부 주소 {all}곳에 모두 연결됨"),
            format!("Connections to the outside: all {all} tested addresses are reached"),
        )];
    }
    let names = |lang: &str| failing.iter().filter_map(|p| p["name"][lang].as_str()).collect::<Vec<_>>().join(", ");
    vec![(
        format!("외부 연결: {}곳에 연결되지 않음 ({})", failing.len(), names("ko")),
        format!("Connections to the outside: {} not reached ({})", failing.len(), names("en")),
    )]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn scope(name: &str, read_at: Option<u64>) -> Scope {
        Scope { name: name.to_string(), read_at }
    }

    #[test]
    fn a_new_installation_says_what_is_not_known_yet() {
        assert!(connection(None, 1_000)[0].0.contains("알 수 없음"));
        assert!(connection(Some(&(Vec::new(), 60)), 1_000)[0].1.contains("no subscription"));
        assert!(required_monitoring(None)[0].0.contains("알 수 없음"));
        assert!(addresses(&json!({ "items": [] })).is_empty());
    }

    #[test]
    fn a_late_subscription_is_named_and_a_fresh_one_is_only_counted() {
        let now = 1_800_000_000;
        let fresh = connection(Some(&(vec![scope("sub-a", Some(now - 60)), scope("sub-b", Some(now - 30))], 60)), now);
        assert_eq!(fresh.len(), 1);
        assert!(fresh[0].0.contains("구독 2개를 모두"), "{}", fresh[0].0);
        let late = connection(Some(&(vec![scope("sub-a", Some(now - 60)), scope("sub-b", None), scope("sub-c", Some(now - 9_000))], 60)), now);
        assert!(late[0].0.contains("3개 중 2개") && late[1].0.contains("sub-b") && late[2].0.contains("sub-c"), "{late:?}");
    }

    #[test]
    fn required_monitoring_is_counted_with_its_reasons() {
        let report = json!({
            "controls": [
                { "control_id": "a", "tier": "core", "operational_state": "active" },
                { "control_id": "b", "tier": "core", "operational_state": "unobserved" },
            ],
            "advisories": [],
        });
        let lines = required_monitoring(Some(&report));
        assert!(lines[0].0.contains("2개 항목 중 1개 작동") && lines[1].0.contains("1개의 이유"), "{lines:?}");

        let mut started = report;
        started["first_check_running"] = json!(true);
        let lines = required_monitoring(Some(&started));
        assert_eq!(lines.len(), 1, "a check that has not run yet is no fault: {lines:?}");
        assert!(lines[0].0.contains("2개 항목 중 1개를 아직 확인하는 중") && lines[0].1.contains("1 of 2 controls are still being checked"), "{lines:?}");
    }

    #[test]
    fn no_reason_is_left_out() {
        let ids = ["a", "b", "c", "d", "e"];
        let report = json!({
            "controls": ids.map(|id| json!({ "control_id": id, "tier": "core", "operational_state": "needs_policy_configuration" })),
            "advisories": ids.map(|id| json!({ "code": format!("missing_{id}"), "category": "allowlist_config", "severity": "warning", "affected_controls": [id] })),
        });
        let lines = required_monitoring(Some(&report));
        assert_eq!(lines.len(), 6, "the count and five reasons: {lines:?}");
    }

    #[test]
    fn a_blocked_address_is_named_without_its_host() {
        let path = |state: &str| json!({ "state": state, "host": "secret.example", "name": { "ko": "AI 모델", "en": "AI model" } });
        let lines = addresses(&json!({ "items": [path("open"), path("blocked"), path("unknown")] }));
        assert_eq!(lines[0].0, "외부 연결: 1곳에 연결되지 않음 (AI 모델)");
        assert!(addresses(&json!({ "items": [path("open")] }))[0].1.contains("all 1"));
    }
}
