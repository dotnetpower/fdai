// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Walks a repository for the built-in source rules and records everything it left out.

#[allow(unused_imports)]
use super::*;
use fdai_domain_core::code_security_rules::scan_file_with_outcome;

const MAX_SCAN_FILES: usize = 20_000;
const MAX_SCAN_DIRECTORIES: usize = 20_000;
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_SOURCE_FINDINGS: usize = 2_000;
/// Paths of each kind of gap kept in the receipt; the counts are always exact.
const MAX_GAP_PATHS: usize = 20;

const SKIPPED_NAMES: [&str; 12] = [
    "target",
    "node_modules",
    "_archive",
    "dist",
    "build",
    "__pycache__",
    "site",
    "docs",
    "mocks",
    "eval",
    "benchmarks_rs",
    "rule-catalog",
];
const SOURCE_SUFFIXES: [&str; 17] = [
    ".rs",
    ".py",
    ".ts",
    ".tsx",
    ".js",
    ".jsx",
    ".mjs",
    ".go",
    ".java",
    ".tf",
    ".tfvars",
    ".yaml",
    ".yml",
    ".json",
    ".toml",
    ".sh",
    ".dockerfile",
];

/// Files or directories of one kind that the scan could not cover.
#[derive(Debug, Default)]
pub(super) struct ScanGap {
    count: usize,
    paths: Vec<String>,
}

impl ScanGap {
    fn add(&mut self, path: &str) {
        self.count += 1;
        if self.paths.len() < MAX_GAP_PATHS {
            self.paths.push(path.to_owned());
        }
    }

    fn to_json(&self) -> Value {
        json!({"count": self.count, "paths": self.paths})
    }
}

#[derive(Debug, Default)]
pub(super) struct SourceTreeScan {
    pub findings: Vec<RuleFinding>,
    files_scanned: usize,
    limit_reached: bool,
    /// Findings an audited `fdai-ignore` comment accepted, as `rule path:line`.
    accepted: ScanGap,
    too_large: ScanGap,
    unreadable: ScanGap,
    /// Files with more findings than the per-file limit.
    cut_short: ScanGap,
    /// Folders left out on purpose: documents, sample data, and build output.
    skipped_folders: ScanGap,
    /// Files and folders that git ignores, so no commit holds them.
    ignored_by_git: ScanGap,
}

/// What the built-in lane returns.
pub(super) struct SourceLaneOutput {
    pub sbom: Vec<Value>,
    pub source: SourceTreeScan,
}

impl SourceTreeScan {
    /// Accepted findings are a decision, not a gap; everything else left out makes it partial.
    pub(super) fn is_complete(&self) -> bool {
        !self.limit_reached
            && [&self.too_large, &self.unreadable, &self.cut_short]
                .iter()
                .all(|gap| gap.count == 0)
    }

    /// Counts what the deep analyzer found and a comment in the code accepted.
    pub(super) fn add_accepted(&mut self, places: &BTreeSet<String>) {
        places.iter().for_each(|place| self.accepted.add(place));
    }

    pub(super) fn coverage(&self) -> Value {
        json!({
            "files_scanned": self.files_scanned,
            "files_limit_reached": self.limit_reached,
            "accepted_findings": self.accepted.to_json(),
            "too_large_files": self.too_large.to_json(),
            "unreadable_paths": self.unreadable.to_json(),
            "cut_short_files": self.cut_short.to_json(),
            "skipped_folders": self.skipped_folders.to_json(),
            "ignored_by_git": self.ignored_by_git.to_json(),
        })
    }
}

/// Hidden entries hold tool state, such as copies of the repository, not its own code.
pub(super) fn is_hidden(name: &str) -> bool {
    name.starts_with('.') && name != ".github" && !name.starts_with(".env")
}

pub(super) fn is_skipped_folder(name: &str) -> bool {
    is_hidden(name) || SKIPPED_NAMES.contains(&name)
}

fn is_source_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    SOURCE_SUFFIXES.iter().any(|suffix| lower.ends_with(suffix))
        || lower == "dockerfile"
        || lower.starts_with("dockerfile.")
        || lower.starts_with(".env")
}

/// Files and whole folders below `scan_dir` that git ignores, relative to it. Git never lists a
/// committed file here. Empty when the folder is in no repository, or is itself ignored.
fn ignored_by_git(scan_dir: &Path) -> BTreeSet<String> {
    // The scanned repository may name a program in `core.fsmonitor`, which must not run.
    let listed = std::process::Command::new("git")
        .args(["-c", "core.fsmonitor=false", "-C"])
        .arg(scan_dir)
        .args([
            "ls-files",
            "-z",
            "--others",
            "--ignored",
            "--exclude-standard",
            "--directory",
        ])
        .stderr(std::process::Stdio::null())
        .output();
    let Ok(listed) = listed else {
        return BTreeSet::new();
    };
    let text = String::from_utf8_lossy(&listed.stdout);
    let names: Vec<&str> = text.split('\0').filter(|name| !name.is_empty()).collect();
    if !listed.status.success() || names.contains(&"./") {
        return BTreeSet::new();
    }
    names
        .into_iter()
        .map(|name| name.trim_end_matches('/').to_owned())
        .collect()
}

/// Breadth-first in sorted order, so the same tree always gives the same result. Symlinks are
/// never followed.
pub(super) fn scan_source_tree(scan_dir: &Path, repo_id: &str, commit_sha: &str) -> SourceTreeScan {
    let mut scan = SourceTreeScan::default();
    let ignored = ignored_by_git(scan_dir);
    // Build output and tool state are named elsewhere or not at all.
    for path in &ignored {
        if !path.split('/').any(is_hidden)
            && !is_skipped_folder(path.rsplit('/').next().unwrap_or(path))
        {
            scan.ignored_by_git.add(path);
        }
    }
    let mut queue: VecDeque<PathBuf> = VecDeque::from([scan_dir.to_path_buf()]);
    let mut directories: usize = 1;
    while let Some(dir) = queue.pop_front() {
        let relative = |path: &Path| {
            path.strip_prefix(scan_dir)
                .unwrap_or(path)
                .to_string_lossy()
                .replace('\\', "/")
        };
        let Ok(read_dir) = std::fs::read_dir(&dir) else {
            scan.unreadable.add(&relative(&dir));
            continue;
        };
        let mut entries: Vec<PathBuf> = read_dir.flatten().map(|entry| entry.path()).collect();
        entries.sort();
        for path in entries {
            let rel = relative(&path);
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_default();
            if is_skipped_folder(&name) {
                if !is_hidden(&name) {
                    scan.skipped_folders.add(&rel);
                }
                continue;
            }
            if ignored.contains(&rel) {
                continue;
            }
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                scan.unreadable.add(&rel);
                continue;
            };
            if meta.is_dir() {
                if directories >= MAX_SCAN_DIRECTORIES {
                    scan.limit_reached = true;
                } else {
                    directories += 1;
                    queue.push_back(path);
                }
                continue;
            }
            if !meta.is_file() || !is_source_file(&name) || is_skippable_scan_path(&rel) {
                continue;
            }
            if meta.len() > MAX_FILE_BYTES {
                scan.too_large.add(&rel);
                continue;
            }
            if scan.files_scanned >= MAX_SCAN_FILES || scan.findings.len() >= MAX_SOURCE_FINDINGS {
                scan.limit_reached = true;
                return scan;
            }
            let Ok(content) = std::fs::read_to_string(&path) else {
                scan.unreadable.add(&rel);
                continue;
            };
            scan.files_scanned += 1;
            let outcome = scan_file_with_outcome(repo_id, commit_sha, &rel, &content);
            if outcome.truncated {
                scan.cut_short.add(&rel);
            }
            for accepted in &outcome.suppressed {
                scan.accepted.add(&format!(
                    "{} {}:{}",
                    accepted.rule_id, accepted.file_path, accepted.start_line
                ));
            }
            scan.findings.extend(outcome.findings);
        }
    }
    scan
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tree(PathBuf);

    impl Tree {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("fdai-source-scan-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("create test tree");
            Self(dir)
        }

        fn write(&self, rel: &str, content: impl AsRef<[u8]>) {
            let path = self.0.join(rel);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("create folder");
            std::fs::write(path, content).expect("write file");
        }

        fn scan(&self) -> SourceTreeScan {
            scan_source_tree(&self.0, "repo", "commit")
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const EXPOSED: &str = "resource \"x\" \"y\" {\n  public_network_access_enabled = true\n}\n";

    #[test]
    fn a_file_that_git_ignores_is_left_out_and_named() {
        let tree = Tree::new("ignored");
        for file in ["infra/main.tf", "infra/committed.tf", "local/main.tf"] {
            tree.write(file, EXPOSED);
        }
        let git = |args: &[&str]| {
            let done = std::process::Command::new("git")
                .arg("-C")
                .arg(&tree.0)
                .args(args)
                .output()
                .expect("run git");
            assert!(done.status.success());
        };
        git(&["init", "-q"]);
        git(&["add", "infra/committed.tf"]);
        // A rule never hides a file that is already committed.
        tree.write(".gitignore", "local/\ncommitted.tf\n");
        let scan = tree.scan();
        let found: Vec<&str> = scan.findings.iter().map(|f| f.file_path.as_str()).collect();
        assert_eq!(found, ["infra/committed.tf", "infra/main.tf"]);
        assert_eq!(scan.coverage()["ignored_by_git"]["paths"], json!(["local"]));
        assert!(scan.is_complete());
    }

    #[test]
    fn a_finding_behind_thousands_of_files_is_still_reported() {
        let tree = Tree::new("deep");
        for index in 0..1_600 {
            tree.write(&format!("a/file{index}.toml"), "x = 1\n");
        }
        tree.write("z/deep/er/main.tf", EXPOSED);
        let scan = tree.scan();
        assert_eq!(scan.files_scanned, 1_601);
        assert_eq!(scan.findings.len(), 1);
        assert_eq!(scan.findings[0].file_path, "z/deep/er/main.tf");
        assert!(scan.is_complete());
    }

    #[test]
    fn an_accepted_finding_is_listed_and_does_not_make_the_scan_partial() {
        let tree = Tree::new("accepted");
        tree.write(
            "main.tf",
            EXPOSED.replace(
                "= true",
                "= true # fdai-ignore: fdai.iac.tf.public-network-access reason=public entry point",
            ),
        );
        let scan = tree.scan();
        assert!(scan.findings.is_empty());
        assert!(scan.is_complete());
        assert_eq!(
            scan.coverage()["accepted_findings"],
            json!({"count": 1, "paths": ["fdai.iac.tf.public-network-access main.tf:2"]})
        );
    }

    #[test]
    fn files_that_could_not_be_scanned_make_the_scan_partial() {
        let large = Tree::new("large");
        large.write("big.json", vec![b' '; MAX_FILE_BYTES as usize + 1]);
        assert!(!large.scan().is_complete());
        assert_eq!(
            large.scan().coverage()["too_large_files"]["paths"][0],
            "big.json"
        );

        let binary = Tree::new("binary");
        binary.write("broken.rs", [0xff, 0xfe, 0x00]);
        assert!(!binary.scan().is_complete());
        assert_eq!(binary.scan().coverage()["unreadable_paths"]["count"], 1);

        let crowded = Tree::new("crowded");
        crowded.write(
            "main.tf",
            "public_network_access_enabled = true\n".repeat(60),
        );
        assert!(!crowded.scan().is_complete());
        assert_eq!(
            crowded.scan().coverage()["cut_short_files"]["paths"][0],
            "main.tf"
        );
    }

    #[test]
    fn dependencies_and_build_output_are_not_source() {
        let tree = Tree::new("skipped");
        tree.write("node_modules/x/main.tf", EXPOSED);
        tree.write(".cache/main.tf", EXPOSED);
        tree.write("notes.txt", EXPOSED);
        let scan = tree.scan();
        assert_eq!(scan.files_scanned, 0);
        assert!(scan.findings.is_empty() && scan.is_complete());
    }
}
