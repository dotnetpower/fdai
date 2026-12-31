// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Runs the saved scan schedule of each registered repository.
//!
//! A repository is due when its schedule had a start time after its last source scan. A Console that
//! was off at that time therefore scans once when it is back, and never more than once per start time.
//!
//! The images are checked by [`super::running_software`].

#[allow(unused_imports)]
use super::*;
use crate::repos::evidence::report_schedules::format_utc_rfc3339;
use fdai_agents::python_task::Cron;

const TICK: Duration = Duration::from_secs(60);
/// A failed scan is not repeated every minute.
const RETRY_AFTER_S: i64 = 3_600;
pub(super) const IMAGE_SCHEDULE_ACTOR: &str = "system:code-scan-scheduler";
const IMAGE_AGAIN_AFTER_S: i64 = 86_400;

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
        if !super::one_worker::works_here() {
            break;
        }
        last_try.insert(repo_id.clone(), now_s);
        let request = TriggerScanRequest {
            repo_id: repo_id.clone(),
            git_ref: None,
            trigger_kind: Some(String::from("schedule")),
            actor_oid: Some(String::from(IMAGE_SCHEDULE_ACTOR)),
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

/// When a checked image is checked again. Empty when nothing does that, as for a file on a disk.
pub(crate) fn next_image_check_at(image_target: &str, last_scan_s: i64) -> String {
    if scheduler_disabled() || !image_target.starts_with("registry://") {
        return String::new();
    }
    format_utc_rfc3339((last_scan_s + IMAGE_AGAIN_AFTER_S).max(now_epoch_s()))
}

/// Starts the worker that scans registered repositories on their saved schedule.
pub fn spawn_code_scan_schedule_worker(repo_root: PathBuf, db: DbHandle) {
    if scheduler_disabled() || !db.code_security_writes_allowed() {
        return;
    }
    super::running_software::spawn_worker(repo_root.clone(), db.clone());
    tokio::spawn(async move {
        let mut last_try = HashMap::new();
        let mut interval = tokio::time::interval(TICK);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        // The first tick is immediate; skip it so that the start stays fast.
        interval.tick().await;
        loop {
            interval.tick().await;
            // The Console that keeps the vulnerability lists scans, so that a repository is scanned once.
            if !super::one_worker::works_here() {
                continue;
            }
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

    #[test]
    fn only_an_image_of_a_registry_is_checked_again() {
        assert!(next_image_check_at("/images/app.tar", DAY).is_empty(), "a file is not read again");
        assert!(!next_image_check_at("registry://reg.example/app:1", DAY).is_empty());
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn each_image_keeps_its_own_result_and_names_what_runs_it() {
        let graph = crate::repos::test_graph::TestGraph::create(
            "image_runs",
            &["app compute.container-app", "aks kubernetes-cluster", "dark kubernetes-cluster"],
            &[],
        )
        .await;
        graph
            .run(
                "CREATE TABLE code_security_scan_run (run_id text, repo_id text, commit_sha text, git_ref text, \
                   trigger_kind text, status text, prepared_digest text, coverage_complete bool, coverage_receipt jsonb, \
                   diff_summary jsonb, issues_count int, sbom_count int, secrets_count int, issues_json jsonb, \
                   duration_ms int, actor_oid text, started_at timestamptz); \
                 INSERT INTO code_security_scan_run (run_id, repo_id, coverage_receipt, issues_json, started_at) \
                 SELECT 'a' || n, 'images', '{\"image_target\": \"registry://reg.example/a:1\"}', \
                   '[{\"issue_id\": \"a\", \"fingerprint\": \"a\"}]'::jsonb, NOW() - n * INTERVAL '1 minute' FROM generate_series(1, 30) n; \
                 INSERT INTO code_security_scan_run (run_id, repo_id, coverage_receipt, issues_json, started_at) VALUES \
                   ('b', 'images', '{\"image_target\": \"registry://reg.example/b:1\"}', \
                    '[{\"issue_id\": \"b\", \"fingerprint\": \"b\"}]', NOW() - INTERVAL '9 days'), \
                   ('file', 'images', '{\"image_target\": \"/images/c.tar\"}', '[]', NOW() - INTERVAL '9 days'); \
                 UPDATE ontology_resource SET properties = properties || \
                   '{\"properties\": {\"properties\": {\"template\": {\"containers\": [{\"image\": \"reg.example/b:1\"}]}}}}' \
                   WHERE id LIKE '%app'; \
                 INSERT INTO ontology_resource (id, object_type, properties) SELECT id || '/kubernetes/deployment/u1', \
                   'Resource', '{\"name\": \"web\", \"type\": \"kubernetes.deployment\", \
                     \"properties\": {\"namespace\": \"shop\", \"images\": [\"reg.example/a:1\"]}}' \
                   FROM ontology_resource WHERE id LIKE '%aks'",
            )
            .await;
        let runs = graph.db.query_single_readonly(SCAN_RUNS_SQL).await.expect("runs").rows;
        let mut issues = Vec::new();
        merge_latest_scan_run_issues(&mut issues, &runs, &[]);
        let newest = crate::repos::code_security_enterprise::newest_run_issues(&graph.db).await;
        let last = fetch_latest_run_fingerprints(&graph.db, "images", "image:registry://reg.example/b:1").await;
        let running = crate::repos::code_security_enterprise::running_images::load(&graph.db).await;
        graph.remove().await;
        let ids: Vec<_> = issues.iter().filter_map(|issue| issue["issue_id"].as_str()).collect();
        assert_eq!(ids.len(), 2, "an old result of another image stays");
        assert_eq!(last.len(), 1);
        assert_eq!((newest.len(), newest.iter().map(|(_, _, issues)| issues.len()).sum::<usize>()), (3, 2), "one run of each image");
        assert_eq!(running.targets().len(), 2, "both running images are checked");
        let on = |image: &str| running.of(image, &std::collections::HashSet::new());
        assert_eq!(on("registry://reg.example/b:1")[0]["name"], "app");
        assert_eq!((&on("reg.example/a:1")[0]["name"], &on("reg.example/a:1")[0]["namespace"]), (&json!("web"), &json!("shop")));
        assert_eq!(running.unread_clusters, ["dark"]);
    }
}
