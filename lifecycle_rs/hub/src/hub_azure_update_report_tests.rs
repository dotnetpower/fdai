// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;

fn job(id: &str) -> AzureDirectUpdateJob {
    serde_json::from_value(json!({
        "job_id": id, "phase": "running", "stage": "discover", "stage_index": 1, "stage_total": 7, "dry_run": false,
        "resource_group": "rg-demo", "runtime": "aca", "channel": "RELEASE", "requested_version": "1.2.3",
        "components": ["core-control-plane"], "signature_verified": false, "already_current": false,
        "rollback_triggered": false, "plan_items": [], "started_at": "2026-01-02T03:04:05Z", "message": "",
        "cli_command": "fdai-hub update-console --resource-group rg-demo", "logs": []
    }))
    .unwrap()
}

#[test]
fn a_run_is_stored_without_secrets_and_a_stopped_run_still_gets_a_report() {
    let dir = crate::hub_security_helpers::create_secure_temp_dir("fdai-update-log-test").unwrap();
    let state = dir.join("state.json");
    assert!(UpdateRunLog::create(None, &job("azupd-0")).is_none());
    assert!(last_run(Some(&state)).is_none());

    let mut log = UpdateRunLog::create(Some(&state), &job("azupd-1")).unwrap();
    log.line("FDAI_STAGE_START=database");
    log.line("WARNING: the database is slow, password=hunter2secret");
    log.line("FDAI_STAGE_DONE=database");
    log.line("FDAI_STAGE_START=rollout");
    log.line(r#"FDAI_RUN_FACT_JSON={"group":"apps","name":"core","state":"not ready","detail":"version 1.2.2"}"#);
    let path = PathBuf::from(log.path());
    log.finish("failed, the earlier version was restored", 1, Some("ERROR: core did not start"));
    log.finish("succeeded", 0, None);
    drop(log);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("hunter2secret"), "{text}");
    assert!(!text.contains("# result: succeeded"));
    let report = std::fs::read_to_string(report_path(&path)).unwrap();
    for part in ["update report: rg-demo", "earlier version was restored", "core did not start", "the database is slow", "| database |", "1.2.3", "NOT READY core"] {
        assert!(report.contains(part), "{part} in {report}");
    }
    #[cfg(unix)]
    for file in [&path, &report_path(&path)] {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(std::fs::metadata(file).unwrap().permissions().mode() & 0o777, 0o600);
    }

    let mut long = UpdateRunLog::create(Some(&state), &job("azupd-2")).unwrap();
    for n in 0..2000 {
        long.line(&format!("a long output, line {n}"));
    }
    drop(long);
    let last = last_run(Some(&state)).unwrap();
    assert_eq!(last["job_id"], "azupd-2");
    assert_eq!(last["dry_run"], false);
    assert_eq!(last["result"], "stopped before the script ended (exit code -1)");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn only_the_newest_runs_are_kept() {
    let dir = crate::hub_security_helpers::create_secure_temp_dir("fdai-update-log-keep").unwrap();
    let state = dir.join("state.json");
    for n in 10..(10 + MAX_RUNS + 3) {
        drop(UpdateRunLog::create(Some(&state), &job(&format!("azupd-{n}"))).unwrap());
    }
    let files = log_files(&dir.join(DIR_NAME));
    assert_eq!(files.len(), MAX_RUNS);
    assert!(files[0].to_string_lossy().ends_with("azupd-13.log"), "{files:?}");
    assert_eq!(std::fs::read_dir(dir.join(DIR_NAME)).unwrap().count(), 2 * MAX_RUNS);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_change_made_by_hand_is_read_once_and_is_not_shown_as_output() {
    let line = r#"FDAI_MANUAL_CHANGE_JSON={"decision":"stop","code":"route_missing","name":"rt","subject":"0.0.0.0/0","before":"10.0.0.4","after":"","command":"az network route-table route create"}"#;
    let mut changes = Vec::new();
    for raw in [line, line, "FDAI_MANUAL_CHANGE_JSON={broken", "text"] {
        collect_manual_change(&mut changes, raw);
    }
    assert_eq!(changes.len(), 1);
    assert_eq!((changes[0].decision.as_str(), changes[0].code.as_str()), ("stop", "route_missing"));
    assert!(is_machine_line(line) && is_machine_line("FDAI_STAGE_DONE=plan") && !is_machine_line("ERROR: x"));

    let mut job = job("azupd-3");
    for raw in ["FDAI_STAGE_START=plan", "ERROR: tolerated", "FDAI_STAGE_START=rollout", line, "ERROR: the cause", "ERROR: ROLLBACK failed"] {
        crate::hub_azure_update::apply_update_output_line(&mut job, "stdout", raw);
    }
    assert_eq!(job.manual_changes.len(), 1);
    assert_eq!(job.first_error.as_deref(), Some("ERROR: the cause"));
    assert!(job.logs.iter().all(|l| !l.message.contains("FDAI_")), "{:?}", job.logs);
}

#[test]
fn the_report_of_an_update_names_versions_and_changes_made_by_hand() {
    let log = "# run: update dry run\n# resource group: rg-demo\n# version: 1.2.3 (channel RELEASE)\n# result: succeeded (exit code 0)\n\
2026-01-01T00:00:01Z     1s plan | FDAI_STAGE_START=plan\n\
2026-01-01T00:00:02Z     2s plan |   Resource Group   : rg-demo (ACA)\n\
2026-01-01T00:00:02Z     2s plan |   core-control-plane   [UPDATE]\n\
2026-01-01T00:00:02Z     2s plan |     workload : ca-core\n\
2026-01-01T00:00:02Z     2s plan |     version  : 1.2.2 -> 1.2.3\n\
2026-01-01T00:00:02Z     2s plan |     current  : reg.example/core:1.2.2\n\
2026-01-01T00:00:02Z     2s plan |     target   : reg.example/core@sha256:ab\n\
2026-01-01T00:00:03Z     3s plan |     - [STOP] rt: a route is gone\n\
2026-01-01T00:00:03Z     3s plan | FDAI_MANUAL_CHANGE_JSON={\"decision\":\"stop\",\"code\":\"route_missing\",\"name\":\"rt\",\"subject\":\"0.0.0.0/0\",\"before\":\"10.0.0.4\",\"command\":\"az one\\naz two\"}\n";
    let report = update_report(log);
    for part in [
        "## Planned changes: 1",
        "- UPDATE core-control-plane (ca-core): version 1.2.2 -> 1.2.3\n  - from reg.example/core:1.2.2\n  - to reg.example/core@sha256:ab",
        "## Changed by hand since the last run: 1",
        "- STOP rt route_missing 0.0.0.0/0: 10.0.0.4 -> none\n  - repair: `az one`\n  - repair: `az two`",
        "A dry run changes nothing",
    ] {
        assert!(report.contains(part), "{part} in {report}");
    }
    assert!(!report.contains(": -\n"), "{report}");
    assert!(!update_report("# run: update\n").contains("A dry run"));
}

#[test]
fn a_restore_drill_does_not_hide_the_last_update() {
    let dir = crate::hub_security_helpers::create_secure_temp_dir("fdai-drill-log-test").unwrap();
    let state = dir.join("state.json");
    UpdateRunLog::create(Some(&state), &job("azupd-1")).unwrap().finish("succeeded", 0, None);
    let mut drill = job("azupd-2");
    drill.started_at = String::from("2026-02-02T03:04:05Z");
    drill.drill = Some(crate::hub_restore_drill::AzureRestoreDrill { mode: String::from("run"), report: None });
    UpdateRunLog::create(Some(&state), &drill).unwrap().finish("succeeded", 0, None);
    assert_eq!(last_run(Some(&state)).unwrap()["job_id"], "azupd-1");
    let _ = std::fs::remove_dir_all(&dir);
}
