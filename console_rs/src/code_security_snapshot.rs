// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use std::fs;
use std::io::Read;
use std::path::{Component, Path};

use fdai_domain_core::code_security_rules::redact_secrets_in_text;
use serde_json::{json, Value};

use crate::code_security_source::{is_secret_source, source_location, source_window};

const MAX_FILE_BYTES: u64 = 512 * 1024;

fn read_contained(root: &Path, relative: &Path, readonly: bool) -> Result<Vec<u8>, String> {
    let mut path = root.to_path_buf();
    for component in relative.components() {
        if !matches!(component, Component::Normal(_)) {
            return Err("source_snapshot_path_invalid".into());
        }
        path.push(component);
        if fs::symlink_metadata(&path)
            .map_err(|_| "source_snapshot_unavailable")?
            .file_type()
            .is_symlink()
        {
            return Err("source_snapshot_symlink_forbidden".into());
        }
    }
    let file = fs::File::open(&path).map_err(|_| "source_snapshot_unavailable")?;
    let metadata = file.metadata().map_err(|_| "source_snapshot_unavailable")?;
    if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES {
        return Err("source_snapshot_file_invalid_or_too_large".into());
    }
    if readonly && !metadata.permissions().readonly() {
        return Err("source_snapshot_not_readonly".into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "source_snapshot_read_failed")?;
    if bytes.len() as u64 > MAX_FILE_BYTES || bytes.contains(&0) {
        return Err("source_snapshot_binary_or_too_large".into());
    }
    Ok(bytes)
}

/// Resolves only acquisition-owned historical sources, bound to the retained review and scanner location.
pub fn read_retained_snapshot(
    workspace: &Path,
    issue: &Value,
    step: Option<usize>,
    requested_line: Option<usize>,
    radius: usize,
) -> Result<Value, String> {
    let (path, reported_line) = source_location(issue, step)?;
    let revision = issue
        .get("commit_sha")
        .and_then(Value::as_str)
        .ok_or("source_revision_missing")?;
    let repository = issue
        .get("repo")
        .and_then(Value::as_str)
        .filter(|repo| !repo.is_empty())
        .ok_or("source_repository_missing")?;
    if !matches!(revision.len(), 40 | 64) || !revision.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("source_revision_invalid".into());
    }
    if radius > 25 || requested_line == Some(0) {
        return Err("source_window_invalid".into());
    }
    if is_secret_source(issue) {
        return Ok(
            json!({"file_path": path, "commit_sha": revision, "redacted": true, "lines": [],
            "unavailable_reason": "secret_source_withheld", "execution_authority": false}),
        );
    }
    let workspace = workspace
        .canonicalize()
        .map_err(|_| "source_snapshot_workspace_unavailable")?;
    let base = Path::new(".fdai/code-security-work");
    let review: Value = serde_json::from_slice(&read_contained(
        &workspace,
        &base.join("scans").join(revision).join("review.json"),
        false,
    )?)
    .map_err(|_| "source_snapshot_review_invalid")?;
    let receipt: Value = serde_json::from_slice(&read_contained(
        &workspace,
        &base.join("scans").join(revision).join("receipt.json"),
        false,
    )?)
    .map_err(|_| "source_snapshot_receipt_invalid")?;
    if review.get("repository_alias").and_then(Value::as_str) != Some(repository)
        || review.get("revision").and_then(Value::as_str) != Some(revision)
        || receipt.pointer("/receipt/revision").and_then(Value::as_str) != Some(revision)
    {
        return Err("source_snapshot_identity_mismatch".into());
    }
    let tree = read_contained(
        &workspace,
        &base.join("sources").join(format!("{revision}.tree")),
        false,
    )?;
    let tree = std::str::from_utf8(&tree)
        .map_err(|_| "source_snapshot_tree_invalid")?
        .trim();
    if !matches!(tree.len(), 40 | 64) || !tree.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("source_snapshot_tree_invalid".into());
    }
    let bytes = read_contained(
        &workspace,
        &base.join("sources").join(revision).join(&path),
        true,
    )?;
    let source = std::str::from_utf8(&bytes).map_err(|_| "source_utf8_required")?;
    // Historical extractions no longer have Git objects. Match the retained scanner anchor instead
    // of claiming that a directory name or the saved tree-id alone verifies the file contents.
    let anchor = issue
        .get("code_context")
        .and_then(|ctx| ctx.get("lines"))
        .and_then(Value::as_array)
        .and_then(|lines| {
            lines
                .iter()
                .find(|line| line.get("number") == issue.get("start_line"))
        })
        .and_then(|line| line.get("text"))
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty())
        .ok_or("source_snapshot_scanner_anchor_missing")?;
    let anchor_line = issue
        .get("start_line")
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .filter(|line| *line > 0)
        .ok_or("source_line_invalid")?;
    if issue.get("file_path").and_then(Value::as_str) != Some(&path)
        || source
            .lines()
            .nth(anchor_line - 1)
            .map(redact_secrets_in_text)
            .as_deref()
            != Some(anchor)
    {
        return Err("source_snapshot_scanner_anchor_mismatch".into());
    }
    let mut context = source_window(
        source,
        &path,
        revision,
        reported_line,
        requested_line.unwrap_or(reported_line),
        radius,
    )?;
    context["context_source"] = json!("retained-scan-snapshot");
    context["source_integrity"] = json!("scanner-anchor-matched");
    context["recorded_tree_id"] = json!(tree);
    Ok(context)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> (std::path::PathBuf, Value) {
        let root =
            std::env::temp_dir().join(format!("fdai-snapshot-{name}-{}", std::process::id()));
        let revision = "a".repeat(40);
        let base = root.join(".fdai/code-security-work");
        let scan = base.join("scans").join(&revision);
        let source = base.join("sources").join(&revision);
        fs::create_dir_all(&scan).unwrap();
        fs::create_dir_all(source.join("src")).unwrap();
        fs::write(
            scan.join("review.json"),
            json!({"repository_alias":"example","revision":revision}).to_string(),
        )
        .unwrap();
        fs::write(
            scan.join("receipt.json"),
            json!({"receipt":{"revision":revision}}).to_string(),
        )
        .unwrap();
        fs::write(
            base.join("sources").join(format!("{revision}.tree")),
            "b".repeat(40),
        )
        .unwrap();
        let file = source.join("src/lock.json");
        fs::write(&file, "{\n  \"package\": \"1.0.0\"\n}\n").unwrap();
        let mut permissions = fs::metadata(&file).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&file, permissions).unwrap();
        (
            root,
            json!({"repo":"example","commit_sha":revision,"file_path":"src/lock.json","start_line":2,
            "code_context":{"lines":[{"number":2,"text":"  \"package\": \"1.0.0\""}]}}),
        )
    }

    #[test]
    fn code_security_snapshot_reads_bound_original_and_expands() {
        let (root, issue) = fixture("bound");
        let context = read_retained_snapshot(&root, &issue, None, Some(1), 2).unwrap();
        assert_eq!(context["context_source"], "retained-scan-snapshot");
        assert_eq!(context["source_integrity"], "scanner-anchor-matched");
        assert_eq!(context["lines"][1]["text"], "  \"package\": \"1.0.0\"");
        assert_eq!(context["execution_authority"], false);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn code_security_snapshot_rejects_wrong_repository_and_changed_source() {
        let (root, mut issue) = fixture("mismatch");
        issue["repo"] = json!("other");
        assert_eq!(
            read_retained_snapshot(&root, &issue, None, None, 2).unwrap_err(),
            "source_snapshot_identity_mismatch"
        );
        issue["repo"] = json!("example");
        issue["code_context"]["lines"][0]["text"] = json!("different source");
        assert_eq!(
            read_retained_snapshot(&root, &issue, None, None, 2).unwrap_err(),
            "source_snapshot_scanner_anchor_mismatch"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn code_security_snapshot_rejects_links_and_withholds_secrets() {
        let (root, mut issue) = fixture("link");
        let file = root
            .join(".fdai/code-security-work/sources")
            .join("a".repeat(40))
            .join("src/lock.json");
        fs::remove_file(&file).unwrap();
        std::os::unix::fs::symlink("/etc/passwd", &file).unwrap();
        assert_eq!(
            read_retained_snapshot(&root, &issue, None, None, 2).unwrap_err(),
            "source_snapshot_symlink_forbidden"
        );
        issue["active_secret"] = json!(true);
        assert_eq!(
            read_retained_snapshot(&root, &issue, None, None, 2).unwrap()["lines"],
            json!([])
        );
        fs::remove_dir_all(root).unwrap();
    }
}
