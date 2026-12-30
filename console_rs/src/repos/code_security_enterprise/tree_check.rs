// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Checks one tree without a database: the pull request check behind `--check-code`.

#[allow(unused_imports)]
use super::*;

/// What the check found and what it could not look at.
pub struct TreeCheck {
    /// Findings that need a fix, one line each.
    pub findings: Vec<String>,
    /// Dependency findings that the base commit has too.
    pub known: Vec<String>,
    /// Code or packages that were not checked. A check with a gap does not pass.
    pub gaps: Vec<String>,
}

impl TreeCheck {
    #[must_use]
    pub fn passed(&self) -> bool {
        self.findings.is_empty() && self.gaps.is_empty()
    }
}

/// Runs the scan of the Code security page over `root`. With `base`, dependencies are checked too,
/// and only an advisory that the lock files of that commit don't already have counts: a newly
/// published advisory must not stop a change that has nothing to do with it.
pub async fn check_code_tree(root: &Path, base: Option<&str>) -> Result<TreeCheck, String> {
    let licenses = default_forbidden_licenses();
    let commit = resolve_git_commit_sha(root, "HEAD").await;
    let lanes = run_source_lanes(root, root, "fdai", &commit, &licenses).await?;
    let mut gaps = gaps(&lanes, base.is_some());
    let mut findings: Vec<String> = merge_and_corroborate_findings(lanes.rule_findings)
        .iter()
        .map(describe)
        .collect();
    let mut known = Vec::new();
    if let Some(base) = base {
        let current = merge_and_corroborate_findings(lanes.sca_findings);
        match advisories_at(root, base, &current, &licenses).await {
            Ok(before) => {
                for finding in &current {
                    let in_base = before.contains(&advisory(finding));
                    let list = if in_base { &mut known } else { &mut findings };
                    list.push(describe(finding));
                }
            }
            Err(reason) => gaps.push(reason),
        }
    }
    Ok(TreeCheck { findings, known, gaps })
}

/// Advisory, package, and version. The place in the lock file moves with unrelated changes.
type Advisory = (String, Option<String>, Option<String>);

fn advisory(finding: &RuleFinding) -> Advisory {
    (
        finding.rule_id.clone(),
        finding.package_name.clone(),
        finding.installed_version.clone(),
    )
}

/// A new folder that goes away with this value.
struct OwnFolder(PathBuf);

impl OwnFolder {
    fn create() -> std::io::Result<Self> {
        let name = format!("fdai-check-code-{}-{}", std::process::id(), now_epoch_ms());
        let path = std::env::temp_dir().join(name);
        // Fails when the folder exists, so nobody else can have prepared its content.
        std::fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for OwnFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Checks the lock files that `current` names as they were at `base`, with the same advisories.
async fn advisories_at(
    root: &Path,
    base: &str,
    current: &[RuleFinding],
    licenses: &[String],
) -> Result<BTreeSet<Advisory>, String> {
    let files: BTreeSet<&str> = current.iter().map(|f| f.file_path.as_str()).collect();
    if files.is_empty() {
        return Ok(BTreeSet::new());
    }
    let commit = resolve_git_commit_sha(root, base).await;
    if !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("base commit {base} is not in this checkout"));
    }
    let before = OwnFolder::create().map_err(|e| format!("no temporary folder: {e}"))?;
    for file in files {
        let shown = Command::new("git")
            .arg("-C")
            .arg(root)
            .args(["show", "--end-of-options", &format!("{commit}:{file}")])
            .output()
            .await
            .map_err(|e| format!("git did not start: {e}"))?;
        // A lock file that the change adds holds only new packages.
        if !shown.status.success() {
            continue;
        }
        let copy = before.0.as_path().join(file);
        let folder = copy.parent().unwrap_or(before.0.as_path());
        std::fs::create_dir_all(folder)
            .and_then(|()| std::fs::write(&copy, &shown.stdout))
            .map_err(|e| format!("cannot copy {file}: {e}"))?;
    }
    let (analyzer, _) =
        resolve_fdai_code_analyzer_binary(root).ok_or("the analyzer is not installed")?;
    let report =
        run_fdai_code_analyzer_lane(&analyzer, root, before.0.as_path(), "fdai", &commit, licenses)
            .await?;
    Ok(report.sca.iter().map(advisory).collect())
}

fn describe(finding: &RuleFinding) -> String {
    format!(
        "{}:{} [{}] {}: {}",
        finding.file_path, finding.start_line, finding.severity, finding.rule_id, finding.title
    )
}

fn gaps(lanes: &SourceLanes, with_dependencies: bool) -> Vec<String> {
    let mut gaps: Vec<String> = lanes
        .lane_statuses
        .iter()
        .filter(|lane| !lane.succeeded && (with_dependencies || lane.scanner_id != "fdai-sca"))
        .map(|lane| {
            let reason = lane.reason_code.as_deref().unwrap_or("failed");
            format!("{} did not run: {reason}", lane.scanner_id)
        })
        .collect();
    gaps.extend(
        lanes
            .analyzer_coverage_limits
            .iter()
            .filter(|limit| leaves_code_unchecked(limit_code(limit)))
            .map(|limit| format!("{}: {}", limit_code(limit), limit["detail"].as_str().unwrap_or(""))),
    );
    if !lanes.source.is_complete() {
        gaps.push(format!("some files were not read: {}", lanes.source.coverage()));
    }
    gaps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lanes(succeeded: bool, limit: &str) -> SourceLanes {
        let lane = |id: &str, succeeded| ScannerLaneStatus {
            scanner_id: id.to_owned(),
            installed: true,
            succeeded,
            findings_count: 0,
            reason_code: None,
        };
        SourceLanes {
            lane_statuses: vec![lane("fdai-code-analyzer", succeeded), lane("fdai-sca", false)],
            rule_findings: Vec::new(),
            sca_findings: Vec::new(),
            sbom_rows: Vec::new(),
            truncated_sbom_count: 0,
            secrets_count: 0,
            source: Default::default(),
            settled_by_analyzer: Value::Null,
            analyzer_coverage_limits: vec![json!({"code": limit, "detail": "why"})],
        }
    }

    #[test]
    fn code_that_was_not_checked_does_not_pass() {
        let known = "analyzer.checked_by_folder";
        assert!(gaps(&lanes(true, known), false).is_empty());
        assert_eq!(gaps(&lanes(true, known), true), ["fdai-sca did not run: failed"]);
        assert_eq!(gaps(&lanes(false, known), false), ["fdai-code-analyzer did not run: failed"]);
        assert_eq!(
            gaps(&lanes(true, "analyzer.folder_failed"), false),
            ["analyzer.folder_failed: why"]
        );
        let clean = TreeCheck { findings: vec![], known: vec!["old".into()], gaps: vec![] };
        assert!(clean.passed());
        assert!(!TreeCheck { gaps: vec!["x".into()], ..clean }.passed());
    }

    #[tokio::test]
    async fn an_unsafe_line_is_named_with_its_place() {
        let root = OwnFolder::create().expect("folder");
        let code = "import subprocess\nsubprocess.run(input(), shell=True)\n";
        std::fs::write(root.0.join("a.py"), code).expect("file");
        let check = check_code_tree(&root.0, None).await.expect("check");
        assert!(!check.passed());
        assert!(check.findings.iter().any(|f| f.starts_with("a.py:2 ")), "{:?}", check.findings);
    }
}
