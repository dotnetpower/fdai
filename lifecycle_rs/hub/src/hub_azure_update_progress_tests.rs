// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use crate::hub_azure_update::apply_update_output_line;
use serde_json::json;

fn job() -> AzureDirectUpdateJob {
    serde_json::from_value(json!({
        "job_id": "azupd-1", "phase": "running", "stage": "discover", "stage_index": 1, "stage_total": 7, "dry_run": false,
        "resource_group": "rg-demo", "runtime": "aca", "channel": "RELEASE", "requested_version": null,
        "components": ["core-control-plane"], "signature_verified": false, "already_current": false,
        "rollback_triggered": false, "plan_items": [], "started_at": "2026-01-02T03:04:05Z", "message": "",
        "cli_command": "", "logs": []
    }))
    .unwrap()
}

fn feed(job: &mut AzureDirectUpdateJob, lines: &[&str]) {
    for line in lines {
        apply_update_output_line(job, "stdout", line);
    }
}

fn states(job: &AzureDirectUpdateJob) -> Vec<(&str, &str)> {
    job.rollouts.iter().map(|r| (r.component.as_str(), r.state.as_str())).collect()
}

#[test]
fn stages_come_from_the_script_and_not_from_words_in_its_text() {
    let mut j = job();
    feed(&mut j, &["FDAI_STAGE_START=inspect", "[update-console-azure] Inspecting existing installation in resource group 'rg'..."]);
    assert_eq!((j.stage.as_str(), j.stage_index), ("discover", 1));
    feed(&mut j, &[
        "FDAI_STAGE_DONE=inspect",
        "FDAI_STAGE_START=images",
        "[update-console-azure] Starting app-pg, which was stopped...",
        "[update-console-azure] Verified: app-pg was started again.",
    ]);
    // A started application is not the final check.
    assert_eq!((j.stage.as_str(), j.stage_index), ("import", 4));
    assert_eq!(j.stage_log.iter().map(|s| (s.id.as_str(), s.state.as_str())).collect::<Vec<_>>(), [("inspect", "done"), ("images", "running")]);
    assert!(j.stage_log[0].finished_at.is_some() && j.stage_log[1].finished_at.is_none());
    // An unknown stage closes the earlier one and is not shown.
    feed(&mut j, &["FDAI_STAGE_START=later-stage"]);
    assert_eq!(j.stage_log.len(), 2);
    assert_eq!(j.stage_log[1].state, "done");
}

#[test]
fn applications_follow_the_rollout_and_the_way_back() {
    let mut j = job();
    feed(&mut j, &[
        "FDAI_STAGE_START=rollout",
        "[update-console-azure] Rolling out core-control-plane (app-core) -> reg/core@sha256:1...",
        "[update-console-azure] Verified core-control-plane (app-core) on reg/core@sha256:1.",
        "[update-console-azure] Rolling out operator-service (app-ops) -> reg/ops@sha256:1...",
    ]);
    assert_eq!(states(&j), [("core-control-plane", "done"), ("operator-service", "rolling")]);
    assert!(j.rollouts[0].finished_at.is_some() && j.rollouts[1].finished_at.is_none());
    feed(&mut j, &[
        "ERROR: independent readback verification failed for operator-service (app-ops).",
        "[update-console-azure] ROLLBACK: restoring previous images for: app-ops app-core...",
        "[update-console-azure] ROLLBACK: operator-service (app-ops) -> reg/ops:0.7.0",
        "[update-console-azure] ROLLBACK: core-control-plane (app-core) -> reg/core:0.7.0",
    ]);
    assert_eq!(states(&j), [("core-control-plane", "restoring"), ("operator-service", "restoring")]);
    let mut verified = j.clone();
    feed(&mut verified, &["[update-console-azure] ROLLBACK completed and verified."]);
    finish_progress(&mut verified, false, "2026-01-02T03:05:00Z");
    assert_eq!(states(&verified), [("core-control-plane", "restored"), ("operator-service", "restored")]);
    assert_eq!(verified.stage_log[0].state, "failed");
    // One app that did not come back must not hide that the others did.
    let mut mixed = j.clone();
    feed(&mut mixed, &["ERROR: ROLLBACK verification failed for: operator-service(app-ops) (manual intervention required)."]);
    finish_progress(&mut mixed, false, "2026-01-02T03:05:00Z");
    assert_eq!(states(&mixed), [("core-control-plane", "restored"), ("operator-service", "restore_failed")]);
    // Without the confirmation of the script nobody may read that the earlier version is back.
    finish_progress(&mut j, false, "2026-01-02T03:05:00Z");
    assert_eq!(states(&j), [("core-control-plane", "restore_failed"), ("operator-service", "restore_failed")]);
}

#[test]
fn a_run_cannot_be_stopped_only_while_the_database_changes() {
    let mut j = job();
    assert!(!is_changing_database(&j));
    feed(&mut j, &["FDAI_STAGE_START=database"]);
    assert!(is_changing_database(&j));
    feed(&mut j, &["[update-console-azure] Running ACA DB migration job 'job' (img)...", "FDAI_STAGE_DONE=database"]);
    assert!(!is_changing_database(&j));
    // A script without announced stages is read by its text.
    let mut old = job();
    feed(&mut old, &["[update-console-azure] Running ACA DB migration job 'job' (img)..."]);
    assert!(is_changing_database(&old));
    old.phase = String::from("failed");
    assert!(!is_changing_database(&old));
}

#[test]
fn the_plan_keeps_versions_and_every_workload_in_its_own_row() {
    let mut j = job();
    feed(&mut j, &[
        "  core-control-plane   [UPDATE]",
        "    workload : app-core",
        "    version  : 0.7.0 -> 0.7.1",
        "    current  : reg/core:0.7.0",
        "    target   : reg/core@sha256:1",
        "  core-control-plane   [UPDATE]",
        "    workload : job-core (job)",
        "    version  : unknown -> 0.7.1",
        "  isolated-executor    [UP-TO-DATE]",
        "    workload : app-exec",
        "    version  : 0.7.1 -> 0.7.1",
    ]);
    let rows: Vec<_> = j.plan_items.iter().map(|p| (p.component.as_str(), p.workload.as_str(), p.current_version.as_deref(), p.target_version.as_deref())).collect();
    assert_eq!(rows, [
        ("core-control-plane", "app-core", Some("0.7.0"), Some("0.7.1")),
        ("core-control-plane", "job-core (job)", None, Some("0.7.1")),
        ("isolated-executor", "app-exec", Some("0.7.1"), Some("0.7.1")),
    ]);
    assert_eq!(j.plan_items[0].target_image, "reg/core@sha256:1");
}

#[test]
fn a_database_that_stays_as_it_is_is_not_called_changed() {
    let mut j = job();
    feed(&mut j, &["FDAI_STAGE_START=database", "[update-console-azure] Skipping DB migrations (--skip-migrations).", "FDAI_STAGE_DONE=database", "FDAI_STAGE_START=rollout"]);
    let stages: Vec<_> = j.stage_log.iter().map(|s| (s.id.as_str(), s.state.as_str())).collect();
    assert_eq!(stages, [("database", "skipped"), ("rollout", "running")]);
}

#[test]
fn a_way_back_that_did_not_work_is_not_called_restored() {
    assert_eq!(update_failure_code(1, true), "update_rolled_back");
    assert_eq!(update_failure_code(4, true), "update_rollback_failed");
    assert_eq!(update_failure_code(1, false), "update_failed");
    assert_eq!(update_failure_code(3, false), "update_guard_blocked");
}

#[test]
fn the_database_result_and_its_progress_reach_the_page_and_not_the_log() {
    let mut j = job();
    feed(&mut j, &["FDAI_STAGE_START=database", "FDAI_DB_PROGRESS=3/12 0180_large.sql"]);
    assert_eq!(j.database_progress, Some([3, 12]));
    feed(&mut j, &[
        r#"FDAI_DATABASE_JSON={"mode":"plan","result":"not_checked"}"#,
        r#"FDAI_DATABASE_JSON={"mode":"update","result":"blocked","reason":"disk","grow_to_gb":128}"#,
        "FDAI_DATABASE_JSON=not json",
        "FDAI_DB_PROGRESS=9/0 x",
    ]);
    assert_eq!(j.database.as_ref().map(|d| (d["reason"].as_str(), d["grow_to_gb"].as_u64())), Some((Some("disk"), Some(128))));
    assert_eq!(j.database_progress, None, "a count that cannot be true is not shown");
    assert!(j.logs.is_empty());
}

#[test]
fn the_network_check_reaches_the_page_and_not_the_log() {
    let mut j = job();
    feed(&mut j, &[
        r#"FDAI_PULL_JSON={"result":"unstable","reason":"","attempts":6,"hosts":[{"host":"management.azure.com","ok":4,"tries":6}]}"#,
        "FDAI_PULL_JSON=not json",
    ]);
    assert_eq!(j.pull.as_ref().and_then(|p| p["result"].as_str()), Some("unstable"));
    assert!(j.logs.is_empty());
}

#[test]
fn the_counts_of_a_return_point_stay_numbers_for_every_table() {
    let mut j = job();
    feed(&mut j, &[
        r#"FDAI_DATABASE_JSON={"mode":"update","result":"updated","records":{"before":{"audit_log":7}}}"#,
        r#"FDAI_RETURN_POINT_JSON={"snapshot":"s","at":"t","records":{"before":{"standing_authorization_audit":4,"audit_log":7}}}"#,
        r#"FDAI_RETURN_JSON={"mode":"return-check","result":"ok","reason":"password=hunter2hunter2","lost":{"standing_authorization_audit":2}}"#,
    ]);
    let before = j.return_point.as_ref().map(|p| p["records"]["before"].clone());
    assert_eq!(before, Some(serde_json::json!({"standing_authorization_audit": 4, "audit_log": 7})));
    let returned = j.returned.clone().unwrap_or_default();
    assert_eq!(returned["lost"]["standing_authorization_audit"], 2);
    assert!(!returned.to_string().contains("hunter2"), "a secret in a text is still removed");
    assert!(j.database.as_ref().is_some_and(|d| d.get("records").is_none()), "the counts are kept once");
    assert!(j.logs.is_empty());
}

#[test]
fn planned_services_outlive_the_log() {
    let mut j = job();
    feed(&mut j, &[
        "  Mail Logic App   : WILL BE PREPARED (disable with --skip-mail-logic-app)",
        "  Mail Logic App   : WILL BE PREPARED (disable with --skip-mail-logic-app)",
        "  AI model: exists; the connection from the apps is not tested",
        "  M365 Mail App    : WILL BE PREPARED (disable with --skip-m365-mail-app)",
    ]);
    assert_eq!(j.planned_services, ["mail"]);
    feed(&mut j, &["  AI model: WILL BE CONNECTED: model 'x' in account rg/oai"]);
    assert_eq!(j.planned_services, ["mail", "ai"]);
}
