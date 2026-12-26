//! Runs the saved scan schedule of each registered repository.
//!
//! A repository is due when its schedule had a start time after its last source scan. A Console that
//! was off at that time therefore scans once when it is back, and never more than once per start time.

#[allow(unused_imports)]
use super::*;
use crate::repos::evidence::report_schedules::format_utc_rfc3339;
use fdai_agents::python_task::Cron;
use std::collections::HashMap;

const TICK: Duration = Duration::from_secs(60);
/// A failed scan is not repeated every minute.
const RETRY_AFTER_S: i64 = 3_600;

/// Whether `text` is a cron expression that has a start time within a year.
pub(super) fn is_schedule(text: &str) -> bool {
    Cron::parse(text).is_some_and(|cron| cron.next_after(now_epoch_s()).is_some())
}

/// When the next scheduled scan starts, for the repository list. Empty when there is none.
pub(super) fn next_scan_at(cron: &str, enabled: bool, local_path: &str) -> String {
    if !enabled || local_path.is_empty() || scheduler_disabled() {
        return String::new();
    }
    Cron::parse(cron)
        .and_then(|schedule| schedule.next_after(now_epoch_s()))
        .map(format_utc_rfc3339)
        .unwrap_or_default()
}

fn is_due(schedule: &Cron, last_scan_s: i64, last_try_s: i64, now_s: i64) -> bool {
    schedule
        .last_until(now_s)
        .is_some_and(|start| start > last_scan_s)
        && now_s - last_try_s >= RETRY_AFTER_S
}

fn scheduler_disabled() -> bool {
    fdai_contracts::runtime_settings::var("FDAI_CODE_SCAN_SCHEDULER_DISABLED")
        .is_ok_and(|v| matches!(v.trim(), "1" | "true" | "TRUE" | "yes" | "YES"))
}

/// Only a source scan counts: an imported report or an image scan says nothing about the code.
const SCHEDULES_SQL: &str = "SELECT r.repo_id, r.schedule_cron, \
     COALESCE((SELECT EXTRACT(EPOCH FROM MAX(s.started_at))::bigint FROM code_security_scan_run s \
               WHERE s.repo_id = r.repo_id AND s.coverage_receipt -> 'source_scan' IS NOT NULL), 0) \
     FROM code_security_repository r \
     WHERE r.enabled AND r.local_path <> '' ORDER BY r.repo_id LIMIT 100";

/// Scans every repository that is due and returns how many scans were saved.
pub(super) async fn run_due_scans(
    db: &DbHandle,
    repo_root: &Path,
    last_try: &mut HashMap<String, i64>,
    now_s: i64,
) -> usize {
    let Ok(rows) = db.query_single_readonly(SCHEDULES_SQL).await else {
        return 0;
    };
    let due: Vec<String> = rows
        .rows
        .iter()
        .filter(|row| {
            let tried = last_try.get(&cell_str(row, 0)).copied().unwrap_or(0);
            Cron::parse(&cell_str(row, 1))
                .is_some_and(|schedule| is_due(&schedule, cell_i64(row, 2).unwrap_or(0), tried, now_s))
        })
        .map(|row| cell_str(row, 0))
        .collect();
    if due.is_empty() {
        return 0;
    }
    let freshness = read_osv_db_freshness();
    if freshness["stale"] == true || freshness["age_days"].as_i64() != Some(0) {
        // The receipt of the scan says how old the list is, so a failed refresh does not stop it.
        if let Err(reason) = refresh_offline_osv_db(repo_root).await {
            eprintln!("code scan schedule: vulnerability list not refreshed: {reason}");
        }
    }
    let mut saved = 0;
    for repo_id in due {
        last_try.insert(repo_id.clone(), now_s);
        let request = TriggerScanRequest {
            repo_id: repo_id.clone(),
            git_ref: None,
            trigger_kind: Some(String::from("schedule")),
            actor_oid: Some(String::from("system:code-scan-scheduler")),
        };
        match run_deterministic_scan(db, repo_root, &request).await {
            Ok(_) => saved += 1,
            Err(reason) => {
                let reason = reason.replace(['\r', '\n'], " ");
                eprintln!("code scan schedule: {repo_id} not scanned: {reason}");
            }
        }
    }
    saved
}

/// Starts the worker that scans registered repositories on their saved schedule.
pub fn spawn_code_scan_schedule_worker(repo_root: PathBuf, db: DbHandle) {
    if scheduler_disabled() || !db.code_security_writes_allowed() {
        return;
    }
    tokio::spawn(async move {
        let mut last_try = HashMap::new();
        let mut interval = tokio::time::interval(TICK);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        // The first tick is immediate; skip it so that the start stays fast.
        interval.tick().await;
        loop {
            interval.tick().await;
            run_due_scans(&db, &repo_root, &mut last_try, now_epoch_s()).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY_S: i64 = 86_400;
    /// 2026-12-26T00:00:00Z.
    const DAY: i64 = 1_798_243_200;

    #[test]
    fn a_missed_start_is_caught_up_once_and_a_failure_waits() {
        let daily = Cron::parse("0 20 * * *").expect("schedule");
        let now = DAY + 3_600;
        let start = DAY - 4 * 3_600;
        assert!(is_due(&daily, 0, 0, now), "never scanned");
        assert!(is_due(&daily, start - 9 * DAY_S, 0, now), "the Console was off");
        assert!(!is_due(&daily, start + 60, 0, now), "already scanned");
        assert!(!is_due(&daily, 0, now - 60, now), "just failed");
        assert!(is_due(&daily, 0, now - RETRY_AFTER_S, now), "time to try again");
    }
}
