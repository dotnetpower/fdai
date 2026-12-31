// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Turns the package list of an image, a virtual machine or a web app into a stored result.
//!
//! Reading and comparing are two steps. The list is read once, in the isolated process of the analyzer. It
//! is compared again whenever the vulnerability lists change, without touching the image.

use super::one_worker::{next, works_here, Lists, Next};
use super::running_software::{analyzer, digest_of, newest_result, read_software, remember, run_with_input, PERSON_WAITS};
use super::*;

const PACKAGES_PER_STATEMENT: usize = 200;
/// Older scheduled results of one target that stay, to see what changed.
const KEPT_RUNS: usize = 5;

/// The packages of one target and what is known about it.
pub(super) struct Target<'a> {
    /// `registry://...`, `docker://...`, a file, or `resource://` with the Azure resource ID.
    pub name: &'a str,
    pub repo_id: &'a str,
    pub actor: &'a str,
}

/// Checks an image because a person asked for it.
pub async fn run_container_image_scan(db: &DbHandle, repo_root: &Path, req: &ScanContainerImageRequest) -> Result<Value, String> {
    let target = sanitize_container_image_target(&req.image_target)?;
    let given = |text: &Option<String>| text.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);
    let repo_id = given(&req.repo_id).unwrap_or_else(|| String::from("container-image"));
    if !is_safe_identifier(&repo_id) {
        return Err(String::from("invalid_repo_id"));
    }
    let shared = target.starts_with("registry://");
    if works_here() || !shared {
        ensure_vulnerability_list(repo_root).await;
    }
    let _permit = code_scan_semaphore().try_acquire().map_err(|_| String::from("scan_capacity_busy"))?;
    let contents = read_software(repo_root, &target, PERSON_WAITS).await?;
    let lists = Lists::here(repo_root);
    if shared && !(works_here() && may_answer(db, &target, lists.as_ref()).await) {
        // Another Console has the lists, or this one has fewer than an earlier result used.
        remember(db, &target, &repo_id, &contents, None).await;
        let found = if works_here() { None } else { newest_result(db, &target, &digest_of(&contents)).await };
        return Ok(found.map_or_else(|| json!({ "waits": true, "repo_id": repo_id, "image_target": target }), |mut run| {
            run["image_target"] = json!(target);
            run
        }));
    }
    let actor = given(&req.actor_oid).unwrap_or_else(|| String::from("operator"));
    let result = save_result(db, repo_root, &Target { name: &target, repo_id: &repo_id, actor: &actor }, &contents).await?;
    remember(db, &target, &repo_id, &contents, lists.as_ref()).await;
    Ok(result)
}

/// Whether the lists here are at least as good as the ones of the stored result.
async fn may_answer(db: &DbHandle, target: &str, lists: Option<&Lists>) -> bool {
    let sql = format!("SELECT compared_with FROM code_security_software_inventory WHERE target = {}", pg_quote_literal(target));
    let stored = db.query_single_readonly(&sql).await.ok().and_then(|found| found.rows.first().map(|row| cell_str(row, 0))).unwrap_or_default();
    match lists {
        Some(lists) => !matches!(next(lists, &stored, now_epoch_s()), Next::Wait(_)),
        None => stored.is_empty(),
    }
}

/// Compares a package list with the vulnerability lists of today and stores the result.
pub(super) async fn save_result(db: &DbHandle, repo_root: &Path, of: &Target<'_>, contents: &str) -> Result<Value, String> {
    let started = Instant::now();
    let (target, repo_id, actor) = (of.name.to_owned(), of.repo_id, of.actor);
    let scheduled = actor == IMAGE_SCHEDULE_ACTOR;
    let (_, policy_val) = fetch_policy(db).await;
    let forbidden_licenses: Vec<String> = policy_val
        .get("forbidden_licenses")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_str).map(ToOwned::to_owned).collect())
        .unwrap_or_else(default_forbidden_licenses);
    let mut cmd = analyzer(repo_root)?;
    cmd.args(["match-contents", "--format", "sarif"]);
    if !forbidden_licenses.is_empty() {
        cmd.arg("--forbidden-licenses").arg(forbidden_licenses.join(","));
    }
    if let Some(osv_dir) = resolve_offline_osv_db_dir() {
        cmd.arg("--osv-db").arg(&osv_dir);
    }
    cmd.arg("--").arg("-");
    let sarif_text = run_with_input(cmd, contents.to_owned(), Duration::from_secs(120)).await?;
    let mut sarif_doc: Value =
        serde_json::from_str(&sarif_text).map_err(|_| String::from("image_scan_invalid_sarif"))?;

    let inv_props = sarif_doc
        .pointer("/runs/0/invocations/0/properties")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let sbom_rows: Vec<Value> = inv_props
        .get("sbomComponents")
        .and_then(Value::as_array)
        .map(|a| a.iter().take(MAX_SBOM_COMPONENTS).cloned().collect())
        .unwrap_or_default();
    let coverage_limits: Vec<Value> = sarif_doc
        .pointer("/runs/0/invocations/0/toolExecutionNotifications")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let lists_on_the_way = fetch_missing_lists(repo_root, &coverage_limits);

    let commit_sha = deterministic_hex_digest(&[repo_id, &target])
        .chars()
        .take(12)
        .collect::<String>();
    let left_out = super::image_results::keep_worst_once(&mut sarif_doc, MAX_SCAN_ISSUES);
    let parsed =
        parse_sarif_2_1_0(&sarif_doc.to_string(), repo_id, &commit_sha, MAX_SCAN_ISSUES)?;
    let not_listed = left_out + parsed.rejected_count;
    let workloads = fetch_live_ontology_workloads(db).await;
    let reach_repo = evaluate_code_to_cloud_reachability(repo_id, Some(&target), &workloads);

    let mut issues_json: Vec<Value> = Vec::new();
    let mut curr_fps: Vec<String> = Vec::new();
    for f in parsed.findings {
        let mut item = f.to_json("live-scan");
        let reach =
            evaluate_code_to_cloud_reachability(repo_id, f.package_name.as_deref(), &workloads);
        let prio = compute_enterprise_priority(&f.severity, &f.confidence, f.known_exploited, None, &reach);
        let code_reach = f.code_reachability.as_deref().unwrap_or("");
        let (score_tier, adj_score, adj_rationale, _) =
            apply_code_reachability_priority(&prio, code_reach);
        if let Value::Object(ref mut map) = item {
            let (adj_prio, adj_due) = super::advisory_facts::deadline(map, score_tier);
            map.insert("priority".to_string(), json!(adj_prio));
            map.insert("enterprise_priority".to_string(), json!(adj_prio));
            map.insert("sla_due_days".to_string(), json!(adj_due));
            map.insert("risk_score_100".to_string(), json!(adj_score));
            map.insert("priority_rationale".to_string(), json!(adj_rationale));
            map.insert("image_target".to_string(), json!(&target));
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
        super::image_results::own_identity(&mut item);
        curr_fps.push(item["fingerprint"].as_str().unwrap_or("").to_string());
        issues_json.push(item);
    }

    let contents_digest = deterministic_hex_digest(&[contents]);
    let run_id = format!("imgscan-{}-{}", commit_sha, now_epoch_ms());
    let prev_fps = fetch_latest_run_fingerprints(db, repo_id, &format!("image:{target}")).await;
    let lane = ScannerLaneStatus {
        scanner_id: String::from("fdai-image-scanner"),
        installed: true,
        succeeded: true,
        findings_count: issues_json.len(),
        reason_code: None,
    };
    let diff_cov = compute_scan_diff_and_coverage(&prev_fps, &curr_fps, &[lane]);
    let duration_ms = started.elapsed().as_millis() as i64;
    let osv_loaded = inv_props
        .get("osvDbLoaded")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let coverage_complete = osv_loaded && coverage_limits.is_empty() && not_listed == 0;
    let coverage_receipt = json!({
        "coverage_complete": coverage_complete,
        "image_target": target,
        "contents_digest": contents_digest,
        "source_labels": source_labels(contents),
        "source_kind": inv_props.get("sourceKind"),
        "platforms_scanned": inv_props.get("platformsScanned"),
        "total_layers_scanned": inv_props.get("totalLayersScanned"),
        "elf_binaries_analyzed": inv_props.get("elfBinariesAnalyzed"),
        "ghost_secrets_count": inv_props.get("ghostSecretsCount"),
        "library_name_matches_count": inv_props.get("libraryNameMatchesCount"),
        "library_name_matches": inv_props.get("libraryNameMatches"),
        "entrypoint_reachable_vulns": inv_props.get("entrypointReachableVulns"),
        "installed_unused_vulns": inv_props.get("installedUnusedVulns"),
        "base_image_fix_groups": inv_props.get("baseImageFixGroups"),
        "acr_gap": inv_props.get("acrGap"),
        "analyzer_coverage_limits": &coverage_limits,
        "vulnerability_lists_on_the_way": lists_on_the_way,
        "truncated_findings_count": not_listed,
        "osv_db": read_osv_db_freshness(),
        "lanes": [{
            "scanner_id": "fdai-image-scanner",
            "installed": true,
            "succeeded": true,
            "findings_count": issues_json.len(),
            "reason_code": Value::Null
        }]
    });
    let diff_summary = json!({
        "new_count": diff_cov.new_count,
        "fixed_count": diff_cov.fixed_count,
        "persisting_count": diff_cov.persisting_count
    });
    let prepared_digest = deterministic_hex_digest(&[repo_id, &target, &run_id]);
    let reg_req = RegisterRepoRequest {
        repo_id: repo_id.to_string(),
        display_name: Some(repo_id.to_string()),
        scm_provider: Some(String::from("oci")),
        remote_url: None,
        local_path: None,
        default_branch: Some(String::from("main")),
        exposure_tier: Some(String::from("internal")),
        codeowners: None,
        schedule_cron: None,
    };
    let _ = register_repository(db, &reg_req).await;

    if scheduled && diff_cov.new_count == 0 && diff_cov.fixed_count == 0 {
        // Nothing changed. The newest result gets the new time, so that no copy piles up every day.
        let again = format!(
            "UPDATE code_security_scan_run SET started_at = NOW(), completed_at = NOW(), status = {}, coverage_complete = {}, \
                coverage_receipt = {}::jsonb, issues_json = {}::jsonb WHERE run_id = (SELECT run_id FROM code_security_scan_run \
                WHERE lower(repo_id) = lower({}) AND coverage_receipt->>'image_target' = {} ORDER BY started_at DESC LIMIT 1) \
                AND trigger_kind = 'schedule' AND coverage_receipt->>'contents_digest' = {} RETURNING run_id;",
            pg_quote_literal(if coverage_complete { "completed" } else { "partial" }),
            if coverage_complete { "TRUE" } else { "FALSE" },
            pg_quote_literal(&coverage_receipt.to_string()),
            pg_quote_literal(&serde_json::to_string(&issues_json).unwrap_or_else(|_| "[]".into())),
            pg_quote_literal(repo_id),
            pg_quote_literal(&target),
            pg_quote_literal(&contents_digest),
        );
        if !db.execute_code_security_dml(&again).await?.rows.is_empty() {
            return Ok(json!({ "image_target": target, "repo_id": repo_id, "unchanged": true, "issues_count": issues_json.len(),
                "sbom_count": sbom_rows.len(), "coverage_receipt": coverage_receipt, "diff_summary": diff_summary }));
        }
    }
    let run_sql = format!(
        "INSERT INTO code_security_scan_run \
         (run_id, repo_id, commit_sha, git_ref, trigger_kind, status, prepared_digest, \
          coverage_complete, coverage_receipt, diff_summary, issues_count, sbom_count, \
          secrets_count, issues_json, duration_ms, actor_oid, started_at, completed_at) \
         VALUES ({}, {}, {}, {}, {}, {}, {}, {}, {}::jsonb, {}::jsonb, {}, {}, {}, {}::jsonb, {}, {}, NOW(), NOW());",
        pg_quote_literal(&run_id),
        pg_quote_literal(repo_id),
        pg_quote_literal(&commit_sha),
        pg_quote_literal(&target),
        pg_quote_literal(if scheduled { "schedule" } else { "manual" }),
        pg_quote_literal(if coverage_complete { "completed" } else { "partial" }),
        pg_quote_literal(&prepared_digest),
        if coverage_complete { "TRUE" } else { "FALSE" },
        pg_quote_literal(&coverage_receipt.to_string()),
        pg_quote_literal(&diff_summary.to_string()),
        issues_json.len(),
        sbom_rows.len(),
        inv_props.get("ghostSecretsCount").and_then(Value::as_u64).unwrap_or(0),
        pg_quote_literal(&serde_json::to_string(&issues_json).unwrap_or_else(|_| "[]".into())),
        duration_ms,
        pg_quote_literal(actor),
    );
    db.execute_code_security_dml(&run_sql).await?;

    let dw = dedupe_json_string_array(json!(reach_repo.matched_workloads));
    let mut values: Vec<String> = Vec::with_capacity(sbom_rows.len());
    for comp in &sbom_rows {
        let purl = comp.get("purl").and_then(Value::as_str).unwrap_or("");
        if purl.is_empty() {
            continue;
        }
        let name = comp.get("name").and_then(Value::as_str).unwrap_or("");
        let version = comp.get("version").and_then(Value::as_str).unwrap_or("");
        let eco = comp
            .get("ecosystem")
            .and_then(Value::as_str)
            .unwrap_or("oci");
        let lic = comp
            .get("license_spdx")
            .and_then(Value::as_str)
            .unwrap_or("UNKNOWN");
        let forb = comp
            .get("license_forbidden")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let direct = comp.get("direct").and_then(Value::as_bool).unwrap_or(true);
        // Without a list for its kind, nobody knows whether a package has a vulnerability.
        let vex = match comp.get("vex_status").and_then(Value::as_str).unwrap_or("not_affected") {
            "not_affected" if !super::unchecked_images::was_compared(comp, &coverage_limits) => "under_investigation",
            status => status,
        };
        let vulns = dedupe_json_string_array(
            comp.get("vulnerability_ids")
                .cloned()
                .unwrap_or_else(|| json!([])),
        );
        values.push(format!(
            "({}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}::jsonb, {}::jsonb, NOW())",
            pg_quote_literal(&run_id),
            pg_quote_literal(repo_id),
            pg_quote_literal(purl),
            pg_quote_literal(name),
            pg_quote_literal(version),
            pg_quote_literal(eco),
            pg_quote_literal(lic),
            if forb { "TRUE" } else { "FALSE" },
            if direct { "TRUE" } else { "FALSE" },
            pg_quote_literal(vex),
            pg_quote_literal(&vulns.to_string()),
            pg_quote_literal(&dw.to_string()),
        ));
    }
    for part in values.chunks(PACKAGES_PER_STATEMENT) {
        // fdai-ignore: fdai-ql/rust-sqli-format reason=each row holds quoted literals and fixed words
        let sbom_sql = format!(
            "INSERT INTO code_security_sbom_component \
             (run_id, repo_id, purl, name, version, ecosystem, license_spdx, license_forbidden, \
              direct, vex_status, vulnerability_ids, deployed_workloads, observed_at) VALUES {};",
            part.join(", ")
        );
        db.execute_code_security_dml(&sbom_sql).await?;
    }
    drop_superseded(db, repo_id, &target, &run_id).await;

    Ok(json!({
        "run_id": run_id,
        "repo_id": repo_id,
        "image_target": target,
        "status": if coverage_complete { "completed" } else { "partial" },
        "issues_count": issues_json.len(),
        "sbom_count": sbom_rows.len(),
        "duration_ms": duration_ms,
        "coverage_receipt": coverage_receipt,
        "diff_summary": diff_summary
    }))
}

/// Where the build says that the source is: repository and commit, without any content of the image.
fn source_labels(contents: &str) -> Value {
    let contents: Value = serde_json::from_str(contents).unwrap_or_default();
    let systems = contents["systems"].as_array().into_iter().flatten();
    systems.map(|system| system["source_labels"].clone()).find(|labels| labels.as_object().is_some_and(|l| !l.is_empty())).unwrap_or_else(|| json!({}))
}

/// The packages of older results of the same target are no longer true, and of the scheduled results only
/// the last ones are kept. A result that a person asked for stays.
async fn drop_superseded(db: &DbHandle, repo_id: &str, target: &str, run_id: &str) {
    let older = format!(
        "SELECT run_id FROM code_security_scan_run WHERE lower(repo_id) = lower({}) AND coverage_receipt->>'image_target' = {} AND run_id <> {}",
        pg_quote_literal(repo_id), pg_quote_literal(target), pg_quote_literal(run_id)
    );
    let packages = format!("DELETE FROM code_security_sbom_component WHERE run_id IN ({older});");
    let runs = format!(
        "DELETE FROM code_security_scan_run WHERE run_id IN ({older} AND trigger_kind = 'schedule' ORDER BY started_at DESC OFFSET {KEPT_RUNS});"
    );
    for sql in [packages, runs] {
        if let Err(reason) = db.execute_code_security_dml(&sql).await {
            eprintln!("code scan: older results were not removed: {reason}");
        }
    }
}
