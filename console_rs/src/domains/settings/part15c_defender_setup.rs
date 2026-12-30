// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Turning on one Defender for Cloud plan in one subscription. The page may send only the bodies of
//! this module, and may turn a plan off again only where the record says that FDAI turned it on.

use serde_json::{json, Value};

pub(super) const NAME: &str = "defender-plan";
pub(super) const API: &str = "2024-01-01";
pub(super) const SUFFIX: &str = "/providers/Microsoft.Security/pricings";
pub(super) const RECORD_PREFIX: &str = "settings:logs:defender:";

/// `(plan, sub-plan)`. The plan for APIs is missing, because its price depends on a size that somebody
/// has to choose in the Azure portal.
const PLANS: [(&str, Option<&str>); 12] = [
    ("AppServices", None),
    ("Arm", Some("PerSubscription")),
    ("StorageAccounts", Some("DefenderForStorageV2")),
    ("KeyVaults", Some("PerKeyVault")),
    ("AI", None),
    ("VirtualMachines", Some("P2")),
    ("CloudPosture", None),
    ("SqlServers", None),
    ("OpenSourceRelationalDatabases", None),
    ("SqlServerVirtualMachines", None),
    ("Containers", None),
    ("CosmosDbs", None),
];

fn turn_on(name: &str, sub_plan: Option<&str>) -> Value {
    let mut properties = json!({ "pricingTier": "Standard" });
    if let Some(sub_plan) = sub_plan {
        properties["subPlan"] = json!(sub_plan);
    }
    if name == "StorageAccounts" {
        // The scan of uploaded files is charged by the amount of data, so it is never turned on here.
        properties["extensions"] = json!([
            { "name": "OnUploadMalwareScanning", "isEnabled": "False" },
            { "name": "SensitiveDataDiscovery", "isEnabled": "True" }
        ]);
    }
    json!({ "properties": properties })
}

/// What the page sends to turn on each plan, and to turn a plan off again.
pub(super) fn bodies() -> Value {
    let on: serde_json::Map<String, Value> = PLANS.iter().map(|(name, sub)| ((*name).to_string(), turn_on(name, *sub))).collect();
    json!({ "on": on, "off": off() })
}

fn off() -> Value {
    json!({ "properties": { "pricingTier": "Free" } })
}

pub(super) fn is_plan(name: &str) -> bool {
    PLANS.iter().any(|(known, _)| *known == name)
}

/// Adds to each subscription what Core calculated for its plans, and which plans FDAI turned on.
pub(super) fn with_costs(mut targets: Vec<Value>, report: Option<&Value>, records: &[Value]) -> Vec<Value> {
    for target in &mut targets {
        let id = target["path"].as_str().and_then(|p| p.split('/').nth(2)).unwrap_or_default().to_ascii_lowercase();
        let plans = report.and_then(|r| r["plans"].as_array()).into_iter().flatten().filter(|p| p["name"].as_str().is_some_and(is_plan));
        let costs: Vec<Value> = plans
            .filter_map(|plan| {
                let mut row = plan["subscriptions"].as_array()?.iter().find(|s| s["id"].as_str().is_some_and(|s| s.eq_ignore_ascii_case(&id)))?.clone();
                for key in ["name", "unit", "unit_usd"] {
                    row[key] = plan[key].clone();
                }
                Some(row)
            })
            .collect();
        let of_target = records.iter().filter(|r| r["scope"].as_str().is_some_and(|s| s.eq_ignore_ascii_case(&id)));
        target["records"] = of_target.cloned().collect();
        target["plans"] = json!(costs);
        target["scope"] = json!(id);
    }
    targets
}

/// Whether FDAI turned the plan on, after this step. A failed step leaves it as it was before the step.
pub(super) fn made_after(phase: &str, before: Option<&Value>) -> bool {
    match phase {
        "undone" => false,
        "failed" => before.is_some_and(|b| b["phase"] == "undo_started"),
        _ => true,
    }
}

/// Whether a request reads a plan of a planned subscription, turns one on, or takes back what FDAI turned on.
pub(super) fn allowed(targets: &[Value], method: &str, path: &str, body: &Value) -> bool {
    let known = targets.iter().find_map(|t| Some((t, path.strip_prefix(t["path"].as_str()?)?.strip_prefix('/')?)));
    let Some((target, (name, sub_plan))) = known.and_then(|(t, name)| Some((t, *PLANS.iter().find(|(known, _)| *known == name)?))) else {
        return false;
    };
    let made = || target["records"].as_array().into_iter().flatten().any(|r| r["plan"] == name && r["made"] == true);
    match method {
        "GET" => true,
        "PUT" => *body == turn_on(name, sub_plan) || (*body == off() && made()),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUB: &str = "00000000-0000-0000-0000-00000000000a";

    fn targets(records: &[Value]) -> Vec<Value> {
        let report = json!({ "plans": [
            { "name": "KeyVaults", "unit": "resource", "unit_usd": 0.25, "subscriptions": [{ "id": SUB, "on": false, "usd": 0.5 }] },
            { "name": "Api", "unit": "subscription_from", "unit_usd": 200, "subscriptions": [{ "id": SUB, "on": false }] }
        ] });
        with_costs(vec![json!({ "path": format!("/subscriptions/{SUB}{SUFFIX}") })], Some(&report), records)
    }

    #[test]
    fn a_plan_is_turned_off_only_where_fdai_turned_it_on() {
        let made = json!({ "scope": SUB, "plan": "KeyVaults", "made": true });
        let path = |name: &str| format!("/subscriptions/{SUB}{SUFFIX}/{name}");
        let on = turn_on("KeyVaults", Some("PerKeyVault"));
        let new = targets(&[]);
        assert_eq!(new[0]["plans"], json!([{ "id": SUB, "on": false, "usd": 0.5, "name": "KeyVaults", "unit": "resource", "unit_usd": 0.25 }]));
        assert!(allowed(&new, "GET", &path("KeyVaults"), &Value::Null) && allowed(&new, "PUT", &path("KeyVaults"), &on));
        assert!(allowed(&targets(std::slice::from_ref(&made)), "PUT", &path("KeyVaults"), &off()));
        for (method, path, body) in [
            ("PUT", path("KeyVaults"), off()),
            ("PUT", path("StorageAccounts"), on.clone()),
            ("PUT", path("Api"), json!({ "properties": { "pricingTier": "Standard" } })),
            ("PUT", path("KeyVaults").replace("000a/", "000b/"), on.clone()),
            ("PUT", format!("{}/x", path("KeyVaults")), on.clone()),
            ("DELETE", path("KeyVaults"), Value::Null),
        ] {
            assert!(!allowed(&new, method, &path, &body), "{method} {path} {body}");
        }
        let other = targets(&[made]);
        assert!(!allowed(&other, "PUT", &path("AppServices"), &off()));
    }

    #[test]
    fn a_failed_undo_can_be_tried_again() {
        let row = |phase: &str| json!({ "phase": phase });
        assert!(made_after("started", None) && made_after("applied", Some(&row("started"))));
        assert!(!made_after("failed", Some(&row("started"))) && !made_after("undone", Some(&row("undo_started"))));
        assert!(made_after("failed", Some(&row("undo_started"))));
    }
}
