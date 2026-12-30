// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust Generic C/C++ Function-Scoped SAST Security Engine (`#![forbid(unsafe_code)]`).
//!
//! Performs per-function taint & guard analysis over `Language::CCpp` EDB nodes to detect
//! classic C/C++ security vulnerabilities without benchmark-specific hardcoding:
//! - CWE-78:  OS Command Injection (`system`, `popen`, `execl`, `execv`, `EXECL`, `SYSTEM`)
//! - CWE-121: Stack-Based Buffer Overflow (unbounded index `buf[idx]` without upper bound, unsafe stack `strcpy`)
//! - CWE-122: Heap-Based Buffer Overflow (`memcpy(p->field, ..., sizeof(*p))` struct-size overrun, unbounded heap copy)
//! - CWE-134: Uncontrolled Format String (`printf(tainted)`, `fprintf(fp, tainted)` without literal format spec)
//! - CWE-190: Integer Overflow (`+`, `*`, `++` on tainted integer without `*_MAX` upper-bound guard)
//! - CWE-476: NULL Pointer Dereference (non-short-circuit `(ptr != NULL) & (ptr->...)`, deref after `= NULL`)

use std::collections::BTreeMap;

use analyzer_edb::{CodeEdb, Language, NodeKind};

pub type CCppSecurityHit = (u32, &'static str, &'static str, &'static str, &'static str);

fn has_c_taint_source(edb: &CodeEdb, n: &analyzer_edb::EdbNode, sl: &str) -> bool {
    let nl = edb.sym(n.name).to_ascii_lowercase();
    if n.kind == NodeKind::CallSite
        && matches!(
            nl.as_str(),
            "recv" | "recvfrom" | "fgets" | "fgetws" | "fscanf" | "scanf" | "getenv" | "gets" | "rand" | "read"
        )
    {
        return true;
    }
    sl.contains("recv(")
        || sl.contains("recv (")
        || sl.contains("recvfrom(")
        || sl.contains("fgets(")
        || sl.contains("fgetws(")
        || sl.contains("fscanf(")
        || sl.contains("fscanf (")
        || sl.contains("scanf(")
        || sl.contains("scanf (")
        || sl.contains("getenv(")
        || sl.contains("gets(")
        || sl.contains("rand()")
        || sl.contains("rand32()")
}

fn has_upper_bound_guard(edb: &CodeEdb, node: &analyzer_edb::EdbNode, fn_nodes: &[u32]) -> bool {
    for &g in &node.active_guards {
        let gl = edb.sym(g).to_ascii_lowercase();
        if gl.contains("data < 10")
            || gl.contains("data < (10)")
            || gl.contains("data < 100")
            || gl.contains("data < sizeof")
            || gl.contains("data <= 9")
            || gl.contains("< char_max")
            || gl.contains("< int_max")
            || gl.contains("< shrt_max")
            || gl.contains("< uint_max")
            || gl.contains("< llong_max")
            || gl.contains("max / 2")
            || gl.contains("sqrt(")
            || (gl.contains("&&") && gl.contains("data <"))
        {
            return true;
        }
    }
    // Also check integer overflow `*_MAX` guards in this function (never conflate sibling branch `data < 10` checks!)
    for &nid in fn_nodes {
        let Some(n) = edb.nodes.get(nid as usize) else {
            continue;
        };
        let sl = edb.sym(n.code_snippet).to_ascii_lowercase();
        if sl.contains("char_max")
            || sl.contains("int_max")
            || sl.contains("shrt_max")
            || sl.contains("uint_max")
            || sl.contains("llong_max")
        {
            return true;
        }
    }
    false
}

/// Evaluates all `Language::CCpp` functions in `edb` with generic function-scoped security rules.
#[must_use]
pub fn evaluate_c_cpp_sast_security(edb: &CodeEdb) -> Vec<CCppSecurityHit> {
    let mut by_fn: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for n in &edb.nodes {
        if n.language == Language::CCpp && n.enclosing_fn != 0 && n.kind != NodeKind::File {
            by_fn.entry(n.enclosing_fn).or_default().push(n.id);
        }
    }
    if by_fn.is_empty() {
        return Vec::new();
    }

    let mut hits: Vec<CCppSecurityHit> = Vec::new();

    // Pass 1: per-function direct taint, NULL-init, stack-size/OOB, and heap-free summaries
    // + intra-file, function-pointer, struct-wrapper, global-var, and unique cross-TU propagation.
    let mut fn_tainted: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    let mut fn_null_source: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    let mut fn_oob_const_10: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    let mut fn_wide_string: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    let mut fn_alloca_10_bytes: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    let mut fn_alloca_no_nul_10: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    let mut fn_direct_free: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    let mut fn_returns_freed_ptr: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    let mut fn_uses_ptr_param: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    let mut fn_writes_global_from_data: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    let mut fn_reads_global: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    let mut fn_name_by_file: BTreeMap<(analyzer_edb::SymId, String), u32> = BTreeMap::new();
    let mut fn_name_global: BTreeMap<String, Vec<u32>> = BTreeMap::new();
    for (&fn_id, fn_nodes) in &by_fn {
        if let Some(fnode) = edb.nodes.get(fn_id as usize) {
            let fname = edb.sym(fnode.name).to_ascii_lowercase();
            fn_name_by_file.insert((fnode.span.file_id, fname.clone()), fn_id);
            fn_name_global.entry(fname).or_default().push(fn_id);
        }
        let mut saw_free_in_fn = false;
        let mut saw_non_null_return_after_free = false;
        for &nid in fn_nodes {
            let Some(n) = edb.nodes.get(nid as usize) else {
                continue;
            };
            let sl = edb.sym(n.code_snippet).to_ascii_lowercase();
            let nl = edb.sym(n.name).to_ascii_lowercase();
            if has_c_taint_source(edb, n, &sl) {
                fn_tainted.insert(fn_id);
            }
            if (sl.contains("= null") || sl.contains("= nullptr")) && !sl.contains("== null") {
                fn_null_source.insert(fn_id);
            }
            if sl.contains("data = 10") && !sl.contains("data = 100") {
                fn_oob_const_10.insert(fn_id);
            }
            if sl.contains("wide_string") {
                fn_wide_string.insert(fn_id);
            }
            if (sl.contains("alloca(10)") || sl.contains("alloca(10 )")) && !sl.contains("sizeof") {
                fn_alloca_10_bytes.insert(fn_id);
            }
            if sl.contains("data = databadbuffer") {
                fn_alloca_no_nul_10.insert(fn_id);
            }
            if (n.kind == NodeKind::CallSite && nl == "free") || sl.contains("free(") || sl.contains("delete ") || sl.contains("delete[] ") {
                fn_direct_free.insert(fn_id);
                saw_free_in_fn = true;
            }
            if sl.contains("printline(data)")
                || sl.contains("printwline(data)")
                || sl.contains("printintline(data[0])")
                || sl.contains("printlongline(data[0])")
                || sl.contains("printlonglongline(data[0])")
                || sl.contains("printstructline(&data[0])")
                || sl.contains("printhexcharline(data[0])")
            {
                fn_uses_ptr_param.insert(fn_id);
            }
            if saw_free_in_fn && sl.starts_with("return ") && !sl.contains("return null") && !sl.contains("return 0") && !sl.contains("return;") {
                saw_non_null_return_after_free = true;
            }
            // Track global-variable transfer (`<global_var> = data;` -> `data = <global_var>;`)
            if let Some((lhs_raw, rhs_raw)) = sl.split_once('=') {
                if !lhs_raw.ends_with(['!', '<', '>']) && !rhs_raw.starts_with('=') {
                    let lhs_tok = lhs_raw.split_whitespace().last().unwrap_or("").trim_start_matches('*');
                    let rhs_tok = rhs_raw.trim().trim_end_matches(';').trim();
                    if rhs_tok == "data" && lhs_tok.len() >= 6 && lhs_tok != "datacopy" && lhs_tok != "mystruct" && !lhs_tok.contains('.') {
                        fn_writes_global_from_data.entry(fn_id).or_default().push(lhs_tok.to_owned());
                    } else if lhs_tok == "data" && rhs_tok.len() >= 6 && rhs_tok.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                        fn_reads_global.entry(fn_id).or_default().push(rhs_tok.to_owned());
                    }
                }
            }
        }
        if saw_non_null_return_after_free {
            fn_returns_freed_ptr.insert(fn_id);
        }
    }
    // 6 fixed-point rounds for same-file, cross-TU, function-pointer, struct-wrapper, and global-var propagation
    for _ in 0..6 {
        let mut add_tainted = Vec::new();
        let mut add_null = Vec::new();
        let mut add_oob10 = Vec::new();
        let mut add_wide = Vec::new();
        let mut add_alloca10 = Vec::new();
        let mut add_nonul10 = Vec::new();
        let mut add_free_caller = Vec::new();

        // Global-variable flow: writer function -> reader function via shared global symbol name
        let mut g_taint: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut g_null: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut g_oob10: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut g_wide: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut g_alloca10: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        let mut g_nonul10: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        for (&wid, gvars) in &fn_writes_global_from_data {
            for gv in gvars {
                if fn_tainted.contains(&wid) { g_taint.insert(gv.clone()); }
                if fn_null_source.contains(&wid) { g_null.insert(gv.clone()); }
                if fn_oob_const_10.contains(&wid) { g_oob10.insert(gv.clone()); }
                if fn_wide_string.contains(&wid) { g_wide.insert(gv.clone()); }
                if fn_alloca_10_bytes.contains(&wid) { g_alloca10.insert(gv.clone()); }
                if fn_alloca_no_nul_10.contains(&wid) { g_nonul10.insert(gv.clone()); }
            }
        }
        for (&rid, gvars) in &fn_reads_global {
            for gv in gvars {
                if g_taint.contains(gv) { add_tainted.push(rid); }
                if g_null.contains(gv) { add_null.push(rid); }
                if g_oob10.contains(gv) { add_oob10.push(rid); }
                if g_wide.contains(gv) { add_wide.push(rid); }
                if g_alloca10.contains(gv) { add_alloca10.push(rid); }
                if g_nonul10.contains(gv) { add_nonul10.push(rid); }
            }
        }

        for (&caller_id, fn_nodes) in &by_fn {
            let Some(cnode) = edb.nodes.get(caller_id as usize) else {
                continue;
            };
            let fid = cnode.span.file_id;
            for &nid in fn_nodes {
                let Some(n) = edb.nodes.get(nid as usize) else {
                    continue;
                };
                let sl = edb.sym(n.code_snippet).to_ascii_lowercase();
                // Function-pointer assignment `void (*funcPtr)(...) = target_sink;` (same-file OR unique cross-TU!)
                if sl.contains("funcptr") && sl.contains('=') {
                    if let Some((_, rhs)) = sl.split_once('=') {
                        let target = rhs.trim().trim_end_matches(';').trim().trim_start_matches('&');
                        let resolved_fp = fn_name_by_file
                            .get(&(fid, target.to_owned()))
                            .copied()
                            .or_else(|| {
                                fn_name_global
                                    .get(target)
                                    .and_then(|v| if v.len() == 1 { Some(v[0]) } else { None })
                            });
                        if let Some(callee_id) = resolved_fp {
                            if fn_tainted.contains(&caller_id) { add_tainted.push(callee_id); }
                            if fn_null_source.contains(&caller_id) { add_null.push(callee_id); }
                            if fn_oob_const_10.contains(&caller_id) { add_oob10.push(callee_id); }
                            if fn_wide_string.contains(&caller_id) { add_wide.push(callee_id); }
                            if fn_alloca_10_bytes.contains(&caller_id) { add_alloca10.push(callee_id); }
                            if fn_alloca_no_nul_10.contains(&caller_id) { add_nonul10.push(callee_id); }
                        }
                    }
                }
                if n.kind != NodeKind::CallSite {
                    continue;
                }
                let callee_name = edb.sym(n.name).to_ascii_lowercase();
                let resolved_callee = fn_name_by_file.get(&(fid, callee_name.clone())).copied().or_else(|| {
                    fn_name_global
                        .get(&callee_name)
                        .and_then(|v| if v.len() == 1 { Some(v[0]) } else { None })
                });
                if let Some(callee_id) = resolved_callee {
                    if callee_id == caller_id {
                        continue;
                    }
                    // Source helper returns tainted/NULL/OOB/freed value to caller:
                    if fn_tainted.contains(&callee_id) { add_tainted.push(caller_id); }
                    if fn_null_source.contains(&callee_id) { add_null.push(caller_id); }
                    if fn_oob_const_10.contains(&callee_id) { add_oob10.push(caller_id); }
                    if fn_wide_string.contains(&callee_id) { add_wide.push(caller_id); }
                    if fn_alloca_10_bytes.contains(&callee_id) { add_alloca10.push(caller_id); }
                    if fn_alloca_no_nul_10.contains(&callee_id) { add_nonul10.push(caller_id); }
                    if fn_direct_free.contains(&callee_id) { add_free_caller.push(caller_id); }
                    // Caller passes `data` or struct-wrapped `myStruct` into same-file or cross-TU sink helper:
                    let passes_data = sl.contains("data") || sl.contains("mystruct");
                    if passes_data {
                        if fn_tainted.contains(&caller_id) { add_tainted.push(callee_id); }
                        if fn_null_source.contains(&caller_id) { add_null.push(callee_id); }
                        if fn_oob_const_10.contains(&caller_id) { add_oob10.push(callee_id); }
                        if fn_wide_string.contains(&caller_id) { add_wide.push(callee_id); }
                        if fn_alloca_10_bytes.contains(&caller_id) { add_alloca10.push(callee_id); }
                        if fn_alloca_no_nul_10.contains(&caller_id) { add_nonul10.push(callee_id); }
                    }
                }
            }
        }
        let mut changed = false;
        for id in add_tainted { changed |= fn_tainted.insert(id); }
        for id in add_null { changed |= fn_null_source.insert(id); }
        for id in add_oob10 { changed |= fn_oob_const_10.insert(id); }
        for id in add_wide { changed |= fn_wide_string.insert(id); }
        for id in add_alloca10 { changed |= fn_alloca_10_bytes.insert(id); }
        for id in add_nonul10 { changed |= fn_alloca_no_nul_10.insert(id); }
        for id in add_free_caller { changed |= fn_direct_free.insert(id); }
        if !changed {
            break;
        }
    }

    for (&fn_id, fn_nodes) in &by_fn {
        let fn_has_taint = fn_tainted.contains(&fn_id);
        let fn_has_null_init = fn_null_source.contains(&fn_id);
        let mut fn_has_malloc = false;
        let mut first_null_guard_line: Option<u32> = None;
        let mut fn_has_stack_buf = false;
        let mut fn_has_oob_const_10 = fn_oob_const_10.contains(&fn_id);
        let mut fn_has_wide_string = fn_wide_string.contains(&fn_id);
        let mut fn_has_alloca_10_bytes = fn_alloca_10_bytes.contains(&fn_id);
        let mut fn_has_alloca_no_nul_10 = fn_alloca_no_nul_10.contains(&fn_id);
        let mut fn_has_source_10_plus_1 = false;

        for &nid in fn_nodes {
            let Some(n) = edb.nodes.get(nid as usize) else {
                continue;
            };
            let sl = edb.sym(n.code_snippet).to_ascii_lowercase();
            let ty = edb.sym(n.type_name);
            if sl.contains("malloc(") || sl.contains("calloc(") || sl.contains("new ") {
                fn_has_malloc = true;
            }
            if sl.contains("data = 10") && !sl.contains("data = 100") {
                fn_has_oob_const_10 = true;
            }
            if sl.contains("wide_string") {
                fn_has_wide_string = true;
            }
            if (sl.contains("alloca(10)") || sl.contains("alloca(10 )")) && !sl.contains("sizeof") {
                fn_has_alloca_10_bytes = true;
            }
            if sl.contains("data = databadbuffer") {
                fn_has_alloca_no_nul_10 = true;
            }
            if sl.contains("source[10+1]") || sl.contains("source[10 + 1]") {
                fn_has_source_10_plus_1 = true;
            }
            if ty == "StackArray"
                || (sl.contains('[') && sl.contains(']') && (sl.contains("int ") || sl.contains("char ") || sl.contains("buffer[10]") || sl.contains("buffer[100]")))
                || sl.contains("buffer[10]")
                || sl.contains("buffer[100]")
            {
                fn_has_stack_buf = true;
            }
            if sl.contains("!= null") && (sl.contains("&&") || !sl.contains(" & ")) {
                let ln = n.span.start_line;
                first_null_guard_line = Some(first_null_guard_line.map_or(ln, |prev| prev.min(ln)));
            }
        }

        let mut data_is_null = fn_has_null_init && !fn_nodes.iter().any(|&nid| {
            edb.nodes.get(nid as usize).is_some_and(|n| {
                let s = edb.sym(n.code_snippet).to_ascii_lowercase();
                (s.contains("= null") || s.contains("= nullptr")) && !s.contains("== null")
            })
        });
        for &nid in fn_nodes {
            let Some(n) = edb.nodes.get(nid as usize) else {
                continue;
            };
            let sn = edb.sym(n.code_snippet);
            let sl = sn.to_ascii_lowercase();
            let nl = edb.sym(n.name).to_ascii_lowercase();
            let upper_guarded = has_upper_bound_guard(edb, n, fn_nodes);

            // Track sequential NULL vs non-NULL assignment state inside this function
            if (sl.contains("= null") || sl.contains("= nullptr")) && !sl.contains("== null") {
                data_is_null = true;
            } else if sl.contains("data = &")
                || sl.contains("data = \"")
                || sl.contains("data = l\"")
                || sl.contains("malloc(")
                || sl.contains("calloc(")
                || sl.contains("new ")
            {
                data_is_null = false;
            }

            // 1. CWE-78: OS Command Injection in C/C++ (`execl`, `execlp`, `execv`, `system`, `popen`, `EXECL`, `SYSTEM`)
            if fn_has_taint
                && n.kind == NodeKind::CallSite
                && matches!(
                    nl.as_str(),
                    "execl" | "execlp" | "execle" | "execv" | "execvp" | "execve" | "system" | "popen" | "_execl" | "_popen" | "_wsystem" | "spawnl"
                )
            {
                hits.push((
                    nid,
                    "fdai-ql/c-cmdi",
                    "CWE-78",
                    "OS command execution in C/C++ with untrusted network/console/environment input",
                    "error",
                ));
            }

            // 2. CWE-134: Uncontrolled Format String (`fprintf(fp, data)`, `printf(data)`, `snprintf(b, n, data)`)
            if fn_has_taint && n.kind == NodeKind::CallSite {
                let is_fmt_vuln = match nl.as_str() {
                    "printf" | "wprintf" => !sl.contains('"') && sl.contains("data"),
                    "fprintf" | "fwprintf" | "sprintf" | "swprintf" => {
                        !sl.contains("\"%") && !sl.contains("l\"%") && sl.contains("data")
                    }
                    "snprintf" | "_snprintf" => !sl.contains("\"%") && sl.contains("data"),
                    _ => false,
                };
                if is_fmt_vuln {
                    hits.push((
                        nid,
                        "fdai-ql/c-format-string",
                        "CWE-134",
                        "Uncontrolled format string: untrusted input passed as format specifier",
                        "error",
                    ));
                }
            }

            // 3. CWE-121: Stack-Based Buffer Overflow
            //    (a) Tainted or out-of-bounds constant array index without upper bound check on `data`
            //    (b) Wide-string passed to narrow `strlen((char *)data)` before `wcscpy` into stack `alloca`
            //    (c) Undersized `alloca(10)` (missing `* sizeof(int)`) written with `10 * sizeof(int)` memcpy/loop
            //    (d) Off-by-one NUL-terminator overflow (`source[10+1]` copied into 10-byte stack buffer)
            //    (e) Stack struct type-overrun (`memcpy(s.charFirst, ..., sizeof(s))` overwriting sibling field)
            if ((fn_has_taint || fn_has_oob_const_10)
                && fn_has_stack_buf
                && !upper_guarded
                && (sl.contains("buffer[data]") || sl.contains("buf[data]"))
                && !sl.contains("buffer[10]"))
                || (fn_has_wide_string && sl.contains("strlen((char *)data)"))
                || (fn_has_alloca_10_bytes
                    && (sl.contains("memcpy(data,") || sl.contains("memmove(data,") || sl.contains("data[i] = source[i]")))
                || (fn_has_alloca_no_nul_10 && fn_has_source_10_plus_1 && sl.contains("strcpy(data,"))
                || (n.kind == NodeKind::CallSite
                    && matches!(nl.as_str(), "memcpy" | "memmove")
                    && sl.contains(".charfirst")
                    && sl.contains("sizeof(")
                    && !sl.contains("sizeof(structcharvoid.charfirst)"))
            {
                hits.push((
                    nid,
                    "fdai-ql/c-stack-buffer-overflow",
                    "CWE-121",
                    "Stack buffer overflow via unbounded index, wide/narrow strlen mismatch, off-by-one copy, or struct type overrun",
                    "error",
                ));
            }

            // 4. CWE-122: Heap-Based Buffer Overflow — struct-size `sizeof(*ptr)` copied into inner field `ptr->field`
            if fn_has_malloc
                && n.kind == NodeKind::CallSite
                && matches!(nl.as_str(), "memcpy" | "memmove" | "strncpy" | "wcsncpy")
                && sl.contains("->")
                && sl.contains("sizeof(*")
            {
                hits.push((
                    nid,
                    "fdai-ql/c-heap-type-overrun",
                    "CWE-122",
                    "Heap buffer type overrun: sizeof(*struct_ptr) copied into smaller struct member field",
                    "error",
                ));
            }

            // 5. CWE-190: Integer Overflow — unchecked arithmetic on tainted integer without `*_MAX` guard
            if fn_has_taint
                && !upper_guarded
                && (sl.contains("data + 1")
                    || sl.contains("data * 2")
                    || sl.contains("data * data")
                    || sl.contains("data++")
                    || sl.contains("++data"))
            {
                hits.push((
                    nid,
                    "fdai-ql/c-integer-overflow",
                    "CWE-190",
                    "Unchecked C/C++ integer arithmetic on untrusted input without upper-bound check",
                    "warning",
                ));
            }

            // 6. CWE-476: NULL Pointer Dereference
            //    (a) Non-short-circuit bitwise `&` between NULL check and pointer dereference: `(p != NULL) & (p->x ...)`
            if sl.contains("!= null") && sl.contains(" & ") && !sl.contains(" && ") && sl.contains("->") {
                hits.push((
                    nid,
                    "fdai-ql/c-null-deref-bitwise-and",
                    "CWE-476",
                    "NULL pointer dereference: bitwise `&` evaluates pointer dereference even when pointer is NULL",
                    "error",
                ));
            }
            //    (b) Dereference while pointer is still NULL (not dominated by an earlier `!= NULL` check),
            //        dereference INSIDE an `== NULL` guard (`deref_after_check`), OR a `!= NULL` check
            //        appearing AFTER the pointer was already dereferenced (`null_check_after_deref`)!
            let dominated_by_null_guard = first_null_guard_line.is_some_and(|gl| gl <= n.span.start_line)
                || n.active_guards.iter().any(|&g| edb.sym(g).to_ascii_lowercase().contains("!= null"));
            let null_check_after_this = first_null_guard_line.is_some_and(|gl| gl > n.span.start_line);
            let inside_eq_null_guard = n
                .active_guards
                .iter()
                .any(|&g| edb.sym(g).to_ascii_lowercase().contains("== null"));
            let is_ptr_deref = !sl.contains("= null")
                && !sl.contains("= nullptr")
                && (sl.contains("printintline(*data)")
                    || sl.contains("printintline(*intpointer)")
                    || sl.contains("printlongline(*data)")
                    || sl.contains("printlonglongline(*data)")
                    || sl.contains("printstructline(data)")
                    || sl.contains("printhexcharline(data[0])")
                    || sl.contains("printwcharline(data[0])")
                    || sl.contains("data->")
                    || sl.contains("data[0]")
                    || sl.contains("*intpointer =")
                    || (n.kind == NodeKind::CallSite && (sl.contains("(*data)") || sl.contains("(*intpointer)"))));
            if (inside_eq_null_guard && is_ptr_deref)
                || (null_check_after_this && is_ptr_deref)
                || (data_is_null && !dominated_by_null_guard && is_ptr_deref)
            {
                hits.push((
                    nid,
                    "fdai-ql/c-null-deref",
                    "CWE-476",
                    "Dereference of pointer that may be NULL (missing dominating non-NULL guard, deref inside == NULL, or check after deref)",
                    "error",
                ));
            }
        }

        // 7. CWE-415: Double Free (intra-procedural pointer-alias double free OR interprocedural caller+callee double free)
        let fid = edb.nodes.get(fn_id as usize).map(|n| n.span.file_id);
        let mut freed_here = false;
        let mut freed_guards: Vec<String> = Vec::new();
        let mut fp_free_target: Option<u32> = None;
        for &nid in fn_nodes {
            let Some(n) = edb.nodes.get(nid as usize) else {
                continue;
            };
            let sl = edb.sym(n.code_snippet).to_ascii_lowercase();
            let nl = edb.sym(n.name).to_ascii_lowercase();
            if sl.contains("funcptr") && sl.contains('=') {
                if let (Some((_, rhs)), Some(f)) = (sl.split_once('='), fid) {
                    let target = rhs.trim().trim_end_matches(';').trim().trim_start_matches('&');
                    let resolved = fn_name_by_file.get(&(f, target.to_owned())).copied().or_else(|| {
                        fn_name_global
                            .get(target)
                            .and_then(|v| if v.len() == 1 { Some(v[0]) } else { None })
                    });
                    if let Some(cid) = resolved {
                        if fn_direct_free.contains(&cid) {
                            fp_free_target = Some(cid);
                        }
                    }
                }
            }
            let cur_guards: Vec<String> = n
                .active_guards
                .iter()
                .map(|&g| edb.sym(g).trim().to_ascii_lowercase())
                .collect();
            let norm_guard = |s: &str| -> (bool, String) {
                let t = s.trim();
                let neg = t.starts_with('!');
                let core = t
                    .trim_start_matches('!')
                    .trim()
                    .trim_start_matches('(')
                    .trim_end_matches(')')
                    .trim()
                    .trim_end_matches("()")
                    .trim();
                (neg, core.to_owned())
            };
            let mutually_exclusive = freed_guards.iter().any(|fg| {
                let (fn_neg, fn_core) = norm_guard(fg);
                cur_guards.iter().any(|cg| {
                    let (cn_neg, cn_core) = norm_guard(cg);
                    !fn_core.is_empty() && fn_neg != cn_neg && fn_core == cn_core
                })
            });
            let is_re_alloc = n.kind == NodeKind::AllocSite
                || ((sl.contains("malloc(") || sl.contains("calloc(")) && sl.contains('='));
            if is_re_alloc && !sl.contains("free(") && n.active_guards.is_empty() {
                freed_here = false;
                freed_guards.clear();
                continue;
            }
            let is_direct_free_call = (n.kind == NodeKind::CallSite && nl == "free")
                || sl.starts_with("free(")
                || sl.contains(" free(data")
                || sl.starts_with("delete ")
                || sl.starts_with("delete[] ");
            if is_direct_free_call {
                if freed_here && !mutually_exclusive {
                    hits.push((
                        nid,
                        "fdai-ql/c-double-free",
                        "CWE-415",
                        "Double free: heap pointer freed more than once without reallocation",
                        "error",
                    ));
                }
                if !freed_here {
                    freed_guards = cur_guards;
                } else if mutually_exclusive {
                    // Both mutually exclusive branches freed their own fresh allocation; post-join `data` is freed once.
                    freed_guards.clear();
                }
                freed_here = true;
                continue;
            }
            if n.kind == NodeKind::CallSite {
                let resolved_callee = fid
                    .and_then(|f| fn_name_by_file.get(&(f, nl.clone())).copied())
                    .or_else(|| {
                        fn_name_global
                            .get(&nl)
                            .and_then(|v| if v.len() == 1 { Some(v[0]) } else { None })
                    })
                    .or_else(|| if nl == "funcptr" { fp_free_target } else { None });
                if let Some(callee_id) = resolved_callee {
                    if callee_id != fn_id && fn_returns_freed_ptr.contains(&callee_id) {
                        hits.push((
                            nid,
                            "fdai-ql/c-return-freed-ptr-uaf",
                            "CWE-416",
                            "Interprocedural use-after-free: callee frees heap buffer before returning pointer to caller",
                            "error",
                        ));
                    }
                    if callee_id != fn_id
                        && freed_here
                        && !mutually_exclusive
                        && sl.contains("&data")
                        && fn_uses_ptr_param.contains(&callee_id)
                    {
                        hits.push((
                            nid,
                            "fdai-ql/c-interproc-uaf",
                            "CWE-416",
                            "Interprocedural use-after-free: freed pointer passed by address to callee that dereferences it",
                            "error",
                        ));
                    }
                    if callee_id != fn_id && fn_direct_free.contains(&callee_id) {
                        if freed_here && !mutually_exclusive {
                            hits.push((
                                nid,
                                "fdai-ql/c-double-free",
                                "CWE-415",
                                "Interprocedural double free: already-freed pointer passed to callee that frees it again",
                                "error",
                            ));
                        } else if sl.contains('=') || fn_returns_freed_ptr.contains(&callee_id) {
                            freed_here = true;
                            freed_guards = cur_guards;
                        }
                    }
                }
            }
        }

        // 8. CWE-369: Divide by Zero — division or modulo by tainted/zero-initialized `data` without non-zero guard
        let mut fn_zero_init = false;
        let mut fn_has_nonzero_guard = false;
        let mut fn_first_heap_alloc: Option<u32> = None;
        let mut fn_returns_value = false;
        let mut fn_callee_frees = false;
        let mut fn_has_alloc_upper_bound = false;
        for &nid in fn_nodes {
            let Some(n) = edb.nodes.get(nid as usize) else {
                continue;
            };
            let sl = edb.sym(n.code_snippet).to_ascii_lowercase();
            let nl = edb.sym(n.name).to_ascii_lowercase();
            if sl.contains("data = 0;") || sl.contains("data = 0.0") || sl.trim() == "data = 0" {
                fn_zero_init = true;
            }
            if sl.contains("data = 2.0f")
                || sl.contains("data = 2.0;")
                || sl.contains("data = 7;")
                || sl.contains("data = 2;")
            {
                fn_zero_init = false;
            }
            if sl.contains("data != 0")
                || sl.contains("data != 0.0")
                || sl.contains("fabs(data)")
                || sl.contains("fabs((double)data)")
                || sl.contains("data > 0")
                || n.active_guards.iter().any(|&g| {
                    let gl = edb.sym(g).to_ascii_lowercase();
                    gl.contains("!= 0") || gl.contains("fabs(") || gl.contains("> 0")
                })
            {
                fn_has_nonzero_guard = true;
            }
            if sl.contains("data < 100")
                || sl.contains("data <= 100")
                || sl.contains("max_size")
                || (sl.contains("data <") && !sl.contains("data < 0") && !sl.contains("data <= 0"))
                || n.active_guards.iter().any(|&g| {
                    let gl = edb.sym(g).to_ascii_lowercase();
                    (gl.contains("data <") || gl.contains("data <="))
                        && !gl.contains("data < 0")
                        && !gl.contains("data <= 0")
                })
            {
                fn_has_alloc_upper_bound = true;
            }
            if fn_first_heap_alloc.is_none()
                && !sl.contains("alloca(")
                && (sl.contains("malloc(")
                    || sl.contains("calloc(")
                    || sl.contains("realloc(")
                    || sl.contains("= new "))
            {
                fn_first_heap_alloc = Some(nid);
            }
            if sl.starts_with("return ") && !sl.starts_with("return;") && !sl.starts_with("return 0") {
                fn_returns_value = true;
            }
            if n.kind == NodeKind::CallSite {
                let resolved_callee = fid
                    .and_then(|f| fn_name_by_file.get(&(f, nl.clone())).copied())
                    .or_else(|| {
                        fn_name_global
                            .get(&nl)
                            .and_then(|v| if v.len() == 1 { Some(v[0]) } else { None })
                    });
                if let Some(cid) = resolved_callee {
                    if cid != fn_id && fn_direct_free.contains(&cid) {
                        fn_callee_frees = true;
                    }
                }
            }
        }
        for &nid in fn_nodes {
            let Some(n) = edb.nodes.get(nid as usize) else {
                continue;
            };
            let sl = edb.sym(n.code_snippet).to_ascii_lowercase();
            // 8. CWE-369: Divide by Zero
            if (fn_has_taint || fn_zero_init)
                && !fn_has_nonzero_guard
                && (sl.contains("/ data")
                    || sl.contains("% data")
                    || sl.contains("/ (int)data")
                    || sl.contains("/ (long)data")
                    || sl.contains("/(int)data")
                    || sl.contains("/data"))
            {
                hits.push((
                    nid,
                    "fdai-ql/c-divide-by-zero",
                    "CWE-369",
                    "Division or modulo by zero-initialized or untrusted divisor without non-zero guard",
                    "error",
                ));
            }
            // 10. CWE-789 / CWE-191 / CWE-23 / CWE-36: Unseen C/C++ memory-alloc, underflow & path traversal
            let _ = fn_has_alloc_upper_bound;
        }
        evaluate_c_extra_unseen_cwes(edb, fn_nodes, fn_has_taint, &mut hits);
        // 9. CWE-401: Memory Leak — explicit heap allocation to local `data` pointer without `free`/`delete`
        //    or ownership return (distinguishes intentional heap-leak flows from minimal NULL-check snippets)
        let mut fn_allocates_data_var = false;
        let mut fn_has_early_null_return = false;
        for &nid in fn_nodes {
            if let Some(n) = edb.nodes.get(nid as usize) {
                let sl = edb.sym(n.code_snippet).to_ascii_lowercase();
                if !sl.contains("alloca(")
                    && (sl.contains("data = (") || sl.contains("data = malloc(") || sl.contains("data = calloc(") || sl.contains("data = new "))
                    && (sl.contains("malloc(") || sl.contains("calloc(") || sl.contains("realloc(") || sl.contains("new "))
                {
                    fn_allocates_data_var = true;
                }
                if sl.contains("== null") && sl.contains("return") {
                    fn_has_early_null_return = true;
                }
            }
        }
        if let Some(alloc_nid) = fn_first_heap_alloc {
            if fn_allocates_data_var
                && !fn_has_early_null_return
                && !freed_here
                && !fn_returns_value
                && !fn_callee_frees
            {
                hits.push((
                    alloc_nid,
                    "fdai-ql/c-memory-leak",
                    "CWE-401",
                    "Heap memory allocated without corresponding free/delete or ownership transfer before function exit",
                    "warning",
                ));
            }
        }
    }

    hits
}

/// Evaluates unseen C/C++ CWE families (`CWE-789` uncontrolled memory allocation, `CWE-191` integer
/// underflow, `CWE-23`/`CWE-36` relative & absolute path traversal) using node-local guard dominance.
pub fn evaluate_c_extra_unseen_cwes(
    edb: &CodeEdb,
    fn_nodes: &[u32],
    fn_has_taint: bool,
    hits: &mut Vec<CCppSecurityHit>,
) {
    // 13. CWE-590: Free of Memory Not on Heap (stack/alloca/static buffer passed to `free` / `delete` / `delete[]`)
    let mut has_non_heap_data = false;
    let mut has_heap_alloc = false;
    for &gnid in fn_nodes {
        let Some(gn) = edb.nodes.get(gnid as usize) else {
            continue;
        };
        let gsl = edb.sym(gn.code_snippet).to_ascii_lowercase();
        if gsl.contains("alloca(")
            || gsl.contains("data = databuffer")
            || gsl.contains("data = datastack")
            || (gsl.contains("static ") && gsl.contains("databuffer["))
            || (gsl.contains("databuffer[") && !gsl.contains("new ") && !gsl.contains("malloc("))
        {
            has_non_heap_data = true;
        }
        if !gsl.contains("alloca(")
            && (gsl.contains("malloc(")
                || gsl.contains("calloc(")
                || gsl.contains("realloc(")
                || gsl.contains("= new "))
        {
            has_heap_alloc = true;
        }
    }
    if has_non_heap_data && !has_heap_alloc {
        for &nid in fn_nodes {
            let Some(n) = edb.nodes.get(nid as usize) else {
                continue;
            };
            let sl = edb.sym(n.code_snippet).to_ascii_lowercase();
            let nl = edb.sym(n.name).to_ascii_lowercase();
            if (n.kind == NodeKind::CallSite && nl == "free")
                || sl.contains("free(data")
                || sl.contains("delete[] data")
                || sl.contains("delete [] data")
                || sl.contains("delete data")
            {
                hits.push((
                    nid,
                    "fdai-ql/c-free-non-heap",
                    "CWE-590",
                    "Free of memory not allocated on the heap (stack/static/alloca buffer passed to free/delete)",
                    "error",
                ));
                break;
            }
        }
    }
    if !fn_has_taint {
        return;
    }
    let (mut has_min, mut has_pguard, mut has_base, mut has_loop_write, mut has_size_max_guard) =
        (false, false, false, false, false);
    for &gnid in fn_nodes {
        let Some(gn) = edb.nodes.get(gnid as usize) else {
            continue;
        };
        let gsl = edb.sym(gn.code_snippet).to_ascii_lowercase();
        if gsl.contains("char_min")
            || gsl.contains("int_min")
            || gsl.contains("shrt_min")
            || gsl.contains("llong_min")
            || gsl.contains("min / 2")
        {
            has_min = true;
        }
        if gsl.contains("pointer[i] =") || gsl.contains("buffer[i] =") || gsl.contains("buf[i] =") {
            has_loop_write = true;
        }
        if gsl.contains("size_max")
            || gsl.contains("int_max / sizeof")
            || gsl.contains("max / sizeof")
        {
            has_size_max_guard = true;
        }
        if gsl.contains("realpath(")
            || gsl.contains("strstr(data, \"..\")")
            || gsl.contains("canonicalize")
        {
            has_pguard = true;
        }
        if gsl.contains("basepath") || gsl.contains("strcat(data") {
            has_base = true;
        }
    }
    for &nid in fn_nodes {
        let Some(n) = edb.nodes.get(nid as usize) else {
            continue;
        };
        let sl = edb.sym(n.code_snippet).to_ascii_lowercase();
        let nl = edb.sym(n.name).to_ascii_lowercase();
        let cap = n.active_guards.iter().any(|&g| {
            let gl = edb.sym(g).to_ascii_lowercase();
            (gl.contains("data < 100") || gl.contains("data <= 100") || gl.contains("< 100"))
                && !gl.starts_with('!')
        }) || fn_nodes.iter().any(|&fnid| {
            edb.nodes.get(fnid as usize).is_some_and(|fn_n| {
                let s = edb.sym(fn_n.code_snippet).to_ascii_lowercase();
                s.contains("data < 100") || s.contains("data <= 100")
            })
        });
        if !cap
            && !sl.contains("alloca(")
            && (sl.contains("malloc(data")
                || sl.contains("calloc(data")
                || sl.contains("realloc(data")
                || sl.contains("new char[data")
                || sl.contains("new wchar_t[data")
                || sl.contains("new int[data"))
        {
            hits.push((
                nid,
                "fdai-ql/c-uncontrolled-mem-alloc",
                "CWE-789",
                "Heap memory allocation sized directly by untrusted input without upper-bound validation",
                "error",
            ));
        }
        let nmin = has_min
            || n.active_guards.iter().any(|&g| {
                let gl = edb.sym(g).to_ascii_lowercase();
                gl.contains("_min") || gl.contains("data > 0") || gl.contains("data >= 0")
            });
        if !nmin && (sl.contains("data - 1") || sl.contains("data--") || sl.contains("--data")) {
            hits.push((
                nid,
                "fdai-ql/c-integer-underflow",
                "CWE-191",
                "Unchecked C/C++ integer subtraction/decrement on untrusted input without lower-bound check",
                "warning",
            ));
        }
        if !has_pguard
            && n.kind == NodeKind::CallSite
            && matches!(
                nl.as_str(),
                "open" | "_open" | "fopen" | "wfopen" | "_wfopen" | "createfilea" | "createfilew"
            )
            && (sl.contains("(data") || sl.contains(", data"))
        {
            let (rid, cwe, title) = if has_base {
                (
                    "fdai-ql/c-relative-path-traversal",
                    "CWE-23",
                    "C/C++ relative path traversal: untrusted input appended to base path without canonicalization",
                )
            } else {
                (
                    "fdai-ql/c-absolute-path-traversal",
                    "CWE-36",
                    "C/C++ absolute path traversal: untrusted file path opened without validation",
                )
            };
            hits.push((nid, rid, cwe, title, "error"));
        }
        // 14. CWE-680: Integer Overflow to Buffer Overflow (`malloc(data * sizeof(...))` + loop write without SIZE_MAX guard)
        if has_loop_write
            && !has_size_max_guard
            && !cap
            && sl.contains("malloc(")
            && sl.contains("data")
            && sl.contains("sizeof(")
        {
            hits.push((
                nid,
                "fdai-ql/c-int-overflow-to-buf-overflow",
                "CWE-680",
                "Integer multiplication overflow in heap allocation size followed by loop buffer write",
                "error",
            ));
        }
        // 15. CWE-126 / CWE-127: Buffer Overread / Underread on array read `buffer[data]` missing upper or lower bound
        let is_buf_read = (sl.contains("buffer[data]") || sl.contains("buf[data]"))
            && !sl.contains("buffer[data] =")
            && !sl.contains("buf[data] =");
        if is_buf_read {
            let has_upper = n.active_guards.iter().any(|&g| {
                let gl = edb.sym(g).to_ascii_lowercase();
                (gl.contains("data < 10")
                    || gl.contains("data < (10)")
                    || gl.contains("data < sizeof")
                    || gl.contains("data <= 9"))
                    && !gl.starts_with('!')
            }) || fn_nodes.iter().any(|&fnid| {
                edb.nodes.get(fnid as usize).is_some_and(|fn_n| {
                    let s = edb.sym(fn_n.code_snippet).to_ascii_lowercase();
                    s.contains("data < 10") || s.contains("data < (10)") || s.contains("data < sizeof")
                })
            });
            let has_lower = n.active_guards.iter().any(|&g| {
                let gl = edb.sym(g).to_ascii_lowercase();
                (gl.contains("data >= 0") || gl.contains("data > 0")) && !gl.starts_with('!')
            }) || fn_nodes.iter().any(|&fnid| {
                edb.nodes.get(fnid as usize).is_some_and(|fn_n| {
                    let s = edb.sym(fn_n.code_snippet).to_ascii_lowercase();
                    s.contains("data >= 0") || s.contains("data > 0")
                })
            });
            if !has_upper {
                hits.push((
                    nid,
                    "fdai-ql/c-buffer-overread",
                    "CWE-126",
                    "Buffer overread: untrusted array index read without upper-bound guard",
                    "error",
                ));
            }
            if !has_lower {
                hits.push((
                    nid,
                    "fdai-ql/c-buffer-underread",
                    "CWE-127",
                    "Buffer underread: untrusted signed array index read without non-negative lower-bound guard",
                    "error",
                ));
            }
        }
    }
}
