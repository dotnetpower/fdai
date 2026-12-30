// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Built-in 500k-Node Explosion-Defense Stress Benchmark & 8-Ecosystem Vulnerable/Safe-Twin Parity Suite.


use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Instant;

use analyzer_datalog_ifds::{
    run_ifds_taint_analysis, IfdsQueryConfig, IncrementalSummaryCache,
};
use analyzer_edb::{
    current_process_rss_bytes, AnalysisBudget, BudgetGuard, CodeEdb, EdgeKind, Language, NodeKind,
    SemanticTier, SourceSpan,
};
use analyzer_frontends::{extract_units_to_edb, extract_units_with_props, SourceUnit};
use analyzer_rules::{analyze_edb_with_rules, default_flow_rules, MadCatalog};
use serde::Serialize;

mod part1_stressbenchreceipt;
#[allow(unused_imports)]
pub use part1_stressbenchreceipt::{StressBenchReceipt, TwinCaseOutcome, ParitySuiteReceipt, run_explosion_stress_benchmark, run_high_density_reachable_stress, run_8lang_safe_twin_parity_suite, OwaspCategoryScore, OwaspBenchmarkReceipt, run_owasp_java_benchmark, run_owasp_python_benchmark, run_realworld_cve_benchmark, run_multifile_cve_benchmark, run_oss_corpus_audit};
mod part2_run_enterprise_80_benchmark;
#[allow(unused_imports)]
pub use part2_run_enterprise_80_benchmark::{run_enterprise_80_benchmark, run_core2_100_benchmark, run_real_cve_commits_100_benchmark, run_juliet_c_60_benchmark, run_dx_verify_benchmark, run_securibench_micro_benchmark, run_singularity_arena_7crown, run_framework_multifile_app_suite, run_apex_arena_10crown, run_causal_counterfactual_suite, run_causal_chokepoint_autofix4_suite, run_logos_arena_12crown, run_ontology_distillation_suite, run_ontology_compound_chain_suite, run_nous_arena_14crown};
#[allow(unused_imports)]
use part2_run_enterprise_80_benchmark::{LabeledSuiteCase, eval_labeled_suite, run_full_repo_blind_owasp};
mod part3_run_whitebox_evasion_suite;
#[allow(unused_imports)]
pub use part3_run_whitebox_evasion_suite::{run_whitebox_evasion_suite, run_sota_llm_challenge_suite, run_aegis_arena_16crown};
