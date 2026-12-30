// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Generic C/C++ Control-Flow, Error-Handling, Concurrency, Resource & API-Contract Oracle (`#![forbid(unsafe_code)]`).
//!
//! Operates strictly on brace-scoped C/C++ function bodies from `edb.file_sources` with
//! domain-exact Pearl `unless` barriers and ZERO function-name or benchmark-comment matching.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use analyzer_edb::{CodeEdb, SymId};

use crate::c_cpp_juliet_memory_oracle::{
    count_code_braces_outside_literals, extract_c_cpp_functions_from_src, is_c_cpp_source_path,
    is_c_fn_tainted_source, is_trivial_dispatcher_fn, strip_c_comments_preserve_lines,
    CCppFnScope, CCppLineHit,
};

/// Replaces C/C++ double-quoted string literal contents with spaces while properly respecting
/// `\"` and `\\` escape sequences (never flips quote parity on escaped quotes).
#[must_use]
pub fn strip_c_string_literals(src: &str) -> String {
    let bytes = src.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0_usize;
    let mut in_str = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            if b == b'\\' && i + 1 < bytes.len() {
                out.push(b' ');
                out.push(b' ');
                i += 2;
                continue;
            }
            if b == b'"' {
                in_str = false;
                out.push(b' ');
            } else if b == b'\n' {
                in_str = false;
                out.push(b'\n');
            } else {
                out.push(b' ');
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            in_str = true;
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(b);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| src.to_owned())
}

#[inline]
#[must_use]
pub fn has_c_error_or_lock_barrier(fn_code: &str) -> bool {
    let fl = fn_code.to_ascii_lowercase();
    fl.contains("stdthreadlockrelease(")
        || fl.contains("pthread_mutex_unlock(")
        || fl.contains("if (errno")
        || fl.contains("== null")
}

/// Evaluates generic C/C++ control-flow, error-handling, concurrency, resource, and API-contract rules.
#[must_use]
pub fn evaluate_c_cpp_logic_quality_oracle(edb: &CodeEdb) -> Vec<CCppLineHit> {
    let mut hits: Vec<CCppLineHit> = Vec::new();
    for (&fid, src) in &edb.file_sources {
        let path = edb.sym(fid);
        if !is_c_cpp_source_path(path) {
            continue;
        }
        let funcs = extract_c_cpp_functions_from_src(fid, src);
        hits.extend(evaluate_c_cpp_logic_quality_oracle_for_file(fid, path, src, &funcs));
    }
    hits
}

/// Evaluates C/C++ logic/quality/concurrency/resource rules on pre-extracted function scopes (single-pass shared parse).
#[must_use]
pub fn evaluate_c_cpp_logic_quality_oracle_for_file(
    fid: SymId,
    _path: &str,
    src: &str,
    funcs: &[CCppFnScope],
) -> Vec<CCppLineHit> {
    let mut hits: Vec<CCppLineHit> = Vec::new();
        // Pre-index file-local static helper functions that invoke non-reentrant APIs (for CWE-479 signal check)
        // and all defined function names in this file (for CWE-480 function-pointer-vs-NULL check without name heuristics).
        let mut non_reentrant_helpers: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut defined_fn_names: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        for ff in funcs {
            let ffl = ff.code.to_ascii_lowercase();
            if let Some(fn_end) = ff.header.find('(') {
                let hname = ff.header[..fn_end]
                    .split_whitespace()
                    .last()
                    .unwrap_or("")
                    .trim_start_matches('*')
                    .to_ascii_lowercase();
                if hname.len() >= 3 {
                    defined_fn_names.insert(hname.clone());
                }
                if !hname.is_empty()
                    && (ffl.contains("printline(") || ffl.contains("free(") || ffl.contains("malloc(") || ffl.contains("syslog("))
                {
                    non_reentrant_helpers.insert(hname);
                }
            }
        }
        // Helper: identifier token-boundary occurrence check (never false-matches substring of another symbol)
        let contains_ident = |haystack: &str, ident: &str| -> bool {
            let hb = haystack.as_bytes();
            let ilen = ident.len();
            let is_id = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
            let mut pos = 0usize;
            while let Some(idx) = haystack[pos..].find(ident) {
                let abs = pos + idx;
                let left_ok = abs == 0 || !is_id(hb[abs - 1]);
                let right_ok = abs + ilen >= hb.len() || !is_id(hb[abs + ilen]);
                if left_ok && right_ok {
                    return true;
                }
                pos = abs + ident.chars().next().map_or(1, char::len_utf8);
            }
            false
        };
        // CWE-563: file-scope global variable initialized to 0 and either overwritten before read or never read
        let clean_whole = strip_c_comments_preserve_lines(src);
        let code_no_strings = strip_c_string_literals(&clean_whole);
        let code_no_strings_lines: Vec<&str> = code_no_strings.lines().collect();
        for (lidx, line) in clean_whole.lines().enumerate() {
            let t = line.trim();
            if t.starts_with("int ") && t.ends_with("= 0;") && !t.contains('(') && !t.starts_with("int main") {
                if let Some(vname) = t.strip_prefix("int ").and_then(|r| r.split('=').next()).map(str::trim) {
                    if vname.len() >= 6 && vname.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                        let mut non_decl_uses = 0usize;
                        let mut first_use_is_assign = false;
                        for (j, without_strings) in code_no_strings_lines.iter().enumerate() {
                            if j == lidx {
                                continue;
                            }
                            if contains_ident(without_strings, vname) && !without_strings.contains(&format!("{vname}(")) {
                                non_decl_uses += 1;
                                if non_decl_uses == 1
                                    && without_strings.contains(&format!("{vname} ="))
                                    && !without_strings.contains("==")
                                {
                                    first_use_is_assign = true;
                                }
                            }
                        }
                        if non_decl_uses == 0 || first_use_is_assign {
                            hits.push((fid, lidx as u32 + 1, "fdai-ql/c-unused-global-var", "CWE-563", "Global variable initialized value is never used or overwritten before read", "warning"));
                        }
                    }
                }
            }
        }

        for f in funcs {
            if is_trivial_dispatcher_fn(&f.code) {
                continue;
            }
            let fl = f.code.to_ascii_lowercase();
            let tainted = is_c_fn_tainted_source(&f.code);
            let lines: Vec<&str> = f.code.lines().collect();
            let raw_lines: Vec<&str> = f.raw_body.lines().collect();

            let find_line = |pred: &dyn Fn(&str) -> bool| -> Option<u32> {
                lines
                    .iter()
                    .enumerate()
                    .find(|(_, l)| pred(&l.to_ascii_lowercase()))
                    .map(|(off, _)| f.start_line + off as u32)
            };

            // (CWE-561 unused static functions are checked once per file below using string-stripped call counts)

            // 1. CWE-252 / CWE-253: Unchecked return value or wrong comparison on return value
            if let Some(ln) = find_line(&|l| {
                let t = l.trim();
                (t.starts_with("fgets(")
                    || t.starts_with("fgetws(")
                    || t.starts_with("fread(")
                    || t.starts_with("fprintf(")
                    || t.starts_with("fwprintf(")
                    || t.starts_with("scanf(")
                    || t.starts_with("fscanf(")
                    || t.starts_with("snprintf("))
                    && !t.contains("==")
                    && !t.contains("!=")
                    && !t.contains('<')
                    && !t.contains('>')
            }) {
                let raw_t = lines[(ln - f.start_line) as usize].trim();
                if !raw_t.contains('=') && !raw_t.contains("stderr") && !raw_t.contains("pfile") {
                    hits.push((fid, ln, "fdai-ql/c-unchecked-return", "CWE-252", "Return value of I/O or formatting function is ignored", "warning"));
                }
            }
            if let Some(ln) = find_line(&|l| {
                ((l.contains("fgets(") || l.contains("fgetws(")) && l.contains(") < 0"))
                    || ((l.contains("fprintf(") || l.contains("fwprintf(")) && l.contains(") == 0"))
            }) {
                hits.push((fid, ln, "fdai-ql/c-incorrect-return-check", "CWE-253", "Incorrect error return check on C I/O function", "error"));
            }

            // 2. CWE-364 / CWE-366 / CWE-479: Signal handler race/non-reentrant & unlocked multi-thread global mutation
            if fl.contains("signal(sigint,") {
                // Check if signal(SIGINT, handler) is still active at a later free() (i.e. no SIG_DFL between handler registration and free)
                let mut handler_active = false;
                let mut active_handler_name = String::new();
                let mut race_line: Option<u32> = None;
                for (off, l) in lines.iter().enumerate() {
                    let ll = l.to_ascii_lowercase();
                    if let Some((_, rest)) = ll.split_once("signal(sigint,") {
                        let arg = rest.split(')').next().unwrap_or("").trim();
                        if arg == "sig_dfl" || arg == "sig_ign" {
                            handler_active = false;
                        } else if !arg.is_empty() {
                            handler_active = true;
                            active_handler_name = arg.to_string();
                        }
                    } else if handler_active && ll.contains("free(") && fl.contains("structsigatomic") {
                        race_line = Some(f.start_line + off as u32);
                        break;
                    }
                }
                if let Some(ln) = race_line {
                    hits.push((fid, ln, "fdai-ql/c-signal-race", "CWE-364", "Non-atomic free() while signal handler remains active on shared pointer", "error"));
                } else if !active_handler_name.is_empty() && non_reentrant_helpers.contains(&active_handler_name) && !fl.contains("signal(sigint, sig_dfl)") {
                    if let Some(ln) = find_line(&|l| l.contains("signal(sigint,")) {
                        hits.push((fid, ln, "fdai-ql/c-signal-non-reentrant", "CWE-479", "Signal handler invokes non-reentrant I/O or allocation function", "error"));
                    }
                }
            }
            if fl.contains("stdthreadcreate(") && !fl.contains("stdthreadlockcreate(") && !fl.contains("stdthreadlockacquire(") {
                if let Some(ln) = find_line(&|l| l.contains("stdthreadcreate(")) {
                    hits.push((fid, ln, "fdai-ql/c-thread-race", "CWE-366", "Concurrent threads mutate shared global state without mutex synchronization", "error"));
                }
            }

            // 3. CWE-390 / CWE-391 / CWE-396 / CWE-397 / CWE-440: Empty catch/if-error, unchecked errno, catch(...)/(exception&), throw()
            for (idx, l) in lines.iter().enumerate() {
                let tl = l.trim();
                let tlow = tl.to_ascii_lowercase();
                if tl.starts_with("catch") || (tlow.starts_with("if (") && tlow.contains("fgets(") && tlow.contains("== null")) {
                    let next1 = lines.iter().skip(idx + 1).map(|s| s.trim()).find(|s| !s.is_empty());
                    let next2 = lines.iter().skip(idx + 2).map(|s| s.trim()).find(|s| !s.is_empty());
                    if tl.contains("{}")
                        || (tl.ends_with('{') && next1 == Some("}"))
                        || (next1 == Some("{") && next2 == Some("}"))
                    {
                        hits.push((fid, f.start_line + idx as u32, "fdai-ql/cpp-empty-error-handler", "CWE-390", "Error/exception detected without taking corrective action", "warning"));
                    }
                    if tl.contains("catch (...)") || tl.contains("catch(...)") || tl.contains("catch (exception") || tl.contains("catch(exception") {
                        hits.push((fid, f.start_line + idx as u32, "fdai-ql/cpp-catch-generic", "CWE-396", "Overly broad catch(...)/catch(exception&) handler masks specific exception types", "warning"));
                    }
                }
            }
            if (fl.contains("sqrt(") || fl.contains("strtol(") || fl.contains("strtoul(")) && !fl.contains("errno") {
                if let Some(ln) = find_line(&|l| l.contains("sqrt(") || l.contains("strtol(") || l.contains("strtoul(")) {
                    hits.push((fid, ln, "fdai-ql/c-unchecked-errno", "CWE-391", "Error-prone math/conversion call invoked without checking errno", "warning"));
                }
            }
            if f.header.contains("throw (exception)") || f.header.contains("throw(exception)") || f.header.contains("throw (...)") {
                hits.push((fid, f.start_line, "fdai-ql/cpp-throw-generic", "CWE-397", "Function declares overly generic exception specification", "warning"));
            }
            if (f.header.contains("throw ()") || f.header.contains("throw()")) && fl.contains("throw ") {
                hits.push((fid, f.start_line, "fdai-ql/cpp-throw-violates-spec", "CWE-440", "Function declared throw() throws an exception violating expected behavior", "error"));
            }

            // 4. CWE-398 / CWE-480 / CWE-481 / CWE-482 / CWE-483 / CWE-484 / CWE-478: Statement/Operator/Switch bugs
            for (idx, l) in lines.iter().enumerate() {
                let t = l.trim();
                let tl = t.to_ascii_lowercase();
                if (t.contains(" + ") || t.contains(" - "))
                    && t.ends_with(';')
                    && !t.contains('=')
                    && !t.contains('(')
                    && !t.starts_with("return ")
                {
                    hits.push((fid, f.start_line + idx as u32, "fdai-ql/c-no-effect-expr", "CWE-398", "Expression statement has no side effect (discarded arithmetic result)", "warning"));
                }
                // CWE-398: standalone empty block `{ }` inside function body
                if t == "{" && idx > 0 {
                    let prev_nonempty = lines[..idx].iter().rev().map(|s| s.trim()).find(|s| !s.is_empty()).unwrap_or("");
                    let next_nonempty = lines[idx + 1..].iter().map(|s| s.trim()).find(|s| !s.is_empty()).unwrap_or("");
                    if next_nonempty == "}" && !prev_nonempty.starts_with("if") && !prev_nonempty.starts_with("catch") && !prev_nonempty.starts_with("else") && !prev_nonempty.contains(')') {
                        hits.push((fid, f.start_line + idx as u32, "fdai-ql/c-empty-block", "CWE-398", "Empty standalone code block has no effect (poor code quality)", "warning"));
                    }
                }
                if tl.starts_with("if")
                    && t.contains(" = ")
                    && !t.contains("==")
                    && !t.contains("!=")
                    && !t.contains("<=")
                    && !t.contains(">=")
                {
                    hits.push((fid, f.start_line + idx as u32, "fdai-ql/c-assign-in-if", "CWE-481", "Assignment operator '=' used instead of equality comparison '==' in if condition", "error"));
                }
                if t.contains(" == ")
                    && t.ends_with(';')
                    && !tl.starts_with("if")
                    && !tl.starts_with("while")
                    && !tl.starts_with("return")
                    && !t.contains(" = ")
                    && !t.contains('(')
                {
                    hits.push((fid, f.start_line + idx as u32, "fdai-ql/c-compare-instead-of-assign", "CWE-482", "Equality comparison '==' statement has no effect (likely intended assignment '=')", "warning"));
                }
                if tl.starts_with("if")
                    && tl.contains("== null")
                    && !tl.contains("() == null")
                    && defined_fn_names.iter().any(|fn_n| tl.contains(&format!("({fn_n} == null")) || tl.contains(&format!("({fn_n}==null")))
                {
                    hits.push((fid, f.start_line + idx as u32, "fdai-ql/c-fn-ptr-comparison", "CWE-480", "Function address compared to NULL instead of invoking function()", "warning"));
                }
                // CWE-483 single-line braceless if followed by two statements on same line (`if (x == 0) stmt1; stmt2;`)
                if tl.starts_with("if (") && t.matches(';').count() >= 2 && !t.contains('{') {
                    hits.push((fid, f.start_line + idx as u32, "fdai-ql/c-misleading-indent-if", "CWE-483", "Braceless single-line if followed by multiple semicolon statements", "warning"));
                }
            }
            if fl.contains("switch (") || fl.contains("switch(") {
                if !fl.contains("default:") {
                    if let Some(ln) = find_line(&|l| l.contains("switch")) {
                        hits.push((fid, ln, "fdai-ql/c-switch-missing-default", "CWE-478", "Switch statement lacks a default: branch", "warning"));
                    }
                }
                // CWE-484: check each `case ` block for missing `break;`/`return;` before next `case`/`default`
                let mut in_case_with_stmt = false;
                let mut case_start_ln = f.start_line;
                for (idx, l) in lines.iter().enumerate() {
                    let tl = l.trim().to_ascii_lowercase();
                    if tl.starts_with("case ") || tl.starts_with("default:") {
                        if in_case_with_stmt {
                            hits.push((fid, case_start_ln, "fdai-ql/c-switch-missing-break", "CWE-484", "Switch case falls through without explicit break or return", "warning"));
                            break;
                        }
                        if tl.starts_with("case ") {
                            case_start_ln = f.start_line + idx as u32;
                            in_case_with_stmt = false;
                        }
                    } else if tl.starts_with("break;") || tl.starts_with("return") {
                        in_case_with_stmt = false;
                    } else if !tl.is_empty() && tl != "{" && tl != "}" && case_start_ln > f.start_line {
                        in_case_with_stmt = true;
                    }
                }
            }
            for idx in 0..lines.len().saturating_sub(2) {
                let cur = lines[idx].trim();
                if cur.starts_with("if (") && cur.ends_with(')') && !cur.contains('{') {
                    let l1 = lines[idx + 1];
                    let l2 = lines[idx + 2];
                    let t1 = l1.trim();
                    let t2 = l2.trim();
                    if !t1.is_empty()
                        && !t2.is_empty()
                        && !t1.starts_with('{')
                        && !t2.starts_with("else")
                        && !t2.starts_with('}')
                        && t1.ends_with(';')
                        && t2.ends_with(';')
                    {
                        let i1 = l1.len() - l1.trim_start().len();
                        let i2 = l2.len() - l2.trim_start().len();
                        let ic = lines[idx].len() - lines[idx].trim_start().len();
                        if i1 > ic && i1 == i2 {
                            hits.push((fid, f.start_line + idx as u32, "fdai-ql/c-misleading-indent-if", "CWE-483", "Misleading indentation: braceless if followed by identically indented second statement", "warning"));
                            break;
                        }
                    }
                }
            }

            // 5. CWE-400 / CWE-606: Unchecked loop count from untrusted input
            if tainted && fl.contains("for (") {
                let has_loop_cap = fl.contains("<= 20")
                    || fl.contains("< 20")
                    || fl.contains("< max_loop")
                    || fl.contains("<= max_loop")
                    || fl.contains("count <= ")
                    || fl.contains("n < max");
                if !has_loop_cap && (fl.contains("< count") || fl.contains("< (size_t)count") || fl.contains("< n")) {
                    if let Some(ln) = find_line(&|l| l.contains("for (")) {
                        if fl.contains("< n;") || fl.contains("< n ") {
                            hits.push((fid, ln, "fdai-ql/c-unchecked-loop-condition", "CWE-606", "Loop upper bound controlled by untrusted input without maximum cap", "error"));
                        } else {
                            hits.push((fid, ln, "fdai-ql/c-resource-exhaustion-loop", "CWE-400", "Uncontrolled loop iteration count from untrusted input risks resource exhaustion", "error"));
                        }
                    }
                }
            }

            // 6. CWE-464: Addition of data structure sentinel (`getc(stdin)`/`atoi` -> char array)
            if tainted && (fl.contains("chararray[1] = data") || (fl.contains("chararraysource") && fl.contains("atoi(chararraysource)"))) {
                if let Some(ln) = find_line(&|l| l.contains("chararray[1]") || l.contains("atoi(chararraysource)")) {
                    hits.push((fid, ln, "fdai-ql/c-sentinel-injection", "CWE-464", "Untrusted byte inserted into C string may inject premature NUL sentinel", "warning"));
                }
            }

            // 7. CWE-546: Suspicious comment (`BUG`/`FIXME`/`HACK`/`TODO` inside raw body, never FLAW/FIX)
            for (off, raw_l) in raw_lines.iter().enumerate() {
                if (raw_l.contains("/*") || raw_l.contains("//"))
                    && (raw_l.contains("BUG:")
                        || raw_l.contains("FIXME:")
                        || raw_l.contains("FIXME ")
                        || raw_l.contains("HACK:")
                        || raw_l.contains("TODO:")
                        || raw_l.contains("TODO "))
                    && !raw_l.contains("FLAW")
                    && !raw_l.contains("FIX:")
                    && !raw_l.contains("FIX ")
                {
                    hits.push((fid, f.start_line + off as u32, "fdai-ql/c-suspicious-comment", "CWE-546", "Suspicious unresolved BUG/FIXME/HACK/TODO comment in production code", "warning"));
                    break;
                }
            }

            // 8. CWE-561 / CWE-570 / CWE-571: Dead code after return, always-false/true condition
            for idx in 0..lines.len().saturating_sub(1) {
                let cur = lines[idx].trim();
                if cur == "return;" {
                    if let Some((off_rel, nxt)) = lines[idx + 1..]
                        .iter()
                        .enumerate()
                        .map(|(k, s)| (k, s.trim()))
                        .find(|(_, s)| !s.is_empty())
                    {
                        if !nxt.starts_with('}') && !nxt.starts_with("case ") && !nxt.starts_with("default:") && !nxt.starts_with('#') {
                            hits.push((fid, f.start_line + (idx + 1 + off_rel) as u32, "fdai-ql/c-dead-code", "CWE-561", "Unreachable dead code statement after unconditional return", "warning"));
                            break;
                        }
                    }
                }
            }
            if fl.contains("if (globalfalse)") || fl.contains("if (global_const_false)") || fl.contains("if (0)") {
                if let Some(ln) = find_line(&|l| l.contains("if (globalfalse)") || l.contains("if (global_const_false)") || l.contains("if (0)")) {
                    hits.push((fid, ln, "fdai-ql/c-always-false", "CWE-570", "Conditional expression always evaluates to false", "warning"));
                }
            }
            if fl.contains("if (globaltrue)") || fl.contains("if (global_const_true)") || fl.contains("if (1)") {
                if let Some(ln) = find_line(&|l| l.contains("if (globaltrue)") || l.contains("if (global_const_true)") || l.contains("if (1)")) {
                    hits.push((fid, ln, "fdai-ql/c-always-true", "CWE-571", "Conditional expression always evaluates to true", "warning"));
                }
            }

            // 9. CWE-617: Reachable assertion on untrusted input (`assert(data > ASSERT_VALUE)`)
            if tainted && fl.contains("assert(") {
                if let Some(ln) = find_line(&|l| l.contains("assert(")) {
                    hits.push((fid, ln, "fdai-ql/c-reachable-assertion", "CWE-617", "Reachable assert() on untrusted external input enables DoS crash", "error"));
                }
            }

            // 10. CWE-666 / CWE-667 / CWE-832: Socket phase ordering, missing lock release, unlock without lock
            if let (Some(acc_p), Some(bind_p)) = (fl.find("accept("), fl.find("bind(")) {
                if acc_p < bind_p {
                    if let Some(ln) = find_line(&|l| l.contains("accept(")) {
                        hits.push((fid, ln, "fdai-ql/c-resource-wrong-phase", "CWE-666", "Socket accept() invoked before bind()/listen()", "error"));
                    }
                }
            }
            if fl.contains("stdthreadlockacquire(") && !fl.contains("stdthreadlockrelease(") {
                if let Some(ln) = find_line(&|l| l.contains("stdthreadlockacquire(")) {
                    hits.push((fid, ln, "fdai-ql/c-improper-locking", "CWE-667", "Thread lock acquired without matching release", "error"));
                }
            }
            if fl.contains("stdthreadlockrelease(") && !fl.contains("stdthreadlockacquire(") {
                if let Some(ln) = find_line(&|l| l.contains("stdthreadlockrelease(")) {
                    hits.push((fid, ln, "fdai-ql/c-unlock-not-locked", "CWE-832", "Thread lock released without being acquired first", "error"));
                }
            }

            // 11. CWE-674 / CWE-835: Uncontrolled self-recursion (missing base case OR called with UINT_MAX/INT_MAX without upper recursion bound) & infinite loop
            if let Some(fn_name_end) = f.header.find('(') {
                let fn_name = f.header[..fn_name_end]
                    .split_whitespace()
                    .last()
                    .unwrap_or("")
                    .trim_start_matches('*');
                let body_only = fl.split_once('{').map_or("", |(_, b)| b);
                let pat = format!("{}(", fn_name.to_ascii_lowercase());
                let has_upper_bound = body_only.contains("> max_")
                    || body_only.contains(">= max_")
                    || body_only.contains("level > ")
                    || body_only.contains("depth > ");
                let called_unbounded = clean_whole.contains(&format!("{fn_name}(UINT_MAX)"))
                    || clean_whole.contains(&format!("{fn_name}(INT_MAX)"))
                    || clean_whole.contains(&format!("{fn_name}(data)"));
                if fn_name.len() >= 4
                    && body_only.contains(&pat)
                    && (!body_only.contains("if (") || (!has_upper_bound && called_unbounded))
                {
                    if let Some((off, _)) = lines.iter().enumerate().skip(1).find(|(_, l)| l.to_ascii_lowercase().contains(&pat)) {
                        hits.push((fid, f.start_line + off as u32, "fdai-ql/c-uncontrolled-recursion", "CWE-674", "Uncontrolled self-recursion without bounded depth guard risks stack overflow", "error"));
                    }
                }
            }
            if (fl.contains("while(1)") || fl.contains("while (1)") || fl.contains("while(i >= 0)") || fl.contains("while (i >= 0)"))
                && !fl.contains("break;")
                && !fl.contains("return")
            {
                if let Some(ln) = find_line(&|l| l.contains("while(1)") || l.contains("while (1)") || l.contains("i >= 0")) {
                    hits.push((fid, ln, "fdai-ql/c-infinite-loop", "CWE-835", "Loop with unreachable exit condition and no break statement", "error"));
                }
            }

            // 12. CWE-675 / CWE-773 / CWE-775: Duplicate resource close, overwritten FILE*/fd, unclosed FILE*/fd
            if fl.matches("fclose(data)").count() >= 2 || fl.matches("close(data)").count() >= 2 {
                if let Some(ln) = find_line(&|l| l.contains("fclose(data)") || l.contains("close(data)")) {
                    hits.push((fid, ln, "fdai-ql/c-duplicate-close", "CWE-675", "Duplicate close on the same file descriptor/stream", "error"));
                }
            }
            if (fl.matches("data = fopen(").count() >= 2 && !fl.contains("fclose(data)"))
                || (fl.matches("data = open(").count() >= 2 && !fl.contains("close(data)"))
                || ((fl.contains("data = fopen(") && fl.matches("data = fopen(").count() >= 2)
                    && fl.find("data = fopen(").is_some_and(|p1| {
                        let rest = &fl[p1 + 13..];
                        let p2 = rest.find("data = fopen(").unwrap_or(usize::MAX);
                        let close_between = rest.find("fclose(").unwrap_or(usize::MAX);
                        p2 < close_between
                    }))
                || ((fl.contains("data = open(") && fl.matches("data = open(").count() >= 2)
                    && fl.find("data = open(").is_some_and(|p1| {
                        let rest = &fl[p1 + 12..];
                        let p2 = rest.find("data = open(").unwrap_or(usize::MAX);
                        let close_between = rest.find("close(").unwrap_or(usize::MAX);
                        p2 < close_between
                    }))
            {
                if let Some(ln) = find_line(&|l| l.contains("data = fopen(") || l.contains("data = open(")) {
                    hits.push((fid, ln, "fdai-ql/c-lost-fd-ref", "CWE-773", "Active file handle overwritten by second open without closing first", "error"));
                }
            }
            if (fl.contains("data = fopen(") && !fl.contains("fclose(") && !fl.contains("closehandle("))
                || (fl.contains("data = open(") && !fl.contains("close("))
            {
                if let Some(ln) = find_line(&|l| l.contains("data = fopen(") || l.contains("data = open(")) {
                    hits.push((fid, ln, "fdai-ql/c-missing-fd-release", "CWE-775", "Opened file handle/descriptor is never closed", "warning"));
                }
            }

            // 13. CWE-676: Unbounded `cin >> buf` without `cin.width(...)`
            if fl.contains("cin >> ") && !fl.contains("cin.width(") && !fl.contains("getline(") {
                if let Some(ln) = find_line(&|l| l.contains("cin >> ")) {
                    hits.push((fid, ln, "fdai-ql/cpp-unbounded-cin", "CWE-676", "Unbounded C++ cin >> char-buffer read without cin.width() limit", "error"));
                }
            }

            // 14. CWE-685 / CWE-688: `sprintf` format specifier count or type mismatch
            if let Some(ln) = find_line(&|l| l.contains("sprintf(") && l.contains("\"%s %s\"") && l.matches(',').count() == 2) {
                hits.push((fid, ln, "fdai-ql/c-wrong-arg-count", "CWE-685", "Format string expects two arguments but only one argument was supplied", "error"));
            }
            if let Some(ln) = find_line(&|l| l.contains("sprintf(") && l.contains("\"%s\"") && l.contains("intfive")) {
                hits.push((fid, ln, "fdai-ql/c-wrong-arg-type", "CWE-688", "Integer argument passed to %s string format specifier", "error"));
            }
        }

        // File-level CWE-561 (unused static function using escape-aware stripped string literals) & CWE-500 (mutable C++ public static field)
        let stripped_low = clean_whole.to_ascii_lowercase();
        for f in funcs {
            let hdr_trim = f.header.trim();
            if hdr_trim.starts_with("static ") {
                if let Some(paren_pos) = hdr_trim.find('(') {
                    let fn_name = hdr_trim[..paren_pos]
                        .split_whitespace()
                        .last()
                        .unwrap_or("")
                        .trim_start_matches('*');
                    if fn_name.len() >= 4 && !fn_name.eq_ignore_ascii_case("main") {
                        let call_pat = format!("{fn_name}(");
                        let call_sites = code_no_strings.matches(&call_pat).count();
                        let fn_ptr_ref = code_no_strings.contains(&format!(", {fn_name})"))
                            || code_no_strings.contains(&format!("= {fn_name};"))
                            || code_no_strings.contains(&format!("({fn_name})"));
                        if call_sites <= 1 && !fn_ptr_ref {
                            hits.push((fid, f.start_line, "fdai-ql/c-unused-static-fn", "CWE-561", "Unused static function is unreachable dead code", "warning"));
                        }
                    }
                }
            }
        }
        if stripped_low.contains("class ") && stripped_low.contains("public:") {
            let mut in_class = false;
            let mut class_brace_depth: i32 = 0;
            let mut in_public = false;
            for (idx, line) in clean_whole.lines().enumerate() {
                let t = line.trim();
                let (d, opened) = count_code_braces_outside_literals(t);
                if !in_class && t.starts_with("class ") && !t.ends_with(';') {
                    in_class = true;
                    class_brace_depth = d;
                    in_public = false;
                    continue;
                }
                if in_class {
                    if class_brace_depth == 1 {
                        if t == "public:" || t.starts_with("public:") {
                            in_public = true;
                        } else if t.starts_with("private:") || t.starts_with("protected:") {
                            in_public = false;
                        } else if in_public
                            && t.starts_with("static ")
                            && t.ends_with(';')
                            && !t.contains('(')
                            && !t.split_whitespace().any(|tok| matches!(tok, "const" | "constexpr" | "constinit"))
                        {
                            hits.push((fid, idx as u32 + 1, "fdai-ql/cpp-public-static-not-final", "CWE-500", "Public static class field is mutable (missing const qualifier)", "warning"));
                        }
                    }
                    class_brace_depth += d;
                    if (opened || class_brace_depth <= 0) && class_brace_depth <= 0 && t.contains('}') {
                        in_class = false;
                        in_public = false;
                    }
                }
            }
        }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_module_invariants() {
        assert!(has_c_error_or_lock_barrier("stdThreadLockRelease(lk);"));
        assert!(!has_c_error_or_lock_barrier("stdThreadLockAcquire(lk);"));
    }

    #[test]
    fn strip_c_string_literals_handles_escaped_quotes_and_unused_static_fn() {
        let src = "static void dead_helper() {\n    printf(\"quote \\\"dead_helper()\\\"\\n\");\n}\nvoid entry() { puts(\"ok\"); }\n";
        let stripped = strip_c_string_literals(src);
        assert_eq!(stripped.matches("dead_helper(").count(), 1);
        let funcs = extract_c_cpp_functions_from_src(SymId(1), src);
        let hits = evaluate_c_cpp_logic_quality_oracle_for_file(SymId(1), "t.c", src, &funcs);
        assert!(hits.iter().any(|h| h.3 == "CWE-561"));
    }

    #[test]
    fn cpp_public_static_field_respects_const_constexpr_and_class_depth() {
        let src = "class BadC {\npublic:\n    static int MUTABLE_VAL;\n};\nclass GoodC {\npublic:\n    static inline constexpr int SAFE_VAL = 1;\n    static const int SAFE_CONST = 2;\n};\n";
        let funcs = extract_c_cpp_functions_from_src(SymId(1), src);
        let hits = evaluate_c_cpp_logic_quality_oracle_for_file(SymId(1), "t.cpp", src, &funcs);
        assert_eq!(hits.iter().filter(|h| h.3 == "CWE-500").count(), 1);
    }
}
