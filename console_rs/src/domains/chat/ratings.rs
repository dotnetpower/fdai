// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! `GET /api/v1/chat/ratings`: in which kinds of questions the answers of the chat fell short.
//!
//! It reads the votes and the question records that exist already and stores nothing. An Owner sees totals by
//! kind. No question, no person, no conversation and no time of a single vote leaves this module, and nothing
//! in FDAI changes because of a vote.

use super::planned_evidence::{source_label, source_label_en};
use super::*;

const DAYS: u32 = 30;
/// An answer that takes longer counts as slow when nothing else explains a bad vote.
const SLOW_MS: u32 = 15_000;

/// A question about an order, a report or a note has its own kind. Any other belongs to the records that it
/// read first. The open screen is read beside them, so it counts only when it was the only one.
/// "No record" means that the other records were read and every one of them was empty.
fn sql() -> String {
    format!(
        "WITH q AS (\
           SELECT substr(key, 15) id, value v, \
             (SELECT array_agg(r->>'source' ORDER BY at) FROM jsonb_array_elements(CASE jsonb_typeof(value->'read') WHEN 'array' THEN value->'read' ELSE '[]' END) \
               WITH ORDINALITY read(r, at)) sources, \
             (SELECT bool_and(r->>'total' = '0') FROM jsonb_array_elements(CASE jsonb_typeof(value->'read') WHEN 'array' THEN value->'read' ELSE '[]' END) r \
               WHERE r->>'source' <> 'screen') empty \
           FROM state_kv WHERE key LIKE 'chat:question:%' AND updated_at > now() - interval '{DAYS} days'), \
         votes AS (\
           SELECT value->>'request_id' id, count(*) FILTER (WHERE value->>'vote' = 'up') up, count(*) FILTER (WHERE value->>'vote' = 'down') down \
           FROM state_kv WHERE key LIKE 'chat:feedback:%' GROUP BY 1), \
         one AS (\
           SELECT CASE WHEN COALESCE(v->>'intent', 'answer') NOT IN ('answer', 'chat') THEN 'do:' || (v->>'intent') \
               WHEN 'status' = ANY(sources) THEN 'status' \
               ELSE COALESCE((array_remove(sources, 'screen'))[1], sources[1], 'none') END kind, \
             COALESCE(up, 0) up, COALESCE(down, 0) down, v->>'answered' = 'false' failed, COALESCE(empty, false) empty, \
             v->'measured'->>'replaced_by_records' = 'true' replaced, COALESCE((v->>'elapsed_ms')::numeric, 0) > {SLOW_MS} slow \
           FROM q LEFT JOIN votes USING (id)), \
         judged AS (\
           SELECT *, CASE WHEN failed THEN 'failed' WHEN down = 0 THEN '' WHEN kind LIKE 'do:%' THEN 'other' WHEN empty THEN 'no_record' \
             WHEN replaced THEN 'replaced' WHEN slow THEN 'slow' ELSE 'other' END cause FROM one) \
         SELECT kind, count(*), sum(up), sum(down), count(*) FILTER (WHERE cause <> ''), \
           count(*) FILTER (WHERE cause = 'failed'), count(*) FILTER (WHERE cause = 'no_record'), \
           count(*) FILTER (WHERE cause = 'replaced'), count(*) FILTER (WHERE cause = 'slow'), count(*) FILTER (WHERE cause = 'other') \
         FROM judged GROUP BY 1 ORDER BY 5 DESC, 4 DESC, 2 DESC, 1 LIMIT 60"
    )
}

/// Name of a kind in Korean and English.
fn name_of(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "do:change_resource" => ("변경 요청", "Change requests"),
        "do:open_incident" => ("인시던트 만들기", "Opening an incident"),
        "do:send_report" => ("보고서 보내기", "Sending a report"),
        "do:schedule_check" => ("점검 예약", "Scheduling a check"),
        "do:remember" | "do:forget" => ("운영 메모 저장과 삭제", "Saving and deleting notes"),
        "do:support_request" => ("Azure 지원 요청", "Azure support requests"),
        kind if kind.starts_with("do:") => ("그 밖의 요청", "Other requests"),
        "none" => ("기록이 필요 없는 질문", "Questions without records"),
        source => (source_label(source), source_label_en(source)),
    }
}

async fn totals(db: &crate::db::DbHandle) -> Option<Value> {
    let table = db.query_single_readonly(&sql()).await.ok()?;
    let mut kinds: Vec<Value> = Vec::new();
    for row in &table.rows {
        let kind = crate::db::cell_str(row, 0);
        let number = |i: usize| crate::db::cell_i64(row, i).unwrap_or(0);
        let (ko, en) = name_of(&kind);
        kinds.push(json!({
            "kind": kind, "name": { "ko": ko, "en": en },
            "questions": number(1), "helpful": number(2), "needs_improvement": number(3), "fell_short": number(4),
            "causes": { "failed": number(5), "no_record": number(6), "replaced": number(7), "slow": number(8), "other": number(9) },
        }));
    }
    let sum = |key: &str| kinds.iter().filter_map(|k| k.get(key).and_then(Value::as_i64)).sum::<i64>();
    let all = json!({ "questions": sum("questions"), "helpful": sum("helpful"), "needs_improvement": sum("needs_improvement"), "fell_short": sum("fell_short") });
    Some(json!({ "days": DAYS, "total": all, "kinds": kinds }))
}

pub(super) async fn api_chat_ratings(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let configured = state.db.is_configured();
    let owner = crate::mutation_auth::MutationAuthPolicy { require_credential_when_offline: true, ..crate::mutation_auth::MutationAuthPolicy::owner_write() };
    if let Err((status, error)) = crate::mutation_auth::verify_mutation_actor(&headers, configured, owner).await {
        return secure_json_response(status, json!({ "error": error }));
    }
    match totals(&state.db).await {
        Some(found) => secure_json_response(StatusCode::OK, found),
        None => secure_json_response(StatusCode::SERVICE_UNAVAILABLE, json!({ "error": "ratings_read_failed" })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn votes_become_totals_by_kind_without_a_question_or_a_person() {
        let graph = crate::repos::test_graph::TestGraph::create("chat_ratings", &[], &[]).await;
        let question = |id: &str, intent: &str, read: &str, answered: bool, extra: &str| {
            format!(
                "('chat:question:{id}', '{{\"question\": \"secret words\", \"asked_by\": \"person-a\", \"session_id\": \"s\", \"request_id\": \"{id}\", \
                 \"intent\": {intent}, \"read\": {read}, \"answered\": {answered}, \"elapsed_ms\": 900{extra}}}'::jsonb, now())"
            )
        };
        let vote = |id: &str, by: &str, vote: &str| format!("('chat:feedback:{id}:{by}', '{{\"request_id\": \"{id}\", \"vote\": \"{vote}\", \"voted_by\": \"{by}\"}}'::jsonb, now())");
        let rows = [
            question("a", "\"answer\"", r#"[{"source": "screen", "total": 1}, {"source": "cost", "total": 0}]"#, true, ""),
            question("b", "\"answer\"", r#"[{"source": "cost", "total": 4}]"#, true, r#", "measured": {"replaced_by_records": true}"#),
            question("c", "\"answer\"", r#"[{"source": "resource", "total": 4}, {"source": "status"}]"#, true, ""),
            question("d", "\"change_resource\"", "[]", true, ""),
            question("e", "null", "null", false, ""),
            question("f", "\"answer\"", r#"[{"source": "status"}]"#, true, ""),
            vote("a", "person-a", "down"),
            vote("a", "person-b", "down"),
            vote("b", "person-a", "down"),
            vote("c", "person-a", "up"),
            vote("d", "person-a", "none"),
            vote("f", "person-a", "down"),
        ];
        graph
            .run(&format!(
                "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); INSERT INTO state_kv VALUES {}; \
                 INSERT INTO state_kv VALUES ('chat:question:old', '{{\"intent\": \"answer\", \"answered\": false}}', now() - interval '40 days')",
                rows.join(", ")
            ))
            .await;
        let found = totals(&graph.db).await.expect("read");
        graph.remove().await;
        let of = |kind: &str| found["kinds"].as_array().and_then(|all| all.iter().find(|k| k["kind"] == kind)).cloned().unwrap_or_default();
        assert_eq!(found["total"], json!({ "questions": 6, "helpful": 1, "needs_improvement": 4, "fell_short": 4 }));
        assert_eq!(found["kinds"][0]["kind"], "cost", "the weakest kind comes first");
        assert_eq!((&of("cost")["questions"], &of("cost")["needs_improvement"], &of("cost")["fell_short"]), (&json!(2), &json!(3), &json!(2)));
        assert_eq!(of("cost")["causes"], json!({ "failed": 0, "no_record": 1, "replaced": 1, "slow": 0, "other": 0 }));
        assert_eq!(of("status")["helpful"], 1);
        assert_eq!(of("status")["causes"]["other"], 1, "a record without a count is not an empty one");
        assert_eq!(of("do:change_resource")["fell_short"], 0);
        assert_eq!(of("none")["causes"]["failed"], 1);
        let text = found.to_string();
        assert!(!text.contains("secret") && !text.contains("person-") && !text.contains("session"), "{text}");
    }
}
