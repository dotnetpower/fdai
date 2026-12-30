// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Live `CodeEdb` Scanner Dispatcher for Research-Backed Security Engines (`research_live_dispatch.rs`).
//!
//! Connects `fdai-code-analyzer`'s live scan loop (`part4_wave12_srp_dispatch.rs`) directly to:
//! - **ARGUS (USENIX Sec'23)** (`cicd_taint_flow`) on `Language::IaCWorkflow` nodes
//! - **JScamd (USENIX Sec'26)** (`t2_spec_verifier::verify_crypto_api_constraints`) on crypto call sites
//! - **BACAgent (ACM CCS'26)** (`bac_role_matrix::evaluate_bac_role_matrix`) on web route handlers

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use analyzer_edb::{CodeEdb, EdbNode, Language, NodeKind};

use crate::bac_role_matrix::{
    evaluate_bac_role_matrix, EndpointAccessSpec, EndpointSensitivity,
};
use crate::cicd_taint_flow::{analyze_workflow_staged_taint, WorkflowStepSpec};
use crate::t2_spec_verifier::{
    verify_crypto_api_constraints, CryptoApiConstraint, ObservedCryptoCall,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveResearchHit {
    pub rule_id: String,
    pub cwe_id: String,
    pub title: String,
    pub severity: String,
}

#[must_use]
pub fn evaluate_live_research_node(
    node: &EdbNode,
    raw_snippet: &str,
    lower: &str,
) -> Vec<LiveResearchHit> {
    let mut out = Vec::new();
    // Safe-Twin self-scan guard: never trigger on rule-matcher definitions themselves.
    if lower.contains("contains(") || lower.contains("fdai-ql/") {
        return out;
    }

    if node.language == Language::IaCWorkflow
        && matches!(
            node.kind,
            NodeKind::WorkflowStep | NodeKind::IacResource | NodeKind::CallSite
        )
    {
        let uses_action = raw_snippet
            .lines()
            .find_map(|l| l.trim().strip_prefix("uses:").map(action_reference));
        let step = WorkflowStepSpec {
            step_id: format!("n{}", node.id),
            env_bindings: BTreeMap::new(),
            run_script: raw_snippet.contains("${{").then(|| raw_snippet.to_owned()),
            uses_action,
            outputs_written: BTreeMap::new(),
            uses_safe_env_indirection: false,
        };
        for hit in analyze_workflow_staged_taint(&[step]) {
            out.push(LiveResearchHit {
                rule_id: format!("fdai-ql/argus-{}", hit.sink_kind),
                cwe_id: hit.cwe_id.to_owned(),
                title: format!(
                    "ARGUS CI/CD taint detected ({}): {}",
                    hit.sink_kind, hit.source_expr
                ),
                severity: String::from("error"),
            });
        }
    }

    if matches!(node.kind, NodeKind::CallSite | NodeKind::Expr)
        && (lower.contains("aes-128-ecb")
            || lower.contains("aes_ecb")
            || lower.contains("cipher.mode_ecb")
            || (lower.contains("createcipheriv") && lower.contains("ecb")))
    {
        let constraints = vec![CryptoApiConstraint {
            constraint_id: String::from("JSCAMD-AES-ECB"),
            cwe_id: String::from("CWE-327"),
            algorithm_symbol: String::from("AES"),
            min_key_bits: 256,
            forbid_ecb_or_static_iv: true,
        }];
        let call = ObservedCryptoCall {
            call_id: format!("n{}", node.id),
            algorithm_symbol: String::from("AES"),
            key_bits: if lower.contains("128") { 128 } else { 256 },
            uses_ecb_or_static_iv: true,
        };
        for hit in verify_crypto_api_constraints(&constraints, &[call]) {
            out.push(LiveResearchHit {
                rule_id: String::from("fdai-ql/jscamd-crypto-ecb-or-weak-key"),
                cwe_id: hit.cwe_id,
                title: String::from(
                    "JScamd verified cryptographic misuse: insecure ECB mode or key length < 256 bits",
                ),
                severity: String::from("error"),
            });
        }
    }

    if matches!(node.kind, NodeKind::CallSite | NodeKind::Function | NodeKind::Expr)
        && lower.contains("/admin/")
        && (lower.contains("role(\"viewer\")") || lower.contains("allow_anonymous"))
    {
        let priv_roles = BTreeSet::from([String::from("admin"), String::from("owner")]);
        let ep = EndpointAccessSpec {
            endpoint_id: format!("n{}", node.id),
            path: String::from("/admin/*"),
            sensitivity: EndpointSensitivity::AdminPrivileged,
            required_roles: vec![String::from("viewer")],
            checks_object_ownership: false,
            mutates_state: true,
        };
        for hit in evaluate_bac_role_matrix(&[ep], &priv_roles) {
            out.push(LiveResearchHit {
                rule_id: format!("fdai-ql/bacagent-{}", hit.kind),
                cwe_id: hit.cwe_id.to_owned(),
                title: hit.detail,
                severity: String::from("error"),
            });
        }
    }

    out
}

/// Whole-EDB multi-step ARGUS CI/CD workflow taint pass: groups ordered `Language::IaCWorkflow`
/// step nodes by file and traces cross-step `outputs -> steps.<id>.outputs.<k> -> run:` taint.
#[must_use]
pub fn evaluate_live_research_whole_edb(edb: &CodeEdb) -> Vec<(u32, LiveResearchHit)> {
    let mut by_file: BTreeMap<u32, Vec<(u32, u32, &str)>> = BTreeMap::new();
    for node in &edb.nodes {
        if node.language != Language::IaCWorkflow {
            continue;
        }
        if !matches!(
            node.kind,
            NodeKind::WorkflowStep | NodeKind::IacResource | NodeKind::CallSite
        ) {
            continue;
        }
        let snip = edb.sym(node.code_snippet);
        if snip.trim().is_empty() {
            continue;
        }
        by_file
            .entry(node.span.file_id.0)
            .or_default()
            .push((node.span.start_line, node.id, snip));
    }

    let mut out = Vec::new();
    for (_fid, mut entries) in by_file {
        entries.sort_by_key(|(line, id, _)| (*line, *id));
        let mut step_specs = Vec::with_capacity(entries.len());
        let mut step_to_node: BTreeMap<String, u32> = BTreeMap::new();
        for (_line, nid, snip) in &entries {
            let step_id = snip
                .lines()
                .find_map(|l| {
                    l.trim()
                        .strip_prefix("id:")
                        .map(|s| s.trim().trim_matches(['"', '\'']).to_owned())
                })
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("n{nid}"));
            let mut outputs_written = BTreeMap::new();
            let mut env_bindings = BTreeMap::new();
            for line in snip.lines() {
                let t = line.trim();
                if let Some(rest) = t.strip_prefix("output:") {
                    if let Some((k, v)) = rest.split_once('=') {
                        outputs_written.insert(k.trim().to_owned(), v.trim().to_owned());
                    }
                } else if t.contains("GITHUB_OUTPUT") {
                    if let Some((lhs, _)) = t.split_once(">>") {
                        let cleaned = lhs
                            .trim()
                            .trim_start_matches("run:")
                            .trim()
                            .trim_start_matches("echo")
                            .trim()
                            .trim_matches(['"', '\'']);
                        if let Some((k, v)) = cleaned.split_once('=') {
                            outputs_written.insert(k.trim().to_owned(), v.trim().to_owned());
                        }
                    }
                } else if let Some(rest) = t.strip_prefix("env:") {
                    if let Some((k, v)) = rest.split_once('=') {
                        env_bindings.insert(k.trim().to_owned(), v.trim().to_owned());
                    }
                }
            }
            step_to_node.insert(step_id.clone(), *nid);
            step_specs.push(WorkflowStepSpec {
                step_id,
                env_bindings,
                run_script: snip.contains("${{").then(|| (*snip).to_owned()),
                uses_action: None,
                outputs_written,
                uses_safe_env_indirection: false,
            });
        }
        for hit in analyze_workflow_staged_taint(&step_specs) {
            if hit.sink_kind != "staged_output_shell_injection"
                && hit.sink_kind != "env_expression_shell_injection"
            {
                continue;
            }
            if let Some(&nid) = step_to_node.get(&hit.step_id) {
                out.push((
                    nid,
                    LiveResearchHit {
                        rule_id: format!("fdai-ql/argus-cross-step-{}", hit.sink_kind),
                        cwe_id: hit.cwe_id.to_owned(),
                        title: format!(
                            "ARGUS cross-step CI/CD taint chain ({}): {}",
                            hit.taint_chain.join(" -> "),
                            hit.source_expr
                        ),
                        severity: String::from("error"),
                    },
                ));
            }
        }
    }
    out
}

/// The action of a `uses:` line, without quotes and without a comment such as `# v4.1.0`.
fn action_reference(value: &str) -> String {
    let value = value.split(" #").next().unwrap_or(value);
    value.trim().trim_matches(['"', '\'']).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_comment_does_not_hide_the_pinned_commit() {
        let pinned = "actions/checkout@b4ffde65f46336ab88eb53be808477a3936bae11";
        assert_eq!(action_reference(&format!(" {pinned} # v4.1.0")), pinned);
        assert_eq!(action_reference(&format!(" \"{pinned}\"")), pinned);
        assert_eq!(action_reference(" a/b@main # b4ffde6"), "a/b@main");
    }
    use analyzer_edb::{SourceSpan, SymId};

    fn dummy_node(id: u32, language: Language, kind: NodeKind) -> EdbNode {
        EdbNode {
            id,
            kind,
            language,
            name: SymId(0),
            qual_name: SymId(0),
            type_name: SymId(0),
            enclosing_fn: 0,
            span: SourceSpan {
                file_id: SymId(0),
                start_line: 1,
                start_col: 1,
                end_line: 1,
                end_col: 40,
            },
            code_snippet: SymId(0),
            active_guards: Vec::new(),
            sanitizer_domains: Vec::new(),
            field_key: SymId(0),
            is_route_entry: false,
            is_constant_literal: false,
            int_range: None,
            const_str: None,
        }
    }

    #[test]
    fn live_dispatch_catches_argus_workflow_jscamd_ecb_and_bacagent_admin_route_with_zero_fp() {
        let wf = dummy_node(1, Language::IaCWorkflow, NodeKind::WorkflowStep);
        let raw_wf = "uses: actions/checkout@v4\nrun: echo \"${{ github.event.issue.title }}\"";
        let wf_hits = evaluate_live_research_node(&wf, raw_wf, &raw_wf.to_ascii_lowercase());
        assert_eq!(wf_hits.len(), 2);

        let crypto = dummy_node(2, Language::TypeScript, NodeKind::CallSite);
        let raw_crypto = "crypto.createCipheriv('aes-128-ecb', key, '')";
        let c_hits =
            evaluate_live_research_node(&crypto, raw_crypto, &raw_crypto.to_ascii_lowercase());
        assert_eq!(c_hits.len(), 1);
        assert_eq!(c_hits[0].cwe_id, "CWE-327");

        let route = dummy_node(3, Language::Rust, NodeKind::Function);
        let raw_route = "router.post(\"/api/admin/rotate\").allow_anonymous()";
        let r_hits =
            evaluate_live_research_node(&route, raw_route, &raw_route.to_ascii_lowercase());
        assert_eq!(r_hits.len(), 1);
        assert_eq!(r_hits[0].cwe_id, "CWE-863");

        let benign = "crypto.createCipheriv('aes-256-gcm', key, nonce)";
        assert!(evaluate_live_research_node(&crypto, benign, benign).is_empty());

        let self_rule = "if lower.contains(\"aes-128-ecb\") { emit(\"fdai-ql/jscamd\"); }";
        assert!(evaluate_live_research_node(&crypto, self_rule, self_rule).is_empty());
    }

    #[test]
    fn whole_edb_argus_pass_detects_cross_step_workflow_output_injection() {
        let mut edb = CodeEdb::new();
        let fid = edb.intern(".github/workflows/release.yml");
        let s1 = edb.intern("id: parse\noutput: title=${{ github.event.issue.title }}");
        let s2 = edb.intern("id: deploy\nrun: echo \"${{ steps.parse.outputs.title }}\"");
        let mut n1 = dummy_node(0, Language::IaCWorkflow, NodeKind::WorkflowStep);
        n1.span.file_id = fid;
        n1.span.start_line = 10;
        n1.code_snippet = s1;
        let mut n2 = dummy_node(1, Language::IaCWorkflow, NodeKind::WorkflowStep);
        n2.span.file_id = fid;
        n2.span.start_line = 20;
        n2.code_snippet = s2;
        edb.nodes.push(n1);
        edb.nodes.push(n2);

        let hits = evaluate_live_research_whole_edb(&edb);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].0, 1);
        assert_eq!(hits[0].1.cwe_id, "CWE-78");
        assert!(hits[0].1.rule_id.contains("argus-cross-step"));

        // Real GitHub Actions `>> "$GITHUB_OUTPUT"` syntax must also propagate cross-step taint
        let mut edb2 = CodeEdb::new();
        let fid2 = edb2.intern(".github/workflows/ci.yml");
        let g1 = edb2.intern(
            "id: meta\nrun: echo \"branch=${{ github.event.pull_request.head.ref }}\" >> \"$GITHUB_OUTPUT\"",
        );
        let g2 = edb2.intern("id: tag\nrun: git tag \"${{ steps.meta.outputs.branch }}\"");
        let mut m1 = dummy_node(0, Language::IaCWorkflow, NodeKind::WorkflowStep);
        m1.span.file_id = fid2;
        m1.span.start_line = 5;
        m1.code_snippet = g1;
        let mut m2 = dummy_node(1, Language::IaCWorkflow, NodeKind::WorkflowStep);
        m2.span.file_id = fid2;
        m2.span.start_line = 12;
        m2.code_snippet = g2;
        edb2.nodes.push(m1);
        edb2.nodes.push(m2);
        let gh_hits = evaluate_live_research_whole_edb(&edb2);
        assert_eq!(gh_hits.len(), 1);
        assert_eq!(gh_hits[0].0, 1);
    }
}
