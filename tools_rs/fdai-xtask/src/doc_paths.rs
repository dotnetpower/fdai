// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Checks that the documents for readers name files and folders that exist.
//!
//! Records of the work (`docs/roadmap-implementation/`, `docs/internals/`, `docs/baselines/`) and
//! architecture decisions describe one moment, so they may name what was removed later.
#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

const RECORDS: &[&str] = &[
    "docs/roadmap-implementation/",
    "docs/internals/",
    "docs/baselines/",
    "docs/roadmap/architecture/decisions/",
];

/// Folders that the repository had before the Rust cutover.
const REMOVED_FOLDERS: &[&str] = &["services", "service-migrations", "extensions", "benchmarks", "_archive"];

/// Paths that documents may name although the repository doesn't hold them, one with its reason per line.
const ALLOWED: &str = "scripts/lib/doc-paths-allowed.txt";

fn is_checked(path: &str) -> bool {
    path.starts_with("docs/") && path.ends_with(".md") && !RECORDS.iter().any(|record| path.starts_with(record))
}

/// Every tracked file, and every folder above one.
fn files_and_folders(files: &[String]) -> BTreeSet<&str> {
    let mut known = BTreeSet::new();
    for file in files {
        let mut path = file.as_str();
        while known.insert(path) {
            let Some((folder, _)) = path.rsplit_once('/') else { break };
            path = folder;
        }
    }
    known
}

/// The parts of a line that name something: `code`, link targets, and all of a line in a code block.
/// Only a link target is relative to the document, so the second value tells which part is one.
fn naming_parts(line: &str, in_block: bool) -> Vec<(&str, bool)> {
    if in_block {
        return vec![(line, false)];
    }
    let code = line.split('`').skip(1).step_by(2).map(|part| (part, false));
    let links = line.split("](").skip(1).filter_map(|rest| rest.split(')').next()).map(|part| (part, true));
    code.chain(links).collect()
}

/// Turns `../x/./y` below `folder` into a path from the root, or `None` above the root.
fn from_root(folder: &str, relative: &str) -> Option<String> {
    let mut parts: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    for part in relative.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            name => parts.push(name),
        }
    }
    Some(parts.join("/"))
}

/// The paths from the root of the repository that a part of a line names.
fn named_paths(part: &str, is_link: bool, folder: &str, tops: &BTreeSet<&str>) -> Vec<String> {
    part.split(|c: char| !(c.is_alphanumeric() || "_-./*<>{}$@…".contains(c)))
        .filter(|word| !word.contains(['*', '<', '>', '{', '}', '$', '@', '…']) && !word.contains("..."))
        .map(|word| word.trim_end_matches(['.', '/']))
        .filter_map(|word| {
            if word.starts_with("../") {
                return is_link.then(|| from_root(folder, word)).flatten();
            }
            let word = word.strip_prefix("./").unwrap_or(word);
            let top = word.split_once('/')?.0;
            tops.contains(top).then(|| word.to_string())
        })
        .filter(|path| !path.is_empty())
        .collect()
}

/// The Python files that a line names without a link to where they still are.
/// The repository has no Python code, so a document must not name one as if it were present.
fn python_files(line: &str, in_block: bool) -> Vec<String> {
    let words = |part: &str| {
        part.split(|c: char| !(c.is_alphanumeric() || "_-./*{}".contains(c)))
            .map(|word| word.trim_end_matches('.'))
            .filter(|word| word.len() > ".py".len() && word.ends_with(".py"))
            .map(str::to_string)
            .collect::<Vec<_>>()
    };
    if in_block {
        return words(line);
    }
    let parts: Vec<&str> = line.split('`').collect();
    (1..parts.len())
        .step_by(2)
        .filter(|&index| !parts.get(index + 1).is_some_and(|rest| rest.starts_with("](https://")))
        .flat_map(|index| words(parts[index]))
        .collect()
}

/// Checks the documents.
///
/// # Errors
/// Returns every path that doesn't exist, and every allowed path that no document needs.
pub fn check_doc_paths(root: &Path) -> Result<usize, String> {
    let files = crate::ops::list_git_tracked_files(root)?;
    let known = files_and_folders(&files);
    let mut tops: BTreeSet<&str> = files.iter().filter_map(|path| path.split_once('/')).map(|(top, _)| top).collect();
    tops.extend(REMOVED_FOLDERS);
    let read = |path: &str| fs::read_to_string(root.join(path)).map_err(|error| format!("{path}: {error}"));
    let allowed_text = read(ALLOWED)?;
    let allowed: BTreeSet<&str> =
        allowed_text.lines().filter_map(|line| line.split('#').next()?.split_whitespace().next()).collect();
    let mut used = BTreeSet::new();
    let mut problems = Vec::new();
    let mut checked = 0_usize;
    for path in files.iter().filter(|path| is_checked(path)) {
        let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
        let mut in_block = false;
        for (index, line) in read(path)?.lines().enumerate() {
            if line.trim_start().starts_with("```") {
                in_block = !in_block;
                continue;
            }
            let python = python_files(line, in_block);
            checked += python.len();
            for file in python {
                let present = files.iter().any(|known| known.rsplit('/').next() == file.rsplit('/').next());
                if let Some(entry) = allowed.get(file.as_str()) {
                    used.insert(*entry);
                } else if !present {
                    problems.push(format!("{path}:{}: {file}", index + 1));
                }
            }
            for (part, is_link) in naming_parts(line, in_block) {
                for named in named_paths(part, is_link, folder, &tops) {
                    checked += 1;
                    if known.contains(named.as_str()) {
                        continue;
                    }
                    if let Some(entry) = allowed.get(named.as_str()) {
                        used.insert(*entry);
                        continue;
                    }
                    problems.push(format!("{path}:{}: {named}", index + 1));
                }
            }
        }
    }
    problems.extend(allowed.difference(&used).map(|entry| format!("{ALLOWED}: no document needs {entry}")));
    if problems.is_empty() {
        return Ok(checked);
    }
    problems.dedup();
    Err(format!(
        "{} path(s) in documents don't exist. Name the present file, or say what isn't built:\n  {}",
        problems.len(),
        problems.join("\n  ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(line: &str, in_block: bool) -> Vec<String> {
        let tops = BTreeSet::from(["crates", "docs", "services"]);
        naming_parts(line, in_block)
            .into_iter()
            .flat_map(|(part, is_link)| named_paths(part, is_link, "docs/roadmap/agents", &tops))
            .collect()
    }

    #[test]
    fn code_links_and_blocks_name_paths() {
        assert_eq!(named("See `crates/a/lib.rs`.", false), ["crates/a/lib.rs"]);
        assert_eq!(named("[old](../../../services/x.py#top)", false), ["services/x.py"]);
        assert_eq!(named("cat ./docs/a.md # 1", true), ["docs/a.md"]);
        assert_eq!(named("`crates/a/lib.rs:12`, `crates/b/`", false), ["crates/a/lib.rs", "crates/b"]);
    }

    #[test]
    fn words_addresses_and_patterns_name_nothing() {
        for line in [
            "the crates/services split",
            "[gone](https://github.com/x/y/blob/abc/services/old.py)",
            "`crates/*/lib.rs`, `crates/<name>/src`, `docs/{a,b}.md`, `docs/.../a.md`",
            "`/api/crates/x`, `other/file.rs`",
            "run `../crates/x.sh` from `infra/`",
        ] {
            assert_eq!(named(line, false), Vec::<String>::new(), "{line}");
        }
    }

    #[test]
    fn python_files_need_a_link_to_the_history() {
        assert_eq!(python_files("Run `python a_b.py --x`, then `core/c.py`.", false), ["a_b.py", "core/c.py"]);
        assert_eq!(python_files("python3 tool.py", true), ["tool.py"]);
        assert_eq!(python_files("the old [`a.py`](https://github.com/x/y/blob/abc/a.py) and `b.pyc`, c.py", false), [""; 0]);
    }

    #[test]
    fn folders_of_files_are_known() {
        let files = [String::from("a/b/c.md"), String::from("a/d.md")];
        assert_eq!(files_and_folders(&files), BTreeSet::from(["a", "a/b", "a/b/c.md", "a/d.md"]));
    }

    #[test]
    fn records_may_name_what_was_removed() {
        assert!(is_checked("docs/roadmap/agents/a.md"));
        assert!(is_checked("docs/runbooks/a-ko.md"));
        for record in ["docs/roadmap-implementation/a.md", "docs/roadmap/architecture/decisions/0001.md", "README.md"] {
            assert!(!is_checked(record), "{record}");
        }
    }
}
