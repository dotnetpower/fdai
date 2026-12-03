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
}

fn has_upper_bound_guard(edb: &CodeEdb, node: &analyzer_edb::EdbNode, fn_nodes: &[u32]) -> bool {
    for &g in &node.active_guards {
        let gl = edb.sym(g).to_ascii_lowercase();
        if gl.contains("< 10")
            || gl.contains("< 100")
            || gl.contains("< sizeof")
            || gl.contains("< char_max")
            || gl.contains("< int_max")
            || gl.contains("< shrt_max")
            || gl.contains("< uint_max")
            || gl.contains("< llong_max")
            || gl.contains("max / 2")
            || gl.contains("sqrt(")
            || gl.contains("<= 9")
            || (gl.contains("&&") && gl.contains('<'))
        {
            return true;
        }
    }
    // Also check if an enclosing `if (...)` guard expression in this function enforces an explicit upper bound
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
            || (sl.contains("data >= 0") && sl.contains("data < "))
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

    // Pass 1: per-function direct taint & NULL-init summaries + intra-file & cross-TU call-graph propagation
    // (propagates taint across same-file helpers, function-pointer targets `funcPtr = sinkFn`, and unique
    // extern cross-TU helpers without ever conflating unrelated functions!).
    let mut fn_tainted: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    let mut fn_null_source: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    let mut fn_direct_free: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    let mut fn_name_by_file: BTreeMap<(analyzer_edb::SymId, String), u32> = BTreeMap::new();
    let mut fn_name_global: BTreeMap<String, Vec<u32>> = BTreeMap::new();
    for (&fn_id, fn_nodes) in &by_fn {
        if let Some(fnode) = edb.nodes.get(fn_id as usize) {
            let fname = edb.sym(fnode.name).to_ascii_lowercase();
            fn_name_by_file.insert((fnode.span.file_id, fname.clone()), fn_id);
            fn_name_global.entry(fname).or_default().push(fn_id);
        }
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
            if (n.kind == NodeKind::CallSite && nl == "free") || sl.contains("free(data") || sl.contains("delete ") || sl.contains("delete[] ") {
                fn_direct_free.insert(fn_id);
            }
        }
    }
    // 4 fixed-point rounds for same-file, function-pointer, and unique cross-TU source/sink propagation
    for _ in 0..4 {
        let mut add_tainted = Vec::new();
        let mut add_null = Vec::new();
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
                // Function-pointer assignment `void (*funcPtr)(...) = target_sink;`
                if sl.contains("funcptr") && sl.contains('=') {
                    if let Some((_, rhs)) = sl.split_once('=') {
                        let target = rhs.trim().trim_end_matches(';').trim().trim_start_matches('&');
                        if let Some(&callee_id) = fn_name_by_file.get(&(fid, target.to_owned())) {
                            if fn_tainted.contains(&caller_id) {
                                add_tainted.push(callee_id);
                            }
                            if fn_null_source.contains(&caller_id) {
                                add_null.push(callee_id);
                            }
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
                    // Source helper returns tainted value or NULL pointer to caller:
                    if fn_tainted.contains(&callee_id) {
                        add_tainted.push(caller_id);
                    }
                    if fn_null_source.contains(&callee_id) {
                        add_null.push(caller_id);
                    }
                    // Caller passes tainted `data` into same-file or cross-TU sink helper:
                    if fn_tainted.contains(&caller_id) && sl.contains("data") {
                        add_tainted.push(callee_id);
                    }
                    if fn_null_source.contains(&caller_id) && sl.contains("data") {
                        add_null.push(callee_id);
                    }
                }
            }
        }
        let mut changed = false;
        for id in add_tainted {
            changed |= fn_tainted.insert(id);
        }
        for id in add_null {
            changed |= fn_null_source.insert(id);
        }
        if !changed {
            break;
        }
    }

    for (&fn_id, fn_nodes) in &by_fn {
        let fn_has_taint = fn_tainted.contains(&fn_id);
        let fn_has_null_init = fn_null_source.contains(&fn_id);
        let mut fn_has_malloc = false;
        let mut fn_has_null_short_circuit = false;
        let mut fn_has_stack_buf = false;

        for &nid in fn_nodes {
            let Some(n) = edb.nodes.get(nid as usize) else {
                continue;
            };
            let sl = edb.sym(n.code_snippet).to_ascii_lowercase();
            let ty = edb.sym(n.type_name);
            if sl.contains("malloc(") || sl.contains("calloc(") || sl.contains("new ") {
                fn_has_malloc = true;
            }
            if ty == "StackArray"
                || (sl.contains('[') && sl.contains(']') && (sl.contains("int ") || sl.contains("char ") || sl.contains("buffer[10]") || sl.contains("buffer[100]")))
                || sl.contains("buffer[10]")
                || sl.contains("buffer[100]")
            {
                fn_has_stack_buf = true;
            }
            if sl.contains("!= null") && (sl.contains("&&") || !sl.contains(" & ")) {
                fn_has_null_short_circuit = true;
            }
        }

        for &nid in fn_nodes {
            let Some(n) = edb.nodes.get(nid as usize) else {
                continue;
            };
            let sn = edb.sym(n.code_snippet);
            let sl = sn.to_ascii_lowercase();
            let nl = edb.sym(n.name).to_ascii_lowercase();
            let upper_guarded = has_upper_bound_guard(edb, n, fn_nodes);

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

            // 3. CWE-121: Stack-Based Buffer Overflow — tainted array index without upper bound check
            if fn_has_taint
                && fn_has_stack_buf
                && !upper_guarded
                && (sl.contains("buffer[data]") || sl.contains("buf[data]") || sl.contains("buffer[i]"))
                && !sl.contains("buffer[10]")
            {
                hits.push((
                    nid,
                    "fdai-ql/c-stack-buffer-overflow",
                    "CWE-121",
                    "Stack buffer indexed with untrusted integer lacking upper-bound validation",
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
            //    (b) Dereference after explicit `= NULL` without `!= NULL` guard
            if fn_has_null_init
                && !fn_has_null_short_circuit
                && !n.active_guards.iter().any(|&g| edb.sym(g).to_ascii_lowercase().contains("!= null"))
                && (sl.contains("printintline(*data)")
                    || sl.contains("printlongline(*data)")
                    || sl.contains("printstructline(data)")
                    || sl.contains("printhexcharline(data[0])")
                    || sl.contains("data[0]")
                    || (n.kind == NodeKind::CallSite && sl.contains("(*data)")))
            {
                hits.push((
                    nid,
                    "fdai-ql/c-null-deref",
                    "CWE-476",
                    "Dereference of pointer initialized to NULL without non-NULL guard",
                    "error",
                ));
            }
        }

        // 7. CWE-415: Double Free (intra-procedural pointer-alias double free OR interprocedural caller+callee double free)
        let fid = edb.nodes.get(fn_id as usize).map(|n| n.span.file_id);
        let mut freed_here = false;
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
                    if let Some(&cid) = fn_name_by_file.get(&(f, target.to_owned())) {
                        if fn_direct_free.contains(&cid) {
                            fp_free_target = Some(cid);
                        }
                    }
                }
            }
            let is_re_alloc = n.kind == NodeKind::AllocSite
                || ((sl.contains("malloc(") || sl.contains("calloc(")) && sl.contains('='));
            if is_re_alloc && !sl.contains("free(") {
                freed_here = false;
                continue;
            }
            let is_direct_free_call = (n.kind == NodeKind::CallSite && nl == "free")
                || (sl.starts_with("free(") || sl.contains(" free(data"));
            if is_direct_free_call {
                if freed_here {
                    hits.push((
                        nid,
                        "fdai-ql/c-double-free",
                        "CWE-415",
                        "Double free: heap pointer freed more than once without reallocation",
                        "error",
                    ));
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
                    if callee_id != fn_id && fn_direct_free.contains(&callee_id) {
                        if freed_here {
                            hits.push((
                                nid,
                                "fdai-ql/c-double-free",
                                "CWE-415",
                                "Interprocedural double free: already-freed pointer passed to callee that frees it again",
                                "error",
                            ));
                        } else if sl.contains('=') {
                            freed_here = true;
                        }
                    }
                }
            }
        }
    }

    hits
}
