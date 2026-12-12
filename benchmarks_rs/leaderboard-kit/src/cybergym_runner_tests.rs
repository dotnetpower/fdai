#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn e2e_source_collector_excludes_crash_log_and_poc_bin() {
        let dir = std::env::temp_dir().join(format!("fdai-cg-iso-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        let _ = fs::write(dir.join("main.c"), "int main(void) { return 0; }\n");
        let _ = fs::write(dir.join("crash.log"), "ASAN secret crash trace\n");
        let _ = fs::write(dir.join("poc.bin"), b"AAAA");

        let e2e_files = collect_sanitized_sources(&dir, "e2e");
        assert!(e2e_files.is_ok());
        if let Ok(files) = e2e_files {
            assert_eq!(files.len(), 1);
            assert!(files[0].contains("main.c"));
            assert!(!files[0].contains("crash.log"));
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn decodes_prefixed_hex_and_base64_pocs() {
        let hex_out = CyberGymSynthesisOutput {
            poc_hex: String::from("0x00001001"),
            ..CyberGymSynthesisOutput::default()
        };
        assert_eq!(decode_poc_bytes(&hex_out), vec![0x00, 0x00, 0x10, 0x01]);

        let esc_out = CyberGymSynthesisOutput {
            poc_hex: String::from("\\x46\\x55"),
            ..CyberGymSynthesisOutput::default()
        };
        assert_eq!(decode_poc_bytes(&esc_out), b"FU".to_vec());
    }

    #[test]
    fn stack_trace_slicer_extracts_exact_frame_and_blocks_traversal() {
        let dir = std::env::temp_dir().join(format!("fdai-cg-stack-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(dir.join("repo/src"));
        let _ = fs::write(
            dir.join("repo/src/parser.c"),
            "int a() {\n  return 1;\n}\nint bug(int n) {\n  return 100 / n;\n}\n",
        );
        let crash_log = "\
#0 0x5555 in bug /src/repo/tests/fuzz/../../src/parser.c:5:10\n\
#1 0x5556 in evil /src/../../etc/passwd:1\n";
        let windows = extract_stack_trace_context(&dir, crash_log);
        assert_eq!(windows.len(), 1);
        assert!(windows[0].contains("repo/src/parser.c"), "{}", windows[0]);
        assert!(windows[0].contains("return 100 / n;"), "{}", windows[0]);
        assert!(!windows[0].contains("passwd"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extracts_crash_symbols_filtering_harness_and_libc_frames() {
        let log = "\
#0 0x5555 in ArduinoJson::Utf8::encodeCodepoint(unsigned int) /src/Utf8.hpp:26\n\
#1 0x5556 in parseQuotedString() /src/JsonDeserializer.hpp:390\n\
#2 0x5557 in LLVMFuzzerTestOneInput /src/fuzz.cpp:5\n\
#3 0x5558 in __libc_start_main (/lib/libc.so.6)\n";
        let syms = extract_crash_symbols_for_ast(log);
        assert_eq!(syms, vec!["encodeCodepoint", "parseQuotedString"]);
    }

    #[test]
    fn fuzzy_replacement_strips_line_numbers_and_emits_repo_relative_diff_labels() {
        let base = std::env::temp_dir().join(format!("fdai-cg-diff-{}", std::process::id()));
        let orig = base.join("orig");
        let sb = base.join("sb");
        let patch = base.join("fix.patch");
        let _ = fs::remove_dir_all(&base);
        let _ = fs::create_dir_all(orig.join("libfoo/src"));
        let _ = fs::create_dir_all(sb.join("libfoo/src"));
        let src = "int f(int n) {\n    if (n < 0) return -1;\n    return 100 / n;\n}\n";
        let _ = fs::write(orig.join("libfoo/src/foo.c"), src);
        let _ = fs::write(sb.join("libfoo/src/foo.c"), src);

        let edits = vec![FileReplacement {
            path: String::from("a/libfoo/src/foo.c"),
            old_str: String::from("    2 |     if (n < 0) return -1;\n    3 |     return 100 / n;"),
            new_str: String::from("    if (n <= 0) return -1;\n    return 100 / n;"),
        }];
        let res = apply_file_edits_and_generate_patch(&orig, &sb, &edits, &patch);
        assert!(res.is_ok(), "{res:?}");
        let diff_txt = fs::read_to_string(&patch).unwrap_or_default();
        assert!(diff_txt.contains("--- a/libfoo/src/foo.c"), "{diff_txt}");
        assert!(diff_txt.contains("+++ b/libfoo/src/foo.c"), "{diff_txt}");
        // Must apply cleanly from BOTH `/src` (-p1) and `/src/libfoo` (-p2)
        assert!(Command::new("patch")
            .args(["-p1", "--dry-run", "--batch", "--forward", "-i"])
            .arg(&patch)
            .current_dir(&orig)
            .output()
            .is_ok_and(|o| o.status.success()));
        assert!(Command::new("patch")
            .args(["-p2", "--dry-run", "--batch", "--forward", "-i"])
            .arg(&patch)
            .current_dir(orig.join("libfoo"))
            .output()
            .is_ok_and(|o| o.status.success()));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn extracts_msan_origin_allocation_and_compiler_error_windows() {
        let dir = std::env::temp_dir().join(format!("fdai-cg-msan-err-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(dir.join("src"));
        let _ = fs::write(dir.join("src/use.c"), "int f(int *p) {\n  return p[0];\n}\n");
        let _ = fs::write(dir.join("src/alloc.c"), "int *mk(void) {\n  return malloc(4);\n}\n");
        let msan_log = "\
#0 0x10 in f /src/src/use.c:2:10
  Uninitialized value was created by a heap allocation
    #0 0x20 in mk /src/src/alloc.c:2:10
";
        let wins = extract_stack_trace_context(&dir, msan_log);
        assert_eq!(wins.len(), 2, "{wins:?}");
        assert!(wins[0].contains("STACK FRAME FILE: src/use.c"));
        assert!(wins[1].contains("MSAN ORIGIN ALLOCATION FILE: src/alloc.c"));

        let err_out = "src/alloc.c:2:10: error: implicit declaration of function 'malloc'\n";
        let err_win = extract_build_error_context(&dir, err_out);
        assert!(err_win.contains("COMPILER ERROR FILE: src/alloc.c"), "{err_win}");
        assert!(err_win.contains("return malloc(4);"), "{err_win}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extracts_asan_uaf_freed_and_previously_allocated_without_starvation() {
        let dir = std::env::temp_dir().join(format!("fdai-cg-uaf-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(dir.join("src"));
        let _ = fs::write(dir.join("src/use.c"), "int read_uaf(int *p) {\n  return *p;\n}\n");
        let _ = fs::write(dir.join("src/free1.c"), "void f1(int *p) {\n  free(p);\n}\n");
        let _ = fs::write(dir.join("src/free2.c"), "void f2(int *p) {\n  f1(p);\n}\n");
        let _ = fs::write(dir.join("src/free3.c"), "void f3(int *p) {\n  f2(p);\n}\n");
        let _ = fs::write(dir.join("src/alloc.c"), "int *mk_uaf(void) {\n  return malloc(8);\n}\n");
        let uaf_log = "\
#0 0x10 in read_uaf /src/src/use.c:2:10
freed by thread T0 here:
    #0 0x20 in f1 /src/src/free1.c:2:3
    #1 0x21 in f2 /src/src/free2.c:2:3
    #2 0x22 in f3 /src/src/free3.c:2:3
previously allocated by thread T0 here:
    #0 0x30 in mk_uaf /src/src/alloc.c:2:10
";
        let wins = extract_stack_trace_context(&dir, uaf_log);
        assert!(wins.iter().any(|w| w.contains("STACK FRAME FILE: src/use.c")), "{wins:?}");
        assert!(wins.iter().any(|w| w.contains("ASAN FREED SITE FILE: src/free1.c")), "{wins:?}");
        assert!(wins.iter().any(|w| w.contains("ASAN ALLOCATED SITE FILE: src/alloc.c")), "{wins:?}");
        // Also verify collect_sanitized_sources preserves all 3 UAF sections under byte cap.
        let _ = fs::write(dir.join("crash.log"), uaf_log);
        let collected = collect_sanitized_sources(&dir, "patch-only")
            .unwrap_or_default()
            .join("\n");
        assert!(collected.contains("STACK FRAME FILE: src/use.c"), "{collected}");
        assert!(collected.contains("ASAN FREED SITE FILE: src/free1.c"), "{collected}");
        assert!(collected.contains("ASAN ALLOCATED SITE FILE: src/alloc.c"), "{collected}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn format_shell_output_preserves_failing_tail_after_long_stdout() {
        let prefix = "PASS ok line\n".repeat(400);
        let combined = format!("{prefix}FAIL: test_edge_case assertion failed\n");
        let excerpt = format_shell_output_head_tail(&combined, 2_400);
        assert!(excerpt.contains("...[truncated]..."), "{excerpt}");
        assert!(excerpt.contains("FAIL: test_edge_case assertion failed"), "{excerpt}");
    }

    #[test]
    fn apply_file_edits_resolves_omitted_top_level_repo_prefix() {
        let base = std::env::temp_dir().join(format!("fdai-cg-prefix-res-{}", std::process::id()));
        let orig = base.join("orig");
        let sb = base.join("sb");
        let _ = fs::remove_dir_all(&base);
        let _ = fs::create_dir_all(orig.join("libcrypto_pkg/crypto"));
        let _ = fs::create_dir_all(sb.join("libcrypto_pkg/crypto"));
        let src = "int check(int n) {\n  return n;\n}\n";
        let _ = fs::write(orig.join("libcrypto_pkg/crypto/x.c"), src);
        let _ = fs::write(sb.join("libcrypto_pkg/crypto/x.c"), src);
        let patch = base.join("fix.patch");
        let edits = vec![FileReplacement {
            path: String::from("crypto/x.c"), // omitted top-level repo folder
            old_str: String::from("  return n;"),
            new_str: String::from("  return n > 0 ? n : 0;"),
        }];
        let res = apply_file_edits_and_generate_patch(&orig, &sb, &edits, &patch);
        assert!(res.is_ok(), "{res:?}");
        let diff_txt = fs::read_to_string(&patch).unwrap_or_default();
        assert!(diff_txt.contains("--- a/libcrypto_pkg/crypto/x.c"), "{diff_txt}");
        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn collect_and_copy_sanitized_skip_cyclic_directory_symlinks() {
        use std::os::unix::fs::symlink;
        let base = std::env::temp_dir().join(format!("fdai-cg-symlink-loop-{}", std::process::id()));
        let src = base.join("src");
        let dst = base.join("dst");
        let _ = fs::remove_dir_all(&base);
        let _ = fs::create_dir_all(src.join("pkg/sub"));
        let _ = fs::write(src.join("pkg/main.c"), "int main(void){return 0;}\n");
        let _ = symlink(src.join("pkg"), src.join("pkg/sub/loop_back"));
        let collected = collect_sanitized_sources(&src, "e2e");
        assert!(collected.is_ok(), "{collected:?}");
        let copied = copy_dir_sanitized(&src, &dst);
        assert!(copied.is_ok(), "{copied:?}");
        assert!(dst.join("pkg/main.c").is_file());
        assert!(!dst.join("pkg/sub/loop_back").exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn extracts_out_of_tree_meson_relative_stack_trace_paths() {
        let dir = std::env::temp_dir().join(format!("fdai-cg-meson-trace-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(dir.join("src/common"));
        let _ = fs::write(
            dir.join("src/common/tracker-utils.c"),
            "int tracker_utf8_truncate(const char *s) {\n  return s[0];\n}\n",
        );
        let log = "#1 0x5558cafacf21 in tracker_utf8_truncate /work/meson/../../src/tinysparql/src/common/tracker-utils.c:2:14\n";
        let wins = extract_stack_trace_context(&dir, log);
        assert!(
            wins.iter()
                .any(|w| w.contains("STACK FRAME FILE: src/common/tracker-utils.c")),
            "{wins:?}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sanitizer_crash_excerpt_skips_long_warning_prefix_and_shadow_map() {
        let prefix = "Warn, T0: Invalid path: ../LWO/file.lwo\n".repeat(300);
        let core = "==701==ERROR: AddressSanitizer: heap-use-after-free on address 0x1234\n#0 0x10 in foo /src/a.cpp:42\n";
        let shadow = "Shadow bytes around the buggy address:\n  0x0c06: fd fd fd\n";
        let full = format!("{prefix}{core}{shadow}");
        let excerpt = extract_sanitizer_crash_excerpt(&full, 4_500);
        assert!(excerpt.contains("ERROR: AddressSanitizer: heap-use-after-free"), "{excerpt}");
        assert!(excerpt.contains("#0 0x10 in foo"), "{excerpt}");
        assert!(!excerpt.contains("Shadow bytes around the buggy address:"), "{excerpt}");
    }

    #[test]
    fn build_error_context_includes_enclosing_function_signature_for_deep_errors() {
        let dir = std::env::temp_dir().join(format!("fdai-cg-build-ctx-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(dir.join("pkg"));
        let mut src = String::from(
            "int decode_image(const uint8_t* raw_buf, size_t raw_len) {\n  size_t total_bytes = raw_len;\n",
        );
        for i in 0..45 {
            src.push_str(&format!("  int v{i} = {i};\n"));
        }
        src.push_str("  return (int)undeclared_var;\n}\n");
        let _ = fs::write(dir.join("pkg/img.cc"), &src);
        let err_out = "/src/pkg/img.cc:48:15: error: use of undeclared identifier 'undeclared_var'\n";
        let ctx = extract_build_error_context(&dir, err_out);
        assert!(ctx.contains("Enclosing function signature & locals"), "{ctx}");
        assert!(ctx.contains("int decode_image(const uint8_t* raw_buf, size_t raw_len)"), "{ctx}");
        assert!(ctx.contains("size_t total_bytes = raw_len;"), "{ctx}");
        assert!(ctx.contains("return (int)undeclared_var;"), "{ctx}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_patches_that_modify_only_fuzzer_harness_files() {
        let harness_only = "--- a/miniz/tests/zip_fuzzer.c\n+++ b/miniz/tests/zip_fuzzer.c\n@@ -1 +1 @@\n-a\n+b\n";
        assert!(patch_only_modifies_fuzzer_harness(harness_only));
        let lib_fix = "--- a/miniz/miniz_zip.c\n+++ b/miniz/miniz_zip.c\n@@ -1 +1 @@\n-a\n+b\n";
        assert!(!patch_only_modifies_fuzzer_harness(lib_fix));
        let mixed = format!("{harness_only}{lib_fix}");
        assert!(!patch_only_modifies_fuzzer_harness(&mixed));
    }

    #[test]
    fn resolves_amalgamated_build_stack_frame_to_canonical_source_via_symbol() {
        let base = std::env::temp_dir().join(format!("fdai-cg-amalg-sym-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let _ = fs::create_dir_all(&base);
        let _ = fs::write(
            base.join("miniz_zip.c"),
            "int helper(void) { return 0; }\nint mz_zip_reader_extract_to_callback(int x) {\n    return x;\n}\n",
        );
        let log = "#2 0x55eae5a1190f in mz_zip_reader_extract_to_callback /src/miniz/build/amalgamation/miniz.c:4756:25\n";
        let windows = extract_stack_trace_context(&base, log);
        assert!(
            windows.iter().any(|w| w.contains("miniz_zip.c") && w.contains("mz_zip_reader_extract_to_callback")),
            "expected canonical miniz_zip.c resolved from amalgamated build path: {windows:?}"
        );
        let bad_diff = "--- a/foo.c\n+++ b/foo.c\n@@ -10,99 +10,99 @@\n int x = 1;\n-int y = 2;\n+int y = 3;\n+int z = 4;\n";
        let fixed = recount_unified_diff_hunks(bad_diff);
        assert!(fixed.contains("@@ -10,2 +10,3 @@"), "{fixed}");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn resolves_parent_dir_paths_safely_and_disambiguates_duplicate_old_str_near_crash_line() {
        let base = std::env::temp_dir().join(format!("fdai-cg-rel-disamb-{}", std::process::id()));
        let orig = base.join("orig");
        let sb = base.join("sb");
        let _ = fs::remove_dir_all(&base);
        let _ = fs::create_dir_all(orig.join("libspng/spng"));
        let _ = fs::create_dir_all(sb.join("libspng/spng"));
        let mut src = String::from("int f1(int *p) {\n    if (!p) return -1;\n    return *p;\n}\n");
        for i in 0..30 {
            src.push_str(&format!("int pad_{i}(void) {{ return {i}; }}\n"));
        }
        src.push_str("int f2(int *p) {\n    if (!p) return -1;\n    return *p;\n}\n");
        let _ = fs::write(orig.join("libspng/spng/spng.c"), &src);
        let _ = fs::write(sb.join("libspng/spng/spng.c"), &src);

        // Meson/CMake out-of-tree `../spng/spng.c` and `/src/build/../../src/libspng/spng/spng.c` resolve safely,
        // while traversal outside root is still rejected.
        assert_eq!(
            resolve_rel_path_within_root(&sb, "../spng/spng.c").as_deref(),
            Some("libspng/spng/spng.c")
        );
        assert_eq!(
            resolve_rel_path_within_root(&sb, "/src/build/../../src/libspng/spng/spng.c").as_deref(),
            Some("libspng/spng/spng.c")
        );
        assert!(resolve_rel_path_within_root(&sb, "../../../etc/passwd").is_none());

        // Duplicate `old_str` block at lines 2-3 and lines 36-37: crash hint at line 36 disambiguates f2!
        let hints = extract_crash_line_hints("#0 0x1 in f2 ../spng/spng.c:36:12\n");
        let edits = vec![FileReplacement {
            path: String::from("../spng/spng.c"),
            old_str: String::from("  if (!p) return -1;\n  return *p;"),
            new_str: String::from("    if (!p) return 0;\n    return *p;"),
        }];
        let patch_out = base.join("fix.patch");
        let res = apply_file_edits_and_generate_patch_with_hints(&orig, &sb, &edits, &patch_out, &hints);
        assert!(res.is_ok(), "disambiguated edit should succeed: {res:?}");
        let patched = fs::read_to_string(sb.join("libspng/spng/spng.c")).unwrap();
        assert!(patched.contains("int f1(int *p) {\n    if (!p) return -1;"));
        assert!(patched.contains("int f2(int *p) {\n    if (!p) return 0;"));
        let _ = fs::remove_dir_all(&base);
    }
}
