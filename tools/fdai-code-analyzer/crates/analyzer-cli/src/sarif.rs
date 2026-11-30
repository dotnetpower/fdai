//! SARIF 2.1.0 Serializer with full `codeFlows` PathEvidence and Fail-Closed `coverage_limits`.

use std::collections::BTreeMap;

use analyzer_rules::{AnalysisReport, AnalyzerFinding};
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
#[must_use]
pub fn report_to_sarif(report: &AnalysisReport) -> Value {
    let mut rule_map: BTreeMap<&str, (&str, &str, &str)> = BTreeMap::new();
    for f in &report.findings {
        rule_map
            .entry(&f.rule_id)
            .or_insert((&f.cwe_id, &f.title, &f.severity));
    }

    let rules_json: Vec<Value> = rule_map
        .into_iter()
        .map(|(rule_id, (cwe_id, title, severity))| {
            json!({
                "id": rule_id,
                "name": title,
                "shortDescription": { "text": title },
                "defaultConfiguration": { "level": severity },
                "properties": {
                    "tags": ["security", format!("external/cwe/{}", cwe_id.to_ascii_lowercase())],
                    "cwe": cwe_id
                }
            })
        })
        .collect();

    let results_json: Vec<Value> = report
        .findings
        .iter()
        .map(|f| {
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
                    "fdaiPathId": f.path_id,
                    "fdaiFindingId": f.finding_id
                },
                "codeFlows": build_code_flows(f),
                "properties": {
                    "cwe": f.cwe_id,
                    "language": f.language,
                    "pathId": f.path_id,
                    "stepCount": f.steps.len()
                }
            })
        })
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

    json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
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
                    "coverageLimitCount": report.coverage_limits.len()
                }
            }],
            "results": results_json
        }]
    })
}
