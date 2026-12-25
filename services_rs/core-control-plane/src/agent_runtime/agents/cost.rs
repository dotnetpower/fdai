//! What a proposed change does to a resource and to its monthly cost.

use super::super::store::json_literal;
use super::*;
use fdai_agents::change::{self, Change};
use fdai_agents::cost::{monthly_change, Size};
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
    Ok(rows.first().map(|row| {
        (serde_json::from_str(cell(row, 0)).unwrap_or(Value::Null), cell(row, 1).to_string())
    }))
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
    let (row, location) = inventory_row(tx, resource).await?.unwrap_or_default();
    let mut preview = json!({"subject": change.subject()});
    let Some(from) = change.observed(&row) else {
        return Ok(preview);
    };
    let Ok(Some(to)) = change.goal(&from) else {
        return Ok(preview);
    };
    let mut hourly = None;
    if matches!(change, Change::Capacity { .. } | Change::Power { .. }) {
        if let Some(size) = Size::of(resource, &location, &row) {
            hourly = shared_setting(tx, &price_key(&size)).await?.and_then(|p| p["usd"].as_f64());
        }
    }
    preview["monthly_usd"] = json!(monthly_change(&change, &from, &to, hourly));
    preview["from"] = from;
    preview["to"] = to;
    Ok(preview)
}

/// One sentence about the change and one about its cost.
pub(super) fn describe(preview: &Value) -> String {
    let runs = text(preview, "runs");
    if !runs.is_empty() {
        return format!(" Runs {runs} once. Nothing can undo what a task did.");
    }
    let subject = text(preview, "subject");
    if subject.is_empty() {
        return String::new();
    }
    let plain = |value: &Value| match value {
        Value::Null => String::from("nothing"),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    let change = match preview.get("to") {
        Some(to) => format!(" Changes {subject} from {} to {}.", plain(&preview["from"]), plain(to)),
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
               IN ('compute.vm', 'compute.vm-scale-set', 'app-service-plan')) AS known \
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
