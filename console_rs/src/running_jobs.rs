// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Jobs that a person started and that run for minutes, when more than one Console runs.
//!
//! The next request of the browser can reach another Console than the one that works. A row in the database
//! says which job works on a target. It keeps a second one out, carries the request to stop, and shows a job
//! whose Console went away as interrupted instead of running forever.

use crate::db::{cell_str, DbHandle};
use crate::shared_work::{own_name, HELD_FOR_S};
use fdai_adapter_postgres::pg_quote_literal as quoted;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;

const PREFIX: &str = "runtime:job:";
/// How soon the working Console sees a request to stop, and the others see its progress.
const SIGN_EVERY: Duration = Duration::from_secs(3);

/// A job of this Console. Its target is free again when this value is dropped.
pub(crate) struct RunningJob {
    row: Row,
    stop: Arc<AtomicBool>,
    progress: Arc<Mutex<Value>>,
    changed: Arc<Notify>,
    signer: tokio::task::JoinHandle<()>,
}

#[derive(Clone)]
struct Row {
    db: DbHandle,
    key: String,
    holder: String,
}

impl RunningJob {
    /// Takes the target for this job. `None` when another job works on it, in this Console or another one.
    pub(crate) async fn start(db: &DbHandle, target: &str, job_id: &str) -> Result<Option<Self>, String> {
        // Two clicks in one second make the same job ID, so each try has a number.
        static TRIES: AtomicU64 = AtomicU64::new(0);
        let holder = format!("{}:{}:{job_id}", own_name(), TRIES.fetch_add(1, Ordering::Relaxed));
        let row = Row { db: db.clone(), key: format!("{PREFIX}{target}"), holder };
        if !db.hold_shared_job(&row.key, &json!({ "holder": row.holder, "job_id": job_id }), HELD_FOR_S).await? {
            return Ok(None);
        }
        let (stop, changed) = (Arc::new(AtomicBool::new(false)), Arc::new(Notify::new()));
        let progress = Arc::new(Mutex::new(Value::Null));
        let signer = tokio::spawn(sign(row.clone(), Arc::clone(&stop), Arc::clone(&progress), Arc::clone(&changed)));
        Ok(Some(Self { row, stop, progress, changed, signer }))
    }

    /// Becomes true when a person asks to stop, on any Console.
    pub(crate) fn stop_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.stop)
    }

    /// Shows how far the job is. The other Consoles show it as well.
    pub(crate) fn show(&self, progress: Value) {
        if let Ok(mut held) = self.progress.lock() {
            *held = progress;
        }
        self.changed.notify_one();
    }
}

impl Drop for RunningJob {
    fn drop(&mut self) {
        self.signer.abort();
        let Ok(runtime) = tokio::runtime::Handle::try_current() else { return };
        let row = self.row.clone();
        runtime.spawn(async move {
            if let Err(reason) = row.change("value || '{\"holder\": \"\", \"progress\": null}'", "to_timestamp(0)").await {
                eprintln!("{}: the end of the job was not stored, so it stays taken for two minutes: {reason}", row.key);
            }
        });
    }
}

impl Row {
    /// Changes the row while this job holds it, and returns which job a person wants to stop.
    async fn change(&self, value: &str, at: &str) -> Result<Option<String>, String> {
        let sql = format!(
            "UPDATE state_kv SET value = {value}, updated_at = {at} WHERE key = {} AND value->>'holder' = {} RETURNING value->>'stop'",
            quoted(&self.key),
            quoted(&self.holder),
        );
        Ok(self.db.change_shared_job(&sql).await?.rows.first().map(|row| cell_str(row, 0)))
    }
}

async fn sign(row: Row, stop: Arc<AtomicBool>, progress: Arc<Mutex<Value>>, changed: Arc<Notify>) {
    loop {
        tokio::select! {
            () = tokio::time::sleep(SIGN_EVERY) => {}
            () = changed.notified() => {}
        }
        let shown = progress.lock().map(|held| held.clone()).unwrap_or_default();
        let value = format!("value || {}::jsonb", quoted(&json!({ "progress": shown }).to_string()));
        match row.change(&value, "NOW()").await {
            Ok(Some(asked)) => {
                if row.holder.ends_with(&format!(":{asked}")) {
                    stop.store(true, Ordering::SeqCst);
                }
            }
            Ok(None) => {
                // Another job took the target after two minutes without a sign. This one starts nothing more.
                stop.store(true, Ordering::SeqCst);
                eprintln!("{}: another job works on this target now", row.key);
                return;
            }
            Err(reason) => eprintln!("{}: no sign of the job was stored: {reason}", row.key),
        }
    }
}

/// Which job a person wants to stop.
pub(crate) enum Which<'a> {
    Target(&'a str),
    Job(&'a str),
}

/// Asks the Console that works to stop. `false` when no such job runs.
pub(crate) async fn ask_to_stop(db: &DbHandle, which: Which<'_>) -> Result<bool, String> {
    let named = match which {
        Which::Target(target) => format!("key = {}", quoted(&format!("{PREFIX}{target}"))),
        Which::Job(id) => format!("key LIKE '{PREFIX}%' AND value->>'job_id' = {}", quoted(id)),
    };
    let sql = format!(
        "UPDATE state_kv SET value = jsonb_set(value, '{{stop}}', value->'job_id') \
         WHERE {named} AND updated_at > NOW() - make_interval(secs => {HELD_FOR_S}) RETURNING key"
    );
    Ok(!db.change_shared_job(&sql).await?.rows.is_empty())
}

/// A saved job as it is now.
pub(crate) struct SavedJob {
    pub(crate) key: String,
    pub(crate) job: Value,
    /// A person asked to stop it, and it still runs.
    pub(crate) stopping: bool,
}

/// The newest saved jobs whose key starts with `keys`, with the progress that the working Console shows.
pub(crate) async fn saved_jobs(db: &DbHandle, keys: &str, limit: u32) -> Result<Vec<SavedJob>, String> {
    // One statement sees the job and its row at the same moment.
    let sql = format!(
        "WITH working AS MATERIALIZED (SELECT value FROM state_kv WHERE key LIKE '{PREFIX}%' \
         AND updated_at > NOW() - make_interval(secs => {HELD_FOR_S})) \
         SELECT saved.key, saved.value::text, working.value::text FROM \
         (SELECT key, value, updated_at FROM state_kv WHERE left(key, {}) = {} AND key LIKE {} ORDER BY updated_at DESC LIMIT {limit}) saved \
         LEFT JOIN working ON working.value->>'job_id' = saved.value->>'job_id' ORDER BY saved.updated_at DESC",
        keys.chars().count(),
        quoted(keys),
        quoted(&format!("{keys}%")),
    );
    let found = db.query_single_readonly(&sql).await?;
    let read = |text: String| serde_json::from_str::<Value>(&text).unwrap_or_default();
    Ok(found.rows.iter().map(|row| now(cell_str(row, 0), read(cell_str(row, 1)), &read(cell_str(row, 2)))).collect())
}

fn now(key: String, mut job: Value, working: &Value) -> SavedJob {
    let runs = |job: &Value| matches!(job["status"].as_str(), Some("running" | "cancelling"));
    if !runs(&job) || job["job_id"].is_null() {
        return SavedJob { key, job, stopping: false };
    }
    if working.is_null() {
        interrupted(&mut job);
        return SavedJob { key, job, stopping: false };
    }
    if working["progress"].is_object() {
        job = working["progress"].clone();
    }
    let stopping = working["stop"].is_string() && working["stop"] == working["job_id"] && runs(&job);
    SavedJob { key, job, stopping }
}

/// Nobody works on it any more. What it started in Azure may still have happened.
fn interrupted(job: &mut Value) {
    job["status"] = json!("interrupted");
    for part in ["steps", "items"] {
        for one in job[part].as_array_mut().into_iter().flatten() {
            if matches!(one["status"].as_str(), Some("running" | "provisioning")) {
                one["status"] = json!("interrupted");
            }
        }
    }
}

#[cfg(test)]
#[path = "running_jobs_tests.rs"]
mod tests;
