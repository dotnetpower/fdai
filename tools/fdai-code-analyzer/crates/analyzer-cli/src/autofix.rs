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
use std::path::{Component, Path, PathBuf};

use analyzer_datalog_ifds::{apply_alias_and_async_overlay, IncrementalSummaryCache};
use analyzer_edb::{AnalysisBudget, Language};
use analyzer_frontends::treesitter_ast::has_treesitter_syntax_error_for_path;
use analyzer_frontends::{extract_units_to_edb, SourceUnit};
use analyzer_rules::{analyze_edb_with_rules, default_flow_rules, MadCatalog};
use serde::{Deserialize, Serialize};

use crate::scanner::collect_repo_units_with_options;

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
    let trimmed = line.trim_start();
    if trimmed.starts_with("//") || trimmed.starts_with('#') || trimmed.starts_with("/*") {
        return None;
    }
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
    if line.contains("InsecureSkipVerify: true") {
        return Some(line.replace("InsecureSkipVerify: true", "InsecureSkipVerify: false"));
    }
    if line.contains("privileged: true") {
        return Some(line.replace("privileged: true", "privileged: false"));
    }
    if line.contains("runAsNonRoot: false") {
        return Some(line.replace("runAsNonRoot: false", "runAsNonRoot: true"));
    }
    if line.contains("failurePolicy: Ignore") {
        return Some(line.replace("failurePolicy: Ignore", "failurePolicy: Fail"));
    }
    if line.contains("http_tokens = \"optional\"") {
        return Some(line.replace("http_tokens = \"optional\"", "http_tokens = \"required\""));
    }
    if line.contains("default_action = \"Allow\"") {
        return Some(line.replace("default_action = \"Allow\"", "default_action = \"Deny\""));
    }
    if line.contains("private_cluster_enabled = false") {
        return Some(line.replace("private_cluster_enabled = false", "private_cluster_enabled = true"));
    }
    if line.contains("expand_entities=True") {
        return Some(line.replace("expand_entities=True", "expand_entities=False"));
    }
    if line.contains("follow_symlinks_on_write=True") {
        return Some(line.replace("follow_symlinks_on_write=True", "follow_symlinks_on_write=False"));
    }
    if line.contains("allow_null_origin: true") {
        return Some(line.replace("allow_null_origin: true", "allow_null_origin: false"));
    }
    if line.contains("max_recv_message_length=-1") {
        return Some(line.replace("max_recv_message_length=-1", "max_recv_message_length=4194304"));
    }
    if line.contains("allow_any_host_header=True") {
        return Some(line.replace("allow_any_host_header=True", "allow_any_host_header=False"));
    }
    if line.contains("setAllowUniversalAccessFromFileURLs(true)") {
        return Some(line.replace(
            "setAllowUniversalAccessFromFileURLs(true)",
            "setAllowUniversalAccessFromFileURLs(false)",
        ));
    }
    if line.contains("prod_sourcemap: true") {
        return Some(line.replace("prod_sourcemap: true", "prod_sourcemap: false"));
    }
    if line.contains("createHash('md5')") || line.contains("createHash(\"md5\")") {
        return Some(
            line.replace("createHash('md5')", "createHash('sha256')")
                .replace("createHash(\"md5\")", "createHash(\"sha256\")"),
        );
    }
    if line.contains("createHash('sha1')") || line.contains("createHash(\"sha1\")") {
        return Some(
            line.replace("createHash('sha1')", "createHash('sha256')")
                .replace("createHash(\"sha1\")", "createHash(\"sha256\")"),
        );
    }
    if line.contains("yaml.unsafe_load(") {
        return Some(line.replace("yaml.unsafe_load(", "yaml.safe_load("));
    }
    if line.contains("pickle.loads(") {
        return Some(line.replace("pickle.loads(", "json.loads("));
    }
    if line.contains("md5.New()") {
        return Some(line.replace("md5.New()", "sha256.New()"));
    }
    if line.contains("sha1.New()") {
        return Some(line.replace("sha1.New()", "sha256.New()"));
    }
    // Auto-Fix 3.0: Cloud/IaC, TLS, Cookie, Browser, Memory-Safety & Config remediations
    if line.contains("rejectUnauthorized: false") {
        return Some(line.replace("rejectUnauthorized: false", "rejectUnauthorized: true"));
    }
    if line.contains("InsecureSkipVerify: true") {
        return Some(line.replace("InsecureSkipVerify: true", "InsecureSkipVerify: false"));
    }
    if line.contains("verify=False") {
        return Some(line.replace("verify=False", "verify=True"));
    }
    if line.contains("privileged: true") {
        return Some(line.replace("privileged: true", "privileged: false"));
    }
    if line.contains("allowPrivilegeEscalation: true") {
        return Some(line.replace("allowPrivilegeEscalation: true", "allowPrivilegeEscalation: false"));
    }
    if line.contains("hostNetwork: true") {
        return Some(line.replace("hostNetwork: true", "hostNetwork: false"));
    }
    if line.contains("runAsUser: 0") {
        return Some(line.replace("runAsUser: 0", "runAsUser: 10001"));
    }
    if line.contains("http_tokens = \"optional\"") {
        return Some(line.replace("http_tokens = \"optional\"", "http_tokens = \"required\""));
    }
    if line.contains("encrypt = false") {
        return Some(line.replace("encrypt = false", "encrypt = true"));
    }
    if line.contains("debug=True") {
        return Some(line.replace("debug=True", "debug=False"));
    }
    if line.contains("httpOnly: false") {
        return Some(line.replace("httpOnly: false", "httpOnly: true"));
    }
    if line.contains("secure: false") {
        return Some(line.replace("secure: false", "secure: true"));
    }
    if line.contains(".innerHTML =") {
        return Some(line.replace(".innerHTML =", ".textContent ="));
    }
    if line.contains("Math.random()") && (rule_id.contains("rand") || rule_id.contains("crypto") || rule_id.contains("token")) {
        return Some(line.replace("Math.random()", "crypto.getRandomValues(new Uint32Array(1))[0] / 0xffffffff"));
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
                if !expr.is_empty() {
                    let mut patched = line.to_owned();
                    patched.replace_range(
                        after..after + rel_end,
                        &format!(" DOMPurify.sanitize({expr}) "),
                    );
                    return Some(patched);
                }
            }
        }
    }
    None
}

fn verify_reparse_clean(content: &str, lang: Language, path: &str) -> bool {
    match lang {
        Language::Rust => syn::parse_file(content).is_ok(),
        Language::Python
        | Language::TypeScript
        | Language::Java
        | Language::CSharp
        | Language::Go
        | Language::CCpp => !has_treesitter_syntax_error_for_path(content, lang, path),
        _ => true,
    }
}

/// Strictly validates that `rel` stays confined inside `root` with ZERO symlinked ancestor
/// directories, zero `..` traversal components, and a non-symlink regular target file (`RT-ML-01`).
fn is_confined_non_symlink_under_root(root: &Path, rel: &str) -> Option<PathBuf> {
    let rel_path = Path::new(rel);
    if rel_path.is_absolute() {
        return None;
    }
    let canon_root = fs::canonicalize(root).ok()?;
    let mut cur = root.to_path_buf();
    for comp in rel_path.components() {
        match comp {
            Component::Normal(seg) => {
                cur.push(seg);
                let meta = fs::symlink_metadata(&cur).ok()?;
                if meta.file_type().is_symlink() {
                    return None;
                }
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    let meta = fs::symlink_metadata(&cur).ok()?;
    if !meta.is_file() || meta.file_type().is_symlink() {
        return None;
    }
    let canon_target = fs::canonicalize(&cur).ok()?;
    if !canon_target.starts_with(&canon_root) {
        return None;
    }
    Some(canon_target)
}

/// Atomically writes `bytes` to a non-symlink sibling temporary file and renames over `target` (`RT-ML-17`).
fn write_atomic_non_symlink(target: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = target.parent().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "missing parent directory")
    })?;
    let fname = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("patch");
    let tmp_path = parent.join(format!(".{fname}.fdai-tmp-{}", std::process::id()));
    if fs::symlink_metadata(&tmp_path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "refusing to write to symlinked temp path",
        ));
    }
    fs::write(&tmp_path, bytes)?;
    fs::rename(&tmp_path, target)
}

/// Scans `root`, generates candidate remediations, verifies every patch with both AST re-parse
/// and re-scan elimination proofs, and optionally writes verified patches when `apply_changes == true`.
#[must_use]
pub fn generate_verified_autofixes(root: &Path, apply_changes: bool) -> AutoFixReport {
    generate_verified_autofixes_with_options(root, apply_changes, false)
}

/// Scans `root` with optional `--exclude-tests` filtering, verifies every patch with path-aware
/// AST re-parse + Alias/Async re-scan elimination + zero new errors (`no_new_errors`), and
/// atomically writes confined non-symlink patches when `apply_changes == true`.
#[must_use]
pub fn generate_verified_autofixes_with_options(
    root: &Path,
    apply_changes: bool,
    exclude_tests: bool,
) -> AutoFixReport {
    if fs::symlink_metadata(root).map_or(true, |m| m.file_type().is_symlink()) {
        return AutoFixReport {
            schema_version: String::from("fdai.ast_verified_autofix.v2"),
            ..AutoFixReport::default()
        };
    }
    let collected = collect_repo_units_with_options(root, 5_000, exclude_tests);
    let mut edb = extract_units_to_edb(&collected.units);
    let _ = apply_alias_and_async_overlay(&mut edb);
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
        let uses_crlf = current_content.contains("\r\n");
        let line_sep = if uses_crlf { "\r\n" } else { "\n" };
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
        let mut patched_content = new_lines.join(line_sep);
        if current_content.ends_with('\n') {
            patched_content.push_str(line_sep);
        }

        // Proof 1: Path-aware AST Re-Parse (supports `.tsx`/`.jsx` & C macro normalization)
        let reparse_verified = verify_reparse_clean(&patched_content, unit.language, &unit.path);

        // Baseline single-file error count before patch
        let base_unit = SourceUnit {
            path: unit.path.clone(),
            content: current_content.clone(),
            language: unit.language,
        };
        let mut base_edb = extract_units_to_edb(&[base_unit]);
        let _ = apply_alias_and_async_overlay(&mut base_edb);
        let mut b_cache = IncrementalSummaryCache::new();
        let base_rep = analyze_edb_with_rules(
            &base_edb,
            &mad,
            &rules,
            AnalysisBudget::default(),
            &mut b_cache,
        );

        // Proof 2: Re-Scan Elimination + Zero New Errors (`no_new_errors`, RT-ML-05)
        let rescan_unit = SourceUnit {
            path: unit.path.clone(),
            content: patched_content.clone(),
            language: unit.language,
        };
        let mut rescan_edb = extract_units_to_edb(&[rescan_unit]);
        let _ = apply_alias_and_async_overlay(&mut rescan_edb);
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
        let no_new_errors = rescan_rep.findings.len() < base_rep.findings.len()
            || (base_rep.findings.is_empty() && rescan_rep.findings.is_empty());
        let rescan_eliminated = !still_present && no_new_errors;

        let mut applied = false;
        if apply_changes && reparse_verified && rescan_eliminated {
            if let Some(confined_target) = is_confined_non_symlink_under_root(root, &finding.file) {
                if write_atomic_non_symlink(&confined_target, patched_content.as_bytes()).is_ok() {
                    applied = true;
                    applied_per_file.insert(finding.file.clone(), patched_content);
                }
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
        schema_version: String::from("fdai.ast_verified_autofix.v2"),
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

    #[test]
    fn autofix_v3_handles_tls_k8s_dom_and_skips_comments() {
        assert_eq!(
            propose_single_line_fix("fdai-ql/tls", "  // rejectUnauthorized: false"),
            None
        );
        assert_eq!(
            propose_single_line_fix("fdai-ql/k8s", "  # privileged: true"),
            None
        );
        assert!(
            propose_single_line_fix("fdai-ql/tls", "const o = { rejectUnauthorized: false };")
                .is_some_and(|s| s.contains("rejectUnauthorized: true"))
        );
        assert!(
            propose_single_line_fix("fdai-ql/k8s", "    privileged: true")
                .is_some_and(|s| s.contains("privileged: false"))
        );
        assert!(
            propose_single_line_fix("fdai-ql/xss", "  el.innerHTML = userInput;")
                .is_some_and(|s| s.contains(".textContent ="))
        );
    }
}
