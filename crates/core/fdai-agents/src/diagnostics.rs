// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Sending the logs of a resource to a Log Analytics workspace.
//!
//! FDAI makes one setting with its own name and never touches another one. It sends only the logs that
//! tell who changed or read what and what went wrong, because Azure charges for the amount of logs. A
//! SQL database also needs its audit turned on, so the same change does both.

use crate::change::azure_type;
use serde_json::{json, Value};

pub const ENABLE: &str = "remediate.enable-diagnostic-settings";
/// The parameter with the workspace, in the form that the inventory uses. Core fills it in.
pub const WORKSPACE: &str = "workspace";
/// The setting that FDAI makes.
pub const SETTING: &str = "fdai-logs";

pub const WORKSPACES: &str = "microsoft.operationalinsights/workspaces";
const SQL_DATABASE: &str = "microsoft.sql/servers/databases";
const AUDIT_LOG: &str = "SQLSecurityAuditEvents";

/// Where below the resource its logs belong, and which of them to send. `None` for a type without a rule.
#[must_use]
pub fn logs(kind: &str) -> Option<(&'static str, &'static [&'static str])> {
    Some(match kind {
        // Reads are the bulk of the work of an account.
        "microsoft.storage/storageaccounts" => ("/blobServices/default", &["StorageWrite", "StorageDelete"]),
        "microsoft.keyvault/vaults" => ("", &["AuditEvent"]),
        // The full audit log of a cluster also holds every read of its own parts.
        "microsoft.containerservice/managedclusters" => ("", &["kube-audit-admin", "guard"]),
        "microsoft.dbforpostgresql/flexibleservers" => ("", &["PostgreSQLLogs"]),
        SQL_DATABASE => ("", &["Errors", "Timeouts", "Deadlocks", "Blocks"]),
        _ => return None,
    })
}

/// Whether the audit of this type is a setting of its own.
#[must_use]
pub fn has_audit(kind: &str) -> bool {
    kind == SQL_DATABASE
}

/// The workspace that the parameters name.
///
/// # Errors
/// Returns a stable code when it names something else.
pub fn destination(parameters: &Value) -> Result<String, &'static str> {
    let named = parameters[WORKSPACE].as_str().filter(|id| azure_type(id) == WORKSPACES);
    named.map(String::from).ok_or("the_logs_need_a_workspace")
}

/// What the resource shows, from the names of its settings that reach a workspace. `audit` is `None`
/// for a type without one.
#[must_use]
pub fn state<'a>(names: impl Iterator<Item = &'a str>, audit: Option<bool>) -> Value {
    let (mut own, mut others) = (false, false);
    for name in names {
        if name.eq_ignore_ascii_case(SETTING) {
            own = true;
        } else {
            others = true;
        }
    }
    let mut value = json!({"fdai": own, "others": others});
    if let Some(audit) = audit {
        value["audit"] = json!(audit);
    }
    value
}

/// What is missing, or `None` when a workspace gets the logs already.
#[must_use]
pub fn goal(current: &Value) -> Option<Value> {
    if current["audit"] == false {
        return Some(json!({"fdai": true, "audit": true}));
    }
    (current["fdai"] != true && current["others"] != true).then(|| json!({"fdai": true}))
}

/// The value that an undo writes. Settings of others are none of our business.
#[must_use]
pub fn restored(before: &Value) -> Value {
    let mut value = json!({"fdai": before["fdai"]});
    if let Some(audit) = before.get("audit") {
        value["audit"] = audit.clone();
    }
    value
}

/// The setting to write.
#[must_use]
pub fn setting(kind: &str, workspace: &str, with_audit: bool) -> Value {
    let wanted = logs(kind).map_or(&[] as &[&str], |(_, wanted)| wanted);
    let audit = (with_audit && has_audit(kind)).then_some(AUDIT_LOG);
    let logs: Vec<Value> =
        wanted.iter().copied().chain(audit).map(|name| json!({"category": name, "enabled": true})).collect();
    json!({"properties": {"workspaceId": workspace, "logs": logs}})
}

/// The names of the settings that send at least one log to a workspace, from Azure's list.
#[must_use]
pub fn routed(settings: &[Value]) -> Vec<String> {
    let reaches = |one: &&Value| {
        let filled = one["properties"]["workspaceId"].as_str().is_some_and(|id| !id.trim().is_empty());
        let on = |log: &Value| log["enabled"] == true;
        filled && one["properties"]["logs"].as_array().is_some_and(|logs| logs.iter().any(on))
    };
    settings.iter().filter(reaches).filter_map(|one| one["name"].as_str().map(String::from)).collect()
}

/// The value for people. `workspace` is the one that the change names.
#[must_use]
pub fn in_words(value: &Value, workspace: &str) -> String {
    let name = workspace.rsplit('/').next().unwrap_or("");
    let logs = if value["fdai"] == true {
        format!("sent to the workspace {name}, charged by amount")
    } else if value["others"] == true {
        String::from("sent by another setting")
    } else {
        String::from("not sent")
    };
    match value["audit"].as_bool() {
        Some(true) => format!("{logs}, audit on"),
        Some(false) => format!("{logs}, audit off"),
        None => logs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_resource_whose_logs_already_arrive_stays_as_it_is() {
        let now = |names: &[&str], audit| state(names.iter().copied(), audit);
        assert_eq!(goal(&now(&[], None)), Some(json!({"fdai": true})));
        assert_eq!(goal(&now(&["by-policy"], None)), None);
        assert_eq!(goal(&now(&["FDAI-logs"], None)), None);
        // A database without its audit needs both, also when other logs already arrive.
        assert_eq!(goal(&now(&["by-policy"], Some(false))), Some(json!({"fdai": true, "audit": true})));
        assert_eq!(goal(&now(&[], Some(true))), Some(json!({"fdai": true})));
        assert_eq!(goal(&now(&["by-policy"], Some(true))), None);
    }

    #[test]
    fn an_undo_removes_only_what_fdai_added() {
        assert_eq!(restored(&json!({"fdai": false, "others": true})), json!({"fdai": false}));
        assert_eq!(restored(&json!({"fdai": false, "others": false, "audit": true})), json!({"fdai": false, "audit": true}));
    }

    #[test]
    fn only_a_setting_that_reaches_a_workspace_counts() {
        let one = |name: &str, workspace: Value, on: bool| {
            json!({"name": name, "properties": {"workspaceId": workspace, "logs": [{"category": "x", "enabled": on}]}})
        };
        let all = [one("a", json!("/w"), true), one("b", Value::Null, true), one("c", json!("/w"), false)];
        assert_eq!(routed(&all), ["a"]);
    }

    #[test]
    fn a_database_sends_its_audit_only_when_the_change_turns_it_on() {
        let names = |with: bool| setting(SQL_DATABASE, "/w", with)["properties"]["logs"].as_array().map_or(0, Vec::len);
        assert_eq!((names(false), names(true)), (4, 5));
        assert_eq!(destination(&json!({"workspace": "scope-1/providers/microsoft.sql/servers/x"})), Err("the_logs_need_a_workspace"));
    }
}
