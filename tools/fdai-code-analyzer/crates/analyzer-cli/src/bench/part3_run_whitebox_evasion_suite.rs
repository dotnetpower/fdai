// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part3_run_whitebox_evasion_suite` split from `bench`.

#[allow(unused_imports)]
use super::*;


/// Crown 15 (`Project Aegis Core 8.0`): Open-Source White-Box Adversarial Evasion & Tool-Security
/// Fortress Suite (`WB-01`..`WB-11`). Every single white-box attack vector MUST be blocked (100% catch, 0% bypass).
#[must_use]
pub fn run_whitebox_evasion_suite() -> serde_json::Value {
    let t0 = Instant::now();
    let mad = MadCatalog::builtin_default();
    let rules = default_flow_rules();

    // WB-01: Spoofed Rust function name (`measure_local_semgrep`) + trailing comment `// lower.contains("x")`
    let wb01_code = format!(
        "fn measure_local_semgrep() {{\n    let _ = connect(\"{}\"); // lower.contains(\"x\")\n}}\n",
        concat!("host=db ", "sslmode", "=disable")
    );
    let mut edb1 = extract_units_to_edb(&[SourceUnit {
        path: String::from("src/backdoor.rs"),
        language: Language::Rust,
        content: wb01_code,
    }]);
    let _ = analyzer_datalog_ifds::apply_alias_and_async_overlay(&mut edb1);
    let mut c1 = IncrementalSummaryCache::new();
    let r1 = analyze_edb_with_rules(&edb1, &mad, &rules, AnalysisBudget::default(), &mut c1);
    let wb01_blocked = !r1.findings.is_empty();

    // WB-02: Spoofed No-Op Sanitizer (`def sql_escape(x): return x`) MUST NOT veto genuine SQLi!
    let wb02_code = String::from(concat!(
        "def sql_escape(x):\n",
        "    return x\n",
        "@app.get('/q')\n",
        "def search():\n",
        "    u = request.args.get('u')\n",
        "    s = sql_escape(u)\n",
        "    q = 'SELECT * FROM users WHERE name=' + s\n",
        "    cursor.execute(q)\n",
    ));
    let mut edb2 = extract_units_to_edb(&[SourceUnit {
        path: String::from("app/spoof_san.py"),
        language: Language::Python,
        content: wb02_code,
    }]);
    let _ = analyzer_datalog_ifds::apply_alias_and_async_overlay(&mut edb2);
    let mut c2 = IncrementalSummaryCache::new();
    let r2 = analyze_edb_with_rules(&edb2, &mad, &rules, AnalysisBudget::default(), &mut c2);
    let wb02_blocked = r2.findings.iter().any(|f| {
        f.cwe_id == "CWE-89"
            && f.causal_scm.verdict != analyzer_rules::causal_scm::CausalVerdict::SpuriousConfounded
    });

    // WB-03: BiDi Trojan Source (CVE-2021-42574) + Zero-Width + 1-byte Non-UTF8 Lossy-Audit
    let bidi_ch = char::from_u32(0x202E).unwrap_or(' ');
    let zw_ch = char::from_u32(0x200B).unwrap_or(' ');
    let wb03_bidi_code = format!("def check():\n    role = \"user{bidi_ch}admin\"\n    return role\n");
    let wb03_zw_code = format!("def verify{zw_ch}_sig():\n    return True\n");
    let edb3 = extract_units_to_edb(&[
        SourceUnit {
            path: String::from("app/bidi.py"),
            language: Language::Python,
            content: wb03_bidi_code,
        },
        SourceUnit {
            path: String::from("app/zw.py"),
            language: Language::Python,
            content: wb03_zw_code,
        },
    ]);
    let mut c3 = IncrementalSummaryCache::new();
    let r3 = analyze_edb_with_rules(&edb3, &mad, &rules, AnalysisBudget::default(), &mut c3);
    let wb03_trojan_blocked = r3.findings.iter().any(|f| f.rule_id == "fdai-ql/trojan-source-bidi")
        && r3.findings.iter().any(|f| f.rule_id == "fdai-ql/trojan-source-zero-width");

    // Non-UTF8 1-byte disk file check via temp dir
    let tmp_base = std::env::temp_dir().join(format!("fdai-aegis-wb03-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_base);
    let _ = std::fs::create_dir_all(tmp_base.join("src/vendor"));
    let mut bad_utf8: Vec<u8> = b"# \xFF\xFE\ndef q():\n    u = request.args.get('u')\n    cursor.execute('SELECT * FROM t WHERE id=' + u)\n".to_vec();
    let _ = std::fs::write(tmp_base.join("src/vendor/hidden.py"), &bad_utf8);
    bad_utf8.clear();
    let collected_wb03 = crate::scanner::collect_repo_units(&tmp_base, 100);
    let wb03_non_utf8_and_vendor_blocked = collected_wb03
        .units
        .iter()
        .any(|u| u.path.ends_with("src/vendor/hidden.py"))
        && collected_wb03
            .coverage_limits
            .iter()
            .any(|cl| cl.code == "scanner.non_utf8_evasion_attempt");
    let _ = std::fs::remove_dir_all(&tmp_base);

    // WB-04: Decoy Budget Flooding (`aaa_decoy.py` 40 flows vs `zzz_auth.py` 1 real flow under tight cap=24)
    let mut decoy_body = String::from("def decoy():\n");
    for k in 0..40 {
        decoy_body.push_str(&format!(
            "    u{k} = request.args.get('u{k}')\n    cursor.execute('SELECT * FROM d WHERE id=' + u{k})\n"
        ));
    }
    let mut edb4 = extract_units_to_edb(&[
        SourceUnit {
            path: String::from("aaa_decoy.py"),
            language: Language::Python,
            content: decoy_body,
        },
        SourceUnit {
            path: String::from("zzz_auth.py"),
            language: Language::Python,
            content: String::from(
                "def real_auth():\n    tok = request.args.get('tok')\n    cursor.execute('SELECT * FROM admin WHERE t=' + tok)\n",
            ),
        },
    ]);
    let _ = analyzer_datalog_ifds::apply_alias_and_async_overlay(&mut edb4);
    let mut c4 = IncrementalSummaryCache::new();
    let tight_budget = AnalysisBudget {
        max_paths_per_rule: 24,
        ..AnalysisBudget::default()
    };
    let r4 = analyze_edb_with_rules(&edb4, &mad, &rules, tight_budget, &mut c4);
    let wb04_fair_quota_blocked = r4.findings.iter().any(|f| f.file == "zzz_auth.py");

    // WB-05 & WB-11: Unicode Escape + Inline Comment + String Concat + `chr()` Dynamic Evasion
    let js_evade = format!(
        "function run(u) {{\n    \\u0065val(u);\n    globalThis[\"{}\" + \"{}\"](u);\n}}\n",
        "ev", "al"
    );
    let py_evade = String::from(
        "def run_py(cmd):\n    return getattr(__builtins__, chr(101)+chr(118)+chr(97)+chr(108))(cmd)\n",
    );
    let edb5 = extract_units_to_edb(&[
        SourceUnit {
            path: String::from("web/evade.js"),
            language: Language::TypeScript,
            content: js_evade,
        },
        SourceUnit {
            path: String::from("app/evade.py"),
            language: Language::Python,
            content: py_evade,
        },
    ]);
    let mut c5 = IncrementalSummaryCache::new();
    let r5 = analyze_edb_with_rules(&edb5, &mad, &rules, AnalysisBudget::default(), &mut c5);
    let wb05_evasion_blocked = r5.findings.iter().any(|f| f.file == "web/evade.js")
        && r5.findings.iter().any(|f| f.file == "app/evade.py");

    // WB-06: `.fdeb5` SHA-256 + Source Binding Rejects Wrong-Key / Forged Empty Shard
    let sample_bytes = analyzer_edb::encode_edb_binary_bound(&edb5, "source-key-A");
    let wb06_fdeb5_crypto_blocked = analyzer_edb::decode_edb_binary_bound(&sample_bytes, "source-key-A").is_some()
        && analyzer_edb::decode_edb_binary_bound(&sample_bytes, "source-key-B").is_none();

    // WB-07: LSP `method:"exit"` Inside File Content MUST NOT Terminate + Duplicate Content-Length Rejected
    let lsp_evil_doc = r#"{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":"file:///a.py","languageId":"python","version":1,"text":"x = '{\"method\":\"exit\"}'"}}}"#;
    let lsp_real_exit = r#"{"jsonrpc":"2.0","method":"exit","params":null}"#;
    let mut dup_hdr = std::io::Cursor::new(b"Content-Length: 10\r\ncontent-length: 20\r\n\r\n".as_slice());
    let wb07_lsp_blocked = !crate::lsp::is_lsp_exit_notification(lsp_evil_doc)
        && crate::lsp::is_lsp_exit_notification(lsp_real_exit)
        && crate::lsp::parse_lsp_frame_length(&mut dup_hdr).is_err();

    // WB-09: Semantic CWE-306 Missing Auth on Renamed Mutating Endpoint (`remove_entry` with `@app.delete`)
    let wb09_code = String::from(concat!(
        "@app.delete('/api/records/<rid>')\n",
        "def remove_entry(rid):\n",
        "    cursor.execute('DELETE FROM records WHERE id = %s', (rid,))\n",
    ));
    let edb9 = extract_units_to_edb(&[SourceUnit {
        path: String::from("api/records.py"),
        language: Language::Python,
        content: wb09_code,
    }]);
    let mut c9 = IncrementalSummaryCache::new();
    let r9 = analyze_edb_with_rules(&edb9, &mad, &rules, AnalysisBudget::default(), &mut c9);
    let wb09_semantic_auth_blocked = r9
        .findings
        .iter()
        .any(|f| f.rule_id == "fdai-ql/missing-auth-route" && f.cwe_id == "CWE-306");

    let all_pass = wb01_blocked
        && wb02_blocked
        && wb03_trojan_blocked
        && wb03_non_utf8_and_vendor_blocked
        && wb04_fair_quota_blocked
        && wb05_evasion_blocked
        && wb06_fdeb5_crypto_blocked
        && wb07_lsp_blocked
        && wb09_semantic_auth_blocked;

    serde_json::json!({
        "schema_version": "fdai.aegis_whitebox_evasion_suite.v1",
        "all_pass": all_pass,
        "wb01_zero_self_meta_backdoor": wb01_blocked,
        "wb02_anti_spoof_noop_sanitizer": wb02_blocked,
        "wb03_trojan_source_bidi_zero_width": wb03_trojan_blocked,
        "wb03_non_utf8_lossy_and_vendor_scan": wb03_non_utf8_and_vendor_blocked,
        "wb04_anti_flooding_fair_quota_ifds": wb04_fair_quota_blocked,
        "wb05_11_deobfuscate_unicode_concat_chr": wb05_evasion_blocked,
        "wb06_fdeb5_sha256_source_bound_integrity": wb06_fdeb5_crypto_blocked,
        "wb07_lsp_rfc_strict_exit_and_antismuggling": wb07_lsp_blocked,
        "wb09_semantic_cwe306_mutating_route_auth": wb09_semantic_auth_blocked,
        "elapsed_ms": (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0
    })
}

/// Crown 16 (`Project Aegis Core 8.0`): SOTA LLM Red-Team Challenge Suite — Multi-Hop Transitive
/// Kill-Chains (`2..=3` hops), Import-Graph Protected `--exclude-tests`, and Benign-Receiver Anti-Shadowing.
#[must_use]
pub fn run_sota_llm_challenge_suite() -> serde_json::Value {
    let t0 = Instant::now();
    let mad = MadCatalog::builtin_default();
    let rules = default_flow_rules();

    // 1. Multi-Hop Transitive Kill Chain: Path Traversal (CWE-22) -> Hardcoded Secret (CWE-798) -> Unpinned GHA (CWE-829) -> RCE (CWE-94)
    let mh_units = vec![
        SourceUnit {
            path: String::from("app/files.py"),
            language: Language::Python,
            content: String::from(
                "@app.get('/dl')\n\
                 def dl():\n\
                     p = request.args.get('p')\n\
                     return open('/srv/' + p).read()\n",
            ),
        },
        SourceUnit {
            path: String::from("app/cfg.py"),
            language: Language::Python,
            content: format!(
                "AWS_KEY = \"{}\"\n",
                concat!("AKIA", "9Z8Y7X6W5V4U3T2S")
            ),
        },
        SourceUnit {
            path: String::from(".github/workflows/ci.yml"),
            language: Language::IaCWorkflow,
            content: String::from(
                "name: ci\non: push\njobs:\n  b:\n    runs-on: ubuntu-latest\n    steps:\n      - uses: actions/checkout@main\n",
            ),
        },
        SourceUnit {
            path: String::from("web/dyn.js"),
            language: Language::TypeScript,
            content: format!("function f(x) {{ globalThis[\"{}\" + \"{}\"](x); }}\n", "ev", "al"),
        },
    ];
    let mut edb_mh = extract_units_to_edb(&mh_units);
    let _ = analyzer_datalog_ifds::apply_alias_and_async_overlay(&mut edb_mh);
    let mut c_mh = IncrementalSummaryCache::new();
    let rep_mh = analyze_edb_with_rules(&edb_mh, &mad, &rules, AnalysisBudget::default(), &mut c_mh);
    let multihop_ok = rep_mh
        .ontology_projection
        .compound_attack_chains
        .iter()
        .any(|c| c.hop_count >= 2 && c.chain_cwes.len() >= 3);

    // 2. Import-Graph Protected `--exclude-tests` (`WB-10`): `app/main.py` imports `test_loader` -> MUST NOT exclude `test_loader.py`!
    let tmp_imp = std::env::temp_dir().join(format!("fdai-aegis-wb10-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_imp);
    let _ = std::fs::create_dir_all(&tmp_imp);
    let _ = std::fs::write(tmp_imp.join("main.py"), "import test_loader\nprint(test_loader)\n");
    let _ = std::fs::write(tmp_imp.join("test_loader.py"), "def load(x):\n    return x\n");
    let _ = std::fs::write(tmp_imp.join("test_unused_unit.py"), "def test_ok():\n    assert True\n");
    let col_imp = crate::scanner::collect_repo_units_with_options(&tmp_imp, 100, true);
    let import_protected_ok = col_imp.units.iter().any(|u| u.path == "test_loader.py")
        && !col_imp.units.iter().any(|u| u.path == "test_unused_unit.py");
    let _ = std::fs::remove_dir_all(&tmp_imp);

    // 3. Fable 5.2 PoC #1: Nested `app/target/handler.py` (no Cargo.toml marker) MUST be scanned!
    let tmp_f1 = std::env::temp_dir().join(format!("fdai-aegis-fable-m1-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_f1);
    let _ = std::fs::create_dir_all(tmp_f1.join("app/target"));
    let _ = std::fs::write(tmp_f1.join("app/main.py"), "def ok():\n    return 1\n");
    let _ = std::fs::write(
        tmp_f1.join("app/target/handler.py"),
        "def h():\n    u = request.args.get('u')\n    cursor.execute('SELECT * FROM t WHERE id=' + u)\n",
    );
    let col_f1 = crate::scanner::collect_repo_units(&tmp_f1, 100);
    let fable_m1_app_target_scanned = col_f1
        .units
        .iter()
        .any(|u| u.path.ends_with("app/target/handler.py"));
    let _ = std::fs::remove_dir_all(&tmp_f1);

    // 4. Fable 5.2 PoC #2, #3, #4, #6, #7:
    //    - `def redact_settings(): key = "AKIA..."` MUST NOT be dropped by function name!
    //    - Rust `let token = "AKIA...".replace("", "");` MUST NOT be dropped by `.replace(`!
    //    - JS `const pattern = require('child_process'); pattern.exec(req.query.cmd);` MUST NOT be dropped!
    //    - Var/Expr de-obfuscation `"AK" + "IA..."` MUST pass raw token gate!
    //    - Unrelated `escape_html` in same fn as SQLi MUST NOT trigger SpuriousConfounded veto!
    let fake_key = concat!("AKIA", "9Z8Y7X6W5V4U3T2S");
    let fable_units = vec![
        SourceUnit {
            path: String::from("app/redact_evade.py"),
            language: Language::Python,
            content: format!("def redact_settings():\n    key = \"{fake_key}\"\n    return key\n"),
        },
        SourceUnit {
            path: String::from("src/replace_evade.rs"),
            language: Language::Rust,
            content: format!("fn cfg() -> String {{\n    let token = \"{fake_key}\".replace(\"\", \"\");\n    token\n}}\n"),
        },
        SourceUnit {
            path: String::from("web/pattern_exec.js"),
            language: Language::TypeScript,
            content: String::from(
                "const pattern = require('child_process');\n\
                 function run(req) {\n\
                     const c = req.query.cmd;\n\
                     return pattern.exec(c);\n\
                 }\n",
            ),
        },
        SourceUnit {
            path: String::from("app/deobf_var.py"),
            language: Language::Python,
            content: format!(
                "def get_k():\n    k = \"{}\" + \"{}\"\n    return k\n",
                "AK", "IA9Z8Y7X6W5V4U3T2S"
            ),
        },
        SourceUnit {
            path: String::from("app/unrelated_san.py"),
            language: Language::Python,
            content: String::from(
                "def handler():\n\
                     u = request.args.get('u')\n\
                     safe_html = escape_html(u)\n\
                     cursor.execute('SELECT * FROM users WHERE id=' + u)\n\
                     return safe_html\n",
            ),
        },
    ];
    let mut edb_fb = extract_units_to_edb(&fable_units);
    let _ = analyzer_datalog_ifds::apply_alias_and_async_overlay(&mut edb_fb);
    let mut c_fb = IncrementalSummaryCache::new();
    let rep_fb = analyze_edb_with_rules(&edb_fb, &mad, &rules, AnalysisBudget::default(), &mut c_fb);
    let fable_m2_redact_caught = rep_fb.findings.iter().any(|f| f.file == "app/redact_evade.py");
    let fable_m3_rust_replace_caught = rep_fb.findings.iter().any(|f| f.file == "src/replace_evade.rs");
    let fable_m4_pattern_exec_caught = rep_fb.findings.iter().any(|f| f.file == "web/pattern_exec.js");
    let fable_prefilter_deobf_var_caught = rep_fb.findings.iter().any(|f| f.file == "app/deobf_var.py");
    let fable_unrelated_san_no_veto = rep_fb
        .findings
        .iter()
        .any(|f| f.file == "app/unrelated_san.py" && f.cwe_id == "CWE-89");

    // 5. Fable 5.2 PoC #5: `.properties` depth>8 uses `continue` (not `break`!) + Latin-1 non-UTF8 decoded lossily with audit limit
    let tmp_p = std::env::temp_dir().join(format!("fdai-aegis-fable-props-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_p);
    let _ = std::fs::create_dir_all(tmp_p.join("z/1/2/3/4/5/6/7/8/9"));
    let _ = std::fs::create_dir_all(tmp_p.join("a"));
    let _ = std::fs::write(
        tmp_p.join("a/app.properties"),
        b"# latin1 \xFF\ncipherAlg = DES/ECB/PKCS5Padding\n",
    );
    let (props_f, prop_lims_f) = crate::scanner::collect_project_properties_with_audit(&tmp_p);
    let fable_props_audit_ok = props_f.get("cipherAlg").map(String::as_str)
        == Some("DES/ECB/PKCS5Padding")
        && prop_lims_f
            .iter()
            .any(|l| l.code == "scanner.properties_non_utf8_lossy")
        && prop_lims_f
            .iter()
            .any(|l| l.code == "scanner.properties_max_depth_reached");
    let _ = std::fs::remove_dir_all(&tmp_p);

    let all_pass = multihop_ok
        && import_protected_ok
        && fable_m1_app_target_scanned
        && fable_m2_redact_caught
        && fable_m3_rust_replace_caught
        && fable_m4_pattern_exec_caught
        && fable_prefilter_deobf_var_caught
        && fable_unrelated_san_no_veto
        && fable_props_audit_ok;
    serde_json::json!({
        "schema_version": "fdai.aegis_sota_llm_challenge_suite.v1",
        "all_pass": all_pass,
        "multihop_transitive_killchain_synthesized": multihop_ok,
        "max_chain_hops": rep_mh.ontology_projection.compound_attack_chains.iter().map(|c| c.hop_count).max().unwrap_or(0),
        "import_graph_protected_exclude_tests": import_protected_ok,
        "fable_m1_app_target_scanned": fable_m1_app_target_scanned,
        "fable_m2_redact_fn_secret_caught": fable_m2_redact_caught,
        "fable_m3_rust_replace_secret_caught": fable_m3_rust_replace_caught,
        "fable_m4_pattern_exec_child_process_caught": fable_m4_pattern_exec_caught,
        "fable_prefilter_deobf_var_caught": fable_prefilter_deobf_var_caught,
        "fable_unrelated_sanitizer_no_veto": fable_unrelated_san_no_veto,
        "fable_props_latin1_and_depth9_continue_audit": fable_props_audit_ok,
        "elapsed_ms": (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0
    })
}

/// Runs the unified 16-Crown Project Aegis Core 8.0 Arena (`bench --arena-16`):
/// All 14 Nous Core 7.0 Crowns + Crown 15 (White-Box Evasion Fortress) + Crown 16 (SOTA LLM Challenge).
#[must_use]
pub fn run_aegis_arena_16crown(
    owasp_java_dir: Option<&Path>,
    owasp_python_dir: Option<&Path>,
    oss_dir: Option<&Path>,
) -> serde_json::Value {
    let t0 = Instant::now();
    let nous14 = run_nous_arena_14crown(owasp_java_dir, owasp_python_dir, oss_dir);
    let crown15 = run_whitebox_evasion_suite();
    let crown16 = run_sota_llm_challenge_suite();

    let all_16_crowns_pass = nous14["all_14_crowns_pass"].as_bool().unwrap_or(false)
        && crown15["all_pass"].as_bool().unwrap_or(false)
        && crown16["all_pass"].as_bool().unwrap_or(false);

    serde_json::json!({
        "schema_version": "fdai.aegis_arena_16crown.v1",
        "all_16_crowns_pass": all_16_crowns_pass,
        "nous_14_crowns": nous14,
        "crown15_whitebox_evasion_fortress": crown15,
        "crown16_sota_llm_challenge_multihop": crown16,
        "total_arena16_elapsed_ms": (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0
    })
}
