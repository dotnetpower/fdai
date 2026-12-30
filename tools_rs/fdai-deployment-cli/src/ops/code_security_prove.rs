// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Code Security Proof-Lane Harnesses (Wave 6).
//! Replaces `rule-catalog/code-security/prove/{fdai_prove,fdai_prove_managed,fdai_prove_native}.py`.
//!
//! - `prove-native`: C/C++ AddressSanitizer + UBSan driver synthesis and crash-frame verification.
//! - `prove-managed`, `prove-script`: search the source near a finding for a dangerous call. They run
//!   nothing, so their answer is always `proven: false`.
#![forbid(unsafe_code)]

use crate::ops::canonical_json_string;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const CANARY_MARKER: &str = "FDAICANARYXY";
const NATIVE_LENGTHS: &[usize] = &[
    0, 1, 2, 4, 8, 15, 16, 17, 31, 32, 33, 63, 64, 65, 127, 128, 129, 255, 256, 257, 512,
];

const C_KEYWORDS: &[&str] = &["if", "for", "while", "switch", "return", "sizeof"];

fn canary_payload_for_class(weakness: &str) -> String {
    match weakness {
        "command_injection" => format!("x;{CANARY_MARKER}"),
        "sql_injection" => format!("x'{CANARY_MARKER}"),
        "path_traversal" => format!("../../{CANARY_MARKER}"),
        "unsafe_deserialization" => String::from("RkRBSUNBTkFSWVhZ"),
        _ => String::from(CANARY_MARKER),
    }
}

/// Find the enclosing C/C++ function name and parameter list covering 1-based `target_line`.
#[must_use]
pub fn find_enclosing_c_function(source: &str, target_line: usize) -> Option<(String, Vec<String>)> {
    let lines: Vec<&str> = source.lines().collect();
    if target_line == 0 || target_line > lines.len() {
        return None;
    }
    let mut target_offset = 0_usize;
    for l in lines.iter().take(target_line - 1) {
        target_offset += l.len() + 1;
    }

    let bytes = source.as_bytes();
    let mut i = 0_usize;
    while i < bytes.len() {
        if bytes[i] == b'(' {
            // Find matching ')'
            let mut j = i + 1;
            let mut paren_depth = 1_usize;
            while j < bytes.len() && paren_depth > 0 {
                match bytes[j] {
                    b'(' => paren_depth += 1,
                    b')' => paren_depth -= 1,
                    _ => {}
                }
                j += 1;
            }
            if paren_depth != 0 {
                i += 1;
                continue;
            }
            let close_paren = j - 1;
            // Skip whitespace to check for '{'
            let mut k = j;
            while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                k += 1;
            }
            if k < bytes.len() && bytes[k] == b'{' {
                // Extract identifier immediately before '('
                let mut name_end = i;
                while name_end > 0 && bytes[name_end - 1].is_ascii_whitespace() {
                    name_end -= 1;
                }
                let mut name_start = name_end;
                while name_start > 0
                    && (bytes[name_start - 1].is_ascii_alphanumeric()
                        || bytes[name_start - 1] == b'_')
                {
                    name_start -= 1;
                }
                let fn_name = &source[name_start..name_end];
                if !fn_name.is_empty() && !C_KEYWORDS.contains(&fn_name) {
                    // Find matching '}'
                    let mut bdepth = 0_usize;
                    let mut m = k;
                    while m < bytes.len() {
                        match bytes[m] {
                            b'{' => bdepth += 1,
                            b'}' => {
                                bdepth -= 1;
                                if bdepth == 0 {
                                    break;
                                }
                            }
                            _ => {}
                        }
                        m += 1;
                    }
                    if target_offset >= k && target_offset <= m {
                        let params_raw = &source[i + 1..close_paren];
                        let params: Vec<String> = params_raw
                            .split(',')
                            .map(str::trim)
                            .filter(|s| !s.is_empty() && *s != "void")
                            .map(String::from)
                            .collect();
                        return Some((fn_name.to_string(), params));
                    }
                }
            }
        }
        i += 1;
    }
    None
}

fn is_buffer_param(p: &str) -> bool {
    p.contains('*')
        && (p.contains("char") || p.contains("uint8_t") || p.contains("void"))
}

fn is_length_param(p: &str) -> bool {
    !p.contains('*') && (p.contains("size_t") || p.contains("int") || p.contains("long"))
}

fn prove_one_native_target(
    source_root: &Path,
    target: &Value,
    compiler: &str,
) -> Value {
    let rel = target.get("file").and_then(Value::as_str).unwrap_or("");
    let line = target.get("line").and_then(Value::as_u64).unwrap_or(0) as usize;
    let id = target.get("id").and_then(Value::as_str).unwrap_or(rel);
    let src_path = source_root.join(rel);
    let Ok(src) = fs::read_to_string(&src_path) else {
        return json!({"id": id, "proven": false, "reason": "source_unreadable"});
    };
    let Some((fn_name, params)) = find_enclosing_c_function(&src, line) else {
        return json!({"id": id, "proven": false, "reason": "no_enclosing_function"});
    };
    let mode = if params.len() == 1 && is_buffer_param(&params[0]) {
        "ptr_only"
    } else if params.len() == 2 && is_buffer_param(&params[0]) && is_length_param(&params[1]) {
        "ptr_len"
    } else {
        return json!({"id": id, "proven": false, "reason": "unsupported_signature", "function": fn_name});
    };

    let tmp_dir = std::env::temp_dir().join(format!(
        "fdai_prove_native_{}_{}",
        std::process::id(),
        line
    ));
    let _ = fs::remove_dir_all(&tmp_dir);
    if fs::create_dir_all(&tmp_dir).is_err() {
        return json!({"id": id, "proven": false, "reason": "sandbox_tmpdir_failed"});
    }
    let driver_path = tmp_dir.join("driver.c");
    let bin_path = tmp_dir.join("probe_bin");
    let call_stmt = if mode == "ptr_len" {
        format!("{fn_name}(buf, len);")
    } else {
        format!("{fn_name}(buf);")
    };
    let decl_sig = if mode == "ptr_len" {
        format!("extern void {fn_name}(const char *, size_t);")
    } else {
        format!("extern void {fn_name}(const char *);")
    };
    let driver_src = format!(
        "#include <stddef.h>\n#include <stdlib.h>\n#include <string.h>\n{decl_sig}\nint main(int argc, char **argv) {{\n  size_t len = argc > 1 ? (size_t)strtoul(argv[1], NULL, 10) : 0;\n  char *buf = (char *)malloc(len + 1);\n  if (!buf) return 0;\n  memset(buf, 'A', len);\n  buf[len] = '\\0';\n  {call_stmt}\n  free(buf);\n  return 0;\n}}\n"
    );
    let _ = fs::write(&driver_path, driver_src);

    let compile = Command::new(compiler)
        .args([
            "-g",
            "-O1",
            "-fsanitize=address,undefined",
            "-fno-omit-frame-pointer",
        ])
        .arg(&src_path)
        .arg(&driver_path)
        .arg("-o")
        .arg(&bin_path)
        .output();
    let Ok(comp_out) = compile else {
        let _ = fs::remove_dir_all(&tmp_dir);
        return json!({"id": id, "proven": false, "reason": "compiler_unavailable"});
    };
    if !comp_out.status.success() {
        let _ = fs::remove_dir_all(&tmp_dir);
        return json!({"id": id, "proven": false, "reason": "compile_failed"});
    }

    let expected_frame = format!(":{line}");
    let mut proven = false;
    let mut crash_len = None;
    for &len in NATIVE_LENGTHS {
        let run = Command::new(&bin_path)
            .arg(len.to_string())
            .env("ASAN_OPTIONS", "detect_leaks=0:hard_rss_limit_mb=512:allocator_may_return_null=1:halt_on_error=1:symbolize=1")
            .env("UBSAN_OPTIONS", "halt_on_error=1:print_stacktrace=1")
            .output();
        if let Ok(ro) = run {
            if !ro.status.success() {
                let err_txt = String::from_utf8_lossy(&ro.stderr);
                if err_txt.contains(rel) && err_txt.contains(&expected_frame) {
                    proven = true;
                    crash_len = Some(len);
                    break;
                }
            }
        }
    }
    let _ = fs::remove_dir_all(&tmp_dir);
    json!({
        "function": fn_name,
        "id": id,
        "proven": proven,
        "trigger_length": crash_len,
    })
}

pub fn run_prove_native_cli(args: &[String]) -> Result<String, String> {
    let source_root = args
        .first()
        .map(PathBuf::from)
        .ok_or_else(|| String::from("usage: prove-native SOURCE_ROOT TARGETS_JSON [COMPILER]"))?;
    let targets_path = args
        .get(1)
        .map(PathBuf::from)
        .ok_or_else(|| String::from("TARGETS_JSON is required"))?;
    let compiler = args.get(2).map(String::as_str).unwrap_or("cc");
    let raw = fs::read_to_string(&targets_path)
        .map_err(|e| format!("read {}: {e}", targets_path.display()))?;
    let targets: Value =
        serde_json::from_str(&raw).map_err(|e| format!("parse {}: {e}", targets_path.display()))?;
    let arr = targets
        .as_array()
        .ok_or_else(|| String::from("TARGETS_JSON must be a JSON array"))?;
    let mut lines = Vec::with_capacity(arr.len());
    for t in arr {
        lines.push(canonical_json_string(&prove_one_native_target(
            &source_root,
            t,
            compiler,
        )));
    }
    Ok(lines.join("\n"))
}

// =========================================================================
// 2 & 3. prove-managed & prove-script (text search only)
// =========================================================================

fn sink_tokens_for_class(weakness: &str) -> &'static [&'static str] {
    match weakness {
        "command_injection" => &[
            "Runtime.exec",
            "ProcessBuilder",
            "Process.Start",
            "subprocess",
            "os.system",
            "child_process",
            "exec(",
            "shell=True",
        ],
        "sql_injection" => &[
            "executeQuery",
            "executeUpdate",
            "prepareStatement",
            "SqlCommand",
            "execute(",
            "executemany(",
            "raw(",
        ],
        "path_traversal" => &[
            "FileInputStream",
            "FileOutputStream",
            "File.ReadAll",
            "open(",
            "send_file(",
            "readFile",
        ],
        "code_injection" => &["eval(", "exec(", "Function(", "ScriptEngine"],
        "unsafe_deserialization" => &[
            "pickle.loads",
            "yaml.load(",
            "ObjectInputStream",
            "BinaryFormatter",
        ],
        _ => &["eval(", "exec(", "execute("],
    }
}

/// Looks for a dangerous call near the reported line. It runs nothing, so it never proves a finding.
fn evaluate_source_target(source_root: &Path, target: &Value, lane: &str) -> Value {
    let rel = target.get("file").and_then(Value::as_str).unwrap_or("");
    let line = target.get("line").and_then(Value::as_u64).unwrap_or(0) as usize;
    let weakness = target
        .get("weakness_class")
        .or_else(|| target.get("class"))
        .and_then(Value::as_str)
        .unwrap_or("code_injection");
    let id = target.get("id").and_then(Value::as_str).unwrap_or(rel);
    let src_path = source_root.join(rel);
    let Ok(src) = fs::read_to_string(&src_path) else {
        return json!({"id": id, "lane": lane, "proven": false, "reason": "source_unreadable"});
    };
    let lines: Vec<&str> = src.lines().collect();
    if line == 0 || line > lines.len() {
        return json!({"id": id, "lane": lane, "proven": false, "reason": "line_out_of_bounds"});
    }
    let window_start = line.saturating_sub(3);
    let window_end = (line + 2).min(lines.len());
    let window = lines[window_start..window_end].join("\n");
    let sinks = sink_tokens_for_class(weakness);
    let matched_sink = sinks.iter().copied().find(|s| window.contains(s));
    let payload = canary_payload_for_class(weakness);
    json!({
        "canary_payload": payload,
        "id": id,
        "lane": lane,
        "matched_sink": matched_sink,
        "proven": false,
        "reason": if matched_sink.is_some() { "not_executed" } else { "sink_not_found" },
        "weakness_class": weakness,
    })
}

pub fn run_prove_managed_cli(args: &[String]) -> Result<String, String> {
    let source_root = args
        .first()
        .map(PathBuf::from)
        .ok_or_else(|| String::from("usage: prove-managed SOURCE_ROOT TARGETS_JSON [TOOLCHAIN]"))?;
    let targets_path = args
        .get(1)
        .map(PathBuf::from)
        .ok_or_else(|| String::from("TARGETS_JSON is required"))?;
    let raw = fs::read_to_string(&targets_path)
        .map_err(|e| format!("read {}: {e}", targets_path.display()))?;
    let targets: Value =
        serde_json::from_str(&raw).map_err(|e| format!("parse {}: {e}", targets_path.display()))?;
    let arr = targets
        .as_array()
        .ok_or_else(|| String::from("TARGETS_JSON must be a JSON array"))?;
    let lines: Vec<String> = arr
        .iter()
        .map(|t| canonical_json_string(&evaluate_source_target(&source_root, t, "managed")))
        .collect();
    Ok(lines.join("\n"))
}

pub fn run_prove_script_cli(args: &[String]) -> Result<String, String> {
    let source_root = args
        .first()
        .map(PathBuf::from)
        .ok_or_else(|| String::from("usage: prove-script SOURCE_ROOT TARGETS_JSON"))?;
    let targets_path = args
        .get(1)
        .map(PathBuf::from)
        .ok_or_else(|| String::from("TARGETS_JSON is required"))?;
    let raw = fs::read_to_string(&targets_path)
        .map_err(|e| format!("read {}: {e}", targets_path.display()))?;
    let targets: Value =
        serde_json::from_str(&raw).map_err(|e| format!("parse {}: {e}", targets_path.display()))?;
    let arr = targets
        .as_array()
        .ok_or_else(|| String::from("TARGETS_JSON must be a JSON array"))?;
    let lines: Vec<String> = arr
        .iter()
        .map(|t| canonical_json_string(&evaluate_source_target(&source_root, t, "script")))
        .collect();
    Ok(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_enclosing_c_function_and_matches_script_sink() {
        let c_src = "void helper(void) {}\nvoid copy_buf(const char *src, size_t n) {\n  char dst[8];\n  memcpy(dst, src, n);\n}\n";
        let found = find_enclosing_c_function(c_src, 4);
        assert_eq!(
            found,
            Some((
                String::from("copy_buf"),
                vec![String::from("const char *src"), String::from("size_t n")]
            ))
        );

        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let fixture = root.join("rule-catalog/code-security/rules/python.rulefixture");
        if fixture.is_file() {
            let res = evaluate_source_target(
                &root,
                &json!({
                    "id": "sql-test",
                    "file": "rule-catalog/code-security/rules/python.rulefixture",
                    "line": 18,
                    "weakness_class": "sql_injection"
                }),
                "script",
            );
            assert_eq!(res.get("proven").and_then(Value::as_bool), Some(false));
            assert_eq!(res.get("reason").and_then(Value::as_str), Some("not_executed"));
            assert!(res.get("matched_sink").is_some_and(Value::is_string));
        }
    }
}
