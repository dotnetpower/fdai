// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Takes one role away from a managed identity, and gives the same one back.
//!
//! Only a role on the whole subscription counts, because that is what the rule reports. Which smaller role
//! the workload needs is known to its owner, so this never invents one.

use serde_json::{json, Map, Value};

pub const ACTION: &str = "remediate.right-size-role";
pub const IDENTITY: &str = "microsoft.managedidentity/userassignedidentities";
/// The name of the role assignment, which Azure keeps as a GUID.
pub const ASSIGNMENT: &str = "assignment";
pub const OWNER: &str = "8e3af657-a8ff-443c-a75c-2fe8c4bcb635";
/// Owner, Contributor, User Access Administrator, and the one that only gives roles.
pub const PRIVILEGED: &[&str] = &[
    OWNER,
    "b24988ac-6180-42a0-ab88-20f7382dd24c",
    "18d7d88d-d35e-4fb5-a5c3-7773c20a72d9",
    "f58310d9-a9f6-439a-9e8d-f62e7b41a168",
];

/// # Errors
/// Returns a stable code when the parameters name no role assignment.
pub fn assignment(parameters: &Value) -> Result<String, &'static str> {
    let name = parameters[ASSIGNMENT].as_str().unwrap_or("").trim().to_ascii_lowercase();
    let fits = name.len() == 36 && name.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
    fits.then_some(name).ok_or("assignment_missing_or_invalid")
}

fn last(path: &Value) -> String {
    path.as_str().and_then(|path| path.rsplit('/').next()).unwrap_or("").to_ascii_lowercase()
}

/// Whether the scope is the whole subscription.
fn is_whole_subscription(scope: &Value) -> bool {
    let parts: Vec<&str> = scope.as_str().unwrap_or("").trim_matches('/').split('/').collect();
    matches!(parts.as_slice(), [first, _] if first.eq_ignore_ascii_case("subscriptions"))
}

/// The roles of an identity that reach the whole subscription and can change everything in it, by the
/// name of the assignment. Each entry has the fields of Azure and a `name`.
#[must_use]
pub fn too_wide(assignments: &[Value], principal: &str) -> Vec<String> {
    // The inventory also says what a custom role allows.
    let everything = |one: &Value| {
        let actions = one["fdaiObservedSettings"]["role_actions"].as_array();
        actions.is_some_and(|all| all.iter().any(|action| action == "*"))
    };
    let fits = |one: &&Value| {
        one["principalId"].as_str().is_some_and(|id| id.eq_ignore_ascii_case(principal))
            && is_whole_subscription(&one["scope"])
            && (everything(one) || PRIVILEGED.contains(&last(&one["roleDefinitionId"]).as_str()))
    };
    assignments.iter().filter(fits).filter_map(|one| one["name"].as_str().map(str::to_ascii_lowercase)).collect()
}

/// One role assignment of an identity. `all` are the assignments of the subscription, each with a `name`.
#[must_use]
pub fn state(all: &[Value], assignment: &str, principal: &str) -> Value {
    let found = all.iter().find(|one| one["name"].as_str().is_some_and(|name| name.eq_ignore_ascii_case(assignment)));
    let Some(one) = found else {
        return json!({"role": null});
    };
    let role = last(&one["roleDefinitionId"]);
    let person = |one: &&Value| {
        last(&one["roleDefinitionId"]) == OWNER && is_whole_subscription(&one["scope"])
            && matches!(one["principalType"].as_str(), Some("User" | "Group"))
    };
    let mut kept = Map::new();
    for name in ["principalId", "principalType", "roleDefinitionId", "condition", "conditionVersion", "description"] {
        if !one[name].is_null() {
            kept.insert(name.to_string(), one[name].clone());
        }
    }
    json!({
        "role": role,
        "of_this_identity": one["principalId"].as_str().is_some_and(|id| id.eq_ignore_ascii_case(principal)),
        "on_the_subscription": is_whole_subscription(&one["scope"]),
        "people_still_own_it": role != OWNER || all.iter().any(|one| person(&one)),
        "_assignment": kept,
    })
}

/// # Errors
/// Returns a stable code when this role must stay.
pub fn goal(current: &Value) -> Result<Option<Value>, &'static str> {
    if current["role"].is_null() {
        return Ok(None);
    }
    for (fact, reason) in [
        ("of_this_identity", "the_role_belongs_to_somebody_else"),
        ("on_the_subscription", "the_role_does_not_cover_the_subscription"),
        ("people_still_own_it", "nobody_else_owns_the_subscription"),
    ] {
        if current[fact] != true {
            return Err(reason);
        }
    }
    if current["own"] == true {
        return Err("fdai_does_not_change_its_own_rights");
    }
    Ok(Some(json!({"role": null})))
}

#[must_use]
pub fn restored(before: &Value) -> Value {
    json!({"role": before["role"], "_assignment": before["_assignment"]})
}

#[must_use]
pub fn in_words(value: &Value) -> String {
    let name = match value["role"].as_str() {
        None => return String::from("not assigned"),
        Some(OWNER) => "Owner",
        Some(role) if role == PRIVILEGED[1] => "Contributor",
        Some(role) if role == PRIVILEGED[2] => "User Access Administrator",
        Some(role) if role == PRIVILEGED[3] => "Role Based Access Control Administrator",
        Some(_) => "a custom or smaller role",
    };
    format!("{name} on the whole subscription")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUB: &str = "/subscriptions/s";

    fn given(name: &str, principal: &str, kind: &str, role: &str, scope: &str) -> Value {
        json!({"name": name, "principalId": principal, "principalType": kind, "scope": scope,
            "roleDefinitionId": format!("{SUB}/providers/Microsoft.Authorization/roleDefinitions/{role}")})
    }

    #[test]
    fn a_role_goes_only_when_it_is_the_right_one_and_people_keep_the_subscription() {
        let owner = given("a1", "app", "ServicePrincipal", OWNER, SUB);
        let person = given("a2", "anna", "User", OWNER, SUB);
        let small = given("a3", "app", "ServicePrincipal", PRIVILEGED[1], "/subscriptions/s/resourceGroups/rg");
        let all = [owner.clone(), person, small];
        assert_eq!(goal(&state(&all, "A1", "APP")), Ok(Some(json!({"role": null}))));
        assert_eq!(goal(&state(&all, "a2", "app")), Err("the_role_belongs_to_somebody_else"));
        assert_eq!(goal(&state(&all, "a3", "app")), Err("the_role_does_not_cover_the_subscription"));
        assert_eq!(goal(&state(&[owner.clone()], "a1", "app")), Err("nobody_else_owns_the_subscription"));
        assert_eq!(goal(&state(&all, "a9", "app")), Ok(None));
        let mut own = state(&all, "a1", "app");
        own["own"] = json!(true);
        assert_eq!(goal(&own), Err("fdai_does_not_change_its_own_rights"));
        assert_eq!(too_wide(&all, "app"), ["a1"]);
        let mut custom = given("a4", "app", "ServicePrincipal", "own-role", SUB);
        assert!(too_wide(&[custom.clone()], "app").is_empty());
        custom["fdaiObservedSettings"] = json!({"role_actions": ["*"]});
        assert_eq!(too_wide(&[custom], "app"), ["a4"]);
        assert_eq!(restored(&state(&all, "a1", "app"))["_assignment"]["principalId"], "app");
        assert!(assignment(&json!({ASSIGNMENT: "00000000-0000-0000-0000-000000000001"})).is_ok());
        assert!(assignment(&json!({ASSIGNMENT: "../x"})).is_err() && assignment(&Value::Null).is_err());
    }
}
