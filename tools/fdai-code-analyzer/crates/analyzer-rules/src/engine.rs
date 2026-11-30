//! FDAI-QL Rule Engine, Typestate & Interval Abstract Interpretation, and 3-Stage Execution Pipeline.
//!
//! Combines:
//! - Stage 1: Roaring-style `SparseBitset` Forward ∩ Backward Pruning
//! - Stage 2: Context-Sensitive + Field-Sensitive IFDS Summary Tabulation + Proof DAG + Salsa Cache
//! - Stage 3: Bounded SMT Dead-Branch Veto
//! - Structural/Typestate/Interval checks (CWE-416 UAF, CWE-415 Double-Free, CWE-369 Div-by-Zero,
//!   CWE-295 TLS Bypass, CWE-306 Missing Auth on Route Sink, IaC Privileged Config).

use std::collections::BTreeSet;
use std::time::Instant;

use analyzer_datalog_ifds::{
    run_ifds_taint_analysis, IfdsQueryConfig, IncrementalSummaryCache,
};
use analyzer_edb::{
    sha256_hex, AnalysisBudget, BudgetGuard, CodeEdb, CoverageLimit, EdgeKind, Language, NodeKind,
};
use serde::{Deserialize, Serialize};

use crate::mad_loader::MadCatalog;
use crate::smt_veto::{is_node_chain_feasible, SmtVerdict};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowRuleSpec {
    pub rule_id: String,
    pub cwe_id: String,
    pub title: String,
    pub severity: String,
    pub mad_sink_kind: String,
    pub sanitizer_context: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindingStep {
    pub node_id: u32,
    pub file: String,
    pub line: u32,
    pub col: u32,
    pub role: String,
    pub edge_kind: String,
    pub snippet: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnalyzerFinding {
    pub finding_id: String,
    pub path_id: String,
    pub rule_id: String,
    pub cwe_id: String,
    pub title: String,
    pub severity: String,
    pub language: String,
    pub file: String,
    pub line: u32,
    pub col: u32,
    pub message: String,
    pub steps: Vec<FindingStep>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AnalysisReport {
    pub engine_version: String,
    pub edb_digest: String,
    pub total_nodes: usize,
    pub total_edges: usize,
    pub total_functions: usize,
    pub findings: Vec<AnalyzerFinding>,
    pub vetoed_by_smt_count: usize,
    pub stage1_pruned_avg_pct: f64,
    pub summary_cache_hits: usize,
    pub summary_cache_misses: usize,
    pub peak_rss_bytes: u64,
    pub elapsed_ms: f64,
    pub coverage_limits: Vec<CoverageLimit>,
}

/// Default CodeQL-parity CWE Top 25 dataflow rule pack.
#[must_use]
pub fn default_flow_rules() -> Vec<FlowRuleSpec> {
    vec![
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/sql-injection"),
            cwe_id: String::from("CWE-89"),
            title: String::from("SQL query built from untrusted user input"),
            severity: String::from("error"),
            mad_sink_kind: String::from("sql-injection"),
            sanitizer_context: String::from("sql"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/command-injection"),
            cwe_id: String::from("CWE-78"),
            title: String::from("OS command constructed from untrusted input"),
            severity: String::from("error"),
            mad_sink_kind: String::from("command-injection"),
            sanitizer_context: String::from("cmd"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/path-traversal"),
            cwe_id: String::from("CWE-22"),
            title: String::from("Uncontrolled data used in file path expression"),
            severity: String::from("error"),
            mad_sink_kind: String::from("path-injection"),
            sanitizer_context: String::from("path"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/ssrf"),
            cwe_id: String::from("CWE-918"),
            title: String::from("Server-side request forgery from untrusted URL"),
            severity: String::from("error"),
            mad_sink_kind: String::from("ssrf"),
            sanitizer_context: String::from("ssrf"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/xss"),
            cwe_id: String::from("CWE-79"),
            title: String::from("Cross-site scripting from untrusted input"),
            severity: String::from("warning"),
            mad_sink_kind: String::from("xss"),
            sanitizer_context: String::from("xss"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/code-injection"),
            cwe_id: String::from("CWE-94"),
            title: String::from("Dynamic code evaluation with untrusted input"),
            severity: String::from("error"),
            mad_sink_kind: String::from("code-injection"),
            sanitizer_context: String::from("eval"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/unsafe-deserialization"),
            cwe_id: String::from("CWE-502"),
            title: String::from("Unsafe deserialization of untrusted data"),
            severity: String::from("error"),
            mad_sink_kind: String::from("unsafe-deserialization"),
            sanitizer_context: String::from("deser"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/buffer-overflow"),
            cwe_id: String::from("CWE-120"),
            title: String::from("Unbounded buffer copy from untrusted input"),
            severity: String::from("error"),
            mad_sink_kind: String::from("buffer-overflow"),
            sanitizer_context: String::from("bounds"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/ldap-injection"),
            cwe_id: String::from("CWE-90"),
            title: String::from("LDAP query built from untrusted user input"),
            severity: String::from("error"),
            mad_sink_kind: String::from("ldap-injection"),
            sanitizer_context: String::from("ldap"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/xpath-injection"),
            cwe_id: String::from("CWE-643"),
            title: String::from("XPath expression built from untrusted user input"),
            severity: String::from("error"),
            mad_sink_kind: String::from("xpath-injection"),
            sanitizer_context: String::from("xpath"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/trust-boundary"),
            cwe_id: String::from("CWE-501"),
            title: String::from("Untrusted input stored across trust boundary (session attribute)"),
            severity: String::from("warning"),
            mad_sink_kind: String::from("trust-boundary"),
            sanitizer_context: String::from("trust"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/xxe"),
            cwe_id: String::from("CWE-611"),
            title: String::from("XML external entity injection"),
            severity: String::from("error"),
            mad_sink_kind: String::from("xxe"),
            sanitizer_context: String::from("xml"),
        },
        FlowRuleSpec {
            rule_id: String::from("fdai-ql/open-redirect"),
            cwe_id: String::from("CWE-601"),
            title: String::from("Unvalidated URL redirect from untrusted input"),
            severity: String::from("warning"),
            mad_sink_kind: String::from("open-redirect"),
            sanitizer_context: String::from("ssrf"),
        },
    ]
}

fn collect_sources(edb: &CodeEdb, mad: &MadCatalog) -> Vec<u32> {
    let mut out = Vec::new();
    for node in &edb.nodes {
        // String/int/bool literals and pure binary expressions are NEVER taint sources!
        if node.is_constant_literal || matches!(node.kind, NodeKind::Literal | NodeKind::Expr) {
            continue;
        }
        let name = edb.sym(node.name);
        let qual = edb.sym(node.qual_name);
        let snip = edb.sym(node.code_snippet);
        if node.is_route_entry && node.kind == NodeKind::Param {
            out.push(node.id);
            continue;
        }
        if node.kind == NodeKind::WorkflowStep && name == "github.event.untrusted" {
            out.push(node.id);
            continue;
        }
        if matches!(node.kind, NodeKind::CallSite | NodeKind::FieldAccess | NodeKind::Param)
            && mad.is_source_match(snip, name, qual)
        {
            out.push(node.id);
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

fn collect_sinks(edb: &CodeEdb, mad: &MadCatalog, sink_kind: &str) -> Vec<u32> {
    let mut out = Vec::new();
    for node in &edb.nodes {
        if node.kind != NodeKind::CallSite {
            continue;
        }
        let name = edb.sym(node.name);
        let qual = edb.sym(node.qual_name);
        let snip = edb.sym(node.code_snippet);
        if mad.matches_sink(sink_kind, name, qual, snip) {
            out.push(node.id);
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// Detects classic exponential-backtracking nested quantifiers like `(a+)+`, `(.+)*`, `(.*a){2,}`.
fn has_redos_nested_quantifier(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut group_has_quant: Vec<bool> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' {
            i += 2;
            continue;
        }
        match b {
            b'(' => group_has_quant.push(false),
            b'+' | b'*' => {
                if let Some(top) = group_has_quant.last_mut() {
                    *top = true;
                }
            }
            b')' => {
                if let Some(inner_q) = group_has_quant.pop() {
                    let next = bytes.get(i + 1).copied().unwrap_or(0);
                    if inner_q && matches!(next, b'+' | b'*' | b'{') {
                        return true;
                    }
                    if inner_q {
                        if let Some(parent) = group_has_quant.last_mut() {
                            *parent = true;
                        }
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }
    false
}

fn resolve_incoming_const_strings(edb: &CodeEdb, sink_node: u32) -> Vec<String> {
    let mut out = Vec::new();
    let mut visited = BTreeSet::new();
    let mut stack = vec![sink_node];
    let mut hops = 0_usize;
    while let Some(u) = stack.pop() {
        if hops > 32 || !visited.insert(u) {
            continue;
        }
        hops += 1;
        if let Some(n) = edb.nodes.get(u as usize) {
            if let Some(cs) = n.const_str {
                let s = edb.sym(cs);
                if !s.is_empty() {
                    out.push(s.to_owned());
                }
            }
        }
        for &prev in edb.dfg_rev_csr.neighbors(u) {
            if !visited.contains(&prev) {
                stack.push(prev);
            }
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn push_structural_finding(
    edb: &CodeEdb,
    node: &analyzer_edb::EdbNode,
    rule_id: &str,
    cwe_id: &str,
    title: &str,
    severity: &str,
    seen_ids: &mut BTreeSet<String>,
    findings: &mut Vec<AnalyzerFinding>,
) {
    let path_id = format!(
        "path:{}",
        sha256_hex(format!("{rule_id}|{}", node.id).as_bytes())
    );
    let finding_id = format!("fdai:{}", &sha256_hex(path_id.as_bytes())[..16]);
    if seen_ids.insert(finding_id.clone()) {
        findings.push(AnalyzerFinding {
            finding_id,
            path_id,
            rule_id: rule_id.to_owned(),
            cwe_id: cwe_id.to_owned(),
            title: title.to_owned(),
            severity: severity.to_owned(),
            language: node.language.as_str().to_owned(),
            file: edb.sym(node.span.file_id).to_owned(),
            line: node.span.start_line.max(1),
            col: node.span.start_col.max(1),
            message: format!("{title} ({cwe_id})"),
            steps: vec![node_to_step(edb, node.id, "sink", "ide_const")],
        });
    }
}

fn node_to_step(edb: &CodeEdb, node_id: u32, role: &str, edge_kind: &str) -> FindingStep {
    let Some(n) = edb.nodes.get(node_id as usize) else {
        return FindingStep {
            node_id,
            file: String::new(),
            line: 1,
            col: 1,
            role: role.to_owned(),
            edge_kind: edge_kind.to_owned(),
            snippet: String::new(),
        };
    };
    FindingStep {
        node_id,
        file: edb.sym(n.span.file_id).to_owned(),
        line: n.span.start_line.max(1),
        col: n.span.start_col.max(1),
        role: role.to_owned(),
        edge_kind: edge_kind.to_owned(),
        snippet: edb.sym(n.code_snippet).chars().take(160).collect(),
    }
}

/// Runs the full 3-stage CodeQL-parity analysis pipeline over a finalized `CodeEdb`.
pub fn analyze_edb_with_rules(
    edb: &CodeEdb,
    mad: &MadCatalog,
    rules: &[FlowRuleSpec],
    budget: AnalysisBudget,
    summary_cache: &mut IncrementalSummaryCache,
) -> AnalysisReport {
    let t0 = Instant::now();
    let mut guard = BudgetGuard::new(budget);
    let mut findings = Vec::new();
    let mut seen_ids: BTreeSet<String> = BTreeSet::new();
    let mut coverage_limits = edb.coverage_limits.clone();
    let mut vetoed_by_smt_count = 0_usize;
    let mut prune_pcts = Vec::new();
    let mut total_cache_hits = 0_usize;
    let mut total_cache_misses = 0_usize;

    let sources = collect_sources(edb, mad);
    let neutral_barriers: Vec<u32> = edb
        .nodes
        .iter()
        .filter(|n| {
            n.kind == NodeKind::CallSite
                && mad.is_neutral_match(edb.sym(n.name), edb.sym(n.qual_name))
        })
        .map(|n| n.id)
        .collect();

    // 1. Interprocedural DataFlow / TaintTracking rules (Stage 1 -> Stage 2 IFDS -> Stage 3 SMT Veto)
    for rule in rules {
        let sinks = collect_sinks(edb, mad, &rule.mad_sink_kind);
        if sources.is_empty() || sinks.is_empty() {
            continue;
        }
        let cfg = IfdsQueryConfig {
            rule_id: rule.rule_id.clone(),
            sanitizer_context: rule.sanitizer_context.clone(),
            sources: sources.clone(),
            sinks,
            barriers: neutral_barriers.clone(),
            use_stage1_pruning: true,
        };
        let res = run_ifds_taint_analysis(edb, &cfg, summary_cache, &mut guard);
        prune_pcts.push(res.stage1_stats.pruned_pct);
        total_cache_hits = total_cache_hits.saturating_add(res.summary_cache_hits);
        total_cache_misses = total_cache_misses.saturating_add(res.summary_cache_misses);
        for cl in res.coverage_limits {
            if !coverage_limits.contains(&cl) {
                coverage_limits.push(cl);
            }
        }

        for path in res.paths {
            let chain_ids: Vec<u32> = path.steps.iter().map(|s| s.node_id).collect();
            if let SmtVerdict::Unsat { .. } = is_node_chain_feasible(edb, &chain_ids) {
                vetoed_by_smt_count = vetoed_by_smt_count.saturating_add(1);
                continue;
            }
            let Some(sink_n) = edb.nodes.get(path.sink_node as usize) else {
                continue;
            };
            let steps: Vec<FindingStep> = path
                .steps
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    let role = if i == 0 {
                        "source"
                    } else if i + 1 == path.steps.len() {
                        "sink"
                    } else {
                        "flow"
                    };
                    let ek = s.edge_kind.map_or("source", EdgeKind::as_str);
                    node_to_step(edb, s.node_id, role, ek)
                })
                .collect();
            let finding_id = format!(
                "fdai:{}",
                &sha256_hex(format!("{}|{}", rule.rule_id, path.path_id).as_bytes())[..16]
            );
            if seen_ids.insert(finding_id.clone()) {
                let src_file = steps.first().map_or("", |s| s.file.as_str());
                let src_line = steps.first().map_or(1, |s| s.line);
                findings.push(AnalyzerFinding {
                    finding_id,
                    path_id: path.path_id,
                    rule_id: rule.rule_id.clone(),
                    cwe_id: rule.cwe_id.clone(),
                    title: rule.title.clone(),
                    severity: rule.severity.clone(),
                    language: sink_n.language.as_str().to_owned(),
                    file: edb.sym(sink_n.span.file_id).to_owned(),
                    line: sink_n.span.start_line.max(1),
                    col: sink_n.span.start_col.max(1),
                    message: format!(
                        "{} ({}): untrusted data from {}:{} flows in {} steps to sink '{}'",
                        rule.title,
                        rule.cwe_id,
                        src_file,
                        src_line,
                        steps.len(),
                        edb.sym(sink_n.name)
                    ),
                    steps,
                });
            }
        }
    }

    // 2. Typestate rules (C/C++ Use-After-Free CWE-416 & Double-Free CWE-415)
    for edge in &edb.edges {
        if edge.kind != EdgeKind::UseAfter {
            continue;
        }
        if let SmtVerdict::Unsat { .. } = is_node_chain_feasible(edb, &[edge.src, edge.dst]) {
            vetoed_by_smt_count = vetoed_by_smt_count.saturating_add(1);
            continue;
        }
        let Some(dst_n) = edb.nodes.get(edge.dst as usize) else {
            continue;
        };
        let is_df = edb.sym(edge.field_key) == "double_free";
        let (rule_id, cwe_id, title) = if is_df {
            (
                "fdai-ql/double-free",
                "CWE-415",
                "Heap pointer freed more than once",
            )
        } else {
            (
                "fdai-ql/use-after-free",
                "CWE-416",
                "Heap pointer dereferenced after free",
            )
        };
        let path_id = format!(
            "path:{}",
            sha256_hex(format!("{rule_id}|{}->{}", edge.src, edge.dst).as_bytes())
        );
        let finding_id = format!("fdai:{}", &sha256_hex(path_id.as_bytes())[..16]);
        if seen_ids.insert(finding_id.clone()) {
            findings.push(AnalyzerFinding {
                finding_id,
                path_id,
                rule_id: rule_id.to_owned(),
                cwe_id: cwe_id.to_owned(),
                title: title.to_owned(),
                severity: String::from("error"),
                language: dst_n.language.as_str().to_owned(),
                file: edb.sym(dst_n.span.file_id).to_owned(),
                line: dst_n.span.start_line.max(1),
                col: dst_n.span.start_col.max(1),
                message: format!("{title} ({cwe_id}) on '{}'", edb.sym(dst_n.name)),
                steps: vec![
                    node_to_step(edb, edge.src, "alloc", "alloc"),
                    node_to_step(edb, edge.dst, "sink", "use_after"),
                ],
            });
        }
    }

    // 3. Interval Abstract Interpretation (Division by provable invariant-zero CWE-369) & Structural checks
    // Sound join: only variables whose EVERY definition in the function has interval [0..=0]
    // and never get mutated (`+=`, `-=`, `= non_zero`) remain provably zero.
    let mut def_counts: std::collections::BTreeMap<(u32, String), (usize, usize)> =
        std::collections::BTreeMap::new();
    for n in &edb.nodes {
        let name = edb.sym(n.name);
        if name.is_empty() {
            continue;
        }
        let snip = edb.sym(n.code_snippet);
        let key = (n.enclosing_fn, name.to_owned());
        if n.kind == NodeKind::Var {
            let entry = def_counts.entry(key).or_insert((0, 0));
            entry.0 += 1;
            if n.int_range == Some((0, 0)) && !snip.contains("+=") && !snip.contains("-=") {
                entry.1 += 1;
            }
        }
    }
    let zero_vars: BTreeSet<(u32, String)> = def_counts
        .into_iter()
        .filter_map(|(k, (total, zeros))| (total == 1 && zeros == 1).then_some(k))
        .collect();

    for node in &edb.nodes {
        let snip = edb.sym(node.code_snippet);
        let lower = snip.to_ascii_lowercase();

        // Division by provable invariant-zero (ignoring string/URL literals, float casts, and explicit `denom > 0` / `denom != 0` guards)
        if let Some((lhs_div, rhs)) = snip.split_once(" / ") {
            let denom = rhs
                .trim()
                .trim_end_matches(';')
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .next()
                .unwrap_or("");
            let is_float_div = node.language == Language::TypeScript
                || lhs_div.contains("as f64")
                || lhs_div.contains("as f32")
                || rhs.contains("as f64")
                || rhs.contains("as f32");
            let has_inline_nonzero_guard = !denom.is_empty()
                && (snip.contains(&format!("{denom} > 0"))
                    || snip.contains(&format!("{denom} != 0"))
                    || snip.contains(&format!("{denom} >= 1"))
                    || node.active_guards.iter().any(|&g| {
                        let gs = edb.sym(g);
                        gs.contains(&format!("{denom} > 0"))
                            || gs.contains(&format!("{denom} != 0"))
                            || gs.contains(&format!("{denom} >= 1"))
                    }));
            if !denom.is_empty()
                && !is_float_div
                && zero_vars.contains(&(node.enclosing_fn, denom.to_owned()))
            {
                if has_inline_nonzero_guard
                    || matches!(is_node_chain_feasible(edb, &[node.id]), SmtVerdict::Unsat { .. })
                {
                    vetoed_by_smt_count = vetoed_by_smt_count.saturating_add(1);
                } else {
                    let path_id = format!(
                        "path:{}",
                        sha256_hex(format!("fdai-ql/div-by-zero|{}", node.id).as_bytes())
                    );
                    let finding_id = format!("fdai:{}", &sha256_hex(path_id.as_bytes())[..16]);
                    if seen_ids.insert(finding_id.clone()) {
                        findings.push(AnalyzerFinding {
                            finding_id,
                            path_id,
                            rule_id: String::from("fdai-ql/div-by-zero"),
                            cwe_id: String::from("CWE-369"),
                            title: String::from("Division by provably zero variable"),
                            severity: String::from("error"),
                            language: node.language.as_str().to_owned(),
                            file: edb.sym(node.span.file_id).to_owned(),
                            line: node.span.start_line.max(1),
                            col: node.span.start_col.max(1),
                            message: format!(
                                "Division by '{denom}' whose abstract interval is [0..=0] (CWE-369)"
                            ),
                            steps: vec![node_to_step(edb, node.id, "sink", "interval_zero")],
                        });
                    }
                }
            }
        }

        // TLS certificate verification disabled (CWE-295)
        if node.kind == NodeKind::CallSite
            && (lower.contains("verify=false")
                || lower.contains("danger_accept_invalid_certs(true)")
                || lower.contains("insecureskipverify: true")
                || lower.contains("rejectunauthorized: false"))
        {
            if let SmtVerdict::Unsat { .. } = is_node_chain_feasible(edb, &[node.id]) {
                vetoed_by_smt_count = vetoed_by_smt_count.saturating_add(1);
            } else {
                let path_id = format!(
                    "path:{}",
                    sha256_hex(format!("fdai-ql/tls-verify-disabled|{}", node.id).as_bytes())
                );
                let finding_id = format!("fdai:{}", &sha256_hex(path_id.as_bytes())[..16]);
                if seen_ids.insert(finding_id.clone()) {
                    findings.push(AnalyzerFinding {
                        finding_id,
                        path_id,
                        rule_id: String::from("fdai-ql/tls-verify-disabled"),
                        cwe_id: String::from("CWE-295"),
                        title: String::from("TLS certificate verification disabled"),
                        severity: String::from("error"),
                        language: node.language.as_str().to_owned(),
                        file: edb.sym(node.span.file_id).to_owned(),
                        line: node.span.start_line.max(1),
                        col: node.span.start_col.max(1),
                        message: String::from("Improper certificate validation (CWE-295)"),
                        steps: vec![node_to_step(edb, node.id, "sink", "structural")],
                    });
                }
            }
        }

        // IaC privileged container / wide-open ingress (CWE-250)
        if node.language == Language::IaCWorkflow && node.kind == NodeKind::IacResource {
            let path_id = format!(
                "path:{}",
                sha256_hex(format!("fdai-ql/iac-privilege|{}", node.id).as_bytes())
            );
            let finding_id = format!("fdai:{}", &sha256_hex(path_id.as_bytes())[..16]);
            if seen_ids.insert(finding_id.clone()) {
                findings.push(AnalyzerFinding {
                    finding_id,
                    path_id,
                    rule_id: String::from("fdai-ql/iac-insecure-privilege"),
                    cwe_id: String::from("CWE-250"),
                    title: String::from("Overly permissive IaC privilege or network exposure"),
                    severity: String::from("warning"),
                    language: String::from("iac_workflow"),
                    file: edb.sym(node.span.file_id).to_owned(),
                    line: node.span.start_line.max(1),
                    col: node.span.start_col.max(1),
                    message: format!("Insecure IaC directive: {snip}"),
                    steps: vec![node_to_step(edb, node.id, "sink", "iac")],
                });
            }
        }

        // 4. IDE Constant-Value Crypto / Hash / Random / Cookie / ReDoS Rules (CWE-327/328/330/614/1333)
        if node.kind == NodeKind::CallSite {
            let resolved_arg_strs = resolve_incoming_const_strings(edb, node.id);
            let combined_args = format!("{snip} {}", resolved_arg_strs.join(" "));
            let comb_lower = combined_args.to_ascii_lowercase();

            // Weak Cipher (CWE-327)
            if lower.contains("cipher.getinstance")
                || lower.contains("des.new")
                || lower.contains("rc4")
            {
                let is_weak_cipher = comb_lower.contains("\"des\"")
                    || comb_lower.contains("des/")
                    || comb_lower.contains("desede")
                    || comb_lower.contains("/ecb/")
                    || comb_lower.contains("blowfish")
                    || comb_lower.contains("rc2")
                    || comb_lower.contains("rc4")
                    || comb_lower.contains("arcfour");
                let is_strong_cipher = comb_lower.contains("aes/gcm")
                    || comb_lower.contains("aes/ccm")
                    || comb_lower.contains("chacha20")
                    || comb_lower.contains("aes/cbc/pkcs5padding");
                if is_weak_cipher && !is_strong_cipher {
                    if let SmtVerdict::Unsat { .. } = is_node_chain_feasible(edb, &[node.id]) {
                        vetoed_by_smt_count = vetoed_by_smt_count.saturating_add(1);
                    } else {
                        push_structural_finding(
                            edb,
                            node,
                            "fdai-ql/weak-crypto",
                            "CWE-327",
                            "Use of a broken or risky cryptographic algorithm",
                            "error",
                            &mut seen_ids,
                            &mut findings,
                        );
                    }
                }
            }

            // Weak Hash (CWE-328)
            if lower.contains("messagedigest.getinstance")
                || lower.contains("hashlib.md5")
                || lower.contains("hashlib.sha1")
                || lower.contains("createhash(")
                || lower.contains("digestutils.md5")
                || lower.contains("digestutils.sha1")
            {
                let is_weak_hash = comb_lower.contains("md5")
                    || comb_lower.contains("md4")
                    || comb_lower.contains("md2")
                    || comb_lower.contains("sha1")
                    || comb_lower.contains("sha-1");
                let is_strong_hash = comb_lower.contains("sha-256")
                    || comb_lower.contains("sha256")
                    || comb_lower.contains("sha-384")
                    || comb_lower.contains("sha-512")
                    || comb_lower.contains("sha512")
                    || comb_lower.contains("sha3");
                if is_weak_hash && !is_strong_hash {
                    if let SmtVerdict::Unsat { .. } = is_node_chain_feasible(edb, &[node.id]) {
                        vetoed_by_smt_count = vetoed_by_smt_count.saturating_add(1);
                    } else {
                        push_structural_finding(
                            edb,
                            node,
                            "fdai-ql/weak-hash",
                            "CWE-328",
                            "Use of weak cryptographic hash algorithm",
                            "warning",
                            &mut seen_ids,
                            &mut findings,
                        );
                    }
                }
            }

            // Weak Random (CWE-330): match callee name directly so outer IIFE/wrapper calls never duplicate!
            let callee_lower = edb.sym(node.name).to_ascii_lowercase();
            let is_weak_rand = (callee_lower == "random"
                || callee_lower.ends_with(".random")
                || callee_lower.ends_with(".randint"))
                && !callee_lower.contains("securerandom")
                && !lower.contains("securerandom");
            if is_weak_rand {
                if let SmtVerdict::Unsat { .. } = is_node_chain_feasible(edb, &[node.id]) {
                    vetoed_by_smt_count = vetoed_by_smt_count.saturating_add(1);
                } else {
                    push_structural_finding(
                        edb,
                        node,
                        "fdai-ql/weak-random",
                        "CWE-330",
                        "Use of insufficiently random values",
                        "warning",
                        &mut seen_ids,
                        &mut findings,
                    );
                }
            }

            // ReDoS nested quantifier regex complexity check (CWE-1333)
            let is_regex_compile = callee_lower.contains("regex::new")
                || callee_lower == "re.compile"
                || callee_lower == "pattern.compile"
                || callee_lower == "regexp";
            if is_regex_compile && has_redos_nested_quantifier(&combined_args) {
                push_structural_finding(
                    edb,
                    node,
                    "fdai-ql/redos-nested-quantifier",
                    "CWE-1333",
                    "Inefficient regular expression complexity (potential ReDoS)",
                    "warning",
                    &mut seen_ids,
                    &mut findings,
                );
            }

            // Insecure Cookie (CWE-614): `new Cookie(...)` without `setSecure(true)` in enclosing fn
            if lower.contains("new javax.servlet.http.cookie(") || lower.contains("new cookie(") {
                let fn_has_secure_true = edb.nodes.iter().any(|other| {
                    other.enclosing_fn == node.enclosing_fn
                        && edb
                            .sym(other.code_snippet)
                            .to_ascii_lowercase()
                            .contains("setsecure(true)")
                });
                if !fn_has_secure_true {
                    push_structural_finding(
                        edb,
                        node,
                        "fdai-ql/insecure-cookie",
                        "CWE-614",
                        "Sensitive cookie without 'Secure' attribute",
                        "warning",
                        &mut seen_ids,
                        &mut findings,
                    );
                }
            }
        }
    }

    // 5. CFG Auth-Dominance check (CWE-306): state-mutating admin/delete route missing authentication guard
    for fm in &edb.functions {
        if !fm.is_route_entry || fm.has_auth_guard {
            continue;
        }
        let fn_name_lower = edb.sym(fm.bare_name).to_ascii_lowercase();
        let is_privileged_route = fn_name_lower.contains("delete_user")
            || fn_name_lower.contains("admin_")
            || fn_name_lower.contains("grant_role")
            || fn_name_lower.contains("drop_table");
        if is_privileged_route {
            if let Some(fn_node) = edb.nodes.get(fm.fn_node_id as usize) {
                push_structural_finding(
                    edb,
                    fn_node,
                    "fdai-ql/missing-auth-route",
                    "CWE-306",
                    "Privileged route handler missing authentication/authorization guard",
                    "error",
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
    }

    findings.sort_by(|a, b| {
        a.file
            .cmp(&b.file)
            .then_with(|| a.line.cmp(&b.line))
            .then_with(|| a.rule_id.cmp(&b.rule_id))
    });

    let stage1_pruned_avg_pct = if prune_pcts.is_empty() {
        0.0
    } else {
        prune_pcts.iter().sum::<f64>() / (prune_pcts.len() as f64)
    };

    AnalysisReport {
        engine_version: String::from("fdai-code-analyzer/0.1.0"),
        edb_digest: edb.edb_digest.clone(),
        total_nodes: edb.nodes.len(),
        total_edges: edb.edges.len(),
        total_functions: edb.functions.len(),
        findings,
        vetoed_by_smt_count,
        stage1_pruned_avg_pct,
        summary_cache_hits: total_cache_hits,
        summary_cache_misses: total_cache_misses,
        peak_rss_bytes: guard.peak_rss_bytes,
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
        coverage_limits,
    }
}
