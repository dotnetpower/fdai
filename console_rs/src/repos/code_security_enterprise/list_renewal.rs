// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Renews the vulnerability list for packages and images, and remembers how the last download ended.
//!
//! The list is large, so an installation that never scans code or images does not download it. After the
//! first scan the list is renewed on its schedule, and an old list stays in use when a download fails.

use super::*;
use crate::repos::governance::RenewalSchedule;
use std::sync::RwLock;

/// The last download, for the settings screen and the regular jobs.
pub const LIST_STATUS_KEY: &str = "runtime:vulnerability-list:latest:v1";
const TICK: Duration = Duration::from_secs(60);
const DEFAULT_INTERVAL_S: u64 = 86_400;
const SHORTEST_INTERVAL_S: u64 = 3_600;

/// The last download of this process. The database is written later, because a scan has no part in that.
static LAST: RwLock<Option<Value>> = RwLock::new(None);

/// Remembers how a download ended. `failed` names the lists that kept their earlier content.
pub(super) fn note_download(started_s: i64, result: &Result<Value, String>) {
    let failed = result.as_ref().map_or_else(|_| json!([]), |done| done["update_receipt"]["failed"].clone());
    let partial = failed.as_array().is_some_and(|lists| !lists.is_empty());
    let freshness = read_osv_db_freshness();
    let note = json!({
        "status": match result { Err(_) => "failed", Ok(_) if partial => "partial", Ok(_) => "succeeded" },
        "error": result.as_ref().err(),
        "failed_lists": failed,
        "at_unix": now_epoch_s(),
        "duration_ms": (now_epoch_s() - started_s).max(0) * 1_000,
        "items_observed": freshness["total_advisories"],
        "received_unix": freshness["built_at_unix_s"],
    });
    if let Ok(mut last) = LAST.write() {
        *last = Some(note);
    }
}

pub fn package_list_schedule() -> RenewalSchedule {
    let setting = |name: &str| fdai_contracts::runtime_settings::var(name).ok();
    let enabled = !setting("FDAI_OSV_REFRESH")
        .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "false"))
        && !fdai_contracts::outbound_addresses::public_downloads_off();
    let interval_secs = setting("FDAI_OSV_REFRESH_SECS")
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map_or(DEFAULT_INTERVAL_S, |s| s.max(SHORTEST_INTERVAL_S));
    let freshness = read_osv_db_freshness();
    let tried = LAST.read().ok().and_then(|last| last.as_ref()?["at_unix"].as_i64()).unwrap_or(0);
    RenewalSchedule {
        enabled,
        interval_secs,
        next_run_unix: next_run(enabled && list_in_use(&freshness), interval_secs, &freshness, tried),
        running: osv_refresh_semaphore().available_permits() == 0,
    }
}

fn list_in_use(freshness: &Value) -> bool {
    freshness["total_advisories"].as_u64().unwrap_or(0) > 0
}

/// The interval counts from the last download that was tried, so a blocked address is not asked each minute.
fn next_run(planned: bool, interval_secs: u64, freshness: &Value, tried: i64) -> Option<u64> {
    let last = freshness["built_at_unix_s"].as_i64().unwrap_or(0).max(tried);
    planned.then(|| u64::try_from(last).unwrap_or(0).saturating_add(interval_secs))
}

/// What the settings screen shows of the list: the content in use and the last download.
pub async fn package_list(db: &DbHandle) -> Value {
    let freshness = read_osv_db_freshness();
    let mut last = LAST.read().ok().and_then(|last| last.clone()).unwrap_or(Value::Null);
    if last.is_null() && db.is_configured() {
        let sql = format!("SELECT value::text FROM state_kv WHERE key = '{LIST_STATUS_KEY}' LIMIT 1");
        if let Ok(found) = db.query_single_readonly(&sql).await {
            last = found.rows.first().map_or(Value::Null, |row| parse_json_cell(row, 0));
        }
    }
    let in_use = list_in_use(&freshness).then(|| {
        json!({
            "received_unix": freshness["built_at_unix_s"],
            "count": freshness["total_advisories"],
            "packages": freshness["total_packages"],
            "kinds": freshness["ecosystems"],
            "package": freshness["package"],
        })
    });
    json!({ "in_use": in_use, "last": last })
}

/// Starts the worker that renews the list and writes the result of every download to the database.
pub fn spawn_package_list_worker(repo_root: PathBuf, db: DbHandle) {
    tokio::spawn(async move {
        let mut written = Value::Null;
        let mut interval = tokio::time::interval(TICK);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            interval.tick().await;
            let due = package_list_schedule().next_run_unix.is_some_and(|at| i64::try_from(at).is_ok_and(|at| at <= now_epoch_s()));
            if due && resolve_fdai_code_analyzer_binary(&repo_root).is_some() {
                if let Err(reason) = refresh_offline_osv_db(&repo_root).await {
                    eprintln!("vulnerability list not renewed: {reason}");
                }
            }
            let mut last = LAST.read().ok().and_then(|last| last.clone()).unwrap_or(Value::Null);
            if last.is_null() {
                continue;
            }
            let schedule = package_list_schedule();
            last["poll_interval_secs"] = json!(schedule.interval_secs);
            if !schedule.enabled {
                // A download that nobody wants any more is not a job that fails.
                last["status"] = json!("disabled");
            }
            if last != written && db.settings_mutations_allowed() {
                let idem = format!("vulnerability-list-{}-{}-{}", last["at_unix"], schedule.enabled, schedule.interval_secs);
                let saved = db
                    .execute_audited_kv_mutation(LIST_STATUS_KEY, &last.to_string(), "fdai-vulnerability-list", "vulnerability_list_renewal", &idem)
                    .await;
                if saved.is_ok() {
                    written = last;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_is_renewed_only_after_it_was_used_and_a_failure_waits() {
        let list = json!({"total_advisories": 10, "built_at_unix_s": 1_000});
        assert_eq!(next_run(true, 3_600, &list, 0), Some(4_600));
        assert_eq!(next_run(true, 3_600, &list, 4_600), Some(8_200), "the failed try counts");
        assert_eq!(next_run(false, 3_600, &list, 0), None);
        assert!(!list_in_use(&json!({"available": false, "total_advisories": 0})));
    }

    #[test]
    fn a_download_that_missed_some_lists_is_not_a_success() {
        note_download(now_epoch_s(), &Ok(json!({"update_receipt": {"ok": false, "failed": ["npm"]}})));
        let last = LAST.read().expect("lock").clone().expect("note");
        assert_eq!((last["status"].as_str(), last["failed_lists"][0].as_str()), (Some("partial"), Some("npm")));
        note_download(now_epoch_s(), &Err(String::from("addresses_unreachable")));
        let last = LAST.read().expect("lock").clone().expect("note");
        assert_eq!((last["status"].as_str(), last["error"].as_str()), (Some("failed"), Some("addresses_unreachable")));
    }
}
