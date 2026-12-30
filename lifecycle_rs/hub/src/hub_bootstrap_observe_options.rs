// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Read-only lists for the read-access scope of `/setup`: the resource groups that the operator can
//! select, and the scope that an existing installation already uses.
//!
//! Installing again starts from the scope of that installation, so a second run never widens the read
//! access by itself. Only Container Apps installations show their scope to Resource Graph.

use super::hub_discovery::{search_rows, subscription_ids, text, SEARCH_TIMEOUT_SECS};
use super::*;
use crate::hub_bootstrap_validation::validate_azure_resource_group;
use fdai_http_runtime::axum::extract::Query;

const GROUPS_QUERY: &str = "resourcecontainers
| where type =~ 'microsoft.resources/subscriptions/resourcegroups'
| project id, name, subscriptionId
| order by id asc";

#[derive(Debug, Deserialize)]
pub(super) struct ObserveOptionsQuery {
    /// Resource group that this setup installs into.
    #[serde(default)]
    resource_group: Option<String>,
}

/// `group` is validated, so it holds no quote.
fn installed_query(group: &str) -> String {
    format!(
        "resources
| where type =~ 'microsoft.app/containerapps' and resourceGroup =~ '{group}'
| mv-expand env = properties.template.containers[0].env
| where tostring(env.name) startswith 'FDAI_OBSERVE_'
| project id, key = tostring(env.name), value = tostring(env.value)
| order by id asc, key asc"
    )
}

/// The groups that the installer accepts. Azure allows a few names that it does not.
fn selectable_groups(rows: &[Value]) -> Vec<Value> {
    let mut found: Vec<(String, String)> = rows
        .iter()
        .filter_map(|row| {
            let name = validate_azure_resource_group(text(row, "/name")).ok()?;
            let id = text(row, "/subscriptionId").to_ascii_lowercase();
            (!id.is_empty()).then_some((id, name))
        })
        .collect();
    found.sort_by_cached_key(|(id, name)| (id.clone(), name.to_lowercase()));
    found.dedup();
    found.iter().map(|(id, name)| json!({"subscription_id": id, "name": name})).collect()
}

/// The scope that Core of an existing installation was given.
fn installed_scope(rows: &[Value]) -> Option<ObserveProfile> {
    let value = |key: &str| {
        let row = rows.iter().find(|row| text(row, "/key") == key);
        row.map(|row| text(row, "/value")).filter(|v| !v.is_empty())
    };
    let list = |key: &str| -> Vec<String> { value(key).map(|v| v.split(',').map(str::to_string).collect()).unwrap_or_default() };
    let scope = value("FDAI_OBSERVE_SCOPE")?;
    let targets = list("FDAI_OBSERVE_TARGETS");
    let parsed = match scope {
        "subscription" if !targets.is_empty() => ObserveProfile::parse(Some("selected"), None, &[], &targets),
        "rg" => ObserveProfile::parse(Some(scope), None, &list("FDAI_OBSERVE_RGS"), &[]),
        "management-group" => ObserveProfile::parse(Some(scope), value("FDAI_OBSERVE_MANAGEMENT_GROUP"), &[], &[]),
        _ => ObserveProfile::parse(Some(scope), None, &[], &[]),
    };
    parsed.ok()
}

type Rows = Result<(Vec<Value>, bool), &'static str>;

/// `installed_state` tells "no installation" apart from "could not be read".
fn build_options(groups: Rows, installed: Option<Rows>) -> Value {
    let (state, groups, truncated) = match groups {
        Ok((rows, truncated)) => ("ready", selectable_groups(&rows), truncated),
        Err(state) => (state, Vec::new(), false),
    };
    let (installed_state, installed) = match installed {
        None => ("none", None),
        Some(Err(state)) => (state, None),
        Some(Ok((rows, _))) => installed_scope(&rows).map_or(("none", None), |profile| ("ready", Some(profile))),
    };
    json!({
        "state": state,
        "truncated": truncated,
        "resource_groups": groups,
        "installed_state": installed_state,
        "installed": installed,
    })
}

/// `GET /setup/api/observe-options?resource_group=<name>`: reads Azure on every call.
pub(super) async fn handle_setup_api_observe_options(
    State(ctx): State<Arc<BootstrapContext>>,
    Query(query): Query<ObserveOptionsQuery>,
    headers: HeaderMap,
) -> Response {
    if let Err((status, code)) = check_bootstrap_request_origin(&headers, ctx.hub.remote_policy.is_remote_mode()) {
        return json_resp(status, &json!({"error": code}));
    }
    let group = match query.resource_group.as_deref().map(str::trim).filter(|g| !g.is_empty()) {
        None => None,
        Some(raw) => match validate_azure_resource_group(raw) {
            Ok(group) => Some(group),
            Err(_) => return json_resp(StatusCode::UNPROCESSABLE_ENTITY, &json!({"error": "invalid_resource_group"})),
        },
    };
    let unavailable = || json_resp(StatusCode::SERVICE_UNAVAILABLE, &json!({"error": "bootstrap_state_unavailable"}));
    let (subscriptions, target) = {
        let Ok(mut guard) = ctx.session.write() else { return unavailable() };
        sync_accounts_with_hub_entra(&mut guard, &ctx.hub);
        (subscription_ids(&guard), guard.target_subscription().0)
    };
    if subscriptions.is_empty() {
        return json_resp(StatusCode::OK, &build_options(Err("not_signed_in"), None));
    }
    let limit = std::time::Duration::from_secs(SEARCH_TIMEOUT_SECS);
    let installed = async {
        let (group, target) = (group?, target?);
        let query = installed_query(&group);
        Some(tokio::time::timeout(limit, search_rows(&query, &[target])).await.unwrap_or(Err("failed")))
    };
    let groups = async { tokio::time::timeout(limit, search_rows(GROUPS_QUERY, &subscriptions)).await.unwrap_or(Err("failed")) };
    let (groups, installed) = tokio::join!(groups, installed);
    let Ok(guard) = ctx.session.read() else { return unavailable() };
    if subscription_ids(&guard) != subscriptions {
        // Another account signed in meanwhile. Its operator must not see these names.
        return json_resp(StatusCode::CONFLICT, &json!({"error": "subscriptions_changed"}));
    }
    json_resp(StatusCode::OK, &build_options(groups, installed))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUB: &str = "00000000-0000-0000-0000-00000000000a";

    fn env(pairs: &[(&str, &str)]) -> Vec<Value> {
        pairs.iter().map(|(key, value)| json!({"id": "/app", "key": key, "value": value})).collect()
    }

    #[test]
    fn groups_are_sorted_and_names_that_the_installer_refuses_are_left_out() {
        let rows = [("rg-b", SUB), ("RG-a", SUB), ("rg x", SUB), ("rg-c", "")]
            .map(|(name, id)| json!({"name": name, "subscriptionId": id.to_uppercase()}));
        let body = build_options(Ok((rows.to_vec(), true)), None);
        assert_eq!(body["resource_groups"], json!([{"subscription_id": SUB, "name": "RG-a"}, {"subscription_id": SUB, "name": "rg-b"}]));
        assert_eq!((&body["state"], &body["truncated"], &body["installed_state"]), (&json!("ready"), &json!(true), &json!("none")));
    }

    #[test]
    fn an_existing_installation_gives_its_own_scope_back() {
        let scope = |pairs: &[(&str, &str)]| installed_scope(&env(pairs)).map(|p| p.cli_suffix());
        let targets = format!("{SUB}/rg-a");
        let cases = [
            (vec![("FDAI_OBSERVE_SCOPE", "rg")], " --observe-scope rg".to_string()),
            (vec![("FDAI_OBSERVE_RGS", "rg-a,rg-b"), ("FDAI_OBSERVE_SCOPE", "rg")], " --observe-scope rg --observe-rgs rg-a,rg-b".into()),
            (vec![("FDAI_OBSERVE_SCOPE", "subscription"), ("FDAI_OBSERVE_SCOPE_PINNED", "1")], " --observe-scope subscription".into()),
            (
                vec![("FDAI_OBSERVE_SCOPE", "subscription"), ("FDAI_OBSERVE_TARGETS", targets.as_str())],
                format!(" --observe-scope selected --observe-targets {targets}"),
            ),
            (
                vec![("FDAI_OBSERVE_MANAGEMENT_GROUP", "mg-a"), ("FDAI_OBSERVE_SCOPE", "management-group")],
                " --observe-scope management-group --observe-management-group mg-a".into(),
            ),
        ];
        for (pairs, expected) in cases {
            assert_eq!(scope(&pairs), Some(expected));
        }
        assert_eq!(scope(&[]), None);
        assert_eq!(scope(&[("FDAI_OBSERVE_SCOPE", "$(id)")]), None);
    }

    #[test]
    fn a_scope_that_cannot_be_read_is_not_reported_as_a_new_installation() {
        let body = build_options(Err("no_permission"), Some(Err("failed")));
        assert_eq!((&body["state"], &body["installed_state"], &body["installed"]), (&json!("no_permission"), &json!("failed"), &Value::Null));
    }
}
