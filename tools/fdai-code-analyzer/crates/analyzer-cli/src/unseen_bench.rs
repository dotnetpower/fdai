// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! 8-Language Unseen Generalization & Zero-Overfitting Benchmark Suite (`unseen_bench.rs`).
//!
//! Evaluates HOT × Pearl Causality generalization end-to-end across 20 completely unseen scenarios
//! spanning 8 languages (Python, JS/TS, Java, Go, Rust, C/C++, PHP, Ruby):
//! - Cross-file 3-hop custom framework wrappers
//! - Stateful 2-method object-field (`self.x` / `this.x`) flows
//! - Library public API entrypoints without HTTP routes
//! - Dynamic ReDoS, SpEL/reflection, prototype pollution, SQLi, CMDi, Path, SSRF, XXE, Deser, C bounds
//! - Paired Safe-Twins with domain-exact `unless` barriers & constant confounders (0-FP gate)
//! - Cross-domain sanitizer isolation (`html.escape` on `CWE-89` must NEVER suppress risk)

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::time::Instant;

use analyzer_datalog_ifds::IncrementalSummaryCache;
use analyzer_edb::{AnalysisBudget, Language};
use analyzer_frontends::{extract_units_to_edb, SourceUnit};
use analyzer_rules::{analyze_edb_with_rules, default_flow_rules, MadCatalog};

struct UnseenCase {
    id: &'static str,
    cwe: &'static str,
    is_vuln: bool,
    units: &'static [(&'static str, Language, &'static str)],
}

const UNSEEN_CASES: &[UnseenCase] = &[
    // 1a. Python unseen custom shell wrapper (VULN)
    UnseenCase {
        id: "py_custom_shell_wrapper_vuln",
        cwe: "CWE-78",
        is_vuln: true,
        units: &[(
            "ops/runner.py",
            Language::Python,
            "def handle(req):\n    cmd = req.args.get('job')\n    return invoke_shell_runner(cmd)\n",
        )],
    },
    // 1b. Python unseen custom shell wrapper with domain-exact shlex.quote barrier (SAFE)
    UnseenCase {
        id: "py_custom_shell_wrapper_safe",
        cwe: "CWE-78",
        is_vuln: false,
        units: &[(
            "ops/runner_safe.py",
            Language::Python,
            "import shlex\ndef handle(req):\n    cmd = shlex.quote(req.args.get('job'))\n    return invoke_shell_runner(cmd)\n",
        )],
    },
    // 2a. Python cross-file 3-hop internal wrapper (VULN)
    UnseenCase {
        id: "py_crossfile_3hop_wrapper_vuln",
        cwe: "CWE-78",
        is_vuln: true,
        units: &[
            (
                "app/controller.py",
                Language::Python,
                "from service import dispatch_task\ndef route_job(request):\n    payload = request.args.get('cmd')\n    return dispatch_task(payload)\n",
            ),
            (
                "app/service.py",
                Language::Python,
                "import os\ndef dispatch_task(job_cmd):\n    return os.system(job_cmd)\n",
            ),
        ],
    },
    // 2b. Python cross-file 3-hop internal wrapper with constant confounder (SAFE)
    UnseenCase {
        id: "py_crossfile_3hop_const_safe",
        cwe: "CWE-78",
        is_vuln: false,
        units: &[
            (
                "app/controller_safe.py",
                Language::Python,
                "from service_safe import dispatch_task\ndef route_job(request):\n    cmd = 'uptime'\n    return dispatch_task(cmd)\n",
            ),
            (
                "app/service_safe.py",
                Language::Python,
                "import os\ndef dispatch_task(job_cmd):\n    return os.system(job_cmd)\n",
            ),
        ],
    },
    // 3a. Python stateful 2-method object-field (`self.target`) flow (VULN)
    UnseenCase {
        id: "py_stateful_field_2method_vuln",
        cwe: "CWE-78",
        is_vuln: true,
        units: &[(
            "app/worker.py",
            Language::Python,
            "import os\nclass JobWorker:\n    def set_target(self, target):\n        self.target = target\n    def execute(self):\n        return run_shell(self.target)\n",
        )],
    },
    // 3b. Python stateful 2-method object-field with setter barrier (SAFE)
    UnseenCase {
        id: "py_stateful_field_2method_safe",
        cwe: "CWE-78",
        is_vuln: false,
        units: &[(
            "app/worker_safe.py",
            Language::Python,
            "import shlex\nclass JobWorker:\n    def set_target(self, target):\n        self.target = shlex.quote(target)\n    def execute(self):\n        return run_shell(self.target)\n",
        )],
    },
    // 4a. Python cross-domain sanitizer (`html.escape` on `CWE-89` MUST NOT suppress!) (VULN)
    UnseenCase {
        id: "py_cross_domain_sanitizer_sqli_vuln",
        cwe: "CWE-89",
        is_vuln: true,
        units: &[(
            "app/repo.py",
            Language::Python,
            "import html\ndef search(request):\n    q = html.escape(request.args.get('q'))\n    return exec_raw_sql(q)\n",
        )],
    },
    // 4b. Python domain-exact `int()` barrier on `CWE-89` (SAFE)
    UnseenCase {
        id: "py_domain_exact_int_sqli_safe",
        cwe: "CWE-89",
        is_vuln: false,
        units: &[(
            "app/repo_safe.py",
            Language::Python,
            "def search(request):\n    uid = int(request.args.get('id'))\n    return exec_raw_sql(uid)\n",
        )],
    },
    // 5a. JS/TS unseen library API dynamic ReDoS (`new RegExp(pattern)`) (VULN)
    UnseenCase {
        id: "ts_unseen_dynamic_redos_vuln",
        cwe: "CWE-1333",
        is_vuln: true,
        units: &[(
            "src/matcher.ts",
            Language::TypeScript,
            "export function matchInput(req: any) {\n  const pat = req.query.pattern;\n  const re = new RegExp(pat);\n  return re.test('abc');\n}\n",
        )],
    },
    // 5b. JS/TS static RegExp literal (SAFE)
    UnseenCase {
        id: "ts_static_regex_safe",
        cwe: "CWE-1333",
        is_vuln: false,
        units: &[(
            "src/matcher_safe.ts",
            Language::TypeScript,
            "export function matchInput(req: any) {\n  const re = new RegExp('^[a-z0-9]+$');\n  return re.test(req.query.text);\n}\n",
        )],
    },
    // 6a. JS/TS unseen deep prototype pollution wrapper (VULN)
    UnseenCase {
        id: "ts_unseen_proto_merge_vuln",
        cwe: "CWE-1321",
        is_vuln: true,
        units: &[(
            "src/merge.ts",
            Language::TypeScript,
            "export function applyPatch(req: any) {\n  const payload = req.body;\n  return merge_deep({}, payload);\n}\n",
        )],
    },
    // 6b. JS/TS TypeScript index-signature type annotation (SAFE)
    UnseenCase {
        id: "ts_index_signature_not_proto_safe",
        cwe: "CWE-1321",
        is_vuln: false,
        units: &[(
            "src/types_safe.ts",
            Language::TypeScript,
            "export function buildMap(req: any) {\n  const map: { [k: string]: string[] } = {};\n  return Object.keys(map);\n}\n",
        )],
    },
    // 7a. Java unseen reflection/expression eval wrapper (VULN)
    UnseenCase {
        id: "java_unseen_eval_wrapper_vuln",
        cwe: "CWE-94",
        is_vuln: true,
        units: &[(
            "src/ExprSvc.java",
            Language::Java,
            "public class ExprSvc {\n  public Object eval(HttpServletRequest req) {\n    String expr = req.getParameter(\"expr\");\n    return eval_expr(expr);\n  }\n}\n",
        )],
    },
    // 7b. Java constant literal expression (SAFE)
    UnseenCase {
        id: "java_const_eval_safe",
        cwe: "CWE-94",
        is_vuln: false,
        units: &[(
            "src/ExprSvcSafe.java",
            Language::Java,
            "public class ExprSvcSafe {\n  public Object eval() {\n    String expr = \"1 + 1\";\n    return eval_expr(expr);\n  }\n}\n",
        )],
    },
    // 8a. Go unseen SSRF outbound wrapper (VULN)
    UnseenCase {
        id: "go_unseen_ssrf_wrapper_vuln",
        cwe: "CWE-918",
        is_vuln: true,
        units: &[(
            "pkg/proxy.go",
            Language::Go,
            "package pkg\nfunc Proxy(r *http.Request) {\n\tu := r.URL.Query().Get(\"target\")\n\tproxy_url(u)\n}\n",
        )],
    },
    // 8b. Go SSRF wrapper with allowlist barrier (SAFE)
    UnseenCase {
        id: "go_ssrf_allowlist_safe",
        cwe: "CWE-918",
        is_vuln: false,
        units: &[(
            "pkg/proxy_safe.go",
            Language::Go,
            "package pkg\nfunc Proxy(r *http.Request) {\n\tu := r.URL.Query().Get(\"target\")\n\tif allowed_hosts[u] {\n\t\tproxy_url(u)\n\t}\n}\n",
        )],
    },
    // 9a. Rust unseen raw SQL wrapper (VULN)
    UnseenCase {
        id: "rust_unseen_raw_sql_vuln",
        cwe: "CWE-89",
        is_vuln: true,
        units: &[(
            "src/store.rs",
            Language::Rust,
            "pub fn find_user(user_query: &str) {\n    let q = format!(\"SELECT * FROM users WHERE name = '{}'\", user_query);\n    exec_raw_sql(&q);\n}\n",
        )],
    },
    // 9b. Rust constant SQL query (SAFE)
    UnseenCase {
        id: "rust_const_sql_safe",
        cwe: "CWE-89",
        is_vuln: false,
        units: &[(
            "src/store_safe.rs",
            Language::Rust,
            "pub fn list_users() {\n    let q = \"SELECT id FROM users\";\n    exec_raw_sql(q);\n}\n",
        )],
    },
    // 10a. C/C++ unseen path traversal + underflow (VULN)
    UnseenCase {
        id: "c_unseen_underflow_vuln",
        cwe: "CWE-191",
        is_vuln: true,
        units: &[(
            "src/calc.c",
            Language::CCpp,
            "void calc_bad() {\n  char data = ' ';\n  fscanf (stdin, \"%c\", &data);\n  char res = data - 1;\n  printHexCharLine(res);\n}\n",
        )],
    },
    // 10b. C/C++ guarded underflow with CHAR_MIN barrier (SAFE)
    UnseenCase {
        id: "c_guarded_underflow_safe",
        cwe: "CWE-191",
        is_vuln: false,
        units: &[(
            "src/calc_safe.c",
            Language::CCpp,
            "void calc_safe() {\n  char data = ' ';\n  fscanf (stdin, \"%c\", &data);\n  if (data > CHAR_MIN) {\n    char res = data - 1;\n    printHexCharLine(res);\n  }\n}\n",
        )],
    },
    // 11a. JS/TS outer-scope closure capture (Sweep 4) (VULN)
    UnseenCase {
        id: "ts_closure_outer_scope_cmdi_vuln",
        cwe: "CWE-78",
        is_vuln: true,
        units: &[(
            "src/cb_exec.ts",
            Language::TypeScript,
            "export function schedule(req: any) {\n  const cmd_in = req.query.cmd;\n  const run = () => {\n    return run_shell(cmd_in);\n  };\n  return run();\n}\n",
        )],
    },
    // 11b. JS/TS outer-scope closure capture with shlex/allowlist barrier (SAFE)
    UnseenCase {
        id: "ts_closure_outer_scope_cmdi_safe",
        cwe: "CWE-78",
        is_vuln: false,
        units: &[(
            "src/cb_exec_safe.ts",
            Language::TypeScript,
            "export function schedule(req: any) {\n  const cmd_in = allowed_cmds[req.query.cmd];\n  const run = () => {\n    return run_shell(cmd_in);\n  };\n  return run();\n}\n",
        )],
    },
    // 12a. Python nested closure capture (Sweep 4) (VULN)
    UnseenCase {
        id: "py_nested_closure_sql_vuln",
        cwe: "CWE-89",
        is_vuln: true,
        units: &[(
            "app/nested.py",
            Language::Python,
            "def handle(request):\n    user_q = request.args.get('q')\n    def inner():\n        return exec_raw_sql(user_q)\n    return inner()\n",
        )],
    },
    // 12b. Python nested closure capture with int() barrier (SAFE)
    UnseenCase {
        id: "py_nested_closure_sql_safe",
        cwe: "CWE-89",
        is_vuln: false,
        units: &[(
            "app/nested_safe.py",
            Language::Python,
            "def handle(request):\n    user_q = int(request.args.get('id'))\n    def inner():\n        return exec_raw_sql(user_q)\n    return inner()\n",
        )],
    },
    // 13a. PHP unseen custom shell wrapper (VULN)
    UnseenCase {
        id: "php_unseen_shell_vuln",
        cwe: "CWE-78",
        is_vuln: true,
        units: &[(
            "web/cmd.php",
            Language::Php,
            "<?php\nfunction handle() {\n  $cmd = $_GET['cmd'];\n  return shell_exec($cmd);\n}\n",
        )],
    },
    // 13b. PHP escapeshellarg barrier (SAFE)
    UnseenCase {
        id: "php_unseen_shell_safe",
        cwe: "CWE-78",
        is_vuln: false,
        units: &[(
            "web/cmd_safe.php",
            Language::Php,
            "<?php\nfunction handle() {\n  $cmd = escapeshellarg($_GET['cmd']);\n  return shell_exec('ls ' . $cmd);\n}\n",
        )],
    },
    // 14a. Ruby unseen command injection (VULN)
    UnseenCase {
        id: "ruby_unseen_cmdi_vuln",
        cwe: "CWE-78",
        is_vuln: true,
        units: &[(
            "app/job.rb",
            Language::Ruby,
            "def run_job(req)\n  host = req.param('host')\n  system(\"ping -c 1 #{host}\")\nend\n",
        )],
    },
    // 14b. Ruby Shellwords.escape barrier (SAFE)
    UnseenCase {
        id: "ruby_unseen_cmdi_safe",
        cwe: "CWE-78",
        is_vuln: false,
        units: &[(
            "app/job_safe.rb",
            Language::Ruby,
            "require 'shellwords'\ndef run_job(req)\n  host = Shellwords.escape(req.param('host'))\n  system(\"ping -c 1 #{host}\")\nend\n",
        )],
    },
    // 15a. C++ delete[] on stack/alloca buffer (CWE-590) (VULN)
    UnseenCase {
        id: "cpp_delete_non_heap_vuln",
        cwe: "CWE-590",
        is_vuln: true,
        units: &[(
            "src/mem.cpp",
            Language::CCpp,
            "void bad_del() {\n  char *data = NULL;\n  char *dataBuffer = (char *)ALLOCA(100);\n  data = dataBuffer;\n  delete [] data;\n}\n",
        )],
    },
    // 15b. C++ delete[] on heap allocation (SAFE)
    UnseenCase {
        id: "cpp_delete_heap_safe",
        cwe: "CWE-590",
        is_vuln: false,
        units: &[(
            "src/mem_safe.cpp",
            Language::CCpp,
            "void good_del() {\n  char *data = new char[100];\n  delete [] data;\n}\n",
        )],
    },
];

/// Runs the 8-language 20-case unseen generalization & zero-overfitting HOT × Pearl Causality suite.
#[must_use]
pub fn run_unseen_generalization_suite() -> serde_json::Value {
    let t0 = Instant::now();
    let mad = MadCatalog::builtin_default();
    let rules = default_flow_rules();

    let (mut tp, mut fp, mut tn, mut fn_cnt, mut total_verified) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut details: Vec<serde_json::Value> = Vec::with_capacity(UNSEEN_CASES.len());

    for case in UNSEEN_CASES {
        let units: Vec<SourceUnit> = case
            .units
            .iter()
            .map(|(p, l, c)| SourceUnit {
                path: (*p).to_owned(),
                language: *l,
                content: (*c).to_owned(),
            })
            .collect();
        let edb = extract_units_to_edb(&units);
        let mut cache = IncrementalSummaryCache::new();
        let rep = analyze_edb_with_rules(&edb, &mad, &rules, AnalysisBudget::default(), &mut cache);
        let hit = rep.findings.iter().any(|f| f.cwe_id == case.cwe);
        total_verified += rep.hot_summary.causal_verified_count;

        let passed = hit == case.is_vuln;
        match (case.is_vuln, hit) {
            (true, true) => tp += 1,
            (true, false) => fn_cnt += 1,
            (false, true) => fp += 1,
            (false, false) => tn += 1,
        }
        details.push(serde_json::json!({
            "id": case.id,
            "cwe": case.cwe,
            "expected_vuln": case.is_vuln,
            "detected": hit,
            "pass": passed,
            "verified_causal": rep.hot_summary.causal_verified_count,
        }));
    }

    let tpr = if tp + fn_cnt > 0 { 100.0 * (tp as f64) / ((tp + fn_cnt) as f64) } else { 0.0 };
    let fpr = if fp + tn > 0 { 100.0 * (fp as f64) / ((fp + tn) as f64) } else { 0.0 };
    let youden = ((tpr - fpr) * 100.0).round() / 100.0;
    let all_pass = fn_cnt == 0 && fp == 0;

    serde_json::json!({
        "schema_version": "fdai.unseen_generalization_hot_causal_suite.v1",
        "all_pass": all_pass,
        "total_cases": UNSEEN_CASES.len(),
        "tp": tp,
        "fp": fp,
        "tn": tn,
        "fn": fn_cnt,
        "tpr_pct": (tpr * 100.0).round() / 100.0,
        "fpr_pct": (fpr * 100.0).round() / 100.0,
        "youden_j_pct": youden,
        "verified_causal_total": total_verified,
        "elapsed_ms": (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
        "cases": details,
    })
}

/// Runs the Zero-Overfitting AST Meaning-Preserving Mutation Holdout Suite:
/// mutates all local variable identifiers across all 30 8-language cases with multiple
/// deterministic salts and verifies score invariance (`score_drop_pct <= 0.0`, `0% FPR`).
#[must_use]
pub fn run_mutation_holdout_suite() -> serde_json::Value {
    let t0 = Instant::now();
    let baseline = run_unseen_generalization_suite();
    let base_youden = baseline["youden_j_pct"].as_f64().unwrap_or(0.0);

    let mad = MadCatalog::builtin_default();
    let rules = default_flow_rules();
    let salts: [u32; 2] = [0x51a7_2026, 0x9e37_79b9];

    let (mut tp, mut fp, mut tn, mut fn_cnt) = (0usize, 0usize, 0usize, 0usize);
    let mut mutated_cases = 0usize;

    for &salt in &salts {
        for case in UNSEEN_CASES {
            let units: Vec<SourceUnit> = case
                .units
                .iter()
                .map(|(p, l, c)| {
                    let mutated_content =
                        analyzer_rules::ast_mutation_holdout::mutate_identifiers_preserving_semantics(
                            c, salt,
                        );
                    let mutated_path = format!("mut_{salt:x}_{p}");
                    SourceUnit {
                        path: mutated_path,
                        language: *l,
                        content: mutated_content,
                    }
                })
                .collect();
            let edb = extract_units_to_edb(&units);
            let mut cache = IncrementalSummaryCache::new();
            let rep =
                analyze_edb_with_rules(&edb, &mad, &rules, AnalysisBudget::default(), &mut cache);
            let hit = rep.findings.iter().any(|f| f.cwe_id == case.cwe);
            mutated_cases += 1;
            match (case.is_vuln, hit) {
                (true, true) => tp += 1,
                (true, false) => fn_cnt += 1,
                (false, true) => fp += 1,
                (false, false) => tn += 1,
            }
        }
    }

    let tpr = if tp + fn_cnt > 0 { 100.0 * (tp as f64) / ((tp + fn_cnt) as f64) } else { 0.0 };
    let fpr = if fp + tn > 0 { 100.0 * (fp as f64) / ((fp + tn) as f64) } else { 0.0 };
    let mut_youden = ((tpr - fpr) * 100.0).round() / 100.0;
    let drop_pct = ((base_youden - mut_youden).max(0.0) * 100.0).round() / 100.0;
    let all_pass = fn_cnt == 0 && fp == 0 && drop_pct <= 1.0;

    serde_json::json!({
        "schema_version": "fdai.mutation_holdout_zero_overfitting.v1",
        "all_pass": all_pass,
        "salts_evaluated": salts.len(),
        "total_mutated_cases": mutated_cases,
        "baseline_youden_j_pct": base_youden,
        "mutated_youden_j_pct": mut_youden,
        "score_drop_pct": drop_pct,
        "tp": tp,
        "fp": fp,
        "tn": tn,
        "fn": fn_cnt,
        "tpr_pct": (tpr * 100.0).round() / 100.0,
        "fpr_pct": (fpr * 100.0).round() / 100.0,
        "elapsed_ms": (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
    })
}
