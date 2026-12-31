// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The addresses that each integration needs in the firewall, and a test of them on request.
//!
//! The list is `fdai_contracts::firewall_needs`, the same one that the installer puts into its
//! firewall request, so an integration that is turned on later names the same addresses.

use super::{settings_auth_error_response, settings_json_response, verify_settings_mutation_auth};
use crate::AppState;
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::{get, post},
    Json, Router,
};
use fdai_contracts::firewall_needs::{self, FirewallFeature, FEATURES};
use fdai_http_runtime::outbound_paths::check_once;
use serde::Deserialize;
use serde_json::{json, Value};

const PANEL: &str = "settings-integrations";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckRequest {
    feature: String,
    /// The real server behind a wildcard of the feature, for example from an address that was just pasted.
    #[serde(default)]
    host: Option<String>,
}

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/settings/firewall-needs", get(api_firewall_needs))
        .route("/api/v1/settings/firewall-needs/check", post(api_check))
}

fn feature_json(f: &FirewallFeature) -> Value {
    let text = |(ko, en): firewall_needs::Text| json!({ "ko": ko, "en": en });
    json!({
        "id": f.id,
        "name": text(f.name),
        "purpose": text(f.purpose),
        "hosts": f.hosts,
        "ports": f.ports,
        "own_address": text(f.own_address),
        "alternative": text(f.alternative),
        "inbound": text(f.inbound),
        "testable": testable(f).len(),
    })
}

/// A wildcard names no single server, and only TCP 443 is tested.
fn testable(f: &FirewallFeature) -> Vec<&'static str> {
    if f.ports != "TCP 443" {
        return Vec::new();
    }
    f.hosts.iter().copied().filter(|host| !host.contains('*')).collect()
}

async fn api_firewall_needs() -> Response {
    let features: Vec<Value> = FEATURES.iter().map(feature_json).collect();
    settings_json_response(StatusCode::OK, json!({ "features": features, "network": network() }))
}

/// Where FDAI runs, so that the screen can say whether somebody has to open a firewall.
fn network() -> &'static str {
    if !fdai_contracts::runtime_settings::is_deployed_venue() {
        "this_computer"
    } else if std::env::var("FDAI_NETWORK_MODE").is_ok_and(|mode| mode.trim() == "full-private") {
        "private"
    } else {
        "azure"
    }
}

/// The servers to test. A named host must belong to a wildcard of the feature, so that nobody can
/// use this test to reach any other address.
fn hosts_to_test(f: &FirewallFeature, named: Option<&str>) -> Option<Vec<String>> {
    let Some(host) = named.map(|h| h.trim().to_ascii_lowercase()).filter(|h| !h.is_empty()) else {
        return Some(testable(f).into_iter().map(String::from).collect());
    };
    let plain = host.len() <= 253 && host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'));
    (plain && f.hosts.iter().any(|pattern| firewall_needs::covers(pattern, &host))).then(|| vec![host])
}

/// Connects to the addresses of one feature.
async fn api_check(State(state): State<AppState>, headers: HeaderMap, Json(req): Json<CheckRequest>) -> Response {
    if let Err((status, code)) = verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await {
        return settings_auth_error_response(PANEL, status, code);
    }
    let Some(feature) = firewall_needs::feature(&req.feature) else {
        return settings_json_response(StatusCode::NOT_FOUND, json!({ "error": "unknown_feature", "panel": PANEL }));
    };
    let Some(hosts) = hosts_to_test(feature, req.host.as_deref()) else {
        return settings_json_response(StatusCode::BAD_REQUEST, json!({ "error": "host_not_in_feature", "panel": PANEL }));
    };
    let results = futures_util::future::join_all(hosts.iter().map(|host| check_once(host, 443))).await;
    let items: Vec<Value> = hosts
        .iter()
        .zip(results)
        .map(|(host, result)| json!({ "host": host, "port": 443, "open": result.is_ok(), "cause": result.err() }))
        .collect();
    settings_json_response(StatusCode::OK, json!({ "feature": feature.id, "items": items }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_single_https_addresses_are_tested() {
        let hosts = |id: &str| testable(firewall_needs::feature(id).unwrap());
        assert_eq!(hosts("telegram"), ["api.telegram.org"]);
        assert!(hosts("teams").is_empty(), "wildcards name no server");
        assert!(hosts("azure-alerts").is_empty() && hosts("mail-smtp").is_empty());
    }

    #[test]
    fn a_named_server_must_belong_to_the_feature() {
        let teams = firewall_needs::feature("teams").unwrap();
        let named = |host| hosts_to_test(teams, Some(host));
        assert_eq!(named("Default1.ab.environment.api.powerplatform.com"), Some(vec![String::from("default1.ab.environment.api.powerplatform.com")]));
        for host in ["10.0.0.4", "evil.example.com", "api.powerplatform.com.evil.example", "x/.api.powerplatform.com", "a@b.logic.azure.com"] {
            assert_eq!(named(host), None, "{host}");
        }
        assert_eq!(hosts_to_test(teams, None), Some(vec![]));
        assert_eq!(hosts_to_test(firewall_needs::feature("telegram").unwrap(), Some(" ")), Some(vec![String::from("api.telegram.org")]));
    }

    /// The screen looks these up by id, so a renamed feature must not leave a connection without its addresses.
    #[test]
    fn every_feature_on_the_integrations_screen_exists() {
        let script = include_str!("../../../templates/settings/scripts/00i-firewall-needs.js");
        let (_, map) = script.split_once("const FEATURES_OF = {").unwrap();
        let (map, _) = map.split_once("};").unwrap();
        let ids: Vec<&str> = map.split('[').skip(1).flat_map(|v| v.split(']').next().unwrap().split(',')).map(|v| v.trim().trim_matches('"')).collect();
        assert!(ids.len() >= 9, "{ids:?}");
        for id in ids {
            assert!(firewall_needs::feature(id).is_some(), "{id}");
        }
    }
}
