//! SRP submodule `part2_derive_package_from_code_con` split from `operations`.

#[allow(unused_imports)]
use super::*;
use crate::repos::sample_records::{
    real_anchor_sql, real_blueprint_sql, real_breaker_sql, real_onboarding_sql, real_process_sql,
    real_progress_sql,
};
use fdai_http_runtime::real_finding_sql;

pub(super) fn derive_package_from_code_context(
    code_context: &Value,
    file_path: &str,
) -> Option<String> {
    if code_context
        .get("redacted")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return None;
    }
    let lines = code_context.get("lines").and_then(Value::as_array)?;
    let hi_start = code_context
        .get("highlight_start")
        .and_then(Value::as_i64)?;
    let hi_end = code_context
        .get("highlight_end")
        .and_then(Value::as_i64)
        .unwrap_or(hi_start);
    let hi_texts: Vec<&str> = lines
        .iter()
        .filter_map(|ln| {
            let num = ln.get("number").and_then(Value::as_i64)?;
            if num >= hi_start && num <= hi_end {
                ln.get("text").and_then(Value::as_str).map(str::trim)
            } else {
                None
            }
        })
        .collect();
    if hi_texts.is_empty() {
        return None;
    }
    let lower_path = file_path.to_ascii_lowercase();
    if lower_path.contains("requirements") && lower_path.ends_with(".txt") {
        let first = hi_texts[0];
        if !first.is_empty()
            && !first.starts_with('#')
            && (first.contains("==") || first.contains(">=") || first.contains("~="))
        {
            return Some(first.to_string());
        }
    }
    if lower_path.ends_with("package-lock.json") {
        let mut pkg_name: Option<String> = None;
        let mut version: Option<String> = None;
        for txt in &hi_texts {
            if pkg_name.is_none() {
                if let Some(idx) = txt.find("node_modules/") {
                    let rest = &txt[idx + "node_modules/".len()..];
                    if let Some(end_q) = rest.find('"') {
                        let name = rest[..end_q].trim();
                        if !name.is_empty() {
                            pkg_name = Some(name.to_string());
                        }
                    }
                }
            }
            if version.is_none() && txt.starts_with("\"version\"") {
                if let Some((_, rhs)) = txt.split_once(':') {
                    let v = rhs.trim().trim_end_matches(',').trim_matches('"');
                    if !v.is_empty() {
                        version = Some(v.to_string());
                    }
                }
            }
        }
        if let Some(name) = pkg_name {
            return Some(match version {
                Some(v) => format!("{name}@{v}"),
                None => name,
            });
        }
    }
    None
}

pub(super) fn sanitize_code_context(raw: Option<&Value>, rule_id: &str) -> Value {
    let Some(ctx) = raw.filter(|v| v.is_object()) else {
        return Value::Null;
    };
    let is_secret_rule = rule_id.to_ascii_lowercase().contains("gitleaks")
        || rule_id.to_ascii_lowercase().contains("secret");
    let redacted = ctx
        .get("redacted")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if is_secret_rule {
        return json!({
            "start_line": ctx.get("start_line").cloned().unwrap_or(Value::Null),
            "highlight_start": ctx.get("highlight_start").cloned().unwrap_or(Value::Null),
            "highlight_end": ctx.get("highlight_end").cloned().unwrap_or(Value::Null),
            "redacted": true,
            "lines": []
        });
    }
    let normalized;
    let ctx = if ctx.get("lines").and_then(Value::as_array).is_none() {
        let Some(line) = ctx
            .get("line")
            .and_then(Value::as_u64)
            .and_then(|line| usize::try_from(line).ok())
            .filter(|line| *line > 0)
        else {
            return Value::Null;
        };
        let Some(snippet) = ctx.get("snippet").and_then(Value::as_str) else {
            return Value::Null;
        };
        let numbered = match crate::code_security_context::numbered_snippet_lines(line, snippet) {
            Ok(lines) => lines,
            Err(reason) => {
                eprintln!("code_security_context_invalid reason={reason}");
                return Value::Null;
            }
        };
        normalized = json!({
            "start_line": line, "highlight_start": line, "highlight_end": line,
            "redacted": redacted,
            "lines": numbered.into_iter().map(|(number, text)| json!({"number": number, "text": text})).collect::<Vec<_>>()
        });
        &normalized
    } else {
        ctx
    };
    let hi_start = ctx.get("highlight_start").and_then(Value::as_i64);
    let compact_lines: Vec<Value> = ctx
        .get("lines")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter(
                    |ln| match (hi_start, ln.get("number").and_then(Value::as_i64)) {
                        (Some(hs), Some(num)) => num.abs_diff(hs) <= 3,
                        _ => true,
                    },
                )
                .take(7)
                .map(|ln| {
                    let num = ln.get("number").cloned().unwrap_or(Value::Null);
                    let raw_txt = ln.get("text").and_then(Value::as_str).unwrap_or("");
                    let trimmed =
                        fdai_domain_core::code_security_rules::redact_secrets_in_text(raw_txt);
                    json!({ "number": num, "text": trimmed })
                })
                .collect()
        })
        .unwrap_or_default();
    json!({
        "start_line": ctx.get("start_line").cloned().unwrap_or(Value::Null),
        "highlight_start": ctx.get("highlight_start").cloned().unwrap_or(Value::Null),
        "highlight_end": ctx.get("highlight_end").cloned().unwrap_or(Value::Null),
        "redacted": redacted,
        "lines": compact_lines
    })
}

pub(super) fn sort_code_issues_by_enterprise_risk(code_issues: &mut [Value]) {
    let prio_rank = |p: &str| -> u8 {
        match p {
            "P0" => 0,
            "P1" => 1,
            "P2" => 2,
            "P3" => 3,
            _ => 4,
        }
    };
    code_issues.sort_by(|a, b| {
        let pa = a
            .get("enterprise_priority")
            .or_else(|| a.get("priority"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let pb = b
            .get("enterprise_priority")
            .or_else(|| b.get("priority"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let ra = a.get("risk_score_100").and_then(Value::as_u64).unwrap_or(0);
        let rb = b.get("risk_score_100").and_then(Value::as_u64).unwrap_or(0);
        let sa = security_severity_rank(a.get("severity").and_then(Value::as_str).unwrap_or(""));
        let sb = security_severity_rank(b.get("severity").and_then(Value::as_str).unwrap_or(""));
        let ia = a.get("issue_id").and_then(Value::as_str).unwrap_or("");
        let ib = b.get("issue_id").and_then(Value::as_str).unwrap_or("");
        prio_rank(pa)
            .cmp(&prio_rank(pb))
            .then_with(|| rb.cmp(&ra))
            .then_with(|| sa.cmp(&sb))
            .then_with(|| ia.cmp(ib))
    });
}

pub async fn fetch_security(db: &DbHandle) -> Value {
    fetch_security_with_root(db, std::path::Path::new(".")).await
}

/// Newest code scans that are kept as state entries. A long issue list is cut there.
const CODE_ISSUES_SQL: &str = "SELECT key, value::text, \
     to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
     FROM state_kv WHERE key LIKE 'runtime:code-security-issues:%' \
     AND key NOT LIKE '%:artifacts%' ORDER BY updated_at DESC LIMIT 10";

/// SARIF reports of the same scans, which hold the issues that the state entry leaves out.
const CODE_ISSUE_ARTIFACTS_SQL: &str = "SELECT key, value::jsonb->>'sarif', \
     to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
     FROM state_kv WHERE key LIKE 'runtime:code-security-issues:%:artifacts%' \
     ORDER BY updated_at DESC LIMIT 10";

/// Number of code issues that the code security screen lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct CodeIssueCounts {
    /// At least one scan result exists, so a total of 0 means "no issue found".
    pub scanned: bool,
    pub total: i64,
    pub critical_high: i64,
}

impl CodeIssueCounts {
    fn of(issues: &[Value], scanned: bool) -> Self {
        let severe = |issue: &&Value| {
            matches!(
                issue.get("severity").and_then(Value::as_str),
                Some("critical" | "high")
            )
        };
        Self {
            scanned,
            total: issues.len() as i64,
            critical_high: issues.iter().filter(severe).count() as i64,
        }
    }
}

/// Code issues as the code security screen lists them, and whether a scan result exists. `None` when
/// the scans could not be read.
pub(crate) async fn fetch_code_issues(db: &DbHandle) -> Option<(Vec<Value>, bool)> {
    let (cs, art, runs) = tokio::join!(
        db.query_single_readonly(CODE_ISSUES_SQL),
        db.query_single_readonly(CODE_ISSUE_ARTIFACTS_SQL),
        db.query_single_readonly(crate::repos::code_security_enterprise::SCAN_RUNS_SQL),
    );
    let (cs, runs) = (cs.ok()?.rows, runs.ok()?.rows);
    let scanned = !cs.is_empty() || !runs.is_empty();
    let mut issues = collect_state_code_issues(&cs, art.ok().map(|r| r.rows).as_deref());
    crate::repos::code_security_enterprise::merge_latest_scan_run_issues(
        &mut issues,
        &runs,
        &[],
    );
    Some((issues, scanned))
}

/// Counts of [`fetch_code_issues`], so that a summary on another screen shows the same number.
pub(crate) async fn fetch_code_issue_counts(db: &DbHandle) -> Option<CodeIssueCounts> {
    let (issues, scanned) = fetch_code_issues(db).await?;
    Some(CodeIssueCounts::of(&issues, scanned))
}

/// Merges the state entries with their SARIF reports into one list without duplicate issue IDs.
pub(super) fn collect_state_code_issues(
    cs_rows: &[Vec<Option<String>>],
    artifact_rows: Option<&[Vec<Option<String>>]>,
) -> Vec<Value> {
    let mut summary_by_id: BTreeMap<String, (String, String, String, Map<String, Value>)> =
        BTreeMap::new();
    for row in cs_rows {
        let key = cell_str(row, 0);
        let parsed = parse_json_cell(row, 1);
        let updated_at = cell_str(row, 2);
        let mut parts = key.split(':');
        let repo_name = parts.nth(2).unwrap_or("repository").to_string();
        let commit_sha = parts.next().unwrap_or("").to_string();
        if let Some(arr) = parsed.get("issues").and_then(Value::as_array) {
            for item in arr {
                if let Some(obj) = item.as_object() {
                    let iid = obj
                        .get("issue_id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    if !iid.is_empty() {
                        summary_by_id.entry(iid).or_insert_with(|| {
                            (
                                repo_name.clone(),
                                commit_sha.clone(),
                                updated_at.clone(),
                                obj.clone(),
                            )
                        });
                    }
                }
            }
        }
    }

    let mut seen_ids: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut code_issues: Vec<Value> = Vec::new();

    if let Some(rows) = artifact_rows {
        for row in rows {
            let key = cell_str(row, 0);
            let sarif_raw = cell_str(row, 1);
            let updated_at = cell_str(row, 2);
            if sarif_raw.is_empty() {
                continue;
            }
            let Ok(sarif) = serde_json::from_str::<Value>(&sarif_raw) else {
                continue;
            };
            let mut parts = key.split(':');
            let repo_name = parts.nth(2).unwrap_or("repository").to_string();
            let commit_sha = parts.next().unwrap_or("").to_string();
            let Some(results) = sarif.pointer("/runs/0/results").and_then(Value::as_array) else {
                continue;
            };
            for res in results.iter().take(300) {
                let props = res.get("properties").and_then(Value::as_object);
                let iid = props
                    .and_then(|p| p.get("issue_id"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if iid.is_empty() || !seen_ids.insert(iid.clone()) {
                    continue;
                }
                let summary_entry = summary_by_id.get(&iid);
                let rule_id = res
                    .get("ruleId")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let file_path = res
                    .pointer("/locations/0/physicalLocation/artifactLocation/uri")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let start_line = res
                    .pointer("/locations/0/physicalLocation/region/startLine")
                    .and_then(Value::as_i64);
                let sev = props
                    .and_then(|p| p.get("severity"))
                    .and_then(Value::as_str)
                    .or_else(|| {
                        summary_entry
                            .and_then(|(_, _, _, m)| m.get("severity"))
                            .and_then(Value::as_str)
                    })
                    .unwrap_or("undetermined")
                    .to_ascii_lowercase();
                let raw_priority = props
                    .and_then(|p| p.get("priority"))
                    .and_then(Value::as_str)
                    .or_else(|| {
                        summary_entry
                            .and_then(|(_, _, _, m)| m.get("priority"))
                            .and_then(Value::as_str)
                    })
                    .unwrap_or("")
                    .to_string();
                let norm_priority = normalize_security_priority(&sev);
                let rationale = props
                    .and_then(|p| p.get("severity_rationale"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let cvss_score = extract_cvss_score(&rationale);
                let code_ctx =
                    sanitize_code_context(props.and_then(|p| p.get("code_context")), &rule_id);
                let explicit_pkg = props
                    .and_then(|p| p.get("package"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .or_else(|| {
                        summary_entry
                            .and_then(|(_, _, _, m)| m.get("package"))
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    });
                let (pkg_val, pkg_inferred) = if let Some(p) = explicit_pkg {
                    (Some(p), false)
                } else if let Some(p) = derive_package_from_code_context(&code_ctx, &file_path) {
                    (Some(p), true)
                } else {
                    (None, false)
                };
                let weakness_class = summary_entry
                    .and_then(|(_, _, _, m)| m.get("weakness_class"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| {
                        if rule_id.is_empty() {
                            "vulnerable_dependency".to_string()
                        } else {
                            rule_id.clone()
                        }
                    });
                let due_days = summary_entry
                    .and_then(|(_, _, _, m)| m.get("due_days"))
                    .cloned()
                    .unwrap_or(Value::Null);
                let obs_at = summary_entry
                    .map(|(_, _, ts, _)| ts.clone())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| updated_at.clone());
                let sarif_title = props
                    .and_then(|p| p.get("title"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();

                let mut obj = Map::new();
                obj.insert("issue_id".to_string(), json!(iid));
                obj.insert("repo".to_string(), json!(repo_name));
                obj.insert("commit_sha".to_string(), json!(commit_sha));
                obj.insert("observed_at".to_string(), json!(obs_at));
                obj.insert("severity".to_string(), json!(sev));
                obj.insert("priority".to_string(), json!(norm_priority));
                obj.insert("raw_priority".to_string(), json!(raw_priority));
                obj.insert("rule_id".to_string(), json!(rule_id));
                obj.insert("weakness_class".to_string(), json!(weakness_class));
                obj.insert("sarif_title".to_string(), json!(sarif_title));
                obj.insert("file_path".to_string(), json!(file_path));
                obj.insert("start_line".to_string(), json!(start_line));
                obj.insert(
                    "language".to_string(),
                    json!(infer_code_ecosystem(&file_path)),
                );
                obj.insert("package".to_string(), json!(pkg_val));
                obj.insert(
                    "package_inferred_from_context".to_string(),
                    json!(pkg_inferred),
                );
                obj.insert("due_days".to_string(), due_days);
                obj.insert("cvss_score".to_string(), json!(cvss_score));
                obj.insert("severity_rationale".to_string(), json!(rationale));
                obj.insert(
                    "severity_floor".to_string(),
                    props
                        .and_then(|p| p.get("severity_floor"))
                        .cloned()
                        .unwrap_or(Value::Null),
                );
                obj.insert(
                    "severity_ceiling".to_string(),
                    props
                        .and_then(|p| p.get("severity_ceiling"))
                        .cloned()
                        .unwrap_or(Value::Null),
                );
                obj.insert(
                    "deciding_facts".to_string(),
                    props
                        .and_then(|p| p.get("deciding_facts"))
                        .cloned()
                        .unwrap_or_else(|| json!([])),
                );
                obj.insert(
                    "confidence".to_string(),
                    props
                        .and_then(|p| p.get("confidence"))
                        .cloned()
                        .unwrap_or_else(|| json!("reported")),
                );
                obj.insert(
                    "cwe_ids".to_string(),
                    props
                        .and_then(|p| p.get("cwe_ids"))
                        .cloned()
                        .unwrap_or_else(|| json!([])),
                );
                obj.insert(
                    "advisory_ids".to_string(),
                    props
                        .and_then(|p| p.get("advisory_ids"))
                        .cloned()
                        .unwrap_or_else(|| json!([])),
                );
                obj.insert(
                    "producers".to_string(),
                    props
                        .and_then(|p| p.get("producers"))
                        .cloned()
                        .unwrap_or_else(|| json!([])),
                );
                obj.insert(
                    "known_exploited".to_string(),
                    props
                        .and_then(|p| p.get("known_exploited"))
                        .cloned()
                        .unwrap_or_else(|| json!(false)),
                );
                obj.insert("code_context".to_string(), code_ctx);
                obj.insert(
                    "flow_steps".to_string(),
                    props
                        .and_then(|p| p.get("flow_steps"))
                        .cloned()
                        .unwrap_or_else(|| json!([])),
                );
                code_issues.push(Value::Object(obj));
            }
        }
    }

    // Fallback: include any summary issues whose SARIF artifact was not present.
    for (iid, (repo_name, commit_sha, updated_at, raw_obj)) in &summary_by_id {
        if !seen_ids.insert(iid.clone()) {
            continue;
        }
        let mut obj = raw_obj.clone();
        let sev = obj
            .get("severity")
            .and_then(Value::as_str)
            .unwrap_or("undetermined")
            .to_ascii_lowercase();
        let raw_priority = obj
            .get("priority")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        obj.insert("repo".to_string(), json!(repo_name));
        obj.insert("commit_sha".to_string(), json!(commit_sha));
        obj.insert("observed_at".to_string(), json!(updated_at));
        obj.insert("severity".to_string(), json!(sev));
        obj.insert(
            "priority".to_string(),
            json!(normalize_security_priority(&sev)),
        );
        obj.insert("raw_priority".to_string(), json!(raw_priority));
        obj.insert("language".to_string(), json!("Container/Deps"));
        code_issues.push(Value::Object(obj));
    }
    code_issues
}

pub async fn fetch_security_with_root(db: &DbHandle, workspace_root: &std::path::Path) -> Value {
    let find_sql = concat!("SELECT key, value::text, \
                    to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                    FROM state_kv WHERE key LIKE 'runtime:analyzer-finding-current:%' AND ", real_finding_sql!(), " \
                    ORDER BY updated_at DESC LIMIT 200");
    let bl_sql = "SELECT value::text, \
                  to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                  FROM state_kv WHERE key = 'baseline-evaluation:latest:coverage' LIMIT 1";
    let (Ok(cs), art_res, Ok(find), Ok(bl)) = tokio::join!(
        db.query_single_readonly(CODE_ISSUES_SQL),
        db.query_single_readonly(CODE_ISSUE_ARTIFACTS_SQL),
        db.query_single_readonly(find_sql),
        db.query_single_readonly(bl_sql),
    ) else {
        return db.not_measured(
            "operations",
            "/api/v1/operations/security",
            "postgres_unreachable",
        );
    };

    let mut code_issues =
        collect_state_code_issues(&cs.rows, art_res.ok().map(|r| r.rows).as_deref());

    code_issues.sort_by(|a, b| {
        let sa = a.get("severity").and_then(Value::as_str).unwrap_or("");
        let sb = b.get("severity").and_then(Value::as_str).unwrap_or("");
        let ra = security_severity_rank(sa);
        let rb = security_severity_rank(sb);
        let ca = a.get("cvss_score").and_then(Value::as_f64).unwrap_or(-1.0);
        let cb = b.get("cvss_score").and_then(Value::as_f64).unwrap_or(-1.0);
        let ia = a.get("issue_id").and_then(Value::as_str).unwrap_or("");
        let ib = b.get("issue_id").and_then(Value::as_str).unwrap_or("");
        ra.cmp(&rb)
            .then_with(|| cb.partial_cmp(&ca).unwrap_or(std::cmp::Ordering::Equal))
            .then_with(|| ia.cmp(ib))
    });

    let analyzer_findings: Vec<Value> = find
        .rows
        .iter()
        .map(|r| {
            let v = parse_json_cell(r, 1);
            json!({
                "key": cell_str(r, 0),
                "finding_id": str_field(&v, &["finding_id"]),
                "signal": str_field(&v, &["signal"]),
                "status": str_field(&v, &["status"]),
                "severity": str_field(&v, &["severity"]),
                "assessed_by": str_field(&v, &["assessed_by"]),
                "observation": str_field(&v, &["observation"]),
                "resource_ref": str_field(&v, &["resource_ref"]),
                "occurred_at": str_field(&v, &["occurred_at"]),
                "updated_at": cell_str(r, 2)
            })
        })
        .collect();

    let baseline_summary = bl
        .rows
        .first()
        .map(|r| parse_json_cell(r, 0))
        .unwrap_or(Value::Null);

    let enterprise = crate::repos::code_security_enterprise::enrich_and_build_enterprise_posture(
        db,
        workspace_root,
        &mut code_issues,
    )
    .await;
    // A local scan run can be newer than the newest state entry, also when it found nothing.
    let latest_observed_at = enterprise
        .get("scan_runs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|run| run.get("started_at").and_then(Value::as_str))
        .map(ToOwned::to_owned)
        .chain(cs.rows.iter().map(|r| cell_str(r, 2)))
        .max()
        .unwrap_or_default();

    for issue in &mut code_issues {
        let mut rule = issue
            .get("rule_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        if issue.get("active_secret").and_then(Value::as_bool) == Some(true)
            || issue
                .get("weakness_class")
                .and_then(Value::as_str)
                .is_some_and(|s| s.contains("secret"))
            || issue
                .get("producers")
                .and_then(Value::as_array)
                .is_some_and(|list| {
                    list.iter().any(|p| {
                        p.as_str()
                            .is_some_and(|s| s.eq_ignore_ascii_case("gitleaks"))
                    })
                })
        {
            rule.push_str(" secret");
        }
        let context = sanitize_code_context(issue.get("code_context"), &rule);
        if let Some(fields) = issue.as_object_mut() {
            fields.insert("code_context".into(), context);
        }
    }
    sort_code_issues_by_enterprise_risk(&mut code_issues);

    // Recompute severity counts after merging live Pure-Rust scan runs.
    let mut sev_critical: usize = 0;
    let mut sev_high: usize = 0;
    let mut sev_medium: usize = 0;
    let mut sev_low: usize = 0;
    let mut sev_undetermined: usize = 0;
    for item in &code_issues {
        match item.get("severity").and_then(Value::as_str).unwrap_or("") {
            "critical" => sev_critical += 1,
            "high" => sev_high += 1,
            "medium" => sev_medium += 1,
            "low" | "info" => sev_low += 1,
            _ => sev_undetermined += 1,
        }
    }

    let vr_posture = vulnerability_risk::build_vulnerability_risk_posture(
        db,
        &code_issues,
        &analyzer_findings,
        &baseline_summary,
    )
    .await;

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "latest_observed_at": latest_observed_at,
        "code_security_count": code_issues.len(),
        "severity_counts": {
            "critical": sev_critical,
            "high": sev_high,
            "medium": sev_medium,
            "low": sev_low,
            "undetermined": sev_undetermined,
            "total": code_issues.len()
        },
        "code_security_issues": code_issues,
        "enterprise": enterprise,
        "analyzer_findings_count": analyzer_findings.len(),
        "analyzer_findings": analyzer_findings,
        "baseline_coverage": baseline_summary,
        "vulnerability_risk": vr_posture
    })
}

/// First non-empty top-level text field of a stored record.
fn first_text(record: &Value, keys: &[&str]) -> String {
    keys.iter()
        .map(|key| str_field(record, &[key]))
        .find(|text| !text.trim().is_empty())
        .unwrap_or_default()
}

/// Console row of a stored `runtime:operational-alert:*` record. The dispatcher stores the alert title
/// as `vector`.
pub(super) fn operational_alert_item(kv_key: &str, record: &Value, state: &str, updated_at: &str) -> Value {
    let alert_id = first_text(record, &["alert_id"]);
    let key_id = kv_key
        .strip_prefix("runtime:operational-alert:")
        .unwrap_or("");
    json!({
        "alert_id": if alert_id.is_empty() { key_id } else { &alert_id },
        "category": str_field(record, &["category"]),
        "severity": str_field(record, &["severity"]),
        "state": state,
        "title": first_text(record, &["vector", "title"]),
        "observation": str_field(record, &["observation"]),
        "resource": first_text(record, &["resource", "resource_ref"]),
        "source": first_text(record, &["source_table", "surface"]),
        "acknowledged_by": str_field(record, &["acknowledged_by"]),
        "notification": str_field(record, &["notification"]),
        "disposition": str_field(record, &["disposition"]),
        "disposition_reason": str_field(record, &["disposition_reason"]),
        "earlier_decision": record.get("earlier_decision").filter(|d| d.is_object()).cloned().unwrap_or(Value::Null),
        "detected_at": str_field(record, &["detected_at"]),
        "updated_at": updated_at
    })
}

const LISTED_OPEN_ALERTS: usize = 500;
const LISTED_HANDLED_ALERTS: usize = 200;

/// `linked_alert` is the alert that a link names. It comes first, so the cap never drops it.
pub async fn fetch_alert_quality(db: &DbHandle, linked_alert: Option<&str>) -> Value {
    let aq_sql = "SELECT key, value::text, \
                  to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                  FROM state_kv WHERE key LIKE 'operator-alert-quality:%' \
                  ORDER BY updated_at DESC LIMIT 30";
    let find_sql = concat!("SELECT key, value::text, \
                    to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                    FROM state_kv WHERE key LIKE 'runtime:analyzer-finding-current:%' AND ", real_finding_sql!(), " \
                    ORDER BY updated_at DESC LIMIT 200");
    let linked_key = fdai_adapter_postgres::pg_quote_literal(&format!(
        "runtime:operational-alert:{}",
        linked_alert.unwrap_or_default()
    ));
    // Open and handled alerts have a cap of their own, so many alerts that ended together never hide
    // the ones that wait for a person.
    // fdai-ignore: fdai.rust.sql-format-string reason=linked_key is a quoted literal
    let op_alert_sql = format!(
        "SELECT key, value::text, \
         to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM (SELECT alert.*, row_number() OVER (PARTITION BY handled ORDER BY updated_at DESC) AS place \
           FROM (SELECT key, value, updated_at, \
               lower(COALESCE(value->>'state', '')) IN ('acknowledged', 'resolved') AS handled \
             FROM state_kv WHERE key LIKE 'runtime:operational-alert:%') alert) ranked \
         WHERE key = {linked_key} OR place <= CASE WHEN handled THEN {LISTED_HANDLED_ALERTS} ELSE {LISTED_OPEN_ALERTS} END \
         ORDER BY (key = {linked_key}) DESC, updated_at DESC"
    );
    // The list above is capped, so the counts read every alert.
    let op_alert_counts_sql = "SELECT CASE lower(COALESCE(value->>'state', '')) \
                               WHEN 'acknowledged' THEN 'acknowledged' WHEN 'resolved' THEN 'resolved' \
                               ELSE 'open' END, \
                               lower(COALESCE(value->>'severity', '')), \
                               COALESCE(NULLIF(value->>'category', ''), value->>'alert_kind', ''), count(*) \
                               FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' \
                               GROUP BY 1, 2, 3 ORDER BY 4 DESC, 3";
    let scope_sql = "SELECT value::text FROM state_kv WHERE key = 'operator-projection:operations:scope.effective' LIMIT 1";
    let (Ok(aq), Ok(find), op_alerts_res, op_counts_res, scope_res, incidents, measured_quality) = tokio::join!(
        db.query_single_readonly(aq_sql),
        db.query_single_readonly(find_sql),
        db.query_single_readonly(&op_alert_sql),
        db.query_single_readonly(op_alert_counts_sql),
        db.query_single_readonly(scope_sql),
        incidents_by_alert(db),
        alert_measurement::measure_alert_quality(db),
    ) else {
        return db.not_measured(
            "operations",
            "/api/v1/operations/alert-quality",
            "postgres_unreachable",
        );
    };
    let effective_scope = part1_parse_json_cell::merge_saved_azure_scope_into_effective(
        db,
        scope_res
            .ok()
            .and_then(|r| r.rows.first().map(|row| parse_json_cell(row, 0)))
            .unwrap_or(Value::Null),
    )
    .await;

    let mut latest_index: Value = Value::Null;
    let mut reports: Vec<Value> = Vec::new();
    let mut plans: Vec<Value> = Vec::new();

    let quality_rows: Vec<(String, Value, String)> = aq
        .rows
        .iter()
        .map(|row| (cell_str(row, 0), parse_json_cell(row, 1), cell_str(row, 2)))
        .collect();
    for (key, parsed, updated_at) in without_sample_quality(quality_rows) {
        if key.contains(":index:") {
            if latest_index.is_null() {
                latest_index = json!({ "key": key, "updated_at": updated_at, "payload": parsed });
            }
        } else if key.contains(":report:") {
            reports.push(json!({ "key": key, "updated_at": updated_at, "payload": parsed }));
        } else if key.contains(":plan:") {
            plans.push(json!({ "key": key, "updated_at": updated_at, "payload": parsed }));
        }
    }

    let subscriptions = readable_refs::subscriptions_by_scope_hash(&effective_scope);
    let findings: Vec<Value> = find
        .rows
        .iter()
        .map(|r| {
            let v = parse_json_cell(r, 1);
            let resource_ref = str_field(&v, &["resource_ref"]);
            json!({
                "subscription": readable_refs::subscription_of_resource(&resource_ref, &subscriptions),
                "finding_id": str_field(&v, &["finding_id"]),
                "signal": str_field(&v, &["signal"]),
                "severity": str_field(&v, &["severity"]),
                "status": str_field(&v, &["status"]),
                "observation": str_field(&v, &["observation"]),
                "resource_ref": resource_ref,
                "updated_at": cell_str(r, 2)
            })
        })
        .collect();

    let alert_counts: Option<Vec<OperationalAlertGroup>> = op_counts_res.ok().map(|qr| {
        qr.rows
            .iter()
            .map(|r| OperationalAlertGroup {
                state: cell_str(r, 0),
                severity: cell_str(r, 1),
                category: cell_str(r, 2),
                count: cell_i64(r, 3).unwrap_or(0),
            })
            .collect()
    });
    let mut operational_alerts: Vec<Value> = op_alerts_res
        .ok()
        .map(|qr| {
            qr.rows
                .iter()
                .map(|r| {
                    let v = parse_json_cell(r, 1);
                    let st = str_field(&v, &["state"]);
                    let norm_st = if st.is_empty() {
                        String::from("open")
                    } else {
                        st.to_ascii_lowercase()
                    };
                    operational_alert_item(&cell_str(r, 0), &v, &norm_st, &cell_str(r, 2))
                })
                .collect()
        })
        .unwrap_or_default();
    for alert in &mut operational_alerts {
        if let Some((id, is_open)) = incidents.get(alert["alert_id"].as_str().unwrap_or_default()) {
            alert["incident_id"] = json!(id);
            alert["incident_is_open"] = json!(is_open);
        }
    }
    readable_refs::name_azure_policies(db, &mut operational_alerts).await;
    let ack_summary = operational_alert_summary(alert_counts.as_deref(), operational_alerts.len());

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "effective_scope": effective_scope,
        "latest_index": latest_index,
        "report_count": reports.len(),
        "plan_count": plans.len(),
        "reports": reports,
        "plans": plans,
        "analyzer_findings": findings,
        "operational_alerts": operational_alerts,
        "ack_summary": ack_summary,
        "measured_quality": measured_quality
    })
}

/// The tenant that the retired local seeding script wrote into its fixed example numbers.
const SAMPLE_QUALITY_TENANT: &str = "tenant:azure-local";

/// Leaves out the example records of the retired local seeding script, which look like a
/// measurement. The stored rows stay; every record under the same owner digest belongs to them.
fn without_sample_quality(rows: Vec<(String, Value, String)>) -> Vec<(String, Value, String)> {
    let owner = |key: &str| key.split(':').nth(1).unwrap_or_default().to_owned();
    let samples: std::collections::BTreeSet<String> = rows
        .iter()
        .filter(|(_, v, _)| {
            ["/assessment/tenant_ref", "/plan/tenant_ref"]
                .iter()
                .any(|p| v.pointer(p).and_then(Value::as_str) == Some(SAMPLE_QUALITY_TENANT))
        })
        .map(|(key, _, _)| owner(key))
        .collect();
    rows.into_iter().filter(|(key, _, _)| !samples.contains(&owner(key))).collect()
}

/// One row of the complete alert count.
struct OperationalAlertGroup {
    state: String,
    severity: String,
    category: String,
    count: i64,
}

/// Counts over every alert, never over the capped list. A failed count is null, not zero.
fn operational_alert_summary(groups: Option<&[OperationalAlertGroup]>, listed: usize) -> Value {
    let Some(groups) = groups else {
        return json!({
            "open": null, "acknowledged": null, "resolved": null, "handled": null, "total": null,
            "ack_rate_pct": null, "listed": listed, "open_by_severity": {}, "open_by_category": []
        });
    };
    let of = |state: &str| -> i64 {
        groups.iter().filter(|g| g.state == state).map(|g| g.count).sum()
    };
    let (open, acknowledged, resolved) = (of("open"), of("acknowledged"), of("resolved"));
    let handled = acknowledged + resolved;
    let total = open + handled;
    let mut by_severity: std::collections::BTreeMap<&str, i64> = std::collections::BTreeMap::new();
    for g in groups.iter().filter(|g| g.state == "open") {
        *by_severity.entry(&g.severity).or_insert(0) += g.count;
    }
    let by_category: Vec<Value> = groups
        .iter()
        .filter(|g| g.state == "open")
        .map(|g| json!({ "category": g.category, "severity": g.severity, "count": g.count }))
        .collect();
    json!({
        "open": open,
        "acknowledged": acknowledged,
        "resolved": resolved,
        "handled": handled,
        "total": total,
        "ack_rate_pct": (total > 0)
            .then(|| ((handled as f64) / (total as f64) * 1000.0).round() / 10.0),
        "listed": listed,
        "open_by_severity": by_severity,
        "open_by_category": by_category
    })
}

#[cfg(test)]
mod operational_alert_summary_tests {
    use super::*;

    fn group(state: &str, severity: &str, category: &str, count: i64) -> OperationalAlertGroup {
        OperationalAlertGroup {
            state: state.into(),
            severity: severity.into(),
            category: category.into(),
            count,
        }
    }

    #[test]
    fn example_quality_records_are_never_shown_as_a_measurement() {
        let row = |key: &str, value: Value| (key.to_owned(), value, String::new());
        let kept = without_sample_quality(vec![
            row("operator-alert-quality:aaa:index:latest", json!({})),
            row("operator-alert-quality:aaa:report:1", json!({"assessment": {"tenant_ref": "tenant:azure-local"}})),
            row("operator-alert-quality:aaa:plan:1", json!({"plan": {"tenant_ref": "tenant:azure-local"}})),
            row("operator-alert-quality:bbb:report:1", json!({"assessment": {"tenant_ref": "tenant:example"}})),
        ]);
        let keys: Vec<&str> = kept.iter().map(|(key, _, _)| key.as_str()).collect();
        assert_eq!(keys, ["operator-alert-quality:bbb:report:1"]);
    }

    #[test]
    fn counts_cover_every_alert_when_the_list_is_capped() {
        let groups = [
            group("open", "critical", "activity", 560),
            group("open", "high", "posture", 818),
            group("resolved", "high", "posture", 98),
        ];
        let v = operational_alert_summary(Some(&groups), 500);
        assert_eq!(v["open"], 1378);
        assert_eq!(v["total"], 1476);
        assert_eq!(v["listed"], 500);
        assert_eq!(v["ack_rate_pct"], 6.6);
        assert_eq!(v["open_by_severity"]["critical"], 560);
        assert_eq!(v["open_by_category"][1]["count"], 818);
    }

    #[test]
    fn a_failed_count_is_null_and_not_zero() {
        let v = operational_alert_summary(None, 500);
        assert!(v["total"].is_null() && v["open"].is_null());
        assert!(operational_alert_summary(Some(&[]), 0)["ack_rate_pct"].is_null());
    }
}

pub(super) const PG_QUERY_TOOL_SIGNATURES: &[(&str, &str)] = &[
    ("psql", "psql"),
    ("dbeaver", "DBeaver"),
    ("datagrip", "DataGrip"),
    ("pgadmin", "pgAdmin"),
    ("azuredatastudio", "Azure Data Studio"),
    ("azure data studio", "Azure Data Studio"),
    ("tableplus", "TablePlus"),
    ("heidisql", "HeidiSQL"),
    ("navicat", "Navicat"),
    ("sqltools", "VS Code SQLTools"),
    ("vscode", "VS Code"),
    ("postico", "Postico"),
    ("pgcli", "pgcli"),
    ("sqlectron", "Sqlectron"),
    ("jetbrains", "JetBrains IDE"),
];

pub(crate) fn detect_pg_query_tool_name(app_name: &str) -> Option<&'static str> {
    let low = app_name.trim().to_ascii_lowercase();
    if low.is_empty() {
        return None;
    }
    for &(needle, display) in PG_QUERY_TOOL_SIGNATURES {
        if low.contains(needle) {
            return Some(display);
        }
    }
    None
}

/// Live read-only Track-B (`pg_stat_activity` + `pg_settings`) PostgreSQL direct
/// query-tool access detector. Never selects raw SQL text (`query` column omitted)
/// and never executes session termination (`execution_authority = false`).
pub async fn fetch_pg_direct_access_live(db: &DbHandle) -> Value {
    let sess_sql = "SELECT pid::bigint, COALESCE(usename, ''), COALESCE(datname, ''), \
                    COALESCE(host(client_addr), ''), COALESCE(application_name, ''), \
                    COALESCE(state, ''), \
                    COALESCE(to_char(backend_start AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
                    FROM pg_stat_activity \
                    WHERE backend_type = 'client backend' AND pid <> pg_backend_pid() \
                    ORDER BY backend_start DESC LIMIT 50";
    let cfg_sql = "SELECT name, COALESCE(setting, '') FROM pg_settings \
                   WHERE name IN ('log_connections', 'log_line_prefix', 'shared_preload_libraries')";
    let (sess_res, cfg_res) = tokio::join!(
        db.query_single_readonly(sess_sql),
        db.query_single_readonly(cfg_sql),
    );
    let Ok(sr) = sess_res else {
        return json!({
            "rule_id": "postgresql-server.direct-query-tool-access",
            "measurement_state": "not-measured",
            "reason": "pg_stat_activity_unavailable",
            "active_direct_sessions": Value::Null,
            "alerts": []
        });
    };

    let mut log_connections_enabled: Option<bool> = None;
    let mut log_line_prefix_valid: Option<bool> = None;
    let mut pgaudit_enabled: Option<bool> = None;
    if let Ok(cr) = cfg_res {
        for r in &cr.rows {
            let name = cell_str(r, 0);
            let val = cell_str(r, 1);
            if name == "log_connections" {
                log_connections_enabled = Some(val.eq_ignore_ascii_case("on"));
            } else if name == "log_line_prefix" {
                log_line_prefix_valid =
                    Some(val.contains("%a") && val.contains("%u") && val.contains("%h"));
            } else if name == "shared_preload_libraries" {
                pgaudit_enabled = Some(val.to_ascii_lowercase().contains("pgaudit"));
            }
        }
    }

    let explicit_allowed_principals: Vec<String> = fdai_contracts::runtime_settings::var("FDAI_PG_ALLOWED_PRINCIPALS")
        .ok()
        .map(|raw| {
            raw.split(',')
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let mut alerts: Vec<Value> = Vec::new();
    for r in &sr.rows {
        let pid = cell_i64(r, 0).unwrap_or(0);
        let principal = cell_str(r, 1);
        let database = cell_str(r, 2);
        let client_ip = cell_str(r, 3);
        let app_name = cell_str(r, 4);
        let state = cell_str(r, 5);
        let started_at = cell_str(r, 6);

        let detected_tool = detect_pg_query_tool_name(&app_name);
        let unallowlisted_principal = !explicit_allowed_principals.is_empty()
            && !principal.is_empty()
            && !explicit_allowed_principals
                .iter()
                .any(|p| p == &principal.to_ascii_lowercase());

        let mut matched_signals: Vec<&'static str> = Vec::new();
        if detected_tool.is_some() {
            matched_signals.push("query_tool_signature");
        }
        if unallowlisted_principal {
            matched_signals.push("unallowlisted_principal");
        }
        if matched_signals.is_empty() {
            continue;
        }
        let tool_label = detected_tool.unwrap_or(if app_name.is_empty() {
            "미식별 클라이언트"
        } else {
            app_name.as_str()
        });
        let ip_label = if client_ip.is_empty() {
            "로컬 소켓"
        } else {
            client_ip.as_str()
        };
        alerts.push(json!({
            "id": format!("PG-DIRECT-{pid}"),
            "pid": pid,
            "rule_id": "postgresql-server.direct-query-tool-access",
            "severity": "critical",
            "notification_route": "database_direct_access_critical_alert",
            "principal": principal,
            "database": database,
            "client_ip": client_ip,
            "application_name": app_name,
            "detected_tool": tool_label,
            "session_state": state,
            "opened_at": started_at,
            "matched_signals": matched_signals,
            "execution_authority": false,
            "hil_queue_path": "/operations/hil-queue",
            "title": format!("PostgreSQL 직접 쿼리 도구 접속 감지 ({tool_label} · {database})"),
            "summary": format!(
                "계정 '{}'가 {}에서 '{}' 도구로 '{}' DB에 직접 접속 중입니다. 자동 세션 종료는 수행하지 않으며 승인 대기함에서 접근 제한을 검토하세요.",
                principal, ip_label, tool_label, database
            )
        }));
    }

    json!({
        "rule_id": "postgresql-server.direct-query-tool-access",
        "measurement_state": "measured",
        "source_track": "pg_stat_activity",
        "notification_route": "database_direct_access_critical_alert",
        "execution_authority": false,
        "prerequisites": {
            "log_connections_enabled": log_connections_enabled,
            "log_line_prefix_has_app_user_host": log_line_prefix_valid,
            "pgaudit_enabled": pgaudit_enabled,
            "pg_stat_activity_enabled": true
        },
        "active_direct_sessions": alerts.len(),
        "critical_alerts": alerts.len(),
        "alerts": alerts
    })
}

pub async fn fetch_detection_readiness(db: &DbHandle) -> Value {
    let cov_recent_sql = "SELECT state_type, source_identity, count(*)::bigint, \
                          SUM(CASE WHEN complete THEN 1 ELSE 0 END)::bigint, \
                          COALESCE(MAX(limitation), ''), \
                          to_char(MAX(recorded_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                          FROM operational_state_transition_coverage \
                          WHERE recorded_at >= NOW() - INTERVAL '7 days' \
                          GROUP BY state_type, source_identity ORDER BY 3 DESC LIMIT 30";
    let cov_all_sql = "SELECT state_type, source_identity, count(*)::bigint, \
                       SUM(CASE WHEN complete THEN 1 ELSE 0 END)::bigint, \
                       COALESCE(MAX(limitation), ''), \
                       to_char(MAX(recorded_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                       FROM operational_state_transition_coverage \
                       GROUP BY state_type, source_identity ORDER BY 3 DESC LIMIT 30";
    // Surface only cursors for active AKS clusters present in current inventory (or freshly
    // updated within 7 days without `source_unavailable`), avoiding stale cursors from deleted clusters.
    let kube_sql = "SELECT c.cluster_ref, c.sequence, COALESCE(c.limitation, ''), \
                    COALESCE(to_char(c.coverage_through_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), ''), \
                    to_char(c.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                    FROM kubernetes_lifecycle_cursor c \
                    WHERE (c.updated_at >= NOW() - INTERVAL '7 days' AND COALESCE(c.limitation, '') <> 'source_unavailable') \
                       OR EXISTS ( \
                           SELECT 1 FROM ontology_resource r \
                           WHERE r.object_type = 'Resource' \
                             AND LOWER(COALESCE(r.properties->'properties'->>'providerType', '')) = 'microsoft.containerservice/managedclusters' \
                             AND LOWER(COALESCE(r.properties->'properties'->>'providerRef', '')) = LOWER(c.cluster_ref) \
                       ) \
                    ORDER BY c.updated_at DESC LIMIT 20";
    let camp_sql = "SELECT key, value::text, \
                    to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                    GREATEST(0, EXTRACT(EPOCH FROM (NOW() - updated_at))::bigint) \
                    FROM state_kv WHERE key LIKE 'observation-campaign:source:%' ORDER BY key LIMIT 20";
    let (cov_recent_res, kube_res, camp_res, pg_guard) = tokio::join!(
        db.query_single_readonly(cov_recent_sql),
        db.query_single_readonly(kube_sql),
        db.query_single_readonly(camp_sql),
        fetch_pg_direct_access_live(db),
    );
    let (Ok(cov_recent), Ok(kube), Ok(camp)) = (cov_recent_res, kube_res, camp_res) else {
        return db.not_measured(
            "operations",
            "/api/v1/operations/detection-readiness",
            "postgres_unreachable",
        );
    };
    let cov = if !cov_recent.rows.is_empty() {
        cov_recent
    } else {
        match db.query_single_readonly(cov_all_sql).await {
            Ok(all) => all,
            Err(_) => cov_recent,
        }
    };

    let coverage_groups: Vec<Value> = cov
        .rows
        .iter()
        .map(|r| {
            let total = cell_i64(r, 2).unwrap_or(0);
            let complete = cell_i64(r, 3).unwrap_or(0);
            json!({
                "state_type": cell_str(r, 0),
                "source_identity": cell_str(r, 1),
                "total": total,
                "complete": complete,
                "limitation": cell_str(r, 4),
                "last_recorded_at": cell_str(r, 5)
            })
        })
        .collect();

    let kubernetes_cursors: Vec<Value> = kube
        .rows
        .iter()
        .map(|r| {
            json!({
                "cluster_ref": cell_str(r, 0),
                "sequence": cell_i64(r, 1).unwrap_or(0),
                "limitation": cell_str(r, 2),
                "coverage_through_at": cell_str(r, 3),
                "updated_at": cell_str(r, 4)
            })
        })
        .collect();

    let mut observation_sources: Vec<Value> = camp
        .rows
        .iter()
        .map(|r| {
            let v = parse_json_cell(r, 1);
            let age_seconds = cell_i64(r, 3).unwrap_or(0).max(0);
            let freshness_state = if age_seconds >= 86_400 {
                "expired"
            } else if age_seconds >= 21_600 {
                "stale"
            } else {
                "fresh"
            };
            json!({
                "source_id": str_field(&v, &["source_id"]),
                "domain": str_field(&v, &["domain"]),
                "status": str_field(&v, &["status"]),
                "coverage": str_field(&v, &["coverage"]),
                "freshness": str_field(&v, &["freshness"]),
                "freshness_state": freshness_state,
                "age_seconds": age_seconds,
                "owner_agent": str_field(&v, &["owner_agent"]),
                "duration_ms": num_field(&v, &["duration_ms"]),
                "reason_codes": v.get("reason_codes").cloned().unwrap_or_else(|| json!([])),
                "updated_at": cell_str(r, 2)
            })
        })
        .collect();

    let pg_log_conn = pg_guard
        .pointer("/prerequisites/log_connections_enabled")
        .and_then(Value::as_bool);
    let pg_prefix_valid = pg_guard
        .pointer("/prerequisites/log_line_prefix_has_app_user_host")
        .and_then(Value::as_bool);
    let mut pg_reasons: Vec<&'static str> = Vec::new();
    if pg_log_conn == Some(false) {
        pg_reasons.push("pg_log_connections_disabled");
    }
    if pg_prefix_valid == Some(false) {
        pg_reasons.push("pg_log_line_prefix_incomplete");
    }
    let pg_full_coverage = pg_log_conn == Some(true) && pg_prefix_valid != Some(false);
    let pg_live_entry = json!({
        "source_id": "pg-direct-access",
        "domain": "logs",
        "status": if pg_guard.get("measurement_state").and_then(Value::as_str) == Some("measured") {
            if pg_reasons.is_empty() { "healthy" } else { "degraded" }
        } else {
            "unavailable"
        },
        "coverage": if pg_full_coverage { "complete" } else { "partial_session_only" },
        "freshness": "live",
        "freshness_state": "fresh",
        "owner_agent": "Heimdall",
        "duration_ms": 0,
        "reason_codes": pg_reasons,
        "updated_at": ""
    });
    if let Some(existing) = observation_sources
        .iter_mut()
        .find(|s| s.get("source_id").and_then(Value::as_str) == Some("pg-direct-access"))
    {
        let existing_updated = existing
            .get("updated_at")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let existing_age = existing.get("age_seconds").cloned();
        *existing = pg_live_entry;
        if let Some(obj) = existing.as_object_mut() {
            if !existing_updated.is_empty() {
                obj.insert("updated_at".into(), json!(existing_updated));
            }
            if let Some(age) = existing_age {
                obj.insert("age_seconds".into(), age);
            }
        }
    } else {
        observation_sources.push(pg_live_entry);
    }

    let threat_catalog =
        fdai_domain_core::subscription_security_shield::threat_catalog_summary_json();
    observation_sources.push(json!({
        "source_id": "airgapped-threat-signature-engine",
        "domain": "security",
        "status": "healthy",
        "coverage": "complete",
        "freshness": "live",
        "owner_agent": "Heimdall",
        "duration_ms": 0,
        "reason_codes": [],
        "updated_at": ""
    }));

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "coverage_groups": coverage_groups,
        "kubernetes_cursors": kubernetes_cursors,
        "observation_sources": observation_sources,
        "pg_direct_access_guard": pg_guard,
        "threat_signature_catalog": threat_catalog
    })
}

pub async fn fetch_conversation_delivery(db: &DbHandle) -> Value {
    let dlv_sql = "SELECT delivery_id, channel_kind, state, attempt_count, \
                   COALESCE(scope_ref, ''), COALESCE(conversation_id, ''), \
                   COALESCE(last_error_code, ''), duplicate_risk, \
                   to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                   COALESCE(to_char(terminal_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
                   FROM conversation_outbound_delivery ORDER BY created_at DESC LIMIT 50";
    let brk_sql = concat!("SELECT adapter_id, channel_kind, mode, revision, COALESCE(reason, ''), \
                   to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                   FROM conversation_adapter_breaker WHERE ", real_breaker_sql!(), " ORDER BY adapter_id LIMIT 20");
    let kv_dlv_sql = "SELECT key, value::text, \
                      to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                      FROM state_kv WHERE key LIKE 'runtime:alert-delivery:%' \
                      ORDER BY updated_at DESC LIMIT 50";
    let kv_brk_sql = "SELECT key, value::text, \
                      to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                      FROM state_kv WHERE key LIKE 'runtime:alert-channel-breaker:%' \
                      ORDER BY updated_at DESC LIMIT 20";
    let (Ok(dlv), Ok(brk), kv_dlv_res, kv_brk_res) = tokio::join!(
        db.query_single_readonly(dlv_sql),
        db.query_single_readonly(brk_sql),
        db.query_single_readonly(kv_dlv_sql),
        db.query_single_readonly(kv_brk_sql),
    ) else {
        return db.not_measured(
            "operations",
            "/api/v1/operations/conversation-delivery",
            "postgres_unreachable",
        );
    };

    let mut seen_dlv = std::collections::BTreeSet::<String>::new();
    let mut deliveries: Vec<Value> = dlv
        .rows
        .iter()
        .map(|r| {
            let id = cell_str(r, 0);
            seen_dlv.insert(id.clone());
            json!({
                "delivery_id": id,
                "channel_kind": cell_str(r, 1),
                "state": cell_str(r, 2),
                "attempt_count": cell_i64(r, 3).unwrap_or(0),
                "scope_ref": cell_str(r, 4),
                "conversation_id": cell_str(r, 5),
                "last_error_code": cell_str(r, 6),
                "duplicate_risk": cell_str(r, 7) == "t" || cell_str(r, 7) == "true",
                "created_at": cell_str(r, 8),
                "terminal_at": cell_str(r, 9)
            })
        })
        .collect();

    if let Ok(kv_dlv) = kv_dlv_res {
        for r in &kv_dlv.rows {
            let v = parse_json_cell(r, 1);
            let id = str_field(&v, &["delivery_id"]);
            let fallback_id = cell_str(r, 0)
                .strip_prefix("runtime:alert-delivery:")
                .unwrap_or("")
                .to_string();
            let final_id = if id.is_empty() { fallback_id } else { id };
            if final_id.is_empty() || !seen_dlv.insert(final_id.clone()) {
                continue;
            }
            let updated_at = cell_str(r, 2);
            let created_at = str_field(&v, &["created_at"]);
            let terminal_at = str_field(&v, &["terminal_at"]);
            deliveries.push(json!({
                "delivery_id": final_id,
                "channel_kind": str_field(&v, &["channel_kind"]),
                "state": str_field(&v, &["state"]),
                "attempt_count": v.get("attempt_count").and_then(Value::as_i64).unwrap_or(1),
                "scope_ref": str_field(&v, &["scope_ref"]),
                "conversation_id": str_field(&v, &["conversation_id"]),
                "last_error_code": str_field(&v, &["last_error_code"]),
                "error_detail": str_field(&v, &["error_detail"]),
                "http_status": v.get("http_status").and_then(Value::as_i64),
                "latency_ms": v.get("latency_ms").and_then(Value::as_i64),
                "duration_ms": v.get("duration_ms").or_else(|| v.get("latency_ms")).and_then(Value::as_i64),
                "duplicate_risk": v.get("duplicate_risk").and_then(Value::as_bool).unwrap_or(false),
                "created_at": if created_at.is_empty() { updated_at.clone() } else { created_at },
                "terminal_at": if terminal_at.is_empty() { updated_at } else { terminal_at }
            }));
        }
    }
    deliveries.sort_by(|a, b| {
        let ta = a.get("created_at").and_then(Value::as_str).unwrap_or("");
        let tb = b.get("created_at").and_then(Value::as_str).unwrap_or("");
        tb.cmp(ta)
    });
    deliveries.truncate(50);

    let mut breaker_map: std::collections::BTreeMap<String, Value> = std::collections::BTreeMap::new();
    for r in &brk.rows {
        let aid = cell_str(r, 0);
        breaker_map.insert(
            aid.clone(),
            json!({
                "adapter_id": aid,
                "channel_kind": cell_str(r, 1),
                "mode": cell_str(r, 2),
                "revision": cell_i64(r, 3).unwrap_or(0),
                "reason": cell_str(r, 4),
                "updated_at": cell_str(r, 5)
            }),
        );
    }
    if let Ok(kv_brk) = kv_brk_res {
        for r in &kv_brk.rows {
            let v = parse_json_cell(r, 1);
            let aid = str_field(&v, &["adapter_id"]);
            if aid.is_empty() {
                continue;
            }
            let updated_at = cell_str(r, 2);
            let prev_ts = breaker_map
                .get(&aid)
                .and_then(|x| x.get("updated_at"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if updated_at.as_str() >= prev_ts {
                breaker_map.insert(
                    aid.clone(),
                    json!({
                        "adapter_id": aid,
                        "channel_kind": str_field(&v, &["channel_kind"]),
                        "mode": str_field(&v, &["mode"]),
                        "revision": v.get("revision").and_then(Value::as_i64).unwrap_or(1),
                        "reason": str_field(&v, &["reason"]),
                        "updated_at": updated_at
                    }),
                );
            }
        }
    }
    let breakers: Vec<Value> = breaker_map.into_values().collect();

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "count": deliveries.len(),
        "items": deliveries,
        "breakers": breakers
    })
}

pub async fn fetch_workflows_and_processes(db: &DbHandle) -> Value {
    let wf_sql = "SELECT definition_id, workflow_name, workflow_version, lifecycle, origin, \
                  COALESCE(visibility, ''), COALESCE(owner_ref, ''), \
                  to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                  FROM workflow_definition ORDER BY created_at DESC LIMIT 100";
    let pr_sql = concat!("SELECT process_id, workflow_ref, COALESCE(workflow_version, ''), status, \
                  COALESCE(current_step, ''), COALESCE(target_resource_id, ''), \
                  COALESCE(correlation_id, ''), revision, \
                  to_char(started_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                  to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                  FROM process_runtime WHERE ", real_process_sql!(), " ORDER BY updated_at DESC LIMIT 100");
    let ev_sql = concat!("SELECT seq, event_id, process_id, kind, COALESCE(step_id, ''), attempt, \
                  to_char(recorded_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                  COALESCE(payload::text, '{}') \
                  FROM process_event WHERE ", real_process_sql!(), " ORDER BY seq DESC LIMIT 60");
    let bp_sql = concat!("SELECT candidate_id, normalized_task_intent, schedule_class, \
                  COALESCE(schedule_expression, ''), state, enabled, shadow_only, \
                  COALESCE(confidence::text, ''), COALESCE(proposer, ''), \
                  COALESCE(resource_scope, ''), COALESCE(estimated_cost_microusd, 0), \
                  COALESCE(required_tools::text, '[]'), COALESCE(isolation_profile::text, '{}') \
                  FROM automation_blueprint_candidate WHERE ", real_blueprint_sql!(), " ORDER BY created_at DESC LIMIT 500");
    let app_sql = "SELECT value::text FROM state_kv WHERE key = 'operator-projection:operations:process.apps' LIMIT 1";

    let (Ok(wf), Ok(pr), Ok(ev), Ok(bp), Ok(apps)) = tokio::join!(
        db.query_single_readonly(wf_sql),
        db.query_single_readonly(pr_sql),
        db.query_single_readonly(ev_sql),
        db.query_single_readonly(bp_sql),
        db.query_single_readonly(app_sql),
    ) else {
        return db.not_measured(
            "operations",
            "/api/v1/operations/automation",
            "postgres_unreachable",
        );
    };

    let process_apps = apps
        .rows
        .first()
        .map(|r| parse_json_cell(r, 0))
        .unwrap_or(Value::Null);

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "process_apps": process_apps,
        "workflows": wf.rows.iter().map(|r| json!({
            "definition_id": cell_str(r, 0),
            "name": cell_str(r, 1),
            "version": cell_str(r, 2),
            "lifecycle": cell_str(r, 3),
            "origin": cell_str(r, 4),
            "visibility": cell_str(r, 5),
            "owner_ref": cell_str(r, 6),
            "created_at": cell_str(r, 7)
        })).collect::<Vec<_>>(),
        "processes": pr.rows.iter().map(|r| json!({
            "process_id": cell_str(r, 0),
            "workflow_ref": cell_str(r, 1),
            "workflow_version": cell_str(r, 2),
            "status": cell_str(r, 3),
            "current_step": cell_str(r, 4),
            "target_resource_id": cell_str(r, 5),
            "correlation_id": cell_str(r, 6),
            "revision": cell_i64(r, 7).unwrap_or(0),
            "started_at": cell_str(r, 8),
            "updated_at": cell_str(r, 9)
        })).collect::<Vec<_>>(),
        "process_events": ev.rows.iter().map(|r| json!({
            "seq": cell_i64(r, 0).unwrap_or(0),
            "event_id": cell_str(r, 1),
            "process_id": cell_str(r, 2),
            "kind": cell_str(r, 3),
            "step_id": cell_str(r, 4),
            "attempt": cell_i64(r, 5).unwrap_or(1),
            "recorded_at": cell_str(r, 6),
            "payload": parse_json_cell(r, 7)
        })).collect::<Vec<_>>(),
        "blueprints": bp.rows.iter().map(|r| json!({
            "candidate_id": cell_str(r, 0),
            "intent": cell_str(r, 1),
            "schedule_class": cell_str(r, 2),
            "schedule_expression": cell_str(r, 3),
            "state": cell_str(r, 4),
            "enabled": cell_str(r, 5) == "t" || cell_str(r, 5) == "true",
            "shadow_only": cell_str(r, 6) == "t" || cell_str(r, 6) == "true",
            "confidence": cell_str(r, 7),
            "proposer": cell_str(r, 8),
            "resource_scope": cell_str(r, 9),
            "estimated_cost_microusd": cell_i64(r, 10).unwrap_or(0),
            "required_tools": parse_json_cell(r, 11),
            "isolation_profile": parse_json_cell(r, 12)
        })).collect::<Vec<_>>()
    })
}

pub async fn fetch_scheduler_runs(db: &DbHandle) -> Value {
    let fallback_root = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    fetch_scheduler_runs_with_root(db, &fallback_root).await
}

pub async fn fetch_scheduler_runs_with_root(
    db: &DbHandle,
    workspace_root: &std::path::Path,
) -> Value {
    let task_sql = "SELECT task_id, name, COALESCE(schedule_kind, ''), COALESCE(cron_expression, ''), \
                    enabled, COALESCE(resource_ref, ''), \
                    COALESCE(to_char(last_run AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
                    FROM scheduled_task ORDER BY created_at DESC LIMIT 50";
    let run_sql = "SELECT run_id, task_id, status, attempt, COALESCE(error_kind, ''), \
                   to_char(scheduled_for AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                   COALESCE(to_char(completed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
                   FROM schedule_dispatch_run ORDER BY scheduled_for DESC LIMIT 50";
    let snap_sql = "SELECT id, status, source, observation_kind, \
                    COALESCE(resource_count, 0), COALESCE(link_count, 0), \
                    COALESCE(failure_code, ''), \
                    to_char(started_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                    COALESCE(to_char(completed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
                    FROM inventory_snapshot ORDER BY started_at DESC LIMIT 20";
    let cost_sql = "SELECT run_id, package_id, scope_id, status, observation_count, \
                    COALESCE(failure_reason, ''), \
                    to_char(started_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                    COALESCE(to_char(finished_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
                    FROM cost_governance_analytics_run_receipt ORDER BY started_at DESC LIMIT 20";
    let (tasks_res, runs_res, snaps_res, costs_res, cve_runs, (regular_jobs, inventory_cycles)) = tokio::join!(
        db.query_single_readonly(task_sql),
        db.query_single_readonly(run_sql),
        db.query_single_readonly(snap_sql),
        db.query_single_readonly(cost_sql),
        crate::repos::governance::load_live_cve_sync_history(db, workspace_root),
        super::regular_jobs::fetch_regular_jobs(db),
    );
    let (Ok(tasks), Ok(runs), Ok(snaps), Ok(costs)) = (tasks_res, runs_res, snaps_res, costs_res)
    else {
        if !cve_runs.is_empty() {
            return json!({
                "measurement_status": "measured",
                "source": "live-cve-feed-history",
                "scheduled_tasks": [],
                "dispatch_runs": [],
                "inventory_runs": [],
                "analytics_runs": [],
                "cve_sync_runs": cve_runs
            });
        }
        return db.not_measured(
            "operations",
            "/api/v1/operations/scheduler-runs",
            "postgres_unreachable",
        );
    };

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "scheduled_tasks": tasks.rows.iter().map(|r| json!({
            "task_id": cell_str(r, 0),
            "name": cell_str(r, 1),
            "schedule_kind": cell_str(r, 2),
            "cron_expression": cell_str(r, 3),
            "enabled": cell_str(r, 4) == "t" || cell_str(r, 4) == "true",
            "resource_ref": cell_str(r, 5),
            "last_run": cell_str(r, 6)
        })).collect::<Vec<_>>(),
        "dispatch_runs": runs.rows.iter().map(|r| json!({
            "run_id": cell_str(r, 0),
            "task_id": cell_str(r, 1),
            "status": cell_str(r, 2),
            "attempt": cell_i64(r, 3).unwrap_or(1),
            "error_kind": cell_str(r, 4),
            "scheduled_for": cell_str(r, 5),
            "completed_at": cell_str(r, 6)
        })).collect::<Vec<_>>(),
        "inventory_runs": snaps.rows.iter().map(|r| json!({
            "id": cell_str(r, 0),
            "status": cell_str(r, 1),
            "source": cell_str(r, 2),
            "observation_kind": cell_str(r, 3),
            "resource_count": cell_i64(r, 4).unwrap_or(0),
            "link_count": cell_i64(r, 5).unwrap_or(0),
            "failure_code": cell_str(r, 6),
            "started_at": cell_str(r, 7),
            "completed_at": cell_str(r, 8)
        })).collect::<Vec<_>>(),
        "analytics_runs": costs.rows.iter().map(|r| json!({
            "run_id": cell_str(r, 0),
            "package_id": cell_str(r, 1),
            "scope_id": cell_str(r, 2),
            "status": cell_str(r, 3),
            "observation_count": cell_i64(r, 4).unwrap_or(0),
            "failure_reason": cell_str(r, 5),
            "started_at": cell_str(r, 6),
            "finished_at": cell_str(r, 7)
        })).collect::<Vec<_>>(),
        "cve_sync_runs": cve_runs,
        "regular_jobs": regular_jobs,
        "inventory_cycles": inventory_cycles
    })
}

pub async fn fetch_scheduled_continuations(db: &DbHandle) -> Value {
    let anc_sql = concat!("SELECT anchor_id, task_id, run_id, COALESCE(scope_ref, ''), mode, state, \
                   COALESCE(result_digest, ''), COALESCE(result_summary, ''), \
                   to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                   COALESCE(to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
                   FROM scheduled_conversation_anchor WHERE ", real_anchor_sql!(), " ORDER BY created_at DESC LIMIT 50");
    let Ok(anc) = db.query_single_readonly(anc_sql).await else {
        return db.not_measured(
            "operations",
            "/api/v1/operations/scheduled-continuations",
            "postgres_unreachable",
        );
    };

    let items: Vec<Value> = anc
        .rows
        .iter()
        .map(|r| {
            json!({
                "anchor_id": cell_str(r, 0),
                "task_id": cell_str(r, 1),
                "run_id": cell_str(r, 2),
                "scope_ref": cell_str(r, 3),
                "mode": cell_str(r, 4),
                "state": cell_str(r, 5),
                "result_digest": cell_str(r, 6),
                "result_summary": cell_str(r, 7),
                "created_at": cell_str(r, 8),
                "expires_at": cell_str(r, 9)
            })
        })
        .collect();

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "count": items.len(),
        "items": items
    })
}

pub async fn fetch_provision(db: &DbHandle) -> Value {
    let preflight_sql = "SELECT key, value::text, \
                         to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                         FROM state_kv WHERE key LIKE 'deploy-preflight:%' \
                         ORDER BY updated_at DESC LIMIT 10";
    let ready_sql = "SELECT value::text, \
                     to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                     FROM state_kv WHERE key = 'runtime:startup-readiness:latest' LIMIT 1";
    let lic_sql = "SELECT notice, \
                   to_char(observed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                   FROM licensing_entitlement_state LIMIT 1";
    let snap_sql = "SELECT * FROM ( \
                    SELECT 'ontology-live'::text AS id, 'active'::text AS status, 'ontology_resource'::text AS source, \
                           (SELECT count(*) FROM ontology_resource WHERE object_type = 'Resource') AS resource_count, \
                           (SELECT count(*) FROM ontology_link) AS link_count, \
                           COALESCE((SELECT to_char(max(updated_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') FROM ontology_resource WHERE object_type = 'Resource'), '') AS ts \
                    WHERE (SELECT count(*) FROM ontology_resource WHERE object_type = 'Resource') > 0 \
                    UNION ALL \
                    SELECT id, status, source, COALESCE(resource_count, 0), COALESCE(link_count, 0), \
                           COALESCE(to_char(promoted_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
                    FROM (SELECT id, status, source, resource_count, link_count, promoted_at FROM inventory_snapshot ORDER BY started_at DESC LIMIT 5) hist \
                    ) combined LIMIT 5";
    let scope_sql = "SELECT value::text FROM state_kv WHERE key = 'operator-projection:operations:scope.effective' LIMIT 1";
    let prog_sql = concat!("SELECT run_id, MAX(sequence)::bigint, \
                    (ARRAY_AGG(stage ORDER BY event_id DESC))[1], \
                    (ARRAY_AGG(state ORDER BY event_id DESC))[1], \
                    to_char(MAX(recorded_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                    FROM inventory_progress_event WHERE ", real_progress_sql!(), " GROUP BY run_id ORDER BY MAX(event_id) DESC LIMIT 1");
    let (Ok(pf), Ok(rd), Ok(lic), Ok(snaps), scope_res, prog_res) = tokio::join!(
        db.query_single_readonly(preflight_sql),
        db.query_single_readonly(ready_sql),
        db.query_single_readonly(lic_sql),
        db.query_single_readonly(snap_sql),
        db.query_single_readonly(scope_sql),
        db.query_single_readonly(prog_sql),
    ) else {
        return db.not_measured(
            "operations",
            "/api/v1/operations/provision",
            "postgres_unreachable",
        );
    };

    let effective_scope = part1_parse_json_cell::merge_saved_azure_scope_into_effective(
        db,
        scope_res
            .ok()
            .and_then(|r| r.rows.first().map(|row| parse_json_cell(row, 0)))
            .unwrap_or(Value::Null),
    )
    .await;
    let latest_progress_run = prog_res
        .ok()
        .and_then(|r| {
            r.rows.first().map(|row| {
                json!({
                    "run_id": cell_str(row, 0),
                    "steps": cell_i64(row, 1).unwrap_or(0),
                    "stage": cell_str(row, 2),
                    "state": cell_str(row, 3),
                    "recorded_at": cell_str(row, 4)
                })
            })
        })
        .unwrap_or(Value::Null);

    let preflight: Vec<Value> = pf
        .rows
        .iter()
        .map(|r| {
            json!({
                "key": cell_str(r, 0),
                "payload": parse_json_cell(r, 1),
                "updated_at": cell_str(r, 2)
            })
        })
        .collect();

    let startup_readiness = rd
        .rows
        .first()
        .map(|r| json!({ "payload": parse_json_cell(r, 0), "updated_at": cell_str(r, 1) }))
        .unwrap_or(Value::Null);

    let entitlement = lic
        .rows
        .first()
        .map(|r| json!({ "notice": cell_str(r, 0), "observed_at": cell_str(r, 1) }))
        .unwrap_or(Value::Null);

    let snapshots: Vec<Value> = snaps
        .rows
        .iter()
        .map(|r| {
            json!({
                "id": cell_str(r, 0),
                "status": cell_str(r, 1),
                "source": cell_str(r, 2),
                "resource_count": cell_i64(r, 3).unwrap_or(0),
                "link_count": cell_i64(r, 4).unwrap_or(0),
                "promoted_at": cell_str(r, 5)
            })
        })
        .collect();

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "effective_scope": effective_scope,
        "latest_progress_run": latest_progress_run,
        "preflight": preflight,
        "startup_readiness": startup_readiness,
        "entitlement": entitlement,
        "snapshots": snapshots
    })
}

pub async fn fetch_onboarding(db: &DbHandle) -> Value {
    let onb_sql = concat!("SELECT value::text, \
                   to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                   FROM state_kv WHERE key = 'operator-projection:operations:onboarding' AND ", real_onboarding_sql!(), " LIMIT 1");
    let scope_sql = "SELECT value::text FROM state_kv WHERE key = 'operator-projection:operations:scope.effective' LIMIT 1";
    let stew_sql = "SELECT value::text FROM state_kv WHERE key = 'operator-projection:operations:stewardship.coverage' LIMIT 1";
    let ready_sql = "SELECT value::text, \
                     to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                     FROM state_kv WHERE key = 'runtime:startup-readiness:latest' LIMIT 1";

    let (Ok(onb), Ok(scope), Ok(stew), Ok(ready)) = tokio::join!(
        db.query_single_readonly(onb_sql),
        db.query_single_readonly(scope_sql),
        db.query_single_readonly(stew_sql),
        db.query_single_readonly(ready_sql),
    ) else {
        return db.not_measured(
            "operations",
            "/api/v1/operations/onboarding",
            "postgres_unreachable",
        );
    };

    let onboarding = onb
        .rows
        .first()
        .map(|r| parse_json_cell(r, 0))
        .unwrap_or(Value::Null);
    let updated_at = onb.rows.first().map(|r| cell_str(r, 1)).unwrap_or_default();
    let effective_scope = part1_parse_json_cell::merge_saved_azure_scope_into_effective(
        db,
        scope
            .rows
            .first()
            .map(|r| parse_json_cell(r, 0))
            .unwrap_or(Value::Null),
    )
    .await;
    let stewardship = stew
        .rows
        .first()
        .map(|r| parse_json_cell(r, 0))
        .unwrap_or(Value::Null);
    let readiness = ready
        .rows
        .first()
        .map(|r| {
            let mut m = Map::new();
            m.insert("payload".to_string(), parse_json_cell(r, 0));
            m.insert("updated_at".to_string(), json!(cell_str(r, 1)));
            Value::Object(m)
        })
        .unwrap_or(Value::Null);

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "onboarding": onboarding,
        "updated_at": updated_at,
        "effective_scope": effective_scope,
        "stewardship": stewardship,
        "startup_readiness": readiness
    })
}

#[cfg(test)]
mod operational_alert_tests {
    use super::*;

    #[test]
    fn alert_row_carries_the_stored_title_resource_and_time() {
        let record = json!({
            "alert_id": "a1", "category": "unauthorized_change", "severity": "high",
            "vector": "Unauthorized change on app-1", "observation": "update on scope-1/app/app-1",
            "resource": "scope-1/app/app-1", "resource_ref": "scope-1/app/app-1",
            "source_table": "azure_inventory_observer", "detected_at": "2026-12-24T01:00:00Z"
        });
        let row = operational_alert_item(
            "runtime:operational-alert:a1",
            &record,
            "open",
            "2026-12-24T01:01:00Z",
        );
        assert_eq!(row["title"], "Unauthorized change on app-1");
        assert_eq!(row["resource"], "scope-1/app/app-1");
        assert_eq!(row["source"], "azure_inventory_observer");
        assert_eq!(row["detected_at"], "2026-12-24T01:00:00Z");
        let bare = operational_alert_item("runtime:operational-alert:k9", &json!({}), "open", "");
        assert_eq!(bare["alert_id"], "k9");
        assert_eq!(bare["title"], "");
        assert!(bare["earlier_decision"].is_null());
        // An alert that opened again says who had checked it before.
        let again = json!({ "earlier_decision": { "by": "operator-1", "decision": "acknowledged" } });
        let again = operational_alert_item("runtime:operational-alert:k9", &again, "open", "");
        assert_eq!(again["earlier_decision"]["by"], "operator-1");
    }
}
