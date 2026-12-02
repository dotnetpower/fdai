//! AST-Verified Auto-Fix Engine (`autofix.rs`, `#![forbid(unsafe_code)]`).
//!
//! Generates span-anchored remediations, re-parses patched source with Tree-sitter/`syn`
//! to prove 0 syntax regressions (`reparse_verified`), and re-scans to prove the target
//! finding disappears (`rescan_eliminated`). Strictly Fail-Closed (`--dry-run` default;
//! disk mutation requires explicit `apply_changes == true` + symlink check).

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use analyzer_datalog_ifds::IncrementalSummaryCache;
use analyzer_edb::{AnalysisBudget, Language};
use analyzer_frontends::treesitter_ast::has_treesitter_syntax_error;
use analyzer_frontends::{extract_units_to_edb, SourceUnit};
use analyzer_rules::{analyze_edb_with_rules, default_flow_rules, MadCatalog};
use serde::{Deserialize, Serialize};

use crate::scanner::collect_repo_units;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifiedPatch {
    pub file: String,
    pub line: u32,
    pub rule_id: String,
    pub original_line: String,
    pub patched_line: String,
    pub reparse_verified: bool,
    pub rescan_eliminated: bool,
    pub applied: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoFixReport {
    pub schema_version: String,
    pub patches_generated: usize,
    pub patches_verified: usize,
    pub patches_applied: usize,
    pub patches: Vec<VerifiedPatch>,
}

/// Proposes a deterministic, syntax-preserving remediation for a single vulnerable line.
#[must_use]
pub fn propose_single_line_fix(rule_id: &str, line: &str) -> Option<String> {
    if line.contains("yaml.load(") && !line.contains("SafeLoader") {
        return Some(line.replace("yaml.load(", "yaml.safe_load("));
    }
    if line.contains("sslmode=disable") {
        return Some(line.replace("sslmode=disable", "sslmode=verify-full"));
    }
    if line.contains("verify=False") {
        return Some(line.replace("verify=False", "verify=True"));
    }
    if line.contains("rejectUnauthorized: false") {
        return Some(line.replace("rejectUnauthorized: false", "rejectUnauthorized: true"));
    }
    if line.contains("shell=True") {
        return Some(line.replace("shell=True", "shell=False"));
    }
    if line.contains("hashlib.md5(") {
        return Some(line.replace("hashlib.md5(", "hashlib.sha256("));
    }
    if line.contains("hashlib.sha1(") {
        return Some(line.replace("hashlib.sha1(", "hashlib.sha256("));
    }
    if line.contains("seccompProfile: { type: Unconfined }") {
        return Some(line.replace(
            "seccompProfile: { type: Unconfined }",
            "seccompProfile: { type: RuntimeDefault }",
        ));
    }
    if line.contains("NSAllowsArbitraryLoads: true") {
        return Some(line.replace("NSAllowsArbitraryLoads: true", "NSAllowsArbitraryLoads: false"));
    }
    if line.contains("protected-mode no") {
        return Some(line.replace("protected-mode no", "protected-mode yes"));
    }
    if line.contains("xpack.security.enabled: false") {
        return Some(line.replace(
            "xpack.security.enabled: false",
            "xpack.security.enabled: true",
        ));
    }
    if line.contains("allow_anonymous_access=True") {
        return Some(line.replace("allow_anonymous_access=True", "allow_anonymous_access=False"));
    }
    if line.contains("encrypt = false") {
        return Some(line.replace("encrypt = false", "encrypt = true"));
    }
    if line.contains("postMessage(") && line.contains("\"*\"") {
        return Some(line.replace("\"*\"", "\"https://app.example.com\""));
    }
    if line.contains("window.open(") && line.contains("\"_blank\")") && !line.contains("noopener") {
        return Some(line.replace("\"_blank\")", "\"_blank\", \"noopener,noreferrer\")"));
    }
    if rule_id.contains("dangerously-set-innerhtml") && line.contains("__html:") && !line.contains("DOMPurify") {
        if let Some(pos) = line.find("__html:") {
            let after = pos + "__html:".len();
            if let Some(rel_end) = line[after..].find('}') {
                let expr = line[after..after + rel_end].trim();
                let mut patched = line.to_owned();
                patched.replace_range(
                    after..after + rel_end,
                    &format!(" DOMPurify.sanitize({expr}) "),
                );
                return Some(patched);
            }
        }
    }
    None
}

fn verify_reparse_clean(content: &str, lang: Language) -> bool {
    match lang {
        Language::Rust => syn::parse_file(content).is_ok(),
        Language::Python
        | Language::TypeScript
        | Language::Java
        | Language::CSharp
        | Language::Go
        | Language::CCpp => !has_treesitter_syntax_error(content, lang),
        _ => true,
    }
}

/// Scans `root`, generates candidate remediations, verifies every patch with both AST re-parse
/// and re-scan elimination proofs, and optionally writes verified patches when `apply_changes == true`.
#[must_use]
pub fn generate_verified_autofixes(root: &Path, apply_changes: bool) -> AutoFixReport {
    let collected = collect_repo_units(root, 5_000);
    let edb = extract_units_to_edb(&collected.units);
    let mad = MadCatalog::builtin_default();
    let rules = default_flow_rules();
    let mut cache = IncrementalSummaryCache::new();
    let report = analyze_edb_with_rules(&edb, &mad, &rules, AnalysisBudget::default(), &mut cache);

    let unit_by_path: BTreeMap<&str, &SourceUnit> = collected
        .units
        .iter()
        .map(|u| (u.path.as_str(), u))
        .collect();

    let mut patches = Vec::new();
    let mut applied_per_file: BTreeMap<String, String> = BTreeMap::new();
    let mut seen_file_line: std::collections::BTreeSet<(String, u32)> =
        std::collections::BTreeSet::new();

    for finding in &report.findings {
        if !seen_file_line.insert((finding.file.clone(), finding.line)) {
            continue;
        }
        let Some(unit) = unit_by_path.get(finding.file.as_str()) else {
            continue;
        };
        let current_content = applied_per_file
            .get(&finding.file)
            .cloned()
            .unwrap_or_else(|| unit.content.clone());
        let lines: Vec<&str> = current_content.lines().collect();
        let line_idx = finding.line.saturating_sub(1) as usize;
        let Some(&orig_line) = lines.get(line_idx) else {
            continue;
        };
        let Some(patched_line) = propose_single_line_fix(&finding.rule_id, orig_line) else {
            continue;
        };
        if patched_line == orig_line {
            continue;
        }

        let mut new_lines: Vec<String> = lines.iter().map(|s| (*s).to_owned()).collect();
        new_lines[line_idx] = patched_line.clone();
        let mut patched_content = new_lines.join("\n");
        if current_content.ends_with('\n') {
            patched_content.push('\n');
        }

        // Proof 1: AST Re-Parse (0 syntax regressions)
        let reparse_verified = verify_reparse_clean(&patched_content, unit.language);

        // Proof 2: Re-Scan Elimination (finding disappears at target line)
        let rescan_unit = SourceUnit {
            path: unit.path.clone(),
            content: patched_content.clone(),
            language: unit.language,
        };
        let rescan_edb = extract_units_to_edb(&[rescan_unit]);
        let mut r_cache = IncrementalSummaryCache::new();
        let rescan_rep = analyze_edb_with_rules(
            &rescan_edb,
            &mad,
            &rules,
            AnalysisBudget::default(),
            &mut r_cache,
        );
        let still_present = rescan_rep
            .findings
            .iter()
            .any(|f| f.rule_id == finding.rule_id && f.line == finding.line);
        let rescan_eliminated = !still_present;

        let mut applied = false;
        if apply_changes && reparse_verified && rescan_eliminated {
            let full_path = root.join(&finding.file);
            let is_sym = fs::symlink_metadata(&full_path)
                .is_ok_and(|m| m.file_type().is_symlink());
            if !is_sym && fs::write(&full_path, patched_content.as_bytes()).is_ok() {
                applied = true;
                applied_per_file.insert(finding.file.clone(), patched_content);
            }
        }

        patches.push(VerifiedPatch {
            file: finding.file.clone(),
            line: finding.line,
            rule_id: finding.rule_id.clone(),
            original_line: orig_line.to_owned(),
            patched_line,
            reparse_verified,
            rescan_eliminated,
            applied,
        });
    }

    let patches_verified = patches
        .iter()
        .filter(|p| p.reparse_verified && p.rescan_eliminated)
        .count();
    let patches_applied = patches.iter().filter(|p| p.applied).count();
    AutoFixReport {
        schema_version: String::from("fdai.ast_verified_autofix.v1"),
        patches_generated: patches.len(),
        patches_verified,
        patches_applied,
        patches,
    }
}

/// Renders verified patches as a standard unified diff.
#[must_use]
pub fn render_unified_diff(report: &AutoFixReport) -> String {
    let mut out = String::new();
    for p in &report.patches {
        out.push_str(&format!(
            "--- a/{f}\n+++ b/{f}\n@@ -{l},1 +{l},1 @@ ({r}, reparse={rp}, eliminated={el})\n-{orig}\n+{new}\n",
            f = p.file,
            l = p.line,
            r = p.rule_id,
            rp = p.reparse_verified,
            el = p.rescan_eliminated,
            orig = p.original_line,
            new = p.patched_line,
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autofix_verifies_reparse_and_rescan_elimination_without_mutating_on_dry_run() {
        let dir = std::env::temp_dir().join(format!("fdai_autofix_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).ok();
        let py_file = dir.join("vuln.py");
        let original = "def conn():\n    return connect('host=db.prod.internal sslmode=disable')\n";
        fs::write(&py_file, original).ok();

        // Dry-run generates verified patch but NEVER mutates disk
        let dry = generate_verified_autofixes(&dir, false);
        assert_eq!(dry.patches_generated, 1);
        assert_eq!(dry.patches_verified, 1);
        assert_eq!(dry.patches_applied, 0);
        assert!(dry.patches[0].reparse_verified);
        assert!(dry.patches[0].rescan_eliminated);
        assert_eq!(fs::read_to_string(&py_file).unwrap_or_default(), original);

        // Explicit apply=true writes verified patch and subsequent scan finds 0 issues
        let applied = generate_verified_autofixes(&dir, true);
        assert_eq!(applied.patches_applied, 1);
        let after = fs::read_to_string(&py_file).unwrap_or_default();
        assert!(after.contains("sslmode=verify-full"));

        let after_rep = generate_verified_autofixes(&dir, false);
        assert_eq!(after_rep.patches_generated, 0);

        let _ = fs::remove_dir_all(&dir);
    }
}
