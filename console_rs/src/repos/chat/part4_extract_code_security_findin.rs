// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part4_extract_code_security_findin` split from `chat`.

#[allow(unused_imports)]
use super::*;

pub(super) async fn extract_code_security_findings_stage(
    db: &DbHandle,
    prompt: &str,
    keywords: &[String],
    code_sec_art_q: Option<fdai_adapter_postgres::PgQueryResult>,
    code_sec_q: Option<fdai_adapter_postgres::PgQueryResult>,
) -> Vec<ChatCodeSecurityRow> {
    // Stage 3b: Match real code-security scan findings (summary + SARIF artifact enrichment/fallback)
    let prompt_lc = prompt.to_ascii_lowercase();
    let wants_cs = is_code_security_evidence_prompt(prompt);
    let code_security_findings = {
        let mut sarif_by_id: std::collections::BTreeMap<String, ChatCodeSecurityRow> =
            std::collections::BTreeMap::new();
        if let Some(art_res) = code_sec_art_q {
            for row in &art_res.rows {
                let key = cell_str(row, 0);
                let sarif_raw = cell_str(row, 1);
                let updated_at = cell_str(row, 2);
                if sarif_raw.trim().is_empty() {
                    continue;
                }
                let Ok(sarif) = serde_json::from_str::<Value>(&sarif_raw) else {
                    continue;
                };
                let repo_name = key.split(':').nth(2).unwrap_or("repository").to_string();
                let Some(runs) = sarif.get("runs").and_then(Value::as_array) else {
                    continue;
                };
                for run in runs {
                    let Some(results) = run.get("results").and_then(Value::as_array) else {
                        continue;
                    };
                    for res in results {
                        let props = res.get("properties").and_then(Value::as_object);
                        let prop_str = |keys: &[&str]| -> String {
                            if let Some(p) = props {
                                for k in keys {
                                    if let Some(s) = p.get(*k).and_then(Value::as_str) {
                                        let t = s.trim();
                                        if !t.is_empty() {
                                            return t.to_string();
                                        }
                                    }
                                }
                            }
                            String::new()
                        };
                        let prop_arr = |key: &str| -> Vec<String> {
                            props
                                .and_then(|p| p.get(key))
                                .and_then(Value::as_array)
                                .map(|arr| {
                                    arr.iter()
                                        .filter_map(Value::as_str)
                                        .map(|s| s.trim().to_string())
                                        .filter(|s| !s.is_empty())
                                        .collect()
                                })
                                .unwrap_or_default()
                        };
                        let issue_id = prop_str(&["issue_id", "id"]);
                        let rule_id = res
                            .get("ruleId")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .unwrap_or("")
                            .to_string();
                        let file_path = res
                            .pointer("/locations/0/physicalLocation/artifactLocation/uri")
                            .and_then(Value::as_str)
                            .map(|s| {
                                s.trim()
                                    .trim_start_matches("./")
                                    .trim_start_matches('/')
                                    .to_string()
                            })
                            .unwrap_or_default();
                        let line = res
                            .pointer("/locations/0/physicalLocation/region/startLine")
                            .and_then(Value::as_i64);
                        let title = res
                            .pointer("/message/text")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(String::from)
                            .unwrap_or_else(|| prop_str(&["title", "summary", "description"]));
                        let remediation = prop_str(&[
                            "remediation",
                            "recommendation",
                            "fix",
                            "patch_guidance",
                            "severity_rationale",
                        ]);
                        let mut advisory_ids = prop_arr("advisory_ids");
                        for cwe in prop_arr("cwe_ids") {
                            if !advisory_ids.iter().any(|x| x.eq_ignore_ascii_case(&cwe)) {
                                advisory_ids.push(cwe);
                            }
                        }
                        for tok in extract_code_sec_advisory_tokens(&title)
                            .into_iter()
                            .chain(extract_code_sec_advisory_tokens(&remediation))
                            .chain(extract_code_sec_advisory_tokens(&rule_id))
                        {
                            if !advisory_ids.iter().any(|x| x.eq_ignore_ascii_case(&tok)) {
                                advisory_ids.push(tok);
                            }
                        }
                        let dedup_key = if !issue_id.is_empty() {
                            issue_id.clone()
                        } else if let Some(first_adv) = advisory_ids.first() {
                            format!("{first_adv}@{file_path}")
                        } else if !rule_id.is_empty() {
                            format!("{rule_id}@{file_path}")
                        } else {
                            continue;
                        };
                        sarif_by_id
                            .entry(dedup_key)
                            .or_insert_with(|| ChatCodeSecurityRow {
                                repo: repo_name.clone(),
                                issue_id,
                                rule_id,
                                severity: prop_str(&["severity", "level"]),
                                priority: prop_str(&["priority", "priority_tier"]),
                                package_name: prop_str(&[
                                    "package",
                                    "package_name",
                                    "dependency",
                                    "component",
                                ]),
                                package_version: prop_str(&[
                                    "package_version",
                                    "installed_version",
                                    "version",
                                    "current_version",
                                ]),
                                fixed_version: prop_str(&[
                                    "fixed_version",
                                    "patched_version",
                                    "recommended_version",
                                ]),
                                file_path,
                                line,
                                advisory_ids,
                                title,
                                remediation,
                                updated_at: updated_at.clone(),
                            });
                    }
                }
            }
        }

        let score_finding = |row: &ChatCodeSecurityRow| -> i32 {
            let mut score = 0_i32;
            let repo_lc = row.repo.to_ascii_lowercase();
            let issue_lc = row.issue_id.to_ascii_lowercase();
            let rule_lc = row.rule_id.to_ascii_lowercase();
            let title_lc = row.title.to_ascii_lowercase();
            for adv in &row.advisory_ids {
                let adv_lc = adv.to_ascii_lowercase();
                if !adv_lc.is_empty() && prompt_lc.contains(&adv_lc) {
                    score += 150;
                }
            }
            if !issue_lc.is_empty() && prompt_lc.contains(&issue_lc) {
                score += 150;
            }
            if !rule_lc.is_empty() && prompt_lc.contains(&rule_lc) {
                score += 70;
            }
            if !row.package_name.is_empty()
                && prompt_lc.contains(&row.package_name.to_ascii_lowercase())
            {
                score += 50;
            }
            if !row.file_path.is_empty() {
                let fp_lc = row.file_path.to_ascii_lowercase();
                let base_lc = fp_lc.rsplit('/').next().unwrap_or(&fp_lc);
                if prompt_lc.contains(&fp_lc) {
                    score += 45;
                } else if !base_lc.is_empty() && prompt_lc.contains(base_lc) {
                    score += 25;
                }
            }
            if !repo_lc.is_empty() && prompt_lc.contains(&repo_lc) {
                score += 20;
            }
            for kw in keywords {
                let kw_lc = kw.to_ascii_lowercase();
                if kw_lc.len() < 3 {
                    continue;
                }
                if row
                    .advisory_ids
                    .iter()
                    .any(|a| a.to_ascii_lowercase().contains(&kw_lc))
                {
                    score += 35;
                } else if !row.package_name.is_empty()
                    && row.package_name.to_ascii_lowercase().contains(&kw_lc)
                {
                    score += 25;
                } else if title_lc.contains(&kw_lc) || rule_lc.contains(&kw_lc) {
                    score += 10;
                }
            }
            score
        };

        let mut seen_issue_ids: std::collections::BTreeSet<String> =
            std::collections::BTreeSet::new();
        let mut scored: Vec<(i32, ChatCodeSecurityRow)> = Vec::new();
        if let Some(cs_res) = code_sec_q {
            for row in &cs_res.rows {
                let key = cell_str(row, 0);
                let raw_val = cell_str(row, 1);
                let updated_at = cell_str(row, 2);
                let Ok(parsed) = serde_json::from_str::<Value>(&raw_val) else {
                    continue;
                };
                let repo_name = key.split(':').nth(2).unwrap_or("repository").to_string();
                let Some(issues) = parsed.get("issues").and_then(Value::as_array) else {
                    continue;
                };
                for iss in issues {
                    let Some(obj) = iss.as_object() else {
                        continue;
                    };
                    let get_str = |keys: &[&str]| -> String {
                        for k in keys {
                            if let Some(s) = obj.get(*k).and_then(Value::as_str) {
                                let t = s.trim();
                                if !t.is_empty() {
                                    return t.to_string();
                                }
                            }
                        }
                        String::new()
                    };
                    let issue_id = get_str(&["issue_id", "id"]);
                    if !issue_id.is_empty() && !seen_issue_ids.insert(issue_id.to_ascii_lowercase())
                    {
                        continue;
                    }
                    let sarif_opt = if issue_id.is_empty() {
                        None
                    } else {
                        sarif_by_id.get(&issue_id)
                    };
                    let mut rule_id = get_str(&["rule_id", "rule"]);
                    let mut severity = get_str(&["severity", "level"]);
                    let mut priority = get_str(&["priority", "priority_tier"]);
                    let mut package_name =
                        get_str(&["package_name", "package", "dependency", "component"]);
                    let mut package_version = get_str(&[
                        "package_version",
                        "installed_version",
                        "version",
                        "current_version",
                    ]);
                    let mut fixed_version =
                        get_str(&["fixed_version", "patched_version", "recommended_version"]);
                    let mut file_path = {
                        let direct = get_str(&["file_path", "path", "file", "artifact_uri"]);
                        if !direct.is_empty() {
                            direct
                        } else {
                            iss.pointer("/location/path")
                                .or_else(|| iss.pointer("/location/file"))
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .trim()
                                .to_string()
                        }
                    };
                    let mut line = obj
                        .get("line")
                        .or_else(|| obj.get("start_line"))
                        .or_else(|| iss.pointer("/location/line"))
                        .or_else(|| iss.pointer("/location/start_line"))
                        .and_then(Value::as_i64);
                    let mut advisory_ids: Vec<String> = obj
                        .get("advisory_ids")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(Value::as_str)
                                .map(|s| s.trim().to_string())
                                .filter(|s| !s.is_empty())
                                .collect()
                        })
                        .unwrap_or_default();
                    if let Some(cwe_arr) = obj.get("cwe_ids").and_then(Value::as_array) {
                        for cwe in cwe_arr.iter().filter_map(Value::as_str).map(str::trim) {
                            if !cwe.is_empty()
                                && !advisory_ids.iter().any(|x| x.eq_ignore_ascii_case(cwe))
                            {
                                advisory_ids.push(cwe.to_string());
                            }
                        }
                    }
                    let mut title = get_str(&["title", "summary", "message", "description"]);
                    let mut remediation =
                        get_str(&["remediation", "recommendation", "fix", "patch_guidance"]);

                    if let Some(s) = sarif_opt {
                        if rule_id.is_empty() {
                            rule_id = s.rule_id.clone();
                        }
                        if severity.is_empty() {
                            severity = s.severity.clone();
                        }
                        if priority.is_empty() {
                            priority = s.priority.clone();
                        }
                        if package_name.is_empty() {
                            package_name = s.package_name.clone();
                        }
                        if package_version.is_empty() {
                            package_version = s.package_version.clone();
                        }
                        if fixed_version.is_empty() {
                            fixed_version = s.fixed_version.clone();
                        }
                        if file_path.is_empty() {
                            file_path = s.file_path.clone();
                        }
                        if line.is_none() {
                            line = s.line;
                        }
                        if title.is_empty() {
                            title = s.title.clone();
                        }
                        if remediation.is_empty() {
                            remediation = s.remediation.clone();
                        }
                        for adv in &s.advisory_ids {
                            if !advisory_ids.iter().any(|x| x.eq_ignore_ascii_case(adv)) {
                                advisory_ids.push(adv.clone());
                            }
                        }
                    }
                    for tok in extract_code_sec_advisory_tokens(&title)
                        .into_iter()
                        .chain(extract_code_sec_advisory_tokens(&remediation))
                    {
                        if !advisory_ids.iter().any(|x| x.eq_ignore_ascii_case(&tok)) {
                            advisory_ids.push(tok);
                        }
                    }

                    let candidate = ChatCodeSecurityRow {
                        repo: repo_name.clone(),
                        issue_id,
                        rule_id,
                        severity,
                        priority,
                        package_name,
                        package_version,
                        fixed_version,
                        file_path,
                        line,
                        advisory_ids,
                        title,
                        remediation,
                        updated_at: updated_at.clone(),
                    };
                    let mut score = score_finding(&candidate);
                    if score > 0 || wants_cs {
                        if matches!(
                            candidate.severity.to_ascii_lowercase().as_str(),
                            "critical" | "p0"
                        ) {
                            score += 5;
                        } else if matches!(
                            candidate.severity.to_ascii_lowercase().as_str(),
                            "high" | "p1"
                        ) {
                            score += 3;
                        }
                        scored.push((score, candidate));
                    }
                }
            }
        }

        // Also include latest Pure-Rust `code_security_scan_run` issues (`fdai-code-analyzer` / `fdai-sca`)
        // so AI Chat answers reflect live local Deep SAST & Reachable SCA findings alongside legacy state_kv.
        if wants_cs {
            for (repo_name, updated_at, items) in crate::repos::code_security_enterprise::newest_run_issues(db).await {
                for iss in &items {
                    let Some(obj) = iss.as_object() else {
                        continue;
                    };
                    let get_s = |keys: &[&str]| -> String {
                        for k in keys {
                            if let Some(s) = obj.get(*k).and_then(Value::as_str) {
                                let t = s.trim();
                                if !t.is_empty() {
                                    return t.to_string();
                                }
                            }
                        }
                        String::new()
                    };
                    let issue_id = get_s(&["issue_id", "id"]);
                    if !issue_id.is_empty()
                        && !seen_issue_ids.insert(issue_id.to_ascii_lowercase())
                    {
                        continue;
                    }
                    let mut advisory_ids: Vec<String> = obj
                        .get("advisory_ids")
                        .and_then(Value::as_array)
                        .map(|a| {
                            a.iter()
                                .filter_map(Value::as_str)
                                .map(|s| s.trim().to_string())
                                .filter(|s| !s.is_empty())
                                .collect()
                        })
                        .unwrap_or_default();
                    let rule_id = get_s(&["rule_id", "rule"]);
                    if (rule_id.starts_with("CVE-")
                        || rule_id.starts_with("GHSA-")
                        || rule_id.starts_with("RUSTSEC-"))
                        && !advisory_ids
                            .iter()
                            .any(|x| x.eq_ignore_ascii_case(&rule_id))
                    {
                        advisory_ids.insert(0, rule_id.clone());
                    }
                    let code_reach = get_s(&["code_reachability"]);
                    let mut title = get_s(&["title", "summary"]);
                    if !code_reach.is_empty() && !title.contains(&code_reach) {
                        title = format!("{title} [{code_reach}]");
                    }
                    let fixed_version = get_s(&["fixed_version", "patched_version"]);
                    let remediation = if !fixed_version.is_empty() {
                        format!(
                            "권장 패치 버전 {fixed_version} 이상으로 업그레이드 후 재스캔 검증"
                        )
                    } else {
                        get_s(&["priority_rationale"])
                    };
                    // All images share one repository, so the image is what tells them apart.
                    let image = get_s(&["image_target"]);
                    let candidate = ChatCodeSecurityRow {
                        repo: if image.is_empty() { repo_name.clone() } else { crate::repos::code_security_enterprise::target_name(&image) },
                        issue_id,
                        rule_id,
                        severity: get_s(&["severity"]),
                        priority: get_s(&["priority"]),
                        package_name: get_s(&["package_name", "package"]),
                        package_version: get_s(&["installed_version", "package_version"]),
                        fixed_version,
                        file_path: get_s(&["file_path", "path"]),
                        line: obj.get("start_line").and_then(Value::as_i64),
                        advisory_ids,
                        title,
                        remediation,
                        updated_at: updated_at.clone(),
                    };
                    let mut score = score_finding(&candidate);
                    if code_reach == "reachable" {
                        score += 12;
                    }
                    if matches!(
                        candidate.severity.to_ascii_lowercase().as_str(),
                        "critical" | "p0"
                    ) {
                        score += 5;
                    } else if matches!(
                        candidate.severity.to_ascii_lowercase().as_str(),
                        "high" | "p1"
                    ) {
                        score += 3;
                    }
                    scored.push((score.max(1), candidate));
                }
            }
        }

        // SARIF artifact fallback for issues missing from summary state_kv rows
        for sarif_row in sarif_by_id.into_values() {
            if !sarif_row.issue_id.is_empty()
                && !seen_issue_ids.insert(sarif_row.issue_id.to_ascii_lowercase())
            {
                continue;
            }
            let mut score = score_finding(&sarif_row);
            if score > 0 || wants_cs {
                if matches!(
                    sarif_row.severity.to_ascii_lowercase().as_str(),
                    "critical" | "p0"
                ) {
                    score += 5;
                } else if matches!(
                    sarif_row.severity.to_ascii_lowercase().as_str(),
                    "high" | "p1"
                ) {
                    score += 3;
                }
                scored.push((score, sarif_row));
            }
        }
        if wants_cs {
            let (hot_rep, _) =
                crate::repos::code_security_enterprise::evaluate_live_hot_ontology_security_cached(
                    db,
                )
                .await;
            for ap in hot_rep.attack_paths.iter().take(3) {
                let top_rem = hot_rep
                    .counterfactual_remediations
                    .first()
                    .map(|r| r.summary.clone())
                    .unwrap_or_default();
                scored.push((
                    if ap.escalated_to_toxic_p0 { 50 } else { 30 },
                    ChatCodeSecurityRow {
                        repo: String::from("ontology-attack-path"),
                        issue_id: ap.path_id.clone(),
                        rule_id: ap.rule_id.clone(),
                        severity: ap.escalated_severity.clone(),
                        priority: String::from(if ap.escalated_to_toxic_p0 { "P0" } else { "P1" }),
                        package_name: ap.crown_jewel_target.clone(),
                        package_version: format!(
                            "hops={} brier={:.4}",
                            ap.hop_count, hot_rep.calibration.rolling_brier_ema
                        ),
                        fixed_version: String::new(),
                        file_path: ap.node_chain.join(" -> "),
                        line: None,
                        advisory_ids: vec![ap.finding_id.clone()],
                        title: format!(
                            "[HOT×Causal AttackPath] {} -> {} (exposure={:.2}, anchor={})",
                            ap.finding_id,
                            ap.crown_jewel_target,
                            ap.effective_exposure_score,
                            ap.anchor_quality
                        ),
                        remediation: top_rem,
                        updated_at: hot_rep.calibration.bitemporal_as_of_iso.clone(),
                    },
                ));
            }
        }
        scored.sort_by(|a, b| b.0.cmp(&a.0));
        scored
            .into_iter()
            .take(8)
            .map(|(_, r)| r)
            .collect::<Vec<_>>()
    };

    code_security_findings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn the_same_vulnerability_in_two_images_is_found_in_both() {
        let graph = crate::repos::test_graph::TestGraph::create("chat_image_runs", &[], &[]).await;
        // Both images were checked before images had an identity of their own, the first one twice.
        graph
            .run(
                "CREATE TABLE code_security_scan_run (run_id text, repo_id text, coverage_receipt jsonb, issues_json jsonb, started_at timestamptz); \
                 INSERT INTO code_security_scan_run SELECT 'r' || n, 'container-image', \
                   jsonb_build_object('image_target', 'registry://reg.example/' || image), \
                   jsonb_build_array(jsonb_build_object('issue_id', 'CS-SCA-1', 'image_target', 'registry://reg.example/' || image, \
                     'severity', 'high', 'package_name', 'openssl', 'advisory_ids', jsonb_build_array(cve))), NOW() - n * INTERVAL '1 hour' \
                 FROM (VALUES (1, 'a:1', 'CVE-2026-1'), (2, 'b:1', 'CVE-2026-1'), (3, 'a:1', 'CVE-2026-9')) v(n, image, cve)",
            )
            .await;
        let found = extract_code_security_findings_stage(&graph.db, "코드 보안 취약점 CVE-2026-1 CVE-2026-9 openssl", &[], None, None).await;
        graph.remove().await;
        let mut images: Vec<(&str, &str)> = found.iter().filter(|r| r.package_name == "openssl").map(|r| (r.repo.as_str(), r.advisory_ids[0].as_str())).collect();
        images.sort_unstable();
        assert_eq!(images, [("reg.example/a:1", "CVE-2026-1"), ("reg.example/b:1", "CVE-2026-1")]);
    }
}
