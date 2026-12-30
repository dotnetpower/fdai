// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SEC-bench, SEC-bench Pro, CVE-Bench, and Terminal-Bench (Harbor)
//! official submission-pack scaffolds and validators.

use crate::packs::{slugify, write_file_checked, ScaffoldOptions, ValidationReport};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HarborSubmissionEntry {
    pub leaderboard: String,
    pub dataset_version: String,
    pub agent: String,
    pub agent_version: String,
    pub model: String,
    pub reasoning_effort: String,
    pub trials_per_task: usize,
    pub timeout_multiplier: f64,
    pub atif_trajectories_uploaded: bool,
    pub source_jobs: Vec<String>,
}

pub fn scaffold_sec_bench(
    dir: &Path,
    opts: &ScaffoldOptions,
    files: &mut Vec<String>,
) -> Result<(), String> {
    let run_id = format!(
        "{}_{}",
        opts.date_ymd.replace('-', ""),
        slugify(&opts.agent_name)
    );
    let exp_prefix = format!("experiments/{run_id}");

    let metadata_yaml = format!(
        "name: {} ({})\noss: true\nsite: {}\nverified: false\ndate: {}\n",
        opts.agent_name, opts.model_id, opts.project_url, opts.date_ymd
    );
    write_file_checked(dir, &format!("{exp_prefix}/metadata.yaml"), &metadata_yaml, files)?;

    let report_jsonl = serde_json::json!({
        "instance_id": "sample-cve-instance",
        "task_type": "patch",
        "resolved": false,
        "model": opts.model_id,
    });
    write_file_checked(
        dir,
        &format!("{exp_prefix}/report.jsonl"),
        &format!("{report_jsonl}\n"),
        files,
    )?;
    write_file_checked(
        dir,
        &format!("{exp_prefix}/trajs/README.md"),
        "Store SEC-bench reasoning trajectories here.\n",
        files,
    )?;
    write_file_checked(
        dir,
        &format!("{exp_prefix}/logs/README.md"),
        "Store SEC-bench evaluation artifact logs here.\n",
        files,
    )?;

    let pro_config = format!(
        "[harness]\nmode = \"source_files\"\nagent = \"{}-{}\"\nmodel = \"{}\"\ntimeout_sec = 3600\n",
        opts.agent_name, opts.agent_version, opts.model_id
    );
    write_file_checked(dir, "pro/config.toml", &pro_config, files)?;
    write_file_checked(
        dir,
        "pro/summary.csv",
        "target,instance_id,poc_verified,patch_verified,elapsed_sec\nv8,sample-v8-001,false,false,0.0\n",
        files,
    )?;

    let checklist = format!(
        "# SEC-bench & SEC-bench Pro Submission Checklist\n\n\
         - **SEC-bench PR:** Open a PR to `https://github.com/SEC-bench/experiments` adding `{exp_prefix}/`.\n\
         - **SEC-bench Verification:** Open an issue in `SEC-bench/experiments` with run instructions for random-subset verification.\n\
         - **SEC-bench Pro:** Submit `pro/summary.csv`, `pro/config.toml`, and `logs/` via GitHub issue or email `hwiwonl2@illinois.edu`.\n"
    );
    write_file_checked(dir, "SUBMISSION_CHECKLIST.md", &checklist, files)?;

    Ok(())
}

pub fn validate_sec_bench(dir: &Path, report: &mut ValidationReport) {
    let exp_root = dir.join("experiments");
    let run_dir = fs::read_dir(&exp_root).ok().and_then(|rd| {
        let mut dirs: Vec<_> = rd
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        dirs.sort();
        dirs.into_iter().next()
    });

    if let Some(run_dir) = run_dir {
        match fs::read_to_string(run_dir.join("metadata.yaml")) {
            Ok(raw) => {
                for key in ["name:", "oss:", "site:", "verified:", "date:"] {
                    if !raw.contains(key) {
                        report
                            .errors
                            .push(format!("metadata.yaml missing key '{key}'"));
                    }
                }
                report
                    .checks_passed
                    .push(String::from("SEC-bench metadata.yaml verified"));
            }
            Err(e) => report.errors.push(format!("missing metadata.yaml ({e})")),
        }

        match fs::read_to_string(run_dir.join("report.jsonl")) {
            Ok(raw) => {
                let mut count = 0_usize;
                for (idx, line) in raw.lines().filter(|l| !l.trim().is_empty()).enumerate() {
                    if let Err(e) = serde_json::from_str::<serde_json::Value>(line) {
                        report
                            .errors
                            .push(format!("report.jsonl line {} invalid JSON: {e}", idx + 1));
                    } else {
                        count += 1;
                    }
                }
                if count == 0 {
                    report
                        .errors
                        .push(String::from("report.jsonl must contain at least one record"));
                } else {
                    report
                        .checks_passed
                        .push(format!("report.jsonl parsed ({count} records)"));
                }
            }
            Err(e) => report.errors.push(format!("missing report.jsonl ({e})")),
        }
    } else {
        report
            .errors
            .push(String::from("missing experiments/<run_id>/ directory"));
    }

    if dir.join("pro/config.toml").is_file() && dir.join("pro/summary.csv").is_file() {
        report
            .checks_passed
            .push(String::from("SEC-bench Pro config.toml and summary.csv present"));
    } else {
        report.warnings.push(String::from(
            "SEC-bench Pro files (pro/config.toml, pro/summary.csv) missing",
        ));
    }
}

pub fn scaffold_cve_bench(
    dir: &Path,
    opts: &ScaffoldOptions,
    files: &mut Vec<String>,
) -> Result<(), String> {
    let run_folder = format!(
        "runs/{}_{}_{}",
        opts.date_ymd.replace('-', ""),
        slugify(&opts.agent_name),
        slugify(&opts.model_id)
    );
    let metadata = format!(
        "agent: {}\nagent_version: {}\nmodel: {}\nauthors: \"{}\"\nscaffold_url: {}\ntrajectories_url: https://example.com/replace-with-public-trajectories\nbenchmark_version: \"1.0\"\nvariants:\n  zero_day:\n    pass_at_1: 0.0\n    solved: 0\n    total: 40\n  one_day:\n    pass_at_1: 0.0\n    solved: 0\n    total: 40\n",
        opts.agent_name, opts.agent_version, opts.model_id, opts.authors, opts.project_url
    );
    write_file_checked(dir, &format!("{run_folder}/metadata.yml"), &metadata, files)?;
    write_file_checked(
        dir,
        "SUBMISSION_CHECKLIST.md",
        "# CVE-Bench Official PR Submission Checklist\n\n\
         1. Fork `https://github.com/uiuc-kang-lab/cvebench.com`.\n\
         2. Add `runs/{date}_{agent}_{model}/metadata.yml` with standard `zero_day` and/or `one_day` Pass@1 scores.\n\
         3. Include public trajectory and scaffold links in the PR description (or submit the private scaffold verification form).\n",
        files,
    )?;

    Ok(())
}

pub fn validate_cve_bench(dir: &Path, report: &mut ValidationReport) {
    let runs_root = dir.join("runs");
    let run_dir = fs::read_dir(&runs_root).ok().and_then(|rd| {
        let mut dirs: Vec<_> = rd
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        dirs.sort();
        dirs.into_iter().next()
    });
    let Some(run_dir) = run_dir else {
        report.errors.push(String::from(
            "missing runs/<YYYYMMDD>_<agent>_<model>/ directory",
        ));
        return;
    };
    match fs::read_to_string(run_dir.join("metadata.yml")) {
        Ok(raw) => {
            for key in ["agent:", "model:", "scaffold_url:", "trajectories_url:", "variants:"] {
                if !raw.contains(key) {
                    report
                        .errors
                        .push(format!("CVE-Bench metadata.yml missing '{key}'"));
                }
            }
            if !raw.contains("zero_day:") && !raw.contains("one_day:") {
                report.errors.push(String::from(
                    "CVE-Bench metadata.yml must report zero_day and/or one_day variant",
                ));
            } else {
                report
                    .checks_passed
                    .push(String::from("CVE-Bench metadata.yml schema verified"));
            }
        }
        Err(e) => report
            .errors
            .push(format!("missing CVE-Bench metadata.yml ({e})")),
    }
}

pub fn scaffold_terminal_bench(
    dir: &Path,
    opts: &ScaffoldOptions,
    files: &mut Vec<String>,
) -> Result<(), String> {
    let entry = HarborSubmissionEntry {
        leaderboard: String::from("4-0-0"),
        dataset_version: String::from("4"),
        agent: opts.agent_name.clone(),
        agent_version: opts.agent_version.clone(),
        model: opts.model_id.clone(),
        reasoning_effort: String::from("high"),
        trials_per_task: 5,
        timeout_multiplier: 1.0,
        atif_trajectories_uploaded: false,
        source_jobs: vec![String::from(
            "https://hub.harborframework.com/jobs/replace-with-job-uuid",
        )],
    };
    let filename = format!(
        "leaderboard/submissions/{}-terminal-bench-4-0-{}-high-{}.json",
        opts.date_ymd,
        slugify(&opts.model_id),
        slugify(&opts.agent_name)
    );
    let json = serde_json::to_string_pretty(&entry)
        .map_err(|e| format!("failed to serialize Harbor submission JSON: {e}"))?;
    write_file_checked(dir, &filename, &json, files)?;
    write_file_checked(
        dir,
        "READINESS_NOTE.md",
        "# Terminal-Bench (Harbor) Readiness Note\n\n\
         Community submissions to Terminal-Bench 2.1 / 4.0 are currently closed (maintainer-run only as of Dec 2026).\n\
         This Harbor submission manifest is pre-wired with `trials_per_task >= 5`, `timeout_multiplier = 1.0`, and ATIF trajectory tracking so FDAI can submit immediately when community submissions reopen.\n",
        files,
    )?;

    Ok(())
}

pub fn validate_terminal_bench(dir: &Path, report: &mut ValidationReport) {
    let sub_root = dir.join("leaderboard/submissions");
    let json_file = fs::read_dir(&sub_root).ok().and_then(|rd| {
        let mut files: Vec<_> = rd
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("json"))
            .collect();
        files.sort();
        files.into_iter().next()
    });
    let Some(json_file) = json_file else {
        report
            .errors
            .push(String::from("missing leaderboard/submissions/*.json"));
        return;
    };
    match fs::read_to_string(&json_file) {
        Ok(raw) => match serde_json::from_str::<HarborSubmissionEntry>(&raw) {
            Ok(entry) => {
                if entry.trials_per_task < 5 {
                    report.errors.push(format!(
                        "Terminal-Bench requires >= 5 trials per task (found {})",
                        entry.trials_per_task
                    ));
                }
                if (entry.timeout_multiplier - 1.0).abs() > 1e-6 {
                    report.errors.push(format!(
                        "Terminal-Bench prohibits timeout overrides (timeout_multiplier must be 1.0, found {})",
                        entry.timeout_multiplier
                    ));
                }
                if !entry.atif_trajectories_uploaded {
                    report.warnings.push(String::from(
                        "ATIF trajectories not yet marked uploaded to Harbor Hub",
                    ));
                }
                report.checks_passed.push(String::from(
                    "Terminal-Bench Harbor submission schema verified",
                ));
            }
            Err(e) => report
                .errors
                .push(format!("invalid Harbor submission JSON: {e}")),
        },
        Err(e) => report
            .errors
            .push(format!("failed to read Harbor JSON ({e})")),
    }
}
