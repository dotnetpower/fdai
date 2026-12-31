// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Renews the vulnerability list for packages and images, and remembers how the last download ended.
//!
//! The list is large, so an installation that never scans code or images does not download it. After the
//! first scan the list is renewed on its schedule, and an old list stays in use when a download fails.

use super::one_worker::{lists_in_results, shared, works_here};
use super::vulnerability_list::lists_with;
use super::*;
use crate::repos::governance::{BlockedSince, RenewalSchedule};
use std::sync::RwLock;

/// The last download, for the settings screen and the regular jobs.
pub const LIST_STATUS_KEY: &str = "runtime:vulnerability-list:latest:v1";
const TICK: Duration = Duration::from_secs(10);
const DEFAULT_INTERVAL_S: u64 = 86_400;
const SHORTEST_INTERVAL_S: u64 = 3_600;

/// The last download of this process. The database is written later, because a scan has no part in that.
static LAST: RwLock<Option<Value>> = RwLock::new(None);
static BLOCKED: BlockedSince = BlockedSince::new();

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
    BLOCKED.note(list_problem(&note) == "addresses_unreachable", u64::try_from(now_epoch_s()).unwrap_or(0));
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
        next_run_unix: next_run(enabled, interval_secs, &freshness, tried, BLOCKED.retry_after_s(u64::try_from(tried).unwrap_or(0))),
        running: osv_refresh_semaphore().available_permits() == 0,
    }
}

fn list_in_use(freshness: &Value) -> bool {
    freshness["total_advisories"].as_u64().unwrap_or(0) > 0
}

/// The interval counts from the last download that was tried, so a blocked address is not asked each minute.
/// After a blocked download `soon` counts instead, also before the first list is here. With the lists of an update
/// package nothing is missing, so the interval stays.
fn next_run(enabled: bool, interval_secs: u64, freshness: &Value, tried: i64, soon: Option<u64>) -> Option<u64> {
    if let Some(wait) = soon.filter(|_| enabled && freshness["package"].is_null()) {
        return Some(u64::try_from(tried).unwrap_or(0).saturating_add(wait.min(interval_secs)));
    }
    let planned = enabled && list_in_use(freshness);
    let last = freshness["built_at_unix_s"].as_i64().unwrap_or(0).max(tried);
    planned.then(|| u64::try_from(last).unwrap_or(0).saturating_add(interval_secs))
}

/// Downloads all lists again, together with the large ones that recent results used.
pub async fn renew_lists(db: &DbHandle, repo_root: &Path) -> Result<Value, String> {
    let _permit = osv_refresh_semaphore().try_acquire().map_err(|_| String::from("osv_refresh_already_running"))?;
    let used = lists_in_results(db).await;
    download_osv_db(repo_root, &lists_with(&read_osv_db_freshness(), &used)).await
}

/// Downloads the lists here, or asks the Console that keeps them. Then the answer is `{"asked": true}`.
pub async fn renew_or_ask(db: &DbHandle, repo_root: &Path, actor: &str) -> Result<Value, String> {
    if works_here() {
        return renew_lists(db, repo_root).await;
    }
    let request = json!({ "at_unix": now_epoch_s(), "actor": actor });
    let idem = format!("vulnerability-list-request-{}", request["at_unix"]);
    db.execute_audited_kv_mutation(REFRESH_REQUEST_KEY, &request.to_string(), actor, "vulnerability_data.refresh", &idem).await.map_err(|_| String::from("request_not_saved"))?;
    Ok(json!({ "asked": true }))
}

async fn saved(db: &DbHandle, key: &str) -> Value {
    if !db.is_configured() {
        return Value::Null;
    }
    let found = db.query_single_readonly(&format!("SELECT value::text FROM state_kv WHERE key = '{key}' LIMIT 1")).await;
    found.ok().and_then(|found| found.rows.first().map(|row| parse_json_cell(row, 0))).unwrap_or(Value::Null)
}

/// How the last download of the Console that keeps the lists ended.
pub(super) async fn last_download(db: &DbHandle) -> Value {
    let here = LAST.read().ok().and_then(|last| last.clone()).filter(|_| works_here());
    match here {
        Some(here) => here,
        None => saved(db, LIST_STATUS_KEY).await,
    }
}

/// Why the lists are not complete, or an empty text. The Windows list comes from another address, so when only that
/// one arrived, the address of all others is blocked.
pub(super) fn list_problem(last: &Value) -> &str {
    let failed = |name: &str| last["failed_lists"].as_array().is_some_and(|lists| lists.iter().any(|list| list == name));
    match last["status"].as_str() {
        Some("partial") if ["npm", "PyPI", "Go"].into_iter().all(failed) => "addresses_unreachable",
        Some("partial") => "partial",
        Some("failed") => last["error"].as_str().unwrap_or("partial"),
        _ => "",
    }
}

/// Whether a person asked for a download that nobody has started or finished yet.
fn is_asked(asked: &Value, last: &Value, now_s: i64) -> bool {
    let at = asked["at_unix"].as_i64().unwrap_or(0);
    at > last["at_unix"].as_i64().unwrap_or(0) && now_s - at < 900
}

/// What the settings screen shows of the list: the content in use, the last download and the next one. It is the
/// same whichever Console answers.
pub async fn package_list(db: &DbHandle) -> Value {
    let (state, last, asked) = tokio::join!(shared(db), last_download(db), saved(db, REFRESH_REQUEST_KEY));
    let freshness = &state["lists"];
    let in_use = list_in_use(freshness).then(|| {
        json!({
            "received_unix": freshness["built_at_unix_s"],
            "count": freshness["total_advisories"],
            "packages": freshness["total_packages"],
            "kinds": freshness["ecosystems"],
            "package": freshness["package"],
        })
    });
    let running = state["running"] == true || is_asked(&asked, &last, now_epoch_s());
    json!({ "in_use": in_use, "last": last, "running": running, "next_run_unix": state["next_run_unix"] })
}

/// Starts the worker that renews the list and writes the result of every download to the database.
pub fn spawn_package_list_worker(repo_root: PathBuf, db: DbHandle) {
    tokio::spawn(async move {
        let mut written = Value::Null;
        let mut answered = 0;
        let mut interval = tokio::time::interval(TICK);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            interval.tick().await;
            if !works_here() {
                written = Value::Null;
                continue;
            }
            let (asked, before) = tokio::join!(saved(&db, REFRESH_REQUEST_KEY), last_download(&db));
            let asked_at = asked["at_unix"].as_i64().unwrap_or(0);
            let asked = asked_at != answered && is_asked(&asked, &before, now_epoch_s());
            let plan = package_list_schedule();
            let due = !plan.running && plan.next_run_unix.is_some_and(|at| i64::try_from(at).is_ok_and(|at| at <= now_epoch_s()));
            if (due || asked) && resolve_fdai_code_analyzer_binary(&repo_root).is_some() {
                answered = asked_at;
                if let Err(reason) = renew_lists(&db, &repo_root).await {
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
        assert_eq!(next_run(true, 3_600, &list, 0, None), Some(4_600));
        assert_eq!(next_run(true, 3_600, &list, 4_600, None), Some(8_200), "the failed try counts");
        assert_eq!(next_run(false, 3_600, &list, 0, None), None);
        let none = json!({"total_advisories": 0});
        assert_eq!(next_run(true, 86_400, &none, 0, None), None, "nobody needed a list yet");
        assert_eq!(next_run(true, 86_400, &none, 5_000, Some(900)), Some(5_900), "the firewall may be open by then");
        assert_eq!(next_run(true, 86_400, &list, 5_000, Some(900)), Some(5_900), "only the list of another address arrived");
        assert_eq!(next_run(false, 86_400, &none, 5_000, Some(900)), None, "switched off");
        let packaged = json!({"total_advisories": 10, "built_at_unix_s": 1_000, "package": "2026-12-30"});
        assert_eq!(next_run(true, 86_400, &packaged, 5_000, Some(900)), Some(91_400));
        assert!(!list_in_use(&json!({"available": false, "total_advisories": 0})));
    }

    #[test]
    fn a_blocked_address_is_told_apart_from_one_missing_list() {
        assert_eq!(list_problem(&json!({"status": "partial", "failed_lists": ["Go", "npm", "PyPI", "Ubuntu"]})), "addresses_unreachable");
        assert_eq!(list_problem(&json!({"status": "partial", "failed_lists": ["Ubuntu"]})), "partial");
        assert_eq!(list_problem(&json!({"status": "failed", "error": "osv_db_refresh_timeout"})), "osv_db_refresh_timeout");
        assert_eq!(list_problem(&json!({"status": "succeeded", "failed_lists": []})), "");
    }

    #[test]
    fn a_request_waits_until_a_download_ended_after_it() {
        assert!(is_asked(&json!({"at_unix": 200}), &json!({"at_unix": 100}), 210));
        assert!(!is_asked(&json!({"at_unix": 200}), &json!({"at_unix": 230}), 240));
        assert!(!is_asked(&json!({"at_unix": 200}), &Value::Null, 2_000), "nobody took it");
        assert!(!is_asked(&Value::Null, &Value::Null, 2_000));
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
