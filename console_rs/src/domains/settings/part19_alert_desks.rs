// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Connecting alerts with the places where people already handle them: PagerDuty, ServiceNow, and the state
//! of an alert in Azure Monitor. Core tells and reads them (`operational_alert_dispatcher/alert_desks.rs`).

use super::part11_environment_settings::save_environment_setting;
use super::settings_json_response;
use crate::domains::governance::{normal_work_routes::RECORDED_OWNER, validate_same_origin_mutation};
use crate::mutation_auth::verify_mutation_actor;
use crate::repos::operations::alert_desks as rows;
use crate::AppState;
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::get,
    Json, Router,
};
use fdai_contracts::runtime_settings::{self, is_service_address};
use fdai_http_runtime::alert_desks::{self, is_integration_key, PAGERDUTY, PAGERDUTY_KEY, PAGERDUTY_REGION, PAGERDUTY_TOKEN, SERVICENOW, SERVICENOW_SIGN_IN, SERVICENOW_URL};
use serde::Deserialize;
use serde_json::{json, Value};

const PATH: &str = "/api/v1/settings/alert-desks";
const AZURE: &str = "azure";
const AZURE_SETTING: &str = "FDAI_ALERT_AZURE_STATE";
const MAX_SECRET: usize = 400;

pub(super) fn router() -> Router<AppState> {
    Router::new().route(PATH, get(api_list).post(api_save))
}

fn refused(status: StatusCode, code: &str) -> Response {
    settings_json_response(status, json!({ "ok": false, "error_code": code, "secrets_exposed": false }))
}

/// The saved value, also when this computer does not use it.
fn entered(name: &str) -> Option<String> {
    runtime_settings::saved_value(name).or_else(|| std::env::var(name).ok()).map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

fn is_on(value: Option<String>) -> bool {
    value.is_some_and(|v| v.eq_ignore_ascii_case("true"))
}

async fn view(state: &AppState, may_change: bool) -> Result<Value, Response> {
    let mut rounds = rows::places(&state.db).await.map_err(|_| refused(StatusCode::BAD_GATEWAY, "settings_read_failed"))?;
    let used: Vec<&str> = alert_desks::connected().iter().map(alert_desks::Desk::id).collect();
    let mut place = |id: &str, set: bool, used: bool, more: Value| {
        let round = rounds.remove(id).unwrap_or(Value::Null);
        let mut one = json!({ "id": id, "set": set, "used": used });
        for key in ["ok_at", "problem", "problem_at", "principal", "scope", "going"] {
            one[key] = round[key].clone();
        }
        for (key, value) in more.as_object().into_iter().flatten() {
            one[key.as_str()] = value.clone();
        }
        one
    };
    let pagerduty = place(PAGERDUTY, entered(PAGERDUTY_KEY).is_some(), used.contains(&PAGERDUTY), json!({
        "reads": entered(PAGERDUTY_TOKEN).is_some(), "region": entered(PAGERDUTY_REGION).unwrap_or_else(|| "us".into()),
    }));
    let servicenow = place(SERVICENOW, entered(SERVICENOW_URL).is_some() && entered(SERVICENOW_SIGN_IN).is_some(), used.contains(&SERVICENOW), json!({ "address": entered(SERVICENOW_URL) }));
    let azure = place(AZURE, is_on(entered(AZURE_SETTING)), is_on(runtime_settings::var(AZURE_SETTING).ok()), Value::Null);
    Ok(json!({ "places": [pagerduty, servicenow, azure], "may_change": may_change, "secrets_exposed": false }))
}

async fn api_list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !state.db.is_configured() {
        return refused(StatusCode::SERVICE_UNAVAILABLE, "settings_read_failed");
    }
    let may_change = state.db.settings_mutations_allowed() && verify_mutation_actor(&headers, true, RECORDED_OWNER).await.is_ok();
    match view(&state, may_change).await {
        Ok(body) => settings_json_response(StatusCode::OK, body),
        Err(response) => response,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveRequest {
    place: String,
    /// `false` ends the connection and removes what was saved for it.
    on: bool,
    key: Option<String>,
    token: Option<String>,
    region: Option<String>,
    address: Option<String>,
    sign_in: Option<String>,
}

/// What to save, or the code of the field that is wrong. `None` removes a value.
fn changes(req: &SaveRequest, entered: impl Fn(&str) -> Option<String>) -> Result<Vec<(&'static str, Option<String>)>, &'static str> {
    let given = |value: &Option<String>| value.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(String::from);
    let is_secret = |v: &String| v.len() <= MAX_SECRET && v.chars().all(|c| !c.is_control());
    match (req.place.as_str(), req.on) {
        (PAGERDUTY, false) => Ok(vec![(PAGERDUTY_KEY, None), (PAGERDUTY_TOKEN, None), (PAGERDUTY_REGION, None)]),
        (SERVICENOW, false) => Ok(vec![(SERVICENOW_SIGN_IN, None), (SERVICENOW_URL, None)]),
        (AZURE, on) => Ok(vec![(AZURE_SETTING, Some(on.to_string()))]),
        (PAGERDUTY, true) => {
            let (key, token) = (given(&req.key), given(&req.token));
            if key.as_ref().is_some_and(|key| !is_integration_key(key)) || (key.is_none() && entered(PAGERDUTY_KEY).is_none()) {
                return Err("key_invalid");
            }
            if token.as_ref().is_some_and(|token| !is_secret(token) || !token.bytes().all(|b| b.is_ascii_graphic())) {
                return Err("token_invalid");
            }
            let region = given(&req.region).unwrap_or_else(|| "us".into());
            if !["us", "eu"].contains(&region.as_str()) {
                return Err("region_invalid");
            }
            let mut all = vec![(PAGERDUTY_REGION, Some(region))];
            all.extend(key.map(|key| (PAGERDUTY_KEY, Some(key))));
            all.extend(token.map(|token| (PAGERDUTY_TOKEN, Some(token))));
            Ok(all)
        }
        (SERVICENOW, true) => {
            let address = given(&req.address).map(|a| a.trim_end_matches('/').to_string()).filter(|a| is_service_address(a)).ok_or("address_invalid")?;
            let sign_in = given(&req.sign_in);
            // A saved password never goes to another address than the one it was entered for.
            let is_same = entered(SERVICENOW_URL).is_some_and(|known| known.trim_end_matches('/').eq_ignore_ascii_case(&address));
            if sign_in.as_ref().map_or(!is_same || entered(SERVICENOW_SIGN_IN).is_none(), |s| !is_secret(s)) {
                return Err("sign_in_invalid");
            }
            let mut all: Vec<_> = sign_in.map(|sign_in| (SERVICENOW_SIGN_IN, Some(sign_in))).into_iter().collect();
            all.push((SERVICENOW_URL, Some(address)));
            Ok(all)
        }
        _ => Err("place_unknown"),
    }
}

async fn api_save(State(state): State<AppState>, headers: HeaderMap, Json(req): Json<SaveRequest>) -> Response {
    if let Err(code) = validate_same_origin_mutation(&headers) {
        return refused(StatusCode::FORBIDDEN, code);
    }
    if !state.db.is_configured() || !state.db.settings_mutations_allowed() {
        return refused(StatusCode::SERVICE_UNAVAILABLE, "settings_writes_disabled");
    }
    let actor = match verify_mutation_actor(&headers, true, RECORDED_OWNER).await {
        Ok(actor) => actor,
        Err((status, code)) => return refused(status, code),
    };
    let all = match changes(&req, entered) {
        Ok(all) => all,
        Err(code) => return refused(StatusCode::BAD_REQUEST, code),
    };
    // A wrong key is told at once and not saved. When the service cannot be reached it is saved all the same.
    let next = |name: &str| all.iter().find(|(known, _)| *known == name).map_or_else(|| entered(name), |(_, value)| value.clone());
    let mut checked = Value::Null;
    if let Some(desk) = alert_desks::from(next).into_iter().find(|desk| req.on && desk.id() == req.place) {
        match desk.check().await {
            Ok(()) => checked = json!("ok"),
            Err(problem) if matches!(problem.code, "desk_sign_in_refused" | "desk_not_allowed" | "desk_unreadable" | "desk_not_found") => return refused(StatusCode::BAD_GATEWAY, problem.code),
            Err(problem) => checked = json!(problem.code),
        }
    }
    let idem = format!("alert-desk-{}-{}", req.place, fdai_contracts::digest::now_unix_secs_i64());
    for (name, value) in &all {
        // Nothing to remove where nothing was saved.
        if value.is_none() && runtime_settings::saved_value(name).is_none() {
            continue;
        }
        if let Err(response) = save_environment_setting(&state, name, value.as_deref(), &actor.id, &idem).await {
            return *response;
        }
    }
    if rows::changed(&state.db, &req.place, !req.on).await.is_err() {
        return refused(StatusCode::BAD_GATEWAY, "settings_read_failed");
    }
    match view(&state, true).await {
        Ok(mut body) => {
            body["ok"] = json!(true);
            body["checked"] = checked;
            settings_json_response(StatusCode::OK, body)
        }
        Err(response) => response,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(place: &str, more: Value) -> SaveRequest {
        let mut body = json!({ "place": place, "on": true });
        body.as_object_mut().expect("object").extend(more.as_object().cloned().unwrap_or_default());
        serde_json::from_value(body).expect("request")
    }

    #[test]
    fn a_saved_password_does_not_follow_to_another_address() {
        let known = |name: &str| match name {
            SERVICENOW_URL => Some(String::from("https://own.service-now.com")),
            SERVICENOW_SIGN_IN => Some(String::from("name:word")),
            _ => None,
        };
        assert_eq!(changes(&request(SERVICENOW, json!({"address": "https://own.service-now.com/"})), known), Ok(vec![(SERVICENOW_URL, Some("https://own.service-now.com".into()))]));
        assert_eq!(changes(&request(SERVICENOW, json!({"address": "https://other.example.com"})), known), Err("sign_in_invalid"));
        assert_eq!(changes(&request(SERVICENOW, json!({"address": "http://own.service-now.com", "sign_in": "a:b"})), known), Err("address_invalid"));
    }

    #[test]
    fn a_key_of_pagerduty_is_needed_once() {
        let key = "a".repeat(32);
        assert_eq!(changes(&request(PAGERDUTY, json!({})), |_| None), Err("key_invalid"));
        assert_eq!(changes(&request(PAGERDUTY, json!({"key": "short"})), |_| None), Err("key_invalid"));
        assert_eq!(changes(&request(PAGERDUTY, json!({"key": key, "region": "eu"})), |_| None).map(|all| all.len()), Ok(2));
        let saved = changes(&request(PAGERDUTY, json!({"token": "u+read"})), |_| Some(key.clone()));
        assert_eq!(saved, Ok(vec![(PAGERDUTY_REGION, Some("us".into())), (PAGERDUTY_TOKEN, Some("u+read".into()))]));
        assert_eq!(changes(&request("elsewhere", json!({})), |_| None), Err("place_unknown"));
    }
}
