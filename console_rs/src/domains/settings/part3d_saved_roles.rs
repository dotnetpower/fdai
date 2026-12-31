// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What a saved role does. `fdai_http_runtime::access_limits` applies the records to every sign-in.

use super::part3_settings_iam_azure_groups_ge::normalize_assignable_role;
use crate::{repos, AppState};
use serde_json::{json, Value};

/// Whether a saved role limits what the person can do. The role of a group comes from Entra, and FDAI
/// has no roles for a single resource group.
pub(super) fn limits_a_person(kind: &str, scope: &str) -> bool {
    kind != "group" && scope == "subscription"
}

/// The record after an Owner approved `role`, or nothing when the record does not stand in its way.
fn lifted_record(record: &Value, names: &[&str], role: &str, by: (&str, &str)) -> Option<Value> {
    use fdai_http_runtime::OperatorRole;
    let subject = record.get("subject_id")?.as_str()?;
    let mine = names.iter().any(|name| !name.is_empty() && name.eq_ignore_ascii_case(subject));
    if !mine || record.get("effective") != Some(&json!(true)) {
        return None;
    }
    let rank = |raw: &str| OperatorRole::parse_str(raw).map_or(-1, OperatorRole::rank);
    let removed = record.get("revoked") == Some(&json!(true));
    if !removed && rank(record.get("role")?.as_str()?) >= rank(role) {
        return None;
    }
    Some(json!({
        "subject_id": subject,
        "names": record.get("names"),
        "display_name": record.get("display_name"),
        "principal_kind": "user",
        "role": normalize_assignable_role(role)?,
        "scope": "subscription",
        "justification": "",
        "assigned_by": by.0,
        "assigned_by_name": by.1,
        "authority": "console_iam_assignment",
        "effective": true,
        "execution_authority": false,
        "direct_infra_mutation_blocked": true
    }))
}

/// An approved request ends the limit that stands in its way. Otherwise the approval changes nothing for
/// a person whose access was removed before.
pub(super) async fn lift_limit(
    state: &AppState,
    names: &[&str],
    role: &str,
    by: (&str, &str),
    idempotency_key: &str,
) -> Result<(), String> {
    let records = repos::settings::fetch_kv_prefix_list(&state.db, "settings:iam:user:", 1000).await?;
    for (index, (key, record, _)) in records.iter().enumerate() {
        if let Some(next) = lifted_record(record, names, role, by) {
            let idem = format!("{idempotency_key}:role:{index}");
            state
                .db
                .execute_audited_kv_mutation(key, &next.to_string(), by.0, "settings.iam.user_assign", &idem)
                .await?;
        }
    }
    state.db.reload_saved_roles().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use axum::Router;
    use fdai_http_runtime::base64::engine::general_purpose::STANDARD;
    use fdai_http_runtime::base64::Engine as _;
    use http_body_util::BodyExt as _;
    use std::path::PathBuf;
    use tower::ServiceExt as _;

    const BY: (&str, &str) = ("owner-id", "Owner");

    #[test]
    fn only_a_role_of_a_person_for_the_whole_subscription_applies() {
        assert!(limits_a_person("user", "subscription"));
        assert!(!limits_a_person("group", "subscription"));
        assert!(!limits_a_person("user", "rg-example"));
    }

    #[test]
    fn an_approval_ends_only_the_limit_in_its_way() {
        let names = ["id-1", "a@example.com"];
        let removed = json!({"subject_id": "A@example.com", "role": "Owner", "revoked": true, "effective": true});
        let next = lifted_record(&removed, &names, "Reader", BY).expect("the person was removed");
        assert_eq!((&next["role"], &next["revoked"], &next["effective"]), (&json!("Reader"), &Value::Null, &json!(true)));

        let reader = json!({"subject_id": "id-1", "role": "Reader", "effective": true});
        assert_eq!(lifted_record(&reader, &names, "Approver", BY).expect("lower")["role"], "Approver");
        // An approval never lowers a role, and never touches a record that has no effect or is of somebody else.
        let owner = json!({"subject_id": "id-1", "role": "Owner", "effective": true});
        assert_eq!(lifted_record(&owner, &names, "Reader", BY), None);
        let old = json!({"subject_id": "id-1", "role": "Reader"});
        assert_eq!(lifted_record(&old, &names, "Owner", BY), None);
        let other = json!({"subject_id": "", "role": "Reader", "effective": true});
        assert_eq!(lifted_record(&other, &["id-1", ""], "Owner", BY), None);
    }

    async fn ask(app: &Router, who: &str, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header("x-ms-client-principal", who)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let answer = app.clone().oneshot(request).await.unwrap();
        let status = answer.status();
        let bytes = answer.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    const CHILD: &str = "FDAI_TEST_SAVED_ROLES_CHILD";

    fn easy_auth_header(oid: &str, email: &str, role: &str) -> String {
        let claims = json!([
            {"typ": "http://schemas.microsoft.com/identity/claims/objectidentifier", "val": oid},
            {"typ": "preferred_username", "val": email},
            {"typ": "roles", "val": role},
        ]);
        let payload = json!({"auth_typ": "aad", "claims": claims, "name_typ": "preferred_username", "role_typ": "roles"});
        STANDARD.encode(payload.to_string())
    }

    /// The sign-in settings and the saved roles belong to the whole process, so this test has its own.
    #[test]
    #[ignore = "needs a disposable PostgreSQL server (FDAI_VALIDATION_DATABASE_URL)"]
    fn a_saved_role_limits_a_person_and_never_raises_one() {
        let output = std::process::Command::new(std::env::current_exe().expect("test program"))
            .args(["--exact", "domains::settings::part3d_saved_roles::tests::saved_roles_child", "--ignored", "--nocapture"])
            .env(CHILD, "1")
            .env("FDAI_CONSOLE_V1_TRUST_EASY_AUTH", "true")
            .env("FDAI_EASY_AUTH_ASSERTION_KEY", "fdai-test-easy-auth-assertion-secret-0123456789abcdef")
            .env("FDAI_SLACK_PRINCIPAL_MAP_JSON", r#"{"U1":"Second@example.com"}"#)
            .env_remove("FDAI_OPERATOR_API_LOCAL_AZURE_CLI")
            .env_remove("FDAI_OPERATOR_CONTROL_TOKEN")
            .output()
            .expect("child test");
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{text}{}", String::from_utf8_lossy(&output.stderr));
        assert!(text.contains("1 passed"), "the child test did not run: {text}");
    }

    #[tokio::test]
    #[ignore = "run by a_saved_role_limits_a_person_and_never_raises_one"]
    async fn saved_roles_child() {
        if std::env::var(CHILD).is_err() {
            return;
        }
        let graph = crate::repos::test_graph::TestGraph::create("saved_roles", &[], &[]).await;
        let mut state = AppState::from_repo_root(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().expect("workspace root").to_path_buf(),
            "http://127.0.0.1:1".to_string(),
        );
        state.db = graph.writable();
        // The table does not exist before the first migration: nobody saved a role yet.
        state.db.load_and_watch_saved_roles().await;
        let db = state.db.clone();
        let app = crate::build_router(state);
        let owner = easy_auth_header("saved-owner", "owner@example.com", "Owner");
        let second = easy_auth_header("saved-second", "second@example.com", "Owner");
        let reader = easy_auth_header("saved-reader", "reader@example.com", "Reader");
        let roles = |app: Router, who: String| async move {
            ask(&app, &who, "GET", "/api/v1/auth/self", Value::Null).await.1["principal"]["roles"].clone()
        };
        let before = roles(app.clone(), second.clone()).await;

        // A record of an older version changes nothing after the update.
        graph
            .run(
                "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb NOT NULL, updated_at timestamptz NOT NULL DEFAULT now()); \
                 INSERT INTO state_kv (key, value) VALUES ('settings:iam:user:old', \
                 '{\"subject_id\":\"second@example.com\",\"role\":\"Reader\",\"scope\":\"subscription\"}')",
            )
            .await;
        db.reload_saved_roles().await;
        let old_record = roles(app.clone(), second.clone()).await;

        let users = "/api/v1/settings/iam/users";
        let revoke = "/api/v1/settings/iam/users/revoke";
        let raised = ask(&app, &owner, "POST", users, json!({"subject_id": "saved-reader", "role": "Owner"})).await;
        let after_raise = roles(app.clone(), reader.clone()).await;
        let own = ask(&app, &owner, "POST", users, json!({"subject_id": "owner@example.com", "role": "Reader"})).await.0;
        let lowered = ask(&app, &owner, "POST", users, json!({"subject_id": "second@example.com", "role": "Contributor"})).await.0;
        let after_lower = roles(app.clone(), second.clone()).await;
        let refused = ask(&app, &second, "POST", users, json!({"subject_id": "second@example.com", "role": "Owner"})).await.0;
        let in_chat = |needed| fdai_http_runtime::access_limits::chat_allows(&["second@example.com"], needed);
        use fdai_http_runtime::OperatorRole::{Approver, Contributor, Reader};
        let chat_lowered = (in_chat(Contributor), in_chat(Approver));
        let (removed, removal) = ask(&app, &owner, "POST", revoke, json!({"subject_id": "second@example.com"})).await;
        let chat_removed = in_chat(Reader);
        let after_remove = roles(app.clone(), second.clone()).await;
        let data = ask(&app, &second, "GET", "/api/v1/overview/summary", Value::Null).await.0;

        // The removed person asks again, and the approval opens exactly the approved role.
        let asked = ask(&app, &second, "POST", "/api/v1/auth/access-requests/self", json!({"reason": ""})).await;
        let list = ask(&app, &owner, "GET", "/api/v1/settings/iam", Value::Null).await.1;
        let id = list["data"]["pending_requests"][0]["request_id"].as_str().unwrap_or("none").to_string();
        let approved = ask(&app, &owner, "POST", "/api/v1/settings/iam/decisions", json!({"request_id": id, "decision": "approve", "reason": ""})).await;
        let after_approval = roles(app.clone(), second.clone()).await;
        let chat_again = (in_chat(Reader), in_chat(Contributor));
        let owner_after = roles(app.clone(), owner.clone()).await;
        graph.remove().await;

        assert_eq!((before, old_record), (json!(["Owner"]), json!(["Owner"])));
        assert_eq!((raised.0, after_raise), (StatusCode::OK, json!(["Reader"])), "{}", raised.1);
        assert_eq!(own, StatusCode::FORBIDDEN);
        assert_eq!((lowered, after_lower), (StatusCode::OK, json!(["Contributor"])));
        assert_eq!(refused, StatusCode::FORBIDDEN);
        assert_eq!((removed, after_remove, data), (StatusCode::OK, json!([]), StatusCode::FORBIDDEN));
        assert_eq!((chat_lowered, chat_removed, chat_again), ((true, false), false, (true, false)));
        let slack = removal["left_over"].as_array().and_then(|all| all.iter().find(|p| p["channel"] == "slack")).cloned();
        assert_eq!(slack, Some(json!({"channel": "slack", "questions": "blocked", "sees": "alerts"})), "{removal}");
        assert_eq!(asked.0, StatusCode::CREATED, "{}", asked.1);
        assert_eq!((approved.0, after_approval), (StatusCode::OK, json!(["Reader"])), "{}", approved.1);
        assert_eq!(owner_after, json!(["Owner"]));
    }
}
