//! SRP submodule `part2_run_deterministic_scan` split from `code_security_enterprise`.

#[allow(unused_imports)]
use super::*;

/// Executes a real, read-only deterministic scan against a registered repository's local path
/// (or repo_root if `repo_id == "fdai"`), running Trivy (if installed) + Pure-Rust deterministic
/// manifest/SBOM/secret/IaC scanner, computing commit-to-commit diff and honest coverage receipt,
/// joining live `ontology_resource` workloads, and persisting everything to PostgreSQL.
pub async fn run_deterministic_scan(
    db: &DbHandle,
    repo_root: &Path,
    req: &TriggerScanRequest,
) -> Result<Value, String> {
    let repo_id = req.repo_id.trim();
    if !is_safe_identifier(repo_id) {
        return Err(String::from("invalid_repo_id"));
    }
    let git_ref = req
        .git_ref
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("HEAD");
    if !is_safe_git_ref(git_ref) {
        return Err(String::from("invalid_git_ref"));
    }
    let _scan_permit = code_scan_semaphore()
        .try_acquire()
        .map_err(|_| String::from("scan_capacity_busy"))?;
    let started = Instant::now();
    let trigger_kind = req
        .trigger_kind
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| {
            matches!(
                s.as_str(),
                "manual" | "schedule" | "pr" | "push" | "rescan_verify"
            )
        })
        .unwrap_or_else(|| String::from("manual"));
    let actor = req
        .actor_oid
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("operator");

    // Look up registered repository local_path.
    let lookup_sql = format!(
        "SELECT local_path, default_branch FROM code_security_repository WHERE repo_id = {} LIMIT 1",
        pg_quote_literal(repo_id)
    );
    let mut local_path = String::new();
    let mut is_registered = false;
    if let Ok(res) = db.query_single_readonly(&lookup_sql).await {
        if let Some(r) = res.rows.first() {
            is_registered = true;
            local_path = cell_str(r, 0);
        }
    }

    if local_path.is_empty() && repo_id.eq_ignore_ascii_case("fdai") {
        local_path = repo_root.to_string_lossy().to_string();
    }
    if !is_registered {
        let reg_req = RegisterRepoRequest {
            repo_id: repo_id.to_string(),
            display_name: Some(repo_id.to_string()),
            scm_provider: Some(if local_path.is_empty() {
                String::from("github")
            } else {
                String::from("local")
            }),
            remote_url: None,
            local_path: Some(local_path.clone()),
            default_branch: Some(String::from("main")),
            exposure_tier: Some(String::from("internal")),
            codeowners: None,
            schedule_cron: None,
        };
        let _ = register_repository(db, &reg_req).await;
    }

    let scan_dir = if local_path.is_empty() {
        return Err(String::from(
            "repository_local_path_not_configured: 로컬 경로가 등록된 저장소만 결정론적 스캔을 실행할 수 있습니다.",
        ));
    } else {
        let safe_path = sanitize_local_repo_path(&local_path)?;
        let p = PathBuf::from(&safe_path);
        if !p.is_dir() {
            return Err(format!("repository_path_not_found:{safe_path}"));
        }
        p
    };

    // 1. Read-only exact git revision resolution.
    let commit_sha = resolve_git_commit_sha(&scan_dir, git_ref).await;
    let run_id = format!(
        "scan-{}-{}",
        repo_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .take(24)
            .collect::<String>(),
        now_epoch_ms()
    );
    let prepared_digest = deterministic_hex_digest(&[repo_id, &commit_sha, git_ref, &local_path]);

    // 2. Fetch previous run fingerprints for commit-to-commit diff.
    let prev_fps = fetch_latest_run_fingerprints(db, repo_id).await;
    let (_, policy_val) = fetch_policy(db).await;
    let forbidden_licenses: Vec<String> = policy_val
        .get("forbidden_licenses")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_else(|| vec!["AGPL-3.0".into(), "GPL-3.0".into(), "SSPL-1.0".into()]);
    let workloads = fetch_live_ontology_workloads(db).await;

    // 3. Execute real installed deterministic lanes (bounded & read-only).
    let mut lane_statuses: Vec<ScannerLaneStatus> = Vec::new();
    let mut rule_findings: Vec<RuleFinding> = Vec::new();
    let mut raw_issues: Vec<Value> = Vec::new();
    let mut sbom_rows: Vec<Value> = Vec::new();
    let mut secrets_count: usize = 0;

    // 3a. Pure-Rust Deterministic Engine (SAST + Secrets + IaC/CI + Manifest SBOM).
    let (rust_findings, rust_sbom, rust_secrets, files_scanned, files_limit_reached) =
        run_pure_rust_deterministic_lane(&scan_dir, repo_id, &commit_sha, &forbidden_licenses);
    secrets_count += rust_secrets;
    let rust_sast_cnt = rust_findings
        .iter()
        .filter(|f| f.category == "sast")
        .count();
    let rust_sec_cnt = rust_findings
        .iter()
        .filter(|f| f.category == "secret")
        .count();
    let rust_iac_cnt = rust_findings.iter().filter(|f| f.category == "iac").count();
    lane_statuses.push(ScannerLaneStatus {
        scanner_id: String::from("fdai-rust-sast"),
        installed: true,
        succeeded: true,
        findings_count: rust_sast_cnt,
        reason_code: None,
    });
    lane_statuses.push(ScannerLaneStatus {
        scanner_id: String::from("fdai-rust-secrets"),
        installed: true,
        succeeded: true,
        findings_count: rust_sec_cnt,
        reason_code: None,
    });
    lane_statuses.push(ScannerLaneStatus {
        scanner_id: String::from("fdai-rust-iac"),
        installed: true,
        succeeded: true,
        findings_count: rust_iac_cnt,
        reason_code: None,
    });
    rule_findings.extend(rust_findings);
    sbom_rows.extend(rust_sbom);

    // 3b. Unified FDAI Code Analyzer (Deep Semantic IFDS/WCOJ/SMT SAST + Pure-Rust Reachable SCA + CycloneDX SBOM).
    // Replaces external Python Semgrep AND local Trivy FS with a single zero-CVE Pure-Rust binary.
    let mut sca_findings: Vec<RuleFinding> = Vec::new();
    let mut analyzer_coverage_limits: Vec<Value> = Vec::new();
    let analyzer_bin = resolve_fdai_code_analyzer_binary(repo_root).map(|(p, _)| p);
    if let Some(bin_path) = analyzer_bin {
        match run_fdai_code_analyzer_lane(
            &bin_path,
            repo_root,
            &scan_dir,
            repo_id,
            &commit_sha,
            &forbidden_licenses,
        )
        .await
        {
            Ok((deep_findings, deep_sca, sca_sbom, osv_loaded, cov_limits)) => {
                analyzer_coverage_limits = cov_limits;
                lane_statuses.push(ScannerLaneStatus {
                    scanner_id: String::from("fdai-code-analyzer"),
                    installed: true,
                    succeeded: true,
                    findings_count: deep_findings.len(),
                    reason_code: None,
                });
                lane_statuses.push(ScannerLaneStatus {
                    scanner_id: String::from("fdai-sca"),
                    installed: true,
                    succeeded: osv_loaded,
                    findings_count: deep_sca.len(),
                    reason_code: if osv_loaded {
                        None
                    } else {
                        Some(String::from("osv_db_missing"))
                    },
                });
                rule_findings.extend(deep_findings);
                sca_findings.extend(deep_sca);
                // Prepend 6-ecosystem SBOM (with licenses & VEX) before Cargo-only fallback rows.
                if !sca_sbom.is_empty() {
                    let mut merged_sbom = sca_sbom;
                    merged_sbom.extend(sbom_rows);
                    sbom_rows = merged_sbom;
                }
            }
            Err(reason) => {
                lane_statuses.push(ScannerLaneStatus {
                    scanner_id: String::from("fdai-code-analyzer"),
                    installed: true,
                    succeeded: false,
                    findings_count: 0,
                    reason_code: Some(reason.clone()),
                });
                lane_statuses.push(ScannerLaneStatus {
                    scanner_id: String::from("fdai-sca"),
                    installed: true,
                    succeeded: false,
                    findings_count: 0,
                    reason_code: Some(reason),
                });
            }
        }
    } else {
        lane_statuses.push(ScannerLaneStatus {
            scanner_id: String::from("fdai-code-analyzer"),
            installed: false,
            succeeded: false,
            findings_count: 0,
            reason_code: Some(String::from("not_installed")),
        });
        lane_statuses.push(ScannerLaneStatus {
            scanner_id: String::from("fdai-sca"),
            installed: false,
            succeeded: false,
            findings_count: 0,
            reason_code: Some(String::from("not_installed")),
        });
    }

    // Corroborate multi-producer findings (Pure-Rust SAST/Secrets/IaC + Deep Semantic IFDS)
    // BEFORE appending SCA advisories so SAST/IaC/Secret findings are never crowded out.
    let mut truncated_findings_count: usize = 0;
    let corroborated_rules = merge_and_corroborate_findings(rule_findings);
    if corroborated_rules.len() > 150 {
        truncated_findings_count += corroborated_rules.len() - 150;
    }
    for rf in corroborated_rules.into_iter().take(150) {
        raw_issues.push(rf.to_json("live-scan"));
    }

    let corroborated_sca = merge_and_corroborate_findings(sca_findings);
    if corroborated_sca.len() > 200 {
        truncated_findings_count += corroborated_sca.len() - 200;
    }
    for sf in corroborated_sca.into_iter().take(200) {
        raw_issues.push(sf.to_json("live-scan"));
    }

    // 3c. Optional external Trivy binary ONLY when explicitly opted-in (`FDAI_ENABLE_EXTERNAL_TRIVY=1`,
    //     e.g. for container OS image checks). Default local scans stay 100% Pure-Rust 0-CVE via `fdai-sca`.
    let external_trivy_enabled = std::env::var("FDAI_ENABLE_EXTERNAL_TRIVY")
        .is_ok_and(|v| matches!(v.trim(), "1" | "true" | "TRUE" | "yes"));
    if external_trivy_enabled {
        if let Some(trivy_bin) = find_binary("trivy", &["/usr/local/bin/trivy", "/usr/bin/trivy"]) {
            match run_trivy_fs_lane(
                &trivy_bin,
                &scan_dir,
                repo_id,
                &commit_sha,
                &forbidden_licenses,
            )
            .await
            {
                Ok((t_issues, t_sbom, t_secrets)) => {
                    secrets_count += t_secrets;
                    let t_len = t_issues.len();
                    if t_len > 200 {
                        truncated_findings_count += t_len - 200;
                    }
                    lane_statuses.push(ScannerLaneStatus {
                        scanner_id: String::from("trivy"),
                        installed: true,
                        succeeded: true,
                        findings_count: t_len,
                        reason_code: None,
                    });
                    raw_issues.extend(t_issues.into_iter().take(200));
                    sbom_rows.extend(t_sbom);
                }
                Err(reason) => {
                    lane_statuses.push(ScannerLaneStatus {
                        scanner_id: String::from("trivy"),
                        installed: true,
                        succeeded: false,
                        findings_count: 0,
                        reason_code: Some(reason),
                    });
                }
            }
        } else {
            lane_statuses.push(ScannerLaneStatus {
                scanner_id: String::from("trivy"),
                installed: false,
                succeeded: false,
                findings_count: 0,
                reason_code: Some(String::from("not_installed")),
            });
        }
    }

    // 4. Deduplicate & corroborate across JSON producers (e.g., fdai-rust-secrets + Trivy),
    //    join Code-to-Cloud reachability & compute 5-axis priority.
    let mut seen_fp: BTreeSet<String> = BTreeSet::new();
    let mut loc_class_idx: BTreeMap<String, usize> = BTreeMap::new();
    let mut curr_fps: Vec<String> = Vec::new();
    let mut deduped_issues: Vec<Value> = Vec::new();
    let reach_repo = evaluate_code_to_cloud_reachability(repo_id, None, &workloads);

    for mut item in raw_issues {
        if deduped_issues.len() >= MAX_SCAN_ISSUES {
            truncated_findings_count += 1;
            continue;
        }
        let fp = item
            .get("fingerprint")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if fp.is_empty() || !seen_fp.insert(fp.clone()) {
            continue;
        }
        let fpath = item
            .get("file_path")
            .and_then(Value::as_str)
            .unwrap_or("")
            .replace('\\', "/");
        let sline = item.get("start_line").and_then(Value::as_i64).unwrap_or(0);
        let wclass = canonical_weakness_class(
            item.get("weakness_class")
                .and_then(Value::as_str)
                .unwrap_or(""),
        );
        let rule_id = item
            .get("rule_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let loc_key = if !fpath.is_empty() && sline > 0 && !wclass.is_empty() {
            if wclass == "vulnerable_dependency" {
                let adv = item
                    .get("advisory_ids")
                    .and_then(Value::as_array)
                    .and_then(|a| a.first())
                    .and_then(Value::as_str)
                    .unwrap_or(&rule_id)
                    .to_ascii_lowercase();
                let pkg_k = item
                    .get("package_name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                Some(format!("{fpath}|{sline}|{wclass}|{adv}|{pkg_k}"))
            } else {
                Some(format!("{fpath}|{sline}|{wclass}"))
            }
        } else {
            None
        };
        if let Some(ref lk) = loc_key {
            if let Some(&existing_i) = loc_class_idx.get(lk) {
                if let Some(Value::Object(ref mut ex_map)) = deduped_issues.get_mut(existing_i) {
                    let new_prods: Vec<String> = item
                        .get("producers")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(Value::as_str)
                                .map(ToOwned::to_owned)
                                .collect()
                        })
                        .unwrap_or_default();
                    let mut merged_prods: Vec<String> = ex_map
                        .get("producers")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(Value::as_str)
                                .map(ToOwned::to_owned)
                                .collect()
                        })
                        .unwrap_or_default();
                    for p in new_prods {
                        if !merged_prods.iter().any(|ep| ep.eq_ignore_ascii_case(&p)) {
                            merged_prods.push(p);
                        }
                    }
                    let promoted_corroborated = merged_prods.len() >= 2
                        && ex_map.get("confidence").and_then(Value::as_str) == Some("reported");
                    if promoted_corroborated {
                        ex_map.insert("confidence".to_string(), json!("corroborated"));
                    }
                    ex_map.insert("producers".to_string(), json!(merged_prods));
                    if promoted_corroborated {
                        recompute_corroborated_priority(ex_map, &reach_repo);
                    }
                }
                continue;
            }
        }
        curr_fps.push(fp);
        let pkg = item.get("package_name").and_then(Value::as_str);
        let reach = if pkg.is_some() {
            evaluate_code_to_cloud_reachability(repo_id, pkg, &workloads)
        } else {
            reach_repo.clone()
        };
        let sev = item
            .get("severity")
            .and_then(Value::as_str)
            .unwrap_or("medium");
        let conf = item
            .get("confidence")
            .and_then(Value::as_str)
            .unwrap_or("reported");
        let kev = item
            .get("known_exploited")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let epss = item.get("epss_score").and_then(Value::as_f64);
        let prio = compute_enterprise_priority(sev, conf, kev, epss, &reach);
        let code_reach = item
            .get("code_reachability")
            .and_then(Value::as_str)
            .unwrap_or("");
        let (adj_priority, adj_score, adj_rationale, adj_due_days) =
            apply_code_reachability_priority(&prio, code_reach);
        if let Value::Object(ref mut map) = item {
            map.insert("priority".to_string(), json!(adj_priority));
            map.insert("sla_due_days".to_string(), json!(adj_due_days));
            map.insert("risk_score_100".to_string(), json!(adj_score));
            map.insert("priority_rationale".to_string(), json!(adj_rationale));
            map.insert(
                "reachability".to_string(),
                json!({
                    "deployed": reach.deployed,
                    "internet_exposed": reach.internet_exposed,
                    "waf_mitigated": reach.waf_mitigated,
                    "matched_workloads": reach.matched_workloads,
                    "exposure_label": reach.exposure_label,
                    "unless_guards": reach.unless_guards
                }),
            );
        }
        if let Some(lk) = loc_key {
            loc_class_idx.insert(lk, deduped_issues.len());
        }
        deduped_issues.push(item);
    }

    // Deduplicate SBOM components by purl.
    let mut seen_purl: BTreeSet<String> = BTreeSet::new();
    let mut deduped_sbom: Vec<Value> = Vec::new();
    for mut comp in sbom_rows {
        if deduped_sbom.len() >= MAX_SBOM_COMPONENTS {
            break;
        }
        let purl = comp
            .get("purl")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if purl.is_empty() || !seen_purl.insert(purl) {
            continue;
        }
        if let Value::Object(ref mut map) = comp {
            map.insert(
                "deployed_workloads".to_string(),
                json!(reach_repo.matched_workloads),
            );
        }
        deduped_sbom.push(comp);
    }

    let diff_cov = compute_scan_diff_and_coverage(&prev_fps, &curr_fps, &lane_statuses);
    let duration_ms = started.elapsed().as_millis() as i64;
    let has_critical_analyzer_limit = analyzer_coverage_limits.iter().any(|cl| {
        let code = cl.get("code").and_then(Value::as_str).unwrap_or("");
        code.contains("corrupted")
            || code.starts_with("budget.")
            || code.contains("osv_db_load_failed")
    });
    let effective_coverage_complete = diff_cov.coverage_complete
        && !files_limit_reached
        && truncated_findings_count == 0
        && !has_critical_analyzer_limit;
    let status = if effective_coverage_complete {
        "completed"
    } else {
        "partial"
    };

    let osv_freshness = read_osv_db_freshness();
    let coverage_receipt = json!({
        "coverage_complete": effective_coverage_complete,
        "missing_scanners": diff_cov.missing_scanners,
        "failed_scanners": diff_cov.failed_scanners,
        "files_scanned": files_scanned,
        "files_limit_reached": files_limit_reached,
        "truncated_findings_count": truncated_findings_count,
        "analyzer_coverage_limits": analyzer_coverage_limits,
        "osv_db": osv_freshness,
        "lanes": lane_statuses.iter().map(|l| json!({
            "scanner_id": l.scanner_id,
            "installed": l.installed,
            "succeeded": l.succeeded,
            "findings_count": l.findings_count,
            "reason_code": l.reason_code
        })).collect::<Vec<Value>>()
    });
    let diff_summary = json!({
        "new_count": diff_cov.new_count,
        "fixed_count": diff_cov.fixed_count,
        "persisting_count": diff_cov.persisting_count,
        "previous_count": prev_fps.len(),
        "current_count": curr_fps.len()
    });

    // 5. Persist scan run, SBOM rows, and repository metadata to PostgreSQL.
    let insert_run_sql = format!(
        "INSERT INTO code_security_scan_run \
         (run_id, repo_id, commit_sha, git_ref, trigger_kind, status, prepared_digest, \
          coverage_complete, coverage_receipt, diff_summary, issues_count, sbom_count, \
          secrets_count, issues_json, duration_ms, actor_oid, started_at, completed_at) \
         VALUES ({}, {}, {}, {}, {}, {}, {}, {}, {}::jsonb, {}::jsonb, {}, {}, {}, {}::jsonb, {}, {}, NOW(), NOW());",
        pg_quote_literal(&run_id),
        pg_quote_literal(repo_id),
        pg_quote_literal(&commit_sha),
        pg_quote_literal(git_ref),
        pg_quote_literal(&trigger_kind),
        pg_quote_literal(status),
        pg_quote_literal(&prepared_digest),
        if effective_coverage_complete { "TRUE" } else { "FALSE" },
        pg_quote_literal(&coverage_receipt.to_string()),
        pg_quote_literal(&diff_summary.to_string()),
        deduped_issues.len(),
        deduped_sbom.len(),
        secrets_count,
        pg_quote_literal(&Value::Array(deduped_issues.clone()).to_string()),
        duration_ms,
        pg_quote_literal(actor),
    );
    db.execute_code_security_dml(&insert_run_sql).await?;

    let upd_repo_sql = format!(
        "UPDATE code_security_repository \
         SET last_scan_run_id = {}, last_commit_sha = {}, last_scanned_at = NOW(), updated_at = NOW() \
         WHERE repo_id = {};",
        pg_quote_literal(&run_id),
        pg_quote_literal(&commit_sha),
        pg_quote_literal(repo_id),
    );
    let _ = db.execute_code_security_dml(&upd_repo_sql).await;

    // Replace latest SBOM components atomically inside a transaction.
    let mut sbom_persisted = true;
    if !deduped_sbom.is_empty() {
        let mut batch_sql = format!(
            "BEGIN; DELETE FROM code_security_sbom_component WHERE repo_id = {}; ",
            pg_quote_literal(repo_id)
        );
        batch_sql.push_str(
            "INSERT INTO code_security_sbom_component \
             (run_id, repo_id, purl, name, version, ecosystem, license_spdx, license_forbidden, \
              direct, vex_status, vulnerability_ids, deployed_workloads) VALUES ",
        );
        for (idx, comp) in deduped_sbom.iter().enumerate() {
            if idx > 0 {
                batch_sql.push(',');
            }
            let purl = comp.get("purl").and_then(Value::as_str).unwrap_or("");
            let name = comp.get("name").and_then(Value::as_str).unwrap_or("");
            let ver = comp.get("version").and_then(Value::as_str).unwrap_or("");
            let eco = comp.get("ecosystem").and_then(Value::as_str).unwrap_or("");
            let lic = comp
                .get("license_spdx")
                .and_then(Value::as_str)
                .unwrap_or("UNKNOWN");
            let lic_forb = comp
                .get("license_forbidden")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let direct = comp.get("direct").and_then(Value::as_bool).unwrap_or(true);
            let vex = comp
                .get("vex_status")
                .and_then(Value::as_str)
                .unwrap_or("under_investigation");
            let vulns = dedupe_json_string_array(
                comp.get("vulnerability_ids")
                    .cloned()
                    .unwrap_or_else(|| json!([])),
            );
            let dw = dedupe_json_string_array(
                comp.get("deployed_workloads")
                    .cloned()
                    .unwrap_or_else(|| json!([])),
            );
            batch_sql.push_str(&format!(
                "({}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}::jsonb, {}::jsonb)",
                pg_quote_literal(&run_id),
                pg_quote_literal(repo_id),
                pg_quote_literal(purl),
                pg_quote_literal(name),
                pg_quote_literal(ver),
                pg_quote_literal(eco),
                pg_quote_literal(lic),
                if lic_forb { "TRUE" } else { "FALSE" },
                if direct { "TRUE" } else { "FALSE" },
                pg_quote_literal(vex),
                pg_quote_literal(&vulns.to_string()),
                pg_quote_literal(&dw.to_string()),
            ));
        }
        batch_sql.push_str("; COMMIT;");
        if db.execute_code_security_dml(&batch_sql).await.is_err() {
            sbom_persisted = false;
        }
    }

    // 6. Auto-promote any `fix_claimed` adjudications that disappeared in this independent rescan.
    let curr_issue_ids: BTreeSet<String> = deduped_issues
        .iter()
        .filter_map(|it| {
            it.get("issue_id")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
        })
        .collect();
    let promoted_verified_count =
        promote_rescan_verified_claims(db, repo_id, &run_id, &curr_issue_ids).await;
    let settled_hot_tickets_count =
        if trigger_kind == "rescan_verify" || promoted_verified_count > 0 {
            auto_settle_open_hot_tickets_after_rescan(
                db,
                repo_id,
                &run_id,
                deduped_issues.len(),
                promoted_verified_count,
            )
            .await
        } else {
            0
        };

    Ok(json!({
        "run_id": run_id,
        "repo_id": repo_id,
        "commit_sha": commit_sha,
        "git_ref": git_ref,
        "trigger_kind": trigger_kind,
        "status": status,
        "prepared_digest": prepared_digest,
        "coverage_complete": diff_cov.coverage_complete,
        "coverage_receipt": coverage_receipt,
        "diff_summary": diff_summary,
        "issues_count": deduped_issues.len(),
        "sbom_count": deduped_sbom.len(),
        "sbom_persisted": sbom_persisted,
        "promoted_verified_fixed_count": promoted_verified_count,
        "settled_hot_tickets_count": settled_hot_tickets_count,
        "secrets_count": secrets_count,
        "duration_ms": duration_ms,
        "reachability": {
            "deployed": reach_repo.deployed,
            "internet_exposed": reach_repo.internet_exposed,
            "waf_mitigated": reach_repo.waf_mitigated,
            "matched_workloads": reach_repo.matched_workloads,
            "exposure_label": reach_repo.exposure_label,
            "unless_guards": reach_repo.unless_guards
        }
    }))
}

pub(super) async fn promote_rescan_verified_claims(
    db: &DbHandle,
    repo_id: &str,
    run_id: &str,
    curr_issue_ids: &BTreeSet<String>,
) -> usize {
    let sql = format!(
        "SELECT DISTINCT ON (issue_id) issue_id, decision \
         FROM code_security_adjudication \
         WHERE repo_id = {} ORDER BY issue_id, created_at DESC LIMIT 200",
        pg_quote_literal(repo_id)
    );
    let Ok(res) = db.query_single_readonly(&sql).await else {
        return 0;
    };
    let mut promoted = 0_usize;
    for r in &res.rows {
        let iid = cell_str(r, 0);
        let dec = cell_str(r, 1);
        if dec == "fix_claimed" && !iid.is_empty() && !curr_issue_ids.contains(&iid) {
            let adj_id = format!(
                "adj-verify-{}-{}",
                short_digest_id(&deterministic_hex_digest(&[run_id, &iid])),
                now_epoch_ms()
            );
            let digest = deterministic_hex_digest(&[&adj_id, &iid, "verified_fixed", run_id]);
            let rationale = format!("Independent rescan {run_id} confirmed issue absent");
            let ins_sql = format!(
                "INSERT INTO code_security_adjudication \
                 (adjudication_id, issue_id, repo_id, decision, rationale, actor_oid, approver_oid, \
                  assignee, expires_at, requires_rescan_verification, audit_digest) \
                 VALUES ({}, {}, {}, 'verified_fixed', {}, 'rescan-verifier', '', '', NULL, FALSE, {});",
                pg_quote_literal(&adj_id),
                pg_quote_literal(&iid),
                pg_quote_literal(repo_id),
                pg_quote_literal(&rationale),
                pg_quote_literal(&digest),
            );
            if db.execute_code_security_dml(&ins_sql).await.is_ok() {
                promoted += 1;
            }
        }
    }
    promoted
}

pub(super) async fn resolve_git_commit_sha(scan_dir: &Path, git_ref: &str) -> String {
    if !is_safe_git_ref(git_ref) {
        return String::from("invalid-git-ref-rejected");
    }
    let out = tokio::time::timeout(
        Duration::from_secs(5),
        Command::new("git")
            .arg("-C")
            .arg(scan_dir)
            .arg("rev-parse")
            .arg("--verify")
            .arg("--end-of-options")
            .arg(git_ref)
            .output(),
    )
    .await;
    if let Ok(Ok(o)) = out {
        if o.status.success() {
            let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if !s.is_empty() {
                return s;
            }
        }
    }
    String::from("working-tree-uncommitted")
}

pub(super) async fn fetch_latest_run_fingerprints(db: &DbHandle, repo_id: &str) -> Vec<String> {
    let sql = format!(
        "SELECT issues_json::text FROM code_security_scan_run \
         WHERE repo_id = {} ORDER BY started_at DESC LIMIT 1",
        pg_quote_literal(repo_id)
    );
    let Ok(res) = db.query_single_readonly(&sql).await else {
        return Vec::new();
    };
    let Some(r) = res.rows.first() else {
        return Vec::new();
    };
    let arr = parse_json_cell(r, 0);
    arr.as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|it| {
                    it.get("fingerprint")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned)
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(super) async fn run_trivy_fs_lane(
    trivy_bin: &str,
    scan_dir: &Path,
    repo_id: &str,
    commit_sha: &str,
    forbidden_licenses: &[String],
) -> Result<(Vec<Value>, Vec<Value>, usize), String> {
    let run_once = |scanners: &'static str| async move {
        tokio::time::timeout(
            Duration::from_secs(28),
            Command::new(trivy_bin)
                .arg("fs")
                .arg("--format")
                .arg("json")
                .arg("--scanners")
                .arg(scanners)
                .arg("--skip-db-update")
                .arg("--skip-java-db-update")
                .arg("--skip-dirs")
                .arg("target,.git,node_modules,_archive,.venv,.venv-312,rule-catalog,docs,site,mocks,eval,benchmarks_rs,tests")
                .arg("--quiet")
                .arg("--offline-scan")
                .arg(scan_dir)
                .output(),
        )
        .await
    };

    let primary = run_once("vuln,secret,misconfig,license").await;
    let out = match primary {
        Ok(Ok(o)) if o.status.success() && !o.stdout.is_empty() => o,
        _ => {
            // Graceful fallback when local offline vulnerability DB is uncached:
            // still execute secret, misconfig, and license scanners cleanly.
            run_once("secret,misconfig,license")
                .await
                .map_err(|_| String::from("trivy_timeout"))?
                .map_err(|_| String::from("trivy_exec_failed"))?
        }
    };

    if !out.status.success() && out.stdout.is_empty() {
        return Err(String::from("trivy_offline_db_unavailable"));
    }
    let parsed: Value =
        serde_json::from_slice(&out.stdout).map_err(|_| String::from("trivy_json_parse_failed"))?;
    let mut issues: Vec<Value> = Vec::new();
    let mut sbom: Vec<Value> = Vec::new();
    let mut secrets_count: usize = 0;

    if let Some(results) = parsed.get("Results").and_then(Value::as_array) {
        for target in results {
            let target_path = target.get("Target").and_then(Value::as_str).unwrap_or("");
            let target_type = target.get("Type").and_then(Value::as_str).unwrap_or("deps");

            if let Some(vulns) = target.get("Vulnerabilities").and_then(Value::as_array) {
                for v in vulns.iter().take(120) {
                    let cve = v
                        .get("VulnerabilityID")
                        .and_then(Value::as_str)
                        .unwrap_or("CVE-UNKNOWN");
                    let pkg = v.get("PkgName").and_then(Value::as_str).unwrap_or("");
                    let ver = v
                        .get("InstalledVersion")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let fixed = v.get("FixedVersion").and_then(Value::as_str).unwrap_or("");
                    let sev = v
                        .get("Severity")
                        .and_then(Value::as_str)
                        .unwrap_or("medium")
                        .to_ascii_lowercase();
                    let title = v
                        .get("Title")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(cve);
                    let fp = deterministic_hex_digest(&[repo_id, target_path, cve, pkg]);
                    issues.push(json!({
                        "issue_id": format!("CS-TRIVY-{}", short_digest_id(&fp)),
                        "fingerprint": fp,
                        "repo": repo_id,
                        "commit_sha": commit_sha,
                        "rule_id": cve,
                        "weakness_class": "vulnerable-dependency",
                        "title": format!("{cve}: {pkg} ({ver}) — {title}"),
                        "file_path": target_path,
                        "start_line": 1,
                        "package_name": pkg,
                        "installed_version": ver,
                        "fixed_version": fixed,
                        "severity": sev,
                        "confidence": "reported",
                        "known_exploited": false,
                        "producers": ["trivy"],
                        "language": target_type,
                        "observed_at": "live-scan"
                    }));
                    let purl = format!("pkg:{target_type}/{pkg}@{ver}");
                    sbom.push(json!({
                        "purl": purl,
                        "name": pkg,
                        "version": ver,
                        "ecosystem": target_type,
                        "license_spdx": "UNKNOWN",
                        "license_forbidden": false,
                        "direct": true,
                        "vex_status": "affected",
                        "vulnerability_ids": [cve]
                    }));
                }
            }

            if let Some(secs) = target.get("Secrets").and_then(Value::as_array) {
                for s in secs.iter().take(40) {
                    let rid = s
                        .get("RuleID")
                        .and_then(Value::as_str)
                        .unwrap_or("secret-detected");
                    let raw = s.get("Match").and_then(Value::as_str).unwrap_or("");
                    let line = s.get("StartLine").and_then(Value::as_i64).unwrap_or(1);
                    let masked = mask_and_classify_secret(rid, raw);
                    secrets_count += 1;
                    let fp =
                        deterministic_hex_digest(&[repo_id, target_path, rid, &line.to_string()]);
                    issues.push(json!({
                        "issue_id": format!("CS-SEC-{}", short_digest_id(&fp)),
                        "fingerprint": fp,
                        "repo": repo_id,
                        "commit_sha": commit_sha,
                        "rule_id": rid,
                        "weakness_class": "hardcoded-secret",
                        "title": format!("시크릿 노출 의심 ({}) · {}", masked.secret_kind, masked.masked_preview),
                        "file_path": target_path,
                        "start_line": line,
                        "severity": "critical",
                        "confidence": "reported",
                        "known_exploited": false,
                        "active_secret": masked.requires_live_validity_check,
                        "requires_keyvault_rotation_hil": masked.requires_keyvault_rotation_hil,
                        "producers": ["trivy"],
                        "language": "Secrets",
                        "observed_at": "live-scan"
                    }));
                }
            }

            if let Some(misconfigs) = target.get("Misconfigurations").and_then(Value::as_array) {
                for m in misconfigs.iter().take(60) {
                    let status = m.get("Status").and_then(Value::as_str).unwrap_or("FAIL");
                    if status.eq_ignore_ascii_case("PASS") {
                        continue;
                    }
                    let mid = m
                        .get("ID")
                        .and_then(Value::as_str)
                        .unwrap_or("TRIVY-MISCONFIG");
                    let title = m
                        .get("Title")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(mid);
                    let sev = m
                        .get("Severity")
                        .and_then(Value::as_str)
                        .unwrap_or("medium")
                        .to_ascii_lowercase();
                    let line = m
                        .pointer("/CauseMetadata/StartLine")
                        .and_then(Value::as_i64)
                        .unwrap_or(1)
                        .max(1);
                    let fp =
                        deterministic_hex_digest(&[repo_id, target_path, mid, &line.to_string()]);
                    issues.push(json!({
                        "issue_id": format!("CS-TRIVY-CFG-{}", short_digest_id(&fp)),
                        "fingerprint": fp,
                        "repo": repo_id,
                        "commit_sha": commit_sha,
                        "rule_id": mid,
                        "weakness_class": "insecure_configuration",
                        "title": format!("[Trivy config] {mid}: {title} ({target_path}:{line})"),
                        "file_path": target_path,
                        "start_line": line,
                        "severity": sev,
                        "confidence": "reported",
                        "known_exploited": false,
                        "producers": ["Trivy config"],
                        "language": detect_language(target_path),
                        "observed_at": "live-scan"
                    }));
                }
            }

            if let Some(lics) = target.get("Licenses").and_then(Value::as_array) {
                for l in lics.iter().take(60) {
                    let pkg = l
                        .get("PkgName")
                        .and_then(Value::as_str)
                        .unwrap_or("package");
                    let lic_name = l.get("Name").and_then(Value::as_str).unwrap_or("UNKNOWN");
                    let purl = format!("pkg:{target_type}/{pkg}");
                    let verdict = evaluate_sbom_license_policy(&purl, lic_name, forbidden_licenses);
                    sbom.push(json!({
                        "purl": purl,
                        "name": pkg,
                        "version": "",
                        "ecosystem": target_type,
                        "license_spdx": verdict.license_spdx,
                        "license_forbidden": verdict.forbidden,
                        "direct": true,
                        "vex_status": "not_affected",
                        "vulnerability_ids": []
                    }));
                }
            }
        }
    }

    Ok((issues, sbom, secrets_count))
}

/// Pure-Rust bounded read-only lane: extracts real SBOM packages from `Cargo.lock` and runs
/// `fdai_domain_core::code_security_rules` (Secrets + IaC/CI + Core SAST CWE rules) with zero
/// plaintext secret leakage, deterministic sorted BFS traversal, and strict symlink protection.
pub(super) fn run_pure_rust_deterministic_lane(
    scan_dir: &Path,
    repo_id: &str,
    commit_sha: &str,
    forbidden_licenses: &[String],
) -> (Vec<RuleFinding>, Vec<Value>, usize, usize, bool) {
    let mut findings: Vec<RuleFinding> = Vec::new();
    let mut sbom: Vec<Value> = Vec::new();
    let mut secrets_count: usize = 0;

    // 1. Parse Cargo.lock for real Rust SBOM components (never fabricate license strings).
    let cargo_lock = scan_dir.join("Cargo.lock");
    if let Ok(raw) = std::fs::read_to_string(&cargo_lock) {
        let mut cur_name = String::new();
        let mut cur_ver = String::new();
        for line in raw.lines() {
            let t = line.trim();
            if t == "[[package]]" {
                if !cur_name.is_empty() && sbom.len() < MAX_SBOM_COMPONENTS {
                    let purl = format!("pkg:cargo/{cur_name}@{cur_ver}");
                    let v = evaluate_sbom_license_policy(&purl, "UNKNOWN", forbidden_licenses);
                    sbom.push(json!({
                        "purl": purl,
                        "name": cur_name,
                        "version": cur_ver,
                        "ecosystem": "cargo",
                        "license_spdx": v.license_spdx,
                        "license_forbidden": v.forbidden,
                        "direct": true,
                        "vex_status": "under_investigation",
                        "vulnerability_ids": []
                    }));
                }
                cur_name.clear();
                cur_ver.clear();
            } else if let Some(rest) = t.strip_prefix("name = ") {
                cur_name = rest.trim_matches('"').to_string();
            } else if let Some(rest) = t.strip_prefix("version = ") {
                cur_ver = rest.trim_matches('"').to_string();
            }
        }
        if !cur_name.is_empty() && sbom.len() < MAX_SBOM_COMPONENTS {
            let purl = format!("pkg:cargo/{cur_name}@{cur_ver}");
            let v = evaluate_sbom_license_policy(&purl, "UNKNOWN", forbidden_licenses);
            sbom.push(json!({
                "purl": purl,
                "name": cur_name,
                "version": cur_ver,
                "ecosystem": "cargo",
                "license_spdx": v.license_spdx,
                "license_forbidden": v.forbidden,
                "direct": true,
                "vex_status": "under_investigation",
                "vulnerability_ids": []
            }));
        }
    }

    // 2. Bounded deterministic BFS (VecDeque) read-only walk for SAST, Secrets, and IaC/CI rules.
    // Ensures balanced subsystem coverage and strictly skips every symlink.
    let mut queue: VecDeque<PathBuf> = VecDeque::from([scan_dir.to_path_buf()]);
    let mut visited: usize = 0;
    let mut files_limit_reached = false;
    while let Some(dir) = queue.pop_front() {
        if visited >= MAX_SCAN_FILES {
            files_limit_reached = true;
            break;
        }
        if findings.len() >= 150 {
            break;
        }
        let Ok(read_dir) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<PathBuf> = read_dir.flatten().map(|e| e.path()).collect();
        entries.sort();
        for path in entries {
            if visited >= MAX_SCAN_FILES {
                files_limit_reached = true;
                break;
            }
            if findings.len() >= 150 {
                break;
            }
            let Ok(sym_meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if sym_meta.file_type().is_symlink() {
                continue;
            }
            let fname = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let allow_hidden = fname == ".github" || fname.starts_with(".env");
            if (fname.starts_with('.') && !allow_hidden)
                || matches!(
                    fname.as_str(),
                    "target"
                        | "node_modules"
                        | "_archive"
                        | "dist"
                        | "build"
                        | "__pycache__"
                        | "site"
                        | "docs"
                        | "mocks"
                        | "eval"
                        | "benchmarks_rs"
                        | "rule-catalog"
                )
            {
                continue;
            }
            if sym_meta.is_dir() {
                if queue.len() < 400 {
                    queue.push_back(path);
                }
                continue;
            }
            let lower = fname.to_ascii_lowercase();
            let is_supported = lower.ends_with(".rs")
                || lower.ends_with(".py")
                || lower.ends_with(".ts")
                || lower.ends_with(".tsx")
                || lower.ends_with(".js")
                || lower.ends_with(".jsx")
                || lower.ends_with(".mjs")
                || lower.ends_with(".go")
                || lower.ends_with(".java")
                || lower.ends_with(".tf")
                || lower.ends_with(".tfvars")
                || lower.ends_with(".yaml")
                || lower.ends_with(".yml")
                || lower.ends_with(".json")
                || lower.ends_with(".toml")
                || lower.ends_with(".sh")
                || lower == "dockerfile"
                || lower.ends_with(".dockerfile")
                || lower.starts_with("dockerfile.")
                || lower.starts_with(".env");
            if !is_supported || sym_meta.len() > MAX_FILE_BYTES {
                continue;
            }
            let rel = path
                .strip_prefix(scan_dir)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|_| fname.clone());
            if is_skippable_scan_path(&rel) {
                continue;
            }
            visited += 1;
            let Ok(content) = std::fs::read_to_string(&path) else {
                continue;
            };
            let file_hits = scan_file_deterministic(repo_id, commit_sha, &rel, &content);
            for hit in file_hits {
                if hit.category == "secret" {
                    secrets_count += 1;
                }
                findings.push(hit);
                if findings.len() >= 150 {
                    break;
                }
            }
        }
    }

    (findings, sbom, secrets_count, visited, files_limit_reached)
}

/// Runs the standalone Pure-Rust `fdai-code-analyzer` deep semantic IFDS/WCOJ/SMT engine
/// PLUS integrated `fdai-sca` (6-ecosystem lockfiles, offline OSV.dev DB, CycloneDX SBOM,
/// and code-graph Reachable SCA) in a single bounded read-only invocation.
pub(super) async fn run_fdai_code_analyzer_lane(
    bin_path: &str,
    repo_root: &Path,
    scan_dir: &Path,
    repo_id: &str,
    commit_sha: &str,
    forbidden_licenses: &[String],
) -> Result<
    (
        Vec<RuleFinding>,
        Vec<RuleFinding>,
        Vec<Value>,
        bool,
        Vec<Value>,
    ),
    String,
> {
    let mut cmd = Command::new(bin_path);
    cmd.arg("scan")
        .arg("--format")
        .arg("sarif")
        .arg("--sca")
        .arg("--max-rss-mb")
        .arg("1024")
        .arg("--timeout-ms")
        .arg("30000");

    if !forbidden_licenses.is_empty() {
        cmd.arg("--forbidden-licenses")
            .arg(forbidden_licenses.join(","));
    }

    if let Some(osv_dir) = resolve_offline_osv_db_dir() {
        cmd.arg("--osv-db").arg(&osv_dir);
    }

    let mad_path = repo_root.join("tools/fdai-code-analyzer/rules/default-mad.yml");
    if std::fs::symlink_metadata(&mad_path)
        .is_ok_and(|m| !m.file_type().is_symlink() && m.is_file())
    {
        cmd.arg("--mad").arg(&mad_path);
    }
    cmd.arg("--").arg(scan_dir);

    let out = tokio::time::timeout(Duration::from_secs(60), cmd.output())
        .await
        .map_err(|_| String::from("fdai_code_analyzer_timeout"))?
        .map_err(|_| String::from("fdai_code_analyzer_exec_failed"))?;

    if !out.status.success() && out.stdout.is_empty() {
        return Err(String::from("fdai_code_analyzer_nonzero_exit"));
    }
    if out.stdout.len() > MAX_ANALYZER_OUTPUT_BYTES {
        return Err(String::from("fdai_code_analyzer_output_too_large"));
    }
    let sarif_text =
        String::from_utf8(out.stdout).map_err(|_| String::from("fdai_code_analyzer_utf8_error"))?;

    // Extract SBOM components, OSV DB status, and toolExecutionNotifications (coverage limits).
    let mut sbom_rows: Vec<Value> = Vec::new();
    let mut osv_db_loaded = false;
    let mut coverage_limits: Vec<Value> = Vec::new();
    if let Ok(doc) = serde_json::from_str::<Value>(&sarif_text) {
        if let Some(runs) = doc.get("runs").and_then(Value::as_array) {
            for run in runs {
                let tool = run
                    .pointer("/tool/driver/name")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if let Some(notifs) = run
                    .pointer("/invocations/0/toolExecutionNotifications")
                    .and_then(Value::as_array)
                {
                    for n in notifs.iter().take(64) {
                        let code = n
                            .pointer("/descriptor/id")
                            .and_then(Value::as_str)
                            .unwrap_or("analyzer.limit");
                        let detail = n
                            .pointer("/message/text")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        coverage_limits.push(json!({
                            "tool": tool,
                            "code": code,
                            "detail": detail
                        }));
                    }
                }
                if tool.eq_ignore_ascii_case("fdai-sca") {
                    if let Some(props) = run.pointer("/invocations/0/properties") {
                        osv_db_loaded = props
                            .get("osvDbLoaded")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        if let Some(arr) = props.get("sbomComponents").and_then(Value::as_array) {
                            sbom_rows.extend(arr.iter().take(MAX_SBOM_COMPONENTS).cloned());
                        }
                    }
                }
            }
        }
    }

    let summary = parse_sarif_2_1_0(&sarif_text, repo_id, commit_sha, 450)?;
    let mut sast_findings: Vec<RuleFinding> = Vec::new();
    let mut sca_findings: Vec<RuleFinding> = Vec::new();
    for mut f in summary.findings {
        if f.category == "sca"
            || f.producers
                .iter()
                .any(|p| p.eq_ignore_ascii_case("fdai-sca"))
        {
            sca_findings.push(f);
        } else if !is_skippable_scan_path(&f.file_path) {
            f.category = String::from("sast");
            sast_findings.push(f);
        }
    }
    Ok((
        sast_findings,
        sca_findings,
        sbom_rows,
        osv_db_loaded,
        coverage_limits,
    ))
}

/// Imports an external SARIF 2.1.0 report (e.g., CodeQL, GitHub Actions, CI) into
/// `code_security_scan_run` with reachability enrichment and 5-axis enterprise priority,
/// without executing or bundling any third-party scanner engine.
pub async fn import_sarif_report(db: &DbHandle, req: &ImportSarifRequest) -> Result<Value, String> {
    let repo_id = req.repo_id.trim();
    if !is_safe_identifier(repo_id) {
        return Err(String::from("invalid_repo_id"));
    }
    if req.sarif_json.trim().is_empty() {
        return Err(String::from("empty_sarif_payload"));
    }
    if req.sarif_json.len() > MAX_SARIF_IMPORT_BYTES {
        return Err(String::from("sarif_payload_too_large"));
    }
    let _scan_permit = code_scan_semaphore()
        .try_acquire()
        .map_err(|_| String::from("scan_capacity_busy"))?;
    let commit_sha = req
        .commit_sha
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && is_safe_git_ref(s))
        .unwrap_or("sarif-import");
    let actor = req
        .actor_oid
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("operator");

    let started = Instant::now();
    let parsed = parse_sarif_2_1_0(&req.sarif_json, repo_id, commit_sha, 250)?;
    let workloads = fetch_live_ontology_workloads(db).await;
    let reach_repo = evaluate_code_to_cloud_reachability(repo_id, None, &workloads);
    let prev_fps = fetch_latest_run_fingerprints(db, repo_id).await;

    let merged = merge_and_corroborate_findings(parsed.findings);
    let mut curr_fps: Vec<String> = Vec::new();
    let mut issues_json: Vec<Value> = Vec::new();
    let mut secrets_count: usize = 0;

    for rf in merged {
        if rf.active_secret {
            secrets_count += 1;
        }
        curr_fps.push(rf.fingerprint.clone());
        let prio =
            compute_enterprise_priority(&rf.severity, &rf.confidence, false, None, &reach_repo);
        let mut item = rf.to_json("live-scan");
        if let Value::Object(ref mut map) = item {
            map.insert("priority".to_string(), json!(prio.priority));
            map.insert("sla_due_days".to_string(), json!(prio.sla_due_days));
            map.insert("risk_score_100".to_string(), json!(prio.risk_score_100));
            map.insert("priority_rationale".to_string(), json!(prio.rationale));
            map.insert(
                "reachability".to_string(),
                json!({
                    "deployed": reach_repo.deployed,
                    "internet_exposed": reach_repo.internet_exposed,
                    "waf_mitigated": reach_repo.waf_mitigated,
                    "matched_workloads": reach_repo.matched_workloads,
                    "exposure_label": reach_repo.exposure_label,
                    "unless_guards": reach_repo.unless_guards
                }),
            );
        }
        issues_json.push(item);
    }

    let lane_statuses = vec![ScannerLaneStatus {
        scanner_id: format!("sarif:{}", parsed.tool_name.to_ascii_lowercase()),
        installed: true,
        succeeded: true,
        findings_count: issues_json.len(),
        reason_code: None,
    }];
    let diff_cov = compute_scan_diff_and_coverage(&prev_fps, &curr_fps, &lane_statuses);
    let prepared_digest = deterministic_hex_digest(&[
        repo_id,
        commit_sha,
        &parsed.tool_name,
        &parsed.sarif_version,
        &issues_json.len().to_string(),
        &parsed.rejected_count.to_string(),
    ]);
    let run_id = format!(
        "sarif-{}-{}-{}",
        repo_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .take(16)
            .collect::<String>(),
        now_epoch_ms(),
        short_digest_id(&prepared_digest),
    );
    let duration_ms = started.elapsed().as_millis() as i64;
    let coverage_complete = parsed.rejected_count == 0;
    let run_status = if coverage_complete {
        "completed"
    } else {
        "partial"
    };
    let coverage_receipt = json!({
        "source_kind": "sarif_import",
        "coverage_complete": coverage_complete,
        "missing_scanners": [],
        "failed_scanners": [],
        "truncated_findings_count": parsed.rejected_count,
        "sarif_import": {
            "tool_name": parsed.tool_name,
            "sarif_version": parsed.sarif_version,
            "total_raw_results": parsed.total_raw_results,
            "accepted_count": parsed.accepted_count,
            "rejected_count": parsed.rejected_count
        },
        "lanes": [{
            "scanner_id": format!("sarif:{}", parsed.tool_name),
            "installed": true,
            "succeeded": true,
            "findings_count": issues_json.len(),
            "reason_code": if coverage_complete { Value::Null } else { json!("partial_rejected_or_capped") }
        }]
    });
    let diff_summary = json!({
        "new_count": diff_cov.new_count,
        "fixed_count": diff_cov.fixed_count,
        "persisting_count": diff_cov.persisting_count,
        "previous_count": prev_fps.len(),
        "current_count": curr_fps.len()
    });

    // Ensure FK parent row exists in code_security_repository before inserting scan_run.
    let ensure_repo_sql = format!(
        "INSERT INTO code_security_repository \
         (repo_id, display_name, scm_provider, remote_url, local_path, default_branch, exposure_tier) \
         VALUES ({}, {}, 'github', '', '', 'main', 'internal') \
         ON CONFLICT (repo_id) DO NOTHING;",
        pg_quote_literal(repo_id),
        pg_quote_literal(repo_id),
    );
    db.execute_code_security_dml(&ensure_repo_sql).await?;

    let insert_run_sql = format!(
        "INSERT INTO code_security_scan_run \
         (run_id, repo_id, commit_sha, git_ref, trigger_kind, status, prepared_digest, \
          coverage_complete, coverage_receipt, diff_summary, issues_count, sbom_count, \
          secrets_count, issues_json, duration_ms, actor_oid, started_at, completed_at) \
         VALUES ({}, {}, {}, {}, 'manual', {}, {}, {}, {}::jsonb, {}::jsonb, {}, 0, {}, {}::jsonb, {}, {}, NOW(), NOW());",
        pg_quote_literal(&run_id),
        pg_quote_literal(repo_id),
        pg_quote_literal(commit_sha),
        pg_quote_literal(commit_sha),
        pg_quote_literal(run_status),
        pg_quote_literal(&prepared_digest),
        if coverage_complete { "TRUE" } else { "FALSE" },
        pg_quote_literal(&coverage_receipt.to_string()),
        pg_quote_literal(&diff_summary.to_string()),
        issues_json.len(),
        secrets_count,
        pg_quote_literal(&Value::Array(issues_json.clone()).to_string()),
        duration_ms,
        pg_quote_literal(actor),
    );
    db.execute_code_security_dml(&insert_run_sql).await?;

    let upd_repo_sql = format!(
        "UPDATE code_security_repository \
         SET last_scan_run_id = {}, last_commit_sha = {}, last_scanned_at = NOW(), updated_at = NOW() \
         WHERE repo_id = {};",
        pg_quote_literal(&run_id),
        pg_quote_literal(commit_sha),
        pg_quote_literal(repo_id),
    );
    let _ = db.execute_code_security_dml(&upd_repo_sql).await;

    Ok(json!({
        "run_id": run_id,
        "repo_id": repo_id,
        "commit_sha": commit_sha,
        "tool_name": parsed.tool_name,
        "sarif_version": parsed.sarif_version,
        "total_raw_results": parsed.total_raw_results,
        "accepted_count": parsed.accepted_count,
        "rejected_count": parsed.rejected_count,
        "issues_count": issues_json.len(),
        "duration_ms": duration_ms
    }))
}

pub(super) fn sanitize_container_image_target(raw: &str) -> Result<String, String> {
    let t = raw.trim();
    if t.is_empty() || t.len() > 512 || t.starts_with('-') || t.chars().any(char::is_control) {
        return Err(String::from("invalid_image_target"));
    }
    if t.contains("..") {
        return Err(String::from("invalid_image_target_traversal"));
    }
    if t.starts_with("docker://") || t.starts_with("registry://") {
        let rest = t
            .trim_start_matches("docker://")
            .trim_start_matches("registry://");
        if rest.is_empty()
            || !rest.bytes().all(|b| {
                b.is_ascii_alphanumeric() || matches!(b, b'/' | b':' | b'.' | b'_' | b'-' | b'@')
            })
        {
            return Err(String::from("invalid_image_reference_chars"));
        }
        return Ok(t.to_string());
    }
    if t.starts_with('/') {
        let safe = sanitize_local_repo_path(t)?;
        let p = Path::new(&safe);
        if !p.exists() {
            return Err(format!("image_target_not_found:{safe}"));
        }
        return Ok(safe);
    }
    // Registry host reference (e.g. `myacr.azurecr.io/app/api:v1.2.3`)
    if t.contains('/')
        && t.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'/' | b':' | b'.' | b'_' | b'-' | b'@')
        })
    {
        return Ok(format!("registry://{t}"));
    }
    Err(String::from("unsupported_image_target_format"))
}
