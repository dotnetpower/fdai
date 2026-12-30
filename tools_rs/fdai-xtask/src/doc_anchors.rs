// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Checks that every relative Markdown link points at a real file and a real section.
//!
//! `check_doc_links` verifies the file part of a link. `check_doc_anchors` verifies the `#section`
//! part against the heading ids GitHub renders, plus explicit `id` and `name` attributes, when the
//! target is a checked Markdown file. Code examples and HTML comments are not links.
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::process::Command;

/// One link whose file or section does not exist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrokenLink {
    pub file: String,
    pub line: usize,
    pub target: String,
}

/// Returns the heading id GitHub derives from rendered heading text, without a duplicate suffix.
#[must_use]
pub fn slugify(text: &str) -> String {
    text.trim()
        .chars()
        .flat_map(char::to_lowercase)
        .filter_map(|c| match c {
            ' ' => Some('-'),
            '-' | '_' | '\u{fe0f}' => Some(c),
            _ if c.is_alphanumeric() => Some(c),
            _ => None,
        })
        .collect()
}

fn is_word(c: Option<char>) -> bool {
    c.is_some_and(char::is_alphanumeric)
}

/// Reduces heading Markdown to the text a reader sees: link labels, code content, no tags.
fn heading_text(raw: &str) -> String {
    let chars: Vec<char> = raw.chars().collect();
    let mut out = String::with_capacity(raw.len());
    let mut in_code = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        let prev = i.checked_sub(1).and_then(|p| chars.get(p)).copied();
        if c == '`' {
            in_code = !in_code;
        } else if in_code {
            out.push(c);
        } else if c == ']' && next == Some('(') {
            i = skip_past(&chars, i + 1, '(', ')');
            continue;
        } else if c == '!' && next == Some('[') {
            let label_end = skip_past(&chars, i + 1, '[', ']');
            i = if chars.get(label_end) == Some(&'(') {
                skip_past(&chars, label_end, '(', ')')
            } else {
                label_end
            };
            continue;
        } else if c == '<' && next.is_some_and(|n| n.is_ascii_alphabetic() || n == '/' || n == '!')
        {
            i = skip_past(&chars, i, '<', '>');
            continue;
        } else if c == '_' && !(is_word(prev) && is_word(next)) {
            // An emphasis marker, not part of an identifier.
        } else {
            out.push(c);
        }
        i += 1;
    }
    out
}

/// Index just after the delimiter that closes the one at `start`, or the end of the text.
fn skip_past(chars: &[char], start: usize, open: char, close: char) -> usize {
    let mut depth = 0_usize;
    for (offset, c) in chars[start..].iter().enumerate() {
        if *c == open {
            depth += 1;
        } else if *c == close {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return start + offset + 1;
            }
        }
    }
    chars.len()
}

fn heading_body(line: &str) -> Option<&str> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return None;
    }
    let body = trimmed.trim_start_matches('#');
    let level = trimmed.len() - body.len();
    if !(1..=6).contains(&level) || !(body.is_empty() || body.starts_with([' ', '\t'])) {
        return None;
    }
    let body = body.trim();
    let open = body.trim_end_matches('#');
    Some(if open.is_empty() || open.ends_with(' ') {
        open.trim_end()
    } else {
        body
    })
}

/// Yields the 1-based line number and text of every line outside front matter, fenced code,
/// and HTML comments.
fn prose_lines(text: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut fence: Option<(char, usize)> = None;
    let mut in_front_matter = false;
    let mut in_comment = false;
    for (idx, line) in text.lines().enumerate() {
        if idx == 0 && line.trim_end() == "---" {
            in_front_matter = true;
            continue;
        }
        if in_front_matter {
            in_front_matter = line.trim_end() != "---";
            continue;
        }
        let bare = line.trim_start_matches([' ', '\t', '>']);
        if let Some((mark, width)) = fence {
            let run = bare.chars().take_while(|c| *c == mark).count();
            if run >= width && bare.trim_start_matches(mark).trim().is_empty() {
                fence = None;
            }
            continue;
        }
        if in_comment {
            in_comment = !line.contains("-->");
            continue;
        }
        if let Some(mark) = bare.chars().next().filter(|c| matches!(c, '`' | '~')) {
            let run = bare.chars().take_while(|c| *c == mark).count();
            if run >= 3 && !(mark == '`' && bare[run..].contains('`')) {
                fence = Some((mark, run));
                continue;
            }
        }
        if bare.starts_with("<!--") {
            in_comment = !line.contains("-->");
            continue;
        }
        out.push((idx + 1, line));
    }
    out
}

/// Collects every fragment that resolves inside `text`.
#[must_use]
pub fn section_ids(text: &str) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for (_, line) in prose_lines(text) {
        if let Some(body) = heading_body(line) {
            let base = slugify(&heading_text(body));
            let mut id = base.clone();
            while seen.contains_key(&id) {
                let count = seen.entry(base.clone()).or_insert(0);
                *count += 1;
                id = format!("{base}-{count}");
            }
            seen.insert(id.clone(), 0);
            ids.insert(id);
        }
        for attr in [" id=", " name="] {
            for (at, _) in line.match_indices(attr) {
                let value = &line[at + attr.len()..];
                if let Some(quote) = value.chars().next().filter(|c| matches!(c, '"' | '\'')) {
                    if let Some(end) = value[1..].find(quote) {
                        ids.insert(value[1..=end].to_owned());
                    }
                }
            }
        }
    }
    ids
}

/// Blanks inline code so that an example link inside backticks is not treated as a link.
fn without_code_spans(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(start) = rest.find('`') {
        let run = rest[start..].chars().take_while(|c| *c == '`').count();
        let fence = &rest[start..start + run];
        out.push_str(&rest[..start]);
        rest = &rest[start + run..];
        if let Some(end) = rest.find(fence) {
            rest = &rest[end + run..];
        } else {
            out.push_str(fence);
        }
    }
    out.push_str(rest);
    out
}

fn link_targets(line: &str) -> Vec<String> {
    let clean = without_code_spans(line);
    let mut out = Vec::new();
    let mut push = |raw: &str, close: char| {
        let raw = raw.trim_start().trim_start_matches('<');
        let end = raw
            .find(|c: char| c == close || c == '>' || c.is_whitespace())
            .unwrap_or(raw.len());
        if end > 0 {
            out.push(raw[..end].to_owned());
        }
    };
    for (at, _) in clean.match_indices("](") {
        push(&clean[at + 2..], ')');
    }
    // Reference definition: `[label]: target`. Footnotes start with `[^`.
    let trimmed = clean.trim_start();
    if trimmed.starts_with('[') && !trimmed.starts_with("[^") {
        if let Some(at) = trimmed.find("]:") {
            if !trimmed[1..at].contains(['[', ']']) {
                push(&trimmed[at + 2..], '\n');
            }
        }
    }
    out
}

fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let decoded = (bytes[i] == b'%')
            .then(|| raw.get(i + 1..i + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        if let Some(byte) = decoded {
            out.push(byte);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| raw.to_owned())
}

/// Resolves `rel` against the directory of `from`. `None` when it leaves the repository.
fn resolve(from: &str, rel: &str) -> Option<String> {
    let mut parts: Vec<&str> = from.split('/').collect();
    parts.pop();
    for part in rel.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other),
        }
    }
    Some(parts.join("/"))
}

/// Checks the file part of every relative link. `exists` answers for a repository-relative path.
/// A leading `/` means the repository root, as on GitHub. Returns the number of checked links and
/// the broken ones; a link that leaves the repository is broken.
pub fn find_broken_files(
    docs: &BTreeMap<String, String>,
    exists: impl Fn(&str) -> bool,
) -> (usize, Vec<BrokenLink>) {
    let mut checked = 0_usize;
    let mut broken = Vec::new();
    for (path, text) in docs {
        for (line, content) in prose_lines(text) {
            for target in link_targets(content) {
                let file = target.split(['#', '?']).next().unwrap_or_default();
                if file.is_empty() || file.contains(':') || file.starts_with("//") {
                    continue;
                }
                checked += 1;
                let from = if file.starts_with('/') { "" } else { path };
                if !resolve(from, &percent_decode(file)).is_some_and(|r| exists(&r)) {
                    broken.push(BrokenLink {
                        file: path.clone(),
                        line,
                        target,
                    });
                }
            }
        }
    }
    (checked, broken)
}

/// Checks a set of documents keyed by repository-relative path. Returns the number of checked
/// section links and the broken ones.
#[must_use]
pub fn find_broken_anchors(docs: &BTreeMap<String, String>) -> (usize, Vec<BrokenLink>) {
    let ids: BTreeMap<&str, BTreeSet<String>> = docs
        .iter()
        .map(|(path, text)| (path.as_str(), section_ids(text)))
        .collect();
    let mut checked = 0_usize;
    let mut broken = Vec::new();
    for (path, text) in docs {
        for (line, content) in prose_lines(text) {
            for target in link_targets(content) {
                let Some((file, fragment)) = target.split_once('#') else {
                    continue;
                };
                if fragment.is_empty() || file.contains(':') || file.starts_with('/') {
                    continue;
                }
                let resolved = if file.is_empty() {
                    Some(path.clone())
                } else {
                    resolve(path, &percent_decode(file))
                };
                let Some(known) = resolved.as_deref().and_then(|r| ids.get(r)) else {
                    continue;
                };
                checked += 1;
                if !known.contains(&percent_decode(fragment)) {
                    broken.push(BrokenLink {
                        file: path.clone(),
                        line,
                        target,
                    });
                }
            }
        }
    }
    (checked, broken)
}

/// Reads every Markdown file that is tracked or that Git would add. Symlinked copies are skipped
/// because their canonical source is checked.
fn load_docs(root: &Path) -> Result<BTreeMap<String, String>, String> {
    let out = Command::new("git")
        .args(["ls-files", "-z", "--cached", "--others"])
        .args(["--exclude-standard", "--", "*.md"])
        .current_dir(root)
        .output()
        .map_err(|e| format!("git ls-files failed: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git ls-files exited non-zero: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    let mut docs = BTreeMap::new();
    for rel in String::from_utf8_lossy(&out.stdout).split('\0') {
        if rel.is_empty() || rel.starts_with("_archive/") {
            continue;
        }
        let path = root.join(rel);
        if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
            continue;
        }
        if let Ok(text) = fs::read_to_string(&path) {
            docs.insert(rel.to_owned(), text);
        }
    }
    Ok(docs)
}

/// Whether a `.gitignore` rule covers `rel`. A document may name a local-only file, such as one
/// under `docs/internals/`, and a clean CI checkout must agree with a developer checkout.
fn is_git_ignored(root: &Path, rel: &str) -> bool {
    Command::new("git")
        .args(["check-ignore", "-q", "--", rel])
        .current_dir(root)
        .status()
        .is_ok_and(|s| s.success())
}

fn report(checked: usize, broken: &[BrokenLink], problem: &str) -> Result<usize, String> {
    if broken.is_empty() {
        return Ok(checked);
    }
    let mut text = format!("{} link(s) point at a {problem}:", broken.len());
    for b in broken {
        text.push_str(&format!("\n  {}:{} -> {}", b.file, b.line, b.target));
    }
    Err(text)
}

/// Checks that the file of every relative link exists.
///
/// # Errors
/// Returns the list of links to missing files, or a Git failure.
pub fn check_doc_links(root: &Path) -> Result<usize, String> {
    let (checked, broken) = find_broken_files(&load_docs(root)?, |rel| {
        root.join(rel).exists() || is_git_ignored(root, rel)
    });
    report(checked, &broken, "file that does not exist")
}

/// Checks that the section of every relative link to a Markdown file exists.
///
/// # Errors
/// Returns the list of broken section links, or a Git failure.
pub fn check_doc_anchors(root: &Path) -> Result<usize, String> {
    let (checked, broken) = find_broken_anchors(&load_docs(root)?);
    report(checked, &broken, "section that does not exist")
}
