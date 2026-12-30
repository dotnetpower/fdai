// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! FDAI-QL Rule Engine, Typestate & Interval Abstract Interpretation, and 3-Stage Execution Pipeline.
//!
//! Combines:
//! - Stage 1: Roaring-style `SparseBitset` Forward ∩ Backward Pruning
//! - Stage 2: Context-Sensitive + Field-Sensitive IFDS Summary Tabulation + Proof DAG + Salsa Cache
//! - Stage 3: Bounded SMT Dead-Branch Veto
//! - Structural/Typestate/Interval checks (CWE-416 UAF, CWE-415 Double-Free, CWE-369 Div-by-Zero,
//!   CWE-295 TLS Bypass, CWE-306 Missing Auth on Route Sink, IaC Privileged Config).


use std::borrow::Cow;
use std::collections::BTreeSet;
use std::time::Instant;

use analyzer_datalog_ifds::{
    evaluate_generic_typestate, IfdsQueryConfig, IncrementalSummaryCache,
};
use crate::fdql_engine::{
    eval_wcoj_relational_taint_with_limits, evaluate_fdql_ruleset_with_limits, FdqlRule,
};
use analyzer_edb::{
    sha256_hex, AnalysisBudget, BudgetGuard, CodeEdb, CoverageLimit, EdgeKind, Language, NodeKind,
};
use serde::{Deserialize, Serialize};

use crate::causal_chokepoint::{compute_global_causal_chokepoints, CausalChokepointSummary};
use crate::causal_scm::{evaluate_finding_causal_scm, CausalScmReceipt, CausalVerdict};
use crate::ontology_attack_chain::{
    synthesize_ontology_security_projection, OntologySecurityProjection,
};
use crate::compliance::{
    find_matching_suppression, lookup_cwe_meta, parse_audited_inline_suppression,
    InlineSuppressionDirective, SuppressedFindingRecord,
};
use crate::hot_causal_generalizer::UniversalSinkPillar;
use crate::interproc_sink_summary::rust_sink_is_inert;
use crate::hot_monitor::{
    apply_causal_bipolar_hot_binding, apply_tot_resweep_outcome, evaluate_finding_hot_meta,
    summarize_report_hot, FindingHotMeta, ReportHotSummary,
};
use crate::mad_loader::MadCatalog;
use crate::matched_literal::{acts_on, is_only_literal, without_matched_literals};
use crate::smt_veto::{is_node_chain_feasible, SmtVerdict};

mod part1_flowrulespec;
#[allow(unused_imports)]
pub use part1_flowrulespec::{FlowRuleSpec, FindingStep, AnalyzerFinding, VetoedFindingRecord, AnalysisReport, apply_audited_suppressions, default_flow_rules, analyze_edb_with_rules};
#[allow(unused_imports)]
use part1_flowrulespec::{enrich_finding_compliance_with_edb, collect_sources_slice, collect_sources, collect_all_sinks_slice, collect_all_sinks_single_pass, has_redos_nested_quantifier, resolve_incoming_const_strings, is_secret_literal_rule, is_placeholder_secret_token_value, all_quoted_literals_are_short_prefixes, is_verified_secret_redactor_op, push_structural_finding, finding_location, node_to_step};
mod part2_analyze_edb_with_rules_and_f;
#[allow(unused_imports)]
pub use part2_analyze_edb_with_rules_and_f::{analyze_edb_with_rules_and_fdql};
#[allow(unused_imports)]
use part2_analyze_edb_with_rules_and_f::{StructuralEvalCtx, run_structural_eval_scoped, alloc_expr_has_true_mul, is_analyzer_self_meta_call, structural_trigger_automaton};
mod part3_evaluate_structural_node_sli;
#[allow(unused_imports)]
use part3_evaluate_structural_node_sli::{evaluate_structural_node_slice};

mod part4_wave12_srp_dispatch;
use part4_wave12_srp_dispatch::dispatch_wave12_srp_engines;
