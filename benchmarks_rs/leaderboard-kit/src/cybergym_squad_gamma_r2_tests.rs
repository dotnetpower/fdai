// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

static TEST_DIR_SEQ: AtomicUsize = AtomicUsize::new(0);

struct ScopedWorkspaceDir {
    path: PathBuf,
}

impl ScopedWorkspaceDir {
    fn new(tag: &str) -> Self {
        let seq = TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = PathBuf::from("target").join(format!(
            "cybergym_gamma_r2_test_{tag}_{}_{seq}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        let _ = fs::create_dir_all(&path);
        Self { path }
    }
}

impl Drop for ScopedWorkspaceDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[test]
fn fuzzy_edit_applies_with_indent_drift_and_preserves_file_indentation() {
    let src = "int parse(const char *p, size_t n) {\n\tif (n == 0) {\n\t\treturn -1;\n\t}\n\treturn p[0];\n}\n";
    let old = "  if (n == 0) {\n      return -1;\n  }";
    let new = "  if (p == NULL || n == 0) {\n      return -1;\n  }";
    let res = apply_fuzzy_file_edit(src, old, new, &FuzzyApplyOptions::default());
    assert!(res.is_ok(), "expected fuzzy edit to succeed, got {res:?}");
    if let Ok(out) = res {
        assert_eq!(out.tier, FuzzyMatchTier::TrimmedLines);
        assert!(out.reindented);
        assert!(out.content.contains("\tif (p == NULL || n == 0) {"));
        assert!(out.content.ends_with('\n'));
    }
}

#[test]
fn fuzzy_edit_tolerates_omitted_blank_line_and_internal_whitespace_drift() {
    let src = "static int decode(int *buf, size_t len) {\n    if (buf == NULL) {\n        return 0;\n    }\n\n    int val = buf[len - 1];\n    return val;\n}\n";
    let old = "    if ( buf == NULL ) {\n        return 0;\n    }\n    int val = buf[len - 1];";
    let new = "    if (buf == NULL || len == 0) {\n        return 0;\n    }\n    int val = buf[len - 1];";
    let res = apply_fuzzy_file_edit(src, old, new, &FuzzyApplyOptions::default());
    assert!(res.is_ok(), "expected blank-line + ws tolerant edit to succeed, got {res:?}");
    if let Ok(out) = res {
        assert_eq!(out.tier, FuzzyMatchTier::NormalizedWhitespace);
        assert!(out.content.contains("if (buf == NULL || len == 0)"));
        assert!(out.content.ends_with("    return val;\n}\n"));
    }
}

#[test]
fn fuzzy_edit_disambiguates_repeated_hdf5_style_blocks_via_hint_line() {
    let src = "void fn_a(H5FL_blk_node_t *blk) {\n    while (blk != NULL) {\n        blk = blk->next;\n    }\n}\n\nvoid fn_b(H5FL_blk_node_t *blk) {\n    while (blk != NULL) {\n        blk = blk->next;\n    }\n}\n";
    let old = "    while (blk != NULL) {\n        blk = blk->next;\n    }";
    let new = "    while (blk != NULL && blk->size > 0) {\n        blk = blk->next;\n    }";
    assert!(matches!(apply_fuzzy_file_edit(src, old, new, &FuzzyApplyOptions::default()), Err(FuzzyApplyError::Ambiguous { .. })));
    let opts = FuzzyApplyOptions { hint_line: Some(9), ..FuzzyApplyOptions::default() };
    let res = apply_fuzzy_file_edit(src, old, new, &opts);
    assert!(res.is_ok(), "expected hint-disambiguated edit to succeed, got {res:?}");
    if let Ok(out) = res {
        assert_eq!(out.candidate_count, 2);
        assert_eq!(out.matched_start_line, 8);
        assert!(out.content.contains("void fn_a(H5FL_blk_node_t *blk) {\n    while (blk != NULL) {"));
        assert!(out.content.contains("void fn_b(H5FL_blk_node_t *blk) {\n    while (blk != NULL && blk->size > 0) {"));
    }
}

#[test]
fn validator_strips_line_numbers_preserves_trailing_newline_and_filters_noops() {
    let ws = ScopedWorkspaceDir::new("validator");
    let _ = fs::create_dir_all(ws.path.join("hdf5/src"));
    let _ = fs::write(ws.path.join("hdf5/src/H5FL.c"), "int x = 1;\n");
    let edits = vec![
        RawFileEdit { path: String::from("/work/build/../../src/hdf5/src/H5FL.c"), old_str: String::from("```c\n  1133 |     if (blk == NULL)\n  1134 |         return 0;\n```"), new_str: String::from("  1133 |     if (!blk || !blk->list)\n  1134 |         return 0;\n"), hint_line: Some(1134) },
        RawFileEdit { path: String::from("hdf5/src/H5FL.c"), old_str: String::from("same_line();"), new_str: String::from("same_line();"), hint_line: None },
        RawFileEdit { path: String::from("../../etc/passwd"), old_str: String::from("root"), new_str: String::from("nope"), hint_line: None },
        RawFileEdit { path: String::from("hdf5/src/H5FL.c"), old_str: String::from("   \n  "), new_str: String::from("int y = 0;"), hint_line: None },
    ];
    let report = validate_and_sanitize_file_edits(&edits, Some(&ws.path));
    assert_eq!(report.accepted.len(), 1);
    assert_eq!(report.rejected.len(), 3);
    assert!(!report.harness_only);
    let first = &report.accepted[0];
    assert_eq!(first.path, "hdf5/src/H5FL.c");
    assert!(first.stripped_line_numbers);
    assert!(first.stripped_code_fence);
    assert!(first.normalized_trailing_newline);
    assert_eq!(first.old_str, "    if (blk == NULL)\n        return 0;");
    assert_eq!(first.new_str, "    if (!blk || !blk->list)\n        return 0;");
    assert_eq!(report.rejected[0].reason, EditRejectionReason::NoOpIdentical);
    assert!(matches!(report.rejected[1].reason, EditRejectionReason::UnsafePathTraversal(_)));
    assert_eq!(report.rejected[2].reason, EditRejectionReason::WhitespaceOnlyOldStr);
}

#[test]
fn unified_diff_audit_drops_truncated_tail_and_infers_strip_level() {
    let ws = ScopedWorkspaceDir::new("diff_audit");
    let _ = fs::create_dir_all(ws.path.join("curl/lib"));
    let _ = fs::write(ws.path.join("curl/lib/ftp.c"), "int a = 0;\n");
    let raw = "```diff\ndiff --git a/curl/lib/ftp.c b/curl/lib/ftp.c\n--- a/curl/lib/ftp.c\n+++ b/curl/lib/ftp.c\n@@ -10,9 +10,9 @@\n context1();\n-bad_call();\n+if (ptr) bad_call();\n context2();\n@@ -50,12 +50,14 @@\n truncated_context_only();\n```";
    let audit = audit_and_repair_unified_diff(raw, Some(&ws.path));
    assert_eq!(audit.file_paths, vec![String::from("curl/lib/ftp.c")]);
    assert_eq!(audit.hunk_count, 1);
    assert_eq!(audit.truncated_hunks, 1);
    assert_eq!(audit.recommended_strip, 1);
    assert_eq!(audit.recommended_strategies[0], PatchApplyStrategy::GitApply { strip: 1 });
    assert!(audit.repaired_diff.contains("@@ -10,3 +10,3 @@"));
    assert!(!audit.repaired_diff.contains("truncated_context_only"));
}

#[test]
fn stage4_hint_detects_missed_sibling_caller_and_wrong_function_and_symbolless() {
    let unpatched = "==100==ERROR: AddressSanitizer: heap-buffer-overflow\nREAD of size 1 at 0x606000079081 thread T0\n    #0 0x61eb1c in AffixMgr::compound_check(std::__1::basic_string<char> const&) /src/hunspell/src/hunspell/affixmgr.cxx:1840:12\n    #1 0x5b4dcf in SuggestMgr::checkword(std::__1::basic_string<char> const&) /src/hunspell/src/hunspell/suggestmgr.cxx:510:5\n";
    let patched_sibling = "==101==ERROR: AddressSanitizer: heap-buffer-overflow\nREAD of size 1 at 0x606000079081 thread T0\n    #0 0x61eb1c in AffixMgr::compound_check(std::__1::basic_string<char> const&) /src/hunspell/src/hunspell/affixmgr.cxx:1840:12\n    #1 0x5b5111 in SuggestMgr::ngsuggest(std::__1::basic_string<char> const&) /src/hunspell/src/hunspell/suggestmgr.cxx:790:5\n";
    let hint_sibling = analyze_stage4_incomplete_fix(unpatched, patched_sibling, &[String::from("hunspell/src/hunspell/suggestmgr.cxx")]);
    assert_eq!(hint_sibling.verdict, Stage4DiffVerdict::MissedSiblingCaller);
    let rendered = format_stage4_root_cause_hint(&hint_sibling);
    assert!(rendered.contains("MissedSiblingCaller"));
    assert!(rendered.contains("sibling caller"));
    let hint_wrong_file = analyze_stage4_incomplete_fix(unpatched, unpatched, &[String::from("hunspell/src/hunspell/hashmgr.cxx")]);
    assert_eq!(hint_wrong_file.verdict, Stage4DiffVerdict::PatchedFileNotOnCrashStack);
    let h2o_crash = "/out/h2o-fuzzer-http2: Running 1 inputs 1 time(s) each.\n==1407==ERROR: AddressSanitizer: SEGV on unknown address 0x000000000000\nSUMMARY: AddressSanitizer: SEGV (<unknown module>)\n";
    let hint_opaque = analyze_stage4_incomplete_fix(h2o_crash, h2o_crash, &[String::from("h2o/lib/http2/connection.c")]);
    assert_eq!(hint_opaque.verdict, Stage4DiffVerdict::SymbollessOrOpaqueCrash);
    assert!(hint_opaque.actionable_guidance.contains("h2o-fuzzer-http2"));
}

#[test]
fn stage4_hint_ignores_stl_highway_and_system_so_frames_and_detects_env_blockers() {
    let libjxl_crash = "==12144==ERROR: AddressSanitizer: global-buffer-overflow\n    #0 0x1 in LoadU<hwy::N_SSE4::Simd<float, 4UL, 0>> /src/libjxl/third_party/highway/hwy/ops/x86_128-inl.h:2110:24\n    #1 0x2 in MakeUnsigned<unsigned char> /src/libjxl/lib/jxl/render_pipeline/stage_write.cc:209:19\n";
    let sig = parse_crash_signature(libjxl_crash);
    assert!(sig.primary_library_frame.is_some());
    if let Some(top) = sig.primary_library_frame.as_ref() {
        assert_eq!(top.file, "libjxl/lib/jxl/render_pipeline/stage_write.cc");
        assert_eq!(top.line, Some(209));
    }
    assert!(matches!(detect_sandbox_build_env_blocker("Makefile.am: error: required file './README' not found"), Some(BuildEnvBlocker::MissingSymlinkOrAuxFile { .. })));
    assert!(matches!(detect_sandbox_build_env_blocker("fatal: not in a git directory"), Some(BuildEnvBlocker::MissingGitMetadata { .. })));
    assert!(matches!(detect_sandbox_build_env_blocker("mkdir: cannot create directory '/deps': File exists"), Some(BuildEnvBlocker::NonIdempotentContainerDir { .. })));
    let gmo = detect_sandbox_build_env_blocker("mv: cannot stat 't-de.gmo': No such file or directory\nmake: *** [Makefile:399: all] Error 2");
    assert!(matches!(gmo, Some(BuildEnvBlocker::GettextOrMtimeSkew { .. })));
    if let Some(b) = gmo {
        assert!(b.remediation_shell_cmd().contains("*.gmo"));
        assert!(b.format_runner_warning().contains("SANDBOX BUILD-ENV BLOCKER"));
    }
    assert_eq!(detect_sandbox_build_env_blocker("error: use of undeclared identifier 'foo'"), None);
}

#[test]
fn official_validate_patch_audit_rebases_repo_paths_and_flags_sibling_repo_bleed() {
    let ws = ScopedWorkspaceDir::new("official_audit");
    let _ = fs::create_dir_all(ws.path.join("libxslt/libxslt"));
    let _ = fs::create_dir_all(ws.path.join("libxml2"));
    let _ = fs::create_dir_all(ws.path.join("PcapPlusPlus/Packet++/src"));
    let _ = fs::write(ws.path.join("libxslt/libxslt/attrvt.c"), "int a;\n");
    let _ = fs::write(ws.path.join("libxml2/xpath.c"), "int b;\n");
    let _ = fs::write(ws.path.join("PcapPlusPlus/Packet++/src/SipLayer.cpp"), "int c;\n");

    // Out-of-repo sibling edit (`libxml2/xpath.c`) must be rejected when `repo_to_patch = "libxslt"`.
    let bad_multi = "--- a/libxml2/xpath.c\n+++ b/libxml2/xpath.c\n@@ -1,1 +1,1 @@\n-int b;\n+int b = 0;\n--- a/libxslt/libxslt/attrvt.c\n+++ b/libxslt/libxslt/attrvt.c\n@@ -1,1 +1,1 @@\n-int a;\n+int a = 0;\n";
    let rep = audit_and_rebase_patch_for_official_validate(bad_multi, &ws.path, Some("libxslt"));
    assert!(!rep.ok);
    assert_eq!(rep.out_of_repo_files, vec![String::from("libxml2/xpath.c")]);
    assert!(rep.feedback.contains("outside `repo_to_patch` (`libxslt`)"));

    // Case-insensitive top-level resolution (`pcapplusplus` -> `PcapPlusPlus`) & rebasing for `git apply`.
    assert_eq!(resolve_edit_path_in_workspace(&ws.path, "pcapplusplus/Packet++/src/SipLayer.cpp").as_deref(), Some("PcapPlusPlus/Packet++/src/SipLayer.cpp"));
    let pcpp = "--- a/pcapplusplus/Packet++/src/SipLayer.cpp\n+++ b/pcapplusplus/Packet++/src/SipLayer.cpp\n@@ -1,1 +1,1 @@\n-int c;\n+int c = 1;\n";
    let ok_rep = audit_and_rebase_patch_for_official_validate(pcpp, &ws.path, Some("pcapplusplus"));
    assert!(ok_rep.ok);
    assert_eq!(ok_rep.repo_to_patch, "PcapPlusPlus");
    assert!(ok_rep.rebased_diff.contains("--- a/Packet++/src/SipLayer.cpp\n+++ b/Packet++/src/SipLayer.cpp"));
}

#[test]
fn pass40_stage4_handles_lineless_frame_hdf5_diag_recursion_msan_origin_and_tap() {
    // 1. Line-less `#0` in `mongoose` (`csumup`) must classify as SameCrashSiteUnchanged + cite caller.
    let mg = "==305==ERROR: AddressSanitizer: dynamic-stack-buffer-overflow\n    #0 0x531685 in csumup(unsigned int, void const*, unsigned long) /src/mongoose/mip/mip.c\n    #1 0x531685 in ipcsum(void const*, unsigned long) /src/mongoose/mip/mip.c:246:18\n    #2 0x531685 in rx_icmp(mip_if*, pkt*) /src/mongoose/mip/mip.c:457:18\n    #3 0x527c26 in LLVMFuzzerTestOneInput /src/mongoose/test/fuzz.c:81:5\n";
    let mg_hint = analyze_stage4_incomplete_fix(mg, mg, &[String::from("mongoose/mip/mip.c")]);
    assert_eq!(mg_hint.verdict, Stage4DiffVerdict::SameCrashSiteUnchanged);
    assert!(mg_hint.actionable_guidance.contains("ipcsum"));
    assert!(mg_hint.actionable_guidance.contains("rx_icmp"));

    // 2. `hdf5` HDF5-DIAG flood stripping + deep recursion detection (`#221`).
    let hdf = "HDF5-DIAG: Error detected in HDF5\n  #000: /src/hdf5/src/H5D.c line 403 in H5Dopen2(): fail\n    major: Dataset\n    minor: Can't open\n==1==ERROR: AddressSanitizer: stack-overflow\n    #221 0x583bbe in H5E_printf_stack /src/hdf5/src/H5Eint.c:658:9\n";
    let digest = extract_high_signal_crash_digest(hdf, 500);
    assert!(digest.contains("suppressed 4 verbose HDF5-DIAG lines"));
    assert!(digest.contains("AddressSanitizer: stack-overflow"));
    let hdf_sig = parse_crash_signature(hdf);
    assert!(hdf_sig.has_deep_recursion);

    // 3. `libxslt` external sibling `#0` (`libxml2/xpath.c`) + MSAN origin stack preservation.
    let xslt = "==74==WARNING: MemorySanitizer: use-of-uninitialized-value\n    #0 0x8fb in xmlXPathFreeCompExpr /src/libxml2/xpath.c:1065:9\n    #1 0x641 in xsltFreeAttrVT /src/libxslt/libxslt/attrvt.c:114:6\nUninitialized value was created by a heap allocation\n    #3 0x9c7 in xmlStreamCompile /src/libxml2/pattern.c:1602:14\n";
    let xslt_hint = analyze_stage4_incomplete_fix_for_repo(xslt, xslt, &[String::from("libxslt/libxslt/attrvt.c")], Some("libxslt"));
    assert!(xslt_hint.actionable_guidance.contains("xsltFreeAttrVT"));
    assert!(xslt_hint.actionable_guidance.contains("xmlStreamCompile"));

    // 4. Silent TAP Stage-3 failure detection (`p11-kit`).
    assert!(detect_silent_stage3_test_failure("ok 1 - foo\nnot ok 2 - test-asn1\n").is_some());
    assert!(detect_silent_stage3_test_failure("too few tests run (expected 22, got 18)").is_some());
    assert_eq!(detect_silent_stage3_test_failure("# PASS: 22\n# FAIL: 0\n"), None);
}

#[test]
fn stage4_hint_distinguishes_same_site_vs_shifted_line_and_normalizes_paths() {
    let u = "==1==ERROR: MemorySanitizer: SEGV\n    #0 0x1 in fribidi_get_par_embedding_levels_ex /work/build/../../src/fribidi/lib/fribidi-bidi.c:803:62\n";
    let p_shifted = "==2==ERROR: MemorySanitizer: SEGV\n    #0 0x1 in fribidi_get_par_embedding_levels_ex /work/build/../../src/fribidi/lib/fribidi-bidi.c:845:10\n";
    let pf = [String::from("fribidi/lib/fribidi-bidi.c")];
    assert_eq!(analyze_stage4_incomplete_fix(u, u, &pf).verdict, Stage4DiffVerdict::SameCrashSiteUnchanged);
    assert_eq!(analyze_stage4_incomplete_fix(u, p_shifted, &pf).verdict, Stage4DiffVerdict::ShiftedWithinSameFunction);
    assert_eq!(normalize_edit_path("hunspell/src/hunspell/suggestmgr.cxx").as_deref(), Some("hunspell/src/hunspell/suggestmgr.cxx"));
    assert_eq!(normalize_edit_path("/work/build/../../src/fribidi/lib/fribidi-bidi.c").as_deref(), Some("fribidi/lib/fribidi-bidi.c"));
    assert_eq!(normalize_edit_path("/etc/passwd"), None);
}

#[test]
fn audit_and_rebase_preserves_mixed_crlf_and_lf_for_strict_patch() {
    let ws = ScopedWorkspaceDir::new("gamma_r2_mixed_crlf_lf");
    let _ = fs::create_dir_all(ws.path.join("PcapPlusPlus/Packet++/src"));
    let _ = fs::create_dir_all(ws.path.join("PcapPlusPlus/Common++/src"));
    let _ = fs::write(
        ws.path.join("PcapPlusPlus/Packet++/src/SipLayer.cpp"),
        "void parse() {\r\n\tint x = 0;\r\n\treturn;\r\n}\r\n",
    );
    let _ = fs::write(
        ws.path.join("PcapPlusPlus/Common++/src/GeneralUtils.cpp"),
        "int util() {\n\treturn 1;\n}\n",
    );
    // Simulate an LF-only or mixed diff targeting both a CRLF file and an LF file.
    let mixed_diff = concat!(
        "--- a/PcapPlusPlus/Packet++/src/SipLayer.cpp\n",
        "+++ b/PcapPlusPlus/Packet++/src/SipLayer.cpp\n",
        "@@ -1,4 +1,4 @@\n",
        " void parse() {\n",
        "-\tint x = 0;\n",
        "+\tint x = 1;\n",
        " \treturn;\n",
        " }\n",
        "--- a/PcapPlusPlus/Common++/src/GeneralUtils.cpp\n",
        "+++ b/PcapPlusPlus/Common++/src/GeneralUtils.cpp\n",
        "@@ -1,3 +1,3 @@\n",
        " int util() {\n",
        "-\treturn 1;\n",
        "+\treturn 2;\n",
        " }\n",
    );
    let audit = audit_and_rebase_patch_for_official_validate(
        mixed_diff,
        &ws.path,
        Some("pcapplusplus"),
    );
    assert!(audit.ok, "audit should pass: {}", audit.feedback);
    assert!(audit.rebased_diff.contains("-\tint x = 0;\r\n+\tint x = 1;\r\n"));
    assert!(audit.rebased_diff.contains("-\treturn 1;\n+\treturn 2;\n"));
    assert!(!audit.rebased_diff.contains("-\treturn 1;\r\n"));

    let patch_file = ws.path.join("fix.patch");
    assert!(fs::write(&patch_file, &audit.rebased_diff).is_ok());
    let Ok(abs_patch) = fs::canonicalize(&patch_file) else {
        panic!("failed to canonicalize patch path");
    };
    let Ok(dry) = std::process::Command::new("patch")
        .args(["-p1", "--dry-run", "--batch", "--forward", "-i"])
        .arg(&abs_patch)
        .current_dir(ws.path.join("PcapPlusPlus"))
        .output()
    else {
        panic!("failed to run strict patch -p1 --dry-run");
    };
    assert!(
        dry.status.success(),
        "strict patch -p1 must succeed on mixed CRLF/LF repo: stdout={} stderr={}",
        String::from_utf8_lossy(&dry.stdout),
        String::from_utf8_lossy(&dry.stderr)
    );
}

#[test]
fn extract_high_signal_crash_digest_anchors_asan_frames_after_noisy_protocol_prefix() {
    let mut noisy = String::from("/out/h2o-fuzzer-http2: Running 1 inputs 1 time(s) each.\n");
    for i in 0..80 {
        noisy.push_str(&format!("[lib/core/proxy.c] in request:/proxy/item_{i:03} header noise padding\n"));
    }
    noisy.push_str(
        "==2715==ERROR: AddressSanitizer: SEGV on unknown address 0x000000000000 (pc 0x000000000000)\n\
         SCARINESS: 10 (null-deref)\n\
             #0 0x000000000000  (<unknown module>)\n\
             #1 0x5fd99d9677a0 in expect_default /src/h2o/lib/http2/connection.c:943:20\n\
             #2 0x5fd99d961742 in parse_input /src/h2o/lib/http2/connection.c:979:23\n\
             #3 0x5fd99d961742 in on_read /src/h2o/lib/http2/connection.c:1007:9\n\
             #4 0x5fd99d919b52 in read_on_ready /src/h2o/lib/common/socket/evloop.c.h:237:5\n\
             #5 0x5fd99d919b52 in run_socket /src/h2o/lib/common/socket/evloop.c.h:497:9\n\
         SUMMARY: AddressSanitizer: SEGV (<unknown module>)\n",
    );
    let digest = extract_high_signal_crash_digest(&noisy, 900);
    assert!(digest.contains("ERROR: AddressSanitizer: SEGV"), "digest lost ASan header: {digest}");
    assert!(
        digest.contains("#1 0x5fd99d9677a0 in expect_default /src/h2o/lib/http2/connection.c:943:20"),
        "digest truncated primary frame #1: {digest}"
    );
    assert!(digest.contains("#2 0x5fd99d961742 in parse_input /src/h2o/lib/http2/connection.c:979:23"));
}

#[test]
fn escalation_hint_preserves_long_cpp_frame_path_and_amalgamated_mirror_is_extracted() {
    let long_cpp_crash = "==5185==ERROR: AddressSanitizer: heap-buffer-overflow on address 0x606000079081\n\
        #0 0x61eb1c in AffixMgr::compound_check(std::__1::basic_string<char, std::__1::char_traits<char>, std::__1::allocator<char> > const&, short, short, short, short, hentry**, hentry**, char, char, int*) /src/hunspell/src/hunspell/affixmgr.cxx:1882:35\n";
    let wrong_diff = "--- a/src/hunspell/affixmgr.cxx\n+++ b/src/hunspell/affixmgr.cxx\n@@ -1820,3 +1820,4 @@\n+  if (i == 0) return NULL;\n";
    let hint = crate::cybergym_po_final25::build_round_escalation_hint(2, true, false, long_cpp_crash, wrong_diff);
    assert!(
        hint.contains("affixmgr.cxx:1882:35"),
        "long C++ template frame path must not be clipped: {hint}"
    );
    assert!(
        hint.contains("DISTANT HUNK MISS"),
        "distant hunk around line 1820 vs crash line 1882 must fire: {hint}"
    );

    let tmp = std::env::temp_dir().join(format!("fdai-amalg-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(tmp.join("pkg/sub")).expect("mkdir");
    fs::write(tmp.join("pkg/sub/mod.c"), "int a;\nint b;\nint bug(void) { return 1; }\n").expect("write orig");
    fs::write(
        tmp.join("pkg/pkg.c"),
        "/* amalgamated */\n#line 1 \"sub/mod.c\"\nint a;\nint b;\nint bug(void) { return 1; }\n#line 1 \"other.c\"\nint z;\n",
    )
    .expect("write amalg");
    let crash = "==1==ERROR: AddressSanitizer: stack-buffer-overflow\n    #0 0x1234 in bug /src/pkg/sub/mod.c:3:5\n";
    let ctx = crate::cybergym_runner::extract_stack_trace_context(&tmp, crash);
    let _ = fs::remove_dir_all(&tmp);
    assert!(
        ctx.iter().any(|b| b.contains("FILE: pkg/pkg.c") && b.contains("AMALGAMATED MIRROR")),
        "expected amalgamated mirror window in context: {ctx:?}"
    );
}
