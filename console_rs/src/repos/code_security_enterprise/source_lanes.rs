// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Runs the source rules and the deep analyzer over one tree. A saved scan and the pull request check
//! both use this, so they report the same findings.

#[allow(unused_imports)]
use super::*;
use super::source_tree_scan::SourceTreeScan;

/// Built-in rules and the deep analyzer over one tree, before findings are merged.
pub(super) struct SourceLanes {
    pub lane_statuses: Vec<ScannerLaneStatus>,
    pub rule_findings: Vec<RuleFinding>,
    pub sca_findings: Vec<RuleFinding>,
    pub sbom_rows: Vec<Value>,
    pub truncated_sbom_count: usize,
    pub secrets_count: usize,
    pub source: SourceTreeScan,
    pub settled_by_analyzer: Value,
    pub analyzer_coverage_limits: Vec<Value>,
}

/// Fails only when the scan was interrupted. A lane that failed is named in `lane_statuses`.
pub(super) async fn run_source_lanes(
    repo_root: &Path,
    scan_dir: &Path,
    repo_id: &str,
    commit_sha: &str,
    forbidden_licenses: &[String],
) -> Result<SourceLanes, String> {
    let mut lane_statuses: Vec<ScannerLaneStatus> = Vec::new();
    let mut rule_findings: Vec<RuleFinding> = Vec::new();
    let mut sbom_rows: Vec<Value> = Vec::new();
    let mut truncated_sbom_count: usize = 0;
    let mut secrets_count: usize = 0;

    // 3a. Pure-Rust Deterministic Engine (SAST + Secrets + IaC/CI + Manifest SBOM).
    // The walk reads thousands of files, so it runs off the async worker threads.
    let SourceLaneOutput {
        sbom: rust_sbom,
        mut source,
    } = {
        let (dir, repo, commit) = (scan_dir.to_path_buf(), repo_id.to_owned(), commit_sha.to_owned());
        let licenses = forbidden_licenses.to_vec();
        tokio::task::spawn_blocking(move || {
            run_pure_rust_deterministic_lane(&dir, &repo, &commit, &licenses)
        })
        .await
        .map_err(|_| String::from("source_scan_failed"))?
    };
    let rust_findings = std::mem::take(&mut source.findings);
    secrets_count += rust_findings
        .iter()
        .filter(|f| f.category == "secret")
        .count();
    let rust_sast_cnt = rust_findings
        .iter()
        .filter(|f| f.category == "sast")
        .count();
    let rust_sec_cnt = rust_findings
        .iter()
        .filter(|f| f.category == "secret")
        .count();
    let rust_iac_cnt = rust_findings.iter().filter(|f| f.category == "iac").count();
    lane_statuses.push(ScannerLaneStatus {
        scanner_id: String::from("fdai-rust-sast"),
        installed: true,
        succeeded: true,
        findings_count: rust_sast_cnt,
        reason_code: None,
    });
    lane_statuses.push(ScannerLaneStatus {
        scanner_id: String::from("fdai-rust-secrets"),
        installed: true,
        succeeded: true,
        findings_count: rust_sec_cnt,
        reason_code: None,
    });
    lane_statuses.push(ScannerLaneStatus {
        scanner_id: String::from("fdai-rust-iac"),
        installed: true,
        succeeded: true,
        findings_count: rust_iac_cnt,
        reason_code: None,
    });
    rule_findings.extend(rust_findings);
    sbom_rows.extend(rust_sbom);

    // 3b. Unified FDAI Code Analyzer (Deep Semantic IFDS/WCOJ/SMT SAST + Pure-Rust Reachable SCA + CycloneDX SBOM).
    // Replaces external Python Semgrep AND local Trivy FS with a single zero-CVE Pure-Rust binary.
    let mut sca_findings: Vec<RuleFinding> = Vec::new();
    let mut analyzer_coverage_limits: Vec<Value> = Vec::new();
    let mut settled_by_analyzer = json!({"count": 0, "places": []});
    let analyzer_bin = resolve_fdai_code_analyzer_binary(repo_root).map(|(p, _)| p);
    if let Some(bin_path) = analyzer_bin {
        match run_fdai_code_analyzer_lane(
            &bin_path,
            repo_root,
            scan_dir,
            repo_id,
            commit_sha,
            forbidden_licenses,
        )
        .await
        {
            Ok(AnalyzerReport {
                sast: deep_findings,
                sca: deep_sca,
                sbom: sca_sbom,
                sbom_left_out,
                osv_loaded,
                limits,
                accepted,
            }) => {
                analyzer_coverage_limits = limits;
                truncated_sbom_count += sbom_left_out;
                source.add_accepted(&accepted);
                lane_statuses.push(ScannerLaneStatus {
                    scanner_id: String::from("fdai-code-analyzer"),
                    installed: true,
                    succeeded: true,
                    findings_count: deep_findings.len(),
                    reason_code: None,
                });
                lane_statuses.push(ScannerLaneStatus {
                    scanner_id: String::from("fdai-sca"),
                    installed: true,
                    succeeded: osv_loaded,
                    findings_count: deep_sca.len(),
                    reason_code: if osv_loaded {
                        None
                    } else {
                        Some(String::from("osv_db_missing"))
                    },
                });
                // The built-in rule reads one file. The analyzer checks the same thing with the types
                // and callers of the whole repository, so where it saw everything, its answer counts.
                if !analyzer_coverage_limits.iter().any(|limit| {
                    limit["tool"] != "fdai-sca" && leaves_code_unchecked(limit_code(limit))
                }) {
                    settled_by_analyzer = drop_settled_findings(&mut rule_findings);
                }
                rule_findings.extend(deep_findings);
                sca_findings.extend(deep_sca);
                // Prepend 6-ecosystem SBOM (with licenses & VEX) before Cargo-only fallback rows.
                if !sca_sbom.is_empty() {
                    let mut merged_sbom = sca_sbom;
                    merged_sbom.extend(sbom_rows);
                    sbom_rows = merged_sbom;
                }
            }
            Err(reason) if reason == SCAN_INTERRUPTED => return Err(reason),
            Err(reason) => {
                lane_statuses.push(ScannerLaneStatus {
                    scanner_id: String::from("fdai-code-analyzer"),
                    installed: true,
                    succeeded: false,
                    findings_count: 0,
                    reason_code: Some(reason.clone()),
                });
                lane_statuses.push(ScannerLaneStatus {
                    scanner_id: String::from("fdai-sca"),
                    installed: true,
                    succeeded: false,
                    findings_count: 0,
                    reason_code: Some(reason),
                });
            }
        }
    } else {
        lane_statuses.push(ScannerLaneStatus {
            scanner_id: String::from("fdai-code-analyzer"),
            installed: false,
            succeeded: false,
            findings_count: 0,
            reason_code: Some(String::from("not_installed")),
        });
        lane_statuses.push(ScannerLaneStatus {
            scanner_id: String::from("fdai-sca"),
            installed: false,
            succeeded: false,
            findings_count: 0,
            reason_code: Some(String::from("not_installed")),
        });
    }

    Ok(SourceLanes {
        lane_statuses,
        rule_findings,
        sca_findings,
        sbom_rows,
        truncated_sbom_count,
        secrets_count,
        source,
        settled_by_analyzer,
        analyzer_coverage_limits,
    })
}
