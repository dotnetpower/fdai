//! FDAI-QL declarative rule engine, CodeQL Models-as-Data (MaD) YAML/CSV loader,
//! CFG/Typestate/Interval abstract interpretation, and Bounded SMT Dead-Branch Veto.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub mod engine;
pub mod mad_loader;
pub mod smt_veto;

pub use engine::{
    analyze_edb_with_rules, default_flow_rules, AnalysisReport, AnalyzerFinding, FindingStep,
    FlowRuleSpec,
};
pub use mad_loader::{MadCatalog, MadEntry, MadEntryKind};
pub use smt_veto::{check_guards_satisfiable, is_node_chain_feasible, SmtVerdict};

#[cfg(test)]
mod tests {
    use analyzer_datalog_ifds::IncrementalSummaryCache;
    use analyzer_edb::{AnalysisBudget, Language};
    use analyzer_frontends::{extract_units_to_edb, SourceUnit};

    use super::*;

    #[test]
    fn mad_yaml_loader_parses_official_codeql_extension_format() {
        let yaml = r#"
extensions:
  - addsTo:
      pack: codeql/python-all
      extensible: sinkModel
    data:
      - ["custom.db", "Client", true, "run_raw_sql", "", "", "Argument[0]", "sql-injection", "manual"]
"#;
        let mut cat = MadCatalog::builtin_default();
        let added = cat.load_mad_yaml(yaml);
        assert_eq!(added, 1);
        assert!(cat.matches_sink("sql-injection", "run_raw_sql", "Client.run_raw_sql", "c.run_raw_sql(q)"));
    }

    #[test]
    fn smt_veto_eliminates_dead_branch_false_positive_while_catching_real_5hop_sqli() {
        let vuln_units = vec![
            SourceUnit {
                path: String::from("api.py"),
                language: Language::Python,
                content: String::from(
                    "@app.get('/search')\ndef search(req):\n    raw = req.args\n    return svc_layer(raw)\n",
                ),
            },
            SourceUnit {
                path: String::from("svc.py"),
                language: Language::Python,
                content: String::from(
                    "def svc_layer(term):\n    norm = normalize_term(term)\n    return repo_query(norm)\n",
                ),
            },
            SourceUnit {
                path: String::from("norm.py"),
                language: Language::Python,
                content: String::from("def normalize_term(v):\n    return v\n"),
            },
            SourceUnit {
                path: String::from("repo.py"),
                language: Language::Python,
                content: String::from(
                    "def repo_query(k):\n    sql = 'SELECT * FROM items WHERE name=' + k\n    return cursor.execute(sql)\n",
                ),
            },
        ];

        let edb = extract_units_to_edb(&vuln_units);
        let mad = MadCatalog::builtin_default();
        let rules = default_flow_rules();
        let mut cache = IncrementalSummaryCache::new();
        let report = analyze_edb_with_rules(&edb, &mad, &rules, AnalysisBudget::default(), &mut cache);
        assert!(
            report.findings.iter().any(|f| f.cwe_id == "CWE-89" && f.steps.len() >= 4),
            "must detect multi-file 5-hop SQLi"
        );

        // Safe-Twin 1: Contradictory dead-branch guard -> MUST be vetoed by SMT!
        let dead_branch_safe = vec![SourceUnit {
            path: String::from("dead.py"),
            language: Language::Python,
            content: String::from(
                "@app.get('/dead')\ndef dead_route(req):\n    if x > 10:\n        if x < 5:\n            q = 'SELECT ' + req\n            cursor.execute(q)\n",
            ),
        }];
        let edb_dead = extract_units_to_edb(&dead_branch_safe);
        let rep_dead = analyze_edb_with_rules(&edb_dead, &mad, &rules, AnalysisBudget::default(), &mut cache);
        assert!(rep_dead.findings.is_empty(), "SMT must veto impossible branch");
        assert!(rep_dead.vetoed_by_smt_count >= 1);

        // Safe-Twin 2: Context-specific parameterized SQL binding -> MUST be sanitized!
        let param_safe = vec![SourceUnit {
            path: String::from("safe_sql.py"),
            language: Language::Python,
            content: String::from(
                "@app.get('/safe')\ndef safe_route(req):\n    cursor.execute('SELECT * FROM users WHERE id = ?', (req,))\n",
            ),
        }];
        let edb_safe = extract_units_to_edb(&param_safe);
        let rep_safe = analyze_edb_with_rules(&edb_safe, &mad, &rules, AnalysisBudget::default(), &mut cache);
        assert!(rep_safe.findings.is_empty(), "Parameterized query must yield 0 FP");
    }

    #[test]
    fn typestate_uaf_and_interval_div_by_zero_and_ci_cross_boundary_work() {
        let units = vec![
            SourceUnit {
                path: String::from("mem.c"),
                language: Language::CCpp,
                content: String::from(
                    "void bad_mem(int n) {\n    char* buf = malloc(64);\n    free(buf);\n    puts(buf);\n    int d = 0;\n    int r = n / d;\n}\n",
                ),
            },
            SourceUnit {
                path: String::from(".github/workflows/pr.yml"),
                language: Language::IaCWorkflow,
                content: String::from(
                    "env:\n  PR_TITLE: ${{ github.event.pull_request.title }}\nsteps:\n  - run: echo $PR_TITLE\n",
                ),
            },
        ];
        let edb = extract_units_to_edb(&units);
        let mad = MadCatalog::builtin_default();
        let rules = default_flow_rules();
        let mut cache = IncrementalSummaryCache::new();
        let rep = analyze_edb_with_rules(&edb, &mad, &rules, AnalysisBudget::default(), &mut cache);
        assert!(rep.findings.iter().any(|f| f.cwe_id == "CWE-416"));
        assert!(rep.findings.iter().any(|f| f.cwe_id == "CWE-369"));
        assert!(rep.findings.iter().any(|f| f.cwe_id == "CWE-78"));
    }

    #[test]
    fn adversarial_redteam_regressions_sanitizer_spoof_redos_auth_smt_and_deep_ast() {
        let mad = MadCatalog::builtin_default();
        let rules = default_flow_rules();
        let mut cache = IncrementalSummaryCache::new();

        // 1. CA-RT-12: Sanitizer spoofing inside string literal MUST NOT hide XSS!
        let spoof_units = vec![SourceUnit {
            path: String::from("spoof.ts"),
            language: Language::TypeScript,
            content: String::from(
                "app.get('/x')\nfunction h(req) {\n  const x = req.query;\n  res.send(x + '/* escapeHtml */');\n}\n",
            ),
        }];
        let edb_spoof = extract_units_to_edb(&spoof_units);
        let rep_spoof =
            analyze_edb_with_rules(&edb_spoof, &mad, &rules, AnalysisBudget::default(), &mut cache);
        assert!(
            rep_spoof.findings.iter().any(|f| f.cwe_id == "CWE-79"),
            "sanitizer spoofing in string literal must not suppress XSS"
        );

        // 2. CA-RT-14: ReDoS nested quantifier (CWE-1333) + Missing Auth privileged route (CWE-306)
        let redos_auth_units = vec![SourceUnit {
            path: String::from("admin.py"),
            language: Language::Python,
            content: String::from(
                "@app.post('/admin/delete')\ndef delete_user(uid):\n    p = re.compile('(a+)+$')\n    return p\n",
            ),
        }];
        let edb_ra = extract_units_to_edb(&redos_auth_units);
        let rep_ra =
            analyze_edb_with_rules(&edb_ra, &mad, &rules, AnalysisBudget::default(), &mut cache);
        assert!(rep_ra.findings.iter().any(|f| f.cwe_id == "CWE-1333"));
        assert!(rep_ra.findings.iter().any(|f| f.cwe_id == "CWE-306"));

        // 3. CA-RT-07: SMT OR-clause must stay conservatively SAT; var-to-var contradiction must be UNSAT.
        assert_eq!(check_guards_satisfiable(&["x == 1 || x == 2"]), SmtVerdict::Sat);
        assert!(matches!(
            check_guards_satisfiable(&["(a == b)", "(a != b)"]),
            SmtVerdict::Unsat { .. }
        ));

        // 4. CA-RT-02: 200-deep nested parens must never stack-overflow and must record coverage_limit.
        let deep = format!(
            "function deep(x) {{ return {}x{}; }}\n",
            "(".repeat(200),
            ")".repeat(200)
        );
        let edb_deep = extract_units_to_edb(&[SourceUnit {
            path: String::from("deep.ts"),
            language: Language::TypeScript,
            content: deep,
        }]);
        assert!(edb_deep
            .coverage_limits
            .iter()
            .any(|cl| cl.code == "frontend.max_ast_depth_exceeded"));
    }
}
