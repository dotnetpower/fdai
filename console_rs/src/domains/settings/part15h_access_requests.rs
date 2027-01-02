// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Somebody who may not give a role asks the Owners of this Console for it. The Owners see the request behind
//! the bell, and the person who asked sees there how it ended. A request gives nothing by itself.

use super::*;
use crate::repos::{operations::{access_row, AccessNews}, settings::fetch_kv_prefix_list};

const PREFIX: &str = "settings:access-request:";
const MOST: usize = 200;
/// An unanswered request leaves after this time. The person can ask again.
const KEPT_MS: u64 = 30 * 86_400_000;
/// How long the person who asked sees the answer.
const ANSWER_KEPT_MS: u64 = 7 * 86_400_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Asked {
    key: String,
}

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/settings/access-requests", post(ask))
        .route("/api/v1/settings/access-requests/refuse", post(refuse))
        .route("/api/v1/settings/logs/access/change", get(change_on))
}

#[derive(Deserialize)]
struct ChangeOn {
    scope: String,
    /// When the role was given, in milliseconds of the database. The first request asks for it, because the
    /// clock of a browser can be late.
    since: Option<u64>,
}

const NOW_SQL: &str = "SELECT floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint";

/// The change that a conversation asked for on one resource. A role that was given for it stays until no such
/// change is open any more and one has ended since. A decision about a rollback still needs the role.
fn change_sql(neutral: &str, since: u64) -> String {
    let target = neutral.replace('\'', "''");
    format!(
        "SELECT CASE WHEN state IN ('executing', 'executed', 'drill_observed', 'effect_missing', 'stopped', 'rolling_back') THEN 'running' \
                     WHEN state IN ('planned', 'held', 'queued', 'awaiting_approval') THEN 'waiting' ELSE 'ended' END, \
                state IN ('succeeded', 'unverified') \
         FROM (SELECT value->>'state' AS state, updated_at FROM agent_state WHERE agent = 'Thor' AND starts_with(key, 'run:') \
               AND lower(value->>'resource_ref') = '{target}' AND value->>'correlation_id' LIKE 'chat-%' \
               AND updated_at > now() - interval '2 days') AS run \
         WHERE state IN ('executing', 'executed', 'drill_observed', 'effect_missing', 'stopped', 'rolling_back', 'planned', 'held', 'queued', 'awaiting_approval') \
            OR updated_at > to_timestamp({since} / 1000.0) \
         ORDER BY CASE WHEN state IN ('planned', 'held', 'queued', 'awaiting_approval') THEN 1 \
                     WHEN state IN ('executing', 'executed', 'drill_observed', 'effect_missing', 'stopped', 'rolling_back') THEN 0 ELSE 2 END, updated_at DESC LIMIT 1"
    )
}

async fn change_on(State(state): State<AppState>, Query(asked): Query<ChangeOn>, headers: HeaderMap) -> Response {
    if recorded_person(&headers, Item::Access).await.is_err() {
        return refusal(StatusCode::FORBIDDEN, "owner_needed");
    }
    let Some(neutral) = fdai_contracts::arm_scope::neutral_id(&asked.scope) else {
        return refusal(StatusCode::BAD_REQUEST, "scope_invalid");
    };
    let Some(since) = asked.since else {
        let now = state.db.query_single_readonly(NOW_SQL).await.ok();
        let now = now.and_then(|found| found.rows.first().and_then(|row| crate::db::cell_str(row, 0).parse::<u64>().ok()));
        return now.map_or_else(|| refusal(StatusCode::SERVICE_UNAVAILABLE, "change_not_read"), |since| settings_json_response(StatusCode::OK, json!({ "state": "none", "since": since })));
    };
    // fdai-ignore: fdai-ql/rust-csrf-missing-or-weak reason=this GET only reads the state of a change
    match state.db.query_single_readonly(&change_sql(&neutral, since)).await {
        Ok(found) => {
            let row = found.rows.first();
            let state = row.map_or_else(|| String::from("none"), |row| crate::db::cell_str(row, 0));
            settings_json_response(StatusCode::OK, json!({ "state": state, "made": row.is_some_and(|row| ["t", "true"].contains(&crate::db::cell_str(row, 1).as_str())) }))
        }
        Err(_) => refusal(StatusCode::SERVICE_UNAVAILABLE, "change_not_read"),
    }
}

async fn all(state: &AppState) -> Vec<Value> {
    if !state.db.is_configured() {
        return Vec::new();
    }
    let rows = fetch_kv_prefix_list(&state.db, PREFIX, MOST).await.unwrap_or_default();
    rows.into_iter().map(|(_, value, _)| value).collect()
}

fn is_open(request: &Value, now: u64) -> bool {
    request["state"] == "open" && request["at_ms"].as_u64().unwrap_or(0) + KEPT_MS > now
}

/// Who asked for which row of the plan.
pub(super) async fn open_by_key(state: &AppState) -> Value {
    let now = now_ms();
    let open = all(state).await.into_iter().filter(|one| is_open(one, now));
    Value::Object(open.filter_map(|one| Some((one["key"].as_str()?.to_string(), json!({ "by_name": one["by_name"], "at_ms": one["at_ms"] })))).collect())
}

async fn save(state: &AppState, request: &Value, person: &MutationActor) -> bool {
    let key = request["key"].as_str().unwrap_or_default();
    let kind = format!("settings.access_request.{}", request["state"].as_str().unwrap_or_default());
    // fdai-ignore: fdai-ql/rust-csrf-missing-or-weak reason=requests of another origin were refused before, and the person must send a verified token
    state.db.execute_audited_kv_mutation(&format!("{PREFIX}{key}"), &request.to_string(), &person.id, &kind, &format!("{key}-{}", now_ms())).await.is_ok()
}

async fn ask(State(state): State<AppState>, headers: HeaderMap, Json(asked): Json<Asked>) -> Response {
    if validate_same_origin_mutation(&headers).is_err() {
        return refusal(StatusCode::FORBIDDEN, "cross_origin_forbidden");
    }
    if !state.db.settings_mutations_allowed() {
        return refusal(StatusCode::SERVICE_UNAVAILABLE, "writes_disabled");
    }
    // A Reader may ask. Only the person has to be known.
    let person = match verify_mutation_actor(&headers, true, MutationAuthPolicy::recorded_person()).await {
        Ok(person) => person,
        Err((status, code)) => return refusal(status, code),
    };
    let Some(reader) = crate::domains::inbox::reader(&state, &headers).await else {
        return refusal(StatusCode::UNAUTHORIZED, "sign_in_required");
    };
    let Ok(plan) = access_plan(&state).await else {
        return refusal(StatusCode::SERVICE_UNAVAILABLE, "access_not_read");
    };
    // The record says what the plan holds, not what the page claims.
    let Some(row) = plan.grants.iter().find(|row| row["key"] == asked.key.as_str() && row["blocked"] != true) else {
        return refusal(StatusCode::NOT_FOUND, "permission_not_missing");
    };
    let now = now_ms();
    if all(&state).await.iter().any(|one| one["key"] == row["key"] && is_open(one, now)) {
        return settings_json_response(StatusCode::OK, json!({ "requested": true, "already": true }));
    }
    let mut request = json!({ "state": "open", "at_ms": now, "by": reader, "by_name": person.name });
    for field in ["key", "role", "name", "scope", "place", "effect"] {
        request[field] = row[field].clone();
    }
    if !save(&state, &request, &person).await {
        return refusal(StatusCode::SERVICE_UNAVAILABLE, "request_not_saved");
    }
    settings_json_response(StatusCode::OK, json!({ "requested": true, "already": false }))
}

async fn refuse(State(state): State<AppState>, headers: HeaderMap, Json(asked): Json<Asked>) -> Response {
    let person = match person_for_change(&state, &headers, Item::Access).await {
        Ok(person) => person,
        Err(response) => return response,
    };
    settle(&state, &[asked.key.as_str()], "refused", &person).await;
    settings_json_response(StatusCode::OK, json!({ "refused": true }))
}

/// Ends the open requests for these permissions. A failure leaves them open, and the Owner can end them later.
pub(super) async fn settle(state: &AppState, keys: &[&str], how: &str, person: &MutationActor) {
    let now = now_ms();
    for mut one in all(state).await.into_iter().filter(|one| is_open(one, now) && one["key"].as_str().is_some_and(|key| keys.contains(&key))) {
        one["state"] = json!(how);
        one["ended_ms"] = json!(now);
        one["ended_by"] = json!(person.name);
        if !save(state, &one, person).await {
            eprintln!("access requests: the end of a request was not saved");
        }
    }
}

/// The lines behind the bell: open requests and roles whose time is over for an Owner, and the answer for the
/// person who asked.
pub(crate) async fn access_rows(state: &AppState, headers: &HeaderMap, reader: &str) -> Vec<crate::repos::operations::InboxRow> {
    let (requests, last) = tokio::join!(all(state), last_record(state, Item::Access));
    let now = now_ms();
    let mut rows: Vec<_> = requests.iter().filter_map(|one| answer_of(one, reader, now)).collect();
    let open: Vec<&Value> = requests.iter().filter(|one| is_open(one, now)).collect();
    let steps = last.unwrap_or_default()["steps"].as_object().cloned().unwrap_or_default();
    let has_ended = steps.values().any(|step| step["reminds"] == true && step["state"] == "granted" && step["until_ms"].as_u64().is_some_and(|until| until <= now));
    // The comparison with Azure takes time, so it is made only when there is something to tell.
    if (open.is_empty() && !has_ended) || !state.db.settings_mutations_allowed() || recorded_person(headers, Item::Access).await.is_err() {
        return rows;
    }
    let Ok(plan) = access_plan(state).await else { return rows };
    for one in open {
        // A role that somebody gave with a command is no longer in the plan.
        if plan.grants.iter().any(|row| row["key"] == one["key"]) {
            let who = one["by_name"].as_str().unwrap_or_default();
            rows.push(access_row(AccessNews {
                key: one["key"].as_str().unwrap_or_default(),
                at_ms: one["at_ms"].as_u64().unwrap_or(0),
                waits: true,
                title: (format!("권한 요청: {}", text(one, "role")), format!("Permission requested: {}", text(one, "role"))),
                body: (
                    format!("{}{}", if who.is_empty() { String::new() } else { format!("{who} 님 · ") }, one["place"]["ko"].as_str().unwrap_or_default()),
                    format!("{}{}", if who.is_empty() { String::new() } else { format!("{who} · ") }, one["place"]["en"].as_str().unwrap_or_default()),
                ),
                href: format!("/settings/iam?tab=identities&right={}", text(one, "key")),
            }));
        }
    }
    for row in plan.revokes.iter().filter(|row| row["reason"] == "over") {
        rows.push(access_row(AccessNews {
            key: text(row, "key"),
            at_ms: steps.values().filter(|s| s["role"] == row["role"] && s["scope"] == row["scope"]).filter_map(|s| s["until_ms"].as_u64()).max().unwrap_or(now),
            waits: true,
            title: (format!("기간이 끝난 권한 회수: {}", text(row, "role")), format!("Time is over, take back: {}", text(row, "role"))),
            body: (format!("{} · {}", row["place"]["ko"].as_str().unwrap_or_default(), text(row, "name")), format!("{} · {}", row["place"]["en"].as_str().unwrap_or_default(), text(row, "name"))),
            href: format!("/settings/iam?tab=identities&right={}", text(row, "key")),
        }));
    }
    rows
}

fn text<'a>(row: &'a Value, key: &str) -> &'a str {
    row[key].as_str().unwrap_or_default()
}

fn answer_of(one: &Value, reader: &str, now: u64) -> Option<crate::repos::operations::InboxRow> {
    let ended = one["ended_ms"].as_u64().filter(|at| at + ANSWER_KEPT_MS > now)?;
    if text(one, "by") != reader {
        return None;
    }
    let role = text(one, "role");
    let place = |language: &str| one["place"][language].as_str().unwrap_or_default();
    let (title, body) = if one["state"] == "given" {
        (
            (format!("요청한 권한을 받았습니다: {role}"), format!("The permission you asked for was given: {role}")),
            (format!("{} · 몇 분 뒤 같은 질문을 다시 해 보세요.", place("ko")), format!("{} · Ask the same question again in some minutes.", place("en"))),
        )
    } else {
        (
            (format!("권한 요청이 거절되었습니다: {role}"), format!("The request for a permission was declined: {role}")),
            (format!("{} · 자세한 것은 콘솔 소유자에게 물어보세요.", place("ko")), format!("{} · Ask an Owner of this Console for the reason.", place("en"))),
        )
    };
    Some(access_row(AccessNews { key: text(one, "key"), at_ms: ended, waits: false, title, body, href: String::from("/chat") }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_person_who_asked_sees_the_answer() {
        let one = json!({ "key": "k", "state": "given", "by": "person-a", "role": "Reader", "ended_ms": 1_000, "place": { "ko": "구독 운영", "en": "Subscription ops" } });
        assert!(answer_of(&one, "person-a", 2_000).is_some());
        assert!(answer_of(&one, "person-b", 2_000).is_none());
        assert!(answer_of(&one, "person-a", 1_000 + ANSWER_KEPT_MS).is_none());
        assert!(answer_of(&json!({ "state": "open", "by": "person-a", "at_ms": 1 }), "person-a", 2).is_none());
    }

    #[test]
    fn a_request_without_an_answer_ends_after_a_month() {
        let one = json!({ "state": "open", "at_ms": 1_000 });
        assert!(is_open(&one, 2_000) && !is_open(&one, 1_000 + KEPT_MS));
        assert!(!is_open(&json!({ "state": "refused", "at_ms": 1_000 }), 2_000));
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_role_for_one_change_stays_until_that_change_has_ended() {
        let graph = crate::repos::test_graph::TestGraph::create("change_on", &[], &[]).await;
        graph.run("CREATE TABLE agent_state (agent text, key text, value jsonb, updated_at timestamptz)").await;
        let seen = async |runs: &[(&str, &str, &str, u32)]| {
            graph.run("DELETE FROM agent_state").await;
            for (i, (target, from, state, minutes)) in runs.iter().enumerate() {
                let value = json!({ "resource_ref": target, "correlation_id": from, "state": state });
                graph.run(&format!("INSERT INTO agent_state VALUES ('Thor', 'run:{i}', '{value}'::jsonb, now() - interval '{minutes} minutes')")).await;
            }
            let found = graph.db.query_single_readonly(&change_sql("scope-1/vm", now_ms() - 30 * 60_000)).await.unwrap();
            found.rows.first().map(|row| (crate::db::cell_str(row, 0), crate::db::cell_str(row, 1).starts_with('t')))
        };
        let is = |state: &str, made: bool| Some((state.to_string(), made));
        assert_eq!(seen(&[("scope-1/vm", "chat-1", "succeeded", 40), ("scope-1/other", "chat-1", "succeeded", 1), ("scope-1/vm", "finding:1", "recorded", 1)]).await, None);
        assert_eq!(seen(&[("scope-1/vm", "chat-1", "awaiting_approval", 50), ("scope-1/vm", "chat-2", "succeeded", 1)]).await, is("waiting", false));
        assert_eq!(seen(&[("scope-1/vm", "chat-1", "awaiting_approval", 1), ("scope-1/vm", "chat-2", "stopped", 1)]).await, is("running", false));
        assert_eq!(seen(&[("scope-1/VM", "chat-1", "succeeded", 1)]).await, is("ended", true));
        assert_eq!(seen(&[("scope-1/vm", "chat-1", "rolled_back", 1)]).await, is("ended", false));
        // A try that was refused just before the role came does not count as the end of the change.
        let now = graph.db.query_single_readonly(NOW_SQL).await.unwrap();
        let now: u64 = crate::db::cell_str(&now.rows[0], 0).parse().unwrap();
        assert!(graph.db.query_single_readonly(&change_sql("scope-1/vm", now)).await.unwrap().rows.is_empty());
    }
}
