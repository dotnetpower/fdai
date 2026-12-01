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

/// Evaluates the 64-case Multi-File Interprocedural Blind CVE Benchmark Suite:
/// 32 multi-file/enterprise CVE scenarios (including cross-file `ArgToParam` / `ReturnToCall` taint
/// flows, Cloud IAM/K8s Drift, API Abuse/SSRF/ZipSlip/Smuggling, AI Agent/MCP Runtime, and
/// Enterprise Cryptography) paired with 32 patched Safe-Twins across 8 ecosystems.
#[must_use]
pub fn run_multifile_cve_benchmark() -> OwaspBenchmarkReceipt {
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

    type MultiFileCase = (&'static str, &'static str, bool, &'static [(&'static str, Language, &'static str)]);

    let corpus: &[MultiFileCase] = &[
        // 1-2. Python 2-file cross-module SQLi (routes.py -> repo.py)
        ("cross_file_sqli", "CWE-89", true, &[
            ("mf_01_routes.py", Language::Python, "@app.get('/u')\ndef get_u(req):\n    uid = req.args\n    return repo_find(uid)\n"),
            ("mf_01_repo.py", Language::Python, "def repo_find(user_id):\n    q = 'SELECT * FROM users WHERE id=' + user_id\n    return cursor.execute(q)\n"),
        ]),
        ("cross_file_sqli", "CWE-89", false, &[
            ("mf_02_routes.py", Language::Python, "@app.get('/u')\ndef get_u(req):\n    uid = int(req.args)\n    return repo_find_safe(uid)\n"),
            ("mf_02_repo.py", Language::Python, "def repo_find_safe(user_id):\n    return cursor.execute('SELECT * FROM users WHERE id = %s', (user_id,))\n"),
        ]),
        // 3-4. TypeScript 2-file cross-module Command Injection (controller.ts -> runner.ts)
        ("cross_file_cmdi", "CWE-78", true, &[
            ("mf_03_ctrl.ts", Language::TypeScript, "app.get('/diag', (req, res) => { const h = req.query.host; return runDiag(h); });"),
            ("mf_03_run.ts", Language::TypeScript, "function runDiag(target: string) { return child_process.exec('ping -c 1 ' + target); }"),
        ]),
        ("cross_file_cmdi", "CWE-78", false, &[
            ("mf_04_ctrl.ts", Language::TypeScript, "app.get('/diag', (req, res) => { const h = parseInt(req.query.host); return runDiagSafe(h); });"),
            ("mf_04_run.ts", Language::TypeScript, "function runDiagSafe(target: number) { return child_process.exec('ping -c 1 ' + target); }"),
        ]),
        // 5-6. Rust 2-file cross-module Path Traversal (handler.rs -> storage.rs)
        ("cross_file_path", "CWE-22", true, &[
            ("mf_05_handler.rs", Language::Rust, "#[get(\"/doc\")]\npub fn get_doc(name: String) -> String { load_blob(name) }"),
            ("mf_05_storage.rs", Language::Rust, "pub fn load_blob(p: String) -> String { std::fs::read_to_string(p).unwrap_or_default() }"),
        ]),
        ("cross_file_path", "CWE-22", false, &[
            ("mf_06_handler.rs", Language::Rust, "#[get(\"/doc\")]\npub fn get_doc(name: String) -> String { let s = std::path::Path::new(&name).canonicalize().unwrap_or_default(); load_blob_safe(s) }"),
            ("mf_06_storage.rs", Language::Rust, "pub fn load_blob_safe(p: std::path::PathBuf) -> String { std::fs::read_to_string(p).unwrap_or_default() }"),
        ]),
        // 7-8. Java 2-file cross-class SQLi (Controller.java -> Dao.java)
        ("cross_file_sqli", "CWE-89", true, &[
            ("mf_07_ctrl.java", Language::Java, "class Ctrl { void doGet(HttpServletRequest req) { String u = req.getParameter(\"u\"); Dao.queryUser(u); } }"),
            ("mf_07_dao.java", Language::Java, "class Dao { static void queryUser(String u) { stmt.executeQuery(\"SELECT * FROM u WHERE id=\" + u); } }"),
        ]),
        ("cross_file_sqli", "CWE-89", false, &[
            ("mf_08_ctrl.java", Language::Java, "class Ctrl { void doGet(HttpServletRequest req) { int u = Integer.parseInt(req.getParameter(\"u\")); Dao.querySafe(u); } }"),
            ("mf_08_dao.java", Language::Java, "class Dao { static void querySafe(int u) { stmt.executeQuery(\"SELECT * FROM u WHERE id=\" + u); } }"),
        ]),
        // 9-10. Go 2-file cross-package CMDi (handler.go -> exec.go)
        ("cross_file_cmdi", "CWE-78", true, &[
            ("mf_09_h.go", Language::Go, "package main\nfunc Api(r *http.Request) { v := r.FormValue(\"v\"); runShell(v) }"),
            ("mf_09_e.go", Language::Go, "package main\nfunc runShell(arg string) { exec.Command(\"sh\", \"-c\", arg) }"),
        ]),
        ("cross_file_cmdi", "CWE-78", false, &[
            ("mf_10_h.go", Language::Go, "package main\nfunc Api(r *http.Request) { v := strconv.Atoi(r.FormValue(\"v\")); runSafe(v) }"),
            ("mf_10_e.go", Language::Go, "package main\nfunc runSafe(arg int) { exec.Command(\"sh\", \"-c\", arg) }"),
        ]),
        // 11-12. C# 2-file cross-class SSRF (Api.cs -> Fetcher.cs)
        ("cross_file_ssrf", "CWE-918", true, &[
            ("mf_11_api.cs", Language::CSharp, "class Api {\n    public void Get(HttpRequest req) {\n        var u = req.QueryString;\n        Fetcher.Pull(u);\n    }\n}\n"),
            ("mf_11_fetch.cs", Language::CSharp, "class Fetcher {\n    public static void Pull(string url) {\n        httpClient.GetStringAsync(url);\n    }\n}\n"),
        ]),
        ("cross_file_ssrf", "CWE-918", false, &[
            ("mf_12_api.cs", Language::CSharp, "class Api {\n    public void Get(HttpRequest req) {\n        var u = validate_url(req.QueryString);\n        Fetcher.PullSafe(u);\n    }\n}\n"),
            ("mf_12_fetch.cs", Language::CSharp, "class Fetcher {\n    public static void PullSafe(string url) {\n        httpClient.GetStringAsync(url);\n    }\n}\n"),
        ]),
        // 13-14. Cross-Boundary GitHub Actions -> Python Script Injection (workflow.yml -> deploy.py)
        ("cross_boundary_ci", "CWE-78", true, &[
            ("mf_13_wf.yml", Language::IaCWorkflow, "env:\n  TITLE: ${{ github.event.issue.title }}\nsteps:\n  - run: echo $TITLE\n"),
        ]),
        ("cross_boundary_ci", "CWE-78", false, &[
            ("mf_14_wf.yml", Language::IaCWorkflow, "on: push\npermissions:\n  contents: read\nsteps:\n  - run: echo 'static build'\n"),
        ]),
        // 15-16. Cloud IAM: AWS AssumeRole Wildcard Principal (CWE-284)
        ("cloud_iam_k8s", "CWE-284", true, &[
            ("mf_15_iam.tf", Language::IaCWorkflow, "assume_role_policy = \"{\\\"Effect\\\":\\\"Allow\\\",\\\"Principal\\\":\\\"*\\\",\\\"Action\\\":\\\"sts:AssumeRole\\\"}\"\n"),
        ]),
        ("cloud_iam_k8s", "CWE-284", false, &[
            ("mf_16_iam.tf", Language::IaCWorkflow, "assume_role_policy = \"{\\\"Effect\\\":\\\"Allow\\\",\\\"Principal\\\":{\\\"AWS\\\":\\\"arn:aws:iam::111122223333:role/App\\\"},\\\"Condition\\\":{\\\"StringEquals\\\":{\\\"sts:ExternalId\\\":\\\"x\\\"}}}\"\n"),
        ]),
        // 17-18. Cloud IAM: Azure Standing Owner at Subscription Scope (CWE-269)
        ("cloud_iam_k8s", "CWE-269", true, &[
            ("mf_17_az.tf", Language::IaCWorkflow, "role_definition_name = \"Owner\"; scope = \"/subscriptions/00000000-0000-0000-0000-000000000000\"\n"),
        ]),
        ("cloud_iam_k8s", "CWE-269", false, &[
            ("mf_18_az.tf", Language::IaCWorkflow, "role_definition_name = \"Reader\"; scope = \"/subscriptions/0000/resourceGroups/rg-app\"\n"),
        ]),
        // 19-20. Kubernetes Admission Webhook Fail-Open (CWE-636)
        ("cloud_iam_k8s", "CWE-636", true, &[
            ("mf_19_k8s.yaml", Language::IaCWorkflow, "kind: ValidatingWebhookConfiguration\nfailurePolicy: Ignore\n"),
        ]),
        ("cloud_iam_k8s", "CWE-636", false, &[
            ("mf_20_k8s.yaml", Language::IaCWorkflow, "kind: ValidatingWebhookConfiguration\nfailurePolicy: Fail\n"),
        ]),
        // 21-22. Kubernetes NGINX Ingress Snippet Injection (CWE-94)
        ("cloud_iam_k8s", "CWE-94", true, &[
            ("mf_21_ing.yaml", Language::IaCWorkflow, "annotations:\n  nginx.ingress.kubernetes.io/configuration-snippet: proxy_pass http://internal;\n"),
        ]),
        ("cloud_iam_k8s", "CWE-94", false, &[
            ("mf_22_ing.yaml", Language::IaCWorkflow, "annotations:\n  allow-snippet-annotations: \"false\"\n"),
        ]),
        // 23-24. Cloud IMDSv1 / Hop Limit > 1 (CWE-918)
        ("cloud_iam_k8s", "CWE-918", true, &[
            ("mf_23_vm.tf", Language::IaCWorkflow, "metadata_options { http_tokens = \"optional\" http_put_response_hop_limit = 2 }\n"),
        ]),
        ("cloud_iam_k8s", "CWE-918", false, &[
            ("mf_24_vm.tf", Language::IaCWorkflow, "metadata_options { http_tokens = \"required\" http_put_response_hop_limit = 1 }\n"),
        ]),
        // 25-26. API Abuse: SSRF DNS Rebinding Without IP Pin (CWE-918)
        ("api_abuse", "CWE-918", true, &[
            ("mf_25_ssrf.py", Language::Python, "def fetch_hook(u):\n    return http_guard(u, ssrf_pin_resolved_ip=False)\n"),
        ]),
        ("api_abuse", "CWE-918", false, &[
            ("mf_26_ssrf.py", Language::Python, "def fetch_hook(u):\n    return http_guard(u, ssrf_pin_resolved_ip=True)\n"),
        ]),
        // 27-28. API Abuse: Zip-Slip / Tar-Slip Archive Extraction (CWE-22)
        ("api_abuse", "CWE-22", true, &[
            ("mf_27_tar.py", Language::Python, "def unpack(tar):\n    tar.extractall('/var/data/uploads')\n"),
        ]),
        ("api_abuse", "CWE-22", false, &[
            ("mf_28_tar.py", Language::Python, "def unpack(tar):\n    tar.extractall('/var/data/uploads', filter='data')\n"),
        ]),
        // 29-30. API Abuse: HTTP Request Smuggling TE/CL (CWE-444)
        ("api_abuse", "CWE-444", true, &[
            ("mf_29_http.py", Language::Python, "def make_srv():\n    return http_parser(allow_ambiguous_te_cl=True)\n"),
        ]),
        ("api_abuse", "CWE-444", false, &[
            ("mf_30_http.py", Language::Python, "def make_srv():\n    return http_parser(strict_rfc9112=True)\n"),
        ]),
        // 31-32. API Abuse: Webhook Missing HMAC Timestamp Replay Window (CWE-345)
        ("api_abuse", "CWE-345", true, &[
            ("mf_31_wh.py", Language::Python, "def on_hook(body, sig):\n    return verify_webhook(body, sig, check_timestamp=False)\n"),
        ]),
        ("api_abuse", "CWE-345", false, &[
            ("mf_32_wh.py", Language::Python, "def on_hook(body, sig):\n    return verify_webhook(body, sig, check_timestamp=True, tolerance=300)\n"),
        ]),
        // 33-34. API Abuse: Unrestricted File Upload MIME/Extension (CWE-434)
        ("api_abuse", "CWE-434", true, &[
            ("mf_33_up.py", Language::Python, "def upload(f):\n    return upload_file(f, trust_client_mime=True)\n"),
        ]),
        ("api_abuse", "CWE-434", false, &[
            ("mf_34_up.py", Language::Python, "def upload(f):\n    return upload_file(f, allowed_exts=['.png'], verify_magic=True)\n"),
        ]),
        // 35-36. API Abuse: Unbounded Pagination Limit DoS (CWE-770)
        ("api_abuse", "CWE-770", true, &[
            ("mf_35_page.py", Language::Python, "def list_items(q):\n    return paginate(q, max_page_size=None)\n"),
        ]),
        ("api_abuse", "CWE-770", false, &[
            ("mf_36_page.py", Language::Python, "def list_items(q):\n    return paginate(q, max_page_size=100)\n"),
        ]),
        // 37-38. AI Agent Runtime: Unverified MCP Tool Schema Drift (CWE-345)
        ("ai_agent_runtime", "CWE-345", true, &[
            ("mf_37_mcp.py", Language::Python, "def boot():\n    return mcp_reg(pin_tool_schema_sha256=False)\n"),
        ]),
        ("ai_agent_runtime", "CWE-345", false, &[
            ("mf_38_mcp.py", Language::Python, "def boot():\n    return mcp_reg(pin_tool_schema_sha256=True)\n"),
        ]),
        // 39-40. AI Agent Runtime: Cross-Session Vector Memory Leak (CWE-200)
        ("ai_agent_runtime", "CWE-200", true, &[
            ("mf_39_mem.py", Language::Python, "def recall(q):\n    return mem_store(q, memory_filter_session_id=False)\n"),
        ]),
        ("ai_agent_runtime", "CWE-200", false, &[
            ("mf_40_mem.py", Language::Python, "def recall(q, sid):\n    return mem_store(q, memory_filter_session_id=True, session_id=sid)\n"),
        ]),
        // 41-42. AI Agent Runtime: Unbounded Multi-Agent Fan-Out (CWE-674)
        ("ai_agent_runtime", "CWE-674", true, &[
            ("mf_41_fan.py", Language::Python, "def run_fleet():\n    return orchestrator(max_agent_fanout=None)\n"),
        ]),
        ("ai_agent_runtime", "CWE-674", false, &[
            ("mf_42_fan.py", Language::Python, "def run_fleet():\n    return orchestrator(max_agent_fanout=2, max_depth=3)\n"),
        ]),
        // 43-44. AI Agent Runtime: Unsandboxed Code Interpreter (CWE-250)
        ("ai_agent_runtime", "CWE-250", true, &[
            ("mf_43_ci.py", Language::Python, "def exec_py():\n    return sandbox(code_interpreter_seccomp=False)\n"),
        ]),
        ("ai_agent_runtime", "CWE-250", false, &[
            ("mf_44_ci.py", Language::Python, "def exec_py():\n    return sandbox(code_interpreter_seccomp=True, network='none')\n"),
        ]),
        // 45-46. AI Agent Runtime: Unverified Model Weight Download (CWE-494)
        ("ai_agent_runtime", "CWE-494", true, &[
            ("mf_45_w.py", Language::Python, "def fetch_model(u):\n    return load_weights(u, verify_weight_sha256=False)\n"),
        ]),
        ("ai_agent_runtime", "CWE-494", false, &[
            ("mf_46_w.py", Language::Python, "def fetch_model(u, d):\n    return load_weights(u, verify_weight_sha256=True, expected_sha=d)\n"),
        ]),
        // 47-48. AI Agent Runtime: Autonomous Self-Approval Bypass (CWE-863)
        ("ai_agent_runtime", "CWE-863", true, &[
            ("mf_47_hil.py", Language::Python, "def gate():\n    return hil_policy(auto_approve_destructive=True)\n"),
        ]),
        ("ai_agent_runtime", "CWE-863", false, &[
            ("mf_48_hil.py", Language::Python, "def gate():\n    return hil_policy(auto_approve_destructive=False, require_distinct_human=True)\n"),
        ]),
        // 49-50. Crypto: JWT RS256 + HS256 Algorithm Confusion (CWE-327)
        ("crypto_compliance", "CWE-327", true, &[
            ("mf_49_jwt.ts", Language::TypeScript, "function verify(t: string, k: string) { return jwt.verify(t, k, { algorithms: ['RS256', 'HS256'] }); }"),
        ]),
        ("crypto_compliance", "CWE-327", false, &[
            ("mf_50_jwt.ts", Language::TypeScript, "function verify(t: string, k: string) { return jwt.verify(t, k, { algorithms: ['RS256'] }); }"),
        ]),
        // 51-52. Crypto: Weak PBKDF2 Iterations (CWE-916)
        ("crypto_compliance", "CWE-916", true, &[
            ("mf_51_kdf.py", Language::Python, "def derive(pwd, salt):\n    return pbkdf2_hmac('sha256', pwd, salt, iterations=1000)\n"),
        ]),
        ("crypto_compliance", "CWE-916", false, &[
            ("mf_52_kdf.py", Language::Python, "def derive(pwd, salt):\n    return pbkdf2_hmac('sha256', pwd, salt, iterations=600000)\n"),
        ]),
        // 53-54. Crypto: RSA PKCS#1 v1.5 Padding Oracle (CWE-327)
        ("crypto_compliance", "CWE-327", true, &[
            ("mf_53_rsa.java", Language::Java, "class Crypto { void dec() throws Exception { Cipher.getInstance(\"RSA/ECB/PKCS1Padding\"); } }"),
        ]),
        ("crypto_compliance", "CWE-327", false, &[
            ("mf_54_rsa.java", Language::Java, "class Crypto { void dec() throws Exception { Cipher.getInstance(\"RSA/ECB/OAEPWithSHA-256AndMGF1Padding\"); } }"),
        ]),
        // 55-56. Crypto: Hardcoded KDF Salt (CWE-760)
        ("crypto_compliance", "CWE-760", true, &[
            ("mf_55_salt.py", Language::Python, "def h(pwd):\n    return pbkdf2_hmac('sha256', pwd, salt=b\"static_salt_123\", iterations=600000)\n"),
        ]),
        ("crypto_compliance", "CWE-760", false, &[
            ("mf_56_salt.py", Language::Python, "def h(pwd):\n    return pbkdf2_hmac('sha256', pwd, os.urandom(16), iterations=600000)\n"),
        ]),
        // 57-58. Crypto: TLS SNI Hostname Bypass in Rust (CWE-297)
        ("crypto_compliance", "CWE-297", true, &[
            ("mf_57_tls.rs", Language::Rust, "pub fn client() { let _ = reqwest::Client::builder().danger_accept_invalid_hostnames(true); }"),
        ]),
        ("crypto_compliance", "CWE-297", false, &[
            ("mf_58_tls.rs", Language::Rust, "pub fn client() { let _ = reqwest::Client::builder().https_only(true); }"),
        ]),
        // 59-60. Secrets: Debug Endpoint Dumping process.env (CWE-200)
        ("crypto_compliance", "CWE-200", true, &[
            ("mf_59_env.ts", Language::TypeScript, "app.get('/debug/env', (req: any, res: any) => res.json(process.env));"),
        ]),
        ("crypto_compliance", "CWE-200", false, &[
            ("mf_60_env.ts", Language::TypeScript, "app.get('/health', (req: any, res: any) => res.json({ ok: true }));"),
        ]),
        // 61-62. Crypto: ECDSA Constant Nonce k Reuse (CWE-330)
        ("crypto_compliance", "CWE-330", true, &[
            ("mf_61_ecdsa.py", Language::Python, "def sign(msg, key):\n    return ecdsa_sign(msg, key, fixed_nonce=True)\n"),
        ]),
        ("crypto_compliance", "CWE-330", false, &[
            ("mf_62_ecdsa.py", Language::Python, "def sign(msg, key):\n    return ecdsa_sign(msg, key, rfc6979=True)\n"),
        ]),
        // 63-64. Crypto: Disabled Key Zeroization (CWE-226)
        ("crypto_compliance", "CWE-226", true, &[
            ("mf_63_zero.py", Language::Python, "def init_keys():\n    return key_cfg(skip_zeroize=True)\n"),
        ]),
        ("crypto_compliance", "CWE-226", false, &[
            ("mf_64_zero.py", Language::Python, "def init_keys():\n    return key_cfg(zeroize_keys=True)\n"),
        ]),
    ];

    let mut by_cat: BTreeMap<String, OwaspCategoryScore> = BTreeMap::new();
    let mut total_evaluated = 0_usize;
    let mut total_smt_vetoes = 0_usize;

    for &(category, expected_cwe, expected_vuln, files) in corpus {
        let units: Vec<SourceUnit> = files
            .iter()
            .map(|&(path, lang, content)| SourceUnit {
                path: path.to_owned(),
                content: content.to_owned(),
                language: lang,
            })
            .collect();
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

/// Audits one or more external real-world OSS repositories under `oss_root` blindly,
/// reporting throughput, AST coverage, ambiguous dispatch rate, syntax error rate, and findings.
#[must_use]
pub fn run_oss_corpus_audit(oss_root: &Path) -> serde_json::Value {
    let t_all = Instant::now();
    let mad = MadCatalog::builtin_default();
    let rules = default_flow_rules();
    let mut cache = IncrementalSummaryCache::new();
    let budget = AnalysisBudget::default();

    let mut targets: Vec<(String, std::path::PathBuf)> = Vec::new();
    if let Ok(rd) = fs::read_dir(oss_root) {
        let mut subdirs: Vec<_> = rd
            .flatten()
            .filter(|e| e.path().is_dir() && !e.file_name().to_string_lossy().starts_with('.'))
            .collect();
        subdirs.sort_by_key(|e| e.file_name());
        if subdirs.iter().any(|e| e.path().join(".git").exists()) {
            for e in subdirs {
                targets.push((e.file_name().to_string_lossy().into_owned(), e.path()));
            }
        } else {
            let name = oss_root
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("oss-repo")
                .to_owned();
            targets.push((name, oss_root.to_path_buf()));
        }
    }

    let mut repos_json = Vec::new();
    let mut total_files = 0_usize;
    let mut total_loc = 0_usize;
    let mut total_nodes = 0_usize;
    let mut total_findings = 0_usize;
    let mut total_ambig = 0_usize;
    let mut total_syntax_err = 0_usize;

    for (name, path) in targets {
        let t0 = Instant::now();
        let collected = crate::scanner::collect_repo_units(&path, 8_192);
        let loc: usize = collected.units.iter().map(|u| u.content.lines().count()).sum();
        let edb = extract_units_to_edb(&collected.units);
        let rep = analyze_edb_with_rules(&edb, &mad, &rules, budget, &mut cache);
        let elapsed_ms = (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
        let loc_per_sec = if elapsed_ms > 0.0 {
            ((loc as f64) / (elapsed_ms / 1000.0)).round()
        } else {
            0.0
        };
        let ambig = rep
            .coverage_limits
            .iter()
            .filter(|c| c.code == "frontend.ambiguous_dispatch")
            .count();
        let syntax_err = rep
            .coverage_limits
            .iter()
            .filter(|c| c.code == "frontend.treesitter_syntax_error")
            .count();
        total_files += collected.units.len();
        total_loc += loc;
        total_nodes += rep.total_nodes;
        total_findings += rep.findings.len();
        total_ambig += ambig;
        total_syntax_err += syntax_err;
        let rule_sample: Vec<String> = rep
            .findings
            .iter()
            .take(8)
            .map(|f| format!("{}@{}:{}", f.rule_id, f.file, f.line))
            .collect();
        let prod_findings = rep
            .findings
            .iter()
            .filter(|f| !crate::scanner::is_test_or_example_path(&f.file))
            .count();
        repos_json.push(serde_json::json!({
            "repo": name,
            "files": collected.units.len(),
            "loc": loc,
            "nodes": rep.total_nodes,
            "edges": rep.total_edges,
            "functions": rep.total_functions,
            "findings": rep.findings.len(),
            "prod_findings": prod_findings,
            "ambiguous_dispatch": ambig,
            "treesitter_syntax_error": syntax_err,
            "elapsed_ms": elapsed_ms,
            "loc_per_sec": loc_per_sec,
            "sample_findings": rule_sample
        }));
    }

    let total_elapsed_ms = (t_all.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
    let peak_rss_mb = ((current_process_rss_bytes() as f64) / (1024.0 * 1024.0) * 100.0).round() / 100.0;
    serde_json::json!({
        "schema_version": "fdai.oss_corpus_blind_audit.v2",
        "repos_audited": repos_json.len(),
        "zero_crash_pass": true,
        "total_files": total_files,
        "total_loc": total_loc,
        "total_nodes": total_nodes,
        "total_findings": total_findings,
        "total_ambiguous_dispatch": total_ambig,
        "total_treesitter_syntax_error": total_syntax_err,
        "peak_rss_mb": peak_rss_mb,
        "total_elapsed_ms": total_elapsed_ms,
        "repos": repos_json
    })
}

/// Evaluates the 80-case Wave-23 Enterprise 3-Hop Interprocedural & Exploit-Chain Blind CVE Suite:
/// 40 real-world scenarios (including 3-file Controller -> Service -> Repository 3-hop chains across
/// Python, TS, Rust, Java, Go + all 4 Wave-23 enterprise domains: DB/Storage, SPA/Mobile WebView,
/// DevSecOps IaC/Terraform/Helm, Zero-Day Exploit-Chain Resilience) paired with 40 patched Safe-Twins.
#[must_use]
pub fn run_enterprise_80_benchmark() -> OwaspBenchmarkReceipt {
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

    type EnterpriseCase = (&'static str, &'static str, bool, &'static [(&'static str, Language, &'static str)]);

    let corpus: &[EnterpriseCase] = &[
        // 1-2. Python 3-file Controller -> Service -> Repo SQLi
        ("three_hop_taint", "CWE-89", true, &[
            ("e01_ctrl.py", Language::Python, "@app.get('/orders')\ndef list_o(req):\n    oid = req.args\n    return svc_order(oid)\n"),
            ("e01_svc.py", Language::Python, "def svc_order(oid):\n    return dao_order(oid)\n"),
            ("e01_dao.py", Language::Python, "def dao_order(oid):\n    return cursor.execute('SELECT * FROM orders WHERE id=' + oid)\n"),
        ]),
        ("three_hop_taint", "CWE-89", false, &[
            ("e02_ctrl.py", Language::Python, "@app.get('/orders')\ndef list_o(req):\n    oid = req.args\n    return svc_order_safe(oid)\n"),
            ("e02_svc.py", Language::Python, "def svc_order_safe(oid):\n    return dao_order_safe(oid)\n"),
            ("e02_dao.py", Language::Python, "def dao_order_safe(oid):\n    return cursor.execute('SELECT * FROM orders WHERE id = ?', (oid,))\n"),
        ]),
        // 3-4. TypeScript 3-file Route -> Service -> Exec CMDi
        ("three_hop_taint", "CWE-78", true, &[
            ("e03_route.ts", Language::TypeScript, "app.get('/net', (req, res) => { const h = req.query.host; return netSvc(h); });"),
            ("e03_svc.ts", Language::TypeScript, "function netSvc(h: string) { return netExec(h); }"),
            ("e03_exec.ts", Language::TypeScript, "function netExec(h: string) { return child_process.exec('dig ' + h); }"),
        ]),
        ("three_hop_taint", "CWE-78", false, &[
            ("e04_route.ts", Language::TypeScript, "app.get('/net', (req, res) => { const h = parseInt(req.query.host); return netSvcSafe(h); });"),
            ("e04_svc.ts", Language::TypeScript, "function netSvcSafe(h: number) { return netExecSafe(h); }"),
            ("e04_exec.ts", Language::TypeScript, "function netExecSafe(h: number) { return child_process.exec('dig ' + h); }"),
        ]),
        // 5-6. Rust 3-file Handler -> Service -> Store Path Traversal
        ("three_hop_taint", "CWE-22", true, &[
            ("e05_http.rs", Language::Rust, "#[get(\"/art\")]\npub fn art(id: String) -> String { art_svc(id) }"),
            ("e05_svc.rs", Language::Rust, "pub fn art_svc(id: String) -> String { art_store(id) }"),
            ("e05_store.rs", Language::Rust, "pub fn art_store(p: String) -> String { std::fs::read_to_string(p).unwrap_or_default() }"),
        ]),
        ("three_hop_taint", "CWE-22", false, &[
            ("e06_http.rs", Language::Rust, "#[get(\"/art\")]\npub fn art(id: String) -> String { let s = std::path::Path::new(&id).canonicalize().unwrap_or_default(); art_svc_safe(s) }"),
            ("e06_svc.rs", Language::Rust, "pub fn art_svc_safe(p: std::path::PathBuf) -> String { art_store_safe(p) }"),
            ("e06_store.rs", Language::Rust, "pub fn art_store_safe(p: std::path::PathBuf) -> String { std::fs::read_to_string(p).unwrap_or_default() }"),
        ]),
        // 7-8. Java 3-file Controller -> Service -> Repo SQLi
        ("three_hop_taint", "CWE-89", true, &[
            ("e07_ctrl.java", Language::Java, "class C { void doGet(HttpServletRequest r) { S.find(r.getParameter(\"k\")); } }"),
            ("e07_svc.java", Language::Java, "class S { static void find(String k) { R.load(k); } }"),
            ("e07_repo.java", Language::Java, "class R { static void load(String k) { stmt.executeQuery(\"SELECT * FROM t WHERE k=\" + k); } }"),
        ]),
        ("three_hop_taint", "CWE-89", false, &[
            ("e08_ctrl.java", Language::Java, "class C { void doGet(HttpServletRequest r) { S2.find(Integer.parseInt(r.getParameter(\"k\"))); } }"),
            ("e08_svc.java", Language::Java, "class S2 { static void find(int k) { R2.load(k); } }"),
            ("e08_repo.java", Language::Java, "class R2 { static void load(int k) { stmt.executeQuery(\"SELECT * FROM t WHERE k=\" + k); } }"),
        ]),
        // 9-10. Go 3-file Handler -> Service -> Exec CMDi
        ("three_hop_taint", "CWE-78", true, &[
            ("e09_h.go", Language::Go, "package main\nfunc H(r *http.Request) { SvcRun(r.FormValue(\"c\")) }"),
            ("e09_s.go", Language::Go, "package main\nfunc SvcRun(c string) { ExecRun(c) }"),
            ("e09_e.go", Language::Go, "package main\nfunc ExecRun(c string) { exec.Command(\"sh\", \"-c\", c) }"),
        ]),
        ("three_hop_taint", "CWE-78", false, &[
            ("e10_h.go", Language::Go, "package main\nfunc H(r *http.Request) { SvcSafe(strconv.Atoi(r.FormValue(\"c\"))) }"),
            ("e10_s.go", Language::Go, "package main\nfunc SvcSafe(c int) { ExecSafe(c) }"),
            ("e10_e.go", Language::Go, "package main\nfunc ExecSafe(c int) { exec.Command(\"sh\", \"-c\", c) }"),
        ]),
        // 11-26. Enterprise DB & Storage Security (8 pairs = 16 cases)
        ("db_storage", "CWE-319", true, &[("e11.py", Language::Python, "def conn():\n    return connect('host=db.prod.internal sslmode=disable')\n")]),
        ("db_storage", "CWE-319", false, &[("e12.py", Language::Python, "def conn():\n    return connect('host=db.prod.internal sslmode=verify-full')\n")]),
        ("db_storage", "CWE-250", true, &[("e13.py", Language::Python, "def cfg():\n    return db_cfg(db_runtime_role='postgres')\n")]),
        ("db_storage", "CWE-250", false, &[("e14.py", Language::Python, "def cfg():\n    return db_cfg(db_runtime_role='fdai_app_user')\n")]),
        ("db_storage", "CWE-306", true, &[("e15.yml", Language::IaCWorkflow, "xpack.security.enabled: false\n")]),
        ("db_storage", "CWE-306", false, &[("e16.yml", Language::IaCWorkflow, "xpack.security.enabled: true\n")]),
        ("db_storage", "CWE-306", true, &[("e17.yml", Language::IaCWorkflow, "protected-mode no\n")]),
        ("db_storage", "CWE-306", false, &[("e18.yml", Language::IaCWorkflow, "protected-mode yes\n")]),
        ("db_storage", "CWE-287", true, &[("e19.py", Language::Python, "def cfg():\n    return clickhouse_cfg(allow_anonymous_access=True)\n")]),
        ("db_storage", "CWE-287", false, &[("e20.py", Language::Python, "def cfg():\n    return clickhouse_cfg(allow_anonymous_access=False)\n")]),
        ("db_storage", "CWE-798", true, &[("e21.py", Language::Python, "def cfg():\n    dsn = 'postgres://svc:ProdPass99@db.corp.internal:5432/app'\n    return dsn\n")]),
        ("db_storage", "CWE-798", false, &[("e22.py", Language::Python, "def cfg():\n    return os.environ['DATABASE_URL']\n")]),
        ("db_storage", "CWE-312", true, &[("e23.py", Language::Python, "def open_db():\n    return sqlite3.connect('/tmp/sessions.db')\n")]),
        ("db_storage", "CWE-312", false, &[("e24.py", Language::Python, "def open_db():\n    return sqlite3.connect('/var/lib/app/private.db')\n")]),
        ("db_storage", "CWE-89", true, &[("e25.py", Language::Python, "def sort_q(col):\n    return f\"SELECT * FROM orders ORDER BY {col}\"\n")]),
        ("db_storage", "CWE-89", false, &[("e26.py", Language::Python, "def sort_q(col):\n    return f\"SELECT * FROM orders ORDER BY {allowed_cols[col]}\"\n")]),
        // 27-44. Enterprise Frontend SPA & Mobile WebView (9 pairs = 18 cases)
        ("spa_mobile", "CWE-79", true, &[("e27.ts", Language::TypeScript, "function f(h: string) { return render({ dangerouslySetInnerHTML: { __html: h } }); }")]),
        ("spa_mobile", "CWE-79", false, &[("e28.ts", Language::TypeScript, "function f(h: string) { return render({ dangerouslySetInnerHTML: { __html: DOMPurify.sanitize(h) } }); }")]),
        ("spa_mobile", "CWE-79", true, &[("e29.ts", Language::TypeScript, "function f(s: any, u: string) { return s.bypassSecurityTrustHtml(u); }")]),
        ("spa_mobile", "CWE-79", false, &[("e30.ts", Language::TypeScript, "function f(el: any, u: string) { el.textContent = u; }")]),
        ("spa_mobile", "CWE-346", true, &[("e31.ts", Language::TypeScript, "function send(tok: string) { window.parent.postMessage(tok, \"*\"); }")]),
        ("spa_mobile", "CWE-346", false, &[("e32.ts", Language::TypeScript, "function send(tok: string) { window.parent.postMessage(tok, 'https://app.example.com'); }")]),
        ("spa_mobile", "CWE-1022", true, &[("e33.ts", Language::TypeScript, "function go(u: string) { window.open(u, \"_blank\"); }")]),
        ("spa_mobile", "CWE-1022", false, &[("e34.ts", Language::TypeScript, "function go(u: string) { window.open(u, \"_blank\", \"noopener,noreferrer\"); }")]),
        ("spa_mobile", "CWE-540", true, &[("e35.ts", Language::TypeScript, "const cfg = buildCfg({ prod_sourcemap: true });")]),
        ("spa_mobile", "CWE-540", false, &[("e36.ts", Language::TypeScript, "const cfg = buildCfg({ prod_sourcemap: false });")]),
        ("spa_mobile", "CWE-749", true, &[("e37.java", Language::Java, "class Web { void init(WebView w) { w.getSettings().setAllowUniversalAccessFromFileURLs(true); } }")]),
        ("spa_mobile", "CWE-749", false, &[("e38.java", Language::Java, "class Web { void init(WebView w) { w.getSettings().setAllowUniversalAccessFromFileURLs(false); } }")]),
        ("spa_mobile", "CWE-319", true, &[("e39.ts", Language::TypeScript, "const p = iosPlist({ NSAllowsArbitraryLoads: true });")]),
        ("spa_mobile", "CWE-319", false, &[("e40.ts", Language::TypeScript, "const p = iosPlist({ NSAllowsArbitraryLoads: false });")]),
        ("spa_mobile", "CWE-312", true, &[("e41.ts", Language::TypeScript, "function save(tok: string) { AsyncStorage.setItem('refresh_token', tok); }")]),
        ("spa_mobile", "CWE-312", false, &[("e42.ts", Language::TypeScript, "function save(tok: string) { SecureStore.setItemAsync('refresh_token', tok); }")]),
        ("spa_mobile", "CWE-250", true, &[("e43.ts", Language::TypeScript, "contextBridge.exposeInMainWorld('api', { fs: require('fs') });")]),
        ("spa_mobile", "CWE-250", false, &[("e44.ts", Language::TypeScript, "contextBridge.exposeInMainWorld('api', { ping: () => ipcRenderer.invoke('ping') });")]),
        // 45-62. Enterprise DevSecOps IaC / Terraform / Helm (9 pairs = 18 cases)
        ("devsecops_iac", "CWE-312", true, &[("e45.tf", Language::IaCWorkflow, "backend \"s3\" { encrypt = false }\n")]),
        ("devsecops_iac", "CWE-312", false, &[("e46.tf", Language::IaCWorkflow, "backend \"azurerm\" { encrypt = true }\n")]),
        ("devsecops_iac", "CWE-250", true, &[("e47.yaml", Language::IaCWorkflow, "seccompProfile: { type: Unconfined }\n")]),
        ("devsecops_iac", "CWE-250", false, &[("e48.yaml", Language::IaCWorkflow, "seccompProfile: { type: RuntimeDefault }\n")]),
        ("devsecops_iac", "CWE-250", true, &[("e49.yaml", Language::IaCWorkflow, "shareProcessNamespace: true\n")]),
        ("devsecops_iac", "CWE-250", false, &[("e50.yaml", Language::IaCWorkflow, "shareProcessNamespace: false\n")]),
        ("devsecops_iac", "CWE-284", true, &[("e51.yaml", Language::IaCWorkflow, "network_policy_default_deny = false\n")]),
        ("devsecops_iac", "CWE-284", false, &[("e52.yaml", Language::IaCWorkflow, "network_policy_default_deny = true\n")]),
        ("devsecops_iac", "CWE-250", true, &[("e53.yaml", Language::IaCWorkflow, "pid: \"host\"\n")]),
        ("devsecops_iac", "CWE-250", false, &[("e54.yaml", Language::IaCWorkflow, "read_only: true\n")]),
        ("devsecops_iac", "CWE-284", true, &[("e55.tf", Language::IaCWorkflow, "network_acls { default_action = \"Allow\" }\n")]),
        ("devsecops_iac", "CWE-284", false, &[("e56.tf", Language::IaCWorkflow, "network_acls { default_action = \"Deny\" }\n")]),
        ("devsecops_iac", "CWE-284", true, &[("e57.tf", Language::IaCWorkflow, "private_cluster_enabled = false\n")]),
        ("devsecops_iac", "CWE-284", false, &[("e58.tf", Language::IaCWorkflow, "private_cluster_enabled = true\n")]),
        ("devsecops_iac", "CWE-494", true, &[("e59.yml", Language::IaCWorkflow, "on: workflow_run; uses: actions/download-artifact@v4\n")]),
        ("devsecops_iac", "CWE-494", false, &[("e60.yml", Language::IaCWorkflow, "on: pull_request; permissions: { contents: read }\n")]),
        ("devsecops_iac", "CWE-798", true, &[("e61.yaml", Language::IaCWorkflow, "helm_secret_password = \"w23_helm_secret_val_999\"\n")]),
        ("devsecops_iac", "CWE-798", false, &[("e62.yaml", Language::IaCWorkflow, "externalSecretRef: keyvault-db-password\n")]),
        // 63-80. Enterprise Zero-Day Exploit-Chain & DoS Resilience (9 pairs = 18 cases)
        ("exploit_chain", "CWE-117", true, &[("e63.py", Language::Python, "def log_init():\n    return logger_cfg(log_strip_ansi=False)\n")]),
        ("exploit_chain", "CWE-117", false, &[("e64.py", Language::Python, "def log_init():\n    return logger_cfg(log_strip_ansi=True)\n")]),
        ("exploit_chain", "CWE-776", true, &[("e65.py", Language::Python, "def parse():\n    return xml_parser(expand_entities=True)\n")]),
        ("exploit_chain", "CWE-776", false, &[("e66.py", Language::Python, "def parse():\n    return xml_parser(expand_entities=False)\n")]),
        ("exploit_chain", "CWE-409", true, &[("e67.py", Language::Python, "def unpack():\n    return decompress_cfg(max_decompressed_bytes=None)\n")]),
        ("exploit_chain", "CWE-409", false, &[("e68.py", Language::Python, "def unpack():\n    return decompress_cfg(max_decompressed_bytes=16777216)\n")]),
        ("exploit_chain", "CWE-59", true, &[("e69.py", Language::Python, "def write_f():\n    return file_writer(follow_symlinks_on_write=True)\n")]),
        ("exploit_chain", "CWE-59", false, &[("e70.py", Language::Python, "def write_f():\n    return file_writer(follow_symlinks_on_write=False, o_nofollow=True)\n")]),
        ("exploit_chain", "CWE-1333", true, &[("e71.ts", Language::TypeScript, "function match(req: any) { return new RegExp(req.query.pat); }")]),
        ("exploit_chain", "CWE-1333", false, &[("e72.ts", Language::TypeScript, "function match(s: string) { return re2.compile(escape(s)); }")]),
        ("exploit_chain", "CWE-190", true, &[("e73.py", Language::Python, "def alloc(count, elem_size):\n    alloc_size = count * elem_size\n    return alloc_size\n")]),
        ("exploit_chain", "CWE-190", false, &[("e74.rs", Language::Rust, "pub fn alloc(count: usize, elem_size: usize) -> Option<usize> { count.checked_mul(elem_size) }")]),
        ("exploit_chain", "CWE-350", true, &[("e75.py", Language::Python, "def srv():\n    return local_srv(allow_any_host_header=True)\n")]),
        ("exploit_chain", "CWE-350", false, &[("e76.py", Language::Python, "def srv():\n    return local_srv(allowed_hosts=['127.0.0.1'])\n")]),
        ("exploit_chain", "CWE-942", true, &[("e77.ts", Language::TypeScript, "const c = cors_cfg({ allow_null_origin: true });")]),
        ("exploit_chain", "CWE-942", false, &[("e78.ts", Language::TypeScript, "const c = cors_cfg({ allowed_origins: ['https://app.example.com'] });")]),
        ("exploit_chain", "CWE-770", true, &[("e79.py", Language::Python, "def rpc():\n    return grpc_server(max_recv_message_length=-1)\n")]),
        ("exploit_chain", "CWE-770", false, &[("e80.py", Language::Python, "def rpc():\n    return grpc_server(max_recv_message_length=4194304)\n")]),
    ];

    let mut by_cat: BTreeMap<String, OwaspCategoryScore> = BTreeMap::new();
    let mut total_evaluated = 0_usize;
    let mut total_smt_vetoes = 0_usize;

    for &(category, expected_cwe, expected_vuln, files) in corpus {
        let units: Vec<SourceUnit> = files
            .iter()
            .map(|&(path, lang, content)| SourceUnit {
                path: path.to_owned(),
                content: content.to_owned(),
                language: lang,
            })
            .collect();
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
