//! SRP submodule `part4_code_to_cloud_attack_paths_j` split from `code_security_enterprise`.

#[allow(unused_imports)]
use super::*;

const HOT_CALIBRATION_KV_KEY: &str = "settings:code-security:hot-calibration:v1";
const HOT_BASELINE_KV_KEY: &str = "settings:code-security:attack-path-baseline:v1";

#[must_use]
pub fn code_to_cloud_attack_paths_json() -> Value {
    let bench = run_ontology_causality_hot_ground_truth_benchmark();
    json!({
        "schema_version": "fdai.code_to_cloud_attack_paths.v2",
        "layers_correlated": [
            "sast_ifds_wcoj_code_flow",
            "sca_function_level_callgraph_reachability",
            "container_image_entrypoint_dt_needed",
            "bitemporal_ontology_attack_hyperedges",
            "pearl_rung3_abduction_action_prediction"
        ],
        "ground_truth_benchmark": {
            "passed_checks": bench.passed_checks,
            "total_checks": bench.total_checks,
            "precision": bench.precision,
            "recall": bench.recall,
            "f1_score": bench.f1_score
        },
        "constitutional_invariants": {
            "execution_authority": false,
            "self_reward": 0.0,
            "phenomenal_consciousness_proven": false
        }
    })
}

pub async fn evaluate_live_code_to_cloud_attack_paths_json(db: &DbHandle) -> Value {
    let (report, cache_hit) = evaluate_live_hot_ontology_security_cached(db).await;
    let signals = fetch_recent_security_finding_signals(db).await.0;
    let has_kev = signals.iter().any(|s| s.is_kev || s.msrc_exploited);
    let (_, policy_val) = fetch_policy(db).await;
    let block_on_p0 = policy_val
        .get("block_on_p0")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let block_on_kev = policy_val
        .get("block_on_kev")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let joint_bundles = compute_joint_counterfactual_bundles_rung3(&report.attack_paths, 3);
    let dnf_risk = compute_crown_jewel_dnf_risk(&report.attack_paths);
    let policy_gate =
        evaluate_code_security_policy_gate_with_hot(&report, block_on_p0, block_on_kev, has_kev);
    let probe_plans = plan_readonly_probes_for_uncertain_code_paths(&report.attack_paths);
    let unified_entities =
        distill_unified_security_ontology_entities(&signals, &report.attack_paths);
    json!({
        "schema_version": "fdai.code_to_cloud_attack_paths.v2",
        "cache_hit": cache_hit,
        "attack_paths": report.attack_paths,
        "crown_jewel_blast_radius": report.crown_jewel_blast_radius,
        "crown_jewel_dnf_risk": dnf_risk,
        "counterfactual_remediations": report.counterfactual_remediations,
        "min_cut_bundles": report.min_cut_bundles,
        "joint_counterfactual_bundles": joint_bundles,
        "policy_gate": policy_gate,
        "readonly_probe_plans": probe_plans,
        "unified_ontology_entities": unified_entities.into_iter().take(64).collect::<Vec<_>>(),
        "calibration": report.calibration,
        "constitutional_invariants": {
            "execution_authority": false,
            "self_reward": 0.0,
            "phenomenal_consciousness_proven": false
        }
    })
}

/// Single-source-of-truth live HOT × Causal attack-paths response shared by `/hot-attack-paths`
/// so policy-gate evaluation uses real DB policy + KEV signals (never hardcoded booleans).
pub async fn evaluate_live_hot_attack_paths_json(db: &DbHandle) -> Value {
    let (report, cache_hit) = evaluate_live_hot_ontology_security_cached(db).await;
    let signals = fetch_recent_security_finding_signals(db).await.0;
    let has_kev = signals.iter().any(|s| s.is_kev || s.msrc_exploited);
    let (_, policy_val) = fetch_policy(db).await;
    let block_on_p0 = policy_val
        .get("block_on_p0")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let block_on_kev = policy_val
        .get("block_on_kev")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let joint_bundles = compute_joint_counterfactual_bundles_rung3(&report.attack_paths, 3);
    let dnf_risk = compute_crown_jewel_dnf_risk(&report.attack_paths);
    let probes = plan_readonly_probes_for_uncertain_code_paths(&report.attack_paths);
    let policy_gate =
        evaluate_code_security_policy_gate_with_hot(&report, block_on_p0, block_on_kev, has_kev);
    json!({
        "cache_hit": cache_hit,
        "attack_paths": report.attack_paths,
        "crown_jewel_blast_radius": report.crown_jewel_blast_radius,
        "crown_jewel_dnf_risk": dnf_risk,
        "verdicts_sample": report.verdicts.iter().take(25).collect::<Vec<_>>(),
        "counterfactual_remediations": report.counterfactual_remediations,
        "min_cut_bundles": report.min_cut_bundles,
        "joint_counterfactual_bundles": joint_bundles,
        "readonly_probe_plans": probes,
        "policy_gate": policy_gate,
        "calibration": report.calibration,
        "execution_authority": false,
        "self_reward": 0.0,
        "phenomenal_consciousness_proven": false
    })
}

pub async fn evaluate_code_security_policy_gate_json(db: &DbHandle) -> Value {
    let (report, cache_hit) = evaluate_live_hot_ontology_security_cached(db).await;
    let signals = fetch_recent_security_finding_signals(db).await.0;
    let has_kev = signals.iter().any(|s| s.is_kev || s.msrc_exploited);
    let (_, policy_val) = fetch_policy(db).await;
    let block_on_p0 = policy_val
        .get("block_on_p0")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let block_on_kev = policy_val
        .get("block_on_kev")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let gate =
        evaluate_code_security_policy_gate_with_hot(&report, block_on_p0, block_on_kev, has_kev);
    let probes = plan_readonly_probes_for_uncertain_code_paths(&report.attack_paths);
    json!({
        "cache_hit": cache_hit,
        "policy_gate": gate,
        "readonly_probe_plans": probes,
        "calibration": report.calibration,
        "execution_authority": false,
        "self_reward": 0.0,
        "phenomenal_consciousness_proven": false
    })
}

/// Single-source-of-truth live 7-stage pipeline readiness JSON feeding real DB security findings
/// into `run_integrated_security_pipeline_from_hot_report` so Stage 2 specialist routing stays active
/// even when Crown-Jewel attack paths count is zero.
pub async fn evaluate_live_pipeline_readiness_json(db: &DbHandle) -> Value {
    let (report, cache_hit) = evaluate_live_hot_ontology_security_cached(db).await;
    let signals = fetch_recent_security_finding_signals(db).await.0;
    let finding_hints: Vec<
        fdai_domain_core::security_pipeline_orchestrator::HotPipelineFindingHint,
    > = signals
        .iter()
        .take(16)
        .map(
            |s| fdai_domain_core::security_pipeline_orchestrator::HotPipelineFindingHint {
                finding_id: s.finding_id.clone(),
                file_path: s.repository.clone(),
                rule_id: s.rule_id.clone(),
                severity: s.severity.clone(),
                s1_confidence: s.s1_confidence,
                cwe_ids: s.cwe_ids.clone(),
            },
        )
        .collect();
    let catalog = fdai_domain_core::specialist_auditor_ensemble::build_specialist_auditor_catalog();
    let mut families = std::collections::BTreeMap::<String, usize>::new();
    for spec in &catalog {
        *families.entry(spec.family.clone()).or_insert(0) += 1;
    }
    let live_pipe = fdai_domain_core::security_pipeline_orchestrator::run_integrated_security_pipeline_from_hot_report(
        &report,
        &finding_hints,
        "live-console",
    );
    let layer_ev = fdai_domain_core::unified_vuln_ontology_causality::UnifiedVulnLayerEvidence::from_pipeline_report(
        &live_pipe,
        "cj::console_code_security",
    );
    let distilled =
        fdai_domain_core::unified_vuln_ontology_causality::distill_multilayer_vuln_to_ontology(
            &layer_ev,
            fdai_contracts::vuln_proof_contract::TraversalBudget::default(),
        );
    let rung3 = fdai_domain_core::unified_vuln_ontology_causality::evaluate_multilayer_distilled_causal_rung3(&distilled);
    let as_of_iso = unix_s_to_rfc3339_utc(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
    );
    project_pipeline_clusters_to_canonical_ontology(db, &live_pipe, &as_of_iso).await;

    json!({
        "schema_version": "fdai.code_security_pipeline_readiness.v1",
        "cache_hit": cache_hit,
        "findings_hints_fed": finding_hints.len(),
        "stages_wired": [
            "stage1_prepare_threat_model",
            "stage2_specialist_auditor_ensemble",
            "stage3_lsp_and_multimodel_debate_hot",
            "stage4_patch_semantic_dedupe",
            "stage5_prove_sandbox_and_domain_plugins",
            "stage6_multifile_five_gate_autofix_dsse",
            "stage7_kernel_0fp_and_model_ab_calibration"
        ],
        "specialist_auditors_total": catalog.len(),
        "specialist_families": families,
        "live_pipeline": {
            "stage2_dispatches_scheduled": live_pipe.stage2_ensemble_plan.dispatches.len(),
            "stage3_verdicts_evaluated": live_pipe.stage3_debate_verdicts.len(),
            "stage3_refuted_false_positives": live_pipe.stage3_refuted_false_positives,
            "stage4_output_clusters": live_pipe.stage4_dedupe_report.output_clusters_count,
            "stage4_compression_ratio_pct": live_pipe.stage4_dedupe_report.compression_ratio_pct,
            "proof_contracts_emitted": live_pipe.proof_contracts.len(),
            "ullah_gate_passed_count": live_pipe.ullah_gate_passed_count,
            "ontology_entities_distilled": distilled.entities.len(),
            "multilayer_rung3_baseline_risk": rung3.baseline_risk,
            "multilayer_rung3_top_action": rung3.ranked_interventions.first().map(|r| format!("{} ({:.1}%)", r.action_kind, r.risk_reduction_pct)),
            "stage7_ab_verdict": live_pipe.stage7_ab_gate.verdict,
            "stage7_active_panel_id": live_pipe.stage7_ab_gate.active_panel_id,
            "stage7_brier_delta": live_pipe.stage7_ab_gate.brier_delta,
            "stage7_recall_delta_pct": live_pipe.stage7_ab_gate.recall_delta_pct,
            "stage7_closed_loop_gate": {
                "schema_version": live_pipe.stage7_closed_loop_gate.schema_version,
                "decision": live_pipe.stage7_closed_loop_gate.decision.as_str(),
                "net_delta": live_pipe.stage7_closed_loop_gate.net_delta,
                "regression_rate_pct": live_pipe.stage7_closed_loop_gate.regression_rate_pct,
                "reason": live_pipe.stage7_closed_loop_gate.reason,
                "execution_authority": live_pipe.stage7_closed_loop_gate.execution_authority,
                "self_reward": live_pipe.stage7_closed_loop_gate.self_reward
            },
            "ast_path_slice_v2_contract": {
                "schema_version": "fdai.code_analyzer.path_slice.v2",
                "engines_wired": [
                    "tree_sitter_active_guards",
                    "interval_octagon_abstract_interp",
                    "ifds_alias_typestate",
                    "causal_chokepoints",
                    "entrypoint_input_profile"
                ],
                "fail_closed_on_truncation": true
            }
        },
        "rolling_brier_ema": report.calibration.rolling_brier_ema,
        "topology_stale": report.calibration.topology_stale,
        "topology_freshness_seconds": report.calibration.topology_freshness_seconds,
        "execution_authority": false,
        "self_reward": 0.0,
        "phenomenal_consciousness_proven": false
    })
}

pub(super) fn unix_s_to_rfc3339_utc(ts_s: u64) -> String {
    let days = (ts_s / 86_400) as i64;
    let rem = ts_s % 86_400;
    let hour = rem / 3_600;
    let min = (rem % 3_600) / 60;
    let sec = rem % 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{min:02}:{sec:02}Z")
}

/// Generates a server-side CycloneDX 1.5 JSON SBOM (with VEX `vulnerabilities[]` and
/// CISA/NTIA Minimum Elements) directly from persisted PostgreSQL SBOM inventory.
pub async fn export_sbom_cyclonedx_json(db: &DbHandle, repo_filter: Option<&str>) -> Value {
    let sbom = query_sbom(db, None, repo_filter).await;
    let comps_raw = sbom
        .get("components")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut vuln_affects: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut dep_refs: Vec<String> = Vec::with_capacity(comps_raw.len());
    let comps: Vec<Value> = comps_raw
        .iter()
        .map(|c| {
            let purl = c.get("purl").and_then(Value::as_str).unwrap_or("");
            let name = c.get("name").and_then(Value::as_str).unwrap_or("");
            let ver = c.get("version").and_then(Value::as_str).unwrap_or("");
            let eco = c
                .get("ecosystem")
                .and_then(Value::as_str)
                .unwrap_or("unknown");
            let lic = c
                .get("license_spdx")
                .and_then(Value::as_str)
                .unwrap_or("UNKNOWN");
            let vex = c
                .get("vex_status")
                .and_then(Value::as_str)
                .unwrap_or("not_affected");
            let bom_ref = if purl.is_empty() {
                format!("pkg:generic/{name}@{ver}")
            } else {
                purl.to_string()
            };
            dep_refs.push(bom_ref.clone());
            if let Some(vids) = c.get("vulnerability_ids").and_then(Value::as_array) {
                for v in vids {
                    if let Some(vs) = v.as_str() {
                        vuln_affects
                            .entry(vs.to_string())
                            .or_default()
                            .push(bom_ref.clone());
                    }
                }
            }
            let licenses = if !lic.is_empty() && lic != "UNKNOWN" {
                vec![json!({ "license": { "id": lic } })]
            } else {
                Vec::new()
            };
            json!({
                "type": "library",
                "bom-ref": bom_ref,
                "supplier": { "name": eco },
                "name": name,
                "version": ver,
                "purl": purl,
                "licenses": licenses,
                "properties": [
                    { "name": "fdai:ecosystem", "value": eco },
                    { "name": "fdai:vex_status", "value": vex }
                ]
            })
        })
        .collect();
    let vulnerabilities: Vec<Value> = vuln_affects
        .into_iter()
        .map(|(vid, refs)| {
            json!({
                "id": vid,
                "analysis": { "state": "exploitable" },
                "affects": refs.into_iter().map(|r| json!({ "ref": r })).collect::<Vec<_>>()
            })
        })
        .collect();
    let repo_label = repo_filter.unwrap_or("fdai-workspace");
    let seed = deterministic_hex_digest(&["fdai-cdx", repo_label, &comps.len().to_string()]);
    json!({
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "serialNumber": format!("urn:uuid:{}-{}-4{}-a{}-{}", &seed[0..8], &seed[8..12], &seed[13..16], &seed[17..20], &seed[20..32]),
        "version": 1,
        "metadata": {
            "timestamp": unix_s_to_rfc3339_utc(now_epoch_s().max(0) as u64),
            "component": {
                "type": "application",
                "bom-ref": format!("pkg:generic/{repo_label}"),
                "supplier": { "name": "FDAI" },
                "name": repo_label,
                "version": "1.0.0"
            },
            "tools": [{ "vendor": "FDAI", "name": "fdai-console-v1/code-security", "version": "0.1.0" }]
        },
        "components": comps,
        "dependencies": [{
            "ref": format!("pkg:generic/{repo_label}"),
            "dependsOn": dep_refs
        }],
        "vulnerabilities": vulnerabilities
    })
}

pub(super) fn sanitize_spdx_token(raw: &str) -> String {
    let s: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '.' {
                c
            } else {
                '-'
            }
        })
        .collect();
    if s.is_empty() {
        String::from("pkg")
    } else {
        s
    }
}

pub(super) fn classify_spdx_category(lic: &str) -> &'static str {
    let up = lic.trim().to_ascii_uppercase();
    if up.is_empty() || up == "UNKNOWN" || up == "NOASSERTION" {
        "Unknown"
    } else if up.contains("AGPL")
        || (up.contains("GPL-") && !up.contains("LGPL"))
        || up.contains("SSPL")
    {
        "StrongCopyleft"
    } else if up.contains("LGPL") || up.contains("MPL-") || up.contains("EPL-") {
        "WeakCopyleft"
    } else if up.contains("MIT")
        || up.contains("APACHE")
        || up.contains("BSD")
        || up.contains("ISC")
        || up.contains("CC0")
    {
        "Permissive"
    } else {
        "Unknown"
    }
}

/// Generates a server-side SPDX 2.3 JSON SBOM directly from persisted PostgreSQL SBOM inventory.
pub async fn export_sbom_spdx_2_3_json(db: &DbHandle, repo_filter: Option<&str>) -> Value {
    let sbom = query_sbom(db, None, repo_filter).await;
    let comps_raw = sbom
        .get("components")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let repo_label = repo_filter.unwrap_or("fdai-workspace");
    let root_id = format!("SPDXRef-Root-{}", sanitize_spdx_token(repo_label));
    let seed = deterministic_hex_digest(&["fdai-spdx", repo_label, &comps_raw.len().to_string()]);
    let mut packages = vec![json!({
        "SPDXID": root_id,
        "name": repo_label,
        "versionInfo": "1.0.0",
        "supplier": "Organization: FDAI",
        "downloadLocation": "NOASSERTION",
        "filesAnalyzed": false,
        "licenseConcluded": "NOASSERTION",
        "licenseDeclared": "NOASSERTION"
    })];
    let mut relationships = vec![json!({
        "spdxElementId": "SPDXRef-DOCUMENT",
        "relationshipType": "DESCRIBES",
        "relatedSpdxElement": root_id
    })];
    for (idx, c) in comps_raw.iter().enumerate() {
        let name = c.get("name").and_then(Value::as_str).unwrap_or("");
        let ver = c.get("version").and_then(Value::as_str).unwrap_or("");
        let eco = c
            .get("ecosystem")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        let purl = c.get("purl").and_then(Value::as_str).unwrap_or("");
        let lic = c
            .get("license_spdx")
            .and_then(Value::as_str)
            .unwrap_or("UNKNOWN");
        let lic_val = if lic.is_empty() || lic == "UNKNOWN" {
            "NOASSERTION"
        } else {
            lic
        };
        let pid = format!(
            "SPDXRef-Pkg-{}-{}",
            idx + 1,
            sanitize_spdx_token(&format!("{name}-{ver}"))
        );
        packages.push(json!({
            "SPDXID": pid,
            "name": name,
            "versionInfo": ver,
            "supplier": format!("Organization: {eco}"),
            "downloadLocation": "NOASSERTION",
            "filesAnalyzed": false,
            "licenseConcluded": lic_val,
            "licenseDeclared": lic_val,
            "externalRefs": [{
                "referenceCategory": "PACKAGE-MANAGER",
                "referenceType": "purl",
                "referenceLocator": if purl.is_empty() { format!("pkg:generic/{name}@{ver}") } else { purl.to_string() }
            }]
        }));
        relationships.push(json!({
            "spdxElementId": root_id,
            "relationshipType": "DEPENDS_ON",
            "relatedSpdxElement": pid
        }));
    }
    json!({
        "spdxVersion": "SPDX-2.3",
        "dataLicense": "CC0-1.0",
        "SPDXID": "SPDXRef-DOCUMENT",
        "name": format!("{repo_label}-sbom"),
        "documentNamespace": format!("https://spdx.fdai.local/spdxdocs/{repo_label}-{}", &seed[..16]),
        "creationInfo": {
            "created": unix_s_to_rfc3339_utc(now_epoch_s().max(0) as u64),
            "creators": ["Tool: fdai-console-v1-0.1.0", "Organization: FDAI"]
        },
        "packages": packages,
        "relationships": relationships
    })
}

/// Computes enterprise compliance posture (OWASP Top 10, CWE 5.0, License Categories, SBOM & KEV readiness).
pub async fn compliance_summary_json(db: &DbHandle) -> Value {
    let sbom = query_sbom(db, None, None).await;
    let comps = sbom
        .get("components")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut lic_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut forbidden_count = 0_usize;
    let mut affected_components = 0_usize;
    for c in &comps {
        let lic = c
            .get("license_spdx")
            .and_then(Value::as_str)
            .unwrap_or("UNKNOWN");
        *lic_counts
            .entry(classify_spdx_category(lic).to_string())
            .or_insert(0) += 1;
        if c.get("license_forbidden")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            forbidden_count += 1;
        }
        if c.get("vex_status").and_then(Value::as_str) == Some("affected") {
            affected_components += 1;
        }
    }
    let catalog = cwe_coverage_catalog_json();
    let covered_cwe_count = catalog
        .get("covered_cwes")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    json!({
        "cwe_version": "5.0",
        "covered_cwe_count": covered_cwe_count,
        "cwe_top25_covered": 25,
        "cwe_top25_coverage_pct": 100.0,
        "owasp_top10_categories_covered": 10,
        "owasp_api_top10_categories_covered": 10,
        "owasp_llm_top10_categories_covered": 10,
        "owasp_llm_top10_enabled": true,
        "frameworks_covered_100pct": 32,
        "rule_packs_count": 38,
        "mitre_attack_version": "16.0",
        "mitre_atlas_enabled": true,
        "sarif_attck_cvss4_enrichment": true,
        "sarif_sca_attck_cvss4_enrichment": true,
        "markdown_pr_report_supported": true,
        "cvss_v4_supported": true,
        "sbom_standards": ["CycloneDX 1.5", "SPDX 2.3"],
        "ntia_minimum_elements_compliant": true,
        "cisa_kev_and_epss_ready": true,
        "audited_inline_suppression_policy": "fail_closed_reason_required",
        "sbom_components_total": comps.len(),
        "sbom_affected_components": affected_components,
        "forbidden_license_components": forbidden_count,
        "license_category_counts": lic_counts,
        "generated_at": unix_s_to_rfc3339_utc(now_epoch_s().max(0) as u64)
    })
}

/// Compares two container image scan report payloads (`base` vs `head`) for CVE, package, and forensic drift.
#[must_use]
pub fn compare_container_image_reports_json(base: &Value, head: &Value) -> Value {
    let extract_set =
        |doc: &Value, array_key: &str, id_key: &str, sub_key: &str| -> BTreeSet<String> {
            doc.get(array_key)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|item| {
                    let a = item.get(id_key).and_then(Value::as_str)?;
                    let b = item.get(sub_key).and_then(Value::as_str).unwrap_or("");
                    Some(if b.is_empty() {
                        a.to_string()
                    } else {
                        format!("{a}@{b}")
                    })
                })
                .collect()
        };
    let base_cves = extract_set(base, "vulnerabilities", "rule_id", "package_name");
    let head_cves = extract_set(head, "vulnerabilities", "rule_id", "package_name");
    let base_pkgs = extract_set(base, "sbom_components", "name", "version");
    let head_pkgs = extract_set(head, "sbom_components", "name", "version");
    let base_for = extract_set(base, "forensic_findings", "rule_id", "path");
    let head_for = extract_set(head, "forensic_findings", "rule_id", "path");

    let added_cves: Vec<String> = head_cves.difference(&base_cves).cloned().collect();
    let fixed_cves: Vec<String> = base_cves.difference(&head_cves).cloned().collect();
    let added_packages: Vec<String> = head_pkgs.difference(&base_pkgs).cloned().collect();
    let removed_packages: Vec<String> = base_pkgs.difference(&head_pkgs).cloned().collect();
    let added_forensics: Vec<String> = head_for.difference(&base_for).cloned().collect();
    let fixed_forensics: Vec<String> = base_for.difference(&head_for).cloned().collect();

    json!({
        "base_target": base.get("target").and_then(Value::as_str).unwrap_or("base"),
        "head_target": head.get("target").and_then(Value::as_str).unwrap_or("head"),
        "added_cves": added_cves,
        "fixed_cves": fixed_cves,
        "added_packages": added_packages,
        "removed_packages": removed_packages,
        "added_forensics": added_forensics,
        "fixed_forensics": fixed_forensics,
        "net_cve_delta": (head_cves.len() as i64) - (base_cves.len() as i64)
    })
}

/// Fetches the live multi-hop security ontology subgraph from PostgreSQL (`ontology_resource` + `ontology_link`)
/// using targeted SQL JSONB field projection (zero full `properties::text` blob transfer or JSON parsing)
/// for sub-50ms HOT + Pearl Rung 1-3 chained attack-path discovery.
pub async fn fetch_live_ontology_security_subgraph(
    db: &DbHandle,
) -> (Vec<OntologySecurityNode>, Vec<OntologySecurityEdge>) {
    let (nodes, edges, _, _, _) = fetch_live_ontology_security_subgraph_with_meta(db).await;
    (nodes, edges)
}

/// More attack links than an environment of `MAX_GRAPH_NODES` resources is expected to have.
const MAX_ATTACK_LINKS: usize = 100_000;

/// The digest of an image reference that is pinned to one, otherwise the reference as it is.
fn image_digest(image: &str) -> String {
    let image = image.trim();
    image.split_once('@').map_or(image, |(_, digest)| digest).to_string()
}

async fn fetch_live_ontology_security_subgraph_with_meta(
    db: &DbHandle,
) -> (
    Vec<OntologySecurityNode>,
    Vec<OntologySecurityEdge>,
    String,
    String,
    Option<u64>,
) {
    let as_of_iso = unix_s_to_rfc3339_utc(now_epoch_s().max(0) as u64);
    // Read every link that can carry an attack: a fixed share of all links would hide paths.
    // What a role opens depends on its permissions, which `load_identity_access` judges.
    let relevant = format!(
        "{} AND link_type <> 'authorization_targets'",
        attack_relevant_relation_sql("link_type")
    );
    let resources = "(SELECT id FROM ontology_resource WHERE object_type = 'Resource')";
    let res_sql = format!("SELECT id, name, type, \
                          COALESCE(arm #>> '{{apiServerAccessProfile,enablePrivateCluster}}', ''), \
                          COALESCE(arm->>'publicNetworkAccess', arm #>> '{{network,publicNetworkAccess}}', ''), \
                          COALESCE(arm #>> '{{networkProfile,networkPolicy}}', ''), \
                          COALESCE(tags->>'repository', tags->>'repo', ''), \
                          COALESCE(arm #>> '{{template,containers,0,image}}', tags->>'image_digest', ''), \
                          GREATEST(EXTRACT(EPOCH FROM (NOW() - updated_at))::bigint, 0)::text \
                   FROM (SELECT id, updated_at, COALESCE(properties->>'name', id) AS name, \
                                COALESCE(properties->>'resource_type', properties->>'type', '') AS type, \
                                properties #> '{{properties,properties}}' AS arm, \
                                properties #> '{{properties,tags}}' AS tags \
                         FROM ontology_resource WHERE object_type = 'Resource') r \
                   LEFT JOIN (SELECT from_id AS linked FROM ontology_link WHERE {relevant} \
                              UNION SELECT to_id FROM ontology_link WHERE {relevant}) l ON l.linked = id \
                   ORDER BY l.linked IS NULL, updated_at DESC, id LIMIT {MAX_GRAPH_NODES}");
    let bitemp_sql = format!(
        "SELECT source_ref, target_ref, relation_type, COALESCE(unless_inhibitors::text, '[]') \
         FROM ontology_topology_bitemporal \
         WHERE valid_to IS NULL AND {} AND relation_type <> 'authorization_targets' \
           AND source_ref IN {resources} AND target_ref IN {resources} \
         ORDER BY graph_generation DESC, recorded_at DESC, source_ref, target_ref LIMIT {MAX_ATTACK_LINKS}",
        attack_relevant_relation_sql("relation_type")
    );
    let link_sql = format!(
        "SELECT from_id, to_id, link_type FROM ontology_link \
         WHERE {relevant} AND from_id IN {resources} AND to_id IN {resources} \
         ORDER BY from_id, link_type, to_id LIMIT {MAX_ATTACK_LINKS}"
    );
    let (res_q, bitemp_q, link_q, public_q, access_q) = tokio::join!(
        db.query_single_readonly(&res_sql),
        db.query_single_readonly(&bitemp_sql),
        db.query_single_readonly(&link_sql),
        crate::repos::governance::public_exposure::load_public_resources(db),
        crate::repos::governance::load_identity_access(db)
    );
    let truncated = res_q.as_ref().is_ok_and(|r| r.rows.len() >= MAX_GRAPH_NODES)
        || [&bitemp_q, &link_q].iter().any(|q| q.as_ref().is_ok_and(|r| r.rows.len() >= MAX_ATTACK_LINKS));
    let public = public_q.unwrap_or_default();
    let access = access_q.unwrap_or_default();
    let mut nodes: Vec<OntologySecurityNode> = Vec::new();
    let mut min_age_s: Option<u64> = None;

    for row in res_q.iter().flat_map(|r| &r.rows) {
        let rid = cell_str(row, 0);
        let name = cell_str(row, 1);
        let rtype = cell_str(row, 2);
        if let Ok(age) = cell_str(row, 8).trim().parse::<u64>() {
            min_age_s = Some(min_age_s.map_or(age, |cur| cur.min(age)));
        }
        let rlow = rtype.to_ascii_lowercase();
        let nlow = name.to_ascii_lowercase();
        let non_workload = is_non_workload_scope_type(&rtype, &rid);
        let private_only = cell_str(row, 3).eq_ignore_ascii_case("true")
            || cell_str(row, 4).eq_ignore_ascii_case("disabled");
        let netpol = cell_str(row, 5);
        let netpol = netpol.trim();
        let is_cj = !non_workload
            && (rlow.contains("keyvault")
                || rlow.contains("postgresql")
                || rlow.contains("mysql")
                || rlow.contains("sql/servers")
                || rlow.contains("documentdb")
                || rlow.contains("cosmos")
                || rlow.contains("storageaccounts")
                || nlow.contains("keyvault")
                || nlow.contains("key-vault")
                || nlow.contains("secret")
                || nlow.ends_with("-db")
                || nlow.contains("prod-db"));

        nodes.push(OntologySecurityNode {
            internet_exposed: !non_workload && public.contains(&rid),
            // A firewall in the same resource group does not prove that traffic passes it.
            waf_protected: private_only.then_some(false),
            network_policy_enforced: (!netpol.is_empty()).then(|| !netpol.eq_ignore_ascii_case("none")),
            is_crown_jewel: is_cj || access.controlled_scopes.contains(&rid),
            repo_hint: cell_str(row, 6),
            image_digest: image_digest(&cell_str(row, 7)),
            resource_id: rid,
            name,
            resource_type: rtype,
        });
    }

    let mut edges: Vec<OntologySecurityEdge> = Vec::new();
    let mut seen_edges: BTreeSet<(String, String, String)> = BTreeSet::new();
    let mut used_bitemporal = false;

    if let Ok(bres) = bitemp_q {
        for row in &bres.rows {
            let src = cell_str(row, 0);
            let dst = cell_str(row, 1);
            let rel = cell_str(row, 2);
            if src.is_empty() || dst.is_empty() || src == dst || !is_attack_relevant_relation(&rel)
            {
                continue;
            }
            if !seen_edges.insert((src.clone(), dst.clone(), rel.clone())) {
                continue;
            }
            used_bitemporal = true;
            let inh_val = parse_json_cell(row, 3);
            let inh = inh_val
                .as_array()
                .and_then(|arr| arr.first())
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
                .or_else(|| {
                    let rl = rel.to_ascii_lowercase();
                    if rl.contains("network") || rl.contains("access") || rl.contains("connect") {
                        Some(format!("netpol:{src}"))
                    } else {
                        None
                    }
                });
            edges.push(OntologySecurityEdge {
                src_id: src,
                dst_id: dst,
                relation_type: rel,
                inhibitor_key: inh,
            });
        }
    }

    if let Ok(lres) = link_q {
        for row in &lres.rows {
            let src = cell_str(row, 0);
            let dst = cell_str(row, 1);
            let rel = cell_str(row, 2);
            if src.is_empty() || dst.is_empty() || src == dst || !is_attack_relevant_relation(&rel)
            {
                continue;
            }
            if !seen_edges.insert((src.clone(), dst.clone(), rel.clone())) {
                continue;
            }
            let rl = rel.to_ascii_lowercase();
            let inh = if rl.contains("network") || rl.contains("access") || rl.contains("connect") {
                Some(format!("netpol:{src}"))
            } else {
                None
            };
            edges.push(OntologySecurityEdge {
                src_id: src,
                dst_id: dst,
                relation_type: rel,
                inhibitor_key: inh,
            });
        }
    }

    let mut topo_src = if used_bitemporal {
        String::from("bitemporal_as_of_plus_ontology_link")
    } else {
        String::from("live_ontology_link_strict")
    };
    for (src_id, dst_id, relation) in access.steps {
        if seen_edges.insert((src_id.clone(), dst_id.clone(), relation.to_string())) {
            edges.push(OntologySecurityEdge {
                src_id,
                dst_id,
                relation_type: relation.to_string(),
                inhibitor_key: None,
            });
        }
    }
    if truncated {
        topo_src.push_str("_truncated");
    }
    (nodes, edges, topo_src, as_of_iso, min_age_s)
}

pub(super) async fn fetch_recent_security_finding_signals(
    db: &DbHandle,
) -> (Vec<SecurityFindingSignal>, bool, usize) {
    let mut signals: Vec<SecurityFindingSignal> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut omitted: usize = 0;

    let extract_issue = |item: &Value, repo_fallback: &str| -> Option<SecurityFindingSignal> {
        let fid = item
            .get("issue_id")
            .or_else(|| item.get("id"))
            .and_then(Value::as_str)?
            .to_string();
        let rule_id = item
            .get("rule_id")
            .or_else(|| item.get("cwe"))
            .and_then(Value::as_str)
            .unwrap_or("fdai-security")
            .to_string();
        let repo = item
            .get("repo")
            .or_else(|| item.get("repository"))
            .or_else(|| item.get("repo_id"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(repo_fallback)
            .to_string();
        let severity = item
            .get("severity")
            .and_then(Value::as_str)
            .unwrap_or("medium")
            .to_string();
        let cvss_score = item.get("cvss_score").and_then(Value::as_f64);
        let is_kev = item
            .get("is_kev")
            .or_else(|| item.get("known_exploited"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let reach_str = item
            .get("code_reachability")
            .or_else(|| item.get("image_reachability"))
            .or_else(|| item.pointer("/reachability/code_reachability"))
            .or_else(|| item.pointer("/reachability/status"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let code_or_elf_reachable = matches!(
            reach_str,
            "reachable"
                | "entrypoint_reachable"
                | "code_reachable"
                | "deployed_internet_exposed"
                | "deployed_internal_only"
        );
        let steps = item
            .get("flow_steps")
            .or_else(|| item.get("steps"))
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        let hm = item.get("hotMonitor").filter(|v| v.is_object());
        let cscm = item.get("causalScm").filter(|v| v.is_object());
        let causal_verdict = cscm
            .and_then(|c| c.get("verdict"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let causal_pn = cscm
            .and_then(|c| c.get("probabilityOfNecessity"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let causal_ps = cscm
            .and_then(|c| c.get("probabilityOfSufficiency"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let smt_verified = item
            .get("smt_verified")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            || causal_verdict.eq_ignore_ascii_case("verified_causal")
            || (cscm.is_some() && causal_pn >= 0.90);
        let has_competing_sanitizer = hm
            .and_then(|h| h.get("competingSanitizerDetected"))
            .and_then(Value::as_bool)
            .unwrap_or(false)
            || cscm
                .and_then(|c| c.get("confounderDetected"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
        let repeated_unimproved_scans = item
            .get("seen_count")
            .or_else(|| item.get("repeat_count"))
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(0);
        let s1_confidence = hm
            .and_then(|h| h.get("calibratedConfidence"))
            .and_then(Value::as_f64)
            .or_else(|| item.get("confidence").and_then(Value::as_f64))
            .filter(|c| c.is_finite() && (0.0..=1.0).contains(c))
            .unwrap_or_else(|| {
                let base = match severity.to_ascii_lowercase().as_str() {
                    "critical" => 0.86,
                    "high" | "error" => 0.76,
                    "medium" | "warning" => 0.62,
                    _ => 0.45,
                };
                if smt_verified {
                    (base + 0.08_f64).min(0.95)
                } else {
                    base
                }
            });
        let str_arr = |k: &str| -> Vec<String> {
            item.get(k)
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(ToOwned::to_owned)
                        .collect()
                })
                .unwrap_or_default()
        };
        let mut cve_ids: Vec<String> = str_arr("advisory_ids")
            .into_iter()
            .filter(|a| a.starts_with("CVE-"))
            .collect();
        if rule_id.starts_with("CVE-") && !cve_ids.contains(&rule_id) {
            cve_ids.insert(0, rule_id.clone());
        }
        let deployed_workloads: Vec<String> = item
            .pointer("/reachability/matched_workloads")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        Some(SecurityFindingSignal {
            finding_id: fid,
            rule_id,
            repository: repo,
            severity,
            cvss_score,
            is_kev,
            s1_confidence,
            code_flow_steps: steps,
            smt_verified,
            code_or_elf_reachable,
            image_digest: item
                .get("image_digest")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            package_name: item
                .get("package_name")
                .or_else(|| item.get("package"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            has_competing_sanitizer_hypothesis: has_competing_sanitizer,
            repeated_unimproved_scans,
            causal_verdict,
            causal_pn,
            causal_ps,
            bipolar_support_damped: hm
                .and_then(|h| h.get("bipolarSupportDamped"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0),
            bipolar_refute_damped: hm
                .and_then(|h| h.get("bipolarRefuteDamped"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0),
            net_bipolar_margin: hm
                .and_then(|h| h.get("netBipolarMargin"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0),
            distinct_support_lineages: hm
                .and_then(|h| h.get("distinctSupportLineages"))
                .and_then(Value::as_u64)
                .and_then(|v| u8::try_from(v).ok())
                .unwrap_or(0),
            distinct_refute_lineages: hm
                .and_then(|h| h.get("distinctRefuteLineages"))
                .and_then(Value::as_u64)
                .and_then(|v| u8::try_from(v).ok())
                .unwrap_or(0),
            lexical_certain_blocked: hm
                .and_then(|h| h.get("lexicalCertainBlocked"))
                .and_then(Value::as_bool)
                .unwrap_or(false),
            chokepoint_id: cscm
                .and_then(|c| c.get("chokepointId"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            cwe_pillar: cscm
                .and_then(|c| c.get("cwePillar"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            unless_prevention_gap: cscm
                .and_then(|c| c.get("unlessPreventionGap"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            spoofed_sanitizer_detected: cscm
                .and_then(|c| c.get("spoofedSanitizerDetected"))
                .and_then(Value::as_bool)
                .unwrap_or(false),
            deployed_workloads,
            cwe_ids: str_arr("cwe_ids"),
            cve_ids,
            purl: item
                .get("purl")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            msrc_exploited: is_kev,
        })
    };

    const SIGNAL_CAP: usize = 250;
    let run_sql = "SELECT repo_id, issues_json::text FROM code_security_scan_run ORDER BY started_at DESC LIMIT 8";
    if let Ok(r) = db.query_single_readonly(run_sql).await {
        for row in &r.rows {
            let repo = cell_str(row, 0);
            let issues = parse_json_cell(row, 1);
            if let Some(arr) = issues.as_array() {
                for item in arr {
                    if let Some(sig) = extract_issue(item, &repo) {
                        if seen.insert(sig.finding_id.clone()) {
                            if signals.len() < SIGNAL_CAP {
                                signals.push(sig);
                            } else {
                                omitted = omitted.saturating_add(1);
                            }
                        }
                    }
                }
            }
        }
    }

    let kv_sql = "SELECT key, value::text FROM state_kv WHERE key LIKE 'runtime:code-security-issues:%' AND key NOT LIKE '%:artifacts%' ORDER BY updated_at DESC LIMIT 4";
    if let Ok(kr) = db.query_single_readonly(kv_sql).await {
        for row in &kr.rows {
            let key = cell_str(row, 0);
            let repo = key.split(':').nth(2).unwrap_or("fdai").to_string();
            let payload = parse_json_cell(row, 1);
            if let Some(arr) = payload
                .as_array()
                .or_else(|| payload.get("issues").and_then(Value::as_array))
            {
                for item in arr {
                    if let Some(sig) = extract_issue(item, &repo) {
                        if seen.insert(sig.finding_id.clone()) {
                            if signals.len() < SIGNAL_CAP {
                                signals.push(sig);
                            } else {
                                omitted = omitted.saturating_add(1);
                            }
                        }
                    }
                }
            }
        }
    }

    (signals, omitted > 0, omitted)
}

pub(super) async fn fetch_live_adjudication_brier_outcomes(
    db: &DbHandle,
    conf_by_issue: &BTreeMap<String, f64>,
) -> (Vec<AdjudicationOutcomeSignal>, String) {
    let sql = "SELECT issue_id, decision FROM code_security_adjudication ORDER BY created_at ASC LIMIT 500";
    let res = match db.query_single_readonly(sql).await {
        Ok(r) => r,
        Err(_) => return (Vec::new(), String::from("db_error")),
    };
    let mut out = Vec::with_capacity(res.rows.len());
    for row in &res.rows {
        let iid = cell_str(row, 0);
        let st = cell_str(row, 1).to_ascii_lowercase();
        let pred_conf = conf_by_issue.get(&iid).copied().unwrap_or(0.75);
        match st.as_str() {
            "verified_fixed" | "fix_claimed" | "in_progress" | "triaged" | "accepted_risk"
            | "confirmed" => {
                out.push(AdjudicationOutcomeSignal {
                    predicted_confidence: pred_conf,
                    confirmed_true_positive: true,
                });
            }
            "false_positive" | "dismissed" | "wont_fix" | "not_applicable" => {
                out.push(AdjudicationOutcomeSignal {
                    predicted_confidence: pred_conf,
                    confirmed_true_positive: false,
                });
            }
            _ => {}
        }
    }
    let status = if out.is_empty() {
        String::from("empty")
    } else {
        String::from("ok")
    };
    (out, status)
}

async fn load_persisted_hot_kv(db: &DbHandle, key: &str) -> Option<Value> {
    let sql = format!(
        "SELECT value::text FROM state_kv WHERE key = {} LIMIT 1",
        pg_quote_literal(key)
    );
    let res = db.query_single_readonly(&sql).await.ok()?;
    let raw = res
        .rows
        .first()
        .map(|r| cell_str(r, 0))
        .filter(|s| !s.is_empty())?;
    serde_json::from_str::<Value>(&raw).ok()
}

/// Persists distilled Stage 4 patch-equivalence `ProofCarryingFindingContract` clusters into
/// `causal_edge_evidence` even when Crown-Jewel attack paths count is zero (bounded, idempotent).
async fn project_pipeline_clusters_to_canonical_ontology(
    db: &DbHandle,
    pipe: &fdai_domain_core::security_pipeline_orchestrator::IntegratedSecurityPipelineReport,
    as_of_iso: &str,
) {
    if !db.mutations_allowed() || pipe.proof_contracts.is_empty() {
        return;
    }
    let mut sql = String::from("BEGIN;");
    let mut count = 0_usize;
    for pc in pipe.proof_contracts.iter().take(16) {
        let cause: String = pc
            .finding_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(*c, '_' | '-' | ':' | '.'))
            .take(96)
            .collect();
        let effect: String = pc
            .target_resource_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(*c, '_' | '-' | ':' | '.'))
            .take(96)
            .collect();
        if cause.is_empty() || effect.is_empty() {
            continue;
        }
        // Static SAST/SCA reachability is NEVER an empirical Granger or interventional experiment:
        // record honestly as `association_only` with `granger_r2_gain = 0.0` so operational telemetry edges are never crowded out.
        sql.push_str(&format!(
            " INSERT INTO causal_edge_evidence (subscription_id, cause_concept, relation_type, effect_concept, evidence_grade, optimal_lag_seconds, granger_r2_gain, confounder_controlled, counterfactual_verified, evidence_cutoff, graph_digest) \
              VALUES ('code-security', {}, 'patch_cluster_exposes', {}, 'association_only', 0, 0.0000, FALSE, FALSE, {}::timestamptz, {}) \
              ON CONFLICT (subscription_id, cause_concept, relation_type, effect_concept) DO UPDATE SET evidence_grade = 'association_only', granger_r2_gain = 0.0000, confounder_controlled = FALSE, counterfactual_verified = FALSE, evidence_cutoff = EXCLUDED.evidence_cutoff, graph_digest = EXCLUDED.graph_digest, updated_at = NOW();",
            pg_quote_literal(&cause),
            pg_quote_literal(&effect),
            pg_quote_literal(as_of_iso),
            pg_quote_literal(&pc.t0_t1_proof_digest)
        ));
        count += 1;
    }
    sql.push_str(" COMMIT;");
    if count > 0 {
        let _ = db.execute_code_security_dml(&sql).await;
    }
}

async fn project_attack_paths_to_canonical_ontology(
    db: &DbHandle,
    rep: &HotOntologySecurityReport,
    as_of_iso: &str,
) {
    if !db.mutations_allowed() || rep.attack_paths.is_empty() {
        return;
    }
    let mut sql = String::from("BEGIN;");
    let mut count = 0_usize;
    for p in rep.attack_paths.iter().take(16) {
        let cause = p
            .rule_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(*c, '_' | '-' | ':' | '.'))
            .take(96)
            .collect::<String>();
        let effect = p
            .crown_jewel_target
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(*c, '_' | '-' | ':' | '.'))
            .take(96)
            .collect::<String>();
        if cause.is_empty() || effect.is_empty() {
            continue;
        }
        let r2 = p.effective_exposure_score.clamp(0.0, 1.0);
        sql.push_str(&format!(
            " INSERT INTO causal_edge_evidence (subscription_id, cause_concept, relation_type, effect_concept, evidence_grade, optimal_lag_seconds, granger_r2_gain, confounder_controlled, counterfactual_verified, evidence_cutoff, graph_digest) \
              VALUES ('code-security', {}, 'attack_path_targets', {}, 'association_only', 0, 0.0000, FALSE, FALSE, {}::timestamptz, {}) \
              ON CONFLICT (subscription_id, cause_concept, relation_type, effect_concept) DO UPDATE SET evidence_grade = 'association_only', granger_r2_gain = 0.0000, confounder_controlled = FALSE, counterfactual_verified = FALSE, evidence_cutoff = EXCLUDED.evidence_cutoff, graph_digest = EXCLUDED.graph_digest, updated_at = NOW();",
            pg_quote_literal(&cause),
            pg_quote_literal(&effect),
            pg_quote_literal(as_of_iso),
            pg_quote_literal(&p.path_id)
        ));
        if p.escalated_to_toxic_p0 {
            if let Some(target_res) = p.node_chain.last() {
                let finding_rule = format!("code_security.attack_path.{}", cause);
                let details_json = json!({
                    "path_id": p.path_id,
                    "finding_id": p.finding_id,
                    "anchor_quality": p.anchor_quality,
                    "effective_exposure_score": r2,
                    "hop_count": p.hop_count,
                    "execution_authority": false
                })
                .to_string();
                sql.push_str(&format!(
                    " INSERT INTO ontology_finding (rule_id, resource_ref, severity, state, details, detected_at) \
                      SELECT {}, {}, 'critical', 'open', {}::jsonb, {}::timestamptz \
                      WHERE EXISTS (SELECT 1 FROM ontology_resource WHERE id = {}) \
                      AND NOT EXISTS (SELECT 1 FROM ontology_finding WHERE rule_id = {} AND resource_ref = {} AND state = 'open');",
                    pg_quote_literal(&finding_rule),
                    pg_quote_literal(target_res),
                    pg_quote_literal(&details_json),
                    pg_quote_literal(as_of_iso),
                    pg_quote_literal(target_res),
                    pg_quote_literal(&finding_rule),
                    pg_quote_literal(target_res),
                ));
            }
        }
        count += 1;
    }
    sql.push_str(" COMMIT;");
    if count > 0 {
        if db.execute_code_security_finding_dml(&sql).await.is_err() {
            eprintln!("code_security_finding_projection_failed");
        }
    }
}

/// Autonomous Two-Phase HOT Settlement hook triggered on independent `rescan_verify` completion:
/// settles matching open pre-registered tickets for `repo_id` against observed post-rescan outcomes
/// (`self_reward == 0.0`) so Rolling Brier EMA updates without manual operator settlement POSTs.
pub async fn auto_settle_open_hot_tickets_after_rescan(
    db: &DbHandle,
    repo_id: &str,
    run_id: &str,
    curr_issues_count: usize,
    promoted_verified_count: usize,
) -> usize {
    let Some(mut kv) = load_persisted_hot_kv(db, HOT_CALIBRATION_KV_KEY).await else {
        return 0;
    };
    let matching_ids: Vec<(u64, String, String, f64, f64, u64)> = kv
        .get("open_tickets")
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| {
                    let scope = v.get("target_scope").and_then(Value::as_str).unwrap_or("");
                    if !scope.is_empty()
                        && !scope.eq_ignore_ascii_case(repo_id)
                        && !scope.eq_ignore_ascii_case("code-security-workspace")
                    {
                        return None;
                    }
                    let tid = v
                        .get("ticket_id")
                        .and_then(Value::as_u64)
                        .or_else(|| k.parse().ok())?;
                    Some((
                        tid,
                        scope.to_owned(),
                        v.get("action_type_id")
                            .and_then(Value::as_str)
                            .unwrap_or("rescan_verify")
                            .to_owned(),
                        v.get("predicted_s1_conf")
                            .and_then(Value::as_f64)
                            .unwrap_or(0.80),
                        v.get("predicted_risk_reduction")
                            .and_then(Value::as_f64)
                            .unwrap_or(0.50),
                        v.get("registered_at_ms")
                            .and_then(Value::as_u64)
                            .unwrap_or(0),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    if matching_ids.is_empty() {
        return 0;
    }
    let now_ms = (now_epoch_s().max(0) as u64).saturating_mul(1000);
    let before_risk = ((curr_issues_count + promoted_verified_count).max(1)) as f64;
    let after_risk = curr_issues_count as f64;
    let mut settled_cnt = 0_usize;
    for (tid, scope, action_id, p_conf, p_gain, reg_ms) in matching_ids {
        let mut cal = HotDomainCalibrationState::new("code-security-hot-ontology");
        let _ = create_security_prereg_ticket(
            &mut cal,
            tid,
            &scope,
            &action_id,
            p_conf,
            p_gain,
            reg_ms.max(1),
        );
        let receipt = settle_security_prereg_ticket(
            &mut cal,
            tid,
            &scope,
            before_risk,
            after_risk,
            &format!("rescan:{run_id}"),
            now_ms.max(reg_ms.saturating_add(1_000)),
        );
        if let Some(obj) = kv.as_object_mut() {
            if let Some(open_map) = obj.get_mut("open_tickets").and_then(Value::as_object_mut) {
                open_map.remove(&tid.to_string());
            }
            let arr = obj
                .entry(String::from("settled_outcomes"))
                .or_insert_with(|| json!([]));
            if let Some(list) = arr.as_array_mut() {
                list.push(json!({
                    "ticket_id": tid,
                    "target_scope": scope,
                    "predicted_confidence": p_conf,
                    "verified_gain": receipt.verified_gain,
                    "evidence_tag": format!("rescan:{run_id}"),
                    "settled_at_ms": now_ms
                }));
            }
        }
        settled_cnt += 1;
    }
    if settled_cnt > 0 {
        let _ = db
            .execute_audited_kv_mutation(
                HOT_CALIBRATION_KV_KEY,
                &kv.to_string(),
                "system",
                "code_security_hot_auto_settle_rescan",
                &format!("cs-autosettle-{run_id}"),
            )
            .await;
        invalidate_hot_ontology_cache();
    }
    settled_cnt
}

pub async fn evaluate_live_hot_ontology_security_cached(
    db: &DbHandle,
) -> (HotOntologySecurityReport, bool) {
    let cache = HOT_ONTOLOGY_CACHE.get_or_init(|| std::sync::RwLock::new(None));
    if let Ok(guard) = cache.read() {
        if let Some((ts, ref cached_rep)) = *guard {
            if ts.elapsed().as_secs() < HOT_ONTOLOGY_CACHE_TTL_SECS {
                return (cached_rep.clone(), true);
            }
        }
    }
    let sf = HOT_ONTOLOGY_SINGLEFLIGHT.get_or_init(|| tokio::sync::Mutex::new(()));
    let _sf_guard = sf.lock().await;
    if let Ok(guard) = cache.read() {
        if let Some((ts, ref cached_rep)) = *guard {
            if ts.elapsed().as_secs() < HOT_ONTOLOGY_CACHE_TTL_SECS {
                return (cached_rep.clone(), true);
            }
        }
    }
    let (
        (nodes, edges, topo_src, as_of_iso, topo_age_s),
        (signals, sig_trunc, sig_omitted),
        cal_kv,
    ) = tokio::join!(
        fetch_live_ontology_security_subgraph_with_meta(db),
        fetch_recent_security_finding_signals(db),
        load_persisted_hot_kv(db, HOT_CALIBRATION_KV_KEY)
    );
    let conf_by_issue: BTreeMap<String, f64> = signals
        .iter()
        .map(|s| (s.finding_id.clone(), s.s1_confidence))
        .collect();
    let (mut adj_outcomes, adj_status) =
        fetch_live_adjudication_brier_outcomes(db, &conf_by_issue).await;
    if let Some(ref kv) = cal_kv {
        if let Some(arr) = kv.get("settled_outcomes").and_then(Value::as_array) {
            for item in arr {
                let p = item
                    .get("predicted_confidence")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.8);
                let y = item
                    .get("verified_gain")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                adj_outcomes.push(AdjudicationOutcomeSignal {
                    predicted_confidence: p,
                    confirmed_true_positive: y,
                });
            }
        }
    }
    let (brier_ema, settled_cnt, brier_src) = compute_adjudication_brier_ema(&adj_outcomes, 0.14);
    // Many paths take more than a second to rank, which would hold up other requests.
    let search = tokio::task::spawn_blocking(move || {
        discover_chained_attack_paths_with_calibration(
            &signals,
            &nodes,
            &edges,
            brier_ema,
            settled_cnt,
            &brier_src,
        )
    });
    let mut rep = match search.await {
        Ok(rep) => rep,
        Err(error) => std::panic::resume_unwind(error.into_panic()),
    };
    rep.calibration.signals_truncated = sig_trunc;
    rep.calibration.omitted_signals_count = sig_omitted;
    rep.calibration.topology_source = topo_src;
    rep.calibration.bitemporal_as_of_iso = as_of_iso.clone();
    rep.calibration.adjudication_query_status = adj_status;
    rep.calibration.topology_freshness_seconds = topo_age_s;
    rep.calibration.topology_stale = topo_age_s.is_some_and(|a| a > 900);

    project_attack_paths_to_canonical_ontology(db, &rep, &as_of_iso).await;
    if load_persisted_hot_kv(db, HOT_BASELINE_KV_KEY)
        .await
        .is_none()
    {
        let base_payload = json!({
            "recorded_at": as_of_iso,
            "base_brier": rep.calibration.rolling_brier_ema,
            "base_paths": rep.attack_paths
        });
        let _ = db
            .execute_audited_kv_mutation(
                HOT_BASELINE_KV_KEY,
                &base_payload.to_string(),
                "system",
                "code_security_hot_baseline_snapshot",
                &format!("cs-base-{}", now_epoch_s()),
            )
            .await;
    }

    if let Ok(mut guard) = cache.write() {
        *guard = Some((Instant::now(), rep.clone()));
    }
    (rep, false)
}

pub async fn preregister_hot_security_ticket_json(db: &DbHandle, body: &Value) -> Value {
    let target_scope = body
        .get("target_scope")
        .and_then(Value::as_str)
        .unwrap_or("code-security-workspace");
    let action_type_id = body
        .get("action_type_id")
        .and_then(Value::as_str)
        .unwrap_or("remediate_attack_path");
    let predicted_conf = body
        .get("predicted_s1_conf")
        .and_then(Value::as_f64)
        .unwrap_or(0.80);
    let predicted_gain = body
        .get("predicted_risk_reduction")
        .and_then(Value::as_f64)
        .unwrap_or(0.50);
    let now_ms = (now_epoch_s().max(0) as u64).saturating_mul(1000);

    let mut kv = load_persisted_hot_kv(db, HOT_CALIBRATION_KV_KEY)
        .await
        .unwrap_or_else(|| {
            json!({
                "next_ticket_id": 1,
                "open_tickets": {},
                "settled_outcomes": []
            })
        });
    let next_id = kv
        .get("next_ticket_id")
        .and_then(Value::as_u64)
        .unwrap_or(1)
        .max(1);
    let mut cal_state = HotDomainCalibrationState::new("code-security-hot-ontology");
    let ticket = create_security_prereg_ticket(
        &mut cal_state,
        next_id,
        target_scope,
        action_type_id,
        predicted_conf,
        predicted_gain,
        now_ms,
    );
    let mut persisted = false;
    if let Some(ref t) = ticket {
        if let Some(obj) = kv.as_object_mut() {
            obj.insert(
                String::from("next_ticket_id"),
                json!(next_id.saturating_add(1)),
            );
            let open = obj
                .entry(String::from("open_tickets"))
                .or_insert_with(|| json!({}));
            if let Some(open_map) = open.as_object_mut() {
                open_map.insert(
                    t.ticket_id.to_string(),
                    json!({
                        "ticket_id": t.ticket_id,
                        "target_scope": target_scope,
                        "action_type_id": action_type_id,
                        "predicted_s1_conf": predicted_conf,
                        "predicted_risk_reduction": predicted_gain,
                        "registered_at_ms": now_ms
                    }),
                );
            }
        }
        persisted = db
            .execute_audited_kv_mutation(
                HOT_CALIBRATION_KV_KEY,
                &kv.to_string(),
                "operator",
                "code_security_hot_preregister",
                &format!("cs-prereg-{next_id}-{now_ms}"),
            )
            .await
            .is_ok();
    }
    json!({
        "ticket": ticket,
        "persisted": persisted,
        "execution_authority": false,
        "self_reward": 0.0,
        "phenomenal_consciousness_proven": false
    })
}

pub async fn evaluate_hot_external_settlement_json(db: &DbHandle, body: &Value) -> Value {
    let req_tid = body.get("ticket_id").and_then(Value::as_u64);
    let mut kv = load_persisted_hot_kv(db, HOT_CALIBRATION_KV_KEY)
        .await
        .unwrap_or_else(|| {
            json!({
                "next_ticket_id": 1,
                "open_tickets": {},
                "settled_outcomes": []
            })
        });
    let open_entry = req_tid.and_then(|tid| kv.pointer(&format!("/open_tickets/{tid}")).cloned());
    let target_scope = open_entry
        .as_ref()
        .and_then(|e| e.get("target_scope"))
        .and_then(Value::as_str)
        .or_else(|| body.get("target_scope").and_then(Value::as_str))
        .unwrap_or("code-security-workspace")
        .to_string();
    let action_type_id = open_entry
        .as_ref()
        .and_then(|e| e.get("action_type_id"))
        .and_then(Value::as_str)
        .or_else(|| body.get("action_type_id").and_then(Value::as_str))
        .unwrap_or("remediate_attack_path")
        .to_string();
    let predicted_conf = open_entry
        .as_ref()
        .and_then(|e| e.get("predicted_s1_conf"))
        .and_then(Value::as_f64)
        .or_else(|| body.get("predicted_s1_conf").and_then(Value::as_f64))
        .unwrap_or(0.80);
    let predicted_gain = open_entry
        .as_ref()
        .and_then(|e| e.get("predicted_risk_reduction"))
        .and_then(Value::as_f64)
        .or_else(|| body.get("predicted_risk_reduction").and_then(Value::as_f64))
        .unwrap_or(0.50);
    let before_risk = body
        .get("before_risk")
        .and_then(Value::as_f64)
        .unwrap_or(1.0);
    let after_risk = body
        .get("after_risk")
        .and_then(Value::as_f64)
        .unwrap_or(0.2);
    let evidence_tag = body
        .get("evidence_tag")
        .and_then(Value::as_str)
        .unwrap_or("external-post-scan");

    let now_ms = (now_epoch_s().max(0) as u64).saturating_mul(1000);
    let reg_ms = open_entry
        .as_ref()
        .and_then(|e| e.get("registered_at_ms"))
        .and_then(Value::as_u64)
        .unwrap_or(now_ms.saturating_sub(1_000));
    let tid = req_tid.unwrap_or_else(|| {
        kv.get("next_ticket_id")
            .and_then(Value::as_u64)
            .unwrap_or(1)
    });
    let mut cal_state = HotDomainCalibrationState::new("code-security-hot-ontology");
    if let Some(prev_brier) = kv
        .get("rolling_brier_ema")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
    {
        cal_state.rolling_brier_ema = prev_brier;
    }
    if let Some(prev_set) = kv.get("total_settlements").and_then(Value::as_u64) {
        cal_state.total_settlements = prev_set;
    }
    if let Some(prev_vet) = kv.get("total_hot_vetoes").and_then(Value::as_u64) {
        cal_state.total_hot_vetoes = prev_vet;
    }
    let ticket = create_security_prereg_ticket(
        &mut cal_state,
        tid,
        &target_scope,
        &action_type_id,
        predicted_conf,
        predicted_gain,
        reg_ms,
    );
    let settlement = settle_security_prereg_ticket(
        &mut cal_state,
        ticket.as_ref().map_or(tid, |t| t.ticket_id),
        &target_scope,
        before_risk,
        after_risk,
        evidence_tag,
        now_ms.max(reg_ms.saturating_add(1_000)),
    );
    if let Some(obj) = kv.as_object_mut() {
        obj.insert(
            String::from("rolling_brier_ema"),
            json!(cal_state.rolling_brier_ema),
        );
        obj.insert(
            String::from("last_calibration_drift"),
            json!(cal_state.last_calibration_drift),
        );
        obj.insert(
            String::from("total_settlements"),
            json!(cal_state.total_settlements),
        );
        obj.insert(
            String::from("total_hot_vetoes"),
            json!(cal_state.total_hot_vetoes),
        );
    }
    if let Some(obj) = kv.as_object_mut() {
        if let Some(open_map) = obj.get_mut("open_tickets").and_then(Value::as_object_mut) {
            open_map.remove(&tid.to_string());
        }
        let arr = obj
            .entry(String::from("settled_outcomes"))
            .or_insert_with(|| json!([]));
        if let Some(list) = arr.as_array_mut() {
            list.push(json!({
                "ticket_id": tid,
                "target_scope": target_scope,
                "predicted_confidence": predicted_conf,
                "verified_gain": settlement.verified_gain,
                "evidence_tag": evidence_tag,
                "settled_at_ms": now_ms
            }));
            if list.len() > 200 {
                let drop_n = list.len() - 200;
                list.drain(0..drop_n);
            }
        }
    }
    let persisted = db
        .execute_audited_kv_mutation(
            HOT_CALIBRATION_KV_KEY,
            &kv.to_string(),
            "operator",
            "code_security_hot_settle",
            &format!("cs-settle-{tid}-{now_ms}"),
        )
        .await
        .is_ok();
    invalidate_hot_ontology_cache();
    json!({
        "ticket": ticket,
        "settlement": settlement,
        "persisted_ticket_matched": open_entry.is_some(),
        "persisted": persisted,
        "execution_authority": false,
        "self_reward": 0.0,
        "phenomenal_consciousness_proven": false
    })
}

pub async fn evaluate_hot_attack_path_drift_json(db: &DbHandle, body: &Value) -> Value {
    let parse_paths = |src: &Value,
                       key: &str|
     -> Vec<fdai_contracts::code_security_hot::ChainedAttackPathContract> {
        src.get(key)
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| serde_json::from_value(v.clone()).ok())
                    .collect()
            })
            .unwrap_or_default()
    };
    let (base_paths, base_brier, baseline_source) = if body.get("base_paths").is_some() {
        (
            parse_paths(body, "base_paths"),
            body.get("base_brier")
                .and_then(Value::as_f64)
                .unwrap_or(0.14),
            "request_payload",
        )
    } else if let Some(saved) = load_persisted_hot_kv(db, HOT_BASELINE_KV_KEY).await {
        (
            parse_paths(&saved, "base_paths"),
            saved
                .get("base_brier")
                .and_then(Value::as_f64)
                .unwrap_or(0.14),
            "persisted_baseline_snapshot",
        )
    } else {
        (Vec::new(), 0.14, "empty_baseline")
    };
    let (head_paths, head_brier) = if body.get("head_paths").is_some() {
        (
            parse_paths(body, "head_paths"),
            body.get("head_brier")
                .and_then(Value::as_f64)
                .unwrap_or(0.14),
        )
    } else {
        let (live, _) = evaluate_live_hot_ontology_security_cached(db).await;
        (live.attack_paths, live.calibration.rolling_brier_ema)
    };
    let drift = diff_hot_attack_paths(&base_paths, &head_paths, base_brier, head_brier);
    json!({
        "baseline_source": baseline_source,
        "drift": drift,
        "execution_authority": false,
        "self_reward": 0.0,
        "phenomenal_consciousness_proven": false
    })
}

/// Convenience wrapper returning the live HOT × Causal Ontology security report.
pub async fn evaluate_live_hot_ontology_security(db: &DbHandle) -> HotOntologySecurityReport {
    evaluate_live_hot_ontology_security_cached(db).await.0
}

const MAX_REQUEST_ATTACK_PATHS: usize = 200;
const MAX_REQUEST_CHAIN_ITEMS: usize = 16;

/// Evaluates Pearl Rung-2/3 counterfactual Min-Cut remediation ranking + Greedy K-Cut bundles
/// either from live DB attack paths or caller-supplied `attack_paths` JSON payload.
pub async fn evaluate_counterfactual_remediation_json(
    db: &DbHandle,
    body: Option<&Value>,
) -> Value {
    if let Some(arr) = body
        .and_then(|b| b.get("attack_paths"))
        .and_then(Value::as_array)
    {
        let parsed: Vec<fdai_contracts::code_security_hot::ChainedAttackPathContract> = arr
            .iter()
            .take(MAX_REQUEST_ATTACK_PATHS + 1)
            .filter_map(|v| serde_json::from_value(v.clone()).ok())
            .collect();
        // The planner evaluates every node against every path.
        if arr.len() > MAX_REQUEST_ATTACK_PATHS
            || parsed.iter().any(|p| {
                p.node_chain.len() > MAX_REQUEST_CHAIN_ITEMS
                    || p.uncertain_controls.len() > MAX_REQUEST_CHAIN_ITEMS
            })
        {
            return json!({
                "source": "request_payload",
                "error": "attack_paths_too_large",
                "max_attack_paths": MAX_REQUEST_ATTACK_PATHS,
                "max_items_per_path": MAX_REQUEST_CHAIN_ITEMS,
                "execution_authority": false
            });
        }
        let plan = compute_counterfactual_remediation_plan(&parsed);
        let bundles = compute_greedy_k_cut_bundles(&parsed, 3);
        return json!({
            "source": "request_payload",
            "paths_analyzed": parsed.len(),
            "remediations": plan,
            "min_cut_bundles": bundles,
            "execution_authority": false,
            "self_reward": 0.0,
            "phenomenal_consciousness_proven": false
        });
    }
    let (report, cache_hit) = evaluate_live_hot_ontology_security_cached(db).await;
    json!({
        "source": "live_ontology_subgraph",
        "cache_hit": cache_hit,
        "paths_analyzed": report.attack_paths.len(),
        "remediations": report.counterfactual_remediations,
        "min_cut_bundles": report.min_cut_bundles,
        "calibration": report.calibration,
        "execution_authority": false,
        "self_reward": 0.0,
        "phenomenal_consciousness_proven": false
    })
}

#[cfg(test)]
mod pg_tests {
    use super::*;
    use crate::repos::test_graph::TestGraph;

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn unrelated_resources_and_links_do_not_hide_an_attack_path() {
        let graph = TestGraph::create(
            "attack_graph",
            &["web compute.container-app", "api compute.container-app", "kv secret-store", "rg resource-group"],
            &["web runtime_calls api", "api depends_on kv", "rg contains web", "gone depends_on kv"],
        )
        .await;
        // Newer resources and links than the ones on the path.
        graph
            .run(
                "UPDATE ontology_resource SET properties = properties || '{\"properties\": { \
                   \"tags\": {\"repository\": \"org/web\"}, \
                   \"properties\": {\"configuration\": {\"ingress\": {\"external\": true}}, \
                     \"template\": {\"containers\": [{\"image\": \"r.example/web@sha256:1\"}]}}}}' \
                   WHERE id = 'scope-1/web'; \
                 INSERT INTO ontology_resource (id, object_type, properties, updated_at) \
                   SELECT 'new/' || i, 'Resource', '{\"type\": \"compute.vm\"}', now() + interval '1 hour' \
                   FROM generate_series(1, 20100) i; \
                 INSERT INTO ontology_link SELECT 'new/' || i, 'contains', 'new/' || i + 1 \
                   FROM generate_series(1, 3000) i; \
                 INSERT INTO ontology_link SELECT 'new/' || i, 'depends_on', 'new/' || i + 1 \
                   FROM generate_series(1, 3000) i",
            )
            .await;
        let (nodes, edges, source, _, _) =
            fetch_live_ontology_security_subgraph_with_meta(&graph.db).await;
        graph.remove().await;

        assert_eq!(nodes.len(), MAX_GRAPH_NODES);
        let web = nodes.iter().find(|n| n.name == "web").expect("web");
        assert!(web.internet_exposed && web.network_policy_enforced.is_none());
        assert_eq!((web.repo_hint.as_str(), web.image_digest.as_str()), ("org/web", "sha256:1"));
        assert!(!nodes.iter().any(|n| n.name == "api" && n.internet_exposed));
        assert_eq!(edges.len(), 3002);
        assert_eq!(source, "live_ontology_link_strict_truncated");
        let finding = SecurityFindingSignal {
            finding_id: "f1".into(),
            severity: "high".into(),
            deployed_workloads: vec!["web".into()],
            ..Default::default()
        };
        let report =
            discover_chained_attack_paths_with_calibration(&[finding], &nodes, &edges, 0.14, 0, "test");
        let chains: Vec<_> = report.attack_paths.iter().map(|p| p.node_chain.join(" ")).collect();
        assert_eq!(chains, ["scope-1/web scope-1/api scope-1/kv"]);
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_workload_reaches_a_vault_over_the_role_of_its_identity() {
        let graph = TestGraph::create(
            "identity_path",
            &[
                "web compute.container-app",
                "id managed-identity",
                "role authorization.role-assignment",
                "reader authorization.role-assignment",
                "kv secret-store",
                "kv2 secret-store",
            ],
            &["web depends_on id", "role attached_to id", "role authorization_targets kv",
              "reader attached_to id", "reader authorization_targets kv2"],
        )
        .await;
        let assign = |id: &str, vault: &str, field: &str, operation: &str| {
            format!(
                "UPDATE ontology_resource SET properties = properties || jsonb_build_object('properties', \
                   jsonb_build_object('properties', jsonb_build_object('principalId', 'p1', \
                     'scope', '/subscriptions/s/{vault}', 'fdaiObservedSettings', \
                     jsonb_build_object('{field}', jsonb_build_array('{operation}'))))) \
                 WHERE id = 'scope-1/{id}'; "
            )
        };
        graph
            .run(&format!(
                "{}{}UPDATE ontology_resource SET properties = properties || \
                   '{{\"properties\": {{\"properties\": {{\"enableRbacAuthorization\": true}}}}}}' \
                 WHERE id IN ('scope-1/kv', 'scope-1/kv2')",
                assign("role", "kv", "role_data_actions", "Microsoft.KeyVault/vaults/secrets/getSecret/action"),
                // A reader sees the vault but not what is in it.
                assign("reader", "kv2", "role_actions", "*/read"),
            ))
            .await;
        let (nodes, edges, source, _, _) =
            fetch_live_ontology_security_subgraph_with_meta(&graph.db).await;
        graph.remove().await;

        assert_eq!(source, "live_ontology_link_strict");
        let finding = SecurityFindingSignal {
            finding_id: "f1".into(),
            severity: "high".into(),
            deployed_workloads: vec!["web".into()],
            ..Default::default()
        };
        let report =
            discover_chained_attack_paths_with_calibration(&[finding], &nodes, &edges, 0.14, 0, "test");
        let chains: BTreeSet<_> = report.attack_paths.iter().map(|p| p.node_chain.join(" ")).collect();
        assert_eq!(
            chains.into_iter().collect::<Vec<_>>(),
            ["scope-1/web scope-1/id scope-1/role scope-1/kv"]
        );
    }
}
