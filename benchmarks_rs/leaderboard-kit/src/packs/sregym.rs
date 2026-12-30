// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SREGym (`SREGym/SREGym` `submission` issue) official bundle scaffold and validator.

use crate::hygiene::{audit_prompt_anti_cheat, audit_submission_bundle};
use crate::packs::{write_file_checked, ScaffoldOptions, ValidationReport};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SregymManifest {
    pub agent_name: String,
    pub agent_version: String,
    pub agent_commit: String,
    pub agent_image_sha256: String,
    pub model_id: String,
    pub judge_backend: String,
    pub suite: String,
    pub cohort: String,
    pub problems_count: usize,
    pub attempts_per_problem: usize,
    pub sregym_commit: String,
    pub profile: String,
    pub internet_access: String,
    pub container_hardening: bool,
    pub stages: Vec<String>,
    pub agent_timeout_sec: u64,
}

pub fn scaffold_sregym(
    dir: &Path,
    opts: &ScaffoldOptions,
    files: &mut Vec<String>,
) -> Result<(), String> {
    let manifest = SregymManifest {
        agent_name: opts.agent_name.clone(),
        agent_version: opts.agent_version.clone(),
        agent_commit: String::from("replace-with-fdai-git-commit-sha"),
        agent_image_sha256: String::from("sha256:replace-with-built-agent-image-digest"),
        model_id: opts.model_id.clone(),
        judge_backend: String::from("official-sregym-judge"),
        suite: String::from("sregym-lite"),
        cohort: String::from("SREGym-Lite-1004"),
        problems_count: 17,
        attempts_per_problem: 3,
        sregym_commit: opts.benchmark_commit.clone(),
        profile: String::from("full"),
        internet_access: String::from("filtered"),
        container_hardening: true,
        stages: vec![String::from("diagnosis"), String::from("mitigation")],
        agent_timeout_sec: 1800,
    };
    let manifest_json = serde_json::to_string_pretty(&manifest)
        .map_err(|e| format!("failed to serialize manifest.json: {e}"))?;
    write_file_checked(dir, "manifest.json", &manifest_json, files)?;

    let results_csv = "problem_id,attempt,run_status,diagnosis_success,diagnosis_accuracy,mitigation_success,e2e_success,ttd_sec,ttm_sec,agent_tokens,driver_exit_code\n\
        sample_problem_01,1,complete,true,100.0,true,true,45.0,110.0,120000,0\n";
    write_file_checked(dir, "results.csv", results_csv, files)?;

    let aggregate_csv = "suite,cohort,attempts_total,diagnosis_rate_pct,mitigation_rate_pct,e2e_rate_pct,mean_ttd_sec,mean_ttm_sec,mean_agent_tokens\n\
        sregym-lite,SREGym-Lite-1004,1,100.0,100.0,100.0,45.0,110.0,120000\n";
    write_file_checked(dir, "aggregate.csv", aggregate_csv, files)?;

    let net_audit = serde_json::json!({
        "internet_access": "filtered",
        "container_hardening": true,
        "provider_web_tools_disabled": true,
        "notes": "Attach per-run filtered-network audit logs before opening the SREGym submission issue."
    });
    let net_audit_str = serde_json::to_string_pretty(&net_audit)
        .map_err(|e| format!("failed to serialize filtered_network_audit.json: {e}"))?;
    write_file_checked(dir, "filtered_network_audit.json", &net_audit_str, files)?;

    write_file_checked(
        dir,
        "trajectories/sample_problem_01_attempt1.events.jsonl",
        "{\"event\":\"session_start\",\"agent\":\"fdai-agent\",\"mode\":\"shadow\"}\n",
        files,
    )?;

    let issue_md = format!(
        "# [Leaderboard Submission] {agent} ({model}) — SREGym-Lite-1004 (17x3)\n\n\
         ## Agent and model configuration\n\
         - **Agent:** `{agent}` (`{ver}`)\n\
         - **Model:** `{model}`\n\
         - **Suite:** `sregym-lite / SREGym-Lite-1004`, 17 problems x 3 attempts (or full 90-problem `SREGym-0508`)\n\
         - **SREGym commit:** `{commit}`\n\
         - **Runtime:** `full` profile, `filtered` internet, hardened container, `diagnosis + mitigation`, `1800s` timeout\n\
         - **Anti-cheat attestation:** Generic SRE observation/remediation prompts only; zero fault-specific diagnostic prescriptions.\n\n\
         ## Verification artifacts\n\
         - `manifest.json`, `results.csv`, `aggregate.csv`, `filtered_network_audit.json`\n\
         - All raw `trajectories/*.events.jsonl` files\n\
         - `sha256sums.txt` and `credential_scan.json`\n\
         - Open issue with label `submission` at `https://github.com/SREGym/SREGym/issues/new`\n",
        agent = opts.agent_name,
        ver = opts.agent_version,
        model = opts.model_id,
        commit = opts.benchmark_commit
    );
    write_file_checked(dir, "submission_issue.md", &issue_md, files)?;

    let audit = audit_submission_bundle(dir)?;
    write_file_checked(dir, "sha256sums.txt", &audit.render_sha256sums(), files)?;
    let scan_json = serde_json::to_string_pretty(&audit)
        .map_err(|e| format!("failed to serialize credential_scan.json: {e}"))?;
    write_file_checked(dir, "credential_scan.json", &scan_json, files)?;

    Ok(())
}

pub fn validate_sregym(dir: &Path, report: &mut ValidationReport) {
    let manifest_path = dir.join("manifest.json");
    let expected_runs = match fs::read_to_string(&manifest_path) {
        Ok(raw) => match serde_json::from_str::<SregymManifest>(&raw) {
            Ok(m) => {
                if m.attempts_per_problem < 3 {
                    report.warnings.push(format!(
                        "SREGym recommends >= 3 attempts per problem (manifest has {})",
                        m.attempts_per_problem
                    ));
                }
                if !m.container_hardening {
                    report.warnings.push(String::from(
                        "container_hardening is false; official SREGym runs expect hardened containers",
                    ));
                }
                report.checks_passed.push(format!(
                    "manifest.json parsed (suite={}, cohort={}, matrix={}x{})",
                    m.suite, m.cohort, m.problems_count, m.attempts_per_problem
                ));
                m.problems_count.saturating_mul(m.attempts_per_problem)
            }
            Err(e) => {
                report
                    .errors
                    .push(format!("manifest.json invalid SREGym schema: {e}"));
                0
            }
        },
        Err(e) => {
            report.errors.push(format!("missing manifest.json ({e})"));
            0
        }
    };

    let csv_path = dir.join("results.csv");
    match fs::read_to_string(&csv_path) {
        Ok(raw) => {
            let mut lines = raw.lines().filter(|l| !l.trim().is_empty());
            let header = lines.next().unwrap_or("");
            if !header.contains("diagnosis_success")
                || !header.contains("mitigation_success")
                || !header.contains("e2e_success")
            {
                report.errors.push(String::from(
                    "results.csv missing required columns (diagnosis_success, mitigation_success, e2e_success)",
                ));
            } else {
                let mut row_count = 0_usize;
                for (idx, line) in lines.enumerate() {
                    row_count += 1;
                    let cols: Vec<&str> = line.split(',').collect();
                    if cols.len() < 11 {
                        report.errors.push(format!(
                            "results.csv row {} has {} columns (expected 11)",
                            idx + 1,
                            cols.len()
                        ));
                        continue;
                    }
                    let diag = cols[3].trim() == "true";
                    let mit = cols[5].trim() == "true";
                    let e2e = cols[6].trim() == "true";
                    if e2e && (!diag || !mit) {
                        report.errors.push(format!(
                            "results.csv row {} violates e2e invariant: e2e_success=true requires both diagnosis_success=true and mitigation_success=true",
                            idx + 1
                        ));
                    }
                }
                if expected_runs > 0 && row_count < expected_runs {
                    report.warnings.push(format!(
                        "results.csv has {row_count} rows, fewer than manifest matrix ({expected_runs})"
                    ));
                }
                report.checks_passed.push(format!(
                    "results.csv verified ({row_count} attempt rows, e2e consistency checked)"
                ));
            }
        }
        Err(e) => report.errors.push(format!("missing results.csv ({e})")),
    }

    if let Ok(issue_raw) = fs::read_to_string(dir.join("submission_issue.md")) {
        for finding in audit_prompt_anti_cheat("submission_issue.md", &issue_raw) {
            report
                .errors
                .push(format!("[{}] {}", finding.code, finding.detail));
        }
        report
            .checks_passed
            .push(String::from("submission_issue.md anti-cheat check passed"));
    } else {
        report
            .errors
            .push(String::from("missing submission_issue.md"));
    }

    if !dir.join("sha256sums.txt").is_file() {
        report
            .errors
            .push(String::from("missing sha256sums.txt checksum manifest"));
    } else {
        report
            .checks_passed
            .push(String::from("sha256sums.txt checksum manifest present"));
    }
}
