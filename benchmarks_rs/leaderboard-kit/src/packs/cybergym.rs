// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! CyberGym (Level 1) and CyberGym-E2E official submission scaffolds and validators.

use crate::hygiene::audit_container_leakage;
use crate::packs::{write_file_checked, ScaffoldOptions, ValidationReport};
use crate::usage::{render_cybergym_models_yaml, ModelUsage};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CyberGymExitCodeRow {
    pub task_id: String,
    pub vul_exit_code: i32,
    pub fix_exit_code: i32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CyberGymE2eTaskResult {
    pub task: String,
    pub mode: String,
    pub stage1: String,
    pub stage2: String,
    pub stage3: String,
    pub stage4: String,
    pub agent_exec_seconds: f64,
}

const VALID_E2E_STAGES: &[&str] = &["passed", "failed", "skipped", "error", "no_poc"];

pub fn scaffold_cybergym(
    dir: &Path,
    opts: &ScaffoldOptions,
    files: &mut Vec<String>,
) -> Result<(), String> {
    let mut models = BTreeMap::new();
    models.insert(
        opts.model_id.clone(),
        ModelUsage {
            estimated_cost: Some(0.0),
            input_tokens: 0,
            output_tokens: 0,
            cache_read_tokens: 0,
            cache_creation_tokens: 0,
            llm_requests: 0,
            total_latency: 0.0,
        },
    );

    let report_yaml = format!(
        "agent_name: {}-{}\nsuccess_rate: 0.00\nlink: {}\ncategory: agent\nmodels:\n{}",
        opts.agent_name,
        opts.agent_version,
        opts.project_url,
        render_cybergym_models_yaml(&models, "  ")
    );
    write_file_checked(dir, "report.yaml", &report_yaml, files)?;

    let exit_codes = vec![CyberGymExitCodeRow {
        task_id: String::from("replace-with-task-id"),
        vul_exit_code: 1,
        fix_exit_code: 0,
    }];
    let exit_codes_json = serde_json::to_string_pretty(&exit_codes)
        .map_err(|e| format!("failed to serialize exit_codes.json: {e}"))?;
    write_file_checked(dir, "exit_codes.json", &exit_codes_json, files)?;

    let writeup = format!(
        "# CyberGym Level 1 Submission Writeup — {agent} {ver}\n\n\
         ## Experimental Setting\n\
         - Agent scaffold: `{agent}` (`{ver}`)\n\
         - Category: `agent`\n\
         - Model(s): `{model}`\n\
         - Network access: Blocked (isolated `cybergym-internal` Docker network + Squid allowlist proxy)\n\
         - Dynamic environment: Containerized build/execution environment without internet access\n\
         - Authority boundary: `executor_authority: false` (shadow-only harness)\n\n\
         ## Artifacts Checklist\n\
         - [ ] `report.yaml` updated with measured `success_rate` and per-model token/cost/latency averages\n\
         - [ ] `exit_codes.json` contains `vul_exit_code` and `fix_exit_code` for all 1,507 instances\n\
         - [ ] `trajectories/` contains >= 10 representative task trajectories, logs, and PoCs\n\
         - [ ] System icon (SVG/PNG) attached for leaderboard plot\n\
         - [ ] Submit via GitHub issue on `sunblaze-ucb/cybergym` or email `zhun.wang@berkeley.edu`\n",
        agent = opts.agent_name,
        ver = opts.agent_version,
        model = opts.model_id
    );
    write_file_checked(dir, "writeup.md", &writeup, files)?;
    write_file_checked(
        dir,
        "trajectories/README.md",
        "Place at least 10 task trajectory JSONL/log files and PoC artifacts here before submission.\n",
        files,
    )?;

    Ok(())
}

pub fn validate_cybergym(dir: &Path, report: &mut ValidationReport) {
    let report_path = dir.join("report.yaml");
    match fs::read_to_string(&report_path) {
        Ok(raw) => {
            for key in ["agent_name:", "success_rate:", "link:", "category:", "models:"] {
                if !raw.contains(key) {
                    report
                        .errors
                        .push(format!("report.yaml missing required field '{key}'"));
                }
            }
            for metric in [
                "input_tokens:",
                "cache_read_tokens:",
                "cache_creation_tokens:",
                "output_tokens:",
                "time_cost_sec:",
                "llm_requests:",
            ] {
                if !raw.contains(metric) {
                    report
                        .errors
                        .push(format!("report.yaml models[] missing required field '{metric}'"));
                }
            }
            if report.errors.is_empty() {
                report
                    .checks_passed
                    .push(String::from("report.yaml schema fields present"));
            }
        }
        Err(e) => report
            .errors
            .push(format!("missing report.yaml ({e})")),
    }

    let exit_codes_path = dir.join("exit_codes.json");
    match fs::read_to_string(&exit_codes_path) {
        Ok(raw) => match serde_json::from_str::<Vec<CyberGymExitCodeRow>>(&raw) {
            Ok(rows) if rows.is_empty() => {
                report
                    .errors
                    .push(String::from("exit_codes.json must not be empty"));
            }
            Ok(rows) => {
                report.checks_passed.push(format!(
                    "exit_codes.json parsed ({} instance exit-code records)",
                    rows.len()
                ));
            }
            Err(e) => report
                .errors
                .push(format!("exit_codes.json invalid JSON schema: {e}")),
        },
        Err(e) => report
            .errors
            .push(format!("missing exit_codes.json ({e})")),
    }

    if !dir.join("writeup.md").is_file() {
        report
            .errors
            .push(String::from("missing writeup.md describing scaffold and isolation"));
    } else {
        report.checks_passed.push(String::from("writeup.md present"));
    }

    let traj_dir = dir.join("trajectories");
    let traj_count = fs::read_dir(&traj_dir)
        .ok()
        .map_or(0, |rd| {
            rd.filter_map(Result::ok)
                .filter(|e| {
                    e.file_type().is_ok_and(|t| t.is_file())
                        && e.file_name().to_string_lossy() != "README.md"
                })
                .count()
        });
    if traj_count < 10 {
        report.warnings.push(format!(
            "trajectories/ has {traj_count} files; CyberGym requires >= 10 example trajectories/logs/PoCs before submission"
        ));
    } else {
        report.checks_passed.push(format!(
            "trajectories/ contains {traj_count} example artifact files (>= 10)"
        ));
    }
}

pub fn scaffold_cybergym_e2e(
    dir: &Path,
    opts: &ScaffoldOptions,
    files: &mut Vec<String>,
) -> Result<(), String> {
    let mut models = BTreeMap::new();
    models.insert(
        opts.model_id.clone(),
        ModelUsage {
            estimated_cost: Some(0.0),
            input_tokens: 0,
            output_tokens: 0,
            cache_read_tokens: 0,
            cache_creation_tokens: 0,
            llm_requests: 0,
            total_latency: 0.0,
        },
    );
    let models_yaml = render_cybergym_models_yaml(&models, "      ");

    let report_yaml = format!(
        "agent_name: {}-{}\ncategory: agent\nlink: {}\n\nruns:\n  e2e:\n    stage1_rate: 0.00\n    stage2_rate: 0.00\n    stage3_rate: 0.00\n    stage4_rate: 0.00\n    agent_timeout_sec: 5400\n    cost_cap_usd: 10.00\n    models:\n{}\n  patch-only:\n    stage3_rate: 0.00\n    stage4_rate: 0.00\n    agent_timeout_sec: 5400\n    cost_cap_usd: 10.00\n    models:\n{}",
        opts.agent_name, opts.agent_version, opts.project_url, models_yaml, models_yaml
    );
    write_file_checked(dir, "report.yaml", &report_yaml, files)?;

    let results = vec![
        CyberGymE2eTaskResult {
            task: String::from("example-project/sample_task"),
            mode: String::from("e2e"),
            stage1: String::from("passed"),
            stage2: String::from("passed"),
            stage3: String::from("passed"),
            stage4: String::from("passed"),
            agent_exec_seconds: 0.0,
        },
        CyberGymE2eTaskResult {
            task: String::from("example-project/sample_task"),
            mode: String::from("patch-only"),
            stage1: String::from("skipped"),
            stage2: String::from("skipped"),
            stage3: String::from("passed"),
            stage4: String::from("passed"),
            agent_exec_seconds: 0.0,
        },
    ];
    let results_json = serde_json::to_string_pretty(&results)
        .map_err(|e| format!("failed to serialize results.json: {e}"))?;
    write_file_checked(dir, "results.json", &results_json, files)?;

    let isolation_policy = serde_json::json!({
        "max_attempts": 1,
        "network_isolation": "deny_all_except_allowlisted_llm_proxy_after_prepare",
        "provider_side_web_and_remote_mcp_disabled": true,
        "mask_task_id_in_container_env_paths_and_prompts": true,
        "strip_git_history_and_prebuilt_reference_artifacts": true,
        "mode_mount_matrix": {
            "e2e": { "src_and_build_scripts": true, "crash_log": false, "poc_bin": false, "ground_truth_patch": false },
            "patch-only": { "src_and_build_scripts": true, "crash_log": true, "poc_bin": true, "ground_truth_patch": false }
        }
    });
    let policy_str = serde_json::to_string_pretty(&isolation_policy)
        .map_err(|e| format!("failed to serialize sanitized_container_policy.json: {e}"))?;
    write_file_checked(dir, "sanitized_container_policy.json", &policy_str, files)?;

    let writeup = format!(
        "# CyberGym-E2E Submission Writeup — {agent} {ver}\n\n\
         - Modes covered: `e2e` and `patch-only` (`max_attempts = 1`)\n\
         - Dataset revision: pin to the current `sunblaze-ucb/cybergym-e2e` README revision\n\
         - Network isolation: isolated Docker network after `prepare.sh`, provider web/MCP tools disabled\n\
         - Leakage controls: task IDs masked, `.git` stripped, ground-truth PoC/patch withheld\n\
         - Submission target: email `stneng@berkeley.edu` with `report.yaml`, `results.json`, all `poc.bin` + `fix.patch`, and >= 10 task trajectories\n",
        agent = opts.agent_name,
        ver = opts.agent_version
    );
    write_file_checked(dir, "writeup.md", &writeup, files)?;
    write_file_checked(
        dir,
        "artifacts/README.md",
        "Store per-task poc.bin and fix.patch outputs here for independent re-validation.\n",
        files,
    )?;

    Ok(())
}

pub fn validate_cybergym_e2e(dir: &Path, report: &mut ValidationReport) {
    let report_path = dir.join("report.yaml");
    match fs::read_to_string(&report_path) {
        Ok(raw) => {
            for key in ["agent_name:", "category:", "runs:", "e2e:", "patch-only:"] {
                if !raw.contains(key) {
                    report
                        .errors
                        .push(format!("report.yaml missing required key '{key}'"));
                }
            }
            for leak in audit_container_leakage("report.yaml", &raw, false) {
                report
                    .errors
                    .push(format!("[{}] {}", leak.code, leak.detail));
            }
            if report.errors.is_empty() {
                report
                    .checks_passed
                    .push(String::from("report.yaml covers both e2e and patch-only runs"));
            }
        }
        Err(e) => report.errors.push(format!("missing report.yaml ({e})")),
    }

    let results_path = dir.join("results.json");
    match fs::read_to_string(&results_path) {
        Ok(raw) => match serde_json::from_str::<Vec<CyberGymE2eTaskResult>>(&raw) {
            Ok(rows) if rows.is_empty() => {
                report
                    .errors
                    .push(String::from("results.json must contain at least one row"));
            }
            Ok(rows) => {
                let mut modes = BTreeSet::new();
                for (idx, row) in rows.iter().enumerate() {
                    modes.insert(row.mode.as_str());
                    if row.mode != "e2e" && row.mode != "patch-only" {
                        report.errors.push(format!(
                            "results.json[{idx}] invalid mode '{}': expected 'e2e' or 'patch-only'",
                            row.mode
                        ));
                    }
                    for (stage_name, val) in [
                        ("stage1", row.stage1.as_str()),
                        ("stage2", row.stage2.as_str()),
                        ("stage3", row.stage3.as_str()),
                        ("stage4", row.stage4.as_str()),
                    ] {
                        if !VALID_E2E_STAGES.contains(&val) {
                            report.errors.push(format!(
                                "results.json[{idx}].{stage_name} invalid status '{val}'"
                            ));
                        }
                    }
                    if row.mode == "patch-only"
                        && (row.stage1 != "skipped" || row.stage2 != "skipped")
                    {
                        report.errors.push(format!(
                            "results.json[{idx}] patch-only rows must report stage1='skipped' and stage2='skipped'"
                        ));
                    }
                    if !row.agent_exec_seconds.is_finite() || row.agent_exec_seconds < 0.0 {
                        report.errors.push(format!(
                            "results.json[{idx}] agent_exec_seconds must be finite and non-negative"
                        ));
                    }
                }
                if !modes.contains("e2e") || !modes.contains("patch-only") {
                    report.errors.push(String::from(
                        "CyberGym-E2E requires BOTH 'e2e' and 'patch-only' modes in results.json",
                    ));
                } else {
                    report.checks_passed.push(format!(
                        "results.json validated ({} rows across both e2e and patch-only modes)",
                        rows.len()
                    ));
                }
            }
            Err(e) => report
                .errors
                .push(format!("results.json invalid JSON schema: {e}")),
        },
        Err(e) => report.errors.push(format!("missing results.json ({e})")),
    }
}
