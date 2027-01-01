// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Read routes of the data lineage on the ontology screen.

use super::*;
use crate::repos::governance::access_rights::fetch_rights;
use crate::repos::governance::lineage_flow::{snapshot, Ask, FLOW_PATH};
use crate::repos::governance::lineage_records::{fetch_original, fetch_reads, fetch_trace};
use crate::repos::governance::setting_history::fetch_setting_history;
use crate::repos::governance::relation_map::{fetch_changes, fetch_relations};

const RELATIONS_PATH: &str = "/api/v1/governance/ontology/relations";
const RIGHTS_PATH: &str = "/api/v1/governance/ontology/relations/rights";
const CHANGES_PATH: &str = "/api/v1/governance/ontology/relations/changes";
const ITEMS_PATH: &str = "/api/v1/governance/ontology/lineage/items";
const ENTRIES_PATH: &str = "/api/v1/governance/ontology/lineage/entries";
const TRACE_PATH: &str = "/api/v1/governance/ontology/lineage/trace";
const READS_PATH: &str = "/api/v1/governance/ontology/lineage/reads";
const SETTINGS_PATH: &str = "/api/v1/governance/ontology/lineage/settings";
const ORIGINAL_PATH: &str = "/api/v1/governance/ontology/original";
const MAX_ID_CHARS: usize = 512;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(FLOW_PATH, get(flow))
        .route(RELATIONS_PATH, get(relations))
        .route(RIGHTS_PATH, get(rights))
        .route(CHANGES_PATH, get(changes))
        .route(ITEMS_PATH, get(items))
        .route(ENTRIES_PATH, get(entries))
        .route(TRACE_PATH, get(trace))
        .route(READS_PATH, get(reads))
        .route(SETTINGS_PATH, get(settings))
        .route(ORIGINAL_PATH, get(original))
}

type Params = HashMap<String, String>;

/// The checked parameters, or the refusal.
fn read_params(headers: &HeaderMap, query: Option<&str>, path_keys: &[&str]) -> Result<Params, Response> {
    let refuse = |msg: &str| json_no_store_status(StatusCode::BAD_REQUEST, json!({ "error": msg }));
    validate_auth_header_strict(headers).map_err(refuse)?;
    let raw = query.unwrap_or("");
    if raw.len() > MAX_RAW_QUERY_BYTES {
        return Err(refuse("query string exceeds maximum allowed length"));
    }
    // The shared reader shortens long values and leaves out late ones. A shortened filter would show
    // something else than asked, so a value is taken whole or refused here.
    let mut params = Params::new();
    for pair in raw.split('&').filter(|p| !p.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if has_forbidden_query_sequence(key, false)
            || has_forbidden_query_sequence(value, path_keys.contains(&key))
        {
            return Err(refuse("query string contains forbidden control or path traversal sequence"));
        }
        let value = percent_decode_component(value);
        if value.chars().count() > MAX_ID_CHARS || value.chars().any(char::is_control) {
            return Err(refuse("a value is too long or holds a control character"));
        }
        params.insert(key.to_string(), value);
    }
    Ok(params)
}

fn text(params: &Params, key: &str) -> String {
    params.get(key).map(|v| v.trim().to_string()).unwrap_or_default()
}

fn ask_of(params: &Params) -> Result<Ask, Response> {
    let all = match params.get("scope").map(String::as_str) {
        None | Some("open") => false,
        Some("all") => true,
        Some(_) => {
            let refusal = json!({ "error": "scope must be 'open' or 'all'" });
            return Err(json_no_store_status(StatusCode::BAD_REQUEST, refusal));
        }
    };
    let get = |key: &str| text(params, key);
    Ok(Ask {
        all,
        subscription: get("subscription"),
        source: get("source"),
        area: get("area"),
        resource_type: get("resource_type"),
        resource_id: get("resource_id"),
        origin: get("origin"),
        rule: get("rule"),
        verdict: get("verdict"),
        action: get("action"),
        action_type: get("action_type"),
        result: get("result"),
    })
}

/// Sends what was read. A database that did not answer is said so and never shown as zero.
fn answer(state: &AppState, path: &str, read: Result<Value, String>) -> Response {
    let (measured, data) = match read {
        Ok(data) => ("measured", data),
        Err(reason) => ("not-measured", state.db.not_measured("governance", path, &reason)),
    };
    json_no_store_status(StatusCode::OK, envelope(path, measured, data))
}

fn envelope(path: &str, measured: &str, data: Value) -> Value {
    json!({ "domain": "governance", "endpoint": path, "measurement_state": measured, "data": data })
}

const PATH_KEYS: &[&str] = &["resource_id", "resource_type", "q", "id", "rule", "source", "under"];

async fn flow(State(state): State<AppState>, headers: HeaderMap, RawQuery(query): RawQuery) -> Response {
    let asked = read_params(&headers, query.as_deref(), PATH_KEYS).and_then(|p| Ok((ask_of(&p)?, p)));
    let (ask, params) = match asked {
        Ok(asked) => asked,
        Err(refusal) => return refusal,
    };
    let most = query_usize(&params, "most").unwrap_or(12).clamp(2, 500);
    let read = snapshot(&state.db).await.map(|s| s.flow(&ask, most));
    answer(&state, FLOW_PATH, read)
}

async fn items(State(state): State<AppState>, headers: HeaderMap, RawQuery(query): RawQuery) -> Response {
    let asked = read_params(&headers, query.as_deref(), PATH_KEYS).and_then(|p| Ok((ask_of(&p)?, p)));
    let (ask, params) = match asked {
        Ok(asked) => asked,
        Err(refusal) => return refusal,
    };
    let limit = query_usize(&params, "limit").unwrap_or(100).clamp(1, 500);
    let from = query_usize(&params, "offset").unwrap_or(0);
    let id = text(&params, "id");
    let read = snapshot(&state.db).await.map(|s| {
        if !id.is_empty() {
            let items: Vec<Value> = s.one(&id).into_iter().collect();
            return json!({ "measurement_status": "measured", "total": items.len(), "items": items });
        }
        let (total, items) = s.page(&ask, &text(&params, "q"), from, limit);
        json!({ "measurement_status": "measured", "total": total, "offset": from, "limit": limit, "items": items })
    });
    answer(&state, ITEMS_PATH, read)
}

async fn entries(State(state): State<AppState>, headers: HeaderMap, RawQuery(query): RawQuery) -> Response {
    let asked = read_params(&headers, query.as_deref(), PATH_KEYS).and_then(|p| Ok((ask_of(&p)?, p)));
    let (ask, params) = match asked {
        Ok(asked) => asked,
        Err(refusal) => return refusal,
    };
    let number = |key: &str, most: usize| query_usize(&params, key).unwrap_or(0).min(most);
    let (stage, level, from) = (number("stage", 5), number("level", 2), number("offset", usize::MAX));
    let limit = query_usize(&params, "limit").unwrap_or(100).clamp(1, 500);
    let read = snapshot(&state.db).await.map(|s| {
        let (total, entries) = s.entries(&ask, stage, level, &text(&params, "under"), &text(&params, "q"), from, limit);
        json!({ "measurement_status": "measured", "total": total, "offset": from, "limit": limit, "entries": entries })
    });
    answer(&state, ENTRIES_PATH, read)
}

async fn relations(State(state): State<AppState>, headers: HeaderMap, RawQuery(query): RawQuery) -> Response {
    let params = match read_params(&headers, query.as_deref(), PATH_KEYS) {
        Ok(params) => params,
        Err(refusal) => return refusal,
    };
    // An answer kept from before the version that the screen names is not used.
    let version = text(&params, "version");
    // Dozens of subscriptions make some megabytes, so everyone shares one written answer for a moment.
    type Written = crate::perf_http::SingleflightTtlCache<(u64, String), axum::body::Bytes>;
    static WRITTEN: std::sync::OnceLock<Written> = std::sync::OnceLock::new();
    let written = WRITTEN.get_or_init(|| Written::new(std::time::Duration::from_secs(30), 4));
    let read = written
        .get_or_try_load((state.db.cache_scope_key(), version), false, || async {
            let data = fetch_relations(&state.db).await?;
            serde_json::to_vec(&envelope(RELATIONS_PATH, "measured", data))
                .map(axum::body::Bytes::from)
                .map_err(|error| error.to_string())
        })
        .await;
    match read {
        Ok(body) => {
            let headers = [(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "no-store")];
            axum::response::IntoResponse::into_response((headers, body))
        }
        Err(reason) => answer(&state, RELATIONS_PATH, Err(reason)),
    }
}

/// Who has which role where. The names come from the directory and are not stored.
async fn rights(State(state): State<AppState>, headers: HeaderMap, RawQuery(query): RawQuery) -> Response {
    if let Err(refusal) = read_params(&headers, query.as_deref(), PATH_KEYS) {
        return refusal;
    }
    let read = fetch_rights(&state.db, |ids| {
        let state = &state;
        async move { crate::directory_search::names_of(state.trust_easy_auth, &ids).await }
    });
    answer(&state, RIGHTS_PATH, read.await)
}

async fn changes(State(state): State<AppState>, headers: HeaderMap, RawQuery(query): RawQuery) -> Response {
    let params = match read_params(&headers, query.as_deref(), PATH_KEYS) {
        Ok(params) => params,
        Err(refusal) => return refusal,
    };
    let id = text(&params, "id");
    if id.is_empty() {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({ "error": "id is required" }));
    }
    answer(&state, CHANGES_PATH, fetch_changes(&state.db, &id).await)
}

async fn trace(State(state): State<AppState>, headers: HeaderMap, RawQuery(query): RawQuery) -> Response {
    let params = match read_params(&headers, query.as_deref(), PATH_KEYS) {
        Ok(params) => params,
        Err(refusal) => return refusal,
    };
    let id = text(&params, "id");
    if id.is_empty() {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({ "error": "id is required" }));
    }
    answer(&state, TRACE_PATH, fetch_trace(&state.db, &id).await)
}

async fn reads(State(state): State<AppState>, headers: HeaderMap, RawQuery(query): RawQuery) -> Response {
    let params = match read_params(&headers, query.as_deref(), PATH_KEYS) {
        Ok(params) => params,
        Err(refusal) => return refusal,
    };
    let (resource, source) = (text(&params, "resource_id"), text(&params, "source"));
    if resource.is_empty() && source.is_empty() {
        let refusal = json!({ "error": "resource_id or source is required" });
        return json_no_store_status(StatusCode::BAD_REQUEST, refusal);
    }
    let limit = query_usize(&params, "limit").unwrap_or(50).clamp(1, 100);
    let before = params.get("before").and_then(|v| v.parse::<i64>().ok());
    answer(&state, READS_PATH, fetch_reads(&state.db, &resource, &source, before, limit).await)
}

async fn settings(State(state): State<AppState>, headers: HeaderMap, RawQuery(query): RawQuery) -> Response {
    let params = match read_params(&headers, query.as_deref(), PATH_KEYS) {
        Ok(params) => params,
        Err(refusal) => return refusal,
    };
    let resource = text(&params, "resource_id");
    if resource.is_empty() {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({ "error": "resource_id is required" }));
    }
    let limit = query_usize(&params, "limit").unwrap_or(20).clamp(1, 100);
    answer(&state, SETTINGS_PATH, fetch_setting_history(&state.db, &resource, limit).await)
}

async fn original(State(state): State<AppState>, headers: HeaderMap, RawQuery(query): RawQuery) -> Response {
    let params = match read_params(&headers, query.as_deref(), PATH_KEYS) {
        Ok(params) => params,
        Err(refusal) => return refusal,
    };
    let id = text(&params, "id");
    if id.is_empty() {
        return json_no_store_status(StatusCode::BAD_REQUEST, json!({ "error": "id is required" }));
    }
    answer(&state, ORIGINAL_PATH, fetch_original(&state.db, &id).await)
}
