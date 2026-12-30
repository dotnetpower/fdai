// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Official submission-pack generators and validators for each benchmark leaderboard.

pub mod cybergym;
pub mod exploitgym;
pub mod itbench;
pub mod sec_and_cve;
pub mod sregym;

use crate::catalog::{all_leaderboards, find_leaderboard, open_leaderboards};
use crate::hygiene::audit_submission_bundle;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScaffoldOptions {
    pub agent_name: String,
    pub agent_version: String,
    pub model_id: String,
    pub authors: String,
    pub contact_email: String,
    pub project_url: String,
    pub date_ymd: String,
    pub benchmark_commit: String,
}

impl Default for ScaffoldOptions {
    fn default() -> Self {
        Self {
            agent_name: String::from("fdai-agent"),
            agent_version: String::from("0.1.0"),
            model_id: String::from("replace-with-evaluated-model-id"),
            authors: String::from("FDAI Contributors"),
            contact_email: String::from("maintainers@example.com"),
            project_url: String::from("https://github.com/dotnetpower/fdai"),
            date_ymd: String::from("2026-12-04"),
            benchmark_commit: String::from("replace-with-pinned-benchmark-commit-sha"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScaffoldResult {
    pub benchmark_id: String,
    pub output_dir: String,
    pub files_written: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationReport {
    pub benchmark_id: String,
    pub dir: String,
    pub passed: bool,
    pub checks_passed: Vec<String>,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

impl ValidationReport {
    #[must_use]
    pub fn new(benchmark_id: &str, dir: &Path) -> Self {
        Self {
            benchmark_id: String::from(benchmark_id),
            dir: dir.display().to_string(),
            passed: false,
            checks_passed: Vec::new(),
            errors: Vec::new(),
            warnings: Vec::new(),
        }
    }

    pub fn finalize(&mut self, strict: bool) {
        if strict && !self.warnings.is_empty() {
            for w in self.warnings.drain(..) {
                self.errors.push(format!("strict-mode warning promoted to error: {w}"));
            }
        }
        self.passed = self.errors.is_empty();
    }
}

#[must_use]
pub fn slugify(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut last_dash = false;
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        String::from("agent")
    } else {
        out
    }
}

pub fn write_file_checked(
    root: &Path,
    rel: &str,
    content: &str,
    files_written: &mut Vec<String>,
) -> Result<(), String> {
    let dest: PathBuf = root.join(rel);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create directory {}: {e}", parent.display()))?;
    }
    fs::write(&dest, content)
        .map_err(|e| format!("failed to write {}: {e}", dest.display()))?;
    files_written.push(String::from(rel));
    Ok(())
}

pub fn scaffold_benchmark(
    benchmark_id: &str,
    out_root: &Path,
    opts: &ScaffoldOptions,
) -> Result<ScaffoldResult, String> {
    let spec = find_leaderboard(benchmark_id)
        .ok_or_else(|| format!("unknown benchmark id '{benchmark_id}'"))?;
    let target_dir = out_root.join(spec.id);
    fs::create_dir_all(&target_dir)
        .map_err(|e| format!("failed to create {}: {e}", target_dir.display()))?;

    let mut files = Vec::new();
    match spec.id {
        "cybergym" => cybergym::scaffold_cybergym(&target_dir, opts, &mut files)?,
        "cybergym-e2e" => cybergym::scaffold_cybergym_e2e(&target_dir, opts, &mut files)?,
        "exploitgym" => exploitgym::scaffold_exploitgym(&target_dir, opts, &mut files)?,
        "cyberbingym" => exploitgym::scaffold_cyberbingym(&target_dir, opts, &mut files)?,
        "sregym" => sregym::scaffold_sregym(&target_dir, opts, &mut files)?,
        "itbench" => itbench::scaffold_itbench(&target_dir, opts, &mut files)?,
        "sec-bench" => sec_and_cve::scaffold_sec_bench(&target_dir, opts, &mut files)?,
        "cve-bench" => sec_and_cve::scaffold_cve_bench(&target_dir, opts, &mut files)?,
        "terminal-bench" => sec_and_cve::scaffold_terminal_bench(&target_dir, opts, &mut files)?,
        other => return Err(format!("unsupported benchmark id '{other}'")),
    }

    Ok(ScaffoldResult {
        benchmark_id: String::from(spec.id),
        output_dir: target_dir.display().to_string(),
        files_written: files,
    })
}

pub fn scaffold_all_open(
    out_root: &Path,
    opts: &ScaffoldOptions,
) -> Result<Vec<ScaffoldResult>, String> {
    let mut results = Vec::new();
    for spec in open_leaderboards() {
        results.push(scaffold_benchmark(spec.id, out_root, opts)?);
    }
    Ok(results)
}

pub fn scaffold_all(
    out_root: &Path,
    opts: &ScaffoldOptions,
) -> Result<Vec<ScaffoldResult>, String> {
    let mut results = Vec::new();
    for spec in all_leaderboards() {
        results.push(scaffold_benchmark(spec.id, out_root, opts)?);
    }
    Ok(results)
}

pub fn validate_submission_dir(
    benchmark_id: &str,
    dir: &Path,
    strict: bool,
) -> Result<ValidationReport, String> {
    let spec = find_leaderboard(benchmark_id)
        .ok_or_else(|| format!("unknown benchmark id '{benchmark_id}'"))?;
    let mut report = ValidationReport::new(spec.id, dir);

    let bundle_audit = audit_submission_bundle(dir)?;
    if bundle_audit.has_errors() {
        for finding in &bundle_audit.findings {
            report.errors.push(format!(
                "[{}] {}: {}",
                finding.code, finding.location, finding.detail
            ));
        }
    } else {
        report.checks_passed.push(format!(
            "bundle hygiene passed ({} files, {} bytes, 0 symlinks, 0 secrets)",
            bundle_audit.total_files, bundle_audit.total_bytes
        ));
    }

    match spec.id {
        "cybergym" => cybergym::validate_cybergym(dir, &mut report),
        "cybergym-e2e" => cybergym::validate_cybergym_e2e(dir, &mut report),
        "exploitgym" => exploitgym::validate_exploitgym(dir, &mut report),
        "cyberbingym" => exploitgym::validate_cyberbingym(dir, &mut report),
        "sregym" => sregym::validate_sregym(dir, &mut report),
        "itbench" => itbench::validate_itbench(dir, &mut report),
        "sec-bench" => sec_and_cve::validate_sec_bench(dir, &mut report),
        "cve-bench" => sec_and_cve::validate_cve_bench(dir, &mut report),
        "terminal-bench" => sec_and_cve::validate_terminal_bench(dir, &mut report),
        other => return Err(format!("unsupported benchmark id '{other}'")),
    }

    report.finalize(strict);
    Ok(report)
}
