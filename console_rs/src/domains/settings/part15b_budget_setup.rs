// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Budgets of the monitored subscriptions. FDAI makes one budget in each and touches no other.

use serde_json::{json, Value};

pub(super) const NAME: &str = "fdai-console-budget";
pub(super) const API: &str = "2024-08-01";
pub(super) const SUFFIX: &str = "/providers/Microsoft.Consumption/budgets";
const COST_SUFFIX: &str = "/providers/Microsoft.CostManagement/query";
const MAX_PEOPLE: usize = 20;
/// Azure takes at most five notifications for one budget.
const MAX_NOTIFICATIONS: usize = 5;

/// The one question about cost that the page may ask: the total of last month.
pub(super) fn cost_question() -> Value {
    json!({
        "type": "ActualCost", "timeframe": "TheLastMonth",
        "dataset": { "granularity": "None", "aggregation": { "total": { "name": "Cost", "function": "Sum" } } }
    })
}

pub(super) fn with_cost_paths(mut targets: Vec<Value>) -> Vec<Value> {
    for target in &mut targets {
        let cost = target["path"].as_str().and_then(|p| p.strip_suffix(SUFFIX)).map(|scope| format!("{scope}{COST_SUFFIX}"));
        target["cost_path"] = json!(cost);
    }
    targets
}

/// Whether a request reads the budgets of a planned subscription, or changes only the one of FDAI.
pub(super) fn allowed(targets: &[Value], method: &str, path: &str, body: &Value) -> bool {
    if method == "POST" {
        return *body == cost_question() && targets.iter().any(|t| t["cost_path"] == path);
    }
    let rest = targets.iter().filter_map(|t| path.strip_prefix(t["path"].as_str()?)).find(|rest| rest.is_empty() || rest.starts_with('/'));
    match (method, rest) {
        ("GET", Some("")) => true,
        ("GET" | "DELETE", Some(rest)) => rest.strip_prefix('/') == Some(NAME),
        ("PUT", Some(rest)) => rest.strip_prefix('/') == Some(NAME) && only_sends_mail(body),
        _ => false,
    }
}

/// A monthly budget that tells people by e-mail. An action group could start a program, so it is refused.
fn only_sends_mail(body: &Value) -> bool {
    let budget = &body["properties"];
    let notifications = budget["notifications"].as_object();
    budget["category"] == "Cost"
        && budget["timeGrain"] == "Monthly"
        && budget.get("filter").is_none()
        && budget["amount"].as_f64().is_some_and(|n| (1.0..=1e9).contains(&n))
        && notifications.is_some_and(|all| {
            (1..=MAX_NOTIFICATIONS).contains(&all.len())
                && all.values().all(|n| {
                    n.get("contactGroups").is_none()
                        && n["contactEmails"].as_array().is_some_and(|to| {
                            (1..=MAX_PEOPLE).contains(&to.len()) && to.iter().all(|m| m.as_str().is_some_and(|m| m.contains('@') && m.len() <= 254))
                        })
                })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_own_budget_of_a_planned_subscription_can_be_changed() {
        let base = format!("/subscriptions/00000000-0000-0000-0000-000000000001{SUFFIX}");
        let targets = with_cost_paths(vec![json!({ "path": base })]);
        let ask = |method: &str, path: &str, body: &Value| allowed(&targets, method, path, body);
        let good = json!({ "properties": { "category": "Cost", "timeGrain": "Monthly", "amount": 100,
            "notifications": { "a": { "contactEmails": ["ops@example.com"] } } } });
        let ours = format!("{base}/{NAME}");
        let cost = base.replace(SUFFIX, COST_SUFFIX);
        assert!(ask("GET", &base, &Value::Null) && ask("PUT", &ours, &good) && ask("DELETE", &ours, &Value::Null));
        assert!(ask("POST", &cost, &cost_question()));

        let changed = |pointer: &str, value: Value| {
            let mut body = good.clone();
            *body.pointer_mut(pointer).unwrap() = value;
            body
        };
        let program = json!({ "contactEmails": ["ops@example.com"], "contactGroups": ["/subscriptions/x"] });
        for (method, path, body) in [
            ("DELETE", format!("{base}/theirs"), Value::Null),
            ("DELETE", format!("{ours}-2"), Value::Null),
            ("DELETE", base.clone(), Value::Null),
            ("PUT", format!("{base}/theirs"), good.clone()),
            ("PUT", ours.replace("0001/", "0002/"), good.clone()),
            ("PUT", ours.clone(), changed("/properties/amount", json!(0))),
            ("PUT", ours.clone(), changed("/properties/notifications/a", program)),
            ("PUT", ours.clone(), changed("/properties/notifications", json!({}))),
            ("POST", cost.clone(), json!({ "type": "Usage" })),
            ("POST", ours.clone(), cost_question()),
        ] {
            assert!(!ask(method, &path, &body), "{method} {path} {body}");
        }
    }
}
