// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Settings of mandatory monitoring that an Owner changes with clicks.

use super::normal_work_routes::{refusal, RECORDED_OWNER};
use super::*;
use crate::mutation_auth::verify_mutation_actor;
use fdai_http_runtime::monitoring_settings::{MonitoringSetting, SettingKind};
use fdai_http_runtime::rule_switch::SwitchedBy;

const MAX_ITEMS: usize = 100;

pub(super) async fn api_governance_monitoring_settings(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(message) = validate_auth_header_strict(&headers) {
        return refusal(StatusCode::BAD_REQUEST, "invalid_authorization_header", message);
    }
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    let mut data = gov_repo::fetch_monitoring_settings(&state.db, now_ms).await;
    data["may_change"] = json!(
        state.db.mutations_allowed() && verify_mutation_actor(&headers, true, RECORDED_OWNER).await.is_ok()
    );
    json_no_store_response(json!({
        "domain": "governance", "endpoint": "/api/v1/governance/monitoring-settings",
        "measurement_status": data["measurement_status"], "data": data
    }))
}

/// `{"group": "egress", "items": [{"kind", "name", "amount"}], "keep": true}`. `keep: false` removes
/// the entries. An empty list records that a person looked and found nothing to allow.
pub(super) async fn api_governance_monitoring_settings_save(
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
    let (Some((group, items)), Some(keep)) = (asked(&body), body["keep"].as_bool()) else {
        return refusal(StatusCode::BAD_REQUEST, "setting_not_accepted", "The value is too wide or outside its limits.");
    };
    if !state.db.is_configured() || !state.db.mutations_allowed() {
        return refusal(StatusCode::SERVICE_UNAVAILABLE, "writes_disabled", "Saving is turned off in this console.");
    }
    let person = match verify_mutation_actor(&headers, true, RECORDED_OWNER).await {
        Ok(person) => person,
        Err((status, code)) => return refusal(status, code, "Only a signed-in Owner can change this setting."),
    };
    let by = SwitchedBy { id: &person.id, name: person.name.as_deref() };
    // fdai-ignore: fdai-ql/rust-csrf-missing-or-weak reason=requests of another origin were refused above, and the person must send a verified token
    match gov_repo::save_monitoring_settings(&state.db, group, &items, keep, by).await {
        Ok(changed) => json_no_store_response(json!({ "domain": "governance", "persisted": true, "changed": changed })),
        Err(_) => refusal(StatusCode::SERVICE_UNAVAILABLE, "setting_not_saved", "The database did not save the change."),
    }
}

/// The group and its settings. One wrong entry refuses all of them, so nothing is saved by half.
fn asked(body: &Value) -> Option<(&'static str, Vec<MonitoringSetting>)> {
    let group = SettingKind::ALL.into_iter().map(SettingKind::group).find(|g| Some(*g) == body["group"].as_str())?;
    let items = body["items"].as_array().filter(|items| items.len() <= MAX_ITEMS)?;
    let settings: Option<Vec<_>> = items
        .iter()
        .map(|item| {
            let kind = SettingKind::parse(item["kind"].as_str()?).filter(|kind| kind.group() == group)?;
            MonitoringSetting::new(kind, item["name"].as_str().unwrap_or_default(), item["amount"].as_u64())
        })
        .collect();
    // Two entries of one name would be written in an order that nobody chose.
    let mut settings = settings?;
    settings.sort();
    settings.dedup_by(|a, b| a.kind == b.kind && a.name == b.name);
    Some((group, settings))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_wrong_entry_refuses_the_whole_request() {
        let ask = |group: &str, items: Value| asked(&json!({ "group": group, "items": items })).map(|(_, list)| list.len());
        let good = json!({ "kind": "egress_address", "name": "api.example.com" });
        assert_eq!(ask("egress", json!([good, good])), Some(1));
        assert_eq!(ask("egress", json!([])), Some(0));
        assert_eq!(ask("ai", json!([good])), None);
        assert_eq!(ask("egress", json!([good, { "kind": "egress_address", "name": "windows.net" }])), None);
        assert_eq!(ask("limits", json!([{ "kind": "mass_delete", "amount": 100_000 }])), None);
        assert_eq!(ask("limits", json!([{ "kind": "mass_delete", "amount": 50 }])), Some(1));
        assert_eq!(ask("anything", json!([])), None);
    }
}
