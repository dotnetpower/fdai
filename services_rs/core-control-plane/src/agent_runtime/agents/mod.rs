// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What each agent does with the events that it receives.
//!
//! A handler reads the event and its own memory, and publishes its result. It never calls another
//! agent. The runtime commits everything that a handler did at once.

mod background;
pub(crate) mod cost;
mod domain;
pub(crate) mod forseti;
mod heimdall;
pub(crate) mod huginn;
pub(super) mod learning;
pub(crate) mod object_checks;
pub(crate) mod objectives;
pub(crate) mod recovery_points;
pub(crate) mod recovery_times;
pub(crate) mod response_times;
pub(crate) mod log_destination;
mod people;
mod readiness;
mod review;
mod role_rights;
mod run_records;
mod safeguards;
mod saga;
mod settled_signals;
pub(crate) mod thor;

use super::store::{cell, AgentTx};
use fdai_agents::{AgentEvent, AgentName, NewEvent};
use fdai_http_runtime::pg_adapter::pg_quote_literal;
use fdai_http_runtime::serde_json::Value;

/// Seconds between two runs of an agent's scheduled work.
pub(crate) const TICK_S: u64 = 15;

pub(crate) async fn on_event(tx: &mut AgentTx<'_>, event: &AgentEvent) -> Result<(), String> {
    match tx.agent {
        AgentName::Odin => domain::odin(tx, event).await,
        AgentName::Thor => thor::on_event(tx, event).await,
        AgentName::Forseti => forseti::on_event(tx, event).await,
        AgentName::Huginn => unexpected(event),
        AgentName::Heimdall => heimdall::on_event(tx, event).await,
        AgentName::Vidar => thor::vidar(tx, event).await,
        AgentName::Var => people::var(tx, event).await,
        AgentName::Bragi => people::bragi(tx, event).await,
        AgentName::Saga => saga::on_event(tx, event).await,
        AgentName::Mimir => learning::mimir(tx, event).await,
        AgentName::Muninn => learning::muninn(tx, event).await,
        AgentName::Norns => learning::norns(tx, event).await,
        AgentName::Njord => domain::njord(tx, event).await,
        AgentName::Freyr => domain::freyr(tx, event).await,
        AgentName::Loki => domain::loki(tx, event).await,
    }
}

/// Runs scheduled work and returns the seconds until the next run. Zero means more work waits.
pub(crate) async fn on_tick(tx: &mut AgentTx<'_>) -> Result<u64, String> {
    match tx.agent {
        AgentName::Huginn => huginn::on_tick(tx).await,
        AgentName::Forseti => forseti::on_tick(tx).await,
        AgentName::Heimdall => heimdall::on_tick(tx).await.map(|()| TICK_S),
        AgentName::Thor => thor::on_tick(tx).await,
        AgentName::Var => people::var_tick(tx).await.map(|()| 5),
        AgentName::Bragi => people::bragi_tick(tx).await.map(|()| TICK_S),
        AgentName::Saga => saga::check_chain(tx).await.map(|()| TICK_S),
        AgentName::Loki => domain::loki_tick(tx).await.map(|()| 60),
        AgentName::Njord => {
            cost::check_budgets(tx).await?;
            cost::on_tick(tx).await
        }
        AgentName::Odin => review::on_tick(tx).await.map(|()| 60),
        AgentName::Muninn => learning::muninn_tick(tx).await.map(|()| TICK_S),
        _ => Ok(TICK_S),
    }
}

/// A topic in the contract without a handler is a defect, so it must not look handled.
fn unexpected(event: &AgentEvent) -> Result<(), String> {
    Err(format!("no_handler_for_topic:{}", event.topic))
}

fn digest(text: &str) -> String {
    fdai_contracts::digest::sha256_hex_raw(text.as_bytes())
}

fn short_id(prefix: &str, seed: &str) -> String {
    format!("{prefix}-{}", &digest(seed)[..20])
}

fn text<'a>(value: &'a Value, field: &str) -> &'a str {
    value.get(field).and_then(Value::as_str).unwrap_or("")
}

/// Continues the situation of `event`, in order with other events for the same resource.
fn follow_up(event: &AgentEvent, topic: &str, key: String, payload: Value) -> NewEvent {
    let resource = text(&payload, "resource_ref").to_string();
    let next = NewEvent::new(topic, event.correlation_id.clone(), key, payload);
    if resource.is_empty() {
        next
    } else {
        next.ordered_by(resource)
    }
}

/// Whether the edition has the screen where people answer. Without it a question would only expire.
async fn people_can_answer(tx: &mut AgentTx<'_>) -> Result<bool, String> {
    let queue = shared_setting(tx, fdai_http_runtime::APPROVAL_QUEUE_STATE_KEY).await?;
    Ok(queue.is_none_or(|queue| queue["available"] != false))
}

/// Reads a value that other parts of the product also use.
/// The freeze periods and the work of people that hold a change of this resource now.
async fn active_holds(tx: &mut AgentTx<'_>, resource: &str) -> Result<Vec<Value>, String> {
    use fdai_domain_core::change_freeze::{touching, ACTIVE_HOLDS_SQL};
    Ok(touching(&tx.sql(ACTIVE_HOLDS_SQL).await?, resource))
}

async fn shared_setting(tx: &mut AgentTx<'_>, key: &str) -> Result<Option<Value>, String> {
    let rows = tx
        .sql(&format!("SELECT value::text FROM state_kv WHERE key = {}", pg_quote_literal(key)))
        .await?;
    rows.first()
        .map(|row| {
            fdai_http_runtime::serde_json::from_str(cell(row, 0))
                .map_err(|_| String::from("shared_setting_invalid"))
        })
        .transpose()
}
