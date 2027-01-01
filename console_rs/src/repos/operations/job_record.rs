// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! How often each regular job succeeded in the last 30 days. A job keeps only its last result, so the Console
//! looks at it once a minute, counts what it sees, and keeps one small row with the sums of each day.

use super::*;
use std::collections::BTreeMap;
use std::time::Duration;

const KEY: &str = "runtime:regular-job-record:v1";
const LOOK_EVERY: Duration = Duration::from_secs(60);
/// The sums are kept in memory between two writes, so that the row is not written each minute.
const LOOKS_PER_WRITE: u32 = 15;
const KEEP_DAYS: usize = 30;

/// Jobs that write their result only when they are done.
const WITHOUT_STATE: [&str; 4] = ["defender-cves", "entra-logs", "recovery-points", "readiness"];

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Record {
    /// The run that was counted last.
    seen: String,
    /// For each day: done, partly done, failed.
    days: BTreeMap<String, [u64; 3]>,
    last_failure: String,
}

type Records = BTreeMap<String, Record>;

/// 0 done, 1 partly done, 2 failed. `None` when the job is off or says nothing that is known.
/// The page (`22-task-screens.js`) reads the last result by the same words.
fn outcome(job: &Value) -> Option<usize> {
    let status = job["status"].as_str().unwrap_or("").to_lowercase();
    let other = |field: &str, good: &str| job[field].as_str().is_some_and(|said| said != good);
    match status.as_str() {
        "error" | "failed" | "failure" | "unavailable" => Some(2),
        _ if other("decision", "ready") => Some(2),
        "degraded" | "partial" | "warning" => Some(1),
        _ if other("measurement_state", "measured") => Some(1),
        "healthy" | "ok" | "ready" | "measured" | "complete" | "completed" | "succeeded" | "synced" => Some(0),
        "" => job["id"].as_str().is_some_and(|id| WITHOUT_STATE.contains(&id)).then_some(0),
        _ => None,
    }
}

fn count(records: &mut Records, jobs: &[Value]) {
    for job in jobs {
        let (Some(id), Some(run)) = (job["id"].as_str(), job["last_run"].as_str().filter(|run| run.len() >= 10)) else { continue };
        let record = records.entry(id.to_string()).or_default();
        if record.seen.as_str() >= run {
            continue;
        }
        record.seen = run.to_string();
        let Some(outcome) = outcome(job) else { continue };
        record.days.entry(run[..10].to_string()).or_default()[outcome] += 1;
        if outcome == 2 {
            record.last_failure = run.to_string();
        }
        while record.days.len() > KEEP_DAYS {
            record.days.pop_first();
        }
    }
}

async fn stored(db: &DbHandle) -> Result<Records, String> {
    let found = db.query_single_readonly(&format!("SELECT value::text FROM state_kv WHERE key = '{KEY}'")).await?;
    Ok(found.rows.first().and_then(|row| serde_json::from_str(&cell_str(row, 0)).ok()).unwrap_or_default())
}

/// Adds the sums to the jobs that the page shows. Without a record a job says nothing about it.
pub(crate) async fn add_record(db: &DbHandle, jobs: &mut Value) {
    let Ok(records) = stored(db).await else { return };
    for job in jobs.as_array_mut().into_iter().flatten() {
        let Some(record) = job["id"].as_str().and_then(|id| records.get(id)) else { continue };
        let sum = |at: usize| record.days.values().map(|day| day[at]).sum::<u64>();
        let (ok, partial, failed) = (sum(0), sum(1), sum(2));
        if ok + partial + failed > 0 {
            job["record"] = json!({
                "ok": ok, "partial": partial, "failed": failed, "since": record.days.keys().next(),
                "last_failure": Some(&record.last_failure).filter(|at| !at.is_empty()),
            });
        }
    }
}

/// Counts the runs. With several Consoles one of them does.
pub fn spawn_job_record(db: DbHandle) {
    tokio::spawn(async move {
        let mut records: Option<Records> = None;
        let mut looks = 0;
        loop {
            tokio::time::sleep(LOOK_EVERY).await;
            if !db.is_configured() || !db.mutations_allowed() || !crate::shared_work::is_mine() {
                records = None;
                continue;
            }
            if records.is_none() {
                records = stored(&db).await.ok();
            }
            let Some(known) = records.as_mut() else { continue };
            let (jobs, _) = super::regular_jobs::fetch_regular_jobs(&db).await;
            count(known, jobs.as_array().map_or(&[][..], Vec::as_slice));
            looks += 1;
            if looks >= LOOKS_PER_WRITE {
                looks = 0;
                if let Err(reason) = save(&db, known).await {
                    // fdai-ignore: fdai-ql/rust-log-injection reason=line breaks and control characters of the error are escaped
                    eprintln!("[fdai-console] the record of the regular jobs was not saved: {}", reason.escape_debug());
                }
            }
        }
    });
}

async fn save(db: &DbHandle, records: &Records) -> Result<(), String> {
    let value = serde_json::to_string(records).map_err(|e| e.to_string())?;
    db.upsert_threat_telemetry_kv(KEY, &value).await.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(id: &str, at: &str, status: &str) -> Value {
        json!({ "id": id, "last_run": at, "status": status })
    }

    #[test]
    fn each_run_counts_once_and_old_days_leave() {
        let mut records = Records::new();
        for _ in 0..2 {
            count(&mut records, &[run("logs", "2027-01-01T00:00:00Z", "healthy"), run("rules", "2027-01-01T00:00:00Z", "disabled")]);
        }
        count(&mut records, &[run("logs", "2027-01-01T00:01:00Z", "FAILED"), run("readiness", "2027-01-01T00:01:00Z", "")]);
        assert_eq!(records["logs"].days["2027-01-01"], [1, 0, 1]);
        assert_eq!(records["logs"].last_failure, "2027-01-01T00:01:00Z");
        assert!(records["rules"].days.is_empty() && records["readiness"].days["2027-01-01"] == [1, 0, 0]);
        for day in 2..=31 {
            count(&mut records, &[run("logs", &format!("2027-01-{day:02}T00:00:00Z"), "degraded")]);
        }
        assert_eq!((records["logs"].days.len(), records["logs"].days.keys().next().map(String::as_str)), (30, Some("2027-01-02")));
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn the_page_gets_the_sums_of_a_stored_record() {
        let graph = crate::repos::test_graph::TestGraph::create("job_record", &[], &[]).await;
        graph.run("CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now())").await;
        let db = graph.writable();
        let mut records = Records::new();
        count(&mut records, &[run("logs", "2027-01-01T00:00:00Z", "healthy")]);
        count(&mut records, &[run("logs", "2027-01-02T00:00:00Z", "error")]);
        save(&db, &records).await.expect("saved");
        save(&db, &records).await.expect("saved again");
        let mut jobs = json!([{ "id": "logs" }, { "id": "cost" }]);
        add_record(&db, &mut jobs).await;
        graph.remove().await;
        assert_eq!(jobs, json!([{ "id": "logs", "record": { "ok": 1, "partial": 0, "failed": 1, "since": "2027-01-01", "last_failure": "2027-01-02T00:00:00Z" } }, { "id": "cost" }]));
    }
}
