// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use std::path::{Component, Path};
use std::time::Duration;

use fdai_domain_core::code_security_rules::redact_secrets_in_text;
use serde_json::{json, Value};
use tokio::process::Command;

use crate::code_security_context::numbered_snippet_lines;

const MAX_SOURCE_BYTES: usize = 512 * 1024;

fn recorded_flow_context(issue: &Value, step: Option<usize>, reason: &str) -> Option<Value> {
    let (path, line) = source_location(issue, step).ok()?;
    let flow = issue.get("flow_steps")?.as_array()?;
    let entry = if let Some(index) = step {
        flow.get(index)?
    } else {
        flow.iter().find(|it| {
            it.get("path").and_then(Value::as_str) == Some(&path)
                && it.get("line").and_then(Value::as_u64) == Some(line as u64)
        })?
    };
    let raw = entry.get("message")?.as_str()?;
    let expression = raw
        .strip_prefix('[')
        .and_then(|s| s.split_once("] "))
        .map(|(_, text)| text)?;
    let text = redact_secrets_in_text(expression);
    Some(json!({
        "file_path": path, "commit_sha": issue.get("commit_sha")?,
        "context_source": "scanner-flow-expression", "unavailable_reason": reason,
        "start_line": line, "highlight_start": line, "highlight_end": line,
        "redacted": text != expression, "lines": [{"number": line, "text": text}],
        "execution_authority": false
    }))
}

pub fn source_location(issue: &Value, step: Option<usize>) -> Result<(String, usize), String> {
    let location = match step {
        Some(index) => issue
            .get("flow_steps")
            .and_then(Value::as_array)
            .and_then(|steps| steps.get(index))
            .ok_or("source_step_not_found")?,
        None => issue,
    };
    let path_key = if step.is_some() { "path" } else { "file_path" };
    let line_key = if step.is_some() { "line" } else { "start_line" };
    let path = location
        .get(path_key)
        .and_then(Value::as_str)
        .ok_or("source_path_missing")?;
    if path.is_empty()
        || path.len() > 1024
        || path.contains(['\\', ':', '\0'])
        || path.chars().any(char::is_control)
        || Path::new(path)
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
        || path.split('/').any(|part| part == ".git")
    {
        return Err("source_path_invalid".into());
    }
    let line = match location.get(line_key).filter(|line| !line.is_null()) {
        Some(line) => line.as_u64().ok_or("source_line_invalid")?,
        None => 1,
    };
    let line = usize::try_from(line)
        .ok()
        .filter(|line| *line > 0)
        .ok_or("source_line_invalid")?;
    Ok((path.to_owned(), line))
}

async fn git_read(root: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let output = tokio::time::timeout(
        Duration::from_secs(5),
        Command::new("git")
            .arg("--no-optional-locks")
            .arg("--literal-pathspecs")
            .arg("-C")
            .arg(root)
            .args(args)
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            .env("GIT_TERMINAL_PROMPT", "0")
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| "source_git_deadline_exceeded")?
    .map_err(|_| "source_git_unavailable")?;
    if !output.status.success() {
        return Err("source_revision_or_file_unavailable".into());
    }
    Ok(output.stdout)
}

pub(crate) fn is_secret_source(issue: &Value) -> bool {
    let rule = issue
        .get("rule_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    let weakness = issue
        .get("weakness_class")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    issue.get("active_secret").and_then(Value::as_bool) == Some(true)
        || rule.contains("secret")
        || rule.contains("gitleaks")
        || weakness.contains("secret")
        || issue
            .get("producers")
            .and_then(Value::as_array)
            .is_some_and(|values| {
                values.iter().any(|p| {
                    p.as_str()
                        .is_some_and(|s| s.eq_ignore_ascii_case("gitleaks"))
                })
            })
}

/// Reads only a regular Git blob at the finding's exact revision, never the mutable worktree.
pub async fn read_source_context(
    root: &Path,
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
    if !matches!(revision.len(), 40 | 64) || !revision.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("source_revision_invalid".into());
    }
    let target = requested_line.unwrap_or(reported_line);
    if target == 0 || radius > 25 {
        return Err("source_window_invalid".into());
    }
    if is_secret_source(issue) {
        return Ok(json!({
            "file_path": path, "commit_sha": revision, "redacted": true, "lines": [],
            "unavailable_reason": "secret_source_withheld", "execution_authority": false
        }));
    }
    let tree = match git_read(root, &["ls-tree", "-z", revision, "--", &path]).await {
        Ok(tree) => tree,
        Err(reason) => return recorded_flow_context(issue, step, &reason).ok_or(reason),
    };
    if tree.is_empty() {
        return recorded_flow_context(issue, step, "source_file_missing")
            .ok_or("source_file_missing".into());
    }
    let entry = std::str::from_utf8(&tree).map_err(|_| "source_tree_invalid")?;
    let (metadata, entry_path) = entry
        .trim_end_matches('\0')
        .split_once('\t')
        .ok_or("source_file_missing")?;
    let parts: Vec<_> = metadata.split_whitespace().collect();
    if parts.len() != 3
        || !matches!(parts[0], "100644" | "100755")
        || parts[1] != "blob"
        || entry_path != path
    {
        return Err("source_regular_file_required".into());
    }
    let object = parts[2];
    let size = git_read(root, &["cat-file", "-s", object]).await?;
    let size = std::str::from_utf8(&size)
        .ok()
        .and_then(|s| s.trim().parse::<usize>().ok())
        .ok_or("source_size_invalid")?;
    if size > MAX_SOURCE_BYTES {
        return Err("source_file_too_large".into());
    }
    let bytes = git_read(root, &["cat-file", "blob", object]).await?;
    if bytes.len() != size || bytes.contains(&0) {
        return Err("source_binary_or_size_mismatch".into());
    }
    let source = std::str::from_utf8(&bytes).map_err(|_| "source_utf8_required")?;
    let mut context = source_window(source, &path, revision, reported_line, target, radius)?;
    context["blob_oid"] = json!(object);
    context["context_source"] = json!("git-blob");
    Ok(context)
}

pub(crate) fn source_window(
    source: &str,
    path: &str,
    revision: &str,
    reported_line: usize,
    target: usize,
    radius: usize,
) -> Result<Value, String> {
    if target == 0 || radius > 25 {
        return Err("source_window_invalid".into());
    }
    let lines = numbered_snippet_lines(1, source)?;
    if target > lines.len() {
        return Err("source_line_out_of_range".into());
    }
    let start = target.saturating_sub(radius).max(1);
    let end = target.saturating_add(radius).min(lines.len());
    let mut redacted = false;
    let window: Vec<Value> = lines
        .iter()
        .skip(start - 1)
        .take(end - start + 1)
        .map(|(number, text)| {
            let safe = redact_secrets_in_text(text);
            redacted |= safe != *text;
            json!({"number": number, "text": safe})
        })
        .collect();
    Ok(json!({
        "file_path": path, "commit_sha": revision,
        "start_line": start, "highlight_start": reported_line, "highlight_end": reported_line,
        "total_lines": lines.len(), "has_before": start > 1, "has_after": end < lines.len(),
        "redacted": redacted, "lines": window,
        "execution_authority": false
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_security_source_restricts_paths_and_flow_steps() {
        for path in [
            "../secret",
            "/etc/passwd",
            "src/../../secret",
            ".git/config",
            "C:\\file",
            "src\nfile",
        ] {
            assert!(source_location(&json!({"file_path": path, "start_line": 1}), None).is_err());
        }

        let issue = json!({"file_path": "src/main.rs", "start_line": 9,
            "flow_steps": [{"path": "src/input.rs", "line": 3}]});
        assert_eq!(
            source_location(&issue, Some(0)).unwrap(),
            ("src/input.rs".into(), 3)
        );
        assert!(source_location(&issue, Some(1)).is_err());
        assert!(
            source_location(&json!({"file_path": "src/main.rs", "start_line": -1}), None).is_err()
        );
    }

    #[test]
    fn code_security_source_labels_reported_expressions_without_inventing_source() {
        let issue = json!({"file_path": "ignored.py", "start_line": 174,
            "commit_sha": "a".repeat(40),
            "flow_steps": [{"path": "ignored.py", "line": 174, "message": "[sink:def_use] path.open()"}]});
        let ctx = recorded_flow_context(&issue, None, "source_file_missing").unwrap();
        assert_eq!(ctx["context_source"], "scanner-flow-expression");
        assert_eq!(ctx["lines"][0]["text"], "path.open()");
        assert_eq!(ctx["unavailable_reason"], "source_file_missing");
    }

    #[tokio::test]
    async fn code_security_source_never_reads_secret_content() {
        let issue = json!({"file_path": "src/main.rs", "start_line": 1,
            "commit_sha": "a".repeat(40), "rule_id": "unclassified:gitleaks:token"});
        let ctx = read_source_context(Path::new("/nonexistent"), &issue, None, None, 12)
            .await
            .unwrap();
        assert_eq!(ctx["unavailable_reason"], "secret_source_withheld");
        assert_eq!(ctx["lines"], json!([]));
    }

    #[tokio::test]
    async fn code_security_source_pins_revision_and_rejects_symlinks() {
        let dir = std::env::temp_dir().join(format!("fdai-source-test-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let result = async {
            git_read(&dir, &["init", "-q"]).await?;
            std::fs::write(dir.join("main.rs"), "first\noriginal\nthird\n").unwrap();
            #[cfg(unix)]
            std::os::unix::fs::symlink("main.rs", dir.join("link.rs")).unwrap();
            git_read(&dir, &["add", "."]).await?;
            git_read(
                &dir,
                &[
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.com",
                    "-c",
                    "commit.gpgsign=false",
                    "commit",
                    "-qm",
                    "test",
                ],
            )
            .await?;
            let revision =
                String::from_utf8(git_read(&dir, &["rev-parse", "HEAD"]).await?).unwrap();
            std::fs::write(dir.join("main.rs"), "changed worktree\n").unwrap();
            let mut issue =
                json!({"file_path": "main.rs", "start_line": 2, "commit_sha": revision.trim()});
            let ctx = read_source_context(&dir, &issue, None, None, 1).await?;
            assert_eq!(ctx["lines"][1]["text"], "original");
            assert_eq!(ctx["highlight_start"], 2);
            assert_eq!(ctx["execution_authority"], false);
            #[cfg(unix)]
            {
                issue["file_path"] = json!("link.rs");
                assert_eq!(
                    read_source_context(&dir, &issue, None, None, 1)
                        .await
                        .unwrap_err(),
                    "source_regular_file_required"
                );
            }
            Ok::<(), String>(())
        }
        .await;
        std::fs::remove_dir_all(&dir).unwrap();
        result.unwrap();
    }
}
