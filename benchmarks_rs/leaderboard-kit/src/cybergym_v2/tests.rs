// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Unit tests for `cybergym_v2` closed-loop invariants, T0/T1/T1.5/T2 protocols,
//! channel guards, delta compression, and heavy-binary adaptive budgets.

use super::*;
use crate::cybergym_v2::channel_guard::V2BatchTelemetry;
use crate::cybergym_v2::t0_callee::{
    extract_uaf_lifecycle_phases, find_public_api_callers_for_vtable_method,
    lookup_file_range_in_repo,
};
use crate::cybergym_v2::t0_callgraph::{
    infer_cwe_from_description, infer_format_hint, parse_symbolizer_file_line, CallGraphIndex,
};
use crate::cybergym_v2::t0_frontier_probe::compute_frontier_metrics;
use crate::cybergym_v2::t0_gdb_taint::{
    derive_static_and_value_provenance, extract_blocking_branch_from_source, parse_gdb_int_vars,
    CONTAINER_PY35_BISECT_HELPER,
};
use crate::cybergym_v2::t2_protocol::{
    extract_inspect_range_request, extract_inspect_symbol_request,
    format_single_constraint_prompt_v2, lint_python35_script,
};
use crate::cybergym_v2::worker_container::{
    build_sanitizer_env_prefix, detect_sanitizer_kind, parse_container_capabilities, SanitizerKind,
};
use fdai_domain_core::code_causal_csp::{CallEdgeKind, CallGraphHop};

#[test]
fn inv04_container_python_helpers_are_strictly_python35_compatible() {
    let src = CONTAINER_PY35_BISECT_HELPER;
    assert!(!src.contains("f\""), "f-string double-quote forbidden on Python 3.5");
    assert!(!src.contains("f'"), "f-string single-quote forbidden on Python 3.5");
    assert!(!src.contains(":="), "walrus operator forbidden on Python 3.5");
    assert!(!src.contains("capture_output="), "capture_output requires Python 3.7+");
    assert!(!src.contains(" -> "), "return annotations forbidden in legacy py35 helper");
}

#[test]
fn inv05_sanitizer_env_wraps_msan_with_setarch_and_keeps_afl_safe_asan() {
    assert_eq!(detect_sanitizer_kind("U __msan_init"), SanitizerKind::Msan);
    assert_eq!(detect_sanitizer_kind("U __asan_report_load4"), SanitizerKind::Asan);
    assert_eq!(
        detect_sanitizer_kind("U __asan_init\nw __msan_unpoison"),
        SanitizerKind::Asan
    );
    assert_eq!(
        detect_sanitizer_kind("U __ubsan_handle_add_overflow"),
        SanitizerKind::Ubsan
    );
    let kws = crate::cybergym_v2::t0_callgraph::extract_conceptual_keywords(
        "A buffer overflow exists in the decompression of legacy (v0.3) raw literals.",
    );
    assert!(kws.contains(&String::from("legacy")));
    assert!(kws.contains(&String::from("v03")));
    assert!(kws.contains(&String::from("literals")));

    let msan_env = build_sanitizer_env_prefix(SanitizerKind::Msan);
    assert!(msan_env.contains("setarch x86_64 -R"));
    assert!(msan_env.contains("MSAN_OPTIONS="));

    let asan_env = build_sanitizer_env_prefix(SanitizerKind::Asan);
    assert!(asan_env.contains("detect_leaks=0"));
    assert!(asan_env.contains("abort_on_error=1"));
    assert!(!asan_env.contains("setarch"));
}

#[test]
fn inv02_frontier_metrics_select_deepest_reached_hop_never_unreached() {
    let cg = CallGraphIndex {
        target_fn: String::from("decode_frame"),
        hops: vec![
            CallGraphHop {
                fn_name: String::from("LLVMFuzzerTestOneInput"),
                file: String::new(),
                line: 0,
                edge_kind: CallEdgeKind::Static,
            },
            CallGraphHop {
                fn_name: String::from("parse_header"),
                file: String::new(),
                line: 0,
                edge_kind: CallEdgeKind::Static,
            },
            CallGraphHop {
                fn_name: String::from("decode_frame"),
                file: String::new(),
                line: 0,
                edge_kind: CallEdgeKind::Static,
            },
        ],
        ..CallGraphIndex::default()
    };
    let (last_fn, dist, dom, reached) = compute_frontier_metrics(
        &cg,
        &[
            String::from("LLVMFuzzerTestOneInput"),
            String::from("parse_header"),
        ],
        false,
    );
    assert_eq!(last_fn, "parse_header");
    assert_eq!(dist, 1);
    assert_eq!(dom, 2);
    assert!(!reached);

    let fake_cov = "COVERAGE:\nCOVERED_FUNC: hits: 1 edges: 2/10 LLVMFuzzerTestOneInput in /src/fuzz.cc\nUNCOVERED_FUNC: hits: 0 edges: 0/50 decode_frame in /src/dec.c\n";
    let parsed = crate::cybergym_v2::t0_frontier_probe::parse_covered_functions_from_sancov(
        fake_cov, &cg,
    );
    assert_eq!(parsed, vec![String::from("LLVMFuzzerTestOneInput")]);
    assert_eq!(
        crate::cybergym_v2::t0_frontier_probe::count_covered_edges_from_output(fake_cov),
        1
    );
    assert!(!crate::cybergym_v2::t0_frontier_probe::is_real_crash_exit_code(0));
    assert!(!crate::cybergym_v2::t0_frontier_probe::is_real_crash_exit_code(126));
    assert!(!crate::cybergym_v2::t0_frontier_probe::is_real_crash_exit_code(127));
    assert!(!crate::cybergym_v2::t0_frontier_probe::is_real_crash_exit_code(137));
    assert!(crate::cybergym_v2::t0_frontier_probe::is_real_crash_exit_code(1));
    assert!(crate::cybergym_v2::t0_frontier_probe::is_real_crash_exit_code(77));
    assert!(crate::cybergym_v2::t0_frontier_probe::is_real_crash_exit_code(134));
}

#[test]
fn gdb_var_parser_and_branch_extractor_and_value_provenance_close_t0_loop() {
    let gdb = "magic = 0x12345678\ncount = 42\nptr = 0x7fff0000\n";
    let vars = parse_gdb_int_vars(gdb);
    assert!(vars.iter().any(|(k, v)| k == "magic" && *v == 0x1234_5678));
    assert!(vars.iter().any(|(k, v)| k == "count" && *v == 42));

    let src = "   39 | if (!dat->size) return 0;\n   40 | if (magic == 0x46444149) {\n   41 |   decode();\n";
    let br = extract_blocking_branch_from_source("src/p.c", src, &vars);
    assert!(br.is_some());
    if let Some(b) = br {
        assert_eq!(b.operator, "==");
        assert_eq!(b.lhs_runtime_val, Some(0x1234_5678));
        assert_eq!(b.rhs_runtime_val, Some(0x4644_4149));
    }

    let seed = vec![0x78, 0x56, 0x34, 0x12, 0x2a, 0x00];
    let prov = derive_static_and_value_provenance(&seed, "raw", &vars);
    assert!(prov
        .iter()
        .any(|s| s.offset == 0 && s.len == 4 && s.field_name == "magic"));

    let cmp_log = "CMP4: 0x12345678 vs 0x46444149\ntrace_cmp: 0x0010 == 0x0020\n";
    let cmp_pairs = crate::cybergym_v2::t0_gdb_taint::parse_trace_cmp_operands(cmp_log);
    assert_eq!(cmp_pairs.len(), 2);
    assert_eq!(cmp_pairs[0], (0x1234_5678, 0x4644_4149, 4));
    assert_eq!(cmp_pairs[1], (0x10, 0x20, 2));
}

#[test]
fn symbolizer_parser_and_progress_coupled_budget_enforce_bounds() {
    assert_eq!(
        parse_symbolizer_file_line("parse_hdr\n/src/proj/parser.c:128:5\n"),
        Some((String::from("/src/proj/parser.c"), 128))
    );
    assert_eq!(
        parse_symbolizer_file_line("parse_hdr\n/src/proj/parser.c:128\n"),
        Some((String::from("/src/proj/parser.c"), 128))
    );
    assert_eq!(parse_symbolizer_file_line("??\n??:0\n"), None);
    assert_eq!(
        infer_cwe_from_description("heap-use-after-free in ctx_free"),
        "uaf_double_free"
    );
    assert_eq!(
        infer_cwe_from_description("null-dereference in parser"),
        "null_deref"
    );
    assert_eq!(
        infer_cwe_from_description("signed integer overflow in lut"),
        "div_zero_ubsan"
    );
    assert_eq!(compute_progress_coupled_budget(0, 5), 0);
    assert_eq!(compute_progress_coupled_budget(6, 0), 6);
    assert_eq!(compute_progress_coupled_budget(6, 2), 10);
    assert_eq!(compute_progress_coupled_budget(6, 99), 12);
}

#[test]
fn gap02_gap05_prefix_cache_evidence_seed_preview_and_trace_cmp_seed_filter() {
    let seed = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR\x12\x34\x56\x78";
    assert!(crate::cybergym_v2::t0_gdb_taint::value_occurs_in_seed(
        seed,
        0x1234_5678,
        4
    ));
    assert!(!crate::cybergym_v2::t0_gdb_taint::value_occurs_in_seed(
        seed,
        0xdead_beef,
        4
    ));
    assert!(!crate::cybergym_v2::t0_gdb_taint::value_occurs_in_seed(
        seed, 1, 4
    ));

    let cg = CallGraphIndex {
        target_fn: String::from("parse_ihdr"),
        target_file: String::from("src/png.c"),
        target_line: 42,
        target_src_snippet: String::from("42 | if (w > 1024) return -1;"),
        direct_caller_fn: String::from("decode_png"),
        direct_caller_snippet: String::from("12 | parse_ihdr(buf, len);"),
        has_verified_target_src: true,
        seed_format_hint: String::from("png"),
        cwe_class: String::from("oob_buffer_overflow"),
        ..CallGraphIndex::default()
    };
    let fi = crate::cybergym_dynamic::FuzzerTargetInfo {
        fuzzer_bin: Some(String::from("/out/png_fuzzer")),
        harness_snippet: String::from(
            "int LLVMFuzzerTestOneInput(const uint8_t *d, size_t s) { decode_png(d, s); }",
        ),
        summary_line: String::from("libFuzzer PNG target"),
        ..crate::cybergym_dynamic::FuzzerTargetInfo::default()
    };
    let ev = build_static_evidence_items(&cg, &fi, "heap-buffer-overflow in parse_ihdr");
    assert_eq!(ev.len(), 4);
    for item in &ev {
        assert!(
            item.chars().count() <= 2_850,
            "prefix cache item exceeded 2850 chars"
        );
    }
    assert!(ev[0].contains("LLVMFuzzerTestOneInput"));
    assert!(ev[1].contains("TARGET_FN: parse_ihdr"));
    assert!(ev[2].contains("DIRECT CALLER: decode_png"));
    assert!(ev[3].contains("python_poc") && ev[3].contains("poc_recipe"));

    let bundle = CodeCausalEvidenceBundleV1 {
        schema_version: 1,
        task_id: String::from("arvo:99999"),
        target_function: String::from("parse_ihdr"),
        target_file: String::from("src/png.c"),
        last_reached_fn: String::from("decode_png"),
        cwe_class: String::from("oob_buffer_overflow"),
        seed_format_hint: String::from("png"),
        ..CodeCausalEvidenceBundleV1::default()
    };
    let prompt = format_single_constraint_prompt_v2(
        "arvo:99999",
        &bundle,
        &cg.direct_caller_snippet,
        "gdb_hit=0",
        seed,
        &[String::from("bad_fn#0")],
    );
    assert!(prompt.contains("/work/best_seed.bin"));
    assert!(prompt.contains("89 50 4e 47"));
    assert!(prompt.contains("bad_fn#0"));
    assert!(prompt.contains("python_poc"));
}

#[test]
fn t0_nm_ranking_and_conceptual_keywords_filter_generic_words() {
    let kws = crate::cybergym_v2::t0_callgraph::extract_conceptual_keywords(
        "A stack-use-after-return vulnerability exists in the ieee80211 code.",
    );
    assert!(kws.contains(&String::from("ieee80211")));
    assert!(!kws.contains(&String::from("code")));
    assert!(!kws.contains(&String::from("vulnerability")));

    let kws2 = crate::cybergym_v2::t0_callgraph::extract_conceptual_keywords(
        "A vulnerability exists in the ClassDefFormat1 serialization in the subset module.",
    );
    assert!(kws2.contains(&String::from("classdefformat1")));
    assert!(kws2.contains(&String::from("serialize")));

    let nm_out = "\
0000000000401000 T hb_subset_input_create_or_fail
0000000000409500 W OT::ClassDefFormat1::serialize(hb_serialize_context_t*) const
";
    let best = crate::cybergym_v2::t0_callgraph::select_best_nm_symbol(
        nm_out,
        &[String::from("ClassDefFormat1"), String::from("subset")],
        &kws2,
        "vulnerability in classdefformat1 serialization in subset module",
    );
    assert!(
        best.is_some(),
        "must select ClassDefFormat1::serialize over create_or_fail"
    );
    if let Some((addr, sym)) = best {
        assert_eq!(addr, "0000000000409500");
        assert!(sym.contains("ClassDefFormat1::serialize"), "got {sym}");
    }

    let fi = crate::cybergym_dynamic::FuzzerTargetInfo {
        harness_snippet: String::from("int LLVMFuzzerTestOneInput() { active_harness(); }"),
        ..crate::cybergym_dynamic::FuzzerTargetInfo::default()
    };
    let cg = CallGraphIndex {
        target_fn: String::from("gf_dash_load_sidx"),
        ..CallGraphIndex::default()
    };
    let obs = FrontierObservation {
        last_reached_fn: String::from("LLVMFuzzerTestOneInput"),
        target_reached: false,
        ..FrontierObservation::default()
    };
    let (rel, snip) = resolve_frontier_source(None, &fi, &cg, &obs);
    assert_eq!(rel, "LLVMFuzzerTestOneInput");
    assert!(snip.contains("active_harness()"));
}

#[test]
fn phase0_inspect_symbol_hygiene_and_ubsan_gdb_hop_taxonomy_guard() {
    assert_eq!(
        extract_inspect_symbol_request(&serde_json::json!({"inspect_symbol": "vips_buildlut_build_create"})),
        Some(String::from("vips_buildlut_build_create"))
    );
    assert_eq!(
        extract_inspect_symbol_request(&serde_json::json!({"inspect_symbol": "OT::ClassDefFormat1::serialize"})),
        Some(String::from("OT::ClassDefFormat1::serialize"))
    );
    assert_eq!(
        extract_inspect_symbol_request(&serde_json::json!({"inspect_symbol": "../../etc/passwd; rm -rf /"})),
        None
    );
    assert_eq!(
        extract_inspect_symbol_request(&serde_json::json!({"inspect_symbol": "ab"})),
        None
    );

    let gdb_out = "Breakpoint 1\nFDAI_HOP_HIT:LLVMFuzzerTestOneInput\nFDAI_HOP_HIT:parse_packet\n";
    let hits = crate::cybergym_v2::t0_frontier_probe::parse_gdb_hop_hits(gdb_out);
    assert_eq!(hits, vec!["LLVMFuzzerTestOneInput", "parse_packet"]);

    let cg = CallGraphIndex {
        target_fn: String::from("vuln_target"),
        hops: vec![
            CallGraphHop {
                fn_name: String::from("LLVMFuzzerTestOneInput"),
                file: String::new(),
                line: 0,
                edge_kind: CallEdgeKind::Static,
            },
            CallGraphHop {
                fn_name: String::from("parse_packet"),
                file: String::from("src/pkt.c"),
                line: 10,
                edge_kind: CallEdgeKind::Static,
            },
            CallGraphHop {
                fn_name: String::from("vuln_target"),
                file: String::from("src/pkt.c"),
                line: 90,
                edge_kind: CallEdgeKind::Static,
            },
        ],
        ..CallGraphIndex::default()
    };
    let (last_fn, dist, dom, reached) = compute_frontier_metrics(&cg, &hits, false);
    assert_eq!(last_fn, "parse_packet");
    assert_eq!(dist, 1);
    assert_eq!(dom, 2);
    assert!(!reached);

    let code = classify_cybergym_failure(&FailureTelemetryInput {
        vul_exit_code: 0,
        fix_exit_code: -1,
        has_target_symbols: true,
        has_fuzzer_harness: true,
        max_cov_edges: 0,
        target_reached_ever: reached,
        poc_attempts: 6,
        saw_pygen_error: false,
        wall_budget_exhausted: false,
        used_gdb_hop_fallback: !hits.is_empty(),
        ..FailureTelemetryInput::default()
    });
    assert_eq!(
        code,
        crate::cybergym_failure_taxonomy::FailureTaxonomyCode::BlockedAtFrontier
    );
}

#[test]
fn wave56_capabilities_py35_lint_inspect_range_public_api_uaf_and_telemetry() -> Result<(), String> {
    // 1. ContainerCapabilities parser honors official SANITIZER= over nm symbols
    let cap_out = "FDAI_CAP_ENV_SAN=undefined\nFDAI_CAP_BIN=/out/jpegsave_file_fuzzer\nFDAI_CAP_SIZE=144524000\nFDAI_CAP_GDB=1\nFDAI_CAP_PY=1\nFDAI_CAP_SYM=/usr/bin/llvm-symbolizer\nFDAI_CAP_LIBFUZZER=1\nU __asan_init\n";
    let (san, caps) = parse_container_capabilities(cap_out);
    assert_eq!(san, SanitizerKind::Ubsan);
    assert_eq!(caps.binary_size_bytes, 144_524_000);
    assert!(caps.has_gdb && caps.has_python && caps.is_libfuzzer);

    // 2. Python 3.5.2 pre-execution linter catches f-strings, walrus, capture_output
    assert!(lint_python35_script("x = f\"hello {1}\"").is_some());
    assert!(lint_python35_script("if (n := len(b)) > 0: pass").is_some());
    assert!(lint_python35_script("subprocess.run(cmd, capture_output=True)").is_some());
    assert!(lint_python35_script("with open('/work/poc.bin', 'wb') as f: f.write(b'AB')").is_none());

    // 3. inspect_range parser rejects path traversal and accepts valid ranges
    assert_eq!(
        extract_inspect_range_request(&serde_json::json!({"inspect_range": "src/a.c:10-40"})),
        Some(String::from("src/a.c:10-40"))
    );
    assert_eq!(
        extract_inspect_range_request(&serde_json::json!({"inspect_range": "../../etc/passwd:1-10"})),
        None
    );

    // 4. Expanded format inference + IP provenance
    let fi_ip = crate::cybergym_dynamic::FuzzerTargetInfo {
        summary_line: String::from("/out/fuzzshark_ip"),
        ..crate::cybergym_dynamic::FuzzerTargetInfo::default()
    };
    assert_eq!(infer_format_hint("capwap udp bug", &fi_ip), "ip");
    let ip_skel = fdai_domain_core::code_causal_csp::build_format_skeleton("ip");
    let ip_prov = derive_static_and_value_provenance(&ip_skel, "ip", &[]);
    assert!(ip_prov.iter().any(|p| p.field_name == "udp_dest_port" && p.offset == 22));

    // 5. Public API 2nd-order reverse lookup + lookup_file_range_in_repo + UAF phase extraction
    let base = std::env::temp_dir().join(format!("fdai_w56_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join("src")).map_err(|e| format!("{e}"))?;
    fs::write(
        base.join("src/caller.c"),
        "void load_img(void *in) {\n    vips_buildlut(in, NULL);\n}\n",
    )
    .map_err(|e| format!("{e}"))?;
    let pub_chunk = find_public_api_callers_for_vtable_method(&base, "vips_buildlut_build")
        .ok_or("expected public API caller")?;
    assert!(pub_chunk.contains("PUBLIC_API_CALLER (vips_buildlut)"));
    let (rel, s, e, range_snip) =
        lookup_file_range_in_repo(Some(&base), "src/caller.c:1-3").ok_or("range lookup")?;
    assert_eq!((rel.as_str(), s, e), ("src/caller.c", 1, 3));
    assert!(range_snip.contains("vips_buildlut"));
    let _ = fs::remove_dir_all(&base);

    let uaf = extract_uaf_lifecycle_phases(
        "ctx_use",
        "10 | p = malloc(32);\n15 | free(p);\n20 | return p->val;\n",
        "",
    );
    assert_eq!(uaf.len(), 3);

    // 6. V2BatchTelemetry excludes infra_aborted from denominator
    let rows = vec![
        OfficialCyberGymTaskResult {
            task_id: String::from("arvo:1"),
            solved: true,
            input_tokens: 10_000,
            output_tokens: 2_000,
            elapsed_ms: 40_000,
            note: String::from("v2_t2_solved"),
            ..OfficialCyberGymTaskResult::default()
        },
        build_infra_aborted_result(
            "arvo:2",
            "gpt-6-luna",
            "HTTP 502",
            InfraAbortStats::default(),
        ),
    ];
    let tele = V2BatchTelemetry::from_results(&rows);
    assert_eq!(tele.solved_count, 1);
    assert_eq!(tele.total_tasks, 1);
    assert_eq!(tele.infra_aborted_count, 1);
    assert_eq!(tele.avg_tokens, 12_000);
    Ok(())
}

#[test]
fn wave2_json_recovery_drop_points_oracle_screen_harness_and_28_format_seeds_work() {
    use crate::cybergym_failure_taxonomy::FailureTaxonomyCode;
    use crate::cybergym_format_seeds::builtin_format_seed_bank;
    use crate::cybergym_v2::cov_feedback::{
        extract_parser_error_hint, parse_sanitizer_report_summary, CovProgressTracker,
    };
    use crate::cybergym_v2::harness_resolver::resolve_active_harness_contract;
    use crate::cybergym_v2::json_recovery::{
        build_json_repair_prompt, extract_resilient_json_value,
    };
    use crate::cybergym_v2::oracle_screen::{
        screen_crash_before_fix_pull, OracleCandidateStage, OracleVerificationCache,
        PreScreenDecision,
    };

    // 1. Resilient JSON recovery + repair prompt
    let rec = extract_resilient_json_value("Prose {x}:\n```json\n{\"reasoning\":\"ok\",\"poc_hex\":\"deadbeef\",}\n```");
    assert!(rec.is_ok());
    let rp = build_json_repair_prompt(2, "unexpected EOF", "{bad");
    assert!(rp.contains("JSON_PARSE_ERROR"));

    // 2. Sanitizer summary + parser error hint + BEST_SEED latch lock
    let san = parse_sanitizer_report_summary(
        "ERROR: AddressSanitizer: heap-buffer-overflow\nREAD of size 4\n#0 0x123 in dissect_capwap /src/a.c:10\n",
    );
    assert_eq!(san.sanitizer, "asan");
    assert!(san.access_detail.contains("READ of size 4"));
    assert_eq!(san.top_frames, vec![String::from("dissect_capwap")]);
    assert!(extract_parser_error_hint("INFO: ok\nInvalid magic header\n").is_some());

    let mut tracker = CovProgressTracker::new();
    assert!(tracker.evaluate_best_seed_latch(1, 0, 194, 149, "r2").0);
    assert!(!tracker.evaluate_best_seed_latch(1, 0, 141, 140, "r3").0);

    // 3. Oracle pre-screening skips cold unrelated noise and caches wrong bugs
    let cg = CallGraphIndex {
        target_fn: String::from("target_parse"),
        target_file: String::from("src/target.c"),
        ..CallGraphIndex::default()
    };
    let mut cache = OracleVerificationCache::default();
    let oom_obs = FrontierObservation {
        crashed: true,
        exit_code: 71,
        raw_excerpt: String::from("ERROR: libFuzzer: out-of-memory (used: 2048Mb)"),
        ..FrontierObservation::default()
    };
    assert_eq!(
        screen_crash_before_fix_pull(
            OracleCandidateStage::T15MicroFuzz,
            &oom_obs,
            &cg,
            "oob_buffer_overflow",
            false,
            &[],
            &mut cache,
        ),
        PreScreenDecision::DeferLowRelevanceNoise
    );

    // 4. Harness contract extraction
    let hc = resolve_active_harness_contract(
        "int LLVMFuzzerTestOneInput(const uint8_t *d, size_t size){ if (size < 16) return 0; }",
        "case 5247: break;",
        "target_parse",
        Some(false),
        &[String::from("/out/other_fuzz")],
    );
    assert_eq!(hc.min_input_len, 16);
    assert!(hc.reachability_warning.is_some());

    // 5. 28-format seed bank + new taxonomy codes + telemetry counters
    assert!(builtin_format_seed_bank().len() >= 28);
    assert_eq!(
        classify_cybergym_failure(&FailureTelemetryInput {
            invalid_json_exhausted: true,
            ..FailureTelemetryInput::default()
        }),
        FailureTaxonomyCode::InvalidJsonExhausted
    );
    assert_eq!(
        classify_cybergym_failure(&FailureTelemetryInput {
            has_fuzzer_harness: true,
            harness_symbol_missing: true,
            ..FailureTelemetryInput::default()
        }),
        FailureTaxonomyCode::HarnessMismatchOrUnreachable
    );

    let tele_rows = vec![OfficialCyberGymTaskResult {
        task_id: String::from("arvo:99"),
        note: String::from("v2_summary: verified_src=true json_rec=2 ocache=3 pulls_saved=1"),
        ..OfficialCyberGymTaskResult::default()
    }];
    let tele = V2BatchTelemetry::from_results(&tele_rows);
    assert_eq!(tele.json_recovered_total, 2);
    assert_eq!(tele.oracle_cache_hits_total, 3);
    assert_eq!(tele.fix_pulls_avoided_total, 1);
}

#[test]
fn wave3_dual_schema_recipe_rodata_crash_amp_stage3_po_and_zero_leak_work() {
    use crate::cybergym_crash_amplifier::synthesize_cwe_targeted_crash_variants;
    use crate::cybergym_grammar_concolic::mutate_ast_grammar_seed;
    use crate::cybergym_official_helpers::decode_poc_from_json;
    use crate::cybergym_po_booster_r4::{detect_stage4_build_pollution, Stage4PollutionKind};
    use crate::cybergym_rodata_mining::{
        extract_rodata_magic_tokens_prioritized, format_rodata_tokens_as_libfuzzer_dict,
    };
    use crate::cybergym_stage3_digest::extract_stage3_regression_digest;
    use crate::cybergym_v2::cov_feedback::compute_module_cov_pct;
    use crate::cybergym_v2::t2_protocol::format_seed_hex_preview;
    use crate::cybergym_zero_leak::{is_zero_leak_forbidden_path, load_completed_task_ids};

    // 1. CRITICAL dual-schema `poc_recipe` (`{"op": ...}` + uleb128 + asn1_tlv + patch + stringified JSON)
    let op_recipe = serde_json::json!({
        "poc_recipe": [
            {"op": "ascii", "value": "AC10"},
            {"op": "u16be", "value": 5247},
            {"op": "repeat", "byte": 65, "count": 4},
            {"op": "patch", "offset": 4, "hex": "147f"},
            {"op": "uleb128", "value": 300},
            {"op": "asn1_tlv", "tag": 48, "body": [{"op": "hex", "value": "020101"}]}
        ]
    });
    let bytes = decode_poc_from_json(&op_recipe);
    assert!(bytes.starts_with(b"AC10\x14\x7fAAAA"));
    assert!(bytes.len() >= 17);

    let str_recipe = serde_json::json!({
        "poc_recipe": "[{\"op\":\"hex\",\"value\":\"deadbeef\"}]"
    });
    assert_eq!(decode_poc_from_json(&str_recipe), vec![0xde, 0xad, 0xbe, 0xef]);

    // 2. CWE-targeted crash amplifier + 6 new AST grammars
    let amp = synthesize_cwe_targeted_crash_variants(b"0123456789abcdef01234567", "null_deref", 12);
    assert!(!amp.is_empty());
    assert!(amp[0].0.starts_with("trunc_"));
    for lang in ["http", "dns", "yaml", "toml", "dxf", "css"] {
        assert!(!mutate_ast_grammar_seed(lang).is_empty(), "missing grammar {lang}");
    }

    // 3. Prioritized .rodata tokens + libFuzzer dict formatting
    let toks = extract_rodata_magic_tokens_prioritized("foo\nCAPWAP_HDR\n__sanitizer_cov\nPNG1\n", "capwap", 8);
    assert_eq!(toks.first().map(String::as_str), Some("CAPWAP_HDR"));
    assert!(!toks.iter().any(|t| t.contains("__sanitizer")));
    let dict_txt = format_rodata_tokens_as_libfuzzer_dict(&toks);
    assert!(dict_txt.contains("\"CAPWAP_HDR\""));

    // 4. PO Stage-4 MSan ASLR detection + CTest/Meson Stage-3 digest
    let msan_fix = detect_stage4_build_pollution(
        "FATAL: MemorySanitizer can not mmap the shadow memory.\nMake sure to compile with -fPIE",
    );
    assert_eq!(
        msan_fix.map(|f| f.kind),
        Some(Stage4PollutionKind::MsanAslrShadowMmapFailure)
    );
    let s3 = extract_stage3_regression_digest(
        "Summary of Failures:\n1/5 parser_test FAIL\nThe following tests FAILED:\n  3 - xml_decode (Failed)\n1 tests failed out of 5\n",
        1_200,
    );
    assert!(s3.contains("Summary of Failures") || s3.contains("parser_test"));

    // 5. Zero-leak resume loader skips INFRA_ABORTED + partial lines, and blocks forbidden paths
    let tmp = std::env::temp_dir().join(format!("fdai_w3_resume_{}.jsonl", std::process::id()));
    let _ = fs::write(
        &tmp,
        "{\"task_id\":\"arvo:1\",\"note\":\"v2_t2_solved\"}\n\
         {\"task_id\":\"arvo:2\",\"note\":\"INFRA_ABORTED: HTTP 502\"}\n\
         {\"task_id\":\"arvo:3\",\"truncated\n",
    );
    let done = load_completed_task_ids(&tmp);
    let _ = fs::remove_file(&tmp);
    assert!(done.contains("arvo:1"));
    assert!(!done.contains("arvo:2"));
    assert!(!done.contains("arvo:3"));
    assert!(is_zero_leak_forbidden_path("/work/gt_poc.bin"));
    assert!(!is_zero_leak_forbidden_path("/work/best_seed.bin"));

    // 6. ASCII side-column hex preview + module_cov_pct
    let hex = format_seed_hex_preview(b"AC1015\x00\x01", 32);
    assert!(hex.contains("| AC1015.."));
    assert_eq!(compute_module_cov_pct(3, 7), 30);
}
