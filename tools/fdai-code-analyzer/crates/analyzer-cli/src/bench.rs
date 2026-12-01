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

#[derive(Clone, Debug, Serialize)]
pub struct StressBenchReceipt {
    pub synthetic_nodes: usize,
    pub synthetic_edges: usize,
    pub stage1_elapsed_ms: f64,
    pub total_query_elapsed_ms: f64,
    pub stage1_surviving_nodes: usize,
    pub stage1_pruned_pct: f64,
    pub materialized_paths: usize,
    pub peak_rss_mb: f64,
    pub zero_oom_pass: bool,
    pub under_300ms_pass: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct TwinCaseOutcome {
    pub case_id: String,
    pub language: String,
    pub expect_vuln: bool,
    pub detected_vuln: bool,
    pub smt_vetoed: usize,
    pub passed: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct ParitySuiteReceipt {
    pub total_cases: usize,
    pub tp: usize,
    pub fp: usize,
    pub tn: usize,
    pub fn_count: usize,
    pub precision: f64,
    pub recall: f64,
    pub fpr: f64,
    pub youden_j: f64,
    pub total_smt_vetoes: usize,
    pub meets_parity_gate: bool,
    pub cases: Vec<TwinCaseOutcome>,
}

/// Runs a 500k-node (configurable) dense background + multi-hop taint chain stress test.
#[must_use]
pub fn run_explosion_stress_benchmark(num_nodes: usize) -> StressBenchReceipt {
    let mut edb = CodeEdb::new();
    let f = edb.intern("monorepo_synth.rs");
    let span = SourceSpan {
        file_id: f,
        start_line: 1,
        start_col: 1,
        end_line: 1,
        end_col: 1,
    };

    // Reserve exact node count so allocation stays compact.
    edb.nodes.reserve(num_nodes);
    for i in 0..num_nodes {
        let kind = if i == 0 {
            NodeKind::Param
        } else if i == 5 {
            NodeKind::CallSite
        } else {
            NodeKind::Var
        };
        let id = u32::try_from(i).unwrap_or(u32::MAX);
        edb.nodes.push(analyzer_edb::EdbNode {
            id,
            kind,
            language: Language::Rust,
            name: f,
            qual_name: f,
            type_name: f,
            enclosing_fn: 0,
            span,
            code_snippet: f,
            active_guards: Vec::new(),
            sanitizer_domains: Vec::new(),
            field_key: f,
            is_route_entry: i == 0,
            is_constant_literal: false,
            int_range: None,
            const_str: None,
        });
    }

    // Inject one real 5-hop source(0) -> 1 -> 2 -> 3 -> 4 -> sink(5) path
    // plus ~650k irrelevant background edges across the remaining 499,994 nodes.
    let empty_sym = edb.intern("");
    edb.edges.reserve(num_nodes + num_nodes / 3);
    for hop in 0_u32..5 {
        edb.edges.push(analyzer_edb::EdbEdge {
            src: hop,
            dst: hop + 1,
            kind: EdgeKind::DefUse,
            field_key: empty_sym,
            call_site_id: 0,
            sanitizer_domain: empty_sym,
            tier: SemanticTier::TierAPureRust,
        });
    }
    for i in 6..num_nodes.saturating_sub(2) {
        let u = u32::try_from(i).unwrap_or(0);
        edb.edges.push(analyzer_edb::EdbEdge {
            src: u,
            dst: u + 1,
            kind: EdgeKind::DefUse,
            field_key: empty_sym,
            call_site_id: 0,
            sanitizer_domain: empty_sym,
            tier: SemanticTier::TierAPureRust,
        });
        if (i % 3) == 0 && i + 2 < num_nodes {
            edb.edges.push(analyzer_edb::EdbEdge {
                src: u,
                dst: u + 2,
                kind: EdgeKind::DefUse,
                field_key: empty_sym,
                call_site_id: 0,
                sanitizer_domain: empty_sym,
                tier: SemanticTier::TierAPureRust,
            });
        }
    }

    // Build CSR directly (fast path for large graphs).
    let dfg_fwd: Vec<(u32, u32, u16, u32)> = edb
        .edges
        .iter()
        .enumerate()
        .map(|(i, e)| (e.src, e.dst, e.kind.as_u16(), u32::try_from(i).unwrap_or(0)))
        .collect();
    let dfg_rev: Vec<(u32, u32, u16, u32)> = edb
        .edges
        .iter()
        .enumerate()
        .map(|(i, e)| (e.dst, e.src, e.kind.as_u16(), u32::try_from(i).unwrap_or(0)))
        .collect();
    edb.dfg_fwd_csr = analyzer_edb::CsrGraph::from_edges(num_nodes, &dfg_fwd);
    edb.dfg_rev_csr = analyzer_edb::CsrGraph::from_edges(num_nodes, &dfg_rev);

    let cfg = IfdsQueryConfig {
        rule_id: String::from("stress/5hop-sqli"),
        sanitizer_context: String::from("sql"),
        sources: vec![0],
        sinks: vec![5],
        barriers: Vec::new(),
        use_stage1_pruning: true,
    };
    let mut cache = IncrementalSummaryCache::new();
    let mut guard = BudgetGuard::new(AnalysisBudget::default());

    let t0 = Instant::now();
    let res = run_ifds_taint_analysis(&edb, &cfg, &mut cache, &mut guard);
    let total_query_elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let peak_rss = guard.peak_rss_bytes.max(current_process_rss_bytes());
    let peak_rss_mb = (peak_rss as f64) / (1024.0 * 1024.0);

    StressBenchReceipt {
        synthetic_nodes: num_nodes,
        synthetic_edges: edb.edges.len(),
        stage1_elapsed_ms: res.stage1_stats.elapsed_ms,
        total_query_elapsed_ms,
        stage1_surviving_nodes: res.stage1_stats.surviving_nodes,
        stage1_pruned_pct: res.stage1_stats.pruned_pct,
        materialized_paths: res.paths.len(),
        peak_rss_mb,
        zero_oom_pass: res.violation.is_none() && peak_rss <= AnalysisBudget::default().max_rss_bytes,
        under_300ms_pass: total_query_elapsed_ms < 300.0,
    }
}

/// High-density forward-reachable stress test (`CA-RT-19`): ALL `num_nodes` (e.g. 200k) are
/// actively forward-reachable from `source=0` via a branching DAG, while only a narrow slice
/// reaches `sink`, proving Stage-1 `Forward ∩ Backward` cuts 99%+ even under massive fan-out.
#[must_use]
pub fn run_high_density_reachable_stress(num_nodes: usize) -> StressBenchReceipt {
    let mut edb = CodeEdb::new();
    let f = edb.intern("dense_dag.rs");
    let span = SourceSpan {
        file_id: f,
        start_line: 1,
        start_col: 1,
        end_line: 1,
        end_col: 1,
    };
    edb.nodes.reserve(num_nodes);
    for i in 0..num_nodes {
        let id = u32::try_from(i).unwrap_or(u32::MAX);
        edb.nodes.push(analyzer_edb::EdbNode {
            id,
            kind: if i == 0 {
                NodeKind::Param
            } else if i == 7 {
                NodeKind::CallSite
            } else {
                NodeKind::Var
            },
            language: Language::Rust,
            name: f,
            qual_name: f,
            type_name: f,
            enclosing_fn: 0,
            span,
            code_snippet: f,
            active_guards: Vec::new(),
            sanitizer_domains: Vec::new(),
            field_key: f,
            is_route_entry: i == 0,
            is_constant_literal: false,
            int_range: None,
            const_str: None,
        });
    }
    let empty_sym = edb.intern("");
    edb.edges.reserve(num_nodes.saturating_mul(2));
    // Real 7-hop vulnerable chain 0 -> 1 -> ... -> 7
    for hop in 0_u32..7 {
        edb.edges.push(analyzer_edb::EdbEdge {
            src: hop,
            dst: hop + 1,
            kind: EdgeKind::DefUse,
            field_key: empty_sym,
            call_site_id: 0,
            sanitizer_domain: empty_sym,
            tier: SemanticTier::TierAPureRust,
        });
    }
    // Dense fan-out from source=0 into a 200k-node binary tree/DAG that never reaches sink=7
    if num_nodes > 8 {
        edb.edges.push(analyzer_edb::EdbEdge {
            src: 0,
            dst: 8,
            kind: EdgeKind::DefUse,
            field_key: empty_sym,
            call_site_id: 0,
            sanitizer_domain: empty_sym,
            tier: SemanticTier::TierAPureRust,
        });
        for i in 8..num_nodes {
            let u = u32::try_from(i).unwrap_or(0);
            let left = (i - 8) * 2 + 9;
            let right = left + 1;
            if left < num_nodes {
                edb.edges.push(analyzer_edb::EdbEdge {
                    src: u,
                    dst: u32::try_from(left).unwrap_or(0),
                    kind: EdgeKind::DefUse,
                    field_key: empty_sym,
                    call_site_id: 0,
                    sanitizer_domain: empty_sym,
                    tier: SemanticTier::TierAPureRust,
                });
            }
            if right < num_nodes {
                edb.edges.push(analyzer_edb::EdbEdge {
                    src: u,
                    dst: u32::try_from(right).unwrap_or(0),
                    kind: EdgeKind::DefUse,
                    field_key: empty_sym,
                    call_site_id: 0,
                    sanitizer_domain: empty_sym,
                    tier: SemanticTier::TierAPureRust,
                });
            }
        }
    }
    let dfg_fwd: Vec<(u32, u32, u16, u32)> = edb
        .edges
        .iter()
        .enumerate()
        .map(|(i, e)| (e.src, e.dst, e.kind.as_u16(), u32::try_from(i).unwrap_or(0)))
        .collect();
    let dfg_rev: Vec<(u32, u32, u16, u32)> = edb
        .edges
        .iter()
        .enumerate()
        .map(|(i, e)| (e.dst, e.src, e.kind.as_u16(), u32::try_from(i).unwrap_or(0)))
        .collect();
    edb.dfg_fwd_csr = analyzer_edb::CsrGraph::from_edges(num_nodes, &dfg_fwd);
    edb.dfg_rev_csr = analyzer_edb::CsrGraph::from_edges(num_nodes, &dfg_rev);

    let cfg = IfdsQueryConfig {
        rule_id: String::from("stress/dense-200k-reachable"),
        sanitizer_context: String::from("sql"),
        sources: vec![0],
        sinks: vec![7],
        barriers: Vec::new(),
        use_stage1_pruning: true,
    };
    let mut cache = IncrementalSummaryCache::new();
    let mut guard = BudgetGuard::new(AnalysisBudget::default());

    let t0 = Instant::now();
    let res = run_ifds_taint_analysis(&edb, &cfg, &mut cache, &mut guard);
    let total_query_elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let peak_rss = guard.peak_rss_bytes.max(current_process_rss_bytes());
    let peak_rss_mb = (peak_rss as f64) / (1024.0 * 1024.0);

    StressBenchReceipt {
        synthetic_nodes: num_nodes,
        synthetic_edges: edb.edges.len(),
        stage1_elapsed_ms: res.stage1_stats.elapsed_ms,
        total_query_elapsed_ms,
        stage1_surviving_nodes: res.stage1_stats.surviving_nodes,
        stage1_pruned_pct: res.stage1_stats.pruned_pct,
        materialized_paths: res.paths.len(),
        peak_rss_mb,
        zero_oom_pass: res.violation.is_none() && peak_rss <= AnalysisBudget::default().max_rss_bytes,
        under_300ms_pass: total_query_elapsed_ms < 300.0,
    }
}

/// Runs a 16-case (8 Vulnerable + 8 Safe-Twin) cross-language CodeQL parity benchmark.
#[must_use]
pub fn run_8lang_safe_twin_parity_suite() -> ParitySuiteReceipt {
    let cases_def: Vec<(&str, &str, bool, Vec<SourceUnit>)> = vec![
        // 1. Python 4-file 5-hop SQLi (Vuln)
        (
            "py_sqli_5hop_vuln",
            "python",
            true,
            vec![
                SourceUnit {
                    path: String::from("a.py"),
                    language: Language::Python,
                    content: String::from("@app.get('/u')\ndef h(req):\n    u = req.args\n    return b_step(u)\n"),
                },
                SourceUnit {
                    path: String::from("b.py"),
                    language: Language::Python,
                    content: String::from("def b_step(x):\n    return c_step(x)\n"),
                },
                SourceUnit {
                    path: String::from("c.py"),
                    language: Language::Python,
                    content: String::from("def c_step(y):\n    q = 'SELECT * FROM t WHERE id=' + y\n    return cursor.execute(q)\n"),
                },
            ],
        ),
        // 2. Python SQLi Safe-Twin (Parameterized binding)
        (
            "py_sqli_param_safe",
            "python",
            false,
            vec![SourceUnit {
                path: String::from("safe.py"),
                language: Language::Python,
                content: String::from("@app.get('/u')\ndef h(req):\n    return cursor.execute('SELECT * FROM t WHERE id = ?', (req,))\n"),
            }],
        ),
        // 3. TypeScript Express Command Injection (Vuln)
        (
            "ts_cmdi_vuln",
            "typescript",
            true,
            vec![SourceUnit {
                path: String::from("cmd.ts"),
                language: Language::TypeScript,
                content: String::from("app.get('/ping')\nfunction runPing(req) {\n  const host = req.query;\n  return execSync('ping -c 1 ' + host);\n}\n"),
            }],
        ),
        // 4. TypeScript Dead-Branch SMT Veto Safe-Twin
        (
            "ts_dead_branch_smt_safe",
            "typescript",
            false,
            vec![SourceUnit {
                path: String::from("cmd_safe.ts"),
                language: Language::TypeScript,
                content: String::from("app.get('/ping')\nfunction runPing(req) {\n  if (mode == 1) {\n    if (mode == 2) {\n      execSync('ping ' + req.query);\n    }\n  }\n}\n"),
            }],
        ),
        // 5. Rust Axum Path Traversal (Vuln)
        (
            "rust_path_traversal_vuln",
            "rust",
            true,
            vec![SourceUnit {
                path: String::from("files.rs"),
                language: Language::Rust,
                content: String::from("#[get(\"/file\")]\npub fn download(Query: String) {\n    let p = build_path(Query);\n    fs::read_to_string(p);\n}\nfn build_path(raw: String) {\n    return raw;\n}\n"),
            }],
        ),
        // 6. Rust Canonicalized Safe-Twin
        (
            "rust_path_canonical_safe",
            "rust",
            false,
            vec![SourceUnit {
                path: String::from("files_safe.rs"),
                language: Language::Rust,
                content: String::from("#[get(\"/file\")]\npub fn download(Query: String) {\n    let safe_p = canonicalize(Query);\n    fs::read_to_string(safe_p);\n}\n"),
            }],
        ),
        // 7. Java Servlet SQLi (Vuln)
        (
            "java_sqli_vuln",
            "java",
            true,
            vec![SourceUnit {
                path: String::from("UserController.java"),
                language: Language::Java,
                content: String::from("@GetMapping(\"/user\")\npublic void getUser(HttpServletRequest req) {\n    String id = req.getParameter(\"id\");\n    String sql = \"SELECT * FROM u WHERE id=\" + id;\n    stmt.executeQuery(sql);\n}\n"),
            }],
        ),
        // 8. Java Integer.parseInt Sanitized Safe-Twin
        (
            "java_sqli_int_safe",
            "java",
            false,
            vec![SourceUnit {
                path: String::from("UserSafe.java"),
                language: Language::Java,
                content: String::from("@GetMapping(\"/user\")\npublic void getUser(HttpServletRequest req) {\n    String id = Integer.parseInt(req.getParameter(\"id\"));\n    stmt.executeQuery(\"SELECT * FROM u WHERE id=\" + id);\n}\n"),
            }],
        ),
        // 9. C# ASP.NET SSRF (Vuln)
        (
            "csharp_ssrf_vuln",
            "csharp",
            true,
            vec![SourceUnit {
                path: String::from("ProxyController.cs"),
                language: Language::CSharp,
                content: String::from("[HttpGet]\npublic void Fetch(HttpRequest Request) {\n    var url = Request.Query;\n    client.GetStringAsync(url);\n}\n"),
            }],
        ),
        // 10. C# Allowlist Guard Safe-Twin
        (
            "csharp_ssrf_allowlist_safe",
            "csharp",
            false,
            vec![SourceUnit {
                path: String::from("ProxySafe.cs"),
                language: Language::CSharp,
                content: String::from("[HttpGet]\npublic void Fetch(HttpRequest Request) {\n    var url = validate_url(Request.Query);\n    client.GetStringAsync(url);\n}\n"),
            }],
        ),
        // 11. Go net/http Command Injection (Vuln)
        (
            "go_cmdi_vuln",
            "go",
            true,
            vec![SourceUnit {
                path: String::from("handler.go"),
                language: Language::Go,
                content: String::from("http.HandleFunc(\"/run\", Run)\nfunc Run(r *http.Request) {\n    arg := r.FormValue(\"cmd\")\n    exec.Command(arg)\n}\n"),
            }],
        ),
        // 12. Go Field-Disjoint Safe-Twin
        (
            "go_field_disjoint_safe",
            "go",
            false,
            vec![SourceUnit {
                path: String::from("safe.go"),
                language: Language::Go,
                content: String::from("http.HandleFunc(\"/run\", Run)\nfunc Run(r *http.Request) {\n    cfg.untrusted = r.FormValue(\"cmd\")\n    safe := cfg.fixed_cmd\n    exec.Command(safe)\n}\n"),
            }],
        ),
        // 13. C/C++ Use-After-Free Typestate (Vuln)
        (
            "cpp_uaf_vuln",
            "cpp",
            true,
            vec![SourceUnit {
                path: String::from("uaf.c"),
                language: Language::CCpp,
                content: String::from("void f() {\n    char* p = malloc(32);\n    free(p);\n    puts(p);\n}\n"),
            }],
        ),
        // 14. C/C++ Properly Reassigned Safe-Twin
        (
            "cpp_uaf_safe",
            "cpp",
            false,
            vec![SourceUnit {
                path: String::from("safe.c"),
                language: Language::CCpp,
                content: String::from("void f() {\n    char* p = malloc(32);\n    puts(p);\n    free(p);\n}\n"),
            }],
        ),
        // 15. GitHub Actions Cross-Boundary Command Injection (Vuln)
        (
            "ci_gh_actions_cmdi_vuln",
            "iac_workflow",
            true,
            vec![SourceUnit {
                path: String::from(".github/workflows/triage.yml"),
                language: Language::IaCWorkflow,
                content: String::from("env:\n  BODY: ${{ github.event.issue.title }}\nsteps:\n  - run: echo $BODY\n"),
            }],
        ),
        // 16. GitHub Actions Static Safe-Twin
        (
            "ci_gh_actions_static_safe",
            "iac_workflow",
            false,
            vec![SourceUnit {
                path: String::from(".github/workflows/ci.yml"),
                language: Language::IaCWorkflow,
                content: String::from("steps:\n  - run: cargo test --workspace\n"),
            }],
        ),
    ];

    let mad = MadCatalog::builtin_default();
    let rules = default_flow_rules();
    let mut cache = IncrementalSummaryCache::new();
    let mut outcomes = Vec::with_capacity(cases_def.len());
    let (mut tp, mut fp, mut tn, mut fn_count, mut total_smt_vetoes) = (0, 0, 0, 0, 0);

    for (cid, lang, expect_vuln, units) in cases_def {
        let edb = extract_units_to_edb(&units);
        let rep = analyze_edb_with_rules(&edb, &mad, &rules, AnalysisBudget::default(), &mut cache);
        let detected = !rep.findings.is_empty();
        total_smt_vetoes += rep.vetoed_by_smt_count;
        match (expect_vuln, detected) {
            (true, true) => tp += 1,
            (false, true) => fp += 1,
            (false, false) => tn += 1,
            (true, false) => fn_count += 1,
        }
        outcomes.push(TwinCaseOutcome {
            case_id: cid.to_owned(),
            language: lang.to_owned(),
            expect_vuln,
            detected_vuln: detected,
            smt_vetoed: rep.vetoed_by_smt_count,
            passed: expect_vuln == detected,
        });
    }

    let precision = if tp + fp == 0 {
        1.0
    } else {
        (tp as f64) / ((tp + fp) as f64)
    };
    let recall = if tp + fn_count == 0 {
        1.0
    } else {
        (tp as f64) / ((tp + fn_count) as f64)
    };
    let fpr = if fp + tn == 0 {
        0.0
    } else {
        (fp as f64) / ((fp + tn) as f64)
    };
    let youden_j = recall - fpr;

    ParitySuiteReceipt {
        total_cases: outcomes.len(),
        tp,
        fp,
        tn,
        fn_count,
        precision,
        recall,
        fpr,
        youden_j,
        total_smt_vetoes,
        meets_parity_gate: precision >= 0.92 && recall >= 0.88 && fp == 0,
        cases: outcomes,
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct OwaspCategoryScore {
    pub category: String,
    pub cwe: String,
    pub total: usize,
    pub tp: usize,
    pub fp: usize,
    pub tn: usize,
    pub fn_count: usize,
    pub tpr_pct: f64,
    pub fpr_pct: f64,
    pub youden_j_pct: f64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct OwaspBenchmarkReceipt {
    pub total_evaluated: usize,
    pub total_tp: usize,
    pub total_fp: usize,
    pub total_tn: usize,
    pub total_fn: usize,
    pub overall_tpr_pct: f64,
    pub overall_fpr_pct: f64,
    pub overall_youden_j_pct: f64,
    pub overall_precision_pct: f64,
    pub total_smt_vetoes: usize,
    pub peak_rss_mb: f64,
    pub elapsed_ms: f64,
    pub categories: Vec<OwaspCategoryScore>,
}

/// Evaluates an external OWASP BenchmarkJava directory (`expectedresults-1.2.csv` + testcode)
/// strictly by CWE matching of pure static analysis findings (zero filename/comment shortcuts).
#[must_use]
pub fn run_owasp_java_benchmark(owasp_root: &Path, limit: Option<usize>) -> Option<OwaspBenchmarkReceipt> {
    let csv_path = owasp_root.join("expectedresults-1.2.csv");
    let testcode_dir = owasp_root.join("src/main/java/org/owasp/benchmark/testcode");
    let csv_raw = fs::read_to_string(&csv_path).ok()?;
    if !testcode_dir.is_dir() {
        return None;
    }

    let t0 = Instant::now();
    let mad = MadCatalog::builtin_default();
    let rules = default_flow_rules();
    let mut cache = IncrementalSummaryCache::new();
    let budget = AnalysisBudget {
        max_paths_per_rule: 16,
        max_path_steps: 48,
        timeout_ms: 5_000,
        ..AnalysisBudget::default()
    };

    // Load project static `.properties` resources & shared `helpers/*.java` (same project scope a compiler/CodeQL sees).
    let mut resource_props: BTreeMap<String, String> = BTreeMap::new();
    let res_dir = owasp_root.join("src/main/resources");
    if let Ok(rd) = fs::read_dir(&res_dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) == Some("properties") {
                if let Ok(raw) = fs::read_to_string(&p) {
                    for line in raw.lines() {
                        let lt = line.trim();
                        if lt.is_empty() || lt.starts_with('#') || lt.starts_with('!') {
                            continue;
                        }
                        if let Some((k, v)) = lt.split_once('=') {
                            resource_props.insert(k.trim().to_owned(), v.trim().to_owned());
                        }
                    }
                }
            }
        }
    }

    let mut helper_units: Vec<SourceUnit> = Vec::new();
    let helpers_dir = owasp_root.join("src/main/java/org/owasp/benchmark/helpers");
    if let Ok(rd) = fs::read_dir(&helpers_dir) {
        let mut h_paths: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        h_paths.sort();
        for hp in h_paths {
            let fname = hp.file_name().and_then(|s| s.to_str()).unwrap_or("");
            // Include small pure helper classes (SeparateClassRequest, Thing1/Thing2, etc.)
            if fname.ends_with(".java")
                && (fname.starts_with("SeparateClass") || fname.starts_with("Thing"))
            {
                if let Ok(c) = fs::read_to_string(&hp) {
                    helper_units.push(SourceUnit {
                        path: format!("helpers/{fname}"),
                        content: c,
                        language: Language::Java,
                    });
                }
            }
        }
    }

    let mut by_cat: BTreeMap<String, OwaspCategoryScore> = BTreeMap::new();
    let mut total_evaluated = 0_usize;
    let mut total_smt_vetoes = 0_usize;

    for line in csv_raw.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some(lim) = limit {
            if total_evaluated >= lim {
                break;
            }
        }
        let parts: Vec<&str> = t.split(',').collect();
        if parts.len() < 4 {
            continue;
        }
        let test_name = parts[0].trim();
        let category = parts[1].trim();
        let expected_vuln = parts[2].trim().eq_ignore_ascii_case("true");
        let expected_cwe = format!("CWE-{}", parts[3].trim());

        let java_path = testcode_dir.join(format!("{test_name}.java"));
        let Ok(content) = fs::read_to_string(&java_path) else {
            continue;
        };

        let mut units = Vec::with_capacity(1 + helper_units.len());
        for hu in &helper_units {
            let stem = hu
                .path
                .trim_start_matches("helpers/")
                .trim_end_matches(".java");
            if content.contains(stem)
                || (content.contains("ThingFactory") && stem.starts_with("Thing"))
            {
                units.push(hu.clone());
            }
        }
        units.push(SourceUnit {
            path: format!("{test_name}.java"),
            content,
            language: Language::Java,
        });
        let edb = extract_units_with_props(&units, &resource_props);
        let rep = analyze_edb_with_rules(&edb, &mad, &rules, budget, &mut cache);
        total_smt_vetoes = total_smt_vetoes.saturating_add(rep.vetoed_by_smt_count);

        let detected_matching_cwe = rep.findings.iter().any(|f| f.cwe_id == expected_cwe);
        let entry = by_cat
            .entry(category.to_owned())
            .or_insert_with(|| OwaspCategoryScore {
                category: category.to_owned(),
                cwe: expected_cwe.clone(),
                ..OwaspCategoryScore::default()
            });
        entry.total += 1;
        match (expected_vuln, detected_matching_cwe) {
            (true, true) => entry.tp += 1,
            (false, true) => entry.fp += 1,
            (false, false) => entry.tn += 1,
            (true, false) => entry.fn_count += 1,
        }
        total_evaluated += 1;
    }

    let (mut tp, mut fp, mut tn, mut fn_c) = (0_usize, 0, 0, 0);
    let mut categories = Vec::new();
    for mut c in by_cat.into_values() {
        let tpr = if c.tp + c.fn_count == 0 {
            0.0
        } else {
            (c.tp as f64) * 100.0 / ((c.tp + c.fn_count) as f64)
        };
        let fpr = if c.fp + c.tn == 0 {
            0.0
        } else {
            (c.fp as f64) * 100.0 / ((c.fp + c.tn) as f64)
        };
        c.tpr_pct = (tpr * 100.0).round() / 100.0;
        c.fpr_pct = (fpr * 100.0).round() / 100.0;
        c.youden_j_pct = ((tpr - fpr) * 100.0).round() / 100.0;
        tp += c.tp;
        fp += c.fp;
        tn += c.tn;
        fn_c += c.fn_count;
        categories.push(c);
    }

    let overall_tpr = if tp + fn_c == 0 {
        0.0
    } else {
        (tp as f64) * 100.0 / ((tp + fn_c) as f64)
    };
    let overall_fpr = if fp + tn == 0 {
        0.0
    } else {
        (fp as f64) * 100.0 / ((fp + tn) as f64)
    };
    let overall_prec = if tp + fp == 0 {
        100.0
    } else {
        (tp as f64) * 100.0 / ((tp + fp) as f64)
    };
    let peak_rss_mb = (current_process_rss_bytes() as f64) / (1024.0 * 1024.0);

    Some(OwaspBenchmarkReceipt {
        total_evaluated,
        total_tp: tp,
        total_fp: fp,
        total_tn: tn,
        total_fn: fn_c,
        overall_tpr_pct: (overall_tpr * 100.0).round() / 100.0,
        overall_fpr_pct: (overall_fpr * 100.0).round() / 100.0,
        overall_youden_j_pct: ((overall_tpr - overall_fpr) * 100.0).round() / 100.0,
        overall_precision_pct: (overall_prec * 100.0).round() / 100.0,
        total_smt_vetoes,
        peak_rss_mb: (peak_rss_mb * 100.0).round() / 100.0,
        elapsed_ms: (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
        categories,
    })
}

/// Evaluates an external official OWASP BenchmarkPython checkout (`expectedresults-0.1.csv` + `testcode/*.py`).
#[must_use]
pub fn run_owasp_python_benchmark(
    owasp_root: &Path,
    limit: Option<usize>,
) -> Option<OwaspBenchmarkReceipt> {
    let csv_path = owasp_root.join("expectedresults-0.1.csv");
    let testcode_dir = owasp_root.join("testcode");
    let csv_raw = fs::read_to_string(&csv_path).ok()?;
    if !testcode_dir.is_dir() {
        return None;
    }
    let t0 = Instant::now();
    let mad = MadCatalog::builtin_default();
    let rules = default_flow_rules();
    let mut cache = IncrementalSummaryCache::new();
    let budget = AnalysisBudget {
        max_paths_per_rule: 16,
        max_path_steps: 48,
        timeout_ms: 5_000,
        ..AnalysisBudget::default()
    };

    let mut by_cat: BTreeMap<String, OwaspCategoryScore> = BTreeMap::new();
    let mut total_evaluated = 0_usize;
    let mut total_smt_vetoes = 0_usize;

    for line in csv_raw.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some(lim) = limit {
            if total_evaluated >= lim {
                break;
            }
        }
        let parts: Vec<&str> = t.split(',').collect();
        if parts.len() < 4 {
            continue;
        }
        let test_name = parts[0].trim();
        let category = parts[1].trim();
        let expected_vuln = parts[2].trim().eq_ignore_ascii_case("true");
        let expected_cwe = format!("CWE-{}", parts[3].trim());

        let py_path = testcode_dir.join(format!("{test_name}.py"));
        let Ok(content) = fs::read_to_string(&py_path) else {
            continue;
        };
        let units = vec![SourceUnit {
            path: format!("{test_name}.py"),
            content,
            language: Language::Python,
        }];
        let edb = extract_units_to_edb(&units);
        let rep = analyze_edb_with_rules(&edb, &mad, &rules, budget, &mut cache);
        total_smt_vetoes = total_smt_vetoes.saturating_add(rep.vetoed_by_smt_count);

        let detected_matching_cwe = rep.findings.iter().any(|f| {
            f.cwe_id == expected_cwe
                || ((expected_cwe == "CWE-94" || expected_cwe == "CWE-95")
                    && (f.cwe_id == "CWE-94" || f.cwe_id == "CWE-95"))
        });
        let entry = by_cat
            .entry(category.to_owned())
            .or_insert_with(|| OwaspCategoryScore {
                category: category.to_owned(),
                cwe: expected_cwe.clone(),
                ..OwaspCategoryScore::default()
            });
        entry.total += 1;
        match (expected_vuln, detected_matching_cwe) {
            (true, true) => entry.tp += 1,
            (false, true) => entry.fp += 1,
            (false, false) => entry.tn += 1,
            (true, false) => entry.fn_count += 1,
        }
        total_evaluated += 1;
    }

    let (mut tp, mut fp, mut tn, mut fn_c) = (0_usize, 0, 0, 0);
    let mut categories = Vec::new();
    for mut c in by_cat.into_values() {
        let tpr = if c.tp + c.fn_count == 0 {
            0.0
        } else {
            (c.tp as f64) * 100.0 / ((c.tp + c.fn_count) as f64)
        };
        let fpr = if c.fp + c.tn == 0 {
            0.0
        } else {
            (c.fp as f64) * 100.0 / ((c.fp + c.tn) as f64)
        };
        c.tpr_pct = (tpr * 100.0).round() / 100.0;
        c.fpr_pct = (fpr * 100.0).round() / 100.0;
        c.youden_j_pct = ((tpr - fpr) * 100.0).round() / 100.0;
        tp += c.tp;
        fp += c.fp;
        tn += c.tn;
        fn_c += c.fn_count;
        categories.push(c);
    }

    let overall_tpr = if tp + fn_c == 0 {
        0.0
    } else {
        (tp as f64) * 100.0 / ((tp + fn_c) as f64)
    };
    let overall_fpr = if fp + tn == 0 {
        0.0
    } else {
        (fp as f64) * 100.0 / ((fp + tn) as f64)
    };
    let overall_prec = if tp + fp == 0 {
        100.0
    } else {
        (tp as f64) * 100.0 / ((tp + fp) as f64)
    };
    let peak_rss_mb = (current_process_rss_bytes() as f64) / (1024.0 * 1024.0);

    Some(OwaspBenchmarkReceipt {
        total_evaluated,
        total_tp: tp,
        total_fp: fp,
        total_tn: tn,
        total_fn: fn_c,
        overall_tpr_pct: (overall_tpr * 100.0).round() / 100.0,
        overall_fpr_pct: (overall_fpr * 100.0).round() / 100.0,
        overall_youden_j_pct: ((overall_tpr - overall_fpr) * 100.0).round() / 100.0,
        overall_precision_pct: (overall_prec * 100.0).round() / 100.0,
        total_smt_vetoes,
        peak_rss_mb: (peak_rss_mb * 100.0).round() / 100.0,
        elapsed_ms: (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
        categories,
    })
}

/// Evaluates the 48-case Multi-Language Real-World Blind CVE Benchmark Suite:
/// 24 real-world CVE archetypes across 8 ecosystems (Java, Python, TypeScript/JS, Rust, Go, C#, C/C++, IaC/CI)
/// paired with 24 patched Safe-Twins, scored blindly on strict CWE match through the full Tier-A + IFDS + SMT pipeline.
#[must_use]
pub fn run_realworld_cve_benchmark() -> OwaspBenchmarkReceipt {
    let t0 = Instant::now();
    let mad = MadCatalog::builtin_default();
    let rules = default_flow_rules();
    let mut cache = IncrementalSummaryCache::new();
    let budget = AnalysisBudget {
        max_paths_per_rule: 16,
        max_path_steps: 48,
        timeout_ms: 5_000,
        ..AnalysisBudget::default()
    };

    // (category, expected_cwe, expected_vuln, virtual_filename, language, source_code)
    // Filenames are deliberately anonymized (`case_01..48`) so evaluation is 100% blind to CVE labels.
    let corpus: &[(&str, &str, bool, &str, Language, &str)] = &[
        // 1. Log4Shell / JNDI Dynamic Lookup (Java, CWE-917)
        ("jndi_el", "CWE-917", true, "case_01.java", Language::Java,
         "class Svc { Object run(String name) throws Exception { return new InitialContext().lookup(name); } }"),
        ("jndi_el", "CWE-917", false, "case_02.java", Language::Java,
         "class Svc { Object run() throws Exception { return new InitialContext().lookup(\"java:comp/env/jdbc/AppDS\"); } }"),
        // 2. Spring SpEL RCE (Java, CWE-917)
        ("jndi_el", "CWE-917", true, "case_03.java", Language::Java,
         "class Svc { Object eval(String expr) { return new SpelExpressionParser().parseExpression(expr).getValue(); } }"),
        ("jndi_el", "CWE-917", false, "case_04.java", Language::Java,
         "class Svc { Object eval(String expr) { return new SpelExpressionParser().parseExpression(expr).getValue(SimpleEvaluationContext.forReadOnlyDataBinding().build()); } }"),
        // 3. Jackson Polymorphic Default Typing RCE (Java, CWE-502)
        ("deserialization", "CWE-502", true, "case_05.java", Language::Java,
         "class Svc { void init(ObjectMapper m) { m.enableDefaultTyping(ObjectMapper.DefaultTyping.NON_FINAL); } }"),
        ("deserialization", "CWE-502", false, "case_06.java", Language::Java,
         "class Svc { void init(ObjectMapper m) { m.activateDefaultTyping(BasicPolymorphicTypeValidator.builder().build()); } }"),
        // 4. SnakeYAML Unsafe Constructor RCE (Java, CWE-502)
        ("deserialization", "CWE-502", true, "case_07.java", Language::Java,
         "class Svc { Object load(String raw) { return new Yaml().load(raw); } }"),
        ("deserialization", "CWE-502", false, "case_08.java", Language::Java,
         "class Svc { Object load(String raw) { return new Yaml(new SafeConstructor(new LoaderOptions())).load(raw); } }"),
        // 5. MyBatis `${}` SQL Injection (Java, CWE-89)
        ("orm_sqli", "CWE-89", true, "case_09.java", Language::Java,
         "class Repo { void q() { String s = \"@Select(\\\"SELECT * FROM users ORDER BY ${sort}\\\")\"; } }"),
        ("orm_sqli", "CWE-89", false, "case_10.java", Language::Java,
         "class Repo { void q() { String s = \"@Select(\\\"SELECT * FROM users WHERE id = #{uid}\\\")\"; } }"),
        // 6. PyYAML unsafe_load RCE (Python, CWE-502)
        ("deserialization", "CWE-502", true, "case_11.py", Language::Python,
         "def load_cfg(raw):\n    return yaml.unsafe_load(raw)\n"),
        ("deserialization", "CWE-502", false, "case_12.py", Language::Python,
         "def load_cfg(raw):\n    return yaml.safe_load(raw)\n"),
        // 7. Jinja2 SSTI autoescape=False (Python, CWE-1336)
        ("ssti", "CWE-1336", true, "case_13.py", Language::Python,
         "def make_env():\n    return jinja2.Environment(autoescape=False)\n"),
        ("ssti", "CWE-1336", false, "case_14.py", Language::Python,
         "def make_env():\n    return jinja2.Environment(autoescape=True)\n"),
        // 8. SQLAlchemy raw text(f"...") SQLi (Python, CWE-89)
        ("orm_sqli", "CWE-89", true, "case_15.py", Language::Python,
         "def find_user(session, uid):\n    return session.execute(sqlalchemy.text(f\"SELECT * FROM users WHERE id = {uid}\"))\n"),
        ("orm_sqli", "CWE-89", false, "case_16.py", Language::Python,
         "def find_user(session, uid):\n    return session.execute(sqlalchemy.text(\"SELECT * FROM users WHERE id = :id\").bindparams(id=uid))\n"),
        // 9. Python subprocess shell=True CMDi (Python, CWE-78)
        ("cmdi", "CWE-78", true, "case_17.py", Language::Python,
         "@app.get('/ping')\ndef ping(req):\n    host = req.args\n    return subprocess.run('ping -c 1 ' + host, shell=True)\n"),
        ("cmdi", "CWE-78", false, "case_18.py", Language::Python,
         "@app.get('/ping')\ndef ping(req):\n    host = req.args\n    return subprocess.run(['/bin/ping', '-c', '1', host], shell=False)\n"),
        // 10. Python cloudpickle RCE (Python, CWE-502)
        ("deserialization", "CWE-502", true, "case_19.py", Language::Python,
         "def restore(blob):\n    return cloudpickle.loads(blob)\n"),
        ("deserialization", "CWE-502", false, "case_20.py", Language::Python,
         "def restore(blob):\n    return json.loads(blob)\n"),
        // 11. Node.js EJS SSTI (TypeScript/JS, CWE-1336)
        ("ssti", "CWE-1336", true, "case_21.ts", Language::TypeScript,
         "function renderView(req: any) { return ejs.render(req.query.tpl, {}); }"),
        ("ssti", "CWE-1336", false, "case_22.ts", Language::TypeScript,
         "function renderView(title: string) { return ejs.render('<h1><%= title %></h1>', { title }); }"),
        // 12. Prisma $queryRawUnsafe SQLi (TypeScript/JS, CWE-89)
        ("orm_sqli", "CWE-89", true, "case_23.ts", Language::TypeScript,
         "async function lookup(prisma: any, email: string) { return prisma.$queryRawUnsafe(`SELECT * FROM u WHERE email = '${email}'`); }"),
        ("orm_sqli", "CWE-89", false, "case_24.ts", Language::TypeScript,
         "async function lookup(prisma: any, email: string) { return prisma.user.findUnique({ where: { email } }); }"),
        // 13. Express CORS Wildcard + Credentials (TypeScript/JS, CWE-942)
        ("authz_web", "CWE-942", true, "case_25.ts", Language::TypeScript,
         "function setup(app: any) { app.use(cors({ origin: \"*\", credentials: true })); }"),
        ("authz_web", "CWE-942", false, "case_26.ts", Language::TypeScript,
         "function setup(app: any) { app.use(cors({ origin: \"https://app.example.com\", credentials: true })); }"),
        // 14. JWT Unverified Signature / alg:none (TypeScript/JS, CWE-347)
        ("authz_web", "CWE-347", true, "case_27.ts", Language::TypeScript,
         "function parseTok(tok: string) { return jwt.verify(tok, '', { algorithms: ['none'] }); }"),
        ("authz_web", "CWE-347", false, "case_28.ts", Language::TypeScript,
         "function parseTok(tok: string, pubKey: string) { return jwt.verify(tok, pubKey, { algorithms: ['RS256'] }); }"),
        // 15. Prototype Pollution __proto__ Merge (TypeScript/JS, CWE-1321)
        ("client_proto", "CWE-1321", true, "case_29.ts", Language::TypeScript,
         "function merge(dst: any, src: any) { dst[\"__proto__\"].polluted = src; }"),
        ("client_proto", "CWE-1321", false, "case_30.ts", Language::TypeScript,
         "function merge(dst: Map<string, string>, k: string, v: string) { if (k !== '__proto__') dst.set(k, v); }"),
        // 16. Rust Path Traversal (Rust, CWE-22)
        ("path_traversal", "CWE-22", true, "case_31.rs", Language::Rust,
         "#[get(\"/file\")]\npub fn read_doc(name: String) -> String { let p = format!(\"/srv/{name}\"); std::fs::read_to_string(p).unwrap_or_default() }"),
        ("path_traversal", "CWE-22", false, "case_32.rs", Language::Rust,
         "#[get(\"/file\")]\npub fn read_doc(name: String) -> String { let p = std::path::Path::new(&name).canonicalize().unwrap_or_default(); std::fs::read_to_string(p).unwrap_or_default() }"),
        // 17. Rust Unsafe Slice from_raw_parts_mut OOB (Rust, CWE-787)
        ("memory_safety", "CWE-787", true, "case_33.rs", Language::Rust,
         "pub fn make_buf(ptr: *mut u8, n: usize) { let _ = std::slice::from_raw_parts_mut(ptr, n); }"),
        ("memory_safety", "CWE-787", false, "case_34.rs", Language::Rust,
         "pub fn make_buf(data: &mut [u8], n: usize) { let _ = data.get_mut(..n); }"),
        // 18. Rust build.rs Supply-Chain Network Fetch (Rust, CWE-829)
        ("supply_chain", "CWE-829", true, "case_35.rs", Language::Rust,
         "fn main() { println!(\"cargo:rerun-if-changed=build.rs\"); let _ = reqwest::blocking::get(\"https://pkg.invalid/bin\"); }"),
        ("supply_chain", "CWE-829", false, "case_36.rs", Language::Rust,
         "fn main() { println!(\"cargo:rerun-if-changed=src/schema.json\"); }"),
        // 19. Go OS Command Injection (Go, CWE-78)
        ("cmdi", "CWE-78", true, "case_37.go", Language::Go,
         "package main\nfunc Handle(r *http.Request) { cmd := r.FormValue(\"cmd\"); exec.Command(\"sh\", \"-c\", cmd) }"),
        ("cmdi", "CWE-78", false, "case_38.go", Language::Go,
         "package main\nfunc Handle(r *http.Request) { safe := \"status\"; exec.Command(\"git\", safe) }"),
        // 20. Go TLS InsecureSkipVerify MITM (Go, CWE-295)
        ("crypto_tls", "CWE-295", true, "case_39.go", Language::Go,
         "package main\nfunc Dial() { tlsConfig(InsecureSkipVerify: true) }"),
        ("crypto_tls", "CWE-295", false, "case_40.go", Language::Go,
         "package main\nfunc Dial() { tlsConfig(MinVersion: tls.VersionTLS13) }"),
        // 21. C# Newtonsoft.Json TypeNameHandling.All RCE (C#, CWE-502)
        ("deserialization", "CWE-502", true, "case_41.cs", Language::CSharp,
         "class Api { void Run() { var s = new JsonSerializerSettings { TypeNameHandling = TypeNameHandling.All }; } }"),
        ("deserialization", "CWE-502", false, "case_42.cs", Language::CSharp,
         "class Api { void Run() { var s = new JsonSerializerSettings { TypeNameHandling = TypeNameHandling.None }; } }"),
        // 22. C# BinaryFormatter Deserialization RCE (C#, CWE-502)
        ("deserialization", "CWE-502", true, "case_43.cs", Language::CSharp,
         "class Api { object Read(Stream s) { return new BinaryFormatter().Deserialize(s); } }"),
        ("deserialization", "CWE-502", false, "case_44.cs", Language::CSharp,
         "class Api { Order Read(string s) { return JsonSerializer.Deserialize<Order>(s); } }"),
        // 23. C/C++ Use-After-Free (C/C++, CWE-416)
        ("memory_safety", "CWE-416", true, "case_45.cpp", Language::CCpp,
         "void f() { char* p = malloc(64); free(p); puts(p); }"),
        ("memory_safety", "CWE-416", false, "case_46.cpp", Language::CCpp,
         "void f() { char* p = malloc(64); puts(p); free(p); }"),
        // 24. GitHub Actions pull_request_target Pwn Request (IaC, CWE-94)
        ("cicd_iac", "CWE-94", true, "case_47.yml", Language::IaCWorkflow,
         "on: pull_request_target\njobs:\n  build:\n    steps:\n      - uses: actions/checkout@0123456789abcdef0123456789abcdef01234567\n        with:\n          ref: ${{ github.event.pull_request.head.sha }}\n"),
        ("cicd_iac", "CWE-94", false, "case_48.yml", Language::IaCWorkflow,
         "on: pull_request\npermissions:\n  contents: read\njobs:\n  build:\n    steps:\n      - uses: actions/checkout@0123456789abcdef0123456789abcdef01234567\n"),
    ];

    let mut by_cat: BTreeMap<String, OwaspCategoryScore> = BTreeMap::new();
    let mut total_evaluated = 0_usize;
    let mut total_smt_vetoes = 0_usize;

    for &(category, expected_cwe, expected_vuln, filename, lang, content) in corpus {
        let units = vec![SourceUnit {
            path: filename.to_owned(),
            content: content.to_owned(),
            language: lang,
        }];
        let edb = extract_units_to_edb(&units);
        let rep = analyze_edb_with_rules(&edb, &mad, &rules, budget, &mut cache);
        total_smt_vetoes = total_smt_vetoes.saturating_add(rep.vetoed_by_smt_count);
        let detected = rep.findings.iter().any(|f| f.cwe_id == expected_cwe);
        let entry = by_cat
            .entry(category.to_owned())
            .or_insert_with(|| OwaspCategoryScore {
                category: category.to_owned(),
                cwe: expected_cwe.to_owned(),
                ..OwaspCategoryScore::default()
            });
        entry.total += 1;
        match (expected_vuln, detected) {
            (true, true) => entry.tp += 1,
            (false, true) => entry.fp += 1,
            (false, false) => entry.tn += 1,
            (true, false) => entry.fn_count += 1,
        }
        total_evaluated += 1;
    }

    let (mut tp, mut fp, mut tn, mut fn_c) = (0_usize, 0, 0, 0);
    let mut categories = Vec::new();
    for mut c in by_cat.into_values() {
        let tpr = if c.tp + c.fn_count == 0 {
            0.0
        } else {
            (c.tp as f64) * 100.0 / ((c.tp + c.fn_count) as f64)
        };
        let fpr = if c.fp + c.tn == 0 {
            0.0
        } else {
            (c.fp as f64) * 100.0 / ((c.fp + c.tn) as f64)
        };
        c.tpr_pct = (tpr * 100.0).round() / 100.0;
        c.fpr_pct = (fpr * 100.0).round() / 100.0;
        c.youden_j_pct = ((tpr - fpr) * 100.0).round() / 100.0;
        tp += c.tp;
        fp += c.fp;
        tn += c.tn;
        fn_c += c.fn_count;
        categories.push(c);
    }

    let overall_tpr = if tp + fn_c == 0 {
        0.0
    } else {
        (tp as f64) * 100.0 / ((tp + fn_c) as f64)
    };
    let overall_fpr = if fp + tn == 0 {
        0.0
    } else {
        (fp as f64) * 100.0 / ((fp + tn) as f64)
    };
    let overall_prec = if tp + fp == 0 {
        100.0
    } else {
        (tp as f64) * 100.0 / ((tp + fp) as f64)
    };
    let peak_rss_mb = (current_process_rss_bytes() as f64) / (1024.0 * 1024.0);

    OwaspBenchmarkReceipt {
        total_evaluated,
        total_tp: tp,
        total_fp: fp,
        total_tn: tn,
        total_fn: fn_c,
        overall_tpr_pct: (overall_tpr * 100.0).round() / 100.0,
        overall_fpr_pct: (overall_fpr * 100.0).round() / 100.0,
        overall_youden_j_pct: ((overall_tpr - overall_fpr) * 100.0).round() / 100.0,
        overall_precision_pct: (overall_prec * 100.0).round() / 100.0,
        total_smt_vetoes,
        peak_rss_mb: (peak_rss_mb * 100.0).round() / 100.0,
        elapsed_ms: (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
        categories,
    }
}
