// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Runs the deep analyzer over a repository and reports what it could not check.

#[allow(unused_imports)]
use super::*;
use futures_util::StreamExt as _;

/// Results that one report may hold; the SARIF reader drops the rest.
const MAX_REPORT_RESULTS: usize = 500;
const PARALLEL_FOLDERS: usize = 3;
/// The analyzer was told to stop, as when the Console restarts. What was read so far says nothing
/// about the repository, so such a scan is not saved.
pub(super) const SCAN_INTERRUPTED: &str = "code_scan_interrupted";

struct Budget {
    memory_mb: &'static str,
    analysis_ms: &'static str,
    kill_after: Duration,
}

const WHOLE_TREE: Budget = Budget {
    memory_mb: "1024",
    analysis_ms: "30000",
    kill_after: Duration::from_secs(120),
};
const ONE_FOLDER: Budget = Budget {
    memory_mb: "3072",
    analysis_ms: "60000",
    kill_after: Duration::from_secs(90),
};

#[derive(Default)]
pub(super) struct AnalyzerReport {
    pub sast: Vec<RuleFinding>,
    pub sca: Vec<RuleFinding>,
    pub sbom: Vec<Value>,
    /// Packages that the analyzer found but did not list.
    pub sbom_left_out: usize,
    pub osv_loaded: bool,
    /// One row per kind of limit, with how often it was reached.
    pub limits: Vec<Value>,
    /// Findings that an `fdai-ignore` comment with a reason accepted, as `rule path:line`.
    pub accepted: BTreeSet<String>,
}

/// Whether a limit means that some code was not checked, so the scan is partial.
pub(super) fn leaves_code_unchecked(code: &str) -> bool {
    // One keeps two of many ways to a sink that is reported anyway. The other forgets the outermost
    // of nine nested calls, which adds flows and removes none.
    if matches!(
        code,
        "budget.per_sink_paths_truncated" | "budget.max_call_depth_reached"
    ) {
        return false;
    }
    code.contains("corrupted")
        || code.contains("osv_db_load_failed")
        || code.starts_with("budget.")
        || code.ends_with(".worker_panic")
        || matches!(
            code,
            "scanner.max_files_reached"
                | "scanner.properties_max_files_reached"
                | "scanner.file_too_large"
                | "analyzer.folder_failed"
                | "analyzer.results_dropped"
        )
}

pub(super) fn limit_code(limit: &Value) -> &str {
    limit.get("code").and_then(Value::as_str).unwrap_or("")
}

/// Built-in rules that the analyzer checks too, with more knowledge of the code. Its own finding
/// has another rule name, so nothing is lost when the built-in one is dropped.
const ALSO_CHECKED_BY_ANALYZER: [&str; 1] = ["fdai.rust.sql-format-string"];
/// Dropped findings that the receipt names; the count is always exact.
const MAX_SETTLED_PLACES: usize = 20;

/// Drops the built-in findings that a complete analyzer run answers, and says which ones.
pub(super) fn drop_settled_findings(findings: &mut Vec<RuleFinding>) -> Value {
    let mut places = Vec::new();
    findings.retain(|finding| {
        let settled = ALSO_CHECKED_BY_ANALYZER.contains(&finding.rule_id.as_str());
        if settled {
            places.push(format!(
                "{} {}:{}",
                finding.rule_id, finding.file_path, finding.start_line
            ));
        }
        !settled
    });
    let count = places.len();
    places.truncate(MAX_SETTLED_PLACES);
    json!({"count": count, "places": places})
}

/// Whether the analysis stopped early because the tree is too large for one run.
fn stopped_early(limit: &Value) -> bool {
    let code = limit_code(limit);
    limit["tool"] != "fdai-sca"
        && (code == "scanner.max_files_reached"
            || (code.starts_with("budget.") && leaves_code_unchecked(code)))
}

const ANALYZER_SETTINGS: [&str; 3] =
    ["FDAI_REGISTRY_TOKEN", "FDAI_REGISTRY_TOKEN_HOST", "FDAI_SCAN_WORKERS"];

/// Runs the deep analyzer with dependency checks. A tree too large for one run stops at the
/// analyzer limits, so each top-level folder is then checked on its own.
pub(super) async fn run_fdai_code_analyzer_lane(
    bin_path: &str,
    repo_root: &Path,
    scan_dir: &Path,
    repo_id: &str,
    commit_sha: &str,
    forbidden_licenses: &[String],
) -> Result<AnalyzerReport, String> {
    let mut common: Vec<std::ffi::OsString> = Vec::new();
    let mad_path = repo_root.join("tools/fdai-code-analyzer/rules/default-mad.yml");
    if std::fs::symlink_metadata(&mad_path)
        .is_ok_and(|m| !m.file_type().is_symlink() && m.is_file())
    {
        common.extend(["--mad".into(), mad_path.into()]);
    }
    let mut whole = common.clone();
    whole.push("--sca".into());
    if !forbidden_licenses.is_empty() {
        whole.extend([
            "--forbidden-licenses".into(),
            forbidden_licenses.join(",").into(),
        ]);
    }
    if let Some(osv_dir) = resolve_offline_osv_db_dir() {
        whole.extend(["--osv-db".into(), osv_dir.into()]);
    }

    let sarif = run_analyzer(bin_path, &whole, scan_dir, &WHOLE_TREE).await?;
    let mut report = read_report(&sarif, "", repo_id, commit_sha)?;
    if !report.limits.iter().any(stopped_early) {
        return Ok(report);
    }
    let folders = top_level_folders(scan_dir);
    if folders.is_empty() {
        return Ok(report);
    }
    // Each run then knows the types and callers that the other folders define.
    common.extend(["--context-root".into(), scan_dir.into()]);
    let common = &common;
    let results: Vec<(String, Result<AnalyzerReport, String>)> =
        futures_util::stream::iter(folders)
            .map(|folder| async move {
                let result = run_analyzer(bin_path, common, &scan_dir.join(&folder), &ONE_FOLDER)
                    .await
                    .and_then(|sarif| read_report(&sarif, &folder, repo_id, commit_sha));
                (folder, result)
            })
            .buffered(PARALLEL_FOLDERS)
            .collect()
            .await;
    if results.iter().any(|(_, result)| matches!(result, Err(reason) if reason == SCAN_INTERRUPTED)) {
        return Err(String::from(SCAN_INTERRUPTED));
    }
    add_folder_reports(&mut report, results);
    Ok(report)
}

/// The analyzer is a separate program, so it cannot see the saved settings by itself.
pub(super) fn pass_saved_settings(cmd: &mut Command) {
    for name in ANALYZER_SETTINGS {
        match fdai_contracts::runtime_settings::var(name) {
            Ok(value) => cmd.env(name, value),
            Err(_) => cmd.env_remove(name),
        };
    }
}

async fn run_analyzer(
    bin_path: &str,
    args: &[std::ffi::OsString],
    dir: &Path,
    budget: &Budget,
) -> Result<Value, String> {
    // fdai-ignore: fdai-ql/rust-command-injection reason=the server picks the program from fixed places and starts it without a shell
    let mut cmd = Command::new(bin_path);
    cmd.args(["scan", "--format", "sarif", "--exclude-tests"])
        .args(["--max-files", "60000"])
        .args(["--max-rss-mb", budget.memory_mb])
        .args(["--timeout-ms", budget.analysis_ms])
        .args(args)
        .arg("--")
        .arg(dir)
        .kill_on_drop(true);
    pass_saved_settings(&mut cmd);
    let out = tokio::time::timeout(budget.kill_after, cmd.output())
        .await
        .map_err(|_| String::from("fdai_code_analyzer_timeout"))?
        .map_err(|_| String::from("fdai_code_analyzer_exec_failed"))?;
    if was_told_to_stop(out.status) {
        return Err(String::from(SCAN_INTERRUPTED));
    }
    if !out.status.success() && out.stdout.is_empty() {
        return Err(String::from("fdai_code_analyzer_nonzero_exit"));
    }
    if out.stdout.len() > MAX_ANALYZER_OUTPUT_BYTES {
        return Err(String::from("fdai_code_analyzer_output_too_large"));
    }
    serde_json::from_slice(&out.stdout).map_err(|_| String::from("fdai_code_analyzer_invalid_json"))
}

/// SIGHUP, SIGINT, or SIGTERM. A crash or a kill for lack of memory is a failed check instead.
fn was_told_to_stop(status: std::process::ExitStatus) -> bool {
    use std::os::unix::process::ExitStatusExt as _;
    matches!(status.signal(), Some(1 | 2 | 15))
}

/// Top-level folders that hold the repository's own code, in name order.
fn top_level_folders(scan_dir: &Path) -> Vec<String> {
    let mut folders: Vec<String> = std::fs::read_dir(scan_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| !is_skipped_folder(name) && !is_skippable_scan_path(&format!("{name}/x")))
        .collect();
    folders.sort();
    folders
}

/// Test code, build output, and tool state are not part of the default scan.
fn is_left_out(path: &str) -> bool {
    let folders = path.rsplit_once('/').map_or("", |(folders, _)| folders);
    is_skippable_scan_path(path) || folders.split('/').any(is_hidden)
}

/// Reads one report. `folder` is the scanned folder, relative to the repository.
fn read_report(
    sarif: &Value,
    folder: &str,
    repo_id: &str,
    commit_sha: &str,
) -> Result<AnalyzerReport, String> {
    let mut sarif = sarif.clone();
    let mut report = AnalyzerReport::default();
    let mut limits: BTreeMap<(String, String), (usize, String)> = BTreeMap::new();
    let in_repo = |path: &str| {
        if folder.is_empty() {
            path.to_owned()
        } else {
            format!("{folder}/{path}")
        }
    };
    let mut kept = 0;
    for run in sarif
        .get_mut("runs")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        let tool = run
            .pointer("/tool/driver/name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let is_sca = tool.eq_ignore_ascii_case("fdai-sca");
        for notice in run
            .pointer("/invocations/0/toolExecutionNotifications")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let text = |pointer, fallback| {
                notice
                    .pointer(pointer)
                    .and_then(Value::as_str)
                    .unwrap_or(fallback)
            };
            let code = text("/descriptor/id", "analyzer.limit");
            let detail = text("/message/text", "");
            let skipped_file = detail
                .strip_prefix("skipped ")
                .and_then(|rest| rest.rsplit_once(" ("))
                .map(|(path, _)| in_repo(path));
            if code == "scanner.file_too_large" && skipped_file.is_some_and(|p| is_left_out(&p)) {
                continue;
            }
            let entry = limits
                .entry((tool.clone(), code.to_owned()))
                .or_insert_with(|| (0, in_folder(folder, detail)));
            entry.0 += 1;
        }
        if is_sca {
            if let Some(props) = run.pointer("/invocations/0/properties") {
                report.osv_loaded = props["osvDbLoaded"].as_bool().unwrap_or(false);
                if let Some(rows) = props["sbomComponents"].as_array() {
                    report.sbom.extend(rows.iter().cloned());
                    let total = props["sbomComponentsTotal"].as_u64().unwrap_or(0) as usize;
                    report.sbom_left_out += total.saturating_sub(rows.len());
                }
            }
        }
        if let Some(results) = run.get_mut("results").and_then(Value::as_array_mut) {
            results.retain_mut(|result| {
                prefix_paths(result, &in_repo);
                let path = result
                    .pointer("/locations/0/physicalLocation/artifactLocation/uri")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if is_sca {
                    return true;
                }
                if is_left_out(path) {
                    return false;
                }
                let accepted = is_accepted_in_source(result);
                if accepted {
                    let rule = result["ruleId"].as_str().unwrap_or("");
                    let line = &result["locations"][0]["physicalLocation"]["region"]["startLine"];
                    report.accepted.insert(format!("{rule} {path}:{line}"));
                }
                !accepted
            });
            kept += results.len();
        }
    }
    if kept > MAX_REPORT_RESULTS {
        let detail = format!("kept {MAX_REPORT_RESULTS} of {kept} results");
        limits.insert(
            (
                String::from("fdai-code-analyzer"),
                String::from("analyzer.results_dropped"),
            ),
            (kept - MAX_REPORT_RESULTS, in_folder(folder, &detail)),
        );
    }
    report.limits = limits
        .into_iter()
        .map(|((tool, code), (count, detail))| {
            json!({"tool": tool, "code": code, "count": count, "detail": detail})
        })
        .collect();

    let summary = parse_sarif_2_1_0(&sarif.to_string(), repo_id, commit_sha, MAX_REPORT_RESULTS)?;
    for mut finding in summary.findings {
        let from_sca = finding
            .producers
            .iter()
            .any(|p| p.eq_ignore_ascii_case("fdai-sca"));
        if finding.category == "sca" || from_sca {
            report.sca.push(finding);
        } else {
            finding.category = String::from("sast");
            report.sast.push(finding);
        }
    }
    Ok(report)
}

/// The analyzer found a comment in the code that accepts this finding and says why.
fn is_accepted_in_source(result: &Value) -> bool {
    result["suppressions"].as_array().is_some_and(|all| {
        all.iter().any(|s| {
            s["kind"] == "inSource"
                && s["status"] == "accepted"
                && s["justification"]
                    .as_str()
                    .is_some_and(|why| !why.trim().is_empty())
        })
    })
}

fn in_folder(folder: &str, detail: &str) -> String {
    if folder.is_empty() {
        detail.to_owned()
    } else {
        format!("{folder}: {detail}")
    }
}

/// Makes every location of a result relative to the repository.
fn prefix_paths(value: &mut Value, in_repo: &impl Fn(&str) -> String) {
    match value {
        Value::Object(map) => {
            for (key, child) in map.iter_mut() {
                match child.get_mut("uri") {
                    Some(Value::String(uri)) if key == "artifactLocation" => *uri = in_repo(uri),
                    _ => prefix_paths(child, in_repo),
                }
            }
        }
        Value::Array(items) => items
            .iter_mut()
            .for_each(|item| prefix_paths(item, in_repo)),
        _ => {}
    }
}

/// Adds the per-folder results. They replace the limits that stopped the whole-tree run.
fn add_folder_reports(
    report: &mut AnalyzerReport,
    folders: Vec<(String, Result<AnalyzerReport, String>)>,
) {
    let place = |f: &RuleFinding| (f.rule_id.clone(), f.file_path.clone(), f.start_line);
    let mut seen: BTreeSet<_> = report.sast.iter().map(place).collect();
    report.limits.retain(|limit| !stopped_early(limit));
    report.limits.push(json!({
        "tool": "fdai-code-analyzer",
        "code": "analyzer.checked_by_folder",
        "count": folders.len(),
        "detail": "The repository is too large for one run, so each top-level folder was checked \
                   on its own, with the code of the other folders as context. A data flow \
                   that crosses two folders was not followed to its end."
    }));
    for (folder, result) in folders {
        match result {
            Ok(part) => {
                report
                    .sast
                    .extend(part.sast.into_iter().filter(|f| seen.insert(place(f))));
                report.limits.extend(part.limits);
                report.accepted.extend(part.accepted);
            }
            Err(reason) => report.limits.push(json!({
                "tool": "fdai-code-analyzer",
                "code": "analyzer.folder_failed",
                "count": 1,
                "detail": in_folder(&folder, &reason)
            })),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_child_program_gets_every_analyzer_setting_or_none() {
        let mut cmd = super::Command::new("fdai-code-analyzer");
        super::pass_saved_settings(&mut cmd);
        let names: Vec<_> = cmd.as_std().get_envs().map(|(name, _)| name.to_owned()).collect();
        for name in super::ANALYZER_SETTINGS {
            assert!(names.iter().any(|seen| seen == name), "{name}");
        }
    }

    use super::*;

    fn result(rule: &str, path: &str) -> Value {
        json!({"ruleId": rule, "level": "error", "message": {"text": rule}, "locations": [
            {"physicalLocation": {"artifactLocation": {"uri": path}, "region": {"startLine": 3}}}
        ]})
    }

    fn sarif(results: Vec<Value>, notices: Vec<(&str, &str)>) -> Value {
        let notices: Vec<Value> = notices
            .into_iter()
            .map(|(code, text)| json!({"descriptor": {"id": code}, "message": {"text": text}}))
            .collect();
        json!({"version": "2.1.0", "runs": [{
            "tool": {"driver": {"name": "fdai-code-analyzer"}},
            "results": results,
            "invocations": [{"toolExecutionNotifications": notices}]
        }]})
    }

    #[test]
    fn only_a_request_to_stop_interrupts_a_scan() {
        use std::os::unix::process::ExitStatusExt as _;
        let ended = std::process::ExitStatus::from_raw;
        assert!(was_told_to_stop(ended(15)), "the Console restarts");
        assert!(!was_told_to_stop(ended(9)), "killed for lack of memory");
        assert!(!was_told_to_stop(ended(1 << 8)), "ended with an error");
        assert!(!was_told_to_stop(ended(0)));
    }

    fn codes(report: &AnalyzerReport) -> Vec<&str> {
        report.limits.iter().map(limit_code).collect()
    }

    #[test]
    fn a_limit_after_many_notices_still_makes_the_scan_partial() {
        let mut notices = vec![("frontend.ambiguous_dispatch", "call"); 700];
        notices.push(("budget.max_rss_exceeded", "stopped"));
        let report = read_report(&sarif(vec![], notices), "", "repo", "commit").expect("report");
        assert_eq!(report.limits.len(), 2);
        assert!(codes(&report).into_iter().any(leaves_code_unchecked));
        assert!(!leaves_code_unchecked("frontend.ambiguous_dispatch"));
        assert!(leaves_code_unchecked("scanner.max_files_reached"));
        assert!(leaves_code_unchecked("engine.worker_panic"));
    }

    #[test]
    fn a_limit_that_hides_nothing_does_not_make_the_scan_partial() {
        for code in [
            "budget.per_sink_paths_truncated",
            "budget.max_call_depth_reached",
            "analysis.nested_fields_merged",
        ] {
            assert!(!leaves_code_unchecked(code), "{code}");
            assert!(!stopped_early(&json!({"tool": "fdai-code-analyzer", "code": code})));
        }
        for code in ["budget.max_path_steps_exceeded", "budget.max_facts_exceeded"] {
            assert!(leaves_code_unchecked(code), "{code}");
            assert!(stopped_early(&json!({"tool": "fdai-code-analyzer", "code": code})));
        }
    }

    #[test]
    fn packages_that_the_report_does_not_list_are_counted() {
        let mut doc = sarif(vec![], vec![]);
        doc["runs"][0]["tool"]["driver"]["name"] = json!("fdai-sca");
        doc["runs"][0]["invocations"][0]["properties"] = json!({
            "osvDbLoaded": true,
            "sbomComponents": [{"purl": "pkg:cargo/a@1"}, {"purl": "pkg:cargo/b@1"}],
            "sbomComponentsTotal": 5
        });
        let report = read_report(&doc, "", "repo", "commit").expect("report");
        assert_eq!((report.sbom.len(), report.sbom_left_out), (2, 3));
    }

    #[test]
    fn only_a_rule_that_the_analyzer_repeats_is_settled_by_it() {
        let source = "pub fn find(name: &str) -> String {\n    format!(\"SELECT id FROM t WHERE name = '{name}'\")\n}\n";
        let scan = |path: &str, text: &str| {
            fdai_domain_core::code_security_rules::scan_file_with_outcome("r", "c", path, text).findings
        };
        let mut findings = scan("src/repo.rs", source);
        findings.extend(scan("web/app.js", "el.innerHTML = `<b>${row.name}</b>`;\n"));
        assert_eq!(findings.len(), 2);
        let settled = drop_settled_findings(&mut findings);
        assert_eq!(settled["count"], 1);
        assert_eq!(settled["places"][0], "fdai.rust.sql-format-string src/repo.rs:2");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].rule_id, "fdai.js.inner-html");
    }

    #[test]
    fn copies_and_test_code_do_not_use_up_the_result_limit() {
        let mut results = vec![result("fdai-ql/a", ".claude/worktrees/x/src/a.rs"); 600];
        results.push(result("fdai-ql/a", "src/tests/a.rs"));
        results.push(result("fdai-ql/a", ".github/workflows/ci.yml"));
        let notices = vec![
            (
                "scanner.file_too_large",
                "skipped web/dist/a.js (9 bytes > 1)",
            ),
            (
                "scanner.file_too_large",
                "skipped web/src/a.js (9 bytes > 1)",
            ),
        ];
        let report = read_report(&sarif(results, notices), "", "repo", "commit").expect("report");
        assert_eq!(report.sast.len(), 1);
        assert_eq!(report.sast[0].file_path, ".github/workflows/ci.yml");
        assert_eq!(codes(&report), ["scanner.file_too_large"]);
        assert_eq!(report.limits[0]["count"], 1);
    }

    #[test]
    fn a_finding_accepted_in_the_code_is_counted_and_not_open() {
        let with = |suppressions: Value| {
            let mut found = result("fdai-ql/a", "src/a.rs");
            found["suppressions"] = suppressions;
            read_report(&sarif(vec![found], vec![]), "svc", "repo", "commit").expect("report")
        };
        let accepted = with(json!([
            {"kind": "inSource", "status": "accepted", "justification": "fixed text"}
        ]));
        assert!(accepted.sast.is_empty());
        assert!(accepted.accepted.contains("fdai-ql/a svc/src/a.rs:3"));
        for open in [
            json!([]),
            json!([{"kind": "inSource", "status": "accepted", "justification": " "}]),
            json!([{"kind": "inSource", "status": "rejected", "justification": "fixed text"}]),
        ] {
            let report = with(open);
            assert_eq!((report.sast.len(), report.accepted.len()), (1, 0));
        }
    }

    #[test]
    fn dropped_results_are_reported() {
        let results = vec![result("fdai-ql/a", "src/a.rs"); MAX_REPORT_RESULTS + 5];
        let report = read_report(&sarif(results, vec![]), "", "repo", "commit").expect("report");
        assert_eq!(codes(&report), ["analyzer.results_dropped"]);
        assert_eq!(report.limits[0]["count"], 5);
    }

    #[test]
    fn folder_reports_add_what_the_whole_tree_run_missed() {
        let whole = sarif(
            vec![result("fdai-ql/a", "svc/src/a.rs")],
            vec![("budget.max_facts_exceeded", "stopped")],
        );
        let part = sarif(
            vec![
                result("fdai-ql/a", "src/a.rs"),
                result("fdai-ql/b", "src/a.rs"),
            ],
            vec![],
        );
        let mut report = read_report(&whole, "", "repo", "commit").expect("whole");
        assert!(report.limits.iter().any(stopped_early));
        let part = read_report(&part, "svc", "repo", "commit").expect("part");
        add_folder_reports(&mut report, vec![(String::from("svc"), Ok(part))]);
        let rules: Vec<_> = report
            .sast
            .iter()
            .map(|f| (f.rule_id.as_str(), f.file_path.as_str()))
            .collect();
        assert_eq!(
            rules,
            [("fdai-ql/a", "svc/src/a.rs"), ("fdai-ql/b", "svc/src/a.rs")]
        );
        assert!(!codes(&report).into_iter().any(leaves_code_unchecked));

        let failed = Err(String::from("fdai_code_analyzer_timeout"));
        add_folder_reports(&mut report, vec![(String::from("web"), failed)]);
        assert!(codes(&report).into_iter().any(leaves_code_unchecked));
    }
}
