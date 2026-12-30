// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SARIF 2.1.0 Serializer with full `codeFlows` PathEvidence and Fail-Closed `coverage_limits`.

use std::collections::BTreeMap;

use analyzer_rules::{
    compute_cvss4_estimate, map_cwe_to_mitre_attack, AnalysisReport, AnalyzerFinding,
};
use analyzer_sca::{ScaFinding, ScaReport};
use serde_json::{json, Value};

/// Packages listed in one report. `sbomComponentsTotal` always holds the real count.
const MAX_SBOM_COMPONENTS: usize = 10_000;

const MAX_SARIF_SNIPPET_CHARS: usize = 512;

/// Redacts inline secrets (PEM private keys, AWS/GitHub/Stripe/Slack keys, Bearer tokens)
/// and caps snippet length before emitting any code snippet into SARIF 2.1.0 artifacts.
#[must_use]
pub fn redact_sarif_snippet(raw: &str) -> String {
    let mut s: String = raw
        .chars()
        .filter(|c| !c.is_control() || *c == ' ' || *c == '\t')
        .take(MAX_SARIF_SNIPPET_CHARS)
        .collect();
    let up = s.to_ascii_uppercase();
    if up.contains("BEGIN RSA PRIVATE KEY")
        || up.contains("BEGIN EC PRIVATE KEY")
        || up.contains("BEGIN OPENSSH PRIVATE KEY")
        || up.contains("BEGIN PRIVATE KEY")
    {
        return String::from("***REDACTED_PRIVATE_KEY***");
    }
    for prefix in [
        "AKIA",
        "ASIA",
        "ghp_",
        "gho_",
        "github_pat_",
        "sk-live-",
        "sk_live_",
        "xoxb-",
        "xoxp-",
    ] {
        while let Some(pos) = s.find(prefix) {
            let tail = &s[pos..];
            let token_len = tail
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || matches!(*b, b'_' | b'-'))
                .count();
            if token_len < prefix.len() + 4 {
                break;
            }
            s.replace_range(pos..pos + token_len, "***REDACTED_SECRET***");
        }
    }
    let low = s.to_ascii_lowercase();
    if let Some(bpos) = low.find("bearer ") {
        let start = bpos + 7;
        let tok_len = s[start..]
            .bytes()
            .take_while(|b| {
                b.is_ascii_alphanumeric() || matches!(*b, b'.' | b'_' | b'-' | b'+' | b'/' | b'=')
            })
            .count();
        if tok_len >= 12 {
            s.replace_range(start..start + tok_len, "***REDACTED_TOKEN***");
        }
    }
    s
}

fn build_code_flows(finding: &AnalyzerFinding) -> Value {
    let locations: Vec<Value> = finding
        .steps
        .iter()
        .enumerate()
        .map(|(idx, step)| {
            let safe_snip = redact_sarif_snippet(&step.snippet);
            json!({
                "executionOrder": idx + 1,
                "location": {
                    "physicalLocation": {
                        "artifactLocation": { "uri": encode_sarif_uri(&step.file) },
                        "region": {
                            "startLine": step.line,
                            "startColumn": step.col,
                            "snippet": { "text": safe_snip }
                        }
                    },
                    "message": {
                        "text": format!("[{}:{}] {}", step.role, step.edge_kind, safe_snip)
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
                "artifactLocation": { "uri": encode_sarif_uri(&f.lockfile_path) },
                "region": { "startLine": f.lockfile_line.max(1) }
            },
            "message": {
                "text": format!("[source:lockfile] {}@{}", f.package_name, f.installed_version)
            }
        }
    }));
    for (idx, site) in f.reachable_sites.iter().enumerate() {
        let safe_snip = redact_sarif_snippet(&site.snippet);
        locations.push(json!({
            "executionOrder": idx + 2,
            "location": {
                "physicalLocation": {
                    "artifactLocation": { "uri": encode_sarif_uri(&site.file) },
                    "region": {
                        "startLine": site.line.max(1),
                        "snippet": { "text": safe_snip }
                    }
                },
                "message": {
                    "text": format!("[sink:import] {}", safe_snip)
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
                        "artifactLocation": { "uri": encode_sarif_uri(&f.lockfile_path) },
                        "region": { "startLine": f.lockfile_line.max(1) }
                    }
                }],
                "properties": {
                    "weaknessClass": "vulnerable_dependency",
                    "severity": f.severity,
                    "cvssScore": f.cvss_score,
                    "unmaintained": f.unmaintained,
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
        .take(MAX_SBOM_COMPONENTS)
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
                "sbomComponents": sbom_sample,
                "sbomComponentsTotal": sca.sbom_components.len()
            }
        }],
        "results": results_json
    })
}

/// Converts an `AnalysisReport` plus optional `ScaReport` into a multi-run SARIF 2.1.0 document.
/// RFC 3986 percent-encoding for SARIF `artifactLocation.uri` paths (`R2B-11`).
fn encode_sarif_uri(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for &b in raw.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            use std::fmt::Write as _;
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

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
            let help_uri = if !cwe_num.is_empty() && cwe_num.bytes().all(|b| b.is_ascii_digit()) {
                format!("https://cwe.mitre.org/data/definitions/{cwe_num}.html")
            } else {
                String::from("https://cwe.mitre.org/")
            };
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
                        "artifactLocation": { "uri": encode_sarif_uri(&f.file) },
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
                        "bipolarSupportDamped": f.hot_meta.bipolar_support_damped,
                        "bipolarRefuteDamped": f.hot_meta.bipolar_refute_damped,
                        "netBipolarMargin": f.hot_meta.net_bipolar_margin,
                        "distinctSupportLineages": f.hot_meta.distinct_support_lineages,
                        "distinctRefuteLineages": f.hot_meta.distinct_refute_lineages,
                        "lexicalCertainBlocked": f.hot_meta.lexical_certain_blocked,
                        "receiptDigest": f.hot_meta.receipt_digest,
                        "executionAuthority": false,
                        "selfReward": 0.0,
                        "phenomenalConsciousnessProven": false
                    },
                    "causalScm": {
                        "verdict": f.causal_scm.verdict.as_str(),
                        "probabilityOfNecessity": f.causal_scm.probability_of_necessity,
                        "probabilityOfSufficiency": f.causal_scm.probability_of_sufficiency,
                        "actualCauseCount": f.causal_scm.actual_cause_nodes.len(),
                        "chokepointNodeId": f.causal_scm.chokepoint_node_id,
                        "chokepointId": f.chokepoint_id,
                        "unlessPreventionGap": f.causal_scm.unless_prevention_gap,
                        "unlessVerdict": f.causal_scm.unless_verdict,
                        "cwePillar": f.causal_scm.cwe_pillar,
                        "targetAssetClass": f.causal_scm.target_asset_class,
                        "impactOutcome": f.causal_scm.impact_outcome,
                        "ontologyIsaDepth": f.causal_scm.ontology_isa_depth,
                        "compoundChainMember": f.hot_meta.compound_chain_member,
                        "spoofedSanitizerDetected": f.causal_scm.spoofed_sanitizer_detected,
                        "confounderDetected": f.causal_scm.confounder_detected,
                        "causalSeal": f.causal_scm.causal_seal
                    },
                    "language": f.language,
                    "pathId": f.path_id,
                    "stepCount": f.steps.len()
                }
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
                        "artifactLocation": { "uri": encode_sarif_uri(&s.file) },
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

    // Project Aegis Core 9.0 (`R2B-11`): Fail-Closed SARIF invocation status — ANY hard coverage
    // limit (budget, scanner, worker panic, cache, WCOJ, FDQL, ontology, or repo-policy) marks
    // `partialAnalysis: true` and `executionSuccessful: false`!
    let has_hard_limit = !report.coverage_limits.is_empty();
    let execution_ok = !has_hard_limit;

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
                "partialAnalysis": has_hard_limit,
                "edbDigest": report.edb_digest,
                "totalNodes": report.total_nodes,
                "totalEdges": report.total_edges,
                "totalFunctions": report.total_functions,
                "vetoedBySmtCount": report.vetoed_by_smt_count,
                "vetoedByCausalConfounderCount": report.vetoed_by_causal_confounder_count,
                "vetoedFindings": report.vetoed_findings,
                "stage1PrunedAvgPct": report.stage1_pruned_avg_pct,
                "summaryCacheHits": report.summary_cache_hits,
                "summaryCacheMisses": report.summary_cache_misses,
                "peakRssBytes": report.peak_rss_bytes,
                "elapsedMs": report.elapsed_ms,
                "coverageLimitCount": report.coverage_limits.len(),
                "hotSummary": report.hot_summary,
                "causalChokepoints": report.causal_chokepoints,
                "securityOntology": report.ontology_projection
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

/// Strictly XML 1.0 compliant escaping that strips illegal XML 1.0 control/non-character
/// codepoints (`0x00..=0x08`, `0x0B`, `0x0C`, `0x0E..=0x1F`, `0xFFFE`, `0xFFFF`, `R2B-08`).
fn xml_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        let cp = ch as u32;
        let xml10_valid = matches!(
            cp,
            0x09 | 0x0A | 0x0D | 0x20..=0xD7FF | 0xE000..=0xFFFD | 0x10000..=0x10FFFF
        );
        if !xml10_valid {
            continue;
        }
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Strictly sanitizes untrusted text rendered into Markdown tables/lists (`R2B-07`), neutralizing
/// HTML tags (`<script>`, `<img ...>`), Markdown links/images (`[...](...)`), backtick breakouts,
/// table pipe splits, and newlines.
fn md_sanitize_cell(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_control() {
            out.push(' ');
            continue;
        }
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '`' => out.push_str("&#96;"),
            '|' => out.push_str("&#124;"),
            '[' => out.push_str("&#91;"),
            ']' => out.push_str("&#93;"),
            '(' => out.push_str("&#40;"),
            ')' => out.push_str("&#41;"),
            '\\' => out.push_str("&#92;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Serializes SAST + optional SCA findings + Fail-Closed coverage limits into JUnit XML (`R2B-08`).
#[must_use]
pub fn report_to_junit_xml(report: &AnalysisReport, sca: Option<&ScaReport>) -> String {
    let sca_count = sca.map_or(0, |s| s.findings.len());
    let limit_count = report.coverage_limits.len();
    let total = report.findings.len() + sca_count + limit_count;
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
        for cl in &report.coverage_limits {
            xml.push_str(&format!(
                "    <testcase classname=\"fdai.coverage_limit\" name=\"{}\">\n      <failure message=\"Fail-Closed coverage limit triggered: {}\" type=\"coverage_limit\">{}</failure>\n    </testcase>\n",
                xml_escape(&cl.code),
                xml_escape(&cl.code),
                xml_escape(&cl.detail)
            ));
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
                md_sanitize_cell(&f.rule_id),
                md_sanitize_cell(&f.cwe_id),
                attck.tactic_id,
                attck.technique_id,
                cvss4.score,
                cvss4.rating,
                md_sanitize_cell(&f.file),
                f.line,
                md_sanitize_cell(fix)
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
                    md_sanitize_cell(&f.rule_id),
                    md_sanitize_cell(&f.package_name),
                    md_sanitize_cell(&f.installed_version),
                    md_sanitize_cell(&f.severity),
                    prio,
                    reach,
                    md_sanitize_cell(fix)
                );
            }
        }
    }
    if !report.coverage_limits.is_empty() {
        let _ = writeln!(md, "\n## Fail-Closed Coverage Limits (`{}`)\n", report.coverage_limits.len());
        for cl in &report.coverage_limits {
            let _ = writeln!(
                md,
                "- `{}`: {}",
                md_sanitize_cell(&cl.code),
                md_sanitize_cell(&cl.detail)
            );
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
