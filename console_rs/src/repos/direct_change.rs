//! Guards the changes that the Console makes in Azure itself.
//!
//! These changes do not go through Thor and the isolated executor, so the rules that they apply
//! must hold here as well: an operator can stop every change, and no change starts before its
//! record is stored.

use fdai_agents::promotion::{stopped, KILL_SWITCH_KEY, RUNTIME_POLICY_KEY};
use serde_json::{json, Value};

use crate::db::{cell_str, DbHandle};

/// Why nothing may change now, or `None`. Thor and the isolated executor read the same two values.
async fn withheld(db: &DbHandle) -> Result<Option<&'static str>, String> {
    let rows = db
        .query_readonly(&format!(
            "SELECT key, value::text FROM state_kv \
             WHERE key IN ('{KILL_SWITCH_KEY}', '{RUNTIME_POLICY_KEY}')"
        ))
        .await?
        .rows;
    let value = |key: &str| {
        let row = rows.iter().find(|row| cell_str(row, 0) == key);
        row.map(|row| serde_json::from_str::<Value>(&cell_str(row, 1)).map_err(|e| e.to_string()))
            .transpose()
    };
    Ok(stopped(value(KILL_SWITCH_KEY)?.as_ref(), value(RUNTIME_POLICY_KEY)?.as_ref()))
}

/// Refuses when an operator stopped all changes, or when that is not readable.
pub(super) async fn allowed(db: &DbHandle) -> Result<(), String> {
    match withheld(db).await {
        Ok(None) => Ok(()),
        Ok(Some(reason)) => Err(format!("an operator stopped all changes ({reason})")),
        Err(e) => Err(format!("the emergency stop is not readable ({e})")),
    }
}

/// A change whose start is stored. A start without an end means that nobody knows the result.
pub(super) struct StartedChange {
    key: String,
    actor: &'static str,
    kind: &'static str,
    record: Value,
}

impl StartedChange {
    /// Stores that `change` starts now, with the fields of `about`. An error means that it must not
    /// start: an operator stopped all changes, that is not readable, or the record is not stored.
    pub(super) async fn start(
        db: &DbHandle,
        (kind, actor): (&'static str, &'static str),
        (reference, change): (&str, &str),
        about: Value,
    ) -> Result<Self, String> {
        let refused = |why: String| format!("'{change}' was not started: {why}.");
        allowed(db).await.map_err(refused)?;
        let mut record = about;
        record["schema"] = json!("fdai.console-direct-change.v1");
        record["change"] = json!(change);
        record["state"] = json!("started");
        record["executor_id"] = json!(actor);
        record["through_isolated_executor"] = json!(false);
        record["started_unix_s"] = json!(fdai_contracts::digest::now_unix_secs());
        let now = fdai_contracts::digest::now_unix_ms();
        let started = Self { key: format!("{kind}:v1:{reference}:{change}:{now}"), actor, kind, record };
        started
            .store(db, "start")
            .await
            .map_err(|e| refused(format!("its record could not be stored ({e})")))?;
        Ok(started)
    }

    /// Completes the record. The change already happened, so a failed write is only logged.
    pub(super) async fn end(mut self, db: &DbHandle, state: &str, result: Value) {
        self.record["state"] = json!(state);
        self.record["result"] = result;
        self.record["ended_unix_s"] = json!(fdai_contracts::digest::now_unix_secs());
        if let Err(e) = self.store(db, "end").await {
            eprintln!("could not store the end of the change {}: {e}", self.key);
        }
    }

    async fn store(&self, db: &DbHandle, step: &str) -> Result<(), String> {
        let action = format!("{}.{step}", self.kind);
        db.execute_audited_kv_mutation(&self.key, &self.record.to_string(), self.actor, &action, &self.key)
            .await
            .map(|_| ())
    }
}
