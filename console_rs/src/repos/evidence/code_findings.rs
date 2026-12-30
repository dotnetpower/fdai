// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Code and image findings of the reports: the newest check of every image and repository.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use super::humanize_severity_ko;
use crate::repos::code_security_enterprise::is_settled;
use crate::repos::operations::LeftOutCodeIssues;

/// Findings in one report. The Excel files list all of them, the PDF files the most urgent ones.
const LISTED: usize = 500;

fn text<'a>(item: &'a Value, names: &[&str]) -> &'a str {
    names.iter().filter_map(|name| item.get(*name)?.as_str()).map(str::trim).find(|s| !s.is_empty()).unwrap_or("")
}

fn rank(severity: &str) -> u8 {
    match severity.to_ascii_lowercase().as_str() {
        "critical" => 1,
        "high" | "error" => 2,
        "medium" | "moderate" | "warning" => 3,
        _ => 4,
    }
}

fn title(item: &Value) -> String {
    let given = text(item, &["title", "message", "description"]);
    // The scanner titles a finding of an image with its own working data.
    let is_image = !text(item, &["image_target"]).is_empty();
    if !given.is_empty() && !(is_image && text(item, &["weakness_class"]) == "vulnerable_dependency") {
        return given.to_string();
    }
    let kind = match text(item, &["weakness_class"]) {
        "vulnerable_dependency" => "취약한 의존성 패키지",
        "misconfiguration" => "보안 설정 오류",
        "secret" | "hardcoded_secret" | "exposed_secret" => "민감 정보 노출",
        "" => "사전 보안 점검 항목",
        other => other,
    };
    let priority = text(item, &["priority"]);
    let due = item.get("due_days").and_then(Value::as_i64).map(|days| format!("기한 {days}일"));
    let more: Vec<String> = Some(priority.to_string()).filter(|p| !p.is_empty()).into_iter().chain(due).collect();
    if more.is_empty() { kind.to_string() } else { format!("{kind} ({})", more.join(" · ")) }
}

fn row(item: &Value) -> Value {
    let severity = match text(item, &["severity"]) {
        "" => "medium",
        given => given,
    };
    let severity_ko = humanize_severity_ko(severity);
    let advisory = item.pointer("/advisory_ids/0").and_then(Value::as_str).unwrap_or("").trim();
    let rule = if advisory.is_empty() { text(item, &["cve_id", "rule_id", "weakness_class", "category", "cwe"]) } else { advisory };
    let producer = item.pointer("/producers/0").and_then(Value::as_str).unwrap_or("").trim();
    let rule_id = [rule, producer].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
    let image = text(item, &["image_target"]).trim_start_matches("registry://");
    let place = text(item, &["file_path", "path", "location", "package_name", "package", "issue_id"]);
    let mut shown = json!({
        "repo": if image.is_empty() { repository(item) } else { image.to_string() },
        "severity": severity,
        "severity_ko": if severity_ko.is_empty() { "주의" } else { &severity_ko },
        "rule_id": if rule_id.is_empty() { "CODE-SEC" } else { &rule_id },
        "title": title(item),
        "file_path": place,
    });
    if !image.is_empty() {
        // The same package in two images is two findings, so the image has to be readable.
        let package = text(item, &["package_name", "package", "file_path"]);
        shown["resource"] = json!([image, package].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · "));
    }
    if let Some(until) = item.pointer("/adjudication/expires_at").and_then(Value::as_str).filter(|_| item["triage_state"] == "accepted_risk") {
        shown["accepted_until"] = json!(until);
    }
    shown
}

fn repository(item: &Value) -> String {
    let (name, commit) = (text(item, &["repository", "repo"]), text(item, &["commit_sha"]));
    if commit.len() >= 16 && commit.chars().all(|c| c.is_ascii_hexdigit()) {
        return format!("{name}@{}", &commit[..7]);
    }
    name.to_string()
}

pub(super) struct CodeFindings {
    /// The most urgent findings first.
    pub rows: Vec<Value>,
    pub cves: BTreeSet<String>,
    /// Findings whose risk is accepted now. They are in no other list or count.
    pub accepted: Vec<Value>,
    /// How many findings a decision takes out of `rows`.
    pub decisions: Value,
    /// What the report does not hold, or `null` when nothing is missing.
    pub left_out: Value,
}

pub(super) fn code_findings(issues: &[Value], left_out: LeftOutCodeIssues) -> CodeFindings {
    let listed = |keep: &dyn Fn(&Value) -> bool| {
        let mut rows: Vec<Value> = issues.iter().filter(|issue| keep(issue)).map(row).collect();
        rows.sort_by_key(|r| rank(r["severity"].as_str().unwrap_or("")));
        rows
    };
    let count = |state: &str| issues.iter().filter(|issue| issue["triage_state"] == state).count();
    let decisions = json!({
        "accepted": count("accepted_risk"),
        "false_positive": count("false_positive"),
        "fixed": count("verified_fixed"),
        "unread": left_out.decisions_unread,
    });
    let mut accepted = listed(&|issue| issue["triage_state"] == "accepted_risk");
    accepted.truncate(LISTED);
    let mut rows = listed(&|issue| !is_settled(issue));
    let cves = rows
        .iter()
        .filter_map(|r| r["rule_id"].as_str()?.split(" · ").next())
        .map(|id| id.trim().to_ascii_uppercase())
        .filter(|id| id.contains("CVE-") || id.contains("KEV"))
        .collect();
    let not_listed = rows.len().saturating_sub(LISTED);
    rows.truncate(LISTED);
    let is_whole = not_listed == 0 && (left_out.places, left_out.not_stored) == (0, 0);
    let left_out = if is_whole {
        Value::Null
    } else {
        json!({
            "not_listed": not_listed,
            "places": left_out.places,
            "findings": left_out.findings,
            "not_stored": left_out.not_stored,
        })
    };
    CodeFindings { rows, cves, accepted, decisions, left_out }
}

/// Says which findings are not among the open ones: those with a decision, and those the report leaves
/// out. A PDF lists fewer rows and says so itself.
pub(crate) fn left_out_note(report: &Value, is_en: bool, with_rows: bool) -> Option<String> {
    let part = |name: &str| report.pointer(&format!("/problem_resources/{name}")).unwrap_or(&Value::Null);
    let decisions = part("code_security_decisions");
    let decided = |name: &str| decisions[name].as_u64().unwrap_or(0);
    let mut said = Vec::new();
    let accepted = decided("accepted");
    if accepted > 0 {
        said.push(if is_en {
            format!("The risk of {accepted} code and image findings is accepted for a limited time. They are counted apart from the open ones, and the Excel file lists them.")
        } else {
            format!("위험을 수용한 코드·이미지 취약점 {accepted}건은 기한이 있어 따로 셌고, 목록은 Excel 파일에 있습니다.")
        });
    }
    let (wrong, fixed) = (decided("false_positive"), decided("fixed"));
    if wrong + fixed > 0 {
        said.push(if is_en {
            format!("{wrong} false positives and {fixed} verified fixes are not counted.")
        } else {
            format!("오탐 {wrong}건과 조치를 확인한 {fixed}건은 세지 않았습니다.")
        });
    }
    if decisions["unread"] == true {
        said.push(String::from(if is_en {
            "The decisions about code and image findings could not be read, so all of them count as open."
        } else {
            "코드·이미지 취약점의 판정을 읽지 못해 모두 처리 전으로 셌습니다."
        }));
    }
    let left_out = part("code_security_left_out");
    let count = |name: &str| left_out.get(name).and_then(Value::as_u64).unwrap_or(0);
    let rows = count("not_listed");
    if with_rows && rows > 0 {
        said.push(if is_en {
            format!("{rows} less urgent code and image findings are not listed.")
        } else {
            format!("코드·이미지 취약점 가운데 우선순위가 낮은 {rows}건은 목록에 없습니다.")
        });
    }
    let (places, findings) = (count("places"), count("findings"));
    if places > 0 {
        said.push(if is_en {
            format!("The newest checks of {places} images or repositories are not included. They hold {findings} findings.")
        } else {
            format!("이미지·저장소 {places}곳의 최근 점검은 담지 못했습니다. 여기에 취약점 {findings}건이 있습니다.")
        });
    }
    let not_stored = count("not_stored");
    if not_stored > 0 {
        said.push(if is_en {
            format!("The checks themselves did not store {not_stored} further findings.")
        } else {
            format!("점검할 때 목록이 길어 저장하지 못한 취약점 {not_stored}건도 빠져 있습니다.")
        });
    }
    (!said.is_empty()).then(|| said.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(image: &str, severity: &str) -> Value {
        json!({
            "issue_id": format!("CS-SCA-{image}"), "repo": "container-image", "severity": severity, "image_target": image,
            "advisory_ids": ["CVE-2026-1"], "producers": ["fdai-image-scanner"], "package_name": "openssl", "file_path": "image/openssl",
            "title": "[scanner] [Image linux/amd64] openssl@3",
            "weakness_class": "vulnerable_dependency", "priority": "P1", "due_days": 14,
        })
    }

    #[test]
    fn the_same_vulnerability_of_two_images_is_two_readable_rows() {
        let issues = [found("registry://reg.example/a:1", "low"), found("registry://reg.example/b:1", "critical")];
        let all = code_findings(&issues, LeftOutCodeIssues::default());
        assert_eq!(all.rows[0]["resource"], "reg.example/b:1 · openssl", "the urgent one first");
        assert_eq!(all.rows[1]["repo"], "reg.example/a:1");
        assert_eq!(all.rows[0]["title"], "취약한 의존성 패키지 (P1 · 기한 14일)");
        assert_eq!((all.cves.len(), &all.left_out), (1, &Value::Null));
    }

    #[test]
    fn a_report_names_everything_that_it_leaves_out() {
        let issues: Vec<Value> = (0..LISTED + 7).map(|i| found(&format!("reg.example/{i}:1"), "high")).collect();
        let some = code_findings(&issues, LeftOutCodeIssues { places: 3, findings: 21, not_stored: 5, ..Default::default() });
        assert_eq!(some.rows.len(), LISTED);
        let report = json!({ "problem_resources": { "code_security_left_out": some.left_out } });
        let ko = left_out_note(&report, false, true).unwrap_or_default();
        assert!(ko.contains("7건은 목록에") && ko.contains("3곳의") && ko.contains("21건이") && ko.contains("5건도"), "{ko}");
        let pdf = left_out_note(&report, true, false).unwrap_or_default();
        assert!(!pdf.contains("not listed") && pdf.contains("3 images or repositories"), "{pdf}");
        assert_eq!(left_out_note(&json!({ "problem_resources": { "code_security_left_out": null } }), false, true), None);
    }
}

/// `scripts/automation/with-local-test-database.sh cargo test -p fdai-console-v1 --lib code_findings::pg_tests -- --ignored`
#[cfg(test)]
mod pg_tests {
    use super::*;
    use crate::repos::operations::fetch_code_issue_report;
    use crate::repos::test_graph::TestGraph;

    #[tokio::test]
    #[ignore = "requires FDAI_VALIDATION_DATABASE_URL"]
    async fn every_image_counts_with_its_newest_check_and_the_rest_is_named() {
        let graph = TestGraph::create("report_images", &[], &[]).await;
        // Thirty checks of one image are newer than the only check of every other image.
        graph
            .run(
                "CREATE TABLE state_kv (key text PRIMARY KEY, value text, updated_at timestamptz); \
                 CREATE TABLE code_security_scan_run (run_id text, repo_id text, commit_sha text, git_ref text, \
                   trigger_kind text, status text, prepared_digest text, coverage_complete bool, coverage_receipt jsonb, \
                   diff_summary jsonb, issues_count int, sbom_count int, secrets_count int, issues_json jsonb, \
                   duration_ms int, actor_oid text, started_at timestamptz); \
                 INSERT INTO code_security_scan_run (run_id, repo_id, coverage_receipt, issues_count, issues_json, started_at) \
                 SELECT 'a' || n, 'images', '{\"image_target\": \"reg.example/a:1\", \"truncated_findings_count\": 4}', 1, \
                   jsonb_build_array(jsonb_build_object('issue_id', 'CS-SCA-' || n, 'severity', 'high', 'image_target', 'reg.example/a:1', \
                     'advisory_ids', jsonb_build_array('CVE-2026-' || n))), NOW() - n * INTERVAL '1 minute' FROM generate_series(1, 30) n; \
                 INSERT INTO code_security_scan_run (run_id, repo_id, coverage_receipt, issues_count, issues_json, started_at) \
                 SELECT 'i' || n, 'images', jsonb_build_object('image_target', 'reg.example/i' || n), 1, \
                   jsonb_build_array(jsonb_build_object('issue_id', 'CS-SCA-1', 'severity', 'critical', \
                     'image_target', 'reg.example/i' || n, 'advisory_ids', jsonb_build_array('CVE-2026-900'))), \
                   NOW() - INTERVAL '9 days' - n * INTERVAL '1 minute' FROM generate_series(1, 20) n",
            )
            .await;
        let (issues, left_out) = fetch_code_issue_report(&graph.db).await.expect("read");
        assert_eq!((left_out.places, left_out.findings, left_out.not_stored), (0, 0, 4));
        let all = code_findings(&issues, left_out);
        assert_eq!(all.rows.len(), 21, "one of the first image, not its old ones, and one of each other image");
        assert_eq!(all.cves.into_iter().collect::<Vec<_>>(), ["CVE-2026-1", "CVE-2026-900"]);

        assert!(left_out.decisions_unread, "the table does not exist yet");

        // The old identity `CS-SCA-1` is in all images, `CS-SCA-only` in one: only that decision continues.
        graph
            .run(
                "CREATE TABLE code_security_adjudication (adjudication_id text, issue_id text, repo_id text, decision text, \
                   rationale text, actor_oid text, approver_oid text, assignee text, expires_at timestamptz, \
                   requires_rescan_verification bool, audit_digest text, created_at timestamptz); \
                 UPDATE code_security_scan_run SET issues_json = jsonb_set(issues_json, '{0,issue_id}', to_jsonb('CS-SCA-only' || \
                   CASE run_id WHEN 'i1' THEN 'a' WHEN 'i2' THEN 'b' WHEN 'i3' THEN 'c' END)) WHERE run_id IN ('i1', 'i2', 'i3'); \
                 INSERT INTO code_security_adjudication VALUES \
                   ('d1', 'CS-SCA-onlya', '', 'false_positive', '', 'one', '', '', NULL, false, '', NOW()), \
                   ('d2', 'CS-SCA-onlyb', '', 'accepted_risk', '', 'one', '', '', NOW() + INTERVAL '9 days', false, '', NOW() - INTERVAL '1 hour'), \
                   ('d3', 'CS-SCA-onlyb', '', 'accepted_risk', '', 'one', 'two', '', NOW() + INTERVAL '9 days', false, '', NOW()), \
                   ('d4', 'CS-SCA-onlyc', '', 'accepted_risk', '', 'one', '', '', NOW() + INTERVAL '9 days', false, '', NOW()), \
                   ('d5', 'CS-SCA-1', '', 'false_positive', '', 'one', '', '', NULL, false, '', NOW())",
            )
            .await;
        let (issues, left_out) = fetch_code_issue_report(&graph.db).await.expect("read");
        let some = code_findings(&issues, left_out);
        assert_eq!(some.decisions, json!({ "accepted": 1, "false_positive": 1, "fixed": 0, "unread": false }));
        assert_eq!((some.rows.len(), some.accepted.len()), (19, 1), "a request without a second person stays open");
        assert_eq!(some.accepted[0]["repo"], "reg.example/i2");
        assert!(some.accepted[0]["accepted_until"].as_str().is_some_and(|at| at.ends_with('Z')));
        let counts = crate::repos::operations::CodeIssueCounts::of(&issues, true);
        assert_eq!(counts.total, 19, "the dashboard shows the same number");

        // More images than one read holds, and more pushed repositories than are read.
        graph
            .run(
                "INSERT INTO code_security_scan_run (run_id, repo_id, coverage_receipt, issues_count, issues_json, started_at) \
                 SELECT 'old' || n, 'images', jsonb_build_object('image_target', 'reg.example/old' || n), 2, '[]', \
                   NOW() - INTERVAL '20 days' FROM generate_series(1, 90) n; \
                 INSERT INTO state_kv SELECT 'runtime:code-security-issues:repo' || n || ':abc', '{\"issues\": [{}, {}, {}]}', \
                   NOW() - n * INTERVAL '1 hour' FROM generate_series(1, 11) n",
            )
            .await;
        let (issues, left_out) = fetch_code_issue_report(&graph.db).await.expect("read");
        assert!(issues.iter().any(|i| i["image_target"] == "reg.example/i20"), "a pushed scan does not hide the images");
        // 25 newest checks of the first image and 100 other images are read: 10 images and 1 repository are not.
        assert_eq!(left_out, LeftOutCodeIssues { places: 11, findings: 23, not_stored: 4, ..Default::default() });

        graph.run("DROP TABLE state_kv").await;
        assert!(fetch_code_issue_report(&graph.db).await.is_none(), "a failed read is no empty list");
        graph.remove().await;
    }
}
