// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Recovery objectives. Heimdall compares the age of the newest backup of a resource with the time
//! whose data an owner accepts to lose, and reports a backup that is too old.

use super::*;
use crate::azure_inventory_observer::recovery_points::RECOVERY_POINTS_KEY;
use fdai_agents::spec::topic;
use fdai_http_runtime::serde_json::{self, json};
use std::collections::BTreeSet;

pub(crate) const RECOVERY_KEY: &str = "agents:rpo:";
const HOUR_MS: i64 = 3_600_000;
/// An older list says nothing about the backups of today.
const LIST_LASTS_MS: i64 = 6 * HOUR_MS;
/// An owner chooses from this many resources without an objective.
const CANDIDATES: usize = 200;

pub(super) async fn check(tx: &mut AgentTx<'_>) -> Result<(), String> {
    let rows = tx
        .sql(&format!("SELECT value::text FROM state_kv WHERE key = '{RECOVERY_POINTS_KEY}'"))
        .await?;
    let list: Value = rows.first().and_then(|row| serde_json::from_str(cell(row, 0)).ok()).unwrap_or_default();
    let now_ms = tx.now_s * 1_000;
    let fresh = list["read_ms"].as_i64().is_some_and(|read| read + LIST_LASTS_MS > now_ms);
    let points = list["points"].as_object().filter(|_| fresh);
    let goals = tx
        .sql(&format!(
            "SELECT substr(key, {}), value->>'target' FROM state_kv WHERE starts_with(key, '{RECOVERY_KEY}')",
            RECOVERY_KEY.len() + 1
        ))
        .await?;
    let mut kept = BTreeSet::new();
    for row in &goals {
        let resource = cell(row, 0);
        let limit_hours = cell(row, 1).parse::<f64>().ok();
        let point = points.and_then(|points| points.get(resource));
        compare(tx, resource, limit_hours, point, now_ms).await?;
        kept.insert(format!("rpo:{resource}"));
    }
    for (resource, point) in points.into_iter().flatten().take(CANDIDATES) {
        if kept.insert(format!("rpo:{resource}")) {
            compare(tx, resource, None, Some(point), now_ms).await?;
        }
    }
    for (key, _) in tx.states("rpo:", 10_000).await? {
        if !kept.contains(&key) {
            tx.delete_state(&key).await?;
        }
    }
    Ok(())
}

/// `point` is missing when the resource is in no list, and null when it has no recovery point.
async fn compare(
    tx: &mut AgentTx<'_>,
    resource: &str,
    limit_hours: Option<f64>,
    point: Option<&Value>,
    now_ms: i64,
) -> Result<(), String> {
    let age_hours = point.and_then(Value::as_i64).map(|at| (now_ms - at).max(0) as f64 / HOUR_MS as f64);
    let state = match (point, age_hours, limit_hours) {
        (None, ..) | (.., None) => "not_measured",
        (_, Some(age), Some(limit)) if age <= limit => "kept",
        _ => "too_old",
    };
    let key = format!("rpo:{resource}");
    let before = tx.state(&key).await?.unwrap_or(Value::Null);
    tx.set_state(
        &key,
        &json!({
            "measure": "recovery_point", "resource_ref": resource, "state": state,
            "age_hours": age_hours, "no_point": point.is_some_and(Value::is_null),
        }),
    )
    .await?;
    if state != "too_old" || text(&before, "state") == state {
        return Ok(());
    }
    let limit = limit_hours.unwrap_or(0.0);
    let reason = match age_hours {
        Some(age) => format!("The newest backup is {age:.0} hours old. The owner accepts the loss of {limit} hours"),
        None => format!("There is no recovery point. The owner accepts the loss of {limit} hours"),
    };
    let payload = super::heimdall::anomaly_payload(
        tx, resource, "", "recovery_point_too_old", "medium", &reason, "",
    )
    .await?;
    // The same old backup is reported once, also after a time without a list.
    let backup = point.and_then(Value::as_i64).map_or_else(
        || format!("none:{}", tx.now_s / (30 * 86_400)),
        |at| at.to_string(),
    );
    let key = format!("rpo:{resource}:{limit}:{backup}");
    let event = NewEvent::new(topic::ANOMALY, short_id("rpo", &key), key, payload);
    tx.publish(event.ordered_by(resource)).await.map(|_| ())
}
