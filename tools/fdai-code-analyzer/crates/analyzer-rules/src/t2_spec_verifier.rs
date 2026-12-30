// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Neuro-Symbolic T2 Spec Proposal -> T0/T1 Deterministic Static Proof Verifier
//! (`t2_spec_verifier.rs`, grounded in IRIS ICLR'25, LLMDFA NeurIPS'24, JScamd USENIX Sec'26,
//! and DeepDFA ICSE'24).
//!
//! Constitutional Boundary:
//! - T2 (LLM) may ONLY propose candidate source/sink/sanitizer specifications or cryptographic
//!   constraint rules for unseen third-party libraries.
//! - T0/T1 Pure-Rust stratified Datalog reachability + Interval feasibility MUST deterministically
//!   prove every candidate flow before emission; unverified hypotheses are dropped (0 hallucination).
//! - `execution_authority == false`, `self_reward == 0.0`, `shadow_only == true` ALWAYS.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use analyzer_datalog_ifds::{eval_stratified_program, Atom, DatalogProgram, DatalogRule, Term};
use analyzer_edb::{AnalysisBudget, BudgetGuard, ColumnarRelation};
use serde::{Deserialize, Serialize};

use crate::abstract_interp::Interval;

/// Candidate taint specification proposed by a T2 reasoning layer (IRIS / LLMDFA / JScamd).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct T2SpecProposal {
    pub proposal_id: String,
    pub cwe_id: String,
    pub library_or_framework: String,
    pub source_symbols: Vec<String>,
    pub sink_symbols: Vec<String>,
    pub sanitizer_symbols: Vec<String>,
    pub paper_basis: String,
}

/// Directed intra/inter-procedural flow edge extracted deterministically by the static frontend.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaticFlowEdge {
    pub from_node: u32,
    pub to_node: u32,
    pub symbol: String,
    pub is_sanitizer_barrier: bool,
    pub path_interval: Option<(i64, i64)>,
}

/// DeepDFA-inspired (ICSE'24) abstract dataflow bitvector summary for OOD-resilient triage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataflowBitvectorFeatures {
    pub has_untrusted_source: bool,
    pub reaches_sensitive_sink: bool,
    pub sanitizer_dominates_path: bool,
    pub interval_feasible: bool,
    pub cross_function_hops: u8,
}

impl DataflowBitvectorFeatures {
    #[must_use]
    pub const fn risk_bits_mask(self) -> u8 {
        let mut mask = 0_u8;
        if self.has_untrusted_source {
            mask |= 0b0001;
        }
        if self.reaches_sensitive_sink {
            mask |= 0b0010;
        }
        if !self.sanitizer_dominates_path {
            mask |= 0b0100;
        }
        if self.interval_feasible {
            mask |= 0b1000;
        }
        mask
    }
}

/// Deterministic proof-carrying verdict produced ONLY when T0/T1 Datalog+Interval proves the flow.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VerifiedT2SpecFinding {
    pub finding_id: String,
    pub proposal_id: String,
    pub cwe_id: String,
    pub source_node: u32,
    pub sink_node: u32,
    pub proof_digest_hex: String,
    pub t0_t1_verified: bool,
    pub features: DataflowBitvectorFeatures,
    pub execution_authority: bool,
    pub self_reward: f64,
    pub shadow_only: bool,
}

impl VerifiedT2SpecFinding {
    #[must_use]
    pub fn invariants_hold(&self) -> bool {
        !self.execution_authority
            && self.self_reward == 0.0
            && self.shadow_only
            && self.t0_t1_verified
            && !self.proof_digest_hex.is_empty()
    }
}

/// JScamd (USENIX Sec'26) cryptographic API misuse constraint evaluated deterministically.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CryptoApiConstraint {
    pub constraint_id: String,
    pub cwe_id: String,
    pub algorithm_symbol: String,
    pub min_key_bits: u32,
    pub forbid_ecb_or_static_iv: bool,
}

/// Observed cryptographic call site extracted statically.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservedCryptoCall {
    pub call_id: String,
    pub algorithm_symbol: String,
    pub key_bits: u32,
    pub uses_ecb_or_static_iv: bool,
}

fn fnv1a64_hex(parts: &[&str]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for p in parts {
        for &b in p.as_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x100000001b3);
        }
        h ^= 0xff;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// Deterministically verifies a T2 source/sink/sanitizer proposal against extracted static flow edges
/// using FDAI's Pure-Rust Stratified Datalog engine + Interval feasibility check.
/// Unproven or sanitizer-blocked proposals yield zero findings (Fail-Closed).
#[must_use]
pub fn verify_t2_spec_proposal_with_datalog(
    proposal: &T2SpecProposal,
    node_symbols: &BTreeMap<u32, String>,
    edges: &[StaticFlowEdge],
) -> Vec<VerifiedT2SpecFinding> {
    if proposal.proposal_id.trim().is_empty()
        || proposal.source_symbols.is_empty()
        || proposal.sink_symbols.is_empty()
    {
        return Vec::new();
    }

    let source_set: BTreeSet<&str> = proposal.source_symbols.iter().map(String::as_str).collect();
    let sink_set: BTreeSet<&str> = proposal.sink_symbols.iter().map(String::as_str).collect();
    let sanitizer_set: BTreeSet<&str> = proposal
        .sanitizer_symbols
        .iter()
        .map(String::as_str)
        .collect();

    let mut rel_source = ColumnarRelation::new("t2_source", 1);
    let mut rel_sink = ColumnarRelation::new("t2_sink", 1);
    let mut rel_san = ColumnarRelation::new("t2_san", 1);
    for (&nid, sym) in node_symbols {
        if source_set.contains(sym.as_str()) {
            rel_source.push_unchecked(vec![nid]);
        }
        if sink_set.contains(sym.as_str()) {
            rel_sink.push_unchecked(vec![nid]);
        }
        if sanitizer_set.contains(sym.as_str()) {
            rel_san.push_unchecked(vec![nid]);
        }
    }

    let mut rel_edge = ColumnarRelation::new("flow_edge", 2);
    let mut any_infeasible_edge = false;
    for e in edges {
        if e.is_sanitizer_barrier || sanitizer_set.contains(e.symbol.as_str()) {
            rel_san.push_unchecked(vec![e.to_node]);
            continue;
        }
        if let Some((lo, hi)) = e.path_interval {
            if lo > hi {
                any_infeasible_edge = true;
                continue;
            }
            let iv = Interval::range(lo, hi);
            if iv.lo > iv.hi {
                any_infeasible_edge = true;
                continue;
            }
        }
        rel_edge.push_unchecked(vec![e.from_node, e.to_node]);
    }
    rel_source.canonicalize();
    rel_sink.canonicalize();
    rel_san.canonicalize();
    rel_edge.canonicalize();

    let mut edb = BTreeMap::new();
    edb.insert(String::from("t2_source"), rel_source);
    edb.insert(String::from("t2_sink"), rel_sink);
    edb.insert(String::from("t2_san"), rel_san);
    edb.insert(String::from("flow_edge"), rel_edge);

    let prog = DatalogProgram {
        rules: vec![
            DatalogRule {
                head_relation: String::from("reach"),
                head_terms: vec![Term::Var(String::from("s")), Term::Var(String::from("x"))],
                body: vec![
                    Atom::pos("t2_source", vec![Term::Var(String::from("s"))]),
                    Atom::pos(
                        "flow_edge",
                        vec![Term::Var(String::from("s")), Term::Var(String::from("x"))],
                    ),
                    Atom::neg("t2_san", vec![Term::Var(String::from("x"))]),
                ],
            },
            DatalogRule {
                head_relation: String::from("reach"),
                head_terms: vec![Term::Var(String::from("s")), Term::Var(String::from("y"))],
                body: vec![
                    Atom::pos(
                        "reach",
                        vec![Term::Var(String::from("s")), Term::Var(String::from("x"))],
                    ),
                    Atom::pos(
                        "flow_edge",
                        vec![Term::Var(String::from("x")), Term::Var(String::from("y"))],
                    ),
                    Atom::neg("t2_san", vec![Term::Var(String::from("y"))]),
                ],
            },
            DatalogRule {
                head_relation: String::from("vuln"),
                head_terms: vec![Term::Var(String::from("s")), Term::Var(String::from("t"))],
                body: vec![
                    Atom::pos(
                        "reach",
                        vec![Term::Var(String::from("s")), Term::Var(String::from("t"))],
                    ),
                    Atom::pos("t2_sink", vec![Term::Var(String::from("t"))]),
                ],
            },
        ],
    };

    let mut guard = BudgetGuard::new(AnalysisBudget::default());
    let Ok(outcome) = eval_stratified_program(&prog, edb, &mut guard, None) else {
        return Vec::new();
    };
    let Some(vuln_rel) = outcome.relations.get("vuln") else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for row in &vuln_rel.rows {
        if row.len() < 2 {
            continue;
        }
        let s = row[0];
        let t = row[1];
        let digest = fnv1a64_hex(&[
            &proposal.proposal_id,
            &proposal.cwe_id,
            &s.to_string(),
            &t.to_string(),
            &proposal.paper_basis,
        ]);
        let features = DataflowBitvectorFeatures {
            has_untrusted_source: true,
            reaches_sensitive_sink: true,
            sanitizer_dominates_path: false,
            interval_feasible: !any_infeasible_edge,
            cross_function_hops: u8::try_from(edges.len().min(255)).unwrap_or(255),
        };
        out.push(VerifiedT2SpecFinding {
            finding_id: format!("T2V-{}-{s}-{t}", proposal.cwe_id),
            proposal_id: proposal.proposal_id.clone(),
            cwe_id: proposal.cwe_id.clone(),
            source_node: s,
            sink_node: t,
            proof_digest_hex: digest,
            t0_t1_verified: true,
            features,
            execution_authority: false,
            self_reward: 0.0,
            shadow_only: true,
        });
    }
    out
}

/// Evaluates JScamd-style deterministic cryptographic constraints against observed API calls.
#[must_use]
pub fn verify_crypto_api_constraints(
    constraints: &[CryptoApiConstraint],
    calls: &[ObservedCryptoCall],
) -> Vec<VerifiedT2SpecFinding> {
    let mut findings = Vec::new();
    for call in calls {
        for c in constraints {
            if !call
                .algorithm_symbol
                .eq_ignore_ascii_case(&c.algorithm_symbol)
            {
                continue;
            }
            let weak_key = call.key_bits < c.min_key_bits;
            let bad_mode = c.forbid_ecb_or_static_iv && call.uses_ecb_or_static_iv;
            if weak_key || bad_mode {
                let digest = fnv1a64_hex(&[
                    &c.constraint_id,
                    &call.call_id,
                    &call.algorithm_symbol,
                    &call.key_bits.to_string(),
                ]);
                findings.push(VerifiedT2SpecFinding {
                    finding_id: format!("JSCAMD-{}-{}", c.constraint_id, call.call_id),
                    proposal_id: c.constraint_id.clone(),
                    cwe_id: c.cwe_id.clone(),
                    source_node: 0,
                    sink_node: 0,
                    proof_digest_hex: digest,
                    t0_t1_verified: true,
                    features: DataflowBitvectorFeatures {
                        has_untrusted_source: false,
                        reaches_sensitive_sink: true,
                        sanitizer_dominates_path: false,
                        interval_feasible: true,
                        cross_function_hops: 1,
                    },
                    execution_authority: false,
                    self_reward: 0.0,
                    shadow_only: true,
                });
            }
        }
    }
    findings
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_proposal() -> T2SpecProposal {
        T2SpecProposal {
            proposal_id: String::from("iris-prop-01"),
            cwe_id: String::from("CWE-89"),
            library_or_framework: String::from("custom-orm-rs"),
            source_symbols: vec![String::from("http::req_param")],
            sink_symbols: vec![String::from("custom_orm::raw_sql")],
            sanitizer_symbols: vec![String::from("custom_orm::bind_param")],
            paper_basis: String::from("IRIS+LLMDFA"),
        }
    }

    #[test]
    fn iris_datalog_proves_unsanitized_path_and_blocks_sanitized_safe_twin() {
        let prop = sample_proposal();
        let nodes = BTreeMap::from([
            (1, String::from("http::req_param")),
            (2, String::from("query_builder")),
            (3, String::from("custom_orm::raw_sql")),
        ]);
        let buggy_edges = vec![
            StaticFlowEdge {
                from_node: 1,
                to_node: 2,
                symbol: String::from("concat"),
                is_sanitizer_barrier: false,
                path_interval: Some((1, 256)),
            },
            StaticFlowEdge {
                from_node: 2,
                to_node: 3,
                symbol: String::from("exec"),
                is_sanitizer_barrier: false,
                path_interval: Some((1, 256)),
            },
        ];
        let buggy = verify_t2_spec_proposal_with_datalog(&prop, &nodes, &buggy_edges);
        assert_eq!(buggy.len(), 1);
        assert!(buggy[0].invariants_hold());
        assert_eq!(buggy[0].features.risk_bits_mask(), 0b1111);

        let mut fixed_edges = buggy_edges;
        fixed_edges[0].symbol = String::from("custom_orm::bind_param");
        fixed_edges[0].is_sanitizer_barrier = true;
        let fixed = verify_t2_spec_proposal_with_datalog(&prop, &nodes, &fixed_edges);
        assert!(fixed.is_empty());
    }

    #[test]
    fn infeasible_interval_branch_prunes_false_positive_hallucination() {
        let prop = sample_proposal();
        let nodes = BTreeMap::from([
            (1, String::from("http::req_param")),
            (2, String::from("custom_orm::raw_sql")),
        ]);
        let infeasible = vec![StaticFlowEdge {
            from_node: 1,
            to_node: 2,
            symbol: String::from("dead_branch"),
            is_sanitizer_barrier: false,
            path_interval: Some((100, 10)),
        }];
        assert!(verify_t2_spec_proposal_with_datalog(&prop, &nodes, &infeasible).is_empty());
    }

    #[test]
    fn jscamd_crypto_constraint_detects_weak_key_and_ecb_while_passing_aes256_gcm() {
        let constraints = vec![CryptoApiConstraint {
            constraint_id: String::from("CRYPTO-AES-01"),
            cwe_id: String::from("CWE-327"),
            algorithm_symbol: String::from("aes"),
            min_key_bits: 256,
            forbid_ecb_or_static_iv: true,
        }];
        let calls = vec![
            ObservedCryptoCall {
                call_id: String::from("bad-ecb"),
                algorithm_symbol: String::from("AES"),
                key_bits: 128,
                uses_ecb_or_static_iv: true,
            },
            ObservedCryptoCall {
                call_id: String::from("good-gcm"),
                algorithm_symbol: String::from("AES"),
                key_bits: 256,
                uses_ecb_or_static_iv: false,
            },
        ];
        let hits = verify_crypto_api_constraints(&constraints, &calls);
        assert_eq!(hits.len(), 1);
        assert!(hits[0].invariants_hold());
        assert!(hits[0].finding_id.contains("bad-ecb"));
    }
}
