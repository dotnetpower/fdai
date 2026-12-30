// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Declarative `mode: taint` FDQL / Semgrep-Compatible YAML Compiler & WCOJ/IFDS/SMT v2 Executor
//! (`fdql_taint_compiler.rs`, `#![forbid(unsafe_code)]`).
//!
//! Compiles external or built-in declarative taint rules (`pattern-sources`, `pattern-sanitizers`,
//! `pattern-sinks`) directly into live WCOJ Leapfrog Triejoin Datalog + DPLL(T) SMT v2 feasibility
//! checks over `CodeEdb`, enabling zero-recompile multi-file custom taint rules.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use analyzer_edb::{AnalysisBudget, CodeEdb, NodeKind};
use serde::{Deserialize, Serialize};

use crate::fdql_engine::{
    eval_wcoj_relational_taint, match_metavar_pattern, strip_inline_comments,
};
use crate::smt_veto::{is_node_chain_feasible, SmtVerdict};

/// Declarative `mode: taint` rule with source, propagator, sanitizer, and sink metavariable patterns.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FdqlTaintRule {
    pub id: String,
    pub cwe_id: String,
    pub severity: String,
    pub title: String,
    #[serde(default)]
    pub languages: Vec<String>,
    #[serde(default)]
    pub sources: Vec<String>,
    #[serde(default)]
    pub propagators: Vec<String>,
    #[serde(default)]
    pub sanitizers: Vec<String>,
    #[serde(default)]
    pub sinks: Vec<String>,
}

/// Verified taint finding produced by compiling a `FdqlTaintRule` through WCOJ Datalog + SMT v2.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FdqlTaintFinding {
    pub rule_id: String,
    pub cwe_id: String,
    pub severity: String,
    pub title: String,
    pub src_node_id: u32,
    pub sink_node_id: u32,
    pub hop_count: usize,
}

/// Parses Semgrep-compatible `mode: taint` YAML or JSON rulepacks (`pattern-sources`, `pattern-sanitizers`, `pattern-sinks`).
#[must_use]
pub fn parse_fdql_taint_rules(raw_text: &str) -> Vec<FdqlTaintRule> {
    let trimmed = raw_text.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if trimmed.starts_with('[') {
        if let Ok(v) = serde_json::from_str::<Vec<FdqlTaintRule>>(trimmed) {
            return v
                .into_iter()
                .filter(|r| !r.sources.is_empty() && !r.sinks.is_empty())
                .collect();
        }
    }
    if trimmed.starts_with('{') {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
            if let Some(arr) = val.get("rules") {
                if let Ok(v) = serde_json::from_value::<Vec<FdqlTaintRule>>(arr.clone()) {
                    return v
                        .into_iter()
                        .filter(|r| !r.sources.is_empty() && !r.sinks.is_empty())
                        .collect();
                }
            }
        }
    }

    let mut rules: Vec<FdqlTaintRule> = Vec::new();
    let mut current: Option<FdqlTaintRule> = None;
    let mut is_taint_mode = false;
    let mut section = "";

    let clean_val = |v: &str| -> String { v.trim().trim_matches(['"', '\'']).to_owned() };

    for raw_line in trimmed.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("- id:") {
            if let Some(prev) = current.take() {
                if is_taint_mode && !prev.sources.is_empty() && !prev.sinks.is_empty() {
                    rules.push(prev);
                }
            }
            is_taint_mode = false;
            section = "";
            current = Some(FdqlTaintRule {
                id: clean_val(rest),
                cwe_id: String::from("CWE-20"),
                severity: String::from("error"),
                title: String::from("Declarative FDQL mode:taint vulnerability"),
                ..FdqlTaintRule::default()
            });
            continue;
        }
        let Some(ref mut cur) = current else {
            continue;
        };
        if let Some(rest) = line.strip_prefix("mode:") {
            is_taint_mode = clean_val(rest).eq_ignore_ascii_case("taint");
        } else if line.starts_with("pattern-sources:") {
            section = "sources";
            is_taint_mode = true;
        } else if line.starts_with("pattern-propagators:") {
            section = "propagators";
            is_taint_mode = true;
        } else if line.starts_with("pattern-sanitizers:") {
            section = "sanitizers";
        } else if line.starts_with("pattern-sinks:") {
            section = "sinks";
            is_taint_mode = true;
        } else if let Some(rest) = line
            .strip_prefix("- pattern:")
            .or_else(|| line.strip_prefix("pattern:"))
        {
            let p = clean_val(rest);
            if !p.is_empty() {
                match section {
                    "sources" => cur.sources.push(p),
                    "propagators" => cur.propagators.push(p),
                    "sanitizers" => cur.sanitizers.push(p),
                    "sinks" => cur.sinks.push(p),
                    _ => {}
                }
            }
        } else if let Some(rest) = line.strip_prefix("message:").or_else(|| line.strip_prefix("title:")) {
            cur.title = clean_val(rest);
        } else if let Some(rest) = line.strip_prefix("severity:") {
            let s = clean_val(rest).to_ascii_lowercase();
            cur.severity = if matches!(s.as_str(), "error" | "critical" | "high") {
                String::from("error")
            } else {
                String::from("warning")
            };
        } else if let Some(rest) = line.strip_prefix("cwe:").or_else(|| line.strip_prefix("cwe_id:")) {
            cur.cwe_id = clean_val(rest);
        } else if let Some(rest) = line.strip_prefix("languages:") {
            for item in rest.trim().trim_matches(['[', ']']).split(',') {
                let l = clean_val(item);
                if !l.is_empty() {
                    cur.languages.push(l);
                }
            }
        }
    }
    if let Some(last) = current {
        if is_taint_mode && !last.sources.is_empty() && !last.sinks.is_empty() {
            rules.push(last);
        }
    }
    rules
}

/// Evaluates declarative `mode: taint` rules by binding AST source/sanitizer/sink nodes and
/// executing live WCOJ Leapfrog Triejoin Datalog reachability + DPLL(T) SMT v2 dead-branch veto.
#[must_use]
pub fn evaluate_fdql_taint_rules(edb: &CodeEdb, rules: &[FdqlTaintRule]) -> Vec<FdqlTaintFinding> {
    if rules.is_empty() || edb.nodes.is_empty() {
        return Vec::new();
    }
    let budget = AnalysisBudget {
        max_paths_per_rule: 32,
        max_path_steps: 48,
        timeout_ms: 3_000,
        ..AnalysisBudget::default()
    };

    let mut findings = Vec::new();
    let mut seen: BTreeSet<(String, u32)> = BTreeSet::new();

    for rule in rules {
        if rule.sources.is_empty() || rule.sinks.is_empty() {
            continue;
        }
        let mut src_nodes: Vec<u32> = Vec::new();
        let mut san_nodes: Vec<u32> = Vec::new();
        let mut sink_nodes: Vec<u32> = Vec::new();

        for node in &edb.nodes {
            if !matches!(
                node.kind,
                NodeKind::Param
                    | NodeKind::Var
                    | NodeKind::CallSite
                    | NodeKind::FieldAccess
                    | NodeKind::Expr
            ) {
                continue;
            }
            let lang_str = node.language.as_str();
            if !rule.languages.is_empty()
                && !rule
                    .languages
                    .iter()
                    .any(|l| l.eq_ignore_ascii_case("all") || l.eq_ignore_ascii_case(lang_str))
            {
                continue;
            }
            let raw_snip = edb.sym(node.code_snippet);
            if raw_snip.is_empty() || raw_snip.len() > 2048 {
                continue;
            }
            // Strip inline comments before matching so attackers cannot spoof sanitizers with `/* sanitize(x) */` (`RT-HN-04`).
            let snip = strip_inline_comments(raw_snip);
            if rule.sources.iter().any(|p| {
                let mut b = BTreeMap::new();
                match_metavar_pattern(p, &snip, &mut b)
            }) {
                src_nodes.push(node.id);
            }
            if rule.sanitizers.iter().any(|p| {
                let mut b = BTreeMap::new();
                match_metavar_pattern(p, &snip, &mut b)
            }) {
                san_nodes.push(node.id);
            }
            if rule.sinks.iter().any(|p| {
                let mut b = BTreeMap::new();
                match_metavar_pattern(p, &snip, &mut b)
            }) {
                sink_nodes.push(node.id);
            }
        }

        if src_nodes.is_empty() || sink_nodes.is_empty() {
            continue;
        }
        let wcoj_hits = eval_wcoj_relational_taint(edb, &src_nodes, &sink_nodes, &san_nodes, budget);
        for hit in wcoj_hits {
            if matches!(
                is_node_chain_feasible(edb, &[hit.src_node_id, hit.sink_node_id]),
                SmtVerdict::Unsat { .. }
            ) {
                continue;
            }
            if seen.insert((rule.id.clone(), hit.sink_node_id)) {
                findings.push(FdqlTaintFinding {
                    rule_id: rule.id.clone(),
                    cwe_id: rule.cwe_id.clone(),
                    severity: rule.severity.clone(),
                    title: rule.title.clone(),
                    src_node_id: hit.src_node_id,
                    sink_node_id: hit.sink_node_id,
                    hop_count: hit.iterations.max(1),
                });
            }
        }
    }

    findings
}

#[cfg(test)]
mod tests {
    use super::*;
    use analyzer_edb::{EdgeKind, Language, SemanticTier, SourceSpan};

    #[test]
    fn declarative_mode_taint_yaml_tracks_multihop_flow_and_vetoes_sanitizer() {
        let yaml = r#"
rules:
  - id: custom/taint-custom-sink
    mode: taint
    cwe: CWE-918
    severity: ERROR
    languages: [python]
    message: "Untrusted webhook URL flows into internal HTTP client"
    pattern-sources:
      - pattern: get_untrusted_webhook($REQ)
    pattern-sanitizers:
      - pattern: verify_webhook_host($URL)
    pattern-sinks:
      - pattern: internal_http_post($TARGET)
"#;
        let rules = parse_fdql_taint_rules(yaml);
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].sources.len(), 1);
        assert_eq!(rules[0].sanitizers.len(), 1);
        assert_eq!(rules[0].sinks.len(), 1);

        let mut edb = CodeEdb::new();
        let fid = edb.intern("svc.py");
        let sp = |l: u32| SourceSpan { file_id: fid, start_line: l, start_col: 1, end_line: l, end_col: 40 };
        let n_src = edb.add_node(NodeKind::CallSite, Language::Python, "get_untrusted_webhook", "get_untrusted_webhook", "Call", 0, sp(1), "u = get_untrusted_webhook(req)");
        let n_var = edb.add_node(NodeKind::Var, Language::Python, "u", "u", "Var", 0, sp(2), "u = fwd");
        let n_sink = edb.add_node(NodeKind::CallSite, Language::Python, "internal_http_post", "internal_http_post", "Call", 0, sp(3), "internal_http_post(u)");
        edb.add_edge(n_src, n_var, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb.add_edge(n_var, n_sink, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);

        // Safe-Twin sanitized path
        let n_src2 = edb.add_node(NodeKind::CallSite, Language::Python, "get_untrusted_webhook", "get_untrusted_webhook", "Call", 0, sp(10), "u2 = get_untrusted_webhook(req)");
        let n_san = edb.add_node(NodeKind::CallSite, Language::Python, "verify_webhook_host", "verify_webhook_host", "Call", 0, sp(11), "safe_u = verify_webhook_host(u2)");
        let n_sink2 = edb.add_node(NodeKind::CallSite, Language::Python, "internal_http_post", "internal_http_post", "Call", 0, sp(12), "internal_http_post(safe_u)");
        edb.add_edge(n_src2, n_san, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb.add_edge(n_san, n_sink2, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb.finalize();

        let hits = evaluate_fdql_taint_rules(&edb, &rules);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].sink_node_id, n_sink);
    }
}
