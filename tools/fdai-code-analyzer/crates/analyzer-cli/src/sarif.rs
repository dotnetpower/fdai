//! SARIF 2.1.0 Serializer with full `codeFlows` PathEvidence and Fail-Closed `coverage_limits`.

use std::collections::BTreeMap;

use analyzer_rules::{
    compute_cvss4_estimate, map_cwe_to_mitre_attack, AnalysisReport, AnalyzerFinding,
};
use analyzer_sca::{ScaFinding, ScaReport};
use serde_json::{json, Value};

fn build_code_flows(finding: &AnalyzerFinding) -> Value {
    let locations: Vec<Value> = finding
        .steps
        .iter()
        .enumerate()
        .map(|(idx, step)| {
            json!({
                "executionOrder": idx + 1,
                "location": {
                    "physicalLocation": {
                        "artifactLocation": { "uri": step.file },
                        "region": {
                            "startLine": step.line,
                            "startColumn": step.col,
                            "snippet": { "text": step.snippet }
                        }
                    },
                    "message": {
                        "text": format!("[{}:{}] {}", step.role, step.edge_kind, step.snippet)
                    }
                }
            })
        })
        .collect();

    json!([{
        "threadFlows": [{
            "locations": locations
        }]
    }])
}

/// Converts an `AnalysisReport` into standards-compliant SARIF 2.1.0 JSON.
#[cfg(test)]
#[must_use]
pub fn report_to_sarif(report: &AnalysisReport) -> Value {
    report_to_sarif_with_sca(report, None)
}

fn sca_level(sev: &str) -> &'static str {
    match sev {
        "critical" | "high" => "error",
        "medium" => "warning",
        _ => "note",
    }
}

fn build_sca_code_flows(f: &ScaFinding) -> Value {
    if f.reachable_sites.is_empty() {
        return Value::Array(Vec::new());
    }
    let mut locations: Vec<Value> = Vec::with_capacity(f.reachable_sites.len() + 1);
    locations.push(json!({
        "executionOrder": 1,
        "location": {
            "physicalLocation": {
                "artifactLocation": { "uri": f.lockfile_path },
                "region": { "startLine": f.lockfile_line.max(1) }
            },
            "message": {
                "text": format!("[source:lockfile] {}@{}", f.package_name, f.installed_version)
            }
        }
    }));
    for (idx, site) in f.reachable_sites.iter().enumerate() {
        locations.push(json!({
            "executionOrder": idx + 2,
            "location": {
                "physicalLocation": {
                    "artifactLocation": { "uri": site.file },
                    "region": {
                        "startLine": site.line.max(1),
                        "snippet": { "text": site.snippet }
                    }
                },
                "message": {
                    "text": format!("[sink:import] {}", site.snippet)
                }
            }
        }));
    }
    json!([{
        "threadFlows": [{
            "locations": locations
        }]
    }])
}

struct ScaRuleMeta<'a> {
    summary: &'a str,
    severity: &'a str,
    cvss: Option<f64>,
    cwes: &'a [String],
}

fn build_sca_run(sca: &ScaReport) -> Value {
    let mut rule_map: BTreeMap<&str, ScaRuleMeta<'_>> = BTreeMap::new();
    for f in &sca.findings {
        rule_map.entry(f.rule_id.as_str()).or_insert(ScaRuleMeta {
            summary: f.summary.as_str(),
            severity: f.severity.as_str(),
            cvss: f.cvss_score,
            cwes: f.cwe_ids.as_slice(),
        });
    }

    let rules_json: Vec<Value> = rule_map
        .into_iter()
        .map(|(rule_id, meta)| {
            let primary_cwe = meta.cwes.first().map_or("CWE-1395", String::as_str);
            let attck = map_cwe_to_mitre_attack(primary_cwe);
            let cvss4 = compute_cvss4_estimate(sca_level(meta.severity), primary_cwe);
            let mut tags = vec![
                String::from("security"),
                String::from("sca"),
                format!(
                    "external/mitre-attack/{}/{}",
                    attck.tactic_id.to_ascii_lowercase(),
                    attck.technique_id.to_ascii_lowercase()
                ),
            ];
            for cwe in meta.cwes {
                tags.push(format!("external/cwe/{}", cwe.to_ascii_lowercase()));
            }
            let sec_sev = meta.cvss.unwrap_or(cvss4.score);
            json!({
                "id": rule_id,
                "name": meta.summary,
                "shortDescription": { "text": meta.summary },
                "defaultConfiguration": { "level": sca_level(meta.severity) },
                "properties": {
                    "tags": tags,
                    "security-severity": format!("{sec_sev:.1}"),
                    "mitreAttack": {
                        "version": "16.0",
                        "tacticId": attck.tactic_id,
                        "techniqueId": attck.technique_id,
                        "techniqueName": attck.technique_name
                    },
                    "cvssV4": {
                        "score": sec_sev,
                        "rating": cvss4.rating,
                        "vector": cvss4.vector
                    }
                }
            })
        })
        .collect();

    let results_json: Vec<Value> = sca
        .findings
        .iter()
        .map(|f| {
            let reach_tag = f.code_reachability.as_str();
            let fix_note = f
                .fixed_version
                .as_deref()
                .map(|v| format!(" (fix: {v})"))
                .unwrap_or_default();
            let msg = format!(
                "{}: {} ({}) [{}]{} — {}",
                f.rule_id, f.package_name, f.installed_version, reach_tag, fix_note, f.summary
            );
            let primary_cwe = f.cwe_ids.first().map_or("CWE-1395", String::as_str);
            let attck = map_cwe_to_mitre_attack(primary_cwe);
            let cvss4 = compute_cvss4_estimate(sca_level(&f.severity), primary_cwe);
            let mut obj = json!({
                "ruleId": f.rule_id,
                "level": sca_level(&f.severity),
                "message": { "text": msg },
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": { "uri": f.lockfile_path },
                        "region": { "startLine": f.lockfile_line.max(1) }
                    }
                }],
                "properties": {
                    "weaknessClass": "vulnerable_dependency",
                    "severity": f.severity,
                    "cvssScore": f.cvss_score,
                    "mitreAttack": {
                        "version": "16.0",
                        "tacticId": attck.tactic_id,
                        "techniqueId": attck.technique_id,
                        "techniqueName": attck.technique_name
                    },
                    "cvssV4": {
                        "score": f.cvss_score.unwrap_or(cvss4.score),
                        "rating": cvss4.rating,
                        "vector": cvss4.vector
                    },
                    "packageName": f.package_name,
                    "installedVersion": f.installed_version,
                    "fixedVersion": f.fixed_version,
                    "purl": f.purl,
                    "ecosystem": f.ecosystem,
                    "advisoryIds": f.aliases,
                    "cwe": f.cwe_ids,
                    "direct": f.direct,
                    "codeReachability": reach_tag,
                    "kevExploited": f.is_kev,
                    "epssScore": f.epss_score,
                    "exploitabilityScore": f.exploitability_score,
                    "vexStatus": if reach_tag == "reachable" { "affected" } else { "not_affected" },
                    "priorityTier": if f.is_kev && reach_tag == "reachable" {
                        "P0-KEV-REACHABLE"
                    } else if reach_tag == "reachable" {
                        "P1-REACHABLE"
                    } else if f.direct {
                        "P2-DIRECT-UNUSED"
                    } else {
                        "P3-TRANSITIVE-UNREACHABLE"
                    }
                }
            });
            let cf = build_sca_code_flows(f);
            if cf.as_array().is_some_and(|a| !a.is_empty()) {
                if let Value::Object(ref mut m) = obj {
                    m.insert(String::from("codeFlows"), cf);
                }
            }
            obj
        })
        .collect();

    let notifications: Vec<Value> = sca
        .coverage_limits
        .iter()
        .map(|cl| {
            json!({
                "descriptor": { "id": cl.code },
                "level": "warning",
                "message": { "text": cl.detail }
            })
        })
        .collect();

    let sbom_sample: Vec<Value> = sca
        .sbom_components
        .iter()
        .take(500)
        .map(|c| {
            json!({
                "purl": c.purl,
                "name": c.name,
                "version": c.version,
                "ecosystem": c.ecosystem,
                "license_spdx": c.license_spdx,
                "license_forbidden": c.license_forbidden,
                "direct": c.direct,
                "vex_status": c.vex_status,
                "vulnerability_ids": c.vulnerability_ids
            })
        })
        .collect();

    json!({
        "tool": {
            "driver": {
                "name": "fdai-sca",
                "version": env!("CARGO_PKG_VERSION"),
                "informationUri": "https://github.com/dotnetpower/fdai",
                "rules": rules_json
            }
        },
        "invocations": [{
            "executionSuccessful": sca.osv_db_loaded,
            "toolExecutionNotifications": notifications,
            "properties": {
                "osvDbLoaded": sca.osv_db_loaded,
                "osvEcosystems": sca.osv_ecosystems,
                "osvAdvisoriesScanned": sca.osv_advisories_scanned,
                "lockfilesParsed": sca.lockfiles_parsed,
                "totalDependencies": sca.total_dependencies,
                "reachableFindingsCount": sca.reachable_findings_count,
                "elapsedMs": sca.elapsed_ms,
                "sbomComponents": sbom_sample
            }
        }],
        "results": results_json
    })
}

/// Converts an `AnalysisReport` plus optional `ScaReport` into a multi-run SARIF 2.1.0 document.
#[must_use]
pub fn report_to_sarif_with_sca(report: &AnalysisReport, sca: Option<&ScaReport>) -> Value {
    let mut rule_map: BTreeMap<&str, (&str, &str, &str)> = BTreeMap::new();
    for f in &report.findings {
        rule_map
            .entry(&f.rule_id)
            .or_insert((&f.cwe_id, &f.title, &f.severity));
    }

    let rules_json: Vec<Value> = rule_map
        .into_iter()
        .map(|(rule_id, (cwe_id, title, severity))| {
            let cwe_num = cwe_id.trim_start_matches("CWE-");
            let help_uri = format!("https://cwe.mitre.org/data/definitions/{cwe_num}.html");
            let attck = map_cwe_to_mitre_attack(cwe_id);
            let cvss4 = compute_cvss4_estimate(severity, cwe_id);
            json!({
                "id": rule_id,
                "name": title,
                "shortDescription": { "text": title },
                "helpUri": help_uri,
                "defaultConfiguration": { "level": severity },
                "properties": {
                    "tags": [
                        "security",
                        format!("external/cwe/{}", cwe_id.to_ascii_lowercase()),
                        format!("external/mitre-attack/{}/{}", attck.tactic_id.to_ascii_lowercase(), attck.technique_id.to_ascii_lowercase())
                    ],
                    "cwe": cwe_id,
                    "security-severity": format!("{:.1}", cvss4.score),
                    "mitreAttack": {
                        "version": "16.0",
                        "tacticId": attck.tactic_id,
                        "techniqueId": attck.technique_id,
                        "techniqueName": attck.technique_name
                    },
                    "cvssV4": {
                        "score": cvss4.score,
                        "rating": cvss4.rating,
                        "vector": cvss4.vector
                    }
                }
            })
        })
        .collect();

    let results_json: Vec<Value> = report
        .findings
        .iter()
        .map(|f| {
            let line_hash = analyzer_sca::osv::sha256_hex_bytes(
                format!("{}|{}|{}", f.rule_id, f.file, f.line).as_bytes(),
            );
            let fixes = if f.fix_summary.is_empty() {
                Value::Array(Vec::new())
            } else {
                json!([{
                    "description": {
                        "text": format!("{} Example: {}", f.fix_summary, f.fix_example)
                    }
                }])
            };
            let attck = map_cwe_to_mitre_attack(&f.cwe_id);
            let cvss4 = compute_cvss4_estimate(&f.severity, &f.cwe_id);
            json!({
                "ruleId": f.rule_id,
                "level": f.severity,
                "message": { "text": f.message },
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": { "uri": f.file },
                        "region": {
                            "startLine": f.line,
                            "startColumn": f.col
                        }
                    }
                }],
                "partialFingerprints": {
                    "primaryLocationLineHash": format!("{}:1", &line_hash[..16]),
                    "fdaiPathId": f.path_id,
                    "fdaiFindingId": f.finding_id
                },
                "codeFlows": build_code_flows(f),
                "fixes": fixes,
                "properties": {
                    "cwe": f.cwe_id,
                    "owaspTop10": f.owasp_top10,
                    "cweTop25Rank": f.cwe_top25_rank,
                    "securitySeverity": format!("{:.1}", cvss4.score),
                    "mitreAttack": {
                        "version": "16.0",
                        "tacticId": attck.tactic_id,
                        "techniqueId": attck.technique_id,
                        "techniqueName": attck.technique_name
                    },
                    "cvssV4": {
                        "score": cvss4.score,
                        "rating": cvss4.rating,
                        "vector": cvss4.vector
                    },
                    "fixSummary": f.fix_summary,
                    "fixExample": f.fix_example,
                    "hotMonitor": {
                        "fokScore": f.hot_meta.fok_score,
                        "edgeCompleteness": f.hot_meta.edge_completeness,
                        "totActive": f.hot_meta.tot_active,
                        "recommendedSweeps": f.hot_meta.recommended_sweeps,
                        "sweepsExecuted": f.hot_meta.sweeps_executed,
                        "totResweepCorroborated": f.hot_meta.tot_resweep_corroborated,
                        "competingSanitizerDetected": f.hot_meta.competing_sanitizer_detected,
                        "recurrentConvergence": f.hot_meta.recurrent_convergence,
                        "awarenessIgnited": f.hot_meta.awareness_ignited,
                        "misrepresentationBlocked": f.hot_meta.misrepresentation_blocked,
                        "calibratedConfidence": f.hot_meta.calibrated_confidence,
                        "receiptDigest": f.hot_meta.receipt_digest,
                        "executionAuthority": false,
                        "selfReward": 0.0,
                        "phenomenalConsciousnessProven": false
                    },
                    "language": f.language,
                    "pathId": f.path_id,
                    "stepCount": f.steps.len()
                },
                "fixes": [{
                    "description": {
                        "text": if f.fix_summary.is_empty() {
                            format!("Apply defense-in-depth remediation for {} ({})", f.rule_id, f.cwe_id)
                        } else {
                            format!("{} — Example: {}", f.fix_summary, f.fix_example)
                        }
                    },
                    "artifactChanges": [{
                        "artifactLocation": { "uri": f.file },
                        "replacements": [{
                            "deletedRegion": {
                                "startLine": f.line,
                                "startColumn": f.col
                            }
                        }]
                    }]
                }]
            })
        })
        .chain(report.suppressed_findings.iter().map(|s| {
            let line_hash = analyzer_sca::osv::sha256_hex_bytes(
                format!("{}|{}|{}", s.rule_id, s.file, s.line).as_bytes(),
            );
            json!({
                "ruleId": s.rule_id,
                "level": "note",
                "message": { "text": format!("[SUPPRESSED] {} ({}) — {}", s.rule_id, s.cwe_id, s.reason) },
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": { "uri": s.file },
                        "region": { "startLine": s.line }
                    }
                }],
                "partialFingerprints": {
                    "primaryLocationLineHash": format!("{}:1", &line_hash[..16]),
                    "fdaiFindingId": s.finding_id
                },
                "suppressions": [{
                    "kind": s.kind,
                    "status": "accepted",
                    "justification": s.reason
                }],
                "properties": {
                    "cwe": s.cwe_id,
                    "suppressed": true
                }
            })
        }))
        .collect();

    let notifications: Vec<Value> = report
        .coverage_limits
        .iter()
        .map(|cl| {
            json!({
                "descriptor": { "id": cl.code },
                "level": "warning",
                "message": { "text": cl.detail }
            })
        })
        .collect();

    let budget_exceeded = report
        .coverage_limits
        .iter()
        .any(|cl| cl.code.starts_with("budget."));
    let execution_ok = !budget_exceeded;

    let mut runs = vec![json!({
        "tool": {
            "driver": {
                "name": "fdai-code-analyzer",
                "version": "0.1.0",
                "informationUri": "https://github.com/dotnetpower/fdai",
                "rules": rules_json
            }
        },
        "invocations": [{
            "executionSuccessful": execution_ok,
            "toolExecutionNotifications": notifications,
            "properties": {
                "partialAnalysis": budget_exceeded,
                "edbDigest": report.edb_digest,
                "totalNodes": report.total_nodes,
                "totalEdges": report.total_edges,
                "totalFunctions": report.total_functions,
                "vetoedBySmtCount": report.vetoed_by_smt_count,
                "stage1PrunedAvgPct": report.stage1_pruned_avg_pct,
                "summaryCacheHits": report.summary_cache_hits,
                "summaryCacheMisses": report.summary_cache_misses,
                "peakRssBytes": report.peak_rss_bytes,
                "elapsedMs": report.elapsed_ms,
                "coverageLimitCount": report.coverage_limits.len(),
                "hotSummary": report.hot_summary
            }
        }],
        "results": results_json
    })];
    if let Some(sca_rep) = sca {
        runs.push(build_sca_run(sca_rep));
    }

    json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": runs
    })
}

fn xml_escape(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Serializes SAST + optional SCA findings into JUnit XML for CI/CD systems
/// (Azure DevOps, Jenkins, GitLab CI).
#[must_use]
pub fn report_to_junit_xml(report: &AnalysisReport, sca: Option<&ScaReport>) -> String {
    let sca_count = sca.map_or(0, |s| s.findings.len());
    let total = report.findings.len() + sca_count;
    let mut xml = String::with_capacity(2048);
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str(&format!(
        "<testsuites name=\"fdai-code-analyzer\" tests=\"{}\" failures=\"{total}\">\n",
        total.max(1)
    ));
    xml.push_str(&format!(
        "  <testsuite name=\"fdai-sast-sca\" tests=\"{}\" failures=\"{total}\">\n",
        total.max(1)
    ));
    if total == 0 {
        xml.push_str("    <testcase classname=\"fdai.security\" name=\"zero-findings-gate\" />\n");
    } else {
        for f in &report.findings {
            xml.push_str(&format!(
                "    <testcase classname=\"{}\" name=\"{}:{}:{}\">\n      <failure message=\"{}\" type=\"{}\">{}</failure>\n    </testcase>\n",
                xml_escape(&f.rule_id),
                xml_escape(&f.file),
                f.line,
                xml_escape(&f.cwe_id),
                xml_escape(&f.title),
                xml_escape(&f.severity),
                xml_escape(&format!("{} | Fix: {}", f.message, f.fix_summary))
            ));
        }
        if let Some(sca_rep) = sca {
            for f in &sca_rep.findings {
                let kev_tag = if f.is_kev { " [CISA-KEV]" } else { "" };
                xml.push_str(&format!(
                    "    <testcase classname=\"sca.{}\" name=\"{}@{}:{}\">\n      <failure message=\"{}{}\" type=\"{}\">{}</failure>\n    </testcase>\n",
                    xml_escape(&f.ecosystem),
                    xml_escape(&f.package_name),
                    xml_escape(&f.installed_version),
                    xml_escape(&f.rule_id),
                    xml_escape(&f.rule_id),
                    kev_tag,
                    xml_escape(&f.severity),
                    xml_escape(&f.summary)
                ));
            }
        }
    }
    xml.push_str("  </testsuite>\n</testsuites>\n");
    xml
}

/// Serializes SAST + optional SCA findings into a PR-ready Markdown Security Summary
/// including MITRE ATT&CK v16, CVSS v4.0, remediation guidance, and Fail-Closed `coverage_limits`.
#[must_use]
pub fn report_to_markdown_summary(report: &AnalysisReport, sca: Option<&ScaReport>) -> String {
    use std::fmt::Write as _;
    let mut md = String::with_capacity(2048);
    let err_cnt = report.findings.iter().filter(|f| f.severity == "error").count();
    let warn_cnt = report.findings.iter().filter(|f| f.severity == "warning").count();
    let sca_cnt = sca.map_or(0, |s| s.findings.len());
    let kev_cnt = sca.map_or(0, |s| s.findings.iter().filter(|f| f.is_kev).count());
    let penalty = err_cnt.saturating_mul(8)
        + warn_cnt.saturating_mul(2)
        + sca_cnt.saturating_mul(5)
        + kev_cnt.saturating_mul(15);
    let posture_score = 100_usize.saturating_sub(penalty);
    let posture_grade = match posture_score {
        95..=100 => "A+",
        90..=94 => "A",
        80..=89 => "B",
        70..=79 => "C",
        60..=69 => "D",
        _ => "F",
    };
    let _ = writeln!(md, "# FDAI Code Security Summary\n");
    let _ = writeln!(
        md,
        "- **Security Posture**: `{posture_grade}` (`{posture_score}/100`)"
    );
    let _ = writeln!(
        md,
        "- **SAST Findings**: `{}` (`error={err_cnt}`, `warning={warn_cnt}`, `suppressed={}`)",
        report.findings.len(),
        report.suppressed_findings.len()
    );
    let _ = writeln!(md, "- **SCA Findings**: `{sca_cnt}`");
    let _ = writeln!(
        md,
        "- **Graph**: `{}` nodes · `{}` edges · `{}` functions · SMT vetoes: `{}` · elapsed: `{}ms`\n",
        report.total_nodes,
        report.total_edges,
        report.total_functions,
        report.vetoed_by_smt_count,
        report.elapsed_ms
    );
    if !report.findings.is_empty() {
        let _ = writeln!(md, "| Rule | CWE | MITRE ATT&CK v16 | CVSS v4.0 | Location | Fix |");
        let _ = writeln!(md, "|---|---|---|---|---|---|");
        for f in report.findings.iter().take(100) {
            let attck = map_cwe_to_mitre_attack(&f.cwe_id);
            let cvss4 = compute_cvss4_estimate(&f.severity, &f.cwe_id);
            let fix = if f.fix_summary.is_empty() {
                "Apply defense-in-depth hardening"
            } else {
                f.fix_summary.as_str()
            };
            let _ = writeln!(
                md,
                "| `{}` | `{}` | `{}/{}` | `{:.1} ({})` | `{}:{}` | {} |",
                f.rule_id,
                f.cwe_id,
                attck.tactic_id,
                attck.technique_id,
                cvss4.score,
                cvss4.rating,
                f.file,
                f.line,
                fix.replace('|', "\\|")
            );
        }
    }
    if let Some(s) = sca {
        if !s.findings.is_empty() {
            let _ = writeln!(md, "\n## SCA Dependency Findings (`{}`)\n", s.findings.len());
            let _ = writeln!(md, "| Advisory | Package | Severity | Priority / VEX | Reachability | Fix |");
            let _ = writeln!(md, "|---|---|---|---|---|---|");
            for f in s.findings.iter().take(100) {
                let fix = f.fixed_version.as_deref().unwrap_or("review");
                let reach = f.code_reachability.as_str();
                let prio = if f.is_kev && reach == "reachable" {
                    "P0-KEV (affected)"
                } else if reach == "reachable" {
                    "P1 (affected)"
                } else {
                    "P3 (not_affected)"
                };
                let _ = writeln!(
                    md,
                    "| `{}` | `{}@{}` | `{}` | `{}` | `{}` | `{}` |",
                    f.rule_id,
                    f.package_name,
                    f.installed_version,
                    f.severity,
                    prio,
                    reach,
                    fix
                );
            }
        }
    }
    if !report.coverage_limits.is_empty() {
        let _ = writeln!(md, "\n## Fail-Closed Coverage Limits (`{}`)\n", report.coverage_limits.len());
        for cl in &report.coverage_limits {
            let _ = writeln!(md, "- `{}`: {}", cl.code, cl.detail);
        }
    }
    md
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_datalog_ifds::IncrementalSummaryCache;
    use analyzer_edb::{AnalysisBudget, Language};
    use analyzer_frontends::{extract_units_to_edb, SourceUnit};
    use analyzer_rules::{analyze_edb_with_rules, default_flow_rules, MadCatalog};

    #[test]
    fn sarif_enriches_rules_and_results_with_mitre_attack_v16_and_cvss4() {
        let units = vec![SourceUnit {
            path: String::from("demo_sarif_enrichment.py"),
            language: Language::Python,
            content: String::from(
                "def handler(ckpt):\n    torch.load(ckpt, weights_only=False)\n    query_orders(skip_tenant_filter=True)\n",
            ),
        }];
        let edb = extract_units_to_edb(&units);
        let mut cache = IncrementalSummaryCache::new();
        let rep = analyze_edb_with_rules(
            &edb,
            &MadCatalog::builtin_default(),
            &default_flow_rules(),
            AnalysisBudget::default(),
            &mut cache,
        );
        let sarif = report_to_sarif(&rep);
        let run0 = &sarif["runs"][0];
        let rules = run0["tool"]["driver"]["rules"].as_array();
        assert!(rules.is_some_and(|a| !a.is_empty()), "expected SARIF rules");
        for r in rules.into_iter().flatten() {
            let props = &r["properties"];
            assert!(props["security-severity"].as_str().is_some_and(|s| !s.is_empty()));
            assert_eq!(props["mitreAttack"]["version"].as_str(), Some("16.0"));
            assert!(props["cvssV4"]["vector"].as_str().is_some_and(|v| v.starts_with("CVSS:4.0/")));
        }
        let results = run0["results"].as_array();
        assert!(results.is_some_and(|a| !a.is_empty()), "expected SARIF results");
        for res in results.into_iter().flatten() {
            let props = &res["properties"];
            assert_eq!(props["mitreAttack"]["version"].as_str(), Some("16.0"));
            assert!(props["cvssV4"]["score"].as_f64().is_some_and(|s| s >= 3.0));
        }
        let md = report_to_markdown_summary(&rep, None);
        assert!(md.contains("# FDAI Code Security Summary"));
        assert!(md.contains("MITRE ATT&CK v16"));
        assert!(md.contains("CVSS v4.0"));
    }
}
