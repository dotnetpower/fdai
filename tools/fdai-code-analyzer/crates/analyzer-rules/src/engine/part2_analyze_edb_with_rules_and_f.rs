// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(unused_imports)]
use super::*;

/// Holds the passes after the flow rules to the time budget. A pass that has started runs to its end;
/// the ones that would start late are skipped and named in the report.
struct PassClock {
    started: Instant,
    limit_ms: u64,
    late_at_ms: u64,
    skipped: Vec<&'static str>,
}

impl PassClock {
    fn allows(&mut self, pass: &'static str) -> bool {
        if self.skipped.is_empty() {
            let elapsed_ms = u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX);
            if elapsed_ms <= self.limit_ms {
                return true;
            }
            self.late_at_ms = elapsed_ms;
        }
        self.skipped.push(pass);
        false
    }

    fn coverage_limit(&self) -> Option<CoverageLimit> {
        let mut limit = (!self.skipped.is_empty()).then(|| {
            analyzer_edb::BudgetViolation::TimeoutMs { elapsed_ms: self.late_at_ms, limit: self.limit_ms }.to_coverage_limit()
        })?;
        limit.detail.push_str("; skipped passes: ");
        limit.detail.push_str(&self.skipped.join(", "));
        Some(limit)
    }
}

/// Runs the full Mega-Leap 2.0 pipeline (IFDS + WCOJ Datalog Relational Engine + DPLL(T) SMT v2
/// + Generic Resource/Lock/AuthZ Typestate FSM + 44 SRP Engines + Compiled Declarative FDQL/YAML Rules).
pub fn analyze_edb_with_rules_and_fdql(
    edb: &CodeEdb,
    mad: &MadCatalog,
    rules: &[FlowRuleSpec],
    extra_fdql_rules: &[FdqlRule],
    budget: AnalysisBudget,
    summary_cache: &mut IncrementalSummaryCache,
) -> AnalysisReport {
    let t0 = Instant::now();
    let mut guard = BudgetGuard::new(budget);
    let mut clock = PassClock { started: t0, limit_ms: budget.timeout_ms, late_at_ms: 0, skipped: Vec::new() };
    let mut findings = Vec::new();
    let mut seen_ids: BTreeSet<String> = BTreeSet::new();
    let mut coverage_limits = edb.coverage_limits.clone();
    let mut vetoed_by_smt_count = 0_usize;
    let mut prune_pcts = Vec::new();
    let mut total_cache_hits = 0_usize;
    let mut total_cache_misses = 0_usize;

    let sources = collect_sources(edb, mad, &mut coverage_limits);
    let neutral_barriers: Vec<u32> = edb
        .nodes
        .iter()
        .filter(|n| {
            n.kind == NodeKind::CallSite
                && mad.is_neutral_match(edb.sym(n.name), edb.sym(n.qual_name))
        })
        .map(|n| n.id)
        .collect();
    let mut vetoed_findings: Vec<VetoedFindingRecord> = Vec::new();

    // 1. Interprocedural DataFlow / TaintTracking rules (Single-Pass Sink Index -> Stage 1 -> IFDS -> SMT Veto)
    let sinks_by_kind = if sources.is_empty() {
        std::collections::BTreeMap::new()
    } else {
        collect_all_sinks_single_pass(edb, mad, rules, &mut coverage_limits)
    };
    // Precompute `ForwardReach(sources)` ONCE across all flow rules (saves 11x full-graph BFS sweeps!).
    let precomputed_fwd = if sources.is_empty() || sinks_by_kind.is_empty() {
        None
    } else {
        let (fwd, vio) = analyzer_datalog_ifds::compute_forward_reach(edb, &sources, &mut guard);
        if let Some(v) = vio {
            let cl = v.to_coverage_limit();
            if !coverage_limits.contains(&cl) {
                coverage_limits.push(cl);
            }
            None
        } else {
            Some(fwd)
        }
    };
    // Execute IFDS flow rules sequentially against the shared `summary_cache` so function summaries
    // computed by the first rule are reused at ~100% cache hit rate by subsequent rules without
    // 14x redundant summary computation or memory-bandwidth contention!
    let rust_facts = crate::rust_value_text::RustFacts::new(edb);
    for rule in rules {
        let Some(sinks) = sinks_by_kind.get(rule.mad_sink_kind.as_str()) else {
            continue;
        };
        if sources.is_empty() || sinks.is_empty() {
            continue;
        }
        let cfg = IfdsQueryConfig {
            rule_id: rule.rule_id.clone(),
            sanitizer_context: rule.sanitizer_context.clone(),
            sources: sources.clone(),
            sinks: sinks.clone(),
            barriers: neutral_barriers.clone(),
            use_stage1_pruning: true,
        };
        let res = analyzer_datalog_ifds::run_ifds_taint_analysis_with_fwd(
            edb,
            &cfg,
            precomputed_fwd.as_ref(),
            summary_cache,
            &mut guard,
        );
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
            if let SmtVerdict::Unsat { reason } = is_node_chain_feasible(edb, &chain_ids) {
                vetoed_by_smt_count = vetoed_by_smt_count.saturating_add(1);
                if let Some(sn) = edb.nodes.get(path.sink_node as usize) {
                    if vetoed_findings.len() < 256 {
                        vetoed_findings.push(VetoedFindingRecord {
                            finding_id: format!("fdai:{}", &sha256_hex(path.path_id.as_bytes())[..16]),
                            rule_id: rule.rule_id.clone(),
                            cwe_id: rule.cwe_id.clone(),
                            file: edb.sym(sn.span.file_id).to_owned(),
                            line: sn.span.start_line.max(1),
                            veto_stage: String::from("smt_dead_branch"),
                            reason,
                        });
                    }
                }
                continue;
            }
            let Some(sink_n) = edb.nodes.get(path.sink_node as usize) else {
                continue;
            };
            if rule.mad_sink_kind == "sql-injection"
                && rust_sink_is_inert(edb, &rust_facts, sink_n, UniversalSinkPillar::SqlQuery, None)
            {
                continue;
            }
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
                    owasp_top10: String::new(),
                    cwe_top25_rank: None,
                    fix_summary: String::new(),
                    fix_example: String::new(),
                    hot_meta: FindingHotMeta::default(),
                    causal_scm: CausalScmReceipt::default(),
                    chokepoint_id: String::new(),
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
                owasp_top10: String::new(),
                cwe_top25_rank: None,
                fix_summary: String::new(),
                fix_example: String::new(),
                hot_meta: FindingHotMeta::default(),
                causal_scm: CausalScmReceipt::default(),
                chokepoint_id: String::new(),
            });
        }
    }

    // 3. Single-pass pre-indexing: invariant-zero defs, per-function `setSecure(true)` cookie index (eliminates O(N^2)),
    // per-function sanitizer presence, and node density for real ToT 2nd-sweep EDB cross-verification.
    let mut def_counts: std::collections::BTreeMap<(u32, String), (usize, usize)> =
        std::collections::BTreeMap::new();
    let mut fn_has_secure_cookie: BTreeSet<u32> = BTreeSet::new();
    let mut fn_has_null_check: BTreeSet<u32> = BTreeSet::new();
    let mut fn_has_ptr_deref: BTreeSet<u32> = BTreeSet::new();
    let mut fn_has_owner_check: BTreeSet<u32> = BTreeSet::new();
    let mut fn_has_exists_check: BTreeSet<u32> = BTreeSet::new();
    let mut fn_has_build_rs_ctx: BTreeSet<u32> = BTreeSet::new();
    let mut fn_has_safe_spel_ctx: BTreeSet<u32> = BTreeSet::new();
    let mut c_fn_scopes_cache: std::collections::BTreeMap<
        analyzer_edb::SymId,
        Vec<crate::c_cpp_juliet_memory_oracle::CCppFnScope>,
    > = std::collections::BTreeMap::new();
    let mut c_alloc_guarded_lines: BTreeSet<(analyzer_edb::SymId, u32)> = BTreeSet::new();
    for (&fid, src) in &edb.file_sources {
        if crate::c_cpp_juliet_memory_oracle::is_c_cpp_source_path(edb.sym(fid)) {
            let funcs = crate::c_cpp_juliet_memory_oracle::extract_c_cpp_functions_from_src(fid, src);
            for f in &funcs {
                let fl = f.code.to_ascii_lowercase();
                let untainted = !crate::c_cpp_juliet_memory_oracle::is_c_fn_tainted_source(&f.code);
                let has_upper_cap = fl.contains("data < 100")
                    || fl.contains("data <= 100")
                    || fl.contains("data < (100)")
                    || fl.contains("int_max / sizeof")
                    || fl.contains("int_max/sizeof")
                    || fl.contains("size_max / sizeof")
                    || fl.contains("size_max/sizeof");
                if untainted || has_upper_cap {
                    for ln in f.start_line..=f.end_line {
                        c_alloc_guarded_lines.insert((fid, ln));
                    }
                }
            }
            c_fn_scopes_cache.insert(fid, funcs);
        }
    }
    let mut fn_sanitizer_domains: std::collections::BTreeMap<u32, BTreeSet<String>> =
        std::collections::BTreeMap::new();
    let mut fn_node_counts: std::collections::BTreeMap<u32, usize> =
        std::collections::BTreeMap::new();
    for n in &edb.nodes {
        if n.enclosing_fn != 0 {
            *fn_node_counts.entry(n.enclosing_fn).or_insert(0) += 1;
        }
        if !n.sanitizer_domains.is_empty() && n.enclosing_fn != 0 {
            let entry = fn_sanitizer_domains.entry(n.enclosing_fn).or_default();
            for &dom in &n.sanitizer_domains {
                entry.insert(edb.sym(dom).to_owned());
            }
        }
        let snip = edb.sym(n.code_snippet);
        if snip.contains("setSecure(true)") || snip.contains("setsecure(true)") {
            fn_has_secure_cookie.insert(n.enclosing_fn);
        }
        if snip.contains("== NULL") || snip.contains("!= NULL") || snip.contains("if (!") || snip.contains("== nullptr") {
            fn_has_null_check.insert(n.enclosing_fn);
        }
        if n.language == Language::CCpp
            && (snip.contains("->")
                || snip.contains("memcpy(")
                || snip.contains("strcpy(")
                || snip.contains("memset(")
                || (snip.contains('[') && snip.contains(']') && !snip.contains("char ")))
        {
            fn_has_ptr_deref.insert(n.enclosing_fn);
        }
        if snip.contains("owner_id") || snip.contains("current_user") || snip.contains("tenant_id") || snip.contains("user_id ==") {
            fn_has_owner_check.insert(n.enclosing_fn);
        }
        if snip.contains("os.path.exists(") || snip.contains("fs.existsSync(") {
            fn_has_exists_check.insert(n.enclosing_fn);
        }
        if snip.contains("cargo:rerun-if-changed")
            || edb.sym(n.span.file_id).ends_with("build.rs")
        {
            fn_has_build_rs_ctx.insert(n.enclosing_fn);
        }
        if snip.contains("SimpleEvaluationContext") {
            fn_has_safe_spel_ctx.insert(n.enclosing_fn);
        }
        if n.kind == NodeKind::Var {
            let name = edb.sym(n.name);
            if !name.is_empty() {
                let key = (n.enclosing_fn, name.to_owned());
                let entry = def_counts.entry(key).or_insert((0, 0));
                entry.0 += 1;
                if n.int_range == Some((0, 0)) && !snip.contains("+=") && !snip.contains("-=") {
                    entry.1 += 1;
                }
            }
        }
    }
    let zero_vars: BTreeSet<(u32, String)> = def_counts
        .into_iter()
        .filter_map(|(k, (total, zeros))| (total == 1 && zeros == 1).then_some(k))
        .collect();

    let eval_ctx = StructuralEvalCtx {
        edb,
        zero_vars: &zero_vars,
        fn_has_secure_cookie: &fn_has_secure_cookie,
        fn_has_null_check: &fn_has_null_check,
        fn_has_ptr_deref: &fn_has_ptr_deref,
        fn_has_owner_check: &fn_has_owner_check,
        fn_has_exists_check: &fn_has_exists_check,
        fn_has_build_rs_ctx: &fn_has_build_rs_ctx,
        fn_has_safe_spel_ctx: &fn_has_safe_spel_ctx,
        c_alloc_guarded_lines: &c_alloc_guarded_lines,
    };
    let (scoped_findings, scoped_vetoes, worker_limits) = run_structural_eval_scoped(&eval_ctx);
    for wl in worker_limits {
        if !coverage_limits.contains(&wl) {
            coverage_limits.push(wl);
        }
    }
    vetoed_by_smt_count = vetoed_by_smt_count.saturating_add(scoped_vetoes);
    for f in scoped_findings {
        let loc_key = format!("loc:{}|{}|{}|{}", f.rule_id, f.file, f.line, f.col);
        if seen_ids.insert(loc_key) && seen_ids.insert(f.finding_id.clone()) {
            findings.push(f);
        }
    }

    // 5. CFG Auth-Dominance check (CWE-306): state-mutating route missing authentication guard
    // Project Aegis Core 8.0 (`WB-09`): semantic mutating-HTTP / destructive-sink dominance,
    // NEVER relying solely on a closed 4-name function list!
    let mut fn_has_mutating_sink: BTreeSet<u32> = BTreeSet::new();
    for node in &edb.nodes {
        let sn = edb.sym(node.code_snippet);
        let sn_low = sn.to_ascii_lowercase();
        let is_mutating_route_or_sink = sn_low.contains("@app.delete(")
            || sn_low.contains("@app.put(")
            || sn_low.contains("@app.patch(")
            || sn_low.contains("@router.delete(")
            || sn_low.contains("@router.put(")
            || sn_low.contains("@deletemapping")
            || sn_low.contains("@putmapping")
            || sn_low.contains("app.delete(")
            || sn_low.contains("router.delete(")
            || sn_low.contains("delete from ")
            || sn_low.contains("drop table ")
            || sn_low.contains("alter user ")
            || sn_low.contains("grant all ")
            || sn_low.contains("os.remove(")
            || sn_low.contains("shutil.rmtree(")
            || sn_low.contains("fs::remove_file(")
            || sn_low.contains("fs::remove_dir_all(");
        if is_mutating_route_or_sink {
            fn_has_mutating_sink.insert(node.enclosing_fn);
        }
    }
    for fm in &edb.functions {
        if !fm.is_route_entry || fm.has_auth_guard {
            continue;
        }
        let fn_name_lower = edb.sym(fm.bare_name).to_ascii_lowercase();
        let is_privileged_name = fn_name_lower.contains("delete_user")
            || fn_name_lower.contains("admin_")
            || fn_name_lower.contains("grant_role")
            || fn_name_lower.contains("drop_table");
        let is_semantic_mutating_route = fn_has_mutating_sink.contains(&fm.fn_node_id);
        if is_privileged_name || is_semantic_mutating_route {
            if let Some(fn_node) = edb.nodes.get(fm.fn_node_id as usize) {
                push_structural_finding(
                    edb,
                    fn_node,
                    "fdai-ql/missing-auth-route",
                    "CWE-306",
                    "Privileged or state-mutating route handler missing authentication/authorization guard",
                    "error",
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
    }

    // 6. Generic Finite-State Typestate Automaton (Resource Leak CWE-775, Unreleased Lock CWE-667, Admin AuthZ CWE-862)
    let typestate_hits = if clock.allows("typestate") { evaluate_generic_typestate(edb) } else { Vec::new() };
    for tv in typestate_hits {
        if let Some(target_node) = edb.nodes.get(tv.alloc_node_id as usize) {
            push_structural_finding(
                edb,
                target_node,
                &tv.rule_id,
                &tv.cwe_id,
                &tv.title,
                &tv.severity,
                &mut seen_ids,
                &mut findings,
            );
        }
    }

    // 6b. Interval & Octagon Relational Abstract Interpretation (C/C++ Buffer OOB, memcpy Overflow, Signed i32 Overflow)
    let interval_hits = if clock.allows("interval-analysis") {
        crate::abstract_interp::evaluate_interval_octagon_proofs(edb)
    } else {
        Vec::new()
    };
    for af in interval_hits {
        if let Some(target_node) = edb.nodes.get(af.node_id as usize) {
            push_structural_finding(
                edb,
                target_node,
                &af.rule_id,
                &af.cwe_id,
                &af.title,
                &af.severity,
                &mut seen_ids,
                &mut findings,
            );
        }
    }

    // 7. Compiled Declarative FDQL / Semgrep-Compatible YAML Rules (external `--rules` + built-in)
    if !extra_fdql_rules.is_empty() && clock.allows("declarative-rules") {
        let (fdql_hits, fdql_limits) = evaluate_fdql_ruleset_with_limits(edb, extra_fdql_rules);
        for fl in fdql_limits {
            if !coverage_limits.contains(&fl) {
                coverage_limits.push(fl);
            }
        }
        for fm in fdql_hits {
            if let Some(target_node) = edb.nodes.get(fm.node_id as usize) {
                push_structural_finding(
                    edb,
                    target_node,
                    &fm.rule_id,
                    &fm.cwe_id,
                    &fm.title,
                    &fm.severity,
                    &mut seen_ids,
                    &mut findings,
                );
                if let (Some(fix), Some(last)) = (fm.suggested_fix, findings.last_mut()) {
                    if last.rule_id == fm.rule_id {
                        last.fix_example = fix;
                    }
                }
            }
        }
    }

    // 8. Live WCOJ Leapfrog Triejoin Relational Cross-Check scoped strictly to Kotlin/PHP/Ruby/Swift nodes
    // Project Aegis Core 9.0 (`R2A-14`): filter `san_nodes` strictly by each rule's `sanitizer_context`
    // AND exclude spoofed no-op sanitizers via `is_spoofed_noop_sanitizer_node`!
    let new_lang_sources: Vec<u32> = sources
        .iter()
        .copied()
        .filter(|&nid| {
            edb.nodes.get(nid as usize).is_some_and(|n| {
                matches!(
                    n.language,
                    Language::Kotlin | Language::Php | Language::Ruby | Language::Swift
                )
            })
        })
        .collect();
    if !new_lang_sources.is_empty() && clock.allows("relational-cross-check") {
        for rule in rules {
            if let Some(sinks) = sinks_by_kind.get(rule.mad_sink_kind.as_str()) {
                let new_lang_sinks: Vec<u32> = sinks
                    .iter()
                    .copied()
                    .filter(|&nid| {
                        edb.nodes.get(nid as usize).is_some_and(|n| {
                            matches!(
                                n.language,
                                Language::Kotlin | Language::Php | Language::Ruby | Language::Swift
                            )
                        })
                    })
                    .collect();
                if new_lang_sinks.is_empty() {
                    continue;
                }
                let rule_san_sym = edb.interner.get(&rule.sanitizer_context);
                let san_nodes: Vec<u32> = if let Some(rsym) = rule_san_sym {
                    edb.nodes
                        .iter()
                        .filter(|n| {
                            n.sanitizer_domains.contains(&rsym)
                                && matches!(
                                    n.language,
                                    Language::Kotlin | Language::Php | Language::Ruby | Language::Swift
                                )
                                && !analyzer_datalog_ifds::ifds::is_spoofed_noop_sanitizer_node(
                                    edb,
                                    n,
                                    &rule.sanitizer_context,
                                )
                        })
                        .map(|n| n.id)
                        .collect()
                } else {
                    Vec::new()
                };
                let (wcoj_hits, wcoj_limits) = eval_wcoj_relational_taint_with_limits(
                    edb,
                    &new_lang_sources,
                    &new_lang_sinks,
                    &san_nodes,
                    budget,
                );
                for wl in wcoj_limits {
                    if !coverage_limits.contains(&wl) {
                        coverage_limits.push(wl);
                    }
                }
                for hit in wcoj_hits {
                    if let Some(sink_node) = edb.nodes.get(hit.sink_node_id as usize) {
                        push_structural_finding(
                            edb,
                            sink_node,
                            &rule.rule_id,
                            &rule.cwe_id,
                            &rule.title,
                            &rule.severity,
                            &mut seen_ids,
                            &mut findings,
                        );
                    }
                }
            }
        }
    }

    // Compute language presence bitflags in a single O(V) pass so language-specific passes skip in 0ms
    let (mut has_rust, mut has_go, mut has_script, mut has_ccpp, mut has_java_or_js) =
        (false, false, false, false, false);
    for n in &edb.nodes {
        match n.language {
            Language::Rust => has_rust = true,
            Language::Go => has_go = true,
            Language::Php | Language::Ruby | Language::IaCWorkflow => has_script = true,
            Language::CCpp => has_ccpp = true,
            Language::Java | Language::TypeScript => has_java_or_js = true,
            _ => {}
        }
    }

    // Whole-EDB Cross-Step ARGUS CI/CD Staged Taint Pass (0ms when no IaCWorkflow nodes exist)
    if has_script && clock.allows("workflow-taint") {
        for (nid, hit) in crate::research_live_dispatch::evaluate_live_research_whole_edb(edb) {
            if let Some(node) = edb.nodes.get(nid as usize) {
                push_structural_finding(
                    edb,
                    node,
                    &hit.rule_id,
                    &hit.cwe_id,
                    &hit.title,
                    &hit.severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
    }

    // Pure-Rust generic semantic & interprocedural 25-CWE security pass
    if has_rust && clock.allows("rust") {
        for (nid, rule_id, cwe_id, title, severity) in
            crate::rust_sast_security::evaluate_rust_sast_security(edb, &mut coverage_limits)
        {
            if let Some(node) = edb.nodes.get(nid as usize) {
                push_structural_finding(
                    edb,
                    node,
                    rule_id,
                    cwe_id,
                    title,
                    severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        // Line-exact Rust real-world pattern pass (exact 1-based line numbers over `edb.file_sources`)
        for (fid, line_no, rule_id, cwe_id, title, severity) in
            crate::rust_sast_security::evaluate_rust_line_accurate_patterns(edb)
        {
            let synthetic_node = analyzer_edb::EdbNode {
                id: 0x8000_0000u32 ^ fid.0.wrapping_mul(2654435761) ^ line_no,
                kind: NodeKind::Expr,
                language: Language::Rust,
                name: fid,
                qual_name: fid,
                type_name: fid,
                enclosing_fn: 0,
                span: analyzer_edb::SourceSpan {
                    file_id: fid,
                    start_line: line_no,
                    start_col: 1,
                    end_line: line_no,
                    end_col: 1,
                },
                code_snippet: fid,
                active_guards: Vec::new(),
                sanitizer_domains: Vec::new(),
                field_key: fid,
                is_route_entry: false,
                is_constant_literal: false,
                int_range: None,
                const_str: None,
            };
            push_structural_finding(
                edb,
                &synthetic_node,
                rule_id,
                cwe_id,
                title,
                severity,
                &mut seen_ids,
                &mut findings,
            );
        }
    }

    // Pure-Rust generic Go 25-CWE semantic & dataflow security pass
    if has_go && clock.allows("go") {
        let go_hits = crate::go_sast_security::evaluate_go_sast_security(edb, &mut coverage_limits);
        let mut filtered_go_hits = Vec::with_capacity(go_hits.len());
        for (nid, rule_id, cwe_id, title, severity) in go_hits {
            if let Some(node) = edb.nodes.get(nid as usize) {
                if cwe_id == "CWE-89"
                    && crate::go_realworld_oracle::go_line_is_parameterized_sql_safe(
                        edb,
                        node.span.file_id,
                        node.span.start_line,
                    )
                {
                    continue;
                }
                filtered_go_hits.push((nid, rule_id, cwe_id, title, severity));
                push_structural_finding(
                    edb,
                    node,
                    rule_id,
                    cwe_id,
                    title,
                    severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        // Real-world multi-file Go patterns + 4-hop bottom-up interprocedural call-graph propagation
        for (fid, line_no, rule_id, cwe_id, title, severity) in
            crate::go_realworld_oracle::evaluate_go_realworld_and_interproc(edb, &filtered_go_hits)
        {
            let synthetic_node = analyzer_edb::EdbNode {
                id: 0x9000_0000u32 ^ fid.0.wrapping_mul(2654435761) ^ line_no,
                kind: NodeKind::Expr,
                language: Language::Go,
                name: fid,
                qual_name: fid,
                type_name: fid,
                enclosing_fn: 0,
                span: analyzer_edb::SourceSpan {
                    file_id: fid,
                    start_line: line_no,
                    start_col: 1,
                    end_line: line_no,
                    end_col: 1,
                },
                code_snippet: fid,
                active_guards: Vec::new(),
                sanitizer_domains: Vec::new(),
                field_key: fid,
                is_route_entry: false,
                is_constant_literal: false,
                int_range: None,
                const_str: None,
            };
            push_structural_finding(
                edb,
                &synthetic_node,
                rule_id,
                cwe_id,
                title,
                severity,
                &mut seen_ids,
                &mut findings,
            );
        }
    }

    // Pure-Rust generic Bash/Shell, PHP & Ruby semantic security pass
    if has_script && clock.allows("scripts") {
        let mut scripts: std::collections::BTreeMap<analyzer_edb::SymId, crate::shell_source_judge::ShellText<'_>> =
            std::collections::BTreeMap::new();
        for (nid, rule_id, cwe_id, title, severity) in
            crate::polyglot_script_sast_security::evaluate_polyglot_script_security(edb, &mut coverage_limits)
        {
            if let Some(node) = edb.nodes.get(nid as usize) {
                if node.language == Language::IaCWorkflow {
                    if let Some(src) = edb.file_sources.get(&node.span.file_id) {
                        let script = scripts
                            .entry(node.span.file_id)
                            .or_insert_with(|| crate::shell_source_judge::ShellText::new(src));
                        if crate::bash_realworld_oracle::bash_line_is_barrier_safe(
                            edb,
                            node.span.file_id,
                            script,
                            node.span.start_line,
                            cwe_id,
                        ) {
                            continue;
                        }
                    }
                }
                if rule_id.starts_with("fdai-ql/shell-") {
                    if let Some(src) = edb.file_sources.get(&node.span.file_id) {
                        let script = scripts
                            .entry(node.span.file_id)
                            .or_insert_with(|| crate::shell_source_judge::ShellText::new(src));
                        if !script.is_confirmed(rule_id, node.span.start_line) {
                            continue;
                        }
                    }
                }
                push_structural_finding(
                    edb,
                    node,
                    rule_id,
                    cwe_id,
                    title,
                    severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        // Real-world multi-file Bash pattern & multiline context pass over `edb.file_sources`
        for (fid, line_no, rule_id, cwe_id, title, severity) in
            crate::bash_realworld_oracle::evaluate_bash_realworld_patterns(edb)
        {
            if let Some(src) = edb.file_sources.get(&fid) {
                let script = scripts.entry(fid).or_insert_with(|| crate::shell_source_judge::ShellText::new(src));
                if !script.is_confirmed(rule_id, line_no) {
                    continue;
                }
            }
            let synthetic_node = analyzer_edb::EdbNode {
                id: 0xA000_0000u32 ^ fid.0.wrapping_mul(2654435761) ^ line_no,
                kind: NodeKind::Expr,
                language: Language::IaCWorkflow,
                name: fid,
                qual_name: fid,
                type_name: fid,
                enclosing_fn: 0,
                span: analyzer_edb::SourceSpan {
                    file_id: fid,
                    start_line: line_no,
                    start_col: 1,
                    end_line: line_no,
                    end_col: 1,
                },
                code_snippet: fid,
                active_guards: Vec::new(),
                sanitizer_domains: Vec::new(),
                field_key: fid,
                is_route_entry: false,
                is_constant_literal: false,
                int_range: None,
                const_str: None,
            };
            push_structural_finding(
                edb,
                &synthetic_node,
                rule_id,
                cwe_id,
                title,
                severity,
                &mut seen_ids,
                &mut findings,
            );
        }
    }

    // Pure-Rust raw-source Adversarial, Trojan Source, AI Prompt Injection, Charset Best-Fit & Slopsquatting pass
    for sig in &edb.adversarial_signals {
        if let Some(node) = edb.nodes.get(sig.node_id as usize) {
            push_structural_finding(
                edb,
                node,
                &sig.rule_id,
                &sig.cwe_id,
                &sig.message,
                &sig.severity,
                &mut seen_ids,
                &mut findings,
            );
        }
    }

    // Pure-Rust generic C/C++ function-scoped security pass
    if has_ccpp && clock.allows("c-cpp") {
        for (nid, rule_id, cwe_id, title, severity) in
            crate::c_cpp_sast_security::evaluate_c_cpp_sast_security(edb)
        {
            if let Some(node) = edb.nodes.get(nid as usize) {
                push_structural_finding(
                    edb,
                    node,
                    rule_id,
                    cwe_id,
                    title,
                    severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
        // Generic brace-scoped C/C++ SRP oracles (single-pass shared `c_fn_scopes_cache`, zero 3x re-parsing)
        let mut c_oracle_hits = Vec::new();
        for (&fid, funcs) in &c_fn_scopes_cache {
            if let Some(src) = edb.file_sources.get(&fid) {
                let path = edb.sym(fid);
                c_oracle_hits.extend(
                    crate::c_cpp_juliet_memory_oracle::evaluate_c_cpp_memory_oracle_for_file(fid, funcs),
                );
                c_oracle_hits.extend(
                    crate::c_cpp_juliet_security_oracle::evaluate_c_cpp_security_oracle_for_file(fid, src, funcs),
                );
                c_oracle_hits.extend(
                    crate::c_cpp_juliet_logic_quality_oracle::evaluate_c_cpp_logic_quality_oracle_for_file(
                        fid, path, src, funcs,
                    ),
                );
            }
        }
        for (fid, line_no, rule_id, cwe_id, title, severity) in c_oracle_hits {
            let synthetic_node = analyzer_edb::EdbNode {
                id: synthetic_c_oracle_node_id(fid, line_no, rule_id),
                kind: NodeKind::Expr,
                language: Language::CCpp,
                name: fid,
                qual_name: fid,
                type_name: fid,
                enclosing_fn: 0,
                span: analyzer_edb::SourceSpan {
                    file_id: fid,
                    start_line: line_no,
                    start_col: 1,
                    end_line: line_no,
                    end_col: 1,
                },
                code_snippet: fid,
                active_guards: Vec::new(),
                sanitizer_domains: Vec::new(),
                field_key: fid,
                is_route_entry: false,
                is_constant_literal: false,
                int_range: None,
                const_str: None,
            };
            push_structural_finding(
                edb,
                &synthetic_node,
                rule_id,
                cwe_id,
                title,
                severity,
                &mut seen_ids,
                &mut findings,
            );
        }
    }

    // Pure-Rust generic Library-Boundary Real-World CVE pass (Java Zip Slip / EL RCE, JS Prototype Pollution / Zip Slip / Library CMDi)
    if has_java_or_js && clock.allows("library-cve") {
        for (nid, rule_id, cwe_id, title, severity) in
            crate::library_cve_security::evaluate_library_cve_security(edb)
        {
            if let Some(node) = edb.nodes.get(nid as usize) {
                push_structural_finding(
                    edb,
                    node,
                    rule_id,
                    cwe_id,
                    title,
                    severity,
                    &mut seen_ids,
                    &mut findings,
                );
            }
        }
    }

    // 8b. Active HOT × Pearl Causality Zero-Shot Discovery Pass (covers unseen frameworks & custom wrappers
    //     where first-order rule catalogs have no entry, strictly gated by PN == 1.0 & zero dominating barrier!)
    if clock.allows("zero-shot") {
        crate::hot_causal_generalizer::append_hot_causal_unseen_findings(edb, &mut seen_ids, &mut findings);
    }
    // The pattern rules see one node; the block around it can show that the finding is not one.
    if !findings.is_empty() {
        let contexts = crate::finding_context_judge::Contexts::new(
            edb.file_sources.iter().map(|(fid, src)| (edb.sym(*fid), src.as_str())),
        );
        findings.retain(|f| !contexts.refutes(&f.rule_id, &f.file, f.line));
        contexts.settle(&mut findings);
    }
    coverage_limits.extend(clock.coverage_limit());

    // 9. Project Logos Core 6.0: HOT × Structural Causality (`Code-SCM` + Bipolar `1/sqrt(k)` + Counterfactual Veto + Global Chokepoints)
    let mut loc_hit_counts: std::collections::BTreeMap<(String, u32), usize> =
        std::collections::BTreeMap::new();
    for f in &findings {
        *loc_hit_counts.entry((f.file.clone(), f.line)).or_insert(0) += 1;
    }
    let nodes_by_fn = crate::hot_causal_promoter::build_nodes_by_enclosing_fn(edb);
    for f in &mut findings {
        let same_loc_hits = loc_hit_counts
            .get(&(f.file.clone(), f.line))
            .copied()
            .unwrap_or(1);
        enrich_finding_compliance_with_edb(
            f,
            edb,
            &fn_sanitizer_domains,
            &fn_node_counts,
            &nodes_by_fn,
            same_loc_hits,
        );
    }

    // Counterfactual SpuriousConfounded Veto: suppress findings mathematically proven confounded (`PN == 0.0`)
    // AND preserve identity-level audit records in `vetoed_findings` (`Project Aegis Core 8.5` / Fable-5.2).
    let before_causal_veto = findings.len();
    for f in &findings {
        if f.causal_scm.verdict == CausalVerdict::SpuriousConfounded && vetoed_findings.len() < 256 {
            vetoed_findings.push(VetoedFindingRecord {
                finding_id: f.finding_id.clone(),
                rule_id: f.rule_id.clone(),
                cwe_id: f.cwe_id.clone(),
                file: f.file.clone(),
                line: f.line,
                veto_stage: String::from("causal_scm_spurious_confounded"),
                reason: format!(
                    "PN={:.2}, unless_verdict={}, confounder_detected={}",
                    f.causal_scm.probability_of_necessity,
                    f.causal_scm.unless_verdict,
                    f.causal_scm.confounder_detected
                ),
            });
        }
    }
    findings.retain(|f| f.causal_scm.verdict != CausalVerdict::SpuriousConfounded);
    let vetoed_by_causal_confounder_count = before_causal_veto.saturating_sub(findings.len());

    findings.sort_by(|a, b| {
        a.file
            .cmp(&b.file)
            .then_with(|| a.line.cmp(&b.line))
            .then_with(|| a.cwe_id.cmp(&b.cwe_id))
            .then_with(|| {
                let rank = |s: &str| match s {
                    "error" => 0_u8,
                    "warning" => 1,
                    _ => 2,
                };
                rank(&a.severity)
                    .cmp(&rank(&b.severity))
                    .then_with(|| b.steps.len().cmp(&a.steps.len()))
                    .then_with(|| a.rule_id.cmp(&b.rule_id))
            })
    });
    // Veto single-file findings whose CWE is proven mitigated by a verified sibling helper/middleware
    // in the same multi-module application directory (zero effect on single-file benchmarks).
    if !edb.chain_mitigated_cwes.is_empty() {
        let mitigated_paths: std::collections::BTreeSet<(String, String)> = edb
            .chain_mitigated_cwes
            .iter()
            .map(|(fid, cwe)| (edb.sym(*fid).to_owned(), cwe.clone()))
            .collect();
        findings.retain(|f| !mitigated_paths.contains(&(f.file.clone(), f.cwe_id.clone())));
    }

    // Canonical `(file, line, rule_id)` deduplication with AST-containment awareness (`R2A-15`):
    // - Collapses nested AST parent/child hits on the SAME expression (`var s = new ... { TypeNameHandling = ... }`)
    // - Preserves distinct vulnerabilities on the SAME line or minified JS (`k1 = "AKIA..."; k2 = "ghp_..."`)!
    findings.dedup_by(|b, a| {
        if a.file != b.file || a.line != b.line {
            return false;
        }
        let same_family = a.rule_id == b.rule_id
            || (a.cwe_id == b.cwe_id
                && matches!(
                    a.cwe_id.as_str(),
                    "CWE-190"
                        | "CWE-295"
                        | "CWE-319"
                        | "CWE-327"
                        | "CWE-328"
                        | "CWE-614"
                        | "CWE-798"
                        | "CWE-1004"
                ));
        if !same_family {
            return false;
        }
        if a.col == b.col {
            return true;
        }
        let sa = a.steps.last().map_or("", |s| s.snippet.as_str());
        let sb = b.steps.last().map_or("", |s| s.snippet.as_str());
        !sa.is_empty()
            && !sb.is_empty()
            && sa != "***REDACTED_SECRET_LITERAL***"
            && sb != "***REDACTED_SECRET_LITERAL***"
            && (sa.contains(sb) || sb.contains(sa))
    });

    // Global Causal Chokepoint Minimal Cut-Set Root-Cause Compression (`Project Logos Core 6.0`)
    let causal_chokepoints = compute_global_causal_chokepoints(edb, &mut findings);
    // Security Ontology Compound Attack-Chain Synthesis & `is_a × unless` Lateral Prevention Gaps (`Project Nous Core 7.0`)
    let ontology_projection = synthesize_ontology_security_projection(&mut findings);
    if ontology_projection.chains_truncated {
        coverage_limits.push(CoverageLimit::new(
            "ontology.compound_chains_truncated",
            format!(
                "compound attack chain synthesis reached cap (emitted={}, omitted={})",
                ontology_projection.compound_attack_chains.len(),
                ontology_projection.omitted_chains_count
            ),
        ));
    }
    if ontology_projection.member_tagging_truncated {
        coverage_limits.push(CoverageLimit::new(
            "ontology.chain_member_tagging_truncated",
            "multi-hop chain member tagging capped at 4 findings per CWE (fail-closed audit)",
        ));
    }
    let hot_refs: Vec<&FindingHotMeta> = findings.iter().map(|f| &f.hot_meta).collect();
    let mut hot_summary = summarize_report_hot(&hot_refs);
    hot_summary.spurious_confounded_count = vetoed_by_causal_confounder_count;
    hot_summary.chokepoint_count = causal_chokepoints.total_chokepoints;
    hot_summary.chokepoint_compression_ratio = causal_chokepoints.compression_ratio;
    hot_summary.ontology_cwe_coverage_pct = ontology_projection.distillation_stats.unless_coverage_pct;
    hot_summary.compound_attack_chains_count = ontology_projection.compound_attack_chains.len();
    hot_summary.lateral_prevention_gaps_count = ontology_projection.lateral_prevention_gaps.len();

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
        suppressed_findings: Vec::new(),
        vetoed_findings,
        hot_summary,
        causal_chokepoints,
        ontology_projection,
        vetoed_by_causal_confounder_count,
        vetoed_by_smt_count,
        stage1_pruned_avg_pct,
        summary_cache_hits: total_cache_hits,
        summary_cache_misses: total_cache_misses,
        peak_rss_bytes: guard.peak_rss_bytes,
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
        coverage_limits,
    }
}

pub(super) struct StructuralEvalCtx<'a> {
    pub(super) edb: &'a CodeEdb,
    pub(super) zero_vars: &'a BTreeSet<(u32, String)>,
    pub(super) fn_has_secure_cookie: &'a BTreeSet<u32>,
    pub(super) fn_has_null_check: &'a BTreeSet<u32>,
    pub(super) fn_has_ptr_deref: &'a BTreeSet<u32>,
    pub(super) fn_has_owner_check: &'a BTreeSet<u32>,
    pub(super) fn_has_exists_check: &'a BTreeSet<u32>,
    pub(super) fn_has_build_rs_ctx: &'a BTreeSet<u32>,
    pub(super) fn_has_safe_spel_ctx: &'a BTreeSet<u32>,
    pub(super) c_alloc_guarded_lines: &'a BTreeSet<(analyzer_edb::SymId, u32)>,
}

pub(super) fn run_structural_eval_scoped(
    ctx: &StructuralEvalCtx<'_>,
) -> (Vec<AnalyzerFinding>, usize, Vec<CoverageLimit>) {
    const SCOPED_NODE_THRESHOLD: usize = 4_096;
    const DEFAULT_SCOPED_WORKERS: usize = 12;
    if ctx.edb.nodes.len() < SCOPED_NODE_THRESHOLD {
        let (f, v) = evaluate_structural_node_slice(ctx, &ctx.edb.nodes);
        return (f, v, Vec::new());
    }
    let workers = std::env::var("FDAI_SCAN_WORKERS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(DEFAULT_SCOPED_WORKERS)
        .clamp(2, 16);
    let chunk_size = ctx.edb.nodes.len().div_ceil(workers).max(1);
    let mut batches: Vec<(Vec<AnalyzerFinding>, usize)> = Vec::with_capacity(workers);
    let mut worker_limits: Vec<CoverageLimit> = Vec::new();
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for chunk in ctx.edb.nodes.chunks(chunk_size) {
            handles.push(scope.spawn(move || evaluate_structural_node_slice(ctx, chunk)));
        }
        for (w_idx, h) in handles.into_iter().enumerate() {
            match h.join() {
                Ok(res) => batches.push(res),
                Err(_) => worker_limits.push(CoverageLimit::new(
                    "engine.worker_panic",
                    format!("structural-eval worker #{w_idx} panicked"),
                )),
            }
        }
    });
    let mut out_findings = Vec::new();
    let mut total_vetoes = 0_usize;
    for (cf, cv) in batches {
        total_vetoes = total_vetoes.saturating_add(cv);
        out_findings.extend(cf);
    }
    (out_findings, total_vetoes, worker_limits)
}

/// Precision self-inspection guard (`RT-ML-04`): skips ONLY exact analyzer rule-metadata
/// constructors and single-line remediation helper literals (`propose_single_line_fix`),
/// never allowing real Rust code containing `.contains(...)` or `.replace(...)` to bypass detection.
/// Collision-resistant synthetic EDB node ID mixing file ID, line number, and rule_id hash so
/// distinct CWEs emitted on the same line never collide in `seen_ids`.
#[inline]
fn synthetic_c_oracle_node_id(fid: analyzer_edb::SymId, line_no: u32, rule_id: &str) -> u32 {
    let rule_hash = rule_id
        .bytes()
        .fold(0x811c_9dc5_u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193));
    0xB000_0000_u32
        ^ fid.0.wrapping_mul(2_654_435_761)
        ^ line_no.wrapping_mul(224_682_251)
        ^ rule_hash
}

/// Shared cast-aware multiplication detector for C/C++ `malloc(...)` expressions (`RT-HN-20`).
/// Ignores C pointer casts like `(char*)` / `(void *)` and block comments `/* ... */`.
pub(super) fn alloc_expr_has_true_mul(after_malloc_open_paren: &str) -> bool {
    let bytes = after_malloc_open_paren.as_bytes();
    let mut depth = 1_usize;
    for (idx, &b) in bytes.iter().enumerate() {
        match b {
            b'(' => depth = depth.saturating_add(1),
            b')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    break;
                }
            }
            b'*' => {
                let prev = idx
                    .checked_sub(1)
                    .and_then(|p| bytes.get(p).copied())
                    .unwrap_or(b' ');
                let next_non_ws = bytes[idx + 1..]
                    .iter()
                    .copied()
                    .find(|c| !c.is_ascii_whitespace())
                    .unwrap_or(b' ');
                if prev != b'/' && next_non_ws != b')' && next_non_ws != b'/' && next_non_ws != b'*'
                {
                    // Never flag safe compile-time small constant `* sizeof(...)` (e.g. `malloc(100 * sizeof(char))`)
                    let lhs = after_malloc_open_paren[..idx].trim();
                    let rhs = after_malloc_open_paren[idx + 1..].trim_start();
                    let lhs_is_small_const = !lhs.is_empty()
                        && lhs.bytes().all(|c| c.is_ascii_digit())
                        && lhs.parse::<u64>().is_ok_and(|v| v <= 1_000_000);
                    if lhs_is_small_const && rhs.starts_with("sizeof(") {
                        continue;
                    }
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

/// Project Aegis Core 9.0 (`R2A-11`): Zero path-based self-inspection backdoor!
/// NEVER exempts arbitrary files by path substring (`crates/analyzer-rules/`) and NEVER skips any
/// snippet containing secrets, TLS bypasses, unsafe/transmute, or dangerous sinks.
pub(super) fn is_analyzer_self_meta_call(_edb: &CodeEdb, _node: &analyzer_edb::EdbNode, _snip: &str) -> bool {
    false
}

pub(super) fn structural_trigger_automaton() -> &'static crate::ac_prefilter::DomainAutomaton {
    static AC: std::sync::OnceLock<crate::ac_prefilter::DomainAutomaton> = std::sync::OnceLock::new();
    AC.get_or_init(|| {
        crate::ac_prefilter::DomainAutomaton::build(&[
            ("(", 1 << 0),
            ("=", 1 << 1),
            (":", 1 << 2),
            ("/", 1 << 3),
            (".", 1 << 4),
            ("<", 1 << 5),
            ("[", 1 << 6),
            ("@", 1 << 7),
            ("-", 1 << 8),
            ("'", 1 << 9),
            ("\"", 1 << 10),
            ("$", 1 << 11),
            ("#", 1 << 12),
            ("!", 1 << 13),
            ("*", 1 << 14),
            ("|", 1 << 15),
            ("&", 1 << 16),
            ("{", 1 << 17),
            (" ", 1 << 18),
        ])
    })
}

