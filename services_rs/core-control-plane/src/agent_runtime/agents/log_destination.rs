// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The workspace that gets the logs of a resource.
//!
//! A rule is the same in every installation, so it cannot name the workspace. Forseti adds the one that
//! this installation reads first. Without one the change stays work for a person.

use super::super::store::{cell, AgentTx};
use super::forseti::judge_again;
use super::text;
use fdai_agents::change::azure_type;
use fdai_agents::diagnostics::{ENABLE, WORKSPACE, WORKSPACES};
use fdai_http_runtime::pg_adapter::pg_quote_literal;
use fdai_http_runtime::serde_json::{json, Value};

const KEY: &str = "log-destination";
const CHECK_S: i64 = 600;

/// The workspaces that this installation reads, the most important one first.
pub(crate) fn configured() -> Vec<String> {
    crate::mandatory_monitoring_observer::collectors::resolve_workspace_ids(|key| {
        fdai_contracts::runtime_settings::var(key).ok()
    })
}

/// Looks for the workspace now and then. When it is another one, the open findings about missing logs
/// are judged again, because their proposals name the earlier one or none.
pub(super) async fn follow(tx: &mut AgentTx<'_>) -> Result<(), String> {
    let known = tx.state(KEY).await?.unwrap_or(Value::Null);
    if known["at_s"].as_i64().is_some_and(|at| at + CHECK_S > tx.now_s) {
        return Ok(());
    }
    let ids = (tx.ports.log_workspaces)();
    let mut found = find(tx, &ids).await?;
    if found.is_none() && !ids.is_empty() {
        // The inventory can miss a resource for a while.
        found = known[WORKSPACE].as_str().map(String::from);
    }
    let changed = found.as_deref() != known[WORKSPACE].as_str();
    tx.set_state(KEY, &json!({"at_s": tx.now_s, WORKSPACE: found})).await?;
    if changed {
        judge_again(tx.client, ENABLE, None, "", &format!("logs-{}", tx.now_s)).await?;
    }
    Ok(())
}

async fn find(tx: &mut AgentTx<'_>, ids: &[String]) -> Result<Option<String>, String> {
    for id in ids {
        let rows = tx
            .sql(&format!(
                "SELECT id FROM ontology_resource WHERE object_type = 'Resource' \
                   AND lower(properties->'properties'->>'providerType') = '{WORKSPACES}' \
                   AND lower(properties->'properties'->'properties'->>'customerId') = {} ORDER BY id LIMIT 1",
                pg_quote_literal(&id.to_ascii_lowercase())
            ))
            .await?;
        if let Some(row) = rows.first().filter(|row| azure_type(cell(row, 0)) == WORKSPACES) {
            return Ok(Some(cell(row, 0).to_string()));
        }
    }
    Ok(None)
}

/// Adds the workspace to a proposal that turns on logs and names none.
pub(super) async fn add(tx: &mut AgentTx<'_>, problem: &mut Value) -> Result<(), String> {
    if text(problem, "action_type") != ENABLE || problem["parameters"][WORKSPACE].is_string() {
        return Ok(());
    }
    let known = tx.state(KEY).await?.unwrap_or(Value::Null);
    if known[WORKSPACE].is_string() {
        if !problem["parameters"].is_object() {
            problem["parameters"] = json!({});
        }
        problem["parameters"][WORKSPACE] = known[WORKSPACE].clone();
    }
    Ok(())
}
