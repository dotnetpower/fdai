// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Explosion-proof IFDS/IDE summary tabulation, Stage-1 Roaring pruning,
//! WCOJ Leapfrog Triejoin, Stratified Semi-Naive Datalog, and compressed Proof DAG.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub mod alias_async_typestate;
pub mod datalog;
pub mod ifds;
pub mod stage1_prune;
pub mod wcoj;

pub use alias_async_typestate::{
    apply_alias_and_async_overlay, build_alias_and_async_overlay, evaluate_generic_typestate,
    AliasAsyncOverlay, TypestateViolation,
};

pub use datalog::{
    eval_stratified_program, stratify_program, Atom, DatalogEvalOutcome, DatalogProgram,
    DatalogRule, StratifyError, Term,
};
pub use ifds::{
    run_ifds_taint_analysis, run_ifds_taint_analysis_with_fwd, AccessPath, FunctionFlowSummary,
    IfdsAnalysisResult, IfdsQueryConfig, IncrementalSummaryCache, MaterializedFlowPath, ProofDag,
    ProofNode,
};
pub use stage1_prune::{
    compute_forward_reach, prune_forward_backward, prune_with_precomputed_forward,
    Stage1PruneResult, Stage1PruneStats,
};
pub use wcoj::{leapfrog_intersect, projected_column_domain, SortedCursor};

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use analyzer_edb::{
        AnalysisBudget, BudgetGuard, CodeEdb, ColumnarRelation, DiskSpillArena, EdgeKind,
        Language, NodeKind, SemanticTier, SourceSpan,
    };

    use super::*;

    #[test]
    fn wcoj_leapfrog_intersects_triangle_without_cartesian_blowup() {
        let mut r_edge = ColumnarRelation::new("edge", 2);
        r_edge.push_unchecked(vec![1, 2]);
        r_edge.push_unchecked(vec![2, 3]);
        r_edge.push_unchecked(vec![1, 3]);
        r_edge.push_unchecked(vec![3, 4]);
        r_edge.canonicalize();

        let mut edb = BTreeMap::new();
        edb.insert(String::from("edge"), r_edge);

        let prog = DatalogProgram {
            rules: vec![DatalogRule {
                head_relation: String::from("triangle"),
                head_terms: vec![
                    Term::Var(String::from("x")),
                    Term::Var(String::from("y")),
                    Term::Var(String::from("z")),
                ],
                body: vec![
                    Atom::pos("edge", vec![Term::Var(String::from("x")), Term::Var(String::from("y"))]),
                    Atom::pos("edge", vec![Term::Var(String::from("y")), Term::Var(String::from("z"))]),
                    Atom::pos("edge", vec![Term::Var(String::from("x")), Term::Var(String::from("z"))]),
                ],
            }],
        };

        let mut guard = BudgetGuard::new(AnalysisBudget::default());
        let mut arena = DiskSpillArena::new(None).ok();
        let res = eval_stratified_program(&prog, edb, &mut guard, arena.as_mut());
        assert!(res.is_ok());
        if let Ok(out) = res {
            let tri = out.relations.get("triangle");
            assert_eq!(tri.map(ColumnarRelation::len), Some(1));
            assert!(tri.is_some_and(|r| r.contains(&[1, 2, 3])));
        }
    }

    #[test]
    fn non_stratifiable_negative_cycle_fails_closed() {
        let prog = DatalogProgram {
            rules: vec![DatalogRule {
                head_relation: String::from("p"),
                head_terms: vec![Term::Var(String::from("x"))],
                body: vec![
                    Atom::pos("dom", vec![Term::Var(String::from("x"))]),
                    Atom::neg("p", vec![Term::Var(String::from("x"))]),
                ],
            }],
        };
        let err = stratify_program(&prog);
        assert!(matches!(
            err,
            Err(StratifyError::NonStratifiableNegationCycle { .. })
        ));
    }

    #[test]
    fn ifds_separates_call_contexts_and_disjoint_fields() {
        let mut edb = CodeEdb::new();
        let f = edb.intern("svc.py");
        let sp = SourceSpan {
            file_id: f,
            start_line: 1,
            start_col: 1,
            end_line: 1,
            end_col: 10,
        };
        // Caller A (tainted) -> id(x) -> sink_a (vulnerable)
        // Caller B (safe)    -> id(x) -> sink_b (MUST NOT be tainted!)
        let src_a = edb.add_node(NodeKind::Param, Language::Python, "req_a", "a.req", "str", 1, sp, "req");
        let safe_b = edb.add_node(NodeKind::Literal, Language::Python, "const_b", "b.c", "str", 2, sp, "'ok'");
        let id_param = edb.add_node(NodeKind::Param, Language::Python, "x", "id.x", "str", 3, sp, "x");
        let id_ret = edb.add_node(NodeKind::Return, Language::Python, "ret", "id.ret", "str", 3, sp, "return x");
        let sink_a = edb.add_node(NodeKind::CallSite, Language::Python, "exec_a", "db.execute", "", 1, sp, "execute(a)");
        let sink_b = edb.add_node(NodeKind::CallSite, Language::Python, "exec_b", "db.execute", "", 2, sp, "execute(b)");

        edb.add_edge(src_a, id_param, EdgeKind::ArgToParam, "", 101, "", SemanticTier::TierAPureRust);
        edb.add_edge(safe_b, id_param, EdgeKind::ArgToParam, "", 102, "", SemanticTier::TierAPureRust);
        edb.add_edge(id_param, id_ret, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb.add_edge(id_ret, sink_a, EdgeKind::ReturnToCall, "", 101, "", SemanticTier::TierAPureRust);
        edb.add_edge(id_ret, sink_b, EdgeKind::ReturnToCall, "", 102, "", SemanticTier::TierAPureRust);

        // Field sensitivity: store into `.unsafe_name`, load `.safe_id` -> MUST NOT taint sink_field!
        let obj = edb.add_node(NodeKind::Var, Language::Python, "obj", "a.obj", "User", 1, sp, "obj");
        let sink_field = edb.add_node(NodeKind::CallSite, Language::Python, "exec_f", "db.execute", "", 1, sp, "execute(obj.safe_id)");
        edb.add_edge(src_a, obj, EdgeKind::FieldStore, "unsafe_name", 0, "", SemanticTier::TierAPureRust);
        edb.add_edge(obj, sink_field, EdgeKind::FieldLoad, "safe_id", 0, "", SemanticTier::TierAPureRust);

        edb.finalize();

        let cfg = IfdsQueryConfig {
            rule_id: String::from("CWE-89"),
            sanitizer_context: String::from("sql"),
            sources: vec![src_a],
            sinks: vec![sink_a, sink_b, sink_field],
            barriers: Vec::new(),
            use_stage1_pruning: true,
        };
        let mut cache = IncrementalSummaryCache::new();
        let mut guard = BudgetGuard::new(AnalysisBudget::default());
        let res = run_ifds_taint_analysis(&edb, &cfg, &mut cache, &mut guard);
        assert_eq!(res.paths.len(), 1);
        assert_eq!(res.paths[0].sink_node, sink_a);
    }

    #[test]
    fn a_flow_with_too_many_nested_fields_is_still_checked_to_the_end() {
        let mut edb = CodeEdb::new();
        let f = edb.intern("tree.rs");
        let sp = SourceSpan {
            file_id: f,
            start_line: 1,
            start_col: 1,
            end_line: 1,
            end_col: 10,
        };
        let mut node = |kind, name: &str| {
            edb.add_node(kind, Language::Rust, name, name, "T", 1, sp, name)
        };
        let source = node(NodeKind::Param, "input");
        let tree = node(NodeKind::Var, "tree");
        let sink = node(NodeKind::CallSite, "exec");
        let other = node(NodeKind::CallSite, "exec_other");
        let unused = node(NodeKind::Var, "unused");
        edb.add_edge(source, tree, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        // `tree.a = tree`, `tree.b = tree`, .. makes 12^4 different nested paths.
        for index in 0..12 {
            let field = format!("f{index}");
            edb.add_edge(tree, tree, EdgeKind::FieldStore, &field, 0, "", SemanticTier::TierAPureRust);
        }
        edb.add_edge(tree, sink, EdgeKind::FieldLoad, "f3", 0, "", SemanticTier::TierAPureRust);
        edb.add_edge(unused, other, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb.finalize();

        let run = |max_facts: usize| {
            let config = IfdsQueryConfig {
                rule_id: String::from("CWE-89"),
                sanitizer_context: String::from("sql"),
                sources: vec![source],
                sinks: vec![sink, other],
                barriers: Vec::new(),
                use_stage1_pruning: true,
            };
            let mut guard = BudgetGuard::new(AnalysisBudget {
                max_facts,
                ..AnalysisBudget::default()
            });
            run_ifds_taint_analysis(&edb, &config, &mut IncrementalSummaryCache::new(), &mut guard)
        };
        let codes = |limits: &[analyzer_edb::CoverageLimit]| -> Vec<String> {
            limits.iter().map(|limit| limit.code.clone()).collect()
        };
        let merged = run(1_000);
        assert!(merged.violation.is_none());
        assert!(merged.paths.iter().any(|path| path.sink_node == sink));
        assert!(merged.paths.iter().all(|path| path.sink_node != other));
        let merged_codes = codes(&merged.coverage_limits);
        assert!(merged_codes.contains(&String::from("analysis.nested_fields_merged")), "{merged_codes:?}");
        assert!(!merged_codes.contains(&String::from("budget.max_facts_exceeded")), "{merged_codes:?}");
        // With room for every path, the exact search is enough.
        let exact = run(1_000_000);
        assert!(exact.violation.is_none());
        assert!(!codes(&exact.coverage_limits).contains(&String::from("analysis.nested_fields_merged")));
    }

    #[test]
    fn mutual_recursion_cycle_and_tight_budget_fail_closed_without_oom() {
        let mut edb = CodeEdb::new();
        let f = edb.intern("rec.rs");
        let sp = SourceSpan {
            file_id: f,
            start_line: 1,
            start_col: 1,
            end_line: 1,
            end_col: 10,
        };
        let n0 = edb.add_node(NodeKind::Param, Language::Rust, "a", "f.a", "str", 1, sp, "a");
        let n1 = edb.add_node(NodeKind::Param, Language::Rust, "b", "g.b", "str", 2, sp, "b");
        let sink = edb.add_node(NodeKind::CallSite, Language::Rust, "exec", "db.exec", "", 2, sp, "exec(b)");
        // Mutual recursive call cycle: n0 -> n1 -> n0 (with distinct call sites)
        edb.add_edge(n0, n1, EdgeKind::ArgToParam, "", 1, "", SemanticTier::TierAPureRust);
        edb.add_edge(n1, n0, EdgeKind::ArgToParam, "", 2, "", SemanticTier::TierAPureRust);
        edb.add_edge(n1, sink, EdgeKind::DefUse, "", 0, "", SemanticTier::TierAPureRust);
        edb.finalize();

        let cfg = IfdsQueryConfig {
            rule_id: String::from("CWE-89"),
            sanitizer_context: String::from("sql"),
            sources: vec![n0],
            sinks: vec![sink],
            barriers: Vec::new(),
            use_stage1_pruning: true,
        };
        let mut cache = IncrementalSummaryCache::new();
        let mut guard = BudgetGuard::new(AnalysisBudget::default());
        let res = run_ifds_taint_analysis(&edb, &cfg, &mut cache, &mut guard);
        assert_eq!(res.paths.len(), 1);
        assert!(res.violation.is_none());

        // Tight budget on Datalog transitive closure must fail closed cleanly.
        let mut rel = ColumnarRelation::new("edge", 2);
        for i in 0_u32..50 {
            rel.push_unchecked(vec![i, i + 1]);
        }
        rel.canonicalize();
        let mut init = BTreeMap::new();
        init.insert(String::from("edge"), rel);
        let prog = DatalogProgram {
            rules: vec![
                DatalogRule {
                    head_relation: String::from("reach"),
                    head_terms: vec![Term::Var(String::from("x")), Term::Var(String::from("y"))],
                    body: vec![Atom::pos("edge", vec![Term::Var(String::from("x")), Term::Var(String::from("y"))])],
                },
                DatalogRule {
                    head_relation: String::from("reach"),
                    head_terms: vec![Term::Var(String::from("x")), Term::Var(String::from("z"))],
                    body: vec![
                        Atom::pos("reach", vec![Term::Var(String::from("x")), Term::Var(String::from("y"))]),
                        Atom::pos("edge", vec![Term::Var(String::from("y")), Term::Var(String::from("z"))]),
                    ],
                },
            ],
        };
        let tight = AnalysisBudget {
            max_facts: 80,
            max_iterations: 3,
            ..AnalysisBudget::default()
        };
        let mut tight_guard = BudgetGuard::new(tight);
        let out = eval_stratified_program(&prog, init, &mut tight_guard, None);
        assert!(out.is_ok());
        if let Ok(o) = out {
            assert!(o.violation.is_some());
            assert!(!o.coverage_limits.is_empty());
        }
    }

    #[test]
    fn multi_stratum_negation_and_disk_spill_roundtrip() {
        // 3-stratum program:
        // Stratum 0: reach(x,y) = edge(x,y); reach(x,z) = reach(x,y), edge(y,z)
        // Stratum 1: unguarded(x,y) = reach(x,y), !sanitized(x)
        // Stratum 2: alert(y) = unguarded(x,y), sink(y), !neutral(y)
        let mut r_edge = ColumnarRelation::new("edge", 2);
        for i in 0_u32..1_200 {
            r_edge.push_unchecked(vec![i, i + 1]);
        }
        r_edge.push_unchecked(vec![9000, 9001]);
        r_edge.push_unchecked(vec![9001, 9002]);
        r_edge.canonicalize();

        let mut r_san = ColumnarRelation::new("sanitized", 1);
        r_san.push_unchecked(vec![9000]);
        r_san.canonicalize();

        let mut r_sink = ColumnarRelation::new("sink", 1);
        r_sink.push_unchecked(vec![5]);
        r_sink.push_unchecked(vec![9002]);
        r_sink.canonicalize();

        let mut r_neutral = ColumnarRelation::new("neutral", 1);
        r_neutral.push_unchecked(vec![9999]);
        r_neutral.canonicalize();

        let mut init = BTreeMap::new();
        init.insert(String::from("edge"), r_edge);
        init.insert(String::from("sanitized"), r_san);
        init.insert(String::from("sink"), r_sink);
        init.insert(String::from("neutral"), r_neutral);

        let prog = DatalogProgram {
            rules: vec![
                DatalogRule {
                    head_relation: String::from("direct"),
                    head_terms: vec![Term::Var(String::from("x")), Term::Var(String::from("y"))],
                    body: vec![Atom::pos("edge", vec![Term::Var(String::from("x")), Term::Var(String::from("y"))])],
                },
                DatalogRule {
                    head_relation: String::from("unguarded"),
                    head_terms: vec![Term::Var(String::from("x")), Term::Var(String::from("y"))],
                    body: vec![
                        Atom::pos("direct", vec![Term::Var(String::from("x")), Term::Var(String::from("y"))]),
                        Atom::neg("sanitized", vec![Term::Var(String::from("x"))]),
                    ],
                },
                DatalogRule {
                    head_relation: String::from("alert"),
                    head_terms: vec![Term::Var(String::from("y"))],
                    body: vec![
                        Atom::pos("unguarded", vec![Term::Var(String::from("x")), Term::Var(String::from("y"))]),
                        Atom::pos("sink", vec![Term::Var(String::from("y"))]),
                        Atom::neg("neutral", vec![Term::Var(String::from("y"))]),
                    ],
                },
            ],
        };

        // Low spill watermark forces cold stratum spill to DiskSpillArena!
        let budget = AnalysisBudget {
            spill_watermark_bytes: 1_024,
            ..AnalysisBudget::default()
        };
        let mut guard = BudgetGuard::new(budget);
        let mut arena = DiskSpillArena::new(None).ok();
        let res = eval_stratified_program(&prog, init, &mut guard, arena.as_mut());
        assert!(res.is_ok());
        if let Ok(out) = res {
            let alerts = out.relations.get("alert");
            assert_eq!(alerts.map(ColumnarRelation::len), Some(2));
            assert!(alerts.is_some_and(|a| a.contains(&[5]) && a.contains(&[9002])));
            assert!(out.spilled_relations >= 1);
        }
    }
}
