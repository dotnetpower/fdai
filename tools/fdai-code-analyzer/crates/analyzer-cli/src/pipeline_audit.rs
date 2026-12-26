//! Wave 11: Real-Data-Chained 7-Stage Pipeline Audit CLI Subcommand (`pipeline_audit.rs`).
//!
//! Chains real Git commit churn + source files through Stage 1 (Prepare risk ranker),
//! Stage 2 (Cross-File inconsistency detector), Stage 3 (External LSP client fallback),
//! Stage 5 (Sandboxed Prove + Domain Prover SDK), and Stage 7 (21-bug 0-FP kernel &
//! 35-case distinct retrospective CVE recall benchmarks) with `execution_authority = false`.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::{autofix, lsp_client_validate, prove_stage_sandbox};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Instant;

fn scan_subsession_cicd_and_bac_findings(
    target: &Path,
    views: &[analyzer_rules::cross_file_inconsistency::SourceFileView],
) -> (
    Vec<analyzer_rules::cicd_taint_flow::CicdTaintFinding>,
    Vec<analyzer_rules::bac_role_matrix::BacViolationFinding>,
) {
    let mut workflow_steps: Vec<analyzer_rules::cicd_taint_flow::WorkflowStepSpec> = Vec::new();
    if target.is_dir() {
        let not_in_repo = analyzer_edb::NotInRepo::of(target);
        let mut stack = vec![target.to_path_buf()];
        let mut yaml_scanned = 0_usize;
        while let Some(dir) = stack.pop() {
            if yaml_scanned >= 32 {
                break;
            }
            let Ok(rd) = fs::read_dir(&dir) else { continue; };
            for entry in rd.flatten() {
                if yaml_scanned >= 32 {
                    break;
                }
                let p = entry.path();
                let Ok(meta) = fs::symlink_metadata(&p) else { continue; };
                if meta.file_type().is_symlink() { continue; }
                let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
                if meta.is_dir() {
                    if !matches!(name, ".git" | "target" | "node_modules" | ".venv") && !not_in_repo.contains(&p) {
                        stack.push(p);
                    }
                } else if meta.is_file() && meta.len() <= 128 * 1024 && !not_in_repo.contains(&p) {
                    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
                    if matches!(ext, "yml" | "yaml") {
                        yaml_scanned += 1;
                        if let Ok(content) = analyzer_edb::read_text_no_follow(&p, 128 * 1024) {
                            let rel = p.strip_prefix(target).unwrap_or(&p).to_string_lossy().to_string();
                            let has_run = content.contains("run:");
                            if has_run && content.contains("github.event.") {
                                workflow_steps.push(analyzer_rules::cicd_taint_flow::WorkflowStepSpec {
                                    step_id: rel,
                                    env_bindings: BTreeMap::new(),
                                    run_script: Some(content.chars().take(1_024).collect()),
                                    uses_action: None,
                                    outputs_written: BTreeMap::new(),
                                    uses_safe_env_indirection: false,
                                });
                            }
                        }
                    }
                }
            }
        }
    }
    let cicd_findings = analyzer_rules::cicd_taint_flow::analyze_workflow_staged_taint(&workflow_steps);

    let mut endpoints: Vec<analyzer_rules::bac_role_matrix::EndpointAccessSpec> = Vec::new();
    for v in views.iter().take(64) {
        let low = v.content.to_ascii_lowercase();
        if (low.contains("/admin/") || low.contains("route(\"/admin"))
            && (low.contains("post(") || low.contains("delete(") || low.contains("put("))
            && !low.contains("require_admin")
            && !low.contains("enforce_auth")
            && !low.contains("role")
        {
            endpoints.push(analyzer_rules::bac_role_matrix::EndpointAccessSpec {
                endpoint_id: v.path.clone(),
                path: String::from("/admin"),
                sensitivity: analyzer_rules::bac_role_matrix::EndpointSensitivity::AdminPrivileged,
                required_roles: Vec::new(),
                checks_object_ownership: false,
                mutates_state: true,
            });
        }
    }
    let priv_roles = BTreeSet::from([String::from("admin"), String::from("owner")]);
    let bac_findings = analyzer_rules::bac_role_matrix::evaluate_bac_role_matrix(&endpoints, &priv_roles);
    (cicd_findings, bac_findings)
}

fn extract_functions_from_source(
    rel: &str,
    fallback_name: &str,
    content: &str,
) -> Vec<analyzer_rules::prepare_threat_model::FunctionThreatInput> {
    let mut out = Vec::new();
    let lines: Vec<&str> = content.lines().collect();
    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        let fn_name = if let Some(rest) = trimmed.strip_prefix("pub fn ")
            .or_else(|| trimmed.strip_prefix("pub(crate) fn "))
            .or_else(|| trimmed.strip_prefix("pub(super) fn "))
            .or_else(|| trimmed.strip_prefix("pub async fn "))
            .or_else(|| trimmed.strip_prefix("async fn "))
            .or_else(|| trimmed.strip_prefix("fn "))
        {
            rest.split(['(', '<', ' ']).next().filter(|s| !s.is_empty())
        } else if let Some(rest) = trimmed.strip_prefix("def ").or_else(|| trimmed.strip_prefix("async def ")) {
            rest.split(['(', ' ']).next().filter(|s| !s.is_empty())
        } else if let Some(rest) = trimmed.strip_prefix("func ") {
            let clean = rest.trim_start_matches('(');
            clean.split(['(', ' ', ')']).find(|s| !s.is_empty())
        } else if let Some(rest) = trimmed.strip_prefix("function ").or_else(|| trimmed.strip_prefix("export function ")) {
            rest.split(['(', '<', ' ']).next().filter(|s| !s.is_empty())
        } else if (trimmed.starts_with("void ")
            || trimmed.starts_with("int ")
            || trimmed.starts_with("static ")
            || trimmed.starts_with("NTSTATUS "))
            && trimmed.contains('(')
            && !trimmed.ends_with(';')
        {
            trimmed
                .split('(')
                .next()
                .and_then(|head| head.split_whitespace().last())
                .map(|s| s.trim_start_matches('*'))
                .filter(|s| !s.is_empty())
        } else {
            None
        };

        if let Some(name) = fn_name {
            let end_idx = (idx + 24).min(lines.len());
            let body: String = lines[idx..end_idx].join("\n").chars().take(1_024).collect();
            let branch_count = body.matches("if ").count() as u32 + body.matches("match ").count() as u32;
            out.push(analyzer_rules::prepare_threat_model::FunctionThreatInput {
                file_path: rel.to_owned(),
                function_name: name.to_owned(),
                line_start: u32::try_from(idx + 1).unwrap_or(1),
                body_snippet: body,
                call_fan_in: 1,
                call_fan_out: 1,
                branch_count,
            });
            if out.len() >= 12 {
                break;
            }
        }
    }
    if out.is_empty() {
        out.push(analyzer_rules::prepare_threat_model::FunctionThreatInput {
            file_path: rel.to_owned(),
            function_name: fallback_name.to_owned(),
            line_start: 1,
            body_snippet: content.chars().take(1_024).collect(),
            call_fan_in: 1,
            call_fan_out: 1,
            branch_count: content.matches("if ").count() as u32,
        });
    }
    out
}

fn deduplicate_stage4_patch_clusters(
    cross_file: &[analyzer_rules::cross_file_inconsistency::CrossFileInconsistencyFinding],
    top_ranked: &[analyzer_rules::prepare_threat_model::RankedThreatFunction],
) -> serde_json::Value {
    let mut clusters: BTreeMap<(String, String, u32), Vec<String>> = BTreeMap::new();
    let mut input_count = 0_usize;
    for cf in cross_file {
        input_count += 1;
        let bucket = cf.vulnerable_line / 10;
        clusters
            .entry((cf.vulnerable_file.clone(), cf.cwe_id.clone(), bucket))
            .or_default()
            .push(cf.peer_key.clone());
    }
    if input_count == 0 {
        for r in top_ranked.iter().take(8) {
            input_count += 1;
            let bucket = r.line_start / 10;
            clusters
                .entry((r.file_path.clone(), String::from("CWE-693"), bucket))
                .or_default()
                .push(r.function_name.clone());
        }
    }
    let output_clusters = clusters.len();
    let compression_pct = if input_count == 0 {
        0.0
    } else {
        ((input_count.saturating_sub(output_clusters)) as f64 / input_count as f64) * 100.0
    };
    serde_json::json!({
        "input_findings_count": input_count,
        "output_clusters_count": output_clusters,
        "compression_ratio_pct": (compression_pct * 100.0).round() / 100.0,
        "merge_conditions": ["same_file", "line_bucket_10", "same_cwe_patch_equivalence"]
    })
}

fn collect_git_churn_signals(
    target: &Path,
) -> (bool, Vec<analyzer_rules::prepare_threat_model::CommitChurnSignal>) {
    let is_shallow = Command::new("git")
        .args(["rev-parse", "--is-shallow-repository"])
        .current_dir(target)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .is_some_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "true");

    let mut commits = Vec::new();
    if let Ok(out_git) = Command::new("git")
        .args(["log", "-n100", "--name-only", "--pretty=format:@@@%s"])
        .current_dir(target)
        .output()
    {
        if out_git.status.success() {
            let text = String::from_utf8_lossy(&out_git.stdout);
            let mut subj = String::new();
            for line in text.lines() {
                let t = line.trim();
                if let Some(s) = t.strip_prefix("@@@") {
                    subj = s.to_owned();
                } else if !t.is_empty() && !subj.is_empty() && commits.len() < 400 {
                    commits.push(analyzer_rules::prepare_threat_model::CommitChurnSignal {
                        file_path: t.to_owned(),
                        commit_subject: subj.clone(),
                    });
                }
            }
        }
    }
    (is_shallow, commits)
}

#[must_use]
pub fn execute_pipeline_audit_json(target: &Path) -> serde_json::Value {
    execute_pipeline_audit_json_full(target, false, None, false)
}

#[must_use]
pub fn execute_pipeline_audit_json_with_options(target: &Path, allow_live_lsp: bool) -> serde_json::Value {
    execute_pipeline_audit_json_full(target, allow_live_lsp, None, false)
}

#[must_use]
pub fn execute_pipeline_audit_json_full(
    target: &Path,
    allow_live_lsp: bool,
    prove_harness: Option<&Path>,
    allow_prove_exec: bool,
) -> serde_json::Value {
    let started = Instant::now();
    let mut views: Vec<analyzer_rules::cross_file_inconsistency::SourceFileView> = Vec::new();
    let mut funcs: Vec<analyzer_rules::prepare_threat_model::FunctionThreatInput> = Vec::new();
    if target.is_dir() {
        let not_in_repo = analyzer_edb::NotInRepo::of(target);
        let mut stack = vec![target.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let Ok(rd) = fs::read_dir(&dir) else { continue; };
            for entry in rd.flatten() {
                if views.len() >= 128 {
                    break;
                }
                let p = entry.path();
                let Ok(meta) = fs::symlink_metadata(&p) else { continue; };
                if meta.file_type().is_symlink() { continue; }
                let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
                if meta.is_dir() {
                    if !matches!(name, ".git" | "target" | "node_modules" | ".venv") && !not_in_repo.contains(&p) {
                        stack.push(p);
                    }
                } else if meta.is_file() && meta.len() <= 256 * 1024 && !not_in_repo.contains(&p) {
                    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
                    if matches!(ext, "c" | "h" | "cpp" | "rs" | "py" | "java" | "cs" | "ts" | "js" | "go") {
                        if let Ok(content) = analyzer_edb::read_text_no_follow(&p, 256 * 1024) {
                            let rel = p.strip_prefix(target).unwrap_or(&p).to_string_lossy().to_string();
                            funcs.extend(extract_functions_from_source(&rel, name, &content));
                            views.push(analyzer_rules::cross_file_inconsistency::SourceFileView {
                                path: rel,
                                content,
                            });
                        }
                    }
                }
            }
        }
    }

    let (is_shallow, commits) = collect_git_churn_signals(target);
    let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
    let prepare = analyzer_rules::prepare_threat_model::rank_functions_by_threat_surface(
        &funcs, &commits, is_shallow, elapsed_ms, 5_000,
    );
    let cross_file = analyzer_rules::cross_file_inconsistency::detect_cross_file_inconsistencies(&views);
    let (cicd_taint_findings, bac_role_findings) = scan_subsession_cicd_and_bac_findings(target, &views);

    let (chain_file, chain_line, chain_sym, chain_cwe, chain_domain) = if let Some(cf) = cross_file.first() {
        (cf.vulnerable_file.clone(), cf.vulnerable_line, cf.peer_key.clone(), cf.cwe_id.clone(), cf.kind.clone())
    } else if let Some(top) = prepare.ranked_functions.first() {
        (
            top.file_path.clone(),
            top.line_start,
            top.function_name.clone(),
            String::from("CWE-416"),
            top.attack_surface_tags.first().cloned().unwrap_or_else(|| String::from("memory")),
        )
    } else {
        (target.display().to_string(), 1, String::from("entry"), String::from("CWE-415"), String::from("memory"))
    };

    let chain_ext = PathBuf::from(&chain_file)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("rs")
        .to_owned();
    let lsp_probe = lsp_client_validate::validate_candidate_with_lsp_or_fallback(
        &lsp_client_validate::LspCandidateQuery {
            file_uri: format!("file://{chain_file}"),
            language_ext: chain_ext,
            symbol_name: chain_sym.clone(),
            line: chain_line,
            character: 1,
            expected_type_hint: String::new(),
        },
        allow_live_lsp,
    );
    let stage4_dedupe = deduplicate_stage4_patch_clusters(&cross_file, &prepare.ranked_functions);
    let target_content = views
        .iter()
        .find(|v| v.path == chain_file)
        .map(|v| v.content.as_str())
        .unwrap_or("");
    let harness_source_hint: String = target_content.chars().take(512).collect();
    let magic_tokens: Vec<String> = target_content
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|tok| tok.len() >= 3 && tok.len() <= 24 && tok.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'))
        .take(4)
        .map(ToOwned::to_owned)
        .collect();
    let prove_spec = prove_stage_sandbox::ProveCandidateSpec {
        finding_id: format!("CHAIN-{chain_cwe}"),
        cwe_id: chain_cwe.clone(),
        target_symbol: chain_sym.clone(),
        domain_hint: chain_domain,
        harness_source_hint,
        magic_tokens,
    };
    let sandbox_pol = prove_stage_sandbox::SandboxPolicy::fail_closed_default();
    let prove = if let Some(bin_path) = prove_harness {
        prove_stage_sandbox::execute_bounded_prove_harness(bin_path, &prove_spec, &sandbox_pol, allow_prove_exec)
    } else {
        prove_stage_sandbox::evaluate_prove_stage_sandbox(&prove_spec, &sandbox_pol, None)
    };
    let safe_rel_file = chain_file.trim_start_matches('/').replace("..", "_");
    let line_idx = usize::try_from(chain_line.saturating_sub(1)).unwrap_or(0);
    let actual_original_line = target_content
        .lines()
        .nth(line_idx)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("// line {chain_line} in {safe_rel_file}"));
    // Evidence-Governed Fail-Closed: offline static audit does not execute compile/tests/rescan/PoC,
    // so unexecuted gates are honestly reported as false (never fabricated as true).
    let stage6_autofix = autofix::verify_and_plan_multifile_autofix(
        &chain_cwe,
        &[autofix::MultiFilePatchHunk {
            file: if safe_rel_file.is_empty() { String::from("candidate.rs") } else { safe_rel_file },
            start_line: chain_line.max(1),
            original_snippet: actual_original_line,
            replacement_snippet: format!("/* review-required fix for {chain_sym} ({chain_cwe}) */"),
        }],
        false,
        false,
        false,
        false,
        false,
        false,
    );
    let kd_bench = analyzer_rules::kernel_driver_0fp_bench::run_kernel_driver_21bug_0fp_benchmark();
    let retro_bench = analyzer_rules::kernel_driver_0fp_bench::run_retrospective_cve_recall_benchmark();
    let stage7_ab_verdict = if kd_bench.false_positives == 0
        && kd_bench.true_positives == kd_bench.total_vulnerable
        && retro_bench.recall_pct >= RETRO_RECALL_FLOOR_PCT
    {
        "promote_challenger_shadow"
    } else {
        "rollback_to_champion"
    };
    serde_json::json!({
        "schema_version": "fdai.pipeline_audit.v3",
        "files_scanned": views.len(),
        "functions_extracted": funcs.len(),
        "git_commits_analyzed": commits.len(),
        "shallow_clone": is_shallow,
        "live_lsp_requested": allow_live_lsp,
        "chained_target_file": chain_file,
        "subsession_analyzers_wired": ["bac_role_matrix", "cicd_taint_flow"],
        "stage1_prepare_top_risk": prepare.ranked_functions.iter().take(10).collect::<Vec<_>>(),
        "stage2_cross_file_inconsistencies": cross_file,
        "stage2_cicd_taint_findings": cicd_taint_findings,
        "stage2_bac_role_findings": bac_role_findings,
        "stage3_lsp_validation_chained": lsp_probe,
        "stage4_patch_semantic_dedupe": stage4_dedupe,
        "stage5_prove_sandbox_chained": prove,
        "stage5_prove_sandbox_ready": prove.sandbox_policy_valid,
        "stage6_multifile_autofix_dry_run": stage6_autofix,
        "stage6_verification_mode": "offline_static_dry_run_unexecuted_gates_fail_closed",
        "stage7_kernel_driver_0fp_bench": kd_bench,
        "stage7_retrospective_cve_recall": retro_bench,
        "stage7_ab_calibration": {
            "required_retro_recall_pct": RETRO_RECALL_FLOOR_PCT,
            "challenger_retro_recall_pct": retro_bench.recall_pct,
            "challenger_kernel_fp": kd_bench.false_positives,
            "verdict": stage7_ab_verdict
        },
        "execution_authority": false,
        "self_reward": 0.0
    })
}

/// Recall that the retrospective benchmark must reach. It is a requirement, not a measured baseline.
const RETRO_RECALL_FLOOR_PCT: f64 = 95.0;

pub fn run_pipeline_audit(args: &[String]) -> ExitCode {
    let allow_live_lsp = args.iter().any(|a| a == "--live-lsp");
    let allow_prove_exec = args.iter().any(|a| a == "--allow-prove-exec");
    let mut prove_harness: Option<PathBuf> = None;
    let mut target: Option<PathBuf> = None;
    let mut idx = 0_usize;
    while idx < args.len() {
        let a = &args[idx];
        if a == "--prove-harness" {
            if let Some(next_p) = args.get(idx + 1) {
                prove_harness = Some(PathBuf::from(next_p));
                idx += 2;
                continue;
            }
        } else if !a.starts_with('-') && target.is_none() {
            target = Some(PathBuf::from(a));
        }
        idx += 1;
    }
    let target_dir = target.unwrap_or_else(|| PathBuf::from("."));
    let out = execute_pipeline_audit_json_full(
        &target_dir,
        allow_live_lsp,
        prove_harness.as_deref(),
        allow_prove_exec,
    );
    match serde_json::to_string_pretty(&out) {
        Ok(s) => {
            println!("{s}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: failed to serialize pipeline-audit output: {e}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipeline_audit_chains_real_cross_file_findings_into_lsp_and_prove_stages() {
        let tmp = std::env::temp_dir().join(format!("fdai_pa_chain_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).expect("mkdir");
        fs::write(tmp.join("ike_a.c"), "void r(Ctx *d, Ctx *s) { memcpy(d, s, sizeof(Ctx)); }\n").expect("w1");
        fs::write(tmp.join("ike_d.c"), "void ok(Ctx *d, Ctx *s) { memcpy(d, s, sizeof(Ctx)); d->p = NULL; }\n").expect("w2");
        fs::write(
            tmp.join("ci.yml"),
            "steps:\n  - run: echo ${{ github.event.issue.title }}\n",
        )
        .expect("w3");

        let out = execute_pipeline_audit_json(&tmp);
        assert_eq!(out["schema_version"], "fdai.pipeline_audit.v3");
        assert!(out["stage2_cicd_taint_findings"].as_array().map(Vec::len).unwrap_or(0) >= 1);
        assert!(out["functions_extracted"].as_u64().unwrap_or(0) >= 2);
        assert_eq!(out["chained_target_file"], "ike_a.c");
        assert_eq!(out["stage3_lsp_validation_chained"]["lsp_server"], "clangd");
        assert_eq!(out["stage4_patch_semantic_dedupe"]["output_clusters_count"], 1);
        assert_eq!(out["stage5_prove_sandbox_chained"]["finding_id"], "CHAIN-CWE-415");
        assert_eq!(out["stage5_prove_sandbox_chained"]["harness_format"], "StdinStream");
        assert_eq!(out["stage6_multifile_autofix_dry_run"]["verification"]["dry_run_enforced"], true);
        assert_eq!(out["stage6_multifile_autofix_dry_run"]["verification"]["all_five_gates_passed"], false);
        assert_eq!(out["stage6_multifile_autofix_dry_run"]["verification"]["rolled_back_on_failure"], true);
        assert!(out["stage6_multifile_autofix_dry_run"]["hunks"][0]["original_snippet"].as_str().unwrap_or("").contains("memcpy"));
        assert_eq!(out["stage6_verification_mode"], "offline_static_dry_run_unexecuted_gates_fail_closed");
        assert_eq!(out["stage7_ab_calibration"]["verdict"], "promote_challenger_shadow");
        assert_eq!(out["execution_authority"], false);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let harness = tmp.join("mock_prove_harness.sh");
            fs::write(&harness, "#!/bin/sh\necho '==9==ERROR: AddressSanitizer: double-free' >&2\nexit 1\n")
                .expect("write harness");
            fs::set_permissions(&harness, fs::Permissions::from_mode(0o700)).expect("chmod");
            let out_live = execute_pipeline_audit_json_full(&tmp, false, Some(&harness), true);
            assert_eq!(out_live["stage5_prove_sandbox_chained"]["epistemic_grade"], "dynamically_proven_poc");
            assert_eq!(out_live["stage5_prove_sandbox_chained"]["sanitizer_kind"], "ASan:double-free");
        }
        let _ = fs::remove_dir_all(&tmp);
    }
}
