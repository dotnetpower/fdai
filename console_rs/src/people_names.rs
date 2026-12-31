// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Puts the names of people next to the account IDs in an answer.
//!
//! A record keeps only the account ID of the person who acted. The names come from the access
//! records and the rule changes of this console, and from the sign-in of the person who is asking.

use std::collections::{BTreeSet, HashMap};

use axum::{
    body::{to_bytes, Body},
    extract::{Request, State},
    http::{header, HeaderMap, Method, Response},
    middleware::Next,
};
use fdai_adapter_postgres::pg_quote_literal;
use fdai_http_runtime::rule_switch::RULE_CHANGE_KEY_PREFIX;
use serde_json::{Map, Value};

use crate::{db::DbHandle, AppState};

/// Fields that can name the person behind a record. The name goes to `<field>_name`.
const PERSON_FIELDS: &[&str] = &[
    "acknowledged_by",
    "actor",
    "actor_id",
    "actor_oid",
    "approved_by",
    "approver",
    "approver_oid",
    "by",
    "changed_by",
    "created_by",
    "decided_by",
    "ended_by",
    "muted_by",
    "raw_actor",
    "requested_by",
    "revoked_by",
    "submitter_oid",
    "updated_by",
];
/// The answers that show who acted, asked or decided.
const ANSWERS: &[&str] = &[
    "/api/v1/agents/controls",
    "/api/v1/agents/controls/python-tasks",
    "/api/v1/agents/handover",
    "/api/v1/changes/calendar",
    "/api/v1/changes/requests",
    "/api/v1/changes/unauthorized",
    "/api/v1/evidence/audit",
    "/api/v1/evidence/person-actions",
    "/api/v1/evidence/rca",
    "/api/v1/evidence/trace",
    "/api/v1/governance/documents",
    "/api/v1/governance/exemptions",
    "/api/v1/governance/promotion-gates",
    "/api/v1/governance/rules/changes",
    "/api/v1/labs/assurance-twin",
    "/api/v1/operations/alert-mutes",
    "/api/v1/operations/alert-quality",
    "/api/v1/operations/alerts/urgent",
    "/api/v1/operations/change-history",
    "/api/v1/operations/hil-queue",
    "/api/v1/operations/incidents",
    "/api/v1/operations/live/item",
    "/api/v1/operations/observability-closed-loop",
    "/api/v1/operations/other-installations",
    "/api/v1/operations/processes",
    "/api/v1/operations/security",
    "/api/v1/settings/runtime",
];
/// Every answer below this path can show who scanned, asked or approved.
const CODE_SECURITY: &str = "/api/v1/operations/code-security/";
/// The sign-in with the Azure CLI on a local console is recorded with this in front of the account.
const LOCAL_SIGN_IN: &str = "local-azure-cli:";
const MAX_PEOPLE: usize = 200;
const MAX_BODY_BYTES: usize = 32 * 1024 * 1024;

/// Whether this names an account of the directory and not an agent or a service of FDAI.
pub(crate) fn is_account(raw: &str) -> bool {
    let raw = raw.trim();
    crate::account_profile::is_uuid(raw)
        || raw.split_once('@').is_some_and(|(user, domain)| {
            !user.is_empty()
                && domain.contains('.')
                && !raw.contains(|c: char| c.is_whitespace() || c == '/' || c == ':')
        })
}

/// The account behind the value of a person field, as names are looked up.
pub(crate) fn account_of(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let account = raw.strip_prefix(LOCAL_SIGN_IN).unwrap_or(raw);
    is_account(account).then(|| account.to_ascii_lowercase())
}

fn shows_people(path: &str) -> bool {
    ANSWERS.contains(&path) || path.starts_with(CODE_SECURITY)
}

/// Adds the names to a JSON answer that holds account IDs.
pub(crate) async fn add_people_names(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response<Body> {
    if req.method() != Method::GET || !shows_people(req.uri().path()) {
        return next.run(req).await;
    }
    let headers = req.headers().clone();
    let resp = next.run(req).await;
    let is_json = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/json"));
    if !is_json || !resp.status().is_success() {
        return resp;
    }
    let (mut parts, body) = resp.into_parts();
    let Ok(bytes) = to_bytes(body, MAX_BODY_BYTES).await else {
        let mut failed = Response::new(Body::empty());
        *failed.status_mut() = axum::http::StatusCode::INTERNAL_SERVER_ERROR;
        return failed;
    };
    let named = match serde_json::from_slice::<Value>(&bytes) {
        Ok(mut payload) => {
            let changed = name_people(&state, &headers, &mut payload).await;
            changed.then(|| serde_json::to_vec(&payload).ok()).flatten()
        }
        Err(_) => None,
    };
    match named {
        Some(body) => {
            parts.headers.remove(header::CONTENT_LENGTH);
            Response::from_parts(parts, Body::from(body))
        }
        None => Response::from_parts(parts, Body::from(bytes)),
    }
}

/// The name behind one account ID, or nothing when no record and no sign-in tells it.
pub(crate) async fn person_name(state: &AppState, headers: &HeaderMap, raw: &str) -> String {
    let Some(id) = account_of(raw) else { return String::new() };
    let viewer = crate::access_gate::signed_in_person(state, headers).await;
    match viewer.name_for(&id) {
        "" => recorded_names(&state.db, &BTreeSet::from([id.clone()])).await.remove(&id).unwrap_or_default(),
        own => own.to_string(),
    }
}

async fn name_people(state: &AppState, headers: &HeaderMap, payload: &mut Value) -> bool {
    let mut ids = BTreeSet::new();
    collect(payload, &mut ids);
    if ids.is_empty() {
        return false;
    }
    let mut names = recorded_names(&state.db, &ids).await;
    let viewer = crate::access_gate::signed_in_person(state, headers).await;
    for id in &ids {
        let own = viewer.name_for(id);
        if !own.is_empty() {
            names.insert(id.clone(), own.to_string());
        }
    }
    if names.is_empty() {
        return false;
    }
    write_names(payload, &names);
    true
}

fn collect(value: &Value, ids: &mut BTreeSet<String>) {
    match value {
        Value::Array(items) => items.iter().for_each(|item| collect(item, ids)),
        Value::Object(obj) => {
            for (key, item) in obj {
                let person = item.as_str().filter(|_| PERSON_FIELDS.contains(&key.as_str()));
                match person.and_then(account_of) {
                    Some(id) => {
                        if ids.len() < MAX_PEOPLE {
                            ids.insert(id);
                        }
                    }
                    None => collect(item, ids),
                }
            }
        }
        _ => {}
    }
}

fn write_names(value: &mut Value, names: &HashMap<String, String>) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(|item| write_names(item, names)),
        Value::Object(obj) => {
            obj.values_mut().for_each(|item| write_names(item, names));
            for field in PERSON_FIELDS {
                let found = obj
                    .get(*field)
                    .and_then(Value::as_str)
                    .and_then(account_of)
                    .and_then(|id| names.get(&id))
                    .cloned();
                if let Some(name) = found {
                    if matches!(*field, "actor" | "raw_actor") {
                        relabel(obj, &name);
                    }
                    obj.insert(format!("{field}_name"), Value::String(name));
                }
            }
        }
        _ => {}
    }
}

/// The audit history and the trace carry a ready label of the actor, and use it in a sentence.
fn relabel(obj: &mut Map<String, Value>, name: &str) {
    let Some(old) = obj.get("actor_label").and_then(Value::as_str).map(String::from) else {
        return;
    };
    if let Some(rest) = obj
        .get("human_summary")
        .and_then(Value::as_str)
        .and_then(|summary| summary.strip_prefix(old.as_str()))
    {
        let summary = format!("{name}{rest}");
        obj.insert(String::from("human_summary"), Value::String(summary));
    }
    obj.insert(String::from("actor_label"), Value::String(name.to_string()));
}

/// Every account that a record names, with its name and its mail address.
const RECORDED: &str = "(VALUES \
    (value->>'subject_id', value->>'display_name', ''), \
    (value->>'requester_subject_id', value->>'requester_name', value->>'requester_username'), \
    (value->>'requester_username', value->>'requester_name', ''), \
    (value->>'target_subject_id', value->>'target_name', value->>'target_username'), \
    (value->>'target_username', value->>'target_name', ''), \
    (value->>'actor_subject_id', value->>'actor_name', ''), \
    (value->>'assigned_by', value->>'assigned_by_name', ''), \
    (value->>'actor_id', value->>'actor_name', '')) AS p(id, name, mail)";

/// The accounts whose recorded or signed-in name holds this text.
pub(crate) async fn accounts_named(state: &AppState, headers: &HeaderMap, text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let viewer = crate::access_gate::signed_in_person(state, headers).await;
    let holds = |name: &str| name.to_lowercase().contains(&text.to_lowercase());
    if holds(&viewer.display_name) || holds(&viewer.username) {
        found.extend([viewer.subject_id, viewer.username]);
    }
    let sql = format!(
        "SELECT DISTINCT lower(p.id) FROM state_kv CROSS JOIN LATERAL {RECORDED} \
         WHERE (starts_with(key, 'settings:iam:') OR starts_with(key, {})) AND COALESCE(p.id, '') <> '' \
           AND concat_ws(' ', p.name, p.mail) ILIKE {} LIMIT {MAX_PEOPLE}",
        pg_quote_literal(RULE_CHANGE_KEY_PREFIX),
        crate::db::quote_like_contains(text)
    );
    if let Ok(read) = state.db.query_single_readonly(&sql).await {
        found.extend(read.rows.iter().filter_map(|row| row.first()?.clone()));
    }
    // The Azure CLI sign-in is recorded with a mark in front of the account.
    let local: Vec<String> = found.iter().map(|id| format!("{LOCAL_SIGN_IN}{id}")).collect();
    found.extend(local);
    found.retain(|id| !id.is_empty() && id != LOCAL_SIGN_IN);
    found
}

/// The newest name that a record of this console holds for each account.
pub(crate) async fn recorded_names(db: &DbHandle, ids: &BTreeSet<String>) -> HashMap<String, String> {
    if !db.is_configured() {
        return HashMap::new();
    }
    let wanted: Vec<String> = ids.iter().map(|id| pg_quote_literal(id)).collect();
    let sql = format!(
        "SELECT DISTINCT ON (lower(p.id)) lower(p.id), COALESCE(NULLIF(p.name, ''), p.mail) \
         FROM state_kv CROSS JOIN LATERAL {RECORDED} \
         WHERE (starts_with(key, 'settings:iam:') OR starts_with(key, {})) \
           AND lower(p.id) IN ({}) AND lower(COALESCE(p.name, '')) <> lower(p.id) \
           AND COALESCE(NULLIF(p.name, ''), p.mail, '') <> '' \
         ORDER BY lower(p.id), (COALESCE(p.name, '') = ''), updated_at DESC",
        pg_quote_literal(RULE_CHANGE_KEY_PREFIX),
        wanted.join(", ")
    );
    match db.query_single_readonly(&sql).await {
        Ok(found) => found
            .rows
            .iter()
            .filter_map(|row| Some((row.first()?.clone()?, row.get(1)?.clone()?)))
            .collect(),
        Err(_) => HashMap::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const ID: &str = "11111111-2222-3333-4444-555555555555";

    #[test]
    fn only_directory_accounts_count_as_people() {
        for person in [ID, "var.kim@example.com", " thor@example.com "] {
            assert!(is_account(person), "{person}");
        }
        for other in ["Var", "system:control-loop", "local-console-operator", "", "a@b", "x@y.z/w"] {
            assert!(!is_account(other), "{other}");
        }
    }

    #[test]
    fn the_code_security_answers_get_the_names_of_people() {
        for path in ["/api/v1/operations/security", "/api/v1/operations/code-security/policy"] {
            assert!(shows_people(path), "{path}");
        }
        assert!(!shows_people("/api/v1/operations/code-securityx"));
        let mut payload = json!({"runs": [{"actor_oid": ID}, {"actor_oid": "scheduler"}], "policy": {"updated_by": ID}});
        write_names(&mut payload, &HashMap::from([(ID.to_string(), "김운영".to_string())]));
        assert_eq!(payload["runs"][0]["actor_oid_name"], "김운영");
        assert!(payload["runs"][1].get("actor_oid_name").is_none());
        assert_eq!(payload["policy"]["updated_by_name"], "김운영");
    }

    #[test]
    fn names_go_next_to_the_ids_and_into_the_ready_labels() {
        let mut payload = json!({
            "items": [
                {"actor": ID.to_ascii_uppercase(), "actor_label": "담당자", "human_summary": "담당자 · 승인",
                 "entry": {"approver": ID, "requested_by": "Thor"}},
                {"actor": "Var", "actor_label": "Var", "human_summary": "Var · 승인"}
            ],
            "summary": {"actors": [{"actor": ID, "actor_label": "담당자"}]}
        });
        let mut ids = BTreeSet::new();
        collect(&payload, &mut ids);
        assert_eq!(ids, BTreeSet::from([ID.to_string()]));
        write_names(&mut payload, &HashMap::from([(ID.to_string(), "김운영".to_string())]));
        let first = &payload["items"][0];
        assert_eq!(first["actor_name"], "김운영");
        assert_eq!(first["actor_label"], "김운영");
        assert_eq!(first["human_summary"], "김운영 · 승인");
        assert_eq!(first["entry"]["approver_name"], "김운영");
        assert!(first["entry"].get("requested_by_name").is_none());
        assert_eq!(payload["items"][1]["actor_label"], "Var");
        assert!(payload["items"][1].get("actor_name").is_none());
        assert_eq!(payload["summary"]["actors"][0]["actor_label"], "김운영");
    }

    #[test]
    fn a_change_an_alert_and_a_local_sign_in_get_names_too() {
        for path in ["/api/v1/changes/requests", "/api/v1/operations/incidents", "/api/v1/agents/controls"] {
            assert!(shows_people(path), "{path}");
        }
        let mail = "kim@example.com";
        let mut payload = json!({
            "alerts": {"by": mail}, "acknowledged_by": format!("local-azure-cli:{mail}"),
            "changed_by": "System", "created_by": ID, "by": {"actor": ID}
        });
        let mut ids = BTreeSet::new();
        collect(&payload, &mut ids);
        assert_eq!(ids, BTreeSet::from([ID.to_string(), mail.to_string()]));
        write_names(&mut payload, &HashMap::from([(mail.to_string(), "김운영".to_string())]));
        assert_eq!(payload["alerts"]["by_name"], "김운영");
        assert_eq!(payload["acknowledged_by_name"], "김운영");
        for field in ["changed_by_name", "created_by_name", "by_name"] {
            assert!(payload.get(field).is_none(), "{field}");
        }
    }

    #[tokio::test]
    #[ignore = "needs a disposable PostgreSQL server (FDAI_VALIDATION_DATABASE_URL)"]
    async fn the_newest_recorded_name_is_used_and_an_id_is_never_a_name() {
        let graph = crate::repos::test_graph::TestGraph::create("people_names", &[], &[]).await;
        let other = "99999999-2222-3333-4444-555555555555";
        let unknown = "88888888-2222-3333-4444-555555555555";
        graph
            .run(&format!(
                "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz); \
                 INSERT INTO state_kv VALUES \
                 ('settings:iam:request:1', '{{\"requester_subject_id\":\"{ID}\",\"requester_name\":\"옛 이름\"}}', now() - interval '1 day'), \
                 ('settings:iam:decision:1', '{{\"actor_subject_id\":\"{ID}\",\"actor_name\":\"김운영\"}}', now()), \
                 ('settings:iam:user:{unknown}', '{{\"subject_id\":\"{unknown}\",\"display_name\":\"{unknown}\"}}', now()), \
                 ('other:1', '{{\"actor_id\":\"{unknown}\",\"actor_name\":\"다른 기록\"}}', now()), \
                 ('settings:iam:request:2', '{{\"requester_subject_id\":\"{other}\",\"requester_username\":\"lee@example.com\"}}', now())"
            ))
            .await;
        let ids = [ID, other, unknown].map(String::from).into();
        let names = recorded_names(&graph.db, &ids).await;
        graph.remove().await;
        assert_eq!(names.get(ID).map(String::as_str), Some("김운영"));
        assert_eq!(names.get(other).map(String::as_str), Some("lee@example.com"));
        assert_eq!(names.get(unknown), None);
    }
}
