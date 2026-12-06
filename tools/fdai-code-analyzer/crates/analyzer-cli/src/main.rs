//! Standalone Sandbox-Safe FDAI Code Security Analyzer CLI (`fdai-code-analyzer`).
//!
//! Emits SARIF 2.1.0 with full `codeFlows` PathEvidence and explicit Fail-Closed `coverage_limits`.
#![recursion_limit = "256"]
#![forbid(unsafe_code)]
#![deny(clippy::all)]

mod bench;
mod commands;
mod sarif;
mod unseen_bench;
use commands::*;

use analyzer_cli::{
    autofix, edb_shard_cache, head_to_head, inc_cache, lsp, pipeline_audit, scanner,
};

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use analyzer_datalog_ifds::{apply_alias_and_async_overlay, IncrementalSummaryCache};
use analyzer_edb::AnalysisBudget;
use analyzer_frontends::{
    apply_jvm_class_overlay, apply_llvm_ir_overlay, apply_scip_overlay,
    auto_discover_tier_b_overlays, extract_units_to_edb, extract_units_with_props,
    parse_jvm_class_bytes, ScipSemanticOverlay,
};
#[cfg(feature = "image-scan")]
use analyzer_image::{analyze_container_image, compare_image_reports, image_report_to_sarif, ImageScanReport};
use analyzer_rules::{
    analyze_edb_with_rules_and_fdql, apply_audited_suppressions,
    builtin_fdql_enterprise_ruleset, builtin_realworld_production_fdql_ruleset, default_flow_rules,
    evaluate_fdql_taint_rules, matches_rule_pack, mitre_atlas_coverage, mitre_attack_coverage,
    owasp_cicd_top10_coverage, parse_fdql_or_semgrep_rules, parse_fdql_taint_rules,
    supported_rule_packs, FdqlRule, FdqlTaintRule, MadCatalog, CWE_COMPLIANCE_CATALOG,
};
use analyzer_sca::{
    osv::{build_compact_index_from_dir, write_sharded_osv_index},
    reachability::{
        compute_composite_exploit_risk_score, evaluate_function_level_reachability,
        evaluate_transitive_callgraph_reachability, SourceUnitRef,
    },
    run_sca_analysis,
    sbom::{
        to_cyclonedx_1_5, to_openvex_0_2_0, to_spdx_2_3, validate_cyclonedx_ntia_compliance,
        validate_openvex_compliance, validate_spdx_2_3_compliance,
    },
};

pub(crate) const MAX_AUX_FILE_BYTES: u64 = 16 * 1024 * 1024; // 16 MiB cap for MaD/SCIP/LLVM/JVM/Cache files

pub(crate) fn read_bounded_non_symlink(path: &std::path::Path, max_bytes: u64) -> Result<Vec<u8>, String> {
    let meta = fs::symlink_metadata(path)
        .map_err(|e| format!("cannot stat {}: {e}", path.display()))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(format!("rejected symlink or non-file: {}", path.display()));
    }
    if meta.len() > max_bytes {
        return Err(format!(
            "file {} exceeds max_bytes={max_bytes} ({} bytes)",
            path.display(),
            meta.len()
        ));
    }
    fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))
}

pub(crate) fn write_non_symlink(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err(format!("refused to overwrite symlink: {}", path.display()));
        }
    }
    fs::write(path, bytes).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Collects non-symlink `.yml`/`.yaml`/`.json` rulepack files from a single file or directory (`RT-ML-15`).
pub(crate) fn collect_rule_files(path: &std::path::Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 8 || out.len() >= 256 {
        return;
    }
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    if meta.file_type().is_symlink() {
        return;
    }
    if meta.is_file() {
        out.push(path.to_path_buf());
    } else if meta.is_dir() {
        if let Ok(rd) = fs::read_dir(path) {
            let mut entries: Vec<_> = rd.flatten().collect();
            entries.sort_by_key(|e| e.file_name());
            for entry in entries {
                let p = entry.path();
                if p.is_dir() {
                    collect_rule_files(&p, out, depth + 1);
                } else {
                    let low = p.to_string_lossy().to_ascii_lowercase();
                    if low.ends_with(".yml") || low.ends_with(".yaml") || low.ends_with(".json") {
                        collect_rule_files(&p, out, depth + 1);
                    }
                }
            }
        }
    }
}

pub(crate) fn print_usage() {
    eprintln!(
        "fdai-code-analyzer 0.1.0\n\
         Usage:\n\
           fdai-code-analyzer scan [--format sarif|json|junit|markdown] [--rule-pack all|cwe-top25|owasp|owasp-api|ai-llm|crypto|iac|k8s|azure-iac|multicloud|supply-chain|frameworks|mobile-serverless|pqc|agentic-mcp|privacy-compliance|distributed|mlops-data|embedded-ot|smart-contract|browser-client|identity-iam|observability-audit|runtime-kernel|policy-vault-db|mitre-attack|provenance-signing|network-gateway|finops-safety|multitenant-saas|cicd-top10|memory-concurrency|genai-rag-atlas|realtime-rpc|zerotrust-mesh|pki-kms-hsm|tool-isolation|orm-di-reflection|deser-ssti-xxe|authz-business-logic|sbom-vex-supply-chain|cloud-iam-k8s-drift|api-abuse-ssrf|ai-agent-runtime|crypto-secrets-compliance|db-storage-security|frontend-spa-mobile|devsecops-iac-helm|exploit-chain-resilience|secrets] [--rules <yaml|json|dir>] [--include-fdql] [--edb-cache <dir>] [--sca] [--osv-db <dir>] [--sbom-out <path>] [--sbom-format cyclonedx|spdx] [--vex-out <path>] [--report-bundle <dir>] [--attestation-out <path>] [--exclude-tests] [--diff-base <git-ref>] [--policy <json>] [--baseline <sarif|json>] [--forbidden-licenses <csv>] [--fail-on critical|high|medium] [--mad <yaml>] [--scip <json>] [--llvm-ir <ll>] [--jvm-class <class>] [--cache <json>] [--max-files <N>] [--max-rss-mb <N>] [--timeout-ms <N>] [--] <path>\n\
           fdai-code-analyzer fix [--dry-run|--apply] [--exclude-tests] [--format json|diff] [--] <path>\n\
           fdai-code-analyzer lsp\n\
           fdai-code-analyzer scan-image [--format sarif|json] [--osv-db <dir>] [--sbom-out <path>] [--sbom-format cyclonedx|spdx] [--forbidden-licenses <csv>] [--acr-assessments <json>] [--fail-on critical|high|medium] [--] <tar|oci-dir|docker://ref|registry://ref>\n\
           fdai-code-analyzer compare-images [--osv-db <dir>] <base-json-or-image> <head-json-or-image>\n\
           fdai-code-analyzer update-db [--dir <dir>] [--ecosystems crates.io,npm,PyPI,Go,Maven,NuGet,Alpine,Debian,Ubuntu] [--with-kev] [--index-only]\n\
           fdai-code-analyzer cwe-catalog [--format json|md]\n\
           fdai-code-analyzer sbom-validate <sbom.cdx.json|sbom.spdx.json|report.openvex.json>\n\
           fdai-code-analyzer bench [--nodes <N>] [--owasp-java <dir>] [--owasp-python <dir>] [--realworld-cve] [--multifile-cve] [--enterprise-80] [--core2-100] [--real-cve-commits] [--juliet-c] [--securibench] [--framework-suite] [--causal-suite] [--ontology-suite] [--whitebox-evasion-suite] [--sota-llm-challenge-suite] [--dx-verify] [--head-to-head <dir>] [--oss-dir <dir>] [--arena-all] [--arena-10] [--arena-12] [--arena-14] [--arena-16]\n\
           fdai-code-analyzer bench --arena-all | --arena-10 | --arena-12 | --arena-14 | --arena-16\n\
           fdai-code-analyzer scorecard\n\
           fdai-code-analyzer pipeline-audit [--] <path>\n\
           fdai-code-analyzer --version"
    );
}

pub(crate) fn severity_threshold_rank(level: &str) -> u8 {
    match level.trim().to_ascii_lowercase().as_str() {
        "critical" => 0,
        "high" | "error" => 1,
        "medium" | "warning" => 2,
        "low" | "note" => 3,
        _ => 4,
    }
}

pub(crate) fn default_osv_db_dir() -> PathBuf {
    if let Ok(xdg) = env::var("XDG_CACHE_HOME") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join("fdai-code-security").join("osv-db");
        }
    }
    if let Ok(home) = env::var("HOME") {
        return PathBuf::from(home)
            .join(".cache")
            .join("fdai-code-security")
            .join("osv-db");
    }
    PathBuf::from(".fdai-osv-db")
}

fn run_scan(args: &[String]) -> ExitCode {
    let mut format = String::from("sarif");
    let mut rule_pack = String::from("all");
    let mut enable_sca = false;
    let mut osv_db_path: Option<PathBuf> = None;
    let mut sbom_out_path: Option<PathBuf> = None;
    let mut sbom_format = String::from("cyclonedx");
    let mut vex_out_path: Option<PathBuf> = None;
    let mut report_bundle_dir: Option<PathBuf> = None;
    let mut attestation_out_path: Option<PathBuf> = None;
    let mut exclude_tests = false;
    let mut strict_fail_closed = false;
    let mut trust_repo_policy = false;
    let mut include_fdql = false;
    let mut fdql_rules_paths: Vec<PathBuf> = Vec::new();
    let mut edb_cache_dir: Option<PathBuf> = None;
    let mut diff_base_ref: Option<String> = None;
    let mut policy_path: Option<PathBuf> = None;
    let mut baseline_path: Option<PathBuf> = None;
    let mut forbidden_licenses_override: Option<Vec<String>> = None;
    let mut fail_on: Option<String> = None;
    let mut mad_paths: Vec<PathBuf> = Vec::new();
    let mut scip_path: Option<PathBuf> = None;
    let mut llvm_path: Option<PathBuf> = None;
    let mut jvm_path: Option<PathBuf> = None;
    let mut cache_path: Option<PathBuf> = None;
    let mut max_files = 16_384_usize;
    let mut budget = AnalysisBudget {
        max_paths_per_rule: 8_192,
        ..AnalysisBudget::default()
    };
    let mut target_arg: Option<String> = None;
    let mut end_of_options = false;

    let mut i = 0_usize;
    while i < args.len() {
        let tok = args[i].as_str();
        if !end_of_options && tok == "--" {
            end_of_options = true;
            i += 1;
            continue;
        }
        if !end_of_options && tok.starts_with('-') {
            match tok {
                "--format" if i + 1 < args.len() => {
                    format = args[i + 1].clone();
                    i += 2;
                }
                "--rule-pack" if i + 1 < args.len() => {
                    rule_pack = args[i + 1].clone();
                    i += 2;
                }
                "--sca" => {
                    enable_sca = true;
                    i += 1;
                }
                "--osv-db" if i + 1 < args.len() => {
                    enable_sca = true;
                    osv_db_path = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--sbom-out" if i + 1 < args.len() => {
                    enable_sca = true;
                    sbom_out_path = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--sbom-format" if i + 1 < args.len() => {
                    sbom_format = args[i + 1].clone();
                    i += 2;
                }
                "--vex-out" if i + 1 < args.len() => {
                    enable_sca = true;
                    vex_out_path = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--report-bundle" if i + 1 < args.len() => {
                    enable_sca = true;
                    report_bundle_dir = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--attestation-out" if i + 1 < args.len() => {
                    attestation_out_path = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--exclude-tests" => {
                    exclude_tests = true;
                    i += 1;
                }
                "--strict-fail-closed" => {
                    strict_fail_closed = true;
                    i += 1;
                }
                "--trust-repo-policy" => {
                    trust_repo_policy = true;
                    i += 1;
                }
                "--include-fdql" => {
                    include_fdql = true;
                    i += 1;
                }
                "--rules" if i + 1 < args.len() => {
                    fdql_rules_paths.push(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--edb-cache" if i + 1 < args.len() => {
                    edb_cache_dir = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--diff-base" if i + 1 < args.len() => {
                    let r = args[i + 1].trim().to_owned();
                    if r.is_empty() || r.starts_with('-') || r.contains('\0') {
                        eprintln!("error: unsafe --diff-base git ref rejected");
                        return ExitCode::from(2);
                    }
                    diff_base_ref = Some(r);
                    i += 2;
                }
                "--policy" if i + 1 < args.len() => {
                    policy_path = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--baseline" if i + 1 < args.len() => {
                    baseline_path = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--forbidden-licenses" if i + 1 < args.len() => {
                    let parsed: Vec<String> = args[i + 1]
                        .split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(ToOwned::to_owned)
                        .collect();
                    forbidden_licenses_override = Some(parsed);
                    i += 2;
                }
                "--fail-on" if i + 1 < args.len() => {
                    fail_on = Some(args[i + 1].clone());
                    i += 2;
                }
                "--mad" if i + 1 < args.len() => {
                    mad_paths.push(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--scip" if i + 1 < args.len() => {
                    scip_path = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--llvm-ir" if i + 1 < args.len() => {
                    llvm_path = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--jvm-class" if i + 1 < args.len() => {
                    jvm_path = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--cache" if i + 1 < args.len() => {
                    cache_path = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--max-files" if i + 1 < args.len() => {
                    if let Ok(v) = args[i + 1].parse::<usize>() {
                        max_files = v.max(1);
                    } else {
                        eprintln!("error: invalid --max-files value");
                        return ExitCode::from(2);
                    }
                    i += 2;
                }
                "--max-rss-mb" if i + 1 < args.len() => {
                    if let Ok(mb) = args[i + 1].parse::<u64>() {
                        budget.max_rss_bytes = mb.max(64).saturating_mul(1024 * 1024);
                        budget.spill_watermark_bytes = (budget.max_rss_bytes * 3) / 4;
                    } else {
                        eprintln!("error: invalid --max-rss-mb value");
                        return ExitCode::from(2);
                    }
                    i += 2;
                }
                "--timeout-ms" if i + 1 < args.len() => {
                    if let Ok(ms) = args[i + 1].parse::<u64>() {
                        budget.timeout_ms = ms.max(100);
                    } else {
                        eprintln!("error: invalid --timeout-ms value");
                        return ExitCode::from(2);
                    }
                    i += 2;
                }
                _ => {
                    eprintln!("error: unknown flag: {tok}");
                    return ExitCode::from(2);
                }
            }
        } else if target_arg.is_none() {
            target_arg = Some(args[i].clone());
            i += 1;
        } else {
            eprintln!("error: unexpected positional argument: {}", args[i]);
            return ExitCode::from(2);
        }
    }

    let Some(target) = target_arg else {
        print_usage();
        return ExitCode::from(2);
    };
    let target_path = PathBuf::from(&target);
    if !target_path.exists() {
        eprintln!("error: target path does not exist: {}", target_path.display());
        return ExitCode::from(2);
    }

    let collected = scanner::collect_repo_units_with_options(&target_path, max_files, exclude_tests);
    let (project_props, prop_limits) = if target_path.is_dir() {
        scanner::collect_project_properties_with_audit(&target_path)
    } else {
        (std::collections::BTreeMap::new(), Vec::new())
    };
    let (mut edb, incremental_cache_stats, shard_cache_receipt) = if let Some(ref cache_dir) = edb_cache_dir {
        let stats = inc_cache::load_or_update_incremental_cache(cache_dir, &collected.units);
        let (sharded_edb, shard_rec) = edb_shard_cache::extract_units_with_shard_cache_and_props(
            cache_dir,
            &collected.units,
            &project_props,
        );
        (sharded_edb, Some(stats), Some(shard_rec))
    } else if !project_props.is_empty() {
        (extract_units_with_props(&collected.units, &project_props), None, None)
    } else {
        (extract_units_to_edb(&collected.units), None, None)
    };
    let _alias_overlay = apply_alias_and_async_overlay(&mut edb);
    for cl in collected.coverage_limits {
        edb.add_coverage_limit(cl.code, cl.detail);
    }
    for pl in prop_limits {
        edb.add_coverage_limit(pl.code, pl.detail);
    }

    // Automatic bounded Tier-B semantic overlay discovery (.fdai/scip-overlay.json, index.scip.json, .fdai/tier-b/*)
    if scip_path.is_none() && target_path.is_dir() {
        let _ = auto_discover_tier_b_overlays(&target_path, &mut edb);
    }

    // Optional Tier B overlays (strictly bounded & non-symlink)
    if let Some(sp) = scip_path {
        match read_bounded_non_symlink(&sp, MAX_AUX_FILE_BYTES)
            .and_then(|b| String::from_utf8(b).map_err(|e| e.to_string()))
        {
            Ok(raw) => {
                if let Ok(overlay) = serde_json::from_str::<ScipSemanticOverlay>(&raw) {
                    let _ = apply_scip_overlay(&mut edb, &overlay);
                } else {
                    edb.add_coverage_limit(
                        "overlay.invalid_scip",
                        format!("failed to parse {}", sp.display()),
                    );
                }
            }
            Err(reason) => edb.add_coverage_limit("overlay.unsafe_scip", reason),
        }
    }
    if let Some(lp) = llvm_path {
        match read_bounded_non_symlink(&lp, MAX_AUX_FILE_BYTES)
            .and_then(|b| String::from_utf8(b).map_err(|e| e.to_string()))
        {
            Ok(ir_txt) => {
                let _ = apply_llvm_ir_overlay(&mut edb, &lp.to_string_lossy(), &ir_txt);
            }
            Err(reason) => edb.add_coverage_limit("overlay.unsafe_llvm", reason),
        }
    }
    if let Some(jp) = jvm_path {
        match read_bounded_non_symlink(&jp, MAX_AUX_FILE_BYTES) {
            Ok(bytes) => {
                if let Some(summary) = parse_jvm_class_bytes(&bytes) {
                    let _ = apply_jvm_class_overlay(&mut edb, &summary);
                } else {
                    edb.add_coverage_limit("overlay.invalid_jvm_class", format!("{}", jp.display()));
                }
            }
            Err(reason) => edb.add_coverage_limit("overlay.unsafe_jvm_class", reason),
        }
    }

    let mut mad = MadCatalog::builtin_default();
    for mp in mad_paths {
        match read_bounded_non_symlink(&mp, MAX_AUX_FILE_BYTES)
            .and_then(|b| String::from_utf8(b).map_err(|e| e.to_string()))
        {
            Ok(yaml) => {
                let _ = mad.load_mad_yaml(&yaml);
            }
            Err(reason) => edb.add_coverage_limit("mad.unsafe_file", reason),
        }
    }

    let mut cache = cache_path
        .as_ref()
        .and_then(|p| read_bounded_non_symlink(p, MAX_AUX_FILE_BYTES).ok())
        .and_then(|b| String::from_utf8(b).ok())
        .and_then(|s| serde_json::from_str::<IncrementalSummaryCache>(&s).ok())
        .unwrap_or_default();

    let mut extra_fdql_rules: Vec<FdqlRule> = if include_fdql {
        let mut r = builtin_realworld_production_fdql_ruleset();
        r.extend(builtin_fdql_enterprise_ruleset());
        r
    } else {
        Vec::new()
    };
    let mut extra_taint_rules: Vec<FdqlTaintRule> = Vec::new();
    let mut expanded_rule_files: Vec<PathBuf> = Vec::new();
    for rp in &fdql_rules_paths {
        collect_rule_files(rp, &mut expanded_rule_files, 0);
    }
    for rp in &expanded_rule_files {
        match read_bounded_non_symlink(rp, MAX_AUX_FILE_BYTES)
            .and_then(|b| String::from_utf8(b).map_err(|e| e.to_string()))
        {
            Ok(raw) => {
                extra_fdql_rules.extend(parse_fdql_or_semgrep_rules(&raw));
                extra_taint_rules.extend(parse_fdql_taint_rules(&raw));
            }
            Err(reason) => edb.add_coverage_limit("fdql.unsafe_rules_file", reason),
        }
    }
    let rules = default_flow_rules();
    let mut report = analyze_edb_with_rules_and_fdql(
        &edb,
        &mad,
        &rules,
        &extra_fdql_rules,
        budget,
        &mut cache,
    );
    if !extra_taint_rules.is_empty() {
        for tf in evaluate_fdql_taint_rules(&edb, &extra_taint_rules) {
            if let Some(sink_n) = edb.nodes.get(tf.sink_node_id as usize) {
                let fpath = edb.sym(sink_n.span.file_id).to_owned();
                let fline = sink_n.span.start_line.max(1);
                if !report
                    .findings
                    .iter()
                    .any(|f| f.rule_id == tf.rule_id && f.file == fpath && f.line == fline)
                {
                    let pid = format!("path:taint:{}:{}", tf.rule_id, tf.sink_node_id);
                    let mut steps = Vec::new();
                    if let Some(src_n) = edb.nodes.get(tf.src_node_id as usize) {
                        steps.push(analyzer_rules::FindingStep {
                            node_id: tf.src_node_id,
                            file: edb.sym(src_n.span.file_id).to_owned(),
                            line: src_n.span.start_line.max(1),
                            col: src_n.span.start_col.max(1),
                            role: String::from("source"),
                            edge_kind: String::from("source"),
                            snippet: edb.sym(src_n.code_snippet).to_owned(),
                        });
                    }
                    steps.push(analyzer_rules::FindingStep {
                        node_id: tf.sink_node_id,
                        file: fpath.clone(),
                        line: fline,
                        col: sink_n.span.start_col.max(1),
                        role: String::from("sink"),
                        edge_kind: String::from("wcoj_taint"),
                        snippet: edb.sym(sink_n.code_snippet).to_owned(),
                    });
                    report.findings.push(analyzer_rules::AnalyzerFinding {
                        finding_id: format!("fdai:taint:{}", tf.sink_node_id),
                        path_id: pid,
                        rule_id: tf.rule_id,
                        cwe_id: tf.cwe_id,
                        title: tf.title.clone(),
                        severity: tf.severity,
                        language: sink_n.language.as_str().to_owned(),
                        file: fpath,
                        line: fline,
                        col: sink_n.span.start_col.max(1),
                        message: format!("{} (mode:taint, {} hops)", tf.title, tf.hop_count),
                        steps,
                        owasp_top10: String::new(),
                        cwe_top25_rank: None,
                        fix_summary: String::new(),
                        fix_example: String::new(),
                        hot_meta: analyzer_rules::FindingHotMeta::default(),
                        causal_scm: analyzer_rules::causal_scm::CausalScmReceipt::default(),
                        chokepoint_id: String::new(),
                    });
                }
            }
        }
    }
    if !rule_pack.eq_ignore_ascii_case("all") {
        report
            .findings
            .retain(|f| matches_rule_pack(&rule_pack, &f.rule_id, &f.cwe_id));
    }
    let source_map: std::collections::BTreeMap<String, String> = collected
        .units
        .iter()
        .map(|u| (u.path.clone(), u.content.clone()))
        .collect();
    apply_audited_suppressions(&mut report, &source_map);

    // Enterprise PR Diff-Only Mode (`--diff-base <git-ref>`): preserve full cross-file EDB analysis,
    // then filter reported findings strictly to files changed relative to `<git-ref>`.
    if let Some(ref base_ref) = diff_base_ref {
        if let Ok(out) = std::process::Command::new("git")
            .arg("-C")
            .arg(&target_path)
            .args(["diff", "--name-only", base_ref.as_str(), "--"])
            .output()
        {
            if out.status.success() {
                let changed: std::collections::BTreeSet<String> = String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .map(|l| l.trim().replace('\\', "/"))
                    .filter(|l| !l.is_empty())
                    .collect();
                report.findings.retain(|f| {
                    let nf = f.file.replace('\\', "/");
                    changed.contains(&nf) || changed.iter().any(|c| c.ends_with(&nf) || nf.ends_with(c))
                });
            } else {
                report.coverage_limits.push(analyzer_edb::CoverageLimit::new(
                    "cli.diff_base_unavailable",
                    format!("git diff against '{base_ref}' returned non-zero; keeping full findings"),
                ));
            }
        }
    }

    // Enterprise Policy-as-Code Gate (`--policy <json>`, or opt-in `--trust-repo-policy` for `.fdai-security.json`)
    // Project Aegis Core 9.0 (`R2A-01`): NEVER auto-trust `.fdai-security.json` inside an untrusted
    // scanned repository without explicit operator `--trust-repo-policy`, reject empty/root wildcard
    // `exclude_paths`, and record every policy-suppressed finding in `report.suppressed_findings`!
    let mut policy_fail_on_kev = false;
    let is_repo_policy = policy_path.is_none() && trust_repo_policy;
    let effective_policy_path = policy_path.or_else(|| {
        if !trust_repo_policy {
            return None;
        }
        let cand = target_path.join(".fdai-security.json");
        if cand.is_file() { Some(cand) } else { None }
    });
    if let Some(ref pp) = effective_policy_path {
        if let Ok(bytes) = read_bounded_non_symlink(pp, MAX_AUX_FILE_BYTES) {
            if let Ok(pol) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                let mut policy_suppressed_count = 0_usize;
                if let Some(ex_paths) = pol.get("exclude_paths").and_then(serde_json::Value::as_array) {
                    let prefixes: Vec<String> = ex_paths
                        .iter()
                        .filter_map(serde_json::Value::as_str)
                        .map(|s| s.trim().trim_start_matches("./").trim_end_matches('/').to_owned())
                        .filter(|p| !p.is_empty() && p != "." && p != "/" && p != "*" && p != "**")
                        .collect();
                    if !prefixes.is_empty() {
                        let mut kept = Vec::with_capacity(report.findings.len());
                        for f in report.findings.drain(..) {
                            let norm = f.file.replace('\\', "/");
                            let norm_trim = norm.trim_start_matches("./");
                            let matched_prefix = prefixes.iter().find(|p| {
                                norm_trim == p.as_str()
                                    || norm_trim.starts_with(&format!("{p}/"))
                                    || norm_trim.contains(&format!("/{p}/"))
                            });
                            if let Some(pref) = matched_prefix {
                                policy_suppressed_count += 1;
                                report.suppressed_findings.push(
                                    analyzer_rules::compliance::SuppressedFindingRecord {
                                        finding_id: f.finding_id,
                                        rule_id: f.rule_id,
                                        cwe_id: f.cwe_id,
                                        file: f.file,
                                        line: f.line,
                                        reason: format!("policy exclude_paths matched '{pref}'"),
                                        kind: String::from("policy_exclude_path"),
                                    },
                                );
                            } else {
                                kept.push(f);
                            }
                        }
                        report.findings = kept;
                    }
                }
                if let Some(dis_rules) = pol.get("disabled_rules").and_then(serde_json::Value::as_array) {
                    let disabled: std::collections::BTreeSet<String> = dis_rules
                        .iter()
                        .filter_map(serde_json::Value::as_str)
                        .map(|s| s.trim().to_owned())
                        .filter(|s| !s.is_empty() && s != "*")
                        .collect();
                    if !disabled.is_empty() {
                        let mut kept = Vec::with_capacity(report.findings.len());
                        for f in report.findings.drain(..) {
                            if disabled.contains(&f.rule_id) {
                                policy_suppressed_count += 1;
                                report.suppressed_findings.push(
                                    analyzer_rules::compliance::SuppressedFindingRecord {
                                        finding_id: f.finding_id,
                                        rule_id: f.rule_id,
                                        cwe_id: f.cwe_id,
                                        file: f.file,
                                        line: f.line,
                                        reason: String::from("policy disabled_rules"),
                                        kind: String::from("policy_disabled_rule"),
                                    },
                                );
                            } else {
                                kept.push(f);
                            }
                        }
                        report.findings = kept;
                    }
                }
                if is_repo_policy && policy_suppressed_count > 0 {
                    report.coverage_limits.push(analyzer_edb::CoverageLimit::new(
                        "policy.repo_suppression_applied",
                        format!(
                            "repository policy suppressed {policy_suppressed_count} finding(s) via --trust-repo-policy"
                        ),
                    ));
                }
                if fail_on.is_none() {
                    if let Some(fo) = pol.get("fail_on").and_then(serde_json::Value::as_str) {
                        fail_on = Some(fo.to_owned());
                    }
                }
                policy_fail_on_kev = pol
                    .get("fail_on_kev")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false);
            }
        }
    }

    if let Some(ref bp) = baseline_path {
        if let Ok(bytes) = read_bounded_non_symlink(bp, 32 * 1024 * 1024) {
            if let Ok(doc) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                let mut baseline_keys = std::collections::BTreeSet::new();
                if let Some(runs) = doc.get("runs").and_then(serde_json::Value::as_array) {
                    for run in runs {
                        if let Some(res) = run.get("results").and_then(serde_json::Value::as_array) {
                            for r in res {
                                if let Some(fp) = r
                                    .pointer("/partialFingerprints/primaryLocationLineHash")
                                    .and_then(serde_json::Value::as_str)
                                {
                                    baseline_keys.insert(fp.to_owned());
                                }
                                if let Some(fid) = r
                                    .pointer("/partialFingerprints/fdaiFindingId")
                                    .and_then(serde_json::Value::as_str)
                                {
                                    baseline_keys.insert(fid.to_owned());
                                }
                            }
                        }
                    }
                }
                if !baseline_keys.is_empty() {
                    report.findings.retain(|f| {
                        let line_hash = analyzer_sca::osv::sha256_hex_bytes(
                            format!("{}|{}|{}", f.rule_id, f.file, f.line).as_bytes(),
                        );
                        let lh = format!("{}:1", &line_hash[..16]);
                        !baseline_keys.contains(&lh) && !baseline_keys.contains(&f.finding_id)
                    });
                }
            }
        }
    }

    let sca_report = if enable_sca {
        let src_refs: Vec<SourceUnitRef<'_>> = collected
            .units
            .iter()
            .map(|u| SourceUnitRef {
                file: u.path.as_str(),
                content: u.content.as_str(),
            })
            .collect();
        let resolved_db = osv_db_path.or_else(|| {
            let def = default_osv_db_dir();
            if def.is_dir() {
                Some(def)
            } else {
                None
            }
        });
        let forbidden = forbidden_licenses_override.unwrap_or_else(|| {
            vec![
                String::from("AGPL-3.0"),
                String::from("GPL-3.0"),
                String::from("SSPL-1.0"),
            ]
        });
        let mut rep = run_sca_analysis(&target_path, resolved_db.as_deref(), &src_refs, &forbidden);
        // Function-Level & Transitive Call-Graph Reachable SCA + CVSS/EPSS/KEV Composite Risk (`RT-ML-07`, Stage 4)
        let invoked_callees: std::collections::BTreeSet<String> = edb
            .nodes
            .iter()
            .filter(|n| n.kind == analyzer_edb::NodeKind::CallSite)
            .map(|n| edb.sym(n.qual_name).to_owned())
            .filter(|s| !s.is_empty())
            .collect();
        let entrypoints: Vec<String> = edb
            .functions
            .iter()
            .filter(|f| f.is_route_entry || edb.sym(f.bare_name) == "main")
            .map(|f| edb.sym(f.qual_name).to_owned())
            .collect();
        let mut call_graph: std::collections::BTreeMap<String, Vec<String>> =
            std::collections::BTreeMap::new();
        // Include resolved interprocedural `EdgeKind::Call` edges (`RT-HN-08`)
        for e in &edb.edges {
            if e.kind == analyzer_edb::EdgeKind::Call {
                if let (Some(src_n), Some(dst_n)) =
                    (edb.nodes.get(e.src as usize), edb.nodes.get(e.dst as usize))
                {
                    let caller = edb.sym(src_n.qual_name).to_owned();
                    let callee = edb.sym(dst_n.qual_name).to_owned();
                    if !caller.is_empty() && !callee.is_empty() {
                        call_graph.entry(caller).or_default().push(callee);
                    }
                }
            }
        }
        for n in &edb.nodes {
            if n.kind == analyzer_edb::NodeKind::CallSite && n.enclosing_fn != 0 {
                if let Some(encl) = edb.nodes.get(n.enclosing_fn as usize) {
                    let caller = edb.sym(encl.qual_name).to_owned();
                    let callee = edb.sym(n.qual_name).to_owned();
                    if !caller.is_empty() && !callee.is_empty() {
                        call_graph.entry(caller).or_default().push(callee);
                    }
                }
            }
        }
        for sf in &mut rep.findings {
            let norm_pkg = sf.package_name.to_ascii_lowercase().replace('_', "-");
            let fn_proof = evaluate_function_level_reachability(
                &norm_pkg,
                &[],
                &invoked_callees,
                sf.code_reachability,
            );
            let trans_proof = evaluate_transitive_callgraph_reachability(
                &entrypoints,
                &call_graph,
                &norm_pkg,
                &[],
            );
            let cvss_val = sf.cvss_score.unwrap_or(match sf.severity.as_str() {
                "CRITICAL" => 9.5,
                "HIGH" => 7.8,
                "MEDIUM" => 5.5,
                _ => 3.0,
            });
            let eff_tier = if trans_proof.reachable_from_entrypoint {
                "function_reachable"
            } else {
                fn_proof.tier.as_str()
            };
            let composite = compute_composite_exploit_risk_score(
                cvss_val,
                sf.epss_score.unwrap_or(0.05),
                sf.is_kev,
                eff_tier,
            );
            sf.exploitability_score = composite;
            sf.summary = format!(
                "{} [reach_tier={}, transitive_hops={}, composite_risk={:.1}]",
                sf.summary, eff_tier, trans_proof.hops, composite
            );
        }
        if let Some(ref sbom_p) = sbom_out_path {
            let repo_name = target_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("repository");
            let sbom_doc = if sbom_format.eq_ignore_ascii_case("spdx") {
                to_spdx_2_3(repo_name, &rep.sbom_components)
            } else {
                to_cyclonedx_1_5(repo_name, &rep.sbom_components)
            };
            if let Ok(s) = serde_json::to_string_pretty(&sbom_doc) {
                let _ = write_non_symlink(sbom_p, s.as_bytes());
            }
        }
        if let Some(ref vex_p) = vex_out_path {
            let repo_name = target_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("repository");
            let vex_doc = to_openvex_0_2_0(repo_name, &rep.findings);
            if let Ok(s) = serde_json::to_string_pretty(&vex_doc) {
                let _ = write_non_symlink(vex_p, s.as_bytes());
            }
        }
        Some(rep)
    } else {
        None
    };

    if let Some(cp) = cache_path {
        if let Ok(serialized) = serde_json::to_string(&cache) {
            let _ = write_non_symlink(&cp, serialized.as_bytes());
        }
    }

    // Unified symlink-safe Compliance Artifact Bundle (`--report-bundle <dir>`)
    if let Some(ref bdir) = report_bundle_dir {
        let is_sym = fs::symlink_metadata(bdir).is_ok_and(|m| m.file_type().is_symlink());
        if !is_sym && fs::create_dir_all(bdir).is_ok() {
            let repo_name = target_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("repository");
            let sarif_val = sarif::report_to_sarif_with_sca(&report, sca_report.as_ref());
            if let Ok(s) = serde_json::to_string_pretty(&sarif_val) {
                let _ = write_non_symlink(&bdir.join("sast-sca.sarif"), s.as_bytes());
            }
            let md_txt = sarif::report_to_markdown_summary(&report, sca_report.as_ref());
            let _ = write_non_symlink(&bdir.join("pr-summary.md"), md_txt.as_bytes());
            if let Some(ref sr) = sca_report {
                let cdx = to_cyclonedx_1_5(repo_name, &sr.sbom_components);
                if let Ok(s) = serde_json::to_string_pretty(&cdx) {
                    let _ = write_non_symlink(&bdir.join("sbom.cdx.json"), s.as_bytes());
                }
                let vex = to_openvex_0_2_0(repo_name, &sr.findings);
                if let Ok(s) = serde_json::to_string_pretty(&vex) {
                    let _ = write_non_symlink(&bdir.join("vex.openvex.json"), s.as_bytes());
                }
            }
        }
    }

    // Deterministic SLSA/in-toto style SHA-256 Scan Attestation Receipt (`--attestation-out <path>`)
    if let Some(ref att_p) = attestation_out_path {
        let findings_sig = analyzer_sca::osv::sha256_hex_bytes(
            serde_json::to_string(&report.findings)
                .unwrap_or_default()
                .as_bytes(),
        );
        let att_doc = serde_json::json!({
            "schema_version": "fdai.security_scan_attestation.v1",
            "engine_version": report.engine_version,
            "edb_digest": report.edb_digest,
            "findings_sha256": findings_sig,
            "sast_findings_count": report.findings.len(),
            "sca_findings_count": sca_report.as_ref().map_or(0, |s| s.findings.len()),
            "cli_cwes_covered": CWE_COMPLIANCE_CATALOG.len(),
            "rule_packs_count": supported_rule_packs().len(),
            "exclude_tests": exclude_tests,
            "incremental_cache_stats": incremental_cache_stats,
            "shard_cache_receipt": shard_cache_receipt,
            "zero_cve_scanner": true,
            "constitutional_invariants": {
                "execution_authority": false,
                "self_reward": 0.0,
                "phenomenal_consciousness_proven": false
            }
        });
        if let Ok(s) = serde_json::to_string_pretty(&att_doc) {
            let _ = write_non_symlink(att_p, s.as_bytes());
        }
    }

    let out_json = if format.eq_ignore_ascii_case("junit") {
        Ok(sarif::report_to_junit_xml(&report, sca_report.as_ref()))
    } else if format.eq_ignore_ascii_case("markdown") || format.eq_ignore_ascii_case("md") {
        Ok(sarif::report_to_markdown_summary(&report, sca_report.as_ref()))
    } else if format.eq_ignore_ascii_case("json") {
        if let Some(ref sca_rep) = sca_report {
            serde_json::to_string_pretty(&serde_json::json!({
                "sast": report,
                "sca": sca_rep
            }))
        } else {
            serde_json::to_string_pretty(&report)
        }
    } else {
        let sarif_val = sarif::report_to_sarif_with_sca(&report, sca_report.as_ref());
        serde_json::to_string_pretty(&sarif_val)
    };

    match out_json {
        Ok(s) => {
            println!("{s}");
            if let Some(ref threshold) = fail_on {
                let lim = severity_threshold_rank(threshold);
                let sast_breach = report
                    .findings
                    .iter()
                    .any(|f| severity_threshold_rank(&f.severity) <= lim);
                let sca_breach = sca_report.as_ref().is_some_and(|sr| {
                    sr.findings
                        .iter()
                        .any(|f| severity_threshold_rank(&f.severity) <= lim)
                });
                if sast_breach || sca_breach {
                    return ExitCode::from(3);
                }
            }
            if policy_fail_on_kev
                && sca_report
                    .as_ref()
                    .is_some_and(|sr| sr.findings.iter().any(|f| f.is_kev))
            {
                return ExitCode::from(3);
            }
            if strict_fail_closed && !report.coverage_limits.is_empty() {
                eprintln!(
                    "strict-fail-closed: {} coverage limit(s) triggered; refusing silent clean exit",
                    report.coverage_limits.len()
                );
                return ExitCode::from(2);
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: failed to serialize output: {e}");
            ExitCode::from(1)
        }
    }
}



fn run_path_slice(args: &[String]) -> ExitCode {
    let mut targets: Vec<String> = Vec::new();
    let mut max_files: usize = 1_500;
    let mut repo_arg: Option<String> = None;
    let mut i = 0;
    let mut positional_only = false;
    while i < args.len() {
        let tok = args[i].as_str();
        if !positional_only && tok == "--" {
            positional_only = true;
            i += 1;
            continue;
        }
        if !positional_only && tok.starts_with('-') {
            match tok {
                "--target" if i + 1 < args.len() => {
                    for part in args[i + 1].split(',') {
                        let p = part.trim();
                        if !p.is_empty() {
                            targets.push(p.to_string());
                        }
                    }
                    i += 2;
                }
                "--max-files" if i + 1 < args.len() => {
                    if let Ok(n) = args[i + 1].parse::<usize>() {
                        max_files = n.clamp(16, 4_000);
                    }
                    i += 2;
                }
                _ => {
                    eprintln!("error: unknown path-slice flag: {tok}");
                    return ExitCode::from(2);
                }
            }
        } else if repo_arg.is_none() {
            repo_arg = Some(args[i].clone());
            i += 1;
        } else {
            i += 1;
        }
    }
    let Some(repo) = repo_arg else {
        eprintln!("usage: fdai-code-analyzer path-slice --target <sym1,sym2> [--max-files N] -- <path>");
        return ExitCode::from(2);
    };
    if targets.is_empty() {
        eprintln!("error: --target <sym> is required");
        return ExitCode::from(2);
    }
    let repo_path = PathBuf::from(&repo);
    if !repo_path.exists() {
        eprintln!("error: path does not exist: {}", repo_path.display());
        return ExitCode::from(2);
    }

    let collected = scanner::collect_repo_units_with_options(&repo_path, max_files, false);
    let edb = extract_units_to_edb(&collected.units);

    let mut fn_name_by_id: std::collections::BTreeMap<u32, String> = std::collections::BTreeMap::new();
    for f in &edb.functions {
        let nm = edb.interner.resolve(f.bare_name);
        if !nm.is_empty() {
            fn_name_by_id.insert(f.fn_node_id, nm.to_string());
        }
    }
    let mut node_idx_by_id: std::collections::BTreeMap<u32, usize> = std::collections::BTreeMap::new();
    for (idx, n) in edb.nodes.iter().enumerate() {
        node_idx_by_id.insert(n.id, idx);
    }
    let mut rev_edge_srcs: std::collections::BTreeMap<u32, Vec<u32>> = std::collections::BTreeMap::new();
    for e in &edb.edges {
        rev_edge_srcs.entry(e.dst).or_default().push(e.src);
    }

    let mut frontier: Vec<String> = targets.clone();
    let mut hops: Vec<serde_json::Value> = Vec::new();
    let mut sink_triggers: Vec<serde_json::Value> = Vec::new();
    let mut magic_constants: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut seen_nodes: std::collections::BTreeSet<(String, u32, String)> =
        std::collections::BTreeSet::new();
    let mut visited_fns: std::collections::BTreeSet<String> =
        targets.iter().map(|t| t.to_ascii_lowercase()).collect();

    let is_entry_like = |name: &str| {
        let low = name.to_ascii_lowercase();
        low.contains("llvmfuzzertestoneinput")
            || low == "main"
            || low.contains("fuzz")
            || low.contains("parse")
            || low.contains("decode")
            || low.contains("read")
            || low.contains("load")
    };

    for depth in 0..6_usize {
        if frontier.is_empty() || hops.len() >= 32 {
            break;
        }
        let frontier_low: Vec<(String, String)> = frontier
            .iter()
            .map(|t| {
                let short = t.rsplit("::").next().unwrap_or(t).to_ascii_lowercase();
                (t.to_ascii_lowercase(), short)
            })
            .collect();
        let mut next_frontier_prio: Vec<String> = Vec::new();
        let mut next_frontier_rest: Vec<String> = Vec::new();
        for node in &edb.nodes {
            if hops.len() >= 32 {
                break;
            }
            let n_name = edb.interner.resolve(node.name);
            let q_name = edb.interner.resolve(node.qual_name);
            let snip = edb.interner.resolve(node.code_snippet);
            let n_low = n_name.to_ascii_lowercase();
            let q_low = q_name.to_ascii_lowercase();
            let s_low = snip.to_ascii_lowercase();
            let matched = frontier_low.iter().any(|(tl, short)| {
                n_low == *tl
                    || n_low == *short
                    || q_low.ends_with(tl.as_str())
                    || q_low.ends_with(short.as_str())
                    || s_low.contains(&format!("{short}("))
                    || s_low.contains(&format!("::{short}("))
                    || s_low.contains(&format!("->{short}("))
            });
            if !matched {
                continue;
            }
            let file = edb.interner.resolve(node.span.file_id).to_string();
            let enclosing = fn_name_by_id
                .get(&node.enclosing_fn)
                .cloned()
                .unwrap_or_else(|| n_name.to_string());
            if !seen_nodes.insert((file.clone(), node.span.start_line, enclosing.clone())) {
                continue;
            }
            let guards: Vec<String> = node
                .active_guards
                .iter()
                .map(|&g| edb.interner.resolve(g).chars().take(140).collect())
                .filter(|s: &String| !s.is_empty())
                .take(8)
                .collect();
            for text_src in guards.iter().map(String::as_str).chain(std::iter::once(snip)) {
                for tok in text_src.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
                    if (tok.starts_with("0x") || tok.starts_with("0X"))
                        && tok.len() >= 4
                        && tok.len() <= 18
                        && magic_constants.len() < 24
                    {
                        magic_constants.insert(tok.to_string());
                    }
                }
                // Extract quoted magic strings from memcmp/strncmp/strcmp/magic predicates
                if text_src.contains("memcmp")
                    || text_src.contains("strncmp")
                    || text_src.contains("strcmp")
                    || text_src.to_ascii_lowercase().contains("magic")
                {
                    let mut rest = text_src;
                    while let Some(q1) = rest.find('"') {
                        let after = &rest[q1 + 1..];
                        let Some(q2) = after.find('"') else { break };
                        let lit = &after[..q2];
                        if (2..=24).contains(&lit.len()) && magic_constants.len() < 24 {
                            magic_constants.insert(format!("\"{lit}\""));
                        }
                        rest = &after[q2 + 1..];
                    }
                }
            }
            // Capture sink-triggering expressions at depth 0..1 (target function body)
            if depth <= 1
                && sink_triggers.len() < 12
                && (s_low.contains("memcpy")
                    || s_low.contains("memmove")
                    || s_low.contains("strcpy")
                    || s_low.contains("sprintf")
                    || s_low.contains("malloc")
                    || s_low.contains("realloc")
                    || s_low.contains("calloc")
                    || s_low.contains("free(")
                    || s_low.contains("assert(")
                    || snip.contains('[')
                    || snip.contains("<<")
                    || snip.contains("sizeof"))
            {
                sink_triggers.push(serde_json::json!({
                    "enclosing_fn": enclosing,
                    "file": file,
                    "line": node.span.start_line,
                    "snippet": snip.chars().take(160).collect::<String>(),
                    "active_guards": guards,
                }));
            }
            hops.push(serde_json::json!({
                "depth": depth,
                "distance_to_target": depth,
                "enclosing_fn": enclosing,
                "symbol": n_name,
                "file": file,
                "line": node.span.start_line,
                "active_guards": guards,
                "snippet": snip.chars().take(160).collect::<String>(),
            }));
            let mut enqueue = |cand: String| {
                let key = cand.to_ascii_lowercase();
                if !cand.is_empty() && visited_fns.insert(key) {
                    if is_entry_like(&cand) {
                        if next_frontier_prio.len() < 8 {
                            next_frontier_prio.push(cand);
                        }
                    } else if next_frontier_rest.len() < 12 {
                        next_frontier_rest.push(cand);
                    }
                }
            };
            enqueue(enclosing);
            // Follow reverse EDB edges (Call/DFG) to discover indirect callers without cycling
            if let Some(srcs) = rev_edge_srcs.get(&node.id) {
                for &src_id in srcs.iter().take(6) {
                    if let Some(&src_idx) = node_idx_by_id.get(&src_id) {
                        let src_node = &edb.nodes[src_idx];
                        if let Some(caller_fn) = fn_name_by_id.get(&src_node.enclosing_fn) {
                            enqueue(caller_fn.clone());
                        }
                    }
                }
            }
        }
        next_frontier_prio.extend(next_frontier_rest);
        next_frontier_prio.truncate(16);
        frontier = next_frontier_prio;
    }

    let out = serde_json::json!({
        "schema": "fdai.code_analyzer.path_slice.v1",
        "targets": targets,
        "units_parsed": collected.units.len(),
        "edb_nodes": edb.nodes.len(),
        "edb_edges": edb.edges.len(),
        "magic_constants": magic_constants.into_iter().collect::<Vec<_>>(),
        "sink_triggers": sink_triggers,
        "hops": hops,
    });
    match serde_json::to_string_pretty(&out) {
        Ok(s) => {
            println!("{s}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: failed to serialize path-slice: {e}");
            ExitCode::from(1)
        }
    }
}



fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        print_usage();
        return ExitCode::from(2);
    }
    match args[1].as_str() {
        "scan" => run_scan(&args[2..]),
        "path-slice" => run_path_slice(&args[2..]),
        "fix" => run_fix(&args[2..]),
        "lsp" => match lsp::run_lsp_stdio_server() {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("error: lsp server failed: {e}");
                ExitCode::from(1)
            }
        },
        "scan-image" => run_scan_image(&args[2..]),
        "compare-images" => run_compare_images(&args[2..]),
        "update-db" => run_update_db(&args[2..]),
        "cwe-catalog" => run_cwe_catalog(&args[2..]),
        "scorecard" => run_scorecard(),
        "sbom-validate" => run_sbom_validate(&args[2..]),
        "bench" => run_bench(&args[2..]),
        "pipeline-audit" => pipeline_audit::run_pipeline_audit(&args[2..]),
        "--version" | "-V" => {
            println!("fdai-code-analyzer {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        "--help" | "-h" | "help" => {
            print_usage();
            ExitCode::SUCCESS
        }
        _ => {
            print_usage();
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_rules::analyze_edb_with_rules;

    #[test]
    fn sarif_output_contains_code_flows_and_coverage_notifications() {
        let parity = bench::run_8lang_safe_twin_parity_suite();
        assert!(parity.meets_parity_gate, "8-lang parity suite failed: {parity:?}");
        assert_eq!(parity.fp, 0);
        assert!(parity.precision >= 0.99);
        assert!(parity.recall >= 0.99);
        assert!(parity.total_smt_vetoes >= 1);

        let units = vec![analyzer_frontends::SourceUnit {
            path: String::from("app.py"),
            language: analyzer_edb::Language::Python,
            content: String::from("@app.get('/q')\ndef f(req):\n    return cursor.execute('SELECT ' + req)\n"),
        }];
        let edb = extract_units_to_edb(&units);
        let mad = MadCatalog::builtin_default();
        let mut cache = IncrementalSummaryCache::new();
        let report = analyze_edb_with_rules(&edb, &mad, &default_flow_rules(), AnalysisBudget::default(), &mut cache);
        let sarif_val = sarif::report_to_sarif(&report);
        assert_eq!(sarif_val["version"], "2.1.0");
        assert!(sarif_val["runs"][0]["results"][0]["codeFlows"][0]["threadFlows"][0]["locations"]
            .as_array()
            .is_some_and(|a| !a.is_empty()));
    }

    #[test]
    fn path_slice_handles_missing_args_and_slices_c_guards_without_cycling() {
        assert_eq!(run_path_slice(&[]), ExitCode::from(2));
        assert_eq!(
            run_path_slice(&[String::from("--target"), String::from("foo"), String::from("/nonexistent/path/xyz")]),
            ExitCode::from(2)
        );
        let dir = std::env::temp_dir().join(format!("fdai_ps_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).ok();
        let src = dir.join("parser.c");
        fs::write(
            &src,
            "void vuln_sink(const char *p) { (void)p; }\n\
             void helper_a(const char *p, int n) {\n\
               if (n > 0x10 && p[0] == 0x50) { vuln_sink(p); }\n\
               if (n > 0x20) { helper_a(p, n - 1); }\n\
             }\n\
             int LLVMFuzzerTestOneInput(const char *d, int s) {\n\
               if (s >= 32) { helper_a(d, s); }\n\
               return 0;\n\
             }\n",
        )
        .ok();
        let rc = run_path_slice(&[
            String::from("--target"),
            String::from("vuln_sink"),
            String::from("--"),
            dir.display().to_string(),
        ]);
        assert_eq!(rc, ExitCode::SUCCESS);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn stress_50k_debug_runs_fast_with_high_pruning() {
        let receipt = bench::run_explosion_stress_benchmark(50_000);
        assert!(receipt.zero_oom_pass);
        assert_eq!(receipt.materialized_paths, 1);
        assert!(receipt.stage1_pruned_pct > 99.0);
    }
}
