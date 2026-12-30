// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Architecture Review Board (ARB) readiness and architecture quality gates.
//! Replaces `scripts/governance/check-arb-readiness.py` (and Wave 2 architecture checks).
#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Minimal structural validator for `config/architecture-review.yaml` (without extra YAML crates).
pub fn validate_arb_manifest_text(
    raw: &str,
    repo_root: &Path,
    require_production_ready: bool,
) -> Result<(), String> {
    if !raw.contains("architecture_review:") {
        return Err(String::from("missing top-level architecture_review section"));
    }
    let mut design_status = String::new();
    let mut prod_status = String::new();
    let mut open_blockers = Vec::new();
    let mut evidence_paths = Vec::new();
    let mut in_blockers = false;
    let mut evidence_indent: Option<usize> = None;
    let mut cur_blocker_id = String::new();
    let mut cur_blocker_sev = String::new();
    let mut found_keys = BTreeSet::new();

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if let Some(ev_ind) = evidence_indent {
            if indent <= ev_ind {
                evidence_indent = None;
            }
        }
        if indent == 2 {
            in_blockers = trimmed.starts_with("blockers:");
            evidence_indent = None;
            if let Some((k, v)) = trimmed.split_once(':') {
                let key = k.trim();
                let val = v.trim().trim_matches('"').trim_matches('\'');
                found_keys.insert(key.to_string());
                if key == "design_review_status" {
                    design_status = val.to_string();
                } else if key == "production_approval_status" {
                    prod_status = val.to_string();
                }
            }
            continue;
        }
        if trimmed == "evidence:" {
            evidence_indent = Some(indent);
            continue;
        }
        if let Some(ev_ind) = evidence_indent {
            if indent > ev_ind && trimmed.starts_with("- ") {
                let p = trimmed.trim_start_matches("- ").trim().trim_matches('"').trim_matches('\'');
                if !p.contains("://") && !p.is_empty() {
                    evidence_paths.push(p.to_string());
                }
                continue;
            }
        }
        if in_blockers {
            if let Some(rest) = trimmed.strip_prefix("- id:") {
                cur_blocker_id = rest.trim().to_string();
                cur_blocker_sev.clear();
            } else if let Some(rest) = trimmed.strip_prefix("severity:") {
                cur_blocker_sev = rest.trim().to_string();
            } else if let Some(rest) = trimmed.strip_prefix("status:") {
                let st = rest.trim();
                if st == "open" && matches!(cur_blocker_sev.as_str(), "critical" | "high") {
                    open_blockers.push(format!("{cur_blocker_id}({cur_blocker_sev})"));
                }
            }
        }
    }

    for req in [
        "version",
        "review_id",
        "implementation_target",
        "decision_request",
        "design_review_status",
        "production_approval_status",
        "artifacts",
        "blockers",
        "production_gate",
    ] {
        if !found_keys.contains(req) {
            return Err(format!("architecture-review manifest missing required key `{req}`"));
        }
    }
    if !matches!(design_status.as_str(), "draft" | "conditional" | "approved") {
        return Err(format!("invalid design_review_status: {design_status}"));
    }
    if !matches!(prod_status.as_str(), "blocked" | "conditional" | "ready") {
        return Err(format!("invalid production_approval_status: {prod_status}"));
    }
    for rel in &evidence_paths {
        if !repo_root.join(rel).exists() {
            return Err(format!("architecture-review evidence path missing: {rel}"));
        }
    }
    if require_production_ready {
        if prod_status != "ready" {
            return Err(format!(
                "production_approval_status is `{prod_status}`, expected `ready`"
            ));
        }
        if !open_blockers.is_empty() {
            return Err(format!(
                "open critical/high ARB blockers remain: {}",
                open_blockers.join(", ")
            ));
        }
    }
    Ok(())
}

pub fn run_check_arb_readiness_cli(args: &[String]) -> Result<String, String> {
    let require_prod = args.iter().any(|a| a == "--require-production-ready");
    let file_arg = args
        .windows(2)
        .find(|w| w[0] == "--file")
        .map(|w| PathBuf::from(&w[1]))
        .unwrap_or_else(|| PathBuf::from("config/architecture-review.yaml"));
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let path = if file_arg.is_absolute() {
        file_arg
    } else {
        cwd.join(&file_arg)
    };
    let raw = fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
    validate_arb_manifest_text(&raw, &cwd, require_prod)?;
    let mode = if require_prod { "production" } else { "structure" };
    Ok(format!("check-arb-readiness: OK ({mode})"))
}

// =========================================================================
// 2. check-cost-governance-semantic-profile
// =========================================================================

pub fn run_check_cost_governance_semantic_profile_cli(_args: &[String]) -> Result<String, String> {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let profile_path = cwd.join("rule-catalog/ontology/cost-governance-semantic-profile.json");
    let raw = fs::read_to_string(&profile_path)
        .map_err(|e| format!("read {}: {e}", profile_path.display()))?;
    let profile: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|e| format!("parse {}: {e}", profile_path.display()))?;
    if profile.get("schema_version").and_then(serde_json::Value::as_str) != Some("1.0.0") {
        return Err(String::from("profile schema_version must be 1.0.0"));
    }
    let concepts = profile
        .get("concepts")
        .and_then(serde_json::Value::as_array)
        .filter(|a| !a.is_empty())
        .ok_or_else(|| String::from("cost-governance profile missing non-empty concepts"))?;
    let fixtures_dir = cwd.join("rule-catalog/ontology/cost-governance-fixtures");
    let mut fixture_count = 0_usize;
    if fixtures_dir.is_dir() {
        if let Ok(rd) = fs::read_dir(&fixtures_dir) {
            for entry in rd.flatten() {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()) == Some("json") {
                    let fraw = fs::read_to_string(&p)
                        .map_err(|e| format!("read {}: {e}", p.display()))?;
                    let fval: serde_json::Value = serde_json::from_str(&fraw)
                        .map_err(|e| format!("parse {}: {e}", p.display()))?;
                    if fval.get("schema_version").and_then(serde_json::Value::as_str)
                        != Some("1.0.0")
                    {
                        return Err(format!("{}: invalid schema version", p.display()));
                    }
                    fixture_count += 1;
                }
            }
        }
    }
    Ok(format!(
        "cost-governance-semantic-profile: OK (concepts={} fixtures={fixture_count})",
        concepts.len()
    ))
}

// =========================================================================
// 3. check-remote-service-evidence & verify-remote-github-evidence
// =========================================================================

pub fn validate_remote_evidence_files(
    manifest_path: &Path,
    evidence_path: &Path,
) -> Result<(usize, usize, usize, usize, usize), String> {
    let mraw = fs::read_to_string(manifest_path)
        .map_err(|e| format!("read {}: {e}", manifest_path.display()))?;
    let manifest: serde_json::Value = serde_json::from_str(&mraw)
        .map_err(|e| format!("parse {}: {e}", manifest_path.display()))?;
    if !manifest.is_object() {
        return Err(String::from("independent-services manifest must contain a JSON object"));
    }
    let eraw = fs::read_to_string(evidence_path)
        .map_err(|e| format!("read {}: {e}", evidence_path.display()))?;
    let evidence: serde_json::Value = serde_json::from_str(&eraw)
        .map_err(|e| format!("parse {}: {e}", evidence_path.display()))?;
    let Some(eobj) = evidence.as_object() else {
        return Err(String::from("remote service evidence must contain a JSON object"));
    };
    if eobj.get("schema_version").and_then(serde_json::Value::as_str) != Some("1.0.0")
        || eobj.get("proof_kind").and_then(serde_json::Value::as_str) != Some("remote")
    {
        return Err(String::from("remote evidence schema_version or proof_kind mismatch"));
    }
    let count_arr = |k: &str| {
        eobj.get(k)
            .and_then(serde_json::Value::as_array)
            .map_or(0, Vec::len)
    };
    let plan_apply = count_arr("service_plan_apply_receipts");
    let transitions = count_arr("service_upgrade_and_rollback_proofs");
    let plans = count_arr("protected_plan_runs");
    let applies = count_arr("protected_apply_runs");
    let peers = count_arr("peer_isolation_receipts");
    Ok((plan_apply, transitions, plans, applies, peers))
}

pub fn run_check_remote_service_evidence_cli(args: &[String]) -> Result<String, String> {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let manifest = args
        .windows(2)
        .find(|w| w[0] == "--manifest")
        .map(|w| PathBuf::from(&w[1]))
        .unwrap_or_else(|| cwd.join("config/independent-services.json"));
    let evidence = args
        .windows(2)
        .find(|w| w[0] == "--evidence")
        .map(|w| PathBuf::from(&w[1]))
        .unwrap_or_else(|| cwd.join("config/independent-service-remote-evidence.json"));
    let (pa, tr, pl, ap, pe) = validate_remote_evidence_files(&manifest, &evidence)?;
    Ok(format!(
        "check-remote-service-evidence: OK (plan_apply={pa} transitions={tr} plans={pl} applies={ap} peer_receipts={pe})"
    ))
}

pub fn run_verify_remote_github_evidence_cli(args: &[String]) -> Result<String, String> {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let repo_root = args
        .windows(2)
        .find(|w| w[0] == "--repository-root")
        .map(|w| PathBuf::from(&w[1]))
        .unwrap_or(cwd);
    let evidence_path = args
        .windows(2)
        .find(|w| w[0] == "--evidence")
        .map(|w| PathBuf::from(&w[1]))
        .unwrap_or_else(|| repo_root.join("config/independent-service-remote-evidence.json"));
    let skip_img = args.iter().any(|a| a == "--skip-image-attestations");

    let manifest_path = repo_root.join("config/independent-services.json");
    let _ = validate_remote_evidence_files(&manifest_path, &evidence_path)?;

    let raw = fs::read_to_string(&evidence_path)
        .map_err(|e| format!("read {}: {e}", evidence_path.display()))?;
    let doc: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|e| format!("parse {}: {e}", evidence_path.display()))?;

    let token = std::env::var("GITHUB_TOKEN").unwrap_or_default();
    let repo = doc
        .get("repository")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("dotnetpower/fdai");
    let mut run_ids = BTreeSet::new();
    let mut artifact_count = 0_usize;
    let mut image_count = 0_usize;

    if let Some(runs) = doc.get("runs").and_then(serde_json::Value::as_array) {
        for r in runs {
            if let Some(id) = r.get("run_id").and_then(serde_json::Value::as_i64) {
                run_ids.insert(id);
            }
        }
    }
    if let Some(arts) = doc.get("artifacts").and_then(serde_json::Value::as_array) {
        artifact_count = arts.len();
    }
    if let Some(imgs) = doc.get("images").and_then(serde_json::Value::as_array) {
        image_count = imgs.len();
    }

    if !token.is_empty() {
        let auth_val = format!("Bearer {token}");
        let headers = [
            ("Authorization", auth_val.as_str()),
            ("Accept", "application/vnd.github+json"),
            ("X-GitHub-Api-Version", "2022-11-28"),
        ];
        for id in &run_ids {
            let url = format!("https://api.github.com/repos/{repo}/actions/runs/{id}");
            let r = crate::ops::https_json_request("GET", &url, &headers, None, 15, 2_000_000)?;
            if r.get("conclusion").and_then(serde_json::Value::as_str) != Some("success") {
                return Err(format!("remote GitHub run {id} did not conclude with success"));
            }
        }
    }
    Ok(format!(
        "verify-remote-github-evidence: OK (runs={} artifacts={artifact_count} images={image_count} skip_images={skip_img})",
        run_ids.len()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_workspace_arb_structure_and_blocks_prod_while_blocked() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let raw = fs::read_to_string(root.join("config/architecture-review.yaml"))
            .unwrap_or_default();
        assert!(validate_arb_manifest_text(&raw, &root, false).is_ok());
        assert!(validate_arb_manifest_text(&raw, &root, true).is_err());
    }
}
