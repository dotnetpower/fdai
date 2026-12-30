// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Registering normal work, so that mandatory monitoring alerts only on what is unusual.

use super::*;
use crate::mutation_auth::{verify_mutation_actor, MutationAuthPolicy};
use fdai_http_runtime::normal_work::{NormalWork, WorkKind};
use fdai_http_runtime::rule_switch::SwitchedBy;

const MAX_ITEMS: usize = 100;

/// Registering an account stops alerts, so only an Owner may do it, and the record names the person.
pub(crate) const RECORDED_OWNER: MutationAuthPolicy = MutationAuthPolicy {
    require_credential_when_offline: true,
    require_signed_in_person: true,
    ..MutationAuthPolicy::owner_write()
};

pub(super) async fn api_governance_normal_work(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    if let Err(message) = validate_auth_header_strict(&headers) {
        return refusal(StatusCode::BAD_REQUEST, "invalid_authorization_header", message);
    }
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    let mut data = gov_repo::fetch_normal_work(&state.db, now_ms).await;
    data["may_change"] = json!(
        state.db.mutations_allowed() && verify_mutation_actor(&headers, true, RECORDED_OWNER).await.is_ok()
    );
    json_no_store_response(json!({
        "domain": "governance", "endpoint": "/api/v1/governance/normal-work",
        "measurement_status": data["measurement_status"], "data": data
    }))
}

/// `{"items": [{"kind", "principal"}], "registered": true}`. An empty list records that a person
/// looked and found nothing to register.
pub(super) async fn api_governance_normal_work_save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if let Err(message) = validate_auth_header_strict(&headers) {
        return refusal(StatusCode::BAD_REQUEST, "invalid_authorization_header", message);
    }
    if let Err(message) = validate_same_origin_mutation(&headers) {
        return refusal(StatusCode::FORBIDDEN, "cross_origin_forbidden", message);
    }
    let (Some(items), Some(register)) = (items_of(&body), body["registered"].as_bool()) else {
        return refusal(StatusCode::BAD_REQUEST, "invalid_normal_work", "Send a list of accounts with their kind of work.");
    };
    if !state.db.is_configured() || !state.db.mutations_allowed() {
        return refusal(StatusCode::SERVICE_UNAVAILABLE, "writes_disabled", "Saving is turned off in this console.");
    }
    let person = match verify_mutation_actor(&headers, true, RECORDED_OWNER).await {
        Ok(person) => person,
        Err((status, code)) => return refusal(status, code, "Only a signed-in Owner can register normal work."),
    };
    let by = SwitchedBy { id: &person.id, name: person.name.as_deref() };
    // fdai-ignore: fdai-ql/rust-csrf-missing-or-weak reason=requests of another origin were refused above, and the person must send a verified token
    match gov_repo::save_normal_work(&state.db, &items, register, by).await {
        Ok(changed) => json_no_store_response(json!({ "domain": "governance", "persisted": true, "changed": changed })),
        Err(gov_repo::NormalWorkRefusal::NotSeen) => refusal(
            StatusCode::CONFLICT,
            "work_not_seen",
            "One of the accounts did not do this work in the last 14 days. Load the list again.",
        ),
        Err(gov_repo::NormalWorkRefusal::Database(_)) => {
            refusal(StatusCode::SERVICE_UNAVAILABLE, "normal_work_not_saved", "The database did not save the change.")
        }
    }
}

fn items_of(body: &Value) -> Option<Vec<NormalWork>> {
    let items = body["items"].as_array().filter(|items| items.len() <= MAX_ITEMS)?;
    items
        .iter()
        .map(|item| {
            let principal = item["principal"].as_str().filter(|p| crate::people_names::is_account(p))?;
            Some(NormalWork::new(WorkKind::parse(item["kind"].as_str()?)?, principal))
        })
        .collect()
}

pub(super) fn refusal(status: StatusCode, code: &str, message: &str) -> Response {
    let body = json!({ "domain": "governance", "error": governance_error_payload(code, message) });
    json_no_store_status(status, body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wildcard_an_unknown_kind_or_a_long_list_is_refused() {
        let one = |kind: &str, principal: &str| json!({ "items": [{ "kind": kind, "principal": principal }] });
        assert_eq!(items_of(&one("deploy", "a@example.com")).map(|l| l.len()), Some(1));
        assert_eq!(items_of(&json!({ "items": [] })).map(|l| l.len()), Some(0));
        for bad in [one("deploy", "*"), one("deploy", ""), one("everything", "a@example.com"), json!({})] {
            assert!(items_of(&bad).is_none(), "{bad}");
        }
        let many = vec![json!({ "kind": "deploy", "principal": "a@example.com" }); MAX_ITEMS + 1];
        assert!(items_of(&json!({ "items": many })).is_none());
    }
}
