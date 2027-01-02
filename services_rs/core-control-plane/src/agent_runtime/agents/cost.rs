// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What a proposed change does to a resource and to its monthly cost.

use super::super::store::json_literal;
use super::*;
use fdai_agents::change::{self, Change};
use fdai_agents::cost::{month_end, monthly_change, Size};
use fdai_agents::spec::topic;
use fdai_agents::waf_gateway;
use fdai_agents::workload::Workload;
use fdai_contracts::arm_scope::arm_scope;
use fdai_http_runtime::serde_json::{self, json};

const PRICES_PER_TICK: usize = 5;
const PRICE_LIFETIME_S: i64 = 7 * 24 * 3600;
/// A price that nobody could read is asked for again after this long.
const PRICE_RETRY_S: i64 = 6 * 3600;

fn price_key(size: &Size) -> String {
    format!("agents:price:{}", size.key())
}

/// The inventory row of a resource and its location.
pub(super) async fn inventory_row(
    tx: &mut AgentTx<'_>,
    resource: &str,
) -> Result<Option<(Value, String)>, String> {
    let rows = tx
        .sql(&format!(
            "SELECT (properties->'properties')::text, properties->>'location' \
             FROM ontology_resource WHERE id = {} AND object_type = 'Resource'",
            pg_quote_literal(resource)
        ))
        .await?;
    let Some(row) = rows.first() else {
        return Ok(None);
    };
    let mut known = serde_json::from_str(cell(row, 0)).unwrap_or(Value::Null);
    super::role_rights::add_to_row(tx, resource, &mut known).await?;
    Ok(Some((known, cell(row, 1).to_string())))
}

/// What another identity than the executor sees of a resource: its inventory row, or the app itself as
/// its cluster shows it now. `None` means that nobody could look.
pub(super) async fn seen(tx: &mut AgentTx<'_>, resource: &str) -> Result<Option<Value>, String> {
    let Some(app) = Workload::of(resource) else {
        let mut row = inventory_row(tx, resource).await?.map(|(row, _)| row);
        if let Some(network) = row.as_mut().map(|row| &mut row["properties"]) {
            if let Some(gateway) = waf_gateway::gateway_of(resource, network) {
                if let Some((gateway, _)) = inventory_row(tx, &gateway).await? {
                    waf_gateway::add_gateway(network, &gateway["properties"]);
                }
            }
        }
        return Ok(row);
    };
    let row = inventory_row(tx, app.cluster).await?;
    let subscription = row.as_ref().and_then(|(row, _)| row["subscriptionId"].as_str());
    let Some(cluster) = subscription.and_then(|subscription| arm_scope(app.cluster, subscription)) else {
        return Ok(None);
    };
    let ports = tx.ports.clone();
    match ports.clusters.app(&cluster, &app.path()).await {
        Ok(shown) => Ok(Some(shown)),
        Err(why) => {
            eprintln!("[agents] an app in a cluster could not be read: {why}");
            Ok(None)
        }
    }
}

/// Describes the change for the person who decides, as far as the inventory shows it.
pub(super) async fn preview(
    tx: &mut AgentTx<'_>,
    action: &str,
    resource: &str,
    parameters: &Value,
) -> Result<Value, String> {
    let Ok(Some(change)) = change::plan(action, resource, parameters) else {
        return Ok(Value::Null);
    };
    if matches!(change, Change::Task { .. }) {
        return Ok(json!({"runs": change.subject()}));
    }
    if matches!(change, Change::Restart { .. } | Change::Reboot { .. } | Change::Rollout { .. }) {
        return Ok(json!({"restarts": change.subject()}));
    }
    let (row, location) = inventory_row(tx, resource).await?.unwrap_or_default();
    let mut preview = json!({"subject": change.subject()});
    let Some(from) = change.observed(&row) else {
        return Ok(preview);
    };
    let Ok(Some(to)) = change.goal(&from) else {
        return Ok(preview);
    };
    let mut hourly = None;
    if matches!(change, Change::Capacity { .. } | Change::Power { .. } | Change::WafGateway { .. } | Change::Redundancy(_)) {
        if let Some(size) = Size::of(resource, &location, &row) {
            hourly = shared_setting(tx, &price_key(&size)).await?.and_then(|p| p["usd"].as_f64());
        }
    }
    preview["monthly_usd"] = json!(monthly_change(&change, &from, &to, hourly));
    preview["from"] = change.in_words(&from);
    preview["to"] = change.in_words(&to);
    Ok(preview)
}

/// What changes, from which value to which value.
pub(super) fn describe_change(subject: &str, from: &Value, to: &Value) -> String {
    let plain = |value: &Value| match value {
        Value::Null => String::from("nothing"),
        Value::String(text) => text.clone(),
        // The value of an app in a cluster also says whether an autoscaler decides.
        Value::Object(app) if app.contains_key("replicas") => app["replicas"].to_string(),
        other => other.to_string(),
    };
    format!("{subject} from {} to {}", plain(from), plain(to))
}

/// One sentence about the change and one about its cost.
pub(super) fn describe(preview: &Value) -> String {
    let runs = text(preview, "runs");
    if !runs.is_empty() {
        return format!(" Runs {runs} once. Nothing can undo what a task did.");
    }
    let restarts = text(preview, "restarts");
    if !restarts.is_empty() {
        return format!(" Replaces the {restarts} by new ones. Requests can fail for a short time. The monthly cost stays the same.");
    }
    let subject = text(preview, "subject");
    if subject.is_empty() {
        return String::new();
    }
    let change = match preview.get("to") {
        Some(to) => format!(" Changes {}.", describe_change(subject, &preview["from"], to)),
        None => format!(" Changes {subject}."),
    };
    let cost = match preview["monthly_usd"].as_f64() {
        Some(0.0) => String::from(" The monthly cost stays the same."),
        Some(usd) if usd > 0.0 => format!(" Costs about {usd:.0} USD more each month at list price."),
        Some(usd) => format!(" Costs about {:.0} USD less each month at list price.", -usd),
        None => String::from(" The change of the cost is not known."),
    };
    format!("{change}{cost}")
}

pub(crate) const BUDGET_KEY: &str = "agents:budget:";
const BUDGET_CHECK_S: i64 = 6 * 3600;

/// Compares the cost of this month with the budget that an owner set. A budget that is used up, or
/// that the month will exceed at this rate, is reported once each.
pub(super) async fn check_budgets(tx: &mut AgentTx<'_>) -> Result<(), String> {
    let last = tx.state("budget-check").await?.and_then(|value| value["at_s"].as_i64());
    if last.is_some_and(|at| at + BUDGET_CHECK_S > tx.now_s) {
        return Ok(());
    }
    tx.set_state("budget-check", &json!({"at_s": tx.now_s})).await?;
    // Yesterday can still be incomplete, so the month ends for this check the day before.
    let rows = tx
        .sql(&format!(
            "SELECT scope, currency, spent, to_char(last_day, 'YYYY-MM'), \
               extract(day FROM last_day)::int, \
               extract(day FROM date_trunc('month', last_day) + interval '1 month - 1 day')::int, \
               (SELECT value->>'monthly' FROM state_kv \
                WHERE key = '{BUDGET_KEY}' || scope || '|' || currency) \
             FROM (SELECT c.scope_id AS scope, c.currency, sum(o.amount) AS spent, \
                 max(c.event_day) AS last_day \
               FROM cost_observation_current c JOIN cost_observation o USING (observation_id) \
               WHERE c.event_day >= date_trunc('month', clock_timestamp() AT TIME ZONE 'UTC')::date \
                 AND c.event_day < (statement_timestamp() AT TIME ZONE 'UTC')::date - 1 \
               GROUP BY 1, 2) AS month ORDER BY 1, 2 LIMIT 200"
        ))
        .await?;
    for row in &rows {
        let (scope, currency, month) = (cell(row, 0), cell(row, 1), cell(row, 3));
        let spent: f64 = cell(row, 2).parse().map_err(|_| String::from("cost_amount_invalid"))?;
        let days = |index| cell(row, index).parse().unwrap_or(0);
        let expected = month_end(spent, days(4), days(5));
        let series = format!("{scope}|{currency}");
        let known = json!({
            "scope": scope, "currency": currency, "month": month, "spent": spent, "expected": expected,
        });
        tx.set_state(&format!("spend:{series}"), &known).await?;
        let Ok(budget) = cell(row, 6).parse::<f64>() else {
            continue;
        };
        let (state, reason) = if spent > budget {
            ("used_up", format!("The cost of {month} is {spent:.0} {currency}, over the budget of {budget:.0}"))
        } else if let Some(expected) = expected.filter(|expected| *expected > budget) {
            ("will_be_exceeded", format!(
                "At this rate, {month} costs {expected:.0} {currency}, over the budget of {budget:.0}"
            ))
        } else {
            continue;
        };
        let payload = json!({
            "kind": "budget", "state": state, "resource_ref": scope, "scope": scope,
            "currency": currency, "month": month, "amount": spent, "expected_amount": expected,
            "budget": budget, "direction": "increase", "severity": "high", "reason": reason,
        });
        let key = format!("budget:{series}:{month}:{state}:{budget}");
        let event = NewEvent::new(topic::COST_ANOMALY, short_id("budget", &key), key, payload);
        tx.publish(event.ordered_by(scope)).await?;
    }
    Ok(())
}

/// Njord keeps the list prices of the sizes in use, so a judgment never waits for the network.
pub(super) async fn on_tick(tx: &mut AgentTx<'_>) -> Result<u64, String> {
    let part = |path: &str| format!("properties->'properties'#>'{{{path}}}'");
    let rows = tx
        .sql(&format!(
            "SELECT min(id), location, size FROM (SELECT id, properties->>'location' AS location, \
               jsonb_build_object('sku', {}, 'properties', jsonb_build_object( \
                 'hardwareProfile', {}, 'reserved', {}, \
                 'storageProfile', jsonb_build_object('osDisk', jsonb_build_object('osType', {})), \
                 'virtualMachineProfile', jsonb_build_object('storageProfile', \
                   jsonb_build_object('osDisk', jsonb_build_object('osType', {})))))::text AS size, \
               properties->>'type' AS type \
             FROM ontology_resource WHERE object_type = 'Resource' AND properties->>'type' \
               IN ('compute.vm', 'compute.vm-scale-set', 'app-service-plan', 'network.vnet', 'postgresql-server')) AS known \
             GROUP BY type, location, size ORDER BY 1 LIMIT 500",
            part("sku"),
            part("properties,hardwareProfile"),
            part("properties,reserved"),
            part("properties,storageProfile,osDisk,osType"),
            part("properties,virtualMachineProfile,storageProfile,osDisk,osType"),
        ))
        .await?;
    let mut asked = 0;
    for row in &rows {
        let known: Value = serde_json::from_str(cell(row, 2)).unwrap_or(Value::Null);
        let Some(size) = Size::of(cell(row, 0), cell(row, 1), &known) else {
            continue;
        };
        let key = price_key(&size);
        let price = shared_setting(tx, &key).await?;
        let due = price.is_none_or(|price| {
            let lifetime = if price["usd"].is_null() { PRICE_RETRY_S } else { PRICE_LIFETIME_S };
            price["at_s"].as_i64().unwrap_or(0) + lifetime <= tx.now_s
        });
        if !due {
            continue;
        }
        if asked == PRICES_PER_TICK {
            return Ok(60);
        }
        asked += 1;
        let answer = tx.ports.clone().prices.ask(&size.filter()).await;
        let reachable = answer.is_ok();
        let usd = answer.ok().and_then(|answer| size.hourly_price(&answer));
        tx.sql(&format!(
            "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, now()) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = now()",
            pg_quote_literal(&key),
            json_literal(&json!({"usd": usd, "at_s": tx.now_s})),
        ))
        .await?;
        if !reachable {
            break;
        }
    }
    Ok(60)
}
